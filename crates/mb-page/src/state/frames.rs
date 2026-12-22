// `<iframe>` documents (docs/iframe.md, stage 1): loaded, laid out, painted,
// scrolled and read — their scripts don't run and they take no clicks yet.
//
// A frame is a page of its own: another `BrowserState`, with its own
// `Document`, sheets, images, layout and scroll, kept beside the page under
// its `<iframe>`'s NodeId. Nothing of it is ever put in the page's tree, so
// the page's selectors, scripts and hit test can't reach into it — the
// element looks to them as it did when frames weren't loaded.
//
// The page's layout says how big the frame's viewport is
// (`DisplayCommand::Frame`); the frame's own commands are laid into the
// page's at frame time (`render::expand_frames`), outside the page's view
// cache, always clipped to the box.
//
// What loads (every rule also on each redirect hop, before it is fetched):
// - Only a frame that paints: a box bigger than `MIN_SIDE` both ways, not
//   `display: none`, hidden or see-through. A tracking pixel is no request.
// - Only the page's own origin, and `srcdoc` (the page's own words).
// - Never against `X-Frame-Options` / CSP `frame-ancestors` (`embedding`).
// - Never deeper than `MAX_DEPTH`, more than `MAX_LIVE` at once or
//   `MAX_LOADS` per page, or a URL already twice around it.
//
// When: the agent's browser (and tests, the probe) waits for the frames in
// the frame that first shows them, like the images and scripts of a page —
// what an observation holds must not depend on how fast a worker was. A
// window (`progressive_load`) paints meanwhile.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::{BrowserState, HistoryEntry, policy::origin_of};
use crate::{
    async_runtime,
    chrome::CHROME_HEIGHT,
    dom::NodeId,
    navigation::{self, LoadOptions, LoadOutcome, LoadedDocument, NavigationRequest},
    net::Url,
    render::{self, DisplayCommand, FrameSlot},
    view::{self, DocumentView},
};

mod embedding;

/// A box no wider or taller than this shows nothing to read.
const MIN_SIDE: f32 = 2.0;
/// Frames inside frames inside frames, and no further.
const MAX_DEPTH: usize = 3;
/// Frames a page (with all frames inside it) has at once.
const MAX_LIVE: usize = 20;
/// Frame loads a page starts in its life — a script that keeps giving a
/// frame new URLs stops here.
const MAX_LOADS: usize = 64;
/// How long the agent's browser waits for frames before it goes on without
/// them (they still come in when they arrive).
const MAX_WAIT: Duration = Duration::from_secs(10);

/// Where a frame's document comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    Url(Url),
    /// `srcdoc`'s markup: the embedding page's own content and origin.
    Srcdoc(String),
}

/// Why a frame's document isn't shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameRefusal {
    /// It (or a redirect on the way) is on another origin — this one.
    OtherOrigin(String),
    /// Its server doesn't let this page embed it (`X-Frame-Options`,
    /// `frame-ancestors`).
    ForbiddenBySite,
    /// Too deep, too many, or a page inside itself.
    Limit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameStatus {
    Loading,
    Loaded,
    /// The network or the server failed; nothing is shown.
    Failed,
    Refused(FrameRefusal),
}

/// One `<iframe>` with a document to load.
#[derive(Debug)]
struct Frame {
    source: Source,
    status: FrameStatus,
    pending: Option<mpsc::Receiver<Loaded>>,
    /// The agent's browser already waited `MAX_WAIT` for it once.
    overdue: bool,
    page: Option<Box<BrowserState>>,
    /// This frame's content as of the last frame painted, in its viewport's
    /// coordinates.
    commands: Vec<DisplayCommand>,
    /// Counted in [`Budget::live`] while this is held.
    _ticket: Option<Rc<()>>,
}

#[derive(Debug)]
enum Loaded {
    Document(Box<Result<LoadedDocument, String>>),
    Refused(FrameRefusal),
}

/// What a page and all the frames in it may still load.
#[derive(Debug, Default)]
struct Budget {
    live: Rc<()>,
    loads: Cell<usize>,
}

/// The frames of one page.
#[derive(Debug, Default)]
pub(super) struct Frames {
    by_node: BTreeMap<NodeId, Frame>,
    budget: Rc<Budget>,
}

impl Frames {
    /// A new document: no frames of the old one, a new budget (a frame's
    /// own page keeps the one it shares with the page around it).
    pub(super) fn reset(&mut self, embedded: bool) {
        self.by_node.clear();
        if !embedded {
            self.budget = Rc::default();
        }
    }

    /// A frame's document is on its way (here or in a frame's page).
    pub(super) fn loading(&self) -> bool {
        self.by_node.values().any(|frame| {
            frame.pending.is_some() || frame.page.as_ref().is_some_and(|p| p.frames.loading())
        })
    }
}

/// What a frame's page knows of the pages around it.
#[derive(Debug, Clone)]
pub(super) struct Embedding {
    /// The documents' URLs, the nearest first.
    ancestors: Vec<Url>,
}

/// A frame as the agent layer reads it.
pub struct FrameView<'a> {
    /// The `<iframe>` element, in the page's document.
    pub node: NodeId,
    pub status: &'a FrameStatus,
    /// The frame's document, once loaded.
    pub page: Option<&'a BrowserState>,
    /// From `srcdoc`: its URL is the embedding page's.
    pub srcdoc: bool,
}

impl BrowserState {
    /// The page's frames that have a document to show, in `NodeId` order.
    pub fn frames(&self) -> impl Iterator<Item = FrameView<'_>> {
        self.frames.by_node.iter().map(|(&node, frame)| FrameView {
            node,
            status: &frame.status,
            page: frame.page.as_deref(),
            srcdoc: matches!(frame.source, Source::Srcdoc(_)),
        })
    }

    /// The loaded page of the frame of `<iframe>` `node`.
    pub fn frame_page(&self, node: NodeId) -> Option<&BrowserState> {
        self.frames.by_node.get(&node)?.page.as_deref()
    }

    /// The page area (width, height) this page was last shown in — a
    /// frame's box.
    pub fn viewport(&self) -> (f32, f32) {
        self.script_viewport
    }

    /// Whether this page is a frame's document: its scripts don't run.
    pub(super) fn is_embedded(&self) -> bool {
        self.embedding.is_some()
    }

    /// Bring the page's frames in line with `view`: start the loads of the
    /// ones it newly shows, take in the ones that arrived, drop the ones
    /// whose element is gone, and lay out what shows.
    pub(super) fn update_frames(&mut self, view: &DocumentView) {
        let mut slots: Vec<FrameSlot> = Vec::new();
        render::walk_commands(&view.commands, &mut |command| {
            if let DisplayCommand::Frame(slot) = command
                && slot.width > MIN_SIDE
                && slot.height > MIN_SIDE
            {
                slots.push(*slot);
            }
        });
        if slots.is_empty() && self.frames.by_node.is_empty() {
            return;
        }
        {
            let document = self.parsed_document.borrow();
            self.frames
                .by_node
                .retain(|&node, _| document.is_connected(node));
        }
        for slot in &slots {
            let source = self.frame_source(slot.node);
            let known = self.frames.by_node.get(&slot.node).map(|f| &f.source);
            if known == source.as_ref() {
                continue;
            }
            self.frames.by_node.remove(&slot.node);
            if let Some(source) = source {
                let frame = self.start_frame(source, slot);
                self.frames.by_node.insert(slot.node, frame);
            }
        }
        self.receive_frames(&slots);
        for slot in &slots {
            if let Some(frame) = self.frames.by_node.get_mut(&slot.node)
                && let Some(page) = &mut frame.page
            {
                frame.commands = page.paint_as_frame(slot);
            }
        }
    }

    /// The page's commands with each frame's laid into its box.
    pub(super) fn with_frames(&self, commands: Vec<DisplayCommand>) -> Vec<DisplayCommand> {
        render::expand_frames(commands, &|node| {
            let frame = self.frames.by_node.get(&node)?;
            frame.page.as_ref()?;
            Some(frame.commands.clone())
        })
    }

    /// What `<iframe>` `node` asks for now. `None`: nothing to load — no
    /// `src`, `about:blank`, or a scheme frames don't take (`javascript:`,
    /// `data:`, `blob:`).
    fn frame_source(&self, node: NodeId) -> Option<Source> {
        let document = self.parsed_document.borrow();
        let attributes = &document.element_data(node)?.attributes;
        if let Some(markup) = attributes.get("srcdoc") {
            return Some(Source::Srcdoc(markup.clone()));
        }
        let src = attributes.get("src")?.trim();
        if src.is_empty() {
            return None;
        }
        // (`resolve_href` takes any `://` for an absolute URL — a query may
        // hold one.)
        match &self.current_url {
            Some(base) => base.resolve(src),
            None => Url::parse(src),
        }
        .ok()
        .map(Source::Url)
    }

    fn start_frame(&mut self, source: Source, slot: &FrameSlot) -> Frame {
        let refused = |source, why| Frame {
            source,
            status: FrameStatus::Refused(why),
            pending: None,
            overdue: false,
            page: None,
            commands: Vec::new(),
            _ticket: None,
        };
        let ancestors = self.frame_ancestors();
        if let Source::Url(url) = &source {
            if !ancestors.first().is_some_and(|page| same_origin(page, url)) {
                let origin = origin_of(url);
                return refused(source, FrameRefusal::OtherOrigin(origin));
            }
            let around = ancestors.iter().filter(|a| same_document(a, url)).count();
            // Once is allowed, as in Chrome.
            if around > 1 {
                return refused(source, FrameRefusal::Limit);
            }
        }
        let budget = &self.frames.budget;
        let depth = self.embedding.as_ref().map_or(0, |e| e.ancestors.len());
        if depth >= MAX_DEPTH
            || Rc::strong_count(&budget.live) > MAX_LIVE
            || budget.loads.get() >= MAX_LOADS
        {
            return refused(source, FrameRefusal::Limit);
        }
        budget.loads.set(budget.loads.get() + 1);
        let ticket = Rc::clone(&budget.live);

        let options = LoadOptions {
            defer_images: false,
            viewport: crate::css::media::MediaContext::new(slot.width, slot.height),
            skip_scripts: true,
        };
        let (sender, receiver) = mpsc::channel();
        let wake = self.navigation_wake.clone();
        let job = source.clone();
        async_runtime::handle().spawn_blocking(move || {
            let _ = sender.send(load_frame(job, &ancestors, options));
            if let Some(hook) = wake {
                hook.call();
            }
        });
        Frame {
            source,
            status: FrameStatus::Loading,
            pending: Some(receiver),
            overdue: false,
            page: None,
            commands: Vec::new(),
            _ticket: Some(ticket),
        }
    }

    /// The URLs of the documents a frame of this page sits in.
    fn frame_ancestors(&self) -> Vec<Url> {
        let around = self.embedding.iter().flat_map(|e| e.ancestors.iter());
        self.current_url.iter().chain(around).cloned().collect()
    }

    /// Take in the loads that arrived.
    fn receive_frames(&mut self, slots: &[FrameSlot]) {
        let deadline = (!self.progressive_load).then(|| Instant::now() + MAX_WAIT);
        let waiting: Vec<NodeId> = self
            .frames
            .by_node
            .iter()
            .filter(|(_, frame)| frame.pending.is_some())
            .map(|(&node, _)| node)
            .collect();
        for node in waiting {
            let Some(frame) = self.frames.by_node.get_mut(&node) else {
                continue;
            };
            let Some(receiver) = &frame.pending else {
                continue;
            };
            let received = match deadline {
                Some(deadline) if !frame.overdue => {
                    receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                }
                _ => receiver.try_recv().map_err(|error| match error {
                    mpsc::TryRecvError::Empty => mpsc::RecvTimeoutError::Timeout,
                    mpsc::TryRecvError::Disconnected => mpsc::RecvTimeoutError::Disconnected,
                }),
            };
            let loaded = match received {
                Ok(loaded) => loaded,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    frame.overdue = true;
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    Loaded::Document(Box::new(Err("frame worker disconnected".into())))
                }
            };
            frame.pending = None;
            let document = match loaded {
                Loaded::Refused(why) => {
                    frame.status = FrameStatus::Refused(why);
                    frame._ticket = None;
                    continue;
                }
                Loaded::Document(document) => *document,
            };
            match document {
                Ok(document) => {
                    let size = slots.iter().find(|slot| slot.node == node);
                    let page = self.frame_page_from(document, size);
                    if let Some(frame) = self.frames.by_node.get_mut(&node) {
                        frame.page = Some(Box::new(page));
                        frame.status = FrameStatus::Loaded;
                    }
                }
                Err(error) => {
                    eprintln!("[frame] {error}");
                    frame.status = FrameStatus::Failed;
                    frame._ticket = None;
                }
            }
        }
    }

    fn frame_page_from(&self, loaded: LoadedDocument, slot: Option<&FrameSlot>) -> BrowserState {
        let embedding = Embedding {
            ancestors: self.frame_ancestors(),
        };
        let frames = Frames {
            by_node: BTreeMap::new(),
            budget: Rc::clone(&self.frames.budget),
        };
        let mut page = BrowserState::first_page(
            HistoryEntry {
                address_input: String::new(),
                document_html: loaded.document_html,
                stylesheet: loaded.stylesheet,
                images: loaded.images,
                font_data: loaded.font_data,
                external_scripts: loaded.external_scripts,
                current_url: Some(loaded.final_url),
                status_text: String::new(),
                status_color: crate::palette::Tone::Muted,
                content_language: loaded.content_language,
                link_sheets: loaded.link_sheets,
            },
            self.js_options.clone(),
            slot.map_or(self.script_viewport, |slot| (slot.width, slot.height)),
            Some((embedding, frames)),
        );
        page.address_bar_focused = false;
        page.progressive_load = self.progressive_load;
        page.navigation_wake = self.navigation_wake.clone();
        page
    }

    /// This frame's page laid out for its box: its commands in the
    /// viewport's coordinates, scrolled, its own frames laid in.
    fn paint_as_frame(&mut self, slot: &FrameSlot) -> Vec<DisplayCommand> {
        let width = slot.width.round().max(1.0) as usize;
        let window_height = slot.height.round().max(1.0) as usize + CHROME_HEIGHT as usize;
        self.script_viewport = (slot.width, slot.height);
        let view = self.build_or_reuse_view(width, window_height, false);

        self.clamp_scroll(window_height, view.document_height);
        self.update_frames(&view);
        let commands = view::apply_scroll(&view.commands, &self.frame_scroll(), &view.scrolls);
        render::translate(self.with_frames(commands), 0.0, -self.scroll_offset)
    }

    /// How far down frame `node`'s document can scroll; `None` when it is
    /// not a loaded frame or a person can't scroll it (`scrolling="no"`).
    pub fn frame_scroll_range(&self, node: NodeId) -> Option<f32> {
        let page = self.frame_page(node)?;
        let fixed = self
            .parsed_document
            .borrow()
            .element_data(node)
            .and_then(|e| e.attributes.get("scrolling"))
            .is_some_and(|v| {
                ["no", "off", "noscroll"].contains(&v.trim().to_ascii_lowercase().as_str())
            });
        if fixed {
            return None;
        }
        let height = page.cached_view.as_ref()?.view.document_height;
        Some((height - page.script_viewport.1).max(0.0))
    }

    /// Scroll frame `node`'s document to `y` (clamped). Whether it moved.
    pub(super) fn scroll_frame_to(&mut self, node: NodeId, y: f32) -> bool {
        let Some(max) = self.frame_scroll_range(node) else {
            return false;
        };
        let Some(page) = self
            .frames
            .by_node
            .get_mut(&node)
            .and_then(|frame| frame.page.as_mut())
        else {
            return false;
        };
        let before = page.scroll_offset;
        if y.is_finite() {
            page.scroll_offset = y.clamp(0.0, max);
        }
        page.scroll_offset != before
    }
}

/// Worker side: the document of one frame.
fn load_frame(source: Source, ancestors: &[Url], options: LoadOptions) -> Loaded {
    match source {
        Source::Srcdoc(markup) => {
            let Some(base) = ancestors.first() else {
                return Loaded::Document(Box::new(Err("srcdoc in a page without a URL".into())));
            };
            Loaded::Document(Box::new(navigation::document_from_html(
                as_document(markup),
                base.clone(),
                None,
                options,
            )))
        }
        Source::Url(url) => load_frame_url(&url, ancestors, options),
    }
}

fn load_frame_url(url: &Url, ancestors: &[Url], options: LoadOptions) -> Loaded {
    let refusal = Cell::new(None);
    let outcome = navigation::load_checking_response(
        &NavigationRequest::get(url.to_string()),
        options,
        &mut |hop| {
            let Ok(target) = Url::parse(&hop.url) else {
                // The loader reports it.
                return true;
            };
            let allowed = ancestors
                .first()
                .is_some_and(|page| same_origin(page, &target));
            if !allowed {
                refusal.set(Some(FrameRefusal::OtherOrigin(origin_of(&target))));
            }
            allowed
        },
        &mut |fetched| {
            let allowed = embedding::allows(&fetched.response, &fetched.final_url, ancestors);
            if !allowed {
                refusal.set(Some(FrameRefusal::ForbiddenBySite));
            }
            allowed
        },
    );
    match outcome {
        LoadOutcome::Loaded(result) => Loaded::Document(Box::new(result.map(|mut loaded| {
            loaded.document_html = as_document(loaded.document_html);
            loaded
        }))),
        LoadOutcome::Refused => {
            Loaded::Refused(refusal.take().unwrap_or(FrameRefusal::ForbiddenBySite))
        }
    }
}

/// `html` as a whole document: without a doctype or `<html>` / `<body>` the
/// parser gives one root per top-level element and only the last would show
/// (docs/gotchas/dom.md "테스트 HTML 과 루트").
fn as_document(html: String) -> String {
    let start = html.trim_start();
    let doctype = start
        .get(..9)
        .is_some_and(|s| s.eq_ignore_ascii_case("<!doctype"));
    if doctype {
        html
    } else {
        format!("<!doctype html>{html}")
    }
}

fn same_origin(a: &Url, b: &Url) -> bool {
    (&a.scheme, &a.host, a.port) == (&b.scheme, &b.host, b.port)
}

/// The same URL up to the fragment.
fn same_document(a: &Url, b: &Url) -> bool {
    let path = |url: &Url| url.path.split('#').next().unwrap_or("").to_string();
    same_origin(a, b) && path(a) == path(b)
}
