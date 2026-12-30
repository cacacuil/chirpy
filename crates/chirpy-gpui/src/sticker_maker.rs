//! Turning a picture into a sticker. The picture is shown with the square
//! that becomes the sticker: dragging moves it and the slider sizes it. A
//! picture with see-through pixels offers to keep them, and the emojis typed
//! are what the sticker is found by. The worker makes the 512-pixel WebP
//! (`Command::MakeSticker`) and sends it to the chat on screen, or adds it to
//! the favourites.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::AppContext as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, StatefulInteractiveElement as _, Styled, Subscription, Window, canvas, div, hsla, img,
};
use gpui_component::input::{Input, InputState};
use gpui_component::slider::{Slider, SliderEvent, SliderState};
use gpui_component::switch::Switch;
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{AccountId, StickerCrop, StickerDraft};
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, translated};

/// The room the picture is fitted into.
const ROOM: (f32, f32) = (480., 320.);

/// A picture the worker has read, waiting for the window to open the dialog.
pub(crate) struct Picked {
    key: ChatKey,
    path: PathBuf,
    preview: Option<PathBuf>,
    width: u32,
    height: u32,
    transparent: bool,
}

/// The sticker being made.
pub(crate) struct StickerMaker {
    key: ChatKey,
    draft: StickerDraft,
    emojis: Entity<InputState>,
    side: Entity<SliderState>,
    /// Where the last drag event was, in source pixels.
    drag: Option<Point<f32>>,
    area: Rc<Cell<Bounds<Pixels>>>,
    _subscription: Subscription,
}

impl StickerMaker {
    /// Screen points per source pixel.
    fn zoom(&self) -> f32 {
        zoom_of(self.draft.width, self.draft.height)
    }
}

fn zoom_of(width: u32, height: u32) -> f32 {
    (ROOM.0 / width.max(1) as f32).min(ROOM.1 / height.max(1) as f32)
}

/// The smallest square offered: an eighth of the picture's shorter side.
fn smallest_side(width: u32, height: u32) -> u32 {
    (width.min(height) / 8).max(1)
}

impl Shell {
    /// Asks the worker for a picture to make a sticker from; its answer
    /// opens the dialog.
    pub(crate) fn pick_sticker_picture(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.open_key().cloned() else {
            return;
        };
        self.manager.send_in_chat(&key, Command::PickStickerPicture);
        self.sticker_asked = Some(key);
        cx.notify();
    }

    /// Takes the picture the worker read for the chat that asked.
    pub(crate) fn follow_sticker_maker(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        let Event::StickerPicture {
            path,
            preview,
            width,
            height,
            transparent,
        } = event
        else {
            return;
        };
        let Some(key) = self.sticker_asked.take_if(|key| &key.account == account) else {
            return;
        };
        self.sticker_picked = Some(Picked {
            key,
            path: path.clone(),
            preview: preview.clone(),
            width: *width,
            height: *height,
            transparent: *transparent,
        });
        cx.notify();
    }

    /// Opens the dialog on a picked picture, once there is a window to make
    /// its fields in.
    pub(crate) fn open_sticker_maker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picked) = self.sticker_picked.take() else {
            return;
        };
        if self.open_key() != Some(&picked.key) {
            return;
        }
        let (width, height) = (picked.width.max(1), picked.height.max(1));
        let crop = StickerCrop::centered(width, height);
        let hint = translated(self.locale, "Emojis that describe it, like 😂 or ❤️");
        let emojis = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let largest = width.min(height);
        let side = cx.new(|_| {
            SliderState::new()
                .min(smallest_side(width, height) as f32)
                .max(largest as f32)
                .step(1.)
                .default_value(crop.side as f32)
        });
        let subscription = cx.subscribe(&side, |this, _, event: &SliderEvent, cx| {
            let SliderEvent::Change(value) = event else {
                return;
            };
            if let Some(maker) = &mut this.sticker_maker {
                let draft = &mut maker.draft;
                draft.crop =
                    draft
                        .crop
                        .resized(value.start().round() as u32, draft.width, draft.height);
                cx.notify();
            }
        });
        self.close_picker(cx);
        self.sticker_maker = Some(StickerMaker {
            key: picked.key,
            draft: StickerDraft {
                source: picked.path,
                preview: picked.preview,
                width,
                height,
                transparent: picked.transparent,
                crop,
                keep_transparent: picked.transparent,
                emojis: String::new(),
            },
            emojis,
            side,
            drag: None,
            area: Rc::new(Cell::new(Bounds::default())),
            _subscription: subscription,
        });
        self.overlay = Some(Overlay::StickerMaker);
        cx.notify();
    }

    /// Hands the sticker to the worker: sent to the chat it was made in, or
    /// added to the favourites.
    fn make_sticker(&mut self, send: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(maker) = self.sticker_maker.take() else {
            return;
        };
        let key = maker.key.clone();
        let emojis =
            chirpy_core::sticker_meta::clean_emojis(maker.emojis.read(cx).value().as_ref());
        let (sender, quoting) = match self.thread.as_mut().filter(|thread| thread.key == key) {
            Some(thread) if send => (
                thread.sender.clone(),
                thread.reply.take().map(|reply| reply.id.into()),
            ),
            _ => (key.account.clone(), None),
        };
        let command = Command::MakeSticker {
            source: maker.draft.source,
            crop: maker.draft.crop,
            transparent: maker.draft.transparent && maker.draft.keep_transparent,
            emojis,
            chat: send.then(|| key.chat.clone()),
            quoting,
        };
        if !self.manager.send_from(&sender, &key, command) {
            log::warn!("a sticker was not made: its number is gone or cannot answer this chat");
        }
        self.overlay = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The dialog.
    pub(crate) fn sticker_maker_panel(
        &self,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(maker) = &self.sticker_maker else {
            return div().into_any_element();
        };
        let locale = self.locale;
        let draft = &maker.draft;
        let zoom = maker.zoom();
        let (view_width, view_height) = (draft.width as f32 * zoom, draft.height as f32 * zoom);
        let crop = draft.crop;
        let (left, top, side) = (
            crop.x as f32 * zoom,
            crop.y as f32 * zoom,
            crop.side as f32 * zoom,
        );
        // Dim what the sticker leaves out.
        let dim = hsla(0., 0., 0., 0.55);
        let shade = move |x: f32, y: f32, w: f32, h: f32| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w.max(0.)))
                .h(px(h.max(0.)))
                .bg(dim)
        };
        let recorded = maker.area.clone();
        let origin = move |position: Point<Pixels>, zoom: f32| {
            let bounds = recorded.get();
            Point::new(
                crate::scale::points(position.x - bounds.origin.x) / zoom,
                crate::scale::points(position.y - bounds.origin.y) / zoom,
            )
        };
        let down_origin = origin.clone();
        let area = maker.area.clone();
        let picture = div()
            .id("sticker-maker-area")
            .relative()
            .w(px(view_width))
            .h(px(view_height))
            .flex_shrink_0()
            .cursor_grab()
            .child(
                // A video is drawn by its still.
                img(draft
                    .preview
                    .clone()
                    .unwrap_or_else(|| draft.source.clone()))
                .w(px(view_width))
                .h(px(view_height)),
            )
            .child(
                canvas(move |bounds, _, _| area.set(bounds), |_, (), _, _| ())
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .child(shade(0., 0., view_width, top))
            .child(shade(0., top + side, view_width, view_height - top - side))
            .child(shade(0., top, left, side))
            .child(shade(left + side, top, view_width - left - side, side))
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(side))
                    .h(px(side))
                    .border_2()
                    .border_color(gpui::white()),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if let Some(maker) = &mut this.sticker_maker {
                        maker.drag = Some(down_origin(event.position, maker.zoom()));
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let Some(maker) = &mut this.sticker_maker else {
                    return;
                };
                let Some(last) = maker.drag else {
                    return;
                };
                if !event.dragging() {
                    maker.drag = None;
                    return;
                }
                let at = origin(event.position, maker.zoom());
                let (dx, dy) = ((at.x - last.x).round(), (at.y - last.y).round());
                if dx == 0. && dy == 0. {
                    return;
                }
                let draft = &mut maker.draft;
                draft.crop = draft
                    .crop
                    .moved(dx as i64, dy as i64, draft.width, draft.height);
                maker.drag = Some(Point::new(last.x + dx, last.y + dy));
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if let Some(maker) = &mut this.sticker_maker {
                        maker.drag = None;
                    }
                    cx.notify();
                }),
            );
        let label = |text: &'static str| {
            div()
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .child(translated(locale, text))
        };
        let can_send = self.open_key() == Some(&maker.key);
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(locale, "Make a sticker")),
            )
            .child(
                div()
                    .h(px(ROOM.1))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .bg(tokens.muted)
                    .child(picture),
            )
            .child(
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(label("Size"))
                    .child(div().flex_1().child(Slider::new(&maker.side))),
            )
            .when(draft.transparent, |column| {
                column.child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .child(
                            Switch::new("sticker-keep-transparent")
                                .checked(draft.keep_transparent)
                                .on_click(cx.listener(|this, on: &bool, _, cx| {
                                    if let Some(maker) = &mut this.sticker_maker {
                                        maker.draft.keep_transparent = *on;
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(translated(locale, "Keep the transparent background")),
                )
            })
            .child(Input::new(&maker.emojis))
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "sticker-maker-cancel",
                            translated(locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| {
                                this.dismiss(&crate::shell::Dismiss, window, cx)
                            },
                        )),
                    )
                    .child(
                        button(
                            "sticker-maker-save",
                            translated(locale, "Add to favorites"),
                            if can_send { Look::Plain } else { Look::Primary },
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.make_sticker(false, window, cx),
                        )),
                    )
                    .when(can_send, |row| {
                        row.child(
                            button(
                                "sticker-maker-send",
                                translated(locale, "Send"),
                                Look::Primary,
                                tokens,
                            )
                            .on_click(cx.listener(
                                |this, _: &ClickEvent, window, cx| {
                                    this.make_sticker(true, window, cx)
                                },
                            )),
                        )
                    }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tall_picture_fits_the_room_by_its_height() {
        assert_eq!(zoom_of(320, 640), 0.5);
        assert_eq!(zoom_of(960, 320), 0.5);
    }

    #[test]
    fn the_square_can_shrink_to_an_eighth_of_the_shorter_side() {
        assert_eq!(smallest_side(1600, 800), 100);
        assert_eq!(smallest_side(4, 4), 1);
    }
}
