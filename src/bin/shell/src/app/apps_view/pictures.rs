//! Apps' pictures: their tiles, made for the window's scale, and made
//! again when it changes.

use super::*;

/// The picture at `path` filling `size` (logical pixels) at `scale`,
/// cropped in the middle.
pub(in crate::app) fn fill_picture(
    path: &str,
    size: (f32, f32),
    scale: f32,
) -> Option<slint::SharedPixelBuffer<slint::Rgb8Pixel>> {
    let img = match matte_picture::open(std::path::Path::new(path)) {
        Ok(i) => i.into_rgb8(),
        Err(e) => {
            log::warn!("apps: {path}: {e}");
            return None;
        }
    };
    let img = matte_picture::cover_rgb(&img, matte_picture::px(size, scale));
    Some(matte_picture::rgb_buffer(&img))
}

impl Shell {
    /// Every app's tile (one without an icon shows it as it starts), its
    /// picture made for the window's scale; the Apps tab's from them.
    pub(super) fn make_tiles(&mut self, ui: &AppWindow) {
        let scale = self.picture_scale();
        self.apps.pictures_scale = scale;
        let tiles: Vec<AppEntry> = self
            .apps
            .registry
            .apps
            .iter()
            .map(|a| {
                let m = &a.manifest;
                let img = match matte_picture::open(&m.banner) {
                    Ok(img) => Some(img.into_rgba8()),
                    // An app without a banner.
                    Err(_) if m.banner.as_os_str().is_empty() => None,
                    Err(e) => {
                        log::warn!("apps: {}: {e}", m.banner.display());
                        None
                    }
                };
                let at = |size| {
                    img.as_ref()
                        .map(|i| {
                            let i = matte_picture::cover_rgba(i, matte_picture::px(size, scale));
                            matte_picture::rgba_image(matte_picture::rgba_buffer(&i))
                        })
                        .unwrap_or_default()
                };
                AppEntry {
                    name: m.name.as_str().into(),
                    color: data::rgb(m.color),
                    // Its banner, else its colour and two letters.
                    icon: Default::default(),
                    mono: m.mono.as_str().into(),
                    has_picture: img.is_some(),
                    picture: at(HOME_TILE),
                    grid_picture: at(GRID_TILE),
                    installing: false,
                    progress: -1.0,
                }
            })
            .collect();
        self.apps.tiles = self
            .apps
            .registry
            .apps
            .iter()
            .map(|a| a.manifest.id.clone())
            .zip(tiles.iter().cloned())
            .collect();
        self.apps.icons = self
            .apps
            .registry
            .apps
            .iter()
            .filter_map(|a| {
                let m = &a.manifest;
                let path = &m.icon;
                // Sandboxed apps have no icon file (their tile is a layer).
                if path.as_os_str().is_empty() {
                    return None;
                }
                let img = matte_picture::open(path)
                    .map_err(|e| log::warn!("apps: {}: {e}", path.display()))
                    .ok()?
                    .into_rgba8();
                let img = matte_picture::cover_rgba(&img, matte_picture::px(TOAST_ICON, scale));
                Some((
                    m.id.clone(),
                    matte_picture::rgba_image(matte_picture::rgba_buffer(&img)),
                ))
            })
            .collect();
        let apps = &self.apps.registry.apps;
        let icons: Vec<AppEntry> = apps
            .iter()
            .zip(tiles)
            .filter(|(a, _)| a.manifest.launcher)
            .map(|(_, t)| t)
            .collect();
        ui.set_all_apps(ModelRc::new(VecModel::from(icons)));
    }

    /// The window's scale: pictures are made at their size times it, so
    /// that the renderer copies them pixel for pixel (`matte_picture`).
    pub(in crate::app) fn picture_scale(&self) -> f32 {
        self.ui
            .upgrade()
            .map_or(1.0, |ui| ui.window().scale_factor())
    }

    /// The scale changed (another display mode): every picture is made
    /// again for it.
    pub(super) fn rescale_pictures(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        log::info!("pictures: made again at scale {}", self.picture_scale());
        self.make_tiles(&ui);
        self.home_tiles();
        self.apps.pictures.clear();
        self.live_rescale();
        self.home_rows_changed();
        self.load_featured();
        self.reload_poster();
        self.music_art_load();
        self.player.seeking.shown = None;
        self.player.seeking.asked = None;
    }
}
