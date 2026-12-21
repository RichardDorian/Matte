//! What channel providers publish, kept in the store, and the questions
//! put to them: their runs without a screen, their answers, the time they
//! have to give them, and refreshing what they published.

use super::*;

impl Shell {
    pub(in crate::app) fn live_init(&mut self) {
        self.live_forget_removed_providers();
    }

    /// Something kept changed: the Live tab and apps (system news) follow.
    pub(in crate::app) fn live_changed(&mut self) {
        self.live.revision += 1;
        self.system_news();
    }

    /// Many guides come one after the other: apps hear once they have
    /// (`system_news` compares at the next sync).
    fn live_changed_soon(&mut self) {
        self.live.revision += 1;
        self.system_news();
    }

    /// What providers no longer installed published goes.
    pub(in crate::app) fn live_forget_removed_providers(&mut self) {
        let mut changed = false;
        for p in self.live.store.providers() {
            let known = self
                .apps
                .registry
                .get(&p)
                .is_some_and(|a| a.manifest.live_tv());
            if !known {
                log::info!("live: {p} is no longer a channel provider: its channels go");
                match self.live.store.remove_provider(&p) {
                    Ok(c) => changed |= c,
                    Err(e) => log::warn!("live: {p}: {e}"),
                }
            }
        }
        if changed {
            self.live.revision += 1;
        }
    }

    /// The `LiveTv` news: the revision and who is publishing again.
    pub(in crate::app) fn live_news(&self) -> (u64, Vec<String>) {
        let mut refreshing: Vec<String> = self
            .live
            .calls
            .iter()
            .filter(|c| c.kind == CallKind::Refresh)
            .map(|c| c.provider.clone())
            .collect();
        refreshing.extend(self.live.refresh_queue.iter().cloned());
        (self.live.revision, refreshing)
    }

    pub(in crate::app) fn live_channels_of(&self, id: &str) -> usize {
        let mut cache = self.live.channel_counts.borrow_mut();
        if cache.0 != self.live.revision {
            *cache = (self.live.revision, HashMap::new());
        }
        *cache
            .1
            .entry(id.to_string())
            .or_insert_with(|| self.live.store.lineup(id).map_or(0, |l| l.channels.len()))
    }

    /// What a provider publishes.
    pub(in crate::app) fn live_publish(&mut self, id: &str, req: AppRequest) {
        if !self
            .apps
            .registry
            .get(id)
            .is_some_and(|a| a.manifest.live_tv())
        {
            log::warn!(
                "live: {id} published channels without `provides = [\"live-tv\"]` in its manifest: refused"
            );
            return;
        }
        let now = time::now();
        let r = match req {
            AppRequest::PublishLineup { channels } => {
                let n = channels.len();
                let r = self.live.store.publish_lineup(id, channels, now);
                if r.is_ok() {
                    log::info!("live: {id} published {n} channels");
                }
                r
            }
            AppRequest::PublishGuide {
                channel,
                programmes,
            } => self.live.store.publish_guide(id, &channel, programmes, now),
            _ => return,
        };
        match r {
            Ok(true) => self.live_changed_soon(),
            Ok(false) => {}
            Err(e) => log::warn!("live: {id}: refused: {e}"),
        }
    }

    // ------------------------------------------------ provider runs ----

    /// The run of app `id` that can be asked something: on screen or
    /// under it, else one without a screen.
    fn provider_run(&self, id: &str) -> Option<&Running> {
        self.apps
            .running
            .iter()
            .chain(self.live.background.iter())
            .find(|r| r.id == id && !r.stopping)
    }

    /// Ask provider `id` something (`event` gets the call's id); it is
    /// started without a screen if it doesn't run. False if it can't be.
    pub(super) fn call_provider(
        &mut self,
        id: &str,
        kind: CallKind,
        event: impl FnOnce(u32) -> AppEvent,
    ) -> bool {
        let Some(entry) = self
            .apps
            .registry
            .get(id)
            .filter(|a| a.manifest.live_tv())
            .cloned()
        else {
            log::warn!("live: {id} isn't a channel provider");
            return false;
        };
        if self.provider_run(id).is_none() {
            let start = self.app_start(id);
            match Running::spawn(&entry, start, crate::service_sink()) {
                Ok(r) => {
                    log::info!("live: {id} started without a screen");
                    self.live.background.push(r);
                }
                Err(e) => {
                    log::error!("live: can't start {id}: {e}");
                    return false;
                }
            }
        }
        self.live.next_call = self.live.next_call.wrapping_add(1).max(1);
        let call = self.live.next_call;
        if let Some(r) = self.provider_run(id) {
            r.send(&event(call));
        }
        let timeout = match kind {
            CallKind::Resolve { .. } => RESOLVE_TIMEOUT,
            CallKind::Refresh => REFRESH_TIMEOUT,
        };
        self.live.calls.push(Call {
            id: call,
            provider: id.into(),
            kind,
            deadline: Instant::now() + timeout,
        });
        true
    }

    /// A run without a screen that has nothing left to answer stops.
    fn stop_idle_background(&mut self) {
        let calls = &self.live.calls;
        let timeout = self.apps.stop_timeout;
        for r in self.live.background.iter_mut() {
            if !r.stopping && !calls.iter().any(|c| c.provider == r.id) {
                log::info!("live: {} answered: stopped", r.id);
                r.stop(timeout);
            }
        }
    }

    /// A provider answered.
    pub(in crate::app) fn live_answer(&mut self, provider: &str, req: AppRequest) {
        let id = match &req {
            AppRequest::ChannelResolved { id, .. } | AppRequest::LineupRefreshed { id, .. } => *id,
            _ => return,
        };
        let Some(k) = self
            .live
            .calls
            .iter()
            .position(|c| c.id == id && c.provider == provider)
        else {
            log::info!("live: {provider} answered {id}, which nobody waits for");
            return;
        };
        let call = self.live.calls.remove(k);
        match (call.kind, req) {
            (
                CallKind::Resolve { tune, preview },
                AppRequest::ChannelResolved { stream, error, .. },
            ) => {
                let r = stream.ok_or_else(|| {
                    error.unwrap_or_else(|| tr!("The channel's app gave no stream"))
                });
                if preview {
                    self.preview_resolved(tune, r);
                } else {
                    self.resolved(tune, r);
                }
            }
            (CallKind::Refresh, AppRequest::LineupRefreshed { error, .. }) => {
                if let Some(e) = error {
                    log::warn!("live: {provider} couldn't publish again: {e}");
                }
                self.next_refresh();
            }
            (kind, _) => {
                log::warn!("live: {provider} answered {id} ({kind:?}) with another kind")
            }
        }
        self.stop_idle_background();
        self.system_news();
    }

    /// Calls not answered in time, the programme on that changed, the Live
    /// tab's preview and minute. Whether the screen changed.
    pub(in crate::app) fn live_tick(&mut self, now: Instant) -> bool {
        let (late, keep): (Vec<Call>, Vec<Call>) = std::mem::take(&mut self.live.calls)
            .into_iter()
            .partition(|c| now >= c.deadline);
        self.live.calls = keep;
        for c in &late {
            log::warn!("live: {} didn't answer {:?} in time", c.provider, c.kind);
            match c.kind {
                CallKind::Resolve {
                    tune,
                    preview: true,
                } => self.preview_resolved(tune, Err(tr!("The channel's app didn't answer"))),
                CallKind::Resolve { tune, .. } => {
                    self.resolved(tune, Err(tr!("The channel's app didn't answer")))
                }
                CallKind::Refresh => self.next_refresh(),
            }
        }
        if !late.is_empty() {
            self.stop_idle_background();
            self.system_news();
        }
        let programme = self.live_programmes();
        let tab = self.live_tab_tick(now);
        !late.is_empty() || programme || tab
    }

    /// When `live_tick` has something to do next: a call's deadline, the
    /// programme on ending.
    pub(in crate::app) fn live_next_tick(&self) -> Option<Instant> {
        let calls = self.live.calls.iter().map(|c| c.deadline).min();
        let t = time::now();
        let ends = self.live.session.as_ref().and_then(|s| {
            let at = match (&s.on, &s.next) {
                (Some(p), _) => p.end,
                (None, Some(p)) => p.start,
                _ => return None,
            };
            Some(Instant::now() + Duration::from_secs((at - t).max(1) as u64))
        });
        [calls, ends, self.live_tab_next_tick()]
            .into_iter()
            .flatten()
            .min()
    }

    /// Run `generation` ended: if it was one of ours, its calls fail.
    /// Whether it was.
    pub(in crate::app) fn background_exited(&mut self, generation: u64, ok: bool, how: &str) -> bool {
        let Some(k) = self
            .live
            .background
            .iter()
            .position(|r| r.generation == generation)
        else {
            return false;
        };
        let r = self.live.background.remove(k);
        if !ok {
            log::warn!("live: {} stopped unexpectedly ({how})", r.id);
        }
        // Another run of it may still answer.
        if self.provider_run(&r.id).is_none() {
            let (gone, keep): (Vec<Call>, Vec<Call>) = std::mem::take(&mut self.live.calls)
                .into_iter()
                .partition(|c| c.provider == r.id);
            self.live.calls = keep;
            for c in gone {
                match c.kind {
                    CallKind::Resolve {
                        tune,
                        preview: true,
                    } => self.preview_resolved(tune, Err(tr!("The channel's app stopped"))),
                    CallKind::Resolve { tune, .. } => {
                        self.resolved(tune, Err(tr!("The channel's app stopped")))
                    }
                    CallKind::Refresh => self.next_refresh(),
                }
            }
        }
        self.system_news();
        true
    }

    /// A run without a screen of app `id`, now wanted on screen: it is
    /// the one shown (it has started already).
    pub(in crate::app) fn take_background(&mut self, id: &str) -> Option<Running> {
        let k = self
            .live
            .background
            .iter()
            .position(|r| r.id == id && !r.stopping)?;
        Some(self.live.background.remove(k))
    }

    /// `SystemRequest::RefreshLive`: providers whose lineup is old (or
    /// that never published) publish again, one at a time.
    pub(in crate::app) fn refresh_live(&mut self) {
        let now = time::now();
        let stale: Vec<String> = self
            .apps
            .registry
            .apps
            .iter()
            .filter(|a| a.manifest.live_tv())
            .map(|a| a.manifest.id.clone())
            .filter(|id| self.live.store.stale(id, now))
            .filter(|id| {
                !self.live.refresh_queue.contains(id)
                    && !self
                        .live
                        .calls
                        .iter()
                        .any(|c| c.provider == *id && c.kind == CallKind::Refresh)
            })
            .collect();
        if stale.is_empty() {
            return;
        }
        log::info!("live: publishing again: {}", stale.join(", "));
        let idle = !self.live.calls.iter().any(|c| c.kind == CallKind::Refresh);
        self.live.refresh_queue.extend(stale);
        if idle {
            self.next_refresh();
        }
        self.system_news();
    }

    fn next_refresh(&mut self) {
        while let Some(id) = self.live.refresh_queue.pop_front() {
            if self.call_provider(&id, CallKind::Refresh, |id| AppEvent::RefreshLineup { id }) {
                return;
            }
        }
        // All done: what they published shows.
        self.live_changed();
    }

    // ---------------------------------------------------- watching ----

    /// Ask provider `id` where `channel` plays, for preview `tune`.
    pub(in crate::app) fn ask_provider_for_preview(
        &mut self,
        id: &str,
        tune: u64,
        channel: String,
    ) -> bool {
        self.call_provider(
            id,
            CallKind::Resolve {
                tune,
                preview: true,
            },
            |id| AppEvent::ResolveChannel { id, channel },
        )
    }
}
