use super::*;
use std::io::Write;
use std::os::fd::{FromRawFd, OwnedFd};

fn memfd(len: usize, seals: i32) -> OwnedFd {
    let fd = unsafe {
        libc::memfd_create(c"t".as_ptr(), libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING)
    };
    let mut f = unsafe { std::fs::File::from_raw_fd(fd) };
    let px: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
    f.write_all(&px).unwrap();
    if seals != 0 {
        assert_eq!(unsafe { libc::fcntl(fd, libc::F_ADD_SEALS, seals) }, 0);
    }
    f.into()
}

fn attach(w: i64, h: i64, stride: i64, offset: i64) -> ui::AttachBuffer {
    ui::AttachBuffer {
        surface: 1,
        buffer_index: 0,
        buffer_fd: 0,
        offset,
        stride,
        width: w,
        height: h,
    }
}

const SEALED: i32 = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW;

#[test]
fn unsealed_or_small_or_strange_buffers_are_refused() {
    let ok = memfd(64 * 64 * 4, SEALED);
    assert!(check_buffer(ok.as_fd(), &attach(64, 64, 256, 0)).is_ok());
    let unsealed = memfd(64 * 64 * 4, 0);
    assert!(check_buffer(unsealed.as_fd(), &attach(64, 64, 256, 0))
        .unwrap_err()
        .contains("sealed"));
    let shrink_only = memfd(64 * 64 * 4, libc::F_SEAL_SHRINK);
    assert!(check_buffer(shrink_only.as_fd(), &attach(64, 64, 256, 0)).is_err());
    // Too small for its rows.
    assert!(check_buffer(ok.as_fd(), &attach(64, 64, 256, 4)).is_err());
    assert!(check_buffer(ok.as_fd(), &attach(64, 65, 256, 0)).is_err());
    // Stride under the width, not a multiple of 4, overflowing.
    assert!(check_buffer(ok.as_fd(), &attach(64, 64, 252, 0)).is_err());
    assert!(check_buffer(ok.as_fd(), &attach(63, 64, 254, 0)).is_err());
    assert!(check_buffer(ok.as_fd(), &attach(64, 64, i64::MAX - 3, 0)).is_err());
    assert!(check_buffer(ok.as_fd(), &attach(64, 64, 256, i64::MAX)).is_err());
    assert!(check_buffer(ok.as_fd(), &attach(-1, 64, 256, 0)).is_err());
    assert!(check_buffer(ok.as_fd(), &attach(5000, 64, 20000, 0)).is_err());
    // Not a memfd: a pipe.
    let (r, _w) = std::io::pipe().unwrap();
    assert!(check_buffer(r.as_fd(), &attach(1, 1, 4, 0))
        .unwrap_err()
        .contains("memfd"));
}

fn req(method: &str, params: serde_json::Value, fds: Vec<OwnedFd>) -> Request {
    Request {
        method: method.into(),
        parameters: params,
        more: false,
        oneway: false,
        fds,
    }
}

#[test]
fn create_attach_commit() {
    let mut s = Surface::default();
    let big = req(
        ui::CREATE_SURFACE,
        serde_json::json!({"width": 7680, "height": 4320, "format": ui::FORMAT_RGBA8888, "scale_hint": 1.0}),
        vec![],
    );
    assert_eq!(
        ui_call(&mut s, &big).unwrap_err().error,
        ui::ERROR_TOO_LARGE
    );
    let fmt = req(
        ui::CREATE_SURFACE,
        serde_json::json!({"width": 64, "height": 64, "format": "nv12", "scale_hint": 1.0}),
        vec![],
    );
    assert_eq!(
        ui_call(&mut s, &fmt).unwrap_err().error,
        ui::ERROR_BAD_FORMAT
    );
    let create = req(
        ui::CREATE_SURFACE,
        serde_json::json!({"width": 64, "height": 64, "format": ui::FORMAT_RGBA8888, "scale_hint": 1.0}),
        vec![],
    );
    ui_call(&mut s, &create).unwrap();
    assert_eq!(ui_call(&mut s, &create).unwrap_err().error, ui::ERROR_BUSY);

    let commit = |i: i64| {
        req(
            ui::COMMIT,
            serde_json::json!({"surface": 1, "buffer_index": i, "damage": []}),
            vec![],
        )
    };
    assert_eq!(
        ui_call(&mut s, &commit(0)).unwrap_err().error,
        ui::ERROR_NO_SUCH_BUFFER
    );
    let a = |i: i64, fds| {
        req(
            ui::ATTACH_BUFFER,
            serde_json::json!({"surface": 1, "buffer_index": i, "buffer_fd": 0, "offset": 0, "stride": 256, "width": 64, "height": 64}),
            fds,
        )
    };
    assert_eq!(
        ui_call(&mut s, &a(0, vec![])).unwrap_err().error,
        ui::ERROR_BAD_BUFFER
    );
    assert_eq!(
        ui_call(&mut s, &a(3, vec![memfd(64 * 64 * 4, SEALED)]))
            .unwrap_err()
            .error,
        ui::ERROR_TOO_MANY_BUFFERS
    );
    assert_eq!(
        ui_call(&mut s, &a(0, vec![memfd(64 * 64 * 4, 0)]))
            .unwrap_err()
            .error,
        ui::ERROR_BAD_BUFFER
    );
    ui_call(&mut s, &a(0, vec![memfd(64 * 64 * 4, SEALED)])).unwrap();
    let (_, frame) = ui_call(&mut s, &commit(0)).unwrap();
    let (frame, released) = match frame {
        Some(UiFrame::Cpu(f, r)) => (f, Some(r)),
        _ => panic!("expected Cpu frame"),
    };
    assert_eq!((frame.width(), frame.height()), (64, 64));
    assert_eq!(frame.as_bytes()[..8], [0, 1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(released, Some(0));
    // Bad damage is clipped or ignored, never trusted.
    let wild = req(
        ui::COMMIT,
        serde_json::json!({"surface": 1, "buffer_index": 0,
        "damage": [{"x": -5, "y": 0, "w": 10, "h": 10}, {"x": 60, "y": 60, "w": 1000000, "h": 1000000}]}),
        vec![],
    );
    ui_call(&mut s, &wild).unwrap();
    let flood: Vec<_> = (0..1000)
        .map(|i| serde_json::json!({"x": i % 64, "y": 0, "w": 1, "h": 1}))
        .collect();
    let many = req(
        ui::COMMIT,
        serde_json::json!({"surface": 1, "buffer_index": 0, "damage": flood}),
        vec![],
    );
    ui_call(&mut s, &many).unwrap();
    // Unknown fields: refused, not ignored.
    let extra = req(
        ui::COMMIT,
        serde_json::json!({"surface": 1, "buffer_index": 0, "damage": [], "x": 1}),
        vec![],
    );
    assert!(ui_call(&mut s, &extra).is_err());
}

#[test]
fn events_wait_for_their_stream_then_translate() {
    let link = Link::new("a.b", Path::new("/nonexistent"));
    assert!(link.send(&AppEvent::Open { intent: Intent::Launch }));
    assert!(link.send(&AppEvent::Visible { visible: false }));
    assert_eq!(link.streams.lock().unwrap().queued.len(), 2);
    let (a, b) = UnixStream::pair().unwrap();
    let c = Connection::new(a);
    take_stream(&link, &c, true, (1920, 1080, 1.0)).unwrap();
    // The lifecycle event went; the ui one still waits.
    assert_eq!(link.streams.lock().unwrap().queued.len(), 1);
    let mut peer = Connection::new(b);
    let m = peer.recv().unwrap();
    assert_eq!(
        m.json["parameters"]["event"],
        serde_json::json!({ "kind": "open", "intent": { "kind": "launch" } })
    );
    assert_eq!(m.json["continues"], true);
    assert!(
        take_stream(&link, &c, true, (0, 0, 1.0)).is_err(),
        "one Events per app"
    );
}

#[test]
fn an_app_opens_with_its_intent() {
    let link = Link::new("a.b", Path::new("/nonexistent"));
    assert!(link.send(&AppEvent::Open {
        intent: Intent::uri("x://y"),
    }));
    let (a, b) = UnixStream::pair().unwrap();
    take_stream(&link, &Connection::new(a), true, (0, 0, 1.0)).unwrap();
    assert_eq!(
        Connection::new(b).recv().unwrap().json["parameters"]["event"],
        serde_json::json!({ "kind": "open", "intent": { "kind": "uri", "uri": "x://y" } })
    );
}

/// Language events go only to an app that asked (GetLanguage), and
/// only when the language changes: older SDKs can't read them.
#[test]
fn language_events_only_once_asked() {
    use matte_ipc::app::Preferences;
    let link = Link::new("a.b", Path::new("/nonexistent"));
    let (a, b) = UnixStream::pair().unwrap();
    let c = Connection::new(a);
    take_stream(&link, &c, false, (1920, 1080, 1.0)).unwrap();
    let mut peer = Connection::new(b);
    let mut kind = || peer.recv().unwrap().json["parameters"]["event"].clone();
    assert_eq!(kind()["kind"], "resize");
    let prefs = |language: &str| {
        AppEvent::Preferences(Preferences {
            language: language.into(),
            ..Default::default()
        })
    };
    // Not asked: nothing.
    assert!(link.send(&prefs(matte_i18n::PSEUDO)));
    assert!(link.send(&AppEvent::Visible { visible: true }));
    assert_eq!(kind()["kind"], "visible");
    // Asked (as GetLanguage does, in English): told of a change, once.
    link.streams.lock().unwrap().language = Some("en".into());
    assert!(link.send(&prefs(matte_i18n::PSEUDO)));
    assert!(link.send(&prefs(matte_i18n::PSEUDO)));
    assert!(link.send(&AppEvent::Visible { visible: false }));
    let event = kind();
    assert_eq!(event["kind"], "language");
    assert_eq!(event["language"], matte_i18n::PSEUDO);
    assert_eq!(kind()["kind"], "visible");
}

/// A 4K screen: the shell's stage is 3840x2160 at scale 2, scale
/// already applied. The app is told that, not 7680x4320 (more than
/// `ui::MAX_WIDTH`: its surface was refused and it quit).
#[test]
fn resize_is_the_stage_in_pixels() {
    let link = Link::new("a.b", Path::new("/nonexistent"));
    let (a, b) = UnixStream::pair().unwrap();
    let c = Connection::new(a);
    take_stream(&link, &c, false, (3840, 2160, 2.0)).unwrap();
    let mut peer = Connection::new(b);
    let first = peer.recv().unwrap();
    assert_eq!(first.json["parameters"]["event"]["kind"], "resize");
    assert_eq!(first.json["parameters"]["event"]["width"], 3840);
    assert_eq!(first.json["parameters"]["event"]["height"], 2160);
    assert!(link.send(&AppEvent::Resize {
        width: 1920,
        height: 1080,
        scale: 1.0,
    }));
    let next = peer.recv().unwrap();
    assert_eq!(next.json["parameters"]["event"]["width"], 1920);
    assert_eq!(next.json["parameters"]["event"]["height"], 1080);
}

/// The SDK against these servers, over real sockets: a surface, sealed
/// buffers, a commit that becomes a frame, events both ways.
#[test]
fn sdk_end_to_end() {
    let dir = std::env::temp_dir().join(format!("matte-shell-sdk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let link = Arc::new(Link::new("com.example.player", &dir.join("no-appd")));
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let tx = Mutex::new(tx);
    let sink: Sink = Arc::new(move |u: Update| {
        let s = match u {
            Update::AppFrame { frame, .. } => format!(
                "frame {}x{} {:?}",
                frame.width(),
                frame.height(),
                &frame.as_bytes()[..4]
            ),
            Update::App { req, .. } => format!("{req:?}"),
            _ => "other".into(),
        };
        let _ = tx.lock().unwrap().send(s);
    });
    for api in ["ui", "lifecycle"] {
        let l = UnixListener::bind(dir.join(format!("{api}.sock"))).unwrap();
        let (link, sink) = (link.clone(), sink.clone());
        std::thread::spawn(move || accept_loop(&l, api, link, 7, (1920, 1080, 1.0), sink));
    }
    // The shell's first event, before the app listens: queued.
    link.send(&AppEvent::Open { intent: Intent::Launch });
    std::env::set_var("MATTE_API_DIR", &dir);
    let app = matte_sdk::App::connect().unwrap();
    let refused = app.send_intent(&matte_sdk::Intent::Launch);
    assert!(refused.is_err(), "only the system launches");
    let mut events = Vec::new();
    let next = || app.next_event().unwrap();
    // Both streams start: the open (queued) and the stage size.
    for _ in 0..2 {
        events.push(next());
    }
    assert!(events.contains(&matte_sdk::Event::Open(matte_sdk::Intent::Launch)), "{events:?}");
    assert!(
        events.contains(&matte_sdk::Event::Resize(1920, 1080)),
        "{events:?}"
    );
    let mut s = app.create_surface(320, 180).unwrap();
    s.buffer_mut(0)
        .chunks_mut(4)
        .for_each(|p| p.copy_from_slice(&[10, 20, 30, 255]));
    s.commit(0, &[]).unwrap();
    assert_eq!(rx.recv().unwrap(), "frame 320x180 [10, 20, 30, 255]");
    assert_eq!(next(), matte_sdk::Event::Released(0));
    // The next frame is asked for once one reached the screen.
    presented();
    assert_eq!(next(), matte_sdk::Event::Frame);
    presented();
    app.ready().unwrap();
    link.send(&AppEvent::Action {
        action: matte_ipc::proto::Action::Back,
        repeat: false,
    });
    assert_eq!(next(), matte_sdk::Event::Action("back".into()));
    app.request_quit().unwrap();
    assert_eq!(rx.recv().unwrap(), "Close");
    link.send(&AppEvent::Stop);
    assert_eq!(next(), matte_sdk::Event::Stop);
    // A second surface is refused; the first keeps working.
    assert!(app.create_surface(10, 10).is_err());
    s.commit(
        1,
        &[matte_sdk::Rect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        }],
    )
    .unwrap();
}

/// A launched app that exits leaves nothing behind in the shell: the
/// threads waiting on its sockets end, without another connection to wake
/// them (four threads and their sockets were once kept per launch).
#[test]
fn an_exited_app_leaves_no_threads() {
    let dir = std::env::temp_dir().join(format!("matte-shell-exit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let appd = UnixListener::bind(dir.join("appd.sock")).unwrap();
    let apis = ["lifecycle", "ui", "player", "notify"];
    // appd: the exits' connection first, then the launch, whose sockets
    // the app connects to.
    let run = dir.clone();
    let server = std::thread::spawn(move || {
        let mut exits = Connection::new(appd.accept().unwrap().0);
        assert_eq!(rpc::recv_request(&mut exits).unwrap().method, appd::EXITS);
        let mut c = Connection::new(appd.accept().unwrap().0);
        assert_eq!(rpc::recv_request(&mut c).unwrap().method, appd::LAUNCH);
        let listeners = apis.map(|a| UnixListener::bind(run.join(a)).unwrap());
        let reply = appd::LaunchReply {
            pid: 1,
            apis: apis.map(String::from).to_vec(),
        };
        let fds = listeners.each_ref().map(|l| l.as_fd());
        rpc::reply(&mut c, &reply, false, &fds).unwrap();
        exits
    });
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: Sink = Arc::new(move |u: Update| {
        if let Update::AppExited { ok, .. } = u {
            let _ = tx.lock().unwrap().send(ok);
        }
    });
    let id = "com.example.gone";
    let (_, link) = spawn(
        id,
        7,
        (1920, 1080, 1.0),
        None,
        sink,
        &dir.join("appd.sock"),
    )
    .unwrap();
    let mut exits = server.join().unwrap();
    let app = apis.map(|a| UnixStream::connect(dir.join(a)).unwrap());
    // It exits: its connections close, and appd says so.
    drop(app);
    let exit = appd::ExitReply {
        id: id.into(),
        code: Some(0),
        signal: None,
        oom: false,
    };
    rpc::reply(&mut exits, &exit, true, &[]).unwrap();
    assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap());
    // Every thread of the app holds its link: only this one is left.
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while Arc::strong_count(&link) > 1 && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(Arc::strong_count(&link), 1, "threads still wait for the app");
    assert!(
        UnixStream::connect(dir.join("ui")).is_err(),
        "its sockets are closed"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// player and notify over real sockets: a URL the player mustn't open,
/// toasts past the rate, playback news on the player's stream.
#[test]
fn media_apis_end_to_end() {
    let dir = std::env::temp_dir().join(format!("matte-shell-media-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let link = Arc::new(Link::new("com.example.player", &dir.join("no-appd")));
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let tx = Mutex::new(tx);
    let sink: Sink = Arc::new(move |u: Update| {
        if let Update::App { req, .. } = u {
            let _ = tx.lock().unwrap().send(format!("{req:?}"));
        }
    });
    for api in ["player", "notify", "music"] {
        let l = UnixListener::bind(dir.join(format!("{api}.sock"))).unwrap();
        let (link, sink) = (link.clone(), sink.clone());
        std::thread::spawn(move || accept_loop(&l, api, link, 7, (1920, 1080, 1.0), sink));
    }
    let mut p = Connection::connect(&dir.join("player.sock")).unwrap();
    let e = rpc::call::<_, Empty>(
        &mut p,
        player::PLAY,
        &player::Play {
            url: "file:///etc/shadow".into(),
            title: "x".into(),
            ..Default::default()
        },
        &[],
    )
    .unwrap_err();
    assert!(matches!(e, matte_api::CallError::Remote(f) if f.error == player::ERROR_BAD_URL));
    rpc::call::<_, Empty>(
        &mut p,
        player::PLAY,
        &player::Play {
            url: "https://example.org/v.mkv".into(),
            title: "Film".into(),
            ..Default::default()
        },
        &[],
    )
    .unwrap();
    assert!(rx
        .recv()
        .unwrap()
        .starts_with("Play(PlayRequest { url: \"https://example.org/v.mkv\""));

    let mut events = Connection::connect(&dir.join("player.sock")).unwrap();
    rpc::send_call(&mut events, player::EVENTS, &Empty {}, true, &[]).unwrap();
    // The stream is taken once its call is read: wait for it.
    for _ in 0..100 {
        if link.streams.lock().unwrap().player.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    link.send(&AppEvent::PlaybackEnded(matte_ipc::app::PlaybackResult {
        url: "https://example.org/v.mkv".into(),
        position_ms: 5000,
        duration_ms: 6000,
        finished: false,
        error: None,
    }));
    let ev: rpc::Reply<player::Event> = rpc::recv_reply(&mut events).unwrap();
    assert_eq!(ev.parameters.kind, player::EventKind::Ended);
    assert_eq!(
        (ev.parameters.position_ms, ev.parameters.finished),
        (5000, Some(false))
    );

    // Music has its own socket and its own news.
    let mut m = Connection::connect(&dir.join("music.sock")).unwrap();
    let play = |url: &str| music::Play {
        items: vec![music::Item {
            url: url.into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let e = rpc::call::<_, Empty>(&mut m, music::PLAY, &play("cdda:///dev/sr0?track=1"), &[])
        .unwrap_err();
    assert!(matches!(e, matte_api::CallError::Remote(f) if f.error == music::ERROR_BAD_URL));
    rpc::call::<_, Empty>(
        &mut m,
        music::PLAY,
        &play("https://example.org/a.flac"),
        &[],
    )
    .unwrap();
    assert!(rx.recv().unwrap().starts_with("PlayMusic("));
    let mut events = Connection::connect(&dir.join("music.sock")).unwrap();
    rpc::send_call(&mut events, music::EVENTS, &Empty {}, true, &[]).unwrap();
    for _ in 0..100 {
        if link.streams.lock().unwrap().music.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    link.send(&AppEvent::Music(MusicEvent::Progress {
        index: 2,
        position_ms: 10,
        duration_ms: 20,
        paused: false,
    }));
    let ev: rpc::Reply<music::Event> = rpc::recv_reply(&mut events).unwrap();
    assert_eq!(
        (ev.parameters.kind, ev.parameters.index),
        (music::EventKind::Progress, Some(2))
    );

    let mut n = Connection::connect(&dir.join("notify.sock")).unwrap();
    let toast = |n: &mut Connection, text: &str| {
        rpc::call::<_, Empty>(
            n,
            notify::NOTIFY,
            &notify::Notify {
                text: text.into(),
                tone: notify::Tone::Info,
                history: false,
            },
            &[],
        )
    };
    let long = "x".repeat(notify::MAX_TEXT + 1);
    assert!(toast(&mut n, &long).is_err());
    for _ in 0..notify::PER_MINUTE {
        toast(&mut n, "Signed in").unwrap();
    }
    let e = toast(&mut n, "again").unwrap_err();
    assert!(matches!(e, matte_api::CallError::Remote(f) if f.error == notify::ERROR_TOO_OFTEN));
    // Another interface on this socket isn't served.
    let e =
        rpc::call::<_, Empty>(&mut n, player::PLAY, &player::Play::default(), &[]).unwrap_err();
    assert!(matches!(e, matte_api::CallError::Remote(_)));
}

#[test]
fn audio_end_to_end() {
    use std::io::{Read, Write};
    let dir = std::env::temp_dir().join(format!("matte-shell-audio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let link = Arc::new(Link::new("dev.example.music", &dir.join("no-appd")));
    let (tx, rx) = std::sync::mpsc::channel::<AppRequest>();
    let tx = Mutex::new(tx);
    let sink: Sink = Arc::new(move |u: Update| {
        if let Update::App { req, .. } = u {
            let _ = tx.lock().unwrap().send(*req);
        }
    });
    let l = UnixListener::bind(dir.join("audio.sock")).unwrap();
    let (l2, s2) = (link.clone(), sink.clone());
    std::thread::spawn(move || accept_loop(&l, "audio", l2, 7, (1920, 1080, 1.0), s2));
    let start = audio::Start {
        rate: 48_000,
        channels: 2,
    };

    let mut a = Connection::connect(&dir.join("audio.sock")).unwrap();
    // What the shell says before the app listens waits for it.
    link.send(&AppEvent::Audio(matte_ipc::app::AudioEvent::Ended {
        error: Some("Something else is playing".into()),
    }));

    let mut events = Connection::connect(&dir.join("audio.sock")).unwrap();
    rpc::send_call(&mut events, audio::EVENTS, &Empty {}, true, &[]).unwrap();
    for _ in 0..100 {
        if link.streams.lock().unwrap().audio.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let r: rpc::Reply<audio::EventReply> = rpc::recv_reply(&mut events).unwrap();
    assert_eq!(
        r.parameters.event.error.as_deref(),
        Some("Something else is playing")
    );
    let mut again = Connection::connect(&dir.join("audio.sock")).unwrap();
    let e = rpc::call::<_, Empty>(&mut again, audio::EVENTS, &Empty {}, &[]).unwrap_err();
    assert!(matches!(e, matte_api::CallError::Remote(_)));

    rpc::call::<_, Empty>(&mut a, audio::START, &start, &[]).unwrap();
    assert_eq!(
        rx.recv().unwrap(),
        AppRequest::Audio(AudioRequest::Start {
            rate: 48_000,
            channels: 2
        })
    );
    let bad = audio::Start {
        rate: 1,
        channels: 2,
    };
    let e = rpc::call::<_, Empty>(&mut a, audio::START, &bad, &[]).unwrap_err();
    assert!(matches!(e, matte_api::CallError::Remote(f) if f.error == audio::ERROR_BAD_FORMAT));

    // The shell made its pipe and opened the player on it.
    let path = dir.join("audio-7-1.wav");
    let c = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    link.send(&AppEvent::Audio(matte_ipc::app::AudioEvent::Started {
        path: path.to_string_lossy().into_owned(),
    }));
    let p = path.clone();
    let player = std::thread::spawn(move || {
        let mut got = Vec::new();
        std::fs::File::open(&p)
            .unwrap()
            .read_to_end(&mut got)
            .unwrap();
        got
    });
    let r: rpc::Reply<audio::EventReply> = rpc::recv_reply(&mut events).unwrap();
    assert_eq!(r.parameters.event.kind, audio::EventKind::Started);
    let mut pipe = std::fs::File::from(r.fds.into_iter().next().unwrap());
    pipe.write_all(&audio::wav_header(48_000, 2)).unwrap();
    pipe.write_all(&[0, 1, 0, 1]).unwrap();
    drop(pipe);
    assert_eq!(player.join().unwrap().len(), 48);

    rpc::call::<_, Empty>(&mut a, audio::PAUSE, &Empty {}, &[]).unwrap();
    assert_eq!(rx.recv().unwrap(), AppRequest::Audio(AudioRequest::Pause));
    link.send(&AppEvent::Audio(matte_ipc::app::AudioEvent::Ended {
        error: None,
    }));
    let r: rpc::Reply<audio::EventReply> = rpc::recv_reply(&mut events).unwrap();
    assert_eq!(r.parameters.event.kind, audio::EventKind::Ended);
    // Another interface on this socket isn't served.
    let e =
        rpc::call::<_, Empty>(&mut a, player::PLAY, &player::Play::default(), &[]).unwrap_err();
    assert!(matches!(e, matte_api::CallError::Remote(_)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A connection's wakelock reaches the shell once per change, and goes
/// with the connection.
#[test]
fn a_wakelock_goes_with_its_connection() {
    use matte_api::wakelock::{self, Acquire, Kind};
    use matte_ipc::app::{Wakelock, WakelockRequest};
    let (a, b) = UnixStream::pair().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    let sink: Sink = Arc::new(move |u: Update| {
        if let Update::App { req, generation } = u {
            assert_eq!(generation, 7);
            if let AppRequest::Wakelock(WakelockRequest { kind, .. }) = *req {
                let _ = tx.lock().unwrap().send(kind);
            }
        }
    });
    let server = std::thread::spawn(move || serve_wakelock(b, 7, &sink));
    let mut c = Connection::new(a);
    let acquire = |c: &mut Connection, kind| {
        rpc::call::<_, Empty>(c, wakelock::ACQUIRE, &Acquire { kind }, &[]).unwrap();
    };
    acquire(&mut c, Kind::Screen);
    acquire(&mut c, Kind::Screen);
    acquire(&mut c, Kind::System);
    rpc::call::<_, Empty>(&mut c, wakelock::RELEASE, &Empty {}, &[]).unwrap();
    rpc::call::<_, Empty>(&mut c, wakelock::RELEASE, &Empty {}, &[]).unwrap();
    acquire(&mut c, Kind::Screen);
    let bad = serde_json::json!({ "kind": "forever" });
    assert!(rpc::call::<_, Empty>(&mut c, wakelock::ACQUIRE, &bad, &[]).is_err());
    // The app dies.
    drop(c);
    server.join().unwrap();
    assert_eq!(
        rx.iter().collect::<Vec<_>>(),
        [
            Some(Wakelock::Screen),
            Some(Wakelock::System),
            None,
            Some(Wakelock::Screen),
            None
        ]
    );
}
