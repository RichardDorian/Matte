//! `dev.mattetv.wakelock.v1` (api/dev.mattetv.wakelock.v1.varlink, decision
//! 0071).

use serde::{Deserialize, Serialize};

pub const INTERFACE: &str = "dev.mattetv.wakelock.v1";
pub const ACQUIRE: &str = "dev.mattetv.wakelock.v1.Acquire";
pub const RELEASE: &str = "dev.mattetv.wakelock.v1.Release";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Neither the screen saver nor sleep.
    Screen,
    /// The screen saver, but no sleep.
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Acquire {
    pub kind: Kind,
}
