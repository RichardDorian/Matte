//! Events: the remote's keys, the system's news and the keyboard's
//! text, and the screens they open.

use crate::{Ask, Do, Head, Item, Screen, Store, COLS, PAGE_TILE, SHOT};
use matte_app::{Action, Event, SystemEvent, TextRequest};

impl Store {
    pub(super) fn event(&mut self, e: Event) {
        match e {
            Event::Action { action, .. } => self.on_action(action),
            Event::System(SystemEvent::Apps { apps }) => {
                let first = self.installed.is_none();
                self.installed = Some(apps);
                self.tiles.borrow_mut().clear();
                if first {
                    // Now it is known what is installed: look for updates.
                    for loc in self
                        .repos
                        .iter()
                        .map(|r| r.location.clone())
                        .collect::<Vec<_>>()
                    {
                        self.after_refresh(&loc);
                    }
                }
            }
            Event::TextEntered { id, text } if Some(id) == self.asking => {
                self.asking = None;
                let what = std::mem::replace(&mut self.ask_for, Ask::Repository);
                match (what, text) {
                    (Ask::Search, Some(t)) => self.search(&t),
                    (Ask::Search, None) => {}
                    (what, Some(t)) => self.signing_in(what, t),
                    (_, None) => {}
                }
            }
            Event::Preferences(p) => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_reduce_motion(p.reduce_motion);
                }
                // The SDK chose the language already: the apps' own text
                // in it too.
                let language = matte_i18n::language();
                for repo in &mut self.repos {
                    for a in repo.index.iter_mut().flat_map(|i| i.apps.iter_mut()) {
                        a.localize(language);
                    }
                }
                self.tiles.borrow_mut().clear();
            }
            _ => {}
        }
    }

    fn on_action(&mut self, action: Action) {
        if !matches!(action, Action::Ok) {
            self.confirm = false;
        }
        match self.screen.clone() {
            Screen::Grid if self.head.is_some() => match action {
                Action::Ok if self.head == Some(Head::Search) => self.ask_search(),
                Action::Ok => self.open_settings(),
                Action::Right => self.head = Some(Head::Settings),
                Action::Left => self.head = Some(Head::Search),
                Action::Down if !self.items().is_empty() => self.head = None,
                Action::Back if !self.query.is_empty() => self.search(""),
                Action::Back => self.app.close(),
                _ => {}
            },
            Screen::Grid => {
                let n = self.items().len();
                let f = self.focus;
                match action {
                    Action::Up if f < COLS => self.head = Some(Head::Search),
                    Action::Back if !self.query.is_empty() => self.search(""),
                    Action::Left if f % COLS > 0 => self.focus -= 1,
                    Action::Right if f % COLS < COLS - 1 && f + 1 < n => self.focus += 1,
                    Action::Up if f >= COLS => self.focus -= COLS,
                    Action::Down if (f / COLS + 1) * COLS < n => self.focus = (f + COLS).min(n - 1),
                    Action::Ok => self.open(),
                    Action::Back => self.app.close(),
                    _ => {}
                }
                if self.focus != f {
                    self.prefetch_focused();
                }
            }
            Screen::Settings => {
                // The repositories, the sign-ins, then Add a repository and
                // Sign in.
                let (r, a) = (self.repos.len(), self.accounts.len());
                let n = r + a + 2;
                match action {
                    Action::Up if self.row > 0 => self.row -= 1,
                    Action::Down if self.row + 1 < n => self.row += 1,
                    Action::Ok if self.row == r + a => self.ask(),
                    Action::Ok if self.row == r + a + 1 => self.ask_sign_in(Ask::Host),
                    Action::Ok if self.row >= r => self.sign_out(self.row - r),
                    Action::Ok => self.remove_repo(self.row),
                    Action::Back => {
                        // Back on the gear it was opened with.
                        self.screen = Screen::Grid;
                        self.head = Some(Head::Settings);
                    }
                    _ => {}
                }
            }
            Screen::App(..) | Screen::Unlisted(_) => {
                let n = self.actions().len();
                if let Some(f) = self.dialog {
                    // "Uninstall <app>?": Cancel or Uninstall; Back is Cancel.
                    match action {
                        Action::Left | Action::Right => self.dialog = Some(1 - f),
                        Action::Ok => {
                            self.dialog = None;
                            if f == 1 {
                                self.press(Do::Remove);
                            }
                        }
                        Action::Back => self.dialog = None,
                        _ => {}
                    }
                    return;
                }
                match action {
                    Action::Left if self.button > 0 => self.button -= 1,
                    Action::Right if self.button + 1 < n => self.button += 1,
                    Action::Ok => {
                        if let Some(what) = self.actions().get(self.button).copied() {
                            self.press(what);
                        }
                    }
                    Action::Back => self.screen = Screen::Grid,
                    _ => {}
                }
            }
        }
    }

    /// OK on a card.
    fn open(&mut self) {
        let Some(item) = self.items().get(self.focus).cloned() else {
            return;
        };
        self.button = 0;
        match item {
            Item::App(loc, a) => {
                // Its latest release: the one kept shows at once, looked up
                // again behind it once old; again if the last lookup failed.
                if !self.fresh(&loc, &a.id) {
                    self.look_up(&loc, &a);
                }
                if let Some(icon) = &a.icon {
                    self.want_picture(icon, PAGE_TILE);
                }
                for shot in a.screenshots.iter().take(2) {
                    self.want_picture(shot, SHOT);
                }
                self.screen = Screen::App(loc, a.id);
            }
            Item::Unlisted(id) => self.screen = Screen::Unlisted(id),
        }
    }

    /// The gear: the store's settings, on its first row.
    fn open_settings(&mut self) {
        self.row = 0;
        self.screen = Screen::Settings;
        self.read_accounts();
    }

    /// The system keyboard for the search bar, what is searched in it.
    pub(super) fn ask_search(&mut self) {
        self.ask_for = Ask::Search;
        self.asking = Some(self.app.text_input(TextRequest {
            title: tr!("Search"),
            subtitle: tr!("The apps of every repository"),
            initial: self.query.clone(),
            max_len: 100,
            done_label: tr!("Search"),
            empty_hint: tr!("Empty: every app again"),
            ..Default::default()
        }));
    }

    /// Narrow the grid to the apps matching `query` (all of them when it
    /// is blank). The first found has the focus; none, the bar keeps it.
    pub(super) fn search(&mut self, query: &str) {
        self.query = query.split_whitespace().collect::<Vec<_>>().join(" ");
        log::info!("store: search {:?}", self.query);
        self.focus = 0;
        self.head = self.items().is_empty().then_some(Head::Search);
        self.prefetch_focused();
    }
}
