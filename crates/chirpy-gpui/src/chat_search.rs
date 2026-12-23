//! Searching inside the open chat: a bar under the header with a search
//! field and the matches in this chat's archive, newest first. A match
//! takes the conversation to its message, loading older history toward it
//! when it is not on screen yet.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement as _, Styled, Subscription, Window, div,
};
use gpui_component::input::{Escape, Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{AccountId, Message};
use chirpy_core::util::{self, Date};

use crate::conversation::Thread;
use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Reachable as _, icon_of, one_line, translated};

/// One day of the picker.
fn day_cell() -> gpui::Pixels {
    px(32.)
}

/// How many matches the list shows tall before it scrolls.
const LIST_HEIGHT: f32 = 260.;

/// The open chat's search.
pub(crate) struct ChatSearch {
    input: Entity<InputState>,
    /// The matches of `asked`, newest first.
    hits: Vec<Message>,
    /// The archive held more than `hits` carries.
    truncated: bool,
    /// The query the matches answer, and the one last sent.
    asked: String,
    /// The day the matches are limited to, and the Unix-second range last
    /// sent for it.
    day: Option<Date>,
    asked_range: Option<(i64, i64)>,
    /// The month the day picker shows, while it is open.
    calendar: Option<Date>,
    /// Frames to wait before the field takes focus: it must have been drawn
    /// once, or the window gives focus back to the shell.
    focus_in: u8,
    _subscription: Subscription,
}

impl Shell {
    /// Opens the search bar, or closes it when it is open.
    pub(crate) fn toggle_chat_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = translated(self.locale, "Search in this chat");
        let Some(thread) = &mut self.thread else {
            return;
        };
        if thread.search.take().is_some() {
            thread
                .composer
                .update(cx, |composer, cx| composer.focus(window, cx));
            cx.notify();
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.ask_chat_search(cx);
            }
        });
        thread.search = Some(ChatSearch {
            input,
            focus_in: 2,
            hits: Vec::new(),
            truncated: false,
            asked: String::new(),
            day: None,
            asked_range: None,
            calendar: None,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Puts the cursor in a search field that was just opened.
    pub(crate) fn focus_chat_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = self
            .thread
            .as_mut()
            .and_then(|thread| thread.search.as_mut())
        else {
            return;
        };
        match search.focus_in {
            0 => {}
            1 => {
                search.focus_in = 0;
                search.input.update(cx, |input, cx| input.focus(window, cx));
            }
            frames => {
                search.focus_in = frames - 1;
                cx.notify();
            }
        }
    }

    /// Sends the field's text and day to the chat's number, or empties the
    /// list when there is neither.
    fn ask_chat_search(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        let Some(search) = &mut thread.search else {
            return;
        };
        let query = search.input.read(cx).value().trim().to_owned();
        let range = search.day.and_then(util::day_bounds);
        if query == search.asked && range == search.asked_range {
            return;
        }
        search.asked = query.clone();
        search.asked_range = range;
        if query.is_empty() && range.is_none() {
            search.hits.clear();
            search.truncated = false;
        } else {
            let key = thread.key.clone();
            self.manager.send_in_chat(
                &key,
                Command::SearchChatMessages {
                    chat: key.chat.clone(),
                    query,
                    from: range.map(|(from, _)| from),
                    until: range.map(|(_, until)| until),
                },
            );
        }
        cx.notify();
    }

    /// Picks the day to search (a second pick of the same day clears it), or
    /// clears the filter.
    fn set_search_day(&mut self, day: Option<Date>, cx: &mut Context<Self>) {
        if let Some(search) = self
            .thread
            .as_mut()
            .and_then(|thread| thread.search.as_mut())
        {
            search.day = day;
            search.calendar = None;
        }
        self.ask_chat_search(cx);
        cx.notify();
    }

    /// Escape folds the day picker, then the day filter, then the search.
    pub(crate) fn escape_chat_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = self
            .thread
            .as_mut()
            .and_then(|thread| thread.search.as_mut());
        match search {
            Some(search) if search.calendar.is_some() => search.calendar = None,
            Some(search) if search.day.is_some() => {
                self.set_search_day(None, cx);
                return;
            }
            _ => return self.toggle_chat_search(window, cx),
        }
        cx.notify();
    }

    /// Keeps the matches the chat on screen asked for; an answer to an
    /// earlier query is let go.
    pub(crate) fn follow_chat_search(&mut self, account: &AccountId, event: &Event) {
        let Event::ChatHits {
            chat,
            query,
            from,
            until,
            messages,
            truncated,
        } = event
        else {
            return;
        };
        if let Some(thread) = &mut self.thread
            && &thread.key.account == account
            && &thread.key.chat == chat
            && let Some(search) = &mut thread.search
            && &search.asked == query
            && search.asked_range == from.zip(*until)
        {
            search.hits = messages.clone();
            search.truncated = *truncated;
        }
    }

    /// The calendar button beside the field: lit while a day is picked or
    /// the picker is open.
    fn day_button(
        &self,
        search: &ChatSearch,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lit = search.day.is_some() || search.calendar.is_some();
        let colour = if lit {
            tokens.accent
        } else {
            tokens.muted_foreground
        };
        div()
            .id("chat-search-day")
            .p(px(6.))
            .rounded(size::radius())
            .reachable(tokens)
            .labelled(translated(self.locale, "Filter by date"))
            .cursor_pointer()
            .hover(|style| style.bg(tokens.muted))
            .child(icon_of(IconName::Calendar, colour))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if let Some(search) = this
                    .thread
                    .as_mut()
                    .and_then(|thread| thread.search.as_mut())
                {
                    search.calendar = match search.calendar {
                        Some(_) => None,
                        None => Some(search.day.unwrap_or_else(util::today).first_of_month()),
                    };
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The picked day as a chip, with a way to clear it.
    fn day_chip(&self, day: Date, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .gap(px(6.))
            .items_center()
            .child(
                div()
                    .px(px(8.))
                    .py(px(2.))
                    .rounded_full()
                    .bg(tokens.muted)
                    .text_size(size::meta())
                    .child(util::long_date(self.locale, day)),
            )
            .child(
                div()
                    .id("chat-search-day-clear")
                    .p(px(4.))
                    .rounded_full()
                    .reachable(tokens)
                    .labelled(translated(self.locale, "Clear the day filter"))
                    .cursor_pointer()
                    .child(icon_of(IconName::X, tokens.muted_foreground))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.set_search_day(None, cx)),
                    ),
            )
            .into_any_element()
    }

    /// A month of days, Monday first. A day in the future has nothing to
    /// find, so it cannot be picked.
    fn day_picker(
        &self,
        month: Date,
        picked: Option<Date>,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let today = util::today();
        let latest = (month.year(), month.month()) >= (today.year(), today.month());
        let step = |id: &'static str, icon: IconName, label: &'static str, direction: i32| {
            div()
                .id(id)
                .p(px(4.))
                .rounded_full()
                .reachable(tokens)
                .labelled(translated(locale, label))
                .cursor_pointer()
                .child(icon_of(icon, tokens.muted_foreground))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(search) = this
                        .thread
                        .as_mut()
                        .and_then(|thread| thread.search.as_mut())
                        && let Some(shown) = search.calendar
                    {
                        search.calendar = Some(util::month_step(shown, direction));
                    }
                    cx.notify();
                }))
        };
        let lead =
            usize::try_from(month.first_of_month().weekday().to_monday_zero_offset()).unwrap_or(0);
        let mut cells: Vec<AnyElement> = (0..lead)
            .map(|_| div().size(day_cell()).into_any_element())
            .collect();
        for number in 1..=month.days_in_month() {
            let Ok(date) = Date::new(month.year(), month.month(), number) else {
                continue;
            };
            let future = date > today;
            let selected = picked == Some(date);
            let cell = div()
                .id(("chat-search-pick", usize::try_from(number).unwrap_or(0)))
                .size(day_cell())
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .text_size(size::meta())
                .when(selected, |cell| {
                    cell.bg(tokens.accent).text_color(tokens.accent_foreground)
                })
                .when(!selected && date == today, |cell| {
                    cell.border_1().border_color(tokens.border)
                })
                .when(future, |cell| cell.text_color(tokens.muted_foreground))
                .child(number.to_string());
            cells.push(if future {
                cell.into_any_element()
            } else {
                cell.reachable(tokens)
                    .labelled(util::long_date(locale, date).into())
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        // A second click on the picked day clears it.
                        this.set_search_day((!selected).then_some(date), cx)
                    }))
                    .into_any_element()
            });
        }
        let mut grid = v_flex().gap(px(2.)).child(h_flex().children(
            util::weekday_headings(locale).into_iter().map(|name| {
                div()
                    .w(day_cell())
                    .flex()
                    .justify_center()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(name)
            }),
        ));
        while !cells.is_empty() {
            let rest = cells.split_off(cells.len().min(7));
            grid = grid.child(h_flex().children(std::mem::replace(&mut cells, rest)));
        }
        v_flex()
            .id("chat-search-calendar")
            .w(day_cell() * 7.)
            .gap(px(4.))
            .child(
                h_flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(util::month_heading(locale, month)),
                    )
                    .child(step(
                        "chat-search-previous-month",
                        IconName::ChevronLeft,
                        "Previous month",
                        -1,
                    ))
                    .when(!latest, |row| {
                        row.child(step(
                            "chat-search-next-month",
                            IconName::ChevronRight,
                            "Next month",
                            1,
                        ))
                    }),
            )
            .child(grid)
            .into_any_element()
    }

    /// The bar and its matches, under the header while the search is open.
    pub(crate) fn chat_search_bar(
        &self,
        thread: &Thread,
        group: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let search = thread.search.as_ref()?;
        let store = self.manager.store();
        let account = &thread.key.account;
        let rows = search
            .hits
            .iter()
            .enumerate()
            .map(|(index, hit)| {
                let who = if hit.from_me {
                    translated(self.locale, "You").to_string()
                } else if group {
                    store
                        .person_name(account, &hit.sender, hit.sender_name.as_deref())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let when = chirpy_core::util::chat_stamp(self.locale, hit.timestamp);
                let id = hit.id.clone();
                let text = one_line(&chirpy_core::text_markup::plain(
                    &hit.summary_in(self.locale),
                    &[],
                ));
                v_flex()
                    .id(("chat-hit", index))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .reachable(tokens)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(if who.is_empty() {
                                when
                            } else {
                                format!("{who} · {when}")
                            }),
                    )
                    .child(div().truncate().child(text))
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to_message(&id, cx)),
                    )
            })
            .collect::<Vec<_>>();
        let note = if search.asked.is_empty() && search.asked_range.is_none() {
            None
        } else if search.hits.is_empty() {
            Some(translated(self.locale, "No messages found"))
        } else if search.truncated {
            Some(translated(
                self.locale,
                "Showing only the newest matches. Type more to narrow them down.",
            ))
        } else {
            None
        };
        Some(
            v_flex()
                .id("chat-search")
                .flex_shrink_0()
                .px(px(16.))
                .py(px(8.))
                .gap(px(6.))
                .border_b_1()
                .border_color(tokens.border)
                .on_action(
                    cx.listener(|this, _: &Escape, window, cx| this.escape_chat_search(window, cx)),
                )
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(self.day_button(search, tokens, cx))
                        .child(div().flex_1().child(Input::new(&search.input)))
                        .child(
                            div()
                                .id("chat-search-close")
                                .px(px(6.))
                                .reachable(tokens)
                                .labelled(translated(self.locale, "Close search"))
                                .cursor_pointer()
                                .text_color(tokens.muted_foreground)
                                .child("✕")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.toggle_chat_search(window, cx)
                                })),
                        ),
                )
                .when_some(search.day, |column, day| {
                    column.child(self.day_chip(day, tokens, cx))
                })
                .when_some(search.calendar, |column, month| {
                    column.child(self.day_picker(month, search.day, tokens, cx))
                })
                .when(!search.hits.is_empty(), |column| {
                    column.child(
                        v_flex()
                            .id("chat-search-hits")
                            .max_h(px(LIST_HEIGHT))
                            .overflow_y_scroll()
                            .children(rows),
                    )
                })
                .when_some(note, |column, note| {
                    column.child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(note),
                    )
                })
                .into_any_element(),
        )
    }
}
