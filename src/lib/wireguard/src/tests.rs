use super::*;

const PRIVATE: &str = "yAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk=";
const PUBLIC: &str = "xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=";

fn conf(interface: &str, peer: &str) -> String {
    format!(
        "[Interface]\nPrivateKey = {PRIVATE}\n{interface}\n[Peer]\nPublicKey = {PUBLIC}\n{peer}\n"
    )
}

fn cidr(s: &str) -> Cidr {
    parse_cidrs(s).unwrap().0[0]
}

#[test]
fn keys_round_trip_and_are_never_shown() {
    let k = Key::parse(PRIVATE).unwrap();
    assert_eq!(k.to_base64(), PRIVATE);
    assert_eq!(k.0[0], 0xc8);
    assert_eq!(format!("{k:?}"), "Key(..)");
    for bad in ["", "abc", &PRIVATE[1..], &PRIVATE.replace('+', "-")] {
        let e = Key::parse(bad).unwrap_err();
        assert!(bad.len() < 10 || !e.contains(bad), "{e}");
    }
    // Bits past the 32nd byte.
    assert!(Key::parse(&PRIVATE.replace("mk=", "ml=")).is_err());
    let c = parse(&conf(
        "Address = 10.0.0.2/32",
        "Endpoint = a.b:1\nAllowedIPs = 10.0.0.0/24",
    ))
    .unwrap();
    assert!(!format!("{c:?}").contains(PRIVATE));
}

#[test]
fn a_whole_file() {
    let c = parse(&conf(
        "Address = 10.8.0.2/24 # the box\nDNS = 10.8.0.1\nMTU = 1380\nListenPort=51821",
        &format!("PresharedKey = {PRIVATE}\nEndpoint = vpn.example.org:51820\nAllowedIPs = 10.8.0.7/24, 192.168.1.0/24\nPersistentKeepalive = 15"),
    ))
    .unwrap();
    assert_eq!(c.address.to_string(), "10.8.0.2/24");
    assert_eq!(c.dns, [Ipv4Addr::new(10, 8, 0, 1)]);
    assert_eq!((c.mtu, c.listen_port), (Some(1380), Some(51821)));
    let (p, e) = c.server().unwrap();
    assert_eq!(e.to_string(), "vpn.example.org:51820");
    assert_eq!(p.keepalive, Some(15));
    assert!(p.preshared_key.is_some());
    // Host bits are cleared, as the kernel wants in a route.
    let routes: Vec<String> = c.routes().map(|r| r.to_string()).collect();
    assert_eq!(routes, ["10.8.0.0/24", "192.168.1.0/24"]);
    assert!(c.notes.is_empty(), "{:?}", c.notes);
}

#[test]
fn case_bom_and_line_ends_dont_matter() {
    let t = conf(
        "address=10.0.0.2",
        "ENDPOINT=1.2.3.4:51820\nallowedips=0.0.0.0/0",
    );
    let c = parse(&format!("\u{feff}{}", t.replace('\n', "\r\n"))).unwrap();
    assert_eq!(c.address.prefix, 32);
    assert_eq!(c.routes().next().unwrap().to_string(), "0.0.0.0/0");
}

#[test]
fn ipv6_and_commands_are_left_out_and_said() {
    let c = parse(&conf(
        "Address = 10.0.0.2/32, fd00::2/128\nDNS = 10.0.0.1, fd00::1, lan\nPostUp = rm -rf /",
        "Endpoint = 1.2.3.4:51820\nAllowedIPs = 0.0.0.0/0, ::/0",
    ))
    .unwrap();
    assert_eq!(c.routes().count(), 1);
    assert_eq!(c.dns.len(), 1);
    assert_eq!(c.notes.len(), 3, "{:?}", c.notes);
    assert!(!format!("{:?}", c.notes).contains("rm -rf"));
}

#[test]
fn what_cant_work_is_refused() {
    let peer = "Endpoint = 1.2.3.4:51820\nAllowedIPs = 0.0.0.0/0";
    for (text, why) in [
        ("".into(), "private key"),
        ("hello".into(), "not a WireGuard setting"),
        ("a = b".into(), "isn't a WireGuard"),
        (conf("", peer), "address in the VPN is missing"),
        (conf("Address = fd00::2/128", peer), "only IPv6"),
        (conf("Address = 10.0.0.2/33", peer), "10.0.0.2/33"),
        (
            conf("Address = 10.0.0.2", "AllowedIPs = 0.0.0.0/0"),
            "Endpoint",
        ),
        (
            conf("Address = 10.0.0.2", "Endpoint = [fd00::1]:51820"),
            "IPv6",
        ),
        (
            conf("Address = 10.0.0.2", "Endpoint = a.b:1\nAllowedIPs = ::/0"),
            "AllowedIPs",
        ),
        (
            format!("[Interface]\nPrivateKey = {PRIVATE}\nAddress = 10.0.0.2"),
            "[Peer]",
        ),
    ] {
        let e = parse(&text).unwrap_err();
        assert!(e.contains(why), "{e} (expected {why})");
        assert!(!e.contains(PRIVATE));
    }
    assert!(parse(&"#".repeat(MAX_BYTES + 1)).is_err());
}

#[test]
fn endpoints() {
    assert!(Endpoint::parse("my-box.example.org:51820").is_ok());
    for bad in ["example.org", "example.org:0", "a b:1", ":51820", "x:99999"] {
        assert!(Endpoint::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn everything_or_some_networks() {
    let all = |ips: &str| {
        let peer = format!("Endpoint = a.b:1\nAllowedIPs = {ips}");
        parse(&conf("Address = 10.0.0.2", &peer))
            .unwrap()
            .everything()
    };
    assert!(all("10.0.0.0/8, 0.0.0.0/0"));
    assert!(all("0.0.0.0/1, 128.0.0.0/1"));
    assert!(!all("0.0.0.0/1"));
    assert!(!all("10.0.0.0/8"));
}

#[test]
fn ipv6_is_wanted_with_everything_or_ipv6_networks() {
    let v6 = |address: &str, ips: &str| {
        let peer = format!("Endpoint = a.b:1\nAllowedIPs = {ips}");
        parse(&conf(&format!("Address = {address}"), &peer))
            .unwrap()
            .wants_ipv6()
    };
    assert!(v6("10.0.0.2", "0.0.0.0/0"), "everything");
    assert!(v6("10.0.0.2", "10.0.0.0/8, fd00::/8"), "an IPv6 network");
    assert!(!v6("10.0.0.2", "10.0.0.0/8"), "IPv4 networks only");
    assert!(
        !v6("10.0.0.2, fd00::2/128", "10.0.0.0/8"),
        "an IPv6 address alone sends nothing through"
    );
}

#[test]
fn networks() {
    assert!(cidr("192.168.1.0/24").contains(Ipv4Addr::new(192, 168, 1, 9)));
    assert!(!cidr("192.168.1.0/24").contains(Ipv4Addr::new(192, 168, 2, 9)));
    assert!(cidr("0.0.0.0/0").contains(Ipv4Addr::new(8, 8, 8, 8)));
    assert_eq!(cidr("0.0.0.0/0").netmask(), Ipv4Addr::UNSPECIFIED);
    assert_eq!(cidr("10.0.0.1").netmask(), Ipv4Addr::BROADCAST);
}

#[test]
fn an_edit_changes_only_what_it_names() {
    // Two peers: the server is the second, the one with an address.
    let text = format!(
        "# mine\n[Interface]\nPrivateKey = {PRIVATE}\nAddress = 10.0.0.2/32\nMTU = 1380\nDNS = 10.0.0.1\n\n[Peer]\nPublicKey = {PUBLIC}\nAllowedIPs = 10.1.0.0/24\n\n[Peer]\npublickey = {PUBLIC}\nPresharedKey = {PRIVATE}\nEndpoint = old.example.org:51820\nAllowedIPs = 10.0.0.0/24\nAllowedIPs = 10.2.0.0/24\nPersistentKeepalive = 15\n"
    );
    let before = parse(&text).unwrap();
    assert_eq!(parse(&edit(&text, &[]).unwrap()).unwrap(), before);
    let new = edit(
        &text,
        &[
            (Setting::Endpoint, "new.example.org:1234".into()),
            (Setting::AllowedIps, "0.0.0.0/0".into()),
            (Setting::PresharedKey, String::new()),
            (Setting::Dns, String::new()),
            (Setting::Mtu, "1280".into()),
            (Setting::ListenPort, "51821".into()),
            (Setting::Keepalive, String::new()),
        ],
    )
    .unwrap();
    assert!(new.starts_with("# mine\n"));
    let mut want = before.clone();
    want.dns.clear();
    (want.mtu, want.listen_port) = (Some(1280), Some(51821));
    want.peers[1].keepalive = None;
    want.peers[1].endpoint = Some(Endpoint::parse("new.example.org:1234").unwrap());
    want.peers[1].allowed_ips = vec![cidr("0.0.0.0/0")];
    want.peers[1].preshared_key = None;
    assert_eq!(parse(&new).unwrap(), want);
    // What couldn't work is refused, and no line can be slipped in.
    assert!(edit(&text, &[(Setting::Endpoint, String::new())]).is_err());
    assert!(edit(&text, &[(Setting::PrivateKey, "x".into())]).is_err());
    assert!(edit(&text, &[(Setting::Address, "10.0.0.3\nMTU = 600".into())]).is_err());
}

#[test]
fn typed_fields_make_a_file() {
    let t = Typed {
        private_key: PRIVATE.into(),
        address: " 10.0.0.2/32 ".into(),
        public_key: PUBLIC.into(),
        endpoint: "vpn.example.org:51820".into(),
        // A line break can't add a setting of its own.
        allowed_ips: "10.0.0.0/24\nEndpoint = evil:1".into(),
        ..Default::default()
    };
    assert!(parse(&t.to_conf()).is_err());
    let t = Typed {
        allowed_ips: "10.0.0.0/24".into(),
        ..t
    };
    let c = parse(&t.to_conf()).unwrap();
    assert_eq!(c.server().unwrap().1.host, "vpn.example.org");
    assert!(c.dns.is_empty());
    assert_eq!(
        (c.mtu, c.listen_port, c.peers[0].keepalive),
        (None, None, None)
    );
    let t = Typed {
        mtu: "1280".into(),
        listen_port: "51821".into(),
        keepalive: "15".into(),
        ..t
    };
    let c = parse(&t.to_conf()).unwrap();
    assert_eq!(
        (c.mtu, c.listen_port, c.peers[0].keepalive),
        (Some(1280), Some(51821), Some(15))
    );
    assert_eq!(format!("{t:?}"), "Typed(..)");
}
