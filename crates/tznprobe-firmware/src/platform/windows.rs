use super::*;
fn scan(script: &str) -> Result<Vec<u8>> {
    let exe = PathBuf::from(std::env::var_os("SystemRoot").context("missing SystemRoot")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    output(
        exe.to_str().context("invalid system path")?,
        &[
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
function Location($id) {{
    $paths=(Get-PnpDeviceProperty -InstanceId $id -KeyName DEVPKEY_Device_LocationPaths).Data
    if ($paths.Count -lt 1) {{ throw 'No USB path' }}
    return [string]$paths[0]
}}
$rows = @( & {{
{script}
}} )
ConvertTo-Json -Compress -InputObject $rows
"#
            ),
        ],
    )
}
pub(super) fn runtime() -> Result<Vec<(String, String)>> {
    #[derive(serde::Deserialize)]
    struct Device {
        serial: String,
        port: String,
    }
    let rows: Vec<Device> = serde_json::from_slice(&scan(
        &r#"
    foreach ($d in Get-PnpDevice -PresentOnly -Class USB) {
        if ($d.InstanceId -match '^USB\\(?:VID_2E8A&PID_0004|S3_ID|VID_303A&PID_1001)\\([a-f0-9:]{12,17})$') {
            @{serial=$Matches[1];port=(Location $d.InstanceId)}
        }
    }"#.replace("S3_ID",&format!("VID_{:04X}&PID_{:04X}",tznprobe_transport::S3_USB.0,tznprobe_transport::S3_USB.1)),
    )?)?;
    Ok(rows.into_iter().map(|r| (r.serial, r.port)).collect())
}
pub(super) fn volumes() -> Result<Vec<Recovery>> {
    let candidates: Vec<Recovery> = serde_json::from_slice(&scan(
        r#"
    foreach ($d in Get-CimInstance Win32_DiskDrive -Filter "InterfaceType='USB'") {
        $id=$d.PNPDeviceID
        for ($i=0; $i -lt 6 -and $id; $i++) {
            if ($id -match '^USB\\VID_2E8A&PID_0003\\') {
                $disk=Get-Disk -Number $d.Index
                if ($disk.IsOffline -or $disk.IsReadOnly) { break }
                $port=Location $id
                foreach ($part in Get-Partition -DiskNumber $d.Index) {
                    foreach ($v in Get-Volume -Partition $part) {
                        if ($v.FileSystem -in 'FAT','FAT32' -and $v.DriveLetter) {
                            @{location=$port;root=$v.Path;token="$id/$($disk.Number)/$($v.UniqueId)"}
                        }
                    }
                }
                break
            }
            if ($id -match '^USB\\VID_' -and $id -notmatch '&MI_[0-9A-F]{2}\\') { break }
            $id=(Get-PnpDeviceProperty -InstanceId $id -KeyName DEVPKEY_Device_Parent).Data
        }
    }"#,
    )?)?;
    Ok(candidates.into_iter().filter(|v| guid(&v.root)).collect())
}
fn guid(root: &std::path::Path) -> bool {
    matches!(root.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Verbatim(s) if s.to_string_lossy().starts_with("Volume{")))
        && root.components().count() == 2
}
#[test]
fn letter_is_not_identity() {
    assert!(guid(std::path::Path::new(
        r"\\?\Volume{00000000-0000-0000-0000-000000000000}\"
    )));
    assert!(!guid(std::path::Path::new(r"D:\")));
}
