//! "Message info" for one of our messages: who has received, read or played
//! it. A direct chat shows the two times its ticks turned; a group follows
//! the message's per-person receipts from the worker while the panel is open
//! (`Command::WatchReceipts`) and stops when it closes.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Hsla, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div,
};
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::{Command, Event};
use chirpy_core::messages::{has_message_info, known_time};
use chirpy_core::model::{AccountId, ChatKind, Delivery, MessageReceipts, Recipient};
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, avatar_with, button, one_line, translated};

impl Shell {
    /// Opens "Message info" for our message `id` in the open chat.
    pub(crate) fn show_message_info(&mut self, id: &str, _: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let Some(message) = thread.messages.iter().find(|message| message.id == id) else {
            return;
        };
        if !has_message_info(message) {
            return;
        }
        let key = thread.key.clone();
        self.message_receipts = None;
        if ChatKind::from_id(&key.chat) == ChatKind::Group {
            self.manager.send_in_chat(
                &key,
                Command::WatchReceipts(Some((key.chat.clone(), id.to_owned()))),
            );
        }
        self.overlay = Some(Overlay::MessageInfo(key, id.to_owned()));
        cx.notify();
    }

    /// Stops following receipts: the panel closed.
    pub(crate) fn stop_watching_receipts(&mut self, key: &ChatKey) {
        self.message_receipts = None;
        if ChatKind::from_id(&key.chat) == ChatKind::Group {
            self.manager.send_in_chat(key, Command::WatchReceipts(None));
        }
    }

    /// Keeps the receipts of the message the panel shows.
    pub(crate) fn follow_message_info(&mut self, account: &AccountId, event: &Event) {
        let (Event::Receipts(receipts), Some(Overlay::MessageInfo(key, id))) =
            (event, &self.overlay)
        else {
            return;
        };
        if &key.account == account && receipts.chat == key.chat && &receipts.message == id {
            self.message_receipts = Some(receipts.clone());
        }
    }

    pub(crate) fn message_info_panel(
        &self,
        key: &ChatKey,
        id: &str,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let message = self
            .thread
            .as_ref()
            .filter(|thread| &thread.key == key)
            .and_then(|thread| thread.messages.iter().find(|message| message.id == id));
        let mut panel = v_flex().gap(px(10.)).child(
            div()
                .text_size(size::title())
                .font_weight(FontWeight::SEMIBOLD)
                .child(translated(locale, "Message info")),
        );
        let Some(message) = message else {
            panel = panel.child(
                div()
                    .text_color(tokens.muted_foreground)
                    .child(translated(locale, "This message is no longer available.")),
            );
            return panel.child(self.close_row(tokens, cx)).into_any_element();
        };
        panel = panel.child(
            div()
                .p(px(10.))
                .rounded(px(8.))
                .bg(tokens.muted)
                .child(one_line(&chirpy_core::text_markup::plain(
                    &message.summary_in(locale),
                    &[],
                ))),
        );
        if ChatKind::from_id(&key.chat) == ChatKind::Group {
            panel = match &self.message_receipts {
                Some(receipts) if receipts.chat == key.chat && receipts.message == id => {
                    panel.child(self.group_receipts(key, receipts, tokens))
                }
                _ => panel.child(
                    div()
                        .text_color(tokens.muted_foreground)
                        .child(translated(locale, "Loading…")),
                ),
            };
        } else {
            // As the ticks: read stays delivered while receipts are off.
            let status = self.shown_delivery(
                &key.account,
                message.status,
                message.from_me,
                ChatKind::Direct,
            );
            let read = matches!(status, Delivery::Read | Delivery::Played);
            let delivered = read || status == Delivery::Delivered;
            let label = if status == Delivery::Played {
                translated(locale, "Played")
            } else {
                translated(locale, "Read")
            };
            let read_color = if read {
                tokens.accent
            } else {
                tokens.muted_foreground
            };
            panel = panel
                .child(self.stage(label, read, message.read_at, read_color, tokens))
                .child(self.stage(
                    translated(locale, "Delivered"),
                    delivered,
                    message.delivered_at,
                    tokens.muted_foreground,
                    tokens,
                ));
        }
        panel.child(self.close_row(tokens, cx)).into_any_element()
    }

    pub(crate) fn close_row(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .justify_end()
            .child(
                button(
                    "message-info-close",
                    translated(self.locale, "Close"),
                    Look::Plain,
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.dismiss(&crate::shell::Dismiss, window, cx)
                })),
            )
            .into_any_element()
    }

    /// One step of a direct chat's delivery and when it was reached.
    fn stage(
        &self,
        label: SharedString,
        reached: bool,
        at: Option<i64>,
        color: Hsla,
        tokens: &Tokens,
    ) -> AnyElement {
        let when = match (reached, known_time(at)) {
            (true, Some(at)) => chirpy_core::util::moment_stamp(self.locale, at),
            (true, None) => translated(self.locale, "Time not recorded").to_string(),
            (false, _) => translated(self.locale, "Not yet").to_string(),
        };
        h_flex()
            .gap(px(10.))
            .items_center()
            .child(div().w(px(24.)).child(crate::bubble::check_marks(color)))
            .child(
                v_flex()
                    .child(div().font_weight(FontWeight::MEDIUM).child(label))
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(when),
                    ),
            )
            .into_any_element()
    }

    /// A group message's audience, by how far each person got.
    fn group_receipts(
        &self,
        key: &ChatKey,
        receipts: &MessageReceipts,
        tokens: &Tokens,
    ) -> AnyElement {
        let locale = self.locale;
        let note = |text: &'static str| {
            div()
                .text_color(tokens.muted_foreground)
                .child(translated(locale, text))
        };
        // Receipts were not kept before this panel existed, and a message
        // sent before then has no saved audience: say so rather than imply
        // that nobody has read it.
        if receipts.recipients.is_empty() {
            return note(
                "No receipts were recorded for this message. Details are available for messages sent from now on.",
            )
            .into_any_element();
        }
        let mut list = v_flex().gap(px(12.));
        if !receipts.audience_known() {
            list = list.child(note(
                "Some receipts for this message were not recorded. Details are complete for messages sent from now on.",
            ));
        }
        let played = receipts.played();
        if !played.is_empty() {
            list = list.child(self.section(
                "Played by",
                tokens.accent,
                &played,
                |recipient| recipient.played_at,
                key,
                tokens,
            ));
        }
        list = list
            .child(self.section(
                "Read by",
                tokens.accent,
                &receipts.read(),
                |recipient| recipient.read_at,
                key,
                tokens,
            ))
            .child(self.section(
                "Delivered to",
                tokens.muted_foreground,
                &receipts.delivered(),
                |recipient| recipient.delivered_at,
                key,
                tokens,
            ));
        let remaining = receipts.remaining();
        if remaining > 0 {
            list = list.child(
                div().text_color(tokens.muted_foreground).child(
                    chirpy_core::i18n::ngettext(
                        locale,
                        "{} remaining",
                        "{} remaining",
                        remaining as u32,
                    )
                    .replace("{}", &remaining.to_string()),
                ),
            );
        }
        list.into_any_element()
    }

    fn section(
        &self,
        title: &'static str,
        color: Hsla,
        recipients: &[&Recipient],
        at: impl Fn(&Recipient) -> Option<i64>,
        key: &ChatKey,
        tokens: &Tokens,
    ) -> AnyElement {
        let locale = self.locale;
        let store = self.manager.store();
        let mut section = v_flex().gap(px(6.)).child(
            h_flex()
                .gap(px(8.))
                .child(crate::bubble::check_marks(color))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(translated(locale, title)),
                ),
        );
        if recipients.is_empty() {
            return section
                .child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(translated(locale, "No one yet")),
                )
                .into_any_element();
        }
        for recipient in recipients {
            let name = store
                .person_name(&key.account, &recipient.id, None)
                .unwrap_or_else(|| translated(locale, "Unknown").to_string());
            let when =
                known_time(at(recipient)).map(|at| chirpy_core::util::moment_stamp(locale, at));
            section = section.child(
                h_flex()
                    .gap(px(10.))
                    .items_center()
                    .child(avatar_with(
                        self.profile_picture(&key.account, &recipient.id, false),
                        &name,
                        ChatKind::Direct,
                        tokens,
                    ))
                    .child(v_flex().child(div().child(name)).children(when.map(|when| {
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(when)
                    }))),
            );
        }
        section.into_any_element()
    }
}
