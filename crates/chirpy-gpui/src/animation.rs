//! Animated stickers and GIFs playing inside their message.
//!
//! The decoding (animated WebP and GIF, Lottie `.was` stickers, and the
//! MP4 WhatsApp calls a GIF) is `chirpy_core::animation`, shared with the egui
//! window. It runs on a background thread, never in a frame. GPUI's `img`
//! element plays a picture of several frames by itself, each for its own delay,
//! and holds still under the system's reduce-motion setting, so this module
//! only makes the pictures.
//!
//! A window that is not in front keeps only the poster, the first frame: its
//! decode asks for one frame, and the rest is decoded once the window is shown
//! and the message is on screen (the chat's list draws only the rows in view).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, Context, RenderImage};

use chirpy_core::animation::{Decoded, MAX_FRAMES};

use crate::shell::Shell;

/// A message's pictures: the poster and the whole animation, each once made.
#[derive(Default)]
struct Pictures {
    poster: Option<Arc<RenderImage>>,
    full: Option<Arc<RenderImage>>,
    /// What was asked of the decoder, so each is asked once.
    asked_poster: bool,
    asked_full: bool,
    /// The file could not be decoded; the still picture stands in.
    failed: bool,
}

/// The decoded animations by message id.
#[derive(Default)]
pub(crate) struct Animations {
    by_message: HashMap<String, Pictures>,
}

/// What to draw for an animated message now.
pub(crate) enum Drawn {
    /// Every frame: the element animates it.
    Moving(Arc<RenderImage>),
    /// The poster alone.
    Poster(Arc<RenderImage>),
    /// Nothing decoded yet (or it cannot be): draw the file as a still.
    Still,
}

impl Animations {
    /// What `message` shows, given whether the window is in front.
    pub(crate) fn drawn(&self, message: &str, active: bool) -> Drawn {
        let Some(pictures) = self.by_message.get(message) else {
            return Drawn::Still;
        };
        match (&pictures.full, &pictures.poster) {
            (Some(full), _) if active => Drawn::Moving(full.clone()),
            (_, Some(poster)) => Drawn::Poster(poster.clone()),
            (Some(full), None) => Drawn::Poster(full.clone()),
            _ => Drawn::Still,
        }
    }

    /// Whether a decode of the poster (`full` false) or the animation is due.
    fn due(&mut self, message: &str, full: bool) -> bool {
        let pictures = self.by_message.entry(message.to_string()).or_default();
        if pictures.failed {
            return false;
        }
        let (asked, have) = if full {
            (&mut pictures.asked_full, pictures.full.is_some())
        } else {
            (
                &mut pictures.asked_poster,
                pictures.poster.is_some() || pictures.full.is_some(),
            )
        };
        if *asked || have {
            return false;
        }
        *asked = true;
        true
    }

    /// Lets go of every picture, freeing their atlas space.
    pub(crate) fn clear(&mut self, cx: &mut App) {
        for (_, pictures) in self.by_message.drain() {
            for image in [pictures.poster, pictures.full].into_iter().flatten() {
                cx.drop_image(image, None);
            }
        }
    }
}

/// The core's frames as one GPUI picture that plays them.
pub(crate) fn render_frames(decoded: &Decoded) -> Option<Arc<RenderImage>> {
    let frames: Vec<image::Frame> = decoded
        .frames
        .iter()
        .filter_map(|(frame, delay)| {
            let mut bytes = frame.pixels.to_vec();
            for pixel in bytes.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            let buffer =
                image::RgbaImage::from_raw(frame.width as u32, frame.height as u32, bytes)?;
            let milliseconds = (delay.as_millis() as u32).clamp(20, 10_000);
            Some(image::Frame::from_parts(
                buffer,
                0,
                0,
                image::Delay::from_numer_denom_ms(milliseconds, 1),
            ))
        })
        .collect();
    (!frames.is_empty()).then(|| Arc::new(RenderImage::new(frames)))
}

/// A decoded animation reduced to its poster.
fn poster_of(decoded: &Decoded) -> Decoded {
    Decoded {
        frames: decoded.frames.iter().take(1).cloned().collect(),
    }
}

impl Shell {
    /// The file of a message that moves: a sticker (the phone often leaves its
    /// animated flag out, and a still decodes to one frame) or a GIF.
    fn moving_file(message: &chirpy_core::model::Message) -> Option<&Path> {
        use chirpy_core::model::Content;
        match &message.content {
            Content::Sticker { media, .. } => media.path.as_deref(),
            Content::Video {
                media, gif: true, ..
            } => media.path.as_deref(),
            _ => None,
        }
    }

    /// What `message` shows in place of its file: the animation or its
    /// poster, once decoded.
    pub(crate) fn moving_picture(&self, message: &chirpy_core::model::Message) -> Option<Drawn> {
        Self::moving_file(message)?;
        match self.animations.borrow().drawn(&message.id, self.focused) {
            Drawn::Still => None,
            drawn => Some(drawn),
        }
    }

    /// Starts decoding `message`'s animation if it has one and none is under way.
    pub(crate) fn want_moving(
        &self,
        message: &chirpy_core::model::Message,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = Self::moving_file(message) {
            self.want_animation(&message.id, path, cx);
        }
    }

    /// Asks for `message`'s animation to be decoded from `path` when it is
    /// due: the poster while the window is behind, everything otherwise.
    pub(crate) fn want_animation(&self, message: &str, path: &Path, cx: &mut Context<Self>) {
        let full = self.focused;
        if !self.animations.borrow_mut().due(message, full) {
            return;
        }
        let id = message.to_string();
        let path: PathBuf = path.to_path_buf();
        let limit = if full { MAX_FRAMES } else { 1 };
        let decoding = cx
            .background_executor()
            .spawn(async move { chirpy_core::animation::decode(&path, limit) });
        cx.spawn(async move |this, cx| {
            let decoded = decoding.await;
            this.update(cx, |this, cx| {
                let mut animations = this.animations.borrow_mut();
                let pictures = animations.by_message.entry(id).or_default();
                match decoded.as_ref().and_then(render_frames) {
                    Some(image) if full => {
                        pictures.poster = decoded
                            .as_ref()
                            .map(poster_of)
                            .and_then(|poster| render_frames(&poster));
                        pictures.full = Some(image);
                    }
                    Some(image) => pictures.poster = Some(image),
                    None => pictures.failed = true,
                }
                drop(animations);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const SHORTEST: Duration = Duration::from_millis(20);
    use chirpy_core::image::Rgba;

    fn frame(shade: u8) -> Rgba {
        Rgba::new(2, 2, [shade, shade, shade, 255].repeat(4))
    }

    #[test]
    fn frames_keep_their_order_and_a_floor_on_the_delay() {
        let decoded = Decoded {
            frames: vec![
                (frame(10), Duration::ZERO),
                (frame(200), Duration::from_millis(100)),
            ],
        };
        let image = render_frames(&decoded).expect("pictures");
        assert_eq!(image.frame_count(), 2);
        assert_eq!(Duration::from(image.delay(0)), SHORTEST);
        assert_eq!(Duration::from(image.delay(1)), Duration::from_millis(100));
    }

    #[test]
    fn nothing_decoded_makes_no_picture() {
        assert!(render_frames(&Decoded { frames: vec![] }).is_none());
    }

    #[test]
    fn each_decode_is_asked_once_and_the_poster_is_enough_while_behind() {
        let mut animations = Animations::default();
        assert!(animations.due("a", false));
        assert!(!animations.due("a", false));
        assert!(animations.due("a", true));
        assert!(!animations.due("a", true));
        assert!(matches!(animations.drawn("a", true), Drawn::Still));
    }

    #[test]
    fn a_window_behind_draws_the_poster_not_the_animation() {
        let decoded = Decoded {
            frames: vec![(frame(1), Duration::from_millis(50)); 3],
        };
        let mut animations = Animations::default();
        let pictures = animations.by_message.entry("a".into()).or_default();
        pictures.full = render_frames(&decoded);
        pictures.poster = render_frames(&poster_of(&decoded));
        assert!(matches!(animations.drawn("a", true), Drawn::Moving(_)));
        match animations.drawn("a", false) {
            Drawn::Poster(poster) => assert_eq!(poster.frame_count(), 1),
            _ => panic!("expected the poster"),
        }
    }

    #[test]
    fn the_demo_clip_decodes_to_several_frames() {
        let path = std::env::temp_dir().join("chirpy-animation-test.mp4");
        std::fs::write(&path, crate::showcase::SAMPLE_VIDEO).expect("write");
        let decoded = chirpy_core::animation::decode(&path, 8);
        std::fs::remove_file(&path).ok();
        assert!(decoded.expect("decodes").frames.len() > 1);
    }
}
