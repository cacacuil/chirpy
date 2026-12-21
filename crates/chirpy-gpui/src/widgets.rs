//! Small pieces every view shares: rows, badges, avatars, buttons, the QR.

use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    BoxShadow, FontWeight, Hsla, InteractiveElement, IntoElement, ObjectFit, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, StyledImage as _, div, img, point,
};
use gpui_component::{Icon, h_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::LinkStatus;
use chirpy_core::i18n::{self, Locale};
use chirpy_core::model::ChatKind;

use crate::scale::px;
use crate::theme::{Tokens, size};

/// `source` in the interface language. Named as the egui window's helper
/// is, so `scripts/l10n.py` finds every literal passed to it.
pub fn translated(locale: Locale, source: &'static str) -> SharedString {
    i18n::gettext(locale, source).into_owned().into()
}

/// Keyboard reach for anything clickable: a tab stop, announced as a
/// button, with a ring in the accent colour while the keyboard put focus
/// there. The ring is a shadow spread past the edge, so it moves nothing
/// around it; the control's own fill is painted over its inside, since a
/// shadow fills whatever it is under.
pub trait Reachable: StatefulInteractiveElement + Styled + Sized {
    /// For a control without a fill of its own: focused, it takes the
    /// hover colour.
    fn reachable(self, tokens: &Tokens) -> Self {
        self.reachable_on(tokens.muted, tokens)
    }

    /// For a control filled with `fill`.
    fn reachable_on(self, fill: Hsla, tokens: &Tokens) -> Self {
        // On an accent fill an accent ring would only make it look bigger.
        let ring = if fill == tokens.accent {
            tokens.foreground
        } else {
            tokens.accent
        };
        self.tab_index(0)
            .role(Role::Button)
            .focus_visible(move |style| {
                style.bg(fill).shadow(vec![BoxShadow {
                    color: ring,
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(2.),
                    inset: false,
                }])
            })
    }

    /// Names an icon-only control twice: in its tooltip for the pointer and
    /// to screen readers.
    fn labelled(self, label: SharedString) -> Self {
        self.aria_label(label.clone()).tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(label.clone()).build(window, cx)
        })
    }
}

impl<E: StatefulInteractiveElement + Styled> Reachable for E {}

pub fn row_frame(id: SharedString, active: bool, tokens: &Tokens) -> gpui::Stateful<gpui::Div> {
    h_flex()
        .id(id)
        .reachable_on(
            if active {
                tokens.selected
            } else {
                tokens.muted
            },
            tokens,
        )
        .min_h(size::nav_row())
        .px(px(8.))
        .gap(px(10.))
        .rounded(size::radius())
        .cursor_pointer()
        .when(active, |row| row.bg(tokens.selected))
        .when(!active, |row| row.hover(|style| style.bg(tokens.muted)))
}

/// A thin line between groups of rows.
pub fn rule(tokens: &Tokens) -> gpui::Div {
    div().flex_shrink_0().h(px(1.)).bg(tokens.border)
}

pub fn section(text: SharedString, tokens: &Tokens) -> impl IntoElement {
    div()
        .pt(px(12.))
        .pb(px(4.))
        .px(px(8.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tokens.muted_foreground)
        .child(text)
}

pub fn icon_of(name: IconName, color: Hsla) -> Icon {
    Icon::empty()
        .path(name.path())
        .text_color(color)
        .size(px(16.))
}

pub fn count_text(count: usize, tokens: &Tokens) -> impl IntoElement {
    div()
        .text_size(size::meta())
        .text_color(tokens.muted_foreground)
        .child(count.to_string())
}

pub fn badge(count: usize, tokens: &Tokens) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .min_w(px(18.))
        .h(px(18.))
        .px(px(5.))
        .rounded_full()
        .bg(tokens.accent)
        .text_color(tokens.accent_foreground)
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .flex()
        .items_center()
        .justify_center()
        .child(if count > 99 {
            "99+".to_string()
        } else {
            count.to_string()
        })
}

pub fn dot(color: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top(px(2.))
        .right(px(2.))
        .size(px(8.))
        .rounded_full()
        .bg(color)
}

pub fn shortcut(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{key}")
    } else {
        format!("Ctrl+{key}")
    }
}

/// An avatar showing `picture` when there is one, else the initials (or a
/// group's icon) on a colour of the name's own.
pub fn avatar_with(
    picture: Option<PathBuf>,
    name: &str,
    kind: ChatKind,
    tokens: &Tokens,
) -> impl IntoElement {
    avatar_sized(picture, name, kind, AVATAR, tokens)
}

/// The side of an avatar in lists and headers.
pub const AVATAR: f32 = 40.;

/// [`avatar_with`] at `side` points: its initials and icon grow with it.
pub fn avatar_sized(
    picture: Option<PathBuf>,
    name: &str,
    kind: ChatKind,
    side: f32,
    tokens: &Tokens,
) -> impl IntoElement {
    // The core gives degrees; gpui wants a turn.
    let hue = chirpy_core::util::hue(name) / 360.;
    let background = gpui::hsla(hue, 0.35, if tokens.dark { 0.28 } else { 0.86 }, 1.);
    let grown = side / AVATAR;
    div()
        .size(px(side))
        .flex_shrink_0()
        .rounded_full()
        .bg(background)
        .flex()
        .items_center()
        .justify_center()
        .text_size(size::meta() * grown)
        .font_weight(FontWeight::SEMIBOLD)
        .map(|avatar| match (picture, kind) {
            (Some(path), _) => avatar.child(picture_fill(path)),
            (None, ChatKind::Group) => {
                avatar.child(icon_of(IconName::Users, tokens.foreground).size(px(16. * grown)))
            }
            (None, _) => avatar.child(chirpy_core::util::initials(name)),
        })
}

/// A profile picture filling its round frame.
fn picture_fill(path: PathBuf) -> impl IntoElement {
    img(path)
        .size_full()
        .rounded_full()
        .object_fit(ObjectFit::Cover)
}

pub fn account_avatar(
    name: &str,
    picture: Option<PathBuf>,
    tint: Hsla,
    status: Option<&LinkStatus>,
    tokens: &Tokens,
) -> impl IntoElement {
    let status_color = match status {
        Some(LinkStatus::Connected) => Some(tokens.accent),
        Some(LinkStatus::Connecting | LinkStatus::Disconnected { .. } | LinkStatus::Starting) => {
            Some(tokens.warning)
        }
        _ => None,
    };
    let circle = div()
        .size_full()
        .rounded_full()
        .border_2()
        .border_color(tint)
        .bg(tokens.muted)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .map(|avatar| match picture {
            Some(path) => avatar.child(picture_fill(path)),
            None => avatar.child(chirpy_core::util::initials(name)),
        });
    // The dot is the circle's sibling, not its child: a border paints after
    // the children it frames, so the ring would cross a dot inside it.
    div()
        .relative()
        .size(px(32.))
        .flex_shrink_0()
        .child(circle)
        .when_some(status_color, |avatar, color| {
            avatar.child(
                div()
                    .absolute()
                    .bottom(px(-2.))
                    .right(px(-2.))
                    .size(px(10.))
                    .rounded_full()
                    .border_2()
                    .border_color(tokens.panel)
                    .bg(color),
            )
        })
}

pub fn account_chip(name: String, tint: Hsla, tokens: &Tokens) -> impl IntoElement {
    h_flex()
        .flex_shrink_0()
        .gap(px(4.))
        .px(px(6.))
        .h(px(18.))
        .rounded_full()
        .border_1()
        .border_color(tokens.border)
        .text_size(px(11.))
        .text_color(tokens.muted_foreground)
        .child(div().size(px(6.)).rounded_full().bg(tint))
        .child(name)
}

/// A text on one line, its line breaks and runs of spaces made single
/// spaces, for a row that shows a preview.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `#rrggbb` as a colour.
pub fn hex(value: &str) -> Option<Hsla> {
    let digits = value.strip_prefix('#')?;
    let number = u32::from_str_radix(digits, 16).ok()?;
    (digits.len() == 6).then(|| gpui::rgb(number).into())
}

/// How a [`button`] looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Filled with the primary colour: the step forward.
    Primary,
    /// Outlined: everything else.
    Plain,
    /// Outlined, in the warning colour: undoes something for good.
    Danger,
}

/// A text button.
pub fn button(
    id: impl Into<SharedString>,
    label: SharedString,
    look: Look,
    tokens: &Tokens,
) -> gpui::Stateful<gpui::Div> {
    let (background, text, border) = match look {
        Look::Primary => (tokens.primary, tokens.primary_foreground, tokens.primary),
        Look::Plain => (tokens.panel, tokens.foreground, tokens.border),
        Look::Danger => (tokens.panel, tokens.warning, tokens.border),
    };
    let hover = tokens.muted;
    h_flex()
        .id(id.into())
        .reachable_on(background, tokens)
        .h(px(32.))
        .px(px(12.))
        .flex_shrink_0()
        .justify_center()
        .rounded(size::radius())
        .border_1()
        .border_color(border)
        .bg(background)
        .text_color(text)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(look != Look::Primary, |button| {
            button.hover(move |style| style.bg(hover))
        })
        .when(look == Look::Primary, |button| {
            button.hover(|style| style.opacity(0.9))
        })
        .child(label)
}

/// A QR code, drawn module by module on a white plate with its quiet zone,
/// whatever the theme: phones read dark modules on light. `None` when the
/// payload does not fit a QR code. The payload is never logged.
pub fn qr(payload: &str, side: gpui::Pixels) -> Option<impl IntoElement> {
    let code = qrcode::QrCode::new(payload.as_bytes()).ok()?;
    let width = code.width();
    let dark: Vec<bool> = code
        .to_colors()
        .into_iter()
        .map(|color| color == qrcode::Color::Dark)
        .collect();
    let quiet = 4;
    let modules = width + 2 * quiet;
    Some(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let unit = bounds.size.width.min(bounds.size.height) / modules as f32;
                window.paint_quad(gpui::fill(bounds, gpui::white()));
                for (index, _) in dark.iter().enumerate().filter(|(_, dark)| **dark) {
                    let (x, y) = (index % width + quiet, index / width + quiet);
                    let origin = bounds.origin + gpui::point(unit * x as f32, unit * y as f32);
                    // A hair over one unit, so neighbours leave no seam.
                    let module = gpui::size(unit + px(0.5), unit + px(0.5));
                    window.paint_quad(gpui::fill(gpui::Bounds::new(origin, module), gpui::black()));
                }
            },
        )
        .size(side)
        .flex_shrink_0(),
    )
}

/// A link status in a few words.
pub fn link_status(locale: Locale, status: Option<&LinkStatus>) -> SharedString {
    match status {
        Some(LinkStatus::Connected) => translated(locale, "Connected"),
        Some(LinkStatus::Connecting) | Some(LinkStatus::Starting) | None => {
            translated(locale, "Connecting…")
        }
        Some(LinkStatus::Disconnected { .. }) => translated(locale, "Reconnecting…"),
        Some(LinkStatus::Unlinked { .. }) => translated(locale, "Waiting to be linked"),
        Some(LinkStatus::LoggedOut) => translated(locale, "Unlinked by the phone"),
        Some(LinkStatus::Failed(_)) => translated(locale, "Could not connect"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pairing_payload_makes_a_qr_and_an_oversized_one_does_not() {
        assert!(
            qr(
                "2@made-up-ref,made-up-key,made-up-identity,made-up-adv",
                px(200.)
            )
            .is_some()
        );
        assert!(qr(&"x".repeat(8000), px(200.)).is_none());
    }

    #[test]
    fn a_preview_keeps_to_one_line() {
        assert_eq!(
            one_line("Looks good\n  second line "),
            "Looks good second line"
        );
    }

    #[test]
    fn label_colours_parse_and_bad_ones_do_not() {
        assert!(hex("#22c55e").is_some());
        assert!(hex("22c55e").is_none());
        assert!(hex("#22c").is_none());
        assert!(hex("#zzzzzz").is_none());
    }
}
