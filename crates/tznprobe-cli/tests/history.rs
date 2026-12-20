use std::process::Command;
use tznprobe_core::history::now_us;

#[test]
fn binary_history_roundtrip() -> anyhow::Result<()> {
    let home = std::env::temp_dir().join(format!("tz-history-{}-{}", std::process::id(), now_us()));
    std::fs::create_dir(&home)?;
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_tznprobe"))
            .env("TZNPROBE_HOME", &home)
            .arg("history")
            .args(args)
            .output()
            .unwrap()
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700))?;
    }
    // Build the synthetic fixture using the CLI's own schema, without touching global environment.
    assert!(run(&["list"]).status.success());
    {
        let db = rusqlite::Connection::open(home.join(".history/rx-v1.sqlite"))?;
        db.execute(
            "INSERT INTO sessions(id,probe,uart,transport,started) VALUES ('rx','bench',0,'usb',?)",
            [now_us()],
        )?;
        for data in [b"\0bo".as_slice(), b"ot\xff"] {
            db.execute("INSERT INTO chunks(session,received,lost,payload,generation) VALUES ('rx',?,0,?,0)",rusqlite::params![now_us(),data])?;
        }
    }
    let logs = run(&["logs", "rx", "--json", "--last", "--search", "boot"]);
    assert!(logs.status.success(), "{:?}", logs.stderr);
    let value: serde_json::Value = serde_json::from_slice(&logs.stdout)?;
    assert_eq!(value["cursor"], 2);
    assert_eq!(value["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(run(&["replay", "rx"]).stdout, b"\0boot\xff");
    for action in ["pause", "resume", "pin", "unpin", "delete"] {
        assert!(run(&[action, "rx"]).status.success());
    }
    assert!(!run(&["replay", "rx"]).status.success());
    std::fs::remove_dir_all(home)?;
    Ok(())
}
