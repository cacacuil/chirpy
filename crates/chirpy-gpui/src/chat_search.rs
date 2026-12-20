//! Searching inside the open chat: a bar under the header with a search
//! field and the matches in this chat's archive, newest first. A match
//! takes the conversation to its message, loading older history toward it
//! when it is not on screen yet.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement as _, Styled, Subscription, Window, div, px,
};
use gpui_component::input::{Escape, Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{AccountId, Message};

use crate::conversation::Thread;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Reachable as _, one_line, translated};

/// How many matches the list shows tall before it scrolls.
const LIST_HEIGHT: f32 = 260.;

/// The open chat's search.
pub(crate) struct ChatSearch {
    input: Entity<InputState>,
    /// The matches of `asked`, newest first.
    hits: Vec<Message>,
    /// The archive held more than `hits` carries.
    truncated: bool,
    /// The query the matches answer, and the one last sent.
    asked: String,
    /// Frames to wait before the field takes focus: it must have been drawn
    /// once, or the window gives focus back to the shell.
    focus_in: u8,
    _subscription: Subscription,
}

impl Shell {
    /// Opens the search bar, or closes it when it is open.
    pub(crate) fn toggle_chat_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = translated(self.locale, "Search in this chat");
        let Some(thread) = &mut self.thread else {
            return;
        };
        if thread.search.take().is_some() {
            thread
                .composer
                .update(cx, |composer, cx| composer.focus(window, cx));
            cx.notify();
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.ask_chat_search(cx);
            }
        });
        thread.search = Some(ChatSearch {
            input,
            focus_in: 2,
            hits: Vec::new(),
            truncated: false,
            asked: String::new(),
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Puts the cursor in a search field that was just opened.
    pub(crate) fn focus_chat_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = self
            .thread
            .as_mut()
            .and_then(|thread| thread.search.as_mut())
        else {
            return;
        };
        match search.focus_in {
            0 => {}
            1 => {
                search.focus_in = 0;
                search.input.update(cx, |input, cx| input.focus(window, cx));
            }
            frames => {
                search.focus_in = frames - 1;
                cx.notify();
            }
        }
    }

    /// Sends the field's text to the chat's number, or empties the list.
    fn ask_chat_search(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        let Some(search) = &mut thread.search else {
            return;
        };
        let query = search.input.read(cx).value().trim().to_owned();
        if query == search.asked {
            return;
        }
        search.asked = query.clone();
        if query.is_empty() {
            search.hits.clear();
            search.truncated = false;
        } else {
            let key = thread.key.clone();
            self.manager.send_in_chat(
                &key,
                Command::SearchChatMessages {
                    chat: key.chat.clone(),
                    query,
                    from: None,
                    until: None,
                },
            );
        }
        cx.notify();
    }

    /// Keeps the matches the chat on screen asked for; an answer to an
    /// earlier query is let go.
    pub(crate) fn follow_chat_search(&mut self, account: &AccountId, event: &Event) {
        let Event::ChatHits {
            chat,
            query,
            messages,
            truncated,
            ..
        } = event
        else {
            return;
        };
        if let Some(thread) = &mut self.thread
            && &thread.key.account == account
            && &thread.key.chat == chat
            && let Some(search) = &mut thread.search
            && &search.asked == query
        {
            search.hits = messages.clone();
            search.truncated = *truncated;
        }
    }

    /// The bar and its matches, under the header while the search is open.
    pub(crate) fn chat_search_bar(
        &self,
        thread: &Thread,
        group: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let search = thread.search.as_ref()?;
        let store = self.manager.store();
        let account = &thread.key.account;
        let rows = search.hits.iter().enumerate().map(|(index, hit)| {
            let who = if hit.from_me {
                translated(self.locale, "You").to_string()
            } else if group {
                store
                    .person_name(account, &hit.sender, hit.sender_name.as_deref())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let when = chirpy_core::util::chat_stamp(self.locale, hit.timestamp);
            let id = hit.id.clone();
            let text = one_line(&chirpy_core::text_markup::plain(
                &hit.summary_in(self.locale),
                &[],
            ));
            v_flex()
                .id(("chat-hit", index))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .reachable(tokens)
                .cursor_pointer()
                .hover(|style| style.bg(tokens.muted))
                .child(
                    div()
                        .text_size(size::META)
                        .text_color(tokens.muted_foreground)
                        .child(if who.is_empty() {
                            when
                        } else {
                            format!("{who} · {when}")
                        }),
                )
                .child(div().truncate().child(text))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to_message(&id, cx)),
                )
        });
        let note = if search.asked.is_empty() {
            None
        } else if search.hits.is_empty() {
            Some(translated(self.locale, "No messages found"))
        } else if search.truncated {
            Some(translated(
                self.locale,
                "Showing only the newest matches. Type more to narrow them down.",
            ))
        } else {
            None
        };
        Some(
            v_flex()
                .id("chat-search")
                .flex_shrink_0()
                .px(px(16.))
                .py(px(8.))
                .gap(px(6.))
                .border_b_1()
                .border_color(tokens.border)
                .on_action(
                    cx.listener(|this, _: &Escape, window, cx| this.toggle_chat_search(window, cx)),
                )
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(div().flex_1().child(Input::new(&search.input)))
                        .child(
                            div()
                                .id("chat-search-close")
                                .px(px(6.))
                                .reachable(tokens)
                                .labelled(translated(self.locale, "Close search"))
                                .cursor_pointer()
                                .text_color(tokens.muted_foreground)
                                .child("✕")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.toggle_chat_search(window, cx)
                                })),
                        ),
                )
                .when(!search.hits.is_empty(), |column| {
                    column.child(
                        v_flex()
                            .id("chat-search-hits")
                            .max_h(px(LIST_HEIGHT))
                            .overflow_y_scroll()
                            .children(rows),
                    )
                })
                .when_some(note, |column, note| {
                    column.child(
                        div()
                            .text_size(size::META)
                            .text_color(tokens.muted_foreground)
                            .child(note),
                    )
                })
                .into_any_element(),
        )
    }
}
