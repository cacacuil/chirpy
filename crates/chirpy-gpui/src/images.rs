//! The window's pictures from files, decoded small and let go when unseen.
//!
//! GPUI's own loader decodes a picture at its full size and keeps it, and its
//! texture, for as long as the app runs: every photo scrolled past stayed in
//! memory. [`Images`] stands in for it under the whole window
//! (`Shell::render`): a still is decoded no larger than [`LARGEST_SIDE`], and
//! once the decoded pictures pass [`BUDGET`], those not drawn for
//! [`UNSEEN`] are dropped, texture included, and decoded again if they come
//! back into view.

use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, Entity, EntityId, ImageCache, ImageCacheError, RenderImage, Resource,
    Task, WeakEntity, Window,
};
use image::{DynamicImage, Frame, ImageFormat};

/// The longest side a still is decoded at: sharp at twice a large preview.
pub const LARGEST_SIDE: u32 = 2048;

/// How much decoded picture is kept before unseen ones are let go.
pub const BUDGET: usize = 64 * 1024 * 1024;

/// How long a picture must have gone undrawn before it may be let go, so
/// one on screen is never dropped and decoded again in a loop.
pub const UNSEEN: Duration = Duration::from_secs(3);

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
    /// The views to redraw once the picture is ready.
    waiting: Vec<EntityId>,
}

/// A bounded cache of the window's pictures; see the module's notes.
pub struct Images {
    entries: HashMap<u64, Entry>,
    held: usize,
    me: WeakEntity<Images>,
}

impl Images {
    /// A cache whose pictures leave the window with it.
    pub fn new(cx: &mut App) -> Entity<Self> {
        let images = cx.new(|cx| Images {
            entries: HashMap::new(),
            held: 0,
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
            self.held += bytes(image);
        }
        entry.state = State::Ready(loaded);
        for view in std::mem::take(&mut entry.waiting) {
            cx.notify(view);
        }
        self.let_go(Instant::now(), None, cx);
    }

    /// Drops the pictures undrawn longest until the rest fit the budget.
    fn let_go(&mut self, now: Instant, mut window: Option<&mut Window>, cx: &mut App) {
        while self.held > BUDGET {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| {
                    matches!(entry.state, State::Ready(Ok(_)))
                        && now.duration_since(entry.drawn) >= UNSEEN
                })
                .min_by_key(|(_, entry)| entry.drawn)
                .map(|(key, _)| *key);
            let Some(key) = oldest else { break };
            if let Some(Entry {
                state: State::Ready(Ok(image)),
                ..
            }) = self.entries.remove(&key)
            {
                self.held = self.held.saturating_sub(bytes(&image));
                cx.drop_image(image, window.as_deref_mut());
            }
        }
    }
}

impl ImageCache for Images {
    fn load(&mut self, resource: &Resource, window: &mut Window, cx: &mut App) -> Option<Loaded> {
        let key = key(resource);
        let now = Instant::now();
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.drawn = now;
            return match &entry.state {
                State::Ready(loaded) => {
                    let loaded = loaded.clone();
                    self.let_go(now, Some(window), cx);
                    Some(loaded)
                }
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
        let decoded = cx.background_spawn(async move { decode(&source) });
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

fn decode(resource: &Resource) -> Loaded {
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
                still(decoder)?
            }
        }
        format => still(
            image::ImageReader::with_format(Cursor::new(&bytes), format)
                .into_decoder()
                .map_err(|error| failure(error.to_string()))?,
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

/// One frame, turned upright and no larger than [`LARGEST_SIDE`].
fn still(mut decoder: impl image::ImageDecoder) -> Result<Vec<Frame>, ImageCacheError> {
    let orientation = decoder
        .orientation()
        .map_err(|error| failure(error.to_string()))?;
    let mut picture =
        DynamicImage::from_decoder(decoder).map_err(|error| failure(error.to_string()))?;
    picture.apply_orientation(orientation);
    Ok(vec![Frame::new(bgra(shrunk(picture)))])
}

/// `picture` with its longest side at most [`LARGEST_SIDE`].
fn shrunk(picture: DynamicImage) -> image::RgbaImage {
    if picture.width().max(picture.height()) <= LARGEST_SIDE {
        return picture.into_rgba8();
    }
    // `thumbnail` averages in place of a filtered resize, which held the
    // whole picture again as floats while it worked.
    picture.thumbnail(LARGEST_SIDE, LARGEST_SIDE).into_rgba8()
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
        let image = decode(&Resource::Path(png(4000, 1000).into())).unwrap();
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (2048, 512));
        assert_eq!(bytes(&image), 2048 * 512 * 4);
    }

    #[test]
    fn a_small_still_keeps_its_size_and_turns_bgra() {
        let image = decode(&Resource::Path(png(30, 20).into())).unwrap();
        let size = image.size(0);
        assert_eq!((size.width.0, size.height.0), (30, 20));
        assert_eq!(&image.as_bytes(0).unwrap()[..4], &[30, 20, 10, 255]);
    }

    #[test]
    fn what_is_not_a_picture_fails_instead_of_hanging() {
        let dir = png(2, 2).parent().unwrap().to_path_buf();
        assert!(decode(&Resource::Path(dir.clone().into())).is_err());
        assert!(decode(&Resource::Path(dir.join("missing.png").into())).is_err());
    }
}
