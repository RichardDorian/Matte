//! Updates from other processes: services' news, apps and the player.

use super::*;

impl Shell {
    /// Updates from other processes.
    pub fn update(&mut self, u: Update) {
        // The player's position (4/s) and figures (1/s) only change the
        // player screen: no rebuilding the rest.
        let u = match u {
            Update::Player(ev) => match *ev {
                PlayerEvent::Position { position_ms } => {
                    self.player.position_ms = position_ms;
                    self.pass_skips();
                    return self.sync_player_light();
                }
                PlayerEvent::Stats { stats } => {
                    self.player.stats = Some(stats);
                    return self.sync_player_light();
                }
                // Its arrival woke the display loop, which takes the frame.
                PlayerEvent::Frame => return,
                ev => Update::Player(Box::new(ev)),
            },
            u => u,
        };
        // An app's frame changes nothing else.
        if let Update::AppFrame { generation, frame } = u {
            return self.app_frame(generation, frame);
        }
        if let Update::AppGpuFrame {
            generation,
            buffer,
            import,
        } = u
        {
            return self.app_gpu_frame(generation, buffer, import);
        }
        self.update_inner(u);
    }

    fn update_inner(&mut self, u: Update) {
        self.cache = None;
        match u {
            Update::Net(n) => self.net_changed(n),
            Update::Bt(b) => self.bt_changed(b),
            Update::Audio(a) => self.audio_changed(a),
            Update::Cec(c) => self.cec = c,
            Update::Bridge(b) => self.bridge_changed(b),
            Update::InputDevices(list) => {
                self.input_devices = Some(list);
                self.system_news();
            }
            Update::App { generation, req } => self.app_request(generation, *req),
            Update::AppFrame { generation, frame } => self.app_frame(generation, frame),
            Update::AppGpuFrame {
                generation,
                buffer,
                import,
            } => self.app_gpu_frame(generation, buffer, import),
            Update::AppExited {
                generation,
                ok,
                how,
            } => {
                self.host.forget_app_buffers(generation);
                self.app_exited(generation, ok, how)
            }
            Update::AppsInstalled => self.apps_reload(),
            Update::Jobs { jobs, all } => self.jobs_changed(jobs, all),
            Update::SettingsFile => self.settings_file_changed(),
            Update::Dev(ev) => match ev {
                DevEvent::Connected { name, .. } => self.flash(tr!("{} connected", name), 0),
                DevEvent::Removed { .. } | DevEvent::Ejected { error: None, .. } => {}
                // Asked by an app or by the drive's button: said here
                // either way.
                DevEvent::Ejected { error: Some(e), .. } => {
                    log::warn!("devd: can't eject: {e}");
                    self.toast(matte_settings::failure(tr!("Couldn't eject the drive"), e), 2)
                }
                DevEvent::Ejecting { id } => {
                    let v = self.volumes.iter().flatten().find(|v| v.id == id).cloned();
                    if let Some(v) = v {
                        self.music_volume_gone(&v);
                    }
                }
                DevEvent::Volumes { volumes } => self.volumes_changed(volumes),
                DevEvent::Batteries { batteries } => {
                    let first = self.batteries.replace(batteries).is_none();
                    self.batteries_changed(first);
                }
            },
            Update::DevLost => self.batteries = None,
            Update::Shell(ShellMessage::Action { action }) => return self.action(action),
            Update::Shell(ShellMessage::Key {
                action,
                repeat,
                release,
            }) => {
                return self.input(matte_input::InputEvent {
                    action: Some(action),
                    repeat,
                    release,
                    ..Default::default()
                })
            }
            Update::Shell(ShellMessage::TvStandby) => self.tv_went_to_standby(),
            Update::Shell(ShellMessage::SourceLost) => self.pause_unwatched(),
            Update::Shell(ShellMessage::SourceSelected) => {
                if self.asleep {
                    self.last_input = Instant::now();
                    self.wake();
                }
            }
            Update::Shell(ShellMessage::Toast { text }) => self.toast(text, 1),
            Update::PlayerConnected(c) => {
                self.player.connected = c;
                if !c && self.title_wanted() {
                    self.toast(tr!("Playback stopped: the player exited"), 2);
                    self.player.state = None;
                    self.nav.leave_player();
                    self.music_over(Some(tr!("The player stopped")));
                    self.playback_ended(false, Some(tr!("The player stopped")));
                }
            }
            Update::Player(ev) => self.player_event(*ev),
        }
        self.fill_cache();
        let c = self.counts();
        self.nav.clamp(&c);
        self.sync();
    }
}
