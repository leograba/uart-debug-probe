//! Register via each client's configuration command. Never parse a user's secrets.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub const CLIENTS: [&str; 6] = ["claude", "codex", "hermes", "pi", "command-code", "cline"];

fn resolve(name: &str) -> Option<PathBuf> {
    let mut dirs = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .collect::<Vec<_>>();
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(home).join(".local/bin"));
    }
    if cfg!(target_os = "macos") {
        dirs.extend([
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ]);
    }
    let extensions: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    for dir in dirs.into_iter().filter(|p| p.is_absolute()) {
        for ext in extensions {
            let file = dir.join(format!("{name}{ext}"));
            if file.is_file() {
                return Some(file);
            }
        }
    }
    None
}

fn arguments(client: &str, exe: &str, remove: bool) -> Result<Vec<String>> {
    ensure!(
        CLIENTS.contains(&client),
        "choose claude, codex, hermes, pi, command-code or cline"
    );
    let mut args = vec!["mcp", if remove { "remove" } else { "add" }, "tznprobe"];
    if client == "cline" && !remove {
        args.push("--yes");
    }
    if matches!(client, "claude" | "command-code") {
        args.extend(["--scope", "user"]);
    }
    if !remove {
        args.extend(["--", exe, "agent", "mcp"]);
    }
    Ok(args.into_iter().map(str::to_owned).collect())
}

fn execute(program: &std::path::Path, args: &[String], hermes: bool, remove: bool) -> Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    if hermes {
        // Accept the default tool set. The default for replacing an entry is No.
        let _ = input.write_all(b"\n");
    }
    drop(input);
    let mut output = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0; 4096];
        let mut bytes = vec![];
        while let Ok(n) = output.read(&mut buf) {
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&buf[..n]);
            if bytes.len() > 32768 {
                bytes.drain(..bytes.len() - 32768);
            }
        }
        let _ = tx.send(bytes);
    });
    let end = Instant::now() + Duration::from_secs(100);
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                "client command failed. Check existing tznprobe settings or run the previewed command directly"
            );
            if hermes {
                let bytes = rx.recv_timeout(Duration::from_secs(2))?;
                let text = String::from_utf8_lossy(&bytes);
                let expected = if remove {
                    "Removed 'tznprobe'"
                } else {
                    "Saved 'tznprobe'"
                };
                ensure!(
                    text.contains(expected) && !text.contains("(disabled)"),
                    "Hermes registration state unknown. Check its MCP list."
                );
            }
            return Ok(());
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("client timed out, registration state unknown. Check its MCP list.")
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn configure(client: &str, apply: bool, remove: bool) -> Result<Value> {
    let mut exe = std::env::current_exe()?;
    if exe.file_stem().is_some_and(|s| s == "tznprobe-gui") {
        exe.set_file_name(format!("tznprobe{}", std::env::consts::EXE_SUFFIX));
        if !exe.is_file() {
            exe = resolve("tznprobe").unwrap_or_else(|| "tznprobe".into());
        }
    }
    let path = exe.to_str().context("non-UTF8 executable path")?;
    let args = arguments(client, path, remove)?;
    let program = resolve(client);
    if apply {
        ensure!(
            remove || exe.is_absolute(),
            "install the CLI next to the app or on PATH"
        );
        execute(
            program
                .as_deref()
                .context("install the selected client and check PATH")?,
            &args,
            client == "hermes",
            remove,
        )?;
    }
    Ok(json!({
        "program":client,"resolved":program,"arguments":args,"applied":apply,
        "server":{"command":path,"args":["agent","mcp"]},
        "notice":if remove{"Removes the user-level tznprobe MCP entry."}else{"May replace a user-level tznprobe entry. Restart the agent after applying. Open Coding agents or run tznprobe agent permissions for requests."}
    }))
}

#[test]
fn no_shell_or_custom_executable() {
    for c in CLIENTS {
        let args = arguments(c, "a path", false).unwrap();
        assert!(args.ends_with(&["a path".into(), "agent".into(), "mcp".into()]));
        assert_eq!(arguments(c, "a path", true).unwrap()[1], "remove");
    }
    assert!(arguments("custom", "x", false).is_err());
}
