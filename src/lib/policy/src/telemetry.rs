//! telemetry.toml: usage reports (issue #94).

use super::*;

/// Where usage reports go, and how often.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TelemetryPolicy {
    /// The https URL reports are POSTed to; empty: nothing is ever sent
    /// (and nothing is kept for it).
    pub endpoint: String,
    /// Hours between two counts of this box (24: once a day).
    pub every_hours: u32,
    /// The most playback records kept between two reports; older ones go.
    pub max_playback_records: usize,
}

impl TelemetryPolicy {
    pub fn load() -> Result<Self> {
        Self::load_from(&policy_dir().join("telemetry.toml"))
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        load(path)
    }
}
