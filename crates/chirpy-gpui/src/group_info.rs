//! A group in the info panel: its name, photo and description when the
//! person may change them, and the group's permissions for its admins.
//!
//! Which controls show follows the chat's own rights (`Chat::can_edit_info`,
//! `can_manage_group`), and the worker checks them again. A change lands in
//! the chat once WhatsApp accepts it (`Event::ChatUpdated`); until then the
//! panel offers nothing more to change (`Event::GroupSaving`).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement, StatefulInteractiveElement as _, Styled, Subscription, Window, div,
    px,
};
use gpui_component::Disableable as _;
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::switch::Switch;
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::group_admin::Permission;
use chirpy_core::model::{AccountId, Chat};
use chirpy_core::store::ChatKey;

use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, icon_of, row_frame, translated};

/// What the panel's editor is changing.
enum Editing {
    Name(Entity<InputState>),
    Description(Entity<TextareaState>),
}

/// The group's name or description being edited in the info panel.
pub(crate) struct InfoEdit {
    key: ChatKey,
    editing: Editing,
    _subscription: Subscription,
}

impl Shell {
    /// Opens the editor for the name or, with `description`, the description.
    fn start_info_edit(
        &mut self,
        key: ChatKey,
        description: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.manager.store().chat(&key) else {
            return;
        };
        let (editing, subscription) = if description {
            let text = chat.group_description.clone().unwrap_or_default();
            let state = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(2, 6)
                    .placeholder(translated(self.locale, "Group description"))
                    .default_value(text)
            });
            state.update(cx, |field, cx| field.focus(window, cx));
            let subscription = cx.subscribe(&state, |_, _, _: &InputEvent, cx| cx.notify());
            (Editing::Description(state), subscription)
        } else {
            // An unnamed group starts empty rather than from its members.
            let text = if chat.name.trim().is_empty() {
                String::new()
            } else {
                chat.name.clone()
            };
            let state = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(translated(self.locale, "Group name"))
                    .default_value(text)
            });
            state.update(cx, |field, cx| field.focus(window, cx));
            let subscription =
                cx.subscribe(&state, |this, _, event: &InputEvent, cx| match event {
                    InputEvent::PressEnter { .. } => this.save_info_edit(cx),
                    _ => cx.notify(),
                });
            (Editing::Name(state), subscription)
        };
        self.info_edit = Some(InfoEdit {
            key,
            editing,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Sends what the editor holds, unless it is empty or unchanged.
    fn save_info_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.info_edit.take() else {
            return;
        };
        let Some(chat) = self.manager.store().chat(&edit.key) else {
            return;
        };
        let chat_id = edit.key.chat.clone();
        let command = match &edit.editing {
            Editing::Name(field) => {
                let name = field.read(cx).value().trim().to_owned();
                (!name.is_empty() && name != chat.name).then_some(Command::SetGroupName {
                    chat: chat_id,
                    name,
                })
            }
            Editing::Description(field) => {
                let description = field.read(cx).value().trim().to_owned();
                (Some(description.as_str()) != chat.group_description.as_deref().map(str::trim))
                    .then_some(Command::SetGroupDescription {
                        chat: chat_id,
                        description,
                    })
            }
        };
        if let Some(command) = command {
            self.manager.send_in_chat(&edit.key, command);
        }
        cx.notify();
    }

    /// Whether the group's name, photo and description may change now.
    fn can_edit_group(&self, key: &ChatKey, chat: &Chat) -> bool {
        chat.can_edit_info() && !self.group_saving.contains(key)
    }

    /// The name, with its pencil or its editor, and the photo's controls.
    pub(crate) fn group_head(
        &self,
        key: &ChatKey,
        chat: &Chat,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editable = self.can_edit_group(key, chat);
        let name_edit = self.info_edit.as_ref().filter(|edit| &edit.key == key);
        let name_field = name_edit.and_then(|edit| match &edit.editing {
            Editing::Name(field) => Some(field.clone()),
            Editing::Description(_) => None,
        });
        let photo_key = key.clone();
        let remove_key = key.clone();
        let edit_key = key.clone();
        v_flex()
            .w_full()
            .gap(px(8.))
            .items_center()
            .when(editable, |column| {
                column.child(
                    h_flex()
                        .gap(px(6.))
                        .child(
                            button(
                                "group-photo-change",
                                translated(self.locale, "Change photo"),
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, _| {
                                    this.manager.send_in_chat(
                                        &photo_key,
                                        Command::PickGroupPicture(photo_key.chat.clone()),
                                    );
                                },
                            )),
                        )
                        .child(
                            button(
                                "group-photo-remove",
                                translated(self.locale, "Remove photo"),
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, _| {
                                    this.manager.send_in_chat(
                                        &remove_key,
                                        Command::SetGroupPicture {
                                            chat: remove_key.chat.clone(),
                                            jpeg: None,
                                        },
                                    );
                                },
                            )),
                        ),
                )
            })
            .child(match name_field {
                Some(field) => v_flex()
                    .w_full()
                    .gap(px(6.))
                    .child(Input::new(&field))
                    .child(self.edit_buttons("group-name", tokens, cx))
                    .into_any_element(),
                None => h_flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(size::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(chat.name.clone()),
                    )
                    .when(editable, |row| {
                        row.child(
                            div()
                                .id("group-name-edit")
                                .p(px(4.))
                                .rounded(size::RADIUS)
                                .reachable(tokens)
                                .labelled(translated(self.locale, "Edit group name"))
                                .cursor_pointer()
                                .hover(|style| style.bg(tokens.muted))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.start_info_edit(edit_key.clone(), false, window, cx)
                                }))
                                .child(icon_of(IconName::Pencil, tokens.muted_foreground)),
                        )
                    })
                    .into_any_element(),
            })
            .into_any_element()
    }

    /// Save and Cancel under an editor.
    fn edit_buttons(
        &self,
        id: &'static str,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .gap(px(8.))
            .justify_end()
            .child(
                button(
                    format!("{id}-cancel"),
                    translated(self.locale, "Cancel"),
                    Look::Plain,
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.info_edit = None;
                    cx.notify();
                })),
            )
            .child(
                button(
                    format!("{id}-save"),
                    translated(self.locale, "Save"),
                    Look::Primary,
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_info_edit(cx))),
            )
            .into_any_element()
    }

    /// The description, and the rows under it that open the group's pages.
    pub(crate) fn group_body(
        &self,
        key: &ChatKey,
        chat: &Chat,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editable = self.can_edit_group(key, chat);
        let description = chat
            .group_description
            .as_deref()
            .filter(|text| !text.trim().is_empty());
        let describing = self
            .info_edit
            .as_ref()
            .filter(|edit| &edit.key == key)
            .and_then(|edit| match &edit.editing {
                Editing::Description(field) => Some(field.clone()),
                Editing::Name(_) => None,
            });
        let edit_key = key.clone();
        let permissions_key = key.clone();
        v_flex()
            .w_full()
            .gap(px(8.))
            .pt(px(8.))
            .child(match describing {
                Some(field) => v_flex()
                    .gap(px(6.))
                    .child(Textarea::new(&field))
                    .child(self.edit_buttons("group-description", tokens, cx))
                    .into_any_element(),
                None => v_flex()
                    .gap(px(4.))
                    .when_some(description, |column, text| {
                        column
                            .child(
                                div()
                                    .text_size(size::META)
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tokens.muted_foreground)
                                    .child(translated(self.locale, "Description")),
                            )
                            .child(div().child(text.to_owned()))
                    })
                    .when(editable, |column| {
                        column.child(
                            row_frame("group-description-edit".into(), false, tokens)
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.start_info_edit(edit_key.clone(), true, window, cx)
                                }))
                                .child(icon_of(IconName::Pencil, tokens.muted_foreground))
                                .child(div().flex_1().child(if description.is_some() {
                                    translated(self.locale, "Edit group description")
                                } else {
                                    translated(self.locale, "Add group description")
                                })),
                        )
                    })
                    .into_any_element(),
            })
            .when(chat.can_manage_group(), |column| {
                column.child(
                    row_frame("group-permissions".into(), false, tokens)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.overlay = Some(Overlay::GroupPermissions(permissions_key.clone()));
                            cx.notify();
                        }))
                        .child(icon_of(IconName::Settings, tokens.muted_foreground))
                        .child(
                            div()
                                .flex_1()
                                .child(translated(self.locale, "Group permissions")),
                        )
                        .child(icon_of(IconName::ChevronRight, tokens.muted_foreground)),
                )
            })
            .into_any_element()
    }

    /// Takes what an event says about changes to a group's info.
    pub(crate) fn follow_group_info(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::GroupSaving { chat, saving } => {
                let key = ChatKey::new(account.clone(), chat.clone());
                if *saving {
                    self.group_saving.insert(key);
                } else {
                    self.group_saving.remove(&key);
                }
                cx.notify();
            }
            Event::GroupPermissionSaved {
                result: Err(failure),
                ..
            } => {
                let said = failure.message(self.locale);
                self.toast(said, cx);
            }
            _ => {}
        }
    }

    /// The Group permissions page: what members may do and what admins
    /// decide, each a switch that moves once WhatsApp accepts the change.
    pub(crate) fn permissions_panel(
        &self,
        key: &ChatKey,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(chat) = self.manager.store().chat(key) else {
            return div().into_any_element();
        };
        let saving = self.group_saving.contains(key);
        let manage = chat.can_manage_group();
        let rows = Permission::ALL.into_iter().map(|permission| {
            let value = permission.value(chat);
            let key = key.clone();
            let label = permission.label(self.locale);
            let heading = (permission == Permission::EditInfo
                || permission == Permission::ApproveMembers)
                .then(|| {
                    if permission == Permission::ApproveMembers {
                        translated(self.locale, "Admins can:")
                    } else {
                        translated(self.locale, "Members can:")
                    }
                });
            v_flex()
                .gap(px(6.))
                .when_some(heading, |column, heading| {
                    column.child(
                        div()
                            .pt(px(6.))
                            .text_size(size::META)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tokens.muted_foreground)
                            .child(heading),
                    )
                })
                .child(
                    h_flex()
                        .gap(px(12.))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_weight(FontWeight::MEDIUM).child(label.clone()))
                                .child(
                                    div()
                                        .text_size(size::META)
                                        .text_color(tokens.muted_foreground)
                                        .child(permission.description(self.locale)),
                                ),
                        )
                        .child(
                            Switch::new(("permission", permission as usize))
                                .checked(value.unwrap_or(false))
                                .accessibility_label(label)
                                .disabled(saving || value.is_none() || !manage)
                                .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                    this.manager.send_in_chat(
                                        &key,
                                        Command::SetGroupPermission {
                                            chat: key.chat.clone(),
                                            permission,
                                            members: *checked,
                                        },
                                    );
                                    cx.notify();
                                })),
                        ),
                )
        });
        v_flex()
            .gap(px(10.))
            .child(
                div()
                    .text_size(size::TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(self.locale, "Group permissions")),
            )
            .children(rows)
            .when(saving, |column| {
                column.child(
                    div()
                        .text_size(size::META)
                        .text_color(tokens.muted_foreground)
                        .child(translated(self.locale, "Saving…")),
                )
            })
            .child(
                h_flex().justify_end().child(
                    button(
                        "permissions-close",
                        translated(self.locale, "Close"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.dismiss(&crate::shell::Dismiss, window, cx)
                        },
                    )),
                ),
            )
            .into_any_element()
    }
}
