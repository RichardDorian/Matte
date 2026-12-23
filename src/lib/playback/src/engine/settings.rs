//! What the settings and the board's policy say for a title: which video
//! the CPU decodes (and the words when it must not), the subtitles' look.

use super::*;

/// Video the CPU may decode (decision 0063), as the settings and the
/// board's policy say when a title opens.
pub(super) fn software_video() -> matte_av::SoftwareVideo {
    let mut settings = matte_settings::Reader::new();
    let s = settings.get();
    software_video_for(
        s.software_decoding,
        s.no_software_codecs.as_deref(),
        matte_policy::VideoDecoderPolicy::load(),
    )
}

/// What `mode` lets the CPU decode, with the viewer's list (`chosen`) and
/// the board's policy. A policy that can't be read lists nothing.
pub(super) fn software_video_for(
    mode: matte_settings::SoftwareDecoding,
    chosen: Option<&[String]>,
    policy: Result<matte_policy::VideoDecoderPolicy, matte_policy::PolicyError>,
) -> matte_av::SoftwareVideo {
    use matte_av::SoftwareVideo as V;
    use matte_settings::SoftwareDecoding as S;
    match mode {
        S::Allowed => V::Allowed,
        S::Disallowed => V::Refused,
        S::Partial => match policy {
            Ok(p) => match p.no_software_in_effect(chosen) {
                [] => V::Allowed,
                codecs => V::RefusedFor(codecs.to_vec()),
            },
            Err(e) => {
                log::warn!("video decoders: {e}; the CPU decodes any video");
                V::Allowed
            }
        },
    }
}

/// The event for title `title` that can't be played, `message` saying why; with
/// words for the viewer when they can do something about it: video the
/// CPU must not decode (decision 0063).
pub(super) fn cant_play(message: &str, title: u64) -> PlayerEvent {
    PlayerEvent::Error {
        message: format!("Can't play this: {message}"),
        plain: matte_av::software_refused(message).map(software_refused_words),
        title,
    }
}

/// What the viewer reads when a video of `codec` (FFmpeg's name) isn't
/// played: no hardware decoder takes it, and the CPU must not decode it.
pub(super) fn software_refused_words(codec: &str) -> String {
    format!(
        "{} video can't be decoded in hardware here, and software decoding is off for it \
         (Settings > Picture > Advanced).",
        matte_policy::codec_label(codec)
    )
}

/// The viewer's look for subtitles, from the settings.
pub(super) fn subtitle_style(s: &matte_settings::Settings) -> matte_av::SubtitleStyle {
    use matte_av::SubtitleBackground as B;
    use matte_settings::SubtitleBackground as S;
    matte_av::SubtitleStyle {
        scale: s.subtitle_size.scale(),
        rgb: s.subtitle_colour.rgb(),
        background: match s.subtitle_background {
            S::Outline => B::Outline,
            S::Shadow => B::Shadow,
            S::SemiTransparent => B::SemiTransparentBox,
            S::Black => B::Box,
        },
        hdr_white_nits: s.subtitle_hdr_brightness.nits(),
    }
}

/// The font for text subtitles: the UI's (Inter), installed with the
/// player; `MATTE_FONT_DIR` in development.
pub(super) fn subtitle_font() -> Option<String> {
    let dir = std::env::var("MATTE_FONT_DIR").unwrap_or_else(|_| "/usr/share/matte/fonts".into());
    let f = std::path::Path::new(&dir).join("Inter-Variable.ttf");
    f.exists().then(|| f.to_string_lossy().into_owned())
}
