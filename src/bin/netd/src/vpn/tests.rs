use super::*;
use std::net::{ToSocketAddrs, UdpSocket};
use std::os::fd::AsRawFd;
use std::path::PathBuf;

const CONF: &str = "[Interface]\nPrivateKey = yAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk=\nAddress = 10.0.0.2/24\n[Peer]\nPublicKey = xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=\nEndpoint = 1.2.3.4:51820\nAllowedIPs = 10.0.0.0/24\n";

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("matte-vpn-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

#[test]
fn saved_privately_listed_by_name_and_removed() {
    use std::os::unix::fs::PermissionsExt;
    let d = tmp("files");
    let b = save(&d, "b\nPostUp = x", CONF).unwrap();
    let a = save(&d, "A", CONF).unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&d), 0o700);
    assert_eq!(mode(&d.join(format!("{a}.conf"))), 0o600);
    let l = load(&d);
    assert_eq!([&l[0].id, &l[1].id], [&a, &b]);
    assert_eq!(l[1].name, "b PostUp = x");
    assert!(l[1].config.notes.is_empty(), "the name is only a name");
    // What is published has no secret.
    assert!(!format!("{:?}", profile(&l[0])).contains("yAnz5TF"));
    assert!(save(&d, "bad", "[Interface]").is_err());
    // Changed in place: same id, still private, the key kept.
    let c = VpnChanges {
        name: Some("Z".into()),
        endpoint: Some("5.6.7.8:1".into()),
        ..Default::default()
    };
    change(&d, &a, c).unwrap();
    assert_eq!(mode(&d.join(format!("{a}.conf"))), 0o600);
    let l2 = load(&d);
    assert_eq!((l2[1].id.as_str(), l2[1].name.as_str()), (a.as_str(), "Z"));
    assert_eq!(profile(&l2[1]).endpoint, "5.6.7.8:1");
    assert_eq!(l2[1].config.private_key, l[0].config.private_key);
    // One that couldn't work leaves the file as it was.
    let c = VpnChanges {
        address: Some("nowhere".into()),
        ..Default::default()
    };
    assert!(change(&d, &a, c.clone()).is_err());
    assert_eq!(load(&d)[1].config, l2[1].config);
    assert!(change(&d, "00000000", c.clone()).is_err());
    assert!(change(&d, "../x", c).is_err());
    assert!(remove(&d, "../../etc").is_err());
    remove(&d, &a).unwrap();
    assert_eq!(load(&d).len(), 1);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn the_box_starts_with_the_vpn_chosen_for_it() {
    let d = tmp("startup");
    let (a, b) = (save(&d, "a", CONF).unwrap(), save(&d, "b", CONF).unwrap());
    let marker = d.join("run/vpn-started");
    let mut store = matte_settings::Store::open_at(d.join("settings.toml"));
    let mut boot = |active: Option<&String>, start: Option<&String>, first: bool| {
        let (active, start) = (active.cloned(), start.cloned());
        store
            .update(move |s| {
                s.vpn_active = active.clone();
                s.vpn_at_startup = start.clone();
            })
            .unwrap();
        if first {
            let _ = std::fs::remove_file(&marker);
        }
        at_startup(&marker, &d, &mut store);
        store.get().vpn_active.clone()
    };
    assert_eq!(boot(None, Some(&a), true), Some(a.clone()), "it was off");
    assert_eq!(boot(Some(&b), Some(&a), true), Some(a.clone()));
    assert_eq!(boot(Some(&b), None, true), None, "none is chosen");
    assert_eq!(boot(Some(&b), Some(&"00000000".into()), true), None);
    // netd restarted, not the box: what is in use stays.
    assert_eq!(boot(Some(&b), Some(&a), false), Some(b.clone()));
    assert_eq!(boot(None, Some(&a), false), None);
    std::fs::remove_dir_all(&d).unwrap();
}

fn iface(name: &str, kind: LinkKind, state: LinkState, address: &str) -> Interface {
    Interface {
        name: name.into(),
        kind,
        mac: String::new(),
        state,
        ipv4: Some(Ipv4Config {
            address: address.into(),
            prefix_len: 24,
            gateway: Some("192.168.1.1".into()),
            dns: vec![],
            lease_secs: 0,
        }),
        ipv6_dns: vec![],
        manual_dns: vec![],
    }
}

#[test]
fn goes_over_ethernet_then_wifi() {
    let wifi = iface("wlan0", LinkKind::Wifi, LinkState::Connected, "192.168.1.3");
    let eth = |s| iface("eth0", LinkKind::Ethernet, s, "192.168.1.2");
    let on = |l: &[Interface]| underlay(l).map(|u| u.iface);
    assert_eq!(
        on(&[wifi.clone(), eth(LinkState::Connected)]).as_deref(),
        Some("eth0")
    );
    assert_eq!(
        on(&[wifi, eth(LinkState::NoCarrier)]).as_deref(),
        Some("wlan0")
    );
    assert_eq!(on(&[eth(LinkState::Configuring)]), None);
}

#[test]
fn the_server_is_reached_outside_the_tunnel() {
    let link = underlay(&[iface(
        "eth0",
        LinkKind::Ethernet,
        LinkState::Connected,
        "192.168.1.2",
    )])
    .unwrap();
    let gw = |ip: [u8; 4]| server_route(ip.into(), &link, 2).map(|r| r.gateway);
    assert_eq!(gw([1, 2, 3, 4]), Some(Some([192, 168, 1, 1].into())));
    assert_eq!(gw([192, 168, 1, 9]), Some(None), "on the local network");
    assert_eq!(gw([127, 0, 0, 1]), None);
}

#[test]
fn when_to_look_and_when_to_give_up() {
    let s = Duration::from_secs;
    assert_eq!(look(None, s(0)), Look::Waiting(Duration::from_millis(250)));
    assert_eq!(look(None, s(10)), Look::Waiting(s(2)));
    assert_eq!(look(None, ANSWER), Look::Dead);
    assert_eq!(look(Some(s(20)), s(500)), Look::Alive(s(180)));
    assert_eq!(look(Some(STALE), s(500)), Look::Dead);
}

/// box0, as tools/vpn-test.sh makes it.
fn box0() -> Interface {
    let mut i = iface(
        "box0",
        LinkKind::Ethernet,
        LinkState::Connected,
        "192.168.50.2",
    );
    i.ipv4.as_mut().unwrap().gateway = Some("192.168.50.1".into());
    i
}

/// Until the VPN's status is as `f` wants it, looked at every `every`:
/// `what` fails after `secs`.
fn wait_for(shared: &Shared, what: &str, secs: u64, every: Duration, f: &dyn Fn(&VpnStatus) -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let v = shared.lock().unwrap().status.vpn.clone();
        if v.as_ref().is_some_and(f) {
            return;
        }
        assert!(Instant::now() < end, "{what}: {v:?}");
        std::thread::sleep(every);
    }
}

/// A real tunnel, with data through it: needs a network namespace, so
/// it is run by tools/vpn-test.sh, which also runs the server.
#[test]
#[ignore = "run by tools/vpn-test.sh"]
fn real_tunnel() {
    let env = |k: &str| std::env::var(k).expect(k);
    let ping = |ip: &str| {
        std::process::Command::new("ping")
            .args(["-c1", "-W2", ip])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    let resolv = || std::fs::read_to_string(crate::RESOLV).unwrap_or_default();
    let shared = Shared::default();
    let id = save(&dir(), "Test", &env("VPN_CONF")).unwrap();
    {
        let mut s = shared.lock().unwrap();
        s.set_iface(box0());
        s.set_dns(
            "box0",
            LinkKind::Ethernet,
            Some(vec![[192, 168, 50, 1].into()]),
        );
    }
    prepare(&shared);
    let runner = shared.clone();
    std::thread::spawn(move || run(runner));
    let wait = |what: &str, f: &dyn Fn(&VpnStatus) -> bool| {
        wait_for(&shared, what, 30, Duration::from_millis(50), f)
    };
    let set = |v: Option<String>| {
        matte_settings::Store::open()
            .update(move |s| s.vpn_active = v.clone())
            .unwrap()
    };
    wait("listed, off", &|v| {
        v.profiles.len() == 1 && v.state == VpnState::Off
    });
    assert!(!ping("10.9.0.1"), "nothing goes through before it is on");
    set(Some(id.clone()));
    wait("connected", &|v| v.state == VpnState::Connected);
    let read = || match stats(&shared) {
        NetResponse::VpnStats(s) => s,
        r => panic!("{r:?}"),
    };
    let before = read();
    assert!(ping("10.9.0.1"), "the server, through the tunnel");
    let after = read();
    assert!(
        after.received >= before.received + 84,
        "{before:?} {after:?}"
    );
    assert!(after.sent >= before.sent + 84, "{before:?} {after:?}");
    assert_eq!(after.server, "198.51.100.1:51820");
    assert!(after.handshake_secs < 30 && after.connected_secs < 30);
    assert!(ping("203.0.113.9"), "everything goes through (0.0.0.0/0)");
    assert!(ping("192.168.50.1"), "the local network, directly");
    assert_eq!(
        resolv(),
        "nameserver 10.9.0.1\noptions timeout:2 attempts:2\n"
    );
    // A new name changes nothing to the tunnel; a new server makes it
    // again, and so does going back to the right one.
    let edit = |c: VpnChanges| {
        change(&dir(), &id, c).unwrap();
        wake();
    };
    let index = wg::index(IFACE);
    edit(VpnChanges {
        name: Some("Renamed".into()),
        ..Default::default()
    });
    wait("renamed", &|v| v.profiles[0].name == "Renamed");
    assert_eq!(wg::index(IFACE), index, "the same tunnel");
    let server = |port: u16| VpnChanges {
        endpoint: Some(format!("198.51.100.1:{port}")),
        ..Default::default()
    };
    edit(server(51999));
    wait("the old tunnel closed", &|v| {
        v.state == VpnState::Connecting
    });
    assert!(!ping("10.9.0.1"));
    edit(server(51820));
    wait("connected with the right server", &|v| {
        v.state == VpnState::Connected
    });
    assert!(ping("10.9.0.1"), "its keys were kept");
    set(None);
    wait("off", &|v| v.state == VpnState::Off);
    assert!(matches!(stats(&shared), NetResponse::Error { .. }));
    assert!(wg::index(IFACE).is_none());
    assert!(!ping("10.9.0.1"));
    assert_eq!(
        resolv(),
        "nameserver 192.168.50.1\noptions timeout:2 attempts:2\n"
    );
    // The link goes away and comes back.
    set(Some(id.clone()));
    wait("connected again", &|v| v.state == VpnState::Connected);
    shared.lock().unwrap().remove_iface("box0");
    wait("no network", &|v| v.state == VpnState::NoNetwork);
    assert!(wg::index(IFACE).is_none());
    // Removing the one in use closes it.
    assert_eq!(remove(&dir(), &id), Ok(()));
    wake();
    wait("removed", &|v| {
        v.profiles.is_empty() && v.state == VpnState::Off
    });
    // A server that doesn't answer: said, and the box not cut off.
    let dead = env("VPN_CONF").replace(":51820", ":51999");
    let id = save(&dir(), "Dead", &dead).unwrap();
    shared.lock().unwrap().set_iface(box0());
    set(Some(id));
    wait("no answer", &|v| {
        v.state
            == VpnState::Failed {
                message: NO_ANSWER.into(),
            }
    });
    assert!(ping("198.51.100.1"), "still reached directly");
    assert_eq!(
        resolv(),
        "nameserver 192.168.50.1\noptions timeout:2 attempts:2\n"
    );
}

/// What leaves box0 that the kill switch should have kept in: packets
/// to anything but the server and the local network (IPv6's included),
/// and DNS requests.
#[derive(Default)]
struct Leaks {
    direct: std::sync::atomic::AtomicUsize,
    names: std::sync::atomic::AtomicUsize,
    /// Of `direct`, over IPv6; counted on its own.
    ipv6: std::sync::atomic::AtomicUsize,
}

impl Leaks {
    fn take(&self) -> (usize, usize) {
        use std::sync::atomic::Ordering::SeqCst;
        (self.direct.swap(0, SeqCst), self.names.swap(0, SeqCst))
    }

    fn take_ipv6(&self) -> usize {
        self.ipv6.swap(0, std::sync::atomic::Ordering::SeqCst)
    }

    /// Watch every packet box0 sends, from now on.
    fn watch() -> std::sync::Arc<Self> {
        use std::sync::atomic::Ordering::SeqCst;
        let all = (libc::ETH_P_ALL as u16).to_be();
        let fd = unsafe { libc::socket(libc::AF_PACKET, libc::SOCK_RAW, all as i32) };
        assert!(fd >= 0, "{}", std::io::Error::last_os_error());
        let leaks = std::sync::Arc::new(Self::default());
        let out = leaks.clone();
        std::thread::spawn(move || loop {
            let mut b = [0u8; 2048];
            let mut from: libc::sockaddr_ll = unsafe { std::mem::zeroed() };
            let mut len = std::mem::size_of_val(&from) as u32;
            let n = unsafe {
                let from = &mut from as *mut _ as *mut libc::sockaddr;
                libc::recvfrom(fd, b.as_mut_ptr().cast(), b.len(), 0, from, &mut len)
            };
            // Over Ethernet, sent by us, not on wg0 or lo.
            let sent = from.sll_pkttype == libc::PACKET_OUTGOING;
            let box0 = Some(from.sll_ifindex as u32) == wg::index("box0");
            if !sent || !box0 {
                continue;
            }
            // IPv6 beyond the link (not neighbour discovery).
            if n >= 54 && b[12..14] == [0x86, 0xdd] {
                let to = std::net::Ipv6Addr::from(<[u8; 16]>::try_from(&b[38..54]).unwrap());
                if !to.is_multicast() && !to.is_unicast_link_local() {
                    out.ipv6.fetch_add(1, SeqCst);
                    out.direct.fetch_add(1, SeqCst);
                }
                continue;
            }
            if n < 38 || b[12..14] != [8, 0] {
                continue;
            }
            let to = Ipv4Addr::new(b[30], b[31], b[32], b[33]);
            let local = to.octets()[..3] == [192, 168, 50];
            if b[23] == 17 && b[36..38] == 53u16.to_be_bytes() {
                out.names.fetch_add(1, SeqCst);
            } else if !local && !to.is_multicast() && to != Ipv4Addr::new(198, 51, 100, 1) {
                out.direct.fetch_add(1, SeqCst);
            }
        });
        leaks
    }
}

/// The kill switch: an app sends to the internet all along, and every
/// packet that leaves the box is looked at. Run by tools/vpn-test.sh;
/// about 5 minutes (a server that vanishes takes 200 s to be missed).
#[test]
#[ignore = "run by tools/vpn-test.sh"]
fn kill_switch() {
    let sh = |cmd: &str| {
        let r = std::process::Command::new("sh").args(["-c", cmd]).status();
        assert!(r.unwrap().success(), "{cmd}");
    };
    let server = std::env::var("VPN_SERVER_PID").unwrap();
    let server = |cmd: &str| sh(&format!("nsenter -t {server} -n {cmd}"));
    let conf = std::env::var("VPN_CONF").unwrap();
    let shared = Shared::default();
    let link = |up: bool| {
        if !up {
            let mut s = shared.lock().unwrap();
            s.remove_iface("box0");
            s.set_dns("box0", LinkKind::Ethernet, None);
            return;
        }
        let i = box0();
        let mut s = shared.lock().unwrap();
        s.set_dns(
            "box0",
            LinkKind::Ethernet,
            Some(vec![[192, 168, 50, 1].into()]),
        );
        s.set_iface(i);
    };
    let wait = |what: &str, secs: u64, f: &dyn Fn(&VpnStatus) -> bool| {
        wait_for(&shared, what, secs, Duration::from_millis(20), f)
    };
    let connected = |v: &VpnStatus| v.state == VpnState::Connected;
    let failed = |v: &VpnStatus| matches!(v.state, VpnState::Failed { .. });
    let pause = || std::thread::sleep(Duration::from_secs(1));
    let set = |f: fn(&mut matte_settings::Settings, String), id: &str| {
        let id = id.to_string();
        let r = matte_settings::Store::open().update(move |s| f(s, id.clone()));
        r.unwrap()
    };

    // The box is off: no address yet. It starts with this VPN.
    sh("ip route del default; ip addr flush dev box0");
    let id = save(&dir(), "Test", &conf).unwrap();
    set(
        |s, id| {
            s.vpn_at_startup = Some(id.clone());
            s.vpn_kill_switch = vec![id];
        },
        &id,
    );
    let leaks = Leaks::watch();
    std::thread::spawn(|| {
        let s = UdpSocket::bind("0.0.0.0:0").unwrap();
        let s6 = UdpSocket::bind("[::]:0").unwrap();
        loop {
            let _ = s.send_to(b"app", "192.0.2.80:9");
            let _ = s6.send_to(b"app", "[2001:db8:ff::80]:9");
            std::thread::sleep(Duration::from_millis(2));
        }
    });
    // IPv6 comes back by itself: addresses, routes and DNS servers.
    let ipv6_back = |what: &str| {
        let end = Instant::now() + Duration::from_secs(20);
        leaks.take_ipv6();
        while leaks.take_ipv6() == 0 {
            assert!(Instant::now() < end, "{what}: no IPv6");
            std::thread::sleep(Duration::from_millis(100));
        }
        let resolv = || std::fs::read_to_string(crate::RESOLV).unwrap_or_default();
        while !resolv().contains("nameserver 2001:db8:50::53") {
            assert!(Instant::now() < end, "{what}: {}", resolv());
            std::thread::sleep(Duration::from_millis(100));
        }
    };

    // Startup: the network comes before the tunnel, and nothing leaves.
    prepare(&shared);
    let plug = "ip addr add 192.168.50.2/24 dev box0 && ip route add default via 192.168.50.1 metric 100";
    sh(plug);
    link(true);
    // The network has IPv6 too: its router, in the server's namespace,
    // gives addresses, a route and a DNS server (SLAAC, RDNSS).
    let router = std::env::var("VPN_SERVER_PID").unwrap();
    std::thread::spawn(move || {
        let ns = std::fs::File::open(format!("/proc/{router}/ns/net")).unwrap();
        let r = unsafe { libc::setns(ns.as_raw_fd(), libc::CLONE_NEWNET) };
        assert_eq!(r, 0, "{}", std::io::Error::last_os_error());
        crate::ra::advertise(
            "srv0",
            "2001:db8:50::".parse().unwrap(),
            "2001:db8:50::53".parse().unwrap(),
        )
    });
    let ra = shared.clone();
    std::thread::spawn(move || crate::ra::run(ra));
    pause();
    assert_eq!(leaks.take(), (0, 0), "at startup");
    let lookup = || ("app.example", 80).to_socket_addrs().is_ok();
    assert!(!lookup());
    assert_eq!(leaks.take(), (0, 0), "no name either");
    let runner = shared.clone();
    std::thread::spawn(move || run(runner));
    // The time is asked for all along too, and never past the barrier.
    let clock = shared.clone();
    std::thread::spawn(move || crate::sntp::run(clock));
    wait("connected", 30, &connected);
    pause();
    assert_eq!(leaks.take(), (0, 0), "connecting");
    sh("ping -c1 -W2 203.0.113.9 >/dev/null");

    // The cable is pulled, and plugged back.
    sh("ip link set box0 down");
    link(false);
    wait("no network", 10, &|v| v.state == VpnState::NoNetwork);
    sh("ip link set box0 up && ip route add default via 192.168.50.1 metric 100");
    link(true);
    wait("connected again", 40, &connected);
    pause();
    assert_eq!(leaks.take(), (0, 0), "cable");

    // netd is restarted: the next one finds the barrier, and the tunnel
    // of the one before goes.
    prepare(&Shared::default());
    pause();
    assert_eq!(leaks.take(), (0, 0), "netd restarted");
    wake();
    wait("missed", 40, &|v| !connected(v));
    wait("made again", 60, &connected);
    assert_eq!(leaks.take(), (0, 0), "made again");

    // The server vanishes: blocked, but not the local network.
    server("ip link set wgs down");
    wait("the server is missed", 260, &failed);
    wait("blocked", 1, &|v| v.blocked == VpnBlocked::Internet);
    pause();
    assert!(!lookup());
    assert_eq!(leaks.take(), (0, 0), "server gone");
    sh("ping -c1 -W2 192.168.50.1 >/dev/null");
    server("ip link set wgs up");
    wait("back by itself", 70, &connected);
    wait("unblocked", 1, &|v| v.blocked == VpnBlocked::Nothing);
    assert_eq!(leaks.take(), (0, 0), "server back");

    // A server with a name: only its resolution gets out.
    let named = VpnChanges {
        endpoint: Some("vpn.example:51820".into()),
        ..Default::default()
    };
    change(&dir(), &id, named).unwrap();
    wake();
    wait("no such name", 40, &failed);
    let (direct, names) = leaks.take();
    assert_eq!(direct, 0, "resolving");
    assert!(names > 0, "its name was asked");
    assert!(!lookup());
    assert_eq!(leaks.take(), (0, 0), "the window is closed again");

    // Without the kill switch, the same traffic does get out: the
    // checks above do see it.
    set(|s, _| s.vpn_kill_switch.clear(), &id);
    wait("no kill switch", 10, &|v| !v.kill_switch);
    pause();
    assert!(leaks.take().0 > 0, "directly, as chosen");
    // Not connected: IPv6 too, which the checks above see as well.
    ipv6_back("no kill switch");
    // Turned off with the kill switch on: nothing is blocked either.
    set(|s, id| s.vpn_kill_switch = vec![id], &id);
    wait("kill switch", 10, &|v| v.kill_switch);
    pause();
    leaks.take();
    pause();
    assert_eq!(leaks.take().0, 0, "on again");
    set(|s, _| s.vpn_active = None, &id);
    wait("off", 40, &|v| v.state == VpnState::Off);
    pause();
    assert!(leaks.take().0 > 0, "the VPN is off");
    ipv6_back("the VPN is off");
}
