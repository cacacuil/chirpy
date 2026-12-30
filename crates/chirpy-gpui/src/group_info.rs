//! A group in the info panel: its name, photo and description when the
//! person may change them, and the group's permissions for its admins. A
//! person's chat has the pencil that saves their name as a contact.
//!
//! Which controls show follows the chat's own rights (`Chat::can_edit_info`,
//! `can_manage_group`), and the worker checks them again. A change lands in
//! the chat once WhatsApp accepts it (`Event::ChatUpdated`); until then the
//! panel offers nothing more to change (`Event::GroupSaving`).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, AppContext as _, ClickEvent, ClipboardItem, Context, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement, StatefulInteractiveElement as _, Styled,
    Subscription, Window, div,
};
use gpui_component::Disableable as _;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::switch::Switch;
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::group_admin::{self, LinkState, MemberChange, Permission, Roles};
use chirpy_core::model::{AccountId, Chat, ChatId, ChatKind};
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, avatar_with, button, icon_of, row_frame, translated};

/// How many members the panel lists before View all.
const MEMBERS_SHOWN: usize = 20;

/// What the panel's editor is changing.
enum Editing {
    Name(Entity<InputState>),
    Description(Entity<TextareaState>),
    /// A person's first and last name, saved through contact sync.
    Contact(Entity<InputState>, Entity<InputState>),
}

/// What a chat is left as: a group or a followed channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leave {
    Group,
    Channel,
}

/// One member's row in the panel.
struct MemberRow {
    index: usize,
    member: ChatId,
    name: String,
    admin: bool,
    changes: Vec<MemberChange>,
}

/// The group's name or description being edited in the info panel.
pub(crate) struct InfoEdit {
    key: ChatKey,
    editing: Editing,
    _subscriptions: Vec<Subscription>,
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
        let (editing, subscriptions) = if description {
            let text = chat.group_description.clone().unwrap_or_default();
            let state = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(2, 6)
                    .placeholder(translated(self.locale, "Group description"))
                    .default_value(text)
            });
            state.update(cx, |field, cx| field.focus(window, cx));
            let subscription = cx.subscribe(&state, |_, _, _: &InputEvent, cx| cx.notify());
            (Editing::Description(state), vec![subscription])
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
            (Editing::Name(state), vec![subscription])
        };
        self.info_edit = Some(InfoEdit {
            key,
            editing,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    /// Opens the first and last name fields for a person, from the name
    /// saved with their contact.
    fn start_contact_edit(&mut self, key: ChatKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.manager.store().chat(&key) else {
            return;
        };
        let first_saved = self
            .manager
            .store()
            .account(&key.account)
            .and_then(|state| state.contacts.get(&key.chat))
            .and_then(|contact| contact.first_name().map(str::to_owned));
        let (first, last) = chirpy_core::util::editor_names(&chat.name, first_saved.as_deref());
        // A number alone is not a name to start from.
        let (first, last) = if chirpy_core::model::is_number_only(&first) {
            (String::new(), String::new())
        } else {
            (first, last)
        };
        let first_hint = translated(self.locale, "First name");
        let last_hint = translated(self.locale, "Surname");
        let mut field = |hint, text: String, cx: &mut Context<Self>| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(text)
            })
        };
        let first = field(first_hint, first, cx);
        let last = field(last_hint, last, cx);
        first.update(cx, |field, cx| field.focus(window, cx));
        let subscriptions = [&first, &last]
            .into_iter()
            .map(|state| {
                cx.subscribe(state, |this, _, event: &InputEvent, cx| match event {
                    InputEvent::PressEnter { .. } => this.save_info_edit(cx),
                    _ => cx.notify(),
                })
            })
            .collect();
        self.info_edit = Some(InfoEdit {
            key,
            editing: Editing::Contact(first, last),
            _subscriptions: subscriptions,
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
            Editing::Contact(first, last) => {
                let (first, last) = (first.read(cx).value(), last.read(cx).value());
                // As the phone's address book keeps it: no name, or only a
                // number, is not saved.
                let (full_name, first_name) = chirpy_core::util::compose_name(&first, &last);
                full_name.map(|full_name| Command::SaveContact {
                    id: chat_id,
                    full_name,
                    first_name,
                    to_phone: true,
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
            Editing::Description(_) | Editing::Contact(..) => None,
        });
        let has_photo = self
            .profile_picture(&key.account, &key.chat, false)
            .is_some();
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
                        .when(has_photo, |row| {
                            row.child(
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
                            )
                        }),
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
                            .text_size(size::title())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(chat.name.clone()),
                    )
                    .when(editable, |row| {
                        row.child(
                            div()
                                .id("group-name-edit")
                                .p(px(4.))
                                .rounded(size::radius())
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

    /// A person's panel below their name: what is shared with them, their
    /// notifications, the groups we share, and blocking. The same choices
    /// the chat's menu offers, laid out where WhatsApp users look for them.
    pub(crate) fn person_body(
        &self,
        key: &ChatKey,
        chat: &Chat,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = chirpy_core::util::now();
        let muted = chat.muted(now);
        let media_key = key.clone();
        let starred_key = key.clone();
        let mute_key = key.clone();
        let common = self.groups_in_common(key);
        let block = self.block_item(key);
        let block_key = key.clone();
        let own = self
            .manager
            .store()
            .account(&key.account)
            .and_then(|state| state.me.as_deref())
            == Some(chat.id.as_str());
        let business = (chirpy_core::model::phone_of(&chat.id).is_some() && !own)
            .then(|| self.business_info(key, tokens, cx))
            .flatten();
        // Three groups, a line between each: who they are (the business
        // profile), this chat's own settings, then what reaches beyond it.
        let line = || crate::widgets::rule(tokens).mx(px(8.)).my(px(8.));
        let business = business.map(|business| v_flex().child(business).child(line()));
        v_flex()
            .w_full()
            .gap(px(2.))
            .pt(px(8.))
            .children(business)
            .child(
                row_frame("person-media".into(), false, tokens)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.show_shared_media(media_key.clone(), cx)
                    }))
                    .child(icon_of(IconName::Image, tokens.muted_foreground))
                    .child(
                        div()
                            .flex_1()
                            .child(translated(self.locale, "Media, links and docs")),
                    )
                    .child(icon_of(IconName::ChevronRight, tokens.muted_foreground)),
            )
            .child(
                row_frame("person-starred".into(), false, tokens)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.show_starred(Some(starred_key.clone()), cx)
                    }))
                    .child(icon_of(IconName::Star, tokens.muted_foreground))
                    .child(
                        div()
                            .flex_1()
                            .child(translated(self.locale, "Starred messages")),
                    )
                    .child(icon_of(IconName::ChevronRight, tokens.muted_foreground)),
            )
            .child(
                row_frame("person-mute".into(), false, tokens)
                    .child(icon_of(
                        if muted {
                            IconName::BellOff
                        } else {
                            IconName::Bell
                        },
                        tokens.muted_foreground,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .child(translated(self.locale, "Mute notifications")),
                    )
                    .child(
                        Switch::new("person-mute-switch")
                            .checked(muted)
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                let change = crate::shell::ChatChange::Mute(checked.then_some(0));
                                this.manager
                                    .send_in_chat(&mute_key, change.command(mute_key.chat.clone()));
                                cx.notify();
                            })),
                    ),
            )
            .when(!common.is_empty(), |column| {
                let heading = chirpy_core::i18n::fill(
                    &translated(self.locale, "{count} groups in common"),
                    &[("count", &common.len().to_string())],
                );
                column
                    .child(line())
                    .child(
                        div()
                            .pb(px(4.))
                            .px(px(8.))
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(heading),
                    )
                    .children(common.into_iter().map(|(group, name)| {
                        let open = ChatKey {
                            account: key.account.clone(),
                            chat: group.clone(),
                        };
                        row_frame(format!("common-{group}").into(), false, tokens)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.info_person = None;
                                this.open_chat(open.clone(), window, cx)
                            }))
                            .child(icon_of(IconName::Users, tokens.muted_foreground))
                            .child(div().flex_1().min_w_0().truncate().child(name))
                    }))
            })
            .when_some(block, |column, item| {
                column.child(line()).child(
                    div().child(
                        row_frame("person-block".into(), false, tokens)
                            .when(item.enabled, |row| {
                                row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.confirm_block(block_key.clone(), !item.blocked, false, cx)
                                }))
                            })
                            .text_color(if item.enabled {
                                tokens.danger
                            } else {
                                tokens.muted_foreground
                            })
                            .child(icon_of(
                                IconName::Ban,
                                if item.enabled {
                                    tokens.danger
                                } else {
                                    tokens.muted_foreground
                                },
                            ))
                            .child(div().flex_1().child(if item.blocked {
                                translated(self.locale, "Unblock")
                            } else {
                                translated(self.locale, "Block")
                            })),
                    ),
                )
            })
            .into_any_element()
    }

    /// The groups of `key`'s number that `key`'s person is in, by name.
    fn groups_in_common(&self, key: &ChatKey) -> Vec<(ChatId, String)> {
        let Some(state) = self.manager.store().account(&key.account) else {
            return Vec::new();
        };
        let mut groups: Vec<(ChatId, String)> = state
            .chats
            .values()
            .filter(|chat| chat.is_group() && chat.participants.contains(&key.chat))
            .filter(|chat| !self.hides_chat(chat))
            .map(|chat| (chat.id.clone(), chat.name.clone()))
            .collect();
        groups.sort_by_key(|group| group.1.to_lowercase());
        groups
    }

    /// A person's name, with the button that saves it as a contact, or the
    /// first and last name fields while that is being edited. Nothing is
    /// offered for our own number or a chat that is not a phone number.
    pub(crate) fn person_head(
        &self,
        key: &ChatKey,
        chat: &Chat,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let store = self.manager.store();
        let state = store.account(&key.account);
        let editable = chirpy_core::model::phone_of(&chat.id).is_some()
            && store.chat(key).is_some()
            && state.is_none_or(|state| state.me.as_deref() != Some(chat.id.as_str()));
        let known = state
            .and_then(|state| state.contacts.get(&chat.id))
            .and_then(|contact| contact.full_name.as_deref())
            .is_some_and(|name| !name.is_empty());
        let fields = self
            .info_edit
            .as_ref()
            .filter(|edit| &edit.key == key && editable)
            .and_then(|edit| match &edit.editing {
                Editing::Contact(first, last) => Some((first.clone(), last.clone())),
                _ => None,
            });
        let edit_key = key.clone();
        v_flex()
            .w_full()
            .gap(px(8.))
            .items_center()
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(chat.name.clone()),
            )
            .when_some(fields, |column, (first, last)| {
                column.child(
                    v_flex()
                        .w_full()
                        .gap(px(6.))
                        .child(Input::new(&first))
                        .child(Input::new(&last))
                        .child(self.edit_buttons("contact-name", tokens, cx)),
                )
            })
            .when(editable && self.info_edit.is_none(), |column| {
                column.child(
                    button(
                        "contact-name-edit",
                        if known {
                            translated(self.locale, "Rename")
                        } else {
                            translated(self.locale, "Add to contacts")
                        },
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.start_contact_edit(edit_key.clone(), window, cx)
                        },
                    )),
                )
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
                Editing::Name(_) | Editing::Contact(..) => None,
            });
        let edit_key = key.clone();
        let starred_key = key.clone();
        let permissions_key = key.clone();
        // A line under the description, when there is one or room for one.
        let described = describing.is_some() || description.is_some() || editable;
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
                                    .text_size(size::meta())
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
            .when(described, |column| {
                column.child(crate::widgets::rule(tokens).mx(px(8.)))
            })
            .child(
                row_frame("group-starred".into(), false, tokens)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.show_starred(Some(starred_key.clone()), cx)
                    }))
                    .child(icon_of(IconName::Star, tokens.muted_foreground))
                    .child(
                        div()
                            .flex_1()
                            .child(translated(self.locale, "Starred messages")),
                    )
                    .child(icon_of(IconName::ChevronRight, tokens.muted_foreground)),
            )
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
            .when(!chat.participants.is_empty(), |column| {
                column.child(self.members_section(key, chat, tokens, cx))
            })
            .when_some(self.leave_kind(key, chat), |column, leave| {
                column.child(crate::widgets::rule(tokens).mx(px(8.))).child(
                    div().child(
                        button(
                            "group-leave",
                            match leave {
                                Leave::Group => translated(self.locale, "Leave group"),
                                Leave::Channel => translated(self.locale, "Leave channel"),
                            },
                            Look::Danger,
                            tokens,
                        )
                        .on_click(cx.listener({
                            let key = key.clone();
                            move |this, _: &ClickEvent, _, cx| this.confirm_leave(key.clone(), cx)
                        })),
                    ),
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
            Event::GroupInviteLink {
                chat,
                reset,
                result,
            } => {
                let key = ChatKey::new(account.clone(), chat.clone());
                // The link is kept only for the group the panel shows.
                if self
                    .invite_link
                    .as_ref()
                    .is_none_or(|(shown, _)| shown != &key)
                {
                    return;
                }
                match result {
                    Ok(link) => {
                        self.invite_link = Some((key, LinkState::Known(link.clone())));
                        if *reset {
                            self.toast(
                                translated(
                                    self.locale,
                                    "The old link no longer works. Here is a new one.",
                                ),
                                cx,
                            );
                        }
                    }
                    Err(failure) => {
                        self.invite_link = Some((key, LinkState::Failed(*failure)));
                        if *reset {
                            self.toast(failure.message(self.locale), cx);
                        }
                    }
                }
                cx.notify();
            }
            Event::GroupMemberChanged {
                member,
                change,
                result,
                ..
            } => match result {
                Ok(()) => {
                    let name = self.person(account, member);
                    let said = group_admin::changed_message(self.locale, *change, &name);
                    self.toast(said, cx);
                }
                Err(failure) => self.toast(failure.message(self.locale), cx),
            },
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
                            .text_size(size::meta())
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
                                        .text_size(size::meta())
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
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(self.locale, "Group permissions")),
            )
            .children(rows)
            .when(saving, |column| {
                column.child(
                    div()
                        .text_size(size::meta())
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

impl Shell {
    /// Shows `person`'s own panel over the group's, as egui does for a member
    /// row: their picture, name and number, and Back to the group.
    pub(crate) fn open_person_panel(&mut self, person: ChatKey, cx: &mut Context<Self>) {
        self.info_edit = None;
        self.info_person = Some(person);
        cx.notify();
    }

    /// Lets go of what the group panel held while it was open: the invite
    /// link, a secret kept only while the panel shows its group, and the
    /// expanded member list.
    pub(crate) fn forget_group_panel(&mut self) {
        self.invite_link = None;
        self.members_all = false;
        self.info_person = None;
    }

    /// Add members to the group `key`, offering only people outside it.
    pub(crate) fn start_add_members(
        &mut self,
        key: &ChatKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.manager.store().chat(key) else {
            return;
        };
        if !chat.can_add_members() {
            return;
        }
        let draft =
            chirpy_core::new_group::Draft::adding(key.chat.clone(), chat.participants.clone());
        self.open_group_form(draft, key.account.clone(), window, cx);
    }

    /// The members: Add members and the invite link for those who may, then
    /// each person, with the menu of changes we may make to them.
    fn members_section(
        &self,
        key: &ChatKey,
        chat: &Chat,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let me = self
            .manager
            .store()
            .account(&key.account)
            .and_then(|state| state.me.clone());
        let list = group_admin::participant_list(chat, me.as_deref(), self.locale, |id| {
            self.person(&key.account, id)
        });
        let roles = Roles::of(chat);
        let ours: Vec<&str> = me.iter().map(String::as_str).collect();
        let total = list.len();
        let shown = if self.members_all {
            total
        } else {
            MEMBERS_SHOWN.min(total)
        };
        let more = total - shown;
        let shell = cx.entity().downgrade();
        let rows = list
            .into_iter()
            .take(shown)
            .enumerate()
            .map(|(index, (member, name))| {
                let changes = roles.changes(&member, &ours);
                let admin = roles.is_admin(&member);
                let row = MemberRow {
                    index,
                    member,
                    name,
                    admin,
                    changes,
                };
                self.member_row(key, row, &shell, tokens, cx)
            })
            .collect::<Vec<_>>();
        let add_key = key.clone();
        v_flex()
            .w_full()
            .gap(px(4.))
            .pt(px(8.))
            .child(
                div()
                    .text_size(size::meta())
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.muted_foreground)
                    .child(
                        translated(self.locale, "Members ({})").replace("{}", &total.to_string()),
                    ),
            )
            .when(chat.can_add_members(), |column| {
                column.child(
                    row_frame("group-add-members".into(), false, tokens)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.start_add_members(&add_key, window, cx)
                        }))
                        .child(icon_of(IconName::UserPlus, tokens.muted_foreground))
                        .child(div().flex_1().child(translated(self.locale, "Add members"))),
                )
            })
            .when(chat.can_share_invite_link(), |column| {
                column.child(self.invite_row(key, chat.can_manage_group(), tokens, cx))
            })
            .children(rows)
            .when(more > 0, |column| {
                column.child(
                    row_frame("group-members-all".into(), false, tokens)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.members_all = true;
                            cx.notify();
                        }))
                        .child(icon_of(IconName::Users, tokens.muted_foreground))
                        .child(
                            div().flex_1().child(
                                chirpy_core::i18n::ngettext(
                                    self.locale,
                                    "View all ({} more)",
                                    "View all ({} more)",
                                    more as u32,
                                )
                                .replace("{}", &more.to_string()),
                            ),
                        ),
                )
            })
            .into_any_element()
    }

    fn member_row(
        &self,
        key: &ChatKey,
        row: MemberRow,
        shell: &gpui::WeakEntity<Shell>,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let MemberRow {
            index,
            member,
            name,
            admin,
            changes,
        } = row;
        let name = name.as_str();
        let locale = self.locale;
        let ours = self
            .manager
            .store()
            .account(&key.account)
            .is_some_and(|state| state.me.as_deref() == Some(member.as_str()));
        let opens = ChatKey::new(key.account.clone(), member.clone());
        let label =
            chirpy_core::i18n::fill(&translated(locale, "Options for {name}"), &[("name", name)]);
        let menu = (!changes.is_empty()).then(|| {
            let (shell, key, member) = (shell.clone(), key.clone(), member.clone());
            Button::new(("member-menu", index))
                .ghost()
                .icon(IconName::Ellipsis)
                .tooltip(label.clone())
                .accessibility_label(label.clone())
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    changes.iter().fold(menu, |menu, change| {
                        let change = *change;
                        let text = match change {
                            MemberChange::Promote => translated(locale, "Make group admin"),
                            MemberChange::Demote => translated(locale, "Dismiss as admin"),
                            MemberChange::Remove => translated(locale, "Remove from group"),
                        };
                        let (shell, key, member) = (shell.clone(), key.clone(), member.clone());
                        menu.item(PopupMenuItem::new(text).on_click(
                            move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                                let _ = shell.update(cx, |shell, cx| {
                                    shell.change_member(&key, &member, change, cx)
                                });
                            },
                        ))
                    })
                })
        });
        h_flex()
            .id(("group-member", index))
            .gap(px(10.))
            .px(px(4.))
            .py(px(4.))
            .rounded(px(6.))
            // Our own row opens nothing, as in egui.
            .when(!ours, |row| {
                row.reachable(tokens).cursor_pointer().on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| this.open_person_panel(opens.clone(), cx),
                ))
            })
            .child(avatar_with(
                self.profile_picture(&key.account, &member, false),
                name,
                ChatKind::Direct,
                tokens,
            ))
            .child(div().flex_1().min_w_0().truncate().child(name.to_owned()))
            .when(admin, |row| {
                row.child(
                    div()
                        .px(px(6.))
                        .rounded(px(6.))
                        .bg(tokens.selected)
                        .text_size(px(11.))
                        .text_color(tokens.accent)
                        .child(translated(locale, "Group admin")),
                )
            })
            .when_some(menu, |row, menu| row.child(menu))
            .into_any_element()
    }

    /// Makes `member` an admin, dismisses them, or (after a confirmation)
    /// removes them.
    fn change_member(
        &mut self,
        key: &ChatKey,
        member: &ChatId,
        change: MemberChange,
        cx: &mut Context<Self>,
    ) {
        if change == MemberChange::Remove {
            self.overlay = Some(Overlay::ConfirmRemoveMember(key.clone(), member.clone()));
            cx.notify();
            return;
        }
        self.send_member_change(key, member, change, cx);
    }

    fn send_member_change(
        &mut self,
        key: &ChatKey,
        member: &ChatId,
        change: MemberChange,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.overlay, Some(Overlay::ConfirmRemoveMember(..))) {
            self.overlay = None;
        }
        if self
            .manager
            .store()
            .chat(key)
            .is_some_and(Chat::can_manage_group)
        {
            self.manager.send_in_chat(
                key,
                Command::ChangeGroupMember {
                    chat: key.chat.clone(),
                    member: member.clone(),
                    change,
                },
            );
        }
        cx.notify();
    }

    /// The Invite via link row: a button until the link is asked for, then
    /// the link itself with Copy and, for admins, Reset. The link is a
    /// secret: it is kept only while the panel shows this group, and never
    /// logged.
    fn invite_row(
        &self,
        key: &ChatKey,
        can_reset: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = self
            .invite_link
            .as_ref()
            .filter(|(shown, _)| shown == key)
            .map(|(_, state)| state.clone());
        let ask_key = key.clone();
        let ask = move |this: &mut Self, cx: &mut Context<Self>| {
            this.invite_link = Some((ask_key.clone(), LinkState::Loading));
            this.manager.send_in_chat(
                &ask_key,
                Command::GroupInviteLink {
                    chat: ask_key.chat.clone(),
                    reset: false,
                },
            );
            cx.notify();
        };
        let Some(state) = state else {
            return row_frame("group-invite".into(), false, tokens)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| ask(this, cx)))
                .child(icon_of(IconName::Link, tokens.muted_foreground))
                .child(
                    div()
                        .flex_1()
                        .child(translated(self.locale, "Invite via link")),
                )
                .into_any_element();
        };
        let reset_key = key.clone();
        let known = match &state {
            LinkState::Known(link) => Some(link.clone()),
            _ => None,
        };
        let loading = matches!(state, LinkState::Loading);
        v_flex()
            .gap(px(6.))
            .px(px(8.))
            .py(px(6.))
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(icon_of(IconName::Link, tokens.muted_foreground))
                    .child(translated(self.locale, "Invite via link")),
            )
            .child(match &state {
                LinkState::Loading => div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(translated(self.locale, "Getting the link…")),
                LinkState::Known(link) => div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(link.as_str().to_owned()),
                LinkState::Failed(failure) => div()
                    .text_size(size::meta())
                    .text_color(tokens.warning)
                    .child(failure.link_message(self.locale)),
            })
            .child(
                h_flex()
                    .gap(px(6.))
                    .flex_wrap()
                    .when(matches!(state, LinkState::Failed(_)), |row| {
                        row.child(
                            button(
                                "group-invite-retry",
                                translated(self.locale, "Try again"),
                                Look::Plain,
                                tokens,
                            )
                            .on_click(
                                cx.listener(move |this, _: &ClickEvent, _, cx| ask(this, cx)),
                            ),
                        )
                    })
                    .when_some(known, |row, link| {
                        row.child(
                            button(
                                "group-invite-copy",
                                translated(self.locale, "Copy link"),
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        link.as_str().to_owned(),
                                    ));
                                    this.toast(translated(this.locale, "Invite link copied"), cx);
                                },
                            )),
                        )
                    })
                    .when(can_reset && !loading, |row| {
                        row.child(
                            button(
                                "group-invite-reset",
                                translated(self.locale, "Reset link"),
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    this.overlay =
                                        Some(Overlay::ConfirmResetLink(reset_key.clone()));
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            .into_any_element()
    }

    /// Asks before the invite link is replaced.
    pub(crate) fn confirm_reset_panel(
        &self,
        key: &ChatKey,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = key.clone();
        self.confirm_dialog(
            translated(self.locale, "Reset the invite link?"),
            translated(
                self.locale,
                "The current link will stop working, and nobody can join with it any more. A new link replaces it.",
            )
            .to_string(),
            translated(self.locale, "Reset link"),
            tokens,
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.overlay = None;
                if this.manager.store().chat(&key).is_some_and(Chat::can_manage_group) {
                    this.invite_link = Some((key.clone(), LinkState::Loading));
                    this.manager.send_in_chat(
                        &key,
                        Command::GroupInviteLink {
                            chat: key.chat.clone(),
                            reset: true,
                        },
                    );
                }
                cx.notify();
            }),
        )
    }

    /// Asks before a member is removed.
    pub(crate) fn confirm_remove_panel(
        &self,
        key: &ChatKey,
        member: &ChatId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self.person(&key.account, member);
        let group = self
            .manager
            .store()
            .chat(key)
            .map(|chat| chat.name.clone())
            .unwrap_or_default();
        let (key, member) = (key.clone(), member.clone());
        self.confirm_dialog(
            translated(self.locale, "Remove from the group?"),
            chirpy_core::i18n::fill(
                &translated(
                    self.locale,
                    "{name} will no longer receive messages from {group}. You can add them again later.",
                ),
                &[("name", &name), ("group", &group)],
            ),
            translated(self.locale, "Remove"),
            tokens,
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.send_member_change(&key, &member, MemberChange::Remove, cx)
            }),
        )
    }

    /// A question, its explanation, Cancel, and a danger button that does it.
    pub(crate) fn confirm_dialog(
        &self,
        title: gpui::SharedString,
        body: String,
        go: gpui::SharedString,
        tokens: &Tokens,
        on_go: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> AnyElement {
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
                            "confirm-cancel",
                            translated(self.locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(crate::shell::Dismiss), cx)
                        }),
                    )
                    .child(button("confirm-go", go, Look::Danger, tokens).on_click(on_go)),
            )
            .into_any_element()
    }
}

impl Shell {
    /// What `chat` may be left as, when it may be left at all: not a chat we
    /// already left, and a group only while we are still listed in it.
    pub(crate) fn leave_kind(&self, key: &ChatKey, chat: &Chat) -> Option<Leave> {
        let me = self
            .manager
            .store()
            .account(&key.account)
            .and_then(|state| state.me.clone());
        let ours: Vec<&str> = me.iter().map(String::as_str).collect();
        chat.can_leave(&ours).then(|| {
            if chat.is_channel() {
                Leave::Channel
            } else {
                Leave::Group
            }
        })
    }

    /// Asks before leaving the group or channel `key`.
    pub(crate) fn confirm_leave(&mut self, key: ChatKey, cx: &mut Context<Self>) {
        self.overlay = Some(Overlay::ConfirmLeave(key));
        cx.notify();
    }

    /// What leaving does, and the ways to do it: leave, or leave and archive
    /// the chat too. The local history stays either way.
    pub(crate) fn confirm_leave_panel(
        &self,
        key: &ChatKey,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(chat) = self.manager.store().chat(key) else {
            return div().into_any_element();
        };
        let channel = chat.is_channel();
        let archived = chat.archived;
        let locale = self.locale;
        let question = if channel {
            translated(locale, "Leave this channel?")
        } else {
            translated(locale, "Leave this group?")
        };
        let leave = |archive: bool| {
            let key = key.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.overlay = None;
                this.manager.send_in_chat(
                    &key,
                    Command::LeaveGroup {
                        chat: key.chat.clone(),
                        archive,
                    },
                );
                cx.notify();
            })
        };
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(question),
            )
            .child(div().text_color(tokens.muted_foreground).child(translated(
                locale,
                "You will not receive new messages. The local history stays on this computer.",
            )))
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .flex_wrap()
                    .child(
                        button(
                            "leave-cancel",
                            translated(locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| {
                                this.dismiss(&crate::shell::Dismiss, window, cx)
                            },
                        )),
                    )
                    .when(!archived, |row| {
                        row.child(
                            button(
                                "leave-archive",
                                if channel {
                                    translated(locale, "Leave channel and archive")
                                } else {
                                    translated(locale, "Leave group and archive")
                                },
                                Look::Plain,
                                tokens,
                            )
                            .on_click(leave(true)),
                        )
                    })
                    .child(
                        button(
                            "leave-go",
                            if channel {
                                translated(locale, "Leave channel")
                            } else {
                                translated(locale, "Leave group")
                            },
                            Look::Danger,
                            tokens,
                        )
                        .on_click(leave(false)),
                    ),
            )
            .into_any_element()
    }
}
