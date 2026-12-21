//! The clock and the date, in the time zone chosen, and the notification
//! list, whose times are told from them.

use super::*;

/// Local time, in the zone chosen (decision 0035).
pub(super) fn local_time(t: i64) -> libc::tm {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&(t as libc::time_t), &mut tm) };
    tm
}

pub(super) fn unix_now() -> i64 {
    unsafe { libc::time(std::ptr::null_mut()) }
}

/// "14:05" today, "29 Nov 14:05" before.
pub(super) fn notification_time(at: i64, today: &libc::tm) -> String {
    let t = local_time(at);
    let hm = format!("{:02}:{:02}", t.tm_hour, t.tm_min);
    if (t.tm_year, t.tm_yday) == (today.tm_year, today.tm_yday) {
        hm
    } else {
        tr!(
            "day, short month, time" => "{0} {1} {2}",
            t.tm_mday,
            short_month(t.tm_mon),
            hm
        )
    }
}

/// January (0) to December, short: "Jan".
pub(super) fn short_month(m: i32) -> String {
    match m.rem_euclid(12) {
        0 => tr!("Month, short" => "Jan"),
        1 => tr!("Month, short" => "Feb"),
        2 => tr!("Month, short" => "Mar"),
        3 => tr!("Month, short" => "Apr"),
        4 => tr!("Month, short" => "May"),
        5 => tr!("Month, short" => "Jun"),
        6 => tr!("Month, short" => "Jul"),
        7 => tr!("Month, short" => "Aug"),
        8 => tr!("Month, short" => "Sep"),
        9 => tr!("Month, short" => "Oct"),
        10 => tr!("Month, short" => "Nov"),
        _ => tr!("Month, short" => "Dec"),
    }
}

/// January (0) to December.
pub(super) fn month(m: i32) -> String {
    match m.rem_euclid(12) {
        0 => tr!("Month" => "January"),
        1 => tr!("Month" => "February"),
        2 => tr!("Month" => "March"),
        3 => tr!("Month" => "April"),
        4 => tr!("Month" => "May"),
        5 => tr!("Month" => "June"),
        6 => tr!("Month" => "July"),
        7 => tr!("Month" => "August"),
        8 => tr!("Month" => "September"),
        9 => tr!("Month" => "October"),
        10 => tr!("Month" => "November"),
        _ => tr!("Month" => "December"),
    }
}

/// Sunday (0) to Saturday.
pub(super) fn weekday(d: i32) -> String {
    match d.rem_euclid(7) {
        0 => tr!("Weekday" => "Sunday"),
        1 => tr!("Weekday" => "Monday"),
        2 => tr!("Weekday" => "Tuesday"),
        3 => tr!("Weekday" => "Wednesday"),
        4 => tr!("Weekday" => "Thursday"),
        5 => tr!("Weekday" => "Friday"),
        _ => tr!("Weekday" => "Saturday"),
    }
}

impl Shell {
    /// The clock and date, and the notifications list (its times are
    /// relative to today).
    pub(super) fn sync_clock(&mut self, ui: &AppWindow) {
        let now = unix_now();
        let tm = local_time(now);
        ui.set_clock(format!("{:02}:{:02}", tm.tm_hour, tm.tm_min).into());
        ui.set_date(
            tr!(
                "weekday, day, month" => "{0} {1} {2}",
                weekday(tm.tm_wday),
                tm.tm_mday,
                month(tm.tm_mon)
            )
            .into(),
        );

        let unread = self.unread_notifications();
        ui.set_unread_notifications(match unread {
            0 => "".into(),
            1..=9 => unread.to_string().into(),
            _ => "9+".into(),
        });
        let key = (self.notifications_version, now / 60);
        if self.notifications_shown != Some(key) {
            self.notifications_shown = Some(key);
            let rows: Vec<NotificationRow> = self
                .notifications
                .iter()
                .map(|x| NotificationRow {
                    text: x.text.as_str().into(),
                    time: notification_time(x.at, &tm).into(),
                    tone: x.tone,
                    unread: !x.read,
                    has_icon: x.icon.is_some(),
                    icon: x.icon.clone().unwrap_or_default(),
                })
                .collect();
            update_model(&self.m_notifications, rows);
        }
    }
}
