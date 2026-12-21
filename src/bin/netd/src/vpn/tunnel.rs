//! The tunnel itself: made, looked at, and what to do when it fails.

use super::barrier::{Barrier, DnsWindow};
use super::files::Saved;
use super::{server_route, Underlay, ANSWER, IFACE, KEEPALIVE, METRIC, MTU, RETRY, STALE};
use crate::{wg, Ctl, Shared};
use std::net::{Ipv4Addr, SocketAddrV4, ToSocketAddrs};
use std::time::{Duration, Instant, SystemTime};
use matte_wireguard::Config;

pub(super) struct Tunnel {
    pub(super) id: String,
    /// As it was opened with: changed since, the tunnel is made again.
    pub(super) config: Config,
    pub(super) link: Underlay,
    pub(super) started: Instant,
    /// Routes to the servers, outside the tunnel: removed with it.
    pinned: Vec<wg::Route>,
    /// Its routes and DNS servers are in place: the server answers.
    pub(super) in_use: bool,
    pub(super) next_look: Instant,
}

impl Tunnel {
    /// Make the interface and start the handshake.
    pub(super) fn open(s: &Saved, link: Underlay, barrier: Barrier, shared: &Shared) -> Result<Self, String> {
        let named = |p: &matte_wireguard::Peer| {
            let e = p.endpoint.as_ref();
            e.is_some_and(|e| e.host.parse::<Ipv4Addr>().is_err())
        };
        let window = (barrier.up && s.config.peers.iter().any(named))
            .then(|| DnsWindow::open(&link, barrier, shared));
        let peers = s
            .config
            .peers
            .iter()
            .map(|p| {
                let endpoint = match &p.endpoint {
                    None => None,
                    Some(e) => Some(resolve(&e.host, e.port)?),
                };
                Ok(wg::Peer {
                    public_key: p.public_key.clone(),
                    preshared_key: p.preshared_key.clone(),
                    endpoint,
                    allowed_ips: p.allowed_ips.clone(),
                    keepalive: p.keepalive.filter(|k| *k != 0).unwrap_or(KEEPALIVE),
                })
            })
            .collect::<Result<Vec<_>, String>>();
        drop(window);
        let peers = peers?;
        let failed = |what: &str, e: std::io::Error| {
            log::error!("vpn: can't {what}: {e}");
            matte_i18n::tr!("The box couldn't set up the VPN")
        };
        wg::create(IFACE, s.config.mtu.unwrap_or(MTU))
            .map_err(|e| failed("make the interface", e))?;
        let now = Instant::now();
        // From here on, dropping it cleans up.
        let mut t = Self {
            id: s.id.clone(),
            config: s.config.clone(),
            link,
            started: now,
            pinned: Vec::new(),
            in_use: false,
            next_look: now + Duration::from_millis(250),
        };
        wg::configure(IFACE, &s.config.private_key, s.config.listen_port, &peers)
            .map_err(|e| failed("configure the interface", e))?;
        let index = wg::index(&t.link.iface).ok_or(matte_i18n::tr!("The network connection was lost"))?;
        for server in peers.iter().filter_map(|p| p.endpoint) {
            if let Some(r) = server_route(*server.ip(), &t.link, index) {
                wg::add_route(&r).map_err(|e| failed("add the server's route", e))?;
                if !t.pinned.contains(&r) {
                    t.pinned.push(r);
                }
            }
        }
        // Only the box's own address: its network, if it is to go through
        // the tunnel, is in AllowedIPs, and gets its route with the others.
        let ctl = Ctl::new().map_err(|e| failed("open a socket", e))?;
        ctl.set_addr(IFACE, s.config.address.address, Ipv4Addr::BROADCAST)
            .and_then(|()| ctl.set_up(IFACE))
            .map_err(|e| failed("bring the interface up", e))?;
        Ok(t)
    }

    /// The server answers: send traffic through it.
    pub(super) fn use_it(&mut self, c: &Config, shared: &Shared) -> std::io::Result<()> {
        let index = wg::index(IFACE).ok_or(std::io::ErrorKind::NotFound)?;
        for to in c.routes() {
            wg::add_route(&wg::Route {
                to,
                index,
                gateway: None,
                metric: METRIC,
            })?;
        }
        shared.lock().unwrap().set_vpn_dns(c.dns.clone(), false);
        self.in_use = true;
        Ok(())
    }

    pub(super) fn close(self, barrier: Barrier, shared: &Shared) {
        shared.lock().unwrap().set_vpn_dns(vec![], barrier.all);
        // Drop does the rest.
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        if let Err(e) = wg::delete(IFACE) {
            log::warn!("vpn: can't delete {IFACE}: {e}");
        }
        for r in &self.pinned {
            // Gone already if its link is.
            let _ = wg::del_route(r);
        }
    }
}

fn resolve(host: &str, port: u16) -> Result<SocketAddrV4, String> {
    let found = (host, port).to_socket_addrs().map_err(|e| {
        log::warn!("vpn: can't resolve the server's name: {e}");
        matte_i18n::tr!("The VPN server's name wasn't found")
    })?;
    found
        .filter_map(|a| match a {
            std::net::SocketAddr::V4(a) => Some(a),
            _ => None,
        })
        .next()
        .ok_or_else(|| matte_i18n::tr!("The VPN server has no IPv4 address").into())
}

/// How long ago a handshake was; one in the future (the clock went back)
/// counts as now.
pub(super) fn age(handshake: u64) -> Duration {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    now.saturating_sub(Duration::from_secs(handshake))
}

pub(super) const NO_ANSWER: &str = "The VPN server doesn't answer";

/// What a look at the tunnel found.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// The server answers; look again after this long.
    Alive(Duration),
    /// No answer yet; look again after this long.
    Waiting(Duration),
    /// No answer in time.
    Dead,
}

/// `age`: of the last handshake; `open`: how long the tunnel has been.
pub(super) fn look(age: Option<Duration>, open: Duration) -> Look {
    match age {
        Some(a) if a < STALE => Look::Alive(STALE - a),
        Some(_) => Look::Dead,
        None if open < ANSWER => {
            // Quick at first (an answer takes a round trip), then slower.
            Look::Waiting((open / 2).clamp(Duration::from_millis(250), Duration::from_secs(2)))
        }
        None => Look::Dead,
    }
}

/// The last failure, until it works or something changes.
pub(super) struct Failure {
    pub(super) id: String,
    pub(super) config: Config,
    pub(super) link: Underlay,
    pub(super) why: String,
    pub(super) retry: Instant,
}

impl Failure {
    pub(super) fn new(s: &Saved, link: &Underlay, why: String) -> Self {
        Self {
            id: s.id.clone(),
            config: s.config.clone(),
            link: link.clone(),
            why,
            retry: Instant::now() + RETRY,
        }
    }
}
