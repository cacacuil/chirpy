//! What the window remembers between runs: the sidebar's width and the
//! palette. Kept apart from the egui window's settings, which go with it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::Appearance;

/// The window's remembered choices.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// The sidebar is the narrow rail.
    pub sidebar_collapsed: bool,
    /// The palette.
    pub appearance: Appearance,
}

impl Prefs {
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
        };
        prefs.save(&path).unwrap();
        assert_eq!(Prefs::load(&path), prefs);
    }

    #[test]
    fn a_damaged_file_gives_defaults() {
        let folder = tempfile::tempdir().unwrap();
        let path = Prefs::file(folder.path());
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Prefs::load(&path), Prefs::default());
        std::fs::write(&path, r#"{"sidebar_collapsed": true}"#).unwrap();
        assert!(Prefs::load(&path).sidebar_collapsed);
    }
}
