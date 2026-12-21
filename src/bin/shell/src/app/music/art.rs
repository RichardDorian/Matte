//! The cover art: made at each of its sizes on a thread, from the picture
//! the player found.

use super::*;

/// The cover art's sizes on the stage: the player's, its About panel's, and
/// Quick settings'.
pub(in crate::app) const COVER: f32 = 560.0;
const COVER_ABOUT: f32 = 208.0;
const COVER_QUICK: f32 = 88.0;
const COVER_HOME: f32 = 48.0;
/// The music's card in Quick settings (ui/quick.slint).
const CARD_QUICK: (f32, f32) = (528.0, 196.0);

/// The cover art at each of its sizes.
#[derive(Clone)]
pub(in crate::app) struct Art {
    pub(in crate::app) cover: slint::Image,
    pub(in crate::app) about: slint::Image,
    pub(in crate::app) quick: slint::Image,
    pub(in crate::app) home: slint::Image,
    /// The cover blurred and darkened, the whole stage.
    pub(in crate::app) backdrop: slint::Image,
    /// The cover blurred, behind the music's card in Quick settings.
    pub(in crate::app) card: slint::Image,
}

type Pixels = slint::SharedPixelBuffer<slint::Rgb8Pixel>;

/// The cover at `path` blurred and darkened over the ground, at `size`:
/// blurred small (a few dozen pixels say all a blur keeps), then brought
/// to its size. `keep` is how much of the picture stays, in percent.
fn blurred(img: &image::RgbImage, small: (u32, u32), keep: u32, size: (u32, u32)) -> Pixels {
    let mut small = image::imageops::blur(&matte_picture::cover_rgb(img, small), 5.0);
    for p in small.pixels_mut() {
        for (c, ground) in p.0.iter_mut().zip([0x0B_u32, 0x0D, 0x10]) {
            *c = ((*c as u32 * keep + ground * (100 - keep)) / 100) as u8;
        }
    }
    matte_picture::rgb_buffer(&matte_picture::resize_rgb(&small, size))
}

/// The cover at `path` for each place (cover, About, Quick settings, Home,
/// backdrop, the card in Quick settings), off the UI thread.
fn make_art(path: &str, scale: f32) -> Result<[Pixels; 6], String> {
    let img = matte_picture::open(std::path::Path::new(path))?.into_rgb8();
    let square = |side: f32| {
        matte_picture::rgb_buffer(&matte_picture::cover_rgb(
            &img,
            matte_picture::px((side, side), scale),
        ))
    };
    Ok([
        square(COVER),
        square(COVER_ABOUT),
        square(COVER_QUICK),
        square(COVER_HOME),
        // Dark enough for white text wherever it is.
        blurred(&img, (64, 36), 30, matte_picture::px((1920.0, 1080.0), scale)),
        // Small, the card keeps more of the colours: its text is on the
        // left, where a blur is even.
        blurred(&img, (64, 24), 45, matte_picture::px(CARD_QUICK, scale)),
    ])
}

impl Shell {
    /// Show the cover at `path` (None: there is none).
    pub(super) fn music_art(&mut self, path: Option<String>) {
        if path.is_some() && path == self.music.art_path {
            return;
        }
        self.music.art_path = path;
        self.music_art_load();
    }

    /// Make the cover's pictures on a thread; the last one's stay until
    /// they are in.
    pub(in crate::app) fn music_art_load(&mut self) {
        let Some(path) = self.music.art_path.clone() else {
            self.music.art = None;
            return;
        };
        let scale = self.picture_scale();
        std::thread::Builder::new()
            .name("cover".into())
            .spawn(move || {
                let made = make_art(&path, scale);
                on_ui(move |s| {
                    if s.music.art_path.as_ref() != Some(&path) {
                        return; // another piece since
                    }
                    s.music.art = match made {
                        Ok([cover, about, quick, home, backdrop, card]) => Some(Art {
                            cover: slint::Image::from_rgb8(cover),
                            about: slint::Image::from_rgb8(about),
                            quick: slint::Image::from_rgb8(quick),
                            home: slint::Image::from_rgb8(home),
                            backdrop: slint::Image::from_rgb8(backdrop),
                            card: slint::Image::from_rgb8(card),
                        }),
                        Err(e) => {
                            log::warn!("cover art: {path}: {e}");
                            None
                        }
                    };
                    s.sync();
                });
            })
            .ok();
    }
}
