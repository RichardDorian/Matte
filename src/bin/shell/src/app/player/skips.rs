//! Skip ranges (decision 0052): what playback passes over by itself when
//! it plays into one.

use super::*;

/// How far into a skip range playback may be heard first and still pass
/// over it: a little over one position report (4 a second) and a stall.
const SKIP_REACH_MS: u64 = 3000;
/// A skip range ending sooner than this after the playhead is played out.
const SKIP_MIN_LEFT_MS: u64 = 1000;

/// The skip range playback went into between `last` and `at`, the
/// positions it was heard at (decision 0052). Gone into by playing, not by
/// a jump; never one about to end anyway.
fn skip_reached(
    ranges: &[matte_ipc::app::SkipRange],
    last: Option<u64>,
    at: u64,
) -> Option<&matte_ipc::app::SkipRange> {
    ranges.iter().find(|r| {
        let entered = match last {
            Some(l) => l < r.start_ms && at >= r.start_ms,
            // The title opened in it, at its very start (one that starts
            // at 0).
            None => at >= r.start_ms,
        };
        entered && at - r.start_ms < SKIP_REACH_MS && at + SKIP_MIN_LEFT_MS < r.end_ms
    })
}

impl Shell {
    /// Pass over the skip range playback just went into, if any (decision
    /// 0052): on to its end, and the viewer told. Called with every
    /// position the playback reports (4 a second).
    pub(in crate::app) fn pass_skips(&mut self) {
        let at = self.player.position_ms;
        let last = self.player.skip_last.replace(at);
        if self.live.session.is_some()
            || self.player.seeking.scrub.is_some()
            || self.player.state != Some(PlaybackState::Playing)
        {
            return;
        }
        let Some(now) = &self.player.now else { return };
        let reached = skip_reached(&now.skip, last, at);
        let Some(r) = reached.cloned() else { return };
        let duration = self.player.info.as_ref().map_or(0, |i| i.duration_ms);
        let to = if duration > 0 {
            r.end_ms.min(duration)
        } else {
            r.end_ms
        };
        log::info!("player: passing over {}..{} ms", r.start_ms, to);
        self.player.position_ms = to;
        self.player.skip_last = Some(to);
        self.services
            .player(PlayerCommand::Seek { position_ms: to });
        let label = if r.label.is_empty() {
            tr!("Skipped")
        } else {
            r.label
        };
        self.flash(label, 1);
    }
}

#[cfg(test)]
mod skip_tests {
    use super::*;
    use matte_ipc::app::SkipRange;

    fn ranges() -> Vec<SkipRange> {
        vec![
            SkipRange {
                start_ms: 0,
                end_ms: 8_000,
                label: "Intro skipped".into(),
            },
            SkipRange {
                start_ms: 60_000,
                end_ms: 90_000,
                label: String::new(),
            },
        ]
    }

    #[test]
    fn playing_into_a_range_passes_over_it() {
        let r = ranges();
        assert_eq!(
            skip_reached(&r, Some(59_800), 60_050).unwrap().end_ms,
            90_000
        );
        assert!(skip_reached(&r, Some(59_000), 59_250).is_none(), "not yet");
        // A title that starts in its first range, at 0.
        assert_eq!(skip_reached(&r, None, 120).unwrap().end_ms, 8_000);
    }

    #[test]
    fn a_seek_into_a_range_plays_it() {
        let r = ranges();
        // The seek left `last` where it landed: inside.
        assert!(skip_reached(&r, Some(70_000), 70_250).is_none());
        // Opened well into it (resumed there).
        assert!(skip_reached(&r, None, 75_000).is_none());
        // A jump over its start, from before it, isn't playing into it.
        assert!(skip_reached(&r, Some(10_000), 65_000).is_none());
    }

    #[test]
    fn a_range_about_to_end_plays_out() {
        let short = vec![SkipRange {
            start_ms: 1_000,
            end_ms: 1_800,
            label: String::new(),
        }];
        assert!(skip_reached(&short, Some(900), 1_100).is_none());
    }
}
