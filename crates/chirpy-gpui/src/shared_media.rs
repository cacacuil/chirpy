//! A chat's shared media, opened from the chat's menu, and the viewer a
//! photo clicked in a chat opens on the same album: three tabs, Media (a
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
use gpui_component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::archive::GALLERY_PAGE;
use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{AccountId, ChatMedia, DecodedImage, MediaItem};
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::video::Stage;
use crate::widgets::{Look, Reachable as _, avatar_sized, button, icon_of, translated};

/// How wide and tall each square of the grid is.
const TILE: f32 = 96.;
/// The viewer's top bar, its strip of thumbnails, and the room beside the
/// picture for the arrows.
const VIEWER_HEAD: f32 = 64.;
const VIEWER_FOOT: f32 = 68.;
const VIEWER_SIDE: f32 = 80.;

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
    /// Opened on a message of the chat rather than from the grid: leaving
    /// the picture leaves the panel too, and All media shows the grid.
    from_chat: bool,
    /// The viewer's strip of thumbnails, kept on the one shown.
    strip: gpui::ScrollHandle,
    /// The viewer's quick reactions are open.
    reacting: bool,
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
            from_chat: false,
            strip: gpui::ScrollHandle::new(),
            reacting: false,
        }
    }

    /// The tile shown large.
    fn viewed(&self) -> Option<&Tile> {
        self.viewing.and_then(|at| self.tiles.get(at))
    }

    /// Takes in a page, keeping what is already shown and each item once.
    fn merge(&mut self, items: Vec<MediaItem>) -> bool {
        let before = self.tiles.len();
        // The tile shown large stays shown when a page lands around it.
        let viewed = self
            .viewed()
            .map(|tile| (tile.item.id.clone(), tile.item.card));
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
        if let Some((id, card)) = viewed {
            self.viewing = self
                .tiles
                .iter()
                .position(|tile| tile.item.id == id && tile.item.card == card);
            if let Some(at) = self.viewing {
                self.strip.scroll_to_item(at);
            }
        }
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

    /// Shows `items`, the album pictures of one of `key`'s messages, large,
    /// with the rest of the chat's photos and clips around them to step
    /// through: a picture clicked in a chat opens here.
    pub(crate) fn view_in_album(
        &mut self,
        key: ChatKey,
        items: Vec<MediaItem>,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = items.first().map(|item| item.id.clone()) else {
            return;
        };
        self.manager.send_in_chat(
            &key,
            Command::LoadChatMedia {
                chat: key.chat.clone(),
                around: Some(id.clone()),
            },
        );
        let mut shared = SharedMedia::new(key.clone(), cx.focus_handle());
        shared.asked = Some(Some(id));
        shared.from_chat = true;
        shared.merge(items);
        shared.viewing = Some(0);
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
            Some(shared) if shared.viewing.is_some() && !shared.from_chat => {
                shared.viewing = None;
                shared.reacting = false;
                self.stop_video(cx);
            }
            _ => self.close_shared_media(cx),
        }
    }

    /// A picture the worker decoded for the clipboard goes on it.
    pub(crate) fn follow_clipboard(&mut self, event: &Event, cx: &mut Context<Self>) {
        let Event::ClipboardImage(result) = event else {
            return;
        };
        let copied = result.as_ref().map_err(String::clone).and_then(copy_image);
        if let Err(error) = &copied {
            log::warn!("could not copy the image: {error}");
        }
        let said = match copied {
            Ok(()) => translated(self.locale, "Image copied"),
            Err(_) => translated(self.locale, "Could not copy the image"),
        };
        self.toast(said, cx);
    }

    /// The right-click menu of the viewer's picture.
    fn picture_menu(
        &self,
        account: &AccountId,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let shell = cx.entity().downgrade();
        let (locale, account) = (self.locale, account.clone());
        move |menu, _, _| {
            let (shell, account, path) = (shell.clone(), account.clone(), path.clone());
            menu.item(
                PopupMenuItem::new(translated(locale, "Copy image")).on_click(
                    move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                        let _ = shell.update(cx, |shell, _| {
                            shell
                                .manager
                                .send(&account, Command::PrepareClipboardImage(path.clone()))
                        });
                    },
                ),
            )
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
        shared.reacting = false;
        shared.strip.scroll_to_item(index);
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
        let key = shared.key.clone();
        let mut panel = v_flex().gap(px(12.)).child(
            h_flex()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .text_size(size::title())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(translated(locale, "Media")),
                )
                // Every downloaded picture, video, audio and document of the
                // chat, not only the pages listed here, into one folder.
                .child(
                    button(
                        "shared-media-save-all",
                        translated(locale, "Save all…"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, _| {
                            this.manager.send(
                                &key.account,
                                Command::SaveChatAttachments {
                                    chat: key.chat.clone(),
                                },
                            );
                        },
                    )),
                ),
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
    /// The viewer: the window darkened edge to edge around one photo or clip,
    /// who sent it and when above, the chat's other pictures in a strip
    /// below, arrows on either side, and what can be done with the message
    /// (only while its chat is the one open, whose message it is).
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
            crate::scale::points(viewport.width) - 2. * VIEWER_SIDE,
            crate::scale::points(viewport.height) - VIEWER_HEAD - VIEWER_FOOT - 24.,
        );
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
                    fetch: None,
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
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .when_some(picture, |frame, picture| {
                    let picture = self.with_full_images(
                        picture
                            .max_w(px(room.0))
                            .max_h(px(room.1))
                            .object_fit(ObjectFit::Contain),
                    );
                    // Only a picture that has arrived can be copied.
                    match &item.path {
                        Some(path) => {
                            frame.child(div().id("viewer-picture").child(picture).context_menu(
                                self.picture_menu(&shared.key.account, path.clone(), cx),
                            ))
                        }
                        None => frame.child(picture),
                    }
                })
                .when(item.path.is_none(), |frame| {
                    frame.child(
                        div()
                            .absolute()
                            .bottom(px(12.))
                            .text_color(tokens.muted_foreground)
                            .child(translated(locale, "Loading…")),
                    )
                })
                .into_any_element()
        };
        let arrow = |id: &'static str, icon: IconName, label: &'static str, delta: isize| {
            crate::calls::round(id, icon, tokens.foreground, tokens)
                .size(px(44.))
                .bg(tokens.panel.opacity(0.7))
                .labelled(translated(locale, label))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.step_album(delta, cx)),
                )
        };
        let body = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(stage)
            .when(at > 0, |body| {
                body.child(
                    div()
                        .absolute()
                        .left(px(16.))
                        .top_0()
                        .bottom_0()
                        .flex()
                        .items_center()
                        .child(arrow(
                            "viewer-previous",
                            IconName::ChevronLeft,
                            "Previous",
                            -1,
                        )),
                )
            })
            .when(at + 1 < shared.tiles.len(), |body| {
                body.child(
                    div()
                        .absolute()
                        .right(px(16.))
                        .top_0()
                        .bottom_0()
                        .flex()
                        .items_center()
                        .child(arrow("viewer-next", IconName::ChevronRight, "Next", 1)),
                )
            });
        v_flex()
            .id("viewer")
            .absolute()
            .inset_0()
            .occlude()
            .bg(tokens.background)
            .text_color(tokens.foreground)
            .key_context("Album")
            .track_focus(&shared.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.album_key(event, cx)))
            .child(self.viewer_head(shared, item, tokens, cx))
            .child(body)
            .when(shared.reacting, |viewer| {
                viewer.child(self.viewer_reactions(&item.id, tokens, cx))
            })
            .child(self.viewer_strip(shared, at, tokens, cx))
            .into_any_element()
    }

    /// Whether the viewer may act on its message: its chat is the one open,
    /// where the message's actions live.
    fn viewer_acts(&self, shared: &SharedMedia) -> bool {
        self.open_key() == Some(&shared.key)
    }

    /// The viewer's top: back, who sent the picture and when, and what can
    /// be done with it.
    fn viewer_head(
        &self,
        shared: &SharedMedia,
        item: &MediaItem,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = self.locale;
        let account = &shared.key.account;
        let mine = item.sender.is_empty()
            || self
                .thread
                .as_ref()
                .and_then(|thread| thread.messages.iter().find(|m| m.id == item.id))
                .is_some_and(|message| message.from_me);
        let name = if mine {
            translated(locale, "You").to_string()
        } else {
            self.manager
                .store()
                .person_name(account, &item.sender, item.sender_name.as_deref())
                .unwrap_or_else(|| {
                    chirpy_core::util::phone(item.sender.split('@').next().unwrap_or_default())
                })
        };
        let picture = (!mine)
            .then(|| self.profile_picture(account, &item.sender, false))
            .flatten();
        let stamp = chirpy_core::util::chat_stamp(locale, item.timestamp);
        let acts = self.viewer_acts(shared);
        let starred = self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.stars.contains(&item.id));
        let tool = |id: &'static str, icon: IconName, label: SharedString, color| {
            crate::calls::round(id, icon, color, tokens)
                .size(px(40.))
                .labelled(label)
        };
        let message = item.id.clone();
        let path = item.path.clone();
        h_flex()
            .h(px(VIEWER_HEAD))
            .flex_shrink_0()
            .px(px(16.))
            .gap(px(12.))
            .items_center()
            .child(
                tool(
                    "viewer-back",
                    IconName::ChevronLeft,
                    translated(locale, "Back"),
                    tokens.foreground,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.dismiss(&crate::shell::Dismiss, window, cx)
                })),
            )
            .child(avatar_sized(
                picture,
                &name,
                chirpy_core::model::ChatKind::Direct,
                36.,
                tokens,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(format!(
                                "{stamp} · {} / {}",
                                shared.viewing.map_or(0, |at| at + 1),
                                shared.tiles.len()
                            )),
                    ),
            )
            .when_some(path.filter(|_| acts), |row, path| {
                let name = self
                    .message(&message)
                    .map(|message| chirpy_core::messages::attachment_name(&message.content, &path))
                    .unwrap_or_else(|| {
                        path.file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    });
                row.child(
                    tool(
                        "viewer-save",
                        IconName::Download,
                        translated(locale, "Save as…"),
                        tokens.foreground,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, _| {
                            if let Some(thread) = &this.thread {
                                this.manager.send_in_chat(
                                    &thread.key,
                                    Command::SaveAttachmentAs {
                                        source: path.clone(),
                                        name: name.clone(),
                                    },
                                );
                            }
                        },
                    )),
                )
            })
            .when(acts, |row| {
                let (star, forward, delete) = (message.clone(), message.clone(), message.clone());
                row.child(
                    tool(
                        "viewer-star",
                        IconName::Star,
                        if starred {
                            translated(locale, "Unstar")
                        } else {
                            translated(locale, "Star")
                        },
                        if starred {
                            tokens.accent
                        } else {
                            tokens.foreground
                        },
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| this.toggle_star(&star, window, cx),
                    )),
                )
                .child(
                    tool(
                        "viewer-forward",
                        IconName::Forward,
                        translated(locale, "Forward…"),
                        tokens.foreground,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.close_shared_media(cx);
                            this.start_forward(&forward, window, cx)
                        },
                    )),
                )
                .child(
                    tool(
                        "viewer-delete",
                        IconName::Trash,
                        translated(locale, "Delete for me"),
                        tokens.foreground,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.viewer_delete(&delete, window, cx)
                        },
                    )),
                )
            })
    }

    /// The viewer's foot: All media, the strip of the chat's pictures with
    /// the one shown ringed, then react, reply and Done.
    fn viewer_strip(
        &self,
        shared: &SharedMedia,
        at: usize,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let locale = self.locale;
        let acts = self.viewer_acts(shared);
        let id = shared.tiles.get(at).map(|tile| tile.item.id.clone());
        let thumbs = shared.tiles.iter().enumerate().map(|(index, tile)| {
            let current = index == at;
            let picture = match (&tile.preview, &tile.item.path) {
                (Some(preview), _) => Some(img(preview.clone())),
                (None, Some(path)) if !tile.item.video => Some(img(path.clone())),
                _ => None,
            };
            div()
                .id(SharedString::from(format!(
                    "viewer-thumb-{}-{}",
                    tile.item.id,
                    tile.item.card.map_or(0, |card| card + 1)
                )))
                .relative()
                .flex_shrink_0()
                .size(px(44.))
                .rounded(px(6.))
                .overflow_hidden()
                .bg(tokens.muted)
                .border_2()
                .border_color(if current {
                    tokens.accent
                } else {
                    gpui::transparent_black()
                })
                .when(!current, |thumb| thumb.opacity(0.7))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.view_tile(index, cx)))
                .when_some(picture, |thumb, picture| {
                    thumb.child(picture.size_full().object_fit(ObjectFit::Cover))
                })
                .when(tile.item.video, |thumb| {
                    thumb.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon_of(IconName::Play, tokens.foreground)),
                    )
                })
        });
        h_flex()
            .h(px(VIEWER_FOOT))
            .flex_shrink_0()
            .px(px(16.))
            .gap(px(12.))
            .items_center()
            .border_t_1()
            .border_color(tokens.border)
            .child(
                button(
                    "viewer-all-media",
                    translated(locale, "All media"),
                    Look::Plain,
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(shared) = &mut this.shared {
                        shared.viewing = None;
                        shared.from_chat = false;
                        shared.reacting = false;
                    }
                    this.stop_video(cx);
                    cx.notify();
                })),
            )
            .child(
                h_flex()
                    .id("viewer-strip")
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .overflow_x_scroll()
                    .track_scroll(&shared.strip)
                    .children(thumbs),
            )
            .when(acts, |row| {
                let reply = id.clone();
                row.child(
                    crate::calls::round(
                        "viewer-react",
                        IconName::FaceSlightlySmiling,
                        tokens.foreground,
                        tokens,
                    )
                    .size(px(40.))
                    .labelled(translated(locale, "React"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if let Some(shared) = &mut this.shared {
                            shared.reacting = !shared.reacting;
                        }
                        cx.notify();
                    })),
                )
                .child(
                    button(
                        "viewer-reply",
                        translated(locale, "Reply"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.close_shared_media(cx);
                            if let Some(id) = &reply {
                                this.reply_to(id, window, cx);
                            }
                        },
                    )),
                )
            })
            .child(
                button(
                    "viewer-done",
                    translated(locale, "Done"),
                    Look::Primary,
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.close_shared_media(cx);
                    cx.notify();
                })),
            )
    }

    /// The quick reactions, over the viewer's foot.
    fn viewer_reactions(&self, id: &str, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .w_full()
            .justify_end()
            .px(px(16.))
            .pb(px(8.))
            .child(
                h_flex()
                    .gap(px(2.))
                    .px(px(6.))
                    .py(px(4.))
                    .rounded_full()
                    .bg(tokens.panel)
                    .border_1()
                    .border_color(tokens.border)
                    .text_size(px(22.))
                    .children(crate::bubble::QUICK_REACTIONS.into_iter().map(|emoji| {
                        let id = id.to_owned();
                        div()
                            .id(SharedString::from(format!("viewer-react-{emoji}")))
                            .size(px(36.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .reachable(tokens)
                            .cursor_pointer()
                            .hover(|style| style.bg(tokens.muted))
                            .child(emoji)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if let Some(shared) = &mut this.shared {
                                    shared.reacting = false;
                                }
                                this.react_to(&id, emoji, cx)
                            }))
                    })),
            )
            .into_any_element()
    }

    /// Deletes the shown message for us and moves on to the picture beside
    /// it, or closes the viewer when it was the last.
    fn viewer_delete(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_video(cx);
        self.delete_for_me(id, window, cx);
        let Some(shared) = &mut self.shared else {
            return;
        };
        shared.tiles.retain(|tile| tile.item.id != id);
        if shared.tiles.is_empty() {
            self.close_shared_media(cx);
        } else if let Some(at) = shared.viewing {
            let at = at.min(shared.tiles.len() - 1);
            shared.viewing = None;
            self.view_tile(at, cx);
        }
        cx.notify();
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

/// Puts a decoded picture on the system clipboard, through arboard rather
/// than GPUI, whose Linux backends put only text there. The handle stays
/// open: on X11 the copying program serves the data, and without the handle
/// the picture is left to a clipboard manager, if there is one.
fn copy_image(image: &DecodedImage) -> Result<(), String> {
    thread_local! {
        static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> =
            const { std::cell::RefCell::new(None) };
    }
    CLIPBOARD.with_borrow_mut(|slot| {
        let clipboard = match slot {
            Some(clipboard) => clipboard,
            None => slot.insert(arboard::Clipboard::new().map_err(|error| error.to_string())?),
        };
        clipboard
            .set_image(arboard::ImageData {
                width: image.width,
                height: image.height,
                bytes: std::borrow::Cow::Borrowed(&image.bytes),
            })
            .map_err(|error| error.to_string())
    })
}
