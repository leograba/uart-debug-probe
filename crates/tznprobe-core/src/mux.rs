//! A short-lived worker owns the physical CDC port. Each authenticated
//! local connection is bound to exactly one channel until EOF.
use super::local;
use anyhow::{Context, Result, bail, ensure};
use interprocess::local_socket::Stream;
use serialport::SerialPort;
use std::{
    io::Write,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tznprobe_protocol::mux::*;
use tznprobe_transport::{Multiplexed, Port, Usb, discover, read_some, serial};
const WORKER: &str = "--internal-usb-mux";
const WAIT: Duration = Duration::from_secs(2);

struct Wire {
    port: Box<dyn SerialPort>,
    nonce: u64,
    counter: u32,
}
impl Wire {
    fn request(&mut self, channel: u8, op: u8, value: u32, data: &[u8]) -> Result<Packet> {
        self.counter = self
            .counter
            .checked_add(1)
            .context("USB sequence exhausted")?;
        let req = Packet {
            channel,
            op,
            value,
            data: data.into(),
            error: 0,
            reply: false,
            session: self.nonce,
            counter: self.counter,
        };
        self.port.write_all(&req.encode()?)?;
        let end = Instant::now() + Duration::from_millis(500);
        let mut decoder = Decoder::default();
        let mut buf = [0; 576];
        while Instant::now() < end {
            let n = read_some(&mut self.port, &mut buf)?;
            for &b in &buf[..n] {
                if let Some(p) = decoder.push(b)
                    && p.answers(&req)
                {
                    ensure!(
                        p.data.len() <= if op == IO { value as usize } else { 0 },
                        "invalid reply"
                    );
                    return Ok(p);
                }
            }
        }
        bail!("USB response lost, outcome unknown")
    }
}
impl Drop for Wire {
    fn drop(&mut self) {
        let _ = self.port.write_data_terminal_ready(false);
    }
}

// Local requests contain opcode, value, length and at most MAX bytes.
// The same layout carries errno, value and data in replies.
fn message(code: u8, value: u32, data: &[u8]) -> Vec<u8> {
    let mut b = vec![code];
    b.extend(value.to_le_bytes());
    b.extend((data.len() as u16).to_le_bytes());
    b.extend(data);
    b
}
fn value(buf: &[u8]) -> u32 {
    u32::from_le_bytes(buf[1..5].try_into().unwrap())
}
fn length(buf: &[u8]) -> Result<usize> {
    let n = u16::from_le_bytes([buf[5], buf[6]]) as usize;
    ensure!(n <= MAX, "invalid local frame");
    Ok(n)
}
struct Client(Stream);
impl Client {
    fn receive(&mut self, mut buf: &mut [u8]) -> Result<()> {
        let end = Instant::now() + WAIT;
        while !buf.is_empty() {
            ensure!(Instant::now() < end, "USB worker timed out");
            let n = read_some(&mut self.0, buf)?;
            if n == 0 {
                thread::sleep(Duration::from_micros(300));
            }
            buf = &mut buf[n..];
        }
        Ok(())
    }
    fn request(&mut self, op: u8, v: u32, data: &[u8], out: &mut [u8]) -> Result<(u32, usize)> {
        self.0.write_all(&message(op, v, data))?;
        let mut head = [0; 7];
        self.receive(&mut head)?;
        ensure!(head[0] == 0, "USB request rejected ({})", head[0]);
        let n = length(&head)?;
        ensure!(n <= out.len(), "invalid USB response");
        self.receive(&mut out[..n])?;
        Ok((value(&head), n))
    }
}
impl Multiplexed for Client {
    fn control(&mut self, cmd: u8, v: u32) -> Result<u32> {
        Ok(self.request(LINE, v, &[cmd], &mut [])?.0)
    }
    fn read(&mut self, b: &mut [u8]) -> Result<usize> {
        Ok(self.request(IO, b.len().min(MAX) as u32, &[], b)?.1)
    }
    fn write(&mut self, mut data: &[u8]) -> Result<()> {
        let mut end = Instant::now() + WAIT;
        while !data.is_empty() {
            let chunk = &data[..data.len().min(MAX)];
            let n = self.request(IO, 0, chunk, &mut [])?.0 as usize;
            ensure!(n <= chunk.len(), "invalid USB acceptance");
            if n > 0 {
                end = Instant::now() + WAIT;
            } else {
                ensure!(Instant::now() < end, "USB backpressure timeout");
            }
            data = &data[n..];
        }
        Ok(())
    }
}

pub(super) fn open(usb: &Usb, channel: u8) -> Result<Port> {
    let mut spawned = false;
    let end = Instant::now() + WAIT;
    loop {
        if let Ok(stream) = local::mux_connect(&usb.serial, channel) {
            let mut client = Client(stream);
            let mut ack = [0];
            if let Err(e) = client.receive(&mut ack) {
                if Instant::now() >= end {
                    return Err(e);
                }
                thread::sleep(Duration::from_millis(20));
                spawned = false;
                continue;
            }
            ensure!(ack == [1], "USB channel busy or unavailable");
            return Ok(Port::Mux(Box::new(client)));
        }
        if !spawned {
            let mut cmd = Command::new(std::env::current_exe()?);
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                cmd.process_group(0);
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let mut child = cmd
                .args([WORKER, &usb.serial])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            thread::spawn(move || {
                let _ = child.wait();
            });
            spawned = true;
        }
        ensure!(Instant::now() < end, "cannot start USB worker");
        thread::sleep(Duration::from_millis(15));
    }
}

struct Peer {
    stream: Stream,
    channel: Option<u8>,
    secret: [u8; 32],
    buf: Vec<u8>,
    deadline: Instant,
}
impl Peer {
    fn poll(&mut self, wire: &mut Wire, active: &mut [bool; 3]) -> Result<bool> {
        let mut data = [0; MAX + 7];
        let Ok(n) = read_some(&mut self.stream, &mut data) else {
            return Ok(false);
        };
        if n == 0 {
            return Ok(
                (self.channel.is_some() && self.buf.is_empty()) || Instant::now() < self.deadline
            );
        }
        if self.channel.is_some() && self.buf.is_empty() {
            self.deadline = Instant::now() + WAIT;
        }
        if Instant::now() >= self.deadline {
            return Ok(false);
        }
        self.buf.extend(&data[..n]);
        let b = &self.buf;
        if let Some(channel) = self.channel {
            if b.len() < 7 {
                return Ok(true);
            }
            let Ok(size) = length(b) else {
                return Ok(false);
            };
            if b.len() < size + 7 {
                return Ok(true);
            }
            if b.len() != size + 7
                || !matches!((b[0], size), (LINE, 1) | (IO, _))
                || (b[0] == IO && value(b) > MAX as u32)
            {
                return Ok(false);
            }
            let p = wire.request(channel, b[0], value(b), &b[7..])?;
            if self
                .stream
                .write_all(&message(p.error, p.value, &p.data))
                .is_err()
            {
                return Ok(false);
            }
        } else {
            if b.len() < 33 {
                return Ok(true);
            }
            if b.len() != 33 || b[..32] != self.secret || b[32] >= 3 {
                return Ok(false);
            }
            let ch = b[32];
            let slot = &mut active[ch as usize];
            if *slot || wire.request(ch, OPEN, 0, &[])?.error != 0 {
                let _ = self.stream.write_all(&[0]);
                return Ok(false);
            }
            *slot = true;
            self.channel = Some(ch);
            if self.stream.write_all(&[1]).is_err() {
                return Ok(false);
            }
        }
        self.buf.clear();
        Ok(true)
    }
}

fn serve(id: &str) -> Result<()> {
    ensure!(
        id.len() == 12 && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid USB identity"
    );
    let usb = discover()?
        .into_iter()
        .find(|u| u.serial == id && u.multiplexed())
        .context("USB unavailable")?;
    // Serialize initialization before publishing the socket. Recheck after
    // taking the lock so concurrent starters never open the data CDC twice.
    let lock = std::fs::File::create(super::home()?.join(format!(".{id}.mux-start")))?;
    lock.try_lock()?;
    usb.verify()?;
    let mut bytes = [0; 8];
    openssl::rand::rand_bytes(&mut bytes)?;
    let mut wire = Wire {
        port: serial(&usb.ports[1], 115200)?,
        nonce: u64::from_le_bytes(bytes).max(1),
        counter: 0,
    };
    thread::sleep(Duration::from_millis(60));
    let hello = wire.request(255, HELLO, 0, &[])?;
    ensure!(
        hello.error == 0 && hello.value == 3,
        "USB negotiation failed"
    );
    let lease = local::Lease::begin(id, 255, "mux-v1".into(), None)?;
    let mut peers = Vec::new();
    let mut active = [false; 3];
    let mut idle = Instant::now();
    let mut last = Instant::now();
    loop {
        if peers.len() < 8
            && let Some((stream, secret)) = lease.mux_accept()?
        {
            peers.push(Peer {
                stream,
                channel: None,
                secret,
                buf: vec![],
                deadline: Instant::now() + WAIT,
            });
        }
        let before = wire.counter;
        for i in (0..peers.len()).rev() {
            if !peers[i].poll(&mut wire, &mut active)?
                && let Some(ch) = peers.swap_remove(i).channel
            {
                ensure!(
                    wire.request(ch, CLOSE, 0, &[])?.error == 0,
                    "USB close failed"
                );
                active[ch as usize] = false;
            }
        }
        if active.contains(&true) {
            idle = Instant::now();
        } else if idle.elapsed() > WAIT {
            return Ok(());
        }
        if before != wire.counter {
            last = Instant::now();
        } else if last.elapsed() > Duration::from_secs(1)
            && let Some(ch) = active.iter().position(|a| *a)
        {
            ensure!(
                wire.request(ch as u8, IO, 0, &[])?.error == 0,
                "USB lease lost"
            );
            last = Instant::now();
        } else {
            thread::sleep(Duration::from_micros(300));
        }
    }
}
pub fn worker() -> bool {
    if std::env::args_os().nth(1).as_deref() != Some(WORKER.as_ref()) {
        return false;
    }
    if let Some(id) = std::env::args().nth(2) {
        let _ = serve(&id);
    }
    true
}
