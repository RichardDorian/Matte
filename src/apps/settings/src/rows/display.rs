//! The Display page.

use super::*;

impl Settings {
    pub(crate) fn display_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let s = self.store.get();
        let disp = self.display();
        let mut rows = Rows::default();

        let value = match (&disp, s.ui_resolution) {
            (Some(d), None) => tr!("Auto · {}", d.ui_mode.size_label()),
            (Some(d), Some(_)) => d.ui_mode.size_label(),
            (None, None) => tr!("Auto"),
            (None, Some((w, h))) => Mode::new(w, h, 0.0).size_label(),
        };
        let r = rows.push(RowId::Resolution, tr!("Resolution"), value);
        r.header = tr!("PICTURE").into();
        r.description = tr!("From the ones your TV offers.").into();

        let value = match (&disp, s.ui_refresh_hz) {
            (Some(d), None) => tr!("Auto · {}", d.ui_mode.rate_label()),
            (Some(d), Some(_)) => d.ui_mode.rate_label(),
            (None, None) => tr!("Auto"),
            (None, Some(hz)) => Mode::new(0, 0, hz).rate_label(),
        };
        rows.push(RowId::RefreshRate, tr!("Refresh rate"), value)
            .description = tr!("Video may switch to its own rate, then back.").into();

        let hdr = self.effective_hdr();
        let r = rows.push(RowId::Choice(ChoiceKind::Hdr), "HDR", hdr.label());
        r.header = tr!("VIDEO").into();
        r.description = match hdr {
            HdrMode::Auto => tr!("HDR only while HDR video plays. Menus stay SDR."),
            HdrMode::Off => tr!("Never switch the TV to HDR; HDR video is tone-mapped."),
        }
        .into();

        let matching = self.effective_frame_rate_matching();
        let at = disp
            .as_ref()
            .map(|d| d.ui_mode.rate_label())
            .unwrap_or_else(|| tr!("the refresh rate above"));
        rows.push(
            RowId::Choice(ChoiceKind::FrameRate),
            tr!("Match content frame rate"),
            matching.label(),
        )
        .description = match matching {
            FrameRateMatching::Always => {
                tr!("The TV follows the video. It blanks for a moment.")
            }
            FrameRateMatching::SeamlessOnly => {
                tr!("Follows the video with VRR, without blanking.")
            }
            FrameRateMatching::Off => tr!("Video plays at {}, the refresh rate above.", at),
        }
        .into();
        if let Some(d) = &disp {
            let hdr = match (d.hdr_pq, d.hdr_hlg) {
                (true, true) => "HDR10, HLG".into(),
                (true, false) => "HDR10".into(),
                (false, true) => "HLG".into(),
                _ => tr!("SDR only"),
            };
            let vrr = match (d.tv_vrr, d.vrr_capable) {
                (Some((lo, hi)), true) => tr!(" · VRR {}–{} Hz", format!("{:.0}", lo), format!("{:.0}", hi)),
                (Some((lo, hi)), false) => {
                    tr!(" · VRR {}–{} Hz (not usable with this GPU)", format!("{:.0}", lo), format!("{:.0}", hi))
                }
                (None, _) => " · no VRR".into(),
            };
            let r = rows.info(
                "TV",
                d.tv_name.clone().unwrap_or_else(|| d.connector.clone()),
            );
            r.header = "TV".into();
            r.description = trn!(
                "{0} · {n} mode offered · {1}{2}" | "{0} · {n} modes offered · {1}{2}" % d.offered.len(),
                d.connector,
                hdr,
                vrr
            )
            .into();
        }

        let r = rows.info(
            "HDMI-CEC",
            match &self.cec {
                Some(CecStatus {
                    adapter: Some(a),
                    physical_address,
                    ..
                }) => {
                    format!(
                        "{a} · {}",
                        physical_address
                            .clone()
                            .unwrap_or_else(|| "no address".into())
                    )
                }
                Some(_) => tr!("No CEC adapter"),
                None => tr!("Service not running"),
            },
        );
        if disp.is_none() {
            r.header = "TV".into();
        }
        r.description = tr!("The link that lets the TV's remote and power reach the box.").into();
        let r = rows.push(RowId::TakeOverInput, tr!("Wake switches TV input"), "");
        r.kind = kind::SWITCH;
        r.on = s.cec_take_over_input;
        r.description = tr!("When the box wakes, also switch the TV to this input.").into();
        // Last: nobody needs it every day.
        let r = rows.push(RowId::DisplayAdvanced, tr!("Advanced"), "");
        r.header = tr!("MORE").into();
        r.description =
            tr!("Tone mapping, refresh rate multiples, software decoding, sleep with the TV").into();
        rows.finish()
    }

    /// Display > Advanced: what hardly anyone needs to change.
    pub(crate) fn display_advanced_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let s = self.store.get();
        let mut rows = Rows::default();

        let tone = s.tone_mapping;
        let r = rows.push(
            RowId::Choice(ChoiceKind::ToneMapping),
            tr!("Tone mapping"),
            tone.label(),
        );
        r.header = tr!("VIDEO").into();
        r.description = tone_mapping_description(tone).into();

        let matching = self.effective_frame_rate_matching();
        let r = rows.push(
            RowId::PreferRefreshMultiples,
            tr!("Prefer refresh rate multiples"),
            "",
        );
        r.kind = kind::SWITCH;
        r.disabled = matching == FrameRateMatching::Off;
        // Greyed out, it does nothing: shown off, whatever is saved.
        r.on = s.prefer_refresh_multiples && !r.disabled;
        r.description = if r.disabled {
            tr!("Needs Match content frame rate.")
        } else if r.on {
            tr!("24 fps plays at 72 or 120 Hz if the TV offers it: menus stay smooth.")
        } else {
            tr!("Video plays at its own rate, even 24 Hz, where menus stutter.")
        }
        .into();

        let r = rows.push(RowId::FollowTvStandby, tr!("Sleep when the TV turns off"), "");
        r.header = "TV".into();
        r.kind = kind::SWITCH;
        r.on = s.cec_follow_tv_standby;
        r.description = tr!("When the TV goes to standby, the box goes to sleep too.").into();

        // Decision 0063: the CPU decodes what the hardware can't, or not.
        let (no_software, viewer_sets) = self.no_software();
        let mode = s.software_decoding;
        let r = rows.push(
            RowId::Choice(ChoiceKind::SoftwareDecoding),
            tr!("Software video decoding"),
            mode.label(),
        );
        r.header = tr!("DECODING").into();
        r.description = software_decoding_description(mode, &no_software).into();
        // A PC: the viewer says which codecs the processor keeps up with.
        if mode == SoftwareDecoding::Partial && viewer_sets {
            for (i, (codec, label)) in matte_policy::SOFTWARE_CODECS.iter().enumerate() {
                let r = rows.push(RowId::SoftwareCodec(codec.to_string()), label, "");
                r.kind = kind::SWITCH;
                r.on = !no_software.iter().any(|c| c == codec);
                if i == 0 {
                    r.header = tr!("SOFTWARE DECODING").into();
                    r.description = tr!("Off: plays only when the hardware decodes it.").into();
                }
            }
        }
        rows.finish()
    }

    /// Display > Advanced is open (Display's only sub-page).
    pub(crate) fn display_advanced_open(&self) -> bool {
        self.nav.settings_cat == CAT_DISPLAY && self.nav.sub_depth() > 0
    }
}
