//! One detached, user-owned worker per attached UART. A CLI or GUI can start it.
use anyhow::{Context, Result, ensure};
use serialport::SerialPort;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    time::Duration,
};
use tznprobe_core::{Options, list};

pub const WORKER: &str = "--tznprobe-attach-worker";

pub fn start(options: &Options, pair: &str) -> Result<String> {
    spawn(options, Some(pair))
}
pub fn start_session(options: &Options) -> Result<String> {
    spawn(options, None)
}
fn spawn(options: &Options, pair: Option<&str>) -> Result<String> {
    ensure!(!options.monitor, "attach requires a writer");
    let mut command = Command::new(std::env::current_exe()?);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid has no pointers and is async-signal-safe after fork.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 {
                    Err(std::io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .arg(WORKER)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    serde_json::to_writer(child.stdin.take().unwrap(), &(options, pair))?;
    let output = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(BufReader::new(output).lines().next());
    });
    let Ok(Some(Ok(line))) = rx.recv_timeout(Duration::from_secs(35)) else {
        let _ = child.kill();
        let _ = child.wait();
        anyhow::bail!("attachment failed to start")
    };
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    ensure!(line.starts_with("OK "), "{line}");
    Ok(line[3..].into())
}

pub fn worker() {
    let result = run();
    if let Err(e) = result {
        let _ = writeln!(std::io::stdout(), "attachment ended: {e:#}");
    }
}
fn run() -> Result<()> {
    let (mut options, pair): (Options, Option<String>) =
        serde_json::from_reader(std::io::stdin().lock())?;
    let p = &mut options.profile;
    ensure!(
        tznprobe_core::valid_name(&p.alias) && options.uart < p.channels() && !options.monitor,
        "invalid attachment"
    );
    p.usb = list()?
        .into_iter()
        .find(|d| d.serial == p.serial && d.usb.is_some())
        .and_then(|d| d.usb);
    let Some(pair) = pair else {
        let mut session = options.open("session-v1")?;
        println!("OK session-v1");
        std::io::stdout().flush()?;
        let mut buf = [0; 4096];
        loop {
            session.read(&mut buf)?;
        }
    };
    let mut session = options.open("attach")?;
    let mut local = endpoint(&options, &pair)?;
    let mut dropped = 0;
    let mut published = 0;
    let mut next = std::time::Instant::now();
    session.attachment(&local.name, 0)?;
    println!("OK {}", local.name);
    std::io::stdout().flush()?;
    let mut buf = [0; 2048];
    loop {
        let n = session.read(&mut buf)?;
        if n > 0 {
            local.port.set_timeout(Duration::from_millis(20))?;
            let mut remaining = &buf[..n];
            while !remaining.is_empty() {
                match local.port.write(remaining) {
                    Ok(0) => break,
                    Ok(k) => remaining = &remaining[k..],
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                        ) =>
                    {
                        break;
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            dropped += remaining.len() as u64;
        }
        if dropped != published && std::time::Instant::now() >= next {
            session.attachment(&local.name, dropped)?;
            next = std::time::Instant::now() + Duration::from_secs(1);
            published = dropped;
        }
        local.port.set_timeout(Duration::from_millis(2))?;
        match local.port.read(&mut buf) {
            Ok(n) if n > 0 => session.write(&buf[..n])?,
            Err(e)
                if !matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Err(e.into());
            }
            _ => {}
        }
    }
}
struct Endpoint {
    name: String,
    port: Box<dyn SerialPort>,
    #[cfg(unix)]
    slave: serialport::TTYPort,
    #[cfg(unix)]
    _owner: std::fs::File,
}
#[cfg(unix)]
impl Drop for Endpoint {
    fn drop(&mut self) {
        if let Ok(dest) = std::fs::read_link(&self.name)
            && dest.to_str() == self.slave.name().as_deref()
        {
            let _ = std::fs::remove_file(&self.name);
        }
    }
}
#[cfg(unix)]
fn base() -> Result<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no preconditions.
        let uid = unsafe { libc::geteuid() };
        let dev = std::path::PathBuf::from(format!("/dev/tznprobe/{uid}"));
        if dev
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0)
        {
            return Ok(dev);
        }
    }
    Ok(tznprobe_core::home()?.join("ports"))
}
#[cfg(unix)]
fn remove_stale(link: &std::path::Path) -> Result<()> {
    let marker = link.with_extension("owner");
    if let Ok(old) = link.read_link() {
        ensure!(
            std::fs::read_to_string(marker)?.as_str() == old.to_string_lossy(),
            "foreign symlink"
        );
        std::fs::remove_file(link)?;
    }
    Ok(())
}
pub fn cleanup() -> Result<()> {
    #[cfg(unix)]
    {
        let dir = base()?;
        if !dir.exists() {
            return Ok(());
        }
        tznprobe_core::private(&dir)?;
        for entry in dir.read_dir()? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            for i in 0..3 {
                let link = entry.path().join(format!("uart{i}"));
                if let Ok(lock) = std::fs::File::open(link.with_extension("owner"))
                    && lock.try_lock().is_ok()
                {
                    let _ = remove_stale(&link);
                }
            }
        }
    }
    Ok(())
}
#[cfg(unix)]
fn endpoint(options: &Options, _: &str) -> Result<Endpoint> {
    use std::{fs, os::unix::fs::symlink};
    let base = base()?;
    tznprobe_core::private(&base)?;
    let dir = base.join(&options.profile.alias);
    tznprobe_core::private(&dir)?;
    let link = dir.join(format!("uart{}", options.uart));
    let (master, slave) = serialport::TTYPort::pair()?;
    let dest = slave.name().context("no PTY name")?;
    let mut owner = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(link.with_extension("owner"))?;
    tznprobe_core::lock_writer(&owner)?;
    remove_stale(&link)?;
    owner.set_len(0)?;
    owner.write_all(dest.as_bytes())?;
    symlink(dest, &link)?;
    Ok(Endpoint {
        name: link.display().to_string(),
        port: Box::new(master),
        slave,
        _owner: owner,
    })
}
#[cfg(any(windows, test))]
fn com_pair(pair: &str) -> Result<(&str, &str)> {
    let (a, b) = pair
        .split_once(',')
        .context("supply an installed COM pair as COM19,COM20")?;
    ensure!(
        a != b
            && [a, b].iter().all(|s| s
                .strip_prefix("COM")
                .is_some_and(|v| v.parse::<u16>().is_ok_and(|n| n > 0 && n.to_string() == v))),
        "invalid COM pair"
    );
    Ok((a, b))
}
#[cfg(windows)]
fn endpoint(options: &Options, pair: &str) -> Result<Endpoint> {
    let dir = options.profile.dir()?;
    let saved = dir.join(format!("uart{}.com", options.uart));
    let previous;
    let config = if pair.is_empty() {
        previous = std::fs::read_to_string(&saved)
            .context("select an installed virtual COM pair first, e.g. COM19,COM20")?;
        previous.as_str()
    } else {
        pair
    };
    let (a, b) = com_pair(config)?;
    let port = serialport::new(a, options.line.0[0]).open()?;
    if !pair.is_empty() && dir.join("profile.toml").is_file() {
        let tmp = saved.with_extension("com.tmp");
        std::fs::write(&tmp, pair)?;
        std::fs::rename(tmp, saved)?;
    }
    Ok(Endpoint {
        name: b.into(),
        port,
    })
}

#[test]
fn only_distinct_canonical_com_ports() {
    assert_eq!(com_pair("COM19,COM20").unwrap(), ("COM19", "COM20"));
    for bad in [
        "COM1",
        "COM1,COM1",
        "COM0,COM1",
        "COM1,COM01",
        "COM1,COM+1",
        "COM1,tty",
    ] {
        assert!(com_pair(bad).is_err());
    }
}
