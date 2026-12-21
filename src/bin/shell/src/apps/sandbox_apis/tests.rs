use super::*;

fn setup(name: &str) -> (PathBuf, PathBuf) {
    let base =
        std::env::temp_dir().join(format!("matte-shell-pics-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let app = base.join("app");
    for d in ["data/posters", "cache"] {
        std::fs::create_dir_all(app.join(d)).unwrap();
    }
    std::fs::write(app.join("data/posters/a.jpg"), b"jpeg").unwrap();
    std::fs::write(app.join("cache/t.jpg"), b"sheet").unwrap();
    std::fs::write(base.join("secret"), b"root only").unwrap();
    std::os::unix::fs::symlink(base.join("secret"), app.join("data/link.jpg")).unwrap();
    std::os::unix::fs::symlink("../..", app.join("data/up")).unwrap();
    std::fs::write(
        app.join("data/big"),
        vec![0u8; MAX_PICTURE_BYTES as usize + 1],
    )
    .unwrap();
    (app, base.join("out"))
}

#[test]
fn pictures_are_copied_from_the_apps_folders_only() {
    let (app, out) = setup("copy");
    let mut p = Pictures::new(&app, &out, 3);
    let a = p.import("/data/posters/a.jpg").unwrap();
    assert!(a.starts_with(out.to_str().unwrap()));
    assert_eq!(std::fs::read(&a).unwrap(), b"jpeg");
    // The copy stays as it was when the app changes its file.
    std::fs::write(app.join("data/posters/a.jpg"), b"changed").unwrap();
    assert_eq!(std::fs::read(&a).unwrap(), b"jpeg");
    assert_eq!(p.import("/data/posters/a.jpg").unwrap(), a, "once per call");
    assert!(p.import("/cache/t.jpg").is_ok());
    for bad in [
        "/data/link.jpg",
        "/data/up/secret",
        "/data/../secret",
        "/etc/passwd",
        "data/posters/a.jpg",
        "/data/",
        "/data/posters",
        "/data/big",
        "/data/missing.jpg",
    ] {
        assert!(p.import(bad).is_err(), "{bad}");
    }
    let mut few = Pictures::new(&app, &out, 1);
    few.import("/data/posters/a.jpg").unwrap();
    assert!(few
        .import("/cache/t.jpg")
        .unwrap_err()
        .contains("more than 1"));
}

#[test]
fn play_takes_http_urls_and_copies_its_pictures() {
    let (app, out) = setup("play");
    let mut pics = Pictures::new(&app, &out, 8);
    let mut p = player::Play {
        url: "https://jf.example/v/1".into(),
        title: "Film".into(),
        headers: Some(vec![player::Header {
            name: "X-Emby-Token".into(),
            value: "secret".into(),
        }]),
        about: Some(player::About {
            poster: Some("/data/posters/a.jpg".into()),
            ..Default::default()
        }),
        trickplay: Some(vec![player::Trickplay {
            start_ms: 0,
            picture: "/cache/t.jpg".into(),
            crop: Some(vec![0, 0, 320, 180]),
        }]),
        ..Default::default()
    };
    let r = play_request(p.clone(), &mut pics).unwrap();
    assert_eq!(r.headers, vec![("X-Emby-Token".into(), "secret".into())]);
    assert!(r
        .about
        .unwrap()
        .poster
        .unwrap()
        .starts_with(out.to_str().unwrap()));
    assert_eq!(r.trickplay[0].crop, Some([0, 0, 320, 180]));
    for url in [
        "file:///etc/shadow",
        "dvd:///dev/sr0",
        "/data/x.mkv",
        "https://a b",
    ] {
        p.url = url.into();
        let e = play_request(p.clone(), &mut pics).unwrap_err();
        assert_eq!(e.error, player::ERROR_BAD_URL, "{url}");
    }
    p.url = "http://x".into();
    p.headers = Some(vec![player::Header {
        name: "Host".into(),
        value: "elsewhere".into(),
    }]);
    assert!(play_request(p.clone(), &mut pics).is_err());
    p.headers = None;
    p.about = Some(player::About {
        poster: Some("/data/link.jpg".into()),
        ..Default::default()
    });
    assert_eq!(
        play_request(p, &mut pics).unwrap_err().error,
        player::ERROR_BAD_PICTURE
    );
}

#[test]
fn play_takes_separate_sound_subtitles_and_skips() {
    let (app, out) = setup("sources");
    let mut pics = Pictures::new(&app, &out, 8);
    let mut p = player::Play {
        url: "https://v.example/video".into(),
        title: "Talk".into(),
        audio: Some(vec![
            player::Audio {
                url: " https://v.example/en ".into(),
                language: Some("en".into()),
                name: Some("English".into()),
                default: None,
            },
            player::Audio {
                url: "https://v.example/fr".into(),
                language: Some("fr; rm -rf".into()),
                name: None,
                default: Some(true),
            },
        ]),
        subtitles: Some(vec![player::Subtitle {
            url: "https://v.example/en.vtt".into(),
            language: Some("en".into()),
            ..Default::default()
        }]),
        skip: Some(vec![
            player::Skip {
                start_ms: 1000,
                end_ms: 5000,
                label: Some("Sponsor skipped".into()),
            },
            player::Skip {
                start_ms: 9000,
                end_ms: 9000,
                label: None,
            },
        ]),
        ..Default::default()
    };
    let r = play_request(p.clone(), &mut pics).unwrap();
    assert_eq!(r.audio.len(), 2);
    assert_eq!(r.audio[0].url, "https://v.example/en");
    assert!(!r.audio[0].default && r.audio[1].default);
    // A language that isn't a code is dropped, not passed on.
    assert_eq!(r.audio[1].language, None);
    assert_eq!(r.subtitles[0].language.as_deref(), Some("en"));
    assert_eq!(
        r.skip,
        vec![SkipRange {
            start_ms: 1000,
            end_ms: 5000,
            label: "Sponsor skipped".into()
        }]
    );
    p.audio = Some(vec![player::Audio {
        url: "file:///etc/shadow".into(),
        ..Default::default()
    }]);
    assert_eq!(
        play_request(p.clone(), &mut pics).unwrap_err().error,
        player::ERROR_BAD_URL
    );
    p.audio = None;
    p.skip = Some(vec![player::Skip::default(); player::MAX_SKIP + 1]);
    assert_eq!(
        play_request(p, &mut pics).unwrap_err().error,
        player::ERROR_TOO_MUCH
    );
}

#[test]
fn play_chooses_its_starting_tracks() {
    let (app, out) = setup("tracks");
    let mut pics = Pictures::new(&app, &out, 8);
    let play = |audio, stream, external| player::Play {
        url: "https://v.example/video".into(),
        title: "Film".into(),
        audio_stream: audio,
        subtitle_stream: stream,
        subtitle_external: external,
        ..Default::default()
    };
    let mut get = |a, s, e| play_request(play(a, s, e), &mut pics).unwrap();
    // A call from before them: nothing chosen.
    let r = get(None, None, None);
    assert_eq!((r.audio_stream, r.subtitle_stream), (None, SubtitleChoice::Auto));
    let r = get(Some(2), Some(4), Some(1));
    assert_eq!((r.audio_stream, r.subtitle_stream), (Some(2), SubtitleChoice::Stream(4)));
    assert_eq!(get(None, Some(-1), None).subtitle_stream, SubtitleChoice::Off);
    assert_eq!(get(None, None, Some(1)).subtitle_stream, SubtitleChoice::External(1));
    // Numbers that can't be a track are ignored, not an error.
    let r = get(Some(-3), Some(-7), None);
    assert_eq!((r.audio_stream, r.subtitle_stream), (None, SubtitleChoice::Auto));
    assert_eq!(get(None, None, Some(-2)).subtitle_stream, SubtitleChoice::Auto);
    assert_eq!(get(Some(i64::MAX), None, None).audio_stream, None);
}

#[test]
fn music_is_http_only_bounded_and_copies_its_covers() {
    let (app, out) = setup("music");
    let mut pics = Pictures::new(&app, &out, 8);
    let item = |url: &str| music::Item {
        url: url.into(),
        title: Some("One\n".into()),
        artists: Some(vec!["A".into(), "".into()]),
        cover: Some("/data/posters/a.jpg".into()),
        ..Default::default()
    };
    let play = |items| music::Play {
        items,
        start: Some(-3),
        headers: Some(vec![music::Header {
            name: "X-Token".into(),
            value: "secret".into(),
        }]),
        ..Default::default()
    };
    let r = music_request(
        play(vec![item("https://h/1"), item("http://h/2")]),
        &mut pics,
    )
    .unwrap();
    assert_eq!((r.items.len(), r.start), (2, 0));
    let i = &r.items[1];
    assert_eq!((i.tags.title.as_str(), i.tags.artists.len()), ("One", 1));
    assert_eq!(i.headers, [("X-Token".to_string(), "secret".to_string())]);
    assert!(i.cover.as_ref().unwrap().starts_with(out.to_str().unwrap()));
    for url in [
        "file:///etc/shadow",
        "cdda:///dev/sr0?track=1",
        "/data/a.mp3",
    ] {
        // Wherever it is in the list.
        let e =
            music_request(play(vec![item("https://h/1"), item(url)]), &mut pics).unwrap_err();
        assert_eq!(e.error, music::ERROR_BAD_URL, "{url}");
    }
    let many = vec![item("https://h/1"); music::MAX_ITEMS + 1];
    let e = music_request(play(many), &mut pics).unwrap_err();
    assert_eq!(e.error, music::ERROR_TOO_MUCH);
    let mut linked = item("https://h/1");
    linked.cover = Some("/data/link.jpg".into());
    let e = music_request(play(vec![linked]), &mut pics).unwrap_err();
    assert_eq!(e.error, music::ERROR_BAD_PICTURE);
}

#[test]
fn a_channel_names_copies() {
    let (app, out) = setup("channel");
    let mut pics = Pictures::new(&app, &out, 8);
    let c = channel(
        content::Publish {
            id: "next".into(),
            kind: content::Kind::UpNext,
            title: Some("Next up".into()),
            items: vec![content::Item {
                id: "1".into(),
                title: "Ep".into(),
                subtitle: None,
                uri: "jellyfin://item/1".into(),
                picture: Some("/data/posters/a.jpg".into()),
                progress: Some(7.0),
                featured: None,
            }],
        },
        &mut pics,
    )
    .unwrap();
    assert_eq!(c.kind, ChannelKind::UpNext);
    assert_eq!(c.items[0].progress, Some(1.0));
    assert!(c.items[0]
        .image
        .as_deref()
        .unwrap()
        .starts_with(out.to_str().unwrap()));
}
