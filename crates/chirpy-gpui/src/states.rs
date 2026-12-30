//! What the window says when something is wrong or nothing is there yet:
//! the welcome before any number is linked, and a banner over the chat list
//! for each number that is offline, unlinked, refused, receiving its history
//! or whose phone has been away for days.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, div,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::LinkStatus;
use chirpy_core::i18n;
use chirpy_core::model::AccountId;
use chirpy_core::store::{PhoneAway, Selection};

use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, icon_of, translated};

/// What is wrong with one number, the worst first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// The worker gave up, in its own words: a version WhatsApp refuses, a
    /// ban, a lost archive key.
    Failed(String),
    /// The phone ended the link, or the number waits to be linked again.
    Unlinked,
    /// The connection dropped and the worker is reconnecting.
    Offline,
    /// The phone is sending the number's history, this far if it said.
    Syncing(Option<u32>),
    /// The phone has not been heard from for this many days.
    PhoneAway(i64),
}

/// What is wrong with a number whose link is `link`. `linking` says the
/// number is in the linking flow now, where an unlinked state is expected.
pub(crate) fn trouble(link: &LinkStatus, away: PhoneAway, linking: bool) -> Option<Trouble> {
    match link {
        LinkStatus::Failed(reason) => Some(Trouble::Failed(reason.clone())),
        LinkStatus::LoggedOut => Some(Trouble::Unlinked),
        LinkStatus::Unlinked { .. } if !linking => Some(Trouble::Unlinked),
        LinkStatus::Disconnected { .. } => Some(Trouble::Offline),
        _ => match away {
            PhoneAway::Days(days) => Some(Trouble::PhoneAway(days)),
            PhoneAway::Fine => None,
        },
    }
}

/// `found` with a history sync counted: it shows unless the number has
/// stopped or dropped, and ahead of a phone that has only gone quiet.
fn with_sync(found: Option<Trouble>, syncing: Option<Option<u32>>) -> Option<Trouble> {
    match (found, syncing) {
        (None | Some(Trouble::PhoneAway(_)), Some(percent)) => Some(Trouble::Syncing(percent)),
        (found, _) => found,
    }
}

impl Shell {
    /// Keeps which numbers are receiving their history and how far along
    /// each is, and says when one has it all.
    pub(crate) fn follow_sync(
        &mut self,
        account: &AccountId,
        event: &chirpy_core::backend::Event,
        cx: &mut Context<Self>,
    ) {
        use chirpy_core::backend::Event;
        match event {
            Event::Syncing(true) => {
                self.syncing.entry(account.clone()).or_insert(None);
            }
            Event::Syncing(false) => {
                if self.syncing.remove(account).is_some() {
                    self.toast(translated(self.locale, "History loaded"), cx);
                }
            }
            Event::SyncProgress(percent) => {
                if let Some(known) = self.syncing.get_mut(account) {
                    *known = Some(*percent);
                }
            }
            _ => {}
        }
    }

    /// Asks before an unreadable archive is set aside.
    pub(crate) fn start_over_panel(
        &self,
        account: &AccountId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let account = account.clone();
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(self.locale, "Start over?")),
            )
            .child(div().text_color(tokens.muted_foreground).child(translated(
                self.locale,
                "Chirpy keeps your unreadable archive as a separate file, creates a new one, and asks you to link again. Linking again brings back only the recent history your phone sends.",
            )))
            .child(div().text_color(tokens.muted_foreground).child(translated(
                self.locale,
                "If you can restore the original keyring instead, choose Cancel and Try again: nothing is lost that way.",
            )))
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "start-over-cancel",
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
                            "start-over-go",
                            translated(self.locale, "Start over"),
                            Look::Danger,
                            tokens,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.manager
                                    .send(&account, chirpy_core::backend::Command::StartOverArchive);
                                this.overlay = None;
                                cx.notify();
                            },
                        )),
                    ),
            )
            .into_any_element()
    }

    /// The numbers the list shows and what is wrong with each.
    fn troubles(&self) -> Vec<(AccountId, Trouble)> {
        let store = self.store();
        let now = chirpy_core::util::now();
        let linking = self.linking.as_ref().map(|linking| &linking.account);
        let shown = |id: &AccountId| match &self.selection {
            Selection::Account { id: shown, .. } => shown == id,
            Selection::Label(label) => &label.account == id,
            Selection::Inbox | Selection::Mentions => {
                self.inbox_number.as_ref().is_none_or(|only| only == id)
            }
        };
        store
            .accounts()
            .filter(|(id, _)| shown(id))
            .filter_map(|(id, state)| {
                let found = trouble(&state.link, store.phone_away(id, now), linking == Some(id));
                with_sync(found, self.syncing.get(id).copied()).map(|found| (id.clone(), found))
            })
            .collect()
    }

    /// A banner for each number in view that has trouble.
    pub(crate) fn trouble_banners(
        &self,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The expanded sidebar already says a phone has gone quiet under
        // its number, with a dot on the avatar; saying it again over the
        // list is noise. A railed sidebar has no room for it, so the list
        // carries it then.
        let troubles: Vec<_> = self
            .troubles()
            .into_iter()
            .filter(|(_, found)| self.fit.rail || !matches!(found, Trouble::PhoneAway(_)))
            .collect();
        if troubles.is_empty() {
            return None;
        }
        let roster = self.manager.roster();
        let mut column = v_flex().flex_shrink_0().gap(px(6.)).px(px(8.)).pb(px(8.));
        for (account, found) in troubles {
            let number = roster
                .profile(&account)
                .map(|profile| self.account_name(profile))
                .unwrap_or_default();
            let (icon, text) = match &found {
                Trouble::Failed(reason) => (IconName::CircleX, reason.clone()),
                Trouble::Unlinked => (
                    IconName::Unlink,
                    translated(
                        self.locale,
                        "Unlinked from the phone. Link it again to get its chats.",
                    )
                    .to_string(),
                ),
                Trouble::Offline => (
                    IconName::WifiOff,
                    translated(self.locale, "Offline. Reconnecting…").to_string(),
                ),
                Trouble::Syncing(_) => (
                    IconName::RefreshCw,
                    translated(self.locale, "Loading chat history…").to_string(),
                ),
                Trouble::PhoneAway(days) => (
                    IconName::Smartphone,
                    i18n::fill(
                        &i18n::ngettext(
                            self.locale,
                            "Phone not heard from for {n} day",
                            "Phone not heard from for {n} days",
                            *days as u32,
                        ),
                        &[("n", &days.to_string())],
                    ),
                ),
            };
            let relink = (found == Trouble::Unlinked).then(|| account.clone());
            // A number that dropped or gave up can be tried again now; one
            // whose archive key is gone can start over instead.
            let retry =
                matches!(found, Trouble::Offline | Trouble::Failed(_)).then(|| account.clone());
            let start_over = matches!(&found, Trouble::Failed(reason)
                if chirpy_core::backend::archive_key_lost(self.locale, reason))
            .then(|| account.clone());
            let again = |id: &str, label: SharedString| {
                let retry = retry.clone();
                div()
                    .id(SharedString::from(format!("{id}-{}", account.as_str())))
                    .flex_shrink_0()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.accent)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(account) = &retry {
                            this.manager
                                .send(account, chirpy_core::backend::Command::Reconnect);
                        }
                        cx.notify();
                    }))
            };
            let tone = match found {
                Trouble::Syncing(_) => tokens.accent,
                _ => tokens.warning,
            };
            // A number that failed or was unlinked has stopped and asks for
            // the reader; the others only wait, so they take one thin line
            // and leave the list its room.
            if !matches!(found, Trouble::Failed(_) | Trouble::Unlinked) {
                column = column.child(
                    h_flex()
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(size::radius())
                        .bg(tone.opacity(0.12))
                        .text_size(size::meta())
                        .child(icon_of(icon, tone))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(format!("{number} · {text}")),
                        )
                        .when(found == Trouble::Offline, |line| {
                            line.child(again("retry", translated(self.locale, "Retry")))
                        })
                        // How far along, where a long name cannot cut it off.
                        .when_some(
                            match found {
                                Trouble::Syncing(percent) => percent,
                                _ => None,
                            },
                            |line, percent| {
                                line.child(div().flex_shrink_0().child(format!("{percent}%")))
                            },
                        ),
                );
                continue;
            }
            let failed = matches!(found, Trouble::Failed(_));
            let tone = tokens.danger;
            column = column.child(
                v_flex()
                    .gap(px(6.))
                    .p(px(10.))
                    .rounded(size::radius())
                    .border_1()
                    .border_color(tone)
                    .text_size(size::meta())
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .items_start()
                            .child(icon_of(icon, tone))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child(number))
                                    .child(div().text_color(tokens.muted_foreground).child(text)),
                            ),
                    )
                    .when(failed, |banner| {
                        banner.child(
                            h_flex()
                                .gap(px(12.))
                                .child(again("try-again", translated(self.locale, "Try again")))
                                .when_some(start_over.clone(), |row, account| {
                                    row.child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "start-over-{}",
                                                account.as_str()
                                            )))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(tokens.danger)
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .child(translated(self.locale, "Start over…"))
                                            .on_click(cx.listener(
                                                move |this, _: &ClickEvent, _, cx| {
                                                    this.overlay =
                                                        Some(crate::shell::Overlay::StartOver(
                                                            account.clone(),
                                                        ));
                                                    cx.notify();
                                                },
                                            )),
                                    )
                                }),
                        )
                    })
                    .when_some(relink, |banner, account| {
                        banner.child(
                            button(
                                SharedString::from(format!("relink-{}", account.as_str())),
                                translated(self.locale, "Link again"),
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, window, cx| {
                                    this.relink(account.clone(), window, cx)
                                },
                            )),
                        )
                    }),
            );
        }
        Some(column.into_any_element())
    }

    /// The window before any number is linked: what Chirpy is, and the one
    /// thing to do.
    pub(crate) fn welcome(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let point = |icon: IconName, text: SharedString| {
            h_flex()
                .w_full()
                .gap(px(10.))
                .items_start()
                .child(icon_of(icon, tokens.accent))
                .child(div().flex_1().min_w_0().child(text))
        };
        v_flex()
            .id("welcome")
            .flex_1()
            .h_full()
            .items_center()
            .justify_center()
            .child(
                v_flex()
                    .w(px(440.))
                    .gap(px(16.))
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(translated(self.locale, "Welcome to Chirpy")),
                    )
                    .child(point(
                        IconName::MessageCircle,
                        translated(
                            self.locale,
                            "Your WhatsApp chats in a small native window, read and written by hand.",
                        ),
                    ))
                    .child(point(
                        IconName::Users,
                        translated(
                            self.locale,
                            "Link several numbers and read them in one inbox. Each reply goes from the number that owns the chat.",
                        ),
                    ))
                    .child(point(
                        IconName::Lock,
                        translated(
                            self.locale,
                            "Your chats stay on this computer, encrypted. No account, no server of ours, no tracking.",
                        ),
                    ))
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(translated(
                                self.locale,
                                "Chirpy is an unofficial client for WhatsApp accounts. It is not affiliated with Meta.",
                            )),
                    )
                    .child(
                        button(
                            "welcome-link",
                            translated(self.locale, "Link a number"),
                            Look::Primary,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.start_linking(window, cx)
                        })),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unlinked() -> LinkStatus {
        LinkStatus::Unlinked {
            qr: None,
            pair_code: None,
            pairing_phone: None,
        }
    }

    #[test]
    fn the_worst_trouble_shows_and_a_link_in_progress_is_none() {
        let away = PhoneAway::Days(9);
        let failed = LinkStatus::Failed("WhatsApp rejected this version".into());
        assert_eq!(
            trouble(&failed, away, false),
            Some(Trouble::Failed("WhatsApp rejected this version".into()))
        );
        assert_eq!(
            trouble(&LinkStatus::LoggedOut, away, false),
            Some(Trouble::Unlinked)
        );
        assert_eq!(trouble(&unlinked(), away, false), Some(Trouble::Unlinked));
        assert_eq!(trouble(&unlinked(), PhoneAway::Fine, true), None);
        let dropped = LinkStatus::Disconnected {
            reason: "network".into(),
        };
        assert_eq!(trouble(&dropped, away, false), Some(Trouble::Offline));
        assert_eq!(
            trouble(&LinkStatus::Connected, away, false),
            Some(Trouble::PhoneAway(9))
        );
        assert_eq!(
            trouble(&LinkStatus::Connected, PhoneAway::Fine, false),
            None
        );
        assert_eq!(
            trouble(&LinkStatus::Connecting, PhoneAway::Fine, false),
            None
        );
    }

    #[test]
    fn a_history_sync_shows_unless_the_number_stopped_or_dropped() {
        let syncing = Some(Some(42));
        assert_eq!(with_sync(None, syncing), Some(Trouble::Syncing(Some(42))));
        assert_eq!(
            with_sync(Some(Trouble::PhoneAway(9)), Some(None)),
            Some(Trouble::Syncing(None)),
            "ahead of a phone that has only gone quiet"
        );
        assert_eq!(
            with_sync(Some(Trouble::Offline), syncing),
            Some(Trouble::Offline)
        );
        assert_eq!(
            with_sync(Some(Trouble::Unlinked), syncing),
            Some(Trouble::Unlinked)
        );
        assert_eq!(with_sync(None, None), None);
    }
}
