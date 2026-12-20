//! The Communities page: every community of every linked number, with the
//! groups inside it. Groups we are in open their chat; the others have a
//! Join button (`Command::JoinCommunitySubgroup`). The list is asked of
//! WhatsApp whenever the page opens, for each number that is connected.

use std::collections::{HashMap, HashSet};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement as _, Styled, div, px,
};
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::{Command, Event, LinkStatus};
use chirpy_core::model::{AccountId, CommunityInfo, CommunitySubgroup};
use chirpy_core::store::ChatKey;
use chirpy_core::util::{groups_count_label, members_count_label};

use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, account_chip, button, translated};

/// What the page knows: the last list each number sent, the numbers still
/// waiting for one, and the joins asked for here.
#[derive(Default)]
pub struct Communities {
    pub(crate) lists: HashMap<AccountId, Vec<CommunityInfo>>,
    loading: HashSet<AccountId>,
    joining: HashSet<ChatKey>,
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
    pub(crate) fn open_communities(&mut self, cx: &mut Context<Self>) {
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

    fn is_locked(&self, account: &AccountId, id: &str) -> bool {
        self.store()
            .chat(&ChatKey::new(account.clone(), id))
            .is_some_and(|chat| chat.locked)
    }

    /// The page: a title with Refresh, then each number's communities.
    pub(crate) fn communities_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        let several = self.manager.roster().accounts.len() > 1;
        let loading = !self.communities.loading.is_empty();
        let mut column = v_flex().gap(px(4.)).child(
            h_flex()
                .pb(px(8.))
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_size(size::TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(translated(locale, "Communities")),
                )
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
        let mut shown = 0;
        for profile in &self.manager.roster().accounts {
            let account = &profile.id;
            let Some(list) = self.communities.lists.get(account) else {
                continue;
            };
            for community in list {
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
            let (title, hint) = if loading {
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
        let visible = community
            .subgroups
            .iter()
            .filter(|group| {
                !self.is_locked(account, &group.id)
                    && (!group.is_hidden_group || self.is_joined(account, &group.id))
            })
            .count();
        let mut meta = vec![groups_count_label(locale, visible)];
        if let Some(members) = community.participant_count {
            meta.push(members_count_label(locale, members as usize));
        }
        let announcements = community
            .announcements()
            .filter(|group| self.is_joined(account, &group.id))
            .map(|group| ChatKey::new(account.clone(), group.id.clone()));
        let mut card = v_flex()
            .gap(px(2.))
            .pb(px(12.))
            .child(
                h_flex()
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
                    .when_some(announcements, |row, key| {
                        row.child(
                            button(
                                SharedString::from(format!("announce-{}", community.id)),
                                translated(locale, "Open Announcements"),
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, window, cx| {
                                    this.overlay = None;
                                    this.show_chat(key.clone(), None, window, cx);
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(size::META)
                    .text_color(tokens.muted_foreground)
                    .child(meta.join(" · ")),
            )
            .when_some(community.description.clone(), |card, text| {
                card.child(
                    div()
                        .pt(px(2.))
                        .text_size(size::META)
                        .text_color(tokens.muted_foreground)
                        .child(text),
                )
            });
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
            .rounded(size::RADIUS)
            .items_center()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                    .when_some(members, |column, members| {
                        column.child(
                            div()
                                .text_size(size::META)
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
}
