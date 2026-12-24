use super::*;
use plist::{Dictionary, Value};
fn tree(cmd: &str, args: &[&str]) -> Result<Value> {
    Ok(Value::from_reader(std::io::Cursor::new(output(
        cmd, args,
    )?))?)
}
fn children(node: &Dictionary) -> impl Iterator<Item = &Dictionary> {
    node.get("IORegistryEntryChildren")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_dictionary)
}
fn disks(node: &Dictionary, out: &mut Vec<String>) {
    if let Some(name) = node.get("BSD Name").and_then(Value::as_string)
        && name.starts_with("disk")
        && name.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        out.push(name.to_string());
    }
    for child in children(node) {
        if !child.contains_key("idVendor") {
            disks(child, out);
        }
    }
}
fn devices(pid: u64) -> Result<Vec<(String, Dictionary)>> {
    let data = tree(
        "/usr/sbin/ioreg",
        &["-a", "-p", "IOService", "-r", "-c", "IOUSBHostDevice"],
    )?;
    let mut out = vec![];
    for node in data
        .as_array()
        .context("expected USB devices")?
        .iter()
        .filter_map(Value::as_dictionary)
    {
        let number = |k: &str| node.get(k).and_then(Value::as_unsigned_integer);
        if (matches!(
            (pid, number("idVendor"), number("idProduct")),
            (3, Some(0x2e8a), Some(3))
                | (4, Some(0x2e8a), Some(4))
                | (4, Some(0x303a), Some(0x1001))
        ) || (pid == 4
            && number("idVendor") == Some(tznprobe_transport::S3_USB.0.into())
            && number("idProduct") == Some(tznprobe_transport::S3_USB.1.into())))
            && let Some(port) = number("locationID").filter(|p| *p != 0)
        {
            out.push((format!("{port:08x}"), node.clone()));
        }
    }
    Ok(out)
}
pub(super) fn runtime() -> Result<Vec<(String, String)>> {
    Ok(devices(4)?
        .into_iter()
        .filter_map(|(p, node)| Some((node.get("USB Serial Number")?.as_string()?.to_string(), p)))
        .collect())
}
pub(super) fn volumes() -> Result<Vec<Recovery>> {
    let mut out = vec![];
    for (location, node) in devices(3)? {
        let mut names = vec![];
        disks(&node, &mut names);
        for name in names {
            let data = tree(
                "/usr/sbin/diskutil",
                &["info", "-plist", &format!("/dev/{name}")],
            )?;
            let info = data.as_dictionary().context("expected disk information")?;
            let text = |k: &str| info.get(k).and_then(Value::as_string);
            if text("FilesystemType") == Some("msdos")
                && text("DeviceIdentifier") == Some(&name)
                && info.get("Writable").and_then(Value::as_boolean) == Some(true)
                && let Some(root) = text("MountPoint")
            {
                out.push(Recovery {
                    location: location.clone(),
                    root: root.into(),
                    token: format!("{name}/{:?}", node.get("IORegistryEntryID")),
                });
            }
        }
    }
    Ok(out)
}
#[test]
fn only_disks_in_same_device() {
    let mut disk = Dictionary::new();
    disk.insert("BSD Name".into(), "disk4s1".into());
    let mut child = disk.clone();
    child.insert("idVendor".into(), 1_i64.into());
    let mut parent = Dictionary::new();
    parent.insert(
        "IORegistryEntryChildren".into(),
        Value::Array(vec![disk.into(), child.into()]),
    );
    let mut names = vec![];
    disks(&parent, &mut names);
    assert_eq!(names, ["disk4s1"]);
}
