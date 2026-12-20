//! The first setup (decision 0045): Settings, opened on `settings:setup`,
//! before Home on a box never set up, and until it says it is done.

use super::*;

/// What opens setup: the Settings app's setup steps.
const SETUP_URI: &str = "settings:setup";

/// The longest the splash waits for setup's first frame: a slow or stuck
/// Settings still gets the screen.
const SPLASH_HOLD: std::time::Duration = std::time::Duration::from_secs(8);

/// Setup that stops this many times without being done gives way to Home:
/// a broken Settings must not lock the viewer out of the box.
const SETUP_TRIES: u32 = 3;

/// Whether the shell shows setup, and the run showing it.
#[derive(Debug)]
pub(super) struct SetupGate {
    /// Off where no box is set up (headless renders), or after setup
    /// failed too often.
    pub on: bool,
    /// The generation of the Settings run showing setup.
    pub app: Option<u64>,
    /// How many times setup was started since the shell started.
    pub tries: u32,
    /// The splash stays over setup until Settings draws its first frame:
    /// a new box goes from the splash straight to setup's first question.
    /// Keys wait meanwhile.
    pub splash_hold: bool,
}

impl Default for SetupGate {
    fn default() -> Self {
        Self {
            on: true,
            app: None,
            tries: 0,
            splash_hold: false,
        }
    }
}

impl Shell {
    /// The splash is over: setup, under the splash until it has drawn,
    /// if the box needs it.
    pub(super) fn setup_after_splash(&mut self) {
        let wanted = !self.store.get().setup_done() && self.setup.on;
        self.setup_check();
        if wanted && self.setup.app.is_some() {
            log::info!("setup: the splash stays until setup draws");
            self.setup.splash_hold = true;
            slint::Timer::single_shot(SPLASH_HOLD, || {
                crate::with_shell(|s| {
                    if s.setup.splash_hold {
                        log::warn!("setup: no frame yet; the splash goes");
                        s.setup_drew(None);
                    }
                });
            });
        }
    }

    /// A frame from the app `generation` (None: the wait is over): the
    /// splash goes once it is setup's.
    pub(super) fn setup_drew(&mut self, generation: Option<u64>) {
        if self.setup.splash_hold && (generation.is_none() || generation == self.setup.app) {
            self.setup.splash_hold = false;
            self.sync();
        }
    }

    /// Whether this shell shows setup to a box never set up (headless
    /// renders don't).
    pub fn set_setup_gate(&mut self, on: bool) {
        self.setup.on = on;
    }

    /// Show setup if the box needs it and it isn't on screen; leave it once
    /// it is done. Called once the splash is over, when an app goes, and
    /// when settings.toml changes.
    pub(super) fn setup_check(&mut self) {
        if self.store.get().setup_done() || !self.setup.on {
            if self.nav.setup {
                log::info!("setup: done");
            }
            self.nav.setup = false;
            self.setup.app = None;
            return;
        }
        if self.nav.screen == Screen::Splash || self.asleep {
            return;
        }
        let showing = self
            .apps
            .running
            .iter()
            .any(|r| Some(r.generation) == self.setup.app && !r.stopping);
        if showing {
            return;
        }
        if self.setup.tries >= SETUP_TRIES {
            log::error!("setup: stopped {SETUP_TRIES} times without being done; Home instead");
            self.setup.on = false;
            self.nav.setup = false;
            self.toast(tr!("Setup couldn't finish. Settings has every step."), 2);
            return;
        }
        self.setup.tries += 1;
        log::info!("setup: starting (try {})", self.setup.tries);
        self.nav.setup = true;
        self.open_uri(SETUP_URI);
        self.setup.app = self.apps.running.last().map(|r| r.generation);
        if self.setup.app.is_none() {
            // Settings isn't there or didn't start: the toast says so.
            self.nav.setup = false;
        }
    }
}
