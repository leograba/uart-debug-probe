//! Logical fixture capabilities. An imported description is never an authorization.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    ColdBoot,
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub method: Method,
    #[serde(default)]
    pub discharge_ms: u16,
    pub setup_ms: u16,
    pub sample_ms: u16,
}

impl Recipe {
    pub fn validate(self, supply: bool, strap: bool, reset: bool) -> Result<()> {
        ensure!(strap, "recovery signal required");
        ensure!(
            (1..=5000).contains(&self.setup_ms) && (1..=30000).contains(&self.sample_ms),
            "invalid strap timing"
        );
        match self.method {
            Method::ColdBoot => ensure!(
                supply && (100..=10000).contains(&self.discharge_ms),
                "cold boot requires supply control and 100..10000 ms discharge"
            ),
            Method::Reset => ensure!(
                reset && self.discharge_ms == 0,
                "reset recovery requires reset and no supply delay"
            ),
        }
        Ok(())
    }
}
