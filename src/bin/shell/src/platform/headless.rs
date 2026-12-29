//! Headless backend: render frames to PNG from a scripted key sequence.
//! Time is simulated, so animations settle deterministically.

use crate::platform::Xrgb;
use crate::{app, services, with_shell, AppWindow};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

mod demos;
pub(crate) mod fake_tv;

use demos::demo_player;
use fake_tv::FakeTv;

static NOW_MS: AtomicU64 = AtomicU64::new(0);
type Job = Box<dyn FnOnce() + Send>;
static QUEUE: Mutex<Vec<Job>> = Mutex::new(Vec::new());

struct Proxy;
impl slint::platform::EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), slint::EventLoopError> {
        Ok(())
    }
    fn invoke_from_event_loop(&self, f: Job) -> Result<(), slint::EventLoopError> {
        QUEUE.lock().unwrap().push(f);
        Ok(())
    }
}

/// What draws: Slint's software renderer, or FemtoVG on this machine's
/// GPU (`--renderer gpu`), its frames read back into the screenshots.
#[derive(Clone)]
enum Ui {
    Software(Rc<MinimalSoftwareWindow>),
    Gpu(Rc<crate::platform::gpu::GpuWindow>),
}

impl Ui {
    fn window(&self) -> &slint::Window {
        match self {
            Ui::Software(w) => w,
            Ui::Gpu(g) => g.window(),
        }
    }
}

struct Headless {
    ui: Ui,
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(match &self.ui {
            Ui::Software(w) => w.clone(),
            Ui::Gpu(g) => g.clone(),
        })
    }
    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(NOW_MS.load(Ordering::Relaxed))
    }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn slint::platform::EventLoopProxy>> {
        Some(Box::new(Proxy))
    }
}

/// The screen headless runs draw: 1920x1080 unless `MATTE_HEADLESS_SIZE`
/// says otherwise ("3840x2160": the UI at 2x, as on a 4K TV), scaled to
/// fit as on a real screen (kms.rs).
fn screen() -> (u32, u32) {
    static SIZE: std::sync::OnceLock<(u32, u32)> = std::sync::OnceLock::new();
    *SIZE.get_or_init(|| {
        std::env::var("MATTE_HEADLESS_SIZE")
            .ok()
            .and_then(|v| {
                let (w, h) = v.split_once('x')?;
                Some((w.parse().ok()?, h.parse().ok()?))
            })
            .filter(|&(w, h): &(u32, u32)| w > 0 && h > 0)
            .unwrap_or((1920, 1080))
    })
}

fn advance(ms: u64) {
    // Step in frames so timers and animations see intermediate times.
    let mut left = ms;
    while left > 0 {
        let step = left.min(16);
        NOW_MS.fetch_add(step, Ordering::Relaxed);
        let jobs: Vec<Job> = std::mem::take(&mut *QUEUE.lock().unwrap());
        for job in jobs {
            job();
        }
        slint::platform::update_timers_and_animations();
        // A simulated refresh: sandboxed apps may draw their next frame.
        crate::apps::sandbox::presented();
        left -= step;
        if live() || with_shell(|s| s.apps_running()).unwrap_or(false) {
            // Real services and apps answer in real time.
            std::thread::sleep(Duration::from_millis(step));
        }
    }
}

fn shoot(ui: &Ui, buf: &mut [Xrgb], path: &str) {
    let (sw, sh) = screen();
    match ui {
        Ui::Software(window) => {
            window.request_redraw();
            window.draw_if_needed(|r| {
                r.render(buf, sw as usize);
            });
        }
        Ui::Gpu(g) => {
            let w = sw as usize;
            let r = g.read_back(true, |y, row| {
                for (o, p) in buf[y * w..(y + 1) * w].iter_mut().zip(row) {
                    *o = Xrgb((p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32);
                }
            });
            if let Err(e) = r {
                panic!("{path}: the GPU didn't draw: {e}");
            }
        }
    }
    let file = std::fs::File::create(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), sw, sh);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().expect("png header");
    let mut rgb = Vec::with_capacity((sw * sh * 3) as usize);
    for p in buf.iter() {
        rgb.extend_from_slice(&[(p.0 >> 16) as u8, (p.0 >> 8) as u8, p.0 as u8]);
    }
    w.write_image_data(&rgb).expect("png data");
    log::info!("wrote {path}");
}


/// `bench:/dev/dri/cardN`: time full 1080p frames rendered into ordinary
/// memory, straight into a GPU dumb buffer (write-combined on i915/amdgpu),
/// and into memory then copied to the dumb buffer (what the KMS backend
/// does). Creating and mapping a dumb buffer needs no display control.
fn bench(window: &MinimalSoftwareWindow, heap: &mut [Xrgb], card: &str) {
    use drm::control::Device as _;
    struct Card(std::fs::File);
    impl std::os::fd::AsFd for Card {
        fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
            self.0.as_fd()
        }
    }
    impl drm::Device for Card {}
    impl drm::control::Device for Card {}
    const N: u32 = 10;
    let (sw, sh) = screen();
    let time = |f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        for _ in 0..N {
            window.request_redraw();
            f();
        }
        t.elapsed() / N
    };
    let ram = time(&mut || {
        window.draw_if_needed(|r| {
            r.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
            r.render(heap, sw as usize);
        });
    });
    let card = match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(card)
    {
        Ok(f) => Card(f),
        Err(e) => return log::error!("bench: {card}: {e}"),
    };
    let mut db = card
        .create_dumb_buffer(screen(), drm::buffer::DrmFourcc::Xrgb8888, 32)
        .expect("dumb buffer");
    let pitch = {
        use drm::buffer::Buffer;
        db.pitch() as usize / 4
    };
    let mut map = card.map_dumb_buffer(&mut db).expect("map");
    let px: &mut [Xrgb] = unsafe {
        std::slice::from_raw_parts_mut(
            map.as_mut().as_mut_ptr() as *mut Xrgb,
            map.as_mut().len() / 4,
        )
    };
    let direct = time(&mut || {
        window.draw_if_needed(|r| {
            r.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
            r.render(px, pitch);
        });
    });
    let copied = time(&mut || {
        window.draw_if_needed(|r| {
            r.set_repaint_buffer_type(RepaintBufferType::NewBuffer);
            r.render(heap, sw as usize);
        });
        for row in 0..sh as usize {
            px[row * pitch..row * pitch + sw as usize]
                .copy_from_slice(&heap[row * sw as usize..(row + 1) * sw as usize]);
        }
    });
    log::info!("bench (full 1080p frame, avg of {N}): RAM {ram:?} | straight into the dumb buffer {direct:?} | RAM + copy {copied:?}");
    window.draw_if_needed(|r| r.set_repaint_buffer_type(RepaintBufferType::ReusedBuffer));
}

/// A GPU window on the first render node that works, at the screen's size.
fn gpu_window() -> Result<Rc<crate::platform::gpu::GpuWindow>, String> {
    let mut nodes: Vec<_> = std::fs::read_dir("/dev/dri")
        .map_err(|e| format!("/dev/dri: {e}"))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("renderD"))
        })
        .collect();
    nodes.sort();
    let mut why = String::from("no render node");
    for n in nodes {
        let f = std::fs::OpenOptions::new().read(true).write(true).open(&n);
        match f.map_err(|e| e.to_string()).and_then(|f| {
            use std::os::fd::AsFd;
            crate::platform::gpu::GpuWindow::on(f.as_fd(), screen(), &[], false, true)
        }) {
            Ok(g) => {
                log::info!(
                    "headless: the GPU draws ({}, {})",
                    n.display(),
                    g.describe()
                );
                return Ok(g);
            }
            Err(e) => why = format!("{}: {e}", n.display()),
        }
    }
    Err(why)
}

static LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn live() -> bool {
    LIVE.load(Ordering::Relaxed)
}

/// `connect`: talk to the real services (integration tests) instead of none.
/// `gpu`: FemtoVG on the GPU of the first render node (an OpenGL on the
/// CPU, llvmpipe, will do), not the software renderer.
pub fn run(script: &str, connect: bool, gpu: bool) {
    LIVE.store(connect, Ordering::Relaxed);
    let drawer = if gpu {
        Ui::Gpu(gpu_window().unwrap_or_else(|e| panic!("--renderer gpu: {e}")))
    } else {
        Ui::Software(MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer))
    };
    let window = drawer.window();
    slint::platform::set_platform(Box::new(Headless { ui: drawer.clone() })).expect("platform");
    let (w, h) = screen();
    window.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
        scale_factor: (w as f32 / 1920.0).min(h as f32 / 1080.0),
    });
    window.set_size(PhysicalSize::new(w, h));

    matte_app::fonts::load();
    let ui = AppWindow::new().expect("create window");
    ui.show().expect("show");
    let svc = if connect {
        services::Services::start(crate::service_sink())
    } else {
        services::Services::disconnected()
    };
    crate::start(&ui, svc, Rc::new(app::NoHost), None);
    // Renders start on Home: Settings' own renders show setup.
    with_shell(|s| s.set_setup_gate(false));
    // Home's pictures, before the first frame.
    if let Some(t) = with_shell(|s| s.featured_loading()).flatten() {
        let _ = t.join();
    }
    let mut script_run = Script {
        volumes: Vec::new(),
        buf: vec![Xrgb(0); (w * h) as usize],
        drawer,
    };
    advance(50);

    for step in script.split_whitespace() {
        script_run.step(step);
    }
    with_shell(|s| s.flush_settings());
    drop(ui);
}

/// A script being played: what draws, the frame shots are read into, and
/// the drives plugged in so far.
struct Script {
    volumes: Vec<matte_ipc::Volume>,
    buf: Vec<Xrgb>,
    drawer: Ui,
}

impl Script {
    /// One step of the script; an unknown one ends the run.
    fn step(&mut self, step: &str) {
        if let Some(text) = step.strip_prefix("type:") {
            // Underscores stand for spaces (steps are split on whitespace).
            with_shell(|s| s.type_text(&text.replace('_', " ")));
            advance(300);
        } else if matches!(step, "hold" | "tap" | "home-hold" | "home-tap") {
            press(step);
        } else if step == "featured-next" {
            with_shell(|s| s.featured_next());
            advance(1000);
        } else if step == "player-demo" || step == "info-demo" {
            // A title paused with its controls up; `info-demo` opens its
            // Info panel too.
            demo_player(true);
            if step == "info-demo" {
                with_shell(|s| s.action(matte_ipc::Action::Info));
            }
            // The poster is decoded on a thread, on the real clock.
            settle(|| with_shell(|s| s.poster_ready()).unwrap_or(true), 16);
            advance(400);
        } else if step == "music-demo" || step == "music-demo-bare" {
            // An album playing, with its cover or without.
            let cover = (step == "music-demo").then(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../../assets/demo/poster.jpg")
                    .to_string_lossy()
                    .into_owned()
            });
            let wait = cover.is_some();
            with_shell(|s| s.music_demo(cover));
            // Its pictures are made on a thread, on the real clock.
            if wait {
                settle(|| with_shell(|s| s.music_art_ready()).unwrap_or(true), 16);
            }
            advance(400);
        } else if step == "trick-wait" {
            // The trickplay picture is made on a thread, on the real clock;
            // the seek waits less than a second of the simulated one.
            settle(|| with_shell(|s| s.trick_ready()).unwrap_or(true), 4);
            advance(100);
        } else if step == "live-demo" {
            // Live TV: four channels, the second on, its banner up (OK
            // then opens the channel list).
            with_shell(|s| s.live_demo());
            advance(400);
        } else if step == "live-tab-demo" {
            // Home's Live tab with those channels, focus on its filters.
            with_shell(|s| s.live_tab_demo());
            advance(400);
        } else if step == "live-demo-paused" {
            // The same, paused 2:31 behind live, 8 minutes kept.
            with_shell(|s| s.live_demo_paused());
            advance(400);
        } else if step == "player-demo-bare" {
            // The same title from an app that gave no About nor chapters.
            demo_player(false);
            advance(400);
        } else if step == "tracks" {
            // The remote's Subtitle key.
            with_shell(|s| s.action(matte_ipc::Action::Tracks));
            advance(400);
        } else if step == "audio-demo" {
            // An AV receiver on HDMI and a USB headset, the headset in use.
            let status = demos::audio_status();
            with_shell(|s| s.update(services::Update::Audio(Some(status))));
        } else if let Some(f) = step.strip_prefix("install-demo:") {
            // An app store's install (decision 0060): downloaded that
            // fraction of it, below 0 converting, "done" or "failed".
            let job = demos::install_job(f);
            with_shell(|s| {
                s.update(services::Update::Jobs {
                    jobs: vec![job],
                    all: false,
                })
            });
            advance(400);
        } else if step == "bridge-demo" {
            // A computer asking for the debug bridge (decision 0065).
            let status = demos::bridge_status();
            with_shell(|s| s.update(services::Update::Bridge(Some(status))));
            advance(400);
        } else if let Some(m) = step.strip_prefix("idle:") {
            // Nobody used the box for that many minutes more: the screen
            // saver after 10, asleep after 30.
            let asleep = with_shell(|s| s.idle_for(m.parse().unwrap_or(0)));
            println!("asleep: {}", asleep.unwrap_or(false));
            advance(1400);
        } else if step == "keyboard-demo" {
            // The system keyboard, as an app asks for it.
            with_shell(|s| s.keyboard_demo());
            advance(400);
        } else if let Some(n) = step.strip_prefix("battery-demo:") {
            // The first N of these devices.
            let batteries: Vec<_> = matte_settings::batteries::demo()
                .into_iter()
                .take(n.parse().unwrap_or(0))
                .collect();
            with_shell(|s| {
                s.update(services::Update::Dev(matte_ipc::DevEvent::Batteries {
                    batteries,
                }))
            });
            advance(400);
        } else if step == "bt-demo" {
            // A paired Xbox controller (connected) and headphones (off),
            // and what a scan found, a keyboard waiting for its code.
            let status = demos::bt_status();
            with_shell(|s| s.update(services::Update::Bt(Some(status))));
            advance(300);
        } else if matches!(step, "net-demo" | "vpn-demo" | "vpn-blocked") {
            // Ethernet and Wi-Fi both connected; `vpn-demo`: and a VPN;
            // `vpn-blocked`: one whose kill switch blocks the internet.
            let status = demos::net_status(step);
            with_shell(|s| s.update(services::Update::Net(Some(status))));
            advance(300);
        } else if let Some(card) = step.strip_prefix("bench:") {
            match &self.drawer {
                Ui::Software(window) => bench(window, &mut self.buf, card),
                Ui::Gpu(_) => log::warn!("bench: only for the software renderer"),
            }
        } else if matches!(step, "tv" | "tv-novrr" | "tv-basic") {
            with_shell(|s| {
                s.set_host(Rc::new(FakeTv::new(step)));
                s.sync();
            });
        } else if step == "boot" {
            with_shell(|s| s.splash_done());
            advance(600);
        } else if let Some(ms) = step.strip_prefix("wait:") {
            advance(ms.parse().unwrap_or(500));
        } else if let Some(path) = step.strip_prefix("shot:") {
            shoot(&self.drawer, &mut self.buf, path);
        } else if let Some(rest) = step.strip_prefix("app-toast:") {
            // "app-toast:matte.store:Hello_there": as if that app sent it.
            let (id, text) = rest.split_once(':').unwrap_or((rest, ""));
            with_shell(|s| {
                s.app_toast(id, text.replace('_', " "), 0, true);
                s.sync();
            });
            advance(400);
        } else if let Some(text) = step.strip_prefix("toast:") {
            with_shell(|s| {
                s.toast(text.replace('_', " "), 1);
                s.sync();
            });
            advance(400);
        } else if let Some(spec) = step.strip_prefix("disc:") {
            self.plug(spec, true);
        } else if let Some(spec) = step.strip_prefix("volume:") {
            self.plug(spec, false);
        } else if let Some(action) = crate::keys::script_action(step) {
            with_shell(|s| s.action(action));
            advance(400);
        } else {
            log::error!("unknown script step `{step}`");
            std::process::exit(2);
        }
    }

    /// `volume:LABEL=/dir`: a drive plugged in; `disc:LABEL=/dir`: a disc.
    fn plug(&mut self, spec: &str, disc: bool) {
        // volume:LABEL=/dir (a mounted FAT32 drive) or volume:LABEL=!fstype
        // (an unsupported format). Underscores in LABEL become spaces.
        let (label, src) = spec.split_once('=').unwrap_or((spec, ""));
        let state = match src.strip_prefix('!') {
            Some(_) => matte_ipc::VolumeState::Unsupported,
            None => matte_ipc::VolumeState::Mounted {
                path: src.into(),
                read_only: true,
                free_bytes: 9_300_000_000,
            },
        };
        self.volumes.push(matte_ipc::Volume {
            id: format!("sd{}1", (b'a' + self.volumes.len() as u8) as char),
            label: Some(label.replace('_', " ")),
            fstype: src.strip_prefix('!').unwrap_or("vfat").into(),
            format: src.strip_prefix('!').unwrap_or("FAT32").into(),
            size_bytes: 16_000_000_000,
            state,
            optical: disc,
            disc,
        });
        let v = self.volumes.clone();
        with_shell(|s| {
            s.update(services::Update::Dev(matte_ipc::DevEvent::Volumes {
                volumes: v,
            }))
        });
        advance(400);
    }
}

/// `hold`, `tap`, `home-hold`, `home-tap`: OK or Home held or tapped.
fn press(step: &str) {
    // OK (or Home) held down for 0.7 s, or tapped (0.1 s), as a
    // remote does: on an app tile, holding OK opens its options,
    // tapping it the app; holding Home opens quick settings,
    // tapping it goes Home.
    let action = if step.starts_with("home") {
        matte_ipc::Action::Home
    } else {
        matte_ipc::Action::Ok
    };
    let key = |release| matte_input::InputEvent {
        action: Some(action),
        release,
        ..Default::default()
    };
    with_shell(|s| s.input(key(false)));
    // The hold is timed on the real clock: let it pass too.
    let held = if step.ends_with("hold") { 700 } else { 100 };
    std::thread::sleep(Duration::from_millis(held));
    advance(held);
    with_shell(|s| s.input(key(true)));
    advance(400);
}

/// Advance the simulated clock `ms` at a time until `ready` (work done on a
/// thread, on the real clock), for at most 20 s of the real one.
fn settle(ready: impl Fn() -> bool, ms: u64) {
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while !ready() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
        advance(ms);
    }
}
