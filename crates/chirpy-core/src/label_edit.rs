//! Making, renaming and recolouring labels: the colours on offer and the
//! rules a name must meet, shared by every window.
//!
//! Labels are local to this computer: a name, a colour, and the chats that
//! wear them. They are not WhatsApp Business labels or WhatsApp lists.

use std::borrow::Cow;

use crate::i18n::{Locale, gettext, pgettext};
use crate::model::Label;

/// Colours offered when a label is made or edited.
pub const PRESET_COLORS: [&str; 10] = [
    "#3b82f6", "#22c55e", "#eab308", "#f97316", "#ef4444", "#ec4899", "#a855f7", "#14b8a6",
    "#64748b", "#0ea5e9",
];

/// The preset colour for the phone's colour number. WhatsApp numbers its
/// label colours; Chirpy draws them in its own ten, round and round.
pub fn color_of_index(index: i32) -> &'static str {
    PRESET_COLORS[index.rem_euclid(PRESET_COLORS.len() as i32) as usize]
}

/// The phone's colour number for a colour, its place among the presets
/// (the first for any other colour).
pub fn index_of_color(hex: &str) -> i32 {
    PRESET_COLORS
        .iter()
        .position(|preset| preset.eq_ignore_ascii_case(hex))
        .unwrap_or(0) as i32
}

/// The spoken name of a preset colour, for screen readers.
pub fn color_name(locale: Locale, hex: &str) -> Cow<'static, str> {
    match hex {
        "#3b82f6" => pgettext(locale, "label colour", "Blue"),
        "#22c55e" => pgettext(locale, "label colour", "Green"),
        "#eab308" => pgettext(locale, "label colour", "Yellow"),
        "#f97316" => pgettext(locale, "label colour", "Orange"),
        "#ef4444" => pgettext(locale, "label colour", "Red"),
        "#ec4899" => pgettext(locale, "label colour", "Pink"),
        "#a855f7" => pgettext(locale, "label colour", "Purple"),
        "#14b8a6" => pgettext(locale, "label colour", "Teal"),
        "#64748b" => pgettext(locale, "label colour", "Grey"),
        "#0ea5e9" => pgettext(locale, "label colour", "Sky blue"),
        _ => pgettext(locale, "label colour", "Colour"),
    }
}

/// The next preset colour after this one, so a click always changes something.
pub fn next_color(hex: &str) -> String {
    match PRESET_COLORS
        .iter()
        .position(|preset| preset.eq_ignore_ascii_case(hex))
    {
        Some(at) => PRESET_COLORS[(at + 1) % PRESET_COLORS.len()].to_owned(),
        // A colour that is not one of the presets steps onto the first one.
        None => PRESET_COLORS[0].to_owned(),
    }
}

/// Why a label name cannot be used, if it cannot. `except` is the label
/// being renamed, which may keep its own name.
pub fn name_refusal(
    locale: Locale,
    labels: &[Label],
    name: &str,
    except: Option<&str>,
) -> Option<String> {
    let taken = labels.iter().any(|label| {
        Some(label.id.as_str()) != except && label.name.to_lowercase() == name.to_lowercase()
    });
    taken.then(|| gettext(locale, "A label named “{name}” already exists.").replace("{name}", name))
}

/// Why a new label cannot be made, if it cannot: the most labels are kept,
/// and a name is used once.
pub fn create_refusal(locale: Locale, labels: &[Label], name: &str) -> Option<String> {
    if labels.len() >= crate::archive::LABEL_LIMIT {
        return Some(
            gettext(locale, "You have {limit} labels, the most Chirpy keeps.")
                .replace("{limit}", &crate::archive::LABEL_LIMIT.to_string()),
        );
    }
    name_refusal(locale, labels, name, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phones_colour_numbers_go_round_the_presets() {
        assert_eq!(color_of_index(0), PRESET_COLORS[0]);
        assert_eq!(color_of_index(13), PRESET_COLORS[3]);
        assert_eq!(color_of_index(-1), PRESET_COLORS[9]);
        for (index, preset) in PRESET_COLORS.iter().enumerate() {
            assert_eq!(index_of_color(preset), index as i32);
        }
        assert_eq!(index_of_color("#123456"), 0);
    }

    fn label(id: &str, name: &str) -> Label {
        Label {
            id: id.into(),
            name: name.into(),
            color_hex: PRESET_COLORS[0].into(),
            created_at: 0,
        }
    }

    #[test]
    fn a_click_walks_the_preset_colours() {
        assert_eq!(next_color(PRESET_COLORS[0]), PRESET_COLORS[1]);
        assert_eq!(
            next_color(PRESET_COLORS[PRESET_COLORS.len() - 1]),
            PRESET_COLORS[0]
        );
        assert_eq!(next_color("#ffffff"), PRESET_COLORS[0]);
    }

    #[test]
    fn every_preset_colour_has_a_name() {
        for hex in PRESET_COLORS {
            assert_ne!(color_name(Locale::English, hex), "Colour", "{hex}");
        }
    }

    #[test]
    fn a_name_is_used_once_and_a_label_may_keep_its_own() {
        let labels = [label("1", "Family"), label("2", "Work")];
        let refuse = |name, except| name_refusal(Locale::English, &labels, name, except);
        assert!(refuse("family", None).is_some(), "case does not matter");
        assert!(refuse("family", Some("1")).is_none(), "its own name");
        assert!(refuse("family", Some("2")).is_some());
        assert!(refuse("Friends", None).is_none());
    }

    #[test]
    fn the_twenty_first_label_is_refused() {
        let labels: Vec<Label> = (0..crate::archive::LABEL_LIMIT)
            .map(|n| label(&n.to_string(), &format!("L{n}")))
            .collect();
        assert!(create_refusal(Locale::English, &labels, "More").is_some());
        assert!(create_refusal(Locale::English, &labels[1..], "More").is_none());
    }
}
