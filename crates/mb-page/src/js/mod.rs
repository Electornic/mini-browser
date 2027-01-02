// Thin wrapper around `rquickjs` (QuickJS-NG via FFI) that mirrors the
// boa-backed `crate::js::JsRuntime` surface. Phase 4.8 grows this module
// in sub-phases (a/b/c/d) while the boa runtime stays wired in to
// `state.rs`; 4.8e flips callers over and deletes the boa tree.
//
// Single-threaded throughout: `Runtime` and `Context` are `!Send` and
// every JS interaction flows through `with_page(|ctx| ...)`. Native
// callbacks capture `Rc<RefCell<...>>` host state (DOM, listener map,
// shared location buffer) — same pattern boa used.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use rquickjs::{
    CatchResultExt, CaughtError, Context, Function, Module, Runtime, Value, context::EvalOptions,
    promise::PromiseState,
};

use crate::dom::{Document, NodeId, NodeType};

mod dispatch;
mod exec;
mod link_tasks;

/// Per-element layout geometry the JS bridge exposes through
/// `getBoundingClientRect` / `offsetWidth` / `clientWidth` and friends.
/// Coordinates are content-viewport relative (document position minus the
/// page scroll offset), border-box for `x/y/width/height`, padding-box for
/// `client_*`. Populated by `BrowserState` after each layout pass via
/// `set_layout_rects`; layout runs *after* JS in the frame, so the values a
/// script reads are from the previous layout (the accepted one-frame lag —
/// see SPA roadmap Tier 1 #6). Pure scrolling without a relayout leaves
/// `x/y` stale by the scroll delta until the next rebuild.
#[derive(Debug, Clone)]
pub struct ElementRect {
    /// Where the border box paints when a transform moves it (compat round
    /// 7 1d — its bounding box, document coordinates): what
    /// `getBoundingClientRect` / `getClientRects` / `IntersectionObserver`
    /// read. `None`: where layout put it (`x`, `y`, `width`, `height`).
    pub painted: Option<crate::layout::Rect>,
    /// Document coordinates of the border box (no scroll folded in — the
    /// metrics hook folds the page's and the containers' offsets in at read
    /// time, compat round 5 1c).
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub client_width: f32,
    pub client_height: f32,
    /// The content box: its offset in the border box's padding box (the
    /// padding's left / top) and its size — `ResizeObserver`'s
    /// `contentRect` (compat round 6 2b).
    pub content_left: f32,
    pub content_top: f32,
    pub content_width: f32,
    pub content_height: f32,
    /// The nearest scroll container its box scrolls in.
    pub container: Option<NodeId>,
    /// Its nearest link when a pinned (`fixed` / `sticky`) box is on its
    /// chain (compat round 5 4b): the hook then reads the shift the host
    /// pushed for that link (`ScrollModel::link_shifts`) instead of
    /// adding up containers.
    pub pin_link: Option<crate::layout::Link>,
    /// Each line's border box (painted, document coordinates) when the
    /// element or text is laid out across lines — one layout box per line
    /// (compat round 7 3g): `getClientRects` lists them, the fields above
    /// hold their union. Empty for a node with one box.
    pub fragments: Vec<crate::layout::Rect>,
    /// The left / top border widths — the padding edge `offsetLeft` /
    /// `offsetTop` measure from in the offset parent (compat round 7 3h).
    pub border_left: f32,
    pub border_top: f32,
    /// Its computed `position`, as far as `offsetParent` cares (compat
    /// round 7 3h).
    pub position: BoxPosition,
}

/// `position` as `offsetParent` sees it (CSSOM View).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BoxPosition {
    #[default]
    Static,
    /// `relative` / `absolute` / `sticky`.
    Positioned,
    Fixed,
}

mod activation;
pub(crate) mod canvas;
mod computed_style;
mod console;
mod cookie;
mod crypto;
mod css_api;
pub(crate) mod cssom;
mod custom_elements;
mod dialogs;
mod document;
mod document_write;
mod dom_api;
mod dom_globals;
mod element;
pub mod error_location;
mod event;
mod fetch;
mod function_api;
mod html_api;
pub(crate) mod images;
mod insertion;
mod limits;
pub(crate) mod links;
pub(crate) mod modules;
mod mutation;
mod performance;
mod platform;
mod popover;
mod requests;
mod scroll;
mod select;
pub(crate) mod sheet_list;
mod storage;
mod streams;
mod survey;
pub(crate) mod survey_hooks;
mod timers;
mod traversal;
mod url_api;
mod util;
pub(crate) mod wake;
mod web_data;
mod window;
pub(crate) mod windows;
mod xhr;

pub use cookie::{CookieJar, SharedCookieJar};

pub use console::ConsoleMessage;
pub use dialogs::DialogRecord;
/// Whether any element of a document matches a selector (compat round 7
/// 3f: which mask images to fetch).
pub(crate) use document::find_first_match;
pub use survey::{ScriptSurveyStats, UncaughtNote, script_survey_stats, uncaught_survey};
pub(crate) use survey::{note_module_completed, note_module_script, note_script_run};

/// A module `<script src>`'s absolute URL against the page (round 5 3d);
/// the raw value when it doesn't resolve (its run then fails — `error`).
pub(crate) fn resolve_module_src(page_url: &str, src: &str) -> String {
    util::resolve_against_document(page_url, src.trim())
}
use timers::ClockSource;
pub use timers::FixedClock;

/// Knobs for a runtime that must behave deterministically (headless agent
/// runs, docs/concept.md "결정성"). The default is the normal browser:
/// system clock, host `Math.random`.
#[derive(Clone, Default)]
pub struct JsOptions {
    /// Drive `Date.now()` and every timer deadline from this clock.
    pub fixed_clock: Option<FixedClock>,
    /// Replace `Math.random` with a PRNG seeded by this value.
    pub random_seed: Option<u32>,
}

// Returns the installer. Registered through the same listener registry as
// addEventListener, so dispatch, preventDefault (via `return false` too)
// and the agent's listener lookup all see inline handlers.
const INLINE_HANDLERS_BOOT: &str = include_str!("boot/inline_handlers_boot.js");

/// One HTML event-handler attribute (`onclick="..."`), for
/// [`JsRuntime::install_inline_handlers`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineHandler {
    /// The element that carries the attribute.
    pub node: NodeId,
    /// The event type, without the `on`.
    pub event: String,
    /// The attribute's value — the handler's body.
    pub source: String,
    /// Set on the window, not the element: a window-reflecting attribute
    /// on `<body>`/`<frameset>` (`<body onload>` is `window.onload`).
    pub on_window: bool,
}

pub(crate) use activation::MAX_QUEUED;
pub(crate) use activation::form_controls;
pub(crate) use activation::target_of;
pub use activation::{ActivationAction, Opening, QueuedAction};
pub use scroll::{Due, ScrollBoxModel, ScrollWrite};
pub use windows::{OpenerPolicy, WindowAction};

/// A pointer / mouse event's fields (compat round 5 1b —
/// [`JsRuntime::pointer_event`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct PointerEventInit {
    /// Viewport coordinates of the page area (`clientX/Y`).
    pub client: (f32, f32),
    /// Document coordinates (`pageX/Y`).
    pub page: (f32, f32),
    /// `buttons` (1 while the left button is down).
    pub buttons: u8,
    pub related: Option<NodeId>,
    pub detail: u32,
}

impl std::fmt::Debug for JsOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JsOptions")
            .field(
                "fixed_clock_ms",
                &self.fixed_clock.as_ref().map(FixedClock::millis),
            )
            .field("random_seed", &self.random_seed)
            .finish()
    }
}

pub struct JsRuntime {
    // Both handles are refcounted internally; we keep the `Runtime` even
    // though it never gets touched outside `drain_pending_jobs` because
    // dropping it before `Context` would tear the realm out from under us.
    runtime: Runtime,
    context: Context,
    dom: Rc<RefCell<Document>>,
    location_url: Rc<RefCell<String>>,
    // Layout geometry for `getBoundingClientRect` & co., keyed by NodeId.
    // The element hooks read it; `BrowserState::set_layout_rects` refreshes
    // it after each layout. Shared via Rc so both sides see the same map.
    layout_rects: Rc<RefCell<HashMap<NodeId, ElementRect>>>,
    clock: ClockSource,
    // Live count of `queue.length + rafQueue.length` inside the JS timer
    // module. Mirrored from JS via `__mb_set_pending` at every queue
    // mutation. Cancellations don't decrement live (the cancelled flag
    // is only consulted during the next `__mb_run_timers` filter pass),
    // so the count can be slightly stale-high — that costs one extra
    // frame of redraw, never under-redraw.
    pending_jobs: Rc<Cell<u32>>,
    // The `requestAnimationFrame` part of `pending_jobs`: a window paces
    // frames for these, but sleeps until the next deadline for timers.
    pending_animation_frames: Rc<Cell<u32>>,
    console: console::ConsoleBuffer,
    // Whether the drain waits for a dynamic script's download (compat
    // round 7 4b): yes for the probe, the agent and tests (the same result
    // every run); the shell sets no, so a frame never stalls on one.
    wait_for_downloads: Cell<bool>,
    /// How much longer this drain waits for them.
    patience: limits::Patience,
    /// What stops a script that doesn't end.
    script_limit: limits::SharedScriptLimit,
    dialogs: dialogs::DialogBuffer,
    // Script label → source, for cutting `near "callee"` out of errors
    // that surface after the top-level run (listeners, timers). Lives as
    // long as the runtime, i.e. one document (a new page gets a new
    // runtime), and is only ever looked up, never iterated.
    sources: console::ScriptSources,
    // The document `<script>` running at top level right now
    // (`document.currentScript`); the host sets it around each run.
    current_script: Rc<Cell<Option<u32>>>,
    // Page focus as `BrowserState` keeps it (`document.activeElement` —
    // compat round 7 2e); the host pushes every change.
    focused: Rc<Cell<Option<NodeId>>>,
    // The page area `matchMedia` / `screen` / IntersectionObserver see
    // (compat round 4 2b); the host pushes it before scripts run and on
    // every frame.
    viewport: platform::SharedViewport,
    // The scroll offset the layout rects were folded against.
    layout_scroll: Rc<Cell<f32>>,
    // `getComputedStyle`'s on-demand style pass (sheets + cache).
    computed: computed_style::SharedComputedStyles,
    // Navigations / submissions activation queued (compat round 5 1a);
    // `BrowserState` drains them through the policy gate.
    action_queue: activation::ActionQueue,
    // Set by the host while this frame's input is a person's; the queue
    // only reads `person_scope`, which is on just while such an input
    // event is being dispatched (not while timers drain afterwards).
    person_input: bool,
    person_scope: Rc<Cell<bool>>,
    /// The tab this document is in, and the last press in it.
    own_window: windows::SharedOwnWindow,
    // `<details>` whose `open` changed, waiting for their `toggle`.
    details_toggles: activation::DetailsToggles,
    // What scripts see of scrolling and what they wrote (round 5 1c).
    scroll: scroll::SharedScroll,
    // Dynamically inserted scripts: the external ones waiting for their
    // task, the per-document cap (round 5 3b).
    dynamic_scripts: insertion::SharedDynamicScripts,
    // `fetch()` / async XHR requests in flight (round 7 4c).
    requests: requests::SharedRequests,
    /// The window's hook, rung when a download comes in (`wake.rs`).
    wake: wake::WakeSlot,
    /// Sheets kept per `<link>` (round 5 3c — `links.rs`).
    link_sheets: links::SharedLinkSheets,
    /// The document's `<canvas>` bitmaps (`canvas.rs`).
    canvases: canvas::SharedCanvases,
    /// `<img>` requests and their `load` / `error` (`images.rs`).
    images: images::SharedImageLoads,
    /// ES module state: import map, caps, entry bodies (round 5 3d —
    /// `modules.rs`).
    modules: modules::SharedModuleHost,
    /// `MutationObserver` registrations and queued records (compat round
    /// 6 2a — `mutation.rs`); the checkpoint delivery cap resets per
    /// drain of the job queue (`exec.rs`).
    mutations: mutation::SharedObservers,
    /// The last checkpoint stopped at the job cap (D11) with jobs left:
    /// the next frame drains them (`has_pending_work`).
    microtasks_left: Cell<bool>,
    /// Slot assignments at the last `slotchange` check, with the document
    /// revision they were taken at (compat round 6 4b — `exec.rs`).
    slot_snapshot: RefCell<(u64, std::collections::HashMap<NodeId, Vec<NodeId>>)>,
    /// `document.write` text of the parser-run script running now (10th
    /// survey A6 — `document_write.rs`).
    document_write: document_write::SharedDocumentWrite,
}

/// One module script to run (compat round 5 3d).
pub(crate) enum ModuleScript {
    /// `<script type=module src>`: its absolute URL and the body the host
    /// fetched for it (`None` = the fetch failed or was refused).
    External { url: String, body: Option<String> },
    /// An inline module: its label (errors, `import()` base) and text.
    Inline { label: String, source: String },
}

impl ModuleScript {
    /// Its URL or inline label (round 6 P2's attribution).
    pub(crate) fn label(&self) -> &str {
        match self {
            Self::External { url, .. } => url,
            Self::Inline { label, .. } => label,
        }
    }
}

/// How a module script's run ended.
pub(crate) enum ModuleOutcome {
    /// Its graph didn't load (fetch failure, refused URL or MIME, the
    /// cap): the element's `error`, no "Uncaught" line.
    FetchFailed,
    /// Evaluated to the end.
    Completed,
    /// Still waiting (top-level `await`).
    Pending,
    /// Threw (or failed to compile / resolve) — the "Uncaught" line.
    Threw(Box<ScriptError>),
}

/// A page script that threw at top level, located (docs/compat-round3.md 0.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptError {
    pub message: String,
    pub location: Option<error_location::Location>,
    /// The callee cut from the source for `not a function` — page text.
    pub near: Option<String>,
    stack: Option<String>,
}

impl ScriptError {
    /// `{message} (near "x") at {url}:{line}:{col}` — what the console gets.
    pub fn summary(&self) -> String {
        error_location::describe(&self.message, self.location.as_ref(), self.near.as_deref())
    }
}

impl std::fmt::Display for ScriptError {
    // stderr form: the summary, plus the raw stack under MB_JS_STACK.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.summary())?;
        if std::env::var_os("MB_JS_STACK").is_some()
            && let Some(stack) = &self.stack
        {
            write!(f, "\n{stack}")?;
        }
        Ok(())
    }
}

impl JsRuntime {
    pub fn new(dom: Rc<RefCell<Document>>) -> Self {
        Self::build(
            dom,
            ClockSource::System,
            None,
            SharedCookieJar::default(),
            true,
        )
    }

    pub fn with_options(dom: Rc<RefCell<Document>>, options: &JsOptions) -> Self {
        Self::with_session(dom, options, SharedCookieJar::default())
    }

    /// [`Self::with_options`] sharing the session's `document.cookie` jar
    /// (D8 b: it outlives each document's runtime).
    pub fn with_session(
        dom: Rc<RefCell<Document>>,
        options: &JsOptions,
        cookies: SharedCookieJar,
    ) -> Self {
        let clock = match &options.fixed_clock {
            Some(clock) => clock.source(),
            None => ClockSource::System,
        };
        Self::build(dom, clock, options.random_seed, cookies, true)
    }

    /// The runtime of a document whose scripts never run (an `<iframe>`'s —
    /// `state/frames.rs`): what the page pipeline reads from it (link
    /// sheets, the sheet list, images) works, but the page API — some 40
    /// boot scripts, most of what a runtime costs — is never installed:
    /// there is no `document` to reach.
    pub(crate) fn without_page_api(dom: Rc<RefCell<Document>>, options: &JsOptions) -> Self {
        let clock = match &options.fixed_clock {
            Some(clock) => clock.source(),
            None => ClockSource::System,
        };
        Self::build(dom, clock, None, SharedCookieJar::default(), false)
    }

    /// Build a runtime against a synthetic `FixedClock`. Drives every
    /// timer deadline and `Date.now()` read inside the runtime —
    /// bumping the clock via `clock.advance(ms)` is what makes a
    /// `setTimeout(fn, 50)` fire on the next `drain_pending_jobs`
    /// call. Production callers go through `new` with the system
    /// clock; the fixed clock is for tests and headless diagnostic
    /// runs that need deterministic time.
    pub fn new_with_fixed_clock(dom: Rc<RefCell<Document>>, clock: FixedClock) -> Self {
        Self::build(dom, clock.source(), None, SharedCookieJar::default(), true)
    }

    fn build(
        dom: Rc<RefCell<Document>>,
        clock: ClockSource,
        random_seed: Option<u32>,
        cookies: SharedCookieJar,
        page_api: bool,
    ) -> Self {
        let runtime = Runtime::new().expect("rquickjs Runtime should construct");
        let survey_hooks_config = survey_hooks::SurveyHooks::from_env();
        runtime.set_memory_limit(limits::MAX_MEMORY);
        let context = Context::full(&runtime).expect("rquickjs Context should construct");
        let location_url: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
        let layout_rects: Rc<RefCell<HashMap<NodeId, ElementRect>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let pending_jobs: Rc<Cell<u32>> = Rc::new(Cell::new(0));
        let pending_animation_frames: Rc<Cell<u32>> = Rc::new(Cell::new(0));
        let console_buffer: console::ConsoleBuffer = Rc::new(RefCell::new(Vec::new()));
        let dialog_buffer: dialogs::DialogBuffer = Rc::new(RefCell::new(Vec::new()));
        let sources: console::ScriptSources = Rc::new(RefCell::new(HashMap::new()));
        let current_script: Rc<Cell<Option<u32>>> = Rc::new(Cell::new(None));
        let document_write = document_write::SharedDocumentWrite::default();
        let focused: Rc<Cell<Option<NodeId>>> = Rc::new(Cell::new(None));
        let viewport: platform::SharedViewport =
            Rc::new(Cell::new(crate::css::media::MediaContext::default()));
        let layout_scroll: Rc<Cell<f32>> = Rc::new(Cell::new(0.0));
        let computed = computed_style::SharedComputedStyles::default();
        let action_queue: activation::ActionQueue = Rc::new(RefCell::new(Vec::new()));
        let person_scope: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        let own_window = windows::SharedOwnWindow::default();
        let details_toggles: activation::DetailsToggles = Rc::new(RefCell::new(Vec::new()));
        let scroll_model: scroll::SharedScroll =
            Rc::new(RefCell::new(scroll::ScrollModel::default()));
        let dynamic_scripts: insertion::SharedDynamicScripts =
            Rc::new(RefCell::new(insertion::DynamicScripts::default()));
        let requests = requests::SharedRequests::default();
        let wake = wake::WakeSlot::default();
        let link_sheets = links::SharedLinkSheets::default();
        let image_loads: images::SharedImageLoads = Rc::new(RefCell::new(images::ImageLoads::new(
            console_buffer.clone(),
            wake.clone(),
        )));
        computed.borrow_mut().set_link_sheets(link_sheets.clone());
        let module_host = modules::SharedModuleHost::default();
        module_host.borrow_mut().set_wake(wake.clone());
        runtime.set_loader(
            modules::HostResolver {
                host: module_host.clone(),
                location_url: location_url.clone(),
            },
            modules::HostLoader {
                host: module_host.clone(),
                sources: sources.clone(),
                console: console_buffer.clone(),
            },
        );

        let canvases = canvas::SharedCanvases::default();
        let node_quota = element::NodeQuota::new(console_buffer.clone());
        let mutations: mutation::SharedObservers = Rc::new(RefCell::new(
            mutation::MutationObservers::new(console_buffer.clone()),
        ));
        context.with(|ctx| {
            if !page_api {
                return;
            }
            ctx.eval::<(), _>(DISPLAY_HELPER)
                .expect("display helper should compile");
            console::register_console(&ctx, console_buffer.clone(), sources.clone())
                .expect("console should register");
            // DOM constructor ladder must land BEFORE element/document
            // registration so the wrappers (and future per-instance
            // prototype links) can reference the prototypes.
            util::register_text(&ctx).expect("text should register");
            dom_globals::register_dom_globals(&ctx).expect("dom globals should register");
            scroll::register_history_scroll(&ctx, scroll_model.clone())
                .expect("history scroll should register");
            window::register_window_aliases(&ctx, location_url.clone())
                .expect("window aliases should register");
            element::register_element_hooks(
                &ctx,
                dom.clone(),
                layout_rects.clone(),
                details_toggles.clone(),
                scroll_model.clone(),
                node_quota.clone(),
                mutations.clone(),
                canvases.clone(),
            )
            .expect("element hooks should register");
            element::run_dom_bootstrap(&ctx).expect("dom bootstrap should run");
            document::register_document(&ctx, dom.clone(), node_quota.clone(), focused.clone())
                .expect("document should register");
            dom_api::register_event_path_hooks(&ctx, dom.clone())
                .expect("event path hooks should register");
            event::register_events(&ctx).expect("events should register");
            dom_api::register_dom_api(&ctx, dom.clone(), current_script.clone(), node_quota)
                .expect("dom api should register");
            document_write::register_document_write(
                &ctx,
                document_write.clone(),
                current_script.clone(),
                console_buffer.clone(),
            )
            .expect("document.write should register");
            traversal::register_traversal(&ctx, &dom).expect("traversal should register");
            // After the DOM bootstrap and `document` (it captures the node
            // factory and the document), and the console's error reporter.
            mutation::register_mutation_observer(&ctx, mutations.clone())
                .expect("MutationObserver should register");
            cookie::register_cookie(&ctx, cookies, location_url.clone(), clock.clone())
                .expect("cookie should register");
            storage::register_storage(&ctx).expect("storage should register");
            timers::register_timers(
                &ctx,
                clock.clone(),
                pending_jobs.clone(),
                pending_animation_frames.clone(),
            )
            .expect("timers should register");
            console::register_console_timers(&ctx).expect("console timers should register");
            performance::register_performance(&ctx).expect("performance should register");
            fetch::register_fetch(&ctx).expect("fetch should register");
            requests::register_requests(&ctx, location_url.clone(), requests.clone(), wake.clone())
                .expect("request hooks should register");
            xhr::register_xhr(&ctx, location_url.clone()).expect("xhr should register");
            dialogs::register_dialogs(&ctx, dialog_buffer.clone())
                .expect("dialogs should register");
            url_api::register_url(&ctx).expect("url should register");
            platform::register_platform(&ctx, viewport.clone(), layout_scroll.clone())
                .expect("platform objects should register");
            // Round 7 stage 2: after `platform` (its TextEncoder/Decoder).
            web_data::register_web_data(&ctx, dom.clone())
                .expect("web data objects should register");
            streams::register_streams(&ctx).expect("streams should register");
            // Round 5 2a: `<a>`/`<area>` URL parts, `<canvas>`, `Audio`
            // (prototypes `element.rs` hands out) and the `CSS` namespace.
            html_api::register_html_api(&ctx, location_url.clone())
                .expect("element interfaces should register");
            css_api::register_css_api(&ctx).expect("CSS should register");
            // After `DOMMatrix` (`getTransform` makes one).
            canvas::register_canvas(
                &ctx,
                dom.clone(),
                canvases.clone(),
                computed.clone(),
                viewport.clone(),
                console_buffer.clone(),
                image_loads.clone(),
                location_url.clone(),
            )
            .expect("canvas should register");
            // After events (it keeps `__mb_fire_resource_event`, which the
            // insertion wrapper takes away) and the element prototypes.
            images::register_images(
                &ctx,
                dom.clone(),
                location_url.clone(),
                viewport.clone(),
                image_loads.clone(),
            )
            .expect("image loading should register");
            function_api::register_function_api(&ctx)
                .expect("function arguments approximation should register");
            computed_style::register_computed_style(
                &ctx,
                dom.clone(),
                computed.clone(),
                viewport.clone(),
                layout_rects.clone(),
            )
            .expect("getComputedStyle should register");
            if let Some(seed) = random_seed {
                // mulberry32: tiny, decent, and fully determined by `seed`.
                ctx.eval::<(), _>(format!(
                    "(function (s) {{ Math.random = function () {{ \
                       s = (s + 0x6D2B79F5) >>> 0; var t = s; \
                       t = Math.imul(t ^ (t >>> 15), t | 1); \
                       t ^= t + Math.imul(t ^ (t >>> 7), t | 61); \
                       return ((t ^ (t >>> 14)) >>> 0) / 4294967296; }}; }})({seed});"
                ))
                .expect("seeded Math.random should install");
            }
            // Scrolling (round 5 1c): after the element accessors and
            // `document`, whose getters it overrides.
            scroll::register_scroll(&ctx, dom.clone(), scroll_model.clone())
                .expect("scroll should register");
            // OS randomness, independent of the seed (2b security decision).
            crypto::register_crypto(&ctx).expect("crypto should register");
            // Dialog + popover methods (4a′): after timers and events.
            popover::register_popover(&ctx, dom.clone()).expect("popover should register");
            // Activation (round 5 1a): after events and popovers, whose
            // internals it takes; `click()` is not an insertion or
            // attribute method, so the wrappers below leave it alone.
            activation::register_activation(
                &ctx,
                dom.clone(),
                action_queue.clone(),
                person_scope.clone(),
                own_window.clone(),
                clock.clone(),
            )
            .expect("activation should register");
            // The always-on script insertion wrapper (round 5 P1; 3b runs
            // scripts from it) — after every module that installs a DOM
            // insertion method, before the custom element reactions wrap it.
            insertion::register_insertion(
                &ctx,
                insertion::Env {
                    dom: dom.clone(),
                    location_url: location_url.clone(),
                    current_script: current_script.clone(),
                    sources: sources.clone(),
                    console: console_buffer.clone(),
                    dynamic: dynamic_scripts.clone(),
                    links: link_sheets.clone(),
                    modules: module_host.clone(),
                    wake: wake.clone(),
                },
            )
            .expect("script insertion wrapper should register");
            // Last: wraps the tree / attribute methods every other module
            // installed (custom element reactions, 2c).
            custom_elements::register_custom_elements(&ctx, dom.clone())
                .expect("customElements should register");
            // `window.open`: after the frames' stand-ins, over the dialogs'.
            windows::register_windows(
                &ctx,
                dom.clone(),
                action_queue.clone(),
                person_scope.clone(),
                own_window.clone(),
                clock.clone(),
            )
            .expect("windows should register");
            dom_globals::register_prototype_layout(&ctx)
                .expect("DOM prototype layout should register");
            // What puts a stopped script's leavings right is not the page's.
            let _ = ctx.globals().remove("__mb_stops");
            // 10th survey diagnostics (survey only): after every engine
            // global, before any page script.
            if let Some(prelude) = &survey_hooks_config.prelude {
                survey_hooks::run_prelude(&ctx, prelude, |line| page_log!("{line}"));
            }
        });
        let script_limit = limits::ScriptLimit::new(console_buffer.clone());
        let limit = script_limit.clone();
        let mut hooks = survey_hooks_config.interrupts().then(|| {
            survey_hooks::interrupt_hooks(
                survey_hooks_config.watchdog,
                survey_hooks_config.stop_at,
                |line| page_log!("{line}"),
            )
        });
        runtime.set_interrupt_handler(Some(Box::new(move || {
            let hooked = hooks.as_mut().is_some_and(|stop| stop());
            limit.is_over() || hooked
        })));

        Self {
            runtime,
            context,
            dom,
            location_url,
            layout_rects,
            clock,
            pending_jobs,
            pending_animation_frames,
            console: console_buffer,
            wait_for_downloads: Cell::new(true),
            patience: limits::Patience::default(),
            script_limit,
            dialogs: dialog_buffer,
            sources,
            current_script,
            focused,
            viewport,
            layout_scroll,
            computed,
            action_queue,
            person_input: false,
            person_scope,
            own_window,
            details_toggles,
            scroll: scroll_model,
            dynamic_scripts,
            requests,
            wake,
            link_sheets,
            canvases,
            images: image_loads,
            modules: module_host,
            mutations,
            microtasks_left: Cell::new(false),
            slot_snapshot: RefCell::new((u64::MAX, std::collections::HashMap::new())),
            document_write,
        }
    }

    /// Keep `document.write` text from the parser-run classic `script`
    /// that is about to run (10th survey A6).
    pub fn open_document_write(&self, script: NodeId) {
        self.document_write.borrow_mut().open(script.raw());
    }

    /// Stop keeping writes; what the script wrote, if anything.
    pub fn close_document_write(&self) -> Option<String> {
        self.document_write.borrow_mut().close()
    }

    /// The `childList` record for children the host inserted itself
    /// (`document.write` — 10th survey A6): observers hear of them at the
    /// next microtask checkpoint, as for a script's own insertion.
    pub fn note_inserted_children(
        &mut self,
        parent: NodeId,
        added: &[NodeId],
        previous: Option<NodeId>,
        next: Option<NodeId>,
    ) {
        {
            let document = self.dom.borrow();
            self.mutations.borrow_mut().queue_child_list(
                &document,
                parent,
                added,
                &[],
                previous,
                next,
            );
        }
        let observers = self.mutations.clone();
        self.with_page(|ctx| mutation::schedule(&ctx, &observers));
    }

    /// Custom element upgrades and `connectedCallback`s for subtrees the
    /// host inserted itself (`document.write` — 10th survey A6).
    pub fn settle_inserted_custom_elements(&mut self, roots: &[NodeId]) {
        if roots.is_empty() {
            return;
        }
        let ids: Vec<u32> = roots.iter().map(|id| id.raw()).collect();
        self.with_page(|ctx| {
            if let Ok(settle) = ctx
                .globals()
                .get::<_, rquickjs::Function<'_>>("__mb_ce_settle_inserted")
            {
                let _ = survey_hooks::keep_stop(&ctx, settle.call::<_, ()>((ids,)));
            }
        });
        self.drain_pending_jobs();
    }

    /// The element with page focus, for `document.activeElement` (compat
    /// round 7 2e). `BrowserState` calls this as focus moves — before the
    /// `focus` event, after `blur` — and once a frame.
    pub fn set_focused_element(&self, id: Option<NodeId>) {
        self.focused.set(id);
    }

    /// The page's linked CSS text, for `getComputedStyle`'s style pass
    /// (the live `<style>` text it reads from the document itself).
    pub fn set_page_css(&self, css_text: &str) {
        self.computed
            .borrow_mut()
            .set_page_css(css_text.to_string());
    }

    /// The page area a new document starts with ([`Self::set_viewport`]
    /// before anything of the page ran: nobody to tell). Runs no tasks — an
    /// `<img>` would be asked for before the runtime knows the page's URL
    /// and the images the load brought, and fetched a second time.
    pub fn start_viewport(&self, width: f32, height: f32) {
        self.viewport
            .set(crate::css::media::MediaContext::new(width, height));
    }

    /// The page area (CSS px, the same width and page height `@media`
    /// evaluates against) for `matchMedia`, `screen` and
    /// IntersectionObserver. A change re-checks the watched media query
    /// lists and fires `change` on those whose result flipped.
    pub fn set_viewport(&mut self, width: f32, height: f32) {
        let next = crate::css::media::MediaContext::new(width, height);
        if self.viewport.get() == next {
            return;
        }
        self.viewport.set(next);
        self.call_hook("__mb_media_flush", ());
        self.drain_pending_jobs();
    }

    /// After a frame's layout: deliver ResizeObserver entries whose
    /// observed box changed since the last report (compat round 6 2b),
    /// then their microtasks.
    pub fn update_resize_observers(&mut self) {
        self.call_hook("__mb_ro_update", ());
        self.drain_pending_jobs();
    }

    /// A ResizeObserver observation not yet checked against a layout, or
    /// a delivery in the last frame (whose callback may have changed a
    /// size): the host should run another frame.
    pub fn has_pending_resize_observations(&self) -> bool {
        self.with_page(|ctx| {
            let f: Function<'_> = ctx.globals().get("__mb_ro_pending").ok()?;
            f.call::<_, bool>(()).ok()
        }) == Some(true)
    }

    /// After a frame's layout and scroll: deliver IntersectionObserver
    /// entries whose state changed (`scroll` = the page scroll now).
    pub fn update_intersection_observers(&mut self, scroll: f32) {
        self.call_hook("__mb_io_update", (scroll as f64,));
        self.drain_pending_jobs();
    }

    pub(super) fn call_hook<A: for<'js> rquickjs::function::IntoArgs<'js>>(
        &self,
        name: &str,
        args: A,
    ) {
        self.with_page(|ctx| {
            if let Ok(hook) = ctx.globals().get::<_, Function<'_>>(name) {
                let _ = crate::js::survey_hooks::keep_stop(&ctx, hook.call::<_, ()>(args));
            }
        });
    }

    /// Current engine-clock time (ms). Fixed clock or wall clock.
    pub fn clock_now_ms(&self) -> u64 {
        self.clock.now_ms()
    }

    /// Earliest pending `setTimeout`/`setInterval` deadline on the engine
    /// clock, `None` when no timer is queued.
    pub fn next_timer_deadline(&self) -> Option<u64> {
        self.with_page(|ctx| {
            let f: Function<'_> = ctx.globals().get("__mb_next_deadline").ok()?;
            let deadline: f64 = f.call(()).ok()?;
            (deadline >= 0.0).then_some(deadline as u64)
        })
    }

    /// Node ids with at least one live listener for `event_type`
    /// (`addEventListener` or an `on*` property), in ascending id order.
    pub fn nodes_with_listener(&self, event_type: &str) -> Vec<NodeId> {
        let mut ids: Vec<NodeId> = self.with_page(|ctx| {
            let Ok(f) = ctx.globals().get::<_, Function<'_>>("__mb_listener_nodes") else {
                return Vec::new();
            };
            f.call::<_, Vec<u32>>((event_type,))
                .unwrap_or_default()
                .into_iter()
                .map(NodeId::from_raw)
                .collect()
        });
        ids.sort();
        ids
    }

    /// Compile HTML event-handler attributes (`onclick="..."`) into
    /// listeners, the way a browser does when it parses them. Each handler
    /// runs with `this` = the element and `event` in scope. Handlers that
    /// fail to compile are skipped (logged), like a browser would. A
    /// handler with [`InlineHandler::on_window`] becomes the window's
    /// handler (`<body onload>` = `window.onload`), so a later
    /// `window.onload = f` replaces it.
    pub fn install_inline_handlers(&mut self, handlers: &[InlineHandler]) {
        if handlers.is_empty() {
            return;
        }
        let ids: Vec<u32> = handlers.iter().map(|h| h.node.raw()).collect();
        let events: Vec<String> = handlers.iter().map(|h| h.event.clone()).collect();
        let bodies: Vec<String> = handlers.iter().map(|h| h.source.clone()).collect();
        let on_window: Vec<bool> = handlers.iter().map(|h| h.on_window).collect();
        self.with_page(|ctx| {
            let installer: Function<'_> = match ctx.eval(INLINE_HANDLERS_BOOT) {
                Ok(f) => f,
                Err(err) => {
                    page_log!("[inline handlers] bootstrap failed: {err:?}");
                    return;
                }
            };
            if let Err(err) = installer.call::<_, ()>((ids, events, bodies, on_window)) {
                page_log!("[inline handlers] install failed: {err:?}");
            }
        });
    }

    /// `console.*` messages since the last call.
    pub fn take_console_messages(&self) -> Vec<ConsoleMessage> {
        std::mem::take(&mut *self.console.borrow_mut())
    }

    /// Put a browser-made `console.error` line in the buffer without
    /// running JS (top-level script errors). No stderr echo — the caller
    /// logs its own line.
    pub fn report_console_error(&self, text: String) {
        console::push(&self.console, "error", text);
    }

    /// A browser-made `console.warn` line (no stderr echo, as above).
    pub(crate) fn report_console_warning(&self, text: String) {
        console::push(&self.console, "warn", text);
    }

    /// A script's uncaught exception: the console's "Uncaught in script:"
    /// line, and the probe's side note attributing it to `script` (its URL
    /// or label — round 6 P2).
    pub(crate) fn report_uncaught(&self, script: &str, err: &ScriptError) {
        let text = format!("Uncaught in script: {}", err.summary());
        survey::note_uncaught(script, &text);
        self.report_console_error(text);
    }

    /// `alert`/`confirm`/`prompt`/`window.open` calls since the last call.
    pub fn take_dialogs(&self) -> Vec<DialogRecord> {
        std::mem::take(&mut *self.dialogs.borrow_mut())
    }

    pub fn has_dialogs(&self) -> bool {
        !self.dialogs.borrow().is_empty()
    }

    /// True when the JS runtime owns time-driven work that needs another
    /// frame: an outstanding `setTimeout`/`setInterval` deadline, or a
    /// queued `requestAnimationFrame` callback. The shell composes this
    /// with the chrome-side reasons (caret blink, in-flight navigation)
    /// to decide whether to keep redrawing.
    /// Whether the drain waits for dynamic script downloads (compat round
    /// 7 4b — the shell says no).
    pub fn set_wait_for_downloads(&self, wait: bool) {
        self.wait_for_downloads.set(wait);
    }

    /// What the page's scripts asked for is still out: `fetch` / XHR,
    /// inserted scripts and sheets, images.
    pub fn has_downloads(&self) -> bool {
        self.requests.borrow().has_inflight()
            || self.dynamic_scripts.borrow().has_tasks()
            || self.link_sheets.borrow().has_tasks()
            || self.has_image_downloads()
    }

    /// Inserted scripts or sheets that the window's `load` waits for.
    pub fn holds_load(&self) -> bool {
        self.dynamic_scripts.borrow().has_tasks() || self.link_sheets.borrow().has_tasks()
    }

    /// [`modules::ModuleHost::is_graph_in`], of one that came from `name` or
    /// of an inline one.
    pub(crate) fn is_module_in(&self, name: &str, source: &str, is_external: bool) -> bool {
        let mut modules = self.modules.borrow_mut();
        if is_external {
            modules.has_entry(name, source);
        }
        modules.is_graph_in(name, source)
    }

    pub fn has_pending_work(&self) -> bool {
        self.pending_jobs.get() > 0
            || self.microtasks_left.get()
            || self.dynamic_scripts.borrow().has_tasks()
            || self.link_sheets.borrow().has_tasks()
            || self.requests.borrow().has_inflight()
            || self.images.borrow().has_work()
    }

    /// Images the host already has (the navigation's or a history
    /// entry's): an `<img>` asking for one settles without a fetch.
    pub fn seed_images(&self, images: &HashMap<String, crate::resource::LoadedImage>) {
        self.images.borrow_mut().seed(images);
    }

    /// Go on with the `<img>` requests of `before`, a runtime on the same
    /// document: what it knows stays known, what is on its way still comes.
    pub(crate) fn adopt_images(&self, before: &Self) {
        self.images.swap(&before.images);
    }

    /// Image URLs the host fetches itself after the first paint (a
    /// progressive load — `state/deferred.rs`); [`Self::external_images_arrived`]
    /// settles them.
    pub fn expect_images(&self, urls: impl IntoIterator<Item = String>) {
        self.images.borrow_mut().expect_external(urls);
    }

    /// The host's fetch of `attempted` ended: `loaded` came, the rest failed.
    pub fn external_images_arrived(
        &self,
        attempted: &[String],
        loaded: &[crate::resource::LoadedImage],
    ) {
        self.images.borrow_mut().external_arrived(attempted, loaded);
    }

    /// The window's hook for downloads the page's scripts started that
    /// finish between frames.
    pub(crate) fn set_wake(&self, wake: wake::Wake) {
        self.wake.set(wake);
    }

    /// Wait up to `patience` for the image downloads that are out and take
    /// the ones that came ([`Self::take_arrived_images`]).
    pub(crate) fn wait_for_images(&self, patience: std::time::Duration) {
        self.images.borrow_mut().poll_within(patience);
    }

    /// Image downloads a page's scripts started are still out.
    pub fn has_image_downloads(&self) -> bool {
        self.images.borrow().has_downloads()
    }

    /// Parsing is over: `<img>` `load` / `error` may fire from now on.
    pub fn open_image_events(&self) {
        self.images.borrow_mut().open_events();
    }

    /// Images scripts asked for that arrived since the last call, under
    /// the key the view reads them by — for the host's image map.
    pub fn take_arrived_images(&self) -> Vec<(String, crate::resource::LoadedImage)> {
        self.images.borrow_mut().take_arrived()
    }

    /// True when the last microtask checkpoint stopped at the job cap
    /// (D11) and jobs wait for the next frame.
    pub fn has_microtasks_left(&self) -> bool {
        self.microtasks_left.get()
    }

    /// True when a `requestAnimationFrame` callback waits for the next
    /// frame (part of `has_pending_work`).
    pub fn has_animation_frame_callbacks(&self) -> bool {
        self.pending_animation_frames.get() > 0
    }

    /// Update the URL backing `window.location.*`. Read-on-access getters
    /// in `window.rs` reach into the same Rc, so the next location read
    /// after a navigation observes the new URL without redefining any
    /// property descriptors.
    pub fn set_location_url(&self, url: impl Into<String>) {
        *self.location_url.borrow_mut() = url.into();
    }

    /// The page's current `location.href` — moves with `pushState`,
    /// `replaceState` and same-document traversal (always same-origin).
    pub fn location_href(&self) -> String {
        self.location_url.borrow().clone()
    }

    /// Same-document navigation to `href` (the current URL with a new
    /// fragment): a new history entry, then `popstate`. The host goes to
    /// the place next, then [`Self::arrive_in_history`].
    pub fn navigate_to_fragment(&mut self, href: &str) {
        self.call_hook("__mb_fragment_navigate", (href,));
        self.drain_microtasks();
    }

    /// What follows `popstate`: the scroll the entry had (a traversal), then
    /// `hashchange` if the fragment changed.
    pub fn arrive_in_history(&mut self) {
        self.arrive_if_due();
        self.drain_pending_jobs();
    }

    /// Whether anything did.
    pub(super) fn arrive_if_due(&mut self) -> bool {
        self.with_page(|ctx| {
            let hook = ctx
                .globals()
                .get::<_, Function<'_>>("__mb_history_arrive")
                .ok();
            hook.and_then(|hook| survey_hooks::keep_stop(&ctx, hook.call::<_, bool>(())))
                .unwrap_or(false)
        })
    }

    /// Keep where the page is scrolled with its history entry, which is
    /// about to be left (`pushState` and traversal do it themselves).
    pub fn keep_history_scroll(&mut self) {
        self.call_hook("__mb_history_keep_scroll", ());
    }

    /// Whether `delta` steps of same-document history exist (entries made
    /// by `pushState` or fragment navigation in this document).
    pub fn can_traverse_history(&self, delta: i32) -> bool {
        self.with_page(|ctx| {
            ctx.globals()
                .get::<_, Function<'_>>("__mb_history_can_traverse")
                .and_then(|hook| hook.call::<_, bool>((delta,)))
                .unwrap_or(false)
        })
    }

    /// Move `delta` steps through same-document history: `popstate`, whose
    /// promises run before the caller goes on to [`Self::arrive_in_history`]
    /// (its timers after). False if there is no such entry — the caller
    /// then leaves the document instead.
    pub fn traverse_history(&mut self, delta: i32) -> bool {
        let moved = self.with_page(|ctx| {
            ctx.globals()
                .get::<_, Function<'_>>("__mb_history_traverse")
                .and_then(|hook| hook.call::<_, bool>((delta,)))
                .unwrap_or(false)
        });
        if moved {
            self.drain_microtasks();
        }
        moved
    }

    /// Replace the layout-geometry map the element hooks serve to
    /// `getBoundingClientRect` / `offsetWidth` / `clientWidth` and friends.
    /// `BrowserState` calls this once per layout with a `NodeId -> rect`
    /// map walked off the freshly built layout tree. Reads in JS between
    /// updates observe the last-pushed geometry (the one-frame lag).
    pub fn set_layout_rects(&self, rects: HashMap<NodeId, ElementRect>) {
        *self.layout_rects.borrow_mut() = rects;
    }

    /// The page scroll the last [`Self::set_layout_rects`] map was folded
    /// against (IntersectionObserver moves the rects by later scrolls).
    pub fn set_layout_scroll(&self, scroll: f32) {
        self.layout_scroll.set(scroll);
    }

    /// What scripts see of scrolling this frame (compat round 5 1c): the
    /// page's offset, range and sizes, the containers of the last layout
    /// (`boxes` — `None` keeps the previous ones) and their offsets.
    /// Writes not yet taken are kept.
    pub fn set_scroll_model(
        &self,
        page: (f32, f32),
        page_max: (f32, f32),
        viewport: (f32, f32),
        document_size: (f32, f32),
        boxes: Option<HashMap<NodeId, ScrollBoxModel>>,
        offsets: std::collections::BTreeMap<NodeId, (f32, f32)>,
    ) {
        let mut model = self.scroll.borrow_mut();
        model.page = page;
        model.page_max = page_max;
        model.viewport = viewport;
        model.document_size = document_size;
        if let Some(boxes) = boxes {
            model.boxes = boxes;
        }
        model.offsets = offsets;
    }

    /// This frame's shift of every link when the page has pins (compat
    /// round 5 4b — `ScrollModel::link_shifts`; empty without pins).
    pub fn set_link_shifts(&self, link_shifts: HashMap<crate::layout::Link, (f32, f32)>) {
        self.scroll.borrow_mut().link_shifts = link_shifts;
    }

    /// The scrolls scripts asked for since the last call, in order.
    pub fn take_scroll_writes(&self) -> Vec<ScrollWrite> {
        std::mem::take(&mut self.scroll.borrow_mut().writes)
    }

    /// Whether the page is to go somewhere on the next layout.
    pub fn scroll_is_due(&self) -> bool {
        self.scroll.borrow().due.is_some()
    }

    pub fn take_due_scroll(&self) -> Option<Due> {
        self.scroll.borrow_mut().due.take()
    }

    pub fn set_due_scroll(&self, due: Option<Due>) {
        self.scroll.borrow_mut().due = due;
    }

    /// Returns a clone of the shared DOM handle. Mainly useful in tests
    /// where the test wants to swap the document contents under the
    /// runtime to simulate a navigation.
    #[cfg(test)]
    pub fn dom_handle(&self) -> Rc<RefCell<Document>> {
        self.dom.clone()
    }
}

impl std::fmt::Debug for JsRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JsRuntime").finish_non_exhaustive()
    }
}

// String-coercion mirror of boa's `JsValue::display`. The toy bridge's
// integration tests assert against this exact shape (e.g. quoted strings
// for `'a' + 'b'`, bare numbers for `1 + 2`) so we install it once at
// construction and call it on every eval result inside `execute`.
const DISPLAY_HELPER: &str = include_str!("boot/display_helper.js");

// A caught JS exception: QuickJS's bare message plus its `stack` string
// (frames baked with the `EvalOptions::filename` label).
struct CaughtMessage {
    message: String,
    stack: Option<String>,
}

impl CaughtMessage {
    fn plain(message: String) -> Self {
        Self {
            message,
            stack: None,
        }
    }

    // `execute`'s string error: the message, plus the stack under
    // MB_JS_STACK (off by default so logs stay terse).
    fn with_stack_if_asked(self) -> String {
        match self.stack {
            Some(stack) if std::env::var_os("MB_JS_STACK").is_some() => {
                format!("{}\n{stack}", self.message)
            }
            _ => self.message,
        }
    }
}

fn format_caught_error(err: CaughtError) -> CaughtMessage {
    match err {
        CaughtError::Exception(exc) => {
            // exc.message() is the bare error text (`not a function`); the
            // stack carries the positions (rquickjs 0.11 has no separate
            // file/line accessors).
            let message = exc
                .message()
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "exception".to_string());
            CaughtMessage {
                message,
                stack: exc.stack().filter(|s| !s.is_empty()),
            }
        }
        // A bare `throw 42;` — render the value through stringification.
        CaughtError::Value(v) => CaughtMessage::plain(match v.as_string() {
            Some(js_str) => js_str
                .to_string()
                .unwrap_or_else(|_| "thrown value".to_string()),
            None => format!("{v:?}"),
        }),
        CaughtError::Error(e) => CaughtMessage::plain(e.to_string()),
    }
}

/// How page scripts are compiled: like a classic `<script>`, i.e. sloppy
/// mode. rquickjs's default forces strict mode, which breaks the implicit
/// globals real pages rely on (`RLQ = window.RLQ || []` on Wikipedia). A
/// script's own `"use strict"` still applies.
pub(super) fn classic_script_options() -> EvalOptions {
    let mut options = EvalOptions::default();
    options.strict = false;
    options
}

#[cfg(test)]
mod tests;
