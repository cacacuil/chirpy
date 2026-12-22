//! The Communities page: every community of every linked number, with the
//! groups inside it. Groups we are in open their chat; the others have a
//! Join button (`Command::JoinCommunitySubgroup`). The list is asked of
//! WhatsApp whenever the page opens, for each number that is connected.

use std::collections::{HashMap, HashSet};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, Subscription, Window, div,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event, LinkStatus};
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, Chat, ChatId, CommunityInfo, CommunitySubgroup};
use chirpy_core::store::ChatKey;
use chirpy_core::util::{groups_count_label, members_count_label, search_key, search_matches};

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{
    Look, Reachable as _, account_chip, avatar_with, button, icon_of, translated,
};

/// What the page knows: the last list each number sent, the numbers still
/// waiting for one, and the joins asked for here.
#[derive(Default)]
pub struct Communities {
    pub(crate) lists: HashMap<AccountId, Vec<CommunityInfo>>,
    loading: HashSet<AccountId>,
    joining: HashSet<ChatKey>,
    /// The search field above the list, made the first time the page opens.
    search: Option<Entity<InputState>>,
    _search: Option<Subscription>,
    /// One community asked for by "View community": the page shows only it
    /// until "All communities" is pressed.
    only: Option<(AccountId, ChatId)>,
}

impl Communities {
    /// Forgets a number being removed.
    pub(crate) fn forget(&mut self, account: &AccountId) {
        self.lists.remove(account);
        self.loading.remove(account);
        self.joining.retain(|key| &key.account != account);
    }
}

impl Shell {
    /// Opens the page and asks each connected number for its communities.
    pub(crate) fn open_communities(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.communities.only = None;
        self.show_communities(window, cx);
    }

    /// The handler of the rail's and sidebar's Communities entries.
    pub(crate) fn communities_click(
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static {
        cx.listener(|this, _: &ClickEvent, window, cx| this.open_communities(window, cx))
    }

    /// Opens the page on one community ("View community").
    pub(crate) fn open_community(
        &mut self,
        account: &AccountId,
        community: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.communities.only = Some((account.clone(), community.to_owned()));
        self.show_communities(window, cx);
    }

    fn show_communities(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.communities.search.is_none() {
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(translated(self.locale, "Search communities or groups"))
            });
            self.communities._search = Some(cx.subscribe(&input, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
            self.communities.search = Some(input);
        }
        self.overlay = Some(Overlay::Communities);
        self.refresh_communities();
        cx.notify();
    }

    fn refresh_communities(&mut self) {
        let accounts: Vec<AccountId> = self
            .manager
            .roster()
            .accounts
            .iter()
            .map(|profile| profile.id.clone())
            .filter(|id| {
                self.store()
                    .account(id)
                    .is_some_and(|state| state.link == LinkStatus::Connected)
            })
            .collect();
        for account in accounts {
            self.communities.loading.insert(account.clone());
            self.manager.send(&account, Command::RefreshCommunities);
        }
    }

    pub(crate) fn follow_communities(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::Communities(list) => {
                self.communities.loading.remove(account);
                self.communities.lists.insert(account.clone(), list.clone());
                cx.notify();
            }
            Event::CommunitiesRefreshFailed(error) => {
                self.communities.loading.remove(account);
                let text = translated(self.locale, "Could not refresh communities: {error}")
                    .replace("{error}", error);
                self.toast(text, cx);
            }
            Event::SubgroupJoined {
                subgroup, error, ..
            } => {
                let key = ChatKey::new(account.clone(), subgroup.clone());
                // Only a join asked for here opens its chat.
                if !self.communities.joining.remove(&key) {
                    return;
                }
                match error {
                    Some(error) => self.toast(error.clone(), cx),
                    None => {
                        let text = translated(self.locale, "Joined community group.");
                        self.toast(text, cx);
                        if self.overlay == Some(Overlay::Communities) {
                            self.overlay = None;
                        }
                        self.group_open = Some(key);
                    }
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// Whether the chat exists, is visible and has not been left.
    fn is_joined(&self, account: &AccountId, id: &str) -> bool {
        self.store()
            .chat(&ChatKey::new(account.clone(), id))
            .is_some_and(|chat| !chat.locked && !chat.left)
    }

    /// The community's groups this person may see: never a locked chat, and
    /// a hidden group only to its members.
    fn visible_subgroups<'a>(
        &self,
        account: &AccountId,
        community: &'a CommunityInfo,
    ) -> Vec<&'a CommunitySubgroup> {
        community
            .subgroups
            .iter()
            .filter(|group| {
                !self.is_locked(account, &group.id)
                    && (!group.is_hidden_group || self.is_joined(account, &group.id))
            })
            .collect()
    }

    fn is_locked(&self, account: &AccountId, id: &str) -> bool {
        self.store()
            .chat(&ChatKey::new(account.clone(), id))
            .is_some_and(|chat| chat.locked)
    }

    /// The page: a title with Refresh, then each number's communities.
    pub(crate) fn communities_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        let several = self.manager.roster().shown().count() > 1;
        let loading = !self.communities.loading.is_empty();
        let needle = self
            .communities
            .search
            .as_ref()
            .map(|input| search_key(input.read(cx).value().trim()))
            .unwrap_or_default();
        let mut column = v_flex().gap(px(4.)).child(
            h_flex()
                .pb(px(8.))
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_size(size::title())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(translated(locale, "Communities")),
                )
                .when(self.communities.only.is_some(), |row| {
                    row.child(
                        button(
                            "communities-all",
                            translated(locale, "All communities"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.communities.only = None;
                                cx.notify();
                            },
                        )),
                    )
                })
                .child(self.number_action(
                    "communities-new",
                    translated(locale, "New community"),
                    Some(IconName::Plus),
                    vec![(translated(locale, "New community"), ())],
                    |shell, account, (), window, cx| {
                        shell.start_new_channel(
                            crate::channels::Making::Community,
                            account,
                            window,
                            cx,
                        );
                    },
                    cx,
                ))
                .child(
                    button(
                        "communities-refresh",
                        translated(locale, if loading { "Refreshing…" } else { "Refresh" }),
                        Look::Plain,
                        tokens,
                    )
                    .when(!loading, |refresh| {
                        refresh.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.refresh_communities();
                            cx.notify();
                        }))
                    }),
                ),
        );
        if let Some(search) = &self.communities.search {
            column = column.child(div().pb(px(8.)).child(Input::new(search)));
        }
        let mut shown = 0;
        let mut any = false;
        for profile in self.manager.roster().shown() {
            let account = &profile.id;
            let Some(list) = self.communities.lists.get(account) else {
                continue;
            };
            for community in list {
                any = true;
                if let Some((only_account, only)) = &self.communities.only
                    && (only_account != account || only != &community.id)
                {
                    continue;
                }
                if !needle.is_empty()
                    && !search_matches(&search_key(&community.name), &needle)
                    && !self
                        .visible_subgroups(account, community)
                        .iter()
                        .any(|group| search_matches(&search_key(&group.name), &needle))
                {
                    continue;
                }
                shown += 1;
                let chip = several.then(|| {
                    account_chip(
                        self.account_name(profile),
                        tokens.tint(profile.tint),
                        tokens,
                    )
                });
                column = column.child(self.community_card(account, community, chip, tokens, cx));
            }
        }
        if shown == 0 {
            let (title, hint) = if any {
                (
                    "No matching communities",
                    "Try another community or group name.",
                )
            } else if loading {
                (
                    "Loading communities",
                    "Fetching your WhatsApp Communities and subgroups…",
                )
            } else {
                (
                    "No communities yet",
                    "Communities you participate in on WhatsApp appear here.",
                )
            };
            column = column.child(
                v_flex()
                    .py(px(24.))
                    .gap(px(4.))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(translated(locale, title)),
                    )
                    .child(
                        div()
                            .text_color(tokens.muted_foreground)
                            .child(translated(locale, hint)),
                    ),
            );
        }
        column.into_any_element()
    }

    fn community_card(
        &self,
        account: &AccountId,
        community: &CommunityInfo,
        chip: Option<impl IntoElement>,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let joined: Vec<&CommunitySubgroup> = community
            .subgroups
            .iter()
            .filter(|group| self.is_joined(account, &group.id))
            .collect();
        let others: Vec<&CommunitySubgroup> = community
            .subgroups
            .iter()
            .filter(|group| {
                !group.is_hidden_group
                    && !self.is_locked(account, &group.id)
                    && !self.is_joined(account, &group.id)
            })
            .collect();
        let visible = self.visible_subgroups(account, community).len();
        let mut meta = vec![groups_count_label(locale, visible)];
        if let Some(members) = community.participant_count {
            meta.push(members_count_label(locale, members as usize));
        }
        let picture = self.profile_picture(account, &community.id, false);
        let title = h_flex()
            .gap(px(8.))
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(community.name.clone()),
            )
            .when_some(chip, |row, chip| row.child(chip))
            // Only an admin of the community may add a group to it.
            .when(
                self.store()
                    .chat(&ChatKey::new(account.clone(), community.id.clone()))
                    .is_some_and(|chat| chat.can_manage_group()),
                |row| {
                    let (from, parent) = (account.clone(), community.id.clone());
                    let label = translated(locale, "New group in this community");
                    row.child(
                        gpui_component::button::Button::new(SharedString::from(format!(
                            "community-new-group-{}-{}",
                            account.as_str(),
                            community.id
                        )))
                        .ghost()
                        .icon(IconName::Plus)
                        .tooltip(label.clone())
                        .accessibility_label(label)
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                let draft = chirpy_core::new_group::Draft {
                                    community: Some(parent.clone()),
                                    ..Default::default()
                                };
                                this.open_group_form(draft, from.clone(), window, cx);
                            },
                        )),
                    )
                },
            );
        // The community's picture beside its name, size and description,
        // then a rule between what it is and the groups in it.
        let head = h_flex()
            .gap(px(12.))
            .items_start()
            .child(avatar_with(
                picture,
                &community.name,
                chirpy_core::model::ChatKind::Group,
                tokens,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(title)
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(meta.join(" · ")),
                    )
                    .when_some(community.description.clone(), |column, text| {
                        column.child(
                            div()
                                .pt(px(2.))
                                .text_size(size::meta())
                                .text_color(tokens.muted_foreground)
                                .child(text),
                        )
                    }),
            );
        let mut card = v_flex()
            .gap(px(2.))
            .pb(px(12.))
            .child(head)
            .child(div().w_full().h(px(1.)).my(px(8.)).bg(tokens.border));
        if !joined.is_empty() {
            card = card.child(crate::widgets::section(
                SharedString::from(format!(
                    "{} ({})",
                    translated(locale, "Groups you're in"),
                    joined.len()
                )),
                tokens,
            ));
            for group in joined {
                let key = ChatKey::new(account.clone(), group.id.clone());
                card = card.child(self.subgroup_row(&key, group, None, tokens, cx));
            }
        }
        if !others.is_empty() {
            card = card.child(crate::widgets::section(
                SharedString::from(format!(
                    "{} ({})",
                    translated(locale, "Groups you can join"),
                    others.len()
                )),
                tokens,
            ));
            for group in others {
                let key = ChatKey::new(account.clone(), group.id.clone());
                card = card.child(self.subgroup_row(
                    &key,
                    group,
                    Some(community.id.clone()),
                    tokens,
                    cx,
                ));
            }
        }
        card.into_any_element()
    }

    /// A group of a community: a joined one opens its chat, one still to
    /// join (`community` given) has a Join button.
    fn subgroup_row(
        &self,
        key: &ChatKey,
        group: &CommunitySubgroup,
        community: Option<String>,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let id = SharedString::from(format!("subgroup-{}", group.id));
        let name = if group.is_default_sub_group {
            translated(locale, "Announcements").to_string()
        } else {
            group.name.clone()
        };
        let members = group
            .participant_count
            .map(|count| members_count_label(locale, count as usize));
        let row = h_flex()
            .id(id)
            .gap(px(10.))
            .px(px(8.))
            .py(px(6.))
            .rounded(size::radius())
            .items_center()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                    .when_some(members, |column, members| {
                        column.child(
                            div()
                                .text_size(size::meta())
                                .text_color(tokens.muted_foreground)
                                .child(members),
                        )
                    }),
            );
        match community {
            None => {
                let open = key.clone();
                row.reachable(tokens)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.overlay = None;
                        this.show_chat(open.clone(), None, window, cx);
                        cx.notify();
                    }))
                    .into_any_element()
            }
            Some(community) => {
                let asked = self.communities.joining.contains(key);
                let join = key.clone();
                row.child(
                    button(
                        SharedString::from(format!("join-{}", group.id)),
                        translated(locale, if asked { "Joining…" } else { "Join" }),
                        Look::Primary,
                        tokens,
                    )
                    .when(!asked, |join_button| {
                        join_button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.communities.joining.insert(join.clone());
                            this.manager.send(
                                &join.account,
                                Command::JoinCommunitySubgroup {
                                    community: community.clone(),
                                    subgroup: join.chat.clone(),
                                },
                            );
                            cx.notify();
                        }))
                    }),
                )
                .into_any_element()
            }
        }
    }

    /// The community `chat` belongs to, when its list has been asked for.
    pub(crate) fn community_of(&self, account: &AccountId, chat: &Chat) -> Option<&CommunityInfo> {
        CommunityInfo::of_chat(self.communities.lists.get(account)?, chat)
    }

    /// Whether `chat` is a community's Announcements group.
    pub(crate) fn is_announcements(&self, account: &AccountId, chat: &Chat) -> bool {
        let list = self
            .communities
            .lists
            .get(account)
            .map_or(&[][..], Vec::as_slice);
        CommunityInfo::is_announcements(list, chat)
    }

    /// A header line for a community's group: the community's name, or
    /// Announcements.
    pub(crate) fn community_line(&self, account: &AccountId, chat: &Chat) -> Option<String> {
        if self.is_announcements(account, chat) {
            return Some(translated(self.locale, "Announcements").to_string());
        }
        self.community_of(account, chat)
            .map(|community| community.name.clone())
    }

    /// Asks to join a community's group; the chat opens once WhatsApp agrees.
    fn join_subgroup(&mut self, account: &AccountId, community: &str, subgroup: &str) {
        let key = ChatKey::new(account.clone(), subgroup);
        if self.communities.joining.insert(key) {
            self.manager.send(
                account,
                Command::JoinCommunitySubgroup {
                    community: community.to_owned(),
                    subgroup: subgroup.to_owned(),
                },
            );
        }
    }

    /// The conversation header's community button: a menu of the community's
    /// groups (the open one ticked, a group not yet joined offering Join)
    /// and a way to the community's page.
    pub(crate) fn community_switcher(
        &self,
        key: &ChatKey,
        community: &CommunityInfo,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let shell = cx.entity().downgrade();
        let account = key.account.clone();
        let open = key.chat.clone();
        let title = i18n::fill(
            &translated(locale, "Community: {name}"),
            &[("name", &community.name)],
        );
        let visible = self.visible_subgroups(&account, community);
        let heading = format!(
            "{} · {}",
            community.name,
            groups_count_label(locale, visible.len())
        );
        let rows: Vec<(String, String, bool, bool)> = visible
            .iter()
            .map(|group| {
                let name = if group.is_default_sub_group {
                    translated(locale, "Announcements").to_string()
                } else {
                    group.name.clone()
                };
                (
                    group.id.clone(),
                    name,
                    group.id == open,
                    self.is_joined(&account, &group.id),
                )
            })
            .collect();
        let community_id = community.id.clone();
        Button::new("community-switcher")
            .ghost()
            .icon(IconName::Users)
            .tooltip(title.clone())
            .accessibility_label(title)
            // The header's own click opens the info panel.
            .on_click(|_, _, cx| cx.stop_propagation())
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let mut menu = menu.scrollable(true).max_h(px(360.)).label(heading.clone());
                for (id, name, active, joined) in rows.clone() {
                    let label = if joined {
                        name
                    } else {
                        format!("{name} ({})", translated(locale, "Join"))
                    };
                    let (shell, account, community) =
                        (shell.clone(), account.clone(), community_id.clone());
                    menu = menu.item(PopupMenuItem::new(label).checked(active).on_click(
                        move |_: &ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                            let _ = shell.update(cx, |shell, cx| {
                                if joined {
                                    shell.show_chat(
                                        ChatKey::new(account.clone(), id.clone()),
                                        None,
                                        window,
                                        cx,
                                    );
                                } else {
                                    shell.join_subgroup(&account, &community, &id);
                                }
                                cx.notify();
                            });
                        },
                    ));
                }
                menu = menu.separator();
                let (shell, account, community) =
                    (shell.clone(), account.clone(), community_id.clone());
                menu.item(
                    PopupMenuItem::new(translated(locale, "View community")).on_click(
                        move |_: &ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                            let _ = shell.update(cx, |shell, cx| {
                                shell.open_community(&account, &community, window, cx)
                            });
                        },
                    ),
                )
            })
            .into_any_element()
    }

    /// The info panel's Community card for a community's group: its name and
    /// size, description, a way to its Announcements, up to six other
    /// groups, and its page.
    pub(crate) fn community_info_section(
        &self,
        key: &ChatKey,
        chat: &Chat,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let locale = self.locale;
        let account = &key.account;
        let community = self.community_of(account, chat)?;
        let announcements = self.is_announcements(account, chat);
        let visible = self.visible_subgroups(account, community);
        let mut meta = vec![groups_count_label(locale, visible.len())];
        if let Some(members) = community.participant_count {
            meta.push(members_count_label(locale, members as usize));
        }
        let entry = |id: SharedString, label: String, icon: IconName| {
            h_flex()
                .id(id)
                .gap(px(8.))
                .px(px(6.))
                .py(px(5.))
                .rounded(size::radius())
                .items_center()
                .reachable(tokens)
                .cursor_pointer()
                .hover(|style| style.bg(tokens.muted))
                .child(icon_of(icon, tokens.muted_foreground))
                .child(div().flex_1().min_w_0().truncate().child(label))
        };
        let go = |this: &mut Self,
                  group: &str,
                  community: &str,
                  window: &mut Window,
                  cx: &mut Context<Self>,
                  account: &AccountId| {
            if this.is_joined(account, group) {
                this.show_chat(ChatKey::new(account.clone(), group), None, window, cx);
            } else {
                this.join_subgroup(account, community, group);
            }
            cx.notify();
        };
        let mut card = v_flex()
            .w_full()
            .gap(px(4.))
            .p(px(10.))
            .rounded(size::radius())
            .border_1()
            .border_color(tokens.border)
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(avatar_with(
                        self.profile_picture(account, &community.id, false),
                        &community.name,
                        chirpy_core::model::ChatKind::Group,
                        tokens,
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(community.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(size::meta())
                                    .text_color(tokens.muted_foreground)
                                    .child(meta.join(" · ")),
                            ),
                    ),
            )
            .when_some(community.description.clone(), |card, text| {
                card.child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(text),
                )
            });
        if !announcements
            && let Some(group) = community
                .announcements()
                .filter(|group| !self.is_locked(account, &group.id))
        {
            let (group, community) = (group.id.clone(), community.id.clone());
            let account = account.clone();
            card = card.child(
                entry(
                    "community-announcements".into(),
                    translated(locale, "Open Announcements").to_string(),
                    IconName::Bell,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    go(this, &group, &community, window, cx, &account)
                })),
            );
        }
        let others: Vec<&&CommunitySubgroup> = visible
            .iter()
            .filter(|group| group.id != chat.id && !group.is_default_sub_group)
            .collect();
        if !others.is_empty() {
            card = card.child(
                div()
                    .pt(px(4.))
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(format!(
                        "{} ({})",
                        translated(locale, "Other groups"),
                        others.len()
                    )),
            );
            for group in others.into_iter().take(6) {
                let label = if self.is_joined(account, &group.id) {
                    group.name.clone()
                } else {
                    format!("{} ({})", group.name, translated(locale, "Join"))
                };
                let (id, community, account) =
                    (group.id.clone(), community.id.clone(), account.clone());
                card = card.child(
                    entry(
                        SharedString::from(format!("community-group-{id}")),
                        label,
                        IconName::Users,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            go(this, &id, &community, window, cx, &account)
                        },
                    )),
                );
            }
        }
        let (community_id, account) = (community.id.clone(), account.clone());
        card = card.child(
            entry(
                "community-view".into(),
                translated(locale, "View community").to_string(),
                IconName::ChevronRight,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.open_community(&account, &community_id, window, cx)
            })),
        );
        Some(
            v_flex()
                .w_full()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(size::meta())
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tokens.muted_foreground)
                        .child(translated(locale, "Community")),
                )
                .child(card)
                .into_any_element(),
        )
    }
}
