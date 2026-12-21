//! The rows of every page, and what activating one does.

mod activate;
mod devices;
mod diagnostics;
mod display;
mod input;
mod location;
mod network;
mod setup;
mod sound;
mod system;

use super::*;
use matte_app::TextLayout;
use matte_settings::{batteries, zones};

/// Titles in English, translated where shown ([`category_title`]).
pub(super) const CATEGORIES: [(&str, &str); CAT_COUNT] = [
    (tr_noop!("Network & internet"), "wifi"),
    (tr_noop!("Display"), "monitor"),
    (tr_noop!("Sound"), "volume"),
    (tr_noop!("Remotes & devices"), "remote"),
    (tr_noop!("Accessibility"), "accessibility"),
    (tr_noop!("Apps"), "grid"),
    (tr_noop!("Storage"), "storage"),
    (tr_noop!("System"), "info"),
];

/// Category `cat`'s title, in the viewer's language.
pub(super) fn category_title(cat: usize) -> String {
    matte_i18n::translate("", CATEGORIES[cat].0, &[])
}

/// What OK on a settings row does.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum RowId {
    Info,
    /// Opens the Choice screen for this setting.
    Choice(ChoiceKind),
    ReduceMotion,
    /// What music is, and its lyrics, looked up on the internet or not.
    MusicLookup,
    LyricsLookup,
    ShowUiFps,
    ShowSystemStats,
    ShowErrorDetails,
    /// The Wi-Fi switch.
    WifiEnabled,
    /// The Bluetooth switch.
    BtEnabled,
    TakeOverInput,
    /// Display: refresh rate multiples over the video's own (decision 0004).
    PreferRefreshMultiples,
    FollowTvStandby,
    /// Opens Display > Advanced.
    DisplayAdvanced,
    /// Whether the box updates on its own (decision 0054).
    AutomaticUpdates,
    /// Use this keyboard layout, the one of the language chosen.
    KeyboardForLanguage(KeyboardLayout),
    /// A codec (FFmpeg's name) the CPU may decode, or not, while software
    /// video decoding is Partially allowed (decision 0063).
    SoftwareCodec(String),
    Resolution,
    RefreshRate,
    /// Opens this device's settings page.
    AudioDevice(String),
    DevicePassthrough(String),
    DeviceForget,
    /// Disables the open audio device, or uses it again.
    DeviceEnabled,
    /// Sound: opens Disabled devices.
    DisabledDevices,
    /// The open audio device's name: opens the keyboard.
    DeviceRename,
    WifiNetwork(String),
    WifiScan,
    /// A saved VPN (its id): opens its page.
    Vpn(String),
    /// Opens Add a VPN.
    VpnAdd,
    /// On it: one of the ways to add one.
    VpnOpen(vpn::VpnPage),
    /// Uses this VPN, or stops using it.
    VpnSwitch(String),
    /// Uses it each time the box starts, or not.
    VpnAtStartup(String),
    /// A configuration on a USB drive: reads it.
    VpnFile(std::path::PathBuf),
    /// A field to type.
    VpnField(vpn::Field),
    /// The fields are typed: shows what they do.
    VpnTyped,
    /// Its kill switch, on or off.
    VpnKillSwitch(String),
    /// On a saved one's page: opens its fields.
    VpnEdit(String),
    /// On them: no preshared key any more, or the one it has after all.
    VpnDropPreshared,
    /// Saves what was changed.
    VpnSaveEdit(String),
    /// Saves the one shown.
    VpnSave {
        connect: bool,
    },
    /// One of Tailscale's own rows.
    Tailscale(crate::tailscale::TailscaleAction),
    /// A paired Bluetooth device (its address): opens its page.
    BtDevice(String),
    /// On the open device's page.
    BtAutoConnect,
    /// One of its profiles, on or off.
    BtProfile(BtProfile),
    BtConnect,
    BtDisconnect,
    BtForget,
    /// Opens Pair a new device.
    BtPairPage,
    /// A device found by the scan: pairs it.
    BtPair(String),
    BtScan,
    RestartService(String),
    /// The debug bridge's switch (decision 0065).
    DebugBridge,
    /// A computer allowed always (its fingerprint): OK forgets it.
    BridgeForget(String),
    /// Look for an update now.
    UpdateCheck,
    /// Restart into the update that is ready.
    UpdateRestart,
    Restart,
    Poweroff,
    /// Opens a page of System.
    System(SystemPage),
    /// A name for the box (`None`: one to type): uses it.
    DeviceName(Option<String>),
    /// A language, the index of `language_choices`: uses it (setup's
    /// Language step).
    Language(usize),
    /// A country (its ISO 3166 code): where the box is.
    Country(String),
    /// A time zone (`None`: UTC): uses it.
    Zone(Option<String>),
    /// On it: the time server to type.
    TimeServer,
    /// Under a link (its interface name): its DNS servers to type.
    Dns(String),
    /// An app in Settings > Apps (its id): opens its page.
    App(String),
    /// On an app's page: empties its cache.
    AppClearCache,
    /// On an app's page: empties its local storage (a second OK does).
    AppClearLocal,
    /// On a sandboxed app's page: back to the version before.
    AppRollBack,
    /// On a sandboxed app's page: uninstalls it, with its data (a second
    /// OK does; decision 0060).
    AppUninstall,
    /// Setup's Continue: the next step (decision 0045).
    SetupNext,
}

/// A Bluetooth device's icon, by what it is.
fn bt_device_icon(d: &BtDevice, ui: &SettingsWindow) -> SharedString {
    icon(
        match d.kind {
            BtDeviceKind::Controller => "gamepad",
            BtDeviceKind::Headphones => "headphones",
            BtDeviceKind::Speaker => "volume",
            BtDeviceKind::Keyboard => "keyboard",
            BtDeviceKind::Mouse => "mouse",
            BtDeviceKind::Remote => "remote",
            _ => "bluetooth",
        },
        ui,
    )
}

/// What a Bluetooth codec is, for the Codec choice.
pub(super) fn codec_description(codec: &str) -> String {
    match codec.to_ascii_lowercase().as_str() {
        "sbc" => tr!("Every device takes it. Most delay, lowest quality."),
        "aac" => tr!("Apple's headphones and many others. Better than SBC at the same rate."),
        "aptx" => tr!("Qualcomm-based headphones. Close to CD quality, less delay than SBC."),
        "aptx-hd" => tr!("aptX at 24 bits, for headphones that take it."),
        "ldac" => tr!("Sony's, up to 990 kbps."),
        "faststream" => tr!("Low delay (some gaming headsets), about SBC's quality."),
        "opus" => tr!("Opus, for the few devices that take it."),
        _ => tr!("A codec this device and the box both take."),
    }
}

pub(super) fn surround_description(m: SurroundMode) -> String {
    match m {
        SurroundMode::Auto => tr!("Passes through what it decodes."),
        SurroundMode::Pcm => {
            tr!("Decodes everything here and sends multichannel PCM. Never a bitstream.")
        }
        SurroundMode::Stereo => tr!("Decodes everything to two channels."),
    }
}

/// The update channels, in the Choice screen's order (decision 0054).
pub(super) const UPDATE_CHANNELS: [matte_api::update::Channel; 3] = [
    matte_api::update::Channel::Stable,
    matte_api::update::Channel::Beta,
    matte_api::update::Channel::Nightly,
];

pub(super) fn update_channel_label(c: matte_api::update::Channel) -> String {
    use matte_api::update::Channel;
    match c {
        Channel::Stable => tr!("Stable"),
        Channel::Beta => tr!("Beta"),
        Channel::Nightly => tr!("Nightly"),
    }
}

pub(super) fn update_channel_description(c: matte_api::update::Channel) -> String {
    use matte_api::update::Channel;
    match c {
        Channel::Stable => tr!("Tested releases."),
        Channel::Beta => tr!("Release candidates, a few weeks early."),
        Channel::Nightly => tr!("Built every night. May break."),
    }
}

/// What a software video decoding mode does; `no_software`: the codecs
/// Partially allowed keeps from the CPU.
pub(super) fn software_decoding_description(m: SoftwareDecoding, no_software: &[String]) -> String {
    match m {
        SoftwareDecoding::Allowed => {
            tr!("The processor decodes what the hardware can't. It may stutter.")
        }
        SoftwareDecoding::Partial if no_software.is_empty() => {
            tr!("The processor decodes what the hardware can't.")
        }
        SoftwareDecoding::Partial => {
            let labels: Vec<String> = no_software
                .iter()
                .map(|c| matte_policy::codec_label(c))
                .collect();
            tr!("Not {}: too much for the processor.", and_list(&labels))
        }
        SoftwareDecoding::Disallowed => tr!("Only video the hardware decodes plays."),
    }
}

/// "A", "A and B", "A, B and C".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => tr!("{} and {}", rest.join(", "), last),
    }
}

/// The board's video decoder policy (video-decoders.toml); None if it
/// can't be read.
fn video_decoder_policy() -> Option<matte_policy::VideoDecoderPolicy> {
    matte_policy::VideoDecoderPolicy::load()
        .map_err(|e| log::warn!("video decoders: {e}"))
        .ok()
}

impl Settings {
    /// The codecs the CPU doesn't decode while software video decoding is
    /// Partially allowed (decision 0063), and whether the board lets the
    /// viewer change them.
    pub(super) fn no_software(&self) -> (Vec<String>, bool) {
        let s = self.store.get();
        match video_decoder_policy() {
            Some(p) => (
                p.no_software_in_effect(s.no_software_codecs.as_deref())
                    .to_vec(),
                p.viewer_sets_no_software,
            ),
            None => (Vec::new(), false),
        }
    }
}

pub(super) fn tone_mapping_description(t: ToneMapping) -> String {
    match t {
        ToneMapping::Natural => tr!("As mastered, highlights rolled off."),
        ToneMapping::Bright => tr!("Brighter, for a bright room."),
        ToneMapping::Filmic => tr!("A film-like curve for HDR video: deeper shadows, soft highlights."),
        ToneMapping::Reference => tr!("Exact, highlights clipped."),
    }
}

/// A PCM setting as it applies to a device: the saved value if the device
/// takes it, else Auto (0).
pub(super) fn pcm_effective(saved: u32, choices: &[u32]) -> u32 {
    if choices.contains(&saved) {
        saved
    } else {
        0
    }
}

pub(super) fn pcm_rate_label(r: u32) -> String {
    if r == 0 {
        tr!("Auto")
    } else {
        matte_settings::labels::rate(r)
    }
}

pub(super) fn pcm_bits_label(b: u32) -> String {
    if b == 0 {
        tr!("Auto")
    } else {
        tr!("{}-bit", b)
    }
}

pub(super) fn pcm_channels_label(c: u32) -> String {
    if c == 0 {
        tr!("Auto")
    } else {
        matte_settings::labels::channels(c)
    }
}

pub(super) fn pcm_rate_description(r: u32) -> String {
    match r {
        0 => tr!("The content's own rate where the device takes it, else 48 kHz."),
        r => tr!("Everything is resampled to {}.", matte_settings::labels::rate(r)),
    }
}

pub(super) fn pcm_bits_description(b: u32) -> String {
    match b {
        0 => tr!("24-bit for high-resolution and decoded surround sound, 16-bit for 16-bit content."),
        16 => tr!("Finer sound is dithered down to 16 bits."),
        b => tr!("Sent with {} bits. 16-bit content is padded, without loss.", b),
    }
}

pub(super) fn delay_label(ms: i32) -> String {
    match ms {
        0 => "0 ms".into(),
        ms if ms > 0 => format!("+{ms} ms"),
        ms => format!("−{} ms", -ms),
    }
}

/// How a settings row looks and what OK does on it (ListRow's `kind`).
pub(super) mod kind {
    /// Opens something (a chevron).
    pub const NAV: i32 = 0;
    /// An on/off switch.
    pub const SWITCH: i32 = 1;
    /// A value, nothing to do.
    pub const INFO: i32 = 2;
    /// Does something (a chevron, no value).
    pub const ACTION: i32 = 3;
    /// A larger card with an icon (network interfaces).
    pub const CARD: i32 = 4;
}

/// Colour of a row's value (ListRow's `tone`).
pub(super) mod tone {
    pub const NORMAL: i32 = 0;
    pub const SUCCESS: i32 = 1;
    pub const WARNING: i32 = 2;
    pub const DANGER: i32 = 3;
}

/// A category's rows being built, each with what OK does on it.
#[derive(Default)]
pub(super) struct Rows {
    rows: Vec<SettingRow>,
    ids: Vec<RowId>,
}

impl Rows {
    /// A row OK acts on (`kind::NAV` unless changed).
    pub(super) fn push(
        &mut self,
        id: RowId,
        label: impl AsRef<str>,
        value: impl Into<String>,
    ) -> &mut SettingRow {
        self.rows.push(SettingRow {
            label: label.as_ref().into(),
            value: value.into().into(),
            kind: kind::NAV,
            ..Default::default()
        });
        self.ids.push(id);
        self.rows.last_mut().unwrap()
    }

    /// A row that only shows a value.
    pub(super) fn info(
        &mut self,
        label: impl AsRef<str>,
        value: impl Into<String>,
    ) -> &mut SettingRow {
        let r = self.push(RowId::Info, label, value);
        r.kind = kind::INFO;
        r
    }

    pub(super) fn finish(self) -> (Vec<SettingRow>, Vec<RowId>) {
        (self.rows, self.ids)
    }
}

impl Settings {
    /// Open System's page `page`, on the zone, country or name in use, or
    /// the way to it.
    pub(crate) fn open_system_page(&mut self, page: SystemPage) {
        self.system_pages.truncate(self.nav.sub_depth());
        self.system_pages.push(page);
        self.nav.open_sub_page();
        // On the zone or name in use, or the way to it.
        let ids = self.build_rows(CAT_SYSTEM).2;
        let zone = self.store.get().time_zone.clone();
        let region = zone.as_deref().and_then(|z| z.split('/').next());
        let name = self.store.get().device_name().to_string();
        let country = self.store.get().country.clone();
        if let Some(i) = ids.iter().position(|id| match id {
            RowId::Zone(z) => *z == zone,
            RowId::Country(c) => Some(c) == country.as_ref(),
            RowId::DeviceName(n) => n.as_deref() == Some(&name),
            RowId::System(SystemPage::Region(r)) => Some(r.as_str()) == region,
            _ => false,
        }) {
            self.nav.settings_row = i;
        }
    }

    // ------------------------------------------------------------ rows ----

    /// Title, rows and row actions of the page on screen: a setup step's
    /// own, else the open category's.
    pub(super) fn page_rows(&self) -> (String, Vec<SettingRow>, Vec<RowId>) {
        match self.setup {
            Some(step) if self.nav.sub_depth() == 0 => self.setup_rows(step),
            _ => self.build_rows(self.nav.settings_cat),
        }
    }

    /// Title, rows and row actions for a category.
    pub(super) fn build_rows(&self, cat: usize) -> (String, Vec<SettingRow>, Vec<RowId>) {
        if cat == CAT_SEARCH {
            return self.search_rows();
        }
        let title = match (
            self.sub_page_device().filter(|_| cat == CAT_SOUND),
            self.bt_sub_page().filter(|_| cat == CAT_DEVICES),
        ) {
            (Some(id), _) => self.store.get().audio_name(&id, ""),
            (_, Some(BtPage::Device(address))) => self
                .bt_device(&address)
                .map(|d| d.name.clone())
                .unwrap_or(address),
            (_, Some(BtPage::Pair)) => tr!("Pair a new device"),
            _ if cat == CAT_SYSTEM && self.system_page().is_some() => match self.system_page() {
                Some(SystemPage::Region(r)) => r,
                Some(SystemPage::Country(c)) => self.country_name(&c),
                Some(SystemPage::Countries) => tr!("Location"),
                Some(SystemPage::Zones) => tr!("Time zone"),
                Some(SystemPage::Name) => tr!("Name"),
                Some(SystemPage::Diagnostics) => tr!("Diagnostics"),
                Some(SystemPage::Diag(p)) => p.title(),
                _ => tr!("Advanced"),
            },
            _ if matches!(cat, CAT_APPS | CAT_STORAGE) && self.app_sub_page().is_some() => self
                .app_sub_page()
                .and_then(|id| {
                    self.apps
                        .iter()
                        .find(|a| a.id == id)
                        .map(|a| a.name.clone())
                })
                .unwrap_or_default(),
            _ if cat == CAT_NETWORK && self.vpn_page().is_some() => {
                self.vpn_title(self.vpn_page().expect("open"))
            }
            _ if cat == CAT_DISPLAY && self.display_advanced_open() => tr!("Advanced"),
            _ if cat == CAT_SOUND && self.disabled_list_open() => tr!("Disabled devices"),
            _ => category_title(cat),
        };
        let Some(ui) = self.ui.upgrade() else {
            return (title, vec![], vec![]);
        };
        let (rows, ids) = match cat {
            CAT_NETWORK => match self.vpn_page() {
                Some(p) => self.vpn_rows(p, &ui),
                None => self.net_rows(&ui),
            },
            CAT_DISPLAY if self.display_advanced_open() => self.display_advanced_rows(),
            CAT_DISPLAY => self.display_rows(),
            CAT_SOUND => match self.sub_page_device() {
                Some(id) => self.audio_device_rows(&id),
                None if self.disabled_list_open() => self.disabled_rows(&ui),
                None => self.sound_rows(&ui),
            },
            CAT_DEVICES => match self.bt_sub_page() {
                Some(BtPage::Device(address)) => self.bt_device_rows(&address),
                Some(BtPage::Pair) => self.bt_pair_rows(&ui),
                None => self.devices_rows(&ui),
            },
            CAT_ACCESSIBILITY => {
                let mut rows = Rows::default();
                // Subtitles (decision 0050); the sample shows above Size.
                let s = self.store.get();
                let (size, colour, background) = (
                    s.subtitle_size.label(),
                    s.subtitle_colour.label(),
                    s.subtitle_background.label(),
                );
                let r = rows.push(RowId::Choice(ChoiceKind::SubtitleSize), tr!("Size"), size);
                r.header = tr!("SUBTITLES").into();
                rows.push(
                    RowId::Choice(ChoiceKind::SubtitleColour),
                    tr!("Text colour"),
                    colour,
                );
                let r = rows.push(
                    RowId::Choice(ChoiceKind::SubtitleBackground),
                    tr!("Background"),
                    background,
                );
                r.description = tr!("From the next title. Not disc subtitles.").into();
                let r = rows.push(
                    RowId::Choice(ChoiceKind::SubtitleHdrBrightness),
                    tr!("Brightness in HDR"),
                    s.subtitle_hdr_brightness.label(),
                );
                r.description = tr!("Every subtitle, while the TV is in HDR.").into();
                let r = rows.push(RowId::ReduceMotion, tr!("Reduce motion"), "");
                r.header = tr!("MOTION").into();
                r.kind = kind::SWITCH;
                r.on = self.store.get().reduce_motion;
                r.description = tr!("Crossfades only: no scaling or sliding.").into();
                rows.finish()
            }
            CAT_SYSTEM => match self.system_page() {
                Some(SystemPage::Advanced) => self.advanced_rows(),
                Some(SystemPage::Updates) => self.update_rows(),
                Some(SystemPage::Zones) => self.zone_rows(None),
                Some(SystemPage::Region(r)) => self.zone_rows(Some(&r)),
                Some(SystemPage::Countries) => self.country_rows(),
                Some(SystemPage::Country(c)) => self.country_zone_rows(&c),
                Some(SystemPage::Name) => self.name_rows(),
                Some(SystemPage::Diagnostics) => self.diagnostics_rows(),
                Some(SystemPage::Diag(p)) => self.diag_page_rows(p),
                None => self.system_rows(),
            },
            CAT_APPS => match self.app_sub_page() {
                Some(id) => self.app_page_rows(&id),
                None => self.app_rows(&ui),
            },
            CAT_STORAGE => match self.app_sub_page() {
                Some(id) => self.app_page_rows(&id),
                None => self.storage_rows(&ui),
            },
            _ => (vec![], vec![]),
        };
        (title, rows, ids)
    }
}
