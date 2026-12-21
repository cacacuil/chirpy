//! Videos and round video notes playing inside their message.
//!
//! The decoding, the AAC sound, the speed stretch and the clock are
//! `chirpy_core::video::Player`: one video plays
//! at a time, it pauses once its message has been off screen for a moment,
//! and it stops when the chat is left. This module draws its frame in the
//! bubble (a [`RenderImage`] made when a new frame is due), the play and
//! pause button over it, and a bar with the seek track, the clock, the sound
//! switch and the speed chip. A file the player cannot decode opens in the
//! system's player, as every video did before. A video note is the same
//! picture cropped to a circle.

use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, ImageSource, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, RenderImage, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, div, img,
};
use gpui_component::h_flex;
use gpui_kit_assets::IconName;

use chirpy_core::model::Message;
use chirpy_core::video::{Notice, State};

use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Reachable as _, icon_of};

/// How often a playing video's frame is looked for.
const TICK: Duration = Duration::from_millis(33);
/// The seek track's cells.
const TRACK: usize = 24;

/// The playing video and the picture drawn for its frame.
pub(crate) struct Video {
    pub(crate) player: chirpy_core::video::Player,
    shown: Option<Shown>,
    ticking: bool,
}

/// The frame on screen: the message it belongs to and which of the core's
/// frames it was made from.
struct Shown {
    message: String,
    serial: u64,
    image: Arc<RenderImage>,
}

impl Video {
    /// A player that wakes the window through `waker`.
    pub(crate) fn new(waker: chirpy_core::Waker) -> Self {
        Self {
            player: chirpy_core::video::Player::new(waker),
            shown: None,
            ticking: false,
        }
    }

    /// The picture of `message`'s frame, if its video is the one loaded.
    fn frame(&self, message: &str) -> Option<Arc<RenderImage>> {
        self.shown
            .as_ref()
            .filter(|shown| shown.message == message)
            .map(|shown| shown.image.clone())
    }
}

/// How a video is laid out: its clock before it starts, whether it is a
/// round note, and the size drawn.
#[derive(Clone, Copy)]
pub(crate) struct Stage {
    pub(crate) seconds: Option<u32>,
    pub(crate) note: bool,
    pub(crate) size: (f32, f32),
    /// The file's size in bytes while it waits for a click to download, so
    /// the button over the poster says what a click costs.
    pub(crate) fetch: Option<u64>,
}

/// The ring round a started video note: a faint track, and the played part
/// from twelve o'clock clockwise (`chirpy_core::video::ring_offsets`).
fn progress_ring(fraction: f32, tokens: &Tokens) -> AnyElement {
    let (track, played) = (tokens.muted_foreground.opacity(0.35), tokens.accent);
    gpui::canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let center = bounds.center();
            let radius = f32::from(bounds.size.width.min(bounds.size.height)) / 2. - 2.;
            let stroke = |fraction: f32, color: gpui::Hsla, window: &mut gpui::Window| {
                let mut points = chirpy_core::video::ring_offsets(radius, fraction)
                    .into_iter()
                    .map(|(x, y)| gpui::point(center.x + px(x), center.y + px(y)));
                let Some(first) = points.next() else {
                    return;
                };
                let mut path = gpui::PathBuilder::stroke(px(3.));
                path.move_to(first);
                for point in points {
                    path.line_to(point);
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            };
            stroke(1., track, window);
            stroke(fraction, played, window);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// `m:ss`.
fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl Shell {
    /// A video message: its poster or the playing frame, the button over it
    /// and, once started, the bar under it.
    pub(crate) fn video_card(
        &self,
        message: &Message,
        stage: Stage,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let poster = self.picture_shaped(
            message,
            None,
            stage.size.0,
            stage.size.1,
            stage.note,
            tokens,
        );
        let id = message.id.clone();
        let click = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.use_media(&id, crate::media::Then::PlayVideo, window, cx)
        });
        self.video_stage(&message.id, poster, stage, click, tokens, cx)
    }

    /// The video `id` plays in: `poster` until it has a frame, `click` to
    /// start or pause it.
    pub(crate) fn video_stage(
        &self,
        id: &str,
        poster: AnyElement,
        shape: Stage,
        click: impl Fn(&ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Stage {
            seconds,
            note,
            size: (width, height),
            fetch,
        } = shape;
        self.video.player.saw(id);
        let status = self.video.player.status(id);
        let playing = status
            .as_ref()
            .is_some_and(|status| status.state == State::Playing);
        let loading = status
            .as_ref()
            .is_some_and(|status| status.state == State::Loading);
        let frame = self.video.frame(id);
        let surface = match frame {
            Some(frame) => div()
                .size_full()
                .child(
                    img(ImageSource::Render(frame))
                        .size_full()
                        .object_fit(ObjectFit::Cover)
                        .when(note, |frame| frame.rounded_full()),
                )
                .into_any_element(),
            None => poster,
        };
        let total = status
            .as_ref()
            .map(|status| status.total)
            .filter(|total| !total.is_zero())
            .or_else(|| seconds.map(|seconds| Duration::from_secs(u64::from(seconds))));
        let fraction = status.as_ref().map_or(0., |status| {
            total.map_or(0., |total| {
                (status.position.as_secs_f32() / total.as_secs_f32().max(0.001)).clamp(0., 1.)
            })
        });
        let shown_clock = match (&status, total) {
            (Some(status), _) => clock(status.position),
            (None, Some(total)) => clock(total),
            (None, None) => String::new(),
        };
        let button = match fetch.filter(|_| status.is_none()) {
            // Not here yet: what a click fetches, as WhatsApp shows it.
            Some(bytes) => h_flex()
                .h(px(36.))
                .px(px(12.))
                .gap(px(6.))
                .rounded_full()
                .bg(gpui::black().opacity(0.55))
                .text_color(gpui::white())
                .text_size(size::meta())
                .child(icon_of(IconName::Download, gpui::white()))
                .when(bytes > 0, |pill| {
                    pill.child(chirpy_core::util::bytes(bytes))
                }),
            None => h_flex()
                .size(px(44.))
                .rounded_full()
                .bg(gpui::black().opacity(0.55))
                .justify_center()
                .child(icon_of(
                    if playing {
                        IconName::Pause
                    } else {
                        IconName::Play
                    },
                    gpui::white(),
                )),
        };
        let mut stage = div()
            .id(SharedString::from(format!("video-{id}")))
            .relative()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .when(note, |stage| stage.rounded_full())
            .when(!note, |stage| stage.rounded(px(8.)))
            .child(surface)
            .child(
                div()
                    .id(SharedString::from(format!("video-toggle-{id}")))
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .reachable(tokens)
                    .cursor_pointer()
                    .on_click(click)
                    // The button stays up while it plays only on hover.
                    .child(
                        div()
                            .when(playing, |button| button.opacity(0.))
                            .hover(|button| button.opacity(1.))
                            .when(loading, |button| button.opacity(0.6))
                            .child(button),
                    ),
            );
        if status.is_none() && !shown_clock.is_empty() && !note {
            stage = stage.child(
                div()
                    .absolute()
                    .bottom(px(6.))
                    .left(px(6.))
                    .px(px(6.))
                    .rounded(px(4.))
                    .bg(gpui::black().opacity(0.55))
                    .text_color(gpui::white())
                    .text_size(size::meta())
                    .child(shown_clock.clone()),
            );
        }
        if status.is_some() {
            stage = stage.child(self.video_bar(id, fraction, &shown_clock, note, cx));
            if note {
                stage = stage.child(progress_ring(fraction, tokens));
            }
        }
        stage.into_any_element()
    }

    /// The bar over a started video's foot: seek track, clock, sound, speed.
    fn video_bar(
        &self,
        message: &str,
        fraction: f32,
        shown_clock: &str,
        note: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = self.video.player.muted();
        let speed = chirpy_core::audio::speed_label(self.video.player.speed());
        let mut track = h_flex().flex_1().h(px(14.)).gap(px(1.)).items_center();
        for cell in 0..TRACK {
            let lit = (cell as f32 + 0.5) / TRACK as f32 <= fraction;
            let id = message.to_owned();
            let at = cell as f32 / TRACK as f32;
            track = track.child(
                div()
                    .id(SharedString::from(format!("video-seek-{message}-{cell}")))
                    .flex_1()
                    .h(px(if lit { 6. } else { 4. }))
                    .rounded(px(1.))
                    .bg(if lit {
                        gpui::white()
                    } else {
                        gpui::white().opacity(0.4)
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.video.player.seek(&id, at);
                        this.tick_video(cx);
                    })),
            );
        }
        let chip = |id: String| {
            div()
                .id(SharedString::from(id))
                .px(px(6.))
                .rounded_full()
                .bg(gpui::white().opacity(0.2))
                .cursor_pointer()
        };
        h_flex()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .when(note, |bar| bar.px(px(36.)).pb(px(12.)))
            .when(!note, |bar| bar.px(px(8.)).pb(px(6.)))
            .pt(px(14.))
            .gap(px(6.))
            .items_center()
            .text_size(size::meta())
            .text_color(gpui::white())
            .bg(gpui::black().opacity(0.0))
            // Clicks on the bar are the bar's, not a pause.
            .occlude()
            .when(!note, |bar| bar.child(shown_clock.to_owned()))
            .child(track)
            .child(
                chip(format!("video-sound-{message}"))
                    .child(icon_of(
                        if muted {
                            IconName::VolumeX
                        } else {
                            IconName::Volume2
                        },
                        gpui::white(),
                    ))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.video.player.toggle_mute();
                        cx.notify();
                    })),
            )
            .child(
                chip(format!("video-speed-{message}"))
                    .child(speed)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.video.player.cycle_speed();
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// Plays or pauses `id`'s video from `path`, ending a voice note that
    /// was playing: one sound at a time.
    pub(crate) fn play_video(&mut self, id: &str, path: &std::path::Path, cx: &mut Context<Self>) {
        self.player.stop();
        self.video.player.toggle(id, path);
        self.tick_video(cx);
        cx.notify();
    }

    /// Puts the loaded video's newest frame in the window, letting go of the
    /// picture it replaces.
    fn sync_video_frame(&mut self, cx: &mut Context<Self>) {
        let wanted = self.video.player.message().and_then(|message| {
            let status = self.video.player.status(message)?;
            Some((message.to_owned(), status.serial, status.frame?))
        });
        match wanted {
            None => {
                if let Some(old) = self.video.shown.take() {
                    cx.drop_image(old.image, None);
                }
            }
            Some((message, serial, frame)) => {
                let current = self
                    .video
                    .shown
                    .as_ref()
                    .is_some_and(|shown| shown.message == message && shown.serial == serial);
                if !current && let Some(image) = crate::calls::render_image(&frame) {
                    let old = self.video.shown.replace(Shown {
                        message,
                        serial,
                        image,
                    });
                    if let Some(old) = old {
                        cx.drop_image(old.image, None);
                    }
                }
            }
        }
    }

    /// Stops the video and takes its picture out of the window: on leaving
    /// the chat it belongs to.
    pub(crate) fn stop_video(&mut self, cx: &mut Context<Self>) {
        self.video.player.stop();
        self.sync_video_frame(cx);
    }

    /// Pulls frames and redraws until the video pauses or ends.
    pub(crate) fn tick_video(&mut self, cx: &mut Context<Self>) {
        if self.video.ticking {
            return;
        }
        self.video.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let going = this.update(cx, |shell, cx| {
                    let poll = shell.video.player.poll();
                    if let Some(Notice::Unsupported(path)) = poll.notice
                        && let Err(error) = chirpy_core::opener::open_or_reveal(shell.locale, &path)
                    {
                        shell.toast(error, cx);
                    }
                    shell.sync_video_frame(cx);
                    cx.notify();
                    let going = shell
                        .video
                        .player
                        .message()
                        .and_then(|message| shell.video.player.status(message))
                        .is_some_and(|status| status.state != State::Paused);
                    shell.video.ticking = going;
                    going
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }
}

#[cfg(all(test, feature = "demo"))]
mod tests {
    use super::*;

    #[test]
    fn the_demos_clip_is_a_video_the_player_decodes() {
        let folder = tempfile::tempdir().unwrap();
        let chat = chirpy_core::model::Chat::new("1@s.whatsapp.net".into(), "Demo".into());
        let video = crate::showcase::messages(&chat, 0)
            .into_iter()
            .find(|message| matches!(message.content, chirpy_core::model::Content::Video { .. }))
            .expect("the showcase has a video");
        let path = crate::showcase::fetch(&video, folder.path()).unwrap();
        let mut frames = chirpy_core::video::Frames::open(&path, 320);
        let (at, picture) = frames.next().expect("a first frame");
        assert_eq!(at, Duration::ZERO);
        assert!(picture.width > 0 && picture.height > 0);
        assert_eq!(frames.length, Some(Duration::from_secs(3)));
    }

    #[test]
    fn a_clock_reads_minutes_and_seconds() {
        assert_eq!(clock(Duration::from_secs(3)), "0:03");
        assert_eq!(clock(Duration::from_secs(61)), "1:01");
    }
}
