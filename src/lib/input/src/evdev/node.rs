//! An event node: what its ioctls say (name, id, controls, what kind of
//! device it is), and the state kept for a keyboard (its modifiers) and
//! a gamepad (its stick and hat, as D-pad presses).

use super::codes::*;
use super::RawEvent;
use crate::{Bus, DeviceKind, KeyboardKey};
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::os::fd::AsRawFd;
use matte_ipc::Action;

const fn ioc_read(nr: u8, size: usize) -> libc::c_ulong {
    ((2 as libc::c_ulong) << 30)
        | ((size as libc::c_ulong) << 16)
        | ((b'E' as libc::c_ulong) << 8)
        | nr as libc::c_ulong
}

pub(super) fn device_name(f: &File) -> String {
    let mut buf = [0u8; 256];
    // EVIOCGNAME(len)
    let r = unsafe { libc::ioctl(f.as_raw_fd(), ioc_read(0x06, buf.len()), buf.as_mut_ptr()) };
    if r <= 0 {
        return "unknown".into();
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(r as usize);
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

/// EVIOCGID: how the device is attached and who made it (`struct
/// input_id`: bustype, vendor, product, version).
pub(super) fn device_id(f: &File) -> Option<[u16; 4]> {
    let mut id = [0u16; 4];
    let r = unsafe {
        libc::ioctl(
            f.as_raw_fd(),
            ioc_read(0x02, std::mem::size_of_val(&id)),
            id.as_mut_ptr(),
        )
    };
    (r >= 0).then_some(id)
}

/// A device's stable key (`InputDevice::key`).
pub fn device_key(bus: Bus, vendor: u16, product: u16, name: &str) -> String {
    let bus = match bus {
        Bus::Usb => "usb",
        Bus::Bluetooth => "bluetooth",
        Bus::BuiltIn => "built-in",
        Bus::Virtual => "virtual",
        Bus::Other => "other",
    };
    format!("{bus}:{vendor:04x}:{product:04x}:{name}")
}

pub(super) fn classify(
    has: impl Fn(u16) -> bool,
    has_hat: bool,
    remote: &HashMap<u16, Action>,
) -> Option<DeviceKind> {
    if [KEY_Q, KEY_A, KEY_Z, KEY_SPACE].into_iter().all(&has) {
        Some(DeviceKind::Keyboard)
    } else if has_hat
        || [
            BTN_SOUTH,
            BTN_TRIGGER,
            BTN_DPAD_UP,
            BTN_DPAD_DOWN,
            BTN_DPAD_LEFT,
            BTN_DPAD_RIGHT,
        ]
        .into_iter()
        .any(&has)
    {
        Some(DeviceKind::Gamepad)
    } else if remote.keys().any(|&code| code != KEY_POWER && has(code)) {
        Some(DeviceKind::Remote)
    } else {
        None
    }
}

pub(super) fn bits<const N: usize>(file: &File, nr: u8) -> std::io::Result<[u8; N]> {
    let mut bits = [0; N];
    let r = unsafe { libc::ioctl(file.as_raw_fd(), ioc_read(nr, N), bits.as_mut_ptr()) };
    if r < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(bits)
    }
}

pub(super) fn has_bit(bits: &[u8], code: u16) -> bool {
    bits[usize::from(code) / 8] & (1 << (code % 8)) != 0
}

pub(super) fn kind(f: &File, remote: &HashMap<u16, Action>) -> std::io::Result<Option<DeviceKind>> {
    // EVIOCGBIT(EV_KEY, len)
    let keys = bits::<{ KEY_MAX / 8 + 1 }>(f, 0x20 + EV_KEY as u8)?;
    let has_hat = abs_range(f, ABS_HAT0X).is_some() || abs_range(f, ABS_HAT0Y).is_some();
    Ok(classify(|code| has_bit(&keys, code), has_hat, remote))
}

#[derive(Default)]
pub(super) struct Modifiers {
    held: [bool; MODIFIER_KEYS.len()],
    pub(super) caps_lock: bool,
}

impl Modifiers {
    pub(super) fn key(&mut self, code: u16, pressed: bool) -> bool {
        if code == KEY_CAPSLOCK {
            self.caps_lock ^= pressed;
        } else if let Some(i) = MODIFIER_KEYS.iter().position(|&key| key == code) {
            self.held[i] = pressed;
        } else {
            return false;
        }
        true
    }

    pub(super) fn resync(&mut self, keys: Option<&[u8]>, caps_led: Option<bool>) {
        self.held = MODIFIER_KEYS.map(|code| keys.is_some_and(|bits| has_bit(bits, code)));
        self.caps_lock = caps_led.unwrap_or(self.caps_lock);
    }

    pub(super) fn stroke(&self, name: &'static str) -> KeyboardKey {
        let [left_shift, right_shift, left_ctrl, right_ctrl, left_alt, right_alt] = self.held;
        let ctrl = left_ctrl || right_ctrl;
        KeyboardKey {
            device: 0,
            name,
            shift: left_shift || right_shift,
            alt_gr: right_alt || ctrl && left_alt,
            ctrl,
            caps_lock: self.caps_lock,
        }
    }
}

pub(super) fn resync_keyboard(file: &File, keys: &mut Modifiers, caps_led: bool) {
    // EVIOCGKEY and EVIOCGLED. The lock state is ours on devices without
    // a writable Caps Lock LED.
    let held = bits::<{ KEY_MAX / 8 + 1 }>(file, 0x18).ok();
    let caps = caps_led
        .then(|| bits::<1>(file, 0x19).ok())
        .flatten()
        .map(|leds| has_bit(&leds, LED_CAPSL));
    keys.resync(held.as_ref().map(|bits| bits.as_slice()), caps);
}

pub(super) fn set_caps_led(mut file: &File, enabled: bool) -> std::io::Result<()> {
    let events = [
        RawEvent {
            kind: EV_LED,
            code: LED_CAPSL,
            value: i32::from(enabled),
            ..Default::default()
        },
        RawEvent {
            kind: EV_SYN,
            code: SYN_REPORT,
            ..Default::default()
        },
    ];
    let bytes = unsafe {
        std::slice::from_raw_parts(events.as_ptr().cast::<u8>(), std::mem::size_of_val(&events))
    };
    file.write_all(bytes)
}

/// An axis' range (EVIOCGABS), or None if the device has no such axis.
pub(super) fn abs_range(f: &File, axis: u16) -> Option<(i32, i32)> {
    // struct input_absinfo: value, minimum, maximum, fuzz, flat, resolution.
    let mut info = [0i32; 6];
    let r = unsafe {
        libc::ioctl(
            f.as_raw_fd(),
            ioc_read(0x40 + axis as u8, std::mem::size_of_val(&info)),
            info.as_mut_ptr(),
        )
    };
    (r >= 0 && info[2] > info[1]).then_some((info[1], info[2]))
}

/// A controller's analog stick and hat, turned into D-pad presses: one
/// direction per axis at a time, like the buttons.
#[derive(Debug, Default)]
pub(super) struct Pad {
    /// Left stick ranges (X, Y).
    pub(super) stick: [Option<(i32, i32)>; 2],
    /// Current direction per axis (-1, 0, 1): stick X, stick Y, hat X, hat Y.
    pub(super) dir: [i8; 4],
}

impl Pad {
    /// The D-pad key events (code, pressed) for one absolute-axis event.
    pub(super) fn axis(&mut self, code: u16, value: i32) -> Vec<(u16, i32)> {
        let (slot, new) = match code {
            ABS_X | ABS_Y => {
                let i = (code - ABS_X) as usize;
                let Some((min, max)) = self.stick[i] else {
                    return vec![];
                };
                // -1..1 from the centre. Pressed past 60%, released under
                // 30%: a stick resting near the threshold doesn't chatter.
                let v = (2.0 * (i64::from(value) - i64::from(min)) as f32
                    / (i64::from(max) - i64::from(min)) as f32)
                    - 1.0;
                let old = self.dir[i];
                let new = if v > 0.6 {
                    1
                } else if v < -0.6 {
                    -1
                } else if v.abs() < 0.3 {
                    0
                } else {
                    old
                };
                (i, new)
            }
            ABS_HAT0X | ABS_HAT0Y => (2 + (code - ABS_HAT0X) as usize, value.signum() as i8),
            _ => return vec![],
        };
        let old = std::mem::replace(&mut self.dir[slot], new);
        if old == new {
            return vec![];
        }
        let key = |d: i8| match (slot % 2, d) {
            (0, -1) => BTN_DPAD_LEFT,
            (0, _) => BTN_DPAD_RIGHT,
            (_, -1) => BTN_DPAD_UP,
            _ => BTN_DPAD_DOWN,
        };
        let mut out = Vec::new();
        if old != 0 {
            out.push((key(old), 0));
        }
        if new != 0 {
            out.push((key(new), 1));
        }
        out
    }
}
