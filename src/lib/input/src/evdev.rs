use crate::{Bus, DeviceKind, InputDevice, InputEvent, KeyboardKey, Repeater};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use matte_ipc::Action;
use matte_policy::Keymap;

mod codes;
mod node;

pub use codes::key_name;
use codes::*;
use node::{
    abs_range, bits, device_id, device_key, device_name, has_bit, kind, resync_keyboard,
    set_caps_led, Modifiers, Pad,
};

/// Resolve policy once at startup. Numeric entries can add any kernel
/// code and take precedence over a name for the same key.
fn evdev_actions(map: &Keymap) -> HashMap<u16, Action> {
    let mut actions: HashMap<_, _> = KEY_NAMES
        .iter()
        .filter_map(|&(code, name)| map.lookup(name).map(|action| (code, action)))
        .collect();
    actions.extend(map.keys.iter().filter_map(|(key, &action)| {
        let code: u16 = key.parse().ok()?;
        (usize::from(code) <= KEY_MAX).then_some((code, action))
    }));
    actions
}

/// `struct input_event` on 64-bit Linux.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawEvent {
    tv_sec: libc::c_long,
    tv_usec: libc::c_long,
    kind: u16,
    code: u16,
    value: i32,
}

struct Device {
    id: u64,
    path: PathBuf,
    info: InputDevice,
    file: File,
    pad: Option<Pad>,
    keyboard: Option<Modifiers>,
    caps_led: bool,
    /// The kernel dropped events (SYN_DROPPED): ignore the rest of that
    /// packet, up to the next SYN_REPORT.
    dropping: bool,
}

/// Without inotify (an odd development kernel), how often /dev/input is
/// read again for new devices. With it, it is read only when it changes
/// (a node made, removed, or its permissions set, which also covers a node
/// that couldn't be opened when it appeared).
const RESCAN_POLLING: Duration = Duration::from_secs(2);

/// inotify on the input directory: a new device is seen at once.
/// ATTRIB: devtmpfs creates the node, then its mode may change.
fn dir_watch(dir: &Path) -> Option<matte_watch::DirWatch> {
    let mask = matte_watch::IN_CREATE
        | matte_watch::IN_ATTRIB
        | matte_watch::IN_DELETE
        | matte_watch::IN_MOVED_TO;
    match matte_watch::DirWatch::new(dir, mask) {
        Ok(w) => Some(w),
        Err(e) => {
            log::warn!(
                "input: no inotify on {} ({e}); looking for devices every {RESCAN_POLLING:?}",
                dir.display()
            );
            None
        }
    }
}

/// Reads every remote, keyboard and game controller under a directory.
pub struct EvdevReader {
    dir: PathBuf,
    keymap: HashMap<u16, Action>,
    gamepad: HashMap<u16, Action>,
    devices: Vec<Device>,
    /// Nodes that aren't remotes, keyboards or controllers, with their
    /// inode: a node recreated for another device has a new one.
    ignored: Vec<(PathBuf, u64)>,
    repeater: Repeater,
    /// A release must match the control that started the repeat.
    repeat_from: Option<(u64, u16, u16)>, // device, event type, physical code
    next_id: u64,
    last_scan: Option<Instant>,
    watch: Option<matte_watch::DirWatch>,
    /// A device came or went since `take_devices_changed`.
    devices_changed: bool,
}

impl EvdevReader {
    pub fn new(dir: impl AsRef<Path>, keymap: Keymap, gamepad: Keymap) -> Self {
        let (delay, rate) = keymap
            .repeat
            .as_ref()
            .map(|r| (r.delay_ms, r.rate_hz))
            .unwrap_or((400, 8));
        Self {
            dir: dir.as_ref().into(),
            keymap: evdev_actions(&keymap),
            gamepad: evdev_actions(&gamepad),
            devices: Vec::new(),
            ignored: Vec::new(),
            repeater: Repeater::new(delay, rate),
            repeat_from: None,
            next_id: 0,
            last_scan: None,
            watch: dir_watch(dir.as_ref()),
            devices_changed: true,
        }
    }

    /// The devices in use, in the order they were found.
    pub fn devices(&self) -> Vec<InputDevice> {
        self.devices.iter().map(|d| d.info.clone()).collect()
    }

    /// The devices in use, if they changed since the last call.
    pub fn take_devices_changed(&mut self) -> Option<Vec<InputDevice>> {
        std::mem::take(&mut self.devices_changed).then(|| self.devices())
    }

    /// Pick up devices plugged in since the last scan. Cheap; called when
    /// inotify says the directory changed, and every so often anyway.
    fn rescan(&mut self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        use std::os::unix::fs::MetadataExt;
        let ino = |p: &Path| std::fs::metadata(p).map(|m| m.ino()).ok();
        // A node that went away (a mouse unplugged) frees its name: the
        // next device given it must be looked at, not skipped.
        self.ignored.retain(|(p, i)| ino(p) == Some(*i));
        for e in entries.flatten() {
            let path = e.path();
            let is_event = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("event"));
            if !is_event
                || self.devices.iter().any(|d| d.path == path)
                || self.ignored.iter().any(|(p, _)| *p == path)
            {
                continue;
            }
            let mut options = std::fs::OpenOptions::new();
            options.read(true).custom_flags_nonblock();
            let opened = options
                .write(true)
                .open(&path)
                .map(|file| (file, true))
                .or_else(|_| options.write(false).open(&path).map(|file| (file, false)));
            let (file, writable) = match opened {
                Ok(opened) => opened,
                Err(e) => {
                    log::debug!("input: cannot open {}: {e}", path.display());
                    continue;
                }
            };
            let name = device_name(&file);
            let kind = match kind(&file, &self.keymap) {
                Ok(kind) => kind,
                Err(e) => {
                    log::debug!("input: cannot read capabilities of {}: {e}", path.display());
                    None
                }
            };
            if let Some(kind) = kind {
                log::info!("input: using {} ({name}, {kind:?})", path.display());
                let pad = (kind == DeviceKind::Gamepad).then(|| Pad {
                    stick: [abs_range(&file, ABS_X), abs_range(&file, ABS_Y)],
                    ..Default::default()
                });
                let caps_led = kind == DeviceKind::Keyboard
                    && writable
                    && bits::<1>(&file, 0x20 + EV_LED as u8)
                        .is_ok_and(|leds| has_bit(&leds, LED_CAPSL));
                let keyboard = (kind == DeviceKind::Keyboard).then(|| {
                    let mut keys = Modifiers::default();
                    resync_keyboard(&file, &mut keys, caps_led);
                    keys
                });
                self.next_id += 1;
                let id = device_id(&file);
                let bus = id.map_or(Bus::Other, |i| Bus::from_bustype(i[0]));
                let (vendor, product) = id.map_or((0, 0), |i| (i[1], i[2]));
                let info = InputDevice {
                    key: device_key(bus, vendor, product, &name),
                    id: self.next_id,
                    name,
                    kind,
                    bus,
                };
                self.devices.push(Device {
                    id: self.next_id,
                    path,
                    info,
                    file,
                    pad,
                    keyboard,
                    caps_led,
                    dropping: false,
                });
                self.devices_changed = true;
            } else {
                log::debug!("input: ignoring {} ({name})", path.display());
                if let Ok(metadata) = file.metadata() {
                    self.ignored.push((path, metadata.ino()));
                }
            }
        }
    }

    /// Block until at least one event is available, then return the batch.
    pub fn next_events(&mut self) -> Vec<InputEvent> {
        loop {
            let now = Instant::now();
            // Watched: at start, then only on the watch's events.
            let every = if self.watch.is_some() {
                None
            } else {
                Some(RESCAN_POLLING)
            };
            let due = match (self.last_scan, every) {
                (None, _) => true,
                (Some(t), Some(every)) => now.duration_since(t) > every,
                (Some(_), None) => false,
            };
            if due {
                self.rescan();
                self.last_scan = Some(now);
            }
            let timeout = match (self.repeater.timeout(now), every) {
                (Some(r), Some(e)) => Some(r.min(e)),
                (r, e) => r.or(e),
            };
            let timeout_ms = timeout.map_or(-1, |t| t.as_millis().min(i32::MAX as u128) as i32);
            let mut fds: Vec<libc::pollfd> = self
                .devices
                .iter()
                .map(|d| libc::pollfd {
                    fd: d.file.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                })
                .collect();
            // The directory watch goes last.
            if let Some(w) = &self.watch {
                fds.push(libc::pollfd {
                    fd: w.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                });
            }
            unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout_ms) };

            let mut out = Vec::new();
            let mut dead = Vec::new();
            for (i, pfd) in fds.iter().take(self.devices.len()).enumerate() {
                if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                    dead.push(i);
                    continue;
                }
                if pfd.revents & libc::POLLIN == 0 {
                    continue;
                }
                let mut buf = [RawEvent::default(); 32];
                let bytes = unsafe {
                    std::slice::from_raw_parts_mut(
                        buf.as_mut_ptr() as *mut u8,
                        std::mem::size_of_val(&buf),
                    )
                };
                match (&self.devices[i].file).read(bytes) {
                    Ok(0) => dead.push(i),
                    Ok(n) => self.feed(
                        i,
                        &buf[..n / std::mem::size_of::<RawEvent>()],
                        Instant::now(),
                        &mut out,
                    ),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(_) => dead.push(i),
                }
            }
            for i in dead.into_iter().rev() {
                self.remove(i);
            }
            if self.watch.as_ref().is_some_and(|w| !w.drain().is_empty()) {
                self.rescan();
                self.last_scan = Some(Instant::now());
            }
            if let Some(action) = self.repeater.poll(Instant::now()) {
                out.push(InputEvent {
                    action: Some(action),
                    repeat: true,
                    ..Default::default()
                });
            }
            // An empty batch when only the devices changed: the caller
            // picks them up with `take_devices_changed`.
            if !out.is_empty() || self.devices_changed {
                return out;
            }
        }
    }

    /// Events read from device `i`.
    fn feed(&mut self, i: usize, events: &[RawEvent], now: Instant, out: &mut Vec<InputEvent>) {
        let id = self.devices[i].id;
        for ev in events {
            let dev = &mut self.devices[i];
            if ev.kind == EV_SYN && ev.code == SYN_DROPPED {
                // The kernel's buffer overflowed: releases may be lost.
                // Forget what this device holds; keys pressed from now on
                // count again after the next SYN_REPORT.
                log::debug!("input: {} dropped events", dev.path.display());
                dev.dropping = true;
                if let Some(pad) = &mut dev.pad {
                    pad.dir = [0; 4];
                }
                self.let_go(id);
                continue;
            }
            if dev.dropping {
                if ev.kind == EV_SYN && ev.code == SYN_REPORT {
                    dev.dropping = false;
                    if let Some(keys) = &mut dev.keyboard {
                        resync_keyboard(&dev.file, keys, dev.caps_led);
                    }
                }
                continue;
            }
            let source = (id, ev.kind, ev.code);
            let keys = match ev.kind {
                EV_ABS => dev
                    .pad
                    .as_mut()
                    .map_or_else(Vec::new, |pad| pad.axis(ev.code, ev.value)),
                EV_KEY if matches!(ev.value, 0 | 1) => vec![(ev.code, ev.value)],
                _ => continue, // kernel autorepeat is ignored
            };
            for (code, value) in keys {
                if value == 0 && self.repeat_from == Some(source) {
                    self.repeater.release_all();
                    self.repeat_from = None;
                }
                let keyboard = if let Some(modifiers) = &mut dev.keyboard {
                    if modifiers.key(code, value == 1) {
                        if code == KEY_CAPSLOCK && value == 1 && dev.caps_led {
                            if let Err(e) = set_caps_led(&dev.file, modifiers.caps_lock) {
                                log::debug!(
                                    "input: cannot set Caps Lock LED on {}: {e}",
                                    dev.path.display()
                                );
                                dev.caps_led = false;
                            }
                        }
                        continue;
                    }
                    key_name(code).map(|name| KeyboardKey {
                        device: id,
                        ..modifiers.stroke(name)
                    })
                } else {
                    None
                };
                let action = dev
                    .pad
                    .as_ref()
                    .and_then(|_| self.gamepad.get(&code))
                    .or_else(|| self.keymap.get(&code))
                    .copied();
                if value != 1 {
                    if value == 0 && matches!(action, Some(Action::Ok | Action::Home)) {
                        out.push(InputEvent {
                            action,
                            release: true,
                            ..Default::default()
                        });
                    }
                    continue;
                }
                if let Some(action) = action {
                    self.repeater.press(action, now);
                    self.repeat_from = action.repeats().then_some(source);
                }
                if action.is_some() || keyboard.is_some() {
                    out.push(InputEvent {
                        action,
                        keyboard,
                        erase: keyboard.is_some_and(|key| key.name == "KEY_BACKSPACE"),
                        submit: keyboard
                            .is_some_and(|key| matches!(key.name, "KEY_ENTER" | "KEY_KPENTER")),
                        ..Default::default()
                    });
                }
            }
        }
    }

    /// Device `i` went away (unplugged, or an error reading it).
    fn remove(&mut self, i: usize) {
        let d = self.devices.remove(i);
        log::info!("input: {} went away", d.path.display());
        self.devices_changed = true;
        self.let_go(d.id);
    }

    fn let_go(&mut self, id: u64) {
        if self.repeat_from.is_some_and(|(device, _, _)| device == id) {
            self.repeater.release_all();
            self.repeat_from = None;
        }
    }
}

trait NonBlock {
    fn custom_flags_nonblock(&mut self) -> &mut Self;
}

impl NonBlock for std::fs::OpenOptions {
    fn custom_flags_nonblock(&mut self) -> &mut Self {
        use std::os::unix::fs::OpenOptionsExt;
        self.custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
    }
}

#[cfg(test)]
mod tests;
