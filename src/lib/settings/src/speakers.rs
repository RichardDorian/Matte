//! What an audio device is in the room (decision 0066): headphones, or
//! speakers in a layout (2.0 to 7.1), each where the viewer put it. Asked
//! once, by the setup a device gets the first time it is connected, and
//! changed later on the device's page in Settings > Sound. Until then, a
//! guess from what the device reports.

use matte_ipc::{AudioOutput, BtDeviceKind, OutputKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What opens a device's setup in Settings, before its id.
pub const SETUP_URI: &str = "settings:speakers/";

/// The URI of device `id`'s setup.
pub fn setup_uri(id: &str) -> String {
    format!("{SETUP_URI}{id}")
}

/// Headphones, or speakers in the room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpeakerKind {
    Speakers,
    Headphones,
}

impl SpeakerKind {
    pub const ALL: [SpeakerKind; 2] = [SpeakerKind::Speakers, SpeakerKind::Headphones];

    pub fn label(self) -> &'static str {
        match self {
            Self::Speakers => "Speakers",
            Self::Headphones => "Headphones",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Speakers => "A TV, a soundbar, a receiver with its speakers, a speaker.",
            Self::Headphones => "Headphones, earbuds or a headset.",
        }
    }
}

/// How many speakers, and which: front pair, then centre, subwoofer and
/// surrounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SpeakerLayout {
    #[serde(rename = "2.0")]
    Stereo,
    #[serde(rename = "2.1")]
    StereoSub,
    #[serde(rename = "5.1")]
    Surround51,
    #[serde(rename = "7.1")]
    Surround71,
}

impl SpeakerLayout {
    pub const ALL: [SpeakerLayout; 4] = [
        SpeakerLayout::Stereo,
        SpeakerLayout::StereoSub,
        SpeakerLayout::Surround51,
        SpeakerLayout::Surround71,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Stereo => "2.0",
            Self::StereoSub => "2.1",
            Self::Surround51 => "5.1",
            Self::Surround71 => "7.1",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Stereo => "Two speakers: a TV, a soundbar, a pair of speakers.",
            Self::StereoSub => "Two speakers and a subwoofer.",
            Self::Surround51 => "Front left, centre, front right, two surrounds and a subwoofer.",
            Self::Surround71 => "5.1, with two more speakers behind you.",
        }
    }

    /// Its speakers, front to back.
    pub fn speakers(self) -> &'static [Speaker] {
        use Speaker::*;
        match self {
            Self::Stereo => &[FrontLeft, FrontRight],
            Self::StereoSub => &[FrontLeft, FrontRight, Subwoofer],
            Self::Surround51 => &[
                FrontLeft,
                Centre,
                FrontRight,
                SurroundLeft,
                SurroundRight,
                Subwoofer,
            ],
            Self::Surround71 => &[
                FrontLeft,
                Centre,
                FrontRight,
                SurroundLeft,
                SurroundRight,
                BackLeft,
                BackRight,
                Subwoofer,
            ],
        }
    }

    /// The PCM channels it takes (the device's Channels setting): a 2.1
    /// system gets stereo and feeds its subwoofer itself.
    pub fn pcm_channels(self) -> u32 {
        match self {
            Self::Stereo | Self::StereoSub => 2,
            Self::Surround51 => 6,
            Self::Surround71 => 8,
        }
    }

    /// Channels of a stream that reaches each of its speakers: 2.1 needs
    /// the subwoofer's (LFE) channel, which a 5.1 stream has.
    pub fn stream_channels(self) -> u16 {
        match self {
            Self::Stereo => 2,
            Self::StereoSub | Self::Surround51 => 6,
            Self::Surround71 => 8,
        }
    }
}

/// One speaker of a layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Speaker {
    FrontLeft,
    FrontRight,
    Centre,
    Subwoofer,
    /// Beside the viewer (5.1's surrounds, 7.1's side pair).
    SurroundLeft,
    SurroundRight,
    /// 7.1's pair behind the viewer.
    BackLeft,
    BackRight,
}

impl Speaker {
    pub fn label(self) -> &'static str {
        match self {
            Self::FrontLeft => "Front left",
            Self::FrontRight => "Front right",
            Self::Centre => "Centre",
            Self::Subwoofer => "Subwoofer",
            Self::SurroundLeft => "Surround left",
            Self::SurroundRight => "Surround right",
            Self::BackLeft => "Back left",
            Self::BackRight => "Back right",
        }
    }

    /// Where the layout puts it.
    pub fn default_position(self) -> SpeakerPosition {
        match self {
            Self::FrontLeft => SpeakerPosition::LeftOfScreen,
            Self::FrontRight => SpeakerPosition::RightOfScreen,
            Self::Centre => SpeakerPosition::AtScreen,
            Self::Subwoofer => SpeakerPosition::Anywhere,
            Self::SurroundLeft => SpeakerPosition::OnYourLeft,
            Self::SurroundRight => SpeakerPosition::OnYourRight,
            Self::BackLeft => SpeakerPosition::BehindLeft,
            Self::BackRight => SpeakerPosition::BehindRight,
        }
    }

    /// Its channel in a WAV stream of `channels` channels (the order
    /// FFmpeg's default layouts have: FL FR FC LFE, then for 5.1 SL SR,
    /// for 7.1 BL BR SL SR).
    pub fn wav_channel(self, channels: u16) -> usize {
        match (self, channels) {
            (Self::FrontLeft, _) => 0,
            (Self::FrontRight, _) => 1,
            (Self::Centre, _) => 2,
            (Self::Subwoofer, _) => 3,
            (Self::BackLeft, _) => 4,
            (Self::BackRight, _) => 5,
            (Self::SurroundLeft, 8) => 6,
            (Self::SurroundRight, 8) => 7,
            (Self::SurroundLeft, _) => 4,
            (Self::SurroundRight, _) => 5,
        }
    }
}

/// Where a speaker is in the room, among a few places a remote can
/// choose from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SpeakerPosition {
    LeftOfScreen,
    RightOfScreen,
    /// Above or below the screen, or in it (a TV's own speakers).
    AtScreen,
    OnYourLeft,
    OnYourRight,
    BehindLeft,
    BehindRight,
    /// Anywhere: a subwoofer's place hardly matters.
    Anywhere,
}

impl SpeakerPosition {
    pub const ALL: [SpeakerPosition; 8] = [
        SpeakerPosition::LeftOfScreen,
        SpeakerPosition::AtScreen,
        SpeakerPosition::RightOfScreen,
        SpeakerPosition::OnYourLeft,
        SpeakerPosition::OnYourRight,
        SpeakerPosition::BehindLeft,
        SpeakerPosition::BehindRight,
        SpeakerPosition::Anywhere,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LeftOfScreen => "Left of the screen",
            Self::RightOfScreen => "Right of the screen",
            Self::AtScreen => "Above or below the screen",
            Self::OnYourLeft => "On your left",
            Self::OnYourRight => "On your right",
            Self::BehindLeft => "Behind you, on the left",
            Self::BehindRight => "Behind you, on the right",
            Self::Anywhere => "Anywhere in the room",
        }
    }
}

/// What a device is in the room: kept with its settings
/// (`AudioDevice::speakers`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Speakers {
    pub kind: SpeakerKind,
    /// Speakers only.
    pub layout: SpeakerLayout,
    /// Speakers the viewer put somewhere else than the layout's place.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub positions: BTreeMap<Speaker, SpeakerPosition>,
    /// The viewer said so (the device's setup, or its page); false: a
    /// guess from what the device reports.
    #[serde(skip_serializing_if = "is_false")]
    pub confirmed: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl Default for Speakers {
    fn default() -> Self {
        Self {
            kind: SpeakerKind::Speakers,
            layout: SpeakerLayout::Stereo,
            positions: BTreeMap::new(),
            confirmed: false,
        }
    }
}

impl Speakers {
    /// Where `speaker` is.
    pub fn position(&self, speaker: Speaker) -> SpeakerPosition {
        self.positions
            .get(&speaker)
            .copied()
            .unwrap_or(speaker.default_position())
    }

    /// Put `speaker` at `at`; its layout's place isn't written down.
    pub fn set_position(&mut self, speaker: Speaker, at: SpeakerPosition) {
        if at == speaker.default_position() {
            self.positions.remove(&speaker);
        } else {
            self.positions.insert(speaker, at);
        }
    }

    /// The speakers there are: none to place for headphones.
    pub fn speakers(&self) -> &'static [Speaker] {
        match self.kind {
            SpeakerKind::Headphones => &[],
            SpeakerKind::Speakers => self.layout.speakers(),
        }
    }

    /// "Headphones", "Speakers · 5.1".
    pub fn summary(&self) -> String {
        match self.kind {
            SpeakerKind::Headphones => "Headphones".into(),
            SpeakerKind::Speakers => format!("Speakers · {}", self.layout.label()),
        }
    }
}

/// Words in a device's name that say it is worn.
const WORN: [&str; 6] = [
    "headphone",
    "headset",
    "earphone",
    "earbud",
    "buds",
    "airpods",
];

/// The best guess for a device connected for the first time, from what it
/// reports: what Bluetooth calls it, the words in its name or its jack's,
/// then the speakers an HDMI sink declares (its ELD), else the channels it
/// takes.
pub fn guess(o: &AudioOutput, bt: Option<BtDeviceKind>) -> Speakers {
    let lower = format!("{} {}", o.id, o.name).to_lowercase();
    let worn = match bt {
        Some(BtDeviceKind::Headphones) => true,
        Some(BtDeviceKind::Speaker) => false,
        _ => WORN.iter().any(|w| lower.contains(w)),
    };
    if worn {
        return Speakers {
            kind: SpeakerKind::Headphones,
            ..Default::default()
        };
    }
    let layout = if o.kind == OutputKind::Hdmi && !o.details.speakers.is_empty() {
        layout_of(&o.details.speakers)
    } else {
        match o.device_max_channels {
            8.. => SpeakerLayout::Surround71,
            6 | 7 => SpeakerLayout::Surround51,
            _ => SpeakerLayout::Stereo,
        }
    };
    Speakers {
        layout,
        ..Default::default()
    }
}

/// The layout an ELD's speaker allocation ("FL/FR", "LFE", "FC", "RL/RR",
/// "RLC/RRC") describes, height speakers left out.
fn layout_of(allocation: &[String]) -> SpeakerLayout {
    let mut main = 0;
    let mut sub = false;
    for s in allocation {
        if s.starts_with("LFE") {
            sub = true;
        } else if !s.starts_with("Tp") {
            main += if s.contains('/') { 2 } else { 1 };
        }
    }
    match main {
        7.. => SpeakerLayout::Surround71,
        5 | 6 => SpeakerLayout::Surround51,
        _ if sub => SpeakerLayout::StereoSub,
        _ => SpeakerLayout::Stereo,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(id: &str, name: &str, kind: OutputKind, speakers: &[&str], max: u32) -> AudioOutput {
        AudioOutput {
            id: id.into(),
            name: name.into(),
            kind,
            connected: true,
            supported_passthrough: vec![],
            passthrough: vec![],
            max_pcm_channels: max,
            device_max_channels: max,
            delay_ms: 0,
            pcm: None,
            pcm_rates: vec![],
            pcm_bits: vec![],
            pcm_channels: vec![],
            pcm_rate: None,
            pcm_sample_bits: None,
            volume_percent: None,
            details: matte_ipc::AudioDetails {
                speakers: speakers.iter().map(|s| s.to_string()).collect(),
                ..Default::default()
            },
            codec: None,
            codecs: vec![],
        }
    }

    #[test]
    fn hdmi_layout_from_its_speakers() {
        let hdmi = |speakers: &[&str], max| {
            guess(
                &output("hdmi:1:TV", "TV", OutputKind::Hdmi, speakers, max),
                None,
            )
        };
        assert_eq!(hdmi(&["FL/FR"], 8).layout, SpeakerLayout::Stereo);
        assert_eq!(hdmi(&["FL/FR", "LFE"], 8).layout, SpeakerLayout::StereoSub);
        assert_eq!(
            hdmi(&["FL/FR", "LFE", "FC", "RL/RR"], 8).layout,
            SpeakerLayout::Surround51
        );
        assert_eq!(
            hdmi(&["FL/FR", "LFE", "FC", "RL/RR", "RLC/RRC"], 8).layout,
            SpeakerLayout::Surround71
        );
        // Height speakers don't make 5.1 into 7.1.
        assert_eq!(
            hdmi(&["FL/FR", "LFE", "FC", "RL/RR", "TpFL/TpFR"], 8).layout,
            SpeakerLayout::Surround51
        );
        // Nothing declared: the channels it takes.
        assert_eq!(hdmi(&[], 6).layout, SpeakerLayout::Surround51);
        assert_eq!(hdmi(&["FL/FR"], 8).kind, SpeakerKind::Speakers);
    }

    #[test]
    fn worn_devices_are_headphones() {
        let g = |id: &str, name: &str, kind, bt| guess(&output(id, name, kind, &[], 2), bt).kind;
        use SpeakerKind::*;
        assert_eq!(
            g(
                "analog:PCH:Headphone",
                "Headphones",
                OutputKind::Analog,
                None
            ),
            Headphones
        );
        assert_eq!(
            g("analog:PCH:Speaker", "Speakers", OutputKind::Analog, None),
            Speakers
        );
        assert_eq!(
            g("usb:1:Arctis", "SteelSeries Headset", OutputKind::Usb, None),
            Headphones
        );
        assert_eq!(
            g("usb:2:DAC", "USB Audio DAC", OutputKind::Usb, None),
            Speakers
        );
        assert_eq!(
            g(
                "bt:1:WH-1000XM5",
                "WH-1000XM5",
                OutputKind::Bluetooth,
                Some(BtDeviceKind::Headphones)
            ),
            Headphones
        );
        assert_eq!(
            g(
                "bt:2:JBL Flip",
                "JBL Flip",
                OutputKind::Bluetooth,
                Some(BtDeviceKind::Speaker)
            ),
            Speakers
        );
        assert_eq!(
            g(
                "bt:3:Galaxy Buds",
                "Galaxy Buds",
                OutputKind::Bluetooth,
                Some(BtDeviceKind::Other)
            ),
            Headphones
        );
    }

    #[test]
    fn positions_store_only_what_moved() {
        let mut s = Speakers {
            layout: SpeakerLayout::Surround51,
            ..Default::default()
        };
        s.set_position(Speaker::SurroundLeft, SpeakerPosition::BehindLeft);
        s.set_position(Speaker::FrontLeft, SpeakerPosition::LeftOfScreen);
        assert_eq!(s.positions.len(), 1);
        assert_eq!(
            s.position(Speaker::SurroundLeft),
            SpeakerPosition::BehindLeft
        );
        assert_eq!(s.position(Speaker::Centre), SpeakerPosition::AtScreen);
        let text = toml::to_string(&s).unwrap();
        assert!(text.contains("layout = \"5.1\""), "{text}");
        assert!(text.contains("surround-left = \"behind-left\""), "{text}");
        assert_eq!(toml::from_str::<Speakers>(&text).unwrap(), s);
    }

    #[test]
    fn test_channels_reach_each_speaker() {
        for layout in SpeakerLayout::ALL {
            let n = layout.stream_channels();
            let mut seen: Vec<usize> = layout.speakers().iter().map(|s| s.wav_channel(n)).collect();
            assert!(seen.iter().all(|&c| c < n as usize), "{layout:?}");
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len(), layout.speakers().len(), "{layout:?}");
        }
    }
}
