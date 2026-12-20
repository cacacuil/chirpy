//! Locked chats: a chat locked here or on the phone leaves every list,
//! search and count, and shows only in its number's Locked folder, which
//! opens with a code kept on this computer. The code is separate from the
//! phone's and from the app lock, encrypts nothing, and only a salted
//! verifier of it is stored. Leaving the folder, or locking the window,
//! hides the chats again.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement as _, Styled, Subscription, Window,
    div,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};

use chirpy_core::app_lock::{verifier, verifies};
use chirpy_core::i18n::Locale;
use chirpy_core::store::{Folder, Selection};

use crate::lock::{Problem, password_field, refusal};
use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, translated};

/// What the window knows of the Locked folders.
#[derive(Default)]
pub(crate) struct LockedChats {
    /// The code was given since the folder was last left.
    open: bool,
    /// The folder asked for, opened once the code is given.
    pending: Option<Selection>,
    form: Option<CodeForm>,
}

/// The code's fields: one to open the folder, two to set the code.
struct CodeForm {
    code: Entity<InputState>,
    repeat: Option<Entity<InputState>>,
    problem: Option<Problem>,
    checking: bool,
    _submit: Vec<Subscription>,
}

/// Whether `selection` is a Locked folder.
pub(crate) fn is_locked_folder(selection: &Selection) -> bool {
    matches!(
        selection,
        Selection::Account {
            folder: Folder::Locked,
            ..
        }
    )
}

fn problem_text(problem: Problem, locale: Locale) -> SharedString {
    match problem {
        Problem::TooShort => translated(locale, "Use at least 6 characters."),
        Problem::Differ => translated(locale, "The codes differ."),
        Problem::Wrong => translated(locale, "Wrong code."),
    }
}

impl Shell {
    /// Lets `selection` through, or holds it until the code is given.
    /// Leaving the Locked folder hides its chats again. True when the
    /// selection may change now.
    /// Whether `chat` is hidden behind the Locked folder's code just now:
    /// its name reads only "Locked chat".
    pub(crate) fn hides_chat(&self, chat: &chirpy_core::model::Chat) -> bool {
        chat.locked && !self.locked.open
    }

    pub(crate) fn pass_locked(&mut self, selection: &Selection) -> bool {
        if !is_locked_folder(selection) {
            self.locked.open = false;
            return true;
        }
        if self.locked.open {
            return true;
        }
        self.locked.pending = Some(selection.clone());
        self.locked.form = None;
        self.overlay = Some(Overlay::ChatCode);
        false
    }

    /// Hides the Locked folder, as locking the window does.
    pub(crate) fn hide_locked(&mut self, cx: &mut Context<Self>) {
        self.locked.open = false;
        if is_locked_folder(&self.selection) {
            self.select(Selection::Inbox, cx);
        }
    }

    /// Closes a chat that was locked while it was open outside its folder,
    /// here or on the phone, and leaves a Locked folder that has nothing
    /// left in it for its number's chats.
    pub(crate) fn follow_locked(&mut self, cx: &mut Context<Self>) {
        let locked = self
            .open_key()
            .and_then(|key| self.store().chat(key))
            .is_some_and(|chat| chat.locked);
        if locked && !(self.locked.open && is_locked_folder(&self.selection)) {
            self.close_chat(cx);
        }
        if let Selection::Account { id, .. } = &self.selection
            && is_locked_folder(&self.selection)
            && self.store().chats(&self.selection).is_empty()
        {
            let chats = Selection::Account {
                id: id.clone(),
                folder: Folder::Chats,
            };
            self.select(chats, cx);
        }
    }

    /// Makes the code's fields the first time the panel is drawn.
    pub(crate) fn prepare_chat_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay != Some(Overlay::ChatCode) || self.locked.form.is_some() {
            return;
        }
        let setting = self.prefs.chat_lock.is_none();
        let code = password_field(translated(self.locale, "Code"), window, cx);
        let repeat =
            setting.then(|| password_field(translated(self.locale, "Repeat the code"), window, cx));
        let submit = |this: &mut Shell,
                      _: &Entity<InputState>,
                      event: &InputEvent,
                      window: &mut Window,
                      cx: &mut Context<Shell>| {
            if let InputEvent::PressEnter { .. } = event {
                this.submit_chat_code(window, cx);
            }
        };
        let mut subscriptions = vec![cx.subscribe_in(&code, window, submit)];
        if let Some(repeat) = &repeat {
            subscriptions.push(cx.subscribe_in(repeat, window, submit));
        }
        code.update(cx, |field, cx| field.focus(window, cx));
        self.locked.form = Some(CodeForm {
            code,
            repeat,
            problem: None,
            checking: false,
            _submit: subscriptions,
        });
    }

    fn submit_chat_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stored = self.prefs.chat_lock.clone();
        let Some(form) = &mut self.locked.form else {
            return;
        };
        if form.checking {
            return;
        }
        let code = form.code.read(cx).value().to_string();
        let check = match (stored, &form.repeat) {
            (Some(stored), _) => {
                cx.background_spawn(async move { verifies(&stored, &code).then_some(None) })
            }
            (None, Some(repeat)) => {
                let again = repeat.read(cx).value().to_string();
                if let Some(problem) = refusal(&code, &again) {
                    form.problem = Some(problem);
                    cx.notify();
                    return;
                }
                cx.background_spawn(async move { Some(Some(verifier(&code))) })
            }
            (None, None) => return,
        };
        form.checking = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = check.await;
            this.update_in(cx, |shell, window, cx| {
                shell.chat_code_checked(answer, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// `None` for a wrong code; `Some(made)` once it opens, with the
    /// verifier of a code just set.
    fn chat_code_checked(
        &mut self,
        answer: Option<Option<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(made) = answer else {
            if let Some(form) = &mut self.locked.form {
                form.checking = false;
                form.problem = Some(Problem::Wrong);
                form.code
                    .update(cx, |field, cx| field.set_value("", window, cx));
            }
            cx.notify();
            return;
        };
        if let Some(stored) = made {
            self.prefs.chat_lock = Some(stored);
            self.save_prefs();
        }
        self.locked.open = true;
        self.locked.form = None;
        self.overlay = None;
        window.focus(&self.focus, cx);
        if let Some(selection) = self.locked.pending.take() {
            self.select(selection, cx);
        }
        cx.notify();
    }

    /// The code's panel: set it the first time, give it afterwards.
    pub(crate) fn chat_code_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = &self.locked.form else {
            return div().into_any_element();
        };
        let setting = form.repeat.is_some();
        let text = if setting {
            translated(
                self.locale,
                "Set a code to open locked chats on this computer. It is separate from your phone's secret code and from the app lock.",
            )
        } else {
            translated(self.locale, "Enter your code to see locked chats.")
        };
        let note = if form.checking {
            Some((
                translated(self.locale, "Checking…"),
                tokens.muted_foreground,
            ))
        } else {
            form.problem
                .map(|problem| (problem_text(problem, self.locale), tokens.warning))
        };
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(self.locale, "Locked chats")),
            )
            .child(div().text_color(tokens.muted_foreground).child(text))
            .child(Input::new(&form.code))
            .when_some(form.repeat.as_ref(), |column, repeat| {
                column.child(Input::new(repeat))
            })
            .when_some(note, |column, (note, color)| {
                column.child(div().text_size(size::meta()).text_color(color).child(note))
            })
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "chat-code-cancel",
                            translated(self.locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| {
                                this.locked.form = None;
                                this.locked.pending = None;
                                this.overlay = None;
                                window.focus(&this.focus, cx);
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button(
                            "chat-code-open",
                            translated(self.locale, "Open"),
                            Look::Primary,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.submit_chat_code(window, cx),
                        )),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chirpy_core::model::AccountId;

    #[test]
    fn only_a_number_s_locked_folder_needs_the_code() {
        let account = |folder| Selection::Account {
            id: AccountId::first(),
            folder,
        };
        assert!(is_locked_folder(&account(Folder::Locked)));
        assert!(!is_locked_folder(&account(Folder::Chats)));
        assert!(!is_locked_folder(&Selection::Inbox));
    }
}
