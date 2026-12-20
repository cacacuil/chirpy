//! Every colour, size and radius the interface draws with, in one place.
//!
//! Views read [`Tokens`] through [`tokens`]; nothing else names a colour.
//! The same tokens are pushed into gpui-component's theme so its buttons,
//! inputs and scrollbars match.

use crate::scale::px;
use gpui::{
    App, Global, Hsla, Pixels, Rgba, Window, WindowAppearance, WindowBackgroundAppearance, rgb,
};

use gpui_component::{Theme, ThemeMode};
use serde::{Deserialize, Serialize};

use chirpy_core::accounts::Tint;

/// Which palette the window uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// Follow the system's light or dark setting.
    #[default]
    System,
    /// Always dark.
    Dark,
    /// Always light.
    Light,
}

impl Appearance {
    /// Whether this choice is dark in a window that looks `window`.
    pub fn is_dark(self, window: WindowAppearance) -> bool {
        match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => matches!(
                window,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        }
    }
}

/// The design's tokens for one palette.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    /// Whether this is the dark palette.
    pub dark: bool,
    /// The conversation and window background.
    pub background: Hsla,
    /// The sidebar and chat list.
    pub panel: Hsla,
    /// Hovered and quiet surfaces.
    pub muted: Hsla,
    /// The selected row.
    pub selected: Hsla,
    /// One-pixel hairlines.
    pub border: Hsla,
    /// Text.
    pub foreground: Hsla,
    /// Secondary text: previews, times, counts.
    pub muted_foreground: Hsla,
    /// The primary button.
    pub primary: Hsla,
    /// Text on the primary button.
    pub primary_foreground: Hsla,
    /// Green, only for unread badges, online dots and read ticks.
    pub accent: Hsla,
    /// Text on the green badge.
    pub accent_foreground: Hsla,
    /// Warnings (a phone away for days).
    pub warning: Hsla,
    /// Ending things: hanging up, recording, a number that failed.
    pub danger: Hsla,
}

fn color(hex: u32) -> Hsla {
    let rgba: Rgba = rgb(hex);
    rgba.into()
}

impl Tokens {
    /// The dark palette.
    pub fn dark() -> Self {
        Self {
            dark: true,
            background: color(0x09090b),
            panel: color(0x0f0f11),
            muted: color(0x18181b),
            selected: color(0x27272a),
            border: color(0x27272a),
            foreground: color(0xfafafa),
            muted_foreground: color(0xa1a1aa),
            primary: color(0xfafafa),
            primary_foreground: color(0x09090b),
            accent: color(0x22c55e),
            accent_foreground: color(0x052e16),
            warning: color(0xf59e0b),
            danger: color(0xef4444),
        }
    }

    /// The light palette.
    pub fn light() -> Self {
        Self {
            dark: false,
            background: color(0xffffff),
            panel: color(0xfafafa),
            muted: color(0xf4f4f5),
            selected: color(0xe4e4e7),
            border: color(0xe4e4e7),
            foreground: color(0x09090b),
            // The -700 shades from here down: the -600 ones fall short of
            // 4.5:1 against the panels (see the contrast test).
            muted_foreground: color(0x60606a),
            primary: color(0x18181b),
            primary_foreground: color(0xfafafa),
            accent: color(0x15803d),
            accent_foreground: color(0xffffff),
            warning: color(0xb45309),
            danger: color(0xb91c1c),
        }
    }

    /// The colour of an account's tag.
    pub fn tint(&self, tint: Tint) -> Hsla {
        match (tint, self.dark) {
            (Tint::Zinc, true) => color(0xa1a1aa),
            (Tint::Zinc, false) => color(0x60606a),
            (Tint::Blue, true) => color(0x60a5fa),
            (Tint::Blue, false) => color(0x1d4ed8),
            (Tint::Amber, true) => color(0xfbbf24),
            (Tint::Amber, false) => color(0xb45309),
            (Tint::Purple, true) => color(0xc084fc),
            (Tint::Purple, false) => color(0x7e22ce),
        }
    }
}

impl Tokens {
    /// A message bubble's fill: ours tinted with the accent, theirs muted.
    pub fn bubble(&self, mine: bool) -> Hsla {
        if mine {
            self.accent.opacity(if self.dark { 0.2 } else { 0.14 })
        } else {
            self.muted
        }
    }
}

impl Global for Tokens {}

/// Sizes from the design, on its 4-point grid.
pub mod size {
    use super::*;

    /// The info panel's width before the person drags it, in points.
    pub const INFO_POINTS: f32 = 320.;

    /// The expanded sidebar.
    pub fn sidebar() -> Pixels {
        px(240.)
    }
    /// The collapsed sidebar, a rail of avatars.
    pub fn rail() -> Pixels {
        px(64.)
    }
    /// The chat list column.
    pub fn chat_list() -> Pixels {
        px(320.)
    }
    /// The info panel, when open.
    pub fn info() -> Pixels {
        px(INFO_POINTS)
    }
    /// The narrowest and widest the info panel is dragged to.
    pub fn info_min() -> Pixels {
        px(260.)
    }
    /// See [`info_min`].
    pub fn info_max() -> Pixels {
        px(520.)
    }
    /// The narrowest the conversation gets: the info panel gives way first.
    pub fn conversation_min() -> Pixels {
        px(440.)
    }
    /// The widest a message bubble grows.
    pub fn bubble() -> Pixels {
        px(560.)
    }
    /// A chat row.
    pub fn row() -> Pixels {
        px(60.)
    }
    /// A sidebar row.
    pub fn nav_row() -> Pixels {
        px(32.)
    }
    /// Corner radius of rows, buttons and inputs.
    pub fn radius() -> Pixels {
        px(8.)
    }
    /// Body text: messages, rows and fields.
    pub fn body() -> Pixels {
        px(14.)
    }
    /// Times, counts, section labels.
    pub fn meta() -> Pixels {
        px(12.)
    }
    /// Titles.
    pub fn title() -> Pixels {
        px(15.)
    }
}

/// The tokens in use.
/// Whether the window lets the desktop show, blurred, through the sidebar:
/// on macOS (the system's vibrancy, which follows Reduce transparency) and
/// Windows (its acrylic). Linux has no blur every desktop draws, so its
/// window stays opaque.
pub const TRANSLUCENT: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// How the window's own background is drawn, by [`TRANSLUCENT`].
pub fn window_background() -> WindowBackgroundAppearance {
    if TRANSLUCENT {
        WindowBackgroundAppearance::Blurred
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

impl Tokens {
    /// The sidebar's and the rail's background: the panel colour, letting
    /// the blurred desktop through where the window is translucent.
    pub fn sidebar(&self) -> Hsla {
        if TRANSLUCENT {
            self.panel.opacity(0.72)
        } else {
            self.panel
        }
    }

    /// The window's own background behind every pane: clear where the
    /// window is translucent, so only the sidebar shows the desktop.
    pub fn window(&self) -> Hsla {
        if TRANSLUCENT {
            gpui::transparent_black()
        } else {
            self.background
        }
    }
}

pub fn tokens(cx: &App) -> &Tokens {
    cx.global::<Tokens>()
}

/// Puts the palette in use, here and in gpui-component's theme: `custom`
/// (a palette file's colours) when there is one, else the built-in palette
/// `appearance` names for `window`.
pub fn apply(
    appearance: Appearance,
    custom: Option<&crate::themes::Colors>,
    window: &mut Window,
    cx: &mut App,
) {
    let tokens = custom.map_or_else(
        || {
            if appearance.is_dark(window.appearance()) {
                Tokens::dark()
            } else {
                Tokens::light()
            }
        },
        crate::themes::Colors::tokens,
    );
    let dark = tokens.dark;
    cx.set_global(tokens);
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        Some(window),
        cx,
    );
    Theme::update(cx, |theme| {
        theme.font_size = size::body();
        theme.radius = size::radius();
        let colors = &mut theme.colors;
        colors.background = tokens.background;
        colors.foreground = tokens.foreground;
        colors.border = tokens.border;
        colors.muted = tokens.muted;
        colors.muted_foreground = tokens.muted_foreground;
        colors.primary = tokens.primary;
        colors.primary_foreground = tokens.primary_foreground;
        colors.sidebar = tokens.panel;
        colors.sidebar_foreground = tokens.foreground;
        colors.sidebar_border = tokens.border;
        colors.sidebar_accent = tokens.selected;
        colors.sidebar_accent_foreground = tokens.foreground;
        colors.title_bar = tokens.panel;
        colors.title_bar_border = tokens.border;
        colors.list = tokens.panel;
        colors.list_hover = tokens.muted;
        colors.list_active = tokens.selected;
        colors.popover = tokens.panel;
        colors.popover_foreground = tokens.foreground;
        colors.input = tokens.border;
        colors.ring = tokens.muted_foreground;
        colors.accent = tokens.muted;
        colors.accent_foreground = tokens.foreground;
        colors.success = tokens.accent;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_follows_the_window_and_explicit_choices_do_not() {
        assert!(Appearance::System.is_dark(WindowAppearance::Dark));
        assert!(!Appearance::System.is_dark(WindowAppearance::Light));
        assert!(Appearance::Dark.is_dark(WindowAppearance::Light));
        assert!(!Appearance::Light.is_dark(WindowAppearance::Dark));
    }

    #[test]
    fn the_palettes_use_the_designs_hex_values() {
        assert_eq!(Tokens::dark().background, color(0x09090b));
        assert_eq!(Tokens::dark().accent, color(0x22c55e));
        assert_eq!(Tokens::light().panel, color(0xfafafa));
        assert_eq!(Tokens::light().accent, color(0x15803d));
    }

    /// WCAG 2's contrast ratio between two colours.
    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let luminance = |colour: Hsla| {
            let rgba = Rgba::from(colour);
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
    fn text_meets_wcag_aa_on_every_surface_in_both_palettes() {
        use chirpy_core::accounts::Tint;
        for tokens in [Tokens::dark(), Tokens::light()] {
            let surfaces = [tokens.background, tokens.panel, tokens.muted];
            let mut texts = vec![
                ("foreground", tokens.foreground),
                ("muted text", tokens.muted_foreground),
                ("accent", tokens.accent),
                ("warning", tokens.warning),
                ("danger", tokens.danger),
            ];
            for tint in [Tint::Zinc, Tint::Blue, Tint::Amber, Tint::Purple] {
                texts.push(("tint", tokens.tint(tint)));
            }
            for (name, text) in &texts {
                for surface in surfaces {
                    let ratio = contrast(*text, surface);
                    assert!(ratio >= 4.5, "{name} at {ratio:.2} (dark {})", tokens.dark);
                }
                // A selected row keeps every label legible as a glyph
                // (WCAG's 3:1 for interface parts).
                let ratio = contrast(*text, tokens.selected);
                assert!(ratio >= 3.0, "{name} selected at {ratio:.2}");
            }
            for (name, text) in [
                ("foreground", tokens.foreground),
                ("muted text", tokens.muted_foreground),
            ] {
                let ratio = contrast(text, tokens.selected);
                assert!(
                    ratio >= 4.5,
                    "{name} selected at {ratio:.2} (dark {})",
                    tokens.dark
                );
            }
            for (name, text, fill) in [
                ("primary button", tokens.primary_foreground, tokens.primary),
                ("badge", tokens.accent_foreground, tokens.accent),
            ] {
                let ratio = contrast(text, fill);
                assert!(ratio >= 4.5, "{name} at {ratio:.2} (dark {})", tokens.dark);
            }
        }
    }
}
