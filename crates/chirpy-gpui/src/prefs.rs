//! What the window remembers between runs: the sidebar's width, the
//! palette, where the window was left and how it behaves across numbers.
//! Per-number choices (label, colour, notifications, read receipts) live in
//! the account roster instead.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use chirpy_core::i18n::Locale;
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
    /// The interface language; `None` follows the system's. Named as in the
    /// egui window's settings, and read from the same tags.
    pub interface_language: Option<Locale>,
    /// The interface zoom, 1.0 being the design's size (0.6 to 2.0, in
    /// steps of a tenth). Named as in the egui window's settings.
    pub zoom: f32,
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
    /// A new message leaves an archived chat archived, for a number whose
    /// phone has not said its own choice; off, it returns to the list.
    pub keep_chats_archived: bool,
    /// The phone is asked in the background for older messages of the open,
    /// pinned and most recent chats. Off until the person turns it on.
    pub history_prefetch: bool,
    /// Where downloads go, for every number; `None` is each number's media
    /// cache.
    pub download_folder: Option<PathBuf>,
    /// The proxy for WhatsApp, media and updates, for every number; empty
    /// follows `ALL_PROXY` or `HTTPS_PROXY`.
    pub proxy: String,
    /// The emoji last picked, newest first: the picker's Recent tab and the
    /// first `:` completions. Not a setting; the window keeps it.
    pub recent_emoji: Vec<String>,
    /// The skin tone the emoji picker draws people in, an index into
    /// `emoji_set::TONES` (0 is the default yellow). Not a setting either:
    /// the picker's hand chooses it.
    pub emoji_tone: u8,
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
    /// Other apps' music pauses while a voice message plays or records, or a
    /// call is up, and resumes afterwards (Linux and Windows).
    pub pause_other_media: bool,
    /// Where the window was when it last closed. Not a setting.
    pub window: Option<SavedWindow>,
}

/// The window's smallest size, in points.
pub const MIN_WIDTH: f32 = 720.;
pub const MIN_HEIGHT: f32 = 480.;

/// A rectangle in points, in the desktop's coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    /// GPUI's bounds as a plain rectangle.
    pub fn of(bounds: gpui::Bounds<gpui::Pixels>) -> Self {
        Self {
            x: bounds.origin.x.into(),
            y: bounds.origin.y.into(),
            width: bounds.size.width.into(),
            height: bounds.size.height.into(),
        }
    }

    fn to_bounds(self) -> gpui::Bounds<gpui::Pixels> {
        gpui::Bounds {
            origin: gpui::point(gpui::px(self.x), gpui::px(self.y)),
            size: gpui::size(gpui::px(self.width), gpui::px(self.height)),
        }
    }

    /// How much of `self` lies inside `other`, in square points.
    fn overlap(self, other: Rect) -> f32 {
        let width = (self.x + self.width).min(other.x + other.width) - self.x.max(other.x);
        let height = (self.y + self.height).min(other.y + other.height) - self.y.max(other.y);
        width.max(0.) * height.max(0.)
    }
}

/// Where the window was left: its place and size while not maximized, and
/// whether it was maximized.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    #[serde(flatten)]
    pub rect: Rect,
    #[serde(default)]
    pub maximized: bool,
}

impl SavedWindow {
    /// What to remember of a window's bounds. A fullscreen window comes
    /// back at its restored size.
    pub fn of(bounds: gpui::WindowBounds) -> Self {
        let (rect, maximized) = match bounds {
            gpui::WindowBounds::Windowed(rect) | gpui::WindowBounds::Fullscreen(rect) => {
                (rect, false)
            }
            gpui::WindowBounds::Maximized(rect) => (rect, true),
        };
        Self {
            rect: Rect::of(rect),
            maximized,
        }
    }

    /// The remembered window as it may open on `displays`: never smaller
    /// than the window's minimum, and only where a good part of it shows on
    /// some display (a monitor that is gone would leave it out of reach).
    /// `None` opens the default window instead. A file edited into nonsense
    /// is `None` too.
    pub fn placed(self, displays: &[Rect]) -> Option<Self> {
        let Rect {
            x,
            y,
            width,
            height,
        } = self.rect;
        if ![x, y, width, height].iter().all(|value| value.is_finite()) {
            return None;
        }
        let rect = Rect {
            x,
            y,
            width: width.max(MIN_WIDTH),
            height: height.max(MIN_HEIGHT),
        };
        // A quarter of the window, or of the display when that is smaller.
        let seen = displays.iter().any(|display| {
            let needed = (rect.width * rect.height).min(display.width * display.height) / 4.;
            needed > 0. && rect.overlap(*display) >= needed
        });
        seen.then_some(Self {
            rect,
            maximized: self.maximized,
        })
    }

    /// The bounds a window is opened with.
    pub fn bounds(self) -> gpui::WindowBounds {
        if self.maximized {
            gpui::WindowBounds::Maximized(self.rect.to_bounds())
        } else {
            gpui::WindowBounds::Windowed(self.rect.to_bounds())
        }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            sidebar_collapsed: false,
            appearance: Appearance::default(),
            interface_language: None,
            zoom: 1.0,
            custom_theme: None,
            custom_theme_cache: None,
            system_theme_cache: None,
            on_new_message: OnNewMessage::default(),
            lock_replies: true,
            notification_content: true,
            app_lock: None,
            chat_lock: None,
            group_calls: false,
            check_for_updates: false,
            keep_chats_archived: true,
            history_prefetch: false,
            download_folder: None,
            proxy: String::new(),
            recent_emoji: Vec::new(),
            emoji_tone: 0,
            giphy_key: String::new(),
            show_wallpaper: true,
            wallpaper_color: WallpaperColor::Theme,
            dark_wallpaper_color: WallpaperColor::Theme,
            wallpaper_images: BTreeMap::new(),
            message_sound: NotificationSound::System,
            mention_sound: NotificationSound::System,
            pause_other_media: true,
            window: None,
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
            interface_language: Some(Locale::PortugueseBrazil),
            zoom: 1.25,
            custom_theme: Some("Nord.json".into()),
            custom_theme_cache: ff_theme::presets::themes::<Colors>()
                .find(|theme| theme.filename == "Nord.json"),
            system_theme_cache: None,
            on_new_message: OnNewMessage::SwitchToNumber,
            lock_replies: false,
            notification_content: false,
            app_lock: Some("pbkdf2-sha256$1$00$00".into()),
            chat_lock: Some("pbkdf2-sha256$1$01$01".into()),
            group_calls: true,
            check_for_updates: true,
            keep_chats_archived: false,
            history_prefetch: true,
            download_folder: Some("/downloads".into()),
            proxy: "socks5h://127.0.0.1:9050".into(),
            recent_emoji: vec!["🚀".into()],
            emoji_tone: 3,
            giphy_key: "abc".into(),
            message_sound: NotificationSound::Custom("/sounds/ding.wav".into()),
            mention_sound: NotificationSound::None,
            show_wallpaper: false,
            wallpaper_color: WallpaperColor::Cruise,
            dark_wallpaper_color: WallpaperColor::Nordic,
            wallpaper_images: BTreeMap::from([("1".to_owned(), "/state/wallpaper.png".into())]),
            pause_other_media: false,
            window: Some(SavedWindow {
                rect: Rect {
                    x: 40.,
                    y: 60.,
                    width: 1100.,
                    height: 700.,
                },
                maximized: true,
            }),
        };
        prefs.save(&path).unwrap();
        assert_eq!(Prefs::load(&path), prefs);
    }

    #[test]
    fn the_interface_language_reads_as_the_egui_window_wrote_it() {
        let read = |json: &str| {
            serde_json::from_str::<Prefs>(json)
                .unwrap()
                .interface_language
        };
        assert_eq!(
            read(r#"{"interface_language":"pt-BR"}"#),
            Some(Locale::PortugueseBrazil)
        );
        assert_eq!(
            read(r#"{"interface_language":"zh-Hant"}"#),
            Some(Locale::ChineseTraditional)
        );
        // Following the system is the absence of a choice.
        assert_eq!(read(r#"{"interface_language":null}"#), None);
        assert_eq!(read("{}"), None);
    }

    #[test]
    fn the_zoom_reads_as_the_egui_window_wrote_it() {
        let read = |json: &str| serde_json::from_str::<Prefs>(json).unwrap().zoom;
        assert_eq!(read(r#"{"zoom":1.25}"#), 1.25);
        assert_eq!(read("{}"), 1.0);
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

    fn window(x: f32, y: f32, width: f32, height: f32) -> SavedWindow {
        SavedWindow {
            rect: Rect {
                x,
                y,
                width,
                height,
            },
            maximized: false,
        }
    }

    #[test]
    fn a_remembered_window_opens_only_where_it_can_be_seen() {
        let display = Rect {
            x: 0.,
            y: 0.,
            width: 1920.,
            height: 1080.,
        };
        let saved = window(100., 80., 1280., 800.);
        assert_eq!(saved.placed(&[display]), Some(saved));
        // On a monitor that is gone, or mostly off the edge: the default.
        assert_eq!(window(2500., 80., 1280., 800.).placed(&[display]), None);
        assert_eq!(window(1800., 1000., 1280., 800.).placed(&[display]), None);
        // On a second monitor it stays there.
        let second = Rect {
            x: 1920.,
            ..display
        };
        let there = window(2500., 80., 1280., 800.);
        assert_eq!(there.placed(&[display, second]), Some(there));
        // Never smaller than the window may be, and never nonsense.
        let small = window(0., 0., 10., 10.).placed(&[display]).unwrap();
        assert_eq!(
            (small.rect.width, small.rect.height),
            (MIN_WIDTH, MIN_HEIGHT)
        );
        assert_eq!(window(f32::NAN, 0., 800., 600.).placed(&[display]), None);
        assert_eq!(saved.placed(&[]), None);
        // A maximized window keeps the size it restores to.
        let maximized = SavedWindow {
            maximized: true,
            ..saved
        };
        assert!(matches!(
            maximized.placed(&[display]).unwrap().bounds(),
            gpui::WindowBounds::Maximized(_)
        ));
    }
}
