//! One chat's loaded messages, as any window keeps them.
//!
//! A chat's messages reach a window page by page ([`Event::Messages`]):
//! older pages from the archive, newer ones as they are filed, and on-demand
//! history that can refresh rows already shown. [`merge`] folds a page into
//! what is loaded, so every window orders and refreshes them the same way.
//!
//! [`Event::Messages`]: crate::backend::Event::Messages

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use crate::model::{Content, Delivery, Message};

/// How long WhatsApp lets the sender edit a text message.
pub const EDIT_WINDOW: Duration = Duration::from_secs(15 * 60);
/// How long WhatsApp lets the sender delete a message for everyone.
pub const REVOKE_WINDOW: Duration = Duration::from_secs(2 * 24 * 60 * 60);

/// Whether one of our text messages can still be edited at `now`.
pub fn can_edit(message: &Message, now: i64) -> bool {
    message.from_me
        && matches!(message.content, Content::Text { .. })
        && now - message.timestamp <= EDIT_WINDOW.as_secs() as i64
}

/// Whether "Message info" has receipts to show: one of our own messages that
/// was sent and has not been revoked.
pub fn has_message_info(message: &Message) -> bool {
    message.from_me
        && !matches!(message.content, Content::Revoked)
        && !matches!(
            message.status,
            Delivery::None | Delivery::Pending | Delivery::Failed
        )
}

/// The file name to suggest when saving an attachment: the sender's name for
/// documents, the cached file's name otherwise. Path separators are dropped so
/// a crafted name cannot point the dialog somewhere else, and invisible
/// controls so it cannot disguise its extension.
pub fn attachment_name(content: &Content, path: &Path) -> String {
    let name = match content {
        Content::Document { file_name, .. } if !file_name.trim().is_empty() => file_name.clone(),
        _ => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "attachment".to_owned()),
    };
    crate::safety::plain_file_name(&name).replace(['/', '\\'], "_")
}

/// A receipt time of zero or less is unknown, not the Unix epoch. Archives
/// filed before history receipts dropped it still hold a zero.
pub fn known_time(at: Option<i64>) -> Option<i64> {
    at.filter(|&at| at > 0)
}

/// Whether one of our messages can still be deleted for everyone at `now`.
pub fn can_revoke(message: &Message, now: i64) -> bool {
    message.from_me
        && !matches!(message.content, Content::Revoked)
        && now - message.timestamp <= REVOKE_WINDOW.as_secs() as i64
}

/// Whether a message can join a selection, matching `Worker::forward_job`.
pub fn can_select(content: &Content) -> bool {
    content.can_forward()
}

/// Adds the messages from `anchor` to `to` to a selection, in either
/// direction, keeping the chat's order and skipping content that cannot
/// be forwarded.
pub fn add_range(messages: &[Message], ids: &mut Vec<String>, anchor: &str, to: &str) {
    let position = |id: &str| messages.iter().position(|message| message.id == id);
    let (Some(from), Some(to)) = (position(anchor), position(to)) else {
        return;
    };
    let (from, to) = (from.min(to), from.max(to));
    for message in &messages[from..=to] {
        if can_select(&message.content) && !ids.contains(&message.id) {
            ids.push(message.id.clone());
        }
    }
    ids.sort_by_key(|id| position(id).unwrap_or(usize::MAX));
}

/// Checks every selected message's revoke eligibility with one scan of loaded history.
pub fn selection_can_revoke(messages: &[Message], selected: &[String], now: i64) -> bool {
    if selected.is_empty() {
        return false;
    }
    let mut remaining: std::collections::HashSet<&str> =
        selected.iter().map(String::as_str).collect();
    for message in messages {
        if remaining.remove(message.id.as_str()) {
            if !message.from_me
                || matches!(
                    message.content,
                    Content::Revoked | Content::DisappearingTimer { .. }
                )
                || now - message.timestamp > REVOKE_WINDOW.as_secs() as i64
            {
                return false;
            }
            if remaining.is_empty() {
                return true;
            }
        }
    }
    false
}

/// Folds `incoming` into `messages`, oldest first.
///
/// A message already loaded is replaced by its new copy, which can carry an
/// edit or the phone's order that the archive lacked, but a download in
/// flight or a file the fresh copy does not name is kept. `older` puts new
/// rows before the loaded ones when their times tie.
pub fn merge(messages: &mut Vec<Message>, incoming: Vec<Message>, older: bool) {
    let old_len = messages.len();
    let mut positions: HashMap<String, usize> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| (message.id.clone(), index))
        .collect();
    for message in incoming {
        match positions.get(&message.id) {
            Some(&index) => {
                let existing = &mut messages[index];
                let media = existing
                    .content
                    .media()
                    .map(|media| (media.state.clone(), media.path.clone()));
                *existing = message;
                // Keep downloads in flight and files absent from a freshly
                // classified copy. An incoming path takes precedence.
                if let (Some((state, path)), Some(media)) = (media, existing.content.media_mut())
                    && media.path.is_none()
                {
                    media.state = state;
                    media.path = path;
                }
            }
            None => {
                positions.insert(message.id.clone(), messages.len());
                messages.push(message);
            }
        }
    }
    if older {
        let added = messages.len() - old_len;
        messages.rotate_right(added);
    }
    sort(messages);
}

/// Orders `messages` by time, breaking ties by the phone's history order.
/// The sort is stable, so rows that still tie keep their places.
pub fn sort(messages: &mut [Message]) {
    messages.sort_by_key(|message| (message.timestamp, message.history_order.unwrap_or(i64::MAX)));
}

#[cfg(test)]
mod tests {
    #[test]
    fn saved_attachments_suggest_a_plain_file_name() {
        use crate::model::{Media, MediaState};
        let document = |file_name: &str| Content::Document {
            media: Media {
                mime: "application/pdf".into(),
                size: 1,
                width: None,
                height: None,
                album: None,
                path: None,
                state: MediaState::Idle,
            },
            file_name: file_name.into(),
            caption: None,
            pages: None,
        };
        let cached = Path::new("/cache/media/abc123.pdf");
        assert_eq!(attachment_name(&document("Notes.pdf"), cached), "Notes.pdf");
        assert_eq!(
            attachment_name(&document("../../.bashrc"), cached),
            ".._.._.bashrc"
        );
        assert_eq!(
            attachment_name(&document("invoice\u{202E}fdp.scr"), cached),
            "invoice_fdp.scr"
        );
        assert_eq!(attachment_name(&document("  "), cached), "abc123.pdf");
    }

    use super::*;
    use crate::model::{Content, Delivery};

    #[test]
    fn a_zero_receipt_time_is_unknown() {
        assert_eq!(known_time(Some(0)), None);
        assert_eq!(known_time(Some(-1)), None);
        assert_eq!(known_time(None), None);
        assert_eq!(known_time(Some(1_700_000_000)), Some(1_700_000_000));
    }

    #[test]
    fn only_our_sent_messages_have_receipts() {
        let mut one = message("a", 1, "hi");
        assert!(!has_message_info(&one));
        one.from_me = true;
        for (status, expected) in [
            (Delivery::None, false),
            (Delivery::Pending, false),
            (Delivery::Failed, false),
            (Delivery::Sent, true),
            (Delivery::Read, true),
        ] {
            one.status = status;
            assert_eq!(has_message_info(&one), expected, "{status:?}");
        }
        one.content = Content::Revoked;
        assert!(!has_message_info(&one));
    }

    fn message(id: &str, timestamp: i64, text: &str) -> Message {
        Message {
            id: id.into(),
            chat: "15550100011@s.whatsapp.net".into(),
            sender: "15550100011@s.whatsapp.net".into(),
            sender_name: None,
            from_me: false,
            timestamp,
            history_order: None,
            content: Content::Text {
                text: text.into(),
                preview: None,
            },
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

    fn ids(messages: &[Message]) -> Vec<&str> {
        messages.iter().map(|message| message.id.as_str()).collect()
    }

    #[test]
    fn pages_fold_in_order_and_a_newer_copy_replaces_the_old() {
        let mut loaded = Vec::new();
        merge(&mut loaded, vec![message("c", 30, "third")], false);
        merge(
            &mut loaded,
            vec![message("a", 10, "first"), message("b", 20, "second")],
            true,
        );
        merge(&mut loaded, vec![message("d", 40, "fourth")], false);
        assert_eq!(ids(&loaded), ["a", "b", "c", "d"]);

        let mut edited = message("b", 20, "second, edited");
        edited.edited = true;
        merge(&mut loaded, vec![edited], false);
        assert_eq!(ids(&loaded), ["a", "b", "c", "d"]);
        assert!(loaded[1].edited);
    }

    #[test]
    fn an_older_page_goes_before_rows_it_ties_with() {
        let mut loaded = vec![message("late", 10, "loaded first")];
        merge(&mut loaded, vec![message("early", 10, "older page")], true);
        assert_eq!(ids(&loaded), ["early", "late"]);
    }

    #[test]
    fn batch_revoke_requires_every_selected_message_to_be_eligible() {
        let now = crate::util::now();
        let first = Message {
            id: "first".into(),
            chat: "synthetic-chat".into(),
            sender: "me".into(),
            sender_name: None,
            from_me: true,
            timestamp: now,
            history_order: None,
            content: Content::text("Synthetic message"),
            status: Delivery::Sent,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        };
        let mut second = first.clone();
        second.id = "second".into();
        let selected = vec!["first".into(), "second".into()];
        assert!(selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.from_me = false;
        assert!(!selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.from_me = true;
        second.timestamp = now - REVOKE_WINDOW.as_secs() as i64 - 1;
        assert!(!selection_can_revoke(
            &[first.clone(), second.clone()],
            &selected,
            now
        ));
        second.timestamp = now;
        second.content = Content::Revoked;
        assert!(!selection_can_revoke(
            &[first.clone(), second],
            &selected,
            now
        ));
        assert!(!selection_can_revoke(&[first], &selected, now));
        assert!(!selection_can_revoke(&[], &[], now));
    }
}
