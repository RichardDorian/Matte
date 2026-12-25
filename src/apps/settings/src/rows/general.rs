//! The General page and its pages: language & region, keyboard, date &
//! time, power & TV, privacy.

use super::*;

impl Settings {
    /// General: a row for each of its pages, with what is set there.
    pub(crate) fn general_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let s = self.store.get();
        let mut rows = Rows::default();

        let language = matte_i18n::endonym(matte_i18n::resolve(s.language.as_deref()));
        let r = rows.push(
            RowId::Page(Page::LanguageRegion),
            tr!("Language & region"),
            language,
        );
        r.description = match &s.country {
            Some(c) => self.country_name(c),
            None => tr!("Your country: it sets the time zone."),
        }
        .into();

        let r = rows.push(
            RowId::Page(Page::Keyboard),
            tr!("Keyboard"),
            self.keyboard_layout().label(),
        );
        r.description = tr!("The layout of keyboards without their own.").into();

        let zone = s.time_zone.clone();
        let r = rows.push(
            RowId::Page(Page::DateTime),
            tr!("Date & time"),
            zone.as_deref().map_or("UTC".into(), zones::city),
        );
        if zone.is_none() {
            r.description = tr!("Choose yours for the right time here.").into();
        }

        let r = rows.push(
            RowId::Page(Page::PowerTv),
            tr!("Power & TV"),
            s.power_button.label(),
        );
        r.description = tr!("The power button, the screen saver, and what the TV does.").into();

        let online = s.music_lookup_online || s.lyrics_lookup_online;
        let r = rows.push(
            RowId::Page(Page::Privacy),
            tr!("Privacy"),
            if online { tr!("On") } else { tr!("Off") },
        );
        r.description = tr!("What is looked up on the internet about your music.").into();
        rows.finish()
    }

    /// General > Language & region: the language, then where the box is.
    pub(crate) fn language_region_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        self.language_rows(&mut rows);
        let country = self.store.get().country.clone();
        let r = rows.push(
            RowId::Page(Page::Countries),
            tr!("Location"),
            country.as_deref().map(|c| self.country_name(c)).unwrap_or_default(),
        );
        r.header = tr!("REGION").into();
        r.description = tr!("Your country: it sets the time zone.").into();
        rows.finish()
    }

    /// General > Keyboard: the layout of keyboards without their own,
    /// then each keyboard plugged in with its own (issue #93).
    pub(crate) fn keyboard_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let s = self.store.get();
        let mut rows = Rows::default();
        let r = rows.push(
            RowId::Choice(ChoiceKind::KeyboardLayout),
            tr!("Keyboard layout"),
            self.keyboard_layout().label(),
        );
        r.description = tr!("For keyboards without their own, chosen below.").into();
        let keyboards = self
            .input_devices
            .iter()
            .flatten()
            .filter(|d| d.kind == matte_input::DeviceKind::Keyboard);
        for (i, d) in keyboards.enumerate() {
            let r = rows.push(
                RowId::Choice(ChoiceKind::KeyboardLayoutOf(d.key.clone())),
                &d.name,
                s.keyboard_layout_of(Some(&d.key)).label(),
            );
            if i == 0 {
                r.header = tr!("KEYBOARDS").into();
            }
        }
        rows.finish()
    }

    /// General > Date & time: the time zone and how the clock is set.
    pub(crate) fn date_time_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let zone = self.store.get().time_zone.clone();
        let r = rows.push(
            RowId::Page(Page::Zones),
            tr!("Time zone"),
            zone.as_deref().map_or("UTC".into(), zones::city),
        );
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
        // Last: nobody needs it every day.
        let r = rows.push(RowId::Page(Page::ClockAdvanced), tr!("Advanced"), "");
        r.header = tr!("MORE").into();
        r.description = tr!("Time server").into();
        rows.finish()
    }

    /// General > Date & time > Advanced: the time server.
    pub(crate) fn clock_advanced_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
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

    /// General > Power & TV: the power button, the screen saver and sleep, then
    /// what the TV and the box do to each other over HDMI-CEC.
    pub(crate) fn power_tv_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let s = self.store.get();
        let mut rows = Rows::default();
        rows.push(
            RowId::Choice(ChoiceKind::PowerButton),
            tr!("Power button"),
            s.power_button.label(),
        )
        .header = tr!("POWER").into();
        let saver = match s.screen_saver_minutes {
            0 => tr!("Never"),
            minutes => tr!("After {} min", minutes),
        };
        rows.push(
            RowId::Choice(ChoiceKind::ScreenSaver),
            tr!("Screen saver"),
            saver,
        );
        let sleep = match (s.sleep_after_minutes, s.screen_saver_minutes) {
            (0, _) => tr!("Never"),
            (minutes, 0) => tr!("After {} min", minutes),
            (minutes, _) => tr!("{} min after the screen saver", minutes),
        };
        rows.push(RowId::Choice(ChoiceKind::SleepAfter), tr!("Sleep"), sleep);
        let r = rows.push(RowId::Restart, tr!("Restart"), "");
        r.kind = kind::ACTION;
        let r = rows.push(RowId::Poweroff, tr!("Power off"), "");
        r.kind = kind::ACTION;
        r.tone = tone::DANGER;

        let r = rows.push(RowId::FollowTvStandby, tr!("Sleep when the TV turns off"), "");
        r.header = "TV".into();
        r.kind = kind::SWITCH;
        r.on = s.cec_follow_tv_standby;
        r.description = tr!("When the TV goes to standby, the box goes to sleep too.").into();
        let r = rows.push(RowId::TakeOverInput, tr!("Wake switches TV input"), "");
        r.kind = kind::SWITCH;
        r.on = s.cec_take_over_input;
        r.description = tr!("When the box wakes, also switch the TV to this input.").into();
        let r = rows.info(
            "HDMI-CEC",
            match &self.cec {
                Some(CecStatus {
                    adapter: Some(a),
                    physical_address,
                    ..
                }) => format!(
                    "{a} · {}",
                    physical_address
                        .clone()
                        .unwrap_or_else(|| "no address".into())
                ),
                Some(_) => tr!("No CEC adapter"),
                None => tr!("Service not running"),
            },
        );
        r.description = tr!("The link that lets the TV's remote and power reach the box.").into();
        rows.finish()
    }

    /// General > Privacy: what may be looked up on the internet (decision
    /// 0061). Off by default.
    pub(crate) fn privacy_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let s = self.store.get();
        let mut rows = Rows::default();
        let r = rows.push(RowId::MusicLookup, tr!("Look up music info online"), "");
        r.header = tr!("MUSIC").into();
        r.kind = kind::SWITCH;
        r.on = s.music_lookup_online;
        r.description = tr!("Names and covers that a file or a CD doesn't have, from musicbrainz.org and coverartarchive.org. They are sent what is known of it: title and artist, or the CD's identifier. Off: nothing is sent.").into();
        let r = rows.push(RowId::LyricsLookup, tr!("Look up lyrics online"), "");
        r.kind = kind::SWITCH;
        r.on = s.lyrics_lookup_online;
        r.description = tr!("Lyrics that a file doesn't have, from lrclib.net. It is sent the title, artist, album and length. Off: nothing is sent.").into();
        rows.finish()
    }
}
