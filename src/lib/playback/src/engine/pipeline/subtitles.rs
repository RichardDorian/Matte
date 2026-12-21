//! A custom input's subtitles: which are on offer with the audio in use,
//! read into the video source, or fetched from their servers on threads of
//! their own and read in once they are in.

use super::*;

/// What identifies a subtitle that `SetSubtitles` keeps or replaces: all
/// that was read into the video source for it.
pub(super) fn same_subtitle(a: &SubtitleSpec, b: &SubtitleSpec) -> bool {
    (
        &a.source.uri,
        &a.source.format,
        a.source.offset_ms,
        &a.language,
        &a.title,
        a.forced,
        a.hearing_impaired,
    ) == (
        &b.source.uri,
        &b.source.format,
        b.source.offset_ms,
        &b.language,
        &b.title,
        b.forced,
        b.hearing_impaired,
    )
}

impl Pipeline {
    /// The subtitle tracks are now `list` (a custom input): those no longer
    /// in it are taken away, the new ones are read, the others stay. One on
    /// a server is fetched on its own thread and listed once it is in
    /// (`poll_subtitles`): the decode thread doesn't wait for it.
    pub(in crate::engine) fn set_subtitles(&mut self, list: &[SubtitleSpec]) {
        self.apply_subtitles(list, false);
    }

    /// `set_subtitles`; `wait`: fetch those on servers here, before
    /// returning (at open).
    pub(super) fn apply_subtitles(&mut self, list: &[SubtitleSpec], wait: bool) {
        let (Some(v), Some(c)) = (self.video, self.custom.as_mut()) else {
            if !list.is_empty() {
                log::warn!("subtitles: nothing to draw them on, or not a custom input");
            }
            return;
        };
        c.input.subtitles = list.to_vec();
        let shift = subtitle_shift(&self.parts[v]);
        let media = &mut self.parts[v].media;
        // Gone: not in the new list as they were read (one still being
        // fetched is dropped when it comes in).
        c.subs.retain(|old| {
            let kept = list.iter().any(|s| same_subtitle(s, &old.spec));
            if let (false, Some(id)) = (kept, old.id()) {
                if let Err(e) = media.remove_subtitle(id) {
                    log::warn!("subtitles: can't remove {}: {e}", old.spec.source.uri);
                }
            }
            kept
        });
        // The others follow what is said now (which audio, shown at start),
        // in the new order; new ones are read.
        let mut now: Vec<SubEntry> = Vec::new();
        for s in list {
            if let Some(i) = c.subs.iter().position(|e| same_subtitle(s, &e.spec)) {
                let mut e = c.subs.remove(i);
                e.spec = s.clone();
                now.push(e);
                continue;
            }
            if is_remote(&s.source.uri) && !wait {
                let token = c.next_token;
                c.next_token += 1;
                let (source, closed, fetched) =
                    (s.source.clone(), c.closed.clone(), c.fetched.clone());
                let spawned =
                    std::thread::Builder::new()
                        .name("subtitles".into())
                        .spawn(move || {
                            let r = fetch(&source, &closed);
                            fetched.lock().unwrap().push((token, r));
                        });
                match spawned {
                    Ok(_) => now.push(SubEntry {
                        spec: s.clone(),
                        state: SubState::Loading(token),
                    }),
                    Err(e) => log::warn!("subtitles: {}: {e}", s.source.uri),
                }
                continue;
            }
            match add_subtitle(media, s, shift, &c.closed) {
                Ok(id) => now.push(SubEntry {
                    spec: s.clone(),
                    state: SubState::Ready(id),
                }),
                Err(e) => log::warn!("subtitles: {}: {e}", s.source.uri),
            }
        }
        c.subs = now;
        self.reconcile_subtitles();
    }

    /// Read in the subtitles fetched since the last call. Whether any came
    /// in (the list may have changed: see `take_subtitles`). Cheap when
    /// none did: the decode loop calls it all the time.
    pub(in crate::engine) fn poll_subtitles(&mut self) -> bool {
        let (Some(v), Some(c)) = (self.video, self.custom.as_mut()) else {
            return false;
        };
        let done = std::mem::take(&mut *c.fetched.lock().unwrap());
        if done.is_empty() {
            return false;
        }
        let shift = subtitle_shift(&self.parts[v]);
        let media = &mut self.parts[v].media;
        for (token, r) in done {
            // Taken away while it was fetched: nothing to do.
            let Some(i) = c
                .subs
                .iter()
                .position(|e| e.state == SubState::Loading(token))
            else {
                continue;
            };
            let spec = &c.subs[i].spec;
            match r.and_then(|bytes| add_subtitle_bytes(media, spec, shift, bytes)) {
                Ok(id) => c.subs[i].state = SubState::Ready(id),
                Err(e) => {
                    log::warn!("subtitles: {}: {e}", spec.source.uri);
                    c.subs.remove(i);
                }
            }
        }
        self.reconcile_subtitles();
        true
    }

    /// Subtitles are still being fetched.
    #[cfg(test)]
    pub(super) fn subtitles_loading(&self) -> bool {
        self.custom
            .as_ref()
            .is_some_and(|c| c.subs.iter().any(|e| e.id().is_none()))
    }

    /// The subtitle shown must still be on offer; the list is told again if
    /// it changed.
    pub(super) fn reconcile_subtitles(&mut self) {
        let (Some(v), Some(c)) = (self.video, &self.custom) else {
            return;
        };
        let shown = self.parts[v].media.selected().1;
        let gone = shown.is_some_and(|id| {
            id >= matte_av::EXTERNAL
                && !c
                    .subs
                    .iter()
                    .any(|e| e.id() == Some(id) && self.fits(&e.spec))
        });
        if gone {
            if let Err(e) = self.parts[v].media.select_subtitle(None) {
                log::warn!("subtitles: {e}");
            }
        }
        let now: Vec<(usize, bool)> = self
            .tracks()
            .iter()
            .filter(|t| !t.audio)
            .map(|t| (t.id, t.default))
            .collect();
        let c = self.custom.as_mut().unwrap();
        if now != c.told {
            c.told = now;
            self.subtitles_changed = true;
        }
    }

    /// The subtitle list, if it changed since this was last asked.
    pub(in crate::engine) fn take_subtitles(&mut self) -> Option<Vec<AvTrack>> {
        std::mem::take(&mut self.subtitles_changed)
            .then(|| self.tracks().into_iter().filter(|t| !t.audio).collect())
    }
}

/// What to add to a subtitle's times so the video source draws it right:
/// its times are on the timeline, the video source draws on its own (the
/// timeline minus the video's offset).
fn subtitle_shift(video: &Part) -> i64 {
    -video.offset_us
}

/// The options to read subtitle `s` with, `url` naming it.
fn subtitle_options<'a>(s: &'a SubtitleSpec, url: &'a str, shift_us: i64) -> SubtitleOptions<'a> {
    SubtitleOptions {
        url,
        format: s.source.format.as_deref(),
        offset_us: offset_us(&s.source) + shift_us,
        language: s.language.as_deref(),
        title: s.title.as_deref(),
        forced: s.forced,
        hearing_impaired: s.hearing_impaired,
    }
}

/// Read a subtitle source into the video source, here and now (a server's
/// is fetched first): the id of its track.
fn add_subtitle(
    media: &mut Media,
    s: &SubtitleSpec,
    shift_us: i64,
    closed: &Cancel,
) -> Result<usize, String> {
    if is_remote(&s.source.uri) {
        let bytes = fetch(&s.source, closed)?;
        return add_subtitle_bytes(media, s, shift_us, bytes);
    }
    let path = s
        .source
        .uri
        .strip_prefix("file://")
        .unwrap_or(&s.source.uri);
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > SUBTITLE_MAX_BYTES {
        return Err(too_big());
    }
    media.add_subtitle(subtitle_options(s, path, shift_us), None)
}

/// Read a subtitle source already fetched (`bytes`) into the video source.
fn add_subtitle_bytes(
    media: &mut Media,
    s: &SubtitleSpec,
    shift_us: i64,
    bytes: Vec<u8>,
) -> Result<usize, String> {
    let from = Box::new(Bytes(std::io::Cursor::new(bytes)));
    media.add_subtitle(subtitle_options(s, &s.source.uri, shift_us), Some(from))
}

fn too_big() -> String {
    format!("larger than {} MiB", SUBTITLE_MAX_BYTES >> 20)
}

/// The whole of a subtitle source on a server (`SUBTITLE_MAX_BYTES` at
/// most).
fn fetch(source: &SourceSpec, closed: &Cancel) -> Result<Vec<u8>, String> {
    let mut stream = Stream::open(&source.uri, source.headers.clone(), closed.clone())?;
    if stream.size().is_some_and(|n| n > SUBTITLE_MAX_BYTES) {
        return Err(too_big());
    }
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 << 10];
    loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() as u64 > SUBTITLE_MAX_BYTES {
            return Err(too_big());
        }
    }
}

/// Bytes in memory, read as a source.
struct Bytes(std::io::Cursor<Vec<u8>>);

impl matte_av::Source for Bytes {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        std::io::Read::read(&mut self.0, buf).map_err(|e| e.to_string())
    }
    fn position(&self) -> u64 {
        self.0.position()
    }
    fn seek(&mut self, pos: u64) {
        self.0.set_position(pos)
    }
    fn size(&self) -> Option<u64> {
        Some(self.0.get_ref().len() as u64)
    }
    fn error(&self) -> Option<String> {
        None
    }
}
