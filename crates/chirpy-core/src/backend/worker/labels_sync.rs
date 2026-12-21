//! Chat labels and their sync with the phone: WhatsApp Business labels, and
//! the lists of a personal account, which travel the same way.
//!
//! The phone's labels and the chats they are on arrive as `LabelEditUpdate`
//! and `LabelAssociationUpdate`s from the `regular` app-state collection and
//! are filed in the archive. A change made here is filed at once, so labels
//! work offline, and told to the phone through `client.labels()` when the
//! number is connected. A label made here gets a `label-` id until the phone
//! has it: the next connection writes it there under a free number
//! (`push_new_labels`), with its chats, and `Command::LabelPushed` gives it
//! that id. The phone's system lists (Unread, Groups, Favorites and the like)
//! are not labels and are left alone.

use super::*;
use crate::archive::made_here;
use crate::label_edit::{color_of_index, index_of_color};
use crate::model::Label;
use whatsapp_rust::{ChatLabel, ChatLabelChange};

use wa::sync_action_value::label_edit_action::ListType;

/// The phone's list types that are labels: none given (older business
/// labels), the business's predefined ones, and ones the person made.
const LABEL_TYPES: [ListType; 3] = [ListType::None, ListType::Predefined, ListType::Custom];

impl Worker {
    /// A label made, changed or deleted on the phone.
    pub(super) fn label_edit_update(&mut self, update: &wa_events::LabelEditUpdate) {
        let action = &update.action;
        let id = update.label_id.as_str();
        let is_label = action.r#type.is_none_or(|kind| LABEL_TYPES.contains(&kind));
        if action.deleted == Some(true) || !is_label {
            return self.forget_label(id);
        }
        let name = action.name.as_deref().unwrap_or_default();
        let color = color_of_index(action.color.unwrap_or(0));
        let created_at = update.timestamp.as_millis() / 1000;
        match self.archive.file_label(id, name, color, created_at) {
            Ok(true) => {
                self.emit_labels();
                self.emit_chats_wearing(id);
            }
            Ok(false) => {}
            Err(error) => tracing::warn!("could not file a label: {error}"),
        }
    }

    /// A label put on a chat or taken off it on the phone.
    pub(super) fn label_association_update(&mut self, update: &wa_events::LabelAssociationUpdate) {
        let chat = self.canonical(&update.chat_jid);
        let on = update.action.labeled == Some(true);
        match self.archive.file_chat_label(&chat, &update.label_id, on) {
            Ok(true) => self.emit_chat(&chat),
            Ok(false) => {}
            Err(error) => tracing::warn!("could not file a chat's label: {error}"),
        }
    }

    /// Takes a label away, from the chats that wore it too.
    fn forget_label(&mut self, id: &str) {
        let chats = self.archive.chats_with_label(id).unwrap_or_default();
        match self.archive.delete_label(id) {
            Ok(true) => {
                self.emit_labels();
                for chat in chats {
                    self.emit_chat(&chat);
                }
            }
            Ok(false) => {}
            Err(error) => tracing::warn!("could not delete a label: {error}"),
        }
    }

    /// Redraws every chat that wears the label.
    fn emit_chats_wearing(&self, id: &str) {
        for chat in self.archive.chats_with_label(id).unwrap_or_default() {
            self.emit_chat(&chat);
        }
    }

    /// Writes every label made here that the phone does not have yet, each
    /// with its chats, under a free number.
    pub(super) fn push_new_labels(&mut self) {
        let Some(client) = self.connected_client() else {
            return;
        };
        let labels = match self.archive.labels() {
            Ok(labels) => labels,
            Err(error) => return tracing::warn!("could not list labels: {error}"),
        };
        let new: Vec<(Label, Vec<Jid>)> = labels
            .into_iter()
            .filter(|label| made_here(&label.id) && !self.labels_pushing.contains(&label.id))
            .map(|label| {
                let chats = self
                    .archive
                    .chats_with_label(&label.id)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|chat| Self::jid_of(chat))
                    .collect();
                (label, chats)
            })
            .collect();
        if new.is_empty() {
            return;
        }
        self.labels_pushing
            .extend(new.iter().map(|(label, _)| label.id.clone()));
        tracing::info!("writing {} labels made here to the phone", new.len());
        let commands = self.commands.clone();
        let waker = self.waker.clone();
        tokio::spawn(async move {
            // One at a time, so each takes the next free number.
            for (label, chats) in new {
                let pushed = push_label(&client, &label, &chats).await;
                let _ = commands.send(Command::LabelPushed {
                    old: label.id.clone(),
                    new: pushed,
                    name: label.name,
                    color_hex: label.color_hex,
                });
                waker.wake();
            }
        });
    }

    /// The phone answered for a label made here: it has the id `new`, or
    /// nothing when it was not written (it is tried again next connection).
    pub(super) fn label_pushed(
        &mut self,
        old: String,
        new: Option<String>,
        name: String,
        color_hex: String,
    ) {
        self.labels_pushing.remove(&old);
        let Some(new) = new else {
            return;
        };
        if let Err(error) = self.archive.rename_label(&old, &new) {
            return tracing::warn!("could not give a label the phone's id: {error}");
        }
        self.emit_labels();
        self.emit_chats_wearing(&new);
        // Renamed here while it was being written: the phone gets the new name.
        let now = self
            .archive
            .labels()
            .unwrap_or_default()
            .into_iter()
            .find(|label| label.id == new);
        if let Some(label) = now.filter(|now| now.name != name || now.color_hex != color_hex) {
            self.tell_phone_label(label);
        }
    }

    /// Tells the phone a label's new name and colour.
    pub(super) fn tell_phone_label(&self, label: Label) {
        if made_here(&label.id) {
            return;
        }
        let Some(client) = self.connected_client() else {
            return;
        };
        tokio::spawn(async move {
            let written = async {
                let guard = client.labels().guard()?;
                let view = guard.view_all().await?;
                let mut phone = view
                    .label(&label.id)
                    .cloned()
                    .unwrap_or_else(|| ChatLabel::custom(label.id.clone(), label.name.clone()));
                phone.name = label.name.clone();
                phone.color = Some(index_of_color(&label.color_hex));
                guard.write_label(&phone).await
            }
            .await;
            if let Err(error) = written {
                tracing::warn!("could not change a label on the phone: {error}");
            }
        });
    }

    /// Tells the phone a label is gone.
    pub(super) fn tell_phone_label_deleted(&self, id: String) {
        if made_here(&id) {
            return;
        }
        let Some(client) = self.connected_client() else {
            return;
        };
        tokio::spawn(async move {
            let deleted = async { client.labels().guard()?.delete_label(&id).await }.await;
            if let Err(error) = deleted {
                tracing::warn!("could not delete a label on the phone: {error}");
            }
        });
    }

    /// Tells the phone which labels a chat gained and lost.
    pub(super) fn tell_phone_chat_labels(&self, chat: &str, before: &[String], after: &[String]) {
        let changes: Vec<(String, bool)> = after
            .iter()
            .filter(|id| !before.contains(id))
            .map(|id| (id.clone(), true))
            .chain(
                before
                    .iter()
                    .filter(|id| !after.contains(id))
                    .map(|id| (id.clone(), false)),
            )
            .filter(|(id, _)| !made_here(id))
            .collect();
        if changes.is_empty() {
            return;
        }
        let (Some(client), Some(jid)) = (self.connected_client(), Self::jid_of(chat)) else {
            return;
        };
        tokio::spawn(async move {
            let batch: Vec<ChatLabelChange<'_>> = changes
                .iter()
                .map(|(label_id, on)| {
                    if *on {
                        ChatLabelChange::Add {
                            label_id,
                            chat_jid: &jid,
                        }
                    } else {
                        ChatLabelChange::Remove {
                            label_id,
                            chat_jid: &jid,
                        }
                    }
                })
                .collect();
            let applied = async { client.labels().guard()?.apply_chat_labels(&batch).await }.await;
            if let Err(error) = applied {
                tracing::warn!("could not change a chat's labels on the phone: {error}");
            }
        });
    }
}

/// Writes one label made here to the phone, under the next free number,
/// and puts it on its chats. Returns the number, or nothing on failure.
async fn push_label(client: &Client, label: &Label, chats: &[Jid]) -> Option<String> {
    let written = async {
        let guard = client.labels().guard()?;
        let view = guard.view_all().await?;
        let id = next_id(view.labels.iter().map(|label| label.id.as_str()));
        let mut phone = ChatLabel::custom(id.clone(), label.name.clone());
        phone.color = Some(index_of_color(&label.color_hex));
        guard.write_label(&phone).await?;
        if !chats.is_empty() {
            let batch: Vec<ChatLabelChange<'_>> = chats
                .iter()
                .map(|chat_jid| ChatLabelChange::Add {
                    label_id: &id,
                    chat_jid,
                })
                .collect();
            // The label is written either way; its chats follow next time.
            if let Err(error) = guard.apply_chat_labels(&batch).await {
                tracing::warn!("could not put a new label on its chats: {error}");
            }
        }
        Ok::<_, whatsapp_rust::AppStateError>(id)
    }
    .await;
    written
        .inspect_err(|error| tracing::warn!("could not write a label to the phone: {error}"))
        .ok()
}

/// The next free label number after the ones in use.
fn next_id<'a>(ids: impl Iterator<Item = &'a str>) -> String {
    let top = ids
        .filter_map(|id| id.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    (top + 1).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_label_takes_the_number_after_the_highest() {
        assert_eq!(next_id(["1", "5", "3"].into_iter()), "6");
        assert_eq!(next_id(["__meta_ai_list__", "2"].into_iter()), "3");
        assert_eq!(next_id(std::iter::empty()), "1");
    }
}
