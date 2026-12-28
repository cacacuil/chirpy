//! Sharing the screen in a video call.
//!
//! GPUI captures the screen through each system's own mechanism
//! (ScreenCaptureKit on macOS, X11 on Linux, Windows Graphics Capture on
//! Windows; GPUI has no capture on Wayland yet, see [`supported`]). Each picture is handed to the core's
//! [`chirpy_core::screen::Screen`], and the call sends it in the camera's
//! place. Nothing is captured before the person confirms, and the capture
//! stops with the share, the call, or the call letting go of it. A computer
//! with several screens is asked which one; GPUI lists screens only, so one
//! window cannot be picked.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, ScreenCaptureSource, SharedString, SourceMetadata,
    StatefulInteractiveElement as _, Styled as _, div,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::Command;
use chirpy_core::i18n::{self, Locale};
use chirpy_core::screen::{Frame, Screen};

use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// A screen being captured for the call. Dropping it stops the capture.
pub(crate) struct Sharing {
    /// The picture's way to the call; the capture's callback holds it too.
    screen: Arc<Screen>,
    _stream: Box<dyn gpui::ScreenCaptureStream>,
}

/// Whether this system can hand over a screen. GPUI says it can on Wayland
/// and then lists no screen there (its capture through the desktop portal is
/// not written yet), so a share could only fail: no button is offered.
pub(crate) fn supported(cx: &gpui::App) -> bool {
    cx.is_screen_capture_supported() && cx.compositor_name() != "Wayland"
}

/// The screens the system lists, for the question to offer when there is
/// more than one. Empty until the system has answered, and when it lists
/// none it can describe.
#[derive(Default)]
pub(crate) struct Screens {
    list: Vec<(Rc<dyn ScreenCaptureSource>, SourceMetadata)>,
    chosen: usize,
}

/// The screen offered first: the main one when the system names it, else
/// the first listed.
fn main_screen(screens: &[SourceMetadata]) -> usize {
    screens
        .iter()
        .position(|screen| screen.is_main == Some(true))
        .unwrap_or(0)
}

/// How a screen reads in the list: the system's name for it, else its place
/// in the list, with its size.
fn screen_name(locale: Locale, index: usize, screen: &SourceMetadata) -> String {
    let name = match &screen.label {
        Some(label) if !label.is_empty() => label.to_string(),
        _ => i18n::fill(
            &translated(locale, "Screen {number}"),
            &[("number", &(index + 1).to_string())],
        ),
    };
    format!(
        "{name} · {} × {}",
        screen.resolution.width.0, screen.resolution.height.0
    )
}

/// Where the Share screen button stands.
#[derive(Default)]
pub(crate) enum Share {
    #[default]
    Off,
    /// The person was asked whether to share and has not answered.
    Asked(Screens),
    /// The system is being asked for the screen.
    Starting,
    On(Sharing),
}

impl Share {
    /// Whether a share is on its way or running: the button then stops it.
    pub(crate) fn wanted(&self) -> bool {
        matches!(self, Self::Starting | Self::On(_))
    }
}

/// One captured picture as the core reads it. `None` for a layout this
/// build does not know, or a picture shorter than it claims.
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn picture(frame: gpui::ScreenCaptureFrame) -> Option<Frame> {
    use chirpy_core::screen::Order;
    use scap::frame::Frame as Captured;
    let side = |side: i32| usize::try_from(side).ok();
    let (width, height, data, order) = match frame.0 {
        Captured::YUVFrame(frame) => {
            return Frame::nv12(
                side(frame.width)?,
                side(frame.height)?,
                frame.luminance_bytes,
                side(frame.luminance_stride)?,
                frame.chrominance_bytes,
                side(frame.chrominance_stride)?,
            );
        }
        Captured::RGB(frame) => (frame.width, frame.height, frame.data, Order::Rgb),
        Captured::RGBx(frame) => (frame.width, frame.height, frame.data, Order::Rgb),
        Captured::XBGR(frame) => (frame.width, frame.height, frame.data, Order::Xbgr),
        Captured::BGRx(frame) => (frame.width, frame.height, frame.data, Order::Bgr),
        Captured::BGR0(frame) => (frame.width, frame.height, frame.data, Order::Bgr),
        Captured::BGRA(frame) => (frame.width, frame.height, frame.data, Order::Bgr),
    };
    Frame::tight(side(width)?, side(height)?, data, order)
}

/// One captured picture as the core reads it: GPUI asks ScreenCaptureKit for
/// 32-bit BGRA, whose rows may be padded.
#[cfg(target_os = "macos")]
fn picture(frame: gpui::ScreenCaptureFrame) -> Option<Frame> {
    use objc2_core_video::{
        CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight,
        CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
        CVPixelBufferUnlockBaseAddress,
    };
    let buffer = &*frame.0;
    // SAFETY: `frame` retains the buffer for the whole call. Its base address
    // is read only between a successful lock and the unlock that follows,
    // and only `stride * height` bytes of it, which is the buffer's own
    // size; they are copied out before the unlock.
    let (width, height, stride, data) = unsafe {
        if CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) != 0 {
            return None;
        }
        let width = CVPixelBufferGetWidth(buffer);
        let height = CVPixelBufferGetHeight(buffer);
        let stride = CVPixelBufferGetBytesPerRow(buffer);
        let base = CVPixelBufferGetBaseAddress(buffer).cast::<u8>();
        let data =
            (!base.is_null()).then(|| std::slice::from_raw_parts(base, stride * height).to_vec());
        CVPixelBufferUnlockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly);
        (width, height, stride, data)
    };
    Frame::packed(
        width,
        height,
        stride,
        data?,
        chirpy_core::screen::Order::Bgr,
    )
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn picture(_: gpui::ScreenCaptureFrame) -> Option<Frame> {
    None
}

impl Shell {
    /// The Share screen button was pressed: stops a share, or asks first.
    pub(crate) fn toggle_screen_share(&mut self, cx: &mut Context<Self>) {
        if self.calls.share.wanted() {
            self.stop_screen_share(cx);
            return;
        }
        self.calls.share = Share::Asked(Screens::default());
        cx.notify();
        // Which screens there are, for the question to offer. Listing them
        // captures nothing.
        let sources = cx.screen_capture_sources();
        cx.spawn(async move |this, cx| {
            let Some(sources) = sources.await.ok().and_then(Result::ok) else {
                return;
            };
            let list: Vec<_> = sources
                .into_iter()
                .filter_map(|source| {
                    let screen = source.metadata().ok()?;
                    Some((source, screen))
                })
                .collect();
            let _ = this.update(cx, |this, cx| {
                // Answered, or the call ended, before the system did.
                let Share::Asked(screens) = &mut this.calls.share else {
                    return;
                };
                let known: Vec<_> = list.iter().map(|(_, screen)| screen.clone()).collect();
                screens.chosen = main_screen(&known);
                screens.list = list;
                cx.notify();
            });
        })
        .detach();
    }

    /// Lets go of the screen and tells the call, which goes back to how the
    /// camera was.
    pub(crate) fn stop_screen_share(&mut self, cx: &mut Context<Self>) {
        let was_sharing = self.calls.share.wanted();
        self.calls.share = Share::Off;
        if was_sharing {
            self.call_command(Command::ShareCallScreen(None), cx);
        }
        cx.notify();
    }

    /// Lets go of a screen the call no longer reads: the share was refused,
    /// the camera took its place, or the call ended.
    pub(crate) fn settle_screen_share(&mut self) {
        let live = self
            .calls
            .screen
            .call()
            .is_some_and(|call| call.phase.is_live());
        let dropped = match &self.calls.share {
            Share::On(sharing) => !live || !sharing.screen.wanted(),
            Share::Asked(_) | Share::Starting => !live,
            Share::Off => false,
        };
        if dropped {
            self.calls.share = Share::Off;
        }
    }

    /// The person confirmed: takes the screen they chose, or asks the system
    /// for the main one when it had not listed any yet, and hands its
    /// pictures to the call.
    fn start_screen_share(&mut self, cx: &mut Context<Self>) {
        let chosen = match std::mem::replace(&mut self.calls.share, Share::Starting) {
            Share::Asked(mut screens) if screens.chosen < screens.list.len() => {
                Some(screens.list.swap_remove(screens.chosen).0)
            }
            _ => None,
        };
        cx.notify();
        let sources = chosen.is_none().then(|| cx.screen_capture_sources());
        cx.spawn(async move |this, cx| {
            let stream = async {
                let source = match (chosen, sources) {
                    (Some(source), _) => source,
                    (None, Some(sources)) => {
                        let sources = sources.await.ok()?.ok()?;
                        // The main screen when the system names one, else the first.
                        sources
                            .iter()
                            .find(|source| {
                                source
                                    .metadata()
                                    .is_ok_and(|metadata| metadata.is_main == Some(true))
                            })
                            .or(sources.first())?
                            .clone()
                    }
                    (None, None) => return None,
                };
                let (screen, feed) = chirpy_core::screen::share();
                let screen = Arc::new(screen);
                let shown = Arc::clone(&screen);
                let said = AtomicBool::new(false);
                let executor = cx.update(|cx| cx.foreground_executor().clone());
                let stream = source
                    .stream(
                        &executor,
                        Box::new(move |frame| match picture(frame) {
                            Some(frame) => {
                                // Said once a share, for a report of one that shows nothing.
                                if !said.swap(true, Ordering::Relaxed) {
                                    let (width, height) = frame.size();
                                    log::info!("[CALL] the screen's first picture: {width}x{height}");
                                }
                                shown.show(frame);
                            }
                            None => {
                                if !said.swap(true, Ordering::Relaxed) {
                                    log::warn!("[CALL] the screen's picture is in a layout Chirpy does not read");
                                }
                            }
                        }),
                    )
                    .await
                    .ok()?
                    .ok()?;
                Some((
                    Sharing {
                        screen,
                        _stream: stream,
                    },
                    feed,
                ))
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                // Stopped, or the call ended, while the system was asked.
                if !matches!(this.calls.share, Share::Starting) {
                    return;
                }
                match stream {
                    Some((sharing, feed)) => {
                        this.calls.share = Share::On(sharing);
                        this.call_command(Command::ShareCallScreen(Some(feed)), cx);
                    }
                    None => {
                        this.calls.share = Share::Off;
                        log::warn!("[CALL] the system gave no screen to share");
                        this.toast(translated(this.locale, "Could not share your screen."), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The question asked before any of the screen leaves this computer.
    pub(crate) fn screen_share_question(
        &self,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        // One screen needs no choosing.
        let screens = match &self.calls.share {
            Share::Asked(screens) if screens.list.len() > 1 => Some(screens),
            _ => None,
        };
        let choices = screens.map(|screens| {
            v_flex()
                .gap(px(2.))
                .children(screens.list.iter().enumerate().map(|(index, (_, screen))| {
                    h_flex()
                        .id(SharedString::from(format!("screen-{index}")))
                        .reachable(tokens)
                        .gap(px(6.))
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(size::radius())
                        .cursor_pointer()
                        .hover(|style| style.bg(tokens.muted))
                        .child(div().w(px(16.)).when(index == screens.chosen, |mark| {
                            mark.child(icon_of(IconName::Check, tokens.accent))
                        }))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .child(screen_name(locale, index, screen)),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Share::Asked(screens) = &mut this.calls.share {
                                screens.chosen = index;
                                cx.notify();
                            }
                        }))
                }))
        });
        v_flex()
            .flex_shrink_0()
            .mx_auto()
            .w(px(420.))
            .max_w_full()
            .p(px(16.))
            .gap(px(8.))
            .rounded(px(12.))
            .border_1()
            .border_color(tokens.border)
            .bg(tokens.panel)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(locale, "Share your screen?")),
            )
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(translated(
                        locale,
                        "Everyone in the call sees your whole screen in place of your camera, with anything that appears on it.",
                    )),
            )
            .children(choices)
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "screen-share-cancel",
                            translated(locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.calls.share = Share::Off;
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "screen-share-start",
                            translated(locale, "Share screen"),
                            Look::Primary,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.start_screen_share(cx);
                        })),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{DevicePixels, size};

    fn screen(label: Option<&str>, main: Option<bool>) -> SourceMetadata {
        SourceMetadata {
            id: 0,
            label: label.map(|label| SharedString::from(label.to_owned())),
            is_main: main,
            resolution: size(DevicePixels(2560), DevicePixels(1440)),
        }
    }

    /// The main screen is offered first where the system names one; where it
    /// names none (X11, Windows), the first listed is.
    #[test]
    fn the_main_screen_is_offered_first() {
        let named = [screen(None, Some(false)), screen(None, Some(true))];
        assert_eq!(main_screen(&named), 1);
        let unnamed = [screen(None, None), screen(None, None)];
        assert_eq!(main_screen(&unnamed), 0);
        assert_eq!(main_screen(&[]), 0);
    }

    /// A screen reads by the system's name and its size, or by its place in
    /// the list when the system gives no name.
    #[test]
    fn a_screen_reads_by_name_and_size() {
        let locale = Locale::default();
        assert_eq!(
            screen_name(locale, 0, &screen(Some("Studio Display"), Some(true))),
            "Studio Display · 2560 × 1440"
        );
        assert_eq!(
            screen_name(locale, 1, &screen(None, None)),
            "Screen 2 · 2560 × 1440"
        );
        assert_eq!(
            screen_name(locale, 0, &screen(Some(""), None)),
            "Screen 1 · 2560 × 1440"
        );
    }
}
