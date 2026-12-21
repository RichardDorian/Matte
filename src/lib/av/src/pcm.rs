//! ALSA sound output.

use std::ffi::{c_char, c_int, CString};

use crate::ffi::*;

/// Bytes of one sample of `bits` (24 travels in 32).
pub fn sample_bytes(bits: u32) -> usize {
    if bits > 16 {
        4
    } else {
        2
    }
}

/// An ALSA playback device.
pub struct Pcm {
    p: *mut tav,
    frame_bytes: usize,
}

unsafe impl Send for Pcm {}

impl Pcm {
    /// `bits` as Media::set_audio_output: 16 is S16_LE, 24 and 32 S32_LE.
    pub fn open(dev: &str, rate: u32, channels: u32, bits: u32) -> Result<Self, String> {
        let d = CString::new(dev).map_err(|e| e.to_string())?;
        let mut err = [0 as c_char; 256];
        let p = unsafe {
            tav_pcm_open(
                d.as_ptr(),
                rate as c_int,
                channels as c_int,
                bits as c_int,
                err.as_mut_ptr(),
                err.len() as c_int,
            )
        };
        if p.is_null() {
            return Err(cstr(&err));
        }
        Ok(Self {
            p,
            frame_bytes: channels as usize * sample_bytes(bits),
        })
    }

    /// An HDMI or S/PDIF output (`hw:card,device`) for passthrough: marked
    /// non-audio (its IEC958 control `ctl_index`) while open, taking the
    /// bursts of `Media::set_passthrough` bit for bit.
    pub fn open_iec(
        card: u32,
        device: u32,
        ctl_index: u32,
        rate: u32,
        channels: u32,
    ) -> Result<Self, String> {
        let mut err = [0 as c_char; 256];
        let p = unsafe {
            tav_pcm_open_iec(
                card as c_int,
                device as c_int,
                ctl_index as c_int,
                rate as c_int,
                channels as c_int,
                err.as_mut_ptr(),
                err.len() as c_int,
            )
        };
        if p.is_null() {
            return Err(cstr(&err));
        }
        Ok(Self {
            p,
            frame_bytes: channels as usize * 2,
        })
    }

    /// Write interleaved samples (as from Media::audio); blocks while the
    /// device's buffer is full.
    pub fn write(&mut self, samples: &[u8]) -> Result<(), String> {
        let frames = samples.len() / self.frame_bytes;
        let r = unsafe { tav_pcm_write(self.p, samples.as_ptr(), frames as c_int) };
        if r < 0 {
            Err(format!("ALSA write failed ({r})"))
        } else {
            Ok(())
        }
    }

    /// How long until what was written last is heard.
    pub fn delay_us(&self) -> i64 {
        unsafe { tav_pcm_delay_us(self.p) }
    }

    /// Throw away what is buffered (pause, seek).
    pub fn drop_buffered(&mut self) {
        unsafe { tav_pcm_drop(self.p) }
    }

    /// Play out what is buffered (end of stream).
    pub fn drain(&mut self) {
        unsafe { tav_pcm_drain(self.p) }
    }
}

impl Drop for Pcm {
    fn drop(&mut self) {
        unsafe { tav_pcm_close(self.p) }
    }
}
