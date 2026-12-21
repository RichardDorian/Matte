//! Text asked from the system keyboard, and what is done with it.

use super::*;

impl Settings {
    /// Ask for text with the system keyboard.
    pub(crate) fn ask_text(&mut self, request: TextRequest, purpose: TextFor) {
        let id = self.app.text_input(request);
        self.text = Some((id, purpose));
    }

    /// The system keyboard closed.
    pub(crate) fn text_entered(&mut self, id: u32, text: Option<String>) {
        let Some((asked, purpose)) = self.text.take() else {
            return;
        };
        let Some(text) = text.filter(|_| asked == id) else {
            return;
        };
        match purpose {
            TextFor::WifiPassword { ssid } => {
                self.net_request(NetRequest::WifiConnect {
                    ssid: ssid.clone(),
                    passphrase: Some(text),
                });
                self.flash(tr!("Connecting to {}…", ssid), 1);
            }
            TextFor::Vpn(f) => self.vpn_typed(f, text),
            TextFor::Search => self.search_typed(text),
            TextFor::DeviceName => {
                let Some(name) = matte_settings::clean_device_name(&text) else {
                    return self.flash(tr!("A name has 1 to 40 letters"), 2);
                };
                self.name_chosen(name);
            }
            TextFor::TimeServer => {
                let server = text.trim().to_string();
                if !server.is_empty() && matte_settings::parse_time_server(&server).is_none() {
                    return self.flash(tr!("{} isn't a server's name or address", server), 2);
                }
                let server = (!server.is_empty()).then_some(server);
                if let Err(e) = self.store.update(move |s| s.time_server = server.clone()) {
                    self.save_failed(e);
                }
            }
            TextFor::Dns(link) => {
                let servers: Vec<String> = match matte_settings::parse_dns_servers(text.trim()) {
                    Ok(s) => s.iter().map(|a| a.to_string()).collect(),
                    Err(e) => return self.flash(e, 2),
                };
                let r = self.store.update(move |s| {
                    if servers.is_empty() {
                        s.dns_servers.remove(&link);
                    } else {
                        s.dns_servers.insert(link.clone(), servers.clone());
                    }
                });
                if let Err(e) = r {
                    self.save_failed(e);
                }
            }
            TextFor::AudioName { id, reported } => {
                let name = text.trim().to_string();
                // Its own name typed again is no name of the user's.
                let given = (!name.is_empty() && name != reported).then_some(name);
                let r = self.store.update(move |s| {
                    let mut d = s.audio_device(&id);
                    if d.name.is_empty() {
                        d.name = reported.clone();
                    }
                    d.display_name = given.clone();
                    s.audio_devices.insert(id.clone(), d);
                });
                if let Err(e) = r {
                    self.save_failed(e);
                }
            }
        }
    }
}
