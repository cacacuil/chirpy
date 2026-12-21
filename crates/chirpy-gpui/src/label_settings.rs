//! Labels in Settings, Number settings: make one, rename or recolour it,
//! delete it. Labels sync with the phone (`labels_sync.rs`); they
//! never reach anyone in a chat. Putting a chat under a
//! label is in the chat's menu, and the chat list filters by them.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
};
use gpui_component::input::{Input, InputState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::archive::{DEFAULT_COLOR, NAME_LIMIT};
use chirpy_core::backend::Command;
use chirpy_core::i18n;
use chirpy_core::label_edit::{
    PRESET_COLORS, color_name, create_refusal, name_refusal, next_color,
};
use chirpy_core::model::AccountId;

use crate::number_settings::limited_input;
use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, hex, icon_of, translated};

/// The "New label" row of one number.
pub struct NewLabel {
    account: AccountId,
    name: Entity<InputState>,
    color: String,
    _subscription: Subscription,
}

/// The label being renamed or recoloured.
pub struct LabelEdit {
    account: AccountId,
    id: String,
    name: Entity<InputState>,
    color: String,
    _subscription: Subscription,
}

impl Shell {
    /// Makes the "New label" field for the number Settings shows.
    pub(crate) fn prepare_labels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self.settings_number() else {
            self.new_label = None;
            return;
        };
        if self
            .new_label
            .as_ref()
            .is_some_and(|form| form.account == account)
        {
            return;
        }
        let (name, subscription) = limited_input(
            String::new(),
            NAME_LIMIT,
            Some(translated(self.locale, "New label")),
            |this, cx| this.create_label(cx),
            window,
            cx,
        );
        self.new_label = Some(NewLabel {
            account,
            name,
            color: DEFAULT_COLOR.to_owned(),
            _subscription: subscription,
        });
        self.label_edit = None;
    }

    fn labels_of(&self, account: &AccountId) -> Vec<chirpy_core::model::Label> {
        self.manager
            .store()
            .account(account)
            .map(|state| state.labels.clone())
            .unwrap_or_default()
    }

    /// Sends the label the "New label" row describes, unless it is refused.
    fn create_label(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.new_label else {
            return;
        };
        let name = form.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let account = form.account.clone();
        let color_hex = form.color.clone();
        if let Some(refusal) = create_refusal(self.locale, &self.labels_of(&account), &name) {
            self.toast(refusal, cx);
            return;
        }
        self.manager
            .send(&account, Command::CreateLabel { name, color_hex });
        // The field empties on the next visit to the form.
        self.new_label = None;
        cx.notify();
    }

    fn start_label_edit(
        &mut self,
        account: &AccountId,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(label) = self
            .labels_of(account)
            .into_iter()
            .find(|label| label.id == id)
        else {
            return;
        };
        let (name, subscription) = limited_input(
            label.name,
            NAME_LIMIT,
            None,
            |this, cx| this.save_label_edit(cx),
            window,
            cx,
        );
        name.update(cx, |field, cx| field.focus(window, cx));
        self.label_edit = Some(LabelEdit {
            account: account.clone(),
            id: label.id,
            name,
            color: label.color_hex,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Sends the renamed or recoloured label, unless it is refused.
    fn save_label_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = &self.label_edit else {
            return;
        };
        let name = edit.name.read(cx).value().trim().to_owned();
        let (account, id, color_hex) = (edit.account.clone(), edit.id.clone(), edit.color.clone());
        if name.is_empty() {
            return;
        }
        if let Some(refusal) =
            name_refusal(self.locale, &self.labels_of(&account), &name, Some(&id))
        {
            self.toast(refusal, cx);
            return;
        }
        self.manager.send(
            &account,
            Command::UpdateLabel {
                id,
                name,
                color_hex,
            },
        );
        self.label_edit = None;
        cx.notify();
    }

    /// A row of the preset colours; `chosen` is the one with a ring.
    fn swatches(
        &self,
        prefix: &'static str,
        chosen: &str,
        tokens: &Tokens,
        cx: &mut Context<Self>,
        pick: fn(&mut Shell, &str),
    ) -> AnyElement {
        h_flex()
            .gap(px(4.))
            .children(PRESET_COLORS.into_iter().map(|color| {
                let selected = chosen.eq_ignore_ascii_case(color);
                div()
                    .id(SharedString::from(format!("{prefix}-{color}")))
                    .size(px(18.))
                    .rounded(px(4.))
                    .border_2()
                    .border_color(if selected {
                        tokens.foreground
                    } else {
                        tokens.panel
                    })
                    .when_some(hex(color), |swatch, fill| swatch.bg(fill))
                    .reachable(tokens)
                    .labelled(color_name(self.locale, color).into_owned().into())
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        pick(this, color);
                        cx.notify();
                    }))
            }))
            .into_any_element()
    }

    /// The labels of `account`, with the row that makes another.
    pub(crate) fn labels_section(
        &self,
        account: &AccountId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let labels = self.labels_of(account);
        let full = labels.len() >= chirpy_core::archive::LABEL_LIMIT;
        let new = self
            .new_label
            .as_ref()
            .filter(|form| &form.account == account);
        let store = self.manager.store();
        v_flex()
            .gap(px(8.))
            .child(div().font_weight(FontWeight::MEDIUM).child(translated(locale, "Labels")))
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(translated(
                        locale,
                        "Labels sync with your phone: WhatsApp Business labels, or lists on a personal account. Nobody you chat with sees them.",
                    )),
            )
            .when(full, |column| {
                column.child(
                    div().text_size(size::meta()).text_color(tokens.warning).child(
                        i18n::fill(
                            &translated(locale, "You have {limit} labels, the most Chirpy keeps."),
                            &[("limit", &chirpy_core::archive::LABEL_LIMIT.to_string())],
                        ),
                    ),
                )
            })
            .when_some(new.filter(|_| !full), |column, form| {
                column.child(
                    h_flex()
                        .gap(px(8.))
                        .flex_wrap()
                        .items_center()
                        .child(div().w(px(180.)).child(Input::new(&form.name)))
                        .child(self.swatches(
                            "new-label-color",
                            &form.color,
                            tokens,
                            cx,
                            |this, color| {
                                if let Some(form) = &mut this.new_label {
                                    form.color = color.to_owned();
                                }
                            },
                        ))
                        .child(
                            button(
                                "new-label-create",
                                translated(locale, "Create"),
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.create_label(cx)
                            })),
                        ),
                )
            })
            .when(labels.is_empty(), |column| {
                column.child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(translated(
                            locale,
                            "No labels yet. Create one above, then add chats to it from their right-click menu.",
                        )),
                )
            })
            .children(labels.into_iter().map(|label| {
                let worn = store.account(account).map_or(0, |state| {
                    state
                        .chats
                        .values()
                        .filter(|chat| chat.labels.contains(&label.id))
                        .count()
                });
                let editing = self
                    .label_edit
                    .as_ref()
                    .filter(|edit| &edit.account == account && edit.id == label.id);
                let (rename_account, rename_id) = (account.clone(), label.id.clone());
                let (delete_account, delete_id) = (account.clone(), label.id.clone());
                h_flex()
                    .id(SharedString::from(format!("label-{}", label.id)))
                    .gap(px(8.))
                    .items_center()
                    .when_some(editing, |row, edit| {
                        row.child(div().w(px(180.)).child(Input::new(&edit.name)))
                            .child(self.swatches(
                                "label-color",
                                &edit.color,
                                tokens,
                                cx,
                                |this, color| {
                                    if let Some(edit) = &mut this.label_edit {
                                        edit.color = color.to_owned();
                                    }
                                },
                            ))
                            .child(
                                div()
                                    .id("label-next-color")
                                    .p(px(4.))
                                    .rounded(size::radius())
                                    .reachable(tokens)
                                    .labelled(translated(locale, "Next colour"))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        if let Some(edit) = &mut this.label_edit {
                                            edit.color = next_color(&edit.color);
                                        }
                                        cx.notify();
                                    }))
                                    .child(icon_of(IconName::Palette, tokens.muted_foreground)),
                            )
                            .child(
                                button(
                                    "label-save",
                                    translated(locale, "Save"),
                                    Look::Primary,
                                    tokens,
                                )
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.save_label_edit(cx)
                                })),
                            )
                            .child(
                                button(
                                    "label-cancel",
                                    translated(locale, "Cancel"),
                                    Look::Plain,
                                    tokens,
                                )
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.label_edit = None;
                                    cx.notify();
                                })),
                            )
                    })
                    .when(editing.is_none(), |row| {
                        row.child(
                            div()
                                .size(px(14.))
                                .rounded(px(4.))
                                .when_some(hex(&label.color_hex), |swatch, fill| swatch.bg(fill)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(label.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(size::meta())
                                .text_color(tokens.muted_foreground)
                                .child(
                                    i18n::ngettext(locale, "{} chat", "{} chats", worn as u32)
                                        .replace("{}", &worn.to_string()),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("label-rename-{}", label.id)))
                                .p(px(4.))
                                .rounded(size::radius())
                                .reachable(tokens)
                                .labelled(translated(locale, "Rename or recolour"))
                                .cursor_pointer()
                                .hover(|style| style.bg(tokens.muted))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.start_label_edit(&rename_account, &rename_id, window, cx)
                                }))
                                .child(icon_of(IconName::Pencil, tokens.muted_foreground)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("label-delete-{}", label.id)))
                                .p(px(4.))
                                .rounded(size::radius())
                                .reachable(tokens)
                                .labelled(translated(
                                    locale,
                                    "Delete this label. Its chats keep their messages.",
                                ))
                                .cursor_pointer()
                                .hover(|style| style.bg(tokens.muted))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.manager
                                        .send(&delete_account, Command::DeleteLabel(delete_id.clone()));
                                    cx.notify();
                                }))
                                .child(icon_of(IconName::Trash, tokens.muted_foreground)),
                        )
                    })
            }))
            .into_any_element()
    }
}
