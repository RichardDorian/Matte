//! Setup's steps (decision 0045): Continue first, then the rows of the
//! Settings pages each step is about, taken from those pages.

use super::*;
use crate::setup::Step;

impl Rows {
    /// The rows of `page` that `keep` keeps, as that page has them.
    fn take(&mut self, page: (Vec<SettingRow>, Vec<RowId>), keep: impl Fn(&RowId) -> bool) {
        for (row, id) in page.0.into_iter().zip(page.1) {
            if keep(&id) {
                self.rows.push(row);
                self.ids.push(id);
            }
        }
    }
}

impl Settings {
    /// Title and rows of setup step `step`, on its own page.
    pub(crate) fn setup_rows(&self, step: Step) -> (String, Vec<SettingRow>, Vec<RowId>) {
        let Some(ui) = self.ui.upgrade() else {
            return (step.title(), vec![], vec![]);
        };
        let mut rows = Rows::default();
        let next = rows.push(RowId::SetupNext, tr!("Continue"), "");
        next.kind = kind::ACTION;
        match step {
            Step::Welcome => {
                next.label = tr!("Start").into();
                next.description = tr!("A few questions. Change any later in Settings.").into();
                let powered = self
                    .bt
                    .as_ref()
                    .and_then(|b| b.adapter.as_ref())
                    .is_some_and(|a| a.powered);
                if powered && self.store.get().bluetooth_enabled {
                    let r = rows.push(RowId::BtPairPage, tr!("Pair a Bluetooth remote"), tr!("Optional"));
                    r.icon = icon("bluetooth", &ui);
                    r.description = tr!("USB and the TV's remote need nothing.").into();
                }
            }
            Step::Network => {
                match self.connection() {
                    Some(how) => {
                        let using = if how == "Ethernet" {
                            "Ethernet"
                        } else {
                            "Wi-Fi"
                        };
                        next.value = tr!("Connected using {}", using).into();
                        next.tone = tone::SUCCESS;
                        next.description = if how == "Ethernet" && !self.store.get().wifi_enabled {
                            tr!("Wi-Fi is off: the cable does the work.").into()
                        } else {
                            tr!("The box is online through {}.", how).into()
                        };
                    }
                    None => {
                        next.label = tr!("Skip for now").into();
                        next.description = tr!("Drives and discs play without one.").into();
                    }
                }
                // Not a VPN yet: Settings has it, for later.
                rows.take(self.net_rows_with(&ui, false), |id| {
                    !matches!(
                        id,
                        RowId::Vpn(_) | RowId::VpnAdd | RowId::VpnOpen(_) | RowId::VpnSwitch(_)
                    )
                });
            }
            Step::TimeZone => {
                next.description = match &self.store.get().time_zone {
                    Some(z) => tr!("The clock shows {}'s time.", zones::city(z)),
                    None => tr!("The clock shows UTC until you choose."),
                }
                .into();
                // System > Time zone's regions, right here.
                rows.take(self.zone_rows(None), |_| true);
            }
            Step::Language => {
                next.description = tr!("The menus and messages are in it. Settings > System changes it later.").into();
                rows.take(self.system_rows(), |id| *id == RowId::Choice(ChoiceKind::Language));
            }
            Step::Keyboard => {
                next.description = tr!("Choose the layout printed on your keyboard's keys.").into();
                let mut maps = Rows::default();
                self.input_map_rows(&mut maps);
                rows.take(maps.finish(), |id| {
                    *id == RowId::Choice(ChoiceKind::KeyboardLayout)
                });
            }
            Step::Name => {
                next.description = tr!("Phones, apps and your router see this box as “{}”.", self.store.get().device_name())
                .into();
                rows.take(self.name_rows(), |_| true);
            }
            Step::Display => {
                next.description = match self.display() {
                    Some(d) => tr!("The TV shows {} at {}. If the picture looks wrong, change it below.", d.ui_mode.size_label(), d.ui_mode.rate_label()),
                    None => tr!("If the picture looks wrong, change it below."),
                }
                .into();
                rows.take(self.display_rows(), |id| {
                    matches!(id, RowId::Resolution | RowId::RefreshRate)
                });
                let n = rows.ids.len();
                rows.take(self.display_rows(), |id| *id == RowId::TakeOverInput);
                if let Some(r) = rows.rows.get_mut(n) {
                    r.header = "TV".into();
                    r.description = tr!("Waking the box also switches the TV to it.").into();
                }
            }
            Step::Sound => {
                let n = rows.ids.len();
                rows.take(self.sound_rows(&ui), |id| {
                    *id == RowId::Choice(ChoiceKind::AudioOutput)
                });
                rows.rows[0].description = if rows.ids.len() > n {
                    tr!("Sound goes to the device plugged in last. Choose another below.")
                } else {
                    tr!("No sound device yet. Plug in or pair one: Settings > Sound has them.")
                }
                .into();
            }
            Step::Updates => {
                next.description =
                    tr!("New versions of Matte bring fixes and features. Keep the box up to date on its own?")
                        .into();
                self.automatic_updates_row(&mut rows);
            }
            Step::Done => {
                next.label = tr!("Go to Home").into();
                next.description = tr!("More apps are in the App Store, on Home.").into();
            }
        }
        let (rows, ids) = rows.finish();
        (step.title(), rows, ids)
    }

    /// How the box is online, if it is: "Ethernet", or the Wi-Fi network.
    pub(crate) fn connection(&self) -> Option<String> {
        let net = self.net.as_ref()?;
        let up = |k: LinkKind| {
            net.interfaces
                .iter()
                .any(|i| i.kind == k && i.state == LinkState::Connected && i.ipv4.is_some())
        };
        if up(LinkKind::Ethernet) {
            return Some("Ethernet".into());
        }
        match net.wifi.as_ref().map(|w| &w.state) {
            Some(WifiState::Connected { ssid }) if up(LinkKind::Wifi) => {
                Some(format!("Wi-Fi ({ssid})"))
            }
            _ => None,
        }
    }
}
