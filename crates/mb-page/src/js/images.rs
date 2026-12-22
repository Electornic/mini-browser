// `<img>` loading as scripts see it: `load` / `error`, `complete`,
// `naturalWidth` / `naturalHeight`, `currentSrc`, `decode()`.
//
// The navigation fetches the images the parsed document names
// (`resource::image_urls_to_load`), and the view paints from the host's
// image map. Nothing told the page: no `load` ever fired at an `<img>`, and
// a `src` a script set later was never fetched. Lazy loaders wait for that
// `load` (yna's sets `opacity: 0` until it comes — compat round 7 corpus,
// docs/gotchas/paint.md), and preloaders do `new Image()` + `onload`.
//
// Here each `<img>` (connected or not — `new Image()` loads too) has a
// request: its `src` resolved the way the painter resolves it
// (`display_list::img_command` — so the image lands under the key the view
// reads). The arena is append-only within a document
// (`Document::slot_count`), so a scan only reads new slots for new
// `<img>`s and re-reads the `src` of the ones it knows — and only when the
// document revision moved. A request whose image is known (the
// navigation's, or one fetched before) settles at once; an unknown one is
// fetched on a worker (`net::load_image`, the navigation's loader — at most
// `MAX_DYNAMIC_IMAGES` per document). The image goes back to the host
// (`JsRuntime::take_arrived_images` → `BrowserState::images`), and the
// element's `load` / `error` fires as a task from `drain_pending_jobs`.
//
// Timing: a request may start while the document's scripts run, but its
// event waits until parsing is over (`open_events`, after
// `DOMContentLoaded`) — a document `<img>`'s `load` then reaches listeners
// that a later script added, and they all fire before the window's `load`
// (`BrowserState::finish_load`). The probe, the agent and tests wait for
// downloads (`wait_for_downloads`, as for `fetch()` — `requests.rs`); the
// shell delivers what has arrived and keeps drawing frames meanwhile, and
// its window `load` does not wait for images.
//
// A progressive load (the shell — `state/deferred.rs`) fetches the
// document's images itself after the first paint: those URLs are
// `external` here until the host reports them (`external_arrived`), so they
// are not fetched twice.
//
// The source is the painter's (`image_source::img_source`): a `srcset`
// candidate for the viewport, else `src`. A `data:` one is decoded here
// for its size and events; paint and layout decode it themselves
// (`image_source::data_image` — the image map holds fetched pictures only).
//
// Approximations: `<picture>` is not read (neither does the painter);
// setting `src` to the value it already has does not start a new request.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use rquickjs::{Ctx, Result, convert::List, prelude::Func};

use super::console::{self, ConsoleBuffer};
use super::platform::SharedViewport;
use crate::canvas2d::picture::Source;
use crate::css::media::MediaContext;
use crate::dom::{AttrMap, Document, NodeId};
use crate::image_source::{self, is_data_url};
use crate::net;
use crate::resource::LoadedImage;
use crate::state::policy;

/// Image fetches one document's scripts may start (compat round 5 공통
/// 규칙 — a page that sets `src` forever stops here; the rest get `error`).
pub(crate) const MAX_DYNAMIC_IMAGES: usize = 2_000;

/// What became of one image URL.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Outcome {
    /// Decoded; its natural size in CSS px.
    Loaded {
        width: f32,
        height: f32,
    },
    Broken,
}

/// What an `<img>`'s `src` asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Request {
    /// No `src` attribute: nothing to load, no event.
    None,
    /// Empty, or doesn't resolve to anything fetchable: `error`.
    Invalid,
    /// The image-map key (absolute URL, or the `data:` URL itself).
    Url(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    /// No request (`complete` is true, nothing fires).
    Unavailable,
    Pending,
    Done(Outcome),
}

struct NodeImage {
    request: Request,
    /// The source's `srcset` density: `naturalWidth` is the picture's over
    /// it (a `2x` candidate reports half its pixels).
    density: f32,
    state: State,
    /// Which request this is (counts up per document): a `decode()` is
    /// bound to the request it was called on.
    generation: u32,
}

/// A task for the element's scripts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ImageTask {
    /// Request `generation` ended: `load` (`ok`) or `error`, then its
    /// `decode()`s settle.
    Settled {
        node: u32,
        ok: bool,
        generation: u32,
    },
    /// Request `generation` was replaced or dropped while loading: its
    /// `decode()`s reject. No event (HTML aborts it).
    Superseded { node: u32, generation: u32 },
}

impl ImageTask {
    fn is_settled_for(&self, raw: u32) -> bool {
        matches!(self, ImageTask::Settled { node, .. } if *node == raw)
    }
}

/// A download on a worker: the decoded image (`None` = failed). A `data:`
/// URL comes back as its size only.
enum Fetched {
    Image(Box<LoadedImage>),
    Size(f32, f32),
    Failed,
}

struct Fetch {
    key: String,
    receiver: mpsc::Receiver<Fetched>,
}

/// An `<img>` as a source of pixels.
pub(super) enum Drawable {
    /// Still loading, or nothing to load: a call draws nothing.
    NotYet,
    Broken,
    Ready(Source),
}

/// One document's image requests (lives in its `JsRuntime`).
pub(crate) struct ImageLoads {
    known: HashMap<String, Outcome>,
    /// The fetched pictures by key, for `drawImage` (the pixels are shared
    /// with the host's map).
    pictures: HashMap<String, LoadedImage>,
    /// Being fetched by the host (a progressive load's deferred images).
    external: HashSet<String>,
    fetches: VecDeque<Fetch>,
    nodes: HashMap<u32, NodeImage>,
    /// Every `<img>` seen, in arena order (dead ones drop at the scan).
    imgs: Vec<u32>,
    /// Arena slots already looked at.
    scanned: usize,
    /// The document revision and viewport of the last scan (a resize can
    /// change a `srcset` pick).
    seen: Option<(u64, MediaContext)>,
    /// `load` (true) / `error` waiting for their task.
    events: VecDeque<ImageTask>,
    next_generation: u32,
    /// Parsing is over: events may fire.
    events_open: bool,
    /// Fetched images for the host's map, under the view's key.
    arrived: Vec<(String, LoadedImage)>,
    started: usize,
    cap_reported: bool,
    console: ConsoleBuffer,
    /// Called from a worker when its download is in (the window's wake —
    /// a shell frame then delivers it; `BrowserState::set_navigation_wake`).
    wake: Option<Wake>,
}

/// The host's cross-thread "draw a frame" hook.
pub(crate) type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;

pub(crate) type SharedImageLoads = Rc<RefCell<ImageLoads>>;

impl ImageLoads {
    pub(crate) fn new(console: ConsoleBuffer) -> Self {
        Self {
            known: HashMap::new(),
            pictures: HashMap::new(),
            external: HashSet::new(),
            fetches: VecDeque::new(),
            nodes: HashMap::new(),
            imgs: Vec::new(),
            scanned: 0,
            seen: None,
            events: VecDeque::new(),
            next_generation: 0,
            events_open: false,
            arrived: Vec::new(),
            started: 0,
            cap_reported: false,
            console,
            wake: None,
        }
    }

    pub(crate) fn set_wake(&mut self, wake: Option<Wake>) {
        self.wake = wake;
    }

    /// Downloads in flight.
    pub(crate) fn has_downloads(&self) -> bool {
        !self.fetches.is_empty()
    }

    /// The host's images (the navigation's, a history entry's): known.
    pub(crate) fn seed<'a>(
        &mut self,
        images: impl IntoIterator<Item = (&'a String, &'a LoadedImage)>,
    ) {
        for (key, image) in images {
            let (width, height) = image.natural_size();
            self.known
                .insert(key.clone(), Outcome::Loaded { width, height });
            self.pictures.insert(key.clone(), image.clone());
        }
    }

    /// URLs the host is fetching itself (`external_arrived` settles them).
    pub(crate) fn expect_external(&mut self, urls: impl IntoIterator<Item = String>) {
        for url in urls {
            if !self.known.contains_key(&url) {
                self.external.insert(url);
            }
        }
    }

    /// The host's own fetch of `attempted` ended with `loaded` (the rest
    /// failed).
    pub(crate) fn external_arrived(&mut self, attempted: &[String], loaded: &[LoadedImage]) {
        let by_key: HashMap<String, &LoadedImage> =
            loaded.iter().map(|i| (i.url.to_string(), i)).collect();
        for key in attempted {
            if !self.external.remove(key) {
                continue;
            }
            let outcome = match by_key.get(key) {
                Some(image) => {
                    let (width, height) = image.natural_size();
                    self.pictures.insert(key.clone(), (*image).clone());
                    Outcome::Loaded { width, height }
                }
                None => Outcome::Broken,
            };
            self.known.insert(key.clone(), outcome);
        }
        self.settle_pending();
    }

    pub(crate) fn open_events(&mut self) {
        self.events_open = true;
    }

    /// Downloads in flight, or events waiting to fire.
    pub(crate) fn has_work(&self) -> bool {
        !self.fetches.is_empty() || (self.events_open && !self.events.is_empty())
    }

    /// Find new `<img>`s and source changes since the last look.
    pub(crate) fn refresh(
        &mut self,
        document: &Document,
        base: Option<&net::Url>,
        viewport: &MediaContext,
    ) {
        let seen = (document.revision(), *viewport);
        if self.seen == Some(seen) {
            return;
        }
        self.seen = Some(seen);
        for raw in self.scanned..document.slot_count() {
            let id = NodeId::from_raw(raw as u32);
            if is_img(document, id) {
                self.imgs.push(raw as u32);
            }
        }
        self.scanned = document.slot_count();
        let mut imgs = std::mem::take(&mut self.imgs);
        imgs.retain(|&raw| {
            if is_img(document, NodeId::from_raw(raw)) {
                true
            } else {
                self.nodes.remove(&raw);
                self.events.retain(|task| !task.is_settled_for(raw));
                false
            }
        });
        for &raw in &imgs {
            self.update(document, base, viewport, raw);
        }
        self.imgs = imgs;
    }

    /// Bring one `<img>`'s request up to date with its source (the scan,
    /// and a script reading `complete` & co. right after setting `src`).
    pub(crate) fn update(
        &mut self,
        document: &Document,
        base: Option<&net::Url>,
        viewport: &MediaContext,
        raw: u32,
    ) {
        let id = NodeId::from_raw(raw);
        let Some(element) = document.element_data(id) else {
            return;
        };
        // A `<template>`'s content is inert: no request until its nodes
        // move out (they keep their ids — the next scan starts one).
        if document
            .tree_root(id)
            .is_some_and(|root| document.is_template_content(root))
        {
            self.drop_request(raw);
            return;
        }
        let (request, density) = request_of(&element.attributes, base, viewport);
        if let Some(node) = self.nodes.get_mut(&raw)
            && node.request == request
        {
            node.density = density;
            return;
        }
        // A new request replaces the old one: an event the old one queued
        // and hasn't fired is dropped (HTML aborts it).
        self.drop_request(raw);
        self.next_generation = self.next_generation.wrapping_add(1);
        let generation = self.next_generation;
        let state = match &request {
            Request::None => State::Unavailable,
            Request::Invalid => State::Done(Outcome::Broken),
            Request::Url(key) => match self.known.get(key) {
                Some(&outcome) => State::Done(outcome),
                None => {
                    let underway =
                        self.external.contains(key) || self.fetches.iter().any(|f| &f.key == key);
                    if underway || self.start_fetch(key) {
                        State::Pending
                    } else {
                        State::Done(Outcome::Broken)
                    }
                }
            },
        };
        if let State::Done(outcome) = state {
            self.events.push_back(ImageTask::Settled {
                node: raw,
                ok: matches!(outcome, Outcome::Loaded { .. }),
                generation,
            });
        }
        self.nodes.insert(
            raw,
            NodeImage {
                request,
                density,
                state,
                generation,
            },
        );
    }

    /// Forget `raw`'s request: its unfired event goes, and a request still
    /// loading tells its `decode()`s.
    fn drop_request(&mut self, raw: u32) {
        let Some(old) = self.nodes.remove(&raw) else {
            return;
        };
        self.events.retain(|task| !task.is_settled_for(raw));
        if old.state == State::Pending {
            self.events.push_back(ImageTask::Superseded {
                node: raw,
                generation: old.generation,
            });
        }
    }

    /// Start downloading `key` on a worker; `false` past the cap.
    fn start_fetch(&mut self, key: &str) -> bool {
        if self.started >= MAX_DYNAMIC_IMAGES {
            if !self.cap_reported {
                self.cap_reported = true;
                let text = format!(
                    "more than {MAX_DYNAMIC_IMAGES} image loads in this document; the rest fail"
                );
                eprintln!("[console.warn] {text}");
                console::push(&self.console, "warn", text);
            }
            return false;
        }
        self.started += 1;
        let (sender, receiver) = mpsc::channel();
        let target = key.to_string();
        let wake = self.wake.clone();
        crate::async_runtime::handle().spawn_blocking(move || {
            let _ = sender.send(fetch(&target));
            if let Some(wake) = wake {
                wake();
            }
        });
        self.fetches.push_back(Fetch {
            key: key.to_string(),
            receiver,
        });
        true
    }

    /// [`Self::poll`], waiting up to `patience` in all.
    pub(crate) fn poll_within(&mut self, patience: Duration) {
        let started = Instant::now();
        let mut done = Vec::new();
        self.fetches.retain(|fetch| {
            let left = patience.saturating_sub(started.elapsed());
            match fetch.receiver.recv_timeout(left) {
                Ok(result) => {
                    done.push((fetch.key.clone(), result));
                    false
                }
                Err(mpsc::RecvTimeoutError::Timeout) => true,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    done.push((fetch.key.clone(), Fetched::Failed));
                    false
                }
            }
        });
        self.take_in(done);
    }

    /// Take finished downloads: every one, waiting (`wait`), or the ones
    /// that are in. Their elements' events queue.
    pub(crate) fn poll(&mut self, wait: bool) {
        if self.fetches.is_empty() {
            return;
        }
        let mut done = Vec::new();
        if wait {
            while let Some(fetch) = self.fetches.pop_front() {
                let result = fetch.receiver.recv().unwrap_or(Fetched::Failed);
                done.push((fetch.key, result));
            }
        } else {
            self.fetches
                .retain(|fetch| match fetch.receiver.try_recv() {
                    Ok(result) => {
                        done.push((fetch.key.clone(), result));
                        false
                    }
                    Err(mpsc::TryRecvError::Empty) => true,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        done.push((fetch.key.clone(), Fetched::Failed));
                        false
                    }
                });
        }
        self.take_in(done);
    }

    fn take_in(&mut self, done: Vec<(String, Fetched)>) {
        if done.is_empty() {
            return;
        }
        for (key, result) in done {
            let outcome = match result {
                Fetched::Image(image) => {
                    let (width, height) = image.natural_size();
                    self.pictures.insert(key.clone(), (*image).clone());
                    self.arrived.push((key.clone(), *image));
                    Outcome::Loaded { width, height }
                }
                Fetched::Size(width, height) => Outcome::Loaded { width, height },
                Fetched::Failed => Outcome::Broken,
            };
            self.known.insert(key, outcome);
        }
        self.settle_pending();
    }

    /// Pending elements whose image is now known: done, event queued.
    fn settle_pending(&mut self) {
        let mut settled: Vec<(u32, Outcome, u32)> = Vec::new();
        for (&raw, node) in &self.nodes {
            if node.state != State::Pending {
                continue;
            }
            if let Request::Url(key) = &node.request
                && let Some(&outcome) = self.known.get(key)
            {
                settled.push((raw, outcome, node.generation));
            }
        }
        // Element creation order — the order their requests started in
        // for a page that sets them one after another.
        settled.sort_by_key(|&(raw, _, _)| raw);
        for (raw, outcome, generation) in settled {
            if let Some(node) = self.nodes.get_mut(&raw) {
                node.state = State::Done(outcome);
            }
            self.events.push_back(ImageTask::Settled {
                node: raw,
                ok: matches!(outcome, Outcome::Loaded { .. }),
                generation,
            });
        }
    }

    /// Events waiting (none count before parsing is over).
    pub(crate) fn queued_events(&self) -> usize {
        if self.events_open {
            self.events.len()
        } else {
            0
        }
    }

    /// The next event to fire. Take them one at a time, after a
    /// [`Self::refresh`]: a handler that changed another image's `src`
    /// dropped that image's queued event (`update`), so it never fires
    /// for a request that is no longer the element's.
    pub(crate) fn next_event(&mut self) -> Option<ImageTask> {
        if !self.events_open {
            return None;
        }
        self.events.pop_front()
    }

    pub(crate) fn take_arrived(&mut self) -> Vec<(String, LoadedImage)> {
        std::mem::take(&mut self.arrived)
    }

    /// What `drawImage` draws of `<img>` `raw`, whose request is up to date
    /// ([`Self::update`]). `page` is the document's origin, `cors` whether
    /// the element asked for a readable picture (`crossorigin`).
    pub(super) fn drawable(&self, raw: u32, page: Option<&str>, cors: bool) -> Drawable {
        let Some(node) = self.nodes.get(&raw) else {
            return Drawable::NotYet;
        };
        let Request::Url(key) = &node.request else {
            return Drawable::NotYet;
        };
        match node.state {
            State::Unavailable | State::Pending => return Drawable::NotYet,
            State::Done(Outcome::Broken) => return Drawable::Broken,
            State::Done(Outcome::Loaded { .. }) => {}
        }
        let density = f64::from(node.density);
        let source = |pixels, raster, (width, height): (f32, f32), clean| {
            let size = (f64::from(width) / density, f64::from(height) / density);
            Source::picture(pixels, raster, size, clean)
        };
        let source = if let Some(image) = self.pictures.get(key) {
            let from = image.access.redirected_to.as_ref().unwrap_or(&image.url);
            let same = page.is_some_and(|page| policy::origin_of(from) == page);
            let shared = cors
                && image
                    .access
                    .allow_origin
                    .as_deref()
                    .is_some_and(|allowed| allowed == "*" || Some(allowed) == page);
            source(
                image.pixels.clone(),
                (image.width, image.height),
                image.natural_size(),
                same || shared,
            )
        } else {
            image_source::data_image(key).and_then(|image| {
                let raster = (image.width, image.height);
                source(image.pixels.clone(), raster, image.natural_size(), true)
            })
        };
        source.map_or(Drawable::NotYet, Drawable::Ready)
    }

    /// `[state, naturalWidth, naturalHeight, currentSrc, generation]` for
    /// scripts: state 0 = nothing requested, 1 = loading, 2 = loaded,
    /// 3 = broken.
    fn script_state(&self, raw: u32) -> (u8, u32, u32, String, u32) {
        let Some(node) = self.nodes.get(&raw) else {
            return (0, 0, 0, String::new(), 0);
        };
        let generation = node.generation;
        let src = match &node.request {
            Request::Url(key) => key.clone(),
            _ => String::new(),
        };
        match node.state {
            State::Unavailable => (0, 0, 0, src, generation),
            State::Pending => (1, 0, 0, src, generation),
            State::Done(Outcome::Loaded { width, height }) => (
                2,
                (width / node.density).round().max(0.0) as u32,
                (height / node.density).round().max(0.0) as u32,
                src,
                generation,
            ),
            State::Done(Outcome::Broken) => (3, 0, 0, src, generation),
        }
    }
}

fn is_img(document: &Document, id: NodeId) -> bool {
    document
        .element_data(id)
        .is_some_and(|e| e.tag_name.eq_ignore_ascii_case("img"))
}

/// The request an `<img>` makes and its density: its source (`srcset`
/// candidate or `src`), keyed as paint and layout key the image map
/// (`image_source::image_key`).
fn request_of(
    attributes: &AttrMap,
    base: Option<&net::Url>,
    viewport: &MediaContext,
) -> (Request, f32) {
    let Some(source) = image_source::img_source(attributes, viewport) else {
        return (Request::None, 1.0);
    };
    let density = if source.density > 0.0 {
        source.density
    } else {
        1.0
    };
    match image_source::image_key(source.url, base) {
        Some(key) => (Request::Url(key), density),
        None => (Request::Invalid, density),
    }
}

/// Download and decode one image (on a worker).
fn fetch(key: &str) -> Fetched {
    if is_data_url(key) {
        // The natural size, as `LoadedImage::natural_size` gives an
        // http(s) image (an SVG's own, not its capped raster's).
        return match mb_dom::resource::data_url_bytes(key)
            .and_then(|bytes| mb_dom::resource::decode_image_natural_size(&bytes).ok())
        {
            Some((width, height)) => Fetched::Size(width, height),
            None => Fetched::Failed,
        };
    }
    let Ok(url) = net::Url::parse(key) else {
        return Fetched::Failed;
    };
    match crate::resource::load_image(&url) {
        Some(image) => Fetched::Image(Box::new(image)),
        None => Fetched::Failed,
    }
}

/// `__mb_img_state(id)` for `images_boot.js`: the element's request
/// brought up to date with its `src` first, so a script that set `src`
/// reads `complete === false` right away.
pub(super) fn register_images(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    location_url: Rc<RefCell<String>>,
    viewport: SharedViewport,
    loads: SharedImageLoads,
) -> Result<()> {
    ctx.globals().set(
        "__mb_img_state",
        Func::from(move |id: u32| -> List<(u8, u32, u32, String, u32)> {
            let document = dom.borrow();
            let base = net::Url::parse(&location_url.borrow()).ok();
            let mut loads = loads.borrow_mut();
            if is_img(&document, NodeId::from_raw(id)) {
                loads.update(&document, base.as_ref(), &viewport.get(), id);
            }
            List(loads.script_state(id))
        }),
    )?;
    ctx.eval::<(), _>(IMAGES_BOOT)
}

const IMAGES_BOOT: &str = include_str!("boot/images_boot.js");
