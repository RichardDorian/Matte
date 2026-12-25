//! Where a title is read from: files, servers (HTTP, HLS, live with
//! time-shift), discs and CDs.

use super::*;

/// A title on a server, read by FFmpeg as if it were a file.
pub(super) struct Remote {
    pub(super) stream: Stream,
    pub(super) error: Option<String>,
}

impl matte_av::Source for Remote {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        let r = self.stream.read(buf);
        self.error = r.as_ref().err().cloned();
        r
    }
    fn position(&self) -> u64 {
        self.stream.position()
    }
    fn seek(&mut self, pos: u64) {
        self.error = None;
        self.stream.seek(pos);
    }
    fn size(&self) -> Option<u64> {
        self.stream.size()
    }
    fn error(&self) -> Option<String> {
        self.error.clone()
    }
}

/// How often a wait on a pipe looks whether the title was closed.
const PIPE_POLL_MS: libc::c_int = 20;

/// A pipe an app writes its sound or video into as it plays (decision
/// 0041). Opening it and reading it wait for the app, which may never
/// write (a skip ends a stream before it began): FFmpeg would wait in the
/// kernel, and with it every command for the player. Here the wait ends
/// when the title is closed.
pub(super) struct Pipe {
    file: std::fs::File,
    closed: Cancel,
    position: u64,
    error: Option<String>,
}

impl Pipe {
    /// Whether `path` is a pipe.
    pub(super) fn is_at(path: &str) -> bool {
        use std::os::unix::fs::FileTypeExt;
        std::fs::metadata(path).is_ok_and(|m| m.file_type().is_fifo())
    }

    /// Without waiting for its writer: `read` does.
    pub(super) fn open(path: &str, closed: Cancel) -> Result<Self, String> {
        use std::os::unix::fs::OpenOptionsExt;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            file,
            closed,
            position: 0,
            error: None,
        })
    }

    fn read_some(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        use std::io::{ErrorKind, Read};
        use std::os::fd::AsRawFd;
        while !(self.closed)() {
            let mut p = libc::pollfd {
                fd: self.file.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // Nothing before the first writer: a read then would be the
            // end (0). Once it closed the pipe, POLLHUP and the real end.
            match unsafe { libc::poll(&mut p, 1, PIPE_POLL_MS) } {
                0 => continue,
                n if n < 0 => {
                    let e = std::io::Error::last_os_error();
                    if e.kind() == ErrorKind::Interrupted {
                        continue;
                    }
                    return Err(e.to_string());
                }
                _ => {}
            }
            match self.file.read(buf) {
                Ok(n) => return Ok(n),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("stopped".into())
    }
}

impl matte_av::Source for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        let r = self.read_some(buf);
        self.position += *r.as_ref().unwrap_or(&0) as u64;
        self.error = r.as_ref().err().cloned();
        r
    }
    fn position(&self) -> u64 {
        self.position
    }
    fn seek(&mut self, _pos: u64) {}
    fn size(&self) -> Option<u64> {
        None
    }
    fn seekable(&self) -> bool {
        false
    }
    fn error(&self) -> Option<String> {
        self.error.clone()
    }
}

/// A live stream comes at its own pace: buffered this long before it
/// opens, so that frames aren't late from the start and a stall of the
/// network isn't one on screen (decision 0034).
pub(super) const LIVE_PREROLL: Duration = Duration::from_millis(2000);

/// Whether a live address answered an HLS playlist (`#EXTM3U`) rather
/// than the stream itself. Read from the start of what it sent, then back
/// there.
pub(super) fn answers_playlist(s: &mut Stream) -> Result<bool, String> {
    let mut head = [0u8; 16];
    let mut n = 0;
    while n < head.len() {
        match s.read(&mut head[n..])? {
            0 => break,
            k => n += k,
        }
    }
    // Back to the start: it is within the buffer.
    s.seek(0);
    Ok(matte_http::hls::is_playlist(&head[..n]))
}

/// An HLS playlist's segments, as one stream (decision 0034), and the
/// buffer they go into.
/// `read`: its playlists, if they were read already.
pub(super) fn open_hls(
    uri: &str,
    read: Option<matte_http::hls::Fetched>,
    headers: &[(String, String)],
    closed: &Cancel,
    keep: timeshift::Config,
) -> Result<(Box<dyn matte_av::Source>, Arc<Timeshift>), String> {
    log::info!("live: HLS");
    let stream = match read {
        Some(read) => {
            matte_http::hls::Stream::open_read(read, headers.to_vec(), closed.clone(), keep)?
        }
        None => matte_http::hls::Stream::open(uri, headers.to_vec(), closed.clone(), keep)?,
    };
    let ts = stream.timeshift();
    Ok((
        Box::new(RemoteHls {
            stream,
            error: None,
        }),
        ts,
    ))
}

/// How a live channel is kept for pausing (`live.toml`): None if it
/// can't be paused (the policy says so, or there is no room).
pub(super) fn timeshift_config() -> Option<timeshift::Config> {
    use matte_policy::TimeshiftStore;
    let p = match matte_policy::LivePolicy::load() {
        Ok(p) => p.timeshift,
        Err(e) => {
            log::warn!("live: {e}; live TV can't be paused");
            return None;
        }
    };
    let max_age = Duration::from_secs(p.max_minutes * 60);
    let ram = || {
        let b = mem_available().and_then(|m| p.ram_bytes(m));
        if b.is_none() {
            log::warn!("live: too little memory to pause live TV");
        }
        Some(timeshift::Config {
            store: timeshift::Store::Ram,
            max_bytes: b?,
            max_age,
        })
    };
    match p.store {
        TimeshiftStore::Off => None,
        TimeshiftStore::Ram => ram(),
        TimeshiftStore::Disk => {
            let _ = std::fs::create_dir_all(&p.disk_dir);
            match free_bytes(&p.disk_dir).and_then(|f| p.disk_bytes(f)) {
                Some(b) => Some(timeshift::Config {
                    store: timeshift::Store::Disk(p.disk_dir.clone()),
                    max_bytes: b,
                    max_age,
                }),
                None => {
                    log::warn!(
                        "live: no room in {} to pause live TV; kept in memory",
                        p.disk_dir.display()
                    );
                    ram()
                }
            }
        }
    }
}

/// The memory the kernel says is available.
pub(super) fn mem_available() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|l| l.starts_with("MemAvailable:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb << 10)
}

/// The space free for us on `dir`'s partition.
pub(super) fn free_bytes(dir: &std::path::Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut st) } != 0 {
        return None;
    }
    Some(st.f_bavail as u64 * st.f_frsize as u64)
}

/// An HLS recording, as a file that can be sought in (decision 0034).
pub(super) struct RemoteVod {
    pub(super) vod: matte_http::vod::Vod,
    pub(super) error: Option<String>,
}

impl matte_av::Source for RemoteVod {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        let r = self.vod.read(buf);
        self.error = r.as_ref().err().cloned();
        r
    }
    fn position(&self) -> u64 {
        self.vod.position()
    }
    fn seek(&mut self, pos: u64) {
        self.error = None;
        self.vod.seek(pos);
    }
    fn size(&self) -> Option<u64> {
        Some(self.vod.size())
    }
    fn error(&self) -> Option<String> {
        self.error.clone()
    }
    fn describe(&self) -> matte_av::Described {
        matte_av::Described {
            duration_us: Some(self.vod.duration_us()),
            ..Default::default()
        }
    }
}

pub(super) struct RemoteHls {
    pub(super) stream: matte_http::hls::Stream,
    pub(super) error: Option<String>,
}

impl matte_av::Source for RemoteHls {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        let r = self.stream.read(buf);
        self.error = r.as_ref().err().cloned();
        r
    }
    fn position(&self) -> u64 {
        self.stream.position()
    }
    fn seek(&mut self, pos: u64) {
        self.error = None;
        self.stream.seek(pos);
    }
    fn size(&self) -> Option<u64> {
        None
    }
    fn error(&self) -> Option<String> {
        self.error.clone()
    }
}

/// Let a live stream buffer (its thread reads meanwhile), unless the
/// title is closed.
pub(super) fn live_preroll(closed: &Cancel) -> Result<(), String> {
    let until = std::time::Instant::now() + LIVE_PREROLL;
    while std::time::Instant::now() < until {
        if closed() {
            return Err("stopped".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

pub(super) fn is_remote(uri: &str) -> bool {
    uri.starts_with("http://") || uri.starts_with("https://")
}

/// A title of a DVD or Blu-ray (`dvd://…`, `bluray://…`): its cells or
/// clips one after the other, as FFmpeg reads a file. The disc's own
/// tables name the tracks' languages and the length.
pub(super) struct DiscTitle {
    pub(super) reader: matte_disc::Reader,
    pub(super) described: matte_av::Described,
    pub(super) error: Option<String>,
}

impl matte_av::Source for DiscTitle {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        let r = self.reader.read(buf);
        self.error = r.as_ref().err().cloned();
        r
    }
    fn position(&self) -> u64 {
        self.reader.position()
    }
    fn seek(&mut self, pos: u64) {
        self.error = None;
        self.reader.seek(pos);
    }
    fn size(&self) -> Option<u64> {
        Some(self.reader.size())
    }
    fn error(&self) -> Option<String> {
        self.error.clone()
    }
    fn describe(&self) -> matte_av::Described {
        self.described.clone()
    }
}

pub(super) fn open_disc(at: &matte_disc::Location) -> Result<Media, String> {
    let disc = matte_disc::Disc::open(&at.root, at.kind)?;
    if disc.encrypted {
        return Err(matte_i18n::tr!("This {} is copy-protected: Matte can't play it", at.kind.name()));
    }
    let title = disc
        .titles
        .iter()
        .find(|t| t.id == at.title)
        .ok_or_else(|| matte_i18n::tr!("This {} has no title {}", at.kind.name(), at.title))?;
    let described = matte_av::Described {
        duration_us: (title.duration_ms > 0).then_some(title.duration_ms as i64 * 1000),
        languages: title
            .streams
            .iter()
            .filter_map(|s| Some((s.id, s.language.clone()?)))
            .collect(),
        dvd_palette: title.palette,
    };
    let reader = matte_disc::Reader::open(at)?;
    log::info!(
        "{}: {} title {}, {} bytes",
        at.root.display(),
        at.kind.name(),
        at.title,
        reader.size()
    );
    Media::open_source_with(
        Box::new(DiscTitle {
            reader,
            described,
            error: None,
        }),
        &matte_av::OpenOptions {
            hwaccel: true,
            format: Some(at.kind.format().into()),
            software_video: software_video(),
            ..Default::default()
        },
    )
}

/// An audio CD's track (`cdda://…`), as a WAV file.
pub(super) struct CdTrack {
    reader: matte_cdda::Reader,
    error: Option<String>,
}

impl matte_av::Source for CdTrack {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        let r = self.reader.read(buf);
        self.error = r.as_ref().err().cloned();
        r
    }
    fn position(&self) -> u64 {
        self.reader.position()
    }
    fn seek(&mut self, pos: u64) {
        self.error = None;
        self.reader.seek(pos);
    }
    fn size(&self) -> Option<u64> {
        Some(self.reader.size())
    }
    fn error(&self) -> Option<String> {
        self.error.clone()
    }
}

pub(super) fn open_cd(reader: matte_cdda::Reader) -> Result<Media, String> {
    Media::open_source_with(
        Box::new(CdTrack {
            reader,
            error: None,
        }),
        &matte_av::OpenOptions {
            format: Some("wav".into()),
            ..Default::default()
        },
    )
}

/// Open music to follow on without a gap (`PlayerCommand::Preload`).
pub(super) fn open_next(
    input: &PlayerInput,
    title: u64,
    closed: Cancel,
) -> Result<NextTitle, String> {
    let PlayerInput::Container {
        uri,
        headers,
        live: false,
        ..
    } = input
    else {
        return Err("only containers follow without a gap".into());
    };
    let media = if matte_http::hls::is_playlist_url(uri) {
        return Err("a live stream".into());
    } else if is_remote(uri) {
        Media::open_source(
            Box::new(Remote {
                stream: Stream::open(uri, headers.clone(), closed)?,
                error: None,
            }),
            false,
        )?
    } else if let Some(at) = matte_cdda::Location::parse(uri) {
        open_cd(matte_cdda::Reader::open(&at)?)?
    } else {
        Media::open(uri.strip_prefix("file://").unwrap_or(uri), false)?
    };
    let media = Pipeline::container(media);
    let about = Description {
        title,
        ..describe(&media, uri, false)
    };
    if about.info.width > 0 {
        return Err("it has pictures".into());
    }
    Ok(NextTitle { media, about })
}

/// A title, opened.
pub(super) struct Opened {
    pub(super) media: Pipeline,
    /// The buffer a live channel is kept in.
    pub(super) timeshift: Option<Arc<Timeshift>>,
    /// The length of a recording still growing, as it grows (µs).
    pub(super) grows: Option<Arc<AtomicI64>>,
}

/// Open `input` (at `uri`). `keep`: how a live channel is kept to be paused (None: it
/// can't be). `live` becomes true for an HLS playlist, unless it is a
/// recording.
pub(super) fn open_media(
    input: &PlayerInput,
    uri: &str,
    closed: &Cancel,
    keep: &Option<timeshift::Config>,
    live: &mut bool,
) -> Result<Opened, String> {
    let remote = is_remote(uri);
    let path = uri.strip_prefix("file://").unwrap_or(uri);
    // How a live channel is kept: enough to be paused, unless it is a
    // preview or the policy says no (then a little, as any stream).
    let kept = keep.clone().unwrap_or_default();
    let mut timeshift = None;
    let mut grows = None;
    // Video decoded in hardware when it can, by the CPU when the
    // settings let it.
    let hwaccel = || matte_av::OpenOptions {
        hwaccel: true,
        software_video: software_video(),
        ..Default::default()
    };
    let media = match input {
        PlayerInput::Container { headers, .. } => {
            let media = if remote {
                let source = remote_source(
                    uri,
                    headers,
                    closed,
                    kept,
                    live,
                    &mut timeshift,
                    &mut grows,
                )?;
                Media::open_source_with(source, &hwaccel())?
            } else if let Some(at) = matte_disc::Location::parse(uri) {
                open_disc(&at)?
            } else if let Some(at) = matte_cdda::Location::parse(uri) {
                open_cd(matte_cdda::Reader::open(&at)?)?
            } else {
                Media::open_with(path, &hwaccel())?
            };
            Pipeline::container(media)
        }
        PlayerInput::Custom(c) => Pipeline::custom(c.clone(), closed.clone())?,
    };
    Ok(Opened {
        media,
        timeshift,
        grows,
    })
}

/// What a title on a server is read from: an HLS recording, as a file, an
/// HLS playlist's segments, a live stream (buffered first), or a file.
/// `timeshift`: live, the buffer it is kept in. `grows`: a recording's
/// length, as it grows.
fn remote_source(
    uri: &str,
    headers: &[(String, String)],
    closed: &Cancel,
    kept: timeshift::Config,
    live: &mut bool,
    timeshift: &mut Option<Arc<Timeshift>>,
    grows: &mut Option<Arc<AtomicI64>>,
) -> Result<Box<dyn matte_av::Source>, String> {
    use matte_http::vod::{Opened, Vod};
    let (vod, read) = if matte_http::hls::is_playlist_url(uri) && !*live {
        match Vod::open(uri, headers.to_vec(), closed.clone())? {
            Opened::Recording(vod) => (Some(vod), None),
            Opened::Other(read) => (None, Some(read)),
        }
    } else {
        (None, None)
    };
    let source: Box<dyn matte_av::Source> = if let Some(vod) = vod {
        *grows = Some(vod.duration());
        Box::new(RemoteVod {
            vod: *vod,
            error: None,
        })
    } else if matte_http::hls::is_playlist_url(uri) {
        *live = true;
        let (source, ts) = open_hls(uri, read, headers, closed, kept)?;
        *timeshift = Some(ts);
        source
    } else if *live {
        let mut s = Stream::open_live(uri, headers.to_vec(), closed.clone(), kept.clone())?;
        if answers_playlist(&mut s)? {
            // A playlist at an address that doesn't say so.
            drop(s);
            let (source, ts) = open_hls(uri, None, headers, closed, kept)?;
            *timeshift = Some(ts);
            source
        } else {
            live_preroll(closed)?;
            *timeshift = s.timeshift();
            if let Some(ts) = timeshift {
                ts.set_lag(LIVE_PREROLL.as_millis() as f64);
            }
            Box::new(Remote {
                stream: s,
                error: None,
            })
        }
    } else {
        Box::new(Remote {
            stream: Stream::open(uri, headers.to_vec(), closed.clone())?,
            error: None,
        })
    };
    Ok(source)
}
