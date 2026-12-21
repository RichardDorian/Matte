//! What the viewer does: the remote's keys, the rows' actions and the
//! keyboard's text.

use crate::{Ask, Iptv, RowAction};
use matte_app::{Action, Event, TextLayout, TextRequest, Tone};
use matte_live::time;

impl Iptv {
    pub(super) fn event(&mut self, e: Event) {
        match e {
            Event::Open(_) => {
                // Old: fetched again (the shell asks too, when Live TV opens).
                let now = time::now();
                if self
                    .sources
                    .iter()
                    .any(|s| now - s.updated_at >= matte_live::STALE_SECS)
                {
                    self.refresh();
                }
            }
            Event::RefreshLineup { id } => {
                self.waiting.push(id);
                self.refresh();
            }
            // Every channel of a playlist has its stream: nothing to ask.
            Event::ResolveChannel { id, .. } => self
                .app
                .channel_resolved(id, Err(tr!("This channel's address is in its playlist"))),
            Event::Action { action, .. } => self.action(action),
            Event::TextEntered { id, text } => self.text_entered(id, text),
            Event::Preferences(p) => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_reduce_motion(p.reduce_motion);
                }
            }
            Event::Visible(_)
            | Event::PlaybackProgress(_)
            | Event::PlaybackEnded(_)
            | Event::System(_)
            | Event::Audio(_)
            | Event::Music(_)
            | Event::Stop => {}
        }
    }

    fn ask(&mut self, what: Ask) {
        let request = match what {
            Ask::Address => TextRequest {
                title: tr!("Playlist address"),
                subtitle: "An M3U playlist of channels: http://… or https://…".into(),
                done_label: tr!("Add"),
                layout: TextLayout::Address,
                ..Default::default()
            },
            Ask::Guide(i) => TextRequest {
                title: tr!("Guide address"),
                subtitle: tr!("An XMLTV file: what is on each channel. Empty: the playlist's own."),
                initial: self.sources[i].guide_url.clone().unwrap_or_default(),
                done_label: tr!("Save"),
                empty_hint: tr!("Empty: the playlist's own guide"),
                layout: TextLayout::Address,
                ..Default::default()
            },
            Ask::Rename(i) => TextRequest {
                title: tr!("Name"),
                initial: self.sources[i].name.clone(),
                min_len: 1,
                max_len: 60,
                done_label: tr!("Save"),
                ..Default::default()
            },
        };
        let id = self.app.text_input(request);
        self.asking = Some((id, what));
    }

    fn text_entered(&mut self, id: u32, text: Option<String>) {
        let Some((_, what)) = self.asking.filter(|(a, _)| *a == id) else {
            return;
        };
        self.asking = None;
        let Some(text) = text else { return };
        match what {
            Ask::Address => self.add_address(text),
            Ask::Guide(i) if i < self.sources.len() => {
                let t = text.trim();
                if !t.is_empty() && !(t.starts_with("http://") || t.starts_with("https://")) {
                    self.app.flash(
                        "A guide's address starts with http:// or https://",
                        Tone::Warning,
                    );
                    return;
                }
                self.sources[i].guide_url = (!t.is_empty()).then(|| t.to_string());
                self.save();
                self.refresh();
            }
            Ask::Rename(i) if i < self.sources.len() => {
                self.sources[i].name = text.trim().to_string();
                self.save();
            }
            _ => {}
        }
    }

    fn action(&mut self, action: Action) {
        let entries = self.sources.len() + 1;
        if !self.in_list {
            match action {
                Action::Up | Action::Down => {
                    let d = if action == Action::Up { -1 } else { 1 };
                    if let Some(i) = matte_app::step(self.sel, entries, d) {
                        self.sel = i;
                        self.row = 0;
                        self.confirm_remove = false;
                    }
                }
                Action::Right | Action::Ok if !self.actions.is_empty() => self.in_list = true,
                Action::Back => self.app.close(),
                _ => {}
            }
            return;
        }
        match action {
            Action::Up | Action::Down => {
                let d = if action == Action::Up { -1 } else { 1 };
                if let Some(i) = matte_app::step(self.row, self.actions.len(), d) {
                    self.row = i;
                    self.confirm_remove = false;
                }
            }
            Action::Ok => {
                if let Some(a) = self.actions.get(self.row).cloned() {
                    self.run(a);
                }
            }
            Action::Left | Action::Back => {
                self.in_list = false;
                self.confirm_remove = false;
            }
            _ => {}
        }
    }

    fn run(&mut self, a: RowAction) {
        let i = self.sel;
        match a {
            RowAction::Update => {
                self.refresh();
                self.app.flash(tr!("Updating the channels"), Tone::Info);
            }
            RowAction::Guide => self.ask(Ask::Guide(i)),
            RowAction::Rename => self.ask(Ask::Rename(i)),
            RowAction::Remove if self.confirm_remove => {
                self.confirm_remove = false;
                self.remove(i);
            }
            RowAction::Remove => self.confirm_remove = true,
            RowAction::AddAddress => self.ask(Ask::Address),
            RowAction::AddFile(k) => self.add_file(k),
        }
    }
}
