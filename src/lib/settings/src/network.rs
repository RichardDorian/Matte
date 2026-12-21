//! The box's name on the network and the servers it asks: checking what
//! the viewer types.

use matte_i18n::tr;

/// A time server's name or IPv4 address, and its port (NTP's, 123, if not
/// given); `None` if `s` can't be one.
pub fn parse_time_server(s: &str) -> Option<(String, u16)> {
    let (host, port) = match s.split_once(':') {
        Some((h, p)) => (h, p.parse().ok().filter(|p| *p > 0)?),
        None => (s, 123),
    };
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    let name = host.len() <= 253 && host.split('.').all(label);
    // All digits: an address, and then a whole one.
    let digits = host.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    (name && (!digits || host.parse::<std::net::Ipv4Addr>().is_ok()))
        .then(|| (host.to_string(), port))
}

/// The box's name until the viewer gives another.
pub const DEFAULT_DEVICE_NAME: &str = "Television";

/// The names Settings offers, before one typed.
pub const DEVICE_NAMES: [&str; 5] = [
    DEFAULT_DEVICE_NAME,
    "Living room TV",
    "Bedroom TV",
    "Kitchen TV",
    "Office TV",
];

/// The names Settings offers, in the language the text is in: the
/// default first. English, they are [`DEVICE_NAMES`].
pub fn device_names() -> Vec<String> {
    vec![
        tr!("Television"),
        tr!("Living room TV"),
        tr!("Bedroom TV"),
        tr!("Kitchen TV"),
        tr!("Office TV"),
    ]
}

/// The longest name, in characters.
pub const MAX_DEVICE_NAME: usize = 40;

/// A name typed for the box, tidied (spaces trimmed and collapsed);
/// `None` if it can't be one: empty, too long, or with control characters.
pub fn clean_device_name(s: &str) -> Option<String> {
    let name = s.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()
        && name.chars().count() <= MAX_DEVICE_NAME
        && !name.chars().any(char::is_control))
    .then_some(name)
}

/// The hostname for name `name`: one DNS label, lower case letters, digits
/// and hyphens ("Living room TV": "living-room-tv"). Accented Latin
/// letters lose their accent; anything else is a hyphen. "matte" if
/// nothing is left.
pub fn hostname_of(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'a'..='z' | '0'..='9' => c,
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'ď' | 'đ' => 'd',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
            'ł' => 'l',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => 'o',
            'ř' => 'r',
            'ś' | 'š' => 's',
            'ť' => 't',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            'ß' => {
                out.push('s');
                's'
            }
            // An apostrophe joins: "Kids' room" is "kids-room".
            '\'' | '’' => continue,
            _ => '-',
        };
        if c != '-' || !(out.is_empty() || out.ends_with('-')) {
            out.push(c);
        }
    }
    out.truncate(63);
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "matte".into()
    } else {
        out.into()
    }
}

/// How many DNS servers a link can be given by hand.
pub const MAX_DNS_SERVERS: usize = 2;

/// DNS servers typed for a link: IPv4 or IPv6 addresses, separated by
/// commas or spaces. Empty: none (Automatic). `Err`: why not, for the
/// viewer.
pub fn parse_dns_servers(s: &str) -> Result<Vec<std::net::IpAddr>, String> {
    let mut out: Vec<std::net::IpAddr> = Vec::new();
    for item in s.split([',', ' ']).filter(|i| !i.is_empty()) {
        let ip: std::net::IpAddr = item
            .parse()
            .map_err(|_| tr!("{} isn't an IPv4 or IPv6 address", item))?;
        let usable = match ip {
            std::net::IpAddr::V4(a) => {
                !(a.is_unspecified() || a.is_broadcast() || a.is_multicast())
            }
            std::net::IpAddr::V6(a) => !(a.is_unspecified() || a.is_multicast()),
        };
        if !usable || ip.is_loopback() {
            return Err(tr!("{} can't be a DNS server", item));
        }
        if !out.contains(&ip) {
            out.push(ip);
        }
    }
    if out.len() > MAX_DNS_SERVERS {
        return Err(tr!("At most {} DNS servers", MAX_DNS_SERVERS));
    }
    Ok(out)
}
