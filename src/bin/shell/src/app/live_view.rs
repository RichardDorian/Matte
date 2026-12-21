//! Live TV (decision 0034): what channel providers publish, the provider
//! runs without a screen (to say where a channel plays, or to publish
//! again), watching a channel with the system player (zapping, the banner,
//! the channel list). The Live tab shows it all (`live_tab`).
//!
//! The shell keeps what providers publish in `matte_live::Store`, and is
//! the only one to write there.
//!
//! The store and the providers, the window's part and the demo for
//! headless renders are modules of their own.

use super::*;
use crate::apps::process::Running;
use crate::LiveRow;
use std::collections::{HashMap, VecDeque};
use matte_ipc::app::{
    AppRequest, ChannelRef, ChannelSource, LiveChannel, LiveStream, PlayAbout, Programme,
};
use matte_live::time;

mod demo;
mod providers;
mod sync;

/// A provider has this long to say where a channel plays.
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(10);
/// And this long to publish again.
const REFRESH_TIMEOUT: Duration = Duration::from_secs(60);
/// Channel logos, at their largest (the banner's), fitted in their box.
const LOGO: (f32, f32) = (160.0, 90.0);

/// A question to a provider, waiting for its answer.
struct Call {
    id: u32,
    provider: String,
    kind: CallKind,
    deadline: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum CallKind {
    /// For tune number `tune` of the session, or of the preview.
    Resolve {
        tune: u64,
        preview: bool,
    },
    Refresh,
}

/// Live TV on screen.
pub(super) struct Session {
    /// The app that asked (its run): told where it stopped.
    owner: u64,
    /// The channels zapped through, in order, and the one on.
    zap: Vec<ChannelRef>,
    at: usize,
    /// The channel on, as its provider published it.
    channel: LiveChannel,
    /// Bumped by every tune: an answer for an older one is dropped.
    tune: u64,
    /// Its provider is being asked where it plays.
    resolving: bool,
    /// It can't play: why (the banner says it).
    error: Option<String>,
    /// The programme on and the next, as last looked up.
    on: Option<Programme>,
    next: Option<Programme>,
}

pub(super) struct LiveView {
    pub(super) store: matte_live::Store,
    /// Bumped whenever what is kept changes: the Live tab and apps read it
    /// again.
    pub(super) revision: u64,
    /// Each provider's number of channels, as read at `revision`: the
    /// apps' list is compared at every sync, which mustn't read every
    /// lineup from the disk each time.
    channel_counts: std::cell::RefCell<(u64, HashMap<String, usize>)>,
    /// Provider runs started without a screen, for `calls`.
    pub(super) background: Vec<Running>,
    calls: Vec<Call>,
    next_call: u32,
    /// Providers to ask to publish again, one after the other.
    refresh_queue: VecDeque<String>,
    pub(super) session: Option<Session>,
    /// The Live tab's preview, or an app's (`preview.rs`).
    pub(super) preview: PreviewView,
    pub(super) tab: LiveTab,
    /// Logos, decoded, by path (`None`: it didn't load, or is loading).
    logos: HashMap<String, Option<slint::Image>>,
}

impl Default for LiveView {
    fn default() -> Self {
        Self {
            store: matte_live::Store::open_default(),
            revision: 1,
            channel_counts: Default::default(),
            background: Vec::new(),
            calls: Vec::new(),
            next_call: 0,
            refresh_queue: VecDeque::new(),
            session: None,
            preview: PreviewView::default(),
            tab: LiveTab::default(),
            logos: HashMap::new(),
        }
    }
}

/// "−2:31": how far behind live.
fn behind_text(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("−{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("−{}:{:02}", s / 60, s % 60)
    }
}

/// How far into a programme `now` is, 0 to 1.
fn elapsed(p: &Programme, now: i64) -> f32 {
    ((now - p.start) as f32 / (p.end - p.start).max(1) as f32).clamp(0.0, 1.0)
}

/// The About panel for a programme.
fn about(p: &Programme, channel: &LiveChannel) -> PlayAbout {
    let mut genres = p.categories.clone();
    genres.truncate(3);
    PlayAbout {
        title: if p.subtitle.is_empty() {
            String::new()
        } else {
            format!("{} · {}", p.title, p.subtitle)
        },
        runtime_min: Some(((p.end - p.start) / 60) as u32),
        rating: (!p.rating.is_empty()).then(|| p.rating.clone()),
        genres,
        overview: p.description.clone(),
        credits: vec![
            (tr!("Channel"), channel.name.clone()),
            (
                tr!("On"),
                format!(
                    "{} · {}",
                    time::day(p.start, time::now()),
                    time::span(p.start, p.end)
                ),
            ),
        ],
        ..Default::default()
    }
}

impl Shell {
    /// `SystemRequest::Watch`, from the app of run `owner`.
    pub(super) fn watch(&mut self, owner: u64, channel: ChannelRef, mut zap: Vec<ChannelRef>) {
        // Full screen now: the preview gives up the player.
        self.preview_yield();
        zap.dedup();
        let at = match zap.iter().position(|c| *c == channel) {
            Some(i) => i,
            None => {
                zap.insert(0, channel);
                0
            }
        };
        // Something else plays: it stops, and its app hears where.
        if self.player.state.is_some() {
            self.stop_playback();
        }
        self.live.session = Some(Session {
            owner,
            zap,
            at,
            channel: LiveChannel::default(),
            tune: 0,
            resolving: false,
            error: None,
            on: None,
            next: None,
        });
        self.tune(at);
    }

    /// Live TV plays: its channel list's size and the channel on.
    pub(super) fn live_counts(&self) -> Option<(usize, usize)> {
        self.live
            .session
            .as_ref()
            .filter(|_| self.nav.screen == Screen::Player)
            .map(|s| (s.zap.len(), s.at))
    }

    /// The next channel (1) or the one before (-1), round the list.
    pub(super) fn zap(&mut self, d: i32) {
        let Some(s) = &self.live.session else { return };
        let n = s.zap.len() as i64;
        if n <= 1 {
            self.show_controls();
            return;
        }
        let at = (s.at as i64 + d as i64).rem_euclid(n) as usize;
        self.tune(at);
    }

    /// Tune to channel `at` of the session's list.
    pub(super) fn tune(&mut self, at: usize) {
        let Some(s) = self.live.session.as_mut() else {
            return;
        };
        let Some(c) = s.zap.get(at).cloned() else {
            return;
        };
        s.at = at;
        s.tune += 1;
        s.error = None;
        s.resolving = false;
        s.on = None;
        s.next = None;
        let (owner, tune) = (s.owner, s.tune);
        let channel = self.live.store.channel(&c);
        s.channel = channel.clone().unwrap_or_else(|| LiveChannel {
            id: c.channel.clone(),
            name: c.channel.clone(),
            ..Default::default()
        });
        log::info!("live: tuning to {} of {}", s.channel.name, c.provider);
        self.live_programmes();
        if let Err(e) = self.live.store.watched(&c, time::now()) {
            log::warn!("live: {e}");
        }
        self.live_changed();
        // Whatever played stops; the screen stays.
        if self.player.state.is_some() {
            self.services.player(PlayerCommand::Stop);
        }
        self.host.video(None);
        self.player.video = false;
        self.player.owner = Some((owner, matte_live::uri(&c)));
        self.live_screen();
        let Some(ch) = channel else {
            return self.live_failed(tune, tr!("This channel isn't available any more"));
        };
        match ch.source {
            ChannelSource::Stream(stream) => self.resolved(tune, Ok(stream)),
            ChannelSource::Resolve => {
                if let Some(s) = self.live.session.as_mut() {
                    s.resolving = true;
                }
                let channel = c.channel.clone();
                if !self.call_provider(
                    &c.provider,
                    CallKind::Resolve {
                        tune,
                        preview: false,
                    },
                    |id| AppEvent::ResolveChannel { id, channel },
                ) {
                    self.live_failed(tune, tr!("The channel's app can't be started"));
                }
            }
        }
    }

    /// The player screen for the channel being tuned to: up, its banner
    /// shown, nothing playing yet.
    fn live_screen(&mut self) {
        self.player.now = Some(self.live_now_playing());
        self.player.poster = None;
        self.player.stats = None;
        self.player.display_note = String::new();
        self.player.signal_note = String::new();
        self.player.info = None;
        self.player.tracks = (None, None);
        self.player.state = Some(PlaybackState::Opening);
        self.player.position_ms = 0;
        self.player.error = None;
        self.player.seeking.reset();
        if self.nav.screen != Screen::Player {
            self.revert_mode_at = None;
            self.nav.open_player();
        } else {
            self.nav.close_player_panel();
            self.nav.player_button = None;
        }
        self.show_controls();
    }

    /// Where tune `tune` plays, or why it can't.
    fn resolved(&mut self, tune: u64, r: Result<LiveStream, String>) {
        let Some(s) = self.live.session.as_mut().filter(|s| s.tune == tune) else {
            return; // zapped on meanwhile
        };
        s.resolving = false;
        match r {
            Ok(stream) => {
                let now = self.live_now_playing();
                if !self.start_playback_input(PlayerInput::live(stream.url, stream.headers), 0, now)
                {
                    self.live_failed(tune, tr!("The player service isn't running"));
                }
            }
            Err(e) => self.live_failed(tune, e),
        }
    }

    /// The channel can't play: the banner says why, and the viewer can
    /// zap on.
    fn live_failed(&mut self, tune: u64, why: String) {
        let Some(s) = self.live.session.as_mut().filter(|s| s.tune == tune) else {
            return;
        };
        log::warn!("live: {}: {why}", s.channel.name);
        s.error = Some(matte_settings::reason_or(
            &why,
            tr!("Couldn't play this channel."),
        ));
        s.resolving = false;
        self.player.state = Some(PlaybackState::Paused);
        self.show_controls();
    }

    /// The player failed while live TV plays: the session stays (whether
    /// to zap on is the viewer's to decide). True if it was live.
    /// `plain`: the player's words for the viewer, shown as they are
    /// (decision 0062).
    pub(super) fn live_player_failed(&mut self, why: String, plain: Option<String>) -> bool {
        let Some(tune) = self.live.session.as_ref().map(|s| s.tune) else {
            return false;
        };
        self.services.player(PlayerCommand::Stop);
        self.host.video(None);
        self.player.video = false;
        self.live_failed(tune, why);
        if let (Some(plain), Some(s)) = (plain, self.live.session.as_mut()) {
            s.error = Some(plain);
        }
        true
    }

    /// Live TV stopped (Back, Home, another title). Started from the Live
    /// tab, the guide is on the channel watched last.
    pub(super) fn live_stopped(&mut self) {
        if let Some(s) = self.live.session.take() {
            log::info!("live: stopped");
            if let (0, Some(c)) = (s.owner, s.zap.get(s.at)) {
                self.live_tab_watched(c);
            }
        }
    }

    pub(super) fn live_error(&self) -> Option<&str> {
        self.live.session.as_ref()?.error.as_deref()
    }

    /// Live TV kept for pausing: where the playhead is in what is kept,
    /// and its length (ms); at its end, it plays live.
    pub(super) fn live_span(&self) -> Option<(u64, u64)> {
        self.live.session.as_ref()?;
        let t = self.player.timeshift?;
        Some((t.window_ms.saturating_sub(t.behind_ms), t.window_ms))
    }

    /// Back to live (Go to live, or the end of what is kept), playing.
    pub(super) fn go_live(&mut self) {
        if let Some(t) = self.player.timeshift.as_mut() {
            t.behind_ms = 0;
        }
        self.player.seeking.scrub = None;
        self.services
            .player(PlayerCommand::SeekLive { behind_ms: 0 });
        if self.player.state != Some(PlaybackState::Playing) {
            self.services.player(PlayerCommand::Play);
        }
        // Its button goes: back to the bar.
        self.nav.player_button = None;
        self.nav.close_player_panel();
        self.live_programmes_at_playhead();
        self.show_controls();
    }

    /// The wall time at the playhead: now, minus how far behind live.
    fn live_playhead_time(&self) -> i64 {
        let behind = self.player.timeshift.map_or(0, |t| t.behind_ms);
        time::now() - (behind / 1000) as i64
    }

    /// The playhead moved (behind live, or back): the programme there.
    pub(super) fn live_programmes_at_playhead(&mut self) {
        if self.live_programmes() {
            self.sync();
        }
    }

    /// The programme on and the next, at the playhead (behind live, what
    /// was on then), for the channel on; the player's title and About
    /// follow. Whether they changed.
    fn live_programmes(&mut self) -> bool {
        let t = self.live_playhead_time();
        let Some(s) = self.live.session.as_mut() else {
            return false;
        };
        let Some(c) = s.zap.get(s.at) else {
            return false;
        };
        let known = s.on.is_some() || s.next.is_some();
        let due = s.on.as_ref().is_some_and(|p| t >= p.end || t < p.start)
            || s.next.as_ref().is_some_and(|p| t >= p.start);
        if known && !due {
            return false;
        }
        let guide = self.live.store.guide(c);
        let (on, next) = matte_live::now_next(&guide, t);
        let (on, next) = (on.cloned(), next.cloned());
        if (&on, &next) == (&s.on, &s.next) {
            return false;
        }
        s.on = on;
        s.next = next;
        let now = self.live_now_playing();
        if let Some(p) = self.player.now.as_mut() {
            *p = now;
        }
        true
    }

    /// What the player's controls say: the programme, on its channel.
    fn live_now_playing(&self) -> NowPlaying {
        let Some(s) = &self.live.session else {
            return NowPlaying::default();
        };
        let (title, subtitle) = match &s.on {
            Some(p) if !p.subtitle.is_empty() => (p.title.clone(), p.subtitle.clone()),
            Some(p) => (p.title.clone(), p.episode.clone()),
            None => (s.channel.name.clone(), String::new()),
        };
        NowPlaying {
            title,
            subtitle,
            about: s.on.as_ref().map(|p| about(p, &s.channel)),
            ..Default::default()
        }
    }
}
