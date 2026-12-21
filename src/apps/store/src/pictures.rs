//! Pictures: tiles and screenshots fetched and made for the window's
//! scale, and installed apps' banners.

use crate::repo::StoreApp;
use crate::{
    fetch, later, spawn, CardData, Screen, Store, GRID_TILE, PAGE_TILE, PICTURES_FRESH, SHOT,
};
use slint::{ComponentHandle, SharedString};
use std::path::Path;
use matte_app::AppInfo;

fn rgb(hex: &str) -> slint::Color {
    let c = |i: usize| {
        hex.get(i..i + 2)
            .and_then(|s| u8::from_str_radix(s, 16).ok())
            .unwrap_or(0)
    };
    slint::Color::from_rgb_u8(c(1), c(3), c(5))
}

impl Store {
    /// The window's scale: pictures are made at their size times it, so
    /// that the renderer copies them pixel for pixel.
    pub(super) fn scale(&self) -> f32 {
        self.ui
            .upgrade()
            .map_or(1.0, |ui| ui.window().scale_factor())
    }

    /// The scale changed (the shell's display mode): every picture is made
    /// again, from the files kept on disk.
    pub(super) fn rescale_pictures(&mut self) {
        self.pictures_scale = self.scale();
        self.pictures.clear();
        self.tiles.borrow_mut().clear();
        let mut want: Vec<(String, (f32, f32))> = self
            .repos
            .iter()
            .filter_map(|r| r.index.as_ref())
            .flat_map(|i| i.apps.iter())
            .filter_map(|a| a.icon.clone())
            .map(|icon| (icon, GRID_TILE))
            .collect();
        if let Screen::App(loc, id) = &self.screen {
            if let Some(a) = self.store_app(loc, id) {
                want.extend(a.icon.iter().map(|i| (i.clone(), PAGE_TILE)));
                want.extend(a.screenshots.iter().take(2).map(|s| (s.clone(), SHOT)));
            }
        }
        for (url, size) in want {
            self.want_picture(&url, size);
        }
    }

    /// Fetch a picture for `size` (logical pixels), once.
    pub(super) fn want_picture(&mut self, url: &str, size: (f32, f32)) {
        let px = matte_picture::px(size, self.scale());
        let key = (url.to_string(), px);
        if self.pictures.contains_key(&key) || matte_app::headless() {
            return;
        }
        self.pictures.insert(key.clone(), None);
        let cache = self.cache.clone();
        spawn("picture", move || {
            // The copy kept shows at once (issue #85); the server is asked
            // whether it changed at most once a day.
            let kept = cache.kept(&key.0);
            if let Some(buf) = kept.as_ref().and_then(|b| fetch::picture(b, px).ok()) {
                let k = key.clone();
                later(move |s| {
                    s.pictures.insert(k, Some(matte_picture::rgba_image(buf)));
                });
                if cache.fresh(&key.0, PICTURES_FRESH) {
                    return;
                }
            }
            let r = cache
                .fetch(&key.0, 8 << 20)
                .and_then(|b| {
                    if kept.as_ref() == Some(&b) {
                        Err(String::new()) // unchanged: already shown
                    } else {
                        Ok(b)
                    }
                })
                .and_then(|b| fetch::picture(&b, px));
            if matches!(&r, Err(e) if e.is_empty()) {
                return;
            }
            if let Err(e) = &r {
                log::warn!("store: picture {}: {e}", key.0);
            }
            if let Ok(buf) = r {
                later(move |s| {
                    s.pictures.insert(key, Some(matte_picture::rgba_image(buf)));
                });
            }
        });
    }

    /// The picture at `url` made for `size` (logical pixels), once there.
    pub(super) fn picture(&self, url: Option<&str>, size: (f32, f32)) -> Option<slint::Image> {
        let key = (url?.to_string(), matte_picture::px(size, self.scale()));
        self.pictures.get(&key).cloned().flatten()
    }

    /// The tile an installed app draws on Home: its manifest's, its
    /// banner made for `size` (logical pixels).
    pub(super) fn installed_tile(&self, a: &AppInfo, size: (f32, f32)) -> Option<CardData> {
        let px = matte_picture::px(size, self.scale());
        self.tiles
            .borrow_mut()
            .entry((a.dir.clone(), px))
            .or_insert_with(|| {
                let m = matte_app::manifest::load(Path::new(&a.dir)).ok()?;
                // Its banner.
                let picture = std::fs::read(&m.banner)
                    .ok()
                    .and_then(|b| fetch::picture(&b, px).ok())
                    .map(matte_picture::rgba_image);
                Some(CardData {
                    color: slint::Color::from_argb_encoded(0xFF00_0000 | m.color),
                    // Its banner, else its colour and two letters.
                    icon: SharedString::default(),
                    mono: m.mono.into(),
                    has_picture: picture.is_some(),
                    picture: picture.unwrap_or_default(),
                    ..Default::default()
                })
            })
            .clone()
    }

    /// An app's tile: the repository's picture, or the installed app's
    /// banner, or its colour and two letters. Pictures made for `size`.
    pub(super) fn tile(&self, a: &StoreApp, size: (f32, f32)) -> CardData {
        if let Some(p) = self.picture(a.icon.as_deref(), size) {
            return CardData {
                color: rgb(&a.color),
                picture: p,
                has_picture: true,
                ..Default::default()
            };
        }
        if let Some(t) = self
            .installed(&a.id)
            .and_then(|i| self.installed_tile(i, size))
        {
            return t;
        }
        CardData {
            color: rgb(&a.color),
            mono: a.mono.as_str().into(),
            ..Default::default()
        }
    }
}
