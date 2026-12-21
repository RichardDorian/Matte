//! VPN: one WireGuard tunnel at a time (decision 0032).
//!
//! Policy:
//! - Configurations are saved in /data/wireguard, one file each, private to
//!   root. The `vpn_active` setting names the one in use. When
//!   the box starts, that is the one `vpn_at_startup` names, or none.
//! - The tunnel goes over the preferred link (Ethernet, then Wi-Fi), and is
//!   made again when that link or its lease changes.
//! - Its routes and DNS servers are in place only while the server answers:
//!   a server that is down doesn't cut the box off. Without the tunnel,
//!   traffic goes out directly, unless the VPN has its kill switch on.
//! - The kill switch (`vpn_kill_switch`) refuses what should go through the
//!   VPN whenever the tunnel isn't there to take it (see `Barrier`): from
//!   before the first link is configured until the viewer turns the VPN off.
//! - The local network always stays reachable directly: its route wins over
//!   the same one through the tunnel.
//! - A tunnel that gets no answer is taken down and made again, its
//!   server's name resolved again (its address may have changed).
//! - The tunnel carries IPv4 only: while one that should take IPv6 too is in
//!   use (connected, or behind its kill switch), the links have no IPv6
//!   (see `set_ipv6`), so that nothing goes around it.
//!
//! The kernel does the rest (handshakes, encryption) and has no event for a
//! handshake: netd looks when one is due (see `Tunnel::next_look`).

mod barrier;
mod files;
mod tunnel;

use crate::{wg, Shared};
use barrier::{set_ipv6, Barrier};
use files::{change, dir, load, profile, remove, save, Saved};
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tunnel::{age, look, Failure, Look, Tunnel, NO_ANSWER};
use matte_ipc::*;
use matte_wireguard::{Cidr, Config};

const IFACE: &str = "wg0";
/// WireGuard's usual MTU: 1500 less its headers (over IPv6, the larger).
const MTU: u16 = 1420;
/// Lower than Ethernet's and Wi-Fi's default routes, higher than the
/// connected networks' own routes (0).
const METRIC: u32 = 50;
/// The kill switch's: after the tunnel's routes, before any link's.
const BARRIER_METRIC: u32 = 60;
/// Keeps the tunnel open through the router's NAT, and makes the kernel
/// start the handshake by itself.
const KEEPALIVE: u16 = 25;
/// How long a server has to answer before the viewer is told it doesn't.
const ANSWER: Duration = Duration::from_secs(20);
/// Before trying again after a failure.
const RETRY: Duration = Duration::from_secs(30);
/// With keepalives, a live tunnel has a new handshake every 2 minutes, or 3
/// at the very most: older than this, the server is gone.
const STALE: Duration = Duration::from_secs(200);
/// Saved configurations, at most.
const MAX_PROFILES: usize = 32;
const MAX_NAME: usize = 40;

static WAKE: OnceLock<Wake> = OnceLock::new();
/// Saving and removing one at a time.
static FILES: Mutex<()> = Mutex::new(());

/// Something the tunnel depends on changed (the links, the files).
pub fn wake() {
    if let Some(w) = WAKE.get() {
        w.wake();
    }
}

/// A request about the saved configurations.
pub fn command(req: NetRequest) -> NetResponse {
    if WAKE.get().is_none() {
        return NetResponse::Error {
            message: matte_i18n::tr!("VPNs aren't available here").into(),
        };
    }
    let r = match req {
        NetRequest::VpnImport { name, config } => save(&dir(), &name, &config).map(|id| {
            log::info!("vpn: {id} saved");
            NetResponse::VpnAdded { id }
        }),
        NetRequest::VpnEdit { id, changes } => change(&dir(), &id, changes).map(|()| {
            log::info!("vpn: {id} changed");
            NetResponse::Ok
        }),
        NetRequest::VpnRemove { id } => remove(&dir(), &id).map(|()| {
            log::info!("vpn: {id} removed");
            NetResponse::Ok
        }),
        _ => Err("Not a VPN request".into()),
    };
    wake();
    r.unwrap_or_else(|message| NetResponse::Error { message })
}

/// What the tunnel in use has carried. Read when asked: Settings does while
/// it shows it.
pub fn stats(shared: &Shared) -> NetResponse {
    let (id, since) = {
        let s = shared.lock().unwrap();
        let id = s.status.vpn.as_ref().and_then(|v| v.active.clone());
        (id, s.vpn_since)
    };
    match (id, since, wg::stats(IFACE)) {
        (Some(id), Some(since), Ok(s)) => NetResponse::VpnStats(VpnStats {
            id,
            connected_secs: since.elapsed().as_secs(),
            handshake_secs: s.handshake.map_or(0, |h| age(h).as_secs()),
            received: s.received,
            sent: s.sent,
            server: s.server.map(|a| a.to_string()).unwrap_or_default(),
        }),
        _ => NetResponse::Error {
            message: matte_i18n::tr!("The VPN isn't connected").into(),
        },
    }
}

// ---------------------------------------------------------- underneath ----

/// The link the tunnel goes over.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Underlay {
    iface: String,
    network: Cidr,
    gateway: Option<Ipv4Addr>,
}

/// The preferred connected link: Ethernet, then Wi-Fi.
fn underlay(interfaces: &[Interface]) -> Option<Underlay> {
    let up = |kind| {
        interfaces.iter().find_map(|i| {
            let c = i
                .ipv4
                .as_ref()
                .filter(|_| i.kind == kind && i.state == LinkState::Connected)?;
            Some(Underlay {
                iface: i.name.clone(),
                network: Cidr {
                    address: c.address.parse().ok()?,
                    prefix: c.prefix_len,
                },
                gateway: c.gateway.as_ref().and_then(|g| g.parse().ok()),
            })
        })
    };
    up(LinkKind::Ethernet).or_else(|| up(LinkKind::Wifi))
}

/// The route that keeps the tunnel's own packets to `server` out of the
/// tunnel. None to the box itself (the smoke test's server).
fn server_route(server: Ipv4Addr, link: &Underlay, index: u32) -> Option<wg::Route> {
    if server.is_loopback() {
        return None;
    }
    let gateway = if link.network.contains(server) {
        None
    } else {
        Some(link.gateway?)
    };
    Some(wg::Route {
        to: Cidr {
            address: server,
            prefix: 32,
        },
        index,
        gateway,
        metric: 0,
    })
}

/// The VPN in use, and whether its kill switch is on.
fn wanted<'a>(s: &matte_settings::Settings, saved: &'a [Saved]) -> (Option<&'a Saved>, bool) {
    let want = s
        .vpn_active
        .as_ref()
        .and_then(|id| saved.iter().find(|s| s.id == *id));
    let kill = want.is_some_and(|w| s.vpn_kill_switch.contains(&w.id));
    (want, kill)
}

/// Before any link is configured: choose the VPN the box starts with, and
/// set its kill switch, so that nothing gets out before the tunnel is made.
pub fn prepare(shared: &Shared) {
    at_startup(
        &matte_ipc::run_dir().join("vpn-started"),
        &dir(),
        &mut matte_settings::Store::open(),
    );
    let saved = load(&dir());
    let mut settings = matte_settings::Reader::new();
    let (want, kill) = wanted(settings.get(), &saved);
    let barrier = Barrier::set(want.filter(|_| kill).map(|w| &w.config));
    if barrier.up {
        log::info!("vpn: kill switch on");
    }
    // No tunnel yet: only the kill switch keeps IPv6 off. A netd that was
    // killed may have left it off; `run` gives it back if it should be.
    set_ipv6(
        barrier.up && want.is_some_and(|w| w.config.wants_ipv6()),
        shared,
    );
    shared.lock().unwrap().set_vpn_dns(vec![], barrier.all);
    // Left by a netd that was killed: only now that the barrier is there.
    if wg::index(IFACE).is_some() {
        let _ = wg::delete(IFACE);
    }
}

/// The first run since the box started (`marker`, in /run, isn't there
/// yet): use the VPN chosen for startup, or none. A netd that is only
/// restarted leaves the one in use alone.
fn at_startup(marker: &Path, dir: &Path, store: &mut matte_settings::Store) {
    if marker.exists() {
        return;
    }
    let mark = || {
        std::fs::create_dir_all(marker.parent().unwrap_or(Path::new("/")))?;
        std::fs::write(marker, "")
    };
    if let Err(e) = mark() {
        log::warn!("vpn: {}: {e}", marker.display());
    }
    let saved = load(dir);
    let start = store.get().vpn_at_startup.clone().filter(|id| {
        saved.iter().any(|s| s.id == *id) || (id == TAILSCALE && crate::tailscale::installed())
    });
    if store.get().vpn_active != start {
        if let Err(e) = store.update(move |s| s.vpn_active = start.clone()) {
            log::error!("vpn: can't save the settings: {e}");
        }
    }
}

/// Keep the tunnel as the settings say, forever (in its own thread).
pub fn run(shared: Shared) {
    let wake = WAKE.get_or_init(Wake::new);
    let mut settings = matte_settings::Reader::watched(self::wake);
    let mut tunnel: Option<Tunnel> = None;
    let mut failed: Option<Failure> = None;
    let mut had_barrier = None;
    loop {
        let saved = load(&dir());
        let (want, kill) = wanted(settings.get(), &saved);
        // First, so that closing the tunnel below lets nothing out.
        let barrier = Barrier::set(want.filter(|_| kill).map(|w| &w.config));
        if had_barrier
            .replace(barrier.up)
            .is_some_and(|b| b != barrier.up)
        {
            log::info!("vpn: kill switch {}", if barrier.up { "on" } else { "off" });
        }
        // With it, at once; given back only below, once the tunnel is known.
        let ipv6_kept_in = want.is_some_and(|w| w.config.wants_ipv6());
        if barrier.up && ipv6_kept_in {
            set_ipv6(true, &shared);
        }
        let link = underlay(&shared.lock().unwrap().status.interfaces);

        // Not this one any more, or changed, or not over this link.
        let keep = |id: &str, c: &Config, l: &Underlay| {
            want.is_some_and(|w| w.id == id && w.config == *c)
                && link.as_ref().is_some_and(|x| x == l)
        };
        if let Some(t) = tunnel.take_if(|t| !keep(&t.id, &t.config, &t.link)) {
            log::info!("vpn: {} closed", t.id);
            t.close(barrier, &shared);
        }
        if !tunnel.as_ref().is_some_and(|t| t.in_use) {
            shared.lock().unwrap().set_vpn_dns(vec![], barrier.all);
        }
        if failed
            .as_ref()
            .is_some_and(|f| !keep(&f.id, &f.config, &f.link))
        {
            failed = None;
        }

        let mut state = VpnState::Off;
        let mut next = None;
        if let Some(w) = want {
            state = match &link {
                None => VpnState::NoNetwork,
                Some(link) => connect(w, link, &mut tunnel, &mut failed, &saved, barrier, &shared),
            };
            next = match (&tunnel, &failed) {
                (Some(t), _) => Some(t.next_look),
                (None, Some(f)) => Some(f.retry),
                _ => None,
            };
        }
        let in_use = barrier.up || tunnel.as_ref().is_some_and(|t| t.in_use);
        set_ipv6(in_use && ipv6_kept_in, &shared);
        publish(&shared, &saved, want, barrier, state);
        wake.wait(next);
    }
}

/// Over `link`: make the tunnel if it is due, look whether its server
/// answers, and say where it stands.
fn connect(
    w: &Saved,
    link: &Underlay,
    tunnel: &mut Option<Tunnel>,
    failed: &mut Option<Failure>,
    saved: &[Saved],
    barrier: Barrier,
    shared: &Shared,
) -> VpnState {
    let due = failed.as_ref().is_none_or(|f| Instant::now() >= f.retry);
    if tunnel.is_none() && due {
        if failed.is_none() {
            publish(shared, saved, Some(w), barrier, VpnState::Connecting);
        }
        match Tunnel::open(w, link.clone(), barrier, shared) {
            Ok(t) => {
                log::info!("vpn: {} connecting over {}", w.id, link.iface);
                *tunnel = Some(t);
            }
            Err(e) => {
                log::warn!("vpn: {}: {e}", w.id);
                *failed = Some(Failure::new(w, link, e));
            }
        }
    }
    if let Some(mut t) = tunnel.take() {
        let stats = wg::stats(IFACE).unwrap_or_else(|e| {
            log::warn!("vpn: can't read the tunnel's state: {e}");
            Default::default()
        });
        let mut seen = look(stats.handshake.map(age), t.started.elapsed());
        if matches!(seen, Look::Alive(_)) && !t.in_use {
            match t.use_it(&w.config, shared) {
                Ok(()) => log::info!("vpn: {} connected", w.id),
                Err(e) => {
                    log::error!("vpn: can't add its routes: {e}");
                    seen = Look::Dead;
                }
            }
        }
        match seen {
            Look::Alive(d) => {
                *failed = None;
                t.next_look = Instant::now() + d;
                *tunnel = Some(t);
            }
            Look::Waiting(d) => {
                t.next_look = Instant::now() + d;
                *tunnel = Some(t);
            }
            Look::Dead => {
                log::warn!("vpn: {}: no answer from the server", w.id);
                t.close(barrier, shared);
                *failed = Some(Failure::new(w, link, NO_ANSWER.into()));
            }
        }
    }
    match (&*tunnel, &*failed) {
        (Some(t), _) if t.in_use => VpnState::Connected,
        // Trying again: what went wrong stays on screen.
        (_, Some(f)) => VpnState::Failed {
            message: f.why.clone(),
        },
        _ => VpnState::Connecting,
    }
}

fn publish(
    shared: &Shared,
    saved: &[Saved],
    active: Option<&Saved>,
    barrier: Barrier,
    state: VpnState,
) {
    let blocked = match barrier {
        Barrier { up: false, .. } => VpnBlocked::Nothing,
        _ if state == VpnState::Connected => VpnBlocked::Nothing,
        Barrier { all: true, .. } => VpnBlocked::Internet,
        _ => VpnBlocked::Networks,
    };
    shared.lock().unwrap().set_vpn(VpnStatus {
        profiles: saved.iter().map(profile).collect(),
        active: active.map(|a| a.id.clone()),
        state,
        kill_switch: barrier.up,
        blocked,
        // Its own part: State::set_vpn adds it.
        tailscale: Default::default(),
    });
}

#[cfg(test)]
mod tests;
