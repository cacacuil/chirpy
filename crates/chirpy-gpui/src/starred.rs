//! The starred messages: one chat's, opened from its info panel, or every
//! number's, opened from the command palette. Each number's worker lists its
//! own (`Command::LoadStarred`, newest star first, locked chats left out);
//! the dialog puts them in one list. A click opens the message in its chat
//! and the star at the end of a row takes the star off.

use std::collections::HashMap;

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement as _, Styled, div,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::archive::Starred;
use chirpy_core::backend::{Command, Event};
use chirpy_core::model::AccountId;
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Reachable as _, account_chip, icon_of, one_line, translated};

/// The starred messages `scope` asks for, newest star first: one chat's, or
/// with no scope every number's.
fn listed<'a>(
    lists: &'a HashMap<AccountId, Vec<Starred>>,
    scope: Option<&ChatKey>,
) -> Vec<(&'a AccountId, &'a Starred)> {
    let mut found: Vec<_> = lists
        .iter()
        .filter(|(account, _)| scope.is_none_or(|key| &key.account == *account))
        .flat_map(|(account, list)| list.iter().map(move |entry| (account, entry)))
        .filter(|(_, entry)| scope.is_none_or(|key| key.chat == entry.message.chat))
        .collect();
    found.sort_by(|a, b| (b.1.starred_at, &b.1.message.id).cmp(&(a.1.starred_at, &a.1.message.id)));
    found
}

impl Shell {
    /// Opens the starred messages of `scope`, or of every number shown.
    pub(crate) fn show_starred(&mut self, scope: Option<ChatKey>, cx: &mut Context<Self>) {
        let numbers: Vec<AccountId> = match &scope {
            Some(key) => vec![key.account.clone()],
            None => self
                .manager
                .roster()
                .shown()
                .map(|profile| profile.id.clone())
                .collect(),
        };
        self.starred.clear();
        for number in &numbers {
            self.manager.send(number, Command::LoadStarred);
        }
        self.overlay = Some(Overlay::Starred(scope));
        cx.notify();
    }

    /// Keeps the open list in step: a number's list as it arrives, and a
    /// fresh one whenever a star of that number changes.
    pub(crate) fn follow_starred(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        let Some(Overlay::Starred(scope)) = &self.overlay else {
            return;
        };
        if scope.as_ref().is_some_and(|key| &key.account != account) {
            return;
        }
        match event {
            Event::StarredList(list) => {
                self.starred.insert(account.clone(), list.clone());
                cx.notify();
            }
            Event::StarChanged { .. } => {
                self.manager.send(account, Command::LoadStarred);
            }
            _ => {}
        }
    }

    /// The dialog: each starred message with where and when it was sent.
    pub(crate) fn starred_panel(
        &self,
        scope: Option<&ChatKey>,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let store = self.manager.store();
        let many = self.manager.roster().accounts.len() > 1;
        let found = listed(&self.starred, scope);
        let title = div()
            .text_size(size::title())
            .font_weight(FontWeight::SEMIBOLD)
            .child(translated(locale, "Starred messages"));
        if found.is_empty() {
            return v_flex()
                .gap(px(12.))
                .child(title)
                .child(
                    div()
                        .text_color(tokens.muted_foreground)
                        .child(translated(locale, "No starred messages")),
                )
                .into_any_element();
        }
        let rows = found
            .into_iter()
            .enumerate()
            .map(|(index, (account, entry))| {
                let message = &entry.message;
                let key = ChatKey::new(account.clone(), message.chat.clone());
                let chat = store.chat(&key);
                let sender = if message.from_me {
                    translated(locale, "You").to_string()
                } else {
                    store
                        .person_name(account, &message.sender, message.sender_name.as_deref())
                        .unwrap_or_default()
                };
                // In one chat the chat is known, so a row is headed by who sent
                // it; across chats by the chat, with the sender before the words
                // where the chat is not theirs alone.
                let (heading, lead) = match (scope, chat) {
                    (Some(_), _) => (sender, None),
                    (None, Some(chat)) if chat.is_group() && !sender.is_empty() => {
                        (chat.name.clone(), Some(sender))
                    }
                    (None, Some(chat)) => (chat.name.clone(), None),
                    (None, None) => (sender, None),
                };
                let words = one_line(&chirpy_core::text_markup::plain(
                    &message.summary_in(locale),
                    &[],
                ));
                let words = match lead {
                    Some(lead) => format!("{lead}: {words}"),
                    None => words,
                };
                let chip = (scope.is_none() && many)
                    .then(|| self.manager.roster().profile(account))
                    .flatten()
                    .map(|profile| {
                        account_chip(
                            self.account_name(profile),
                            tokens.tint(profile.tint),
                            tokens,
                        )
                    });
                let (open, unstar) = (key.clone(), key);
                let (open_id, unstar_id) = (message.id.clone(), message.id.clone());
                h_flex()
                    .id(("starred", index))
                    .reachable(tokens)
                    .px(px(8.))
                    .py(px(6.))
                    .gap(px(10.))
                    .rounded(size::radius())
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.overlay = None;
                        this.show_chat(open.clone(), Some(open_id.clone()), window, cx);
                        cx.notify();
                    }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                h_flex()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(heading),
                                    )
                                    .children(chip)
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_size(size::meta())
                                            .text_color(tokens.muted_foreground)
                                            .child(chirpy_core::util::chat_stamp(
                                                locale,
                                                message.timestamp,
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(size::meta())
                                    .text_color(tokens.muted_foreground)
                                    .child(words),
                            ),
                    )
                    .child(
                        div()
                            .id(("unstar", index))
                            .reachable(tokens)
                            .labelled(translated(locale, "Unstar"))
                            .flex_shrink_0()
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .hover(|style| style.bg(tokens.selected))
                            .child(icon_of(IconName::Star, tokens.accent))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.manager.send_in_chat(
                                    &unstar,
                                    Command::SetStar {
                                        chat: unstar.chat.clone(),
                                        message: unstar_id.clone(),
                                        starred: false,
                                    },
                                );
                            })),
                    )
            });
        v_flex()
            .gap(px(12.))
            .child(title)
            .child(
                v_flex()
                    .id(SharedString::from("starred-list"))
                    .max_h(px(440.))
                    .overflow_y_scroll()
                    .gap(px(2.))
                    .children(rows),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chirpy_core::model::{Content, Delivery, Message};

    fn star(chat: &str, id: &str, starred_at: i64) -> Starred {
        Starred {
            message: Message {
                id: id.into(),
                chat: chat.into(),
                sender: chat.into(),
                sender_name: None,
                from_me: false,
                timestamp: 1_700_000_000,
                history_order: None,
                content: Content::text("hi"),
                status: Delivery::None,
                delivered_at: None,
                read_at: None,
                quoted: None,
                reactions: Vec::new(),
                edited: false,
                mentions: Vec::new(),
                forwarded: false,
                thumbnail: None,
            },
            starred_at,
        }
    }

    #[test]
    fn the_list_is_every_numbers_or_one_chats_newest_star_first() {
        let (one, two) = (AccountId::from("1"), AccountId::from("2"));
        let (ana, bo) = ("15550100001@s.whatsapp.net", "15550100002@s.whatsapp.net");
        let lists = HashMap::from([
            (one.clone(), vec![star(ana, "a", 30), star(bo, "b", 10)]),
            // The same person's chat on another number is another chat.
            (two.clone(), vec![star(ana, "c", 20)]),
        ]);
        let ids = |scope: Option<&ChatKey>| -> Vec<String> {
            listed(&lists, scope)
                .into_iter()
                .map(|(_, entry)| entry.message.id.clone())
                .collect()
        };
        assert_eq!(ids(None), ["a", "c", "b"]);
        assert_eq!(ids(Some(&ChatKey::new(one.clone(), ana))), ["a"]);
        assert_eq!(ids(Some(&ChatKey::new(two, ana))), ["c"]);
        assert!(ids(Some(&ChatKey::new(one, "15550100009@s.whatsapp.net"))).is_empty());
    }
}
