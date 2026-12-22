use crate::*;
use tznprobe_core::control::{Action as Op, Controller, Fixture, Polarity};

#[derive(clap::Args)]
pub struct Confirm {
    /// Resolve the target and inspect the proposed action without changing outputs
    #[arg(long, conflicts_with = "yes")]
    preview: bool,
    /// Approve the requested action without a prompt
    #[arg(long)]
    yes: bool,
}

#[derive(clap::Args)]
pub struct Request {
    target: String,
    #[command(flatten)]
    consent: Confirm,
}

#[derive(Subcommand)]
pub enum Power {
    /// Switch on the external supply relay
    On(Request),
    /// Cut the supply through the external relay
    Off(Request),
    /// Cycle supply with a bounded discharge interval
    Cycle {
        #[command(flatten)]
        request: Request,
        #[arg(long, default_value_t = 1000)]
        discharge_ms: u16,
    },
    /// Query the applied output state
    Status { target: String },
}
#[derive(Subcommand)]
pub enum Recovery {
    /// Run the configured target recipe
    Enter(Request),
    /// Hold the recovery strap for a bounded interval
    Assert {
        #[command(flatten)]
        request: Request,
        #[arg(long,default_value="10s",value_parser=timeout)]
        timeout: u16,
    },
    Release(Request),
}
#[derive(Subcommand)]
pub enum Button {
    Press(Request),
}
#[derive(clap::Args)]
pub struct Reset {
    #[command(flatten)]
    request: Request,
    /// Hold instead of pulsing, for example 5s
    #[arg(long,value_parser=timeout,conflicts_with="release")]
    hold: Option<u16>,
    /// Release a held reset
    #[arg(long)]
    release: bool,
}
fn timeout(raw: &str) -> Result<u16, String> {
    let (n, scale) = if let Some(ms) = raw.strip_suffix("ms") {
        (ms, 1)
    } else {
        (raw.strip_suffix('s').unwrap_or(raw), 1000)
    };
    n.parse::<u16>()
        .ok()
        .and_then(|v| v.checked_mul(scale))
        .filter(|v| (1..=60000).contains(v))
        .ok_or_else(|| "expected 1ms..60s".into())
}

#[derive(Subcommand)]
pub enum Command {
    /// Read current state or reconcile an operation by target and ID
    Status { target: String, id: Option<u64> },
    /// Cancel a running sequence. Supply stays at its current level.
    Cancel {
        #[command(flatten)]
        request: Request,
        id: u64,
    },
    /// Configure a protected fixture over USB, replacing previous settings
    Configure {
        #[command(flatten)]
        request: Request,
        #[arg(long,default_value="absent",value_parser=polarity)]
        supply: Polarity,
        #[arg(long,default_value="absent",value_parser=polarity)]
        strap: Polarity,
        #[arg(long)]
        reset: bool,
        #[arg(long)]
        button: bool,
        /// Authorize the existing control credential for this fixture
        #[arg(long)]
        wireless: bool,
    },
    /// Disable extended controls and release fixture pins over USB
    Clear(Request),
    /// Revoke a worker locally and disable extended wireless access until reboot
    BreakLease(Request),
}
fn polarity(raw: &str) -> Result<Polarity, String> {
    match raw {
        "low" => Ok(Polarity::Low),
        "high" => Ok(Polarity::High),
        "absent" => Ok(Polarity::Absent),
        _ => Err("expected low, high or absent".into()),
    }
}

fn print_value(args: &Args, v: serde_json::Value) -> Result<()> {
    println!(
        "{}",
        if args.json {
            v.to_string()
        } else {
            serde_json::to_string_pretty(&v)?
        }
    );
    Ok(())
}

fn confirm(args: &Args, c: &Confirm, v: serde_json::Value) -> Result<bool> {
    if c.preview {
        print_value(args, v)?;
        return Ok(false);
    }
    if !c.yes {
        ensure!(
            !args.json && io::stdin().is_terminal(),
            "review with --preview then authorize with --yes"
        );
        eprintln!(
            "{}\nCheck fixture wiring and supply. This can interrupt the target. Type run to proceed.",
            serde_json::to_string_pretty(&v)?
        );
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        ensure!(line.trim() == "run", "cancelled");
    }
    Ok(true)
}

fn open(args: &Args, target: &str) -> Result<Controller> {
    ensure!(
        !args.monitor
            && args.probe.is_none()
            && args.keys.is_none()
            && args.host.is_none()
            && args.uart == 0
            && args.baud == 115200
            && args.format == "8N1",
        "target controls use the installed target mapping"
    );
    Controller::open(target, args.via)
}

pub fn status(args: &Args, target: &str, id: Option<u64>) -> Result<()> {
    let c = open(args, target)?;
    let s = c.status()?;
    if let Some(id) = id {
        ensure!(
            id != 0 && (s.id == id || s.last == id),
            core::control::Unknown(id)
        );
    }
    print_value(
        args,
        json!({"target":target,"via":c.via(),"uart":c.target().uart,"state":s,"observation":"firmware output only, no electrical feedback"}),
    )
}

pub fn run(args: &Args) -> Result<()> {
    let (r, op) = match &args.action {
        Action::Power(Power::On(r)) => (r, Op::On {}),
        Action::Power(Power::Off(r)) => (r, Op::Off {}),
        Action::Power(Power::Cycle {
            request,
            discharge_ms,
        }) => (
            request,
            Op::Cycle {
                discharge_ms: *discharge_ms,
            },
        ),
        Action::Power(Power::Status { target }) => return status(args, target, None),
        Action::Reset(Reset {
            request,
            hold,
            release,
        }) => (
            request,
            if *release {
                Op::ReleaseReset {}
            } else if let Some(ms) = hold {
                Op::Hold { timeout_ms: *ms }
            } else {
                Op::Reset {}
            },
        ),
        Action::Button(Button::Press(r)) => (r, Op::Button {}),
        Action::Recovery(Recovery::Enter(r)) => (r, Op::Enter {}),
        Action::Recovery(Recovery::Assert { request, timeout }) => (
            request,
            Op::Assert {
                timeout_ms: *timeout,
            },
        ),
        Action::Recovery(Recovery::Release(r)) => (r, Op::Release {}),
        Action::Control(Command::Status { target, id }) => return status(args, target, *id),
        Action::Control(Command::Cancel { request, id }) => (request, Op::Cancel { id: *id }),
        Action::Control(cmd) => {
            let (r, f) = match cmd {
                Command::Clear(r) => (r, Some(Fixture::default())),
                Command::BreakLease(r) => (r, None),
                Command::Configure {
                    request,
                    supply,
                    strap,
                    reset,
                    button,
                    wireless,
                } => {
                    let f = Fixture {
                        supply: *supply,
                        strap: *strap,
                        reset: *reset,
                        button: *button,
                        wireless: *wireless,
                    };
                    ensure!(
                        f != Fixture::default(),
                        "use control clear to disable the fixture"
                    );
                    (request, Some(f))
                }
                _ => unreachable!(),
            };
            let c = open(args, &r.target)?;
            ensure!(c.via() == Via::Usb, "requires local USB");
            let s = c.status()?;
            let preview = json!({"target":r.target,"serial":c.serial(),"uart":c.target().uart,"current":s,"replace_fixture":f,"break_lease":f.is_none(),"warning":"Only use a protected isolated fixture. High recovery actively drives both levels."});
            if confirm(args, &r.consent, preview)? {
                let state = match f {
                    Some(f) => c.provision(s.revision, f)?,
                    None => c.break_lease(s.revision)?,
                };
                print_value(args, json!(state))?;
            }
            return Ok(());
        }
        _ => unreachable!(),
    };
    let c = open(args, &r.target)?;
    let preview = c.preview(op)?;
    if confirm(args, &r.consent, json!(preview))? {
        let state = c.perform(&preview)?;
        print_value(args, json!({"request":preview,"state":state}))?;
    }
    Ok(())
}
