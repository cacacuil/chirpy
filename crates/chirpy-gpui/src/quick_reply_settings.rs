//! Number settings' quick replies: the list the phone syncs, a row to add
//! one or edit one, and Delete. A change is made on the phone through the
//! worker (`Command::SaveQuickReply`, `DeleteQuickReply`) and the list
//! follows its answer. In a chat, `/` and the shortcut offer them
//! (`suggest.rs`); picking one only writes its text.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement as _, Styled, Subscription, Window,
    div,
};
use gpui_component::input::{Input, InputState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::Command;
use chirpy_core::model::{AccountId, QuickReply};

use crate::number_settings::limited_input;
use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// WhatsApp Business's limits on a shortcut and a reply, in characters.
const SHORTCUT_LIMIT: usize = 25;
const MESSAGE_LIMIT: usize = 4096;

/// The row that adds a reply, or edits the one named by `editing`.
pub(crate) struct QuickReplyForm {
    account: AccountId,
    editing: Option<String>,
    shortcut: Entity<InputState>,
    message: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

/// A small icon button, as the label rows have.
fn icon_button(
    id: SharedString,
    icon: IconName,
    label: SharedString,
    tokens: &Tokens,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .p(px(4.))
        .rounded(size::radius())
        .reachable(tokens)
        .labelled(label)
        .cursor_pointer()
        .hover(|style| style.bg(tokens.muted))
        .child(icon_of(icon, tokens.muted_foreground))
}

impl Shell {
    /// Makes the form for the number Settings shows.
    pub(crate) fn prepare_quick_replies(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self.settings_number() else {
            self.quick_reply_form = None;
            return;
        };
        if self
            .quick_reply_form
            .as_ref()
            .is_some_and(|form| form.account == account)
        {
            return;
        }
        let (shortcut, by_shortcut) = limited_input(
            String::new(),
            SHORTCUT_LIMIT,
            Some(translated(self.locale, "Shortcut")),
            |this, cx| this.save_quick_reply(cx),
            window,
            cx,
        );
        let (message, by_message) = limited_input(
            String::new(),
            MESSAGE_LIMIT,
            Some(translated(self.locale, "Reply")),
            |this, cx| this.save_quick_reply(cx),
            window,
            cx,
        );
        self.quick_reply_form = Some(QuickReplyForm {
            account,
            editing: None,
            shortcut,
            message,
            _subscriptions: vec![by_shortcut, by_message],
        });
    }

    fn quick_replies_of(&self, account: &AccountId) -> Vec<QuickReply> {
        self.manager
            .store()
            .account(account)
            .map(|state| state.quick_replies.clone())
            .unwrap_or_default()
    }

    /// Sends the reply the form holds; the form empties on the next visit.
    fn save_quick_reply(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.quick_reply_form else {
            return;
        };
        let shortcut = QuickReply::clean_shortcut(&form.shortcut.read(cx).value());
        let message = form.message.read(cx).value().trim().to_owned();
        if shortcut.is_empty() || message.is_empty() {
            return;
        }
        let taken = self.quick_replies_of(&form.account).iter().any(|reply| {
            Some(&reply.id) != form.editing.as_ref()
                && reply.shortcut.eq_ignore_ascii_case(&shortcut)
        });
        if taken {
            self.toast(
                translated(self.locale, "Another quick reply has that shortcut."),
                cx,
            );
            return;
        }
        let account = form.account.clone();
        self.manager.send(
            &account,
            Command::SaveQuickReply {
                id: form.editing.clone(),
                shortcut,
                message,
            },
        );
        self.quick_reply_form = None;
        cx.notify();
    }

    /// Fills the form with a reply, to change it.
    fn edit_quick_reply(
        &mut self,
        reply: &QuickReply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = &mut self.quick_reply_form else {
            return;
        };
        form.editing = Some(reply.id.clone());
        let (shortcut, message) = (reply.shortcut.clone(), reply.message.clone());
        form.shortcut
            .update(cx, |field, cx| field.set_value(shortcut, window, cx));
        form.message
            .update(cx, |field, cx| field.set_value(message, window, cx));
        cx.notify();
    }

    fn delete_quick_reply(&mut self, account: &AccountId, id: String, cx: &mut Context<Self>) {
        self.manager.send(account, Command::DeleteQuickReply { id });
        cx.notify();
    }

    /// The section, for `account`.
    pub(crate) fn quick_replies_section(
        &self,
        account: &AccountId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let replies = self.quick_replies_of(account);
        let form = self
            .quick_reply_form
            .as_ref()
            .filter(|form| &form.account == account);
        let note = |text: SharedString| {
            div()
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .child(text)
        };
        v_flex()
            .gap(px(8.))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(translated(locale, "Quick replies")),
            )
            .child(note(translated(
                locale,
                "Type / and a shortcut in a chat to write the reply, then send it yourself. They sync with your phone.",
            )))
            .when_some(form, |column, form| {
                let editing = form.editing.is_some();
                column.child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .child(div().w(px(140.)).child(Input::new(&form.shortcut)))
                        .child(div().flex_1().min_w_0().child(Input::new(&form.message)))
                        .when(editing, |row| {
                            row.child(
                                button(
                                    "quick-reply-cancel",
                                    translated(locale, "Cancel"),
                                    Look::Plain,
                                    tokens,
                                )
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.quick_reply_form = None;
                                    cx.notify();
                                })),
                            )
                        })
                        .child(
                            button(
                                "quick-reply-save",
                                if editing {
                                    translated(locale, "Save")
                                } else {
                                    translated(locale, "Add")
                                },
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.save_quick_reply(cx)
                            })),
                        ),
                )
            })
            .when(replies.is_empty(), |column| {
                column.child(note(translated(locale, "No quick replies yet.")))
            })
            .children(replies.into_iter().enumerate().map(|(index, reply)| {
                let (edited, deleted) = (reply.clone(), reply.id.clone());
                let account = account.clone();
                h_flex()
                    .id(("quick-reply", index))
                    .gap(px(10.))
                    .items_center()
                    .child(
                        div()
                            .w(px(140.))
                            .flex_shrink_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("/{}", reply.shortcut)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(tokens.muted_foreground)
                            .child(reply.message.lines().next().unwrap_or_default().to_owned()),
                    )
                    .child(
                        icon_button(
                            SharedString::from(format!("quick-reply-edit-{index}")),
                            IconName::Pencil,
                            translated(locale, "Edit"),
                            tokens,
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.edit_quick_reply(&edited, window, cx)
                        })),
                    )
                    .child(
                        icon_button(
                            SharedString::from(format!("quick-reply-delete-{index}")),
                            IconName::Trash,
                            translated(locale, "Delete"),
                            tokens,
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.delete_quick_reply(&account, deleted.clone(), cx)
                        })),
                    )
            }))
            .into_any_element()
    }
}
