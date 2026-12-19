//! The open chat: its messages, the composer and the info panel.
//!
//! Only the chat on screen keeps messages here ([`Thread`]); every other
//! chat's stay in its account's archive. The first page is asked for when
//! the chat opens, older pages when the reader reaches the top, and the
//! phone once the archive has nothing older. Pages fold in through
//! [`chirpy_core::messages::merge`], as in the egui window.
//!
//! A reply goes out from the number that owns the chat. With "always reply
//! from the number that owns the chat" off, the "Reply as" chip picks
//! another number for a chat with one person; the composer then says so and
//! the send button names that number. Opening a chat always starts from its
//! owner again.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, DragMoveEvent, Entity, FontWeight,
    InteractiveElement, IntoElement, ListAlignment, ListState, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, list, px,
};
use gpui_component::input::{InputEvent, Textarea, TextareaState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, ChatKind, Content, Delivery, Message};
use chirpy_core::store::{ChatKey, is_unread};

use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Look, account_chip, avatar, button, icon_of, translated};

/// How far past the visible rows the message list lays out.
const OVERDRAW: f32 = 600.;

/// The chat on screen.
pub struct Thread {
    /// The chat.
    pub key: ChatKey,
    messages: Vec<Message>,
    /// The archive has nothing older.
    complete: bool,
    loading_older: bool,
    /// The phone was asked for older history since the chat opened.
    phone_asked: bool,
    list: ListState,
    composer: Entity<TextareaState>,
    /// Who the next message goes out from: the chat's own number unless
    /// the person picked another.
    sender: AccountId,
    _subscription: Subscription,
}

/// The info panel's edge, being dragged.
#[derive(Clone)]
pub struct InfoEdge;

impl Render for InfoEdge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Shell {
    /// Opens `key`: asks for its first page, marks it read, and puts the
    /// cursor in its composer.
    pub(crate) fn open_chat(&mut self, key: ChatKey, window: &mut Window, cx: &mut Context<Self>) {
        if self.thread.as_ref().is_some_and(|thread| thread.key == key) {
            return;
        }
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .submit_on_enter(true)
                .placeholder(translated(self.locale, "Write a message"))
        });
        let subscription = cx.subscribe_in(&composer, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = event {
                this.send_composed(window, cx);
            }
        });
        let list = ListState::new(0, ListAlignment::Bottom, px(OVERDRAW));
        let shell = cx.entity().downgrade();
        list.set_scroll_handler(move |event, _, cx| {
            if event.visible_range.start == 0 {
                let _ = shell.update(cx, |shell, cx| shell.reached_top(cx));
            }
        });
        self.manager.send_in_chat(
            &key,
            Command::LoadChat {
                chat: key.chat.clone(),
                before: None,
            },
        );
        composer.update(cx, |composer, cx| composer.focus(window, cx));
        self.thread = Some(Thread {
            sender: key.account.clone(),
            key: key.clone(),
            messages: Vec::new(),
            complete: false,
            loading_older: false,
            phone_asked: false,
            list,
            composer,
            _subscription: subscription,
        });
        self.mark_read(&key);
        cx.notify();
    }

    /// Closes the chat on screen, if any.
    pub(crate) fn close_chat(&mut self) {
        self.thread = None;
        self.info_open = false;
    }

    /// The chat on screen.
    pub(crate) fn open_key(&self) -> Option<&ChatKey> {
        self.thread.as_ref().map(|thread| &thread.key)
    }

    /// Marks `key` read when it has anything unread, with read receipts when
    /// its number sends them.
    fn mark_read(&self, key: &ChatKey) {
        let unread = self.manager.store().chat(key).is_some_and(is_unread);
        if !unread {
            return;
        }
        let receipts = self
            .manager
            .roster()
            .profile(&key.account)
            .is_none_or(|profile| profile.read_receipts);
        self.manager.send_in_chat(
            key,
            Command::MarkRead {
                chat: key.chat.clone(),
                receipts,
            },
        );
    }

    /// Takes one account's event into the chat on screen, if it concerns it.
    pub(crate) fn follow_thread(&mut self, account: &AccountId, event: Event) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        if &thread.key.account != account {
            return;
        }
        match event {
            Event::Messages {
                chat,
                messages,
                older,
                complete,
            } if chat == thread.key.chat => {
                let before = thread.messages.len();
                let incoming = messages.iter().any(|message| !message.from_me);
                chirpy_core::messages::merge(&mut thread.messages, messages, older);
                let added = thread.messages.len() - before;
                if older {
                    thread.loading_older = false;
                    thread.complete = complete;
                    thread.list.splice(0..0, added);
                } else {
                    if before == 0 {
                        thread.complete = complete;
                        thread.list.reset(thread.messages.len());
                    } else {
                        thread.list.splice(before..before, added);
                        thread.list.remeasure();
                    }
                    if incoming && added > 0 {
                        let key = thread.key.clone();
                        self.mark_read(&key);
                    }
                }
            }
            Event::MessageUpdated(message) if message.chat == thread.key.chat => {
                chirpy_core::messages::merge(&mut thread.messages, vec![*message], false);
                thread.list.remeasure();
            }
            Event::HistoryUnavailable { chat, .. } if chat == thread.key.chat => {
                thread.loading_older = false;
            }
            _ => {}
        }
    }

    /// The reader reached the top: the archive's next page, then the phone.
    fn reached_top(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        if thread.loading_older {
            return;
        }
        let command = if !thread.complete {
            let Some(first) = thread.messages.first() else {
                return;
            };
            thread.loading_older = true;
            Command::LoadChat {
                chat: thread.key.chat.clone(),
                before: Some((first.timestamp, first.id.clone())),
            }
        } else if !thread.phone_asked {
            thread.phone_asked = true;
            Command::FetchOlder {
                chat: thread.key.chat.clone(),
                explicit: true,
            }
        } else {
            return;
        };
        let key = thread.key.clone();
        self.manager.send_in_chat(&key, command);
        cx.notify();
    }

    /// Sends what the composer holds, from the chosen number, and empties
    /// it. A refused send keeps the text.
    fn send_composed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let text = thread.composer.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        let command = Command::SendText {
            chat: thread.key.chat.clone(),
            text,
            quoting: None,
            mentions: Vec::new(),
            preview: None,
        };
        // The owner unless the person explicitly picked another number.
        let sent = self.manager.send_from(&thread.sender, &thread.key, command);
        if sent {
            thread
                .composer
                .update(cx, |composer, cx| composer.set_value("", window, cx));
        } else {
            log::warn!("a message was not sent: its number is gone or cannot answer this chat");
        }
        cx.notify();
    }

    /// The numbers a reply in the chat on screen may go out from: its own,
    /// and with the lock off and a chat with one person, every other one.
    fn senders(&self) -> Vec<AccountId> {
        let Some(thread) = &self.thread else {
            return Vec::new();
        };
        let person = self
            .manager
            .store()
            .chat(&thread.key)
            .is_some_and(|chat| chat.kind == ChatKind::Direct);
        if self.prefs.lock_replies || !person {
            return vec![thread.key.account.clone()];
        }
        self.manager.roster().order()
    }

    fn next_sender(&mut self, cx: &mut Context<Self>) {
        let senders = self.senders();
        let Some(thread) = &mut self.thread else {
            return;
        };
        let at = senders
            .iter()
            .position(|id| id == &thread.sender)
            .unwrap_or(0);
        if let Some(next) = senders.get((at + 1) % senders.len().max(1)) {
            thread.sender = next.clone();
        }
        cx.notify();
    }

    /// The conversation column.
    pub(crate) fn conversation(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let shown = self.thread.as_ref().and_then(|thread| {
            self.manager
                .store()
                .chat(&thread.key)
                .map(|chat| (thread, chat))
        });
        let Some((thread, chat)) = shown else {
            return v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .justify_center()
                .text_color(tokens.muted_foreground)
                .child(translated(self.locale, "Select a chat to read it"))
                .into_any_element();
        };
        let group = chat.kind == ChatKind::Group;
        let body: AnyElement = if thread.messages.is_empty() {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(tokens.muted_foreground)
                .child(translated(self.locale, "No messages loaded yet"))
                .into_any_element()
        } else {
            let tokens = *tokens;
            list(
                thread.list.clone(),
                cx.processor(move |this, index, _, _| this.message_row(index, group, &tokens)),
            )
            .flex_1()
            .into_any_element()
        };
        v_flex()
            .flex_1()
            .min_w(size::CONVERSATION_MIN)
            .h_full()
            .child(
                h_flex()
                    .id("conversation-header")
                    .h(px(56.))
                    .px(px(16.))
                    .gap(px(12.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(tokens.border)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.info_open = !this.info_open;
                        cx.notify();
                    }))
                    .child(avatar(&chat.name, chat.kind, tokens))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(size::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(chat.name.clone()),
                    ),
            )
            .child(body)
            .child(self.composer(thread, tokens, cx))
            .into_any_element()
    }

    fn message_row(&self, index: usize, group: bool, tokens: &Tokens) -> AnyElement {
        let Some(thread) = &self.thread else {
            return div().into_any_element();
        };
        let Some(message) = thread.messages.get(index) else {
            return div().into_any_element();
        };
        let previous = index.checked_sub(1).and_then(|at| thread.messages.get(at));
        let new_day = previous.is_none_or(|previous| {
            chirpy_core::util::day_key(previous.timestamp)
                != chirpy_core::util::day_key(message.timestamp)
        });
        // A group names each run of messages by its sender once.
        let named = group
            && !message.from_me
            && (new_day || previous.is_none_or(|previous| previous.sender != message.sender));
        let mine = message.from_me;
        let (text, plain) = match &message.content {
            Content::Text { text, .. } => (text.clone(), true),
            other => (other.summary_in(self.locale), false),
        };
        let sender = message.sender_name.clone().unwrap_or_else(|| {
            chirpy_core::util::phone(message.sender.split('@').next().unwrap_or_default())
        });
        let hue = chirpy_core::util::hue(&message.sender) / 360.;
        let name_color = gpui::hsla(hue, 0.55, if tokens.dark { 0.7 } else { 0.38 }, 1.);
        let meta = {
            let mut meta = chirpy_core::util::clock(message.timestamp);
            if message.edited {
                meta = format!("{} · {meta}", translated(self.locale, "edited"));
            }
            meta
        };
        v_flex()
            .w_full()
            .px(px(16.))
            .py(px(2.))
            .when(new_day, |row| {
                row.child(
                    h_flex().w_full().justify_center().py(px(8.)).child(
                        div()
                            .px(px(10.))
                            .py(px(2.))
                            .rounded_full()
                            .bg(tokens.muted)
                            .text_size(size::META)
                            .text_color(tokens.muted_foreground)
                            .child(chirpy_core::util::day_label(self.locale, message.timestamp)),
                    ),
                )
            })
            .child(
                h_flex().w_full().when(mine, |row| row.justify_end()).child(
                    v_flex()
                        .max_w(size::BUBBLE)
                        .px(px(10.))
                        .py(px(6.))
                        .gap(px(2.))
                        .rounded(px(10.))
                        .bg(tokens.bubble(mine))
                        .when(named, |bubble| {
                            bubble.child(
                                div()
                                    .text_size(size::META)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(name_color)
                                    .child(sender),
                            )
                        })
                        .when(message.forwarded, |bubble| {
                            bubble.child(
                                div()
                                    .text_size(size::META)
                                    .italic()
                                    .text_color(tokens.muted_foreground)
                                    .child(translated(self.locale, "Forwarded")),
                            )
                        })
                        .child(
                            div()
                                .when(!plain, |text| {
                                    text.italic().text_color(tokens.muted_foreground)
                                })
                                .child(text),
                        )
                        .child(
                            h_flex()
                                .justify_end()
                                .gap(px(4.))
                                .text_size(px(11.))
                                .text_color(tokens.muted_foreground)
                                .child(meta)
                                .when(mine, |meta| meta.child(ticks(message.status, tokens))),
                        ),
                ),
            )
            .into_any_element()
    }

    fn composer(
        &self,
        thread: &Thread,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let roster = self.manager.roster();
        let name_of = |id: &AccountId| {
            roster
                .profile(id)
                .map(|profile| (self.account_name(profile), tokens.tint(profile.tint)))
        };
        let owner = name_of(&thread.key.account);
        let sender = name_of(&thread.sender);
        let switched = thread.sender != thread.key.account;
        let can_switch = self.senders().len() > 1;
        let send_label = match (&sender, switched) {
            (Some((name, _)), true) => i18n::fill(
                &translated(self.locale, "Send as {name}"),
                &[("name", name)],
            )
            .into(),
            _ => translated(self.locale, "Send"),
        };
        v_flex()
            .flex_shrink_0()
            .px(px(16.))
            .py(px(10.))
            .gap(px(8.))
            .border_t_1()
            .border_color(tokens.border)
            .when(switched, |column| {
                let text = i18n::fill(
                    &translated(
                        self.locale,
                        "Sending from {sender}, not {owner}, the number this chat belongs to.",
                    ),
                    &[
                        (
                            "sender",
                            sender.as_ref().map_or("", |(name, _)| name.as_str()),
                        ),
                        (
                            "owner",
                            owner.as_ref().map_or("", |(name, _)| name.as_str()),
                        ),
                    ],
                );
                column.child(
                    h_flex()
                        .gap(px(8.))
                        .text_size(size::META)
                        .text_color(tokens.warning)
                        .child(icon_of(IconName::TriangleAlert, tokens.warning))
                        .child(div().flex_1().min_w_0().child(text)),
                )
            })
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_end()
                    .child(
                        h_flex()
                            .id("reply-as")
                            .h(px(32.))
                            .gap(px(6.))
                            .flex_shrink_0()
                            .text_size(size::META)
                            .text_color(tokens.muted_foreground)
                            .when(can_switch, |chip| {
                                chip.cursor_pointer().on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.next_sender(cx)),
                                )
                            })
                            .child(translated(self.locale, "Reply as"))
                            .when_some(sender, |row, (name, tint)| {
                                row.child(account_chip(name, tint, tokens))
                            })
                            .when(can_switch, |row| {
                                row.child(icon_of(
                                    IconName::ChevronsUpDown,
                                    tokens.muted_foreground,
                                ))
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Textarea::new(&thread.composer)),
                    )
                    .child(button("send", send_label, Look::Primary, tokens).on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.send_composed(window, cx)
                        }),
                    )),
            )
    }

    /// The info panel, with its edge dragged to resize it.
    pub(crate) fn info(&self, tokens: &Tokens) -> impl IntoElement {
        let chat = self
            .open_key()
            .and_then(|key| self.manager.store().chat(key).map(|chat| (key, chat)));
        let owner = chat.and_then(|(key, _)| self.manager.roster().profile(&key.account));
        let border = tokens.border;
        let accent = tokens.accent;
        // The panel gives way before the conversation does: a width saved
        // in a wider window shrinks to fit, down to its least.
        h_flex()
            .h_full()
            .w(px(self.prefs.info_width) + EDGE)
            .min_w(size::INFO_MIN + EDGE)
            .flex_shrink(1.)
            .child(
                div()
                    .id("info-edge")
                    .w(EDGE)
                    .h_full()
                    .cursor_col_resize()
                    .bg(border)
                    .hover(move |style| style.bg(accent))
                    .on_drag(InfoEdge, |edge, _, _, cx| cx.new(|_| edge.clone())),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .p(px(16.))
                    .gap(px(8.))
                    .bg(tokens.panel)
                    .items_center()
                    .when_some(chat, |panel, (_, chat)| {
                        panel
                            .child(avatar(&chat.name, chat.kind, tokens))
                            .child(
                                div()
                                    .text_size(size::TITLE)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(chat.name.clone()),
                            )
                            .when(chat.kind == ChatKind::Direct, |panel| {
                                panel.child(div().text_color(tokens.muted_foreground).child(
                                    chirpy_core::util::phone(
                                        chat.id.split('@').next().unwrap_or_default(),
                                    ),
                                ))
                            })
                    })
                    .when_some(owner, |panel, profile| {
                        panel.child(
                            h_flex()
                                .gap(px(6.))
                                .pt(px(8.))
                                .text_size(size::META)
                                .text_color(tokens.muted_foreground)
                                .child(translated(self.locale, "In"))
                                .child(account_chip(
                                    self.account_name(profile),
                                    tokens.tint(profile.tint),
                                    tokens,
                                )),
                        )
                    }),
            )
    }

    /// Follows the info panel's edge while it is dragged.
    pub(crate) fn drag_info_edge(
        &mut self,
        event: &DragMoveEvent<InfoEdge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let width = window.viewport_size().width - event.event.position.x;
        let width = width.clamp(size::INFO_MIN, size::INFO_MAX);
        self.prefs.info_width = f32::from(width);
        cx.notify();
    }
}

/// The grip between the conversation and the info panel.
const EDGE: Pixels = px(5.);

/// The delivery marks on one of our messages.
fn ticks(status: Delivery, tokens: &Tokens) -> impl IntoElement {
    let (marks, color) = match status {
        Delivery::Pending => ("◷", tokens.muted_foreground),
        Delivery::Sent => ("✓", tokens.muted_foreground),
        Delivery::Delivered => ("✓✓", tokens.muted_foreground),
        Delivery::Read | Delivery::Played => ("✓✓", tokens.accent),
        Delivery::Failed => ("!", tokens.warning),
        Delivery::None => ("", tokens.muted_foreground),
    };
    div().text_color(color).child(SharedString::from(marks))
}
