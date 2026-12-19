//! Fluent catalogs, built into the binary and read on first use.
//!
//! Interfaces translate the same labels every frame, so a lookup must not
//! allocate: each translation is formatted once, kept for the life of the
//! process (a catalog's worth of strings at most), and handed out as
//! `&'static str` from then on.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use fluent_syntax::ast::{Expression, InlineExpression, Pattern, PatternElement};

use crate::Locale;

/// The catalog text of every language but English, whose messages are the
/// source strings themselves.
fn source(locale: Locale) -> Option<&'static str> {
    Some(match locale {
        Locale::English => return None,
        Locale::PortugueseBrazil => include_str!("../../../assets/locales/pt-BR/chirpy.ftl"),
        Locale::PortuguesePortugal => include_str!("../../../assets/locales/pt-PT/chirpy.ftl"),
        Locale::German => include_str!("../../../assets/locales/de/chirpy.ftl"),
        Locale::Spanish => include_str!("../../../assets/locales/es/chirpy.ftl"),
        Locale::Italian => include_str!("../../../assets/locales/it/chirpy.ftl"),
        Locale::French => include_str!("../../../assets/locales/fr/chirpy.ftl"),
        Locale::Russian => include_str!("../../../assets/locales/ru/chirpy.ftl"),
        Locale::ChineseSimplified => include_str!("../../../assets/locales/zh-Hans/chirpy.ftl"),
        Locale::ChineseTraditional => include_str!("../../../assets/locales/zh-Hant/chirpy.ftl"),
        Locale::Turkish => include_str!("../../../assets/locales/tr/chirpy.ftl"),
        Locale::Indonesian => include_str!("../../../assets/locales/id/chirpy.ftl"),
        Locale::Javanese => include_str!("../../../assets/locales/jv/chirpy.ftl"),
        Locale::Sundanese => include_str!("../../../assets/locales/su/chirpy.ftl"),
        Locale::Dutch => include_str!("../../../assets/locales/nl/chirpy.ftl"),
        Locale::Polish => include_str!("../../../assets/locales/pl/chirpy.ftl"),
    })
}

/// The English source messages, the template every catalog translates.
#[cfg(test)]
pub(crate) const ENGLISH: &str = include_str!("../../../assets/locales/en/chirpy.ftl");

type Bundle = FluentBundle<FluentResource>;

/// The language's bundle, parsed on first use; `None` for English.
fn bundle(locale: Locale) -> Option<&'static Bundle> {
    static BUNDLES: [OnceLock<Option<Bundle>>; Locale::ALL.len()] =
        [const { OnceLock::new() }; Locale::ALL.len()];
    let index = Locale::ALL.iter().position(|&each| each == locale)?;
    BUNDLES[index]
        .get_or_init(|| source(locale).map(|text| load(locale, text).0))
        .as_ref()
}

/// Parses `text` as `locale`'s bundle, with the errors found on the way. A
/// message that fails to parse is left out and falls back to English.
pub(crate) fn load(locale: Locale, text: &str) -> (Bundle, Vec<String>) {
    let mut errors = Vec::new();
    let resource = FluentResource::try_new(text.to_owned()).unwrap_or_else(|(resource, found)| {
        errors.extend(found.iter().map(|error| format!("{error:?}")));
        resource
    });
    let language = locale.tag().parse().unwrap_or_default();
    let mut bundle = FluentBundle::new_concurrent(vec![language]);
    // The text is laid out by the interface, which handles bidirectional
    // runs itself; isolation marks would end up in copied text.
    bundle.set_use_isolating(false);
    if let Err(found) = bundle.add_resource(resource) {
        errors.extend(found.iter().map(|error| format!("{error:?}")));
    }
    (bundle, errors)
}

/// The id a message is filed under in every catalog: up to four ASCII words
/// of the English source, then the 32-bit FNV-1a hash of the source (after
/// its context and a `\u{4}`, when it has one). `scripts/po2ftl.py` derives
/// the same ids.
pub fn message_id(context: Option<&str>, source: &str) -> String {
    let mut slug = String::new();
    let mut words = 0;
    let mut in_word = false;
    for c in source.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if !in_word {
                if words == 4 {
                    break;
                }
                if words > 0 {
                    slug.push('-');
                }
                words += 1;
                in_word = true;
            }
            slug.push(c);
        } else {
            in_word = false;
        }
    }
    if !slug.starts_with(|c: char| c.is_ascii_lowercase()) {
        slug = if slug.is_empty() {
            "m".into()
        } else {
            format!("m-{slug}")
        };
    }
    let mut hash: u32 = 0x811c_9dc5;
    let mut feed = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u32::from(byte);
            hash = hash.wrapping_mul(0x0100_0193);
        }
    };
    if let Some(context) = context {
        feed(context.as_bytes());
        feed(&[4]);
    }
    feed(source.as_bytes());
    format!("{slug}-{hash:08x}")
}

type Key = (Locale, Option<&'static str>, &'static str, Option<u8>);

/// The translation of `source` (in `context`, in plural `form`), or `None`
/// when the language has none.
pub(crate) fn lookup(
    locale: Locale,
    context: Option<&'static str>,
    source: &'static str,
    form: Option<u8>,
) -> Option<&'static str> {
    let bundle = bundle(locale)?;
    static FORMATTED: OnceLock<Mutex<HashMap<Key, Option<&'static str>>>> = OnceLock::new();
    let cache = FORMATTED.get_or_init(Default::default);
    let key = (locale, context, source, form);
    if let Some(found) = cache.lock().ok()?.get(&key) {
        return *found;
    }
    let formatted = format(bundle, &message_id(context, source), form)
        .map(|text| &*Box::leak(text.into_boxed_str()));
    cache.lock().ok()?.insert(key, formatted);
    formatted
}

/// Formats a message with its placeholders written back as the source spells
/// them (`{name}`, `{}`), for the caller to fill.
fn format(bundle: &Bundle, id: &str, form: Option<u8>) -> Option<String> {
    let pattern = bundle.get_message(id)?.value()?;
    let mut names = Vec::new();
    variables(pattern, &mut names);
    let mut args = FluentArgs::new();
    for name in names {
        let written = if name == "arg" {
            "{}".to_owned()
        } else {
            format!("{{{name}}}")
        };
        args.set(name, FluentValue::from(written));
    }
    if let Some(form) = form {
        args.set("form", FluentValue::from(form));
    }
    let mut errors = Vec::new();
    let text = bundle.format_pattern(pattern, Some(&args), &mut errors);
    errors.is_empty().then(|| text.into_owned())
}

/// The variables a pattern names, `$form` aside.
fn variables<'a>(pattern: &Pattern<&'a str>, names: &mut Vec<&'a str>) {
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            expression_variables(expression, names);
        }
    }
}

fn expression_variables<'a>(expression: &Expression<&'a str>, names: &mut Vec<&'a str>) {
    match expression {
        Expression::Inline(inline) => inline_variables(inline, names),
        Expression::Select { selector, variants } => {
            inline_variables(selector, names);
            for variant in variants {
                variables(&variant.value, names);
            }
        }
    }
}

fn inline_variables<'a>(inline: &InlineExpression<&'a str>, names: &mut Vec<&'a str>) {
    match inline {
        InlineExpression::VariableReference { id } if id.name != "form" => {
            if !names.contains(&id.name) {
                names.push(id.name);
            }
        }
        InlineExpression::Placeable { expression } => expression_variables(expression, names),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_match_the_converter() {
        // Values scripts/po2ftl.py wrote into the catalogs.
        assert_eq!(message_id(Some("mention"), "all"), "all-c2e7e516");
        assert_eq!(
            message_id(None, "Enter a name for the group."),
            "enter-a-name-for-bca58798"
        );
        assert!(message_id(None, "{}").starts_with("m-"));
    }

    #[test]
    fn every_catalog_parses_and_names_only_english_messages() {
        let (english, errors) = load(Locale::English, ENGLISH);
        assert!(errors.is_empty(), "en: {errors:?}");
        for locale in Locale::ALL {
            let Some(text) = source(locale) else {
                continue;
            };
            let (_, errors) = load(locale, text);
            assert!(errors.is_empty(), "{}: {errors:?}", locale.tag());
            let resource = FluentResource::try_new(text.to_owned()).unwrap();
            for entry in resource.entries() {
                if let fluent_syntax::ast::Entry::Message(message) = entry {
                    assert!(
                        english.has_message(message.id.name),
                        "{}: {} is not an English message",
                        locale.tag(),
                        message.id.name
                    );
                }
            }
        }
    }

    #[test]
    fn placeholders_come_back_as_the_source_spells_them() {
        assert_eq!(
            crate::ngettext(Locale::Polish, "{} chat", "{} chats", 5),
            "{} czatów"
        );
        let names = lookup(
            Locale::Polish,
            None,
            "{names} could not be added to the group. Their privacy settings may not allow it.",
            None,
        );
        assert!(
            names.is_some_and(|text| text.contains("{names}")),
            "{names:?}"
        );
    }
}
