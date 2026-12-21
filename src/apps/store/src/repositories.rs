//! The repositories: read from the copy kept, refreshed, added and
//! removed by the viewer.

use crate::repo::Source;
use crate::{later, repo, spawn, write_json, Ask, Repository, Screen, Store, GRID_TILE};
use matte_app::{TextLayout, TextRequest, Tone};
use matte_api::apps;

/// Hand a repository's file, as just fetched, to the system: the signing
/// keys of its sandboxed apps are in it (decision 0036). The system keeps
/// them as this store's, so apps installed from a repository later removed
/// here still launch.
fn hand_keys(location: &str, text: &str) {
    let r = apps::call::<_, matte_api::Empty>(
        apps::SET_REPOSITORY_KEYS,
        &apps::SetRepositoryKeys {
            repository: location.into(),
            text: text.into(),
        },
    );
    if let Err(e) = r {
        log::warn!(
            "store: {location}: the system didn't take its keys: {}",
            apps::reason(&e)
        );
    }
}

impl Store {
    fn save_repos(&self) {
        let mine: Vec<&String> = self
            .repos
            .iter()
            .filter(|r| !r.builtin)
            .map(|r| &r.location)
            .collect();
        write_json(&self.data().join("repositories.json"), &mine);
    }

    /// Read repository `i`'s copy kept on disk.
    pub(super) fn read_kept(&mut self, i: usize) {
        let Ok(url) = self.repos[i].url.clone() else {
            return;
        };
        if let Some(bytes) = self.cache.kept(&url) {
            if let Ok(index) = repo::parse(&url, &String::from_utf8_lossy(&bytes), &self.system) {
                self.repos[i].index = Some(index);
            }
        }
    }

    /// Fetch repository `i` again, then its apps' tiles and the releases
    /// of the apps installed from it.
    pub(super) fn refresh(&mut self, i: usize) {
        let r = &mut self.repos[i];
        let url = match &r.url {
            Ok(u) => u.clone(),
            Err(e) => {
                r.error = Some(e.clone());
                return;
            }
        };
        r.loading = true;
        let location = r.location.clone();
        let (cache, system) = (self.cache.clone(), self.system.clone());
        log::info!("store: refreshing {location}");
        spawn("refresh", move || {
            let r = cache.fetch(&url, 2 << 20).and_then(|b| {
                let text = String::from_utf8_lossy(&b);
                let index = repo::parse(&url, &text, &system)?;
                if index
                    .apps
                    .iter()
                    .any(|a| matches!(a.source, Source::Oci(_)))
                {
                    hand_keys(&location, &text);
                }
                Ok(index)
            });
            if let Err(e) = &r {
                log::warn!("store: {location}: {e}");
            }
            later(move |s| {
                let Some(repo) = s.repos.iter_mut().find(|x| x.location == location) else {
                    return;
                };
                repo.loading = false;
                match r {
                    Ok(index) => {
                        for skipped in &index.skipped {
                            log::warn!("store: {location}: skipped {skipped}");
                        }
                        repo.index = Some(index);
                        repo.error = None;
                    }
                    Err(e) => repo.error = Some(e),
                }
                s.after_refresh(&location);
            });
        });
    }

    /// A repository was read: its tiles, and its installed apps' updates.
    pub(super) fn after_refresh(&mut self, location: &str) {
        let Some(index) = self
            .repos
            .iter()
            .find(|r| r.location == location)
            .and_then(|r| r.index.clone())
        else {
            return;
        };
        for a in &index.apps {
            if let Some(icon) = &a.icon {
                self.want_picture(icon, GRID_TILE);
            }
            if self.fresh(location, &a.id) || matches!(a.source, Source::Unavailable(_)) {
                continue;
            }
            if self.installed(&a.id).is_some() && self.from(&a.id, location) {
                self.look_up(location, a);
            } else if self.installed.is_some() {
                // Looked up before the viewer opens it: its page is ready.
                self.prefetch.push_back((location.to_string(), a.clone()));
            }
        }
        self.prefetch_next();
    }

    /// Open the system keyboard for a repository.
    pub(super) fn ask(&mut self) {
        self.ask_for = Ask::Repository;
        self.asking = Some(self.app.text_input(TextRequest {
            title: tr!("Add a repository"),
            subtitle:
                "owner/repository on GitHub, owner/repository@branch, or an https link".into(),
            min_len: 3,
            max_len: 300,
            done_label: tr!("Add"),
            layout: TextLayout::Address,
            ..Default::default()
        }));
    }

    pub(super) fn add_repo(&mut self, text: &str) {
        let location = text.trim().to_string();
        let url = match repo::locate(&location) {
            Ok(u) => u,
            Err(e) => {
                log::info!("store: {location:?}: {e}");
                self.app.flash(e, Tone::Warning);
                return;
            }
        };
        if self.repos.iter().any(|r| r.url.as_ref() == Ok(&url)) {
            self.app
                .flash(tr!("{} is already there", location), Tone::Info);
            return;
        }
        log::info!("store: adding repository {location}");
        self.repos.push(Repository::new(&location, false));
        self.save_repos();
        self.screen = Screen::Settings;
        self.row = self.repos.len() - 1;
        let i = self.repos.len() - 1;
        if !matte_app::headless() {
            self.refresh(i);
        }
    }

    pub(super) fn remove_repo(&mut self, i: usize) {
        let Some(r) = self.repos.get(i) else { return };
        if r.builtin {
            self.app.flash(tr!("This one comes with Matte"), Tone::Info);
            return;
        }
        if !self.confirm {
            self.confirm = true;
            return;
        }
        self.confirm = false;
        let r = self.repos.remove(i);
        log::info!("store: removing repository {}", r.location);
        self.save_repos();
        self.app.flash(
            tr!("{} was removed: its installed apps stay", r.name()),
            Tone::Success,
        );
    }
}
