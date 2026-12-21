//! Pushing the player screen into the window: what plays, its controls,
//! time and progress bar, buttons and panels.

use super::*;

impl Shell {
    /// The player controls are up: paused (unless Back hid them), just
    /// touched, or focus on its buttons (and their panels).
    pub(in crate::app) fn player_controls_shown(&self) -> bool {
        let p = &self.player;
        self.nav.player_button.is_some()
            || self.music_look()
            || self.nav.live_guide.is_some()
            || self.live_error().is_some()
            || p.seeking.scrub.is_some()
            || (p.state != Some(PlaybackState::Playing) && !p.controls_hidden)
            || p.controls_until.is_some_and(|t| Instant::now() < t)
    }

    pub(in crate::app) fn sync_player_controls(&self, ui: &AppWindow) {
        let shown = self.player_controls_shown();
        ui.set_player_controls(shown);
        self.sync_player_time(ui, shown);
    }

    /// How far the music is, on its card in Quick settings: only while the
    /// panel is open.
    pub(in crate::app) fn sync_quick_music_progress(&self, ui: &AppWindow) {
        if !self.nav.quick_open || !self.music_on() {
            return;
        }
        let p = &self.player;
        let dur = p.info.as_ref().map(|i| i.duration_ms).unwrap_or(0);
        let at = if dur == 0 {
            0.0
        } else {
            p.position_ms as f32 / dur as f32
        };
        ui.set_quick_music_progress(at.clamp(0.0, 1.0));
        let on = if dur > 0 { p.position_ms.min(dur) } else { p.position_ms };
        ui.set_quick_music_elapsed(data::fmt_duration(on).into());
        ui.set_quick_music_duration(if dur > 0 {
            data::fmt_duration(dur).into()
        } else {
            "".into()
        });
    }

    /// The time and progress bar, only while the controls show them
    /// (hidden, they'd be redrawn for nothing; they're set again when the
    /// controls come up).
    pub(in crate::app) fn sync_player_time(&self, ui: &AppWindow, shown: bool) {
        let p = &self.player;
        let Some(_) = &p.now else { return };
        if !shown || self.nav.screen != Screen::Player {
            return;
        }
        if self.live.session.is_some() {
            return self.sync_live_time(ui);
        }
        let known = p.info.as_ref().map(|i| i.duration_ms).unwrap_or(0);
        let dur = known.max(1);
        // Seeking: the time where the viewer takes it, its picture, and
        // the fill where it plays.
        let scrub = p.seeking.scrub.map(|s| s.to_ms);
        let at = scrub.unwrap_or(p.position_ms);
        ui.set_player_scrubbing(scrub.is_some());
        ui.set_player_head((at as f32 / dur as f32).clamp(0.0, 1.0));
        let trick = scrub.and(p.seeking.shown.as_ref()).map(|s| s.1.clone());
        ui.set_player_has_trick(trick.is_some());
        if let Some(t) = trick {
            ui.set_player_trick(t);
        }
        let left = dur.saturating_sub(at);
        ui.set_player_elapsed(data::fmt_duration(at).into());
        ui.set_player_remaining(if known > 0 {
            format!("-{}", data::fmt_duration(left)).into()
        } else {
            "".into()
        });
        ui.set_player_progress((p.position_ms as f32 / dur as f32).clamp(0.0, 1.0));
        // When it ends, played from here at its pace (a stream never ends).
        let ends = if known > 0 {
            let tm = local_time(unix_now() + (left / 1000) as i64);
            tr!("Ends at {}:{}", format!("{:02}", tm.tm_hour), format!("{:02}", tm.tm_min))
        } else {
            String::new()
        };
        ui.set_player_ends_at(ends.into());
        // The chapter in use moves with playback.
        if self.nav.player_panel && self.nav.player_button == Some(PlayerButton::Chapters) {
            self.sync_player_list(PlayerButton::Chapters);
        }
    }

    /// After the player's position or figures: its controls and its Info
    /// panel, nothing else.
    pub(in crate::app) fn sync_player_light(&mut self) {
        if self.asleep {
            return;
        }
        let Some(ui) = self.ui.upgrade() else { return };
        self.sync_player_controls(&ui);
        self.sync_quick_music_progress(&ui);
        self.lyrics_follow();
        if self.nav.screen == Screen::Player {
            self.sync_lyrics(&ui);
        }
        if self.info_panel_open() {
            self.sync_player_info();
        }
    }

    /// The lyrics in place of the cover, if they are.
    pub(in crate::app) fn sync_lyrics(&self, ui: &AppWindow) {
        let v = self.lyrics_view();
        ui.set_player_lyrics_on(v.is_some());
        if let Some(v) = v {
            update_model(&self.m_player.lyrics, v.rows);
            ui.set_player_lyrics_scroll(v.scroll);
        }
    }

    pub(in crate::app) fn info_panel_open(&self) -> bool {
        self.nav.screen == Screen::Player
            && self.nav.player_panel
            && self.nav.player_button == Some(PlayerButton::Info)
    }

    /// The Info panel's rows: video and display on the left, sound and the
    /// rest on the right.
    pub(in crate::app) fn sync_player_info(&self) {
        let (mut left, mut right) = (Vec::new(), Vec::new());
        let music = self.music_look();
        let mut last = "";
        for l in self.player_info_lines() {
            let header = if l.header != last { l.header } else { "" };
            last = l.header;
            let row = InfoRow {
                header: matte_i18n::translate("", header, &[]).into(),
                label: matte_i18n::translate("", l.label, &[]).into(),
                value: l.value.into(),
                warn: l.warn,
            };
            if matches!(l.header, "VIDEO" | "DISPLAY") || (music && l.header == "AUDIO") {
                left.push(row)
            } else {
                right.push(row)
            }
        }
        update_model(&self.m_player.info_left, left);
        update_model(&self.m_player.info_right, right);
    }

    /// A list panel's rows.
    pub(in crate::app) fn sync_player_list(&self, b: PlayerButton) {
        let rows = self
            .panel_lines(b)
            .into_iter()
            .map(|l| PanelRow {
                label: l.label.into(),
                detail: l.detail.into(),
                selected: l.selected,
            })
            .collect();
        update_model(&self.m_player.list, rows);
    }

    /// The player screen: what plays, its buttons, the open panel.
    pub(in crate::app) fn sync_player(&self, ui: &AppWindow) {
        let p = &self.player;
        let screen = self.nav.screen;
        if let Some(now) = &p.now {
            self.sync_player_now(ui, now);
        }
        ui.set_player_video(p.video && screen == Screen::Player);
        ui.set_player_playing(p.state == Some(PlaybackState::Playing));
        ui.set_player_opening(p.state == Some(PlaybackState::Opening));
        self.sync_player_controls(ui);
        self.sync_lyrics(ui);

        self.sync_player_buttons(ui);
        let open = self.nav.player_panel && screen == Screen::Player;
        ui.set_player_panel_open(open);
        ui.set_player_list_focus(self.nav.player_row as i32);
        ui.set_player_scroll(self.nav.player_row as i32);
        match self.nav.player_button {
            Some(PlayerButton::Info) if open => self.sync_player_info(),
            Some(b) if open && b.is_list() => self.sync_player_list(b),
            _ => {}
        }
    }

    /// What plays: its title, badges and chapters on the bar, its About
    /// panel, and the music's cover.
    fn sync_player_now(&self, ui: &AppWindow, now: &NowPlaying) {
        let p = &self.player;
        let m = &self.m_player;
        ui.set_player_title(now.title.as_str().into());
        ui.set_player_subtitle(now.subtitle.as_str().into());
        update_model(
            &m.badges,
            self.player_badges()
                .into_iter()
                .map(SharedString::from)
                .collect(),
        );
        let dur = p.info.as_ref().map_or(0, |i| i.duration_ms);
        update_model(
            &m.segments,
            tracks::bar_segments(&now.chapters, dur)
                .into_iter()
                .map(|(start, end)| BarSegment { start, end })
                .collect(),
        );
        match &now.about {
            Some(a) => {
                ui.set_player_about_title(
                    if a.title.is_empty() {
                        now.title.as_str()
                    } else {
                        a.title.as_str()
                    }
                    .into(),
                );
                ui.set_player_about_details(tracks::about_details(a).into());
                ui.set_player_about_overview(a.overview.as_str().into());
                update_model(
                    &m.credits,
                    a.credits
                        .iter()
                        .map(|(role, name)| InfoRow {
                            header: "".into(),
                            label: role.into(),
                            value: name.into(),
                            warn: false,
                        })
                        .collect(),
                );
            }
            None => update_model(&m.credits, vec![]),
        }
        let music = self.music_look();
        let art = self.music.art.as_ref().filter(|_| music);
        // The app's own picture, else the cover.
        let poster = p.poster.as_ref().or(art.map(|a| &a.about));
        ui.set_player_about_has_poster(poster.is_some());
        ui.set_player_about_poster(poster.cloned().unwrap_or_default());
        ui.set_player_about_square(p.poster.is_none() && art.is_some());
        ui.set_player_music(music);
        ui.set_player_has_cover(art.is_some());
        ui.set_player_thumb(art.map(|a| a.quick.clone()).unwrap_or_default());
        ui.set_player_cover(art.map(|a| a.cover.clone()).unwrap_or_default());
        ui.set_player_backdrop(art.map(|a| a.backdrop.clone()).unwrap_or_default());
    }

    /// The buttons under the bar, shuffle and repeat, and which has focus.
    fn sync_player_buttons(&self, ui: &AppWindow) {
        let m = &self.m_player;
        let buttons = self.player_buttons();
        let kind = |b: PlayerButton| match b {
            PlayerButton::About => 0,
            PlayerButton::Subtitles => 1,
            PlayerButton::Audio => 2,
            PlayerButton::Chapters => 3,
            PlayerButton::Info => 4,
            PlayerButton::Live => 5,
            PlayerButton::Previous => 6,
            PlayerButton::Next => 7,
            PlayerButton::Shuffle => 8,
            PlayerButton::Repeat => match self.music.session.as_ref().map(|s| s.queue.repeat) {
                Some(Repeat::One) => 10,
                _ => 9,
            },
            PlayerButton::Queue => 11,
            PlayerButton::Lyrics => 12,
        };
        let queue = self.music.session.as_ref().map(|s| &s.queue);
        ui.set_player_shuffle(queue.is_some_and(|q| q.shuffle));
        ui.set_player_repeat(queue.is_some_and(|q| q.repeat != Repeat::Off));
        update_model(&m.buttons, buttons.iter().map(|b| kind(*b)).collect());
        let focus = self
            .nav
            .player_button
            .and_then(|b| buttons.iter().position(|x| *x == b));
        // In the lyrics: neither a button nor the progress bar (-1) has it.
        ui.set_player_button_focus(match self.nav.player_lyrics {
            Some(_) => buttons.len() as i32,
            None => focus.map_or(-1, |i| i as i32),
        });
    }
}
