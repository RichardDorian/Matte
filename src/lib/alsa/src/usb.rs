//! USB audio cards (headsets, DACs, docks) and their playback streams.

use crate::codec::card_names;
use crate::{FormatCaps, SinkCaps};
use std::path::Path;


/// A USB audio device that can play sound.
#[derive(Debug, Clone, PartialEq)]
pub struct UsbOutput {
    pub card: u32,
    /// "vendor:product" in hex.
    pub usb_id: String,
    pub name: String,
    pub caps: SinkCaps,
}

impl UsbOutput {
    pub fn device_id(&self) -> String {
        format!("usb:{}:{}", self.usb_id, self.name)
    }
}


/// The playback side of a USB audio card's `stream0`: channels and rates.
pub fn parse_usb_stream(text: &str) -> Option<SinkCaps> {
    let playback = text.split("\nPlayback:").nth(1)?;
    let playback = playback.split("\nCapture:").next().unwrap_or(playback);
    let mut caps = SinkCaps {
        monitor_present: true,
        connection: "USB".into(),
        ..Default::default()
    };
    for line in playback.lines().map(str::trim) {
        if let Some(v) = line.strip_prefix("Format:") {
            let f = v.trim().to_string();
            if !caps.sample_formats.contains(&f) {
                caps.sample_formats.push(f);
            }
        } else if let Some(v) = line.strip_prefix("Channels:") {
            caps.pcm_max_channels = caps.pcm_max_channels.max(v.trim().parse().unwrap_or(0));
        } else if let Some(v) = line.strip_prefix("Rates:") {
            for r in v.split(',').filter_map(|r| r.trim().parse().ok()) {
                if !caps.pcm_rates.contains(&r) {
                    caps.pcm_rates.push(r);
                }
            }
        }
    }
    caps.pcm_rates.sort_unstable();
    let mut bits: Vec<u32> = caps
        .sample_formats
        .iter()
        .filter_map(|f| sample_bits(f))
        .collect();
    bits.sort_unstable();
    bits.dedup();
    caps.formats = vec![FormatCaps {
        name: "LPCM".into(),
        channels: caps.pcm_max_channels,
        rates: caps.pcm_rates.clone(),
        bits,
        max_kbps: None,
    }];
    (caps.pcm_max_channels > 0).then_some(caps)
}

/// Bits of an ALSA sample format: "S24_3LE" → 24.
fn sample_bits(format: &str) -> Option<u32> {
    let digits: String = format
        .trim_start_matches(['S', 'U'])
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}


/// Find every USB audio device with a playback stream.
pub fn usb_outputs(proc_asound: &Path) -> Vec<UsbOutput> {
    let names = card_names(proc_asound);
    let mut out = Vec::new();
    let Ok(cards) = std::fs::read_dir(proc_asound) else {
        return out;
    };
    for card in cards.flatten() {
        let name = card.file_name().to_string_lossy().into_owned();
        let Some(n) = name.strip_prefix("card").and_then(|n| n.parse().ok()) else {
            continue;
        };
        let Ok(usb_id) = std::fs::read_to_string(card.path().join("usbid")) else {
            continue;
        };
        let Some(mut caps) = std::fs::read_to_string(card.path().join("stream0"))
            .ok()
            .and_then(|t| parse_usb_stream(&t))
        else {
            continue;
        };
        let name = names.get(&n).cloned().unwrap_or_else(|| "USB audio".into());
        let usb_id = usb_id.trim().to_string();
        caps.card = name.clone();
        caps.chip = Some(format!("USB {usb_id}"));
        out.push(UsbOutput {
            card: n,
            usb_id,
            name,
            caps,
        });
    }
    out.sort_by_key(|o| o.card);
    out
}
