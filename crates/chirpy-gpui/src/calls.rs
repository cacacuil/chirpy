//! Calls in the GPUI window: the call buttons, the prompt of a call that
//! rings, the call screen, the bar that brings it back, and the Calls view.
//!
//! The window holds one call across every number ([`CallScreen`]): a call
//! offered to a second number while one is up is declined there, and the
//! worker files it in that chat, so it shows as a call that was not taken.
//! A call always goes out from the number that owns the chat. The
//! signalling, media, devices and echo cancelling are the core's; this file
//! only draws them and sends the person's answers back.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ClickEvent, Context, FontWeight, ImageSource, InteractiveElement as _,
    IntoElement, ObjectFit, ParentElement as _, RenderImage, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, SystemNotification,
    SystemNotificationAction, Window, div, img,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::call_screen::{self, CallScreen};
use chirpy_core::call_tones::Tones;
use chirpy_core::calls::{CallPhase, CallUpdate, DeviceList};
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, ChatKind, Content, Message};
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{
    Look, Reachable as _, account_chip, avatar_with, button, icon_of, translated,
};

/// How often a call on screen is redrawn: its timer, its farewell.
const CALL_TICK: Duration = Duration::from_millis(500);

/// How a ringing call's notification is tagged, apart from message ones.
const CALL_TAG: &str = "chirpy-call";

/// The notification buttons' ids.
const ANSWER: &str = "answer";
const DECLINE: &str = "decline";

/// A call link clicked in a message, a link preview or a button: asks
/// before joining, since joining turns the microphone on.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = chirpy, no_json)]
pub struct OpenCallLink {
    pub token: String,
    pub video: bool,
}

/// The window's side of calls.
pub(crate) struct Calls {
    pub(crate) screen: CallScreen,
    tones: Tones,
    /// The machine's devices, once asked.
    devices: Option<DeviceList>,
    /// The device picker is open on the call screen.
    picking: bool,
    /// Our camera and the peer's picture, as last sent.
    local: Option<Arc<RenderImage>>,
    remote: Option<Arc<RenderImage>>,
    /// The latest picture of each member of a group call, by their chat id.
    members: HashMap<String, Arc<RenderImage>>,
    /// Each number's call history, newest first.
    logs: HashMap<AccountId, Vec<Message>>,
    /// The call screen is being redrawn on a timer.
    ticking: bool,
    /// Our screen, while it is shared in the call or about to be.
    pub(crate) share: crate::screen_share::Share,
}

impl Calls {
    /// `audible` false keeps the ringtone and ringback silent (the demo).
    pub(crate) fn new(audible: bool) -> Self {
        Self {
            screen: CallScreen::default(),
            tones: Tones::new(audible),
            devices: None,
            picking: false,
            local: None,
            remote: None,
            members: HashMap::new(),
            logs: HashMap::new(),
            ticking: false,
            share: Default::default(),
        }
    }
}

/// A ringing call's notification tag: the number and the chat.
fn call_tag(account: &AccountId, chat: &str) -> String {
    format!("{CALL_TAG}|{}|{chat}", account.as_str())
}

/// The number and chat a call notification's tag names.
fn read_call_tag(tag: &str) -> Option<ChatKey> {
    let mut parts = tag.splitn(3, '|');
    let (Some(CALL_TAG), Some(account), Some(chat)) = (parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    Some(ChatKey::new(AccountId(account.into()), chat))
}

/// A frame from the core as a picture GPUI draws: its RGBA bytes as BGRA.
pub(crate) fn render_image(frame: &chirpy_core::image::Rgba) -> Option<Arc<RenderImage>> {
    render_image_as(frame, false)
}

/// [`render_image`], flipped left to right when `mirrored`: our own camera
/// is shown as a mirror shows us, as every call app does. Only the preview
/// is flipped; the peer gets the camera's picture as it is.
pub(crate) fn render_image_as(
    frame: &chirpy_core::image::Rgba,
    mirrored: bool,
) -> Option<Arc<RenderImage>> {
    let mut bytes = frame.pixels.to_vec();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    if mirrored && frame.width > 0 {
        for row in bytes.chunks_exact_mut(frame.width * 4) {
            row.as_chunks_mut::<4>().0.reverse();
        }
    }
    let buffer = image::RgbaImage::from_raw(frame.width as u32, frame.height as u32, bytes)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

/// Whether a chat can be called from here: a person always, a group while
/// group calls are on, a channel or broadcast list never.
pub(crate) fn callable(kind: ChatKind, group_calls: bool) -> bool {
    match kind {
        ChatKind::Direct => true,
        ChatKind::Group => group_calls,
        ChatKind::Broadcast => false,
    }
}

impl Shell {
    /// Takes one event of `account` that concerns calls.
    pub(crate) fn follow_calls(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::Call(update) => self.take_call(account, (**update).clone(), cx),
            Event::PhoneOnlyCall(update) => self.phone_only_call(account, update, cx),
            Event::CallDevices(devices) => self.calls.devices = Some((**devices).clone()),
            Event::CallVideo {
                local,
                remote,
                from,
            } => {
                // While the screen is shared our own picture is the screen,
                // which the call screen does not draw back at us.
                if let Some(frame) = local
                    && !self.calls.share.wanted()
                {
                    let old = self.calls.local.take();
                    self.calls.local = render_image_as(frame, true);
                    drop_image(old, cx);
                }
                // A group call keeps a picture per member for their tile.
                if let (Some(member), Some(frame)) = (from, remote) {
                    if let Some(image) = render_image(frame) {
                        let old = self.calls.members.insert(member.clone(), image);
                        drop_image(old, cx);
                    }
                } else if let Some(frame) = remote {
                    let old = self.calls.remote.take();
                    self.calls.remote = render_image(frame);
                    drop_image(old, cx);
                }
            }
            Event::CallLog(messages) => {
                self.calls.logs.insert(account.clone(), messages.clone());
            }
            // The link goes to the clipboard and nowhere else: it is a secret.
            Event::CallLinkCreated { result, .. } => match result {
                Ok(link) => {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                        link.as_str().to_owned(),
                    ));
                    self.toast(translated(self.locale, "Call link copied"), cx);
                }
                Err(error) => self.toast(error.clone(), cx),
            },
            _ => {}
        }
    }

    fn take_call(&mut self, account: &AccountId, update: CallUpdate, cx: &mut Context<Self>) {
        let chat = update.chat.clone();
        let phase = update.phase;
        let key = ChatKey::new(account.clone(), chat.as_str());
        let audible = self.store().chat(&key).is_none_or(|found| {
            !found.muted(chirpy_core::util::now())
                && self
                    .manager
                    .roster()
                    .profile(account)
                    .is_some_and(|profile| profile.notifications && !profile.hidden)
        });
        let applied = self
            .calls
            .screen
            .apply(account, update.clone(), audible, Instant::now());
        if applied.decline {
            self.manager.send(account, Command::DeclineCall);
            self.missed_while_busy(account, &update, cx);
        }
        if applied.ringing {
            self.announce_call(account, &update, cx);
        }
        if let Some((account, chat)) = applied.stop_announcing {
            crate::system_notify::dismiss(&call_tag(&account, &chat), cx);
        }
        self.settle_screen_share();
        if !phase.is_live() {
            self.forget_pictures(cx);
            // The call was filed: the Calls view shows it.
            if self.overlay == Some(Overlay::Calls) {
                self.manager.send(account, Command::LoadCallLog);
            }
        }
        self.after_call_change(cx);
    }

    /// Plays what the call calls for and keeps its screen current.
    fn after_call_change(&mut self, cx: &mut Context<Self>) {
        self.calls.tones.set(self.calls.screen.tone());
        if self.calls.screen.call().is_none() {
            self.calls.picking = false;
            self.settle_screen_share();
        }
        self.tick_call(cx);
        cx.notify();
    }

    /// Redraws the call on a timer while there is one: its length runs,
    /// its farewell ends, a call never placed gives up.
    fn tick_call(&mut self, cx: &mut Context<Self>) {
        if self.calls.ticking || self.calls.screen.call().is_none() {
            return;
        }
        self.calls.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CALL_TICK).await;
                let going = this.update(cx, |shell, cx| {
                    if shell.calls.screen.tick(Instant::now()) {
                        shell.calls.tones.set(shell.calls.screen.tone());
                        if shell.calls.screen.call().is_none() {
                            shell.forget_pictures(cx);
                        }
                        shell.settle_screen_share();
                    }
                    cx.notify();
                    let going = shell.calls.screen.call().is_some();
                    shell.calls.ticking = going;
                    going
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn forget_pictures(&mut self, cx: &mut Context<Self>) {
        for (_, image) in self.calls.members.drain() {
            drop_image(Some(image), cx);
        }
        drop_image(self.calls.local.take(), cx);
        drop_image(self.calls.remote.take(), cx);
    }

    /// The name a call shows: the chat's, or only "Locked chat" while its
    /// folder is shut.
    fn call_name(&self, account: &AccountId, chat: &str) -> String {
        if chat.is_empty() || chat == chirpy_core::model::CALL_LINK_CHAT {
            return translated(self.locale, "Call link").to_string();
        }
        let key = ChatKey::new(account.clone(), chat);
        match self.store().chat(&key) {
            Some(found) if self.hides_chat(found) => {
                translated(self.locale, "Locked chat").to_string()
            }
            Some(found) => found.name.clone(),
            None => chirpy_core::util::phone(chat.split('@').next().unwrap_or_default()),
        }
    }

    /// The picture of whoever the call is with; a call link has no chat
    /// and no picture.
    fn call_picture(&self, account: &AccountId, chat: &str) -> Option<std::path::PathBuf> {
        (!chat.is_empty()).then(|| self.profile_picture(account, chat, false))?
    }

    /// The number's name, when more than one is linked.
    fn call_number(&self, account: &AccountId) -> Option<String> {
        let roster = self.manager.roster();
        (roster.accounts.len() > 1)
            .then(|| {
                roster
                    .profile(account)
                    .map(|profile| self.account_name(profile))
            })
            .flatten()
    }

    /// Notifies a call that rings, with Answer and Decline on it, naming
    /// the number it rings on.
    fn announce_call(&mut self, account: &AccountId, call: &CallUpdate, cx: &mut Context<Self>) {
        let locked = self.lock.is_some();
        let name = self.call_name(account, &call.chat);
        let title = match (locked, self.call_number(account)) {
            (true, _) => "Chirpy".to_owned(),
            (false, Some(number)) => i18n::fill(
                &translated(self.locale, "{chat_name} · {account}"),
                &[("chat_name", &name), ("account", &number)],
            ),
            (false, None) => name,
        };
        let body = if locked {
            translated(self.locale, "Incoming call").to_string()
        } else {
            call_screen::incoming_text(self.locale, call, None)
        };
        crate::system_notify::show(
            SystemNotification {
                tag: call_tag(account, &call.chat).into(),
                title: title.into(),
                body: body.into(),
                actions: vec![
                    SystemNotificationAction {
                        id: ANSWER.into(),
                        label: translated(self.locale, "Answer"),
                    },
                    SystemNotificationAction {
                        id: DECLINE.into(),
                        label: translated(self.locale, "Decline"),
                    },
                ],
            },
            cx,
        );
    }

    /// Says that a call to another number was turned away while this one
    /// was up. The worker files it in that chat.
    fn missed_while_busy(
        &mut self,
        account: &AccountId,
        call: &CallUpdate,
        cx: &mut Context<Self>,
    ) {
        let name = self.call_name(account, &call.chat);
        let number = self
            .manager
            .roster()
            .profile(account)
            .map(|profile| self.account_name(profile))
            .unwrap_or_default();
        let text = i18n::fill(
            &translated(
                self.locale,
                "{name} called {number} while you were on another call",
            ),
            &[("name", &name), ("number", &number)],
        );
        self.toast(text.clone(), cx);
        crate::system_notify::show(
            SystemNotification {
                tag: format!("{}|missed", call_tag(account, &call.chat)).into(),
                title: translated(self.locale, "Missed call"),
                body: text.into(),
                actions: Vec::new(),
            },
            cx,
        );
    }

    /// A group call that rings on the phone only, while group calls are off.
    fn phone_only_call(&mut self, account: &AccountId, call: &CallUpdate, cx: &mut Context<Self>) {
        let tag = format!("{}|phone", call_tag(account, &call.chat));
        if call.phase != CallPhase::Incoming {
            crate::system_notify::dismiss(&tag, cx);
            return;
        }
        let key = ChatKey::new(account.clone(), call.chat.as_str());
        if self.store().chat(&key).is_some_and(|chat| chat.locked) {
            return;
        }
        let text = i18n::fill(
            &translated(
                self.locale,
                "{group} has a group call. Group calls are off in Settings: answer on your phone.",
            ),
            &[("group", &self.call_name(account, &call.chat))],
        );
        self.toast(text.clone(), cx);
        crate::system_notify::show(
            SystemNotification {
                tag: tag.into(),
                title: translated(self.locale, "Incoming call"),
                body: text.into(),
                actions: Vec::new(),
            },
            cx,
        );
    }

    /// Answers a click on a call notification; false when the tag is not
    /// a call's.
    pub(crate) fn call_alert(
        &mut self,
        tag: &str,
        action: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(key) = read_call_tag(tag) else {
            return false;
        };
        let ours = self.calls.screen.account() == Some(&key.account)
            && self
                .calls
                .screen
                .call()
                .is_some_and(|call| call.chat == key.chat.as_str());
        match action {
            Some(DECLINE) if ours => self.decline_call(cx),
            Some(ANSWER) if ours => {
                window.activate_window();
                self.answer_call(cx);
            }
            _ => window.activate_window(),
        }
        true
    }

    /// Calls `key`'s chat from the number that owns it.
    pub(crate) fn start_call(&mut self, key: &ChatKey, video: bool, cx: &mut Context<Self>) {
        if self.calls.screen.live() {
            self.toast(
                translated(self.locale, "Hang up the current call first"),
                cx,
            );
            return;
        }
        let placed = self
            .calls
            .screen
            .place(&key.account, key.chat.clone(), video, Instant::now());
        if let Some(command) = placed {
            self.manager.send(&key.account, command);
            self.manager.send(&key.account, Command::RefreshCallDevices);
            self.overlay = None;
        }
        self.after_call_change(cx);
    }

    /// A clicked call link: while group calls are off it only says so,
    /// else it asks before joining.
    pub(crate) fn open_call_link(
        &mut self,
        action: &OpenCallLink,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !chirpy_core::calls::group_calls_enabled() {
            self.toast(
                translated(self.locale, chirpy_core::calls::CALL_LINKS_OFF),
                cx,
            );
            return;
        }
        self.palette = None;
        self.overlay = Some(Overlay::ConfirmCallLink {
            token: action.token.clone(),
            video: action.video,
        });
        cx.notify();
    }

    /// Joins the call link, from the number on screen, else the first.
    fn join_call_link(&mut self, token: String, video: bool, cx: &mut Context<Self>) {
        self.overlay = None;
        if self.calls.screen.live() {
            self.toast(
                translated(self.locale, "Hang up the current call first"),
                cx,
            );
            return;
        }
        let Some(account) = self
            .number_on_screen()
            .or_else(|| self.manager.roster().order().into_iter().next())
        else {
            return;
        };
        let placed = self
            .calls
            .screen
            .place_link(&account, token, video, Instant::now());
        if let Some(command) = placed {
            self.manager.send(&account, command);
            self.manager.send(&account, Command::RefreshCallDevices);
        }
        self.after_call_change(cx);
    }

    /// Asks before joining a call link: the message, button or preview that
    /// held it may have said anything, and joining turns on the microphone.
    pub(crate) fn confirm_call_link_panel(
        &self,
        token: &str,
        video: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let said = if video {
            translated(
                locale,
                "This link joins a video call. Your microphone and camera turn on as you join.",
            )
        } else {
            translated(
                locale,
                "This link joins a voice call. Your microphone turns on as you join.",
            )
        };
        let token = token.to_owned();
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(locale, "Join the call?")),
            )
            .child(div().text_color(tokens.muted_foreground).child(said))
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "call-link-cancel",
                            translated(locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(crate::shell::Dismiss), cx)
                        }),
                    )
                    .child(
                        button(
                            "call-link-join",
                            translated(locale, "Join"),
                            Look::Primary,
                            tokens,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.join_call_link(token.clone(), video, cx)
                            },
                        )),
                    ),
            )
            .into_any_element()
    }

    fn call_account(&self) -> Option<AccountId> {
        self.calls.screen.account().cloned()
    }

    pub(crate) fn answer_call(&mut self, cx: &mut Context<Self>) {
        let Some(account) = self.call_account() else {
            return;
        };
        if self.calls.screen.answer() {
            self.manager.send(&account, Command::AnswerCall);
            self.manager.send(&account, Command::RefreshCallDevices);
            self.calls.screen.hidden = false;
        }
        self.after_call_change(cx);
    }

    pub(crate) fn decline_call(&mut self, cx: &mut Context<Self>) {
        self.end_call(Command::DeclineCall, cx);
    }

    pub(crate) fn hang_up(&mut self, cx: &mut Context<Self>) {
        self.end_call(Command::HangupCall, cx);
    }

    fn end_call(&mut self, command: Command, cx: &mut Context<Self>) {
        let Some(account) = self.call_account() else {
            return;
        };
        self.manager.send(&account, command);
        if let Some((account, chat)) = self.calls.screen.dismiss() {
            crate::system_notify::dismiss(&call_tag(&account, &chat), cx);
        }
        self.forget_pictures(cx);
        self.after_call_change(cx);
    }

    /// Sends a change of the live call to its number.
    pub(crate) fn call_command(&mut self, command: Command, cx: &mut Context<Self>) {
        if let Some(account) = self.call_account() {
            self.manager.send(&account, command);
        }
        cx.notify();
    }

    /// Opens the Calls view, asking every number for its history.
    pub(crate) fn open_calls(&mut self, cx: &mut Context<Self>) {
        let accounts: Vec<AccountId> = self
            .profiles_ids()
            .into_iter()
            .filter(|id| self.store().account(id).is_some())
            .collect();
        for account in accounts {
            self.manager.send(&account, Command::LoadCallLog);
        }
        self.overlay = Some(Overlay::Calls);
        cx.notify();
    }

    fn profiles_ids(&self) -> Vec<AccountId> {
        self.manager
            .roster()
            .shown()
            .map(|profile| profile.id.clone())
            .collect()
    }

    /// Forgets the call and history of a number being removed.
    pub(crate) fn forget_calls(&mut self, account: &AccountId) {
        self.calls.screen.forget_account(account);
        self.calls.logs.remove(account);
        self.calls.tones.set(self.calls.screen.tone());
    }
}

/// Lets the window's atlas go of a picture no longer drawn.
fn drop_image(image: Option<Arc<RenderImage>>, cx: &mut App) {
    if let Some(image) = image {
        cx.drop_image(image, None);
    }
}

// What the calls look like.
impl Shell {
    /// The voice and video buttons of a chat's header.
    pub(crate) fn call_buttons(
        &self,
        key: &ChatKey,
        kind: ChatKind,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !callable(kind, self.prefs.group_calls) {
            return None;
        }
        let button = |id: &'static str, icon: IconName, tip: SharedString, video: bool| {
            let key = key.clone();
            round(id, icon, tokens.muted_foreground, tokens)
                .labelled(tip)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    // The header's own click opens the info panel.
                    cx.stop_propagation();
                    this.start_call(&key, video, cx);
                }))
        };
        Some(
            h_flex()
                .gap(px(2.))
                .child(button(
                    "call-voice",
                    IconName::Phone,
                    translated(self.locale, "Voice call"),
                    false,
                ))
                .child(button(
                    "call-video",
                    IconName::Video,
                    translated(self.locale, "Video call"),
                    true,
                ))
                .into_any_element(),
        )
    }

    /// What a call puts over the window: the prompt of a call that rings,
    /// the call screen, or the bar that brings it back.
    pub(crate) fn call_layer(
        &self,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let call = self.calls.screen.call()?;
        let account = self.calls.screen.account()?;
        if call.phase == CallPhase::Incoming {
            return Some(self.ringing(call, account, tokens, cx));
        }
        if self.calls.screen.open() {
            return Some(self.call_screen(call, account, tokens, window, cx));
        }
        None
    }

    /// The bar over the chats while the call screen is put away.
    pub(crate) fn call_bar(&self, tokens: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let call = self.calls.screen.call()?;
        let account = self.calls.screen.account()?;
        if !self.calls.screen.hidden || !call.phase.is_live() {
            return None;
        }
        let text = i18n::fill(
            &translated(self.locale, "On a call with {name} · {status}"),
            &[
                ("name", &self.call_name(account, &call.chat)),
                ("status", &call_screen::status(self.locale, call)),
            ],
        );
        Some(
            h_flex()
                .id("call-bar")
                .flex_shrink_0()
                .h(px(32.))
                .px(px(16.))
                .gap(px(8.))
                .bg(tokens.accent)
                .text_color(tokens.primary_foreground)
                .text_size(size::meta())
                .reachable_on(tokens.accent, tokens)
                .cursor_pointer()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.calls.screen.hidden = false;
                    cx.notify();
                }))
                .child(icon_of(IconName::PhoneCall, tokens.primary_foreground))
                .child(div().flex_1().truncate().child(text))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(translated(self.locale, "Return to call")),
                )
                .into_any_element(),
        )
    }

    fn ringing(
        &self,
        call: &CallUpdate,
        account: &AccountId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self.call_name(account, &call.chat);
        let number = self
            .manager
            .roster()
            .profile(account)
            .map(|profile| (self.account_name(profile), tokens.tint(profile.tint)));
        let kind = ChatKind::from_id(&call.chat);
        let card = v_flex()
            .id("call-ringing")
            .occlude()
            .w(px(360.))
            .p(px(20.))
            .gap(px(12.))
            .items_center()
            .bg(tokens.panel)
            .border_1()
            .border_color(tokens.border)
            .rounded(px(12.))
            .shadow_lg()
            .child(avatar_with(
                self.call_picture(account, &call.chat),
                &name,
                kind,
                tokens,
            ))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(
                div()
                    .text_color(tokens.muted_foreground)
                    .child(call_screen::incoming_text(self.locale, call, None)),
            )
            // Which number it rings on, so the answer goes from the right one.
            .when_some(number, |card, (number, tint)| {
                card.child(
                    h_flex()
                        .gap(px(6.))
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(translated(self.locale, "Ringing on"))
                        .child(account_chip(number, tint, tokens)),
                )
            })
            .child(
                h_flex()
                    .gap(px(12.))
                    .pt(px(4.))
                    .child(
                        button(
                            "call-decline",
                            translated(self.locale, "Decline"),
                            Look::Danger,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.decline_call(cx))),
                    )
                    .child(
                        button(
                            "call-answer",
                            translated(self.locale, "Answer"),
                            Look::Primary,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.answer_call(cx))),
                    ),
            );
        div()
            .absolute()
            .top(px(56.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(card)
            .into_any_element()
    }

    /// Says the picture the peer sends is their screen: it looks like any
    /// video otherwise.
    fn peer_screen_note(&self, tokens: &Tokens) -> gpui::Div {
        h_flex()
            .flex_shrink_0()
            .gap(px(4.))
            .text_size(size::meta())
            .text_color(tokens.muted_foreground)
            .child(icon_of(IconName::ScreenShare, tokens.muted_foreground))
            .child(translated(self.locale, "Sharing their screen"))
    }

    fn call_screen(
        &self,
        call: &CallUpdate,
        account: &AccountId,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self.call_name(account, &call.chat);
        let live = call.phase.is_live();
        // A group call that is up shows a tile for each person on it.
        let grid = call
            .group
            .as_ref()
            .filter(|_| live)
            .map(|group| self.group_grid(call, group, account, window, tokens));
        let number = self
            .call_number(account)
            .zip(self.manager.roster().profile(account))
            .map(|(number, profile)| account_chip(number, tokens.tint(profile.tint), tokens));
        let status_color = match call.phase {
            CallPhase::Failed => tokens.warning,
            CallPhase::Ended => tokens.muted_foreground,
            _ => tokens.accent,
        };
        let picture = self
            .calls
            .remote
            .clone()
            .filter(|_| call.video && live && grid.is_none())
            .map(|frame| {
                img(ImageSource::Render(frame))
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .into_any_element()
            });
        let status = call_screen::status(self.locale, call);
        let notes = call_screen::notes(self.locale, call)
            .into_iter()
            .map(|note| {
                div()
                    .text_size(size::meta())
                    .text_color(tokens.warning)
                    .child(note)
            });
        // With the peer's picture up, who and how long go in the top bar
        // and the picture takes the rest; without it, the face is the call.
        let title = (picture.is_some() || grid.is_some()).then(|| {
            h_flex()
                .gap(px(8.))
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.clone()),
                )
                .child(div().text_color(status_color).child(status.clone()))
                .when(call.peer_sharing_screen, |title| {
                    title.child(self.peer_screen_note(tokens))
                })
        });
        // Who rang a group call here: the group alone does not say.
        let caller = call
            .group
            .as_ref()
            .filter(|_| call.phase == CallPhase::Incoming)
            .and_then(|group| group.caller.as_deref())
            .map(|id| self.person(account, id));
        let face = (picture.is_none() && grid.is_none()).then(|| {
            v_flex()
                .items_center()
                .gap(px(10.))
                .child(avatar_with(
                    self.call_picture(account, &call.chat),
                    &name,
                    ChatKind::from_id(&call.chat),
                    tokens,
                ))
                .child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.clone()),
                )
                .child(div().text_color(status_color).child(status.clone()))
                .when_some(caller, |face, caller| {
                    face.child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(i18n::fill(
                                &translated(self.locale, "{name} is calling"),
                                &[("name", &caller)],
                            )),
                    )
                })
                .when(call.video_requested, |face| {
                    // The camera button below answers it.
                    face.child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.accent)
                            .child(translated(
                                self.locale,
                                "Wants to switch to video: turn on your camera to answer",
                            )),
                    )
                })
                .when(call.peer_sharing_screen, |face| {
                    face.child(self.peer_screen_note(tokens))
                })
                .when(
                    call.video && call.phase == CallPhase::Active && !call.remote_video,
                    |face| {
                        face.child(
                            div()
                                .text_size(size::meta())
                                .text_color(tokens.muted_foreground)
                                .child(translated(self.locale, "Their camera is off")),
                        )
                    },
                )
        });
        let own = self
            .calls
            .local
            .clone()
            .filter(|_| call.camera_on && live && grid.is_none())
            .map(|frame| {
                div()
                    .absolute()
                    .right(px(20.))
                    .bottom(px(96.))
                    .w(px(200.))
                    .h(px(112.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(tokens.border)
                    .child(
                        img(ImageSource::Render(frame))
                            .size_full()
                            .object_fit(ObjectFit::Cover),
                    )
            });
        v_flex()
            .id("call-screen")
            .absolute()
            .inset_0()
            .bg(tokens.background)
            .occlude()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                h_flex()
                    .h(px(48.))
                    .px(px(16.))
                    .gap(px(8.))
                    .flex_shrink_0()
                    .when_some(number, |row, chip| row.child(chip))
                    .when_some(title, |row, title| row.child(title))
                    .child(div().flex_1())
                    .when(live, |row| {
                        row.child(
                            round(
                                "call-hide",
                                IconName::Minimize2,
                                tokens.muted_foreground,
                                tokens,
                            )
                            .labelled(translated(self.locale, "Back to chats"))
                            .on_click(cx.listener(
                                |this, _: &ClickEvent, _, cx| {
                                    this.calls.screen.hidden = true;
                                    this.calls.picking = false;
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .gap(px(16.))
                    .overflow_hidden()
                    .when_some(picture, |area, picture| {
                        area.child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .px(px(24.))
                                .overflow_hidden()
                                .child(picture),
                        )
                    })
                    .when_some(grid, |area, grid| area.child(grid))
                    .when_some(face, |area, face| area.child(face))
                    .children(notes)
                    .when_some(own, |area, own| area.child(own)),
            )
            .when(live && self.calls.picking, |column| {
                column.child(self.device_picker(call, tokens, cx))
            })
            .when(
                live && matches!(self.calls.share, crate::screen_share::Share::Asked(_)),
                |column| column.child(self.screen_share_question(tokens, cx)),
            )
            .when(live, |column| {
                column.child(self.call_controls(call, tokens, cx))
            })
            .into_any_element()
    }

    fn call_controls(
        &self,
        call: &CallUpdate,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let muted = call.muted;
        let camera_on = call.camera_on;
        let connected = call.phase.is_connected();
        // A group call takes video only when it began as one: the library
        // refuses to turn a group's voice call into video.
        let camera = call.group.is_none() || call.video;
        // A screen travels as the call's video, so a voice call has no way
        // to carry one.
        let screen = call.video && connected && crate::screen_share::supported(cx);
        let sharing = self.calls.share.wanted();
        let control = |id: &'static str, icon: IconName, tip: SharedString, on: bool| {
            round(
                id,
                icon,
                if on {
                    tokens.foreground
                } else {
                    tokens.warning
                },
                tokens,
            )
            .size(px(48.))
            .border_1()
            .border_color(tokens.border)
            .labelled(tip)
        };
        h_flex()
            .flex_shrink_0()
            .justify_center()
            .gap(px(16.))
            .py(px(20.))
            .child(
                control(
                    "call-mute",
                    if muted {
                        IconName::MicOff
                    } else {
                        IconName::Mic
                    },
                    if muted {
                        translated(locale, "Unmute")
                    } else {
                        translated(locale, "Mute")
                    },
                    !muted,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.call_command(Command::SetCallMuted(!muted), cx)
                })),
            )
            .when(camera, |row| {
                row.child(
                    control(
                        "call-camera",
                        if camera_on || !call.video {
                            IconName::Video
                        } else {
                            IconName::VideoOff
                        },
                        if !call.video {
                            translated(locale, "Start video")
                        } else if camera_on {
                            translated(locale, "Turn camera off")
                        } else {
                            translated(locale, "Turn camera on")
                        },
                        camera_on || !call.video,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            if connected {
                                this.call_command(Command::SetCallCamera(!camera_on), cx)
                            }
                        },
                    )),
                )
            })
            .when(screen, |row| {
                row.child(
                    control(
                        "call-screen-share",
                        if sharing {
                            IconName::ScreenShareOff
                        } else {
                            IconName::ScreenShare
                        },
                        if sharing {
                            translated(locale, "Stop sharing your screen")
                        } else {
                            translated(locale, "Share screen")
                        },
                        !sharing,
                    )
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_screen_share(cx)),
                    ),
                )
            })
            .child(
                control(
                    "call-devices",
                    IconName::Settings2,
                    translated(locale, "Devices"),
                    true,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.calls.picking = !this.calls.picking;
                    if this.calls.picking {
                        this.call_command(Command::RefreshCallDevices, cx);
                    }
                    cx.notify();
                })),
            )
            .child(
                div()
                    .id("call-hang-up")
                    .reachable_on(tokens.danger, tokens)
                    .size(px(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .bg(tokens.danger)
                    .hover(|style| style.opacity(0.85))
                    .child(icon_of(IconName::PhoneOff, gpui::white()))
                    .labelled(translated(locale, "Hang up"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.hang_up(cx))),
            )
            .into_any_element()
    }

    /// The microphone, speaker and camera the call uses, for this call only.
    /// A group call's tiles: those on the call first, then ourselves (our
    /// camera while it runs, else our photo, with a muted sign), then those
    /// only asked to it; past [`call_screen::MAX_TILES`] the last tile counts the rest.
    /// A member whose camera is on fills their tile; anyone else keeps their
    /// photo. A locked chat's call names nobody. The room is the window less
    /// the top bar and the controls, as laid out below.
    fn group_grid(
        &self,
        call: &CallUpdate,
        group: &chirpy_core::calls::GroupCall,
        account: &AccountId,
        window: &Window,
        tokens: &Tokens,
    ) -> AnyElement {
        use call_screen::{MAX_TILES, TILE_GAP, tile_grid};
        enum Tile {
            Person { id: String, joined: bool },
            Us,
            More(usize),
        }
        let hidden = self
            .store()
            .chat(&ChatKey::new(account.clone(), call.chat.as_str()))
            .is_some_and(|chat| self.hides_chat(chat));
        let mut tiles: Vec<Tile> = Vec::new();
        if !hidden {
            let person = |joined: bool| {
                group
                    .participants
                    .iter()
                    .filter(move |person| person.joined == joined)
                    .map(move |person| Tile::Person {
                        id: person.id.clone(),
                        joined,
                    })
            };
            tiles.extend(person(true));
            tiles.push(Tile::Us);
            tiles.extend(person(false));
        } else {
            tiles.push(Tile::Us);
        }
        if tiles.len() > MAX_TILES {
            let rest = tiles.len() - (MAX_TILES - 1);
            tiles.truncate(MAX_TILES - 1);
            tiles.push(Tile::More(rest));
        }
        let viewport = window.viewport_size();
        let width = crate::scale::points(viewport.width) - 48.0;
        let picker = if self.calls.picking { 200.0 } else { 0.0 };
        // The top bar is 48 points and the controls 88, with room between.
        let height = crate::scale::points(viewport.height) - 48.0 - 88.0 - 24.0 - picker;
        let rects = tile_grid(tiles.len(), width, height, TILE_GAP);
        let camera = (call.video && call.camera_on)
            .then(|| self.calls.local.clone())
            .flatten();
        let own = self
            .store()
            .account(account)
            .and_then(|state| state.me.clone());
        let you = translated(self.locale, "You");
        let tile_frame = |rect: &call_screen::TileRect| {
            div()
                .absolute()
                .left(px(rect.x))
                .top(px(rect.y))
                .w(px(rect.width))
                .h(px(rect.height))
                .rounded(px(14.))
                .overflow_hidden()
                .bg(tokens.panel)
                .border_1()
                .border_color(tokens.border)
        };
        // A name on a picture; a screen being shared says so with its sign.
        let label = |name: SharedString, screen: bool| {
            h_flex()
                .absolute()
                .left(px(10.))
                .bottom(px(10.))
                .px(px(8.))
                .py(px(2.))
                .gap(px(4.))
                .rounded(px(6.))
                .bg(tokens.background.opacity(0.7))
                .text_size(size::meta())
                .when(screen, |label| {
                    label.child(icon_of(IconName::ScreenShare, tokens.foreground))
                })
                .child(name)
        };
        let photo = |picture: Option<std::path::PathBuf>, name: &str| {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .child(avatar_with(picture, name, ChatKind::Direct, tokens))
                .child(
                    div()
                        .max_w_full()
                        .px(px(8.))
                        .truncate()
                        .text_size(size::meta())
                        .child(name.to_owned()),
                )
        };
        let mut grid = div()
            .relative()
            .flex_shrink_0()
            .w(px(width.max(0.0)))
            .h(px(height.max(0.0)));
        for (tile, rect) in tiles.into_iter().zip(&rects) {
            let element = match tile {
                Tile::Person { id, joined } => {
                    let name = self.person(account, &id);
                    let person = group.participants.iter().find(|person| person.id == id);
                    let video = person
                        .filter(|person| person.video)
                        .and_then(|_| self.calls.members.get(&id).cloned());
                    // A screen is shown whole; a face fills its tile.
                    let screen = person.is_some_and(|person| person.sharing_screen);
                    let fit = if screen {
                        ObjectFit::Contain
                    } else {
                        ObjectFit::Cover
                    };
                    let frame = tile_frame(rect).id(SharedString::from(format!("tile-{id}")));
                    match video {
                        Some(image) => frame
                            .child(img(ImageSource::Render(image)).size_full().object_fit(fit))
                            .child(label(name.into(), screen)),
                        None => frame
                            .child(photo(self.profile_picture(account, &id, false), &name))
                            .when(!joined, |tile| tile.opacity(0.5)),
                    }
                }
                Tile::Us => {
                    let frame = tile_frame(rect).id("tile-you");
                    let frame = match camera.clone() {
                        Some(image) => frame
                            .child(
                                img(ImageSource::Render(image))
                                    .size_full()
                                    .object_fit(ObjectFit::Cover),
                            )
                            .child(label(you.clone(), false)),
                        None => frame.child(photo(
                            own.as_deref()
                                .and_then(|me| self.profile_picture(account, me, false)),
                            &you,
                        )),
                    };
                    frame.when(call.muted, |tile| {
                        tile.child(
                            div()
                                .absolute()
                                .top(px(10.))
                                .right(px(10.))
                                .size(px(30.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(tokens.danger)
                                .child(icon_of(IconName::MicOff, gpui::white())),
                        )
                    })
                }
                Tile::More(rest) => tile_frame(rect)
                    .id("tile-more")
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tokens.muted_foreground)
                    .child(format!("+{rest}")),
            };
            grid = grid.child(element);
        }
        grid.into_any_element()
    }

    fn device_picker(
        &self,
        call: &CallUpdate,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(devices) = &self.calls.devices else {
            return div()
                .flex_shrink_0()
                .p(px(12.))
                .text_color(tokens.muted_foreground)
                .child(translated(self.locale, "Looking for devices…"))
                .into_any_element();
        };
        let audio = |list: &[chirpy_core::calls::AudioDevice]| {
            list.iter()
                .map(|device| (device.id.clone(), device.label.clone()))
                .collect::<Vec<_>>()
        };
        let cameras: Vec<(String, String)> = devices
            .cameras
            .iter()
            .map(|device| (device.id.clone(), device.label.clone()))
            .collect();
        let mut sections = vec![
            (
                "mic",
                translated(self.locale, "Microphone"),
                audio(&devices.microphones),
                call.microphone.clone(),
                Command::SetCallMicrophone as fn(Option<String>) -> Command,
            ),
            (
                "speaker",
                translated(self.locale, "Speaker"),
                audio(&devices.speakers),
                call.speaker.clone(),
                Command::SetCallSpeaker,
            ),
        ];
        if call.video {
            sections.push((
                "camera",
                translated(self.locale, "Camera"),
                cameras,
                call.camera.clone(),
                Command::SetCallCameraDevice,
            ));
        }
        let system = translated(self.locale, "System default");
        h_flex()
            .flex_shrink_0()
            .self_center()
            .items_start()
            .gap(px(24.))
            .mt(px(12.))
            .p(px(16.))
            .bg(tokens.panel)
            .border_1()
            .border_color(tokens.border)
            .rounded(px(12.))
            .children(sections.into_iter().map(|(id, title, list, chosen, make)| {
                let options = std::iter::once((None, system.to_string()))
                    .chain(list.into_iter().map(|(id, label)| (Some(id), label)));
                v_flex()
                    .w(px(220.))
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(size::meta())
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tokens.muted_foreground)
                            .child(title),
                    )
                    .children(options.enumerate().map(|(index, (device, label))| {
                        let picked = device == chosen;
                        h_flex()
                            .id(SharedString::from(format!("device-{id}-{index}")))
                            .reachable(tokens)
                            .gap(px(6.))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(size::radius())
                            .cursor_pointer()
                            .hover(|style| style.bg(tokens.muted))
                            .child(div().w(px(16.)).when(picked, |mark| {
                                mark.child(icon_of(IconName::Check, tokens.accent))
                            }))
                            .child(div().flex_1().truncate().child(label))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.call_command(make(device.clone()), cx)
                            }))
                    }))
            }))
            .into_any_element()
    }

    /// Every shown number's calls, newest first, each with a way to call
    /// back.
    /// **New call link**: a voice and a video link for each number. The link
    /// WhatsApp makes is copied, for the person to send by hand.
    fn call_link_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        self.number_action(
            "calls-new-link",
            translated(locale, "New call link"),
            None,
            vec![
                (translated(locale, "Voice call link"), false),
                (translated(locale, "Video call link"), true),
            ],
            |shell, account, video, _, _| {
                shell
                    .manager
                    .send(&account, Command::CreateCallLink { video });
            },
            cx,
        )
    }

    pub(crate) fn calls_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let store = self.store();
        let mut entries: Vec<(&AccountId, &Message)> = self
            .calls
            .logs
            .iter()
            .filter(|(account, _)| !store.is_hidden(account))
            .flat_map(|(account, messages)| messages.iter().map(move |message| (account, message)))
            .filter(|(_, message)| matches!(message.content, Content::Call { .. }))
            .collect();
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.1.timestamp));
        entries.truncate(CALLS_SHOWN);
        let several = self.manager.roster().shown().count() > 1;
        let mut column = v_flex().gap(px(2.)).child(
            h_flex()
                .pb(px(8.))
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_size(size::title())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(translated(self.locale, "Calls")),
                )
                .child(self.call_link_button(cx)),
        );
        if entries.is_empty() {
            column = column.child(
                div()
                    .py(px(24.))
                    .text_color(tokens.muted_foreground)
                    .child(translated(self.locale, "No calls yet")),
            );
        }
        for (index, (account, message)) in entries.into_iter().enumerate() {
            let Content::Call { video, status, .. } = &message.content else {
                continue;
            };
            let video = *video;
            let key = ChatKey::new(account.clone(), message.chat.as_str());
            let name = self.call_name(account, &message.chat);
            let missed = status.is_bad();
            let icon = call_icon(missed, message.from_me);
            let chip = several
                .then(|| self.manager.roster().profile(account))
                .flatten()
                .map(|profile| {
                    account_chip(
                        self.account_name(profile),
                        tokens.tint(profile.tint),
                        tokens,
                    )
                });
            let can_call = self
                .store()
                .chat(&key)
                .is_some_and(|chat| callable(chat.kind, self.prefs.group_calls))
                && !self
                    .store()
                    .chat(&key)
                    .is_some_and(|chat| self.hides_chat(chat));
            let open = key.clone();
            let again = key.clone();
            column = column.child(
                h_flex()
                    .id(SharedString::from(format!("call-log-{index}")))
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(size::radius())
                    .reachable(tokens)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        // A call joined by link belongs to no chat: its row
                        // only records the call.
                        if open.chat == chirpy_core::model::CALL_LINK_CHAT {
                            return;
                        }
                        this.overlay = None;
                        if this.store().chat(&open).is_some() {
                            this.show_chat(open.clone(), None, window, cx);
                        }
                        cx.notify();
                    }))
                    .child(icon_of(
                        icon,
                        if missed {
                            tokens.warning
                        } else {
                            tokens.muted_foreground
                        },
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .when(missed, |name| name.text_color(tokens.warning))
                                    .child(name),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(size::meta())
                                    .text_color(tokens.muted_foreground)
                                    .child(format!(
                                        "{} · {} {}",
                                        message.content.summary_in(self.locale),
                                        chirpy_core::util::day_label(
                                            self.locale,
                                            message.timestamp
                                        ),
                                        chirpy_core::util::clock(message.timestamp),
                                    )),
                            ),
                    )
                    .when_some(chip, |row, chip| row.child(chip))
                    .when(can_call, |row| {
                        row.child(
                            round(
                                SharedString::from(format!("call-again-{index}")),
                                if video {
                                    IconName::Video
                                } else {
                                    IconName::Phone
                                },
                                tokens.accent,
                                tokens,
                            )
                            .labelled(translated(self.locale, "Call back"))
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.start_call(&again, video, cx);
                                },
                            )),
                        )
                    }),
            );
        }
        column.into_any_element()
    }
}

impl Shell {
    /// A call in a chat's history: which way, how it went, and a way to
    /// call back.
    pub(crate) fn call_entry(
        &self,
        message: &Message,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Content::Call { video, status, .. } = &message.content else {
            return div().into_any_element();
        };
        let video = *video;
        let missed = status.is_bad();
        let icon = call_icon(missed, message.from_me);
        // Missed is already in the summary; other ends say how.
        let how = (missed && *status != chirpy_core::model::CallStatus::Missed)
            .then(|| call_screen::outcome_text(self.locale, *status, CallPhase::Ended));
        let key = self.thread.as_ref().map(|thread| thread.key.clone());
        let can_call = key.as_ref().is_some_and(|key| {
            self.store()
                .chat(key)
                .is_some_and(|chat| callable(chat.kind, self.prefs.group_calls))
        });
        h_flex()
            .gap(px(10.))
            .child(icon_of(
                icon,
                if missed {
                    tokens.warning
                } else {
                    tokens.muted_foreground
                },
            ))
            .child(
                v_flex()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(message.content.summary_in(self.locale)),
                    )
                    .when_some(how, |column, how| {
                        column.child(
                            div()
                                .text_size(size::meta())
                                .text_color(tokens.muted_foreground)
                                .child(how),
                        )
                    }),
            )
            .when_some(key.filter(|_| can_call), |row, key| {
                row.child(
                    round(
                        SharedString::from(format!("call-back-{}", message.id)),
                        if video {
                            IconName::Video
                        } else {
                            IconName::Phone
                        },
                        tokens.accent,
                        tokens,
                    )
                    .labelled(translated(self.locale, "Call back"))
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.start_call(&key, video, cx);
                        },
                    )),
                )
            })
            .into_any_element()
    }
}

/// The icon of a call in a history: missed, made or taken.
fn call_icon(missed: bool, from_me: bool) -> IconName {
    match (missed, from_me) {
        (true, false) => IconName::PhoneMissed,
        (_, true) => IconName::PhoneOutgoing,
        (false, false) => IconName::PhoneIncoming,
    }
}

/// How many calls the Calls view lists.
const CALLS_SHOWN: usize = 100;

/// A round icon button.
pub(crate) fn round(
    id: impl Into<gpui::ElementId>,
    icon: IconName,
    color: gpui::Hsla,
    tokens: &Tokens,
) -> gpui::Stateful<gpui::Div> {
    let hover = tokens.muted;
    div()
        .id(id)
        .reachable(tokens)
        .size(px(32.))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(icon_of(icon, color))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_picture_is_flipped_and_the_peer_s_is_not() {
        // One row of two pixels: red, then blue.
        let frame = chirpy_core::image::Rgba {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 0, 255, 255].into(),
        };
        let bytes = |image: Arc<RenderImage>| image.as_bytes(0).unwrap().to_vec();
        // GPUI's order is BGRA.
        assert_eq!(
            bytes(render_image(&frame).unwrap()),
            [0, 0, 255, 255, 255, 0, 0, 255]
        );
        assert_eq!(
            bytes(render_image_as(&frame, true).unwrap()),
            [255, 0, 0, 255, 0, 0, 255, 255]
        );
    }

    #[test]
    fn a_call_tag_names_its_number_and_chat_and_no_message_tag_reads_as_one() {
        let account = AccountId("2".into());
        let tag = call_tag(&account, "15550100001@s.whatsapp.net");
        let key = read_call_tag(&tag).unwrap();
        assert_eq!(key.account, account);
        assert_eq!(key.chat.as_str(), "15550100001@s.whatsapp.net");
        assert!(read_call_tag("chirpy|2|15550100001@s.whatsapp.net|m1").is_none());
    }

    #[test]
    fn people_are_callable_groups_only_with_the_experiment_and_channels_never() {
        assert!(callable(ChatKind::Direct, false));
        assert!(!callable(ChatKind::Group, false));
        assert!(callable(ChatKind::Group, true));
        assert!(!callable(ChatKind::Broadcast, true));
    }

    #[test]
    fn a_frame_reaches_gpui_as_bgra() {
        let frame = chirpy_core::image::Rgba::new(1, 1, vec![10u8, 20, 30, 255]);
        let image = render_image(&frame).unwrap();
        assert_eq!(image.as_bytes(0).unwrap(), &[30, 20, 10, 255]);
    }
}
