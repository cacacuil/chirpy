//! New group, from the New chat form: choose people with check boxes (the
//! picked ones sit above as chips), then name the group and, if wanted,
//! give it a photo. The group is made on the number the form started from.
//!
//! The steps and their rules are the core's [`Draft`];
//! this view only draws them and sends `Command::CreateGroup`. The
//! group info panel's Add members dialog is the same form with only the
//! choosing step (`Draft::adding`), sent as `Command::AddGroupMembers`.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ObjectFit, ParentElement, SharedString, StatefulInteractiveElement as _, Styled,
    StyledImage as _, Subscription, Window, div, img,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::group_admin;
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, ChatId, ChatKind};
use chirpy_core::new_group::{Draft, Stage, Step};
use chirpy_core::store::{ChatKey, Store};

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, avatar_with, button, icon_of, translated};

/// How many people the list shows at once; the search finds the rest.
const SHOWN: usize = 60;

/// The group being put together, or the people being added to one.
pub(crate) struct GroupForm {
    pub(crate) draft: Draft,
    /// The number that makes the group, or the group's own number.
    pub(crate) from: AccountId,
    search: Entity<InputState>,
    name: Entity<InputState>,
    /// The request `CreateGroup` went out under, until WhatsApp answers.
    request: Option<u64>,
    _subscriptions: Vec<Subscription>,
}

/// The people `account` may offer: every contact and one-to-one chat with a
/// phone number, without ourselves or a locked chat, whose name or number
/// matches `needle` (a `search_key`), by name.
pub(crate) fn people(store: &Store, account: &AccountId, needle: &str) -> Vec<(ChatId, String)> {
    let Some(state) = store.account(account) else {
        return Vec::new();
    };
    let mut ids: Vec<&ChatId> = state.contacts.keys().collect();
    ids.extend(
        state
            .chats
            .values()
            .filter(|chat| chat.kind == ChatKind::Direct)
            .map(|chat| &chat.id)
            .filter(|id| !state.contacts.contains_key(*id)),
    );
    let mut found: Vec<(ChatId, String, String)> = ids
        .into_iter()
        .filter(|id| {
            chirpy_core::model::phone_of(id).is_some()
                && state.me.as_deref() != Some(id.as_str())
                && !state.chats.get(*id).is_some_and(|chat| chat.locked)
        })
        .filter_map(|id| {
            let name = store.person_name(account, id, None)?;
            let key = chirpy_core::util::search_key(&name);
            let matches = needle.is_empty()
                || chirpy_core::util::search_matches(&key, needle)
                || chirpy_core::model::phone_of(id).is_some_and(|phone| phone.contains(needle));
            matches.then(|| (id.clone(), name, key))
        })
        .collect();
    found.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    found.into_iter().map(|(id, name, _)| (id, name)).collect()
}

impl Shell {
    /// The New group form, from the number the New chat form chose.
    pub(crate) fn start_new_group(
        &mut self,
        from: AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_group_form(Draft::default(), from, window, cx);
    }

    pub(crate) fn open_group_form(
        &mut self,
        draft: Draft,
        from: AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(translated(self.locale, "Search contacts"))
        });
        let name = cx.new(|cx| {
            InputState::new(window, cx).placeholder(translated(self.locale, "Group name"))
        });
        let subscriptions = vec![
            cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(
                &name,
                window,
                |this, field, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        let text = field.read(cx).value().to_string();
                        if let Some(form) = &mut this.group_form {
                            form.draft.name = text;
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.create_group(window, cx),
                    _ => {}
                },
            ),
        ];
        search.update(cx, |field, cx| field.focus(window, cx));
        self.palette = None;
        self.group_form = Some(GroupForm {
            draft,
            from,
            search,
            name,
            request: None,
            _subscriptions: subscriptions,
        });
        self.overlay = Some(Overlay::NewGroup);
        cx.notify();
    }

    /// Leaves one step back: naming returns to the choice, the choice to
    /// the New chat form (or closes Add members).
    fn group_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.group_form else {
            return;
        };
        let adding = form.draft.adding.is_some();
        if form.draft.back() == Step::Leave {
            let from = form.from.clone();
            self.group_form = None;
            if adding {
                self.overlay = None;
            } else {
                self.start_new_chat_from(from, window, cx);
            }
        }
        cx.notify();
    }

    fn toggle_member(&mut self, id: &ChatId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.group_form else {
            return;
        };
        let adding = !form.draft.picked(id);
        if form.draft.toggle(id) == Step::Leave {
            let from = form.from.clone();
            self.group_form = None;
            self.start_new_chat_from(from, window, cx);
            return;
        }
        if adding {
            // Ready for the next name, as on the phone.
            form.search
                .update(cx, |field, cx| field.set_value("", window, cx));
        }
        cx.notify();
    }

    fn group_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.group_form else {
            return;
        };
        form.draft.advance();
        if form.draft.stage == Stage::Naming {
            form.name.update(cx, |field, cx| field.focus(window, cx));
        }
        cx.notify();
    }

    /// Sends the group to WhatsApp, once it has a name and people.
    fn create_group(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let locale = self.locale;
        let Some(form) = &mut self.group_form else {
            return;
        };
        let draft = &mut form.draft;
        if draft.stage != Stage::Naming || draft.creating {
            return;
        }
        if let Some(problem) = draft.problem() {
            let said = problem.message(locale);
            self.toast(said, cx);
            return;
        }
        draft.creating = true;
        self.group_sequence = self.group_sequence.wrapping_add(1);
        let request = self.group_sequence;
        form.request = Some(request);
        let command = Command::CreateGroup {
            request,
            subject: draft.subject().to_owned(),
            members: draft.members.clone(),
            picture: draft.picture.clone(),
            community: draft.community.clone(),
        };
        let from = form.from.clone();
        self.manager.send(&from, command);
        cx.notify();
    }

    /// Sends the people picked to the group they are added to.
    fn add_members(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.group_form else {
            return;
        };
        if !form.draft.can_add() {
            return;
        }
        let Some(chat) = form.draft.adding.clone() else {
            return;
        };
        form.draft.creating = true;
        let command = Command::AddGroupMembers {
            chat,
            members: form.draft.members.clone(),
        };
        let from = form.from.clone();
        self.manager.send(&from, command);
        cx.notify();
    }

    /// Takes what an event says about making a group or adding people.
    pub(crate) fn follow_new_group(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        if let Event::GroupMembersAdded { chat, result } = event {
            self.members_added(account, chat, result, cx);
            return;
        }
        let Some(form) = &mut self.group_form else {
            return;
        };
        if &form.from != account {
            return;
        }
        match event {
            Event::NewGroupPicture(Ok(path)) => form.draft.picture = Some(path.clone()),
            Event::NewGroupPicture(Err(_)) => {
                self.toast(translated(locale, "Could not use this picture."), cx)
            }
            Event::GroupCreated { request, result } if form.request == Some(*request) => {
                form.request = None;
                match result {
                    Ok(created) => {
                        let key = ChatKey::new(account.clone(), created.chat.clone());
                        let unadded = created.unadded.clone();
                        self.group_form = None;
                        self.overlay = None;
                        self.group_open = Some(key);
                        if !unadded.is_empty() {
                            let names: Vec<String> =
                                unadded.iter().map(|id| self.person(account, id)).collect();
                            self.toast(chirpy_core::new_group::unadded_message(locale, &names), cx);
                        }
                    }
                    Err(failure) => {
                        form.draft.creating = false;
                        self.toast(failure.message(locale), cx);
                    }
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// WhatsApp answered Add members: the dialog closes, and the toasts say
    /// who joined and who could not be added, by name.
    fn members_added(
        &mut self,
        account: &AccountId,
        chat: &ChatId,
        result: &Result<group_admin::Added, group_admin::Failure>,
        cx: &mut Context<Self>,
    ) {
        let waiting = self.group_form.as_ref().is_some_and(|form| {
            &form.from == account && form.draft.adding.as_deref() == Some(chat.as_str())
        });
        match result {
            Ok(added) => {
                if waiting {
                    self.group_form = None;
                    if self.overlay == Some(Overlay::NewGroup) {
                        self.overlay = None;
                    }
                }
                self.say_added(account, added, cx);
            }
            Err(failure) => {
                if waiting && let Some(form) = &mut self.group_form {
                    form.draft.creating = false;
                }
                self.toast(failure.message(self.locale), cx);
            }
        }
        cx.notify();
    }

    /// What a finished Add members says: how many joined, and who could
    /// not be added, by name and reason.
    fn say_added(
        &mut self,
        account: &AccountId,
        added: &group_admin::Added,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        if !added.added.is_empty() {
            let count = added.added.len();
            let said = i18n::fill(
                &i18n::ngettext(
                    locale,
                    "{count} person added to the group",
                    "{count} people added to the group",
                    count as u32,
                ),
                &[("count", &count.to_string())],
            );
            self.toast(said, cx);
        }
        let refused: Vec<(String, group_admin::Refusal)> = added
            .refused
            .iter()
            .map(|(id, why)| (self.person(account, id), *why))
            .collect();
        for said in group_admin::refused_messages(locale, &refused) {
            self.toast(said, cx);
        }
    }

    /// What `account` calls a person, down to their number.
    pub(crate) fn person(&self, account: &AccountId, id: &str) -> String {
        self.manager
            .store()
            .person_name(account, id, None)
            .unwrap_or_else(|| id.split('@').next().unwrap_or(id).to_owned())
    }

    /// Opens the group a form just made, once the window is at hand.
    pub(crate) fn follow_group_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.group_open.take() {
            self.show_chat(key, None, window, cx);
        }
    }

    /// The form's step: choosing people, or naming the group.
    pub(crate) fn new_group_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = &self.group_form else {
            return div().into_any_element();
        };
        match form.draft.stage {
            Stage::Choosing => self.choosing_panel(form, tokens, cx),
            Stage::Naming => self.naming_panel(form, tokens, cx),
        }
    }

    /// The heading, with Back before it.
    fn group_header(
        &self,
        title: SharedString,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        h_flex()
            .gap(px(8.))
            .child(
                div()
                    .id("group-back")
                    .p(px(6.))
                    .rounded(size::radius())
                    .reachable(tokens)
                    .labelled(translated(self.locale, "Back"))
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.group_back(window, cx)),
                    )
                    .child(icon_of(IconName::ArrowLeft, tokens.foreground)),
            )
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
    }

    fn choosing_panel(
        &self,
        form: &GroupForm,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let adding = form.draft.adding.is_some();
        let busy = form.draft.creating;
        let needle = chirpy_core::util::search_key(form.search.read(cx).value().trim());
        let store = self.manager.store();
        let candidates: Vec<(ChatId, String)> = people(store, &form.from, &needle)
            .into_iter()
            .filter(|(id, _)| form.draft.offers(id))
            .take(SHOWN)
            .collect();
        let chips = form
            .draft
            .members
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let name = self.person(&form.from, id);
                let id = id.clone();
                h_flex()
                    .id(("group-chip", index))
                    .gap(px(4.))
                    .pl(px(10.))
                    .pr(px(6.))
                    .h(px(24.))
                    .rounded_full()
                    .border_1()
                    .border_color(tokens.accent)
                    .bg(tokens.selected)
                    .text_size(size::meta())
                    .reachable_on(tokens.selected, tokens)
                    .labelled(
                        i18n::fill(
                            &translated(self.locale, "Remove {name}"),
                            &[("name", &name)],
                        )
                        .into(),
                    )
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.toggle_member(&id, window, cx)
                    }))
                    .child(name)
                    .child(icon_of(IconName::X, tokens.muted_foreground))
            })
            .collect::<Vec<_>>();
        let rows = candidates
            .into_iter()
            .enumerate()
            .map(|(index, (id, name))| {
                let on = form.draft.picked(&id);
                let shown = name.clone();
                h_flex()
                    .id(("group-person", index))
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .reachable(tokens)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .child(check(on, tokens))
                    .child(avatar_with(
                        self.profile_picture(&form.from, &id, false),
                        &name,
                        ChatKind::Direct,
                        tokens,
                    ))
                    .child(div().flex_1().min_w_0().truncate().child(shown))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.toggle_member(&id, window, cx)
                    }))
            })
            .collect::<Vec<_>>();
        let empty = rows.is_empty();
        let count = form.draft.members.len();
        let ready = if adding {
            form.draft.can_add()
        } else {
            form.draft.can_advance()
        };
        let title = if adding {
            translated(self.locale, "Add members")
        } else {
            translated(self.locale, "Add group members")
        };
        let go = if adding {
            i18n::pgettext(self.locale, "add group members", "Add").into()
        } else {
            translated(self.locale, "Next")
        };
        v_flex()
            .gap(px(10.))
            .child(self.group_header(title, tokens, cx))
            .when(count > 0, |column| {
                column.child(h_flex().gap(px(6.)).flex_wrap().children(chips))
            })
            .child(Input::new(&form.search))
            .child(
                v_flex()
                    .id("group-people")
                    .max_h(px(340.))
                    .overflow_y_scroll()
                    .children(rows)
                    .when(empty, |list| {
                        list.child(
                            div()
                                .p(px(10.))
                                .text_color(tokens.muted_foreground)
                                .child(translated(self.locale, "No matching contacts")),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(i18n::fill(
                                &translated(self.locale, "{count} selected"),
                                &[("count", &count.to_string())],
                            )),
                    )
                    .child(
                        button("group-next", go, Look::Primary, tokens)
                            .when(!ready || busy, |button| button.opacity(0.5))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                if !ready || busy {
                                    return;
                                }
                                if adding {
                                    this.add_members(cx);
                                } else {
                                    this.group_next(window, cx);
                                }
                            })),
                    ),
            )
            .into_any_element()
    }

    fn naming_panel(
        &self,
        form: &GroupForm,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let draft = &form.draft;
        let ready = draft.can_create();
        let problem = draft.problem().filter(|_| !draft.name.trim().is_empty());
        let from = form.from.clone();
        v_flex()
            .gap(px(12.))
            .child(self.group_header(translated(self.locale, "New group"), tokens, cx))
            .child(
                h_flex()
                    .gap(px(12.))
                    .child(match &draft.picture {
                        Some(path) => img(path.clone())
                            .size(px(64.))
                            .flex_shrink_0()
                            .rounded_full()
                            .object_fit(ObjectFit::Cover)
                            .into_any_element(),
                        None => div()
                            .size(px(64.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(tokens.muted)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon_of(IconName::Users, tokens.muted_foreground))
                            .into_any_element(),
                    })
                    .child(
                        v_flex()
                            .gap(px(6.))
                            .items_start()
                            .child(
                                button(
                                    "group-photo",
                                    translated(self.locale, "Choose photo"),
                                    Look::Plain,
                                    tokens,
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, _| {
                                        this.manager.send(&from, Command::PickNewGroupPicture);
                                    },
                                )),
                            )
                            .when(draft.picture.is_some(), |column| {
                                column.child(
                                    button(
                                        "group-photo-remove",
                                        translated(self.locale, "Remove photo"),
                                        Look::Plain,
                                        tokens,
                                    )
                                    .on_click(cx.listener(
                                        |this, _: &ClickEvent, _, cx| {
                                            if let Some(form) = &mut this.group_form {
                                                form.draft.picture = None;
                                            }
                                            cx.notify();
                                        },
                                    )),
                                )
                            }),
                    ),
            )
            .child(Input::new(&form.name))
            .when_some(problem, |column, problem| {
                column.child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.warning)
                        .child(problem.message(self.locale)),
                )
            })
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "group-cancel",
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
                        button(
                            "group-create",
                            translated(self.locale, "Create group"),
                            Look::Primary,
                            tokens,
                        )
                        .when(!ready, |button| button.opacity(0.5))
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.create_group(window, cx),
                        )),
                    ),
            )
            .into_any_element()
    }
}

/// A check box, filled when `on`.
pub(crate) fn check(on: bool, tokens: &Tokens) -> impl IntoElement {
    div()
        .size(px(18.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_color(if on { tokens.accent } else { tokens.border })
        .when(on, |check| {
            check
                .bg(tokens.accent)
                .child(icon_of(IconName::Check, tokens.accent_foreground))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chirpy_core::model::{Chat, Contact};

    fn store() -> (Store, AccountId) {
        let account = AccountId::from("1");
        let mut store = Store::new();
        store.add_account(account.clone());
        let contact = |id: &str, name: &str| Contact {
            id: id.into(),
            full_name: Some(name.into()),
            first_name: None,
            push_name: None,
            saved: true,
        };
        store.apply(
            &account,
            &Event::Me {
                id: "15550100001@s.whatsapp.net".into(),
                lid: None,
                name: None,
                about: None,
            },
        );
        store.apply(
            &account,
            &Event::Contacts(vec![
                contact("15550100012@s.whatsapp.net", "Zed"),
                contact("15550100011@s.whatsapp.net", "Ada"),
                contact("15550100001@s.whatsapp.net", "Me"),
            ]),
        );
        let mut locked = Chat::new("15550100013@s.whatsapp.net".into(), "Secret".into());
        locked.locked = true;
        store.apply(
            &account,
            &Event::Chats(vec![
                Chat::new("15550100014@s.whatsapp.net".into(), "Bo".into()),
                Chat::new("120363000000000001@g.us".into(), "Group".into()),
                locked,
            ]),
        );
        (store, account)
    }

    #[test]
    fn people_are_contacts_and_direct_chats_by_name_without_us_or_locked_chats() {
        let (store, account) = store();
        let names: Vec<String> = people(&store, &account, "")
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert_eq!(names, ["Ada", "Bo", "Zed"]);
    }

    #[test]
    fn the_search_matches_a_name_or_a_number() {
        let (store, account) = store();
        let by_name = people(&store, &account, "ad");
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].1, "Ada");
        assert_eq!(people(&store, &account, "15550100012").len(), 1);
        assert!(people(&store, &account, "nobody").is_empty());
    }
}
