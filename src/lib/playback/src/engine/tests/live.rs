//! Live channels: served as they come, kept to be paused (in memory or
//! on disk), over HLS.

use super::*;

/// Serve `ts` as a live channel does: at its pace, no length, joined
/// mid-stream. The first connection drops after `drop_after` bytes;
/// the next goes on a second of the stream later (what aired meanwhile
/// is missed).
fn serve_live(ts: Vec<u8>, secs: f64, drop_after: usize) -> String {
    use std::io::{BufRead, BufReader, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/live.ts", l.local_addr().unwrap());
    let rate = (ts.len() as f64 / secs) as usize;
    std::thread::spawn(move || {
        // Joined a little after a keyframe, on a packet boundary.
        let mut at = 188 * 50;
        for (n, s) in l.incoming().enumerate() {
            let Ok(mut s) = s else { return };
            for line in BufReader::new(s.try_clone().unwrap()).lines() {
                if line.map_or(true, |l| l.is_empty()) {
                    break;
                }
            }
            if n > 0 {
                at += rate / 188 * 188;
            }
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\n\r\n");
            let mut sent = 0;
            // A burst first, as a server's own buffer gives, then
            // tenths of a second at its pace.
            let chunk = rate / 10 / 188 * 188;
            while at < ts.len() {
                let n = if sent == 0 { chunk * 5 } else { chunk };
                let end = (at + n).min(ts.len());
                if s.write_all(&ts[at..end]).is_err() {
                    return;
                }
                sent += end - at;
                at = end;
                if n > 0 && sent >= drop_after && drop_after > 0 && at < ts.len() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if at >= ts.len() {
                return;
            }
        }
    });
    url
}

#[test]
fn a_live_stream_plays_as_it_comes_and_over_a_dropped_connection() {
    let dir = std::env::temp_dir().join(format!("matte-player-live-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("live.ts");
    // Timestamps far from 0, as a channel's are. Video only: ALSA's
    // null device takes all the sound queued at once and says none is
    // left to play, which runs the clock ahead of a stream that comes
    // at its own pace (a real device says how much it holds).
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=320x240:rate=25:duration=8")
        // Its headers at every keyframe, as a broadcast has them: the
        // stream is joined in the middle.
        .args(["-c:v", "libx264", "-g", "25", "-pix_fmt", "yuv420p"])
        .args(["-x264-params", "repeat-headers=1"])
        .args(["-output_ts_offset", "3600", "-f", "mpegts"])
        .arg(&path)
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        eprintln!("no ffmpeg CLI with libx264: skipped");
        return;
    }
    let ts = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    // Dropped about 2.5 s in.
    let url = serve_live(ts.clone(), 8.0, ts.len() * 25 / 80);
    let s = Session::open(
        &matte_ipc::PlayerInput::live(url, vec![]),
        Arc::new(|| false),
        Arc::new(|_| {}),
    )
    .unwrap();
    assert_eq!(s.info.duration_ms, 0, "a stream has no length");
    let (s, showing) = start(s);
    std::thread::sleep(Duration::from_millis(1500));
    let early = showing.shown.load(Ordering::Relaxed);
    assert!(early >= 20, "{early} frames shown in 1.5 s");
    // Past the dropped connection: it goes on.
    std::thread::sleep(Duration::from_millis(3000));
    let later = showing.shown.load(Ordering::Relaxed);
    assert!(
        later >= early + 40,
        "{later} frames shown after {early}: stuck after the connection dropped"
    );
    showing.stop(s);
}

/// An endless-looking MPEG-TS of `secs` (video only, see below), its
/// timestamps far from 0 as a channel's are.
fn live_ts(name: &str, secs: u32) -> Option<Vec<u8>> {
    let dir = std::env::temp_dir().join(format!("matte-player-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("live.ts");
    let ok = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size=320x240:rate=25:duration={secs}"))
        .args(["-c:v", "libx264", "-g", "25", "-pix_fmt", "yuv420p"])
        .args(["-x264-params", "repeat-headers=1"])
        .args(["-output_ts_offset", "3600", "-f", "mpegts"])
        .arg(&path)
        .status()
        .is_ok_and(|s| s.success());
    let ts = std::fs::read(&path).ok();
    let _ = std::fs::remove_dir_all(&dir);
    if !ok {
        eprintln!("no ffmpeg CLI with libx264: skipped");
        return None;
    }
    ts
}

/// A live channel at `url`, kept as `keep` says; the notices it gives
/// are gathered.
fn open_kept(url: String, keep: timeshift::Config) -> (Session, Arc<Mutex<Vec<String>>>) {
    let notices = Arc::new(Mutex::new(Vec::new()));
    let n = notices.clone();
    let s = Session::open_kept(
        &matte_ipc::PlayerInput::live(url, vec![]),
        Arc::new(|| false),
        Arc::new(move |ev| {
            if let PlayerEvent::Notice { message } = ev {
                n.lock().unwrap().push(message);
            }
        }),
        false,
        Some(keep),
    )
    .unwrap();
    (s, notices)
}

fn ram(max_bytes: u64, secs: u64) -> timeshift::Config {
    timeshift::Config {
        store: timeshift::Store::Ram,
        max_bytes,
        max_age: Duration::from_secs(secs),
    }
}

/// How far behind live it plays, in seconds.
fn behind(s: &Session) -> f64 {
    s.timeshift_status().unwrap().0 as f64 / 1000.0
}

/// Frames shown over `ms`.
fn shown_over(showing: &Showing, ms: u64) -> u64 {
    let a = showing.shown.load(Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(ms));
    showing.shown.load(Ordering::Relaxed) - a
}

#[test]
fn live_tv_pauses_rewinds_and_goes_back_to_live() {
    // Video only: see the test above about ALSA's null device.
    let Some(ts) = live_ts("pause", 30) else {
        return;
    };
    let url = serve_live(ts, 30.0, 0);
    let (s, _) = open_kept(url, ram(256 << 20, 600));
    let (mut s, showing) = start(s);
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(behind(&s), 0.0, "live");
    // Paused 3 s: nothing shown, the channel still kept.
    s.pause();
    assert!(s.sh.timeshift.as_ref().unwrap().armed());
    std::thread::sleep(Duration::from_millis(300));
    assert!(shown_over(&showing, 2700) <= 1, "paused");
    s.play();
    assert!(
        shown_over(&showing, 1500) >= 25,
        "goes on from where it was"
    );
    let b = behind(&s);
    assert!((2.0..4.5).contains(&b), "about 3 s behind live: {b}");
    // 5 s further back, then forward again.
    s.seek_live(8000);
    assert!(shown_over(&showing, 1500) >= 25, "plays after a seek back");
    let b = behind(&s);
    assert!((6.5..9.5).contains(&b), "about 8 s behind live: {b}");
    s.seek_live(4000);
    assert!(
        shown_over(&showing, 1500) >= 25,
        "plays after a seek forward"
    );
    let b = behind(&s);
    assert!((2.5..5.5).contains(&b), "about 4 s behind live: {b}");
    // Back to live.
    s.seek_live(0);
    assert!(shown_over(&showing, 1500) >= 25, "plays at live");
    assert_eq!(behind(&s), 0.0);
    assert!(
        s.timeshift_status().unwrap().1 >= 8000,
        "kept since the pause"
    );
    showing.stop(s);
}

#[test]
fn a_pause_longer_than_what_is_kept_plays_from_the_oldest_part() {
    let Some(ts) = live_ts("pushed", 30) else {
        return;
    };
    let url = serve_live(ts, 30.0, 0);
    // Three seconds kept.
    let (s, notices) = open_kept(url, ram(256 << 20, 3));
    let (mut s, showing) = start(s);
    std::thread::sleep(Duration::from_millis(1500));
    s.pause();
    std::thread::sleep(Duration::from_millis(6000));
    s.play();
    assert!(
        notices
            .lock()
            .unwrap()
            .iter()
            .any(|n| n.contains("Paused longer")),
        "{:?}",
        notices.lock().unwrap()
    );
    assert!(shown_over(&showing, 1500) >= 25, "plays on");
    let (b, w) = s.timeshift_status().unwrap();
    assert!(b <= w && w <= 4000, "within what is kept: {b} of {w}");
    showing.stop(s);
}

#[test]
fn live_tv_paused_on_disk() {
    let Some(ts) = live_ts("disk", 20) else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("matte-player-ts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let url = serve_live(ts, 20.0, 0);
    let (s, _) = open_kept(
        url,
        timeshift::Config {
            store: timeshift::Store::Disk(dir.clone()),
            max_bytes: 64 << 20,
            max_age: Duration::from_secs(600),
        },
    );
    let (mut s, showing) = start(s);
    std::thread::sleep(Duration::from_millis(1500));
    let files = || std::fs::read_dir(&dir).map_or(0, |d| d.count());
    assert_eq!(files(), 0, "nothing on disk until paused");
    s.pause();
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(files(), 1);
    s.play();
    assert!(shown_over(&showing, 1500) >= 25, "plays from the file");
    let b = behind(&s);
    assert!((1.0..3.5).contains(&b), "about 2 s behind live: {b}");
    showing.stop(s);
    assert_eq!(files(), 0, "removed with the session");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A live HLS channel as IPTV services serve it: ffmpeg's segments
/// (AES-128, a second each) published one a second in a window of
/// five, behind a master playlist at an address that doesn't end in
/// .m3u8 and isn't sent as a playlist.
fn serve_hls(dir: &std::path::Path) -> String {
    use std::io::{BufRead, BufReader, Write};
    let playlist = std::fs::read_to_string(dir.join("all.m3u8")).unwrap();
    let mut key_line = String::new();
    let mut segs: Vec<(String, String)> = Vec::new(); // (EXTINF line, file)
    let mut inf = String::new();
    // What comes before a segment and goes with it: a discontinuity, an
    // initialisation section.
    let mut before = String::new();
    for l in playlist.lines() {
        if l.starts_with("#EXT-X-KEY") || l.starts_with("#EXT-X-TWITCH-") {
            key_line.push_str(&format!("{l}\n"));
        } else if l.starts_with("#EXT-X-DISCONTINUITY") || l.starts_with("#EXT-X-MAP") {
            before.push_str(&format!("{l}\n"));
        } else if l.starts_with("#EXTINF") {
            inf = format!("{}{l}", std::mem::take(&mut before));
        } else if !l.starts_with('#') && !l.is_empty() {
            segs.push((inf.clone(), l.to_string()));
        }
    }
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/live/dir", l.local_addr().unwrap());
    let t0 = Instant::now();
    let dir = dir.to_path_buf();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let mut path = String::new();
            for (i, line) in BufReader::new(s.try_clone().unwrap()).lines().enumerate() {
                let Ok(line) = line else { return };
                if line.is_empty() {
                    break;
                }
                if i == 0 {
                    path = line.split(' ').nth(1).unwrap_or("").to_string();
                }
            }
            // Four segments out when joined, then one a second.
            let out = (t0.elapsed().as_secs() as usize + 4).min(segs.len());
            let first = out.saturating_sub(5);
            let body: Vec<u8> = match path.as_str() {
                "/live/dir" => b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=300000,RESOLUTION=320x240\nmedia/chunks\n".to_vec(),
                "/live/media/chunks" => {
                    let mut p = format!(
                        "#EXTM3U\n#EXT-X-VERSION:6\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:{first}\n{key_line}"
                    );
                    for (inf, f) in &segs[first..out] {
                        p.push_str(&format!("{inf}\n../{f}\n"));
                    }
                    p.into_bytes()
                }
                other => match std::fs::read(dir.join(other.trim_start_matches('/').trim_start_matches("live/"))) {
                    Ok(b) => b,
                    Err(_) => {
                        let _ = s.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n");
                        continue;
                    }
                },
            };
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(&body);
        }
    });
    url
}

#[test]
fn a_live_hls_channel_plays_from_its_segments() {
    let dir = std::env::temp_dir().join(format!("matte-player-hls-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("key.bin"), [9u8; 16]).unwrap();
    std::fs::write(
        dir.join("keyinfo"),
        format!("/live/key.bin\n{}\n", dir.join("key.bin").display()),
    )
    .unwrap();
    let ok = std::process::Command::new("ffmpeg")
        .current_dir(&dir)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=320x240:rate=25:duration=20")
        // No sound: ALSA's null device would run the clock ahead of
        // a live stream (see the test above).
        .args(["-c:v", "libx264", "-g", "25", "-pix_fmt", "yuv420p"])
        .args(["-f", "hls", "-hls_time", "1", "-hls_list_size", "0"])
        .args([
            "-hls_key_info_file",
            "keyinfo",
            "-hls_segment_filename",
            "s%03d.ts",
        ])
        .arg("all.m3u8")
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        eprintln!("no ffmpeg CLI with libx264: skipped");
        return;
    }
    let url = serve_hls(&dir);
    let s = Session::open(
        &matte_ipc::PlayerInput::live(url, vec![]),
        Arc::new(|| false),
        Arc::new(|_| {}),
    )
    .unwrap();
    assert_eq!(s.info.duration_ms, 0, "live: no length");
    assert!(s.sh.live);
    assert_eq!(s.info.width, 320, "decrypted and demuxed");
    let (s, showing) = start(s);
    std::thread::sleep(Duration::from_millis(2000));
    let early = showing.shown.load(Ordering::Relaxed);
    assert!(early >= 25, "{early} frames shown in 2 s");
    // Past the segments there were when it was joined: the playlist
    // was reloaded, the new ones read.
    std::thread::sleep(Duration::from_millis(4000));
    let later = showing.shown.load(Ordering::Relaxed);
    assert!(
        later >= early + 60,
        "{later} frames shown after {early}: stuck"
    );
    // Paused: the segments still come, and it goes on from there.
    let mut s = s;
    s.pause();
    std::thread::sleep(Duration::from_millis(3000));
    s.play();
    assert!(shown_over(&showing, 1500) >= 25, "goes on after a pause");
    let b = behind(&s);
    assert!((1.5..5.0).contains(&b), "about 3 s behind live: {b}");
    s.seek_live(0);
    assert!(shown_over(&showing, 1500) >= 25, "plays at live");
    showing.stop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Files of `dir` over HTTP, by range and HEAD as CDNs serve them.
fn serve_files(dir: &std::path::Path) -> String {
    serve_files_slowly(dir, None)
}

/// The same, the files under `slow.0` sent at `slow.1` b/s, counting
/// the others asked for in `slow.2`.
fn serve_files_slowly(
    dir: &std::path::Path,
    slow: Option<(&'static str, u64, Arc<AtomicU64>)>,
) -> String {
    use std::io::{BufRead, BufReader, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let dir = dir.to_path_buf();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let (dir, slow) = (dir.clone(), slow.clone());
            std::thread::spawn(move || {
                let (mut method, mut path, mut from) = (String::new(), String::new(), None);
                for (i, line) in BufReader::new(s.try_clone().unwrap()).lines().enumerate() {
                    let Ok(line) = line else { return };
                    if line.is_empty() {
                        break;
                    }
                    if i == 0 {
                        let mut w = line.split(' ');
                        method = w.next().unwrap_or("").to_string();
                        path = w.next().unwrap_or("").to_string();
                    }
                    if let Some(r) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        from = r.split('-').next().and_then(|a| a.parse::<usize>().ok());
                    }
                }
                let Ok(body) = std::fs::read(dir.join(path.trim_start_matches('/'))) else {
                    let _ = s.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n");
                    return;
                };
                let total = body.len();
                let (status, part, range) = match from {
                    Some(a) if a >= total => {
                        let _ = write!(s, "HTTP/1.1 416 No\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\n\r\n");
                        return;
                    }
                    Some(a) => (
                        "206 Partial",
                        &body[a..],
                        format!("Content-Range: bytes {a}-{}/{total}\r\n", total - 1),
                    ),
                    None => ("200 OK", &body[..], String::new()),
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{range}Connection: close\r\n\r\n",
                    part.len()
                );
                if method != "HEAD" {
                    if let Some((prefix, bps, others)) = &slow {
                        if path.starts_with(prefix) {
                            let ms = part.len() as u64 * 8 * 1000 / bps;
                            std::thread::sleep(Duration::from_millis(ms));
                        } else if path.ends_with(".ts") {
                            others.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    let _ = s.write_all(part);
                }
            });
        }
    });
    base
}

#[test]
fn an_hls_recording_has_its_length_and_seeks() {
    let dir = std::env::temp_dir().join(format!("matte-player-vod-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ok = std::process::Command::new("ffmpeg")
        .current_dir(&dir)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=320x240:rate=25:duration=30")
        // No sound: ALSA's null device takes it as fast as it comes, and
        // the clock would run to the end.
        .args(["-c:v", "libx264", "-g", "50", "-pix_fmt", "yuv420p"])
        .args(["-f", "hls", "-hls_time", "4", "-hls_playlist_type", "vod"])
        .args(["-hls_segment_filename", "s%03d.ts"])
        .arg("index.m3u8")
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        eprintln!("no ffmpeg CLI with libx264: skipped");
        return;
    }
    let url = format!("{}/index.m3u8", serve_files(&dir));
    let s = Session::open(
        &matte_ipc::PlayerInput::container(url, vec![]),
        Arc::new(|| false),
        Arc::new(|_| {}),
    )
    .unwrap();
    assert!(!s.sh.live, "a recording, not live");
    assert!(
        (29_000..=31_000).contains(&s.info.duration_ms),
        "{} ms",
        s.info.duration_ms
    );
    assert_eq!(s.info.width, 320);
    let (mut s, showing) = start(s);
    assert!(shown_over(&showing, 1500) >= 25, "plays");
    for at in [21_000, 6_000] {
        s.seek(at);
        assert!(
            wait(|| s.position_ms() >= at + 500),
            "from {at} ms: at {} ms",
            s.position_ms()
        );
        let p = s.position_ms();
        assert!(p < at + 3000, "{p} ms after a seek to {at}");
        assert!(shown_over(&showing, 1000) >= 15, "plays from {at} ms");
    }
    showing.stop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_hls_recording_comes_down_to_a_smaller_picture_and_plays_on() {
    let dir = std::env::temp_dir().join(format!("matte-player-vod-abr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (v, size, rate) in [("hi", "640x480", "4M"), ("lo", "160x120", "150k")] {
        std::fs::create_dir_all(dir.join(v)).unwrap();
        let ok = std::process::Command::new("ffmpeg")
            .current_dir(dir.join(v))
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size={size}:rate=25:duration=20"))
            .args(["-vf", "noise=alls=60:allf=t"])
            .args(["-c:v", "libx264", "-g", "25", "-pix_fmt", "yuv420p"])
            // Key frames at the same times in both: segments that line up.
            .args([
                "-sc_threshold",
                "0",
                "-force_key_frames",
                "expr:gte(t,n_forced*2)",
            ])
            .args([
                "-b:v", rate, "-minrate", rate, "-maxrate", rate, "-bufsize", rate,
            ])
            .args(["-f", "hls", "-hls_time", "2", "-hls_playlist_type", "vod"])
            .args(["-hls_segment_filename", "s%03d.ts", "index.m3u8"])
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            eprintln!("no ffmpeg CLI with libx264: skipped");
            return;
        }
    }
    std::fs::write(
        dir.join("master.m3u8"),
        "#EXTM3U\n\
         #EXT-X-STREAM-INF:BANDWIDTH=4000000,RESOLUTION=640x480\nhi/index.m3u8\n\
         #EXT-X-STREAM-INF:BANDWIDTH=200000,RESOLUTION=160x120\nlo/index.m3u8\n",
    )
    .unwrap();
    let lo_asked = Arc::new(AtomicU64::new(0));
    // 3 Mb/s: less than 1.2 times the 4 Mb/s variant.
    let base = serve_files_slowly(&dir, Some(("/hi/", 3_000_000, lo_asked.clone())));
    let s = Session::open(
        &matte_ipc::PlayerInput::container(format!("{base}/master.m3u8"), vec![]),
        Arc::new(|| false),
        Arc::new(|_| {}),
    )
    .unwrap();
    assert!(!s.sh.live, "a recording");
    assert_eq!(s.info.width, 640, "the best first");
    let (s, showing) = start(s);
    assert!(
        wait(|| lo_asked.load(Ordering::Relaxed) > 0),
        "the smaller variant read"
    );
    std::thread::sleep(Duration::from_millis(2000));
    assert!(
        shown_over(&showing, 2000) >= 30,
        "plays on after the change"
    );
    showing.stop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A live channel in two variants, `hi/` and `lo/` of `dir` (ffmpeg's
/// segments, a second each, published one a second in a window of five):
/// `hi`'s segments come at `hi_bps`, as on a network too slow for them.
/// Counts the `lo` segments asked for.
fn serve_two_variants(dir: &std::path::Path, hi_bps: u64, lo_asked: Arc<AtomicU64>) -> String {
    use std::io::{BufRead, BufReader, Write};
    let segs = |v: &str| -> Vec<(String, String)> {
        let text = std::fs::read_to_string(dir.join(v).join("all.m3u8")).unwrap();
        let mut out = Vec::new();
        let mut inf = String::new();
        for l in text.lines() {
            if l.starts_with("#EXTINF") {
                inf = l.to_string();
            } else if !l.starts_with('#') && !l.is_empty() {
                out.push((inf.clone(), l.to_string()));
            }
        }
        out
    };
    let (hi, lo) = (segs("hi"), segs("lo"));
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/live/master.m3u8", l.local_addr().unwrap());
    let t0 = Instant::now();
    let dir = dir.to_path_buf();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let (dir, hi, lo, lo_asked) = (dir.clone(), hi.clone(), lo.clone(), lo_asked.clone());
            std::thread::spawn(move || {
                let mut path = String::new();
                for (i, line) in BufReader::new(s.try_clone().unwrap()).lines().enumerate() {
                    let Ok(line) = line else { return };
                    if line.is_empty() {
                        break;
                    }
                    if i == 0 {
                        path = line.split(' ').nth(1).unwrap_or("").to_string();
                    }
                }
                let out = (t0.elapsed().as_secs() as usize + 4).min(hi.len());
                let first = out.saturating_sub(5);
                let playlist = |segs: &[(String, String)]| {
                    let mut p = format!(
                        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:{first}\n"
                    );
                    for (inf, f) in &segs[first..out] {
                        p.push_str(&format!("{inf}\n{f}\n"));
                    }
                    p.into_bytes()
                };
                let body: Vec<u8> = match path.as_str() {
                    "/live/master.m3u8" => b"#EXTM3U\n\
                        #EXT-X-STREAM-INF:BANDWIDTH=4000000,RESOLUTION=640x480\nhi/index.m3u8\n\
                        #EXT-X-STREAM-INF:BANDWIDTH=200000,RESOLUTION=160x120\nlo/index.m3u8\n"
                        .to_vec(),
                    "/live/hi/index.m3u8" => playlist(&hi),
                    "/live/lo/index.m3u8" => playlist(&lo),
                    other => {
                        let rel = other.trim_start_matches("/live/");
                        if rel.starts_with("lo/") {
                            lo_asked.fetch_add(1, Ordering::Relaxed);
                        }
                        match std::fs::read(dir.join(rel)) {
                            Ok(b) => {
                                if rel.starts_with("hi/") {
                                    let ms = b.len() as u64 * 8 * 1000 / hi_bps;
                                    std::thread::sleep(Duration::from_millis(ms));
                                }
                                b
                            }
                            Err(_) => {
                                let _ =
                                    s.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n");
                                return;
                            }
                        }
                    }
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(&body);
            });
        }
    });
    url
}

#[test]
fn a_live_hls_channel_comes_down_to_a_smaller_picture_and_plays_on() {
    let dir = std::env::temp_dir().join(format!("matte-player-abr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (v, size, rate) in [("hi", "640x480", "4M"), ("lo", "160x120", "150k")] {
        std::fs::create_dir_all(dir.join(v)).unwrap();
        let ok = std::process::Command::new("ffmpeg")
            .current_dir(dir.join(v))
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size={size}:rate=25:duration=20"))
            // Noise, so that the picture takes the bit rate asked.
            .args(["-vf", "noise=alls=60:allf=t"])
            .args(["-c:v", "libx264", "-g", "25", "-pix_fmt", "yuv420p"])
            .args([
                "-b:v", rate, "-minrate", rate, "-maxrate", rate, "-bufsize", rate,
            ])
            .args(["-f", "hls", "-hls_time", "1", "-hls_list_size", "0"])
            .args(["-hls_segment_filename", "s%03d.ts", "all.m3u8"])
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            eprintln!("no ffmpeg CLI with libx264: skipped");
            return;
        }
    }
    let lo_asked = Arc::new(AtomicU64::new(0));
    // 3 Mb/s: less than 1.2 times the 4 Mb/s variant.
    let url = serve_two_variants(&dir, 3_000_000, lo_asked.clone());
    let s = Session::open(
        &matte_ipc::PlayerInput::live(url, vec![]),
        Arc::new(|| false),
        Arc::new(|_| {}),
    )
    .unwrap();
    assert_eq!(s.info.width, 640, "the best first");
    let (s, showing) = start(s);
    std::thread::sleep(Duration::from_millis(1000));
    assert!(
        lo_asked.load(Ordering::Relaxed) > 0,
        "the smaller variant read"
    );
    // Past the change of size: it plays on.
    std::thread::sleep(Duration::from_millis(3000));
    assert!(
        shown_over(&showing, 2000) >= 30,
        "plays on after the change"
    );
    showing.stop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `args` for ffmpeg in `dir`: false if there is no ffmpeg CLI with
/// libx264.
fn ffmpeg(dir: &std::path::Path, args: &[impl AsRef<std::ffi::OsStr>]) -> bool {
    std::process::Command::new("ffmpeg")
        .current_dir(dir)
        .args(["-v", "error", "-y"])
        .args(args)
        .status()
        .is_ok_and(|s| s.success())
}

#[test]
fn a_live_hls_channel_plays_on_through_an_ad() {
    let dir = std::env::temp_dir().join(format!("matte-player-ad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // As Twitch sends them: the channel in fragmented MP4, and an ad of
    // another size and rate with an initialisation section of its own and
    // times that start over, spliced in between discontinuities.
    let fmp4 = |init: &str, segment: &str| {
        [
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-f",
            "hls",
            "-hls_time",
            "1",
            "-hls_list_size",
            "0",
            "-hls_segment_type",
            "fmp4",
            "-hls_fmp4_init_filename",
            init,
            "-hls_segment_filename",
            segment,
        ]
        .map(String::from)
        .to_vec()
    };
    let args = |source: &str, gop: &str, init: &str, segment: &str, out: &str| {
        let mut a = ["-f", "lavfi", "-i", source, "-g", gop]
            .map(String::from)
            .to_vec();
        a.extend(fmp4(init, segment));
        a.push(out.into());
        a
    };
    let made = ffmpeg(
        &dir,
        &args(
            "testsrc2=size=320x240:rate=25:duration=24",
            "25",
            "main.mp4",
            "m%03d.m4s",
            "main.m3u8",
        ),
    ) && ffmpeg(
        &dir,
        &args(
            "smptebars=size=640x360:rate=30:duration=3",
            "30",
            "ad.mp4",
            "a%03d.m4s",
            "ad.m3u8",
        ),
    );
    if !made {
        eprintln!("no ffmpeg CLI with libx264: skipped");
        return;
    }
    // Nor do Twitch's segments index themselves: without a size, FFmpeg
    // would read the live stream on to its end before opening it.
    for e in std::fs::read_dir(&dir).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_some_and(|x| x == "m4s") {
            let b = std::fs::read(&path).unwrap();
            let (mut at, mut kept) = (0, Vec::new());
            while at + 8 <= b.len() {
                let size = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
                if &b[at + 4..at + 8] != b"sidx" {
                    kept.extend_from_slice(&b[at..at + size]);
                }
                at += size;
            }
            std::fs::write(&path, kept).unwrap();
        }
    }
    let segs = |name: &str, title: &str| -> Vec<String> {
        let text = std::fs::read_to_string(dir.join(name)).unwrap();
        let mut out = Vec::new();
        let mut inf = String::new();
        for l in text.lines() {
            if let Some(d) = l.strip_prefix("#EXTINF:") {
                inf = format!("#EXTINF:{},{title}", d.trim_end_matches(','));
            } else if !l.starts_with('#') && !l.is_empty() {
                out.push(format!("{inf}\n{l}"));
            }
        }
        out
    };
    let (main, ad) = (segs("main.m3u8", "live"), segs("ad.m3u8", "Amazon|1"));
    let mut all = "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-TWITCH-ELAPSED-SECS:0.000\n#EXT-X-MAP:URI=\"../main.mp4\"\n".to_string();
    for s in &main[..6] {
        all.push_str(&format!("{s}\n"));
    }
    all.push_str("#EXT-X-DISCONTINUITY\n#EXT-X-MAP:URI=\"../ad.mp4\"\n");
    for s in &ad {
        all.push_str(&format!("{s}\n"));
    }
    all.push_str("#EXT-X-DISCONTINUITY\n#EXT-X-MAP:URI=\"../main.mp4\"\n");
    for s in &main[6 + ad.len()..] {
        all.push_str(&format!("{s}\n"));
    }
    std::fs::write(dir.join("all.m3u8"), all).unwrap();
    let url = serve_hls(&dir);
    let opening = Instant::now();
    let s = Session::open(
        &matte_ipc::PlayerInput::live(url, vec![]),
        Arc::new(|| false),
        Arc::new(|_| {}),
    )
    .unwrap();
    let opened = opening.elapsed();
    assert!(opened < Duration::from_secs(3), "opened in {opened:?}");
    assert_eq!(s.info.duration_ms, 0, "live: no length");
    let (s, showing) = start(s);
    // The ad is left out: the channel stands still at most for as long as
    // it lasts, then plays on.
    let mut each = Vec::new();
    for _ in 0..16 {
        each.push(shown_over(&showing, 1000));
    }
    // A stop of 3 s spans four seconds of the count when it doesn't start
    // on one.
    let stopped = each.iter().filter(|n| **n == 0).count();
    let short = each.iter().filter(|n| **n < 15).count();
    assert!(
        stopped <= 3 && short <= 4,
        "frames shown each second: {each:?}"
    );
    assert!(
        each[10..].iter().all(|n| *n >= 15),
        "plays on after it: {each:?}"
    );
    showing.stop(s);
    let _ = std::fs::remove_dir_all(&dir);
}
