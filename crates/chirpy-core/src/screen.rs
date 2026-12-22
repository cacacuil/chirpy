//! A screen shared in a call.
//!
//! Capturing a screen is the window toolkit's business, so the window does
//! it and shows each picture to a [`Screen`]. The call's capture thread holds
//! the other end, a [`Feed`], and reads the newest picture at a steady rate,
//! as it would read a camera. Only the newest picture is kept: a screen that
//! redraws faster than the call sends costs nothing, and one that stands
//! still is sent again from the picture already held.

use std::sync::{Arc, Mutex, MutexGuard};

/// How many pictures of a shared screen a call reads each second. A screen
/// is mostly still, and what moves on it is text: fewer, sharper frames read
/// better than the camera's twenty-five.
pub const FPS: u32 = 15;

/// Where red, green and blue sit in a packed pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Red, green, blue, then padding or alpha if the pixel has a fourth byte.
    Rgb,
    /// Blue, green, red, then padding or alpha if the pixel has a fourth byte.
    Bgr,
    /// Padding, then blue, green, red.
    Xbgr,
}

impl Order {
    /// The offsets of red, green and blue in a pixel.
    fn offsets(self) -> (usize, usize, usize) {
        match self {
            Self::Rgb => (0, 1, 2),
            Self::Bgr => (2, 1, 0),
            Self::Xbgr => (3, 2, 1),
        }
    }
}

enum Pixels {
    /// Rows of `step` bytes a pixel, `stride` bytes a row.
    Packed {
        data: Vec<u8>,
        stride: usize,
        step: usize,
        order: Order,
    },
    /// A luma plane and a plane of interleaved U and V at half its size.
    Nv12 {
        luma: Vec<u8>,
        luma_stride: usize,
        chroma: Vec<u8>,
        chroma_stride: usize,
    },
}

/// One picture of a screen, in the layout the system captured it in.
pub struct Frame {
    width: usize,
    height: usize,
    pixels: Pixels,
}

impl Frame {
    /// A picture of packed pixels, three or four bytes each, in rows of
    /// `stride` bytes. `None` when `data` is too short for the size it claims.
    pub fn packed(
        width: usize,
        height: usize,
        stride: usize,
        data: Vec<u8>,
        order: Order,
    ) -> Option<Self> {
        if width < 2 || height < 2 || stride == 0 {
            return None;
        }
        let step = stride / width;
        let (red, green, blue) = order.offsets();
        if !(3..=4).contains(&step)
            || red.max(green).max(blue) >= step
            || data.len() < stride * (height - 1) + width * step
        {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels: Pixels::Packed {
                data,
                stride,
                step,
                order,
            },
        })
    }

    /// A picture of packed pixels with no padding between its rows.
    pub fn tight(width: usize, height: usize, data: Vec<u8>, order: Order) -> Option<Self> {
        let pixels = width
            .checked_mul(height)
            .filter(|pixels| *pixels > 0 && data.len().is_multiple_of(*pixels))?;
        Self::packed(width, height, data.len() / pixels * width, data, order)
    }

    /// A semi-planar YUV 4:2:0 picture. `None` when a plane is too short.
    pub fn nv12(
        width: usize,
        height: usize,
        luma: Vec<u8>,
        luma_stride: usize,
        chroma: Vec<u8>,
        chroma_stride: usize,
    ) -> Option<Self> {
        if width < 2
            || height < 2
            || luma_stride < width
            || chroma_stride < width & !1
            || luma.len() < luma_stride * (height - 1) + width
            || chroma.len() < chroma_stride * (height / 2 - 1) + (width & !1)
        {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels: Pixels::Nv12 {
                luma,
                luma_stride,
                chroma,
                chroma_stride,
            },
        })
    }

    /// The picture's size in pixels.
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// Writes the picture into `out` as YUV 4:2:0 of `size` (the Y plane,
    /// then U, then V), both sides of `size` even. A packed picture made
    /// smaller takes four samples a pixel, so thin strokes of text survive
    /// being halved.
    pub fn write_i420(&self, size: (usize, usize), out: &mut [u8]) {
        let (width, height) = size;
        let (chroma_w, chroma_h) = (width / 2, height / 2);
        if width == 0 || height == 0 || out.len() < width * height + 2 * chroma_w * chroma_h {
            return;
        }
        let (y_out, rest) = out.split_at_mut(width * height);
        let (u_out, v_out) = rest.split_at_mut(chroma_w * chroma_h);
        match &self.pixels {
            Pixels::Packed {
                data,
                stride,
                step,
                order,
            } => {
                let (red, green, blue) = order.offsets();
                // Each output pixel's two source columns and rows, worked out
                // once: the second is half an output pixel further on.
                let columns: Vec<(usize, usize)> = (0..width)
                    .map(|x| {
                        let first = x * self.width / width;
                        let second = ((2 * x + 1) * self.width / (2 * width)).min(self.width - 1);
                        (first * step, second * step)
                    })
                    .collect();
                let row_of = |y: usize| {
                    let first = y * self.height / height;
                    let second = ((2 * y + 1) * self.height / (2 * height)).min(self.height - 1);
                    (first * stride, second * stride)
                };
                let pixel = |(top, bottom): (usize, usize), (left, right): (usize, usize)| {
                    let mut sum = (0i32, 0i32, 0i32);
                    for at in [top + left, top + right, bottom + left, bottom + right] {
                        sum.0 += i32::from(data[at + red]);
                        sum.1 += i32::from(data[at + green]);
                        sum.2 += i32::from(data[at + blue]);
                    }
                    (sum.0 / 4, sum.1 / 4, sum.2 / 4)
                };
                for y in 0..height {
                    let rows = row_of(y);
                    let line = &mut y_out[y * width..(y + 1) * width];
                    for (x, luma) in line.iter_mut().enumerate() {
                        let (r, g, b) = pixel(rows, columns[x]);
                        *luma = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16).clamp(0, 255) as u8;
                    }
                }
                for y in 0..chroma_h {
                    let rows = row_of(2 * y);
                    for x in 0..chroma_w {
                        let (r, g, b) = pixel(rows, columns[2 * x]);
                        let at = y * chroma_w + x;
                        u_out[at] =
                            (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
                        v_out[at] =
                            (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128).clamp(0, 255) as u8;
                    }
                }
            }
            Pixels::Nv12 {
                luma,
                luma_stride,
                chroma,
                chroma_stride,
            } => {
                for y in 0..height {
                    let row = (y * self.height / height) * luma_stride;
                    for x in 0..width {
                        y_out[y * width + x] = luma[row + x * self.width / width];
                    }
                }
                let (source_w, source_h) = (self.width / 2, self.height / 2);
                for y in 0..chroma_h {
                    let row = (y * source_h / chroma_h) * chroma_stride;
                    for x in 0..chroma_w {
                        let at = row + 2 * (x * source_w / chroma_w);
                        u_out[y * chroma_w + x] = chroma[at];
                        v_out[y * chroma_w + x] = chroma[at + 1];
                    }
                }
            }
        }
    }
}

#[derive(Default)]
struct Slot {
    /// The newest picture nobody has read yet.
    latest: Option<Frame>,
    /// Set when the window stopped capturing.
    closed: bool,
}

fn locked(slot: &Mutex<Slot>) -> MutexGuard<'_, Slot> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The window's end: where it shows each picture it captures. Dropping it
/// ends the share, which the call's capture thread reads as the screen gone.
pub struct Screen(Arc<Mutex<Slot>>);

impl Screen {
    /// Shows `frame`, replacing any picture not read yet. Called from the
    /// system's capture thread, so it never waits on the call.
    pub fn show(&self, frame: Frame) {
        locked(&self.0).latest = Some(frame);
    }
}

impl Screen {
    /// Whether the call still holds its end. `false` once the call let go of
    /// the share (it was refused, the camera took its place, the call
    /// ended), when the window stops capturing.
    pub fn wanted(&self) -> bool {
        Arc::strong_count(&self.0) > 1
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let mut slot = locked(&self.0);
        slot.closed = true;
        slot.latest = None;
    }
}

/// The call's end of a shared screen.
#[derive(Clone)]
pub struct Feed(Arc<Mutex<Slot>>);

impl std::fmt::Debug for Feed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Feed(..)")
    }
}

/// What a [`Feed`] had when asked.
pub enum Taken {
    /// A picture newer than the last one read.
    New(Frame),
    /// Nothing new: the screen has not changed, or has not been drawn yet.
    Same,
    /// The window stopped capturing.
    Closed,
}

impl Feed {
    /// Takes the newest picture, if there is one since the last call.
    pub fn take(&self) -> Taken {
        let mut slot = locked(&self.0);
        match slot.latest.take() {
            Some(frame) => Taken::New(frame),
            None if slot.closed => Taken::Closed,
            None => Taken::Same,
        }
    }
}

/// A shared screen's two ends: the window's and the call's.
pub fn share() -> (Screen, Feed) {
    let slot = Arc::new(Mutex::new(Slot::default()));
    (Screen(Arc::clone(&slot)), Feed(slot))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i420(frame: &Frame, size: (usize, usize)) -> Vec<u8> {
        let mut out = vec![0u8; size.0 * size.1 * 3 / 2];
        frame.write_i420(size, &mut out);
        out
    }

    /// Every layout the systems capture in reads as the same colour.
    #[test]
    fn each_layout_converts_to_the_same_picture() {
        let (width, height) = (4usize, 4usize);
        // Pure red, in BT.601 limited range.
        let expected = (82u8, 90u8, 240u8);
        let filled = |pixel: &[u8]| pixel.repeat(width * height);
        let frames = [
            Frame::tight(width, height, filled(&[255, 0, 0]), Order::Rgb),
            Frame::tight(width, height, filled(&[255, 0, 0, 7]), Order::Rgb),
            Frame::tight(width, height, filled(&[0, 0, 255]), Order::Bgr),
            Frame::tight(width, height, filled(&[0, 0, 255, 255]), Order::Bgr),
            Frame::tight(width, height, filled(&[9, 0, 0, 255]), Order::Xbgr),
            Frame::nv12(
                width,
                height,
                vec![expected.0; width * height],
                width,
                [expected.1, expected.2].repeat(width * height / 4),
                width,
            ),
        ];
        for frame in frames {
            let out = i420(&frame.expect("a whole picture"), (width, height));
            assert!(out[..16].iter().all(|y| y.abs_diff(expected.0) <= 1));
            assert!(out[16..20].iter().all(|u| u.abs_diff(expected.1) <= 1));
            assert!(out[20..].iter().all(|v| v.abs_diff(expected.2) <= 1));
        }
    }

    /// Rows padded past their pixels are read by their stride, and a picture
    /// made smaller averages what it covers instead of dropping every other
    /// column.
    #[test]
    fn a_padded_picture_scales_down_by_averaging() {
        // Four columns: black, white, black, white; two bytes of padding a row.
        let row = [
            0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255, 1, 2,
        ];
        let frame = Frame::packed(4, 4, 18, row.repeat(4), Order::Bgr).unwrap();
        assert_eq!(frame.size(), (4, 4));
        let out = i420(&frame, (2, 2));
        // Half black and half white is mid grey, not either of them.
        assert!(out[..4].iter().all(|y| (120..=132).contains(y)), "{out:?}");
        assert!(out[4..].iter().all(|c| c.abs_diff(128) <= 1));
    }

    #[test]
    fn a_picture_shorter_than_it_claims_is_refused() {
        assert!(Frame::tight(4, 4, vec![0; 4 * 4 * 4 - 1], Order::Bgr).is_none());
        assert!(Frame::tight(0, 4, Vec::new(), Order::Bgr).is_none());
        assert!(Frame::packed(4, 4, 8, vec![0; 64], Order::Bgr).is_none());
        assert!(Frame::nv12(4, 4, vec![0; 16], 4, vec![0; 7], 4).is_none());
    }

    /// The call reads only the newest picture, and hears when the window
    /// stops capturing.
    #[test]
    fn the_feed_keeps_the_newest_picture_and_hears_the_end() {
        let (screen, feed) = share();
        assert!(matches!(feed.take(), Taken::Same));
        let picture = |width| Frame::tight(width, 2, vec![0; width * 2 * 4], Order::Bgr).unwrap();
        screen.show(picture(2));
        screen.show(picture(6));
        assert!(matches!(feed.take(), Taken::New(frame) if frame.size() == (6, 2)));
        assert!(matches!(feed.take(), Taken::Same));
        screen.show(picture(2));
        drop(screen);
        assert!(matches!(feed.take(), Taken::Closed));
    }
}
