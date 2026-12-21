//! What activating a row does.

use super::*;

impl Settings {
    /// OK on row `row` of the page shown.
    pub(crate) fn activate_row(&mut self, row: usize) {
        if self.nav.settings_cat == CAT_SEARCH {
            return self.open_search_result(row);
        }
        let Some(id) = self.rows.get(row).cloned() else {
            return;
        };
        let res = match id {
            RowId::Info => Ok(()),
            RowId::Choice(kind) => {
                self.open_choice(kind);
                Ok(())
            }
            RowId::AudioDevice(id) => {
                self.audio_page = Some(id.clone());
                self.nav.open_sub_page();
                Ok(())
            }
            RowId::DevicePassthrough(fmt) => self.toggle_passthrough(fmt),
            RowId::DeviceEnabled => self.toggle_audio_device_enabled(),
            RowId::DisabledDevices => {
                self.disabled_page = true;
                self.nav.open_sub_page();
                Ok(())
            }
            RowId::DeviceRename => self.rename_audio_device(),
            RowId::DeviceForget => self.forget_audio_device(),
            // btd applies it at its next poll (within a second).
            RowId::BtAutoConnect => self.toggle_bt_auto_connect(),
            RowId::BtProfile(p) => self.toggle_bt_profile(p),
            RowId::BtConnect => {
                let Some(address) = self.bt_page_device() else {
                    return;
                };
                self.bt_request(BtRequest::Connect { address });
                Ok(())
            }
            RowId::BtDisconnect => {
                let Some(address) = self.bt_page_device() else {
                    return;
                };
                self.bt_request(BtRequest::Disconnect { address });
                Ok(())
            }
            RowId::BtForget => self.forget_bt_device(),
            RowId::ReduceMotion => self
                .store
                .update(move |s| s.reduce_motion = !s.reduce_motion),
            RowId::MusicLookup => self
                .store
                .update(|s| s.music_lookup_online = !s.music_lookup_online),
            RowId::LyricsLookup => self
                .store
                .update(|s| s.lyrics_lookup_online = !s.lyrics_lookup_online),
            RowId::ShowUiFps => self.store.update(|s| s.show_ui_fps = !s.show_ui_fps),
            RowId::ShowSystemStats => self
                .store
                .update(|s| s.show_system_stats = !s.show_system_stats),
            RowId::ShowErrorDetails => self
                .store
                .update(|s| s.show_error_details = !s.show_error_details),
            // netd applies it at its next poll (within a second).
            RowId::WifiEnabled => {
                // The viewer's choice: setup leaves it alone from now on.
                self.setup_wifi_decided = true;
                self.store.update(move |s| s.wifi_enabled = !s.wifi_enabled)
            }
            // btd applies it at its next poll (within a second).
            RowId::BtEnabled => self
                .store
                .update(move |s| s.bluetooth_enabled = !s.bluetooth_enabled),
            RowId::PreferRefreshMultiples
                if self.effective_frame_rate_matching() == FrameRateMatching::Off =>
            {
                self.flash(tr!("Turn on Match content frame rate first"), 2);
                Ok(())
            }
            RowId::PreferRefreshMultiples => self
                .store
                .update(move |s| s.prefer_refresh_multiples = !s.prefer_refresh_multiples),
            RowId::TakeOverInput => self
                .store
                .update(move |s| s.cec_take_over_input = !s.cec_take_over_input),
            RowId::FollowTvStandby => self
                .store
                .update(move |s| s.cec_follow_tv_standby = !s.cec_follow_tv_standby),
            // updated reads it at its next check (within a minute).
            RowId::KeyboardForLanguage(layout) => {
                self.store.update(move |s| s.keyboard_layout = layout)
            }
            RowId::AutomaticUpdates => self
                .store
                .update(move |s| s.automatic_updates = !s.automatic_updates),
            RowId::SoftwareCodec(codec) => self.toggle_software_codec(codec),
            RowId::WifiNetwork(ssid) => {
                self.wifi_pick(&ssid);
                Ok(())
            }
            RowId::WifiScan => {
                self.net_request(NetRequest::WifiScan);
                Ok(())
            }
            id @ (RowId::Vpn(_)
            | RowId::VpnAdd
            | RowId::VpnOpen(_)
            | RowId::VpnSwitch(_)
            | RowId::VpnAtStartup(_)
            | RowId::VpnKillSwitch(_)
            | RowId::VpnFile(_)
            | RowId::VpnField(_)
            | RowId::VpnTyped
            | RowId::VpnEdit(_)
            | RowId::VpnDropPreshared
            | RowId::VpnSaveEdit(_)
            | RowId::VpnSave { .. }) => self.vpn_activate(id),
            RowId::Tailscale(a) => self.tailscale_activate(a),
            RowId::DisplayAdvanced => {
                self.nav.open_sub_page();
                Ok(())
            }
            RowId::BtDevice(address) => {
                self.bt_page = Some(BtPage::Device(address));
                self.nav.open_sub_page();
                Ok(())
            }
            RowId::System(page) => {
                self.open_system_page(page);
                Ok(())
            }
            RowId::Zone(zone) => self.time_zone_chosen(zone),
            RowId::DeviceName(Some(name)) => {
                self.name_chosen(name);
                Ok(())
            }
            RowId::Country(code) => self.country_chosen(code),
            RowId::Language(i) => {
                let r = self.language_chosen(i);
                if r.is_ok() {
                    self.setup_answered();
                }
                r
            }
            RowId::DeviceName(None) => self.ask_device_name(),
            RowId::TimeServer => self.ask_time_server(),
            RowId::Dns(link) => self.ask_dns(link),
            RowId::BtPairPage => {
                self.bt_page = Some(BtPage::Pair);
                self.nav.open_sub_page();
                Ok(())
            }
            RowId::BtPair(address) => self.pair_bt_device(address),
            RowId::BtScan => {
                self.bt_scan = Some(Instant::now());
                self.bt_request(BtRequest::Scan { on: true });
                Ok(())
            }
            RowId::Resolution | RowId::RefreshRate => {
                if self.display().is_none() {
                    self.flash(tr!("Display settings aren't available here"), 1);
                } else if id == RowId::Resolution {
                    self.open_choice(ChoiceKind::Resolution);
                } else {
                    self.open_choice(ChoiceKind::RefreshRate);
                }
                Ok(())
            }
            RowId::DebugBridge => self
                .store
                .update(move |s| s.debug_bridge = !s.debug_bridge),
            RowId::BridgeForget(fingerprint) => self.forget_bridge_computer(fingerprint),
            RowId::RestartService(name) => {
                self.init_request(InitRequest::Restart {
                    service: name.clone(),
                });
                self.flash(tr!("Restarting {}", name), 1);
                Ok(())
            }
            RowId::UpdateCheck => {
                crate::services::update_call(matte_api::update::CHECK, matte_api::Empty {});
                Ok(())
            }
            RowId::UpdateRestart => {
                crate::services::update_call(matte_api::update::REBOOT, matte_api::Empty {});
                self.flash(tr!("Restarting"), 1);
                Ok(())
            }
            // The shell's power menu, on that choice: the viewer confirms.
            RowId::Restart => {
                self.app.system(SystemRequest::PowerMenu {
                    focus: matte_app::PowerAction::Restart,
                });
                Ok(())
            }
            RowId::Poweroff => {
                self.app.system(SystemRequest::PowerMenu {
                    focus: matte_app::PowerAction::PowerOff,
                });
                Ok(())
            }
            RowId::App(id) => {
                self.open_app_page(id);
                Ok(())
            }
            RowId::AppClearCache => {
                self.clear_app(crate::app_page::Clear::Cache);
                Ok(())
            }
            RowId::AppRollBack => {
                self.roll_back_app();
                Ok(())
            }
            RowId::SetupNext => {
                self.setup_next();
                Ok(())
            }
            // The first OK: the row asks for another (see `action`).
            r @ (RowId::AppClearLocal | RowId::AppUninstall) => {
                self.armed = self.app_sub_page().map(|app| (r, app));
                Ok(())
            }
        };
        if let Err(e) = res {
            self.save_failed(e);
        }
    }

    /// The open audio device passes `fmt` through, or no longer does.
    fn toggle_passthrough(&mut self, fmt: String) -> std::io::Result<()> {
        let Some(id) = self.audio_page.clone() else {
            return Ok(());
        };
        if self.store.get().audio_device(&id).surround != SurroundMode::Auto {
            self.flash(tr!("Passthrough needs Surround sound set to Auto"), 1);
            Ok(())
        } else {
            self.update_audio_device(move |d| {
                if let Some(i) = d.passthrough_off.iter().position(|f| f == &fmt) {
                    d.passthrough_off.remove(i);
                } else {
                    d.passthrough_off.push(fmt.clone());
                }
            })
        }
    }

    /// The open audio device disabled, or enabled again.
    fn toggle_audio_device_enabled(&mut self) -> std::io::Result<()> {
        let Some(id) = self.audio_page.clone() else {
            return Ok(());
        };
        let disable = !self.store.get().audio_device_disabled(&id);
        let reported = self.audio_reported_name(&id);
        let name = self.store.get().audio_name(&id, &reported);
        let r = self.store.update(move |s| {
            let mut d = s.audio_device(&id);
            // Named, to be listed while unplugged.
            if d.name.is_empty() {
                d.name = reported.clone();
            }
            d.disabled = disable;
            s.audio_devices.insert(id.clone(), d);
            // Chosen as the output: Auto takes over.
            if disable && s.audio_output.as_ref() == Some(&id) {
                s.audio_output = None;
            }
        });
        if disable {
            self.flash(tr!("{} disabled", name), 1);
        }
        r
    }

    /// Asks for a name for the open audio device.
    fn rename_audio_device(&mut self) -> std::io::Result<()> {
        let Some(id) = self.audio_page.clone() else {
            return Ok(());
        };
        let reported = self.audio_reported_name(&id);
        let given = self.store.get().audio_device(&id).display_name;
        let request = TextRequest {
            title: tr!("Name"),
            subtitle: tr!("for {}", reported),
            initial: given.unwrap_or_default(),
            max_len: crate::MAX_NAME,
            done_label: tr!("Save"),
            empty_hint: tr!("Empty: called {} again", reported),
            ..Default::default()
        };
        self.ask_text(request, TextFor::AudioName { id, reported });
        Ok(())
    }

    /// The open audio device forgotten: its settings go, and its page closes.
    fn forget_audio_device(&mut self) -> std::io::Result<()> {
        let Some(id) = self.audio_page.take() else {
            return Ok(());
        };
        let name = self.store.get().audio_name(&id, "");
        let r = self.store.update(move |s| {
            s.audio_devices.remove(&id);
            if s.audio_output.as_ref() == Some(&id) {
                s.audio_output = None;
            }
        });
        self.nav.close_sub_page();
        self.flash(tr!("{} forgotten", name), 1);
        r
    }

    /// Whether the open Bluetooth device connects by itself.
    fn toggle_bt_auto_connect(&mut self) -> std::io::Result<()> {
        let Some(address) = self.bt_page_device() else {
            return Ok(());
        };
        self.store.update(move |s| {
            let off = &mut s.bt_auto_connect_off;
            match off.iter().position(|a| *a == address) {
                Some(i) => {
                    off.remove(i);
                }
                None => off.push(address.clone()),
            }
        })
    }

    /// Profile `p` of the open Bluetooth device switched on or off.
    fn toggle_bt_profile(&mut self, p: BtProfile) -> std::io::Result<()> {
        let Some(address) = self.bt_page_device() else {
            return Ok(());
        };
        self.store.update(move |s| {
            let off = s.bt_profiles_off.entry(address.clone()).or_default();
            match off.iter().position(|x| x == p.as_str()) {
                Some(i) => {
                    off.remove(i);
                }
                None => off.push(p.as_str().into()),
            }
            if off.is_empty() {
                s.bt_profiles_off.remove(&address);
            }
        })
    }

    /// The open Bluetooth device unpaired, and its page closed.
    fn forget_bt_device(&mut self) -> std::io::Result<()> {
        let Some(address) = self.bt_page_device() else {
            return Ok(());
        };
        self.bt_page = None;
        let name = self
            .bt_device(&address)
            .map(|d| d.name.clone())
            .unwrap_or(address.clone());
        self.bt_request(BtRequest::Forget {
            address: address.clone(),
        });
        self.nav.close_sub_page();
        self.flash(tr!("{} forgotten", name), 1);
        self.store
            .update(move |s| s.bt_auto_connect_off.retain(|a| *a != address))
    }

    /// Whether the processor decodes `codec` when the hardware can't.
    fn toggle_software_codec(&mut self, codec: String) -> std::io::Result<()> {
        // The list in effect (the board's, until the viewer has
        // one of their own), with this codec switched.
        let (mut off, _) = self.no_software();
        match off.iter().position(|c| *c == codec) {
            Some(i) => {
                off.remove(i);
            }
            None => off.push(codec),
        }
        // In the order the page lists them.
        off.sort_by_key(|c| {
            matte_policy::SOFTWARE_CODECS
                .iter()
                .position(|(name, _)| name == c)
        });
        self.store
            .update(move |s| s.no_software_codecs = Some(off.clone()))
    }

    /// Time zone `zone` chosen (None: Auto).
    fn time_zone_chosen(&mut self, zone: Option<String>) -> std::io::Result<()> {
        // Chosen: back to System.
        while self.nav.sub_depth() > 0 {
            self.nav.close_sub_page();
        }
        let r = self.store.update(move |s| s.time_zone = zone.clone());
        if r.is_ok() {
            self.setup_answered();
        }
        r
    }

    /// Asks for the box's name.
    fn ask_device_name(&mut self) -> std::io::Result<()> {
        let request = TextRequest {
            title: tr!("Name"),
            subtitle: tr!("What phones, apps and the router call this box"),
            initial: self.store.get().device_name().into(),
            max_len: matte_settings::MAX_DEVICE_NAME as u32,
            min_len: 1,
            done_label: tr!("Save"),
            ..Default::default()
        };
        self.ask_text(request, TextFor::DeviceName);
        Ok(())
    }

    /// Asks for the time server.
    fn ask_time_server(&mut self) -> std::io::Result<()> {
        let request = TextRequest {
            title: tr!("Time server"),
            subtitle: tr!("A name or an IPv4 address, with its port if it isn't 123"),
            initial: self.store.get().time_server.clone().unwrap_or_default(),
            max_len: 260,
            done_label: tr!("Save"),
            empty_hint: tr!("Empty: Auto"),
            layout: TextLayout::Address,
            ..Default::default()
        };
        self.ask_text(request, TextFor::TimeServer);
        Ok(())
    }

    /// Asks for the DNS servers of `link`.
    fn ask_dns(&mut self, link: String) -> std::io::Result<()> {
        let initial = self
            .store
            .get()
            .dns_servers
            .get(&link)
            .map(|s| s.join(", "))
            .unwrap_or_default();
        let request = TextRequest {
            title: tr!("DNS servers"),
            subtitle: tr!("One or two IPv4 or IPv6 addresses, separated by a comma"),
            initial,
            max_len: 100,
            done_label: tr!("Save"),
            empty_hint: tr!("Empty: Automatic"),
            layout: TextLayout::Address,
            ..Default::default()
        };
        self.ask_text(request, TextFor::Dns(link));
        Ok(())
    }

    /// Pairs with the device at `address`.
    fn pair_bt_device(&mut self, address: String) -> std::io::Result<()> {
        let name = self
            .bt_device(&address)
            .map(|d| d.name.clone())
            .unwrap_or(address.clone());
        self.bt_request(BtRequest::Pair { address });
        self.flash(tr!("Pairing with {}…", name), 1);
        Ok(())
    }

    /// The debug bridge forgets the computer with `fingerprint`.
    fn forget_bridge_computer(&mut self, fingerprint: String) -> std::io::Result<()> {
        let name = self
            .bridge
            .as_ref()
            .and_then(|b| b.computers.iter().find(|c| c.fingerprint == fingerprint))
            .map(|c| c.name.clone())
            .unwrap_or_default();
        self.request(
            "bridged",
            BridgeRequest::Forget {
                fingerprint: fingerprint.clone(),
            },
            |r| match r {
                Ok(BridgeResponse::Error { message }) => Some((message, 2)),
                Err(e) => Some((tr!("The debug bridge isn't responding ({}).", e), 2)),
                Ok(_) => None,
            },
        );
        self.flash(tr!("{} forgotten: asked again next time", name), 1);
        Ok(())
    }
}
