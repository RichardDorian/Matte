//! Shell state: owns navigation, settings and service state, applies effects
//! and pushes everything into the Slint window.
//!
//! Split by area: `apps_view` (the apps: started, shown, asking; what they
//! publish for Home), `system` (news about devices and networks, Quick
//! settings' audio list, the menus' mode, the system API), `player`
//! (playback and its information panel), `keyboard_view` (the system
//! keyboard), `volume` (the volume of outputs that get PCM only),
//! `featured_view` (Home's featured titles). The shell itself: `actions`
//! (what a remote action does), `updates` (other processes' news), `tick`
//! (deadlines), `idle` (the screen saver and sleep after it), `window` (pushing the state to the window), `power` (sleep
//! and waking), `notifications` (toasts) and `clock`.

use crate::data;
use crate::keyboard::{self, Key, Page};
use crate::nav::*;
use crate::services::{Services, Update};
use crate::{
    AppEntry, AppWindow, BarSegment, ChoiceRow, DialogOption, HomeRow, InfoRow, KeyCap,
    NotificationRow, PanelRow, QuickTileData,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::time::{Duration, Instant};
use matte_display::Mode;
use matte_ipc::app::{AppEvent, Intent};
use matte_ipc::*;
use matte_settings::{KeyboardLayout, PowerButton, Store};

mod actions;
mod app_stream;
mod apps_view;
mod audio_stream;
mod bridge;
mod clock;
mod featured_view;
mod home_apps;
mod installs;
mod host;
mod idle;
mod keyboard_view;
mod live_guide;
mod live_tab;
mod live_view;
mod music;
mod notifications;
mod player;
mod power;
mod preview;
mod setup;
mod sleep_timer;
mod stats;
mod system;
mod tick;
mod tracks;
mod trickplay;
mod updates;
mod volume;
mod window;

use app_stream::*;
use apps_view::*;
use audio_stream::*;
use clock::*;
use featured_view::*;
use home_apps::*;
pub use host::*;
use idle::*;
use keyboard_view::*;
use live_tab::*;
use live_view::*;
use music::*;
use player::*;
use preview::*;
use sleep_timer::*;
use stats::*;
use system::*;
use volume::*;
use window::*;

/// A toast, kept in the history.
#[derive(Debug, Clone)]
struct Notification {
    text: String,
    /// 0 success, 1 info, 2 warning.
    tone: i32,
    /// Unix time it was shown.
    at: i64,
    read: bool,
    /// The icon of the app that sent it.
    icon: Option<slint::Image>,
}

pub struct Shell {
    ui: slint::Weak<AppWindow>,
    pub nav: Nav,
    store: Store,
    services: Services,
    host: Rc<dyn Host>,
    /// The display as last read from the host: KmsHost builds it afresh,
    /// EDID included, on every call. Dropped when the shell changes the
    /// mode, and every tick.
    display_cache: std::cell::RefCell<Option<Option<Rc<DisplayState>>>>,

    net: Option<NetStatus>,
    audio: Option<AudioStatus>,
    volume: VolumeView,
    /// The system stats overlay, while Settings turns it on.
    stats: StatsView,
    /// The sleep timer, while one runs (decision 0049).
    sleep_timer: Option<SleepTimer>,
    featured: FeaturedView,
    m_featured: Rc<VecModel<crate::FeaturedItem>>,
    /// The featured titles apps published, as last loaded.
    apps_featured: Vec<(String, matte_ipc::app::ContentItem)>,
    cec: Option<CecStatus>,
    /// The debug bridge (decision 0065).
    bridge: bridge::BridgeView,
    /// devd's drives, once it has said (for the toasts when they change).
    volumes: Option<Vec<Volume>>,
    /// The batteries devd reads, once it has said, and what the viewer was
    /// told about them and Bluetooth's (decision 0036).
    batteries: Option<Vec<Battery>>,
    battery_watch: matte_settings::batteries::Watch,
    apps: AppsView,
    /// Live TV (decision 0034).
    live: LiveView,
    /// The key of the action being handled is held (repeating).
    repeat: bool,
    /// Home's row of apps, by id (decision 0023).
    home_ids: Vec<String>,
    m_home_apps: Rc<VecModel<AppEntry>>,
    /// OK went down on an app tile then: released soon, it opens the app;
    /// held, its options.
    ok_held_since: Option<Instant>,
    /// Home went down then: released soon, it goes Home; held, quick
    /// settings open (decision 0025).
    home_held_since: Option<Instant>,
    /// The first setup, shown before Home (decision 0045).
    setup: setup::SetupGate,
    /// The app whose options are open.
    app_menu: Option<String>,
    /// Installs appd runs (decision 0060).
    installs: installs::Installs,
    /// A tile is being moved along Home's row.
    home_move: Option<Moving>,
    /// Remotes, keyboards and controllers read from evdev; `None` where
    /// keys come from a desktop window or a script instead.
    input_devices: Option<Vec<matte_input::InputDevice>>,

    player: PlayerView,
    /// The music that plays, and how it shows (decision 0061).
    music: MusicView,
    /// An app's audio stream (decision 0041).
    app_audio: Option<AudioStream>,
    /// An app-fed stream under its UI (`app_stream`).
    app_stream: Option<AppStream>,
    /// The player's title of the last app stream that ended: one it
    /// finishes opening after that is stopped (`stream_opened_late`).
    stream_left: Option<u64>,
    revert_mode_at: Option<Instant>,
    /// What the display was asked to do for the video playing, and what it
    /// was then: done again if the TV moves to another output.
    display_plan: Option<(DisplayPlan, MediaInfo, Rc<DisplayState>)>,
    mode_switched: bool,
    /// VRR is on for the current video (seamless matching).
    vrr_on: bool,
    /// The TV is in an HDR signal for the video playing.
    hdr_on: bool,
    mode_confirm: Option<ModeConfirm>,
    /// The keyboard screen's text field.
    keyboard: KeyboardView,
    /// Last Wi-Fi failure already shown (netd's WifiError::seq).
    wifi_error_seq: u32,
    /// btd's view; `None` while btd isn't reachable.
    bt: Option<BtStatus>,
    bt_error_seq: u32,

    toast: Option<(String, i32, Instant)>,
    /// The icon of the app that sent the toast shown, if an app did.
    toast_icon: Option<slint::Image>,
    /// Everything shown as a toast, newest first (this boot only).
    notifications: std::collections::VecDeque<Notification>,
    /// Bumped on every change to `notifications`; the list in the window is
    /// rebuilt when it, or the minute, changes.
    notifications_version: u64,
    notifications_shown: Option<(u64, i64)>,
    asleep: bool,
    /// What `/run/matte/{asleep,playing}` say now (decision 0054: the
    /// update service restarts the box only when nobody is watching).
    markers: (bool, bool),
    /// The box sent the TV to standby when it went to sleep: waking wakes
    /// the TV again.
    tv_standby: bool,
    /// Writing the settings failed and the user was told; cleared when a
    /// write works again.
    save_error_shown: bool,
    /// A deferred save failed: tried again from then on.
    save_retry_at: Option<Instant>,
    last_input: Instant,
    /// The screen saver, and sleep after it (decision 0069).
    idle: Idle,

    /// Quick settings' audio list, built for the coming `sync` (see
    /// `ViewCache`).
    cache: Option<ViewCache>,
    m_quick: Rc<VecModel<QuickTileData>>,
    m_quick_list: Rc<VecModel<ChoiceRow>>,
    m_notifications: Rc<VecModel<NotificationRow>>,
    m_home_rows: Rc<VecModel<HomeRow>>,
    m_dialog: Rc<VecModel<DialogOption>>,
    m_keys: Rc<VecModel<KeyCap>>,
    m_player: PlayerModels,
    m_live_rows: Rc<VecModel<crate::LiveRow>>,
}

/// The player screen's lists, kept (changed row by row) between syncs.
#[derive(Default)]
struct PlayerModels {
    badges: Rc<VecModel<SharedString>>,
    segments: Rc<VecModel<BarSegment>>,
    buttons: Rc<VecModel<i32>>,
    list: Rc<VecModel<PanelRow>>,
    info_left: Rc<VecModel<InfoRow>>,
    info_right: Rc<VecModel<InfoRow>>,
    credits: Rc<VecModel<InfoRow>>,
    lyrics: Rc<VecModel<crate::LyricsRow>>,
}

/// What `counts` and `sync` both need and is slow to build (the audio
/// output list reads every device): built once by `fill_cache` after an
/// action or an update has changed the state, read by the `counts` that
/// clamps focus and by the `sync` right after (nothing changes in between
/// but focus indices, which none of it depends on), and dropped by that
/// `sync`. Anywhere else it is built afresh, as without it.
struct ViewCache {
    /// The audio outputs, while quick settings are open.
    quick_audio: Option<AudioPage>,
}

use matte_app::update_model;

/// Run `f` on the shell from any thread (on the UI thread, later), then
/// push the result to the window.
fn on_ui(f: impl FnOnce(&mut Shell) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        crate::with_shell(|s| {
            f(s);
            s.sync();
        });
    });
}

impl Shell {
    pub fn new(ui: &AppWindow, services: Services, host: Rc<dyn Host>, store: Store) -> Self {
        matte_settings::zones::apply(store.get().time_zone.as_deref());
        let s = Self {
            ui: ui.as_weak(),
            nav: Nav::new(),
            store,
            services,
            host,
            display_cache: Default::default(),
            net: None,
            audio: None,
            volume: VolumeView {
                policy: match matte_policy::AudioPolicy::load() {
                    Ok(p) => Some(p.volume),
                    Err(e) => {
                        log::error!("{e}");
                        None
                    }
                },
                ..Default::default()
            },
            stats: StatsView::default(),
            sleep_timer: None,
            featured: FeaturedView::default(),
            m_featured: Rc::new(VecModel::default()),
            apps_featured: Vec::new(),
            cec: None,
            bridge: Default::default(),
            volumes: None,
            batteries: None,
            battery_watch: Default::default(),
            apps: AppsView::default(),
            live: LiveView::default(),
            repeat: false,
            home_ids: Vec::new(),
            m_home_apps: Rc::new(VecModel::default()),
            ok_held_since: None,
            home_held_since: None,
            app_menu: None,
            installs: Default::default(),
            setup: Default::default(),
            home_move: None,
            input_devices: None,
            player: PlayerView::default(),
            music: MusicView::default(),
            app_audio: None,
            app_stream: None,
            stream_left: None,
            revert_mode_at: None,
            display_plan: None,
            mode_switched: false,
            vrr_on: false,
            hdr_on: false,
            mode_confirm: None,
            keyboard: KeyboardView::default(),
            wifi_error_seq: 0,
            bt: None,
            bt_error_seq: 0,
            toast: None,
            toast_icon: None,
            notifications: Default::default(),
            notifications_version: 0,
            notifications_shown: None,
            asleep: false,
            markers: (false, false),
            tv_standby: false,
            save_error_shown: false,
            save_retry_at: None,
            last_input: Instant::now(),
            idle: Idle::new(Instant::now()),
            cache: None,
            m_quick: Rc::new(VecModel::default()),
            m_quick_list: Rc::new(VecModel::default()),
            m_notifications: Rc::new(VecModel::default()),
            m_home_rows: Rc::new(VecModel::default()),
            m_dialog: Rc::new(VecModel::default()),
            m_keys: Rc::new(VecModel::default()),
            m_player: PlayerModels::default(),
            m_live_rows: Rc::new(VecModel::default()),
        };
        ui.set_player_live_rows(ModelRc::from(s.m_live_rows.clone()));
        ui.set_kb_keys(ModelRc::from(s.m_keys.clone()));
        ui.set_dialog_options(ModelRc::from(s.m_dialog.clone()));
        ui.set_home_rows(ModelRc::from(s.m_home_rows.clone()));
        let m = &s.m_player;
        ui.set_player_badges(ModelRc::from(m.badges.clone()));
        ui.set_player_segments(ModelRc::from(m.segments.clone()));
        ui.set_player_buttons(ModelRc::from(m.buttons.clone()));
        ui.set_player_list_rows(ModelRc::from(m.list.clone()));
        ui.set_player_info_left(ModelRc::from(m.info_left.clone()));
        ui.set_player_info_right(ModelRc::from(m.info_right.clone()));
        ui.set_player_about_credits(ModelRc::from(m.credits.clone()));
        ui.set_player_lyrics(ModelRc::from(m.lyrics.clone()));
        ui.set_quick_tiles(ModelRc::from(s.m_quick.clone()));
        ui.set_quick_list_options(ModelRc::from(s.m_quick_list.clone()));
        ui.set_notifications(ModelRc::from(s.m_notifications.clone()));
        ui.set_featured(ModelRc::from(s.m_featured.clone()));
        let mut s = s;
        s.apps_init(ui);
        s.live_init();
        let order = s.app_order();
        let order: Vec<&str> = order.iter().map(String::as_str).collect();
        s.apps_featured = s
            .apps
            .content
            .featured(&order)
            .into_iter()
            .map(|(a, i)| (a.to_string(), i.clone()))
            .collect();
        s.load_featured();
        s
    }

    /// Build what `counts` and `sync` share, for the state as it is now
    /// (see `ViewCache`).
    fn fill_cache(&mut self) {
        self.cache = None;
        let quick_audio =
            (self.nav.quick_open || self.nav.quick_audio.is_some()).then(|| self.audio_page());
        self.cache = Some(ViewCache { quick_audio });
    }

    fn counts(&self) -> Counts {
        let cache = self.cache.as_ref();
        let apps = self.apps.registry.launchable().count();
        Counts {
            home_apps: self.home_ids.len(),
            all_apps: apps,
            home_rows: (0..self.m_home_rows.row_count())
                .map(|i| {
                    self.m_home_rows
                        .row_data(i)
                        .map_or(0, |r| r.cards.row_count())
                })
                .collect(),
            featured: self.featured.count,
            quick_audio: match self.nav.quick_audio {
                Some(_) => match cache.and_then(|c| c.quick_audio.as_ref()) {
                    Some(page) => page.enabled(),
                    None => self.audio_page().enabled(),
                },
                None => vec![],
            },
            quick_timer: self.sleep_timer_choices().0.len(),
            notifications: self.notifications.len(),
            player_buttons: self.player_buttons(),
            scrubbing: self.player.seeking.scrub.is_some(),
            lyrics: self.lyrics_lines(),
            music: self.music_on(),
            player_controls: self.player_controls_shown()
                && !self.music_look()
                && matches!(
                    self.player.state,
                    Some(PlaybackState::Playing | PlaybackState::Paused)
                ),
            player_rows: match self.nav.player_button {
                Some(b) if self.nav.player_panel => self.panel_lines(b).len(),
                _ => 0,
            },
            keyboard: self.keyboard.rows(),
            keyboard_symbols: self.keyboard.symbols,
            live: self.live_counts(),
            live_tab: self.live_has_channels(),
            live_shift: self
                .live_span()
                .map(|(at, len)| at < len || self.player.state != Some(PlaybackState::Playing)),
        }
    }

    /// Replace the display host (headless renders with a simulated TV).
    pub fn set_host(&mut self, host: Rc<dyn Host>) {
        self.host = host;
        self.display_changed();
    }

    /// The output, if this backend owns one.
    fn display(&self) -> Option<Rc<DisplayState>> {
        self.display_cache
            .borrow_mut()
            .get_or_insert_with(|| self.host.display().map(Rc::new))
            .clone()
    }

    fn display_changed(&self) {
        *self.display_cache.borrow_mut() = None;
    }

    fn set_ui_mode(&self, mode: Mode) -> Result<(), String> {
        self.display_changed();
        self.host.set_ui_mode(mode)
    }

    fn switch_mode(&self, mode: Option<Mode>) -> Result<(), String> {
        self.display_changed();
        self.host.switch_mode(mode)
    }

    fn set_vrr(&self, on: bool) -> Result<(), String> {
        self.display_changed();
        self.host.set_vrr(on)
    }

    /// Another process (Settings) may have changed settings.toml: read it
    /// again.
    pub(super) fn settings_file_changed(&mut self) {
        let zone = self.store.get().time_zone.clone();
        let language = self.store.get().language.clone();
        let look_up = |s: &Store| {
            let s = s.get();
            (s.music_lookup_online, s.lyrics_lookup_online)
        };
        let before = look_up(&self.store);
        if !self.store.refresh() {
            return;
        }
        let now = look_up(&self.store);
        if (now.0 && !before.0) || (now.1 && !before.1) {
            self.music_look_again();
        }
        if self.store.get().time_zone != zone {
            matte_settings::zones::apply(self.store.get().time_zone.as_deref());
            // Their times too.
            self.notifications_shown = None;
        }
        if self.store.get().language != language {
            self.language_changed();
        }
        self.home_changed();
        self.setup_check();
    }

    /// The viewer chose another language: the text is shown in it, the
    /// Slint text at once, and the text made in Rust as each part of the
    /// shell makes it again. Apps hear of it with their preferences.
    fn language_changed(&mut self) {
        let language = self.store.get().language.clone().unwrap_or_default();
        matte_app::set_language(&language);
        self.apps.registry.localize(matte_i18n::language());
        self.notifications_shown = None;
    }

    /// `asleep` and `playing` in the run directory, while they hold, for
    /// matte-updated (decision 0054).
    fn sync_markers(&mut self) {
        let now = (
            self.asleep,
            self.player.state == Some(PlaybackState::Playing),
        );
        if now == self.markers {
            return;
        }
        self.markers = now;
        let dir = matte_ipc::run_dir();
        for (name, on) in [("asleep", now.0), ("playing", now.1)] {
            let p = dir.join(name);
            let _ = if on {
                std::fs::write(&p, b"")
            } else {
                std::fs::remove_file(&p)
            };
        }
    }

    pub fn splash_done(&mut self) {
        // The UI is up: a system update's trial boot can be kept
        // (decision 0054).
        let _ = std::fs::write(matte_ipc::run_dir().join("home-shown"), b"");
        self.nav.splash_done();
        self.setup_after_splash();
        self.sync();
    }

    /// Settings changed and not written yet go to disk now (before sleep,
    /// restart, power off, and when the shell exits).
    pub fn flush_settings(&mut self) {
        if let Err(e) = self.store.flush() {
            log::error!("settings: can't save: {e}");
        }
    }

    /// Saving a setting failed: in words for the user, in full in the log.
    pub(super) fn save_failed(&mut self, e: impl std::fmt::Display) {
        log::error!("settings: can't save: {e}");
        self.toast(tr!("Couldn't save the change. Try again."), 2);
    }

    /// A request to a service, answered on a worker thread; `toast` turns
    /// the answer into a toast, or none. Warnings (failures) are kept in
    /// the history, other answers only shown. Outcomes that arrive later
    /// (a connection, a pairing) come with the service's status instead.
    fn request<Req, Resp>(
        &self,
        service: &'static str,
        req: Req,
        toast: impl FnOnce(Result<Resp, String>) -> Option<(String, i32)> + Send + 'static,
    ) where
        Req: serde::Serialize + Send + 'static,
        Resp: serde::de::DeserializeOwned + Send + 'static,
    {
        self.services.request::<Req, Resp>(service, req, move |r| {
            if let Some((text, tone)) = toast(r) {
                on_ui(move |s| {
                    if tone == 2 {
                        s.toast(text, tone)
                    } else {
                        s.flash(text, tone)
                    }
                });
            }
        });
    }
}
