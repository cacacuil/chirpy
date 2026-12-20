//! The interface zoom. GPUI lays out in `Pixels` and every size here is a
//! `px(..)`, so the zoom lives in `px` itself: this module's [`px`] is
//! GPUI's, times the zoom in use. Files that size anything import it in place
//! of GPUI's. GPUI's own is kept where a number really is a point of the
//! desktop: the window's size and place.
//!
//! The zoom is process-wide (one window), set by `Shell` from the
//! preferences and by the keyboard, and read while a frame is built. The
//! window's rem size follows it, which scales what gpui-component sizes in
//! rems.

use std::sync::atomic::{AtomicU32, Ordering};

use gpui::Pixels;

/// The smallest zoom.
pub const MIN: f32 = 0.6;
/// The largest zoom.
pub const MAX: f32 = 2.0;
/// What one step of the keyboard or the buttons changes it by.
pub const STEP: f32 = 0.1;
/// GPUI's default size of an em, in points.
const REM: f32 = 16.;

/// The zoom as bits of an `f32`.
static ZOOM: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// The zoom in use: 1.0 is the design's size.
pub fn zoom() -> f32 {
    f32::from_bits(ZOOM.load(Ordering::Relaxed))
}

/// Puts `zoom` in use, kept inside its limits.
pub fn set(zoom: f32) {
    ZOOM.store(clamp(zoom).to_bits(), Ordering::Relaxed);
}

/// `zoom` as a stored or typed value may be: a number between the limits,
/// to the nearest hundredth. Nonsense is no zoom.
pub fn clamp(zoom: f32) -> f32 {
    if zoom.is_finite() {
        ((zoom.clamp(MIN, MAX)) * 100.).round() / 100.
    } else {
        1.
    }
}

/// One step from `zoom`, up for positive `steps`, to the nearest tenth so
/// repeated steps never drift.
pub fn stepped(zoom: f32, steps: i32) -> f32 {
    clamp(((zoom / STEP).round() + steps as f32) * STEP)
}

/// A size of the design, in the zoom in use.
pub fn px(points: f32) -> Pixels {
    gpui::px(points * zoom())
}

/// A length on screen as the design's points, undoing the zoom: what a
/// remembered size is stored as.
pub fn points(length: Pixels) -> f32 {
    f32::from(length) / zoom()
}

/// The window's em, for what is sized in rems.
pub fn rem() -> Pixels {
    gpui::px(REM * zoom())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_stay_on_the_tenths_and_inside_the_limits() {
        assert_eq!(stepped(1., 1), 1.1);
        assert_eq!(stepped(1., -1), 0.9);
        let mut zoom = 1.;
        for _ in 0..30 {
            zoom = stepped(zoom, 1);
        }
        assert_eq!(zoom, MAX);
        for _ in 0..30 {
            zoom = stepped(zoom, -1);
        }
        assert_eq!(zoom, MIN);
        // A stored value that is not on the grid still moves by a whole step.
        assert_eq!(stepped(1.04, 1), 1.1);
    }

    /// The shortcuts the shell binds for the zoom are keystrokes GPUI reads
    /// (a binding it cannot read panics when the window opens).
    #[test]
    fn the_zoom_shortcuts_are_keystrokes() {
        for keys in [
            "ctrl-=",
            "ctrl-+",
            "ctrl-shift-=",
            "ctrl--",
            "ctrl-0",
            "cmd-=",
            "cmd-+",
            "cmd-shift-=",
            "cmd--",
            "cmd-0",
        ] {
            assert!(gpui::Keystroke::parse(keys).is_ok(), "{keys}");
        }
    }

    #[test]
    fn a_stored_zoom_is_made_sane() {
        assert_eq!(clamp(f32::NAN), 1.);
        assert_eq!(clamp(f32::INFINITY), 1.);
        assert_eq!(clamp(9.), MAX);
        assert_eq!(clamp(0.), MIN);
        assert_eq!(clamp(1.25), 1.25);
    }
}
