//! What the box's decoders take, asked without a title (decision 0067):
//! the facts the player's choice of decoder rests on, for apps that ask
//! before they play. The choice itself is the player's (`matte-playback`).

use std::ffi::{c_char, c_int, CStr, CString};

#[repr(C)]
struct RawVaProfile {
    codec: [c_char; 16],
    profile: [c_char; 24],
    max_width: c_int,
    max_height: c_int,
}

extern "C" {
    fn tav_default_decoder(codec: *const c_char, hardware: *mut c_int) -> *const c_char;
    fn tav_decoder_on(codec: *const c_char, device: *const c_char) -> *const c_char;
    fn tav_has_m2m_decoder(codec: *const c_char) -> c_int;
    fn tav_va_profiles(device: *const c_char, out: *mut RawVaProfile, n: c_int) -> c_int;
    fn tav_drm_opens(device: *const c_char) -> c_int;
    fn tav_v4l2_decodes(
        codec: *const c_char,
        stateless: c_int,
        max_w: *mut c_int,
        max_h: *mut c_int,
    ) -> c_int;
}

/// The largest coded picture a decoder takes; None where it doesn't say.
pub type MaxSize = Option<(u32, u32)>;

fn size(w: c_int, h: c_int) -> MaxSize {
    (w > 0 && h > 0).then_some((w as u32, h as u32))
}

fn text(s: &[c_char]) -> String {
    let bytes: Vec<u8> = s.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// FFmpeg's default decoder of `codec` (FFmpeg's name, "hevc"): its name
/// and whether it decodes on a device of its own rather than the CPU.
/// None: FFmpeg has none (this build leaves it out).
pub fn default_decoder(codec: &str) -> Option<(String, bool)> {
    let codec = CString::new(codec).ok()?;
    let mut hardware = 0;
    let name = unsafe { tav_default_decoder(codec.as_ptr(), &mut hardware) };
    (!name.is_null()).then(|| {
        let name = unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned();
        (name, hardware != 0)
    })
}

/// The decoder of `codec` that decodes on a device of type `device`
/// ("vaapi", "drm"): FFmpeg's default one, else another it has (AV1's
/// own, where the default is dav1d). None: only the CPU decodes it.
pub fn decoder_on(codec: &str, device: &str) -> Option<String> {
    let (codec, device) = (CString::new(codec).ok()?, CString::new(device).ok()?);
    let name = unsafe { tav_decoder_on(codec.as_ptr(), device.as_ptr()) };
    (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned())
}

/// Whether FFmpeg has a stateful V4L2 M2M decoder for `codec`.
pub fn has_m2m_decoder(codec: &str) -> bool {
    CString::new(codec).is_ok_and(|c| unsafe { tav_has_m2m_decoder(c.as_ptr()) } != 0)
}

/// A profile the GPU decodes through VA-API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaProfile {
    /// FFmpeg's name of the codec: "hevc".
    pub codec: String,
    /// "main10" (dev.mattetv.player.v1.varlink names them).
    pub profile: String,
    pub max_size: MaxSize,
}

/// The device the player's video decoding opens (`tav.c`'s backends, in
/// their order), and what it decodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gpu {
    /// VA-API (the PCs), with the profiles its driver decodes.
    VaApi(Vec<VaProfile>),
    /// FFmpeg's DRM device: the V4L2 request API's decoders hand their
    /// frames there (the Raspberry Pis' HEVC).
    Drm,
    /// Neither opens.
    None,
}

/// The device titles decode on, behind render node `device` (None: the
/// default, as [`crate::hw_device`]): VA-API if it opens, else DRM.
pub fn gpu(device: Option<&str>) -> Gpu {
    let device = device.and_then(|d| CString::new(d).ok());
    let ptr = device.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
    const MAX: usize = 64;
    let mut out: Vec<RawVaProfile> = (0..MAX)
        .map(|_| RawVaProfile {
            codec: [0; 16],
            profile: [0; 24],
            max_width: 0,
            max_height: 0,
        })
        .collect();
    let n = unsafe { tav_va_profiles(ptr, out.as_mut_ptr(), MAX as c_int) };
    if n >= 0 {
        out.truncate(n as usize);
        return Gpu::VaApi(
            out.iter()
                .map(|p| VaProfile {
                    codec: text(&p.codec),
                    profile: text(&p.profile),
                    max_size: size(p.max_width, p.max_height),
                })
                .collect(),
        );
    }
    if unsafe { tav_drm_opens(ptr) } != 0 {
        Gpu::Drm
    } else {
        Gpu::None
    }
}

/// Whether a V4L2 decoder of the box takes `codec`: a stateless one (the
/// request API) or a stateful memory-to-memory one. Some(the largest
/// picture it says it takes) if one does.
pub fn v4l2_decoder(codec: &str, stateless: bool) -> Option<MaxSize> {
    let codec = CString::new(codec).ok()?;
    let (mut w, mut h) = (0, 0);
    let found = unsafe { tav_v4l2_decodes(codec.as_ptr(), stateless as c_int, &mut w, &mut h) };
    (found != 0).then(|| size(w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffmpeg_names_its_default_decoders() {
        let (name, hardware) = default_decoder("h264").expect("FFmpeg decodes H.264");
        assert_eq!(name, "h264");
        assert!(!hardware);
        assert_eq!(default_decoder("nonsense"), None);
        assert_eq!(default_decoder("h\0"), None);
        assert!(!has_m2m_decoder("nonsense"));
    }

    /// The probes run on whatever the machine has; they only must not fail.
    #[test]
    fn the_gpu_and_v4l2_probes_answer_on_any_machine() {
        if let Gpu::VaApi(profiles) = gpu(None) {
            for p in &profiles {
                assert!(!p.codec.is_empty() && !p.profile.is_empty(), "{p:?}");
            }
        }
        assert_eq!(v4l2_decoder("ffv1", true), None, "no V4L2 format for it");
        let _ = v4l2_decoder("h264", false);
    }
}
