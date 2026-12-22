//! The Sound page, its devices and their pages.

use super::*;

impl Settings {
    /// The paired device whose page is open, while it is.
    pub(crate) fn bt_page_device(&self) -> Option<String> {
        match self.page() {
            Some(Page::BtDevice(address)) => Some(address),
            _ => None,
        }
    }

    /// The audio device whose page is open, while it is.
    pub(crate) fn sub_page_device(&self) -> Option<String> {
        match self.page() {
            Some(Page::AudioDevice(id) | Page::AudioAdvanced(id)) => Some(id),
            _ => None,
        }
    }

    /// Focus on audio device `id`'s row, wherever it is now (it moves to
    /// Disabled devices when disabled, and back when used again); on
    /// Audio devices, Disabled devices if it went there.
    pub(crate) fn focus_device_row(&mut self, id: &str) {
        let ids = self.build_rows(self.nav.settings_cat).2;
        let row = ids
            .iter()
            .position(|x| matches!(x, RowId::AudioDevice(d) if d == id))
            .or_else(|| ids.iter().position(|x| *x == RowId::Page(Page::DisabledDevices)));
        if let Some(i) = row {
            self.nav.settings_row = i;
        }
    }

    /// Every audio device the box knows (`outputs::device_list`).
    pub(crate) fn audio_device_list(&self) -> Vec<(String, String, Option<&AudioOutput>)> {
        matte_settings::outputs::device_list(self.store.get(), self.audio.as_ref())
    }

    /// Make device `index` of `audio_device_list()` the audio output
    /// (`None`: Auto).
    /// A Bluetooth device that isn't connected is connected too: sound goes
    /// to it as soon as it is.
    pub(crate) fn set_audio_output(&mut self, index: Option<usize>) -> std::io::Result<()> {
        // (id, name, connected)
        let dev = index.and_then(|i| {
            self.audio_device_list()
                .get(i)
                .map(|d| (d.0.clone(), d.1.clone(), d.2.is_some()))
        });
        if let Some((id, name, false)) = &dev {
            if let (Some(Ok(())), Some(address)) = (
                self.bt_audio_connectable(id),
                matte_settings::outputs::bt_address(id),
            ) {
                self.bt_request(BtRequest::Connect {
                    address: address.to_string(),
                });
                self.flash(tr!("Connecting to {}…", name), 1);
            }
        }
        let id = dev.map(|d| d.0);
        self.store.update(move |s| s.audio_output = id.clone())
    }

    /// The name audio device `id` gives itself: what it reports while
    /// connected, else what it last reported.
    pub(crate) fn audio_reported_name(&self, id: &str) -> String {
        match self
            .audio
            .as_ref()
            .and_then(|a| a.outputs.iter().find(|o| o.id == id))
        {
            Some(o) => o.name.clone(),
            None => self.store.get().audio_device(id).name,
        }
    }

    /// Change the open device's settings.
    pub(crate) fn update_audio_device(
        &mut self,
        f: impl Fn(&mut matte_settings::AudioDevice) + Send + 'static,
    ) -> std::io::Result<()> {
        let Some(id) = self.sub_page_device() else {
            return Ok(());
        };
        self.store.update(move |s| {
            let mut d = s.audio_device(&id);
            f(&mut d);
            s.audio_devices.insert(id.clone(), d);
        })
    }

    /// Sound: where it goes, and the way to every device.
    pub(crate) fn sound_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let s = self.store.get();
        let list = self.audio_device_list();
        let disabled = matte_settings::outputs::disabled_list(s, self.audio.as_ref());
        let active = self.audio.as_ref().and_then(|a| a.active.clone());
        let mut rows = Rows::default();
        if list.is_empty() {
            rows.info(tr!("No audio device"), "").description = if disabled.is_empty() {
                tr!("Connect a TV, receiver, headset or DAC.")
            } else {
                tr!("All of them are disabled.")
            }
            .into();
        } else {
            let name_of = |id: &str| list.iter().find(|d| d.0 == id).map(|d| d.1.clone());
            let value = match (&s.audio_output, &active) {
                (None, Some(a)) => tr!("Auto · {}", name_of(a).unwrap_or_default()),
                (None, None) => tr!("Auto"),
                (Some(p), a) if a.as_ref() == Some(p) => name_of(p).unwrap_or_default(),
                (Some(p), _) => tr!("{} (not connected)", name_of(p).unwrap_or_else(|| "A device".into())),
            };
            rows.push(
                RowId::Choice(ChoiceKind::AudioOutput),
                tr!("Audio output"),
                value,
            )
            .description = tr!("Where sound goes. Auto: the device plugged in last.").into();
        }
        let r = rows.push(
            RowId::Page(Page::AudioDevices),
            tr!("Audio devices"),
            (list.len() + disabled.len()).to_string(),
        );
        r.header = tr!("DEVICES").into();
        r.description = tr!("Each one's surround sound, delay, formats and name.").into();
        rows.finish()
    }

    /// Sound > Audio devices: each one, then the ones disabled.
    pub(crate) fn audio_devices_rows(&self, ui: &SettingsWindow) -> (Vec<SettingRow>, Vec<RowId>) {
        let s = self.store.get();
        let list = self.audio_device_list();
        let disabled = matte_settings::outputs::disabled_list(s, self.audio.as_ref());
        let active = self.audio.as_ref().and_then(|a| a.active.clone());
        let mut rows = Rows::default();
        if list.is_empty() {
            rows.info(tr!("No audio device"), "").description = if disabled.is_empty() {
                tr!("Connect a TV, receiver, headset or DAC.")
            } else {
                tr!("All of them are disabled.")
            }
            .into();
        }
        for d in &list {
            let status = match d.2 {
                Some(_) if active.as_ref() == Some(&d.0) => tr!("In use"),
                Some(_) => tr!("Connected"),
                None => tr!("Not connected"),
            };
            self.sound_device_row(&mut rows, d, &status, ui);
        }
        if !disabled.is_empty() {
            let r = rows.push(
                RowId::Page(Page::DisabledDevices),
                tr!("Disabled devices"),
                disabled.len().to_string(),
            );
            r.header = " ".into();
            r.description = tr!("Devices you disabled. Open one to use it again.").into();
        }
        rows.finish()
    }

    /// Sound > Audio devices > Disabled devices.
    pub(crate) fn disabled_rows(&self, ui: &SettingsWindow) -> (Vec<SettingRow>, Vec<RowId>) {
        let disabled =
            matte_settings::outputs::disabled_list(self.store.get(), self.audio.as_ref());
        let mut rows = Rows::default();
        if disabled.is_empty() {
            rows.info(tr!("No disabled device"), "").description =
                tr!("Every device is in use again.").into();
        }
        for d in &disabled {
            self.sound_device_row(
                &mut rows,
                d,
                &if d.2.is_some() {
                    tr!("Connected")
                } else {
                    tr!("Not connected")
                },
                ui,
            );
        }
        rows.finish()
    }

    /// A device on the Sound page: its name, `status` and what its
    /// settings make of it.
    pub(super) fn sound_device_row<'r>(
        &self,
        rows: &'r mut Rows,
        d: &matte_settings::outputs::Device,
        status: &str,
        ui: &SettingsWindow,
    ) -> &'r mut SettingRow {
        let (id, name, out) = d;
        let dev = self.store.get().audio_device(id);
        let mut summary = vec![dev.surround.label().to_string()];
        // From the saved settings, so a change shows at once (audiod
        // reports it on its next scan).
        if let Some(o) = out.filter(|_| dev.surround == SurroundMode::Auto) {
            let on: Vec<&str> = o
                .supported_passthrough
                .iter()
                .filter(|f| !dev.passthrough_off.contains(f))
                .map(|f| matte_settings::labels::passthrough_short(f))
                .collect();
            if !on.is_empty() {
                summary.push(tr!("passes through {}", on.join(", ")));
            }
        }
        if dev.pcm_rate != 0 {
            summary.push(matte_settings::labels::rate(dev.pcm_rate));
        }
        if dev.pcm_bits != 0 {
            summary.push(pcm_bits_label(dev.pcm_bits));
        }
        if dev.pcm_channels != 0 && dev.surround != SurroundMode::Stereo {
            summary.push(tr!("up to {}", matte_settings::labels::channels(dev.pcm_channels)));
        }
        if dev.delay_ms != 0 {
            summary.push(tr!("delay {}", delay_label(dev.delay_ms)));
        }
        let r = rows.push(RowId::AudioDevice(id.clone()), name, status);
        r.icon = icon(
            if id.starts_with("hdmi:") {
                "tv"
            } else {
                "volume"
            },
            ui,
        );
        r.description = summary.join(" · ").into();
        r
    }

    /// The codec Auto picks among `codecs` (bluetooth.toml's order).
    pub(crate) fn bt_auto_codec(&self, codecs: &[String]) -> Option<String> {
        let policy = matte_policy::BluetoothPolicy::load().ok()?;
        policy.auto_codec(codecs).cloned()
    }

    /// One device's own settings page.
    pub(crate) fn audio_device_rows(&self, id: &str) -> (Vec<SettingRow>, Vec<RowId>) {
        let s = self.store.get();
        let dev = s.audio_device(id);
        let out = self
            .audio
            .as_ref()
            .and_then(|a| a.outputs.iter().find(|o| o.id == id));
        let in_use = self
            .audio
            .as_ref()
            .is_some_and(|a| a.active.as_deref() == Some(id));
        let mut rows = Rows::default();

        // The device's id says how it is connected (audiod's prefixes).
        let connection = match id.split(':').next() {
            Some("hdmi") => "HDMI".into(),
            Some("analog") => tr!("Analog"),
            Some("bt") => "Bluetooth".into(),
            _ => "USB".into(),
        };
        let value = match (out, in_use) {
            (Some(_), true) => tr!("{} · in use", connection),
            (Some(_), false) => tr!("{} · connected", connection),
            (None, _) => tr!("Not connected"),
        };
        rows.info(tr!("Connection"), value).description = match out {
            Some(o) => tr!("Takes up to {} channels of PCM.", o.device_max_channels),
            None => tr!("These settings apply when it's plugged in again."),
        }
        .into();
        let reported = self.audio_reported_name(id);
        let r = rows.push(RowId::DeviceRename, tr!("Name"), s.audio_name(id, &reported));
        r.description = match &dev.display_name {
            Some(_) => tr!("Its own name: {}", reported),
            None => tr!("Give it a name of your own."),
        }
        .into();

        // Bluetooth: how sound gets there (decision 0021).
        let bt = out.filter(|o| o.kind == OutputKind::Bluetooth && !o.codecs.is_empty());
        if let Some(o) = bt {
            let now = o.codec.clone().unwrap_or_default();
            let chosen = dev
                .codec
                .as_ref()
                .filter(|c| o.codecs.iter().any(|x| x.eq_ignore_ascii_case(c)));
            let value = match chosen {
                Some(c) => c.clone(),
                None => tr!("Auto · {}", now),
            };
            let r = rows.push(RowId::Choice(ChoiceKind::Codec), tr!("Codec"), value);
            r.header = tr!("SOUND").into();
            r.description =
                tr!("In use: {}. This device takes {}.", now, o.codecs.join(", ")).into();
        }
        let r = rows.push(
            RowId::Choice(ChoiceKind::Surround),
            tr!("Surround sound"),
            dev.surround.label(),
        );
        if bt.is_none() {
            r.header = tr!("SOUND").into();
        }
        r.description = surround_description(dev.surround).into();

        rows.push(
            RowId::Choice(ChoiceKind::AudioDelay),
            tr!("Audio delay"),
            delay_label(dev.delay_ms),
        )
        .description = tr!("Sound later (+) or earlier (−), for lip sync.").into();

        let r = rows.push(RowId::Page(Page::AudioAdvanced(id.into())), tr!("Advanced"), "");
        r.header = tr!("MORE").into();
        r.description = tr!("Passthrough, and the PCM sent: sample rate, bit depth, channels").into();

        let r = if dev.disabled {
            let r = rows.push(RowId::DeviceEnabled, tr!("Use this device again"), "");
            r.description = tr!("Disabled: never used, hidden elsewhere.").into();
            r
        } else {
            let r = rows.push(RowId::DeviceEnabled, tr!("Disable this device"), "");
            r.tone = tone::DANGER;
            r.description = tr!("Never used, hidden elsewhere.").into();
            r
        };
        r.header = " ".into();
        r.kind = kind::ACTION;
        let r = rows.push(RowId::DeviceForget, tr!("Forget this device"), "");
        r.kind = kind::ACTION;
        r.tone = tone::DANGER;
        r.description = tr!("Back to defaults next time it's plugged in.").into();
        rows.finish()
    }

    /// An audio device > Advanced: what it gets, decoded here or passed
    /// through.
    pub(crate) fn audio_advanced_rows(&self, id: &str) -> (Vec<SettingRow>, Vec<RowId>) {
        let dev = self.store.get().audio_device(id);
        let out = self
            .audio
            .as_ref()
            .and_then(|a| a.outputs.iter().find(|o| o.id == id));
        let mut rows = Rows::default();
        // PCM, for a device that gets decoded sound only: what it gets.
        // From the saved settings, so a change shows at once.
        if let Some(o) = out {
            let passes = dev.surround == SurroundMode::Auto
                && o.supported_passthrough
                    .iter()
                    .any(|f| !dev.passthrough_off.contains(f));
            if !passes {
                Self::pcm_rows(&mut rows, &dev, o);
            }
        }
        Self::passthrough_rows(&mut rows, &dev, out);
        rows.finish()
    }

    /// A device's passthrough formats, each switched on or off (decoded
    /// here); or why there are none.
    fn passthrough_rows(
        rows: &mut Rows,
        dev: &matte_settings::AudioDevice,
        out: Option<&AudioOutput>,
    ) {
        match out {
            Some(o) if !o.supported_passthrough.is_empty() => {
                for (i, f) in o.supported_passthrough.iter().enumerate() {
                    let r = rows.push(
                        RowId::DevicePassthrough(f.clone()),
                        matte_settings::labels::passthrough_full(f),
                        "",
                    );
                    if i == 0 {
                        r.header = tr!("PASSTHROUGH").into();
                    }
                    r.kind = kind::SWITCH;
                    r.on = dev.surround == SurroundMode::Auto && !dev.passthrough_off.contains(f);
                    // What on/off means is said once, by the section's first row.
                    r.description = if dev.surround != SurroundMode::Auto {
                        tr!("Off while Surround sound is {}.", dev.surround.label()).into()
                    } else if i == 0 {
                        tr!("On: sent untouched for the device to decode. Off: decoded here.").into()
                    } else {
                        "".into()
                    };
                }
            }
            Some(_) => {
                let r = rows.info(tr!("Passthrough"), tr!("None"));
                r.header = tr!("PASSTHROUGH").into();
                r.description = tr!("Everything is decoded here.").into();
            }
            None => {
                let r = rows.info(tr!("Passthrough"), tr!("Shown when connected"));
                r.header = tr!("PASSTHROUGH").into();
                r.description = tr!("The formats come from the device itself.").into();
            }
        }
    }

    /// Sample rate, bit depth and channels of a device's PCM. A setting the
    /// device offers one value for is shown, not offered.
    pub(super) fn pcm_rows(rows: &mut Rows, dev: &matte_settings::AudioDevice, o: &AudioOutput) {
        let only = |v: &[u32]| (v.len() <= 1).then(|| v.first().copied()).flatten();
        let only_one = tr!("The only one this device takes.");

        let rate = pcm_effective(dev.pcm_rate, &o.pcm_rates);
        let r = match only(&o.pcm_rates) {
            Some(r) => {
                let row = rows.info(tr!("Sample rate"), matte_settings::labels::rate(r));
                row.description = only_one.clone().into();
                row
            }
            None => {
                let row = rows.push(
                    RowId::Choice(ChoiceKind::PcmRate),
                    tr!("Sample rate"),
                    pcm_rate_label(rate),
                );
                row.description = pcm_rate_description(rate).into();
                row
            }
        };
        r.header = "PCM".into();

        let bits = pcm_effective(dev.pcm_bits, &o.pcm_bits);
        match only(&o.pcm_bits) {
            Some(b) => rows.info(tr!("Bit depth"), pcm_bits_label(b)).description = only_one.clone().into(),
            None => {
                rows.push(
                    RowId::Choice(ChoiceKind::PcmBits),
                    tr!("Bit depth"),
                    pcm_bits_label(bits),
                )
                .description = pcm_bits_description(bits).into()
            }
        }

        let channels = pcm_effective(dev.pcm_channels, &o.pcm_channels);
        let max = o.pcm_channels.last().copied().unwrap_or(2);
        if dev.surround == SurroundMode::Stereo {
            rows.info(tr!("Channels"), tr!("Stereo")).description = tr!("Set by Surround sound.").into();
        } else if o.pcm_channels.len() <= 1 {
            rows.info(tr!("Channels"), matte_settings::labels::channels(max))
                .description = only_one.clone().into();
        } else {
            rows.push(
                RowId::Choice(ChoiceKind::PcmChannels),
                tr!("Channels"),
                pcm_channels_label(channels),
            )
            .description = match channels {
                0 => tr!("As many as the content has, up to {}.", matte_settings::labels::channels(max)),
                c => tr!("Up to {}: content with more channels is mixed down.", matte_settings::labels::channels(c)),
            }
            .into();
        }
    }
}
