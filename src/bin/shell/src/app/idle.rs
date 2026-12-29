//! Nobody uses the box (decision 0069): after a while the screen saver,
//! and after a while more, sleep.

use super::*;
use matte_ipc::app::{Wakelock, WakelockRequest};

/// What keeps the box from being idle without a key pressed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Doing {
    /// Something is watched: neither the screen saver nor sleep.
    pub(super) watching: bool,
    /// Something is listened to: the screen saver, but no sleep.
    pub(super) listening: bool,
}

#[derive(Debug)]
pub(super) struct Idle {
    /// The screen saver is on.
    pub(super) saver: bool,
    /// Since when the viewer has it on (Quick settings), before its time.
    pub(super) asked: Option<Instant>,
    doing: Doing,
    /// When something was last listened to.
    last_sound: Instant,
}

fn minutes(m: u32) -> Duration {
    Duration::from_secs(u64::from(m) * 60)
}

impl Idle {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            saver: false,
            asked: None,
            doing: Doing::default(),
            last_sound: now,
        }
    }

    /// What goes on now. The waits start when it ends, not at the last key:
    /// a film's end doesn't put the box to sleep at once.
    fn follow(&mut self, now: Instant, doing: Doing, last_input: &mut Instant) {
        if doing.watching || self.doing.watching {
            *last_input = now;
        }
        if doing.watching && !self.doing.watching {
            // Something started to play: it is to be seen.
            self.asked = None;
        }
        if doing.listening || self.doing.listening {
            self.last_sound = now;
        }
        self.doing = doing;
    }

    /// When the screen saver comes, `saver` minutes after the last use.
    fn saver_at(&self, saver: u32, last_input: Instant) -> Option<Instant> {
        (saver > 0 && !self.doing.watching).then(|| last_input + minutes(saver))
    }

    /// When the box sleeps: `sleep` minutes after the screen saver, or
    /// after the last use without one.
    fn sleep_at(&self, saver: u32, sleep: u32, last_input: Instant) -> Option<Instant> {
        // Asked for, the screen saver's own wait is over.
        let from = match self.asked {
            Some(t) => t.max(self.last_sound),
            None => last_input.max(self.last_sound) + minutes(saver),
        };
        (sleep > 0 && self.doing == Doing::default()).then(|| from + minutes(sleep))
    }
}

/// Where the screen saver's text is in a given minute, as fractions of the
/// room it has: somewhere else each minute, all over the screen, so
/// nothing stays long enough to mark a panel.
fn place(minute: i64) -> (f32, f32) {
    let m = minute.rem_euclid(100_000) as f64;
    // Multiples of these (the plastic number's) spread evenly.
    (
        (m * 0.754_877_666).fract() as f32,
        (m * 0.569_840_291).fract() as f32,
    )
}

/// Keys that mean the same whatever is on screen: with the screen saver on
/// they act at once. Any other only takes it away.
fn acts_at_once(a: Action) -> bool {
    matches!(
        a,
        Action::Power
            | Action::VolumeUp
            | Action::VolumeDown
            | Action::Mute
            | Action::PlayPause
            | Action::Play
            | Action::Pause
            | Action::Stop
            | Action::Next
            | Action::Previous
    )
}

impl Shell {
    /// Nobody sees what the shell and the apps draw: the screen is off, or
    /// the screen saver covers it.
    pub(super) fn unseen(&self) -> bool {
        self.asleep || self.idle.saver
    }

    /// Follow what goes on, and put the screen saver on or take it away.
    /// Called on every sync and tick. Whether it changed.
    pub(super) fn idle_follow(&mut self, now: Instant) -> bool {
        // Asked for by the viewer, the screen saver comes over a wakelock.
        let screen = self.idle.asked.is_none() && self.wakelock(Wakelock::Screen);
        let doing = Doing {
            watching: self.watching() || screen,
            listening: self.listening() || self.wakelock(Wakelock::System),
        };
        self.idle.follow(now, doing, &mut self.last_input);
        let saver = self.store.get().screen_saver_minutes;
        let on = !self.asleep
            && (self.idle.asked.is_some()
                || self
                    .idle
                    .saver_at(saver, self.last_input)
                    .is_some_and(|t| now >= t));
        if on == self.idle.saver {
            return false;
        }
        log::info!("screen saver: {}", if on { "on" } else { "off" });
        self.idle.saver = on;
        true
    }

    /// The app on screen holds a wakelock of this kind (decision 0071).
    /// Covered by the player, the keyboard or another app, it doesn't
    /// count: what covers it does.
    fn wakelock(&self, kind: Wakelock) -> bool {
        self.nav.screen == Screen::App
            && self
                .apps
                .running
                .last()
                .is_some_and(|r| !r.stopping && r.wakelocks.iter().any(|(_, k)| *k == kind))
    }

    /// An app took a wakelock, or let one go.
    pub(super) fn app_wakelock(&mut self, generation: u64, w: WakelockRequest) {
        let Some(r) = self
            .apps
            .running
            .iter_mut()
            .find(|r| r.generation == generation)
        else {
            return;
        };
        match w.kind {
            Some(kind) => log::info!("apps: {} holds a wakelock: {kind:?}", r.id),
            None => log::info!("apps: {} let a wakelock go", r.id),
        }
        r.wakelocks.retain(|(lock, _)| *lock != w.lock);
        r.wakelocks.extend(w.kind.map(|k| (w.lock, k)));
    }

    /// Sleep when its time comes (from `tick`). Whether it did.
    pub(super) fn idle_sleep_check(&mut self, now: Instant) -> bool {
        let due = self.idle_sleep_at().is_some_and(|t| now >= t);
        if due {
            log::info!("idle: going to sleep");
            self.sleep_unused();
        }
        due
    }

    fn idle_sleep_at(&self) -> Option<Instant> {
        let s = self.store.get();
        self.idle
            .sleep_at(s.screen_saver_minutes, s.sleep_after_minutes, self.last_input)
            .filter(|_| !self.asleep)
    }

    /// When there is something to do next.
    pub(super) fn idle_next(&self) -> Option<Instant> {
        let saver = self
            .idle
            .saver_at(self.store.get().screen_saver_minutes, self.last_input)
            .filter(|_| !self.unseen());
        [saver, self.idle_sleep_at()].into_iter().flatten().min()
    }

    /// Someone is there: the waits start again, and the screen saver goes
    /// at the coming sync.
    pub(super) fn used(&mut self) {
        self.last_input = Instant::now();
        self.idle.asked = None;
    }

    /// The screen saver now (its tile in Quick settings), whatever the
    /// setting. A video pauses, as nobody would see it; music goes on.
    pub(super) fn saver_now(&mut self) {
        if !self.music_on() {
            self.pause_unwatched();
        }
        self.idle.asked = Some(Instant::now());
    }

    /// `action` with the screen saver on: it goes. Whether the key did
    /// nothing else.
    pub(super) fn saver_takes(&mut self, action: Action) -> bool {
        if !self.idle.saver {
            return false;
        }
        self.used();
        self.idle.saver = false;
        log::info!("screen saver: off");
        !acts_at_once(action)
    }

    /// As if nobody had used the box for `m` minutes more, for headless
    /// scripts. Whether it sleeps now.
    pub fn idle_for(&mut self, m: u32) -> bool {
        let ago = |t: Instant| t.checked_sub(minutes(m)).unwrap_or(t);
        self.last_input = ago(self.last_input);
        self.idle.last_sound = ago(self.idle.last_sound);
        self.idle.asked = self.idle.asked.map(ago);
        self.tick();
        self.asleep
    }

    pub(super) fn sync_screen_saver(&self, ui: &AppWindow) {
        if self.idle.saver {
            let (x, y) = place(unix_now() / 60);
            ui.set_saver_x(x);
            ui.set_saver_y(y);
        }
        ui.set_saver(self.idle.saver);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WATCHING: Doing = Doing {
        watching: true,
        listening: false,
    };
    const LISTENING: Doing = Doing {
        watching: false,
        listening: true,
    };

    #[test]
    fn the_screen_saver_then_sleep() {
        let t = Instant::now();
        let i = Idle::new(t);
        assert_eq!(i.saver_at(10, t), Some(t + minutes(10)));
        assert_eq!(i.sleep_at(10, 20, t), Some(t + minutes(30)));
        // Without a screen saver, sleep counts from the last use.
        assert_eq!(i.saver_at(0, t), None);
        assert_eq!(i.sleep_at(0, 20, t), Some(t + minutes(20)));
        assert_eq!(i.sleep_at(10, 0, t), None);
    }

    #[test]
    fn a_video_holds_both_and_the_waits_start_at_its_end() {
        let t = Instant::now();
        let mut last = t;
        let mut i = Idle::new(t);
        i.follow(t, WATCHING, &mut last);
        assert_eq!(i.saver_at(10, last), None);
        assert_eq!(i.sleep_at(10, 20, last), None);
        let end = t + minutes(120);
        i.follow(end, Doing::default(), &mut last);
        assert_eq!(i.saver_at(10, last), Some(end + minutes(10)));
        assert_eq!(i.sleep_at(10, 20, last), Some(end + minutes(30)));
        // Ended for good: the next look moves nothing.
        i.follow(end + minutes(5), Doing::default(), &mut last);
        assert_eq!(last, end);
    }

    #[test]
    fn music_only_holds_sleep() {
        let t = Instant::now();
        let mut last = t;
        let mut i = Idle::new(t);
        i.follow(t, LISTENING, &mut last);
        assert_eq!(i.saver_at(10, last), Some(t + minutes(10)));
        assert_eq!(i.sleep_at(10, 20, last), None);
        let end = t + minutes(60);
        i.follow(end, Doing::default(), &mut last);
        assert_eq!(last, t, "the screen saver stays");
        assert_eq!(i.sleep_at(10, 20, last), Some(end + minutes(30)));
    }

    #[test]
    fn asked_for_over_a_video_it_stays_as_the_video_pauses() {
        let t = Instant::now();
        let mut last = t;
        let mut i = Idle::new(t);
        i.follow(t, WATCHING, &mut last);
        i.asked = Some(t);
        i.follow(t, WATCHING, &mut last);
        i.follow(t, Doing::default(), &mut last);
        assert_eq!(i.asked, Some(t));
        // Its own wait is over: only sleep's is left.
        assert_eq!(i.sleep_at(10, 20, last), Some(t + minutes(20)));
        // Something else starts to play: it is to be seen.
        i.follow(t, WATCHING, &mut last);
        assert_eq!(i.asked, None);
    }

    #[test]
    fn the_text_moves_every_minute_over_the_whole_screen() {
        let places: Vec<_> = (29_000_000..29_000_060).map(place).collect();
        for w in places.windows(2) {
            let ((ax, ay), (bx, by)) = (w[0], w[1]);
            assert!((ax - bx).abs() + (ay - by).abs() > 0.3, "{w:?}");
        }
        for (x0, y0) in [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5)] {
            let n = places
                .iter()
                .filter(|(x, y)| (x0..x0 + 0.5).contains(x) && (y0..y0 + 0.5).contains(y))
                .count();
            assert!(n >= 10, "{n} of 60 in the quarter at {x0}, {y0}");
        }
    }
}
