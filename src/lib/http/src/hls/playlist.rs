//! Playlists (RFC 8216) read: a master playlist's variants, a media
//! playlist's segments, and the variant chosen to play.

use std::collections::HashMap;

/// Variants taller than this aren't chosen when others are offered.
pub(super) const MAX_HEIGHT: u32 = 2160;

#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub uri: String,
    pub bandwidth: u64,
    pub resolution: Option<(u32, u32)>,
    pub codecs: String,
    /// Its sound is in another playlist (`AUDIO` names a group whose
    /// renditions have a URI).
    pub separate_audio: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Key {
    /// "AES-128"; "NONE" isn't kept.
    pub method: String,
    pub uri: String,
    pub iv: Option<[u8; 16]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub uri: String,
    pub sequence: u64,
    pub duration: f64,
    /// `EXT-X-BYTERANGE`: (length, offset).
    pub range: Option<(u64, u64)>,
    pub key: Option<Key>,
    /// The initialisation section before it (`EXT-X-MAP`): its URI and
    /// range.
    pub map: Option<(String, Option<(u64, u64)>)>,
    pub discontinuity: bool,
    /// What `EXTINF` says after its duration: "live" for Twitch's own
    /// segments, something else for the ads it splices in.
    pub title: String,
}

impl Segment {
    /// One of the ads Twitch splices into a channel: its own
    /// initialisation section and times, which the stream the channel is
    /// read as can't take in.
    pub fn is_twitch_ad(&self, media: &Media) -> bool {
        media.twitch && !self.title.is_empty() && self.title != "live"
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Media {
    pub target_duration: f64,
    pub segments: Vec<Segment>,
    /// `EXT-X-ENDLIST`: nothing will be added.
    pub ended: bool,
    /// `EXT-X-PLAYLIST-TYPE:EVENT`: segments are only added at its end.
    pub event: bool,
    /// One of Twitch's, which has tags of its own.
    pub twitch: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Playlist {
    Master(Vec<Variant>),
    Media(Media),
}

/// `KEY=VALUE,KEY="VALUE, with commas"`.
fn attributes(s: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut rest = s.trim();
    while !rest.is_empty() {
        let Some((key, after)) = rest.split_once('=') else {
            break;
        };
        let (value, after) = if let Some(q) = after.strip_prefix('"') {
            match q.find('"') {
                Some(e) => (&q[..e], q[e + 1..].trim_start_matches(',')),
                None => (q, ""),
            }
        } else {
            match after.find(',') {
                Some(e) => (&after[..e], &after[e + 1..]),
                None => (after, ""),
            }
        };
        out.insert(key.trim().to_ascii_uppercase(), value.to_string());
        rest = after.trim_start();
    }
    out
}

/// "1000@200" or "1000" (after `last_end`): (length, offset).
fn byterange(s: &str, last_end: u64) -> Option<(u64, u64)> {
    let (len, off) = match s.split_once('@') {
        Some((l, o)) => (l.trim().parse().ok()?, o.trim().parse().ok()?),
        None => (s.trim().parse().ok()?, last_end),
    };
    Some((len, off))
}

fn iv(s: &str) -> Option<[u8; 16]> {
    let hex = s
        .trim()
        .strip_prefix("0x")
        .or_else(|| s.trim().strip_prefix("0X"))?;
    let hex = format!("{hex:0>32}");
    let mut out = [0u8; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// Read a playlist; its URIs resolved against `base` (where it came from).
pub fn parse(text: &str, base: &url::Url) -> Result<Playlist, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next() != Some("#EXTM3U") {
        return Err("not an HLS playlist".into());
    }
    let resolve = |u: &str| -> Result<String, String> {
        base.join(u)
            .map(|u| u.to_string())
            .map_err(|e| format!("a bad address in the playlist: {e}"))
    };
    let mut variants = Vec::new();
    let mut audio_with_uri: Vec<String> = Vec::new();
    let mut pending_variant: Option<HashMap<String, String>> = None;
    let mut media = Media::default();
    let mut sequence = 0u64;
    let mut duration = 0.0;
    let mut title = String::new();
    let mut range = None;
    let mut last_end = 0u64;
    let mut key: Option<Key> = None;
    let mut map = None;
    let mut discontinuity = false;
    let mut is_media = false;
    for line in lines {
        if let Some(tag) = line.strip_prefix('#') {
            let (name, value) = tag.split_once(':').unwrap_or((tag, ""));
            match name {
                "EXT-X-STREAM-INF" => pending_variant = Some(attributes(value)),
                "EXT-X-MEDIA" => {
                    let a = attributes(value);
                    if a.get("TYPE").map(String::as_str) == Some("AUDIO") && a.contains_key("URI") {
                        if let Some(g) = a.get("GROUP-ID") {
                            audio_with_uri.push(g.clone());
                        }
                    }
                }
                "EXT-X-TARGETDURATION" => {
                    is_media = true;
                    media.target_duration = value.trim().parse().unwrap_or(6.0);
                }
                "EXT-X-MEDIA-SEQUENCE" => sequence = value.trim().parse().unwrap_or(0),
                "EXTINF" => {
                    is_media = true;
                    let (d, t) = value.split_once(',').unwrap_or((value, ""));
                    duration = d.trim().parse().unwrap_or(0.0);
                    title = t.trim().to_string();
                }
                "EXT-X-BYTERANGE" => range = byterange(value, last_end),
                "EXT-X-KEY" => {
                    let a = attributes(value);
                    key = match a.get("METHOD").map(String::as_str) {
                        Some("NONE") | None => None,
                        Some(m) => Some(Key {
                            method: m.to_string(),
                            uri: resolve(a.get("URI").map_or("", String::as_str))?,
                            iv: a.get("IV").and_then(|v| iv(v)),
                        }),
                    };
                }
                "EXT-X-MAP" => {
                    let a = attributes(value);
                    if let Some(u) = a.get("URI") {
                        let r = a.get("BYTERANGE").and_then(|r| byterange(r, 0));
                        map = Some((resolve(u)?, r));
                    }
                }
                "EXT-X-DISCONTINUITY" => discontinuity = true,
                "EXT-X-ENDLIST" => media.ended = true,
                "EXT-X-PLAYLIST-TYPE" => media.event = value.trim() == "EVENT",
                "EXT-X-DATERANGE" if value.contains("CLASS=\"twitch-") => media.twitch = true,
                n if n.starts_with("EXT-X-TWITCH-") => media.twitch = true,
                _ => {}
            }
            continue;
        }
        // A URI.
        if let Some(a) = pending_variant.take() {
            variants.push((
                Variant {
                    uri: resolve(line)?,
                    bandwidth: a.get("BANDWIDTH").and_then(|b| b.parse().ok()).unwrap_or(0),
                    resolution: a.get("RESOLUTION").and_then(|r| {
                        let (w, h) = r.split_once(['x', 'X'])?;
                        Some((w.parse().ok()?, h.parse().ok()?))
                    }),
                    codecs: a.get("CODECS").cloned().unwrap_or_default(),
                    separate_audio: false,
                },
                a.get("AUDIO").cloned(),
            ));
            continue;
        }
        if let Some((len, off)) = range {
            last_end = off + len;
        }
        media.segments.push(Segment {
            uri: resolve(line)?,
            sequence,
            duration,
            range: range.take(),
            key: key.clone(),
            map: map.clone(),
            discontinuity: std::mem::take(&mut discontinuity),
            title: std::mem::take(&mut title),
        });
        sequence += 1;
    }
    if !variants.is_empty() && !is_media {
        return Ok(Playlist::Master(
            variants
                .into_iter()
                .map(|(mut v, group)| {
                    v.separate_audio = group.is_some_and(|g| audio_with_uri.contains(&g));
                    v
                })
                .collect(),
        ));
    }
    if media.target_duration <= 0.0 {
        media.target_duration = 6.0;
    }
    Ok(Playlist::Media(media))
}

/// The variant to play: the best one up to 2160 lines whose sound is in
/// it, else the best of those whose sound isn't (then played without).
pub fn choose(variants: &[Variant]) -> Option<&Variant> {
    let fits = |v: &&Variant| v.resolution.is_none_or(|(_, h)| h <= MAX_HEIGHT);
    let best = |muxed: bool| {
        variants
            .iter()
            .filter(fits)
            .filter(|v| v.separate_audio != muxed)
            .max_by_key(|v| v.bandwidth)
    };
    best(true)
        .or_else(|| best(false))
        .or_else(|| variants.iter().max_by_key(|v| v.bandwidth))
}
