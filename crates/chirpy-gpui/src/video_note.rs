//! Recording a round video message: the camera in a circle, a take of up to
//! a minute, then Send. The camera opens when the dialog does, so the reader
//! frames the picture first; nothing is kept until Record is pressed, and
//! closing the dialog lets the camera, the microphone and the take go.

use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, ImageSource, IntoElement, ObjectFit,
    ParentElement, RenderImage, SharedString, StatefulInteractiveElement as _, Styled,
    StyledImage as _, Window, div, img,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::Command;
use chirpy_core::image::Rgba;
use chirpy_core::store::ChatKey;
use chirpy_core::video_note::{Camcorder, Clip, LONGEST};

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, icon_of, translated};

/// How often the dialog looks for a new picture: the camera's own pace.
const TICK: Duration = Duration::from_millis(40);
/// The circle's side on screen.
const CIRCLE: f32 = 280.;

/// Where a video message is on its way from camera to chat.
enum Stage {
    /// The camera is open: framing, then recording once it rolls.
    Live(Camcorder),
    /// The take is being made into a file.
    Writing,
    /// Recorded, waiting for Send.
    Ready(Clip),
    /// The camera or the recording failed.
    Failed(SharedString),
}

/// The video message being recorded.
pub(crate) struct VideoNote {
    key: ChatKey,
    stage: Stage,
    /// The camera's newest picture, and the frame it was made from.
    picture: Option<Arc<RenderImage>>,
    shown: Option<Arc<Rgba>>,
}

impl Shell {
    /// Opens the camera for a video message to the chat on screen.
    pub(crate) fn open_video_note(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.open_key().cloned() else {
            return;
        };
        self.close_video_note(cx);
        self.video_note = Some(VideoNote {
            key,
            stage: Stage::Live(self.camcorder()),
            picture: None,
            shown: None,
        });
        self.overlay = Some(Overlay::VideoNote);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if !matches!(this.update(cx, Self::tick_video_note), Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn camcorder(&self) -> Camcorder {
        #[cfg(feature = "demo")]
        if self.demo {
            return Camcorder::simulated(self.waker.clone());
        }
        Camcorder::open(self.waker.clone())
    }

    /// Lets the camera, the microphone and the take go.
    pub(crate) fn close_video_note(&mut self, cx: &mut Context<Self>) {
        if let Some(note) = self.video_note.take()
            && let Some(picture) = note.picture
        {
            cx.drop_image(picture, None);
        }
    }

    /// Shows the camera's newest picture and follows the take. `false` once
    /// the dialog is gone.
    fn tick_video_note(&mut self, cx: &mut Context<Self>) -> bool {
        if self.overlay != Some(Overlay::VideoNote) {
            // Another dialog took its place: the camera does not stay on behind it.
            self.close_video_note(cx);
            return false;
        }
        let Some(note) = &mut self.video_note else {
            return false;
        };
        let Stage::Live(camcorder) = &note.stage else {
            return true;
        };
        if let Some(error) = camcorder.error() {
            log::warn!("the video message's camera failed: {error}");
            note.stage = Stage::Failed(translated(
                self.locale,
                "The camera could not be opened. Check that it is connected and not in use by another app.",
            ));
            cx.notify();
            return true;
        }
        let full = camcorder.full();
        let rolling = camcorder.rolling();
        let preview = camcorder.preview();
        let changed = match (&preview, &note.shown) {
            (Some(new), Some(old)) => !Arc::ptr_eq(new, old),
            (new, old) => new.is_some() != old.is_some(),
        };
        if changed && let Some(frame) = preview {
            let old = note.picture.take();
            note.picture = crate::calls::render_image_as(&frame, true);
            note.shown = Some(frame);
            if let Some(old) = old {
                cx.drop_image(old, None);
            }
            cx.notify();
        } else if rolling {
            // The clock moves even when the camera stalls.
            cx.notify();
        }
        if full {
            self.stop_video_note(cx);
        }
        true
    }

    fn roll_video_note(&mut self, cx: &mut Context<Self>) {
        if let Some(VideoNote {
            stage: Stage::Live(camcorder),
            ..
        }) = &mut self.video_note
        {
            camcorder.roll();
            cx.notify();
        }
    }

    /// Ends the take and makes it into a file off the window's thread.
    fn stop_video_note(&mut self, cx: &mut Context<Self>) {
        let Some(note) = &mut self.video_note else {
            return;
        };
        if !matches!(&note.stage, Stage::Live(camcorder) if camcorder.rolling()) {
            return;
        }
        let Stage::Live(camcorder) = std::mem::replace(&mut note.stage, Stage::Writing) else {
            return;
        };
        let take = camcorder.cut();
        let key = note.key.clone();
        let locale = self.locale;
        cx.spawn(async move |this, cx| {
            let written = cx
                .background_executor()
                .spawn(async move { take.clip() })
                .await;
            let _ = this.update(cx, |shell, cx| {
                let Some(note) = &mut shell.video_note else {
                    return;
                };
                if note.key != key || !matches!(note.stage, Stage::Writing) {
                    return;
                }
                note.stage = match written {
                    Ok(clip) => Stage::Ready(clip),
                    Err(error) => {
                        log::warn!("a video message could not be written: {error}");
                        Stage::Failed(translated(
                            locale,
                            "The video message could not be recorded. Try again.",
                        ))
                    }
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Drops the take and opens the camera again.
    fn retake_video_note(&mut self, cx: &mut Context<Self>) {
        let camcorder = self.camcorder();
        if let Some(note) = &mut self.video_note {
            note.stage = Stage::Live(camcorder);
            cx.notify();
        }
    }

    /// Sends the take to its chat, quoting the message being replied to.
    /// While its number is offline the take stays in the dialog, since the
    /// worker would refuse it and a recording is not made twice.
    fn send_video_note(&mut self, cx: &mut Context<Self>) {
        let ready = self.video_note.as_ref().is_some_and(|note| {
            matches!(note.stage, Stage::Ready(_)) && Some(&note.key) == self.open_key()
        });
        if !ready {
            return;
        }
        let sender = self.thread.as_ref().map(|thread| thread.sender.clone());
        if !sender.is_some_and(|sender| self.connected(&sender)) {
            let offline = translated(
                self.locale,
                "This number is not connected right now. Try again once it is online.",
            );
            self.toast(offline, cx);
            return;
        }
        let Some(note) = self.video_note.take() else {
            return;
        };
        if let Some(picture) = note.picture {
            cx.drop_image(picture, None);
        }
        self.overlay = None;
        cx.notify();
        let (Stage::Ready(clip), Some(thread)) = (note.stage, &mut self.thread) else {
            return;
        };
        let command = Command::SendVideoNote {
            chat: thread.key.chat.clone(),
            clip: clip.mp4,
            quoting: thread.reply.take().map(|reply| reply.id.into()),
        };
        if !self.manager.send_from(&thread.sender, &thread.key, command) {
            log::warn!(
                "a video message was not sent: its number is gone or cannot answer this chat"
            );
        }
    }

    /// The dialog: the circle, what is happening under it, and the one
    /// thing to do next.
    pub(crate) fn video_note_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(note) = &self.video_note else {
            return div().into_any_element();
        };
        let locale = self.locale;
        let recording = matches!(&note.stage, Stage::Live(camcorder) if camcorder.rolling());
        let circle = div()
            .size(px(CIRCLE))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .rounded_full()
            .overflow_hidden()
            .bg(tokens.muted)
            .border_2()
            .border_color(if recording {
                tokens.danger
            } else {
                tokens.border
            })
            .map(|circle| match &note.picture {
                Some(picture) => circle.child(
                    img(ImageSource::Render(picture.clone()))
                        .size_full()
                        .rounded_full()
                        .object_fit(ObjectFit::Cover),
                ),
                None => circle.child(icon_of(IconName::Video, tokens.muted_foreground)),
            });
        let clock = |time: Duration| chirpy_core::util::duration(time.as_secs() as u32);
        let line = |text: SharedString| {
            div()
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .text_center()
                .child(text)
        };
        let status = match &note.stage {
            Stage::Live(camcorder) if camcorder.rolling() => h_flex()
                .gap(px(8.))
                .items_center()
                .child(div().size(px(8.)).rounded_full().bg(tokens.danger))
                .child(div().text_size(size::title()).child(format!(
                    "{} / {}",
                    clock(camcorder.elapsed()),
                    clock(LONGEST)
                )))
                .into_any_element(),
            Stage::Live(_) if note.picture.is_none() => {
                line(translated(locale, "Starting the camera…")).into_any_element()
            }
            Stage::Live(_) => line(translated(
                locale,
                "Nothing is recorded until you press Record. Up to one minute.",
            ))
            .into_any_element(),
            Stage::Writing => {
                line(translated(locale, "Preparing your video message…")).into_any_element()
            }
            Stage::Ready(clip) if clip.silent => line(translated(
                locale,
                "Recorded without sound: the microphone was not available.",
            ))
            .into_any_element(),
            Stage::Ready(clip) => div()
                .text_size(size::title())
                .child(chirpy_core::util::duration(clip.seconds))
                .into_any_element(),
            Stage::Failed(why) => line(why.clone()).into_any_element(),
        };
        let actions = match &note.stage {
            Stage::Live(camcorder) if camcorder.rolling() => h_flex().child(
                button(
                    "video-note-stop",
                    translated(locale, "Stop"),
                    Look::Primary,
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_video_note(cx))),
            ),
            Stage::Live(_) => h_flex().child(
                button(
                    "video-note-record",
                    translated(locale, "Record"),
                    Look::Primary,
                    tokens,
                )
                .when(note.picture.is_none(), |record| record.opacity(0.5))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if this
                        .video_note
                        .as_ref()
                        .is_some_and(|note| note.picture.is_some())
                    {
                        this.roll_video_note(cx);
                    }
                })),
            ),
            Stage::Writing => h_flex(),
            Stage::Ready(_) => h_flex()
                .gap(px(8.))
                .child(
                    button(
                        "video-note-again",
                        translated(locale, "Record again"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.retake_video_note(cx)),
                    ),
                )
                .child(
                    button(
                        "video-note-send",
                        translated(locale, "Send"),
                        Look::Primary,
                        tokens,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send_video_note(cx))),
                ),
            Stage::Failed(_) => h_flex().child(
                button(
                    "video-note-again",
                    translated(locale, "Try again"),
                    Look::Primary,
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.retake_video_note(cx))),
            ),
        };
        v_flex()
            .gap(px(14.))
            .items_center()
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(icon_of(IconName::Video, tokens.accent))
                    .child(
                        div()
                            .text_size(size::title())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(translated(locale, "Video message")),
                    ),
            )
            .child(circle)
            .child(div().h(px(24.)).flex().items_center().child(status))
            .child(actions.h(px(36.)).justify_center())
            .into_any_element()
    }
}
