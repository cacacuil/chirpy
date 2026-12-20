//! Sending a location: the spot the reader pastes, read again and shown
//! before it goes out, so a pair the wrong way round is seen in this dialog
//! and not in someone else's chat.

use gpui::AppContext as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement, StatefulInteractiveElement as _, Styled, Subscription, Window, div,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::Command;
use chirpy_core::geo;
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// The location being written.
pub(crate) struct LocationForm {
    key: ChatKey,
    field: Entity<InputState>,
    _subscription: Subscription,
}

impl Shell {
    /// Opens the location dialog for the chat on screen.
    pub(crate) fn open_location_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.open_key().cloned() else {
            return;
        };
        let hint = translated(self.locale, "Paste a map link or coordinates");
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        field.update(cx, |field, cx| field.focus(window, cx));
        let subscription = cx.subscribe_in(
            &field,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.send_location(window, cx),
                _ => {}
            },
        );
        self.location_form = Some(LocationForm {
            key,
            field,
            _subscription: subscription,
        });
        self.overlay = Some(Overlay::Location);
        cx.notify();
    }

    fn send_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.location_form else {
            return;
        };
        let Some(spot) = geo::spot(form.field.read(cx).value().as_ref()) else {
            return;
        };
        let key = form.key.clone();
        let (sender, quoting) = match self.thread.as_mut().filter(|thread| thread.key == key) {
            Some(thread) => (
                thread.sender.clone(),
                thread.reply.take().map(|reply| reply.id.into()),
            ),
            None => (key.account.clone(), None),
        };
        let command = Command::SendLocation {
            chat: key.chat.clone(),
            latitude: spot.latitude,
            longitude: spot.longitude,
            quoting,
        };
        if !self.manager.send_from(&sender, &key, command) {
            log::warn!("a location was not sent: its number is gone or cannot answer this chat");
        }
        self.location_form = None;
        self.overlay = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The location dialog.
    pub(crate) fn location_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = &self.location_form else {
            return div().into_any_element();
        };
        let written = form.field.read(cx).value().to_string();
        let here = geo::spot(&written);
        let hint = |text: &'static str| {
            div()
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .child(translated(self.locale, text))
        };
        v_flex()
            .gap(px(10.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(icon_of(IconName::MapPin, tokens.accent))
                    .child(
                        div()
                            .text_size(size::title())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(translated(self.locale, "Send location")),
                    ),
            )
            .child(Input::new(&form.field))
            .map(|column| match here {
                Some(here) => column
                    .child(div().text_size(size::meta()).child(here.text()))
                    .child(
                        div()
                            .id("location-map")
                            .reachable(tokens)
                            .cursor_pointer()
                            .text_size(size::meta())
                            .text_color(tokens.accent)
                            .child(translated(self.locale, "Open in a map"))
                            .on_click(move |_: &ClickEvent, _, cx| {
                                cx.open_url(&geo::map_url(here))
                            }),
                    ),
                None if written.trim().is_empty() => column,
                // A short link names its spot only on the server it
                // redirects through, and Chirpy asks no server.
                None if geo::is_short_link(&written) => column.child(hint(
                    "Short links only open online. Paste the full map link or the coordinates.",
                )),
                None => column.child(hint("That is not a location.")),
            })
            .child(
                h_flex().justify_end().child(
                    button(
                        "location-send",
                        translated(self.locale, "Send"),
                        Look::Primary,
                        tokens,
                    )
                    .when(here.is_none(), |send| send.opacity(0.5))
                    .on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| this.send_location(window, cx),
                    )),
                ),
            )
            .into_any_element()
    }
}
