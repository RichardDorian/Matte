//! The lyrics in place of the cover: the line sung, the viewer moving in
//! them, and how they are laid out on the stage.

use super::*;

/// The lyrics follow the music again this long after the viewer moved in
/// them.
const LYRICS_FOLLOW: Duration = Duration::from_secs(5);
/// About what fits on a line of the stage, in narrow letters.
const LYRICS_WIDTH: usize = 56;
/// A row of lyrics, and the room between two lines, on the stage.
const LYRICS_ROW: f32 = 68.0;
const LYRICS_GAP: f32 = 22.0;
/// Their place on the stage is this high, and the line sung this far down.
const LYRICS_HEIGHT: f32 = 660.0;
const LYRICS_SUNG: f32 = 230.0;
/// The position is told four times a second: a line lights up a little
/// early rather than late.
const LYRICS_EARLY_MS: u64 = 200;

/// The lyrics as the screen shows them: its rows, and how far down they
/// are scrolled.
pub(in crate::app) struct LyricsView {
    pub(in crate::app) rows: Vec<crate::LyricsRow>,
    pub(in crate::app) scroll: f32,
}

/// `text` in lines of `LYRICS_WIDTH` at most, cut between words (Chinese,
/// Japanese and Korean letters are twice as wide, cut anywhere).
pub(in crate::app) fn wrapped(text: &str) -> Vec<String> {
    let width = |c: char| if c >= '\u{1100}' { 2 } else { 1 };
    let mut out = vec![String::new()];
    let mut used = 0;
    for word in text.split_inclusive(' ') {
        let w: usize = word.trim_end().chars().map(width).sum();
        if used > 0 && used + w > LYRICS_WIDTH {
            out.push(String::new());
            used = 0;
        }
        for c in word.chars() {
            if used + width(c) > LYRICS_WIDTH && c != ' ' {
                out.push(String::new());
                used = 0;
            }
            out.last_mut().unwrap().push(c);
            used += width(c);
        }
    }
    out.iter_mut().for_each(|l| *l = l.trim_end().to_string());
    out
}

impl Shell {
    /// The line sung now, when the lyrics say.
    fn lyrics_at(&self) -> Option<usize> {
        matte_media::lyrics::at(
            &self.music.lyrics,
            self.player.position_ms + LYRICS_EARLY_MS,
        )
    }

    fn lyrics_timed(&self) -> bool {
        self.music.lyrics.iter().any(|l| l.at_ms.is_some())
    }

    /// The lines on screen (0: the cover is).
    pub(in crate::app) fn lyrics_lines(&self) -> usize {
        if self.music.lyrics_shown && self.music_look() {
            self.music.lyrics.len()
        } else {
            0
        }
    }

    /// The Lyrics button: them, or the cover.
    pub(in crate::app) fn lyrics_toggle(&mut self) {
        self.music.lyrics_shown = !self.music.lyrics_shown;
        self.nav.player_lyrics = None;
    }

    /// Up from the buttons: on the line sung.
    pub(in crate::app) fn lyrics_focus(&mut self) {
        self.nav.player_lyrics = Some(self.lyrics_at().unwrap_or(0));
    }

    /// Left alone for a moment, timed lyrics follow the music again and the
    /// focus goes back to the buttons.
    pub(in crate::app) fn lyrics_follow(&mut self) {
        let Some(line) = self.nav.player_lyrics.filter(|_| self.lyrics_timed()) else {
            self.music.lyrics_moved = None;
            return;
        };
        match self.music.lyrics_moved {
            Some((l, since)) if l == line => {
                if since.elapsed() >= LYRICS_FOLLOW {
                    self.nav.player_lyrics = None;
                    self.music.lyrics_moved = None;
                }
            }
            _ => self.music.lyrics_moved = Some((line, Instant::now())),
        }
    }

    /// The lyrics in place of the cover; None: the cover.
    pub(in crate::app) fn lyrics_view(&self) -> Option<LyricsView> {
        if self.lyrics_lines() == 0 {
            return None;
        }
        let (timed, on, focus) = (
            self.lyrics_timed(),
            self.lyrics_at(),
            self.nav.player_lyrics,
        );
        let look = focus.or(on);
        let (mut rows, mut y, mut at) = (Vec::new(), 0.0, 0.0);
        for (i, l) in self.music.lyrics.iter().enumerate() {
            if look == Some(i) {
                at = y;
            }
            // Nothing sung for a while.
            let text = if l.text.is_empty() && timed {
                "• • •"
            } else {
                &l.text
            };
            for text in wrapped(text) {
                rows.push(crate::LyricsRow {
                    text: text.into(),
                    y,
                    // 0 sung, 1 sung now, 2 to come, 3 nobody knows.
                    state: match on {
                        _ if !timed => 3,
                        Some(o) if i < o => 0,
                        Some(o) if i == o => 1,
                        _ => 2,
                    },
                    focused: focus == Some(i),
                });
                y += LYRICS_ROW;
            }
            y += LYRICS_GAP;
        }
        let scroll = if timed {
            at - LYRICS_SUNG
        } else {
            (at - LYRICS_SUNG).clamp(0.0, (y - LYRICS_HEIGHT).max(0.0))
        };
        Some(LyricsView { rows, scroll })
    }

    /// OK on a line of the lyrics: the music goes there.
    pub(in crate::app) fn lyrics_pick(&mut self, row: usize) {
        if let Some(at) = self.music.lyrics.get(row).and_then(|l| l.at_ms) {
            self.nav.player_lyrics = None;
            self.seek_to(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_are_cut_between_words() {
        assert_eq!(wrapped("Short"), ["Short"]);
        assert_eq!(wrapped(""), [""]);
        let long = "one two three ".repeat(12);
        let w = wrapped(&long);
        assert!(w.len() > 1);
        assert!(w.iter().all(|l| l.chars().count() <= LYRICS_WIDTH));
        assert_eq!(w.join(" "), long.trim_end());
        assert_eq!(wrapped(&"원".repeat(40)).len(), 2);
    }
}
