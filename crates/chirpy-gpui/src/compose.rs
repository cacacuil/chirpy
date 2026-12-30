//! What the composer sends besides text: voice notes recorded here, and
//! polls. Both go out from the number the text would, the chat's own unless
//! the person explicitly picked another.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, ClipboardEntry, ClipboardItem, Context, Entity,
    FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, RenderImage,
    SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _, Window, div, img,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::switch::Switch;
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::audio::Recorder;
use chirpy_core::backend::{Command, Event, Refusal};
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, ChatKind, PollDraft, PollRefusal};
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{ChatChange, Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// How often the live bars redraw while recording.
const RECORDING_TICK: Duration = Duration::from_millis(100);

/// How many of the latest levels the live bars show.
const LIVE_BARS: usize = 48;

/// The most answers a poll takes.
const MOST_ANSWERS: usize = 12;

/// A voice note being recorded for one chat.
pub(crate) struct Recording {
    key: ChatKey,
    recorder: Recorder,
}

/// The poll being written.
pub(crate) struct PollForm {
    key: ChatKey,
    question: Entity<InputState>,
    answers: Vec<Entity<InputState>>,
    multiple: bool,
    problem: Option<PollRefusal>,
    /// The poll went to the worker and its answer has not come.
    sending: bool,
}

/// The answers worth sending: blank ones after the first two are dropped,
/// so an unused last field does not refuse the poll.
fn answers_of(written: Vec<String>) -> Vec<String> {
    let mut answers: Vec<String> = written;
    while answers.len() > 2
        && answers
            .last()
            .is_some_and(|answer| answer.trim().is_empty())
    {
        answers.pop();
    }
    let (first, rest) = answers.split_at(answers.len().min(2));
    first
        .iter()
        .cloned()
        .chain(
            rest.iter()
                .filter(|answer| !answer.trim().is_empty())
                .cloned(),
        )
        .collect()
}

impl Shell {
    /// Whether a voice note is being recorded for the chat on screen.
    pub(crate) fn recording_here(&self) -> bool {
        self.recording
            .as_ref()
            .is_some_and(|recording| Some(&recording.key) == self.open_key())
    }

    /// Starts recording a voice note for the chat on screen.
    pub(crate) fn start_recording(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.open_key().cloned() else {
            return;
        };
        if self.recording.is_some() {
            return;
        }
        #[cfg(feature = "demo")]
        let recorder = if self.demo {
            Recorder::simulated(self.waker.clone())
        } else {
            Recorder::start(self.waker.clone())
        };
        #[cfg(not(feature = "demo"))]
        let recorder = Recorder::start(self.waker.clone());
        self.recording = Some(Recording { key, recorder });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(RECORDING_TICK).await;
                let going = this.update(cx, |shell, cx| {
                    if let Some(failure) = shell
                        .recording
                        .as_ref()
                        .and_then(|recording| recording.recorder.failure())
                    {
                        shell.recording = None;
                        shell.toast(failure, cx);
                    }
                    cx.notify();
                    shell.recording.is_some()
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Drops the take.
    pub(crate) fn cancel_recording(&mut self, cx: &mut Context<Self>) {
        if let Some(recording) = self.recording.take() {
            // Stops the microphone; the samples go nowhere.
            let _ = recording.recorder.finish();
        }
        cx.notify();
    }

    /// Says that the number writing is offline, where a send would be refused.
    pub(crate) fn say_offline(&mut self, cx: &mut Context<Self>) {
        let offline = translated(
            self.locale,
            "This number is not connected right now. Try again once it is online.",
        );
        self.toast(offline, cx);
    }

    /// Says why the worker refused a send, so nothing is dropped in silence.
    pub(crate) fn follow_refusals(&mut self, event: &Event, cx: &mut Context<Self>) {
        let Event::SendRefused { reason, .. } = event else {
            return;
        };
        let why = match reason {
            Refusal::Offline => return self.say_offline(cx),
            Refusal::Blocked => translated(self.locale, "Unblock this contact to send messages."),
            Refusal::QuoteUnavailable => translated(
                self.locale,
                "Not sent: the message you replied to can no longer be quoted.",
            ),
            Refusal::UnsupportedViewOnce => {
                translated(self.locale, "View once is only available for photos")
            }
        };
        self.toast(why, cx);
    }

    /// Sends the take as a voice note, quoting the message being replied to.
    /// While its number is offline the take keeps recording.
    pub(crate) fn send_recording(&mut self, cx: &mut Context<Self>) {
        let offline = self
            .thread
            .as_ref()
            .is_some_and(|thread| !self.connected(&thread.sender));
        if offline && self.recording.is_some() {
            self.say_offline(cx);
            return;
        }
        let Some(recording) = self.recording.take() else {
            return;
        };
        let samples = match recording.recorder.finish() {
            Ok(samples) if !samples.is_empty() => samples,
            Ok(_) => return,
            Err(error) => {
                self.toast(error, cx);
                return;
            }
        };
        let Some(thread) = &mut self.thread else {
            return;
        };
        if thread.key != recording.key {
            return;
        }
        let command = Command::SendVoice {
            chat: thread.key.chat.clone(),
            samples,
            quoting: thread.reply.take().map(|reply| reply.id.into()),
        };
        if !self.manager.send_from(&thread.sender, &thread.key, command) {
            log::warn!("a voice note was not sent: its number is gone or cannot answer this chat");
        }
        cx.notify();
    }

    /// The composer's row while recording: a stop, the live bars, the time,
    /// and send.
    pub(crate) fn recording_row(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(recording) = &self.recording else {
            return div().into_any_element();
        };
        let levels = recording.recorder.levels();
        let shown = &levels[levels.len().saturating_sub(LIVE_BARS)..];
        let seconds = recording.recorder.elapsed().as_secs();
        let clock = format!("{}:{:02}", seconds / 60, seconds % 60);
        let listening = recording.recorder.listening();
        h_flex()
            .flex_1()
            .gap(px(10.))
            .items_center()
            .child(
                div()
                    .id("recording-cancel")
                    .reachable(tokens)
                    .labelled(translated(self.locale, "Discard voice message"))
                    .cursor_pointer()
                    .child(icon_of(IconName::CircleX, tokens.muted_foreground))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_recording(cx))),
            )
            .child(div().size(px(8.)).rounded_full().bg(tokens.danger))
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(if listening {
                        clock
                    } else {
                        translated(self.locale, "Waiting for the microphone…").to_string()
                    }),
            )
            .child(
                h_flex()
                    .flex_1()
                    .h(px(28.))
                    .gap(px(2.))
                    .items_center()
                    .children(shown.iter().map(|level| {
                        let height = 3. + level.clamp(0., 1.) * 24.;
                        div()
                            .w(px(3.))
                            .h(px(height))
                            .rounded(px(1.))
                            .bg(tokens.accent)
                    })),
            )
            .child(
                button(
                    "recording-send",
                    translated(self.locale, "Send"),
                    Look::Primary,
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send_recording(cx))),
            )
            .into_any_element()
    }

    /// The composer's +: what is sent besides text (files, a poll, a
    /// place), in a menu, so the field keeps the row's room.
    pub(crate) fn attach_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let shell = cx.entity().downgrade();
        let locale = self.locale;
        Button::new("compose-more")
            .ghost()
            .icon(IconName::Plus)
            .tooltip(translated(locale, "Attach"))
            .accessibility_label(translated(locale, "Attach"))
            .dropdown_menu_with_anchor(gpui::Anchor::BottomLeft, move |menu, _, _| {
                let act = |run: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
                    let shell = shell.clone();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                        let _ = shell.update(cx, |shell, cx| run(shell, window, cx));
                    }
                };
                menu.item(
                    PopupMenuItem::new(translated(locale, "Attach files"))
                        .icon(IconName::Paperclip)
                        .on_click(act(|shell, _, cx| shell.pick_files(cx))),
                )
                .item(
                    PopupMenuItem::new(translated(locale, "Video message"))
                        .icon(IconName::Video)
                        .on_click(act(Shell::open_video_note)),
                )
                .item(
                    PopupMenuItem::new(translated(locale, "Poll"))
                        .icon(IconName::ChartPie)
                        .on_click(act(Shell::open_poll_form)),
                )
                .item(
                    PopupMenuItem::new(translated(locale, "Send location"))
                        .icon(IconName::MapPin)
                        .on_click(act(Shell::open_location_form)),
                )
            })
            .into_any_element()
    }

    /// Opens the poll form for the chat on screen.
    pub(crate) fn open_poll_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.open_key().cloned() else {
            return;
        };
        let field = |placeholder: SharedString, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let question = field(translated(self.locale, "Question"), window, cx);
        let answers = vec![
            field(translated(self.locale, "Answer"), window, cx),
            field(translated(self.locale, "Answer"), window, cx),
        ];
        question.update(cx, |field, cx| field.focus(window, cx));
        self.poll_form = Some(PollForm {
            key,
            question,
            answers,
            multiple: true,
            problem: None,
            sending: false,
        });
        self.overlay = Some(Overlay::Poll);
        cx.notify();
    }

    fn add_answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = translated(self.locale, "Answer");
        let Some(form) = &mut self.poll_form else {
            return;
        };
        if form.answers.len() >= MOST_ANSWERS {
            return;
        }
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        field.update(cx, |field, cx| field.focus(window, cx));
        form.answers.push(field);
        cx.notify();
    }

    fn send_poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.poll_form else {
            return;
        };
        if form.sending {
            return;
        }
        let draft = PollDraft {
            question: form.question.read(cx).value().to_string(),
            options: answers_of(
                form.answers
                    .iter()
                    .map(|answer| answer.read(cx).value().to_string())
                    .collect(),
            ),
            multiple: form.multiple,
        };
        let draft = match draft.validated() {
            Ok(draft) => draft,
            Err(refusal) => {
                form.problem = Some(refusal);
                cx.notify();
                return;
            }
        };
        let key = form.key.clone();
        let sender = self
            .thread
            .as_ref()
            .filter(|thread| thread.key == key)
            .map_or_else(|| key.account.clone(), |thread| thread.sender.clone());
        let command = Command::CreatePoll {
            chat: key.chat.clone(),
            draft,
        };
        if self.manager.send_from(&sender, &key, command) {
            // The form stays until WhatsApp answers, so a refused poll is
            // not lost (`follow_outcomes`).
            form.problem = None;
            form.sending = true;
        } else {
            log::warn!("a poll was not sent: its number is gone or cannot answer this chat");
            self.poll_form = None;
            self.overlay = None;
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Says what WhatsApp or the archive refused: a poll, a vote, archiving
    /// a chat. Keeps each number's pin limit and which business replies are
    /// still going out.
    pub(crate) fn follow_outcomes(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::PollCreated { chat, error } => {
                let ours = self
                    .poll_form
                    .as_ref()
                    .is_some_and(|form| &form.key.account == account && &form.key.chat == chat);
                match error {
                    Some(error) => {
                        if ours && let Some(form) = &mut self.poll_form {
                            form.sending = false;
                        }
                        // The worker sends a draft's refusal back as its text.
                        let said = match PollRefusal::of_text(self.locale, error) {
                            Some(said) => said.into_owned(),
                            None => {
                                chirpy_core::blocking::localize_error(self.locale, error.clone())
                            }
                        };
                        self.toast(said, cx);
                    }
                    None if ours => {
                        self.poll_form = None;
                        if matches!(self.overlay, Some(Overlay::Poll)) {
                            self.overlay = None;
                        }
                    }
                    None => {}
                }
            }
            Event::PollVoted {
                error: Some(error), ..
            } => {
                let said = chirpy_core::blocking::localize_error(self.locale, error.clone());
                self.toast(said, cx);
            }
            Event::ArchiveFailed { archived, failure } => {
                use chirpy_core::backend::ArchiveFailure;
                let said = match (failure, archived) {
                    (ArchiveFailure::Offline, true) => {
                        translated(self.locale, "Connect to WhatsApp to archive this chat")
                    }
                    (ArchiveFailure::Offline, false) => {
                        translated(self.locale, "Connect to WhatsApp to unarchive this chat")
                    }
                    (ArchiveFailure::Read, _) => {
                        translated(self.locale, "Could not read this chat. Try again")
                    }
                    (ArchiveFailure::Sync, true) => translated(
                        self.locale,
                        "Could not confirm archiving on WhatsApp. Try again",
                    ),
                    (ArchiveFailure::Sync, false) => translated(
                        self.locale,
                        "Could not confirm unarchiving on WhatsApp. Try again",
                    ),
                    (ArchiveFailure::Write, _) => translated(
                        self.locale,
                        "WhatsApp updated this chat, but Chirpy could not save the change",
                    ),
                };
                self.toast(said, cx);
            }
            Event::PinLimit(limit) => {
                self.pin_limits.insert(account.clone(), *limit);
            }
            Event::InteractiveReplyState {
                chat,
                message,
                pending,
            } => {
                let reply = (ChatKey::new(account.clone(), chat.clone()), message.clone());
                if *pending {
                    self.interactive_sending.insert(reply);
                } else {
                    self.interactive_sending.remove(&reply);
                }
            }
            _ => {}
        }
    }

    /// Sends a chat row's change, unless it is one pin more than the number
    /// may have, which WhatsApp would refuse.
    pub(crate) fn change_chat(
        &mut self,
        key: &ChatKey,
        change: ChatChange,
        cx: &mut Context<Self>,
    ) {
        if matches!(change, ChatChange::Pin(true)) {
            let limit = self
                .pin_limits
                .get(&key.account)
                .copied()
                .unwrap_or(chirpy_core::backend::PINNED_CHATS);
            let pinned = self.store().account(&key.account).map_or(0, |account| {
                account.chats.values().filter(|chat| chat.pinned).count()
            });
            if pinned >= limit {
                let said = translated(self.locale, "You can only pin {count} chats");
                self.toast(i18n::fill(&said, &[("count", &limit.to_string())]), cx);
                return;
            }
        }
        self.manager
            .send_in_chat(key, change.command(key.chat.clone()));
        cx.notify();
    }

    /// The poll form.
    pub(crate) fn poll_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(form) = &self.poll_form else {
            return div().into_any_element();
        };
        v_flex()
            .gap(px(10.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(self.locale, "New poll")),
            )
            .child(Input::new(&form.question))
            .children(form.answers.iter().map(Input::new))
            .when(form.answers.len() < MOST_ANSWERS, |column| {
                column.child(
                    h_flex().child(
                        button(
                            "poll-add",
                            translated(self.locale, "Add an answer"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.add_answer(window, cx),
                        )),
                    ),
                )
            })
            .child(
                Switch::new("poll-multiple")
                    .checked(form.multiple)
                    .label(translated(self.locale, "Allow more than one answer"))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        if let Some(form) = &mut this.poll_form {
                            form.multiple = *checked;
                        }
                        cx.notify();
                    })),
            )
            .when_some(form.problem, |column, problem| {
                column.child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.warning)
                        .child(problem.said(self.locale).into_owned()),
                )
            })
            .child(
                h_flex().justify_end().child(
                    button(
                        "poll-send",
                        translated(self.locale, "Send poll"),
                        Look::Primary,
                        tokens,
                    )
                    .when(form.sending, |button| button.opacity(0.5))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.send_poll(window, cx)),
                    ),
                ),
            )
            .into_any_element()
    }
}

/// Files and pictures staged in the composer, sent with its text as the
/// caption.
#[derive(Clone, Debug, Default)]
pub(crate) struct Attached {
    /// The files, in the order they were added.
    pub(crate) paths: Vec<PathBuf>,
    /// Pictures pasted from the clipboard, sent as photos.
    pub(crate) pictures: Vec<Pasted>,
    /// Send every file as a document with its original bytes.
    pub(crate) as_files: bool,
    /// Send the one staged photo to be seen once. Read through
    /// [`Attached::sends_once`]: it holds only while the photo is alone.
    pub(crate) once: bool,
    /// Where each cropped file came from, so cropping it again starts from
    /// the original and its crop.
    pub(crate) origins: HashMap<PathBuf, chirpy_core::model::PictureOrigin>,
    /// What each cropped file shows in the strip.
    pub(crate) thumbnails: HashMap<PathBuf, Pasted>,
}

impl Attached {
    /// Whether what is staged may be sent to be seen once: one photo, not
    /// sent as a file. WhatsApp takes nothing else from a linked device.
    pub(crate) fn may_send_once(&self) -> bool {
        match (self.paths.as_slice(), self.pictures.len()) {
            ([], 1) => true,
            ([path], 0) => !self.as_files && chirpy_core::model::is_view_once_photo_file(path),
            _ => false,
        }
    }

    /// Whether the staged photo goes out to be seen once.
    pub(crate) fn sends_once(&self) -> bool {
        self.once && self.may_send_once()
    }
}

/// A picture pasted from the clipboard: straight-alpha RGBA rows.
#[derive(Clone)]
pub(crate) struct Pasted {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Arc<Vec<u8>>,
    /// What the strip shows of it.
    preview: Arc<RenderImage>,
}

impl std::fmt::Debug for Pasted {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Pasted")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl Pasted {
    /// What the strip shows of it.
    pub(crate) fn preview(&self) -> Arc<RenderImage> {
        self.preview.clone()
    }

    /// A picture from `image`, or `None` when it has no pixels.
    pub(crate) fn new(image: image::RgbaImage) -> Option<Self> {
        let (width, height) = image.dimensions();
        if width == 0 || height == 0 {
            return None;
        }
        // The strip draws it small: a full-size preview held a screenshot's
        // worth of memory, and a texture as large, for every paste.
        let (small_width, small_height) = preview_size(width, height);
        let small = image::imageops::thumbnail(&image, small_width, small_height);
        let frame = chirpy_core::image::Rgba::from_unmultiplied(
            small_width as usize,
            small_height as usize,
            small.as_raw(),
        );
        Some(Self {
            width,
            height,
            preview: crate::calls::render_image(&frame)?,
            rgba: Arc::new(image.into_raw()),
        })
    }
}

/// The longest side of a pasted picture's preview in the strip.
const PREVIEW_SIDE: u32 = 256;

/// `width` by `height` shrunk to fit [`PREVIEW_SIDE`], never enlarged and
/// never to nothing.
fn preview_size(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= PREVIEW_SIDE {
        return (width, height);
    }
    let scale = |side: u32| {
        ((u64::from(side) * u64::from(PREVIEW_SIDE)) / u64::from(longest)).max(1) as u32
    };
    (scale(width), scale(height))
}

impl Attached {
    /// Adds the files that are not already staged; folders are left out,
    /// since only files can be sent.
    pub(crate) fn add(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for path in paths {
            if !path.is_dir() && !self.paths.contains(&path) {
                self.paths.push(path);
            }
        }
    }

    /// Lets go of what is remembered about an edited file.
    pub(crate) fn forget_edit(&mut self, path: &Path) {
        self.origins.remove(path);
        self.thumbnails.remove(path);
    }

    /// Whether nothing is staged.
    pub(crate) fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.pictures.is_empty()
    }
}

/// The picture a clipboard entry holds, decoded; `None` for a format that
/// is not a raster picture or does not decode.
fn decode_clipboard(image: &gpui::Image) -> Option<image::RgbaImage> {
    use gpui::ImageFormat as Format;
    let format = match image.format {
        Format::Png => image::ImageFormat::Png,
        Format::Jpeg => image::ImageFormat::Jpeg,
        Format::Webp => image::ImageFormat::WebP,
        Format::Gif => image::ImageFormat::Gif,
        Format::Bmp => image::ImageFormat::Bmp,
        Format::Svg | Format::Tiff | Format::Ico | Format::Pnm => return None,
    };
    image::load_from_memory_with_format(&image.bytes, format)
        .ok()
        .map(|decoded| decoded.to_rgba8())
}

impl Shell {
    /// Asks the system's file picker for files to send in the chat on
    /// screen.
    pub(crate) fn pick_files(&mut self, cx: &mut Context<Self>) {
        if self.thread.is_none() {
            return;
        }
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                this.update(cx, |this, cx| this.attach(paths, cx)).ok();
            }
        })
        .detach();
    }

    /// Stages `paths` in the open chat's composer.
    pub(crate) fn attach(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if let Some(thread) = &mut self.thread
            && thread.editing.is_none()
        {
            thread.attached.add(paths);
            cx.notify();
        }
    }

    fn unattach(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(thread) = &mut self.thread
            && index < thread.attached.paths.len()
        {
            let path = thread.attached.paths.remove(index);
            thread.attached.forget_edit(&path);
            cx.notify();
        }
    }

    fn unattach_picture(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(thread) = &mut self.thread
            && index < thread.attached.pictures.len()
        {
            thread.attached.pictures.remove(index);
            cx.notify();
        }
    }

    /// What Ctrl/Cmd+V does with a clipboard that holds a picture or copied
    /// files and no text: stages them in the open chat. `false` leaves the
    /// paste to the text box.
    pub(crate) fn paste_clipboard(&mut self, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        if self
            .thread
            .as_ref()
            .is_none_or(|thread| thread.editing.is_some())
        {
            return false;
        }
        if item.text().is_some_and(|text| !text.trim().is_empty()) {
            return false;
        }
        let key = self.open_key().cloned();
        let mut files = Vec::new();
        let mut pictures = Vec::new();
        for entry in item.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(paths) => files.extend(paths.paths().to_vec()),
                ClipboardEntry::Image(picture) => pictures.push(picture.clone()),
                ClipboardEntry::String(_) => {}
            }
        }
        if files.is_empty() && pictures.is_empty() {
            return false;
        }
        if !files.is_empty() {
            self.attach(files, cx);
        } else if let Some(picture) = pictures.into_iter().next() {
            // A screenshot can be large: decode it off the window's thread.
            let decoded = cx
                .background_executor()
                .spawn(async move { decode_clipboard(&picture).and_then(Pasted::new) });
            cx.spawn(async move |this, cx| {
                let pasted = decoded.await;
                this.update(cx, |this, cx| match pasted {
                    // The person may have gone to another chat meanwhile.
                    Some(pasted) if this.open_key() == key.as_ref() => {
                        if let Some(thread) = &mut this.thread {
                            thread.attached.pictures.push(pasted);
                        }
                        cx.notify();
                    }
                    Some(_) => {}
                    None => {
                        let failure = translated(this.locale, "That picture could not be read.");
                        this.toast(failure, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        true
    }

    /// The staged files, each with its size and a way to drop it, and the
    /// choice to send them as documents.
    pub(crate) fn attached_strip(
        &self,
        thread: &crate::conversation::Thread,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let files = thread
            .attached
            .paths
            .iter()
            .enumerate()
            .map(|(index, path)| {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let size = std::fs::metadata(path)
                    .map(|meta| chirpy_core::util::bytes(meta.len()))
                    .unwrap_or_default();
                h_flex()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(4.))
                    .max_w(px(240.))
                    .rounded(px(6.))
                    .bg(tokens.muted)
                    .text_size(size::meta())
                    .child(match thread.attached.thumbnails.get(path) {
                        Some(thumbnail) => img(thumbnail.preview())
                            .size(px(28.))
                            .rounded(px(4.))
                            .object_fit(ObjectFit::Cover)
                            .into_any_element(),
                        None => icon_of(IconName::File, tokens.muted_foreground).into_any_element(),
                    })
                    .child(div().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(tokens.muted_foreground)
                            .child(size),
                    )
                    .when(crate::crop::is_picture_file(path), |chip| {
                        let path = path.clone();
                        chip.child(
                            div()
                                .id(("crop-file", index))
                                .flex_shrink_0()
                                .reachable(tokens)
                                .labelled(translated(self.locale, "Edit picture"))
                                .cursor_pointer()
                                .child(icon_of(IconName::Crop, tokens.muted_foreground))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.edit_staged_file(path.clone(), cx)
                                })),
                        )
                    })
                    .child(
                        div()
                            .id(("unattach", index))
                            .flex_shrink_0()
                            .reachable(tokens)
                            .labelled(translated(self.locale, "Remove"))
                            .cursor_pointer()
                            .child(icon_of(IconName::X, tokens.muted_foreground))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.unattach(index, cx)
                            })),
                    )
            });
        let pictures = thread
            .attached
            .pictures
            .iter()
            .enumerate()
            .map(|(index, picture)| {
                div()
                    .relative()
                    .child(
                        img(picture.preview.clone())
                            .size(px(64.))
                            .rounded(px(6.))
                            .object_fit(ObjectFit::Cover),
                    )
                    .child(
                        div()
                            .id(("crop-picture", index))
                            .absolute()
                            .bottom(px(2.))
                            .right(px(2.))
                            .p(px(2.))
                            .rounded_full()
                            .bg(tokens.panel)
                            .reachable(tokens)
                            .labelled(translated(self.locale, "Edit picture"))
                            .cursor_pointer()
                            .child(icon_of(IconName::Crop, tokens.foreground))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.edit_pasted_picture(index, cx)
                            })),
                    )
                    .child(
                        div()
                            .id(("unattach-picture", index))
                            .absolute()
                            .top(px(2.))
                            .right(px(2.))
                            .p(px(2.))
                            .rounded_full()
                            .bg(tokens.panel)
                            .reachable(tokens)
                            .labelled(translated(self.locale, "Remove"))
                            .cursor_pointer()
                            .child(icon_of(IconName::X, tokens.foreground))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.unattach_picture(index, cx)
                            })),
                    )
            });
        v_flex()
            .gap(px(6.))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(pictures)
                    .children(files),
            )
            .when(!thread.attached.paths.is_empty(), |column| {
                column.child(
                    Switch::new("send-as-files")
                        .checked(thread.attached.as_files)
                        .label(translated(
                            self.locale,
                            "Send as files, in their original quality",
                        ))
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(thread) = &mut this.thread {
                                thread.attached.as_files = *checked;
                            }
                            cx.notify();
                        })),
                )
            })
            // A channel's posts are public, so nothing there is seen once.
            .when(
                thread.attached.may_send_once()
                    && ChatKind::from_id(&thread.key.chat) != ChatKind::Broadcast,
                |column| {
                    column.child(
                        Switch::new("send-once")
                            .checked(thread.attached.once)
                            .label(translated(
                                self.locale,
                                "View once: it can be opened one time, on a phone",
                            ))
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(thread) = &mut this.thread {
                                    thread.attached.once = *checked;
                                }
                                cx.notify();
                            })),
                    )
                },
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod attach_tests {
    use super::*;

    /// WhatsApp takes one photo to be seen once from a linked device, and
    /// nothing else: the switch's choice holds only while that is staged.
    #[test]
    fn only_one_photo_alone_is_sent_to_be_seen_once() {
        let pasted = || Pasted::new(image::RgbaImage::new(2, 2)).unwrap();
        let staged = |paths: &[&str], pictures: usize, as_files: bool| Attached {
            paths: paths.iter().map(PathBuf::from).collect(),
            pictures: (0..pictures).map(|_| pasted()).collect(),
            as_files,
            once: true,
            ..Attached::default()
        };
        assert!(staged(&["photo.jpg"], 0, false).sends_once());
        assert!(staged(&[], 1, false).sends_once());
        assert!(!staged(&["photo.jpg"], 0, true).sends_once(), "as a file");
        assert!(!staged(&["photo.jpg", "second.png"], 0, false).sends_once());
        assert!(!staged(&["photo.jpg"], 1, false).sends_once());
        assert!(!staged(&["clip.mp4"], 0, false).sends_once());
        assert!(!staged(&[], 0, false).sends_once());
        let unasked = Attached {
            once: false,
            ..staged(&["photo.jpg"], 0, false)
        };
        assert!(!unasked.sends_once());
    }

    #[test]
    fn a_clipboard_picture_decodes_to_straight_rgba() {
        let source = image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 128]));
        let mut bytes = Vec::new();
        source
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let clipboard = gpui::Image {
            format: gpui::ImageFormat::Png,
            bytes,
            id: 1,
        };
        let decoded = decode_clipboard(&clipboard).expect("a PNG decodes");
        assert_eq!(decoded.dimensions(), (3, 2));
        let pasted = Pasted::new(decoded).expect("pixels");
        assert_eq!((pasted.width, pasted.height), (3, 2));
        assert_eq!(&pasted.rgba[..4], &[10, 20, 30, 128]);
        // A format that is not a raster picture is left to the text box.
        let svg = gpui::Image {
            format: gpui::ImageFormat::Svg,
            bytes: b"<svg/>".to_vec(),
            id: 2,
        };
        assert!(decode_clipboard(&svg).is_none());
    }

    #[test]
    fn staging_skips_folders_and_files_already_there() {
        let dir = std::env::temp_dir();
        let file = dir.join(format!("chirpy-attach-{}.txt", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        let mut attached = Attached::default();
        attached.add([file.clone(), dir.clone(), file.clone()]);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(attached.paths, vec![file]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_preview_is_small_and_keeps_its_shape() {
        assert_eq!(preview_size(3000, 2000), (256, 170));
        assert_eq!(preview_size(100, 4000), (6, 256));
        assert_eq!(preview_size(1, 9000), (1, 256));
        assert_eq!(preview_size(120, 80), (120, 80));
    }

    fn owned(answers: &[&str]) -> Vec<String> {
        answers.iter().map(|answer| (*answer).to_owned()).collect()
    }

    #[test]
    fn blank_answers_after_the_first_two_are_dropped() {
        assert_eq!(
            answers_of(owned(&["a", "b", "", "c", " "])),
            owned(&["a", "b", "c"])
        );
        // The first two stay, blank or not, so the poll says what is missing.
        assert_eq!(answers_of(owned(&["a", "", ""])), owned(&["a", ""]));
    }
}
