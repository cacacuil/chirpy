//! The tray item and the unread count on the Dock, launcher or taskbar.
//!
//! The tray item (a StatusNotifierItem on Linux, the notification area on
//! Windows, the menu bar on macOS) brings the window forward, locks it when
//! a password is set, and quits. Its icon and the Dock or launcher badge
//! count unread chats across every number, leaving out archived, muted and
//! locked ones ([`chirpy_core::store::Store::badge_count`]).

use fastframe_tray::{Config, Event, MenuItem, Tray};
use gpui::{Context, Window};

use chirpy_core::app_icon;
use chirpy_core::i18n::{self, Locale};

use crate::shell::Shell;
use crate::widgets::translated;

const SHOW: &str = "show";
const LOCK: &str = "lock";
const QUIT: &str = "quit";

/// What the window shows outside itself.
pub(crate) struct Presence {
    tray: Option<Tray>,
    badge: fastframe_dock::Badge,
    /// The count the icon and badge last showed.
    count: Option<u32>,
}

impl Presence {
    /// Makes the tray item, which wakes the window with `wake` when used.
    pub(crate) fn new(
        locale: Locale,
        lockable: bool,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let config = Config {
            id: "chirpy",
            title: "Chirpy".into(),
            icon: app_icon::app_icon_rgba,
            template_icon: Some(app_icon::tray_template_rgba),
            // The icon carries the unread count, which a panel drawing the
            // installed icon by name would hide.
            themed_icon: false,
            menu: vec![
                MenuItem::action(SHOW, translated(locale, "Show Chirpy").to_string()),
                MenuItem::action(LOCK, translated(locale, "Lock Chirpy").to_string())
                    .visible(lockable),
                MenuItem::Separator,
                MenuItem::action(QUIT, translated(locale, "Quit").to_string()),
            ],
        };
        Self {
            tray: Tray::spawn(config, wake),
            badge: fastframe_dock::Badge::new(ff_desktop::desktop_entry("chirpy")),
            count: None,
        }
    }

    /// Ties the tray item to the window, where the platform needs it.
    pub(crate) fn attach(&mut self) {
        if let Some(tray) = &mut self.tray {
            tray.attach();
        }
    }
}

impl Shell {
    /// Shows the unread count on the tray icon and the badge, and answers
    /// what was chosen in the tray menu.
    pub(crate) fn follow_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.store().badge_count(chirpy_core::util::now()) as u32;
        let locale = self.locale;
        let lockable = self.prefs.app_lock.is_some();
        let presence = &mut self.outside;
        if presence.count != Some(count) {
            presence.count = Some(count);
            presence.badge.set(count);
            if let Some(tray) = &mut presence.tray {
                let (icon, template) = app_icon::tray_icons(count);
                tray.set_icon(icon, Some(template));
                tray.set_tooltip(tooltip(locale, count));
            }
        }
        let events = match &mut presence.tray {
            Some(tray) => {
                tray.set_visible(LOCK, lockable);
                tray.events()
            }
            None => Vec::new(),
        };
        for event in events {
            match event {
                Event::Toggle | Event::Show | Event::Menu(SHOW) => window.activate_window(),
                Event::Menu(LOCK) => self.lock_now(window, cx),
                Event::Menu(QUIT) => cx.quit(),
                _ => {}
            }
        }
    }
}

/// The tray's tooltip: the app, and how many chats are unread.
fn tooltip(locale: Locale, count: u32) -> String {
    if count == 0 {
        return "Chirpy".to_owned();
    }
    let unread = i18n::fill(
        &translated(locale, "{count} unread chats"),
        &[("count", &count.to_string())],
    );
    format!("Chirpy\n{unread}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tooltip_counts_unread_chats() {
        assert_eq!(tooltip(Locale::English, 0), "Chirpy");
        assert_eq!(tooltip(Locale::English, 3), "Chirpy\n3 unread chats");
    }
}
