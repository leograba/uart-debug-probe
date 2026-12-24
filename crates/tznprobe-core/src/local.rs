//! Per-user session leases. Control data never shares the UART byte stream.
use super::{home, valid_name};
use anyhow::{Result, ensure};
use interprocess::local_socket::{
    GenericFilePath, GenericNamespaced, Listener, ListenerNonblockingMode, ListenerOptions, Name,
    Stream, prelude::*,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    time::Duration,
};
fn path(serial: &str, uart: u8) -> Result<PathBuf> {
    ensure!(
        valid_name(serial) && (uart < 3 || uart == 255),
        "invalid session identity"
    );
    Ok(home()?.join(format!(".{serial}-{uart}.lease")))
}
#[derive(Serialize, Deserialize)]
struct Record {
    name: String,
    secret: [u8; 32],
    pub status: String,
    #[serde(default)]
    protocol: u8,
    #[serde(default)]
    host: Option<String>,
}
impl Record {
    fn endpoint(&self) -> Result<Name<'_>> {
        if cfg!(windows) {
            Ok(self.name.as_str().to_ns_name::<GenericNamespaced>()?)
        } else {
            Ok(self.name.as_str().to_fs_name::<GenericFilePath>()?)
        }
    }
}
fn record(serial: &str, uart: u8) -> Result<Record> {
    let path = path(serial, uart)?;
    let f = fs::File::open(path.with_extension("lock"))?;
    ensure!(
        matches!(f.try_lock_shared(), Err(fs::TryLockError::WouldBlock)),
        "inactive session"
    );
    Ok(serde_json::from_reader(fs::File::open(path)?)?)
}
pub fn status(serial: &str, uart: u8) -> Option<String> {
    if uart >= 3 {
        return None;
    }
    record(serial, uart).ok().map(|r| r.status)
}
pub fn subscribe(serial: &str, uart: u8, detach: bool) -> Result<Stream> {
    ensure!(uart < 3, "invalid session channel");
    let r = record(serial, uart)?;
    let mut conn = Stream::connect(r.endpoint()?)?;
    conn.write_all(&r.secret)?;
    conn.write_all(&[u8::from(detach)])?;
    conn.set_nonblocking(true)?;
    Ok(conn)
}
pub fn worker_id(opts: &crate::Options) -> Result<String> {
    let r = record(&opts.profile.serial, opts.uart)?;
    ensure!(r.protocol == 1, "start a programmable session first");
    Ok(identity(&r))
}
fn identity(r: &Record) -> String {
    openssl::sha::sha256(&r.secret)[..16]
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
pub fn connect_worker(opts: &crate::Options, op: u8) -> Result<Stream> {
    connect_scoped(opts, op, None)
}
pub fn connect_scoped(opts: &crate::Options, op: u8, expected: Option<&str>) -> Result<Stream> {
    let r = record(&opts.profile.serial, opts.uart)?;
    ensure!(r.protocol == 1, "start a programmable session first");
    ensure!(
        expected.is_none_or(|k| k == identity(&r)),
        "session changed"
    );
    ensure!(
        !r.status.starts_with("wifi ") || opts.profile.host == r.host,
        "session host mismatch"
    );
    ensure!(
        opts.via == crate::Via::Auto
            || r.status.starts_with(if opts.via == crate::Via::Usb {
                "usb "
            } else {
                "wifi "
            }),
        "session transport mismatch"
    );
    let mut conn = Stream::connect(r.endpoint()?)?;
    conn.write_all(&r.secret)?;
    conn.write_all(&[op])?;
    conn.set_nonblocking(true)?;
    let end = std::time::Instant::now() + Duration::from_secs(2);
    let mut ack = [0; 1];
    while std::time::Instant::now() < end {
        if tznprobe_transport::read_some(&mut conn, &mut ack)? == 1 {
            ensure!(ack == [1], "worker busy");
            return Ok(conn);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    anyhow::bail!("worker handshake timed out")
}

struct Pending {
    watch: bool,
    stream: Stream,
    bytes: Vec<u8>,
    deadline: std::time::Instant,
}
pub struct Lease {
    pending: Option<Pending>,
    path: PathBuf,
    record: Record,
    listener: Listener,
    watchers: Vec<Stream>,
    _lock: fs::File,
}
impl Lease {
    pub fn begin(serial: &str, uart: u8, status: String, host: Option<String>) -> Result<Self> {
        let path = path(serial, uart)?;
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))?;
        lock_writer(&file)?;
        if path.try_exists()? {
            fs::remove_file(&path)?;
        }
        let mut secret = [0; 32];
        openssl::rand::rand_bytes(&mut secret)?;
        let name = if cfg!(windows) {
            format!("tznprobe-{}", std::process::id()) + &format!("-{serial}-{uart}")
        } else {
            home()?
                .join(format!(".{serial}-{uart}.sock"))
                .to_string_lossy()
                .into_owned()
        };
        let record = Record {
            name,
            secret,
            protocol: u8::from(matches!(
                status.as_str(),
                "usb session-v1" | "wifi session-v1"
            )),
            status,
            host,
        };
        let listener = ListenerOptions::new()
            .name(record.endpoint()?)
            .try_overwrite(true)
            .create_sync()?;
        listener.set_nonblocking(ListenerNonblockingMode::Accept)?;
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec(&record)?)?;
        fs::rename(tmp, &path)?;
        Ok(Self {
            path,
            _lock: file,
            record,
            listener,
            watchers: vec![],
            pending: None,
        })
    }
    pub fn update(&mut self, detail: &str) -> Result<()> {
        let via = self
            .record
            .status
            .split_whitespace()
            .next()
            .unwrap_or("unknown");
        self.record.status = format!("{via} attach {detail}");
        let temp = self.path.with_extension("tmp");
        fs::write(&temp, serde_json::to_vec(&self.record)?)?;
        fs::rename(temp, &self.path)?;
        Ok(())
    }
    pub fn acknowledge(&mut self, mut client: Stream, watch: bool) {
        if client.write_all(&[1]).is_ok() && watch {
            self.watchers.push(client);
        }
    }
    pub fn command(&mut self) -> Option<(Stream, Vec<u8>, bool)> {
        let mut p = self.pending.take()?;
        if std::time::Instant::now() >= p.deadline {
            return None;
        }
        let mut buf = [0; crate::automation::MAX_WRITE + 2];
        let n = tznprobe_transport::read_some(&mut p.stream, &mut buf).ok()?;
        p.bytes.extend_from_slice(&buf[..n]);
        if p.bytes.len() >= 2 {
            let size = u16::from_be_bytes([p.bytes[0], p.bytes[1]]) as usize;
            if size == 0 || size > crate::automation::MAX_WRITE || p.bytes.len() > size + 2 {
                return None;
            }
            if p.bytes.len() == size + 2 {
                return Some((p.stream, p.bytes.split_off(2), p.watch));
            }
        }
        self.pending = Some(p);
        None
    }
    pub fn poll(&mut self, data: &[u8]) -> Result<()> {
        if let Ok(mut conn) = self.listener.accept()
            && conn.set_nonblocking(true).is_ok()
        {
            let mut request = [0; 33];
            let mut pos = 0;
            let deadline = std::time::Instant::now() + Duration::from_millis(40);
            while pos < request.len() && std::time::Instant::now() < deadline {
                match conn.read(&mut request[pos..]) {
                    Ok(0) => break,
                    Ok(n) => pos += n,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(1))
                    }
                    Err(_) => break,
                }
            }
            if pos == request.len() && request[..32] == self.record.secret {
                if request[32] == 1 {
                    return Err(Detached.into());
                }
                let managed = self.record.protocol == 1;
                self.watchers
                    .retain_mut(|w| matches!(tznprobe_transport::read_some(w, &mut [0]), Ok(0)));
                let room = self.watchers.len()
                    + usize::from(self.pending.as_ref().is_some_and(|p| p.watch))
                    < 4;
                match request[32] {
                    5 if managed && conn.write_all(&[1]).is_ok() => return Err(Detached.into()),
                    0 if room => self.watchers.push(conn),
                    2 | 4
                        if managed
                            && (request[32] == 2 || room)
                            && self.pending.is_none()
                            && conn.write_all(&[1]).is_ok() =>
                    {
                        self.pending = Some(Pending {
                            watch: request[32] == 4,
                            stream: conn,
                            bytes: vec![],
                            deadline: std::time::Instant::now() + Duration::from_secs(2),
                        });
                    }
                    3 if managed && room && conn.write_all(&[1]).is_ok() => {
                        self.watchers.push(conn)
                    }
                    0 => {}
                    _ => {
                        let _ = conn.write_all(&[0]);
                    }
                }
            }
        }
        if !data.is_empty() {
            self.watchers.retain_mut(|w| w.write_all(data).is_ok());
        }
        Ok(())
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[derive(Debug)]
pub struct Detached;
impl std::fmt::Display for Detached {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("detached")
    }
}
impl std::error::Error for Detached {}

pub fn lock_writer(file: &fs::File) -> Result<()> {
    let end = std::time::Instant::now() + Duration::from_millis(150);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(fs::TryLockError::WouldBlock) => anyhow::bail!("UART already in use"),
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
    }
}

// Separate namespace from UART leases. No observer or detach commands here.
pub(crate) fn mux_connect(serial: &str, channel: u8) -> Result<Stream> {
    let r = record(serial, 255)?;
    ensure!(r.status == "mux-v1", "unexpected worker");
    let mut stream = Stream::connect(r.endpoint()?)?;
    stream.write_all(&r.secret)?;
    stream.write_all(&[channel])?;
    stream.set_nonblocking(true)?;
    Ok(stream)
}
impl Lease {
    pub(crate) fn mux_accept(&self) -> Result<Option<(Stream, [u8; 32])>> {
        match self.listener.accept() {
            Ok(s) => {
                s.set_nonblocking(true)?;
                Ok(Some((s, self.record.secret)))
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}
