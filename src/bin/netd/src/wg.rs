//! The kernel's side of a WireGuard tunnel, over netlink: its interface and
//! routes (rtnetlink), its keys and peers (the "wireguard" generic netlink
//! family, linux/wireguard.h). What `ip` and `wg` would do; the box has
//! neither. Addresses, routes and the kill switch's are IPv4 and IPv6; the
//! server is reached over IPv4.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4};
use tvos_wireguard::{Cidr, Key};

const NLMSG_HDR: usize = 16;
const GENL_HDR: usize = 4;
const NLMSG_ERROR: u16 = 2;
const NLMSG_DONE: u16 = 3;
const NLA_F_NESTED: u16 = 0x8000;
const NLA_TYPE_MASK: u16 = 0x3fff;

const REQUEST: u16 = libc::NLM_F_REQUEST as u16;
const ACK: u16 = libc::NLM_F_ACK as u16;
const DUMP: u16 = libc::NLM_F_DUMP as u16;
const CREATE: u16 = libc::NLM_F_CREATE as u16;
const EXCL: u16 = libc::NLM_F_EXCL as u16;
const REPLACE: u16 = libc::NLM_F_REPLACE as u16;

const RTM_NEWLINK: u16 = 16;
const RTM_DELLINK: u16 = 17;
const RTM_NEWADDR: u16 = 20;
const RTM_NEWROUTE: u16 = 24;
const RTM_DELROUTE: u16 = 25;
const RTM_GETROUTE: u16 = 26;
const IFLA_IFNAME: u16 = 3;
const IFLA_MTU: u16 = 4;
const IFLA_LINKINFO: u16 = 18;
const IFLA_INFO_KIND: u16 = 1;
const RTA_DST: u16 = 1;
const RTA_OIF: u16 = 4;
const RTA_GATEWAY: u16 = 5;
const RTA_PRIORITY: u16 = 6;
const IFA_ADDRESS: u16 = 1;
const IFA_LOCAL: u16 = 2;
const IFA_FLAGS: u16 = 8;
/// No duplicate address detection: nobody else is on a tunnel.
const IFA_F_NODAD: u32 = 0x02;

const GENL_ID_CTRL: u16 = 16;
const CTRL_CMD_GETFAMILY: u8 = 3;
const CTRL_ATTR_FAMILY_ID: u16 = 1;
const CTRL_ATTR_FAMILY_NAME: u16 = 2;

const WG_CMD_GET_DEVICE: u8 = 0;
const WG_CMD_SET_DEVICE: u8 = 1;
const WGDEVICE_A_IFNAME: u16 = 2;
const WGDEVICE_A_PRIVATE_KEY: u16 = 3;
const WGDEVICE_A_FLAGS: u16 = 5;
const WGDEVICE_A_LISTEN_PORT: u16 = 6;
const WGDEVICE_A_PEERS: u16 = 8;
const WGDEVICE_F_REPLACE_PEERS: u32 = 1;
const WGPEER_A_PUBLIC_KEY: u16 = 1;
const WGPEER_A_PRESHARED_KEY: u16 = 2;
const WGPEER_A_FLAGS: u16 = 3;
const WGPEER_A_ENDPOINT: u16 = 4;
const WGPEER_A_KEEPALIVE: u16 = 5;
const WGPEER_A_LAST_HANDSHAKE: u16 = 6;
const WGPEER_A_RX_BYTES: u16 = 7;
const WGPEER_A_TX_BYTES: u16 = 8;
const WGPEER_A_ALLOWEDIPS: u16 = 9;
const WGPEER_F_REPLACE_ALLOWEDIPS: u32 = 2;
const WGALLOWEDIP_A_FAMILY: u16 = 1;
const WGALLOWEDIP_A_IPADDR: u16 = 2;
const WGALLOWEDIP_A_CIDR_MASK: u16 = 3;

/// A peer as the kernel takes it: its endpoint resolved.
pub struct Peer {
    pub public_key: Key,
    pub preshared_key: Option<Key>,
    pub endpoint: Option<SocketAddrV4>,
    pub allowed_ips: Vec<Cidr>,
    pub keepalive: u16,
}

/// What the kernel says of a tunnel, all its peers together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    /// When a peer last completed a handshake (seconds since 1970).
    pub handshake: Option<u64>,
    pub received: u64,
    pub sent: u64,
    /// Where the first peer that has an address is.
    pub server: Option<SocketAddrV4>,
}

/// The address family of `ip`, as netlink has it.
fn family(ip: IpAddr) -> u8 {
    match ip {
        IpAddr::V4(_) => libc::AF_INET as u8,
        IpAddr::V6(_) => libc::AF_INET6 as u8,
    }
}

fn octets(ip: IpAddr) -> Vec<u8> {
    match ip {
        IpAddr::V4(a) => a.octets().to_vec(),
        IpAddr::V6(a) => a.octets().to_vec(),
    }
}

/// A route: to `to`, out of interface `index`, through `gateway` if any
/// (IPv4: the server's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    pub to: Cidr,
    pub index: u32,
    pub gateway: Option<Ipv4Addr>,
    pub metric: u32,
}

// ------------------------------------------------------------ messages ----

fn align(n: usize) -> usize {
    (n + 3) & !3
}

fn attr(out: &mut Vec<u8>, kind: u16, value: &[u8]) {
    out.extend_from_slice(&((4 + value.len()) as u16).to_ne_bytes());
    out.extend_from_slice(&kind.to_ne_bytes());
    out.extend_from_slice(value);
    out.resize(align(out.len()), 0);
}

fn nested(out: &mut Vec<u8>, kind: u16, f: impl FnOnce(&mut Vec<u8>)) {
    let mut inner = Vec::new();
    f(&mut inner);
    attr(out, kind | NLA_F_NESTED, &inner);
}

fn name_z(name: &str) -> Vec<u8> {
    [name.as_bytes(), &[0]].concat()
}

/// The attributes in `b`: (type, value), up to the first malformed one.
fn attrs(mut b: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    while b.len() >= 4 {
        let len = u16::from_ne_bytes([b[0], b[1]]) as usize;
        if len < 4 || len > b.len() {
            break;
        }
        let kind = u16::from_ne_bytes([b[2], b[3]]) & NLA_TYPE_MASK;
        out.push((kind, &b[4..len]));
        b = b.get(align(len)..).unwrap_or_default();
    }
    out
}

fn set_device_body(name: &str, key: &Key, port: Option<u16>, peers: &[Peer]) -> Vec<u8> {
    let mut b = vec![WG_CMD_SET_DEVICE, 1, 0, 0];
    attr(&mut b, WGDEVICE_A_IFNAME, &name_z(name));
    attr(&mut b, WGDEVICE_A_PRIVATE_KEY, &key.0);
    attr(
        &mut b,
        WGDEVICE_A_FLAGS,
        &WGDEVICE_F_REPLACE_PEERS.to_ne_bytes(),
    );
    if let Some(p) = port {
        attr(&mut b, WGDEVICE_A_LISTEN_PORT, &p.to_ne_bytes());
    }
    nested(&mut b, WGDEVICE_A_PEERS, |b| {
        for p in peers {
            nested(b, 0, |b| peer_attrs(b, p));
        }
    });
    b
}

fn peer_attrs(b: &mut Vec<u8>, p: &Peer) {
    attr(b, WGPEER_A_PUBLIC_KEY, &p.public_key.0);
    if let Some(k) = &p.preshared_key {
        attr(b, WGPEER_A_PRESHARED_KEY, &k.0);
    }
    attr(
        b,
        WGPEER_A_FLAGS,
        &WGPEER_F_REPLACE_ALLOWEDIPS.to_ne_bytes(),
    );
    if let Some(e) = p.endpoint {
        // struct sockaddr_in.
        let mut sa = [0u8; 16];
        sa[0..2].copy_from_slice(&(libc::AF_INET as u16).to_ne_bytes());
        sa[2..4].copy_from_slice(&e.port().to_be_bytes());
        sa[4..8].copy_from_slice(&e.ip().octets());
        attr(b, WGPEER_A_ENDPOINT, &sa);
    }
    attr(b, WGPEER_A_KEEPALIVE, &p.keepalive.to_ne_bytes());
    nested(b, WGPEER_A_ALLOWEDIPS, |b| {
        for ip in &p.allowed_ips {
            nested(b, 0, |b| {
                attr(
                    b,
                    WGALLOWEDIP_A_FAMILY,
                    &(family(ip.address) as u16).to_ne_bytes(),
                );
                attr(b, WGALLOWEDIP_A_IPADDR, &octets(ip.address));
                attr(b, WGALLOWEDIP_A_CIDR_MASK, &[ip.prefix]);
            });
        }
    });
}

/// Add the peers in one WG_CMD_GET_DEVICE answer to `s`. (A peer too long
/// for one answer goes on in the next with only its networks.)
fn read_peers(body: &[u8], s: &mut Stats) {
    let u64_of = |v: &[u8]| {
        v.get(..8)
            .map(|b| u64::from_ne_bytes(b.try_into().unwrap()))
    };
    for (k, v) in attrs(body)
        .into_iter()
        .filter(|(k, _)| *k == WGDEVICE_A_PEERS)
        .flat_map(|(_, peers)| attrs(peers))
        .flat_map(|(_, peer)| attrs(peer))
    {
        match k {
            // A timespec; 0: none yet.
            WGPEER_A_LAST_HANDSHAKE => s.handshake = s.handshake.max(u64_of(v).filter(|t| *t != 0)),
            WGPEER_A_RX_BYTES => s.received += u64_of(v).unwrap_or(0),
            WGPEER_A_TX_BYTES => s.sent += u64_of(v).unwrap_or(0),
            // struct sockaddr_in.
            WGPEER_A_ENDPOINT if v.len() == 16 && s.server.is_none() => {
                let ip = Ipv4Addr::new(v[4], v[5], v[6], v[7]);
                s.server = Some(SocketAddrV4::new(ip, u16::from_be_bytes([v[2], v[3]])));
            }
            _ => {}
        }
    }
}

const RT_TABLE_MAIN: u8 = 254;
const RT_SCOPE_UNIVERSE: u8 = 0;

fn route_body(r: &Route) -> Vec<u8> {
    const RTPROT_STATIC: u8 = 4;
    const RT_SCOPE_LINK: u8 = 253;
    const RTN_UNICAST: u8 = 1;
    // IPv6 has no scope for routes.
    let scope = if r.gateway.is_some() || r.to.is_ipv6() {
        RT_SCOPE_UNIVERSE
    } else {
        RT_SCOPE_LINK
    };
    let mut b = vec![
        family(r.to.address),
        r.to.prefix,
        0,
        0,
        RT_TABLE_MAIN,
        RTPROT_STATIC,
        scope,
        RTN_UNICAST,
        0,
        0,
        0,
        0,
    ];
    attr(&mut b, RTA_DST, &octets(r.to.network().address));
    attr(&mut b, RTA_OIF, &r.index.to_ne_bytes());
    if let Some(gw) = r.gateway {
        attr(&mut b, RTA_GATEWAY, &gw.octets());
    }
    attr(&mut b, RTA_PRIORITY, &r.metric.to_ne_bytes());
    b
}

/// Marks the kill switch's routes as ours: a netd that is restarted finds
/// those the one before left. (Not one of the numbers iproute2 names.)
const RTPROT_BARRIER: u8 = 84;
const RTN_UNREACHABLE: u8 = 7;
const RTMSG: usize = 12;

/// A route that refuses what goes to `to`.
fn barrier_body(to: &Cidr, metric: u32) -> Vec<u8> {
    let mut b = vec![0u8; RTMSG];
    b[0] = family(to.address);
    b[1] = to.prefix;
    b[4] = RT_TABLE_MAIN;
    b[5] = RTPROT_BARRIER;
    b[6] = RT_SCOPE_UNIVERSE;
    b[7] = RTN_UNREACHABLE;
    attr(&mut b, RTA_DST, &octets(to.address));
    attr(&mut b, RTA_PRIORITY, &metric.to_ne_bytes());
    b
}

/// What a listed route refuses, if it is one of ours.
fn read_barrier(b: &[u8]) -> Option<Cidr> {
    if b.len() < RTMSG || b[5] != RTPROT_BARRIER || b[7] != RTN_UNREACHABLE {
        return None;
    }
    let ipv6 = match b[0] as i32 {
        libc::AF_INET => false,
        libc::AF_INET6 => true,
        _ => return None,
    };
    // The default route is listed without a destination.
    let dst = attrs(&b[RTMSG..])
        .into_iter()
        .find(|(k, _)| *k == RTA_DST)
        .map(|(_, v)| v);
    let address = match dst {
        None => Cidr::all(ipv6).address,
        Some(v) => match (ipv6, <[u8; 4]>::try_from(v), <[u8; 16]>::try_from(v)) {
            (false, Ok(a), _) => IpAddr::from(a),
            (true, _, Ok(a)) => IpAddr::from(a),
            _ => return None,
        },
    };
    Some(Cidr {
        address,
        prefix: b[1],
    })
}

// -------------------------------------------------------------- socket ----

struct Socket(std::os::fd::OwnedFd);

impl Socket {
    fn open(protocol: i32) -> io::Result<Self> {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        let fd = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_RAW | libc::SOCK_CLOEXEC,
                protocol,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let s = Self(unsafe { OwnedFd::from_raw_fd(fd) });
        // The kernel answers at once; never hang netd if it doesn't.
        let t = libc::timeval {
            tv_sec: 5,
            tv_usec: 0,
        };
        unsafe {
            libc::setsockopt(
                s.0.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_RCVTIMEO,
                &t as *const _ as *const _,
                std::mem::size_of_val(&t) as u32,
            )
        };
        Ok(s)
    }

    /// Send a request and return the bodies of its answers, once it is
    /// acknowledged (or its listing is complete).
    fn call(&self, kind: u16, flags: u16, body: &[u8]) -> io::Result<Vec<Vec<u8>>> {
        use std::os::fd::AsRawFd;
        let fd = self.0.as_raw_fd();
        let mut m = Vec::with_capacity(NLMSG_HDR + body.len());
        m.extend_from_slice(&((NLMSG_HDR + body.len()) as u32).to_ne_bytes());
        m.extend_from_slice(&kind.to_ne_bytes());
        m.extend_from_slice(&(REQUEST | flags).to_ne_bytes());
        m.extend_from_slice(&1u32.to_ne_bytes());
        m.extend_from_slice(&0u32.to_ne_bytes());
        m.extend_from_slice(body);
        if unsafe { libc::send(fd, m.as_ptr().cast(), m.len(), 0) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), 0) };
            if n < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e);
            }
            let mut b = &buf[..n as usize];
            while b.len() >= NLMSG_HDR {
                let len = u32::from_ne_bytes(b[0..4].try_into().unwrap()) as usize;
                if len < NLMSG_HDR || len > b.len() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let body = &b[NLMSG_HDR..len];
                match u16::from_ne_bytes([b[4], b[5]]) {
                    NLMSG_DONE => return Ok(out),
                    NLMSG_ERROR => {
                        let e = body
                            .get(..4)
                            .map_or(-libc::EIO, |e| i32::from_ne_bytes(e.try_into().unwrap()));
                        return if e == 0 {
                            Ok(out)
                        } else {
                            Err(io::Error::from_raw_os_error(e.saturating_neg()))
                        };
                    }
                    _ => out.push(body.to_vec()),
                }
                b = b.get(align(len)..).unwrap_or_default();
            }
        }
    }
}

// ---------------------------------------------------------- operations ----

fn rtnl(kind: u16, flags: u16, body: &[u8]) -> io::Result<()> {
    Socket::open(libc::NETLINK_ROUTE)?
        .call(kind, flags | ACK, body)
        .map(drop)
}

/// The interface's index, if it exists.
pub fn index(name: &str) -> Option<u32> {
    let n = std::ffi::CString::new(name).ok()?;
    match unsafe { libc::if_nametoindex(n.as_ptr()) } {
        0 => None,
        i => Some(i),
    }
}

/// Make a WireGuard interface (down, without keys).
pub fn create(name: &str, mtu: u16) -> io::Result<()> {
    let mut b = vec![0u8; 16]; // ifinfomsg
    attr(&mut b, IFLA_IFNAME, &name_z(name));
    attr(&mut b, IFLA_MTU, &(mtu as u32).to_ne_bytes());
    nested(&mut b, IFLA_LINKINFO, |b| {
        attr(b, IFLA_INFO_KIND, b"wireguard")
    });
    rtnl(RTM_NEWLINK, CREATE | EXCL, &b)
}

/// Delete an interface; its address and routes go with it.
pub fn delete(name: &str) -> io::Result<()> {
    let mut b = vec![0u8; 16];
    attr(&mut b, IFLA_IFNAME, &name_z(name));
    rtnl(RTM_DELLINK, 0, &b)
}

/// Give the interface an address of its own, alone in its network (/32,
/// /128): what is reached through it is in its routes.
pub fn add_address(index: u32, address: IpAddr) -> io::Result<()> {
    let bits = if address.is_ipv6() { 128 } else { 32 };
    // struct ifaddrmsg: family, prefix length, flags, scope, index.
    let mut b = vec![family(address), bits, 0, RT_SCOPE_UNIVERSE];
    b.extend(index.to_ne_bytes());
    attr(&mut b, IFA_LOCAL, &octets(address));
    attr(&mut b, IFA_ADDRESS, &octets(address));
    attr(&mut b, IFA_FLAGS, &IFA_F_NODAD.to_ne_bytes());
    rtnl(RTM_NEWADDR, CREATE | REPLACE, &b)
}

pub fn add_route(r: &Route) -> io::Result<()> {
    rtnl(RTM_NEWROUTE, CREATE | REPLACE, &route_body(r))
}

pub fn del_route(r: &Route) -> io::Result<()> {
    rtnl(RTM_DELROUTE, 0, &route_body(r))
}

/// Refuse exactly what goes to `networks`, whatever was refused before:
/// the new ones first, so nothing is let through in between.
pub fn set_barrier(networks: &[Cidr], metric: u32) -> io::Result<()> {
    let mut there: Vec<Cidr> = Vec::new();
    for f in [libc::AF_INET, libc::AF_INET6] {
        let mut all = vec![0u8; RTMSG];
        all[0] = f as u8;
        let listed = Socket::open(libc::NETLINK_ROUTE)?.call(RTM_GETROUTE, DUMP, &all);
        match listed {
            Ok(l) => there.extend(l.iter().filter_map(|m| read_barrier(m))),
            // A kernel without IPv6: nothing of it to refuse.
            Err(e) if f == libc::AF_INET6 && e.raw_os_error() == Some(libc::EAFNOSUPPORT) => {}
            Err(e) => return Err(e),
        }
    }
    for n in networks.iter().filter(|n| !there.contains(n)) {
        rtnl(RTM_NEWROUTE, CREATE | REPLACE, &barrier_body(n, metric))?;
    }
    for n in there.iter().filter(|n| !networks.contains(n)) {
        rtnl(RTM_DELROUTE, 0, &barrier_body(n, metric))?;
    }
    Ok(())
}

/// The generic netlink family's id.
fn genl_family(s: &Socket) -> io::Result<u16> {
    let mut b = vec![CTRL_CMD_GETFAMILY, 1, 0, 0];
    attr(&mut b, CTRL_ATTR_FAMILY_NAME, &name_z("wireguard"));
    s.call(GENL_ID_CTRL, ACK, &b)?
        .iter()
        .flat_map(|m| attrs(m.get(GENL_HDR..).unwrap_or_default()))
        .find(|(k, v)| *k == CTRL_ATTR_FAMILY_ID && v.len() == 2)
        .map(|(_, v)| u16::from_ne_bytes([v[0], v[1]]))
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// Give the interface its key, port and peers, replacing those it has.
pub fn configure(name: &str, key: &Key, port: Option<u16>, peers: &[Peer]) -> io::Result<()> {
    let s = Socket::open(libc::NETLINK_GENERIC)?;
    let f = genl_family(&s)?;
    s.call(f, ACK, &set_device_body(name, key, port, peers))
        .map(drop)
}

/// What the tunnel did so far.
pub fn stats(name: &str) -> io::Result<Stats> {
    let s = Socket::open(libc::NETLINK_GENERIC)?;
    let f = genl_family(&s)?;
    let mut b = vec![WG_CMD_GET_DEVICE, 1, 0, 0];
    attr(&mut b, WGDEVICE_A_IFNAME, &name_z(name));
    let mut out = Stats::default();
    for m in s.call(f, DUMP, &b)? {
        read_peers(m.get(GENL_HDR..).unwrap_or_default(), &mut out);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cidr(s: &str) -> Cidr {
        tvos_wireguard::parse_cidrs(s).unwrap()[0]
    }

    #[test]
    fn attributes_are_padded_and_read_back() {
        let mut b = Vec::new();
        attr(&mut b, 3, b"wg0\0");
        attr(&mut b, 7, &[1]);
        nested(&mut b, 8, |b| attr(b, 1, &[9, 9]));
        assert_eq!(b.len() % 4, 0);
        let a = attrs(&b);
        assert_eq!(a[0], (3, &b"wg0\0"[..]));
        assert_eq!(a[1], (7, &[1u8][..]));
        assert_eq!(attrs(a[2].1), [(1, &[9u8, 9][..])]);
        // Cut short: what is whole is kept.
        assert_eq!(attrs(&b[..b.len() - 6]).len(), 2);
        assert!(attrs(&[2, 0, 0, 0]).is_empty());
    }

    #[test]
    fn a_device_holds_its_peers() {
        let p = Peer {
            public_key: Key([7; 32]),
            preshared_key: None,
            endpoint: Some("1.2.3.4:51820".parse().unwrap()),
            allowed_ips: vec![cidr("10.0.0.0/24"), cidr("0.0.0.0/0"), cidr("fd00::/64")],
            keepalive: 25,
        };
        let b = set_device_body("wg0", &Key([1; 32]), None, &[p]);
        let dev = attrs(&b[GENL_HDR..]);
        let peers = dev.iter().find(|(k, _)| *k == WGDEVICE_A_PEERS).unwrap().1;
        let peer = attrs(attrs(peers)[0].1);
        let get = |k| peer.iter().find(|(x, _)| *x == k).map(|(_, v)| *v);
        assert_eq!(get(WGPEER_A_PUBLIC_KEY), Some(&[7u8; 32][..]));
        assert_eq!(get(WGPEER_A_PRESHARED_KEY), None);
        assert_eq!(
            &get(WGPEER_A_ENDPOINT).unwrap()[2..8],
            [0xca, 0x6c, 1, 2, 3, 4]
        );
        let ips = attrs(get(WGPEER_A_ALLOWEDIPS).unwrap());
        assert_eq!(ips.len(), 3);
        let v6 = attrs(ips[2].1);
        assert_eq!(v6[0].1, (libc::AF_INET6 as u16).to_ne_bytes());
        assert_eq!(
            v6[1].1,
            "fd00::".parse::<std::net::Ipv6Addr>().unwrap().octets()
        );
        assert_eq!(v6[2].1, [64]);
    }

    #[test]
    fn only_our_own_barriers_are_read_back() {
        let b = barrier_body(&cidr("10.0.0.0/8"), 60);
        assert_eq!(read_barrier(&b), Some(cidr("10.0.0.0/8")));
        // As the kernel lists the default route.
        let all = barrier_body(&cidr("0.0.0.0/0"), 60);
        assert_eq!(read_barrier(&all[..RTMSG]), Some(cidr("0.0.0.0/0")));
        let mut other = b.clone();
        other[5] = 4;
        assert_eq!(read_barrier(&other), None);
        assert_eq!(read_barrier(&b[..5]), None);
        // IPv6's, the default one too.
        let v6 = barrier_body(&cidr("2001:db8::/32"), 60);
        assert_eq!(read_barrier(&v6), Some(cidr("2001:db8::/32")));
        let all = barrier_body(&cidr("::/0"), 60);
        assert_eq!(read_barrier(&all[..RTMSG]), Some(cidr("::/0")));
    }

    #[test]
    fn routes_of_both_families() {
        let r = |to: &str| Route {
            to: cidr(to),
            index: 3,
            gateway: None,
            metric: 50,
        };
        let b = route_body(&r("2001:db8::7/64"));
        assert_eq!(b[0], libc::AF_INET6 as u8);
        assert_eq!((b[1], b[6]), (64, RT_SCOPE_UNIVERSE));
        let dst = attrs(&b[RTMSG..])
            .into_iter()
            .find(|(k, _)| *k == RTA_DST)
            .unwrap()
            .1;
        assert_eq!(dst.len(), 16);
        assert_eq!(dst[8..], [0; 8], "the network, not the address");
        let b = route_body(&r("10.0.0.0/8"));
        assert_eq!(b[0], libc::AF_INET as u8);
    }

    #[test]
    fn stats_add_up_over_the_peers() {
        let mut b = Vec::new();
        nested(&mut b, WGDEVICE_A_PEERS, |b| {
            for t in [0i64, 1_700_000_000, 5] {
                nested(b, 0, |b| {
                    attr(
                        b,
                        WGPEER_A_LAST_HANDSHAKE,
                        &[t.to_ne_bytes(), [0; 8]].concat(),
                    );
                    attr(b, WGPEER_A_RX_BYTES, &100u64.to_ne_bytes());
                    attr(b, WGPEER_A_TX_BYTES, &7u64.to_ne_bytes());
                })
            }
        });
        let mut s = Stats::default();
        read_peers(&b, &mut s);
        let want = Stats {
            handshake: Some(1_700_000_000),
            received: 300,
            sent: 21,
            server: None,
        };
        assert_eq!(s, want);
        read_peers(&[], &mut s);
        assert_eq!(s, want);
    }
}
