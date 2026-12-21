//! Playing for an app with the system player, and telling it where
//! playback is and how it ended.

use super::*;

/// What the player opens for an app's `Play`: its URL as a container, or,
/// with sound or subtitles of their own, the URL as the video and each of
/// them as a source (decision 0052). The headers go to every source: they
/// are the same server's.
pub(in crate::app) fn play_input(
    url: String,
    headers: Vec<(String, String)>,
    audio: Vec<matte_ipc::app::PlayAudio>,
    subtitles: Vec<matte_ipc::app::PlaySubtitle>,
) -> PlayerInput {
    if audio.is_empty() && subtitles.is_empty() {
        return PlayerInput::container(url, headers);
    }
    let source = |uri: String| SourceSpec {
        headers: headers.clone(),
        ..SourceSpec::new(uri)
    };
    let name = |n: String| (!n.is_empty()).then_some(n);
    let audio = if audio.is_empty() {
        // Subtitles alone: the sound is the URL's own.
        vec![AudioSpec {
            source: source(url.clone()),
            language: None,
            title: None,
            default: true,
        }]
    } else {
        audio
            .into_iter()
            .map(|a| AudioSpec {
                source: source(a.url),
                language: a.language,
                title: name(a.name),
                default: a.default,
            })
            .collect()
    };
    PlayerInput::Custom(CustomInput {
        title: None,
        duration_ms: None,
        live: false,
        video: Some(source(url)),
        audio,
        subtitles: subtitles
            .into_iter()
            .map(|t| SubtitleSpec {
                source: source(t.url),
                language: t.language,
                title: name(t.name),
                default: t.default,
                forced: t.forced,
                hearing_impaired: false,
                audio: vec![],
            })
            .collect(),
        start: StartTracks::default(),
    })
}

impl Shell {
    /// Play for an app, with the system player.
    pub(super) fn app_play(&mut self, generation: u64, p: PlayRequest) {
        // Something plays already: it stops, and its app hears where.
        if self.player.state.is_some() {
            self.stop_playback();
        }
        self.player.owner = Some((generation, p.url.clone()));
        log::info!(
            "player: the app gave {}, {} chapters",
            if p.about.is_some() {
                "an About"
            } else {
                "no About"
            },
            p.chapters.len()
        );
        // A file URI is escaped (`%20`); the player opens the path as it is.
        let url = player_url(&p.url);
        let mut skip = p.skip;
        skip.sort_by_key(|r| r.start_ms);
        // The file's own sound is only there when the app gave none (0062).
        let start = StartTracks {
            audio_stream: p.audio_stream.filter(|_| p.audio.is_empty()),
            subtitle: p.subtitle_stream,
        };
        let input = play_input(url, p.headers, p.audio, p.subtitles).starting_with(start);
        if !self.start_playback_input(
            input,
            p.start_ms,
            NowPlaying {
                title: p.title,
                subtitle: p.subtitle,
                about: p.about,
                chapters: p.chapters,
                trickplay: trickplay::sorted(p.trickplay),
                skip,
            },
        ) {
            self.playback_ended(false, Some(tr!("The player service isn't running")));
        }
    }

    /// Where playback the app of `owner` asked for is, as the playback
    /// says (opened, plays or pauses, every 10 s while it plays): for an
    /// app whose server keeps the viewer's place.
    pub(in crate::app) fn playback_progress(&mut self, position_ms: u64, duration_ms: u64, paused: bool) {
        let Some((generation, url)) = self.player.owner.clone() else {
            return;
        };
        if let Some(r) = self.running(generation) {
            r.send(&AppEvent::PlaybackProgress(PlaybackProgress {
                dropped_frames: None,
                url,
                position_ms,
                duration_ms,
                paused,
            }));
        }
    }

    /// Playback the app of `owner` asked for ended: tell it where.
    pub(in crate::app) fn playback_ended(&mut self, finished: bool, error: Option<String>) {
        let Some((generation, url)) = self.player.owner.take() else {
            return;
        };
        let duration_ms = self.player.info.as_ref().map_or(0, |i| i.duration_ms);
        let position_ms = if finished {
            duration_ms
        } else {
            self.player.position_ms
        };
        if let Some(r) = self.running(generation) {
            r.send(&AppEvent::PlaybackEnded(PlaybackResult {
                url,
                position_ms,
                duration_ms,
                finished,
                error,
            }));
        }
    }
}

#[cfg(test)]
mod play_input_tests {
    use super::*;
    use matte_ipc::app::{PlayAudio, PlaySubtitle};

    #[test]
    fn a_plain_url_is_a_container() {
        let h = vec![("Authorization".to_string(), "t".to_string())];
        assert_eq!(
            play_input("https://a/v.mkv".into(), h.clone(), vec![], vec![]),
            PlayerInput::container("https://a/v.mkv", h)
        );
    }

    #[test]
    fn separate_sound_and_subtitles_are_sources_of_their_own() {
        let h = vec![("User-Agent".to_string(), "ua".to_string())];
        let PlayerInput::Custom(c) = play_input(
            "https://g/video".into(),
            h.clone(),
            vec![
                PlayAudio {
                    url: "https://g/en".into(),
                    language: Some("en".into()),
                    name: "English".into(),
                    default: false,
                },
                PlayAudio {
                    url: "https://g/fr".into(),
                    language: Some("fr".into()),
                    name: String::new(),
                    default: true,
                },
            ],
            vec![PlaySubtitle {
                url: "https://g/en.vtt".into(),
                language: Some("en".into()),
                ..Default::default()
            }],
        ) else {
            panic!("a custom input");
        };
        let video = c.video.unwrap();
        assert_eq!(
            (video.uri.as_str(), &video.headers),
            ("https://g/video", &h)
        );
        assert_eq!(c.audio.len(), 2);
        assert_eq!(c.audio[0].title.as_deref(), Some("English"));
        assert_eq!(c.audio[1].title, None);
        assert!(c.audio[1].default && c.audio[1].source.headers == h);
        assert_eq!(c.subtitles[0].source.uri, "https://g/en.vtt");
        assert!(!c.live && c.duration_ms.is_none());
    }

    #[test]
    fn subtitles_alone_keep_the_urls_sound() {
        let PlayerInput::Custom(c) = play_input(
            "https://a/v.mp4".into(),
            vec![],
            vec![],
            vec![PlaySubtitle {
                url: "https://a/v.srt".into(),
                ..Default::default()
            }],
        ) else {
            panic!("a custom input");
        };
        assert_eq!(c.audio.len(), 1);
        assert_eq!(c.audio[0].source.uri, "https://a/v.mp4");
        assert!(c.audio[0].default);
    }
}
