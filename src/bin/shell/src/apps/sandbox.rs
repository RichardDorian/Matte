//! Sandboxed apps (decisions 0037, 0039): launched by appd, reached through
//! `dev.mattetv.ui.v1` and `dev.mattetv.lifecycle.v1` on the listening sockets
//! appd hands back, instead of fd 3 and fd 4.
//!
//! The rest of the shell doesn't know the difference: what the app asks
//! becomes the same `Update`s as an app of the old protocol, and the
//! `AppEvent`s the shell sends are turned into these interfaces' events
//! (those v1 has no event for are dropped).
//!
//! Buffers come from the app (plan section 4.5): each is checked before it
//! is mapped (a memfd, sealed against shrinking and growing, big enough),
//! mapped read-only, and frames are copied out of it at once, so the app
//! gets its buffer back (`released`) right after its commit.
//!
//! The `frame` event that tells it to draw the next one waits until the
//! shell put a frame on screen ([`presented`], after the display's page
//! flip): an app draws at the display's refresh rate at most, and not at
//! all while nothing is drawn (screen off).

use crate::services::{Sink, Update};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use matte_api::rpc::{self, Fault, Request};
use matte_api::{appd, audio, content, idl, lifecycle, music, notify, player, ui, Connection, Empty};
use matte_ipc::app::{AppEvent, AppRequest, AudioRequest, Intent, MusicEvent, Rect};
mod media;
mod surface;
#[cfg(test)]
mod tests;
mod wakelock;

use media::serve_media;
use surface::serve_ui;
use wakelock::serve_wakelock;
#[cfg(test)]
use surface::{check_buffer, ui_call, Surface, UiFrame};

/// Writes to an app that stops reading may not hold the shell up.
const WRITE_TIMEOUT: Duration = Duration::from_millis(500);
/// One buffer at most: a 2160p frame and a little.
const MAX_BUFFER_BYTES: u64 = 3840 * 2160 * 4 + 64 * 1024;

/// Apps whose last frame was copied, waiting for their `frame` event.
static WAITING: Mutex<Vec<Weak<Link>>> = Mutex::new(Vec::new());

/// The shell put a frame on screen: the apps waiting may draw the next.
pub fn presented() {
    let waiting = match WAITING.lock() {
        Ok(mut w) if !w.is_empty() => std::mem::take(&mut *w),
        _ => return,
    };
    for link in waiting.iter().filter_map(Weak::upgrade) {
        if link.exited.load(Ordering::Acquire) {
            continue;
        }
        if let Ok(mut st) = link.streams.lock() {
            let mut f = ui::Event::new(ui::EventKind::Frame);
            f.surface = Some(1);
            send_on(&mut st.ui, &ui::EventReply { event: f });
        }
    }
}

fn wait_for_frame(link: &Arc<Link>) {
    if let Ok(mut w) = WAITING.lock() {
        if !w
            .iter()
            .any(|l| std::ptr::eq(l.as_ptr(), Arc::as_ptr(link)))
        {
            w.push(Arc::downgrade(link));
        }
    }
}

/// The app's event streams, and what waits for them.
#[derive(Default)]
struct Streams {
    lifecycle: Option<Connection>,
    ui: Option<Connection>,
    /// `dev.mattetv.player.v1.Events`, if it listens: playback news is
    /// dropped otherwise (it can't be missed: it asked to play).
    player: Option<Connection>,
    /// `dev.mattetv.music.v1.Events`, likewise.
    music: Option<Connection>,
    /// `dev.mattetv.audio.v1.Events`, if it listens: its own thread holds
    /// the call (`sandbox_audio`), this is what feeds it.
    audio: Option<std::sync::mpsc::Sender<super::sandbox_audio::News>>,
    /// Audio news from before it listened: Events and Start come on
    /// connections of their own, so a Start may be read first.
    audio_queued: Vec<super::sandbox_audio::News>,
    queued: Vec<AppEvent>,
    /// The language last told the app, once it asked (GetLanguage): only
    /// then does it get language events, which older SDKs can't read.
    language: Option<String>,
}

pub struct Link {
    pub id: String,
    streams: Mutex<Streams>,
    exited: AtomicBool,
    appd_socket: std::path::PathBuf,
    render_node: Option<String>,
    /// When its last toasts were shown (`notify::PER_MINUTE`).
    toasts: Mutex<std::collections::VecDeque<std::time::Instant>>,
}

impl Link {
    fn new(id: &str, appd_socket: &Path) -> Self {
        Link {
            id: id.to_string(),
            streams: Mutex::new(Streams::default()),
            exited: AtomicBool::new(false),
            appd_socket: appd_socket.to_path_buf(),
            render_node: None,
            toasts: Mutex::new(Default::default()),
        }
    }

    fn with_render_node(mut self, render_node: Option<String>) -> Self {
        self.render_node = render_node;
        self
    }
}

fn send_on(c: &mut Option<Connection>, event: &impl serde::Serialize) -> bool {
    match c {
        Some(conn) => rpc::reply(conn, event, true, &[]).is_ok(),
        None => true,
    }
}

impl Link {
    /// What the shell sends an app, as v1 events. `false`: the app didn't
    /// take it (kill it).
    pub fn send(&self, e: &AppEvent) -> bool {
        if self.exited.load(Ordering::Acquire) {
            return true;
        }
        let Ok(mut s) = self.streams.lock() else {
            return false;
        };
        if let AppEvent::PlaybackProgress(_)
        | AppEvent::PlaybackEnded(_)
        | AppEvent::Music(_)
        | AppEvent::Audio(_) = e
        {
            return Self::deliver(&mut s, e);
        }
        let is_lifecycle = matches!(e, AppEvent::Open { .. } | AppEvent::Stop);
        let ready = if is_lifecycle {
            s.lifecycle.is_some()
        } else {
            s.ui.is_some()
        };
        if !ready {
            if s.queued.len() < 64 {
                s.queued.push(e.clone());
            }
            return true;
        }
        Self::deliver(&mut s, e)
    }

    fn send_lifecycle(
        s: &mut Streams,
        kind: lifecycle::EventKind,
        intent: Option<&Intent>,
    ) -> bool {
        let intent = intent.map(|i| match i {
            Intent::Launch => lifecycle::Intent {
                kind: lifecycle::IntentKind::Launch,
                uri: None,
            },
            Intent::Uri { uri } => lifecycle::Intent {
                kind: lifecycle::IntentKind::Uri,
                uri: Some(uri.clone()),
            },
        });
        let event = lifecycle::Event { kind, intent };
        send_on(&mut s.lifecycle, &lifecycle::EventReply { event })
    }

    fn deliver(s: &mut Streams, e: &AppEvent) -> bool {
        let ui_event = |ev: ui::Event| ui::EventReply { event: ev };
        match e {
            AppEvent::Open { intent } => {
                Self::send_lifecycle(s, lifecycle::EventKind::Open, Some(intent))
            }
            AppEvent::Stop => Self::send_lifecycle(s, lifecycle::EventKind::Stop, None),
            AppEvent::Action { action, .. } => {
                let mut ev = ui::Event::new(ui::EventKind::Action);
                ev.action = serde_json::to_value(action)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string));
                send_on(&mut s.ui, &ui_event(ev))
            }
            AppEvent::Visible { visible } => {
                let mut ev = ui::Event::new(ui::EventKind::Visible);
                ev.visible = Some(*visible);
                send_on(&mut s.ui, &ui_event(ev))
            }
            // `width` x `height` are the stage in pixels, scale applied
            // (`app_size`): scaling again asked a 4K TV's apps for 7680x4320.
            AppEvent::Resize { width, height, .. } => {
                let mut ev = ui::Event::new(ui::EventKind::Resize);
                ev.width = Some(*width as i64);
                ev.height = Some(*height as i64);
                send_on(&mut s.ui, &ui_event(ev))
            }
            AppEvent::TextEntered { text, .. } => {
                let mut ev = ui::Event::new(ui::EventKind::Text);
                ev.text = text.clone();
                send_on(&mut s.ui, &ui_event(ev))
            }
            AppEvent::Release { buffer } => {
                let mut ev = ui::Event::new(ui::EventKind::Released);
                ev.surface = Some(1);
                ev.buffer_index = Some(*buffer as i64);
                send_on(&mut s.ui, &ui_event(ev))
            }
            AppEvent::FrameDone => send_on(&mut s.ui, &ui_event(ui::Event::new(ui::EventKind::Frame))),
            // Only the language, and only to an app that asked for it.
            AppEvent::Preferences(p) => {
                let tag = matte_i18n::resolve(Some(&p.language));
                match &s.language {
                    Some(told) if told != tag => {
                        s.language = Some(tag.to_string());
                        let mut ev = ui::Event::new(ui::EventKind::Language);
                        ev.language = Some(tag.to_string());
                        send_on(&mut s.ui, &ui_event(ev))
                    }
                    _ => true,
                }
            }
            AppEvent::PlaybackProgress(p) => send_on(
                &mut s.player,
                &player::Event {
                    kind: player::EventKind::Progress,
                    url: p.url.clone(),
                    position_ms: p.position_ms as i64,
                    duration_ms: p.duration_ms as i64,
                    paused: Some(p.paused),
                    dropped_frames: p.dropped_frames.map(|n| n as i64),
                    finished: None,
                    error: None,
                },
            ),
            AppEvent::PlaybackEnded(r) => send_on(
                &mut s.player,
                &player::Event {
                    kind: player::EventKind::Ended,
                    url: r.url.clone(),
                    position_ms: r.position_ms as i64,
                    duration_ms: r.duration_ms as i64,
                    paused: None,
                    dropped_frames: None,
                    finished: Some(r.finished),
                    error: r.error.clone(),
                },
            ),
            AppEvent::Music(m) => {
                let ev = match m {
                    MusicEvent::Progress {
                        index,
                        position_ms,
                        duration_ms,
                        paused,
                    } => music::Event {
                        kind: music::EventKind::Progress,
                        index: Some(*index as i64),
                        position_ms: Some(*position_ms as i64),
                        duration_ms: Some(*duration_ms as i64),
                        paused: Some(*paused),
                        error: None,
                    },
                    MusicEvent::Ended { error } => music::Event {
                        kind: music::EventKind::Ended,
                        index: None,
                        position_ms: None,
                        duration_ms: None,
                        paused: None,
                        error: error.clone(),
                    },
                };
                send_on(&mut s.music, &ev)
            }
            // To the thread that holds its Events call, which waits for the
            // player to read the pipe before it sends it.
            AppEvent::Audio(a) => {
                match &s.audio {
                    Some(tx) => {
                        if tx.send(a.clone()).is_err() {
                            s.audio = None;
                        }
                    }
                    None if s.audio_queued.len() < 16 => s.audio_queued.push(a.clone()),
                    None => {}
                }
                true
            }
            // Nothing in v1 for the rest (player, system news, ...).
            other => {
                log::debug!("apps: no v1 event for {other:?}");
                true
            }
        }
    }

    /// Ask appd to stop it (TERM, then KILL).
    pub fn kill(&self) {
        if self.exited.load(Ordering::Acquire) {
            return;
        }
        if let Ok(mut c) = Connection::connect(&self.appd_socket) {
            let _ = rpc::call::<_, Empty>(
                &mut c,
                appd::STOP,
                &appd::Id {
                    id: self.id.clone(),
                },
                &[],
            );
        }
    }
}

/// Start a sandboxed app through appd. Returns its pid (crun's) and the
/// link the shell sends its events through.
pub fn spawn(
    id: &str,
    generation: u64,
    size: (u32, u32, f32),
    render_node: Option<String>,
    sink: Sink,
    appd_socket: &Path,
) -> std::io::Result<(i32, Arc<Link>)> {
    let io = |e: matte_api::CallError| std::io::Error::other(format!("appd: {e}"));
    // Exits first: an app that dies at once must still be seen.
    let mut exits =
        Connection::connect(appd_socket).map_err(|e| std::io::Error::other(e.to_string()))?;
    rpc::send_call(&mut exits, appd::EXITS, &Empty {}, true, &[]).map_err(io)?;
    let mut c =
        Connection::connect(appd_socket).map_err(|e| std::io::Error::other(e.to_string()))?;
    let reply: rpc::Reply<appd::LaunchReply> =
        rpc::call(&mut c, appd::LAUNCH, &appd::Id { id: id.into() }, &[]).map_err(io)?;
    let link = Arc::new(Link::new(id, appd_socket).with_render_node(render_node));
    let mut listeners = Vec::new();
    for (api, fd) in reply.parameters.apis.iter().zip(reply.fds) {
        let listener = Arc::new(UnixListener::from(fd));
        listeners.push(listener.clone());
        let (link, sink, api) = (link.clone(), sink.clone(), api.clone());
        std::thread::Builder::new()
            .name(format!("{api} {id}"))
            .spawn(move || accept_loop(&listener, &api, link, generation, size, sink))?;
    }
    let (l, s, wid) = (link.clone(), sink.clone(), id.to_string());
    std::thread::Builder::new()
        .name(format!("exit {id}"))
        .spawn(move || loop {
            match rpc::recv_reply::<appd::ExitReply>(&mut exits) {
                Ok(r) if r.parameters.id == wid => {
                    app_gone(&l, &listeners);
                    let e = r.parameters;
                    let ok = e.code == Some(0);
                    let how = if e.oom {
                        "killed: out of memory".to_string()
                    } else {
                        match (e.code, e.signal) {
                            (Some(c), _) => format!("exit status {c}"),
                            (_, Some(s)) => format!("signal {s}"),
                            _ => "exited".into(),
                        }
                    };
                    log::info!("apps: {wid} {how}");
                    s(Update::AppExited {
                        generation,
                        ok,
                        how,
                    });
                    return;
                }
                Ok(_) => {}
                Err(e) => {
                    log::warn!("apps: {wid}: lost appd's exits ({e})");
                    app_gone(&l, &listeners);
                    s(Update::AppExited {
                        generation,
                        ok: false,
                        how: "appd went away".into(),
                    });
                    return;
                }
            }
        })?;
    Ok((reply.parameters.pid as i32, link))
}

/// The app's process ended: nothing connects to its sockets any more (a
/// new launch gets new ones), so their [`accept_loop`]s end. A listening
/// socket shut down wakes the thread waiting in `accept`, which would
/// otherwise hold it, and the thread, for as long as the shell runs.
fn app_gone(link: &Link, listeners: &[Arc<UnixListener>]) {
    link.exited.store(true, Ordering::Release);
    for l in listeners {
        unsafe { libc::shutdown(l.as_raw_fd(), libc::SHUT_RDWR) };
    }
}

fn accept_loop(
    l: &UnixListener,
    api: &str,
    link: Arc<Link>,
    generation: u64,
    size: (u32, u32, f32),
    sink: Sink,
) {
    for s in l.incoming() {
        if link.exited.load(Ordering::Acquire) {
            return;
        }
        let Ok(s) = s else { continue };
        let (link, sink, api) = (link.clone(), sink.clone(), api.to_string());
        let _ = std::thread::Builder::new()
            .name(format!("{api} {}", link.id))
            .spawn(move || {
                let _ = s.set_write_timeout(Some(WRITE_TIMEOUT));
                match api.as_str() {
                    "lifecycle" => serve_lifecycle(s, &link, generation, &sink),
                    "ui" => serve_ui(s, &link, generation, size, &sink),
                    "player" | "content" | "notify" | "music" | "audio" => {
                        serve_media(s, &api, &link, generation, &sink)
                    }
                    "wakelock" => serve_wakelock(s, generation, &sink),
                    _ => {}
                }
            });
    }
}

fn take_stream(
    link: &Link,
    c: &Connection,
    lifecycle: bool,
    size: (u32, u32, f32),
) -> Result<(), Fault> {
    let mut s = link
        .streams
        .lock()
        .map_err(|_| Fault::permission_denied())?;
    let slot = if lifecycle { &s.lifecycle } else { &s.ui };
    if slot.is_some() {
        return Err(Fault::new(
            if lifecycle {
                lifecycle::ERROR_ALREADY_LISTENING
            } else {
                ui::ERROR_ALREADY_LISTENING
            },
            serde_json::json!({}),
        ));
    }
    let stream = c
        .stream()
        .try_clone()
        .map_err(|_| Fault::permission_denied())?;
    let mut conn = Connection::new(stream);
    if !lifecycle {
        // Its stage size first: in pixels, the scale already applied.
        let mut ev = ui::Event::new(ui::EventKind::Resize);
        ev.width = Some(size.0 as i64);
        ev.height = Some(size.1 as i64);
        let _ = rpc::reply(&mut conn, &ui::EventReply { event: ev }, true, &[]);
        s.ui = Some(conn);
    } else {
        s.lifecycle = Some(conn);
    }
    // What waited for this stream.
    let queued = std::mem::take(&mut s.queued);
    for e in queued {
        let for_lifecycle = matches!(e, AppEvent::Open { .. } | AppEvent::Stop);
        let ready = if for_lifecycle {
            s.lifecycle.is_some()
        } else {
            s.ui.is_some()
        };
        if ready {
            Link::deliver(&mut s, &e);
        } else {
            s.queued.push(e);
        }
    }
    Ok(())
}

fn serve_lifecycle(s: UnixStream, link: &Link, generation: u64, sink: &Sink) {
    let mut c = Connection::new(s);
    loop {
        let Ok(req) = rpc::recv_request(&mut c) else {
            return;
        };
        if rpc::builtin(
            &mut c,
            &req,
            "shell",
            &[(lifecycle::INTERFACE, idl::LIFECYCLE)],
        )
        .unwrap_or(true)
        {
            continue;
        }
        let r: Result<(), Fault> = match req.method.as_str() {
            lifecycle::READY => {
                if let Ok(mut a) = Connection::connect(&link.appd_socket) {
                    let _ = rpc::call::<_, Empty>(
                        &mut a,
                        appd::READY,
                        &appd::Id {
                            id: link.id.clone(),
                        },
                        &[],
                    );
                }
                rpc::reply(&mut c, &Empty {}, false, &[]).map_err(|_| Fault::permission_denied())
            }
            lifecycle::EVENTS if req.more => match take_stream(link, &c, true, (0, 0, 1.0)) {
                // The connection is the stream's now.
                Ok(()) => return,
                Err(f) => Err(f),
            },
            lifecycle::EVENTS => Err(Fault::expected_more()),
            lifecycle::REQUEST_QUIT => {
                sink(Update::App {
                    generation,
                    req: Box::new(AppRequest::Close),
                });
                rpc::reply(&mut c, &Empty {}, false, &[]).map_err(|_| Fault::permission_denied())
            }
            lifecycle::SEND_INTENT => match req.params::<lifecycle::SendIntent>().map(|p| p.intent) {
                Ok(lifecycle::Intent {
                    kind: lifecycle::IntentKind::Uri,
                    uri: Some(uri),
                }) if valid_uri(&uri) => {
                    sink(Update::App {
                        generation,
                        req: Box::new(AppRequest::SendIntent {
                            intent: Intent::uri(uri),
                        }),
                    });
                    rpc::reply(&mut c, &Empty {}, false, &[])
                        .map_err(|_| Fault::permission_denied())
                }
                Ok(lifecycle::Intent {
                    kind: lifecycle::IntentKind::Launch,
                    ..
                }) => Err(Fault::new(
                    lifecycle::ERROR_INVALID_INTENT,
                    serde_json::json!({ "reason": "only the system sends launch" }),
                )),
                Ok(_) => Err(Fault::new(
                    lifecycle::ERROR_INVALID_INTENT,
                    serde_json::json!({ "reason": "a uri intent needs a valid uri" }),
                )),
                Err(f) => Err(f),
            },
            m => Err(Fault::method_not_found(m)),
        };
        if let Err(f) = r {
            if rpc::reply_error(&mut c, &f).is_err() {
                return;
            }
        }
    }
}

fn valid_uri(uri: &str) -> bool {
    uri.len() <= 4096 && !uri.contains(char::is_control)
}
