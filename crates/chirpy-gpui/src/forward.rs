//! Forwarding a message to other chats of the number it belongs to. A
//! message lives in one number's archive, so it can only be forwarded from
//! there; the worker checks the limit again before it sends.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, StatefulInteractiveElement as _, Styled, Subscription, Window, div,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::i18n;
use chirpy_core::model::{ChatId, ChatKind, FORWARD_LIMIT};
use chirpy_core::store::{ChatKey, Folder, Selection};

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, avatar_sized, button, icon_of, translated};

/// How many chats the picker lists at once; the filter finds the rest.
const SHOWN: usize = 50;

/// A message on its way to other chats.
pub(crate) struct Forwarding {
    /// The chat the message is in.
    from: ChatKey,
    /// The messages, in the chat's order.
    messages: Vec<String>,
    /// The chats picked, in the order they were picked.
    picked: Vec<ChatId>,
    /// How many chats it may go to at once.
    limit: usize,
    filter: Entity<InputState>,
    _filter: Subscription,
}

/// Picks `chat`, or lets it go; past `limit` nothing more is picked.
fn toggle(picked: &mut Vec<ChatId>, limit: usize, chat: &ChatId) {
    if let Some(at) = picked.iter().position(|one| one == chat) {
        picked.remove(at);
    } else if picked.len() < limit {
        picked.push(chat.clone());
    }
}

impl Forwarding {
    /// Takes the worker's limit; chats picked past it are let go.
    fn limit_to(&mut self, limit: usize) {
        self.limit = limit.max(1);
        self.picked.truncate(self.limit);
    }
}

impl Shell {
    /// Opens the picker for the open chat's message `id`.
    pub(crate) fn start_forward(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.start_forward_many(vec![id.to_owned()], window, cx);
    }

    /// Opens the picker for several of the open chat's messages.
    pub(crate) fn start_forward_many(
        &mut self,
        messages: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if messages.is_empty() {
            return;
        }
        let Some(from) = self.open_key().cloned() else {
            return;
        };
        let filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(translated(self.locale, "Search chats"))
        });
        let subscription = cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        self.manager.send_in_chat(
            &from,
            Command::ForwardLimit {
                from_chat: from.chat.clone(),
                messages: messages.clone(),
            },
        );
        filter.update(cx, |state, cx| state.focus(window, cx));
        self.forwarding = Some(Forwarding {
            from,
            messages,
            picked: Vec::new(),
            limit: FORWARD_LIMIT,
            filter,
            _filter: subscription,
        });
        self.overlay = Some(Overlay::Forward);
        cx.notify();
    }

    /// Takes the worker's answer about how far the message may go.
    pub(crate) fn follow_forwarding(
        &mut self,
        account: &chirpy_core::model::AccountId,
        event: &Event,
    ) {
        let Event::ForwardLimit {
            from_chat,
            messages,
            limit,
        } = event
        else {
            return;
        };
        if let Some(forwarding) = &mut self.forwarding
            && &forwarding.from.account == account
            && &forwarding.from.chat == from_chat
            && *messages == forwarding.messages
        {
            forwarding.limit_to(*limit);
        }
    }

    fn send_forward(&mut self, cx: &mut Context<Self>) {
        let Some(forwarding) = self.forwarding.take() else {
            return;
        };
        if forwarding.picked.is_empty() {
            self.forwarding = Some(forwarding);
            return;
        }
        self.manager.send_in_chat(
            &forwarding.from,
            Command::Forward {
                from_chat: forwarding.from.chat.clone(),
                messages: forwarding.messages,
                to_chats: forwarding.picked,
            },
        );
        self.overlay = None;
        self.cancel_selection();
        self.toast(translated(self.locale, "Forwarded"), cx);
    }

    /// The chats of the message's number the person can write to, newest
    /// first, narrowed by the filter.
    fn forward_targets(
        &self,
        forwarding: &Forwarding,
        cx: &Context<Self>,
    ) -> Vec<(ChatId, String, ChatKind)> {
        let needle = chirpy_core::util::search_key(forwarding.filter.read(cx).value().trim());
        let store = self.manager.store();
        store
            .chats(&Selection::Account {
                id: forwarding.from.account.clone(),
                folder: Folder::Chats,
            })
            .into_iter()
            .filter_map(|key| {
                let chat = store.chat(&key)?;
                // Locked chats stay out: the picker would show them outside
                // their folder.
                let writable = chat.can_send() && !chat.locked;
                let found = needle.is_empty()
                    || chirpy_core::util::search_key(&chat.name).contains(&needle);
                (writable && found).then(|| (key.chat, chat.name.clone(), chat.kind))
            })
            .take(SHOWN)
            .collect()
    }

    /// The picker: a filter, the chats with a check on those picked, and
    /// the button that sends.
    pub(crate) fn forward_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(forwarding) = &self.forwarding else {
            return div().into_any_element();
        };
        let picked = forwarding.picked.len();
        let count = i18n::fill(
            &translated(self.locale, "{picked} of {limit} chats"),
            &[
                ("picked", &picked.to_string()),
                ("limit", &forwarding.limit.to_string()),
            ],
        );
        let rows = self
            .forward_targets(forwarding, cx)
            .into_iter()
            .enumerate()
            .map(|(index, (chat, name, kind))| {
                let on = forwarding.picked.contains(&chat);
                let picture = self.profile_picture(&forwarding.from.account, &chat, false);
                h_flex()
                    .id(("forward-to", index))
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .reachable(tokens)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .child(
                        div()
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(if on { tokens.accent } else { tokens.border })
                            .when(on, |check| {
                                check
                                    .bg(tokens.accent)
                                    .child(icon_of(IconName::Check, tokens.accent_foreground))
                            }),
                    )
                    .child(avatar_sized(picture, &name, kind, 28., tokens))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(forwarding) = &mut this.forwarding {
                            toggle(&mut forwarding.picked, forwarding.limit, &chat);
                        }
                        cx.notify();
                    }))
            });
        v_flex()
            .gap(px(10.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(self.locale, "Forward to…")),
            )
            .child(Input::new(&forwarding.filter))
            .child(
                v_flex()
                    .id("forward-targets")
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(count),
                    )
                    .child(
                        button(
                            "forward-cancel",
                            translated(self.locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.forwarding = None;
                                this.overlay = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button(
                            "forward-send",
                            translated(self.locale, "Forward"),
                            Look::Primary,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send_forward(cx))),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picks(limit: usize, chats: &[&str]) -> Vec<ChatId> {
        let mut picked = Vec::new();
        for chat in chats {
            toggle(&mut picked, limit, &ChatId::from(*chat));
        }
        picked
    }

    #[test]
    fn picking_stops_at_the_limit_and_a_second_click_lets_go() {
        assert_eq!(
            picks(2, &["a", "b", "c"]),
            vec!["a".into(), "b".into()] as Vec<ChatId>
        );
        assert_eq!(
            picks(2, &["a", "b", "a", "c"]),
            vec!["b".into(), "c".into()] as Vec<ChatId>
        );
    }
}
