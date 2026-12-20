use anyhow::{Result, ensure};
use std::{io::IsTerminal, path::PathBuf};
use tznprobe_agents::assistant::{PROVIDERS, Request};

#[derive(clap::Args)]
pub struct Ask {
    /// Question for the selected model or external agent
    question: String,
    /// local, ollama, openai, anthropic, gemini, openrouter, bedrock or acp
    #[arg(long, default_value = "local")]
    provider: String,
    #[arg(long, default_value = "")]
    model: String,
    /// Local server port on 127.0.0.1
    #[arg(long)]
    port: Option<u16>,
    /// AWS region for Bedrock
    #[arg(long, default_value = "")]
    region: String,
    /// Absolute path to a trusted ACP program
    #[arg(long)]
    executable: Option<PathBuf>,
    #[arg(long, allow_hyphen_values = true)]
    arg: Vec<String>,
    /// Include a filtered excerpt of one recording
    #[arg(long)]
    recording: Option<String>,
    /// Inspect the request without submitting it
    #[arg(long, conflicts_with = "yes")]
    preview: bool,
    /// Confirm this single inference or agent invocation
    #[arg(long)]
    yes: bool,
}
impl Ask {
    pub fn run(&self, json: bool) -> Result<()> {
        ensure!(
            PROVIDERS.contains(&self.provider.as_str()),
            "choose from {}",
            PROVIDERS.join(", ")
        );
        let request = Request {
            provider: self.provider.clone(),
            model: self.model.clone(),
            region: self.region.clone(),
            port: self.port,
            agent: self.executable.clone(),
            args: self.arg.clone(),
            question: self.question.clone(),
            recording: self.recording.clone(),
        };
        let ready = request.prepare()?;
        if self.preview || !self.yes {
            let preview = serde_json::to_string_pretty(&ready)?;
            if self.preview {
                println!("{preview}");
                return Ok(());
            }
            ensure!(
                !json && std::io::stdin().is_terminal(),
                "use --preview to inspect and --yes to submit"
            );
            eprintln!(
                "{preview}\nThe selected service may retain this data. An ACP program runs as you. Type send to continue."
            );
            let mut input = String::new();
            std::io::stdin().read_line(&mut input)?;
            ensure!(input.trim() == "send", "cancelled");
        }
        let answer = ready.run()?;
        if json {
            println!(
                "{}",
                serde_json::json!({"provider":self.provider,"answer":answer})
            );
        } else {
            println!(
                "{}",
                answer
                    .chars()
                    .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                    .collect::<String>()
            );
        }
        Ok(())
    }
}
