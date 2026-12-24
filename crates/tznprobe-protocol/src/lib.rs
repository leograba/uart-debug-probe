//! Shared, incremental Telnet COM-PORT codec and firmware v1/v2 pairing ABI.
pub mod mux;
use anyhow::{Result, bail, ensure};

pub fn pair_frame(
    ssid: &[u8],
    password: &[u8],
    keys: &[[u8; 32]],
    seed: &[u8; 48],
) -> Result<Vec<u8>> {
    ensure!(
        (1..=32).contains(&ssid.len()) && !ssid.contains(&0),
        "invalid SSID"
    );
    ensure!(
        (8..=63).contains(&password.len()) && !password.contains(&0),
        "invalid WPA2 passphrase"
    );
    let roles = match keys.len() {
        4 | 5 => 4,
        7 => 6,
        _ => bail!("expected four, five or seven keys"),
    };
    let mut bytes = vec![
        if roles == 6 { 2 } else { 1 },
        ssid.len() as u8,
        password.len() as u8,
    ];
    bytes.extend(ssid);
    bytes.resize(35, 0);
    bytes.extend(password);
    bytes.resize(98, 0);
    bytes.extend(keys[..roles].as_flattened());
    bytes.extend(seed);
    bytes.extend(keys[roles..].as_flattened());
    bytes.extend(crc32fast::hash(&bytes).to_le_bytes());
    let mut frame = Vec::with_capacity(bytes.len() * 2 + 1);
    for b in bytes {
        for nibble in [b >> 4, b & 15] {
            frame.push(b"0123456789abcdef"[nibble as usize]);
        }
    }
    frame.push(b'\r');
    Ok(frame)
}

pub const OFFER: &[u8] = &[255, 251, 44, 255, 253, 44, 255, 251, 0, 255, 253, 0];
pub fn escape(data: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(data.len());
    for &b in data {
        buf.push(b);
        if b == 255 {
            buf.push(b)
        }
    }
    buf
}
pub fn command(cmd: u8, val: u32) -> Vec<u8> {
    let mut frame = vec![255, 250, 44, cmd];
    frame.extend(escape(
        &val.to_be_bytes()[if cmd % 100 == 1 { 0 } else { 3 }..],
    ));
    frame.extend([255, 240]);
    frame
}

#[derive(PartialEq, Debug)]
pub enum Event {
    Data(Vec<u8>),
    Control(u8, u32),
    Reply(Vec<u8>),
}
#[derive(Default)]
enum State {
    #[default]
    Data,
    Iac,
    Verb(u8),
    Sub,
    SubIac,
}
#[derive(Default)]
pub struct Parser {
    state: State,
    sub: Vec<u8>,
    flags: u8,
    local: bool,
}
impl Parser {
    // pySerial may reply in just one COM direction when both peers
    // initiate together. Require binary both ways and a COM agreement.
    pub fn server() -> Self {
        Self {
            local: true,
            ..Self::default()
        }
    }
    pub fn com(&self) -> bool {
        self.flags & 12 == 12 || self.local && self.flags & 12 != 0
    }
    pub fn ready(&self) -> bool {
        self.flags & 3 == 3 && self.com()
    }
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<Event>> {
        use State::*;
        let mut out = vec![];
        for &b in bytes {
            self.state = match self.state {
                Data if b == 255 => Iac,
                Data | Iac if matches!(self.state, Data) || b == 255 => {
                    ensure!(self.ready(), "serial data before negotiation");
                    match out.last_mut() {
                        Some(Event::Data(d)) => d.push(b),
                        _ => out.push(Event::Data(vec![b])),
                    }
                    Data
                }
                Data => unreachable!(),
                Iac => match b {
                    251..=254 => Verb(b),
                    250 => {
                        self.sub.clear();
                        Sub
                    }
                    _ => Data,
                },
                Verb(v) => {
                    if matches!(b, 0 | 44) {
                        if self.local && b == 44 && matches!(v, 252 | 254) {
                            self.flags &= if v == 252 { !4 } else { !8 };
                        } else {
                            ensure!(
                                matches!(v, 251 | 253),
                                "RFC 2217 negotiation refused for option {b}"
                            );
                            self.flags |= 1 << ((v == 253) as u8 + 2 * (b == 44) as u8);
                        }
                    } else if matches!(v, 251 | 253) {
                        out.push(Event::Reply(vec![255, if v == 251 { 254 } else { 252 }, b]));
                    }
                    Data
                }
                Sub if b == 255 => SubIac,
                SubIac if b == 240 => {
                    if self.sub.first() == Some(&44) {
                        ensure!(
                            self.sub.len() >= 2 && self.com(),
                            "invalid COM option, flags {} length {}",
                            self.flags,
                            self.sub.len()
                        );
                        let cmd = self.sub[1];
                        let data = &self.sub[2..];
                        if matches!(cmd,1..=12|101..=112) {
                            let v = match (cmd % 100, data) {
                                (1, [a, b, c, d]) => u32::from_be_bytes([*a, *b, *c, *d]),
                                (1, _) => bail!("invalid baud field"),
                                (8 | 9, []) => 0,
                                (_, [v]) => *v as u32,
                                _ => bail!("invalid control field"),
                            };
                            out.push(Event::Control(cmd, v));
                        }
                    }
                    Data
                }
                Sub | SubIac => {
                    ensure!(matches!(self.state, Sub) || b == 255, "bad Telnet escape");
                    ensure!(self.sub.len() < 128, "oversized Telnet option");
                    self.sub.push(b);
                    Sub
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragmented_binary() {
        let mut p = Parser::default();
        let data: Vec<u8> = (0..=255).collect();
        let mut result = vec![];
        for byte in [OFFER.to_vec(), escape(&data), command(101, 0xff01)].concat() {
            for e in p.feed(&[byte]).unwrap() {
                match e {
                    Event::Data(d) => result.extend(d),
                    Event::Control(101, 0xff01) => result.push(99),
                    _ => panic!(),
                }
            }
        }
        assert_eq!(result, [data, vec![99]].concat());
    }
    #[test]
    fn reject_invalid() {
        for d in [
            &b"GET /"[..],
            &[255, 255],
            &[255, 252, 44],
            &[255, 250, 44, 1, 255, 240],
        ] {
            assert!(Parser::default().feed(d).is_err());
        }
        let mut p = Parser::default();
        p.feed(OFFER).unwrap();
        assert!(p.feed(&[255, 250, 44, 1, 0, 255, 240]).is_err());
    }
    #[test]
    fn pairing() {
        let frame = pair_frame(b"a", b"password", &[[0; 32]; 4], &[0; 48]).unwrap();
        assert_eq!(frame.len(), 557);
        assert_eq!(&frame[548..], b"48d552fa\r");
        assert_eq!(&frame[..8], b"01010861");
        let frame = pair_frame(b"a", b"password", &[[7; 32]; 5], &[6; 48]).unwrap();
        assert_eq!(frame.len(), 621);
        assert_eq!(&frame[548..612], b"07".repeat(32));
        let frame = pair_frame(b"a", b"password", &[[7; 32]; 7], &[6; 48]).unwrap();
        assert_eq!(frame.len(), 749);
        assert_eq!(&frame[..8], b"02010861");
        assert_eq!(&frame[580..676], b"06".repeat(48));
        assert!(pair_frame(b"", b"password", &[[0; 32]; 4], &[0; 48]).is_err());
    }
}

#[test]
fn simultaneous_negotiation_accepts_one_local_com_direction_only() {
    for offer in [&OFFER[3..], &[255, 251, 44, 255, 251, 0, 255, 253, 0][..]] {
        let mut server = Parser::server();
        let mut device = Parser::default();
        server.feed(offer).unwrap();
        device.feed(offer).unwrap();
        assert!(server.ready());
        assert!(!device.ready());
        assert_eq!(
            server.feed(&command(1, 115200)).unwrap(),
            vec![Event::Control(1, 115200)]
        );
    }
}
