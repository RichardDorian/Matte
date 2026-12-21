//! The statistics page of a connected VPN, read every two seconds while
//! it is on screen.

use super::*;

/// How often the statistics on screen are read.
const STATS_EVERY: Duration = Duration::from_secs(2);

/// The statistics on screen, and the reading before, for the speed.
#[derive(Default)]
pub(super) struct Readings {
    last: Option<(VpnStats, Instant)>,
    /// Bytes per second, received and sent.
    speed: Option<(f64, f64)>,
    /// Asked and not answered yet.
    waiting: bool,
    /// Runs while they are on screen.
    timer: Option<slint::Timer>,
}

impl Readings {
    fn add(&mut self, s: VpnStats, now: Instant) {
        self.speed = self.last.as_ref().and_then(|(b, at)| {
            let t = now.duration_since(*at).as_secs_f64();
            // Counters that went back: the tunnel was made again.
            let received = s.received.checked_sub(b.received)?;
            let sent = s.sent.checked_sub(b.sent)?;
            (t > 0.1 && s.id == b.id).then(|| (received as f64 / t, sent as f64 / t))
        });
        self.last = Some((s, now));
    }
}

/// "1.2 GB".
fn bytes_label(n: u64) -> String {
    match n as f64 {
        b if b < 1e3 => format!("{n} B"),
        b if b < 1e6 => format!("{:.1} KB", b / 1e3),
        b if b < 1e9 => format!("{:.1} MB", b / 1e6),
        b => format!("{:.2} GB", b / 1e9),
    }
}

/// "24.5 Mbit/s", from bytes per second.
fn speed_label(bytes: f64) -> String {
    match bytes * 8.0 {
        b if b < 1e6 => format!("{:.0} kbit/s", b / 1e3),
        b => tr!("{} Mbit/s", format!("{:.1}", b / 1e6)),
    }
}

/// "2 h 05 min".
fn time_label(secs: u64) -> String {
    match (secs / 86_400, secs / 3600 % 24, secs / 60 % 60) {
        (0, 0, 0) => format!("{secs} s"),
        (0, 0, m) => tr!("{} min", m),
        (0, h, m) => tr!("{} h {} min", h, format!("{:02}", m)),
        (d, h, _) => format!("{d} d {h} h"),
    }
}

impl Settings {
    pub(super) fn vpn_stats_rows(&self, id: &str, rows: &mut Rows) {
        if self.vpn_state(id).0 != tr!("Connected") {
            rows.info(tr!("Not connected"), "").description =
                tr!("Statistics are counted while this VPN is connected.").into();
            return;
        }
        let r = &self.vpn.readings;
        let s = r.last.as_ref().map(|(s, _)| s).filter(|s| s.id == id);
        // The same rows before the first answer: focus doesn't jump.
        let value = |f: &dyn Fn(&VpnStats) -> String| s.map_or_else(|| "…".to_string(), f);
        let speed = |f: &dyn Fn((f64, f64)) -> f64| {
            let known = r.speed.filter(|_| s.is_some());
            known.map_or_else(|| "…".to_string(), |v| speed_label(f(v)))
        };
        rows.info(tr!("Connected for"), value(&|s| time_label(s.connected_secs)));
        let row = rows.info(tr!("Received"), value(&|s| bytes_label(s.received)));
        row.header = tr!("DATA").into();
        row.description = tr!("Since this connection began.").into();
        rows.info(tr!("Sent"), value(&|s| bytes_label(s.sent)));
        rows.info(tr!("Download"), speed(&|v| v.0)).header = tr!("SPEED NOW").into();
        rows.info(tr!("Upload"), speed(&|v| v.1));
        rows.info(tr!("Address"), value(&|s| s.server.clone())).header = tr!("SERVER").into();
        rows.info(
            tr!("Last handshake"),
            value(&|s| tr!("{} ago", time_label(s.handshake_secs))),
        )
        .description = tr!("New keys every 2 to 3 minutes.").into();
    }

    /// Read the statistics while they are on screen, and only then.
    pub(crate) fn vpn_stats_check(&mut self) {
        let want = matches!(self.vpn_page(), Some(VpnPage::Stats(_))) && !matte_app::headless();
        if want == self.vpn.readings.timer.is_some() {
            return;
        }
        if !want {
            self.vpn.readings = Readings::default();
            return;
        }
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::Repeated, STATS_EVERY, || {
            with(|s| s.vpn_ask_stats())
        });
        self.vpn.readings.timer = Some(timer);
        self.vpn_ask_stats();
    }

    fn vpn_ask_stats(&mut self) {
        if std::mem::replace(&mut self.vpn.readings.waiting, true) {
            return;
        }
        services::request(
            "netd",
            NetRequest::VpnStats,
            |r: Result<NetResponse, String>| {
                let now = Instant::now();
                later(move |s| {
                    let readings = &mut s.vpn.readings;
                    readings.waiting = false;
                    // Closed meanwhile.
                    if readings.timer.is_none() {
                        return;
                    }
                    match r {
                        Ok(NetResponse::VpnStats(v)) => readings.add(v, now),
                        // Not connected: the page says so from the status.
                        _ => (readings.last, readings.speed) = (None, None),
                    }
                });
            },
        );
    }

    /// Made-up statistics, for screenshots.
    pub(crate) fn vpn_demo_stats(&mut self) {
        let s = |received, sent| VpnStats {
            id: "00000001".into(),
            connected_secs: 7_530,
            handshake_secs: 74,
            received,
            sent,
            server: "203.0.113.7:51820".into(),
        };
        let now = Instant::now();
        let r = &mut self.vpn.readings;
        r.add(s(4_812_000_000, 96_400_000), now);
        r.add(s(4_818_125_000, 96_430_000), now + STATS_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_is_between_two_readings_of_one_tunnel() {
        let s = |received, sent| VpnStats {
            id: "a".into(),
            received,
            sent,
            ..Default::default()
        };
        let t = Instant::now();
        let mut r = Readings::default();
        r.add(s(1000, 10), t);
        assert_eq!(r.speed, None);
        r.add(s(5000, 30), t + Duration::from_secs(2));
        assert_eq!(r.speed, Some((2000.0, 10.0)));
        r.add(s(100, 1), t + Duration::from_secs(4));
        assert_eq!(r.speed, None, "the tunnel was made again");
    }

    #[test]
    fn statistics_in_words() {
        assert_eq!(bytes_label(999), "999 B");
        assert_eq!(bytes_label(1_500), "1.5 KB");
        assert_eq!(bytes_label(4_818_125_000), "4.82 GB");
        assert_eq!(speed_label(3_062_500.0), "24.5 Mbit/s");
        assert_eq!(speed_label(1_000.0), "8 kbit/s");
        assert_eq!(time_label(59), "59 s");
        assert_eq!(time_label(7_530), "2 h 05 min");
        assert_eq!(time_label(90_000), "1 d 1 h");
    }
}
