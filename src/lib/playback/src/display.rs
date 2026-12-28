//! What the display should do for a video: the playback decides, the shell
//! (which owns the display, decision 0002) does it.
//!
//! The refresh-rate policy (decision 0004) and the HDR choice (decision
//! 0013) used to be the shell's; they moved here so that whoever plays gets
//! the right output, with no UI involved. This module only decides: it
//! switches nothing, and the shell tells how each switch went.

use matte_display::modes::{choose_playback_output, PlaybackOutput};
use matte_display::Mode;
use matte_ipc::app::WireMode;
use matte_ipc::{
    DisplayCaps, DisplayPlan, DolbyOutput, DynamicRange, HdrPlan, MediaInfo, VrrPlan,
};
use matte_policy::DisplayPolicy;
use matte_settings::{DolbyVisionMode, FrameRateMatching, HdrMode, ToneMapping};

/// How long to stay in the playback mode after a video when the policy
/// can't say.
const LINGER_SECS: u32 = 8;

/// The user's settings the decision depends on.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub match_frame_rate: FrameRateMatching,
    pub prefer_refresh_multiples: bool,
    pub hdr: HdrMode,
    pub tone_mapping: ToneMapping,
    pub dolby_vision: DolbyVisionMode,
    /// Not a setting: this box can draw this title's standard Dolby Vision
    /// frames (the hardware decodes it, and the engine is there).
    pub dolby_engine: bool,
}

impl From<&matte_settings::Settings> for Settings {
    fn from(s: &matte_settings::Settings) -> Self {
        Self {
            match_frame_rate: s.match_frame_rate,
            prefer_refresh_multiples: s.prefer_refresh_multiples,
            hdr: s.hdr,
            tone_mapping: s.tone_mapping,
            dolby_vision: s.dolby_vision,
            dolby_engine: false,
        }
    }
}

fn mode(m: WireMode) -> Mode {
    Mode::new(m.width, m.height, m.refresh)
}

fn wire(m: Mode) -> WireMode {
    WireMode {
        width: m.width,
        height: m.height,
        refresh: m.refresh,
    }
}

/// The plan for `info` on a display that can do `caps` (None: no display
/// owned, as in a desktop window: nothing to switch).
pub fn plan(
    info: &MediaInfo,
    caps: Option<&DisplayCaps>,
    policy: Option<&DisplayPolicy>,
    settings: Settings,
) -> DisplayPlan {
    let mut plan = DisplayPlan {
        linger_secs: policy.map_or(LINGER_SECS, |p| p.refresh_matching.linger_secs),
        ..Default::default()
    };
    // Sound only: the display stays as it is.
    if info.width == 0 {
        return plan;
    }
    rate(&mut plan, info, caps, policy, settings);
    if !dolby(&mut plan, info, caps, settings) {
        hdr(&mut plan, info, caps, settings);
    }
    plan
}

/// The mode for this video's frame rate, or VRR, or staying put.
fn rate(
    plan: &mut DisplayPlan,
    info: &MediaInfo,
    caps: Option<&DisplayCaps>,
    policy: Option<&DisplayPolicy>,
    s: Settings,
) {
    let fps = info.frame_rate();
    let (Some(policy), Some(caps)) = (policy, caps) else {
        log::info!("playback: {fps:.3} fps content; no display owned, no mode switch");
        plan.rate_note = matte_i18n::tr!("None");
        return;
    };
    let mut offered: Vec<Mode> = caps.offered.iter().copied().map(mode).collect();
    let current = mode(caps.current);
    // Keep the panel at its native size during playback, including when
    // a 4K source would otherwise trigger a switch to an oversize input.
    if matte_display::modes::native_ui_mode(policy, &offered, caps.native)
        .is_some_and(|m| m.size() == current.size())
    {
        offered.retain(|m| m.size() == current.size());
    }
    let size = (info.width, info.height);
    match choose_playback_output(
        policy,
        s.match_frame_rate,
        s.prefer_refresh_multiples,
        &offered,
        current,
        caps.vrr,
        fps,
        size,
    ) {
        PlaybackOutput::Mode(m) => plan.mode = Some(wire(m)),
        PlaybackOutput::Vrr { refresh, repeat } => plan.vrr = Some(VrrPlan { refresh, repeat }),
        PlaybackOutput::Stay => {
            let why = match (s.match_frame_rate, caps.tv_vrr, caps.gpu_vrr) {
                (FrameRateMatching::SeamlessOnly, false, _) => {
                    matte_i18n::tr!(" (seamless: the TV declares no VRR range)")
                }
                (FrameRateMatching::SeamlessOnly, true, false) => {
                    matte_i18n::tr!(" (seamless: the GPU driver can't do VRR on this output)")
                }
                _ => String::new(),
            };
            plan.rate_note = match s.match_frame_rate {
                FrameRateMatching::Off => matte_i18n::tr!("None (setting Off)"),
                _ => matte_i18n::tr!("None"),
            };
            log::info!(
                "playback: staying at {} for {fps:.3} fps content (setting: {}){why}",
                current.label(),
                s.match_frame_rate.label()
            );
        }
    }
}

/// Dolby Vision video as Dolby Vision (decision 0070), if HDR is Auto and
/// the TV and this box can; false: as any other video.
fn dolby(
    plan: &mut DisplayPlan,
    info: &MediaInfo,
    caps: Option<&DisplayCaps>,
    s: Settings,
) -> bool {
    let (Some(dv), Some(caps)) = (info.dolby_vision, caps) else {
        return false;
    };
    let Some(takes) = &caps.dolby else {
        return false;
    };
    let ways: &[DolbyOutput] = match (s.hdr, s.dolby_vision) {
        (HdrMode::Off, _) | (_, DolbyVisionMode::Off) => return false,
        (_, DolbyVisionMode::Auto) => takes,
        (_, DolbyVisionMode::Standard) => &[DolbyOutput::Standard],
        (_, DolbyVisionMode::LowLatency) => &[DolbyOutput::LowLatency],
    };
    let profile = dv.profile;
    for &way in ways {
        let no = match way {
            DolbyOutput::Standard if !s.dolby_engine => Some("this box can't draw its frames"),
            DolbyOutput::Standard if dv.fel => {
                Some("its enhancement layer (FEL) isn't decoded")
            }
            DolbyOutput::Standard => {
                // The frames carry the signal: they are never scaled.
                match dolby_mode(info, caps, plan.mode) {
                    Some(m) if plan.mode.unwrap_or(caps.current) != m => {
                        plan.mode = Some(m);
                        plan.vrr = None;
                        None
                    }
                    Some(_) => None,
                    None => Some("the TV has no mode of the video's size"),
                }
            }
            // The base layer as it is: PQ only.
            DolbyOutput::LowLatency if info.dynamic_range != DynamicRange::Hdr10 => {
                Some("its base layer isn't HDR10")
            }
            DolbyOutput::LowLatency => None,
        };
        if let Some(no) = no {
            log::info!("playback: Dolby Vision profile {profile} not sent as {way:?}: {no}");
            continue;
        }
        log::info!("playback: Dolby Vision profile {profile} sent as {way:?}");
        plan.hdr = Some(HdrPlan {
            signal: info.dynamic_range,
            name: "Dolby Vision".into(),
            mastering: info.mastering.unwrap_or_default(),
            dolby: Some(way),
        });
        return true;
    }
    false
}

/// The mode for frames of the video's own size: the one it plays in anyway
/// if it is as wide and high enough (a film cut to its picture gets its
/// bars back), else the lowest such one at the same rate.
fn dolby_mode(info: &MediaInfo, caps: &DisplayCaps, planned: Option<WireMode>) -> Option<WireMode> {
    let now = planned.unwrap_or(caps.current);
    let fits = |m: &WireMode| m.width == info.width && m.height >= info.height;
    if fits(&now) {
        return Some(now);
    }
    let modes = caps.offered.iter().copied().filter(fits);
    modes
        .filter(|m| mode(*m).same_rate(now.refresh))
        .min_by_key(|m| m.height)
}

/// HDR10 or HLG as the video is, if HDR is Auto and the TV and the GPU can
/// take it; else SDR and the video is tone-mapped.
fn hdr(plan: &mut DisplayPlan, info: &MediaInfo, caps: Option<&DisplayCaps>, s: Settings) {
    let (signal, takes, name) = match (info.dynamic_range, caps) {
        (DynamicRange::Sdr, _) => return,
        (DynamicRange::Hdr10, c) => (DynamicRange::Hdr10, c.map(|c| c.hdr_pq), "HDR10"),
        (DynamicRange::Hlg, c) => (DynamicRange::Hlg, c.map(|c| c.hdr_hlg), "HLG"),
    };
    let tone = s.tone_mapping.label();
    let mut sdr = |why: String| {
        log::info!("playback: HDR video shown in SDR ({why}), tone-mapped: {tone}");
        plan.signal_note = matte_i18n::tr!("SDR · 8-bit RGB · HDR video tone-mapped: {}", why);
    };
    if s.hdr == HdrMode::Off {
        return sdr(matte_i18n::tr!("HDR is Off"));
    }
    // Without a display of ours there is no signal to choose.
    let (Some(caps), Some(takes)) = (caps, takes) else {
        return;
    };
    if let Some(why) = &caps.hdr_unavailable {
        return sdr(why.clone());
    }
    if !takes {
        return sdr(matte_i18n::tr!("the TV doesn't accept {}", name));
    }
    plan.hdr = Some(HdrPlan {
        signal,
        name: name.into(),
        mastering: info.mastering.unwrap_or_default(),
        dolby: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use matte_ipc::HdrMastering;
    use std::path::Path;

    fn policy() -> DisplayPolicy {
        DisplayPolicy::load_from(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../policy/display-modes.toml"),
        )
        .unwrap()
    }

    fn wm(w: u32, h: u32, hz: f64) -> WireMode {
        WireMode {
            width: w,
            height: h,
            refresh: hz,
        }
    }

    fn caps() -> DisplayCaps {
        let mut offered = vec![];
        for r in [23.976, 24.0, 50.0, 59.94, 60.0] {
            offered.push(wm(1920, 1080, r));
        }
        DisplayCaps {
            offered,
            current: wm(1920, 1080, 60.0),
            native: None,
            vrr: None,
            tv_vrr: false,
            gpu_vrr: false,
            hdr_pq: true,
            hdr_hlg: false,
            hdr_unavailable: None,
            dolby: None,
            render_node: None,
            card_node: None,
            plane_formats: Vec::new(),
        }
    }

    fn settings() -> Settings {
        Settings {
            match_frame_rate: FrameRateMatching::Always,
            prefer_refresh_multiples: false,
            hdr: HdrMode::Auto,
            tone_mapping: ToneMapping::Natural,
            dolby_vision: DolbyVisionMode::Auto,
            dolby_engine: true,
        }
    }

    fn info(fps: (u32, u32), range: DynamicRange) -> MediaInfo {
        MediaInfo {
            uri: "file:///a.mkv".into(),
            title: "A".into(),
            duration_ms: 1000,
            width: 1920,
            height: 1080,
            frame_rate_num: fps.0,
            frame_rate_den: fps.1,
            dynamic_range: range,
            mastering: None,
            dolby_vision: None,
            audio_tracks: vec![],
            subtitle_tracks: vec![],
            decoder: String::new(),
            tags: Default::default(),
            cover: None,
            sample_rate: 0,
            sample_bits: 0,
        }
    }

    #[test]
    fn native_panel_keeps_its_size_for_uhd_input() {
        let mut c = caps();
        c.current = wm(2560, 1440, 60.0);
        c.offered.extend([c.current, wm(3840, 2160, 60.0)]);
        let mut video = info((24, 1), DynamicRange::Sdr);
        video.width = 3840;
        video.height = 2160;
        let output = |caps: &DisplayCaps| {
            plan(&video, Some(caps), Some(&policy()), settings()).mode
        };
        assert_eq!(output(&c), Some(wm(3840, 2160, 60.0)));
        c.native = Some((2560, 1440));
        assert_eq!(output(&c), None);
        c.current = wm(3840, 2160, 60.0);
        assert_eq!(output(&c), None);
    }

    #[test]
    fn film_switches_to_its_exact_rate() {
        let p = plan(
            &info((24000, 1001), DynamicRange::Sdr),
            Some(&caps()),
            Some(&policy()),
            settings(),
        );
        assert_eq!(p.mode, Some(wm(1920, 1080, 23.976)));
        assert_eq!(p.hdr, None);
        assert_eq!(p.linger_secs, policy().refresh_matching.linger_secs);
    }

    #[test]
    fn off_or_matching_stays_and_says_so() {
        let off = Settings {
            match_frame_rate: FrameRateMatching::Off,
            prefer_refresh_multiples: false,
            ..settings()
        };
        let p = plan(
            &info((24, 1), DynamicRange::Sdr),
            Some(&caps()),
            Some(&policy()),
            off,
        );
        assert_eq!(
            (p.mode, p.vrr, p.rate_note.as_str()),
            (None, None, "None (setting Off)")
        );
        let p = plan(
            &info((60, 1), DynamicRange::Sdr),
            Some(&caps()),
            Some(&policy()),
            settings(),
        );
        assert_eq!((p.mode, p.rate_note.as_str()), (None, "None"));
    }

    #[test]
    fn seamless_asks_for_vrr_not_a_mode() {
        let mut c = caps();
        c.vrr = Some((48.0, 120.0));
        let s = Settings {
            match_frame_rate: FrameRateMatching::SeamlessOnly,
            prefer_refresh_multiples: false,
            ..settings()
        };
        let p = plan(
            &info((24, 1), DynamicRange::Sdr),
            Some(&c),
            Some(&policy()),
            s,
        );
        assert_eq!(p.mode, None);
        assert_eq!(
            p.vrr,
            Some(VrrPlan {
                refresh: 48.0,
                repeat: 2
            })
        );
    }

    #[test]
    fn no_display_no_switch() {
        let p = plan(
            &info((24, 1), DynamicRange::Hdr10),
            None,
            Some(&policy()),
            settings(),
        );
        assert_eq!((p.mode, p.vrr, p.hdr), (None, None, None));
        assert_eq!(p.rate_note, "None");
        // Sound only: nothing at all.
        let mut i = info((0, 1), DynamicRange::Sdr);
        i.width = 0;
        assert_eq!(
            plan(&i, Some(&caps()), Some(&policy()), settings()).rate_note,
            ""
        );
    }

    #[test]
    fn hdr_follows_the_video_when_the_tv_takes_it() {
        let mut i = info((24, 1), DynamicRange::Hdr10);
        i.mastering = Some(HdrMastering {
            max_nits: 1000.0,
            ..Default::default()
        });
        let p = plan(&i, Some(&caps()), Some(&policy()), settings());
        let h = p.hdr.unwrap();
        assert_eq!(
            (h.signal, h.name.as_str(), h.mastering.max_nits),
            (DynamicRange::Hdr10, "HDR10", 1000.0)
        );
        assert_eq!(p.signal_note, "");
    }

    /// A 1080p Dolby Vision film of `profile` on a TV taking it as `takes`.
    fn dolby_plan(
        (profile, compatibility, fel): (u8, u8, bool),
        range: DynamicRange,
        takes: &[DolbyOutput],
        s: Settings,
    ) -> Option<(Option<DolbyOutput>, String)> {
        let mut i = info((24000, 1001), range);
        i.dolby_vision = Some(matte_ipc::DolbyVision {
            profile,
            compatibility,
            fel,
        });
        let mut c = caps();
        c.dolby = Some(takes.to_vec());
        let p = plan(&i, Some(&c), Some(&policy()), s);
        // The rate is matched whatever the signal.
        assert_eq!(p.mode, Some(wm(1920, 1080, 23.976)));
        p.hdr.map(|h| (h.dolby, h.name))
    }

    #[test]
    fn dolby_vision_goes_as_the_tv_takes_it() {
        use DolbyOutput::*;
        let dv = |way| Some((Some(way), "Dolby Vision".to_string()));
        let hdr10 = Some((None, "HDR10".to_string()));
        let p81 = (8, 1, false);
        let pq = DynamicRange::Hdr10;
        let s = settings();
        assert_eq!(dolby_plan(p81, pq, &[Standard, LowLatency], s), dv(Standard));
        assert_eq!(dolby_plan(p81, pq, &[LowLatency], s), dv(LowLatency));
        assert_eq!(dolby_plan(p81, pq, &[], s), hdr10);
        // Without the engine, or with a layer that isn't decoded, the
        // standard kind can't be drawn.
        let no_engine = Settings {
            dolby_engine: false,
            ..s
        };
        assert_eq!(dolby_plan(p81, pq, &[Standard], no_engine), hdr10);
        assert_eq!(
            dolby_plan(p81, pq, &[Standard, LowLatency], no_engine),
            dv(LowLatency)
        );
        assert_eq!(dolby_plan((7, 6, true), pq, &[Standard], s), hdr10);
        assert_eq!(dolby_plan((7, 6, false), pq, &[Standard], s), dv(Standard));
        // Profile 5 has no HDR10 in it: the engine only.
        let sdr = DynamicRange::Sdr;
        assert_eq!(dolby_plan((5, 0, false), sdr, &[Standard], s), dv(Standard));
        assert_eq!(dolby_plan((5, 0, false), sdr, &[LowLatency], s), None);
    }

    #[test]
    fn dolby_vision_can_be_forced_or_off() {
        use DolbyOutput::*;
        let set = |dolby_vision| Settings {
            dolby_vision,
            ..settings()
        };
        let way = |takes: &[DolbyOutput], m| {
            dolby_plan((8, 1, false), DynamicRange::Hdr10, takes, set(m)).unwrap().0
        };
        assert_eq!(way(&[LowLatency], DolbyVisionMode::Standard), Some(Standard));
        assert_eq!(way(&[], DolbyVisionMode::LowLatency), Some(LowLatency));
        assert_eq!(way(&[Standard, LowLatency], DolbyVisionMode::Off), None);
    }

    #[test]
    fn dolby_vision_frames_get_a_mode_of_their_size() {
        // A 4K TV in 1080p menus, matching off: a film cut to its picture.
        let mut c = caps();
        c.offered.push(wm(3840, 2160, 60.0));
        c.dolby = Some(vec![DolbyOutput::Standard]);
        let mut i = info((24, 1), DynamicRange::Hdr10);
        (i.width, i.height) = (3840, 1600);
        i.dolby_vision = Some(matte_ipc::DolbyVision {
            profile: 8,
            compatibility: 1,
            fel: false,
        });
        let s = Settings {
            match_frame_rate: FrameRateMatching::Off,
            ..settings()
        };
        let p = plan(&i, Some(&c), Some(&policy()), s);
        assert_eq!(p.mode, Some(wm(3840, 2160, 60.0)));
        assert_eq!(p.hdr.unwrap().dolby, Some(DolbyOutput::Standard));
        // No such mode: HDR10, scaled.
        i.width = 2560;
        let p = plan(&i, Some(&c), Some(&policy()), s);
        assert_eq!((p.mode, p.hdr.unwrap().dolby), (None, None));
    }

    #[test]
    fn hdr_falls_back_to_sdr_and_says_why() {
        let note = |c: &DisplayCaps, s: Settings, range| {
            plan(&info((24, 1), range), Some(c), Some(&policy()), s).signal_note
        };
        let off = Settings {
            hdr: HdrMode::Off,
            ..settings()
        };
        assert!(note(&caps(), off, DynamicRange::Hdr10).ends_with("HDR is Off"));
        // The TV takes HDR10 but not HLG.
        assert!(note(&caps(), settings(), DynamicRange::Hlg).ends_with("the TV doesn't accept HLG"));
        let mut c = caps();
        c.hdr_unavailable = Some("the driver can't".into());
        assert!(note(&c, settings(), DynamicRange::Hdr10).ends_with("the driver can't"));
        // SDR video needs no note.
        assert_eq!(note(&c, settings(), DynamicRange::Sdr), "");
    }
}
