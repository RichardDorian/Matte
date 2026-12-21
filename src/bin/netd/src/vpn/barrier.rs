//! What keeps traffic from going around the tunnel: the kill switch, the
//! links' IPv6, and the moment the server's name is resolved.

use super::{server_route, Underlay, BARRIER_METRIC};
use crate::{wg, Shared};
use std::path::Path;
use matte_wireguard::{Cidr, Config};

/// The kill switch: routes that refuse the VPN's networks, behind the
/// tunnel's own and before the links'. They belong to no interface, so they
/// stay when the tunnel, a link or netd itself goes away. The local network
/// (its own route wins) and the server (`server_route`) are still reached.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Barrier {
    pub(super) up: bool,
    /// It refuses everything, names included.
    pub(super) all: bool,
}

impl Barrier {
    /// As this configuration wants it; `None`: no kill switch.
    pub(super) fn set(c: Option<&Config>) -> Self {
        let mut networks: Vec<Cidr> = Vec::new();
        for n in c.into_iter().flat_map(|c| c.routes()) {
            if !networks.contains(&n) {
                networks.push(n);
            }
        }
        match wg::set_barrier(&networks, BARRIER_METRIC) {
            Ok(()) => Self {
                up: c.is_some(),
                all: c.is_some_and(|c| c.everything()),
            },
            Err(e) => {
                log::error!("vpn: can't set the kill switch: {e}");
                Self::default()
            }
        }
    }
}

// ---------------------------------------------------------------- IPv6 ----

/// The kernel's IPv6 settings, one directory per interface.
const IPV6_CONF: &str = "/proc/sys/net/ipv6/conf";

/// Whether the links have IPv6: none while a VPN that should take it is in
/// use, since the tunnel and the barrier are IPv4. Turned off, the kernel
/// drops the links' IPv6 addresses and routes, and their routers' DNS
/// servers are forgotten; given back, it makes them again from the routers'
/// advertisements, and their DNS servers are asked for again. `default`
/// covers the links that appear meanwhile; loopback keeps its own.
pub(super) fn set_ipv6(off: bool, shared: &Shared) {
    // No IPv6 in the kernel: nothing to turn off.
    let Ok(dir) = std::fs::read_dir(IPV6_CONF) else {
        return;
    };
    let value = if off { "1" } else { "0" };
    let links = dir
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| !matches!(n.as_str(), "all" | "default" | "lo"));
    // `default` first: a link that appears while this runs gets it too.
    let mut changed = false;
    for name in std::iter::once("default".to_string()).chain(links) {
        let path = Path::new(IPV6_CONF).join(&name).join("disable_ipv6");
        if std::fs::read_to_string(&path).is_ok_and(|v| v.trim() == value) {
            continue;
        }
        match std::fs::write(&path, value) {
            Ok(()) => changed = true,
            // Gone meanwhile.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => log::error!(
                "vpn: can't turn IPv6 {} on {name}: {e}",
                if off { "off" } else { "on" }
            ),
        }
    }
    if !changed {
        return;
    }
    log::info!("vpn: IPv6 {}", if off { "off" } else { "on again" });
    let names: Vec<String> = {
        let s = shared.lock().unwrap();
        s.status.interfaces.iter().map(|i| i.name.clone()).collect()
    };
    for name in names {
        if off {
            shared.lock().unwrap().forget_announced_dns(&name);
        } else {
            crate::ra::rejoined(shared, &name);
        }
    }
}

/// While the server's name is resolved, the links' DNS servers can be
/// reached through the barrier. For that moment, other names can be too.
pub(super) struct DnsWindow<'a> {
    barrier: Barrier,
    shared: &'a Shared,
    routes: Vec<wg::Route>,
}

impl<'a> DnsWindow<'a> {
    pub(super) fn open(link: &Underlay, barrier: Barrier, shared: &'a Shared) -> Self {
        let servers = {
            let mut s = shared.lock().unwrap();
            s.set_vpn_dns(vec![], false);
            s.link_dns()
        };
        let index = wg::index(&link.iface);
        // IPv4's: the barrier is routes, and covers IPv4 only.
        let routes = servers
            .into_iter()
            .filter_map(|s| match s.addr {
                std::net::IpAddr::V4(a) => Some(a),
                std::net::IpAddr::V6(_) => None,
            })
            .filter_map(|s| server_route(s, link, index?))
            .filter(|r| {
                wg::add_route(r)
                    .map_err(|e| log::warn!("vpn: can't reach a DNS server: {e}"))
                    .is_ok()
            })
            .collect();
        Self {
            barrier,
            shared,
            routes,
        }
    }
}

impl Drop for DnsWindow<'_> {
    fn drop(&mut self) {
        for r in &self.routes {
            let _ = wg::del_route(r);
        }
        self.shared
            .lock()
            .unwrap()
            .set_vpn_dns(vec![], self.barrier.all);
    }
}
