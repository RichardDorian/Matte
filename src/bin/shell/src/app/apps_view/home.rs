//! Home's rows: the cards apps publish, their pictures decoded off the UI
//! thread.

use super::*;

impl Shell {
    /// What apps publish changed: Home's rows, and its featured titles if
    /// theirs changed.
    pub(super) fn content_changed(&mut self) {
        self.home_rows_changed();
        let order = self.app_order();
        let order: Vec<&str> = order.iter().map(String::as_str).collect();
        let featured: Vec<_> = self
            .apps
            .content
            .featured(&order)
            .into_iter()
            .map(|(a, i)| (a.to_string(), i.clone()))
            .collect();
        if featured != self.apps_featured {
            self.apps_featured = featured;
            self.load_featured();
        }
        self.system_news();
    }

    /// Rebuild Home's rows from what is published, decoding pictures not
    /// seen yet (off the UI thread: the cards show without them meanwhile).
    pub(in crate::app) fn home_rows_changed(&mut self) {
        let order = self.app_order();
        let order: Vec<&str> = order.iter().map(String::as_str).collect();
        let rows = self.apps.content.rows(&order);
        let mut missing = Vec::new();
        let mut model = Vec::new();
        self.apps.rows.clear();
        for (app, channel) in rows {
            let entry = self.apps.registry.get(app);
            let color = entry.map_or(slint::Color::from_rgb_u8(0x3A, 0x40, 0x4A), |a| {
                data::rgb(a.manifest.color)
            });
            let title = match channel.kind {
                ChannelKind::ContinueWatching if channel.title.is_empty() => {
                    tr!("Continue watching")
                }
                ChannelKind::UpNext if channel.title.is_empty() => tr!("Up next"),
                ChannelKind::Trending if channel.title.is_empty() => tr!("Trending"),
                _ => channel.title.clone(),
            };
            let cards: Vec<HomeCard> = channel
                .items
                .iter()
                .map(|i| {
                    let picture = i
                        .image
                        .as_ref()
                        .and_then(|p| match self.apps.pictures.get(p) {
                            Some(img) => img.clone(),
                            None => {
                                missing.push(p.clone());
                                None
                            }
                        });
                    HomeCard {
                        title: i.title.as_str().into(),
                        subtitle: i.subtitle.as_str().into(),
                        has_picture: picture.is_some(),
                        picture: picture.unwrap_or_default(),
                        progress: i.progress.map_or(-1.0, |p| p.clamp(0.0, 1.0)),
                        color,
                    }
                })
                .collect();
            self.apps.rows.push((
                app.to_string(),
                channel.items.iter().map(|i| i.uri.clone()).collect(),
            ));
            model.push(HomeRow {
                title: title.into(),
                app: entry
                    .map(|a| a.manifest.name.as_str())
                    .unwrap_or(app)
                    .into(),
                cards: ModelRc::new(VecModel::from(cards)),
            });
        }
        self.m_home_rows.set_vec(model);
        missing.sort();
        missing.dedup();
        if !missing.is_empty() {
            for p in &missing {
                // Decoding: not asked for again meanwhile.
                self.apps.pictures.insert(p.clone(), None);
            }
            let scale = self.picture_scale();
            std::thread::Builder::new()
                .name("cards".into())
                .spawn(move || {
                    let decoded: Vec<(String, Option<slint::SharedPixelBuffer<slint::Rgb8Pixel>>)> =
                        missing
                            .into_iter()
                            .map(|p| {
                                let img = fill_picture(&p, CARD, scale);
                                (p, img)
                            })
                            .collect();
                    on_ui(move |s| {
                        for (p, img) in decoded {
                            s.apps.pictures.insert(p, img.map(slint::Image::from_rgb8));
                        }
                        s.home_rows_changed();
                    });
                })
                .ok();
        }
    }
}
