//! HDR10+ dynamic metadata, from the video's (SMPTE ST 2094-40, an ITU-T
//! T.35 message) to the infoframe an HDMI TV takes.
//!
//! The infoframe is a vendor-specific one of 27 bytes: the message rounded
//! to a byte or so a value, without what a TV doesn't need. Its layout is in
//! no public standard. This is what Amlogic's drivers send
//! (`hdmitx_set_hdr10plus_pkt`, rounded by `hdr10_plus_hdmitx_vsif_parser`),
//! which is also how Amlogic's and Allwinner's HDMI inputs read it: decision
//! 0013 has the sources, and what is ours.

/// The connector property a driver offers when it can send the HDR10+
/// infoframe with each frame: a blob, the 27 bytes [`infoframe`] makes, 0 for
/// none. The static `HDR_OUTPUT_METADATA` still carries the PQ signal itself.
/// It is of our Raspberry Pi 5 kernel; without it HDR10+ plays as HDR10
/// (decision 0013).
pub const PROPERTY: &str = "HDR10_PLUS_INFOFRAME";

/// The T.35 header of an ST 2094-40 message: country code 0xB5, terminal
/// provider 0x003C, oriented code 0x0001, application 4.
const T35_HEADER: [u8; 6] = [0xb5, 0x00, 0x3c, 0x00, 0x01, 0x04];

/// The infoframe's payload, PB1 to PB27: the kernel adds its header and
/// checksum.
pub type Infoframe = [u8; 27];

/// The values the infoframe gives a percentile each.
const PERCENTILES: usize = 9;
/// The curve anchors it has room for.
const ANCHORS: usize = 9;

/// The infoframe for a frame's T.35 message, header first. None if it isn't
/// ST 2094-40 metadata, is cut short, or has no brightness distribution an
/// infoframe can carry. The message is a file's: nothing in it is trusted.
pub fn infoframe(message: &[u8]) -> Option<Infoframe> {
    Some(pack(&Scene::read(message.strip_prefix(&T35_HEADER)?)?))
}

/// What the infoframe needs of a message: its whole picture's (window 0).
/// Luminances but the target are in tenths of a nit.
#[derive(Debug, Default, PartialEq)]
struct Scene {
    version: u32,
    /// The peak of the display it was graded for, in nits.
    target_nits: u32,
    average_maxrgb: u32,
    percentiles: Vec<u32>,
    curve: Option<Curve>,
}

/// The tone curve: a knee (12 bits), then a Bézier curve (10-bit anchors).
#[derive(Debug, Default, PartialEq)]
struct Curve {
    knee: (u32, u32),
    anchors: Vec<u32>,
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    /// The next `n` (32 at most) bits; None past the end.
    fn take(&mut self, n: usize) -> Option<u32> {
        let mut v = 0u64;
        for i in self.at..self.at + n {
            let byte = *self.data.get(i / 8)?;
            v = v << 1 | (byte >> (7 - i % 8) & 1) as u64;
        }
        self.at += n;
        Some(v as u32)
    }

    fn flag(&mut self) -> Option<bool> {
        self.take(1).map(|b| b != 0)
    }

    fn skip(&mut self, n: usize) {
        self.at += n;
    }

    /// A display's actual peak luminance: a grid of values, not needed.
    fn skip_peaks(&mut self) -> Option<()> {
        if self.flag()? {
            let (rows, cols) = (self.take(5)?, self.take(5)?);
            self.skip((rows * cols * 4) as usize);
        }
        Some(())
    }
}

impl Scene {
    /// The message after its T.35 header.
    fn read(data: &[u8]) -> Option<Self> {
        let mut b = Bits { data, at: 0 };
        // 0 and 1 are all there are; the infoframe has 2 bits for it.
        let version = b.take(8).filter(|v| *v <= 1)?;
        let windows = b.take(2).filter(|w| (1..=3).contains(w))?;
        // Where the windows other than the whole picture are.
        b.skip((windows as usize - 1) * 153);
        let mut s = Self {
            version,
            target_nits: b.take(27)?,
            ..Default::default()
        };
        b.skip_peaks()?;
        for w in 0..windows {
            b.skip(3 * 17); // the most of each of R, G and B
            let average = b.take(17)?;
            let n = b.take(4)?;
            let values: Option<Vec<u32>> = (0..n)
                .map(|_| {
                    b.skip(7); // which percentile: always the same ones
                    b.take(17)
                })
                .collect();
            b.skip(10); // fraction of bright pixels
            if w == 0 {
                (s.average_maxrgb, s.percentiles) = (average, values?);
            }
        }
        b.skip_peaks()?;
        // Window 0's comes first: the rest isn't needed.
        if b.flag()? {
            let knee = (b.take(12)?, b.take(12)?);
            let n = b.take(4)?;
            let anchors: Option<Vec<u32>> = (0..n).map(|_| b.take(10)).collect();
            s.curve = Some(Curve {
                knee,
                anchors: anchors?,
            });
        }
        (s.percentiles.len() >= PERCENTILES).then_some(s)
    }
}

/// Rounded to 16 nits, as the infoframe has luminances.
fn luminance(tenths: u32) -> u8 {
    ((tenths / 10 + 8) >> 4).min(255) as u8
}

fn pack(s: &Scene) -> Infoframe {
    let mut pb = [0u8; 27];
    // The HDR10+ OUI, 90-84-8B, low byte first.
    pb[..3].copy_from_slice(&[0x8b, 0x84, 0x90]);
    let target = ((s.target_nits.min(1024) + 16) >> 5).min(31) as u8;
    pb[3] = (s.version as u8) << 6 | target << 1;
    pb[4] = luminance(s.average_maxrgb);
    for (i, out) in pb[5..5 + PERCENTILES].iter_mut().enumerate() {
        *out = match i {
            // Since version 1 not a luminance but a percentage: as it is.
            2 if s.version != 0 => s.percentiles[i].min(255) as u8,
            // Version 0 may list a tenth; the last two then are the 98th
            // and the 99th, which the infoframe wants.
            8 if s.version == 0 && s.percentiles.len() == 10 => luminance(s.percentiles[9]),
            _ => luminance(s.percentiles[i]),
        };
    }
    // Part of a Bézier curve is another curve: one with too many anchors is
    // left out, and the TV makes its own from the distribution.
    if let Some(c) = s.curve.as_ref().filter(|c| c.anchors.len() <= ANCHORS) {
        let ten = |v: u32| ((v + 2) >> 2).min(1023);
        let (x, y) = (ten(c.knee.0), ten(c.knee.1));
        pb[14] = (c.anchors.len() as u8) << 4 | (x >> 6) as u8;
        pb[15] = ((x & 0x3f) << 2 | y >> 8) as u8;
        pb[16] = y as u8;
        for (out, a) in pb[17..].iter_mut().zip(&c.anchors) {
            *out = ((a + 2) >> 2).min(255) as u8;
        }
    }
    // Bit 7: graphics are in the picture (not said). Bit 6: the metadata is
    // of the very frame it comes with.
    pb[26] = 1 << 6;
    pb
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bits written one value after the other.
    #[derive(Default)]
    struct Writer(Vec<bool>);

    impl Writer {
        fn put(&mut self, v: u32, n: usize) -> &mut Self {
            self.0.extend((0..n).rev().map(|i| v >> i & 1 != 0));
            self
        }

        fn message(&self) -> Vec<u8> {
            let bytes = self.0.chunks(8).map(|c| {
                c.iter()
                    .enumerate()
                    .fold(0, |b, (i, on)| b | (*on as u8) << (7 - i))
            });
            T35_HEADER.into_iter().chain(bytes).collect()
        }
    }

    /// A message of one window, as ST 2094-40 lays it out.
    fn message(version: u32, target: u32, average: u32, percentiles: &[u32], curve: Option<(u32, u32, &[u32])>) -> Vec<u8> {
        let mut w = Writer::default();
        w.put(version, 8).put(1, 2).put(target, 27).put(0, 1);
        w.put(3000, 17).put(4000, 17).put(5000, 17).put(average, 17);
        w.put(percentiles.len() as u32, 4);
        for p in percentiles {
            w.put(50, 7).put(*p, 17);
        }
        w.put(0, 10).put(0, 1).put(curve.is_some() as u32, 1);
        if let Some((x, y, anchors)) = curve {
            w.put(x, 12).put(y, 12).put(anchors.len() as u32, 4);
            for a in anchors {
                w.put(*a, 10);
            }
        }
        w.put(0, 1); // no colour saturation mapping
        w.message()
    }

    const PERCENTILE_VALUES: [u32; 9] = [10, 5000, 99, 200, 1600, 4000, 8000, 16000, 50000];
    const ANCHOR_VALUES: [u32; 9] = [102, 205, 307, 410, 512, 614, 717, 819, 1023];

    #[test]
    fn packs_the_infoframe_byte_for_byte() {
        // Worked out by hand from Amlogic's rounding and layout.
        let m = message(1, 400, 1000, &PERCENTILE_VALUES, Some((1023, 2050, &ANCHOR_VALUES)));
        assert_eq!(
            infoframe(&m).unwrap(),
            [
                0x8b, 0x84, 0x90, // OUI
                0x5a, // version 1, 400 nits: 13 x 32
                6,    // average: 100 nits
                0, 31, 99, 1, 10, 25, 50, 100, 255, // distribution
                0x94, 0x02, 0x01, // 9 anchors, knee (256, 513)
                26, 51, 77, 103, 128, 154, 179, 205, 255, // anchors
                0x40, // no graphics, no delay
            ]
        );
    }

    #[test]
    fn version_0_has_luminances_only_and_the_99th_percentile_last() {
        let ten = [160, 320, 480, 640, 800, 960, 1120, 1280, 1440, 16000];
        let pb = infoframe(&message(0, 10_000, 40_960, &ten, None)).unwrap();
        // The target's most is 31 x 32 nits.
        assert_eq!((pb[3], pb[4]), (31 << 1, 255));
        assert_eq!(pb[5..14], [1, 2, 3, 4, 5, 6, 7, 8, 100]);
        // No curve: all of it zero.
        assert_eq!(pb[14..26], [0; 12]);
        assert_eq!(pb[26], 0x40);
    }

    #[test]
    fn a_curve_the_infoframe_has_no_room_for_is_left_out() {
        let m = message(1, 400, 1000, &PERCENTILE_VALUES, Some((1023, 2050, &[500; 10])));
        let pb = infoframe(&m).unwrap();
        assert_eq!(pb[14..26], [0; 12]);
        assert_eq!(pb[4], 6, "the rest is there");
    }

    #[test]
    fn other_windows_and_actual_peaks_are_stepped_over() {
        let mut w = Writer::default();
        w.put(1, 8).put(2, 2);
        for _ in 0..153 {
            w.put(1, 1);
        }
        w.put(400, 27).put(1, 1).put(2, 5).put(3, 5);
        for _ in 0..6 {
            w.put(15, 4);
        }
        for average in [1000, 90_000] {
            w.put(3000, 17).put(4000, 17).put(5000, 17).put(average, 17).put(9, 4);
            for p in PERCENTILE_VALUES {
                w.put(50, 7).put(p, 17);
            }
            w.put(0, 10);
        }
        w.put(1, 1).put(1, 5).put(1, 5).put(15, 4);
        w.put(1, 1).put(1023, 12).put(2050, 12).put(9, 4);
        for a in ANCHOR_VALUES {
            w.put(a, 10);
        }
        w.put(0, 1).put(0, 2);
        let one = message(1, 400, 1000, &PERCENTILE_VALUES, Some((1023, 2050, &ANCHOR_VALUES)));
        assert_eq!(infoframe(&w.message()), infoframe(&one));
    }

    #[test]
    fn what_a_file_may_hold_instead_is_refused() {
        let good = message(1, 400, 1000, &PERCENTILE_VALUES, Some((1023, 2050, &ANCHOR_VALUES)));
        assert!(infoframe(&good).is_some());
        // Cut short anywhere (its last byte only holds bits not needed).
        for n in 0..good.len() - 1 {
            assert_eq!(infoframe(&good[..n]), None, "{n} bytes");
        }
        // Another application of T.35, another version, no windows, too few
        // percentiles.
        let with = |at: usize, v: u8| {
            let mut m = good.clone();
            m[at] = v;
            infoframe(&m)
        };
        assert_eq!(with(5, 5), None);
        assert_eq!(with(6, 2), None);
        assert_eq!(with(7, good[7] & 0x3f), None);
        assert_eq!(infoframe(&message(1, 400, 1000, &PERCENTILE_VALUES[..8], None)), None);
        // Any bytes at all: an answer, never a panic.
        for fill in 0..=255 {
            let mut m = T35_HEADER.to_vec();
            m.resize(920, fill);
            m[6] = 1;
            let _ = infoframe(&m);
        }
    }
}
