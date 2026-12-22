//! Chirpy's core: everything but the window.
//!
//! The WhatsApp link (through whatsapp-rust), the encrypted archive, calls,
//! media and the domain model. An interface talks to an account's
//! [`backend::Backend`] through [`backend::Command`]s and reads
//! [`backend::Event`]s back; the core wakes it through a [`wake::Notify`].
//! No interface toolkit is named here (docs/ARCHITECTURE.md).

#![warn(missing_docs)]

pub mod accounts;
pub mod animation;
pub mod app_icon;
pub mod app_lock;
pub mod archive;
pub mod audio;
pub mod backend;
pub mod blocking;
pub mod call_audio;
pub(crate) mod call_diag;
pub mod call_screen;
pub mod call_tones;
pub mod calls;
pub mod camera;
pub mod diagnostics;
pub mod dialogs;
pub mod emoji_set;
pub mod geo;
pub mod group_admin;
pub mod screen;
pub use chirpy_l10n as i18n;
pub mod image;
pub mod label_edit;
pub mod media_pause;
pub mod mentions;
pub mod messages;
pub mod model;
pub mod mp4_video;
pub mod new_group;
pub mod notification_sound;
pub mod opener;
pub mod paths;
pub mod platform;
pub mod privacy;
pub mod proxy;
pub(crate) mod redact;
pub mod safety;
pub mod status_feed;
pub mod sticker_meta;
pub mod sticker_search;
pub mod store;
pub mod target;
pub mod text_markup;
pub mod timestretch;
pub mod transcript;
pub mod transport;
pub mod updates;
pub mod util;
pub mod video;
pub mod video_note;
pub(crate) mod video_rate;
pub mod voice;
pub mod wake;
pub mod wallpaper;
pub mod wallpaper_file;

pub use accounts::{AccountManager, WaClient, WhatsappRustClient};
pub use backend::{Backend, Command, Event};
pub use dialogs::{Choose, Dialogs};
pub use paths::{AccountDirs, AppDirs};
pub use wake::{Notify, Waker};
