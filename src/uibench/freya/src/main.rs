//! Home with Freya, in Rust only: home.slint and topbar.slint, same places,
//! sizes, colours and motion. Not ported, as nothing in the scenarios shows
//! it: the text title's logo, tiles being moved or installed, music, VPN
//! and batteries in the top bar.

mod host;
mod motion;

use freya_core::elements::image::{Image, ImageHandle};
use freya_core::prelude::*;
use freya_engine::prelude::{
    AlphaType, ColorType, ISize, ImageInfo, Paint, PaintCap, PaintStyle, SkPath, SkPathFillType,
    wrap_pixels,
};
use host::Host;
use matte_uibench::scene::{Content, Picture, START, View, clock_text};
use matte_uibench::{Pixels, Renderer, Ui};
use motion::{EASE, EASE_IN_OUT, Motion, use_animated};
use std::rc::Rc;
use std::time::Duration;
use torin::prelude::{Alignment, Position, Size};

mod theme {
    pub const GROUND: u32 = 0xFF0E0D0C;
    pub const SURFACE_2: u32 = 0xFF211F1D;
    pub const TEXT: u32 = 0xFFF2EEE7;
    pub const TEXT_2: u32 = 0xFFB4ADA3;
    pub const TEXT_3: u32 = 0xFF968F85;
    pub const ACCENT: u32 = 0xFF7AB8FF;
    pub const FOCUS: u32 = 0xFFFFFFFF;
    pub const SHADOW_2: u32 = 0x99000000;
    pub const UI: &str = "Inter";
    pub const DISPLAY: &str = "Space Grotesk";
    pub const RADIUS_TILE: f32 = 20.0;
    pub const MARGIN_X: f32 = 96.0;
    pub const FOCUS_MOVE: u64 = 110;
    pub const ROW_SCROLL: u64 = 180;
    pub const FEATURED_FADE: u64 = 900;
    pub const FEATURED_TEXT_FADE: u64 = 300;
}
use theme::*;

mod icons {
    pub const PLAY: &str = "M7 4v16l13-8z";
    pub const WIFI: &str = "M5 12.55a11 11 0 0 1 14 0M1.42 9a16 16 0 0 1 21.16 0M8.53 16.11a6 6 0 0 1 6.95 0M11.5 20a0.5 0.5 0 1 0 1 0a0.5 0.5 0 1 0 -1 0";
    pub const GEAR: &str = "M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z";
}

struct TileData {
    name: &'static str,
    picture: ImageHandle,
}

struct FeaturedData {
    title: &'static str,
    details: &'static str,
    overview: &'static str,
    backdrop: ImageHandle,
}

struct CardData {
    title: String,
    subtitle: &'static str,
    picture: ImageHandle,
    progress: f32,
}

struct RowData {
    title: &'static str,
    app: &'static str,
    cards: Vec<CardData>,
}

struct Data {
    apps: Vec<TileData>,
    featured: Vec<FeaturedData>,
    rows: Vec<RowData>,
}

/// What components find with `use_consume`.
#[derive(Clone)]
struct Shared {
    data: Rc<Data>,
    view: State<View>,
    /// Apart from the view: only the clock is drawn again when it changes.
    clock: State<u32>,
}

fn handle(p: &Picture) -> ImageHandle {
    ImageHandle::from_rgba(
        p.width,
        p.height,
        Bytes::copy_from_slice(&p.pixels),
        AlphaType::Opaque,
    )
    .expect("a whole picture")
}

// ---- Pieces ----

/// At `x`, `y` in its parent, over what has a lower `layer` there.
fn place(x: f32, y: f32, w: f32, h: f32, layer: i16) -> Rect {
    rect()
        .position(Position::new_absolute().left(x).top(y))
        .width(Size::px(w))
        .height(Size::px(h))
        .layer(layer)
}

fn text(s: impl Into<std::borrow::Cow<'static, str>>, size: f32, weight: i32, color: u32) -> Label {
    label()
        .text(s)
        .font_family(UI)
        .font_size(size)
        .font_weight(FontWeight::from(weight))
        .color(color)
        .max_lines(1)
}

/// A picture that covers its box.
fn cover(picture: &ImageHandle, w: f32, h: f32) -> Image {
    image(picture.clone())
        .width(Size::px(w))
        .height(Size::px(h))
        .aspect_ratio(AspectRatio::Max)
        .image_cover(ImageCover::Center)
        .sampling_mode(SamplingMode::Bilinear)
}

#[derive(Clone, Copy, PartialEq)]
enum Ink {
    Fill,
    Stroke(f32),
}

/// An SVG path scaled from `view` (its viewBox: x, y, width) to `w`.
/// Freya has no path element: this draws on its canvas, already moved there.
#[derive(PartialEq)]
struct PathShape {
    d: &'static str,
    view: (f32, f32, f32),
    size: (f32, f32),
    color: u32,
    ink: Ink,
}

impl Component for PathShape {
    fn render(&self) -> impl IntoElement {
        let path = use_hook(|| {
            let mut p = SkPath::from_svg(self.d).expect("a path");
            p.set_fill_type(SkPathFillType::EvenOdd);
            Rc::new(p)
        });
        let (view, size, ink) = (self.view, self.size, self.ink);
        let mut paint = Paint::default();
        paint.set_anti_alias(true);
        paint.set_color(freya_engine::prelude::SkColor::new(self.color));
        if let Ink::Stroke(width) = ink {
            paint.set_style(PaintStyle::Stroke);
            paint.set_stroke_width(width);
            paint.set_stroke_cap(PaintCap::Round);
        }
        rect()
            .width(Size::px(size.0))
            .height(Size::px(size.1))
            .background(RenderCallback::new(move |c| {
                if let RenderTarget::Background { canvas, .. } = &c.target {
                    let k = size.0 / view.2;
                    canvas.save();
                    canvas.scale((k, k));
                    canvas.translate((-view.0, -view.1));
                    canvas.draw_path(&path, &paint);
                    canvas.restore();
                }
            }))
    }
}

fn icon(d: &'static str, size: f32, color: u32, ink: Ink) -> PathShape {
    PathShape {
        d,
        view: (0.0, 0.0, 24.0),
        size: (size, size),
        color,
        ink,
    }
}

/// Components.slint's FocusRing around a box of `w` x `h` at 0, 0.
#[derive(PartialEq)]
struct FocusRing {
    focused: bool,
    w: f32,
    h: f32,
}

impl Component for FocusRing {
    fn render(&self) -> impl IntoElement {
        let g = use_animated(if self.focused { 8.0 } else { 0.0 }, FOCUS_MOVE, EASE);
        place(-g, -g, self.w + 2.0 * g, self.h + 2.0 * g, 3)
            .corner_radius(RADIUS_TILE + 8.0)
            .maybe(self.focused, |r| {
                r.border(
                    Border::new()
                        .fill(FOCUS)
                        .width(4.0)
                        .alignment(BorderAlignment::Inner),
                )
            })
    }
}

/// The picture of a tile or a card: a rounded box that grows with the
/// focus, its picture cut by it, its shadow and its ring.
#[derive(PartialEq)]
struct Tile {
    picture: ImageHandle,
    focused: bool,
    size: (f32, f32),
    grow: f32,
    picture_size: (f32, f32),
    progress: Option<f32>,
}

impl Component for Tile {
    fn render(&self) -> impl IntoElement {
        let s = use_animated(if self.focused { self.grow } else { 1.0 }, FOCUS_MOVE, EASE);
        let (w, h) = (self.size.0 * s, self.size.1 * s);
        let (pw, ph) = self.picture_size;
        place((self.size.0 - w) / 2.0, (self.size.1 - h) / 2.0, w, h, 1)
            .child(
                place(0.0, 0.0, w, h, 1)
                    .corner_radius(RADIUS_TILE)
                    .background(SURFACE_2)
                    .overflow(Overflow::Clip)
                    .maybe(self.focused, |r| {
                        r.shadow(Shadow::new().y(16.0).blur(40.0).color(SHADOW_2))
                    })
                    .child(
                        place((w - pw) / 2.0, (h - ph) / 2.0, pw, ph, 1).child(cover(
                            &self.picture,
                            pw,
                            ph,
                        )),
                    )
                    .maybe_child(self.progress.map(|p| {
                        place(16.0, h - 20.0, w - 32.0, 6.0, 4)
                            .corner_radius(3.0)
                            .background(0x40FFFFFF)
                            .child(
                                place(0.0, 0.0, (w - 32.0) * p, 6.0, 1)
                                    .corner_radius(3.0)
                                    .background(ACCENT),
                            )
                    })),
            )
            .child(FocusRing {
                focused: self.focused,
                w,
                h,
            })
    }
}

// ---- Home ----

#[derive(PartialEq)]
struct Backdrop {
    index: usize,
    shown: bool,
}

impl Component for Backdrop {
    fn render(&self) -> impl IntoElement {
        let shared = use_consume::<Shared>();
        let o = use_animated(self.shown as u8 as f32, FEATURED_FADE, EASE_IN_OUT);
        place(0.0, 0.0, 1920.0, 1080.0, self.index as i16).maybe_child(
            (o > 0.0).then(|| {
                cover(&shared.data.featured[self.index].backdrop, 1920.0, 1080.0).opacity(o)
            }),
        )
    }
}

#[derive(PartialEq)]
struct FeaturedText {
    index: usize,
    shown: bool,
    details: f32,
}

impl Component for FeaturedText {
    fn render(&self) -> impl IntoElement {
        let shared = use_consume::<Shared>();
        let o =
            use_animated(self.shown as u8 as f32, FEATURED_TEXT_FADE, EASE_IN_OUT) * self.details;
        let f = &shared.data.featured[self.index];
        place(MARGIN_X, 125.0, 900.0, 560.0, 12).maybe_child((o > 0.0).then(|| {
            rect()
                .width(Size::px(900.0))
                .height(Size::px(560.0))
                .main_align(Alignment::End)
                .spacing(16.0)
                .opacity(o)
                .child(
                    label()
                        .text(f.title)
                        .width(Size::px(540.0))
                        .font_family(DISPLAY)
                        .font_size(64.0)
                        .font_weight(FontWeight::from(600))
                        .color(TEXT),
                )
                .child(text(f.details, 22.0, 500, TEXT_2))
                .child(
                    text(f.overview, 24.0, 400, TEXT)
                        .width(Size::px(900.0))
                        .max_lines(3)
                        .text_overflow(TextOverflow::Ellipsis),
                )
                // Room for Watch.
                .child(rect().width(Size::px(1.0)).height(Size::px(64.0)))
        }))
    }
}

#[derive(PartialEq)]
struct Dot {
    current: bool,
}

impl Component for Dot {
    fn render(&self) -> impl IntoElement {
        let w = use_animated(if self.current { 32.0 } else { 12.0 }, FOCUS_MOVE, EASE);
        rect()
            .width(Size::px(w))
            .height(Size::px(6.0))
            .corner_radius(3.0)
            .background(if self.current { TEXT } else { 0x59F2EEE7 })
    }
}

/// A featured title's Watch button and which title of how many.
fn watch(view: &View, count: usize, details: f32) -> Rect {
    place(MARGIN_X, 685.0 - 64.0, 700.0, 64.0, 13)
        .opacity(details)
        .child(
            place(0.0, 0.0, 184.0, 64.0, 1)
                .corner_radius(32.0)
                .background(0x26F2EEE7)
                .horizontal()
                .center()
                .spacing(14.0)
                .child(icon(icons::PLAY, 24.0, TEXT, Ink::Fill))
                .child(text("Watch", 26.0, 600, TEXT)),
        )
        .child(
            place(184.0 + 32.0, 29.0, 300.0, 6.0, 1)
                .horizontal()
                .spacing(8.0)
                .children((0..count).map(|i| Dot {
                    current: i == view.featured,
                })),
        )
}

#[derive(PartialEq)]
struct AppsRow {
    y: f32,
    focus: usize,
    active: bool,
}

impl Component for AppsRow {
    fn render(&self) -> impl IntoElement {
        let shared = use_consume::<Shared>();
        let x = use_animated((self.focus as f32 - 5.0).max(0.0) * 240.0, ROW_SCROLL, EASE);
        place(MARGIN_X, self.y, 1920.0 - MARGIN_X, 200.0, 14)
            .child(place(0.0, 0.0, 200.0, 32.0, 1).child(text("Apps", 24.0, 600, TEXT_2)))
            .children(shared.data.apps.iter().enumerate().map(|(i, a)| {
                let focused = self.active && self.focus == i;
                place(i as f32 * 240.0 - x, 56.0, 208.0, 117.0, 1 + focused as i16)
                    .key(i)
                    .child(Tile {
                        picture: a.picture.clone(),
                        focused,
                        size: (208.0, 117.0),
                        grow: 1.1,
                        picture_size: (229.0, 129.0),
                        progress: None,
                    })
                    .maybe_child(focused.then(|| {
                        place(0.0, 117.0 + 24.0, 208.0, 28.0, 2)
                            .center()
                            .child(text(a.name, 22.0, 600, TEXT))
                    }))
            }))
    }
}

#[derive(PartialEq)]
struct CardsRow {
    index: usize,
    y: f32,
    /// The card with the focus, if it is in this row.
    focus: Option<usize>,
}

impl Component for CardsRow {
    fn render(&self) -> impl IntoElement {
        let shared = use_consume::<Shared>();
        let row = &shared.data.rows[self.index];
        let x = use_animated(
            self.focus
                .map_or(0.0, |c| (c as f32 - 3.0).max(0.0) * 432.0),
            ROW_SCROLL,
            EASE,
        );
        place(MARGIN_X, self.y, 1920.0 - MARGIN_X, 360.0, 14)
            .child(
                place(0.0, 0.0, 900.0, 32.0, 1)
                    .horizontal()
                    .spacing(12.0)
                    .child(text(row.title, 24.0, 600, TEXT))
                    .child(text(row.app, 22.0, 500, TEXT_3)),
            )
            .children(row.cards.iter().enumerate().map(|(i, c)| {
                let focused = self.focus == Some(i);
                place(i as f32 * 432.0 - x, 56.0, 400.0, 305.0, 1 + focused as i16)
                    .key(i)
                    .child(Tile {
                        picture: c.picture.clone(),
                        focused,
                        size: (400.0, 225.0),
                        grow: 1.05,
                        picture_size: (420.0, 237.0),
                        progress: Some(c.progress),
                    })
                    .child(
                        place(0.0, 225.0 + 20.0, 400.0, 28.0, 2).child(
                            text(
                                c.title.clone(),
                                22.0,
                                600,
                                if focused { TEXT } else { TEXT_2 },
                            )
                            .text_overflow(TextOverflow::Ellipsis),
                        ),
                    )
                    .child(
                        place(0.0, 225.0 + 52.0, 400.0, 26.0, 2)
                            .child(text(c.subtitle, 20.0, 400, TEXT_3)),
                    )
            }))
    }
}

/// What the apps and the rows are on, which scrolls up into the rows.
#[derive(PartialEq)]
struct Page;

impl Component for Page {
    fn render(&self) -> impl IntoElement {
        let shared = use_consume::<Shared>();
        let view = *shared.view.read();
        let in_rows = view.zone == 2;
        let y = use_animated(
            if in_rows {
                520.0 - 970.0 - view.row as f32 * 360.0
            } else {
                0.0
            },
            ROW_SCROLL,
            EASE,
        );
        let details = use_animated(!in_rows as u8 as f32, ROW_SCROLL, EASE);
        let count = shared.data.featured.len();
        rect()
            .width(Size::px(1920.0))
            .height(Size::px(1080.0))
            .overflow(Overflow::Clip)
            .children((0..count).map(|index| Backdrop {
                index,
                shown: index == view.featured,
            }))
            .children((0..count).map(|index| FeaturedText {
                index,
                shown: index == view.featured,
                details,
            }))
            .maybe_child((details < 1.0).then(|| {
                place(0.0, 0.0, 1920.0, 1080.0, 12)
                    .background(GROUND)
                    .opacity((1.0 - details) * 0.8)
            }))
            .maybe_child((details > 0.0).then(|| watch(&view, count, details)))
            .child(AppsRow {
                y: 725.0 + y,
                focus: view.app,
                active: view.zone == 1,
            })
            .children((0..shared.data.rows.len()).map(|index| CardsRow {
                index,
                y: 970.0 + index as f32 * 360.0 + y,
                focus: (in_rows && view.row == index).then_some(view.card),
            }))
    }
}

// ---- The top bar ----

/// brand.slint's lockup, its x-height 18.
fn lockup() -> Rect {
    const U: f32 = 18.0 / 24.0;
    const PANELS: [(&str, u32, bool); 5] = [
        (
            "M 3.52 37.45 L 3.52 24.75 C 3.52 21.57 5.92 17.96 8.85 16.73 L 25.02 9.94 C 28.21 8.6 30.82 10.34 30.82 13.8 L 30.82 25.35 C 30.82 26.51 29.95 27.82 28.89 28.27 L 4.88 38.35 C 4.13 38.66 3.52 38.26 3.52 37.45 Z",
            ACCENT,
            false,
        ),
        (
            "M 16.12 37.98 L 16.12 28.42 C 16.12 25.82 18.09 22.87 20.48 21.87 L 34.34 16.04 C 36.74 15.04 38.7 16.34 38.7 18.94 L 38.7 27.86 C 38.7 29.02 37.83 30.33 36.76 30.78 L 17.48 38.88 C 16.73 39.19 16.12 38.78 16.12 37.98 Z",
            GROUND,
            true,
        ),
        (
            "M 16.12 37.98 L 16.12 28.42 C 16.12 25.82 18.09 22.87 20.48 21.87 L 34.34 16.04 C 36.74 15.04 38.7 16.34 38.7 18.94 L 38.7 27.86 C 38.7 29.02 37.83 30.33 36.76 30.78 L 17.48 38.88 C 16.73 39.19 16.12 38.78 16.12 37.98 Z",
            0xFF97B2D1,
            false,
        ),
        (
            "M 29.25 39.03 L 29.25 31.57 C 29.25 29.55 30.77 27.26 32.64 26.47 L 42.54 22.31 C 43.6 21.87 44.48 22.45 44.48 23.6 L 44.48 31.58 C 44.48 32.97 43.43 34.54 42.15 35.08 L 30.61 39.93 C 29.86 40.24 29.25 39.83 29.25 39.03 Z",
            GROUND,
            true,
        ),
        (
            "M 29.25 39.03 L 29.25 31.57 C 29.25 29.55 30.77 27.26 32.64 26.47 L 42.54 22.31 C 43.6 21.87 44.48 22.45 44.48 23.6 L 44.48 31.58 C 44.48 32.97 43.43 34.54 42.15 35.08 L 30.61 39.93 C 29.86 40.24 29.25 39.83 29.25 39.03 Z",
            TEXT_2,
            false,
        ),
    ];
    const LETTERS: [(f32, f32, &str); 5] = [
        (
            0.0,
            26.75,
            "M0 24V 6.5 A 6.5 6.5 0 0 1 6.5 0H 20.25 A 6.5 6.5 0 0 1 26.75 6.5 V24H 21.5 V 7.25 A 2.75 2.75 0 0 0 16 7.25 V24H 10.75 V 7.25 A 2.75 2.75 0 0 0 5.25 7.25 V24Z",
        ),
        (
            30.35,
            20.5,
            "M 6.5 0H 20.5 V24H 15.25 V 4.5 H 7.5 A 2.25 2.25 0 0 0 5.25 6.75 V 17.25 A 2.25 2.25 0 0 0 7.5 19.5 H 13.25 V24H 6.5 A 6.5 6.5 0 0 1 0 17.5 V 6.5 A 6.5 6.5 0 0 1 6.5 0Z",
        ),
        (
            53.45,
            13.0,
            "M 3.75 -6.5 L 9 -9 V0H 13.25 V 4.5 H 9 V 17.25 A 2.25 2.25 0 0 0 11.25 19.5 H 13 V24H 10.25 A 6.5 6.5 0 0 1 3.75 17.5 V 4.5 H -0.25 V0H 3.75 Z",
        ),
        (
            66.45,
            13.0,
            "M 3.75 -6.5 L 9 -9 V0H 13.25 V 4.5 H 9 V 17.25 A 2.25 2.25 0 0 0 11.25 19.5 H 13 V24H 10.25 A 6.5 6.5 0 0 1 3.75 17.5 V 4.5 H -0.25 V0H 3.75 Z",
        ),
        (
            82.65,
            22.0,
            "M 6.5 0H 15.5 A 6.5 6.5 0 0 1 22 6.5 V 15 H 5.25 V 17.25 A 2.25 2.25 0 0 0 7.5 19.5 H 22 V24H 6.5 A 6.5 6.5 0 0 1 0 17.5 V 6.5 A 6.5 6.5 0 0 1 6.5 0ZM 7.5 4.5 A 2.25 2.25 0 0 0 5.25 6.75 V 10.5 H 16.75 V 6.75 A 2.25 2.25 0 0 0 14.5 4.5 Z",
        ),
    ];
    let g = 48.01 * U;
    place(0.0, (64.0 - 33.0 * U) / 2.0, 163.46 * U, 33.0 * U, 1)
        .children(
            PANELS
                .iter()
                .enumerate()
                .flat_map(|(i, &(d, color, groove))| {
                    let at = |layer, color, ink| {
                        place(-3.53 * U, -6.81 * U, g, g, layer).child(PathShape {
                            d,
                            view: (0.0, 0.0, 48.0),
                            size: (g, g),
                            color,
                            ink,
                        })
                    };
                    let layer = 1 + 2 * i as i16;
                    let fill = at(layer, color, Ink::Fill);
                    // A groove is filled and stroked.
                    let stroke = groove.then(|| at(layer + 1, color, Ink::Stroke(1.89)));
                    std::iter::once(fill).chain(stroke)
                }),
        )
        .children(LETTERS.iter().map(|&(x, w, d)| {
            place((50.96 + x) * U, 0.0, w * U, 33.0 * U, 1).child(PathShape {
                d,
                view: (0.0, -9.0, w),
                size: (w * U, 33.0 * U),
                color: TEXT_2,
                ink: Ink::Fill,
            })
        }))
        .child(
            place((50.96 + 107.25) * U, 27.75 * U, 5.25 * U, 5.25 * U, 1)
                .corner_radius(1.31 * U)
                .background(ACCENT),
        )
}

#[derive(PartialEq)]
struct Clock;

impl Component for Clock {
    fn render(&self) -> impl IntoElement {
        let shared = use_consume::<Shared>();
        text(clock_text(*shared.clock.read()), 28.0, 500, TEXT)
    }
}

#[derive(PartialEq)]
struct TopBar;

impl Component for TopBar {
    fn render(&self) -> impl IntoElement {
        let tab = |name: &'static str, shown: bool| {
            rect()
                .height(Size::px(64.0))
                .padding((0.0, 24.0))
                .center()
                .child(text(
                    name,
                    26.0,
                    if shown { 600 } else { 500 },
                    if shown { TEXT } else { TEXT_3 },
                ))
                .maybe_child(shown.then(|| {
                    // Under the middle of "Home" (from inside the padding).
                    place(24.0, 54.0, 24.0, 3.0, 1)
                        .corner_radius(1.5)
                        .background(TEXT)
                }))
        };
        place(MARGIN_X, 48.0, 1920.0 - 2.0 * MARGIN_X, 64.0, 40)
            .child(lockup())
            .child(
                place(163.46 * 0.75 + 40.0, 0.0, 600.0, 64.0, 1)
                    .horizontal()
                    .spacing(8.0)
                    .child(tab("Home", true))
                    .child(tab("Live", false))
                    .child(tab("Apps", false)),
            )
            .child(
                place(1128.0, 0.0, 600.0, 64.0, 1)
                    .horizontal()
                    .main_align(Alignment::End)
                    .cross_align(Alignment::Center)
                    .spacing(16.0)
                    .child(
                        rect()
                            .horizontal()
                            .cross_align(Alignment::Center)
                            .padding((0.0, 24.0))
                            .spacing(20.0)
                            .child(icon(icons::WIFI, 28.0, TEXT_2, Ink::Stroke(2.0)))
                            .child(Clock),
                    )
                    .child(
                        rect()
                            .width(Size::px(64.0))
                            .height(Size::px(64.0))
                            .center()
                            .corner_radius(32.0)
                            .background(SURFACE_2)
                            .child(icon(icons::GEAR, 28.0, TEXT, Ink::Stroke(2.0))),
                    ),
            )
    }
}

fn app() -> Element {
    rect()
        .width(Size::px(1920.0))
        .height(Size::px(1080.0))
        .child(Page)
        .child(TopBar)
        .into_element()
}

// ---- The window ----

pub struct FreyaHome {
    host: Host,
    view: State<View>,
    clock: State<u32>,
    motion: Motion,
    size: (u32, u32),
    #[cfg(feature = "gl")]
    gl: Option<gl::Target>,
}

impl FreyaHome {
    pub fn new(content: &Content, scale: u32, gl: bool) -> Self {
        let data = Rc::new(Data {
            apps: content
                .apps
                .iter()
                .map(|a| TileData {
                    name: a.name,
                    picture: handle(&a.picture),
                })
                .collect(),
            featured: content
                .featured
                .iter()
                .map(|f| FeaturedData {
                    title: f.title,
                    details: f.details,
                    overview: f.overview,
                    backdrop: handle(&f.backdrop),
                })
                .collect(),
            rows: content
                .rows
                .iter()
                .map(|r| RowData {
                    title: r.title,
                    app: r.app,
                    cards: r
                        .cards
                        .iter()
                        .map(|c| CardData {
                            title: c.title.clone(),
                            subtitle: c.subtitle,
                            picture: handle(&c.picture),
                            progress: c.progress,
                        })
                        .collect(),
                })
                .collect(),
        });
        let motion = Motion::default();
        let size = (1920 * scale, 1080 * scale);
        let _ = gl;
        #[cfg(feature = "gl")]
        let gl = gl.then(|| gl::Target::new(size));
        let (host, (shared, _)) = {
            let motion = motion.clone();
            Host::new(
                move || {
                    let (shared, motion) = use_consume::<(Shared, Motion)>();
                    use_provide_context(|| shared);
                    use_provide_context(|| motion);
                    app()
                },
                size,
                scale as f64,
                &[
                    (
                        UI,
                        include_bytes!("../../../../assets/fonts/Inter-Variable.ttf"),
                    ),
                    (
                        DISPLAY,
                        include_bytes!("../../../../assets/fonts/SpaceGrotesk-Variable.ttf"),
                    ),
                ],
                || {
                    (
                        Shared {
                            data,
                            view: State::create(START),
                            clock: State::create(START.clock),
                        },
                        motion,
                    )
                },
            )
        };
        Self {
            host,
            view: shared.view,
            clock: shared.clock,
            motion,
            size,
            #[cfg(feature = "gl")]
            gl,
        }
    }
}

impl Ui for FreyaHome {
    fn update(&mut self, view: &View, now: Duration) {
        self.motion.advance(now);
        self.clock.set_if_modified(view.clock);
        self.view.set_if_modified(View {
            clock: START.clock,
            ..*view
        });
        self.host.update();
    }

    fn draw(&mut self, pixels: &mut Pixels) -> bool {
        if !self.host.take_dirty() {
            return false;
        }
        let ground = Color::from(GROUND);
        #[cfg(feature = "gl")]
        if let Some(t) = &mut self.gl {
            self.host.draw(t.surface.canvas(), ground);
            t.finish();
            return true;
        }
        // Skia draws straight into XRGB rows, as the display takes them.
        let info = ImageInfo::new(
            ISize::new(self.size.0 as i32, self.size.1 as i32),
            ColorType::BGRA8888,
            AlphaType::Premul,
            None,
        );
        let bytes = unsafe {
            std::slice::from_raw_parts_mut(pixels.as_mut_ptr() as *mut u8, pixels.len() * 4)
        };
        let mut surface = wrap_pixels(&info, bytes, None, None).expect("a surface");
        self.host.draw(surface.canvas(), ground);
        true
    }

    #[cfg(feature = "gl")]
    fn gl(&self) -> Option<&matte_uibench::gl::Gl> {
        self.gl.as_ref().map(|t| &t.gl)
    }
}

const RENDERERS: &[Renderer] = &[
    ("freya-skia-cpu", |c, scale| {
        Box::new(FreyaHome::new(c, scale, false))
    }),
    #[cfg(feature = "gl")]
    ("freya-skia-gl", |c, scale| {
        Box::new(FreyaHome::new(c, scale, true))
    }),
];

fn main() {
    matte_uibench::main(RENDERERS)
}

#[cfg(feature = "gl")]
mod gl {
    use freya_engine::prelude::{ColorType, SkSurface, gpu};
    use matte_uibench::gl::Gl;

    pub struct Target {
        pub surface: SkSurface,
        context: gpu::DirectContext,
        pub gl: Gl,
    }

    impl Target {
        pub fn new((w, h): (u32, u32)) -> Self {
            let gl = Gl::new(w, h);
            let interface = gpu::gl::Interface::new_load_with(|name| gl.proc_address(name))
                .expect("OpenGL ES for Skia");
            let mut context =
                gpu::direct_contexts::make_gl(interface, None).expect("Skia's context");
            let target = gpu::backend_render_targets::make_gl(
                (w as i32, h as i32),
                0,
                8,
                gpu::gl::FramebufferInfo {
                    fboid: 0,
                    format: gpu::gl::Format::RGBA8.into(),
                    ..Default::default()
                },
            );
            let surface = gpu::surfaces::wrap_backend_render_target(
                &mut context,
                &target,
                gpu::SurfaceOrigin::BottomLeft,
                ColorType::RGBA8888,
                None,
                None,
            )
            .expect("the surface");
            Self {
                surface,
                context,
                gl,
            }
        }

        pub fn finish(&mut self) {
            self.context.flush_and_submit();
            self.gl.finish();
        }
    }
}
