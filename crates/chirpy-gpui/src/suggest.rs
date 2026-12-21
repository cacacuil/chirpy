//! The list above the composer that completes what is being typed: group
//! members after an `@`, the number's quick replies after a `/`, emoji after
//! a `:` and two letters. Up and Down move
//! through it, Enter picks, Escape closes; a click picks too.
//!
//! A picked member is written as `@Name` and remembered in
//! [`Thread::mentions`]; the send rewrites it to WhatsApp's `@number` token
//! through [`chirpy_core::mentions::encode`], so the message carries real
//! mentions.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, Window, div,
};
use gpui_component::{h_flex, v_flex};

use chirpy_core::model::{ChatKind, ComposerMention, QuickReply};
use chirpy_core::{emoji_set, mentions};

use crate::conversation::Thread;
use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Reachable as _, avatar_with, translated};

/// The most member rows the list shows; typing narrows it.
const MOST_ROWS: usize = 6;

/// How many letters after a `:` before emoji are offered, so a lone colon
/// or a smiley does not open a list.
const SHORTCODE_LEAST: usize = 2;

/// What picking a row writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// A group member, by chat id; `mentions::ALL_ID` is everyone.
    Mention(String),
    /// An emoji, written in place of its `:shortcode`.
    Emoji(&'static str),
    /// A quick reply's text, written in place of its `/shortcut`; the
    /// person still reads it and sends it.
    Reply(String),
}

/// One row of the list.
#[derive(Clone, Debug)]
pub(crate) struct Suggestion {
    /// The name the row shows and the composer gets.
    pub(crate) label: String,
    /// The number, or the word that mentions everyone.
    pub(crate) detail: String,
    pub(crate) pick: Pick,
}

/// The open list, and the text it would replace.
#[derive(Clone, Debug)]
pub(crate) struct Suggest {
    /// Byte range of the `@query` in the composer.
    pub(crate) range: std::ops::Range<usize>,
    pub(crate) items: Vec<Suggestion>,
    pub(crate) selected: usize,
}

impl Suggest {
    /// A list for the `query` that starts at byte `at` (its `@` or `:`),
    /// unless nothing matched.
    fn of(at: usize, query: &str, items: Vec<Suggestion>) -> Option<Self> {
        (!items.is_empty()).then(|| Suggest {
            range: at..at + 1 + query.len(),
            items,
            selected: 0,
        })
    }
}

impl Shell {
    /// The group's members as (id, name), by name, ours left out.
    fn members(&self, thread: &Thread) -> Vec<(String, String)> {
        let store = self.manager.store();
        let Some(chat) = store.chat(&thread.key) else {
            return Vec::new();
        };
        let mut members: Vec<(String, String)> = chat
            .participants
            .iter()
            .map(|id| {
                let name = store
                    .person_name(&thread.key.account, id, None)
                    .unwrap_or_default();
                (id.clone(), name)
            })
            .collect();
        members.sort_by_key(|(_, name)| name.trim_start_matches('~').to_lowercase());
        members
    }

    /// Looks at the composer's text and cursor and opens, updates or closes
    /// the list.
    pub(crate) fn refresh_suggestions(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let state = thread.composer.read(cx);
        let (text, cursor) = (state.value(), state.cursor());
        let store = self.manager.store();
        let chat = store.chat(&thread.key);
        let mut suggest = None;
        if let Some(chat) = chat
            && chat.kind == ChatKind::Group
            && chat.can_send()
            && let Some((at, query)) = mentions::active_query(&text, cursor)
        {
            let me = store
                .account(&thread.key.account)
                .and_then(|state| state.me.as_deref());
            let alias = mentions::everyone_alias(self.locale);
            let items: Vec<Suggestion> = mentions::candidates(
                &self.members(thread),
                me,
                query,
                chat.can_mention_everyone(),
                &alias,
            )
            .into_iter()
            .take(MOST_ROWS)
            .map(|(id, name)| {
                let everyone = id == mentions::ALL_ID;
                Suggestion {
                    detail: if everyone {
                        alias.clone()
                    } else {
                        chirpy_core::model::phone_of(&id)
                            .map(chirpy_core::util::phone)
                            .unwrap_or_default()
                    },
                    label: name.trim_start_matches('~').to_owned(),
                    pick: Pick::Mention(id),
                }
            })
            .collect();
            suggest = Suggest::of(at, query, items);
        } else if chat.is_some_and(|chat| chat.can_send())
            && let Some((slash, query)) = QuickReply::active_query(&text, cursor)
            && let Some(replies) = store
                .account(&thread.sender)
                .map(|state| &state.quick_replies)
                .filter(|replies| !replies.is_empty())
        {
            let items: Vec<Suggestion> = QuickReply::matching(replies, query)
                .into_iter()
                .take(MOST_ROWS)
                .map(|reply| Suggestion {
                    label: format!("/{}", reply.shortcut),
                    detail: reply.message.lines().next().unwrap_or_default().to_owned(),
                    pick: Pick::Reply(reply.message.clone()),
                })
                .collect();
            suggest = Suggest::of(slash, query, items);
        } else if chat.is_some_and(|chat| chat.can_send())
            && let Some((colon, query)) = emoji_set::active_shortcode(&text, cursor)
            && query.chars().count() >= SHORTCODE_LEAST
        {
            let items: Vec<Suggestion> = emoji_set::complete(query, &self.prefs.recent_emoji)
                .into_iter()
                .map(|emoji| Suggestion {
                    label: emoji.as_str().to_owned(),
                    detail: emoji
                        .shortcode()
                        .map_or_else(|| emoji.name().to_owned(), |code| format!(":{code}:")),
                    pick: Pick::Emoji(emoji.as_str()),
                })
                .collect();
            suggest = Suggest::of(colon, query, items);
        }
        if let Some(thread) = &mut self.thread {
            // Typing on keeps the row the person moved to.
            let previous = thread
                .suggest
                .as_ref()
                .and_then(|old| old.items.get(old.selected))
                .map(|row| row.pick.clone());
            if let (Some(new), Some(previous)) = (&mut suggest, previous)
                && let Some(at) = new.items.iter().position(|row| row.pick == previous)
            {
                new.selected = at;
            }
            thread.suggest = suggest;
        }
        cx.notify();
    }

    /// Moves the highlighted row; `false` when no list is open.
    pub(crate) fn move_suggestion(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let Some(suggest) = self
            .thread
            .as_mut()
            .and_then(|thread| thread.suggest.as_mut())
        else {
            return false;
        };
        let count = suggest.items.len();
        suggest.selected = if down {
            (suggest.selected + 1) % count
        } else {
            (suggest.selected + count - 1) % count
        };
        cx.notify();
        true
    }

    /// Closes the list; `false` when none was open.
    pub(crate) fn close_suggestions(&mut self, cx: &mut Context<Self>) -> bool {
        let closed = self
            .thread
            .as_mut()
            .is_some_and(|thread| thread.suggest.take().is_some());
        if closed {
            cx.notify();
        }
        closed
    }

    /// Writes row `index` into the composer; `false` when no list is open.
    pub(crate) fn pick_suggestion(
        &mut self,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(thread) = &mut self.thread else {
            return false;
        };
        let Some(suggest) = thread.suggest.take() else {
            return false;
        };
        let Some(row) = suggest
            .items
            .get(index.unwrap_or(suggest.selected))
            .cloned()
        else {
            return false;
        };
        let written = match &row.pick {
            Pick::Mention(id) if id == mentions::ALL_ID => format!("@{} ", mentions::ALL_USER),
            Pick::Mention(id) => {
                thread.mentions.push(ComposerMention {
                    id: id.clone(),
                    name: row.label.clone(),
                });
                format!("@{} ", row.label)
            }
            Pick::Emoji(emoji) => (*emoji).to_owned(),
            Pick::Reply(message) => message.clone(),
        };
        if let Pick::Emoji(emoji) = row.pick {
            self.remember_emoji(emoji);
        }
        let Some(thread) = &self.thread else {
            return false;
        };
        thread.composer.update(cx, |composer, cx| {
            composer.set_selected_range(suggest.range.clone(), cx);
            composer.replace(written, window, cx);
            composer.focus(window, cx);
        });
        cx.notify();
        true
    }

    /// The list, drawn above the composer's row.
    pub(crate) fn suggestions(
        &self,
        thread: &Thread,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let suggest = thread.suggest.as_ref()?;
        let rows = suggest.items.iter().enumerate().map(|(index, row)| {
            let active = index == suggest.selected;
            let everyone = row.pick == Pick::Mention(mentions::ALL_ID.to_owned());
            let emoji = matches!(row.pick, Pick::Emoji(_));
            h_flex()
                .id(("suggestion", index))
                .reachable(tokens)
                .labelled(if emoji {
                    row.detail.clone().into()
                } else {
                    row.label.clone().into()
                })
                .gap(px(10.))
                .px(px(8.))
                .py(px(4.))
                .rounded(size::radius())
                .cursor_pointer()
                .when(active, |row| row.bg(tokens.selected))
                .hover(|style| style.bg(tokens.muted))
                .child(if matches!(row.pick, Pick::Reply(_)) {
                    div()
                        .size(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(tokens.muted)
                        .text_color(tokens.muted_foreground)
                        .child("/")
                        .into_any_element()
                } else if let Pick::Emoji(glyph) = row.pick {
                    div()
                        .size(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(24.))
                        .child(glyph)
                        .into_any_element()
                } else {
                    let picture = match &row.pick {
                        Pick::Mention(id) if !everyone => {
                            self.profile_picture(&thread.key.account, id, false)
                        }
                        _ => None,
                    };
                    avatar_with(
                        picture,
                        &row.label,
                        if everyone {
                            ChatKind::Group
                        } else {
                            ChatKind::Direct
                        },
                        tokens,
                    )
                    .into_any_element()
                })
                .child(
                    v_flex()
                        .min_w_0()
                        .child(div().truncate().child(if emoji {
                            row.detail.clone()
                        } else {
                            row.label.clone()
                        }))
                        .when(!emoji, |text| {
                            text.child(
                                div()
                                    .truncate()
                                    .text_size(size::meta())
                                    .text_color(tokens.muted_foreground)
                                    .child(row.detail.clone()),
                            )
                        }),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.pick_suggestion(Some(index), window, cx);
                }))
        });
        Some(
            v_flex()
                .id("suggestions")
                .aria_label(translated(self.locale, "Suggestions"))
                .p(px(4.))
                .rounded(size::radius())
                .border_1()
                .border_color(tokens.border)
                .bg(tokens.panel)
                .children(rows)
                .into_any_element(),
        )
    }
}
