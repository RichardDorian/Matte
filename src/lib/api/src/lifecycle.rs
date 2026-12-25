//! `dev.mattetv.lifecycle.v1` (api/dev.mattetv.lifecycle.v1.varlink).

use serde::{Deserialize, Serialize};

pub const INTERFACE: &str = "dev.mattetv.lifecycle.v1";
pub const READY: &str = "dev.mattetv.lifecycle.v1.Ready";
pub const EVENTS: &str = "dev.mattetv.lifecycle.v1.Events";
pub const REQUEST_QUIT: &str = "dev.mattetv.lifecycle.v1.RequestQuit";
pub const SEND_INTENT: &str = "dev.mattetv.lifecycle.v1.SendIntent";

pub const ERROR_ALREADY_LISTENING: &str = "dev.mattetv.lifecycle.v1.AlreadyListening";
pub const ERROR_INVALID_INTENT: &str = "dev.mattetv.lifecycle.v1.InvalidIntent";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentKind {
    Launch,
    Uri,
}

/// An intent as the wire has it: which fields it needs depends on its
/// kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    pub kind: IntentKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Suspend,
    Resume,
    Stop,
    Open,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub kind: EventKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventReply {
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendIntent {
    pub intent: Intent,
}
