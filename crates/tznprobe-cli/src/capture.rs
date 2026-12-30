//! Explicit local management of a volatile recorder. No automatic host history.
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use std::{fs::OpenOptions, io::Write, path::PathBuf};
use tznprobe_transport::shell;

#[derive(Subcommand)]
pub enum Command {
    /// Start a rolling 1 MiB receive buffer. Explicitly clear any previous capture first.
    Start {
        /// Freeze after this literal UTF-8 sequence (1–32 bytes)
        #[arg(long)]
        trigger: Option<String>,
    },
    /// Show buffer length, wrap, match and staging loss
    Status,
    /// Freeze the current buffer
    Stop,
    /// Save a frozen buffer to a new binary file
    Export { path: PathBuf },
    /// Stop and erase this channel's capture
    Clear,
}

fn request(cmd: &Command) -> Result<String> {
    Ok(match cmd {
        Command::Start { trigger: Some(s) } => {
            ensure!((1..=32).contains(&s.len()), "trigger must be 1–32 bytes");
            let encoded: String = s.bytes().map(|b| format!("{b:02x}")).collect();
            format!("start {encoded}")
        }
        Command::Start { trigger: None } => "start".into(),
        Command::Stop => "stop".into(),
        Command::Clear => "clear".into(),
        Command::Status | Command::Export { .. } => "status".into(),
    })
}

fn decode(s: &str, count: usize) -> Result<Vec<u8>> {
    ensure!(
        s.len() == count * 2 && s.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid capture chunk"
    );
    (0..s.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&s[i..i + 2], 16)?))
        .collect()
}

pub fn run(args: &super::Args, cmd: &Command) -> Result<()> {
    ensure!(
        args.via != super::Via::Wifi && args.keys.is_none() && args.host.is_none(),
        "capture management requires local USB"
    );
    let request = request(cmd)?;
    let profile = tznprobe_core::select(args.probe.as_deref())?;
    let usb = profile.usb.context("connect the probe over USB")?;
    ensure!(
        usb.multiplexed(),
        "onboard recording requires ESP32-S3 N16R8"
    );
    let (mut port, identity) = usb.console()?;
    ensure!(
        identity.lines().any(|l| l.trim() == "capture=1"),
        "firmware lacks onboard recording"
    );
    let mut exchange = |op: &str| -> Result<String> {
        let line = shell(
            &mut *port,
            &format!("capture {} {op}", args.uart),
            "capture:",
        )?;
        let result = line
            .split_once("capture:")
            .context("missing capture response")?
            .1
            .lines()
            .next()
            .context("empty capture response")?
            .trim();
        ensure!(
            !result.starts_with("error"),
            "capture {result}: check recorder status and channel availability"
        );
        Ok(result.into())
    };
    let status = exchange(&request)?;
    let mut fields = status.split_whitespace();
    let state = fields.next().context("missing state")?;
    ensure!(
        matches!(state, "empty" | "armed" | "frozen"),
        "invalid state"
    );
    let mut report = serde_json::json!({"state":state,"uart":args.uart});
    for name in ["id", "bytes", "matched", "wrapped", "lost", "gap"] {
        let v = fields
            .next()
            .and_then(|f| f.strip_prefix(&format!("{name}=")))
            .context("invalid status")?
            .parse::<u32>()?;
        report[name] = v.into();
    }
    if let Command::Export { path } = cmd {
        ensure!(state == "frozen", "stop recording before export");
        let size = report["bytes"].as_u64().context("missing size")? as usize;
        ensure!(size <= 1024 * 1024, "oversize capture");
        ensure!(!path.try_exists()?, "destination already exists");
        let mut data = Vec::with_capacity(size);
        while data.len() < size {
            let reply = exchange(&format!("read {} {}", report["id"], data.len()))?;
            data.extend(decode(
                reply
                    .strip_prefix("data ")
                    .context("missing capture data")?,
                (size - data.len()).min(256),
            )?);
        }
        let mut opts = OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut file = opts.create_new(true).write(true).open(path)?;
        file.write_all(&data)?;
        file.sync_all()?;
        report["path"] = serde_json::json!(path);
    }
    if args.json {
        println!("{report}")
    } else {
        println!("{status}")
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literal_never_reaches_shell() {
        assert_eq!(
            request(&Command::Start {
                trigger: Some("a\r;".into())
            })
            .unwrap(),
            "start 610d3b"
        );
        for s in ["".to_string(), "é".repeat(17)] {
            assert!(request(&Command::Start { trigger: Some(s) }).is_err());
        }
    }
    #[test]
    fn exact_binary() {
        assert_eq!(decode("ff00", 2).unwrap(), [255, 0]);
        for s in ["ff", "ffff0", "xx00", "a€", "+f00"] {
            assert!(decode(s, 2).is_err());
        }
    }
}
