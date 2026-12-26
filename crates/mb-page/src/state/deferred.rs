// Images and the favicon after the first paint (compat round 7 4b).
//
// A window's navigation used to wait for every image before it showed
// anything: with a real round trip per request batch the first paint of
// daum or enwiki came seconds late, most of it images that only fill in
// boxes. With `progressive_load` on (the shell turns it on) a load leaves
// them out (`LoadOptions::defer_images`) and lands as soon as the sheets,
// fonts and scripts are in; this module fetches the images on a worker
// right after the landing and folds them in on the first frame after they
// arrive (one relayout — an image without a size attribute takes its
// size then, as in a browser that paints before its images).
//
// Everything that observes a page (tests, the agent, the corpus probe)
// leaves `progressive_load` off and sees the images in its first frame,
// as before. An agent's page in a window has it off while a call of the
// agent's runs (`set_waits`).

use super::*;
use crate::async_runtime;
use crate::navigation::{Deferred, LoadOptions};

/// A worker fetching a landed document's deferred images.
#[derive(Debug)]
pub(super) struct PendingImages {
    /// The document they belong to (`document_generation`): a navigation
    /// before they arrive drops them.
    generation: u64,
    receiver: mpsc::Receiver<DeferredResources>,
    /// The image URLs asked for (the ones that don't come back failed).
    urls: Vec<String>,
}

#[derive(Debug)]
struct DeferredResources {
    images: Vec<resource::LoadedImage>,
    favicon: Option<resource::LoadedImage>,
}

impl BrowserState {
    /// Paint a navigation before its images arrive (compat round 7 4b) —
    /// for a window. Off by default: observers see images in the first
    /// frame.
    pub fn set_progressive_load(&mut self, on: bool) {
        self.progressive_load = on;
    }

    /// Whether the page's thread stands still for what the page asks for (its
    /// images, `fetch`, scripts, frames), or takes it in as it comes. From now
    /// on, for what is on its way, too.
    pub fn set_waits(&mut self, waits: bool) {
        self.progressive_load = !waits;
        if !self.is_embedded() {
            self.js.set_wait_for_downloads(waits);
        }
        for page in self.frames.pages_mut() {
            page.set_waits(waits);
        }
    }

    /// How this browser's navigations load.
    pub(super) fn load_options(&self) -> LoadOptions {
        LoadOptions {
            defer_images: self.progressive_load,
            viewport: crate::css::media::MediaContext::new(
                self.script_viewport.0,
                self.script_viewport.1,
            ),
            skip_scripts: false,
            skip_fonts: false,
            skip_local_fonts: !self.system_fonts,
        }
    }

    /// Fetch what the landed load left out, on a worker.
    pub(super) fn start_deferred_loads(&mut self, deferred: Deferred) {
        self.pending_images = None;
        if deferred.is_empty() {
            return;
        }
        let urls = deferred.images.iter().map(|u| u.to_string()).collect();
        let (sender, receiver) = mpsc::channel();
        let wake = self.session.wake().clone();
        async_runtime::handle().spawn_blocking(move || {
            let (images, favicon) = std::thread::scope(|scope| {
                let favicon =
                    scope.spawn(|| deferred.favicon.as_ref().and_then(resource::fetch_favicon));
                let images = resource::fetch_images(&deferred.images);
                (images, favicon.join().ok().flatten())
            });
            let _ = sender.send(DeferredResources { images, favicon });
            wake.ring();
        });
        self.pending_images = Some(PendingImages {
            generation: self.document_generation(),
            receiver,
            urls,
        });
    }

    /// Fold arrived images into the page (top of every frame): the next
    /// view is rebuilt with them.
    pub(super) fn poll_deferred_loads(&mut self) {
        let Some(pending) = self.pending_images.as_ref() else {
            return;
        };
        let arrived = match pending.receiver.try_recv() {
            Ok(arrived) => arrived,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending_images = None;
                return;
            }
        };
        let current = pending.generation == self.document_generation();
        let Some(pending) = self.pending_images.take() else {
            return;
        };
        if !current {
            return;
        }
        // The page's `<img>`s waiting on these fire `load` / `error` at
        // the next drain (`js/images.rs`).
        self.js
            .external_images_arrived(&pending.urls, &arrived.images);
        if !arrived.images.is_empty() {
            for image in arrived.images {
                self.images.insert(image.url.to_string(), image);
            }
            self.cached_view = None;
        }
        if arrived.favicon.is_some() {
            self.favicon = arrived.favicon;
        }
    }

    /// Images are still on their way.
    pub fn has_deferred_loads(&self) -> bool {
        self.pending_images.is_some()
    }
}
