//! Editing a staged picture before it is sent: cropping and turning it, and
//! drawing (in three thicknesses), writing (plain or on a box) or putting
//! emoji and stickers from the collection on it. The picture is shown at a size
//! that fits the dialog with the kept region marked; with the crop tool its
//! edges and corners resize the region and the inside moves it, with the pen
//! a drag draws, and text, emoji and stickers are dragged where they go. Turning carries
//! the region and the marks round (`chirpy_core::model::PictureEdit`). The
//! worker writes the result (`Command::ApplyPictureEdit`) and the staged
//! picture is replaced by the file it answers with.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext as _, Bounds, ClickEvent, Context, Entity, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels, Point, RenderImage,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Subscription, Window, canvas, div,
    hsla, img,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{
    AccountId, AttachmentId, CropEdge, MarkColor, PictureCrop, PictureEdit, PictureMark,
    PictureOrigin, PictureSource, contrast,
};
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::Tokens;
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// The least room the picture is fitted into, in points.
const ROOM: (f32, f32) = (480., 340.);
/// The most room it takes on a large window: past this the copy kept for
/// the screen (`SHOWN_SIDE`) would be stretched.
const ROOM_MOST: (f32, f32) = (960., 720.);
/// What the dialog takes around the picture: its padding across, and its
/// tools, options, buttons and gaps down, with the window's margin.
const AROUND: (f32, f32) = (40., 260.);

/// The room the picture gets in a window of `viewport`, in points.
pub(crate) fn room(viewport: gpui::Size<Pixels>) -> (f32, f32) {
    let width = crate::scale::points(viewport.width) - 96. - AROUND.0;
    let height = crate::scale::points(viewport.height) - 96. - AROUND.1;
    (
        width.clamp(ROOM.0, ROOM_MOST.0),
        height.clamp(ROOM.1, ROOM_MOST.1),
    )
}

/// The editor dialog's width in a window of `viewport`.
pub(crate) fn dialog_width(viewport: gpui::Size<Pixels>) -> Pixels {
    px(room(viewport).0 + AROUND.0)
}
/// The longest side of the copy kept for the screen; crops are still made
/// from the original.
const SHOWN_SIDE: u32 = 960;
/// How close to an edge, in screen points, a press grabs it.
const GRAB: f32 = 10.;
/// The colours to draw and write in: white, black, red, yellow, green, blue
/// and purple.
const COLORS: [MarkColor; 7] = [
    [255, 255, 255],
    [0, 0, 0],
    [234, 67, 53],
    [251, 188, 4],
    [52, 168, 83],
    [66, 133, 244],
    [156, 39, 176],
];
/// How thick a line is drawn, against the picture's own pen.
const THICKNESS: [f32; 3] = [0.5, 1., 2.];
/// The most stickers the sticker tool offers.
const STICKER_SHELF: usize = 60;
/// The emoji offered to put on a picture.
const EMOJI: [&str; 16] = [
    "😀", "😂", "😍", "🥰", "😎", "🤔", "😢", "😡", "👍", "👎", "🙏", "👏", "🔥", "❤️", "🎉", "✨",
];

/// What a press on the picture does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    /// Moves and resizes the kept region.
    Crop,
    /// Draws a line.
    Draw,
    /// Writes text; text and emoji can be dragged.
    Text,
    /// Puts emoji on; text and emoji can be dragged.
    Emoji,
    /// Puts stickers from the collection on; they can be dragged too.
    Sticker,
}

/// What a drag on the picture is doing.
#[derive(Clone, Copy)]
enum Drag {
    /// Resizing or moving the region by one of its parts.
    Region(CropEdge, Point<f32>),
    /// Drawing the line that is the last mark.
    Line,
    /// Moving the text, emoji or sticker at this index.
    Mark(usize, Point<f32>),
}

/// Which staged picture is being edited.
#[derive(Clone)]
pub(crate) enum Staged {
    /// A file in the composer's list.
    Path(PathBuf),
    /// A pasted picture, found again by its pixels.
    Picture(Arc<Vec<u8>>),
}

/// A crop on its way to the worker: what replaces the staged picture when
/// the file lands, and what a second edit of it starts from.
pub(crate) struct Cropping {
    pub(crate) key: ChatKey,
    staged: Staged,
    origin: PictureOrigin,
    thumbnail: Option<image::RgbaImage>,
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
    drag: Option<Drag>,
    tool: Tool,
    color: MarkColor,
    /// Which of `THICKNESS` the pen draws with.
    thickness: usize,
    /// Whether text is written on a box of its colour.
    boxed: bool,
    /// The number's stickers, asked for the first time the sticker tool is
    /// chosen.
    stickers: Option<Vec<PathBuf>>,
    /// The text field, made the first time the text tool is chosen.
    text: Option<(Entity<InputState>, Subscription)>,
    area: Rc<Cell<Bounds<Pixels>>>,
    /// The room the picture has, from the window's size at the last frame.
    room: Cell<(f32, f32)>,
    /// Takes the arrow keys while the dialog is up.
    focus: FocusHandle,
    focused: Cell<bool>,
}

impl PictureEditor {
    fn new(
        key: ChatKey,
        staged: Staged,
        source: PictureSource,
        picture: image::RgbaImage,
        start: Option<(PictureCrop, u8, Vec<PictureMark>)>,
        focus: FocusHandle,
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
        let mut edit = PictureEdit::new(0, source, width, height);
        if let Some((crop, turns, marks)) = start {
            edit.crop = crop;
            edit.turns = turns;
            edit.marks = marks;
        }
        let shown = shown_of(&small, edit.turns)?;
        Some(Self {
            key,
            staged,
            edit,
            small,
            shown,
            drag: None,
            tool: Tool::Crop,
            color: COLORS[2],
            thickness: 1,
            boxed: false,
            stickers: None,
            text: None,
            area: Rc::new(Cell::new(Bounds::default())),
            room: Cell::new(ROOM),
            focus,
            focused: Cell::new(false),
        })
    }

    /// Screen points per source pixel.
    fn zoom(&self) -> f32 {
        let (width, height) = self.edit.displayed_size();
        let (room_width, room_height) = self.room.get();
        (room_width / width as f32).min(room_height / height as f32)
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

    /// The topmost text, emoji or sticker under `at`, in source pixels.
    fn mark_at(&self, at: Point<f32>) -> Option<usize> {
        self.edit.marks.iter().rposition(|mark| {
            mark.reach().is_some_and(|(left, top, right, bottom)| {
                (left..=right).contains(&at.x) && (top..=bottom).contains(&at.y)
            })
        })
    }

    /// The middle of the kept region, where new text and stickers go.
    fn middle(&self) -> (f32, f32) {
        let crop = self.edit.crop;
        (
            crop.x as f32 + crop.width as f32 / 2.,
            crop.y as f32 + crop.height as f32 / 2.,
        )
    }

    /// Puts text or an emoji in the middle of the kept region.
    fn place(&mut self, text: String, size: f32, boxed: bool) {
        let at = self.middle();
        self.edit.marks.push(PictureMark::Text {
            text,
            color: self.color,
            size,
            at,
            boxed,
        });
    }

    /// Puts a sticker in the middle of the kept region, a third of the
    /// picture's shorter side across.
    fn place_sticker(&mut self, path: PathBuf) {
        let at = self.middle();
        let side = self.short_side() / 3.;
        self.edit
            .marks
            .push(PictureMark::Sticker { path, side, at });
    }

    /// The shorter side of the picture as shown, which sizes what is put on.
    fn short_side(&self) -> f32 {
        let (width, height) = self.edit.displayed_size();
        width.min(height) as f32
    }
}

/// How thick a drawn line is: about a hundredth of the picture.
fn line_width(width: u32, height: u32) -> f32 {
    (width.max(height) as f32 / 120.).max(2.)
}

fn color_of([red, green, blue]: MarkColor) -> gpui::Hsla {
    gpui::rgb(u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue)).into()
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

/// The pixels of a pasted original, for a second edit.
fn start_pixels(rgba: &Arc<Vec<u8>>, size: Option<(u32, u32)>) -> Option<image::RgbaImage> {
    let (width, height) = size?;
    image::RgbaImage::from_raw(width, height, (**rgba).clone())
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

/// How far an arrow key moves the region: a hundredth of the longer side.
fn step_of(width: u32, height: u32) -> i64 {
    i64::from((width.max(height) / 100).max(1))
}

/// The region after an arrow key: the keys move it, with Shift they resize
/// it from its bottom right corner.
pub(crate) fn nudged(
    crop: PictureCrop,
    key: &str,
    resize: bool,
    (width, height): (u32, u32),
) -> Option<PictureCrop> {
    let step = step_of(width, height);
    let (dx, dy) = match key {
        "left" => (-step, 0),
        "right" => (step, 0),
        "up" => (0, -step),
        "down" => (0, step),
        _ => return None,
    };
    let edge = if resize {
        CropEdge::BottomRight
    } else {
        CropEdge::Inside
    };
    Some(crop.drag(edge, dx, dy, width, height))
}

/// A small picture of the kept region, made from the screen-size copy.
fn thumbnail_of(small: &image::RgbaImage, edit: &PictureEdit) -> Option<image::RgbaImage> {
    let turned = match edit.turns % 4 {
        1 => image::imageops::rotate90(small),
        2 => image::imageops::rotate180(small),
        3 => image::imageops::rotate270(small),
        _ => small.clone(),
    };
    let (width, _) = edit.displayed_size();
    let by = turned.width() as f32 / width as f32;
    let crop = edit.crop;
    let x = ((crop.x as f32 * by) as u32).min(turned.width().saturating_sub(1));
    let y = ((crop.y as f32 * by) as u32).min(turned.height().saturating_sub(1));
    let w = ((crop.width as f32 * by).round() as u32)
        .max(1)
        .min(turned.width() - x);
    let h = ((crop.height as f32 * by).round() as u32)
        .max(1)
        .min(turned.height() - y);
    let kept = image::imageops::crop_imm(&turned, x, y, w, h).to_image();
    let side = THUMBNAIL_SIDE as f32 / kept.width().max(kept.height()) as f32;
    Some(if side < 1. {
        image::imageops::resize(
            &kept,
            ((kept.width() as f32 * side) as u32).max(1),
            ((kept.height() as f32 * side) as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        kept
    })
}

/// The longest side of a cropped file's thumbnail in the strip.
const THUMBNAIL_SIDE: u32 = 128;

impl Shell {
    /// Opens the editor on a staged file: its pixels are read first. A file
    /// this editor made opens on the picture it was made from, with the crop
    /// it had, so cropping again does not stack another lossy pass.
    pub(crate) fn edit_staged_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(key) = self.open_key().cloned() else {
            return;
        };
        let origin = self
            .thread
            .as_ref()
            .and_then(|thread| thread.attached.origins.get(&path))
            .cloned();
        let (source, start) = match origin {
            Some(origin) => (
                origin.source.clone(),
                Some((
                    origin.crop,
                    origin.turns,
                    origin.width,
                    origin.height,
                    origin.marks,
                )),
            ),
            None => (PictureSource::File(path.clone()), None),
        };
        let read = source.clone();
        let size = start
            .as_ref()
            .map(|(_, _, width, height, _)| (*width, *height));
        let decoded = cx.background_executor().spawn(async move {
            match read {
                PictureSource::File(file) => image::open(&file).ok().map(|p| p.to_rgba8()),
                PictureSource::Pasted(rgba) => start_pixels(&rgba, size),
            }
        });
        let focus = cx.focus_handle();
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
                        Staged::Path(path),
                        source,
                        picture,
                        start.map(|(crop, turns, _, _, marks)| (crop, turns, marks)),
                        focus,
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
        let focus = cx.focus_handle();
        let editor =
            image::RgbaImage::from_raw(pasted.width, pasted.height, (*pasted.rgba).clone())
                .and_then(|picture| {
                    PictureEditor::new(
                        key,
                        Staged::Picture(pasted.rgba.clone()),
                        PictureSource::Pasted(pasted.rgba.clone()),
                        picture,
                        None,
                        focus,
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
        // A marked picture's thumbnail is made from the file the worker
        // writes, which has the marks drawn in its fonts.
        let thumbnail = editor
            .edit
            .marks
            .is_empty()
            .then(|| thumbnail_of(&editor.small, &editor.edit))
            .flatten();
        let PictureEditor {
            key, staged, edit, ..
        } = editor;
        let origin = PictureOrigin {
            source: edit.source.clone(),
            width: edit.width,
            height: edit.height,
            crop: edit.crop,
            turns: edit.turns,
            marks: edit.marks.clone(),
        };
        self.manager.send_in_chat(
            &key,
            Command::ApplyPictureEdit {
                target,
                source: edit.source,
                width: edit.width,
                height: edit.height,
                crop: edit.crop,
                turns: edit.turns,
                marks: edit.marks,
            },
        );
        self.cropping.insert(
            target,
            Cropping {
                key,
                staged,
                origin,
                thumbnail,
            },
        );
        cx.notify();
    }

    /// Takes the worker's answer: the edited file takes the staged
    /// picture's place, as long as it is still staged.
    pub(crate) fn follow_crops(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        if let Event::Stickers {
            favorites,
            packs,
            recent,
            received,
            ..
        } = event
        {
            if let Some(editor) = self
                .picture_editor
                .as_mut()
                .filter(|editor| &editor.key.account == account)
            {
                editor.stickers = Some(sticker_shelf(
                    favorites
                        .iter()
                        .chain(recent)
                        .chain(packs.iter().flat_map(|pack| &pack.stickers))
                        .chain(received),
                ));
                cx.notify();
            }
            return;
        }
        let Event::PictureEdited { target, result } = event else {
            return;
        };
        let Some(Cropping {
            key,
            staged,
            origin,
            thumbnail,
        }) = self.cropping.remove(target)
        else {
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
                    *slot = path.clone();
                    attached.forget_edit(&old);
                } else {
                    return;
                }
            }
            Staged::Picture(rgba) => {
                let Some(at) = attached
                    .pictures
                    .iter()
                    .position(|one| Arc::ptr_eq(&one.rgba, &rgba))
                else {
                    return;
                };
                attached.pictures.remove(at);
                attached.add([path.clone()]);
            }
        }
        let marked = !origin.marks.is_empty();
        attached.origins.insert(path.clone(), origin);
        if let Some(thumbnail) = thumbnail.and_then(crate::compose::Pasted::new) {
            attached.thumbnails.insert(path, thumbnail);
        } else if marked {
            self.thumbnail_from_file(key, path, cx);
        }
        cx.notify();
    }

    /// Makes a staged file's thumbnail from the file itself, off the
    /// interface thread.
    fn thumbnail_from_file(&mut self, key: ChatKey, path: PathBuf, cx: &mut Context<Self>) {
        let read = path.clone();
        let made = cx.background_executor().spawn(async move {
            let picture = image::open(&read).ok()?.to_rgba8();
            let edit = PictureEdit::new(
                0,
                PictureSource::File(read),
                picture.width(),
                picture.height(),
            );
            thumbnail_of(&picture, &edit)
        });
        cx.spawn(async move |this, cx| {
            let Some(thumbnail) = made.await else {
                return;
            };
            this.update(cx, |this, cx| {
                let Some(thread) = this.thread.as_mut().filter(|thread| thread.key == key) else {
                    return;
                };
                if !thread.attached.paths.contains(&path) {
                    return;
                }
                if let Some(thumbnail) = crate::compose::Pasted::new(thumbnail) {
                    thread.attached.thumbnails.insert(path, thumbnail);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Moves or resizes the region with an arrow key, as a drag would.
    fn nudge_crop(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(editor) = self
            .picture_editor
            .as_mut()
            .filter(|editor| editor.tool == Tool::Crop)
        else {
            return;
        };
        let size = editor.edit.displayed_size();
        if let Some(crop) = nudged(
            editor.edit.crop,
            &event.keystroke.key,
            event.keystroke.modifiers.shift,
            size,
        ) {
            editor.edit.crop = crop;
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// The editor dialog.
    pub(crate) fn crop_panel(
        &self,
        tokens: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(editor) = &self.picture_editor else {
            return div().into_any_element();
        };
        if !editor.focused.replace(true) {
            window.focus(&editor.focus, cx);
        }
        editor.room.set(room(window.viewport_size()));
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
                crate::scale::points(position.x - bounds.origin.x),
                crate::scale::points(position.y - bounds.origin.y),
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
            .child(marks_layer(&editor.edit.marks, zoom))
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
                    editor.drag = match editor.tool {
                        Tool::Crop => editor.grab(at).map(|edge| Drag::Region(edge, at)),
                        Tool::Draw => {
                            let (width, height) = editor.edit.displayed_size();
                            editor.edit.marks.push(PictureMark::Stroke {
                                color: editor.color,
                                width: line_width(width, height) * THICKNESS[editor.thickness],
                                points: vec![(at.x, at.y)],
                            });
                            Some(Drag::Line)
                        }
                        Tool::Text | Tool::Emoji | Tool::Sticker => {
                            editor.mark_at(at).map(|index| Drag::Mark(index, at))
                        }
                    };
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let Some(editor) = &mut this.picture_editor else {
                    return;
                };
                let Some(drag) = editor.drag else {
                    return;
                };
                if !event.dragging() {
                    editor.drag = None;
                    return;
                }
                let zoom = editor.zoom();
                let at = move_origin(event.position);
                let at = Point::new(at.x / zoom, at.y / zoom);
                match drag {
                    Drag::Region(edge, last) => {
                        let (dx, dy) = ((at.x - last.x).round(), (at.y - last.y).round());
                        if dx == 0. && dy == 0. {
                            return;
                        }
                        let (width, height) = editor.edit.displayed_size();
                        editor.edit.crop = editor
                            .edit
                            .crop
                            .drag(edge, dx as i64, dy as i64, width, height);
                        editor.drag =
                            Some(Drag::Region(edge, Point::new(last.x + dx, last.y + dy)));
                    }
                    Drag::Line => {
                        let (width, height) = editor.edit.displayed_size();
                        let at = (at.x.clamp(0., width as f32), at.y.clamp(0., height as f32));
                        let Some(PictureMark::Stroke { points, .. }) = editor.edit.marks.last_mut()
                        else {
                            return;
                        };
                        // A point a screen point from the last adds nothing.
                        let far = points.last().is_none_or(|(x, y)| {
                            (x - at.0).abs().max((y - at.1).abs()) * zoom >= 1.
                        });
                        if !far {
                            return;
                        }
                        points.push(at);
                    }
                    Drag::Mark(index, last) => {
                        let Some(mark) = editor.edit.marks.get_mut(index) else {
                            return;
                        };
                        *mark = mark.clone().moved(at.x - last.x, at.y - last.y);
                        editor.drag = Some(Drag::Mark(index, at));
                    }
                }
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
        // Each tool shows its name under its icon; the tooltip may say more.
        let picker = |id: &'static str,
                      icon: IconName,
                      (name, about): (gpui::SharedString, gpui::SharedString),
                      which: Tool| {
            let chosen = editor.tool == which;
            let color = if chosen {
                tokens.foreground
            } else {
                tokens.muted_foreground
            };
            v_flex()
                .id(id)
                .reachable(tokens)
                .labelled(about)
                .items_center()
                .gap(px(2.))
                .min_w(px(56.))
                .px(px(6.))
                .py(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .when(chosen, |it| it.bg(tokens.selected))
                .hover(|it| it.bg(tokens.muted))
                .child(icon_of(icon, color))
                .child(div().text_size(px(11.)).text_color(color).child(name))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.choose_picture_tool(which, window, cx)
                }))
        };
        let draw = translated(self.locale, "Draw");
        let text = translated(self.locale, "Text");
        let emoji = translated(self.locale, "Emoji");
        let stickers = translated(self.locale, "Stickers");
        let undo = div()
            .id("picture-undo")
            .reachable(tokens)
            .labelled(translated(self.locale, "Undo"))
            .p(px(6.))
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|it| it.bg(tokens.muted))
            .child(icon_of(
                IconName::Undo2,
                if editor.edit.marks.is_empty() {
                    tokens.border
                } else {
                    tokens.foreground
                },
            ))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if let Some(editor) = &mut this.picture_editor {
                    editor.edit.marks.pop();
                }
                cx.notify();
            }));
        let colors = h_flex().gap(px(6.)).children(COLORS.iter().map(|&color| {
            let chosen = editor.color == color;
            div()
                .id((
                    "picture-color",
                    u32::from_be_bytes([0, color[0], color[1], color[2]]),
                ))
                .size(px(20.))
                .rounded_full()
                .cursor_pointer()
                .bg(color_of(color))
                .border_2()
                // A grey ring, not the faint border colour: black on a dark
                // dialog and white on a light one would vanish without it.
                .border_color(if chosen {
                    tokens.primary
                } else {
                    tokens.muted_foreground.opacity(0.6)
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(editor) = &mut this.picture_editor {
                        editor.color = color;
                    }
                    cx.notify();
                }))
        }));
        let options = match editor.tool {
            Tool::Crop => h_flex()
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
                .into_any_element(),
            Tool::Draw => h_flex()
                .gap(px(16.))
                .child(
                    h_flex()
                        .gap(px(4.))
                        .children(THICKNESS.iter().enumerate().map(|(index, _)| {
                            let chosen = editor.thickness == index;
                            div()
                                .id(("picture-thickness", index))
                                .reachable(tokens)
                                .labelled(match index {
                                    0 => translated(self.locale, "Thin"),
                                    1 => translated(self.locale, "Medium"),
                                    _ => translated(self.locale, "Thick"),
                                })
                                .size(px(28.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .cursor_pointer()
                                .when(chosen, |it| it.bg(tokens.selected))
                                .hover(|it| it.bg(tokens.muted))
                                .child(
                                    div()
                                        .size(px(4. + index as f32 * 5.))
                                        .rounded_full()
                                        .bg(tokens.foreground),
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    if let Some(editor) = &mut this.picture_editor {
                                        editor.thickness = index;
                                    }
                                    cx.notify();
                                }))
                        })),
                )
                .child(colors)
                .into_any_element(),
            Tool::Text => h_flex()
                .w_full()
                .gap(px(8.))
                .when_some(editor.text.as_ref(), |row, (field, _)| {
                    row.child(div().flex_1().child(Input::new(field)))
                })
                .child(tool("picture-add-text", "Add").on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| this.add_picture_text(window, cx),
                )))
                .child(
                    div()
                        .id("picture-text-box")
                        .reachable(tokens)
                        .labelled(translated(self.locale, "Background"))
                        .p(px(6.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .when(editor.boxed, |it| it.bg(tokens.selected))
                        .hover(|it| it.bg(tokens.muted))
                        .child(icon_of(
                            IconName::Baseline,
                            if editor.boxed {
                                tokens.foreground
                            } else {
                                tokens.muted_foreground
                            },
                        ))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            if let Some(editor) = &mut this.picture_editor {
                                editor.boxed = !editor.boxed;
                            }
                            cx.notify();
                        })),
                )
                .child(colors)
                .into_any_element(),
            Tool::Sticker => match editor.stickers.as_deref() {
                Some([]) => div()
                    .text_color(tokens.muted_foreground)
                    .child(translated(
                        self.locale,
                        "No stickers yet. Stickers you send, receive or save show up here.",
                    ))
                    .into_any_element(),
                None => div()
                    .text_color(tokens.muted_foreground)
                    .child(translated(self.locale, "Loading your stickers…"))
                    .into_any_element(),
                Some(stickers) => h_flex()
                    .id("picture-stickers")
                    .w_full()
                    .gap(px(4.))
                    .overflow_x_scroll()
                    .children(stickers.iter().enumerate().map(|(index, path)| {
                        let chosen = path.clone();
                        div()
                            .id(("picture-sticker", index))
                            .flex_shrink_0()
                            .p(px(2.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|it| it.bg(tokens.muted))
                            .child(
                                img(path.clone())
                                    .size(px(52.))
                                    .object_fit(gpui::ObjectFit::Contain),
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if let Some(editor) = &mut this.picture_editor {
                                    editor.place_sticker(chosen.clone());
                                }
                                cx.notify();
                            }))
                    }))
                    .into_any_element(),
            },
            Tool::Emoji => h_flex()
                .flex_wrap()
                .gap(px(2.))
                .children(EMOJI.iter().enumerate().map(|(index, &emoji)| {
                    div()
                        .id(("picture-emoji", index))
                        .p(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(20.))
                        .hover(|it| it.bg(tokens.muted))
                        .child(emoji)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Some(editor) = &mut this.picture_editor {
                                let size = editor.short_side() / 6.;
                                editor.place(emoji.to_owned(), size, false);
                            }
                            cx.notify();
                        }))
                }))
                .into_any_element(),
        };
        v_flex()
            .key_context("Crop")
            .track_focus(&editor.focus)
            .on_key_down(
                cx.listener(|this, event: &KeyDownEvent, _, cx| this.nudge_crop(event, cx)),
            )
            .gap(px(12.))
            .items_center()
            .child(
                h_flex()
                    .w_full()
                    .gap(px(4.))
                    .child(picker(
                        "picture-crop",
                        IconName::Crop,
                        (
                            translated(self.locale, "Crop"),
                            translated(self.locale, "Crop and turn"),
                        ),
                        Tool::Crop,
                    ))
                    .child(picker(
                        "picture-draw",
                        IconName::Pencil,
                        (draw.clone(), draw),
                        Tool::Draw,
                    ))
                    .child(picker(
                        "picture-text",
                        IconName::Type,
                        (text.clone(), text),
                        Tool::Text,
                    ))
                    .child(picker(
                        "picture-emoji-tool",
                        IconName::FaceSlightlySmiling,
                        (emoji.clone(), emoji),
                        Tool::Emoji,
                    ))
                    .child(picker(
                        "picture-sticker-tool",
                        IconName::Sticker,
                        (stickers.clone(), stickers),
                        Tool::Sticker,
                    ))
                    .child(div().flex_1())
                    .child(undo),
            )
            .child(
                div()
                    .h(px(editor.room.get().1))
                    .flex()
                    .items_center()
                    .child(picture),
            )
            // One height for every tool, so the dialog does not jump.
            .child(h_flex().w_full().h(px(64.)).items_start().child(options))
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(div().flex_1())
                    .child(tool("crop-cancel", "Cancel").on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.dismiss(&crate::shell::Dismiss, window, cx)
                        },
                    )))
                    .child(
                        button(
                            "crop-keep",
                            translated(self.locale, "Done"),
                            Look::Primary,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.apply_crop(cx))),
                    ),
            )
            .into_any_element()
    }

    /// Switches the editor's tool; the text tool makes its field the first
    /// time and puts the cursor in it.
    fn choose_picture_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        let hint = translated(self.locale, "Type something");
        let Some(editor) = &mut self.picture_editor else {
            return;
        };
        editor.tool = tool;
        editor.drag = None;
        if tool == Tool::Sticker && editor.stickers.is_none() {
            self.manager
                .send_in_chat(&editor.key, Command::RecentStickers);
        }
        if tool == Tool::Text {
            let field = editor
                .text
                .get_or_insert_with(|| {
                    let field = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
                    let subscription = cx.subscribe_in(
                        &field,
                        window,
                        |this, _, event: &InputEvent, window, cx| {
                            if let InputEvent::PressEnter { .. } = event {
                                this.add_picture_text(window, cx);
                            }
                        },
                    );
                    (field, subscription)
                })
                .0
                .clone();
            field.update(cx, |field, cx| field.focus(window, cx));
        } else {
            window.focus(&editor.focus, cx);
        }
        cx.notify();
    }

    /// Puts what was typed on the picture and empties the field.
    fn add_picture_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.picture_editor else {
            return;
        };
        let Some((field, _)) = &editor.text else {
            return;
        };
        let field = field.clone();
        let typed = field.read(cx).value().trim().to_owned();
        if typed.is_empty() {
            return;
        }
        let size = editor.short_side() / 10.;
        let boxed = editor.boxed;
        editor.place(typed, size, boxed);
        field.update(cx, |field, cx| field.set_value("", window, cx));
        cx.notify();
    }
}

/// The stickers the sticker tool offers: each once, in the order given, up
/// to `STICKER_SHELF`.
fn sticker_shelf<'a>(stickers: impl Iterator<Item = &'a PathBuf>) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    stickers
        .filter(|path| seen.insert(*path))
        .take(STICKER_SHELF)
        .cloned()
        .collect()
}

/// A drawn line on screen: its colour, thickness and points.
type Line = (gpui::Hsla, f32, Vec<(f32, f32)>);

/// The marks drawn over the picture on screen, `zoom` points per pixel:
/// lines on a canvas, text and emoji as text centred on their point.
fn marks_layer(marks: &[PictureMark], zoom: f32) -> impl IntoElement {
    let lines: Vec<Line> = marks
        .iter()
        .filter_map(|mark| match mark {
            PictureMark::Stroke {
                color,
                width,
                points,
            } => Some((color_of(*color), *width * zoom, points.clone())),
            PictureMark::Text { .. } | PictureMark::Sticker { .. } => None,
        })
        .collect();
    let placed = marks.iter().filter_map(|mark| {
        let (left, top, right, bottom) = mark.reach()?;
        Some(match mark {
            PictureMark::Stroke { .. } => return None,
            PictureMark::Sticker { path, .. } => div()
                .absolute()
                .left(px(left * zoom))
                .top(px(top * zoom))
                .child(
                    img(path.clone())
                        .w(px((right - left) * zoom))
                        .h(px((bottom - top) * zoom))
                        .object_fit(gpui::ObjectFit::Contain),
                )
                .into_any_element(),
            PictureMark::Text {
                text,
                color,
                size,
                boxed,
                ..
            } => {
                // Wider than the text, so centring it never cuts it.
                let spare = size;
                let line = (bottom - top) * zoom;
                let words = div()
                    .text_size(px(size * zoom))
                    .line_height(px(line))
                    .font_weight(FontWeight::BOLD)
                    .when(!boxed, |it| it.text_color(color_of(*color)))
                    .when(*boxed, |it| {
                        it.text_color(color_of(contrast(*color)))
                            .bg(color_of(*color))
                            .px(px(size * 0.35 * zoom))
                            .rounded(px(size * 0.3 * zoom))
                    })
                    .child(text.clone());
                div()
                    .absolute()
                    .left(px((left - spare) * zoom))
                    .top(px(top * zoom))
                    .w(px((right - left + spare * 2.) * zoom))
                    .h(px(line))
                    .flex()
                    .items_center()
                    .justify_center()
                    .whitespace_nowrap()
                    .child(words)
                    .into_any_element()
            }
        })
    });
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    for (color, width, points) in &lines {
                        let at = |(x, y): (f32, f32)| {
                            bounds.origin + Point::new(px(x * zoom), px(y * zoom))
                        };
                        let mut path = PathBuilder::stroke(px(*width));
                        let Some((&first, rest)) = points.split_first() else {
                            continue;
                        };
                        path.move_to(at(first));
                        if rest.is_empty() {
                            // A single press still shows a dot.
                            path.line_to(at((first.0 + 0.5 / zoom, first.1)));
                        }
                        for &point in rest {
                            path.line_to(at(point));
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, *color);
                        }
                    }
                },
            )
            .size_full(),
        )
        .children(placed)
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

    #[test]
    fn arrow_keys_move_the_region_and_shift_resizes_it() {
        let crop = PictureCrop {
            x: 100,
            y: 100,
            width: 200,
            height: 100,
        };
        let size = (1000, 800);
        // A hundredth of the longer side.
        let moved = nudged(crop, "right", false, size).unwrap();
        assert_eq!((moved.x, moved.y, moved.width), (110, 100, 200));
        let moved = nudged(crop, "up", false, size).unwrap();
        assert_eq!((moved.x, moved.y), (100, 90));
        let grown = nudged(crop, "down", true, size).unwrap();
        assert_eq!((grown.x, grown.y, grown.height), (100, 100, 110));
        assert_eq!(nudged(crop, "a", false, size), None);
        // It stays inside the picture.
        let edge = PictureCrop {
            x: 800,
            y: 0,
            width: 200,
            height: 100,
        };
        let moved = nudged(edge, "right", false, size).unwrap();
        assert_eq!(moved.x + moved.width, 1000);
    }

    #[test]
    fn a_cropped_files_thumbnail_shows_only_the_kept_region() {
        // Left half red, right half blue; the screen copy is half size.
        let small = image::RgbaImage::from_fn(100, 50, |x, _| {
            if x < 50 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        });
        let mut edit = PictureEdit::new(0, PictureSource::File("a.png".into()), 200, 100);
        edit.crop = PictureCrop {
            x: 120,
            y: 0,
            width: 80,
            height: 100,
        };
        let thumbnail = thumbnail_of(&small, &edit).unwrap();
        assert_eq!(thumbnail.dimensions(), (40, 50));
        assert!(thumbnail.pixels().all(|pixel| pixel.0 == [0, 0, 255, 255]));
        // Turned, the kept region follows the picture round.
        let turned = edit.turned(true);
        assert_eq!(turned.displayed_size(), (100, 200));
        let thumbnail = thumbnail_of(&small, &turned).unwrap();
        assert!(thumbnail.width() <= THUMBNAIL_SIDE);
    }
}
