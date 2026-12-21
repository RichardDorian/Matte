//! The state pushed into the window: the discs, the focused one's rows
//! and what it says of it.

use crate::{
    clock, duration, Content, Discs, Icons, NavEntry, RowAction, SettingRow, MIN_TITLE_MS,
};
use slint::ComponentHandle;
use matte_app::update_model;

impl Discs {
    /// The rows of the focused disc, and what each does.
    fn rows(&self) -> (Vec<SettingRow>, Vec<RowAction>) {
        let mut rows = Vec::new();
        let mut actions = Vec::new();
        let Some(entry) = self.entry() else {
            return (rows, actions);
        };
        let Some(ui) = self.ui.upgrade() else {
            return (rows, actions);
        };
        let icons = ui.global::<Icons>();
        let row = |label: String, value: String, icon: slint::SharedString| SettingRow {
            label: label.into(),
            value: value.into(),
            icon,
            kind: 3,
            ..Default::default()
        };
        if let Content::Video(disc) = &entry.content {
            if !disc.encrypted {
                if let Some(main) = disc.main_title() {
                    let at = self.resume_at(&entry.resume_key(disc.kind, main));
                    if at > 0 {
                        rows.push(row(
                            tr!("Resume"),
                            tr!("from {}", clock(at)),
                            icons.get_play(),
                        ));
                        actions.push(RowAction::Resume);
                        rows.push(row(
                            tr!("Play from the beginning"),
                            duration(main.duration_ms),
                            icons.get_restart(),
                        ));
                    } else {
                        rows.push(row(
                            tr!("Play"),
                            duration(main.duration_ms),
                            icons.get_play(),
                        ));
                    }
                    actions.push(RowAction::PlayMain);
                }
                let mut header = tr!("OTHER TITLES");
                for (i, t) in disc.titles.iter().enumerate() {
                    if Some(i) == disc.main || t.duration_ms < MIN_TITLE_MS {
                        continue;
                    }
                    let mut r = row(
                        tr!("Title {}", i + 1),
                        duration(t.duration_ms),
                        icons.get_film(),
                    );
                    r.header = header.as_str().into();
                    header = String::new();
                    rows.push(r);
                    actions.push(RowAction::Play(i));
                }
            }
        }
        if let Content::Music(cd) = &entry.content {
            let play = row(
                tr!("Play"),
                duration(cd.toc.duration_ms()),
                icons.get_play(),
            );
            rows.push(play);
            actions.push(RowAction::Track(0));
            for (i, t) in cd.toc.tracks.iter().enumerate() {
                let mut r = row(
                    format!("{}. {}", t.number, cd.tags(t).title),
                    clock(t.duration_ms()),
                    icons.get_music(),
                );
                if i == 0 {
                    r.header = tr!("TRACKS").into();
                }
                rows.push(r);
                actions.push(RowAction::Track(i));
            }
        }
        if entry.volume.optical {
            rows.push(row(tr!("Eject"), String::new(), icons.get_eject()));
            actions.push(RowAction::Eject);
        }
        (rows, actions)
    }

    /// Keep focus valid after the lists change.
    pub(super) fn clamp(&mut self) {
        self.disc = self.disc.min(self.entries.len().saturating_sub(1));
        let (_, actions) = self.rows();
        self.row = self.row.min(actions.len().saturating_sub(1));
        if self.in_list && actions.is_empty() {
            self.in_list = false;
        }
    }

    /// Push the state to the window.
    pub(super) fn sync(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let icons = ui.global::<Icons>();
        let discs: Vec<NavEntry> = self
            .entries
            .iter()
            .map(|e| NavEntry {
                label: e.name().into(),
                icon: if e.volume.optical {
                    icons.get_disc()
                } else {
                    icons.get_drive()
                },
            })
            .collect();
        update_model(&self.m_discs, discs);
        let (rows, actions) = self.rows();
        self.actions = actions;
        self.row = self.row.min(self.actions.len().saturating_sub(1));
        if self.actions.is_empty() {
            self.in_list = false;
        }
        update_model(&self.m_rows, rows);
        ui.set_disc(self.disc as i32);
        ui.set_in_list(self.in_list);
        ui.set_row_index(self.row as i32);

        let (heading, info, empty) = match self.entry() {
            None if !self.volumes_known && !matte_app::headless() => {
                (String::new(), String::new(), String::new())
            }
            None => (
                tr!("No disc"),
                String::new(),
                tr!("Insert a CD, a DVD or a Blu-ray, or plug in a copy."),
            ),
            Some(e) => {
                let info = match &e.content {
                    Content::Reading => tr!("Reading the disc…"),
                    Content::NotVideo => tr!("No film on this disc: its files are in Files."),
                    Content::Music(cd) => {
                        let mut parts: Vec<String> = cd.artist().map(String::from).into_iter().collect();
                        if let Some(y) = cd.found.as_ref().and_then(|f| f.date.get(..4)) {
                            parts.push(y.into());
                        }
                        parts.push(match cd.toc.tracks.len() {
                            1 => "1 track".into(),
                            n => trn!("{n} track" | "{n} tracks" % n),
                        });
                        if cd.asking {
                            parts.push(tr!("Looking it up online…"));
                        } else if !cd.named() && !matte_lookup::info_allowed() {
                            parts.push(tr!("Names can be looked up online: Settings › Sound"));
                        }
                        parts.join("  ·  ")
                    }
                    Content::Failed(why) => {
                        matte_settings::failure(tr!("This disc can't be read"), why) + "."
                    }
                    Content::Video(d) if d.encrypted => tr!("{} · Copy-protected: Matte can't play protected discs yet.", d.kind.name()),
                    Content::Video(d) => match d.main_title() {
                        Some(m) => {
                            let mut parts =
                                vec![d.kind.name().to_string(), duration(m.duration_ms)];
                            let langs: Vec<String> = m
                                .streams
                                .iter()
                                .filter(|s| s.audio)
                                .filter_map(|s| s.language.as_deref())
                                .map(|l| matte_media::lang::name(l).unwrap_or_else(|| l.to_string()))
                                .fold(Vec::new(), |mut v, l| {
                                    if !v.contains(&l) {
                                        v.push(l);
                                    }
                                    v
                                });
                            if !langs.is_empty() {
                                parts.push(langs.join(", "));
                            }
                            if m.chapters_ms.len() > 1 {
                                parts.push(trn!("{n} chapter" | "{n} chapters" % m.chapters_ms.len()));
                            }
                            parts.join("  ·  ")
                        }
                        None => tr!("{} · No titles to play", d.kind.name()),
                    },
                };
                (e.name(), info, String::new())
            }
        };
        ui.set_heading(heading.into());
        ui.set_info(info.into());
        ui.set_reading(
            self.entry()
                .is_some_and(|e| matches!(e.content, Content::Reading)),
        );
        ui.set_empty_text(empty.into());
    }
}
