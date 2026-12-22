//! Starting a chat with a number that is not in the contacts: type the
//! number, pick which linked number the chat starts from (the one on screen
//! unless another is chosen), and the chat opens. Nothing is sent until the
//! person writes; the chat only exists in that number's archive first.
//!
//! A name typed as well saves the person as a contact: WhatsApp is asked
//! whether the number is on it (`NewContact`), the contact is saved, also to
//! the phone's address book, and the chat opens once it answers. A shared
//! contact card's Add contact opens the form filled in.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement as _, Styled, Subscription, Window,
    div,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::{Command, Event};
use chirpy_core::i18n::Locale;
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
    first: Entity<InputState>,
    last: Entity<InputState>,
    /// The linked number the chat starts from.
    from: AccountId,
    /// What was wrong with the last try.
    problem: Option<Problem>,
    /// The contact being saved, while WhatsApp checks the number.
    saving: Option<u64>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Problem {
    /// The text names no phone number.
    NotANumber,
    /// The chat exists and is locked: it opens from its own folder.
    Locked,
    /// WhatsApp's answer when a contact could not be saved.
    Refused(String),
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
        self.open_new_chat(from, "", "", "", window, cx);
    }

    /// Opens the form filled in with a shared contact card's number and
    /// name, to save the person.
    pub(crate) fn start_add_contact(
        &mut self,
        from: AccountId,
        number: &str,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (first, last) = name.trim().split_once(' ').unwrap_or((name.trim(), ""));
        self.open_new_chat(from, number, first, last.trim(), window, cx);
    }

    fn open_new_chat(
        &mut self,
        from: AccountId,
        number: &str,
        first: &str,
        last: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut field = |hint: SharedString, text: &str, cx: &mut Context<Self>| {
            let text = text.to_owned();
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(text)
            })
        };
        let number = field(translated(self.locale, "Phone number"), number, cx);
        let first = field(translated(self.locale, "First name"), first, cx);
        let last = field(translated(self.locale, "Surname"), last, cx);
        let subscriptions = [&number, &first, &last]
            .into_iter()
            .map(|state| {
                cx.subscribe_in(state, window, |this, _, event, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.submit_new_chat(window, cx);
                    }
                })
            })
            .collect();
        number.update(cx, |field, cx| field.focus(window, cx));
        self.palette = None;
        self.new_chat = Some(NewChat {
            number,
            first,
            last,
            from,
            problem: None,
            saving: None,
            _subscriptions: subscriptions,
        });
        self.overlay = Some(Overlay::NewChat);
        cx.notify();
    }

    fn submit_new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.new_chat else {
            return;
        };
        if form.saving.is_some() {
            return;
        }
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
        let (full_name, first_name) = chirpy_core::util::compose_name(
            &form.first.read(cx).value(),
            &form.last.read(cx).value(),
        );
        if let Some(full_name) = full_name {
            self.contact_sequence = self.contact_sequence.wrapping_add(1);
            let request = self.contact_sequence;
            form.saving = Some(request);
            form.problem = None;
            self.manager.send(
                &form.from,
                Command::NewContact {
                    request,
                    phone: typed,
                    full_name: Some(full_name),
                    first_name,
                    to_phone: true,
                },
            );
            cx.notify();
            return;
        }
        self.new_chat = None;
        self.overlay = None;
        self.manager.ensure_chat(&key.account, &key.chat, &name);
        self.show_chat(key, None, window, cx);
    }

    /// WhatsApp's answer to a contact being saved: the chat opens, or the
    /// form says why not.
    pub(crate) fn follow_new_contact(&mut self, account: &AccountId, event: &Event) {
        let Some(form) = &mut self.new_chat else {
            return;
        };
        if &form.from != account {
            return;
        }
        match event {
            Event::ContactReady { request, id, name } if form.saving == Some(*request) => {
                let key = ChatKey::new(account.clone(), id.clone());
                let shown = name.clone().unwrap_or_else(|| {
                    chirpy_core::util::phone(id.split('@').next().unwrap_or_default())
                });
                self.manager.ensure_chat(account, id, &shown);
                self.new_chat = None;
                self.overlay = None;
                self.group_open = Some(key);
            }
            Event::ContactFailed { request, error } if form.saving == Some(*request) => {
                form.saving = None;
                form.problem = Some(Problem::Refused(error.clone()));
            }
            _ => {}
        }
    }

    /// The form: a number, and the linked number to start from.
    pub(crate) fn new_chat_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = &self.new_chat else {
            return div().into_any_element();
        };
        let profiles: Vec<_> = self.manager.roster().shown().collect();
        let note = form.problem.clone().map(|problem| match problem {
            Problem::NotANumber => translated(
                self.locale,
                "That is not a phone number. Include the country code.",
            ),
            Problem::Locked => translated(
                self.locale,
                "That chat is locked. Open it from the Locked folder.",
            ),
            Problem::Refused(error) => refusal(self.locale, &error),
        });
        let saving = form.saving.is_some();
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
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(translated(
                        self.locale,
                        "A name saves them as a contact, also on your phone.",
                    )),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(div().flex_1().child(Input::new(&form.first)))
                    .child(div().flex_1().child(Input::new(&form.last))),
            )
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
                    .child(
                        button(
                            "new-chat-channel",
                            translated(self.locale, "New channel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            let Some(from) = this.new_chat.take().map(|form| form.from) else {
                                return;
                            };
                            this.start_new_channel(crate::channels::Making::Channel, from, window, cx)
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
                            if saving {
                                translated(self.locale, "Checking the number…")
                            } else {
                                translated(self.locale, "Start chat")
                            },
                            Look::Primary,
                            tokens,
                        )
                        .when(saving, |button| button.opacity(0.6))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.submit_new_chat(window, cx)
                        })),
                    ),
            )
            .into_any_element()
    }
}

/// The worker's English reason, in the reader's language where it is one
/// of those it gives.
fn refusal(locale: Locale, error: &str) -> SharedString {
    match error {
        "Enter a valid international phone number" => translated(
            locale,
            "That is not a phone number. Include the country code.",
        ),
        "Not connected to WhatsApp" => translated(locale, "Not connected to WhatsApp"),
        "This number is not on WhatsApp" => translated(locale, "This number is not on WhatsApp"),
        "Could not check the number. Please try again." => {
            translated(locale, "Could not check the number. Please try again.")
        }
        other => other.to_owned().into(),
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

    #[test]
    fn the_worker_s_reasons_read_in_english_and_others_pass_through() {
        let english = Locale::default();
        assert_eq!(
            refusal(english, "This number is not on WhatsApp").as_ref(),
            "This number is not on WhatsApp"
        );
        assert_eq!(refusal(english, "odd failure").as_ref(), "odd failure");
    }
}
