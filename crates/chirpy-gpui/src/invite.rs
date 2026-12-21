//! Joining a group by an invite link: one clicked in a message, or handed
//! over by a second launch (`chirpy https://chat.whatsapp.com/<code>`).
//!
//! The link is looked up first (`Command::PreviewInvite`) and the group's
//! name, size and description are shown; joining (`Command::JoinInvite`) is
//! a button press, never automatic. A group that asks admins to approve says
//! so, and the request it sends waits for them. The code is a secret: it is
//! kept only while the dialog is open and never logged.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, Window, div,
};
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::{Command, Event};
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, GroupInvite, InviteState};
use chirpy_core::store::ChatKey;

use crate::inbox::pill;
use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, translated};

/// A group invite code from a clicked link, for the window to open.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = chirpy, no_json)]
pub struct OpenInvite(pub String);

/// Opens `url` as a click on a link does: a group invite link opens the
/// join dialog, a channel link shows the channel, a call link asks before joining, anything else goes to the system's browser (the links a
/// message may carry are already vetted by the markup).
pub(crate) fn open_url(url: &str, window: &mut Window, cx: &mut App) {
    if let Some((token, video)) = chirpy_core::safety::call_link(url) {
        window.dispatch_action(Box::new(crate::calls::OpenCallLink { token, video }), cx);
        return;
    }
    if crate::channels::open_channel_url(url, window, cx) {
        return;
    }
    match chirpy_core::safety::group_invite_code(url) {
        Some(code) => window.dispatch_action(Box::new(OpenInvite(code)), cx),
        None => cx.open_url(url),
    }
}

/// The invite being looked up or joined, and the number that does it.
pub(crate) struct Joining {
    account: AccountId,
    invite: GroupInvite,
}

impl Shell {
    /// Shows the invite a clicked link carried.
    pub(crate) fn open_invite(
        &mut self,
        action: &OpenInvite,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_invite(action.0.clone(), window, cx);
    }

    /// Looks the invite up from the number on screen, else the first.
    pub(crate) fn start_invite(&mut self, code: String, _: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self
            .number_on_screen()
            .or_else(|| self.manager.roster().order().into_iter().next())
        else {
            return;
        };
        self.look_up_invite(account, code, cx);
    }

    /// Asks `account` what group `code` leads to.
    fn look_up_invite(&mut self, account: AccountId, code: String, cx: &mut Context<Self>) {
        self.manager
            .send(&account, Command::PreviewInvite(code.clone()));
        self.joining = Some(Joining {
            account,
            invite: GroupInvite {
                code,
                state: InviteState::Loading,
            },
        });
        self.palette = None;
        self.overlay = Some(Overlay::JoinGroup);
        cx.notify();
    }

    /// Sends the join, or opens the group when we are already in it.
    fn join_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(joining) = &mut self.joining else {
            return;
        };
        let InviteState::Ready(info) = &joining.invite.state else {
            return;
        };
        let info = info.clone();
        let key = ChatKey::new(joining.account.clone(), info.id.clone());
        if self.manager.store().chat(&key).is_some() {
            self.joining = None;
            self.overlay = None;
            self.show_chat(key, None, window, cx);
            return;
        }
        joining.invite.state = InviteState::Joining(info);
        let (account, code) = (joining.account.clone(), joining.invite.code.clone());
        self.manager.send(&account, Command::JoinInvite(code));
        cx.notify();
    }

    /// Takes what an event says about the invite on screen.
    pub(crate) fn follow_invite(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        let Some(joining) = &mut self.joining else {
            return;
        };
        if &joining.account != account {
            return;
        }
        match event {
            Event::InvitePreview { code, result } if *code == joining.invite.code => {
                joining.invite.state = match result {
                    Ok(info) => InviteState::Ready(info.clone()),
                    Err(error) => InviteState::Failed(error.clone()),
                };
            }
            Event::InviteJoined { code, result } if *code == joining.invite.code => match result {
                Ok((chat, pending)) => {
                    let key = ChatKey::new(account.clone(), chat.clone());
                    self.joining = None;
                    if self.overlay == Some(Overlay::JoinGroup) {
                        self.overlay = None;
                    }
                    if *pending {
                        self.toast(
                            translated(
                                locale,
                                "Request sent. An admin must approve it before you join.",
                            ),
                            cx,
                        );
                    } else {
                        self.group_open = Some(key);
                    }
                }
                Err(error) => joining.invite.state = InviteState::Failed(error.clone()),
            },
            _ => return,
        }
        cx.notify();
    }

    /// The join dialog: what the invite leads to, and the button that joins.
    pub(crate) fn join_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(joining) = &self.joining else {
            return div().into_any_element();
        };
        let title = |text: SharedString| {
            div()
                .text_size(size::title())
                .font_weight(FontWeight::SEMIBOLD)
                .child(text)
        };
        let close = button(
            "join-close",
            translated(self.locale, "Close"),
            Look::Plain,
            tokens,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.dismiss(&crate::shell::Dismiss, window, cx)
        }));
        let profiles: Vec<_> = self.manager.roster().shown().collect();
        let numbers = (profiles.len() > 1).then(|| {
            let code = joining.invite.code.clone();
            v_flex()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(translated(self.locale, "Join as")),
                )
                .child(
                    h_flex()
                        .gap(px(4.))
                        .flex_wrap()
                        .children(profiles.iter().map(|profile| {
                            let id = profile.id.clone();
                            let active = joining.account == id;
                            let code = code.clone();
                            pill(
                                SharedString::from(format!("join-as-{}", id.as_str())),
                                active,
                                tokens,
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.look_up_invite(id.clone(), code.clone(), cx)
                            }))
                            .child(
                                div()
                                    .size(px(6.))
                                    .rounded_full()
                                    .bg(tokens.tint(profile.tint)),
                            )
                            .child(self.account_name(profile))
                        })),
                )
        });
        match &joining.invite.state {
            InviteState::Loading => v_flex()
                .gap(px(12.))
                .child(title(translated(self.locale, "Group invite")))
                .child(
                    div()
                        .text_color(tokens.muted_foreground)
                        .child(translated(self.locale, "Looking up the group…")),
                )
                .child(h_flex().justify_end().child(close))
                .into_any_element(),
            InviteState::Failed(error) => v_flex()
                .gap(px(12.))
                .child(title(translated(self.locale, "Group invite")))
                .child(div().child(error.clone()))
                .when_some(numbers, |column, numbers| column.child(numbers))
                .child(h_flex().justify_end().child(close))
                .into_any_element(),
            InviteState::Ready(info) | InviteState::Joining(info) => {
                let joining_now = matches!(joining.invite.state, InviteState::Joining(_));
                let member = self
                    .manager
                    .store()
                    .chat(&ChatKey::new(joining.account.clone(), info.id.clone()))
                    .is_some();
                let people =
                    i18n::ngettext(self.locale, "{} member", "{} members", info.members as u32)
                        .replace("{}", &info.members.to_string());
                let label = if joining_now {
                    translated(self.locale, "Joining…")
                } else {
                    match (member, info.approval) {
                        (true, _) => translated(self.locale, "Open chat"),
                        (false, true) => translated(self.locale, "Request to join"),
                        (false, false) => translated(self.locale, "Join group"),
                    }
                };
                v_flex()
                    .gap(px(12.))
                    .child(title(info.subject.clone().into()))
                    .child(div().text_color(tokens.muted_foreground).child(people))
                    .when_some(info.description.clone(), |column, text| {
                        column.child(div().child(text))
                    })
                    .when(info.approval && !member, |column| {
                        column.child(div().text_color(tokens.muted_foreground).child(translated(
                            self.locale,
                            "An admin must approve your request before you join.",
                        )))
                    })
                    .when_some(numbers, |column, numbers| column.child(numbers))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .justify_end()
                            .child(
                                button(
                                    "join-cancel",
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
                                button("join-go", label, Look::Primary, tokens)
                                    .when(joining_now, |button| button.opacity(0.5))
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.join_group(window, cx)
                                    })),
                            ),
                    )
                    .into_any_element()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_group_invite_link_is_told_from_any_other_link() {
        let code = "AbCdEf1234567890XyZ";
        assert_eq!(
            chirpy_core::safety::group_invite_code(&format!("https://chat.whatsapp.com/{code}"))
                .as_deref(),
            Some(code)
        );
        assert_eq!(
            chirpy_core::safety::group_invite_code("https://example.com/AbCdEf1234567890XyZ"),
            None
        );
    }
}
