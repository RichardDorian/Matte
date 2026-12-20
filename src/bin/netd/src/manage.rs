//! One managed link: DHCP while it is up, DNS, its status.

use super::*;

/// Where the DNS servers go: a folder of its own, so sandboxed apps with
/// the network permission get it (read-only) and nothing else of /run
/// (decision 0037). /etc/resolv.conf links here, on the host and in every
/// app's payload.
pub const RESOLV: &str = "/run/dns/resolv.conf";

pub(super) fn write_resolv(text: &str) {
    let tmp = "/run/dns/resolv.conf.tmp";
    if std::fs::create_dir_all("/run/dns")
        .and_then(|_| std::fs::write(tmp, text))
        .and_then(|_| std::fs::rename(tmp, RESOLV))
        .is_err()
    {
        log::warn!("cannot write {RESOLV}");
    }
}

pub(super) fn iface_status(
    name: &str,
    kind: LinkKind,
    state: LinkState,
    lease: Option<&dhcp::Lease>,
) -> Interface {
    let mac = mac_of(name);
    Interface {
        name: name.into(),
        kind,
        mac: mac
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(":"),
        state,
        ipv4: lease.map(|l| Ipv4Config {
            address: l.address.to_string(),
            prefix_len: l.prefix_len(),
            gateway: l.router.map(|r| r.to_string()),
            dns: l.dns.iter().map(|d| d.to_string()).collect(),
            lease_secs: l.lease_secs,
        }),
        // Filled in by State::set_iface.
        ipv6_dns: Vec::new(),
        manual_dns: Vec::new(),
    }
}

/// How long a Wi-Fi link may lose its association and keep its address.
/// Roaming to another access point of the same network, or an access point
/// dropping the box and iwd joining again (band steering), takes well under
/// a second; iwd finding the network again after losing it, a few seconds.
/// Keeping the address meanwhile keeps connections (a stream) alive: the
/// network is the same one (iwd changing networks drops it, `Rejoin`).
pub(super) const WIFI_HOLD: Duration = Duration::from_secs(10);

/// What a Wi-Fi link that just lost its association does with its lease.
pub(super) fn holds_lease(kind: LinkKind, has_lease: bool) -> bool {
    kind == LinkKind::Wifi && has_lease
}

/// Whether a `Rejoin` (iwd changed networks) leaves the lease alone: one
/// granted after the link last went down, within 3 s, is already the new
/// network's (Wi-Fi polls iwd every second). A lease from before (held
/// through the drop, `WIFI_HOLD`) is the old network's.
pub(super) fn rejoin_keeps(last_down: Option<Instant>, lease_got: Option<Instant>) -> bool {
    last_down.is_some_and(|d| {
        d.elapsed() < Duration::from_secs(3) && lease_got.is_none_or(|got| got > d)
    })
}

/// One managed link: DHCP while it is up (cable in, or Wi-Fi associated),
/// nothing while it's down (Wi-Fi: once `WIFI_HOLD` has passed), until it
/// goes away. Fed by the kernel's link
/// events (links.rs) and, for Wi-Fi, by iwd changing networks.
pub(super) struct Link<'a> {
    pub(super) name: String,
    pub(super) kind: LinkKind,
    pub(super) mac: [u8; 6],
    pub(super) ctl: Ctl,
    pub(super) shared: &'a Shared,
    /// IFF_LOWER_UP: carrier, or Wi-Fi associated.
    pub(super) up: bool,
    /// The lease and when it was granted.
    pub(super) lease: Option<(dhcp::Lease, Instant)>,
    /// When the link last went down.
    pub(super) last_down: Option<Instant>,
    /// When to act next (start DHCP, renew, rebind, give up the lease).
    pub(super) next: Instant,
    /// The lease was held while Wi-Fi was down: ask its server to confirm
    /// it at the next step.
    pub(super) confirm: bool,
}

/// What a link event asks of the thread.
pub(super) enum After {
    Continue,
    /// What was underway (a DHCP exchange) is out of date.
    Restart,
    Exit,
}

impl Link<'_> {
    fn metric(&self) -> u16 {
        route_metric(self.kind)
    }

    fn set(&self, state: LinkState) {
        let lease = self.lease.as_ref().map(|(l, _)| l);
        self.shared
            .lock()
            .unwrap()
            .set_iface(iface_status(&self.name, self.kind, state, lease));
    }

    fn drop_lease(&mut self, why: &str) {
        if let Some((l, _)) = self.lease.take() {
            log::info!("{}: {why}, address {} removed", self.name, l.address);
            if let Some(gw) = l.router {
                self.ctl.del_default_route(&self.name, gw, self.metric());
            }
            let _ = self
                .ctl
                .set_addr(&self.name, Ipv4Addr::UNSPECIFIED, Ipv4Addr::UNSPECIFIED);
            let mut st = self.shared.lock().unwrap();
            st.set_dns(&self.name, self.kind, None);
            st.set_ntp(&self.name, self.kind, vec![]);
        }
    }

    /// Configure the interface for `new`, changing only what differs from
    /// the lease it replaces (address and netmask, route, DNS servers).
    fn apply(&mut self, new: dhcp::Lease) {
        let old = self.lease.take().map(|(l, _)| l);
        let metric = self.metric();
        let addr_changed = old
            .as_ref()
            .is_none_or(|o| o.address != new.address || o.netmask != new.netmask);
        let route_changed = addr_changed || old.as_ref().is_some_and(|o| o.router != new.router);
        if let Some(o) = &old {
            if route_changed {
                if let Some(gw) = o.router {
                    self.ctl.del_default_route(&self.name, gw, metric);
                }
            }
            if addr_changed {
                let _ = self
                    .ctl
                    .set_addr(&self.name, Ipv4Addr::UNSPECIFIED, Ipv4Addr::UNSPECIFIED);
            }
        }
        if addr_changed {
            if let Err(e) = self.ctl.set_addr(&self.name, new.address, new.netmask) {
                log::error!("{}: cannot set address: {e}", self.name);
            }
        }
        if route_changed {
            if let Some(gw) = new.router {
                if let Err(e) = self.ctl.add_default_route(&self.name, gw, metric) {
                    log::error!("{}: cannot add route: {e}", self.name);
                }
            }
        }
        if old.as_ref().is_none_or(|o| o.dns != new.dns) {
            self.shared
                .lock()
                .unwrap()
                .set_dns(&self.name, self.kind, Some(new.dns.clone()));
        }
        if old.as_ref().is_none_or(|o| o.ntp != new.ntp) {
            self.shared
                .lock()
                .unwrap()
                .set_ntp(&self.name, self.kind, new.ntp.clone());
        }
        if old.as_ref().is_none_or(|o| !o.same_config(&new)) {
            log::info!(
                "{}: {}/{} via {} (lease {} s from {})",
                self.name,
                new.address,
                new.prefix_len(),
                new.router
                    .map(|r| r.to_string())
                    .unwrap_or_else(|| "-".into()),
                new.lease_secs,
                new.server
            );
        } else {
            log::debug!("{}: lease renewed ({} s)", self.name, new.lease_secs);
        }
        self.next = Instant::now() + new.t1();
        self.lease = Some((new, Instant::now()));
        self.set(LinkState::Connected);
    }

    fn on(&mut self, ev: links::Event) -> After {
        match ev {
            links::Event::Gone => After::Exit,
            links::Event::Rejoin => {
                if rejoin_keeps(self.last_down, self.lease.as_ref().map(|(_, got)| *got)) {
                    return After::Continue;
                }
                if self.lease.is_some() {
                    self.drop_lease("joined another network");
                }
                self.confirm = false;
                ra::rejoined(self.shared, &self.name);
                self.next = Instant::now();
                self.set(if self.up {
                    LinkState::Configuring
                } else {
                    LinkState::NoCarrier
                });
                After::Restart
            }
            links::Event::Flags(f) => {
                // Ethernet is ours to bring up; Wi-Fi's iwd's (it powers
                // the radio off by taking the interface down).
                if self.kind == LinkKind::Ethernet && f & links::IFF_UP == 0 {
                    log::info!("{}: was down, bringing it up", self.name);
                    if let Err(e) = self.ctl.set_up(&self.name) {
                        log::error!("{}: cannot bring up: {e}", self.name);
                    }
                }
                let up = f & links::IFF_LOWER_UP != 0;
                if up == self.up {
                    return After::Continue;
                }
                self.up = up;
                if up {
                    self.next = Instant::now();
                    if self.lease.is_some() {
                        // Held through a Wi-Fi drop: still Connected.
                        log::info!("{}: link back, address kept", self.name);
                        self.confirm = true;
                    } else {
                        self.set(LinkState::Configuring);
                    }
                } else {
                    self.last_down = Some(Instant::now());
                    self.confirm = false;
                    if holds_lease(self.kind, self.lease.is_some()) {
                        log::info!(
                            "{}: link down, address kept for {} s",
                            self.name,
                            WIFI_HOLD.as_secs()
                        );
                    } else {
                        self.drop_lease("link down");
                        self.set(LinkState::NoCarrier);
                    }
                }
                After::Restart
            }
        }
    }

    /// Events that came while DHCP ran: whether its result still stands.
    fn drain(&mut self, rx: &Receiver<links::Event>) -> After {
        let mut after = After::Continue;
        loop {
            match rx.try_recv() {
                Ok(ev) => match self.on(ev) {
                    After::Exit => return After::Exit,
                    After::Restart => after = After::Restart,
                    After::Continue => {}
                },
                Err(TryRecvError::Empty) => return after,
                Err(TryRecvError::Disconnected) => return After::Exit,
            }
        }
    }

    /// The DHCP step that is due.
    fn act(&mut self, rx: &Receiver<links::Event>) -> After {
        let Some((lease, got)) = self.lease.clone() else {
            self.set(LinkState::Configuring);
            let r = acquire(&self.name, self.mac);
            let after = self.drain(rx);
            if !matches!(after, After::Continue) {
                return after;
            }
            match r {
                Ok(l) => self.apply(l),
                Err(e) => {
                    log::warn!("{}: {e}", self.name);
                    self.set(LinkState::Failed);
                    self.next = Instant::now() + Duration::from_secs(10);
                }
            }
            return After::Continue;
        };
        if std::mem::take(&mut self.confirm) {
            return self.confirm_lease(rx, &lease, got);
        }
        let phase = lease.phase(got.elapsed());
        match phase {
            dhcp::Phase::Bound => self.next = got + lease.t1(),
            dhcp::Phase::Expired => {
                self.drop_lease("lease expired");
                self.next = Instant::now();
            }
            dhcp::Phase::Renewing | dhcp::Phase::Rebinding => {
                let r = renew(&self.name, self.mac, &lease, phase);
                let after = self.drain(rx);
                if !matches!(after, After::Continue) {
                    return after;
                }
                match r {
                    Renewal::Extended(l) => self.apply(l),
                    Renewal::Refused => {
                        self.drop_lease("the DHCP server refused to extend the lease");
                        self.next = Instant::now();
                    }
                    Renewal::NoAnswer => {
                        // Keep the address until the lease really expires.
                        let wait = lease.retry_in(got.elapsed());
                        log::warn!(
                            "{}: no answer {} the lease; next try in {} s",
                            self.name,
                            if phase == dhcp::Phase::Renewing {
                                "renewing"
                            } else {
                                "rebinding"
                            },
                            wait.as_secs()
                        );
                        self.next = Instant::now() + wait;
                    }
                }
            }
        }
        After::Continue
    }

    /// Back on the network after a Wi-Fi drop with the lease held: a
    /// REQUEST to its server (RFC 2131 4.4.5) confirms the address is still
    /// ours. The address stays in use meanwhile; only a NAK takes it away.
    /// No answer keeps it, on the lease's own schedule.
    fn confirm_lease(
        &mut self,
        rx: &Receiver<links::Event>,
        lease: &dhcp::Lease,
        got: Instant,
    ) -> After {
        let r = renew(&self.name, self.mac, lease, dhcp::Phase::Renewing);
        let after = self.drain(rx);
        if !matches!(after, After::Continue) {
            return after;
        }
        match r {
            Renewal::Extended(l) => self.apply(l),
            Renewal::Refused => {
                self.drop_lease("the DHCP server refused the address after the link came back");
                self.set(LinkState::Configuring);
                self.next = Instant::now();
            }
            Renewal::NoAnswer => {
                log::debug!("{}: no answer confirming the lease; keeping it", self.name);
                self.next = Instant::now().max(got + lease.t1());
            }
        }
        After::Continue
    }

    /// Wi-Fi stayed down for `WIFI_HOLD`: the held address goes.
    fn hold_expired(&mut self) {
        self.drop_lease("link down");
        self.set(LinkState::NoCarrier);
    }

    /// When a link that is down must give up its held lease.
    fn hold_deadline(&self) -> Option<Instant> {
        self.lease.as_ref()?;
        self.last_down.map(|d| d + WIFI_HOLD)
    }
}

/// Manage one interface until it goes away (`flags`: its flags when it
/// was found).
pub fn manage_link(
    name: String,
    kind: LinkKind,
    flags: u32,
    rx: Receiver<links::Event>,
    shared: Shared,
) {
    let ctl = match Ctl::new() {
        Ok(c) => c,
        Err(e) => return log::error!("{name}: {e}"),
    };
    if flags & links::IFF_UP == 0 {
        if let Err(e) = ctl.set_up(&name) {
            log::error!("{name}: cannot bring up: {e}");
        }
    }
    let mut link = Link {
        mac: mac_of(&name),
        name,
        kind,
        ctl,
        shared: &shared,
        up: flags & links::IFF_LOWER_UP != 0,
        lease: None,
        last_down: None,
        next: Instant::now(),
        confirm: false,
    };
    link.set(if link.up {
        LinkState::Configuring
    } else {
        LinkState::NoCarrier
    });
    loop {
        let ev = if link.up {
            match rx.recv_timeout(link.next.saturating_duration_since(Instant::now())) {
                Ok(ev) => Some(ev),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else if let Some(deadline) = link.hold_deadline() {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(ev) => Some(ev),
                Err(RecvTimeoutError::Timeout) => {
                    link.hold_expired();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(ev) => Some(ev),
                Err(_) => break,
            }
        };
        let after = match ev {
            Some(ev) => link.on(ev),
            None => link.act(&rx),
        };
        if matches!(after, After::Exit) {
            break;
        }
    }
    // Gone: its address and route went with it, its DNS servers and
    // status must go too.
    link.drop_lease("gone");
    shared.lock().unwrap().remove_iface(&link.name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_wifi_holds_its_lease() {
        assert!(holds_lease(LinkKind::Wifi, true));
        assert!(!holds_lease(LinkKind::Wifi, false));
        assert!(!holds_lease(LinkKind::Ethernet, true));
    }

    #[test]
    fn rejoin_drops_a_lease_held_through_the_drop() {
        let got = Instant::now();
        let down = got + Duration::from_millis(5);
        std::thread::sleep(Duration::from_millis(10));
        // Held from before the drop: the old network's.
        assert!(!rejoin_keeps(Some(down), Some(got)));
        // Granted after the drop: the new network's.
        let fresh = Instant::now();
        assert!(rejoin_keeps(Some(down), Some(fresh)));
        // DHCP still running after a recent drop.
        assert!(rejoin_keeps(Some(down), None));
        // Never down: iwd switched networks under a link that stayed up.
        assert!(!rejoin_keeps(None, Some(got)));
    }
}
