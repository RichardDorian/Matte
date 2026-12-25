//! CD/DVD/Blu-ray: plays audio CDs, DVD-Video and Blu-ray discs with the
//! system player. A system app (decisions 0022, 0033 and 0061).
//!
//! Discs come from devd, which mounts them like any drive: a disc in an
//! optical drive, or a copy of one (a `BDMV` or `VIDEO_TS` folder at the
//! root) on a USB drive. What is on a disc is read with `matte_disc`
//! (libbluray, libdvdread). No menus: Play plays the main title (the
//! film), the other titles are listed below it, and the player's Chapters
//! button has the disc's chapters. It has no icon on Home: a `disc:` URI opens
//! it on a disc (decision 0068), from Files or when one goes in. Where the viewer stopped in a title is
//! kept, per disc, and Play resumes there.
//!
//! An audio CD isn't mounted: its tracks are read from the drive (`cd`), and
//! named by the disc itself or, if the viewer wants it, looked up
//! (`matte-lookup`).

#[macro_use]
extern crate matte_i18n;

mod cd;
mod play;
mod view;
mod volumes;

slint::include_modules!();

use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use matte_app::App;
use matte_disc::{Disc, Kind, Title};
use matte_ipc::{Volume, VolumeState};
use volumes::follow_devd;

/// Titles shorter than this aren't listed (warnings, logos, menus' loops),
/// the main one aside.
const MIN_TITLE_MS: u64 = 10_000;
/// Resuming closer to either end than this starts over.
const RESUME_MARGIN_MS: u64 = 30_000;

/// What a volume holds, as far as this app is concerned.
#[derive(Debug, Clone)]
enum Content {
    /// Being looked at (a drive spins up first).
    Reading,
    Video(Disc),
    Music(cd::Cd),
    /// A data disc: no film on it.
    NotVideo,
    Failed(String),
}

#[derive(Debug, Clone)]
struct Entry {
    volume: Volume,
    /// Where it is mounted; an audio CD's drive.
    root: PathBuf,
    content: Content,
}

/// What a row does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum RowAction {
    Resume,
    PlayMain,
    /// A title, by its index in the disc's list.
    Play(usize),
    /// An audio CD from its nth track on.
    Track(usize),
    Eject,
}

struct Discs {
    app: App,
    ui: slint::Weak<DiscsWindow>,
    entries: Vec<Entry>,
    /// devd's first list has arrived.
    volumes_known: bool,
    /// Focus: the disc on the left, whether it is in its rows, which row.
    disc: usize,
    in_list: bool,
    row: usize,
    actions: Vec<RowAction>,
    /// The disc an intent asked for (its `Entry::root`), until it is listed
    /// and read, or the viewer moves.
    wanted: Option<PathBuf>,
    /// What is playing: its URI and where its position is kept.
    playing: Option<(String, String)>,
    m_discs: Rc<VecModel<NavEntry>>,
    m_rows: Rc<VecModel<SettingRow>>,
}

thread_local! {
    static DISCS: RefCell<Option<Discs>> = const { RefCell::new(None) };
}

fn with(f: impl FnOnce(&mut Discs)) {
    DISCS.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            f(s);
            s.sync();
        }
    });
}

/// Run `f` on the app's state from any thread (on the UI thread, later).
fn later(f: impl FnOnce(&mut Discs) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with(f));
}


fn main() {
    let app = match matte_app::start() {
        Ok(a) => a,
        Err(e) => {
            log::error!("{e}");
            std::process::exit(2);
        }
    };
    let ui = DiscsWindow::new().expect("window");
    ui.set_reduce_motion(app.preferences().reduce_motion);
    let m_discs = Rc::new(VecModel::default());
    let m_rows = Rc::new(VecModel::default());
    ui.set_discs(ModelRc::from(m_discs.clone()));
    ui.set_rows(ModelRc::from(m_rows.clone()));
    let discs = Discs {
        app: app.clone(),
        ui: ui.as_weak(),
        entries: Vec::new(),
        volumes_known: false,
        disc: 0,
        in_list: false,
        row: 0,
        actions: Vec::new(),
        wanted: None,
        playing: None,
        m_discs,
        m_rows,
    };
    DISCS.with(|s| *s.borrow_mut() = Some(discs));
    with(|_| {});
    app.on_event(|e| with(|d| d.event(e)));
    if matte_app::headless() {
        // For screenshots and tests: `volume:LABEL=/dir`, a disc mounted
        // there (read as on the box); `disc-demo`, a Blu-ray without
        // reading one.
        app.on_script_step(|step| {
            if step == "cd-demo" {
                with(|d| d.demo_cd());
                return true;
            }
            if step == "disc-demo" {
                with(|d| d.demo());
                return true;
            }
            let Some(spec) = step.strip_prefix("volume:") else {
                return false;
            };
            let (label, dir) = spec.split_once('=').unwrap_or((spec, ""));
            with(|d| {
                let mut volumes: Vec<Volume> = d.entries.iter().map(|e| e.volume.clone()).collect();
                volumes.push(Volume {
                    id: format!("sr{}", volumes.len()),
                    label: Some(label.into()),
                    fstype: "udf".into(),
                    format: "UDF".into(),
                    size_bytes: 25_000_000_000,
                    state: VolumeState::Mounted {
                        path: dir.into(),
                        read_only: true,
                        free_bytes: 0,
                    },
                    optical: true,
                    disc: true,
                });
                d.volumes_changed(volumes);
            });
            true
        });
    } else {
        follow_devd();
    }
    ui.show().expect("show");
    if let Err(e) = app.run() {
        log::error!("{e}");
    }
}

/// "1 h 04 min", "42 min", "8 s".
fn duration(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s} s"),
        60..=3599 => tr!("{} min", s / 60),
        _ => tr!("{} h {} min", s / 3600, format!("{:02}", s / 60 % 60)),
    }
}

/// "0:32", "1:02:05".
fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// A disc's label as a name: "COPPER_COAST" -> "Copper Coast".
fn pretty_label(label: &str) -> String {
    let spaced = label.replace('_', " ");
    if spaced.chars().any(|c| c.is_lowercase()) {
        return spaced.trim().to_string();
    }
    spaced
        .split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f
                    .to_uppercase()
                    .chain(c.flat_map(|c| c.to_lowercase()))
                    .collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

impl Entry {
    fn name(&self) -> String {
        if let Content::Video(Disc { name: Some(n), .. }) = &self.content {
            return n.clone();
        }
        if let Content::Music(cd) = &self.content {
            return cd.album().map_or_else(|| tr!("Audio CD"), str::to_string);
        }
        match &self.volume.label {
            Some(l) if matches!(self.volume.state, VolumeState::AudioCd { .. }) => l.clone(),
            None if matches!(self.volume.state, VolumeState::AudioCd { .. }) => "Audio CD".into(),
            Some(l) => pretty_label(l),
            None if self.volume.optical => tr!("Disc"),
            None => tr!("Drive"),
        }
    }

    /// Where the position in `title` is kept: the disc (its label, kind,
    /// the title and its length) rather than the drive it is in.
    fn resume_key(&self, kind: Kind, title: &Title) -> String {
        format!("resume:{}:{}:{}:{}", kind.scheme(), self.volume.label.as_deref().unwrap_or(""), title.id, title.duration_ms)
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_read_as_names() {
        assert_eq!(pretty_label("COPPER_COAST"), "Copper Coast");
        assert_eq!(pretty_label("Holidays 2024"), "Holidays 2024");
        assert_eq!(pretty_label("MATTE_TEST_FILM"), "Matte Test Film");
    }

    #[test]
    fn lengths_read_as_words() {
        assert_eq!(duration(8_000), "8 s");
        assert_eq!(duration(42 * 60_000), "42 min");
        assert_eq!(duration(64 * 60_000 + 5_000), "1 h 04 min");
        assert_eq!(clock(32_000), "0:32");
        assert_eq!(clock(3_725_000), "1:02:05");
    }
}
