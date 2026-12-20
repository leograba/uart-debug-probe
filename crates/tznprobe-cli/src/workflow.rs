use crate::*;
use tznprobe_core::workflow::{EXAMPLE, Plan, Step};

#[derive(Subcommand)]
pub enum Command {
    /// Print a finite workflow in TOML
    Example,
    /// Execute a local workflow after reviewing every step
    Run {
        file: PathBuf,
        #[command(flatten)]
        consent: Consent,
    },
    /// Momentarily pull a configured reset or power button line low
    Pulse {
        target: String,
        #[arg(value_enum)]
        button: Button,
        #[command(flatten)]
        consent: Consent,
    },
}
#[derive(clap::ValueEnum, Clone)]
pub enum Button {
    Reset,
    PowerButton,
}
#[derive(clap::Args)]
pub struct Consent {
    /// Show the resolved target and actions without opening any session
    #[arg(long, conflicts_with = "yes")]
    preview: bool,
    /// Authorize this exact run without an interactive prompt
    #[arg(long)]
    yes: bool,
}

pub fn run(cmd: &Command, args: &Args) -> Result<()> {
    let (plan, consent) = match cmd {
        Command::Example => {
            if args.json {
                println!("{}", json!({"toml":EXAMPLE}))
            } else {
                print!("{EXAMPLE}")
            }
            return Ok(());
        }
        Command::Run { file, consent } => (Plan::load(file)?, consent),
        Command::Pulse {
            target,
            button,
            consent,
        } => (
            Plan {
                target: target.clone(),
                steps: vec![match button {
                    Button::Reset => Step::Reset {},
                    Button::PowerButton => Step::PowerButton {},
                }],
            },
            consent,
        ),
    };
    ensure!(
        !args.monitor
            && args.probe.is_none()
            && args.keys.is_none()
            && args.host.is_none()
            && args.uart == 0
            && args.baud == 115200
            && args.format == "8N1",
        "workflows select the probe, UART and line from their installed target"
    );
    let run = plan.prepare(args.via, args.private)?;
    if consent.preview {
        println!("{}", run.preview());
        return Ok(());
    }
    if !consent.yes {
        ensure!(
            !args.json && io::stdin().is_terminal(),
            "inspect with --preview and use --yes to run"
        );
        eprintln!(
            "{}\nCheck wiring and target state. A pulse can reset or shut down equipment. Type run to proceed.",
            run.preview()
        );
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        ensure!(input.trim() == "run", "cancelled");
    }
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
    let report = run.execute(&|| cancelled.load(Ordering::Relaxed));
    println!("{}", serde_json::to_string(&report)?);
    ensure!(
        report.error.is_none(),
        "workflow stopped after {} steps",
        report.completed
    );
    Ok(())
}
