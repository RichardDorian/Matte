//! Toasts: shown for a moment, and kept in the notification history
//! when the viewer may have missed them.

use super::*;

/// How many notifications the history keeps.
const NOTIFICATIONS_KEPT: usize = 50;

impl Shell {
    /// Show a toast and keep it in the notification history: failures,
    /// and what happened while the viewer may not have been watching.
    pub fn toast(&mut self, text: impl Into<String>, tone: i32) {
        self.toast_with(text.into(), tone, None);
    }

    /// `toast`, with the icon of the app that sent it.
    pub(super) fn toast_with(&mut self, text: String, tone: i32, icon: Option<slint::Image>) {
        self.notifications.push_front(Notification {
            text: text.clone(),
            tone,
            at: unix_now(),
            read: false,
            icon: icon.clone(),
        });
        self.notifications.truncate(NOTIFICATIONS_KEPT);
        self.notifications_version += 1;
        self.flash_with(text, tone, icon);
    }

    /// Show a toast only, not kept in the history: routine news the
    /// screen already reflects (connected, plugged in, sound moved) and
    /// answers to the key just pressed.
    pub fn flash(&mut self, text: impl Into<String>, tone: i32) {
        self.flash_with(text.into(), tone, None);
    }

    /// `flash`, with the icon of the app that sent it.
    fn flash_with(&mut self, text: String, tone: i32, icon: Option<slint::Image>) {
        self.toast = Some((text, tone, Instant::now() + Duration::from_secs(4)));
        self.toast_icon = icon;
    }

    /// A toast app `id` sent (kept in the history if `history`), beside its
    /// icon if it has one.
    pub fn app_toast(&mut self, id: &str, text: String, tone: i32, history: bool) {
        let icon = self.apps.icons.get(id).cloned();
        if history {
            self.toast_with(text, tone, icon)
        } else {
            self.flash_with(text, tone, icon)
        }
    }

    pub(super) fn unread_notifications(&self) -> usize {
        self.notifications.iter().filter(|n| !n.read).count()
    }
}
