//! Pushing the state to the window, after every change.

use super::*;

impl Settings {
    /// Push the state to the window.
    pub(crate) fn sync(&mut self) {
        self.setup_language_preview();
        self.setup_wifi_check();
        self.refresh_search();
        self.bt_scan_check(Instant::now());
        self.want_app_icons();
        self.vpn_stats_check();
        let Some(ui) = self.ui.upgrade() else { return };
        let n = &self.nav;
        ui.set_screen(if n.screen == Screen::Choice { 1 } else { 0 });
        ui.set_setup(self.setup.is_some());
        ui.set_settings_category(n.settings_cat as i32);
        ui.set_show_storage(
            n.settings_cat == CAT_STORAGE && self.setup.is_none() && self.app_sub_page().is_none(),
        );
        ui.set_settings_in_detail(n.settings_in_detail);
        ui.set_settings_row(n.settings_row as i32);
        let (title, mut rows, ids) = self.page_rows();
        if let Some(step) = self.setup {
            self.sync_setup(&ui, step, &mut rows);
        }
        ui.set_detail_title(title.into());
        ui.set_search_query(self.search.query.clone().into());
        ui.set_empty_text(if n.settings_cat == CAT_SEARCH {
            self.search_empty().into()
        } else {
            SharedString::new()
        });
        update_model(&self.m_rows, rows);
        // The subtitles' sample, above their first row (Accessibility).
        let s = self.store.get();
        ui.set_preview_row(
            ids.iter()
                .position(|id| *id == RowId::Choice(ChoiceKind::SubtitleSize))
                .map_or(-1, |i| i as i32),
        );
        ui.set_preview_scale(s.subtitle_size.scale());
        let [r, g, b] = s.subtitle_colour.rgb();
        ui.set_preview_colour(slint::Color::from_rgb_u8(r, g, b));
        ui.set_preview_background(match s.subtitle_background {
            SubtitleBackground::Outline => 0,
            SubtitleBackground::Shadow => 1,
            SubtitleBackground::SemiTransparent => 2,
            SubtitleBackground::Black => 3,
        });
        // Tailscale's sign-in code, above its row.
        match self.tailscale_code(&ids) {
            Some((row, code)) => {
                ui.set_code_row(row as i32);
                ui.set_code(code);
            }
            None => ui.set_code_row(-1),
        }
        self.rows = ids;
        if self.nav.screen == Screen::Choice {
            self.sync_choice(&ui);
        }
    }

    /// The Choice screen's title, options and scroll.
    fn sync_choice(&mut self, ui: &SettingsWindow) {
        let Some(kind) = self.choice.clone() else {
            return;
        };
        let page = self.choice_page(kind);
        // Keep the focused option in view (fixed row heights, 8px apart).
        let focus = self
            .nav
            .choice_focus
            .min(page.options.len().saturating_sub(1));
        let mut top = 0.0;
        let mut tops = Vec::new();
        for o in &page.options {
            tops.push(top);
            top += choice_row_height(o) + 8.0;
        }
        let content = top + 48.0;
        let bottom = tops.get(focus).copied().unwrap_or(0.0)
            + page.options.get(focus).map_or(0.0, choice_row_height);
        let scroll =
            (bottom + 120.0 - CHOICE_VIEWPORT).clamp(0.0, (content - CHOICE_VIEWPORT).max(0.0));
        let parent = match (self.sub_page_device(), self.setup) {
            (Some(id), _) => self.store.get().audio_name(&id, ""),
            (None, Some(step)) => step.label().to_string(),
            (None, None) => category_title(self.nav.settings_cat),
        };
        ui.set_choice_parent(parent.into());
        ui.set_choice_focus(focus as i32);
        ui.set_choice_scroll(scroll);
        update_model(&self.m_choice, choice_rows(&page, true));
        ui.set_choice_title(page.title.into());
        ui.set_choice_intro(page.intro.into());
    }
}
