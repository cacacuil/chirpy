//! What the window remembers between runs: the sidebar's width, the
//! palette and how it behaves across numbers. Kept apart from the egui
//! window's settings, which go with it. Per-number choices (label, colour,
//! notifications, read receipts) live in the account roster instead.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use chirpy_core::model::NotificationSound;
use chirpy_core::wallpaper::WallpaperColor;

use crate::theme::Appearance;
use crate::themes::{Colors, CustomTheme};

/// What a new message in a number not on screen does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnNewMessage {
    /// Notify, and leave the window where it is.
    #[default]
    NotifyOnly,
    /// Notify, and show that number's chats.
    SwitchToNumber,
}

/// The window's remembered choices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// The sidebar is the narrow rail.
    pub sidebar_collapsed: bool,
    /// The palette.
    pub appearance: Appearance,
    /// The filename of the selected custom palette (the themes folder's, a
    /// shared preset, or Omarchy's); `None` uses `appearance`. Named as in
    /// the egui window's settings.
    pub custom_theme: Option<String>,
    /// The selected palette's colours as last read, so the first frame after
    /// a restart is right before the folder is scanned, and a file that
    /// goes missing keeps its look.
    #[serde(
        deserialize_with = "ff_theme::read_cached_theme",
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_theme_cache: Option<CustomTheme>,
    /// The desktop's (Omarchy's) palette as last read, drawn while
    /// `appearance` is System and the desktop is followed.
    #[serde(
        deserialize_with = "ff_theme::read_cached_theme",
        skip_serializing_if = "Option::is_none"
    )]
    pub system_theme_cache: Option<CustomTheme>,
    /// What a new message in another number does.
    pub on_new_message: OnNewMessage,
    /// A reply always goes out from the number that owns the chat; off, the
    /// composer offers another number, named on the send button.
    pub lock_replies: bool,
    /// The info panel's width in points, as last dragged.
    pub info_width: f32,
    /// Notifications show who wrote and what; off, only that a message came.
    pub notification_content: bool,
    /// The app lock's password verifier (`chirpy_core::app_lock`); `None`
    /// leaves the lock off. Never the password.
    pub app_lock: Option<String>,
    /// The verifier of the code that opens locked chats; `None` until one
    /// is set. Never the code.
    pub chat_lock: Option<String>,
    /// Group calls, an experiment: off, a group has no call button and its
    /// calls ring on the phone only.
    pub group_calls: bool,
    /// Asks GitHub once a day for a newer release. Off until the person
    /// turns it on; nothing is sent while it is off.
    pub check_for_updates: bool,
    /// Where downloads go, for every number; `None` is each number's media
    /// cache.
    pub download_folder: Option<PathBuf>,
    /// The proxy for WhatsApp, media and updates, for every number; empty
    /// follows `ALL_PROXY` or `HTTPS_PROXY`.
    pub proxy: String,
    /// The emoji last picked, newest first: the picker's Recent tab and the
    /// first `:` completions. Not a setting; the window keeps it.
    pub recent_emoji: Vec<String>,
    /// The sound of a new message's notification. `System` leaves it to the
    /// desktop, as the window always did.
    pub message_sound: NotificationSound,
    /// The sound for a mention of us or a reply to us in a group.
    pub mention_sound: NotificationSound,
    /// The GIPHY key pasted into the GIF tab; empty uses the build's, if any.
    pub giphy_key: String,
    /// The doodles over the wallpaper's colour.
    pub show_wallpaper: bool,
    /// The wallpaper colour in the light palette.
    pub wallpaper_color: WallpaperColor,
    /// The wallpaper colour in the dark palette.
    pub dark_wallpaper_color: WallpaperColor,
    /// Each number's wallpaper image (our copy of it), by account id. An
    /// image replaces the colour and the doodles in that number's chats.
    pub wallpaper_images: BTreeMap<String, PathBuf>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            sidebar_collapsed: false,
            appearance: Appearance::default(),
            custom_theme: None,
            custom_theme_cache: None,
            system_theme_cache: None,
            on_new_message: OnNewMessage::default(),
            lock_replies: true,
            info_width: f32::from(crate::theme::size::INFO),
            notification_content: true,
            app_lock: None,
            chat_lock: None,
            group_calls: false,
            check_for_updates: false,
            download_folder: None,
            proxy: String::new(),
            recent_emoji: Vec::new(),
            giphy_key: String::new(),
            show_wallpaper: true,
            wallpaper_color: WallpaperColor::Theme,
            dark_wallpaper_color: WallpaperColor::Theme,
            wallpaper_images: BTreeMap::new(),
            message_sound: NotificationSound::System,
            mention_sound: NotificationSound::System,
        }
    }
}

/// How many recent emoji are kept.
const RECENT_EMOJI: usize = 36;

impl Prefs {
    /// The custom palette in use, from its cache: the selected file's, else
    /// the desktop's while the appearance follows the system.
    pub fn cached_palette(&self) -> Option<Colors> {
        let theme = if self.custom_theme.is_some() {
            self.custom_theme_cache.as_ref()
        } else if self.appearance == Appearance::System {
            self.system_theme_cache.as_ref()
        } else {
            None
        };
        theme.map(|theme| theme.palette)
    }

    /// Puts `emoji` first among the recent ones.
    pub fn remember_emoji(&mut self, emoji: &str) {
        self.recent_emoji.retain(|known| known != emoji);
        self.recent_emoji.insert(0, emoji.to_owned());
        self.recent_emoji.truncate(RECENT_EMOJI);
    }

    /// Where the preferences live under the configuration folder.
    pub fn file(config: &Path) -> PathBuf {
        config.join("window.json")
    }

    /// Reads the preferences; a missing or unreadable file gives defaults,
    /// since nothing in it is worth refusing to start over.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Writes the preferences, replacing the file whole.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        chirpy_core::platform::fs::write_atomic(path, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_survive_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let path = Prefs::file(folder.path());
        assert_eq!(Prefs::load(&path), Prefs::default());
        let prefs = Prefs {
            sidebar_collapsed: true,
            appearance: Appearance::Light,
            custom_theme: Some("Nord.json".into()),
            custom_theme_cache: ff_theme::presets::themes::<Colors>()
                .find(|theme| theme.filename == "Nord.json"),
            system_theme_cache: None,
            on_new_message: OnNewMessage::SwitchToNumber,
            lock_replies: false,
            info_width: 400.,
            notification_content: false,
            app_lock: Some("pbkdf2-sha256$1$00$00".into()),
            chat_lock: Some("pbkdf2-sha256$1$01$01".into()),
            group_calls: true,
            check_for_updates: true,
            download_folder: Some("/downloads".into()),
            proxy: "socks5h://127.0.0.1:9050".into(),
            recent_emoji: vec!["🚀".into()],
            giphy_key: "abc".into(),
            message_sound: NotificationSound::Custom("/sounds/ding.wav".into()),
            mention_sound: NotificationSound::None,
            show_wallpaper: false,
            wallpaper_color: WallpaperColor::Cruise,
            dark_wallpaper_color: WallpaperColor::Nordic,
            wallpaper_images: BTreeMap::from([("1".to_owned(), "/state/wallpaper.png".into())]),
        };
        prefs.save(&path).unwrap();
        assert_eq!(Prefs::load(&path), prefs);
    }

    #[test]
    fn the_selected_palette_wins_then_the_desktops_while_following_the_system() {
        let nord = ff_theme::presets::themes::<Colors>()
            .find(|theme| theme.filename == "Nord.json")
            .unwrap();
        let mut prefs = Prefs {
            custom_theme_cache: Some(nord.clone()),
            system_theme_cache: Some(nord.clone()),
            ..Prefs::default()
        };
        // Following the system with the desktop's palette cached.
        assert_eq!(prefs.cached_palette(), Some(nord.palette));
        // An explicit light or dark choice leaves the desktop's alone.
        prefs.appearance = Appearance::Dark;
        assert_eq!(prefs.cached_palette(), None);
        // A chosen file uses its own cache.
        prefs.custom_theme = Some("Nord.json".into());
        assert_eq!(prefs.cached_palette(), Some(nord.palette));
    }

    #[test]
    fn a_damaged_cached_palette_is_dropped_and_the_rest_loads() {
        let folder = tempfile::tempdir().unwrap();
        let path = Prefs::file(folder.path());
        std::fs::write(
            &path,
            r#"{"sidebar_collapsed": true, "custom_theme": "X.json", "custom_theme_cache": {"nope": 1}}"#,
        )
        .unwrap();
        let prefs = Prefs::load(&path);
        assert!(prefs.sidebar_collapsed);
        assert_eq!(prefs.custom_theme.as_deref(), Some("X.json"));
        assert!(prefs.custom_theme_cache.is_none());
    }

    #[test]
    fn recent_emoji_are_newest_first_and_bounded() {
        let mut prefs = Prefs::default();
        for n in 0..50 {
            prefs.remember_emoji(&format!("e{n}"));
        }
        prefs.remember_emoji("e40");
        assert_eq!(prefs.recent_emoji.len(), RECENT_EMOJI);
        assert_eq!(prefs.recent_emoji[0], "e40");
        assert_eq!(prefs.recent_emoji.iter().filter(|e| *e == "e40").count(), 1);
    }

    #[test]
    fn a_damaged_file_gives_defaults() {
        let folder = tempfile::tempdir().unwrap();
        let path = Prefs::file(folder.path());
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Prefs::load(&path), Prefs::default());
        std::fs::write(&path, r#"{"sidebar_collapsed": true}"#).unwrap();
        let older = Prefs::load(&path);
        assert!(older.sidebar_collapsed);
        // A file from before the behaviour settings keeps replies locked.
        assert!(older.lock_replies);
        assert_eq!(older.on_new_message, OnNewMessage::NotifyOnly);
        // Nothing is asked of GitHub until the person turns the check on.
        assert!(!older.check_for_updates);
    }
}
