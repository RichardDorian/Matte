use super::*;
use std::net::ToSocketAddrs;

#[test]
fn domains() {
    assert!(domain("tail1234.ts.net"));
    assert!(!domain(""));
    assert!(!domain("a.net\nnameserver 1.2.3.4"));
    assert!(!domain("a b"));
}

/// netd as on the box, Ethernet connected (by hand: no DHCP here), its
/// DNS server `dns`, and Tailscale running as the settings say.
fn the_box(dns: std::net::Ipv4Addr) -> Shared {
    let shared = Shared::default();
    {
        let mut s = shared.lock().unwrap();
        s.set_vpn(VpnStatus::default());
        s.set_iface(Interface {
            name: "box0".into(),
            kind: LinkKind::Ethernet,
            mac: String::new(),
            state: LinkState::Connected,
            ipv4: Some(Ipv4Config {
                address: "192.168.50.2".into(),
                prefix_len: 24,
                gateway: Some("192.168.50.1".into()),
                dns: vec![dns.to_string()],
                lease_secs: 0,
            }),
            ipv6_dns: vec![],
            manual_dns: vec![],
        });
        s.set_dns("box0", LinkKind::Ethernet, Some(vec![dns]));
    }
    let s = shared.clone();
    std::thread::spawn(move || run(s));
    shared
}

fn choose(v: Option<&str>) {
    let v = v.map(String::from);
    matte_settings::Store::open()
        .update(move |s| s.vpn_active = v.clone())
        .unwrap();
}

/// The VPN status once `f` holds, within `secs`.
fn wait(shared: &Shared, what: &str, secs: u64, f: &dyn Fn(&VpnStatus) -> bool) -> VpnStatus {
    let until = Instant::now() + Duration::from_secs(secs);
    loop {
        let v = shared.lock().unwrap().status.vpn.clone().unwrap();
        if f(&v) {
            eprintln!("ok: {what}");
            return v;
        }
        assert!(Instant::now() < until, "{what}: {v:#?}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn sh(cmd: &str) {
    let r = std::process::Command::new("sh").args(["-c", cmd]).status();
    assert!(r.unwrap().success(), "{cmd}");
}

fn resolv() -> String {
    std::fs::read_to_string("/run/dns/resolv.conf").unwrap_or_default()
}

/// Names as the box finds them (through /run/dns/resolv.conf).
fn lookup(name: &str) -> Vec<String> {
    (name, 0)
        .to_socket_addrs()
        .map(|a| a.map(|a| a.ip().to_string()).collect())
        .unwrap_or_default()
}

/// tailscaled runs as on the box: its user, two capabilities.
fn as_the_box() {
    let status = std::fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter(|e| {
            let cmd = std::fs::read(e.path().join("cmdline")).unwrap_or_default();
            String::from_utf8_lossy(&cmd).contains("--tun=tailscale0")
        })
        .filter_map(|e| std::fs::read_to_string(e.path().join("status")).ok())
        .find(|s| s.starts_with("Name:\ttailscaled"))
        .expect("tailscaled runs");
    assert!(
        status.contains("Uid:\t199998\t199998\t199998\t199998"),
        "{status}"
    );
    assert!(status.contains("CapEff:\t0000000000003000"), "{status}");
    assert!(status.contains("NoNewPrivs:\t1"), "{status}");
    eprintln!("ok: as on the box (uid 199998, CAP_NET_ADMIN and CAP_NET_RAW only)");
}

/// tools/tailscale-test.sh account: with Tailscale's own servers and
/// your account. Prints the address to sign in at (and writes it to
/// $TS_LOGIN_FILE), waits for you, then looks at your tailnet: its
/// devices, one reached and found by name, another name still found.
/// Signs out at the end, unless $TS_KEEP is set.
#[test]
#[ignore]
fn real_account() {
    let dns = std::env::var("TS_LINK_DNS").expect("TS_LINK_DNS");
    let shared = the_box(dns.parse().unwrap());
    wait(&shared, "installed", 60, &|v| v.tailscale.version.is_some());
    choose(Some(TAILSCALE));
    let v = wait(&shared, "a sign-in address", 120, &|v| {
        v.tailscale.login_url.is_some()
    });
    let url = v.tailscale.login_url.unwrap();
    eprintln!("SIGN IN AT: {url}");
    if let Ok(f) = std::env::var("TS_LOGIN_FILE") {
        std::fs::write(f, &url).unwrap();
    }
    let v = wait(&shared, "signed in and connected", 3600, &|v| {
        v.state == VpnState::Connected && v.tailscale.account.is_some()
    });
    let t = &v.tailscale;
    eprintln!(
        "account: {:?}, tailnet: {:?}, this box: {:?}",
        t.account, t.tailnet, t.addresses
    );
    for d in &t.devices {
        eprintln!(
            "device: {} ({}) {} {}",
            d.name,
            d.os,
            d.address,
            if d.online { "online" } else { "offline" }
        );
    }
    as_the_box();
    eprintln!("resolv.conf:\n{}", resolv());
    // Another name: still found, at once.
    let t0 = Instant::now();
    assert!(!lookup("example.com").is_empty(), "example.com");
    eprintln!("ok: example.com found in {:?}", t0.elapsed());
    match t.devices.iter().find(|d| d.online && !d.address.is_empty()) {
        None => eprintln!("no other device online: nothing to reach"),
        Some(d) => {
            let magic = resolv().contains("100.100.100.100");
            eprintln!(
                "MagicDNS: {}",
                if magic { "on" } else { "off in this tailnet" }
            );
            // A moment for the path to it (directly or by a relay).
            let reached = (0..5).any(|_| {
                std::process::Command::new("ping")
                    .args(["-c1", "-W3", &d.address])
                    .stdout(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
            });
            eprintln!(
                "{}: {} {}",
                d.name,
                d.address,
                if reached {
                    "answers ping"
                } else {
                    "doesn't answer ping (it may refuse it)"
                }
            );
            if magic {
                let found = lookup(&d.name);
                eprintln!("{} by name: {found:?}", d.name);
                assert!(found.contains(&d.address), "{} by name", d.name);
                eprintln!("ok: found by its name through MagicDNS");
            }
        }
    }
    if std::env::var_os("TS_KEEP").is_none() {
        assert!(matches!(
            command(&shared, NetRequest::TailscaleLogout),
            NetResponse::Ok
        ));
        wait(&shared, "signed out", 60, &|v| {
            v.tailscale.account.is_none()
        });
        choose(None);
        wait(&shared, "off", 60, &|v| v.active.is_none());
    }
}

/// tools/tailscale-test.sh: netd's side with the real tailscaled,
/// against Headscale, in namespaces of their own.
#[test]
#[ignore]
fn real_tailnet() {
    let env = |k: &str| std::env::var(k).expect(k);
    let shared = the_box("192.168.50.1".parse().unwrap());
    let wait = |what: &str, f: &dyn Fn(&VpnStatus) -> bool| wait(&shared, what, 60, f);
    let v = wait("installed", &|v| v.tailscale.version.is_some());
    assert_eq!(v.active, None);

    choose(Some(TAILSCALE));
    let v = wait("a sign-in address", &|v| v.tailscale.login_url.is_some());
    assert_eq!(
        (v.active.as_deref(), &v.state),
        (Some(TAILSCALE), &VpnState::Connecting)
    );
    let url = v.tailscale.login_url.unwrap();
    eprintln!("the QR code: {url}");
    // Approved, as on the viewer's phone.
    sh(&format!(
        "{} {}",
        env("TS_REGISTER"),
        url.rsplit('/').next().unwrap()
    ));
    let v = wait("connected", &|v| {
        v.state == VpnState::Connected && v.tailscale.devices.iter().any(|d| d.online)
    });
    let t = &v.tailscale;
    assert_eq!(
        (
            t.account.is_some(),
            t.tailnet.is_some(),
            t.login_url.as_deref()
        ),
        (true, true, None)
    );
    assert!(t.addresses.iter().any(|a| a.starts_with("100.")), "{t:?}");
    let peer = env("PEER_IP");
    assert_eq!(t.devices[0].name, "peer");
    assert_eq!(t.devices[0].address, peer);

    as_the_box();

    // MagicDNS, written by netd; the other device by its short name.
    let r = resolv();
    assert!(
        r.starts_with(
            "search spike.test\nnameserver 100.100.100.100\nnameserver 192.168.50.1\n"
        ),
        "{r}"
    );
    let found = ("peer", 0)
        .to_socket_addrs()
        .map(|a| a.map(|a| a.ip().to_string()).collect::<Vec<_>>());
    assert_eq!(found.unwrap(), [peer.as_str()], "peer by name");
    sh(&format!("ping -c1 -W5 {peer} >/dev/null"));
    // Another name: from the network's server, through MagicDNS or
    // after it, without waiting for it.
    let t0 = Instant::now();
    let found = ("example.com", 0)
        .to_socket_addrs()
        .map(|a| a.map(|a| a.ip().to_string()).collect::<Vec<_>>());
    eprintln!("example.com in {:?}", t0.elapsed());
    sh("dig +time=2 +tries=1 @100.100.100.100 example.com | grep -E 'status|Query time'");
    assert_eq!(found.unwrap(), ["192.0.2.80"]);
    assert!(t0.elapsed() < Duration::from_secs(1), "{:?}", t0.elapsed());

    // Signed out: asked to sign in again, the tailnet's DNS gone.
    assert!(matches!(
        command(&shared, NetRequest::TailscaleLogout),
        NetResponse::Ok
    ));
    wait("signed out", &|v| {
        v.tailscale.login_url.is_some() && v.tailscale.account.is_none()
    });
    assert!(!resolv().contains("100.100.100.100"), "{}", resolv());

    // Another VPN, or none: it stops, and takes its interface away.
    choose(None);
    wait("off", &|v| v.active.is_none() && v.state == VpnState::Off);
    let until = Instant::now() + Duration::from_secs(10);
    while Path::new("/sys/class/net/tailscale0").exists() {
        assert!(Instant::now() < until, "tailscale0 stays");
        std::thread::sleep(Duration::from_millis(100));
    }

    assert!(matches!(
        command(&shared, NetRequest::TailscaleRemove),
        NetResponse::Ok
    ));
    wait("removed", &|v| v.tailscale.version.is_none());
    assert_eq!(std::fs::read_dir(paths().dir).unwrap().count(), 0);
}

/// The download, for real (needs the internet): tools/tailscale-test.sh
/// download.
#[test]
#[ignore]
fn real_download() {
    WAKE.get_or_init(Wake::new);
    let shared = Shared::default();
    shared.lock().unwrap().set_vpn(VpnStatus::default());
    assert!(matches!(
        command(&shared, NetRequest::TailscaleInstall),
        NetResponse::Ok
    ));
    let until = Instant::now() + Duration::from_secs(600);
    loop {
        let t = shared.lock().unwrap().status.vpn.clone().unwrap().tailscale;
        if t.download.is_none() && !DOWNLOADING.load(SeqCst) {
            assert_eq!(t.download_error, None);
            break;
        }
        assert!(Instant::now() < until, "{t:?}");
        std::thread::sleep(Duration::from_millis(500));
    }
    let v = version().expect("installed");
    eprintln!(
        "installed {v}: {} bytes",
        std::fs::metadata(paths().program()).unwrap().len()
    );
    let out = std::process::Command::new(paths().program())
        .arg("--version")
        .current_dir(paths().dir)
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&out.stdout).starts_with(&v),
        "{out:?}"
    );
}
