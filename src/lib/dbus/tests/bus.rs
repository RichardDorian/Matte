//! `matte_dbus` on a real bus: a private dbus-daemon, as on the box. Not
//! run where there is no dbus-daemon.

use matte_dbus::{get_prop, get_prop_async, name_owner, Follower, SystemBus};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const DEVICE: &str = "/test/device";
const AGENT: &str = "/test/agent";

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Start a bus and make it the system bus of this process.
fn daemon() -> Option<Daemon> {
    let child = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .spawn();
    let mut d = match child {
        Ok(c) => Daemon(c),
        Err(e) => {
            eprintln!("skipped: no dbus-daemon ({e})");
            return None;
        }
    };
    let mut address = String::new();
    BufReader::new(d.0.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", address.trim());
    Some(d)
}

struct Device;

#[zbus::interface(name = "test.Device")]
impl Device {
    #[zbus(property)]
    fn icon(&self) -> String {
        "input-keyboard".into()
    }
}

struct Agent;

#[zbus::interface(name = "test.Agent")]
impl Agent {
    /// Like btd's pairing agent: asks the service that called it something
    /// before it answers.
    async fn ask(&self, #[zbus(connection)] bus: &zbus::Connection, service: String) -> String {
        get_prop_async(bus, &service, DEVICE, "test.Device", "Icon")
            .await
            .unwrap_or_default()
    }
}

#[test]
fn services_on_a_bus() {
    let Some(_daemon) = daemon() else { return };

    let service = SystemBus::new(|b| {
        b.serve("/", zbus::fdo::ObjectManager)?;
        b.serve(DEVICE, Device)
    })
    .wait();
    let service_name = service.unique_name().unwrap().to_string();

    // The agent's connection is made by a thread that then ends: its
    // methods are answered all the same.
    let agent = std::thread::spawn(|| SystemBus::new(|b| b.serve(AGENT, Agent)).wait())
        .join()
        .unwrap();
    let agent_name = agent.unique_name().unwrap().to_string();

    // On a thread of its own, so a deadlock fails the test.
    let (tx, rx) = mpsc::channel();
    let caller = service.clone();
    let asked = service_name.clone();
    std::thread::spawn(move || {
        let r = caller.call_method(
            Some(agent_name.as_str()),
            AGENT,
            Some("test.Agent"),
            "Ask",
            &(asked,),
        );
        let _ = tx.send(r.and_then(|r| r.body().deserialize::<String>()));
    });
    let answer = rx.recv_timeout(Duration::from_secs(10)).expect("no answer");
    assert_eq!(answer.unwrap(), "input-keyboard");

    let icon: Option<String> = get_prop(&agent, &service_name, DEVICE, "test.Device", "Icon");
    assert_eq!(icon.as_deref(), Some("input-keyboard"));
    assert_eq!(name_owner(&agent, "test.Nobody").unwrap(), None);

    // A follower sees the service come, an object come and go, and the
    // service leave.
    let bus: &'static SystemBus = Box::leak(Box::new(SystemBus::new(|_| Ok(()))));
    let (tx, changes) = mpsc::channel();
    let follower = Follower::start(bus, "test.Service", "/", move || {
        let _ = tx.send(());
    });
    let until = |what: &str, ok: &dyn Fn() -> bool| {
        while !ok() {
            changes
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| panic!("never: {what}"));
        }
    };
    let has = |path: &str| {
        follower
            .objects()
            .is_some_and(|o| o.keys().any(|p| p.as_str() == path))
    };
    zbus::block_on(service.inner().request_name("test.Service")).unwrap();
    until("the service's objects", &|| has(DEVICE));
    service.serve("/test/other", Device).unwrap();
    until("an object added", &|| has("/test/other"));
    zbus::block_on(
        service
            .inner()
            .object_server()
            .remove::<Device, _>("/test/other"),
    )
    .unwrap();
    until("an object removed", &|| !has("/test/other") && has(DEVICE));
    zbus::block_on(service.inner().release_name("test.Service")).unwrap();
    until("the service gone", &|| follower.objects().is_none());
}
