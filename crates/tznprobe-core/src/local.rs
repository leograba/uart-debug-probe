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
    ensure!(valid_name(serial) && uart < 2, "invalid session identity");
    Ok(home()?.join(format!(".{serial}-{uart}.lease")))
}
#[derive(Serialize, Deserialize)]
struct Record {
    name: String,
    secret: [u8; 32],
    pub status: String,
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
    record(serial, uart).ok().map(|r| r.status)
}
pub fn subscribe(serial: &str, uart: u8, detach: bool) -> Result<Stream> {
    let r = record(serial, uart)?;
    let mut conn = Stream::connect(r.endpoint()?)?;
    conn.write_all(&r.secret)?;
    conn.write_all(&[u8::from(detach)])?;
    conn.set_nonblocking(true)?;
    Ok(conn)
}
pub struct Lease {
    path: PathBuf,
    record: Record,
    listener: Listener,
    watchers: Vec<Stream>,
    _lock: fs::File,
}
impl Lease {
    pub fn begin(serial: &str, uart: u8, status: String) -> Result<Self> {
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
            status,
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
                if self.watchers.len() < 4 {
                    self.watchers.push(conn);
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
