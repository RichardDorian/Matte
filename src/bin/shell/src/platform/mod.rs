pub mod gpu;
pub mod headless;
pub mod kms;
pub mod video;
mod xrgb;

pub use xrgb::Xrgb;

/// Grain over the UI (issue #99): a tile where about every other pixel
/// is white at 1/255, premultiplied (1, 1, 1, 1), the rest clear. Over a
/// dark pixel that is one more level (`px * 254 / 255 + 1` rounds up below
/// 128); from mid-grey up, no change. A dark gradient or a shadow's soft
/// edge crosses only a few levels of an 8-bit screen, in bands: this
/// breaks their edges into a grain too fine to see. Random, so it never
/// lines up into a pattern of its own.
fn grain_tile() -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    const SIDE: u32 = 128;
    let mut tile = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(SIDE, SIDE);
    let mut seed = 0x9e37_79b9u32;
    for p in tile.make_mut_slice() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let v = (seed >> 31) as u8;
        *p = slint::Rgba8Pixel { r: v, g: v, b: v, a: v };
    }
    tile
}

/// The grain tile as the UI's `grain` image.
pub fn grain() -> slint::Image {
    slint::Image::from_rgba8_premultiplied(grain_tile())
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::platform::software_renderer::{PremultipliedRgbaColor, TargetPixel};

    #[test]
    fn grain_lifts_dark_pixels_one_level_and_leaves_bright_ones() {
        let tile = grain_tile();
        let px = tile.as_slice();
        assert!(px.iter().all(|p| p.a <= 1 && (p.r, p.g, p.b) == (p.a, p.a, p.a)));
        let on = px.iter().filter(|p| p.a == 1).count();
        assert!(on * 10 > px.len() * 4 && on * 10 < px.len() * 6, "{on} of {}", px.len());
        let grain = PremultipliedRgbaColor {
            red: 1,
            green: 1,
            blue: 1,
            alpha: 1,
        };
        // The ground (Graphite) goes up one level; a light grey stays.
        let mut ground = Xrgb(0x000e_0d0c);
        ground.blend(grain);
        assert_eq!(ground.0, 0x000f_0e0d);
        let mut light = Xrgb(0x00c8_c8c8);
        light.blend(grain);
        assert_eq!(light.0, 0x00c8_c8c8);
    }
}
