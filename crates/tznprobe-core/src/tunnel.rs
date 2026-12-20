use super::{Options, Session};
use anyhow::{Result, ensure};
use std::{
    io::Write,
    net::{TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tznprobe_protocol::{Event, OFFER, Parser, command, escape};
use tznprobe_transport::read_some;

/// Only one active client per listener. Open the actual port after negotiation.
pub fn serve(listener: TcpListener, options: &Options, stop: &AtomicBool) -> Result<()> {
    listener.set_nonblocking(true)?;
    ensure!(
        listener.local_addr()?.ip().is_loopback(),
        "local clients only"
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let _guard = runtime.enter();
    let listener = tokio::net::TcpListener::from_std(listener)?;
    while !stop.load(Ordering::Relaxed) {
        if let Ok(accepted) = runtime.block_on(async {
            tokio::time::timeout(Duration::from_millis(150), listener.accept()).await
        }) {
            let s = accepted?.0.into_std()?;
            if let Err(e) = relay(s, || options.open("tunnel"), stop) {
                if e.is::<super::local::Detached>() {
                    stop.store(true, Ordering::Relaxed);
                    break;
                }
                eprintln!("session ended: {e}")
            }
        }
    }
    Ok(())
}
fn relay(mut s: TcpStream, open: impl Fn() -> Result<Session>, stop: &AtomicBool) -> Result<()> {
    s.set_nonblocking(false)?;
    s.set_nodelay(true)?;
    s.set_write_timeout(Some(Duration::from_secs(3)))?;
    s.set_read_timeout(Some(Duration::from_millis(1)))?;
    // pySerial stops sending requested options once the corresponding
    // replies arrive. Wait for COM itself, not just an initial SGA/ECHO.
    // Passive clients still receive an offer after a short grace period.
    let fallback = Instant::now() + Duration::from_millis(300);
    let mut offered = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut parser = Parser::server();
    let mut session: Option<Session> = None;
    let mut paused = false;
    let mut lines = [9, 12];
    let mut buf = [0; 4096];
    while !stop.load(Ordering::Relaxed) {
        let n = read_some(&mut s, &mut buf)?;
        let events = parser.feed(&buf[..n])?;
        if !offered && (parser.com() || Instant::now() >= fallback) {
            s.write_all(OFFER)?;
            offered = true;
        }
        if session.is_none() {
            ensure!(Instant::now() < deadline, "negotiation timeout");
            if parser.ready() {
                session = Some(open()?)
            }
        }
        for event in events {
            if let Event::Reply(bytes) = event {
                s.write_all(&bytes)?;
                continue;
            }
            let port = session
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("early request"))?;
            match event {
                Event::Data(bytes) => port.write(&bytes)?,
                Event::Control(c, v) => {
                    let answer = match c {
                        1..=4 | 12 => port.control(c, v)?,
                        5 => match v {
                            0..=3 => 1,
                            4..=6 => 6,
                            7 => lines[0],
                            8 | 9 => {
                                lines[0] = v;
                                v
                            }
                            10 => lines[1],
                            11 | 12 => {
                                lines[1] = v;
                                v
                            }
                            _ => 14,
                        },
                        8 | 9 => {
                            paused = c == 8;
                            continue;
                        }
                        10 | 11 => 0,
                        _ => continue,
                    };
                    s.write_all(&command(c + 100, answer))?
                }
                _ => unreachable!(),
            }
        }
        if let Some(ref mut port) = session {
            if paused {
                if let Some(l) = &mut port.lease {
                    l.poll(&[])?
                }
                continue;
            }
            let n = port.read(&mut buf)?;
            if n != 0 {
                s.write_all(&escape(&buf[..n]))?
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn usb_relay_with_pty() -> Result<()> {
    use serialport::SerialPort;
    use std::io::Read;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let mut client = TcpStream::connect(listener.local_addr()?)?;
    client.set_read_timeout(Some(Duration::from_secs(4)))?;
    let socket = listener.accept()?.0;
    let (mut master, mut slave) = serialport::TTYPort::pair()?;
    master.set_timeout(Duration::from_secs(4))?;
    slave.set_timeout(Duration::from_millis(5))?;
    let join = std::thread::spawn(move || {
        relay(
            socket,
            || {
                Ok(Session {
                    port: Some(tznprobe_transport::Port::Usb(slave.try_clone()?)),
                    lease: None,
                    recording: None,
                    monitor: false,
                    watch: None,
                })
            },
            &AtomicBool::new(false),
        )
    });
    // A fragmented pySerial handshake must not trigger an early COM offer.
    client.write_all(&[255, 251, 3])?;
    let mut reply = [0; 3];
    client.read_exact(&mut reply)?;
    assert_eq!(reply, [255, 254, 3]);
    client.write_all(OFFER)?;
    let mut offer = [0; 12];
    client.read_exact(&mut offer)?;
    assert_eq!(offer, OFFER);
    let data: Vec<u8> = (0..=255).collect();
    let escaped = escape(&data);
    client.write_all(&escaped)?;
    let mut buf = [0; 256];
    master.read_exact(&mut buf)?;
    assert_eq!(&buf[..], data);
    master.write_all(&buf)?;
    let mut rx = vec![0; escaped.len()];
    client.read_exact(&mut rx)?;
    assert_eq!(rx, escaped);
    drop(client);
    assert!(join.join().unwrap().is_err());
    Ok(())
}
