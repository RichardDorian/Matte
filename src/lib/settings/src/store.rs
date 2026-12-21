//! Reading and writing settings.toml: the `Store` that changes it under
//! a lock, and the `Reader` that only follows it.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::{data_dir, Settings};

/// A deferred change, applied again on top of whatever is on disk when
/// it is finally written.
type Change = Box<dyn Fn(&mut Settings) + Send>;

/// A settings file plus its in-memory copy.
///
/// Several processes write the file: the shell (volume, audio output, the
/// menus' mode) and the Settings app (everything else). Each change is
/// made to the file as it is at that moment, under a lock
/// (`settings.toml.lock`), so no process overwrites another's change with
/// an old copy (decision 0022). `refresh` picks up the others' changes.
pub struct Store {
    path: PathBuf,
    settings: Settings,
    /// What is on disk, as last read or written: the time and size it had.
    stamp: Option<(std::time::SystemTime, u64, u64)>,
    /// Changed in memory (`update_later`) and not written yet: since when,
    /// and the changes.
    dirty_since: Option<std::time::Instant>,
    pending: Vec<Change>,
}

/// How long `update_later` waits before writing: a held key (volume) makes
/// one write, not one per step.
pub const DEFERRED_WRITE: std::time::Duration = std::time::Duration::from_secs(1);

/// Every write makes a new file (renamed over the old one): its inode
/// tells writes apart even within one tick of the clock.
fn stamp(path: &Path) -> Option<(std::time::SystemTime, u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path)
        .ok()
        .and_then(|m| Some((m.modified().ok()?, m.len(), m.ino())))
}

/// The file's settings. A missing file means defaults; a corrupt file is
/// kept aside as `settings.toml.bad` and defaults are used, so a bad write
/// can never brick the UI.
fn read(path: &Path) -> Settings {
    match std::fs::read_to_string(path) {
        Ok(text) => match toml::from_str(&text) {
            Ok(s) => s,
            Err(e) => {
                log::error!("{}: {e}; using defaults", path.display());
                let _ = std::fs::rename(path, path.with_extension("toml.bad"));
                Settings::default()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
        Err(e) => {
            log::error!("{}: {e}; using defaults", path.display());
            Settings::default()
        }
    }
}

/// An exclusive lock on the settings, held while it lives.
struct Lock(std::fs::File);

impl Lock {
    fn take(path: &Path) -> std::io::Result<Self> {
        use std::os::fd::AsRawFd;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_extension("toml.lock"))?;
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self(f))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        use std::os::fd::AsRawFd;
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

impl Store {
    /// Open the default settings file.
    pub fn open() -> Self {
        Self::open_at(data_dir().join("settings.toml"))
    }

    pub fn open_at(path: PathBuf) -> Self {
        let stamp = stamp(&path);
        let settings = read(&path);
        Self {
            path,
            settings,
            stamp,
            dirty_since: None,
            pending: Vec::new(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn get(&self) -> &Settings {
        &self.settings
    }

    /// Read the file again if another process changed it (changes not
    /// written yet are kept on top). Whether anything changed.
    pub fn refresh(&mut self) -> bool {
        let now = stamp(&self.path);
        if now == self.stamp {
            return false;
        }
        self.stamp = now;
        let mut next = read(&self.path);
        for c in &self.pending {
            c(&mut next);
        }
        let changed = next != self.settings;
        self.settings = next;
        changed
    }

    /// Change settings and persist them (with any change still pending),
    /// on top of the file as it is now.
    pub fn update(&mut self, f: impl Fn(&mut Settings) + Send + 'static) -> std::io::Result<()> {
        // Compared with the file as it is, not an old copy of it.
        self.refresh();
        let mut probe = self.settings.clone();
        f(&mut probe);
        if probe == self.settings && self.pending.is_empty() {
            return Ok(());
        }
        self.pending.push(Box::new(f));
        let r = self.write();
        if r.is_err() {
            // Not saved, and the caller says so: not applied later either.
            self.pending.pop();
        }
        r
    }

    /// Change settings in memory now, write them `DEFERRED_WRITE` after
    /// the first unwritten change (`flush_due`): for changes made many
    /// times a second, each write being two fsyncs. Other processes see
    /// the change once written.
    pub fn update_later(&mut self, f: impl Fn(&mut Settings) + Send + 'static) {
        self.refresh();
        let mut next = self.settings.clone();
        f(&mut next);
        if next != self.settings {
            self.settings = next;
            self.pending.push(Box::new(f));
            self.dirty_since.get_or_insert_with(std::time::Instant::now);
        }
    }

    /// Write pending changes if they have waited long enough. Call it
    /// regularly (every tick).
    pub fn flush_due(&mut self) -> std::io::Result<()> {
        match self.dirty_since {
            Some(t) if t.elapsed() >= DEFERRED_WRITE => self.flush(),
            _ => Ok(()),
        }
    }

    /// Write pending changes now (before sleep, power off, restart).
    pub fn flush(&mut self) -> std::io::Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        self.write()
    }

    /// The pending changes, made to the file as it is under the lock.
    fn write(&mut self) -> std::io::Result<()> {
        let _lock = Lock::take(&self.path)?;
        let mut next = read(&self.path);
        for c in &self.pending {
            c(&mut next);
        }
        write_atomic(
            &self.path,
            toml::to_string_pretty(&next)
                .map_err(std::io::Error::other)?
                .as_bytes(),
        )?;
        self.stamp = stamp(&self.path);
        self.settings = next;
        self.pending.clear();
        self.dirty_since = None;
        Ok(())
    }

    /// When the changes waiting to be written fall due (`flush_due`).
    pub fn due_at(&self) -> Option<std::time::Instant> {
        self.dirty_since.map(|t| t + DEFERRED_WRITE)
    }

    /// Changes are waiting to be written.
    pub fn pending(&self) -> bool {
        self.dirty_since.is_some()
    }
}

/// The settings as a process that never changes them sees them (audiod):
/// re-read only when the file changes, and never touched. A file it can't
/// parse is for a `Store` to set aside.
///
/// `Reader::watched` hears about changes through inotify: `get` costs
/// nothing until the file changes, and the caller is told when it does (to
/// wake its loop). `Reader::new` looks at the file's time and size on every
/// `get` instead, for callers without a loop to wake.
pub struct Reader {
    path: PathBuf,
    /// Modification time, size and inode of the copy in memory.
    stamp: Option<(std::time::SystemTime, u64, u64)>,
    settings: Settings,
    /// Watched: set when the file changed since the last `get`.
    changed: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

impl Default for Reader {
    fn default() -> Self {
        Self::new()
    }
}

impl Reader {
    pub fn new() -> Self {
        Self::at(data_dir().join("settings.toml"))
    }

    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            stamp: None,
            settings: Settings::default(),
            changed: None,
        }
    }

    /// The default settings file, watched: `on_change` runs (on a watcher
    /// thread) whenever the shell writes it.
    pub fn watched(on_change: impl Fn() + Send + 'static) -> Self {
        Self::watched_at(data_dir().join("settings.toml"), on_change)
    }

    pub fn watched_at(path: PathBuf, on_change: impl Fn() + Send + 'static) -> Self {
        use std::sync::atomic::{AtomicBool, Ordering};
        let changed = std::sync::Arc::new(AtomicBool::new(true));
        let flag = changed.clone();
        let r = matte_watch::on_change(&path, move || {
            flag.store(true, Ordering::Release);
            on_change();
        });
        match r {
            Ok(()) => Self {
                changed: Some(changed),
                ..Self::at(path)
            },
            Err(e) => {
                // Read on every `get`: changes still count, at the
                // caller's next wake.
                log::warn!("{}: can't watch ({e}); read on every use", path.display());
                Self::at(path)
            }
        }
    }

    /// The current settings, re-read if the file changed since last time.
    pub fn get(&mut self) -> &Settings {
        // Watched: told it changed, so read it, whatever its time and size.
        let told = match &self.changed {
            Some(c) if !c.swap(false, std::sync::atomic::Ordering::AcqRel) => {
                return &self.settings
            }
            Some(_) => true,
            None => false,
        };
        let stamp = stamp(&self.path);
        if told || stamp != self.stamp {
            self.stamp = stamp;
            self.settings = match std::fs::read_to_string(&self.path) {
                Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                    log::warn!("{}: {e}; using defaults", self.path.display());
                    Settings::default()
                }),
                Err(_) => Settings::default(),
            };
        }
        &self.settings
    }
}

/// Word this process's messages (`matte_i18n::tr!`) in the box's language,
/// now and whenever Settings changes it: for daemons whose replies the
/// viewer reads (netd's Wi-Fi and VPN, btd's pairing). The shell and apps
/// get the language from the shell instead. Once, at start.
pub fn follow_language() {
    let spawned = std::thread::Builder::new()
        .name("language".into())
        .spawn(|| {
            let (tx, rx) = std::sync::mpsc::channel();
            let mut settings = Reader::watched(move || {
                let _ = tx.send(());
            });
            loop {
                matte_i18n::set_language(settings.get().language.as_deref());
                if rx.recv().is_err() {
                    return;
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("language: {e}");
    }
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    if let Some(dir) = path.parent() {
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    Ok(())
}
