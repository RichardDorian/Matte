//! The scripted run (`--headless --script`): steps in simulated time,
//! pictures written as PNGs.

use super::{event, AppPlatform, Drawer, Link, Msg, Run, STAGE};
use crate::{deliver, script_step, Error, Event};
use slint::platform::software_renderer::PremultipliedRgbaColor;
use std::cell::Cell;
use std::rc::Rc;
use matte_ipc::app::*;

impl AppPlatform {
    /// Run the steps with simulated time.
    pub(super) fn run_script(&self, steps: &[String], now_ms: &Rc<Cell<u64>>) {
        let (w, h) = self.size.get();
        let mut buf = vec![PremultipliedRgbaColor::default(); (w * h) as usize];
        let settle = |ms: u64| {
            let mut left = ms;
            loop {
                while let Ok(m) = self.rx.try_recv() {
                    match m {
                        Msg::Event(e) => event(e),
                        Msg::Invoke(f) => f(),
                        Msg::Quit | Msg::Closed => {}
                    }
                }
                slint::platform::update_timers_and_animations();
                if left == 0 {
                    break;
                }
                let step = left.min(16);
                now_ms.set(now_ms.get() + step);
                left -= step;
            }
        };
        if !steps.first().is_some_and(|s| s.starts_with("open:")) {
            deliver(Event::Open(Intent::Launch));
        }
        settle(0);
        for step in steps {
            if let Some(ms) = step.strip_prefix("wait:") {
                settle(ms.parse().unwrap_or(0));
                continue;
            }
            if let Some(path) = step.strip_prefix("shot:") {
                // Animations end before a picture is taken.
                settle(1000);
                let Drawer::Software(window) = &self.window else {
                    unreachable!("scripted runs draw with the CPU")
                };
                window.request_redraw();
                window.draw_if_needed(|r| {
                    r.render(&mut buf, w as usize);
                });
                if let Err(e) = write_png(path, &buf, w, h) {
                    log::error!("{path}: {e}");
                    std::process::exit(1);
                }
                log::info!("wrote {path}");
                continue;
            }
            if let Some(uri) = step.strip_prefix("open:") {
                deliver(Event::Open(Intent::uri(uri)));
            } else if let Some(file) = step.strip_prefix("event:") {
                let parsed = std::fs::read_to_string(file)
                    .map_err(|e| e.to_string())
                    .and_then(|t| serde_json::from_str::<AppEvent>(&t).map_err(|e| e.to_string()));
                match parsed {
                    Ok(e) => event(e),
                    Err(e) => {
                        log::error!("{file}: {e}");
                        std::process::exit(1);
                    }
                }
            } else if let Some(action) = matte_ipc::Action::from_name(step) {
                deliver(Event::Action {
                    action,
                    repeat: false,
                });
            } else if script_step(step) {
            } else {
                log::error!("unknown step `{step}`");
                std::process::exit(2);
            }
            // A key press, then the frames after it (focus moves).
            settle(200);
        }
        deliver(Event::Stop);
    }
}

fn write_png(path: &str, buf: &[PremultipliedRgbaColor], w: u32, h: u32) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut out = enc.write_header().map_err(|e| e.to_string())?;
    let rgb: Vec<u8> = buf.iter().flat_map(|p| [p.red, p.green, p.blue]).collect();
    out.write_image_data(&rgb).map_err(|e| e.to_string())
}

/// `--headless --script "<steps>" [--data <dir>] [--id <id>]`.
pub(super) fn script_args() -> Option<(Vec<String>, Option<String>, Option<String>)> {
    let mut args = std::env::args().skip(1);
    let mut headless = false;
    let (mut script, mut data, mut id) = (String::new(), None, None);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--headless" => headless = true,
            "--script" => script = args.next().unwrap_or_default(),
            "--data" => data = args.next(),
            "--id" => id = args.next(),
            _ => {}
        }
    }
    headless.then(|| {
        (
            script.split_whitespace().map(String::from).collect(),
            data,
            id,
        )
    })
}

/// A scripted run: the welcome the shell would send, from the arguments.
pub(super) fn scripted(
    exe: &str,
    steps: Vec<String>,
    data: Option<String>,
    id: Option<String>,
) -> Result<(Link, Welcome, Run), Error> {
    let app_id = id.unwrap_or_else(|| exe.to_string());
    let data_dir = data
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("matte-app-{app_id}")));
    std::fs::create_dir_all(&data_dir)?;
    // The cache next to it: what a scripted run cached is its own.
    let cache_dir = std::path::PathBuf::from(format!("{}-cache", data_dir.display()));
    let welcome = Welcome {
        protocol: APP_PROTOCOL,
        app_id,
        width: STAGE.0,
        height: STAGE.1,
        scale: 1.0,
        surface_bytes: 0,
        data_dir: data_dir.to_string_lossy().into_owned(),
        cache_dir: cache_dir.to_string_lossy().into_owned(),
        // MATTE_LANGUAGE: screenshots and tests in a language.
        preferences: Preferences {
            language: std::env::var("MATTE_LANGUAGE").unwrap_or_default(),
            ..Preferences::default()
        },
        // What this SDK's shell offers: a scripted run logs the
        // requests instead.
        features: vec![FEATURE_AUDIO_STREAM.to_string(), FEATURE_MUSIC.to_string()],
        // Pictures are taken of the CPU's frames.
        render_node: None,
    };
    let link = Link(Rc::new(None));
    Ok((
        link,
        welcome,
        Run::Script {
            steps,
            now_ms: Rc::new(Cell::new(0)),
        },
    ))
}
