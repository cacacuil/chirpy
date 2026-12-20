//! Blocked contacts: each number's blocklist in Settings, Number settings,
//! where a person is unblocked, and Block or Unblock contact in a chat's menu.
//!
//! The list lives on WhatsApp. It is read once per visit to Settings and
//! kept up to date by the worker's `Event::Blocklist`; a change is made only
//! while the number is connected with a known list and nothing in flight,
//! and only after a confirmation. Only a person can be blocked, never a
//! group, a channel or ourselves.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div,
};
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::{Command, Event};
use chirpy_core::blocking::{Blocklist, eligible};
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, ChatKind};
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, avatar_with, button, translated};

/// Every number's blocklist.
#[derive(Default)]
pub struct Blocklists {
    by_account: HashMap<AccountId, Blocklist>,
}

/// What a chat's menu offers about blocking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockItem {
    /// The chat is blocked now, so the item unblocks.
    pub blocked: bool,
    /// The change can be made now.
    pub enabled: bool,
}

impl Shell {
    /// Keeps a blocklist answer of `account`, telling a failure.
    pub(crate) fn follow_blocklist(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::Blocklist { state, error } => {
                self.blocked
                    .by_account
                    .insert(account.clone(), state.clone());
                if let Some(error) = error {
                    self.toast(error.message(self.locale).into_owned(), cx);
                }
            }
            Event::BlocklistMapped { state, .. } => {
                self.blocked
                    .by_account
                    .insert(account.clone(), state.clone());
            }
            _ => {}
        }
    }

    /// Forgets a removed number's blocklist.
    pub(crate) fn forget_blocklist(&mut self, account: &AccountId) {
        self.blocked.by_account.remove(account);
    }

    /// What `key`'s menu offers: nothing for a group, a channel or
    /// ourselves; disabled while the list is unknown or a change is in flight.
    pub(crate) fn block_item(&self, key: &ChatKey) -> Option<BlockItem> {
        let state = self.manager.store().account(&key.account)?;
        if !eligible(&key.chat, state.me.as_deref(), state.me_lid.as_deref()) {
            return None;
        }
        let list = self.blocked.by_account.get(&key.account);
        Some(BlockItem {
            blocked: list.is_some_and(|list| list.contains(&key.chat)),
            enabled: self.connected(&key.account) && list.is_some_and(Blocklist::editable),
        })
    }

    /// Asks before blocking or unblocking `key`.
    pub(crate) fn confirm_block(
        &mut self,
        key: ChatKey,
        blocked: bool,
        from_list: bool,
        cx: &mut Context<Self>,
    ) {
        self.overlay = Some(Overlay::ConfirmBlock {
            key,
            blocked,
            from_list,
        });
        cx.notify();
    }

    /// Sends the change, once the list can take it.
    fn run_block(&mut self, key: &ChatKey, blocked: bool, from_list: bool, cx: &mut Context<Self>) {
        let editable = self.block_item(key).is_some_and(|item| item.enabled);
        if editable {
            self.manager.send(
                &key.account,
                Command::SetBlocked {
                    chat: key.chat.clone(),
                    blocked,
                },
            );
        }
        self.overlay = from_list.then_some(Overlay::Settings);
        cx.notify();
    }

    /// A person as the lists name them: "Locked chat" while their chat is
    /// hidden.
    fn blocked_name(&self, key: &ChatKey) -> String {
        let store = self.manager.store();
        match store.chat(key) {
            Some(chat) if self.hides_chat(chat) => translated(self.locale, "Locked chat").into(),
            Some(chat) if !chat.name.trim().is_empty() => chat.name.clone(),
            _ => store
                .person_name(&key.account, &key.chat, None)
                .unwrap_or_else(|| {
                    chirpy_core::util::phone(key.chat.split('@').next().unwrap_or_default())
                }),
        }
    }

    /// The confirmation, in the words the egui window uses.
    pub(crate) fn confirm_block_panel(
        &self,
        key: &ChatKey,
        blocked: bool,
        from_list: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let (title, body, go) = if blocked {
            (
                translated(locale, "Block contact?"),
                translated(
                    locale,
                    "Block {name}? You will no longer receive their direct messages or calls. This keeps your chat history.",
                ),
                translated(locale, "Block"),
            )
        } else {
            (
                translated(locale, "Unblock contact?"),
                translated(
                    locale,
                    "Unblock {name}? You will be able to exchange messages and calls again.",
                ),
                translated(locale, "Unblock"),
            )
        };
        let body = i18n::fill(&body, &[("name", &self.blocked_name(key))]);
        let key = key.clone();
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().text_color(tokens.muted_foreground).child(body))
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "block-confirm-cancel",
                            translated(locale, "Cancel"),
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
                        button("block-confirm-go", go, Look::Danger, tokens).on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.run_block(&key, blocked, from_list, cx)
                            },
                        )),
                    ),
            )
            .into_any_element()
    }

    /// The people `account` blocked, with an Unblock beside each.
    pub(crate) fn blocked_section(
        &self,
        account: &AccountId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let empty = Blocklist::default();
        let list = self.blocked.by_account.get(account).unwrap_or(&empty);
        let connected = self.connected(account);
        let note = if !connected {
            Some(translated(
                locale,
                "Connect to WhatsApp to block or unblock contacts.",
            ))
        } else if list.failed {
            Some(translated(locale, "Could not load blocked contacts."))
        } else if list.ids.as_ref().is_some_and(|ids| ids.is_empty()) {
            Some(translated(locale, "No blocked contacts"))
        } else {
            None
        };
        let mut people: Vec<(ChatKey, String)> = list
            .ids
            .iter()
            .flatten()
            .map(|id| {
                let key = ChatKey::new(account.clone(), id.clone());
                let name = self.blocked_name(&key);
                (key, name)
            })
            .collect();
        people.sort_by_cached_key(|(_, name)| chirpy_core::util::search_key(name));
        let enabled = connected && list.editable();
        let retry = account.clone();
        v_flex()
            .gap(px(8.))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(translated(locale, "Blocked contacts")),
            )
            .children(note.map(|note| {
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(note)
            }))
            .when(list.failed && connected, |column| {
                column.child(
                    h_flex().child(
                        button(
                            SharedString::from(format!("blocked-retry-{}", retry.as_str())),
                            translated(locale, "Try again"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, _| {
                                this.manager.send(&retry, Command::FetchBlocklist);
                            },
                        )),
                    ),
                )
            })
            .children(people.into_iter().enumerate().map(|(index, (key, name))| {
                let picture = self.profile_picture(&key.account, &key.chat, false);
                let hidden = self
                    .manager
                    .store()
                    .chat(&key)
                    .is_some_and(|chat| self.hides_chat(chat));
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .child(avatar_with(
                        picture.filter(|_| !hidden),
                        &name,
                        ChatKind::Direct,
                        tokens,
                    ))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(
                        button(
                            SharedString::from(format!("unblock-{}-{index}", key.account.as_str())),
                            translated(locale, "Unblock"),
                            Look::Plain,
                            tokens,
                        )
                        .when(!enabled, |button| button.opacity(0.6))
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                if enabled {
                                    this.confirm_block(key.clone(), false, true, cx);
                                }
                            },
                        )),
                    )
            }))
            .into_any_element()
    }
}
