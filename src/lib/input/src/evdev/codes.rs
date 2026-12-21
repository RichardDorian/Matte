//! Kernel event types and codes (linux/input-event-codes.h), and the
//! names keymaps call the keys by.

pub(super) const EV_SYN: u16 = 0x00;
pub(super) const SYN_REPORT: u16 = 0;
pub(super) const SYN_DROPPED: u16 = 3;
pub(super) const EV_KEY: u16 = 0x01;
pub(super) const EV_ABS: u16 = 0x03;
pub(super) const EV_LED: u16 = 0x11;
pub(super) const LED_CAPSL: u16 = 1;
pub(super) const KEY_Q: u16 = 16;
pub(super) const KEY_A: u16 = 30;
pub(super) const KEY_Z: u16 = 44;
pub(super) const KEY_SPACE: u16 = 57;
pub(super) const KEY_LEFTSHIFT: u16 = 42;
pub(super) const KEY_RIGHTSHIFT: u16 = 54;
pub(super) const KEY_CAPSLOCK: u16 = 58;
pub(super) const KEY_LEFTCTRL: u16 = 29;
pub(super) const KEY_RIGHTCTRL: u16 = 97;
pub(super) const KEY_LEFTALT: u16 = 56;
pub(super) const KEY_RIGHTALT: u16 = 100;
pub(super) const MODIFIER_KEYS: [u16; 6] = [
    KEY_LEFTSHIFT,
    KEY_RIGHTSHIFT,
    KEY_LEFTCTRL,
    KEY_RIGHTCTRL,
    KEY_LEFTALT,
    KEY_RIGHTALT,
];
pub(super) const KEY_POWER: u16 = 116;
pub(super) const BTN_TRIGGER: u16 = 0x120;
pub(super) const BTN_SOUTH: u16 = 0x130;
pub(super) const BTN_DPAD_UP: u16 = 0x220;
pub(super) const BTN_DPAD_DOWN: u16 = 0x221;
pub(super) const BTN_DPAD_LEFT: u16 = 0x222;
pub(super) const BTN_DPAD_RIGHT: u16 = 0x223;
pub(super) const KEY_MAX: usize = 0x2ff;
pub(super) const ABS_X: u16 = 0x00;
pub(super) const ABS_Y: u16 = 0x01;
pub(super) const ABS_HAT0X: u16 = 0x10;
pub(super) const ABS_HAT0Y: u16 = 0x11;

/// Names of the key codes our keymaps may refer to (linux/input-event-codes.h).
pub(super) const KEY_NAMES: &[(u16, &str)] = &[
    (1, "KEY_ESC"),
    (2, "KEY_1"),
    (3, "KEY_2"),
    (4, "KEY_3"),
    (5, "KEY_4"),
    (6, "KEY_5"),
    (7, "KEY_6"),
    (8, "KEY_7"),
    (9, "KEY_8"),
    (10, "KEY_9"),
    (11, "KEY_0"),
    (12, "KEY_MINUS"),
    (13, "KEY_EQUAL"),
    (16, "KEY_Q"),
    (17, "KEY_W"),
    (18, "KEY_E"),
    (19, "KEY_R"),
    (20, "KEY_T"),
    (21, "KEY_Y"),
    (22, "KEY_U"),
    (23, "KEY_I"),
    (24, "KEY_O"),
    (25, "KEY_P"),
    (26, "KEY_LEFTBRACE"),
    (27, "KEY_RIGHTBRACE"),
    (30, "KEY_A"),
    (31, "KEY_S"),
    (32, "KEY_D"),
    (33, "KEY_F"),
    (34, "KEY_G"),
    (35, "KEY_H"),
    (36, "KEY_J"),
    (37, "KEY_K"),
    (38, "KEY_L"),
    (39, "KEY_SEMICOLON"),
    (40, "KEY_APOSTROPHE"),
    (41, "KEY_GRAVE"),
    (42, "KEY_LEFTSHIFT"),
    (43, "KEY_BACKSLASH"),
    (44, "KEY_Z"),
    (45, "KEY_X"),
    (46, "KEY_C"),
    (47, "KEY_V"),
    (48, "KEY_B"),
    (49, "KEY_N"),
    (50, "KEY_M"),
    (51, "KEY_COMMA"),
    (52, "KEY_DOT"),
    (53, "KEY_SLASH"),
    (54, "KEY_RIGHTSHIFT"),
    (14, "KEY_BACKSPACE"),
    (28, "KEY_ENTER"),
    (57, "KEY_SPACE"),
    (86, "KEY_102ND"),
    (96, "KEY_KPENTER"),
    (102, "KEY_HOME"),
    (103, "KEY_UP"),
    (105, "KEY_LEFT"),
    (106, "KEY_RIGHT"),
    (108, "KEY_DOWN"),
    (113, "KEY_MUTE"),
    (114, "KEY_VOLUMEDOWN"),
    (115, "KEY_VOLUMEUP"),
    (116, "KEY_POWER"),
    (119, "KEY_PAUSE"),
    (127, "KEY_COMPOSE"),
    (128, "KEY_STOP"),
    (139, "KEY_MENU"),
    (158, "KEY_BACK"),
    (164, "KEY_PLAYPAUSE"),
    (168, "KEY_REWIND"),
    (172, "KEY_HOMEPAGE"),
    (207, "KEY_PLAY"),
    (208, "KEY_FASTFORWARD"),
    (0x160, "KEY_OK"),
    (0x166, "KEY_INFO"),
    (0x170, "KEY_LANGUAGE"),
    (0x172, "KEY_SUBTITLE"),
    (0x188, "KEY_AUDIO"),
    (0x161, "KEY_SELECT"),
    (104, "KEY_PAGEUP"),
    (109, "KEY_PAGEDOWN"),
    (0x16a, "KEY_PROGRAM"),
    (0x16d, "KEY_EPG"),
    (0x192, "KEY_CHANNELUP"),
    (0x193, "KEY_CHANNELDOWN"),
    // Game controllers. Positional names: SOUTH is the bottom face button
    // (A on Xbox, Cross on PlayStation). Generic HID joysticks number
    // their buttons from TRIGGER instead.
    (0x120, "BTN_TRIGGER"),
    (0x121, "BTN_THUMB"),
    (0x130, "BTN_SOUTH"),
    (0x131, "BTN_EAST"),
    (0x133, "BTN_NORTH"),
    (0x134, "BTN_WEST"),
    (0x136, "BTN_TL"),
    (0x137, "BTN_TR"),
    (0x13a, "BTN_SELECT"),
    (0x13b, "BTN_START"),
    (0x13c, "BTN_MODE"),
    (0x220, "BTN_DPAD_UP"),
    (0x221, "BTN_DPAD_DOWN"),
    (0x222, "BTN_DPAD_LEFT"),
    (0x223, "BTN_DPAD_RIGHT"),
];

pub fn key_name(code: u16) -> Option<&'static str> {
    KEY_NAMES.iter().find(|(c, _)| *c == code).map(|(_, n)| *n)
}
