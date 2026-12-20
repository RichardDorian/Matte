//! The first setup (decision 0045): what a new box asks before Home, a
//! step at a time. Each step shows rows of the Settings pages themselves,
//! so every setting still lives in one place (decision 0019); OK on them
//! opens the same sub-pages and Choice screens. The shell opens Settings on
//! `settings:setup` and keeps Home away until `setup_version` is saved.

use crate::nav::*;
use crate::{icon, BtPage, SettingRow, Settings, SettingsWindow, SystemPage};
use matte_settings::SETUP_VERSION;

/// What opens setup.
pub const URI: &str = "settings:setup";

/// Setup's steps, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The language, first: every step after it is in it. The languages
    /// themselves, each shown in itself as focus reaches it.
    Language,
    /// The country, and in one with several time zones the city: the
    /// time zone and the keyboard layout follow. Before Network: a Wi-Fi
    /// password is typed with that layout.
    Location,
    /// What the box is called, before Network: the router hears it from
    /// the first address asked (issue #183). The names, in the language.
    Name,
    /// Wi-Fi or Ethernet; skippable: files and discs play without one.
    Network,
    /// Whether the box updates on its own (decision 0054).
    Updates,
    /// The welcome, on the whole screen; then Home by itself.
    Done,
}

/// How long the welcome stays before Home (ui/setup.slint's finale runs
/// as long).
const FINALE: std::time::Duration = std::time::Duration::from_millis(3600);

impl Step {
    pub const ALL: [Step; 6] = [
        Step::Language,
        Step::Location,
        Step::Name,
        Step::Network,
        Step::Updates,
        Step::Done,
    ];

    /// Its name in the list of steps.
    pub fn label(self) -> String {
        match self {
            Step::Language => tr!("Language"),
            Step::Network => tr!("Network"),
            Step::Location => tr!("Location"),
            Step::Name => tr!("Name"),
            Step::Updates => tr!("Updates"),
            Step::Done => tr!("Done"),
        }
    }

    /// Its title over its rows.
    pub fn title(self) -> String {
        match self {
            Step::Language => tr!("Which language do you speak?"),
            Step::Network => tr!("Connect to a network"),
            Step::Location => tr!("Where are you?"),
            Step::Name => tr!("Name this TV"),
            Step::Updates => tr!("Stay up to date"),
            Step::Done => tr!("Welcome to your new TV"),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Step::Language => "globe",
            Step::Network => "wifi",
            Step::Location => "map-pin",
            Step::Name => "tv",
            Step::Updates => "download",
            Step::Done => "check-circle",
        }
    }

    /// The category whose sub-pages its rows open (the Wi-Fi networks,
    /// the time zones...).
    pub fn category(self) -> usize {
        match self {
            Step::Network => CAT_NETWORK,
            Step::Language | Step::Name | Step::Location | Step::Updates | Step::Done => {
                CAT_SYSTEM
            }
        }
    }
}

impl Settings {
    /// Show step `step`, its own rows, focus on its first.
    pub fn setup_go(&mut self, step: Step) {
        log::info!("setup: step {step:?}");
        self.setup = Some(step);
        self.audio_page = None;
        self.disabled_page = false;
        self.bt_page = None;
        self.system_pages.clear();
        self.app_page = None;
        self.choice = None;
        self.vpn.reset();
        self.nav.open_setup_step(step.category());
        match step {
            // On the language saved (English on a new box).
            Step::Language => {
                let now = matte_i18n::resolve(self.store.get().language.as_deref());
                self.nav.settings_row = crate::choice::language_choices()
                    .iter()
                    .position(|t| *t == now)
                    .unwrap_or(0);
            }
            // On the country saved (after a power cut, or Back), else the
            // first suggested.
            Step::Location => {
                let saved = self.store.get().country.clone();
                let (_, _, ids) = self.page_rows();
                self.nav.settings_row = ids
                    .iter()
                    .position(|id| matches!(id, crate::rows::RowId::Country(c) if Some(c) == saved.as_ref()))
                    .unwrap_or(0);
            }
            // The welcome, then Home by itself (OK goes at once).
            Step::Done => {
                slint::Timer::single_shot(FINALE, || {
                    crate::with(|s| {
                        if s.setup == Some(Step::Done) {
                            s.setup_finish();
                        }
                    })
                });
            }
            _ => {}
        }
    }

    /// On the Language step, the UI is in the language focused, before it
    /// is chosen: a viewer recognises their own. Called before each sync.
    pub fn setup_language_preview(&mut self) {
        if self.setup != Some(Step::Language) || self.nav.sub_depth() > 0 {
            return;
        }
        let Some(tag) = crate::choice::language_choices()
            .get(self.nav.settings_row)
            .copied()
        else {
            return;
        };
        if matte_i18n::language() != tag {
            matte_app::set_language(tag);
            if let Some(ui) = self.ui.upgrade() {
                crate::set_fixed_text(&ui);
            }
        }
    }

    /// Continue: the next step, or, after the last, done.
    pub fn setup_next(&mut self) {
        let Some(now) = self.setup else { return };
        let steps = Step::ALL;
        let i = steps.iter().position(|s| *s == now).unwrap_or(0);
        match steps.get(i + 1) {
            Some(next) => self.setup_go(*next),
            None => self.setup_finish(),
        }
    }

    /// A value chosen in setup that answers its step (a language, a
    /// country or its city, a name, where sound goes): on to the next step, as
    /// Continue would. Nothing outside setup.
    pub fn setup_answered(&mut self) {
        if self.setup.is_some() {
            self.setup_next();
        }
    }

    /// Back on a step's own rows: the step before (none before the first).
    pub fn setup_back(&mut self) {
        let Some(now) = self.setup else { return };
        let steps = Step::ALL;
        let i = steps.iter().position(|s| *s == now).unwrap_or(0);
        if i > 0 {
            self.setup_go(steps[i - 1]);
        }
    }

    /// The question's side of the screen: the step's icon, what the page
    /// is for (on a step's own page, its Continue row's description, taken
    /// off the row), and the progress.
    pub fn sync_setup(&self, ui: &SettingsWindow, step: Step, rows: &mut [SettingRow]) {
        let steps = Step::ALL;
        let at = steps.iter().position(|s| *s == step).unwrap_or(0);
        ui.set_setup_steps(steps.len() as i32);
        ui.set_setup_step(at as i32);
        ui.set_setup_icon(icon(step.icon(), ui));
        let intro = if self.nav.sub_depth() == 0 && step == Step::Language {
            tr!("The menus and messages are in it. Settings > System changes it later.")
        } else if self.nav.sub_depth() == 0 && step == Step::Location {
            tr!("The clock and the keyboard layout follow your country.")
        } else if self.nav.sub_depth() == 0 && step == Step::Name {
            tr!("Phones, apps and your router see this box by the name you choose.")
        } else if self.nav.sub_depth() == 0 {
            rows.first_mut()
                .map(|r| std::mem::take(&mut r.description).to_string())
                .unwrap_or_default()
        } else if self.bt_page == Some(BtPage::Pair) {
            tr!("Put it in pairing mode, then OK.")
        } else if matches!(
            self.system_pages.last(),
            Some(SystemPage::Region(_) | SystemPage::Country(_))
        ) {
            tr!("The city whose time you keep.")
        } else {
            String::new()
        };
        ui.set_setup_intro(intro.into());
        ui.set_setup_finale(step == Step::Done);
        // Not the title: the Language step's changes with the language
        // focused, and mustn't come in again.
        ui.set_setup_page(
            format!("{step:?}/{}/{:?}", self.nav.sub_depth(), self.system_pages.last()).into(),
        );
    }

    /// Until the Network step is passed or the viewer used the switch,
    /// Wi-Fi follows the cable: off on Ethernet (the cable does the work;
    /// a radio scanning for nothing is noise for the neighbours and for
    /// Bluetooth), on without it. Not while Wi-Fi is connected, nor before
    /// netd has said what is connected.
    pub fn setup_wifi_check(&mut self) {
        let Some(step) = self.setup else { return };
        if self.setup_wifi_decided || !matches!(step, Step::Language | Step::Location | Step::Name | Step::Network) {
            return;
        }
        let Some(net) = self.net.as_ref() else { return };
        let wifi_connected = net.wifi.as_ref().is_some_and(|w| {
            matches!(w.state, matte_ipc::WifiState::Connected { .. })
        });
        if wifi_connected {
            return;
        }
        let on = self.connection().as_deref() != Some("Ethernet");
        if self.store.get().wifi_enabled == on {
            return;
        }
        if on {
            log::info!("setup: no Ethernet, Wi-Fi on");
        } else {
            log::info!("setup: on Ethernet, Wi-Fi off");
        }
        if let Err(e) = self.store.update(move |s| s.wifi_enabled = on) {
            self.save_failed(e);
        }
    }

    /// Setup is done: saved, so the shell shows Home once Settings closes.
    pub fn setup_finish(&mut self) {
        if !self.nav.setup {
            return; // done already: OK, then the welcome's end
        }
        if let Err(e) = self.store.update(|s| s.setup_version = SETUP_VERSION) {
            return self.save_failed(e);
        }
        log::info!("setup: done");
        // `setup` stays on Done: the welcome's last frame (the bare ground)
        // stays while the app goes, Settings' own pages never show between
        // it and Home. `nav.setup` off says it is over.
        self.nav.setup = false;
        self.app.close();
    }
}
