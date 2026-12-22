// The window's "draw a frame" hook, for downloads a page's scripts started
// (`fetch` / XHR, inserted scripts, images). A frame delivers what came in;
// with nothing else due the window sleeps until input, so the worker that
// finished has to ring.

use std::sync::{Arc, Mutex, PoisonError};

/// The host's cross-thread hook (`BrowserState::set_navigation_wake`).
pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

/// One document's hook, shared with its workers. They read it when they
/// finish: the window sets it at its first frame, after the start page's
/// scripts have asked for things.
#[derive(Clone, Default)]
pub(crate) struct WakeSlot(Arc<Mutex<Option<Wake>>>);

impl WakeSlot {
    pub(crate) fn set(&self, wake: Option<Wake>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = wake;
    }

    pub(crate) fn ring(&self) {
        let wake = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(wake) = wake {
            wake();
        }
    }
}
