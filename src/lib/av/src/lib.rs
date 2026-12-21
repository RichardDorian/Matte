//! The player's decoder and sound output: FFmpeg (libavformat, libavcodec,
//! VA-API) and alsa-lib, behind the small C layer in `csrc/tav.c`. Only
//! mechanics live there; every decision is the player's.


pub mod decoders;
mod ffi;
mod hw;
mod media;
mod pcm;
mod types;

#[cfg(test)]
mod tests;

pub use hw::*;
pub use media::*;
pub use pcm::*;
pub use types::*;
