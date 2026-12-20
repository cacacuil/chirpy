//! A chat's shared media, opened from the chat's menu: three tabs, Media (a
//! grid of its photos and videos, newest first), Docs and Links (the same
//! lists as egui's info panel, from `Command::ListChatShared`). A photo or
//! video opens in the panel itself (downloaded first when it is not here
//! yet): the arrow keys step through the album, a video plays in place
//! through the bubbles' player (space pauses, M mutes, S cycles the speed),
//! and Escape comes back to the grid. A document goes to its message and a
//! link opens in the browser. The worker answers a page of the newest 200
//! photos and clips; "Show older" asks for the page around the oldest item
//! shown.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FocusHandle, FontWeight, Image, ImageFormat,
    InteractiveElement as _, IntoElement, KeyDownEvent, ObjectFit, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window, div, img,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::archive::GALLERY_PAGE;
use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{AccountId, ChatMedia, MediaItem};
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::video::Stage;
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// How wide and tall each square of the grid is.
const TILE: f32 = 96.;

/// One photo or video of the grid.
struct Tile {
    item: MediaItem,
    /// The stored preview, decoded once.
    preview: Option<Arc<Image>>,
}

/// The tabs, as egui's info panel lists them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Media,
    Docs,
    Links,
}

/// The request number of each listing asked for, so a late answer to an
/// earlier one is told apart.
static REQUESTS: AtomicU64 = AtomicU64::new(1);

/// The shared media panel's state.
pub(crate) struct SharedMedia {
    key: ChatKey,
    tab: Tab,
    /// Oldest first, as the worker sends them.
    tiles: Vec<Tile>,
    /// Whether the first page has arrived.
    loaded: bool,
    /// The `around` of the page asked for and not yet answered.
    asked: Option<Option<String>>,
    /// Whether older pages may exist.
    more: bool,
    /// The downloads asked for here and not yet answered: message id and card.
    waiting: HashSet<(String, Option<usize>)>,
    /// The tile the panel shows large, an index into `tiles`.
    viewing: Option<usize>,
    /// The documents and links, once listed.
    listing: Option<ChatMedia>,
    /// The listing asked for and not yet answered, and whether it failed.
    request: u64,
    failed: bool,
    /// Takes the keys while a tile is shown large.
    focus: FocusHandle,
}

impl SharedMedia {
    /// Whether a tile is shown large.
    pub(crate) fn is_viewing(&self) -> bool {
        self.viewing.is_some()
    }

    fn new(key: ChatKey, focus: FocusHandle) -> Self {
        Self {
            key,
            tab: Tab::Media,
            tiles: Vec::new(),
            loaded: false,
            asked: Some(None),
            more: false,
            waiting: HashSet::new(),
            viewing: None,
            listing: None,
            request: 0,
            failed: false,
            focus,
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
        let mut shared = SharedMedia::new(key.clone(), cx.focus_handle());
        self.ask_shared_listing(&mut shared);
        self.shared = Some(shared);
        self.overlay = Some(Overlay::SharedMedia(key));
        cx.notify();
    }

    /// Asks for the chat's documents and links.
    fn ask_shared_listing(&self, shared: &mut SharedMedia) {
        shared.request = REQUESTS.fetch_add(1, Ordering::Relaxed);
        shared.failed = false;
        self.manager.send_in_chat(
            &shared.key,
            Command::ListChatShared {
                chat: shared.key.chat.clone(),
                request: shared.request,
            },
        );
    }

    /// Leaves the panel: closes it and forgets what it held.
    pub(crate) fn close_shared_media(&mut self, cx: &mut Context<Self>) {
        if self
            .shared
            .as_ref()
            .is_some_and(|shared| shared.viewing.is_some())
        {
            self.stop_video(cx);
        }
        self.shared = None;
        self.overlay = None;
    }

    /// Escape: back from a large tile to the tabs, else out of the panel.
    pub(crate) fn dismiss_shared_media(&mut self, cx: &mut Context<Self>) {
        match &mut self.shared {
            Some(shared) if shared.viewing.is_some() => {
                shared.viewing = None;
                self.stop_video(cx);
            }
            _ => self.close_shared_media(cx),
        }
    }

    /// Takes in the worker's answers for the open panel.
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
            Event::ChatShared { request, result } if *request == shared.request => match result {
                Ok(listing) => shared.listing = Some(listing.clone()),
                Err(_) => shared.failed = true,
            },
            // A document or link was filed, edited or removed meanwhile.
            Event::ChatSharedChanged(chat) if *chat == shared.key.chat => {
                let request = REQUESTS.fetch_add(1, Ordering::Relaxed);
                shared.request = request;
                shared.failed = false;
                let key = shared.key.clone();
                self.manager.send_in_chat(
                    &key,
                    Command::ListChatShared {
                        chat: key.chat.clone(),
                        request,
                    },
                );
            }
            Event::Media {
                card,
                chat,
                message,
                result,
            } if *chat == shared.key.chat && shared.waiting.remove(&(message.clone(), *card)) => {
                match result {
                    Ok(path) => {
                        let found = shared
                            .tiles
                            .iter()
                            .position(|tile| tile.item.id == *message && tile.item.card == *card);
                        if let Some(at) = found {
                            shared.tiles[at].item.path = Some(path.clone());
                            // A clip the reader stepped to starts once it is here.
                            if shared.viewing == Some(at) && shared.tiles[at].item.video {
                                let (id, path) = (message.clone(), path.clone());
                                self.play_video(&id, &path, cx);
                            }
                        }
                    }
                    Err(error) => {
                        let text = error.clone();
                        self.toast(text, cx);
                    }
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// Shows tile `index` (oldest-first order) large, downloading it first
    /// when it is not here.
    fn view_tile(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(shared) = &mut self.shared else {
            return;
        };
        let Some(tile) = shared.tiles.get(index) else {
            return;
        };
        let was = shared.viewing.replace(index);
        let (id, card) = (tile.item.id.clone(), tile.item.card);
        let key = shared.key.clone();
        let fetch = tile.item.path.is_none() && shared.waiting.insert((id.clone(), card));
        if was != Some(index) {
            self.stop_video(cx);
        }
        if fetch {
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
        cx.notify();
    }

    /// Steps the large tile through the album, stopping at either end.
    fn step_album(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(shared) = &self.shared else {
            return;
        };
        let Some(next) = shared
            .viewing
            .and_then(|at| at.checked_add_signed(delta))
            .filter(|next| *next < shared.tiles.len())
        else {
            return;
        };
        self.view_tile(next, cx);
    }

    /// The keys over a large tile: the arrows step, and over a clip space
    /// plays or pauses, M mutes and S cycles the speed.
    fn album_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() {
            return;
        }
        let Some(shared) = &self.shared else {
            return;
        };
        let current = shared
            .viewing
            .and_then(|at| shared.tiles.get(at))
            .filter(|tile| tile.item.video)
            .map(|tile| (tile.item.id.clone(), tile.item.path.clone()));
        match keystroke.key.as_str() {
            "left" => self.step_album(-1, cx),
            "right" => self.step_album(1, cx),
            "space" => {
                if let Some((id, Some(path))) = current {
                    self.play_video(&id, &path, cx);
                }
            }
            "m" if current.is_some() => {
                self.video.player.toggle_mute();
                cx.notify();
            }
            "s" if current.is_some() => {
                self.video.player.cycle_speed();
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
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

    /// A tab's label, with the words' context for translators.
    fn tab_label(&self, tab: Tab) -> SharedString {
        let label = match tab {
            Tab::Media => chirpy_core::i18n::pgettext(self.locale, "info tab", "Media"),
            Tab::Docs => chirpy_core::i18n::pgettext(self.locale, "info tab", "Docs"),
            Tab::Links => chirpy_core::i18n::pgettext(self.locale, "info tab", "Links"),
        };
        label.into_owned().into()
    }

    pub(crate) fn shared_media_panel(
        &self,
        tokens: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let Some(shared) = &self.shared else {
            return div().into_any_element();
        };
        if let Some(at) = shared.viewing {
            if !shared.focus.contains_focused(window, cx) {
                window.focus(&shared.focus, cx);
            }
            return self.album_view(shared, at, tokens, window, cx);
        }
        let mut panel = v_flex().gap(px(12.)).child(
            div()
                .text_size(size::title())
                .font_weight(FontWeight::SEMIBOLD)
                .child(translated(locale, "Media")),
        );
        let counts = [
            (Tab::Media, shared.tiles.len()),
            (
                Tab::Docs,
                shared
                    .listing
                    .as_ref()
                    .map_or(0, |listing| listing.docs.len()),
            ),
            (
                Tab::Links,
                shared
                    .listing
                    .as_ref()
                    .map_or(0, |listing| listing.links.len()),
            ),
        ];
        let tabs = counts.into_iter().map(|(tab, count)| {
            crate::inbox::pill(
                SharedString::from(match tab {
                    Tab::Media => "shared-tab-media",
                    Tab::Docs => "shared-tab-docs",
                    Tab::Links => "shared-tab-links",
                }),
                shared.tab == tab,
                tokens,
            )
            .child(format!("{} {count}", self.tab_label(tab)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(shared) = &mut this.shared {
                    shared.tab = tab;
                }
                cx.notify();
            }))
        });
        panel = panel.child(h_flex().gap(px(6.)).children(tabs));
        panel = match shared.tab {
            Tab::Media => self.media_tab(panel, shared, tokens, cx),
            Tab::Docs => self.docs_tab(panel, shared, tokens, cx),
            Tab::Links => self.links_tab(panel, shared, tokens, cx),
        };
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

    fn media_tab(
        &self,
        mut panel: gpui::Div,
        shared: &SharedMedia,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let locale = self.locale;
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
    }

    /// What a Docs or Links tab says while its list is not here, or is cut.
    fn listing_state(
        &self,
        shared: &SharedMedia,
        cut: impl Fn(&ChatMedia) -> bool,
        tokens: &Tokens,
    ) -> Option<AnyElement> {
        let locale = self.locale;
        let note = |text: SharedString| {
            div()
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .child(text)
                .into_any_element()
        };
        match &shared.listing {
            None if shared.failed => Some(note(translated(locale, "Could not load this list."))),
            None => Some(note(translated(locale, "Loading…"))),
            Some(listing) if cut(listing) => Some(note(translated(
                locale,
                "Only the newest items are listed.",
            ))),
            Some(_) => None,
        }
    }

    fn docs_tab(
        &self,
        mut panel: gpui::Div,
        shared: &SharedMedia,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let locale = self.locale;
        panel = panel.children(self.listing_state(shared, |l| l.docs_truncated, tokens));
        let Some(listing) = &shared.listing else {
            return panel;
        };
        if listing.docs.is_empty() {
            return panel.child(self.empty_state(
                IconName::File,
                "No documents",
                "Files shared in this chat will show here.",
                tokens,
            ));
        }
        for (index, message) in listing.docs.iter().enumerate() {
            let chirpy_core::model::Content::Document {
                media,
                file_name,
                pages,
                ..
            } = &message.content
            else {
                continue;
            };
            let pages = pages.filter(|pages| *pages > 0).map(|pages| {
                chirpy_core::i18n::fill(
                    &chirpy_core::i18n::ngettext(locale, "{n} page", "{n} pages", pages),
                    &[("n", &pages.to_string())],
                )
            });
            let detail = [
                pages,
                Some(chirpy_core::util::bytes(media.size)),
                Some(chirpy_core::util::chat_stamp(locale, message.timestamp)),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            let id = message.id.clone();
            panel = panel.child(
                self.list_row(
                    ("shared-doc", index),
                    IconName::File,
                    file_name,
                    &detail,
                    tokens,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.close_shared_media(cx);
                    this.go_to_message(&id, cx);
                })),
            );
        }
        panel
    }

    fn links_tab(
        &self,
        mut panel: gpui::Div,
        shared: &SharedMedia,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let locale = self.locale;
        panel = panel.children(self.listing_state(shared, |l| l.links_truncated, tokens));
        let Some(listing) = &shared.listing else {
            return panel;
        };
        if listing.links.is_empty() {
            return panel.child(self.empty_state(
                IconName::ExternalLink,
                "No links",
                "Links shared in this chat will show here.",
                tokens,
            ));
        }
        for (index, link) in listing.links.iter().enumerate() {
            let title = link.title.as_deref().unwrap_or(&link.url);
            let detail = format!(
                "{} · {}",
                chirpy_core::util::domain(&link.url),
                chirpy_core::util::chat_stamp(locale, link.timestamp)
            );
            let url = link.url.clone();
            panel = panel.child(
                self.list_row(
                    ("shared-link", index),
                    IconName::ExternalLink,
                    title,
                    &detail,
                    tokens,
                )
                .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                    crate::invite::open_url(&url, window, cx)
                })),
            );
        }
        panel
    }

    /// An empty list: what is missing and what will show here.
    fn empty_state(
        &self,
        icon: IconName,
        title: &'static str,
        hint: &'static str,
        tokens: &Tokens,
    ) -> AnyElement {
        v_flex()
            .py(px(24.))
            .gap(px(6.))
            .items_center()
            .text_color(tokens.muted_foreground)
            .child(icon_of(icon, tokens.muted_foreground))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tokens.foreground)
                    .child(translated(self.locale, title)),
            )
            .child(
                div()
                    .text_size(size::meta())
                    .child(translated(self.locale, hint)),
            )
            .into_any_element()
    }

    /// One document or link: an icon in a tile, a title and a detail line.
    fn list_row(
        &self,
        id: (&'static str, usize),
        icon: IconName,
        title: &str,
        detail: &str,
        tokens: &Tokens,
    ) -> gpui::Stateful<gpui::Div> {
        h_flex()
            .id(id)
            .reachable_on(tokens.muted, tokens)
            .labelled(format!("{title}, {detail}").into())
            .gap(px(12.))
            .p(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|style| style.bg(tokens.muted))
            .child(
                div()
                    .size(px(40.))
                    .flex_shrink_0()
                    .rounded(px(8.))
                    .bg(tokens.muted)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon_of(icon, tokens.accent)),
            )
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(title.to_owned()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(detail.to_owned()),
                    ),
            )
    }

    /// A tile shown large: its picture, or its clip with the player's
    /// controls, between the arrows that step through the album.
    fn album_view(
        &self,
        shared: &SharedMedia,
        at: usize,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let Some(tile) = shared.tiles.get(at) else {
            return div().into_any_element();
        };
        let item = &tile.item;
        let viewport = window.viewport_size();
        let room = (
            crate::scale::points(viewport.width) - 260.,
            crate::scale::points(viewport.height) - 300.,
        );
        let waiting = item.path.is_none();
        let stage = if item.video {
            let width = room.0.min(room.1 * 16. / 9.).max(120.);
            let size = (width, width * 9. / 16.);
            let poster = match &tile.preview {
                Some(preview) => img(preview.clone())
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                None => div().size_full().bg(tokens.muted).into_any_element(),
            };
            let (id, path) = (item.id.clone(), item.path.clone());
            let click = cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(path) = &path {
                    this.play_video(&id, path, cx);
                }
            });
            self.video_stage(
                &item.id,
                poster,
                Stage {
                    seconds: None,
                    note: false,
                    size,
                },
                click,
                tokens,
                cx,
            )
        } else {
            let picture = match (&item.path, &tile.preview) {
                (Some(path), _) => Some(img(path.clone())),
                (None, Some(preview)) => Some(img(preview.clone())),
                _ => None,
            };
            div()
                .w(px(room.0))
                .h(px(room.1))
                .flex()
                .items_center()
                .justify_center()
                .when_some(picture, |frame, picture| {
                    frame.child(
                        picture
                            .max_w(px(room.0))
                            .max_h(px(room.1))
                            .object_fit(ObjectFit::Contain),
                    )
                })
                .into_any_element()
        };
        let arrow =
            |id: &'static str, icon: IconName, label: &'static str, delta: isize, enabled: bool| {
                div()
                    .id(id)
                    .size(px(36.))
                    .flex_shrink_0()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .reachable(tokens)
                    .labelled(translated(locale, label))
                    .when(enabled, |arrow| {
                        arrow
                            .cursor_pointer()
                            .hover(|style| style.bg(tokens.muted))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.step_album(delta, cx)
                            }))
                    })
                    .child(icon_of(
                        icon,
                        if enabled {
                            tokens.foreground
                        } else {
                            tokens.muted_foreground.opacity(0.4)
                        },
                    ))
            };
        v_flex()
            .key_context("Album")
            .track_focus(&shared.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.album_key(event, cx)))
            .gap(px(10.))
            .items_center()
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(
                        button(
                            "shared-media-back",
                            translated(locale, "Back"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| {
                                this.dismiss(&crate::shell::Dismiss, window, cx)
                            },
                        )),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(format!(
                                "{} · {}",
                                chirpy_core::util::chat_stamp(locale, item.timestamp),
                                format_args!("{} / {}", at + 1, shared.tiles.len())
                            )),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .justify_center()
                    .child(arrow(
                        "shared-media-previous",
                        IconName::ChevronLeft,
                        "Previous",
                        -1,
                        at > 0,
                    ))
                    .child(stage)
                    .child(arrow(
                        "shared-media-next",
                        IconName::ChevronRight,
                        "Next",
                        1,
                        at + 1 < shared.tiles.len(),
                    )),
            )
            .when(waiting && !item.video, |column| {
                column.child(
                    div()
                        .text_color(tokens.muted_foreground)
                        .child(translated(locale, "Loading…")),
                )
            })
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
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.view_tile(index, cx)));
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
