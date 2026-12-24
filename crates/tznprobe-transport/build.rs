// Use the board's USB identity for enumeration on all three host platforms.
fn main() {
    let path = "../../app/boards/esp32s3_devkitc_esp32s3_procpu.conf";
    println!("cargo:rerun-if-changed={path}");
    let config = std::fs::read_to_string(path).unwrap();
    let read = |key: &str| {
        let values: Vec<_> = config.lines().filter_map(|l| l.strip_prefix(key)).collect();
        assert_eq!(values.len(), 1);
        u16::from_str_radix(values[0].trim_start_matches("0x"), 16).unwrap()
    };
    let (vid, pid) = (read("CONFIG_PROBE_VID="), read("CONFIG_PROBE_PID="));
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(
        out.join("usb.rs"),
        format!("pub const S3_USB:(u16,u16)=({vid},{pid});"),
    )
    .unwrap();
}
