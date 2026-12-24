//! SLIP framing with a session nonce and strictly ordered request/reply pairs.
use anyhow::{Result, ensure};
pub const HELLO: u8 = 0;
pub const OPEN: u8 = 1;
pub const CLOSE: u8 = 2;
pub const IO: u8 = 3;
pub const LINE: u8 = 4;
pub const MAX: usize = 256;
const END: u8 = 0xc0;
const ESC: u8 = 0xdb;
const HEADER: usize = 22;
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    pub reply: bool,
    pub op: u8,
    pub channel: u8,
    pub error: u8,
    pub session: u64,
    pub counter: u32,
    pub value: u32,
    pub data: Vec<u8>,
}
impl Packet {
    pub fn encode(&self) -> Result<Vec<u8>> {
        ensure!(self.data.len() <= MAX, "oversized mux packet");
        let mut raw = vec![
            if self.reply { 0x81 } else { 1 },
            self.op,
            self.channel,
            self.error,
        ];
        raw.extend(self.session.to_le_bytes());
        raw.extend(self.counter.to_le_bytes());
        raw.extend(self.value.to_le_bytes());
        raw.extend((self.data.len() as u16).to_le_bytes());
        raw.extend(&self.data);
        raw.extend(crc32fast::hash(&raw).to_le_bytes());
        let mut frame = vec![END];
        for b in raw {
            match b {
                END => frame.extend([ESC, 0xdc]),
                ESC => frame.extend([ESC, 0xdd]),
                x => frame.push(x),
            }
        }
        frame.push(END);
        Ok(frame)
    }
    fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < HEADER + 4 || !matches!(bytes[0], 1 | 0x81) {
            return None;
        }
        let (body, crc) = bytes.split_at(bytes.len() - 4);
        if crc32fast::hash(body).to_le_bytes() != crc
            || body.len() != HEADER + u16::from_le_bytes(body[20..22].try_into().ok()?) as usize
        {
            return None;
        }
        Some(Self {
            reply: body[0] == 0x81,
            op: body[1],
            channel: body[2],
            error: body[3],
            session: u64::from_le_bytes(body[4..12].try_into().ok()?),
            counter: u32::from_le_bytes(body[12..16].try_into().ok()?),
            value: u32::from_le_bytes(body[16..20].try_into().ok()?),
            data: body[HEADER..].to_vec(),
        })
    }
    pub fn answers(&self, request: &Self) -> bool {
        self.reply
            && !request.reply
            && self.op == request.op
            && self.channel == request.channel
            && self.session == request.session
            && self.counter == request.counter
    }
}
#[derive(Default)]
pub struct Decoder {
    started: bool,
    escape: bool,
    raw: Vec<u8>,
}
impl Decoder {
    pub fn push(&mut self, b: u8) -> Option<Packet> {
        if b == END {
            let packet = if self.started && !self.escape {
                Packet::parse(&self.raw)
            } else {
                None
            };
            self.started = true;
            self.escape = false;
            self.raw.clear();
            return packet;
        }
        if !self.started {
            return None;
        }
        if self.raw.len() >= HEADER + MAX + 4 {
            self.started = false;
            return None;
        }
        if self.escape {
            self.escape = false;
            match b {
                0xdc => self.raw.push(END),
                0xdd => self.raw.push(ESC),
                _ => self.started = false,
            }
        } else if b == ESC {
            self.escape = true
        } else {
            self.raw.push(b)
        }
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn damaged_frame_resynchronizes() {
        let packet = Packet {
            reply: true,
            op: IO,
            channel: 2,
            error: 0,
            session: 42,
            counter: 9,
            value: 0,
            data: (0..=255).collect(),
        };
        let wire = packet.encode().unwrap();
        for index in 1..wire.len() - 1 {
            let mut decoder = Decoder::default();
            let mut bad = wire.clone();
            bad.remove(index);
            let got: Vec<_> = bad
                .iter()
                .chain(&wire)
                .filter_map(|b| decoder.push(*b))
                .collect();
            assert_eq!(got, std::slice::from_ref(&packet));
        }
        let mut request = packet.clone();
        request.reply = false;
        assert!(packet.answers(&request));
        request.channel = 1;
        assert!(!packet.answers(&request));
        request.channel = 2;
        request.counter += 1;
        assert!(!packet.answers(&request));
        request.counter -= 1;
        request.session += 1;
        assert!(!packet.answers(&request));
    }
}
