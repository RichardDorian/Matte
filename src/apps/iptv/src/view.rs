//! The state pushed into the window: the playlists, the focused one's
//! rows and what it says of it.

use crate::{sources, Icons, Iptv, IptvWindow, NavEntry, RowAction, SettingRow};
use slint::ComponentHandle;
use matte_app::update_model;
use matte_live::time;

impl Iptv {
    /// The rows of what is focused on the left, and what each does.
    fn rows(&self, ui: &IptvWindow) -> (Vec<SettingRow>, Vec<RowAction>) {
        let icons = ui.global::<Icons>();
        let mut rows = Vec::new();
        let mut actions = Vec::new();
        let row = |label: String, value: String, icon, kind| SettingRow {
            label: label.into(),
            value: value.into(),
            icon,
            kind,
            ..Default::default()
        };
        let now = time::now();
        match self.sources.get(self.sel) {
            Some(s) => {
                let mut status = row(String::new(), String::new(), icons.get_tv(), 4);
                if s.updated_at == 0 {
                    status.busy = self.refreshing;
                    status.label = if self.refreshing {
                        tr!("Getting its channels…")
                    } else {
                        tr!("Not read yet")
                    }
                    .into();
                } else {
                    status.label = match s.channels {
                        1 => "1 channel".to_string(),
                        n => trn!("{n} channel" | "{n} channels" % n),
                    }
                    .into();
                    let mut parts = vec![tr!("Updated {} {}", time::day(s.updated_at, now).to_lowercase(), time::hm(s.updated_at))];
                    if s.channels > 0 {
                        parts.push(tr!("{} with a guide", s.with_guide));
                    }
                    if s.skipped > 0 {
                        parts.push(tr!("{} that can't play here", s.skipped));
                    }
                    status.value = parts.join(" · ").into();
                    status.tone = 1;
                }
                if let Some(e) = s.error.as_ref().or(s.guide_error.as_ref()) {
                    status.value = e.as_str().into();
                    status.tone = 2;
                }
                // A card: not focusable.
                rows.push(status);
                actions.push(None);
                let mut update = row(tr!("Update now"), String::new(), icons.get_restart(), 3);
                if self.refreshing {
                    update.value = tr!("Updating…").into();
                    update.busy = true;
                }
                rows.push(update);
                actions.push(Some(RowAction::Update));
                let guide = match (&s.guide_url, &s.guide_file) {
                    (Some(u), _) => sources::name_of(u),
                    (None, Some(_)) => tr!("From the drive"),
                    (None, None) => tr!("The playlist's own"),
                };
                let mut g = row(tr!("Guide"), guide, icons.get_chapters(), 0);
                g.description = tr!("An XMLTV address: what is on each channel").into();
                rows.push(g);
                actions.push(Some(RowAction::Guide));
                rows.push(row(tr!("Name"), s.name.clone(), icons.get_info(), 0));
                actions.push(Some(RowAction::Rename));
                let mut r = row(
                    if self.confirm_remove {
                        tr!("Remove: OK again to remove it")
                    } else {
                        tr!("Remove")
                    },
                    String::new(),
                    icons.get_alert(),
                    3,
                );
                r.tone = 3;
                rows.push(r);
                actions.push(Some(RowAction::Remove));
            }
            None => {
                let mut a = row(
                    tr!("Playlist address"),
                    String::new(),
                    icons.get_link(),
                    3,
                );
                a.description = tr!("An M3U playlist from an IPTV service or a tuner").into();
                rows.push(a);
                actions.push(Some(RowAction::AddAddress));
                let mut header = tr!("ON A USB DRIVE");
                for (k, (path, label)) in self.found.iter().enumerate() {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let mut r = row(name, label.clone(), icons.get_file(), 3);
                    r.header = header.as_str().into();
                    header = String::new();
                    rows.push(r);
                    actions.push(Some(RowAction::AddFile(k)));
                }
            }
        }
        // Only rows that do something take focus: the status card is
        // before them.
        let skip = actions.iter().take_while(|a| a.is_none()).count();
        (rows, actions.into_iter().skip(skip).flatten().collect())
    }

    pub(super) fn sync(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let icons = ui.global::<Icons>();
        let mut nav: Vec<NavEntry> = self
            .sources
            .iter()
            .map(|s| NavEntry {
                label: s.name.as_str().into(),
                icon: if s.error.is_some() {
                    icons.get_alert()
                } else {
                    icons.get_tv()
                },
            })
            .collect();
        nav.push(NavEntry {
            label: tr!("Add a playlist").into(),
            icon: icons.get_plus(),
        });
        update_model(&self.m_nav, nav);
        self.sel = self.sel.min(self.sources.len());
        let (rows, actions) = self.rows(&ui);
        // The status card is above the focusable rows.
        let offset = rows.len() - actions.len();
        self.actions = actions;
        self.row = self.row.min(self.actions.len().saturating_sub(1));
        if self.actions.is_empty() {
            self.in_list = false;
        }
        update_model(&self.m_rows, rows);
        ui.set_entry(self.sel as i32);
        ui.set_in_list(self.in_list);
        ui.set_row_index((self.row + offset) as i32);
        let (heading, info) = match self.sources.get(self.sel) {
            Some(s) => (
                s.name.clone(),
                s.url
                    .clone()
                    .map(|u| sources::name_of(&u))
                    .map(|h| tr!("Playlist from {}", h))
                    .unwrap_or_else(|| tr!("Playlist copied from a USB drive")),
            ),
            None => (
                tr!("Add a playlist"),
                if self.found.is_empty() {
                    tr!("Type its address, or plug in a USB drive with an .m3u file.")
                } else {
                    tr!("Type its address, or pick a file on a USB drive.")
                },
            ),
        };
        ui.set_heading(heading.into());
        ui.set_info(info.into());
    }
}
