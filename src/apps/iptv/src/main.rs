//! IPTV: the system app that makes channels of M3U playlists, with their
//! XMLTV guide, for Live TV. A channel provider (decision 0034): it
//! publishes its lineup and guide to the shell, which keeps them, shows
//! them in Home's Live tab and plays them.
//!
//! A playlist is an address (an IPTV service's, a tuner's: HDHomeRun,
//! tvheadend) or a file on a USB drive, copied in. Its guide is the one it
//! names (`url-tvg`), an address typed, or a file next to it on the drive.
//! They are fetched again when the shell asks (the Live tab is open and
//! they are half a day old), when the app opens and they are, and on Update
//! now.

#[macro_use]
extern crate matte_i18n;

slint::include_modules!();

mod input;
mod m3u;
mod playlists;
mod sources;
mod view;
mod xmltv;

use playlists::follow_devd;
use slint::{ComponentHandle, ModelRc, VecModel};
use sources::Source;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use matte_app::App;
use matte_ipc::{Volume, VolumeState};

/// Where the playlists are kept (local storage).
const KEY: &str = "playlists";

#[derive(Debug, Clone, PartialEq)]
enum RowAction {
    Update,
    Guide,
    Rename,
    Remove,
    AddAddress,
    /// A playlist found on a drive, by its index in `found`.
    AddFile(usize),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ask {
    Address,
    Guide(usize),
    Rename(usize),
}

struct Iptv {
    app: App,
    ui: slint::Weak<IptvWindow>,
    sources: Vec<Source>,
    /// Focus on the left: a playlist, or Add (after them).
    sel: usize,
    in_list: bool,
    row: usize,
    actions: Vec<RowAction>,
    /// Playlists on the drives mounted: (path, the drive's name).
    found: Vec<(PathBuf, String)>,
    /// A refresh runs; the shell's calls waiting for it.
    refreshing: bool,
    waiting: Vec<u32>,
    /// Another refresh is wanted once this one ends.
    again: bool,
    /// Remove was pressed once: OK again removes.
    confirm_remove: bool,
    asking: Option<(u32, Ask)>,
    m_nav: Rc<VecModel<NavEntry>>,
    m_rows: Rc<VecModel<SettingRow>>,
}

thread_local! {
    static IPTV: RefCell<Option<Iptv>> = const { RefCell::new(None) };
}

fn with(f: impl FnOnce(&mut Iptv)) {
    IPTV.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            f(s);
            s.sync();
        }
    });
}

fn later(f: impl FnOnce(&mut Iptv) + Send + 'static) {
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
    let ui = IptvWindow::new().expect("window");
    ui.set_reduce_motion(app.preferences().reduce_motion);
    let sources: Vec<Source> = app
        .local_storage()
        .get_json(KEY)
        .map_err(|e| log::warn!("playlists: {e}"))
        .ok()
        .flatten()
        .unwrap_or_default();
    let iptv = Iptv {
        app: app.clone(),
        ui: ui.as_weak(),
        sources,
        sel: 0,
        in_list: false,
        row: 0,
        actions: Vec::new(),
        found: Vec::new(),
        refreshing: false,
        waiting: Vec::new(),
        again: false,
        confirm_remove: false,
        asking: None,
        m_nav: Rc::new(VecModel::default()),
        m_rows: Rc::new(VecModel::default()),
    };
    ui.set_entries(ModelRc::from(iptv.m_nav.clone()));
    ui.set_rows(ModelRc::from(iptv.m_rows.clone()));
    IPTV.with(|s| *s.borrow_mut() = Some(iptv));
    with(|_| {});
    app.on_event(|e| with(|s| s.event(e)));
    if matte_app::headless() {
        // For screenshots and tests: `volume:LABEL=/dir`, a drive mounted
        // there; `add:<address>`, a playlist added as if typed.
        app.on_script_step(|step| {
            if let Some(spec) = step.strip_prefix("volume:") {
                let (label, dir) = spec.split_once('=').unwrap_or((spec, ""));
                let v = Volume {
                    id: "sda1".into(),
                    label: Some(label.into()),
                    fstype: "vfat".into(),
                    format: "FAT32".into(),
                    size_bytes: 0,
                    state: VolumeState::Mounted {
                        path: dir.into(),
                        read_only: true,
                        free_bytes: 0,
                    },
                    optical: false,
                    disc: false,
                };
                with(|s| s.volumes_changed(vec![v]));
                return true;
            }
            if let Some(url) = step.strip_prefix("add:") {
                let url = url.to_string();
                with(|s| s.add_address(url));
                return true;
            }
            false
        });
    } else {
        follow_devd();
    }
    ui.show().expect("show");
    if let Err(e) = app.run() {
        log::error!("{e}");
    }
}
