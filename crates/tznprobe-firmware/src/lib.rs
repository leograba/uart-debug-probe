//! User-initiated, USB-only firmware management shared by both host apps.
mod image;
mod platform;
mod release;

use anyhow::{Context, Result, bail, ensure};
pub use image::{Image, Metadata};
pub use platform::{Recovery, recovery, select_recovery};
pub use release::{Release, latest};
use semver::Version;
use serde::Serialize;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tznprobe_transport::{Usb, discover, shell};

pub const STEPS: [&str; 4] = [
    "Use the original Raspberry Pi Pico W (RP2040). Disconnect targets, close UART and Wi-Fi sessions and unplug USB.",
    "Hold the white BOOTSEL button near the USB connector while plugging in a USB data cable. Release the button.",
    "Mount RPI-RP2 if needed. Refresh recovery drives. Confirm the board and USB location before flashing.",
    "Leave USB connected until the probe restarts and its firmware is verified. To exit recovery without flashing, unplug and reconnect without pressing BOOTSEL.",
];

/// Cancellation and the start of the disruptive phase are mutually exclusive.
#[derive(Clone)]
pub struct Progress {
    state: Arc<AtomicU8>,
    send: Arc<dyn Fn(&str) + Send + Sync>,
}
impl Progress {
    pub fn new(send: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Self {
            state: Arc::default(),
            send: Arc::new(send),
        }
    }
    /// Keep cancellation control without retaining the worker's event channel.
    pub fn control(&self) -> Self {
        Self {
            state: self.state.clone(),
            send: Arc::new(|_| {}),
        }
    }
    pub fn cancel(&self) -> bool {
        self.change(1)
    }
    pub fn locked(&self) -> bool {
        self.state.load(Ordering::Acquire) == 2
    }
    fn change(&self, n: u8) -> bool {
        self.state
            .compare_exchange(0, n, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    fn check(&self) -> Result<()> {
        ensure!(self.state.load(Ordering::Acquire) != 1, "cancelled");
        Ok(())
    }
    fn begin(&self) -> Result<()> {
        ensure!(self.change(2), "cancelled or already started");
        Ok(())
    }
    fn report(&self, s: &str) {
        (self.send)(s)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Installed {
    pub version: Version,
    pub revision: String,
    pub variant: String,
    pub serial: String,
    pub location: String,
}
impl Installed {
    fn parse(status: &str, serial: String, location: String) -> Result<Self> {
        let line = status
            .lines()
            .find_map(|l| {
                l.strip_prefix("UART Debug Probe ")
                    .or_else(|| l.strip_prefix("tznprobe "))
            })
            .context("unrecognized firmware status")?;
        let mut fields = line.split_ascii_whitespace();
        let version = Version::parse(fields.next().context("missing version")?)?;
        let revision = fields
            .next()
            .and_then(|f| f.strip_prefix("rev="))
            .context("missing revision")?
            .to_string();
        let variant = fields
            .next()
            .and_then(|f| f.strip_prefix("image="))
            .context("missing image type")?
            .to_string();
        ensure!(
            matches!(variant.as_str(), "normal" | "guarded") && !revision.is_empty(),
            "unexpected firmware"
        );
        Ok(Self {
            version,
            revision,
            variant,
            serial,
            location,
        })
    }
    pub fn comparison(&self, meta: &Metadata) -> &'static str {
        use std::cmp::Ordering::*;
        match meta.version.cmp(&self.version) {
            Greater => "update available",
            Less => "downgrade",
            Equal if meta.revision == self.revision && self.variant == "normal" => "current",
            Equal => "same version, different build",
        }
    }
    fn usb(&self) -> Result<Usb> {
        discover()?
            .into_iter()
            .find(|u| u.serial == self.serial)
            .context("probe disconnected")
    }
    fn console(&self) -> Result<Box<dyn serialport::SerialPort>> {
        let usb = self.usb()?;
        let (mut c, status) = usb.console()?;
        ensure!(
            &Self::parse(
                &status,
                usb.serial.clone(),
                platform::location(&usb.serial)?
            )? == self,
            "USB location or firmware changed"
        );
        idle(&status, &shell(&mut *c, "sessions", "UART1 owner=")?)?;
        ensure!(
            (0..2).all(|i| tznprobe_core::status(&usb.serial, i).is_none()),
            "detach local sessions first"
        );
        usb.verify()?;
        Ok(c)
    }
    fn enter(&self, p: &Progress) -> Result<Recovery> {
        let mut c = self.console()?;
        p.begin()?;
        p.report("Entering BOOTSEL over USB");
        c.write_all(b"bootsel\r")?;
        let end = Instant::now() + Duration::from_millis(500);
        let mut reply = Vec::new();
        let mut buf = [0; 128];
        while Instant::now() < end && reply.len() < 2048 {
            let Ok(n) = tznprobe_transport::read_some(&mut *c, &mut buf) else {
                break;
            };
            reply.extend_from_slice(&buf[..n]);
            ensure!(
                !reply.windows(5).any(|w| w == b"busy:"),
                "device busy, close UART sessions, diagnostics and fixtures"
            );
        }
        wait(if cfg!(windows){60}else{35},||select_recovery(&self.location))
            .context("BOOTSEL not confirmed. Check for busy sessions or mount RPI-RP2 and refresh recovery drives")
    }
    pub fn bootsel(&self, p: &Progress) -> Result<Recovery> {
        self.enter(p)
    }
}

fn idle(status: &str, sessions: &str) -> Result<()> {
    ensure!(
        !status.split_whitespace().any(|v| v == "fixture_busy=1"),
        "fixture active. Drain workers, release timed signals and safely switch off supplies on both channels before maintenance"
    );
    ensure!(
        status.lines().any(|s| s.ends_with(" mode=live"))
            && (0..2).all(|i| status
                .lines()
                .any(|s| s.starts_with(&format!("UART{i} dtr=0 active=0 ")))
                && sessions
                    .lines()
                    .any(|s| s.starts_with(&format!("UART{i} owner=none monitor=0 ")))),
        "close both UARTs, monitors and diagnostics first"
    );
    Ok(())
}
pub fn installed(alias: Option<&str>) -> Result<Installed> {
    let usb = tznprobe_core::select(alias)?
        .usb
        .context("connect the probe by USB")?;
    let (_, status) = usb.console()?;
    let location = platform::location(&usb.serial)?;
    Installed::parse(&status, usb.serial, location)
}

#[derive(Debug, Clone, Serialize)]
pub enum Target {
    Running(Installed),
    Manual(Recovery),
}
impl Target {
    pub fn description(&self) -> String {
        match self {
            Self::Running(i) => format!(
                "USB {} at {} · {} {} ({})",
                i.serial, i.location, i.variant, i.version, i.revision
            ),
            Self::Manual(v) => format!(
                "RP2040 at {} · {} · model and installed version unknown",
                v.location,
                v.root.display()
            ),
        }
    }
    pub fn preflight(&self) -> Result<()> {
        match self {
            Self::Running(i) => {
                i.console()?;
            }
            Self::Manual(v) => {
                ensure!(&select_recovery(&v.location)? == v, "BOOTSEL drive changed")
            }
        }
        Ok(())
    }
    pub fn flash(&self, image: Image, approval: Approval, p: &Progress) -> Result<Installed> {
        approval.validate(self, image.metadata())?;
        let (v, serial) = match self {
            Self::Running(i) => (i.enter(p)?, Some(i.serial.as_str())),
            Self::Manual(v) => {
                p.begin()?;
                (v.clone(), None)
            }
        };
        let meta = image.metadata().clone();
        p.report("Writing verified UF2. Keep USB connected");
        let port = v.location.clone();
        let started = Instant::now();
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(platform::write(&v, &image));
        });
        let sync_error = rx
            .recv_timeout(Duration::from_secs(60))
            .context("write status unknown. Do not retry automatically")??;
        p.report("Waiting for the USB console and checking the running image");
        wait(if cfg!(windows) { 75 } else { 45 }, || {
            verify(&port, serial, &meta, started)
        })
        .with_context(|| match sync_error {
            Some(e) => format!(
                "write may be incomplete ({e}). Firmware unconfirmed, check USB before retrying"
            ),
            None => "firmware unconfirmed, check USB before retrying".to_string(),
        })
    }
}

#[derive(Default, Clone, Copy)]
pub struct Approval {
    pub pico_w: bool,
    pub reinstall: bool,
    pub downgrade: bool,
}
impl Approval {
    pub fn validate(&self, target: &Target, meta: &Metadata) -> Result<()> {
        match target {
            Target::Manual(_) => ensure!(
                self.pico_w,
                "confirm the original RP2040 Pico W. The ROM cannot identify the W model"
            ),
            Target::Running(i) => {
                ensure!(i.version.major == 2, "unknown installed pairing layout");
                ensure!(
                    meta.version != i.version || self.reinstall,
                    "same version, confirm reinstallation"
                );
                ensure!(
                    meta.version >= i.version || self.downgrade,
                    "older version, confirm downgrade"
                );
            }
        }
        Ok(())
    }
}

fn verify(
    port: &str,
    serial: Option<&str>,
    meta: &Metadata,
    started: Instant,
) -> Result<Installed> {
    for usb in discover()? {
        if serial.is_some_and(|s| s != usb.serial)
            || platform::location(&usb.serial).as_deref().ok() != Some(port)
        {
            continue;
        }
        let (mut c, status) = usb.console()?;
        let i = Installed::parse(&status, usb.serial.clone(), port.into())?;
        let uptime = status
            .split_ascii_whitespace()
            .find_map(|field| field.strip_prefix("uptime_ms=")?.parse::<u128>().ok())
            .context("missing uptime")?;
        ensure!(
            uptime <= started.elapsed().as_millis(),
            "probe has not restarted"
        );
        ensure!(
            i.comparison(meta) == "current" && status.lines().any(|s| s.ends_with(" mode=live")),
            "unexpected running firmware"
        );
        let report = shell(&mut *c, "firmware", "TZNPROBE-UF2/")?;
        ensure!(
            report.lines().any(|s| s == meta.descriptor()),
            "firmware descriptor mismatch"
        );
        usb.verify()?;
        ensure!(platform::location(&usb.serial)? == port, "USB path changed");
        return Ok(i);
    }
    bail!("no matching USB probe at {port}")
}
fn wait<T>(seconds: u64, mut check: impl FnMut() -> Result<T>) -> Result<T> {
    let end = Instant::now() + Duration::from_secs(seconds);
    loop {
        match check() {
            Ok(v) => return Ok(v),
            Err(e) if Instant::now() >= end => return Err(e),
            Err(_) => thread::sleep(Duration::from_millis(350)),
        }
    }
}
#[cfg(test)]
mod tests;
