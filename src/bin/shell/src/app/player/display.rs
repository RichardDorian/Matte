//! What the display does for a video, as the playback planned it: the
//! refresh rate, VRR and HDR, and the notes the information panel shows.

use super::*;

impl Shell {
    /// Do what the playback decided the display should do for this video
    /// (decision 0004 for the rate, 0013 for HDR; the decision itself is
    /// `matte-playback`'s): the notes say what happened. The rate and the
    /// signal change together, so the TV resyncs once; frames are made for
    /// the signal it gets.
    pub(in crate::app) fn apply_display_plan(&mut self, plan: DisplayPlan, info: &MediaInfo) {
        use matte_display::hdr::{Eotf, Mastering};
        self.player.linger_secs = Some(plan.linger_secs);
        self.player.display_note = plan.rate_note;
        self.player.signal_note = plan.signal_note;
        if info.width > 0 {
            if let Some(v) = plan.vrr {
                self.start_vrr(info, v);
            }
            let hdr = plan.hdr.map(|h| {
                let eotf = if h.signal == DynamicRange::Hlg {
                    Eotf::Hlg
                } else {
                    Eotf::Pq
                };
                let m = h.mastering;
                let mastering = Mastering {
                    primaries: m.primaries,
                    white: m.white,
                    max_nits: m.max_nits,
                    min_nits: m.min_nits,
                    max_cll: m.max_cll,
                    max_fall: m.max_fall,
                };
                (eotf, mastering, h.signal, h.name)
            });
            let mode = plan
                .mode
                .map(|m| matte_display::Mode::new(m.width, m.height, m.refresh));
            self.display_changed();
            let (m, h) = self
                .host
                .switch_output(mode, hdr.as_ref().map(|(e, m, ..)| (*e, *m)));
            if let Some(mode) = mode {
                self.mode_switched(info, mode, m);
            }
            let signal = hdr.as_ref().map(|(_, _, s, name)| (*s, name.as_str()));
            self.player.signal = self.hdr_switched(signal, h);
            self.send_output();
        }
    }

    /// The video the display was switched for is over: back to what the
    /// menus use, the refresh rate after a moment.
    pub(in crate::app) fn display_left(&mut self) {
        if self.hdr_on {
            // Menus are SDR: the TV goes back at once.
            if let Err(e) = self.host.set_hdr(None) {
                log::warn!("display: can't go back to SDR: {e}");
            }
            self.hdr_on = false;
        }
        if self.vrr_on {
            // No blackout to avoid: back to the fixed refresh rate at once.
            if let Err(e) = self.set_vrr(false) {
                log::warn!("display: can't turn VRR off: {e}");
            }
            self.vrr_on = false;
        }
        if self.mode_switched {
            // Stay in the playback mode for a moment: the next episode may start.
            let linger = self.player.linger_secs.unwrap_or(8);
            self.revert_mode_at = Some(Instant::now() + Duration::from_secs(linger as u64));
        }
    }

    /// Seamless matching: VRR on, the mode stays.
    fn start_vrr(&mut self, info: &MediaInfo, v: VrrPlan) {
        let mode = self.display().map(|d| d.mode.label()).unwrap_or_default();
        match self.set_vrr(true) {
            Ok(()) => {
                log::info!(
                    "display: seamless: {:.3} fps content at {:.3} Hz with VRR (each frame x{}), mode stays {mode}",
                    info.frame_rate(),
                    v.refresh,
                    v.repeat
                );
                self.vrr_on = true;
                self.player.display_note =
                    tr!("VRR · {} Hz · each frame ×{}", format!("{:.3}", v.refresh), v.repeat);
            }
            Err(e) => {
                log::warn!("display: VRR failed, staying at {mode}: {e}");
                self.player.display_note = tr!("VRR failed{}", matte_settings::why(&e));
            }
        }
    }

    /// How switching to the planned HDR signal and its name went (None: none
    /// was asked for): the signal frames are made for, which is the plan's,
    /// not always the video's (HDR10+ video can get an HDR10 signal).
    fn hdr_switched(
        &mut self,
        planned: Option<(DynamicRange, &str)>,
        r: Result<(), String>,
    ) -> DynamicRange {
        let Some((signal, name)) = planned else {
            return DynamicRange::Sdr;
        };
        match r {
            Ok(()) => {
                self.hdr_on = true;
                // The plan's own note (HDR10+ shown as HDR10, and why) already
                // says what the TV gets.
                if self.player.signal_note.is_empty() {
                    self.player.signal_note = tr!("{} · 10-bit BT.2020 RGB, as the video is", name);
                }
                signal
            }
            Err(e) => {
                log::warn!("display: can't switch the TV to {name}: {e}");
                let tone = self.store.get().tone_mapping.label();
                log::info!("display: HDR video shown in SDR (switching to {name} failed), tone-mapped: {tone}");
                self.player.signal_note = tr!("SDR · 8-bit RGB · HDR video tone-mapped: switching to {} failed{}", name, matte_settings::why(&e));
                DynamicRange::Sdr
            }
        }
    }

    /// How switching to `mode` for this video went.
    fn mode_switched(
        &mut self,
        info: &MediaInfo,
        mode: matte_display::Mode,
        r: Result<(), String>,
    ) {
        let fps = info.frame_rate();
        match r {
            Ok(()) => {
                log::info!("display: {fps:.3} fps content -> {}", mode.label());
                self.mode_switched = true;
                self.player.display_note = tr!("Switched to {}", mode.rate_label());
            }
            Err(e) => {
                log::warn!("display: mode switch failed: {e}");
                self.player.display_note = tr!("Switch to {} failed{}", mode.rate_label(), matte_settings::why(&e));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::headless::fake_tv::FakeTv;
    use matte_display::kms::Hdr10PlusState;
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
    use slint::platform::{Platform, WindowAdapter};

    struct Offscreen;

    impl Platform for Offscreen {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
        }
    }

    /// A TV with HDR10+, whose driver can send it.
    struct PlusTv {
        tv: FakeTv,
        state: std::cell::Cell<Hdr10PlusState>,
    }

    impl Host for PlusTv {
        fn display(&self) -> Option<DisplayState> {
            let mut d = self.tv.display()?;
            d.hdr_dynamic_metadata = true;
            Some(d)
        }
        fn set_blank(&self, _: bool) {}
        fn switch_mode(&self, _: Option<matte_display::Mode>) -> Result<(), String> {
            Ok(())
        }
        fn set_ui_mode(&self, _: matte_display::Mode) -> Result<(), String> {
            Ok(())
        }
        fn set_vrr(&self, _: bool) -> Result<(), String> {
            Ok(())
        }
        fn set_hdr(
            &self,
            _: Option<(matte_display::hdr::Eotf, matte_display::hdr::Mastering)>,
        ) -> Result<(), String> {
            Ok(())
        }
        fn hdr10_plus(&self) -> Hdr10PlusState {
            self.state.get()
        }
    }

    /// The signal the player is told for an HDR10+ film, and the panel's
    /// Signal line for each state of the metadata.
    fn hdr10_plus_film() -> (DynamicRange, [String; 3]) {
        let _ = slint::platform::set_platform(Box::new(Offscreen));
        let ui = AppWindow::new().unwrap();
        let (services, player) = Services::recorded();
        let store = Store::open_at(std::env::temp_dir().join("matte-shell-no-settings.toml"));
        let tv = Rc::new(PlusTv {
            tv: FakeTv::new("tv"),
            state: Default::default(),
        });
        let mut s = Shell::new(&ui, services, tv.clone(), store);
        let info = serde_json::json!({
            "uri": "film", "title": "Film", "duration_ms": 1000, "width": 3840, "height": 2160,
            "frame_rate_num": 24000, "frame_rate_den": 1001, "dynamic_range": "hdr10-plus",
            "audio_tracks": [], "subtitle_tracks": [],
        });
        let info: MediaInfo = serde_json::from_value(info).unwrap();
        let plan = DisplayPlan {
            hdr: Some(HdrPlan {
                signal: DynamicRange::Hdr10Plus,
                name: "HDR10+".into(),
                mastering: Default::default(),
            }),
            ..Default::default()
        };
        s.apply_display_plan(plan, &info);
        let told = player.try_iter().filter_map(|c| match c {
            PlayerCommand::Output { signal, .. } => Some(signal),
            _ => None,
        });
        let signal = told.last().expect("an output");
        let states = [Hdr10PlusState::None, Hdr10PlusState::Sent, Hdr10PlusState::Refused];
        let lines = states.map(|state| {
            tv.state.set(state);
            let mut line = String::new();
            s.info_display(&s.display(), false, &mut |_, name, value, _| {
                if name == "Signal" {
                    line = value;
                }
            });
            line
        });
        (signal, lines)
    }

    /// The panel says HDR10+ only once metadata went out.
    #[test]
    fn the_panel_says_hdr10_plus_once_it_is_sent() {
        let (signal, [none, sent, refused]) = hdr10_plus_film();
        assert_eq!(signal, DynamicRange::Hdr10Plus);
        assert!(sent.starts_with("HDR10+ ·"), "{sent}");
        for line in [none, refused] {
            assert!(line.starts_with("HDR10 ·") && line.contains("not sent"), "{line}");
        }
    }
}
