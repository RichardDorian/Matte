//! Sleep and waking, the TV with them over HDMI-CEC, and asking init to
//! restart or power off.

use super::*;

impl Shell {
    /// Screen off (`cec_standby`: the TV too, Power > Sleep; not for the
    /// screen saver). What plays pauses: nobody is watching. Music goes on
    /// with the screen saver: it is listened to.
    pub(super) fn sleep(&mut self, cec_standby: bool) {
        // Music goes on with the screen saver.
        if cec_standby || !self.music_on() {
            self.pause_unwatched();
        }
        self.flush_settings();
        self.asleep = true;
        self.host.set_blank(true);
        self.cec_quiet(CecRequest::Power { on: false });
        if cec_standby {
            self.cec(CecRequest::Standby, "");
            self.tv_off();
        }
    }

    /// What plays pauses: nobody is watching (asleep, or the TV shows
    /// another input). Paused, with its controls, when they look again.
    pub(super) fn pause_unwatched(&mut self) {
        if self.player.state == Some(PlaybackState::Playing) {
            self.services.player(PlayerCommand::Pause);
            self.show_controls();
        }
    }

    /// The TV is in standby (we sent it there, or it went): waking wakes
    /// it too.
    fn tv_off(&mut self) {
        self.tv_standby = true;
        // Asleep for good: the sleep timer has nothing left to do (the
        // screen saver leaves it running, the TV still on).
        self.sleep_timer = None;
        if self
            .nav
            .dialog
            .is_some_and(|d| d.kind == DialogKind::SleepSoon)
        {
            self.nav.dialog = None;
        }
    }

    /// The TV went to standby over HDMI-CEC: the box sleeps with it
    /// (`cec_follow_tv_standby`).
    pub(super) fn tv_went_to_standby(&mut self) {
        if !self.store.get().cec_follow_tv_standby {
            return;
        }
        if !self.asleep {
            self.sleep(false);
        }
        self.tv_off();
    }

    /// Screen on again, and the TV over HDMI-CEC:
    /// - if sleeping sent the TV to standby, One Touch Play (Image View On
    ///   and Active Source) wakes it and shows our input, as it was when it
    ///   went: always, whatever the setting.
    /// - otherwise (the screen saver leaves the TV alone) the TV is on, and
    ///   perhaps on another input: "Wake switches TV input"
    ///   (`cec_take_over_input`) decides whether we take it.
    pub(super) fn wake(&mut self) {
        self.asleep = false;
        self.host.set_blank(false);
        self.cec_quiet(CecRequest::Power { on: true });
        let standby = std::mem::take(&mut self.tv_standby);
        if standby || self.store.get().cec_take_over_input {
            // Quiet: a box without CEC (or a desktop) wakes all the same.
            self.request(
                "cecd",
                CecRequest::ActiveSource,
                |r: Result<CecResponse, String>| {
                    match r {
                        Ok(CecResponse::Error { message }) => {
                            log::warn!("cec: can't wake the TV: {message}")
                        }
                        Err(e) => log::info!("cec: can't wake the TV: {e}"),
                        Ok(_) => {}
                    }
                    None
                },
            );
        }
    }

    /// A CEC request whose failure only goes to the log: a box without
    /// CEC (or a desktop) works all the same.
    fn cec_quiet(&mut self, req: CecRequest) {
        self.request("cecd", req, |r: Result<CecResponse, String>| {
            match r {
                Ok(CecResponse::Error { message }) => log::debug!("cec: {message}"),
                Err(e) => log::debug!("cec: {e}"),
                Ok(_) => {}
            }
            None
        });
    }

    pub(super) fn cec(&mut self, req: CecRequest, ok_text: &'static str) {
        self.request("cecd", req, move |r| match r {
            Ok(CecResponse::Ok) if !ok_text.is_empty() => Some((ok_text.to_string(), 0)),
            Ok(CecResponse::Error { message }) => {
                log::warn!("cec: {message}");
                Some((
                    matte_settings::reason_or(&message, tr!("Couldn't reach the TV over HDMI-CEC.")),
                    2,
                ))
            }
            Ok(_) => None,
            Err(e) => {
                log::warn!("cec: cecd unreachable: {e}");
                Some((tr!("No HDMI-CEC connection to the TV"), 2))
            }
        });
    }

    pub(super) fn init_request(&mut self, req: InitRequest) {
        let what = match req {
            InitRequest::Reboot => tr!("restart"),
            InitRequest::Poweroff => tr!("power off"),
            _ => tr!("do that"),
        };
        self.request("init", req, move |r| match r {
            Ok(InitResponse::Error { message }) => {
                log::error!("init: can't {what}: {message}");
                Some((tr!("The box couldn't {}. Try again.", what), 2))
            }
            Ok(_) => None,
            Err(e) => {
                log::error!("init: unreachable, can't {what}: {e}");
                Some((tr!("The box couldn't {}. Try again.", what), 2))
            }
        });
    }
}
