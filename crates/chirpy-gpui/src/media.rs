//! What a message holds besides text: pictures, videos, stickers, voice
//! notes, files, places, contacts, polls, business buttons, and what only
//! the phone can show.
//!
//! Attachments download through the number that owns the chat
//! (`Command::Download`): pictures, stickers and voice notes on their own
//! once they are on screen and within the automatic limit, anything else
//! when clicked. A clicked attachment that is not here yet opens, plays or
//! shows once its file arrives (`Event::Media`). Videos and files open in
//! the system's own app; pictures open in the window's viewer.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, FontWeight, Image, ImageFormat, ImageSource,
    InteractiveElement, IntoElement, ObjectFit, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledImage as _, Window, div, img,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::audio::State;
use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{
    AccountId, Content, InteractiveAction, InteractiveCard, MediaState, Message, PollState,
};

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// The largest a picture is drawn in a bubble.
const PICTURE_WIDTH: f32 = 280.;
const PICTURE_HEIGHT: f32 = 320.;
/// A sticker's side.
const STICKER: f32 = 140.;
/// How often a playing voice note's progress is redrawn.
const PLAYBACK_TICK: Duration = Duration::from_millis(100);

/// What to do with an attachment once its file arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Then {
    /// Show it in the window's viewer.
    View,
    /// Open it in the system's app.
    Open,
    /// Play it as a voice note.
    Play,
    /// Play or pause it in its bubble.
    PlayVideo,
    /// Only download it: a sticker or a GIF plays in its bubble by itself,
    /// so a click on one never opens anything.
    Fetch,
}

/// The open chat's attachments: what was asked for, how far downloads have
/// got, decoded previews, and what waits for a file.
#[derive(Default)]
pub(crate) struct Media {
    /// Messages whose automatic download was asked for, so it is asked once.
    asked: RefCell<HashSet<String>>,
    /// Decoded preview pictures by message.
    previews: RefCell<HashMap<String, Arc<Image>>>,
    /// How far each download has got, from 0 to 100.
    progress: HashMap<String, u8>,
    /// What each clicked attachment waits to do.
    then: HashMap<String, Then>,
    /// The audio sticker whose sound was asked for and is being fetched.
    sound: Option<String>,
    /// Messages whose link's larger picture was asked for, so it is asked once.
    links_asked: RefCell<HashSet<String>>,
    /// The larger picture of each message's link, once fetched.
    link_pictures: HashMap<String, PathBuf>,
    /// Polls whose earlier votes were asked of the phone, so each is asked
    /// once while the chat is open.
    polls_asked: RefCell<HashSet<String>>,
}

/// Whether `content` downloads on its own once seen: pictures, stickers,
/// voice notes and GIFs (short loops that play in place), within the size
/// limit. Other videos and files wait for a click.
fn automatic(content: &Content) -> bool {
    matches!(
        content,
        Content::Image { .. }
            | Content::Sticker { .. }
            | Content::Video { gif: true, .. }
            | Content::Audio {
                voice_note: true,
                ..
            }
    )
}

/// Picture size for a bubble, fitting `width` × `height` inside the box.
pub(crate) fn fitted(width: Option<u32>, height: Option<u32>, most: (f32, f32)) -> (f32, f32) {
    match (width, height) {
        (Some(width), Some(height)) if width > 0 && height > 0 => {
            let (width, height) = (width as f32, height as f32);
            let scale = (most.0 / width).min(most.1 / height).min(1.);
            ((width * scale).max(80.), (height * scale).max(80.))
        }
        _ => (most.0 * 0.85, most.0 * 0.64),
    }
}

/// `m:ss` for a voice note's clock.
fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl Shell {
    /// The body of a message that is not plain text.
    /// A caption with WhatsApp's markup and links, its words sweepable as a
    /// text message's are.
    fn caption_text(
        &self,
        message: &Message,
        caption: Option<&str>,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let caption = caption.filter(|caption| !caption.trim().is_empty())?;
        Some(
            crate::markup::Body::new(caption, &[], tokens).into_swept_element(
                SharedString::from(format!("caption-{}", message.id)),
                self.swept.as_ref(),
                tokens,
                cx.entity().downgrade(),
            ),
        )
    }

    pub(crate) fn content_body(
        &self,
        message: &Message,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.want(message);
        self.want_moving(message, cx);
        let locale = self.locale;
        match &message.content {
            Content::Image { caption, media, .. } => {
                let (width, height) = with_caption(
                    fitted(media.width, media.height, (PICTURE_WIDTH, PICTURE_HEIGHT)),
                    caption.as_deref(),
                );
                let picture = self.picture(message, media.path.as_deref(), width, height, tokens);
                // A GIF sent as a picture plays where it is: nothing to open.
                let picture = if media.path.as_deref().is_some_and(is_gif) {
                    picture
                } else {
                    self.clickable(message, Then::View, picture, cx)
                };
                captioned(
                    picture,
                    self.caption_text(message, caption.as_deref(), tokens, cx),
                    width,
                )
            }
            Content::Video {
                caption,
                media,
                seconds,
                gif,
                note,
            } => {
                let side = if *note {
                    (200., 200.)
                } else {
                    (PICTURE_WIDTH, PICTURE_HEIGHT)
                };
                let (width, height) = if *note {
                    side
                } else {
                    with_caption(fitted(media.width, media.height, side), caption.as_deref())
                };
                if !*gif {
                    let card = self.video_card(
                        message,
                        crate::video::Stage {
                            seconds: *seconds,
                            note: *note,
                            size: (width, height),
                            fetch: (media.path.is_none()
                                && matches!(media.state, MediaState::Idle))
                            .then_some(media.size),
                        },
                        tokens,
                        cx,
                    );
                    // Waiting for a click is said on the poster itself;
                    // the line below only follows a download or its failure.
                    let state = (!matches!(media.state, MediaState::Idle))
                        .then(|| self.download_line(message, tokens))
                        .flatten();
                    return captioned(
                        v_flex()
                            .gap(px(4.))
                            .child(card)
                            .when_some(state, |column, state| column.child(state))
                            .into_any_element(),
                        self.caption_text(message, caption.as_deref(), tokens, cx),
                        width,
                    );
                }
                let label = match (gif, seconds) {
                    (true, _) => "GIF".to_string(),
                    (false, Some(seconds)) => chirpy_core::util::duration(*seconds),
                    (false, None) => String::new(),
                };
                let picture = div()
                    .relative()
                    .child(self.picture(message, media.path.as_deref(), width, height, tokens))
                    .when(*note, |picture| picture.rounded_full().overflow_hidden())
                    .when(media.path.is_none(), |picture| {
                        picture.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .size(px(44.))
                                        .rounded_full()
                                        .bg(gpui::black().opacity(0.55))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icon_of(IconName::Play, gpui::white())),
                                ),
                        )
                    })
                    .when(!label.is_empty(), |picture| {
                        picture.child(
                            div()
                                .absolute()
                                .bottom(px(6.))
                                .left(px(6.))
                                .px(px(6.))
                                .rounded(px(4.))
                                .bg(gpui::black().opacity(0.55))
                                .text_color(gpui::white())
                                .text_size(size::meta())
                                .child(label),
                        )
                    })
                    .into_any_element();
                let state = self.download_line(message, tokens);
                // A GIF plays in its bubble; a click only fetches one that
                // is not here yet.
                let picture = if media.path.is_some() {
                    picture
                } else {
                    self.clickable(message, Then::Fetch, picture, cx)
                };
                captioned(
                    v_flex()
                        .gap(px(4.))
                        .child(picture)
                        .when_some(state, |column, state| column.child(state))
                        .into_any_element(),
                    self.caption_text(message, caption.as_deref(), tokens, cx),
                    width,
                )
            }
            Content::Sticker { media, audio, .. } => {
                let picture =
                    self.picture(message, media.path.as_deref(), STICKER, STICKER, tokens);
                // A sticker is not a photo: it opens no viewer, and a click
                // only fetches one that is not here yet.
                let picture = if media.path.is_some() {
                    picture
                } else {
                    self.clickable(message, Then::Fetch, picture, cx)
                };
                match audio {
                    Some(audio) => div()
                        .relative()
                        .child(picture)
                        .child(self.sticker_sound_badge(message, audio, tokens, cx))
                        .into_any_element(),
                    None => picture,
                }
            }
            Content::Audio {
                voice_note: true,
                waveform,
                seconds,
                ..
            } => self.voice_note(message, waveform, *seconds, tokens, cx),
            Content::Audio { media, seconds, .. } => {
                let name = media
                    .path
                    .as_deref()
                    .and_then(Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| translated(locale, "Audio").to_string());
                let detail = [
                    seconds.map(chirpy_core::util::duration),
                    (media.size > 0).then(|| chirpy_core::util::bytes(media.size)),
                ];
                self.file_card(message, IconName::Music, name, &detail, tokens, cx)
            }
            Content::Document {
                media,
                file_name,
                caption,
                pages,
            } => {
                let kind = Path::new(file_name)
                    .extension()
                    .map(|extension| extension.to_string_lossy().to_uppercase());
                let pages = pages.map(|pages| {
                    chirpy_core::i18n::fill(
                        &chirpy_core::i18n::ngettext(locale, "{n} page", "{n} pages", pages),
                        &[("n", &pages.to_string())],
                    )
                });
                let detail = [
                    (media.size > 0).then(|| chirpy_core::util::bytes(media.size)),
                    kind,
                    pages,
                ];
                captioned(
                    self.file_card(
                        message,
                        IconName::File,
                        file_name.clone(),
                        &detail,
                        tokens,
                        cx,
                    ),
                    self.caption_text(message, caption.as_deref(), tokens, cx),
                    PICTURE_WIDTH,
                )
            }
            Content::Location {
                latitude,
                longitude,
                name,
                address,
            } => self.place(
                message,
                *latitude,
                *longitude,
                name.clone(),
                address.clone(),
                None,
                tokens,
                cx,
            ),
            Content::LiveLocation {
                latitude,
                longitude,
                ended,
                ..
            } => self.place(
                message,
                *latitude,
                *longitude,
                Some(translated(locale, "Live location").to_string()),
                None,
                Some(if *ended {
                    translated(locale, "Sharing ended")
                } else {
                    translated(locale, "Newer positions are on the phone")
                }),
                tokens,
                cx,
            ),
            Content::Contact {
                display_name,
                vcard,
            } => self.contact_card(message, display_name, vcard, tokens, cx),
            Content::Poll {
                question,
                options,
                state,
            } => self.poll(message, question, options, state, tokens, cx),
            Content::Interactive { text, card } => match card {
                Some(card) => self.interactive(message, card, tokens, cx),
                None => crate::markup::Body::new(text, &[], tokens)
                    .into_element(SharedString::from(format!("body-{}", message.id))),
            },
            // WhatsApp gives a linked device a view-once message's keys
            // never, only a stub, so the card says what it was and where it
            // opens, as WhatsApp's own linked devices do.
            Content::PhoneOnly {
                view_once: true, ..
            } => view_once_card(
                message.content.summary_in(locale),
                translated(locale, "Open it on your phone"),
                tokens,
            ),
            Content::PhoneOnly { .. } => phone_only(
                translated(locale, "This message is only on your phone."),
                tokens,
            ),
            Content::Call { .. } => self.call_entry(message, tokens, cx),
            Content::StickerPack {
                name,
                publisher,
                count,
                caption,
            } => {
                let card = self.pack_card(message, name, publisher, *count, tokens, cx);
                let caption = self.caption_text(message, caption.as_deref(), tokens, cx);
                v_flex()
                    .gap(px(6.))
                    .child(card)
                    .children(caption)
                    .into_any_element()
            }
            other => div()
                .italic()
                .text_color(tokens.muted_foreground)
                .child(other.summary_in(locale))
                .into_any_element(),
        }
    }

    /// A shared contact: its name and number, with Message (the person's
    /// chat on this number) and, while they are not saved, Add contact.
    fn contact_card(
        &self,
        message: &Message,
        name: &str,
        vcard: &str,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let number = vcard_number(vcard);
        let account = self
            .thread
            .as_ref()
            .map(|thread| thread.key.account.clone());
        let target = account.as_ref().and_then(|account| {
            let request = chirpy_core::target::parse(&number)?;
            Some(chirpy_core::store::ChatKey::new(
                account.clone(),
                request.chat,
            ))
        });
        let saved = target.as_ref().is_some_and(|key| {
            self.manager
                .store()
                .account(&key.account)
                .and_then(|state| state.contacts.get(&key.chat))
                .is_some_and(|contact| contact.saved)
        });
        let actions = target.map(|key| {
            let open = key.clone();
            let open_name = name.to_owned();
            let add_name = name.to_owned();
            let add_number = number.clone();
            h_flex()
                .gap(px(6.))
                .child(
                    button(
                        SharedString::from(format!("contact-message-{}", message.id)),
                        translated(self.locale, "Message"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            if this
                                .manager
                                .store()
                                .chat(&open)
                                .is_some_and(|chat| chat.locked)
                            {
                                return;
                            }
                            this.manager
                                .ensure_chat(&open.account, &open.chat, &open_name);
                            this.show_chat(open.clone(), None, window, cx);
                        },
                    )),
                )
                .when(!saved, |row| {
                    row.child(
                        button(
                            SharedString::from(format!("contact-add-{}", message.id)),
                            translated(self.locale, "Add contact"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                this.start_add_contact(
                                    key.account.clone(),
                                    &add_number,
                                    &add_name,
                                    window,
                                    cx,
                                )
                            },
                        )),
                    )
                })
        });
        v_flex()
            .w(px(260.))
            .gap(px(8.))
            .p(px(10.))
            .rounded(px(8.))
            .bg(tokens.muted)
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(icon_of(IconName::User, tokens.accent))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(name.to_owned()),
                            )
                            .when(!number.is_empty(), |column| {
                                column.child(
                                    div()
                                        .text_size(size::meta())
                                        .text_color(tokens.muted_foreground)
                                        .child(number.clone()),
                                )
                            }),
                    ),
            )
            .children(actions)
            .into_any_element()
    }

    /// Asks once for `message`'s attachment when it downloads on its own.
    fn want(&self, message: &Message) {
        let Some(thread) = &self.thread else {
            return;
        };
        let Some(media) = message.content.media() else {
            return;
        };
        if media.path.is_some()
            || !automatic(&message.content)
            || !media.is_within_download_limit()
            || !matches!(media.state, MediaState::Idle)
            || !thread.media.asked.borrow_mut().insert(message.id.clone())
        {
            return;
        }
        self.manager.send_in_chat(
            &thread.key,
            Command::Download {
                manual: false,
                card: None,
                chat: thread.key.chat.clone(),
                message: message.id.clone(),
            },
        );
    }

    /// A picture: the file when it is here, else the preview the message
    /// carried, else a quiet box of the same size.
    pub(crate) fn picture(
        &self,
        message: &Message,
        path: Option<&Path>,
        width: f32,
        height: f32,
        tokens: &Tokens,
    ) -> AnyElement {
        self.picture_shaped(message, path, width, height, false, tokens)
    }

    /// [`Self::picture`], a circle when `round`: GPUI clips only pictures to
    /// a corner radius, so the picture and the box carry it themselves.
    pub(crate) fn picture_shaped(
        &self,
        message: &Message,
        path: Option<&Path>,
        width: f32,
        height: f32,
        round: bool,
        tokens: &Tokens,
    ) -> AnyElement {
        let frame = div()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .bg(tokens.muted)
            .when(round, |frame| frame.rounded_full())
            .when(!round, |frame| frame.rounded(px(8.)));
        if let Some(path) = path {
            let moved = self.moving_picture(message);
            let source: ImageSource = match moved {
                Some(
                    crate::animation::Drawn::Moving(image) | crate::animation::Drawn::Poster(image),
                ) => image.into(),
                _ => PathBuf::from(path).into(),
            };
            // GPUI steps through an animation's frames only for a picture
            // with an id, which is where it keeps the frame it is on.
            return frame
                .child(
                    img(source)
                        .id(SharedString::from(format!("picture-{}", message.id)))
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .when(round, |picture| picture.rounded_full()),
                )
                .into_any_element();
        }
        let preview = self.inline_preview(message);
        frame
            .when_some(preview, |frame, preview| {
                frame.child(
                    img(preview)
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .when(round, |picture| picture.rounded_full()),
                )
            })
            .into_any_element()
    }

    /// The larger picture of `message`'s link, asking for it the first time
    /// its card is drawn. WhatsApp keeps it on its own servers, so nothing
    /// else is contacted for it.
    pub(crate) fn link_picture(&self, message: &Message) -> Option<PathBuf> {
        let thread = self.thread.as_ref()?;
        if let Some(path) = thread.media.link_pictures.get(&message.id) {
            return Some(path.clone());
        }
        if thread
            .media
            .links_asked
            .borrow_mut()
            .insert(message.id.clone())
        {
            self.manager.send_in_chat(
                &thread.key,
                Command::DownloadLinkPicture {
                    chat: thread.key.chat.clone(),
                    message: message.id.clone(),
                },
            );
        }
        None
    }

    /// The small JPEG a message carries inside itself: an attachment's
    /// preview before its download, or a link's picture. Made once per message.
    pub(crate) fn inline_preview(&self, message: &Message) -> Option<Arc<Image>> {
        let thread = self.thread.as_ref()?;
        let bytes = message.thumbnail.as_ref()?;
        let mut previews = thread.media.previews.borrow_mut();
        Some(
            previews
                .entry(message.id.clone())
                .or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Jpeg, bytes.clone())))
                .clone(),
        )
    }

    /// `child` made clickable: shown, opened or played now, or once here.
    fn clickable(
        &self,
        message: &Message,
        then: Then,
        child: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = message.id.clone();
        div()
            .id(SharedString::from(format!("media-{}", message.id)))
            .reachable(crate::theme::tokens(cx))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.use_media(&id, then, window, cx)
            }))
            .child(child)
            .into_any_element()
    }

    /// Does `then` with `id`'s attachment, downloading it first if needed.
    pub(crate) fn use_media(
        &mut self,
        id: &str,
        then: Then,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        let Some(message) = thread.messages.iter().find(|message| message.id == id) else {
            return;
        };
        let path = message.content.media().and_then(|media| media.path.clone());
        match path {
            Some(path) => self.with_file(id, &path, then, cx),
            None => {
                thread.media.then.insert(id.to_owned(), then);
                self.manager.send_in_chat(
                    &thread.key,
                    Command::Download {
                        manual: true,
                        card: None,
                        chat: thread.key.chat.clone(),
                        message: id.to_owned(),
                    },
                );
            }
        }
        cx.notify();
    }

    fn with_file(&mut self, id: &str, path: &Path, then: Then, cx: &mut Context<Self>) {
        match then {
            Then::View => {
                let found = self.thread.as_ref().and_then(|thread| {
                    let message = thread.messages.iter().find(|message| message.id == id)?;
                    Some((
                        thread.key.clone(),
                        chirpy_core::model::MediaItem::of_message(message),
                    ))
                });
                let gif = is_gif(path);
                match found {
                    Some((key, items)) if !items.is_empty() => self.view_in_album(key, items, cx),
                    // A GIF sent as a picture plays in its bubble already.
                    _ if gif => {}
                    // A picture the viewer cannot draw goes to the system's.
                    _ => self.with_file(id, path, Then::Open, cx),
                }
            }
            Then::Open => {
                if let Err(error) = chirpy_core::opener::open_or_reveal(self.locale, path) {
                    self.toast(error, cx);
                }
            }
            Then::Play => self.play(id, path, cx),
            Then::PlayVideo => self.play_video(id, path, cx),
            Then::Fetch => {}
        }
    }

    /// The speaker on an audio sticker's corner: its sound plays through the
    /// voice player at normal speed, with no played receipt and no voice run.
    fn sticker_sound_badge(
        &self,
        message: &Message,
        audio: &chirpy_core::model::Motion,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let playing = self.player.status(&message.id).state == State::Playing;
        let fetching = matches!(audio.state, MediaState::Downloading)
            || self.thread.as_ref().is_some_and(|thread| {
                thread.media.sound.as_deref() == Some(message.id.as_str()) && audio.path.is_none()
            });
        let failed = matches!(audio.state, MediaState::Failed(_));
        let (icon, label) = if failed {
            (IconName::CircleAlert, "Download failed · click to retry")
        } else if playing {
            (IconName::VolumeX, "Stop the sticker's sound")
        } else {
            (IconName::Volume2, "Play the sticker's sound")
        };
        let id = message.id.clone();
        div()
            .id(SharedString::from(format!("sticker-sound-{id}")))
            .absolute()
            .top(px(6.))
            .left(px(6.))
            .size(px(26.))
            .rounded_full()
            .bg(tokens.background.opacity(0.85))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .opacity(if fetching { 0.5 } else { 1. })
            .child(icon_of(icon, tokens.foreground))
            .labelled(translated(self.locale, label))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.sticker_sound(&id, cx);
                cx.stop_propagation();
            }))
            .into_any_element()
    }

    /// Plays or stops an audio sticker's sound, fetching it first when the
    /// message holds only its address.
    fn sticker_sound(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        let Some(message) = thread.messages.iter_mut().find(|m| m.id == id) else {
            return;
        };
        let Content::Sticker {
            audio: Some(audio), ..
        } = &mut message.content
        else {
            return;
        };
        if self.player.current() == Some(id) && self.player.status(id).state == State::Playing {
            self.player.stop();
            cx.notify();
            return;
        }
        match audio.path.clone() {
            Some(path) => self.play_sticker_sound(id, &path, cx),
            None if matches!(audio.state, MediaState::Downloading) => {}
            None => {
                audio.state = MediaState::Downloading;
                let chat = thread.key.chat.clone();
                thread.media.sound = Some(id.to_owned());
                self.manager.send_in_chat(
                    &thread.key,
                    Command::DownloadMotion {
                        chat,
                        message: id.to_owned(),
                    },
                );
                cx.notify();
            }
        }
    }

    fn play_sticker_sound(&mut self, id: &str, path: &Path, cx: &mut Context<Self>) {
        self.video.player.pause();
        // A sticker's sound plays as recorded, whatever voice notes play at.
        self.player.set_speed(chirpy_core::audio::SPEEDS[0]);
        if let Err(error) = self.player.seek(id, path, 0.0) {
            self.toast(error, cx);
            return;
        }
        self.tick_playback(cx);
    }

    /// Takes in what an event says about the open chat's attachments.
    pub(crate) fn follow_media(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        if &thread.key.account != account {
            return;
        }
        match event {
            Event::DownloadProgress {
                chat,
                message,
                percent,
            } if *chat == thread.key.chat => {
                thread.media.progress.insert(message.clone(), *percent);
                if let Some(found) = thread.messages.iter_mut().find(|m| &m.id == message)
                    && let Some(media) = found.content.media_mut()
                {
                    media.state = MediaState::Downloading;
                }
            }
            Event::LinkPicture {
                chat,
                message,
                path: Some(path),
            } if *chat == thread.key.chat => {
                thread
                    .media
                    .link_pictures
                    .insert(message.clone(), path.clone());
                // The card grows by the picture's height.
                thread.list.remeasure();
                cx.notify();
            }
            Event::Media {
                card,
                chat,
                message,
                result,
            } if *chat == thread.key.chat => {
                thread.media.progress.remove(message);
                if let Some(found) = thread.messages.iter_mut().find(|m| &m.id == message)
                    && let Some(media) = found.content.media_at_mut(*card)
                {
                    match result {
                        Ok(path) => {
                            media.path = Some(path.clone());
                            media.state = MediaState::Idle;
                        }
                        Err(error) => media.state = MediaState::Failed(error.clone()),
                    }
                }
                let then = thread.media.then.remove(message);
                if let (Some(then), Ok(path)) = (then, result) {
                    let id = message.clone();
                    self.with_file(&id, path, then, cx);
                }
            }
            Event::Motion {
                chat,
                message,
                result,
            } if *chat == thread.key.chat => {
                let wanted = thread.media.sound.as_deref() == Some(message.as_str());
                if wanted {
                    thread.media.sound = None;
                }
                let audio = thread
                    .messages
                    .iter_mut()
                    .find(|m| &m.id == message)
                    .and_then(|found| match &mut found.content {
                        Content::Sticker { audio, .. } => audio.as_mut(),
                        _ => None,
                    });
                let Some(audio) = audio else {
                    return;
                };
                match result {
                    Ok(path) => {
                        audio.path = Some(path.clone());
                        audio.state = MediaState::Idle;
                        if wanted {
                            let (id, path) = (message.clone(), path.clone());
                            self.play_sticker_sound(&id, &path, cx);
                        }
                    }
                    Err(error) => audio.state = MediaState::Failed(error.clone()),
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// "Downloading 40%", "Tap to download (12 MB)" or the failure, for
    /// an attachment that is not here.
    fn download_line(&self, message: &Message, tokens: &Tokens) -> Option<AnyElement> {
        let media = message.content.media()?;
        if media.path.is_some() {
            return None;
        }
        let thread = self.thread.as_ref()?;
        let text = match &media.state {
            MediaState::Downloading => {
                let percent = thread.media.progress.get(&message.id).copied().unwrap_or(0);
                chirpy_core::i18n::fill(
                    &translated(self.locale, "Downloading {percent}%"),
                    &[("percent", &percent.to_string())],
                )
            }
            MediaState::Failed(_) => {
                translated(self.locale, "Download failed · click to retry").to_string()
            }
            MediaState::Idle if media.size > 0 => chirpy_core::i18n::fill(
                &translated(self.locale, "Click to download ({size})"),
                &[("size", &chirpy_core::util::bytes(media.size))],
            ),
            MediaState::Idle => translated(self.locale, "Click to download").to_string(),
        };
        let failed = matches!(media.state, MediaState::Failed(_));
        Some(
            div()
                .text_size(size::meta())
                .text_color(if failed {
                    tokens.warning
                } else {
                    tokens.muted_foreground
                })
                .child(text)
                .into_any_element(),
        )
    }

    /// A file's card: its icon, name and details, opened by a click.
    fn file_card(
        &self,
        message: &Message,
        icon: IconName,
        name: String,
        detail: &[Option<String>],
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let detail = detail
            .iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ");
        let state = self.download_line(message, tokens);
        let card = h_flex()
            .w(px(280.))
            .gap(px(10.))
            .p(px(10.))
            .rounded(px(8.))
            .bg(tokens.muted)
            .child(
                div()
                    .size(px(36.))
                    .flex_shrink_0()
                    .rounded(px(6.))
                    .bg(tokens.background)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon_of(icon, tokens.accent)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                    .when(!detail.is_empty(), |column| {
                        column.child(
                            div()
                                .text_size(size::meta())
                                .text_color(tokens.muted_foreground)
                                .child(detail),
                        )
                    })
                    .when_some(state, |column, state| column.child(state)),
            )
            .into_any_element();
        self.clickable(message, Then::Open, card, cx)
    }

    /// A voice note: play, its waveform (clicking a bar seeks there), its
    /// clock and, while it plays, the speed.
    fn voice_note(
        &self,
        message: &Message,
        waveform: &[u8],
        seconds: Option<u32>,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let status = self.player.status(&message.id);
        let total = if status.total.is_zero() {
            Duration::from_secs(u64::from(seconds.unwrap_or(0)))
        } else {
            status.total
        };
        let played = if total.is_zero() {
            0.
        } else {
            status.position.as_secs_f32() / total.as_secs_f32()
        };
        let playing = status.state == State::Playing;
        let bars: Vec<u8> = self
            .player
            .bars(&message.id)
            .map(<[u8]>::to_vec)
            .filter(|bars| !bars.is_empty())
            .or_else(|| (!waveform.is_empty()).then(|| waveform.to_vec()))
            .unwrap_or_else(|| vec![30; chirpy_core::voice::BARS]);
        let count = bars.len().max(1);
        let id = message.id.clone();
        let toggle = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.use_media(&id, Then::Play, window, cx)
        });
        let shown_clock = if status.state == State::Idle {
            clock(total)
        } else {
            clock(status.position)
        };
        let speed = chirpy_core::audio::speed_label(self.player.speed());
        let mut wave = h_flex().h(px(28.)).gap(px(1.)).items_center();
        for (index, level) in bars.into_iter().enumerate() {
            let lit = (index as f32 + 0.5) / count as f32 <= played;
            let height = 4. + f32::from(level.min(100)) * 0.24;
            let id = message.id.clone();
            let fraction = index as f32 / count as f32;
            wave =
                wave.child(
                    div()
                        .id(SharedString::from(format!("bar-{}-{index}", message.id)))
                        .w(px(2.))
                        .h(px(height))
                        .rounded(px(1.))
                        .bg(if lit {
                            tokens.accent
                        } else {
                            tokens.muted_foreground.opacity(0.5)
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.seek(&id, fraction, cx)
                        })),
                );
        }
        h_flex()
            .gap(px(10.))
            .w(px(280.))
            .child(
                div()
                    .id(SharedString::from(format!("play-{}", message.id)))
                    .size(px(34.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(tokens.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .reachable_on(tokens.accent, tokens)
                    .cursor_pointer()
                    .on_click(toggle)
                    .child(icon_of(
                        if playing {
                            IconName::Pause
                        } else {
                            IconName::Play
                        },
                        tokens.background,
                    )),
            )
            .child(
                v_flex().flex_1().gap(px(2.)).child(wave).child(
                    h_flex()
                        .gap(px(8.))
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(shown_clock)
                        .when(status.state != State::Idle, |row| {
                            row.child(
                                div()
                                    .id(SharedString::from(format!("speed-{}", message.id)))
                                    .px(px(6.))
                                    .rounded_full()
                                    .bg(tokens.muted)
                                    .reachable(tokens)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        let next = chirpy_core::audio::next_cycled_speed(
                                            this.player.speed(),
                                        );
                                        this.choose_voice_speed(next, cx);
                                    }))
                                    .child(speed),
                            )
                        })
                        .when_some(self.download_line(message, tokens), |row, line| {
                            row.child(line)
                        }),
                ),
            )
            .into_any_element()
    }

    /// Plays or pauses voice note `id` from `path`, sending its played
    /// receipt the first time an incoming one plays.
    fn play(&mut self, id: &str, path: &Path, cx: &mut Context<Self>) {
        self.video.player.pause();
        let own = self
            .thread
            .as_ref()
            .and_then(|thread| self.manager.store().chat(&thread.key))
            .and_then(|chat| chat.voice_speed);
        self.player.set_speed(voice_speed_in(own, self.voice_speed));
        if let Err(error) = self.player.toggle(id, path) {
            self.toast(error, cx);
            return;
        }
        if let Some(thread) = &self.thread
            && let Some(message) = thread.messages.iter().find(|message| message.id == id)
            && !message.from_me
        {
            let receipts = self
                .manager
                .roster()
                .profile(&thread.key.account)
                .is_none_or(|profile| profile.read_receipts);
            self.manager.send_in_chat(
                &thread.key,
                Command::MarkPlayed {
                    chat: thread.key.chat.clone(),
                    message: id.to_owned(),
                    sender: message.sender.clone(),
                    receipts,
                },
            );
        }
        self.tick_playback(cx);
    }

    /// Plays voice notes at `speed` from now on, and has the open chat
    /// remember it as its own, so a slow talker stays at 1.5x after a
    /// restart whatever is chosen elsewhere.
    fn choose_voice_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        let speed = self.player.set_speed(speed);
        self.voice_speed = speed;
        if let Some(thread) = &self.thread {
            self.manager.send_in_chat(
                &thread.key,
                Command::SetChatVoiceSpeed {
                    chat: thread.key.chat.clone(),
                    speed: Some(speed),
                },
            );
        }
        cx.notify();
    }

    fn seek(&mut self, id: &str, fraction: f32, cx: &mut Context<Self>) {
        let path = self.thread.as_ref().and_then(|thread| {
            let message = thread.messages.iter().find(|message| message.id == id)?;
            message.content.media()?.path.clone()
        });
        if let Some(path) = path
            && let Err(error) = self.player.seek(id, &path, fraction)
        {
            self.toast(error, cx);
        }
        self.tick_playback(cx);
    }

    /// Redraws a playing voice note's progress until it stops.
    fn tick_playback(&mut self, cx: &mut Context<Self>) {
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PLAYBACK_TICK).await;
                let going = this.update(cx, |shell, cx| {
                    if let Err(error) = shell.player.poll() {
                        shell.player.stop();
                        shell.toast(error, cx);
                    }
                    shell.player.take_finished();
                    cx.notify();
                    let going = shell.player.is_playing()
                        || shell
                            .player
                            .current()
                            .is_some_and(|id| shell.player.status(id).state == State::Loading);
                    shell.ticking = going;
                    going
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// A place: its name and address, and a link to a map.
    #[allow(clippy::too_many_arguments)]
    fn place(
        &self,
        message: &Message,
        latitude: f64,
        longitude: f64,
        name: Option<String>,
        address: Option<String>,
        note: Option<SharedString>,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let url = format!(
            "https://www.openstreetmap.org/?mlat={latitude:.6}&mlon={longitude:.6}#map=16/{latitude:.6}/{longitude:.6}"
        );
        let coordinates = format!("{latitude:.5}, {longitude:.5}");
        h_flex()
            .id(SharedString::from(format!("place-{}", message.id)))
            .w(px(280.))
            .gap(px(10.))
            .p(px(10.))
            .rounded(px(8.))
            .bg(tokens.muted)
            .reachable(tokens)
            .cursor_pointer()
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&url)))
            .child(icon_of(IconName::MapPin, tokens.accent))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(name.unwrap_or_else(|| coordinates.clone())),
                    )
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(address.unwrap_or(coordinates)),
                    )
                    .when_some(note, |column, note| {
                        column.child(
                            div()
                                .text_size(size::meta())
                                .text_color(tokens.muted_foreground)
                                .child(note),
                        )
                    }),
            )
            .into_any_element()
    }

    /// A poll: each option with its votes, ours checked; a click votes.
    fn poll(
        &self,
        message: &Message,
        question: &str,
        options: &[String],
        state: &PollState,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A poll that came with history has no vote snapshot yet: the phone
        // is asked for it once the poll is in view, never for every poll of
        // the archive. The worker paces and retries the request.
        if state.refresh_needed
            && !state.refreshing
            && let Some(thread) = &self.thread
            && thread
                .media
                .polls_asked
                .borrow_mut()
                .insert(message.id.clone())
        {
            self.manager.send_in_chat(
                &thread.key,
                Command::RefreshPoll {
                    chat: thread.key.chat.clone(),
                    message: message.id.clone(),
                },
            );
        }
        let most = state.counts.iter().copied().max().unwrap_or(0).max(1);
        let mut column = v_flex()
            .w(px(280.))
            .gap(px(6.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(question.to_owned()),
            )
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(if state.selectable == 1 {
                        translated(self.locale, "Select one")
                    } else {
                        translated(self.locale, "Select one or more")
                    }),
            );
        for (index, option) in options.iter().enumerate() {
            let count = state.counts.get(index).copied().unwrap_or(0);
            let chosen = state.selected.contains(&index);
            let share = count as f32 / most as f32;
            let id = message.id.clone();
            let can_vote = state.can_vote;
            column = column.child(
                v_flex()
                    .id(SharedString::from(format!("poll-{}-{index}", message.id)))
                    .gap(px(3.))
                    .when(can_vote, |row| row.reachable(tokens).cursor_pointer())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if can_vote {
                            this.vote(&id, index, cx)
                        }
                    }))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(
                                div()
                                    .size(px(14.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(tokens.accent)
                                    .when(chosen, |mark| mark.bg(tokens.accent)),
                            )
                            .child(div().flex_1().child(option.clone()))
                            .child(
                                div()
                                    .text_size(size::meta())
                                    .text_color(tokens.muted_foreground)
                                    .child(count.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .h(px(4.))
                            .w_full()
                            .rounded_full()
                            .bg(tokens.muted)
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(share))
                                    .rounded_full()
                                    .bg(tokens.accent),
                            ),
                    ),
            );
        }
        let voters = poll_note(self.locale, state);
        column
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(voters),
            )
            .child(crate::poll_results::show_votes_button(
                &message.id,
                state.voters > 0,
                self.locale,
                tokens,
                cx,
            ))
            .into_any_element()
    }
}

/// The speed a chat's voice notes play at: its `own` when one was chosen in
/// it, else the one `last` chosen anywhere.
fn voice_speed_in(own: Option<f32>, last: f32) -> f32 {
    chirpy_core::audio::supported_speed(own.unwrap_or(last))
}

/// The line under a poll's options: how many votes, or where its earlier
/// votes stand while the phone has not sent them all.
fn poll_note(locale: chirpy_core::i18n::Locale, state: &PollState) -> SharedString {
    if state.history_complete {
        chirpy_core::i18n::fill(
            &chirpy_core::i18n::ngettext(locale, "{n} vote", "{n} votes", state.voters as u32),
            &[("n", &state.voters.to_string())],
        )
        .into()
    } else if state.refresh_failed {
        translated(
            locale,
            "Waiting for your phone · earlier votes may be missing",
        )
    } else if state.refreshing {
        translated(locale, "Loading earlier votes from your phone…")
    } else {
        translated(locale, "Earlier votes have not been loaded yet")
    }
}

impl Shell {
    /// Picks or unpicks option `index` of poll `id`, within how many it allows.
    fn vote(&mut self, id: &str, index: usize, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let Some(Content::Poll { state, .. }) = thread
            .messages
            .iter()
            .find(|message| message.id == id)
            .map(|message| &message.content)
        else {
            return;
        };
        let choices = toggled_choice(&state.selected, index, state.selectable);
        self.manager.send_in_chat(
            &thread.key,
            Command::VotePoll {
                chat: thread.key.chat.clone(),
                message: id.to_owned(),
                choices,
            },
        );
        cx.notify();
    }

    /// A business message's card: its text and buttons. Only quick replies,
    /// links and copy-code act here; the rest say to use the phone.
    fn interactive(
        &self,
        message: &Message,
        card: &InteractiveCard,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut column = v_flex().w(px(300.)).gap(px(6.));
        let sending = self.thread.as_ref().is_some_and(|thread| {
            self.interactive_sending
                .contains(&(thread.key.clone(), message.id.clone()))
        });
        if !card.body.is_empty() {
            column = column.child(
                crate::markup::Body::new(&card.body, &[], tokens)
                    .into_element(SharedString::from(format!("body-{}", message.id))),
            );
        }
        for (index, button) in card.buttons.iter().enumerate() {
            let usable = button.url.is_some()
                || matches!(
                    button.action,
                    InteractiveAction::Reply | InteractiveAction::Copy(_)
                )
                || matches!(&button.action, InteractiveAction::Select(options) if !options.is_empty());
            let id = message.id.clone();
            let url = button.url.clone();
            let action = button.action.clone();
            // One answer at a time: a second press would send it twice.
            let usable = usable && (button.url.is_some() || !sending);
            column = column.child(
                div()
                    .id(SharedString::from(format!("button-{}-{index}", message.id)))
                    .py(px(6.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(tokens.border)
                    .text_center()
                    .text_color(if usable {
                        tokens.accent
                    } else {
                        tokens.muted_foreground
                    })
                    .when(usable, |button| {
                        button
                            .reachable(tokens)
                            .cursor_pointer()
                            .hover(|s| s.bg(tokens.muted))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if let Some(url) = &url {
                            crate::invite::open_url(url, window, cx);
                            return;
                        }
                        if !usable {
                            return;
                        }
                        match &action {
                            InteractiveAction::Reply => this.press_reply(&id, index, cx),
                            InteractiveAction::Copy(code) => {
                                cx.write_to_clipboard(ClipboardItem::new_string(code.clone()))
                            }
                            InteractiveAction::Select(options) if !options.is_empty() => {
                                this.overlay = Some(Overlay::Choose {
                                    message: id.clone(),
                                    button: index,
                                });
                                window.focus(&this.focus, cx);
                                cx.notify();
                            }
                            InteractiveAction::Select(_) | InteractiveAction::Unavailable => {}
                        }
                    }))
                    .child(button.label.clone()),
            );
        }
        if card.needs_phone
            || card.buttons.iter().any(|button| {
                button.url.is_none() && matches!(button.action, InteractiveAction::Unavailable)
            })
        {
            column = column.child(phone_only(
                translated(self.locale, "Some of this works only on your phone."),
                tokens,
            ));
        }
        column.into_any_element()
    }

    fn press_reply(&mut self, id: &str, button: usize, cx: &mut Context<Self>) {
        self.reply_interactive(id, button, None, cx);
    }

    /// Answers a business message's button, or a list's `choice`, from the
    /// chat's own number: the worker re-reads what to send from the archived
    /// message, never from these labels.
    fn reply_interactive(
        &mut self,
        id: &str,
        button: usize,
        choice: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let Some(thread) = &self.thread else {
            return;
        };
        self.manager.send_in_chat(
            &thread.key,
            Command::ReplyInteractive {
                chat: thread.key.chat.clone(),
                message: id.to_owned(),
                button,
                choice,
            },
        );
        cx.notify();
    }

    /// A list's options, under their sections; picking one answers it.
    pub(crate) fn choose_panel(
        &self,
        id: &str,
        button: usize,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let found = self
            .thread
            .as_ref()
            .and_then(|thread| thread.messages.iter().find(|message| message.id == id))
            .and_then(|message| match &message.content {
                Content::Interactive {
                    card: Some(card), ..
                } => card.buttons.get(button).cloned(),
                _ => None,
            });
        let Some(found) = found else {
            return div().into_any_element();
        };
        let InteractiveAction::Select(options) = &found.action else {
            return div().into_any_element();
        };
        let mut column = v_flex().gap(px(4.)).child(
            div()
                .pb(px(6.))
                .text_size(size::title())
                .font_weight(FontWeight::SEMIBOLD)
                .child(found.label.clone()),
        );
        let mut section: Option<&str> = None;
        for (choice, option) in options.iter().enumerate() {
            if !option.section.is_empty() && section != Some(option.section.as_str()) {
                section = Some(option.section.as_str());
                column = column.child(
                    div()
                        .pt(px(8.))
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(option.section.clone()),
                );
            }
            let message = id.to_owned();
            column = column.child(
                v_flex()
                    .id(SharedString::from(format!("choice-{choice}")))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(6.))
                    .reachable(tokens)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.overlay = None;
                        this.reply_interactive(&message, button, Some(choice), cx);
                    }))
                    .child(option.title.clone())
                    .when(!option.description.is_empty(), |row| {
                        row.child(
                            div()
                                .text_size(size::meta())
                                .text_color(tokens.muted_foreground)
                                .child(option.description.clone()),
                        )
                    }),
            );
        }
        column.into_any_element()
    }
}

/// `body` with its caption under it, when it has one.
/// `body` with its caption under it, wrapped at `width`: the width of the
/// picture or card above, so a caption never widens the bubble past it.
fn captioned(body: AnyElement, caption: Option<AnyElement>, width: f32) -> AnyElement {
    match caption {
        Some(caption) => v_flex()
            .gap(px(6.))
            .child(body)
            .child(div().max_w(px(width)).child(caption))
            .into_any_element(),
        None => body,
    }
}

/// Whether `path` is a GIF, which plays in its bubble and opens nothing.
fn is_gif(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"))
}

/// The least width of a picture with a caption, so the caption has room
/// for a few words a line.
const CAPTIONED_LEAST: f32 = 200.;

/// A picture's size once its caption is counted: a captioned picture
/// narrower than `CAPTIONED_LEAST` is widened to it at the same height,
/// its top and bottom cropped as WhatsApp crops a tall picture.
fn with_caption((width, height): (f32, f32), caption: Option<&str>) -> (f32, f32) {
    let captioned = caption.is_some_and(|caption| !caption.trim().is_empty());
    if captioned {
        (width.max(CAPTIONED_LEAST), height)
    } else {
        (width, height)
    }
}

/// A contact card: the name and the first number its vCard holds.
/// The first telephone number of a vCard, as written there.
fn vcard_number(vcard: &str) -> String {
    vcard
        .lines()
        .find(|line| line.to_ascii_uppercase().starts_with("TEL"))
        .and_then(|line| line.rsplit(':').next())
        .map(str::trim)
        .unwrap_or_default()
        .to_owned()
}

/// A muted note that something is on the phone only.
/// A view-once message: the round "1" WhatsApp marks them with, what it
/// was, and that the phone opens it.
fn view_once_card(what: String, hint: SharedString, tokens: &Tokens) -> AnyElement {
    h_flex()
        .gap(px(10.))
        .child(
            div()
                .size(px(28.))
                .flex_shrink_0()
                .rounded_full()
                .border_2()
                .border_color(tokens.accent)
                .flex()
                .items_center()
                .justify_center()
                .text_size(size::meta())
                .font_weight(FontWeight::BOLD)
                .text_color(tokens.accent)
                .child("1"),
        )
        .child(
            v_flex()
                .min_w_0()
                .child(div().font_weight(FontWeight::MEDIUM).child(what))
                .child(
                    h_flex()
                        .gap(px(4.))
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(icon_of(IconName::Smartphone, tokens.muted_foreground))
                        .child(hint),
                ),
        )
        .into_any_element()
}

fn phone_only(text: SharedString, tokens: &Tokens) -> AnyElement {
    h_flex()
        .gap(px(6.))
        .text_size(size::meta())
        .text_color(tokens.muted_foreground)
        .child(icon_of(IconName::Smartphone, tokens.muted_foreground))
        .child(text)
        .into_any_element()
}

/// The choices after clicking option `index`: a one-choice poll moves the
/// vote there (or takes it back); otherwise the option is added or taken
/// away, never past `most` choices.
pub(crate) fn toggled_choice(selected: &[usize], index: usize, most: usize) -> Vec<usize> {
    if selected.contains(&index) {
        return selected.iter().copied().filter(|&at| at != index).collect();
    }
    if most <= 1 {
        return vec![index];
    }
    if selected.len() >= most {
        return selected.to_vec();
    }
    let mut choices = selected.to_vec();
    choices.push(index);
    choices.sort_unstable();
    choices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_poll_counts_its_votes_only_once_the_phone_sent_them_all() {
        let locale = chirpy_core::i18n::Locale::English;
        let mut state = PollState {
            voters: 2,
            history_complete: true,
            ..PollState::default()
        };
        assert_eq!(poll_note(locale, &state).as_ref(), "2 votes");
        state.history_complete = false;
        state.refresh_needed = true;
        assert_eq!(
            poll_note(locale, &state).as_ref(),
            "Earlier votes have not been loaded yet"
        );
        state.refreshing = true;
        assert_eq!(
            poll_note(locale, &state).as_ref(),
            "Loading earlier votes from your phone…"
        );
        state.refresh_failed = true;
        assert_eq!(
            poll_note(locale, &state).as_ref(),
            "Waiting for your phone · earlier votes may be missing"
        );
    }

    #[test]
    fn a_chat_plays_voice_notes_at_its_own_speed_when_it_has_one() {
        assert_eq!(voice_speed_in(None, 1.5), 1.5);
        assert_eq!(voice_speed_in(Some(1.0), 1.5), 1.0);
        assert_eq!(voice_speed_in(Some(2.0), 1.0), 2.0);
        // A stored speed nothing plays at falls back to a real one.
        assert_eq!(voice_speed_in(Some(f32::NAN), 2.0), 1.0);
    }

    #[test]
    fn a_vcard_gives_its_first_telephone_number() {
        let vcard = "BEGIN:VCARD\nVERSION:3.0\nFN:Ana\nTEL;type=CELL;waid=15550001111:+1 555-000-1111\nTEL:+1 555-000-2222\nEND:VCARD";
        assert_eq!(vcard_number(vcard), "+1 555-000-1111");
        assert_eq!(vcard_number("BEGIN:VCARD\nFN:Ana\nEND:VCARD"), "");
    }

    #[test]
    fn a_gif_downloads_on_its_own_but_another_video_waits() {
        let video = |gif| Content::Video {
            caption: None,
            media: crate::showcase::media("video/mp4", 1_000, Some(64), Some(64)),
            seconds: Some(2),
            gif,
            note: false,
        };
        assert!(automatic(&video(true)));
        assert!(!automatic(&video(false)));
    }

    #[test]
    fn pictures_fit_their_box_and_keep_their_shape() {
        assert_eq!(fitted(Some(1000), Some(500), (280., 320.)), (280., 140.));
        assert_eq!(fitted(Some(500), Some(1000), (280., 320.)), (160., 320.));
        // Small pictures are not blown up, but not drawn smaller than 80.
        assert_eq!(fitted(Some(100), Some(50), (280., 320.)), (100., 80.));
        assert_eq!(fitted(None, None, (280., 320.)), (238., 179.2));
    }

    #[test]
    fn a_caption_never_widens_the_bubble_past_a_narrow_picture() {
        // A phone screenshot fits 148 wide; with a caption it takes the
        // least captioned width at the same height, cropped.
        let tall = fitted(Some(1179), Some(2556), (280., 320.));
        assert_eq!(with_caption(tall, None), tall);
        assert_eq!(with_caption(tall, Some("  ")), tall);
        assert_eq!(with_caption(tall, Some("look")), (200., tall.1));
        // A wide picture keeps its width.
        let wide = (280., 140.);
        assert_eq!(with_caption(wide, Some("look")), wide);
    }

    #[test]
    fn votes_move_add_and_stop_at_the_most() {
        assert_eq!(toggled_choice(&[], 1, 1), vec![1]);
        assert_eq!(toggled_choice(&[0], 1, 1), vec![1]);
        assert_eq!(toggled_choice(&[1], 1, 1), Vec::<usize>::new());
        assert_eq!(toggled_choice(&[2], 0, 3), vec![0, 2]);
        assert_eq!(toggled_choice(&[0, 2], 1, 2), vec![0, 2]);
    }

    #[test]
    fn the_clock_shows_minutes_and_seconds() {
        assert_eq!(clock(Duration::from_secs(4)), "0:04");
        assert_eq!(clock(Duration::from_secs(75)), "1:15");
    }
}
