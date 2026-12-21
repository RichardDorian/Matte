//! The VPN pages' rows: the list, a saved VPN, the fields and the review.

use super::*;

impl Settings {
    /// What a saved VPN is doing: its value, colour and, if it fails, why.
    pub(crate) fn vpn_state(&self, id: &str) -> (String, i32, Option<String>) {
        let on = self.store.get().vpn_active.as_deref() == Some(id);
        let s = self
            .vpn_status()
            .filter(|s| s.active.as_deref() == Some(id));
        // What the kill switch blocks meanwhile.
        let blocked = match s.map_or(VpnBlocked::Nothing, |s| s.blocked) {
            VpnBlocked::Nothing => None,
            VpnBlocked::Networks => Some(tr!("Its networks are blocked until it connects.")),
            VpnBlocked::Internet => Some(tr!("The internet is blocked until it connects.")),
        };
        let sign_in = s.is_some_and(|s| s.tailscale.login_url.is_some());
        match (on, s.map(|s| &s.state)) {
            (true, Some(VpnState::Connecting)) if id == TAILSCALE && sign_in => (
                tr!("Sign-in needed"),
                tone::WARNING,
                Some(tr!("Scan the code on Tailscale's page with your phone.")),
            ),
            (false, None | Some(VpnState::Off)) => (tr!("Off"), tone::NORMAL, None),
            (false, _) => (tr!("Disconnecting…"), tone::NORMAL, None),
            (true, None | Some(VpnState::Off | VpnState::Connecting)) => {
                (tr!("Connecting…"), tone::NORMAL, blocked)
            }
            (true, Some(VpnState::NoNetwork)) => (
                tr!("No network"),
                tone::WARNING,
                Some(tr!("It connects once Ethernet or Wi-Fi does.")),
            ),
            (true, Some(VpnState::Connected)) => (tr!("Connected"), tone::SUCCESS, None),
            (true, Some(VpnState::Failed { message })) => (
                if blocked.is_some() {
                    tr!("Blocked")
                } else {
                    tr!("Not connected")
                },
                tone::WARNING,
                Some(match blocked {
                    Some(b) => tr!("Couldn't connect{}. {} The box keeps trying.", matte_settings::why(message), b),
                    None => tr!("Couldn't connect{}. The box keeps trying; meanwhile nothing goes through the VPN.", matte_settings::why(message)),
                }),
            ),
        }
    }

    /// The row of Network & internet that opens the VPN page.
    pub(crate) fn vpn_row(&self, rows: &mut Rows, ui: &SettingsWindow) {
        if self.vpn_status().is_none() {
            return;
        }
        let active = self.store.get().vpn_active.as_deref();
        let used = active.and_then(|id| Some((id, self.vpn_name(id)?)));
        let (value, t, why) = used
            .as_ref()
            .map_or((tr!("Off"), tone::NORMAL, None), |(id, _)| self.vpn_state(id));
        let r = rows.push(RowId::VpnOpen(VpnPage::List), "VPN", value.clone());
        r.busy = value.ends_with('…');
        r.header = "VPN".into();
        r.icon = icon("lock", ui);
        r.tone = t;
        r.description = match (used, why) {
            (_, Some(why)) => why,
            (Some((_, name)), None) => name.clone(),
            (None, None) => tr!("Reach a private network from this box."),
        }
        .into();
    }

    fn vpn_list_rows(&self, rows: &mut Rows, ui: &SettingsWindow) {
        let Some(s) = self.vpn_status() else {
            rows.info(tr!("Not available"), "").description =
                tr!("The network service isn't running.").into();
            return;
        };
        let mut header = Some(tr!("SAVED"));
        for p in &s.profiles {
            let (value, t, why) = self.vpn_state(&p.id);
            let r = rows.push(RowId::Vpn(p.id.clone()), &p.name, value.clone());
            r.busy = value.ends_with('…');
            r.header = header.take().unwrap_or_default().into();
            r.icon = icon("lock", ui);
            r.tone = t;
            let start = match self.store.get().vpn_at_startup.as_deref() {
                Some(id) if id == p.id => tr!(" · Connects at startup"),
                _ => String::new(),
            };
            r.description = why
                .unwrap_or_else(|| tr!("WireGuard · {}{}", p.endpoint, start))
                .into();
        }
        if let Some(t) = s.tailscale.version.as_ref().map(|_| &s.tailscale) {
            let (value, tone, why) = self.vpn_state(TAILSCALE);
            let r = rows.push(RowId::Vpn(TAILSCALE.into()), "Tailscale", value.clone());
            r.busy = value.ends_with('…');
            r.header = header.take().unwrap_or_default().into();
            r.icon = icon("lock", ui);
            r.tone = tone;
            let start = match self.store.get().vpn_at_startup.as_deref() {
                Some(TAILSCALE) => tr!(" · Connects at startup"),
                _ => String::new(),
            };
            r.description = why
                .unwrap_or_else(|| match &t.account {
                    Some(a) => tr!("Tailscale · {}{}", a, start),
                    None => tr!("Tailscale · Signed out{}", start),
                })
                .into();
        }
        let r = rows.push(RowId::VpnAdd, tr!("Add a VPN"), "");
        r.kind = kind::ACTION;
        r.icon = icon("plus", ui);
        r.description = tr!("WireGuard or Tailscale.").into();
    }

    pub(crate) fn vpn_rows(
        &self,
        p: &VpnPage,
        ui: &SettingsWindow,
    ) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        match p {
            VpnPage::Saved(id) => self.vpn_saved_rows(id, &mut rows),
            VpnPage::List => self.vpn_list_rows(&mut rows, ui),
            VpnPage::Add => {
                let r = rows.push(RowId::VpnOpen(VpnPage::Usb), tr!("From a USB drive"), "");
                r.header = tr!("WIREGUARD").into();
                r.icon = icon("folder", ui);
                r.description =
                    tr!("A .conf file, at the top of the drive or in a folder named wireguard.").into();
                let r = rows.push(RowId::VpnOpen(VpnPage::Type), tr!("Type it in"), "");
                r.icon = icon("keyboard", ui);
                r.description =
                    tr!("The keys and addresses, with the remote or a keyboard plugged in.").into();
                self.tailscale_add_rows(&mut rows, ui);
                // Their place, until they exist: nothing happens on OK.
                for (n, (name, what)) in NOT_YET.into_iter().enumerate() {
                    let r = rows.info(name, tr!("Not supported yet"));
                    r.description = what.into();
                    if n == 0 {
                        r.header = tr!("OTHER VPNS").into();
                    }
                }
            }
            VpnPage::Usb => match &self.vpn.files {
                None => {
                    rows.info(tr!("Looking for files…"), "").busy = true;
                }
                Some(files) if files.is_empty() => {
                    rows.info(tr!("No configuration found"), "").description =
                        tr!("Plug in a drive with a .conf file.").into();
                }
                Some(files) => {
                    for f in files {
                        let r = rows.push(RowId::VpnFile(f.path.clone()), &f.name, &*f.drive);
                        r.icon = icon("folder", ui);
                    }
                }
            },
            VpnPage::Stats(id) => self.vpn_stats_rows(id, &mut rows),
            VpnPage::Tailscale => self.tailscale_rows(&mut rows, ui),
            VpnPage::Edit(id) => {
                self.vpn_field_rows(&mut rows);
                let r = rows.push(RowId::VpnSaveEdit(id.clone()), tr!("Save changes"), "");
                r.kind = kind::ACTION;
                r.description = tr!("It reconnects if in use.").into();
            }
            VpnPage::Type => {
                self.vpn_field_rows(&mut rows);
                let r = rows.push(RowId::VpnTyped, tr!("Continue"), "");
                r.kind = kind::ACTION;
                r.description = tr!("Shows what this VPN does before it is added.").into();
            }
            VpnPage::Review => {
                if let Some(d) = &self.vpn.draft {
                    let r = rows.push(RowId::VpnSave { connect: true }, tr!("Add and connect"), "");
                    r.kind = kind::ACTION;
                    let r = rows.push(RowId::VpnSave { connect: false }, tr!("Add"), "");
                    r.kind = kind::ACTION;
                    let c = &d.config;
                    details(
                        &mut rows,
                        &VpnProfile {
                            address: c.address.to_string(),
                            endpoint: c.server().map(|s| s.1.to_string()).unwrap_or_default(),
                            public_key: c
                                .server()
                                .map(|s| s.0.public_key.to_base64())
                                .unwrap_or_default(),
                            routes: c.routes().map(|r| r.to_string()).collect(),
                            dns: c.dns.iter().map(|d| d.to_string()).collect(),
                            mtu: c.mtu,
                            listen_port: c.listen_port.filter(|p| *p != 0),
                            keepalive: c.server().and_then(|s| s.0.keepalive).filter(|k| *k != 0),
                            notes: c.notes.clone(),
                            ..Default::default()
                        },
                    );
                }
            }
        }
        rows.finish()
    }

    /// The fields, typed or being changed.
    fn vpn_field_rows(&self, rows: &mut Rows) {
        for f in Field::ALL {
            let text = self.vpn.field(f);
            let value = match (text.is_empty(), f.secret()) {
                (true, _) if self.vpn.keeps(f) => tr!("Unchanged"),
                (true, _) if f.required() => tr!("Required"),
                (true, _) if f.advanced() => tr!("Auto"),
                (true, _) => tr!("Optional"),
                (false, true) => "••••••••".into(),
                (false, false) => text.into(),
            };
            let r = rows.push(RowId::VpnField(f), f.label(), value);
            r.description = f.description().into();
            if let Err(e) = f.check(text) {
                r.tone = tone::WARNING;
                r.description = format!("{e}.").into();
            }
            if f == Field::Mtu {
                r.header = tr!("ADVANCED").into();
            }
            let has = self.vpn.before.as_ref().is_some_and(|b| b.preshared_key);
            if f == Field::PresharedKey && has && text.is_empty() {
                let r = rows.push(RowId::VpnDropPreshared, tr!("Remove the preshared key"), "");
                r.kind = kind::SWITCH;
                r.on = self.vpn.drop_preshared;
                r.description = tr!("If the server no longer asks for one.").into();
            }
        }
    }

    fn vpn_saved_rows(&self, id: &str, rows: &mut Rows) {
        let Some(p) = self.vpn_profile(id) else {
            rows.info(tr!("Removed"), "").description = tr!("This VPN is no longer saved.").into();
            return;
        };
        let (value, t, why) = self.vpn_state(id);
        let r = rows.push(RowId::VpnSwitch(id.into()), tr!("Use this VPN"), value.clone());
        r.busy = value.ends_with('…');
        r.kind = kind::SWITCH;
        r.on = self.store.get().vpn_active.as_deref() == Some(id);
        r.description = why
            .unwrap_or_else(|| match value.clone() {
                v if v == tr!("Off") => tr!("One VPN is used at a time."),
                v => v,
            })
            .into();
        r.tone = t;
        let at_startup = self.vpn_at_startup_row(id, rows);
        self.kill_switch_row(p, at_startup, rows);
        let r = rows.push(RowId::VpnEdit(id.into()), tr!("Edit"), "");
        r.kind = kind::ACTION;
        r.description = tr!("Its name, server, networks, DNS and keys.").into();
        if value == tr!("Connected") {
            let r = rows.push(RowId::VpnOpen(VpnPage::Stats(id.into())), tr!("Statistics"), "");
            r.description = tr!("Data received and sent, speed, time connected.").into();
        }
        details(rows, p);
        let r = rows.push(
            RowId::Choice(ChoiceKind::VpnRemove(id.into())),
            tr!("Remove this VPN"),
            "",
        );
        r.kind = kind::ACTION;
        r.tone = tone::DANGER;
        r.description = tr!("Deletes its keys from the box.").into();
    }

    /// Its *Connect at startup*; whether it is on.
    pub(crate) fn vpn_at_startup_row(&self, id: &str, rows: &mut Rows) -> bool {
        let start = self.store.get().vpn_at_startup.as_deref();
        let other = start.filter(|s| *s != id).and_then(|s| self.vpn_name(s));
        let r = rows.push(RowId::VpnAtStartup(id.into()), tr!("Connect at startup"), "");
        r.kind = kind::SWITCH;
        r.on = start == Some(id);
        r.description = match other {
            _ if r.on => tr!("Used each time the box starts, even if it was off before."),
            Some(o) => tr!("{} connects at startup now; this one would instead.", o),
            None => tr!("Off: after a restart, it is used only once you turn it on."),
        }
        .into();
        r.on
    }

    fn kill_switch_row(&self, p: &VpnProfile, at_startup: bool, rows: &mut Rows) {
        let on = self.store.get().vpn_kill_switch.contains(&p.id);
        let what = if routes_label(&p.routes) == tr!("Everything") {
            tr!("the internet is blocked")
        } else {
            tr!("its networks are blocked")
        };
        // netd took this VPN up but couldn't set it: never let it look safe.
        let missing = on
            && self.vpn_status().is_some_and(|s| {
                s.active.as_ref() == Some(&p.id) && s.state != VpnState::Off && !s.kill_switch
            });
        let r = rows.push(RowId::VpnKillSwitch(p.id.clone()), tr!("Kill switch"), "");
        r.kind = kind::SWITCH;
        r.on = on;
        r.description = match (on, at_startup) {
            _ if missing => tr!("The box couldn't set it: traffic may go out directly."),
            (false, _) => tr!("Off: if the VPN drops, the box goes out directly."),
            (true, true) => {
                tr!("If the VPN drops, {} until it's back. Your local network still works.", what)
            }
            (true, false) => tr!("If the VPN drops, {} until it's back. After a restart, only once you use this VPN.", what),
        }
        .into();
        if missing {
            r.tone = tone::WARNING;
        }
    }

    pub(crate) fn vpn_remove_page(&self, id: &str) -> ChoicePage {
        let name = self.vpn_name(id).unwrap_or_else(|| "this VPN".into());
        let intro = match id {
            TAILSCALE => tr!("Signs out, and deletes Tailscale."),
            _ => tr!("Its keys are deleted."),
        };
        let opt = |label: String, description: &str, value| ChoiceOption {
            label,
            description: description.into(),
            unavailable: None,
            value,
        };
        ChoicePage {
            title: tr!("Remove {}?", name),
            intro,
            options: vec![
                opt(tr!("Cancel"), "", ChoiceValue::Cancel),
                opt(tr!("Remove"), "", ChoiceValue::VpnRemove),
            ],
            current: usize::MAX,
        }
    }
}

/// What a VPN does.
fn details(rows: &mut Rows, p: &VpnProfile) {
    let r = rows.info(tr!("Through the VPN"), routes_label(&p.routes));
    r.header = tr!("DETAILS").into();
    r.description = tr!("Your local network is always reached directly.").into();
    rows.info(tr!("Server"), p.endpoint.clone());
    rows.info(tr!("Server's public key"), p.public_key.clone());
    rows.info(tr!("Address in the VPN"), p.address.clone());
    rows.info(
        "DNS",
        if p.dns.is_empty() {
            tr!("The network's own")
        } else {
            p.dns.join(", ")
        },
    );
    for (label, n) in [
        ("MTU".to_string(), p.mtu),
        (tr!("Persistent keepalive"), p.keepalive),
        (tr!("Listen port"), p.listen_port),
    ] {
        // Only what was chosen: Auto says nothing.
        if let Some(n) = n {
            rows.info(label, n.to_string());
        }
    }
    for n in &p.notes {
        let r = rows.info(tr!("Not used"), "");
        r.tone = tone::WARNING;
        r.description = n.as_str().into();
    }
}
