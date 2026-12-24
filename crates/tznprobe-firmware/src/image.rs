use crate::Progress;
use anyhow::{Context, Result, ensure};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(crate) const MAX: usize = 2 * 0x1fc000;
const BASE: u32 = 0x10000000;
const FAMILY: u32 = 0xe48bff56;
pub const ESP_BOARD: &str = "esp32s3_devkitc/esp32s3/procpu";
pub(crate) const BOARD: &str = "rpi_pico/rp2040/w";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Metadata {
    pub schema: u8,
    pub board: String,
    pub version: Version,
    pub variant: String,
    pub family: u32,
    pub revision: String,
    pub commit: String,
    pub size: usize,
    pub start: u32,
    pub end_exclusive: u32,
    pub pairing_layout: u8,
    pub sha256: String,
    pub hosts: VersionReq,
}

pub(crate) fn digest(data: &[u8]) -> String {
    openssl::sha::sha256(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
impl Metadata {
    pub fn esp(&self) -> bool {
        self.board == ESP_BOARD
    }
    pub fn label(&self) -> &'static str {
        if self.esp() {
            "ESP32-S3 N16R8"
        } else {
            "Pico W"
        }
    }
    fn extension(&self) -> &'static str {
        if self.esp() { "bin" } else { "uf2" }
    }

    pub fn filename(&self) -> String {
        if self.esp() {
            format!("tznprobe-firmware-v{}-esp32s3-n16r8.bin", self.version)
        } else {
            format!("tznprobe-firmware-v{}-pico-w.uf2", self.version)
        }
    }
    pub(crate) fn descriptor(&self) -> String {
        if self.esp() {
            return format!(
                "TZNPROBE-ESP/1|{ESP_BOARD}|normal|{}|{}|2|END",
                self.version, self.revision
            );
        }
        format!(
            "TZNPROBE-UF2/1|{BOARD}|normal|{}|{}|1|END",
            self.version, self.revision
        )
    }
    pub(crate) fn validate(&self, custom: bool) -> Result<()> {
        if self.esp() {
            ensure!(
                self.schema == 1
                    && self.variant == "normal"
                    && self.family == 9
                    && self.pairing_layout == 2,
                "invalid S3 metadata"
            );
            ensure!(
                self.size > 24
                    && self.size <= 0x3b0000
                    && self.start == 0
                    && self.end_exclusive as usize == self.size,
                "unsafe S3 flash range"
            );
        } else {
            ensure!(
                self.schema == 1
                    && self.board == BOARD
                    && self.family == FAMILY
                    && self.variant == "normal"
                    && self.pairing_layout == 1,
                "expected a normal tznprobe RP2040 Pico W image with pairing layout 1"
            );
            ensure!(
                self.size > 0
                    && self.size <= MAX
                    && self.size.is_multiple_of(512)
                    && self.start == BASE
                    && self.end_exclusive == BASE + (self.size / 2) as u32,
                "unsafe flash range"
            );
        }
        ensure!(
            self.version.pre.is_empty()
                && self.version.build.is_empty()
                && self.commit.len() == 40
                && self.sha256.len() == 64
                && self
                    .commit
                    .bytes()
                    .chain(self.sha256.bytes())
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "invalid firmware identity"
        );
        let rev = &self.commit[..12];
        ensure!(
            self.revision == rev || (custom && self.revision == format!("{rev}-dirty")),
            "unexpected build revision"
        );
        Ok(())
    }
    pub(crate) fn compatible(&self) -> bool {
        self.hosts
            .matches(&Version::parse(env!("CARGO_PKG_VERSION")).unwrap())
    }
}

pub struct Image {
    meta: Metadata,
    bytes: Vec<u8>,
    custom: bool,
}
impl Image {
    pub fn metadata(&self) -> &Metadata {
        &self.meta
    }
    pub fn custom(&self) -> bool {
        self.custom
    }
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub(crate) fn new(meta: Metadata, bytes: Vec<u8>, custom: bool) -> Result<Self> {
        meta.validate(custom)?;
        ensure!(
            meta.compatible(),
            "upgrade tznprobe first (requires {})",
            meta.hosts
        );
        ensure!(
            bytes.len() == meta.size && digest(&bytes) == meta.sha256,
            "firmware size or SHA-256 mismatch"
        );
        let mut payload = Vec::with_capacity(bytes.len() / 2);
        if meta.esp() {
            ensure!(
                bytes[0] == 0xe9 && bytes[3] >> 4 == 4 && bytes[12..14] == [9, 0],
                "invalid S3 image header"
            );
            payload.extend_from_slice(&bytes);
        } else {
            for (i, b) in bytes.chunks_exact(512).enumerate() {
                let header = [
                    0x0a324655,
                    0x9e5d5157,
                    0x2000,
                    BASE + i as u32 * 256,
                    256,
                    i as u32,
                    (bytes.len() / 512) as u32,
                    FAMILY,
                ];
                ensure!(
                    header
                        .iter()
                        .zip(b.chunks_exact(4))
                        .all(|(word, chunk)| word.to_le_bytes() == chunk)
                        && b[508..] == 0x0ab16f30_u32.to_le_bytes(),
                    "invalid RP2040 UF2 block {i}"
                );
                payload.extend_from_slice(&b[32..288]);
            }
        }
        let marker = if meta.esp() {
            b"TZNPROBE-ESP/"
        } else {
            b"TZNPROBE-UF2/"
        };
        let mut positions = payload
            .windows(marker.len())
            .enumerate()
            .filter(|(_, w)| *w == marker);
        let (offset, _) = positions.next().context("missing tznprobe descriptor")?;
        ensure!(
            positions.next().is_none()
                && payload[offset..].starts_with(format!("{}\0", meta.descriptor()).as_bytes()),
            "embedded firmware identity mismatch"
        );
        Ok(Self {
            meta,
            bytes,
            custom,
        })
    }
    pub fn load(path: &Path, custom: bool, progress: &Progress) -> Result<Self> {
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("uf2") || e.eq_ignore_ascii_case("bin")),
            "select a .uf2 or .bin file"
        );
        let bytes = read(path, MAX)?;
        let sidecar = path.with_extension("json");
        let meta = if custom {
            serde_json::from_slice(
                &read(&sidecar, 16384).context("custom images require the matching build JSON")?,
            )?
        } else {
            let hash = digest(&bytes);
            let receipt = cache()?.join(format!("{hash}.json"));
            let trusted: Metadata = if receipt.try_exists()? {
                serde_json::from_slice(&read(&receipt, 16384)?)?
            } else {
                let latest = crate::latest_for(
                    progress,
                    path.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("bin")),
                )?;
                ensure!(
                    latest.firmware.sha256 == hash,
                    "not the latest compatible official image and no matching cached receipt"
                );
                latest.firmware
            };
            if sidecar.try_exists()? {
                ensure!(
                    serde_json::from_slice::<Metadata>(&read(&sidecar, 16384)?)? == trusted,
                    "sidecar differs from published metadata"
                );
            }
            trusted
        };
        let image = Self::new(meta, bytes, custom)?;
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(image.meta.extension())),
            "image extension mismatch"
        );
        if !custom {
            image.receipt()?;
        }
        Ok(image)
    }
    fn receipt(&self) -> Result<PathBuf> {
        let folder = cache()?;
        save(
            &folder.join(format!("{}.json", self.meta.sha256)),
            &serde_json::to_vec_pretty(&self.meta)?,
        )?;
        Ok(folder)
    }
    pub(crate) fn save(&self, output: Option<&Path>) -> Result<PathBuf> {
        let folder = self.receipt()?;
        let path = output.map(PathBuf::from).unwrap_or_else(|| {
            folder.join(format!("{}.{}", self.meta.sha256, self.meta.extension()))
        });
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(self.meta.extension())),
            "destination extension does not match firmware"
        );
        save(&path, &self.bytes)?;
        if output.is_some() {
            save(
                &path.with_extension("json"),
                &serde_json::to_vec_pretty(&self.meta)?,
            )?;
        }
        Ok(path)
    }
}

fn cache() -> Result<PathBuf> {
    let path = tznprobe_core::home()?.join(".firmware");
    tznprobe_core::private(&path)?;
    Ok(path)
}
fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "expected a regular file"
    );
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= limit, "file too large");
    Ok(data)
}
fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    if path.try_exists()? {
        ensure!(
            read(path, bytes.len())? == bytes,
            "destination already exists with other contents"
        );
        return Ok(());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    for ancestor in parent.ancestors() {
        ensure!(
            !ancestor.join("INFO_UF2.TXT").try_exists()?,
            "save to a local directory, use Flash for a recovery drive"
        );
    }
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(path)?;
    Ok(())
}
