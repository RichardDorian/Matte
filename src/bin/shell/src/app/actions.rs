//! What a remote action does: logged in development builds, handed to
//! `nav`, its effects applied, then the window; and what the dialogs say.

use super::*;

impl Shell {
    /// One remote action, from any source.
    /// Where the user is, in words, for development logs: "Home", "Player
    /// + Quick settings", "Settings + dialog PowerMenu".
    fn place(&self) -> String {
        let mut p = format!("{:?}", self.nav.screen);
        if self.nav.quick_open {
            p.push_str(" + Quick settings");
        }
        if let Some(d) = self.nav.dialog {
            p.push_str(&format!(" + dialog {:?}", d.kind));
        }
        p
    }

    pub fn action(&mut self, action: Action) {
        // The splash still covers setup: nothing to act on yet.
        if self.setup.splash_hold {
            return;
        }
        // Development builds log what the user does, to follow a session on
        // real hardware afterwards. Never on the keyboard screen: the keys
        // pressed there spell what is typed (a Wi-Fi password).
        let dev = matte_ipc::logger::development();
        let before = dev.then(|| self.place());
        if dev && self.nav.screen != Screen::Keyboard {
            log::info!(
                "input: {} on {}",
                action.name(),
                before.as_deref().unwrap_or_default()
            );
        }
        self.action_inner(action);
        if let Some(before) = before {
            let after = self.place();
            if after != before {
                log::info!("screen: {before} -> {after}");
                if self.nav.screen == Screen::Keyboard {
                    log::info!("input: typing on the keyboard screen (keys not logged)");
                }
            }
        }
    }

    fn action_inner(&mut self, action: Action) {
        self.used();
        // Whatever was built for the last sync is out of date by now.
        self.cache = None;
        if self.asleep {
            // The first key only wakes the screen.
            self.wake();
            self.sync();
            return;
        }
        if self.saver_takes(action) {
            // So with the screen saver.
            self.sync();
            return;
        }
        self.navigate(|nav, counts| nav.handle(action, counts));
    }

    /// A change of place in `nav`, its effects applied and what follows
    /// from them, then the window.
    pub(super) fn navigate(&mut self, f: impl FnOnce(&mut Nav, &Counts) -> Vec<Effect>) {
        let quick_was_open = self.nav.quick_open;
        let counts = self.counts();
        let effects = f(&mut self.nav, &counts);
        for e in effects {
            self.apply(e);
        }
        // Seen in quick settings: read once the panel closes.
        if quick_was_open && !self.nav.quick_open && self.notifications.iter().any(|n| !n.read) {
            self.notifications.iter_mut().for_each(|n| n.read = true);
            self.notifications_version += 1;
        }
        // Home or Power closed "Keep this refresh rate?" without an answer.
        if self.mode_confirm.is_some()
            && !matches!(self.nav.dialog, Some(d) if d.kind == DialogKind::ConfirmMode)
        {
            self.mode_revert(&tr!("Refresh rate not kept"));
        }
        self.bridge_after_key();
        self.fill_cache();
        let counts = self.counts();
        self.nav.clamp(&counts);
        self.sync();
    }

    pub(super) fn apply(&mut self, effect: Effect) {
        // Effects change what the rows and pages show.
        self.cache = None;
        match effect {
            Effect::Moved => {}
            Effect::LaunchApp(i) => self.launch_index(i),
            Effect::Live(a) => self.live_tab_action(a),
            Effect::LaunchHome(i) => {
                if let Some(id) = self.home_ids.get(i).cloned() {
                    if self.is_pending(&id) {
                        self.pending_pressed(&id);
                    } else {
                        self.launch(&id, Intent::Launch);
                    }
                }
            }
            Effect::AppOption(choice) => self.app_option(choice),
            Effect::MoveApp(d) => self.move_app(d),
            Effect::MoveDone(keep) => self.move_done(keep),
            Effect::MoveRemove => self.move_remove(),
            Effect::MoveUninstall => self.move_uninstall(),
            Effect::Uninstall => self.uninstall(),
            Effect::AppAction(a) => self.app_action(a),
            Effect::OpenUri(uri) => self.open_uri(uri),
            Effect::OpenCard { row, card } => self.open_card(row, card),
            Effect::FeaturedStep(d) => self.featured_step(d),
            Effect::Watch => self.featured_watch(),
            Effect::WentHome => {
                self.move_done(false);
                self.stop_all_apps();
            }
            Effect::ClearNotifications => {
                self.notifications.clear();
                self.notifications_version += 1;
            }
            Effect::QuickAudioOpen => self.quick_audio_open(),
            Effect::QuickAudioChoose(i) => self.quick_audio_choose(i),
            Effect::QuickTimerOpen => {
                let (_, current) = self.sleep_timer_choices();
                self.nav.open_quick_timer(current);
            }
            Effect::QuickTimerChoose(i) => self.set_sleep_timer(i),
            Effect::ScreenSaver => self.saver_now(),
            Effect::SleepSoon(now) => self.sleep_soon(now),
            Effect::PlayPause => {
                let cmd = if self.player.state == Some(PlaybackState::Playing) {
                    PlayerCommand::Pause
                } else {
                    self.music_look_again();
                    PlayerCommand::Play
                };
                self.services.player(cmd);
                self.show_controls();
            }
            Effect::Play => {
                self.music_look_again();
                self.services.player(PlayerCommand::Play);
                self.show_controls();
            }
            Effect::Pause => {
                self.services.player(PlayerCommand::Pause);
                self.show_controls();
            }
            Effect::Seek(delta) => self.scrub(delta),
            Effect::ScrubCommit => self.scrub_commit(),
            Effect::ScrubCancel => self.scrub_cancel(),
            Effect::PlayerControls => self.show_controls(),
            Effect::HideControls => self.hide_controls(),
            Effect::PlayerPanel(b) => self.open_panel(b),
            Effect::PlayerPick(b, row) => self.pick(b, row),
            Effect::Zap(d) => self.zap(d),
            Effect::Tune(i) => self.tune(i),
            Effect::StopPlayback => self.stop_playback(),
            Effect::LeavePlayer => self.nav.leave_player(),
            Effect::OpenPlayer => self.nav.open_player(),
            Effect::LyricsFocus => self.lyrics_focus(),
            Effect::Skip(d) => self.music_skip(d),
            Effect::Sleep => self.sleep(true),
            Effect::PowerButton => match self.store.get().power_button {
                PowerButton::Sleep => self.apply(Effect::Sleep),
                PowerButton::PowerOff => self.apply(Effect::Poweroff),
                PowerButton::Menu => self.nav.open_power_dialog(),
            },
            Effect::Restart => {
                self.flush_settings();
                self.init_request(InitRequest::Reboot)
            }
            Effect::Poweroff => {
                self.flush_settings();
                self.init_request(InitRequest::Poweroff)
            }
            Effect::Volume(d) => self.volume_key(d),
            Effect::Mute => self.mute_key(),
            Effect::KeyPress(r, c) => {
                let rows = self.keyboard.rows();
                if let Some(&(key, _)) = rows.get(r).and_then(|row| row.get(c)) {
                    self.keyboard_edit(key);
                }
            }
            Effect::KeyboardLetters => self.keyboard_edit(Key::Page),
            // Leaving the screen drops the text: a password is never kept.
            Effect::KeyboardCancel => self.text_entered(None),
            Effect::ConfirmMode(keep) => self.confirm_mode(keep),
            Effect::BridgeAnswer { allow, remember } => self.bridge_answer(allow, remember),
        }
    }

    /// Quick settings' list of audio outputs opens.
    fn quick_audio_open(&mut self) {
        // Focus the device in use; a remembered one that isn't
        // connected can't be focused, so then the first that can.
        let page = self.audio_page();
        let available =
            |i: usize| page.options.get(i).is_some_and(|o| o.unavailable.is_none());
        let focus = if available(page.current) {
            page.current
        } else {
            (0..page.options.len()).find(|&i| available(i)).unwrap_or(0)
        };
        self.nav.open_quick_audio(focus);
    }

    /// An output chosen in Quick settings' list: used, if it is available.
    fn quick_audio_choose(&mut self, i: usize) {
        let page = self.audio_page();
        if let Some(AudioOption {
            device,
            unavailable: None,
            ..
        }) = page.options.get(i)
        {
            if let Err(e) = self.set_audio_output(*device) {
                self.save_failed(e);
            }
        }
    }

    pub(super) fn dialog_content(&self, kind: DialogKind) -> (String, String, Vec<DialogOption>) {
        let opt = |label: String, danger: bool| DialogOption {
            label: label.into(),
            danger,
            ..Default::default()
        };
        match kind {
            DialogKind::Power => (
                tr!("Power"),
                "".into(),
                vec![
                    opt(tr!("Sleep"), false),
                    opt(tr!("Restart"), false),
                    opt(tr!("Power off"), true),
                    opt(tr!("Cancel"), false),
                ],
            ),
            DialogKind::AppOptions {
                from_home,
                on_home,
                uninstall,
            } => self.app_options_content(from_home, on_home, uninstall),
            DialogKind::Uninstall => self.uninstall_content(),
            DialogKind::ConfirmMode => {
                let Some(c) = &self.mode_confirm else {
                    return (String::new(), String::new(), vec![]);
                };
                let left = c
                    .deadline
                    .saturating_duration_since(Instant::now())
                    .as_secs_f32()
                    .ceil() as u32;
                (
                    tr!("Keep {}?", mode_change_label(c.previous, c.new_mode)),
                    tr!("Going back to {} in {} s.", mode_change_label(c.new_mode, c.previous), left),
                    vec![opt(tr!("Keep"), false), opt(tr!("Go back"), false)],
                )
            }
            DialogKind::Bridge { remember } => self.bridge_content(remember),
            DialogKind::SleepSoon => (
                tr!("Sleep timer"),
                tr!("Going to sleep in {} s. The TV turns off too.", self.sleep_timer_seconds_left()),
                vec![
                    opt(tr!("Keep watching"), false),
                    opt(tr!("Sleep now"), false),
                ],
            ),
        }
    }
}
