//! The Updates page: the status ("story") posts of the number on screen,
//! one row per poster, the viewer for a poster's run, and the composer for
//! a status of ours.
//!
//! Statuses live for 24 hours. The worker files them in the archive; the
//! page reads them when it opens (`Command::LoadStatuses`) and whenever the
//! worker says they changed. A post counts as seen only while the person
//! can see it: the viewer is open on it in a focused, unlocked window, and
//! the receipt follows the number's read-receipt setting. A picture
//! downloads on arrival; a video once the viewer reaches it, and plays in
//! the card through the chats' player, by itself once per visit to its
//! post (a clip that ended waits for a click). The arrow keys step through
//! a run. Posting goes
//! to the audience the phone's status privacy names; the worker refuses a
//! post it cannot address and says why, which shows as a toast.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FocusHandle, FontWeight, Hsla,
    InteractiveElement as _, IntoElement, KeyDownEvent, ObjectFit, ParentElement, Pixels,
    SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _, Subscription, Window,
    canvas, div, img,
};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{AccountId, ChatId, ChatKind, Content, StatusUpdate};
use chirpy_core::status_feed::{self, BACKGROUNDS, Group};
use chirpy_core::store::ChatKey;
use chirpy_core::util;

use crate::calls::round;
use crate::inbox::pill;
use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};

/// A status video's size before its card has been measured.
const STATUS_VIDEO_WIDTH: f32 = 360.;
const STATUS_VIDEO_HEIGHT: f32 = 480.;
use crate::widgets::{Look, Reachable as _, avatar_with, button, icon_of, translated};

/// A number's statuses, as last sent.
#[derive(Default)]
struct Feed {
    statuses: Vec<StatusUpdate>,
    loaded: bool,
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
enum View {
    /// One row per poster.
    #[default]
    List,
    /// One poster's run, at `index`.
    Viewing { sender: ChatId, index: usize },
    /// Writing a status of ours.
    Composing,
}

/// A status being written.
struct Draft {
    text: Entity<TextareaState>,
    caption: Entity<InputState>,
    background: u32,
    image: Option<PathBuf>,
    /// The picture's width and height, once read.
    image_size: Option<(u32, u32)>,
    /// The attempt that went out and waits for WhatsApp's answer.
    posting: Option<u64>,
    _subscriptions: Vec<Subscription>,
}

/// The Updates page's state.
#[derive(Default)]
pub(crate) struct Statuses {
    feeds: HashMap<AccountId, Feed>,
    /// The number whose statuses the page shows.
    account: Option<AccountId>,
    view: View,
    /// The posts whose media was asked for, so each is asked once.
    asked: HashSet<String>,
    draft: Option<Draft>,
    attempt: u64,
    pick_token: u64,
    /// The post whose video started by itself in this visit.
    auto: Option<String>,
    /// Takes the arrow keys while a run is open.
    focus: Option<FocusHandle>,
    /// The viewer's card as last drawn, which a video is fitted to.
    room: Rc<Cell<gpui::Size<Pixels>>>,
}

impl Statuses {
    /// Forgets a number being removed.
    pub(crate) fn forget(&mut self, account: &AccountId) {
        self.feeds.remove(account);
        if self.account.as_ref() == Some(account) {
            self.account = None;
            self.view = View::List;
            self.draft = None;
        }
    }

    /// Puts the page back to its list, with no draft.
    /// Whether the list is shown, rather than a post or the composer.
    pub(crate) fn listing(&self) -> bool {
        matches!(self.view, View::List)
    }

    pub(crate) fn leave(&mut self) {
        self.auto = None;
        self.view = View::List;
        self.draft = None;
        self.pick_token += 1;
    }

    fn statuses(&self) -> &[StatusUpdate] {
        self.account
            .as_ref()
            .and_then(|account| self.feeds.get(account))
            .map_or(&[], |feed| feed.statuses.as_slice())
    }

    fn loaded(&self) -> bool {
        self.account
            .as_ref()
            .and_then(|account| self.feeds.get(account))
            .is_some_and(|feed| feed.loaded)
    }

    /// The run the viewer shows, and the post in it.
    fn shown(&self) -> Option<(Group, usize)> {
        let View::Viewing { sender, index } = &self.view else {
            return None;
        };
        let group = status_feed::grouped(self.statuses())
            .into_iter()
            .find(|group| group.sender == *sender && !group.statuses.is_empty())?;
        let index = (*index).min(group.statuses.len() - 1);
        Some((group, index))
    }
}

/// The room a draft's picture has across the composer's card.
const CARD_INNER_WIDTH: f32 = 440.;

/// How far above the card's foot a video's caption sits, clear of the
/// player's controls.
const VIDEO_CONTROLS: f32 = 44.;

/// The room under a clip that takes its caption whole.
const CAPTION_ROOM: f32 = 56.;

/// The size a picture of `width` by `height` (when known) takes inside
/// `room`, kept in proportion; a picture of unknown size fills the room.
fn fitted(width: Option<u32>, height: Option<u32>, room: (f32, f32)) -> (f32, f32) {
    match (width, height) {
        (Some(width), Some(height)) if width > 0 && height > 0 => {
            let scale = (room.0 / width as f32).min(room.1 / height as f32);
            (width as f32 * scale, height as f32 * scale)
        }
        _ => room,
    }
}

/// A status background as a colour.
fn tint(background: u32) -> Hsla {
    let [red, green, blue, alpha] = status_feed::background_rgba(background);
    gpui::Rgba {
        r: f32::from(red) / 255.,
        g: f32::from(green) / 255.,
        b: f32::from(blue) / 255.,
        a: f32::from(alpha) / 255.,
    }
    .into()
}

impl Shell {
    /// Opens the page on the number on screen, and asks it for its statuses.
    pub(crate) fn open_statuses(&mut self, cx: &mut Context<Self>) {
        let account = self
            .statuses
            .account
            .clone()
            .filter(|account| {
                self.store().account(account).is_some() && !self.store().is_hidden(account)
            })
            .or_else(|| self.number_on_screen())
            .or_else(|| {
                let mut shown = self.manager.roster().shown();
                shown.next().map(|profile| profile.id.clone())
            });
        self.stop_video(cx);
        self.statuses.leave();
        self.overlay = Some(Overlay::Updates);
        self.palette = None;
        if let Some(account) = account {
            self.show_statuses_of(account, cx);
        }
        cx.notify();
    }

    /// Switches the page to `account` and asks it for its statuses.
    fn show_statuses_of(&mut self, account: AccountId, cx: &mut Context<Self>) {
        self.stop_video(cx);
        self.statuses.leave();
        self.statuses.account = Some(account.clone());
        self.manager.send(&account, Command::LoadStatuses);
        cx.notify();
    }

    /// Opens a poster's run on its first post.
    fn open_status_sender(&mut self, sender: ChatId, cx: &mut Context<Self>) {
        self.statuses.auto = None;
        self.statuses.focus.get_or_insert_with(|| cx.focus_handle());
        self.statuses.view = View::Viewing { sender, index: 0 };
        self.status_reached(cx);
        cx.notify();
    }

    /// Steps through the run.
    fn step_status(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some((group, index)) = self.statuses.shown() else {
            return;
        };
        let next = if forward {
            (index + 1).min(group.statuses.len() - 1)
        } else {
            index.saturating_sub(1)
        };
        // At either end there is nowhere to go, and the post stays as it is.
        if next == index {
            return;
        }
        self.stop_video(cx);
        self.statuses.auto = None;
        self.statuses.view = View::Viewing {
            sender: group.sender,
            index: next,
        };
        self.status_reached(cx);
        cx.notify();
    }

    /// What reaching a post does: it is seen, and a video downloads.
    fn status_reached(&mut self, cx: &mut Context<Self>) {
        self.mark_status_seen(cx);
        let Some(account) = self.statuses.account.clone() else {
            return;
        };
        let Some((group, index)) = self.statuses.shown() else {
            return;
        };
        let status = &group.statuses[index];
        if matches!(status.content, Content::Video { .. })
            && !status_media_ready(status)
            && !status.download_failed
            && self.statuses.asked.insert(status.id.clone())
        {
            self.manager.send(
                &account,
                Command::FetchStatusMedia {
                    id: status.id.clone(),
                },
            );
        }
        // A clip that is here starts by itself, once in this visit.
        if let Content::Video { media, .. } = &status.content
            && let Some(path) = media.path.clone().filter(|_| status_media_ready(status))
            && self.overlay == Some(Overlay::Updates)
            && autoplays(status, self.statuses.auto.as_deref())
        {
            let id = status.id.clone();
            self.statuses.auto = Some(id.clone());
            if self.video.player.message() != Some(id.as_str()) {
                self.play_video(&id, &path, cx);
            }
        }
    }

    /// The arrow keys over a poster's run step through it.
    fn status_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "left" => self.step_status(false, cx),
            "right" => self.step_status(true, cx),
            // As over a clip anywhere: S cycles 1x, 1.5x and 2x.
            "s" if self.video.player.message().is_some() => {
                self.video.player.cycle_speed();
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Marks the post on screen seen, here and with WhatsApp, but only
    /// while the person can see it.
    pub(crate) fn mark_status_seen(&mut self, _: &mut Context<Self>) {
        if !seeable(
            self.overlay == Some(Overlay::Updates),
            self.focused,
            self.lock.is_some(),
        ) {
            return;
        }
        let Some(account) = self.statuses.account.clone() else {
            return;
        };
        let Some((group, index)) = self.statuses.shown() else {
            return;
        };
        let status = &group.statuses[index];
        if status.viewed {
            return;
        }
        let (id, sender) = (status.id.clone(), group.sender.clone());
        if let Some(feed) = self.statuses.feeds.get_mut(&account)
            && let Some(known) = feed.statuses.iter_mut().find(|status| status.id == id)
        {
            known.viewed = true;
        }
        let receipts = self
            .manager
            .roster()
            .profile(&account)
            .is_none_or(|profile| profile.read_receipts);
        self.manager.send(
            &account,
            Command::MarkStatusViewed {
                id,
                sender,
                receipts,
            },
        );
    }

    /// Asks for a post's media again after it failed.
    fn retry_status_media(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(account) = self.statuses.account.clone() {
            self.statuses.asked.insert(id.clone());
            self.manager
                .send(&account, Command::FetchStatusMedia { id });
        }
        cx.notify();
    }

    /// Starts writing a status of ours.
    fn start_status_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 8)
                .placeholder(translated(self.locale, "Type a status"))
        });
        let caption = cx
            .new(|cx| InputState::new(window, cx).placeholder(translated(self.locale, "Caption")));
        let subscriptions = vec![
            // WhatsApp's limit on a text status; it ignores the rest.
            cx.subscribe_in(&text, window, |_, field, _: &InputEvent, window, cx| {
                let value = field.read(cx).value();
                if value.chars().count() > STATUS_TEXT_LIMIT {
                    let cut: String = value.chars().take(STATUS_TEXT_LIMIT).collect();
                    field.update(cx, |field, cx| field.set_value(cut, window, cx));
                }
                cx.notify();
            }),
            cx.subscribe(&caption, |this, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.post_status(cx);
                }
                cx.notify();
            }),
        ];
        text.update(cx, |field, cx| field.focus(window, cx));
        self.statuses.pick_token += 1;
        self.statuses.draft = Some(Draft {
            text,
            caption,
            background: BACKGROUNDS[0],
            image: None,
            image_size: None,
            posting: None,
            _subscriptions: subscriptions,
        });
        self.statuses.view = View::Composing;
        cx.notify();
    }

    /// Sends the draft: its picture with a caption, else its text.
    fn post_status(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.statuses.account.clone() else {
            return;
        };
        self.statuses.attempt += 1;
        let attempt = self.statuses.attempt;
        let Some(draft) = &mut self.statuses.draft else {
            return;
        };
        if draft.posting.is_some() {
            return;
        }
        let command = match draft.image.clone() {
            Some(path) => {
                let caption = draft.caption.read(cx).value().trim().to_owned();
                Command::SendStatusImage {
                    attempt,
                    path,
                    caption: (!caption.is_empty()).then_some(caption),
                }
            }
            None => {
                let text = draft.text.read(cx).value().trim().to_owned();
                if text.is_empty() {
                    return;
                }
                Command::SendStatusText {
                    attempt,
                    text,
                    background: draft.background,
                }
            }
        };
        draft.posting = Some(attempt);
        self.manager.send(&account, command);
        cx.notify();
    }

    /// Takes what an event says about statuses.
    pub(crate) fn follow_statuses(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::Statuses(statuses) => {
                // The viewer stays on the post it shows, even when the list
                // around it changed.
                let shown = self
                    .statuses
                    .shown()
                    .map(|(group, index)| group.statuses[index].id.clone());
                let feed = self.statuses.feeds.entry(account.clone()).or_default();
                feed.statuses.clone_from(statuses);
                feed.loaded = true;
                if self.statuses.account.as_ref() == Some(account) {
                    if let Some(id) = shown
                        && let Some((group, _)) = self.statuses.shown()
                        && let Some(position) =
                            group.statuses.iter().position(|status| status.id == id)
                    {
                        self.statuses.view = View::Viewing {
                            sender: group.sender,
                            index: position,
                        };
                    }
                    self.status_reached(cx);
                    cx.notify();
                }
            }
            Event::StatusPosted { attempt }
                if self.statuses.account.as_ref() == Some(account)
                    && self
                        .statuses
                        .draft
                        .as_ref()
                        .is_some_and(|draft| draft.posting == Some(*attempt)) =>
            {
                self.stop_video(cx);
                self.statuses.leave();
                cx.notify();
            }
            Event::StatusFailed { attempt, error }
                if self.statuses.account.as_ref() == Some(account) =>
            {
                if let Some(draft) = &mut self.statuses.draft
                    && draft.posting == Some(*attempt)
                {
                    draft.posting = None;
                }
                self.toast(error.clone(), cx);
            }
            Event::StatusImagePicked { token, path }
                if self.statuses.account.as_ref() == Some(account)
                    && *token == self.statuses.pick_token =>
            {
                if let (Some(draft), Some(path)) = (&mut self.statuses.draft, path) {
                    draft.image_size = image::image_dimensions(path).ok();
                    draft.image = Some(path.clone());
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// The page: the list, a poster's run, or the composer.
    /// The Updates list, which takes the chat list's place.
    pub(crate) fn statuses_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        self.status_list(tokens, cx)
    }

    /// A post being watched or written, which takes the conversation's
    /// place; nothing while the list alone is shown.
    pub(crate) fn status_stage(
        &self,
        tokens: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // A post fills the pane's height; the composer is a form that
        // scrolls.
        let (body, fills) = match &self.statuses.view {
            View::List => return None,
            View::Viewing { .. } => {
                if let Some(focus) = &self.statuses.focus
                    && !focus.contains_focused(window, cx)
                {
                    window.focus(focus, cx);
                }
                (self.status_viewer(tokens, cx), true)
            }
            View::Composing => (self.status_composer(tokens, cx), false),
        };
        Some(
            div()
                .id("status-stage")
                .flex_1()
                .min_w_0()
                .h_full()
                .when(!fills, |stage| stage.overflow_y_scroll())
                .flex()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(if fills { 880. } else { 560. }))
                        .p(px(24.))
                        .when(fills, |column| column.h_full())
                        .child(body),
                )
                .into_any_element(),
        )
    }

    /// A page header: a back arrow when there is somewhere to go back to.
    fn status_header(
        &self,
        title: SharedString,
        back: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        h_flex()
            .gap(px(8.))
            .pb(px(8.))
            .items_center()
            .when(back, |row| {
                row.child(
                    round(
                        "status-back",
                        IconName::ArrowLeft,
                        tokens.foreground,
                        tokens,
                    )
                    .labelled(translated(self.locale, "Back"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.stop_video(cx);
                        this.statuses.leave();
                        cx.notify();
                    })),
                )
            })
            .child(
                div()
                    .flex_1()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
    }

    fn status_list(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        let groups = status_feed::grouped(self.statuses.statuses());
        let profiles: Vec<_> = self.manager.roster().shown().collect();
        let mut column = v_flex().gap(px(4.)).child(
            self.status_header(translated(locale, "Updates"), false, tokens, cx)
                .child(
                    button(
                        "status-new",
                        translated(locale, "New status"),
                        Look::Primary,
                        tokens,
                    )
                    .on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| this.start_status_composer(window, cx),
                    )),
                ),
        );
        if profiles.len() > 1 {
            column = column.child(h_flex().gap(px(4.)).flex_wrap().pb(px(8.)).children(
                profiles.iter().map(|profile| {
                    let id = profile.id.clone();
                    let active = self.statuses.account.as_ref() == Some(&id);
                    pill(
                        SharedString::from(format!("status-number-{}", id.as_str())),
                        active,
                        tokens,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.show_statuses_of(id.clone(), cx)
                    }))
                    .child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(tokens.tint(profile.tint)),
                    )
                    .child(self.account_name(profile))
                }),
            ));
        }
        if groups.is_empty() {
            let (title, body) = if self.statuses.loaded() {
                (
                    translated(locale, "No updates"),
                    translated(
                        locale,
                        "Status updates from your contacts, and the ones you post, appear here for 24 hours.",
                    ),
                )
            } else {
                (
                    translated(locale, "Loading…"),
                    translated(locale, "Reading this account's status updates."),
                )
            };
            column = column.child(
                v_flex()
                    .py(px(24.))
                    .gap(px(4.))
                    .items_center()
                    .child(div().font_weight(FontWeight::MEDIUM).child(title))
                    .child(div().text_color(tokens.muted_foreground).child(body)),
            );
        }
        let account = self.statuses.account.clone();
        for (index, group) in groups.iter().enumerate() {
            let unseen = group.unseen() > 0;
            let sender = group.sender.clone();
            let name = group.title(locale);
            let picture = account
                .as_ref()
                .and_then(|account| self.profile_picture(account, &group.sender, false));
            column = column.child(
                h_flex()
                    .id(SharedString::from(format!("status-row-{index}")))
                    .gap(px(12.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(size::radius())
                    .reachable(tokens)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.open_status_sender(sender.clone(), cx)
                    }))
                    // The ring is the accent's while something is unseen.
                    .child(
                        div()
                            .p(px(2.))
                            .rounded_full()
                            .border_2()
                            .border_color(if unseen { tokens.accent } else { tokens.border })
                            .child(avatar_with(
                                picture,
                                &group.name,
                                ChatKind::from_id(&group.sender),
                                tokens,
                            )),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(if unseen {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .child(name),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(size::meta())
                                    .text_color(tokens.muted_foreground)
                                    .child(group.summary(locale)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(if unseen {
                                tokens.accent
                            } else {
                                tokens.muted_foreground
                            })
                            .child(util::chat_stamp(locale, group.latest())),
                    ),
            );
        }
        column
            .child(self.channel_updates(tokens, cx))
            .into_any_element()
    }

    /// The channels the number follows, newest post first, as the phone's
    /// Updates tab lists them under its statuses. A row opens the channel.
    fn channel_updates(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        let Some(account) = self.statuses.account.clone() else {
            return div().into_any_element();
        };
        let mut channels: Vec<_> = self
            .store()
            .account(&account)
            .map(|state| {
                state
                    .chats
                    .values()
                    .filter(|chat| chat.is_channel() && !chat.left)
                    .collect()
            })
            .unwrap_or_default();
        channels.sort_by_key(|chat| std::cmp::Reverse(chat.last_activity));
        let from = account.clone();
        let mut column = v_flex()
            .gap(px(4.))
            .mt(px(16.))
            .pt(px(12.))
            .border_t_1()
            .border_color(tokens.border)
            .child(
                h_flex()
                    .items_center()
                    .pb(px(4.))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(translated(locale, "Channels")),
                    )
                    .child(
                        button(
                            "updates-new-channel",
                            translated(locale, "New channel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                this.start_new_channel(
                                    crate::channels::Making::Channel,
                                    from.clone(),
                                    window,
                                    cx,
                                )
                            },
                        )),
                    ),
            );
        if channels.is_empty() {
            return column
                .child(div().text_color(tokens.muted_foreground).child(translated(
                    locale,
                    "Channels you follow appear here. Open a channel's link to follow it.",
                )))
                .into_any_element();
        }
        for (index, chat) in channels.into_iter().enumerate() {
            let key = ChatKey {
                account: account.clone(),
                chat: chat.id.clone(),
            };
            let picture = self.profile_picture(&account, &chat.id, false);
            let unread = chat.unread > 0;
            let line = chat
                .last
                .as_ref()
                .map(|last| last.full_in(locale).into_owned())
                .unwrap_or_default();
            column = column.child(
                h_flex()
                    .id(SharedString::from(format!("channel-update-{index}")))
                    .gap(px(12.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(size::radius())
                    .reachable(tokens)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.stop_video(cx);
                        this.statuses.leave();
                        this.overlay = None;
                        this.open_chat(key.clone(), window, cx);
                        cx.notify();
                    }))
                    .child(avatar_with(
                        picture,
                        &chat.name,
                        ChatKind::Broadcast,
                        tokens,
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(if unread {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .child(chat.name.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(size::meta())
                                    .text_color(tokens.muted_foreground)
                                    .child(line),
                            ),
                    )
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(if unread {
                                tokens.accent
                            } else {
                                tokens.muted_foreground
                            })
                            .child(util::chat_stamp(locale, chat.last_activity)),
                    ),
            );
        }
        column.into_any_element()
    }

    /// One post, drawn on its card.
    fn status_card(&self, status: &StatusUpdate, tokens: &Tokens, cx: &mut Context<Self>) -> Div {
        let locale = self.locale;
        let card = div()
            .id("status-card")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .rounded(px(10.))
            .overflow_hidden()
            .flex()
            .flex_col()
            .items_center()
            .justify_center();
        // A caption lies over the foot of its picture, on a shade that keeps
        // it readable on any picture, `lift` above the card's foot.
        let captioned = |card: Div, caption: Option<String>, lift: f32| {
            card.when_some(caption, |card, caption| {
                card.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(lift))
                        .px(px(56.))
                        .py(px(12.))
                        .when(lift == 0., |shade| shade.rounded_b(px(10.)))
                        .bg(gpui::black().opacity(0.55))
                        .text_color(gpui::white())
                        .text_center()
                        .child(caption),
                )
            })
        };
        let id = status.id.clone();
        let missing = |failed: bool, downloading: SharedString, could_not: SharedString| {
            let message = if failed { could_not } else { downloading };
            let id = id.clone();
            v_flex()
                .gap(px(8.))
                .items_center()
                .text_color(tokens.muted_foreground)
                .child(message)
                .when(failed, |column| {
                    column.child(
                        button(
                            "status-retry",
                            translated(locale, "Try again"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.retry_status_media(id.clone(), cx)
                            },
                        )),
                    )
                })
        };
        match &status.content {
            Content::Text { text, .. } => card
                .bg(tint(status.background.unwrap_or(BACKGROUNDS[0])))
                .p(px(56.))
                .child(
                    div()
                        .id("status-text")
                        .max_h_full()
                        .overflow_y_scroll()
                        .text_size(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(gpui::white())
                        .text_center()
                        .child(text.clone()),
                ),
            Content::Image { caption, media, .. } => {
                let path = media.path.clone().filter(|path| path.is_file());
                let card = card.bg(tokens.muted).child(match path {
                    // The whole picture, as large as the card allows.
                    Some(path) => {
                        self.with_full_images(img(path).size_full().object_fit(ObjectFit::Contain))
                    }
                    None => missing(
                        media.path.is_some() || status.download_failed,
                        translated(locale, "Downloading the picture…"),
                        translated(locale, "Could not download the picture"),
                    )
                    .into_any_element(),
                });
                captioned(card, caption.clone(), 0.)
            }
            Content::Video { caption, media, .. } => {
                let path = media.path.clone().filter(|path| path.is_file());
                let room = self.statuses.room.get();
                let room = if room.width > gpui::px(0.) && room.height > gpui::px(0.) {
                    (
                        crate::scale::points(room.width),
                        crate::scale::points(room.height),
                    )
                } else {
                    (STATUS_VIDEO_WIDTH, STATUS_VIDEO_HEIGHT)
                };
                let card = card.bg(tokens.muted).child(match path {
                    Some(path) => {
                        // As large as the card allows, a small clip
                        // enlarged: the player draws at a set size.
                        let (width, height) = fitted(media.width, media.height, room);
                        let id = status.id.clone();
                        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.play_video(&id, &path, cx)
                        });
                        let poster = div()
                            .size_full()
                            .bg(tokens.background)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon_of(IconName::Film, tokens.muted_foreground))
                            .into_any_element();
                        self.video_stage(
                            &status.id,
                            poster,
                            crate::video::Stage {
                                seconds: None,
                                note: false,
                                size: (width, height),
                                fetch: None,
                            },
                            toggle,
                            tokens,
                            cx,
                        )
                    }
                    None => missing(
                        media.path.is_some() || status.download_failed,
                        translated(locale, "Downloading the video…"),
                        translated(locale, "Could not download the video"),
                    )
                    .into_any_element(),
                });
                // Under a clip with room below it; over one that reaches the
                // card's foot, above the player's controls.
                let below = (room.1 - fitted(media.width, media.height, room).1) / 2.;
                let lift = if below >= CAPTION_ROOM {
                    0.
                } else {
                    below + VIDEO_CONTROLS
                };
                captioned(card, caption.clone(), lift)
            }
            other => card.bg(tokens.muted).child(
                div()
                    .text_color(tokens.muted_foreground)
                    .child(other.summary_in(locale)),
            ),
        }
    }

    fn status_viewer(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        let Some((group, index)) = self.statuses.shown() else {
            // The poster's statuses expired or were revoked.
            return self.status_list(tokens, cx);
        };
        let status = group.statuses[index].clone();
        let count = group.statuses.len();
        let picture = self
            .statuses
            .account
            .as_ref()
            .and_then(|account| self.profile_picture(account, &group.sender, false));
        // The arrows lie over the post's sides, each only while there is a
        // post that way, and take their own clicks from a video under them.
        let arrow = |id: &'static str, icon: IconName, label: SharedString| {
            round(id, icon, gpui::white(), tokens)
                .labelled(label)
                .absolute()
                .top_1_2()
                .mt(px(-16.))
                .bg(gpui::black().opacity(0.45))
                .occlude()
        };
        let previous = (index > 0).then(|| {
            arrow(
                "status-previous",
                IconName::ChevronLeft,
                translated(locale, "Previous"),
            )
            .left(px(12.))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_status(false, cx)))
        });
        let next = (index + 1 < count).then(|| {
            arrow(
                "status-next",
                IconName::ChevronRight,
                translated(locale, "Next"),
            )
            .right(px(12.))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.step_status(true, cx)))
        });
        // The card's size, for the next frame's video.
        let room = self.statuses.room.clone();
        let measure = canvas(
            move |bounds, window, _| {
                if room.get() != bounds.size {
                    room.set(bounds.size);
                    window.request_animation_frame();
                }
            },
            |_, (), _, _| (),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        v_flex()
            .size_full()
            .key_context("Status")
            .when_some(self.statuses.focus.clone(), |column, focus| {
                column.track_focus(&focus)
            })
            .on_key_down(
                cx.listener(|this, event: &KeyDownEvent, _, cx| this.status_key(event, cx)),
            )
            .gap(px(10.))
            .child(
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .child(
                        round(
                            "status-back",
                            IconName::ArrowLeft,
                            tokens.foreground,
                            tokens,
                        )
                        .labelled(translated(locale, "Back"))
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.stop_video(cx);
                                this.statuses.auto = None;
                                this.statuses.view = View::List;
                                cx.notify();
                            },
                        )),
                    )
                    .child(avatar_with(
                        picture,
                        &group.name,
                        ChatKind::from_id(&group.sender),
                        tokens,
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(group.title(locale)),
                            )
                            .child(
                                div()
                                    .text_size(size::meta())
                                    .text_color(tokens.muted_foreground)
                                    .child(util::chat_stamp(locale, status.timestamp)),
                            ),
                    ),
            )
            .child(h_flex().gap(px(4.)).children((0..count).map(|position| {
                div()
                    .flex_1()
                    .h(px(3.))
                    .rounded_full()
                    .bg(if position <= index {
                        tokens.accent
                    } else {
                        tokens.border
                    })
            })))
            .child(
                self.status_card(&status, tokens, cx)
                    .child(measure)
                    .when_some(previous, |card, arrow| card.child(arrow))
                    .when_some(next, |card, arrow| card.child(arrow)),
            )
            .into_any_element()
    }

    fn status_composer(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        let Some(draft) = &self.statuses.draft else {
            return div().into_any_element();
        };
        let posting = draft.posting.is_some();
        let text_ready = !draft.text.read(cx).value().trim().is_empty();
        let ready = !posting && (draft.image.is_some() || text_ready);
        let video = draft.image.as_deref().is_some_and(is_video);
        let card = if video {
            let name = draft
                .image
                .as_deref()
                .and_then(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            v_flex()
                .h(px(300.))
                .w_full()
                .gap(px(8.))
                .rounded(px(10.))
                .bg(tokens.muted)
                .items_center()
                .justify_center()
                .text_color(tokens.muted_foreground)
                .child(icon_of(IconName::Film, tokens.muted_foreground).size(px(40.)))
                .child(div().max_w(px(CARD_INNER_WIDTH)).truncate().child(name))
        } else if let Some(path) = draft.image.clone() {
            let (width, height) = fitted(
                draft.image_size.map(|size| size.0),
                draft.image_size.map(|size| size.1),
                (CARD_INNER_WIDTH + 40., 300.),
            );
            div()
                .h(px(300.))
                .w_full()
                .rounded(px(10.))
                .overflow_hidden()
                .bg(tokens.muted)
                .flex()
                .justify_center()
                .child(img(path).w(px(width)).h(px(height)))
        } else {
            div()
                .h(px(300.))
                .w_full()
                .rounded(px(10.))
                .p(px(20.))
                .bg(tint(draft.background))
                .text_color(gpui::white())
                .child(Textarea::new(&draft.text).appearance(false).bordered(false))
        };
        let controls = if draft.image.is_some() {
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    round(
                        "status-remove-picture",
                        IconName::Trash,
                        tokens.muted_foreground,
                        tokens,
                    )
                    .labelled(translated(locale, "Remove the picture or video"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if let Some(draft) = &mut this.statuses.draft {
                            draft.image = None;
                            draft.image_size = None;
                        }
                        cx.notify();
                    })),
                )
                .child(div().flex_1().child(Input::new(&draft.caption)))
        } else {
            h_flex()
                .gap(px(8.))
                .items_center()
                .children(BACKGROUNDS.iter().map(|background| {
                    let background = *background;
                    let chosen = draft.background == background;
                    div()
                        .id(SharedString::from(format!("status-colour-{background:x}")))
                        .reachable_on(tint(background), tokens)
                        .size(px(26.))
                        .rounded_full()
                        .bg(tint(background))
                        .border_2()
                        .border_color(if chosen { tokens.accent } else { tokens.panel })
                        .cursor_pointer()
                        .labelled(
                            status_feed::background_name(locale, background)
                                .to_string()
                                .into(),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Some(draft) = &mut this.statuses.draft {
                                draft.background = background;
                            }
                            cx.notify();
                        }))
                }))
                .child(div().flex_1())
                .child(
                    round(
                        "status-add-picture",
                        IconName::Image,
                        tokens.muted_foreground,
                        tokens,
                    )
                    .labelled(translated(locale, "Add a picture or video"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.statuses.pick_token += 1;
                        let token = this.statuses.pick_token;
                        if let Some(account) = this.statuses.account.clone() {
                            this.manager
                                .send(&account, Command::PickStatusImage { token });
                        }
                        cx.notify();
                    })),
                )
        };
        v_flex()
            .gap(px(10.))
            .child(self.status_header(translated(locale, "New status"), true, tokens, cx))
            .child(card)
            .child(controls)
            .child(
                h_flex().justify_end().child(
                    button(
                        "status-post",
                        translated(locale, "Post"),
                        if ready { Look::Primary } else { Look::Plain },
                        tokens,
                    )
                    .when(!ready, |post| post.opacity(0.5))
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            if ready {
                                this.post_status(cx);
                            }
                        },
                    )),
                ),
            )
            .into_any_element()
    }
}

/// Whether a post on the page can be seen: the page is open in a focused
/// window that is not behind the app lock.
fn seeable(page_open: bool, focused: bool, locked: bool) -> bool {
    page_open && focused && !locked
}

/// Whether `status`'s video starts by itself: it is a video, and it has not
/// started by itself already in this visit to its post.
fn autoplays(status: &StatusUpdate, started: Option<&str>) -> bool {
    matches!(status.content, Content::Video { .. }) && started != Some(status.id.as_str())
}

/// Whether a post's media is on this computer.
fn status_media_ready(status: &StatusUpdate) -> bool {
    match &status.content {
        Content::Image { media, .. } | Content::Video { media, .. } => {
            media.path.as_deref().is_some_and(|path| path.is_file())
        }
        _ => true,
    }
}

/// The most characters a text status holds, as on the phone.
const STATUS_TEXT_LIMIT: usize = 700;

/// Whether a picked status file is a video, which posts as one.
fn is_video(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"))
}

type Div = gpui::Stateful<gpui::Div>;

#[cfg(test)]
mod tests {
    use super::*;

    fn status(id: &str, sender: &str, viewed: bool) -> StatusUpdate {
        StatusUpdate {
            id: id.into(),
            sender: sender.into(),
            sender_name: None,
            timestamp: util::now() - 60,
            from_me: false,
            content: Content::text(format!("post {id}")),
            background: None,
            viewed,
            download_failed: false,
        }
    }

    fn feed_of(statuses: Vec<StatusUpdate>) -> Statuses {
        let account = AccountId("1".into());
        let mut page = Statuses {
            account: Some(account.clone()),
            ..Statuses::default()
        };
        page.feeds.insert(
            account,
            Feed {
                statuses,
                loaded: true,
            },
        );
        page
    }

    #[test]
    fn a_video_starts_by_itself_once_per_visit() {
        let mut video = status("a", "1@s.whatsapp.net", false);
        video.content = Content::Video {
            caption: None,
            media: crate::showcase::media("video/mp4", 100, Some(64), Some(64)),
            seconds: Some(3),
            gif: false,
            note: false,
        };
        assert!(autoplays(&video, None));
        assert!(
            autoplays(&video, Some("b")),
            "another post's start is not its"
        );
        assert!(
            !autoplays(&video, Some("a")),
            "a clip that ended waits for a click"
        );
        assert!(!autoplays(&status("c", "1@s.whatsapp.net", false), None));
    }

    #[test]
    fn the_viewer_clamps_to_the_run_and_ends_when_the_poster_is_gone() {
        let mut page = feed_of(vec![status("a", "ada@s.whatsapp.net", false)]);
        page.view = View::Viewing {
            sender: "ada@s.whatsapp.net".into(),
            index: 9,
        };
        let (group, index) = page.shown().unwrap();
        assert_eq!((group.statuses.len(), index), (1, 0));
        page.view = View::Viewing {
            sender: "bob@s.whatsapp.net".into(),
            index: 0,
        };
        assert!(page.shown().is_none());
    }

    #[test]
    fn leaving_forgets_the_draft_and_forgetting_a_number_closes_its_page() {
        let mut page = feed_of(Vec::new());
        page.view = View::Composing;
        page.leave();
        assert_eq!(page.view, View::List);
        page.forget(&AccountId("1".into()));
        assert!(page.account.is_none() && page.statuses().is_empty());
    }

    #[test]
    fn a_post_counts_as_seen_only_while_it_can_be_seen() {
        assert!(seeable(true, true, false));
        assert!(!seeable(false, true, false), "the page is closed");
        assert!(!seeable(true, false, false), "the window is not focused");
        assert!(!seeable(true, true, true), "the app lock is up");
    }

    #[test]
    fn a_picture_fits_its_room_in_proportion_and_an_unknown_one_fills_it() {
        assert_eq!(fitted(Some(400), Some(200), (100., 100.)), (100., 50.));
        assert_eq!(fitted(Some(100), Some(400), (100., 100.)), (25., 100.));
        assert_eq!(fitted(None, Some(5), (100., 80.)), (100., 80.));
    }

    #[test]
    fn a_backgrounds_colour_keeps_its_channels() {
        let colour = tint(BACKGROUNDS[0]);
        let rgba: gpui::Rgba = colour.into();
        assert!((rgba.r - f32::from(0x1E_u8) / 255.).abs() < 0.01);
        assert!((rgba.a - 1.).abs() < f32::EPSILON);
    }
}
