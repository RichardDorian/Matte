//! Home with Slint: the system's own .slint files, drawn as the shell draws
//! them, with the software renderer or FemtoVG.

use matte_uibench::scene::{Content, Picture, View, clock_text};
use matte_uibench::{Pixels, Renderer, Ui};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, Image, ModelRc, PhysicalSize, SharedPixelBuffer, VecModel};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

slint::include_modules!();

/// The shell's pixel and its blending, so the software renderer runs the
/// code it runs on the box.
#[path = "../../../bin/shell/src/platform/xrgb.rs"]
#[allow(dead_code)]
mod xrgb;
use xrgb::Xrgb;

thread_local!(static NOW: Cell<Duration> = const { Cell::new(Duration::ZERO) });

enum Window {
    Software(Rc<MinimalSoftwareWindow>),
    #[cfg(feature = "gl")]
    Gl(Rc<gl::GlWindow>),
}

struct Bench(Rc<dyn WindowAdapter>);

impl Platform for Bench {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
    fn duration_since_start(&self) -> Duration {
        NOW.get()
    }
}

pub struct SlintHome {
    ui: BenchWindow,
    window: Window,
    width: u32,
}

fn picture(p: &Picture) -> Image {
    Image::from_rgb8({
        // Opaque, and said so: the renderers copy it instead of blending.
        let mut b = SharedPixelBuffer::<slint::Rgb8Pixel>::new(p.width, p.height);
        for (o, i) in b.make_mut_slice().iter_mut().zip(p.pixels.chunks_exact(4)) {
            *o = slint::Rgb8Pixel::new(i[0], i[1], i[2]);
        }
        b
    })
}

fn model<T: Clone + 'static>(items: impl Iterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items.collect::<Vec<_>>()))
}

impl SlintHome {
    pub fn new(content: &Content, scale: u32, gl: bool) -> Self {
        let size = PhysicalSize::new(1920 * scale, 1080 * scale);
        let window = if gl {
            #[cfg(feature = "gl")]
            {
                Window::Gl(gl::GlWindow::new(size))
            }
            #[cfg(not(feature = "gl"))]
            unreachable!("not among RENDERERS")
        } else {
            // One buffer that keeps the last frame: only what changed is
            // drawn, as into the shell's shadow buffer (decision 0007).
            Window::Software(MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer))
        };
        let adapter: Rc<dyn WindowAdapter> = match &window {
            Window::Software(w) => w.clone(),
            #[cfg(feature = "gl")]
            Window::Gl(w) => w.clone(),
        };
        slint::platform::set_platform(Box::new(Bench(adapter))).expect("the only platform");
        let ui = BenchWindow::new().expect("the window");
        ui.window().dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale as f32,
        });
        ui.window().set_size(size);
        ui.set_apps(model(content.apps.iter().map(|a| AppEntry {
            name: a.name.into(),
            color: slint::Color::from_rgb_u8(a.color[0], a.color[1], a.color[2]),
            has_picture: true,
            picture: picture(&a.picture),
            ..Default::default()
        })));
        ui.set_featured(model(content.featured.iter().map(|f| FeaturedItem {
            title: f.title.into(),
            details: f.details.into(),
            overview: f.overview.into(),
            backdrop: picture(&f.backdrop),
            ..Default::default()
        })));
        ui.set_rows(model(content.rows.iter().map(|r| HomeRow {
            title: r.title.into(),
            app: r.app.into(),
            cards: model(r.cards.iter().map(|c| HomeCard {
                title: c.title.as_str().into(),
                subtitle: c.subtitle.into(),
                has_picture: true,
                picture: picture(&c.picture),
                progress: c.progress,
                ..Default::default()
            })),
        })));
        ui.show().expect("shown");
        Self {
            ui,
            window,
            width: size.width,
        }
    }
}

impl Ui for SlintHome {
    fn update(&mut self, view: &View, now: Duration) {
        NOW.set(now);
        let ui = &self.ui;
        // As the shell does: every property, each time. Slint compares.
        ui.set_zone(view.zone);
        ui.set_app_focus(view.app as i32);
        ui.set_row_focus(view.row as i32);
        ui.set_card_focus(view.card as i32);
        ui.set_featured_index(view.featured as i32);
        ui.set_clock(clock_text(view.clock).into());
        slint::platform::update_timers_and_animations();
    }

    fn draw(&mut self, pixels: &mut Pixels) -> bool {
        match &self.window {
            Window::Software(w) => w.draw_if_needed(|r| {
                // Xrgb is a transparent u32.
                let px = unsafe {
                    std::slice::from_raw_parts_mut(pixels.as_mut_ptr() as *mut Xrgb, pixels.len())
                };
                r.render(px, self.width as usize);
            }),
            #[cfg(feature = "gl")]
            Window::Gl(w) => w.draw(),
        }
    }

    #[cfg(feature = "gl")]
    fn gl(&self) -> Option<&matte_uibench::gl::Gl> {
        match &self.window {
            Window::Gl(w) => Some(&w.gl),
            _ => None,
        }
    }
}

const RENDERERS: &[Renderer] = &[
    ("slint-software", |c, scale| {
        Box::new(SlintHome::new(c, scale, false))
    }),
    #[cfg(feature = "gl")]
    ("slint-femtovg", |c, scale| {
        Box::new(SlintHome::new(c, scale, true))
    }),
];

fn main() {
    matte_uibench::main(RENDERERS)
}

#[cfg(feature = "gl")]
mod gl {
    use matte_uibench::gl::Gl;
    use slint::platform::femtovg_renderer::{FemtoVGRenderer, OpenGLInterface};
    use slint::platform::{Renderer, WindowAdapter, WindowEvent};
    use slint::{PhysicalSize, Window};
    use std::cell::Cell;
    use std::ffi::{CStr, c_void};
    use std::num::NonZeroU32;
    use std::rc::{Rc, Weak};

    type Error = Box<dyn std::error::Error + Send + Sync>;

    struct Context(Rc<Gl>);

    unsafe impl OpenGLInterface for Context {
        fn ensure_current(&self) -> Result<(), Error> {
            Ok(())
        }
        fn swap_buffers(&self) -> Result<(), Error> {
            Ok(())
        }
        fn resize(&self, _: NonZeroU32, _: NonZeroU32) -> Result<(), Error> {
            Ok(())
        }
        fn get_proc_address(&self, name: &CStr) -> *const c_void {
            self.0.proc_address(name.to_str().unwrap_or_default())
        }
    }

    /// The shell's `GpuWindow` without the display.
    pub struct GlWindow {
        window: Window,
        renderer: FemtoVGRenderer,
        pub gl: Rc<Gl>,
        size: PhysicalSize,
        redraw: Cell<bool>,
    }

    impl GlWindow {
        pub fn new(size: PhysicalSize) -> Rc<Self> {
            let gl = Rc::new(Gl::new(size.width, size.height));
            let renderer = FemtoVGRenderer::new(Context(gl.clone())).expect("FemtoVG");
            Rc::new_cyclic(|w: &Weak<Self>| Self {
                window: Window::new(w.clone() as Weak<dyn WindowAdapter>),
                renderer,
                gl,
                size,
                redraw: Cell::new(true),
            })
        }

        pub fn draw(&self) -> bool {
            let redraw = self.redraw.take();
            if redraw {
                self.renderer.render().expect("FemtoVG draws");
                self.gl.finish();
            }
            redraw
        }
    }

    impl WindowAdapter for GlWindow {
        fn window(&self) -> &Window {
            &self.window
        }
        fn renderer(&self) -> &dyn Renderer {
            &self.renderer
        }
        fn size(&self) -> PhysicalSize {
            self.size
        }
        fn set_size(&self, size: slint::WindowSize) {
            self.window.dispatch_event(WindowEvent::Resized {
                size: size.to_logical(self.window.scale_factor()),
            });
        }
        fn request_redraw(&self) {
            self.redraw.set(true);
        }
    }
}
