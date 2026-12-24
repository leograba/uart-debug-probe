pub mod analysis;
mod automation;
pub mod control;
pub mod history;
mod local;
mod mux;
pub use mux::worker as mux_worker;
mod profiles;
mod recorder;
pub mod workflow;
pub use recorder::recording_failed;
mod tunnel;
use anyhow::{Context, Result, bail, ensure};
use interprocess::local_socket::Stream;
pub use local::{lock_writer, status, worker_id};
pub use profiles::*;
use std::{path::PathBuf, thread, time::Duration};
pub use tznprobe_transport::Line;
use tznprobe_transport::{Port, Wifi, read_some, serial, shell};

#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum Via {
    #[default]
    Auto,
    Usb,
    Wifi,
}
impl std::str::FromStr for Via {
    type Err = String;
    fn from_str(v: &str) -> std::result::Result<Self, String> {
        match v {
            "auto" => Ok(Self::Auto),
            "usb" => Ok(Self::Usb),
            "wifi" => Ok(Self::Wifi),
            _ => Err("expected auto, usb or wifi".into()),
        }
    }
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub profile: Profile,
    pub via: Via,
    pub uart: u8,
    pub line: Line,
    pub monitor: bool,
    #[serde(default)]
    pub private: bool,
    pub keys: Option<PathBuf>,
}
impl Options {
    pub fn via(&self) -> Via {
        if self.via != Via::Auto {
            return self.via;
        }
        if self.profile.usb.is_some()
            && (!self.monitor
                || status(&self.profile.serial, self.uart).is_some_and(|s| s.starts_with("usb")))
        {
            Via::Usb
        } else {
            Via::Wifi
        }
    }
    pub fn detach(&self) -> Result<()> {
        let id = &self.profile.serial;
        local::subscribe(id, self.uart, true)?;
        for _ in 0..100 {
            if status(id, self.uart).is_none() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(20));
        }
        bail!("detach timeout")
    }
    pub fn open(&self, kind: &str) -> Result<Session> {
        ensure!(
            self.uart < self.profile.channels(),
            "UART unavailable on this probe"
        );
        let p = &self.profile;
        let i = self.uart as usize;
        let via = self.via();
        let lease = if !self.monitor {
            Some(local::Lease::begin(
                &p.serial,
                self.uart,
                format!("{} {kind}", if via == Via::Usb { "usb" } else { "wifi" }),
                p.host.clone(),
            )?)
        } else {
            None
        };
        if self.monitor && status(&p.serial, self.uart).is_some_and(|s| s.ends_with(" session-v1"))
        {
            return Ok(Session {
                port: None,
                recording: None,
                watch: Some(local::connect_worker(self, 3)?),
                lease: None,
                monitor: true,
            });
        }
        let mut port = if via == Via::Usb {
            if self.monitor {
                ensure!(
                    status(&p.serial, self.uart).is_some_and(|s| s.starts_with("usb")),
                    "local monitor requires a tznprobe USB writer"
                );
                return Ok(Session {
                    port: None,
                    recording: None,
                    watch: Some(local::subscribe(&p.serial, self.uart, false)?),
                    lease,
                    monitor: true,
                });
            }
            let usb = p.usb.as_ref().context("USB unavailable")?;
            usb.verify()?;
            if usb.multiplexed() {
                mux::open(usb, self.uart)?
            } else {
                // An exclusive console may already be running diagnostics. Never
                // steal it or drop its DTR. Firmware always enforces ownership.
                let console = serial(&usb.ports[0], 115200).ok();
                let port = serial(&usb.ports[i + 1], self.line.0[0])?;
                thread::sleep(Duration::from_millis(60));
                if let Some(mut console) = console {
                    let sessions = shell(&mut *console, "sessions", "UART1 owner=")?;
                    ensure!(
                        sessions.contains(&format!("UART{i} owner=usb")),
                        "UART busy or not granted"
                    );
                }
                Port::Usb(port)
            }
        } else {
            let k = key(
                &self.keys.clone().unwrap_or(p.dir()?),
                endpoint(self.uart, self.monitor)?,
            )?;
            let number = (if self.monitor { 4100 } else { 4000 }) + i as u16;
            Port::Wifi(Wifi::connect(
                p.host.as_deref().context("no wireless profile")?,
                number,
                k,
            )?)
        };
        if !self.monitor {
            port.configure(self.line)?;
        }
        Ok(Session {
            recording: if self.private || self.monitor {
                None
            } else {
                recorder::Recorder::start(
                    p.alias.clone(),
                    self.uart,
                    if via == Via::Usb { "usb" } else { "wifi" },
                )
            },
            port: Some(port),
            watch: None,
            lease,
            monitor: self.monitor,
        })
    }
}

pub struct Session {
    recording: Option<recorder::Recorder>,
    port: Option<Port>,
    watch: Option<Stream>,
    lease: Option<local::Lease>,
    monitor: bool,
}
impl Session {
    pub fn attachment(&mut self, name: &str, drops: u64) -> Result<()> {
        self.lease
            .as_mut()
            .context("writer required")?
            .update(&format!("{name} drops={drops}"))
    }
    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        if let Some(w) = self.watch.as_mut() {
            let n = read_some(w, buf)?;
            if n == 0 {
                thread::sleep(Duration::from_millis(5))
            }
            return Ok(n);
        }
        let n = self.port.as_mut().unwrap().read(buf)?;
        if let Some(r) = &mut self.recording {
            r.receive(&buf[..n]);
        }
        if let Some(l) = &mut self.lease {
            l.poll(&buf[..n])?;
            if let Some((client, bytes, watch)) = l.command() {
                self.port
                    .as_mut()
                    .context("writer disconnected")?
                    .write(&bytes)?;
                l.acknowledge(client, watch);
            }
        }
        Ok(n)
    }
    pub fn write(&mut self, buf: &[u8]) -> Result<()> {
        ensure!(!self.monitor, "monitor is read-only");
        self.port.as_mut().unwrap().write(buf)
    }
    pub fn control(&mut self, cmd: u8, v: u32) -> Result<u32> {
        if self.monitor {
            return Ok(v);
        }
        self.port.as_mut().unwrap().control(cmd, v)
    }
}
pub use tunnel::serve;

pub fn diagnose(p: &Profile) -> String {
    use std::net::ToSocketAddrs;
    let usb = match &p.usb {
        Some(u) => match u.console() {
            Ok(_) => "ready".to_string(),
            Err(e) => format!("{e:#}"),
        },
        None => "disconnected".into(),
    };
    let wifi = match &p.host {
        Some(host) => match (host.as_str(), 4000)
            .to_socket_addrs()
            .map(|mut a| a.any(|v| v.is_ipv4()))
        {
            Ok(true) => "IPv4 resolved",
            _ => "resolution failed",
        },
        None => "no saved host",
    };
    format!(
        "USB console: {usb}. Wi-Fi: {wifi}. Windows virtual ports require an installed COM pair."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transport_selection() {
        let mut options = Options::default();
        assert_eq!(options.via(), Via::Wifi);
        options.profile.usb = Some(tznprobe_transport::Usb {
            serial: "abc".into(),
            ports: Default::default(),
        });
        assert_eq!(options.via(), Via::Usb);
        options.via = Via::Wifi;
        assert_eq!(options.via(), Via::Wifi);
        options.via = Via::Usb;
        options.profile.usb = None;
        assert_eq!(options.via(), Via::Usb);
    }
    #[test]
    fn aliases_are_single_components() {
        assert!(valid_name("lab-03"));
        for name in ["", "foo/bar", "..", ".", "../id", "dir\\x", "q:", "a b"] {
            assert!(!valid_name(name));
        }
    }
}
