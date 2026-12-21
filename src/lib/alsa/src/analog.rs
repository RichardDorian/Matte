//! Analog outputs of HD-Audio cards (headphone jack, speakers, line out),
//! found through the card's jack controls, and what they take.

use crate::codec::{card_names, codec_info};
use crate::{ctl, FormatCaps, SinkCaps};
use std::path::{Path, PathBuf};


/// An analog output of an HD-Audio card: the headphone jack, the built-in
/// speakers, a line out.
#[derive(Debug, Clone, PartialEq)]
pub struct AnalogOutput {
    pub card: u32,
    /// The card's short id (/proc/asound/cardN/id, e.g. "PCH").
    pub card_id: String,
    /// The jack, as the kernel names it without " Jack" ("Headphone",
    /// "Speaker", "Line Out", "Headphone Front"); empty for a card without
    /// jack sensing.
    pub jack: String,
    pub name: String,
    /// Something is plugged in (speakers: no headphones are, since the
    /// codec mutes the speakers while they are).
    pub connected: bool,
}

impl AnalogOutput {
    /// Every headset in the same jack shares one identity: a jack can't
    /// tell them apart.
    pub fn device_id(&self) -> String {
        format!(
            "analog:{}:{}",
            self.card_id,
            if self.jack.is_empty() {
                "out"
            } else {
                &self.jack
            }
        )
    }
}

/// Mixer controls that carry analog playback (the HDMI codec on the same
/// card has none of these).
const ANALOG_MIXER: &[&str] = &[
    "Master",
    "Headphone",
    "Speaker",
    "Line Out",
    "Front",
    "Bass Speaker",
    "PCM",
];

fn is_output_jack(name: &str) -> bool {
    name.ends_with(" Jack")
        && !name.contains("HDMI")
        && !name.contains("DP")
        && !name.contains("Mic")
        && (name.contains("Headphone") || name.contains("Speaker") || name.contains("Line Out"))
}

/// What the user calls a jack.
fn jack_label(jack: &str) -> String {
    match jack {
        "Headphone" => "Headphones".into(),
        "Headphone Front" | "Front Headphone" => "Front headphones".into(),
        "Speaker" => "Speakers".into(),
        "Line Out" => "Line out".into(),
        "Line Out Front" | "Front Line Out" => "Front line out".into(),
        "Dock Headphone" => "Dock headphones".into(),
        other => other.to_string(),
    }
}

/// Analog outputs from a card's controls: (name, iface, value of a jack
/// control). Pure, so it can be tested without hardware.
pub fn analog_from_controls(
    card: u32,
    card_id: &str,
    controls: &[(String, i32, bool)],
) -> Vec<AnalogOutput> {
    let has_analog = controls.iter().any(|(n, iface, _)| {
        *iface == ctl::IFACE_MIXER
            && ANALOG_MIXER
                .iter()
                .any(|m| n.starts_with(&format!("{m} Playback")))
    });
    if !has_analog {
        return vec![];
    }
    let jacks: Vec<(&str, bool, bool)> = controls
        .iter()
        .filter(|(n, iface, _)| *iface == ctl::IFACE_CARD && is_output_jack(n))
        .map(|(n, _, v)| {
            let base = n.trim_end_matches(" Jack");
            match base.strip_suffix(" Phantom") {
                Some(b) => (b, true, *v),
                None => (base, false, *v),
            }
        })
        .collect();
    if jacks.is_empty() {
        // No jack sensing (desktop line out, QEMU): one output, always there.
        return vec![AnalogOutput {
            card,
            card_id: card_id.into(),
            jack: String::new(),
            name: "Analog output".into(),
            connected: true,
        }];
    }
    // The codec mutes fixed outputs (speakers) while a jack is in use.
    let plugged = jacks.iter().any(|(_, phantom, on)| !phantom && *on);
    jacks
        .iter()
        .map(|&(jack, phantom, on)| AnalogOutput {
            card,
            card_id: card_id.into(),
            jack: jack.into(),
            name: jack_label(jack),
            connected: if phantom { !plugged } else { on },
        })
        .collect()
}

/// Analog outputs of every card that isn't USB (HD-Audio laptops, desktops).
pub fn analog_outputs(proc_asound: &Path) -> Vec<AnalogOutput> {
    let mut out = Vec::new();
    let Ok(cards) = std::fs::read_dir(proc_asound) else {
        return out;
    };
    let mut cards: Vec<(u32, PathBuf)> = cards
        .flatten()
        .filter_map(|c| {
            Some((
                c.file_name().to_str()?.strip_prefix("card")?.parse().ok()?,
                c.path(),
            ))
        })
        .collect();
    cards.sort();
    for (n, path) in cards {
        if path.join("usbid").exists() {
            continue;
        }
        let card_id = std::fs::read_to_string(path.join("id"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| format!("card{n}"));
        let Ok(c) = ctl::Ctl::open(n) else { continue };
        let Ok(elems) = c.list() else { continue };
        let controls: Vec<(String, i32, bool)> = elems
            .iter()
            .map(|e| {
                let on = e.iface == ctl::IFACE_CARD
                    && is_output_jack(&e.name)
                    && c.read(e.numid, 1)
                        .ok()
                        .and_then(|v| v.first().copied())
                        .unwrap_or(0)
                        != 0;
                (e.name.clone(), e.iface, on)
            })
            .collect();
        out.extend(analog_from_controls(n, &card_id, &controls));
    }
    out
}

/// Unmute a card's analog playback controls and set their volumes to full
/// level: 0 dB, or the top of the range for a control with no dB scale.
/// The kernel starts HD-Audio outputs muted at 0 (there is no alsactl
/// restoring levels), and the volume the user sets is applied in software
/// on top (decision 0015), so the hardware is a fixed gain that must not
/// attenuate. Steps above 0 dB are left out: they would clip.
pub fn unmute_analog(card: u32) -> std::io::Result<Vec<String>> {
    let c = ctl::Ctl::open(card)?;
    let mut set = Vec::new();
    for e in c.list()? {
        if e.iface != ctl::IFACE_MIXER
            || !ANALOG_MIXER
                .iter()
                .any(|m| e.name.starts_with(&format!("{m} Playback")))
        {
            continue;
        }
        let info = c.info(e.numid)?;
        let value = match (
            info.kind,
            e.name.ends_with(" Switch"),
            e.name.ends_with(" Volume"),
        ) {
            (ctl::TYPE_BOOLEAN, true, _) => 1,
            (ctl::TYPE_INTEGER, _, true) => c
                .tlv(e.numid)
                .ok()
                .and_then(|tlv| ctl::zero_db_value(&tlv, info.min, info.max))
                .unwrap_or(info.max),
            _ => continue,
        };
        c.write(e.numid, &vec![value; info.count as usize])?;
        set.push(format!("{}={value}", e.name));
    }
    Ok(set)
}


/// What an analog output of `card` takes: stereo, at the rates and sample
/// sizes of the card's analog codec (the first one not driving HDMI).
pub fn analog_caps(proc_asound: &Path, card: u32) -> SinkCaps {
    let mut caps = SinkCaps {
        monitor_present: true,
        pcm_max_channels: 2,
        connection: "Analog".into(),
        card: card_names(proc_asound).remove(&card).unwrap_or_default(),
        ..Default::default()
    };
    let mut codecs: Vec<PathBuf> = std::fs::read_dir(proc_asound.join(format!("card{card}")))
        .map(|d| {
            d.flatten()
                .map(|f| f.path())
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("codec#"))
                })
                .collect()
        })
        .unwrap_or_default();
    codecs.sort();
    for path in codecs {
        let Some((name, rates, bits)) = codec_info(proc_asound, &path) else {
            continue;
        };
        if name.as_deref().is_some_and(|n| n.contains("HDMI")) {
            continue;
        }
        caps.chip = name;
        caps.pcm_rates = rates.clone();
        caps.formats = vec![FormatCaps {
            name: "LPCM".into(),
            channels: 2,
            rates,
            bits,
            max_kbps: None,
        }];
        break;
    }
    caps
}
