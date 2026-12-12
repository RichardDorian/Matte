//! DLNA / UPnP AV media servers (issue #91): finding them on the local
//! network and browsing what they share, to play it with the system player.
//!
//! - **Finding** ([`ssdp`]): an SSDP `M-SEARCH` for MediaServer devices
//!   when asked, and the servers' own `NOTIFY` announcements (alive,
//!   byebye) as they come, on 239.255.255.250:1900.
//! - **Who a server is** ([`describe`]): its device description (name,
//!   maker, model) and where its ContentDirectory takes calls.
//! - **What it shares** ([`browse`]): ContentDirectory `Browse`
//!   (BrowseDirectChildren) over SOAP, its DIDL-Lite answer read into
//!   folders and items, each item with the URL it plays from.
//!
//! Only `http(s)` URLs on the local network are followed: a description
//! or a resource elsewhere (another host than the server's) is refused,
//! so a device on the LAN can't make the box fetch from the internet.

pub mod ssdp;

use std::net::IpAddr;
use std::time::Duration;

/// A media server on the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// Its UPnP unique device name ("uuid:…"): who it is across addresses.
    pub udn: String,
    pub name: String,
    pub maker: String,
    pub model: String,
    /// Where its ContentDirectory takes calls.
    pub control_url: String,
    /// The description it was read from.
    pub location: String,
}

/// What a folder holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Object {
    Folder {
        id: String,
        title: String,
        /// How many things it holds, if the server says.
        count: Option<u32>,
    },
    Item {
        id: String,
        title: String,
        kind: ItemKind,
        /// Where it plays from.
        url: String,
        size: Option<u64>,
        /// "H:MM:SS(.fff)", if the server says.
        duration: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Video,
    Audio,
    Image,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Network(String),
    /// The answer isn't what UPnP says it should be.
    Answer(String),
    /// A URL off the local network, or not http(s).
    Refused(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Network(e) => write!(f, "{e}"),
            Error::Answer(e) => write!(f, "the server's answer can't be read: {e}"),
            Error::Refused(e) => write!(f, "refused: {e}"),
        }
    }
}

/// The most a description or a Browse answer may weigh.
const MAX_XML: u64 = 8 << 20;
/// The most a folder lists (as Files does).
pub const MAX_OBJECTS: usize = 5000;
/// How many objects one Browse call asks for.
const PAGE: usize = 500;

fn client() -> matte_http::Client {
    matte_http::Client::new(Duration::from_secs(5), Duration::from_secs(20))
}

/// The host part of an http(s) URL.
fn host_of(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') {
        return None;
    }
    Some(match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => authority.rsplit_once(':').map_or(authority, |(h, _)| h),
    })
}

/// An address on the local network: private, link-local or loopback.
pub fn local(url: &str) -> bool {
    let Some(host) = host_of(url) else {
        return false;
    };
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(a)) => a.is_private() || a.is_link_local() || a.is_loopback(),
        Ok(IpAddr::V6(a)) => {
            a.is_loopback()
                || (a.segments()[0] & 0xffc0) == 0xfe80
                || (a.segments()[0] & 0xfe00) == 0xfc00
        }
        // A name: only the ones mDNS gives local hosts.
        Err(_) => host.ends_with(".local"),
    }
}

/// `path` (absolute or relative) against `base`'s scheme and host.
fn join(base: &str, path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        return path.into();
    }
    let scheme_end = base.find("://").map_or(0, |i| i + 3);
    let host_end = base[scheme_end..]
        .find('/')
        .map_or(base.len(), |i| scheme_end + i);
    if path.starts_with('/') {
        format!("{}{path}", &base[..host_end])
    } else {
        let dir = base.rsplit_once('/').map_or(base, |(d, _)| d);
        if dir.len() < host_end {
            format!("{}/{path}", &base[..host_end])
        } else {
            format!("{dir}/{path}")
        }
    }
}

/// Who the device described at `location` is, if it is a media server.
pub fn describe(location: &str) -> Result<Server, Error> {
    if !local(location) {
        return Err(Error::Refused(location.into()));
    }
    let body = client()
        .get(location, &Vec::new(), MAX_XML)
        .map_err(|e| Error::Network(e.to_string()))?;
    parse_description(location, &String::from_utf8_lossy(&body))
}

fn child_text<'a>(n: roxmltree::Node<'a, 'a>, name: &str) -> Option<&'a str> {
    n.children()
        .find(|c| c.tag_name().name() == name)
        .and_then(|c| c.text())
        .map(str::trim)
}

pub fn parse_description(location: &str, xml: &str) -> Result<Server, Error> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| Error::Answer(e.to_string()))?;
    let base = doc
        .descendants()
        .find(|n| n.tag_name().name() == "URLBase")
        .and_then(|n| n.text())
        .map(|t| t.trim().to_string())
        .unwrap_or_else(|| location.to_string());
    // The device that offers ContentDirectory (the root or an embedded one).
    let service = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "service")
        .find(|s| {
            child_text(*s, "serviceType")
                .is_some_and(|t| t.starts_with("urn:schemas-upnp-org:service:ContentDirectory:"))
        })
        .ok_or_else(|| Error::Answer("no ContentDirectory".into()))?;
    let control =
        child_text(service, "controlURL").ok_or_else(|| Error::Answer("no controlURL".into()))?;
    let device = service
        .ancestors()
        .find(|n| n.tag_name().name() == "device")
        .ok_or_else(|| Error::Answer("no device".into()))?;
    let control_url = join(&base, control);
    if !local(&control_url) || host_of(&control_url) != host_of(location) {
        return Err(Error::Refused(control_url));
    }
    Ok(Server {
        udn: child_text(device, "UDN").unwrap_or(location).to_string(),
        name: child_text(device, "friendlyName")
            .filter(|n| !n.is_empty())
            .unwrap_or("Media server")
            .to_string(),
        maker: child_text(device, "manufacturer")
            .unwrap_or_default()
            .to_string(),
        model: child_text(device, "modelName")
            .unwrap_or_default()
            .to_string(),
        control_url,
        location: location.into(),
    })
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// What folder `id` ("0": the top) of `server` holds, in the server's
/// order, at most [`MAX_OBJECTS`].
pub fn browse(server: &Server, id: &str) -> Result<Vec<Object>, Error> {
    let c = client();
    let mut out = Vec::new();
    loop {
        let body = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:Browse xmlns:u="urn:schemas-upnp-org:service:ContentDirectory:1"><ObjectID>{}</ObjectID><BrowseFlag>BrowseDirectChildren</BrowseFlag><Filter>*</Filter><StartingIndex>{}</StartingIndex><RequestedCount>{PAGE}</RequestedCount><SortCriteria></SortCriteria></u:Browse></s:Body></s:Envelope>"#,
            escape(id),
            out.len()
        );
        let headers = vec![(
            "SOAPACTION".to_string(),
            "\"urn:schemas-upnp-org:service:ContentDirectory:1#Browse\"".to_string(),
        )];
        let answer = c
            .post_body(
                &server.control_url,
                &headers,
                "text/xml; charset=\"utf-8\"",
                &body,
                MAX_XML,
            )
            .map_err(|e| Error::Network(e.to_string()))?;
        let (mut page, returned, total) = parse_browse(server, &String::from_utf8_lossy(&answer))?;
        let got = page.len();
        out.append(&mut page);
        if returned == 0 || got == 0 || out.len() >= total.min(MAX_OBJECTS) {
            break;
        }
    }
    out.truncate(MAX_OBJECTS);
    Ok(out)
}

/// A Browse answer: its objects, NumberReturned and TotalMatches.
pub fn parse_browse(server: &Server, xml: &str) -> Result<(Vec<Object>, usize, usize), Error> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| Error::Answer(e.to_string()))?;
    let field = |name: &str| {
        doc.descendants()
            .find(|n| n.tag_name().name() == name)
            .and_then(|n| n.text())
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let result = field("Result");
    let returned = field("NumberReturned").parse().unwrap_or(0);
    let total = field("TotalMatches").parse().unwrap_or(0);
    Ok((parse_didl(server, &result)?, returned, total))
}

/// DIDL-Lite: folders and the items that can be played (their first
/// local http resource).
pub fn parse_didl(server: &Server, didl: &str) -> Result<Vec<Object>, Error> {
    if didl.is_empty() {
        return Ok(Vec::new());
    }
    let doc = roxmltree::Document::parse(didl).map_err(|e| Error::Answer(e.to_string()))?;
    let server_host = host_of(&server.control_url).map(str::to_string);
    let mut out = Vec::new();
    for n in doc.root_element().children().filter(|n| n.is_element()) {
        let id = n.attribute("id").unwrap_or_default().to_string();
        let title = child_text(n, "title").unwrap_or("Untitled").to_string();
        match n.tag_name().name() {
            "container" => out.push(Object::Folder {
                id,
                title,
                count: n.attribute("childCount").and_then(|c| c.parse().ok()),
            }),
            "item" => {
                let class = child_text(n, "class").unwrap_or_default();
                let kind = if class.starts_with("object.item.videoItem") {
                    ItemKind::Video
                } else if class.starts_with("object.item.audioItem") {
                    ItemKind::Audio
                } else if class.starts_with("object.item.imageItem") {
                    ItemKind::Image
                } else {
                    ItemKind::Other
                };
                // The first resource on the server itself (others may be
                // transcodes elsewhere, or thumbnails).
                let res = n
                    .children()
                    .filter(|c| c.tag_name().name() == "res")
                    .filter_map(|r| Some((r, r.text()?.trim().to_string())))
                    .find(|(_, url)| local(url) && host_of(url).map(str::to_string) == server_host);
                let Some((res, url)) = res else { continue };
                out.push(Object::Item {
                    id,
                    title,
                    kind,
                    url,
                    size: res.attribute("size").and_then(|s| s.parse().ok()),
                    duration: res.attribute("duration").map(str::to_string),
                });
            }
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESCRIPTION: &str = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0">
  <specVersion><major>1</major><minor>0</minor></specVersion>
  <device>
    <deviceType>urn:schemas-upnp-org:device:MediaServer:1</deviceType>
    <friendlyName>NAS</friendlyName>
    <manufacturer>Jellyfin</manufacturer>
    <modelName>Jellyfin Server</modelName>
    <UDN>uuid:1234</UDN>
    <serviceList>
      <service>
        <serviceType>urn:schemas-upnp-org:service:ConnectionManager:1</serviceType>
        <controlURL>/cm/control</controlURL>
      </service>
      <service>
        <serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType>
        <controlURL>/cd/control</controlURL>
      </service>
    </serviceList>
  </device>
</root>"#;

    fn server() -> Server {
        parse_description("http://192.168.1.10:8096/dlna/desc.xml", DESCRIPTION).unwrap()
    }

    #[test]
    fn a_server_is_described() {
        let s = server();
        assert_eq!(s.name, "NAS");
        assert_eq!(s.udn, "uuid:1234");
        assert_eq!(s.control_url, "http://192.168.1.10:8096/cd/control");
        // A ContentDirectory on another host is refused.
        let elsewhere = DESCRIPTION.replace("/cd/control", "http://8.8.8.8/cd");
        assert!(matches!(
            parse_description("http://192.168.1.10:8096/d.xml", &elsewhere),
            Err(Error::Refused(_))
        ));
    }

    #[test]
    fn folders_and_items_are_read() {
        let didl = r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/">
<container id="1" parentID="0" childCount="12"><dc:title>Films</dc:title><upnp:class>object.container.storageFolder</upnp:class></container>
<item id="2" parentID="0"><dc:title>Holidays</dc:title><upnp:class>object.item.videoItem.movie</upnp:class>
  <res protocolInfo="http-get:*:video/x-matroska:*" size="123456" duration="1:02:03.000">http://192.168.1.10:8096/v/2.mkv</res></item>
<item id="3" parentID="0"><dc:title>Elsewhere</dc:title><upnp:class>object.item.videoItem</upnp:class>
  <res protocolInfo="http-get:*:video/mp4:*">http://example.com/3.mp4</res></item>
</DIDL-Lite>"#;
        let xml = format!(
            "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body><u:BrowseResponse xmlns:u=\"urn:schemas-upnp-org:service:ContentDirectory:1\"><Result>{}</Result><NumberReturned>3</NumberReturned><TotalMatches>3</TotalMatches></u:BrowseResponse></s:Body></s:Envelope>",
            escape(didl)
        );
        let (objects, returned, total) = parse_browse(&server(), &xml).unwrap();
        assert_eq!((returned, total), (3, 3));
        assert_eq!(
            objects,
            vec![
                Object::Folder {
                    id: "1".into(),
                    title: "Films".into(),
                    count: Some(12)
                },
                Object::Item {
                    id: "2".into(),
                    title: "Holidays".into(),
                    kind: ItemKind::Video,
                    url: "http://192.168.1.10:8096/v/2.mkv".into(),
                    size: Some(123456),
                    duration: Some("1:02:03.000".into()),
                },
            ],
            "the item playing from the internet is left out"
        );
    }

    #[test]
    fn only_the_local_network() {
        assert!(local("http://192.168.1.2:8200/x"));
        assert!(local("http://10.0.0.5/x"));
        assert!(local("http://[fe80::1]:8200/x"));
        assert!(local("http://nas.local:8200/x"));
        assert!(!local("http://93.184.216.34/x"));
        assert!(!local("http://example.com/x"));
        assert!(!local("file:///etc/passwd"));
        assert!(!local("http://user@192.168.1.2/x"));
        assert_eq!(join("http://h:1/a/b.xml", "c"), "http://h:1/a/c");
        assert_eq!(join("http://h:1/a/b.xml", "/c"), "http://h:1/c");
        assert_eq!(join("http://h:1", "c"), "http://h:1/c");
    }
}
