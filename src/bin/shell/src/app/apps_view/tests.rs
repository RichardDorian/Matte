use super::*;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use std::sync::mpsc::Receiver;

struct Offscreen;

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

/// A shell with these apps open (runs 1, 2...), the last one on screen,
/// and what it tells the player. The window goes with the first value.
fn shell(apps: &[&str]) -> (AppWindow, Shell, Receiver<PlayerCommand>) {
    shell_on(apps, Rc::new(NoHost))
}

fn shell_on(apps: &[&str], host: Rc<dyn Host>) -> (AppWindow, Shell, Receiver<PlayerCommand>) {
    let _ = slint::platform::set_platform(Box::new(Offscreen));
    let ui = AppWindow::new().unwrap();
    let (services, player) = Services::recorded();
    let store = Store::open_at(std::env::temp_dir().join("matte-shell-no-settings.toml"));
    let mut s = Shell::new(&ui, services, host, store);
    for (i, id) in apps.iter().enumerate() {
        s.apps
            .running
            .push(Running::without_process(id, i as u64 + 1));
        s.nav.open_app();
    }
    // An earlier stream (a preview) ended: the player said so last.
    s.player.state = Some(PlaybackState::Idle);
    (ui, s, player)
}

fn stopped(player: &Receiver<PlayerCommand>) -> bool {
    player
        .try_iter()
        .any(|c| matches!(c, PlayerCommand::Stop))
}

/// A link for the app on screen, while it feeds the player its video:
/// what it plays is its own business.
#[test]
fn a_link_for_the_app_on_screen_leaves_its_stream() {
    let (_ui, mut s, player) = shell(&["yt"]);
    s.app_stream = Some(app_stream::AppStream::playing(1));
    s.launch("yt", Intent::uri("https://example.com/tv"));
    assert!(s.app_stream.is_some(), "its stream goes on");
    assert!(!stopped(&player), "and the player with it");
    assert_eq!(s.nav.screen, Screen::App);
}

/// Another app coming on screen ends it, and the player stops.
#[test]
fn a_link_for_another_app_ends_the_stream() {
    let (_ui, mut s, player) = shell(&["other", "yt"]);
    s.app_stream = Some(app_stream::AppStream::playing(2));
    s.launch("other", Intent::uri("other:page"));
    assert!(s.app_stream.is_none(), "its app left the screen");
    assert!(stopped(&player), "the sound with it");
    assert_eq!(s.apps.running.len(), 1);
}

/// The system player over an app is one of the overlays an intent closes.
#[test]
fn a_link_closes_the_player_over_the_app() {
    let (_ui, mut s, player) = shell(&["yt"]);
    s.nav.open_player();
    s.player.state = Some(PlaybackState::Playing);
    s.launch("yt", Intent::uri("https://example.com/tv"));
    assert!(stopped(&player));
    assert!(s.player.state.is_none());
    assert_eq!(s.nav.screen, Screen::App);
}

/// A TV that notes the modes it is switched to.
#[derive(Default)]
struct Tv(std::cell::RefCell<Vec<Option<Mode>>>);

impl Host for Tv {
    fn display(&self) -> Option<DisplayState> {
        None
    }
    fn set_blank(&self, _: bool) {}
    fn switch_mode(&self, mode: Option<Mode>) -> Result<(), String> {
        self.0.borrow_mut().push(mode);
        Ok(())
    }
    fn set_ui_mode(&self, _: Mode) -> Result<(), String> {
        Ok(())
    }
    fn set_vrr(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
}

/// A 1080p video at 25 fps.
fn video_info(dynamic_range: DynamicRange) -> MediaInfo {
    MediaInfo {
        uri: "stream".into(),
        title: String::new(),
        duration_ms: 0,
        width: 1920,
        height: 1080,
        frame_rate_num: 25,
        frame_rate_den: 1,
        dynamic_range,
        mastering: None,
        audio_tracks: vec![],
        subtitle_tracks: vec![],
        decoder: String::new(),
        tags: Default::default(),
        cover: None,
        sample_rate: 0,
        sample_bits: 0,
    }
}

/// The player opened the app's 25 fps video and would show it at 50 Hz.
fn planned(s: &mut Shell, follow_rate: bool) {
    let mut stream = app_stream::AppStream::playing(1);
    stream.follow_rate = follow_rate;
    let title = 1;
    s.player.title = title;
    s.app_stream = Some(stream);
    let info = video_info(DynamicRange::Sdr);
    s.player_event(PlayerEvent::Opened { info, title });
    let plan = DisplayPlan {
        mode: Some(matte_ipc::app::WireMode {
            width: 1920,
            height: 1080,
            refresh: 50.0,
        }),
        ..Default::default()
    };
    s.player_event(PlayerEvent::DisplayPlan { plan, title });
}

/// The TV goes to the rate of the video an app feeds, before it plays, and
/// back some time after its end.
#[test]
fn the_tv_follows_the_rate_an_app_gives() {
    let tv = Rc::new(Tv::default());
    let (_ui, mut s, player) = shell_on(&["yt"], tv.clone());
    planned(&mut s, true);
    assert_eq!(*tv.0.borrow(), [Some(Mode::new(1920, 1080, 50.0))]);
    assert!(player.try_iter().any(|c| matches!(c, PlayerCommand::Play)));
    assert!(s.revert_mode_at.is_none(), "while it plays");
    s.stream_stop(None, false);
    assert!(s.mode_switched && s.revert_mode_at.is_some());
}

/// A preview, for which the app gives no rate, must not blank the TV.
#[test]
fn the_tv_stays_as_it_is_without_a_rate() {
    let tv = Rc::new(Tv::default());
    let (_ui, mut s, player) = shell_on(&["yt"], tv.clone());
    planned(&mut s, false);
    assert!(tv.0.borrow().is_empty());
    assert!(player.try_iter().any(|c| matches!(c, PlayerCommand::Play)));
    s.stream_stop(None, false);
    assert!(s.revert_mode_at.is_none());
}

/// A display whose cable can be moved to another TV or output, with the
/// modes and signals (HDR or not) it is switched to.
struct Outputs {
    now: std::cell::RefCell<DisplayState>,
    switched: std::cell::RefCell<Vec<(Option<Mode>, bool)>>,
}

impl Outputs {
    fn new(tv: &str) -> Self {
        let mode = Mode::new(1920, 1080, 60.0);
        let now = DisplayState {
            connector: "HDMI-A-1".into(),
            tv_name: Some(tv.into()),
            mode,
            ui_mode: mode,
            auto_mode: mode,
            offered: vec![mode, Mode::new(1920, 1080, 50.0)],
            native: Some((1920, 1080)),
            hdr_pq: true,
            hdr_hlg: true,
            tv_vrr: None,
            vrr_capable: false,
            video_planes: true,
            edid: None,
            driver: String::new(),
            render_node: None,
            card_node: None,
            plane_formats: vec![],
            gpu_compose: false,
            gpu_tone_map: false,
            ui_renderer: String::new(),
            max_bpc: None,
            hdr_metadata: true,
        };
        Self {
            now: now.into(),
            switched: Default::default(),
        }
    }

    /// The cable is in the other output now, on `tv`.
    fn moved(&self, tv: &str) {
        let mut d = self.now.borrow_mut();
        d.connector = "HDMI-A-2".into();
        d.tv_name = Some(tv.into());
        d.mode = d.ui_mode;
        self.switched.borrow_mut().clear();
    }
}

impl Host for Outputs {
    fn display(&self) -> Option<DisplayState> {
        Some(self.now.borrow().clone())
    }
    fn set_blank(&self, _: bool) {}
    fn switch_mode(&self, mode: Option<Mode>) -> Result<(), String> {
        let mut d = self.now.borrow_mut();
        d.mode = mode.unwrap_or(d.ui_mode);
        Ok(())
    }
    fn set_ui_mode(&self, _: Mode) -> Result<(), String> {
        Ok(())
    }
    fn set_vrr(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn switch_output(
        &self,
        mode: Option<Mode>,
        hdr: Option<(matte_display::hdr::Eotf, matte_display::hdr::Mastering)>,
    ) -> (Result<(), String>, Result<(), String>) {
        self.switched.borrow_mut().push((mode, hdr.is_some()));
        (self.switch_mode(mode), Ok(()))
    }
}

/// The signals the player was told the screen gets.
fn signals(player: &Receiver<PlayerCommand>) -> Vec<DynamicRange> {
    player
        .try_iter()
        .filter_map(|c| match c {
            PlayerCommand::Output { signal, .. } => Some(signal),
            _ => None,
        })
        .collect()
}

/// An HDR film playing at 50 Hz on the TV "Den".
fn hdr_film() -> (AppWindow, Shell, Receiver<PlayerCommand>, Rc<Outputs>) {
    let tv = Rc::new(Outputs::new("Den"));
    let (ui, mut s, player) = shell_on(&[], tv.clone());
    let plan = DisplayPlan {
        mode: Some(matte_ipc::app::WireMode {
            width: 1920,
            height: 1080,
            refresh: 50.0,
        }),
        hdr: Some(matte_ipc::HdrPlan {
            signal: DynamicRange::Hdr10,
            mastering: Default::default(),
            name: "HDR10".into(),
        }),
        ..Default::default()
    };
    s.apply_display_plan(plan, &video_info(DynamicRange::Hdr10));
    assert_eq!(signals(&player), [DynamicRange::Hdr10]);
    assert!(s.hdr_on && s.mode_switched);
    (ui, s, player, tv)
}

/// The cable goes to the other output, on the same TV: the film gets its
/// rate and its signal there too.
#[test]
fn a_film_keeps_its_rate_and_signal_on_the_other_output() {
    let (_ui, mut s, player, tv) = hdr_film();
    tv.moved("Den");
    s.output_moved();
    let fifty = Some(Mode::new(1920, 1080, 50.0));
    assert_eq!(*tv.switched.borrow(), [(fifty, true)]);
    assert_eq!(signals(&player), [DynamicRange::Hdr10]);
    assert!(s.hdr_on && s.mode_switched);
    // And again when it moves back, with one more mode offered.
    tv.moved("Den");
    tv.now.borrow_mut().offered.push(Mode::new(1280, 720, 60.0));
    s.output_moved();
    assert_eq!(*tv.switched.borrow(), [(fifty, true)]);
    // Not where its mode isn't offered.
    tv.moved("Den");
    tv.now.borrow_mut().offered.remove(1);
    s.output_moved();
    assert!(tv.switched.borrow().is_empty() && !s.hdr_on);
}

/// Another TV gets it in the menus' mode and in SDR: the plan was made for
/// what the first one can do.
#[test]
fn a_film_goes_to_another_tv_in_sdr() {
    let (_ui, mut s, player, tv) = hdr_film();
    tv.moved("Kitchen");
    s.output_moved();
    assert!(tv.switched.borrow().is_empty());
    assert_eq!(signals(&player), [DynamicRange::Sdr]);
    assert!(!s.hdr_on && !s.mode_switched);
}

/// With nothing playing, only what the display is changes.
#[test]
fn the_menus_move_to_the_other_output() {
    let (_ui, mut s, _player, tv) = hdr_film();
    s.display_left();
    tv.moved("Den");
    s.output_moved();
    assert!(tv.switched.borrow().is_empty());
    assert_eq!(s.display().unwrap().connector, "HDMI-A-2");
    assert!(s.revert_mode_at.is_none(), "it is in the menus' mode");
}
