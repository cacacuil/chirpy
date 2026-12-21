//! The chat list's inbox: its tabs (Unread · Mentions · All), the number
//! filter, the day groups between its chats, and the keys that step to the
//! next unread chat.
//!
//! Which chats a tab shows is the store's answer ([`Store::inbox`]); this
//! module only lays it out and keeps the list's rows in step with it.

use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div,
};
use gpui_component::h_flex;

use chirpy_core::model::AccountId;
use chirpy_core::store::{ChatKey, InboxTab, Recency, Selection, Store, recency};

use crate::scale::px;
use crate::shell::{NextUnread, PreviousUnread, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Reachable as _, count_text, translated};

/// One row of the chat list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    /// The heading of a day group.
    Day(Recency),
    /// A chat.
    Chat(ChatKey),
}

/// The list's rows for `keys`: with a heading before each day group when
/// `grouped` (lists in time order), else the chats alone.
pub(crate) fn entries(keys: Vec<ChatKey>, grouped: bool, store: &Store, now: i64) -> Vec<Entry> {
    let mut rows = Vec::with_capacity(keys.len() + 3);
    let mut last = None;
    for key in keys {
        if grouped {
            let day = store
                .chat(&key)
                .map_or(Recency::Earlier, |chat| recency(chat.last_activity, now));
            if last != Some(day) {
                rows.push(Entry::Day(day));
                last = Some(day);
            }
        }
        rows.push(Entry::Chat(key));
    }
    rows
}

/// The rows of `old` that changed to become `new`, and how many rows take
/// their place: what is shared at both ends keeps its place in the list, so
/// a new message moving one chat up does not scroll the reader away.
pub(crate) fn changed<T: PartialEq>(old: &[T], new: &[T]) -> (Range<usize>, usize) {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let room = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    (prefix..old.len() - suffix, new.len() - prefix - suffix)
}

impl Shell {
    /// The inbox tab on screen, if the inbox or mentions are.
    pub(crate) fn inbox_tab(&self) -> Option<InboxTab> {
        match self.selection {
            Selection::Inbox if self.inbox_unread => Some(InboxTab::Unread),
            Selection::Inbox => Some(InboxTab::All),
            Selection::Mentions => Some(InboxTab::Mentions),
            _ => None,
        }
    }

    /// The chats the list shows, in its order.
    pub(crate) fn listed(&self) -> Vec<ChatKey> {
        let store = self.manager.store();
        match self.inbox_tab() {
            Some(tab) => store.inbox(tab, self.inbox_number.as_ref(), self.open_key()),
            None => store.chats(&self.selection),
        }
    }

    /// Brings the list's rows in step with the store, keeping its scroll.
    pub(crate) fn sync_rows(&mut self) {
        let now = chirpy_core::util::now();
        let grouped = self.inbox_tab().is_some();
        let rows = entries(self.listed(), grouped, self.manager.store(), now);
        if rows != self.entries {
            let (range, count) = changed(&self.entries, &rows);
            self.rows.splice(range, count);
            self.entries = rows;
        }
        if self.reveal_open {
            self.reveal_open = false;
            let open = self.open_key().cloned().map(Entry::Chat);
            if let Some(at) = open.and_then(|open| self.entries.iter().position(|e| e == &open)) {
                self.rows.scroll_to_reveal_item(at);
            }
        }
    }

    /// Starts the list again from its top, for a new selection or filter.
    pub(crate) fn restart_rows(&mut self) {
        self.rows.reset(0);
        self.entries.clear();
    }

    fn set_tab(&mut self, tab: InboxTab, cx: &mut Context<Self>) {
        self.inbox_unread = tab == InboxTab::Unread;
        let selection = match tab {
            InboxTab::Mentions => Selection::Mentions,
            InboxTab::Unread | InboxTab::All => Selection::Inbox,
        };
        self.select(selection, cx);
        self.restart_rows();
    }

    fn set_number(&mut self, number: Option<AccountId>, cx: &mut Context<Self>) {
        if self.inbox_number != number {
            self.inbox_number = number;
            self.restart_rows();
            cx.notify();
        }
    }

    pub(crate) fn next_unread(
        &mut self,
        _: &NextUnread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_unread(true, window, cx);
    }

    pub(crate) fn previous_unread(
        &mut self,
        _: &PreviousUnread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_unread(false, window, cx);
    }

    /// Opens the next unread chat in the list, or else in the whole inbox,
    /// so every unread chat on every number is a key press away.
    fn step_unread(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.manager.store();
        let open = self.open_key().cloned();
        let here = store.next_unread(&self.listed(), open.as_ref(), forward);
        let next = match here {
            Some(next) => next,
            None => {
                let inbox = store.inbox(InboxTab::All, None, None);
                let Some(next) = store.next_unread(&inbox, open.as_ref(), forward) else {
                    return;
                };
                self.inbox_unread = false;
                self.inbox_number = None;
                self.select(Selection::Inbox, cx);
                self.restart_rows();
                next
            }
        };
        self.open_chat(next, window, cx);
        self.reveal_open = true;
        cx.notify();
    }

    /// The tabs and, with more than one number, the number filter.
    pub(crate) fn inbox_controls(
        &self,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tab = self.inbox_tab()?;
        let store = self.manager.store();
        let tabs = [
            (
                InboxTab::Unread,
                translated(self.locale, "Unread"),
                store.unread_everywhere(),
            ),
            (
                InboxTab::Mentions,
                translated(self.locale, "Mentions"),
                store.mentions_everywhere(),
            ),
            (InboxTab::All, translated(self.locale, "All"), 0),
        ];
        let mut row = h_flex().px(px(12.)).pb(px(8.)).gap(px(4.)).flex_wrap();
        for (choice, name, count) in tabs {
            row = row.child(
                pill(
                    SharedString::from(format!("tab-{choice:?}")),
                    choice == tab,
                    tokens,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_tab(choice, cx)))
                .child(name)
                .when(count > 0, |pill| pill.child(count_text(count, tokens))),
            );
        }
        let profiles: Vec<_> = self.manager.roster().shown().collect();
        // One line however many numbers there are: it scrolls sideways
        // (a wheel turned over it scrolls it too) rather than wrapping a
        // last number onto a line of its own.
        let mut numbers = h_flex()
            .id("number-filter")
            .px(px(12.))
            .pb(px(8.))
            .gap(px(4.))
            .overflow_x_scroll()
            .track_scroll(&self.number_scroll);
        if profiles.len() > 1 {
            numbers = numbers.child(
                pill("number-all".into(), self.inbox_number.is_none(), tokens)
                    .flex_shrink_0()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_number(None, cx)))
                    .child(translated(self.locale, "Every number")),
            );
            for profile in &profiles {
                let id = profile.id.clone();
                let active = self.inbox_number.as_ref() == Some(&id);
                numbers = numbers.child(
                    pill(
                        SharedString::from(format!("number-{}", id.as_str())),
                        active,
                        tokens,
                    )
                    .flex_shrink_0()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_number(Some(id.clone()), cx)
                    }))
                    .child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(tokens.tint(profile.tint)),
                    )
                    .child(self.account_name(profile)),
                );
            }
        }
        Some(
            div()
                .flex_shrink_0()
                .child(row)
                .when(profiles.len() > 1, |column| {
                    column.child(
                        div()
                            .relative()
                            .child(numbers)
                            .when(self.more_numbers_past_the_edge(), |row| {
                                row.child(edge_fade(tokens))
                            }),
                    )
                })
                .into_any_element(),
        )
    }

    /// Whether the row of numbers runs on past its right edge. The handle
    /// reads the frame before, which a scroll redraws.
    fn more_numbers_past_the_edge(&self) -> bool {
        let hidden = self.number_scroll.max_offset().x;
        hidden > px(0.) && self.number_scroll.offset().x > -hidden + px(1.)
    }

    /// One row of the chat list: a day heading or a chat.
    pub(crate) fn chat_list_entry(
        &self,
        index: usize,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.entries.get(index) {
            Some(Entry::Chat(key)) => self.chat_list_row(key.clone(), tokens, cx),
            Some(Entry::Day(day)) => div()
                .px(px(8.))
                .pt(px(if index == 0 { 0. } else { 10. }))
                .pb(px(4.))
                .text_size(size::meta())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.muted_foreground)
                .child(match day {
                    Recency::Today => translated(self.locale, "Today"),
                    Recency::Yesterday => translated(self.locale, "Yesterday"),
                    Recency::Earlier => translated(self.locale, "Earlier"),
                })
                .into_any_element(),
            None => div().into_any_element(),
        }
    }
}

/// A small rounded toggle, lit when `active`.
pub(crate) fn pill(id: SharedString, active: bool, tokens: &Tokens) -> gpui::Stateful<gpui::Div> {
    h_flex()
        .id(id)
        .gap(px(6.))
        .px(px(10.))
        .h(px(24.))
        .rounded_full()
        .border_1()
        .border_color(if active { tokens.accent } else { tokens.border })
        .when(active, |pill| pill.bg(tokens.selected))
        .text_size(size::meta())
        .hover(|style| style.bg(tokens.muted))
        .reachable_on(
            if active {
                tokens.selected
            } else {
                tokens.muted
            },
            tokens,
        )
        .cursor_pointer()
}

/// A short fade over the right end of a row that scrolls sideways, so a
/// number cut in half reads as more to come rather than a clipped label.
fn edge_fade(tokens: &Tokens) -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .right_0()
        .bottom(px(8.))
        .w(px(32.))
        .bg(gpui::linear_gradient(
            90.,
            gpui::linear_color_stop(tokens.panel.opacity(0.), 0.),
            gpui::linear_color_stop(tokens.panel, 1.),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_changed_middle_is_replaced() {
        assert_eq!(changed(&[1, 2, 3], &[1, 2, 3]), (3..3, 0));
        assert_eq!(changed(&[1, 2, 3], &[1, 9, 3]), (1..2, 1));
        // A chat moving to the top replaces the rows down to where it was.
        assert_eq!(changed(&[1, 2, 3, 4], &[3, 1, 2, 4]), (0..3, 3));
        assert_eq!(changed::<i32>(&[], &[1, 2]), (0..0, 2));
        assert_eq!(changed(&[1, 2], &[]), (0..2, 0));
        // Repeats at both ends are not counted twice.
        assert_eq!(changed(&[1, 1], &[1, 1, 1]), (2..2, 1));
    }

    #[test]
    fn day_headings_go_before_each_group_of_the_inbox() {
        let account = AccountId::from("1");
        let mut store = Store::new();
        store.add_account(account.clone());
        let now = 1_766_000_000;
        let chat = |id: &str, at: i64| {
            let mut chat = chirpy_core::model::Chat::new(id.into(), id.into());
            chat.last_activity = at;
            chat
        };
        store.apply(
            &account,
            &chirpy_core::backend::Event::Chats(vec![
                chat("a", now),
                chat("b", now - 1),
                chat("c", now - 9 * 86_400),
            ]),
        );
        let keys = store.inbox(InboxTab::All, None, None);
        let rows = entries(keys.clone(), true, &store, now);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0], Entry::Day(Recency::Today));
        assert_eq!(rows[3], Entry::Day(Recency::Earlier));
        let plain = entries(keys, false, &store, now);
        assert!(plain.iter().all(|row| matches!(row, Entry::Chat(_))));
    }
}
