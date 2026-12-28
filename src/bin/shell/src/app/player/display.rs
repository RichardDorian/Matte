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
        self.player.linger_secs = Some(plan.linger_secs);
        self.player.display_note = plan.rate_note;
        self.player.signal_note = plan.signal_note;
        if info.width > 0 {
            if let Some(v) = plan.vrr {
                self.start_vrr(info, v);
            }
            let mode = plan
                .mode
                .map(|m| matte_display::Mode::new(m.width, m.height, m.refresh));
            let mut hdr = plan.hdr;
            let signal = |s: &Self, h: &Option<HdrPlan>| h.as_ref().map(|h| s.hdr_signal(h));
            let (m, mut h) = self.host.switch_output(mode, signal(self, &hdr));
            // Dolby Vision refused: its base layer, if it is HDR.
            if let (Err(e), Some(p)) = (&h, hdr.as_mut().filter(|p| p.dolby.is_some())) {
                log::warn!("display: can't switch the TV to Dolby Vision: {e}");
                if p.signal != DynamicRange::Sdr {
                    p.dolby = None;
                    p.name = if p.signal == DynamicRange::Hlg { "HLG" } else { "HDR10" }.into();
                    h = self.host.switch_output(None, signal(self, &hdr)).1;
                }
            }
            // After the switch: asking for the signal reads the display too.
            self.display_changed();
            if let Some(mode) = mode {
                self.mode_switched(info, mode, m);
            }
            self.player.dolby = hdr.as_ref().filter(|_| h.is_ok()).and_then(|p| p.dolby);
            self.player.signal = self.hdr_switched(info, hdr.as_ref(), h);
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
            self.player.dolby = None;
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

    /// What the display is told for `h`.
    fn hdr_signal(&self, h: &HdrPlan) -> matte_display::hdr::Signal {
        use matte_display::hdr::{DolbySignal, Eotf, Mastering, Signal};
        let m = h.mastering;
        // Which infoframe says standard Dolby Vision goes by the version of
        // the TV's block; a TV without one (forced) gets Dolby's.
        let edid = self.display().and_then(|d| d.edid.as_ref()?.hdr.dolby_vision);
        Signal {
            eotf: if h.signal == DynamicRange::Hlg {
                Eotf::Hlg
            } else {
                Eotf::Pq
            },
            mastering: Mastering {
                primaries: m.primaries,
                white: m.white,
                max_nits: m.max_nits,
                min_nits: m.min_nits,
                max_cll: m.max_cll,
                max_fall: m.max_fall,
            },
            dolby: h.dolby.map(|d| match d {
                DolbyOutput::LowLatency => DolbySignal::LowLatency,
                DolbyOutput::Standard if edid.is_some_and(|e| e.version < 2) => {
                    DolbySignal::StandardHdmi
                }
                DolbyOutput::Standard => DolbySignal::StandardDolby,
            }),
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

    /// How switching to the HDR signal of `plan` went (None: none was asked
    /// for): the signal frames are made for.
    fn hdr_switched(
        &mut self,
        info: &MediaInfo,
        plan: Option<&HdrPlan>,
        r: Result<(), String>,
    ) -> DynamicRange {
        let Some(plan) = plan else {
            return DynamicRange::Sdr;
        };
        let name = plan.name.as_str();
        match r {
            Ok(()) => {
                self.hdr_on = true;
                self.player.signal_note = match plan.dolby {
                    None => tr!("{} · 10-bit BT.2020 RGB, as the video is", name),
                    Some(DolbyOutput::Standard) => {
                        tr!("Dolby Vision · standard, mapped by the TV")
                    }
                    Some(DolbyOutput::LowLatency) => {
                        tr!("Dolby Vision · low latency, the HDR10 layer without its dynamic metadata")
                    }
                };
                info.dynamic_range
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
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
    use slint::platform::{Platform, WindowAdapter};

    struct Offscreen;

    impl Platform for Offscreen {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
        }
    }

    /// A 4K film from a 1080p UI, with a new signal in the same switch: its
    /// frames are for the new mode, not for a quarter of the screen.
    #[test]
    fn frames_are_for_the_mode_switched_to() {
        for dolby in [None, Some(DolbyOutput::LowLatency)] {
            let _ = slint::platform::set_platform(Box::new(Offscreen));
            let ui = AppWindow::new().unwrap();
            let (services, player) = Services::recorded();
            let store = Store::open_at(std::env::temp_dir().join("matte-shell-no-settings.toml"));
            let mut s = Shell::new(&ui, services, Rc::new(FakeTv::new("tv")), store);
            assert_eq!(s.display().unwrap().mode.size(), (1920, 1080));
            let info = serde_json::json!({
                "uri": "film", "title": "Film", "duration_ms": 1000, "width": 3840, "height": 2160,
                "frame_rate_num": 24000, "frame_rate_den": 1001, "dynamic_range": "hdr10",
                "audio_tracks": [], "subtitle_tracks": [],
            });
            let info: MediaInfo = serde_json::from_value(info).unwrap();
            let plan = DisplayPlan {
                mode: Some(matte_ipc::app::WireMode { width: 3840, height: 2160, refresh: 23.976 }),
                hdr: Some(HdrPlan {
                    signal: DynamicRange::Hdr10,
                    name: "HDR".into(),
                    mastering: Default::default(),
                    dolby,
                }),
                ..Default::default()
            };
            s.apply_display_plan(plan, &info);
            let sizes: Vec<_> = player
                .try_iter()
                .filter_map(|c| match c {
                    PlayerCommand::Output { width, height, .. } => Some((width, height)),
                    _ => None,
                })
                .collect();
            assert_eq!(sizes, [(3840, 2160)]);
        }
    }
}
