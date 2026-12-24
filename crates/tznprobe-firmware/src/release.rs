use crate::{
    Image, Metadata, Progress,
    image::{MAX, digest},
};
use anyhow::{Context, Result, bail, ensure};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

const REPO: &str = "leograba/uart-debug-probe";

#[derive(Deserialize)]
struct Entry {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: usize,
    digest: Option<String>,
}
#[derive(Deserialize)]
struct Manifest {
    tag: String,
    commit: String,
    assets: Vec<String>,
    firmware: serde_json::Value,
    #[serde(default)]
    esp_firmware: serde_json::Value,
    #[serde(default)]
    bundled_firmware: Option<serde_json::Value>,
    #[serde(default)]
    firmware_source_tag: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Release {
    tag: String,
    pub firmware: Metadata,
    pub notes: String,
}
impl Entry {
    fn asset(&self, name: &str) -> Result<&Asset> {
        let mut found = self.assets.iter().filter(|a| a.name == name);
        let item = found.next().context("incomplete GitHub release")?;
        ensure!(found.next().is_none(), "duplicate release asset");
        Ok(item)
    }
    fn get(&self, fetch: &Fetch, name: &str, max: usize) -> Result<Vec<u8>> {
        let asset = self.asset(name)?;
        ensure!(
            asset.size > 0 && asset.size <= max,
            "invalid size of {name}"
        );
        let data = fetch(&url(&self.tag_name, name), asset.size)?;
        ensure!(
            data.len() == asset.size
                && asset.digest.as_deref() == Some(&format!("sha256:{}", digest(&data))),
            "GitHub digest mismatch for {name}"
        );
        Ok(data)
    }
}
fn url(tag: &str, name: &str) -> String {
    format!("https://github.com/{REPO}/releases/download/{tag}/{name}")
}
type Fetch<'a> = dyn Fn(&str, usize) -> Result<Vec<u8>> + 'a;
fn client(progress: &Progress) -> impl Fn(&str, usize) -> Result<Vec<u8>> + '_ {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(4)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(45)))
        .timeout_per_read(Some(Duration::from_secs(12)))
        .user_agent(concat!("tznprobe/", env!("CARGO_PKG_VERSION")))
        .build()
        .new_agent();
    move |uri, max| {
        progress.check()?;
        let mut response = match agent.get(uri).call() {
            Err(ureq::Error::StatusCode(403 | 429)) => {
                bail!("GitHub request limited, try again later")
            }
            r => r.context("GitHub download failed")?,
        };
        ensure!(
            response.status().as_u16() == 200,
            "unexpected download status"
        );
        let mut data = Vec::new();
        let mut buf = [0; 16384];
        let mut body = response.body_mut().as_reader();
        loop {
            progress.check()?;
            let n = body.read(&mut buf)?;
            if n == 0 {
                break;
            }
            ensure!(data.len() + n <= max, "oversized GitHub response");
            data.extend_from_slice(&buf[..n]);
            if uri.ends_with(".uf2") || uri.ends_with(".bin") {
                progress.report(&format!("Downloading {} of {max} bytes", data.len()));
            }
        }
        Ok(data)
    }
}
#[cfg(test)]
fn find(fetch: &Fetch) -> Result<Release> {
    find_for(fetch, false)
}
fn find_for(fetch: &Fetch, esp: bool) -> Result<Release> {
    let entries: Vec<Entry> = serde_json::from_slice(&fetch(
        &format!("https://api.github.com/repos/{REPO}/releases?per_page=30"),
        4 * 1024 * 1024,
    )?)?;
    let mut stable: Vec<_> = entries
        .into_iter()
        .filter(|e| !e.draft && !e.prerelease)
        .filter_map(|e| {
            let v = Version::parse(e.tag_name.strip_prefix('v')?).ok()?;
            (v.pre.is_empty() && v.build.is_empty()).then_some((v, e))
        })
        .collect();
    stable.sort_by(|a, b| b.0.cmp(&a.0));
    for (v, e) in stable {
        if v < Version::new(3, 1, 0) || !e.assets.iter().any(|a| a.name == "release.json") {
            continue;
        }
        let data: Manifest = serde_json::from_slice(&e.get(fetch, "release.json", 65536)?)?;
        ensure!(data.tag == e.tag_name, "release tag mismatch");
        let Some(mut data) = resolve_bundle(data)? else {
            continue;
        };
        if esp {
            data.firmware = data.esp_firmware;
        }
        if data.firmware["schema"] != 1
            || data.firmware["pairing_layout"] != if esp { 2 } else { 1 }
        {
            continue;
        }
        if let Some(hosts) = data.firmware["hosts"].as_str()
            && !semver::VersionReq::parse(hosts)?
                .matches(&Version::parse(env!("CARGO_PKG_VERSION"))?)
        {
            continue;
        }
        let firmware: Metadata = serde_json::from_value(data.firmware)?;
        firmware.validate(false)?;
        ensure!(firmware.esp() == esp, "release board mismatch");
        ensure!(firmware.commit == data.commit, "firmware source mismatch");
        let name = firmware.filename();
        let side = name.replace(".uf2", ".json").replace(".bin", ".json");
        for file in [&name, &side, "FIRMWARE-NOTICES.txt"] {
            ensure!(
                data.assets.iter().filter(|n| n.as_str() == file).count() == 1,
                "missing or duplicate firmware asset"
            );
            e.asset(file)?;
        }
        let asset = e.asset(&name)?;
        ensure!(
            asset.size == firmware.size
                && asset.digest.as_deref() == Some(&format!("sha256:{}", firmware.sha256)),
            "inconsistent release checksum"
        );
        if !firmware.compatible() {
            continue;
        }
        ensure!(
            serde_json::from_slice::<Metadata>(&e.get(fetch, &side, 16384)?)? == firmware,
            "firmware metadata mismatch"
        );
        let notes = format!("https://github.com/{REPO}/releases/tag/{}", data.tag);
        return Ok(Release {
            tag: data.tag,
            firmware,
            notes,
        });
    }
    bail!("no compatible stable firmware in the latest 30 releases")
}

pub fn latest(progress: &Progress) -> Result<Release> {
    latest_for(progress, false)
}
pub fn latest_for(progress: &Progress, esp: bool) -> Result<Release> {
    progress.report("Checking stable GitHub releases");
    find_for(&client(progress), esp)
}
impl Release {
    pub fn download(&self, output: Option<&Path>, progress: &Progress) -> Result<(Image, PathBuf)> {
        let data = client(progress)(
            &url(&self.tag, &self.firmware.filename()),
            self.firmware.size.min(MAX),
        )?;
        progress.check()?;
        let image = Image::new(self.firmware.clone(), data, false)?;
        let path = image.save(output)?;
        Ok((image, path))
    }
}
#[test]
fn github_chain_and_stable_selection() {
    use serde_json::json;
    let (m, bytes) = crate::tests::fixture();
    let tag = "v3.1.0";
    let name = m.filename();
    let side = name.replace(".uf2", ".json").replace(".bin", ".json");
    let asset = |n: &str, data: &[u8]| json!({"name":n,"size":data.len(),"digest":format!("sha256:{}",digest(data))});
    let manifest=json!({"tag":tag,"commit":m.commit,"assets":[name,side,"FIRMWARE-NOTICES.txt"],"firmware":m}).to_string();
    let metadata = json!(m).to_string();
    let row = json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[asset(&name,&bytes),asset(&side,metadata.as_bytes()),asset("release.json",manifest.as_bytes()),asset("FIRMWARE-NOTICES.txt",b"ok")]});
    let mut rows = json!([{"tag_name":"v3.0.0","draft":false,"prerelease":false,"assets":[]},{"tag_name":"v4.0.0","draft":false,"prerelease":true,"assets":[]},row]);
    let get = |entries: &serde_json::Value| {
        find(&|url, _| {
            if url.starts_with("https://api.github.com/") {
                return Ok(entries.to_string().into_bytes());
            }
            if url.ends_with("/release.json") {
                return Ok(manifest.clone().into_bytes());
            }
            ensure!(url.ends_with(&side), "unexpected url");
            Ok(metadata.clone().into_bytes())
        })
    };
    rows.as_array_mut()
        .unwrap()
        .push(json!({"tag_name":"v4.0.0","draft":false,"prerelease":false,"assets":[]}));
    assert_eq!(get(&rows).unwrap().firmware, m);
    for i in 0..3 {
        let mut bad = rows.clone();
        bad[2]["assets"][i]["digest"] = json!("bad");
        assert!(get(&bad).is_err());
    }
    rows[2]["draft"] = json!(true);
    assert!(get(&rows).is_err());
}

/// Firmware that host-only releases carry unchanged: the tag that built it,
/// the SHA-256 of its UF2 and its source commit.
const BUNDLES: [(&str, &str, &str); 3] = [
    (
        "v3.1.0",
        "dcc23a57bf7684345dc79faacc461a09a3561f752236e172614161584e9d7655",
        "7c2ed2ababb3a1197c1f968fab7a54bf5c49e30c",
    ),
    (
        "v3.6.0",
        "9172d6a222d7f40cdf70447a74f7e898a005b42b294bcebe51a6c52c40b8f369",
        "b6fe279763c3facd370890c3d91cde9f71d4bae5",
    ),
    (
        "v3.8.0",
        "359e738f83b03b89507c8c183dcb9cf3d0231ce2654e5552bbadce9813c31572",
        "5f74987e15d19406c0ea123e91c69c2041803fb7",
    ),
];

fn resolve_bundle(mut data: Manifest) -> Result<Option<Manifest>> {
    if let Some(bundled) = data.bundled_firmware.take() {
        ensure!(data.firmware.is_null(), "ambiguous firmware bundle");
        let Some((_, _, source)) = BUNDLES.iter().find(|(tag, hash, _)| {
            data.firmware_source_tag.as_deref() == Some(*tag) && bundled["sha256"] == *hash
        }) else {
            return Ok(None);
        };
        data.commit = (*source).into();
        data.firmware = bundled;
    }
    Ok((!data.firmware.is_null()).then_some(data))
}

#[test]
fn host_only_provenance() -> Result<()> {
    use serde_json::json;
    let mut data = json!({"tag":"v3.2.0","commit":"host","firmware":null,"assets":[],"firmware_source_tag":"v3.1.0"});
    let check = |v: &serde_json::Value| resolve_bundle(serde_json::from_value(v.clone())?);
    assert!(check(&data)?.is_none());
    data["bundled_firmware"] = json!({"sha256":"bad"});
    assert!(check(&data)?.is_none());
    for (tag, hash, source) in BUNDLES {
        data["firmware_source_tag"] = json!(tag);
        data["bundled_firmware"]["sha256"] = json!(hash);
        assert_eq!(check(&data)?.unwrap().commit, source);
    }
    // A known image under another release's tag is not accepted.
    data["firmware_source_tag"] = json!("v3.1.0");
    assert!(check(&data)?.is_none());
    data["bundled_firmware"]["sha256"] = json!(BUNDLES[0].1);
    data["firmware_source_tag"] = json!("other");
    assert!(check(&data)?.is_none());
    data["firmware"] = json!({});
    assert!(check(&data).is_err());
    Ok(())
}
