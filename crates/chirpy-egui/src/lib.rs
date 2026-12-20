//! Chirpy's egui interface over chirpy-core.

// The core, under the names this crate has always used for it.
pub use chirpy_core::{
    archive, audio, backend, blocking, call_audio, calls, camera, diagnostics, geo, group_admin,
    i18n, image, label_edit, mentions, mp4_video, new_group, opener, paths, privacy, proxy, safety,
    sticker_meta, sticker_search, target, text_markup, timestretch, transport, updates, util,
    voice, wake, wallpaper_file,
};

/// The core's model, and the window's own actions beside it.
pub mod model {
    pub use chirpy_core::model::*;

    pub use crate::action::Action;
}

pub mod a11y;
pub mod account;
pub mod action;
pub mod animation;
pub mod announcer;
pub mod app;
pub use chirpy_core::app_icon;
pub mod app_lock;
#[cfg(target_os = "linux")]
pub mod appearance;
pub mod autostart;
pub mod backdrop;
pub mod bidi;
pub mod bitmap;
pub mod bounded_image;
pub use chirpy_core::{call_screen, call_tones};
#[cfg(target_os = "linux")]
pub mod clipboard;
#[cfg(any(test, feature = "demo"))]
pub mod demo;
pub mod emoji;
pub mod file_dialogs;
pub mod image_cache;
pub mod image_preview;
pub mod ime;
pub mod links;
pub mod lottie;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod markup;
pub mod media_pause;
pub mod motion;
pub mod nav;
pub mod notify;
pub mod qr;
pub mod repaint;
pub mod settings;
pub mod single_instance;
pub mod theme;
pub mod transcript;
pub mod ui;
pub mod video;
pub mod wallpaper;
