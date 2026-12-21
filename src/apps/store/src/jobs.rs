//! Installs, updates and removals: asked of the system and followed
//! as its jobs.

use crate::{later, spawn, write_json, Do, Found, Job, Screen, Store};
use matte_app::{SystemRequest, Tone};
use matte_api::apps;

/// The system's jobs for this store, on a thread for as long as the store
/// runs: what is under way shows on its page, also after the store was
/// closed and opened again.
pub(super) fn follow_jobs() {
    spawn("jobs", || loop {
        let watch = apps::connect().ok().and_then(|mut c| {
            matte_api::rpc::send_call(&mut c, apps::JOBS, &matte_api::Empty {}, true, &[]).ok()?;
            Some(c)
        });
        if let Some(mut c) = watch {
            let mut first = true;
            while let Ok(r) = matte_api::rpc::recv_reply::<apps::JobsReply>(&mut c) {
                let jobs = r.parameters.jobs;
                later(move |s| {
                    for j in jobs {
                        s.job_news(j, first);
                    }
                });
                first = false;
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    });
}

impl Store {
    fn save_origin(&self) {
        write_json(&self.data().join("installed.json"), &self.origin);
    }

    /// A page's button.
    pub(super) fn press(&mut self, what: Do) {
        let (id, location, release) = match &self.screen {
            Screen::App(loc, id) => {
                let release = self.found(loc, id).cloned();
                (id.clone(), Some(loc.clone()), release)
            }
            Screen::Unlisted(id) => (id.clone(), None, None),
            _ => return,
        };
        let Some(name) = self.installed(&id).map(|i| i.name.clone()).or_else(|| {
            location
                .as_ref()
                .and_then(|l| self.store_app(l, &id))
                .map(|a| a.name)
        }) else {
            return;
        };
        match what {
            Do::Open => {
                log::info!("store: Open {id}");
                self.app.system(SystemRequest::OpenApp { id });
                return;
            }
            Do::Uninstall => {
                self.dialog = Some(0);
                return;
            }
            _ => {}
        }
        let reference = match (what, release, &location) {
            (Do::Remove, _, _) => None,
            (_, Some(r), _) => Some(r),
            (_, None, Some(loc)) => {
                // Looked up first, then asked for (`release_known`).
                let Some(a) = self.store_app(loc, &id) else {
                    return;
                };
                log::info!("store: {what:?} {id} once its latest release is known");
                self.job = Some(Job {
                    id: id.clone(),
                    what,
                    done: 0,
                    total: 0,
                    number: None,
                    converting: false,
                    waiting: true,
                    location: location.clone(),
                    name,
                });
                self.look_up(loc, &a);
                return;
            }
            (_, None, None) => return,
        };
        self.ask_system(what, id, location, name, reference);
    }

    /// Have the system install `reference` (or uninstall `id` without
    /// one), and follow it as this store's job.
    pub(super) fn ask_system(
        &mut self,
        what: Do,
        id: String,
        location: Option<String>,
        name: String,
        reference: Option<Found>,
    ) {
        self.job = Some(Job {
            id: id.clone(),
            what,
            done: 0,
            total: reference.as_ref().map_or(0, |r| r.size),
            number: None,
            converting: false,
            waiting: false,
            location: location.clone(),
            name: name.clone(),
        });
        log::info!("store: {what:?} {id}");
        if matte_app::headless() {
            return; // never a download without a shell
        }
        spawn("install", move || match reference {
            // Asked for: the system runs it, Jobs says how it goes.
            Some(r) => {
                let reply = apps::call::<_, apps::InstallReply>(
                    apps::INSTALL,
                    &apps::Reference {
                        reference: r.reference,
                    },
                );
                later(move |s| match reply {
                    Ok(n) => {
                        if let Some(j) = s.job.as_mut().filter(|j| j.id == id) {
                            j.number = Some(n.job);
                        }
                    }
                    Err(e) => s.done(&id, Err(apps::reason(&e))),
                });
            }
            None => {
                let r = apps::call::<_, matte_api::Empty>(
                    apps::UNINSTALL,
                    &apps::Id { id: id.clone() },
                )
                .map(|_| ())
                .map_err(|e| apps::reason(&e));
                later(move |s| s.done(&id, r));
            }
        });
    }

    /// News of one of the system's jobs for this store. Those under way
    /// when the store opens show on their app's page; how one ended, the
    /// system said already (Home's notification).
    fn job_news(&mut self, j: apps::Job, first: bool) {
        let Some(id) = j.id.clone() else {
            return; // its manifest isn't fetched yet
        };
        if first && !j.state.ended() && self.job.is_none() {
            let location = self.origin.get(&id).cloned().or_else(|| {
                self.repos
                    .iter()
                    .find(|r| self.store_app(&r.location, &id).is_some())
                    .map(|r| r.location.clone())
            });
            let update = self.installed(&id).is_some();
            self.job = Some(Job {
                id: id.clone(),
                what: if update { Do::Update } else { Do::Install },
                done: 0,
                total: 0,
                number: Some(j.job),
                converting: false,
                waiting: false,
                location,
                name: j.name.clone().unwrap_or_else(|| id.clone()),
            });
        }
        let Some(mine) = self.job.as_mut() else {
            return;
        };
        if mine.number != Some(j.job) && !(mine.number.is_none() && mine.id == id) {
            return;
        }
        mine.number = Some(j.job);
        mine.done = j.downloaded.max(0) as u64;
        mine.total = j.total.max(0) as u64;
        mine.converting = j.state == apps::State::Installing;
        match j.state {
            apps::State::Done => self.done(&id, Ok(())),
            apps::State::Failed => {
                self.done(&id, Err(j.error.unwrap_or_else(|| tr!("it failed"))))
            }
            _ => {}
        }
    }

    /// A job of this store's ended.
    pub(super) fn done(&mut self, id: &str, r: Result<(), String>) {
        let Some(job) = self.job.take().filter(|j| j.id == id) else {
            return;
        };
        let (what, name) = (job.what, job.name);
        if let Err(e) = r {
            log::warn!("store: {what:?} {id}: {e}");
            // An install's failure the system said (Home's notification),
            // unless it never started.
            if what == Do::Remove || job.number.is_none() {
                let failed = match what {
                    Do::Update => tr!("Couldn't update {}", name),
                    Do::Remove => tr!("Couldn't remove {}", name),
                    _ => tr!("Couldn't install {}", name),
                };
                let text = if matte_settings::error_details() {
                    tr!("{}: {}", failed, e)
                } else {
                    tr!("{}. Try again later.", failed)
                };
                self.app.notify(text, Tone::Warning);
            }
            return;
        }
        log::info!("store: {what:?} {id}: done");
        self.app.system(SystemRequest::ReloadApps);
        match (what, &job.location) {
            (Do::Remove, _) | (_, None) => {
                self.origin.remove(id);
            }
            (_, Some(loc)) => {
                self.origin.insert(id.to_string(), loc.clone());
            }
        }
        self.save_origin();
        if what == Do::Remove {
            if matches!(self.screen, Screen::Unlisted(_)) {
                self.screen = Screen::Grid;
            }
            self.app.flash(tr!("{} was removed", name), Tone::Success);
        }
    }
}
