use super::*;
use aes::cipher::BlockEncryptMut;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

fn base() -> url::Url {
    url::Url::parse("http://h/live/index.m3u8?t=1").unwrap()
}

#[test]
fn a_master_playlist_and_the_variant_chosen() {
    let text = "#EXTM3U\n\
        #EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",NAME=\"English\",URI=\"audio/en.m3u8\"\n\
        #EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360,CODECS=\"avc1.4d401e,mp4a.40.2\"\n\
        low/index.m3u8\n\
        #EXT-X-STREAM-INF:BANDWIDTH=5000000,RESOLUTION=1920x1080,CODECS=\"avc1.640028,mp4a.40.2\"\n\
        https://cdn/hd.m3u8\n\
        #EXT-X-STREAM-INF:BANDWIDTH=9000000,RESOLUTION=1920x1080,AUDIO=\"aud\"\n\
        demuxed.m3u8\n\
        #EXT-X-STREAM-INF:BANDWIDTH=40000000,RESOLUTION=7680x4320\n\
        8k.m3u8\n";
    let Playlist::Master(v) = parse(text, &base()).unwrap() else {
        panic!("a master playlist")
    };
    assert_eq!(v.len(), 4);
    assert_eq!(v[0].uri, "http://h/live/low/index.m3u8");
    assert_eq!(v[0].resolution, Some((640, 360)));
    assert!(v[2].separate_audio);
    assert_eq!(
        choose(&v).unwrap().uri,
        "https://cdn/hd.m3u8",
        "the best with its sound, up to 2160 lines"
    );
}

#[test]
fn a_media_playlist_with_keys_ranges_and_an_end() {
    let text =
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:4\n#EXT-X-MEDIA-SEQUENCE:100\n\
        #EXT-X-MAP:URI=\"init.mp4\"\n\
        #EXTINF:4.0,\nseg100.m4s\n\
        #EXT-X-KEY:METHOD=AES-128,URI=\"https://k/key\",IV=0x0102\n\
        #EXT-X-BYTERANGE:1000@0\n#EXTINF:3.5,title\nall.ts\n\
        #EXT-X-BYTERANGE:500\n#EXT-X-DISCONTINUITY\n#EXTINF:4,\nall.ts\n\
        #EXT-X-KEY:METHOD=NONE\n#EXTINF:4,\n/abs/s103.ts\n#EXT-X-ENDLIST\n";
    let Playlist::Media(m) = parse(text, &base()).unwrap() else {
        panic!("a media playlist")
    };
    assert_eq!(m.target_duration, 4.0);
    assert!(m.ended);
    let s = &m.segments;
    assert_eq!(s.len(), 4);
    assert_eq!((s[0].sequence, s[3].sequence), (100, 103));
    assert_eq!(s[0].map.as_ref().unwrap().0, "http://h/live/init.mp4");
    assert_eq!(s[0].key, None);
    let k = s[1].key.as_ref().unwrap();
    assert_eq!(k.uri, "https://k/key");
    assert_eq!(k.iv.unwrap()[14..], [1, 2]);
    assert_eq!(s[1].range, Some((1000, 0)));
    assert_eq!(s[2].range, Some((500, 1000)), "after the last range");
    assert!(s[2].discontinuity && !s[1].discontinuity);
    assert_eq!((s[1].title.as_str(), s[2].title.as_str()), ("title", ""));
    assert!(
        !m.twitch && !s[1].is_twitch_ad(&m),
        "a title isn't an ad but on Twitch"
    );
    assert_eq!(s[3].key, None);
    assert_eq!(s[3].uri, "http://h/abs/s103.ts");
    assert!(is_playlist(b"\xEF\xBB\xBF  #EXTM3U\n"));
    assert!(!is_playlist(b"\x47\x40\x00"));
    assert!(is_playlist_url("http://x/a/Index.M3U8?token=1"));
    assert!(!is_playlist_url("http://x/live.ts"));
}

const KEY: [u8; 16] = [7; 16];

fn segment(seq: u64) -> Vec<u8> {
    (0..10_000u32)
        .map(|i| (seq as u32 * 31 + i) as u8)
        .collect()
}

/// A live channel: segment n is published at second n / 4 (four a
/// second), the playlist keeps the last five; odd segments are
/// AES-128 with the sequence as IV. Needs "X-Key: k".
fn serve_live(ranged: Arc<AtomicBool>) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/live/index.m3u8", l.local_addr().unwrap());
    let t0 = Instant::now();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let ranged = ranged.clone();
            std::thread::spawn(move || {
                let mut path = String::new();
                let mut key = false;
                for (i, line) in BufReader::new(s.try_clone().unwrap()).lines().enumerate() {
                    let Ok(line) = line else { return };
                    if line.is_empty() {
                        break;
                    }
                    if i == 0 {
                        path = line.split(' ').nth(1).unwrap_or("").to_string();
                    }
                    let low = line.to_ascii_lowercase();
                    key |= low == "x-key: k";
                    if low.starts_with("range:") {
                        ranged.store(true, Ordering::SeqCst);
                    }
                }
                if !key {
                    let _ = s.write_all(b"HTTP/1.1 403 No\r\nContent-Length: 0\r\n\r\n");
                    return;
                }
                let now = (t0.elapsed().as_millis() / 250) as u64 + 10;
                let body: Vec<u8> = if path.ends_with(".m3u8") {
                    let first = now.saturating_sub(4);
                    let mut p = format!(
                        "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:{first}\n"
                    );
                    for n in first..=now {
                        if n % 2 == 1 {
                            p.push_str("#EXT-X-KEY:METHOD=AES-128,URI=\"/key\"\n");
                        } else {
                            p.push_str("#EXT-X-KEY:METHOD=NONE\n");
                        }
                        p.push_str(&format!("#EXTINF:0.25,\nseg/{n}.ts\n"));
                    }
                    p.into_bytes()
                } else if path == "/key" {
                    KEY.to_vec()
                } else if let Some(n) = path
                    .strip_prefix("/live/seg/")
                    .and_then(|p| p.strip_suffix(".ts"))
                {
                    let n: u64 = n.parse().unwrap();
                    let plain = segment(n);
                    if n % 2 == 1 {
                        let mut iv = [0u8; 16];
                        iv[8..].copy_from_slice(&n.to_be_bytes());
                        let mut buf = plain.clone();
                        buf.resize(plain.len() + 16, 0);
                        cbc::Encryptor::<aes::Aes128>::new(&KEY.into(), &iv.into())
                            .encrypt_padded_mut::<Pkcs7>(&mut buf, plain.len())
                            .unwrap()
                            .to_vec()
                    } else {
                        plain
                    }
                } else {
                    let _ = s.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n");
                    return;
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
fn a_live_channel_is_read_from_near_its_end_decrypted_and_reloaded() {
    let ranged = Arc::new(AtomicBool::new(false));
    let url = serve_live(ranged.clone());
    let headers = vec![("X-Key".to_string(), "k".to_string())];
    let mut s = Stream::open(&url, headers, Arc::new(|| false), Config::default()).unwrap();
    // 20 segments' worth: the playlist (6..=10 when joined) is
    // shorter than LIVE_AHEAD, so it starts at its first, 6 (a little
    // later if the test is slow), then
    // they follow in order, the odd ones decrypted, as they are
    // published (about five seconds).
    let mut got = vec![0u8; 20 * 10_000];
    let mut at = 0;
    while at < got.len() {
        at += s.read(&mut got[at..]).unwrap();
    }
    let first = (0u64..40)
        .find(|n| got[..10_000] == segment(*n)[..])
        .expect("a whole segment first");
    assert!((6..=8).contains(&first), "joined at {first}");
    for (k, chunk) in got.chunks(10_000).enumerate() {
        assert!(
            chunk == &segment(first + k as u64)[..],
            "segment {} in order, decrypted",
            first + k as u64
        );
    }
    assert!(!ranged.load(Ordering::SeqCst));
    drop(s);
}

#[test]
fn a_live_channel_paused_keeps_coming_on_its_time_line() {
    let url = serve_live(Arc::new(AtomicBool::new(false)));
    let headers = vec![("X-Key".to_string(), "k".to_string())];
    let mut s = Stream::open(&url, headers, Arc::new(|| false), Config::default()).unwrap();
    let ts = s.timeshift();
    ts.arm();
    // Joined at the first of its five segments of 0.25 s.
    assert!((ts.lag() - 1250.0).abs() < 1.0, "{}", ts.lag());
    // Nobody reads for two seconds: the segments still come.
    std::thread::sleep(Duration::from_secs(2));
    let w = ts.window();
    assert!(w.edge_ms - w.start_ms >= 2000.0, "{w:?}");
    // Segment k (of 10 000 bytes) starts at k * 250 ms.
    assert_eq!(ts.offset_at(w.start_ms + 500.0), 20_000);
    let mut got = vec![0u8; 10_000];
    let mut at = 0;
    while at < got.len() {
        at += s.read(&mut got[at..]).unwrap();
    }
    let first = (0u64..40).find(|n| got[..] == segment(*n)[..]);
    assert!(first.is_some(), "from where it was");
}

#[test]
fn refused_access_fails_at_open() {
    let url = serve_live(Arc::new(AtomicBool::new(false)));
    let e = Stream::open(&url, vec![], Arc::new(|| false), Config::default())
        .err()
        .unwrap();
    assert!(e.contains("refused"), "{e}");
}

#[test]
fn a_playlist_that_ends_ends() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/vod.m3u8", l.local_addr().unwrap());
    let hits = Arc::new(AtomicU64::new(0));
    let h = hits.clone();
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
            h.fetch_add(1, Ordering::SeqCst);
            let body: Vec<u8> = if path.ends_with(".m3u8") {
                b"#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\na.ts\n#EXTINF:2,\nb.ts\n#EXT-X-ENDLIST\n".to_vec()
            } else if path.ends_with("a.ts") {
                vec![1; 1000]
            } else {
                vec![2; 500]
            };
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(&body);
        }
    });
    let mut s = Stream::open(&url, vec![], Arc::new(|| false), Config::default()).unwrap();
    let mut all = Vec::new();
    let mut buf = [0u8; 300];
    loop {
        match s.read(&mut buf).unwrap() {
            0 => break,
            n => all.extend_from_slice(&buf[..n]),
        }
    }
    assert_eq!(all.len(), 1500, "from its start to its end");
    assert!(all[..1000].iter().all(|b| *b == 1) && all[1000..].iter().all(|b| *b == 2));
    // Back within what is buffered.
    s.seek(10);
    assert_eq!(s.read(&mut buf[..1]).unwrap(), 1);
    assert_eq!(buf[0], 1);
}

/// A server answering each request with `answer(path, range, n)`, n
/// counting the requests for that path: (status, whole body), sent
/// in part for a Range. Its base address.
pub(crate) fn serve(
    answer: impl Fn(&str, Option<(u64, Option<u64>)>, u64) -> (u16, Vec<u8>) + Send + 'static,
) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut counts: HashMap<String, u64> = HashMap::new();
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let (mut path, mut range) = (String::new(), None);
            for (i, line) in BufReader::new(s.try_clone().unwrap()).lines().enumerate() {
                let Ok(line) = line else { return };
                if line.is_empty() {
                    break;
                }
                if i == 0 {
                    path = line.split(' ').nth(1).unwrap_or("").to_string();
                }
                if let Some(r) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                    let (a, b) = r.split_once('-').unwrap_or((r, ""));
                    range = a.trim().parse().ok().map(|a| (a, b.trim().parse().ok()));
                }
            }
            let n = counts.entry(path.clone()).or_default();
            *n += 1;
            let (status, body) = answer(&path, range, *n);
            let (status, body, extra) = match (status, range) {
                (200, Some((a, b))) if !path.ends_with(".m3u8") => {
                    let total = body.len() as u64;
                    if a >= total {
                        (
                            416,
                            Vec::new(),
                            format!("Content-Range: bytes */{total}\r\n"),
                        )
                    } else {
                        let end = b.map_or(total - 1, |b| b.min(total - 1));
                        let part = body[a as usize..=end as usize].to_vec();
                        (
                            206,
                            part,
                            format!("Content-Range: bytes {a}-{end}/{total}\r\n"),
                        )
                    }
                }
                (s, _) => (s, body, String::new()),
            };
            let _ = write!(
                s,
                "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(&body);
        }
    });
    base
}

#[test]
fn a_live_playlist_is_joined_three_segments_and_ten_seconds_from_its_end() {
    let segs = |n: u64, d: f64| -> Vec<Segment> {
        (0..n)
            .map(|i| Segment {
                uri: format!("http://h/{i}.ts"),
                sequence: 100 + i,
                duration: d,
                range: None,
                key: None,
                map: None,
                discontinuity: false,
                title: String::new(),
            })
            .collect()
    };
    // Twitch: 2 s segments, fifteen of them; five make 10 s.
    assert_eq!(live_start(&segs(15, 2.0)), 110);
    // Long segments: three, whatever their length.
    assert_eq!(live_start(&segs(10, 6.0)), 107);
    // Shorter than that: from its start.
    assert_eq!(live_start(&segs(4, 2.0)), 100);
    assert_eq!(live_start(&[]), 0);
}

#[test]
fn the_ladder_and_the_rate_move_between_variants() {
    let v = |uri: &str, bandwidth, h, separate_audio| Variant {
        uri: uri.into(),
        bandwidth,
        resolution: Some((h * 16 / 9, h)),
        codecs: String::new(),
        separate_audio,
    };
    let all = [
        v("hd", 8_000_000, 1080, false),
        v("sd", 1_500_000, 480, false),
        v("8k", 80_000_000, 4320, false),
        v("apart", 4_000_000, 720, true),
        v("md", 4_000_000, 720, false),
        Variant {
            uri: "audio_only".into(),
            bandwidth: 200_000,
            resolution: None,
            codecs: "mp4a.40.2".into(),
            separate_audio: false,
        },
    ];
    let l: Vec<String> = ladder(&all).into_iter().map(|v| v.uri).collect();
    assert_eq!(l, ["sd", "md", "hd"]);
    let bw = [1_500_000, 4_000_000, 8_000_000];
    let seg = 2_000_000; // bytes: 16 Mb
    let mut r = Rate::default();
    // 16 Mb in 1 s: enough for hd.
    assert_eq!(r.next(&bw, 2, seg, 1.0, 10.0), 2);
    // One in 2.5 s (6.4 Mb/s) with plenty left to read: the average
    // holds.
    assert_eq!(r.next(&bw, 2, seg, 2.5, 10.0), 2);
    // The same with little left: down to what it gives 1.5 times.
    assert_eq!(r.next(&bw, 2, seg, 2.5, 3.0), 1);
    // Slow on average: down whatever is left.
    let mut r = Rate::default();
    assert_eq!(r.next(&bw, 2, seg, 10.0, 30.0), 0);
    assert_eq!(r.next(&bw, 0, seg, 20.0, 3.0), 0, "nothing below");
    // Fast again: up one step, after four segments.
    let mut r = Rate::default();
    let ups: Vec<usize> = (0..4).map(|_| r.next(&bw, 0, seg, 0.5, 10.0)).collect();
    assert_eq!(ups, [0, 0, 0, 1]);
    // A small segment says nothing.
    assert_eq!(Rate::default().next(&bw, 2, 1000, 10.0, 0.0), 2);
}

#[test]
fn a_slow_variant_is_left_for_a_cheaper_one() {
    const SEG: usize = 200 << 10;
    let base = serve(|path, _, _| {
        let playlist = |dir: &str| {
            let mut p =
                "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:0\n".to_string();
            for i in 0..6 {
                p.push_str(&format!("#EXTINF:1,\n{dir}/{i}.ts\n"));
            }
            p + "#EXT-X-ENDLIST\n"
        };
        match path {
            "/master.m3u8" => (
                200,
                b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=8000000,RESOLUTION=1920x1080\nhi.m3u8\n\
                  #EXT-X-STREAM-INF:BANDWIDTH=400000,RESOLUTION=640x360\nlo.m3u8\n"
                    .to_vec(),
            ),
            "/hi.m3u8" => (200, playlist("hi").into_bytes()),
            "/lo.m3u8" => (200, playlist("lo").into_bytes()),
            p if p.starts_with("/hi/") => {
                // 1.6 Mb in 0.4 s: 4 Mb/s, too slow for 8.
                std::thread::sleep(Duration::from_millis(400));
                (200, vec![9; SEG])
            }
            _ => (200, vec![1; SEG]),
        }
    });
    let url = format!("{base}/master.m3u8");
    let mut s = Stream::open(&url, vec![], Arc::new(|| false), Config::default()).unwrap();
    let mut all = Vec::new();
    let mut buf = vec![0u8; 64 << 10];
    loop {
        match s.read(&mut buf).unwrap() {
            0 => break,
            n => all.extend_from_slice(&buf[..n]),
        }
    }
    assert_eq!(all.len(), 6 * SEG, "each segment once, none missed");
    let firsts: Vec<u8> = all.chunks(SEG).map(|c| c[0]).collect();
    assert_eq!(firsts[0], 9, "the best first");
    assert_eq!(firsts[1], 1, "then the cheaper one: {firsts:?}");
    assert!(
        all.chunks(SEG).all(|c| c.iter().all(|b| *b == c[0])),
        "whole segments"
    );
}

/// What a fragmented MP4 ladder sends, hi slow from its `slow_from`th
/// segment on: the first byte of each piece read into the stream
/// (initialisation sections 7 and 8, segments 9 and 1).
fn mp4_ladder(slow_from: usize) -> Vec<u8> {
    const SEG: usize = 200 << 10;
    let base = serve(move |path, _, _| {
        let playlist = |dir: &str| {
            let mut p = format!(
                "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-MAP:URI=\"{dir}/init.mp4\"\n"
            );
            for i in 0..6 {
                p.push_str(&format!("#EXTINF:1,\n{dir}/{i}.m4s\n"));
            }
            p + "#EXT-X-ENDLIST\n"
        };
        match path {
            "/master.m3u8" => (
                200,
                b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=8000000,RESOLUTION=1920x1080\nhi.m3u8\n\
                  #EXT-X-STREAM-INF:BANDWIDTH=400000,RESOLUTION=640x360\nlo.m3u8\n"
                    .to_vec(),
            ),
            "/hi.m3u8" => (200, playlist("hi").into_bytes()),
            "/lo.m3u8" => (200, playlist("lo").into_bytes()),
            "/hi/init.mp4" => (200, vec![7; 100]),
            "/lo/init.mp4" => (200, vec![8; 100]),
            p if p.starts_with("/hi/") => {
                let n: usize = p[4..].trim_end_matches(".m4s").parse().unwrap();
                if n >= slow_from {
                    std::thread::sleep(Duration::from_millis(400));
                }
                (200, vec![9; SEG])
            }
            _ => (200, vec![1; SEG]),
        }
    });
    let url = format!("{base}/master.m3u8");
    let mut s = Stream::open(&url, vec![], Arc::new(|| false), Config::default()).unwrap();
    let mut all = Vec::new();
    let mut buf = vec![0u8; 64 << 10];
    loop {
        match s.read(&mut buf).unwrap() {
            0 => break,
            n => all.extend_from_slice(&buf[..n]),
        }
    }
    let mut firsts = vec![all[0]];
    let mut at = 100;
    while at < all.len() {
        firsts.push(all[at]);
        at += SEG;
    }
    firsts
}

#[test]
fn fragmented_mp4_changes_variant_only_before_it_is_read() {
    assert_eq!(
        mp4_ladder(0),
        [8, 1, 1, 1, 1, 1, 1],
        "the cheaper one from the start"
    );
    assert_eq!(
        mp4_ladder(2),
        [7, 9, 9, 9, 9, 9, 9],
        "then kept: another initialisation can't follow"
    );
}

#[test]
fn twitch_ads_are_left_out_and_the_channel_goes_on() {
    const SEG: usize = 200 << 10;
    let asked = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let log = asked.clone();
    let base = serve(move |path, _, _| {
        log.lock().unwrap().push(path.to_string());
        let playlist = |dir: &str| {
            let mut p = "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:0\n\
                #EXT-X-TWITCH-ELAPSED-SECS:10.000\n"
                .to_string();
            for i in 0..6 {
                let title = if (1..4).contains(&i) {
                    "Amazon|1234"
                } else {
                    "live"
                };
                if i == 1 || i == 4 {
                    p.push_str("#EXT-X-DISCONTINUITY\n");
                }
                p.push_str(&format!("#EXTINF:1,{title}\n{dir}/{i}.ts\n"));
            }
            p + "#EXT-X-ENDLIST\n"
        };
        match path {
            "/master.m3u8" => (
                200,
                b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=8000000,RESOLUTION=1920x1080\nhi.m3u8\n\
                  #EXT-X-STREAM-INF:BANDWIDTH=400000,RESOLUTION=640x360\nlo.m3u8\n"
                    .to_vec(),
            ),
            "/hi.m3u8" => (200, playlist("hi").into_bytes()),
            "/lo.m3u8" => (200, playlist("lo").into_bytes()),
            p if p.starts_with("/hi/") => (200, vec![9; SEG]),
            _ => (200, vec![1; SEG]),
        }
    });
    let url = format!("{base}/master.m3u8");
    let mut s = Stream::open(&url, vec![], Arc::new(|| false), Config::default()).unwrap();
    let mut all = Vec::new();
    let mut buf = vec![0u8; 64 << 10];
    loop {
        match s.read(&mut buf).unwrap() {
            0 => break,
            n => all.extend_from_slice(&buf[..n]),
        }
    }
    let firsts: Vec<u8> = all.chunks(SEG).map(|c| c[0]).collect();
    assert_eq!(firsts, [9; 3], "the channel's three, the best all along");
    let asked = asked.lock().unwrap();
    assert!(
        !asked
            .iter()
            .any(|p| ["/hi/1.ts", "/hi/2.ts", "/hi/3.ts"].contains(&p.as_str())),
        "{asked:?}"
    );
}

#[test]
fn an_initialisation_section_that_fails_once_is_asked_again() {
    let base = serve(|path, _, n| {
        if path.ends_with(".m3u8") {
            let p = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MAP:URI=\"init.mp4\"\n\
                     #EXTINF:2,\na.m4s\n#EXT-X-ENDLIST\n";
            (200, p.as_bytes().to_vec())
        } else if path.ends_with("init.mp4") && n == 1 {
            (503, Vec::new())
        } else if path.ends_with("init.mp4") {
            (200, vec![7; 100])
        } else {
            (200, vec![1; 1000])
        }
    });
    let url = format!("{base}/vod.m3u8");
    let mut s = Stream::open(&url, vec![], Arc::new(|| false), Config::default()).unwrap();
    let mut all = Vec::new();
    let mut buf = [0u8; 300];
    loop {
        match s.read(&mut buf).unwrap() {
            0 => break,
            n => all.extend_from_slice(&buf[..n]),
        }
    }
    assert_eq!(
        (all.len(), all[0]),
        (1100, 7),
        "the section, then the segment"
    );
}

#[test]
fn a_segment_that_fails_once_is_asked_again() {
    let base = serve(|path, _, n| {
        if path.ends_with(".m3u8") {
            let p = "#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXTINF:2,\na.ts\n#EXTINF:2,\nb.ts\n#EXT-X-ENDLIST\n";
            (200, p.as_bytes().to_vec())
        } else if path.ends_with("a.ts") {
            (200, vec![1; 1000])
        } else if n == 1 {
            (503, Vec::new())
        } else {
            (200, vec![2; 500])
        }
    });
    let url = format!("{base}/vod.m3u8");
    let mut s = Stream::open(&url, vec![], Arc::new(|| false), Config::default()).unwrap();
    let mut all = Vec::new();
    let mut buf = [0u8; 300];
    loop {
        match s.read(&mut buf).unwrap() {
            0 => break,
            n => all.extend_from_slice(&buf[..n]),
        }
    }
    assert_eq!(all.len(), 1500, "b.ts is there, not skipped");
}
