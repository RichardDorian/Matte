//! Pushing live TV into the window: the player's time line while live,
//! the banner, the channel list and the channels' logos.

use super::*;

impl Shell {
    /// The player's time line while live: the programme's, from its start
    /// to its end, filled up to now. Paused or behind live (or moving the
    /// playhead): what is kept, the playhead in it, the time it shows on
    /// the left and how far behind live on the right.
    pub(in crate::app) fn sync_live_time(&self, ui: &AppWindow) {
        let Some(s) = &self.live.session else { return };
        let span = self.live_span();
        let shifted = span.is_some_and(|(at, len)| {
            at < len
                || self.player.state != Some(PlaybackState::Playing)
                || self.player.seeking.scrub.is_some()
        });
        ui.set_player_live_shift(shifted);
        ui.set_player_live_behind(
            span.filter(|(at, len)| len - at >= 1000)
                .map_or(String::new(), |(at, len)| behind_text(len - at))
                .into(),
        );
        if let (true, Some((at, len))) = (shifted, span) {
            let scrub = self.player.seeking.scrub.map(|s| s.to_ms.min(len));
            let head = scrub.unwrap_or(at);
            let frac = |ms: u64| (ms as f32 / len.max(1) as f32).clamp(0.0, 1.0);
            ui.set_player_scrubbing(scrub.is_some());
            ui.set_player_has_trick(false);
            ui.set_player_head(if len == 0 { 1.0 } else { frac(head) });
            ui.set_player_progress(if len == 0 { 1.0 } else { frac(at) });
            // Under the playhead, the time it shows (Live at the end); on
            // the right, how far behind live that is.
            let head_behind = len.saturating_sub(head);
            let at_end = head_behind < 1000;
            ui.set_player_elapsed(
                if at_end {
                    tr!("Live")
                } else {
                    time::hm(time::now() - (head_behind / 1000) as i64)
                }
                .into(),
            );
            ui.set_player_remaining(
                if at_end {
                    String::new()
                } else {
                    behind_text(head_behind)
                }
                .into(),
            );
            ui.set_player_ends_at("".into());
            return;
        }
        let now = time::now();
        let (progress, from, to, left) = match &s.on {
            Some(p) => (
                elapsed(p, now),
                time::hm(p.start),
                time::hm(p.end),
                time::left(p.end - now),
            ),
            None => (0.0, String::new(), String::new(), String::new()),
        };
        ui.set_player_scrubbing(false);
        ui.set_player_has_trick(false);
        ui.set_player_head(progress);
        ui.set_player_progress(progress);
        ui.set_player_elapsed(from.into());
        ui.set_player_remaining(to.into());
        ui.set_player_ends_at(left.into());
    }

    /// The banner (the channel, what is next, what is wrong) and the
    /// channel list.
    pub(in crate::app) fn sync_live(&mut self, ui: &AppWindow) {
        let Some(logo) = self.live.session.as_ref().map(|s| s.channel.logo.clone()) else {
            ui.set_player_live(false);
            ui.set_player_live_guide_open(false);
            return;
        };
        let logo = self.live_logo(logo);
        let Some(s) = &self.live.session else { return };
        ui.set_player_live(true);
        ui.set_player_live_number(s.channel.number.as_str().into());
        ui.set_player_live_name(s.channel.name.as_str().into());
        ui.set_player_live_has_logo(logo.is_some());
        ui.set_player_live_logo(logo.unwrap_or_default());
        let next = s
            .next
            .as_ref()
            .map(|p| tr!("Next  {}  {}", time::hm(p.start), p.title))
            .unwrap_or_default();
        ui.set_player_live_next(next.into());
        let status = match (&s.error, s.resolving, self.player.state) {
            (Some(e), _, _) => e.clone(),
            (None, true, _) | (None, _, Some(PlaybackState::Opening)) => tr!("Tuning…"),
            _ => String::new(),
        };
        ui.set_player_live_status(status.into());
        ui.set_player_live_failed(s.error.is_some());

        let open = self
            .nav
            .live_guide
            .filter(|_| self.nav.screen == Screen::Player);
        ui.set_player_live_guide_open(open.is_some());
        ui.set_player_live_guide_focus(open.map_or(-1, |i| i as i32));
        if open.is_some() {
            let rows = self.live_rows();
            update_model(&self.m_live_rows, rows);
        }
    }

    /// The channel list's rows: every channel zapped through, what is on.
    fn live_rows(&mut self) -> Vec<LiveRow> {
        let Some(s) = &self.live.session else {
            return vec![];
        };
        let now = time::now();
        let (zap, on) = (s.zap.clone(), s.at);
        let mut lineups: HashMap<String, Option<matte_live::Lineup>> = HashMap::new();
        let mut rows = Vec::with_capacity(zap.len());
        for (i, c) in zap.iter().enumerate() {
            let ch = lineups
                .entry(c.provider.clone())
                .or_insert_with(|| self.live.store.lineup(&c.provider))
                .as_ref()
                .and_then(|l| l.channels.iter().find(|x| x.id == c.channel))
                .cloned();
            let guide = self.live.store.guide(c);
            let (p, _) = matte_live::now_next(&guide, now);
            let logo = self.live_logo(ch.as_ref().and_then(|ch| ch.logo.clone()));
            rows.push(LiveRow {
                number: ch.as_ref().map_or("", |c| c.number.as_str()).into(),
                name: ch
                    .as_ref()
                    .map_or(c.channel.as_str(), |c| c.name.as_str())
                    .into(),
                has_logo: logo.is_some(),
                logo: logo.unwrap_or_default(),
                title: p.map_or("", |p| p.title.as_str()).into(),
                time: p
                    .map(|p| time::span(p.start, p.end))
                    .unwrap_or_default()
                    .into(),
                progress: p.map_or(-1.0, |p| elapsed(p, now)),
                on: i == on,
            });
        }
        rows
    }

    /// A channel's logo, fitted in its box; decoded on a thread the first
    /// time (`None` meanwhile).
    pub(in crate::app) fn live_logo(&mut self, path: Option<String>) -> Option<slint::Image> {
        let path = path?;
        if let Some(l) = self.live.logos.get(&path) {
            return l.clone();
        }
        // Asked for once: `None` until it is decoded.
        self.live.logos.insert(path.clone(), None);
        let scale = self.picture_scale();
        std::thread::Builder::new()
            .name("logo".into())
            .spawn(move || {
                let img = matte_picture::open(std::path::Path::new(&path))
                    .map_err(|e| log::warn!("live: {path}: {e}"))
                    .ok()
                    .map(|i| {
                        let i = i.into_rgba8();
                        let size = matte_picture::contain_size(
                            (i.width(), i.height()),
                            matte_picture::px(LOGO, scale),
                            true,
                        );
                        matte_picture::rgba_buffer(&matte_picture::resize_rgba(&i, size))
                    });
                on_ui(move |s| {
                    s.live.logos.insert(path, img.map(matte_picture::rgba_image));
                });
            })
            .ok();
        None
    }

    /// The window's scale changed: logos are made again for it.
    pub(in crate::app) fn live_rescale(&mut self) {
        self.live.logos.clear();
    }
}
