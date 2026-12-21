//! What OK does on the VPN pages: opening them, saving, changing and
//! removing a VPN, and reading configurations from drives.

use super::*;

impl Settings {
    /// OK on one of the VPN rows.
    pub(crate) fn vpn_activate(&mut self, id: RowId) -> std::io::Result<()> {
        match id {
            RowId::Vpn(id) if id == TAILSCALE => self.open_vpn_page(VpnPage::Tailscale),
            RowId::Vpn(id) => self.open_vpn_page(VpnPage::Saved(id)),
            RowId::VpnAdd => {
                self.vpn.forget();
                self.open_vpn_page(VpnPage::Add);
            }
            RowId::VpnOpen(p) => {
                let usb = p == VpnPage::Usb;
                self.open_vpn_page(p);
                if usb {
                    self.vpn_look_for_files();
                }
            }
            RowId::VpnSwitch(id) => {
                return self.store.update(move |s| {
                    s.vpn_active = match &s.vpn_active {
                        Some(a) if *a == id => None,
                        _ => Some(id.clone()),
                    }
                })
            }
            RowId::VpnAtStartup(id) => {
                return self.store.update(move |s| {
                    s.vpn_at_startup = match &s.vpn_at_startup {
                        Some(a) if *a == id => None,
                        _ => Some(id.clone()),
                    }
                })
            }
            RowId::VpnKillSwitch(id) => {
                return self.store.update(move |s| {
                    let on = &mut s.vpn_kill_switch;
                    match on.iter().position(|x| *x == id) {
                        Some(i) => {
                            on.remove(i);
                        }
                        None => on.push(id.clone()),
                    }
                })
            }
            RowId::VpnFile(path) => {
                let name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                // A drive may be slow: never on the UI thread.
                std::thread::spawn(move || {
                    let r = read_file(&path);
                    later(move |s| {
                        if s.vpn_page() != Some(&VpnPage::Usb) {
                            return;
                        }
                        match r {
                            Ok(text) => s.vpn_review(name, text),
                            Err(e) => s.flash(e, 2),
                        }
                    });
                });
            }
            RowId::VpnField(f) => {
                let key = matches!(
                    f,
                    Field::PrivateKey | Field::PublicKey | Field::PresharedKey
                );
                let request = TextRequest {
                    title: f.label(),
                    subtitle: f.description(),
                    initial: self.vpn.field(f).into(),
                    secret: f.secret(),
                    max_len: match f {
                        Field::Name => crate::MAX_NAME,
                        _ if key => 44,
                        _ if f.advanced() => 5,
                        _ => 400,
                    },
                    done_label: tr!("Save"),
                    layout: if key || f == Field::Name || f.advanced() {
                        TextLayout::Text
                    } else {
                        TextLayout::Address
                    },
                    ..Default::default()
                };
                self.ask_text(request, TextFor::Vpn(f));
            }
            RowId::VpnTyped => {
                if let Some(f) = self.vpn.wrong_field() {
                    self.flash(tr!("{} is missing or wrong", f.label()), 2);
                    return Ok(());
                }
                let name = match self.vpn.typed_name.as_str() {
                    "" => "WireGuard".to_string(),
                    n => n.into(),
                };
                self.vpn_review(name, self.vpn.typed.to_conf());
            }
            RowId::VpnEdit(id) => {
                if let Some(p) = self.vpn_profile(&id).cloned() {
                    self.vpn.edit(p);
                    self.open_vpn_page(VpnPage::Edit(id));
                }
            }
            RowId::VpnDropPreshared => self.vpn.drop_preshared = !self.vpn.drop_preshared,
            RowId::VpnSaveEdit(id) => self.vpn_save_edit(id),
            RowId::VpnSave { connect } => self.vpn_save(connect),
            _ => {}
        }
        Ok(())
    }

    /// The system keyboard closed on one of the fields. A wrong value is
    /// kept, and said on its row: it is corrected, not typed again.
    pub(crate) fn vpn_typed(&mut self, f: Field, text: String) {
        *self.vpn.field_mut(f) = text.trim().to_string();
    }

    /// Show what a configuration does, or why it can't be used.
    pub(crate) fn vpn_review(&mut self, name: String, text: String) {
        match matte_wireguard::parse(&text) {
            Ok(config) => {
                self.vpn.draft = Some(Draft { name, text, config });
                self.open_vpn_page(VpnPage::Review);
            }
            // What to correct in the file: kept on screen (decision 0062).
            Err(e) => self.flash(e, 2),
        }
    }

    fn vpn_save(&mut self, connect: bool) {
        let Some(d) = self.vpn.draft.take() else {
            return;
        };
        let name = d.name.clone();
        let req = NetRequest::VpnImport {
            name: d.name,
            config: d.text,
        };
        self.back_to_vpn_list();
        services::request("netd", req, move |r: Result<NetResponse, String>| {
            later(move |s| match r {
                Ok(NetResponse::VpnAdded { id }) => {
                    s.flash(tr!("{} added", name), 0);
                    if connect {
                        // Also at startup, unless another one is chosen.
                        let r = s.store.update(move |s| {
                            s.vpn_active = Some(id.clone());
                            s.vpn_at_startup.get_or_insert_with(|| id.clone());
                        });
                        if let Err(e) = r {
                            s.save_failed(e);
                        }
                    }
                }
                // Already said for the viewer ("Too many VPNs are saved...").
                Ok(NetResponse::Error { message }) => s.toast(message, 2),
                r => {
                    if let Err(e) = r {
                        log::warn!("netd unreachable: {e}");
                    }
                    s.toast(tr!("The network service isn't responding. Try again."), 2);
                }
            });
        });
    }

    /// Save what was changed. The page closes once netd took it: refused,
    /// what was typed is still there.
    fn vpn_save_edit(&mut self, id: String) {
        if let Some(f) = self.vpn.wrong_field() {
            return self.flash(tr!("{} is missing or wrong", f.label()), 2);
        }
        let changes = self.vpn.changes();
        if changes == VpnChanges::default() {
            return self.vpn_edit_done(&id);
        }
        let req = NetRequest::VpnEdit {
            id: id.clone(),
            changes,
        };
        services::request("netd", req, move |r: Result<NetResponse, String>| {
            later(move |s| match r {
                Ok(NetResponse::Ok) => {
                    s.flash(tr!("Changes saved"), 0);
                    s.vpn_edit_done(&id);
                }
                // Already said for the viewer ("Too many VPNs are saved...").
                Ok(NetResponse::Error { message }) => s.toast(message, 2),
                r => {
                    if let Err(e) = r {
                        log::warn!("netd unreachable: {e}");
                    }
                    s.toast(tr!("The network service isn't responding. Try again."), 2);
                }
            });
        });
    }

    /// Back to the VPN's page, if its fields are still on screen.
    fn vpn_edit_done(&mut self, id: &str) {
        if matches!(self.vpn_page(), Some(VpnPage::Edit(x)) if x == id) {
            self.nav.close_sub_page();
            self.vpn_page_closed();
        }
    }

    pub(crate) fn vpn_remove(&mut self, id: String) -> std::io::Result<()> {
        let name = self.vpn_name(&id).unwrap_or_else(|| "VPN".into());
        self.net_request(match id.as_str() {
            TAILSCALE => NetRequest::TailscaleRemove,
            _ => NetRequest::VpnRemove { id: id.clone() },
        });
        self.back_to_vpn_list();
        self.flash(tr!("{} removed", name), 1);
        self.store.update(move |s| {
            if s.vpn_active.as_ref() == Some(&id) {
                s.vpn_active = None;
            }
            if s.vpn_at_startup.as_ref() == Some(&id) {
                s.vpn_at_startup = None;
            }
            s.vpn_kill_switch.retain(|x| *x != id);
        })
    }

    /// devd's drives changed.
    pub(crate) fn vpn_volumes(&mut self, volumes: Vec<Volume>) {
        self.vpn.volumes = volumes;
        if self.vpn_page() == Some(&VpnPage::Usb) {
            self.vpn_look_for_files();
        }
    }

    fn vpn_look_for_files(&mut self) {
        self.vpn.files = None;
        let volumes = self.vpn.volumes.clone();
        std::thread::spawn(move || {
            let files = find_files(&volumes);
            later(move |s| {
                // Drives that changed meanwhile are being read again.
                if s.vpn.volumes == volumes {
                    s.keep_focus(|s| s.vpn.files = Some(files));
                }
            });
        });
    }
}
