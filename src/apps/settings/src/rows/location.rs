//! System > Location and Time zone: the countries, the regions and their
//! cities, and what choosing one sets.

use super::*;

impl Settings {
    /// System > Time zone: the regions, and one region's cities.
    pub(super) fn zone_rows(&self, region: Option<&str>) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let all = self.zones.get_or_init(zones::list);
        let used = self.store.get().time_zone.clone();
        let Some(region) = region else {
            let r = rows.push(RowId::Zone(None), "UTC", "");
            r.kind = kind::ACTION;
            if used.is_none() {
                r.value = tr!("In use").into();
                r.tone = tone::SUCCESS;
                // Nothing to open: no chevron.
                r.kind = kind::INFO;
            }
            let mut regions: Vec<&str> = all.iter().map(|z| z.region()).collect();
            regions.dedup();
            for (i, name) in regions.into_iter().enumerate() {
                let city = used
                    .as_deref()
                    .filter(|z| z.split('/').next() == Some(name))
                    .map(zones::city);
                let page = RowId::System(SystemPage::Region(name.into()));
                let r = rows.push(page, name, city.unwrap_or_default());
                if i == 0 {
                    r.header = tr!("REGIONS").into();
                }
            }
            return rows.finish();
        };
        for z in all.iter().filter(|z| z.region() == region) {
            let r = rows.push(RowId::Zone(Some(z.id.clone())), z.city(), "");
            r.kind = kind::ACTION;
            r.description = z.country.as_str().into();
            if used.as_ref() == Some(&z.id) {
                r.value = tr!("In use").into();
                r.tone = tone::SUCCESS;
            }
        }
        rows.finish()
    }

    /// Country `code`'s name, as the time zone data has it.
    pub(crate) fn country_name(&self, code: &str) -> String {
        let all = self.zones.get_or_init(zones::list);
        all.iter()
            .find(|z| z.code == code)
            .map_or_else(|| code.to_string(), |z| z.country.clone())
    }

    /// System > Location, and setup's Location step: the countries where
    /// the box's language is spoken most, then every one by name.
    pub(crate) fn country_rows(&self) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let all = self.zones.get_or_init(zones::list);
        let countries = zones::countries(all);
        let s = self.store.get();
        let language = s.language.as_deref().unwrap_or(matte_i18n::SOURCE);
        let suggested: Vec<_> = zones::countries_for_language(language)
            .iter()
            .filter_map(|c| countries.iter().find(|(code, _)| code == c))
            .collect();
        let mut push = |code: &str, name: &str, header: Option<String>| {
            let r = rows.push(RowId::Country(code.into()), name, "");
            r.kind = kind::ACTION;
            if s.country.as_deref() == Some(code) {
                r.value = tr!("In use").into();
                r.tone = tone::SUCCESS;
            }
            if let Some(h) = header {
                r.header = h.into();
            }
        };
        for (i, (code, name)) in suggested.iter().enumerate() {
            push(code, name, (i == 0).then(|| tr!("SUGGESTED")));
        }
        for (i, (code, name)) in countries.iter().enumerate() {
            push(code, name, (i == 0).then(|| tr!("ALL COUNTRIES")));
        }
        rows.finish()
    }

    /// A country with several time zones: them, by city, with the part of
    /// the country each is for.
    pub(super) fn country_zone_rows(&self, code: &str) -> (Vec<SettingRow>, Vec<RowId>) {
        let mut rows = Rows::default();
        let all = self.zones.get_or_init(zones::list);
        let used = self.store.get().time_zone.clone();
        let mut list = zones::of_country(all, code);
        list.sort_by_cached_key(|z| matte_i18n::sort_key(&z.city()));
        for z in list {
            let r = rows.push(RowId::Zone(Some(z.id.clone())), z.city(), "");
            r.kind = kind::ACTION;
            r.description = z.comment.as_str().into();
            if used.as_ref() == Some(&z.id) {
                r.value = tr!("In use").into();
                r.tone = tone::SUCCESS;
            }
        }
        rows.finish()
    }

    /// Country `code` chosen: saved, with its time zone when it has one
    /// (else its zones open to choose the city) and, in setup, the
    /// keyboard layout sold there.
    pub(super) fn country_chosen(&mut self, code: String) -> std::io::Result<()> {
        let all = self.zones.get_or_init(zones::list);
        let zones: Vec<String> = zones::of_country(all, &code)
            .iter()
            .map(|z| z.id.clone())
            .collect();
        let s = self.store.get();
        let language = matte_i18n::resolve(s.language.as_deref());
        let layout = self
            .setup
            .and_then(|_| KeyboardLayout::for_place(&code, language));
        // Its only zone; with several, the one in use if it is there.
        let zone = match zones.as_slice() {
            [one] => Some(one.clone()),
            _ => s.time_zone.clone().filter(|z| zones.contains(z)),
        };
        let several = zones.len() > 1;
        let country = code.clone();
        let zone_now = zone.clone();
        self.store.update(move |s| {
            s.country = Some(country.clone());
            if let Some(z) = &zone_now {
                s.time_zone = Some(z.clone());
            }
            if let Some(l) = layout {
                s.keyboard_layout = l;
            }
        })?;
        if several {
            // The city, on a page of its own (on the one in use, if any).
            self.open_system_page(SystemPage::Country(code));
            Ok(())
        } else {
            while self.nav.sub_depth() > 0 {
                self.nav.close_sub_page();
            }
            self.setup_answered();
            Ok(())
        }
    }
}
