use anyhow::Result;
use clap::Subcommand;
use serde_json::json;
use std::{path::PathBuf, time::Duration};
use tznprobe_core::{
    analysis::{self, Target},
    history::History,
};

#[derive(Subcommand)]
pub enum Command {
    Status {
        name: String,
    },
    Capabilities {
        name: String,
    },
    /// Print a sample description as TOML
    Example,
    /// Check the schema without installing
    Validate {
        file: PathBuf,
    },
    /// Add a new description to the local profile
    Import {
        file: PathBuf,
    },
    List,
    Show {
        name: String,
    },
    /// Forget a description without deleting recordings
    Remove {
        name: String,
    },
    /// Segment boots and identify configured markers
    Analyze {
        name: String,
        id: String,
        #[arg(long, default_value_t = 0)]
        after: i64,
        #[arg(long, default_value_t = 0)]
        skip: usize,
    },
    /// Wait for a target marker after a recording cursor
    Watch {
        name: String,
        id: String,
        #[arg(long)]
        after: Option<i64>,
        #[arg(long,default_value_t=30,value_parser=clap::value_parser!(u64).range(1..=300))]
        timeout: u64,
    },
    /// Compare two recordings using the same target description
    Compare {
        name: String,
        before: String,
        after: String,
    },
    /// Find events close in time on the two UARTs
    Correlate {
        name: String,
        id: String,
        other_name: String,
        other_id: String,
        #[arg(long, default_value_t = 250)]
        window_ms: u64,
    },
}
pub fn run(command: &Command, json: bool) -> Result<()> {
    use Command::*;
    let value = match command {
        Status { .. } | Capabilities { .. } => unreachable!(),
        Example if !json => {
            print!("{}", analysis::EXAMPLE);
            return Ok(());
        }
        Example => json!({"toml":analysis::EXAMPLE}),
        Validate { file } | Import { file } => {
            let target = Target::load(file)?;
            if matches!(command, Import { .. }) {
                target.save()?;
            }
            json!(target)
        }
        Show { name } => json!(Target::named(name)?),
        List => json!(Target::list()?),
        Remove { name } => {
            Target::remove(name)?;
            json!({"removed":name})
        }
        Analyze {
            name,
            id,
            after,
            skip,
        } => json!(analysis::page(
            &History::open()?,
            &Target::named(name)?,
            id,
            *after,
            Duration::ZERO,
            *skip,
            256
        )?),
        Watch {
            name,
            id,
            after,
            timeout,
        } => {
            let h = History::open()?;
            let cursor = match after {
                Some(n) => *n,
                None => h.latest_sequence(id)?,
            };
            let report = analysis::analyze(
                &h,
                &Target::named(name)?,
                id,
                cursor,
                Duration::from_secs(*timeout),
            )?;
            json!({"matched":!report.events.is_empty(),"report":report})
        }
        Compare {
            name,
            before,
            after,
        } => {
            let h = History::open()?;
            let t = Target::named(name)?;
            let a = analysis::analyze(&h, &t, before, 0, Duration::ZERO)?;
            let b = analysis::analyze(&h, &t, after, 0, Duration::ZERO)?;
            json!({"comparison":analysis::compare(&a,&b),"before":a,"after":b})
        }
        Correlate {
            name,
            id,
            other_name,
            other_id,
            window_ms,
        } => {
            let h = History::open()?;
            let a = analysis::analyze(&h, &Target::named(name)?, id, 0, Duration::ZERO)?;
            let b =
                analysis::analyze(&h, &Target::named(other_name)?, other_id, 0, Duration::ZERO)?;
            json!({"correlation":analysis::correlate(&a,&b,*window_ms)?,"a":a,"b":b})
        }
    };
    println!(
        "{}",
        if json {
            value.to_string()
        } else {
            serde_json::to_string_pretty(&value)?
        }
    );
    Ok(())
}
