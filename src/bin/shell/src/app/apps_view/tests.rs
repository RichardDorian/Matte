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
    let _ = slint::platform::set_platform(Box::new(Offscreen));
    let ui = AppWindow::new().unwrap();
    let (services, player) = Services::recorded();
    let store = Store::open_at(std::env::temp_dir().join("matte-shell-no-settings.toml"));
    let mut s = Shell::new(&ui, services, Rc::new(NoHost), store);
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
