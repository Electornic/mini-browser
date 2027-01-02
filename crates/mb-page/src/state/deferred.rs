// Images and the favicon after the first paint (compat round 7 4b).
//
// A window's navigation used to wait for every image before it showed
// anything: with a real round trip per request batch the first paint of
// daum or enwiki came seconds late, most of it images that only fill in
// boxes. With `progressive_load` on (the shell turns it on) a load leaves
// them out (`LoadOptions::defer_images`) and lands as soon as the sheets,
// fonts and scripts are in; this module fetches the images on a worker
// right after the landing and folds them in on the first frame after they
// arrive (a relayout — an image without a size attribute takes its size
// then, as in a browser that paints before its images). They come a few
// times, not once: one that takes its time doesn't hold the others back, and
// a hundred that come one by one are not a hundred relayouts.
//
// Everything that observes a page (tests, the agent, the corpus probe)
// leaves `progressive_load` off and sees the images in its first frame,
// as before. An agent's page in a window has it off while a call of the
// agent's runs (`set_waits`).

use std::time::{Duration, Instant};

use super::*;
use crate::async_runtime;
use crate::navigation::{Deferred, LoadOptions};

/// A worker fetching a landed document's deferred images.
#[derive(Debug)]
pub(super) struct PendingImages {
    /// The document they belong to (`document_generation`): a navigation
    /// before they arrive drops them.
    generation: u64,
    receiver: mpsc::Receiver<Arrived>,
    /// The image URLs still out.
    urls: Vec<String>,
    /// The favicon's, as long as it is.
    favicon: Option<net::Url>,
}

/// What came since the last time.
#[derive(Debug, Default)]
struct Arrived {
    /// Every image answered for; those not in `images` failed.
    urls: Vec<String>,
    images: Vec<resource::LoadedImage>,
    favicon: Option<resource::LoadedImage>,
    /// The favicon was answered for.
    favicon_came: bool,
}

enum One {
    Image(String, Option<resource::LoadedImage>),
    Favicon(Option<resource::LoadedImage>),
}

/// How long after the first image of a group the others may take to come with
/// it; twice as long for every next group, up to [`LAST_GROUP`].
const FIRST_GROUP: Duration = Duration::from_millis(200);
const LAST_GROUP: Duration = Duration::from_secs(3);

/// Pass on what comes in `ones` in groups, until all of it has or `tell` says
/// that nobody listens.
fn group(ones: &mpsc::Receiver<One>, mut tell: impl FnMut(Arrived) -> bool) {
    let mut patience = FIRST_GROUP;
    while let Ok(first) = ones.recv() {
        let until = Instant::now() + patience;
        let mut arrived = Arrived::default();
        let mut next = Some(first);
        while let Some(one) = next {
            match one {
                One::Image(url, image) => {
                    arrived.urls.push(url);
                    arrived.images.extend(image);
                }
                One::Favicon(icon) => {
                    arrived.favicon = icon;
                    arrived.favicon_came = true;
                }
            }
            let left = until.saturating_duration_since(Instant::now());
            next = ones.recv_timeout(left).ok();
        }
        if !tell(arrived) {
            return;
        }
        patience = (patience * 2).min(LAST_GROUP);
    }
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
        let favicon = deferred.favicon.clone();
        let (sender, receiver) = mpsc::channel();
        let wake = self.session.wake().clone();
        async_runtime::handle().spawn_blocking(move || {
            let (tell, ones) = mpsc::channel();
            let pictures = tell.clone();
            std::thread::spawn(move || {
                resource::fetch_each(&deferred.images, resource::load_image, |index, image| {
                    let _ = pictures.send(One::Image(deferred.images[index].to_string(), image));
                });
            });
            if let Some(url) = deferred.favicon {
                let tell = tell.clone();
                std::thread::spawn(move || {
                    let _ = tell.send(One::Favicon(resource::fetch_favicon(&url)));
                });
            }
            drop(tell);
            group(&ones, |arrived| {
                let heard = sender.send(arrived).is_ok();
                wake.ring();
                heard
            });
            drop(sender);
            wake.ring();
        });
        self.pending_images = Some(PendingImages {
            generation: self.document_generation(),
            receiver,
            urls,
            favicon,
        });
    }

    /// What of those is still out, for a page that is left: it asks again when
    /// it is back.
    pub(super) fn still_due(&self) -> Deferred {
        let pending = self.pending_images.as_ref();
        let pending = pending.filter(|one| one.generation == self.document_generation());
        pending.map_or_else(Deferred::default, |pending| Deferred {
            images: pending
                .urls
                .iter()
                .filter_map(|url| net::Url::parse(url).ok())
                .collect(),
            favicon: pending.favicon.clone(),
        })
    }

    /// Fold arrived images into the page (top of every frame): the next
    /// view is rebuilt with them.
    pub(super) fn poll_deferred_loads(&mut self) {
        let Some(mut pending) = self.pending_images.take() else {
            return;
        };
        if pending.generation != self.document_generation() {
            return;
        }
        loop {
            match pending.receiver.try_recv() {
                Ok(arrived) => {
                    pending.urls.retain(|url| !arrived.urls.contains(url));
                    if arrived.favicon_came {
                        pending.favicon = None;
                    }
                    self.take_in(arrived);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.pending_images = Some(pending);
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        }
        // (One whose thread died never answered.)
        if !pending.urls.is_empty() {
            self.js.external_images_arrived(&pending.urls, &[]);
        }
    }

    fn take_in(&mut self, arrived: Arrived) {
        // The page's `<img>`s waiting on these fire `load` / `error` at
        // the next drain (`js/images.rs`).
        self.js
            .external_images_arrived(&arrived.urls, &arrived.images);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn came(url: &str) -> One {
        One::Image(url.into(), None)
    }

    #[test]
    fn a_slow_image_holds_back_none_that_came_before_it() {
        let (tell, ones) = mpsc::channel();
        let (sender, groups) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            group(&ones, |arrived| sender.send(arrived.urls).is_ok());
        });
        for url in ["a", "b", "c"] {
            tell.send(came(url)).unwrap();
        }
        // The fourth is still out.
        let patience = Duration::from_secs(10);
        assert_eq!(groups.recv_timeout(patience).unwrap(), ["a", "b", "c"]);
        let start = Instant::now();
        tell.send(came("slow")).unwrap();
        drop(tell);
        assert_eq!(groups.recv_timeout(patience).unwrap(), ["slow"]);
        // The last of them waits for no other.
        assert!(start.elapsed() < FIRST_GROUP, "{:?}", start.elapsed());
        worker.join().unwrap();
    }

    #[test]
    fn images_that_come_one_by_one_come_in_a_few_groups() {
        let (tell, ones) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            for i in 0..50 {
                tell.send(came(&i.to_string())).unwrap();
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let mut groups = Vec::new();
        group(&ones, |arrived| {
            groups.push(arrived.urls.len());
            true
        });
        worker.join().unwrap();
        assert_eq!(groups.iter().sum::<usize>(), 50);
        assert!(groups.len() <= 3, "{groups:?}");
    }
}
