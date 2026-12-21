//! The playlists: kept, fetched and published, added from an address or
//! a USB drive, and removed.

use crate::{later, sources, Iptv, KEY};
use crate::sources::Source;
use std::path::PathBuf;
use std::time::Duration;
use matte_app::Tone;
use matte_ipc::{Connection, DevEvent, DevRequest, Volume, VolumeState};
use matte_live::time;

/// devd's drives, as they come and go.
pub(super) fn follow_devd() {
    std::thread::Builder::new()
        .name("devd".into())
        .spawn(|| loop {
            if let Ok(mut c) = Connection::connect_wait("devd", None) {
                if c.send(&DevRequest::Subscribe).is_ok() {
                    while let Ok(Some(ev)) = c.recv::<DevEvent>() {
                        if let DevEvent::Volumes { volumes } = ev {
                            later(move |s| s.volumes_changed(volumes));
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        })
        .expect("spawn");
}

impl Iptv {
    pub(super) fn save(&self) {
        if let Err(e) = self.app.local_storage().set_json(KEY, &self.sources) {
            log::error!("playlists: {e}");
            self.app
                .notify(tr!("The playlists couldn't be saved"), Tone::Warning);
        }
    }

    /// Fetch every playlist and guide, then publish them all (a refresh
    /// asked for while one runs follows it).
    pub(super) fn refresh(&mut self) {
        if self.refreshing {
            self.again = true;
            return;
        }
        self.refreshing = true;
        let sources = self.sources.clone();
        let dir = self.app.data_dir().to_path_buf();
        let work = move || sources::refresh(&sources, &dir, time::now());
        if matte_app::headless() {
            let r = work();
            self.refreshed(r);
            return;
        }
        std::thread::Builder::new()
            .name("refresh".into())
            .spawn(move || {
                let r = work();
                later(move |s| s.refreshed(r));
            })
            .expect("spawn");
    }

    fn refreshed(&mut self, r: sources::Refreshed) {
        self.refreshing = false;
        // How each went, for the playlists still there (one may have been
        // removed, or renamed, meanwhile).
        for done in r.sources {
            if let Some(s) = self.sources.iter_mut().find(|s| s.id == done.id) {
                s.updated_at = done.updated_at;
                s.channels = done.channels;
                s.with_guide = done.with_guide;
                s.skipped = done.skipped;
                s.error = done.error;
                s.guide_error = done.guide_error;
            }
        }
        self.save();
        let ids: Vec<String> = self.sources.iter().map(|s| s.id.clone()).collect();
        let mine = |id: &str| ids.iter().any(|s| id.split('/').next() == Some(s));
        let channels: Vec<_> = r.channels.into_iter().filter(|c| mine(&c.id)).collect();
        self.app.publish_lineup(channels);
        for (id, programmes) in r.guides.into_iter().filter(|(id, _)| mine(id)) {
            self.app.publish_guide(id, programmes);
        }
        for id in std::mem::take(&mut self.waiting) {
            self.app.lineup_refreshed(id, Ok(()));
        }
        if std::mem::take(&mut self.again) {
            self.refresh();
        }
    }

    pub(super) fn volumes_changed(&mut self, volumes: Vec<Volume>) {
        let roots: Vec<(PathBuf, String)> = volumes
            .into_iter()
            .filter_map(|v| match v.state {
                VolumeState::Mounted { path, .. } => Some((
                    PathBuf::from(path),
                    v.label.unwrap_or_else(|| tr!("USB drive")),
                )),
                _ => None,
            })
            .collect();
        let scan = move || {
            roots
                .iter()
                .flat_map(|(root, label)| {
                    sources::find_playlists(root)
                        .into_iter()
                        .map(move |p| (p, label.clone()))
                })
                .collect::<Vec<_>>()
        };
        if matte_app::headless() {
            self.found = scan();
            return;
        }
        std::thread::Builder::new()
            .name("drives".into())
            .spawn(move || {
                let found = scan();
                later(move |s| s.found = found);
            })
            .expect("spawn");
    }

    fn next_id(&self) -> String {
        let n = self
            .sources
            .iter()
            .filter_map(|s| s.id.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        (n + 1).to_string()
    }

    pub(super) fn add_address(&mut self, url: String) {
        let url = url.trim().to_string();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            self.app.flash(
                "A playlist's address starts with http:// or https://",
                Tone::Warning,
            );
            return;
        }
        let s = Source {
            id: self.next_id(),
            name: sources::name_of(&url),
            url: Some(url),
            ..Default::default()
        };
        self.added(s);
    }

    pub(super) fn add_file(&mut self, i: usize) {
        let Some((path, _)) = self.found.get(i).cloned() else {
            return;
        };
        let id = self.next_id();
        let dir = self.app.data_dir().to_path_buf();
        let file = match sources::keep_copy(&path, &dir, &format!("{id}.m3u")) {
            Ok(f) => f,
            Err(e) => {
                log::warn!("{}: {e}", path.display());
                self.app.flash(
                    matte_settings::failure(tr!("Couldn't copy the playlist"), e),
                    Tone::Warning,
                );
                return;
            }
        };
        let guide_file = sources::guide_beside(&path).and_then(|g| {
            let x = if g.to_string_lossy().ends_with(".gz") {
                "xml.gz"
            } else {
                "xml"
            };
            sources::keep_copy(&g, &dir, &format!("{id}.{x}")).ok()
        });
        let s = Source {
            id,
            name: sources::name_of(&path.to_string_lossy()),
            file: Some(file),
            guide_file,
            ..Default::default()
        };
        self.added(s);
    }

    fn added(&mut self, s: Source) {
        self.app.flash(
            tr!("{} added: its channels are coming", s.name),
            Tone::Success,
        );
        self.sources.push(s);
        self.sel = self.sources.len() - 1;
        self.in_list = false;
        self.row = 0;
        self.save();
        self.refresh();
    }

    pub(super) fn remove(&mut self, i: usize) {
        if i >= self.sources.len() {
            return;
        }
        let s = self.sources.remove(i);
        sources::forget(self.app.data_dir(), &s.id);
        self.app.flash(tr!("{} removed", s.name), Tone::Info);
        self.save();
        self.in_list = false;
        self.row = 0;
        self.sel = self.sel.min(self.sources.len());
        // Its channels go: the others are published again.
        self.refresh();
    }
}
