//! Mentioning everyone in a group, and spelling out mentions in forwards.
//!
//! The message body keeps the visible token `@all`. A localized word, such
//! as `@todos`, is only a way to type it: the composer rewrites that word to
//! `@all` when the sender is allowed to mention everyone. Bit 1 of
//! `ContextInfo.non_jid_mentions` is what notifies the group. The stored
//! mention id is [`ALL_ID`], which is not a JID.

use crate::i18n::{self, Locale};
use crate::model::MentionRef;

/// Visible token, without the `@`. Case-sensitive on the wire.
pub const ALL_USER: &str = "all";
/// Stored mention id. It has no `@`, so it is never parsed as a chat.
pub const ALL_ID: &str = "mention-all";
/// `non_jid_mentions` bit that notifies everyone.
pub const ALL_FLAG: u32 = 1;
/// At this size and below, every member who can post may mention everyone.
pub const OPEN_LIMIT: usize = 32;

/// The mention row stored for `@all`.
pub fn everyone_ref() -> MentionRef {
    MentionRef {
        user: ALL_USER.to_owned(),
        id: ALL_ID.to_owned(),
    }
}

/// Recognizes a stored everyone mention by its reserved id.
pub fn is_everyone(mention: &MentionRef) -> bool {
    mention.id == ALL_ID
}

/// Whether a stored mention names us, under any id we go by (`ours`: the
/// phone number and the privacy id), or everyone.
pub fn names_us(mention: &MentionRef, ours: &[&str]) -> bool {
    is_everyone(mention)
        || ours.contains(&mention.id.as_str())
        || ours
            .iter()
            .any(|id| id.split('@').next() == Some(mention.user.as_str()))
}

/// Whether a message mentions us or quotes one of ours: `ours` is the phone
/// number and the privacy id we go by.
pub fn addresses_us(message: &crate::model::Message, ours: &[&str]) -> bool {
    message
        .mentions
        .iter()
        .any(|mention| names_us(mention, ours))
        || message
            .quoted
            .as_ref()
            .is_some_and(|quoted| ours.contains(&quoted.sender.as_str()))
}

/// Appends the everyone mention once.
pub fn push_everyone(mentions: &mut Vec<MentionRef>) {
    if !mentions.iter().any(is_everyone) {
        mentions.push(everyone_ref());
    }
}

/// Appends [`ALL_ID`] once, beside real participant JIDs.
pub fn push_everyone_id(ids: &mut Vec<String>) {
    if !ids.iter().any(|id| id == ALL_ID) {
        ids.push(ALL_ID.to_owned());
    }
}

/// Whether the context requests an everyone notification.
pub fn flagged(bits: Option<u32>) -> bool {
    bits.is_some_and(|bits| bits & ALL_FLAG != 0)
}

/// Sets bit 1 without clearing any other bit.
pub fn with_flag(bits: Option<u32>) -> u32 {
    bits.unwrap_or(0) | ALL_FLAG
}

/// Clears bit 1. `None` stays `None`, and a zero result is dropped.
pub fn without_flag(bits: Option<u32>) -> Option<u32> {
    let cleared = bits.unwrap_or(0) & !ALL_FLAG;
    (cleared != 0).then_some(cleared)
}

/// One-word alias for the interface language. English is `all`.
///
/// A translation with a space, or an empty one, is ignored: the composer
/// would otherwise rewrite ordinary words.
pub fn everyone_alias(locale: Locale) -> String {
    // Translators: one word, no spaces. The word after @ that mentions everyone.
    let alias = i18n::pgettext(locale, "mention", "all");
    let alias = alias.trim();
    if alias.is_empty() || alias.chars().any(char::is_whitespace) {
        ALL_USER.to_owned()
    } else {
        alias.to_owned()
    }
}

/// Whether `text` contains the wire token `@all` on its own.
pub fn has_everyone_token(text: &str) -> bool {
    text.char_indices()
        .any(|(at, character)| character == '@' && everyone_token_end(text, at).is_some())
}

/// End byte of an `@all` token whose `@` is at `at`.
pub fn everyone_token_end(text: &str, at: usize) -> Option<usize> {
    token_end(text, at, ALL_USER, false)
}

/// Rewrites each bounded localized alias to `@all`.
///
/// The alias match ignores case (`@Todos` becomes `@all`). The English alias
/// does not rewrite `@ALL`: only the exact wire token counts. Returns whether
/// a real `@all` token is present afterwards.
pub fn rewrite_alias(text: &mut String, alias: &str) -> bool {
    let alias = alias.trim();
    if !alias.is_empty()
        && !alias.eq_ignore_ascii_case(ALL_USER)
        && !alias.chars().any(char::is_whitespace)
    {
        let mut out = String::with_capacity(text.len());
        let mut skip_until = 0;
        for (at, character) in text.char_indices() {
            if at < skip_until {
                continue;
            }
            if character == '@'
                && let Some(end) = token_end(text, at, alias, true)
            {
                out.push_str("@all");
                skip_until = end;
                continue;
            }
            out.push(character);
        }
        *text = out;
    }
    has_everyone_token(text)
}

/// Whether the composer query should offer everyone.
///
/// An empty query matches, and so does a prefix of `all` or of `alias`,
/// ignoring case and accents. A query of accents alone folds to nothing
/// and matches neither.
pub fn everyone_query_matches(query: &str, alias: &str) -> bool {
    let typed = query.trim().trim_start_matches('@');
    let query = crate::util::search_key(typed);
    if query.is_empty() {
        return typed.is_empty();
    }
    ALL_USER.starts_with(&query) || crate::util::search_key(alias).starts_with(&query)
}

/// Writes each `@<user>` token that names one of `names` (`user`, name) as
/// `@<name>`, for a forward, which carries no mentions: WhatsApp sends it
/// without them so nobody is tagged again, and the bare token would read as a
/// number or privacy id. The token is a whole run of digits after an `@`
/// that starts a mention, as the message view reads it. Other tokens,
/// `@all` among them, stay as they are.
pub fn spell_out(text: &str, names: &[(String, String)]) -> String {
    if names.is_empty() {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for (at, _) in text.match_indices('@') {
        if at < copied || !boundary_before(text, at) {
            continue;
        }
        let digits = text[at + 1..]
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(text.len() - at - 1);
        let user = &text[at + 1..at + 1 + digits];
        let Some((_, name)) = names
            .iter()
            .find(|(known, name)| !user.is_empty() && known == user && !name.is_empty())
        else {
            continue;
        };
        out.push_str(&text[copied..at]);
        out.push('@');
        out.push_str(name);
        copied = at + 1 + digits;
    }
    out.push_str(&text[copied..]);
    out
}

/// The `@` query the cursor is in, as `(byte offset of the @, query)`: the
/// nearest `@` before `cursor` that starts a mention (see the wire rule in
/// `boundary_before`), with no line break between. The query may hold
/// spaces, since names do.
pub fn active_query(text: &str, cursor: usize) -> Option<(usize, &str)> {
    let before = text.get(..cursor)?;
    let at = before.rfind('@')?;
    let query = &before[at + 1..];
    (!query.contains('\n') && boundary_before(text, at)).then_some((at, query))
}

/// Group members (`id`, shown name) matching the `@` `query`, in the order
/// given, with everyone first when `everyone` allows it and the query is a
/// prefix of `@all` or of `alias`. Our own id (`me`) is never offered.
pub fn candidates(
    members: &[(String, String)],
    me: Option<&str>,
    query: &str,
    everyone: bool,
    alias: &str,
) -> Vec<(String, String)> {
    let typed = query.trim();
    let needle = crate::util::search_key(typed);
    let digits: String = query.chars().filter(char::is_ascii_digit).collect();
    let mut found: Vec<(String, String)> = members
        .iter()
        .filter(|(id, name)| {
            if me == Some(id.as_str()) {
                return false;
            }
            if typed.is_empty() {
                return true;
            }
            // A query of accents alone folds to nothing and must not match everyone.
            (!needle.is_empty()
                && crate::util::search_key(name.trim_start_matches('~')).contains(&needle))
                || (!digits.is_empty()
                    && id
                        .split('@')
                        .next()
                        .is_some_and(|user| user.contains(&digits)))
        })
        .cloned()
        .collect();
    if everyone && everyone_query_matches(query, alias) {
        found.insert(0, (ALL_ID.to_owned(), ALL_USER.to_owned()));
    }
    found
}

/// Replaces the display-name mentions the person picked (`selected`) with
/// WhatsApp's `@user` tokens and returns the ids to mention. Only members of
/// `participants` count; a draft that already holds a member's wire token
/// keeps it. With `everyone`, a localized word becomes `@all`.
pub fn encode(
    mut text: String,
    participants: &[String],
    selected: Vec<crate::model::ComposerMention>,
    everyone: bool,
    alias: &str,
) -> (String, Vec<String>) {
    let mut mentions = Vec::new();
    for mention in selected {
        if !participants.iter().any(|id| id == &mention.id) {
            continue;
        }
        let Some(user) = mention.id.split('@').next().filter(|user| !user.is_empty()) else {
            continue;
        };
        let shown = format!("@{}", mention.name);
        if let Some(at) = find_named_mention(&text, &shown) {
            text.replace_range(at..at + shown.len(), &format!("@{user}"));
            if !mentions.contains(&mention.id) {
                mentions.push(mention.id);
            }
        }
    }
    // Preserve mentions in an edited draft that already contains wire
    // tokens, even when it did not originate in this composer session.
    for id in participants {
        let Some(user) = id.split('@').next().filter(|user| !user.is_empty()) else {
            continue;
        };
        if contains_mention_token(&text, user) && !mentions.contains(id) {
            mentions.push(id.clone());
        }
    }
    // A localized word is only a way to type the mention. The body that
    // goes out, and the bubble, keep the visible `@all` token. When this
    // chat cannot mention everyone, the typed word stays ordinary text.
    if everyone {
        rewrite_alias(&mut text, alias);
    }
    (text, mentions)
}

fn contains_mention_token(text: &str, user: &str) -> bool {
    let token = format!("@{user}");
    let mut rest = text;
    while let Some(at) = rest.find(&token) {
        let after = &rest[at + token.len()..];
        if after.chars().next().is_none_or(|c| !c.is_ascii_digit()) {
            return true;
        }
        rest = &rest[at + 1..];
    }
    false
}

fn find_named_mention(text: &str, token: &str) -> Option<usize> {
    text.match_indices(token).find_map(|(at, _)| {
        let after = &text[at + token.len()..];
        after
            .chars()
            .next()
            .is_none_or(|character| !character.is_alphanumeric())
            .then_some(at)
    })
}

fn token_end(text: &str, at: usize, token: &str, ignore_case: bool) -> Option<usize> {
    if !text.get(at..)?.starts_with('@') || !boundary_before(text, at) {
        return None;
    }
    let rest = text.get(at + 1..)?;
    let len = if ignore_case {
        starts_with_ignore_case(rest, token)?
    } else if rest.starts_with(token) {
        token.len()
    } else {
        return None;
    };
    let end = at + 1 + len;
    boundary_after(text, end).then_some(end)
}

/// Characters that keep an `@` from starting a mention, matching the wire
/// rule: ASCII letters and digits, plus `_ @ . + -`.
fn boundary_before(text: &str, at: usize) -> bool {
    text[..at].chars().next_back().is_none_or(|prev| {
        !prev.is_ascii_alphanumeric() && !matches!(prev, '_' | '@' | '.' | '+' | '-')
    })
}

/// A following letter, digit, or `_` continues the token, so `@alligator`
/// and `@all_more` stay ordinary text. Other scripts count too, which keeps
/// a localized word from swallowing the next character.
fn boundary_after(text: &str, end: usize) -> bool {
    text[end..]
        .chars()
        .next()
        .is_none_or(|next| next != '_' && !next.is_alphanumeric())
}

fn starts_with_ignore_case(text: &str, alias: &str) -> Option<usize> {
    let mut chars = text.chars();
    let mut bytes = 0;
    for expected in alias.chars() {
        let found = chars.next()?;
        if !same_letter(expected, found) {
            return None;
        }
        bytes += found.len_utf8();
    }
    Some(bytes)
}

fn same_letter(left: char, right: char) -> bool {
    left == right || left.to_lowercase().eq(right.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_is_the_text_after_the_last_mention_start() {
        assert_eq!(active_query("hi @Mi", 6), Some((3, "Mi")));
        assert_eq!(active_query("hi @", 4), Some((3, "")));
        assert_eq!(active_query("mail@x", 6), None);
        assert_eq!(active_query("hi @a\nb", 8), None);
        assert_eq!(active_query("hi @Mira Ex", 11), Some((3, "Mira Ex")));
        assert_eq!(active_query("nothing", 7), None);
    }

    #[test]
    fn candidates_skip_us_and_offer_everyone_first() {
        let members = vec![
            ("1@s.whatsapp.net".to_owned(), "Ada".to_owned()),
            ("2@s.whatsapp.net".to_owned(), "~Alan".to_owned()),
            ("3@s.whatsapp.net".to_owned(), "You".to_owned()),
        ];
        let found = candidates(&members, Some("3@s.whatsapp.net"), "a", true, "all");
        let ids: Vec<&str> = found.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, [ALL_ID, "1@s.whatsapp.net", "2@s.whatsapp.net"]);
        let found = candidates(&members, None, "al", false, "all");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, "~Alan");
        assert!(candidates(&members, None, "zz", true, "all").is_empty());
    }

    #[test]
    fn picked_names_become_wire_tokens() {
        let people = vec!["491701111111@s.whatsapp.net".to_owned()];
        let picked = vec![crate::model::ComposerMention {
            id: people[0].clone(),
            name: "Mira Example".into(),
        }];
        let (text, ids) = encode("hi @Mira Example!".into(), &people, picked, false, "all");
        assert_eq!(text, "hi @491701111111!");
        assert_eq!(ids, people);
        // A person who is not in the group is left as typed.
        let stranger = vec![crate::model::ComposerMention {
            id: "9@s.whatsapp.net".into(),
            name: "Zed".into(),
        }];
        let (text, ids) = encode("hi @Zed".into(), &people, stranger, false, "all");
        assert_eq!(text, "hi @Zed");
        assert!(ids.is_empty());
        // The localized word turns into the wire token only when allowed.
        let (text, _) = encode("oi @todos".into(), &people, vec![], true, "todos");
        assert_eq!(text, "oi @all");
        let (text, _) = encode("oi @todos".into(), &people, vec![], false, "todos");
        assert_eq!(text, "oi @todos");
    }

    #[test]
    fn a_forward_spells_out_the_people_it_names() {
        let names = [
            ("100000000001".to_owned(), "Ada Lovelace".to_owned()),
            ("4915700000002".to_owned(), "+49 157 00000002".to_owned()),
        ];
        assert_eq!(
            spell_out("@100000000001 and (@4915700000002), see @all", &names),
            "@Ada Lovelace and (@+49 157 00000002), see @all"
        );
        // Only a whole token that starts a mention, and only a known one.
        assert_eq!(
            spell_out(
                "@1000000000012 a@100000000001 @999999999 @100000000001.",
                &names
            ),
            "@1000000000012 a@100000000001 @999999999 @Ada Lovelace."
        );
        assert_eq!(spell_out("@", &names), "@");
        assert_eq!(spell_out("@100000000001", &[]), "@100000000001");
    }

    #[test]
    fn the_wire_token_is_a_whole_word() {
        assert!(has_everyone_token("Hello @all"));
        assert!(has_everyone_token("@all"));
        assert!(has_everyone_token("(@all)"));
        assert!(has_everyone_token("see @all."));
        assert!(!has_everyone_token("@alligator"));
        assert!(!has_everyone_token("mail@all.com"));
        assert!(!has_everyone_token("me@all.com"));
        assert!(!has_everyone_token("@all_"));
        assert!(!has_everyone_token("@all1"));
        assert!(!has_everyone_token(".@all"));
        assert!(!has_everyone_token("@ALL"));
        assert!(!has_everyone_token("@All"));
    }

    #[test]
    fn a_localized_alias_becomes_the_wire_token() {
        let mut text = "oi @todos e @Todos, nao mail@todos.com nem @todosX".to_owned();
        assert!(rewrite_alias(&mut text, "todos"));
        assert_eq!(text, "oi @all e @all, nao mail@todos.com nem @todosX");

        let mut english = "@ALL stays, and so does @todos".to_owned();
        assert!(!rewrite_alias(&mut english, "all"));
        assert_eq!(english, "@ALL stays, and so does @todos");

        let mut already = "ping @all".to_owned();
        assert!(rewrite_alias(&mut already, "todos"));
        assert_eq!(already, "ping @all");
    }

    #[test]
    fn the_picker_query_matches_either_word() {
        assert!(everyone_query_matches("", "todos"));
        assert!(everyone_query_matches("a", "todos"));
        assert!(everyone_query_matches("all", "todos"));
        assert!(everyone_query_matches("t", "todos"));
        assert!(everyone_query_matches("Todos", "todos"));
        assert!(everyone_query_matches("@to", "todos"));
        assert!(!everyone_query_matches("tom", "todos"));
        assert!(!everyone_query_matches("todosa", "todos"));
        assert!(everyone_query_matches("tó", "todos"));
        assert!(everyone_query_matches("ev", "Évery"));
        assert!(!everyone_query_matches("\u{301}", "todos"));
        assert!(everyone_query_matches("所", "所有人"));
        assert!(!everyone_query_matches("人", "所有人"));
    }

    #[test]
    fn aliases_come_from_the_catalog() {
        assert_eq!(everyone_alias(Locale::English), "all");
        assert_eq!(everyone_alias(Locale::PortugueseBrazil), "todos");
        assert_eq!(everyone_alias(Locale::PortuguesePortugal), "todos");
        assert_eq!(everyone_alias(Locale::German), "alle");
        assert_eq!(everyone_alias(Locale::Spanish), "todos");
        assert_eq!(everyone_alias(Locale::Italian), "tutti");
        assert_eq!(everyone_alias(Locale::French), "tous");
        assert_eq!(everyone_alias(Locale::Russian), "все");
        assert_eq!(everyone_alias(Locale::ChineseSimplified), "所有人");
        assert_eq!(everyone_alias(Locale::ChineseTraditional), "所有人");
        assert_eq!(everyone_alias(Locale::Turkish), "herkes");
        assert_eq!(everyone_alias(Locale::Indonesian), "semua");
    }

    #[test]
    fn the_flag_keeps_other_bits() {
        assert_eq!(with_flag(None), 1);
        assert_eq!(with_flag(Some(2)), 3);
        assert_eq!(without_flag(Some(1)), None);
        assert_eq!(without_flag(Some(3)), Some(2));
        assert_eq!(without_flag(None), None);
        assert!(flagged(Some(1)));
        assert!(!flagged(Some(2)));
        assert!(!flagged(None));
    }
}
