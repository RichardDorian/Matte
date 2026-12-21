//! Deadlines: what `tick` does when one is due, and when the next one is.

use super::*;

/// A deferred settings save that failed is tried again this often.
const SAVE_RETRY: Duration = Duration::from_secs(5);

impl Shell {
    /// Called four times a second.
    /// Deadlines: run by a timer set for the earliest one (`next_tick`),
    /// set again after every sync. Nothing here runs on a fixed period.
    pub fn tick(&mut self) {
        let now = Instant::now();
        self.display_changed();
        // Changes made many times a second (volume) are written a moment later.
        if self.save_retry_at.is_none_or(|t| now >= t) {
            match self.store.flush_due() {
                Ok(()) => {
                    self.save_retry_at = None;
                    if !self.store.pending() {
                        self.save_error_shown = false;
                    }
                }
                Err(e) => {
                    // Tried again every few seconds; said once.
                    self.save_retry_at = Some(now + SAVE_RETRY);
                    if !self.save_error_shown {
                        self.save_error_shown = true;
                        self.save_failed(e);
                    }
                }
            }
        }
        if self.hold_check(now) || self.home_hold_check(now) {
            return;
        }
        self.tick_rest(now);
    }

    /// When `tick` has something to do next: the earliest deadline.
    fn next_tick(&self) -> Option<Instant> {
        let now = Instant::now();
        let on = |c: bool, t: Option<Instant>| t.filter(|_| c);
        let saver = self.store.get().screen_saver_minutes;
        let playing = self.watching();
        // The clock (and the notifications' times) at the next minute.
        let secs = unix_now().max(0) as u64;
        let minute = now + Duration::from_secs(60 - secs % 60) + Duration::from_millis(20);
        let save = match (self.store.due_at(), self.save_retry_at) {
            (Some(due), Some(retry)) => Some(due.max(retry)),
            (due, _) => due,
        };
        let confirming = self
            .nav
            .dialog
            .is_some_and(|d| d.kind == DialogKind::ConfirmMode);
        [
            self.toast.as_ref().map(|t| t.2),
            save,
            self.featured.next_at,
            self.volume.osd_until,
            self.mode_confirm.as_ref().map(|c| c.deadline),
            // Its countdown, second by second.
            on(confirming, Some(now + Duration::from_secs(1))),
            self.revert_mode_at,
            on(
                saver > 0 && !self.asleep && !playing,
                Some(self.last_input + Duration::from_secs(saver as u64 * 60)),
            ),
            on(!self.asleep, Some(minute)),
            on(
                self.nav.screen == Screen::Player,
                self.player.controls_until,
            ),
            // The seek, once the viewer stops moving the playhead.
            self.player.seeking.scrub.map(|s| s.at),
            // A hold already due (a sync came after its time, before the
            // tick) is looked at now, not dropped with the past ones.
            self.hold_due().map(|t| t.max(now + Duration::from_millis(1))),
            self.home_held_since
                .map(|t| (t + HOME_HOLD).max(now + Duration::from_millis(1))),
            self.live_next_tick(),
            self.stats.next_at,
            self.sleep_timer_next(),
        ]
        .into_iter()
        .flatten()
        // One already past (its condition not met yet: a revert waiting for
        // the player to close) is looked at again at the next event.
        .filter(|t| *t > now)
        .min()
    }

    pub(super) fn arm_tick(&self) {
        crate::arm_tick(self.next_tick());
    }

    /// The deadlines and screen-dependent duties of `tick`, after anything
    /// changed (a key, an update), then the timer for the next one.
    pub(super) fn housekeeping(&mut self) {
        let now = Instant::now();
        self.featured_tick(now);
        self.sync_apps();
        self.live_tab_follow();
        self.sync_preview();
        self.stats_tick(now);
        self.arm_tick();
    }

    fn tick_rest(&mut self, now: Instant) {
        let mut changed = false;
        if self.toast.as_ref().is_some_and(|t| now >= t.2) {
            self.toast = None;
            changed = true;
        }
        self.featured_tick(now);
        if self.volume.osd_until.is_some_and(|t| now >= t) {
            self.volume.osd_until = None;
            changed = true;
        }
        if self
            .mode_confirm
            .as_ref()
            .is_some_and(|c| now >= c.deadline)
        {
            self.mode_revert(&tr!("no answer"));
            changed = true;
        }
        if self.revert_mode_at.is_some_and(|t| now >= t)
            && (self.nav.screen != Screen::Player || self.music_on())
        {
            self.revert_mode_at = None;
            self.mode_switched = false;
            if let Err(e) = self.switch_mode(None) {
                log::warn!("display: cannot return to UI mode: {e}");
            }
            changed = true;
        }
        if self.player.seeking.scrub.is_some_and(|s| now >= s.at) {
            self.scrub_commit();
            changed = true;
        }
        changed |= self.live_tick(now);
        changed |= self.sleep_timer_tick(now);
        self.stats_tick(now);
        let saver = self.store.get().screen_saver_minutes;
        let playing = self.watching();
        if saver > 0
            && !self.asleep
            && !playing
            && now.duration_since(self.last_input) >= Duration::from_secs(saver as u64 * 60)
        {
            self.sleep(false);
        }
        if self.asleep {
            // The screen is off: nothing to draw until a key wakes it.
            self.arm_tick();
        } else if changed {
            self.sync();
        } else {
            self.sync_tick();
        }
    }
}
