use anyhow::{Result, ensure};
use clap::Subcommand;
use serde_json::json;
use std::io::{self, IsTerminal, Write};
use tznprobe_core::history::History;

#[derive(Subcommand)]
pub enum Command {
    /// Show up to 500 recent recordings
    List,
    /// Read a bounded page of RX blocks. Use the last sequence as the next cursor.
    Logs {
        id: String,
        #[arg(long, default_value_t = 0)]
        after: i64,
        /// Read the newest page
        #[arg(long, conflicts_with = "after")]
        last: bool,
        #[arg(long, default_value_t = 64)]
        limit: usize,
        /// Find literal UTF-8 text within this page
        #[arg(long)]
        search: Option<String>,
        /// Emit one JSON object per result and a final cursor
        #[arg(long)]
        jsonl: bool,
    },
    /// Copy retained bytes to redirected stdout. Never opens a probe.
    Replay {
        id: String,
    },
    Pause {
        id: String,
    },
    Resume {
        id: String,
    },
    /// Exempt from automatic expiry and storage limits
    Pin {
        id: String,
    },
    Unpin {
        id: String,
    },
    /// Permanently remove a recording and stop saving its data
    Delete {
        id: String,
    },
}

pub fn run(command: &Command, json: bool) -> Result<()> {
    use Command::*;
    let mut h = History::open()?;
    let mut out = io::stdout().lock();
    match command {
        List => {
            let sessions = h.list()?;
            if json {
                writeln!(out, "{}", json!({"schema":1,"sessions":sessions}))?;
            } else {
                for r in sessions {
                    writeln!(
                        out,
                        "{} {} UART{} {} {}{}{}{}",
                        r.id,
                        r.probe,
                        r.uart,
                        r.transport,
                        r.started,
                        if r.pinned { " pinned" } else { "" },
                        if r.paused { " paused" } else { "" },
                        if r.truncated { " incomplete" } else { "" }
                    )?;
                }
            }
            return Ok(());
        }
        Logs {
            id,
            after,
            last,
            limit,
            search,
            jsonl,
        } => {
            ensure!(h.exists(id)?, "unknown recording");
            ensure!(!(*jsonl && json), "choose --json or --jsonl");
            let start = if *last {
                h.tail_cursor(id, *limit)?
            } else {
                *after
            };
            let rows = h.read(id, start, *limit)?;
            let cursor = rows.last().map_or(start, |c| c.sequence);
            let mut blocks = Vec::new();
            let mut suffix = Vec::new();
            let mut generation = 0;
            for row in rows {
                if generation != row.generation {
                    suffix.clear();
                    generation = row.generation;
                }
                if let Some(pattern) = search
                    && !matches_page(&mut suffix, &row.data, row.dropped, pattern)?
                {
                    continue;
                }
                if *jsonl {
                    writeln!(out, "{}", json!(row))?;
                } else if json {
                    blocks.push(row);
                } else {
                    writeln!(
                        out,
                        "{} {} lost={} {:?}",
                        row.sequence,
                        row.received_us,
                        row.dropped,
                        String::from_utf8_lossy(&row.data)
                    )?;
                }
            }
            if *jsonl {
                writeln!(out, "{}", json!({"cursor":cursor}))?;
            } else if json {
                writeln!(
                    out,
                    "{}",
                    json!({"schema":1,"cursor":cursor,"blocks":blocks})
                )?;
            } else {
                writeln!(out, "cursor {cursor}")?;
            }
            return Ok(());
        }
        Replay { id } => {
            ensure!(
                !json && !out.is_terminal(),
                "redirect binary replay to a file"
            );
            ensure!(h.exists(id)?, "unknown recording");
            let mut cursor = 0;
            let (stop, mut count, truncated) = h.extent(id)?;
            if truncated {
                eprintln!("Recording incomplete due to retention or pause");
            }
            while cursor < stop {
                let page = h.read(id, cursor, 64)?;
                ensure!(!page.is_empty(), "recording changed during replay");
                for row in page {
                    ensure!(row.sequence <= stop, "recording changed during replay");
                    if row.dropped > 0 {
                        eprintln!("Missing {} bytes before {}", row.dropped, row.sequence);
                    }
                    out.write_all(&row.data)?;
                    cursor = row.sequence;
                    count -= 1;
                    if cursor == stop {
                        break;
                    }
                }
                ensure!(
                    cursor <= stop && h.exists(id)?,
                    "recording changed during replay"
                );
            }
            ensure!(count == 0, "recording changed during replay");
            return Ok(());
        }
        Pause { id } | Resume { id } => h.pause(id, matches!(command, Pause { .. }))?,
        Pin { id } | Unpin { id } => h.pin(id, matches!(command, Pin { .. }))?,
        Delete { id } => h.delete(id)?,
    }
    if json {
        writeln!(out, "{}", json!({"schema":1,"ok":true}))?;
    }
    Ok(())
}

fn matches_page(suffix: &mut Vec<u8>, data: &[u8], lost: i64, pattern: &str) -> Result<bool> {
    ensure!(
        (1..=1024).contains(&pattern.len()),
        "search requires 1..1024 bytes"
    );
    if lost > 0 {
        suffix.clear();
    }
    suffix.extend_from_slice(data);
    let found = suffix
        .windows(pattern.len())
        .any(|w| w == pattern.as_bytes());
    suffix.drain(..suffix.len().saturating_sub(pattern.len() - 1));
    Ok(found)
}

#[test]
fn search_spans_blocks_but_never_loss() {
    for lost in [0, 1] {
        let mut tail = vec![];
        assert!(!matches_page(&mut tail, b"bo", 0, "boot").unwrap());
        assert_eq!(
            matches_page(&mut tail, b"ot", lost, "boot").unwrap(),
            lost == 0
        );
    }
}
