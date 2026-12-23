//! Managing one chat from its menu: clearing it, deleting it, exporting it.
//!
//! Clearing and deleting ask first, and neither touches this computer until
//! the phone has agreed (the worker answers with `Event::ChatCleared` or
//! `Event::ChatRemoved`), so a phone that is away leaves the chat alone.
//! Exporting writes the chat's archive to a file the person picks by hand;
//! it is a copy for the person to keep, not a way to hand chats to another
//! program. The chat's own number does all of it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, WeakEntity, div,
};
use gpui_component::Disableable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_component::switch::Switch;
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::archive::chat_export::Counts;
use chirpy_core::backend::{Command, Event};
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, Chat, ChatKind};
use chirpy_core::store::ChatKey;

use crate::blocked::BlockItem;
use crate::group_info::Leave;
use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, translated};

/// What a confirmation is about to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Danger {
    /// Every message goes; the chat stays.
    Clear,
    /// The chat goes with its messages.
    Delete,
}

/// The Export chat dialog.
pub(crate) struct Export {
    pub(crate) key: ChatKey,
    /// Whether downloaded attachments go into a ZIP with the text.
    include_media: bool,
    /// The running export: the request it was made under, and how far it is.
    running: Option<(u64, Counts)>,
}

impl Shell {
    /// Asks before clearing or deleting `key`.
    pub(crate) fn confirm_chat(&mut self, key: ChatKey, danger: Danger, cx: &mut Context<Self>) {
        self.overlay = Some(Overlay::ConfirmChat(key, danger));
        cx.notify();
    }

    /// Sends what the confirmation asked for to the chat's number.
    fn run_danger(&mut self, key: &ChatKey, danger: Danger, cx: &mut Context<Self>) {
        let command = match danger {
            Danger::Clear => Command::ClearChat(key.chat.clone()),
            Danger::Delete => Command::DeleteChat(key.chat.clone()),
        };
        self.manager.send_in_chat(key, command);
        self.overlay = None;
        cx.notify();
    }

    /// The confirmation, in the words the egui window uses.
    pub(crate) fn confirm_panel(
        &self,
        key: &ChatKey,
        danger: Danger,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self
            .manager
            .store()
            .chat(key)
            .map(|chat| chat.name.clone())
            .unwrap_or_else(|| translated(self.locale, "this chat").to_string());
        let (title, body, go) = match danger {
            Danger::Clear => (
                translated(self.locale, "Clear chat?"),
                translated(
                    self.locale,
                    "This clears every message in your chat with {name}, including downloaded media, on this computer and on your phone. The chat itself stays. It cannot be undone.",
                ),
                translated(self.locale, "Clear chat"),
            ),
            Danger::Delete => (
                translated(self.locale, "Delete chat?"),
                translated(
                    self.locale,
                    "This deletes your chat with {name}, including all messages, on this computer and on your phone. It cannot be undone.",
                ),
                translated(self.locale, "Delete"),
            ),
        };
        let body = i18n::fill(&body, &[("name", &name)]);
        let key = key.clone();
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(div().text_color(tokens.muted_foreground).child(body))
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "chat-confirm-cancel",
                            translated(self.locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| {
                                this.dismiss(&crate::shell::Dismiss, window, cx)
                            },
                        )),
                    )
                    .child(
                        button("chat-confirm-go", go, Look::Danger, tokens).on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| this.run_danger(&key, danger, cx),
                        )),
                    ),
            )
            .into_any_element()
    }

    /// Opens the export dialog for `key`.
    pub(crate) fn start_export(&mut self, key: ChatKey, cx: &mut Context<Self>) {
        // Another chat's export may still be running; its dialog shows it.
        if let Some(export) = &self.export
            && export.running.is_some()
        {
            self.overlay = Some(Overlay::Export(export.key.clone()));
            cx.notify();
            return;
        }
        self.export = Some(Export {
            key: key.clone(),
            include_media: false,
            running: None,
        });
        self.overlay = Some(Overlay::Export(key));
        cx.notify();
    }

    /// Asks the worker to export; it opens the save dialog itself.
    fn begin_export(&mut self, cx: &mut Context<Self>) {
        let Some(export) = &mut self.export else {
            return;
        };
        if export.running.is_some() {
            return;
        }
        self.export_sequence = self.export_sequence.wrapping_add(1);
        let request = self.export_sequence;
        export.running = Some((request, Counts::default()));
        let key = export.key.clone();
        let include_media = export.include_media;
        // Exports are only allowed while the window is unlocked; locking
        // takes the permission back.
        self.manager
            .send_in_chat(&key, Command::SetChatExportAllowed(true));
        self.manager.send_in_chat(
            &key,
            Command::ExportChat {
                request,
                chat: key.chat.clone(),
                include_media,
            },
        );
        cx.notify();
    }

    /// Stops a running export and closes the dialog.
    pub(crate) fn cancel_export(&mut self, cx: &mut Context<Self>) {
        if let Some(export) = &self.export
            && export.running.is_some()
        {
            let key = export.key.clone();
            self.manager.send_in_chat(&key, Command::CancelChatExport);
        }
        self.overlay = None;
        cx.notify();
    }

    /// Takes the export away from every number while the window is locked.
    pub(crate) fn forbid_exports(&self) {
        for account in self.manager.roster().order() {
            self.manager
                .send(&account, Command::SetChatExportAllowed(false));
        }
    }

    pub(crate) fn export_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(export) = &self.export else {
            return div().into_any_element();
        };
        let name = self
            .manager
            .store()
            .chat(&export.key)
            .map(|chat| chat.name.clone())
            .unwrap_or_default();
        let running = export.running;
        let muted = tokens.muted_foreground;
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(self.locale, "Export chat")),
            )
            .child(div().font_weight(FontWeight::MEDIUM).child(name))
            .child(div().text_color(muted).child(translated(
                self.locale,
                "Save all messages stored on this computer. Missing history and attachments will not be downloaded.",
            )))
            .child(div().text_color(muted).child(translated(
                self.locale,
                "Exported files are not encrypted. Locked chats cannot be exported.",
            )))
            .child(
                Switch::new("export-media")
                    .checked(export.include_media)
                    .disabled(running.is_some())
                    .label(translated(
                        self.locale,
                        "Include downloaded attachments (ZIP)",
                    ))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        if let Some(export) = &mut this.export {
                            export.include_media = *checked;
                        }
                        cx.notify();
                    })),
            )
            .when_some(running, |column, (_, counts)| {
                column
                    .child(translated(self.locale, "Exporting…"))
                    .child(div().text_size(size::meta()).text_color(muted).child(i18n::fill(
                        &translated(
                            self.locale,
                            "{messages} messages, {files} attachments; {missing} unavailable",
                        ),
                        &[
                            ("messages", &counts.messages.to_string()),
                            ("files", &counts.files.to_string()),
                            ("missing", &counts.missing.to_string()),
                        ],
                    )))
            })
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "export-cancel",
                            translated(self.locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_export(cx))),
                    )
                    .when(running.is_none(), |row| {
                        row.child(
                            button(
                                "export-go",
                                translated(self.locale, "Export…"),
                                Look::Primary,
                                tokens,
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.begin_export(cx)
                            })),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The ⋯ in the conversation's header: what can be done with the chat.
    pub(crate) fn chat_menu_button(
        &self,
        key: &ChatKey,
        chat: &Chat,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shell = cx.entity().downgrade();
        let key = key.clone();
        let locale = self.locale;
        let locked = chat.locked;
        let leave = self.leave_kind(&key, chat);
        let block = self.block_item(&key);
        let sound = chat.notification_sound.clone();
        let favorite = (!chat.is_channel()).then_some(chat.favorite);
        // A channel or a chat we left has no timer to set, and a group's
        // belongs to those who may edit its info.
        let eligible = chat.kind != ChatKind::Broadcast && !chat.left;
        let timer = eligible.then(|| Timer {
            current: chat.ephemeral_expiration,
            changeable: (!chat.is_group() || chat.can_edit_info())
                && !self.timer_saving.contains(&key),
        });
        Button::new("chat-menu")
            .ghost()
            .icon(IconName::Ellipsis)
            .tooltip(translated(locale, "Chat menu"))
            .accessibility_label(translated(locale, "Chat menu"))
            // The header's own click opens the info panel.
            .on_click(|_, _, cx| cx.stop_propagation())
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, window, cx| {
                let close = shell.clone();
                let menu = menu
                    .item(
                        PopupMenuItem::new(translated(locale, "Close chat")).on_click(
                            move |_: &ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
                                let _ = close.update(cx, |shell, cx| {
                                    shell.close_chat(cx);
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .separator();
                let menu = match timer {
                    Some(timer) => {
                        timer_items(menu, window, cx, &shell, &key, timer, locale).separator()
                    }
                    None => menu,
                };
                let menu = favorite_item(menu, &shell, &key, favorite, locale);
                let menu = crate::sounds::sound_items(
                    menu,
                    window,
                    cx,
                    &shell,
                    &key,
                    sound.clone(),
                    locale,
                );
                admin_items(menu, &shell, &key, locked, leave, block, locale)
            })
            .into_any_element()
    }

    /// Takes what an event says about clearing, deleting and exporting.
    pub(crate) fn follow_chat_admin(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::ChatRemoved { chat } => {
                let key = ChatKey::new(account.clone(), chat.clone());
                if self.open_key() == Some(&key) {
                    self.close_chat(cx);
                }
                self.drafts.remove(&key);
                self.typing.remove(&key);
                self.settle_confirmation(&key);
            }
            Event::ChatCleared { chat, through } => {
                let key = ChatKey::new(account.clone(), chat.clone());
                self.drafts.remove(&key);
                self.settle_confirmation(&key);
                self.clear_thread(&key, *through);
            }
            Event::ChatExportProgress { request, counts } => {
                if let Some(Export {
                    running: Some((pending, shown)),
                    ..
                }) = &mut self.export
                    && pending == request
                {
                    *shown = *counts;
                }
            }
            Event::ChatExportFinished { request, result } => {
                let ours = matches!(
                    &self.export,
                    Some(Export { running: Some((pending, _)), .. }) if pending == request
                );
                if !ours {
                    return;
                }
                if let Some(Export { key, .. }) = self.export.take()
                    && self.overlay == Some(Overlay::Export(key))
                {
                    self.overlay = None;
                }
                match result {
                    Ok(Some((path, counts))) => self.toast(
                        i18n::fill(
                            &translated(
                                self.locale,
                                "Saved {path}. Messages: {messages}; attachments: {files}; unavailable: {missing}.",
                            ),
                            &[
                                ("path", &path.display().to_string()),
                                ("messages", &counts.messages.to_string()),
                                ("files", &counts.files.to_string()),
                                ("missing", &counts.missing.to_string()),
                            ],
                        ),
                        cx,
                    ),
                    Ok(None) => {}
                    Err(error) => self.toast(error.clone(), cx),
                }
            }
            Event::TimerSaving { chat, saving } => {
                let key = ChatKey::new(account.clone(), chat.clone());
                if *saving {
                    self.timer_saving.insert(key);
                } else {
                    self.timer_saving.remove(&key);
                }
            }
            Event::Error(message) | Event::Info(message) => self.toast(message.clone(), cx),
            _ => {}
        }
        cx.notify();
    }

    /// Closes a confirmation about `key`, which just changed.
    fn settle_confirmation(&mut self, key: &ChatKey) {
        if matches!(&self.overlay, Some(Overlay::ConfirmChat(shown, _)) if shown == key) {
            self.overlay = None;
        }
    }
}

/// A chat's disappearing-message timer, as its menu offers it.
#[derive(Clone, Copy)]
struct Timer {
    /// The timer WhatsApp last reported: `None` when nobody has said.
    current: Option<u32>,
    /// Whether the person may change it now.
    changeable: bool,
}

/// The durations WhatsApp offers, in seconds; `0` turns the timer off.
const TIMER_CHOICES: [u32; 4] = [0, 86_400, 604_800, 7_776_000];

/// The "Disappearing messages" submenu: each duration, the current one
/// checked. Changing it asks WhatsApp; the chat keeps its timer until the
/// answer.
fn timer_items(
    menu: PopupMenu,
    window: &mut gpui::Window,
    cx: &mut Context<PopupMenu>,
    shell: &WeakEntity<Shell>,
    key: &ChatKey,
    timer: Timer,
    locale: chirpy_core::i18n::Locale,
) -> PopupMenu {
    let label = chirpy_core::util::disappearing_line(locale, timer.current)
        .unwrap_or_else(|| translated(locale, "Disappearing messages").to_string());
    let (shell, key) = (shell.clone(), key.clone());
    menu.submenu(label, window, cx, move |sub, _, _| {
        TIMER_CHOICES.iter().fold(sub, |sub, seconds| {
            let seconds = *seconds;
            let (shell, key) = (shell.clone(), key.clone());
            sub.item(
                PopupMenuItem::new(chirpy_core::util::disappearing_value(locale, seconds))
                    .checked(timer.current == Some(seconds))
                    .disabled(!timer.changeable)
                    .on_click(
                        move |_: &ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
                            let _ = shell.update(cx, |shell, cx| {
                                shell.manager.send_in_chat(
                                    &key,
                                    Command::SetDisappearingTimer {
                                        chat: key.chat.clone(),
                                        seconds,
                                    },
                                );
                                cx.notify();
                            });
                        },
                    ),
            )
        })
    })
}

/// The menu entry that adds a chat to the favorites or takes it out, which
/// the phone keeps in sync. `favorite` is `None` for a channel: channels are
/// never favorites.
pub(crate) fn favorite_item(
    menu: PopupMenu,
    shell: &WeakEntity<Shell>,
    key: &ChatKey,
    favorite: Option<bool>,
    locale: chirpy_core::i18n::Locale,
) -> PopupMenu {
    let Some(favorite) = favorite else {
        return menu;
    };
    let (shell, key) = (shell.clone(), key.clone());
    menu.item(
        PopupMenuItem::new(if favorite {
            translated(locale, "Remove from favorites")
        } else {
            translated(locale, "Add to favorites")
        })
        .on_click(
            move |_: &ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |shell, cx| {
                    shell
                        .manager
                        .send_in_chat(&key, Command::SetFavorite(key.chat.clone(), !favorite));
                    cx.notify();
                });
            },
        ),
    )
}

/// A chat's menu entries for clearing, deleting and exporting it, as the
/// chat row's menu and the conversation's both end.
pub(crate) fn admin_items(
    menu: PopupMenu,
    shell: &WeakEntity<Shell>,
    key: &ChatKey,
    locked: bool,
    leave: Option<Leave>,
    block: Option<BlockItem>,
    locale: chirpy_core::i18n::Locale,
) -> PopupMenu {
    let act = |run: fn(&mut Shell, ChatKey, &mut Context<Shell>)| {
        let shell = shell.clone();
        let key = key.clone();
        move |_: &ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
            let _ = shell.update(cx, |shell, cx| run(shell, key.clone(), cx));
        }
    };
    menu
        // A locked chat's archive stays sealed, so neither lists its media.
        .item(
            PopupMenuItem::new(translated(locale, "Media"))
                .disabled(locked)
                .on_click(act(Shell::show_shared_media)),
        )
        // A locked chat cannot be exported: its archive stays sealed.
        .item(
            PopupMenuItem::new(translated(locale, "Export chat…"))
                .disabled(locked)
                .on_click(act(Shell::start_export)),
        )
        .item(
            PopupMenuItem::new(translated(locale, "Clear chat…")).on_click(act(
                |shell, key, cx| shell.confirm_chat(key, Danger::Clear, cx),
            )),
        )
        .item(
            PopupMenuItem::new(translated(locale, "Delete chat…")).on_click(act(
                |shell, key, cx| shell.confirm_chat(key, Danger::Delete, cx),
            )),
        )
        .when_some(block, |menu, block| {
            menu.item(
                PopupMenuItem::new(if block.blocked {
                    translated(locale, "Unblock contact")
                } else {
                    translated(locale, "Block contact")
                })
                .disabled(!block.enabled)
                .on_click({
                    let (shell, key) = (shell.clone(), key.clone());
                    move |_: &ClickEvent, _: &mut gpui::Window, cx: &mut gpui::App| {
                        let _ = shell.update(cx, |shell, cx| {
                            shell.confirm_block(key.clone(), !block.blocked, false, cx)
                        });
                    }
                }),
            )
        })
        .when_some(leave, |menu, leave| {
            menu.item(
                PopupMenuItem::new(match leave {
                    Leave::Group => translated(locale, "Leave group…"),
                    Leave::Channel => translated(locale, "Leave channel…"),
                })
                .on_click(act(|shell, key, cx| shell.confirm_leave(key, cx))),
            )
        })
}
