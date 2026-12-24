//! Transport adapters. A session never switches device or retries a write.
use anyhow::{Context, Result, bail, ensure};
use openssl::ssl::{Ssl, SslContext, SslMethod, SslStream, SslVersion};
use serialport::{ClearBuffer, DataBits, Parity, SerialPort, SerialPortType, StopBits};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};
use tznprobe_protocol::{Event, OFFER, Parser, command, escape};

include!(concat!(env!("OUT_DIR"), "/usb.rs"));
#[derive(Debug, Clone, serde::Serialize)]
pub struct Usb {
    pub serial: String,
    pub ports: Vec<String>,
}
pub fn discover() -> Result<Vec<Usb>> {
    let mut found = BTreeMap::<String, Vec<Vec<String>>>::new();
    for port in serialport::available_ports()? {
        let SerialPortType::UsbPort(info) = port.port_type else {
            continue;
        };
        let s3 = match (info.vid, info.pid) {
            (0x2e8a, 4) => false,
            S3_USB
                if (cfg!(windows) && S3_USB != (0x1209, 1))
                    || matches!(info.product.as_deref(), Some("tznprobe S3" | "tznprobe_S3")) =>
            {
                true
            }
            _ => continue,
        };
        if port.port_name.starts_with("/dev/tty.") {
            continue;
        }
        #[cfg(not(windows))]
        if !s3
            && !matches!(
                info.product.as_deref(),
                Some("UART Debug Probe" | "UART_Debug_Probe" | "tznprobe")
            )
        {
            continue;
        }
        let (Some(id), Some(interface @ (0 | 2 | 4))) = (info.serial_number, info.interface) else {
            continue;
        };
        if (s3 && interface == 4)
            || id.len() != (if s3 { 12 } else { 16 })
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
        {
            continue;
        }
        found
            .entry(id.to_ascii_lowercase())
            .or_insert_with(|| vec![vec![]; if s3 { 2 } else { 3 }])[interface as usize / 2]
            .push(port.port_name);
    }
    Ok(found
        .into_iter()
        .filter(|(_, p)| p.iter().all(|v| v.len() == 1))
        .map(|(serial, p)| Usb {
            serial,
            ports: p.into_iter().map(|mut v| v.remove(0)).collect(),
        })
        .collect())
}

pub fn serial(path: &str, baud: u32) -> Result<Box<dyn SerialPort>> {
    let mut p = serialport::new(path, baud)
        .timeout(Duration::from_millis(5))
        .dtr_on_open(true)
        .open()
        .context("opening serial device (check permissions and other owners)")?;
    p.write_data_terminal_ready(true)?;
    Ok(p)
}
pub fn shell(p: &mut dyn SerialPort, cmd: &str, expected: &str) -> Result<String> {
    p.clear(ClearBuffer::Input)?;
    p.write_all(format!("{cmd}\r").as_bytes())?;
    wait_for(p, expected)
}
pub fn wait_for(p: &mut dyn SerialPort, expected: &str) -> Result<String> {
    let mut data = Vec::new();
    let mut buf = [0; 256];
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end && data.len() < 8192 {
        let n = read_some(p, &mut buf)?;
        if n == 0 {
            continue;
        }
        data.extend(&buf[..n]);
        let output = String::from_utf8_lossy(&data);
        if output.contains(expected)
            && output
                .split_once(expected)
                .unwrap()
                .1
                .contains(['\r', '\n'])
        {
            return Ok(output.into_owned());
        }
    }
    bail!("USB console response timed out")
}
impl Usb {
    pub fn multiplexed(&self) -> bool {
        self.ports.len() == 2
    }
    pub fn sessions_marker(&self) -> &'static str {
        if self.multiplexed() {
            "UART2 owner="
        } else {
            "UART1 owner="
        }
    }
    /// A desktop selection can outlive the original USB enumeration.
    pub fn verify(&self) -> Result<()> {
        ensure!(
            discover()?
                .iter()
                .any(|d| d.serial == self.serial && d.ports == self.ports),
            "USB mapping changed, refresh the probe list"
        );
        Ok(())
    }
    pub fn console(&self) -> Result<(Box<dyn SerialPort>, String)> {
        self.verify()?;
        let mut p = serial(&self.ports[0], 115200)?;
        std::thread::sleep(Duration::from_millis(100));
        let s = shell(
            &mut *p,
            "status",
            if self.multiplexed() {
                "UART2 dtr="
            } else {
                "UART1 dtr="
            },
        )?;
        ensure!(
            (s.contains("UART Debug Probe ") || s.contains("tznprobe "))
                && s.contains("usb=configured")
                && (!self.multiplexed() || (s.contains("channels=3") && s.contains("pair=3"))),
            "unexpected console identity"
        );
        Ok((p, s))
    }
}
pub fn read_some(r: &mut (impl Read + ?Sized), buf: &mut [u8]) -> Result<usize> {
    match r.read(buf) {
        Ok(0) => bail!("connection closed"),
        Ok(n) => Ok(n),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(0)
        }
        Err(e) => Err(e.into()),
    }
}
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Line(pub [u32; 4]);
impl Default for Line {
    fn default() -> Self {
        Self([115200, 8, 1, 1])
    }
}
impl Line {
    pub fn parse(baud: u32, format: &str) -> Result<Self> {
        let [d, p, s] = *format.as_bytes() else {
            bail!("expected format like 8N1")
        };
        ensure!(
            (300..=3000000).contains(&baud)
                && (b'5'..=b'8').contains(&d)
                && matches!(s, b'1' | b'2'),
            "unsupported baud or format"
        );
        Ok(Self([
            baud,
            (d - 48) as u32,
            match p.to_ascii_uppercase() {
                b'N' => 1,
                b'O' => 2,
                b'E' => 3,
                _ => bail!("expected N, O or E"),
            },
            (s - 48) as u32,
        ]))
    }
}

// OpenSSL retries WouldBlock. Windows reports socket timeouts as TimedOut.
struct Socket(TcpStream);
impl Read for Socket {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.0.read(b).map_err(|e| {
            if e.kind() == io::ErrorKind::TimedOut {
                io::ErrorKind::WouldBlock.into()
            } else {
                e
            }
        })
    }
}
impl Write for Socket {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
pub struct Wifi {
    stream: SslStream<Socket>,
    parser: Parser,
    pending: Vec<u8>,
}
impl Wifi {
    fn tls(host: &str, port: u16, key: [u8; 32]) -> Result<SslStream<Socket>> {
        let addr = (host, port)
            .to_socket_addrs()?
            .find(|a| a.is_ipv4())
            .context("no IPv4 address")?;
        let timeout = Duration::from_secs(6);
        let socket = TcpStream::connect_timeout(&addr, timeout)?;
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(timeout))?;
        socket.set_write_timeout(Some(timeout))?;
        let mut ctx = SslContext::builder(SslMethod::tls_client())?;
        ctx.set_min_proto_version(Some(SslVersion::TLS1_2))?;
        ctx.set_max_proto_version(Some(SslVersion::TLS1_2))?;
        ctx.set_cipher_list("PSK-AES128-GCM-SHA256")?;
        ctx.set_psk_client_callback(move |_, _, identity, out| {
            if identity.len() < 6 || out.len() < 32 {
                return Ok(0);
            }
            identity[..6].copy_from_slice(b"probe\0");
            out[..32].copy_from_slice(&key);
            Ok(32)
        });
        let mut stream = SslStream::new(Ssl::new(&ctx.build())?, Socket(socket))?;
        stream
            .connect()
            .context("TLS authentication failed or endpoint busy")?;
        Ok(stream)
    }
    pub fn pulse(
        host: &str,
        key: [u8; 32],
        line: u8,
        before: impl FnOnce() -> Result<()>,
    ) -> Result<bool> {
        ensure!(line < 4, "invalid pulse line");
        let mut stream = Self::tls(host, 4200, key)?;
        before()?;
        let mut result = [0u8];
        stream
            .write_all(&[b'T', b'P', b'1', line])
            .and_then(|_| stream.read_exact(&mut result))
            .context("pulse outcome unknown, do not retry automatically")?;
        ensure!(result[0] <= 1, "pulse outcome unknown");
        Ok(result == [0])
    }
    pub fn connect(host: &str, port: u16, key: [u8; 32]) -> Result<Self> {
        let mut stream = Self::tls(host, port, key)?;
        stream
            .get_ref()
            .0
            .set_read_timeout(Some(Duration::from_millis(4)))?;
        stream.write_all(OFFER)?;
        let mut wifi = Self {
            stream,
            parser: Parser::default(),
            pending: vec![],
        };
        wifi.wait(None)?;
        Ok(wifi)
    }
    fn poll(&mut self) -> Result<Vec<(u8, u32)>> {
        let mut buf = [0; 2048];
        let n = read_some(&mut self.stream, &mut buf)?;
        let mut replies = vec![];
        for event in self.parser.feed(&buf[..n])? {
            match event {
                Event::Reply(b) => self.stream.write_all(&b)?,
                Event::Data(b) => {
                    ensure!(
                        self.pending.len() + b.len() <= 65536,
                        "wireless receive buffer full"
                    );
                    self.pending.extend(b)
                }
                Event::Control(cmd, v) => replies.push((cmd, v)),
            }
        }
        Ok(replies)
    }
    fn wait(&mut self, cmd: Option<u8>) -> Result<u32> {
        let end = Instant::now() + Duration::from_secs(4);
        while Instant::now() < end {
            for (c, v) in self.poll()? {
                if Some(c) == cmd {
                    return Ok(v);
                }
            }
            if cmd.is_none() && self.parser.ready() {
                return Ok(0);
            }
        }
        bail!("RFC 2217 timeout")
    }
    fn control(&mut self, cmd: u8, v: u32) -> Result<u32> {
        self.stream.write_all(&command(cmd, v))?;
        let result = self.wait(Some(cmd + 100))?;
        if cmd == 12 && v & 1 != 0 {
            self.pending.clear()
        }
        Ok(result)
    }
}

pub trait Multiplexed: Send {
    fn control(&mut self, cmd: u8, value: u32) -> Result<u32>;
    fn read(&mut self, data: &mut [u8]) -> Result<usize>;
    fn write(&mut self, data: &[u8]) -> Result<()>;
}
pub enum Port {
    Mux(Box<dyn Multiplexed>),
    Usb(Box<dyn SerialPort>),
    Wifi(Wifi),
}
impl Port {
    pub fn configure(&mut self, line: Line) -> Result<()> {
        for (i, v) in line.0.into_iter().enumerate() {
            ensure!(self.control(i as u8 + 1, v)? == v, "line setting rejected")
        }
        Ok(())
    }
    pub fn control(&mut self, cmd: u8, v: u32) -> Result<u32> {
        let Self::Usb(p) = self else {
            if let Self::Wifi(w) = self {
                return w.control(cmd, v);
            }
            if let Self::Mux(m) = self {
                return m.control(cmd, v);
            }
            unreachable!()
        };
        Ok(match cmd {
            1 => {
                if (300..=3000000).contains(&v) {
                    p.set_baud_rate(v)?
                }
                p.baud_rate()?
            }
            2 => {
                if (5..=8).contains(&v) {
                    p.set_data_bits(DataBits::try_from(v as u8).expect("validated width"))?
                }
                u8::from(p.data_bits()?) as u32
            }
            3 => {
                match v {
                    1 => p.set_parity(Parity::None)?,
                    2 => p.set_parity(Parity::Odd)?,
                    3 => p.set_parity(Parity::Even)?,
                    _ => {}
                }
                match p.parity()? {
                    Parity::None => 1,
                    Parity::Odd => 2,
                    Parity::Even => 3,
                }
            }
            4 => {
                if matches!(v, 1 | 2) {
                    p.set_stop_bits(if v == 1 { StopBits::One } else { StopBits::Two })?
                }
                if p.stop_bits()? == StopBits::One {
                    1
                } else {
                    2
                }
            }
            12 => {
                p.clear(match v {
                    1 => ClearBuffer::Input,
                    2 => ClearBuffer::Output,
                    3 => ClearBuffer::All,
                    _ => return Ok(0),
                })?;
                v
            }
            _ => 0,
        })
    }
    pub fn read(&mut self, b: &mut [u8]) -> Result<usize> {
        match self {
            Self::Mux(m) => m.read(b),
            Self::Usb(p) => read_some(&mut **p, b),
            Self::Wifi(w) => {
                if w.pending.is_empty() {
                    w.poll()?;
                }
                let n = b.len().min(w.pending.len());
                b[..n].copy_from_slice(&w.pending[..n]);
                w.pending.drain(..n);
                Ok(n)
            }
        }
    }
    pub fn write(&mut self, data: &[u8]) -> Result<()> {
        match self {
            Self::Mux(m) => return m.write(data),
            Self::Usb(p) => {
                p.set_timeout(Duration::from_secs(4))?;
                p.write_all(data)?;
                p.set_timeout(Duration::from_millis(5))?
            }
            Self::Wifi(w) => {
                for b in escape(data).chunks(1024) {
                    w.stream.write_all(b)?
                }
            }
        }
        Ok(())
    }
}

#[test]
fn line_config() {
    assert_eq!(Line::parse(115200, "8n1").unwrap(), Line::default());
    assert_eq!(Line::parse(9600, "7E2").unwrap().0, [9600, 7, 3, 2]);
    for (b, f) in [
        (299, "8N1"),
        (3000001, "8N1"),
        (9600, "8M1"),
        (9600, "802"),
        (9600, "6E3"),
        (9600, "8"),
    ] {
        assert!(Line::parse(b, f).is_err());
    }
}

impl Wifi {
    /// One complete TP2 frame per connection. Never replay ambiguous writes.
    pub fn fixture(host: &str, key: [u8; 32], frame: &[u8; 56]) -> Result<[u8; 44]> {
        let mut stream = Self::tls(host, 4200, key)?;
        let mut reply = [0; 44];
        stream
            .write_all(frame)
            .and_then(|_| stream.read_exact(&mut reply))
            .context("control reply missing")?;
        Ok(reply)
    }
}
