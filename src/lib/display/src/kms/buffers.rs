//! Scanout buffers: dumb buffers mapped for the CPU to draw into,
//! framebuffers for what the GPU drew, and the rectangles copied into
//! them each frame.

use super::{planes, Card, GpuBuffer};
use drm::control::{dumbbuffer::DumbBuffer, framebuffer, Device as ControlDevice};
use std::io;

/// The UI plane's two ARGB8888 buffers while video is on a plane.
pub(super) type UiBuffers = ([DumbBuffer; 2], [framebuffer::Handle; 2], [Mapping; 2]);

/// A scanout buffer mapped into our memory for as long as it exists:
/// mapping it for every frame would fault every page in again.
pub(super) struct Mapping {
    ptr: *mut u8,
    len: usize,
}

impl Mapping {
    pub(super) fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr as *mut u32, self.len / 4) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.ptr as *mut libc::c_void, self.len) };
    }
}

/// Scanout buffers, their framebuffers and their mappings.
pub(super) type Buffers = ([DumbBuffer; 2], [framebuffer::Handle; 2], [Mapping; 2]);

/// A black scanout buffer, XRGB8888 or (`deep`) XRGB2101010, its
/// framebuffer, and its mapping.
pub(super) fn scanout_buffer(
    card: &Card,
    (w, h): (u32, u32),
    deep: bool,
) -> io::Result<(DumbBuffer, framebuffer::Handle, Mapping)> {
    use drm::buffer::DrmFourcc;
    let format = if deep {
        DrmFourcc::Xrgb2101010
    } else {
        DrmFourcc::Xrgb8888
    };
    let mut db = card.create_dumb_buffer((w, h), format, 32)?;
    let mapping = {
        let mut map = card.map_dumb_buffer(&mut db)?;
        let bytes: &mut [u8] = map.as_mut();
        // Start black: same as what the TV shows while it syncs.
        bytes.fill(0);
        let m = Mapping {
            ptr: bytes.as_mut_ptr(),
            len: bytes.len(),
        };
        // Kept mapped: `Mapping` unmaps it when the buffer goes.
        std::mem::forget(map);
        m
    };
    // Depth 30 is XRGB2101010 for the legacy call.
    let fb = match card.add_framebuffer(&db, if deep { 30 } else { 24 }, 32) {
        Ok(fb) => fb,
        Err(e) => {
            drop(mapping);
            let _ = card.destroy_dumb_buffer(db);
            return Err(e);
        }
    };
    Ok((db, fb, mapping))
}

/// A framebuffer for a buffer the GPU drew: its handles are the card's
/// (not closed here: the GPU's allocator owns them). ARGB is shown as XRGB
/// unless `alpha` (the UI plane over video): the UI alone is opaque, the
/// primary plane may not blend.
/// `modifiers`: the driver takes framebuffer modifiers (DRM_CAP_ADDFB2_MODIFIERS;
/// virtio-gpu doesn't): without, only a linear or implicit layout can be shown.
pub(super) fn gpu_framebuffer(
    card: &Card,
    b: &GpuBuffer,
    modifiers: bool,
    alpha: bool,
) -> io::Result<framebuffer::Handle> {
    use drm::buffer::{DrmFourcc, DrmModifier, Handle as BufferHandle, PlanarBuffer};
    struct Planar<'a>(&'a GpuBuffer, DrmFourcc, bool);
    impl PlanarBuffer for Planar<'_> {
        fn size(&self) -> (u32, u32) {
            (self.0.width, self.0.height)
        }
        fn format(&self) -> DrmFourcc {
            self.1
        }
        fn modifier(&self) -> Option<DrmModifier> {
            (self.2 && self.0.modifier != planes::MOD_INVALID)
                .then(|| DrmModifier::from(self.0.modifier))
        }
        fn pitches(&self) -> [u32; 4] {
            self.0.pitches
        }
        fn handles(&self) -> [Option<BufferHandle>; 4] {
            std::array::from_fn(|i| {
                (i < self.0.planes as usize)
                    .then(|| std::num::NonZeroU32::new(self.0.handles[i]))
                    .flatten()
                    .map(BufferHandle::from)
            })
        }
        fn offsets(&self) -> [u32; 4] {
            self.0.offsets
        }
    }
    let fourcc = match b.fourcc {
        f if alpha => f,
        f if f == u32::from_le_bytes(*b"AR24") => u32::from_le_bytes(*b"XR24"),
        f if f == u32::from_le_bytes(*b"AR30") => u32::from_le_bytes(*b"XR30"),
        f => f,
    };
    let format = DrmFourcc::try_from(fourcc)
        .map_err(|_| io::Error::other(format!("unknown DRM format {fourcc:#x}")))?;
    // Linear (0) or implicit: fine without saying so.
    if !modifiers && b.modifier != 0 && b.modifier != planes::MOD_INVALID {
        return Err(io::Error::other("the driver takes no modifiers"));
    }
    let flags = if modifiers && b.modifier != planes::MOD_INVALID {
        drm::control::FbCmd2Flags::MODIFIERS
    } else {
        drm::control::FbCmd2Flags::empty()
    };
    card.add_planar_framebuffer(&Planar(b, format, modifiers), flags)
}

/// "XR24", "NV12": a DRM format's name.
pub(super) fn fourcc_name(f: u32) -> String {
    f.to_le_bytes()
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '?'
            }
        })
        .collect()
}

/// The modifiers an IN_FORMATS blob (struct drm_format_modifier_blob)
/// lists for `fourcc`.
pub(super) fn in_formats_modifiers(blob: &[u8], fourcc: u32) -> Vec<u64> {
    let u32_at = |o: usize| {
        blob.get(o..o + 4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    };
    let u64_at = |o: usize| {
        blob.get(o..o + 8)
            .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
    };
    let (Some(nf), Some(fo), Some(nm), Some(mo)) = (u32_at(8), u32_at(12), u32_at(16), u32_at(20))
    else {
        return Vec::new();
    };
    let Some(index) = (0..nf as usize).find(|&i| u32_at(fo as usize + i * 4) == Some(fourcc))
    else {
        return Vec::new();
    };
    // struct drm_format_modifier: u64 formats (a bitmask of the formats
    // from `offset` on), u32 offset, u32 pad, u64 modifier.
    (0..nm as usize)
        .filter_map(|i| {
            let at = mo as usize + i * 24;
            let (mask, offset, modifier) =
                (u64_at(at)?, u32_at(at + 8)? as usize, u64_at(at + 16)?);
            (index >= offset && index < offset + 64 && mask & (1 << (index - offset)) != 0)
                .then_some(modifier)
        })
        .collect()
}

/// A clear ARGB8888 buffer for the UI plane, its framebuffer, its mapping.
pub(super) fn argb_buffer(
    card: &Card,
    (w, h): (u32, u32),
) -> io::Result<(DumbBuffer, framebuffer::Handle, Mapping)> {
    use drm::buffer::DrmFourcc;
    let mut db = card.create_dumb_buffer((w, h), DrmFourcc::Argb8888, 32)?;
    let mapping = {
        let mut map = card.map_dumb_buffer(&mut db)?;
        let bytes: &mut [u8] = map.as_mut();
        bytes.fill(0);
        let m = Mapping {
            ptr: bytes.as_mut_ptr(),
            len: bytes.len(),
        };
        std::mem::forget(map);
        m
    };
    // Depth 32 with 32 bpp is ARGB8888 for the legacy call.
    match card.add_framebuffer(&db, 32, 32) {
        Ok(fb) => Ok((db, fb, mapping)),
        Err(e) => {
            drop(mapping);
            let _ = card.destroy_dumb_buffer(db);
            Err(e)
        }
    }
}

/// Rectangles (x1, y1, x2, y2) to copy into the buffer about to be shown:
/// this frame's damage, plus, with two flipped buffers, last frame's
/// (that buffer is two frames old). Clamped to the screen.
pub fn copy_rects(
    damage: &[(i32, i32, u32, u32)],
    older: &[(i32, i32, u32, u32)],
    w: u32,
    h: u32,
) -> Vec<(usize, usize, usize, usize)> {
    damage
        .iter()
        .chain(older)
        .filter_map(|&(x, y, dw, dh)| {
            let x1 = x.clamp(0, w as i32) as usize;
            let y1 = y.clamp(0, h as i32) as usize;
            let x2 = (x + dw as i32).clamp(0, w as i32) as usize;
            let y2 = (y + dh as i32).clamp(0, h as i32) as usize;
            (x2 > x1 && y2 > y1).then_some((x1, y1, x2, y2))
        })
        .collect()
}

pub(super) fn copy_into(
    dst: &mut [u32],
    dst_stride: usize,
    src: &[u32],
    src_stride: usize,
    rects: &[(usize, usize, usize, usize)],
) {
    for &(x1, y1, x2, y2) in rects {
        for row in y1..y2 {
            dst[row * dst_stride + x1..row * dst_stride + x2]
                .copy_from_slice(&src[row * src_stride + x1..row * src_stride + x2]);
        }
    }
}
