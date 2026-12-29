//! What apps ask the shell, and the system keyboard they open.

use super::*;

impl Shell {
    /// What an app asks.
    pub(in crate::app) fn app_request(&mut self, generation: u64, req: AppRequest) {
        let Some(r) = self.running(generation) else {
            return;
        };
        if r.stopping {
            return;
        }
        let id = r.id.clone();
        let top = self
            .apps
            .running
            .last()
            .is_some_and(|t| t.generation == generation);
        // A run without a screen (live TV) publishes and answers; it has
        // nothing to show, play or ask.
        let background = self
            .live
            .background
            .iter()
            .any(|r| r.generation == generation);
        if background
            && !matches!(
                req,
                AppRequest::Publish { .. }
                    | AppRequest::Unpublish { .. }
                    | AppRequest::PublishLineup { .. }
                    | AppRequest::PublishGuide { .. }
                    | AppRequest::ChannelResolved { .. }
                    | AppRequest::LineupRefreshed { .. }
            )
        {
            if !matches!(req, AppRequest::Hello { .. } | AppRequest::Frame { .. }) {
                log::info!("apps: {id} runs without a screen: {req:?} ignored");
            }
            return;
        }
        match req {
            AppRequest::Hello { .. } | AppRequest::Frame { .. } | AppRequest::GpuFrame { .. } => {}
            AppRequest::Close if top => self.close_top(),
            AppRequest::Close => log::info!("apps: {id} asked to close while not on top; ignored"),
            AppRequest::SendIntent { intent } => self.send_intent(intent),
            AppRequest::Play(p) if top => self.app_play(generation, p),
            AppRequest::Play(_) => {
                log::info!("apps: {id} asked to play while not on screen; ignored")
            }
            AppRequest::PlayMusic(m) if top => self.play_music(generation, m),
            AppRequest::PlayMusic(_) => {
                log::info!("apps: {id} asked for music while not on screen; ignored")
            }
            AppRequest::Publish { channel } => match self.apps.content.publish(&id, channel) {
                Ok(true) => self.content_changed(),
                Ok(false) => {}
                Err(e) => log::warn!("apps: {id}: channel refused: {e}"),
            },
            AppRequest::Unpublish { id: channel } => {
                match self.apps.content.unpublish(&id, &channel) {
                    Ok(true) => self.content_changed(),
                    Ok(false) => {}
                    Err(e) => log::warn!("apps: {id}: {e}"),
                }
            }
            AppRequest::Notify {
                text,
                tone,
                history,
            } => {
                let tone = match tone {
                    Tone::Success => 0,
                    Tone::Info => 1,
                    Tone::Warning => 2,
                };
                self.app_toast(&id, text, tone, history);
            }
            AppRequest::TextInput(t) if top => self.open_text_input(generation, t),
            AppRequest::TextInput(t) => {
                if let Some(r) = self.running(generation) {
                    r.send(&AppEvent::TextEntered {
                        id: t.id,
                        text: None,
                    });
                }
            }
            AppRequest::System(s) => self.system_request(generation, s),
            req @ (AppRequest::PublishLineup { .. } | AppRequest::PublishGuide { .. }) => {
                self.live_publish(&id, req)
            }
            req @ (AppRequest::ChannelResolved { .. } | AppRequest::LineupRefreshed { .. }) => {
                self.live_answer(&id, req)
            }
            AppRequest::Audio(a) => self.app_audio(generation, top, a),
            AppRequest::Stream(s) => self.app_stream(generation, top, s),
            AppRequest::Wakelock(w) => self.app_wakelock(generation, w),
        }
    }

    /// The system keyboard, for the app on top.
    fn open_text_input(&mut self, generation: u64, request: TextRequest) {
        self.keyboard = KeyboardView {
            app: Some(generation),
            text: request.initial.clone(),
            request,
            ..Default::default()
        };
        self.nav.open_keyboard();
    }

    /// The keyboard closed: the app gets the text, or nothing.
    pub(in crate::app) fn text_entered(&mut self, text: Option<String>) {
        let kb = std::mem::take(&mut self.keyboard);
        if let Some(r) = kb.app.and_then(|g| self.running(g)) {
            r.send(&AppEvent::TextEntered {
                id: kb.request.id,
                text,
            });
        }
    }
}
