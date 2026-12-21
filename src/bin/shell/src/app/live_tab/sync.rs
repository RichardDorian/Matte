//! Pushing the Live tab into the window: the filters, On now, the time
//! line, the guide's rows and the focused programme at the top.

use super::*;

impl Shell {
    /// An On now card's picture, decoded on a thread the first time
    /// (`None` meanwhile).
    fn live_tab_picture(&mut self, path: Option<String>) -> Option<slint::Image> {
        let path = path?;
        if let Some(p) = self.live.tab.pictures.get(&path) {
            return p.clone();
        }
        self.live.tab.pictures.insert(path.clone(), None);
        let scale = self.picture_scale();
        std::thread::Builder::new()
            .name("live-card".into())
            .spawn(move || {
                let img = fill_picture(&path, CARD, scale);
                on_ui(move |s| {
                    s.live.tab.pictures.insert(path, img.map(slint::Image::from_rgb8));
                });
            })
            .ok();
        None
    }

    /// Push the tab to the window.
    pub(in crate::app) fn sync_live_tab(&mut self, ui: &AppWindow) {
        ui.set_tab(self.nav.tab.index());
        ui.set_live_tab(self.live_has_channels());
        if !self.live.tab.shown {
            return;
        }
        let now = time::now();
        self.live.tab.minute = now / 60;
        self.sync_live_filters(ui);
        let refreshing = !self.live_news().1.is_empty();
        ui.set_live_refreshing(refreshing);
        self.sync_live_on_now(ui, now);
        self.sync_live_time_line(ui, now);
        let focused_block = self.sync_live_guide(ui, now);

        // The top: what is focused.
        let hero = self.live_hero(focused_block, now);
        ui.set_live_hero(hero);
        self.sync_live_empty(ui, refreshing);
    }

    /// The filters above the guide, and which zone and card have focus.
    fn sync_live_filters(&self, ui: &AppWindow) {
        let icons = ui.global::<crate::Icons>();
        let t = &self.live.tab;
        update_model(
            &t.m_filters,
            t.filters
                .iter()
                .map(|(f, label)| LiveChip {
                    label: label.as_str().into(),
                    icon: match f {
                        Filter::Favourites => icons.get_star(),
                        _ => SharedString::new(),
                    },
                })
                .collect(),
        );
        ui.set_live_filters(ModelRc::from(t.m_filters.clone()));
        ui.set_live_filter(t.filter as i32);
        ui.set_live_zone(match t.zone {
            Zone::Chips => 0,
            Zone::OnNow => 1,
            Zone::Guide => 2,
        });
        ui.set_live_card(t.card as i32);
    }

    /// On now: a card for each channel, what it plays and how far.
    fn sync_live_on_now(&mut self, ui: &AppWindow, now: i64) {
        let mut cards = Vec::new();
        for k in 0..self.live.tab.on_now.len() {
            let i = self.live.tab.on_now[k];
            let (r, ch) = {
                let c = &self.live.tab.channels[i];
                (c.r.clone(), c.ch.clone())
            };
            let g = self.live.tab.guide(&self.live.store, &r);
            let p = matte_live::now_next(&g, now).0.cloned();
            let logo = self.live_logo(ch.logo.clone());
            let picture = self.live_tab_picture(p.as_ref().and_then(|p| p.image.clone()));
            cards.push(LiveCard {
                title: p
                    .as_ref()
                    .map_or(ch.name.as_str(), |p| p.title.as_str())
                    .into(),
                channel: ch.name.as_str().into(),
                left: p
                    .as_ref()
                    .map(|p| time::left(p.end - now))
                    .unwrap_or_default()
                    .into(),
                progress: p.as_ref().map_or(-1.0, |p| elapsed(p, now)),
                has_picture: picture.is_some(),
                picture: picture.unwrap_or_default(),
                has_logo: logo.is_some(),
                logo: logo.unwrap_or_default(),
            });
        }
        update_model(&self.live.tab.m_cards, cards);
        ui.set_live_cards(ModelRc::from(self.live.tab.m_cards.clone()));
    }

    /// The time line over the guide, and where now is on it.
    fn sync_live_time_line(&self, ui: &AppWindow, now: i64) {
        let window = self.live.tab.window;
        let ticks: Vec<GuideTick> = (0..guide::WINDOW / guide::SLOT)
            .map(|k| {
                let at = window + k * guide::SLOT;
                GuideTick {
                    x: k as f32 * guide::SLOT as f32 / guide::WINDOW as f32,
                    label: if k == 0 {
                        format!("{} · {}", time::day(at, now), time::hm(at))
                    } else {
                        time::hm(at)
                    }
                    .into(),
                }
            })
            .collect();
        update_model(&self.live.tab.m_ticks, ticks);
        ui.set_live_ticks(ModelRc::from(self.live.tab.m_ticks.clone()));
        ui.set_live_now_x(((now - window) as f32 / guide::WINDOW as f32).clamp(0.0, 1.0));
    }

    /// The guide's rows on screen; the focused block, for the top.
    fn sync_live_guide(&mut self, ui: &AppWindow, now: i64) -> Option<guide::Block> {
        let window = self.live.tab.window;
        let (row, top, zone, focus) = {
            let t = &self.live.tab;
            (t.row, t.top, t.zone, t.focus)
        };
        let focus_blocks = self.live.tab.row_blocks(&self.live.store, row, now);
        let focused_block = match focus {
            Focus::At(at) if !focus_blocks.is_empty() => {
                Some(focus_blocks[guide::at(&focus_blocks, at)])
            }
            _ => None,
        };
        let mut rows = Vec::new();
        for k in top..(top + ROWS).min(self.live.tab.list.len()) {
            let i = self.live.tab.list[k];
            let (r, ch) = {
                let c = &self.live.tab.channels[i];
                (c.r.clone(), c.ch.clone())
            };
            let g = self.live.tab.guide(&self.live.store, &r);
            let blocks = guide::blocks(&g, now);
            let here = zone == Zone::Guide && k == row;
            let cells: Vec<GuideCell> = blocks
                .iter()
                .filter_map(|b| {
                    let (x0, x1) = guide::span(b, window)?;
                    let p = b.programme.map(|k| &g[k]);
                    Some(GuideCell {
                        x: x0,
                        w: x1 - x0,
                        title: p.map_or_else(|| tr!("No information"), |p| p.title.clone()).into(),
                        time: p
                            .map(|p| time::span(p.start, p.end))
                            .unwrap_or_default()
                            .into(),
                        focused: here && Some(*b) == focused_block && focus != Focus::Channel,
                        on: b.start <= now && p.is_some(),
                        gap: p.is_none(),
                    })
                })
                .collect();
            let logo = self.live_logo(ch.logo.clone());
            rows.push(GuideRow {
                number: ch.number.as_str().into(),
                name: ch.name.as_str().into(),
                has_logo: logo.is_some(),
                logo: logo.unwrap_or_default(),
                favourite: self.live.tab.favourites.contains(&r),
                channel_focused: here && focus == Focus::Channel,
                cells: ModelRc::new(VecModel::from(cells)),
            });
        }
        update_model(&self.live.tab.m_rows, rows);
        ui.set_live_rows(ModelRc::from(self.live.tab.m_rows.clone()));
        focused_block
    }

    /// What the tab says without channels, or with none the filter keeps.
    fn sync_live_empty(&self, ui: &AppWindow, refreshing: bool) {
        let t = &self.live.tab;
        let (empty, empty_action) = if !t.channels.is_empty() {
            (String::new(), String::new())
        } else if refreshing {
            (tr!("Your channel apps are publishing their channels…"), String::new())
        } else if t.providers.iter().any(|(id, _)| id == IPTV) {
            (
                tr!("No channels yet. Add some in IPTV or the App Store."),
                tr!("Open IPTV"),
            )
        } else {
            (
                tr!("No channels yet. Install a channel app from the App Store."),
                String::new(),
            )
        };
        ui.set_live_empty(empty.into());
        ui.set_live_empty_action(empty_action.into());
        ui.set_live_list_empty(t.list.is_empty() && !t.channels.is_empty());
    }

    /// The focused programme (or channel) at the top.
    fn live_hero(&mut self, block: Option<guide::Block>, now: i64) -> LiveHero {
        let t = &self.live.tab;
        let Some((r, ch)) = t
            .focused_channel()
            .map(|c| (c.r.clone(), c.ch.clone()))
            .filter(|_| t.zone != Zone::Chips || !t.on_now.is_empty() || !t.list.is_empty())
        else {
            return LiveHero::default();
        };
        let (zone, focus) = (t.zone, t.focus);
        let favourite = t.favourites.contains(&r);
        let provider = t
            .providers
            .iter()
            .find(|(id, _)| *id == r.provider)
            .map_or(r.provider.clone(), |(_, n)| n.clone());
        let g = self.live.tab.guide(&self.live.store, &r);
        let p = match (zone, block) {
            (Zone::Guide, Some(b)) => b.programme.map(|k| g[k].clone()),
            (Zone::Guide, None) => None,
            _ => matte_live::now_next(&g, now).0.cloned(),
        };
        let on_channel = zone == Zone::Guide && focus == Focus::Channel;
        let logo = self.live_logo(ch.logo.clone());
        let mut h = LiveHero {
            shown: true,
            number: ch.number.as_str().into(),
            channel: ch.name.as_str().into(),
            has_logo: logo.is_some(),
            logo: logo.unwrap_or_default(),
            favourite,
            progress: -1.0,
            ..Default::default()
        };
        match &p {
            Some(p) if !on_channel => {
                let live = p.start <= now;
                h.live = live;
                h.title = p.title.as_str().into();
                let sub: Vec<&str> = [p.episode.as_str(), p.subtitle.as_str()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect();
                h.subtitle = sub.join(" · ").into();
                let mut meta = vec![if live {
                    format!(
                        "{} · {}",
                        time::span(p.start, p.end),
                        time::left(p.end - now)
                    )
                } else {
                    format!(
                        "{} · {}",
                        time::day(p.start, now),
                        time::span(p.start, p.end)
                    )
                }];
                if !p.categories.is_empty() {
                    meta.push(
                        p.categories
                            .iter()
                            .take(3)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                }
                if !p.rating.is_empty() {
                    meta.push(p.rating.clone());
                }
                h.meta = meta.join("  ·  ").into();
                h.description = p.description.as_str().into();
                if live {
                    h.progress = elapsed(p, now);
                    h.hint = tr!("OK  Watch").into();
                }
            }
            _ => {
                h.title = ch.name.as_str().into();
                let mut meta = vec![tr!("From {}", provider)];
                if !ch.groups.is_empty() {
                    meta.push(ch.groups.join(", "));
                }
                h.meta = meta.join("  ·  ").into();
                if p.is_none() && !on_channel {
                    h.description = tr!("No programme information for this channel.").into();
                }
                h.hint = if !on_channel {
                    tr!("OK  Watch")
                } else if favourite {
                    tr!("OK  Remove from favourites")
                } else {
                    tr!("OK  Add to favourites")
                }
                .into();
            }
        }
        h
    }
}
