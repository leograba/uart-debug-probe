use anyhow::Result;
use clap::Subcommand;
use serde_json::json;
use tznprobe_agents::{policy::Broker, setup};

#[derive(Subcommand)]
pub enum Command {
    /// Preview integration. Add --apply to install.
    Setup {
        client: String,
        #[arg(long)]
        apply: bool,
        /// Remove the registration instead
        #[arg(long)]
        remove: bool,
    },
    /// Start a local MCP server over stdio
    Mcp,
    /// Print the portable SKILL.md
    Skill,
    /// List pending decisions or recent audit entries
    Permissions {
        #[arg(long)]
        audit: bool,
    },
    /// Decide a pending request (once, allow for up to one hour, or deny)
    Decide { id: String, choice: String },
    /// Return an agent connection to Ask
    Revoke { client: String },
}

pub fn run(command: &Command, json: bool) -> Result<()> {
    use Command::*;
    let report = match command {
        Mcp => return tznprobe_agents::serve(),
        Skill if !json => {
            print!("{}", tznprobe_agents::SKILL);
            return Ok(());
        }
        Skill => json!({"skill":tznprobe_agents::SKILL}),
        Setup {
            client,
            apply,
            remove,
        } => setup::configure(client, *apply, *remove)?,
        Permissions { audit } => {
            let broker = Broker::open()?;
            json!({"requests":broker.list(*audit)?,"grants":broker.grants()?})
        }
        Decide { id, choice } => {
            use std::io::IsTerminal;
            anyhow::ensure!(
                std::io::stdin().is_terminal() && !json,
                "decisions require an interactive terminal"
            );
            let mut broker = Broker::open()?;
            let pending = broker
                .list(false)?
                .into_iter()
                .find(|r| r.id == *id)
                .ok_or_else(|| anyhow::anyhow!("no pending request"))?;
            let name = if pending.agent.is_empty() {
                "gave no name".to_string()
            } else {
                format!("calls itself {:?}", pending.agent)
            };
            eprintln!(
                "{} ({name}) · {} · {}\n{}\nType {choice} to confirm",
                pending.client, pending.scope, pending.action, pending.preview
            );
            let mut input = String::new();
            std::io::stdin().read_line(&mut input)?;
            anyhow::ensure!(input.trim() == choice, "cancelled");
            broker.decide(id, choice)?;
            json!({"decision":choice})
        }
        Revoke { client } => {
            Broker::open()?.revoke(client)?;
            json!({"revoked":client})
        }
    };
    println!(
        "{}",
        if json {
            report.to_string()
        } else {
            serde_json::to_string_pretty(&report)?
        }
    );
    Ok(())
}
