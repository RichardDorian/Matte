//! HLS (RFC 8216) read as one stream of bytes, for live TV (decision 0034):
//! the playlist is read and reloaded here, its segments fetched in order,
//! decrypted when they are AES-128, and handed on one after the other, as
//! the bytes of one endless MPEG-TS (or fragmented MP4, after its
//! initialisation section). FFmpeg reads them as it reads any stream, with
//! no network of its own (decision 0024).
//!
//! A live playlist is joined three segments and 10 s from its end, and
//! reloaded once its last segment's duration has passed since the load
//! began; its segments go into a time-shift buffer (`timeshift`), on a
//! time line made of their durations. A playlist with an end (a
//! recording `vod` doesn't read) is read from its start to its end, no
//! faster than it is read. Seeking only moves within what is kept.
//!
//! From a master playlist, the best variant is read first, then a cheaper
//! one as soon as segments come too slowly for it, and a richer one again
//! once several have come fast enough (`Rate`). Variants are moved between
//! by sequence number, from the next segment on.
//!
//! Not yet: sound in a rendition of its own (`EXT-X-MEDIA` with a URI:
//! the variant then plays without it), SAMPLE-AES.

use crate::timeshift::{Buffer, Config};
use crate::{builder, with, Headers};
use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod playlist;
#[cfg(test)]
pub(crate) mod tests;

pub use playlist::*;

/// A playlist that ends is fetched at most this far ahead of the player.
const AHEAD: u64 = 32 << 20;
/// A playlist larger than this is refused.
const PLAYLIST_LIMIT: u64 = 4 << 20;
/// A segment larger than this is refused.
const SEGMENT_LIMIT: u64 = 64 << 20;
/// A live playlist is joined at least this many segments from its end...
const LIVE_EDGE: usize = 3;
/// ...and at least this long: three of Twitch's 2 s segments leave too
/// little to ride out one slow download.
const LIVE_AHEAD: f64 = 10.0;
/// It fails after this long without a new byte.
const GIVE_UP: Duration = Duration::from_secs(30);

/// Whether `url` names an HLS playlist (by its path's extension).
pub fn is_playlist_url(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.to_ascii_lowercase().ends_with(".m3u8")
}

/// Whether `bytes` (the start of an answer) are a playlist.
pub fn is_playlist(bytes: &[u8]) -> bool {
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let start = b
        .iter()
        .position(|c| !c.is_ascii_whitespace())
        .unwrap_or(b.len());
    b[start..].starts_with(b"#EXTM3U")
}

struct Inner {
    headers: Headers,
    agent: ureq::Agent,
    buf: Arc<Buffer>,
}

/// An HLS playlist's segments, one after the other, as a stream.
pub struct Stream {
    inner: Arc<Inner>,
    cancel: crate::stream::Cancel,
}

/// Why fetching stopped.
enum Stop {
    Closed,
    Failed(String),
    /// The server no longer has it (404, 410): no use asking again.
    Gone(String),
}

/// GET `url` (a `range` of it), whole: (its bytes, where it ended up
/// after redirects).
fn get(
    agent: &ureq::Agent,
    headers: &Headers,
    url: &str,
    range: Option<(u64, u64)>,
    limit: u64,
) -> Result<(Vec<u8>, String), Stop> {
    let mut req = with(agent.get(url), headers);
    if let Some((len, off)) = range {
        req = req.set(
            "Range",
            &format!("bytes={off}-{}", off + len.saturating_sub(1)),
        );
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(ureq::Error::Status(401 | 403, _)) => {
            return Err(Stop::Failed("the server refused access".into()))
        }
        Err(ureq::Error::Status(s @ (404 | 410), _)) => {
            return Err(Stop::Gone(format!("the server answered {s}")))
        }
        Err(e) => return Err(Stop::Failed(crate::Error::from(e).to_string())),
    };
    let at = resp.get_url().to_string();
    let mut out = Vec::new();
    resp.into_reader()
        .take(limit + 1)
        .read_to_end(&mut out)
        .map_err(|e| Stop::Failed(e.to_string()))?;
    if out.len() as u64 > limit {
        return Err(Stop::Failed("the server sent too much".into()));
    }
    Ok((out, at))
}

impl Inner {
    fn closed(&self) -> bool {
        self.buf.is_closed()
    }

    fn get(
        &self,
        url: &str,
        range: Option<(u64, u64)>,
        limit: u64,
    ) -> Result<(Vec<u8>, String), Stop> {
        get(&self.agent, &self.headers, url, range, limit)
    }

    /// A segment's bytes, asked again when the network fails: a live one
    /// while it would still play in time (its own duration), one of a
    /// playlist that ends until `GIVE_UP`. Skipping it would jump over its
    /// seconds of picture and sound.
    fn segment(&self, seg: &Segment, ended: bool) -> Result<Vec<u8>, Stop> {
        let started = Instant::now();
        let patience = if ended {
            GIVE_UP
        } else {
            Duration::from_secs_f64(seg.duration.clamp(1.0, 10.0))
        };
        let mut wait = Duration::from_millis(250);
        loop {
            match self.get(&seg.uri, seg.range, SEGMENT_LIMIT) {
                Ok((b, _)) => return Ok(b),
                Err(Stop::Failed(e)) if started.elapsed() + wait < patience => {
                    log::warn!("hls: segment {}: {e}; again", seg.sequence);
                    self.pause(wait)?;
                    wait = (wait * 2).min(Duration::from_secs(2));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// The media playlist at `url`: (it, where it is).
    fn media(&self, url: &str) -> Result<(Media, String), Stop> {
        let (bytes, at) = self.get(url, None, PLAYLIST_LIMIT)?;
        let base = url::Url::parse(&at).map_err(|e| Stop::Failed(e.to_string()))?;
        match parse(&String::from_utf8_lossy(&bytes), &base).map_err(Stop::Failed)? {
            Playlist::Media(m) => Ok((m, at)),
            Playlist::Master(_) => Err(Stop::Failed("a playlist of playlists, twice".into())),
        }
    }

    /// Queue `bytes`, which play for `secs`. A live playlist's never
    /// wait (it comes at its pace); one that ends waits while the player
    /// is far enough behind.
    fn push(&self, bytes: &[u8], secs: f64, ended: bool) -> Result<(), Stop> {
        if ended && !self.buf.wait_room(AHEAD) {
            return Err(Stop::Closed);
        }
        if self.closed() {
            return Err(Stop::Closed);
        }
        self.buf
            .push_timed(bytes, Duration::from_secs_f64(secs.clamp(0.0, 3600.0)));
        Ok(())
    }

    /// Wait `d`, unless the stream is closed first.
    fn pause(&self, d: Duration) -> Result<(), Stop> {
        let until = Instant::now() + d;
        while Instant::now() < until {
            if self.closed() {
                return Err(Stop::Closed);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    /// Fetch the segments of the playlist at `url` for as long as there
    /// are some.
    /// `ladder`: the variants to move between (one for a media playlist),
    /// reading the `at`th first, whose playlist may be read already.
    fn run(&self, ladder: Vec<Variant>, mut at: usize, read: Option<Media>) -> Result<(), Stop> {
        let mut read = read;
        let mut url = ladder[at].uri.clone();
        let bandwidths: Vec<u64> = ladder.iter().map(|v| v.bandwidth).collect();
        let mut rate = Rate::default();
        let mut keys: HashMap<String, [u8; 16]> = HashMap::new();
        let mut next: Option<u64> = None;
        let mut last_map: Option<(String, Option<(u64, u64)>)> = None;
        let mut last_progress = Instant::now();
        let mut failures = 0u32;
        let mut retime = crate::ts::Retime::default();
        let mut retime_mp4 = crate::mp4::Retime::default();
        let mut in_ad = false;
        // Fragmented MP4 read into the stream: each variant has its own
        // initialisation section, and the stream can't take in another.
        let mut read_mp4 = false;
        let mut kept_mp4 = false;
        loop {
            if self.closed() {
                return Err(Stop::Closed);
            }
            let loaded_at = Instant::now();
            let loaded = match read.take() {
                Some(m) => Ok((m, url.clone())),
                None => self.media(&url),
            };
            let (media, _) = match loaded {
                Ok(m) => {
                    failures = 0;
                    m
                }
                // A playlist missing for a moment (a CDN between two
                // copies) is asked again, as one that fails.
                Err(Stop::Failed(e) | Stop::Gone(e)) if last_progress.elapsed() < GIVE_UP => {
                    failures += 1;
                    log::warn!("hls: the playlist: {e}; again");
                    self.pause(Duration::from_millis(500 * failures.min(8) as u64))?;
                    continue;
                }
                Err(e) => return Err(e),
            };
            let segs = &media.segments;
            let last = segs.last().map(|s| s.sequence);
            let start = start(next, segs, media.ended);
            if next.is_none() {
                // Live is as far behind the edge as it was joined.
                let lag: f64 = segs
                    .iter()
                    .filter(|s| s.sequence >= start)
                    .map(|s| s.duration)
                    .sum();
                self.buf.set_lag(lag * 1000.0);
            }
            let mut got_new = false;
            let mut switched = false;
            for seg in segs.iter().filter(|s| s.sequence >= start) {
                if seg.is_twitch_ad(&media) {
                    if !in_ad {
                        log::info!("hls: a Twitch ad from segment {}: left out, the channel goes on after it", seg.sequence);
                        in_ad = true;
                    }
                    retime.gap();
                    retime_mp4.gap();
                    next = Some(seg.sequence + 1);
                    last_progress = Instant::now();
                    got_new = true;
                    continue;
                }
                in_ad = false;
                if seg.discontinuity && next.is_some() {
                    log::info!("hls: a discontinuity at segment {}", seg.sequence);
                }
                let mut init = None;
                if seg.map.is_some() && seg.map != last_map {
                    let (u, r) = seg.map.clone().unwrap();
                    let (b, _) = match self.get(&u, r, SEGMENT_LIMIT) {
                        Ok(b) => b,
                        // Asked again with the playlist, as a segment is.
                        Err(Stop::Failed(e) | Stop::Gone(e))
                            if last_progress.elapsed() < GIVE_UP =>
                        {
                            log::warn!("hls: the initialisation section: {e}; again");
                            break;
                        }
                        Err(e) => return Err(e),
                    };
                    retime_mp4.init(&b);
                    init = Some(b);
                }
                let fetch = Instant::now();
                let bytes = match self.segment(seg, media.ended) {
                    Ok(b) => b,
                    Err(Stop::Failed(e) | Stop::Gone(e)) => {
                        // A live segment can expire between the playlist
                        // and the request, or keep failing: the next one.
                        log::warn!("hls: segment {}: {e}; skipped", seg.sequence);
                        next = Some(seg.sequence + 1);
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                let bytes = self.decrypt(&mut keys, seg, bytes)?;
                let secs = fetch.elapsed().as_secs_f64();
                let ahead = self.buf.ahead_ms() / 1000.0;
                let then = rate.next(&bandwidths, at, bytes.len(), secs, ahead);
                let mp4 = seg.map.is_some();
                let size = bytes.len();
                let switch = |at: usize| {
                    log::info!(
                        "hls: {} b/s from now on, {} b/s before ({size} bytes in {secs:.2} s)",
                        bandwidths[then],
                        bandwidths[at]
                    );
                };
                if then != at && mp4 && !read_mp4 {
                    // Nothing of this variant in the stream yet: the other
                    // one is read from this segment on.
                    switch(at);
                    at = then;
                    url = ladder[at].uri.clone();
                    switched = true;
                    break;
                }
                if let Some(b) = init {
                    self.push(&b, 0.0, media.ended)?;
                    last_map = seg.map.clone();
                }
                let mut bytes = bytes;
                let discontinuity = seg.discontinuity && next.is_some();
                match seg.map {
                    None => retime.segment(&mut bytes, discontinuity, seg.duration),
                    Some(_) => retime_mp4.segment(&mut bytes, discontinuity, seg.duration),
                }
                self.push(&bytes, seg.duration, media.ended)?;
                next = Some(seg.sequence + 1);
                last_progress = Instant::now();
                got_new = true;
                if mp4 {
                    read_mp4 = true;
                    if then != at && !kept_mp4 {
                        log::info!(
                            "hls: fragmented MP4, an initialisation section for each variant: stays at {} b/s",
                            bandwidths[at]
                        );
                        kept_mp4 = true;
                    }
                    continue;
                }
                if then != at {
                    switch(at);
                    at = then;
                    url = ladder[at].uri.clone();
                    // Its own playlist, from the same segment on.
                    switched = true;
                    break;
                }
            }
            if next.is_none() {
                next = Some(start);
            }
            if media.ended && last.is_none_or(|l| next.unwrap_or(0) > l) {
                return Ok(());
            }
            if last_progress.elapsed() > GIVE_UP {
                return Err(Stop::Failed("the channel stopped sending".into()));
            }
            if switched {
                continue;
            }
            // Reloaded once the last segment's time has passed since this
            // load began, half that when it had nothing new: waiting the
            // target duration after the segments were fetched leaves a
            // playlist of short segments under a long target (Twitch: 2 s
            // and 6 s) behind its edge by more than it was joined.
            let step = segs
                .last()
                .map_or(media.target_duration, |s| s.duration)
                .clamp(0.5, media.target_duration.max(0.5));
            let wait = if got_new { step } else { step / 2.0 };
            let wait = (wait - loaded_at.elapsed().as_secs_f64()).clamp(0.0, 10.0);
            self.pause(Duration::from_secs_f64(wait))?;
        }
    }

    /// A segment's `bytes` as they play: decrypted if they are AES-128.
    fn decrypt(
        &self,
        keys: &mut HashMap<String, [u8; 16]>,
        seg: &Segment,
        bytes: Vec<u8>,
    ) -> Result<Vec<u8>, Stop> {
        Ok(match &seg.key {
            None => bytes,
            Some(k) if k.method == "AES-128" => {
                let key = match keys.get(&k.uri) {
                    Some(key) => *key,
                    None => {
                        let (b, _) = self.get(&k.uri, None, 64)?;
                        let key: [u8; 16] = b.as_slice().try_into().map_err(|_| {
                            Stop::Failed(format!("a key of {} bytes, not 16", b.len()))
                        })?;
                        keys.insert(k.uri.clone(), key);
                        key
                    }
                };
                // Without an IV: the segment's sequence number.
                let iv = k.iv.unwrap_or_else(|| {
                    let mut iv = [0u8; 16];
                    iv[8..].copy_from_slice(&seg.sequence.to_be_bytes());
                    iv
                });
                let mut b = bytes;
                let n = cbc::Decryptor::<aes::Aes128>::new(&key.into(), &iv.into())
                    .decrypt_padded_mut::<Pkcs7>(&mut b)
                    .map_err(|_| Stop::Failed("a segment couldn't be decrypted".into()))?
                    .len();
                b.truncate(n);
                b
            }
            Some(k) => {
                return Err(Stop::Failed(format!(
                    "this channel is encrypted with {}, which Matte can't read",
                    k.method
                )))
            }
        })
    }
}

/// Playlists read already (by `vod::Vod::open`, finding it isn't a
/// recording), not to be asked for again: the one at the address opened,
/// where it ended up; and, if it is a master playlist, the media playlist
/// of the variant `choose` picks, with the address it was asked at.
pub struct Fetched {
    pub first: (Playlist, String),
    pub media: Option<(String, Media)>,
}

fn agent() -> ureq::Agent {
    builder(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(10))
        .timeout_write(Duration::from_secs(10))
        .build()
}

/// The first of `segs` to read: `next` if it is still there, else where
/// the playlist is joined.
fn start(next: Option<u64>, segs: &[Segment], ended: bool) -> u64 {
    match (next, segs.first().map(|s| s.sequence)) {
        // Joined: near the live edge, or at the start of a
        // playlist that ends.
        (None, Some(_)) if !ended => live_start(segs),
        (None, Some(f)) => f,
        // Fallen behind: the segments missed are gone.
        (Some(n), Some(f)) if n < f => {
            log::warn!(
                "hls: segments {n} to {} expired before they were read",
                f - 1
            );
            f
        }
        (Some(n), _) => n,
        (None, None) => 0,
    }
}

/// Where a live playlist is joined: `LIVE_EDGE` segments and `LIVE_AHEAD`
/// seconds from its end, or its start if it is shorter.
fn live_start(segs: &[Segment]) -> u64 {
    let mut ahead = 0.0;
    for (n, seg) in segs.iter().rev().enumerate() {
        ahead += seg.duration;
        if n + 1 >= LIVE_EDGE && ahead >= LIVE_AHEAD {
            return seg.sequence;
        }
    }
    segs.first().map_or(0, |s| s.sequence)
}

/// Whether a variant has pictures: a video codec, or a size when its
/// codecs aren't said. Twitch offers a sound-only one, never to move to.
fn has_picture(v: &Variant) -> bool {
    const VIDEO: [&str; 10] = [
        "avc1", "avc3", "hvc1", "hev1", "vp09", "vp8", "av01", "mp4v", "dvh1", "dvhe",
    ];
    if v.codecs.is_empty() {
        return v.resolution.is_some();
    }
    v.codecs
        .split(',')
        .any(|c| VIDEO.iter().any(|p| c.trim().starts_with(p)))
}

/// The variants the reader may move between as the network allows: those
/// `choose` would pick from (up to 2160 lines, sound in the same place as
/// the chosen one's, pictures if any has some), the cheapest first, one
/// per bandwidth.
pub fn ladder(variants: &[Variant]) -> Vec<Variant> {
    let Some(chosen) = choose(variants) else {
        return Vec::new();
    };
    let pictures = variants.iter().any(has_picture);
    let mut out: Vec<Variant> = variants
        .iter()
        .filter(|v| v.resolution.is_none_or(|(_, h)| h <= MAX_HEIGHT))
        .filter(|v| !pictures || has_picture(v))
        .filter(|v| v.separate_audio == chosen.separate_audio && v.bandwidth > 0)
        .cloned()
        .collect();
    out.sort_by_key(|v| v.bandwidth);
    out.dedup_by_key(|v| v.bandwidth);
    if out.is_empty() {
        out.push(chosen.clone());
    }
    out
}

/// Which variant of a ladder to read next, from how fast segments come
/// and how much is left to read. Down when segments came too slowly for
/// the variant playing on average, or the last one did with little left
/// to read; up one step only after several came fast enough for the next.
#[derive(Debug, Default)]
pub struct Rate {
    /// b/s, averaged.
    average: f64,
    /// Segments in a row fast enough for the next variant up.
    good: u32,
}

/// A variant is kept while the network gives this many times its bandwidth...
const KEEP: f64 = 1.2;
/// ...one is moved down to when it gives this many times...
const DOWN_TO: f64 = 1.5;
/// ...and moved up to after `UP_AFTER` segments at this many times.
const UP_TO: f64 = 1.8;
const UP_AFTER: u32 = 4;
/// Less than this left to read (s), one slow segment is enough to move down.
const LOW_AHEAD: f64 = 6.0;

impl Rate {
    /// A segment of `bytes` came in `secs`, with `ahead` seconds left to
    /// read: the place in `ladder` (by bandwidth, cheapest first) to read
    /// from now, `at` before.
    pub fn next(
        &mut self,
        ladder: &[u64],
        at: usize,
        bytes: usize,
        secs: f64,
        ahead: f64,
    ) -> usize {
        // A small segment's time is mostly the request's: not a measure.
        if ladder.len() < 2 || bytes < 64 << 10 {
            return at;
        }
        let sample = bytes as f64 * 8.0 / secs.max(0.001);
        self.average = if self.average == 0.0 {
            sample
        } else {
            0.7 * self.average + 0.3 * sample
        };
        let low = sample.min(self.average);
        let keep = ladder[at] as f64 * KEEP;
        if self.average < keep || (sample < keep && ahead < LOW_AHEAD) {
            self.good = 0;
            let fits = ladder.iter().rposition(|b| *b as f64 * DOWN_TO <= low);
            return fits.unwrap_or(0).min(at);
        }
        if at + 1 < ladder.len() && low >= ladder[at + 1] as f64 * UP_TO {
            self.good += 1;
            if self.good >= UP_AFTER {
                self.good = 0;
                return at + 1;
            }
        } else {
            self.good = 0;
        }
        at
    }
}

impl Stream {
    /// Open the playlist at `url` (a master playlist: its variant chosen)
    /// and wait for the first segment.
    pub fn open(
        url: &str,
        headers: Headers,
        cancel: crate::stream::Cancel,
        keep: Config,
    ) -> Result<Self, String> {
        let (bytes, at) =
            get(&agent(), &headers, url, None, PLAYLIST_LIMIT).map_err(|e| match e {
                Stop::Failed(e) | Stop::Gone(e) => e,
                Stop::Closed => "stopped".into(),
            })?;
        let base = url::Url::parse(&at).map_err(|e| e.to_string())?;
        let first = (parse(&String::from_utf8_lossy(&bytes), &base)?, at);
        Self::open_read(Fetched { first, media: None }, headers, cancel, keep)
    }

    /// Open from playlists read already, and wait for the first segment.
    pub fn open_read(
        read: Fetched,
        headers: Headers,
        cancel: crate::stream::Cancel,
        keep: Config,
    ) -> Result<Self, String> {
        let inner = Arc::new(Inner {
            headers,
            agent: agent(),
            buf: Arc::new(Buffer::new(keep)?),
        });
        let Fetched {
            first: (playlist, at),
            mut media,
        } = read;
        let (ladder, first) = match playlist {
            Playlist::Media(m) => {
                media = Some((at.clone(), m));
                (
                    vec![Variant {
                        uri: at,
                        bandwidth: 0,
                        resolution: None,
                        codecs: String::new(),
                        separate_audio: false,
                    }],
                    0,
                )
            }
            Playlist::Master(variants) => {
                let v = choose(&variants).ok_or("the playlist offers no stream")?;
                log::info!(
                    "hls: {} variants; {} b/s{}{}",
                    variants.len(),
                    v.bandwidth,
                    v.resolution
                        .map(|(w, h)| format!(", {w}x{h}"))
                        .unwrap_or_default(),
                    if v.separate_audio {
                        ", its sound apart: played without it"
                    } else {
                        ""
                    }
                );
                let ladder = ladder(&variants);
                let first = ladder
                    .iter()
                    .position(|l| l.uri == v.uri)
                    .unwrap_or(ladder.len() - 1);
                (ladder, first)
            }
        };
        let media = media
            .filter(|(asked, _)| *asked == ladder[first].uri)
            .map(|(_, m)| m);
        let s = Self { inner, cancel };
        let inner = s.inner.clone();
        std::thread::Builder::new()
            .name("hls".into())
            .spawn(move || {
                let r = match inner.run(ladder, first, media) {
                    Ok(()) => Ok(()),
                    Err(Stop::Closed) => return,
                    Err(Stop::Failed(e) | Stop::Gone(e)) => Err(e),
                };
                inner.buf.finish(r);
            })
            .map_err(|e| e.to_string())?;
        s.wait_for_data()?;
        Ok(s)
    }

    /// The time-shift buffer the segments go into.
    pub fn timeshift(&self) -> Arc<Buffer> {
        self.inner.buf.clone()
    }

    pub fn position(&self) -> u64 {
        self.inner.buf.position()
    }

    /// Read at the current position: 0 at the end of a playlist that ends.
    pub fn read(&mut self, out: &mut [u8]) -> Result<usize, String> {
        self.inner.buf.read(out, &*self.cancel)
    }

    /// The next read is at `pos`, within what is kept.
    pub fn seek(&mut self, pos: u64) {
        self.inner.buf.seek(pos);
    }

    fn wait_for_data(&self) -> Result<bool, String> {
        self.inner.buf.wait_data(&*self.cancel)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.inner.buf.close();
    }
}
