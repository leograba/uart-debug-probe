//! Emit JSON (a YAML subset) for labgrid and Jinja assignments for LAVA.
//! Target names are validated again before embedding in worker commands.
use crate::*;
use tznprobe_core::{
    analysis::Target,
    control::{Action as Op, Controller},
};
#[derive(Subcommand)]
pub enum Grid {
    Doctor {
        target: String,
    },
    Export {
        target: String,
        /// Loopback tunnel port
        #[arg(long, default_value_t = 2217)]
        serial_port: u16,
        /// Use an explicitly isolated worker service instead of CLI power commands
        #[arg(long)]
        worker_port: Option<u16>,
        /// Generate the exporter resource using an attached virtual serial path
        #[arg(long,conflicts_with_all=["remote","worker_port"])]
        exporter: Option<String>,
        /// Generate a RemotePlace client. Worker port requires a separately secured local forward.
        #[arg(long)]
        remote: bool,
    },
}
#[derive(Subcommand)]
pub enum Lava {
    Export {
        target: String,
        /// Add a bounded strap command with explicit undo
        #[arg(long)]
        recovery: bool,
    },
}
fn target(name: &str) -> Result<Target> {
    let t = Target::named(name)?;
    ensure!(
        t.name == name && core::valid_name(name) && !name.starts_with('-'),
        "invalid worker target"
    );
    Ok(t)
}
fn command(op: &str, t: &Target, via: Via) -> String {
    let link = match via {
        Via::Usb => "usb",
        Via::Wifi => "wifi",
        Via::Auto => "auto",
    };
    format!("tznprobe {op} {} --via {link} --yes", t.name)
}
impl Grid {
    pub fn run(&self, via: Via) -> Result<()> {
        let Self::Export {
            target: name,
            serial_port,
            worker_port,
            exporter,
            remote,
        } = self
        else {
            let Self::Doctor { target: name } = self else {
                unreachable!()
            };
            let c = Controller::open(name, via)?;
            let s = c.status()?;
            println!(
                "{}",
                json!({"target":name,"uart":c.target().uart,"baud":c.target().baud,"via":c.via(),"leased":s.leased,"supply":Op::On {}.unavailable(c.target(),s.fixture).is_none(),"reset":Op::Reset {}.unavailable(c.target(),s.fixture).is_none(),"recovery":Op::Release {}.unavailable(c.target(),s.fixture).is_none()})
            );
            return Ok(());
        };
        let t = target(name)?;
        ensure!(
            *serial_port != 0
                && *worker_port != Some(0)
                && (*remote || *worker_port != Some(*serial_port)),
            "invalid or conflicting ports"
        );
        if let Some(path) = exporter {
            ensure!(
                path.starts_with("/dev/")
                    && !path.contains("..")
                    && path
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"/-_.".contains(&b)),
                "use an attached virtual path under /dev"
            );
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &json!({(name):{"RawSerialPort":{"port":path,"speed":t.baud}}})
                )?
            );
            return Ok(());
        }
        let mut resources = vec![if *remote {
            json!({"RemotePlace":{"name":name}})
        } else {
            json!({"NetworkSerialPort":{"host":"127.0.0.1","port":serial_port,"speed":t.baud,"protocol":"rfc2217"}})
        }];
        let mut drivers = vec![json!({"SerialDriver":{}})];
        if let Some(port) = worker_port {
            let url = format!("http://127.0.0.1:{port}/v1/targets/{name}");
            if t.supply_connected == Some(true) {
                resources.push(json!({"NetworkPowerPort":{"model":"rest","host":format!("{url}/power"),"index":1}}));
                drivers.push(json!({"NetworkPowerDriver":{}}));
            }
            for (sig, connected) in [
                ("reset", t.reset_connected),
                ("recovery", t.recovery_connected == Some(true)),
            ] {
                if connected {
                    resources.push(json!({"HttpDigitalOutput":{"name":sig,"url":format!("{url}/signals/{sig}"),"body_asserted":"1","body_deasserted":"0"}}));
                    drivers.push(
                        json!({"HttpDigitalOutputDriver":{"name":sig,"bindings":{"http":sig}}}),
                    );
                }
            }
            if t.reset_connected {
                drivers.push(
                    json!({"DigitalOutputResetDriver":{"bindings":{"output":"reset"},"delay":0.1}}),
                );
            }
        } else if !remote && t.supply_connected == Some(true) {
            drivers.push(json!({"ExternalPowerDriver":{"cmd_on":command("power on",&t,via),"cmd_off":command("power off",&t,via),"cmd_cycle":command("power cycle",&t,via)}}));
        }
        println!(
            "{}",
            serde_json::to_string_pretty(
                &json!({"targets":{"main":{"resources":resources,"drivers":drivers}}})
            )?
        );
        Ok(())
    }
}
impl Lava {
    pub fn run(&self, via: Via) -> Result<()> {
        let Self::Export {
            target: name,
            recovery,
        } = self;
        let t = target(name)?;
        let supply = t.supply_connected == Some(true);
        ensure!(
            supply || t.reset_connected,
            "no power or reset wiring declared"
        );
        ensure!(
            !recovery || t.recovery_connected == Some(true),
            "no recovery wiring declared"
        );
        println!("{{# Merge into the device dictionary with an existing connection_command. #}}");
        for (field, op) in [
            ("power_on", "power on"),
            ("power_off", "power off"),
            ("hard_reset", if supply { "power cycle" } else { "reset" }),
        ] {
            if supply || field == "hard_reset" {
                println!("{{% set {field}_command = '{}' %}}", command(op, &t, via));
            }
        }
        if *recovery {
            println!(
                "{{% set user_commands = dict(user_commands | default({{}}), recovery={{'do': '{}', 'undo': '{}'}}) %}}",
                command("recovery assert", &t, via),
                command("recovery release", &t, via)
            );
        }
        Ok(())
    }
}
