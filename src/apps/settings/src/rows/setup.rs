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
            return (step.title().into(), vec![], vec![]);
        };
        let mut rows = Rows::default();
        let next = rows.push(RowId::SetupNext, "Continue", "");
        next.kind = kind::ACTION;
        match step {
            Step::Welcome => {
                next.label = "Start".into();
                next.description = "A few questions. Change any later in Settings.".into();
                let powered = self
                    .bt
                    .as_ref()
                    .and_then(|b| b.adapter.as_ref())
                    .is_some_and(|a| a.powered);
                if powered && self.store.get().bluetooth_enabled {
                    let r = rows.push(RowId::BtPairPage, "Pair a Bluetooth remote", "Optional");
                    r.icon = icon("bluetooth", &ui);
                    r.description = "USB and the TV's remote need nothing.".into();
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
                        next.value = format!("Connected using {using}").into();
                        next.tone = tone::SUCCESS;
                        next.description = if how == "Ethernet" && !self.store.get().wifi_enabled {
                            "Wi-Fi is off: the cable does the work.".into()
                        } else {
                            format!("The box is online through {how}.").into()
                        };
                    }
                    None => {
                        next.label = "Skip for now".into();
                        next.description = "Drives and discs play without one.".into();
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
                    Some(z) => format!("The clock shows {}'s time.", zones::city(z)),
                    None => "The clock shows UTC until you choose.".into(),
                }
                .into();
                // System > Time zone's regions, right here.
                rows.take(self.zone_rows(None), |_| true);
            }
            Step::Keyboard => {
                next.description = "Choose the layout printed on your keyboard's keys.".into();
                let mut maps = Rows::default();
                self.input_map_rows(&mut maps);
                rows.take(maps.finish(), |id| {
                    *id == RowId::Choice(ChoiceKind::KeyboardLayout)
                });
            }
            Step::Name => {
                next.description = format!(
                    "Phones, apps and your router see this box as “{}”.",
                    self.store.get().device_name()
                )
                .into();
                rows.take(self.name_rows(), |_| true);
            }
            Step::Display => {
                next.description = match self.display() {
                    Some(d) => format!(
                        "The TV shows {} at {}. If the picture looks wrong, change it below.",
                        d.ui_mode.size_label(),
                        d.ui_mode.rate_label()
                    ),
                    None => "If the picture looks wrong, change it below.".into(),
                }
                .into();
                rows.take(self.display_rows(), |id| {
                    matches!(id, RowId::Resolution | RowId::RefreshRate)
                });
                let n = rows.ids.len();
                rows.take(self.display_rows(), |id| *id == RowId::TakeOverInput);
                if let Some(r) = rows.rows.get_mut(n) {
                    r.header = "TV".into();
                    r.description = "Waking the box also switches the TV to it.".into();
                }
            }
            Step::Sound => {
                let n = rows.ids.len();
                rows.take(self.sound_rows(&ui), |id| {
                    *id == RowId::Choice(ChoiceKind::AudioOutput)
                });
                rows.rows[0].description = if rows.ids.len() > n {
                    "Sound goes to the device plugged in last. Choose another below."
                } else {
                    "No sound device yet. Plug in or pair one: Settings > Sound has them."
                }
                .into();
            }
            Step::Updates => {
                next.description =
                    "New versions of Matte bring fixes and features. Keep the box up to date on its own?"
                        .into();
                self.automatic_updates_row(&mut rows);
            }
            Step::Done => {
                next.label = "Go to Home".into();
                next.description = "More apps are in the App Store, on Home.".into();
            }
            Step::SpeakerKind
            | Step::SpeakerLayout
            | Step::SpeakerPlaces
            | Step::SpeakerTest
            | Step::SpeakerDone => self.speaker_step_rows(step, &mut rows),
        }
        let (rows, ids) = rows.finish();
        (step.title().into(), rows, ids)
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

impl Settings {
    /// A device's setup (decision 0066): Continue keeps what it has; OK on
    /// a choice saves it and goes on.
    fn speaker_step_rows(&self, step: Step, rows: &mut Rows) {
        let Some(id) = self.speaker_setup.clone() else {
            return;
        };
        let s = self.store.get();
        let dev = s.audio_device(&id);
        let sp = dev.speakers();
        let out = self
            .audio
            .as_ref()
            .and_then(|a| a.outputs.iter().find(|o| o.id == id));
        let name = s.audio_name(&id, out.map_or("", |o| o.name.as_str()));
        let in_use = out.is_some()
            && self.audio.as_ref().and_then(|a| a.active.as_deref()) == Some(id.as_str());
        let pick = |r: &mut SettingRow, chosen: bool| {
            r.kind = kind::ACTION;
            if chosen {
                r.value = "Chosen".into();
                r.tone = tone::SUCCESS;
            }
        };
        match step {
            Step::SpeakerKind => {
                rows.rows[0].description = format!(
                    "{name} is new here. A few questions, so sound fits it. Change any later in Settings > Sound."
                )
                .into();
                for k in SpeakerKind::ALL {
                    let r = rows.push(RowId::SpeakerKindPick(k), k.label(), "");
                    r.description = k.description().into();
                    pick(r, k == sp.kind);
                }
            }
            Step::SpeakerLayout => {
                rows.rows[0].description = "Count the subwoofer as the .1.".into();
                for l in SpeakerLayout::ALL {
                    let r = rows.push(RowId::SpeakerLayoutPick(l), l.label(), "");
                    r.description = speaker_layout_description(l, out).into();
                    pick(r, l == sp.layout);
                }
            }
            Step::SpeakerPlaces => {
                rows.rows[0].description =
                    "Each speaker where it usually is. Change those that aren't.".into();
                for x in sp.speakers() {
                    rows.push(RowId::SpeakerPlace(*x), x.label(), sp.position(*x).label());
                }
            }
            Step::SpeakerTest => {
                rows.rows[0].description = if in_use {
                    "Play a sound on each speaker, and check it comes from there.".into()
                } else {
                    format!("Sound goes elsewhere now: make {name} the audio output to hear it.")
                        .into()
                };
                for x in sp.speakers() {
                    if in_use {
                        let r = rows.push(RowId::SpeakerTest(*x), x.label(), "");
                        r.kind = kind::ACTION;
                        r.description = sp.position(*x).label().into();
                    } else {
                        rows.info(x.label(), sp.position(*x).label());
                    }
                }
            }
            Step::SpeakerDone => {
                rows.rows[0].label = "Done".into();
                rows.rows[0].description = format!("{name}: {}.", sp.summary()).into();
            }
            _ => {}
        }
    }
}
