//! Tailscale (decision 0059): downloaded when the viewer adds it, run
//! while it is the VPN in use.
//!
//! - [`command`]: download (or update), sign out, remove.
//! - [`run`]: starts tailscaled while Tailscale is the VPN in use, the box
//!   is connected and the program is there, and stops it otherwise. A
//!   thread per run of it ([`session`]) tells it what to do through its
//!   local API and publishes what it says.
//!
//! tailscaled makes its interface, the tailnet's routes (no exit node, no
//! subnet routes) and its own routing rules. netd adds only the DNS:
//! MagicDNS before the links' servers (dns.rs), as tailscaled can't write
//! resolv.conf.

use crate::Shared;
use matte_ipc::*;
use matte_tailscale::{self as ts, install, Client, Paths, Prefs, State, Status, Stopper};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::process::CommandExt;
#[cfg(test)]
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// After tailscaled stopped by itself, or didn't start, before it is
/// started again.
const RETRY: Duration = Duration::from_secs(30);
/// How long it has to make its socket.
const START: Duration = Duration::from_secs(30);
/// How long it has to stop when asked.
const STOP: Duration = Duration::from_secs(10);
/// A look at it this often, should nothing say it stopped.
const LOOK: Duration = Duration::from_secs(30);
/// Its last lines of output, logged when it stops by itself.
const LAST_LINES: usize = 40;
const DOWNLOAD_FAILED: &str =
    "Tailscale couldn't be downloaded. Check the connection and try again.";

static WAKE: OnceLock<Wake> = OnceLock::new();
static DOWNLOADING: AtomicBool = AtomicBool::new(false);
/// Asked to remove it: done by [`run`], once tailscaled is stopped.
static REMOVE: AtomicBool = AtomicBool::new(false);

/// Something it depends on changed (the links, the program).
pub fn wake() {
    if let Some(w) = WAKE.get() {
        w.wake();
    }
}

/// `/data/tailscale` and `/run/matte/tailscale` on the box.
fn paths() -> Paths {
    Paths::new(&matte_settings::data_dir(), &matte_ipc::run_dir())
}

/// tailscaled is on the box.
pub fn installed() -> bool {
    paths().program().exists()
}

/// The version on the box, if any.
fn version() -> Option<String> {
    installed().then(|| {
        std::fs::read_to_string(paths().version())
            .unwrap_or_default()
            .trim()
            .to_string()
    })
}

// ------------------------------------------------------------ requests ----

pub fn command(shared: &Shared, req: NetRequest) -> NetResponse {
    if WAKE.get().is_none() {
        return NetResponse::Error {
            message: "Tailscale isn't available here".into(),
        };
    }
    let r = match req {
        NetRequest::TailscaleInstall => download(shared),
        NetRequest::TailscaleLogout => logout(),
        NetRequest::TailscaleRemove => remove(),
        _ => Err("Not a Tailscale request".into()),
    };
    match r {
        Ok(()) => NetResponse::Ok,
        Err(message) => NetResponse::Error { message },
    }
}

/// Download it, in a thread of its own: its progress and outcome are in
/// the status.
fn download(shared: &Shared) -> Result<(), String> {
    if DOWNLOADING.swap(true, SeqCst) {
        return Ok(());
    }
    shared.lock().unwrap().set_tailscale(|t, _| {
        t.download = Some(0);
        t.download_error = None;
    });
    let shared = shared.clone();
    std::thread::spawn(move || {
        let r = fetch(&shared);
        shared.lock().unwrap().set_tailscale(|t, _| {
            t.download = None;
            t.download_error = r.err();
        });
        DOWNLOADING.store(false, SeqCst);
        wake();
    });
    Ok(())
}

/// The latest version, checked and put in place (over the one there: a
/// running tailscaled is started again by [`run`]).
fn fetch(shared: &Shared) -> Result<(), String> {
    let arch = install::arch().ok_or("Tailscale isn't made for this box")?;
    let http = matte_http::Client::new(Duration::from_secs(10), Duration::from_secs(600));
    let get = |what: &str, url: &str, limit: u64| {
        http.get(url, &Vec::new(), limit).map_err(|e| {
            log::warn!("tailscale: {what}: {e}");
            DOWNLOAD_FAILED.to_string()
        })
    };
    let unexpected = |e: String| {
        log::error!("tailscale: {e}");
        "Tailscale's download isn't as expected. Try again later.".to_string()
    };
    let index = get("index", install::INDEX, 1 << 20)?;
    let release = install::Release::from_index(&index, arch).map_err(unexpected)?;
    if version().as_ref() == Some(&release.version) {
        return Ok(());
    }
    let sum = get("checksum", &release.sha256_url(), 4096)?;
    let sum = install::parse_sha256(&String::from_utf8_lossy(&sum)).map_err(unexpected)?;
    let mut shown = 0;
    let archive = http
        .get_progress(&release.url(), &Vec::new(), install::MAX_ARCHIVE, |n| {
            // A status a megabyte, not one a read.
            if n >> 20 != shown {
                shown = n >> 20;
                shared
                    .lock()
                    .unwrap()
                    .set_tailscale(|t, _| t.download = Some(n));
            }
        })
        .map_err(|e| {
            log::warn!("tailscale: archive: {e}");
            DOWNLOAD_FAILED.to_string()
        })?;
    let program = install::unpack(&archive, &sum).map_err(unexpected)?;
    drop(archive);
    let p = paths();
    let put = || -> std::io::Result<()> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(&p.dir)?;
        install::install(&program, &p.dir)?;
        std::fs::write(p.version(), &release.version)
    };
    put().map_err(|e| {
        log::error!("tailscale: can't install: {e}");
        "Tailscale couldn't be saved on the box".to_string()
    })?;
    log::info!("tailscale: {} installed", release.version);
    Ok(())
}

fn logout() -> Result<(), String> {
    match Client::new(paths().socket()).logout() {
        Ok(()) => Ok(()),
        // Not running: its keys go, which is signing out for the box.
        Err(ts::Error::NotRunning) => forget(),
        Err(e) => {
            log::warn!("tailscale: can't sign out: {e}");
            Err("Tailscale couldn't sign out. Try again.".into())
        }
    }
}

fn forget() -> Result<(), String> {
    match std::fs::remove_dir_all(paths().state()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            log::error!("tailscale: can't remove its state: {e}");
            Err("Tailscale couldn't sign out. Try again.".into())
        }
        _ => Ok(()),
    }
}

fn remove() -> Result<(), String> {
    // Signed out first, so the box leaves the tailnet's list; its keys go
    // with the rest anyway.
    let _ = Client::new(paths().socket()).logout();
    let mut store = matte_settings::Store::open();
    let ours = |v: &Option<String>| v.as_deref() == Some(TAILSCALE);
    if ours(&store.get().vpn_active) || ours(&store.get().vpn_at_startup) {
        store
            .update(move |s| {
                for v in [&mut s.vpn_active, &mut s.vpn_at_startup] {
                    if ours(v) {
                        *v = None;
                    }
                }
            })
            .map_err(|e| {
                log::error!("tailscale: can't save the settings: {e}");
                "Tailscale couldn't be removed. Try again.".to_string()
            })?;
    }
    REMOVE.store(true, SeqCst);
    wake();
    Ok(())
}

/// The program and its state: what is in its folder (a mount point, which
/// stays).
fn delete() {
    let Ok(dir) = std::fs::read_dir(paths().dir) else {
        return;
    };
    for e in dir.flatten() {
        let p = e.path();
        let r = match e.file_type() {
            Ok(t) if t.is_dir() => std::fs::remove_dir_all(&p),
            _ => std::fs::remove_file(&p),
        };
        if let Err(e) = r {
            log::error!("tailscale: can't remove {}: {e}", p.display());
        }
    }
    log::info!("tailscale: removed");
}

// -------------------------------------------------------------- daemon ----

/// tailscaled, running.
struct Daemon {
    child: Child,
    version: String,
    /// Its session's watch, to end it.
    stopper: Arc<Mutex<Option<Stopper>>>,
    /// Its session publishes while this holds.
    live: Arc<AtomicBool>,
    /// Its session ended.
    ended: Arc<AtomicBool>,
    output: Arc<Mutex<VecDeque<String>>>,
}

impl Daemon {
    fn start(version: String, shared: &Shared) -> std::io::Result<Self> {
        let p = paths();
        // Made by init for its mount, or by an older netd: its user goes
        // through it to its state.
        std::fs::set_permissions(&p.dir, std::fs::Permissions::from_mode(0o755))?;
        for dir in [p.state(), p.run.clone()] {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&dir)?;
            std::os::unix::fs::chown(&dir, Some(ts::UID), Some(ts::UID))?;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        }
        // The kernel makes it root's only (udev, which Matte hasn't, opens
        // it to all): its user's, as nothing else here uses it.
        let tun = std::path::Path::new("/dev/net/tun");
        if tun.metadata()?.mode() & 0o006 != 0o006 {
            std::os::unix::fs::chown(tun, Some(ts::UID), Some(ts::UID))?;
        }
        // Left by one that was killed.
        let _ = std::fs::remove_file(p.socket());
        let mut cmd = Command::new(p.program());
        cmd.args(p.daemon_args())
            .env_clear()
            .env("HOME", p.state())
            .envs(test_env())
            .current_dir(p.state())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        // SAFETY: only system calls between fork and exec.
        unsafe { cmd.pre_exec(drop_privileges) };
        let mut child = cmd.spawn()?;
        // Kept, not logged: it says a lot.
        let output = Arc::new(Mutex::new(VecDeque::new()));
        if let Some(err) = child.stderr.take() {
            let output = output.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    let mut o = output.lock().unwrap();
                    if o.len() == LAST_LINES {
                        o.pop_front();
                    }
                    o.push_back(line);
                }
            });
        }
        let d = Self {
            child,
            version,
            stopper: Default::default(),
            live: Arc::new(AtomicBool::new(true)),
            ended: Default::default(),
            output,
        };
        let (shared, stopper, live, ended) = (
            shared.clone(),
            d.stopper.clone(),
            d.live.clone(),
            d.ended.clone(),
        );
        std::thread::spawn(move || {
            session(&shared, &stopper, &live);
            ended.store(true, SeqCst);
            wake();
        });
        log::info!("tailscale: {} started", d.version);
        Ok(d)
    }

    /// It stopped by itself, or its session did.
    fn failed(&mut self) -> bool {
        let exited = self.child.try_wait().ok().flatten();
        if let Some(e) = exited {
            log::warn!("tailscale: tailscaled stopped ({e}); it said:");
            for line in self.output.lock().unwrap().iter() {
                log::warn!("tailscaled: {line}");
            }
        }
        exited.is_some() || self.ended.load(SeqCst)
    }

    fn stop(mut self, shared: &Shared) {
        self.live.store(false, SeqCst);
        if let Some(s) = self.stopper.lock().unwrap().take() {
            s.stop();
        }
        // SIGTERM: it takes its routes and interface away.
        unsafe { libc::kill(self.child.id() as i32, libc::SIGTERM) };
        let until = Instant::now() + STOP;
        while self.child.try_wait().ok().flatten().is_none() {
            if Instant::now() >= until {
                log::warn!("tailscale: tailscaled doesn't stop: killed");
                let _ = self.child.kill();
                let _ = self.child.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        shared.lock().unwrap().set_magic_dns(None);
        log::info!("tailscale: stopped");
    }
}

/// In the child, before exec: tailscaled's user, with only the two
/// capabilities it needs, kept across exec (ambient ones), and no way to
/// gain more.
fn drop_privileges() -> std::io::Result<()> {
    const CAP_NET_ADMIN: u32 = 12;
    const CAP_NET_RAW: u32 = 13;
    const CAPS: u32 = (1 << CAP_NET_ADMIN) | (1 << CAP_NET_RAW);
    #[repr(C)]
    struct Header {
        version: u32,
        pid: i32,
    }
    #[repr(C)]
    struct Data {
        effective: u32,
        permitted: u32,
        inheritable: u32,
    }
    let header = Header {
        version: 0x2008_0522, // _LINUX_CAPABILITY_VERSION_3
        pid: 0,
    };
    let data = [
        Data {
            effective: CAPS,
            permitted: CAPS,
            inheritable: CAPS,
        },
        Data {
            effective: 0,
            permitted: 0,
            inheritable: 0,
        },
    ];
    let uid = ts::UID;
    let ok = unsafe {
        libc::prctl(libc::PR_SET_KEEPCAPS, 1, 0, 0, 0) == 0
            && libc::setgroups(0, std::ptr::null()) == 0
            && libc::setresgid(uid, uid, uid) == 0
            && libc::setresuid(uid, uid, uid) == 0
            && libc::syscall(libc::SYS_capset, &header, data.as_ptr()) == 0
            && [CAP_NET_ADMIN, CAP_NET_RAW].iter().all(|&c| {
                libc::prctl(
                    libc::PR_CAP_AMBIENT,
                    libc::PR_CAP_AMBIENT_RAISE as libc::c_ulong,
                    c as libc::c_ulong,
                    0 as libc::c_ulong,
                    0 as libc::c_ulong,
                ) == 0
            })
            // After the uid changed, which clears it: stops with netd.
            && libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM, 0, 0, 0) == 0
            && libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
    };
    if ok {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

// ------------------------------------------------------------- session ----

/// One run of tailscaled: start it as the box wants it, ask for a sign-in
/// when it needs one, and publish what it says, until it ends.
fn session(shared: &Shared, stopper: &Mutex<Option<Stopper>>, live: &AtomicBool) {
    let client = Client::new(paths().socket());
    let started = Instant::now();
    let watch = loop {
        match client.watch() {
            Ok(w) => break w,
            Err(ts::Error::NotRunning) if started.elapsed() < START && live.load(SeqCst) => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) => {
                log::warn!("tailscale: can't watch it: {e}");
                return;
            }
        }
    };
    match watch.stopper() {
        Ok(s) => *stopper.lock().unwrap() = Some(s),
        Err(e) => {
            log::warn!("tailscale: {e}");
            return;
        }
    }
    let mut prefs = Prefs::new(&crate::lease::hostname());
    prefs.control_url = test_env()
        .into_iter()
        .find_map(|(k, v)| (k == "TS_CONTROL_URL").then_some(v))
        .unwrap_or_default();
    if let Err(e) = client.start(&prefs) {
        log::error!("tailscale: can't start it: {e}");
        return;
    }
    let mut asked = false;
    for n in watch {
        let n = match n {
            Ok(n) => n,
            Err(e) => {
                log::warn!("tailscale: {e}");
                break;
            }
        };
        if let Some(m) = &n.err_message {
            log::warn!("tailscale: {m}");
        }
        match n.state {
            // Once a sign-in: the address comes as an event. Signing out
            // turned it off: on again first.
            Some(State::NeedsLogin) if !asked => {
                asked = true;
                if let Err(e) = client.start(&prefs).and_then(|()| client.login()) {
                    log::warn!("tailscale: can't ask for a sign-in: {e}");
                }
            }
            Some(State::Running) => asked = false,
            _ => {}
        }
        if n.changes_status() || n.browse_to_url.is_some() {
            match client.status() {
                Ok(s) => publish(shared, live, &s),
                Err(e) => log::warn!("tailscale: can't read its status: {e}"),
            }
        }
    }
}

/// What tailscaled's status says, in netd's.
fn publish(shared: &Shared, live: &AtomicBool, s: &Status) {
    let running = s.backend_state == State::Running;
    let state = match s.backend_state {
        State::Running => VpnState::Connected,
        State::NeedsMachineAuth => VpnState::Failed {
            message: "An administrator of the tailnet has to approve this box".into(),
        },
        State::InUseOtherUser => VpnState::Failed {
            message: "Tailscale is in use by another account".into(),
        },
        _ => VpnState::Connecting,
    };
    let tailnet = s.current_tailnet.as_ref().filter(|_| running);
    let magic = tailnet
        .filter(|t| t.magic_dns_enabled)
        .map(|t| t.magic_dns_suffix.trim_end_matches('.'))
        .filter(|d| domain(d))
        .map(String::from);
    let mut shared = shared.lock().unwrap();
    // Stopped since: what it said no longer holds.
    if !live.load(SeqCst) {
        return;
    }
    shared.set_magic_dns(magic);
    shared.set_tailscale(|t, st| {
        t.update = s
            .client_version
            .as_ref()
            .filter(|v| !v.running_latest && !v.latest_version.is_empty())
            .map(|v| v.latest_version.clone());
        t.login_url = Some(s.auth_url.clone())
            .filter(|u| !u.is_empty() && s.backend_state == State::NeedsLogin);
        t.account = s
            .account()
            .filter(|_| running)
            .map(|u| u.login_name.clone());
        t.tailnet = tailnet.map(|t| t.name.clone());
        t.addresses = s.tailscale_ips.iter().map(|a| a.to_string()).collect();
        t.devices = s
            .peers()
            .into_iter()
            .map(|p| TailscaleDevice {
                name: p.host_name.clone(),
                address: p
                    .tailscale_ips
                    .iter()
                    .find(|a| a.is_ipv4())
                    .map(|a| a.to_string())
                    .unwrap_or_default(),
                os: p.os.clone(),
                online: p.online,
            })
            .collect();
        *st = Some(state);
    });
}

/// tools/tailscale-test.sh's: a Headscale server (its address), and its
/// relay in plain HTTP. Nothing on the box.
fn test_env() -> Vec<(String, String)> {
    if !cfg!(test) {
        return Vec::new();
    }
    ["TS_CONTROL_URL", "TS_DEBUG_USE_DERP_HTTP"]
        .into_iter()
        .filter_map(|k| Some((k.to_string(), std::env::var(k).ok()?)))
        .collect()
}

/// A name fit for resolv.conf's `search` line.
fn domain(d: &str) -> bool {
    !d.is_empty()
        && d.len() <= 253
        && d.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

/// What a run of tailscaled said, once it is over.
fn clear(t: &mut TailscaleStatus) {
    t.login_url = None;
    t.account = None;
    t.tailnet = None;
    t.addresses.clear();
    t.devices.clear();
}

// ---------------------------------------------------------------- loop ----

/// Keep tailscaled running as the settings say, forever (in its own thread).
pub fn run(shared: Shared) {
    let wake = WAKE.get_or_init(Wake::new);
    let mut settings = matte_settings::Reader::watched(self::wake);
    let mut daemon: Option<Daemon> = None;
    // Why it failed, and when to try again.
    let mut failed: Option<(&str, Instant)> = None;
    loop {
        if REMOVE.swap(false, SeqCst) {
            if let Some(d) = daemon.take() {
                d.stop(&shared);
            }
            delete();
            failed = None;
            shared
                .lock()
                .unwrap()
                .set_tailscale(|t, _| *t = TailscaleStatus::default());
        }
        let version = version();
        let active = settings.get().vpn_active.as_deref() == Some(TAILSCALE);
        let link = {
            let s = shared.lock().unwrap();
            s.status
                .interfaces
                .iter()
                .any(|i| i.state == LinkState::Connected)
        };
        let want = active && link && version.is_some();
        if let Some(mut d) = daemon.take() {
            if d.failed() {
                d.stop(&shared);
                failed = Some(("Tailscale stopped unexpectedly", Instant::now() + RETRY));
            } else if !want || version.as_ref() != Some(&d.version) {
                d.stop(&shared);
            } else {
                daemon = Some(d);
            }
        }
        if !want {
            failed = None;
        }
        let mut started = false;
        if let Some(v) = version.clone().filter(|_| want && daemon.is_none()) {
            if failed.is_none_or(|f| Instant::now() >= f.1) {
                match Daemon::start(v, &shared) {
                    Ok(d) => {
                        daemon = Some(d);
                        started = true;
                    }
                    Err(e) => {
                        log::error!("tailscale: can't start tailscaled: {e}");
                        failed = Some(("The box couldn't start Tailscale", Instant::now() + RETRY));
                    }
                }
            }
        }
        // What its session doesn't say.
        let state = match (&daemon, failed) {
            _ if !active => None,
            _ if version.is_none() => Some(VpnState::Failed {
                message: "Tailscale isn't on the box any more: add it again".into(),
            }),
            _ if !link => Some(VpnState::NoNetwork),
            (Some(_), _) if started => Some(VpnState::Connecting),
            (Some(_), _) => None,
            (None, Some((why, _))) => Some(VpnState::Failed {
                message: why.into(),
            }),
            (None, None) => Some(VpnState::Connecting),
        };
        let running = daemon.is_some();
        shared.lock().unwrap().set_tailscale(|t, st| {
            t.version = version;
            if !running || started {
                clear(t);
            }
            if !running || state.is_some() {
                *st = state;
            }
        });
        let next = match (&daemon, failed) {
            (Some(_), _) => Some(Instant::now() + LOOK),
            (None, Some((_, retry))) => Some(retry),
            _ => None,
        };
        wake.wait(next);
    }
}

#[cfg(test)]
mod tests;
