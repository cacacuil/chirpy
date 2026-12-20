//! Cropping and turning a staged picture before it is sent. The picture is
//! shown at a size that fits the dialog with the kept region marked; its
//! edges and corners resize the region, the inside moves it, and turning
//! carries it round (`chirpy_core::model::PictureEdit`). The worker writes
//! the result (`Command::ApplyPictureEdit`) and the staged picture is
//! replaced by the file it answers with.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, RenderImage,
    StatefulInteractiveElement as _, Styled, canvas, div, hsla, img, px,
};
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{
    AccountId, AttachmentId, CropEdge, PictureCrop, PictureEdit, PictureSource,
};
use chirpy_core::store::ChatKey;

use crate::shell::{Overlay, Shell};
use crate::theme::Tokens;
use crate::widgets::{Look, button, translated};

/// The room the picture is fitted into.
const ROOM: (f32, f32) = (480., 340.);
/// The longest side of the copy kept for the screen; crops are still made
/// from the original.
const SHOWN_SIDE: u32 = 960;
/// How close to an edge, in screen points, a press grabs it.
const GRAB: f32 = 10.;

/// Which staged picture is being edited.
#[derive(Clone)]
pub(crate) enum Staged {
    /// A file in the composer's list.
    Path(PathBuf),
    /// A pasted picture, found again by its pixels.
    Picture(Arc<Vec<u8>>),
}

/// The picture being cropped.
pub(crate) struct PictureEditor {
    key: ChatKey,
    staged: Staged,
    edit: PictureEdit,
    /// The picture at screen size, before any turn.
    small: image::RgbaImage,
    /// `small` turned the way the crop is measured.
    shown: Arc<RenderImage>,
    drag: Option<(CropEdge, Point<f32>)>,
    area: Rc<Cell<Bounds<Pixels>>>,
}

impl PictureEditor {
    fn new(
        key: ChatKey,
        staged: Staged,
        source: PictureSource,
        picture: image::RgbaImage,
    ) -> Option<Self> {
        let (width, height) = picture.dimensions();
        let longest = width.max(height);
        let small = if longest > SHOWN_SIDE {
            let by = SHOWN_SIDE as f32 / longest as f32;
            image::imageops::resize(
                &picture,
                ((width as f32 * by) as u32).max(1),
                ((height as f32 * by) as u32).max(1),
                image::imageops::FilterType::Triangle,
            )
        } else {
            picture
        };
        let edit = PictureEdit::new(0, source, width, height);
        let shown = shown_of(&small, 0)?;
        Some(Self {
            key,
            staged,
            edit,
            small,
            shown,
            drag: None,
            area: Rc::new(Cell::new(Bounds::default())),
        })
    }

    /// Screen points per source pixel.
    fn zoom(&self) -> f32 {
        let (width, height) = self.edit.displayed_size();
        (ROOM.0 / width as f32).min(ROOM.1 / height as f32)
    }

    fn turn(&mut self, clockwise: bool) {
        self.edit = self.edit.clone().turned(clockwise);
        self.rebuild();
    }

    fn reset(&mut self) {
        self.edit = self.edit.clone().reset();
        self.rebuild();
    }

    fn rebuild(&mut self) {
        if let Some(shown) = shown_of(&self.small, self.edit.turns) {
            self.shown = shown;
        }
    }

    /// The part of the region a press at `at`, in source pixels, grabs.
    fn grab(&self, at: Point<f32>) -> Option<CropEdge> {
        edge_at(self.edit.crop, at, GRAB / self.zoom())
    }
}

/// `small` turned by `turns` quarter turns clockwise, as a picture to draw.
fn shown_of(small: &image::RgbaImage, turns: u8) -> Option<Arc<RenderImage>> {
    let turned = match turns % 4 {
        1 => image::imageops::rotate90(small),
        2 => image::imageops::rotate180(small),
        3 => image::imageops::rotate270(small),
        _ => small.clone(),
    };
    crate::compose::Pasted::new(turned).map(|pasted| pasted.preview())
}

/// The edge or corner of `crop` within `tolerance` of `at`, the inside when
/// it is not near one, and nothing outside the region.
pub(crate) fn edge_at(crop: PictureCrop, at: Point<f32>, tolerance: f32) -> Option<CropEdge> {
    let (left, top) = (crop.x as f32, crop.y as f32);
    let (right, bottom) = (left + crop.width as f32, top + crop.height as f32);
    if at.x < left - tolerance
        || at.x > right + tolerance
        || at.y < top - tolerance
        || at.y > bottom + tolerance
    {
        return None;
    }
    // A region too small to have an inside leaves the edges less room.
    let tolerance = tolerance
        .min(crop.width as f32 / 3.)
        .min(crop.height as f32 / 3.);
    let near = |a: f32, b: f32| (a - b).abs() <= tolerance;
    let (is_left, is_right) = (near(at.x, left), near(at.x, right));
    let (is_top, is_bottom) = (near(at.y, top), near(at.y, bottom));
    Some(match (is_left, is_right, is_top, is_bottom) {
        (true, _, true, _) => CropEdge::TopLeft,
        (_, true, true, _) => CropEdge::TopRight,
        (true, _, _, true) => CropEdge::BottomLeft,
        (_, true, _, true) => CropEdge::BottomRight,
        (true, ..) => CropEdge::Left,
        (_, true, ..) => CropEdge::Right,
        (_, _, true, _) => CropEdge::Top,
        (_, _, _, true) => CropEdge::Bottom,
        _ => CropEdge::Inside,
    })
}

/// Whether the file can be shown as a picture.
pub(crate) fn is_picture_file(path: &Path) -> bool {
    image::ImageFormat::from_path(path).is_ok_and(|format| format.can_read())
}

impl Shell {
    /// Opens the editor on a staged file: its pixels are read first.
    pub(crate) fn edit_staged_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(key) = self.open_key().cloned() else {
            return;
        };
        let read = path.clone();
        let decoded = cx
            .background_executor()
            .spawn(async move { image::open(&read).ok().map(|picture| picture.to_rgba8()) });
        cx.spawn(async move |this, cx| {
            let picture = decoded.await;
            this.update(cx, |this, cx| {
                // The person may have gone to another chat meanwhile.
                if this.open_key() != Some(&key) {
                    return;
                }
                let editor = picture.and_then(|picture| {
                    PictureEditor::new(
                        key,
                        Staged::Path(path.clone()),
                        PictureSource::File(path),
                        picture,
                    )
                });
                match editor {
                    Some(editor) => this.show_picture_editor(editor, cx),
                    None => {
                        let failure = translated(this.locale, "That picture could not be read.");
                        this.toast(failure, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Opens the editor on a pasted picture.
    pub(crate) fn edit_pasted_picture(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(key) = self.open_key().cloned() else {
            return;
        };
        let Some(pasted) = self
            .thread
            .as_ref()
            .and_then(|thread| thread.attached.pictures.get(index))
            .cloned()
        else {
            return;
        };
        let editor =
            image::RgbaImage::from_raw(pasted.width, pasted.height, (*pasted.rgba).clone())
                .and_then(|picture| {
                    PictureEditor::new(
                        key,
                        Staged::Picture(pasted.rgba.clone()),
                        PictureSource::Pasted(pasted.rgba.clone()),
                        picture,
                    )
                });
        if let Some(editor) = editor {
            self.show_picture_editor(editor, cx);
        }
    }

    fn show_picture_editor(&mut self, editor: PictureEditor, cx: &mut Context<Self>) {
        self.picture_editor = Some(editor);
        self.overlay = Some(Overlay::Crop);
        cx.notify();
    }

    /// Sends the kept region to the worker; the staged picture is replaced
    /// when the file comes back.
    fn apply_crop(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.picture_editor.take() else {
            return;
        };
        self.overlay = None;
        self.next_attachment += 1;
        let target: AttachmentId = self.next_attachment;
        let PictureEditor {
            key, staged, edit, ..
        } = editor;
        self.manager.send_in_chat(
            &key,
            Command::ApplyPictureEdit {
                target,
                source: edit.source,
                width: edit.width,
                height: edit.height,
                crop: edit.crop,
                turns: edit.turns,
            },
        );
        self.cropping.insert(target, (key, staged));
        cx.notify();
    }

    /// Takes the worker's answer: the edited file takes the staged
    /// picture's place, as long as it is still staged.
    pub(crate) fn follow_crops(&mut self, _: &AccountId, event: &Event, cx: &mut Context<Self>) {
        let Event::PictureEdited { target, result } = event else {
            return;
        };
        let Some((key, staged)) = self.cropping.remove(target) else {
            return;
        };
        let path = match result {
            Ok(path) => path.clone(),
            Err(error) => {
                self.toast(gpui::SharedString::from(error.clone()), cx);
                return;
            }
        };
        let Some(thread) = self.thread.as_mut().filter(|thread| thread.key == key) else {
            return;
        };
        let attached = &mut thread.attached;
        match staged {
            Staged::Path(old) => {
                if let Some(slot) = attached.paths.iter_mut().find(|one| **one == old) {
                    *slot = path;
                }
            }
            Staged::Picture(rgba) => {
                if let Some(at) = attached
                    .pictures
                    .iter()
                    .position(|one| Arc::ptr_eq(&one.rgba, &rgba))
                {
                    attached.pictures.remove(at);
                    attached.add([path]);
                }
            }
        }
        cx.notify();
    }

    /// The editor dialog.
    pub(crate) fn crop_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(editor) = &self.picture_editor else {
            return div().into_any_element();
        };
        let zoom = editor.zoom();
        let (width, height) = editor.edit.displayed_size();
        let (view_width, view_height) = (width as f32 * zoom, height as f32 * zoom);
        let crop = editor.edit.crop;
        let (left, top) = (crop.x as f32 * zoom, crop.y as f32 * zoom);
        let (kept_width, kept_height) = (crop.width as f32 * zoom, crop.height as f32 * zoom);
        let dim = hsla(0., 0., 0., 0.55);
        let shade = move |x: f32, y: f32, w: f32, h: f32| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w))
                .h(px(h))
                .bg(dim)
        };
        let area = editor.area.clone();
        let recorded = editor.area.clone();
        let origin = move |position: Point<Pixels>| {
            let bounds = recorded.get();
            Point::new(
                f32::from(position.x - bounds.origin.x),
                f32::from(position.y - bounds.origin.y),
            )
        };
        let (down_origin, move_origin) = (origin.clone(), origin);
        let picture = div()
            .id("crop-area")
            .relative()
            .w(px(view_width))
            .h(px(view_height))
            .flex_shrink_0()
            .cursor_crosshair()
            .child(
                img(editor.shown.clone())
                    .w(px(view_width))
                    .h(px(view_height)),
            )
            .child(
                canvas(
                    {
                        let area = area.clone();
                        move |bounds, _, _| area.set(bounds)
                    },
                    |_, (), _, _| (),
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(shade(0., 0., view_width, top))
            .child(shade(
                0.,
                top + kept_height,
                view_width,
                view_height - top - kept_height,
            ))
            .child(shade(0., top, left, kept_height))
            .child(shade(
                left + kept_width,
                top,
                view_width - left - kept_width,
                kept_height,
            ))
            .child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(kept_width))
                    .h(px(kept_height))
                    .border_2()
                    .border_color(gpui::white()),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let Some(editor) = &mut this.picture_editor else {
                        return;
                    };
                    let zoom = editor.zoom();
                    let at = down_origin(event.position);
                    let at = Point::new(at.x / zoom, at.y / zoom);
                    editor.drag = editor.grab(at).map(|edge| (edge, at));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let Some(editor) = &mut this.picture_editor else {
                    return;
                };
                let Some((edge, last)) = editor.drag else {
                    return;
                };
                if !event.dragging() {
                    editor.drag = None;
                    return;
                }
                let zoom = editor.zoom();
                let at = move_origin(event.position);
                let at = Point::new(at.x / zoom, at.y / zoom);
                let (dx, dy) = ((at.x - last.x).round(), (at.y - last.y).round());
                if dx == 0. && dy == 0. {
                    return;
                }
                let (width, height) = editor.edit.displayed_size();
                editor.edit.crop = editor
                    .edit
                    .crop
                    .drag(edge, dx as i64, dy as i64, width, height);
                editor.drag = Some((edge, Point::new(last.x + dx, last.y + dy)));
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    if let Some(editor) = &mut this.picture_editor {
                        editor.drag = None;
                    }
                    cx.notify();
                }),
            );
        let tool = |id: &'static str, label: &'static str| {
            button(id, translated(self.locale, label), Look::Plain, tokens)
        };
        v_flex()
            .gap(px(12.))
            .items_center()
            .child(div().h(px(ROOM.1)).flex().items_center().child(picture))
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(tool("crop-left", "Turn left").on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            if let Some(editor) = &mut this.picture_editor {
                                editor.turn(false);
                            }
                            cx.notify();
                        },
                    )))
                    .child(tool("crop-right", "Turn right").on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            if let Some(editor) = &mut this.picture_editor {
                                editor.turn(true);
                            }
                            cx.notify();
                        },
                    )))
                    .child(tool("crop-reset", "Reset").on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            if let Some(editor) = &mut this.picture_editor {
                                editor.reset();
                            }
                            cx.notify();
                        },
                    )))
                    .child(div().flex_1())
                    .child(tool("crop-cancel", "Cancel").on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.dismiss(&crate::shell::Dismiss, window, cx)
                        },
                    )))
                    .child(
                        button(
                            "crop-keep",
                            translated(self.locale, "Keep this crop"),
                            Look::Primary,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.apply_crop(cx))),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32) -> Point<f32> {
        Point::new(x, y)
    }

    #[test]
    fn a_press_grabs_the_part_of_the_region_it_is_on() {
        let crop = PictureCrop {
            x: 100,
            y: 100,
            width: 200,
            height: 100,
        };
        assert_eq!(edge_at(crop, at(200., 150.), 8.), Some(CropEdge::Inside));
        assert_eq!(edge_at(crop, at(100., 150.), 8.), Some(CropEdge::Left));
        assert_eq!(edge_at(crop, at(300., 150.), 8.), Some(CropEdge::Right));
        assert_eq!(edge_at(crop, at(200., 100.), 8.), Some(CropEdge::Top));
        assert_eq!(edge_at(crop, at(200., 200.), 8.), Some(CropEdge::Bottom));
        assert_eq!(edge_at(crop, at(102., 103.), 8.), Some(CropEdge::TopLeft));
        assert_eq!(
            edge_at(crop, at(298., 198.), 8.),
            Some(CropEdge::BottomRight)
        );
        assert_eq!(edge_at(crop, at(20., 20.), 8.), None);
        assert_eq!(edge_at(crop, at(200., 260.), 8.), None);
    }

    #[test]
    fn a_picture_turns_with_its_region() {
        let editor = PictureEdit::new(0, PictureSource::File("a.png".into()), 400, 200);
        let turned = editor.turned(true);
        assert_eq!(turned.displayed_size(), (200, 400));
        assert_eq!(turned.crop, PictureCrop::full(200, 400));
        assert_eq!(turned.turned(false).turns, 0);
    }
}
