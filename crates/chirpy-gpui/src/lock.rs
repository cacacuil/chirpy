//! The app lock: a password that hides the whole window at start, after
//! [`IDLE`] without input, or on Ctrl+L, as WhatsApp Web's screen lock does.
//!
//! It keeps people using this computer out of the chats; it encrypts
//! nothing. Only a salted verifier is stored
//! ([`chirpy_core::app_lock`]), and checking a password runs off the
//! interface thread. While locked the window draws only the lock screen,
//! closes the open chat (so nothing is marked read), and notifications say
//! only that a message arrived. A clicked notification waits for the unlock.

use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, IntoElement,
    ParentElement, StatefulInteractiveElement as _, Styled, Subscription, Window, div,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};

use chirpy_core::app_lock::{MIN_PASSWORD_CHARS, verifier, verifies, wait_after};
use chirpy_core::i18n;
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, translated};

/// How long without input locks the window, WhatsApp Web's default.
pub(crate) const IDLE: Duration = Duration::from_secs(15 * 60);

/// How often the idle time is looked at.
const IDLE_CHECK: Duration = Duration::from_secs(20);

/// The lock screen while the window is locked.
pub(crate) struct Lock {
    field: Entity<InputState>,
    /// The last try was wrong.
    wrong: bool,
    failures: u32,
    retry_at: Option<Instant>,
    checking: bool,
    /// A clicked notification's chat and message, opened once unlocked.
    pub waiting: Option<(ChatKey, String)>,
    /// A chat a second launch named, opened once unlocked.
    pub link: Option<chirpy_core::target::Request>,
    _submit: Subscription,
}

/// The Settings form that sets or removes the password.
pub(crate) struct LockForm {
    first: Entity<InputState>,
    second: Entity<InputState>,
    problem: Option<Problem>,
    _subscriptions: [Subscription; 2],
}

pub(crate) fn password_field(
    placeholder: gpui::SharedString,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .masked(true)
            .placeholder(placeholder)
    })
}

/// Why the Settings form refused a password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    TooShort,
    Differ,
    Wrong,
}

impl Problem {
    fn text(self, locale: i18n::Locale) -> gpui::SharedString {
        match self {
            Self::TooShort => translated(locale, "Use at least 6 characters."),
            Self::Differ => translated(locale, "The passwords differ."),
            Self::Wrong => translated(locale, "Wrong password."),
        }
    }
}

/// Why a new password is refused, if it is.
pub(crate) fn refusal(first: &str, second: &str) -> Option<Problem> {
    if first.chars().count() < MIN_PASSWORD_CHARS {
        Some(Problem::TooShort)
    } else if first != second {
        Some(Problem::Differ)
    } else {
        None
    }
}

impl Shell {
    /// Locks the window when a password is set.
    pub(crate) fn lock_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.prefs.app_lock.is_none() || self.lock.is_some() {
            return;
        }
        self.close_chat(cx);
        self.hide_locked(cx);
        self.forbid_exports();
        self.overlay = None;
        self.palette = None;
        let field = password_field(translated(self.locale, "Password"), window, cx);
        let submit = cx.subscribe_in(&field, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.try_unlock(window, cx);
            }
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        self.lock = Some(Lock {
            field,
            wrong: false,
            failures: 0,
            retry_at: None,
            checking: false,
            waiting: None,
            link: None,
            _submit: submit,
        });
        cx.notify();
    }

    /// Notes input, which keeps the idle lock away.
    pub(crate) fn touched(&mut self) {
        self.last_input = Instant::now();
    }

    /// Locks after [`IDLE`] without input, checked every [`IDLE_CHECK`].
    pub(crate) fn watch_idle(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(IDLE_CHECK).await;
                let alive = this.update_in(cx, |shell, window, cx| {
                    if shell.last_input.elapsed() >= IDLE {
                        shell.lock_now(window, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn try_unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(lock), Some(stored)) = (&mut self.lock, self.prefs.app_lock.clone()) else {
            return;
        };
        if lock.checking || lock.retry_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let password = lock.field.read(cx).value().to_string();
        if password.is_empty() {
            return;
        }
        lock.checking = true;
        cx.notify();
        let check = cx.background_spawn(async move { verifies(&stored, &password) });
        cx.spawn_in(window, async move |this, cx| {
            let matched = check.await;
            this.update_in(cx, |shell, window, cx| shell.unlocked(matched, window, cx))
                .ok();
        })
        .detach();
    }

    fn unlocked(&mut self, matched: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(lock) = &mut self.lock else {
            return;
        };
        lock.checking = false;
        if !matched {
            lock.failures += 1;
            lock.wrong = true;
            let wait = wait_after(lock.failures);
            lock.retry_at = (!wait.is_zero()).then(|| Instant::now() + wait);
            lock.field
                .update(cx, |field, cx| field.set_value("", window, cx));
            if !wait.is_zero() {
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    this.update(cx, |_, cx| cx.notify()).ok();
                })
                .detach();
            }
            cx.notify();
            return;
        }
        let (waiting, link) = match self.lock.take() {
            Some(lock) => (lock.waiting, lock.link),
            None => (None, None),
        };
        self.touched();
        window.focus(&self.focus, cx);
        if let Some((key, message)) = waiting
            && self.store().chat(&key).is_some()
        {
            self.show_chat(key, Some(message), window, cx);
        }
        if let Some(link) = link {
            self.open_link(link, window, cx);
        }
        cx.notify();
    }

    /// The lock screen, drawn instead of everything else.
    pub(crate) fn lock_screen(
        &self,
        lock: &Lock,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let waiting = lock.retry_at.filter(|at| Instant::now() < *at);
        let note = if lock.checking {
            Some(translated(self.locale, "Checking…").to_string())
        } else if let Some(at) = waiting {
            let seconds = at
                .saturating_duration_since(Instant::now())
                .as_secs()
                .max(1);
            Some(i18n::fill(
                &translated(self.locale, "Wrong password. Try again in {seconds} s."),
                &[("seconds", &seconds.to_string())],
            ))
        } else if lock.wrong {
            Some(translated(self.locale, "Wrong password.").to_string())
        } else {
            None
        };
        let note_color = if lock.checking {
            tokens.muted_foreground
        } else {
            tokens.warning
        };
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(tokens.background)
            .child(
                v_flex()
                    .w(px(340.))
                    .gap(px(14.))
                    .child(
                        div()
                            .text_size(size::title())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(translated(self.locale, "Chirpy is locked")),
                    )
                    .child(div().text_color(tokens.muted_foreground).child(translated(
                        self.locale,
                        "Enter your password to see your chats.",
                    )))
                    .child(Input::new(&lock.field))
                    .when_some(note, |column, note| {
                        column.child(div().text_size(size::meta()).text_color(note_color).child(note))
                    })
                    .child(
                        h_flex().justify_end().child(
                            button("unlock", translated(self.locale, "Unlock"), Look::Primary, tokens)
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.try_unlock(window, cx)
                                })),
                        ),
                    )
                    .child(div().text_size(size::meta()).text_color(tokens.muted_foreground).child(
                        translated(
                            self.locale,
                            "Forgot it? Unlinking every number from your phone and linking again starts over.",
                        ),
                    )),
            )
            .into_any_element()
    }

    /// Opens the form that sets a password, or asks for it before turning
    /// the lock off.
    pub(crate) fn open_lock_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let turning_off = self.prefs.app_lock.is_some();
        let first = password_field(
            if turning_off {
                translated(self.locale, "Current password")
            } else {
                translated(self.locale, "New password")
            },
            window,
            cx,
        );
        let second = password_field(translated(self.locale, "Repeat the password"), window, cx);
        let submit = |this: &mut Shell,
                      _: &Entity<InputState>,
                      event: &InputEvent,
                      window: &mut Window,
                      cx: &mut Context<Shell>| {
            if let InputEvent::PressEnter { .. } = event {
                this.submit_lock_form(window, cx);
            }
        };
        let subscriptions = [
            cx.subscribe_in(&first, window, submit),
            cx.subscribe_in(&second, window, submit),
        ];
        first.update(cx, |field, cx| field.focus(window, cx));
        self.lock_form = Some(LockForm {
            first,
            second,
            problem: None,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    fn submit_lock_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.lock_form else {
            return;
        };
        let first = form.first.read(cx).value().to_string();
        let second = form.second.read(cx).value().to_string();
        match self.prefs.app_lock.clone() {
            Some(stored) => {
                let check = cx.background_spawn(async move { verifies(&stored, &first) });
                cx.spawn_in(window, async move |this, cx| {
                    let matched = check.await;
                    this.update_in(cx, |shell, window, cx| {
                        if matched {
                            shell.prefs.app_lock = None;
                            shell.lock_form = None;
                            shell.save_prefs();
                            window.focus(&shell.focus, cx);
                        } else if let Some(form) = &mut shell.lock_form {
                            form.problem = Some(Problem::Wrong);
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            None => {
                if let Some(problem) = refusal(&first, &second) {
                    form.problem = Some(problem);
                    cx.notify();
                    return;
                }
                let made = cx.background_spawn(async move { verifier(&first) });
                cx.spawn_in(window, async move |this, cx| {
                    let stored = made.await;
                    this.update_in(cx, |shell, window, cx| {
                        shell.prefs.app_lock = Some(stored);
                        shell.lock_form = None;
                        shell.save_prefs();
                        window.focus(&shell.focus, cx);
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
        }
    }

    /// The app lock's part of Settings.
    pub(crate) fn lock_settings(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let on = self.prefs.app_lock.is_some();
        let summary = if on {
            translated(
                self.locale,
                "On. Chirpy locks at start, after 15 minutes without input, and on Ctrl+L.",
            )
        } else {
            translated(
                self.locale,
                "Off. A password hides your chats from others using this computer.",
            )
        };
        let mut column = v_flex()
            .gap(px(10.))
            .child(div().text_color(tokens.muted_foreground).child(summary));
        match &self.lock_form {
            None => {
                column = column.child(
                    h_flex()
                        .gap(px(8.))
                        .when(on, |row| {
                            row.child(
                                button(
                                    "lock-now",
                                    translated(self.locale, "Lock now"),
                                    Look::Plain,
                                    tokens,
                                )
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, window, cx| this.lock_now(window, cx),
                                )),
                            )
                        })
                        .child(
                            button(
                                "lock-form",
                                if on {
                                    translated(self.locale, "Turn off")
                                } else {
                                    translated(self.locale, "Set a password")
                                },
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(
                                |this, _: &ClickEvent, window, cx| this.open_lock_form(window, cx),
                            )),
                        ),
                );
            }
            Some(form) => {
                column = column
                    .child(Input::new(&form.first))
                    .when(!on, |column| column.child(Input::new(&form.second)))
                    .when_some(form.problem, |column, problem| {
                        column.child(
                            div()
                                .text_size(size::meta())
                                .text_color(tokens.warning)
                                .child(problem.text(self.locale)),
                        )
                    })
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(
                                button(
                                    "lock-cancel",
                                    translated(self.locale, "Cancel"),
                                    Look::Plain,
                                    tokens,
                                )
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, window, cx| {
                                        this.lock_form = None;
                                        window.focus(&this.focus, cx);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                button(
                                    "lock-save",
                                    if on {
                                        translated(self.locale, "Turn off")
                                    } else {
                                        translated(self.locale, "Turn on")
                                    },
                                    Look::Primary,
                                    tokens,
                                )
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, window, cx| {
                                        this.submit_lock_form(window, cx)
                                    },
                                )),
                            ),
                    );
            }
        }
        column.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_password_must_be_long_enough_and_repeated() {
        assert_eq!(refusal("short", "short"), Some(Problem::TooShort));
        assert_eq!(refusal("long enough", "long enougj"), Some(Problem::Differ));
        assert_eq!(refusal("long enough", "long enough"), None);
    }
}
