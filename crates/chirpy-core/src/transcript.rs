//! The phone's sharing format for copied messages: one line each,
//! `[22:41, 8/18/2026] Ada: message`, with a marker for what is not text
//! (`[photo]`), the quote and the reactions after it. Both windows copy
//! whole messages through here; names come from the caller, since only the
//! window knows how it names people.

use std::collections::HashSet;

use crate::model::{Content, Message};
use crate::text_markup::{self, Mention};

/// The pieces of a message's transcript line around its body.
#[derive(Clone, Debug, Default)]
pub struct Parts {
    /// `[time, date] Name: `.
    pub header: String,
    /// What a non-text message is, such as `[photo]`.
    pub marker: Option<String>,
    /// The reactions, such as ` (❤️ Roberta)`; empty when there are none.
    pub reactions: String,
    /// The reply context: `(replying to Roberta: "…")`.
    pub quote: Option<String>,
}

impl Parts {
    /// The whole line, with `body` as the message's text.
    pub fn line(&self, body: &str) -> String {
        line(
            &self.header,
            self.quote.as_deref(),
            self.marker.as_deref(),
            body,
            &self.reactions,
        )
    }
}

/// Puts a transcript line's pieces together.
pub fn line(
    header: &str,
    quote: Option<&str>,
    marker: Option<&str>,
    body: &str,
    reactions: &str,
) -> String {
    let mut line = header.to_owned();
    if let Some(quote) = quote {
        line.push_str(quote);
        line.push(' ');
    }
    if let Some(marker) = marker {
        line.push_str(marker);
        if !body.is_empty() {
            line.push(' ');
        }
    }
    line.push_str(body);
    line.push_str(reactions);
    line
}

/// How a copied transcript names us: our profile name, or `you` (the
/// interface's word) while we have none.
pub fn own_name(profile_name: Option<&str>, you: &str) -> String {
    profile_name
        .filter(|name| !name.is_empty())
        .unwrap_or(you)
        .to_owned()
}

/// The header, marker, reactions and quote of `message`. `names_or` names a
/// person from their id and the name the message carried; `mention_names`
/// names an id inside text, our own included.
pub fn parts(
    message: &Message,
    names_or: &dyn Fn(&str, Option<&str>) -> String,
    mention_names: &dyn Fn(&str) -> String,
) -> Parts {
    let who = if message.from_me {
        mention_names(&message.sender)
    } else {
        names_or(&message.sender, message.sender_name.as_deref())
    };
    let marker = match &message.content {
        Content::Image { .. } => Some("[photo]".to_owned()),
        Content::Video { gif: true, .. } => Some("[GIF]".to_owned()),
        Content::Video { .. } => Some("[video]".to_owned()),
        Content::Audio {
            voice_note: true,
            seconds,
            ..
        } => Some(match seconds {
            Some(seconds) => format!("[voice message, {}]", crate::util::duration(*seconds)),
            None => "[voice message]".to_owned(),
        }),
        Content::Audio { .. } => Some("[audio]".to_owned()),
        Content::Document { file_name, .. } => Some(format!("[document: {file_name}]")),
        Content::Sticker { .. } => Some("[sticker]".to_owned()),
        Content::Location { .. } => Some("[location]".to_owned()),
        Content::LiveLocation { ended, .. } => Some(
            if *ended {
                "[live location ended]"
            } else {
                "[live location]"
            }
            .to_owned(),
        ),
        Content::Contact { display_name, .. } => Some(format!("[contact: {display_name}]")),
        Content::StickerPack { name, .. } => Some(format!("[sticker pack: {name}]")),
        Content::Poll { question, .. } => Some(format!("[poll: {question}]")),
        Content::Interactive {
            card: Some(card), ..
        } if card.image.is_some() || card.carousel.iter().any(|card| card.image.is_some()) => {
            Some("[photo]".to_owned())
        }
        _ => None,
    };
    let reactions = if message.reactions.is_empty() {
        String::new()
    } else {
        let listed: Vec<String> = message
            .reactions
            .iter()
            .map(|reaction| format!("{} {}", reaction.emoji, names_or(&reaction.sender, None)))
            .collect();
        format!(" ({})", listed.join(", "))
    };
    let quote = message.quoted.as_ref().map(|quoted| {
        let name = quoted
            .sender_name
            .clone()
            .unwrap_or_else(|| names_or(&quoted.sender, None));
        let mentions: Vec<Mention> = quoted
            .mentions
            .iter()
            .map(|mention| Mention {
                user: mention.user.clone(),
                name: mention_names(&mention.id),
            })
            .collect();
        let summary = text_markup::plain(&quoted.summary, &mentions);
        let short: String = summary.chars().take(48).collect();
        let cut = if summary.chars().count() > 48 {
            "…"
        } else {
            ""
        };
        format!("(replying to {name}: \"{short}{cut}\")")
    });
    Parts {
        header: format!("[{}] {}: ", crate::util::copy_stamp(message.timestamp), who),
        marker,
        reactions,
        quote,
    }
}

/// The text of the `selected` messages, one line each in the order of
/// `messages` rather than the order they were picked; `None` when none of
/// them is loaded.
pub fn selected_text(
    messages: &[Message],
    selected: &[String],
    names_or: &dyn Fn(&str, Option<&str>) -> String,
    mention_names: &dyn Fn(&str) -> String,
) -> Option<String> {
    let selected: HashSet<&str> = selected.iter().map(String::as_str).collect();
    let lines: Vec<String> = messages
        .iter()
        .filter(|message| selected.contains(message.id.as_str()))
        .map(|message| {
            let text = match &message.content {
                Content::Text { text, .. } | Content::Interactive { text, .. } => text.as_str(),
                Content::Image { caption, .. }
                | Content::Video { caption, .. }
                | Content::Document { caption, .. }
                | Content::StickerPack { caption, .. } => caption.as_deref().unwrap_or_default(),
                _ => "",
            };
            let mentions: Vec<Mention> = message
                .mentions
                .iter()
                .map(|mention| Mention {
                    user: mention.user.clone(),
                    name: mention_names(&mention.id),
                })
                .collect();
            let body = text_markup::plain(text, &mentions);
            let parts = parts(message, names_or, mention_names);
            // Content without a marker still needs a useful label.
            if body.is_empty() && parts.marker.is_none() {
                return parts.line(&message.content.full_summary());
            }
            parts.line(&body)
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Delivery;

    fn message(id: &str, from_me: bool, at: i64, content: Content) -> Message {
        Message {
            id: id.into(),
            chat: "chat".into(),
            sender: if from_me { "me" } else { "ada" }.into(),
            sender_name: None,
            from_me,
            timestamp: at,
            history_order: None,
            content,
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        }
    }

    #[test]
    fn a_copied_transcript_names_us_by_profile_name_else_you() {
        assert_eq!(own_name(Some("Alex Rivera"), "You"), "Alex Rivera");
        assert_eq!(own_name(Some(""), "You"), "You");
        assert_eq!(own_name(None, "You"), "You");
    }

    #[test]
    fn selected_messages_copy_one_line_each_in_chat_order() {
        let messages = [
            message("a", false, 1_700_000_000, Content::text("hello")),
            message("b", true, 1_700_000_060, Content::text("hi *there*")),
            message("c", false, 1_700_000_120, Content::text("not picked")),
        ];
        let names = |id: &str, _: Option<&str>| if id == "ada" { "Ada" } else { "?" }.to_owned();
        let mine = |_: &str| "Me".to_owned();
        let copied = selected_text(&messages, &["b".into(), "a".into()], &names, &mine).unwrap();
        let lines: Vec<&str> = copied.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with("] Ada: hello"), "{}", lines[0]);
        assert!(lines[1].ends_with("] Me: hi there"), "{}", lines[1]);
        assert!(lines[0].starts_with('['));
        assert_eq!(
            selected_text(&messages, &["zzz".into()], &names, &mine),
            None
        );
    }
}
