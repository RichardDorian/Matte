//! What the app does on an event: a key, a link opened, news from the
//! shell or a service. Focus stays on the row it was on.

use super::*;

impl Settings {
    pub(crate) fn event(&mut self, e: Event) {
        if let Event::Preferences(_) = &e {
            // The language may have changed (the SDK selected it before
            // this): the text made once is made again; sync makes the rest.
            if let Some(ui) = self.ui.upgrade() {
                set_fixed_text(&ui);
            }
        }
        match e {
            Event::Open(uri) if uri.as_deref() == Some(setup::URI) => {
                self.setup_go(setup::Step::Language)
            }
            Event::Open(uri) => {
                self.setup = None;
                self.nav.setup = false;
                let category = uri.as_deref().map_or(CAT_DISPLAY, category_of);
                self.nav.open_settings(category);
                // Diagnostics is a page of System.
                if uri.as_deref() == Some("settings:diagnostics") {
                    self.system_pages = vec![SystemPage::Diagnostics];
                    self.nav.open_sub_page();
                }
                if category == CAT_STORAGE {
                    self.refresh_storage();
                }
                self.audio_page = None;
                self.bt_page = None;
                self.vpn.reset();
                self.disabled_page = false;
                let c = self.counts();
                self.nav.clamp(&c);
            }
            Event::Action { action, .. } => self.action(action),
            Event::Preferences(p) => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_reduce_motion(p.reduce_motion);
                }
            }
            Event::TextEntered { id, text } => self.text_entered(id, text),
            Event::Visible(true) if self.nav.settings_cat == CAT_STORAGE => {
                self.refresh_storage();
            }
            Event::System(e) => self.keep_focus(|s| match e {
                SystemEvent::Display { display } => {
                    s.display = display.map(|d| Rc::new(DisplayState::from_info(d)))
                }
                SystemEvent::InputDevices { devices } => {
                    use matte_input::{Bus, DeviceKind, InputDevice};
                    s.input_devices = devices.map(|list| {
                        list.into_iter()
                            .map(|d| InputDevice {
                                key: d.key,
                                id: 0,
                                kind: match d.kind.as_str() {
                                    "keyboard" => DeviceKind::Keyboard,
                                    "gamepad" => DeviceKind::Gamepad,
                                    _ => DeviceKind::Remote,
                                },
                                bus: match d.bus.as_str() {
                                    "usb" => Bus::Usb,
                                    "bluetooth" => Bus::Bluetooth,
                                    "built-in" => Bus::BuiltIn,
                                    "virtual" => Bus::Virtual,
                                    _ => Bus::Other,
                                },
                                name: d.name,
                            })
                            .collect()
                    })
                }
                SystemEvent::Apps { apps } => {
                    s.apps = apps;
                    if s.nav.settings_cat == CAT_STORAGE && s.storage_sizes_complete().is_none() {
                        s.measure_storage_apps();
                    }
                }
                // The shell said how it went (a toast).
                SystemEvent::ModeResult { .. } | SystemEvent::LiveTv { .. } => {}
            }),
            Event::Stop => {
                if self.bt_scan.take().is_some() {
                    self.bt_request(BtRequest::Scan { on: false });
                }
                if let Err(e) = self.store.flush() {
                    log::error!("settings: can't save: {e}");
                }
            }
            Event::Visible(_)
            | Event::PlaybackProgress(_)
            | Event::PlaybackEnded(_)
            | Event::Audio(_)
            | Event::Music(_)
            | Event::ResolveChannel { .. }
            | Event::RefreshLineup { .. } => {}
        }
        self.clamp_rows();
    }

    pub(crate) fn counts(&self) -> Counts {
        Counts {
            setting_rows: self.page_rows().2.len(),
            choice_enabled: match self.choice.clone() {
                Some(k) if self.nav.screen == Screen::Choice => self
                    .choice_page(k)
                    .options
                    .iter()
                    .map(|o| o.unavailable.is_none())
                    .collect(),
                _ => vec![],
            },
        }
    }

    fn action(&mut self, action: Action) {
        let previous_category = self.nav.settings_cat;
        let c = self.counts();
        // Clear local storage and Uninstall ask for a second OK, right
        // after the first.
        let armed = self.armed.take();
        for e in self.nav.handle(action, &c) {
            match e {
                nav::Effect::Moved => {}
                nav::Effect::ActivateSetting { row }
                    if armed.as_ref().is_some_and(|(r, app)| {
                        self.rows.get(row) == Some(r) && self.app_sub_page().as_ref() == Some(app)
                    }) =>
                {
                    match self.rows.get(row) {
                        Some(RowId::AppUninstall) => self.uninstall_app(),
                        _ => self.clear_app(app_page::Clear::Local),
                    }
                }
                nav::Effect::ActivateSetting { row } => self.activate_row(row),
                nav::Effect::CloseSubPage if self.nav.settings_cat == CAT_NETWORK => {
                    self.vpn_page_closed()
                }
                nav::Effect::CloseSubPage => {
                    // The innermost page closes: a device's, else the
                    // disabled devices.
                    self.bt_page = None;
                    if self.app_page.take().is_some() {
                        self.app_usage = None;
                        // Cleared or uninstalled from Storage: its list is
                        // measured again.
                        if self.nav.settings_cat == CAT_STORAGE {
                            self.measure_storage_apps();
                        }
                        continue;
                    }
                    match self.audio_page.take() {
                        Some(id) => self.focus_device_row(&id),
                        None => self.disabled_page = false,
                    }
                }
                nav::Effect::Choose(i) => self.choose(i),
                nav::Effect::Close => self.app.close(),
                nav::Effect::SetupBack => self.setup_back(),
                nav::Effect::Search => self.ask_search(),
            }
        }
        let c = self.counts();
        self.nav.clamp(&c);
        if self.nav.settings_cat == CAT_STORAGE && previous_category != CAT_STORAGE {
            self.refresh_storage();
        }
    }

    /// New state from a service. Rows above the focused one may appear or
    /// vanish (a network joins, an interface gets an address): focus stays
    /// on the same item.
    pub fn update(&mut self, u: Update) {
        self.keep_focus(|s| match u {
            Update::Net(n) => {
                s.net = n;
                s.tailscale_status_changed();
            }
            Update::Bt(b) => s.bt = b,
            Update::Audio(a) => s.audio = a,
            Update::Services(list) => s.init_services = list,
            Update::Cec(c) => s.cec = c,
            Update::Bridge(b) => s.bridge = b,
            Update::Volumes(v) => {
                s.vpn_volumes(v);
                if s.nav.settings_cat == CAT_STORAGE {
                    // The names of the drives now, then read them again.
                    s.show_storage();
                    s.refresh_storage();
                }
            }
            Update::Batteries(b) => s.batteries = b,
            Update::Decoders(d) => s.decoders = Some(d),
            Update::DevLost => {
                s.vpn_volumes(vec![]);
                s.batteries.clear();
            }
            Update::SettingsFile => {
                s.store.refresh();
            }
            Update::Updater(u) => s.updater = u,
        });
    }

    /// Change what the rows show with `f`, focus staying on the same row
    /// where rows above it came or went (a device plugged in, a network
    /// found).
    pub(crate) fn keep_focus(&mut self, f: impl FnOnce(&mut Self)) {
        let focused = self
            .rows
            .get(self.nav.settings_row)
            .cloned()
            .filter(|id| *id != RowId::Info);
        f(self);
        if let Some(id) = focused {
            let ids = self.page_rows().2;
            if let Some(i) = ids.iter().position(|x| *x == id) {
                self.nav.settings_row = i;
            }
        }
        self.clamp_rows();
    }

    fn clamp_rows(&mut self) {
        let c = self.counts();
        self.nav.clamp(&c);
    }
}
