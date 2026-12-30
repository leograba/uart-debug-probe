//! Logical fixture capabilities. An imported description is never an authorization.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    ColdBoot,
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub method: Method,
    #[serde(default)]
    pub discharge_ms: u16,
    pub setup_ms: u16,
    pub sample_ms: u16,
}

impl Recipe {
    pub fn validate(self, supply: bool, strap: bool, reset: bool) -> Result<()> {
        ensure!(strap, "recovery signal required");
        ensure!(
            (1..=5000).contains(&self.setup_ms) && (1..=30000).contains(&self.sample_ms),
            "invalid strap timing"
        );
        match self.method {
            Method::ColdBoot => ensure!(
                supply && (100..=10000).contains(&self.discharge_ms),
                "cold boot requires supply control and 100..10000 ms discharge"
            ),
            Method::Reset => ensure!(
                reset && self.discharge_ms == 0,
                "reset recovery requires reset and no supply delay"
            ),
        }
        Ok(())
    }
}

mod wire;
use crate::{Options, Via, analysis::Target, key, select};
use anyhow::{Context, bail};
use std::fmt;
use tznprobe_transport::{Wifi, shell};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Polarity {
    #[default]
    Absent,
    Low,
    High,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    pub supply: Polarity,
    pub strap: Polarity,
    pub wireless: bool,
    pub reset: bool,
    pub button: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Levels {
    pub supply: bool,
    pub strap: bool,
    pub reset: bool,
    pub button: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    None,
    Running,
    Completed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct State {
    pub revision: u32,
    pub fixture: Fixture,
    pub leased: bool,
    pub id: u64,
    pub last: u64,
    pub outcome: Outcome,
    pub remaining_ms: u32,
    pub applied: Levels,
    pub observed: Option<Levels>,
}

#[derive(Debug)]
pub struct Rejected(pub u8);
impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match self.0 {
            13 => "permission denied or reserved",
            16 => "busy or cooling down",
            22 => "invalid operation or missing fixture",
            2 => "no running operation",
            _ => "check fixture configuration and active reservations",
        };
        write!(f, "firmware rejected operation ({}) — {reason}", self.0)
    }
}
impl std::error::Error for Rejected {}

#[derive(Debug)]
pub struct Unknown(pub u64);
impl fmt::Display for Unknown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "operation {} outcome unknown, inspect status before taking further action",
            self.0
        )
    }
}
impl std::error::Error for Unknown {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    On {},
    Off {},
    Cycle { discharge_ms: u16 },
    Assert { timeout_ms: u16 },
    Release {},
    Hold { timeout_ms: u16 },
    ReleaseReset {},
    Reset {},
    Button {},
    Enter {},
    Cancel { id: u64 },
}

#[derive(Clone, Debug, Serialize)]
pub struct Preview {
    #[serde(skip)]
    pub(crate) created: std::time::Instant,
    pub previous_id: u64,
    pub previous: Levels,
    pub target: String,
    pub probe: String,
    pub serial: String,
    pub uart: u8,
    pub via: Via,
    pub action: Action,
    pub revision: u32,
    pub fixture: Fixture,
    pub recipe: Option<Recipe>,
    pub timing_ms: [u16; 3],
    pub pins: Vec<u8>,
    pub id: u64,
}

impl Action {
    pub fn unavailable(self, t: &Target, f: Fixture) -> Option<String> {
        self.compile(t, f).err().map(|e| e.to_string())
    }
    fn compile(self, t: &Target, f: Fixture) -> Result<(u8, [u16; 3], Vec<u8>)> {
        use Action::*;
        let supply = t.supply_connected == Some(true) && f.supply != Polarity::Absent;
        let strap = t.recovery_connected == Some(true) && f.strap != Polarity::Absent;
        let reset = t.reset_connected && f.reset;
        let button = t.power_button_connected && f.button;
        let [reset_pin, button_pin, supply_pin, strap_pin] = [0, 1, 2, 3];
        let mut delay = [0; 3];
        let (code, pins) = match self {
            On {} | Off {} | Cycle { .. } => {
                ensure!(
                    supply,
                    "supply control requires an installed, provisioned relay"
                );
                let code = match self {
                    On {} => 1,
                    Off {} => 2,
                    Cycle { discharge_ms } => {
                        ensure!(
                            (100..=10000).contains(&discharge_ms),
                            "discharge must be 100..10000 ms"
                        );
                        delay[0] = discharge_ms;
                        3
                    }
                    _ => unreachable!(),
                };
                (code, vec![supply_pin])
            }
            Assert { .. } | Release {} | Hold { .. } | ReleaseReset {} | Reset {} | Button {} => {
                if let Assert { timeout_ms } | Hold { timeout_ms } = self {
                    ensure!(
                        (1..=60000).contains(&timeout_ms),
                        "hold must be 1..60000 ms"
                    );
                    delay[2] = timeout_ms;
                }
                match self {
                    Assert { .. } | Release {} => {
                        ensure!(strap, "recovery signal unavailable");
                        (
                            if matches!(self, Release {}) { 5 } else { 4 },
                            vec![strap_pin],
                        )
                    }
                    Button {} => {
                        ensure!(button, "power button unavailable");
                        (9, vec![button_pin])
                    }
                    _ => {
                        ensure!(reset, "reset unavailable");
                        (
                            match self {
                                Reset {} => 8,
                                ReleaseReset {} => 7,
                                _ => 6,
                            },
                            vec![reset_pin],
                        )
                    }
                }
            }
            Enter {} => {
                let recipe = t.recovery.context("no recovery recipe selected")?;
                recipe.validate(supply, strap, reset)?;
                delay = [recipe.discharge_ms, recipe.setup_ms, recipe.sample_ms];
                match recipe.method {
                    Method::ColdBoot => (10, vec![supply_pin, strap_pin]),
                    Method::Reset => (11, vec![reset_pin, strap_pin]),
                }
            }
            Cancel { id } => {
                ensure!(id > 0, "expected a running operation ID");
                (12, vec![])
            }
        };
        Ok((code, delay, pins))
    }
}

/// A pinned transport and target. This type deliberately has no Debug or
/// serialization implementation: the worker credential never enters a preview.
pub struct Controller {
    target: Target,
    options: Options,
    owner: [u8; 16],
    credential: Option<[u8; 32]>,
}
impl Controller {
    pub fn open(name: &str, via: Via) -> Result<Self> {
        let target = Target::named(name)?;
        ensure!(target.name == name, "target identity changed");
        let profile = select(Some(&target.probe))?;
        profile.pins(target.uart)?;
        let mut options = Options {
            profile,
            uart: target.uart,
            via,
            ..Default::default()
        };
        options.via = options.via();
        let credential = if options.via == Via::Wifi {
            Some(key(&options.profile.dir()?, 4).context("wireless control key missing")?)
        } else {
            None
        };
        Ok(Self {
            target,
            options,
            owner: [0; 16],
            credential,
        })
    }
    pub fn target(&self) -> &Target {
        &self.target
    }
    pub fn via(&self) -> Via {
        self.options.via
    }
    /// The board and channel mapping was validated when the target opened.
    pub fn profile(&self) -> &crate::Profile {
        &self.options.profile
    }
    pub fn serial(&self) -> &str {
        &self.options.profile.serial
    }

    pub fn approval_binding(&self) -> Result<String> {
        let mut digest = openssl::sha::Sha256::new();
        digest.update(&serde_json::to_vec(&(
            &self.options.profile,
            &self.target,
            self.via(),
        ))?);
        if let Some(k) = self.credential {
            digest.update(&k);
        }
        Ok(digest.finish().iter().map(|b| format!("{b:02x}")).collect())
    }
    fn revalidate(&self) -> Result<()> {
        let other = Self::open(&self.target.name, self.options.via)?;
        ensure!(
            self.serial() == other.serial()
                && self.options.profile.host == other.options.profile.host
                && self.credential == other.credential
                && serde_json::to_vec(&self.target)? == serde_json::to_vec(&other.target)?,
            "target mapping changed, preview again"
        );
        Ok(())
    }
    fn exchange(
        &self,
        code: u8,
        revision: u32,
        id: u64,
        timing: [u16; 3],
        proof: Option<&Preview>,
    ) -> Result<State> {
        let p = &self.options.profile;
        let mut frame = wire::encode(self.target.uart, code, revision, id, &self.owner, timing);
        openssl::rand::rand_bytes(&mut frame[48..])?;
        if let Some(p) = proof {
            frame[40..48].copy_from_slice(&p.previous_id.to_le_bytes());
            let l = p.previous;
            frame[5] = l.reset as u8
                | ((l.button as u8) << 1)
                | ((l.supply as u8) << 2)
                | ((l.strap as u8) << 3);
        }
        let run = || -> Result<State> {
            let reply = if let Some(k) = self.credential {
                Wifi::fixture(
                    p.host.as_deref().context("missing wireless host")?,
                    k,
                    &frame,
                )?
            } else {
                let (mut port, identity) = p.usb.as_ref().context("USB unavailable")?.console()?;
                ensure!(
                    identity.contains("control=2"),
                    "target control requires firmware 2.3 or later"
                );
                use std::{io::Write, time::Duration};
                shell(&mut *port, "control", "control ready v2")?;
                port.set_timeout(Duration::from_secs(2))?;
                port.write_all(format!("{}\r", wire::hex(&frame)).as_bytes())?;
                port.set_timeout(Duration::from_millis(50))?;
                let answer = tznprobe_transport::wait_for(&mut *port, "control reply=")?;
                wire::usb_reply(&answer)?
            };
            ensure!(frame[48..] == reply[36..], "mismatched control response");
            wire::decode(self.target.uart, reply)
        };
        match run() {
            Err(e) if code != 0 && !e.is::<Rejected>() => Err(e.context(Unknown(id))),
            other => other,
        }
    }
    pub fn status(&self) -> Result<State> {
        self.revalidate()?;
        self.exchange(0, 0, 0, [0; 3], None)
    }
    pub fn preview(&self, action: Action) -> Result<Preview> {
        let state = self.status()?;
        ensure!(state.revision != 0, "no fixture provisioned over USB");
        ensure!(
            state.leased == (self.owner != [0; 16]),
            "target reserved or worker lease lost"
        );
        let (_, timing_ms, pins) = action.compile(&self.target, state.fixture)?;
        let wiring = self.options.profile.pins(self.target.uart)?;
        let pins = pins.into_iter().map(|pin| wiring[pin as usize]).collect();
        let id = match action {
            Action::Cancel { id } => {
                ensure!(
                    state.id == id && state.outcome == Outcome::Running,
                    "operation no longer active"
                );
                id
            }
            _ => {
                let micros = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_micros();
                u64::try_from(micros)?.max(
                    state
                        .last
                        .checked_add(1)
                        .context("operation ID exhausted")?,
                )
            }
        };
        Ok(Preview {
            created: std::time::Instant::now(),
            previous_id: state.last,
            previous: state.applied,
            target: self.target.name.clone(),
            probe: self.target.probe.clone(),
            serial: self.serial().to_owned(),
            uart: self.target.uart,
            via: self.via(),
            action,
            fixture: state.fixture,
            revision: state.revision,
            recipe: if matches!(action, Action::Enter {}) {
                self.target.recovery
            } else {
                None
            },
            timing_ms,
            pins,
            id,
        })
    }
    pub fn execute(&self, preview: &Preview) -> Result<State> {
        self.execute_checked(preview, &|| false)
    }
    fn execute_checked(&self, preview: &Preview, cancelled: &dyn Fn() -> bool) -> Result<State> {
        let mut now = self.preview(preview.action)?;
        if !matches!(preview.action, Action::Cancel { .. }) {
            now.id = preview.id;
        }
        ensure!(
            serde_json::to_vec(&now)? == serde_json::to_vec(preview)?,
            "preview is stale"
        );
        let (code, timing, _) = preview.action.compile(&self.target, preview.fixture)?;
        ensure!(preview.created.elapsed().as_secs() < 120, "preview expired");
        ensure!(!cancelled(), "cancelled before control operation");
        let result = self.exchange(code, preview.revision, preview.id, timing, Some(preview))?;
        ensure!(
            result.revision == preview.revision
                && (result.id == preview.id || result.last == preview.id),
            Unknown(preview.id)
        );
        Ok(result)
    }
    pub fn claim(&mut self) -> Result<State> {
        ensure!(self.owner == [0; 16], "already claimed");
        let s = self.status()?;
        ensure!(!s.leased, "target reserved");
        openssl::rand::rand_bytes(&mut self.owner)?;
        let result = self.exchange(13, s.revision, 0, [0; 3], None);
        if result.as_ref().is_err_and(|e| !e.is::<Unknown>()) {
            self.owner.fill(0);
        }
        result
    }
    fn lease(&self, code: u8) -> Result<State> {
        ensure!(self.owner != [0; 16], "missing lease");
        let s = self.status()?;
        self.exchange(code, s.revision, 0, [0; 3], None)
    }
    pub fn renew(&self) -> Result<State> {
        self.lease(14)
    }
    pub fn relinquish(&mut self) -> Result<State> {
        let result = self.lease(15);
        if result.is_ok() || result.as_ref().is_err_and(|e| e.is::<Rejected>()) {
            self.owner.fill(0);
        }
        result
    }
    pub fn break_lease(&self, revision: u32) -> Result<State> {
        self.revalidate()?;
        ensure!(self.via() == Via::Usb, "USB required");
        self.exchange(16, revision, 0, [0; 3], None)
    }
    pub fn provision(&self, expected: u32, f: Fixture) -> Result<State> {
        ensure!(self.via() == Via::Usb, "fixture changes require USB");
        let s = self.status()?;
        ensure!(
            s.revision == expected && !s.leased,
            "fixture changed or reserved"
        );
        let t = &self.target;
        if f != Fixture::default() {
            ensure!(t.schema == 2, "install a schema 2 description first");
            ensure!(
                f.reset || f.button || f.strap != Polarity::Absent || f.supply != Polarity::Absent,
                "no fixture selected"
            );
            ensure!(
                (!f.reset || t.reset_connected)
                    && (!f.button || t.power_button_connected)
                    && (f.strap == Polarity::Absent || t.recovery_connected == Some(true))
                    && (f.supply == Polarity::Absent || t.supply_connected == Some(true)),
                "fixture exceeds target wiring"
            );
        }
        let mut bytes = [0u8; 13];
        bytes[0] = t.uart;
        bytes[1..5].copy_from_slice(&expected.to_le_bytes());
        if f != Fixture::default() {
            loop {
                openssl::rand::rand_bytes(&mut bytes[5..9])?;
                if bytes[5..9] != [0; 4] && bytes[5..9] != expected.to_le_bytes() {
                    break;
                }
            }
            bytes[9..].copy_from_slice(&[
                f.supply as u8,
                f.strap as u8,
                f.wireless as u8,
                f.reset as u8 | ((f.button as u8) << 1),
            ]);
        }
        let revision = u32::from_le_bytes(bytes[5..9].try_into()?);
        {
            let (mut port, _) = self
                .options
                .profile
                .usb
                .as_ref()
                .context("USB required")?
                .console()?;
            let reply = shell(
                &mut *port,
                &format!("fixture {} confirm", wire::hex(&bytes)),
                "fixture result=",
            )
            .context(Unknown(revision.into()))
            .context("fixture change unconfirmed")?;
            let rc = reply
                .split_once("fixture result=")
                .and_then(|(_, r)| r.lines().next())
                .context(Unknown(revision.into()))
                .context("missing fixture result")?;
            ensure!(rc.trim() == "0", "fixture provisioning rejected ({rc})");
        }
        let check = self.status().context(Unknown(revision.into()))?;
        ensure!(
            check.revision == revision && check.fixture == f,
            "fixture readback mismatch"
        );
        Ok(check)
    }
}

impl Controller {
    /// Submit once. Wait only for self-contained sequences. A timed hold must
    /// return immediately so a lab controller can power on during the hold.
    pub fn perform(&self, p: &Preview) -> Result<State> {
        self.perform_checked(p, &|| false)
    }
    pub fn perform_checked(&self, p: &Preview, cancelled: &dyn Fn() -> bool) -> Result<State> {
        use std::time::{Duration, Instant};
        let mut state = self.execute_checked(p, cancelled)?;
        if !matches!(
            p.action,
            Action::Cycle { .. } | Action::Enter {} | Action::Reset {} | Action::Button {}
        ) {
            return Ok(state);
        }
        let end = Instant::now()
            + Duration::from_millis(6000 + p.timing_ms.iter().copied().map(u64::from).sum::<u64>());
        let mut renewal = Instant::now();
        while state.outcome == Outcome::Running {
            if cancelled() {
                return Err(anyhow::Error::new(Unknown(p.id)).context(format!("Stopped watching operation {}. Firmware may continue. Inspect status before cancelling.",p.id)));
            }
            if self.owner != [0; 16] && renewal.elapsed().as_secs() >= 10 {
                self.renew().context(Unknown(p.id))?;
                renewal = Instant::now();
            }
            ensure!(Instant::now() < end, Unknown(p.id));
            std::thread::sleep(Duration::from_millis(
                u64::from(state.remaining_ms).clamp(100, 1000),
            ));
            state = self.status().context(Unknown(p.id))?;
            ensure!(
                state.revision == p.revision && state.id == p.id,
                Unknown(p.id)
            );
        }
        ensure!(state.outcome == Outcome::Completed, "sequence cancelled");
        Ok(state)
    }
}

impl Preview {
    /// Render the same reviewed timings and effects on every interactive surface.
    pub fn summary(&self) -> String {
        use Action::*;
        let message = match self.action {
            On {} => {
                "Switch the external supply on until commanded off or the probe resets.".into()
            }
            Off {} => "Switch the external supply off.".into(),
            Cycle { discharge_ms } => format!("Cut supply for {discharge_ms} ms, then restore it."),
            Assert { timeout_ms } => format!("Assert recovery for up to {timeout_ms} ms."),
            Release {} => "Release the recovery strap.".into(),
            Hold { timeout_ms } => format!("Hold reset for up to {timeout_ms} ms."),
            ReleaseReset {} => "Release reset.".into(),
            Reset {} => "Pulse reset for 100 ms.".into(),
            Button {} => "Press the power button for 250 ms.".into(),
            Cancel { id } => format!("Cancel operation {id}. Leave supply at its current level."),
            Enter {} => {
                let [off, setup, hold] = self.timing_ms;
                if off > 0 {
                    format!(
                        "Cut supply for {off} ms. Assert recovery and wait {setup} ms.\nRestore supply, wait {hold} ms and release recovery."
                    )
                } else {
                    format!(
                        "Assert recovery and wait {setup} ms. Pulse reset for 100 ms.\nWait {hold} ms and release recovery."
                    )
                }
            }
        };
        let pins = self
            .pins
            .iter()
            .map(|n| format!("GP{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "{} · UART {} · {:?} · {}\n{}\nSupply {:?} · recovery {:?} · request {}",
            self.target,
            self.uart,
            self.via,
            pins,
            message,
            self.fixture.supply,
            self.fixture.strap,
            self.id
        )
    }
}

#[cfg(test)]
mod validation {
    use super::*;
    #[test]
    fn unit_actions_reject_unused_timing() {
        assert!(
            serde_json::from_str::<Action>(r#"{"action":"reset","timeout_ms":30000}"#).is_err()
        );
    }
    #[test]
    fn both_description_and_hardware_required() {
        let mut t = Target::parse(crate::analysis::EXAMPLE).unwrap();
        let relay = Fixture {
            supply: Polarity::Low,
            ..Default::default()
        };
        assert!(Action::On {}.compile(&t, relay).is_err());
        t.supply_connected = Some(true);
        assert!(Action::On {}.compile(&t, Fixture::default()).is_err());
        t.uart = 1;
        assert_eq!(Action::On {}.compile(&t, relay).unwrap().2, [2]);
        t.recovery_connected = Some(true);
        t.recovery = Some(Recipe {
            method: Method::ColdBoot,
            discharge_ms: 1000,
            setup_ms: 100,
            sample_ms: 3000,
        });
        assert!(Action::Enter {}.compile(&t, relay).is_err());
        let full = Fixture {
            strap: Polarity::High,
            ..relay
        };
        assert_eq!(
            Action::Enter {}.compile(&t, full).unwrap(),
            (10, [1000, 100, 3000], vec![2, 3])
        );
        assert!(Action::Assert { timeout_ms: 0 }.compile(&t, full).is_err());
        assert!(
            Action::Cycle { discharge_ms: 99 }
                .compile(&t, full)
                .is_err()
        );
    }
}
