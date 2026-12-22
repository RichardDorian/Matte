//! Bluetooth > Remotes & controllers: the input devices read, their
//! batteries, and what their buttons do.

use super::*;

impl Settings {
    /// Bluetooth > Remotes & controllers: every input device read with
    /// the profile it uses, the batteries, and the profiles.
    pub(crate) fn remotes_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        self.input_device_rows(&mut rows);
        self.battery_rows(&mut rows);
        self.input_map_rows(&mut rows);
        rows.finish()
    }

    /// Every remote, keyboard and controller read, and the TV's remote.
    pub(super) fn input_device_rows(&self, rows: &mut Rows) {
        use matte_input::{Bus, DeviceKind};

        let cec = self.cec.as_ref().and_then(|c| c.adapter.as_ref());
        match &self.input_devices {
            None => {
                let r = rows.info(tr!("Desktop window"), tr!("Keyboard · host layout"));
                r.header = tr!("DEVICES").into();
                r.description =
                    tr!("Keys come from the window, typed in the computer's own layout.").into();
            }
            Some(devices) if devices.is_empty() && cec.is_none() => {
                let r = rows.info(tr!("No devices"), "");
                r.header = tr!("DEVICES").into();
                r.description = tr!("Plug one in, or pair one on Bluetooth.").into();
            }
            Some(devices) => {
                let mut header = Some(tr!("DEVICES"));
                for d in devices {
                    let layout = self.store.get().keyboard_layout_of(Some(&d.key));
                    let profile = match d.kind {
                        DeviceKind::Keyboard => layout.label().to_string(),
                        DeviceKind::Gamepad => tr!("Controller buttons"),
                        DeviceKind::Remote => tr!("Remote buttons"),
                    };
                    let bus = match d.bus {
                        Bus::Usb => "USB".into(),
                        Bus::Bluetooth => "Bluetooth".into(),
                        Bus::BuiltIn => tr!("Built in"),
                        Bus::Virtual => tr!("Virtual"),
                        Bus::Other => tr!("Other connection"),
                    };
                    let kind = match d.kind {
                        DeviceKind::Keyboard => tr!("Keyboard"),
                        DeviceKind::Gamepad => tr!("Game controller"),
                        DeviceKind::Remote => tr!("Remote"),
                    };
                    // A keyboard: OK picks its own layout (issue #93).
                    let r = if d.kind == DeviceKind::Keyboard {
                        rows.push(
                            RowId::Choice(ChoiceKind::KeyboardLayoutOf(d.key.clone())),
                            &d.name,
                            profile,
                        )
                    } else {
                        rows.info(&d.name, profile)
                    };
                    if let Some(h) = header.take() {
                        r.header = h.into();
                    }
                    r.description = format!("{kind} · {bus}").into();
                }
                if let Some(adapter) = cec {
                    let r = rows.info(tr!("TV remote"), tr!("Remote over HDMI-CEC"));
                    if let Some(h) = header.take() {
                        r.header = h.into();
                    }
                    r.description = tr!("Keys the TV forwards, through {}.", adapter).into();
                }
            }
        }
    }

    /// What their buttons do.
    pub(super) fn input_map_rows(&self, rows: &mut Rows) {
        let r = rows.info(tr!("Remotes"), tr!("Remote buttons"));
        r.header = tr!("BUTTONS").into();
        r.description = tr!("From policy/keymaps/evdev.toml.").into();
        let r = rows.info(tr!("Game controllers"), tr!("Controller buttons"));
        r.description = tr!("From policy/keymaps/gamepad.toml.").into();
    }
}
