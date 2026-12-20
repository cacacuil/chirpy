//! Account privacy (last seen, online, profile photo, About, groups, read
//! receipts, calls): the phone's values, shown and changed per number in
//! Settings, Number settings.
//!
//! The values live on the phone. They are asked for once per visit to
//! Settings, shown once fetched, and edited only while the number is
//! connected with a fresh snapshot; a pick shows at once and is put back if
//! WhatsApp refuses it. The read-receipts value also decides which ticks a
//! chat shows: with receipts off, a direct chat's read ticks stay delivered.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, div,
};
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::{Command, Event, LinkStatus};
use chirpy_core::model::{AccountId, ChatKind, Delivery};
use chirpy_core::privacy::{AccountPrivacy, PrivacyChoice, PrivacyKind, display_delivery};

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, translated};

/// Every number's privacy, and whether Settings asked for it this visit.
#[derive(Default)]
pub struct Privacies {
    by_account: HashMap<AccountId, AccountPrivacy>,
    asked: bool,
}

impl Shell {
    /// Keeps a privacy answer of `account`.
    pub(crate) fn follow_privacy(&mut self, account: &AccountId, event: &Event) {
        self.privacy
            .by_account
            .entry(account.clone())
            .or_default()
            .apply(event);
    }

    /// Forgets a removed number's privacy.
    pub(crate) fn forget_privacy(&mut self, account: &AccountId) {
        self.privacy.by_account.remove(account);
    }

    /// Asks every connected number for its privacy and its blocklist, once
    /// per visit to Settings: they can change on the phone and nothing
    /// announces it.
    pub(crate) fn ask_privacy(&mut self) {
        if self.overlay != Some(Overlay::Settings) {
            self.privacy.asked = false;
            return;
        }
        if std::mem::replace(&mut self.privacy.asked, true) {
            return;
        }
        for id in self.manager.roster().order() {
            if self.connected(&id) {
                self.manager.send(&id, Command::FetchAccountPrivacy);
                self.manager.send(&id, Command::FetchBlocklist);
            }
        }
    }

    pub(crate) fn connected(&self, account: &AccountId) -> bool {
        self.manager
            .store()
            .account(account)
            .is_some_and(|state| state.link == LinkStatus::Connected)
    }

    /// The ticks to show on `account`'s message: read ticks stay delivered
    /// in a direct chat while the account's read receipts are off.
    pub(crate) fn shown_delivery(
        &self,
        account: &AccountId,
        status: Delivery,
        from_me: bool,
        kind: ChatKind,
    ) -> Delivery {
        let off = self
            .privacy
            .by_account
            .get(account)
            .is_some_and(|privacy| privacy.receipts_off);
        display_delivery(status, from_me, kind, off)
    }

    /// The rows for `account`: one per category, with the values it takes.
    pub(crate) fn privacy_section(
        &self,
        account: &AccountId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let empty = AccountPrivacy::default();
        let privacy = self.privacy.by_account.get(account).unwrap_or(&empty);
        let snapshot = &privacy.snapshot;
        let connected = self.connected(account);
        let editable = connected && snapshot.editable();
        let note = if snapshot.fetch_failed {
            Some(translated(
                locale,
                "Could not load your account privacy. Trying again when Chirpy reconnects.",
            ))
        } else if !connected {
            Some(translated(
                locale,
                "Connect to WhatsApp to change your account privacy.",
            ))
        } else if !snapshot.loaded {
            Some(translated(locale, "Loading your account privacy…"))
        } else {
            None
        };
        v_flex()
            .gap(px(8.))
            .child(
                div()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(translated(locale, "Account privacy")),
            )
            .children(note.map(|note| {
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(note)
            }))
            .children(PrivacyKind::ALL.into_iter().filter_map(|kind| {
                let current = snapshot.get(kind)?;
                let pending = snapshot.pending(kind);
                let mut hint = kind.hint(locale).into_owned();
                // The people an Except list leaves out are chosen on the phone.
                if current == PrivacyChoice::Except {
                    if !hint.is_empty() {
                        hint.push(' ');
                    }
                    hint.push_str(&translated(locale, "Change who is excluded on your phone."));
                }
                let live = editable && !pending;
                Some(
                    h_flex()
                        .gap(px(12.))
                        .items_center()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(kind.label(locale).into_owned())
                                .when(!hint.is_empty(), |text| {
                                    text.child(
                                        div()
                                            .text_size(size::meta())
                                            .text_color(tokens.muted_foreground)
                                            .child(hint),
                                    )
                                }),
                        )
                        .child(
                            h_flex()
                                .gap(px(6.))
                                .when(!live, |choices| choices.opacity(0.6))
                                .children(
                                    // The value the account holds is shown even
                                    // when it is one the picker does not offer.
                                    std::iter::once(current)
                                        .filter(|current| !kind.choices().contains(current))
                                        .chain(kind.choices().iter().copied())
                                        .map(|choice| {
                                            let account = account.clone();
                                            let offered = kind.choices().contains(&choice);
                                            let look = if choice == current {
                                                Look::Primary
                                            } else {
                                                Look::Plain
                                            };
                                            button(
                                                SharedString::from(format!(
                                                    "privacy-{}-{}-{choice:?}",
                                                    account.as_str(),
                                                    kind.wire_name()
                                                )),
                                                choice.label(locale).into_owned().into(),
                                                look,
                                                tokens,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _: &ClickEvent, _, cx| {
                                                    if offered {
                                                        this.set_privacy(&account, kind, choice);
                                                        cx.notify();
                                                    }
                                                }),
                                            )
                                        }),
                                ),
                        ),
                )
            }))
            .into_any_element()
    }

    /// Writes one category on the phone: only while connected, with a
    /// snapshot to write against and no other write of the category in flight.
    fn set_privacy(&mut self, account: &AccountId, kind: PrivacyKind, choice: PrivacyChoice) {
        if !self.connected(account) {
            return;
        }
        let Some(privacy) = self.privacy.by_account.get_mut(account) else {
            return;
        };
        if privacy.snapshot.editable() && privacy.snapshot.begin_set(kind, choice) {
            self.manager
                .send(account, Command::SetAccountPrivacy { kind, choice });
        }
    }
}
