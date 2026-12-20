//! Agents may select installed targets by name. Only local operators import files.
use super::{Broker, Server, core};
use anyhow::{Result, ensure};
use core::{
    analysis::{self, Target},
    history::History,
};
use rmcp::schemars;
use serde_json::{Value, json};
use std::time::Duration;

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Analyze {
    pub target: String,
    pub recording: String,
    /// Begin after this receive sequence
    pub after: Option<i64>,
    /// Pass next_skip alongside cursor when continuing a dense page
    pub skip: Option<usize>,
    pub window_ms: Option<u64>,
    /// Watch for up to 15 seconds for a new event
    pub wait_seconds: Option<u64>,
    /// Optional baseline recording to compare, or simultaneous recording to correlate
    pub reference: Option<String>,
    /// Set only for correlation with the second UART
    pub reference_target: Option<String>,
}

impl Server {
    pub(super) async fn analyze(&self, p: Analyze) -> Result<Value> {
        ensure!(
            core::valid_name(&p.target)
                && core::valid_name(&p.recording)
                && p.reference.as_deref().is_none_or(core::valid_name)
                && p.reference_target.as_deref().is_none_or(core::valid_name),
            "invalid identifier"
        );
        let wait = p.wait_seconds.unwrap_or(0);
        ensure!(
            wait <= 15 && p.after.unwrap_or_default() >= 0,
            "invalid time or cursor"
        );
        ensure!(
            p.reference_target.is_none() || p.reference.is_some(),
            "missing reference"
        );
        let t = Target::named(&p.target)?;
        let baseline = if let Some(id) = &p.reference {
            ensure!(id != &p.recording, "choose a different reference");
            Some(Target::named(
                p.reference_target.as_ref().unwrap_or(&p.target),
            )?)
        } else {
            None
        };
        {
            let h = History::open()?;
            let check = |t: &Target, id: &str| -> Result<()> {
                let r = h.recording(id)?;
                ensure!(r.probe == t.probe && r.uart == t.uart, "recording mismatch");
                Ok(())
            };
            check(&t, &p.recording)?;
            if let (Some(b), Some(id)) = (&baseline, &p.reference) {
                check(b, id)?;
            }
        }
        let config = serde_json::to_vec(&(&t, &baseline))?;
        let digest = openssl::sha::sha256(&config);
        let scope = format!(
            "{} {} · {} {} · {:032x}",
            p.target,
            p.recording,
            p.reference_target.as_deref().unwrap_or_default(),
            p.reference.as_deref().unwrap_or_default(),
            u128::from_be_bytes(digest[..16].try_into()?)
        );
        Broker::open()?
            .authorize(
                &self.client,
                &scope,
                "analyze",
                "Share matches for the named local target descriptions and receive timings",
            )
            .await?;
        tokio::task::spawn_blocking(move || -> Result<Value> {
            let h = History::open()?;
            let mut report = analysis::page(
                &h,
                &t,
                &p.recording,
                p.after.unwrap_or(0),
                Duration::from_secs(wait),
                p.skip.unwrap_or(0),
                32,
            )?;
            let mut result = json!({});
            if let (Some(id), Some(b)) = (&p.reference, baseline) {
                let mut before = analysis::page(&h, &b, id, 0, Duration::ZERO, 0, 32)?;
                if p.reference_target.is_some() {
                    let pairs = analysis::correlate(&report, &before, p.window_ms.unwrap_or(250))?;
                    result["correlation"] = json!(pairs);
                } else {
                    let mut comparison = analysis::compare(&before, &report);
                    for marker in comparison
                        .new_faults
                        .iter_mut()
                        .chain(&mut comparison.missing_stages)
                    {
                        *marker = super::redact(marker);
                    }
                    result["comparison"] = json!(comparison);
                }
                filter(&mut before);
                result["reference"] = json!(before);
            }
            filter(&mut report);
            result["analysis"] = json!(report);
            Ok(result)
        })
        .await?
    }
}

fn filter(report: &mut analysis::Report) {
    for event in &mut report.events {
        event.marker = super::redact(&event.marker);
    }
    for stage in report.boots.iter_mut().flat_map(|b| &mut b.stages) {
        *stage = super::redact(stage);
    }
}
