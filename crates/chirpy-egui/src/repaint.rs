//! Adapters from the window's wake handles to the core's [`Waker`].

use crate::wake::Waker;

/// Wakes the shell: a frame for the window if there is one, else the end of
/// the headless loop's sleep.
pub fn shell(waker: &fastframe_shell::Waker) -> Waker {
    let waker = waker.clone();
    Waker::new(move || waker.wake())
}

/// Asks `ctx` for a frame.
pub fn window(ctx: &egui::Context) -> Waker {
    let ctx = ctx.clone();
    Waker::new(move || ctx.request_repaint())
}
