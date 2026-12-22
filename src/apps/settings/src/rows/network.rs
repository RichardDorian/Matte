//! The Network page: Ethernet, Wi-Fi, VPN; and its Advanced page.

use super::*;

impl Settings {
    pub(crate) fn net_rows(&self, ui: &SettingsWindow) -> (Vec<SettingRow>, Vec<RowId>) {
        self.net_rows_with(ui, true)
    }

    /// The Network page; without `with_ethernet`, Wi-Fi only (setup: the
    /// cable needs nothing, Continue says it is connected).
    pub(crate) fn net_rows_with(
        &self,
        ui: &SettingsWindow,
        with_ethernet: bool,
    ) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let Some(net) = &self.net else {
            let r = rows.info(tr!("Network service"), tr!("Not running"));
            r.tone = tone::DANGER;
            r.description = tr!("netd isn't reachable, so no network is configured.").into();
            return rows.finish();
        };
        let ethernet: Vec<&Interface> = net
            .interfaces
            .iter()
            .filter(|i| i.kind == LinkKind::Ethernet)
            .collect();
        let wifi_iface = net.interfaces.iter().find(|i| i.kind == LinkKind::Wifi);

        // Ethernet: each port's status, and its connection under it.
        let shown = if with_ethernet { &ethernet[..] } else { &[] };
        // A plugged-in cable puts Ethernet on top; unplugged, Wi-Fi comes
        // first and Ethernet's "No cable" goes below it.
        let plugged = shown
            .iter()
            .any(|i| !matches!(i.state, LinkState::NoCarrier | LinkState::Disabled));
        if plugged {
            self.ethernet_rows(&mut rows, ui, shown, ethernet.len());
        }

        // Wi-Fi: the switch, the connection, the networks.
        match &net.wifi {
            None => {
                let r = rows.info("Wi-Fi", tr!("No adapter"));
                r.header = tr!("WI-FI").into();
                r.icon = icon("wifi", ui);
                r.description = tr!("This box has no Wi-Fi adapter that Matte supports.").into();
            }
            Some(w) => self.wifi_rows(&mut rows, ui, w, &ethernet, wifi_iface),
        }

        if !plugged {
            self.ethernet_rows(&mut rows, ui, shown, ethernet.len());
        }
        self.vpn_row(&mut rows, ui);
        // Last: nobody needs it every day.
        let r = rows.push(RowId::Page(Page::NetworkAdvanced), tr!("Advanced"), "");
        r.header = tr!("MORE").into();
        r.description = tr!("DNS servers").into();
        rows.finish()
    }

    /// Network > Advanced: each link's DNS servers.
    pub(crate) fn network_advanced_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let Some(net) = &self.net else {
            let r = rows.info(tr!("Network service"), tr!("Not running"));
            r.tone = tone::DANGER;
            return rows.finish();
        };
        let ports = net
            .interfaces
            .iter()
            .filter(|i| i.kind == LinkKind::Ethernet)
            .count();
        let mut ethernet = 0;
        for (i, iface) in net.interfaces.iter().enumerate() {
            let name = match iface.kind {
                LinkKind::Wifi => "Wi-Fi".to_string(),
                LinkKind::Ethernet if ports > 1 => {
                    ethernet += 1;
                    tr!("Ethernet {}", ethernet)
                }
                LinkKind::Ethernet => "Ethernet".into(),
            };
            let r = self.dns_row(&mut rows, iface, &name);
            if i == 0 {
                r.header = "DNS".into();
            }
        }
        rows.finish()
    }

    /// A link's address, router, DNS...: under its status.
    fn link_details(&self, rows: &mut Rows, iface: &Interface) {
        let Some(c) = &iface.ipv4 else { return };
        rows.info(tr!("IP address"), format!("{}/{}", c.address, c.prefix_len));
        rows.info(tr!("Router"), c.gateway.clone().unwrap_or_else(|| tr!("None")));
        rows.info(tr!("MAC address"), iface.mac.clone());
        if c.lease_secs > 0 {
            rows.info(tr!("Lease"), format!("{} min", c.lease_secs / 60));
        }
    }

    /// Each Ethernet port in `shown`: its status, and its connection under
    /// it (`ports`: how many the box has, to number them).
    fn ethernet_rows(
        &self,
        rows: &mut Rows,
        ui: &SettingsWindow,
        shown: &[&Interface],
        ports: usize,
    ) {
        for (n, iface) in shown.iter().enumerate() {
            let (status, t) = match iface.state {
                LinkState::Connected => (
                    tr!("Connected · {}", iface
                            .ipv4
                            .as_ref()
                            .map(|c| c.address.as_str())
                            .unwrap_or("")),
                    tone::SUCCESS,
                ),
                LinkState::Configuring => (tr!("Getting an address…"), tone::NORMAL),
                LinkState::NoCarrier => (tr!("No cable"), tone::NORMAL),
                LinkState::Disabled => (tr!("Off"), tone::NORMAL),
                LinkState::Failed => (tr!("No DHCP server answered"), tone::WARNING),
            };
            let name = if ports > 1 {
                tr!("Ethernet {}", n + 1)
            } else {
                "Ethernet".into()
            };
            let r = rows.info(&name, status);
            r.kind = kind::CARD;
            r.tone = t;
            r.icon = icon("ethernet", ui);
            r.busy = iface.state == LinkState::Configuring;
            if n == 0 {
                r.header = tr!("ETHERNET").into();
            }
            self.link_details(rows, iface);
        }
    }

    /// Wi-Fi's switch; on, the connection and the networks in range.
    fn wifi_rows(
        &self,
        rows: &mut Rows,
        ui: &SettingsWindow,
        w: &WifiStatus,
        ethernet: &[&Interface],
        wifi_iface: Option<&Interface>,
    ) {
        let up = |i: &&Interface| i.state == LinkState::Connected;
        let want = self.store.get().wifi_enabled;
        let connected_to = match &w.state {
            WifiState::Connected { ssid } if w.enabled => Some(ssid.clone()),
            _ => None,
        };
        let r = rows.push(RowId::WifiEnabled, "Wi-Fi", "");
        r.kind = kind::SWITCH;
        r.on = want;
        r.header = tr!("WI-FI").into();
        r.icon = icon("wifi", ui);
        r.busy =
            want != w.enabled || (want && matches!(w.state, WifiState::Connecting { .. }));
        r.description = match (want, w.enabled, &w.state) {
            (true, false, _) => tr!("Turning on…"),
            (false, true, _) => tr!("Turning off…"),
            (false, false, _) => tr!("Off. Saved networks are kept."),
            (true, true, WifiState::Connected { ssid }) => tr!("Connected to {}", ssid),
            (true, true, WifiState::Connecting { ssid }) if !ssid.is_empty() => {
                tr!("Connecting to {}…", ssid)
            }
            (true, true, WifiState::Connecting { .. }) => tr!("Connecting…"),
            (true, true, _) => tr!("Not connected"),
        }
        .into();
        if want && w.enabled {
            if let Some(ssid) = &connected_to {
                if ethernet.iter().any(up) {
                    let r = rows.info(tr!("Ethernet is used first"), "");
                    r.icon = icon("info", ui);
                    r.description = tr!("Both are connected: while the cable is plugged in, everything goes over Ethernet. \
                        Wi-Fi stays connected and takes over if the cable is unplugged.")
                        .into();
                }
                let signal = w
                    .networks
                    .iter()
                    .find(|n| n.connected)
                    .map(|n| signal_label(n.signal_dbm))
                    .unwrap_or_default();
                let r = rows.info(
                    tr!("Network"),
                    if signal.is_empty() {
                        ssid.clone()
                    } else {
                        format!("{ssid} · {signal}")
                    },
                );
                r.header = tr!("CONNECTION").into();
                if let Some(i) = wifi_iface {
                    if i.state == LinkState::Configuring {
                        rows.info(tr!("IP address"), tr!("Getting an address…")).busy = true;
                    } else if i.state == LinkState::Failed {
                        rows.info(tr!("IP address"), tr!("No DHCP server answered")).tone =
                            tone::WARNING;
                    }
                    self.link_details(rows, i);
                }
            }
            self.wifi_network_rows(rows, ui, w);
        }
    }

    /// The networks in range, then the row that searches again.
    fn wifi_network_rows(&self, rows: &mut Rows, ui: &SettingsWindow, w: &WifiStatus) {
        for (n, net) in w.networks.iter().enumerate() {
            let connecting =
                matches!(&w.state, WifiState::Connecting { ssid } if *ssid == net.ssid);
            let value = if net.connected {
                tr!("Connected")
            } else if connecting {
                tr!("Connecting…")
            } else if net.known {
                tr!("Saved")
            } else {
                String::new()
            };
            let r = rows.push(RowId::WifiNetwork(net.ssid.clone()), &net.ssid, value);
            r.icon = icon("wifi", ui);
            r.busy = connecting;
            r.tone = if net.connected {
                tone::SUCCESS
            } else {
                tone::NORMAL
            };
            let security = match net.security {
                WifiSecurity::Open => tr!("Open network (no password)"),
                WifiSecurity::Psk => tr!("Password protected"),
                WifiSecurity::Enterprise => tr!("Enterprise (802.1X), not supported yet"),
                WifiSecurity::Wep => tr!("WEP, not supported"),
            };
            r.description =
                format!("{security} · {}", signal_label(net.signal_dbm)).into();
            if n == 0 {
                r.header = tr!("NETWORKS").into();
            }
        }
        let r = rows.push(
            RowId::WifiScan,
            tr!("Search for networks"),
            if w.scanning { tr!("Searching…") } else { String::new() },
        );
        r.kind = kind::ACTION;
        r.busy = w.scanning;
        r.icon = icon("search", ui);
        if w.networks.is_empty() {
            r.header = tr!("NETWORKS").into();
            r.description = tr!("No networks in range yet.").into();
        }
    }

    /// A link's DNS servers, on a row named `name`: the ones typed for
    /// it, else the network's (its DHCP server's, then its IPv6 router's).
    /// OK types them.
    fn dns_row<'r>(&self, rows: &'r mut Rows, iface: &Interface, name: &str) -> &'r mut SettingRow {
        let typed = self
            .store
            .get()
            .dns_servers
            .get(&iface.name)
            .cloned()
            .unwrap_or_default();
        let network: Vec<String> = iface
            .ipv4
            .iter()
            .flat_map(|c| c.dns.iter())
            .chain(&iface.ipv6_dns)
            .cloned()
            .collect();
        let shown = if typed.is_empty() { &network } else { &typed };
        let r = rows.push(
            RowId::Dns(iface.name.clone()),
            name,
            if shown.is_empty() {
                tr!("None")
            } else {
                shown.join(", ")
            },
        );
        r.description = if typed.is_empty() {
            tr!("Automatic: the network's own. OK to type others.")
        } else {
            tr!("Instead of the network's. Empty: Automatic.")
        }
        .into();
        r
    }
}
