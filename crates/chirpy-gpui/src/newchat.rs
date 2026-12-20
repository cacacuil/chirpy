//! Starting a chat with a number that is not in the contacts: type the
//! number, pick which linked number the chat starts from (the one on screen
//! unless another is chosen), and the chat opens. Nothing is sent until the
//! person writes; the chat only exists in that number's archive first.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement as _, Styled, Subscription, Window,
    div,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};

use chirpy_core::model::AccountId;
use chirpy_core::store::ChatKey;

use crate::inbox::pill;
use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, translated};

/// The New chat form.
pub(crate) struct NewChat {
    number: Entity<InputState>,
    /// The linked number the chat starts from.
    from: AccountId,
    /// What was wrong with the last try.
    problem: Option<Problem>,
    _subscription: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Problem {
    /// The text names no phone number.
    NotANumber,
    /// The chat exists and is locked: it opens from its own folder.
    Locked,
}

/// The chat `typed` names on `from`, and the name it shows until the
/// contact is known; `None` when the text holds no phone number.
fn chat_for(from: &AccountId, typed: &str) -> Option<(ChatKey, String)> {
    let request = chirpy_core::target::parse(typed)?;
    let name = request.display_name();
    Some((ChatKey::new(from.clone(), request.chat), name))
}

impl Shell {
    /// Opens the form, starting from the number on screen.
    pub(crate) fn start_new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self
            .number_on_screen()
            .or_else(|| self.manager.roster().order().into_iter().next())
        else {
            return;
        };
        self.start_new_chat_from(from, window, cx);
    }

    /// Opens the form, starting from `from`.
    pub(crate) fn start_new_chat_from(
        &mut self,
        from: AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let number = cx.new(|cx| {
            InputState::new(window, cx).placeholder(translated(self.locale, "Phone number"))
        });
        let subscription = cx.subscribe_in(&number, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.submit_new_chat(window, cx);
            }
        });
        number.update(cx, |field, cx| field.focus(window, cx));
        self.palette = None;
        self.new_chat = Some(NewChat {
            number,
            from,
            problem: None,
            _subscription: subscription,
        });
        self.overlay = Some(Overlay::NewChat);
        cx.notify();
    }

    fn submit_new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.new_chat else {
            return;
        };
        let typed = form.number.read(cx).value().to_string();
        let Some((key, name)) = chat_for(&form.from, &typed) else {
            form.problem = Some(Problem::NotANumber);
            cx.notify();
            return;
        };
        // A locked chat opens only from its own folder.
        if self
            .manager
            .store()
            .chat(&key)
            .is_some_and(|chat| chat.locked)
        {
            form.problem = Some(Problem::Locked);
            cx.notify();
            return;
        }
        self.new_chat = None;
        self.overlay = None;
        self.manager.ensure_chat(&key.account, &key.chat, &name);
        self.show_chat(key, None, window, cx);
    }

    /// The form: a number, and the linked number to start from.
    pub(crate) fn new_chat_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = &self.new_chat else {
            return div().into_any_element();
        };
        let profiles: Vec<_> = self.manager.roster().shown().collect();
        let note = form.problem.map(|problem| match problem {
            Problem::NotANumber => translated(
                self.locale,
                "That is not a phone number. Include the country code.",
            ),
            Problem::Locked => translated(
                self.locale,
                "That chat is locked. Open it from the Locked folder.",
            ),
        });
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(self.locale, "Chat with a number")),
            )
            .child(
                div().text_color(tokens.muted_foreground).child(translated(
                    self.locale,
                    "Enter a phone number with its country code. The chat starts when you send a message.",
                )),
            )
            .child(Input::new(&form.number))
            .when(profiles.len() > 1, |column| {
                column
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(translated(self.locale, "Start from")),
                    )
                    .child(h_flex().gap(px(4.)).flex_wrap().children(profiles.iter().map(
                        |profile| {
                            let id = profile.id.clone();
                            let active = form.from == id;
                            pill(
                                SharedString::from(format!("new-chat-from-{}", id.as_str())),
                                active,
                                tokens,
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if let Some(form) = &mut this.new_chat {
                                    form.from = id.clone();
                                }
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .size(px(6.))
                                    .rounded_full()
                                    .bg(tokens.tint(profile.tint)),
                            )
                            .child(self.account_name(profile))
                        },
                    )))
            })
            .when_some(note, |column, note| {
                column.child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.warning)
                        .child(note),
                )
            })
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        button(
                            "new-chat-group",
                            translated(self.locale, "New group"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            let Some(from) = this.new_chat.take().map(|form| form.from) else {
                                return;
                            };
                            this.start_new_group(from, window, cx)
                        })),
                    )
                    .child(div().flex_1())
                    .child(
                        button(
                            "new-chat-cancel",
                            translated(self.locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dismiss(&crate::shell::Dismiss, window, cx)
                        })),
                    )
                    .child(
                        button(
                            "new-chat-start",
                            translated(self.locale, "Start chat"),
                            Look::Primary,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.submit_new_chat(window, cx)
                        })),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_in_any_formatting_names_the_chat_on_the_chosen_number() {
        let from = AccountId("2".into());
        let (key, name) = chat_for(&from, " +62 812-3456-7890 ").unwrap();
        assert_eq!(key.account, from);
        assert_eq!(key.chat.as_str(), "6281234567890@s.whatsapp.net");
        assert!(name.contains("812"));
    }

    #[test]
    fn text_without_a_number_names_no_chat() {
        let from = AccountId("1".into());
        assert!(chat_for(&from, "hello").is_none());
        assert!(chat_for(&from, "  ").is_none());
        assert!(chat_for(&from, "123").is_none());
    }
}
