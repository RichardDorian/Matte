//! WireGuard configuration files (`wg-quick`'s format), as netd applies
//! them and Settings checks them before adding one (decision 0032).
//!
//! What the box can't do is left out and said in `Config::notes`: IPv6 (the
//! tunnel carries IPv4) and commands (`PostUp`...), which are never run. What
//! would leave a tunnel that can't work is an error. Errors are for the
//! viewer and never quote a key.

use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};

/// The largest file read: a real one is under 1 KiB.
pub const MAX_BYTES: usize = 64 * 1024;
/// Together they keep what netd sends the kernel in one netlink message.
const MAX_PEERS: usize = 16;
const MAX_ROUTES: usize = 1000;

/// A 32-byte key. `Debug` doesn't show it: it may be a private one.
#[derive(Clone, PartialEq, Eq)]
pub struct Key(pub [u8; 32]);

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(..)")
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

impl Key {
    /// From base64: 43 characters and a `=`.
    pub fn parse(s: &str) -> Result<Self, String> {
        let b = s.trim().as_bytes();
        if b.len() != 44 || b[43] != b'=' {
            return Err("A key is 44 characters long and ends with =".into());
        }
        let mut out = Vec::with_capacity(33);
        let (mut acc, mut bits) = (0u32, 0);
        for c in &b[..43] {
            let Some(v) = BASE64.iter().position(|x| x == c) else {
                return Err("A key has only letters, digits, + and /".into());
            };
            acc = (acc << 6) | v as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
                acc &= (1 << bits) - 1;
            }
        }
        // The last character carries two bits too many: zero in a real key.
        if acc != 0 {
            return Err("This key has a wrong character".into());
        }
        Ok(Self(out.try_into().expect("43 characters are 32 bytes")))
    }

    pub fn to_base64(&self) -> String {
        let mut s = String::with_capacity(44);
        for c in self.0.chunks(3) {
            let n = (c[0] as u32) << 16
                | (*c.get(1).unwrap_or(&0) as u32) << 8
                | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..=c.len() {
                s.push(BASE64[(n >> (18 - 6 * i)) as usize & 63] as char);
            }
        }
        s.push('=');
        s
    }
}

/// An IPv4 network, or an address with its network's length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    pub address: Ipv4Addr,
    pub prefix: u8,
}

impl Cidr {
    pub fn netmask(&self) -> Ipv4Addr {
        Ipv4Addr::from(u32::MAX.checked_shl(32 - self.prefix as u32).unwrap_or(0))
    }

    /// The network: its address without the host's bits.
    pub fn network(&self) -> Self {
        Self {
            address: Ipv4Addr::from(u32::from(self.address) & u32::from(self.netmask())),
            prefix: self.prefix,
        }
    }

    pub fn contains(&self, ip: Ipv4Addr) -> bool {
        u32::from(ip) & u32::from(self.netmask()) == u32::from(self.network().address)
    }
}

impl fmt::Display for Cidr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.address, self.prefix)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// A name or an IPv4 address.
    pub host: String,
    pub port: u16,
}

impl Endpoint {
    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim();
        if s.starts_with('[') || s.parse::<Ipv6Addr>().is_ok() {
            return Err("The server's address is IPv6, which Matte doesn't support".into());
        }
        let Some((host, port)) = s.rsplit_once(':') else {
            return Err("The server's address needs its port, like vpn.example.org:51820".into());
        };
        let name = |c: char| c.is_ascii_alphanumeric() || "-._".contains(c);
        if host.is_empty() || host.len() > 253 || !host.chars().all(name) {
            return Err("The server's address isn't a name or an IPv4 address".into());
        }
        match port.parse() {
            Ok(port) if port != 0 => Ok(Self {
                host: host.into(),
                port,
            }),
            _ => Err("The server's port is a number from 1 to 65535".into()),
        }
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub public_key: Key,
    pub preshared_key: Option<Key>,
    pub endpoint: Option<Endpoint>,
    /// What goes through this peer.
    pub allowed_ips: Vec<Cidr>,
    /// Seconds; `None`: not in the file.
    pub keepalive: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub private_key: Key,
    pub address: Cidr,
    pub dns: Vec<Ipv4Addr>,
    pub mtu: Option<u16>,
    pub listen_port: Option<u16>,
    pub peers: Vec<Peer>,
    /// The file sends IPv6 networks through the tunnel (`AllowedIPs`),
    /// which carries IPv4 only.
    pub ipv6_networks: bool,
    /// What the file asks for and the box doesn't do, for the viewer.
    pub notes: Vec<String>,
}

impl Config {
    /// Every network that goes through the tunnel.
    pub fn routes(&self) -> impl Iterator<Item = Cidr> + '_ {
        self.peers
            .iter()
            .flat_map(|p| p.allowed_ips.iter().copied())
    }

    /// Whether everything goes through it: `0.0.0.0/0`, or its two halves.
    pub fn everything(&self) -> bool {
        let has = |a: [u8; 4], prefix| {
            let to = Cidr {
                address: a.into(),
                prefix,
            };
            self.routes().any(|r| r == to)
        };
        has([0; 4], 0) || (has([0; 4], 1) && has([128, 0, 0, 0], 1))
    }

    /// Whether IPv6 traffic should go through it too: it takes everything,
    /// or names IPv6 networks. The tunnel carries IPv4 only, so while it is
    /// in use the box has no IPv6 at all (decision 0032).
    pub fn wants_ipv6(&self) -> bool {
        self.ipv6_networks || self.everything()
    }

    /// The server: the first peer that has an address.
    pub fn server(&self) -> Option<(&Peer, &Endpoint)> {
        self.peers
            .iter()
            .find_map(|p| Some((p, p.endpoint.as_ref()?)))
    }
}

/// The MTUs taken: less breaks IPv4, more is no real link.
pub const MTU_RANGE: std::ops::RangeInclusive<u16> = 576..=9000;

/// What a comma-separated list holds: IPv4 networks, and how many IPv6 ones
/// were left out.
pub fn parse_cidrs(s: &str) -> Result<(Vec<Cidr>, usize), String> {
    let (mut v4, mut v6) = (Vec::new(), 0);
    for item in s.split(',').map(str::trim).filter(|i| !i.is_empty()) {
        let (ip, prefix) = match item.split_once('/') {
            Some((ip, p)) => (ip, Some(p)),
            None => (item, None),
        };
        if ip.parse::<Ipv6Addr>().is_ok() {
            v6 += 1;
            continue;
        }
        let wrong = || format!("{item} isn't an IPv4 address or network");
        let address = ip.parse().map_err(|_| wrong())?;
        let prefix = match prefix {
            None => 32,
            Some(p) => p.parse().ok().filter(|p| *p <= 32).ok_or_else(wrong)?,
        };
        v4.push(Cidr { address, prefix });
    }
    Ok((v4, v6))
}

/// DNS servers; what isn't an IPv4 address (IPv6, search domains) is left
/// out and counted.
pub fn parse_dns(s: &str) -> (Vec<Ipv4Addr>, usize) {
    let items: Vec<&str> = s
        .split(',')
        .map(str::trim)
        .filter(|i| !i.is_empty())
        .collect();
    let v4: Vec<Ipv4Addr> = items.iter().filter_map(|i| i.parse().ok()).collect();
    let left_out = items.len() - v4.len();
    (v4, left_out)
}

#[derive(Default)]
struct RawPeer {
    public_key: Option<Key>,
    preshared_key: Option<Key>,
    endpoint: Option<Endpoint>,
    allowed_ips: Vec<Cidr>,
    keepalive: Option<u16>,
}

/// Read a configuration file.
pub fn parse(text: &str) -> Result<Config, String> {
    if text.len() > MAX_BYTES {
        return Err("This file is too large to be a WireGuard configuration".into());
    }
    let mut raw = Raw::new();
    for (n, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        raw.line(n, line)?;
    }
    raw.check()
}

enum Section {
    None,
    Interface,
    Peer,
}

/// What the file says, line by line, before it is checked as a whole.
struct Raw {
    section: Section,
    private_key: Option<Key>,
    addresses: Vec<Cidr>,
    dns: Vec<Ipv4Addr>,
    mtu: Option<u16>,
    listen_port: Option<u16>,
    peers: Vec<RawPeer>,
    ipv6: bool,
    commands: bool,
    other_dns: bool,
    ipv6_networks: bool,
    unknown: Vec<String>,
}

impl Raw {
    fn new() -> Self {
        Raw {
            section: Section::None,
            private_key: None,
            addresses: Vec::new(),
            dns: Vec::new(),
            mtu: None,
            listen_port: None,
            peers: Vec::new(),
            ipv6: false,
            commands: false,
            other_dns: false,
            ipv6_networks: false,
            unknown: Vec::new(),
        }
    }

    /// Takes in line `n` (from 0).
    fn line(&mut self, n: usize, line: &str) -> Result<(), String> {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            return Ok(());
        }
        let at = |e: String| format!("Line {}: {e}", n + 1);
        if line.starts_with('[') {
            self.section = match line.to_ascii_lowercase().as_str() {
                "[interface]" => Section::Interface,
                "[peer]" => {
                    self.peers.push(RawPeer::default());
                    Section::Peer
                }
                _ => return Err(at("not a WireGuard section".into())),
            };
            return Ok(());
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(at("not a WireGuard setting".into()));
        };
        let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
        let number = |what: &str| {
            value
                .parse::<u16>()
                .map_err(|_| at(format!("{what} isn't a number from 0 to 65535")))
        };
        match (&self.section, key.as_str()) {
            (Section::None, _) => {
                return Err("This isn't a WireGuard configuration".into());
            }
            (Section::Interface, "privatekey") => {
                self.private_key = Some(Key::parse(value).map_err(at)?)
            }
            (Section::Interface, "address") => {
                let (v4, v6) = parse_cidrs(value).map_err(at)?;
                self.addresses.extend(v4);
                self.ipv6 |= v6 > 0;
            }
            (Section::Interface, "dns") => {
                let (v4, left_out) = parse_dns(value);
                self.dns.extend(v4);
                self.other_dns |= left_out > 0;
            }
            (Section::Interface, "mtu") => {
                let m = number("MTU")?;
                if !MTU_RANGE.contains(&m) {
                    return Err(at("MTU is from 576 to 9000".into()));
                }
                self.mtu = Some(m);
            }
            (Section::Interface, "listenport") => self.listen_port = Some(number("ListenPort")?),
            (Section::Interface, "preup" | "postup" | "predown" | "postdown") => self.commands = true,
            (Section::Peer, k) => {
                let p = self.peers.last_mut().expect("in a [Peer]");
                match k {
                    "publickey" => p.public_key = Some(Key::parse(value).map_err(at)?),
                    "presharedkey" => p.preshared_key = Some(Key::parse(value).map_err(at)?),
                    "endpoint" => p.endpoint = Some(Endpoint::parse(value).map_err(at)?),
                    "allowedips" => {
                        let (v4, v6) = parse_cidrs(value).map_err(at)?;
                        p.allowed_ips.extend(v4.iter().map(Cidr::network));
                        self.ipv6 |= v6 > 0;
                        self.ipv6_networks |= v6 > 0;
                    }
                    "persistentkeepalive" if value.eq_ignore_ascii_case("off") => {
                        p.keepalive = Some(0)
                    }
                    "persistentkeepalive" => p.keepalive = Some(number("PersistentKeepalive")?),
                    _ => self.unknown.push(k.into()),
                }
            }
            (Section::Interface, k) => self.unknown.push(k.into()),
        }
        Ok(())
    }

    /// The configuration, if it can work, with what is left out of it.
    fn check(self) -> Result<Config, String> {
        let Raw {
            private_key,
            addresses,
            dns,
            mtu,
            listen_port,
            peers,
            ipv6,
            commands,
            other_dns,
            ipv6_networks,
            unknown,
            ..
        } = self;
        let private_key = private_key.ok_or("The private key is missing")?;
        let Some(&address) = addresses.first() else {
            return Err(if ipv6 {
                "The box's address in the VPN is only IPv6, which Matte doesn't support".into()
            } else {
                "The box's address in the VPN is missing".into()
            });
        };
        let peers = peers
            .into_iter()
            .map(|p| {
                Ok(Peer {
                    public_key: p.public_key.ok_or("The server's public key is missing")?,
                    preshared_key: p.preshared_key,
                    endpoint: p.endpoint,
                    allowed_ips: p.allowed_ips,
                    keepalive: p.keepalive,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        if peers.is_empty() {
            return Err("The server ([Peer]) is missing".into());
        }
        if peers.iter().all(|p| p.endpoint.is_none()) {
            return Err("The server's address (Endpoint) is missing".into());
        }
        let routes: usize = peers.iter().map(|p| p.allowed_ips.len()).sum();
        if routes == 0 {
            return Err("No IPv4 network goes through this VPN (AllowedIPs)".into());
        }
        if peers.len() > MAX_PEERS || routes > MAX_ROUTES {
            return Err("This configuration has too many servers or networks".into());
        }

        let mut notes = Vec::new();
        if ipv6_networks {
            notes.push(
                "The VPN carries IPv4 only: while it is in use, the box has no IPv6.".to_string(),
            );
        } else if ipv6 {
            notes.push("Its IPv6 addresses aren't used: the VPN carries IPv4 only.".to_string());
        }
        if addresses.len() > 1 {
            notes.push(format!("Only its first address is used: {address}."));
        }
        if other_dns {
            notes.push("Only its IPv4 DNS servers are used.".into());
        }
        if commands {
            notes.push("Its commands (PostUp and the like) are never run.".into());
        }
        if !unknown.is_empty() {
            notes.push("Some of its settings aren't supported and are ignored.".into());
        }
        Ok(Config {
            private_key,
            address,
            dns,
            mtu,
            listen_port,
            peers,
            ipv6_networks,
            notes,
        })
    }
}

/// The fields typed in Settings, as the viewer left them.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Typed {
    pub private_key: String,
    pub address: String,
    pub public_key: String,
    pub endpoint: String,
    pub allowed_ips: String,
    pub dns: String,
    pub preshared_key: String,
    pub mtu: String,
    pub listen_port: String,
    pub keepalive: String,
}

impl fmt::Debug for Typed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Typed(..)")
    }
}

impl Typed {
    /// The file they make: added like any other, through `parse`.
    pub fn to_conf(&self) -> String {
        let line = |s: &mut String, k: &str, v: &str| {
            // One value stays one line, whatever was typed.
            let v: String = v.chars().filter(|c| !c.is_control()).collect();
            if !v.trim().is_empty() {
                s.push_str(&format!("{k} = {}\n", v.trim()));
            }
        };
        let mut s = String::from("[Interface]\n");
        line(&mut s, "PrivateKey", &self.private_key);
        line(&mut s, "Address", &self.address);
        line(&mut s, "DNS", &self.dns);
        line(&mut s, "MTU", &self.mtu);
        line(&mut s, "ListenPort", &self.listen_port);
        s.push_str("\n[Peer]\n");
        line(&mut s, "PublicKey", &self.public_key);
        line(&mut s, "PresharedKey", &self.preshared_key);
        line(&mut s, "Endpoint", &self.endpoint);
        line(&mut s, "AllowedIPs", &self.allowed_ips);
        line(&mut s, "PersistentKeepalive", &self.keepalive);
        s
    }
}

/// A setting of a saved file that can be changed: the box's own, or its
/// server's (`Config::server`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    PrivateKey,
    Address,
    Dns,
    PublicKey,
    PresharedKey,
    Endpoint,
    AllowedIps,
    Mtu,
    ListenPort,
    Keepalive,
}

impl Setting {
    fn key(self) -> &'static str {
        match self {
            Setting::PrivateKey => "PrivateKey",
            Setting::Address => "Address",
            Setting::Dns => "DNS",
            Setting::PublicKey => "PublicKey",
            Setting::PresharedKey => "PresharedKey",
            Setting::Endpoint => "Endpoint",
            Setting::AllowedIps => "AllowedIPs",
            Setting::Mtu => "MTU",
            Setting::ListenPort => "ListenPort",
            Setting::Keepalive => "PersistentKeepalive",
        }
    }

    fn of_the_box(self) -> bool {
        matches!(
            self,
            Setting::PrivateKey
                | Setting::Address
                | Setting::Dns
                | Setting::Mtu
                | Setting::ListenPort
        )
    }
}

/// `text` with these settings changed (an empty value: removed), and
/// everything else in it as it was. An error if it couldn't work any more.
pub fn edit(text: &str, changes: &[(Setting, String)]) -> Result<String, String> {
    let server = parse(text)?
        .peers
        .iter()
        .position(|p| p.endpoint.is_some())
        .expect("parse wants a server");
    let mut out = String::new();
    // In the section being read: the changes that belong there.
    let mut here: Vec<&(Setting, String)> = Vec::new();
    let (mut peers, mut interface_seen) = (0, false);
    for line in text.trim_start_matches('\u{feff}').lines() {
        let bare = line.split('#').next().unwrap_or("").trim();
        if bare.starts_with('[') {
            let interface = bare.eq_ignore_ascii_case("[interface]");
            let ours = interface || peers == server;
            here = changes
                .iter()
                .filter(|(s, _)| ours && s.of_the_box() == interface)
                .collect();
            out.push_str(line);
            out.push('\n');
            if !(interface && interface_seen) {
                for (s, v) in &here {
                    // One value stays one line, whatever was typed.
                    let v: String = v.chars().filter(|c| !c.is_control()).collect();
                    if !v.trim().is_empty() {
                        out.push_str(&format!("{} = {}\n", s.key(), v.trim()));
                    }
                }
            }
            if interface {
                interface_seen = true;
            } else {
                peers += 1;
            }
            continue;
        }
        let key = bare.split('=').next().unwrap_or("").trim();
        if !here.iter().any(|(s, _)| s.key().eq_ignore_ascii_case(key)) {
            out.push_str(line);
            out.push('\n');
        }
    }
    parse(&out)?;
    Ok(out)
}

#[cfg(test)]
mod tests;
