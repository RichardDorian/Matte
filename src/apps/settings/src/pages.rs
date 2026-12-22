//! The pages under a category's own rows: each opened from a row of the
//! page below it, stacked as deep as `nav` says. Which page is open says
//! what is on screen, whatever the category (VPN's pages keep their own
//! stack, `vpn::VpnUi`).

use super::*;

/// A page opened from a row.
#[derive(Debug, Clone, PartialEq)]
pub enum Page {
    /// Display > Advanced.
    DisplayAdvanced,
    /// An audio device's settings, by its id.
    AudioDevice(String),
    /// Sound > Disabled devices.
    DisabledDevices,
    /// A paired Bluetooth device's page, by address.
    BtDevice(String),
    /// Pair a new device: what the scan finds.
    BtPair,
    /// An app's page, by its id (from Apps or Storage).
    App(String),
    /// The box's name (issue #183).
    Name,
    /// System > Advanced.
    Advanced,
    /// System updates (decision 0054).
    Updates,
    /// Location: the countries (decision 0045).
    Countries,
    /// The time zones of one country (its ISO 3166 code) that has several.
    Country(String),
    /// Time zone: the regions.
    Zones,
    /// One region's cities.
    Region(String),
    /// What the devices report, and the developers' switches.
    Diagnostics,
    /// One of Diagnostics' pages.
    Diag(DiagPage),
}

impl Settings {
    /// The innermost page open, if one is (`None` on a category's own
    /// rows, and on VPN's pages).
    pub(crate) fn page(&self) -> Option<Page> {
        let depth = self.nav.sub_depth();
        (depth > 0).then(|| self.pages.get(depth - 1).cloned()).flatten()
    }

    /// Open `page` from the focused row, focus on what is in use there (the
    /// zone, the country, the name) or on the way to it.
    pub(crate) fn open_page(&mut self, page: Page) {
        self.pages.truncate(self.nav.sub_depth());
        self.pages.push(page);
        self.nav.open_sub_page();
        let ids = self.page_rows().2;
        let s = self.store.get();
        let zone = s.time_zone.clone();
        let region = zone.as_deref().and_then(|z| z.split('/').next());
        let name = s.device_name().to_string();
        let country = s.country.clone();
        if let Some(i) = ids.iter().position(|id| match id {
            RowId::Zone(z) => *z == zone,
            RowId::Country(c) => Some(c) == country.as_ref(),
            RowId::DeviceName(n) => n.as_deref() == Some(&name),
            RowId::Page(Page::Region(r)) => Some(r.as_str()) == region,
            _ => false,
        }) {
            self.nav.settings_row = i;
        }
    }

    /// Close the innermost page from code (a device forgotten), as Back
    /// would.
    pub(crate) fn close_page(&mut self) {
        self.nav.close_sub_page();
        self.pages.truncate(self.nav.sub_depth());
    }

    /// Close every page: the category's own rows again.
    pub(crate) fn close_pages(&mut self) {
        while self.nav.sub_depth() > 0 {
            self.close_page();
        }
    }

    /// Back closed a page (`nav` already did): what it leaves behind.
    pub(crate) fn page_closed(&mut self) {
        let depth = self.nav.sub_depth();
        let closed = self.pages.get(depth).cloned();
        self.pages.truncate(depth);
        match closed {
            // Not one of these: VPN's.
            None if self.nav.settings_cat == CAT_NETWORK => self.vpn_page_closed(),
            None => {}
            Some(Page::App(_)) => {
                self.app_usage = None;
                // Cleared or uninstalled from Storage: its list is
                // measured again.
                if self.nav.settings_cat == CAT_STORAGE {
                    self.measure_storage_apps();
                }
            }
            Some(Page::AudioDevice(id)) => self.focus_device_row(&id),
            Some(_) => {}
        }
    }

    /// The title of `page`.
    pub(crate) fn page_title(&self, page: &Page) -> String {
        match page {
            Page::DisplayAdvanced | Page::Advanced => tr!("Advanced"),
            Page::AudioDevice(id) => self.store.get().audio_name(id, ""),
            Page::DisabledDevices => tr!("Disabled devices"),
            Page::BtDevice(address) => self
                .bt_device(address)
                .map(|d| d.name.clone())
                .unwrap_or_else(|| address.clone()),
            Page::BtPair => tr!("Pair a new device"),
            Page::App(id) => self
                .apps
                .iter()
                .find(|a| a.id == *id)
                .map(|a| a.name.clone())
                .unwrap_or_default(),
            Page::Name => tr!("Name"),
            Page::Updates => tr!("Updates"),
            Page::Countries => tr!("Location"),
            Page::Country(c) => self.country_name(c),
            Page::Zones => tr!("Time zone"),
            Page::Region(r) => r.clone(),
            Page::Diagnostics => tr!("Diagnostics"),
            Page::Diag(p) => p.title(),
        }
    }

    /// The rows of `page`.
    pub(crate) fn rows_of(&self, page: &Page, ui: &SettingsWindow) -> (Vec<SettingRow>, Vec<RowId>) {
        match page {
            Page::DisplayAdvanced => self.display_advanced_rows(),
            Page::AudioDevice(id) => self.audio_device_rows(id),
            Page::DisabledDevices => self.disabled_rows(ui),
            Page::BtDevice(address) => self.bt_device_rows(address),
            Page::BtPair => self.bt_pair_rows(ui),
            Page::App(id) => self.app_page_rows(id),
            Page::Name => self.name_rows(),
            Page::Advanced => self.advanced_rows(),
            Page::Updates => self.update_rows(),
            Page::Countries => self.country_rows(),
            Page::Country(c) => self.country_zone_rows(c),
            Page::Zones => self.zone_rows(None),
            Page::Region(r) => self.zone_rows(Some(r)),
            Page::Diagnostics => self.diagnostics_rows(),
            Page::Diag(p) => self.diag_page_rows(*p),
        }
    }
}
