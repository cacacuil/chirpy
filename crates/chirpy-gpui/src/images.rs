//! The window's pictures from files, decoded small and let go when unseen.
//!
//! GPUI's own loader decodes a picture at its full size and keeps it, and its
//! texture, for as long as the app runs: every photo scrolled past stayed in
//! memory. [`Images`] stands in for it under the whole window
//! (`Shell::render`): a still is decoded no larger than the cache's longest
//! side, and a picture off screen is dropped, texture included, once it has
//! gone undrawn for [`IDLE`], or sooner while the decoded pictures pass
//! [`BUDGET`]. It is decoded again if it comes back into view.
//!
//! A picture is held twice, decoded here and as a texture on the GPU, so
//! each byte counted here costs about two. The window has two caches: one at
//! [`LARGEST_SIDE`] for what a chat and the lists draw, and one at
//! [`LARGEST_SIDE_FULL`] for the full-window preview and a chat's wallpaper
//! (`Shell::with_full_images`). A photo from WhatsApp is 1600 pixels at most,
//! 7 MB decoded, and a message shows it 280 points wide.

use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};
use std::io::Cursor;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, Entity, EntityId, ImageCache, ImageCacheError, RenderImage, Resource,
    Task, WeakEntity, Window,
};
use image::{DynamicImage, Frame, ImageFormat};

/// The longest side a still in a chat or a list is decoded at: sharp at the
/// widest a message shows one, on a display of two pixels a point, with room
/// for a zoomed interface.
pub const LARGEST_SIDE: u32 = 1024;

/// The longest side a still shown across the window is decoded at.
pub const LARGEST_SIDE_FULL: u32 = 2048;

/// How much decoded picture a cache keeps before those off screen are let go
/// early.
pub const BUDGET: usize = 32 * 1024 * 1024;

/// How long a picture must have gone undrawn before the budget may let it
/// go, so a chat scrolled a little back and forth is not decoded again.
pub const UNSEEN: Duration = Duration::from_secs(3);

/// How long a picture off screen is kept whatever the budget.
pub const IDLE: Duration = Duration::from_secs(30);

/// A picture this small or smaller stays through [`IDLE`]: profile pictures
/// and thumbnails cost little, and a list scrolled back would blink.
const SMALL: usize = 256 * 1024;

/// How often pictures off screen are looked at again.
const SWEEP: Duration = Duration::from_secs(5);

/// The largest file read as a picture.
const LARGEST_FILE: u64 = 64 * 1024 * 1024;

type Loaded = Result<Arc<RenderImage>, ImageCacheError>;

enum State {
    Loading(#[allow(dead_code, reason = "dropping the task cancels the load")] Task<()>),
    Ready(Loaded),
}

struct Entry {
    state: State,
    drawn: Instant,
    /// What the decoded picture holds; nothing until it is ready.
    bytes: usize,
    /// The views to redraw once the picture is ready.
    waiting: Vec<EntityId>,
}

/// A decoded picture as the policy sees it.
#[derive(Clone, Copy)]
struct Held {
    key: u64,
    drawn: Instant,
    bytes: usize,
}

/// When the window began its newest frame, set by `Shell::render`.
pub type FrameStart = Rc<Cell<Instant>>;

/// A bounded cache of the window's pictures; see the module's notes.
pub struct Images {
    entries: HashMap<u64, Entry>,
    held: usize,
    largest_side: u32,
    /// When the window's newest frame began, shared by its caches: the
    /// pictures drawn since are on screen, however long ago that was.
    frame: FrameStart,
    /// The next look at the pictures off screen, while there are any.
    sweep: Option<Task<()>>,
    me: WeakEntity<Images>,
}

impl Images {
    /// A cache whose pictures leave the window with it, decoding stills no
    /// larger than `largest_side`.
    pub fn new(largest_side: u32, frame: FrameStart, cx: &mut App) -> Entity<Self> {
        let images = cx.new(|cx| Images {
            entries: HashMap::new(),
            held: 0,
            largest_side,
            frame,
            sweep: None,
            me: cx.weak_entity(),
        });
        cx.observe_release(&images, |images, cx| {
            for (_, entry) in std::mem::take(&mut images.entries) {
                if let State::Ready(Ok(image)) = entry.state {
                    cx.drop_image(image, None);
                }
            }
        })
        .detach();
        images
    }

    fn finish(&mut self, key: u64, loaded: Loaded, cx: &mut App) {
        let Some(entry) = self.entries.get_mut(&key) else {
            return;
        };
        if let Ok(image) = &loaded {
            entry.bytes = bytes(image);
            self.held += entry.bytes;
        }
        entry.state = State::Ready(loaded);
        for view in std::mem::take(&mut entry.waiting) {
            cx.notify(view);
        }
        self.let_go(cx);
    }

    /// Drops the pictures whose time is up, and looks again later while any
    /// off screen is still held. Never called while a frame is drawn: what
    /// is on screen is known only once all of the frame has asked.
    fn let_go(&mut self, cx: &mut App) {
        let now = Instant::now();
        let held: Vec<Held> = self
            .entries
            .iter()
            .filter(|(_, entry)| matches!(entry.state, State::Ready(Ok(_))))
            .map(|(key, entry)| Held {
                key: *key,
                drawn: entry.drawn,
                bytes: entry.bytes,
            })
            .collect();
        let frame = self.frame.get();
        let leaving = leaving(&held, frame, now);
        for key in &leaving {
            if let Some(Entry {
                state: State::Ready(Ok(image)),
                bytes,
                ..
            }) = self.entries.remove(key)
            {
                self.held = self.held.saturating_sub(bytes);
                cx.drop_image(image, None);
            }
        }
        let waiting = held.iter().any(|picture| {
            !leaving.contains(&picture.key)
                && off_screen(picture, frame)
                && (picture.bytes > SMALL || self.held > BUDGET)
        });
        self.sweep = waiting.then(|| self.sweep_later(cx));
    }

    fn sweep_later(&self, cx: &mut App) -> Task<()> {
        let me = self.me.clone();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(SWEEP).await;
            me.update(cx, |images, cx| images.let_go(cx)).ok();
        })
    }
}

/// Whether `picture` was left out of the frame that began at `frame`.
fn off_screen(picture: &Held, frame: Instant) -> bool {
    picture.drawn < frame
}

/// The pictures to drop at `now`: those off screen that have gone undrawn
/// for [`IDLE`] unless they are small, then the longest undrawn of the rest,
/// while what is left passes [`BUDGET`].
fn leaving(held: &[Held], frame: Instant, now: Instant) -> Vec<u64> {
    let unseen = |picture: &Held| now.duration_since(picture.drawn);
    let mut total: usize = held.iter().map(|picture| picture.bytes).sum();
    let mut leaving = Vec::new();
    let mut rest: Vec<&Held> = held
        .iter()
        .filter(|picture| off_screen(picture, frame))
        .collect();
    rest.sort_by_key(|picture| picture.drawn);
    for picture in rest {
        let idle = picture.bytes > SMALL && unseen(picture) >= IDLE;
        let over = total > BUDGET && unseen(picture) >= UNSEEN;
        if idle || over {
            total -= picture.bytes;
            leaving.push(picture.key);
        }
    }
    leaving
}

impl ImageCache for Images {
    fn load(&mut self, resource: &Resource, window: &mut Window, cx: &mut App) -> Option<Loaded> {
        let key = key(resource);
        let now = Instant::now();
        if self.sweep.is_none() {
            self.sweep = Some(self.sweep_later(cx));
        }
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.drawn = now;
            return match &entry.state {
                State::Ready(loaded) => Some(loaded.clone()),
                State::Loading(_) => {
                    let view = window.current_view();
                    if !entry.waiting.contains(&view) {
                        entry.waiting.push(view);
                    }
                    None
                }
            };
        }
        let source = resource.clone();
        let largest_side = self.largest_side;
        let decoded = cx.background_spawn(async move { decode(&source, largest_side) });
        let me = self.me.clone();
        let task = cx.spawn(async move |cx| {
            let loaded = decoded.await;
            me.update(cx, |images, cx| images.finish(key, loaded, cx))
                .ok();
        });
        self.entries.insert(
            key,
            Entry {
                state: State::Loading(task),
                drawn: now,
                bytes: 0,
                waiting: vec![window.current_view()],
            },
        );
        None
    }
}

fn key(resource: &Resource) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    resource.hash(&mut hasher);
    hasher.finish()
}

/// What a decoded picture holds in memory, every frame counted.
fn bytes(image: &RenderImage) -> usize {
    (0..image.frame_count())
        .map(|frame| {
            let size = image.size(frame);
            size.width.0.max(0) as usize * size.height.0.max(0) as usize * 4
        })
        .sum()
}

fn decode(resource: &Resource, largest_side: u32) -> Loaded {
    let Resource::Path(path) = resource else {
        return Err(failure("only pictures from files are loaded"));
    };
    let bytes = read(path)?;
    let format = image::guess_format(&bytes).map_err(|error| failure(error.to_string()))?;
    let frames = match format {
        ImageFormat::Gif => animated(
            image::codecs::gif::GifDecoder::new(Cursor::new(&bytes))
                .map_err(|error| failure(error.to_string()))?,
        )?,
        ImageFormat::WebP => {
            let mut decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(&bytes))
                .map_err(|error| failure(error.to_string()))?;
            if decoder.has_animation() {
                let _ = decoder.set_background_color(image::Rgba([0, 0, 0, 0]));
                animated(decoder)?
            } else {
                still(decoder, largest_side)?
            }
        }
        format => still(
            image::ImageReader::with_format(Cursor::new(&bytes), format)
                .into_decoder()
                .map_err(|error| failure(error.to_string()))?,
            largest_side,
        )?,
    };
    Ok(Arc::new(RenderImage::new(frames)))
}

fn read(path: &Path) -> Result<Vec<u8>, ImageCacheError> {
    // A named pipe could block the read forever.
    let metadata = std::fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(failure("not a file"));
    }
    if metadata.len() > LARGEST_FILE {
        return Err(failure("too large to show"));
    }
    Ok(std::fs::read(path)?)
}

/// One frame, turned upright and no longer than `largest_side`.
fn still(
    mut decoder: impl image::ImageDecoder,
    largest_side: u32,
) -> Result<Vec<Frame>, ImageCacheError> {
    let orientation = decoder
        .orientation()
        .map_err(|error| failure(error.to_string()))?;
    let mut picture =
        DynamicImage::from_decoder(decoder).map_err(|error| failure(error.to_string()))?;
    picture.apply_orientation(orientation);
    Ok(vec![Frame::new(bgra(shrunk(picture, largest_side)))])
}

/// `picture` with its longest side at most `largest_side`.
fn shrunk(picture: DynamicImage, largest_side: u32) -> image::RgbaImage {
    if picture.width().max(picture.height()) <= largest_side {
        return picture.into_rgba8();
    }
    // `thumbnail` averages in place of a filtered resize, which held the
    // whole picture again as floats while it worked.
    picture.thumbnail(largest_side, largest_side).into_rgba8()
}

fn animated<'a>(decoder: impl image::AnimationDecoder<'a>) -> Result<Vec<Frame>, ImageCacheError> {
    let frames: Vec<Frame> = decoder
        .into_frames()
        .filter_map(Result::ok)
        .map(|mut frame| {
            swap_red_blue(frame.buffer_mut());
            frame
        })
        .collect();
    if frames.is_empty() {
        return Err(failure("no frame could be decoded"));
    }
    Ok(frames)
}

/// GPUI draws BGRA.
fn bgra(mut picture: image::RgbaImage) -> image::RgbaImage {
    swap_red_blue(&mut picture);
    picture
}

fn swap_red_blue(pixels: &mut image::RgbaImage) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}

fn failure(reason: impl Into<String>) -> ImageCacheError {
    std::io::Error::other(reason.into()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "chirpy-images-{}-{width}x{height}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("picture.png");
        image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]))
            .save(&path)
            .unwrap();
        path
    }

    #[test]
    fn a_large_still_is_decoded_no_larger_than_the_limit() {
        let picture = Resource::Path(png(4000, 1000).into());
        let image = decode(&picture, LARGEST_SIDE_FULL).unwrap();
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (2048, 512));
        assert_eq!(bytes(&image), 2048 * 512 * 4);
        let image = decode(&picture, LARGEST_SIDE).unwrap();
        assert_eq!(bytes(&image), 1024 * 256 * 4);
    }

    /// A photo as WhatsApp sends one, decoded for a chat.
    const PHOTO: usize = 1024 * 768 * 4;

    fn held(key: u64, drawn: Instant, bytes: usize) -> Held {
        Held { key, drawn, bytes }
    }

    #[test]
    fn a_photo_off_screen_leaves_after_a_while_and_a_small_picture_stays() {
        let start = Instant::now();
        let newest = start + Duration::from_secs(10);
        let pictures = [
            held(1, start, PHOTO),
            held(2, start, SMALL),
            held(3, newest, PHOTO),
        ];
        assert!(leaving(&pictures, newest, start + IDLE - Duration::from_secs(1)).is_empty());
        assert_eq!(leaving(&pictures, newest, start + IDLE), [1]);
    }

    #[test]
    fn the_newest_frame_is_kept_however_long_ago_it_was_drawn() {
        // The window sat still for an hour: nothing was drawn since, so the
        // frame's pictures are on screen, well past the budget or not.
        let start = Instant::now();
        let pictures: Vec<Held> = (0..40).map(|key| held(key, start, PHOTO)).collect();
        assert!(pictures.len() * PHOTO > BUDGET);
        assert!(leaving(&pictures, start, start + Duration::from_secs(3600)).is_empty());
    }

    #[test]
    fn past_the_budget_the_longest_undrawn_leave_first_and_only_enough() {
        let start = Instant::now();
        let count = BUDGET / PHOTO + 3;
        let pictures: Vec<Held> = (0..count as u64)
            .map(|key| held(key, start + Duration::from_millis(key), PHOTO))
            .collect();
        let newest = start + Duration::from_secs(4);
        // Not yet unseen long enough to go.
        assert!(leaving(&pictures, newest, start + Duration::from_secs(1)).is_empty());
        assert_eq!(leaving(&pictures, newest, newest), [0, 1, 2]);
    }

    #[test]
    fn a_small_still_keeps_its_size_and_turns_bgra() {
        let image = decode(&Resource::Path(png(30, 20).into()), LARGEST_SIDE).unwrap();
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (30, 20));
        assert_eq!(&image.as_bytes(0).unwrap()[..4], &[30, 20, 10, 255]);
    }

    #[test]
    fn what_is_not_a_picture_fails_instead_of_hanging() {
        let dir = png(2, 2).parent().unwrap().to_path_buf();
        assert!(decode(&Resource::Path(dir.clone().into()), LARGEST_SIDE).is_err());
        assert!(
            decode(
                &Resource::Path(dir.join("missing.png").into()),
                LARGEST_SIDE
            )
            .is_err()
        );
    }
}
