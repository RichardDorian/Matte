//! Small, blocking PCM capture for short voice commands.
//!
//! The assistant captures only after a remote voice action or while its
//! wake-word mode is enabled. Audio is held in memory and sent to the
//! configured self-hosted model server.

use std::{
    ffi::{CStr, CString},
    io,
    ptr::NonNull,
};

const STREAM_CAPTURE: libc::c_int = 1;
const ACCESS_RW_INTERLEAVED: libc::c_int = 3;
const FORMAT_S16_LE: libc::c_int = 2;

#[repr(C)]
struct SndPcm {
    _private: [u8; 0],
}

#[link(name = "asound")]
unsafe extern "C" {
    fn snd_pcm_open(
        pcm: *mut *mut SndPcm,
        name: *const libc::c_char,
        stream: libc::c_int,
        mode: libc::c_int,
    ) -> libc::c_int;
    fn snd_pcm_set_params(
        pcm: *mut SndPcm,
        format: libc::c_int,
        access: libc::c_int,
        channels: libc::c_uint,
        rate: libc::c_uint,
        soft_resample: libc::c_int,
        latency_us: libc::c_uint,
    ) -> libc::c_int;
    fn snd_pcm_readi(
        pcm: *mut SndPcm,
        buffer: *mut libc::c_void,
        frames: libc::c_ulong,
    ) -> libc::c_long;
    fn snd_pcm_recover(pcm: *mut SndPcm, error: libc::c_int, silent: libc::c_int) -> libc::c_int;
    fn snd_pcm_close(pcm: *mut SndPcm) -> libc::c_int;
    fn snd_strerror(error: libc::c_int) -> *const libc::c_char;
}

/// A mono, 16-bit, 16 kHz capture stream suitable for the supported speech
/// model. Calls to [`read_frames`](Self::read_frames) block until PCM arrives.
pub struct Capture {
    pcm: NonNull<SndPcm>,
    rate: u32,
}

// The handle is moved to one dedicated capture thread and never shared.
unsafe impl Send for Capture {}

impl Capture {
    /// Open an ALSA capture PCM, normally `default` or `hw:CARD,DEVICE`.
    pub fn open(device: &str, rate: u32) -> io::Result<Self> {
        let name = CString::new(device)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid ALSA device name"))?;
        let mut raw = std::ptr::null_mut();
        let status = unsafe { snd_pcm_open(&mut raw, name.as_ptr(), STREAM_CAPTURE, 0) };
        if status < 0 {
            return Err(alsa_error(status));
        }
        let Some(pcm) = NonNull::new(raw) else {
            return Err(io::Error::other("ALSA returned a null capture handle"));
        };
        let status = unsafe {
            snd_pcm_set_params(
                pcm.as_ptr(),
                FORMAT_S16_LE,
                ACCESS_RW_INTERLEAVED,
                1,
                rate,
                1,
                100_000,
            )
        };
        if status < 0 {
            unsafe {
                snd_pcm_close(pcm.as_ptr());
            }
            return Err(alsa_error(status));
        }
        Ok(Self { pcm, rate })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Read up to `samples.len()` mono samples. A recoverable ALSA underrun
    /// or overrun is recovered and retried once.
    pub fn read_frames(&mut self, samples: &mut [i16]) -> io::Result<usize> {
        if samples.is_empty() {
            return Ok(0);
        }
        let mut frames = unsafe {
            snd_pcm_readi(
                self.pcm.as_ptr(),
                samples.as_mut_ptr().cast(),
                samples.len() as libc::c_ulong,
            )
        };
        if frames < 0 {
            let recovered = unsafe { snd_pcm_recover(self.pcm.as_ptr(), frames as libc::c_int, 1) };
            if recovered < 0 {
                return Err(alsa_error(recovered));
            }
            frames = unsafe {
                snd_pcm_readi(
                    self.pcm.as_ptr(),
                    samples.as_mut_ptr().cast(),
                    samples.len() as libc::c_ulong,
                )
            };
        }
        if frames < 0 {
            Err(alsa_error(frames as libc::c_int))
        } else {
            Ok(frames as usize)
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            snd_pcm_close(self.pcm.as_ptr());
        }
    }
}

fn alsa_error(code: libc::c_int) -> io::Error {
    let message = unsafe { CStr::from_ptr(snd_strerror(code)) }.to_string_lossy();
    io::Error::other(format!("ALSA capture: {message}"))
}
