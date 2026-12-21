//! Audio outputs and the passthrough decision.
//!
//! The kernel exposes the ELD (EDID-Like Data: what the TV or AV receiver can
//! decode) for every HDMI audio pin under `/proc/asound/cardN/eld#C.P`, USB
//! audio devices (headsets, DACs) as cards with a `usbid`, and analog
//! outputs (headphone jack, speakers, line out) through the card's jack
//! controls, see [`analog_outputs`]. We read them,
//! intersect with `policy/audio-formats.toml` and the device's own settings
//! (`matte_settings::AudioDevice`), and decide per stream whether to pass the
//! bitstream through or decode to PCM.

use matte_policy::AudioPolicy;
use matte_settings::{AudioDevice, SurroundMode};

pub mod ctl;
mod analog;
mod codec;
mod hdmi;
mod usb;

pub use analog::{analog_caps, analog_from_controls, analog_outputs, unmute_analog, AnalogOutput};
pub use codec::parse_hda_codec;
pub use hdmi::{connected_hdmi_pcms, hdmi_pins, parse_eld, HdmiPin};
pub use usb::{parse_usb_stream, usb_outputs, UsbOutput};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SinkCaps {
    pub monitor_present: bool,
    pub monitor_name: String,
    /// EDID manufacturer and product codes: with the name, who this sink is.
    pub manufacturer: u32,
    pub product: u32,
    pub pcm_max_channels: u32,
    pub pcm_rates: Vec<u32>,
    /// Bitstream formats, using policy names (ac3, eac3, dts, truehd, dtshd-ma).
    pub bitstreams: Vec<String>,
    /// Everything the device lists, for diagnostics: each format with its
    /// channels, rates and sample sizes.
    pub formats: Vec<FormatCaps>,
    /// Speakers the sink declares ("FL/FR", "LFE", "FC").
    pub speakers: Vec<String>,
    /// "HDMI" or "DisplayPort" for an ELD; "USB", "Analog" otherwise.
    pub connection: String,
    /// Audio latency the sink reports (ELD), in milliseconds.
    pub latency_ms: Option<u32>,
    /// PCM sample formats the device takes ("S16_LE", "S24_3LE").
    pub sample_formats: Vec<String>,
    /// The sound card ("HDA Intel PCH") and the chip on it, if known
    /// ("Realtek ALC269VC", "USB 0bda:4014").
    pub card: String,
    pub chip: Option<String>,
}

/// One format a device takes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FormatCaps {
    pub name: String,
    pub channels: u32,
    pub rates: Vec<u32>,
    pub bits: Vec<u32>,
    pub max_kbps: Option<u32>,
}


/// Formats that can be passed through: listed in policy AND advertised.
pub fn passthrough_formats(policy: &AudioPolicy, caps: &SinkCaps) -> Vec<String> {
    policy
        .passthrough
        .iter()
        .filter(|f| caps.bitstreams.contains(f))
        .cloned()
        .collect()
}

/// Formats that will be passed through to this device: the ones it can
/// take, minus those its settings turn off; none unless Surround is Auto.
pub fn enabled_passthrough(
    policy: &AudioPolicy,
    caps: &SinkCaps,
    dev: &AudioDevice,
) -> Vec<String> {
    if dev.surround != SurroundMode::Auto {
        return vec![];
    }
    passthrough_formats(policy, caps)
        .into_iter()
        .filter(|f| !dev.passthrough_off.contains(f))
        .collect()
}

/// Most PCM channels this device gets: what it and the policy take, 2 for
/// Stereo, else its Channels setting if it takes that many.
pub fn max_channels(policy: &AudioPolicy, caps: &SinkCaps, dev: &AudioDevice) -> u32 {
    let max = policy.max_pcm_channels.min(caps.pcm_max_channels.max(2));
    if dev.surround == SurroundMode::Stereo {
        2
    } else if pcm_channel_choices(policy, caps).contains(&dev.pcm_channels) {
        dev.pcm_channels
    } else {
        max
    }
}

/// The device's PCM format: its LPCM entry (Bluetooth lists its codec).
fn pcm_format(caps: &SinkCaps) -> Option<&FormatCaps> {
    caps.formats
        .iter()
        .find(|f| f.name == "LPCM")
        .or(caps.formats.first())
}

/// Sample rates the device can be set to: the ones it takes that the
/// policy allows (all the policy's when it doesn't say).
pub fn pcm_rate_choices(policy: &AudioPolicy, caps: &SinkCaps) -> Vec<u32> {
    let takes = pcm_format(caps)
        .map(|f| f.rates.as_slice())
        .filter(|r| !r.is_empty())
        .unwrap_or(&caps.pcm_rates);
    policy
        .pcm_rates
        .iter()
        .copied()
        .filter(|r| takes.is_empty() || takes.contains(r))
        .collect()
}

/// Sample sizes the device can be set to: 16, 24 and 32 bits where it
/// takes them; 16 and 24 when it doesn't say (24 is converted for a
/// device that turns out not to take it).
pub fn pcm_bit_choices(caps: &SinkCaps) -> Vec<u32> {
    let takes = pcm_format(caps).map(|f| f.bits.as_slice()).unwrap_or(&[]);
    if takes.is_empty() {
        return vec![16, 24];
    }
    [16, 24, 32]
        .into_iter()
        .filter(|b| takes.contains(b))
        .collect()
}

/// Channel counts the device can be set to: stereo, 5.1 and 7.1 as far as
/// it and the policy go.
pub fn pcm_channel_choices(policy: &AudioPolicy, caps: &SinkCaps) -> Vec<u32> {
    let max = policy.max_pcm_channels.min(caps.pcm_max_channels.max(2));
    [2, 6, 8].into_iter().filter(|&c| c <= max).collect()
}

/// The sample rate the device's settings fix, if it takes it.
pub fn fixed_rate(policy: &AudioPolicy, caps: &SinkCaps, dev: &AudioDevice) -> Option<u32> {
    (dev.pcm_rate != 0 && pcm_rate_choices(policy, caps).contains(&dev.pcm_rate))
        .then_some(dev.pcm_rate)
}

/// The sample size the device's settings fix, if it takes it.
pub fn fixed_bits(caps: &SinkCaps, dev: &AudioDevice) -> Option<u32> {
    (dev.pcm_bits != 0 && pcm_bit_choices(caps).contains(&dev.pcm_bits)).then_some(dev.pcm_bits)
}

#[derive(Debug, Clone, PartialEq)]
pub enum AudioPath {
    /// Send the compressed stream untouched (IEC 61937).
    Passthrough,
    /// Decode and send PCM with this many channels at this rate.
    Pcm { channels: u32, rate: u32 },
}

/// Map an FFmpeg codec name to our policy format name.
pub fn codec_format(codec: &str) -> Option<&'static str> {
    match codec {
        "ac3" => Some("ac3"),
        "eac3" => Some("eac3"),
        "dts" => Some("dts"),
        "truehd" | "mlp" => Some("truehd"),
        "dtshd" | "dts-hd" => Some("dtshd-ma"),
        _ => None,
    }
}

/// Decide how to output one audio stream on a device with these settings.
pub fn decide(
    policy: &AudioPolicy,
    caps: &SinkCaps,
    dev: &AudioDevice,
    codec: &str,
    channels: u32,
    rate: u32,
) -> AudioPath {
    if let Some(fmt) = codec_format(codec) {
        if enabled_passthrough(policy, caps, dev)
            .iter()
            .any(|f| f == fmt)
        {
            return AudioPath::Passthrough;
        }
    }
    let max = max_channels(policy, caps, dev);
    let rate_ok = policy.pcm_rates.contains(&rate)
        && (caps.pcm_rates.is_empty() || caps.pcm_rates.contains(&rate));
    let rate = fixed_rate(policy, caps, dev).unwrap_or(if rate_ok { rate } else { 48000 });
    AudioPath::Pcm {
        channels: channels.clamp(1, max),
        rate,
    }
}

#[cfg(test)]
mod tests;
