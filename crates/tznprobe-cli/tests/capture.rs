use std::process::Command;

#[test]
fn capture_rejects_explicit_line_settings_before_opening_a_probe() {
    for args in [
        ["--baud", "115200", "capture", "start"],
        ["capture", "start", "--format", "8N1"],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_tznprobe"))
            .env("TZNPROBE_HOME", "/nonexistent")
            .args(args)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("current UART settings"));
    }
}
