//! Installed apps on disk (decision 0038): install, update, roll back,
//! remove, clear data, and the checks before a launch.
//!
//! ```text
//! <root>/db.json
//! <root>/apps/<id>/current -> versions/<version>
//! <root>/apps/<id>/versions/<version>/{oci-manifest.json, cosign-signature.json,
//!                                       manifest.json, payload.erofs}
//! <root>/apps/<id>/{data,cache}/
//! <root>/tmp/
//! ```
//!
//! Crash safety: a version is complete in `tmp/` before it is renamed
//! into `versions/`; `current` is swapped with a rename; `db.json` is
//! written last, and [`Store::open`] makes the database agree with the
//! disk again (the disk wins).

use crate::db::{self, AppRecord, Db, VersionRecord};
use crate::head;
use crate::{fsx, unpack, Error};
use std::path::{Path, PathBuf};
use matte_app_manifest as am;
use matte_app_trust::{self as trust, PublicKey, SignatureArtifact};

mod install;

pub const OCI_MANIFEST: &str = "oci-manifest.json";
pub const SIGNATURE: &str = "cosign-signature.json";
pub const MANIFEST: &str = "manifest.json";
pub const PAYLOAD: &str = "payload.erofs";
/// The icon and banner layers, as they came (PNGs), when the artifact has
/// them.
pub const ICON: &str = "icon.png";
pub const BANNER: &str = "banner.png";

/// Turns a downloaded payload blob into an erofs image.
pub trait Converter {
    fn convert(&self, blob: &Path, image: &Path) -> Result<unpack::Stats, Error>;
}

/// The checked tar piped into `mkfs.erofs --tar=f`, in this process.
/// appd runs it inside its unpack worker (decision 0038).
pub struct MkfsErofs {
    pub mkfs: PathBuf,
    pub limits: unpack::Limits,
}

impl Converter for MkfsErofs {
    fn convert(&self, blob: &Path, image: &Path) -> Result<unpack::Stats, Error> {
        use std::process::{Command, Stdio};
        let mut child = Command::new(&self.mkfs)
            .args(["--tar=f", "-T0", "--all-root", "--quiet"])
            .arg(image)
            .arg("/proc/self/fd/0")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::Io(format!("{}: {e}", self.mkfs.display())))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::Io("no stdin".into()))?;
        let blob = std::io::BufReader::new(std::fs::File::open(blob)?);
        let r = unpack::convert(blob, std::io::BufWriter::new(stdin), self.limits);
        let out = child.wait_with_output()?;
        let stats = r?;
        if !out.status.success() {
            return Err(Error::Payload(format!(
                "mkfs.erofs: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        Ok(stats)
    }
}

#[derive(Debug, Clone)]
pub struct Policy {
    /// Refuse to install or launch without fs-verity (the box: true).
    pub require_verity: bool,
    /// chown data/cache to the app's uid, project quotas (root only).
    pub as_root: bool,
    /// Limits of data/ and cache/, in bytes (decision 0038's defaults).
    pub data_quota: u64,
    pub cache_quota: u64,
    /// Ids no installed app can take (system apps).
    pub reserved_ids: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            require_verity: true,
            as_root: true,
            data_quota: 512 * 1024 * 1024,
            cache_quota: 1024 * 1024 * 1024,
            reserved_ids: Vec::new(),
        }
    }
}

pub struct Store {
    root: PathBuf,
    pub db: Db,
    pub policy: Policy,
}

/// What a launch needs, checked.
#[derive(Debug, Clone)]
pub struct Launchable {
    pub id: String,
    pub version: String,
    pub manifest: am::Manifest,
    pub image: PathBuf,
    /// The app's own host uid (1000 inside).
    pub uid: u32,
    /// The host uid of root inside its user namespace.
    pub root_uid: u32,
    pub data: PathBuf,
    pub cache: PathBuf,
    /// The version's first launch after an update: it must send Ready.
    pub unproven: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    New {
        id: String,
        version: String,
    },
    Updated {
        id: String,
        from: String,
        to: String,
    },
    /// That exact artifact is already the current version.
    Unchanged {
        id: String,
        version: String,
    },
}

fn sanitize(id: &str) -> Result<&str, Error> {
    // Ids go into paths: only what the manifest rules allow.
    if am::valid_id(id) {
        Ok(id)
    } else {
        Err(Error::State(format!("{id:?} isn't an app id")))
    }
}

impl Store {
    /// Open (or create) the store at `root`, and make the database agree
    /// with the disk after a crash.
    pub fn open(root: &Path, policy: Policy) -> Result<Store, Error> {
        std::fs::create_dir_all(root.join("apps"))?;
        let tmp = root.join("tmp");
        if tmp.exists() {
            std::fs::remove_dir_all(&tmp)?;
        }
        std::fs::create_dir_all(&tmp)?;
        let db = Db::load(&root.join("db.json"))?;
        let mut s = Store {
            root: root.to_path_buf(),
            db,
            policy,
        };
        s.reconcile()?;
        Ok(s)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn app_dir(&self, id: &str) -> PathBuf {
        self.root.join("apps").join(id)
    }

    fn version_dir(&self, id: &str, version: &str) -> PathBuf {
        self.app_dir(id).join("versions").join(version)
    }

    fn save(&self) -> Result<(), Error> {
        self.db.save(&self.root.join("db.json"))
    }

    /// The version `current` points to on disk.
    fn current_on_disk(&self, id: &str) -> Option<String> {
        let t = std::fs::read_link(self.app_dir(id).join("current")).ok()?;
        let v = t.strip_prefix("versions").ok()?.to_str()?.to_string();
        am::parse_version(&v).map(|_| v)
    }

    /// The disk wins: a `current` the database doesn't know (a crash after
    /// the swap) is adopted; versions nobody points to are deleted; an app
    /// folder with no `current` is a crashed first install, deleted.
    fn reconcile(&mut self) -> Result<(), Error> {
        let mut changed = false;
        let dirs: Vec<String> = std::fs::read_dir(self.root.join("apps"))?
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        for id in dirs {
            if !am::valid_id(&id) {
                continue;
            }
            changed |= self.reconcile_app(&id)?;
        }
        // Apps the database has and the disk doesn't.
        let gone: Vec<String> = self
            .db
            .apps
            .keys()
            .filter(|id| !self.app_dir(id).exists())
            .cloned()
            .collect();
        for id in gone {
            self.db.apps.remove(&id);
            changed = true;
        }
        if changed {
            self.save()?;
        }
        Ok(())
    }

    /// [`Store::reconcile`] for one app folder; true: the database changed.
    fn reconcile_app(&mut self, id: &str) -> Result<bool, Error> {
        let mut changed = false;
        let Some(cur) = self.current_on_disk(id) else {
            log::warn!("{id}: no current version, removing what was left");
            std::fs::remove_dir_all(self.app_dir(id))?;
            if self.db.apps.remove(id).is_some() {
                changed = true;
            }
            return Ok(changed);
        };
        let known = self
            .db
            .apps
            .get(id)
            .is_some_and(|a| a.versions.contains_key(&cur));
        if !known {
            log::warn!("{id}: adopting {cur}, installed before a crash");
            let vdir = self.version_dir(id, &cur);
            let oci = std::fs::read(vdir.join(OCI_MANIFEST))?;
            let verity = fsx::measure_verity(&vdir.join(PAYLOAD)).ok();
            let rec = self.db.apps.entry(id.to_string()).or_insert_with(|| AppRecord {
                source: String::new(),
                repository: None,
                installed_by: None,
                versions: Default::default(),
                current: cur.clone(),
                previous: None,
                unproven: true,
            });
            rec.versions.insert(
                cur.clone(),
                VersionRecord {
                    digest: trust::digest(&oci),
                    verity,
                    installed_at: db::now(),
                },
            );
            if rec.current != cur {
                rec.previous = Some(rec.current.clone());
                rec.current = cur.clone();
                rec.unproven = true;
            }
            changed = true;
        }
        let vroot = self.app_dir(id).join("versions");
        let rec = self
            .db
            .apps
            .get_mut(id)
            .ok_or_else(|| Error::Io("lost".into()))?;
        if rec.current != cur {
            rec.current = cur.clone();
            changed = true;
        }
        // Versions on disk: keep current and previous only.
        let keep: Vec<String> = [Some(rec.current.clone()), rec.previous.clone()]
            .into_iter()
            .flatten()
            .collect();
        for e in std::fs::read_dir(&vroot)?.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !keep.contains(&name) {
                std::fs::remove_dir_all(e.path())?;
            }
        }
        let before = rec.versions.len();
        rec.versions.retain(|v, _| keep.contains(v));
        if let Some(p) = rec.previous.clone() {
            if !vroot.join(&p).exists() {
                rec.previous = None;
                rec.versions.remove(&p);
                changed = true;
            }
        }
        changed |= before != rec.versions.len();
        Ok(changed)
    }

    fn swap_current(&self, id: &str, version: &str) -> Result<(), Error> {
        let app = self.app_dir(id);
        let tmp = app.join(".current.new");
        let _ = std::fs::remove_file(&tmp);
        std::os::unix::fs::symlink(Path::new("versions").join(version), &tmp)?;
        std::fs::rename(&tmp, app.join("current"))?;
        db::sync_dir(&app)
    }

    /// Remember which repository's keys check this app from now on.
    pub fn set_repository(&mut self, id: &str, repository: &str) -> Result<(), Error> {
        if let Some(rec) = self.db.apps.get_mut(id) {
            if rec.repository.as_deref() != Some(repository) {
                rec.repository = Some(repository.to_string());
                self.save()?;
            }
        }
        Ok(())
    }

    /// The update passed its first launch: the version before it goes.
    pub fn mark_ready(&mut self, id: &str) -> Result<(), Error> {
        let Some(rec) = self.db.apps.get_mut(id) else {
            return Ok(());
        };
        if !rec.unproven {
            return Ok(());
        }
        rec.unproven = false;
        if let Some(p) = rec.previous.take() {
            rec.versions.remove(&p);
            let dir = self.root.join("apps").join(id).join("versions").join(&p);
            self.save()?;
            let _ = std::fs::remove_dir_all(dir);
            return Ok(());
        }
        self.save()
    }

    /// Go back to the version before the current one, deleting the
    /// current. Returns the version now current.
    pub fn rollback(&mut self, id: &str) -> Result<String, Error> {
        let id = sanitize(id)?;
        let rec = self
            .db
            .apps
            .get(id)
            .ok_or_else(|| Error::State(format!("{id} isn't installed")))?;
        let to = rec
            .previous
            .clone()
            .ok_or_else(|| Error::State(format!("{id} has no version to go back to")))?;
        let bad = rec.current.clone();
        self.swap_current(id, &to)?;
        let rec = self
            .db
            .apps
            .get_mut(id)
            .ok_or_else(|| Error::Io("lost".into()))?;
        rec.versions.remove(&bad);
        rec.current = to.clone();
        rec.previous = None;
        rec.unproven = false;
        self.save()?;
        let _ = std::fs::remove_dir_all(self.version_dir(id, &bad));
        Ok(to)
    }

    pub fn remove(&mut self, id: &str) -> Result<(), Error> {
        let id = sanitize(id)?;
        if !self.db.apps.contains_key(id) && !self.app_dir(id).exists() {
            return Err(Error::State(format!("{id} isn't installed")));
        }
        // Out of the way in one rename, then deleted: a crash leaves it in
        // tmp/, emptied at the next start.
        let dir = self.app_dir(id);
        if dir.exists() {
            let gone = self.root.join("tmp").join(format!("removed-{id}"));
            std::fs::rename(&dir, &gone)?;
            db::sync_dir(&self.root.join("apps"))?;
            std::fs::remove_dir_all(&gone)?;
        }
        self.db.apps.remove(id);
        self.save()
    }

    pub fn clear_data(&mut self, id: &str) -> Result<(), Error> {
        let id = sanitize(id)?;
        if !self.db.apps.contains_key(id) {
            return Err(Error::State(format!("{id} isn't installed")));
        }
        for name in ["data", "cache"] {
            let d = self.app_dir(id).join(name);
            for e in std::fs::read_dir(&d)? {
                let p = e?.path();
                if p.is_dir() && !p.is_symlink() {
                    std::fs::remove_dir_all(&p)?;
                } else {
                    std::fs::remove_file(&p)?;
                }
            }
        }
        Ok(())
    }

    /// Everything a launch needs, checked again: the signature with today's
    /// keys (a revoked key stops the app), the payload's fs-verity digest.
    pub fn prepare_launch(
        &mut self,
        id: &str,
        keys: &dyn Fn(&str) -> Result<Vec<PublicKey>, trust::Error>,
    ) -> Result<Launchable, Error> {
        let id = sanitize(id)?.to_string();
        let rec = self
            .db
            .apps
            .get(&id)
            .cloned()
            .ok_or_else(|| Error::State(format!("{id} isn't installed")))?;
        let version = rec.current.clone();
        let vrec = rec
            .versions
            .get(&version)
            .ok_or_else(|| Error::State(format!("{id} {version} is missing")))?;
        let vdir = self.version_dir(&id, &version);
        let oci = std::fs::read(vdir.join(OCI_MANIFEST))?;
        let config = std::fs::read(vdir.join(MANIFEST))?;
        let sig: SignatureArtifact = serde_json::from_slice(&std::fs::read(vdir.join(SIGNATURE))?)
            .map_err(|e| Error::Io(format!("{SIGNATURE}: {e}")))?;
        if !trust::digest_eq(&trust::digest(&oci), &vrec.digest) {
            return Err(Error::Artifact("the stored manifest was changed".into()));
        }
        let keys = keys(&id).map_err(Error::Trust)?;
        let (manifest, _) = head::recheck(&oci, &config, &sig, &keys)?;
        if manifest.id != id || manifest.version != version {
            return Err(Error::Artifact(
                "the stored manifest is another app's".into(),
            ));
        }
        let image = vdir.join(PAYLOAD);
        match (&vrec.verity, fsx::measure_verity(&image)) {
            (Some(want), Ok(got)) if trust::digest_eq(want, &got) => {}
            (Some(_), Ok(_)) => return Err(Error::Artifact("the payload was changed".into())),
            (Some(_), Err(e)) => {
                return Err(Error::Artifact(format!(
                    "the payload has lost fs-verity ({e})"
                )))
            }
            (None, _) if self.policy.require_verity => {
                return Err(Error::Artifact("the payload has no fs-verity".into()))
            }
            (None, _) => {}
        }
        let root_uid = *self
            .db
            .uids
            .get(&id)
            .ok_or_else(|| Error::State(format!("{id} has no uid")))?;
        Ok(Launchable {
            id: id.clone(),
            version,
            manifest,
            image,
            uid: root_uid + 1,
            root_uid,
            data: self.app_dir(&id).join("data"),
            cache: self.app_dir(&id).join("cache"),
            unproven: rec.unproven,
        })
    }
}
