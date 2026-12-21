//! Card names and HD-Audio codec files from /proc/asound, which the HDMI
//! and analog outputs both read.

use std::path::{Path, PathBuf};


/// Short card names from /proc/asound/cards: " 1 [Dock ]: USB-Audio - WD15 Dock".
pub(crate) fn card_names(proc_asound: &Path) -> std::collections::HashMap<u32, String> {
    let text = std::fs::read_to_string(proc_asound.join("cards")).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let (n, rest) = l.trim_start().split_once(' ')?;
            let name = rest.split_once("]: ")?.1.split_once(" - ")?.1;
            Some((n.parse().ok()?, name.trim().to_string()))
        })
        .collect()
}


/// An HD-Audio codec's name and the rates and sample sizes of its first
/// audio output, from /proc/asound/cardN/codec#M.
pub fn parse_hda_codec(text: &str) -> (Option<String>, Vec<u32>, Vec<u32>) {
    let name = text
        .lines()
        .find_map(|l| l.strip_prefix("Codec:"))
        .map(|n| n.trim().to_string());
    let mut in_output = false;
    let (mut rates, mut bits) = (Vec::new(), Vec::new());
    for line in text.lines() {
        if line.starts_with("Node ") {
            if !rates.is_empty() {
                break;
            }
            in_output = line.contains("Audio Output");
        } else if in_output {
            let l = line.trim();
            if let Some(v) = l.strip_prefix("rates ") {
                rates = v
                    .split(':')
                    .nth(1)
                    .unwrap_or("")
                    .split_whitespace()
                    .filter_map(|r| r.parse().ok())
                    .collect();
            } else if let Some(v) = l.strip_prefix("bits ") {
                bits = v
                    .split(':')
                    .nth(1)
                    .unwrap_or("")
                    .split_whitespace()
                    .filter_map(|r| r.parse().ok())
                    .collect();
            }
        }
    }
    (name, rates, bits)
}


/// The codec chip `codec` of `card` ("Intel Kabylake HDMI").
/// A parsed codec file: name, output rates, sample sizes.
type CodecInfo = (Option<String>, Vec<u32>, Vec<u32>);

/// Codec files are large (every widget of the chip) and only change when
/// cards come and go, while audiod looks at every jack or ELD change: each
/// is parsed once per card set (the text of /proc/asound/cards).
static CODECS: std::sync::Mutex<Option<(String, std::collections::HashMap<PathBuf, CodecInfo>)>> =
    std::sync::Mutex::new(None);

pub(crate) fn codec_info(proc_asound: &Path, path: &Path) -> Option<CodecInfo> {
    let cards = std::fs::read_to_string(proc_asound.join("cards")).unwrap_or_default();
    let mut cache = CODECS.lock().unwrap();
    if cache.as_ref().is_none_or(|(c, _)| *c != cards) {
        *cache = Some((cards, Default::default()));
    }
    let map = &mut cache.as_mut()?.1;
    if let Some(i) = map.get(path) {
        return Some(i.clone());
    }
    let info = parse_hda_codec(&std::fs::read_to_string(path).ok()?);
    map.insert(path.to_path_buf(), info.clone());
    Some(info)
}

pub(crate) fn codec_name(proc_asound: &Path, card: u32, codec: &str) -> Option<String> {
    codec_info(
        proc_asound,
        &proc_asound.join(format!("card{card}/codec#{codec}")),
    )?
    .0
}
