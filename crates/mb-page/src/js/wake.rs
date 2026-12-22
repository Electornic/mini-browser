// The window's "draw a frame" hook, for workers that load something: a
// navigation, a frame's document, a page's images, and the downloads its
// scripts started (`fetch` / XHR, inserted scripts, images). A frame
// delivers what came in; with nothing else due the window sleeps until
// input, so the worker that finished has to ring.

use std::sync::{Arc, Mutex, PoisonError};

/// The host's cross-thread hook (`BrowserState::set_navigation_wake`).
pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

/// A hook, shared with the workers. They read it when they finish: the
/// window sets it at its first frame, after the start page has asked for
/// things. A browser has one, shared with its frames' pages; each
/// document's runtime has its own, which rings the browser's
/// ([`Self::forward`]).
#[derive(Clone, Default)]
pub(crate) struct WakeSlot(Arc<Mutex<Option<Wake>>>);

impl WakeSlot {
    pub(crate) fn set(&self, wake: Wake) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(wake);
    }

    pub(crate) fn get(&self) -> Option<Wake> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(crate) fn is_set(&self) -> bool {
        self.get().is_some()
    }

    pub(crate) fn ring(&self) {
        if let Some(wake) = self.get() {
            wake();
        }
    }

    /// A hook that rings whatever is in this slot by then.
    pub(crate) fn forward(&self) -> Wake {
        let slot = self.clone();
        Arc::new(move || slot.ring())
    }
}

impl std::fmt::Debug for WakeSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WakeSlot(set: {})", self.is_set())
    }
}
