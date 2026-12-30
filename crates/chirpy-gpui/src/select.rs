//! Selecting several messages at once, to forward or delete together. A
//! message's menu starts it; each row then gains a check box and a click
//! anywhere on it ticks it (Shift extends from the last one), and the
//! composer gives way to a bar with the count and what can be done.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement, StatefulInteractiveElement as _, Styled, Window, div,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::Command;
use chirpy_core::i18n;
use chirpy_core::messages::{add_range, can_select, selection_can_revoke};

use crate::conversation::Thread;
use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// The messages ticked, in the chat's order, and where Shift extends from.
#[derive(Debug, Default)]
pub(crate) struct Selection {
    pub(crate) ids: Vec<String>,
    anchor: Option<String>,
}

impl Thread {
    /// Whether messages are being selected.
    pub(crate) fn selecting(&self) -> bool {
        self.selection.is_some()
    }

    /// Whether `id` is ticked.
    pub(crate) fn is_selected(&self, id: &str) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|selection| selection.ids.iter().any(|one| one == id))
    }
}

/// A row's check box: an outline, or ticked in the accent.
pub(crate) fn check_box(on: bool, tokens: &Tokens) -> impl IntoElement {
    div()
        .size(px(18.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_color(if on { tokens.accent } else { tokens.border })
        .when(on, |boxed| {
            boxed
                .bg(tokens.accent)
                .child(icon_of(IconName::Check, tokens.primary_foreground))
        })
}

impl Shell {
    /// Starts selecting with message `id` ticked.
    pub(crate) fn start_select(&mut self, id: &str, _: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        if !thread
            .messages
            .iter()
            .any(|message| message.id == id && can_select(&message.content))
        {
            return;
        }
        thread.selection = Some(Selection {
            ids: vec![id.to_owned()],
            anchor: Some(id.to_owned()),
        });
        cx.notify();
    }

    /// Ticks or unticks `id`; with `range`, ticks everything from the last
    /// one touched. Emptying the selection keeps it open, as WhatsApp Web.
    pub(crate) fn toggle_select(&mut self, id: &str, range: bool, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        let Some(selection) = &mut thread.selection else {
            return;
        };
        if !thread
            .messages
            .iter()
            .any(|message| message.id == id && can_select(&message.content))
        {
            return;
        }
        match selection.anchor.clone().filter(|_| range) {
            Some(anchor) => add_range(&thread.messages, &mut selection.ids, &anchor, id),
            None => {
                if let Some(at) = selection.ids.iter().position(|one| one == id) {
                    selection.ids.remove(at);
                } else {
                    selection.ids.push(id.to_owned());
                    let position = |id: &String| {
                        thread
                            .messages
                            .iter()
                            .position(|message| &message.id == id)
                            .unwrap_or(usize::MAX)
                    };
                    selection.ids.sort_by_key(position);
                }
            }
        }
        selection.anchor = Some(id.to_owned());
        cx.notify();
    }

    /// Ends the selection; whether there was one.
    pub(crate) fn cancel_selection(&mut self) -> bool {
        self.thread
            .as_mut()
            .is_some_and(|thread| thread.selection.take().is_some())
    }

    fn selected_ids(&self) -> Vec<String> {
        self.thread
            .as_ref()
            .and_then(|thread| thread.selection.as_ref())
            .map(|selection| selection.ids.clone())
            .unwrap_or_default()
    }

    /// Copies the ticked messages in the phone's sharing format, a line
    /// each: `[time, date] Name: text`.
    fn copy_selection(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let Some(selection) = &thread.selection else {
            return;
        };
        let Some(text) = transcript_text(
            self.manager.store(),
            &thread.key.account,
            &thread.messages,
            &selection.ids,
            self.locale,
        ) else {
            return;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.toast(translated(self.locale, "Copied"), cx);
    }

    /// Saves the ticked messages' downloaded files into one folder, asked
    /// for once.
    fn save_selection(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let files = selection_files(&thread.messages, &self.selected_ids());
        if files.is_empty() {
            return;
        }
        self.manager
            .send_in_chat(&thread.key, Command::SaveAttachments { files });
        self.cancel_selection();
        cx.notify();
    }

    fn forward_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        self.start_forward_many(ids, window, cx);
    }

    fn ask_delete_selection(&mut self, for_everyone: bool, cx: &mut Context<Self>) {
        if self.selected_ids().is_empty() {
            return;
        }
        self.overlay = Some(Overlay::ConfirmSelection { for_everyone });
        cx.notify();
    }

    fn run_delete_selection(&mut self, for_everyone: bool, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        let Some(key) = self.open_key().cloned() else {
            return;
        };
        for id in ids {
            let (chat, id) = (key.chat.clone(), id);
            let command = if for_everyone {
                Command::Revoke { chat, id }
            } else {
                Command::DeleteLocal { chat, id }
            };
            self.manager.send_in_chat(&key, command);
        }
        self.cancel_selection();
        self.overlay = None;
        cx.notify();
    }

    /// The bar that stands where the composer is while selecting.
    pub(crate) fn selection_bar(
        &self,
        thread: &Thread,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ids = thread
            .selection
            .as_ref()
            .map(|selection| selection.ids.clone())
            .unwrap_or_default();
        let any = !ids.is_empty();
        let revocable = selection_can_revoke(&thread.messages, &ids, chirpy_core::util::now());
        let savable = !selection_files(&thread.messages, &ids).is_empty();
        let count = i18n::fill(
            &i18n::ngettext(
                self.locale,
                "{count} selected",
                "{count} selected",
                ids.len() as u32,
            ),
            &[("count", &ids.len().to_string())],
        );
        let action = |id: &'static str, label: &'static str, look, enabled: bool| {
            button(id, translated(self.locale, label), look, tokens)
                .when(!enabled, |one| one.opacity(0.5))
        };
        h_flex()
            .id("selection-bar")
            .flex_shrink_0()
            // A narrow window puts the buttons it has no room for on a
            // second line instead of cutting the delete buttons off.
            .flex_wrap()
            .px(px(16.))
            .py(px(10.))
            .gap(px(8.))
            .border_t_1()
            .border_color(tokens.border)
            .child(
                div()
                    .id("selection-cancel")
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .reachable(tokens)
                    .labelled(translated(self.locale, "Cancel selection"))
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .child(icon_of(IconName::X, tokens.muted_foreground))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.cancel_selection();
                        cx.notify();
                    })),
            )
            .child(div().flex_1().font_weight(FontWeight::MEDIUM).child(count))
            .child(
                action("selection-copy", "Copy", Look::Plain, any).when(any, |one| {
                    one.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_selection(cx)))
                }),
            )
            // Offered only while a ticked message holds a file that is on
            // this computer; one not downloaded has nothing to save yet.
            .when(savable, |bar| {
                bar.child(
                    button(
                        "selection-save",
                        translated(self.locale, "Save…"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_selection(cx))),
                )
            })
            .child(
                action("selection-forward", "Forward…", Look::Primary, any).when(any, |one| {
                    one.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.forward_selection(window, cx)
                    }))
                }),
            )
            .child(
                action(
                    "selection-delete-everyone",
                    "Delete for everyone",
                    Look::Danger,
                    revocable,
                )
                .when(revocable, |one| {
                    one.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.ask_delete_selection(true, cx)
                    }))
                }),
            )
            .child(
                action("selection-delete-me", "Delete for me", Look::Danger, any).when(
                    any,
                    |one| {
                        one.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.ask_delete_selection(false, cx)
                        }))
                    },
                ),
            )
            .into_any_element()
    }

    /// Asks before the selection is deleted, in the words the egui window
    /// uses.
    pub(crate) fn confirm_selection_panel(
        &self,
        for_everyone: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = self.selected_ids().len();
        let title = if for_everyone {
            translated(self.locale, "Delete for everyone?")
        } else {
            translated(self.locale, "Delete for me?")
        };
        let selected = i18n::fill(
            &i18n::ngettext(
                self.locale,
                "{count} selected message",
                "{count} selected messages",
                count as u32,
            ),
            &[("count", &count.to_string())],
        );
        let body = if for_everyone {
            i18n::ngettext(
                self.locale,
                "Everyone in this chat will see \"This message was deleted\" in place of the selected message. This cannot be undone.",
                "Everyone in this chat will see \"This message was deleted\" in place of the selected messages. This cannot be undone.",
                count as u32,
            )
            .into_owned()
        } else {
            translated(
                self.locale,
                "This removes these messages from your phone and linked devices. Other people keep their copy. Connect to WhatsApp to delete them. This cannot be undone.",
            )
            .to_string()
        };
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().child(selected))
            .child(div().text_color(tokens.muted_foreground).child(body))
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "selection-confirm-cancel",
                            translated(self.locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| {
                                this.dismiss(&crate::shell::Dismiss, window, cx)
                            },
                        )),
                    )
                    .child(
                        button(
                            "selection-confirm-go",
                            translated(self.locale, "Delete"),
                            Look::Danger,
                            tokens,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.run_delete_selection(for_everyone, cx)
                            },
                        )),
                    ),
            )
            .into_any_element()
    }
}

/// The phone's sharing format for the ticked messages. A line of ours is
/// headed by our profile name, as the phone's own export does; only a quoted
/// sender of ours says "You".
fn transcript_text(
    store: &chirpy_core::store::Store,
    account: &chirpy_core::model::AccountId,
    messages: &[chirpy_core::model::Message],
    ids: &[String],
    locale: i18n::Locale,
) -> Option<String> {
    let state = store.account(account);
    let me = state.and_then(|state| state.me.clone());
    let you = translated(locale, "You").to_string();
    let own =
        chirpy_core::transcript::own_name(state.and_then(|state| state.name.as_deref()), &you);
    let unknown = translated(locale, "Unknown").to_string();
    let mention_names = |id: &str| {
        if id == chirpy_core::mentions::ALL_ID {
            chirpy_core::mentions::ALL_USER.to_owned()
        } else if me.as_deref() == Some(id) {
            own.clone()
        } else {
            store
                .person_name(account, id, None)
                .unwrap_or_else(|| unknown.clone())
        }
    };
    let names_or = |id: &str, hint: Option<&str>| {
        if me.as_deref() == Some(id) {
            you.clone()
        } else {
            store
                .person_name(account, id, hint)
                .unwrap_or_else(|| unknown.clone())
        }
    };
    chirpy_core::transcript::selected_text(messages, ids, &names_or, &mention_names)
}

/// The downloaded files of the messages `ids` names, in the chat's order,
/// each with the name it is saved under.
fn selection_files(
    messages: &[chirpy_core::model::Message],
    ids: &[String],
) -> Vec<(std::path::PathBuf, String)> {
    messages
        .iter()
        .filter(|message| ids.contains(&message.id))
        .filter_map(|message| {
            let path = message.content.media()?.path.as_ref()?;
            Some((
                path.clone(),
                chirpy_core::messages::attachment_name(&message.content, path),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chirpy_core::backend::Event;
    use chirpy_core::model::{AccountId, Content, Message};
    use chirpy_core::store::Store;

    fn held(id: &str, content: Content) -> Message {
        Message {
            id: id.into(),
            chat: "chat".into(),
            sender: "15550100002@s.whatsapp.net".into(),
            sender_name: None,
            from_me: false,
            timestamp: 1_700_000_000,
            history_order: None,
            content,
            status: chirpy_core::model::Delivery::None,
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
    fn only_ticked_messages_with_a_file_here_are_saved() {
        let document = |path: Option<&str>| {
            let mut media = crate::showcase::media("application/pdf", 10, None, None);
            media.path = path.map(Into::into);
            Content::Document {
                media,
                file_name: "Trail map.pdf".into(),
                caption: None,
                pages: None,
            }
        };
        let messages = [
            held("a", Content::text("hi")),
            held("b", document(Some("/cache/1f2e.pdf"))),
            held("c", document(None)),
            held("d", document(Some("/cache/9a8b.pdf"))),
        ];
        let ticked = ["a".to_owned(), "b".to_owned(), "c".to_owned()];
        // The text has no file, "c" is not downloaded and "d" is not ticked.
        assert_eq!(
            selection_files(&messages, &ticked),
            vec![("/cache/1f2e.pdf".into(), "Trail map.pdf".to_owned())]
        );
        assert!(selection_files(&messages, &["a".to_owned()]).is_empty());
    }

    #[test]
    fn our_lines_are_headed_by_our_profile_name_not_you() {
        let account = AccountId::from("1");
        let mut store = Store::new();
        store.add_account(account.clone());
        let me = "15550100001@s.whatsapp.net";
        let apply = |store: &mut Store, name: Option<&str>| {
            store.apply(
                &account,
                &Event::Me {
                    id: me.into(),
                    lid: None,
                    name: name.map(str::to_owned),
                    about: None,
                },
            )
        };
        let ours = Message {
            id: "a".into(),
            chat: "chat".into(),
            sender: me.into(),
            sender_name: None,
            from_me: true,
            timestamp: 1_700_000_000,
            history_order: None,
            content: Content::text("hi"),
            status: chirpy_core::model::Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        };
        let ids = ["a".to_owned()];
        apply(&mut store, Some("Alex Rivera"));
        let text = transcript_text(
            &store,
            &account,
            std::slice::from_ref(&ours),
            &ids,
            i18n::Locale::English,
        );
        assert!(text.unwrap().ends_with("] Alex Rivera: hi"));
        apply(&mut store, None);
        let text = transcript_text(&store, &account, &[ours], &ids, i18n::Locale::English);
        assert!(text.unwrap().ends_with("] You: hi"));
    }
}
