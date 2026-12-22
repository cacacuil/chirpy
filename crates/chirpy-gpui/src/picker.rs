//! The panel above the composer: emoji, stickers and GIFs. The emoji tab is
//! a search box, a row of categories and one grid of every category under
//! its name, which the row jumps about in, read from
//! [`chirpy_core::emoji_set`], which stops at the newest version the bundled
//! font draws, so nothing here shows as an empty box. The other two tabs are
//! in [`crate::stickers`].

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement as _, Styled,
    Subscription, Window, div, list,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::emoji_set;

use crate::conversation::Thread;
use crate::scale::px;
use crate::sections::{FIRST_COLUMNS, Row, Sections};
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Reachable as _, icon_of, translated};

/// How long after the panel opens its search box takes the focus, once the
/// click that opened it has been dealt with.
const FOCUS_AFTER: std::time::Duration = std::time::Duration::from_millis(30);

/// The grid shows at most this many search results.
const MOST_FOUND: usize = 240;

/// An emoji's cell, and the space between cells.
const EMOJI: f32 = 36.;
const GAP: f32 = 2.;

/// A part of the emoji grid, which the category row jumps to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    /// The emoji used last.
    Recent,
    /// One of Unicode's groups.
    Group(emoji_set::Group),
}

/// The panel's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    Emoji,
    Stickers,
    Gifs,
}

/// The open panel.
pub(crate) struct Picker {
    pub(crate) tab: Tab,
    /// The emoji search.
    pub(crate) search: Entity<InputState>,
    /// The emoji used last as the panel opened: the grid does not move
    /// under the pointer as emoji are picked.
    pub(crate) recent: Vec<&'static str>,
    pub(crate) emoji_grid: Sections,
    /// The skin tones show in place of the categories, to choose one.
    pub(crate) toning: bool,
    /// The sticker search, and what the archive listed once asked.
    pub(crate) sticker_search: Entity<InputState>,
    pub(crate) stickers: Option<crate::stickers::Stickers>,
    pub(crate) shelf: crate::stickers::Shelf,
    pub(crate) sticker_grid: Sections,
    /// The Add page's fields: a pack's name, and a link to import.
    pub(crate) pack_name: Entity<InputState>,
    pub(crate) link: Entity<InputState>,
    /// The sticker tile under the pointer, which plays.
    pub(crate) hovered: Option<std::path::PathBuf>,
    /// An import that has not answered yet.
    pub(crate) importing: bool,
    /// The name of a pack just made, to open once it is listed.
    pub(crate) pack_created: Option<String>,
    /// The pack whose removal waits for a second click.
    pub(crate) confirm_remove: Option<std::path::PathBuf>,
    /// The GIF search, the key box that replaces it while there is no key,
    /// and the search's results.
    pub(crate) gif_search: Entity<InputState>,
    pub(crate) key_field: Entity<InputState>,
    pub(crate) gifs: crate::stickers::Gifs,
    /// The message a pick reacts to, when the panel was opened from a
    /// reaction bar's +; otherwise a pick goes into the composer.
    pub(crate) reacting_to: Option<String>,
    _subscriptions: Vec<Subscription>,
}

/// What a category's button shows.
fn glyph(section: Section) -> &'static str {
    match section {
        Section::Recent => "🕘",
        Section::Group(emoji_set::Group::SmileysAndEmotion) => "😀",
        Section::Group(emoji_set::Group::PeopleAndBody) => "👋",
        Section::Group(emoji_set::Group::AnimalsAndNature) => "🐻",
        Section::Group(emoji_set::Group::FoodAndDrink) => "🍔",
        Section::Group(emoji_set::Group::TravelAndPlaces) => "✈️",
        Section::Group(emoji_set::Group::Activities) => "⚽",
        Section::Group(emoji_set::Group::Objects) => "💡",
        Section::Group(emoji_set::Group::Symbols) => "🔣",
        Section::Group(emoji_set::Group::Flags) => "🏁",
    }
}

impl Shell {
    fn section_name(&self, section: Section) -> SharedString {
        let locale = self.locale;
        match section {
            Section::Recent => translated(locale, "Recent"),
            Section::Group(group) => match group {
                emoji_set::Group::SmileysAndEmotion => translated(locale, "Smileys & Emotion"),
                emoji_set::Group::PeopleAndBody => translated(locale, "People & Body"),
                emoji_set::Group::AnimalsAndNature => translated(locale, "Animals & Nature"),
                emoji_set::Group::FoodAndDrink => translated(locale, "Food & Drink"),
                emoji_set::Group::TravelAndPlaces => translated(locale, "Travel & Places"),
                emoji_set::Group::Activities => translated(locale, "Activities"),
                emoji_set::Group::Objects => translated(locale, "Objects"),
                emoji_set::Group::Symbols => translated(locale, "Symbols"),
                emoji_set::Group::Flags => translated(locale, "Flags"),
            },
        }
    }

    /// Opens or closes the panel of the chat on screen.
    pub(crate) fn toggle_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.locale;
        let recent = emoji_set::usable_recent(&self.prefs.recent_emoji);
        let Some(thread) = &mut self.thread else {
            return;
        };
        if thread.picker.take().is_some() {
            thread
                .composer
                .update(cx, |composer, cx| composer.focus(window, cx));
            cx.notify();
            return;
        }
        let field = |placeholder: SharedString, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let search = field(translated(locale, "Search emoji"), window, cx);
        let sticker_search = field(
            translated(locale, "Search by emoji, word, or pack"),
            window,
            cx,
        );
        let gif_search = field(translated(locale, "Search GIFs via GIPHY"), window, cx);
        let key_field = field(translated(locale, "GIPHY API key"), window, cx);
        let pack_name = field(translated(locale, "New pack…"), window, cx);
        let link = field(translated(locale, "Paste a signal.art link"), window, cx);
        // Typing refilters the grids; Enter searches GIPHY or saves the key.
        let mut subscriptions: Vec<Subscription> = [&search, &sticker_search]
            .into_iter()
            .map(|field| {
                cx.subscribe_in(field, window, |_, _, event, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
            })
            .collect();
        subscriptions.push(
            cx.subscribe_in(&gif_search, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_gif_search(cx);
                }
            }),
        );
        subscriptions.push(
            cx.subscribe_in(&key_field, window, |this, _, event, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.save_giphy_key(cx);
                }
            }),
        );
        // Enter names the pack or imports the link; a pasted signal.art
        // link imports at once.
        subscriptions.push(
            cx.subscribe_in(&pack_name, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.create_pack(window, cx);
                }
            }),
        );
        subscriptions.push(cx.subscribe_in(
            &link,
            window,
            |this, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.import_link(false, window, cx),
                InputEvent::Change => this.import_link(true, window, cx),
                _ => {}
            },
        ));
        let focus = search.clone();
        if let Some(thread) = &mut self.thread {
            thread.picker = Some(Picker {
                tab: Tab::Emoji,
                search,
                recent,
                emoji_grid: Sections::default(),
                toning: false,
                sticker_search,
                stickers: None,
                shelf: Default::default(),
                sticker_grid: Sections::default(),
                pack_name,
                link,
                hovered: None,
                importing: false,
                pack_created: None,
                confirm_remove: None,
                gif_search,
                key_field,
                gifs: Default::default(),
                reacting_to: None,
                _subscriptions: subscriptions,
            });
        }
        // The box exists only once the panel has drawn.
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(FOCUS_AFTER).await;
            cx.update(|window, cx| focus.update(cx, |search, cx| search.focus(window, cx)))
                .ok();
        })
        .detach();
        cx.notify();
    }

    /// Closes the panel; `false` when it was not open.
    pub(crate) fn close_picker(&mut self, cx: &mut Context<Self>) -> bool {
        let closed = self
            .thread
            .as_mut()
            .is_some_and(|thread| thread.picker.take().is_some());
        if closed {
            cx.notify();
        }
        closed
    }

    /// Opens the emoji panel to react to `id` with any emoji.
    pub(crate) fn react_with_any(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(thread) = &mut self.thread {
            thread.reacting = None;
            thread.picker = None;
        }
        self.toggle_picker(window, cx);
        if let Some(picker) = self
            .thread
            .as_mut()
            .and_then(|thread| thread.picker.as_mut())
        {
            picker.reacting_to = Some(id.to_owned());
        }
        cx.notify();
    }

    /// Writes `emoji` where the composer's cursor is, or reacts with it when
    /// the panel was opened to react.
    fn put_emoji(&mut self, emoji: &str, window: &mut Window, cx: &mut Context<Self>) {
        let reacting_to = self
            .thread
            .as_ref()
            .and_then(|thread| thread.picker.as_ref())
            .and_then(|picker| picker.reacting_to.clone());
        if let Some(id) = reacting_to {
            self.remember_emoji(emoji);
            self.close_picker(cx);
            self.react_to(&id, emoji, cx);
            return;
        }
        let Some(thread) = &self.thread else {
            return;
        };
        thread.composer.update(cx, |composer, cx| {
            composer.insert(emoji.to_owned(), window, cx)
        });
        self.remember_emoji(emoji);
        cx.notify();
    }

    /// Keeps `emoji` among the recent ones.
    pub(crate) fn remember_emoji(&mut self, emoji: &str) {
        self.prefs.remember_emoji(emoji);
        self.save_prefs();
    }

    /// The emoji tab: search, categories, and the grid.
    fn emoji_tab(
        &self,
        thread: &Thread,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picker = thread.picker.as_ref()?;
        let query = picker.search.read(cx).value().to_string();
        let searching = !query.trim().is_empty();
        let tone = self.prefs.emoji_tone;
        // Recent keeps each emoji as it was picked; the rest take the tone.
        let mut named = vec![];
        if !picker.recent.is_empty() {
            named.push(Section::Recent);
        }
        named.extend(emoji_set::groups().map(Section::Group));
        // One grid: what was found, or every section under its name.
        let shown: Vec<Vec<&'static str>> = if searching {
            vec![
                emoji_set::search(&query)
                    .into_iter()
                    .take(MOST_FOUND)
                    .map(|emoji| emoji_set::toned(emoji, tone))
                    .collect(),
            ]
        } else {
            named
                .iter()
                .map(|section| match section {
                    Section::Recent => picker.recent.clone(),
                    Section::Group(group) => emoji_set::group_emoji(*group)
                        .into_iter()
                        .map(|emoji| emoji_set::toned(emoji, tone))
                        .collect(),
                })
                .collect()
        };
        let found = shown.iter().any(|section| !section.is_empty());
        let names: Vec<SharedString> = named
            .iter()
            .map(|section| self.section_name(*section))
            .collect();
        let grid = &picker.emoji_grid;
        let columns = self.grid_columns(grid, EMOJI, GAP, found, cx);
        let lens: Vec<usize> = shown.iter().map(Vec::len).collect();
        let rows = grid.lay_out(&lens, columns, !searching);
        let top = if searching { None } else { grid.top(&rows) };
        let tabs = named.iter().enumerate().map(|(index, &section)| {
            div()
                .id(SharedString::from(format!("emoji-section-{section:?}")))
                .reachable(tokens)
                .labelled(names[index].clone())
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(16.))
                .when(top == Some(index), |tab| tab.bg(tokens.selected))
                .hover(|style| style.bg(tokens.muted))
                .child(glyph(section))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(picker) = this.thread.as_ref().and_then(|t| t.picker.as_ref()) {
                        picker.emoji_grid.show(index);
                    }
                    cx.notify();
                }))
        });
        let toning = picker.toning;
        let hand = |id: SharedString, tone: u8| {
            div()
                .id(id)
                .reachable(tokens)
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(18.))
                .hover(|style| style.bg(tokens.muted))
                .child(emoji_set::toned("✋", tone))
        };
        let tone_button = hand("emoji-tone".into(), tone)
            .labelled(translated(self.locale, "Skin tone"))
            .when(toning, |button| button.bg(tokens.selected))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if let Some(picker) = this.thread.as_mut().and_then(|t| t.picker.as_mut()) {
                    picker.toning = !picker.toning;
                }
                cx.notify();
            }));
        let tones = (0..emoji_set::TONES.len() as u8).map(|choice| {
            hand(SharedString::from(format!("emoji-tone-{choice}")), choice)
                .when(choice == tone, |hand| hand.bg(tokens.selected))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.prefs.emoji_tone = choice;
                    this.save_prefs();
                    if let Some(picker) = this.thread.as_mut().and_then(|t| t.picker.as_mut()) {
                        picker.toning = false;
                    }
                    cx.notify();
                }))
        });
        let row = if toning {
            h_flex().gap(px(2.)).children(tones).into_any_element()
        } else {
            h_flex().gap(px(2.)).children(tabs).into_any_element()
        };
        Some(
            v_flex()
                .gap(px(6.))
                .child(
                    h_flex()
                        .gap(px(4.))
                        .child(div().flex_1().child(Input::new(&picker.search)))
                        .child(tone_button),
                )
                .child(row)
                .child(if found {
                    // Only the rows in view are laid out, of some 1,900 emoji.
                    let tokens = *tokens;
                    list(
                        grid.list.clone(),
                        cx.processor(move |this, at: usize, _, cx| match rows.get(at) {
                            Some(Row::Header(section)) => section_header(&names[*section], &tokens),
                            Some(Row::Cells { section, from, to }) => {
                                this.emoji_row(at, &shown[*section][*from..*to], &tokens, cx)
                            }
                            None => div().into_any_element(),
                        }),
                    )
                    .w_full()
                    .h(px(240.))
                    .into_any_element()
                } else {
                    div()
                        .h(px(72.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(tokens.muted_foreground)
                        .child(translated(self.locale, "Nothing matches"))
                        .into_any_element()
                })
                .into_any_element(),
        )
    }

    /// One row of the emoji grid.
    fn emoji_row(
        &self,
        at: usize,
        emoji: &[&'static str],
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .id(("emoji-row", at))
            .gap(px(GAP))
            .pb(px(GAP))
            .children(emoji.iter().enumerate().map(|(column, &emoji)| {
                let name = emoji_set::name(emoji).unwrap_or_default();
                div()
                    .id(("emoji", column))
                    .reachable(tokens)
                    .labelled(name.to_owned().into())
                    .size(px(EMOJI))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(22.))
                    .hover(|style| style.bg(tokens.muted))
                    .child(emoji)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.put_emoji(emoji, window, cx)
                    }))
            }))
            .into_any_element()
    }

    /// How many cells of a grid fit a row. A grid about to be `drawn` for
    /// the first time has no width yet: it is drawn once more as soon as it
    /// has one.
    pub(crate) fn grid_columns(
        &self,
        grid: &Sections,
        cell: f32,
        gap: f32,
        drawn: bool,
        cx: &mut Context<Self>,
    ) -> usize {
        grid.columns(px(cell), px(gap)).unwrap_or_else(|| {
            if drawn {
                let shell = cx.entity();
                cx.defer(move |cx| shell.update(cx, |_, cx| cx.notify()));
            }
            FIRST_COLUMNS
        })
    }
}

/// A section's name above its cells.
pub(crate) fn section_header(name: &SharedString, tokens: &Tokens) -> AnyElement {
    div()
        .px(px(4.))
        .pt(px(8.))
        .pb(px(4.))
        .text_size(size::meta())
        .text_color(tokens.muted_foreground)
        .child(name.clone())
        .into_any_element()
}

impl Shell {
    /// The panel above the composer: its tabs and the open one.
    pub(crate) fn picker_panel(
        &self,
        thread: &Thread,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picker = thread.picker.as_ref()?;
        // A channel takes text only, so its picker offers emoji alone.
        let channel = thread.key.chat.ends_with("@newsletter");
        let open = if channel { Tab::Emoji } else { picker.tab };
        let body = match open {
            Tab::Emoji => self.emoji_tab(thread, tokens, cx),
            Tab::Stickers => self.stickers_tab(thread, tokens, cx),
            Tab::Gifs => self.gifs_tab(thread, tokens, cx),
        }?;
        let tabs = [
            (Tab::Emoji, translated(self.locale, "Emoji")),
            (Tab::Stickers, translated(self.locale, "Stickers")),
            (Tab::Gifs, translated(self.locale, "GIFs")),
        ]
        .into_iter()
        .filter(|(tab, _)| !channel || *tab == Tab::Emoji)
        .map(|(tab, name)| {
            div()
                .id(SharedString::from(format!("picker-tab-{tab:?}")))
                .reachable(tokens)
                .px(px(12.))
                .py(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .font_weight(FontWeight::MEDIUM)
                .when(tab == open, |button| button.bg(tokens.selected))
                .hover(|style| style.bg(tokens.muted))
                .child(name)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_tab(tab, window, cx)
                }))
        });
        Some(
            v_flex()
                .id("picker")
                .gap(px(6.))
                .p(px(8.))
                .rounded(size::radius())
                .border_1()
                .border_color(tokens.border)
                .bg(tokens.panel)
                .child(
                    h_flex()
                        .gap(px(4.))
                        .children(tabs)
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("picker-close")
                                .reachable(tokens)
                                .labelled(translated(self.locale, "Close"))
                                .size(px(28.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .cursor_pointer()
                                .hover(|style| style.bg(tokens.muted))
                                .child(icon_of(IconName::X, tokens.muted_foreground))
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.toggle_picker(window, cx)
                                })),
                        ),
                )
                .child(body)
                .into_any_element(),
        )
    }
}
