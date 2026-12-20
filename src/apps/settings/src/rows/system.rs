//! The System page, its sub-pages, apps and input.

use super::*;

impl Settings {
    pub(crate) fn system_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let r = rows.push(
            RowId::System(SystemPage::Name),
            tr!("Name"),
            self.store.get().device_name(),
        );
        r.header = tr!("ABOUT").into();
        r.description = tr!("On the network: {}.", self.store.get().hostname()).into();
        let (version, summary) = match &self.updater {
            Some(u) => (u.version.clone(), update_summary(u)),
            None => (env!("CARGO_PKG_VERSION").to_string(), String::new()),
        };
        let r = rows.push(
            RowId::System(SystemPage::Updates),
            tr!("Version"),
            tr!("Matte {}", version),
        );
        r.description = summary.into();
        rows.info(tr!("Kernel"), self.kernel.as_str());
        let up = std::fs::read_to_string("/proc/uptime")
            .ok()
            .and_then(|s| {
                s.split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<f64>().ok())
            })
            .unwrap_or(0.0) as u64;
        rows.info(tr!("Uptime"), format!("{}h {:02}m", up / 3600, (up / 60) % 60));

        self.language_rows(&mut rows);
        let country = self.store.get().country.clone();
        let r = rows.push(
            RowId::System(SystemPage::Countries),
            tr!("Location"),
            country.as_deref().map(|c| self.country_name(c)).unwrap_or_default(),
        );
        if country.is_none() {
            r.description = tr!("Your country: it sets the time zone.").into();
        }

        let zone = self.store.get().time_zone.clone();
        let r = rows.push(
            RowId::System(SystemPage::Zones),
            tr!("Time zone"),
            zone.as_deref().map_or("UTC".into(), zones::city),
        );
        r.header = tr!("CLOCK").into();
        if zone.is_none() {
            r.description = tr!("Choose yours for the right time here.").into();
        }
        if let Some(c) = self.net.as_ref().and_then(|n| n.clock.as_ref()) {
            let (value, what) = match (&c.server, &c.error) {
                (Some(_), None) => (tr!("Set from the network"), String::new()),
                (Some(_), Some(e)) => (
                    tr!("Set from the network"),
                    tr!("The last try didn't work{}.", matte_settings::why(e)),
                ),
                (None, _) => (
                    tr!("Not checked yet"),
                    tr!("If it is wrong, apps can't use secure (HTTPS) servers."),
                ),
            };
            rows.info(tr!("Time"), value).description = what.into();
        }

        let minutes = self.store.get().screen_saver_minutes;
        let saver = if minutes == 0 {
            tr!("Never")
        } else {
            tr!("After {} min", minutes)
        };
        rows.push(
            RowId::Choice(ChoiceKind::ScreenSaver),
            tr!("Screen saver"),
            saver,
        )
        .header = tr!("STANDBY").into();

        let button = self.store.get().power_button.label();
        rows.push(
            RowId::Choice(ChoiceKind::PowerButton),
            tr!("Power button"),
            button,
        )
        .header = tr!("POWER").into();
        let r = rows.push(RowId::Restart, tr!("Restart"), "");
        r.kind = kind::ACTION;
        let r = rows.push(RowId::Poweroff, tr!("Power off"), "");
        r.kind = kind::ACTION;
        r.tone = tone::DANGER;
        // Last: nobody needs them every day.
        let r = rows.push(RowId::System(SystemPage::Diagnostics), tr!("Diagnostics"), "");
        r.header = tr!("MORE").into();
        r.description = tr!("What the TV and the devices report, the services, the debug bridge").into();
        let r = rows.push(RowId::System(SystemPage::Advanced), tr!("Advanced"), "");
        r.description = tr!("Time server").into();
        rows.finish()
    }

    /// System > Updates (decision 0054): the version, the channel, the
    /// update found and its progress.
    pub(super) fn update_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        use matte_api::update::State;
        let mut rows = Rows::default();
        let Some(u) = &self.updater else {
            rows.info(tr!("Updates"), tr!("Not available")).description =
                tr!("The update service isn't running.").into();
            return rows.finish();
        };
        if let Some(v) = &u.rolled_back {
            let r = rows.info(tr!("Last update"), tr!("Didn't start"));
            r.tone = tone::WARNING;
            r.description = tr!("{} went back to {}.", v, u.version).into();
        }
        let (value, tone_now) = match u.state {
            State::Idle => (tr!("Up to date"), tone::SUCCESS),
            State::Checking => (tr!("Checking…"), 0),
            State::Downloading => (tr!("Downloading {}%", u.progress.unwrap_or(0) / 10), 0),
            State::Ready => (tr!("Ready"), tone::SUCCESS),
            State::Trial => (tr!("Starting the new version"), 0),
            State::Failed => (tr!("Didn't work"), tone::WARNING),
        };
        let r = rows.push(RowId::UpdateCheck, tr!("Check now"), value);
        r.header = tr!("MATTE {}", u.version).into();
        r.kind = kind::ACTION;
        r.tone = tone_now;
        r.description = match (u.state, &u.reason, &u.available) {
            (State::Failed, Some(why), _) => {
                matte_settings::reason_or(format!("{why}."), tr!("Couldn't update. Try again later."))
            }
            (State::Downloading | State::Ready, _, Some(v)) => tr!("Matte {}.", v),
            _ => u
                .checked_at
                .map(|t| tr!("Last checked {}.", ago(t)))
                .unwrap_or_default(),
        }
        .into();
        let automatic = self.store.get().automatic_updates;
        if u.state == State::Ready {
            let r = rows.push(RowId::UpdateRestart, tr!("Restart to update"), "");
            r.kind = kind::ACTION;
            if automatic {
                r.description = tr!("Or it updates on its own while the TV is off.").into();
            }
        }
        self.automatic_updates_row(&mut rows);
        let r = rows.push(
            RowId::Choice(ChoiceKind::UpdateChannel),
            tr!("Channel"),
            update_channel_label(u.channel),
        );
        r.header = tr!("CHANNEL").into();
        r.description = update_channel_description(u.channel).into();
        rows.finish()
    }

    /// The Automatic updates switch, on System > Updates and in setup.
    pub(super) fn automatic_updates_row(&self, rows: &mut Rows) {
        let r = rows.push(RowId::AutomaticUpdates, tr!("Automatic updates"), "");
        r.kind = kind::SWITCH;
        r.on = self.store.get().automatic_updates;
        r.description = if r.on {
            tr!("Updates download on their own and install while the TV is off.")
        } else {
            tr!("Updates come only when you choose Check now.")
        }
        .into();
    }

    /// The page of System that is open, if one is.
    pub(super) fn system_page(&self) -> Option<SystemPage> {
        let depth = self.nav.sub_depth();
        (self.nav.settings_cat == CAT_SYSTEM && depth > 0)
            .then(|| self.system_pages.get(depth - 1).cloned())
            .flatten()
    }

    /// System > Name (issue #183): the names offered, the one typed if it
    /// isn't one of them, and a row to type another.
    pub(crate) fn name_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        // In the language the text is in; none saved is the first of them.
        let names = matte_settings::device_names();
        let used = (self.store.get().device_name.clone()).unwrap_or_else(|| names[0].clone());
        let typed = (!names.contains(&used)).then_some(&used);
        for (i, name) in typed
            .into_iter()
            .chain(&names)
            .map(String::as_str)
            .enumerate()
        {
            let r = rows.push(RowId::DeviceName(Some(name.into())), name, "");
            r.kind = kind::ACTION;
            // Setup asks for one: nothing is in use yet.
            if self.setup.is_some() {
                continue;
            }
            if name == used {
                r.value = tr!("In use").into();
                r.tone = tone::SUCCESS;
            }
            if i == 0 {
                r.header = tr!("NAMES").into();
            }
        }
        let r = rows.push(RowId::DeviceName(None), tr!("Another name"), "");
        r.description = tr!("Type the name you want.").into();
        rows.finish()
    }

    /// Name `name` chosen: saved, and back to System (in setup, the next
    /// step).
    pub(crate) fn name_chosen(&mut self, name: String) {
        while self.nav.sub_depth() > 0 {
            self.nav.close_sub_page();
        }
        let name = (name != matte_settings::DEFAULT_DEVICE_NAME).then_some(name);
        match self.store.update(move |s| s.device_name = name.clone()) {
            Ok(()) => self.setup_answered(),
            Err(e) => self.save_failed(e),
        }
    }

    /// System > Time zone: the regions, and one region's cities.
    pub(super) fn zone_rows(&self, region: Option<&str>) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let all = self.zones.get_or_init(zones::list);
        let used = self.store.get().time_zone.clone();
        let Some(region) = region else {
            let r = rows.push(RowId::Zone(None), "UTC", "");
            r.kind = kind::ACTION;
            if used.is_none() {
                r.value = tr!("In use").into();
                r.tone = tone::SUCCESS;
                // Nothing to open: no chevron.
                r.kind = kind::INFO;
            }
            let mut regions: Vec<&str> = all.iter().map(|z| z.region()).collect();
            regions.dedup();
            for (i, name) in regions.into_iter().enumerate() {
                let city = used
                    .as_deref()
                    .filter(|z| z.split('/').next() == Some(name))
                    .map(zones::city);
                let page = RowId::System(SystemPage::Region(name.into()));
                let r = rows.push(page, name, city.unwrap_or_default());
                if i == 0 {
                    r.header = tr!("REGIONS").into();
                }
            }
            return rows.finish();
        };
        for z in all.iter().filter(|z| z.region() == region) {
            let r = rows.push(RowId::Zone(Some(z.id.clone())), z.city(), "");
            r.kind = kind::ACTION;
            r.description = z.country.as_str().into();
            if used.as_ref() == Some(&z.id) {
                r.value = tr!("In use").into();
                r.tone = tone::SUCCESS;
            }
        }
        rows.finish()
    }

    /// Country `code`'s name, as the time zone data has it.
    pub(crate) fn country_name(&self, code: &str) -> String {
        let all = self.zones.get_or_init(zones::list);
        all.iter()
            .find(|z| z.code == code)
            .map_or_else(|| code.to_string(), |z| z.country.clone())
    }

    /// System > Location, and setup's Location step: the countries where
    /// the box's language is spoken most, then every one by name.
    pub(crate) fn country_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let all = self.zones.get_or_init(zones::list);
        let countries = zones::countries(all);
        let s = self.store.get();
        let language = s.language.as_deref().unwrap_or(matte_i18n::SOURCE);
        let suggested: Vec<_> = zones::countries_for_language(language)
            .iter()
            .filter_map(|c| countries.iter().find(|(code, _)| code == c))
            .collect();
        let mut push = |code: &str, name: &str, header: Option<String>| {
            let r = rows.push(RowId::Country(code.into()), name, "");
            r.kind = kind::ACTION;
            if s.country.as_deref() == Some(code) {
                r.value = tr!("In use").into();
                r.tone = tone::SUCCESS;
            }
            if let Some(h) = header {
                r.header = h.into();
            }
        };
        for (i, (code, name)) in suggested.iter().enumerate() {
            push(code, name, (i == 0).then(|| tr!("SUGGESTED")));
        }
        for (i, (code, name)) in countries.iter().enumerate() {
            push(code, name, (i == 0).then(|| tr!("ALL COUNTRIES")));
        }
        rows.finish()
    }

    /// A country with several time zones: them, by city, with the part of
    /// the country each is for.
    pub(super) fn country_zone_rows(&self, code: &str) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let all = self.zones.get_or_init(zones::list);
        let used = self.store.get().time_zone.clone();
        let mut list = zones::of_country(all, code);
        list.sort_by_cached_key(|z| matte_i18n::sort_key(&z.city()));
        for z in list {
            let r = rows.push(RowId::Zone(Some(z.id.clone())), z.city(), "");
            r.kind = kind::ACTION;
            r.description = z.comment.as_str().into();
            if used.as_ref() == Some(&z.id) {
                r.value = tr!("In use").into();
                r.tone = tone::SUCCESS;
            }
        }
        rows.finish()
    }

    /// Country `code` chosen: saved, with its time zone when it has one
    /// (else its zones open to choose the city) and, in setup, the
    /// keyboard layout sold there.
    pub(super) fn country_chosen(&mut self, code: String) -> std::io::Result<()> {
        let all = self.zones.get_or_init(zones::list);
        let zones: Vec<String> = zones::of_country(all, &code)
            .iter()
            .map(|z| z.id.clone())
            .collect();
        let s = self.store.get();
        let language = matte_i18n::resolve(s.language.as_deref());
        let layout = self
            .setup
            .and_then(|_| KeyboardLayout::for_place(&code, language));
        // Its only zone; with several, the one in use if it is there.
        let zone = match zones.as_slice() {
            [one] => Some(one.clone()),
            _ => s.time_zone.clone().filter(|z| zones.contains(z)),
        };
        let several = zones.len() > 1;
        let country = code.clone();
        let zone_now = zone.clone();
        self.store.update(move |s| {
            s.country = Some(country.clone());
            if let Some(z) = &zone_now {
                s.time_zone = Some(z.clone());
            }
            if let Some(l) = layout {
                s.keyboard_layout = l;
            }
        })?;
        if several {
            // The city, on a page of its own (on the one in use, if any).
            self.open_system_page(SystemPage::Country(code));
            Ok(())
        } else {
            while self.nav.sub_depth() > 0 {
                self.nav.close_sub_page();
            }
            self.setup_answered();
            Ok(())
        }
    }

    /// System > Advanced: what hardly anyone needs to change.
    pub(super) fn advanced_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let chosen = self.store.get().time_server.clone();
        let clock = self.net.as_ref().and_then(|n| n.clock.clone());
        let r = rows.push(
            RowId::TimeServer,
            tr!("Time server"),
            chosen.clone().unwrap_or_else(|| tr!("Auto")),
        );
        r.header = tr!("CLOCK").into();
        let which = match chosen {
            Some(_) => tr!("The only one asked for the time."),
            None => tr!("The router's if it gives one, else public ones."),
        };
        let result = match clock {
            Some(ClockStatus { error: Some(e), .. }) => {
                tr!(" The last try didn't work{}.", matte_settings::why(e))
            }
            Some(ClockStatus {
                server: Some(s), ..
            }) => tr!(" Set by {}.", s),
            Some(_) => tr!(" Not answered yet."),
            None => String::new(),
        };
        r.description = format!("{which}{result}").into();
        rows.finish()
    }

    /// Settings > Apps: the apps installed, then the system's, each with
    /// where it comes from and what it opens.
    pub(crate) fn app_rows(&self, ui: &SettingsWindow) -> (Vec<SettingRow>, Vec<RowId>) {
        use matte_app::AppSource;
        let mut rows = Rows::default();
        if self.apps.is_empty() {
            let r = rows.info(tr!("No apps"), "");
            r.description = tr!("The system hasn't listed any app yet.").into();
            return rows.finish();
        }
        // What the viewer installed first, sandboxed then the old
        // packages (/data/apps), only those marked; then what comes with
        // Matte, which its header already says.
        let origin = |source: AppSource| match source {
            AppSource::Installed => Some(tr!("Installed")),
            AppSource::System | AppSource::Sandboxed => None,
        };
        for (header, sources) in [
            (
                tr!("INSTALLED APPS"),
                &[AppSource::Sandboxed, AppSource::Installed][..],
            ),
            (tr!("SYSTEM APPS"), &[AppSource::System][..]),
        ] {
            let list: Vec<&matte_app::AppInfo> = sources
                .iter()
                .flat_map(|s| self.apps.iter().filter(move |a| a.source == *s))
                .collect();
            if list.is_empty() {
                if sources[0] != AppSource::System {
                    let r = rows.info(tr!("None installed"), "");
                    r.header = header.into();
                    r.description = tr!("The apps you install from the App Store show here.").into();
                }
                continue;
            }
            for (n, a) in list.iter().enumerate() {
                let r = match &a.error {
                    Some(e) => {
                        let r = rows.info(&a.name, tr!("Not loaded"));
                        r.tone = tone::DANGER;
                        r.description = format!(
                            "{}. {}",
                            matte_settings::reason_or(e, "Couldn't load this app"),
                            a.dir
                        )
                        .into();
                        r
                    }
                    None => {
                        let r = rows.push(
                            RowId::App(a.id.clone()),
                            &a.name,
                            tr!("Version {}", a.version),
                        );
                        // The rest is on its page.
                        r.description = match origin(a.source) {
                            Some(o) => format!("{o} · {}", a.id),
                            None => a.id.clone(),
                        }
                        .into();
                        match self.app_icon(a.icon.as_deref(), crate::app_page::ROW_ICON) {
                            Some(p) => {
                                r.has_picture = true;
                                r.picture = p;
                            }
                            None => r.icon = icon("grid", ui),
                        }
                        r
                    }
                };
                if n == 0 {
                    r.header = header.clone().into();
                }
            }
        }
        rows.finish()
    }

    /// Diagnostics, after what the devices report: init's services, each
    /// restartable.
    pub(super) fn service_rows(&self, rows: &mut Rows) {
        match &self.init_services {
            Some(list) => {
                for svc in list {
                    let (value, t) = match (svc.running, svc.restarts) {
                        (true, 0) => (tr!("Running"), tone::SUCCESS),
                        (true, r) => (tr!("Running · restarted {}×", r), tone::WARNING),
                        (false, _) => (tr!("Stopped"), tone::DANGER),
                    };
                    let r = rows.push(RowId::RestartService(svc.name.clone()), &svc.name, value);
                    r.tone = t;
                    r.description = tr!("OK restarts this service.").into();
                }
            }
            None => {
                rows.info(tr!("Services"), tr!("init isn't reachable"));
            }
        }
    }

    /// Diagnostics > Debug bridge (decision 0065), where bridged runs
    /// (development builds): the switch, the address to type on the
    /// computer, the shells open, the computers allowed always.
    pub(super) fn bridge_rows(&self, rows: &mut Rows) {
        let Some(b) = &self.bridge else {
            return;
        };
        let on = self.store.get().debug_bridge;
        let ip = self.bridge_ip();
        // What to type: the port only if it isn't the usual one.
        let typed = ip.as_ref().map(|ip| {
            if b.port == matte_settings::DEFAULT_DEBUG_BRIDGE_PORT {
                ip.clone()
            } else {
                format!("{ip}:{}", b.port)
            }
        });
        let r = rows.push(RowId::DebugBridge, tr!("Debug bridge"), "");
        r.kind = kind::SWITCH;
        r.on = on;
        r.description = match (&b.error, b.listening, &typed) {
            (Some(e), _, _) if on => {
                r.tone = tone::DANGER;
                e.clone()
            }
            (_, true, Some(a)) => tr!("On a computer: matte-bridge connect {}", a),
            (_, true, None) => tr!("Connect this box to a network first."),
            _ => tr!("A root shell for a computer on this network, once you allow it here."),
        }
        .into();
        if b.listening {
            let r = rows.info(
                tr!("Address"),
                ip.as_ref()
                    .map_or_else(|| tr!("No network"), |ip| format!("{ip}:{}", b.port)),
            );
            r.description = tr!("This box's key: {}.", b.fingerprint).into();
        }
        for s in &b.sessions {
            let r = rows.info(&s.name, tr!("Connected"));
            r.tone = tone::SUCCESS;
            r.description = tr!("{} · connected {}", s.address, ago(s.since)).into();
        }
        let mut computers = b.computers.clone();
        computers.sort_by_key(|c| std::cmp::Reverse(c.last_seen));
        for (i, c) in computers.iter().enumerate() {
            let r = rows.push(
                RowId::BridgeForget(c.fingerprint.clone()),
                &c.name,
                tr!("Always allowed"),
            );
            if i == 0 {
                r.header = tr!("COMPUTERS ALWAYS ALLOWED").into();
            }
            r.description = tr!("Last connected {}. OK forgets it.", ago(c.last_seen)).into();
        }
    }

    /// The box's address for the computer: its first connected link's
    /// IPv4 address.
    fn bridge_ip(&self) -> Option<String> {
        let ip = self
            .net
            .as_ref()?
            .interfaces
            .iter()
            .filter(|i| i.state == LinkState::Connected)
            .find_map(|i| i.ipv4.as_ref())?
            .address
            .clone();
        Some(ip)
    }

    /// Remotes & devices, after Bluetooth: every input device read with
    /// the profile it uses, the profiles, and the keyboard layout.
    pub(super) fn input_rows(&self, rows: &mut Rows) {
        self.input_device_rows(rows);
        self.input_map_rows(rows);
    }

    /// Every remote, keyboard and controller read, and the TV's remote.
    pub(super) fn input_device_rows(&self, rows: &mut Rows) {
        use matte_input::{Bus, DeviceKind};

        let cec = self.cec.as_ref().and_then(|c| c.adapter.as_ref());
        match &self.input_devices {
            None => {
                let r = rows.info(tr!("Desktop window"), tr!("Keyboard · host layout"));
                r.header = tr!("DEVICES").into();
                r.description =
                    tr!("Keys come from the window, typed in the computer's own layout.").into();
            }
            Some(devices) if devices.is_empty() && cec.is_none() => {
                let r = rows.info(tr!("No devices"), "");
                r.header = tr!("DEVICES").into();
                r.description = tr!("Plug one in, or pair one above.").into();
            }
            Some(devices) => {
                let mut header = Some(tr!("DEVICES"));
                for d in devices {
                    let layout = self.store.get().keyboard_layout_of(Some(&d.key));
                    let profile = match d.kind {
                        DeviceKind::Keyboard => layout.label().to_string(),
                        DeviceKind::Gamepad => tr!("Controller buttons"),
                        DeviceKind::Remote => tr!("Remote buttons"),
                    };
                    let bus = match d.bus {
                        Bus::Usb => "USB".into(),
                        Bus::Bluetooth => "Bluetooth".into(),
                        Bus::BuiltIn => tr!("Built in"),
                        Bus::Virtual => tr!("Virtual"),
                        Bus::Other => tr!("Other connection"),
                    };
                    let kind = match d.kind {
                        DeviceKind::Keyboard => tr!("Keyboard"),
                        DeviceKind::Gamepad => tr!("Game controller"),
                        DeviceKind::Remote => tr!("Remote"),
                    };
                    // A keyboard: OK picks its own layout (issue #93).
                    let r = if d.kind == DeviceKind::Keyboard {
                        rows.push(
                            RowId::Choice(ChoiceKind::KeyboardLayoutOf(d.key.clone())),
                            &d.name,
                            profile,
                        )
                    } else {
                        rows.info(&d.name, profile)
                    };
                    if let Some(h) = header.take() {
                        r.header = h.into();
                    }
                    r.description = format!("{kind} · {bus}").into();
                }
                if let Some(adapter) = cec {
                    let r = rows.info(tr!("TV remote"), tr!("Remote over HDMI-CEC"));
                    if let Some(h) = header.take() {
                        r.header = h.into();
                    }
                    r.description = tr!("Keys the TV forwards, through {}.", adapter).into();
                }
            }
        }
    }

    /// The language, and the keyboard layout that goes with it when it
    /// isn't the one chosen.
    pub(super) fn language_rows(&self, rows: &mut Rows) {
        let s = self.store.get();
        let language = matte_i18n::resolve(s.language.as_deref());
        let r = rows.push(
            RowId::Choice(ChoiceKind::Language),
            tr!("Language"),
            matte_i18n::endonym(language),
        );
        r.header = tr!("LANGUAGE").into();
        let suggested = match &s.country {
            Some(c) => KeyboardLayout::for_place(c, language),
            None => KeyboardLayout::for_language(language),
        }
        .filter(|l| *l != s.keyboard_layout);
        if let Some(layout) = suggested {
            let r = rows.push(
                RowId::KeyboardForLanguage(layout),
                tr!("Use the {} keyboard layout", layout.label()),
                "",
            );
            r.kind = kind::ACTION;
            r.description = tr!(
                "For keyboards without their own. Now: {}.",
                s.keyboard_layout.label()
            )
            .into();
        }
    }

    /// What their buttons do, and the keyboard layout.
    pub(super) fn input_map_rows(&self, rows: &mut Rows) {
        let layout = self.keyboard_layout().label();
        let r = rows.info(tr!("Remotes"), tr!("Remote buttons"));
        r.header = tr!("BUTTONS").into();
        r.description = tr!("From policy/keymaps/evdev.toml.").into();
        let r = rows.info(tr!("Game controllers"), tr!("Controller buttons"));
        r.description = tr!("From policy/keymaps/gamepad.toml.").into();

        let r = rows.push(
            RowId::Choice(ChoiceKind::KeyboardLayout),
            tr!("Keyboard layout"),
            layout,
        );
        r.header = tr!("KEYBOARD").into();
        r.description = tr!("For keyboards without their own, chosen under Devices.").into();
    }
}

/// One line under System > Version.
fn update_summary(u: &matte_api::update::Status) -> String {
    use matte_api::update::State;
    match (u.state, &u.available) {
        (State::Ready, Some(v)) => tr!("Matte {} is ready: restart to update.", v),
        (State::Downloading, Some(v)) => tr!("Downloading Matte {}.", v),
        _ if u.rolled_back.is_some() => tr!("The last update didn't start."),
        _ => String::new(),
    }
}

/// "5 min ago", "3 h ago", "2 days ago".
fn ago(t: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(t);
    let s = (now - t).max(0);
    match s {
        0..=59 => tr!("just now"),
        60..=3599 => tr!("{} min ago", s / 60),
        3600..=86399 => tr!("{} h ago", s / 3600),
        _ => tr!("{} days ago", s / 86400),
    }
}
