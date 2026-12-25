//! What the system does whatever app is open: news about devices and
//! networks (toasts), the audio output list of Quick settings, trying a
//! new resolution or refresh rate with "Keep this?", and the system API
//! system apps use (decision 0022).
//!
//! The mode and the system API are modules of their own.

use super::*;
use matte_ipc::app::{
    DisplayInfo, InputDeviceInfo, PowerAction, SystemEvent, SystemRequest, WireMode,
};
use matte_settings::{batteries, outputs};

mod api;
mod modes;

/// One output in Quick settings' list.
#[derive(Debug, Clone)]
pub(super) struct AudioOption {
    pub(super) label: String,
    /// Why it can't be chosen; shown instead of the description.
    pub(super) unavailable: Option<String>,
    /// `None`: Auto; else an index in `outputs::device_list`.
    pub(super) device: Option<usize>,
}

pub(super) struct AudioPage {
    pub(super) options: Vec<AudioOption>,
    /// The option in effect.
    pub(super) current: usize,
}

impl AudioPage {
    pub(super) fn enabled(&self) -> Vec<bool> {
        self.options
            .iter()
            .map(|o| o.unavailable.is_none())
            .collect()
    }

    pub(super) fn rows(&self) -> Vec<ChoiceRow> {
        self.options
            .iter()
            .enumerate()
            .map(|(i, o)| ChoiceRow {
                label: o.label.as_str().into(),
                description: o.unavailable.as_deref().unwrap_or("").into(),
                available: o.unavailable.is_none(),
                selected: i == self.current,
            })
            .collect()
    }
}

fn battery_icon(kind: BtDeviceKind) -> &'static str {
    match kind {
        BtDeviceKind::Controller => "gamepad",
        BtDeviceKind::Headphones => "headphones",
        BtDeviceKind::Speaker => "volume",
        BtDeviceKind::Keyboard => "keyboard",
        BtDeviceKind::Mouse => "mouse",
        BtDeviceKind::Remote => "remote",
        _ => "battery",
    }
}

/// A resolution or refresh-rate change waiting for "Keep".
#[derive(Debug, Clone)]
pub(super) struct ModeConfirm {
    pub(super) previous: Mode,
    pub(super) new_mode: Mode,
    /// Settings to save if kept (None = Auto): resolution, refresh rate.
    pub(super) new_size: Option<(u32, u32)>,
    pub(super) new_hz: Option<f64>,
    pub(super) deadline: Instant,
    /// The app that asked, to tell it how it went.
    pub(super) app: Option<u64>,
}

/// How long "Keep this refresh rate?" waits before going back.
pub(super) const MODE_CONFIRM_SECS: u64 = 15;

/// A mode change in words: the rate alone when only it changes ("50 Hz"),
/// else the whole mode ("2160p 60 Hz").
pub(super) fn mode_change_label(from: Mode, to: Mode) -> String {
    if from.size() == to.size() {
        to.rate_label()
    } else {
        to.label()
    }
}

pub(super) fn wire(m: Mode) -> WireMode {
    WireMode {
        width: m.width,
        height: m.height,
        refresh: m.refresh,
    }
}

impl Shell {
    // ------------------------------------------------------ audio list ----

    /// Quick settings' audio outputs: Auto, then every device known.
    pub(super) fn audio_page(&self) -> AudioPage {
        let s = self.store.get();
        let list = outputs::device_list(s, self.audio.as_ref());
        // What Auto picks: audiod's choice when no device is preferred.
        let latest = self.audio.as_ref().and_then(|a| {
            if s.audio_output.is_none() {
                a.active.clone()
            } else {
                None
            }
        });
        let auto_name = latest.and_then(|id| list.iter().find(|d| d.0 == id).map(|d| d.1.clone()));
        let mut options = vec![AudioOption {
            label: match auto_name {
                Some(n) => tr!("Auto · {}", n),
                None => tr!("Auto"),
            },
            unavailable: None,
            device: None,
        }];
        for (i, (id, name, out)) in list.iter().enumerate() {
            // A Bluetooth device that isn't connected can still be chosen:
            // choosing it connects it.
            // Only why one can't be chosen is said here.
            let unavailable = match (out, outputs::bt_connectable(s, self.bt.as_ref(), id)) {
                (Some(_), _) | (None, Some(Ok(()))) => None,
                (None, Some(Err(why))) => Some(why),
                (None, None) => Some(tr!("Not connected. Plug it in to choose it.")),
            };
            options.push(AudioOption {
                label: name.clone(),
                unavailable,
                device: Some(i),
            });
        }
        let current = s
            .audio_output
            .as_ref()
            .and_then(|p| list.iter().position(|d| &d.0 == p))
            .map_or(0, |i| i + 1);
        AudioPage { options, current }
    }

    /// Make device `index` of the device list the audio output (`None`:
    /// Auto). A Bluetooth device that isn't connected is connected too:
    /// sound goes to it as soon as it is.
    pub(super) fn set_audio_output(&mut self, index: Option<usize>) -> std::io::Result<()> {
        let s = self.store.get();
        let list = outputs::device_list(s, self.audio.as_ref());
        // (id, name, connected)
        let dev = index.and_then(|i| {
            list.get(i)
                .map(|d| (d.0.clone(), d.1.clone(), d.2.is_some()))
        });
        if let Some((id, name, false)) = &dev {
            if let (Some(Ok(())), Some(address)) = (
                outputs::bt_connectable(s, self.bt.as_ref(), id),
                outputs::bt_address(id),
            ) {
                let address = address.to_string();
                self.bt_request(BtRequest::Connect { address });
                self.flash(tr!("Connecting to {}…", name), 1);
            }
        }
        let id = dev.map(|d| d.0);
        self.store.update(move |s| s.audio_output = id.clone())
    }

    /// A request to btd; only a refusal comes back here.
    pub(super) fn bt_request(&self, req: BtRequest) {
        self.request("btd", req, move |r| match r {
            // Already said for the viewer: btd keeps the technical reason
            // for error details (decision 0062).
            Ok(BtResponse::Error { message }) => Some((message, 2)),
            Err(e) => {
                log::warn!("btd unreachable: {e}");
                Some((
                    tr!("The Bluetooth service isn't responding. Try again."),
                    2,
                ))
            }
            _ => None,
        });
    }

    // ------------------------------------------------------------ news ----

    /// New status from netd: say when a link becomes usable, and what
    /// failed.
    pub(super) fn net_changed(&mut self, n: Option<NetStatus>) {
        let connected = |s: &Option<NetStatus>, name: &str| {
            s.as_ref().is_some_and(|n| {
                n.interfaces
                    .iter()
                    .any(|i| i.name == name && i.state == LinkState::Connected)
            })
        };
        if let Some(new) = &n {
            for i in &new.interfaces {
                if i.state == LinkState::Connected
                    && self.net.is_some()
                    && !connected(&self.net, &i.name)
                {
                    let what = match (&i.kind, new.wifi.as_ref().map(|w| &w.state)) {
                        (LinkKind::Wifi, Some(WifiState::Connected { ssid })) => ssid.clone(),
                        (LinkKind::Wifi, _) => "Wi-Fi".into(),
                        _ => "Ethernet".into(),
                    };
                    self.flash(tr!("Connected to {}", what), 0);
                }
            }
            // A failed attempt netd hasn't shown before.
            if let Some(e) = new.wifi.as_ref().and_then(|w| w.last_error.as_ref()) {
                if e.seq > self.wifi_error_seq {
                    self.wifi_error_seq = e.seq;
                    // Already said for the viewer ("Check the password."):
                    // netd keeps the technical reason for error details.
                    self.toast(format!("{}: {}", e.ssid, e.message), 2);
                }
            }
        }
        // The kill switch cut the internet off: said once, also over a film.
        let cut = |s: &Option<NetStatus>| {
            s.as_ref().and_then(|n| n.vpn.as_ref()).is_some_and(|v| {
                v.blocked == VpnBlocked::Internet && matches!(v.state, VpnState::Failed { .. })
            })
        };
        if cut(&n) && !cut(&self.net) {
            self.toast(
                tr!("The VPN isn't connected: its kill switch blocks the internet"),
                2,
            );
        }
        self.net = n;
    }

    /// New status from btd: say what connected, what failed, and what code
    /// to type.
    pub(super) fn bt_changed(&mut self, new: Option<BtStatus>) {
        let mut toasts = Vec::new();
        if let (Some(old), Some(new)) = (&self.bt, &new) {
            for d in new.devices.iter().filter(|d| d.paired) {
                let was = old.devices.iter().find(|o| o.address == d.address);
                match (was.map(|o| o.connected), d.connected) {
                    // Kept: a device dropping out is worth finding later.
                    (Some(false) | None, true) => {
                        toasts.push((tr!("{} connected", d.name), 0, false))
                    }
                    (Some(true), false) => {
                        toasts.push((tr!("{} disconnected", d.name), 1, true))
                    }
                    _ => {}
                }
            }
            if let Some(p) = &new.prompt {
                if old.prompt.as_ref() != Some(p) {
                    toasts.push((
                        tr!("Type {} on {}, then press Enter", p.code, p.name),
                        1,
                        false,
                    ));
                }
            }
        }
        for (text, tone, keep) in toasts {
            if keep {
                self.toast(text, tone);
            } else {
                self.flash(text, tone);
            }
        }
        if let Some(e) = new.as_ref().and_then(|b| b.last_error.as_ref()) {
            if e.seq > self.bt_error_seq {
                // The first status after (re)connecting to btd: an old
                // failure, already shown or not worth showing now.
                if self.bt.is_some() {
                    // Already said for the viewer, as netd's Wi-Fi failures.
                    self.toast(format!("{}: {}", e.name, e.message), 2);
                }
                self.bt_error_seq = e.seq;
            }
        }
        let first = self.bt.is_none();
        self.bt = new;
        self.batteries_changed(first);
    }

    /// The connected devices that may have a battery, the emptiest first.
    fn all_batteries(&self) -> Vec<Battery> {
        batteries::merged(
            self.bt.as_ref(),
            self.batteries.as_deref().unwrap_or_default(),
        )
    }

    /// New levels from devd or btd: say the one of a device that just
    /// connected, and which should be charged. `first`: the service's
    /// first word, about devices that were already there.
    pub(super) fn batteries_changed(&mut self, first: bool) {
        let news = self.battery_watch.update(&self.all_batteries(), first);
        let warns = news
            .iter()
            .any(|n| matches!(n, batteries::News::Warning(_)));
        // One toast shows at a time: the emptiest last, and a level never
        // over a warning.
        for n in news.into_iter().rev() {
            match n {
                batteries::News::Level(text) if !warns => self.flash(text, 1),
                batteries::News::Level(_) => {}
                batteries::News::Warning(text) => {
                    log::info!("battery warning: {text}");
                    self.toast(text, 2)
                }
            }
        }
    }

    /// The emptiest device that isn't charging, by Home's clock, if it is low.
    pub(super) fn sync_low_battery(&self, ui: &AppWindow) {
        let low = self.all_batteries().into_iter().find(batteries::is_low);
        let (picture, level) = match low.as_ref().and_then(|b| Some((b.kind, b.level?))) {
            Some((kind, level)) => (icon(battery_icon(kind), ui), level.label().into()),
            None => Default::default(),
        };
        ui.set_battery_low_icon(picture);
        ui.set_battery_low_level(level);
    }

    /// New audio status: remember devices seen for the first time (they
    /// keep their settings while unplugged) and say when sound moves to
    /// another device.
    pub(super) fn audio_changed(&mut self, a: Option<AudioStatus>) {
        let before = self.audio.as_ref().and_then(|a| a.active.clone());
        self.audio = a;
        let Some(st) = self.audio.clone() else { return };
        let fresh: Vec<(String, String)> = st
            .outputs
            .iter()
            .filter(|o| {
                self.store
                    .get()
                    .audio_devices
                    .get(&o.id)
                    .is_none_or(|d| d.name != o.name)
            })
            .map(|o| (o.id.clone(), o.name.clone()))
            .collect();
        if !fresh.is_empty() {
            let r = self.store.update(move |s| {
                for (id, name) in &fresh {
                    let d = s.new_audio_device(name);
                    s.audio_devices.entry(id.clone()).or_insert(d).name = name.clone();
                }
            });
            if let Err(e) = r {
                log::warn!("couldn't remember audio devices: {e}");
            }
        }
        if before.is_some() && st.active != before {
            if let Some(o) = st
                .active
                .as_ref()
                .and_then(|id| st.outputs.iter().find(|o| &o.id == id))
            {
                let name = self.store.get().audio_name(&o.id, &o.name);
                self.flash(tr!("Sound on {}", name), 0);
            }
        }
    }

    /// Whether a disc going in opens (decision 0068): Home is in front with
    /// nothing open or playing over it, and an app takes it. Otherwise the
    /// viewer is only told.
    fn free_for_disc(&self, intent: &Intent) -> bool {
        let n = &self.nav;
        n.screen == Screen::Home
            && n.tab == Tab::Home
            && n.dialog.is_none()
            && !n.quick_open
            && !n.home_moving
            && !self.asleep
            && !self.apps_running()
            && !self.music_on()
            && self.player.state.is_none()
            && self.apps.registry.resolve(intent).is_some()
    }

    /// devd's drives: say which came and went (not those already there at
    /// boot).
    pub(super) fn volumes_changed(&mut self, volumes: Vec<Volume>) {
        let name = |v: &Volume| match &v.label {
            Some(l) => l.clone(),
            None if matches!(v.state, VolumeState::AudioCd { .. }) => "An audio CD".into(),
            None if v.optical => "A disc".into(),
            None => "A drive".into(),
        };
        let gone: Vec<Volume> = self
            .volumes
            .iter()
            .flatten()
            .filter(|o| !volumes.iter().any(|v| v.id == o.id))
            .cloned()
            .collect();
        for v in &gone {
            self.music_volume_gone(v);
        }
        if let Some(old) = &self.volumes {
            // One stick can carry several partitions: one toast for all.
            let names = |v: Vec<String>| match v.len() {
                1 => v[0].clone(),
                _ => tr!("{} and {}", v[..v.len() - 1].join(", "), v[v.len() - 1]),
            };
            let added: Vec<&Volume> = volumes
                .iter()
                .filter(|v| !old.iter().any(|o| o.id == v.id))
                .collect();
            let (ejected, removed): (Vec<&Volume>, Vec<&Volume>) = old
                .iter()
                .filter(|o| !volumes.iter().any(|v| v.id == o.id))
                .partition(|v| v.optical);
            let removed: Vec<String> = removed.into_iter().map(name).collect();
            let ejected: Vec<String> = ejected.into_iter().map(name).collect();
            let (ok, bad): (Vec<&Volume>, Vec<&Volume>) = added
                .into_iter()
                .partition(|v| v.state != VolumeState::Unsupported);
            // A disc is inserted, a drive connected.
            let (discs, ok): (Vec<&Volume>, Vec<&Volume>) = ok.into_iter().partition(|v| v.optical);
            let disc = discs.iter().find_map(|v| disc_intent(v));
            if let Some(intent) = disc.filter(|i| self.free_for_disc(i)) {
                // Someone is there.
                self.used();
                self.send_intent(intent);
            } else if !discs.is_empty() {
                self.flash(
                    tr!("{} inserted", names(discs.iter().map(|v| name(v)).collect())),
                    0,
                );
            }
            if !removed.is_empty() {
                let n = removed.len();
                self.flash(trn!("{0} was removed" | "{0} were removed" % n, names(removed)), 1);
            }
            if !ejected.is_empty() {
                let n = ejected.len();
                self.flash(trn!("{0} was ejected" | "{0} were ejected" % n, names(ejected)), 1);
            }
            if let Some(v) = bad.first() {
                let text = if v.optical {
                    tr!("{}: {} discs aren't supported", name(v), v.format)
                } else {
                    tr!("{}: {} drives aren't supported", name(v), v.format)
                };
                self.toast(text, 2);
            }
            if !ok.is_empty() {
                self.flash(
                    tr!("{} connected", names(ok.iter().map(|v| name(v)).collect())),
                    0,
                );
            }
        }
        self.volumes = Some(volumes);
    }
}

/// What opens the disc in `v`, if it plays as one.
fn disc_intent(v: &Volume) -> Option<Intent> {
    let root = match &v.state {
        VolumeState::Mounted { path, .. } if v.disc => path,
        VolumeState::AudioCd { device } => device,
        _ => return None,
    };
    Some(Intent::uri(matte_app::uri::disc_uri(std::path::Path::new(root))))
}
