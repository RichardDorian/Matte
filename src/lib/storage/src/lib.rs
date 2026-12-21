//! Where apps keep data (decision 0031): two stores of values by key.
//!
//! - [`LocalStorage`]: kept across restarts, reboots and updates, until
//!   the app is removed. Every write reaches the disk before it returns.
//! - [`CacheStorage`]: what the app can fetch or make again (pictures,
//!   pages of a catalogue). The system may empty it at any time, oldest
//!   used first, when the data partition runs short or the app's cache
//!   grows past its share ([`trim`]): a value read back may be gone.
//!
//! Values are bytes (text and JSON have helpers), written whole: a reader
//! (or the system emptying the cache) sees the old value or the new one,
//! never half of one. Each value is a file, so a value the system itself
//! reads (a poster, trickplay pictures) can be handed over by its
//! [`path`](CacheStorage::path).
//!
//! Keys are any non-empty text up to about 80 characters (240 bytes once
//! characters other than letters, digits, `-`, `_` and `.` are escaped).
//!
//! Where they are: `<data>/app-data/<id>/local-storage` and
//! `<data>/app-cache/<id>` ([`local_dir`], [`cache_dir`]).

use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// The longest key, once escaped (a file name is at most 255 bytes).
const MAX_NAME: usize = 240;

/// A write left half-done (the app died during it) is cleared after this.
const STALE_WRITE: Duration = Duration::from_secs(3600);

/// An app's local storage, inside its data folder (`<data>/app-data/<id>`).
pub fn local_dir(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("local-storage")
}

/// Every app's cache: `<data>/app-cache`.
pub fn cache_root(data: &Path) -> PathBuf {
    data.join("app-cache")
}

/// An app's cache: `<data>/app-cache/<id>`.
pub fn cache_dir(data: &Path, app_id: &str) -> PathBuf {
    cache_root(data).join(app_id)
}

// ------------------------------------------------------------------ keys --

/// A key as a file name: letters, digits, `-`, `_` and `.` (not first) as
/// they are, every other byte `%XX`.
fn encode(key: &str) -> io::Result<String> {
    if key.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty key"));
    }
    let mut out = String::with_capacity(key.len());
    for (i, b) in key.bytes().enumerate() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || (b == b'.' && i > 0) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    if out.len() > MAX_NAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("key too long: {key:.40}…"),
        ));
    }
    Ok(out)
}

/// The key a file name stands for (None: not one of ours).
fn decode(name: &str) -> Option<String> {
    let b = name.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// A file being written, not a value yet.
fn is_partial(name: &str) -> bool {
    name.starts_with('.')
}

// ----------------------------------------------------------------- store --

#[derive(Debug, Clone)]
struct Store {
    dir: PathBuf,
    /// A cache: reads mark the value as just used (the system empties the
    /// least recently used first), and writes aren't flushed to the disk.
    cache: bool,
}

impl Store {
    fn file(&self, key: &str) -> io::Result<PathBuf> {
        Ok(self.dir.join(encode(key)?))
    }

    /// Mark a cache value as just used.
    fn touch(&self, path: &Path) {
        if self.cache {
            if let Ok(f) = File::options().write(true).open(path) {
                let _ = f.set_modified(SystemTime::now());
            }
        }
    }

    fn get(&self, key: &str) -> io::Result<Option<Vec<u8>>> {
        let path = self.file(key)?;
        match fs::read(&path) {
            Ok(v) => {
                self.touch(&path);
                Ok(Some(v))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn get_string(&self, key: &str) -> io::Result<Option<String>> {
        self.get(key)?
            .map(|v| {
                String::from_utf8(v).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
            })
            .transpose()
    }

    fn get_json<T: DeserializeOwned>(&self, key: &str) -> io::Result<Option<T>> {
        self.get(key)?
            .map(|v| {
                serde_json::from_slice(&v)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
            })
            .transpose()
    }

    fn open(&self, key: &str) -> io::Result<Option<File>> {
        let path = self.file(key)?;
        match File::open(&path) {
            Ok(f) => {
                self.touch(&path);
                Ok(Some(f))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn path(&self, key: &str) -> io::Result<Option<PathBuf>> {
        let path = self.file(key)?;
        if path.is_file() {
            self.touch(&path);
            Ok(Some(path))
        } else {
            Ok(None)
        }
    }

    fn contains(&self, key: &str) -> bool {
        self.file(key).is_ok_and(|p| p.is_file())
    }

    /// Write a value whole: into a file of its own, then put in place.
    fn write_with<R>(
        &self,
        key: &str,
        f: impl FnOnce(&mut File) -> io::Result<R>,
    ) -> io::Result<R> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = self.file(key)?;
        fs::create_dir_all(&self.dir)?;
        let partial = self.dir.join(format!(
            ".write-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let written = (|| {
            let mut file = File::create(&partial)?;
            let r = f(&mut file)?;
            if !self.cache {
                file.sync_all()?;
            }
            fs::rename(&partial, &path)?;
            if !self.cache {
                // The rename itself, on the disk too.
                File::open(&self.dir)?.sync_all()?;
            }
            Ok(r)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&partial);
        }
        written
    }

    fn set(&self, key: &str, value: &[u8]) -> io::Result<()> {
        self.write_with(key, |f| f.write_all(value))
    }

    fn set_json<T: Serialize + ?Sized>(&self, key: &str, value: &T) -> io::Result<()> {
        let v =
            serde_json::to_vec(value).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        self.set(key, &v)
    }

    fn set_from(&self, key: &str, from: &mut dyn Read) -> io::Result<u64> {
        self.write_with(key, |f| io::copy(from, f))
    }

    fn remove(&self, key: &str) -> io::Result<bool> {
        match fs::remove_file(self.file(key)?) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// The values: (name, length).
    fn entries(&self) -> io::Result<Vec<(String, u64)>> {
        let rd = match fs::read_dir(&self.dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e),
        };
        let mut out = Vec::new();
        for e in rd {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            let meta = e.metadata()?;
            if meta.is_file() && !is_partial(&name) {
                out.push((name, meta.len()));
            }
        }
        Ok(out)
    }

    fn keys(&self) -> io::Result<Vec<String>> {
        let mut keys: Vec<String> = self
            .entries()?
            .into_iter()
            .filter_map(|(name, _)| decode(&name))
            .collect();
        keys.sort();
        Ok(keys)
    }

    fn size(&self) -> io::Result<u64> {
        Ok(self.entries()?.iter().map(|e| e.1).sum())
    }

    fn clear(&self) -> io::Result<()> {
        for (name, _) in self.entries()? {
            match fs::remove_file(self.dir.join(name)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }
}

/// The methods both stores share.
macro_rules! store_methods {
    () => {
        /// The folder its values are in.
        pub fn dir(&self) -> &Path {
            &self.0.dir
        }

        /// The value of `key`, if there is one.
        pub fn get(&self, key: &str) -> io::Result<Option<Vec<u8>>> {
            self.0.get(key)
        }

        /// The value of `key` as text (an error if it isn't UTF-8).
        pub fn get_string(&self, key: &str) -> io::Result<Option<String>> {
            self.0.get_string(key)
        }

        /// The value of `key` read as JSON into a `T`.
        pub fn get_json<T: DeserializeOwned>(&self, key: &str) -> io::Result<Option<T>> {
            self.0.get_json(key)
        }

        /// The value of `key` to read bit by bit (a large one).
        pub fn open(&self, key: &str) -> io::Result<Option<File>> {
            self.0.open(key)
        }

        /// Where the value of `key` is, for something that reads a file
        /// (the system's player: a poster, trickplay pictures). Valid while
        /// the value is there; never write to it, use `set`.
        pub fn path(&self, key: &str) -> io::Result<Option<PathBuf>> {
            self.0.path(key)
        }

        pub fn contains(&self, key: &str) -> bool {
            self.0.contains(key)
        }

        /// Give `key` this value (bytes or text), replacing any before.
        pub fn set(&self, key: &str, value: impl AsRef<[u8]>) -> io::Result<()> {
            self.0.set(key, value.as_ref())
        }

        /// Give `key` this value, written as JSON.
        pub fn set_json<T: Serialize + ?Sized>(&self, key: &str, value: &T) -> io::Result<()> {
            self.0.set_json(key, value)
        }

        /// Give `key` what `from` reads (a download, a large file), without
        /// holding it all in memory: the bytes written.
        pub fn set_from(&self, key: &str, from: &mut dyn Read) -> io::Result<u64> {
            self.0.set_from(key, from)
        }

        /// Take `key` away: whether it was there.
        pub fn remove(&self, key: &str) -> io::Result<bool> {
            self.0.remove(key)
        }

        /// Every key, in order.
        pub fn keys(&self) -> io::Result<Vec<String>> {
            self.0.keys()
        }

        /// What its values weigh, in bytes.
        pub fn size(&self) -> io::Result<u64> {
            self.0.size()
        }

        /// Take every value away.
        pub fn clear(&self) -> io::Result<()> {
            self.0.clear()
        }
    };
}

/// Values an app keeps until it is removed (decision 0031).
#[derive(Debug, Clone)]
pub struct LocalStorage(Store);

impl LocalStorage {
    /// The store in `dir` (made at the first write). An app gets its own
    /// from `matte_app::App::local_storage`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self(Store {
            dir: dir.into(),
            cache: false,
        })
    }

    store_methods!();
}

/// Values an app can make again: the system may take any of them away at
/// any time, the least recently used first (decision 0031).
#[derive(Debug, Clone)]
pub struct CacheStorage(Store);

impl CacheStorage {
    /// The store in `dir` (made at the first write). An app gets its own
    /// from `matte_app::App::cache_storage`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self(Store {
            dir: dir.into(),
            cache: true,
        })
    }

    store_methods!();
}

// ----------------------------------------------------------------- usage --

/// What the files under `path` take on the disk (their blocks), in bytes:
/// 0 if it isn't there. Links aren't followed.
pub fn dir_size(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    let own = meta.blocks() * 512;
    if !meta.is_dir() {
        return own;
    }
    own + fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| dir_size(&e.path()))
        .sum::<u64>()
}

/// Remove everything inside `path`, keeping the folder itself (its
/// owner may be running, or about to). Nothing to do if it isn't there.
pub fn empty_dir(path: &Path) -> io::Result<()> {
    let rd = match fs::read_dir(path) {
        Ok(rd) => rd,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for e in rd {
        let e = e?;
        let r = if e.file_type()?.is_dir() {
            fs::remove_dir_all(e.path())
        } else {
            fs::remove_file(e.path())
        };
        match r {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ trim --

/// When the system empties caches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// Caches are emptied when the disk has less than this free (bytes)…
    pub min_free: u64,
    /// …until it has this much.
    pub target_free: u64,
    /// The most one app's cache may hold (bytes; 0: no limit).
    pub per_app: u64,
}

/// What a trim took away.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Trimmed {
    pub entries: usize,
    pub bytes: u64,
}

/// What can be freed on the filesystem `path` is on, in bytes.
pub fn free_bytes(path: &Path) -> io::Result<u64> {
    let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(st.f_bavail as u64 * st.f_frsize as u64)
}

/// Empty the caches under `root` (one folder per app) as `limits` say,
/// the disk having `free` bytes free: first each app's past its share,
/// then, if the disk is short, everyone's, until it isn't. The least
/// recently used go first. Writes an app left half-done long ago go too.
pub fn trim(root: &Path, free: u64, limits: &Limits) -> Trimmed {
    struct Entry {
        path: PathBuf,
        len: u64,
        used: SystemTime,
    }
    let mut done = Trimmed::default();
    let remove = |path: &Path, len: u64, done: &mut Trimmed| {
        if fs::remove_file(path).is_ok() {
            done.entries += 1;
            done.bytes += len;
        }
    };
    let now = SystemTime::now();
    let mut apps: Vec<Vec<Entry>> = Vec::new();
    for app in fs::read_dir(root).into_iter().flatten().flatten() {
        let mut entries = Vec::new();
        for e in fs::read_dir(app.path()).into_iter().flatten().flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let used = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            if is_partial(&e.file_name().to_string_lossy()) {
                if now.duration_since(used).is_ok_and(|d| d > STALE_WRITE) {
                    remove(&e.path(), meta.len(), &mut done);
                }
                continue;
            }
            entries.push(Entry {
                path: e.path(),
                len: meta.len(),
                used,
            });
        }
        entries.sort_by_key(|e| e.used);
        apps.push(entries);
    }
    // Each app within its share.
    if limits.per_app > 0 {
        for entries in &mut apps {
            let mut total: u64 = entries.iter().map(|e| e.len).sum();
            let mut keep = Vec::new();
            for e in entries.drain(..) {
                if total > limits.per_app {
                    total -= e.len;
                    remove(&e.path, e.len, &mut done);
                } else {
                    keep.push(e);
                }
            }
            *entries = keep;
        }
    }
    // The disk short: everyone's, the least recently used first.
    let freed = done.bytes;
    if free.saturating_add(freed) < limits.min_free {
        let mut all: Vec<Entry> = apps.into_iter().flatten().collect();
        all.sort_by_key(|e| e.used);
        for e in all {
            if free.saturating_add(done.bytes) >= limits.target_free {
                break;
            }
            remove(&e.path, e.len, &mut done);
        }
    }
    done
}

#[cfg(test)]
mod tests;
