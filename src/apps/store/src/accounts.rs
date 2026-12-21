//! Sign-ins to registries and GitHub, which appd keeps (issue #103).

use crate::{later, spawn, Ask, Store};
use matte_app::{TextLayout, TextRequest, Tone};

impl Store {
    /// The sign-ins appd keeps, read again (on a thread: appd may be slow).
    pub(super) fn read_accounts(&mut self) {
        if matte_app::headless() {
            return;
        }
        spawn("accounts", || {
            use matte_api::appd;
            let r = appd::call::<_, appd::CredentialsReply>(appd::CREDENTIALS, &matte_api::Empty {});
            later(move |s| match r {
                Ok(r) => {
                    s.accounts = r.hosts.into_iter().map(|c| (c.host, c.username)).collect();
                }
                Err(e) => log::warn!("store: sign-ins: {}", appd::reason(&e)),
            });
        });
    }

    /// The system keyboard, for the next part of a sign-in.
    pub(super) fn ask_sign_in(&mut self, what: Ask) {
        let (title, subtitle, secret, min_len, layout, done) = match &what {
            Ask::Host => (
                tr!("Sign in"),
                tr!("Where: github.com for private GitHub repositories and their packages, or a registry such as registry.example.org"),
                false,
                3,
                TextLayout::Address,
                tr!("Next"),
            ),
            Ask::User(host) => (
                tr!("User name"),
                tr!("For {}. Empty with a GitHub token.", host),
                false,
                0,
                TextLayout::Address,
                tr!("Next"),
            ),
            Ask::Secret(host, _) => (
                tr!("Password or token"),
                tr!("For {}. A GitHub token needs read access to the repository and its packages.", host),
                true,
                1,
                TextLayout::Text,
                tr!("Sign in"),
            ),
            Ask::Repository => return self.ask(),
            Ask::Search => return self.ask_search(),
        };
        self.ask_for = what;
        self.asking = Some(self.app.text_input(TextRequest {
            title,
            subtitle,
            secret,
            min_len,
            max_len: 4096,
            done_label: done,
            layout,
            ..Default::default()
        }));
    }

    /// The keyboard gave the next part of a sign-in (None: it was left).
    pub(super) fn signing_in(&mut self, what: Ask, text: String) {
        match what {
            Ask::Host => self.ask_sign_in(Ask::User(text.trim().to_string())),
            Ask::User(host) => self.ask_sign_in(Ask::Secret(host, text.trim().to_string())),
            Ask::Secret(host, user) => {
                let name = host.clone();
                spawn("sign in", move || {
                    use matte_api::appd;
                    let r = appd::call::<_, matte_api::Empty>(
                        appd::SET_CREDENTIAL,
                        &appd::SetCredential {
                            host,
                            username: user,
                            secret: text,
                        },
                    );
                    later(move |s| {
                        match r {
                            Ok(_) => s.app.flash(tr!("Signed in to {}", name), Tone::Success),
                            Err(e) => {
                                let e = appd::reason(&e);
                                log::warn!("store: signing in to {name}: {e}");
                                let plain = tr!("Couldn't sign in to {}. Try again later.", name);
                                s.app
                                    .flash(matte_settings::reason_or(e, plain), Tone::Warning)
                            }
                        }
                        s.read_accounts();
                        // Repositories that couldn't be read may be private.
                        for i in 0..s.repos.len() {
                            if s.repos[i].error.is_some() {
                                s.refresh(i);
                            }
                        }
                    });
                });
            }
            Ask::Repository => self.add_repo(&text),
            Ask::Search => self.search(&text),
        }
    }

    /// OK on a sign-in: OK again forgets it.
    pub(super) fn sign_out(&mut self, i: usize) {
        let Some((host, _)) = self.accounts.get(i).cloned() else {
            return;
        };
        if !self.confirm {
            self.confirm = true;
            return;
        }
        self.confirm = false;
        spawn("sign out", move || {
            use matte_api::appd;
            let r = appd::call::<_, matte_api::Empty>(
                appd::REMOVE_CREDENTIAL,
                &appd::Host { host: host.clone() },
            );
            later(move |s| {
                match r {
                    Ok(_) => s.app.flash(tr!("Signed out of {}", host), Tone::Success),
                    Err(e) => {
                        let e = appd::reason(&e);
                        log::warn!("store: signing out of {host}: {e}");
                        let plain = tr!("Couldn't sign out of {}. Try again later.", host);
                        s.app
                            .flash(matte_settings::reason_or(e, plain), Tone::Warning)
                    }
                }
                s.read_accounts();
            });
        });
    }
}
