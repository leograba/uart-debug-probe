//! Bind recovery storage to a physical USB path. Never choose by drive label.
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::PathBuf,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
mod apple;
#[cfg(target_os = "macos")]
use apple as os;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Recovery {
    pub location: String,
    pub root: PathBuf,
    #[serde(skip_serializing)]
    token: String,
}

impl Recovery {
    pub fn esp(&self) -> bool {
        self.token.starts_with("esp:")
    }
    pub(crate) fn identity(&self) -> Option<&str> {
        self.token.strip_prefix("esp:")
    }
}
pub(crate) fn location(serial: &str) -> Result<String> {
    let mut matches = os::runtime()?
        .into_iter()
        .filter(|(s, _)| serial.eq_ignore_ascii_case(&s.replace(':', "")));
    let (_, port) = matches.next().context("USB location unknown")?;
    ensure!(
        !port.is_empty() && matches.next().is_none(),
        "ambiguous USB location"
    );
    Ok(port)
}

fn info(v: &Recovery) -> Result<()> {
    ensure!(
        v.root.is_absolute()
            && v.root.symlink_metadata()?.is_dir()
            && !v.location.is_empty()
            && !v.token.is_empty(),
        "invalid mount"
    );
    let path = v.root.join("INFO_UF2.TXT");
    ensure!(
        path.symlink_metadata()?.is_file(),
        "invalid BOOTSEL metadata"
    );
    let mut text = String::new();
    File::open(path)?.take(4097).read_to_string(&mut text)?;
    let ids: Vec<_> = text
        .lines()
        .filter(|l| l.starts_with("Board-ID:"))
        .collect();
    ensure!(
        text.len() <= 4096 && ids == ["Board-ID: RPI-RP2"],
        "expected RP2040 ROM"
    );
    Ok(())
}

pub fn recovery() -> Result<Vec<Recovery>> {
    let mut list = os::volumes()?;
    list.retain(|v| info(v).is_ok());
    let ports = match serialport::available_ports() {
        Ok(p) => p,
        Err(_) if !list.is_empty() => return Ok(list),
        Err(e) => return Err(e.into()),
    };
    for port in ports {
        let serialport::SerialPortType::UsbPort(info) = port.port_type else {
            continue;
        };
        if (info.vid, info.pid) != (0x303a, 0x1001) || port.port_name.starts_with("/dev/tty.") {
            continue;
        }
        let Some(raw) = info.serial_number else {
            continue;
        };
        let id = raw.replace(':', "").to_ascii_lowercase();
        if id.len() != 12 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        if let Ok(location) = location(&id) {
            list.push(Recovery {
                location,
                root: port.port_name.into(),
                token: format!("esp:{id}"),
            });
        }
    }
    Ok(list)
}
pub fn select_recovery(port: &str) -> Result<Recovery> {
    let mut found = recovery()?.into_iter().filter(|v| v.location == port);
    let item = found
        .next()
        .context("no verified recovery interface here. Check the USB cable and recovery mode")?;
    ensure!(found.next().is_none(), "ambiguous recovery mount");
    Ok(item)
}

#[cfg(unix)]
fn open(v: &Recovery) -> Result<File> {
    use std::os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawFd, FromRawFd},
    };
    let dir = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(&v.root)?;
    ensure!(
        &select_recovery(&v.location)? == v,
        "BOOTSEL mapping changed"
    );
    let held = dir.metadata()?;
    let live = v.root.symlink_metadata()?;
    ensure!(
        held.dev() == live.dev() && held.ino() == live.ino() && live.is_dir(),
        "mount changed"
    );
    // SAFETY: dir stays open, name is a fixed NUL-terminated leaf, and a successful fd is owned once.
    unsafe {
        let fd = libc::openat(
            dir.as_raw_fd(),
            c"TZNPROBE.UF2".as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
            0o600 as libc::c_uint,
        );
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(File::from_raw_fd(fd))
    }
}
#[cfg(windows)]
fn open(v: &Recovery) -> Result<File> {
    ensure!(
        &select_recovery(&v.location)? == v,
        "BOOTSEL mapping changed"
    );
    // The root is a volume GUID, never a recycled drive letter.
    Ok(fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(v.root.join("TZNPROBE.UF2"))?)
}

pub(crate) fn write(v: &Recovery, image: &crate::Image) -> Result<Option<std::io::Error>> {
    ensure!(
        v.esp() == image.metadata().esp(),
        "wrong firmware for recovery interface"
    );
    if let Some(id) = v.identity() {
        super::esp::write(v, id, image.bytes())?;
        return Ok(None);
    }
    let mut file = open(v)?;
    file.write_all(image.bytes())
        .context("incomplete write, use manual BOOTSEL recovery")?;
    // ROM can disappear on the last block. Only a verified reboot can establish success.
    Ok(file.sync_all().err())
}

#[cfg(any(windows, target_os = "macos"))]
fn output(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    use std::{
        process::{Command, Stdio},
        time::Duration,
    };
    use wait_timeout::ChildExt;
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let pipe = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut data = Vec::new();
        pipe.take(32 * 1024 * 1024)
            .read_to_end(&mut data)
            .map(|_| data)
    });
    let Some(status) = child.wait_timeout(Duration::from_secs(12))? else {
        let _ = child.kill();
        let _ = child.wait();
        anyhow::bail!("USB discovery timed out")
    };
    ensure!(status.success(), "USB discovery failed");
    Ok(reader
        .join()
        .map_err(|_| anyhow::anyhow!("USB discovery interrupted"))??)
}
#[test]
fn reject_other_rom_ids() {
    let temp = tempfile::tempdir().unwrap();
    let v = Recovery {
        location: "usb".into(),
        token: "token".into(),
        root: temp.path().to_owned(),
    };
    for (id, ok) in [
        ("RPI-RP2", true),
        ("RP2350", false),
        ("RPI-RP2\nBoard-ID: OTHER", false),
    ] {
        fs::write(v.root.join("INFO_UF2.TXT"), format!("Board-ID: {id}\r\n")).unwrap();
        assert_eq!(info(&v).is_ok(), ok);
    }
}
