//! Local protocol v1. A command owns the worker until acknowledgement or timeout.
//! Never retry a write whose acknowledgement may have been lost.
use crate::{Options, local};
use anyhow::{Result, bail, ensure};
use std::{
    io::{ErrorKind, Write},
    thread,
    time::{Duration, Instant},
};
use tznprobe_transport::read_some;

pub const MAX_WRITE: usize = 4096;
impl Options {
    pub fn stop_session(&self) -> Result<()> {
        ensure!(!self.monitor, "monitor is read-only");
        local::connect_worker(self, 5)?;
        for _ in 0..200 {
            if local::status(&self.profile.serial, self.uart).is_none() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(20));
        }
        bail!("worker shutdown unconfirmed")
    }
    pub fn send(&self, data: &[u8]) -> Result<()> {
        self.send_scoped(data, None)
    }
    pub fn send_scoped(&self, data: &[u8], expected: Option<&str>) -> Result<()> {
        self.transmit(data, 2, expected).map(drop)
    }
    fn transmit(
        &self,
        data: &[u8],
        op: u8,
        expected: Option<&str>,
    ) -> Result<interprocess::local_socket::Stream> {
        ensure!(!self.monitor, "monitor is read-only");
        ensure!(
            (1..=MAX_WRITE).contains(&data.len()),
            "expected 1..4096 bytes"
        );
        let mut stream = local::connect_scoped(self, op, expected)?;
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut frame = (data.len() as u16).to_be_bytes().to_vec();
        frame.extend_from_slice(data);
        let mut bytes = frame.as_slice();
        while !bytes.is_empty() {
            ensure!(Instant::now() < deadline, "send timed out");
            match stream.write(bytes) {
                Ok(0) => bail!("worker closed"),
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2))
                }
                Err(e) => return Err(e.into()),
            }
        }
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut ack = [0; 1];
        while Instant::now() < deadline {
            match read_some(&mut stream, &mut ack) {
                Ok(0) => thread::sleep(Duration::from_millis(2)),
                Ok(_) if ack == [1] => return Ok(stream),
                _ => break,
            }
        }
        bail!("write outcome unknown, do not retry automatically")
    }
    pub fn expect(&self, send: Option<&[u8]>, needle: &[u8], timeout: Duration) -> Result<Vec<u8>> {
        self.expect_scoped(send, needle, timeout, None)
    }
    pub fn expect_scoped(
        &self,
        send: Option<&[u8]>,
        needle: &[u8],
        timeout: Duration,
        expected: Option<&str>,
    ) -> Result<Vec<u8>> {
        ensure!((1..=1024).contains(&needle.len()), "expected 1..1024 bytes");
        ensure!(
            !timeout.is_zero() && timeout <= Duration::from_secs(300),
            "invalid timeout"
        );
        let mut stream = match send {
            Some(bytes) => self.transmit(bytes, 4, expected)?,
            None => local::connect_scoped(self, 3, expected)?,
        };
        let end = Instant::now() + timeout;
        let mut data = Vec::new();
        let mut buf = [0; 2048];
        while Instant::now() < end {
            let n = read_some(&mut stream, &mut buf)?;
            if n == 0 {
                thread::sleep(Duration::from_millis(2));
                continue;
            }
            let offset = data.len().saturating_sub(needle.len() - 1);
            data.extend_from_slice(&buf[..n.min(65536 - data.len())]);
            if let Some(i) = data[offset..]
                .windows(needle.len())
                .position(|w| w == needle)
            {
                data.truncate(offset + i + needle.len());
                return Ok(data);
            }
            ensure!(data.len() < 65536, "expect exceeded 64 KiB");
        }
        bail!("expect timed out")
    }
}
