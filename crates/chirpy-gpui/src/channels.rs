//! Channels: following one from a link, and creating one.
//!
//! A channel link clicked in a message (`whatsapp.com/channel/<code>`) is
//! looked up first (`Command::PreviewChannel`) and the channel's name,
//! followers and description are shown; following it (`FollowChannel`) is a
//! button press, never automatic. New chat's **New channel** names a channel
//! of our own (`CreateChannel`), which opens once WhatsApp has made it.
//! WhatsApp's channel directory is not offered: whatsapp-rust has no way to
//! search it.

use gpui::AppContext as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FontWeight, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div,
};
use gpui_component::input::{Input, InputState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, ChannelPreview};
use chirpy_core::store::ChatKey;

use crate::inbox::pill;
use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, icon_of, translated};

/// WhatsApp's limit on a channel's name, in characters.
const NAME_LIMIT: usize = 100;

/// A channel code from a clicked link, for the window to open.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = chirpy, no_json)]
pub struct OpenChannelLink(pub String);

/// Dispatches a channel link's code, when `url` is one.
pub(crate) fn open_channel_url(url: &str, window: &mut Window, cx: &mut App) -> bool {
    match chirpy_core::safety::channel_invite_code(url) {
        Some(code) => {
            window.dispatch_action(Box::new(OpenChannelLink(code)), cx);
            true
        }
        None => false,
    }
}

/// Where a channel link's lookup stands.
#[derive(Clone, Debug)]
enum Found {
    Loading,
    Ready(ChannelPreview),
    Following(ChannelPreview),
    Failed(String),
}

/// The channel link being looked up or followed, and the number that does it.
pub(crate) struct ChannelLink {
    account: AccountId,
    code: String,
    found: Found,
}

/// The New channel form.
/// What the New form makes: both ask for a name and a description.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Making {
    Channel,
    Community,
}

pub(crate) struct NewChannel {
    /// What the form makes.
    making: Making,
    account: AccountId,
    name: Entity<InputState>,
    description: Entity<InputState>,
    /// The request on its way, until WhatsApp answers.
    request: Option<u64>,
    problem: Option<String>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl Shell {
    pub(crate) fn open_channel_link(
        &mut self,
        action: &OpenChannelLink,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(account) = self
            .number_on_screen()
            .or_else(|| self.manager.roster().order().into_iter().next())
        else {
            return;
        };
        self.look_up_channel(account, action.0.clone(), cx);
    }

    /// Asks `account` what channel `code` leads to.
    fn look_up_channel(&mut self, account: AccountId, code: String, cx: &mut Context<Self>) {
        self.manager
            .send(&account, Command::PreviewChannel(code.clone()));
        self.channel_link = Some(ChannelLink {
            account,
            code,
            found: Found::Loading,
        });
        self.palette = None;
        self.overlay = Some(Overlay::ChannelLink);
        cx.notify();
    }

    /// Follows the channel, or opens it when it is already followed.
    fn follow_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = &mut self.channel_link else {
            return;
        };
        let Found::Ready(channel) = &link.found else {
            return;
        };
        let key = ChatKey::new(link.account.clone(), channel.id.clone());
        if self.manager.store().chat(&key).is_some() {
            self.channel_link = None;
            self.overlay = None;
            self.show_chat(key, None, window, cx);
            return;
        }
        link.found = Found::Following(channel.clone());
        let (account, code) = (link.account.clone(), link.code.clone());
        self.manager.send(&account, Command::FollowChannel(code));
        cx.notify();
    }

    /// Opens the New channel form for `from`, the number New chat chose.
    pub(crate) fn start_new_channel(
        &mut self,
        making: Making,
        from: AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (name, by_name) = crate::number_settings::limited_input(
            String::new(),
            NAME_LIMIT,
            Some(match making {
                Making::Channel => translated(self.locale, "Channel name"),
                Making::Community => translated(self.locale, "Community name"),
            }),
            |this, cx| this.create_channel(cx),
            window,
            cx,
        );
        let description = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(translated(self.locale, "Description (optional)"))
        });
        name.update(cx, |field, cx| field.focus(window, cx));
        self.new_channel = Some(NewChannel {
            making,
            account: from,
            name,
            description,
            request: None,
            problem: None,
            _subscriptions: vec![by_name],
        });
        self.overlay = Some(Overlay::NewChannel);
        cx.notify();
    }

    fn create_channel(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.new_channel else {
            return;
        };
        let name = form.name.read(cx).value().trim().to_owned();
        if name.is_empty() || form.request.is_some() {
            return;
        }
        let description = Some(form.description.read(cx).value().trim().to_owned())
            .filter(|text| !text.is_empty());
        self.channel_requests += 1;
        let request = self.channel_requests;
        form.request = Some(request);
        form.problem = None;
        let account = form.account.clone();
        let command = match form.making {
            Making::Channel => Command::CreateChannel {
                request,
                name,
                description,
            },
            Making::Community => Command::CreateCommunity {
                request,
                name,
                description,
            },
        };
        self.manager.send(&account, command);
        cx.notify();
    }

    /// Takes what an event says about the link or the form on screen.
    pub(crate) fn follow_channels(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::ChannelPreview { code, result } => {
                let Some(link) = self
                    .channel_link
                    .as_mut()
                    .filter(|link| &link.account == account && &link.code == code)
                else {
                    return;
                };
                link.found = match result {
                    Ok(channel) => Found::Ready(channel.clone()),
                    Err(error) => Found::Failed(error.clone()),
                };
            }
            Event::ChannelFollowed { code, result } => {
                let Some(link) = self
                    .channel_link
                    .as_mut()
                    .filter(|link| &link.account == account && &link.code == code)
                else {
                    return;
                };
                match result {
                    Ok(chat) => {
                        self.channel_link = None;
                        if self.overlay == Some(Overlay::ChannelLink) {
                            self.overlay = None;
                        }
                        self.group_open = Some(ChatKey::new(account.clone(), chat.clone()));
                    }
                    Err(error) => link.found = Found::Failed(error.clone()),
                }
            }
            Event::ChannelCreated { request, result } => {
                let Some(form) = self
                    .new_channel
                    .as_mut()
                    .filter(|form| &form.account == account && form.request == Some(*request))
                else {
                    return;
                };
                match result {
                    Ok(chat) => {
                        self.new_channel = None;
                        if self.overlay == Some(Overlay::NewChannel) {
                            self.overlay = None;
                        }
                        self.group_open = Some(ChatKey::new(account.clone(), chat.clone()));
                    }
                    Err(error) => {
                        form.request = None;
                        form.problem = Some(error.clone());
                    }
                }
            }
            Event::CommunityCreated { request, result } => {
                let Some(form) = self
                    .new_channel
                    .as_mut()
                    .filter(|form| &form.account == account && form.request == Some(*request))
                else {
                    return;
                };
                match result {
                    // The worker reads the community's groups; the page lists it.
                    Ok(_) => {
                        self.new_channel = None;
                        if self.overlay == Some(Overlay::NewChannel) {
                            self.overlay = None;
                        }
                        self.toast(translated(self.locale, "Community created"), cx);
                    }
                    Err(error) => {
                        form.request = None;
                        form.problem = Some(error.clone());
                    }
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// The dialog a channel link opens.
    pub(crate) fn channel_link_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(link) = &self.channel_link else {
            return div().into_any_element();
        };
        let locale = self.locale;
        let title = |text: SharedString| {
            div()
                .text_size(size::title())
                .font_weight(FontWeight::SEMIBOLD)
                .child(text)
        };
        let cancel = button(
            "channel-cancel",
            translated(locale, "Cancel"),
            Look::Plain,
            tokens,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.dismiss(&crate::shell::Dismiss, window, cx)
        }));
        let profiles: Vec<_> = self.manager.roster().shown().collect();
        let numbers = (profiles.len() > 1).then(|| {
            let code = link.code.clone();
            v_flex()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(translated(locale, "Follow as")),
                )
                .child(
                    h_flex()
                        .gap(px(4.))
                        .flex_wrap()
                        .children(profiles.iter().map(|profile| {
                            let id = profile.id.clone();
                            let code = code.clone();
                            pill(
                                SharedString::from(format!("channel-as-{}", id.as_str())),
                                link.account == id,
                                tokens,
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.look_up_channel(id.clone(), code.clone(), cx)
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
        let channel = match &link.found {
            Found::Loading => {
                return v_flex()
                    .gap(px(12.))
                    .child(title(translated(locale, "Channel")))
                    .child(
                        div()
                            .text_color(tokens.muted_foreground)
                            .child(translated(locale, "Looking up the channel…")),
                    )
                    .child(h_flex().justify_end().child(cancel))
                    .into_any_element();
            }
            Found::Failed(error) => {
                return v_flex()
                    .gap(px(12.))
                    .child(title(translated(locale, "Channel")))
                    .child(div().child(error.clone()))
                    .when_some(numbers, |column, numbers| column.child(numbers))
                    .child(h_flex().justify_end().child(cancel))
                    .into_any_element();
            }
            Found::Ready(channel) | Found::Following(channel) => channel,
        };
        let following = matches!(link.found, Found::Following(_));
        let followed = self
            .manager
            .store()
            .chat(&ChatKey::new(link.account.clone(), channel.id.clone()))
            .is_some();
        let followers = i18n::ngettext(
            locale,
            "{} follower",
            "{} followers",
            channel.followers.min(u64::from(u32::MAX)) as u32,
        )
        .replace("{}", &channel.followers.to_string());
        let label = if following {
            translated(locale, "Following…")
        } else if followed {
            translated(locale, "Open channel")
        } else {
            translated(locale, "Follow")
        };
        v_flex()
            .gap(px(12.))
            .child(
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .child(title(channel.name.clone().into()))
                    .when(channel.verified, |row| {
                        row.child(icon_of(IconName::BadgeCheck, tokens.accent))
                    }),
            )
            .child(div().text_color(tokens.muted_foreground).child(followers))
            .when_some(channel.description.clone(), |column, text| {
                column.child(div().child(text))
            })
            .when_some(numbers, |column, numbers| column.child(numbers))
            .child(
                h_flex().gap(px(8.)).justify_end().child(cancel).child(
                    button("channel-follow", label, Look::Primary, tokens)
                        .when(following, |button| button.opacity(0.5))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.follow_channel(window, cx)
                        })),
                ),
            )
            .into_any_element()
    }

    /// The New channel form.
    pub(crate) fn new_channel_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = &self.new_channel else {
            return div().into_any_element();
        };
        let locale = self.locale;
        let creating = form.request.is_some();
        let (title, hint, create) = match form.making {
            Making::Channel => (
                translated(locale, "New channel"),
                translated(
                    locale,
                    "Anyone with the channel's link can follow it and read what you post.",
                ),
                translated(locale, "Create channel"),
            ),
            Making::Community => (
                translated(locale, "New community"),
                translated(
                    locale,
                    "A community starts with its announcements and a general chat. Add groups from its card.",
                ),
                translated(locale, "Create community"),
            ),
        };
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(hint),
            )
            .child(Input::new(&form.name))
            .child(Input::new(&form.description))
            .when_some(form.problem.clone(), |column, problem| {
                column.child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.warning)
                        .child(problem),
                )
            })
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "new-channel-cancel",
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
                    .child(
                        button(
                            "new-channel-create",
                            if creating {
                                translated(locale, "Creating…")
                            } else {
                                create
                            },
                            Look::Primary,
                            tokens,
                        )
                        .when(creating, |button| button.opacity(0.5))
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.create_channel(cx)),
                        ),
                    ),
            )
            .into_any_element()
    }
}
