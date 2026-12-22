//! What both UIs show, and what happens to it: the same titles, pictures
//! and key presses, frame by frame.

use image::imageops::FilterType;

pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Opaque RGBA.
    pub pixels: Vec<u8>,
}

pub struct App {
    pub name: &'static str,
    pub color: [u8; 3],
    pub picture: Picture,
}

pub struct Featured {
    pub title: &'static str,
    pub details: &'static str,
    pub overview: &'static str,
    pub backdrop: Picture,
}

pub struct Card {
    pub title: String,
    pub subtitle: &'static str,
    pub picture: Picture,
    /// 0 to 1.
    pub progress: f32,
}

pub struct Row {
    pub title: &'static str,
    pub app: &'static str,
    pub cards: Vec<Card>,
}

pub struct Content {
    pub apps: Vec<App>,
    pub featured: Vec<Featured>,
    pub rows: Vec<Row>,
}

const BANNERS: [&[u8]; 5] = [
    include_bytes!("../../../apps/files/banner.png"),
    include_bytes!("../../../apps/discs/banner.png"),
    include_bytes!("../../../apps/settings/banner.png"),
    include_bytes!("../../../apps/store/banner.png"),
    include_bytes!("../../../apps/iptv/banner.png"),
];

/// A film still stand-in: soft lights over a dark ground, with grain, so
/// that no renderer gets a flat picture. (The shell's backdrops aren't in
/// the repository.)
fn still(width: u32, height: u32, seed: u32) -> Picture {
    let lights: Vec<[f32; 6]> = (0..4)
        .map(|i| {
            let n = |k: u32| {
                let h = (seed * 31 + i * 7 + k + 1).wrapping_mul(0x9e37_79b9);
                (h >> 8 & 0xffff) as f32 / 65535.0
            };
            [n(0), n(1) * 0.7, 0.15 + n(2) * 0.3, n(3), n(4), n(5)]
        })
        .collect();
    let mut noise = 0x9e37_79b9u32 ^ (seed + 1);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
            let mut c = [14.0f32, 13.0, 12.0];
            for l in &lights {
                let d = ((u - l[0]).powi(2) + (v - l[1]).powi(2) * 0.4) / (l[2] * l[2]);
                let light = 150.0 / (1.0 + 6.0 * d * d);
                for (c, l) in c.iter_mut().zip(&l[3..]) {
                    *c += light * l * (1.0 - v * 0.6);
                }
            }
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let grain = (noise & 7) as f32 - 3.5;
            pixels.extend(c.map(|c| (c + grain).clamp(0.0, 255.0) as u8));
            pixels.push(255);
        }
    }
    Picture {
        width,
        height,
        pixels,
    }
}

impl Content {
    /// `scale`: pixels per UI pixel. Pictures are made at the size they are
    /// drawn, as the shell does.
    pub fn new(scale: u32) -> Self {
        let app = |i: usize, name, color| {
            let banner = image::load_from_memory(BANNERS[i % BANNERS.len()])
                .expect("an app's banner")
                .resize_to_fill(229 * scale, 129 * scale, FilterType::Triangle)
                .to_rgba8();
            App {
                name,
                color,
                picture: Picture {
                    width: banner.width(),
                    height: banner.height(),
                    pixels: banner.into_raw(),
                },
            }
        };
        let featured = |seed, title, details, overview| Featured {
            title,
            details,
            overview,
            backdrop: still(1920 * scale, 1080 * scale, seed),
        };
        let row = |seed: u32, title, app| Row {
            title,
            app,
            cards: (0..8)
                .map(|i| Card {
                    title: format!("{title}, card {}", i + 1),
                    subtitle: "Season 1 · Episode 4",
                    picture: still(420 * scale, 237 * scale, seed + i),
                    progress: 0.1 + 0.1 * i as f32,
                })
                .collect(),
        };
        Self {
            apps: vec![
                app(0, "Files", [0x1E, 0x7A, 0x50]),
                app(1, "CD/DVD/Blu-ray", [0x8C, 0x3A, 0x55]),
                app(2, "Settings", [0x4A, 0x46, 0x41]),
                app(3, "App Store", [0x2B, 0x5D, 0x9B]),
                app(4, "IPTV", [0x6A, 0x4A, 0x9B]),
                app(5, "Cinema", [0x1E, 0x7A, 0x50]),
                app(6, "Music", [0x8C, 0x3A, 0x55]),
                app(7, "Photos", [0x4A, 0x46, 0x41]),
                app(8, "Radio", [0x2B, 0x5D, 0x9B]),
            ],
            featured: vec![
                featured(
                    1,
                    "The Long Way Home",
                    "2026 · Film · Adventure, Drama · 2h 52m · 12",
                    "After ten years at sea, a captain turns his last ship around. The way back crosses waters no chart has, and a crew that no longer wants to go home.",
                ),
                featured(
                    2,
                    "Night Signal",
                    "2026 · Series · Science fiction · 1 season",
                    "A radio operator on a mountain hears tomorrow's weather report. Then she hears her own name.",
                ),
                featured(
                    3,
                    "Paper Cities",
                    "2025 · Film · Animation · 1h 34m",
                    "Two sisters fold a city out of old newspapers, and wake up in it. To leave, they have to read what is written on its walls.",
                ),
            ],
            rows: vec![
                row(10, "Continue watching", "Files"),
                row(20, "Recently added", "Files"),
            ],
        }
    }
}

/// Where the viewer is: what the shell's navigation gives the UI.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    /// 1 apps, 2 rows (home.slint's `zone`).
    pub zone: i32,
    pub app: usize,
    pub row: usize,
    pub card: usize,
    pub featured: usize,
    /// Seconds since midnight.
    pub clock: u32,
}

/// Where every scenario starts: the first app, at 20:41.
pub const START: View = View {
    zone: 1,
    app: 0,
    row: 0,
    card: 0,
    featured: 0,
    clock: 20 * 3600 + 41 * 60,
};

/// The time as the top bar shows it, with the seconds to change more often.
pub fn clock_text(s: u32) -> String {
    format!("{:02}:{:02}:{:02}", s / 3600 % 24, s / 60 % 60, s % 60)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Scenario {
    /// Right held along the apps, then Left: a tile grows, the row scrolls.
    Apps,
    /// Down into the rows, along the cards, and back up: the page scrolls.
    Rows,
    /// One featured title after the other: full-screen pictures cross-fade.
    Featured,
    /// Only the clock changes: the smallest redraw there is.
    Clock,
}

impl Scenario {
    pub const ALL: [Self; 4] = [Self::Apps, Self::Rows, Self::Featured, Self::Clock];

    pub fn name(self) -> &'static str {
        match self {
            Self::Apps => "apps",
            Self::Rows => "rows",
            Self::Featured => "featured",
            Self::Clock => "clock",
        }
    }

    /// The view at frame `n`, 60 a second. A held key repeats about 8 times
    /// a second: a step every 8 frames.
    pub fn view(self, n: usize) -> View {
        let mut v = START;
        let step = n / 8;
        match self {
            Self::Apps => v.app = 8 - (step % 16).abs_diff(8),
            Self::Rows => {
                // 0 on the apps; 1 to 7 along a row; 8 to 14 along the next.
                let s = step % 16;
                if (1..15).contains(&s) {
                    v.zone = 2;
                    v.row = (s - 1) / 7;
                    v.card = (s - 1) % 7;
                }
            }
            Self::Featured => v.featured = n / 60 % 3,
            Self::Clock => v.clock += n as u32,
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenarios_stay_inside_the_content_and_move() {
        let c = Content::new(1);
        for s in Scenario::ALL {
            let views: Vec<View> = (0..600).map(|n| s.view(n)).collect();
            for v in &views {
                assert!(v.app < c.apps.len());
                assert!(v.row < c.rows.len());
                assert!(v.card < c.rows[v.row].cards.len());
                assert!(v.featured < c.featured.len());
            }
            assert!(views.iter().any(|v| *v != views[0]), "{s:?} does nothing");
        }
    }
}
