//! Which emoji Chirpy offers, and how a picker or a `:` completion finds
//! them. The set stops at the newest emoji version the bundled font draws,
//! so nothing offered ever shows as an empty box; the search reads the
//! `emojis` crate's names and shortcodes plus Unicode CLDR keywords.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// The newest emoji version offered. It was the version the egui window's
/// bundled Noto Color Emoji drew in full (Emoji 18.0); the GPUI window draws
/// emoji with the system's font, and the cap keeps what is offered to what
/// current systems draw.
pub const BUNDLED_VERSION: emojis::EmojiVersion = emojis::EmojiVersion::new(18, 0);

/// How many completions `:` offers.
pub const COMPLETIONS: usize = 6;

/// Whether Chirpy offers this emoji in its pickers and completions. The
/// bundled font is asked last on every platform, so an emoji it draws has a
/// picture everywhere; one the `emojis` list knows before the font does
/// would show as an empty box, so it is left out.
pub fn offered(emoji: &emojis::Emoji) -> bool {
    emoji.emoji_version() <= BUNDLED_VERSION
}

/// Every emoji Chirpy offers, in the `emojis` list's order.
pub fn catalogue() -> impl Iterator<Item = &'static emojis::Emoji> + Clone {
    emojis::iter().filter(|emoji| offered(emoji))
}

/// The emoji `text` names, when Chirpy offers it: what a saved recent or
/// frequent emoji is checked against before a picker shows it.
pub fn lookup(text: &str) -> Option<&'static emojis::Emoji> {
    emojis::get(text).filter(|emoji| offered(emoji))
}

pub use emojis::Group;

/// Every group, in the order a picker lists them.
pub fn groups() -> impl Iterator<Item = Group> {
    Group::iter()
}

/// An emoji's English name, for a tooltip or a screen reader.
pub fn name(emoji: &str) -> Option<&'static str> {
    emojis::get(emoji).map(emojis::Emoji::name)
}

/// A group's English name, which the picker translates.
pub fn group_name(group: emojis::Group) -> &'static str {
    match group {
        emojis::Group::SmileysAndEmotion => "Smileys & Emotion",
        emojis::Group::PeopleAndBody => "People & Body",
        emojis::Group::AnimalsAndNature => "Animals & Nature",
        emojis::Group::FoodAndDrink => "Food & Drink",
        emojis::Group::TravelAndPlaces => "Travel & Places",
        emojis::Group::Activities => "Activities",
        emojis::Group::Objects => "Objects",
        emojis::Group::Symbols => "Symbols",
        emojis::Group::Flags => "Flags",
    }
}

/// The offered emoji of one group, in order.
pub fn group_emoji(group: emojis::Group) -> Vec<&'static str> {
    group
        .emojis()
        .filter(|emoji| offered(emoji))
        .map(|emoji| emoji.as_str())
        .collect()
}

/// The skin tones a picker offers, the default yellow first. Mixed tones
/// (two people of different tones) stay out: one choice cannot name both.
pub const TONES: [emojis::SkinTone; 6] = [
    emojis::SkinTone::Default,
    emojis::SkinTone::Light,
    emojis::SkinTone::MediumLight,
    emojis::SkinTone::Medium,
    emojis::SkinTone::MediumDark,
    emojis::SkinTone::Dark,
];

/// `emoji` in skin tone `tone` (an index into [`TONES`]) when it takes a
/// tone and that form is offered; anything else is left as it is.
pub fn toned(emoji: &'static str, tone: u8) -> &'static str {
    let Some(&tone) = TONES.get(usize::from(tone)) else {
        return emoji;
    };
    emojis::get(emoji)
        .and_then(|found| found.with_skin_tone(tone))
        .filter(|found| offered(found))
        .map_or(emoji, emojis::Emoji::as_str)
}

/// The saved `recent` emoji that are still offered, in the order saved.
pub fn usable_recent(recent: &[String]) -> Vec<&'static str> {
    recent
        .iter()
        .filter_map(|emoji| lookup(emoji).map(|emoji| emoji.as_str()))
        .collect()
}

/// An emoji's English search keywords from Unicode CLDR, lower case and
/// separated by " | ", or nothing for an emoji CLDR does not annotate.
/// `scripts/update-emoji-keywords.py` regenerates the data.
pub fn keywords(emoji: &emojis::Emoji) -> &'static str {
    static KEYWORDS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
        // The data names each emoji without its presentation selectors.
        let by_plain: HashMap<&str, &str> = include_str!("../../../assets/emoji/keywords-en.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
        emojis::iter()
            .filter_map(|emoji| {
                let plain = crate::sticker_search::plain(emoji.as_str());
                Some((emoji.as_str(), *by_plain.get(plain.as_str())?))
            })
            .collect()
    });
    KEYWORDS.get(emoji.as_str()).copied().unwrap_or_default()
}

/// The emoji a picker's search box finds for `query`: every word must be in
/// the name, a shortcode or a keyword (CLDR lists the words of a phrase as
/// separate keywords). Matches by name come first, in list order.
pub fn search(query: &str) -> Vec<&'static str> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<(bool, &'static str)> = catalogue()
        .filter_map(|emoji| {
            let name = emoji.name().to_lowercase();
            let named = |word: &str| {
                name.contains(word)
                    || emoji
                        .shortcodes()
                        .any(|code| code.to_lowercase().contains(word))
            };
            let keywords = keywords(emoji);
            let mut words = query.split_whitespace();
            let by_name = words.clone().all(named);
            let found = by_name || words.all(|word| named(word) || keywords.contains(word));
            found.then_some((by_name, emoji.as_str()))
        })
        .collect();
    found.sort_by_key(|(by_name, _)| !by_name);
    found.into_iter().map(|(_, emoji)| emoji).collect()
}

/// How well `query` (lower case) names `emoji` for a `:` completion; lower
/// is better, `None` is no match.
pub fn match_score(emoji: &emojis::Emoji, query: &str) -> Option<u8> {
    let name = emoji.name();
    let shortcodes = emoji.shortcodes();
    if shortcodes.clone().any(|code| code == query) {
        Some(0)
    } else if shortcodes.clone().any(|code| code.starts_with(query)) {
        Some(1)
    } else if name == query {
        Some(2)
    } else if name.starts_with(query)
        || name
            .split([' ', '-', '_'])
            .any(|word| word.starts_with(query))
    {
        Some(3)
    } else if shortcodes.clone().any(|code| code.contains(query)) {
        Some(4)
    } else if name.contains(query) {
        Some(5)
    } else {
        None
    }
}

/// Completions for `:query`: at most [`COMPLETIONS`], best match first. An
/// empty query offers the `recent` emoji, then the list's first. Each emoji
/// is offered once; a skin-tone-capable one such as 👍 reports
/// `Some(SkinTone::Default)` and is the only form `emojis::iter` yields.
pub fn complete(query: &str, recent: &[String]) -> Vec<&'static emojis::Emoji> {
    let query = query.to_lowercase();
    let mut seen = HashSet::new();
    if query.is_empty() {
        return recent
            .iter()
            .filter_map(|emoji| lookup(emoji))
            .chain(catalogue())
            .filter(|emoji| seen.insert(emoji.as_str()))
            .take(COMPLETIONS)
            .collect();
    }
    let mut found: Vec<_> = catalogue()
        .enumerate()
        .filter_map(|(order, emoji)| match_score(emoji, &query).map(|score| (score, order, emoji)))
        .collect();
    found.sort_by_key(|(score, order, _)| (*score, *order));
    found
        .into_iter()
        .filter(|(_, _, emoji)| seen.insert(emoji.as_str()))
        .take(COMPLETIONS)
        .map(|(_, _, emoji)| emoji)
        .collect()
}

/// The `:query` the cursor ends, as `(byte offset of the colon, query)`: a
/// colon that starts a word (so `10:30` is not one), followed by letters,
/// digits and `_ - +` up to `cursor`.
pub fn active_shortcode(text: &str, cursor: usize) -> Option<(usize, &str)> {
    let before = text.get(..cursor)?;
    let colon = before.rfind(':')?;
    let query = &before[colon + 1..];
    let starts_word = before[..colon]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    (starts_word
        && query
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '+')))
    .then_some((colon, query))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcodes_rank_ahead_of_name_matches() {
        let grinning = emojis::get("😀").expect("known emoji");
        assert_eq!(match_score(grinning, "grinning"), Some(0));
        assert_eq!(match_score(grinning, "grin"), Some(1));
        assert_eq!(match_score(grinning, "face"), Some(3));
        assert_eq!(match_score(grinning, "rocket"), None);
    }

    #[test]
    fn nothing_past_the_bundled_font_is_offered() {
        assert!(catalogue().all(|emoji| emoji.emoji_version() <= BUNDLED_VERSION));
        let newest = lookup("\u{1FAEB}").expect("an Emoji 18.0 face is offered");
        assert_eq!(newest.emoji_version(), BUNDLED_VERSION);
        assert!(lookup("not an emoji").is_none());
    }

    #[test]
    fn a_tone_changes_only_emoji_that_take_one() {
        assert_eq!(toned("👍", 3), "👍🏽");
        assert_eq!(toned("👍", 0), "👍");
        assert_eq!(toned("🚀", 3), "🚀");
        assert_eq!(toned("👍", 42), "👍");
        assert!(lookup(toned("👋", 5)).is_some());
    }

    #[test]
    fn completion_finds_skin_tone_capable_emoji_and_stops_at_a_few() {
        let offers = |query: &str, emoji: &str| {
            complete(query, &[])
                .iter()
                .any(|found| found.as_str() == emoji)
        };
        assert!(offers("pregnant", "🤰"));
        assert!(offers("thumbsup", "👍"));
        assert!(complete("face", &[]).len() <= COMPLETIONS);
        // An empty query starts from the recent ones.
        let recent = vec!["🚀".to_owned()];
        assert_eq!(complete("", &recent)[0].as_str(), "🚀");
    }

    #[test]
    fn search_finds_by_keyword_after_those_the_name_has() {
        let found = search("lol");
        assert!(found.contains(&"😂"));
        assert!(search("zzzz").is_empty());
        let love = search("love");
        let at = |emoji| love.iter().position(|found| *found == emoji).unwrap();
        assert!(at("🤟") < at("😍"), "{love:?}");
    }

    #[test]
    fn nearly_every_emoji_has_keywords() {
        let missing = catalogue()
            .filter(|emoji| keywords(emoji).is_empty())
            .count();
        assert!(missing < 20, "{missing} emoji without keywords");
    }

    #[test]
    fn a_shortcode_starts_a_word_and_ends_at_punctuation() {
        assert_eq!(active_shortcode("hello :gri", 10), Some((6, "gri")));
        assert_eq!(active_shortcode(":gri_ning", 9), Some((0, "gri_ning")));
        assert_eq!(active_shortcode("hello :gri ", 11), None);
        assert_eq!(active_shortcode("at 10:30", 8), None);
        assert_eq!(active_shortcode("hello gri", 9), None);
    }
}
