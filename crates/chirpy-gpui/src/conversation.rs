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

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, ExternalPaths, FontWeight,
    InteractiveElement, IntoElement, ListAlignment, ListState, ParentElement,
    StatefulInteractiveElement, Styled, Subscription, Window, div, list,
};
use gpui_component::input::{Escape, InputEvent, MoveDown, MoveUp, Textarea, TextareaState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, Chat, ChatActivity, ChatKind, Message};
use chirpy_core::store::{ChatKey, is_unread};

use crate::calls::round;
use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{
    Look, Reachable as _, account_chip, avatar_with, button, icon_of, one_line, translated,
};

/// How far past the visible rows the message list lays out.
const OVERDRAW: f32 = 600.;
/// How often "typing…" is sent again while the person keeps typing;
/// WhatsApp lets it lapse on its own after a while.
const COMPOSING_EVERY: Duration = Duration::from_secs(10);
/// How long after the phone's answer it may be asked for older history again.
const PHONE_PAUSE: Duration = Duration::from_secs(5);

/// The chat on screen.
pub struct Thread {
    /// The chat.
    pub key: ChatKey,
    pub(crate) messages: Vec<Message>,
    /// The archive has nothing older.
    pub(crate) complete: bool,
    pub(crate) loading_older: bool,
    /// The phone was asked for older history and has not said it has more.
    phone_asked: bool,
    /// When the phone last answered a request for older history.
    phone_answered: Option<Instant>,
    pub(crate) list: ListState,
    pub(crate) composer: Entity<TextareaState>,
    /// Who the next message goes out from: the chat's own number unless
    /// the person picked another.
    pub(crate) sender: AccountId,
    /// The message the next one quotes.
    pub(crate) reply: Option<Reply>,
    /// The message the composer is editing.
    pub(crate) editing: Option<String>,
    /// Files waiting to go with the next send, and whether they go as
    /// documents with their original bytes.
    pub(crate) attached: crate::compose::Attached,
    /// The people picked from the `@` list, whose names the send turns into
    /// mentions.
    pub(crate) mentions: Vec<chirpy_core::model::ComposerMention>,
    /// The preview of the link being typed, and which pause it belongs to.
    pub(crate) preview: Option<crate::link_preview::Preview>,
    pub(crate) preview_pause: u64,
    /// The emoji panel above the composer, while it is open.
    pub(crate) picker: Option<crate::picker::Picker>,
    /// The message whose reaction bar is open, from its hover button.
    pub(crate) reacting: Option<String>,
    /// The list above the composer completing what is typed.
    pub(crate) suggest: Option<crate::suggest::Suggest>,
    /// The messages ticked while selecting several.
    pub(crate) selection: Option<crate::select::Selection>,
    /// The chat's starred messages.
    pub(crate) stars: HashSet<String>,
    /// How many messages were unread when the chat opened.
    unread_at_open: u32,
    /// Where the unread messages begin, and how many there were.
    pub(crate) first_unread: Option<(usize, u32)>,
    /// The reader left the newest message: scrolled up, or was taken to an
    /// earlier one.
    pub(crate) away: bool,
    /// How many messages from others arrived while the reader was away.
    arrived: usize,
    /// When "typing…" last went out.
    composing_at: Option<Instant>,
    /// The chat's attachments: what was asked for and what waits.
    pub(crate) media: crate::media::Media,
    /// The chat's pins, newest first, as the worker last listed them.
    pub(crate) pins: Vec<chirpy_core::archive::Pinned>,
    /// The pin the bar shows, by message id.
    pub(crate) pin_shown: Option<String>,
    /// The search bar, while it is open.
    pub(crate) search: Option<crate::chat_search::ChatSearch>,
    /// The message a jump asked history for, and the oldest one loaded then:
    /// asking again from the same place would find nothing new.
    pub(crate) until_asked: Option<(String, String)>,
    _subscription: Subscription,
}

/// Someone typing or recording in a chat.
#[derive(Clone, Debug)]
pub struct Typist {
    /// Who.
    pub sender: String,
    /// Typing or recording.
    pub activity: ChatActivity,
    /// When we heard; a stop that never came lapses after [`TYPING_LAPSES`].
    pub since: Instant,
}

/// How long a "typing…" with no word since stays on screen.
const TYPING_LAPSES: Duration = Duration::from_secs(25);

/// The message a reply quotes, as the composer shows it.
#[derive(Clone, Debug)]
pub struct Reply {
    /// The quoted message.
    pub id: String,
    /// Who wrote it.
    pub who: String,
    /// What it said, on one line.
    pub summary: String,
}

impl Shell {
    /// Opens `key`: asks for its first page, marks it read, and puts the
    /// cursor in its composer.
    pub(crate) fn open_chat(&mut self, key: ChatKey, window: &mut Window, cx: &mut Context<Self>) {
        if self.thread.as_ref().is_some_and(|thread| thread.key == key) {
            return;
        }
        self.close_chat(cx);
        let draft = self.drafts.get(&key).cloned().unwrap_or_default();
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .submit_on_enter(true)
                .placeholder(translated(self.locale, "Write a message"))
                .default_value(draft)
        });
        let subscription =
            cx.subscribe_in(
                &composer,
                window,
                |this, _, event, window, cx| match event {
                    InputEvent::PressEnter { shift: false, .. } => {
                        // Enter picks from an open list before it sends.
                        if !this.pick_suggestion(None, window, cx) {
                            this.send_composed(window, cx)
                        }
                    }
                    InputEvent::Change => {
                        this.composing(cx);
                        this.refresh_suggestions(cx);
                        this.watch_link_preview(cx);
                    }
                    _ => {}
                },
            );
        let list = ListState::new(0, ListAlignment::Bottom, px(OVERDRAW));
        let shell = cx.entity().downgrade();
        list.set_scroll_handler(move |event, _, cx| {
            let (top, away) = (event.visible_range.start == 0, event.is_scrolled);
            let _ = shell.update(cx, |shell, cx| {
                if top {
                    shell.reached_top(cx);
                }
                shell.scrolled(away, cx);
            });
        });
        self.manager.send_in_chat(
            &key,
            Command::LoadChat {
                chat: key.chat.clone(),
                before: None,
            },
        );
        self.load_pins(&key);
        self.avatars.revalidate(
            &self.manager,
            &key.account,
            &key.chat,
            false,
            std::time::Instant::now(),
        );
        composer.update(cx, |composer, cx| composer.focus(window, cx));
        let unread_at_open = self
            .manager
            .store()
            .chat(&key)
            .map_or(0, |chat| chat.unread);
        self.thread = Some(Thread {
            sender: key.account.clone(),
            key: key.clone(),
            messages: Vec::new(),
            complete: false,
            loading_older: false,
            phone_asked: false,
            phone_answered: None,
            list,
            composer,
            reply: None,
            editing: None,
            attached: Default::default(),
            mentions: Vec::new(),
            preview: None,
            preview_pause: 0,
            picker: None,
            reacting: None,
            suggest: None,
            selection: None,
            stars: HashSet::new(),
            unread_at_open,
            first_unread: None,
            away: false,
            arrived: 0,
            composing_at: None,
            media: Default::default(),
            pins: Vec::new(),
            pin_shown: None,
            search: None,
            until_asked: None,
            _subscription: subscription,
        });
        self.mark_read(&key);
        self.shown.clear(&key, cx);
        cx.notify();
    }

    /// Escape with a chat open and nothing over it: one step back per press.
    /// What is open in the chat closes first (ticked messages, a list, the
    /// emoji panel, the search, a quote or an edit, the info panel), then
    /// the chat itself. It never closes over a recording or files waiting
    /// to be sent, which closing would throw away.
    pub(crate) fn step_out_of_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cancel_selection() || self.close_suggestions(cx) || self.close_picker(cx) {
            return;
        }
        let Some(thread) = &self.thread else {
            return;
        };
        if thread.search.is_some() {
            return self.escape_chat_search(window, cx);
        }
        if self.cancel_compose_mode(window, cx) {
            return;
        }
        if self.info_open {
            self.info_open = false;
            self.forget_group_panel();
            return;
        }
        let held = self
            .thread
            .as_ref()
            .is_some_and(|thread| !thread.attached.is_empty());
        if held || self.recording_here() {
            return;
        }
        self.close_chat(cx);
    }

    /// Closes the chat on screen, if any, keeping what its composer held
    /// as the chat's draft.
    pub(crate) fn close_chat(&mut self, cx: &mut Context<Self>) {
        self.stop_video(cx);
        self.animations.borrow_mut().clear(cx);
        let Some(thread) = self.thread.take() else {
            return;
        };
        self.info_open = false;
        self.info_edit = None;
        self.forget_group_panel();
        if thread.composing_at.is_some() {
            self.manager.send_in_chat(
                &thread.key,
                Command::Composing {
                    chat: thread.key.chat.clone(),
                    composing: false,
                },
            );
        }
        // An edit in progress is not a draft.
        let text = if thread.editing.is_some() {
            String::new()
        } else {
            thread.composer.read(cx).value().to_string()
        };
        self.keep_draft(&thread.key, text);
    }

    /// Remembers `text` as the draft of `key`, in the archive too, when it
    /// changed.
    fn keep_draft(&mut self, key: &ChatKey, text: String) {
        let kept = self.drafts.get(key).map_or("", String::as_str);
        if kept.trim() == text.trim() {
            return;
        }
        self.manager.send_in_chat(
            key,
            Command::SaveDraft {
                chat: key.chat.clone(),
                text: text.clone(),
            },
        );
        if text.trim().is_empty() {
            self.drafts.remove(key);
        } else {
            self.drafts.insert(key.clone(), text);
        }
    }

    /// Tells the chat we are typing, at most every [`COMPOSING_EVERY`].
    fn composing(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        if thread.composer.read(cx).value().trim().is_empty() {
            return;
        }
        if thread
            .composing_at
            .is_some_and(|at| at.elapsed() < COMPOSING_EVERY)
        {
            return;
        }
        thread.composing_at = Some(Instant::now());
        let key = thread.key.clone();
        self.manager.send_in_chat(
            &key,
            Command::Composing {
                chat: key.chat.clone(),
                composing: true,
            },
        );
    }

    /// The chat on screen.
    pub(crate) fn open_key(&self) -> Option<&ChatKey> {
        self.thread.as_ref().map(|thread| &thread.key)
    }

    /// Marks `key` read when it has anything unread, with read receipts when
    /// its number sends them.
    pub(crate) fn mark_read(&self, key: &ChatKey) {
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

    /// Keeps what an event says about chats not on screen: their drafts and
    /// who is typing in them.
    pub(crate) fn follow_activity(&mut self, account: &AccountId, event: &Event) {
        match event {
            Event::Drafts(drafts) => {
                for (chat, text) in drafts {
                    let key = ChatKey::new(account.clone(), chat.clone());
                    if text.trim().is_empty() {
                        self.drafts.remove(&key);
                    } else {
                        self.drafts.insert(key, text.clone());
                    }
                }
            }
            Event::Typing {
                chat,
                sender,
                activity,
            } => {
                let key = ChatKey::new(account.clone(), chat.clone());
                let typists = self.typing.entry(key.clone()).or_default();
                typists.retain(|typist| &typist.sender != sender);
                if let Some(activity) = activity {
                    typists.push(Typist {
                        sender: sender.clone(),
                        activity: *activity,
                        since: Instant::now(),
                    });
                }
                if typists.is_empty() {
                    self.typing.remove(&key);
                }
            }
            Event::Presence {
                id,
                online,
                last_seen,
            } => {
                self.presence.insert(
                    ChatKey::new(account.clone(), id.clone()),
                    (*online, *last_seen),
                );
            }
            // A message from someone ends their typing.
            Event::Messages { chat, messages, .. } => {
                let key = ChatKey::new(account.clone(), chat.clone());
                if let Some(typists) = self.typing.get_mut(&key) {
                    typists.retain(|typist| {
                        !messages
                            .iter()
                            .any(|message| message.sender == typist.sender)
                    });
                }
            }
            _ => {}
        }
    }

    /// The line under a chat's name: who is typing, else for a person
    /// whether they are online or when they were last seen.
    fn status_line(&self, key: &ChatKey, group: bool) -> Option<String> {
        self.typing_line(key, group).or_else(|| {
            // A group has no presence of its own.
            if group {
                return None;
            }
            let (online, last_seen) = *self.presence.get(key)?;
            if online {
                return Some(translated(self.locale, "online").to_string());
            }
            let stamp = chirpy_core::util::chat_stamp(self.locale, last_seen?);
            Some(i18n::fill(
                &translated(self.locale, "last seen {when}"),
                &[("when", &stamp)],
            ))
        })
    }

    /// "typing…" for a chat, naming who in a group; `None` when nobody is.
    pub(crate) fn typing_line(&self, key: &ChatKey, group: bool) -> Option<String> {
        let typist = self
            .typing
            .get(key)?
            .iter()
            .rev()
            .find(|typist| typist.since.elapsed() < TYPING_LAPSES)?;
        let recording = typist.activity == ChatActivity::RecordingAudio;
        if !group {
            let line = if recording {
                translated(self.locale, "recording audio…")
            } else {
                translated(self.locale, "typing…")
            };
            return Some(line.to_string());
        }
        let name = self
            .manager
            .store()
            .person_name(&key.account, &typist.sender, None)
            .unwrap_or_default();
        let line = if recording {
            translated(self.locale, "{name} is recording audio…")
        } else {
            translated(self.locale, "{name} is typing…")
        };
        Some(i18n::fill(&line, &[("name", &name)]))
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
                let from_others = messages.iter().filter(|message| !message.from_me).count();
                let incoming = from_others > 0;
                chirpy_core::messages::merge(&mut thread.messages, messages, older);
                let added = thread.messages.len() - before;
                if older {
                    thread.loading_older = false;
                    thread.complete = complete;
                    thread.list.splice(0..0, added);
                    if let Some((at, _)) = &mut thread.first_unread {
                        *at += added;
                    }
                } else {
                    if before == 0 {
                        thread.complete = complete;
                        thread.list.reset(thread.messages.len());
                        let unread = thread.unread_at_open as usize;
                        if unread > 0 && unread <= thread.messages.len() {
                            let at = thread.messages.len() - unread;
                            thread.first_unread = Some((at, thread.unread_at_open));
                            thread.list.scroll_to_reveal_item(at);
                            thread.away = at + 1 < thread.messages.len();
                        }
                    } else {
                        thread.list.splice(before..before, added);
                        thread.list.remeasure();
                        if thread.away {
                            thread.arrived += from_others.min(added);
                        }
                    }
                    // Read only while someone can see it.
                    if incoming && added > 0 && self.focused && self.lock.is_none() {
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
            Event::OlderFetched { chat, more, silent } if chat == thread.key.chat => {
                // The phone's page is in the archive, which now holds more
                // than was paged: the next reach for the top reads it.
                thread.complete = false;
                if !silent {
                    // The reader's own request was answered: the phone may be
                    // asked again while it says it has more.
                    thread.phone_asked = !more;
                    thread.phone_answered = Some(Instant::now());
                }
            }
            Event::MessageDeleted { chat, id } if chat == thread.key.chat => {
                if let Some(at) = thread.messages.iter().position(|message| message.id == id) {
                    thread.messages.remove(at);
                    thread.list.splice(at..at + 1, 0);
                    if let Some((unread, _)) = &mut thread.first_unread
                        && *unread > at
                    {
                        *unread -= 1;
                    }
                }
            }
            Event::Stars { chat, ids } if chat == thread.key.chat => {
                thread.stars = ids.into_iter().collect();
            }
            Event::StarChanged {
                chat,
                message,
                starred,
                ..
            } if chat == thread.key.chat => {
                if starred {
                    thread.stars.insert(message);
                } else {
                    thread.stars.remove(&message);
                }
            }
            _ => {}
        }
    }

    /// Drops what a clear took from the chat on screen: every message up to
    /// `through`, and anything pointing at one.
    pub(crate) fn clear_thread(&mut self, key: &ChatKey, through: i64) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        if &thread.key != key {
            return;
        }
        thread
            .messages
            .retain(|message| message.timestamp > through);
        // Nothing older is left here, and the phone no longer has it either.
        thread.complete = true;
        thread.phone_asked = true;
        thread.loading_older = false;
        thread.first_unread = None;
        thread.stars.clear();
        let loaded = |id: &str| thread.messages.iter().any(|message| message.id == id);
        if thread
            .reply
            .as_ref()
            .is_some_and(|reply| !loaded(&reply.id))
        {
            thread.reply = None;
        }
        if thread.editing.as_deref().is_some_and(|id| !loaded(id)) {
            thread.editing = None;
        }
        thread.list.reset(thread.messages.len());
    }

    /// The reader reached the top: the archive's next page, then the phone.
    /// The phone is asked again only a while after its last answer, so a
    /// phone that says it has more and sends nothing is not asked in a loop.
    /// Follows the reader's scrolling: whether it left the newest message.
    fn scrolled(&mut self, away: bool, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        if thread.away == away {
            return;
        }
        thread.away = away;
        if !away {
            thread.arrived = 0;
        }
        cx.notify();
    }

    /// Returns to the newest message.
    fn jump_to_latest(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        thread.list.scroll_to_end();
        thread.away = false;
        thread.arrived = 0;
        cx.notify();
    }

    /// The round button over the messages' corner that returns to the
    /// newest one, with how many arrived meanwhile. Drawn only while the
    /// reader is away from it.
    fn latest_button(
        &self,
        thread: &Thread,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let last = thread.messages.len().checked_sub(1)?;
        let end = thread
            .list
            .bounds_for_item(last)
            .map(|bounds| (bounds.bottom(), thread.list.viewport_bounds().bottom()));
        if !away_from_latest(thread.away, end) {
            return None;
        }
        Some(
            div()
                .absolute()
                .right(px(16.))
                .bottom(px(12.))
                .child(
                    div()
                        .id("jump-to-latest")
                        .reachable(tokens)
                        .labelled(translated(self.locale, "Latest messages"))
                        .size(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(tokens.panel)
                        .border_1()
                        .border_color(tokens.border)
                        .shadow_md()
                        .cursor_pointer()
                        .hover(|style| style.bg(tokens.muted))
                        .child(icon_of(IconName::ChevronDown, tokens.muted_foreground))
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.jump_to_latest(cx)),
                        ),
                )
                .when(thread.arrived > 0, |button| {
                    button.child(
                        div()
                            .absolute()
                            .top(px(-7.))
                            .right(px(-4.))
                            .child(crate::widgets::badge(thread.arrived, tokens)),
                    )
                })
                .into_any_element(),
        )
    }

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
        } else if !thread.phone_asked
            && thread
                .phone_answered
                .is_none_or(|at| at.elapsed() >= PHONE_PAUSE)
        {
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

    /// `text` with the people picked from the `@` list written as WhatsApp's
    /// tokens, and the ids they stand for.
    fn encoded(&self, thread: &Thread, text: String) -> (String, Vec<String>) {
        let chat = self.manager.store().chat(&thread.key);
        let participants = chat
            .map(|chat| chat.participants.clone())
            .unwrap_or_default();
        let everyone = chat.is_some_and(|chat| chat.can_mention_everyone());
        chirpy_core::mentions::encode(
            text,
            &participants,
            thread.mentions.clone(),
            everyone,
            &chirpy_core::mentions::everyone_alias(self.locale),
        )
    }

    /// Sends what the composer holds, from the chosen number, and empties
    /// it. A refused send keeps the text.
    fn send_composed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let text = thread.composer.read(cx).value().trim().to_string();
        let files = thread.attached.paths.clone();
        let pictures = thread.attached.pictures.clone();
        if text.is_empty() && files.is_empty() && pictures.is_empty() {
            return;
        }
        // The worker refuses a send while its number is offline, so what was
        // written stays in the composer for when it is back.
        if !self.connected(&thread.sender) {
            self.say_offline(cx);
            return;
        }
        let chat = thread.key.chat.clone();
        let quoting = thread.reply.as_ref().map(|reply| reply.id.clone().into());
        // Only a preview ready for this very text goes with it; one still
        // loading is not waited for.
        let preview = thread.preview_for(&text);
        let (text, mentions) = self.encoded(thread, text);
        // The caption and the quote go with the first thing sent, as
        // WhatsApp sends them.
        let mut commands = Vec::new();
        match &thread.editing {
            None if !files.is_empty() || !pictures.is_empty() => {
                let mut caption = (!text.is_empty()).then_some(text);
                let mut mentions = Some(mentions);
                let mut quoting = quoting;
                let view_once =
                    thread.attached.sends_once() && ChatKind::from_id(&chat) != ChatKind::Broadcast;
                if !files.is_empty() {
                    commands.push(Command::SendFiles {
                        chat: chat.clone(),
                        paths: files,
                        documents: thread.attached.as_files,
                        view_once,
                        caption: caption.take(),
                        mentions: mentions.take().unwrap_or_default(),
                        quoting: quoting.take(),
                    });
                }
                for picture in pictures {
                    commands.push(Command::SendImage {
                        chat: chat.clone(),
                        width: picture.width,
                        height: picture.height,
                        rgba: Arc::unwrap_or_clone(picture.rgba),
                        view_once,
                        caption: caption.take(),
                        mentions: mentions.take().unwrap_or_default(),
                        quoting: quoting.take(),
                    });
                }
            }
            Some(id) => commands.push(Command::EditText {
                chat,
                id: id.clone(),
                text,
                mentions,
            }),
            None => commands.push(Command::SendText {
                chat,
                text,
                quoting,
                mentions,
                preview,
            }),
        }
        // The owner unless the person explicitly picked another number.
        let sent = commands
            .into_iter()
            .all(|command| self.manager.send_from(&thread.sender, &thread.key, command));
        if !sent {
            log::warn!("a message was not sent: its number is gone or cannot answer this chat");
            return;
        }
        let key = thread.key.clone();
        if let Some(thread) = &mut self.thread {
            thread.reply = None;
            thread.editing = None;
            thread.attached = Default::default();
            thread.mentions.clear();
            thread.suggest = None;
            // Whatever is typed next is watched afresh, the same link included.
            thread.preview = None;
            thread.composing_at = None;
            thread
                .composer
                .update(cx, |composer, cx| composer.set_value("", window, cx));
        }
        self.keep_draft(&key, String::new());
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
        // A quote or an edit names a message of the chat's own number.
        let bound = thread.reply.is_some() || thread.editing.is_some();
        if self.prefs.lock_replies || !person || bound {
            return vec![thread.key.account.clone()];
        }
        self.manager.roster().order()
    }

    /// Up in an empty composer edits our last message, while WhatsApp still
    /// allows it.
    fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let now = chirpy_core::util::now();
        let last = self.thread.as_ref().and_then(|thread| {
            thread
                .messages
                .iter()
                .rev()
                .find(|message| message.from_me)
                .filter(|message| chirpy_core::messages::can_edit(message, now))
                .map(|message| message.id.clone())
        });
        match last {
            Some(id) => {
                self.start_edit(&id, window, cx);
                true
            }
            None => false,
        }
    }

    /// Drops the quote or the edit the composer holds; an edit takes its
    /// text with it.
    fn cancel_compose_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(thread) = &mut self.thread else {
            return false;
        };
        if thread.editing.take().is_some() {
            thread
                .composer
                .update(cx, |composer, cx| composer.set_value("", window, cx));
        } else if thread.reply.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// Up in an empty composer edits our last message; otherwise the
    /// cursor moves as usual. The text box binds Up to an action, so the
    /// composer takes it in the capture phase, before the box.
    fn composer_up(&mut self, _: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
        if self.move_suggestion(false, cx) {
            cx.stop_propagation();
            return;
        }
        let ready = self.thread.as_ref().is_some_and(|thread| {
            thread.editing.is_none() && thread.composer.read(cx).value().is_empty()
        });
        if ready && self.edit_last(window, cx) {
            cx.stop_propagation();
        }
    }

    /// Down moves through an open list.
    fn composer_down(&mut self, _: &MoveDown, _: &mut Window, cx: &mut Context<Self>) {
        if self.move_suggestion(true, cx) {
            cx.stop_propagation();
        }
    }

    /// Escape closes an open list, else drops a quote or an edit.
    fn composer_escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_suggestions(cx)
            || self.close_picker(cx)
            || self.cancel_compose_mode(window, cx)
        {
            cx.stop_propagation();
        }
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
        let wallpaper = self.wallpaper_layer(&thread.key.account, tokens);
        let body: AnyElement = if thread.messages.is_empty() {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .text_color(tokens.muted_foreground)
                .child(translated(self.locale, "No messages loaded yet"))
                .into_any_element()
        } else {
            let tokens = *tokens;
            list(
                thread.list.clone(),
                cx.processor(move |this, index, _, cx| {
                    let row = this.message_row(index, group, &tokens, cx);
                    this.with_images(row)
                }),
            )
            .size_full()
            .into_any_element()
        };
        // The wallpaper sits behind the bubbles, which carry their own fills.
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(wallpaper)
            .child(body)
            .children(self.latest_button(thread, tokens, cx))
            .into_any_element();
        v_flex()
            .id("conversation")
            .flex_1()
            // Beside the info panel the conversation gives up some room, so
            // the panel keeps its width in a window of the default size.
            .min_w(if self.info_open && !self.fit.info_over {
                size::conversation_min() - px(80.)
            } else {
                px(self.fit.conversation)
            })
            .h_full()
            // Files dropped anywhere on the chat wait in the composer.
            .drag_over::<ExternalPaths>({
                let muted = tokens.muted;
                move |style, _, _, _| style.bg(muted)
            })
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.attach(paths.paths().to_vec(), cx)
            }))
            .child(
                h_flex()
                    .id("conversation-header")
                    .h(px(56.))
                    .px(px(16.))
                    .gap(px(12.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(tokens.border)
                    .reachable(tokens)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.info_open = !this.info_open;
                        this.forget_group_panel();
                        cx.notify();
                    }))
                    .child(avatar_with(
                        self.profile_picture(&thread.key.account, &chat.id, false),
                        &chat.name,
                        chat.kind,
                        tokens,
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(size::title())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(chat.name.clone()),
                            )
                            .when_some(self.status_line(&thread.key, group), |title, line| {
                                title.child(
                                    div()
                                        .truncate()
                                        .text_size(size::meta())
                                        .text_color(tokens.accent)
                                        .child(line),
                                )
                            })
                            .when_some(
                                group
                                    .then(|| self.community_line(&thread.key.account, chat))
                                    .flatten(),
                                |title, line| {
                                    title.child(
                                        div()
                                            .truncate()
                                            .text_size(size::meta())
                                            .text_color(tokens.muted_foreground)
                                            .child(line),
                                    )
                                },
                            ),
                    )
                    .child(
                        round(
                            "chat-search-open",
                            IconName::Search,
                            tokens.muted_foreground,
                            tokens,
                        )
                        .labelled(translated(self.locale, "Search in this chat"))
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| {
                                // The header's own click opens the info panel.
                                cx.stop_propagation();
                                this.toggle_chat_search(window, cx)
                            },
                        )),
                    )
                    .when_some(
                        self.community_of(&thread.key.account, chat).cloned(),
                        |header, community| {
                            header.child(self.community_switcher(&thread.key, &community, cx))
                        },
                    )
                    .when_some(
                        self.call_buttons(&thread.key, chat.kind, tokens, cx),
                        |header, buttons| header.child(buttons),
                    )
                    .child(self.chat_menu_button(&thread.key, chat, cx)),
            )
            .when_some(self.pin_bar(thread, tokens, cx), |column, bar| {
                column.child(bar)
            })
            .when_some(
                self.chat_search_bar(thread, group, tokens, cx),
                |column, bar| column.child(bar),
            )
            .child(body)
            .child(if thread.selecting() {
                self.selection_bar(thread, tokens, cx)
            } else if let Some(notice) = self.composer_notice(&thread.key, chat, tokens, cx) {
                notice
            } else {
                self.composer(thread, tokens, cx).into_any_element()
            })
            .into_any_element()
    }

    /// What stands in the composer's place where nothing can be written:
    /// a blocked person (with Unblock), a channel, a group we left, or one
    /// where only admins post. `None` where the composer is drawn.
    fn composer_notice(
        &self,
        key: &ChatKey,
        chat: &Chat,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let blocked = self.block_item(key).filter(|item| item.blocked);
        let notice = match notice_of(chat, blocked.is_some(), self.our_ids(key)) {
            Notice::None => return None,
            Notice::Blocked => translated(self.locale, "You blocked this contact"),
            Notice::Channel => translated(self.locale, "Only the channel's admins can post here"),
            Notice::LeftChannel => translated(self.locale, "You left this channel"),
            Notice::LeftGroup => translated(self.locale, "You left this group"),
            Notice::AdminsOnly => translated(self.locale, "Only admins can send messages"),
        };
        let unblock = blocked.map(|item| {
            let key = key.clone();
            button(
                "composer-unblock",
                translated(self.locale, "Unblock"),
                Look::Plain,
                tokens,
            )
            .when(!item.enabled, |button| button.opacity(0.5))
            .when(item.enabled, |button| {
                button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.confirm_block(key.clone(), false, false, cx)
                }))
            })
        });
        Some(
            v_flex()
                .id("composer-notice")
                .flex_shrink_0()
                .items_center()
                .gap(px(8.))
                .px(px(16.))
                .py(px(14.))
                .border_t_1()
                .border_color(tokens.border)
                .text_color(tokens.muted_foreground)
                .child(notice)
                .children(unblock)
                .into_any_element(),
        )
    }

    /// Our own ids on `key`'s number, its phone id and its privacy id.
    fn our_ids(&self, key: &ChatKey) -> Vec<String> {
        self.manager
            .store()
            .account(&key.account)
            .map(|state| {
                [state.me.clone(), state.me_lid.clone()]
                    .into_iter()
                    .flatten()
                    .collect()
            })
            .unwrap_or_default()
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
        // A channel takes text from the number that runs it, and nothing else.
        let channel = thread.key.chat.ends_with("@newsletter");
        let can_switch = !channel && self.senders().len() > 1;
        let compact = self.info_open;
        let send_label = match (&sender, switched) {
            _ if thread.editing.is_some() => translated(self.locale, "Save"),
            (Some((name, _)), true) => i18n::fill(
                &translated(self.locale, "Send as {name}"),
                &[("name", name)],
            )
            .into(),
            _ => translated(self.locale, "Send"),
        };
        let mode = match (&thread.editing, &thread.reply) {
            (Some(_), _) => Some((translated(self.locale, "Editing message").to_string(), None)),
            (None, Some(reply)) => Some((reply.who.clone(), Some(one_line(&reply.summary)))),
            (None, None) => None,
        };
        // A picture or copied files on the clipboard are staged, not typed.
        let shell = cx.entity().downgrade();
        let paste = move |item: &gpui::ClipboardItem, _: &mut Window, cx: &mut gpui::App| {
            shell
                .update(cx, |shell, cx| shell.paste_clipboard(item, cx))
                .unwrap_or(false)
        };
        v_flex()
            .id("composer")
            .flex_shrink_0()
            .px(px(16.))
            .py(px(10.))
            .gap(px(8.))
            .border_t_1()
            .border_color(tokens.border)
            .capture_action(cx.listener(Self::composer_up))
            .capture_action(cx.listener(Self::composer_down))
            .capture_action(cx.listener(Self::composer_escape))
            .when_some(
                self.upload_strips(&thread.key, tokens, cx),
                |column, strips| column.child(strips),
            )
            .when_some(mode, |column, (title, summary)| {
                column.child(
                    h_flex()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .border_l_2()
                        .border_color(tokens.accent)
                        .bg(tokens.muted)
                        .text_size(size::meta())
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tokens.accent)
                                        .child(title),
                                )
                                .when_some(summary, |text, summary| {
                                    text.child(
                                        div()
                                            .truncate()
                                            .text_color(tokens.muted_foreground)
                                            .child(summary),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .id("cancel-compose-mode")
                                .px(px(6.))
                                .reachable(tokens)
                                .cursor_pointer()
                                .text_color(tokens.muted_foreground)
                                .child("✕")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.cancel_compose_mode(window, cx);
                                })),
                        ),
                )
            })
            .when_some(self.suggestions(thread, tokens, cx), |column, list| {
                column.child(list)
            })
            .when_some(self.picker_panel(thread, tokens, cx), |column, panel| {
                column.child(panel)
            })
            .when_some(
                self.link_preview_card(thread, tokens, cx),
                |column, card| column.child(card),
            )
            .when(!thread.attached.is_empty(), |column| {
                column.child(self.attached_strip(thread, tokens, cx))
            })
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
                        .text_size(size::meta())
                        .text_color(tokens.warning)
                        .child(icon_of(IconName::TriangleAlert, tokens.warning))
                        .child(div().flex_1().min_w_0().child(text)),
                )
            })
            .child(
                // One row, as on the phone: + for what is not text, the field
                // with who replies and the emoji button inside it, and one
                // round button that sends, or records while there is nothing
                // to send.
                h_flex().gap(px(8.)).items_end().map(|row| {
                    if self.recording_here() {
                        return row.child(self.recording_row(tokens, cx));
                    }
                    let editing = thread.editing.is_some();
                    let empty = thread.composer.read(cx).value().trim().is_empty()
                        && thread.attached.is_empty();
                    let reply_as = h_flex()
                        .id("reply-as")
                        .h(px(28.))
                        .gap(px(4.))
                        .flex_shrink_0()
                        .px(px(8.))
                        .rounded_full()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .bg(tokens.muted)
                        .when(can_switch, |chip| {
                            chip.reachable(tokens)
                                .cursor_pointer()
                                .hover(|style| style.bg(tokens.selected))
                                .on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.next_sender(cx)),
                                )
                        })
                        .when_some(sender.clone(), |chip, (name, tint)| {
                            let label = i18n::fill(
                                &translated(self.locale, "Reply as {name}"),
                                &[("name", &name)],
                            );
                            chip.labelled(label.clone().into())
                                .child(div().size(px(8.)).rounded_full().bg(tint))
                                // Beside the info panel only the colour
                                // stays, leaving the field its room.
                                .when(!compact, |chip| {
                                    chip.child(div().max_w(px(180.)).truncate().child(label))
                                })
                        })
                        .when(can_switch, |chip| {
                            chip.child(
                                icon_of(IconName::ChevronsUpDown, tokens.muted_foreground)
                                    .size(px(12.)),
                            )
                        });
                    // The + sits on the field's middle line, not its bottom
                    // edge: a box as tall as one line of the field holds it.
                    row.when(!editing && !channel, |row| {
                        row.child(
                            h_flex()
                                .h(px(40.))
                                .flex_shrink_0()
                                .items_center()
                                .child(self.attach_menu(cx)),
                        )
                    })
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_end()
                            .gap(px(6.))
                            .pl(px(6.))
                            .pr(px(4.))
                            .py(px(4.))
                            .rounded(px(20.))
                            .bg(tokens.muted)
                            .child(div().py(px(2.)).child(reply_as))
                            .child(
                                div().flex_1().min_w_0().child(
                                    Textarea::new(&thread.composer)
                                        .appearance(false)
                                        .on_paste(paste),
                                ),
                            )
                            .when(!editing, |field| {
                                field.child(
                                    round(
                                        "compose-emoji",
                                        IconName::FaceSlightlySmiling,
                                        tokens.muted_foreground,
                                        tokens,
                                    )
                                    .labelled(translated(self.locale, "Emoji"))
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| {
                                            this.toggle_picker(window, cx)
                                        },
                                    )),
                                )
                            }),
                    )
                    .child(if empty && !editing && !channel {
                        send_round(
                            "compose-voice",
                            IconName::Mic,
                            translated(self.locale, "Record a voice note"),
                            false,
                            tokens,
                        )
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.start_recording(cx)),
                        )
                    } else {
                        send_round(
                            "send",
                            if editing {
                                IconName::Check
                            } else {
                                IconName::SendHorizontal
                            },
                            send_label.clone(),
                            true,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.send_composed(window, cx),
                        ))
                    })
                }),
            )
    }

    /// The info panel, with its edge dragged to resize it.
    pub(crate) fn info(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        // One width, whatever the window: the panel's picture, names and
        // rows are laid out for it.
        // In a window too narrow for it beside the chat, it lies over the
        // chat's right edge instead of squeezing it.
        let over = self.fit.info_over;
        div()
            .when(!over, |panel| panel.relative())
            .when(over, |panel| {
                panel
                    .absolute()
                    .top_0()
                    .right_0()
                    .bg(tokens.panel)
                    .shadow_lg()
            })
            .h_full()
            .w(size::info())
            .flex_shrink_0()
            .border_l_1()
            .border_color(tokens.border)
            .child(
                self.profile_view(self.open_key().cloned(), false, tokens, cx)
                    .id("info-body")
                    .size_full()
                    .overflow_y_scroll()
                    .p(px(16.))
                    .bg(tokens.panel),
            )
            .child(
                div().absolute().top(px(12.)).right(px(12.)).child(
                    crate::calls::round("info-close", IconName::X, tokens.foreground, tokens)
                        .labelled(translated(self.locale, "Close"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.info_open = false;
                            this.info_person = None;
                            cx.notify();
                        })),
                ),
            )
    }

    /// Who `base` is: their picture, names, number and settings, as the info
    /// panel and the profile dialog both show them. A group member opened
    /// from it (`info_person`) covers it, with Back to return; the member may
    /// have no chat of ours yet, and is then shown by what the group knows.
    pub(crate) fn profile_view(
        &self,
        base: Option<ChatKey>,
        dialog: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        // The panel leaves air above the picture for its close button; the
        // dialog's sits outside it, and the dialog leads into the chat.
        let air = px(if dialog { 4. } else { 48. });
        let open = base
            .clone()
            .filter(|_| dialog && self.info_person.is_none());
        let fallback;
        let chat = match self.info_person.as_ref() {
            Some(person) => Some(match self.manager.store().chat(person) {
                Some(chat) => (person, chat),
                None => {
                    fallback = chirpy_core::model::Chat::new(
                        person.chat.clone(),
                        self.person(&person.account, &person.chat),
                    );
                    (person, &fallback)
                }
            }),
            None => base
                .as_ref()
                .and_then(|key| self.manager.store().chat(key).map(|chat| (key, chat))),
        };
        let owner = chat.and_then(|(key, _)| self.manager.roster().profile(&key.account));
        v_flex()
            .gap(px(8.))
            .items_center()
            .when(self.info_person.is_some(), |panel| {
                panel.child(
                    h_flex().w_full().child(
                        button(
                            "info-person-back",
                            translated(self.locale, "Back"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.info_person = None;
                                cx.notify();
                            },
                        )),
                    ),
                )
            })
            .when_some(chat, |panel, (key, chat)| {
                let group = chat.is_group();
                panel
                    // Large: the panel has the room, and the full picture,
                    // with air above it so it does not meet the edge.
                    .child(
                        div().pt(air).child(crate::widgets::avatar_sized(
                            self.profile_picture(&key.account, &chat.id, true)
                                .or_else(|| self.profile_picture(&key.account, &chat.id, false)),
                            &chat.name,
                            chat.kind,
                            INFO_AVATAR,
                            tokens,
                        )),
                    )
                    .when(group, |panel| {
                        panel.child(self.group_head(key, chat, tokens, cx))
                    })
                    .when(!group, |panel| {
                        panel.child(self.person_head(key, chat, tokens, cx))
                    })
                    .when(chat.kind == ChatKind::Direct, |panel| {
                        panel.child(div().text_color(tokens.muted_foreground).child(
                            chirpy_core::util::phone(chat.id.split('@').next().unwrap_or_default()),
                        ))
                    })
                    .when_some(open, |panel, open| {
                        panel.child(
                            div().pt(px(4.)).child(
                                button(
                                    "profile-open-chat",
                                    translated(self.locale, "Open chat"),
                                    Look::Primary,
                                    tokens,
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, window, cx| {
                                        this.overlay = None;
                                        this.info_person = None;
                                        this.open_chat(open.clone(), window, cx)
                                    },
                                )),
                            ),
                        )
                    })
                    .when_some(
                        chirpy_core::util::disappearing_line(
                            self.locale,
                            chat.ephemeral_expiration,
                        ),
                        |panel, line| {
                            panel.child(
                                div()
                                    .text_size(size::meta())
                                    .text_color(tokens.muted_foreground)
                                    .child(line),
                            )
                        },
                    )
                    .when_some(
                        group
                            .then(|| self.community_info_section(key, chat, tokens, cx))
                            .flatten(),
                        |panel, section| panel.child(section),
                    )
                    .when(group, |panel| {
                        panel.child(self.group_body(key, chat, tokens, cx))
                    })
                    .when(chat.kind == ChatKind::Direct, |panel| {
                        panel.child(self.person_body(key, chat, tokens, cx))
                    })
            })
            .when_some(owner, |panel, profile| {
                panel.child(
                    h_flex()
                        .gap(px(6.))
                        .pt(px(8.))
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(translated(self.locale, "In"))
                        .child(account_chip(
                            self.account_name(profile),
                            tokens.tint(profile.tint),
                            tokens,
                        )),
                )
            })
    }

    /// Shows `key`'s profile in a dialog, leaving the chat that is open as it
    /// was: the chat list's pictures and its menu open it.
    pub(crate) fn open_profile(&mut self, key: ChatKey, cx: &mut Context<Self>) {
        self.info_edit = None;
        self.info_person = None;
        self.overlay = Some(crate::shell::Overlay::Profile(key));
        cx.notify();
    }

    /// The profile dialog: what the info panel shows, with Open chat under
    /// the name.
    pub(crate) fn profile_panel(
        &self,
        key: &ChatKey,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.profile_view(Some(key.clone()), true, tokens, cx)
            .into_any_element()
    }
}

/// The side of the picture at the top of the info panel.
const INFO_AVATAR: f32 = 120.;

/// The round button at the end of the composer: filled in the accent when it
/// sends, quiet when it records.
fn send_round(
    id: &'static str,
    icon: IconName,
    label: gpui::SharedString,
    filled: bool,
    tokens: &Tokens,
) -> gpui::Stateful<gpui::Div> {
    let (background, foreground) = if filled {
        (tokens.accent, tokens.accent_foreground)
    } else {
        (tokens.muted, tokens.foreground)
    };
    div()
        .id(id)
        .reachable(tokens)
        .labelled(label)
        .size(px(40.))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .bg(background)
        .hover(|style| style.opacity(0.85))
        .child(icon_of(icon, foreground))
}

/// Why a chat has no composer, if it has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notice {
    None,
    Blocked,
    Channel,
    LeftChannel,
    LeftGroup,
    AdminsOnly,
}

/// The egui window's order: a blocked person first, then a channel, then a
/// group we left (here, or the phone no longer lists us), then admins only.
fn notice_of(chat: &Chat, blocked: bool, ours: Vec<String>) -> Notice {
    if blocked {
        return Notice::Blocked;
    }
    if chat.can_send() {
        return Notice::None;
    }
    if chat.kind == ChatKind::Broadcast {
        return if chat.left {
            Notice::LeftChannel
        } else {
            Notice::Channel
        };
    }
    let ours: Vec<&str> = ours.iter().map(String::as_str).collect();
    let dropped = !ours.is_empty() && !chat.participants.is_empty() && !chat.lists_any(&ours);
    if chat.left || dropped {
        Notice::LeftGroup
    } else {
        Notice::AdminsOnly
    }
}

/// Whether the reader is away from the newest message. `away` is what the
/// scrolling said; `end` is the newest message's bottom and the list's, once
/// both were laid out, and overrules it when the message is in view whole:
/// a chat taken to an earlier message that fits on screen is not away.
fn away_from_latest(away: bool, end: Option<(gpui::Pixels, gpui::Pixels)>) -> bool {
    away && end.is_none_or(|(message, list)| message > list + gpui::px(1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_jump_button_shows_only_while_the_newest_message_is_out_of_view() {
        let px = gpui::px;
        // At the newest message nothing is offered, whatever was laid out.
        assert!(!away_from_latest(false, None));
        assert!(!away_from_latest(false, Some((px(900.), px(600.)))));
        // Scrolled up: the newest message is not laid out, or ends below.
        assert!(away_from_latest(true, None));
        assert!(away_from_latest(true, Some((px(900.), px(600.)))));
        // Taken to an earlier message of a chat that fits on screen.
        assert!(!away_from_latest(true, Some((px(600.), px(600.)))));
    }

    fn group(participants: &[&str]) -> Chat {
        let mut chat = Chat::new("g@g.us".into(), "Group".into());
        chat.kind = ChatKind::Group;
        chat.participants = participants.iter().map(|id| (*id).to_owned()).collect();
        chat
    }

    fn ours() -> Vec<String> {
        vec!["1@s.whatsapp.net".into()]
    }

    #[test]
    fn a_chat_we_can_write_in_has_no_notice() {
        assert_eq!(
            notice_of(&group(&["1@s.whatsapp.net"]), false, ours()),
            Notice::None
        );
    }

    #[test]
    fn a_blocked_person_says_so_before_anything_else() {
        let mut chat = Chat::new("2@s.whatsapp.net".into(), "Ana".into());
        chat.read_only = true;
        assert_eq!(notice_of(&chat, true, ours()), Notice::Blocked);
    }

    #[test]
    fn a_channel_reads_only_or_says_we_left() {
        let mut channel = Chat::new("1@newsletter".into(), "News".into());
        channel.kind = ChatKind::Broadcast;
        assert_eq!(notice_of(&channel, false, ours()), Notice::Channel);
        channel.admin = true;
        assert_eq!(
            notice_of(&channel, false, ours()),
            Notice::None,
            "we run it"
        );
        channel.admin = false;
        channel.left = true;
        assert_eq!(notice_of(&channel, false, ours()), Notice::LeftChannel);
    }

    #[test]
    fn a_group_that_no_longer_lists_us_is_left_and_otherwise_admins_post() {
        let mut gone = group(&["2@s.whatsapp.net"]);
        gone.read_only = true;
        assert_eq!(notice_of(&gone, false, ours()), Notice::LeftGroup);
        let mut announce = group(&["1@s.whatsapp.net"]);
        announce.read_only = true;
        assert_eq!(notice_of(&announce, false, ours()), Notice::AdminsOnly);
    }
}
