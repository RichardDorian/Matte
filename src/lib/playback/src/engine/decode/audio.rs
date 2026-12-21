//! Decoded sound into the queue the sound thread plays from.

use super::*;

/// Decoded sound gathered into chunks of at least MERGE_US before it is
/// queued. Pieces are appended whole (a passthrough piece is whole bursts,
/// so a chunk never cuts one); a chunk's time is its first piece's, and a
/// piece that doesn't follow on (a jump in the timestamps) or another format
/// starts a new one. The sound thread sees the same times as before: each
/// chunk's end is its start plus what it holds.
pub(in crate::engine) struct Merger {
    pub(super) fmt: AudioFormat,
    pub(super) pts: i64,
    pub(super) data: Vec<u8>,
}

impl Merger {
    pub(in crate::engine) fn new() -> Self {
        Self {
            fmt: AudioFormat::default(),
            pts: 0,
            data: Vec::new(),
        }
    }

    /// Add `samples` (at `pts`, in format `f`); `out` gets each chunk
    /// completed.
    pub(in crate::engine) fn push(
        &mut self,
        pts: i64,
        samples: &[u8],
        f: AudioFormat,
        mut out: impl FnMut(i64, Vec<u8>),
    ) {
        if !self.data.is_empty() {
            if f != self.fmt {
                self.data.clear(); // another format: a seek follows, nothing of it plays
            } else if (pts - (self.pts + f.us(self.data.len()))).abs() > MERGE_GAP_US {
                if let Some((p, d)) = self.take() {
                    out(p, d);
                }
            }
        }
        if self.data.is_empty() {
            self.fmt = f;
            self.pts = pts;
            if self.data.capacity() == 0 {
                // Room for two chunks' worth, so pieces rarely reallocate.
                let bytes = (MERGE_US * 2 * f.rate as i64 / 1_000_000) as usize * f.frame_bytes();
                self.data.reserve(bytes.max(samples.len()));
            }
        }
        self.data.extend_from_slice(samples);
        if f.us(self.data.len()) >= MERGE_US {
            if let Some((p, d)) = self.take() {
                out(p, d);
            }
        }
    }

    /// The chunk gathered so far, if any.
    pub(in crate::engine) fn take(&mut self) -> Option<(i64, Vec<u8>)> {
        (!self.data.is_empty()).then(|| (self.pts, std::mem::take(&mut self.data)))
    }

    /// Drop what is gathered (a seek).
    pub(in crate::engine) fn clear(&mut self) {
        self.data.clear();
    }
}

/// Queue a chunk of sound for the sound thread.
pub(super) fn queue_audio(sh: &Shared, gen: u64, pts: i64, data: Vec<u8>, f: &AudioFormat) {
    let dur = f.us(data.len());
    let mut q = sh.audio.lock().unwrap();
    q.chunks.push_back((gen, pts, data));
    q.queued_us += dur;
    drop(q);
    sh.audio_cv.notify_all();
}

impl Decoder {
    /// Sound decoded, at `pts`: what is before the seek target goes, the
    /// rest into the queue in chunks.
    pub(super) fn audio(&mut self, pts: Option<i64>) {
        let f = self.sh.fmt();
        let Ok(samples) = self.media.audio() else { return };
        if f.channels == 0 || samples.is_empty() || self.wait_picture {
            return;
        }
        let mut pts = pts.map_or(self.preroll_us.max(0), |p| p + self.base_us);
        let mut samples = samples;
        // Live sound alone: it starts at its first frame.
        if self.anchor_due && !self.sh.has_video {
            self.anchor_due = false;
            set_anchor(&self.sh, pts);
            if std::mem::take(&mut self.after_seek) {
                self.preroll_us = pts;
                let mut clock = self.sh.clock.lock().unwrap();
                let now = mono_ns();
                let c = ClockPoint {
                    media_ns: pts * 1000,
                    mono_ns: now,
                    rate: clock.rate,
                };
                self.sh.publish_clock(&mut clock, c);
            }
        }
        // What comes before the seek target goes.
        if pts < self.preroll_us {
            if f.passthrough.is_some() {
                // Bursts are never cut (the receiver would get
                // noise): those ending before the target go, one
                // across it plays whole.
                if pts + f.us(samples.len()) <= self.preroll_us {
                    return;
                }
            } else {
                let skip = ((self.preroll_us - pts) * f.rate as i64 / 1_000_000) as usize
                    * f.frame_bytes();
                if skip >= samples.len() {
                    return;
                }
                samples = &samples[skip..];
                pts = self.preroll_us;
            }
        }
        self.audio_end_us = pts + f.us(samples.len());
        self.sh.sound_end_us.store(self.audio_end_us, Ordering::Relaxed);
        self.merger.push(pts, samples, f, |p, d| {
            queue_audio(&self.sh, self.gen, p, d, &f);
            self.stats.1 += 1;
        });
    }
}
