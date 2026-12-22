//! DHCPv6, for its DNS servers only (decision 0051): stateless, an
//! Information-Request (RFC 8415 18.2.6) asking for option 23 (RFC 3646).
//!
//! Sent on a link whose router's advertisements set the O flag (other
//! configuration from DHCPv6) or M (all of it). The kernel still gives the
//! addresses (SLAAC): netd takes none from DHCPv6. The servers join those
//! the router announces (ra.rs) and last until the information refresh
//! time (option 32), when they are asked for again.

use crate::Shared;
use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{Ipv6Addr, SocketAddrV6, UdpSocket};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const REPLY: u8 = 7;
const INFORMATION_REQUEST: u8 = 11;
const CLIENT_ID: u16 = 1;
const SERVER_ID: u16 = 2;
const ORO: u16 = 6;
const ELAPSED_TIME: u16 = 8;
const STATUS_CODE: u16 = 13;
const DNS_SERVERS: u16 = 23;
const REFRESH_TIME: u16 = 32;
const CLIENT_PORT: u16 = 546;
const SERVER_PORT: u16 = 547;
/// All_DHCP_Relay_Agents_and_Servers.
const SERVERS: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 1, 2);
/// RFC 8415 7.6: INF_TIMEOUT, doubled after each try up to INF_MAX_RT.
const RETRY: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(3600));
/// RFC 8415 7.6: IRT_DEFAULT and IRT_MINIMUM, in seconds.
const REFRESH: (u32, u32) = (86_400, 600);
/// The servers outlast the refresh time by this, while they are asked for
/// again (the first tries take a minute).
const GRACE: u32 = 120;

/// What a server answered.
#[derive(Debug, PartialEq)]
pub struct Reply {
    pub servers: Vec<Ipv6Addr>,
    /// When to ask again, in seconds (`u32::MAX`: never).
    pub refresh: u32,
}

impl Reply {
    /// How long its servers last (`u32::MAX`: while the link is up).
    pub fn lifetime(&self) -> u32 {
        self.refresh.saturating_add(GRACE)
    }
}

/// The client's identifier: a DUID-LL (RFC 8415 11.4) of the link's MAC.
pub fn duid(mac: [u8; 6]) -> Vec<u8> {
    let mut d = vec![0, 3, 0, 1];
    d.extend(mac);
    d
}

fn option(m: &mut Vec<u8>, code: u16, data: &[u8]) {
    m.extend(code.to_be_bytes());
    m.extend((data.len() as u16).to_be_bytes());
    m.extend(data);
}

/// An Information-Request asking for the DNS servers, `elapsed` since the
/// first try of this exchange.
pub fn information_request(xid: [u8; 3], duid: &[u8], elapsed: Duration) -> Vec<u8> {
    let mut m = vec![INFORMATION_REQUEST, xid[0], xid[1], xid[2]];
    option(&mut m, CLIENT_ID, duid);
    let oro: Vec<u8> = [DNS_SERVERS, REFRESH_TIME]
        .iter()
        .flat_map(|c| c.to_be_bytes())
        .collect();
    option(&mut m, ORO, &oro);
    // In hundredths of a second, 0xffff past that.
    let cs = (elapsed.as_millis() / 10).min(0xffff) as u16;
    option(&mut m, ELAPSED_TIME, &cs.to_be_bytes());
    m
}

/// The answer to the exchange `xid` by client `duid`: `None` if `msg`
/// isn't one, is malformed, or reports a failure.
pub fn reply(msg: &[u8], xid: [u8; 3], duid: &[u8]) -> Option<Reply> {
    if msg.len() < 4 || msg[0] != REPLY || msg[1..4] != xid {
        return None;
    }
    let (mut servers, mut refresh) = (Vec::new(), None);
    // RFC 8415 16.10: for this client, from an identified server.
    let (mut ours, mut server) = (false, false);
    let mut opts = &msg[4..];
    while !opts.is_empty() {
        let head = opts.get(..4)?;
        let code = u16::from_be_bytes([head[0], head[1]]);
        let len = u16::from_be_bytes([head[2], head[3]]) as usize;
        let data = opts.get(4..4 + len)?;
        match code {
            CLIENT_ID => ours = data == duid,
            SERVER_ID => server = !data.is_empty(),
            // Anything but Success (0).
            STATUS_CODE if data.len() >= 2 && data[..2] != [0, 0] => return None,
            DNS_SERVERS if len.is_multiple_of(16) => {
                servers = data
                    .chunks_exact(16)
                    .map(|c| Ipv6Addr::from(<[u8; 16]>::try_from(c).unwrap()))
                    .filter(|a| !(a.is_unspecified() || a.is_loopback() || a.is_multicast()))
                    .collect()
            }
            REFRESH_TIME if len == 4 => {
                refresh = Some(u32::from_be_bytes(data.try_into().unwrap()))
            }
            _ => {}
        }
        opts = &opts[4 + len..];
    }
    (ours && server).then(|| Reply {
        servers,
        refresh: refresh.unwrap_or(REFRESH.0).max(REFRESH.1),
    })
}

/// One link's exchange.
struct Asking {
    duid: Vec<u8>,
    xid: [u8; 3],
    /// Its first try.
    started: Instant,
    /// The next try (`None`: answered for good).
    next: Option<Instant>,
    /// The wait after the next try.
    wait: Duration,
    /// Answered: the next try begins a new exchange.
    answered: bool,
    /// The servers last answered.
    servers: Vec<Ipv6Addr>,
}

impl Asking {
    fn new(duid: Vec<u8>, now: Instant) -> Self {
        let mut a = Self {
            duid,
            xid: [0; 3],
            started: now,
            next: Some(now),
            wait: RETRY.0,
            answered: false,
            servers: Vec::new(),
        };
        a.begin(now);
        a
    }

    /// A new exchange: a fresh transaction id, so that a late answer to
    /// the last one isn't taken for this one's.
    fn begin(&mut self, now: Instant) {
        unsafe { libc::getrandom(self.xid.as_mut_ptr().cast(), self.xid.len(), 0) };
        self.started = now;
        self.wait = RETRY.0;
        self.answered = false;
    }
}

/// The DHCPv6 client of every link that wants one.
pub struct Client {
    socket: UdpSocket,
    links: Mutex<HashMap<String, Asking>>,
}

impl Client {
    pub fn open() -> io::Result<Self> {
        let socket = UdpSocket::bind(SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, CLIENT_PORT, 0, 0))?;
        Ok(Self {
            socket,
            links: Mutex::new(HashMap::new()),
        })
    }

    /// `link`'s router says DHCPv6 has more to give: asked, unless it is
    /// already. Whether that is new.
    pub fn wanted(&self, link: &str) -> bool {
        let mut links = self.links.lock().unwrap();
        if links.contains_key(link) {
            return false;
        }
        let Some(mac) = mac(link) else {
            log::debug!("{link}: no MAC address, no DHCPv6");
            return false;
        };
        links.insert(link.to_string(), Asking::new(duid(mac), Instant::now()));
        true
    }

    /// `link` joined another network: what was asked there is over.
    pub fn forget(&self, link: &str) {
        self.links.lock().unwrap().remove(link);
    }

    /// Forgets the links not `up`, asks the others that are due; when to
    /// come back.
    pub fn tick(&self, up: &HashSet<String>, now: Instant) -> Option<Instant> {
        let mut links = self.links.lock().unwrap();
        links.retain(|name, _| up.contains(name));
        for (name, a) in links.iter_mut() {
            if a.next.is_none_or(|n| n > now) {
                continue;
            }
            if a.answered {
                a.begin(now);
            }
            if let Err(e) = self.send(name, a, now) {
                log::debug!("{name}: DHCPv6: {e}");
            }
            a.next = Some(now + a.wait);
            a.wait = (a.wait * 2).min(RETRY.1);
        }
        links.values().filter_map(|a| a.next).min()
    }

    fn send(&self, link: &str, a: &Asking, now: Instant) -> io::Result<()> {
        let msg = information_request(a.xid, &a.duid, now - a.started);
        let to = SocketAddrV6::new(SERVERS, SERVER_PORT, 0, crate::ra::if_index(link)?);
        self.socket.send_to(&msg, to).map(|_| ())
    }

    /// Read the servers' answers until the socket fails.
    pub fn listen(&self, shared: &Shared) {
        let mut buf = [0u8; 1500];
        loop {
            let n = match self.socket.recv_from(&mut buf) {
                Ok((n, _)) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return log::error!("DHCPv6: {e}"),
            };
            let now = Instant::now();
            // The exchange it answers tells the link.
            let (link, r, gone) = {
                let mut links = self.links.lock().unwrap();
                let Some((link, a, r)) = links
                    .iter_mut()
                    .filter(|(_, a)| !a.answered)
                    .find_map(|(l, a)| reply(&buf[..n], a.xid, &a.duid).map(|r| (l, a, r)))
                else {
                    continue;
                };
                a.answered = true;
                a.next =
                    (r.refresh != u32::MAX).then(|| now + Duration::from_secs(r.refresh.into()));
                let gone: Vec<Ipv6Addr> = a
                    .servers
                    .iter()
                    .filter(|s| !r.servers.contains(s))
                    .copied()
                    .collect();
                a.servers = r.servers.clone();
                (link.clone(), r, gone)
            };
            let mut st = shared.lock().unwrap();
            let Some(kind) = crate::ra::carrier_kind(&st, &link) else {
                continue;
            };
            st.announce_dns(&link, kind, &gone, 0, now);
            if st.announce_dns(&link, kind, &r.servers, r.lifetime(), now) {
                log::info!(
                    "{link}: DNS servers from DHCPv6: {:?} ({} s)",
                    r.servers,
                    r.refresh
                );
            }
            drop(st);
            crate::ra::wake();
        }
    }
}

fn mac(link: &str) -> Option<[u8; 6]> {
    let text = std::fs::read_to_string(format!("/sys/class/net/{link}/address")).ok()?;
    let bytes: Vec<u8> = text
        .trim()
        .split(':')
        .map(|b| u8::from_str_radix(b, 16))
        .collect::<Result<_, _>>()
        .ok()?;
    bytes.try_into().ok().filter(|m: &[u8; 6]| m != &[0; 6])
}

#[cfg(test)]
mod tests {
    use super::*;

    const XID: [u8; 3] = [1, 2, 3];
    const MAC: [u8; 6] = [0x02, 0, 0, 0, 0, 1];

    /// A Reply to XID with these options.
    fn server_reply(options: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut m = vec![REPLY, 1, 2, 3];
        for (code, data) in options {
            option(&mut m, *code, data);
        }
        m
    }

    fn dns(servers: &[&str]) -> (u16, Vec<u8>) {
        let data = servers
            .iter()
            .flat_map(|s| s.parse::<Ipv6Addr>().unwrap().octets())
            .collect();
        (DNS_SERVERS, data)
    }

    fn ids() -> [(u16, Vec<u8>); 2] {
        [
            (CLIENT_ID, duid(MAC)),
            (SERVER_ID, vec![0, 3, 0, 1, 2, 0, 0, 0, 0, 9]),
        ]
    }

    #[test]
    fn asks_for_the_dns_servers() {
        let m = information_request(XID, &duid(MAC), Duration::from_millis(1500));
        assert_eq!(
            m,
            [
                vec![INFORMATION_REQUEST, 1, 2, 3],
                vec![0, 1, 0, 10, 0, 3, 0, 1, 2, 0, 0, 0, 0, 1],
                vec![0, 6, 0, 4, 0, 23, 0, 32],
                vec![0, 8, 0, 2, 0, 150],
            ]
            .concat()
        );
    }

    #[test]
    fn reads_the_servers_and_when_to_ask_again() {
        let [client, server] = ids();
        let r = server_reply(&[
            client.clone(),
            server.clone(),
            dns(&["2001:db8::53", "ff02::1", "fe80::1"]),
            (REFRESH_TIME, 3600u32.to_be_bytes().to_vec()),
        ]);
        assert_eq!(
            reply(&r, XID, &duid(MAC)),
            Some(Reply {
                servers: vec!["2001:db8::53".parse().unwrap(), "fe80::1".parse().unwrap()],
                refresh: 3600,
            })
        );
        let r = server_reply(&[client.clone(), server.clone(), dns(&["2001:db8::53"])]);
        assert_eq!(
            reply(&r, XID, &duid(MAC)).unwrap().refresh,
            86_400,
            "default"
        );
        let short = (REFRESH_TIME, 60u32.to_be_bytes().to_vec());
        let r = server_reply(&[client.clone(), server.clone(), short]);
        assert_eq!(reply(&r, XID, &duid(MAC)).unwrap().refresh, 600, "minimum");
        let never = (REFRESH_TIME, u32::MAX.to_be_bytes().to_vec());
        let r = reply(&server_reply(&[client, server, never]), XID, &duid(MAC)).unwrap();
        assert_eq!((r.refresh, r.lifetime()), (u32::MAX, u32::MAX), "infinite");
    }

    #[test]
    fn other_answers_are_ignored() {
        let [client, server] = ids();
        let ok = server_reply(&[client.clone(), server.clone(), dns(&["2001:db8::53"])]);
        assert!(reply(&ok, XID, &duid(MAC)).is_some());
        assert_eq!(reply(&ok, [9, 9, 9], &duid(MAC)), None, "another exchange");
        assert_eq!(
            reply(&ok, XID, &duid([2, 0, 0, 0, 0, 2])),
            None,
            "another client"
        );
        let anonymous = server_reply(&[client.clone(), dns(&["2001:db8::53"])]);
        assert_eq!(reply(&anonymous, XID, &duid(MAC)), None, "no server id");
        let failed = (STATUS_CODE, vec![0, 2]);
        let r = server_reply(&[client.clone(), server.clone(), failed]);
        assert_eq!(reply(&r, XID, &duid(MAC)), None, "NoAddrsAvail");
        let mut truncated = ok.clone();
        truncated.pop();
        assert_eq!(reply(&truncated, XID, &duid(MAC)), None, "truncated");
        let mut request = ok;
        request[0] = INFORMATION_REQUEST;
        assert_eq!(reply(&request, XID, &duid(MAC)), None, "not a reply");
    }
}
