//! SSDP: finding media servers (UPnP Device Architecture, part 1).
//!
//! [`watch`] asks once (`M-SEARCH`) and then follows what servers say on
//! their own (`NOTIFY` ssdp:alive and ssdp:byebye), for as long as it
//! runs: no timer asks again.

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::Duration;

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const PORT: u16 = 1900;
const MEDIA_SERVER: &str = "urn:schemas-upnp-org:device:MediaServer:1";

/// What was heard about a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// Here, described at this URL (an answer, or ssdp:alive).
    Alive { usn: String, location: String },
    /// Leaving the network (ssdp:byebye).
    Gone { usn: String },
}

/// A message's headers, by lower-case name.
fn headers(msg: &str) -> Vec<(String, String)> {
    msg.lines()
        .skip(1)
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((k.trim().to_ascii_lowercase(), v.trim().to_string()))
        })
        .collect()
}

/// What a message says about a media server, if anything.
pub fn parse(msg: &str) -> Option<Heard> {
    let first = msg.lines().next()?.to_ascii_uppercase();
    let h = headers(msg);
    let get = |k: &str| h.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let kind = if first.starts_with("HTTP/1.1 200") {
        get("st")
    } else if first.starts_with("NOTIFY") {
        get("nt")
    } else {
        None
    }?;
    if kind != MEDIA_SERVER {
        return None;
    }
    let usn = get("usn")?.split("::").next()?.to_string();
    if get("nts") == Some("ssdp:byebye") {
        return Some(Heard::Gone { usn });
    }
    let location = get("location")?.to_string();
    super::local(&location).then_some(Heard::Alive { usn, location })
}

/// Search, then listen, calling `heard` for each server message, until
/// `heard` returns false. Errors opening the sockets are returned.
pub fn watch(mut heard: impl FnMut(Heard) -> bool) -> std::io::Result<()> {
    // Announcements: on the group's port, joined on every interface.
    let notify = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT));
    let notify = match notify {
        Ok(s) => {
            if let Err(e) = s.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED) {
                log::warn!("ssdp: can't hear announcements: {e}");
            }
            Some(s)
        }
        Err(e) => {
            log::warn!("ssdp: port {PORT} taken ({e}): answers to searches only");
            None
        }
    };
    // Answers to the search come back to its own socket.
    let search = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))?;
    search.set_multicast_ttl_v4(2)?;
    let msg = format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {MEDIA_SERVER}\r\n\r\n"
    );
    for _ in 0..2 {
        search.send_to(msg.as_bytes(), SocketAddrV4::new(GROUP, PORT))?;
    }
    // The answers, for a few seconds, then announcements only.
    search.set_read_timeout(Some(Duration::from_secs(4)))?;
    let mut buf = [0u8; 4096];
    while let Ok((n, _)) = search.recv_from(&mut buf) {
        if let Some(h) = parse(&String::from_utf8_lossy(&buf[..n])) {
            if !heard(h) {
                return Ok(());
            }
        }
    }
    let Some(notify) = notify else {
        return Ok(());
    };
    loop {
        let (n, _) = notify.recv_from(&mut buf)?;
        if let Some(h) = parse(&String::from_utf8_lossy(&buf[..n])) {
            if !heard(h) {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_and_announcements() {
        let answer = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nLOCATION: http://192.168.1.10:8200/rootDesc.xml\r\nST: urn:schemas-upnp-org:device:MediaServer:1\r\nUSN: uuid:4d696e69::urn:schemas-upnp-org:device:MediaServer:1\r\n\r\n";
        assert_eq!(
            parse(answer),
            Some(Heard::Alive {
                usn: "uuid:4d696e69".into(),
                location: "http://192.168.1.10:8200/rootDesc.xml".into()
            })
        );
        let bye = "NOTIFY * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nNT: urn:schemas-upnp-org:device:MediaServer:1\r\nNTS: ssdp:byebye\r\nUSN: uuid:4d696e69::urn:schemas-upnp-org:device:MediaServer:1\r\n\r\n";
        assert_eq!(
            parse(bye),
            Some(Heard::Gone {
                usn: "uuid:4d696e69".into()
            })
        );
        // A renderer, or a server pointing at the internet: not ours.
        assert_eq!(parse(&answer.replace("MediaServer", "MediaRenderer")), None);
        assert_eq!(
            parse(&answer.replace("192.168.1.10", "93.184.216.34")),
            None
        );
    }
}
