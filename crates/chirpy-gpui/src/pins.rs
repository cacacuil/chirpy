//! Pinned messages: pin or unpin from a message's menu, and a bar under the
//! conversation's header with the chat's pins. WhatsApp keeps three active
//! pins per chat, each for seven days, and the pin belongs to everyone in
//! the chat; it is written here only once WhatsApp has accepted it.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::archive::{MAX_ACTIVE_PINS, live_pins, next_pin, shown_pin};
use chirpy_core::backend::{Command, Event};
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, Content};
use chirpy_core::store::ChatKey;

use crate::conversation::Thread;
use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Reachable as _, icon_of, one_line, translated};

/// How tall the bar is: one line, whatever the number of pins.
const BAR_HEIGHT: f32 = 40.;

impl Thread {
    /// Whether message `id` is pinned in this chat right now.
    pub(crate) fn is_pinned(&self, id: &str) -> bool {
        let now = chirpy_core::util::now();
        self.pins
            .iter()
            .any(|pin| pin.id == id && pin.expires_at > now)
    }
}

impl Shell {
    /// Pins message `id` for everyone in the chat, or takes the pin back.
    pub(crate) fn toggle_pin(&mut self, id: &str, _: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let pinned = thread.is_pinned(id);
        // The phone replaces an existing pin when a fourth arrives: refuse
        // here, where the count is known.
        let now = chirpy_core::util::now();
        let others = live_pins(&thread.pins, now)
            .iter()
            .filter(|pin| pin.id != id)
            .count();
        if !pinned && others >= MAX_ACTIVE_PINS {
            let text = translated(self.locale, "This chat already has three pinned messages");
            self.toast(text, cx);
            return;
        }
        let key = thread.key.clone();
        self.manager.send_in_chat(
            &key,
            Command::SetMessagePinned {
                chat: key.chat.clone(),
                message: id.to_owned(),
                pinned: !pinned,
            },
        );
        cx.notify();
    }

    /// Takes what an event says about the open chat's pins.
    pub(crate) fn follow_pins(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        if &thread.key.account != account {
            return;
        }
        let chat = &thread.key.chat;
        match event {
            Event::Pins { chat: from, items } if from == chat => thread.pins = items.clone(),
            Event::PinChanged {
                chat: from, pinned, ..
            } if from == chat => {
                // One literal per branch, so both reach the catalogs.
                let text = if *pinned {
                    translated(self.locale, "Pinned for 7 days")
                } else {
                    translated(self.locale, "Pin removed")
                };
                self.toast(text, cx);
            }
            // A message that is gone, deleted or revoked, takes its pin along.
            Event::MessageDeleted { chat: from, id } if from == chat => {
                thread.pins.retain(|pin| &pin.id != id)
            }
            Event::MessageUpdated(message)
                if &message.chat == chat && matches!(message.content, Content::Revoked) =>
            {
                thread.pins.retain(|pin| pin.id != message.id)
            }
            Event::ChatCleared { chat: from, .. } if from == chat => thread.pins.clear(),
            _ => {}
        }
    }

    /// Asks for the pins of `key`, which just opened.
    pub(crate) fn load_pins(&self, key: &ChatKey) {
        self.manager
            .send_in_chat(key, Command::LoadPins(key.chat.clone()));
    }

    /// The line under the header: one pin at a time, newest first. A click
    /// takes the chat to that message and moves on to the next pin.
    pub(crate) fn pin_bar(
        &self,
        thread: &Thread,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let rows = live_pins(&thread.pins, chirpy_core::util::now());
        if rows.is_empty() {
            return None;
        }
        let shown = shown_pin(&rows, thread.pin_shown.as_deref());
        let row = &rows[shown];
        let text = one_line(&chirpy_core::text_markup::plain(&row.text, &[]));
        let described = i18n::fill(
            &translated(self.locale, "Pinned message {index} of {count}: {text}"),
            &[
                ("index", &(shown + 1).to_string()),
                ("count", &rows.len().to_string()),
                ("text", &text),
            ],
        );
        let target = row.id.clone();
        let next = rows[next_pin(rows.len(), shown)].id.clone();
        // One segment per pin, the newest at the bottom, the shown one lit.
        let segments = v_flex()
            .gap(px(2.))
            .h(px(BAR_HEIGHT - 16.))
            .w(px(3.))
            .flex_shrink_0()
            .children((0..rows.len()).rev().map(|pin| {
                div().flex_1().rounded_full().bg(if pin == shown {
                    tokens.accent
                } else {
                    tokens.muted_foreground
                })
            }));
        Some(
            h_flex()
                .id("pin-bar")
                .h(px(BAR_HEIGHT))
                .px(px(16.))
                .gap(px(10.))
                .flex_shrink_0()
                .border_b_1()
                .border_color(tokens.border)
                .bg(tokens.panel)
                .reachable(tokens)
                .labelled(SharedString::from(described))
                .cursor_pointer()
                .hover(|style| style.bg(tokens.muted))
                .child(segments)
                .child(icon_of(IconName::Pin, tokens.accent))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::NORMAL)
                        .text_size(size::meta())
                        .child(text),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(thread) = &mut this.thread {
                        thread.pin_shown = Some(next.clone());
                    }
                    this.go_to_message(&target, cx);
                }))
                .into_any_element(),
        )
    }
}
