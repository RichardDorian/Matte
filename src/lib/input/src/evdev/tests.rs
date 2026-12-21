use super::node::classify;
use super::*;

#[test]
fn stick_and_hat_become_dpad_presses() {
    let mut pad = Pad {
        stick: [Some((-32768, 32767)), Some((-32768, 32767))],
        ..Default::default()
    };
    // Stick pushed right past 60%, wobbling, then back to the centre.
    assert_eq!(pad.axis(ABS_X, 25000), vec![(BTN_DPAD_RIGHT, 1)]);
    assert_eq!(pad.axis(ABS_X, 15000), vec![]); // between 30% and 60%: held
    assert_eq!(pad.axis(ABS_X, 2000), vec![(BTN_DPAD_RIGHT, 0)]);
    // Straight from right to left releases right first.
    pad.axis(ABS_X, 30000);
    assert_eq!(
        pad.axis(ABS_X, -30000),
        vec![(BTN_DPAD_RIGHT, 0), (BTN_DPAD_LEFT, 1)]
    );
    // Hat: -1 is up.
    assert_eq!(pad.axis(ABS_HAT0Y, -1), vec![(BTN_DPAD_UP, 1)]);
    assert_eq!(pad.axis(ABS_HAT0Y, 0), vec![(BTN_DPAD_UP, 0)]);
    // A controller without a stick ignores stick axes.
    assert_eq!(Pad::default().axis(ABS_Y, 30000), vec![]);
}

fn reader_with_two_keyboards() -> EvdevReader {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../policy/keymaps/evdev.toml");
    let mut r = EvdevReader::new(
        "/nonexistent",
        Keymap::load_from(&path).unwrap(),
        Keymap::load_from(&path.with_file_name("gamepad.toml")).unwrap(),
    );
    for id in [1, 2] {
        let file = File::open("/dev/null").unwrap();
        r.devices.push(Device {
            id,
            path: format!("/dev/input/event{id}").into(),
            info: InputDevice {
                key: format!("usb:0000:000{id}:Keyboard {id}"),
                id,
                name: format!("Keyboard {id}"),
                kind: DeviceKind::Keyboard,
                bus: Bus::Usb,
            },
            file,
            pad: None,
            keyboard: Some(Modifiers::default()),
            caps_led: false,
            dropping: false,
        });
    }
    r
}

fn key(code: u16, value: i32) -> RawEvent {
    RawEvent {
        kind: EV_KEY,
        code,
        value,
        ..Default::default()
    }
}

fn syn(code: u16) -> RawEvent {
    RawEvent {
        kind: EV_SYN,
        code,
        ..Default::default()
    }
}

#[test]
fn unplugging_a_held_key_stops_its_repeat() {
    let mut r = reader_with_two_keyboards();
    let mut out = vec![];
    r.feed(0, &[key(103, 1), syn(SYN_REPORT)], Instant::now(), &mut out);
    assert_eq!(out[0].action, Some(matte_ipc::Action::Up));
    assert!(
        r.repeater.timeout(Instant::now()).is_some(),
        "Up repeats while held"
    );
    // Another device going away changes nothing.
    r.remove(1);
    assert!(r.repeater.timeout(Instant::now()).is_some());
    // The keyboard holding Up is unplugged: no release will ever come.
    r.remove(0);
    assert_eq!(r.repeater.timeout(Instant::now()), None);
    assert_eq!(
        r.repeater.poll(Instant::now() + Duration::from_secs(5)),
        None
    );
}

#[test]
fn dropped_events_release_held_keys() {
    let mut r = reader_with_two_keyboards();
    let mut out = vec![];
    r.feed(0, &[key(103, 1), syn(SYN_REPORT)], Instant::now(), &mut out);
    // The release was among the events the kernel dropped.
    r.feed(
        0,
        &[syn(SYN_DROPPED), key(103, 1), syn(SYN_REPORT)],
        Instant::now(),
        &mut out,
    );
    assert_eq!(
        r.repeater.timeout(Instant::now()),
        None,
        "nothing repeats after SYN_DROPPED"
    );
    assert_eq!(out.len(), 1, "the rest of the dropped packet is ignored");
    // Keys count again after the SYN_REPORT.
    r.feed(
        0,
        &[key(103, 0), key(103, 1), syn(SYN_REPORT)],
        Instant::now(),
        &mut out,
    );
    assert_eq!(out.len(), 2);
    assert!(r.repeater.timeout(Instant::now()).is_some());
}

#[test]
fn ok_reports_its_release_other_keys_dont() {
    let mut r = reader_with_two_keyboards();
    let ok = *r
        .keymap
        .iter()
        .find(|(_, a)| **a == matte_ipc::Action::Ok)
        .expect("OK mapped")
        .0;
    let mut out = vec![];
    r.feed(
        0,
        &[key(ok, 1), syn(SYN_REPORT), key(ok, 0), syn(SYN_REPORT)],
        Instant::now(),
        &mut out,
    );
    let events: Vec<_> = out.iter().map(|e| (e.action, e.release)).collect();
    assert_eq!(
        events,
        [
            (Some(matte_ipc::Action::Ok), false),
            (Some(matte_ipc::Action::Ok), true)
        ]
    );
    out.clear();
    r.feed(
        0,
        &[key(103, 1), syn(SYN_REPORT), key(103, 0), syn(SYN_REPORT)],
        Instant::now(),
        &mut out,
    );
    assert_eq!(out.len(), 1, "Up: its press only");
}

#[test]
fn home_reports_its_release() {
    let mut r = reader_with_two_keyboards();
    let mut out = vec![];
    r.feed(
        0,
        &[key(102, 1), syn(SYN_REPORT), key(102, 0), syn(SYN_REPORT)],
        Instant::now(),
        &mut out,
    ); // KEY_HOME
    let events: Vec<_> = out.iter().map(|e| (e.action, e.release)).collect();
    assert_eq!(
        events,
        [
            (Some(matte_ipc::Action::Home), false),
            (Some(matte_ipc::Action::Home), true)
        ]
    );
}

#[test]
fn classifies_event_nodes_by_their_controls() {
    let r = reader_with_two_keyboards();
    let kind = |keys: &[u16], hat| classify(|code| keys.contains(&code), hat, &r.keymap);
    assert_eq!(
        kind(&[KEY_Q, KEY_A, KEY_Z, KEY_SPACE, 103, 28], false),
        Some(DeviceKind::Keyboard)
    );
    assert_eq!(kind(&[103, 0x160], false), Some(DeviceKind::Remote)); // KEY_OK, no Enter
    assert_eq!(kind(&[0x161], false), Some(DeviceKind::Remote)); // KEY_SELECT
    assert_eq!(kind(&[115], false), Some(DeviceKind::Remote)); // separate volume node
    assert_eq!(
        kind(&[BTN_SOUTH, 103, 28], false),
        Some(DeviceKind::Gamepad)
    );
    assert_eq!(kind(&[BTN_DPAD_RIGHT], false), Some(DeviceKind::Gamepad));
    assert_eq!(kind(&[], true), Some(DeviceKind::Gamepad));
    assert_eq!(kind(&[KEY_POWER], false), None);
    assert_eq!(kind(&[0x110, 0x145], false), None); // mouse and touchpad
}

#[test]
fn numeric_policy_codes_work_without_a_built_in_key_name() {
    let map = Keymap::parse(
        Path::new("remote.toml"),
        r#"
[keys]
"398" = "menu"
"#,
    )
    .unwrap();
    let mut reader = EvdevReader::new("/nonexistent", map.clone(), map);
    let mut devices = reader_with_two_keyboards().devices;
    devices[0].keyboard = None;
    reader.devices = devices;
    assert_eq!(key_name(398), None); // KEY_RED is outside our name table
    assert_eq!(
        classify(|code| code == 398, false, &reader.keymap),
        Some(DeviceKind::Remote)
    );
    let mut out = vec![];
    reader.feed(0, &[key(398, 1)], Instant::now(), &mut out);
    assert_eq!(
        out.first().and_then(|event| event.action),
        Some(matte_ipc::Action::Menu)
    );
}

#[test]
fn releasing_another_control_mapped_to_the_same_action_keeps_repeat() {
    let mut r = reader_with_two_keyboards();
    let mut out = vec![];
    let now = Instant::now();
    r.feed(0, &[key(103, 1)], now, &mut out);
    r.feed(1, &[key(103, 0)], now, &mut out);
    assert_eq!(
        r.repeater.poll(now + Duration::from_secs(1)),
        Some(matte_ipc::Action::Up)
    );

    r.devices[1].pad = Some(Pad {
        stick: [None, Some((-100, 100))],
        ..Default::default()
    });
    r.devices[1].keyboard = None;
    let axis = |code, value| RawEvent {
        kind: EV_ABS,
        code,
        value,
        ..Default::default()
    };
    r.feed(
        1,
        &[axis(ABS_HAT0Y, -1), axis(ABS_Y, -100), axis(ABS_HAT0Y, 0)],
        now,
        &mut out,
    );
    assert_eq!(
        r.repeater.poll(now + Duration::from_secs(1)),
        Some(matte_ipc::Action::Up)
    );
    r.feed(1, &[axis(ABS_Y, 0)], now, &mut out);
    assert_eq!(r.repeater.timeout(now), None);
}

#[test]
fn keyboard_modifiers_are_local_to_each_node() {
    let mut r = reader_with_two_keyboards();
    let now = Instant::now();
    let mut out = vec![];
    r.feed(
        0,
        &[
            key(KEY_LEFTSHIFT, 1),
            key(KEY_RIGHTSHIFT, 1),
            key(KEY_LEFTSHIFT, 0),
        ],
        now,
        &mut out,
    );
    r.feed(
        1,
        &[key(KEY_A, 1), syn(SYN_DROPPED), syn(SYN_REPORT)],
        now,
        &mut out,
    );
    r.feed(
        0,
        &[
            key(KEY_A, 1),
            syn(SYN_DROPPED),
            syn(SYN_REPORT),
            key(KEY_A, 1),
        ],
        now,
        &mut out,
    );
    assert_eq!(
        out.iter()
            .map(|ev| ev.keyboard.unwrap().shift)
            .collect::<Vec<_>>(),
        [false, true, false],
    );
}

#[test]
fn dropped_events_keep_caps_lock_when_the_keyboard_has_no_led_state() {
    let mut r = reader_with_two_keyboards();
    let now = Instant::now();
    let mut out = vec![];
    r.feed(
        0,
        &[
            key(KEY_CAPSLOCK, 1),
            syn(SYN_DROPPED),
            syn(SYN_REPORT),
            key(KEY_A, 1),
        ],
        now,
        &mut out,
    );
    assert!(out[0].keyboard.unwrap().caps_lock);
}

#[test]
fn recovers_held_shift_and_lock_state_from_evdev_bits() {
    let mut mods = Modifiers::default();
    mods.key(KEY_LEFTCTRL, true);
    let mut held = [0; KEY_MAX / 8 + 1];
    held[usize::from(KEY_RIGHTSHIFT) / 8] |= 1 << (KEY_RIGHTSHIFT % 8);
    mods.resync(Some(&held), Some(true));
    let key = mods.stroke("KEY_A");
    assert!(key.shift && key.caps_lock && !key.ctrl);
}

#[test]
fn ctrl_and_alt_gr_are_tracked_across_both_ctrl_keys() {
    let mut mods = Modifiers::default();
    mods.key(KEY_LEFTCTRL, true);
    mods.key(KEY_RIGHTCTRL, true);
    mods.key(KEY_LEFTCTRL, false);
    assert!(mods.stroke("KEY_A").ctrl && !mods.stroke("KEY_A").alt_gr);
    mods.key(KEY_LEFTALT, true);
    assert!(mods.stroke("KEY_A").alt_gr);
    mods.key(KEY_RIGHTCTRL, false);
    assert!(!mods.stroke("KEY_A").alt_gr);
    mods.key(KEY_RIGHTALT, true);
    assert!(mods.stroke("KEY_A").alt_gr);
}

#[test]
fn remote_and_gamepad_ok_navigate_even_when_a_keyboard_can_submit() {
    let mut r = reader_with_two_keyboards();
    r.devices[1].keyboard = None;
    let now = Instant::now();
    let mut out = vec![];
    r.feed(0, &[key(28, 1)], now, &mut out);
    r.feed(1, &[key(0x160, 1), key(28, 1)], now, &mut out);
    r.devices[1].pad = Some(Pad::default());
    r.feed(1, &[key(BTN_SOUTH, 1)], now, &mut out);
    assert_eq!(out.len(), 4);
    assert!(out.iter().all(|ev| ev.action == Some(matte_ipc::Action::Ok)));
    assert!(out[0].submit);
    assert!(out[1..]
        .iter()
        .all(|ev| ev.keyboard.is_none() && !ev.submit));
}

#[test]
fn the_device_list_is_reported_when_it_changes() {
    let mut r = reader_with_two_keyboards();
    let names = |list: Vec<InputDevice>| list.into_iter().map(|d| d.name).collect::<Vec<_>>();
    assert_eq!(
        r.take_devices_changed().map(names),
        Some(vec!["Keyboard 1".to_string(), "Keyboard 2".to_string()])
    );
    assert_eq!(r.take_devices_changed(), None, "reported once");
    r.remove(0);
    assert_eq!(
        r.take_devices_changed().map(names),
        Some(vec!["Keyboard 2".to_string()])
    );
}

#[test]
fn raw_event_layout_matches_kernel() {
    assert_eq!(std::mem::size_of::<RawEvent>(), 24);
}

#[test]
fn every_name_in_shipped_keymap_is_known() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../policy/keymaps");
    for file in ["evdev.toml", "gamepad.toml"] {
        let map = Keymap::load_from(&dir.join(file)).unwrap();
        assert_known_keys(map.keys.keys().filter(|key| key.parse::<usize>().is_err()));
    }
    for file in ["text.toml", "text-fr.toml", "text-de.toml"] {
        let map = matte_policy::TextMap::load_from(&dir.join(file)).unwrap();
        assert_known_keys(map.keys.keys());
    }
}

fn assert_known_keys<'a>(keys: impl Iterator<Item = &'a String>) {
    for key in keys {
        assert!(
            KEY_NAMES
                .iter()
                .any(|(_, name)| name.eq_ignore_ascii_case(key)),
            "unknown key {key}"
        );
    }
}
