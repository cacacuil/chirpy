//! Settings that belong to one linked number: its WhatsApp profile (name,
//! About, picture), and the sections other rows add (privacy, blocked
//! people, labels, quick replies, sounds). A row of buttons picks the number when several
//! are linked; what is shown always comes from the chosen number alone.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription,
    Window, div,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::Command;
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, ChatKind};

use crate::scale::px;
use crate::settings::heading;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, avatar_with, button, icon_of, translated};

/// WhatsApp's limits on a profile name and an About text, in characters.
const NAME_LIMIT: usize = 25;
const ABOUT_LIMIT: usize = 139;

/// The name and About text being edited.
pub struct ProfileEdit {
    account: AccountId,
    name: Entity<InputState>,
    about: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

/// A one-line field that takes no more than `limit` characters (WhatsApp's
/// limit: it ignores the rest) and calls `on_enter` on Enter.
pub(crate) fn limited_input(
    text: String,
    limit: usize,
    placeholder: Option<SharedString>,
    on_enter: impl Fn(&mut Shell, &mut Context<Shell>) + 'static,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> (Entity<InputState>, Subscription) {
    let input = cx.new(|cx| {
        let state = InputState::new(window, cx).default_value(text);
        match placeholder {
            Some(placeholder) => state.placeholder(placeholder),
            None => state,
        }
    });
    let subscription = cx.subscribe_in(
        &input,
        window,
        move |this, state, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let value = state.read(cx).value();
                if value.chars().count() > limit {
                    let cut: String = value.chars().take(limit).collect();
                    state.update(cx, |field, cx| field.set_value(cut, window, cx));
                }
            }
            InputEvent::PressEnter { .. } => on_enter(this, cx),
            _ => {}
        },
    );
    (input, subscription)
}

/// What `name` and `about` become, when they differ from what is now: the
/// name only when it is not empty. `None` when nothing changed.
pub(crate) fn profile_change(
    now_name: Option<&str>,
    now_about: Option<&str>,
    name: &str,
    about: &str,
) -> Option<Command> {
    let (name, about) = (name.trim(), about.trim());
    let name = (!name.is_empty() && now_name != Some(name)).then(|| name.to_owned());
    let about = (now_about.unwrap_or_default() != about).then(|| about.to_owned());
    (name.is_some() || about.is_some()).then_some(Command::SetProfile { name, about })
}

impl Shell {
    /// The linked number the settings below "Number settings" are for: the
    /// one picked while it is still linked, else the first linked one.
    pub(crate) fn settings_number(&self) -> Option<AccountId> {
        let store = self.manager.store();
        let linked = |id: &AccountId| store.account(id).is_some_and(|state| state.me.is_some());
        self.settings_number
            .clone()
            .filter(linked)
            .or_else(|| self.manager.roster().order().into_iter().find(linked))
    }

    /// The section of settings for one number, or nothing while none is linked.
    pub(crate) fn number_settings(
        &self,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let account = self.settings_number()?;
        let store = self.manager.store();
        let linked: Vec<_> = self
            .manager
            .roster()
            .accounts
            .iter()
            .filter(|profile| {
                store
                    .account(&profile.id)
                    .is_some_and(|state| state.me.is_some())
            })
            .collect();
        Some(
            v_flex()
                .gap(px(12.))
                .child(
                    div()
                        .pt(px(8.))
                        .child(heading(translated(self.locale, "Number settings"), tokens)),
                )
                .when(linked.len() > 1, |column| {
                    column.child(h_flex().gap(px(6.)).flex_wrap().children(linked.iter().map(
                        |profile| {
                            let id = profile.id.clone();
                            button(
                                SharedString::from(format!("settings-for-{}", id.as_str())),
                                self.account_name(profile).into(),
                                if id == account {
                                    Look::Primary
                                } else {
                                    Look::Plain
                                },
                                tokens,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    this.settings_number = Some(id.clone());
                                    this.profile_edit = None;
                                    cx.notify();
                                },
                            ))
                        },
                    )))
                })
                .child(self.profile_section(&account, tokens, cx))
                .child(self.wallpaper_image_section(&account, tokens, cx))
                .child(self.privacy_section(&account, tokens, cx))
                .child(self.blocked_section(&account, tokens, cx))
                .child(self.labels_section(&account, tokens, cx))
                .child(self.quick_replies_section(&account, tokens, cx))
                .into_any_element(),
        )
    }

    /// Our name, About and picture on `account`, with their editor.
    fn profile_section(
        &self,
        account: &AccountId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(state) = self.manager.store().account(account) else {
            return div().into_any_element();
        };
        let me = state.me.clone().unwrap_or_default();
        let phone = chirpy_core::model::phone_of(&me)
            .map(chirpy_core::util::phone)
            .unwrap_or_else(|| me.clone());
        let name = state.name.clone().unwrap_or_default();
        let shown = if name.is_empty() {
            translated(self.locale, "Linked device").to_string()
        } else {
            name.clone()
        };
        let picture = self
            .profile_picture(account, &me, true)
            .or_else(|| self.profile_picture(account, &me, false));
        let change = translated(self.locale, "Change profile picture");
        let picking = account.clone();
        let face = div()
            .id(SharedString::from(format!(
                "profile-picture-{}",
                account.as_str()
            )))
            .rounded_full()
            .reachable(tokens)
            .labelled(change)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, _| {
                this.manager.send(&picking, Command::PickProfilePicture);
            }))
            .child(avatar_with(picture, &shown, ChatKind::Direct, tokens));
        let editing = self
            .profile_edit
            .as_ref()
            .filter(|edit| &edit.account == account);
        let details = match editing {
            Some(edit) => {
                let (save, cancel) = (account.clone(), account.clone());
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(translated(self.locale, "Your name")),
                    )
                    .child(Input::new(&edit.name))
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(i18n::pgettext(self.locale, "profile", "About").into_owned()),
                    )
                    .child(Input::new(&edit.about))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(
                                button(
                                    SharedString::from(format!("profile-save-{}", save.as_str())),
                                    translated(self.locale, "Save"),
                                    Look::Primary,
                                    tokens,
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        this.save_profile_edit(&save, cx)
                                    },
                                )),
                            )
                            .child(
                                button(
                                    SharedString::from(format!(
                                        "profile-cancel-{}",
                                        cancel.as_str()
                                    )),
                                    translated(self.locale, "Cancel"),
                                    Look::Plain,
                                    tokens,
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        this.profile_edit = None;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .into_any_element()
            }
            None => {
                let editing = account.clone();
                let pencil = translated(self.locale, "Edit your name and About");
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(shown.clone()),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!(
                                        "profile-edit-{}",
                                        editing.as_str()
                                    )))
                                    .p(px(4.))
                                    .rounded(size::radius())
                                    .reachable(tokens)
                                    .labelled(pencil)
                                    .cursor_pointer()
                                    .hover(|style| style.bg(tokens.muted))
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.start_profile_edit(&editing, window, cx)
                                        },
                                    ))
                                    .child(icon_of(IconName::Pencil, tokens.muted_foreground)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(phone),
                    )
                    .when_some(state.about.clone(), |column, about| {
                        column.child(
                            div()
                                .text_size(size::meta())
                                .text_color(tokens.muted_foreground)
                                .child(about),
                        )
                    })
                    .into_any_element()
            }
        };
        h_flex()
            .gap(px(12.))
            .items_start()
            .child(face)
            .child(details)
            .into_any_element()
    }

    /// Opens the name and About fields for `account`.
    fn start_profile_edit(
        &mut self,
        account: &AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.manager.store().account(account) else {
            return;
        };
        let (name, about) = (
            state.name.clone().unwrap_or_default(),
            state.about.clone().unwrap_or_default(),
        );
        let save = |this: &mut Self, cx: &mut Context<Self>| {
            if let Some(account) = this.profile_edit.as_ref().map(|edit| edit.account.clone()) {
                this.save_profile_edit(&account, cx);
            }
        };
        let (name_input, first) = limited_input(name, NAME_LIMIT, None, save, window, cx);
        let (about_input, second) = limited_input(about, ABOUT_LIMIT, None, save, window, cx);
        name_input.update(cx, |field, cx| field.focus(window, cx));
        self.profile_edit = Some(ProfileEdit {
            account: account.clone(),
            name: name_input,
            about: about_input,
            _subscriptions: vec![first, second],
        });
        cx.notify();
    }

    /// Sends what the fields hold when it differs from the profile now.
    fn save_profile_edit(&mut self, account: &AccountId, cx: &mut Context<Self>) {
        let Some(edit) = self.profile_edit.take() else {
            return;
        };
        let state = self.manager.store().account(account);
        let change = profile_change(
            state.and_then(|state| state.name.as_deref()),
            state.and_then(|state| state.about.as_deref()),
            &edit.name.read(cx).value(),
            &edit.about.read(cx).value(),
        );
        if let Some(command) = change {
            self.manager.send(account, command);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed_is_sent_and_a_name_is_never_emptied() {
        let none = |name, about| profile_change(Some("Alex"), Some("Busy"), name, about);
        assert!(none(" Alex ", "Busy").is_none());
        assert!(none("", "Busy").is_none());
        let Some(Command::SetProfile { name, about }) = none("Alexa", "Busy") else {
            panic!("a new name is sent");
        };
        assert_eq!((name.as_deref(), about), (Some("Alexa"), None));
        let Some(Command::SetProfile { name, about }) = none("Alex", "") else {
            panic!("a cleared About is sent");
        };
        assert_eq!((name, about.as_deref()), (None, Some("")));
    }
}
