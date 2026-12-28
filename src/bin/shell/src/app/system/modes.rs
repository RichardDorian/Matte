//! The mode: the resolution and refresh rate apps pick, tried with
//! "Keep this?" and gone back from without an answer, and whether HDR can
//! be had.

use super::*;

impl Shell {
    /// The rate Auto gives at `size`: Auto's own at its resolution, else
    /// the TV's rate closest to it.
    fn auto_at(d: &DisplayState, size: (u32, u32)) -> Option<Mode> {
        if size == d.auto_mode.size() {
            Some(d.auto_mode)
        } else {
            matte_display::modes::closest_rate(&d.offered, size, d.auto_mode.refresh)
        }
    }

    /// The TV's mode for a resolution and refresh rate setting (`None`:
    /// Auto), as Settings > Picture > Advanced offers them.
    fn mode_for(&self, size: Option<(u32, u32)>, hz: Option<f64>) -> Option<Mode> {
        let d = self.display()?;
        let size = size.unwrap_or_else(|| d.auto_mode.size());
        let rates = matte_display::modes::rates_at(&d.offered, size);
        match hz.and_then(|hz| matte_display::modes::find_refresh(&rates, hz)) {
            Some(m) => Some(m),
            None => Self::auto_at(&d, size),
        }
    }

    /// Try a resolution and refresh rate (asked by `app`) and ask the
    /// viewer to keep it.
    pub(in crate::app) fn pick_mode(
        &mut self,
        size: Option<(u32, u32)>,
        hz: Option<f64>,
        app: Option<u64>,
    ) {
        let (Some(previous), Some(mode)) =
            (self.display().map(|d| d.ui_mode), self.mode_for(size, hz))
        else {
            log::warn!("display: no mode for {size:?} at {hz:?} Hz");
            return self.mode_result(app, false, tr!("No display is owned here"));
        };
        if mode == previous {
            // Same signal (e.g. Auto is 60 Hz and 60 Hz was picked): nothing
            // to confirm, just remember the choice.
            let saved = self.store.update(move |s| {
                s.ui_resolution = size;
                s.ui_refresh_hz = hz;
            });
            if let Err(e) = saved {
                self.save_failed(e);
            }
            return self.mode_result(app, true, String::new());
        }
        // Playback may have left the output at a content rate.
        self.revert_mode_at = None;
        self.mode_switched = false;
        match self.set_ui_mode(mode) {
            Ok(()) => {
                log::info!(
                    "display: trying {} (was {})",
                    mode.label(),
                    previous.label()
                );
                self.mode_confirm = Some(ModeConfirm {
                    previous,
                    new_mode: mode,
                    new_size: size,
                    new_hz: hz,
                    deadline: Instant::now() + Duration::from_secs(MODE_CONFIRM_SECS),
                    app,
                });
                self.nav.dialog = Some(Dialog {
                    kind: DialogKind::ConfirmMode,
                    focus: CONFIRM_REVERT,
                });
            }
            Err(e) => {
                log::warn!("display: can't switch to {}: {e}", mode.label());
                let text = tr!("The TV couldn't switch to {}", mode_change_label(previous, mode));
                self.toast(text.clone(), 2);
                self.mode_result(app, false, text);
            }
        }
    }

    /// The viewer's answer to "Keep this?".
    pub(in crate::app) fn confirm_mode(&mut self, keep: bool) {
        if !keep {
            return self.mode_revert(&tr!("not kept"));
        }
        let Some(c) = self.mode_confirm.take() else {
            return;
        };
        let (size, hz) = (c.new_size, c.new_hz);
        let saved = self.store.update(move |s| {
            s.ui_resolution = size;
            s.ui_refresh_hz = hz;
        });
        let text = tr!("Now {}", mode_change_label(c.previous, c.new_mode));
        match saved {
            Ok(()) => self.flash(text.clone(), 0),
            Err(e) => self.save_failed(e),
        }
        self.mode_result(c.app, true, text);
    }

    /// Go back to the mode from before the pending change.
    pub(in crate::app) fn mode_revert(&mut self, why: &str) {
        let Some(c) = self.mode_confirm.take() else {
            return;
        };
        if self
            .nav
            .dialog
            .is_some_and(|d| d.kind == DialogKind::ConfirmMode)
        {
            self.nav.dialog = None;
        }
        let text = match self.set_ui_mode(c.previous) {
            Ok(()) => {
                log::info!("display: back to {} ({why})", c.previous.label());
                let t = tr!("Back to {}", mode_change_label(c.new_mode, c.previous));
                self.toast(t.clone(), 1);
                t
            }
            Err(e) => {
                log::warn!(
                    "display: can't go back to {} ({why}): {e}",
                    c.previous.label()
                );
                let t = tr!("Couldn't go back to {}", mode_change_label(c.new_mode, c.previous));
                self.toast(t.clone(), 2);
                t
            }
        };
        self.mode_result(c.app, false, text);
    }

    fn mode_result(&mut self, app: Option<u64>, kept: bool, message: String) {
        if let Some(r) = app.and_then(|g| self.running(g)) {
            r.send(&AppEvent::System(SystemEvent::ModeResult { kept, message }));
        }
        self.system_news();
    }

    /// Why HDR can't work on this output, if it can't.
    pub(in crate::app) fn hdr_unavailable(&self) -> Option<String> {
        let d = self.display()?;
        let caps = matte_display::caps::Caps {
            offered: &d.offered,
            ui_mode: d.ui_mode,
            hdr_pq: d.hdr_pq,
            hdr_hlg: d.hdr_hlg,
            hdr10_plus: d.hdr10_plus,
            hdr_metadata: d.hdr_metadata,
            hdr_dynamic_metadata: d.hdr_dynamic_metadata,
            driver: &d.driver,
            max_bpc: d.max_bpc,
            tv_vrr: d.tv_vrr,
            vrr_capable: d.vrr_capable,
        };
        matte_display::caps::hdr_unavailable(&caps)
    }
}
