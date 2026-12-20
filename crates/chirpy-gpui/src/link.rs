//! Linking a number: a QR to scan or a pairing code to type, the number's
//! label and notifications, and the unofficial-client warning.
//!
//! Opening the flow adds the account at once, so WhatsApp starts sending
//! QR codes; leaving it before the phone links removes the half-made
//! account again, files and all. The payloads on screen (QR, pairing code)
//! are never logged.

use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, ClickEvent, Context, Entity, FontWeight, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Task, Window, div,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::switch::Switch;
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, LinkStatus};
use chirpy_core::i18n;
use chirpy_core::model::AccountId;
use chirpy_core::store::Folder;
use chirpy_core::store::Selection;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, icon_of, qr, row_frame, translated};

/// WhatsApp's first QR code lasts a minute, each later one twenty seconds.
const FIRST_QR: Duration = Duration::from_secs(60);
const LATER_QR: Duration = Duration::from_secs(20);

/// How the phone is asked to link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkTab {
    /// Scan a QR code.
    Qr,
    /// Type a pairing code on the phone.
    Phone,
}

/// The linking flow while it is open.
pub struct Linking {
    /// The account being linked.
    pub account: AccountId,
    /// A number linked before, linked again: leaving the flow keeps it.
    existing: bool,
    tab: LinkTab,
    label: Entity<InputState>,
    phone: Entity<InputState>,
    /// The QR payload on screen and since when, to count its refresh down.
    shown_qr: Option<(String, Instant)>,
    codes_seen: u32,
    _ticker: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl Linking {
    /// Seconds until the QR on screen is replaced, if one is.
    fn refresh_in(&self) -> Option<u64> {
        let (_, since) = self.shown_qr.as_ref()?;
        let lasts = if self.codes_seen <= 1 {
            FIRST_QR
        } else {
            LATER_QR
        };
        Some(lasts.saturating_sub(since.elapsed()).as_secs())
    }
}

impl Shell {
    /// Opens the linking flow, adding a new account for it. Does nothing
    /// while one is already open.
    pub(crate) fn start_linking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.linking.is_some() {
            self.overlay = Some(Overlay::Link);
            cx.notify();
            return;
        }
        let account = match self.manager.add("") {
            Ok(account) => account,
            Err(error) => {
                log::error!("could not add an account: {error}");
                return;
            }
        };
        self.open_linking(account, false, window, cx);
    }

    /// Links a number again after the phone ended its link: the same
    /// number, its label and colour, a new code.
    pub(crate) fn relink(
        &mut self,
        account: AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.linking.is_some() {
            self.overlay = Some(Overlay::Link);
            cx.notify();
            return;
        }
        self.manager.send(&account, Command::Relink);
        self.open_linking(account, true, window, cx);
    }

    fn open_linking(
        &mut self,
        account: AccountId,
        existing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = cx.new(|cx| {
            InputState::new(window, cx).placeholder(translated(self.locale, "Personal, Work…"))
        });
        let phone = cx.new(|cx| {
            InputState::new(window, cx).placeholder(translated(self.locale, "+1 555 0100"))
        });
        let labelled = account.clone();
        let subscriptions = [
            cx.subscribe_in(&label, window, move |this, state, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = state.read(cx).value();
                    this.manager.set_label(&labelled, value.trim());
                    cx.notify();
                }
            }),
            cx.subscribe_in(&phone, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.request_pair_code(cx);
                }
            }),
        ];
        // The countdown needs a frame a second, and the demo's link arrives
        // with no wake of its own; both stop when the flow closes.
        let ticker = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |shell, cx| shell.pump(cx)).is_err() {
                    break;
                }
            }
        });
        self.linking = Some(Linking {
            account,
            existing,
            tab: LinkTab::Qr,
            label,
            phone,
            shown_qr: None,
            codes_seen: 0,
            _ticker: ticker,
            _subscriptions: subscriptions,
        });
        self.overlay = Some(Overlay::Link);
        self.pump(cx);
        cx.notify();
    }

    /// Follows the account being linked: times each new QR, and closes the
    /// flow on the number's chats once the phone links.
    pub(crate) fn follow_linking(&mut self, cx: &mut Context<Self>) {
        let Some(linking) = &mut self.linking else {
            return;
        };
        let account = linking.account.clone();
        let link = self
            .manager
            .store()
            .account(&account)
            .map(|state| state.link.clone());
        match link {
            Some(LinkStatus::Unlinked {
                qr: Some(payload), ..
            }) => {
                if linking.shown_qr.as_ref().map(|(shown, _)| shown) != Some(&payload) {
                    linking.shown_qr = Some((payload, Instant::now()));
                    linking.codes_seen += 1;
                }
            }
            Some(LinkStatus::Connected) => {
                self.linking = None;
                if self.overlay == Some(Overlay::Link) {
                    self.overlay = None;
                }
                self.select(
                    Selection::Account {
                        id: account,
                        folder: Folder::Chats,
                    },
                    cx,
                );
            }
            _ => {}
        }
    }

    /// Leaves the flow; an account the phone has not linked yet goes again.
    pub(crate) fn cancel_linking(&mut self, cx: &mut Context<Self>) {
        if let Some(linking) = self.linking.take() {
            let linked = self
                .manager
                .store()
                .account(&linking.account)
                .is_some_and(|state| state.me.is_some());
            if !linked && !linking.existing {
                self.manager.remove(&linking.account);
            }
        }
        self.overlay = None;
        cx.notify();
    }

    fn request_pair_code(&mut self, cx: &mut Context<Self>) {
        let Some(linking) = &self.linking else {
            return;
        };
        let digits: String = linking
            .phone
            .read(cx)
            .value()
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        if digits.len() >= 7 {
            self.manager
                .send(&linking.account, Command::PairWithPhone(digits));
        }
        cx.notify();
    }

    /// The flow's panel.
    pub(crate) fn link_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> gpui::AnyElement {
        let Some(linking) = &self.linking else {
            return div().into_any_element();
        };
        let link = self
            .manager
            .store()
            .account(&linking.account)
            .map(|state| state.link.clone());
        let notifications = self
            .manager
            .roster()
            .profile(&linking.account)
            .is_none_or(|profile| profile.notifications);
        let account = linking.account.clone();

        let tabs = h_flex()
            .gap(px(4.))
            .p(px(4.))
            .rounded(size::radius())
            .bg(tokens.muted)
            .children(
                [
                    (
                        LinkTab::Qr,
                        IconName::QrCode,
                        translated(self.locale, "QR code"),
                    ),
                    (
                        LinkTab::Phone,
                        IconName::Smartphone,
                        translated(self.locale, "Phone number"),
                    ),
                ]
                .map(|(tab, icon, name)| {
                    let active = linking.tab == tab;
                    row_frame(
                        SharedString::from(format!("link-tab-{tab:?}")),
                        false,
                        tokens,
                    )
                    .flex_1()
                    .justify_center()
                    .when(active, |row| row.bg(tokens.panel).shadow_sm())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if let Some(linking) = &mut this.linking {
                            linking.tab = tab;
                            if tab == LinkTab::Phone {
                                linking
                                    .phone
                                    .update(cx, |input, cx| input.focus(window, cx));
                            }
                        }
                        cx.notify();
                    }))
                    .child(icon_of(icon, tokens.foreground))
                    .child(name)
                }),
            );

        let body = match linking.tab {
            LinkTab::Qr => self.qr_body(linking, link.as_ref(), tokens),
            LinkTab::Phone => self.phone_body(linking, link.as_ref(), tokens, cx),
        };

        v_flex()
            .gap(px(14.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(self.locale, "Link a number")),
            )
            .child(tabs)
            .child(body)
            .when_some(failure(self.locale, link.as_ref()), |panel, text| {
                panel.child(div().text_color(tokens.warning).child(text))
            })
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(translated(self.locale, "Label")),
                    )
                    .child(Input::new(&linking.label)),
            )
            .child(
                Switch::new("link-notifications")
                    .checked(notifications)
                    .label(translated(self.locale, "Notify me of new messages"))
                    .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                        let checked = *checked;
                        this.manager
                            .edit(&account, |profile| profile.notifications = checked);
                        cx.notify();
                    })),
            )
            .child(
                h_flex()
                    .gap(px(10.))
                    .items_start()
                    .p(px(12.))
                    .rounded(size::radius())
                    .border_1()
                    .border_color(tokens.warning)
                    .text_size(size::meta())
                    .child(icon_of(IconName::TriangleAlert, tokens.warning))
                    .child(div().flex_1().min_w_0().child(translated(
                        self.locale,
                        "Chirpy is an unofficial client for WhatsApp accounts, not affiliated with Meta. WhatsApp may restrict numbers that use unofficial clients, so link a number you can afford to lose first.",
                    ))),
            )
            .child(
                h_flex().justify_end().child(
                    button(
                        "link-cancel",
                        translated(self.locale, "Cancel"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_linking(cx))),
                ),
            )
            .into_any_element()
    }

    fn qr_body(
        &self,
        linking: &Linking,
        link: Option<&LinkStatus>,
        tokens: &Tokens,
    ) -> gpui::AnyElement {
        let payload = match link {
            Some(LinkStatus::Unlinked {
                qr: Some(payload), ..
            }) => Some(payload.as_str()),
            _ => None,
        };
        let code = payload.and_then(|payload| qr(payload, px(232.)));
        let countdown = linking.refresh_in().map(|seconds| {
            i18n::fill(
                &i18n::ngettext(
                    self.locale,
                    "A new code in {n} second",
                    "A new code in {n} seconds",
                    seconds as u32,
                ),
                &[("n", &seconds.to_string())],
            )
        });
        h_flex()
            .gap(px(20.))
            .items_start()
            .child(match code {
                Some(code) => div()
                    .p(px(4.))
                    .rounded(size::radius())
                    .bg(gpui::white())
                    .child(code)
                    .into_any_element(),
                None => div()
                    .size(px(240.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(size::radius())
                    .bg(tokens.muted)
                    .text_color(tokens.muted_foreground)
                    .child(translated(self.locale, "Waiting for a code…"))
                    .into_any_element(),
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .child(steps(
                        &[
                            translated(self.locale, "Open WhatsApp on your phone."),
                            translated(
                                self.locale,
                                "Go to Settings, then Linked devices, then Link a device.",
                            ),
                            translated(self.locale, "Point your phone at this code."),
                        ],
                        tokens,
                    ))
                    .when_some(countdown, |column, text| {
                        column.child(
                            div()
                                .pt(px(8.))
                                .text_size(size::meta())
                                .text_color(tokens.muted_foreground)
                                .child(text),
                        )
                    }),
            )
            .into_any_element()
    }

    fn phone_body(
        &self,
        linking: &Linking,
        link: Option<&LinkStatus>,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let code = match link {
            Some(LinkStatus::Unlinked {
                pair_code: Some(code),
                ..
            }) => Some(code.clone()),
            _ => None,
        };
        v_flex()
            .gap(px(10.))
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(translated(self.locale, "Your number with its country code")),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(div().flex_1().child(Input::new(&linking.phone)))
                    .child(
                        button(
                            "link-get-code",
                            translated(self.locale, "Get a code"),
                            Look::Primary,
                            tokens,
                        )
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.request_pair_code(cx)),
                        ),
                    ),
            )
            .when_some(code, |column, code| {
                column
                    .child(
                        div()
                            .py(px(8.))
                            .text_size(px(28.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .font_family("monospace")
                            .child(code),
                    )
                    .child(steps(
                        &[
                            translated(self.locale, "Open WhatsApp on your phone."),
                            translated(
                                self.locale,
                                "Go to Settings, then Linked devices, then Link a device.",
                            ),
                            translated(
                                self.locale,
                                "Tap Link with phone number instead, and type this code.",
                            ),
                        ],
                        tokens,
                    ))
            })
            .into_any_element()
    }
}

/// Why linking stopped, if it did.
fn failure(locale: i18n::Locale, link: Option<&LinkStatus>) -> Option<SharedString> {
    match link? {
        LinkStatus::LoggedOut => Some(translated(
            locale,
            "The phone refused the link. Close this and try again.",
        )),
        // The worker's own words, already in the interface language.
        LinkStatus::Failed(reason) => Some(reason.clone().into()),
        _ => None,
    }
}

fn steps(lines: &[SharedString], tokens: &Tokens) -> impl IntoElement {
    v_flex()
        .gap(px(6.))
        .children(lines.iter().enumerate().map(|(index, line)| {
            h_flex()
                .gap(px(8.))
                .items_start()
                .child(
                    div()
                        .size(px(20.))
                        .flex_shrink_0()
                        .rounded_full()
                        .bg(tokens.muted)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child((index + 1).to_string()),
                )
                .child(div().flex_1().min_w_0().child(line.clone()))
        }))
}
