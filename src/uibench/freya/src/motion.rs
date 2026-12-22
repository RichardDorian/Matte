//! Animated values for Freya, with Slint's meaning: a value that moves from
//! where it is to its new target, on a cubic Bézier, at the time given.
//! (Freya's own `use_animation` goes between two fixed values, on the wall
//! clock.)

use freya_core::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// `Theme.ease`.
pub const EASE: Curve = Curve(0.2, 0.9, 0.3, 1.0);
/// CSS's and Slint's ease-in-out.
pub const EASE_IN_OUT: Curve = Curve(0.42, 0.0, 0.58, 1.0);

#[derive(Clone, Copy)]
pub struct Curve(f32, f32, f32, f32);

impl Curve {
    pub fn at(self, x: f32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let bezier = |a: f32, b: f32, t: f32| {
            let u = 1.0 - t;
            3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
        };
        // x grows with t: halve.
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..20 {
            let mid = (lo + hi) / 2.0;
            if bezier(self.0, self.2, mid) < x {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        bezier(self.1, self.3, (lo + hi) / 2.0)
    }
}

struct Tween {
    value: State<f32>,
    from: f32,
    to: f32,
    start: Duration,
    duration: Duration,
    curve: Curve,
}

/// The values that move, and the time.
#[derive(Clone, Default)]
pub struct Motion {
    now: Rc<Cell<Duration>>,
    running: Rc<RefCell<Vec<Tween>>>,
}

impl Motion {
    /// Move every value to where it is at `now`: the components that read
    /// it are drawn again.
    pub fn advance(&self, now: Duration) {
        self.now.set(now);
        self.running.borrow_mut().retain_mut(|t| {
            let x = (now - t.start).as_secs_f32() / t.duration.as_secs_f32();
            t.value
                .set_if_modified(t.from + (t.to - t.from) * t.curve.at(x));
            x < 1.0
        });
    }

    fn retarget(&self, value: State<f32>, to: f32, ms: u64, curve: Curve) {
        let mut running = self.running.borrow_mut();
        running.retain(|t| t.value != value);
        running.push(Tween {
            value,
            from: *value.peek(),
            to,
            start: self.now.get(),
            duration: Duration::from_millis(ms),
            curve,
        });
    }
}

/// `to`, reached in `ms` whenever it changes.
pub fn use_animated(to: f32, ms: u64, curve: Curve) -> f32 {
    let motion = use_consume::<Motion>();
    let value = use_state(|| to);
    let target = use_hook(|| Rc::new(Cell::new(to)));
    if target.replace(to) != to {
        motion.retarget(value, to, ms, curve);
    }
    *value.read()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_start_at_0_end_at_1_and_never_go_back() {
        for c in [EASE, EASE_IN_OUT] {
            assert_eq!((c.at(0.0), c.at(1.0)), (0.0, 1.0));
            let p: Vec<f32> = (0..=100).map(|i| c.at(i as f32 / 100.0)).collect();
            assert!(p.windows(2).all(|w| w[0] <= w[1] + 1e-4), "{p:?}");
        }
        // Symmetric, so half way at half time; `ease` is well ahead.
        assert!((EASE_IN_OUT.at(0.5) - 0.5).abs() < 1e-3);
        assert!(EASE.at(0.5) > 0.9);
    }
}
