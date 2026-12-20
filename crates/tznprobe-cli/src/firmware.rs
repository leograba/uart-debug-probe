use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use serde_json::json;
use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
};
use tznprobe_firmware::{self as fw, Approval, Image, Target};

#[derive(Subcommand)]
pub enum Command {
    /// Compare a USB probe with the latest compatible stable firmware
    Check,
    /// Download and verify the latest compatible stable UF2 and JSON
    Download {
        /// Destination .uf2 path (default is the private cache)
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Show offline instructions and list mounted RP2040 recovery drives
    Recovery,
    /// Restart an idle USB probe into BOOTSEL without flashing
    Bootsel {
        /// Skip the prompt (requires --probe)
        #[arg(long)]
        yes: bool,
    },
    /// Verify and install a Pico W UF2 via USB. Disconnect targets first.
    Flash {
        /// Verified local UF2 (default is the latest compatible stable release)
        #[arg(long)]
        file: Option<PathBuf>,
        /// Trust a local tznprobe build and its JSON instead of published checksums
        #[arg(long, requires = "file")]
        custom: bool,
        /// Mounted BOOTSEL USB location from firmware recovery
        #[arg(long, conflicts_with = "probe", requires = "pico_w")]
        device: Option<String>,
        /// I checked the physical board is an original RP2040 Pico W
        #[arg(long, requires = "device")]
        pico_w: bool,
        /// Allow reinstalling the same firmware version
        #[arg(long)]
        reinstall: bool,
        /// Allow an older firmware version
        #[arg(long)]
        downgrade: bool,
        /// Check the image and target without rebooting or writing a device
        #[arg(long)]
        dry_run: bool,
        /// Skip the prompt (requires --probe or --device)
        #[arg(long)]
        yes: bool,
    },
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Download { .. } => "download",
            Self::Recovery => "recovery",
            Self::Bootsel { .. } => "bootsel",
            Self::Flash { .. } => "flash",
        }
    }
}

fn confirm(yes: bool, machine: bool, summary: &str) -> Result<()> {
    if yes {
        return Ok(());
    }
    ensure!(
        !machine && io::stdin().is_terminal(),
        "use --yes with an explicit target for unattended operation"
    );
    eprint!(
        "{summary}\nConfirm an original Pico W (RP2040). Disconnect targets. All USB and Wi-Fi links will drop. Type yes to continue > "
    );
    io::stderr().flush()?;
    let mut s = String::new();
    io::stdin().read_line(&mut s)?;
    ensure!(s.trim() == "yes", "cancelled");
    Ok(())
}
#[derive(Debug)]
pub struct Stage(pub &'static str);
impl std::fmt::Display for Stage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

pub fn run(cmd: &Command, alias: Option<&str>, machine: bool) -> Result<()> {
    let p = fw::Progress::new(move |s| {
        if machine {
            eprintln!("{}", json!({"progress":s}))
        } else {
            eprintln!("{s}")
        }
    });
    let cancel = p.clone();
    ctrlc::set_handler(move || {
        if cancel.cancel() {
            std::process::exit(130);
        }
    })?;
    let mut stage = "preflight";
    let result = (|| -> Result<()> {
        let (data, text) = match cmd {
            Command::Check => {
                stage = "release";
                let r = fw::latest(&p).context("check failed")?;
                stage = "probe";
                let installed = fw::installed(alias);
                let (state, current) = match &installed {
                    Ok(i) => (
                        i.comparison(&r.firmware),
                        format!("{} ({}, {})", i.version, i.revision, i.variant),
                    ),
                    Err(e) => ("unknown", format!("unavailable ({e:#})")),
                };
                if let (Some(_), Err(e)) = (alias, &installed) {
                    anyhow::bail!("probe unavailable: {e:#}");
                }
                (
                    json!({"release":r,"installed":installed.ok(),"state":state}),
                    format!(
                        "Installed {current}\nAvailable {} · {state}\n{}",
                        r.firmware.version, r.notes
                    ),
                )
            }
            Command::Download { output } => {
                stage = "download";
                let (image, path) = fw::latest(&p)?
                    .download(output.as_deref(), &p)
                    .context("download failed")?;
                let m = image.metadata();
                (
                    json!({"path":path,"firmware":m}),
                    format!(
                        "Verified Pico W firmware {} at {}\nSHA-256 {}",
                        m.version,
                        path.display(),
                        m.sha256
                    ),
                )
            }
            Command::Recovery => {
                let mut s = fw::STEPS.join("\n");
                let drives = fw::recovery();
                let error = drives.as_ref().err().map(|e| e.to_string());
                if let Some(e) = &error {
                    s.push_str(&format!("\nDrive discovery failed: {e}"));
                }
                let drives = drives.unwrap_or_default();
                if drives.is_empty() {
                    s.push_str("\nNo mounted RP2040 recovery drives.")
                }
                for d in &drives {
                    s.push_str(&format!("\n{}   {}", d.location, d.root.display()));
                }
                (
                    json!({"instructions":fw::STEPS,"devices":drives,"discovery_error":error}),
                    s,
                )
            }
            Command::Bootsel { yes } => {
                ensure!(!yes || alias.is_some(), "--yes requires --probe");
                let i = fw::installed(alias)?;
                let summary = format!(
                    "Enter BOOTSEL on {}",
                    Target::Running(i.clone()).description()
                );
                confirm(*yes, machine, &summary)?;
                let drive = i.bootsel(&p)?;
                (
                    json!({"recovery":drive}),
                    format!("BOOTSEL at {} · {}", drive.location, drive.root.display()),
                )
            }
            Command::Flash {
                file,
                custom,
                device,
                pico_w,
                reinstall,
                downgrade,
                dry_run,
                yes,
            } => {
                ensure!(
                    !yes || alias.is_some() || device.is_some(),
                    "--yes requires --probe or --device"
                );
                stage = "image";
                let image = match file {
                    Some(path) => Image::load(path, *custom, &p).context("image rejected")?,
                    None => fw::latest(&p)?.download(None, &p)?.0,
                };
                stage = "probe";
                let target = if let Some(port) = device {
                    Target::Manual(fw::select_recovery(port)?)
                } else {
                    Target::Running(fw::installed(alias)?)
                };
                let a = Approval {
                    pico_w: *pico_w,
                    reinstall: *reinstall,
                    downgrade: *downgrade,
                };
                let meta = image.metadata();
                stage = "approval";
                if let Target::Running(i) = &target
                    && i.version.major == 2
                {
                    ensure!(
                        i.version != meta.version || *reinstall,
                        "same version, use --reinstall"
                    );
                    ensure!(
                        i.version <= meta.version || *downgrade,
                        "older version, use --downgrade"
                    );
                }
                a.validate(&target, meta)?;
                stage = "preflight";
                target.preflight().context("target unavailable")?;
                let origin = if image.custom() {
                    "CUSTOM, locally trusted"
                } else {
                    "official"
                };
                let summary = format!(
                    "{} → {} Pico W {} ({})\nSHA-256 {}",
                    target.description(),
                    origin,
                    meta.version,
                    meta.revision,
                    meta.sha256
                );
                if *dry_run {
                    (
                        json!({"dry_run":true,"target":target,"firmware":meta,"custom":custom}),
                        format!("Dry run · {summary}\nDevice unchanged"),
                    )
                } else {
                    confirm(*yes, machine, &summary)?;
                    let installed = target.flash(image, a, &p).context("flash failed")?;
                    (
                        json!({"verified":installed}),
                        format!(
                            "Verified {} ({}) on USB {}",
                            installed.version, installed.revision, installed.serial
                        ),
                    )
                }
            }
        };
        if machine {
            println!("{data}")
        } else {
            println!("{text}")
        }
        Ok(())
    })();
    result.context(Stage(if p.locked() { "device" } else { stage }))
}

#[cfg(test)]
mod tests {
    use super::super::Args;
    use clap::Parser;
    #[test]
    fn explicit_recovery_target() {
        for args in [
            "--custom",
            "--device x",
            "--pico-w",
            "--probe abc --device x --pico-w",
        ] {
            assert!(
                Args::try_parse_from(
                    ["tznprobe", "fw", "flash"]
                        .into_iter()
                        .chain(args.split_whitespace())
                )
                .is_err()
            );
        }
        assert!(
            Args::try_parse_from(["tznprobe", "firmware", "flash", "--device", "x", "--pico-w"])
                .is_ok()
        );
    }
}
