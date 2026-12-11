//! Hardware decoder inventory for the sandboxed app player socket.

use std::sync::OnceLock;

use matte_api::player::{MediaCapabilities, VideoDecoderCapability, VideoResolution};
use matte_display::decoders::{self, Api, Device};
use matte_policy::VideoDecoderPolicy;

pub(super) fn get() -> &'static MediaCapabilities {
    // serve_media runs on a socket worker. Probing can load driver libraries.
    static INVENTORY: OnceLock<MediaCapabilities> = OnceLock::new();
    INVENTORY.get_or_init(|| {
        let policy = VideoDecoderPolicy::load()
            .inspect_err(|err| log::warn!("media capabilities: {err}"))
            .ok();
        inventory(decoders::probe(), policy.as_ref())
    })
}

fn inventory(devices: Vec<Device>, policy: Option<&VideoDecoderPolicy>) -> MediaCapabilities {
    let mut hardware_video_decoders = Vec::new();
    for device in devices {
        for codec in device.codecs {
            let Some(name) = ffmpeg_codec_name(&codec.name) else {
                continue;
            };
            let mut max = codec.max_resolution;
            if device.api == Api::V4l2Stateful {
                let Some(configured) =
                    policy.and_then(|p| p.v4l2_m2m.iter().find(|d| d.codec == name))
                else {
                    continue;
                };
                max = max.map(|(w, h)| (w.min(configured.max_width), h.min(configured.max_height)));
            }
            // Keep each decoder's profiles and size limits together.
            let capability = VideoDecoderCapability {
                codec: name.into(),
                profiles: codec.profiles,
                max_resolution: max.map(|(width, height)| VideoResolution { width, height }),
            };
            if !hardware_video_decoders.contains(&capability) {
                hardware_video_decoders.push(capability);
            }
        }
    }
    hardware_video_decoders.sort_by(|a, b| a.codec.cmp(&b.codec));
    MediaCapabilities {
        hardware_video_decoders,
    }
}

fn ffmpeg_codec_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "H.264" => "h264",
        "HEVC" => "hevc",
        "VVC" => "vvc",
        "AV1" => "av1",
        "VP9" => "vp9",
        "VP8" => "vp8",
        "MPEG-1" => "mpeg1video",
        "MPEG-2" => "mpeg2video",
        "MPEG-4 Part 2" => "mpeg4",
        "VC-1" => "vc1",
        "H.263" => "h263",
        "JPEG" | "Motion JPEG" => "mjpeg",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use matte_display::decoders::Codec;
    use matte_policy::M2mDecoder;

    fn device(api: Api, profile: Option<&str>, size: Option<(u32, u32)>) -> Device {
        Device {
            api,
            node: String::new(),
            driver: String::new(),
            codecs: vec![Codec {
                name: "H.264".into(),
                profiles: profile.map(|p| vec![p.into()]),
                max_resolution: size,
                detail: String::new(),
            }],
        }
    }

    #[test]
    fn decoder_limits_stay_with_their_profiles() {
        let devices = vec![
            device(Api::Va, Some("Main"), None),
            device(Api::V4l2Stateless, None, Some((1920, 1080))),
        ];
        let capabilities = inventory(devices, None).hardware_video_decoders;
        assert_eq!(capabilities.len(), 2);
        assert_eq!(capabilities[0].profiles, Some(vec!["Main".into()]));
        assert_eq!(capabilities[0].max_resolution, None);
        assert_eq!(capabilities[1].profiles, None);
    }

    #[test]
    fn stateful_decoders_must_be_enabled_and_obey_policy() {
        let decoder = device(Api::V4l2Stateful, None, Some((3840, 2160)));
        assert!(
            inventory(vec![decoder.clone()], None)
                .hardware_video_decoders
                .is_empty()
        );
        let policy = VideoDecoderPolicy {
            v4l2_m2m: vec![M2mDecoder {
                codec: "h264".into(),
                max_width: 1920,
                max_height: 1088,
            }],
        };
        let capabilities = inventory(vec![decoder], Some(&policy)).hardware_video_decoders;
        assert_eq!(
            capabilities[0].max_resolution,
            Some(VideoResolution {
                width: 1920,
                height: 1088
            })
        );
    }
}
