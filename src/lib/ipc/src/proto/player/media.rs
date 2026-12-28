//! What is playing, as the player tells it: the media's tracks and tags,
//! the playback's state, and its statistics.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaybackState {
    Idle,
    Opening,
    Paused,
    Playing,
    Ended,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DynamicRange {
    #[default]
    Sdr,
    Hdr10,
    Hlg,
}

/// A video's Dolby Vision, as its container says (decision 0070).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DolbyVision {
    pub profile: u8,
    /// What its base layer is by itself: 1 and 6 HDR10, 2 SDR, 4 HLG, 0
    /// nothing a TV shows.
    pub compatibility: u8,
    /// An enhancement layer, which isn't decoded, may change the picture.
    #[serde(default)]
    pub fel: bool,
}

/// The two ways a TV takes Dolby Vision (decision 0070).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DolbyOutput {
    /// The video with its metadata, which the TV maps to its panel.
    Standard,
    /// PQ video said to be mapped already.
    LowLatency,
}

/// HDR mastering metadata (SMPTE ST 2086) and light levels (CTA-861.3).
/// Zero fields are unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct HdrMastering {
    /// CIE xy of the mastering display's red, green and blue, and white.
    pub primaries: [(f64, f64); 3],
    pub white: (f64, f64),
    /// The mastering display's peak and black, in nits.
    pub max_nits: f64,
    pub min_nits: f64,
    /// The content's brightest pixel and brightest frame average, in nits.
    pub max_cll: u32,
    pub max_fall: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// What `SelectAudio` / `SelectSubtitle` take.
    pub index: usize,
    pub codec: String,
    /// As the file says: an ISO 639 code ("eng", "fr"), if any.
    pub language: Option<String>,
    pub channels: Option<u32>,
    /// The file's own name for it ("Director's commentary").
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub default: bool,
    /// Only the foreign-language parts (signs, a character speaking
    /// another language).
    #[serde(default)]
    pub forced: bool,
    /// For the deaf and hard of hearing (SDH).
    #[serde(default)]
    pub hearing_impaired: bool,
    /// Picture subtitles (PGS, DVD, DVB).
    #[serde(default)]
    pub bitmap: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaInfo {
    pub uri: String,
    pub title: String,
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    /// Exact frame rate as a rational, e.g. 24000/1001.
    pub frame_rate_num: u32,
    pub frame_rate_den: u32,
    pub dynamic_range: DynamicRange,
    /// HDR mastering metadata, if the file has some: what the TV is told
    /// when it is switched to HDR.
    #[serde(default)]
    pub mastering: Option<HdrMastering>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dolby_vision: Option<DolbyVision>,
    pub audio_tracks: Vec<Track>,
    pub subtitle_tracks: Vec<Track>,
    /// How the video is decoded, e.g. "h264 (GPU)" or "hevc (software)";
    /// empty without video.
    #[serde(default)]
    pub decoder: String,
    /// What a piece of music is, as its file says (empty for a video).
    #[serde(default)]
    pub tags: MusicTags,
    /// Its cover art: a picture file the shell can read (the file's own,
    /// copied out, or the one in its folder), there while the title is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    /// The sound as the file has it: its rate (Hz) and the bits of a
    /// sample (0: a lossy codec, which has none).
    #[serde(default)]
    pub sample_rate: u32,
    #[serde(default)]
    pub sample_bits: u32,
}

/// What a piece of music is: its file's tags (ID3, Vorbis comments, MP4...),
/// a CD's text, or what an app says. Empty: not said. Made from a file's
/// tags by `matte_media::tags`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicTags {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub album: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub album_artist: String,
    /// Its place on the disc, and how many there are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_total: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc_total: Option<u32>,
    /// As written: "1973", "1973-03-01".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub date: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub composer: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub isrc: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub comment: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub lyrics: String,
    /// ReplayGain of the track and the album, as written ("-7.42 dB").
    #[serde(skip_serializing_if = "String::is_empty")]
    pub track_gain: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub album_gain: String,
    /// Every other tag, under the file's own names.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub other: Vec<(String, String)>,
}

impl MusicTags {
    /// The year of `date`, if it starts with one.
    pub fn year(&self) -> Option<&str> {
        self.date
            .get(..4)
            .filter(|y| y.bytes().all(|b| b.is_ascii_digit()))
    }
}

impl MediaInfo {
    pub fn frame_rate(&self) -> f64 {
        self.frame_rate_num as f64 / self.frame_rate_den.max(1) as f64
    }
}

/// Everything the player knows about what it plays and how: the player's
/// part of the information panel (the shell adds the display's).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlaybackStats {
    /// e.g. "Matroska / WebM".
    pub container: String,
    pub bitrate_kbps: Option<u32>,
    pub video: Option<VideoStats>,
    pub audio: Option<AudioStats>,
    pub audio_tracks: u32,
    pub subtitle_tracks: u32,
    /// What the clock follows: "sound" (the audio device) or "system".
    pub clock: String,
    /// Position of the clock, for a sanity check against the picture.
    pub position_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VideoStats {
    /// "hevc", "h264", ...
    pub codec: String,
    /// "Main 10", "High", ...
    pub profile: String,
    pub width: u32,
    pub height: u32,
    pub frame_rate: f64,
    /// As coded, e.g. "yuv420p10le", and its bit depth.
    pub pixel_format: String,
    pub bit_depth: u32,
    /// Colour: primaries ("bt2020"), transfer ("smpte2084"), range.
    pub primaries: String,
    pub transfer: String,
    pub range: String,
    pub bitrate_kbps: Option<u32>,
    /// Decoded by the GPU (VA-API) rather than the CPU.
    pub gpu: bool,
    /// The VA-API driver ("Intel iHD driver ..."), and the kernel driver of
    /// the GPU ("i915"), when the GPU decodes.
    pub gpu_driver: String,
    pub kernel_driver: String,
    /// Software decoder threads.
    pub threads: u32,
    /// Format of decoded frames as copied out of the GPU ("p010le"), or as
    /// the software decoder makes them.
    pub frame_format: String,
    /// The size frames are scaled to (the screen).
    pub output_width: u32,
    pub output_height: u32,
    pub frames_decoded: u64,
    /// Frames decoded and waiting for their time.
    pub frames_queued: u32,
    /// Frames decoded too late to be shown: skipped before conversion (the
    /// conversion couldn't keep up), so sound keeps being fed.
    #[serde(default)]
    pub frames_skipped: u64,
    /// How HDR frames are tone-mapped for the SDR screen ("Natural · PQ
    /// peak 1000 nits"); empty for SDR video.
    #[serde(default)]
    pub tone_mapping: String,
    /// Frames go to the screen on a display plane as decoded (no copy,
    /// scaled and converted by the display), not converted by the CPU.
    #[serde(default)]
    pub plane: bool,
    /// Why they don't, when the shell could show them so ("subtitles are
    /// drawn into the picture"); empty otherwise.
    #[serde(default)]
    pub plane_note: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioStats {
    pub codec: String,
    /// "DTS-HD MA", "LC", ...
    pub profile: String,
    pub channels: u32,
    /// "5.1(side)", "stereo", ...
    pub layout: String,
    pub sample_rate: u32,
    pub bitrate_kbps: Option<u32>,
    /// What reaches the device: decoded here to PCM with this many
    /// channels at this rate (passthrough isn't in this build).
    pub output_channels: u32,
    pub output_rate: u32,
    pub output_format: String,
    /// The ALSA device, e.g. "hw:0,3"; None without sound.
    pub device: Option<String>,
    /// Sound buffered in the device, and the device's lip-sync setting.
    pub device_delay_ms: u32,
    pub lipsync_ms: i32,
    /// Sound decoded and waiting.
    pub queued_ms: u32,
}
