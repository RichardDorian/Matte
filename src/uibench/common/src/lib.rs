//! Times a UI toolkit drawing Home (decision 0068): the programs in
//! ../slint and ../freya, run by tools/ui-bench.py.

#[cfg(feature = "gl")]
pub mod gl;
pub mod scene;

use scene::{Content, Scenario, View};
use std::time::{Duration, Instant};

/// A frame, XRGB.
pub type Pixels = Vec<u32>;

/// A toolkit drawing Home.
pub trait Ui {
    /// The view at `now`: properties, animations; for Freya, also its
    /// components and layout (Slint does its own while drawing).
    fn update(&mut self, view: &View, now: Duration);
    /// Draw into `pixels` (or the OpenGL surface, and wait for it) if
    /// anything changed. `pixels` keeps the last frame.
    fn draw(&mut self, pixels: &mut Pixels) -> bool;
    #[cfg(feature = "gl")]
    fn gl(&self) -> Option<&gl::Gl>;
}

/// A way to draw: its name, and how to open it on `Content` at a scale.
pub type Renderer = (&'static str, fn(&Content, u32) -> Box<dyn Ui>);

/// Frames before the ones counted: pictures and glyphs go to their caches.
const WARM_UP: usize = 128;

fn at(n: usize) -> Duration {
    Duration::from_nanos(n as u64 * 1_000_000_000 / 60)
}

/// CPU time of the whole process, every thread.
fn cpu() -> Duration {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) };
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

/// `VmRSS` or `VmHWM`, in MiB.
fn memory(key: &str) -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            l.strip_prefix(key)?
                .strip_prefix(':')?
                .trim()
                .strip_suffix(" kB")?
                .parse::<u64>()
                .ok()
        })
        .unwrap_or(0)
        / 1024
}

/// The time under which `p` percent of the (sorted) frames are.
fn percentile(sorted: &[f64], p: f64) -> f64 {
    let i = (sorted.len() as f64 * p / 100.0).ceil() as usize;
    sorted[i.clamp(1, sorted.len()) - 1]
}

/// One renderer, in this process: a table row per scenario.
fn measure((renderer, open): Renderer, scale: u32, frames: usize) {
    let mut ui = open(&Content::new(scale), scale);
    let mut pixels: Pixels = vec![0; (1920 * scale * 1080 * scale) as usize];
    #[cfg(feature = "gl")]
    if let Some(gl) = ui.gl() {
        eprintln!("{renderer}: {}", gl.renderer);
    }
    let mut clock = 0;
    for s in Scenario::ALL {
        let mut times = Vec::with_capacity(frames);
        let (mut drawn, mut cpu_start) = (0, cpu());
        for n in 0..WARM_UP + frames {
            if n == WARM_UP {
                cpu_start = cpu();
            }
            let view = s.view(n);
            let start = Instant::now();
            ui.update(&view, at(clock));
            let drew = ui.draw(&mut pixels);
            let time = start.elapsed();
            clock += 1;
            if n >= WARM_UP && drew {
                times.push(time.as_secs_f64() * 1000.0);
                drawn += 1;
            }
        }
        let cpu = (cpu() - cpu_start).as_secs_f64() * 1000.0 / drawn.max(1) as f64;
        times.sort_by(f64::total_cmp);
        if times.is_empty() {
            times.push(0.0);
        }
        let over =
            |ms: f64| 100.0 * times.iter().filter(|t| **t > ms).count() as f64 / times.len() as f64;
        println!(
            "| {} | {renderer} | {drawn}/{frames} | {:.2} | {:.2} | {:.2} | {:.2} | {cpu:.2} | {:.0} % | {:.0} % | {} |",
            s.name(),
            times.iter().sum::<f64>() / times.len() as f64,
            percentile(&times, 50.0),
            percentile(&times, 95.0),
            percentile(&times, 99.0),
            over(1000.0 / 60.0),
            over(1000.0 / 120.0),
            memory("VmRSS"),
        );
    }
}

fn shots((renderer, open): Renderer, scale: u32, dir: &str) {
    let mut ui = open(&Content::new(scale), scale);
    let (w, h) = (1920 * scale, 1080 * scale);
    let mut pixels: Pixels = vec![0; (w * h) as usize];
    let mut clock = 0;
    for (s, wanted) in [
        (Scenario::Apps, [0, 26, 71]),
        (Scenario::Rows, [10, 63, 110]),
        (Scenario::Featured, [50, 75, 170]),
    ] {
        for n in 0..=wanted[2] {
            ui.update(&s.view(n), at(clock));
            ui.draw(&mut pixels);
            clock += 1;
            if !wanted.contains(&n) {
                continue;
            }
            #[cfg(feature = "gl")]
            if let Some(gl) = ui.gl() {
                gl.read(&mut pixels);
            }
            let rgb = pixels
                .iter()
                .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
                .collect();
            let path = format!("{dir}/{}-{n:03}-{renderer}.png", s.name());
            image::RgbImage::from_raw(w, h, rgb)
                .expect("a whole frame")
                .save(&path)
                .unwrap_or_else(|e| panic!("{path}: {e}"));
        }
    }
}

/// The program: draws with one renderer, prints a table row per scenario,
/// or writes frames as pictures.
pub fn main(renderers: &[Renderer]) {
    let usage = || -> ! {
        let names: Vec<_> = renderers.iter().map(|r| r.0).collect();
        eprintln!(
            "usage: {} [--4k] [--frames N] [--shots DIR]",
            names.join("|")
        );
        std::process::exit(2)
    };
    let mut args = std::env::args().skip(1);
    let name = args.next().unwrap_or_else(|| usage());
    let Some(renderer) = renderers.iter().find(|r| r.0 == name) else {
        usage()
    };
    let (mut scale, mut frames, mut dir) = (1, 512, None);
    while let Some(a) = args.next() {
        let mut value = || args.next().unwrap_or_else(|| usage());
        match a.as_str() {
            "--4k" => scale = 2,
            "--frames" => frames = value().parse().unwrap_or_else(|_| usage()),
            "--shots" => dir = Some(value()),
            _ => usage(),
        }
    }
    match dir {
        Some(dir) => shots(*renderer, scale, &dir),
        None => measure(*renderer, scale, frames),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles() {
        let t: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(percentile(&t, 50.0), 50.0);
        assert_eq!(percentile(&t, 99.0), 99.0);
        assert_eq!(percentile(&[4.0], 95.0), 4.0);
    }
}
