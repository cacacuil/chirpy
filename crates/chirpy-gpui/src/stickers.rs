//! The picker's Stickers and GIFs tabs.
//!
//! Stickers come from the archive (`RecentStickers` answers with
//! `Event::Stickers`): recent, favourite and received ones and every pack,
//! searchable by emoji, word or pack name through
//! [`chirpy_core::sticker_search`]. A click sends the sticker. GIFs come from
//! GIPHY with the key from the build or the one pasted here (kept in the
//! window's preferences); an empty search lists what is trending, and a click
//! sends the GIF as a short looping video. A sticker tile plays while the
//! pointer is on it and GIF tiles play while the window is in front, through
//! [`crate::animation`]; a window behind shows posters. A tile's right-click
//! menu adds the sticker to or takes it out of the favourites, Recent and any
//! pack made here; the page behind the strip's plus imports a pack from a
//! signal.art link or a .wastickers file, starts an empty one and turns a
//! picture into a sticker (`sticker_maker.rs`); a pack's header sends it to
//! the chat or removes it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, ImageSource, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, SharedString, StatefulInteractiveElement as _, Styled,
    StyledImage as _, Window, div, img, list,
};
use gpui_component::input::Input;
use gpui_component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{AccountId, Gif, GifError, StickerPack};
use chirpy_core::sticker_search;

use crate::animation::Drawn;
use crate::conversation::Thread;
use crate::picker::Tab;
use crate::scale::px;
use crate::sections::Row;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// The GIPHY key baked in at build time, when there is one.
const BUILT_IN_GIPHY_KEY: Option<&str> = match option_env!("CHIRPY_GIPHY_KEY") {
    Some(key) if !key.is_empty() => Some(key),
    _ => None,
};

/// One sticker tile's side.
const STICKER: f32 = 84.;
/// The space between tiles.
const GAP: f32 = 2.;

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
    /// The page behind the strip's plus: import a pack, start one.
    Add,
}

/// The shelves before the packs: Recent, Favorites and Received.
const FIXED_SHELVES: usize = 3;

impl Stickers {
    /// A shelf of the grid, in the order the strip names them, with its
    /// stickers.
    fn shelf(&self, section: usize) -> Option<(Shelf, &[PathBuf])> {
        Some(match section {
            0 => (Shelf::Recent, &self.recent),
            1 => (Shelf::Favorites, &self.favorites),
            2 => (Shelf::Received, &self.received),
            _ => {
                let pack = self.packs.get(section - FIXED_SHELVES)?;
                (Shelf::Pack(pack.dir.clone()), &pack.stickers)
            }
        })
    }

    /// The shelf a sticker's menu is for when a search found it.
    fn keeping(&self, path: &Path) -> Shelf {
        if self.favorites.iter().any(|kept| kept == path) {
            Shelf::Favorites
        } else if self.recent.iter().any(|kept| kept == path) {
            Shelf::Recent
        } else {
            Shelf::Received
        }
    }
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
    /// The results whose animated preview was asked for, once each.
    pub(crate) requested: std::cell::RefCell<std::collections::HashSet<String>>,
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
                picker.importing = false;
                // A pack made here opens once it is listed (newest first).
                if let Some(name) = picker.pack_created.take() {
                    match packs.iter().find(|pack| pack.local && pack.name == name) {
                        Some(pack) => {
                            picker.shelf = Shelf::Pack(pack.dir.clone());
                            if let Some(at) = packs.iter().position(|other| other.dir == pack.dir) {
                                picker.sticker_grid.show(FIXED_SHELVES + at);
                            }
                        }
                        None => picker.pack_created = Some(name),
                    }
                }
                // A pack that went away cannot stay open.
                if let Shelf::Pack(dir) = &picker.shelf
                    && !packs.iter().any(|pack| &pack.dir == dir)
                {
                    picker.shelf = Shelf::Recent;
                }
                if picker
                    .confirm_remove
                    .as_ref()
                    .is_some_and(|dir| !packs.iter().any(|pack| &pack.dir == dir))
                {
                    picker.confirm_remove = None;
                }
            }
            Event::Error(_) => picker.importing = false,
            Event::GifAnimated { id, path } => {
                if let Some(gif) = picker.gifs.results.iter_mut().find(|gif| &gif.id == id) {
                    gif.animated = path.clone();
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

    /// The open panel and the chat's key, for a change to one of them.
    fn picker_chat(&mut self) -> Option<(&mut crate::picker::Picker, chirpy_core::store::ChatKey)> {
        let thread = self.thread.as_mut()?;
        let key = thread.key.clone();
        Some((thread.picker.as_mut()?, key))
    }

    /// Sends the sticker library a change, which the worker answers with the
    /// new `Event::Stickers`.
    fn sticker_command(&mut self, command: Command) {
        if let Some((_, key)) = self.picker_chat() {
            self.manager.send_in_chat(&key, command);
        }
    }

    pub(crate) fn favorite_sticker(
        &mut self,
        path: PathBuf,
        favorite: bool,
        cx: &mut Context<Self>,
    ) {
        self.sticker_command(if favorite {
            Command::SaveSticker { path }
        } else {
            Command::ForgetSticker { path }
        });
        if favorite {
            self.toast(translated(self.locale, "Added to favorites"), cx);
        }
    }

    pub(crate) fn unrecent_sticker(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(stickers) = self
            .picker_chat()
            .and_then(|(picker, _)| picker.stickers.as_mut())
        {
            stickers.recent.retain(|recent| *recent != path);
        }
        self.sticker_command(Command::RemoveRecentSticker { path });
        cx.notify();
    }

    /// Files a sticker into one of our packs, or takes it out.
    pub(crate) fn file_sticker(&mut self, pack: PathBuf, sticker: PathBuf, member: bool) {
        self.sticker_command(Command::SetStickerPack {
            pack,
            sticker,
            member,
        });
    }

    /// Starts an empty pack under the name typed on the Add page.
    pub(crate) fn create_pack(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((picker, _)) = self.picker_chat() else {
            return;
        };
        let name = picker.pack_name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        picker
            .pack_name
            .update(cx, |field, cx| field.set_value("", window, cx));
        picker.pack_created = Some(name.clone());
        self.sticker_command(Command::CreateStickerPack { name });
        cx.notify();
    }

    /// Imports the pack the link names. A pasted link goes at once
    /// (`pasted`); otherwise Enter sends whatever is in the box.
    pub(crate) fn import_link(
        &mut self,
        pasted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((picker, _)) = self.picker_chat() else {
            return;
        };
        let url = picker.link.read(cx).value().trim().to_owned();
        if url.is_empty()
            || picker.importing
            || (pasted && !chirpy_core::backend::sticker_import::looks_like_signal_url(&url))
        {
            return;
        }
        picker.importing = true;
        picker
            .link
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.sticker_command(Command::ImportStickerUrl { url });
        cx.notify();
    }

    fn open_pack_file(&mut self, cx: &mut Context<Self>) {
        if let Some((picker, _)) = self.picker_chat() {
            picker.importing = true;
        }
        self.sticker_command(Command::PickStickerArchive);
        cx.notify();
    }

    /// Sends a pack to the chat on screen as a sticker pack message.
    fn send_pack(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let command = Command::SendStickerPack {
            chat: thread.key.chat.clone(),
            dir,
        };
        self.toast(translated(self.locale, "Sending the sticker pack…"), cx);
        self.sent_from_picker(command, cx);
    }

    /// The right-click menu of a sticker tile: favourite it or not, take it
    /// out of Recent, file it into a pack made here (ticked where it is).
    /// A Lottie sticker is receive-only and has no menu.
    fn sticker_menu(
        &self,
        path: PathBuf,
        shelf: &Shelf,
        local: Vec<StickerPack>,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let shell = cx.entity().downgrade();
        let locale = self.locale;
        let in_favorites = *shelf == Shelf::Favorites;
        let in_recent = *shelf == Shelf::Recent;
        let lottie = path.extension().is_some_and(|extension| extension == "was");
        move |menu, _, _| {
            if lottie {
                return menu;
            }
            let mut menu = menu;
            let (target, shell_ref) = (path.clone(), shell.clone());
            menu = menu.item(
                PopupMenuItem::new(if in_favorites {
                    translated(locale, "Remove from favorites")
                } else {
                    translated(locale, "Add to favorites")
                })
                .on_click(
                    move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                        let _ = shell_ref.update(cx, |shell, cx| {
                            shell.favorite_sticker(target.clone(), !in_favorites, cx)
                        });
                    },
                ),
            );
            if in_recent {
                let (target, shell_ref) = (path.clone(), shell.clone());
                menu = menu.item(
                    PopupMenuItem::new(translated(locale, "Remove from recents")).on_click(
                        move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                            let _ = shell_ref
                                .update(cx, |shell, cx| shell.unrecent_sticker(target.clone(), cx));
                        },
                    ),
                );
            }
            if !local.is_empty() {
                menu = menu.separator();
                // A pack names its files by content, so membership is read
                // from the sticker's bytes, now that the menu is open.
                let hash = std::fs::read(&path)
                    .ok()
                    .map(|bytes| chirpy_core::backend::sticker_store::content_hash(&bytes));
                for pack in &local {
                    let member = hash.as_deref().is_some_and(|hash| pack.holds(hash));
                    let (shell_ref, dir, sticker) = (shell.clone(), pack.dir.clone(), path.clone());
                    menu = menu.item(
                        PopupMenuItem::new(pack.name.clone())
                            .checked(member)
                            .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                                let _ = shell_ref.update(cx, |shell, cx| {
                                    shell.file_sticker(dir.clone(), sticker.clone(), !member);
                                    cx.notify();
                                });
                            }),
                    );
                }
            }
            menu
        }
    }

    /// One sticker tile: the file (or its animation while the pointer is on
    /// it and the window is in front); a click sends it.
    #[allow(clippy::too_many_arguments)]
    fn sticker_tile(
        &self,
        index: usize,
        path: &Path,
        shelf: &Shelf,
        local: &[StickerPack],
        hovered: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let source: ImageSource = if hovered && self.focused {
            let key = format!("sticker:{}", path.display());
            self.want_animation(&key, path, cx);
            match self.animations.borrow().drawn(&key, true) {
                Drawn::Moving(image) | Drawn::Poster(image) => image.into(),
                Drawn::Still => path.to_path_buf().into(),
            }
        } else {
            path.to_path_buf().into()
        };
        let (sent, entered) = (path.to_path_buf(), path.to_path_buf());
        div()
            .id(("sticker", index))
            .reachable(tokens)
            .size(px(STICKER))
            .p(px(4.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|style| style.bg(tokens.muted))
            // An id, or GPUI keeps the picture on its first frame.
            .child(
                img(source)
                    .id("sticker-picture")
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if let Some((picker, _)) = this.picker_chat() {
                    let now = over.then(|| entered.clone());
                    if picker.hovered != now {
                        picker.hovered = now;
                        cx.notify();
                    }
                }
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                // A Lottie sticker is receive-only.
                if sent.extension().is_none_or(|extension| extension != "was") {
                    this.send_sticker(sent.clone(), cx)
                }
            }))
            .context_menu(self.sticker_menu(path.to_path_buf(), shelf, local.to_vec(), cx))
            .into_any_element()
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
        // One grid: what was found, or every shelf under its name.
        let found: Option<Vec<PathBuf>> = searching.then(|| {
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
        });
        let adding = !searching && picker.shelf == Shelf::Add;
        let lens: Vec<usize> = match &found {
            Some(found) => vec![found.len()],
            None => (0..shelves.len())
                .map(|section| {
                    held.shelf(section)
                        .map_or(0, |(_, stickers)| stickers.len())
                })
                .collect(),
        };
        let listed = !adding && library.is_some() && found.as_ref().is_none_or(|f| !f.is_empty());
        let grid = &picker.sticker_grid;
        let columns = self.grid_columns(grid, STICKER, GAP, listed, cx);
        let rows = grid.lay_out(&lens, columns, !searching);
        let top = if searching || adding {
            None
        } else {
            grid.top(&rows)
        };
        let tabs = shelves
            .iter()
            .enumerate()
            .map(|(index, (shelf, name))| {
                let shelf = shelf.clone();
                div()
                    .id(("sticker-shelf", index))
                    .reachable(tokens)
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(size::meta())
                    .flex_shrink_0()
                    .when(top == Some(index), |tab| tab.bg(tokens.selected))
                    .hover(|style| style.bg(tokens.muted))
                    .child(name.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some((picker, _)) = this.picker_chat() {
                            picker.shelf = shelf.clone();
                            picker.sticker_grid.show(index);
                            picker.confirm_remove = None;
                        }
                        cx.notify();
                    }))
            })
            .chain([div()
                .id("sticker-shelf-add")
                .reachable(tokens)
                .px(px(10.))
                .py(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .flex_shrink_0()
                .when(adding, |tab| tab.bg(tokens.selected))
                .hover(|style| style.bg(tokens.muted))
                .labelled(translated(locale, "Add stickers"))
                .child(icon_of(IconName::Plus, tokens.foreground))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some((picker, _)) = this.picker_chat() {
                        picker.shelf = Shelf::Add;
                    }
                    cx.notify();
                }))])
            .collect::<Vec<_>>();
        let body = if adding {
            self.add_page(picker, tokens, cx)
        } else if !listed {
            div()
                .h(px(72.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .child(if library.is_none() {
                    translated(locale, "Loading your stickers…")
                } else {
                    translated(locale, "No stickers match your search.")
                })
                .into_any_element()
        } else {
            // Only the rows in view are laid out, and only their pictures
            // are read.
            let tokens = *tokens;
            let names: Vec<SharedString> = shelves.into_iter().map(|(_, name)| name).collect();
            list(
                grid.list.clone(),
                cx.processor(move |this, at: usize, _, cx| {
                    let drawn = rows.get(at).and_then(|row| {
                        this.sticker_row(at, *row, found.as_deref(), &names, &tokens, cx)
                    });
                    drawn.unwrap_or_else(|| div().into_any_element())
                }),
            )
            .w_full()
            .h(px(280.))
            .into_any_element()
        };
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
                .child(body)
                .into_any_element(),
        )
    }

    /// One row of the sticker grid: a shelf's name (a pack's with its
    /// buttons), some of its stickers, or what an empty shelf is for.
    fn sticker_row(
        &self,
        at: usize,
        row: Row,
        found: Option<&[PathBuf]>,
        names: &[SharedString],
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let locale = self.locale;
        let picker = self.thread.as_ref()?.picker.as_ref()?;
        let held = picker.stickers.as_ref()?;
        let (section, from, to) = match row {
            Row::Header(section) => {
                let pack = match held.shelf(section)?.0 {
                    Shelf::Pack(dir) => held.packs.iter().find(|pack| pack.dir == dir),
                    _ => None,
                };
                return Some(match pack {
                    // An id of its own: several packs' buttons are on screen.
                    Some(pack) => div()
                        .id(("sticker-pack", section))
                        .px(px(4.))
                        .pt(px(6.))
                        .child(self.pack_header(picker, pack, tokens, cx))
                        .into_any_element(),
                    None => crate::picker::section_header(names.get(section)?, tokens),
                });
            }
            Row::Cells { section, from, to } => (section, from, to),
        };
        let (shelf, stickers) = match found {
            Some(found) => (None, found),
            None => {
                let (shelf, stickers) = held.shelf(section)?;
                (Some(shelf), stickers)
            }
        };
        if from == to {
            let hint = match shelf? {
                Shelf::Received => translated(locale, "Stickers people send you appear here."),
                Shelf::Favorites => translated(
                    locale,
                    "Right-click any sticker to add it to your favorites. They stay in sync with your phone.",
                ),
                Shelf::Pack(_) => translated(
                    locale,
                    "Nothing here yet. Right-click any sticker to add it to this pack.",
                ),
                _ => translated(locale, "Stickers you send appear here."),
            };
            return Some(
                div()
                    .px(px(4.))
                    .pb(px(6.))
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(hint)
                    .into_any_element(),
            );
        }
        let local: Vec<StickerPack> = held
            .packs
            .iter()
            .filter(|pack| pack.local)
            .cloned()
            .collect();
        let hovered = picker.hovered.as_ref();
        Some(
            h_flex()
                .id(("sticker-row", at))
                .gap(px(GAP))
                .pb(px(GAP))
                .children(
                    stickers
                        .get(from..to)?
                        .iter()
                        .enumerate()
                        .map(|(column, path)| {
                            // A found sticker's menu goes by where it is kept.
                            let shelf = shelf.clone().unwrap_or_else(|| held.keeping(path));
                            self.sticker_tile(
                                column,
                                path,
                                &shelf,
                                &local,
                                hovered == Some(path),
                                tokens,
                                cx,
                            )
                        }),
                )
                .into_any_element(),
        )
    }

    /// A pack's name with the buttons that send it to the chat and remove
    /// it; removal asks a second time on the spot.
    fn pack_header(
        &self,
        picker: &crate::picker::Picker,
        pack: &StickerPack,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let asking = picker.confirm_remove.as_ref() == Some(&pack.dir);
        let (send, remove, ask, cancel) = (
            pack.dir.clone(),
            pack.dir.clone(),
            pack.dir.clone(),
            pack.dir.clone(),
        );
        let _ = cancel;
        h_flex()
            .gap(px(6.))
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(pack.name.clone()),
            )
            .when(!asking && !pack.stickers.is_empty(), |row| {
                row.child(
                    div()
                        .id("sticker-pack-send")
                        .p(px(6.))
                        .rounded(size::radius())
                        .reachable(tokens)
                        .labelled(translated(locale, "Send this pack to the chat"))
                        .cursor_pointer()
                        .hover(|style| style.bg(tokens.muted))
                        .child(icon_of(IconName::Send, tokens.muted_foreground))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.send_pack(send.clone(), cx)
                        })),
                )
            })
            .when(!asking, |row| {
                row.child(
                    div()
                        .id("sticker-pack-remove")
                        .p(px(6.))
                        .rounded(size::radius())
                        .reachable(tokens)
                        .labelled(translated(locale, "Remove this pack"))
                        .cursor_pointer()
                        .hover(|style| style.bg(tokens.muted))
                        .child(icon_of(IconName::Trash, tokens.muted_foreground))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Some((picker, _)) = this.picker_chat() {
                                picker.confirm_remove = Some(ask.clone());
                            }
                            cx.notify();
                        })),
                )
            })
            .when(asking, |row| {
                row.child(
                    button(
                        "sticker-pack-remove-yes",
                        translated(locale, "Remove"),
                        Look::Danger,
                        tokens,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.sticker_command(Command::DeleteStickerPack {
                                dir: remove.clone(),
                            });
                            if let Some((picker, _)) = this.picker_chat() {
                                picker.confirm_remove = None;
                            }
                            cx.notify();
                        },
                    )),
                )
                .child(
                    button(
                        "sticker-pack-remove-no",
                        translated(locale, "Cancel"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if let Some((picker, _)) = this.picker_chat() {
                            picker.confirm_remove = None;
                        }
                        cx.notify();
                    })),
                )
            })
            .into_any_element()
    }

    /// The page behind the strip's plus: import packs, start one.
    fn add_page(
        &self,
        picker: &crate::picker::Picker,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let note = |text: SharedString| {
            div()
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .child(text)
        };
        let heading = |text: SharedString| div().font_weight(FontWeight::SEMIBOLD).child(text);
        v_flex()
            .id("sticker-add")
            .max_h(px(260.))
            .overflow_y_scroll()
            .gap(px(6.))
            .child(heading(translated(locale, "Import a pack")))
            .child(note(translated(
                locale,
                "Paste a signal.art link from signalstickers.org, or open a .wastickers file.",
            )))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(div().flex_1().child(Input::new(&picker.link)))
                    .child(
                        button(
                            "sticker-find-packs",
                            translated(locale, "Find packs"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(|_: &ClickEvent, window, cx| {
                            crate::invite::open_url("https://signalstickers.org/", window, cx)
                        }),
                    )
                    .child(
                        button(
                            "sticker-open-file",
                            translated(locale, "Open file"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.open_pack_file(cx)),
                        ),
                    ),
            )
            .when(picker.importing, |column| {
                column.child(note(translated(locale, "Importing the pack…")))
            })
            .child(div().h(px(6.)))
            .child(heading(translated(locale, "Make a sticker")))
            .child(note(translated(
                locale,
                "Turn a picture into a sticker: choose the square to keep, then send it or keep it in your favorites.",
            )))
            .child(
                h_flex().child(
                    button(
                        "sticker-from-picture",
                        translated(locale, "Make a sticker from a picture or video…"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.pick_sticker_picture(cx)),
                    ),
                ),
            )
            .child(div().h(px(6.)))
            .child(heading(translated(locale, "Make your own")))
            .child(note(translated(
                locale,
                "Start a pack, then right-click any sticker to add it.",
            )))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(div().flex_1().child(Input::new(&picker.pack_name)))
                    .child(
                        button(
                            "sticker-create-pack",
                            translated(locale, "Create pack"),
                            Look::Primary,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.create_pack(window, cx),
                        )),
                    ),
            )
            .into_any_element()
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
                                    .text_size(size::meta())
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
                            .text_size(size::meta())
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
        let tiles = gifs
            .results
            .iter()
            .enumerate()
            .map(|(index, gif)| {
                let sent = gif.clone();
                // The animated preview is fetched once, when its tile shows.
                if !gifs.pending
                    && gif.animated.is_none()
                    && let Some((url, extension)) = &gif.animated_source
                    && gifs.requested.borrow_mut().insert(gif.id.clone())
                {
                    self.manager.send_in_chat(
                        &thread.key,
                        Command::FetchGifAnimation {
                            id: gif.id.clone(),
                            url: url.clone(),
                            extension: extension.clone(),
                        },
                    );
                }
                // It plays while the window is in front; a window behind
                // shows the poster, and the still stays while it decodes.
                let moving: Option<ImageSource> = gif.animated.as_ref().and_then(|path| {
                    let key = format!("gif:{}", gif.id);
                    self.want_animation(&key, path, cx);
                    match self.animations.borrow().drawn(&key, self.focused) {
                        Drawn::Moving(image) | Drawn::Poster(image) => Some(image.into()),
                        Drawn::Still => None,
                    }
                });
                div()
                    .id(("gif", index))
                    .reachable(tokens)
                    .w(px(GIF_TILE.0))
                    .h(px(GIF_TILE.1))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .bg(tokens.muted)
                    .cursor_pointer()
                    .when_some(
                        moving.or_else(|| gif.still.clone().map(ImageSource::from)),
                        |tile, source| {
                            tile.child(
                                img(source)
                                    .id("gif-picture")
                                    .size_full()
                                    .object_fit(ObjectFit::Cover),
                            )
                        },
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.send_gif(sent.clone(), cx)
                    }))
            })
            .collect::<Vec<_>>();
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
                            .text_size(size::meta())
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
