//! The remote's keys and what they play: a disc's titles, a CD's
//! tracks, from where the viewer stopped.

use crate::volumes::eject;
use crate::{Content, Discs, Entry, RowAction, RESUME_MARGIN_MS};
use matte_app::{Action, Chapter, Event, Intent, MusicRequest, PlayRequest, Tone};
use matte_disc::{Disc, Location, Title};

impl Discs {
    pub(super) fn event(&mut self, e: Event) {
        match e {
            Event::Open(Intent::Uri { uri }) => {
                self.wanted = matte_app::uri::disc_path(&uri);
                self.show_wanted();
            }
            Event::Action { action, .. } => {
                self.wanted = None;
                self.action(action)
            }
            Event::Preferences(p) => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_reduce_motion(p.reduce_motion);
                }
            }
            Event::PlaybackEnded(r) => {
                let Some((uri, key)) = self.playing.take().filter(|(u, _)| *u == r.url) else {
                    return;
                };
                let store = self.app.local_storage();
                let near_end =
                    r.duration_ms > 0 && r.position_ms + RESUME_MARGIN_MS >= r.duration_ms;
                let saved = if r.finished || near_end || r.position_ms < RESUME_MARGIN_MS {
                    store.remove(&key).map(|_| ())
                } else {
                    store.set(&key, r.position_ms.to_string())
                };
                if let Err(e) = saved {
                    log::warn!("{uri}: position not kept: {e}");
                }
                // A failure was already shown by the system player.
            }
            Event::Open(Intent::Launch)
            | Event::Visible(_)
            | Event::PlaybackProgress(_)
            | Event::TextEntered { .. }
            | Event::System(_)
            | Event::Audio(_)
            | Event::Music(_)
            | Event::Stop
            | Event::ResolveChannel { .. }
            | Event::RefreshLineup { .. } => {}
        }
    }

    fn action(&mut self, action: Action) {
        if !self.in_list {
            match action {
                Action::Up | Action::Down => {
                    let d = if action == Action::Up { -1 } else { 1 };
                    if let Some(i) = matte_app::step(self.disc, self.entries.len(), d) {
                        self.disc = i;
                        self.row = 0;
                    }
                }
                Action::Right | Action::Ok if !self.actions.is_empty() => self.in_list = true,
                Action::Back => self.app.close(),
                _ => {}
            }
        } else {
            match action {
                Action::Up | Action::Down => {
                    let d = if action == Action::Up { -1 } else { 1 };
                    if let Some(i) = matte_app::step(self.row, self.actions.len(), d) {
                        self.row = i;
                    }
                }
                Action::Ok => {
                    if let Some(&a) = self.actions.get(self.row) {
                        self.run(a);
                    }
                }
                Action::Left | Action::Back => self.in_list = false,
                _ => {}
            }
        }
    }

    pub(super) fn entry(&self) -> Option<&Entry> {
        self.entries.get(self.disc)
    }

    fn run(&mut self, a: RowAction) {
        let Some(entry) = self.entry().cloned() else {
            return;
        };
        match a {
            RowAction::Eject => eject(entry.volume.id.clone()),
            RowAction::Track(start) => {
                if let Content::Music(cd) = &entry.content {
                    self.app.play_music(MusicRequest {
                        items: cd.items(&entry.root),
                        start,
                        start_ms: 0,
                    });
                }
            }
            RowAction::Resume | RowAction::PlayMain | RowAction::Play(_) => {
                let Content::Video(disc) = &entry.content else {
                    return;
                };
                let index = match a {
                    RowAction::Play(i) => Some(i),
                    _ => disc.main,
                };
                let Some(title) = index.and_then(|i| disc.titles.get(i)) else {
                    return;
                };
                self.play(&entry, disc, title, a == RowAction::Resume);
            }
        }
    }

    fn play(&mut self, entry: &Entry, disc: &Disc, title: &Title, resume: bool) {
        if disc.encrypted {
            self.app.flash(
                tr!("This disc is copy-protected: Matte can't play it"),
                Tone::Warning,
            );
            return;
        }
        let uri = Location {
            kind: disc.kind,
            root: entry.root.clone(),
            title: title.id,
        }
        .uri();
        let key = entry.resume_key(disc.kind, title);
        let start_ms = if resume { self.resume_at(&key) } else { 0 };
        let main = disc.main_title().map(|m| m.id) == Some(title.id);
        let subtitle = if main {
            disc.kind.name().to_string()
        } else {
            let n = disc
                .titles
                .iter()
                .position(|t| t.id == title.id)
                .unwrap_or(0)
                + 1;
            tr!("{} · Title {}", disc.kind.name(), n)
        };
        // One chapter is no chapters: the player then shows none.
        let chapters = if title.chapters_ms.len() > 1 {
            title
                .chapters_ms
                .iter()
                .map(|&start_ms| Chapter {
                    title: String::new(),
                    start_ms,
                })
                .collect()
        } else {
            Vec::new()
        };
        self.playing = Some((uri.clone(), key));
        self.app.play(PlayRequest {
            url: uri,
            title: entry.name(),
            subtitle,
            start_ms,
            chapters,
            ..Default::default()
        });
    }

    pub(super) fn resume_at(&self, key: &str) -> u64 {
        self.app
            .local_storage()
            .get_string(key)
            .ok()
            .flatten()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0)
    }
}
