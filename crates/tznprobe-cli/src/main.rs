mod agent;
mod ask;
mod capture;
mod control;
mod firmware;
mod history;
mod lab;
mod serve;
mod target;
mod workflow;
use anyhow::{Context, Result, ensure};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand, parser::ValueSource};
use serde_json::json;
use std::{
    io::{self, IsTerminal, Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};
use tznprobe_core::{self as core, Options, Profile, Setup, Via};
use tznprobe_transport::shell;

#[derive(Parser)]
#[command(
    name = "tznprobe",
    version,
    about = "USB and Wi-Fi serial sessions for tznprobe"
)]
struct Args {
    #[command(subcommand)]
    action: Action,
    /// Probe alias or USB serial
    #[arg(long, global = true)]
    probe: Option<String>,
    /// auto, usb or wifi
    #[arg(long, global = true, default_value = "auto")]
    via: Via,
    #[arg(long,global=true,default_value="0", value_parser=clap::value_parser!(u8).range(0..=2))]
    uart: u8,
    #[arg(long, global = true, default_value = "115200")]
    baud: u32,
    #[arg(long, global = true, default_value = "8N1")]
    format: String,
    /// Use a read-only session
    #[arg(long, global = true)]
    monitor: bool,
    /// Skip automatic receive history for this session
    #[arg(long, global = true)]
    private: bool,
    /// Override the Wi-Fi address
    #[arg(long, global = true)]
    host: Option<String>,
    /// Existing directory of role-specific .key files
    #[arg(long, global = true)]
    keys: Option<PathBuf>,
    #[arg(long, global = true)]
    json: bool,
    #[arg(long, global = true)]
    verbose: bool,
}
#[derive(Subcommand)]
enum Action {
    /// Generate labgrid resources or check a target
    #[command(subcommand)]
    Labgrid(lab::Grid),
    /// Generate LAVA worker dictionary commands
    #[command(subcommand)]
    Lava(lab::Lava),
    /// Serve one target on authenticated loopback HTTP
    Serve(serve::Service),
    /// Control an external supply relay
    #[command(subcommand)]
    Power(control::Power),
    /// Pulse, hold or release target reset
    Reset(control::Reset),
    /// Press the target power button
    #[command(subcommand)]
    Button(control::Button),
    /// Operate a target recovery strap or recipe
    #[command(subcommand)]
    Recovery(control::Recovery),
    /// Inspect operations and manage fixture configuration
    #[command(subcommand)]
    Control(control::Command),
    /// Run bounded UART checks and fixture pulses
    #[command(subcommand)]
    Workflow(workflow::Command),
    /// Ask a local model, your provider or an ACP agent
    Ask(ask::Ask),
    /// Describe hardware and analyze recorded boots
    #[command(subcommand)]
    Target(target::Command),
    /// Set up coding agents, MCP and permissions
    #[command(subcommand)]
    Agent(agent::Command),
    /// Keep a UART open for scripted use
    #[command(subcommand)]
    Session(SessionCommand),
    /// Manage volatile ESP32-S3 RX recording and triggers over USB
    #[command(subcommand)]
    Capture(capture::Command),
    /// Browse and manage local UART receive recordings
    #[command(subcommand)]
    History(history::Command),
    /// Check, download, recover or flash probe firmware
    #[command(subcommand, visible_alias = "fw")]
    Firmware(firmware::Command),
    /// List known and USB-connected probes
    List,
    /// Identify a probe and query its USB console
    Info,
    /// Show sessions managed by tznprobe
    Status,
    /// Check discovery and local access
    Doctor,
    /// Replace Wi-Fi credentials and endpoint keys over USB, then reboot
    Pair {
        #[arg(long)]
        alias: String,
        #[arg(long)]
        ssid: String,
    },
    /// Register a USB alias or import private endpoint keys without changing firmware
    Import {
        #[arg(long)]
        alias: String,
    },
    /// Interactive console (Ctrl+] exits). Redirect stdin for binary I/O.
    Terminal,
    /// Start an RFC 2217 listener on 127.0.0.1
    Tunnel {
        #[arg(long, default_value = "0")]
        local: u16,
    },
    /// Start a persistent virtual serial port
    Attach {
        /// Windows bridge COM and application COM, e.g. COM19,COM20. Saved per profile and UART.
        #[arg(long, default_value = "")]
        com_pair: String,
    },
    /// End the managed writer on the selected UART
    Detach,
}
#[derive(Subcommand)]
enum SessionCommand {
    /// Open a background writer until detached
    Start,
    /// Send stdin bytes once, up to 4096
    Send,
    /// Wait for literal text in new output
    Expect {
        text: String,
        /// Send stdin once before waiting for the response
        #[arg(long)]
        send: bool,
        #[arg(long, default_value_t = 10,value_parser=clap::value_parser!(u64).range(1..=300))]
        timeout: u64,
    },
    /// Close the background session
    Stop,
}
fn main() {
    if core::mux_worker() {
        return;
    }
    if std::env::args_os().nth(1).as_deref() == Some(tznprobe_virtual::WORKER.as_ref()) {
        return tznprobe_virtual::worker();
    }
    let matches = Args::command().get_matches();
    let args = Args::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    if matches!(args.action, Action::Capture(_))
        && ["baud", "format"]
            .iter()
            .any(|name| matches.value_source(name) == Some(ValueSource::CommandLine))
    {
        Args::command()
            .error(
                clap::error::ErrorKind::ArgumentConflict,
                "capture uses the current UART settings. Omit --baud and --format",
            )
            .exit();
    }
    if let Err(e) = run(&args) {
        if args.json {
            let message = format!("{e:#}");
            let mut report = json!({"error":message});
            if let Some(id) = e.downcast_ref::<core::control::Unknown>() {
                report["outcome"] = json!("unknown");
                report["id"] = json!(id.0);
            } else if let Some(code) = e.downcast_ref::<core::control::Rejected>() {
                report["outcome"] = json!("rejected");
                report["code"] = json!(code.0);
            }
            if let Action::Firmware(cmd) = &args.action {
                report["operation"] = json!(cmd.name());
                let stage = e
                    .downcast_ref::<firmware::Stage>()
                    .map_or("arguments", |s| s.0);
                report["stage"] = json!(stage);
                report["device_disrupted"] = json!(stage == "device");
            }
            eprintln!("{report}")
        } else {
            eprintln!("tznprobe: {e:#}")
        }
        std::process::exit(if e.is::<core::control::Unknown>() {
            4
        } else if e.is::<core::control::Rejected>() {
            3
        } else {
            1
        })
    }
}
fn run(args: &Args) -> Result<()> {
    match &args.action {
        Action::Labgrid(g) => return g.run(args.via),
        Action::Lava(l) => return l.run(args.via),
        _ => {}
    }
    if let Action::Serve(s) = &args.action {
        ensure!(
            !args.monitor
                && args.probe.is_none()
                && args.keys.is_none()
                && args.host.is_none()
                && args.uart == 0,
            "serve uses the installed target mapping and its own access flags"
        );
        return s.run(args.via);
    }
    if matches!(
        args.action,
        Action::Power(_)
            | Action::Control(_)
            | Action::Button(_)
            | Action::Recovery(_)
            | Action::Reset(_)
    ) {
        return control::run(args);
    }
    if let Action::Target(
        target::Command::Status { name } | target::Command::Capabilities { name },
    ) = &args.action
    {
        return control::status(args, name, None);
    }
    if let Action::Workflow(cmd) = &args.action {
        return workflow::run(cmd, args);
    }
    if let Action::Ask(cmd) = &args.action {
        return cmd.run(args.json);
    }
    if let Action::Target(cmd) = &args.action {
        return target::run(cmd, args.json);
    }
    if let Action::Agent(cmd) = &args.action {
        return agent::run(cmd, args.json);
    }
    if let Action::Capture(cmd) = &args.action {
        return capture::run(args, cmd);
    }
    if let Action::History(cmd) = &args.action {
        return history::run(cmd, args.json);
    }
    if let Action::Firmware(cmd) = &args.action {
        ensure!(
            args.via != Via::Wifi && args.host.is_none() && args.keys.is_none(),
            "firmware operations use local USB only"
        );
        return firmware::run(cmd, args.probe.as_deref(), args.json);
    }
    let show = |v: serde_json::Value, text: String| {
        if args.json {
            println!("{v}")
        } else {
            println!("{text}")
        }
    };
    if matches!(args.action, Action::List | Action::Status | Action::Doctor) {
        tznprobe_virtual::cleanup()?;
        let mut reports = vec![];
        for p in core::list()?.into_iter().filter(|p| {
            args.probe
                .as_ref()
                .is_none_or(|s| *s == p.alias || *s == p.serial)
        }) {
            let sessions = (0..p.channels())
                .map(|i| core::status(&p.serial, i))
                .collect::<Vec<_>>();
            let mut report = p.info();
            report["sessions"] = json!(sessions);
            if !args.json {
                println!(
                    "{}  USB {}  Wi-Fi {}  {}",
                    p.alias,
                    p.usb
                        .as_ref()
                        .map(|u| u.ports.join(" "))
                        .unwrap_or_else(|| "offline".into()),
                    p.host.as_deref().unwrap_or("unconfigured"),
                    sessions
                        .iter()
                        .enumerate()
                        .map(|(i, s)| format!("UART{i} {}", s.as_deref().unwrap_or("-")))
                        .collect::<Vec<_>>()
                        .join("  ")
                )
            }
            if matches!(args.action, Action::Doctor) {
                let diagnostic = core::diagnose(&p);
                if !args.json {
                    println!("{diagnostic}")
                }
                report["diagnostics"] = json!(diagnostic);
            }
            reports.push(report);
        }
        if args.json {
            println!("{}", json!(reports))
        } else if reports.is_empty() {
            println!("No probes found. Check the USB cable, permissions or saved profiles.")
        }
        return Ok(());
    }
    let mut p = if args.host.is_some() && args.keys.is_some() && args.probe.is_none() {
        Profile {
            alias: "remote".into(),
            serial: if let Action::Import { alias } = &args.action {
                alias.clone()
            } else {
                "remote".into()
            },
            version: core::import_version(args.keys.as_deref().context("missing keys")?)?,
            ..Default::default()
        }
    } else {
        core::select(args.probe.as_deref())?
    };
    if let Some(host) = &args.host {
        p.host = Some(host.clone());
    }
    if matches!(args.action, Action::Info) {
        let mut report = p.info();
        if let Some(usb) = &p.usb {
            let (mut console, status) = usb.console()?;
            report["status"] = json!(status);
            report["sessions"] = json!(shell(&mut *console, "sessions", usb.sessions_marker())?);
            report["wifi"] = json!(shell(&mut *console, "wifi status", "wifi=")?);
        }
        show(report.clone(), serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    let opts = Options {
        profile: p,
        via: args.via,
        monitor: args.monitor,
        private: args.private,
        uart: args.uart,
        keys: args.keys.clone(),
        line: core::Line::parse(args.baud, &args.format)?,
    };
    if !args.json
        && matches!(
            args.action,
            Action::Session(SessionCommand::Start)
                | Action::Terminal
                | Action::Tunnel { .. }
                | Action::Attach { .. }
        )
    {
        if args.monitor {
            eprintln!("Monitoring adds no history. The writer may still record.");
        } else if !args.private {
            eprintln!(
                "Local RX history enabled (7 days or 1 GiB). Use --private to skip recording."
            );
        }
    }
    if args.verbose {
        eprintln!(
            "{} UART{} via {:?}",
            opts.profile.alias,
            opts.uart,
            opts.via()
        )
    }
    match &args.action {
        Action::Import { alias } | Action::Pair { alias, .. } => {
            let pass;
            let mode = if let Action::Pair { ssid, .. } = &args.action {
                pass = rpassword::prompt_password(
                    "New Wi-Fi passphrase (replaces pairing and reboots): ",
                )?;
                Setup::Pair(ssid, &pass)
            } else if let Some(dir) = &args.keys {
                Setup::Import(dir)
            } else {
                Setup::UsbOnly
            };
            let profile = core::setup(opts.profile, alias, mode)?;
            show(profile.info(), format!("Saved {}", profile.alias));
        }
        Action::Session(command) => {
            use SessionCommand::*;
            let report = match command {
                Start => {
                    tznprobe_virtual::start_session(&opts)?;
                    json!({"started":true,"schema":1})
                }
                Send => {
                    let mut bytes = Vec::new();
                    io::stdin().take(4097).read_to_end(&mut bytes)?;
                    opts.send(&bytes)?;
                    json!({"sent":bytes.len(),"schema":1})
                }
                Expect {
                    text,
                    timeout,
                    send,
                } => {
                    let mut bytes = Vec::new();
                    if *send {
                        io::stdin().take(4097).read_to_end(&mut bytes)?;
                    }
                    let data = opts.expect(
                        send.then_some(bytes.as_slice()),
                        text.as_bytes(),
                        std::time::Duration::from_secs(*timeout),
                    )?;
                    json!({"data":data,"matched":true,"schema":1})
                }
                Stop => {
                    opts.stop_session()?;
                    json!({"stopped":true,"schema":1})
                }
            };
            show(report.clone(), serde_json::to_string_pretty(&report)?);
        }
        Action::Tunnel { local } => {
            let listener = TcpListener::bind(("127.0.0.1", *local))?;
            let addr = format!("rfc2217://{}", listener.local_addr()?);
            let stop = interrupt()?;
            show(json!({"url":addr}), addr);
            io::stdout().flush()?;
            core::serve(listener, &opts, &stop)?;
        }
        Action::Attach { com_pair } => {
            let path = tznprobe_virtual::start(&opts, com_pair)?;
            show(json!({"port":path}), path);
        }
        Action::Detach => {
            opts.detach()?;
            show(json!({"detached":true}), "Detached".into());
        }
        Action::Terminal => {
            ensure!(!args.json, "terminal is a binary stream");
            terminal(&opts)?;
        }
        _ => unreachable!(),
    }
    Ok(())
}
fn interrupt() -> Result<Arc<AtomicBool>> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
    Ok(stop)
}
struct Raw(bool);
impl Drop for Raw {
    fn drop(&mut self) {
        if self.0 {
            let _ = crossterm::terminal::disable_raw_mode();
        }
    }
}
fn terminal(opts: &Options) -> Result<()> {
    let mut session = opts.open("terminal")?;
    let stop = interrupt()?;
    let interactive = io::stdin().is_terminal();
    if interactive {
        eprintln!("Connected. Ctrl+] to exit.");
        crossterm::terminal::enable_raw_mode()?
    }
    let _raw = Raw(interactive);
    #[cfg(windows)]
    let _vt = windows_console::enable(interactive, io::stdout().is_terminal())?;
    let mut eof = None;
    #[cfg(windows)]
    let mut decoder = ConsoleText::default();
    let (tx, rx) = mpsc::sync_channel(16);
    std::thread::spawn(move || {
        #[cfg(windows)]
        if interactive {
            return windows_console::read_keys(tx);
        }
        let mut buf = [0; 1024];
        let mut input = io::stdin().lock();
        while let Ok(n) = input.read(&mut buf) {
            if n == 0
                || interactive && buf[..n].contains(&29)
                || tx.send(buf[..n].to_vec()).is_err()
            {
                break;
            }
        }
    });
    let mut out = io::stdout().lock();
    let mut buf = [0; 4096];
    while !stop.load(Ordering::Relaxed) {
        match rx.try_recv() {
            Ok(data) if !opts.monitor => session.write(&data)?,
            Err(mpsc::TryRecvError::Disconnected) if interactive => break,
            Err(mpsc::TryRecvError::Disconnected) if !opts.monitor => {
                eof.get_or_insert_with(std::time::Instant::now);
            }
            _ => {}
        }
        let n = session.read(&mut buf).context("terminal disconnected")?;
        if n != 0 {
            if let Some(t) = &mut eof {
                *t = std::time::Instant::now()
            }
            #[cfg(windows)]
            if out.is_terminal() {
                decoder.write(&mut out, &buf[..n])?
            } else {
                out.write_all(&buf[..n])?
            }
            #[cfg(not(windows))]
            out.write_all(&buf[..n])?;
            out.flush()?
        }
        if eof.is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(1)) {
            break;
        }
    }
    Ok(())
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct ConsoleText(Vec<u8>);
#[cfg(any(windows, test))]
impl ConsoleText {
    fn write(&mut self, out: &mut impl Write, b: &[u8]) -> io::Result<()> {
        self.0.extend(b);
        while !self.0.is_empty() {
            match std::str::from_utf8(&self.0) {
                Ok(_) => {
                    out.write_all(&self.0)?;
                    self.0.clear();
                }
                Err(e) => {
                    out.write_all(&self.0[..e.valid_up_to()])?;
                    self.0.drain(..e.valid_up_to());
                    let Some(n) = e.error_len() else { break };
                    out.write_all("�".as_bytes())?;
                    self.0.drain(..n);
                }
            }
        }
        Ok(())
    }
}
#[test]
fn console_decode() {
    let mut output = vec![];
    let mut text = ConsoleText::default();
    text.write(&mut output, &[0xc3]).unwrap();
    text.write(&mut output, &[0xa9, 0xff]).unwrap();
    assert_eq!(output, "é�".as_bytes());
}

#[cfg(windows)]
mod windows_console {
    use windows_sys::Win32::{Foundation::HANDLE, System::Console::*};
    // Rust's Windows console stdin interprets Ctrl+Z as EOF, even in raw mode.
    // Read VT input directly so target shells receive the suspend character.
    pub fn read_keys(tx: std::sync::mpsc::SyncSender<Vec<u8>>) {
        let mut units = [0u16; 512];
        let mut pending = 0;
        loop {
            let dst = &mut units[pending..];
            let mut count = 0;
            // SAFETY: the buffer holds dst.len() UTF-16 units and count is writable.
            let ok = unsafe {
                ReadConsoleW(
                    GetStdHandle(STD_INPUT_HANDLE),
                    dst.as_mut_ptr().cast(),
                    dst.len() as u32,
                    &mut count,
                    std::ptr::null(),
                )
            };
            if ok == 0 || count == 0 {
                break;
            }
            let end = pending + count as usize;
            let exit = units[..end].iter().position(|&c| c == 29);
            pending = usize::from((0xd800..=0xdbff).contains(&units[end - 1]));
            let text = String::from_utf16_lossy(&units[..exit.unwrap_or(end - pending)]);
            if (!text.is_empty() && tx.send(text.into_bytes()).is_err()) || exit.is_some() {
                break;
            }
            units[0] = units[end - 1];
        }
    }
    pub struct Modes(Vec<(HANDLE, u32)>);
    pub fn enable(input: bool, output: bool) -> std::io::Result<Modes> {
        let mut modes = Modes(vec![]);
        for (active, which, flag) in [
            (input, STD_INPUT_HANDLE, ENABLE_VIRTUAL_TERMINAL_INPUT),
            (
                output,
                STD_OUTPUT_HANDLE,
                ENABLE_VIRTUAL_TERMINAL_PROCESSING,
            ),
        ] {
            if active {
                // SAFETY: standard handles remain process-owned, mode is writable.
                unsafe {
                    let h = GetStdHandle(which);
                    let mut mode = 0;
                    if GetConsoleMode(h, &mut mode) == 0 || SetConsoleMode(h, mode | flag) == 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    modes.0.push((h, mode));
                }
            }
        }
        Ok(modes)
    }
    impl Drop for Modes {
        fn drop(&mut self) {
            for &(h, mode) in &self.0 {
                // SAFETY: restore only handles successfully configured above.
                unsafe {
                    SetConsoleMode(h, mode);
                }
            }
        }
    }
}
