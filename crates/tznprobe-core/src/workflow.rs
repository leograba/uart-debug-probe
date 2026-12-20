//! Fixed, finite plans. Console output can satisfy a wait or stop a run.
//! It cannot add steps, substitute arguments or select a different probe.
use crate::{Line, Options, Session, Via, Wifi, analysis::Target, key, select, shell};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::Path,
    time::{Duration, Instant},
};

pub const EXAMPLE: &str = r#"target = "linux-board"

[[steps]]
action = "ready"
seconds = 30
"#;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub target: String,
    pub steps: Vec<Step>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Send { text: String },
    Expect { text: String, seconds: u32 },
    Ready { seconds: u32 },
    Reset {},
    PowerButton {},
}

impl Plan {
    pub fn to_toml(&self) -> Result<String> {
        Ok(toml::to_string(self)?)
    }
    pub fn load(path: &Path) -> Result<Self> {
        ensure!(
            path.symlink_metadata()?.is_file(),
            "expected regular workflow file"
        );
        let mut s = String::new();
        let f = std::fs::File::open(path)?;
        ensure!(f.metadata()?.is_file(), "workflow file changed");
        f.take(16385).read_to_string(&mut s)?;
        Self::parse(&s)
    }
    pub fn parse(s: &str) -> Result<Self> {
        ensure!(s.len() <= 16384, "workflow exceeds 16 KiB");
        let p: Self = toml::from_str(s).map_err(|_| anyhow::anyhow!("invalid workflow TOML"))?;
        p.validate()?;
        Ok(p)
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            crate::valid_name(&self.target) && (1..=32).contains(&self.steps.len()),
            "expected target and 1..32 steps"
        );
        let mut wait = 0;
        let mut pulses = 0;
        for step in &self.steps {
            match step {
                Step::Send { text } => {
                    ensure!((1..=4096).contains(&text.len()), "invalid send length")
                }
                Step::Expect { text, seconds } => {
                    ensure!((1..=1024).contains(&text.len()), "invalid expect length");
                    wait += u64::from(*seconds);
                }
                Step::Ready { seconds } => wait += u64::from(*seconds),
                Step::Reset {} | Step::PowerButton {} => pulses += 1,
            }
            ensure!(
                !matches!(
                    step,
                    Step::Ready { seconds: 0 } | Step::Expect { seconds: 0, .. }
                ),
                "zero timeout"
            );
        }
        ensure!(
            wait <= 300 && pulses <= 1,
            "at most 300 seconds of waits and one physical pulse"
        );
        Ok(())
    }
    pub fn prepare(self, via: Via, private: bool) -> Result<Run> {
        self.validate()?;
        let t = Target::named(&self.target)?;
        ensure!(t.name == self.target, "target identity changed");
        let mut options = Options {
            profile: select(Some(&t.probe))?,
            uart: t.uart,
            line: Line::parse(t.baud, "8N1")?,
            via,
            private,
            ..Default::default()
        };
        options.via = options.via();
        if options.via == Via::Wifi {
            ensure!(
                options.profile.host.as_ref().is_some_and(|s| !s.is_empty()),
                "missing wireless host"
            );
        }
        let mut control = None;
        for step in &self.steps {
            let connected = match step {
                Step::Reset {} => t.reset_connected,
                Step::PowerButton {} => t.power_button_connected,
                _ => continue,
            };
            ensure!(
                connected,
                "confirm the connected fixture in the installed target description"
            );
            if options.via == Via::Wifi {
                control =
                    Some(key(&options.profile.dir()?, 4).context(
                        "wireless control requires control.key from firmware 2.2 pairing",
                    )?);
            }
        }
        let uart = self
            .steps
            .iter()
            .any(|s| !matches!(s, Step::Reset {} | Step::PowerButton {}));
        ensure!(
            options.via != Via::Usb || options.profile.usb.is_some(),
            "USB unavailable"
        );
        Ok(Run {
            target: t,
            options,
            plan: self,
            control,
            uart,
        })
    }
}

pub struct Run {
    target: Target,
    options: Options,
    plan: Plan,
    control: Option<[u8; 32]>,
    uart: bool,
}
#[derive(Serialize)]
pub struct Report {
    pub completed: usize,
    pub elapsed_ms: u128,
    pub received: usize,
    pub recording: Option<String>,
    pub error: Option<String>,
    pub failed_step: Option<usize>,
    pub pulse: Option<&'static str>,
}
impl Run {
    pub fn has_pulse(&self) -> bool {
        self.plan
            .steps
            .iter()
            .any(|s| matches!(s, Step::Reset {} | Step::PowerButton {}))
    }
    pub fn preview(&self) -> String {
        let o = &self.options;
        let gpio = self.plan.steps.iter().find_map(|step| match step {
            Step::Reset {} => Some(2 + 8 * o.uart),
            Step::PowerButton {} => Some(3 + 8 * o.uart),
            _ => None,
        });
        serde_json::json!({"gpio":gpio,"probe":o.profile.alias,"uart":o.uart,"via":o.via,"baud":self.target.baud,"record_rx":self.uart && !o.private,"plan":self.plan,"ready":self.target.ready,"faults":self.target.faults}).to_string()
    }
    pub fn scope(&self) -> Result<String> {
        let o = &self.options;
        let mut digest = openssl::sha::Sha256::new();
        digest.update(self.preview().as_bytes());
        digest.update(&serde_json::to_vec(&o.profile)?);
        if let Some(k) = self.control {
            digest.update(&k);
        }
        if self.uart && o.via == Via::Wifi {
            digest.update(&key(&o.profile.dir()?, o.uart as usize)?);
        }
        let hash = digest
            .finish()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        Ok(format!("{} UART{} {hash}", self.target.name, o.uart))
    }
    fn pulse(&self, button: bool, before: impl FnOnce() -> Result<()>) -> Result<bool> {
        let line = self.target.uart * 2 + u8::from(button);
        if let Some(k) = self.control {
            return Wifi::pulse(
                self.options
                    .profile
                    .host
                    .as_deref()
                    .context("missing host")?,
                k,
                line,
                before,
            );
        }
        let (mut console, status) = self
            .options
            .profile
            .usb
            .as_ref()
            .context("USB unavailable")?
            .console()?;
        ensure!(
            status.split_whitespace().any(|s| s == "pair=2") && status.contains("mode=live"),
            "requires live firmware 2.2"
        );
        before()?;
        let answer = shell(&mut *console, &format!("pulse {line}"), "pulse result=")
            .context("pulse unconfirmed, do not retry automatically")?;
        let code = answer
            .split_once("pulse result=")
            .and_then(|(_, value)| value.lines().next()?.trim().parse::<i32>().ok())
            .context("unrecognized pulse response")?;
        Ok(code == 0)
    }
    pub fn execute(self, cancelled: &dyn Fn() -> bool) -> Report {
        let start = Instant::now();
        let mut report = Report {
            completed: 0,
            received: 0,
            elapsed_ms: 0,
            recording: None,
            error: None,
            failed_step: None,
            pulse: self.has_pulse().then_some("not_sent"),
        };
        let stop = || cancelled() || start.elapsed() > Duration::from_secs(330);
        let result = (|| -> Result<()> {
            ensure!(!stop(), "cancelled");
            let mut session = self
                .uart
                .then(|| self.options.open("workflow"))
                .transpose()?;
            report.recording = session
                .as_ref()
                .and_then(|s| s.recording.as_ref().map(|r| r.id.clone()));
            let mut pending = Vec::new();
            for step in &self.plan.steps {
                ensure!(!stop(), "cancelled or deadline reached");
                match step {
                    Step::Reset {} | Step::PowerButton {} => {
                        let accepted = self.pulse(matches!(step, Step::PowerButton {}), || {
                            if let Some(s) = session.as_mut() {
                                drain(
                                    s,
                                    &mut pending,
                                    &mut report.received,
                                    &self.target.faults,
                                    &stop,
                                )?;
                            }
                            ensure!(!stop(), "cancelled");
                            report.pulse = Some("unknown");
                            Ok(())
                        })?;
                        report.pulse = Some(if accepted { "started" } else { "rejected" });
                        ensure!(accepted, "pulse rejected, check cooldown and diagnostics");
                    }
                    Step::Send { text } => {
                        drain(
                            session.as_mut().unwrap(),
                            &mut pending,
                            &mut report.received,
                            &self.target.faults,
                            &stop,
                        )?;
                        ensure!(!stop(), "cancelled");
                        session
                            .as_mut()
                            .unwrap()
                            .write(text.as_bytes())
                            .context("send unconfirmed")?;
                    }
                    Step::Expect { seconds, .. } | Step::Ready { seconds } => {
                        let patterns = match step {
                            Step::Expect { text, .. } => std::slice::from_ref(text),
                            _ => &self.target.ready,
                        };
                        wait(
                            session.as_mut().unwrap(),
                            &mut pending,
                            &mut report.received,
                            patterns,
                            &self.target.faults,
                            *seconds,
                            &stop,
                        )?;
                    }
                }
                report.completed += 1;
            }
            Ok(())
        })();
        report.elapsed_ms = start.elapsed().as_millis();
        if let Err(e) = result {
            report.failed_step = Some(report.completed + 1);
            report.error = Some(if start.elapsed() > Duration::from_secs(330) {
                "workflow deadline reached".into()
            } else {
                e.to_string()
            });
        }
        report
    }
}
fn check_fault(data: &[u8], faults: &[String]) -> Result<()> {
    if faults
        .iter()
        .any(|f| memchr::memmem::find(data, f.as_bytes()).is_some())
    {
        bail!("target fault marker");
    }
    Ok(())
}

// Keep pre-action output in RX history but exclude it from subsequent waits.
fn drain(
    s: &mut Session,
    pending: &mut Vec<u8>,
    received: &mut usize,
    faults: &[String],
    stop: &dyn Fn() -> bool,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut quiet = Instant::now();
    let mut buf = [0; 4096];
    loop {
        ensure!(!stop(), "cancelled");
        check_fault(pending, faults)?;
        ensure!(Instant::now() < deadline, "UART did not become quiet");
        if quiet.elapsed() >= Duration::from_millis(30) {
            pending.clear();
            return Ok(());
        }
        if pending.len() > 1024 {
            pending.drain(..pending.len() - 1024);
        }
        let n = s.read(&mut buf)?;
        if n > 0 {
            *received += n;
            pending.extend_from_slice(&buf[..n]);
            quiet = Instant::now();
        }
    }
}
fn wait(
    s: &mut Session,
    pending: &mut Vec<u8>,
    received: &mut usize,
    patterns: &[String],
    faults: &[String],
    seconds: u32,
    stop: &dyn Fn() -> bool,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(seconds.into());
    let mut buf = [0; 4096];
    loop {
        ensure!(!stop(), "cancelled");
        check_fault(pending, faults)?;
        if let Some(end) = patterns
            .iter()
            .filter_map(|p| memchr::memmem::find(pending, p.as_bytes()).map(|i| i + p.len()))
            .min()
        {
            pending.drain(..end);
            return Ok(());
        }
        ensure!(Instant::now() < deadline, "marker timeout");
        if pending.len() > 1024 {
            pending.drain(..pending.len() - 1024);
        }
        let n = s.read(&mut buf)?;
        *received += n;
        pending.extend_from_slice(&buf[..n]);
    }
}

#[test]
fn finite_plans_only() {
    assert!(Plan::parse(EXAMPLE).is_ok());
    for bad in [
        "seconds = 0",
        "seconds = 301",
        "command = 'sh'",
        "seconds = 1\nfile='x'",
    ] {
        assert!(Plan::parse(&EXAMPLE.replace("seconds = 30", bad)).is_err());
    }
    assert!(
        Plan::parse(&format!(
            "{EXAMPLE}\n[[steps]]\naction='reset'\n[[steps]]\naction='power_button'"
        ))
        .is_err()
    );
}
