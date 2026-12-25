//! The volumes devd lists, and what is on them: a video disc, an audio
//! CD, or neither. Also the demo discs of headless runs.

use crate::{cd, later, Content, Discs, Entry};
use std::path::PathBuf;
use std::time::Duration;
use matte_app::Tone;
use matte_disc::{Disc, Kind, Title};
use matte_ipc::{Connection, DevEvent, DevRequest, Volume, VolumeState};

/// devd's volumes, as they change, for as long as the app runs.
pub(super) fn follow_devd() {
    std::thread::Builder::new()
        .name("devd".into())
        .spawn(|| loop {
            if let Ok(mut c) = Connection::connect_wait("devd", None) {
                if c.send(&DevRequest::Subscribe).is_ok() {
                    while let Ok(Some(ev)) = c.recv::<DevEvent>() {
                        if let DevEvent::Volumes { volumes } = ev {
                            later(move |d| d.volumes_changed(volumes));
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        })
        .expect("spawn");
}

/// What the audio CD in `device` is, and what is known of it already.
fn read_cd(device: &std::path::Path, data: &std::path::Path) -> Content {
    match cd::Cd::read(device) {
        Ok(mut cd) => {
            cd.found =
                matte_lookup::disc::Lookup::new(data, &matte_lookup::info_allowed).kept(&cd.toc);
            cd.asking = cd.found.is_none() && matte_lookup::info_allowed();
            Content::Music(cd)
        }
        Err(e) => {
            log::warn!("{}: {e}", device.display());
            Content::Failed(e)
        }
    }
}

/// What the volume at `root` holds: whether it is a video disc, and what
/// is on it. Slow on a real drive: off the UI thread.
fn read(root: &std::path::Path) -> Content {
    let Some(kind) = matte_disc::detect(root) else {
        return Content::NotVideo;
    };
    match Disc::open(root, kind) {
        Ok(disc) => Content::Video(disc),
        Err(e) => {
            log::warn!("{}: {e}", root.display());
            Content::Failed(e)
        }
    }
}

/// Ask devd to eject the disc in volume `id`. The volume list follows; the
/// shell says if it can't.
pub(super) fn eject(id: String) {
    if matte_app::headless() {
        return;
    }
    std::thread::Builder::new()
        .name("eject".into())
        .spawn(move || {
            let r = Connection::connect("devd").and_then(|mut c| {
                c.send(&DevRequest::Eject { id: id.clone() })?;
                c.recv::<DevEvent>()
            });
            match r {
                Ok(Some(DevEvent::Ejected { error: None, .. })) => log::info!("{id} ejected"),
                Ok(Some(DevEvent::Ejected { error: Some(e), .. })) => log::warn!("{id}: {e}"),
                Ok(_) => {}
                Err(e) => {
                    log::warn!("devd: {e}");
                    later(|d| d.app.flash(tr!("The disc can't be ejected now"), Tone::Warning));
                }
            }
        })
        .expect("spawn");
}

impl Discs {
    pub(super) fn volumes_changed(&mut self, volumes: Vec<Volume>) {
        self.volumes_known = true;
        let focused = self.entry().map(|e| e.volume.id.clone());
        let mut entries = Vec::new();
        for v in volumes {
            let (root, music) = match &v.state {
                VolumeState::Mounted { path, .. } => (PathBuf::from(path), false),
                VolumeState::AudioCd { device } => (PathBuf::from(device), true),
                // A disc devd couldn't mount: said in Files.
                _ => continue,
            };
            // The same disc as before keeps what was read of it.
            if let Some(old) = self.entries.iter().find(|e| {
                e.volume.id == v.id
                    && e.root == root
                    && e.volume.label == v.label
                    && e.volume.size_bytes == v.size_bytes
            }) {
                entries.push(Entry {
                    volume: v,
                    ..old.clone()
                });
                continue;
            }
            if matte_app::headless() {
                // Screenshots don't wait for a thread.
                let content = read(&root);
                if v.optical || !matches!(content, Content::NotVideo) {
                    entries.push(Entry {
                        volume: v,
                        root,
                        content,
                    });
                }
                continue;
            }
            entries.push(Entry {
                volume: v.clone(),
                root: root.clone(),
                content: Content::Reading,
            });
            let id = v.id;
            let data = self.app.data_dir().to_path_buf();
            std::thread::Builder::new()
                .name("disc".into())
                .spawn(move || {
                    if !music {
                        let content = read(&root);
                        return later(move |d| d.read_done(&id, &root, content));
                    }
                    let content = read_cd(&root, &data);
                    let ask = match &content {
                        Content::Music(cd) if cd.asking => Some(cd.toc.clone()),
                        _ => None,
                    };
                    let (i, r) = (id.clone(), root.clone());
                    later(move |d| d.read_done(&i, &r, content));
                    // Listed already: its names come when they come.
                    if let Some(toc) = ask {
                        let found =
                            matte_lookup::disc::Lookup::new(&data, &matte_lookup::info_allowed)
                                .ask(&toc)
                                .unwrap_or_else(|e| {
                                    log::info!("the CD wasn't found online: {e}");
                                    None
                                });
                        later(move |d| d.found(&id, &toc, found));
                    }
                })
                .expect("spawn");
        }
        self.entries = entries;
        // Keep focus on the same disc when others come and go.
        match focused.and_then(|id| self.entries.iter().position(|e| e.volume.id == id)) {
            Some(i) => self.disc = i,
            None => {
                self.disc = 0;
                self.in_list = false;
                self.row = 0;
            }
        }
        self.clamp();
        self.show_wanted();
    }

    /// Focus the disc an intent asked for: its first row, once it is read.
    pub(super) fn show_wanted(&mut self) {
        let Some(root) = self.wanted.clone() else {
            return;
        };
        let Some(i) = self.entries.iter().position(|e| e.root == root) else {
            // Not known to be gone before devd's first list.
            if self.volumes_known {
                self.wanted = None;
                self.app
                    .flash(tr!("This disc isn't in the drive any more"), Tone::Info);
            }
            return;
        };
        self.disc = i;
        self.row = 0;
        if !matches!(self.entries[i].content, Content::Reading) {
            self.wanted = None;
            self.in_list = true;
            self.clamp();
        }
    }

    /// What is on volume `id` (mounted at `root`) has been read.
    fn read_done(&mut self, id: &str, root: &std::path::Path, content: Content) {
        let Some(i) = self
            .entries
            .iter()
            .position(|e| e.volume.id == id && e.root == root)
        else {
            return; // gone meanwhile
        };
        // A USB drive is listed only if it holds a copy of a disc.
        if matches!(content, Content::NotVideo) && !self.entries[i].volume.optical {
            self.entries.remove(i);
            if self.disc > i {
                self.disc -= 1;
            }
        } else {
            self.entries[i].content = content;
        }
        self.clamp();
        self.show_wanted();
    }

    /// What was found online of the CD in volume `id`, if it is still the
    /// one with these tracks.
    fn found(&mut self, id: &str, toc: &matte_cdda::Toc, found: Option<matte_lookup::disc::Found>) {
        for e in self.entries.iter_mut().filter(|e| e.volume.id == id) {
            if let Content::Music(cd) = &mut e.content {
                if cd.toc == *toc {
                    cd.asking = false;
                    cd.found = found;
                    return;
                }
            }
        }
    }

    /// An audio CD, without reading one: for screenshots and tests.
    pub(super) fn demo_cd(&mut self) {
        self.entries.push(Entry {
            volume: Volume {
                id: "sr0".into(),
                label: None,
                fstype: "cdda".into(),
                format: tr!("Audio CD"),
                size_bytes: 115_000_000,
                state: VolumeState::AudioCd {
                    device: "/dev/sr0".into(),
                },
                optical: true,
                disc: true,
            },
            root: "/dev/sr0".into(),
            content: Content::Music(cd::Cd::demo()),
        });
        self.clamp();
    }

    /// A Blu-ray, without reading one: for screenshots and tests.
    pub(super) fn demo(&mut self) {
        let t = |id, minutes: u64, chapters: u64| Title {
            id,
            duration_ms: minutes * 60_000,
            chapters_ms: (0..chapters)
                .map(|c| c * minutes * 60_000 / chapters)
                .collect(),
            angles: 1,
            streams: Vec::new(),
            palette: None,
        };
        self.entries.push(Entry {
            volume: Volume {
                id: "sr0".into(),
                label: Some("COPPER_COAST".into()),
                fstype: "udf".into(),
                format: "UDF".into(),
                size_bytes: 25_000_000_000,
                state: VolumeState::Mounted {
                    path: "/run/media/sr0".into(),
                    read_only: true,
                    free_bytes: 0,
                },
                optical: true,
                disc: true,
            },
            root: "/run/media/sr0".into(),
            content: Content::Video(Disc {
                kind: Kind::Bluray,
                name: Some(tr!("Copper Coast")),
                encrypted: false,
                titles: vec![t(800, 112, 24), t(1, 3, 1), t(2, 24, 4)],
                main: Some(0),
            }),
        });
        self.clamp();
    }
}
