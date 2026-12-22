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
            Step::Network => {
                match self.connection() {
                    Some(how) => {
                        next.label = if how == "Ethernet" {
                            tr!("Continue with Ethernet")
                        } else {
                            tr!("Continue with Wi-Fi")
                        }
                        .into();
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
                // Not a VPN nor DNS servers yet: Settings has them, for later.
                rows.take(self.net_rows_with(&ui, false), |id| {
                    !matches!(
                        id,
                        RowId::Vpn(_)
                            | RowId::VpnAdd
                            | RowId::VpnOpen(_)
                            | RowId::VpnSwitch(_)
                            | RowId::Page(Page::NetworkAdvanced)
                    )
                });
            }
            Step::Location => {
                // General > Language & region > Location's countries, no Continue: OK on one
                // goes on (by its cities when it has several).
                let (rows, ids) = self.country_rows();
                return (step.title(), rows, ids);
            }
            Step::Language => {
                // The languages themselves, no Continue: the one in use
                // (English) is focused, OK on it goes on.
                let (rows, ids) = self.language_rows_setup();
                return (step.title(), rows, ids);
            }
            Step::Name => {
                // The names themselves, no Continue: OK on one goes on.
                let (rows, ids) = self.name_rows();
                return (step.title(), rows, ids);
            }
            Step::Updates => {
                next.description =
                    tr!("New versions of Matte bring fixes and features. Keep the box up to date on its own?")
                        .into();
                self.automatic_updates_row(&mut rows);
            }
            // The welcome covers the screen: this row isn't drawn, OK on
            // it goes to Home before the welcome ends.
            Step::Done => next.label = tr!("Go to Home").into(),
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
