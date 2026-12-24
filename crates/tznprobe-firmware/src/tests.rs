use super::*;
use crate::image::{BOARD, MAX, digest};
use serde_json::json;

pub(super) fn fixture() -> (Metadata, Vec<u8>) {
    let mut meta = Metadata {
        schema: 1,
        board: BOARD.into(),
        version: Version::new(2, 1, 0),
        variant: "normal".into(),
        family: 0xe48bff56,
        revision: "abcdefabcdef".into(),
        commit: "abcdefabcdef".to_string() + &"0".repeat(28),
        size: 1024,
        start: 0x10000000,
        end_exclusive: 0x10000200,
        pairing_layout: 1,
        sha256: String::new(),
        hosts: ">=3.1, <5".parse().unwrap(),
    };
    let mut data = vec![0u8; 1024];
    let mut payload = vec![0u8; 512];
    let marker = meta.descriptor();
    payload[230..230 + marker.len()].copy_from_slice(marker.as_bytes());
    for (i, block) in data.chunks_mut(512).enumerate() {
        for (b, w) in block.chunks_mut(4).zip([
            0x0a324655,
            0x9e5d5157,
            0x2000,
            meta.start + i as u32 * 256,
            256,
            i as u32,
            2,
            meta.family,
        ]) {
            b.copy_from_slice(&w.to_le_bytes());
        }
        block[32..288].copy_from_slice(&payload[i * 256..i * 256 + 256]);
        block[508..].copy_from_slice(&0x0ab16f30_u32.to_le_bytes());
    }
    meta.sha256 = digest(&data);
    (meta, data)
}
#[test]
fn rejects_rehashed_invalid_blocks_and_wrong_descriptor() {
    let (mut m, b) = fixture();
    Image::new(m.clone(), b.clone(), false).unwrap();
    for n in [0, 4, 8, 12, 16, 20, 24, 28, 508, 512 + 12, 512 + 34, 262] {
        let mut bad = b.clone();
        bad[n] ^= 1;
        m.sha256 = digest(&bad);
        assert!(Image::new(m.clone(), bad, true).is_err());
    }
    assert!(Image::new(m.clone(), b, true).is_err());
    m.size = MAX + 512;
    m.end_exclusive = m.start + (m.size / 2) as u32;
    assert!(m.validate(true).is_err());
}
#[test]
fn metadata_and_custom_files_are_checked() {
    let (m, b) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.uf2");
    std::fs::write(&path, &b).unwrap();
    let load = || Image::load(&path, true, &Progress::new(|_| {}));
    assert!(load().is_err());
    let mut json = json!(m);
    for (k, v) in [
        ("pairing_layout", json!(2)),
        ("board", json!("rp2350")),
        ("variant", json!("guarded")),
        ("hosts", json!(">9")),
        ("revision", json!("wrong")),
    ] {
        let mut bad = json.clone();
        bad[k] = v;
        std::fs::write(path.with_extension("json"), bad.to_string()).unwrap();
        assert!(load().is_err());
    }
    std::fs::write(path.with_extension("json"), json.take().to_string()).unwrap();
    let image = load().unwrap();
    std::fs::write(&path, b"replaced").unwrap();
    assert_eq!(image.bytes(), b);
}
#[test]
fn disruptive_phase_is_exclusive() {
    let p = Progress::new(|_| {});
    assert!(p.cancel() && p.begin().is_err());
    let p = Progress::new(|_| {});
    p.begin().unwrap();
    assert!(p.locked() && !p.cancel());
}
#[test]
fn idle_and_legacy_and_confirmation() {
    let s = "UART Debug Probe 2.0.0 rev=abc image=normal\r\nusb=configured mode=live\r\nUART0 dtr=0 active=0 baud=115200\r\nUART1 dtr=0 active=0 baud=115200";
    let sessions = "UART0 owner=none monitor=0 drops=0\nUART1 owner=none monitor=0 drops=0";
    idle(s, sessions, 2).unwrap();
    assert!(idle(&format!("fixture_busy=1\n{s}"), sessions, 2).is_err());
    for bad in [
        s.replace("live", "internal"),
        s.replace("dtr=0", "dtr=1"),
        s.replace("UART1", "UART0"),
    ] {
        assert!(idle(&bad, sessions, 2).is_err());
    }
    for bad in [
        sessions.replace("none", "usb"),
        sessions.replace("monitor=0", "monitor=1"),
    ] {
        assert!(idle(s, &bad, 2).is_err());
    }
    let (m, _) = fixture();
    let mut i = Installed::parse(s, "test".into(), "1-2".into()).unwrap();
    let a = Approval::default();
    a.validate(&Target::Running(i.clone()), &m).unwrap();
    for minor in [1, 2] {
        i.version.minor = minor;
        assert!(a.validate(&Target::Running(i.clone()), &m).is_err());
    }
}

#[test]
fn s3_identity_board_binding_and_storage_boundary() {
    let (pico, _) = fixture();
    let mut s3 = pico.clone();
    s3.board = crate::image::ESP_BOARD.into();
    s3.start = 0;
    s3.family = 9;
    s3.pairing_layout = 2;
    s3.end_exclusive = s3.size as u32;
    let mut bytes = vec![0; s3.size];
    bytes[0] = 0xe9;
    bytes[3] = 0x4f;
    bytes[12] = 9;
    let marker = s3.descriptor();
    bytes[32..32 + marker.len()].copy_from_slice(marker.as_bytes());
    s3.sha256 = digest(&bytes);
    Image::new(s3.clone(), bytes.clone(), false).unwrap();
    let running = Target::Running(Installed {
        serial: "123456abcdef".into(),
        channels: 3,
        location: "port".into(),
        version: Version::new(2, 0, 0),
        revision: "sample".into(),
        variant: "normal".into(),
    });
    Approval::default().validate(&running, &s3).unwrap();
    assert!(Approval::default().validate(&running, &pico).is_err());
    for offset in [0, 3, 12, 32] {
        let mut bad = bytes.clone();
        bad[offset] = 0;
        s3.sha256 = digest(&bad);
        assert!(Image::new(s3.clone(), bad, false).is_err());
    }
    s3.size = 0x3b0001;
    s3.end_exclusive = s3.size as u32;
    assert!(s3.validate(true).is_err());
}
