use super::*;
use std::fmt::Write;

pub(super) fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(2 * bytes.len());
    for b in bytes {
        write!(text, "{b:02x}").unwrap();
    }
    text
}

pub(super) fn usb_reply(text: &str) -> Result<[u8; 44]> {
    let line = text
        .split_once("control reply=")
        .and_then(|(_, v)| v.lines().next())
        .context("missing control frame")?
        .trim();
    ensure!(
        line.len() == 88 && line.is_ascii(),
        "malformed control frame"
    );
    let mut bytes = [0; 44];
    for (i, out) in bytes.iter_mut().enumerate() {
        *out = u8::from_str_radix(&line[i * 2..i * 2 + 2], 16)?;
    }
    Ok(bytes)
}

pub(super) fn encode(
    channel: u8,
    code: u8,
    revision: u32,
    id: u64,
    owner: &[u8; 16],
    timing: [u16; 3],
) -> [u8; 56] {
    let mut bytes = [0; 56];
    bytes[..3].copy_from_slice(b"TP2");
    bytes[3] = channel;
    bytes[4] = code;
    bytes[6..10].copy_from_slice(&revision.to_le_bytes());
    bytes[10..18].copy_from_slice(&id.to_le_bytes());
    bytes[18..34].copy_from_slice(owner);
    for (slot, value) in bytes[34..].chunks_exact_mut(2).zip(timing) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

pub(super) fn decode(channel: u8, b: [u8; 44]) -> Result<State> {
    ensure!(
        &b[..3] == b"TP2" && b[27] == channel,
        "unexpected control response"
    );
    if b[3] != 0 {
        return Err(Rejected(b[3]).into());
    }
    ensure!(
        b[22] <= 1 && b[23] <= 3 && b[25] <= 15 && b[26] <= 1,
        "invalid state flags"
    );
    let polarity = |n| match n {
        0 => Ok(Polarity::Absent),
        1 => Ok(Polarity::Low),
        2 => Ok(Polarity::High),
        _ => bail!("invalid electrical mode"),
    };
    let fixture = Fixture {
        supply: polarity(b[20])?,
        strap: polarity(b[21])?,
        wireless: b[22] != 0,
        reset: b[23] & 1 != 0,
        button: b[23] & 2 != 0,
    };
    Ok(State {
        revision: u32::from_le_bytes(b[4..8].try_into()?),
        id: u64::from_le_bytes(b[8..16].try_into()?),
        remaining_ms: u32::from_le_bytes(b[16..20].try_into()?),
        fixture,
        outcome: match b[24] {
            0 => Outcome::None,
            1 => Outcome::Running,
            2 => Outcome::Completed,
            3 => Outcome::Cancelled,
            _ => bail!("invalid control outcome"),
        },
        applied: Levels {
            reset: b[25] & 1 != 0,
            button: b[25] & 2 != 0,
            supply: b[25] & 4 != 0,
            strap: b[25] & 8 != 0,
        },
        observed: None,
        leased: b[26] != 0,
        last: u64::from_le_bytes(b[28..36].try_into()?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_matches_firmware() {
        let f = encode(1, 10, 42, 7, &[9; 16], [1000, 100, 3000]);
        assert_eq!(&f[..10], b"TP2\x01\x0a\0\x2a\0\0\0");
        assert_eq!(&f[34..40], &[232, 3, 100, 0, 184, 11]);
        let mut b = [0; 44];
        b[..3].copy_from_slice(b"TP2");
        b[27] = 1;
        b[20..27].copy_from_slice(&[1, 2, 1, 3, 2, 4, 1]);
        let usb = usb_reply(&format!("control reply={}\r\n", hex(&b))).unwrap();
        let s = decode(1, usb).unwrap();
        assert!(s.leased && s.applied.supply && s.fixture.button);
        assert!(s.observed.is_none());
        assert!(decode(0, b).is_err());
        b[3] = 16;
        assert!(decode(1, b).unwrap_err().is::<Rejected>());
        assert!(usb_reply("control reply=00").is_err());
    }
}
