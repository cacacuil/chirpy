//! Reduced motion. GPUI holds animations and animated images still when
//! `App::set_reduce_motion` is on but never asks the system, so Chirpy
//! reads the desktop's own setting once at startup: there is no setting of
//! ours for it.

/// Whether the desktop asks for less motion.
pub fn system_reduces_motion() -> bool {
    platform::reduces_motion().unwrap_or(false)
}

#[cfg(target_os = "linux")]
mod platform {
    use std::process::Command;

    /// GNOME's (and every GTK desktop's) "Animations" switch, then KDE's
    /// animation speed set to instant.
    pub fn reduces_motion() -> Option<bool> {
        gnome().or_else(kde)
    }

    fn gnome() -> Option<bool> {
        let output = Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        super::parse_gsettings(&String::from_utf8_lossy(&output.stdout))
    }

    fn kde() -> Option<bool> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".config"))
            })?;
        let text = std::fs::read_to_string(config.join("kdeglobals")).ok()?;
        super::parse_kdeglobals(&text)
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::process::Command;

    /// System Settings > Accessibility > Display > Reduce motion.
    pub fn reduces_motion() -> Option<bool> {
        let output = Command::new("defaults")
            .args(["read", "com.apple.universalaccess", "reduceMotion"])
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        Some(String::from_utf8_lossy(&output.stdout).trim() == "1")
    }
}

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };

    /// Settings > Accessibility > Visual effects > Animation effects.
    pub fn reduces_motion() -> Option<bool> {
        let mut animate: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the pointer.
        let read = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut animate).cast(), 0)
        };
        (read != 0).then_some(animate == 0)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    pub fn reduces_motion() -> Option<bool> {
        None
    }
}

/// `gsettings get … enable-animations` prints `true` or `false`.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn parse_gsettings(output: &str) -> Option<bool> {
    match output.trim() {
        "false" => Some(true),
        "true" => Some(false),
        _ => None,
    }
}

/// KDE writes `AnimationDurationFactor=0` under `[KDE]` when animations
/// are set to instant.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn parse_kdeglobals(text: &str) -> Option<bool> {
    let mut in_kde = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_kde = line == "[KDE]";
        } else if in_kde && let Some(value) = line.strip_prefix("AnimationDurationFactor=") {
            return value.trim().parse::<f32>().ok().map(|factor| factor == 0.);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_and_kde_settings_read_as_the_desktop_wrote_them() {
        assert_eq!(parse_gsettings("false\n"), Some(true));
        assert_eq!(parse_gsettings("true\n"), Some(false));
        assert_eq!(parse_gsettings("No such schema"), None);
        assert_eq!(
            parse_kdeglobals("[KDE]\nAnimationDurationFactor=0\n"),
            Some(true)
        );
        assert_eq!(
            parse_kdeglobals("[KDE]\nAnimationDurationFactor=0.5\n"),
            Some(false)
        );
        assert_eq!(
            parse_kdeglobals("[General]\nAnimationDurationFactor=0\n"),
            None
        );
        assert_eq!(parse_kdeglobals("[KDE]\nSingleClick=false\n"), None);
    }
}
