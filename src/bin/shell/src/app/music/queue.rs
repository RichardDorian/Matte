//! The queue: the pieces, the order they play in, shuffle and repeat.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::app) enum Repeat {
    #[default]
    Off,
    All,
    One,
}

/// The pieces and the order they play in.
#[derive(Debug, Clone, Default)]
pub(in crate::app) struct Queue {
    pub(in crate::app) items: Vec<MusicItem>,
    /// Places in `items`, in the order they play.
    order: Vec<usize>,
    /// The one on: its place in `order`.
    at: usize,
    pub(in crate::app) shuffle: bool,
    pub(in crate::app) repeat: Repeat,
}

impl Queue {
    pub(in crate::app) fn new(items: Vec<MusicItem>, start: usize) -> Self {
        Self {
            order: (0..items.len()).collect(),
            at: start.min(items.len().saturating_sub(1)),
            items,
            ..Default::default()
        }
    }

    /// The piece on: its place in the request.
    pub(in crate::app) fn index(&self) -> usize {
        self.order.get(self.at).copied().unwrap_or(0)
    }

    pub(in crate::app) fn item(&self) -> Option<&MusicItem> {
        self.items.get(self.index())
    }

    /// The pieces in the order they play, and which one is on.
    pub(in crate::app) fn in_order(&self) -> impl Iterator<Item = (&MusicItem, bool)> {
        self.order
            .iter()
            .enumerate()
            .map(|(n, &i)| (&self.items[i], n == self.at))
    }

    /// Go to the `n`th of the order.
    pub(in crate::app) fn jump(&mut self, n: usize) -> bool {
        let ok = n < self.order.len();
        if ok {
            self.at = n;
        }
        ok
    }

    /// Go to the next piece; false at the end of the queue.
    pub(in crate::app) fn next(&mut self) -> bool {
        if self.at + 1 < self.order.len() {
            self.at += 1;
        } else if self.repeat != Repeat::Off && !self.order.is_empty() {
            self.at = 0;
        } else {
            return false;
        }
        true
    }

    /// The piece ended: what plays after it; false when nothing does.
    pub(in crate::app) fn ended(&mut self) -> bool {
        self.repeat == Repeat::One || self.next()
    }

    /// Go to the piece before; false at the first.
    pub(in crate::app) fn previous(&mut self) -> bool {
        if self.at > 0 {
            self.at -= 1;
        } else if self.repeat != Repeat::Off && !self.order.is_empty() {
            self.at = self.order.len() - 1;
        } else {
            return false;
        }
        true
    }

    /// In a random order (the piece on stays on, the others after it), or
    /// in their own again.
    pub(in crate::app) fn set_shuffle(&mut self, on: bool, mut seed: u64) {
        let now = self.index();
        self.shuffle = on;
        self.order = (0..self.items.len()).collect();
        self.at = now;
        if !on || self.order.is_empty() {
            return;
        }
        self.order.swap(0, now);
        self.at = 0;
        seed |= 1;
        for i in (2..self.order.len()).rev() {
            // xorshift64: which piece comes next needs no better.
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            self.order.swap(i, 1 + (seed % i as u64) as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(n: usize, start: usize) -> Queue {
        let items = (0..n)
            .map(|i| MusicItem {
                url: format!("file:///m/{i}.flac"),
                ..Default::default()
            })
            .collect();
        Queue::new(items, start)
    }

    #[test]
    fn the_queue_plays_in_order_and_ends() {
        let mut q = queue(3, 1);
        assert_eq!(q.index(), 1);
        assert!(q.ended());
        assert_eq!(q.index(), 2);
        assert!(!q.ended(), "nothing after the last");
        assert!(q.previous() && q.previous());
        assert_eq!(q.index(), 0);
        assert!(!q.previous());
        assert_eq!(queue(2, 9).index(), 1, "a start past the end");
        assert!(queue(0, 0).item().is_none());
    }

    #[test]
    fn repeat_goes_round_or_stays() {
        let mut q = queue(2, 1);
        q.repeat = Repeat::All;
        assert!(q.ended());
        assert_eq!(q.index(), 0);
        assert!(q.previous());
        assert_eq!(q.index(), 1);
        q.repeat = Repeat::One;
        assert!(q.ended());
        assert_eq!(q.index(), 1, "the same again");
        assert!(q.next());
        assert_eq!(q.index(), 0, "Next still goes on");
    }

    #[test]
    fn shuffle_keeps_the_piece_on_and_plays_each_once() {
        for seed in 0..50 {
            let mut q = queue(10, 4);
            q.set_shuffle(true, seed);
            assert_eq!(q.index(), 4);
            let mut seen = vec![q.index()];
            while q.next() {
                seen.push(q.index());
            }
            let mut all = seen.clone();
            all.sort();
            assert_eq!(all, (0..10).collect::<Vec<_>>(), "{seen:?}");
            let on = q.index();
            q.set_shuffle(false, 0);
            assert_eq!(q.index(), on);
            assert_eq!(q.next(), on < 9);
        }
        let mut one = queue(1, 0);
        one.set_shuffle(true, 7);
        assert!(!one.next());
    }
}
