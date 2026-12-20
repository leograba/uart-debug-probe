use anyhow::{Context, Result, bail, ensure};
use openssl::rand::rand_bytes;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use tznprobe_transport::{Usb, discover, shell, wait_for};

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
pub fn private(path: &Path) -> Result<()> {
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.recursive(true).create(path)?;
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_dir(), "invalid profile directory");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            meta.mode() & 0o077 == 0,
            "private directory required (chmod 700)"
        )
    }
    Ok(())
}
pub fn home() -> Result<PathBuf> {
    let p = if let Some(v) = std::env::var_os("TZNPROBE_HOME") {
        PathBuf::from(v)
    } else {
        #[cfg(windows)]
        let base = dirs::data_local_dir();
        #[cfg(not(windows))]
        let base = dirs::home_dir();
        base.context("no user directory")?.join(".tznprobe")
    };
    ensure!(p.is_absolute(), "expected absolute profile path");
    private(&p)?;
    Ok(p)
}
fn save_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut opts = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.create_new(true).write(true).open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}
const KEYS: [&str; 5] = [
    "uart0.key",
    "uart1.key",
    "monitor0.key",
    "monitor1.key",
    "control.key",
];
pub fn key(dir: &Path, n: usize) -> Result<[u8; 32]> {
    let path = dir.join(KEYS[n]);
    let meta = path
        .symlink_metadata()
        .context("endpoint key unavailable")?;
    ensure!(
        meta.is_file() && meta.len() == 32,
        "expected 32-byte endpoint key"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(meta.mode() & 0o077 == 0, "keys need mode 600")
    }
    fs::read(path)?
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid key"))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Profile {
    pub version: u8,
    pub alias: String,
    pub serial: String,
    pub host: Option<String>,
    #[serde(skip)]
    pub usb: Option<Usb>,
}
impl Profile {
    pub fn dir(&self) -> Result<PathBuf> {
        ensure!(valid_name(&self.alias), "invalid alias");
        Ok(home()?.join(&self.alias))
    }
    pub fn info(&self) -> serde_json::Value {
        serde_json::json!({"alias":self.alias,"serial":self.serial,"host":self.host,"usb":self.usb,"uarts":[0,1]})
    }
}
pub fn list() -> Result<Vec<Profile>> {
    let mut result: Vec<Profile> = vec![];
    for item in home()?.read_dir()? {
        let item = item?;
        let path = item.path().join("profile.toml");
        if item.file_name().to_string_lossy().starts_with('.')
            || !item.file_type()?.is_dir()
            || !path.is_file()
        {
            continue;
        }
        let Ok(p) = fs::read_to_string(path)
            .ok()
            .and_then(|s| toml::from_str::<Profile>(&s).ok())
            .context("invalid profile")
        else {
            eprintln!("Skipping unreadable profile");
            continue;
        };
        if p.version != 1
            || !valid_name(&p.alias)
            || p.dir()? != item.path()
            || !valid_name(&p.serial)
        {
            eprintln!("Skipping invalid profile");
            continue;
        }
        result.push(p);
    }
    for device in discover()? {
        if result.iter().any(|p| p.serial == device.serial) {
            for p in result.iter_mut().filter(|p| p.serial == device.serial) {
                p.usb = Some(device.clone())
            }
        } else {
            result.push(Profile {
                alias: device.serial.clone(),
                serial: device.serial.clone(),
                usb: Some(device),
                version: 1,
                host: None,
            });
        }
    }
    result.sort_by_key(|p| p.alias.clone());
    Ok(result)
}
pub fn select(alias: Option<&str>) -> Result<Profile> {
    let mut all = list()?
        .into_iter()
        .filter(|p| alias.is_none_or(|a| a == p.alias || a.eq_ignore_ascii_case(&p.serial)));
    let p = all
        .next()
        .context("no matching probe (run tznprobe list)")?;
    ensure!(all.next().is_none(), "select a unique probe with --probe");
    Ok(p)
}

pub enum Setup<'a> {
    Import(&'a Path),
    Pair(&'a str, &'a str),
    UsbOnly,
}
/// Publish the entire profile in one rename only after confirmation.
/// Do not replace old credentials, even on ambiguous USB results.
pub fn setup(mut p: Profile, alias: &str, mode: Setup) -> Result<Profile> {
    ensure!(
        valid_name(alias) && valid_name(&p.serial),
        "invalid alias or identity"
    );
    ensure!(alias != "ports", "reserved profile name");
    p.version = 1;
    p.alias = alias.to_string();
    let root = home()?;
    let lock = fs::File::create(root.join(".configure"))?;
    lock.try_lock()?;
    let dest = p.dir()?;
    ensure!(!dest.exists(), "profile already exists, choose a new alias");
    let staged = root.join(format!(".{alias}.pending"));
    ensure!(
        !staged.exists(),
        "pending profile exists; preserve it and use another alias"
    );
    if let Some(usb) = &p.usb
        && p.host.is_none()
        && !matches!(mode, Setup::UsbOnly)
    {
        let (mut console, _) = usb.console()?;
        let status = shell(&mut *console, "wifi status", "wifi=")?;
        p.host = status
            .split_whitespace()
            .find_map(|v| v.strip_prefix("host=").map(String::from));
    }
    let mut keys = [[0; 32]; 5];
    let mut present = [false; 5];
    match mode {
        Setup::Import(from) => {
            for (i, file) in KEYS.iter().enumerate() {
                if from.join(file).try_exists()? {
                    keys[i] = key(from, i)?;
                    present[i] = true
                }
            }
            ensure!(
                present.contains(&true) && p.host.is_some(),
                "need endpoint keys and a hostname"
            );
        }
        Setup::Pair(..) => {
            for k in &mut keys {
                rand_bytes(k)?
            }
            let (_, status) = p.usb.as_ref().context("pairing requires USB")?.console()?;
            present[..4].fill(true);
            present[4] = status.split_whitespace().any(|s| s == "pair=2");
        }
        Setup::UsbOnly => {}
    }
    private(&staged)?;
    let mut cleanup = Pending(Some(staged.clone()));
    for (i, name) in KEYS.iter().enumerate() {
        if present[i] {
            save_new(&staged.join(name), &keys[i])?;
        }
    }
    if let Setup::Pair(ssid, password) = mode {
        let usb = p.usb.as_ref().context("pairing requires USB")?;
        let mut seed = [0; 48];
        rand_bytes(&mut seed)?;
        let frame = tznprobe_protocol::pair_frame(
            ssid.as_bytes(),
            password.as_bytes(),
            &keys[..if present[4] { 5 } else { 4 }],
            &seed,
        )?;
        let (mut c, status) = usb.console()?;
        ensure!(
            status.contains("mode=live")
                && status.matches("dtr=0 active=0").count() == 2
                && shell(&mut *c, "sessions", "UART1 owner=")?
                    .matches("owner=none monitor=0")
                    .count()
                    == 2,
            "close sessions and diagnostics"
        );
        if present[4] {
            ensure!(
                status.split_whitespace().any(|s| s == "pair=2"),
                "probe capabilities changed"
            );
            shell(&mut *c, "pair2", "pair ready v2")?;
        } else {
            shell(&mut *c, "pair", "pair ready v1")?;
        }
        c.set_timeout(Duration::from_secs(4))?;
        cleanup.0 = None;
        c.write_all(&frame)?;
        c.set_timeout(Duration::from_millis(50))?;
        wait_for(&mut *c, "pair result=0").context("unconfirmed pairing; pending keys retained")?;
        c.write_all(b"reboot\r")?;
        drop(c);
        let end = Instant::now() + Duration::from_secs(6);
        while discover()?.iter().any(|u| u.serial == p.serial) {
            ensure!(
                Instant::now() < end,
                "reboot not observed; pending keys retained"
            );
            thread::sleep(Duration::from_millis(40));
        }
        let deadline = Instant::now() + Duration::from_secs(35);
        loop {
            if let Some(u) = discover()?.into_iter().find(|u| u.serial == p.serial)
                && let Ok((mut c, _)) = u.console()
                && let Ok(s) = shell(&mut *c, "wifi status", "wifi=online")
            {
                p.host = s
                    .split_whitespace()
                    .find_map(|v| v.strip_prefix("host=").map(String::from));
                if p.host.as_ref().is_some_and(|s| !s.is_empty()) {
                    p.usb = Some(u);
                    break;
                }
            }
            if Instant::now() >= deadline {
                bail!(
                    "pairing saved but offline; import the retained .{alias}.pending keys once online"
                )
            }
            thread::sleep(Duration::from_millis(400));
        }
    }
    save_new(
        &staged.join("profile.toml"),
        toml::to_string(&p)?.as_bytes(),
    )?;
    fs::rename(staged, dest)?;
    cleanup.0 = None;
    Ok(p)
}

struct Pending(Option<PathBuf>);
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            for k in KEYS.into_iter().chain(["profile.toml"]) {
                let _ = fs::remove_file(path.join(k));
            }
            let _ = fs::remove_dir(path);
        }
    }
}
