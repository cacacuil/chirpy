//! What the composer sends besides text: voice notes recorded here, and
//! polls. Both go out from the number the text would, the chat's own unless
//! the person explicitly picked another.

use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    px,
};
use gpui_component::input::{Input, InputState};
use gpui_component::switch::Switch;
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::audio::Recorder;
use chirpy_core::backend::Command;
use chirpy_core::model::{PollDraft, PollRefusal};
use chirpy_core::store::ChatKey;

use crate::shell::{Overlay, Shell};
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

    /// Sends the take as a voice note, quoting the message being replied to.
    pub(crate) fn send_recording(&mut self, cx: &mut Context<Self>) {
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
                    .text_size(size::META)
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

    /// The composer's buttons for files, emoji, a poll and a voice note.
    pub(crate) fn compose_tools(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let tool = |id: &'static str, icon: IconName, tip: SharedString| {
            div()
                .id(id)
                .reachable(tokens)
                .labelled(tip)
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .reachable(tokens)
                .cursor_pointer()
                .hover(|style| style.bg(tokens.muted))
                .child(icon_of(icon, tokens.muted_foreground))
        };
        h_flex()
            .gap(px(2.))
            .child(
                tool(
                    "compose-attach",
                    IconName::Paperclip,
                    translated(self.locale, "Attach files"),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx))),
            )
            .child(
                tool(
                    "compose-emoji",
                    IconName::FaceSlightlySmiling,
                    translated(self.locale, "Emoji"),
                )
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_picker(window, cx)),
                ),
            )
            .child(
                tool(
                    "compose-poll",
                    IconName::ChartPie,
                    translated(self.locale, "Poll"),
                )
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.open_poll_form(window, cx)),
                ),
            )
            .child(
                tool(
                    "compose-voice",
                    IconName::Mic,
                    translated(self.locale, "Record a voice note"),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_recording(cx))),
            )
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
        if !self.manager.send_from(&sender, &key, command) {
            log::warn!("a poll was not sent: its number is gone or cannot answer this chat");
        }
        self.poll_form = None;
        self.overlay = None;
        window.focus(&self.focus, cx);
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
                    .text_size(size::TITLE)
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
                        .text_size(size::META)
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
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.send_poll(window, cx)),
                    ),
                ),
            )
            .into_any_element()
    }
}

/// Files staged in the composer, sent with its text as the caption.
#[derive(Clone, Debug, Default)]
pub(crate) struct Attached {
    /// The files, in the order they were added.
    pub(crate) paths: Vec<PathBuf>,
    /// Send every file as a document with its original bytes.
    pub(crate) as_files: bool,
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
            thread.attached.paths.remove(index);
            cx.notify();
        }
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
                    .text_size(size::META)
                    .child(icon_of(IconName::File, tokens.muted_foreground))
                    .child(div().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(tokens.muted_foreground)
                            .child(size),
                    )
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
        v_flex()
            .gap(px(6.))
            .child(h_flex().flex_wrap().gap(px(6.)).children(files))
            .child(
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
            .into_any_element()
    }
}

#[cfg(test)]
mod attach_tests {
    use super::*;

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
