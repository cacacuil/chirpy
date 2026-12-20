//! The picker's Stickers and GIFs tabs.
//!
//! Stickers come from the archive (`RecentStickers` answers with
//! `Event::Stickers`): recent, favourite and received ones and every pack,
//! searchable by emoji, word or pack name through
//! [`chirpy_core::sticker_search`]. A click sends the sticker. GIFs come from
//! GIPHY with the key from the build or the one pasted here (kept in the
//! window's preferences); an empty search lists what is trending, and a click
//! sends the GIF as a short looping video. Animated stickers and GIF tiles
//! show their first frame, and favourites and packs cannot be edited here yet.

use std::collections::HashMap;
use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
    div, img, px,
};
use gpui_component::input::Input;
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{AccountId, Gif, GifError, StickerPack};
use chirpy_core::sticker_search;

use crate::conversation::Thread;
use crate::picker::Tab;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, translated};

/// The GIPHY key baked in at build time, when there is one.
const BUILT_IN_GIPHY_KEY: Option<&str> = match option_env!("CHIRPY_GIPHY_KEY") {
    Some(key) if !key.is_empty() => Some(key),
    _ => None,
};

/// One sticker tile's side.
const STICKER: f32 = 84.;

/// One GIF tile's size.
const GIF_TILE: (f32, f32) = (128., 96.);

/// Which stickers the grid shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shelf {
    #[default]
    Recent,
    Favorites,
    Received,
    /// A pack, by its folder.
    Pack(PathBuf),
}

/// What `Event::Stickers` listed.
#[derive(Default)]
pub(crate) struct Stickers {
    pub(crate) favorites: Vec<PathBuf>,
    pub(crate) packs: Vec<StickerPack>,
    pub(crate) recent: Vec<PathBuf>,
    pub(crate) received: Vec<PathBuf>,
    pub(crate) emojis: HashMap<PathBuf, Vec<String>>,
}

/// A GIF search and what it found.
#[derive(Default)]
pub(crate) struct Gifs {
    /// The words searched for; empty is trending.
    pub(crate) query: String,
    /// Tells this search's answer from an older one's.
    pub(crate) request: u64,
    pub(crate) pending: bool,
    pub(crate) results: Vec<Gif>,
    /// Where the next page starts, when there is one.
    pub(crate) next_offset: Option<usize>,
    pub(crate) error: Option<GifError>,
}

impl Shell {
    /// The GIPHY key in use: the one pasted into the panel, else the build's.
    /// The demo has a made-up one.
    pub(crate) fn giphy_key(&self) -> Option<String> {
        #[cfg(feature = "demo")]
        if self.demo {
            return Some("demo".to_owned());
        }
        let own = self.prefs.giphy_key.trim();
        if !own.is_empty() {
            return Some(own.to_owned());
        }
        BUILT_IN_GIPHY_KEY.map(str::to_owned)
    }

    /// Takes the answers the picker waits for.
    pub(crate) fn follow_picker(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = self
            .thread
            .as_mut()
            .filter(|thread| &thread.key.account == account)
            .and_then(|thread| thread.picker.as_mut())
        else {
            return;
        };
        match event {
            Event::Stickers {
                favorites,
                packs,
                recent,
                received,
                emojis,
            } => {
                picker.stickers = Some(Stickers {
                    favorites: favorites.clone(),
                    packs: packs.clone(),
                    recent: recent.clone(),
                    received: received.clone(),
                    emojis: emojis.clone(),
                });
                // A pack that went away cannot stay open.
                if let Shelf::Pack(dir) = &picker.shelf
                    && !packs.iter().any(|pack| &pack.dir == dir)
                {
                    picker.shelf = Shelf::Recent;
                }
            }
            Event::Gifs {
                query,
                offset,
                request,
                results,
            } if picker.gifs.pending
                && *request == picker.gifs.request
                && *query == picker.gifs.query =>
            {
                let gifs = &mut picker.gifs;
                gifs.pending = false;
                match results {
                    Ok(page) => {
                        gifs.next_offset = page.next_offset;
                        if *offset == 0 {
                            gifs.results = page.gifs.clone();
                        } else {
                            let known: std::collections::HashSet<String> =
                                gifs.results.iter().map(|gif| gif.id.clone()).collect();
                            gifs.results.extend(
                                page.gifs
                                    .iter()
                                    .filter(|gif| !known.contains(&gif.id))
                                    .cloned(),
                            );
                        }
                        gifs.error = None;
                    }
                    Err(error) => {
                        if *offset == 0 {
                            gifs.results.clear();
                        }
                        gifs.error = Some(error.clone());
                    }
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// Switches the panel to `tab`, asking for what it shows.
    pub(crate) fn open_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.giphy_key();
        let Some(thread) = &mut self.thread else {
            return;
        };
        let chat = thread.key.clone();
        let Some(picker) = &mut thread.picker else {
            return;
        };
        picker.tab = tab;
        let focus = match tab {
            Tab::Emoji => picker.search.clone(),
            Tab::Stickers => picker.sticker_search.clone(),
            Tab::Gifs => picker.gif_search.clone(),
        };
        let ask_stickers = tab == Tab::Stickers && picker.stickers.is_none();
        let ask_gifs = tab == Tab::Gifs
            && key.is_some()
            && picker.gifs.results.is_empty()
            && !picker.gifs.pending
            && picker.gifs.error.is_none();
        if ask_stickers {
            self.manager.send_in_chat(&chat, Command::RecentStickers);
        }
        if ask_gifs {
            self.search_gifs(String::new(), 0, cx);
        }
        focus.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    /// Searches GIPHY (`offset` 0) or asks for the next page.
    pub(crate) fn search_gifs(&mut self, query: String, offset: usize, cx: &mut Context<Self>) {
        let Some(key) = self.giphy_key() else {
            return;
        };
        let Some(thread) = &mut self.thread else {
            return;
        };
        let chat = thread.key.clone();
        let Some(picker) = &mut thread.picker else {
            return;
        };
        let gifs = &mut picker.gifs;
        gifs.request += 1;
        gifs.pending = true;
        gifs.error = None;
        gifs.query = query.clone();
        let request = gifs.request;
        self.manager.send_in_chat(
            &chat,
            Command::SearchGifs {
                query,
                key,
                offset,
                request,
            },
        );
        cx.notify();
    }

    /// Searches for what the GIF box holds.
    pub(crate) fn submit_gif_search(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = self
            .thread
            .as_ref()
            .and_then(|thread| thread.picker.as_ref())
        else {
            return;
        };
        let query = picker.gif_search.read(cx).value().trim().to_owned();
        self.search_gifs(query, 0, cx);
    }

    /// Keeps the key pasted into the panel and searches with it.
    pub(crate) fn save_giphy_key(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = self
            .thread
            .as_ref()
            .and_then(|thread| thread.picker.as_ref())
        else {
            return;
        };
        let key = picker.key_field.read(cx).value().trim().to_owned();
        if key.is_empty() {
            return;
        }
        self.prefs.giphy_key = key;
        self.save_prefs();
        let query = picker.gif_search.read(cx).value().trim().to_owned();
        self.search_gifs(query, 0, cx);
    }

    /// Sends a sticker from the chat on screen, as the person picked it.
    fn send_sticker(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        let command = Command::SendSticker {
            chat: thread.key.chat.clone(),
            path,
            quoting: thread.reply.take().map(|reply| reply.id.into()),
        };
        self.sent_from_picker(command, cx);
    }

    /// Sends a GIF from the chat on screen.
    fn send_gif(&mut self, gif: Gif, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        let command = Command::SendGif {
            chat: thread.key.chat.clone(),
            gif,
            quoting: thread.reply.take().map(|reply| reply.id.into()),
        };
        self.sent_from_picker(command, cx);
    }

    /// Sends `command` from the number the composer is set to, and closes the
    /// panel.
    fn sent_from_picker(&mut self, command: Command, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        thread.picker = None;
        if !self.manager.send_from(&thread.sender, &thread.key, command) {
            log::warn!("a sticker was not sent: its number is gone or cannot answer this chat");
        }
        cx.notify();
    }

    /// The Stickers tab.
    pub(crate) fn stickers_tab(
        &self,
        thread: &Thread,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picker = thread.picker.as_ref()?;
        let locale = self.locale;
        let library = picker.stickers.as_ref();
        let query = picker.sticker_search.read(cx).value().to_string();
        let searching = !query.trim().is_empty();
        let empty = Stickers::default();
        let held = library.unwrap_or(&empty);
        let shelves: Vec<(Shelf, SharedString)> = [
            (Shelf::Recent, translated(locale, "Recent")),
            (Shelf::Favorites, translated(locale, "Favorites")),
            (Shelf::Received, translated(locale, "Received")),
        ]
        .into_iter()
        .chain(
            held.packs
                .iter()
                .map(|pack| (Shelf::Pack(pack.dir.clone()), pack.name.clone().into())),
        )
        .collect();
        let shown: Vec<PathBuf> = if searching {
            sticker_search::search(
                &sticker_search::Library {
                    recent: &held.recent,
                    favorites: &held.favorites,
                    packs: &held.packs,
                    received: &held.received,
                    emojis: &held.emojis,
                },
                &query,
            )
        } else {
            match &picker.shelf {
                Shelf::Recent => held.recent.clone(),
                Shelf::Favorites => held.favorites.clone(),
                Shelf::Received => held.received.clone(),
                Shelf::Pack(dir) => held
                    .packs
                    .iter()
                    .find(|pack| &pack.dir == dir)
                    .map(|pack| pack.stickers.clone())
                    .unwrap_or_default(),
            }
        };
        let hint = if library.is_none() {
            translated(locale, "Loading your stickers…")
        } else if searching {
            translated(locale, "No stickers match your search.")
        } else {
            match picker.shelf {
                Shelf::Received => translated(locale, "Stickers people send you appear here."),
                _ => translated(locale, "Stickers you send appear here."),
            }
        };
        let tabs = shelves
            .into_iter()
            .enumerate()
            .map(|(index, (shelf, name))| {
                let active = !searching && shelf == picker.shelf;
                div()
                    .id(("sticker-shelf", index))
                    .reachable(tokens)
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(size::META)
                    .flex_shrink_0()
                    .when(active, |tab| tab.bg(tokens.selected))
                    .hover(|style| style.bg(tokens.muted))
                    .child(name)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(picker) = this.thread.as_mut().and_then(|t| t.picker.as_mut()) {
                            picker.shelf = shelf.clone();
                        }
                        cx.notify();
                    }))
            });
        let tiles = shown.iter().enumerate().map(|(index, path)| {
            let sent = path.clone();
            div()
                .id(("sticker", index))
                .reachable(tokens)
                .size(px(STICKER))
                .p(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|style| style.bg(tokens.muted))
                .child(img(path.clone()).size_full().object_fit(ObjectFit::Contain))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.send_sticker(sent.clone(), cx)
                }))
        });
        Some(
            v_flex()
                .gap(px(6.))
                .child(Input::new(&picker.sticker_search))
                .child(
                    h_flex()
                        .id("sticker-shelves")
                        .gap(px(2.))
                        .overflow_x_scroll()
                        .children(tabs),
                )
                .child(if shown.is_empty() {
                    div()
                        .h(px(72.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(size::META)
                        .text_color(tokens.muted_foreground)
                        .child(hint)
                        .into_any_element()
                } else {
                    div()
                        .id("sticker-grid")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_wrap()
                        .content_start()
                        .gap(px(2.))
                        .children(tiles)
                        .into_any_element()
                })
                .into_any_element(),
        )
    }

    /// The GIFs tab: a key to paste while there is none, else the search and
    /// its results.
    pub(crate) fn gifs_tab(
        &self,
        thread: &Thread,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let picker = thread.picker.as_ref()?;
        let locale = self.locale;
        let gifs = &picker.gifs;
        let bad_key = gifs.error.as_ref().is_some_and(|error| error.bad_key);
        if self.giphy_key().is_none() || bad_key {
            return Some(
                v_flex()
                    .gap(px(8.))
                    .py(px(8.))
                    .when_some(
                        gifs.error.as_ref().filter(|e| e.bad_key),
                        |column, error| {
                            column.child(
                                div()
                                    .text_size(size::META)
                                    .text_color(tokens.warning)
                                    .child(error.message.clone()),
                            )
                        },
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(translated(locale, "GIF search needs a GIPHY API key.")),
                    )
                    .child(
                        div()
                            .text_size(size::META)
                            .text_color(tokens.muted_foreground)
                            .child(translated(
                                locale,
                                "For GIF search. Get a free key at developers.giphy.com.",
                            )),
                    )
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(div().flex_1().child(Input::new(&picker.key_field)))
                            .child(
                                button(
                                    "gif-key-save",
                                    translated(locale, "Save"),
                                    Look::Primary,
                                    tokens,
                                )
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, _, cx| this.save_giphy_key(cx),
                                )),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let tiles = gifs.results.iter().enumerate().map(|(index, gif)| {
            let sent = gif.clone();
            div()
                .id(("gif", index))
                .reachable(tokens)
                .w(px(GIF_TILE.0))
                .h(px(GIF_TILE.1))
                .rounded(px(6.))
                .overflow_hidden()
                .bg(tokens.muted)
                .cursor_pointer()
                .when_some(gif.still.clone(), |tile, still| {
                    tile.child(img(still).size_full().object_fit(ObjectFit::Cover))
                })
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.send_gif(sent.clone(), cx)),
                )
        });
        let more = (!gifs.pending && gifs.next_offset.is_some()).then(|| {
            let (query, offset) = (gifs.query.clone(), gifs.next_offset.unwrap_or_default());
            button(
                "gif-more",
                if gifs.error.is_some() {
                    translated(locale, "Retry")
                } else {
                    translated(locale, "Load more")
                },
                Look::Plain,
                tokens,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.search_gifs(query.clone(), offset, cx)
            }))
        });
        let status = if gifs.pending {
            Some(translated(locale, "Searching…").to_string())
        } else if let Some(error) = &gifs.error {
            Some(error.message.clone())
        } else if gifs.results.is_empty() {
            Some(translated(locale, "Search for a GIF or browse trending results.").to_string())
        } else {
            None
        };
        Some(
            v_flex()
                .gap(px(6.))
                .child(Input::new(&picker.gif_search))
                .when_some(status, |column, status| {
                    column.child(
                        div()
                            .text_size(size::META)
                            .text_color(if gifs.error.is_some() {
                                tokens.warning
                            } else {
                                tokens.muted_foreground
                            })
                            .child(status),
                    )
                })
                .child(
                    div()
                        .id("gif-grid")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_wrap()
                        .content_start()
                        .gap(px(6.))
                        .children(tiles)
                        .when_some(more, |grid, more| grid.child(more)),
                )
                .into_any_element(),
        )
    }
}
