use super::*;
use std::{os::unix::fs::MetadataExt, path::Path};

fn devices(pid: &str) -> Result<Vec<PathBuf>> {
    let mut paths = vec![];
    for entry in fs::read_dir("/sys/bus/usb/devices")?.flatten() {
        let p = entry.path();
        let attr = |key| fs::read_to_string(p.join(key)).unwrap_or_default();
        if matches!(
            (pid, attr("idVendor").trim(), attr("idProduct").trim()),
            ("0003", "2e8a", "0003") | ("0004", "2e8a", "0004") | ("0004", "303a", "1001")
        ) || (pid == "0004"
            && attr("idVendor").trim() == format!("{:04x}", tznprobe_transport::S3_USB.0)
            && attr("idProduct").trim() == format!("{:04x}", tznprobe_transport::S3_USB.1))
        {
            paths.push(p.canonicalize()?);
        }
    }
    Ok(paths)
}

fn port(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}
pub(super) fn runtime() -> Result<Vec<(String, String)>> {
    devices("0004")?
        .iter()
        .filter(|p| p.join("serial").is_file())
        .map(|p| {
            Ok((
                fs::read_to_string(p.join("serial"))?.trim().to_string(),
                port(p),
            ))
        })
        .collect()
}
fn mount(line: &str) -> Option<(&str, PathBuf)> {
    let (left, right) = line.split_once(" - ")?;
    let fields: Vec<_> = left.split_ascii_whitespace().collect();
    if fields.len() < 6
        || fields[3] != "/"
        || !fields[5].split(',').any(|v| v == "rw")
        || !right.starts_with("vfat ")
        || !right
            .split_ascii_whitespace()
            .nth(2)
            .is_some_and(|opts| opts.split(',').any(|o| o == "rw"))
    {
        return None;
    }
    Some((
        fields[2],
        fields[4]
            .replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\012", "\n")
            .replace("\\134", "\\")
            .into(),
    ))
}
pub(super) fn volumes() -> Result<Vec<Recovery>> {
    let devices = devices("0003")?;
    let mut out = vec![];
    for (id, root) in fs::read_to_string("/proc/self/mountinfo")?
        .lines()
        .filter_map(mount)
    {
        let Ok(block) = Path::new("/sys/dev/block").join(id).canonicalize() else {
            continue;
        };
        for p in &devices {
            if block.starts_with(p) {
                let dev = root.symlink_metadata()?.dev();
                if format!("{}:{}", libc::major(dev), libc::minor(dev)) == id {
                    out.push(Recovery {
                        location: port(p),
                        root: root.clone(),
                        token: format!("{}:{id}", fs::read_to_string(p.join("devnum"))?.trim()),
                    });
                }
            }
        }
    }
    Ok(out)
}
#[test]
fn only_writable_fat_roots() {
    let entry = r"5 10 8:1 / /a\040b rw,nosuid - vfat /dev/sda1 rw";
    assert_eq!(mount(entry), Some(("8:1", "/a b".into())));
    for bad in [
        entry.replace("rw,", "ro,"),
        entry.replace("vfat", "ext4"),
        entry.replace("sda1 rw", "sda1 ro"),
        entry.replace(" / ", " /sub "),
    ] {
        assert!(mount(&bad).is_none());
    }
}
