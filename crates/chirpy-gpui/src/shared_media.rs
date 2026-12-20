//! A chat's shared media: a grid of its photos and videos, newest first,
//! opened from the chat's menu. A photo opens in the viewer (downloaded
//! first when it is not here yet, and Escape comes back to the grid); a
//! video opens in the system player, as the app's other videos do outside a
//! chat's bubble. The worker answers a page of the newest 200; "Show older"
//! asks for the page around the oldest item shown.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Image, ImageFormat, InteractiveElement as _,
    IntoElement, ObjectFit, ParentElement, SharedString, StatefulInteractiveElement as _, Styled,
    StyledImage as _, div, img, px,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::archive::GALLERY_PAGE;
use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{AccountId, MediaItem};
use chirpy_core::store::ChatKey;

use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// How wide and tall each square of the grid is.
const TILE: f32 = 96.;

/// One photo or video of the grid.
struct Tile {
    item: MediaItem,
    /// The stored preview, decoded once.
    preview: Option<Arc<Image>>,
}

/// The shared media panel's state.
pub(crate) struct SharedMedia {
    key: ChatKey,
    /// Oldest first, as the worker sends them.
    tiles: Vec<Tile>,
    /// Whether the first page has arrived.
    loaded: bool,
    /// The `around` of the page asked for and not yet answered.
    asked: Option<Option<String>>,
    /// Whether older pages may exist.
    more: bool,
    /// The item waiting for its download: message id and card.
    waiting: Option<(String, Option<usize>)>,
    /// The file the viewer shows from here, so Escape returns to the grid.
    viewing: Option<PathBuf>,
}

impl SharedMedia {
    fn new(key: ChatKey) -> Self {
        Self {
            key,
            tiles: Vec::new(),
            loaded: false,
            asked: Some(None),
            more: false,
            waiting: None,
            viewing: None,
        }
    }

    /// Takes in a page, keeping what is already shown and each item once.
    fn merge(&mut self, items: Vec<MediaItem>) -> bool {
        let before = self.tiles.len();
        for item in items {
            if let Some(known) = self
                .tiles
                .iter_mut()
                .find(|tile| tile.item.id == item.id && tile.item.card == item.card)
            {
                known.item = item;
                continue;
            }
            let preview = item
                .thumbnail
                .as_ref()
                .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes.clone())));
            self.tiles.push(Tile { item, preview });
        }
        self.tiles
            .sort_by_key(|tile| (tile.item.timestamp, tile.item.id.clone(), tile.item.card));
        self.tiles.len() > before
    }
}

impl Shell {
    /// Opens `key`'s shared media.
    pub(crate) fn show_shared_media(&mut self, key: ChatKey, cx: &mut Context<Self>) {
        self.manager.send_in_chat(
            &key,
            Command::LoadChatMedia {
                chat: key.chat.clone(),
                around: None,
            },
        );
        self.shared = Some(SharedMedia::new(key.clone()));
        self.overlay = Some(Overlay::SharedMedia(key));
        cx.notify();
    }

    /// Leaves the grid: closes the panel and forgets what it held.
    pub(crate) fn close_shared_media(&mut self) {
        self.shared = None;
        self.overlay = None;
    }

    /// Back from the viewer to the grid it was opened from, if it was.
    pub(crate) fn back_to_shared_media(&mut self, viewer: &Path) -> bool {
        let Some(shared) = &mut self.shared else {
            return false;
        };
        if shared.viewing.as_deref() != Some(viewer) {
            return false;
        }
        shared.viewing = None;
        self.overlay = Some(Overlay::SharedMedia(shared.key.clone()));
        true
    }

    /// Takes in the worker's answers for the open grid.
    pub(crate) fn follow_shared_media(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        let Some(shared) = &mut self.shared else {
            return;
        };
        if &shared.key.account != account {
            return;
        }
        match event {
            Event::ChatMedia {
                chat,
                around,
                items,
            } if *chat == shared.key.chat && shared.asked.as_ref() == Some(around) => {
                shared.asked = None;
                let grew = shared.merge(items.clone());
                shared.loaded = true;
                // A full first page may have more behind it, and an older
                // page that added something may too.
                shared.more = if around.is_some() {
                    grew
                } else {
                    items.len() >= GALLERY_PAGE
                };
            }
            Event::Media {
                card,
                chat,
                message,
                result,
            } if *chat == shared.key.chat
                && shared.waiting.as_ref() == Some(&(message.clone(), *card)) =>
            {
                shared.waiting = None;
                match result {
                    Ok(path) => {
                        let found = shared
                            .tiles
                            .iter_mut()
                            .find(|tile| tile.item.id == *message && tile.item.card == *card);
                        let video = found.as_ref().is_some_and(|tile| tile.item.video);
                        if let Some(tile) = found {
                            tile.item.path = Some(path.clone());
                        }
                        let path = path.clone();
                        self.open_shared(&path, video, cx);
                    }
                    Err(error) => {
                        let text = error.clone();
                        self.toast(text, cx);
                    }
                }
            }
            _ => {}
        }
    }

    /// Opens a downloaded file: a photo in the viewer, a video elsewhere.
    fn open_shared(&mut self, path: &Path, video: bool, cx: &mut Context<Self>) {
        if video {
            if let Err(error) = chirpy_core::opener::open_or_reveal(self.locale, path) {
                self.toast(error, cx);
            }
            return;
        }
        if let Some(shared) = &mut self.shared {
            shared.viewing = Some(path.to_owned());
        }
        self.overlay = Some(Overlay::Viewer(path.to_owned(), None));
    }

    /// Opens tile `index` (oldest-first order), downloading it first when
    /// it is not here.
    fn open_tile(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(shared) = &mut self.shared else {
            return;
        };
        let Some(tile) = shared.tiles.get(index) else {
            return;
        };
        match tile.item.path.clone() {
            Some(path) => {
                let video = tile.item.video;
                self.open_shared(&path, video, cx);
            }
            None => {
                let (id, card) = (tile.item.id.clone(), tile.item.card);
                shared.waiting = Some((id.clone(), card));
                let key = shared.key.clone();
                self.manager.send_in_chat(
                    &key,
                    Command::Download {
                        manual: true,
                        card,
                        chat: key.chat.clone(),
                        message: id,
                    },
                );
            }
        }
        cx.notify();
    }

    /// Asks for the page of older items before the oldest one shown.
    fn show_older_media(&mut self, cx: &mut Context<Self>) {
        let Some(shared) = &mut self.shared else {
            return;
        };
        let Some(oldest) = shared.tiles.first().map(|tile| tile.item.id.clone()) else {
            return;
        };
        let around = Some(oldest);
        shared.asked = Some(around.clone());
        let key = shared.key.clone();
        self.manager.send_in_chat(
            &key,
            Command::LoadChatMedia {
                chat: key.chat.clone(),
                around,
            },
        );
        cx.notify();
    }

    pub(crate) fn shared_media_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        let mut panel = v_flex().gap(px(12.)).child(
            div()
                .text_size(size::TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(translated(locale, "Media")),
        );
        let Some(shared) = &self.shared else {
            return panel.into_any_element();
        };
        if !shared.loaded {
            panel = panel.child(
                div()
                    .text_color(tokens.muted_foreground)
                    .child(translated(locale, "Loading…")),
            );
        } else if shared.tiles.is_empty() {
            panel = panel.child(
                div()
                    .text_color(tokens.muted_foreground)
                    .child(translated(locale, "No media")),
            );
        } else {
            // Newest first, as the info panel lists them.
            let tiles = shared
                .tiles
                .iter()
                .enumerate()
                .rev()
                .map(|(index, tile)| self.tile(index, tile, tokens, cx));
            panel = panel.child(h_flex().flex_wrap().gap(px(6.)).children(tiles));
        }
        if shared.more && shared.asked.is_none() {
            panel = panel.child(
                h_flex().justify_center().child(
                    button(
                        "shared-media-older",
                        translated(locale, "Show older"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_older_media(cx))),
                ),
            );
        }
        panel
            .child(
                h_flex().justify_end().child(
                    button(
                        "shared-media-close",
                        translated(locale, "Close"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.dismiss(&crate::shell::Dismiss, window, cx)
                        },
                    )),
                ),
            )
            .into_any_element()
    }

    fn tile(
        &self,
        index: usize,
        tile: &Tile,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let item = &tile.item;
        let frame = div()
            .id(SharedString::from(format!(
                "shared-media-{}-{}",
                item.id,
                item.card.map_or(0, |card| card + 1)
            )))
            .reachable(tokens)
            .labelled(chirpy_core::util::chat_stamp(self.locale, item.timestamp).into())
            .relative()
            .w(px(TILE))
            .h(px(TILE))
            .rounded(px(6.))
            .overflow_hidden()
            .bg(tokens.muted)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_tile(index, cx)));
        // The stored preview is cheap to draw; the file itself may be a
        // full-size photo, and the grid can hold two hundred.
        let picture = match (&tile.preview, &item.path) {
            (Some(preview), _) => Some(img(preview.clone())),
            (None, Some(path)) if !item.video => Some(img(path.clone())),
            _ => None,
        };
        frame
            .when_some(picture, |frame, picture| {
                frame.child(picture.size_full().object_fit(ObjectFit::Cover))
            })
            .when(item.video, |frame| {
                frame.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon_of(IconName::Play, tokens.foreground)),
                )
            })
            .into_any_element()
    }
}
