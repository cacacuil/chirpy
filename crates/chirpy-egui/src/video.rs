//! In-app playback for video messages and round video notes.
//!
//! The decoding, the sound and the clock are `chirpy_core::video`, shared
//! with the GPUI window. This is the egui side: the decoded frame in one
//! texture, and the circle a video note is cropped to.

use std::ops::{Deref, DerefMut};
use std::time::Duration;

use egui::{TextureHandle, TextureOptions};

use crate::backend::Waker;
use crate::bitmap::color_image;

pub use chirpy_core::video::{Clock, Notice, State, take_due};

/// Playback state of the video being shown.
#[derive(Clone)]
pub struct Status {
    pub state: State,
    pub position: Duration,
    /// Length of the video, or zero until the file has been read.
    pub total: Duration,
    /// The frame to draw, once one has been decoded.
    pub frame: Option<TextureHandle>,
}

impl Status {
    /// Played fraction, from 0 to 1.
    pub fn fraction(&self) -> f32 {
        if self.total.is_zero() {
            0.0
        } else {
            (self.position.as_secs_f32() / self.total.as_secs_f32()).clamp(0.0, 1.0)
        }
    }
}

/// Plays one video at a time inside its message: the core's player, with
/// its frame uploaded as a texture.
pub struct Player {
    inner: chirpy_core::video::Player,
    texture: Option<TextureHandle>,
    /// The core frame the texture holds.
    uploaded: u64,
}

impl Deref for Player {
    type Target = chirpy_core::video::Player;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for Player {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl Player {
    pub fn new(waker: Waker) -> Self {
        Self {
            inner: chirpy_core::video::Player::new(waker),
            texture: None,
            uploaded: 0,
        }
    }

    /// Re-upload the current frame when the player moves to a new window.
    pub fn attach(&mut self, ctx: &egui::Context) {
        self.texture = None;
        self.uploaded = 0;
        self.upload(ctx);
    }

    fn upload(&mut self, ctx: &egui::Context) {
        let Some(message) = self.inner.message().map(str::to_owned) else {
            self.texture = None;
            self.uploaded = 0;
            return;
        };
        let Some(status) = self.inner.status(&message) else {
            return;
        };
        let Some(frame) = status.frame.filter(|_| status.serial != self.uploaded) else {
            return;
        };
        let image = std::sync::Arc::new(color_image(&frame));
        match &mut self.texture {
            Some(texture) => texture.set(image, TextureOptions::LINEAR),
            None => {
                self.texture = Some(ctx.load_texture("video-frame", image, TextureOptions::LINEAR))
            }
        }
        self.uploaded = status.serial;
    }

    /// Playback state for `message`, if its video is the one loaded.
    pub fn status(&self, message: &str) -> Option<Status> {
        let status = self.inner.status(message)?;
        Some(Status {
            state: status.state,
            position: status.position,
            total: status.total,
            frame: self.texture.clone(),
        })
    }

    /// Takes decoded frames, shows the one that is due, and schedules the
    /// next repaint while the video plays.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Notice> {
        let poll = self.inner.poll();
        self.upload(ctx);
        match poll.repaint {
            Some(after) if after.is_zero() => ctx.request_repaint(),
            Some(after) => ctx.request_repaint_after(after),
            None => {}
        }
        poll.notice
    }
}

/// A video's frames in order, for the demo's call tiles.
#[cfg(any(test, feature = "demo"))]
pub(crate) struct Frames {
    inner: chirpy_core::video::Frames,
    /// The movie's length, once the file has been read.
    pub length: Option<Duration>,
}

#[cfg(any(test, feature = "demo"))]
impl Frames {
    /// Starts decoding `path` from its beginning, at most `side` pixels on
    /// its longest side.
    pub(crate) fn open(path: &std::path::Path, side: u32) -> Self {
        Self {
            inner: chirpy_core::video::Frames::open(path, side),
            length: None,
        }
    }
}

#[cfg(any(test, feature = "demo"))]
impl Iterator for Frames {
    type Item = (Duration, egui::ColorImage);

    fn next(&mut self) -> Option<Self::Item> {
        let (at, image) = self.inner.next()?;
        self.length = self.inner.length;
        Some((at, color_image(&image)))
    }
}

/// The part of a `width` by `height` picture that fills a circle: its
/// centred square, in texture coordinates.
pub fn square_uv(width: f32, height: f32) -> egui::Rect {
    if width <= 0.0 || height <= 0.0 {
        return egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    }
    let side = width.min(height);
    let (u, v) = (side / width, side / height);
    egui::Rect::from_min_max(
        egui::pos2((1.0 - u) / 2.0, (1.0 - v) / 2.0),
        egui::pos2((1.0 + u) / 2.0, (1.0 + v) / 2.0),
    )
}

/// Points along a circle from twelve o'clock clockwise, covering `fraction`
/// of it: the progress ring around a video note.
pub fn arc(center: egui::Pos2, radius: f32, fraction: f32) -> Vec<egui::Pos2> {
    let fraction = fraction.clamp(0.0, 1.0);
    // About one point every three degrees.
    let steps = ((fraction * 120.0).ceil() as usize).max(1);
    (0..=steps)
        .map(|step| {
            let angle = std::f32::consts::TAU * fraction * step as f32 / steps as f32;
            egui::pos2(
                center.x + radius * angle.sin(),
                center.y - radius * angle.cos(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/video/sample.mp4"
    );

    #[test]
    fn attaching_a_window_reuploads_the_current_video_frame() {
        let old_ctx = egui::Context::default();
        let mut player = Player::new(Waker::default());
        player.silence();
        player.toggle("clip", std::path::Path::new(SAMPLE));
        let started = std::time::Instant::now();
        while player
            .status("clip")
            .and_then(|status| status.frame)
            .is_none()
        {
            assert!(started.elapsed() < Duration::from_secs(5), "no frame");
            player.saw("clip");
            player.poll(&old_ctx);
            std::thread::sleep(Duration::from_millis(10));
        }
        let before = player.status("clip").unwrap().frame.unwrap();
        let new_ctx = egui::Context::default();
        player.attach(&new_ctx);
        let after = player
            .status("clip")
            .unwrap()
            .frame
            .expect("frame reuploaded");
        assert_eq!(after.resolution(), before.resolution());
        assert!(new_ctx.tex_manager().read().meta(after.id()).is_some());
    }

    #[test]
    fn square_uv_crops_the_middle() {
        let wide = square_uv(1280.0, 720.0);
        assert!((wide.min.x - 0.21875).abs() < 1e-5);
        assert!((wide.max.x - 0.78125).abs() < 1e-5);
        assert_eq!((wide.min.y, wide.max.y), (0.0, 1.0));
        let tall = square_uv(480.0, 640.0);
        assert_eq!((tall.min.x, tall.max.x), (0.0, 1.0));
        assert!((tall.min.y - 0.125).abs() < 1e-5);
        let square = square_uv(400.0, 400.0);
        assert_eq!(
            square,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0))
        );
    }

    #[test]
    fn arc_runs_clockwise_from_the_top() {
        let center = egui::pos2(100.0, 100.0);
        let quarter = arc(center, 50.0, 0.25);
        let first = quarter[0];
        let last = *quarter.last().unwrap();
        assert!((first - egui::pos2(100.0, 50.0)).length() < 1e-3);
        assert!((last - egui::pos2(150.0, 100.0)).length() < 1e-3);
        assert!(
            quarter
                .iter()
                .all(|point| ((*point - center).length() - 50.0).abs() < 1e-3)
        );
        let full = arc(center, 50.0, 1.0);
        assert!((*full.last().unwrap() - full[0]).length() < 1e-3);
    }
}
