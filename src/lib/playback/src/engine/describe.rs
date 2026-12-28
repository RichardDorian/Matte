//! What a title is, as the session and the shell see it: its
//! description and tracks.

use super::*;

/// What the title opened from `uri` is. `live`: a stream made in real time.
pub(super) fn describe(media: &Pipeline, uri: &str, live: bool) -> Description {
    let remote = is_remote(uri);
    let path = uri.strip_prefix("file://").unwrap_or(uri);
    let tracks = media.tracks();
    let i = media.info();
    let duration_us = i.duration_us;
    let title = i
        .title
        .clone()
        .or_else(|| {
            std::path::Path::new(path)
                .file_stem()
                .filter(|_| !remote)
                .map(|s| s.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| matte_i18n::tr!("Untitled"));
    let (fps_num, fps_den) = i.fps;
    let decoder = if i.video.is_some() {
        format!(
            "{} ({})",
            i.video_codec,
            if i.hw { "GPU" } else { "software" }
        )
    } else {
        String::new()
    };
    // Music: what it is and its cover art. A live stream has none.
    let (tags, cover) = if i.video.is_none() && !live {
        let m = media.music();
        (
            matte_media::tags::parse(&m.tags()),
            music::Cover::of(m, (!remote).then(|| std::path::Path::new(path))),
        )
    } else {
        Default::default()
    };
    let info = MediaInfo {
        uri: uri.into(),
        title,
        duration_ms: duration_us.map(|d| d as u64 / 1000).unwrap_or(0),
        width: i.video.map(|v| v.0).unwrap_or(0),
        height: i.video.map(|v| v.1).unwrap_or(0),
        frame_rate_num: fps_num,
        frame_rate_den: fps_den.max(1),
        dynamic_range: match i.transfer {
            Transfer::Pq => DynamicRange::Hdr10,
            Transfer::Hlg => DynamicRange::Hlg,
            Transfer::Sdr => DynamicRange::Sdr,
        },
        mastering: i.mastering.map(|m| HdrMastering {
            primaries: m.primaries,
            white: m.white,
            max_nits: m.max_nits,
            min_nits: m.min_nits,
            max_cll: m.max_cll,
            max_fall: m.max_fall,
        }),
        dolby_vision: i.dolby.map(|d| matte_ipc::DolbyVision {
            profile: d.profile,
            compatibility: d.compatibility,
            fel: d.fel,
        }),
        audio_tracks: tracks.iter().filter(|t| t.audio).map(to_track).collect(),
        subtitle_tracks: tracks.iter().filter(|t| !t.audio).map(to_track).collect(),
        decoder,
        tags,
        sample_rate: i.audio.as_ref().map_or(0, |a| a.2),
        sample_bits: i.details.audio_bits,
        cover: cover.as_ref().map(|c| c.path().to_string_lossy().into()),
    };
    Description {
        title: 0,
        info,
        duration_us,
        selected: media.selected(),
        cover,
    }
}

/// Forced subtitles: flagged so, or named so (discs often only say it in
/// the title: "Sous-titres français forcés").
pub(super) fn is_forced(t: &matte_av::Track) -> bool {
    let title = t.title.as_deref().unwrap_or("").to_lowercase();
    t.forced
        || ["forced", "forcé", "forzad", "erzwungen", "forçad"]
            .iter()
            .any(|w| title.contains(w))
}

pub(super) fn to_track(t: &matte_av::Track) -> Track {
    Track {
        index: t.id,
        codec: t.codec.clone(),
        language: t.language.clone(),
        channels: t.channels,
        title: t.title.clone(),
        default: t.default,
        forced: is_forced(t),
        hearing_impaired: t.hearing_impaired,
        bitmap: t.bitmap,
    }
}
