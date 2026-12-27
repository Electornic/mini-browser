// `<iframe>` documents (docs/iframe.md): loaded, laid out, painted, scrolled,
// read — and clicked and typed into (`input`, `navigate`). Their scripts
// don't run.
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
//   `MAX_LOADS` between two presses, or a URL already twice around it.
//
// When: the agent's browser (and tests, the probe) waits for the frames in
// the frame that first shows them, like the images and scripts of a page —
// what an observation holds must not depend on how fast a worker was. A
// person's frame (any window) paints meanwhile.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::{
    BrowserState, HistoryEntry,
    policy::{HopGuard, PolicyDecision, PolicyEvent, origin_of},
};
use crate::{
    async_runtime,
    chrome::CHROME_HEIGHT,
    css::media::MediaContext,
    dom::NodeId,
    input::WindowInput,
    js::wake::WakeSlot,
    navigation::{self, LoadOptions, LoadOutcome, LoadedDocument, NavigationRequest},
    net::Url,
    render::{self, Affine, DisplayCommand, FrameSlot},
    resource,
    view::DocumentView,
};

mod embedding;
pub(super) mod input;
mod navigate;

pub(super) use input::Aim;
pub(super) use navigate::{Destination, FrameAddress, FrameNavigation};

/// A box no wider or taller than this shows nothing to read.
const MIN_SIDE: f32 = 2.0;
/// Frames inside frames inside frames, and no further.
const MAX_DEPTH: usize = 3;
/// Frames a page (with all frames inside it) has at once.
const MAX_LIVE: usize = 20;
/// Frame loads a page starts without anyone pressing anything — a script
/// that keeps giving a frame new URLs stops here.
const MAX_LOADS: usize = 64;
/// Documents one page's frames show in its life. The agent layer packs a
/// document's serial into its element ids (`mb_agent::frames`).
pub const MAX_SERIAL: u32 = 2_000;
/// How long the agent's browser waits for frames before it goes on without
/// them (they still come in when they arrive): all the waits of one action
/// (`renew_frame_patience`), frames inside frames and reloads included.
pub(super) const MAX_WAIT: Duration = Duration::from_secs(10);

/// What an `<iframe>`'s attributes ask for, as written. Resolved once, when
/// they first say it (HTML "process the iframe attributes"): a later
/// `pushState` moves the page's URL, not the frame's.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    Src(String),
    Srcdoc(String),
    /// No `src`: an empty frame, there to be a link's `target`.
    Nothing,
}

/// Where a frame's document comes from.
#[derive(Debug, Clone)]
enum Source {
    Url(Url),
    /// `srcdoc`'s markup: the embedding page's own content and origin.
    Srcdoc(String),
    /// A link or form navigated the frame; its redirect hops are judged
    /// like a page navigation's too.
    Request(NavigationRequest, Box<HopGuard>),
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
    /// Nothing to load yet (no `src`, `about:blank`, `javascript:` …).
    Empty,
    Loading,
    Loaded,
    /// The network or the server failed; nothing is shown.
    Failed,
    Refused(FrameRefusal),
}

/// One `<iframe>` with a document to load.
#[derive(Debug)]
struct Frame {
    asked: Asked,
    /// Its box as of the last frame that showed it.
    slot: FrameSlot,
    /// Names the document in `page` (1, 2, … over the page's life: NodeIds
    /// are per document). `pending_serial`: the one on its way.
    serial: u32,
    pending_serial: u32,
    /// The viewport its document was asked for (which picked its images).
    loaded_for: (f32, f32),
    status: FrameStatus,
    pending: Option<mpsc::Receiver<(Loaded, Vec<PolicyEvent>)>>,
    /// The page shows its box now (not hidden, not clipped away).
    shown: bool,
    page: Option<Box<BrowserState>>,
    /// This frame's content as of the last frame painted, in its viewport's
    /// coordinates.
    commands: Vec<DisplayCommand>,
    /// Counted in [`Budget::live`] while this is held.
    ticket: Option<Rc<()>>,
}

#[derive(Debug)]
enum Loaded {
    Document(Box<Result<LoadedDocument, String>>),
    Refused(FrameRefusal),
    /// The policy gate refused a hop: the frame stays as it was.
    Stopped,
}

/// What a page and all the frames in it may still load.
#[derive(Debug, Default)]
struct Budget {
    live: Rc<()>,
    loads: Cell<usize>,
    /// How long frames were waited for so far (up to `BrowserState::frame_patience`).
    waited: Cell<Duration>,
    serial: Cell<u32>,
    /// What the gate decided on redirect hops, for the page to take.
    hop_events: RefCell<Vec<PolicyEvent>>,
}

impl Budget {
    /// One more load, by a frame `depth` documents down that holds `ticket`
    /// if it already counts as live: its serial, and the ticket to keep.
    /// `None`: a limit is reached.
    fn admit(&self, depth: usize, ticket: Option<&Rc<()>>) -> Option<(u32, Rc<()>)> {
        // (The budget holds one of the count itself.)
        let room = ticket.is_some() || Rc::strong_count(&self.live) <= MAX_LIVE;
        if depth >= MAX_DEPTH || !room || self.loads.get() >= MAX_LOADS {
            return None;
        }
        let serial = self.next_serial()?;
        self.loads.set(self.loads.get() + 1);
        Some((serial, Rc::clone(&self.live)))
    }

    fn next_serial(&self) -> Option<u32> {
        let next = self.serial.get() + 1;
        (next <= MAX_SERIAL).then(|| {
            self.serial.set(next);
            next
        })
    }
}

/// The frames of one page.
#[derive(Debug, Default)]
pub(super) struct Frames {
    by_node: BTreeMap<NodeId, Frame>,
    budget: Rc<Budget>,
    /// One changed after it was painted: another frame is due.
    pub(super) repaint: bool,
}

impl Frames {
    /// A new document: no frames of the old one, a new budget (a frame's
    /// own page keeps the one it shares with the page around it).
    pub(super) fn reset(&mut self, embedded: bool) {
        self.by_node.clear();
        self.repaint = false;
        if !embedded {
            self.budget = Rc::default();
        }
    }

    /// Somebody pressed a button or key: what loads now may be theirs.
    pub(super) fn renew_loads(&self) {
        self.budget.loads.set(0);
    }

    pub(super) fn pages_mut(&mut self) -> impl Iterator<Item = &mut BrowserState> {
        let frames = self.by_node.values_mut();
        frames.filter_map(|frame| frame.page.as_deref_mut())
    }

    /// The page goes behind another tab (`BrowserState::leave_front`): so
    /// do the frames input reached.
    pub(super) fn leave_front(&mut self) {
        for frame in self.by_node.values_mut() {
            if let Some(page) = frame.page.as_mut().filter(|page| page.awake) {
                page.leave_front();
            }
        }
    }

    pub(super) fn end_compositions(&mut self) {
        let pages = self.by_node.values_mut().filter_map(|f| f.page.as_mut());
        pages.for_each(|page| page.end_compositions());
    }

    pub(super) fn composing(&self) -> bool {
        let mut pages = self.by_node.values().filter_map(|f| f.page.as_ref());
        pages.any(|page| page.is_composing())
    }

    /// A frame's document, or a picture in one, is on its way (here or in
    /// a frame's page).
    pub(super) fn loading(&self) -> bool {
        self.by_node.values().any(|frame| {
            let page = frame.page.as_ref();
            frame.pending.is_some()
                || page.is_some_and(|p| p.js.has_image_downloads() || p.frames.loading())
        })
    }
}

/// What a frame's page knows of the pages around it.
#[derive(Debug, Clone)]
pub(super) struct Embedding {
    /// The documents around it, the nearest first.
    ancestors: Vec<Ancestor>,
    /// This page came from `srcdoc`: its URL is the one around it.
    srcdoc: bool,
    /// The `<iframe>`'s `name`.
    name: String,
}

#[derive(Debug, Clone)]
struct Ancestor {
    url: Url,
    srcdoc: bool,
}

/// A frame as the agent layer reads it.
pub struct FrameView<'a> {
    /// The `<iframe>` element, in the document `frames` was asked of.
    pub node: NodeId,
    /// Names the frame's document (`BrowserState::frame_by_serial`).
    pub serial: u32,
    pub status: &'a FrameStatus,
    /// The frame's document, once loaded.
    pub page: Option<&'a BrowserState>,
    /// From `srcdoc`: its URL is the embedding page's.
    pub srcdoc: bool,
    /// Its viewport (width, height), CSS px.
    pub size: (f32, f32),
}

impl BrowserState {
    /// The frames the page shows (as of the last frame), in document order.
    pub fn frames(&self) -> impl Iterator<Item = FrameView<'_>> {
        let shown = self.shown_frames().into_iter();
        let shown = shown.filter(|(_, frame)| frame.status != FrameStatus::Empty);
        shown.map(|(node, frame)| FrameView {
            node,
            serial: frame.serial,
            status: &frame.status,
            page: frame.page.as_deref(),
            srcdoc: match &frame.page {
                Some(page) => page.embedding.as_ref().is_some_and(|e| e.srcdoc),
                None => matches!(frame.asked, Asked::Srcdoc(_)),
            },
            size: (frame.slot.width, frame.slot.height),
        })
    }

    /// (`by_node` is in the order the elements were made; a script may put
    /// a newer one first. The flat tree: what renders, as it renders.)
    fn shown_frames(&self) -> Vec<(NodeId, &Frame)> {
        let shown = |node: &NodeId| self.frames.by_node.get(node).filter(|frame| frame.shown);
        let count = self.frames.by_node.values().filter(|f| f.shown).count();
        let mut out = Vec::with_capacity(count);
        let document = self.parsed_document.borrow();
        let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
        while out.len() < count
            && let Some(node) = stack.pop()
        {
            if let Some(frame) = shown(&node) {
                out.push((node, frame));
            }
            stack.extend(document.flat_children(node).iter().rev());
        }
        out
    }

    /// Where frame `node`'s viewport is now: its coordinates → this
    /// document's (unscrolled) ones. `None` when it isn't shown.
    pub fn frame_matrix(&self, node: NodeId) -> Option<Affine> {
        let frame = self.frames.by_node.get(&node).filter(|f| f.shown)?;
        let view = &self.cached_view.as_ref()?.view;
        let (dx, dy) = self.frame_scroll().box_shift(&view.scrolls, node);
        Some(Affine::translate(-dx, -dy).compose(frame.slot.matrix))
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
    /// whose element is gone, hand on `input` (`frame_aim` says whose it
    /// is) and lay out what shows.
    pub(super) fn update_frames(&mut self, view: &DocumentView, input: &WindowInput) {
        self.frames.repaint = false;
        let slots: Vec<FrameSlot> = render::frame_slots(&view.commands)
            .into_iter()
            .filter(|(_, (width, height))| *width > MIN_SIDE && *height > MIN_SIDE)
            .map(|(slot, _)| slot)
            .collect();
        if slots.is_empty() && self.frames.by_node.is_empty() {
            return;
        }
        {
            let document = self.parsed_document.borrow();
            self.frames
                .by_node
                .retain(|&node, _| document.is_connected(node));
        }
        for frame in self.frames.by_node.values_mut() {
            frame.shown = false;
        }
        for slot in &slots {
            let asked = self.frame_asks(slot.node);
            if let Some(frame) = self.frames.by_node.get_mut(&slot.node)
                && frame.asked == asked
                // (One refused for the limit gets its turn when others go.)
                && frame.status != FrameStatus::Refused(FrameRefusal::Limit)
            {
                frame.shown = true;
                frame.slot = *slot;
                continue;
            }
            self.frames.by_node.remove(&slot.node);
            let frame = self.start_frame(asked, slot);
            self.frames.by_node.insert(slot.node, frame);
        }
        for frame in self.frames.by_node.values_mut() {
            if !frame.shown
                && let Some(page) = frame.page.as_mut()
            {
                page.let_go();
            }
        }
        // (What a person presses or types is not for a document that comes while
        // this frame is under way. `land_front` was ahead of it.)
        if self.input_from_agent || !input::is_for_what_shows(input) {
            self.receive_frames();
        } else {
            let mut frames = self.frames.by_node.values();
            self.frames.repaint |= frames.any(|frame| frame.pending.is_some());
        }
        self.blur_other_frames();
        for slot in &slots {
            let input = self
                .frame_wants_input(slot.node)
                .then(|| self.frame_input(slot.node, input));
            let clocks = (self.frame_index, self.frame_caret_clock);
            let (mut asked, mut unopened) = (Vec::new(), Vec::new());
            if let Some(frame) = self.frames.by_node.get_mut(&slot.node)
                && let Some(page) = &mut frame.page
            {
                page.input_from_agent = self.input_from_agent;
                page.orders = page.orders.max(self.orders);
                page.frame_patience = self.frame_patience;
                (page.frame_index, page.frame_caret_clock) = clocks;
                frame.commands = page.run_as_frame(slot, input.as_ref());
                asked = std::mem::take(&mut page.frame_navigations);
                unopened = std::mem::take(&mut page.unopened);
                // (A link in it went to a place in it.)
                self.frames.repaint |= page.frames.repaint || page.place_is_due();
            }
            self.hear_from_frame(slot.node, asked);
            self.hear_unopened(unopened);
        }
        if !self.is_embedded() {
            self.js.set_inner_frames(self.inner_frame_names());
            for event in self.frames.budget.hop_events.take() {
                if matches!(event.decision, PolicyDecision::Denied { .. }) {
                    let mut policy = self.session.agent_policy();
                    policy.record_rule_refusal(&event.action);
                }
                self.note_event(event);
            }
        }
    }

    /// Lay out the documents of the frames that show again, when their fonts
    /// have changed since [`Self::update_frames`]: with them the boxes of
    /// `view` may have too. `input` is what that had: here it only says where
    /// the pointer is, and nothing hears of it.
    pub(super) fn lay_out_frames(&mut self, view: &DocumentView, input: &WindowInput) {
        for (slot, _) in render::frame_slots(&view.commands) {
            if let Some(frame) = self.frames.by_node.get_mut(&slot.node) {
                frame.slot = slot;
            }
        }
        let shown = self.frames.by_node.iter().filter(|(_, frame)| frame.shown);
        let shown: Vec<NodeId> = shown.map(|(node, _)| *node).collect();
        for node in shown {
            let input = self.frame_input(node, input);
            if let Some(frame) = self.frames.by_node.get_mut(&node)
                && let Some(page) = &mut frame.page
            {
                let (width, height) = page_area(&frame.slot);
                let (width, window_height) = (width as usize, (height + CHROME_HEIGHT) as usize);
                page.script_viewport = (frame.slot.width, frame.slot.height);
                let view = page.build_or_reuse_view(width, window_height, false);
                page.clamp_scroll(window_height, view.document_height);
                page.lay_out_frames(&view, &input);
                let href = page.hovered_href(&view, &input);
                let commands = page.page_commands(&view, href.as_deref());
                frame.commands = render::translate(commands, 0.0, -page.scroll_offset);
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

    /// What `<iframe>` `node` asks for now.
    fn frame_asks(&self, node: NodeId) -> Asked {
        let document = self.parsed_document.borrow();
        let Some(element) = document.element_data(node) else {
            return Asked::Nothing;
        };
        if let Some(markup) = element.attributes.get("srcdoc") {
            return Asked::Srcdoc(markup.clone());
        }
        match element.attributes.get("src").map(|src| src.trim()) {
            Some(src) if !src.is_empty() => Asked::Src(src.to_string()),
            _ => Asked::Nothing,
        }
    }

    /// `None`: nothing to load — `about:blank`, or a scheme frames don't
    /// take (`javascript:`, `data:`, `blob:`).
    fn frame_source(&self, asked: &Asked) -> Option<Source> {
        let src = match asked {
            Asked::Nothing => return None,
            Asked::Srcdoc(markup) => return Some(Source::Srcdoc(markup.clone())),
            Asked::Src(src) => src,
        };
        // (`resolve_href` takes any `://` for an absolute URL — a query may
        // hold one.)
        match &self.current_url {
            Some(base) => base.resolve(src),
            None => Url::parse(src),
        }
        .ok()
        .map(Source::Url)
    }

    fn start_frame(&mut self, asked: Asked, slot: &FrameSlot) -> Frame {
        let source = self.frame_source(&asked);
        let mut frame = Frame {
            asked,
            slot: *slot,
            serial: 0,
            pending_serial: 0,
            loaded_for: page_area(slot),
            status: FrameStatus::Empty,
            pending: None,
            shown: true,
            page: None,
            commands: Vec::new(),
            ticket: None,
        };
        let Some(source) = source else {
            return frame;
        };
        let around = self.frame_ancestors();
        let ancestors: Vec<Url> = around.iter().map(|a| a.url.clone()).collect();
        if let Source::Url(url) = &source {
            if !ancestors.first().is_some_and(|page| same_origin(page, url)) {
                let origin = origin_of(url);
                frame.status = FrameStatus::Refused(FrameRefusal::OtherOrigin(origin));
                return frame;
            }
            // Once is allowed, as in Chrome. (A `srcdoc` document's URL is
            // borrowed: it is not that page again.)
            let same = |a: &&Ancestor| !a.srcdoc && same_document(&a.url, url);
            if around.iter().filter(same).count() > 1 {
                frame.status = FrameStatus::Refused(FrameRefusal::Limit);
                return frame;
            }
        }
        let Some((serial, ticket)) = self.frames.budget.admit(self.frame_depth(), None) else {
            frame.status = FrameStatus::Refused(FrameRefusal::Limit);
            return frame;
        };
        (frame.serial, frame.pending_serial) = (serial, serial);
        frame.status = FrameStatus::Loading;
        frame.ticket = Some(ticket);

        frame.pending = Some(spawn_load(
            source,
            ancestors,
            frame_load_options(frame.loaded_for),
            self.session.wake().clone(),
        ));
        frame
    }

    /// How many documents are around this one.
    fn frame_depth(&self) -> usize {
        self.embedding.as_ref().map_or(0, |e| e.ancestors.len())
    }

    /// The names of the frames in the documents this page's frames show.
    fn inner_frame_names(&self) -> Vec<String> {
        let shown = self.shown_frames().into_iter();
        let inner = shown.filter_map(|(_, frame)| frame.page.as_ref());
        let names = inner.flat_map(|page| {
            let frames = page.shown_frames().into_iter();
            let own: Vec<String> = frames.map(|(node, _)| page.frame_name(node)).collect();
            own.into_iter().chain(page.inner_frame_names())
        });
        names.filter(|name| !name.is_empty()).collect()
    }

    fn frame_name(&self, node: NodeId) -> String {
        let document = self.parsed_document.borrow();
        let name = document
            .element_data(node)
            .and_then(|e| e.attributes.get("name"));
        name.cloned().unwrap_or_default()
    }

    /// The documents a frame of this page sits in.
    fn frame_ancestors(&self) -> Vec<Ancestor> {
        let own = self.current_url.clone().map(|url| Ancestor {
            url,
            srcdoc: self.embedding.as_ref().is_some_and(|e| e.srcdoc),
        });
        let around = self.embedding.iter().flat_map(|e| e.ancestors.iter());
        own.into_iter().chain(around.cloned()).collect()
    }

    /// Take in the loads that arrived — in the agent's frames, waiting for
    /// them. A person's frame never waits: it paints on a window's thread.
    fn receive_frames(&mut self) {
        let budget = Rc::clone(&self.frames.budget);
        let waits = self.input_from_agent && !self.progressive_load;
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
            let patience = if waits && frame.shown {
                self.frame_patience.saturating_sub(budget.waited.get())
            } else {
                Duration::ZERO
            };
            let started = Instant::now();
            // (With no patience left, what is already there still counts.)
            let received = receiver.recv_timeout(patience);
            budget.waited.set(budget.waited.get() + started.elapsed());
            let loaded = match received {
                Ok((loaded, events)) => {
                    budget.hop_events.borrow_mut().extend(events);
                    loaded
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    Loaded::Document(Box::new(Err("frame worker disconnected".into())))
                }
            };
            frame.pending = None;
            let document = match loaded {
                Loaded::Stopped => {
                    if frame.page.is_none() {
                        frame.ticket = None;
                    }
                    continue;
                }
                Loaded::Refused(why) => {
                    frame.page = None;
                    frame.status = FrameStatus::Refused(why);
                    frame.ticket = None;
                    continue;
                }
                Loaded::Document(document) => *document,
            };
            match document {
                Ok(document) => {
                    let size = frame.loaded_for;
                    // (A link in a `srcdoc` frame leads to a real URL.)
                    let srcdoc = matches!(frame.asked, Asked::Srcdoc(_)) && frame.page.is_none();
                    let name = self.frame_name(node);
                    let page = self.frame_page_from(document, size, (srcdoc, name));
                    if let Some(frame) = self.frames.by_node.get_mut(&node) {
                        frame.serial = frame.pending_serial;
                        frame.page = Some(Box::new(page));
                        frame.status = FrameStatus::Loaded;
                    }
                }
                Err(error) => {
                    page_log!("[frame] {error}");
                    frame.page = None;
                    frame.status = FrameStatus::Failed;
                    frame.ticket = None;
                }
            }
        }
    }

    fn frame_page_from(
        &self,
        loaded: LoadedDocument,
        size: (f32, f32),
        (srcdoc, name): (bool, String),
    ) -> BrowserState {
        let embedding = Embedding {
            ancestors: self.frame_ancestors(),
            srcdoc,
            name,
        };
        let frames = Frames {
            by_node: BTreeMap::new(),
            budget: Rc::clone(&self.frames.budget),
            repaint: false,
        };
        let mut page = BrowserState::first_page(
            HistoryEntry {
                address_input: String::new(),
                document_html: loaded.document_html,
                stylesheet: loaded.stylesheet,
                images: loaded.images,
                font_data: loaded.font_data,
                font_files: loaded.font_files,
                external_scripts: loaded.external_scripts,
                current_url: Some(loaded.final_url),
                status_text: String::new(),
                status_color: crate::palette::Tone::Muted,
                content_language: loaded.content_language,
                link_sheets: loaded.link_sheets,
                opener_policy: Default::default(),
            },
            (self.session.clone(), self.owner),
            self.js_options.clone(),
            size,
            Some((embedding, frames)),
        );
        page.address_bar_focused = false;
        page.progressive_load = self.progressive_load;
        page.opens_tabs = self.opens_tabs;
        page.settle_loaded_images();
        page
    }

    /// The load tried every picture this frame's document shows at the size
    /// it was asked for: the ones that didn't come are broken, not to be
    /// asked for again. Others (a `srcset` pick for another size) come as
    /// they do for a page, but never hold up a drain — `run_as_frame`
    /// says how long to wait.
    fn settle_loaded_images(&mut self) {
        self.js.set_wait_for_downloads(false);
        self.js.set_wake(self.session.wake().forward());
        let Some(base) = &self.current_url else {
            return;
        };
        let (width, height) = self.script_viewport;
        let viewport = MediaContext::new(width, height);
        let document = self.parsed_document.borrow();
        let tried: Vec<String> = resource::image_urls_to_load(&document, &[], base, &viewport)
            .iter()
            .map(Url::to_string)
            .collect();
        self.js.expect_images(tried.iter().cloned());
        self.js.external_images_arrived(&tried, &[]);
    }

    /// Pictures the document wants at its size now (a `srcset` has another
    /// for another width) and the ones that came. The agent waits for them
    /// within the page's patience, a person's frame never.
    fn update_frame_images(&mut self, (width, height): (f32, f32)) {
        self.js.set_viewport(width, height);
        if self.js.has_image_downloads() {
            let budget = Rc::clone(&self.frames.budget);
            let patience = if self.input_from_agent && !self.progressive_load {
                self.frame_patience.saturating_sub(budget.waited.get())
            } else {
                Duration::ZERO
            };
            let started = Instant::now();
            self.js.wait_for_images(patience);
            budget.waited.set(budget.waited.get() + started.elapsed());
        }
        self.absorb_script_images();
    }

    /// This frame's page after one frame with `input` (`None`: nothing is
    /// aimed at it), laid out for its box: its commands in the viewport's
    /// coordinates, scrolled, its own frames laid in.
    fn run_as_frame(
        &mut self,
        slot: &FrameSlot,
        input: Option<&WindowInput>,
    ) -> Vec<DisplayCommand> {
        let area = page_area(slot);
        let (width, window_height) = (area.0 as usize, (area.1 + CHROME_HEIGHT) as usize);
        self.script_viewport = (slot.width, slot.height);
        self.update_frame_images(area);
        let (view, href) = if let Some(input) = input {
            self.wake();
            let view = self.run_frame(width, window_height, input);
            let href = self.hovered_href(&view, input);
            (view, href)
        } else {
            let view = self.build_or_reuse_view(width, window_height, false);
            self.go_to_due_place(&view);
            self.clamp_scroll(window_height, view.document_height);
            self.update_frames(&view, &WindowInput::default());
            (view, None)
        };
        let commands = self.page_commands(&view, href.as_deref());
        render::translate(commands, 0.0, -self.scroll_offset)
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
        Some((height - whole_pixels(page.script_viewport.1)).max(0.0))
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

/// The page area a frame's page is laid out, scrolled and given pictures
/// for: whole pixels, like a window's.
fn page_area(slot: &FrameSlot) -> (f32, f32) {
    (whole_pixels(slot.width), whole_pixels(slot.height))
}

fn whole_pixels(side: f32) -> f32 {
    side.round().max(1.0)
}

fn frame_load_options((width, height): (f32, f32)) -> LoadOptions {
    LoadOptions {
        defer_images: false,
        viewport: MediaContext::new(width, height),
        skip_scripts: true,
        skip_fonts: true,
        skip_local_fonts: true,
    }
}

fn spawn_load(
    source: Source,
    ancestors: Vec<Url>,
    options: LoadOptions,
    wake: WakeSlot,
) -> mpsc::Receiver<(Loaded, Vec<PolicyEvent>)> {
    let (sender, receiver) = mpsc::channel();
    async_runtime::handle().spawn_blocking(move || {
        let _ = sender.send(load_frame(source, &ancestors, options));
        wake.ring();
    });
    receiver
}

/// Worker side: the document of one frame, and what the policy gate decided
/// on the way.
fn load_frame(
    source: Source,
    ancestors: &[Url],
    options: LoadOptions,
) -> (Loaded, Vec<PolicyEvent>) {
    match source {
        Source::Srcdoc(markup) => {
            let loaded = match ancestors.first() {
                Some(base) => {
                    navigation::document_from_html(as_document(markup), base.clone(), None, options)
                }
                None => Err("srcdoc in a page without a URL".into()),
            };
            (Loaded::Document(Box::new(loaded)), Vec::new())
        }
        Source::Url(url) => {
            let request = NavigationRequest::get(url.to_string());
            (load_request(&request, ancestors, options, None), Vec::new())
        }
        Source::Request(request, mut guard) => {
            let loaded = load_request(&request, ancestors, options, Some(&mut guard));
            (loaded, guard.events)
        }
    }
}

fn load_request(
    request: &NavigationRequest,
    ancestors: &[Url],
    options: LoadOptions,
    mut guard: Option<&mut HopGuard>,
) -> Loaded {
    let refusal = Cell::new(None);
    let refuse = |why| {
        refusal.set(Some(why));
        false
    };
    let outcome = navigation::load_checking_response(
        request,
        options,
        &mut |hop| {
            let Ok(target) = Url::parse(&hop.url) else {
                // The loader reports it.
                return true;
            };
            if !ancestors
                .first()
                .is_some_and(|page| same_origin(page, &target))
            {
                return refuse(Loaded::Refused(FrameRefusal::OtherOrigin(origin_of(
                    &target,
                ))));
            }
            match guard.as_mut() {
                Some(guard) => guard.allow(&hop.method, target) || refuse(Loaded::Stopped),
                None => true,
            }
        },
        &mut |fetched| {
            embedding::allows(&fetched.response, &fetched.final_url, ancestors)
                || refuse(Loaded::Refused(FrameRefusal::ForbiddenBySite))
        },
    );
    match outcome {
        LoadOutcome::Loaded(result) => Loaded::Document(Box::new(result.map(|mut loaded| {
            loaded.document_html = as_document(loaded.document_html);
            loaded
        }))),
        LoadOutcome::Refused => refusal
            .take()
            .unwrap_or(Loaded::Refused(FrameRefusal::ForbiddenBySite)),
    }
}

/// `html` as a whole document: without a doctype or `<html>` / `<body>` the
/// parser gives one root per top-level element and only the last would show
/// (docs/gotchas/dom.md "테스트 HTML 과 루트").
fn as_document(html: String) -> String {
    // A byte order mark is no part of the document (HTML "BOM sniff"); kept,
    // it would be text before the doctype.
    let html = match html.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_string(),
        None => html,
    };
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
