//! What the shell tells an app.

use super::*;

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum AppEvent {
    /// First message, answering `Hello`.
    Welcome(Welcome),
    /// Do what `intent` says. Sent after `Welcome`, and again whenever an
    /// intent the app accepts comes while it runs (but `Launch`: an app
    /// already open comes back as it was).
    Open { intent: Intent },
    /// A remote action for the app. Home, Menu, volume and power are the
    /// system's and never reach it. `repeat`: the key is held.
    Action { action: Action, repeat: bool },
    /// The shell has the last frame: the surface is the app's again.
    FrameDone,
    /// The shell no longer reads this GPU buffer (`AppRequest::GpuFrame`):
    /// the app may draw into it again.
    Release { buffer: u32 },
    /// The scale changed (the screen's resolution did): frames are drawn
    /// at `width` x `height` from now on.
    Resize { width: u32, height: u32, scale: f32 },
    /// The app is on screen (`true`), or covered by the player or the
    /// system keyboard (`false`): nothing it draws is seen meanwhile.
    Visible { visible: bool },
    /// The viewer's preferences changed.
    Preferences(Preferences),
    /// Where playback started with `Play` is, while it plays.
    PlaybackProgress(PlaybackProgress),
    /// Playback started with `Play` ended.
    PlaybackEnded(PlaybackResult),
    /// The system keyboard closed: the text, or `None` if the viewer left.
    TextEntered { id: u32, text: Option<String> },
    /// The app is about to be stopped: save what must be kept now. It is
    /// killed a second later if it hasn't exited.
    Stop,
    /// The system API's events (system apps only).
    System(SystemEvent),
    /// Channel providers: where `channel` plays now. Answer with
    /// `ChannelResolved` and the same `id`, within 10 s. A run started for
    /// it has no screen: it gets this instead of `Open`, and is stopped
    /// once it has answered.
    ResolveChannel { id: u32, channel: String },
    /// Channel providers: publish the lineup and the guide again (the TV
    /// app is open and what the provider published is getting old), then
    /// answer with `LineupRefreshed` and the same `id`, within 60 s. A run
    /// started for it has no screen, as for `ResolveChannel`.
    RefreshLineup { id: u32 },
    /// The app's audio stream.
    Audio(AudioEvent),
    /// The music the app asked for (decision 0061).
    Music(MusicEvent),
}

/// Something to do, sent to the system, which chooses the app that does it
/// among those whose manifest accepts it (decision 0068, docs/apps/intents.md).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Intent {
    /// Show the start screen: the viewer picked the app's icon. Only the
    /// system sends it; an app that accepts it has an icon.
    Launch,
    /// Show what the URI names.
    Uri { uri: String },
}

impl Intent {
    pub fn uri(uri: impl Into<String>) -> Self {
        Intent::Uri { uri: uri.into() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Welcome {
    pub protocol: u32,
    /// Its id, from its manifest.
    pub app_id: String,
    /// The size to draw frames at: the 1920x1080 stage times `scale`.
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    /// How long the surface is, in bytes.
    pub surface_bytes: u64,
    /// The app's own folder on the data partition, created for it. Its
    /// local storage is in it (decision 0031).
    pub data_dir: String,
    /// The app's cache folder (`CacheStorage`, decision 0031), created for
    /// it: the system may empty it. Empty from a shell older than it: the
    /// app works it out from `data_dir` (`<data>/app-cache/<id>`).
    #[serde(default)]
    pub cache_dir: String,
    pub preferences: Preferences,
    /// What this shell offers beyond the protocol's first version
    /// ([`FEATURE_AUDIO_STREAM`]). Empty from an older shell.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    /// The GPU to draw with (its render node), with
    /// [`FEATURE_GPU_SURFACE`] in `features` (decision 0044). None: draw
    /// into the surface with the CPU.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render_node: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Preferences {
    /// Accessibility: no movement, cross-fades only.
    pub reduce_motion: bool,
    /// The language to show text in, as settings.toml has it ("" for
    /// English). An app resolves it with `matte_i18n::resolve`; a shell
    /// older than translations doesn't send it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub language: String,
}
