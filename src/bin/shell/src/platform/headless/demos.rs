//! Canned states for the script's demo steps: what the services would
//! report, and a film in the player.

use crate::{services, with_shell};

/// An AV receiver on HDMI, a USB headset (in use) and Bluetooth
/// headphones.
pub(super) fn audio_status() -> matte_ipc::AudioStatus {
    use matte_ipc::*;
    let fmts = |v: &[&str]| v.iter().map(|f| f.to_string()).collect::<Vec<_>>();
    let out = |id: &str, name: &str, kind, pass: &[&str], ch, pcm: &str| AudioOutput {
        id: id.into(),
        name: name.into(),
        kind,
        connected: true,
        supported_passthrough: fmts(pass),
        passthrough: fmts(pass),
        max_pcm_channels: ch,
        device_max_channels: ch,
        delay_ms: 0,
        pcm: Some(pcm.into()),
        pcm_rates: vec![44100, 48000],
        pcm_bits: vec![16],
        pcm_channels: vec![2],
        pcm_rate: None,
        pcm_sample_bits: None,
        volume_percent: pass.is_empty().then_some(50),
        details: AudioDetails::default(),
        codec: None,
        codecs: vec![],
    };
    let f = |name: &str, channels, rates: &[u32], bits: &[u32], max_kbps| AudioFormatCaps {
        name: name.into(),
        channels,
        rates: rates.to_vec(),
        bits: bits.to_vec(),
        max_kbps,
    };
    let avr = AudioDetails {
        connection: "HDMI".into(),
        card: "HDA Intel PCH".into(),
        chip: Some("Intel Kabylake HDMI".into()),
        formats: vec![
            f(
                "LPCM",
                8,
                &[32000, 44100, 48000, 88200, 96000, 176400, 192000],
                &[16, 20, 24],
                None,
            ),
            f("AC-3", 8, &[32000, 44100, 48000], &[], Some(640)),
            f("E-AC-3", 8, &[44100, 48000], &[], None),
            f("Dolby TrueHD", 8, &[48000, 96000, 192000], &[], None),
            f("DTS-HD", 8, &[48000, 96000, 192000], &[], None),
        ],
        speakers: ["FL/FR", "LFE", "FC", "RL/RR", "RLC/RRC"]
            .map(String::from)
            .to_vec(),
        latency_ms: Some(20),
        sample_formats: vec![],
    };
    let headset = AudioDetails {
        connection: "USB".into(),
        card: "Logitech USB Headset".into(),
        chip: Some("USB 046d:0a44".into()),
        formats: vec![f("LPCM", 2, &[44100, 48000], &[16], None)],
        speakers: vec![],
        latency_ms: None,
        sample_formats: vec!["S16_LE".into()],
    };
    AudioStatus {
        outputs: vec![
            AudioOutput {
                details: avr,
                pcm_rates: vec![44100, 48000, 88200, 96000],
                pcm_bits: vec![16, 24],
                pcm_channels: vec![2, 6, 8],
                ..out(
                    "hdmi:110c2f00:AVR-X2800H",
                    "AVR-X2800H",
                    OutputKind::Hdmi,
                    &["ac3", "eac3", "truehd", "dtshd-ma"],
                    8,
                    "hw:0,3",
                )
            },
            AudioOutput {
                details: headset,
                ..out(
                    "usb:046d:0a44:Logitech USB Headset",
                    "Logitech USB Headset",
                    OutputKind::Usb,
                    &[],
                    2,
                    "hw:1,0",
                )
            },
            AudioOutput {
                details: AudioDetails {
                    connection: "Bluetooth".into(),
                    card: "bluez-alsa".into(),
                    chip: Some("A2DP · AAC".into()),
                    formats: vec![f("AAC", 2, &[48000], &[16], None)],
                    ..Default::default()
                },
                codec: Some("AAC".into()),
                codecs: vec!["LDAC".into(), "aptX".into(), "AAC".into(), "SBC".into()],
                ..out(
                    "bt:AC:80:0A:00:00:02:WH-1000XM4",
                    "WH-1000XM4",
                    OutputKind::Bluetooth,
                    &[],
                    2,
                    "bluealsa:DEV=AC:80:0A:00:00:02,PROFILE=a2dp",
                )
            },
        ],
        active: Some("usb:046d:0a44:Logitech USB Headset".into()),
        volume_method: Some(VolumeMethod::Software),
    }
}

/// An app store's install job at the step's stage: the fraction downloaded,
/// below 0 converting, "done" or "failed".
pub(super) fn install_job(f: &str) -> matte_api::appd::Job {
    let mut job = matte_api::appd::Job {
        job: 1,
        installer: "matte.store".into(),
        reference: "ghcr.io/example/player@sha256:00".into(),
        id: Some("com.example.player".into()),
        name: Some("Player".into()),
        version: Some("1.0.0".into()),
        color: Some("#2060C0".into()),
        mono: Some("Pl".into()),
        banner: None,
        launcher: Some(true),
        state: matte_api::apps::State::Downloading,
        downloaded: 0,
        total: 1000,
        error: None,
    };
    match f {
        "done" => job.state = matte_api::apps::State::Done,
        "failed" => {
            job.state = matte_api::apps::State::Failed;
            job.error = Some("the download stopped".into());
        }
        f => match f.parse::<f32>().unwrap_or(0.0) {
            x if x < 0.0 => job.state = matte_api::apps::State::Installing,
            x => job.downloaded = (x * 1000.0) as i64,
        },
    }
    job
}

/// The debug bridge listening, a computer asking for it.
pub(super) fn bridge_status() -> matte_ipc::BridgeStatus {
    let asking = matte_ipc::BridgeAsk {
        id: 1,
        name: "dev-laptop".into(),
        address: "192.168.1.42".into(),
        fingerprint: "3F2A 91C0 77B1 0E5D".into(),
    };
    matte_ipc::BridgeStatus {
        listening: true,
        port: 6574,
        asking: Some(asking),
        ..Default::default()
    }
}

/// Bluetooth with paired devices and a scan's finds, one waiting for its
/// code.
pub(super) fn bt_status() -> matte_ipc::BtStatus {
    use matte_ipc::*;
    let dev = |address: &str, name: &str, kind, paired, connected, rssi, battery, audio| {
        BtDevice {
            address: address.into(),
            name: name.into(),
            kind,
            paired,
            connected,
            busy: false,
            rssi,
            battery,
            audio,
            profiles: if audio {
                vec![BtProfile::Audio, BtProfile::Calls, BtProfile::Remote]
            } else {
                vec![]
            },
        }
    };
    BtStatus {
        adapter: Some(BtAdapter {
            name: "Matte".into(),
            address: "8C:F8:C5:12:34:56".into(),
            powered: true,
            discovering: true,
        }),
        devices: vec![
            dev(
                "98:7A:14:00:00:01",
                "Xbox Wireless Controller",
                BtDeviceKind::Controller,
                true,
                true,
                None,
                Some(80),
                false,
            ),
            dev(
                "AC:80:0A:00:00:02",
                "WH-1000XM4",
                BtDeviceKind::Headphones,
                true,
                false,
                None,
                None,
                true,
            ),
            dev(
                "A0:5A:5E:00:00:03",
                "DualSense Wireless Controller",
                BtDeviceKind::Controller,
                false,
                false,
                Some(-52),
                None,
                false,
            ),
            dev(
                "F4:73:35:00:00:04",
                "Keyboard K380",
                BtDeviceKind::Keyboard,
                false,
                false,
                Some(-60),
                None,
                false,
            ),
            dev(
                "10:94:97:00:00:05",
                "JBL Flip 6",
                BtDeviceKind::Speaker,
                false,
                false,
                Some(-78),
                None,
                true,
            ),
        ],
        prompt: Some(BtPrompt {
            address: "F4:73:35:00:00:04".into(),
            name: "Keyboard K380".into(),
            code: "482915".into(),
        }),
        last_error: None,
    }
}

/// Ethernet and Wi-Fi connected, and the VPN as `step` says.
pub(super) fn net_status(step: &str) -> matte_ipc::NetStatus {
    use matte_ipc::*;
    let iface = |name: &str, kind, mac: &str, address: &str| Interface {
        name: name.into(),
        kind,
        mac: mac.into(),
        state: LinkState::Connected,
        ipv4: Some(Ipv4Config {
            address: address.into(),
            prefix_len: 24,
            gateway: Some("192.168.1.1".into()),
            dns: vec!["192.168.1.1".into()],
            lease_secs: 86_400,
        }),
        ipv6_dns: vec![],
        manual_dns: vec![],
    };
    NetStatus {
        interfaces: vec![
            iface(
                "eth0",
                LinkKind::Ethernet,
                "52:54:00:12:34:56",
                "192.168.1.20",
            ),
            iface("wlan0", LinkKind::Wifi, "02:00:00:00:00:00", "192.168.1.21"),
        ],
        wifi: Some(WifiStatus {
            device: "wlan0".into(),
            enabled: true,
            state: WifiState::Connected {
                ssid: "Living Room".into(),
            },
            scanning: false,
            networks: vec![
                WifiNetwork {
                    ssid: "Living Room".into(),
                    security: WifiSecurity::Psk,
                    signal_dbm: -48,
                    known: true,
                    connected: true,
                },
                WifiNetwork {
                    ssid: "Neighbour 5G".into(),
                    security: WifiSecurity::Psk,
                    signal_dbm: -83,
                    known: false,
                    connected: false,
                },
            ],
            last_error: None,
        }),
        vpn: match step {
            "vpn-demo" => Some(VpnStatus {
                state: VpnState::Connected,
                ..Default::default()
            }),
            "vpn-blocked" => Some(VpnStatus {
                state: VpnState::Failed {
                    message: String::new(),
                },
                kill_switch: true,
                blocked: VpnBlocked::Internet,
                ..Default::default()
            }),
            _ => None,
        },
        clock: None,
    }
}

/// The player screen with its information panel, as for a 4K HDR10 film
/// with DTS-HD on a receiver, decoded on the GPU.
pub(super) fn demo_player(app_details: bool) {
    use matte_ipc::*;
    let info = film_info();
    let stats = film_stats();
    // The demo poster, from the source tree (headless renders run there).
    let poster = std::fs::canonicalize(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../assets/demo/poster.jpg"
    ))
    .ok()
    .map(|p| p.to_string_lossy().into_owned());
    // Trickplay: a 16:9 picture every 10 s, cut out of the poster (416 x
    // 624), sliding down it as the title goes on.
    let trickplay = match (&poster, app_details) {
        (Some(path), true) => {
            let n = info.duration_ms / 10_000;
            (0..n)
                .map(|i| matte_ipc::app::TrickplayImage {
                    start_ms: i * 10_000,
                    path: path.clone(),
                    crop: Some([0, (i * (624 - 234) / n) as u32, 416, 234]),
                })
                .collect()
        }
        _ => vec![],
    };
    let about = app_details.then(|| matte_ipc::app::PlayAbout {
        year: Some(2026),
        runtime_min: Some(172),
        rating: Some("12".into()),
        genres: vec!["Adventure".into(), "Action".into(), "Fantasy".into()],
        overview: "After the Trojan War, Odysseus, king of Ithaca, begins the long voyage home. Crossing the Mediterranean \
                   with his men, he faces the elements, deadly trials and mythical creatures."
            .into(),
        credits: vec![("Director".into(), "Christopher Nolan".into())],
        poster,
        ..Default::default()
    });
    let ch = |title: &str, min: u64| matte_ipc::app::Chapter {
        title: title.into(),
        start_ms: min * 60_000,
    };
    let chapters = if app_details {
        vec![
            ch("Opening", 0),
            ch("Troy", 9),
            ch("The Cyclops", 48),
            ch("Circe", 101),
            ch("Ithaca", 148),
            ch("Credits", 164),
        ]
    } else {
        vec![]
    };
    with_shell(|s| {
        s.show_player_demo(
            "The Odyssey",
            "",
            about,
            chapters,
            trickplay,
            info,
            stats,
            "Switched to 23.976 Hz",
        );
        // English sound, French forced subtitles.
        s.update(services::Update::Player(Box::new(PlayerEvent::Tracks {
            audio: Some(2),
            subtitle: Some(3),
        })));
    });
}

/// The film's tracks and picture, as the player describes them.
fn film_info() -> matte_ipc::MediaInfo {
    use matte_ipc::*;
    fn track(
        index: usize,
        codec: &str,
        lang: Option<&str>,
        ch: Option<u32>,
        title: &str,
        forced: bool,
        sdh: bool,
    ) -> Track {
        Track {
            index,
            codec: codec.into(),
            language: lang.map(str::to_string),
            channels: ch,
            title: Some(title.into()),
            default: false,
            forced,
            hearing_impaired: sdh,
            bitmap: codec.ends_with("pgs_subtitle"),
        }
    }
    MediaInfo {
        uri: "file:///run/media/sda1/the-odyssey.mkv".into(),
        title: "The Odyssey".into(),
        duration_ms: 10_320_000,
        width: 3840,
        height: 2160,
        frame_rate_num: 24000,
        frame_rate_den: 1001,
        dynamic_range: DynamicRange::Hdr10,
        mastering: None,
        dolby_vision: None,
        // Two DTS-HD tracks, French forced and full subtitles,
        // and English SDH.
        audio_tracks: vec![
            track(
                1,
                "dts",
                Some("fre"),
                Some(6),
                "DTS-HDMA / 2262 Kbps / 5.1 / Français",
                false,
                false,
            ),
            track(
                2,
                "dts",
                Some("eng"),
                Some(6),
                "DTS-HDMA / 3814 Kbps / 5.1 / English",
                false,
                false,
            ),
        ],
        subtitle_tracks: vec![
            track(
                3,
                "hdmv_pgs_subtitle",
                Some("fre"),
                None,
                "Sous-titres Français forcés PGS",
                true,
                false,
            ),
            track(
                4,
                "hdmv_pgs_subtitle",
                Some("fre"),
                None,
                "Sous-titres Français complets PGS",
                false,
                false,
            ),
            track(
                5,
                "hdmv_pgs_subtitle",
                Some("eng"),
                None,
                "English Subtitles SDH PGS",
                false,
                true,
            ),
        ],
        decoder: "hevc (GPU)".into(),
        tags: Default::default(),
        cover: None,
        sample_rate: 0,
        sample_bits: 0,
    }
}

/// What the player's information panel shows for the film, mid-way.
fn film_stats() -> matte_ipc::PlaybackStats {
    use matte_ipc::*;
    PlaybackStats {
        container: "Matroska / WebM".into(),
        bitrate_kbps: Some(58_200),
        video: Some(VideoStats {
            codec: "hevc".into(),
            profile: "Main 10".into(),
            width: 3840,
            height: 2160,
            frame_rate: 23.976,
            pixel_format: "yuv420p10le".into(),
            bit_depth: 10,
            primaries: "bt2020".into(),
            transfer: "smpte2084".into(),
            range: "limited".into(),
            bitrate_kbps: None,
            gpu: true,
            gpu_driver: "Intel iHD driver for Intel(R) Gen Graphics - 26.3.5 ()".into(),
            kernel_driver: "i915".into(),
            threads: 15,
            frame_format: "p010le".into(),
            output_width: 1920,
            output_height: 1080,
            frames_decoded: 18_080,
            frames_queued: 9,
            frames_skipped: 0,
            tone_mapping: "Natural · PQ peak 1000 nits".into(),
            plane: false,
            plane_note: String::new(),
        }),
        audio: Some(AudioStats {
            codec: "dts".into(),
            profile: "DTS-HD MA".into(),
            channels: 6,
            layout: "5.1(side)".into(),
            sample_rate: 48000,
            bitrate_kbps: Some(3_018),
            output_channels: 6,
            output_rate: 48000,
            output_format: "S16".into(),
            device: Some("hw:0,3".into()),
            device_delay_ms: 182,
            lipsync_ms: 40,
            queued_ms: 1_960,
        }),
        audio_tracks: 2,
        subtitle_tracks: 3,
        clock: "sound".into(),
        position_ms: 754_000,
    }
}
