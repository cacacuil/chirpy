//! Quick replies and their sync with the phone.
//!
//! The phone's quick replies arrive as `QuickReplyUpdate`s from the `regular`
//! app-state collection; one made, edited or deleted here goes out through
//! `client.quick_replies()` and is filed only once WhatsApp accepts it. The
//! window only ever writes a reply's text into the composer: nothing here
//! sends a message.

use super::*;
use crate::model::QuickReply;

/// The milliseconds since the epoch now.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

/// A new reply's id: random, as the phone's are opaque.
fn new_id() -> String {
    format!("{:016x}", rand::random::<u64>())
}

impl Worker {
    /// Every quick reply, for the window.
    pub(super) fn emit_quick_replies(&self) {
        match self.archive.quick_replies() {
            Ok(replies) => self.emit(Event::QuickReplies(replies)),
            Err(error) => tracing::warn!("could not list quick replies: {error}"),
        }
    }

    /// A change from the phone.
    pub(super) fn quick_reply_update(&mut self, update: &wa_events::QuickReplyUpdate) {
        let action = &update.action;
        let at = update.timestamp.as_millis();
        let reply = (action.deleted != Some(true))
            .then(|| QuickReply {
                id: update.id.clone(),
                shortcut: QuickReply::clean_shortcut(action.shortcut.as_deref().unwrap_or("")),
                message: action.message.clone().unwrap_or_default(),
            })
            .filter(|reply| !reply.shortcut.is_empty() && !reply.message.is_empty());
        match self
            .archive
            .file_quick_reply(&update.id, reply.as_ref(), at)
        {
            Ok(true) => self.emit_quick_replies(),
            Ok(false) => {}
            Err(error) => tracing::warn!("could not file a quick reply: {error}"),
        }
    }

    /// Saves a reply on the phone; it is filed once WhatsApp accepts it.
    pub(super) fn save_quick_reply(
        &mut self,
        id: Option<String>,
        shortcut: String,
        message: String,
    ) {
        let shortcut = QuickReply::clean_shortcut(&shortcut);
        let message = message.trim().to_owned();
        if shortcut.is_empty() || message.is_empty() {
            return;
        }
        let Some(client) = self.connected_client() else {
            self.emit(Event::Error(
                crate::i18n::gettext(
                    self.locale,
                    "Connect this number to change its quick replies",
                )
                .into_owned(),
            ));
            return;
        };
        let reply = QuickReply {
            id: id.unwrap_or_else(new_id),
            shortcut,
            message,
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let at = now_ms();
            let accepted = client
                .quick_replies()
                .set_quick_reply(&reply.id, &reply.shortcut, &reply.message, Vec::new(), 0)
                .await
                .inspect_err(|error| tracing::warn!("a quick reply was not saved: {error}"))
                .is_ok();
            let _ = commands.send(Command::QuickReplyChanged {
                id: reply.id.clone(),
                reply: Some(reply),
                at,
                accepted,
            });
        });
    }

    /// Deletes a reply on the phone; it goes once WhatsApp accepts it.
    pub(super) fn delete_quick_reply(&mut self, id: String) {
        let Some(client) = self.connected_client() else {
            self.emit(Event::Error(
                crate::i18n::gettext(
                    self.locale,
                    "Connect this number to change its quick replies",
                )
                .into_owned(),
            ));
            return;
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let at = now_ms();
            let accepted = client
                .quick_replies()
                .delete_quick_reply(&id)
                .await
                .inspect_err(|error| tracing::warn!("a quick reply was not deleted: {error}"))
                .is_ok();
            let _ = commands.send(Command::QuickReplyChanged {
                id,
                reply: None,
                at,
                accepted,
            });
        });
    }

    /// WhatsApp's answer to a change made here.
    pub(super) fn quick_reply_changed(
        &mut self,
        id: String,
        reply: Option<QuickReply>,
        at: i64,
        accepted: bool,
    ) {
        if !accepted {
            self.emit(Event::Error(
                crate::i18n::gettext(
                    self.locale,
                    "WhatsApp did not accept the quick reply change",
                )
                .into_owned(),
            ));
            return;
        }
        match self.archive.file_quick_reply(&id, reply.as_ref(), at) {
            Ok(_) => self.emit_quick_replies(),
            Err(error) => tracing::warn!("could not file a quick reply: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phone_s_quick_replies_are_filed_and_a_deletion_removes_one() {
        let (mut worker, events, _, _) = super::super::receipt_tests::worker();
        let update = |deleted: bool, at: i64| {
            let mut action = wa::sync_action_value::QuickReplyAction::default();
            action.shortcut = Some("/hours".into());
            action.message = Some("Open 9 to 5".into());
            action.deleted = Some(deleted);
            wa_events::QuickReplyUpdate::builder()
                .id("1".to_owned())
                .timestamp(whatsapp_rust::wacore::time::from_millis(at).unwrap())
                .action(Box::new(action))
                .from_full_sync(false)
                .build()
        };
        worker.quick_reply_update(&update(false, 1_000));
        let Ok(Event::QuickReplies(replies)) = events.try_recv() else {
            panic!("the list goes to the window");
        };
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].shortcut, "hours");
        worker.quick_reply_update(&update(true, 2_000));
        assert!(matches!(events.try_recv(), Ok(Event::QuickReplies(list)) if list.is_empty()));
        // A replay of the older save does not bring it back.
        worker.quick_reply_update(&update(false, 1_000));
        assert!(events.try_recv().is_err());
    }
}
