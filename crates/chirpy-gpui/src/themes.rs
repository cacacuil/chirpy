//! Custom palettes: the colours of the JSON files in the themes folder, the
//! shared presets and, on Linux, the live Omarchy palette, mapped onto the
//! window's [`Tokens`].
//!
//! `ff-theme` reads and lists the files off the interface thread and watches
//! them; this module is Chirpy's side of it: the palette type files set
//! (the same sixteen interface colours and five chat colours the egui window
//! knew, so one file and one Omarchy template serve both windows), and how
//! those colours become tokens.

use std::path::PathBuf;

use gpui::Hsla;
use serde::{Deserialize, Serialize};

use ff_theme::{BASE_COLORS, Base, Rgba};

use gpui::{App, Context, Window};

use crate::shell::Shell;
use crate::theme::{self, Appearance, Tokens};

/// A local JSON palette, known by its filename in the themes folder.
pub type CustomTheme = ff_theme::CustomTheme<Colors>;

/// The palettes Settings offers: local files, the shared presets, and on
/// Linux the live Omarchy palette.
pub type Catalog = ff_theme::Catalog<Colors>;

/// The names a palette file may set besides [`BASE_COLORS`]: the egui
/// window's chat colours. They are accepted so a file or Omarchy template
/// written for both windows is valid; the tokens have no use for them.
const CHAT_COLORS: [&str; 5] = ["chat", "bubble_in", "bubble_out", "link", "read"];

/// What a normal launch adds to the catalogue. Demos and tests leave it out
/// and stay isolated from the desktop and its files.
pub const DESKTOP_THEMES: ff_theme::DesktopThemes = ff_theme::DesktopThemes {
    slug: "chirpy",
    omarchy_template: include_str!("../../../contrib/omarchy/chirpy.json.tpl"),
    // Every template Chirpy shipped before, so an untouched copy installed
    // by an older release is replaced with the current one.
    omarchy_previous_templates: &[include_str!(
        "../../../contrib/omarchy/previous/chirpy-1.json.tpl"
    )],
    presets: true,
};

/// The shared palettes, as this window reads them.
pub fn presets() -> impl Iterator<Item = CustomTheme> {
    ff_theme::presets::themes::<Colors>()
}

/// The folder the person's own palette files go in.
pub fn folder(config: &std::path::Path) -> PathBuf {
    config.join("themes")
}

/// The colours a palette file sets that the window draws with.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Colors {
    /// Built on a dark base.
    pub dark: bool,
    window: Rgba,
    panel: Rgba,
    surface: Rgba,
    surface_active: Rgba,
    outline: Rgba,
    text: Rgba,
    secondary: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    warning: Rgba,
    danger: Rgba,
}

fn hex(value: u32) -> Rgba {
    let [_, r, g, b] = value.to_be_bytes();
    Rgba::from_rgb(r, g, b)
}

impl Colors {
    fn dark() -> Self {
        Self {
            dark: true,
            window: hex(0x09090b),
            panel: hex(0x0f0f11),
            surface: hex(0x18181b),
            surface_active: hex(0x27272a),
            outline: hex(0x27272a),
            text: hex(0xfafafa),
            secondary: hex(0xa1a1aa),
            accent: hex(0x22c55e),
            on_accent: hex(0x052e16),
            warning: hex(0xf59e0b),
            danger: hex(0xef4444),
        }
    }

    fn light() -> Self {
        Self {
            dark: false,
            window: hex(0xffffff),
            panel: hex(0xfafafa),
            surface: hex(0xf4f4f5),
            surface_active: hex(0xe4e4e7),
            outline: hex(0xe4e4e7),
            text: hex(0x09090b),
            secondary: hex(0x60606a),
            accent: hex(0x15803d),
            on_accent: hex(0xffffff),
            warning: hex(0xb45309),
            danger: hex(0xb91c1c),
        }
    }

    /// The secondary text colour, moved toward the text colour only as far
    /// as it takes to reach 4.5:1 on the window, the panel and the quiet
    /// fill: a few shared palettes ship a secondary a little under that.
    fn readable_secondary(&self) -> Rgba {
        let surfaces = [self.window, self.panel, self.surface];
        let mut tint = 0.0_f32;
        loop {
            let mix = |from: u8, to: u8| {
                let (from, to) = (f32::from(from), f32::from(to));
                (from + (to - from) * tint).round().clamp(0.0, 255.0) as u8
            };
            let candidate = Rgba::from_rgb(
                mix(self.secondary.r, self.text.r),
                mix(self.secondary.g, self.text.g),
                mix(self.secondary.b, self.text.b),
            );
            if tint >= 1.0
                || surfaces
                    .iter()
                    .all(|surface| ratio(candidate, *surface) >= 4.5)
            {
                return Rgba {
                    a: self.secondary.a,
                    ..candidate
                };
            }
            tint = (tint + 0.05).min(1.0);
        }
    }

    /// The tokens these colours make: the window is the background, the
    /// surface the quiet and hovered fill, the active surface the selected
    /// row, the outline the hairlines, the text the primary button's fill.
    pub fn tokens(&self) -> Tokens {
        Tokens {
            dark: self.dark,
            background: hsla(self.window),
            panel: hsla(self.panel),
            muted: hsla(self.surface),
            selected: hsla(self.surface_active),
            border: hsla(self.outline),
            foreground: hsla(self.text),
            muted_foreground: hsla(self.readable_secondary()),
            primary: hsla(self.text),
            primary_foreground: hsla(self.window),
            accent: hsla(self.accent),
            accent_foreground: hsla(self.on_accent),
            warning: hsla(self.warning),
            danger: hsla(self.danger),
        }
    }
}

/// WCAG 2's contrast ratio between two opaque colours.
fn ratio(a: Rgba, b: Rgba) -> f32 {
    let luminance = |color: Rgba| {
        let channel = |value: u8| {
            let c = f32::from(value) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn hsla(color: Rgba) -> Hsla {
    gpui::Rgba {
        r: f32::from(color.r) / 255.0,
        g: f32::from(color.g) / 255.0,
        b: f32::from(color.b) / 255.0,
        a: f32::from(color.a) / 255.0,
    }
    .into()
}

impl ff_theme::Palette for Colors {
    fn base(base: Base) -> Self {
        match base {
            Base::Dark => Self::dark(),
            Base::Light => Self::light(),
        }
    }

    fn set(&mut self, name: &str, color: Rgba) -> bool {
        match name {
            "window" => self.window = color,
            "panel" => self.panel = color,
            "surface" => self.surface = color,
            "surface_active" => self.surface_active = color,
            "outline" => self.outline = color,
            "text" => self.text = color,
            "secondary" => self.secondary = color,
            "accent" => self.accent = color,
            "on_accent" => self.on_accent = color,
            "warning" => self.warning = color,
            "danger" => self.danger = color,
            // Known, and not drawn with here.
            other if BASE_COLORS.contains(&other) || CHAT_COLORS.contains(&other) => {}
            _ => return false,
        }
        true
    }
}

impl ff_theme::PaletteBase for Colors {
    fn palette_base(&self) -> Base {
        if self.dark { Base::Dark } else { Base::Light }
    }
}

impl Shell {
    /// Lists the palettes for the first time: the shared presets and the
    /// folder's files off the interface thread, and the Omarchy palette on
    /// Linux. A demo shows the presets only and touches nothing on the desktop.
    pub(crate) fn start_themes(&mut self) {
        if self.demo {
            self.themes = Catalog::preview(presets().collect(), false);
            return;
        }
        self.themes.enable_desktop_themes(DESKTOP_THEMES);
        self.reload_themes();
    }

    /// Scans again: a second launch's `reload-themes`, or a watched change.
    pub(crate) fn reload_themes(&mut self) {
        if self.demo {
            return;
        }
        let waker = self.waker.clone();
        self.themes.start(
            folder(&self.prefs_dir()),
            self.prefs.custom_theme.clone(),
            move || waker.wake(),
        );
    }

    /// Takes what the scan found and what the watcher saw, on the window's
    /// wake-up: the palette in use follows the file it came from.
    pub(crate) fn follow_themes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.themes.needs_reload() {
            self.reload_themes();
        }
        if self.themes.poll() {
            self.cache_themes();
            self.apply_theme(window, cx);
            cx.notify();
        }
    }

    /// Keeps the selected and the desktop's palettes in the preferences, so
    /// the last usable appearance survives a missing file or a slow scan.
    fn cache_themes(&mut self) {
        let mut changed = false;
        if let Some(filename) = &self.prefs.custom_theme
            && let Some(theme) = self.themes.find(filename)
            && self.prefs.custom_theme_cache.as_ref() != Some(theme)
        {
            self.prefs.custom_theme_cache = Some(theme.clone());
            changed = true;
        }
        if self.themes.follows_omarchy() {
            if let Some(theme) = self.themes.system_theme()
                && self.prefs.system_theme_cache.as_ref() != Some(theme)
            {
                self.prefs.system_theme_cache = Some(theme.clone());
                changed = true;
            }
        } else if self.prefs.system_theme_cache.take().is_some() {
            changed = true;
        }
        if changed {
            self.save_prefs();
        }
    }

    /// Puts the palette the preferences name in use.
    pub(crate) fn apply_theme(&self, window: &mut Window, cx: &mut App) {
        theme::apply(
            self.prefs.appearance,
            self.prefs.cached_palette().as_ref(),
            window,
            cx,
        );
    }

    /// Chooses a built-in appearance, which leaves any custom palette.
    pub(crate) fn set_appearance(
        &mut self,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.prefs.appearance = appearance;
        self.prefs.custom_theme = None;
        self.prefs.custom_theme_cache = None;
        self.save_prefs();
        self.apply_theme(window, cx);
    }

    /// Chooses the palette called `filename`, if it is still listed.
    pub(crate) fn set_custom_theme(&mut self, filename: &str, window: &mut Window, cx: &mut App) {
        if let Some(theme) = self.themes.find(filename) {
            self.prefs.custom_theme_cache = Some(theme.clone());
            self.prefs.custom_theme = Some(filename.to_owned());
            self.save_prefs();
            self.apply_theme(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_palettes_are_the_themes_own() {
        assert_eq!(Colors::dark().tokens(), Tokens::dark());
        let light = Colors::light().tokens();
        assert_eq!(light.background, Tokens::light().background);
        assert_eq!(light.muted_foreground, Tokens::light().muted_foreground);
        assert_eq!(light.accent, Tokens::light().accent);
    }

    #[test]
    fn a_palette_file_sets_the_tokens_and_keeps_the_rest_of_its_base() {
        let colors: Colors = ff_theme::parse_palette(
            r##"{"base":"light","colors":{"window":"#102030","text":"#f0f0f0","chat":"#000000"}}"##,
        )
        .unwrap();
        let tokens = colors.tokens();
        assert!(!tokens.dark);
        assert_eq!(tokens.background, hsla(Rgba::from_rgb(0x10, 0x20, 0x30)));
        assert_eq!(tokens.foreground, hsla(Rgba::from_rgb(0xf0, 0xf0, 0xf0)));
        assert_eq!(tokens.panel, Tokens::light().panel);
        // A name no window knows still makes the file invalid.
        assert!(ff_theme::parse_palette::<Colors>(r##"{"colors":{"typo":"#ffffff"}}"##).is_err());
    }

    /// Chirpy's Omarchy template adds the chat colours to the base ones and
    /// renders as Omarchy's own renderer does.
    #[test]
    fn the_omarchy_template_renders_like_omarchy_in_light_and_dark_themes() {
        for (colors, expected) in [
            (
                include_str!("../tests/fixtures/omarchy/catppuccin.tsv"),
                include_str!("../tests/fixtures/omarchy/catppuccin.json"),
            ),
            (
                include_str!("../tests/fixtures/omarchy/catppuccin-latte.tsv"),
                include_str!("../tests/fixtures/omarchy/catppuccin-latte.json"),
            ),
        ] {
            let actual =
                ff_theme::omarchy::render_seed::<Colors>(DESKTOP_THEMES.omarchy_template, colors)
                    .unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&actual).unwrap(),
                serde_json::from_str::<serde_json::Value>(expected).unwrap()
            );
            assert!(ff_theme::parse_palette::<Colors>(&actual).is_ok());
        }
        // A copy of the current template is never taken for an outdated one.
        assert!(
            !DESKTOP_THEMES
                .omarchy_previous_templates
                .contains(&DESKTOP_THEMES.omarchy_template)
        );
    }

    /// The hook packages install must be the one ff-theme describes. A
    /// Windows checkout may turn its line endings into CRLF.
    #[test]
    fn the_shipped_omarchy_hook_has_not_drifted() {
        assert_eq!(
            include_str!("../../../contrib/omarchy/chirpy-theme").replace("\r\n", "\n"),
            ff_theme::omarchy::hook_script("chirpy")
        );
    }

    /// WCAG 2's contrast ratio between two tokens' colours.
    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let luminance = |colour: Hsla| {
            let rgba = gpui::Rgba::from(colour);
            let channel = |c: f32| {
                if c <= 0.039_28 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(rgba.r) + 0.7152 * channel(rgba.g) + 0.0722 * channel(rgba.b)
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_shared_palette_keeps_text_readable_on_the_surfaces() {
        let mut checked = 0;
        for theme in presets() {
            let tokens = theme.palette.tokens();
            for (surface, name) in [
                (tokens.background, "background"),
                (tokens.panel, "panel"),
                (tokens.muted, "muted"),
            ] {
                let text = contrast(tokens.foreground, surface);
                assert!(
                    text >= 4.5,
                    "{} text on {name} at {text:.2}",
                    theme.filename
                );
                let secondary = contrast(tokens.muted_foreground, surface);
                assert!(
                    secondary >= 4.5,
                    "{} secondary on {name} at {secondary:.2}",
                    theme.filename
                );
            }
            checked += 1;
        }
        assert!(checked >= 10);
    }
}
