//! The Devices page: Bluetooth devices, pairing, batteries.

use super::*;

/// "65%", "Low · charging"; `None` while unknown.
fn battery_label(b: &Battery) -> Option<String> {
    let level = b.level?.label();
    Some(if b.charging {
        tr!("{} · charging", level)
    } else {
        level
    })
}

impl Settings {
    /// The connected devices that may have a battery.
    pub(super) fn all_batteries(&self) -> Vec<Battery> {
        batteries::merged(self.bt.as_ref(), &self.batteries)
    }

    /// The level of a Bluetooth device, from BlueZ or its driver.
    pub(super) fn bt_battery(&self, address: &str) -> Option<String> {
        self.all_batteries()
            .iter()
            .find(|b| {
                b.address
                    .as_ref()
                    .is_some_and(|a| a.eq_ignore_ascii_case(address))
            })
            .and_then(battery_label)
    }

    /// The batteries of the devices that aren't connected over Bluetooth
    /// (those are with their device).
    pub(super) fn battery_rows(&self, rows: &mut Rows) {
        let over_bt = |b: &Battery| {
            self.bt.iter().flat_map(|s| &s.devices).any(|d| {
                d.connected
                    && b.address
                        .as_ref()
                        .is_some_and(|a| a.eq_ignore_ascii_case(&d.address))
            })
        };
        let mut header = Some(tr!("BATTERIES"));
        for b in self.all_batteries().iter().filter(|b| !over_bt(b)) {
            let Some(label) = battery_label(b) else {
                continue;
            };
            let r = rows.info(&b.name, label);
            r.header = header.take().unwrap_or_default().into();
            r.description = bt_kind_label(b.kind).into();
            if batteries::is_low(b) {
                r.tone = tone::DANGER;
            }
        }
    }

    /// A paired device's page: its state, Auto connect, connect or
    /// disconnect, forget.
    pub(crate) fn bt_device_rows(&self, address: &str) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let Some(d) = self.bt_device(address).filter(|d| d.paired) else {
            let r = rows.info(tr!("Not paired"), "");
            r.description = tr!("Forgotten. Pair it again to use it.").into();
            return rows.finish();
        };
        let state = if d.busy {
            tr!("Connecting…")
        } else if d.connected {
            match self.bt_battery(&d.address) {
                Some(b) => tr!("Connected · battery {}", b.to_lowercase()),
                None => tr!("Connected"),
            }
        } else {
            tr!("Not connected")
        };
        let r = rows.info(tr!("Status"), state);
        r.busy = d.busy;
        r.header = tr!("DEVICE").into();
        r.tone = if d.connected {
            tone::SUCCESS
        } else {
            tone::NORMAL
        };
        r.description = format!("{} · {}", bt_kind_label(d.kind), d.address).into();

        let auto = !self.store.get().bt_auto_connect_off.contains(&d.address);
        let r = rows.push(RowId::BtAutoConnect, tr!("Auto connect"), "");
        r.kind = kind::SWITCH;
        r.on = auto;
        r.header = tr!("CONNECTION").into();
        r.description = match (auto, d.audio) {
            (true, true) => tr!("Connects when it's on and near."),
            (true, false) => tr!("Connects by itself when it's on and in range."),
            (false, _) => tr!("Connects only when you choose Connect here."),
        }
        .into();
        if d.connected {
            let r = rows.push(RowId::BtDisconnect, tr!("Disconnect"), "");
            r.kind = kind::ACTION;
            r.description = if auto {
                tr!("Stays paired.")
            } else {
                tr!("Stays paired. It connects again when you choose Connect.")
            }
            .into();
        } else {
            let r = rows.push(
                RowId::BtConnect,
                tr!("Connect"),
                if d.busy { tr!("Connecting…") } else { String::new() },
            );
            r.kind = kind::ACTION;
            r.busy = d.busy;
            r.description = tr!("Switch the device on first.").into();
        }
        // What it may use (decision 0021): only the profiles it offers.
        let off = self
            .store
            .get()
            .bt_profiles_off
            .get(&d.address)
            .cloned()
            .unwrap_or_default();
        for (i, p) in d.profiles.iter().enumerate() {
            let (label, what) = match p {
                BtProfile::Audio => (tr!("Audio"), tr!("Plays the box's sound.")),
                BtProfile::Calls => (
                    tr!("Calls & microphone"),
                    tr!("Also gives most headphones' battery level."),
                ),
                BtProfile::Remote => (
                    tr!("Remote control"),
                    tr!("Its play, pause and track buttons (AVRCP)."),
                ),
            };
            let r = rows.push(RowId::BtProfile(*p), label, "");
            r.kind = kind::SWITCH;
            r.on = !off.iter().any(|x| x == p.as_str());
            r.description = if r.on {
                what.to_string()
            } else {
                tr!("Off: disconnected whenever it connects. {}", what)
            }
            .into();
            if i == 0 {
                r.header = tr!("PROFILES").into();
            }
        }
        let r = rows.push(RowId::BtForget, tr!("Forget this device"), "");
        r.header = tr!("PAIRING").into();
        r.kind = kind::ACTION;
        r.tone = tone::DANGER;
        r.description = tr!("Removes the pairing.").into();
        rows.finish()
    }

    /// The code a keyboard being paired asks for, while it does.
    pub(super) fn bt_prompt_row(&self, rows: &mut Rows, ui: &SettingsWindow) {
        let Some(p) = self.bt.as_ref().and_then(|b| b.prompt.as_ref()) else {
            return;
        };
        let r = rows.info(tr!("Type {} on {}", p.code, p.name), "");
        r.header = tr!("PAIRING").into();
        r.tone = tone::SUCCESS;
        r.description = tr!("Then press Enter on it to finish pairing.").into();
        r.icon = icon("keyboard", ui);
    }

    /// Bluetooth > Pair a new device: what the scan finds (it
    /// runs while this page is open), each paired by OK.
    pub(crate) fn bt_pair_rows(&self, ui: &SettingsWindow) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let adapter = self.bt.as_ref().and_then(|b| b.adapter.as_ref());
        let Some(adapter) = adapter.filter(|a| a.powered && self.store.get().bluetooth_enabled)
        else {
            let r = rows.info(tr!("Bluetooth is off"), "");
            r.description = tr!("Turn Bluetooth on to pair a device.").into();
            return rows.finish();
        };
        self.bt_prompt_row(&mut rows, ui);
        let mut found = 0;
        for d in self
            .bt
            .iter()
            .flat_map(|b| &b.devices)
            .filter(|d| !d.paired)
        {
            let r = rows.push(
                RowId::BtPair(d.address.clone()),
                &d.name,
                if d.busy { tr!("Pairing…") } else { String::new() },
            );
            r.icon = bt_device_icon(d, ui);
            r.busy = d.busy;
            r.description = match d.rssi {
                Some(dbm) => format!("{} · {}", bt_kind_label(d.kind), signal_label(dbm)),
                None => bt_kind_label(d.kind),
            }
            .into();
            if found == 0 {
                r.header = tr!("DEVICES FOUND").into();
            }
            found += 1;
        }
        let r = rows.push(
            RowId::BtScan,
            tr!("Search for devices"),
            if adapter.discovering {
                tr!("Searching…")
            } else {
                String::new()
            },
        );
        r.busy = adapter.discovering;
        r.kind = kind::ACTION;
        r.icon = icon("search", ui);
        r.description = tr!("Put the device in pairing mode first: on an Xbox controller, hold the pair button until the logo flashes fast; \
             on a PlayStation controller, hold Create (or Share) and PS; headphones: see their manual.")
            .into();
        r.header = if found == 0 {
            tr!("DEVICES FOUND")
        } else {
            tr!("NOT IN THE LIST?")
        }
        .into();
        rows.finish()
    }

    /// Settings > Bluetooth: the switch, the devices paired and pairing
    /// one, then the way to the remotes and controllers read, always last.
    pub(crate) fn bluetooth_rows(&self, ui: &SettingsWindow) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let accessories = |rows: &mut Rows| {
            let r = rows.push(RowId::Page(Page::Remotes), tr!("Remotes & controllers"), "");
            r.header = tr!("MORE").into();
            r.icon = icon("remote", ui);
            r.description = tr!("Every remote, keyboard and controller read, their batteries and buttons.").into();
        };
        let Some(bt) = &self.bt else {
            let r = rows.info("Bluetooth", tr!("Service not running"));
            r.header = tr!("BLUETOOTH").into();
            r.tone = tone::DANGER;
            r.description = tr!("btd isn't reachable, so Bluetooth devices can't be paired.").into();
            accessories(&mut rows);
            return rows.finish();
        };
        let Some(adapter) = &bt.adapter else {
            let r = rows.info("Bluetooth", tr!("No adapter"));
            r.header = tr!("BLUETOOTH").into();
            r.description = tr!("This box has no Bluetooth adapter that Matte supports.").into();
            accessories(&mut rows);
            return rows.finish();
        };
        // The switch first; off, nothing else of Bluetooth.
        let want = self.store.get().bluetooth_enabled;
        let r = rows.push(RowId::BtEnabled, "Bluetooth", "");
        r.kind = kind::SWITCH;
        r.on = want;
        r.icon = icon("bluetooth", ui);
        let connected = bt
            .devices
            .iter()
            .filter(|d| d.paired && d.connected)
            .count();
        r.busy = want != adapter.powered;
        r.description = match (want, adapter.powered) {
            (true, false) => tr!("Turning on…"),
            (false, true) => tr!("Turning off…"),
            (false, false) => tr!("Off. Paired devices are kept, but can't connect."),
            (true, true) if connected == 1 => tr!("On · 1 device connected"),
            (true, true) if connected > 1 => tr!("On · {} devices connected", connected),
            (true, true) => tr!("On"),
        }
        .into();
        if !(want && adapter.powered) {
            accessories(&mut rows);
            return rows.finish();
        }
        self.bt_prompt_row(&mut rows, ui);
        let mut paired = 0;
        for d in bt.devices.iter().filter(|d| d.paired) {
            let state = if d.busy {
                tr!("Connecting…")
            } else if d.connected {
                tr!("Connected")
            } else {
                tr!("Not connected")
            };
            let value = match self.bt_battery(&d.address) {
                Some(b) if d.connected => format!("{state} · {b}"),
                _ => state.to_string(),
            };
            let r = rows.push(RowId::BtDevice(d.address.clone()), &d.name, value);
            r.tone = if d.connected {
                tone::SUCCESS
            } else {
                tone::NORMAL
            };
            r.icon = bt_device_icon(d, ui);
            r.busy = d.busy;
            r.description = bt_kind_label(d.kind).into();
            if paired == 0 {
                r.header = tr!("PAIRED DEVICES").into();
            }
            paired += 1;
        }
        let r = rows.push(RowId::Page(Page::BtPair), tr!("Pair a new device"), "");
        r.icon = icon("bluetooth", ui);
        r.description = tr!("Remotes, controllers, keyboards, headphones and speakers.").into();
        if paired == 0 {
            r.header = tr!("PAIRED DEVICES").into();
        }
        let r = rows.info(tr!("This box"), adapter.name.as_str());
        r.header = tr!("ABOUT").into();
        r.description = tr!("Bluetooth address {}", adapter.address).into();
        accessories(&mut rows);
        rows.finish()
    }
}
