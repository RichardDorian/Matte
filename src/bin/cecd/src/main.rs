//! matte-cecd: HDMI-CEC through the kernel's /dev/cec* interface.
//!
//! We claim one Playback logical address and run in follower mode. The kernel
//! answers the core housekeeping messages (physical address, CEC version,
//! vendor ID, OSD name). Everything else that we react to is listed in
//! `handle_message`; any other message is ignored. We never switch the TV's
//! input or power on our own. The shell asks for One Touch Play, Standby
//! and volume keys, and tells us when the box sleeps (`<Report Power
//! Status>`). When the TV selects our path, we announce Active Source. The
//! shell hears remote keys (with holds, `keys`), the TV's standby, and the
//! TV switching to another source or to ours (decision 0058).
//!
//! PCs have no CEC on their HDMI ports; a Pulse-Eight USB adapter adds it.
//! It is a USB serial device: `attach_pulse8` hands its tty to the kernel's
//! pulse8-cec driver (what inputattach does elsewhere), which then creates
//! /dev/cec*.
//!
//! Nothing here runs on a timer: adapters are looked for when the kernel
//! says a `cec` or `tty` device came (uevents); with one open, cecd sleeps
//! in `poll` until a message comes, the adapter's state changes (the
//! kernel's CEC events: physical or logical address), or, for a Pulse-Eight
//! (which can't see the TV's EDID itself), a display is plugged or
//! unplugged (`drm` uevents). Clients subscribe to the status.

mod adapter;
mod keys;
mod msg;
mod pulse8;
mod tx;

use adapter::{find_adapter, Adapter, CEC_EVENT_STATE_CHANGE};
use keys::Keys;
use msg::*;
use std::os::fd::AsRawFd;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use matte_ipc::*;
use matte_policy::Keymap;
use matte_watch::Uevents;

struct Shared {
    /// Shared with the transmit thread, which sends without the lock (a
    /// frame can take a second).
    adapter: Option<Arc<Adapter>>,
    tv_power_on: Option<bool>,
    /// The physical address at which we announced ourselves or the TV selected us.
    active_source: Option<u16>,
    /// The box sleeps (the shell says so): `<Report Power Status>` says standby.
    asleep: bool,
    /// The status last published, and who follows it.
    published: Option<CecStatus>,
    publisher: Publisher,
}

/// Tell subscribers if the status changed.
fn publish(shared: &Mutex<Shared>) {
    let mut s = shared.lock().unwrap();
    let st = status(&s);
    if s.published.as_ref() != Some(&st) {
        s.publisher.publish(&CecResponse::Status(st.clone()));
        s.published = Some(st);
    }
}

/// Block until the kernel says a device of `subsystems` came or went (or,
/// without uevents, for a while).
fn wait_for_devices(uevents: Option<&Uevents>, subsystems: &[&str]) {
    let Some(u) = uevents else {
        std::thread::sleep(Duration::from_secs(5));
        return;
    };
    loop {
        let mut pfd = libc::pollfd {
            fd: u.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        if unsafe { libc::poll(&mut pfd, 1, -1) } > 0 && u.drain(subsystems) {
            return;
        }
    }
}

fn status(s: &Shared) -> CecStatus {
    let a = s.adapter.as_ref();
    CecStatus {
        adapter: a.map(|a| a.name.clone()),
        physical_address: a.and_then(|a| a.physical_address()).map(format_pa),
        logical_address: a.and_then(|a| a.logical_address()),
        tv_power_on: s.tv_power_on,
    }
}

/// Remote keys and what the TV does go to the shell over one connection,
/// opened again if the shell restarted.
#[derive(Default)]
struct ToShell(Option<Connection>);

impl ToShell {
    fn send(&mut self, msg: ShellMessage) {
        if let Some(c) = &mut self.0 {
            if c.send(&msg).is_ok() {
                return;
            }
        }
        match Connection::connect("shell") {
            Ok(mut c) => {
                let _ = c.send(&msg);
                self.0 = Some(c);
            }
            Err(e) => {
                log::warn!("cannot reach shell: {e}");
                self.0 = None;
            }
        }
    }
}

/// What one received message leads to: replies to transmit (queued with
/// everything else, see `tx`) and messages for the shell.
#[derive(Default)]
struct Reaction {
    replies: Vec<Vec<u8>>,
    shell: Vec<ShellMessage>,
}

/// React to one received message.
fn handle_message(
    m: &[u8],
    logical_address: Option<u8>,
    physical_address: impl FnOnce() -> Option<u16>,
    keymap: &Keymap,
    keys: &mut Keys,
    now: Instant,
    shared: &Mutex<Shared>,
) -> Reaction {
    let me = logical_address.unwrap_or(4);
    let Some(parsed) = parse(m) else {
        return Reaction::default();
    };
    let replies = |replies| Reaction {
        replies,
        shell: vec![],
    };
    let shell = |shell| Reaction {
        replies: vec![],
        shell,
    };
    match parsed {
        Message::UserControlPressed { operand, .. } => {
            let action = keymap.lookup(&format!("{operand:02x}"));
            if action.is_none() {
                log::debug!("ignored remote key {operand:#04x}");
            }
            shell(keys.pressed(operand, action, now))
        }
        Message::UserControlReleased { .. } => shell(keys.released()),
        Message::GiveDevicePowerStatus { from } => {
            let on = !shared.lock().unwrap().asleep;
            replies(vec![report_power_status(me, from, on)])
        }
        Message::MenuRequest { from, .. } => replies(vec![menu_status(me, from, true)]),
        Message::ReportPowerStatus { from: 0, on } => {
            shared.lock().unwrap().tv_power_on = Some(on);
            Reaction::default()
        }
        Message::SetStreamPath { address } => {
            let selected = logical_address.filter(|_| physical_address() == Some(address));
            shared.lock().unwrap().active_source = selected.map(|_| address);
            Reaction {
                replies: selected
                    .map(|me| active_source(me, address))
                    .into_iter()
                    .collect(),
                // Asleep, the box wakes to the input the TV now shows.
                shell: selected
                    .map(|_| ShellMessage::SourceSelected)
                    .into_iter()
                    .collect(),
            }
        }
        Message::RequestActiveSource => {
            let selected = shared.lock().unwrap().active_source;
            match (selected, logical_address) {
                (Some(address), Some(me)) if physical_address() == Some(address) => {
                    replies(vec![active_source(me, address)])
                }
                _ => Reaction::default(),
            }
        }
        Message::ActiveSource { address } | Message::Routing { address } => {
            let mut s = shared.lock().unwrap();
            if s.active_source.is_some_and(|ours| ours != address) {
                // Someone switched the TV to another source: nobody
                // watches us any more.
                s.active_source = None;
                return shell(vec![ShellMessage::SourceLost]);
            }
            Reaction::default()
        }
        Message::Standby { from } => {
            shared.lock().unwrap().active_source = None;
            log::info!("standby from {from}");
            shell(vec![ShellMessage::TvStandby])
        }
        Message::Other { opcode, from } => {
            log::debug!("ignored opcode {opcode:#04x} from {from}");
            Reaction::default()
        }
        _ => Reaction::default(),
    }
}

fn main() {
    matte_ipc::logger::init("cecd");
    matte_settings::follow_language();
    let keymap = match Keymap::load("cec") {
        Ok(k) => k,
        Err(e) => {
            log::error!("{e}");
            std::process::exit(1);
        }
    };
    let shared = Arc::new(Mutex::new(Shared {
        adapter: None,
        tv_power_on: None,
        active_source: None,
        asleep: false,
        published: None,
        publisher: Publisher::new(),
    }));
    let queue = Arc::new(tx::Queue::default());

    // Transmit thread: every frame we send, one request after the other.
    {
        let shared = shared.clone();
        let queue = queue.clone();
        std::thread::Builder::new()
            .name("cec-tx".into())
            .spawn(move || tx::run(&queue, |what| transmit(&shared, what)))
            .expect("spawn the transmit thread");
    }

    // Adapter thread: open, claim an address, read messages.
    {
        let shared = shared.clone();
        let queue = queue.clone();
        std::thread::spawn(move || adapters(&shared, &queue, &keymap));
    }

    serve(shared, queue)
}

/// Send what the transmit thread was asked to, over the adapter open now.
fn transmit(shared: &Mutex<Shared>, what: &tx::What) -> CecResponse {
    let adapter = shared.lock().unwrap().adapter.clone();
    let Some(a) = adapter else {
        return CecResponse::Error {
            message: matte_i18n::tr!("No HDMI-CEC adapter").into(),
        };
    };
    let physical_address = a.physical_address();
    let frames = match tx::frames(
        what,
        a.logical_address().unwrap_or(4),
        physical_address,
    ) {
        Ok(f) => f,
        Err(message) => return CecResponse::Error { message },
    };
    match frames.iter().try_for_each(|f| a.transmit(f)) {
        Ok(()) => {
            if matches!(what, tx::What::ActiveSource | tx::What::Standby) {
                let mut s = shared.lock().unwrap();
                if s.adapter
                    .as_ref()
                    .is_some_and(|adapter| Arc::ptr_eq(&a, adapter))
                {
                    s.active_source = match what {
                        tx::What::ActiveSource => physical_address,
                        _ => None,
                    };
                }
            }
            CecResponse::Ok
        }
        Err(e) => CecResponse::Error {
            message: format!("CEC: {e}"),
        },
    }
}

/// The adapter thread: attach the Pulse-Eights, open the first adapter,
/// claim an address and read it until it fails; then look again.
fn adapters(shared: &Mutex<Shared>, queue: &tx::Queue, keymap: &Keymap) {
    let mut shell = ToShell::default();
    // Each blocking read lasts until the tty hangs up.
    let mut attached: Vec<(String, std::thread::JoinHandle<()>)> = Vec::new();
    let uevents = match Uevents::open() {
        Ok(u) => Some(u),
        Err(e) => {
            log::warn!("no kernel uevents ({e}): looking for adapters every 5 s");
            None
        }
    };
    loop {
        pulse8::attach_new(&mut attached);
        // No adapter (or one that won't open): until a CEC device
        // or a Pulse-Eight's tty comes.
        let Some(path) = find_adapter() else {
            wait_for_devices(uevents.as_ref(), &["cec", "tty"]);
            continue;
        };
        let a = match Adapter::open(&path) {
            Ok(a) => a,
            Err(e) => {
                log::warn!("{path}: {e}");
                wait_for_devices(uevents.as_ref(), &["cec", "tty"]);
                continue;
            }
        };
        a.configure_pulse8_address();
        if let Err(e) = a.claim_playback() {
            log::warn!("{path}: cannot claim a logical address: {e}");
        }
        log::info!(
            "{path}: {} logical address {:?}",
            a.name,
            a.logical_address()
        );
        let rx = match a.file.try_clone() {
            Ok(f) => Adapter {
                file: f,
                name: a.name.clone(),
                pulse8: a.pulse8,
            },
            Err(_) => continue,
        };
        shared.lock().unwrap().adapter = Some(Arc::new(a));
        publish(shared);
        follow(&rx, uevents.as_ref(), shared, queue, keymap, &mut shell);
    }
}

/// Read an adapter until it fails: its messages, its events, and the
/// displays a Pulse-Eight takes its address from.
fn follow(
    rx: &Adapter,
    uevents: Option<&Uevents>,
    shared: &Mutex<Shared>,
    queue: &tx::Queue,
    keymap: &Keymap,
    shell: &mut ToShell,
) {
    // A new adapter: whatever was held on the last one is up.
    let mut keys = Keys::default();
    loop {
        let mut fds = vec![libc::pollfd {
            fd: rx.file.as_raw_fd(),
            events: libc::POLLIN | libc::POLLPRI,
            revents: 0,
        }];
        if let Some(u) = uevents {
            fds.push(libc::pollfd {
                fd: u.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }
        // Woken for a held key's safety timeout too.
        let timeout = keys.deadline().map_or(-1, |d| {
            d.saturating_duration_since(Instant::now())
                .as_millis()
                .min(i32::MAX as u128) as i32
                + 1
        });
        let polled =
            unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        for msg in keys.expire(Instant::now()) {
            shell.send(msg);
        }
        if polled <= 0 {
            continue;
        }
        let (cec, display) = (fds[0].revents, fds.get(1).map_or(0, |f| f.revents));
        // A display plugged, unplugged or changed: a Pulse-Eight
        // takes its address from the TV's EDID.
        if display & libc::POLLIN != 0
            && uevents.is_some_and(|u| u.drain(&["drm"]))
            && rx.pulse8
        {
            rx.configure_pulse8_address();
            let current = rx.physical_address();
            let mut s = shared.lock().unwrap();
            if s.active_source != current {
                s.active_source = None;
            }
        }
        if cec & libc::POLLPRI != 0 {
            match rx.event() {
                Ok(CEC_EVENT_STATE_CHANGE) => {
                    let current = rx.physical_address();
                    log::info!(
                        "{}: physical address {}",
                        rx.name,
                        current.map(format_pa).unwrap_or_else(|| "none".into())
                    );
                    let mut s = shared.lock().unwrap();
                    if s.active_source != current {
                        s.active_source = None;
                    }
                }
                Ok(_) => {}
                Err(e) => log::debug!("event: {e}"),
            }
        }
        if cec & (libc::POLLIN | libc::POLLERR | libc::POLLHUP) != 0
            && !receive(rx, keymap, &mut keys, shared, queue, shell)
        {
            return;
        }
        publish(shared);
    }
}

/// Take one message off the adapter: its replies queued, the shell told.
/// False once the adapter can't be read any more (it went away).
fn receive(
    rx: &Adapter,
    keymap: &Keymap,
    keys: &mut Keys,
    shared: &Mutex<Shared>,
    queue: &tx::Queue,
    shell: &mut ToShell,
) -> bool {
    match rx.receive() {
        Ok(m) => {
            let reaction = handle_message(
                &m,
                rx.logical_address(),
                || rx.physical_address(),
                keymap,
                keys,
                Instant::now(),
                shared,
            );
            for reply in reaction.replies {
                queue.push(tx::What::Reply(reply), None);
            }
            for msg in reaction.shell {
                shell.send(msg);
            }
        }
        Err(e) if e.raw_os_error() == Some(libc::ETIMEDOUT) => {}
        Err(e) => {
            log::warn!("receive: {e}");
            let mut s = shared.lock().unwrap();
            s.adapter = None;
            s.active_source = None;
            drop(s);
            publish(shared);
            return false;
        }
    }
    true
}

/// Answer clients: the status, and what they ask to send (queued for the
/// transmit thread).
fn serve(shared: Arc<Mutex<Shared>>, queue: Arc<tx::Queue>) -> ! {
    let server = match Server::bind("cecd") {
        Ok(s) => s,
        Err(e) => {
            log::error!("cannot bind socket: {e}");
            std::process::exit(1);
        }
    };
    server.serve(move |mut c| {
        while let Ok(Some(req)) = c.recv::<CecRequest>() {
            let what = match req {
                CecRequest::Status => {
                    let st = status(&shared.lock().unwrap());
                    if c.send(&CecResponse::Status(st)).is_err() {
                        return;
                    }
                    continue;
                }
                CecRequest::Subscribe => {
                    let s = shared.lock().unwrap();
                    s.publisher.subscribe(&c, &CecResponse::Status(status(&s)));
                    continue;
                }
                CecRequest::Power { on } => {
                    shared.lock().unwrap().asleep = !on;
                    if c.send(&CecResponse::Ok).is_err() {
                        return;
                    }
                    continue;
                }
                CecRequest::ActiveSource => tx::What::ActiveSource,
                CecRequest::StandbyIfShown => {
                    if shared.lock().unwrap().active_source.is_none() {
                        if c.send(&CecResponse::NotShown).is_err() {
                            return;
                        }
                        continue;
                    }
                    tx::What::Standby
                }
                CecRequest::Standby => tx::What::Standby,
                CecRequest::Volume { up } => tx::What::Volume { up },
                CecRequest::Mute => tx::What::Mute,
            };
            // Sent by the transmit thread, after what was asked before.
            let (done, outcome) = std::sync::mpsc::channel();
            queue.push(what, Some(done));
            let resp = outcome.recv().unwrap_or(CecResponse::Error {
                message: "CEC: not sent".into(),
            });
            if c.send(&resp).is_err() {
                return;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn announces_active_source_when_the_tv_selects_our_path() {
        let map = Keymap::parse(Path::new("cec.toml"), "[keys]").unwrap();
        let shared = Mutex::new(Shared {
            adapter: None,
            tv_power_on: None,
            active_source: None,
            asleep: false,
            published: None,
            publisher: Publisher::new(),
        });
        let reply = |frame: &[u8], logical, physical| {
            handle_message(
                frame,
                logical,
                || physical,
                &map,
                &mut Keys::default(),
                Instant::now(),
                &shared,
            )
            .replies
        };
        let selected = [0x0f, 0x86, 0x10, 0];
        assert_eq!(
            reply(&selected, Some(8), Some(0x1000)),
            vec![vec![0x8f, 0x82, 0x10, 0]]
        );
        assert_eq!(
            reply(&[0x0f, 0x85], Some(8), Some(0x1000)),
            vec![vec![0x8f, 0x82, 0x10, 0]]
        );
        assert!(reply(&selected, Some(8), Some(0x2000)).is_empty());
        assert!(reply(&selected, Some(8), None).is_empty());
        assert!(reply(&selected, None, Some(0x1000)).is_empty());
        assert!(reply(&[0x0f, 0x85], Some(8), Some(0x1000)).is_empty());
    }

    #[test]
    fn answers_for_the_selected_address_until_another_source_or_standby() {
        let map = Keymap::parse(Path::new("cec.toml"), "[keys]").unwrap();
        let shared = Mutex::new(Shared {
            adapter: None,
            tv_power_on: None,
            active_source: Some(0x1000),
            asleep: false,
            published: None,
            publisher: Publisher::new(),
        });
        let reply = |frame: &[u8], address| {
            handle_message(
                frame,
                Some(4),
                || Some(address),
                &map,
                &mut Keys::default(),
                Instant::now(),
                &shared,
            )
            .replies
        };
        let request = [0x0f, 0x85];
        assert!(!reply(&request, 0x1000).is_empty());
        assert!(reply(&request, 0x2000).is_empty());
        assert!(reply(&[0x1f, 0x82, 0x20, 0], 0x1000).is_empty());
        assert!(reply(&request, 0x1000).is_empty());

        for frame in [&[0x0f, 0x36][..], &[0x0f, 0x80, 0x10, 0, 0x20, 0][..]] {
            reply(&[0x0f, 0x86, 0x10, 0], 0x1000);
            reply(frame, 0x1000);
            assert!(reply(&request, 0x1000).is_empty());
        }
    }

    fn shared(active_source: Option<u16>) -> Mutex<Shared> {
        Mutex::new(Shared {
            adapter: None,
            tv_power_on: None,
            active_source,
            asleep: false,
            published: None,
            publisher: Publisher::new(),
        })
    }

    fn react(frame: &[u8], shared: &Mutex<Shared>) -> Reaction {
        let map = Keymap::parse(Path::new("cec.toml"), "[keys]\n\"09\" = \"home\"").unwrap();
        handle_message(
            frame,
            Some(4),
            || Some(0x1000),
            &map,
            &mut Keys::default(),
            Instant::now(),
            shared,
        )
    }

    fn names(r: &Reaction) -> Vec<String> {
        r.shell.iter().map(|m| format!("{m:?}")).collect()
    }

    #[test]
    fn reports_standby_while_the_box_sleeps() {
        let s = shared(None);
        assert_eq!(react(&[0x04, 0x8f], &s).replies, vec![vec![0x40, 0x90, 0]]);
        s.lock().unwrap().asleep = true;
        assert_eq!(react(&[0x04, 0x8f], &s).replies, vec![vec![0x40, 0x90, 1]]);
    }

    #[test]
    fn tells_the_shell_when_the_tv_goes_to_standby() {
        let s = shared(Some(0x1000));
        assert_eq!(names(&react(&[0x0f, 0x36], &s)), ["TvStandby"]);
        assert_eq!(names(&react(&[0x04, 0x36], &s)), ["TvStandby"]);
        assert_eq!(s.lock().unwrap().active_source, None);
    }

    #[test]
    fn tells_the_shell_when_the_tv_switches_to_another_source_or_to_us() {
        let s = shared(None);
        // Not ours to lose.
        assert!(react(&[0x1f, 0x82, 0x20, 0], &s).shell.is_empty());
        assert_eq!(
            names(&react(&[0x0f, 0x86, 0x10, 0], &s)),
            ["SourceSelected"]
        );
        // Our own address again: still ours.
        assert!(react(&[0x0f, 0x80, 0, 0, 0x10, 0], &s).shell.is_empty());
        assert_eq!(names(&react(&[0x1f, 0x82, 0x20, 0], &s)), ["SourceLost"]);
        // Told once.
        assert!(react(&[0x0f, 0x80, 0x10, 0, 0x30, 0], &s).shell.is_empty());
        react(&[0x0f, 0x86, 0x10, 0], &s);
        assert_eq!(
            names(&react(&[0x0f, 0x80, 0x10, 0, 0x30, 0], &s)),
            ["SourceLost"]
        );
        // Another device's path selected: not us.
        assert!(react(&[0x0f, 0x86, 0x20, 0], &s).shell.is_empty());
    }

    #[test]
    fn forwards_remote_keys_with_their_release() {
        let s = shared(None);
        assert_eq!(
            names(&react(&[0x04, 0x44, 0x09], &s)),
            [
                "Key { action: Home, repeat: false, release: false }",
                "Key { action: Home, repeat: false, release: true }"
            ]
        );
        assert!(react(&[0x04, 0x44, 0x7f], &s).shell.is_empty());
    }
}
