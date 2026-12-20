//! Notification sounds: the one for new messages and the one for mentions in
//! Settings, and a chat's own in its menu.
//!
//! Chirpy plays Pidgin's sounds and a chosen file itself. "System default"
//! leaves the sound to the desktop's notification, which GPUI shows without
//! a say over it, so "None" silences only Chirpy's own.

use std::path::Path;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, WeakEntity, Window, div,
};
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::{Command, Event};
use chirpy_core::i18n::{self, Locale};
use chirpy_core::model::{AccountId, NotificationSound};
use chirpy_core::notification_sound;
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, row_frame, translated};

/// Which of the two sounds in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Message,
    Mention,
}

/// What a sound is called, for the file's own name when it is one.
fn name_of(locale: Locale, sound: &NotificationSound) -> SharedString {
    match sound {
        NotificationSound::Receive => "Pidgin".into(),
        NotificationSound::Alert => translated(locale, "Pidgin alert"),
        NotificationSound::System => translated(locale, "System default"),
        NotificationSound::None => i18n::pgettext(locale, "sound", "None").into_owned().into(),
        NotificationSound::Custom(path) => file_name(locale, path),
    }
}

fn file_name(locale: Locale, path: &Path) -> SharedString {
    path.file_name().map_or_else(
        || translated(locale, "Custom"),
        |name| name.to_string_lossy().into_owned().into(),
    )
}

/// The sounds on offer besides a file of one's own.
const CHOICES: [NotificationSound; 4] = [
    NotificationSound::Receive,
    NotificationSound::Alert,
    NotificationSound::System,
    NotificationSound::None,
];

impl Shell {
    /// The two sounds, each with its choices and a button that plays it.
    pub(crate) fn sound_settings(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .gap(px(10.))
            .child(self.sound_row(Kind::Message, tokens, cx))
            .child(self.sound_row(Kind::Mention, tokens, cx))
            .into_any_element()
    }

    fn sound_row(&self, kind: Kind, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        let current = match kind {
            Kind::Message => &self.prefs.message_sound,
            Kind::Mention => &self.prefs.mention_sound,
        };
        let id = match kind {
            Kind::Message => "message-sound",
            Kind::Mention => "mention-sound",
        };
        let custom = matches!(current, NotificationSound::Custom(_));
        let previewed = current.clone();
        v_flex()
            .gap(px(6.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(match kind {
                                Kind::Message => translated(locale, "Message sound"),
                                Kind::Mention => translated(locale, "Mention sound"),
                            }),
                    )
                    .when(
                        !matches!(current, NotificationSound::System | NotificationSound::None),
                        |row| {
                            row.child(
                                button(
                                    format!("{id}-play"),
                                    translated(locale, "Play"),
                                    Look::Plain,
                                    tokens,
                                )
                                .on_click(
                                    move |_: &ClickEvent, _: &mut Window, _| {
                                        notification_sound::play(previewed.clone())
                                    },
                                ),
                            )
                        },
                    ),
            )
            .when(kind == Kind::Mention, |column| {
                column.child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(translated(
                            locale,
                            "When a group mentions you or replies to you.",
                        )),
                )
            })
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .children(CHOICES.iter().map(|sound| {
                        let chosen = sound.clone();
                        row_frame(
                            SharedString::from(format!("{id}-{sound:?}")),
                            current == sound,
                            tokens,
                        )
                        .border_1()
                        .border_color(tokens.border)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.set_sound(kind, chosen.clone(), cx)
                        }))
                        .child(name_of(locale, sound))
                    }))
                    .when(custom, |row| {
                        row.child(
                            row_frame(SharedString::from(format!("{id}-custom")), true, tokens)
                                .border_1()
                                .border_color(tokens.border)
                                .child(name_of(locale, current)),
                        )
                    })
                    .child(
                        row_frame(SharedString::from(format!("{id}-pick")), false, tokens)
                            .border_1()
                            .border_color(tokens.border)
                            .on_click(
                                cx.listener(move |this, _: &ClickEvent, _, _| {
                                    this.pick_sound(kind)
                                }),
                            )
                            .child(translated(locale, "Choose a file…")),
                    ),
            )
            .into_any_element()
    }

    /// Keeps the choice, which is the window's, not one number's.
    fn set_sound(&mut self, kind: Kind, sound: NotificationSound, cx: &mut Context<Self>) {
        match kind {
            Kind::Message => self.prefs.message_sound = sound,
            Kind::Mention => self.prefs.mention_sound = sound,
        }
        self.save_prefs();
        cx.notify();
    }

    /// Asks the first number's worker for a file; the answer comes back as
    /// `Event::NotificationSoundPicked`.
    fn pick_sound(&self, kind: Kind) {
        if let Some(account) = self.manager.roster().order().first() {
            self.manager.send(
                account,
                Command::PickNotificationSound {
                    mention: kind == Kind::Mention,
                },
            );
        }
    }

    /// Takes a file chosen for one of the sounds, or for a chat.
    pub(crate) fn follow_sounds(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::NotificationSoundPicked { mention, path } => {
                let sound = NotificationSound::Custom(path.clone());
                notification_sound::play(sound.clone());
                let kind = if *mention {
                    Kind::Mention
                } else {
                    Kind::Message
                };
                self.set_sound(kind, sound, cx);
            }
            Event::ChatSoundPicked { chat, path } => {
                let sound = NotificationSound::Custom(path.clone());
                notification_sound::play(sound.clone());
                self.manager.send_in_chat(
                    &ChatKey::new(account.clone(), chat.clone()),
                    Command::SetChatSound {
                        chat: chat.clone(),
                        sound: Some(sound),
                    },
                );
            }
            _ => {}
        }
    }

    /// Plays the sound a notification for `message` makes, as the person
    /// chose it: the chat's own, else the mention's or the message's. With
    /// the text hidden only the message sound plays, so a sound does not
    /// tell who wrote.
    pub(crate) fn play_alert_sound(
        &self,
        key: &ChatKey,
        message: &chirpy_core::model::Message,
        hidden: bool,
    ) {
        let Some(chat) = self.store().chat(key) else {
            return;
        };
        let hidden = hidden || chat.locked;
        let for_us = !hidden && chat.is_group() && {
            let state = self.store().account(&key.account);
            let ours: Vec<&str> = state
                .into_iter()
                .flat_map(|state| [state.me.as_deref(), state.me_lid.as_deref()])
                .flatten()
                .collect();
            chirpy_core::mentions::addresses_us(message, &ours)
        };
        let sound = notification_sound::choose(
            &self.prefs.message_sound,
            &self.prefs.mention_sound,
            true,
            (!hidden).then(|| chat.notification_sound.clone()).flatten(),
            chat.is_group(),
            for_us,
        );
        notification_sound::play(sound);
    }
}

/// The "Notification sound" submenu of a chat: the sound that overrides
/// Settings for this chat, the current one checked.
pub(crate) fn sound_items(
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
    shell: &WeakEntity<Shell>,
    key: &ChatKey,
    current: Option<NotificationSound>,
    locale: Locale,
) -> PopupMenu {
    let (shell, key) = (shell.clone(), key.clone());
    menu.submenu(
        translated(locale, "Notification sound"),
        window,
        cx,
        move |sub, _, _| {
            let set = {
                let (shell, key) = (shell.clone(), key.clone());
                move |sound: Option<NotificationSound>| {
                    let (shell, key) = (shell.clone(), key.clone());
                    move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                        if let Some(sound) = sound.clone() {
                            notification_sound::play(sound);
                        }
                        let (chat, sound) = (key.chat.clone(), sound.clone());
                        let _ = shell.update(cx, |shell, cx| {
                            shell
                                .manager
                                .send_in_chat(&key, Command::SetChatSound { chat, sound });
                            cx.notify();
                        });
                    }
                }
            };
            let choices = [
                (None, translated(locale, "Default")),
                (
                    Some(NotificationSound::Receive),
                    SharedString::from("Pidgin"),
                ),
                (
                    Some(NotificationSound::Alert),
                    translated(locale, "Pidgin alert"),
                ),
                (
                    Some(NotificationSound::System),
                    translated(locale, "System sound"),
                ),
                (
                    Some(NotificationSound::None),
                    translated(locale, "No sound"),
                ),
            ];
            let sub = choices.into_iter().fold(sub, |sub, (sound, label)| {
                sub.item(
                    PopupMenuItem::new(label)
                        .checked(current == sound)
                        .on_click(set(sound)),
                )
            });
            let sub = match &current {
                Some(NotificationSound::Custom(path)) => sub.item(
                    PopupMenuItem::new(file_name(locale, path))
                        .checked(true)
                        .on_click(set(current.clone())),
                ),
                _ => sub,
            };
            let (shell, key) = (shell.clone(), key.clone());
            sub.item(
                PopupMenuItem::new(translated(locale, "Choose a file…")).on_click(
                    move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                        let _ = shell.update(cx, |shell, _| {
                            shell
                                .manager
                                .send_in_chat(&key, Command::PickChatSound(key.chat.clone()));
                        });
                    },
                ),
            )
        },
    )
}
