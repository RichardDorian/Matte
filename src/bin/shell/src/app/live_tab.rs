//! The Live tab (decision 0034): what is on the channels every channel
//! provider publishes, on the Home screen.
//!
//! Providers (an IPTV playlist, a tuner, a service's app) publish their
//! channels and guide to the shell, which keeps them (`matte_live::Store`).
//! The tab shows, top to bottom: the focused programme (and its channel
//! playing muted beside it, the preview), filters (all channels,
//! favourites, each provider, each kind of channel), what is on now, and
//! the guide, channels down and time across. OK on what is on plays it
//! full screen, zapping through the channels the filter keeps.
//!
//! Pushing the tab into the window is `sync`'s.

use super::live_guide::{self as guide, Focus};
use super::*;
use crate::{GuideCell, GuideRow, GuideTick, LiveCard, LiveChip, LiveHero};
use matte_ipc::app::{ChannelRef, LiveChannel, Programme, Rect};
use matte_live::time;
use std::collections::HashMap;

mod sync;

/// Guide rows built at a time: what fits under the time line.
const ROWS: usize = 7;
/// Cards in the On now row.
const ON_NOW: usize = 15;
/// On now cards' pictures, 16:9.
const CARD: (f32, f32) = (360.0, 203.0);
/// The IPTV app: where to go when there are no channels yet.
const IPTV: &str = "matte.iptv";
/// The preview: where on the stage (live.slint's), and how long focus
/// rests on a channel before it plays (scrolling past opens no stream).
const PREVIEW: Rect = Rect {
    x: 1344,
    y: 150,
    w: 480,
    h: 270,
};
const PREVIEW_AFTER: Duration = Duration::from_millis(700);

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Zone {
    #[default]
    Chips,
    OnNow,
    Guide,
}

/// A filter above the guide.
#[derive(Debug, Clone, PartialEq)]
enum Filter {
    All,
    Favourites,
    Provider(String),
    Group(String),
}

struct Chan {
    r: ChannelRef,
    ch: LiveChannel,
}

pub(super) struct LiveTab {
    /// On screen at the last look (`live_tab_follow`).
    shown: bool,
    /// The store's revision read last.
    revision: u64,
    /// Channel providers, by id, with their names.
    providers: Vec<(String, String)>,
    /// Every channel, provider after provider, each in its order.
    channels: Vec<Chan>,
    favourites: Vec<ChannelRef>,
    recent: Vec<ChannelRef>,
    filters: Vec<(Filter, String)>,
    filter: usize,
    /// The channels the filter keeps (indices in `channels`).
    list: Vec<usize>,
    /// The On now row's channels (indices in `channels`).
    on_now: Vec<usize>,
    zone: Zone,
    card: usize,
    /// The guide: the focused row (in `list`), the first shown, focus on
    /// it, and the window's start.
    row: usize,
    top: usize,
    focus: Focus,
    window: i64,
    guides: HashMap<ChannelRef, Rc<Vec<Programme>>>,
    /// On now cards' pictures, decoded (None: loading, or it didn't).
    pictures: HashMap<String, Option<slint::Image>>,
    /// The channel the preview was last asked for, and when to ask for
    /// the one focused (focus rests).
    preview_sent: Option<ChannelRef>,
    preview_at: Option<Instant>,
    /// The minute the tab was drawn at (what is on moves with it).
    minute: i64,
    m_filters: Rc<VecModel<LiveChip>>,
    m_cards: Rc<VecModel<LiveCard>>,
    m_rows: Rc<VecModel<GuideRow>>,
    m_ticks: Rc<VecModel<GuideTick>>,
}

impl Default for LiveTab {
    fn default() -> Self {
        Self {
            shown: false,
            revision: 0,
            providers: Vec::new(),
            channels: Vec::new(),
            favourites: Vec::new(),
            recent: Vec::new(),
            filters: Vec::new(),
            filter: 0,
            list: Vec::new(),
            on_now: Vec::new(),
            zone: Zone::Chips,
            card: 0,
            row: 0,
            top: 0,
            focus: Focus::At(0),
            window: 0,
            guides: HashMap::new(),
            pictures: HashMap::new(),
            preview_sent: None,
            preview_at: None,
            minute: 0,
            m_filters: Rc::new(VecModel::default()),
            m_cards: Rc::new(VecModel::default()),
            m_rows: Rc::new(VecModel::default()),
            m_ticks: Rc::new(VecModel::default()),
        }
    }
}

/// How far into a programme `now` is, 0 to 1.
fn elapsed(p: &Programme, now: i64) -> f32 {
    ((now - p.start) as f32 / (p.end - p.start).max(1) as f32).clamp(0.0, 1.0)
}

impl LiveTab {
    /// The channels the filter keeps, and the On now row.
    fn refilter(&mut self, now: i64) {
        let f = self.filters.get(self.filter).map(|f| f.0.clone());
        self.list = (0..self.channels.len())
            .filter(|&i| {
                let c = &self.channels[i];
                match &f {
                    None | Some(Filter::All) => true,
                    Some(Filter::Favourites) => self.favourites.contains(&c.r),
                    Some(Filter::Provider(p)) => c.r.provider == *p,
                    Some(Filter::Group(g)) => c.ch.groups.iter().any(|x| x.eq_ignore_ascii_case(g)),
                }
            })
            .collect();
        // On now: the channels watched last first, then the others.
        let mut on_now: Vec<usize> = self
            .recent
            .iter()
            .filter_map(|r| {
                self.list
                    .iter()
                    .copied()
                    .find(|&i| self.channels[i].r == *r)
            })
            .collect();
        for &i in &self.list {
            if on_now.len() >= ON_NOW {
                break;
            }
            if !on_now.contains(&i) {
                on_now.push(i);
            }
        }
        on_now.truncate(ON_NOW);
        self.on_now = on_now;
        self.clamp(now);
    }

    fn set_filter(&mut self, i: usize, now: i64) {
        if i != self.filter && i < self.filters.len() {
            self.filter = i;
            self.row = 0;
            self.top = 0;
            self.card = 0;
            self.refilter(now);
        }
    }

    fn clamp(&mut self, now: i64) {
        self.card = self.card.min(self.on_now.len().saturating_sub(1));
        self.row = self.row.min(self.list.len().saturating_sub(1));
        if self.zone == Zone::OnNow && self.on_now.is_empty() {
            self.zone = Zone::Chips;
        }
        if self.zone == Zone::Guide && self.list.is_empty() {
            self.zone = Zone::Chips;
        }
        if self.window < guide::floor_slot(now) {
            self.window = guide::floor_slot(now);
        }
        if let Focus::At(t) = self.focus {
            if t < now {
                self.focus = Focus::At(now);
            }
        }
        if self.row < self.top {
            self.top = self.row;
        } else if self.row >= self.top + ROWS - 1 {
            self.top = self.row + 2 - ROWS;
        }
    }

    fn guide(&mut self, store: &matte_live::Store, r: &ChannelRef) -> Rc<Vec<Programme>> {
        if let Some(g) = self.guides.get(r) {
            return g.clone();
        }
        let g = Rc::new(store.guide(r));
        self.guides.insert(r.clone(), g.clone());
        g
    }

    fn focused_channel(&self) -> Option<&Chan> {
        match self.zone {
            Zone::OnNow => self.on_now.get(self.card).map(|&i| &self.channels[i]),
            _ => self.list.get(self.row).map(|&i| &self.channels[i]),
        }
    }

    /// Focus channel `c` in the guide, if the filter keeps it.
    fn focus_channel(&mut self, c: &ChannelRef, now: i64) {
        if let Some(k) = self.list.iter().position(|&i| self.channels[i].r == *c) {
            self.zone = Zone::Guide;
            self.row = k;
            self.focus = Focus::At(now);
            self.window = guide::floor_slot(now);
            self.clamp(now);
        }
    }

    /// Row `row`'s blocks.
    fn row_blocks(&mut self, store: &matte_live::Store, row: usize, now: i64) -> Vec<guide::Block> {
        let Some(&i) = self.list.get(row) else {
            return vec![];
        };
        let r = self.channels[i].r.clone();
        let g = self.guide(store, &r);
        guide::blocks(&g, now)
    }

    /// The channels the filter keeps, to zap through.
    fn zap(&self) -> Vec<ChannelRef> {
        self.list
            .iter()
            .map(|&i| self.channels[i].r.clone())
            .collect()
    }

    /// The channel the preview shows: the one the top describes.
    fn preview_wanted(&self) -> Option<ChannelRef> {
        if !self.shown || self.channels.is_empty() {
            return None;
        }
        self.focused_channel().map(|c| c.r.clone())
    }
}

impl Shell {
    /// The Live tab is on screen (focus in it or on the tabs).
    pub(super) fn live_tab_shown(&self) -> bool {
        self.nav.screen == Screen::Home && self.nav.tab == Tab::Live && !self.asleep
    }

    /// Channel providers: the apps that provide `live-tv`.
    fn live_providers(&self) -> Vec<(String, String)> {
        self.apps
            .registry
            .apps
            .iter()
            .filter(|a| a.manifest.live_tv())
            .map(|a| (a.manifest.id.clone(), a.manifest.name.clone()))
            .collect()
    }

    /// Whether any provider has published a channel: without one, Home
    /// has no Live tab.
    pub(super) fn live_has_channels(&self) -> bool {
        self.live_providers()
            .iter()
            .any(|(id, _)| self.live_channels_of(id) > 0)
    }

    /// Read what the providers published again.
    fn live_tab_reload(&mut self) {
        let now = time::now();
        let providers = self.live_providers();
        let store = &self.live.store;
        let t = &mut self.live.tab;
        t.revision = self.live.revision;
        t.providers = providers;
        let ids: Vec<String> = t.providers.iter().map(|(id, _)| id.clone()).collect();
        // Focus stays on its channel in the guide (an update came).
        let focused = (t.zone == Zone::Guide)
            .then(|| t.focused_channel().map(|c| c.r.clone()))
            .flatten();
        t.channels.clear();
        for p in &ids {
            if let Some(l) = store.lineup(p) {
                t.channels.extend(l.channels.into_iter().map(|ch| Chan {
                    r: ChannelRef {
                        provider: p.clone(),
                        channel: ch.id.clone(),
                    },
                    ch,
                }));
            }
        }
        let viewer = store.viewer();
        t.favourites = viewer.favourites;
        t.recent = viewer.recent.into_iter().map(|w| w.channel).collect();
        t.guides.clear();
        // The filters: everything, the favourites, each provider (when
        // there are several), each kind of channel.
        let current = t.filters.get(t.filter).map(|f| f.0.clone());
        let mut filters = vec![(Filter::All, tr!("All channels"))];
        if !t.favourites.is_empty() {
            filters.push((Filter::Favourites, tr!("Favourites")));
        }
        let with_channels: Vec<&String> = ids
            .iter()
            .filter(|p| t.channels.iter().any(|c| c.r.provider == **p))
            .collect();
        if with_channels.len() > 1 {
            for p in with_channels {
                let name = t
                    .providers
                    .iter()
                    .find(|(id, _)| id == p)
                    .map_or(p.clone(), |(_, n)| n.clone());
                filters.push((Filter::Provider(p.clone()), name));
            }
        }
        let mut groups: Vec<String> = Vec::new();
        for c in &t.channels {
            for g in &c.ch.groups {
                if !groups.iter().any(|x| x.eq_ignore_ascii_case(g)) {
                    groups.push(g.clone());
                }
            }
        }
        filters.extend(
            groups
                .into_iter()
                .take(12)
                .map(|g| (Filter::Group(g.clone()), g)),
        );
        if t.channels.is_empty() {
            filters.clear();
        }
        t.filters = filters;
        t.filter = current
            .and_then(|f| t.filters.iter().position(|x| x.0 == f))
            .unwrap_or(0);
        t.refilter(now);
        if let Some(c) = focused {
            t.focus_channel(&c, now);
        }
    }

    /// Before each sync: the tab comes on screen (providers whose channels
    /// are old publish again), what is kept changed, the preview follows
    /// focus once it rests.
    pub(super) fn live_tab_follow(&mut self) {
        // No channels (none yet, or the last provider gone): no Live tab,
        // Home's instead.
        if self.nav.tab == Tab::Live && !self.live_has_channels() {
            self.nav.tab = Tab::Home;
            if self.nav.home_zone != HomeZone::Top {
                self.nav.home_zone = HomeZone::Apps;
                self.nav.home_app = 0;
            }
        }
        let shown = self.live_tab_shown();
        if shown && !self.live.tab.shown {
            self.live.tab.shown = true;
            let now = time::now();
            let t = &mut self.live.tab;
            t.zone = Zone::Chips;
            t.window = guide::floor_slot(now);
            t.focus = Focus::At(now);
            self.live_tab_reload();
            log::info!("live: the Live tab shows {} channels", self.live.tab.channels.len());
            self.refresh_live();
        } else if !shown {
            self.live.tab.shown = false;
        }
        if shown && self.live.tab.revision != self.live.revision {
            self.live_tab_reload();
        }
        let want = self.live.tab.preview_wanted();
        if want == self.live.tab.preview_sent {
            self.live.tab.preview_at = None;
        } else if self.live.tab.preview_at.is_none() {
            self.live.tab.preview_at = Some(Instant::now() + PREVIEW_AFTER);
        }
    }

    /// The preview's deadline, or the next minute while the tab shows
    /// (what is on moves).
    pub(super) fn live_tab_next_tick(&self) -> Option<Instant> {
        self.live.tab.preview_at
    }

    /// Focus rested: the preview plays the channel focused. The minute
    /// changed: what is on moves. Whether the screen changed.
    pub(super) fn live_tab_tick(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if self.live.tab.preview_at.is_some_and(|t| now >= t) {
            self.live.tab.preview_at = None;
            let want = self.live.tab.preview_wanted();
            if want != self.live.tab.preview_sent {
                self.live.tab.preview_sent = want.clone();
                self.preview_request(0, want, PREVIEW);
                changed = true;
            }
        }
        if self.live.tab.shown && time::now() / 60 != self.live.tab.minute {
            let t = time::now();
            let tab = &mut self.live.tab;
            if tab.zone != Zone::Guide && tab.window < guide::floor_slot(t) {
                tab.window = guide::floor_slot(t);
            }
            tab.clamp(t);
            changed = true;
        }
        changed
    }

    /// An action in the tab's content. Up from the filters, or Back from
    /// them, goes to the tabs.
    pub(super) fn live_tab_action(&mut self, action: Action) {
        let now = time::now();
        let store = &self.live.store;
        let t = &mut self.live.tab;
        match (t.zone, action) {
            (Zone::Chips, Action::Back | Action::Up) => self.nav.focus_tabs(),
            (_, Action::Back) => t.zone = Zone::Chips,
            (Zone::Chips, Action::Left | Action::Right) => {
                let d = if action == Action::Left { -1 } else { 1 };
                if let Some(i) = matte_app::step(t.filter, t.filters.len(), d) {
                    t.set_filter(i, now);
                }
            }
            (Zone::Chips, Action::Down) if !t.on_now.is_empty() => t.zone = Zone::OnNow,
            (Zone::Chips, Action::Down) if !t.list.is_empty() => t.zone = Zone::Guide,
            (Zone::Chips, Action::Ok) if t.channels.is_empty() => {
                if t.providers.iter().any(|(id, _)| id == IPTV) {
                    self.launch(IPTV, Intent::Launch);
                }
            }
            (Zone::OnNow, Action::Left | Action::Right) => {
                let d = if action == Action::Left { -1 } else { 1 };
                if let Some(i) = matte_app::step(t.card, t.on_now.len(), d) {
                    t.card = i;
                }
            }
            (Zone::OnNow, Action::Up) => t.zone = Zone::Chips,
            (Zone::OnNow, Action::Down) if !t.list.is_empty() => {
                t.zone = Zone::Guide;
                t.focus = Focus::At(now);
                t.window = guide::floor_slot(now);
            }
            (Zone::OnNow, Action::Ok) => {
                if let Some(c) = t.focused_channel().map(|c| c.r.clone()) {
                    let zap = t.zap();
                    self.watch(0, c, zap);
                }
            }
            (Zone::Guide, Action::Up | Action::Down) => {
                let d = if action == Action::Up { -1 } else { 1 };
                let blocks = t.row_blocks(store, t.row, now);
                match matte_app::step(t.row, t.list.len(), d) {
                    Some(i) => {
                        t.focus = guide::anchor(&blocks, t.focus, t.window, now);
                        t.row = i;
                    }
                    None if d < 0 => {
                        t.zone = if t.on_now.is_empty() {
                            Zone::Chips
                        } else {
                            Zone::OnNow
                        };
                    }
                    None => {}
                }
            }
            (Zone::Guide, Action::Left | Action::Right) => {
                let d = if action == Action::Left { -1 } else { 1 };
                let blocks = t.row_blocks(store, t.row, now);
                if let Some(f) = guide::step(&blocks, t.focus, d, now) {
                    t.focus = f;
                    if let Focus::At(at) = f {
                        let b = blocks[guide::at(&blocks, at)];
                        t.window = guide::follow(t.window, b.start.max(now), now);
                    } else {
                        t.window = guide::floor_slot(now);
                    }
                }
            }
            (Zone::Guide, Action::Ok) => self.live_guide_ok(),
            (Zone::Guide, Action::ChannelUp | Action::ChannelDown) => {
                // A page of channels.
                let d = ROWS - 2;
                t.row = if action == Action::ChannelUp {
                    t.row.saturating_sub(d)
                } else {
                    (t.row + d).min(t.list.len().saturating_sub(1))
                };
            }
            _ => {}
        }
        self.live.tab.clamp(now);
    }

    /// OK in the guide: on a channel, it becomes a favourite or stops
    /// being one; on what is on now, it plays; later, it says when.
    fn live_guide_ok(&mut self) {
        let now = time::now();
        let t = &mut self.live.tab;
        let Some((r, name)) = t.focused_channel().map(|c| (c.r.clone(), c.ch.name.clone())) else {
            return;
        };
        match t.focus {
            Focus::Channel => {
                let on = !t.favourites.contains(&r);
                match self.live.store.set_favourite(&r, on) {
                    Ok(true) => self.live_changed(),
                    Ok(false) => {}
                    Err(e) => return self.save_failed(e),
                }
                if on {
                    self.flash(tr!("{} is a favourite", name), 0);
                } else {
                    self.flash(tr!("{} isn't a favourite any more", name), 1);
                }
            }
            Focus::At(at) => {
                let blocks = t.row_blocks(&self.live.store, t.row, now);
                let b = blocks[guide::at(&blocks, at)];
                if b.start <= now {
                    let zap = t.zap();
                    self.watch(0, r, zap);
                } else {
                    self.flash(
                        tr!("On at {} · {}", time::hm(b.start), time::day(b.start, now)),
                        1,
                    );
                }
            }
        }
    }

    /// Live TV the tab started stopped: the guide on the channel watched
    /// last.
    pub(super) fn live_tab_watched(&mut self, c: &ChannelRef) {
        self.live_tab_reload();
        let now = time::now();
        self.live.tab.focus_channel(c, now);
    }

    /// Open a `tv://channel/…` link: the Live tab, and the channel plays.
    pub(super) fn open_channel(&mut self, c: ChannelRef) {
        self.stop_all_apps();
        self.nav.go_home();
        self.nav.open_tab(Tab::Live);
        self.live_tab_follow();
        let t = &mut self.live.tab;
        t.set_filter(0, time::now());
        t.focus_channel(&c, time::now());
        let zap = t.zap();
        self.watch(0, c, zap);
    }
}
