//! Files: the drives plugged into the box, their folders, and what plays
//! from them (with the system player). A system app (decision 0022).
//!
//! Drives come from devd. Only drives devd reports as volumes are browsable,
//! and only below their mount point (`fs`). Media servers on the network
//! (DLNA, issue #91) are listed after the drives: their folders are browsed
//! over UPnP and their videos and music play over http (`matte-dlna`). Where the viewer stopped in a
//! video is kept (`progress`) and shown on Home as Continue watching; Home
//! opens those `file://` URIs here, and they play from where they stopped.

mod fs;
mod progress;

slint::include_modules!();

use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};
use matte_app::{Action, App, Event, PlayRequest, Tone};
use matte_ipc::{Connection, DevEvent, DevRequest, Volume, VolumeState};

/// List geometry, matching ui/screen.slint: rows are 88px tall with 8px
/// between them, in a viewport below the folder header.
const PITCH: f32 = 96.0;
const VIEWPORT: f32 = 1080.0 - 54.0 - 34.0 - 150.0;
/// Rows given to the UI beyond what fits, so scrolling never shows a gap.
const SPARE_ROWS: usize = 3;

struct Files {
    app: App,
    ui: slint::Weak<FilesWindow>,
    volumes: Vec<Volume>,
    /// Media servers on the network, as they were found (after the drives
    /// in the left pane).
    servers: Vec<matte_dlna::Server>,
    /// On a server: the object ids of the folders in `path`.
    ids: Vec<String>,
    /// devd's first list has arrived.
    volumes_known: bool,
    /// Focus: drive in the left pane, whether it is in the listing, and
    /// the entry focused there.
    drive: usize,
    in_list: bool,
    row: usize,
    /// Volume whose folder is loaded, path below its root, and entries.
    volume_id: Option<String>,
    path: Vec<String>,
    entries: Vec<fs::Entry>,
    error: Option<String>,
    /// Folder load in flight: generation and start time.
    loading: Option<(u64, Instant)>,
    generation: u64,
    /// Entry to focus once the folder has loaded.
    restore: Option<String>,
    scroll: f32,
    supported_formats: String,
    progress: progress::Progress,
    /// A `file://` URI to play once devd has said which drives there are.
    pending: Option<String>,
    /// What is playing: to keep its position when it stops.
    playing: Option<progress::Entry>,
    m_drives: Rc<VecModel<NavEntry>>,
    m_rows: Rc<VecModel<SettingRow>>,
}

thread_local! {
    static FILES: RefCell<Option<Files>> = const { RefCell::new(None) };
}

fn with(f: impl FnOnce(&mut Files)) {
    FILES.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            f(s);
            s.sync();
        }
    });
}

/// Run `f` on the app's state from any thread (on the UI thread, later).
fn later(f: impl FnOnce(&mut Files) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with(f));
}

use matte_app::update_model;

fn main() {
    let app = match matte_app::start() {
        Ok(a) => a,
        Err(e) => {
            log::error!("{e}");
            std::process::exit(2);
        }
    };
    let ui = FilesWindow::new().expect("window");
    ui.set_reduce_motion(app.preferences().reduce_motion);
    let m_drives = Rc::new(VecModel::default());
    let m_rows = Rc::new(VecModel::default());
    ui.set_drives(ModelRc::from(m_drives.clone()));
    ui.set_rows(ModelRc::from(m_rows.clone()));
    let files = Files {
        app: app.clone(),
        ui: ui.as_weak(),
        volumes: Vec::new(),
        servers: Vec::new(),
        ids: Vec::new(),
        volumes_known: false,
        drive: 0,
        in_list: false,
        row: 0,
        volume_id: None,
        path: Vec::new(),
        entries: Vec::new(),
        error: None,
        loading: None,
        generation: 0,
        restore: None,
        scroll: 0.0,
        supported_formats: matte_policy::StoragePolicy::load()
            .map(|p| {
                p.filesystem
                    .iter()
                    .map(|f| f.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default(),
        progress: progress::Progress::open(app.data_dir()),
        pending: None,
        playing: None,
        m_drives,
        m_rows,
    };
    FILES.with(|s| *s.borrow_mut() = Some(files));
    with(|f| {
        // Home shows what is kept, from the start.
        let channel = f.progress.channel();
        f.app.publish(channel);
    });
    app.on_event(|e| with(|f| f.event(e)));
    if matte_app::headless() {
        // Drives for screenshots: `volume:LABEL=/dir` (mounted there) or
        // `volume:LABEL=!fstype` (a format Matte doesn't read).
        app.on_script_step(|step| {
            let Some(spec) = step.strip_prefix("volume:") else {
                return false;
            };
            let (label, src) = spec.split_once('=').unwrap_or((spec, ""));
            let state = match src.strip_prefix('!') {
                Some(_) => VolumeState::Unsupported,
                None => VolumeState::Mounted {
                    path: src.into(),
                    read_only: true,
                    free_bytes: 9_300_000_000,
                },
            };
            with(|f| {
                let mut volumes = f.volumes.clone();
                volumes.push(Volume {
                    id: format!("sd{}1", (b'a' + volumes.len() as u8) as char),
                    label: Some(label.replace('_', " ")),
                    fstype: src.strip_prefix('!').unwrap_or("vfat").into(),
                    format: src.strip_prefix('!').unwrap_or("FAT32").into(),
                    size_bytes: 16_000_000_000,
                    state,
                    optical: false,
                });
                f.volumes_changed(volumes);
            });
            true
        });
    } else {
        follow_devd();
        follow_servers();
    }
    ui.show().expect("show");
    if let Err(e) = app.run() {
        log::error!("{e}");
    }
}

/// Media servers on the network (SSDP), as they come and go, for as long
/// as the app runs.
fn follow_servers() {
    std::thread::Builder::new()
        .name("dlna".into())
        .spawn(|| {
            let mut known: Vec<String> = Vec::new();
            let r = matte_dlna::ssdp::watch(|heard| {
                match heard {
                    matte_dlna::ssdp::Heard::Alive { usn, location } => {
                        if !known.contains(&usn) {
                            match matte_dlna::describe(&location) {
                                Ok(server) => {
                                    log::info!("files: media server {} at {location}", server.name);
                                    known.push(usn);
                                    later(move |f| f.server_found(server));
                                }
                                Err(e) => log::info!("files: {location}: {e}"),
                            }
                        }
                    }
                    matte_dlna::ssdp::Heard::Gone { usn } => {
                        known.retain(|k| *k != usn);
                        later(move |f| f.server_gone(&usn));
                    }
                }
                true
            });
            if let Err(e) = r {
                log::warn!("files: no media servers: {e}");
            }
        })
        .expect("spawn");
}

/// devd's volumes, as they change, for as long as the app runs.
fn follow_devd() {
    std::thread::Builder::new()
        .name("devd".into())
        .spawn(|| loop {
            if let Ok(mut c) = Connection::connect_wait("devd", None) {
                if c.send(&DevRequest::Subscribe).is_ok() {
                    while let Ok(Some(ev)) = c.recv::<DevEvent>() {
                        if let DevEvent::Volumes { volumes } = ev {
                            later(move |f| f.volumes_changed(volumes));
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        })
        .expect("spawn");
}

impl Files {
    fn event(&mut self, e: Event) {
        match e {
            Event::Open(None) => {}
            Event::Open(Some(uri)) => {
                self.pending = Some(uri);
                self.open_pending();
            }
            Event::Action { action, .. } => self.action(action),
            Event::Preferences(p) => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_reduce_motion(p.reduce_motion);
                }
            }
            Event::PlaybackEnded(r) => {
                if let Some(mut entry) = self.playing.take().filter(|p| p.uri == r.url) {
                    entry.position_ms = r.position_ms;
                    entry.duration_ms = r.duration_ms;
                    if self.progress.stopped(entry, r.finished) {
                        let channel = self.progress.channel();
                        self.app.publish(channel);
                    }
                }
                // A failure was already shown by the system player.
            }
            Event::Visible(_)
            | Event::PlaybackProgress(_)
            | Event::TextEntered { .. }
            | Event::System(_)
            | Event::Audio(_)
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
                    if let Some(i) = matte_app::step(self.drive, self.sources(), d) {
                        self.drive = i;
                        self.row = 0;
                    }
                }
                Action::Right | Action::Ok
                    if self.sources() > 0
                        && (!self.entries.is_empty() || !self.path.is_empty()) =>
                {
                    self.in_list = true;
                }
                Action::Back => self.app.close(),
                _ => {}
            }
        } else {
            match action {
                Action::Up | Action::Down => {
                    let d = if action == Action::Up { -1 } else { 1 };
                    if let Some(i) = matte_app::step(self.row, self.entries.len(), d) {
                        self.row = i;
                    }
                }
                Action::Ok if !self.entries.is_empty() => self.open(self.row),
                Action::Back if !self.path.is_empty() => {
                    // Back to the parent, focus on the folder we came out of.
                    self.ids.pop();
                    self.restore = self.path.pop();
                    self.row = 0;
                    self.load();
                }
                Action::Left | Action::Back => self.in_list = false,
                _ => {}
            }
        }
        self.reconcile();
        self.clamp();
    }

    /// Keep focus valid after the lists change.
    fn clamp(&mut self) {
        self.drive = self.drive.min(self.sources().saturating_sub(1));
        self.row = self.row.min(self.entries.len().saturating_sub(1));
        // An empty sub-folder keeps focus in the listing so Back reaches the
        // parent; an empty drive root (or no drive) hands it to the drives.
        if self.in_list
            && (self.sources() == 0 || (self.entries.is_empty() && self.path.is_empty()))
        {
            self.in_list = false;
        }
    }

    fn volume(&self) -> Option<&Volume> {
        self.volumes.get(self.drive)
    }

    /// Drives, then media servers.
    fn sources(&self) -> usize {
        self.volumes.len() + self.servers.len()
    }

    /// The media server focused, if a server is.
    fn server(&self) -> Option<&matte_dlna::Server> {
        self.drive
            .checked_sub(self.volumes.len())
            .and_then(|i| self.servers.get(i))
    }

    /// Who the focused drive or server is.
    fn source_id(&self) -> Option<String> {
        self.volume()
            .map(|v| v.id.clone())
            .or_else(|| self.server().map(|s| s.udn.clone()))
    }

    fn server_found(&mut self, server: matte_dlna::Server) {
        if let Some(s) = self.servers.iter_mut().find(|s| s.udn == server.udn) {
            *s = server;
        } else {
            self.servers.push(server);
        }
        self.clamp();
    }

    fn server_gone(&mut self, usn: &str) {
        let focused = self.source_id();
        self.servers.retain(|s| s.udn != usn);
        if focused.as_deref() == Some(usn) {
            self.in_list = false;
        }
        self.reconcile();
        self.clamp();
    }

    fn open(&mut self, i: usize) {
        let Some(e) = self.entries.get(i).cloned() else {
            return;
        };
        if let (Some(server), Some(link)) = (self.server().cloned(), e.link.clone()) {
            match e.kind {
                fs::Kind::Folder => {
                    self.ids.push(link);
                    self.path.push(e.name);
                    self.restore = None;
                    self.row = 0;
                    self.load();
                }
                fs::Kind::Video | fs::Kind::Audio => {
                    let subtitle = match self.path.last() {
                        Some(folder) => format!("{} · {folder}", server.name),
                        None => server.name.clone(),
                    };
                    // From the start: a server's links aren't kept on Home.
                    self.playing = None;
                    self.app.play(PlayRequest {
                        url: link,
                        title: e.name,
                        subtitle,
                        ..Default::default()
                    });
                }
                fs::Kind::Image => self
                    .app
                    .flash("Viewing photos isn't in this build", Tone::Info),
                _ => self
                    .app
                    .flash("Matte can't open this kind of file", Tone::Info),
            }
            return;
        }
        match e.kind {
            fs::Kind::Folder => {
                self.path.push(e.name);
                self.restore = None;
                self.row = 0;
                self.load();
            }
            fs::Kind::Video | fs::Kind::Audio => {
                let Some(Volume {
                    state: VolumeState::Mounted { path, .. },
                    ..
                }) = self.volume().cloned()
                else {
                    return;
                };
                let mut file = PathBuf::from(path);
                file.extend(&self.path);
                file.push(&e.name);
                self.play(&file);
            }
            fs::Kind::Image => self
                .app
                .flash("Viewing photos isn't in this build", Tone::Info),
            fs::Kind::Subtitle | fs::Kind::Other => self
                .app
                .flash("Matte can't open this kind of file", Tone::Info),
        }
    }

    /// Play `file` (on the focused drive) with the system player, from
    /// where the viewer stopped last time.
    fn play(&mut self, file: &std::path::Path) {
        let uri = matte_app::uri::file_uri(file);
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or(name);
        let drive = self.volume().map(fs::volume_name).unwrap_or_default();
        let subtitle = match file
            .parent()
            .and_then(|p| p.file_name())
            .filter(|_| !self.path.is_empty())
        {
            Some(folder) => format!("{drive} · {}", folder.to_string_lossy()),
            None => drive,
        };
        let start_ms = self.progress.resume_at(&uri);
        self.playing = Some(progress::Entry {
            uri: uri.clone(),
            title: title.clone(),
            subtitle: subtitle.clone(),
            position_ms: start_ms,
            duration_ms: 0,
        });
        self.app.play(PlayRequest {
            url: uri,
            title,
            subtitle,
            start_ms,
            ..Default::default()
        });
    }

    /// Show and play the `file://` URI Home asked for, once the drives are
    /// known: its drive, its folder, focus on it.
    fn open_pending(&mut self) {
        if !self.volumes_known && !matte_app::headless() {
            return;
        }
        let Some(uri) = self.pending.take() else {
            return;
        };
        let Some(file) = matte_app::uri::file_path(&uri) else {
            self.app.flash("Files can't open this link", Tone::Warning);
            return;
        };
        let found = self
            .volumes
            .iter()
            .enumerate()
            .find_map(|(i, v)| match &v.state {
                VolumeState::Mounted { path, .. } => file
                    .strip_prefix(path)
                    .ok()
                    .map(|rest| (i, rest.to_path_buf())),
                _ => None,
            });
        let Some((drive, rest)) = found else {
            self.app
                .flash("The drive with this video isn't plugged in", Tone::Info);
            return;
        };
        if !file.is_file() {
            self.app
                .flash("This video isn't on the drive any more", Tone::Info);
            return;
        }
        let mut folders: Vec<String> = rest
            .iter()
            .map(|c| c.to_string_lossy().into_owned())
            .collect();
        let name = folders.pop();
        self.drive = drive;
        self.volume_id = self.volume().map(|v| v.id.clone());
        self.path = folders;
        self.restore = name;
        self.in_list = true;
        self.load();
        self.play(&file);
    }

    /// Keep the loaded folder in step with the focused drive.
    fn reconcile(&mut self) {
        let want = self.source_id();
        if want != self.volume_id {
            self.volume_id = want;
            self.path.clear();
            self.ids.clear();
            self.restore = None;
            self.row = 0;
            self.load();
        }
    }

    /// (Re)load the current folder of the current drive.
    fn load(&mut self) {
        self.generation += 1;
        let generation = self.generation;
        self.entries.clear();
        self.error = None;
        self.scroll = 0.0;
        if let Some(server) = self.server().cloned() {
            let id = self.ids.last().cloned().unwrap_or_else(|| "0".into());
            self.loading = Some((generation, Instant::now()));
            std::thread::Builder::new()
                .name("browse".into())
                .spawn(move || {
                    let r = matte_dlna::browse(&server, &id)
                        .map(|objects| objects.into_iter().map(entry_of).collect())
                        .map_err(|e| e.to_string());
                    later(move |f| f.loaded(generation, r));
                })
                .expect("spawn");
            let _ = slint::Timer::single_shot(Duration::from_millis(250), || with(|_| {}));
            return;
        }
        let dir = match self.volume().map(|v| &v.state) {
            Some(VolumeState::Mounted { path, .. }) => {
                let mut p = PathBuf::from(path);
                p.extend(&self.path);
                p
            }
            _ => {
                self.loading = None;
                return;
            }
        };
        self.loading = Some((generation, Instant::now()));
        if matte_app::headless() {
            // Screenshots don't wait for a thread.
            let r = fs::list_dir(&dir).map_err(|e| e.to_string());
            return self.loaded(generation, r);
        }
        std::thread::Builder::new()
            .name("list".into())
            .spawn(move || {
                let r = fs::list_dir(&dir).map_err(|e| e.to_string());
                later(move |f| f.loaded(generation, r));
            })
            .expect("spawn");
        // Most folders load in a few ms: "Loading…" only if it takes longer.
        let _ = slint::Timer::single_shot(Duration::from_millis(250), || with(|_| {}));
    }

    fn loaded(&mut self, generation: u64, r: Result<Vec<fs::Entry>, String>) {
        if generation != self.generation {
            return; // a newer folder was opened meanwhile
        }
        self.loading = None;
        match r {
            Ok(entries) => self.entries = entries,
            Err(e) => {
                log::warn!("{e}");
                self.error = Some(e);
            }
        }
        if let Some(name) = self.restore.take() {
            if let Some(i) = self.entries.iter().position(|e| e.name == name) {
                self.row = i;
            }
        }
        self.clamp();
    }

    fn volumes_changed(&mut self, volumes: Vec<Volume>) {
        // Keep focus on the same drive when others come and go.
        let focused = self.volume().map(|v| v.id.clone());
        self.volumes = volumes;
        self.volumes_known = true;
        if let Some(id) = focused {
            match self.volumes.iter().position(|v| v.id == id) {
                Some(i) => self.drive = i,
                None => {
                    self.in_list = false;
                    self.drive = 0;
                }
            }
        }
        self.reconcile();
        self.clamp();
        self.open_pending();
    }

    /// Scroll the listing so the focused row keeps one row of context.
    fn update_scroll(&mut self) -> f32 {
        let n = self.entries.len();
        let content = n as f32 * PITCH - 8.0 + 32.0;
        let max = (content - VIEWPORT).max(0.0);
        let top = self.row as f32 * PITCH;
        let mut s = self.scroll;
        if top + 88.0 + PITCH > s + VIEWPORT {
            s = top + 88.0 + PITCH - VIEWPORT;
        }
        if top - PITCH < s {
            s = top - PITCH;
        }
        self.scroll = s.clamp(0.0, max);
        self.scroll
    }

    /// Push the state to the window.
    fn sync(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let icons = ui.global::<Icons>();
        let drives: Vec<NavEntry> = self
            .volumes
            .iter()
            .map(|v| NavEntry {
                label: fs::volume_name(v).into(),
                icon: icons.get_drive(),
            })
            .chain(self.servers.iter().map(|s| NavEntry {
                label: s.name.as_str().into(),
                icon: icons.get_wifi(),
            }))
            .collect();
        update_model(&self.m_drives, drives);
        ui.set_drive(self.drive as i32);
        ui.set_in_list(self.in_list);
        ui.set_row_index(self.row as i32);

        // Reading the folder, for long enough to notice (200 ms).
        let mut loading = false;
        let (title, info, empty) = match self.volume() {
            None if self.server().is_some() => {
                let s = self.server().cloned().unwrap();
                let empty = if let Some(e) = &self.error {
                    format!("This folder couldn't be read: {e}.")
                } else if let Some((_, since)) = self.loading {
                    loading = since.elapsed() > Duration::from_millis(200);
                    if loading { "Reading the folder…".into() } else { String::new() }
                } else {
                    "This folder is empty.".into()
                };
                let info = [s.maker.as_str(), s.model.as_str()]
                    .iter()
                    .filter(|t| !t.is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" · ");
                let info = if info.is_empty() { "Media server".to_string() } else { format!("Media server · {info}") };
                (s.name.clone(), info, empty)
            }
            None => (
                "No drives".to_string(),
                String::new(),
                "Plug in a USB drive to see its files here. Files only shows drives you add, never the box's own storage."
                    .to_string(),
            ),
            Some(v) => {
                let empty = if let Some(reason) = fs::unavailable_reason(v, &self.supported_formats) {
                    reason
                } else if let Some(e) = &self.error {
                    format!("This folder couldn't be read: {e}.")
                } else if let Some((_, since)) = self.loading {
                    loading = since.elapsed() > Duration::from_millis(200);
                    if loading { "Reading the folder…".into() } else { String::new() }
                } else if self.path.is_empty() {
                    "This drive is empty.".into()
                } else {
                    "This folder is empty.".into()
                };
                (fs::volume_name(v), fs::volume_info(v), empty)
            }
        };
        let count = match self.entries.len() {
            0 => String::new(),
            1 => "1 item".into(),
            n => format!("{n} items"),
        };
        let path = if self.path.is_empty() {
            count
        } else if count.is_empty() {
            self.path.join("  ›  ")
        } else {
            format!("{}  ·  {count}", self.path.join("  ›  "))
        };
        ui.set_heading(title.into());
        ui.set_info(info.into());
        ui.set_path(path.into());
        ui.set_empty_text(empty.into());
        ui.set_loading(loading);

        // Only the rows near the viewport go to the UI: folders can hold
        // thousands of entries.
        let scroll = self.update_scroll();
        let first = ((scroll / PITCH) as usize).saturating_sub(1);
        let count = (VIEWPORT / PITCH).ceil() as usize + SPARE_ROWS;
        let rows: Vec<SettingRow> = self
            .entries
            .iter()
            .skip(first)
            .take(count)
            .map(|e| {
                // A server may not say how big an item is.
                let size = |e: &fs::Entry| {
                    if e.size == 0 && e.link.is_some() {
                        String::new()
                    } else {
                        fs::fmt_size(e.size)
                    }
                };
                let (icon, kind, value) = match e.kind {
                    fs::Kind::Folder => (icons.get_folder(), 0, String::new()),
                    fs::Kind::Video => (icons.get_film(), 2, size(e)),
                    fs::Kind::Audio => (icons.get_music(), 2, size(e)),
                    fs::Kind::Image => (icons.get_photos(), 2, size(e)),
                    fs::Kind::Subtitle | fs::Kind::Other => (icons.get_file(), 2, size(e)),
                };
                SettingRow {
                    label: e.name.as_str().into(),
                    value: value.into(),
                    icon,
                    kind,
                    ..Default::default()
                }
            })
            .collect();
        update_model(&self.m_rows, rows);
        ui.set_first(first as i32);
        ui.set_scroll(scroll);
    }
}

/// A media server's folder or item, as a row of the listing.
fn entry_of(o: matte_dlna::Object) -> fs::Entry {
    match o {
        matte_dlna::Object::Folder { id, title, .. } => fs::Entry {
            name: title,
            kind: fs::Kind::Folder,
            size: 0,
            link: Some(id),
        },
        matte_dlna::Object::Item {
            title,
            kind,
            url,
            size,
            ..
        } => fs::Entry {
            name: title,
            kind: match kind {
                matte_dlna::ItemKind::Video => fs::Kind::Video,
                matte_dlna::ItemKind::Audio => fs::Kind::Audio,
                matte_dlna::ItemKind::Image => fs::Kind::Image,
                matte_dlna::ItemKind::Other => fs::Kind::Other,
            },
            size: size.unwrap_or(0),
            link: Some(url),
        },
    }
}
