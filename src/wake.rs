//! How the core tells its host that something new is waiting.
//!
//! Workers, decoders and players run on threads of their own. Each event they
//! queue calls [`Waker::wake`], and the host decides what waking means: a
//! window asks for a frame, a headless loop ends its sleep, a test does
//! nothing. The core never knows which interface, if any, is listening.

use std::fmt;
use std::sync::Arc;

/// Something the core calls when it has news for its host.
///
/// Called from any thread, often many times in a row; it must return quickly
/// and never block on the interface.
pub trait Notify: Send + Sync {
    /// Asks the host to look at the core's queues soon.
    fn wake(&self);
}

impl<F: Fn() + Send + Sync> Notify for F {
    fn wake(&self) {
        self()
    }
}

/// A cheap, cloneable handle to the host's [`Notify`]. The default wakes no
/// one, for tests and for work nobody watches.
#[derive(Clone, Default)]
pub struct Waker(Option<Arc<dyn Notify>>);

impl Waker {
    /// Wakes `target` from now on.
    pub fn new(target: impl Notify + 'static) -> Self {
        Self(Some(Arc::new(target)))
    }

    /// Wakes the host, if there is one.
    pub fn wake(&self) {
        if let Some(target) = &self.0 {
            target.wake();
        }
    }
}

impl fmt::Debug for Waker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Waker")
            .field("attached", &self.0.is_some())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn a_waker_calls_its_target_and_the_default_calls_nothing() {
        Waker::default().wake();
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let waker = Waker::new(move || {
            seen.fetch_add(1, Ordering::Relaxed);
        });
        waker.clone().wake();
        waker.wake();
        assert_eq!(count.load(Ordering::Relaxed), 2);
    }
}
