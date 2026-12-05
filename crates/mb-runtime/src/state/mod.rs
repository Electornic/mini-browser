// BrowserState owns everything the per-frame loop has to keep coherent: the
// parsed document/CSS caches, the JS runtime that shares the document arena,
// the address bar / scroll / history state, and the `display_list` driver
// that calls into `crate::view` for view building and `crate::chrome`
// for chrome painting. Pure helpers (sample HTML/CSS, the env-arg loader, the
// font cache builder) live at the bottom so `main` can stay a one-liner.

mod budget;
mod events;
pub use events::clamped_scroll;
mod history;
mod ime;
mod lifecycle;
mod pointer;
pub mod policy;
mod scroll;

pub use ime::ImeRequest;

use std::{cell::RefCell, collections::HashMap, env, rc::Rc, sync::Arc, sync::mpsc};

/// Cross-thread wake-up the navigation worker pokes after the
/// blocking `load_remote_document` returns. The shell installs a real
/// `EventLoopProxy::send_event` here on the first frame; tests leave
/// it `None` and rely on the synchronous `poll_pending_navigation`
/// drain inside `display_list`.
///
/// Wrapping the `Arc<dyn Fn>` in a newtype keeps the `Debug` derive on
/// `BrowserState` working — the trait object alone wouldn't implement
/// Debug.
#[derive(Clone)]
pub struct NavigationWake(Arc<dyn Fn() + Send + Sync>);

impl NavigationWake {
    pub fn from_arc(hook: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self(hook)
    }

    pub(crate) fn call(&self) {
        (self.0)();
    }
}

impl std::fmt::Debug for NavigationWake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NavigationWake(<fn>)")
    }
}

use crate::{
    chrome::{CHROME_HEIGHT, ChromeAction, ChromeExtras, ChromeState, chrome_commands},
    css, dom,
    dom::{NodeId, NodeType},
    html, input, js, layout,
    navigation::load_remote_document,
    net, profile, render, resource, style,
    view::{
        self as view, DocumentView, build_document_view, caret_commands_for_focused_input,
        link_decoration_commands,
    },
};

#[derive(Debug)]
pub struct BrowserState {
    // Address bar and focus state for the tiny browser chrome.
    pub address_input: String,
    pub address_bar_focused: bool,
    pub address_bar_selected: bool,
    pub frame_index: usize,
    // The caret blink clock (ms, any epoch) for the next frame: a window
    // sets it before each of its frames (`set_caret_clock`) so the caret
    // blinks in time however rarely frames run; `display_list` takes it.
    // Frames without it (the agent's, tests) blink by `frame_index`, as
    // before — their pixels never depend on the wall clock.
    caret_clock: Option<u64>,
    // The clock this frame paints with (taken from `caret_clock`).
    frame_caret_clock: Option<u64>,

    // The currently displayed document snapshot.
    pub document_html: String,
    /// The external CSS now: `base_stylesheet` then the active `<link>`
    /// sheets composed from the live tree (compat round 5 3c —
    /// `js/links.rs`). Not what the cascade reads since 3c2 (that is
    /// `parsed_stylesheets`, one sheet per source in document order); kept
    /// for the compat probe's byte counts and rule scans.
    pub stylesheet: String,
    /// The install-time sheet that isn't a `<link>`'s (a test's CSS, a
    /// text document's) — what history and re-installs carry.
    base_stylesheet: String,
    /// The navigation's pre-fetched link sheets (absolute URL → CSS) —
    /// carried like `external_scripts` so history restores them.
    pub link_sheets: HashMap<String, String>,
    /// The link compose key `stylesheet` was built for.
    link_sheet_key: Option<js::links::ComposeKey>,
    // Parsed forms of `document_html` and `stylesheet`, kept in sync via
    // `install_document`. Caching the parsed trees here keeps the per-frame
    // pipeline from re-parsing the same HTML/CSS at 60 fps — both parses are
    // O(input size) and dominate the frame budget on non-trivial pages.
    //
    // The Document lives behind `Rc<RefCell<…>>` because `JsRuntime` shares
    // the same arena: JS-side mutations (createElement, appendChild, …) flow
    // through the shared handle and the next frame's style/layout pass picks
    // up the new tree without a re-parse. BrowserState owns the canonical Rc
    // and the runtime gets a clone in `install_document`.
    pub parsed_document: Rc<RefCell<dom::Document>>,
    // Author stylesheets fed to the cascade, in document order (compat
    // round 5 3c2 — `js/sheet_list.rs`): `base_stylesheet` (if any), then
    // one sheet per `<style>` (its text from the LIVE DOM, so JS-injected
    // CSS — styled-components / emotion / MUI — is picked up) and one per
    // active `<link rel=stylesheet>`, tree order. Refreshed by
    // `refresh_stylesheets` whenever the document revision moves (see
    // `inline_style_revision`); only new sources are re-parsed. UA defaults
    // are applied separately in the cascade code, not here.
    pub parsed_stylesheets: Vec<css::Stylesheet>,
    // What each of `parsed_stylesheets` was built from.
    sheet_list: js::sheet_list::SheetList,
    // Document revision the sheet list was last refreshed at. A memo so
    // hover/focus-only view rebuilds (which leave the revision untouched)
    // don't re-walk the tree; only a real DOM mutation refreshes. `None`
    // forces a refresh on the next build (set at construction and on
    // every `install_document`).
    inline_style_revision: Option<u64>,
    pub images: HashMap<String, resource::LoadedImage>,
    pub font_data: Vec<Vec<u8>>,
    pub current_url: Option<net::Url>,
    /// Favicon for the current document, if `<link rel="icon">` was
    /// present and the fetch + decode succeeded. The chrome paints it
    /// in the tab strip when present and shifts the title right to
    /// make room. Cleared on every fresh navigation; back/forward
    /// restores the document but not the favicon (that would need
    /// `HistoryEntry` plumbing — Phase 5.9c+ if requested).
    pub favicon: Option<resource::LoadedImage>,

    // UI state that is shown in the chrome.
    pub status_text: String,
    pub status_color: crate::palette::Tone,
    /// What the embedder adds to the chrome (an agent window's pill slot,
    /// tab marker, ⋮ pressed). `mb-shell` leaves it at the default.
    pub chrome_extras: ChromeExtras,
    pub scroll_offset: f32,

    // History stores whole snapshots so back/forward can restore instantly without refetching.
    pub back_stack: Vec<HistoryEntry>,
    pub forward_stack: Vec<HistoryEntry>,

    // DOM path of the element under the mouse, computed from the previous frame's layout
    // and fed into the next frame's style pass so :hover rules light up. Carries one frame
    // of latency, which is invisible at 60fps.
    pub hovered_dom_path: Option<Vec<usize>>,
    // DOM path of the most recently clicked page element. Persists across frames so
    // :focus rules keep matching after the click; cleared when the user clicks anywhere
    // outside the page (chrome buttons, the address bar, off-window).
    pub focused_dom_path: Option<Vec<usize>>,

    // True once the focused <input> has had its value mutated by a user
    // keystroke since focus arrived. Read on focus-change to decide
    // whether to fire `change` before `blur`; reset whenever focus
    // moves. Pure JS-driven `.value =` never sets this — per the HTML
    // spec, programmatic value assignments don't fire input/change.
    pub focused_input_dirty: bool,

    // Whether the last focus move came from the keyboard (Tab) rather than
    // the pointer — Chrome's `:focus-visible` heuristic (compat round 3
    // step 4b). Deterministic: set only by `set_focus_path`'s caller.
    pub focus_from_keyboard: bool,

    // JavaScript runtime. Globals (var bindings, declared functions) survive across
    // `<script>` tags within the same document but reset when the user navigates,
    // because `install_document` allocates a fresh runtime for the new page.
    pub js: js::JsRuntime,

    // Pre-fetched bodies for `<script src="…">` references in the current document,
    // keyed by the raw `src` attribute string (matches what the DOM walker sees).
    // Carried alongside `parsed_document` so that history restore can re-execute
    // every script without re-fetching from the network.
    pub external_scripts: HashMap<String, String>,
    /// The current document's HTTP `Content-Language` header — with the
    /// `<meta http-equiv>` pragma it gives `Document::default_language`
    /// (`:lang()`, compat round 4 step 4c). Set before `install_document`.
    pub content_language: Option<String>,

    // Last `build_document_view` result plus the inputs it was built against.
    // Each frame compares the live inputs (document revision, viewport, hover/
    // focus paths, active state) against `key`; a match returns a clone of the
    // cached view and skips style/layout/paint entirely. A static page with a
    // still mouse therefore amortises the per-frame cost down to "clone a
    // command list", and any DOM mutation / hover transition / viewport
    // change naturally invalidates by mismatching the key.
    //
    // Caret blink and scroll already ride separate overlay layers above the
    // page commands (see `display_list()`), so they don't participate in the
    // key — that keeps the cache hit rate high during normal idle.
    cached_view: Option<CachedView>,

    // In-flight navigation kicked off via `async_runtime::handle().spawn_blocking`.
    // `display_list()` polls this at the top of every frame; when the worker
    // finishes the result lands on the receiver and the matching `PendingKind`
    // arm decides how to install the document. While the slot is `Some`, the
    // dispatch sites refuse to start a second load — last-wins coalescing is
    // not modelled because the user-visible "loading…" status already signals
    // that one fetch owns the page right now.
    //
    // Phase 5.8a only routes the refresh button through this state; future
    // sub-phase will fold `navigate` and `navigate_to_href` in once their
    // many existing sync tests pick up a wait-for-pending helper.
    pending_navigation: Option<PendingNavigation>,

    // Optional hook the navigation worker calls after sending its
    // result through `mpsc`. The shell wires this up to an
    // `EventLoopProxy::send_event` so the next frame fires
    // immediately instead of waiting on `wants_continuous_redraw`'s
    // poll. Left `None` in tests / headless runs — the synchronous
    // `try_recv` inside `poll_pending_navigation` covers those.
    navigation_wake: Option<NavigationWake>,

    // Resolved `focused_dom_path → NodeId` from the last time it was
    // asked for, paired with the document revision and the path slice
    // it was resolved against. The caret renderer asks for this every
    // frame; without the cache we walk the DOM by index path each
    // time. `RefCell` because lookups happen through `&self` paths
    // (e.g. `assemble_display_commands`); the borrow scopes never
    // overlap with `parsed_document.borrow()` so refcell panics aren't
    // possible.
    focused_node_cache: RefCell<Option<FocusCache>>,

    /// What the gate does with risky actions the agent's input causes.
    pub agent_policy: policy::AgentPolicy,
    // Provenance of the frame currently being processed — copied from
    // `WindowInput::from_agent` at the top of `display_list`, read by the
    // navigation entry points through `gate`.
    input_from_agent: bool,
    // The pointer between frames: what it is over, where, the open press
    // (compat round 5 1b — `pointer.rs`).
    pointer: pointer::PointerState,
    // The scroll containers' offsets (compat round 5 1c — `scroll.rs`),
    // what the last `scroll` events saw, and whether scripts need the
    // containers of a new layout.
    element_scroll: view::ScrollState,
    scroll_seen: (f32, view::ScrollState),
    scroll_boxes_dirty: bool,
    // The input method's composition in a page text field, and how many
    // bytes at the end of the address bar are being composed (compat
    // round 5 1e — `ime.rs`).
    composition: Option<ime::Composition>,
    address_composing: usize,
    // Gate decisions since the agent layer last asked (`take_policy_events`).
    policy_events: Vec<policy::PolicyEvent>,
    // Applied to every JsRuntime this state builds (each install).
    js_options: js::JsOptions,
    // `document.cookie` for the whole session (compat round 4 D8 b): one
    // jar handed to every page's runtime, never mixed with HTTP cookies.
    cookies: js::SharedCookieJar,
    // The page area (width, page height in CSS px) scripts see through
    // `matchMedia` / `screen`: set by the embedder before a page's scripts
    // run (`set_viewport`), then tracked from every frame.
    script_viewport: (f32, f32),
    // Ask mode: the agent navigation waiting for a person's answer.
    held_navigation: Option<HeldNavigation>,
    // Bumped on every `install_document`. NodeIds restart from zero in
    // each new Document, so an id is only meaningful together with the
    // generation it was observed in.
    document_generation: u64,
}

#[derive(Debug, Clone)]
struct FocusCache {
    path: Option<Vec<usize>>,
    revision: u64,
    node_id: Option<NodeId>,
}

#[derive(Debug)]
struct PendingNavigation {
    kind: PendingKind,
    receiver: mpsc::Receiver<WorkerResult>,
}

// A navigation the gate parked in Ask mode, with everything needed to
// start it later exactly as the agent asked.
#[derive(Debug)]
struct HeldNavigation {
    action: policy::GatedAction,
    request: crate::navigation::NavigationRequest,
    error_title: &'static str,
}

// What a navigation worker sends back: the load outcome plus the policy
// decisions it made on redirect hops.
#[derive(Debug)]
struct WorkerResult {
    outcome: crate::navigation::LoadOutcome,
    hop_events: Vec<policy::PolicyEvent>,
}

#[derive(Debug, Clone, Copy)]
enum PendingKind {
    Refresh,
    /// URL bar Enter or link click / form submit. Successful loads
    /// push to the back/forward stack via `commit_navigation`; failed
    /// loads commit the canned error page through the same funnel,
    /// so the user can `back` out of a broken navigation. The string
    /// is the title shown on the error page when the load fails —
    /// "load failed" for URL-bar entries, "link failed" for clicks.
    Navigate {
        error_title: &'static str,
    },
}

// Snapshot of the inputs `build_document_view` was last called with, paired
// with its output. The struct lives next to `BrowserState` because it's an
// implementation detail of `display_list()` — no other module needs to know
// about it. The `view` is `Rc`-wrapped so cache hits are O(1) clones of a
// refcount rather than deep copies of the `links` Vec and the recursive
// `layout_root` tree.
#[derive(Debug)]
struct CachedView {
    revision: u64,
    viewport_width: usize,
    // The viewport height reaches the view only through `@media` (and, from
    // compat round 3 step 5, `vh`): the key holds what it decided — every
    // block's result — not the height itself, so a height-only resize
    // (dragging the watching window taller) restyles only when it crosses
    // a query boundary (docs/compat-round3.md 2.1).
    media_results: Vec<u64>,
    // The viewport height when the style pass resolved a `vh`/`vmin`/`vmax`
    // length (`DocumentView::style_reads_viewport_height`, step 5a), else 0.
    vh_height: usize,
    // The page height the view was laid out at — compared only when the
    // layout read it (`DocumentView::reads_viewport_height`: a percentage
    // height on the root, step 1p).
    page_height: usize,
    hover_path: Option<Vec<usize>>,
    focus_path: Option<Vec<usize>>,
    focus_from_keyboard: bool,
    active: bool,
    view: Rc<DocumentView>,
}

/// What moved page focus — `:focus-visible` matches after a keyboard move
/// (text entry matches either way).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FocusCause {
    Pointer,
    Keyboard,
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub address_input: String,
    pub document_html: String,
    pub stylesheet: String,
    pub images: HashMap<String, resource::LoadedImage>,
    pub font_data: Vec<Vec<u8>>,
    pub external_scripts: HashMap<String, String>,
    pub current_url: Option<net::Url>,
    pub status_text: String,
    pub status_color: crate::palette::Tone,
    /// The document's HTTP `Content-Language` (4c).
    pub content_language: Option<String>,
    /// Pre-fetched `<link rel=stylesheet>` sheets (absolute URL → CSS —
    /// compat round 5 3c), restored with the document.
    pub link_sheets: HashMap<String, String>,
}

impl BrowserState {
    // The arg list is wide because every per-document resource is hoisted to
    // the call site (so test code can build a state without going through the
    // network loader). Bundling these into a struct is a Phase 1-style
    // refactor we explicitly defer per the Phase 2 plan — adding JS without
    // churning unrelated surfaces.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        address_input: String,
        document_html: String,
        stylesheet: String,
        images: HashMap<String, resource::LoadedImage>,
        font_data: Vec<Vec<u8>>,
        external_scripts: HashMap<String, String>,
        current_url: Option<net::Url>,
        status_text: impl Into<String>,
    ) -> Self {
        let parsed_document = Rc::new(RefCell::new(
            html::parse(&document_html).unwrap_or_default(),
        ));
        // The sheet list is built lazily on the first `build_or_reuse_view`
        // (driven by `inline_style_revision == None` below).
        let parsed_stylesheets = Vec::new();
        // The runtime shares the document handle so JS-side mutations land
        // in the same arena BrowserState reads for layout.
        let cookies = js::SharedCookieJar::default();
        let mut js = js::JsRuntime::with_session(
            parsed_document.clone(),
            &js::JsOptions::default(),
            cookies.clone(),
        );
        let script_viewport = DEFAULT_SCRIPT_VIEWPORT;
        js.set_viewport(script_viewport.0, script_viewport.1);
        js.set_page_css(&stylesheet);
        // Bind the URL the script-bound globals (`location.href` etc.)
        // observe. Pages with no resolved URL yet (the about:blank
        // bootstrap and most tests) leave the buffer empty — every
        // location accessor collapses to "" in that state.
        if let Some(url) = current_url.as_ref() {
            js.set_location_url(url.to_string());
        }
        js.install_link_sheets(&HashMap::new());
        let mut state = Self {
            address_input,
            address_bar_focused: true,
            address_bar_selected: false,
            frame_index: 0,
            caret_clock: None,
            frame_caret_clock: None,
            document_html,
            base_stylesheet: stylesheet.clone(),
            stylesheet,
            link_sheets: HashMap::new(),
            link_sheet_key: None,
            parsed_document,
            parsed_stylesheets,
            sheet_list: js::sheet_list::SheetList::default(),
            inline_style_revision: None,
            images,
            font_data,
            current_url,
            status_text: status_text.into(),
            status_color: crate::palette::Tone::Ink,
            chrome_extras: ChromeExtras::default(),
            scroll_offset: 0.0,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            hovered_dom_path: None,
            focused_dom_path: None,
            focused_input_dirty: false,
            focus_from_keyboard: false,
            js,
            external_scripts,
            content_language: None,
            cached_view: None,
            pending_navigation: None,
            navigation_wake: None,
            focused_node_cache: RefCell::new(None),
            // Favicon arrives via `commit_navigate` / `commit_refresh` /
            // `load_initial_state`; the constructor only receives the
            // document strings + resources, not the favicon. Tests
            // without a favicon naturally see `None`.
            favicon: None,
            agent_policy: policy::AgentPolicy::default(),
            input_from_agent: false,
            pointer: pointer::PointerState::default(),
            element_scroll: view::ScrollState::default(),
            scroll_seen: (0.0, view::ScrollState::default()),
            scroll_boxes_dirty: true,
            composition: None,
            address_composing: 0,
            policy_events: Vec::new(),
            js_options: js::JsOptions::default(),
            cookies,
            script_viewport,
            document_generation: 0,
            held_navigation: None,
        };
        // The first page seen on construction also runs its scripts so the
        // initial document follows the same lifecycle as later navigations
        // (which all funnel through `install_document`).
        state.apply_default_language();
        state.run_scripts();
        state
    }

    // Single funnel for "the displayed document changed". Updates the raw
    // strings and the parsed caches together so the per-frame pipeline can
    // assume `parsed_document` / `parsed_stylesheet` mirror `document_html` /
    // `stylesheet`. Parse failures degrade to empty trees so the rest of the
    // browser keeps running (build_document_view already has its own fallback
    // path for empty inputs).
    pub fn install_document(
        &mut self,
        document_html: String,
        stylesheet: String,
        external_scripts: HashMap<String, String>,
    ) {
        self.install_document_with_links(
            document_html,
            stylesheet,
            HashMap::new(),
            external_scripts,
        );
    }

    /// [`Self::install_document`] with the navigation's pre-fetched link
    /// sheets (absolute URL → CSS — compat round 5 3c): each document
    /// `<link rel=stylesheet>` whose `href` resolves to one of them gets
    /// that sheet; `stylesheet` is the non-link base sheet.
    pub fn install_document_with_links(
        &mut self,
        document_html: String,
        stylesheet: String,
        link_sheets: HashMap<String, String>,
        external_scripts: HashMap<String, String>,
    ) {
        // Replace the Document in place rather than swapping the Rc itself —
        // any external clones (currently just the now-stale JsRuntime's) get
        // dropped right after, but keeping the Rc identity stable means tests
        // and any future caller that holds on to the handle observe the new
        // tree without re-fetching the Rc.
        *self.parsed_document.borrow_mut() = html::parse(&document_html).unwrap_or_default();
        self.apply_default_language();
        self.document_generation += 1;
        // The sheet list is rebuilt on the first build of the new document
        // (forced by clearing the revision memo below).
        self.parsed_stylesheets = Vec::new();
        self.sheet_list.clear();
        self.inline_style_revision = None;
        self.document_html = document_html;
        self.base_stylesheet = stylesheet.clone();
        self.stylesheet = stylesheet;
        self.link_sheets = link_sheets;
        self.link_sheet_key = None;
        self.external_scripts = external_scripts;
        // Each navigated document starts with a fresh JS runtime — globals from
        // the previous page should not leak into the new one. Back/forward also
        // route through here, so the same reset rule applies on history moves.
        // The new runtime takes a clone of the same Rc so JS mutations during
        // run_scripts land in the document we're about to render.
        self.js = js::JsRuntime::with_session(
            self.parsed_document.clone(),
            &self.js_options,
            self.cookies.clone(),
        );
        self.js
            .set_viewport(self.script_viewport.0, self.script_viewport.1);
        self.js.set_page_css(&self.base_stylesheet);
        // Mirror the live current_url into the new runtime so the
        // `location` global reflects the page the script is running
        // against. Callers that swap `current_url` must do so *before*
        // calling `install_document`; restore_entry and reload_current
        // both honour that contract.
        self.js.set_location_url(
            self.current_url
                .as_ref()
                .map(|u| u.to_string())
                .unwrap_or_default(),
        );
        // After the location (document links resolve against it).
        self.js.install_link_sheets(&self.link_sheets);
        self.refresh_link_stylesheet();
        // Each navigated document starts with a clean dirty flag —
        // a value edited on the previous page must not be allowed to
        // ride into the new page and trigger a spurious `change` on
        // the next focus move.
        self.focused_input_dirty = false;
        // The previous document's view cache references its old DOM/CSS,
        // images, and base URL. The freshly-installed Document also starts
        // with `revision = 0`, which would collide with the previous cached
        // view's revision and silently serve stale paint commands — so blow
        // the cache away on every install rather than relying on revision
        // alone.
        self.cached_view = None;
        // Element scroll belongs to one document (NodeIds are reused).
        self.element_scroll.clear();
        self.scroll_seen = (0.0, view::ScrollState::default());
        self.scroll_boxes_dirty = true;
        self.composition = None;
        self.run_scripts();
        // A top-level script's `a.click()` / `form.requestSubmit`-like
        // activation leaves now, as the agent's (compat round 5 1a(b)).
        self.drain_activation_queue();
    }

    // Walks the parsed document in tree order and runs every `<script>` tag
    // through the JS runtime. Inline scripts use their text-child content;
    // external scripts (with a `src` attribute) look up their pre-fetched body
    // in `external_scripts`, keyed by the raw `src` value. Lookups that miss
    // (network failure, missing entry) are silently dropped — same degradation
    // pattern as broken stylesheets / images.
    fn run_scripts(&mut self) {
        // Collect script bodies under a short-lived borrow so JS execution
        // (which may take a borrow_mut via the shared Document handle to
        // mutate the DOM) doesn't overlap with our read.
        let mut sources: Vec<ScriptSource> = Vec::new();
        let page_url = self
            .current_url
            .as_ref()
            .map(|u| u.to_string())
            .unwrap_or_else(|| "about:blank".to_string());
        {
            let document = self.parsed_document.borrow();
            let mut inline_counter = 0usize;
            for &root in document.roots() {
                collect_script_sources(
                    &document,
                    root,
                    &self.external_scripts,
                    &page_url,
                    &mut inline_counter,
                    &mut sources,
                );
            }
        }
        // HTML `on*` attributes become listeners before any script runs,
        // as they would during parsing in a real browser.
        let inline_handlers = {
            let document = self.parsed_document.borrow();
            let mut out = Vec::new();
            for &root in document.roots() {
                collect_inline_handlers(&document, root, &mut out);
            }
            out
        };
        self.js.install_inline_handlers(&inline_handlers);
        // Compat round 5 3a: parser-blocking scripts in document order
        // (the parse), then the end of parsing — readiness `interactive`,
        // the async ones, the deferred ones, `DOMContentLoaded` — then
        // readiness `complete` and `load`.
        let (blocking, after_parse): (Vec<ScriptSource>, Vec<ScriptSource>) = sources
            .into_iter()
            .partition(|s| s.timing == ScriptTiming::Blocking);
        let (async_scripts, deferred): (Vec<ScriptSource>, Vec<ScriptSource>) = after_parse
            .into_iter()
            .partition(|s| s.timing == ScriptTiming::Async);
        for script in blocking {
            self.run_document_script(script);
        }
        // The document's stylesheet links (3c): their sheets were active
        // from the start; `load` / `error` fire as parsing ends.
        self.js.fire_document_link_events();
        // `:target` (4b): the parser's "scroll to the fragment" once the
        // tree (scripts included) is there, and again at load if a later
        // script made the element.
        self.indicate_fragment();
        self.set_ready_state("interactive");
        for script in async_scripts.into_iter().chain(deferred) {
            self.run_document_script(script);
        }
        // `DOMContentLoaded` fires on document (and bubbles to window),
        // `load` on window.
        self.js
            .dispatch_global_event("document", "DOMContentLoaded");
        self.set_ready_state("complete");
        self.js.dispatch_global_event("window", "load");
        if self.parsed_document.borrow().target().is_none() {
            self.indicate_fragment();
        }
    }

    /// Run one document `<script>` (`document.currentScript` = its
    /// element while it runs — compat round 4 2a); an error becomes the
    /// console's "Uncaught …" line.
    fn run_document_script(&mut self, script: ScriptSource) {
        let ScriptSource {
            source,
            url,
            node,
            kind,
            nomodule,
            timing: _,
        } = script;
        match kind {
            ScriptKind::Classic => {}
            ScriptKind::ImportMap => {
                self.js.register_import_map(&source);
                return;
            }
            ScriptKind::ModuleExternal { fetched } => {
                let script = js::ModuleScript::External {
                    url,
                    body: fetched.then_some(source),
                };
                self.run_document_module(node, script, true);
                return;
            }
            ScriptKind::ModuleInline => {
                let script = js::ModuleScript::Inline { label: url, source };
                self.run_document_module(node, script, false);
                return;
            }
        }
        let result = self.js.execute_script(&source, &url, Some(node));
        crate::js::note_script_run(result.is_ok(), nomodule);
        if let Err(err) = result {
            eprintln!("script error: {err}");
            // Like a browser's "Uncaught …" line: the agent sees it in
            // the page block's `console:` (never a trusted note — the
            // summary quotes page source).
            self.js
                .report_console_error(format!("Uncaught in script: {}", err.summary()));
        }
    }

    /// Run one document module script (compat round 5 3d): `error` at it
    /// when its graph didn't load, `load` after an external one ran (even
    /// if it threw — HTML), the "Uncaught" line for an exception.
    fn run_document_module(&mut self, node: NodeId, script: js::ModuleScript, external: bool) {
        let ok = match self.js.run_module(script) {
            js::ModuleOutcome::FetchFailed => false,
            js::ModuleOutcome::Completed => {
                crate::js::note_module_completed();
                true
            }
            js::ModuleOutcome::Pending => true,
            js::ModuleOutcome::Threw(err) => {
                eprintln!("script error: {err}");
                self.js
                    .report_console_error(format!("Uncaught in script: {}", err.summary()));
                true
            }
        };
        if !ok || external {
            self.js.settle_script(node, ok);
        } else {
            self.js.drain_pending_jobs();
        }
    }

    /// Document readiness changes fire `readystatechange` at the document
    /// (HTML "update the current document readiness" — it does not bubble).
    fn set_ready_state(&mut self, state: &str) {
        self.js.set_ready_state(state);
        self.js
            .dispatch_global_event("document", "readystatechange");
    }

    /// `Document::default_language` (compat round 4 step 4c): the last
    /// `<meta http-equiv=content-language>` pragma, else the HTTP
    /// `Content-Language` — each only when it holds one language (HTML: a
    /// comma means "not one"; the pragma takes its first token).
    pub(super) fn apply_default_language(&mut self) {
        let mut document = self.parsed_document.borrow_mut();
        let mut pragma = None;
        let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            let Some(node) = document.get(id) else {
                continue;
            };
            if let NodeType::Element(e) = &node.node_type {
                if e.tag_name == "meta"
                    && e.attributes
                        .get("http-equiv")
                        .is_some_and(|h| h.trim().eq_ignore_ascii_case("content-language"))
                    && let Some(content) = e.attributes.get("content")
                    && !content.contains(',')
                    && let Some(first) = content.split_whitespace().next()
                {
                    pragma = Some(first.to_string());
                }
                stack.extend(node.children.iter().rev().copied());
            }
        }
        let http = self
            .content_language
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty() && !v.contains(','))
            .map(str::to_string);
        document.set_default_language(pragma.or(http));
    }

    /// Point `:target` at the current URL's indicated element (compat round
    /// 4 step 4b) — on load, same-document fragment navigation and history
    /// traversal that changes the fragment. `pushState` / `replaceState`
    /// never come here (HTML: they don't scroll to the fragment).
    pub(super) fn indicate_fragment(&mut self) {
        let fragment = self
            .current_url
            .as_ref()
            .and_then(|url| url.path.split_once('#').map(|(_, f)| f.to_string()));
        let mut document = self.parsed_document.borrow_mut();
        let target = fragment.and_then(|f| indicated_element(&document, &f));
        document.set_target(target);
    }

    pub fn display_list(
        &mut self,
        viewport_width: usize,
        viewport_height: usize,
        input: &input::WindowInput,
    ) -> Vec<render::DisplayCommand> {
        // The browser re-builds its visible scene every frame from current state + fresh input.
        self.frame_index = self.frame_index.wrapping_add(1);
        self.frame_caret_clock = self.caret_clock.take();
        self.input_from_agent = input.from_agent;
        // Drain any completed async load before input dispatch. Refresh today,
        // navigate / navigate_to_href once 5.8b lands. Doing it before
        // `apply_input` matters: a click that lands the same frame the load
        // resolves should see the freshly installed document, not the stale
        // one whose paint we're about to discard.
        self.poll_pending_navigation();
        self.js.set_person_input(!input.from_agent);
        self.apply_input(input, viewport_width, viewport_height);
        self.js.set_person_input(false);
        self.sync_scroll_from_js();

        // Step 7 async: pump the JS event loop once per frame *before* the
        // layout pass. Timers/microtasks that came due since the previous
        // frame run first, then queued requestAnimationFrame callbacks fire
        // (Boa's wall clock makes "due" align with `setTimeout` deadlines).
        // Running both before the borrow on `parsed_document` below means
        // any DOM mutations the handlers perform feed into this very
        // frame's style/layout — no one-frame lag like :hover has.
        // The page area `@media` evaluates against this frame — scripts'
        // `matchMedia` sees the same one, and a flip fires `change` here
        // (the rendering step), before rAF.
        let page_height = (viewport_height as f32 - CHROME_HEIGHT).max(0.0);
        self.script_viewport = (viewport_width as f32, page_height);
        self.js.set_viewport(viewport_width as f32, page_height);
        self.js.drain_pending_jobs();
        // The rendering step: `scroll` events, then rAF (compat round 5 1c).
        self.sync_scroll_from_js();
        self.fire_scroll_events(viewport_height);
        self.js.run_animation_frame_callbacks();
        self.sync_scroll_from_js();
        self.sync_url_from_js();

        // `:active` matches only while the left button is held over an
        // already-hovered element — capturing it as a bool here means a
        // mouse-still page hits the view cache every frame, while a
        // press/release cycle naturally produces two cache misses.
        let active = input.left_mouse_held && self.hovered_dom_path.is_some();
        let document_view = self.build_or_reuse_view(viewport_width, viewport_height, active);

        // Compute the deepest layout-box hit once: `path` feeds the next
        // frame's :hover/:focus styling, `node_id` feeds the click dispatch
        // below. Doing it before `clicked_link` matters because link
        // navigation rebuilds the JS runtime — handlers must run against
        // the page they were registered on, not the next one.
        let hover_hit = view::compute_hovered_hit_scrolled(
            input,
            &document_view.layout_root,
            &document_view.clips,
            &document_view.scrolls,
            &self.frame_scroll(),
            self.scroll_offset,
        );

        // The pointer's events and the click (compat round 5 1b —
        // `pointer.rs`): boundary and move events, `pointerdown` /
        // `mousedown` / focus on the press, `pointerup` / `mouseup` and the
        // click on the release — the click's default action through the
        // one activation path (1a). Same hit as `:hover`, so a cover takes
        // the click as in Chrome and a hidden / `pointer-events: none` /
        // inert element is never hit.
        self.js.set_person_input(!input.from_agent);
        let hit_path = hover_hit.as_ref().map(|hit| hit.path.clone());
        self.dispatch_pointer(
            input,
            pointer::page_point(input),
            hover_hit.as_ref().and_then(|hit| hit.node_id),
            hit_path,
        );
        self.sync_scroll_from_js();

        self.clamp_scroll(viewport_height, document_view.document_height);
        self.push_scroll_to_js(&document_view, viewport_width, viewport_height);
        // IntersectionObserver: after this frame's layout and scroll.
        self.js.update_intersection_observers(self.scroll_offset);
        // The next frame's style pass picks up `hovered_dom_path` — a
        // deliberate one-frame lag that keeps style and layout strictly
        // forward, no double-pass per frame required.
        //
        // The path is rebuilt from the hit's NodeId against the DOM, not
        // taken from the layout walk: layout drops `display:none` children
        // (<head>, <script>, <style>) and whitespace text, so layout child
        // indices drift from DOM child indices on any real page, and the
        // DOM-indexed consumers (:hover styling, focus) landed on the wrong
        // element. The layout path stays as the fallback for hits without
        // a NodeId.
        self.hovered_dom_path = hover_hit.map(|hit| {
            hit.node_id
                .and_then(|id| dom_path_for_node(&self.parsed_document.borrow(), id))
                .unwrap_or(hit.path)
        });

        self.js.set_person_input(false);
        // The frame's one drain (after input, timers and rAF).
        self.drain_activation_queue();
        let links = view::scrolled_links(
            &document_view.links,
            &document_view.scrolls,
            &document_view.clips,
            &self.frame_scroll(),
        );
        let hovered_href = self
            .hovered_link(input, &links)
            .map(|link| link.href.to_string());
        let hovered_action = self.hovered_chrome_action(input, viewport_width);
        profile::time_block("frame::assemble_display_commands", || {
            self.assemble_display_commands(
                viewport_width,
                &document_view,
                hovered_href.as_deref(),
                hovered_action,
            )
        })
    }

    // Tab: next focusable element after the focused one, in document order,
    // wrapping around. Only rendered elements are candidates.
    pub(super) fn focus_next(&mut self) {
        let rendered = match self.cached_view.as_ref() {
            Some(cached) => {
                let mut ids = std::collections::BTreeSet::new();
                collect_box_node_ids(&cached.view.layout_root, &mut ids);
                ids
            }
            None => return,
        };
        let (candidates, current) = {
            let document = self.parsed_document.borrow();
            let mut order = Vec::new();
            if let Some(&root) = document.roots().last() {
                collect_focusable(&document, root, &mut order);
            }
            let candidates: Vec<NodeId> = order
                .into_iter()
                .filter(|id| rendered.contains(id))
                .collect();
            let current = self
                .focused_dom_path
                .as_deref()
                .and_then(|path| node_id_for_dom_path(&document, path));
            (candidates, current)
        };
        if candidates.is_empty() {
            return;
        }
        let next = match current.and_then(|c| candidates.iter().position(|&id| id == c)) {
            Some(i) => candidates[(i + 1) % candidates.len()],
            None => candidates[0],
        };
        let path = dom_path_for_node(&self.parsed_document.borrow(), next);
        if path.is_some() {
            self.set_focus_path(path, FocusCause::Keyboard);
        }
    }

    /// The page area scripts see before the first frame (`matchMedia`,
    /// `screen`): the embedder's viewport width and page height (window
    /// minus chrome), CSS px. Every frame then tracks the real one.
    pub fn set_viewport(&mut self, width: usize, page_height: usize) {
        self.script_viewport = (width as f32, page_height as f32);
        self.js.set_viewport(width as f32, page_height as f32);
    }

    /// Switch JS determinism knobs (fixed clock, seeded `Math.random`).
    /// Re-installs the current document so the page's scripts run again
    /// under the new runtime — call it before the agent starts working.
    pub fn set_js_options(&mut self, options: js::JsOptions) {
        self.js_options = options;
        self.install_document_with_links(
            self.document_html.clone(),
            self.base_stylesheet.clone(),
            self.link_sheets.clone(),
            self.external_scripts.clone(),
        );
    }

    /// The document view the last `display_list` built (layout tree +
    /// link rects). `None` before the first frame of a document.
    pub fn current_view(&self) -> Option<Rc<DocumentView>> {
        self.cached_view.as_ref().map(|cached| cached.view.clone())
    }

    /// Increments every time a new document is installed (navigation,
    /// back/forward, refresh). See the field comment.
    pub fn document_generation(&self) -> u64 {
        self.document_generation
    }

    /// The element that currently has page focus, if any.
    pub fn focused_element(&self) -> Option<NodeId> {
        self.focused_node_id()
    }

    /// Ask the policy gate whether a navigation may start. Records what it
    /// decided (for risky or blocked actions) and returns false to stop it.
    pub(super) fn gate(
        &mut self,
        kind: policy::GatedKind,
        target: &net::Url,
        request: &crate::navigation::NavigationRequest,
        error_title: &'static str,
    ) -> bool {
        let method = request.method.as_str();
        let action = policy::GatedAction {
            kind,
            method: method.to_string(),
            target: target.clone(),
        };
        let decision = policy::decide(
            &mut self.agent_policy,
            self.input_from_agent,
            self.current_url.as_ref(),
            &action,
        );
        let allowed = matches!(
            decision,
            policy::PolicyDecision::Allowed | policy::PolicyDecision::Approved
        );
        if decision != policy::PolicyDecision::Allowed {
            if !allowed {
                // Origin + path only: a GET form puts field values (maybe a
                // password) in the query string.
                let path = target.path.split(['?', '#']).next().unwrap_or("");
                let what = match decision {
                    policy::PolicyDecision::Denied { remembered: true } => {
                        "refused (refused before)"
                    }
                    policy::PolicyDecision::Denied { .. } => "refused",
                    policy::PolicyDecision::Blocked => "blocked (not an allowed origin)",
                    _ => "held for the person's answer",
                };
                eprintln!(
                    "[policy] agent action {what}: {method} {}{path}",
                    policy::origin_of(target)
                );
            }
            if decision == policy::PolicyDecision::Held {
                // Ask mode: park the exact request until a person answers.
                self.held_navigation = Some(HeldNavigation {
                    action: action.clone(),
                    request: request.clone(),
                    error_title,
                });
            }
            self.policy_events
                .push(policy::PolicyEvent { action, decision });
        }
        allowed
    }

    /// The agent action waiting for a person's answer (Ask mode), if any.
    pub fn held_action(&self) -> Option<&policy::GatedAction> {
        self.held_navigation.as_ref().map(|held| &held.action)
    }

    /// Answer the held action. Approved: the parked request starts now
    /// (still as an agent navigation, so its redirect hops are gated).
    /// Refused: it's dropped and remembered for the session. Either way a
    /// policy event records the answer. Returns false if nothing was held.
    pub fn resolve_held(&mut self, approve: bool) -> bool {
        let Some(held) = self.held_navigation.take() else {
            return false;
        };
        if approve {
            if self.pending_navigation.is_some() {
                // Something else is already loading; refuse rather than
                // silently dropping the person's approval.
                self.policy_events.push(policy::PolicyEvent {
                    action: held.action,
                    decision: policy::PolicyDecision::Denied { remembered: false },
                });
                return true;
            }
            let previous = self.input_from_agent;
            self.input_from_agent = true;
            self.address_input = held.request.url.clone();
            self.address_bar_selected = false;
            self.address_bar_focused = false;
            self.spawn_navigation(held.request, held.error_title);
            self.input_from_agent = previous;
            self.policy_events.push(policy::PolicyEvent {
                action: held.action,
                decision: policy::PolicyDecision::Approved,
            });
        } else {
            self.agent_policy.record_denial(&held.action);
            self.policy_events.push(policy::PolicyEvent {
                action: held.action,
                decision: policy::PolicyDecision::Denied { remembered: false },
            });
        }
        true
    }

    /// The person changed the allowed sites while an action was held and
    /// its target is outside them now: drop it as the gate would have
    /// (`Blocked` — not a refusal, so nothing is remembered). Returns false
    /// if nothing was held.
    pub fn block_held(&mut self) -> bool {
        let Some(held) = self.held_navigation.take() else {
            return false;
        };
        self.policy_events.push(policy::PolicyEvent {
            action: held.action,
            decision: policy::PolicyDecision::Blocked,
        });
        true
    }

    /// Gate decisions (approved / denied / blocked) since the last call.
    pub fn take_policy_events(&mut self) -> Vec<policy::PolicyEvent> {
        std::mem::take(&mut self.policy_events)
    }

    /// Run the navigations and submissions activation queued (compat
    /// round 5 1a(b)) — once per frame and at the end of
    /// `install_document`. Each goes through the policy gate as the
    /// person's only when it was queued while a person's input event was
    /// being dispatched; anything a timer, rAF, a top-level script or the
    /// agent caused is the agent's (`from_agent`). A submit handler can
    /// queue more, so a few rounds.
    pub(super) fn drain_activation_queue(&mut self) {
        for _ in 0..8 {
            let queued = self.js.take_queued_actions();
            if queued.is_empty() {
                return;
            }
            for item in queued {
                let previous = self.input_from_agent;
                self.input_from_agent = !item.from_person;
                match item.action {
                    js::ActivationAction::Navigate(href) => self.navigate_to_href(&href),
                    js::ActivationAction::Submit(form) => self.try_submit_form(form),
                }
                self.input_from_agent = previous;
            }
        }
    }

    // Move page focus to `new_focus` (a DOM path), firing change/blur on
    // the old element and focus on the new one. Shared by click and Tab.
    // `cause` is recorded even when the target doesn't change: Tab onto
    // the element a click already focused shows the ring (Chrome does too).
    pub(super) fn set_focus_path(&mut self, new_focus: Option<Vec<usize>>, cause: FocusCause) {
        self.focus_from_keyboard = cause == FocusCause::Keyboard;
        if new_focus == self.focused_dom_path {
            return;
        }
        // Resolve both old and new paths in a single short-lived
        // borrow so the dispatch calls below (which re-borrow the
        // shared Document via the JsRuntime) don't conflict.
        let (old_id, new_id) = {
            let document = self.parsed_document.borrow();
            (
                self.focused_dom_path
                    .as_deref()
                    .and_then(|path| node_id_for_dom_path(&document, path)),
                new_focus
                    .as_deref()
                    .and_then(|path| node_id_for_dom_path(&document, path)),
            )
        };
        if let Some(id) = old_id {
            // `change` fires when focus leaves an input whose
            // value was edited during this focus session. Spec
            // order is change-then-blur, and it bubbles (modern
            // spec), so use `dispatch_event` not `dispatch_event_at`.
            // The dirty flag is set only by user keystrokes —
            // pure JS-driven `.value =` never trips it, matching
            // the HTML spec's "user committed change" semantics.
            if self.focused_input_dirty {
                self.js.dispatch_event(id, "change");
            }
            self.js.dispatch_event_at(id, "blur");
        }
        // Reset for the next focus session whether or not we
        // fired change — the new input starts with a clean slate.
        self.focused_input_dirty = false;
        if let Some(id) = new_id {
            self.js.dispatch_event_at(id, "focus");
        }
        self.focused_dom_path = new_focus;
    }

    // Painter's-algorithm assembly of the final command list:
    // page commands first, then link decorations, then the input caret —
    // all translated by the chrome height minus current scroll — and
    // finally the chrome strip painted last so it stays pinned on top
    // even as page content scrolls into the y < CHROME_HEIGHT band.
    fn assemble_display_commands(
        &self,
        viewport_width: usize,
        document_view: &DocumentView,
        hovered_href: Option<&str>,
        hovered_action: Option<ChromeAction>,
    ) -> Vec<render::DisplayCommand> {
        let tab_title = self
            .current_url
            .as_ref()
            .map(|url| url.host.as_str())
            .filter(|host| !host.is_empty())
            .unwrap_or("New Tab");
        let translate_y = CHROME_HEIGHT - self.scroll_offset;
        // `document_view` is shared behind `Rc` (the view cache hands out
        // refcount clones, so deep-cloning the whole struct would defeat the
        // cache). Only the page commands need an owned Vec because `translate`
        // mutates in place; links + layout_root stay borrowed. Element
        // scrolling is applied here, outside the cache (compat round 5 1c):
        // each `ScrollGroup` moves by its container's offset.
        let mut commands = render::translate(
            view::apply_scroll(
                &document_view.commands,
                &self.frame_scroll(),
                &document_view.scrolls,
            ),
            0.0,
            translate_y,
        );
        let links = view::scrolled_links(
            &document_view.links,
            &document_view.scrolls,
            &document_view.clips,
            &self.frame_scroll(),
        );
        commands.extend(render::translate(
            link_decoration_commands(&links, hovered_href),
            0.0,
            translate_y,
        ));
        // Page input caret rides on top of the page's own painted commands
        // and any link decorations, but underneath the chrome strip — same
        // z-order story as link underlines.
        let focused_node_id = self.focused_node_id();
        let (caret_dx, caret_dy) = focused_node_id.map_or((0.0, 0.0), |id| {
            self.frame_scroll().box_shift(&document_view.scrolls, id)
        });
        // The composition in progress, underlined (compat round 5 1e).
        if let Some(composition) = &self.composition
            && Some(composition.node) == focused_node_id
        {
            commands.extend(render::translate(
                view::composition_underline_commands(
                    &document_view.layout_root,
                    composition.node,
                    &composition.text,
                ),
                -caret_dx,
                translate_y - caret_dy,
            ));
        }
        commands.extend(render::translate(
            caret_commands_for_focused_input(
                &document_view.layout_root,
                focused_node_id,
                self.caret_on(),
            ),
            -caret_dx,
            translate_y - caret_dy,
        ));
        let is_https = self
            .current_url
            .as_ref()
            .is_some_and(|url| url.scheme.eq_ignore_ascii_case("https"));
        commands.extend(chrome_commands(ChromeState {
            viewport_width,
            address_input: &self.address_input,
            status_text: &self.status_text,
            status_color: self.status_color,
            address_bar_focused: self.address_bar_focused,
            address_bar_selected: self.address_bar_selected,
            show_caret: self.show_caret(),
            can_go_back: self.can_go_back(),
            can_go_forward: self.can_go_forward(),
            hovered_action,
            tab_title,
            is_https,
            tab_favicon: self.favicon.as_ref(),
            extras: self.chrome_extras,
        }));
        commands
    }

    // Cache-aware wrapper around `view::build_document_view`. The
    // function returns a `DocumentView` either by cloning a previously
    // computed one (if every input that style/layout/paint depends on is
    // unchanged) or by rerunning the full pipeline and refreshing the
    // cache. The caller treats the returned value the same way regardless;
    // the savings come purely from skipping redundant work on idle frames.
    //
    // Cache key components:
    //   - `Document::revision()` covers every DOM mutation that flows
    //     through the arena's mutating methods or through the JS bridge's
    //     attribute setters (which now call `document.touch()` themselves).
    //   - `viewport_width` drives layout. The page height (window minus
    //     chrome) reaches style only through `@media`, so the key holds the
    //     block results (`media_results`) and `vh_height` instead of the
    //     height — see `CachedView`.
    //   - `hover_path` / `focus_path` / `focus_from_keyboard` / `active`
    //     snapshot the interaction state that style_tree_with_state
    //     cascades into the styled tree; a hover transition, a press or a
    //     focus move (or just its cause — `:focus-visible`) flips one of
    //     them and forces a rebuild on that frame only. Checked / disabled
    //     state is attributes, so a toggle bumps `revision` instead.
    //   - `current_url`, `images`, and `font_data` change exclusively at
    //     install time, so `cached_view = None` in `install_document` covers
    //     them implicitly without a per-field comparison.
    //   - The sheet list (`parsed_stylesheets`, round 5 3c2) changes at
    //     runtime only through the DOM: a `<style>` added, removed or
    //     edited, a `<link>` connected, its sheet becoming active
    //     (`JsRuntime::run_link_tasks` touches the document) or its
    //     attributes changing — all bump `revision`;
    //     `refresh_stylesheets` rebuilds it on that same miss.
    //
    // Render failures don't get cached — we want the next frame to retry
    // a fresh build (the failure may have been transient).
    fn build_or_reuse_view(
        &mut self,
        viewport_width: usize,
        viewport_height: usize,
        active: bool,
    ) -> Rc<DocumentView> {
        let revision = self.parsed_document.borrow().revision();
        let page_height = (viewport_height as f32 - CHROME_HEIGHT).max(0.0) as usize;
        let media = css::media::MediaContext::new(viewport_width as f32, page_height as f32);
        // What the height would key a view that read it: compared against
        // the cached view's own `vh_height` (0 when its style didn't).
        let vh_height_for = |view: &DocumentView| {
            if view.style_reads_viewport_height {
                page_height
            } else {
                0
            }
        };
        if let Some(cached) = self.cached_view.as_ref()
            && cached.revision == revision
            && cached.viewport_width == viewport_width
            && cached.active == active
            && cached.hover_path == self.hovered_dom_path
            && cached.focus_path == self.focused_dom_path
            && cached.focus_from_keyboard == self.focus_from_keyboard
            && cached.vh_height == vh_height_for(&cached.view)
            && (!cached.view.reads_viewport_height || cached.page_height == page_height)
            // Last: the only part that costs something (one comparison per
            // `@media` block), and only worth it when the rest matched.
            && cached.media_results == media_bitset(&self.parsed_stylesheets, &media)
        {
            return Rc::clone(&cached.view);
        }
        // Cache miss: the DOM (revision), viewport, or interaction state
        // moved. Refresh the sheet list if the DOM changed since we last
        // did (no-op on a hover/focus-only miss — revision unchanged).
        self.refresh_stylesheets(revision);
        let media_results = media_bitset(&self.parsed_stylesheets, &media);
        let interaction = style::InteractionState {
            hover: self.hovered_dom_path.as_deref(),
            focus: self.focused_dom_path.as_deref(),
            // The :active path lights up only while the mouse is held over
            // the same node :hover already named, so we can reuse the hover
            // path here — saves a second Vec.
            active: if active {
                self.hovered_dom_path.as_deref()
            } else {
                None
            },
            focus_visible: self.focus_from_keyboard,
        };
        // Borrow scope keeps the document Ref out of the way of the
        // `set_status` mutation below in the error branch, and out of the
        // way of `self.cached_view = ...` on the success branch.
        // Wall clock for the `[mb-budget]` watchdog only — stderr, never
        // observations (the determinism exception in state/budget.rs).
        let started = std::time::Instant::now();
        let layout_result = profile::time_block("frame::build_document_view", || {
            let document = self.parsed_document.borrow();
            build_document_view(
                &document,
                &self.parsed_stylesheets,
                viewport_width,
                page_height,
                self.current_url.as_ref(),
                &self.images,
                interaction,
            )
        });
        let url = self.current_url.as_ref().map(|u| u.to_string());
        if let Some(line) =
            budget::report(started.elapsed(), budget::budget(), url.as_deref(), || {
                self.parsed_document.borrow().live_node_count()
            })
        {
            eprintln!("{line}");
        }
        match layout_result {
            Ok(view) => {
                let shared = Rc::new(view);
                // A new layout: offsets clamped to the new ranges, gone
                // containers dropped; scripts get the new containers.
                self.element_scroll.reconcile(&shared.scrolls);
                self.scroll_boxes_dirty = true;
                // Refresh the layout-geometry map the JS bridge serves to
                // getBoundingClientRect / offset* / client*. Built only here
                // (on a real build, i.e. layout changed) and folded against
                // the current scroll so coordinates are content-viewport
                // relative. JS reads it next frame — the accepted one-frame
                // lag (SPA Tier 1 #6).
                let mut rects = HashMap::new();
                collect_layout_rects(&shared.layout_root, &shared.scrolls, &mut rects);
                self.js.set_layout_rects(rects);
                self.js.set_layout_scroll(self.scroll_offset);
                self.cached_view = Some(CachedView {
                    revision,
                    viewport_width,
                    media_results,
                    vh_height: vh_height_for(&shared),
                    page_height,
                    hover_path: self.hovered_dom_path.clone(),
                    focus_path: self.focused_dom_path.clone(),
                    focus_from_keyboard: self.focus_from_keyboard,
                    active,
                    view: Rc::clone(&shared),
                });
                shared
            }
            Err(build_error) => {
                eprintln!("{build_error}");
                self.set_status("render failed", crate::palette::Tone::Stop);
                // Tear down any stale cached view from before the failure
                // so a subsequent recovery rebuilds against current inputs.
                self.cached_view = None;
                Rc::new(DocumentView {
                    commands: Vec::new(),
                    links: Vec::new(),
                    // Empty fallback root so downstream hit-testing can run safely.
                    layout_root: layout::LayoutBox {
                        box_type: layout::BoxType::AnonymousBlock,
                        dimensions: layout::Dimensions::default(),
                        children: Vec::new(),
                    },
                    clips: layout::ClipTable::default(),
                    scrolls: layout::ScrollTable::default(),
                    reads_viewport_height: false,
                    style_reads_viewport_height: false,
                    document_height: 0.0,
                })
            }
        }
    }

    // Refresh the document-order sheet list (`parsed_stylesheets`, compat
    // round 5 3c2) from the live DOM. Memoised on the document revision: a
    // hover/focus/viewport-only rebuild leaves the revision alone and
    // short-circuits here, so the tree walk only runs when the DOM actually
    // changed (the only thing that can add, remove, or edit a `<style>`, or
    // connect a link or activate its sheet); only new sources are parsed.
    // This is what makes JS-injected CSS (styled-components / emotion / MUI
    // / `el = createElement('style')`) apply on the very next frame.
    fn refresh_stylesheets(&mut self, revision: u64) {
        if self.inline_style_revision == Some(revision) {
            return;
        }
        self.refresh_link_stylesheet();
        self.js.refresh_sheet_list(
            &mut self.sheet_list,
            &mut self.parsed_stylesheets,
            &self.base_stylesheet,
        );
        self.inline_style_revision = Some(revision);
    }

    /// Recompose the external CSS text (`stylesheet`) from the per-link
    /// sheets when what decides it changed (compat round 5 3c —
    /// `js/links.rs`). Every such change moves the document revision, so
    /// this rides the sheet list's memo. Text only — the cascade reads the
    /// sheet list.
    fn refresh_link_stylesheet(&mut self) {
        let key = self.js.link_sheet_key();
        if self.link_sheet_key.as_ref() == Some(&key) {
            return;
        }
        let linked = self.js.compose_link_sheets(&key);
        self.stylesheet = js::links::with_base(&self.base_stylesheet, &linked);
        self.link_sheet_key = Some(key);
    }

    /// Rewrite every active `<link>` sheet's text (the compat probe's
    /// `:defined` what-if; round 5 3c2 — the external CSS is no longer one
    /// sheet to replace). The next frame restyles.
    pub fn rewrite_link_sheets(&mut self, f: impl FnMut(&str) -> String) {
        self.js.rewrite_link_sheets(f);
    }

    /// Reports whether the browser has *time-driven* visual changes
    /// that need a follow-up frame even with no input: the caret blink
    /// (the address bar owns focus and isn't in select-all mode) or any
    /// live JS-side timer or `requestAnimationFrame` callback
    /// (`js.has_pending_work()`). Hover, click, scroll and keyboard
    /// changes are event-driven — the shell redraws on those anyway.
    /// In-flight navigations ride the `navigation_wake` hook instead.
    ///
    /// A window should pace itself with `next_frame_delay`, which says
    /// *when*: spinning on this re-renders the page every frame while
    /// the caret blinks (idle CPU at 100%).
    pub fn wants_continuous_redraw(&self) -> bool {
        let caret_blinking = self.address_bar_focused && !self.address_bar_selected;
        caret_blinking || self.js.has_pending_work()
    }

    /// The caret blink clock for the next frame, in ms on any steady clock
    /// (a window's time since it opened). Without it frames blink by frame
    /// count — fine at 60 fps, wrong for a window that sleeps between
    /// frames. Applies to the next `display_list` only: an agent frame in
    /// between never sees it (its pixels stay independent of the wall
    /// clock).
    pub fn set_caret_clock(&mut self, now_ms: u64) {
        self.caret_clock = Some(now_ms);
    }

    /// How long a window may sleep before the next frame with no input,
    /// `None` = until input (or a navigation wake): the next caret toggle
    /// (at `now_ms` on the `set_caret_clock` clock), the next JS timer
    /// deadline (engine clock), or now for a `requestAnimationFrame`
    /// callback (the window paces those to its frame rate). Read after a
    /// frame.
    pub fn next_frame_delay(&self, now_ms: u64) -> Option<std::time::Duration> {
        use std::time::Duration;
        let mut next: Option<Duration> = None;
        let mut sooner = |delay: Duration| next = Some(next.map_or(delay, |n| n.min(delay)));
        // +1 ms: a wake-up a hair early (ms rounding) would find the
        // toggle or timer not yet due and need a second frame.
        if self.caret_blinking() {
            sooner(Duration::from_millis(
                CARET_BLINK_MS - now_ms % CARET_BLINK_MS + 1,
            ));
        }
        if self.js.has_animation_frame_callbacks() {
            sooner(Duration::ZERO);
        }
        if let Some(deadline) = self.js.next_timer_deadline() {
            let now = self.js.clock_now_ms();
            sooner(if deadline <= now {
                Duration::ZERO
            } else {
                Duration::from_millis(deadline - now + 1)
            });
        }
        next
    }

    /// A caret is on screen and blinking: the address bar's, or a focused
    /// page text field's (the caret `assemble_display_commands` paints).
    fn caret_blinking(&self) -> bool {
        if self.address_bar_focused {
            return !self.address_bar_selected;
        }
        let Some(id) = self.focused_node_id() else {
            return false;
        };
        self.cached_view
            .as_ref()
            .is_some_and(|cached| view::field_caret_rect(&cached.view.layout_root, id).is_some())
    }

    /// The blink phase this frame paints: by the window's caret clock when
    /// it set one, else 30 frames on / 30 off.
    pub(super) fn caret_on(&self) -> bool {
        match self.frame_caret_clock {
            Some(ms) => (ms / CARET_BLINK_MS).is_multiple_of(2),
            None => (self.frame_index / 30).is_multiple_of(2),
        }
    }

    /// Install the cross-thread wake hook that the navigation worker
    /// invokes after `load_remote_document` completes. The shell binds
    /// this to its winit `EventLoopProxy` on the first frame; tests
    /// (and any embedder that drives `display_list` synchronously)
    /// leave it `None` and the change is invisible — the `try_recv`
    /// inside `poll_pending_navigation` still drains a finished load
    /// whenever the next frame happens to run.
    pub fn set_navigation_wake(&mut self, hook: Arc<dyn Fn() + Send + Sync>) {
        self.navigation_wake = Some(NavigationWake::from_arc(hook));
    }

    /// Resolve `focused_dom_path` to a `NodeId` against the current
    /// document, memoised against the path + document revision. The
    /// caret renderer hits this every frame, so the cache turns what
    /// was a per-frame DOM walk into a single-pointer comparison on
    /// idle frames. The cache invalidates automatically when either
    /// the focus path or the document revision changes.
    fn focused_node_id(&self) -> Option<NodeId> {
        let revision = self.parsed_document.borrow().revision();
        if let Some(cache) = self.focused_node_cache.borrow().as_ref()
            && cache.revision == revision
            && cache.path == self.focused_dom_path
        {
            return cache.node_id;
        }
        let resolved = self
            .focused_dom_path
            .as_deref()
            .and_then(|path| node_id_for_dom_path(&self.parsed_document.borrow(), path));
        *self.focused_node_cache.borrow_mut() = Some(FocusCache {
            path: self.focused_dom_path.clone(),
            revision,
            node_id: resolved,
        });
        resolved
    }
}

// Recursive helper that appends every `<script>` body found under `node` to
// `out`, in document (tree) order. Each entry is paired with a label used
// for error reporting: external scripts (with a `src` attribute) keep the
// raw `src` value; inline scripts get a synthetic `{page_url}#inline-N` (page
// URL without query) where `N` is a 0-based index per inline script in
// document order — the label script error locations print.
// `inline_counter` is threaded through the recursion so siblings and nested
// trees share a single sequence — that keeps the labels stable across the
// whole document. A `src` whose body is missing from the map silently
// produces no entry (fetch failure already logged upstream). Recursion stops
// at the script tag itself so a `<script>` is captured exactly once.
/// One document `<script>` to run: its text, the label errors are located
/// by, and the element (`document.currentScript`).
struct ScriptSource {
    source: String,
    url: String,
    node: NodeId,
    /// Classic, module or import map (round 5 3d).
    kind: ScriptKind,
    /// `nomodule` is set — runs today, skipped once modules run (round 5
    /// 3d); counted apart for the probe's ③ (P1).
    nomodule: bool,
    /// When it runs relative to the end of parsing (round 5 3a).
    timing: ScriptTiming,
}

/// When a document script runs (compat round 5 3a). HTML runs a
/// parser-blocking script where the parser meets it, an `async` one as
/// soon as it arrives, a `defer` one after parsing, before
/// `DOMContentLoaded`. Every body is fetched before the document is
/// installed, so `async` is approximated as "at the end of parsing, before
/// the deferred ones, in document order" — a cached async script also
/// runs before `DOMContentLoaded` in Chrome, and later would miss the
/// listeners it adds for that event (docs/compat-round5.md 3a).
/// What a document `<script>` is (compat round 5 3d).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ScriptKind {
    Classic,
    /// `src` set: `url` is its absolute URL and `source` the pre-fetched
    /// body (`fetched` false = missing — `error`).
    ModuleExternal {
        fetched: bool,
    },
    /// `url` is its `{page}#module-{n}` label.
    ModuleInline,
    /// `source` is the map's JSON text; merged where the parser meets it.
    ImportMap,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ScriptTiming {
    Blocking,
    Async,
    Defer,
}

impl ScriptTiming {
    /// `async` / `defer` only mean something on an external script (an
    /// inline classic ignores both — HTML); `async` wins over `defer`.
    fn of_classic(element: &dom::ElementData) -> Self {
        if !element.attributes.contains_key("src") {
            ScriptTiming::Blocking
        } else if element.attributes.contains_key("async") {
            ScriptTiming::Async
        } else if element.attributes.contains_key("defer") {
            ScriptTiming::Defer
        } else {
            ScriptTiming::Blocking
        }
    }

    /// A module script is deferred unless it has `async` (inline ones
    /// too — HTML).
    fn of_module(element: &dom::ElementData) -> Self {
        if element.attributes.contains_key("async") {
            ScriptTiming::Async
        } else {
            ScriptTiming::Defer
        }
    }
}

fn collect_script_sources(
    document: &dom::Document,
    node_id: NodeId,
    externals: &HashMap<String, String>,
    page_url: &str,
    inline_counter: &mut usize,
    out: &mut Vec<ScriptSource>,
) {
    let Some(node) = document.get(node_id) else {
        return;
    };
    if let NodeType::Element(elem) = &node.node_type
        && elem.tag_name.eq_ignore_ascii_case("script")
    {
        // HTML spec: only "classic" script types execute as JS. Real
        // pages routinely embed `<script type="application/ld+json">`
        // (SEO metadata) and `<script type="application/json">`
        // (config blocks); evaluating those as JS produces spurious
        // SyntaxErrors. ES modules (`type="module"`) need a module
        // loader the toy doesn't have — skipping them avoids running
        // module code in a script context where `import` / `export`
        // would also fail to parse.
        let type_attr = elem.attributes.get("type").map(String::as_str);
        if is_module_script_type(type_attr) {
            collect_module_script(document, node_id, elem, externals, page_url, out);
            return;
        }
        if is_import_map_type(type_attr) {
            // An external import map is not a thing (HTML) — ignored.
            if !elem.attributes.contains_key("src") {
                out.push(ScriptSource {
                    source: script_text(document, node_id),
                    url: String::new(),
                    node: node_id,
                    kind: ScriptKind::ImportMap,
                    nomodule: false,
                    timing: ScriptTiming::Blocking,
                });
            }
            return;
        }
        if !is_classic_script_type(type_attr) {
            return;
        }
        let nomodule = elem.attributes.contains_key("nomodule");
        if nomodule {
            // Modules run (round 5 3d): a `nomodule` classic is the
            // fallback for browsers without them — skipped (HTML).
            return;
        }
        let timing = ScriptTiming::of_classic(elem);
        if let Some(src) = elem.attributes.get("src") {
            if let Some(body) = externals.get(src) {
                out.push(ScriptSource {
                    source: body.clone(),
                    url: src.clone(),
                    node: node_id,
                    kind: ScriptKind::Classic,
                    nomodule,
                    timing,
                });
            }
            return;
        }
        let mut source = String::new();
        for child_id in &node.children {
            if let Some(NodeType::Text(text)) = document.get(*child_id).map(|n| &n.node_type) {
                source.push_str(text);
            }
        }
        if !source.trim().is_empty() {
            // `{page url without query}#inline-{n}`, n counting from 0 —
            // the label error locations print (docs/compat-round3.md 0.5).
            let page = crate::js::error_location::display_url(page_url);
            out.push(ScriptSource {
                source,
                url: format!("{page}#inline-{inline_counter}"),
                node: node_id,
                kind: ScriptKind::Classic,
                nomodule,
                timing,
            });
            *inline_counter += 1;
        }
        return;
    }
    for child in &node.children {
        collect_script_sources(document, *child, externals, page_url, inline_counter, out);
    }
}

/// A document `<script type=module>` (compat round 5 3d): external ones
/// carry their absolute URL and pre-fetched body (MIME-checked by
/// `resource::load_scripts`), inline ones a `{page}#module-{n}` label (`n`
/// counts the document's inline modules — the classic `#inline-n` labels
/// keep their numbers).
fn collect_module_script(
    document: &dom::Document,
    node_id: NodeId,
    elem: &dom::ElementData,
    externals: &HashMap<String, String>,
    page_url: &str,
    out: &mut Vec<ScriptSource>,
) {
    let timing = ScriptTiming::of_module(elem);
    if let Some(src) = elem.attributes.get("src") {
        crate::js::note_module_script();
        let body = externals.get(src);
        out.push(ScriptSource {
            source: body.cloned().unwrap_or_default(),
            url: crate::js::resolve_module_src(page_url, src),
            node: node_id,
            kind: ScriptKind::ModuleExternal {
                fetched: body.is_some(),
            },
            nomodule: false,
            timing,
        });
        return;
    }
    let source = script_text(document, node_id);
    if source.trim().is_empty() {
        return;
    }
    crate::js::note_module_script();
    let n = out
        .iter()
        .filter(|s| s.kind == ScriptKind::ModuleInline)
        .count();
    let page = crate::js::error_location::display_url(page_url);
    out.push(ScriptSource {
        source,
        url: format!("{page}#module-{n}"),
        node: node_id,
        kind: ScriptKind::ModuleInline,
        nomodule: false,
        timing,
    });
}

/// A script element's text: its direct Text children.
fn script_text(document: &dom::Document, node_id: NodeId) -> String {
    let mut text = String::new();
    if let Some(node) = document.get(node_id) {
        for child_id in &node.children {
            if let Some(NodeType::Text(chunk)) = document.get(*child_id).map(|n| &n.node_type) {
                text.push_str(chunk);
            }
        }
    }
    text
}

/// The document's `@media` block results, packed (the view cache key).
fn media_bitset(sheets: &[css::Stylesheet], media: &css::media::MediaContext) -> Vec<u64> {
    css::media::media_bitset(sheets.iter().map(|sheet| sheet.media.as_slice()), media)
}

// Walk the laid-out box tree and record each element's geometry into a
// `NodeId -> ElementRect` map for the JS bridge (getBoundingClientRect &
// co.). Anonymous boxes carry no NodeId and are skipped (their children are
// still visited). `scroll` is the current page scroll, subtracted from `y`
// so the rects are content-viewport relative rather than document absolute.
// Rects are border-box for x/y/width/height and padding-box for client_*.
fn collect_layout_rects(
    layout_box: &layout::LayoutBox,
    scrolls: &layout::ScrollTable,
    out: &mut HashMap<NodeId, js::ElementRect>,
) {
    let node = match &layout_box.box_type {
        layout::BoxType::BlockNode(n)
        | layout::BoxType::FlexNode(n)
        | layout::BoxType::GridNode(n)
        | layout::BoxType::TableNode(n) => Some(n),
        layout::BoxType::AnonymousBlock => None,
    };
    // A `::before`/`::after` box (compat round 5 4a) carries its host's
    // id but isn't the host's box — `getBoundingClientRect` leaves it out.
    if node.is_some_and(|n| n.is_generated()) {
        return;
    }
    if let Some(node_id) = node.map(|n| n.node_id) {
        let d = &layout_box.dimensions;
        out.insert(
            node_id,
            js::ElementRect {
                x: d.content.x - d.padding.left - d.border.left,
                y: d.content.y - d.padding.top - d.border.top,
                width: d.border.left
                    + d.padding.left
                    + d.content.width
                    + d.padding.right
                    + d.border.right,
                height: d.border.top
                    + d.padding.top
                    + d.content.height
                    + d.padding.bottom
                    + d.border.bottom,
                client_width: d.padding.left + d.content.width + d.padding.right,
                client_height: d.padding.top + d.content.height + d.padding.bottom,
                container: scroll::container_of(scrolls, node_id),
                pin_link: scrolls.frame(node_id).map(|frame| frame.link),
            },
        );
    }
    for child in &layout_box.children {
        collect_layout_rects(child, scrolls, out);
    }
}

// Whether a `<script type="...">` value identifies a *classic* script
// (i.e. the kind we should hand to the JS engine). Per HTML spec the
// type attribute's value, case-insensitively trimmed of leading and
// trailing ASCII whitespace, runs through these rules:
//
//   - missing or empty → classic
//   - "module" → ES module (we don't run it; future module-loader work)
//   - "importmap" → import map data (we don't run it)
//   - any of the JavaScript MIME-type aliases → classic
//   - anything else (json, ld+json, application/x-handlebars-template, …)
//     is a *data block* and must NOT execute
//
// The MIME alias list mirrors the spec's "JavaScript MIME type" table
// (text/javascript and friends). MIME parameters like ";version=1.7"
// are stripped before matching since real pages occasionally include
// them. Any leading/trailing whitespace on the attribute value is
// trimmed too — `type=" text/javascript "` is technically malformed
// but appears in older hand-written HTML.
pub(crate) fn is_classic_script_type(type_attr: Option<&str>) -> bool {
    let Some(value) = type_attr else {
        return true;
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return true;
    }
    // Strip MIME parameters (everything after the first `;`) before
    // matching. The spec's "JavaScript MIME type" check is essentially
    // a lookup against the bare type/subtype.
    let bare = trimmed
        .split_once(';')
        .map(|(prefix, _)| prefix.trim())
        .unwrap_or(trimmed);
    matches!(
        bare.to_ascii_lowercase().as_str(),
        "application/ecmascript"
            | "application/javascript"
            | "application/x-ecmascript"
            | "application/x-javascript"
            | "text/ecmascript"
            | "text/javascript"
            | "text/javascript1.0"
            | "text/javascript1.1"
            | "text/javascript1.2"
            | "text/javascript1.3"
            | "text/javascript1.4"
            | "text/javascript1.5"
            | "text/jscript"
            | "text/livescript"
            | "text/x-ecmascript"
            | "text/x-javascript"
    )
}

/// `type="module"` (ASCII case-insensitive, trimmed — HTML).
pub(crate) fn is_module_script_type(type_attr: Option<&str>) -> bool {
    type_attr.is_some_and(|t| t.trim().eq_ignore_ascii_case("module"))
}

/// `type="importmap"` (compat round 5 3d).
pub(crate) fn is_import_map_type(type_attr: Option<&str>) -> bool {
    type_attr.is_some_and(|t| t.trim().eq_ignore_ascii_case("importmap"))
}

/// A `<script>` has non-blank text among its text children (what an
/// inline script would run).
pub(crate) fn has_script_text(document: &dom::Document, script: NodeId) -> bool {
    document.get(script).is_some_and(|node| {
        node.children.iter().any(|&child| {
            matches!(document.get(child).map(|n| &n.node_type), Some(NodeType::Text(t)) if !t.trim().is_empty())
        })
    })
}

/// The page area scripts see until the embedder says otherwise — the
/// agent's default (`MediaContext::DESKTOP`, 1280 × 800).
const DEFAULT_SCRIPT_VIEWPORT: (f32, f32) = (1280.0, 800.0);

/// Half a caret blink, ms: on this long, then off this long (30 frames at
/// 60 fps — what the frame-count cadence gives).
const CARET_BLINK_MS: u64 = 500;

pub fn page_step(viewport_height: usize) -> f32 {
    (viewport_height as f32 - CHROME_HEIGHT - 24.0).max(24.0)
}

// Append `ch` to the focused input's `value` attribute. Returns true when
// the value actually changed — that's the signal the caller uses to fire
// the `input` event and mark the input dirty. Silent no-op (returns false)
// when the slot has been removed by a previous handler or the focused
// element is not an `<input>` or `<textarea>`.
fn push_char_to_input_value(
    document: &Rc<RefCell<dom::Document>>,
    node_id: NodeId,
    ch: char,
) -> bool {
    let mut document = document.borrow_mut();
    let Some(elem) = document.element_data_mut(node_id) else {
        return false;
    };
    if !is_text_field(elem) {
        return false;
    }
    let mut value = elem.attributes.get("value").cloned().unwrap_or_default();
    value.push(ch);
    elem.attributes.insert("value".into(), value);
    // The keystroke went through `element_data_mut`, which doesn't bump the
    // Document's revision on its own — touch explicitly so the next frame's
    // view cache rebuilds and the user actually sees the new caret position
    // and value text rather than a stale paint.
    document.touch();
    true
}

// Pop the last character off the focused field's `value` attribute.
// Returns true only when there was a character to pop — pop on an empty
// value reports false so the caller can skip the `input` event (real
// browsers don't fire `input` when there's no actual change).
fn pop_char_from_input_value(document: &Rc<RefCell<dom::Document>>, node_id: NodeId) -> bool {
    let mut document = document.borrow_mut();
    let Some(elem) = document.element_data_mut(node_id) else {
        return false;
    };
    if !is_text_field(elem) {
        return false;
    }
    let mut value = elem.attributes.get("value").cloned().unwrap_or_default();
    if value.is_empty() {
        return false;
    }
    value.pop();
    elem.attributes.insert("value".into(), value);
    document.touch();
    true
}

/// Single source of truth for "is this a field a person types into?":
/// `<textarea>` and the text-like `<input>` types (compat round 5 1a — the
/// tag alone let typed characters land in a checkbox's or a submit
/// button's `value`). The typing path, Backspace and the agent's `type`
/// all ask this.
pub fn is_text_field(element: &dom::ElementData) -> bool {
    match element.tag_name.as_str() {
        "textarea" => true,
        "input" => matches!(
            element
                .attributes
                .get("type")
                .map(|t| t.trim().to_ascii_lowercase())
                .as_deref(),
            None | Some("" | "text" | "email" | "search" | "url" | "tel" | "number" | "password")
        ),
        _ => false,
    }
}

/// What the keyboard does on a focused element (compat round 5 1a, D3).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct KeyboardKind {
    pub(super) is_textarea: bool,
    /// Enter activates it: a link, a button, a button-type input, a summary.
    pub(super) enter_activates: bool,
    /// Space activates it (on keyup): a button, a checkbox or radio, a
    /// button-type input, a summary — not a link.
    pub(super) space_activates: bool,
    /// Enter submits its form implicitly: a text field, checkbox, radio.
    pub(super) submits_implicitly: bool,
}

pub(super) fn keyboard_kind(document: &dom::Document, id: NodeId) -> KeyboardKind {
    let Some(element) = document.element_data(id) else {
        return KeyboardKind::default();
    };
    let input_type = element
        .attributes
        .get("type")
        .map(|t| t.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let summary = element.tag_name == "summary"
        && document
            .get(id)
            .and_then(|n| n.parent)
            .is_some_and(|parent| {
                document
                    .element_data(parent)
                    .is_some_and(|p| p.tag_name == "details")
                    && document.get(parent).is_some_and(|p| {
                        p.children.iter().copied().find(|&c| {
                            document
                                .element_data(c)
                                .is_some_and(|e| e.tag_name == "summary")
                        }) == Some(id)
                    })
            });
    let button_input = element.tag_name == "input"
        && matches!(input_type.as_str(), "submit" | "reset" | "button" | "image");
    let checkable =
        element.tag_name == "input" && matches!(input_type.as_str(), "checkbox" | "radio");
    let link = matches!(element.tag_name.as_str(), "a" | "area")
        && element.attributes.contains_key("href");
    let button = element.tag_name == "button" || button_input || summary;
    KeyboardKind {
        is_textarea: element.tag_name == "textarea",
        enter_activates: link || button,
        space_activates: button || checkable,
        submits_implicitly: checkable || (element.tag_name == "input" && is_text_field(element)),
    }
}

// (node, event type without the "on", handler source) for every `on*`
// attribute, in document order.
fn collect_inline_handlers(
    document: &dom::Document,
    id: NodeId,
    out: &mut Vec<(NodeId, String, String)>,
) {
    let Some(node) = document.get(id) else {
        return;
    };
    if let NodeType::Element(elem) = &node.node_type {
        for (name, value) in &elem.attributes {
            let lower = name.to_ascii_lowercase();
            if let Some(event) = lower.strip_prefix("on")
                && !event.is_empty()
                && event.chars().all(|c| c.is_ascii_alphabetic())
            {
                out.push((id, event.to_string(), value.clone()));
            }
        }
    }
    for &child in &node.children {
        collect_inline_handlers(document, child, out);
    }
}

/// Nodes with a box Tab may stop at: rendered, and neither
/// `visibility: hidden` nor inert (compat round 4 step 1a).
fn collect_box_node_ids(
    layout_box: &layout::LayoutBox,
    out: &mut std::collections::BTreeSet<NodeId>,
) {
    match &layout_box.box_type {
        layout::BoxType::BlockNode(node)
        | layout::BoxType::FlexNode(node)
        | layout::BoxType::GridNode(node)
        | layout::BoxType::TableNode(node) => {
            // A generated box is its host's, not a focus stop of its own.
            if node.is_generated() {
                return;
            }
            if !node.visibility_hidden() && !node.inert() {
                out.insert(node.node_id);
            }
        }
        layout::BoxType::AnonymousBlock => {}
    }
    for child in &layout_box.children {
        collect_box_node_ids(child, out);
    }
}

/// The `href` of the nearest `<a href>`/`<area href>` at or above `id` —
/// the link a click on `id` follows.
// Sequential-focus candidates: links with href, form controls (not
// hidden / disabled), and anything with tabindex >= 0. Document order;
// positive tabindex ordering isn't modelled.
fn collect_focusable(document: &dom::Document, id: NodeId, out: &mut Vec<NodeId>) {
    let Some(node) = document.get(id) else {
        return;
    };
    if let NodeType::Element(elem) = &node.node_type {
        let attr = |name: &str| elem.attributes.get(name);
        let tabindex = attr("tabindex").and_then(|v| v.trim().parse::<i32>().ok());
        let focusable = match tabindex {
            Some(t) if t < 0 => false,
            Some(_) => true,
            None => match elem.tag_name.as_str() {
                "a" => attr("href").is_some(),
                "button" | "select" | "textarea" => true,
                // A details' summary (compat round 5 1a — Enter / Space
                // toggle it).
                "summary" => node.parent.is_some_and(|parent| {
                    document.get(parent).is_some_and(|p| {
                        document
                            .element_data(parent)
                            .is_some_and(|d| d.tag_name == "details")
                            && p.children.iter().copied().find(|&c| {
                                document
                                    .element_data(c)
                                    .is_some_and(|e| e.tag_name == "summary")
                            }) == Some(id)
                    })
                }),
                "input" => !attr("type").is_some_and(|t| t.trim().eq_ignore_ascii_case("hidden")),
                _ => false,
            },
        };
        if focusable && attr("disabled").is_none() && attr("hidden").is_none() {
            out.push(id);
        }
    }
    for &child in &node.children {
        collect_focusable(document, child, out);
    }
}

// Inverse of `node_id_for_dom_path`: child indices from the last root.
fn dom_path_for_node(document: &dom::Document, id: NodeId) -> Option<Vec<usize>> {
    let root = *document.roots().last()?;
    let mut path = Vec::new();
    let mut current = id;
    while current != root {
        let parent = document.get(current)?.parent?;
        let index = document
            .get(parent)?
            .children
            .iter()
            .position(|&c| c == current)?;
        path.push(index);
        current = parent;
    }
    path.reverse();
    Some(path)
}

/// HTML "find a potential indicated element": the first element whose
/// `id` is the fragment (as written, then percent-decoded), else the first
/// `<a name>` of the decoded fragment. Empty → none (`#top` too — it only
/// scrolls).
fn indicated_element(document: &dom::Document, fragment: &str) -> Option<NodeId> {
    if fragment.is_empty() {
        return None;
    }
    let decoded = percent_decode(fragment);
    if let Some(found) = find_by_id_attr(document, fragment) {
        return Some(found);
    }
    if decoded.is_empty() {
        return None;
    }
    if let Some(found) = find_by_id_attr(document, &decoded) {
        return Some(found);
    }
    document.roots().iter().find_map(|&root| {
        first_descendant_or_self(document, root, &|e| {
            e.tag_name == "a" && e.attributes.get("name").is_some_and(|v| *v == decoded)
        })
    })
}

/// `%XX` → byte, as UTF-8 (lossy); anything else kept.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(&h), Some(&l)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(h), Some(l)) = (hex(h), hex(l))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn find_by_id_attr(document: &dom::Document, value: &str) -> Option<NodeId> {
    document.roots().iter().find_map(|&root| {
        first_descendant_or_self(document, root, &|e| {
            e.attributes.get("id").is_some_and(|v| v == value)
        })
    })
}

fn first_descendant(
    document: &dom::Document,
    id: NodeId,
    pred: &dyn Fn(&dom::ElementData) -> bool,
) -> Option<NodeId> {
    document
        .get(id)?
        .children
        .iter()
        .find_map(|&child| first_descendant_or_self(document, child, pred))
}

fn first_descendant_or_self(
    document: &dom::Document,
    id: NodeId,
    pred: &dyn Fn(&dom::ElementData) -> bool,
) -> Option<NodeId> {
    if document.element_data(id).is_some_and(pred) {
        return Some(id);
    }
    first_descendant(document, id, pred)
}

// Walks the form subtree and collects (name, value) pairs from every
// text field (`<input>` / `<textarea>`) with a `name` attribute. Fields
// without `name` are not submittable per the HTML spec — same rule
// real browsers apply. Recursive so fields nested inside
// `<div>`/`<fieldset>` still surface.
fn collect_form_data(document: &dom::Document, form_id: NodeId) -> Vec<(String, String)> {
    let mut out = Vec::new();
    walk_form_subtree(document, form_id, &mut out);
    out
}

fn walk_form_subtree(document: &dom::Document, node_id: NodeId, out: &mut Vec<(String, String)>) {
    let Some(node) = document.get(node_id) else {
        return;
    };
    if let NodeType::Element(elem) = &node.node_type
        && let Some(name) = elem.attributes.get("name")
        && !elem.attributes.contains_key("disabled")
    {
        match elem.tag_name.as_str() {
            "input" => {
                let input_type = elem
                    .attributes
                    .get("type")
                    .map(|t| t.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                match input_type.as_str() {
                    // Buttons only submit their value when they're the
                    // submitter; the toy doesn't track which one was.
                    "submit" | "button" | "reset" | "image" | "file" => {}
                    // Unchecked boxes aren't part of the form data at all;
                    // a checked one without a value sends "on".
                    "checkbox" | "radio" => {
                        if elem.attributes.contains_key("checked") {
                            let value = elem
                                .attributes
                                .get("value")
                                .cloned()
                                .unwrap_or_else(|| "on".into());
                            out.push((name.clone(), value));
                        }
                    }
                    _ => {
                        let value = elem.attributes.get("value").cloned().unwrap_or_default();
                        out.push((name.clone(), value));
                    }
                }
            }
            "textarea" => {
                let value = elem.attributes.get("value").cloned().unwrap_or_else(|| {
                    // Untouched <textarea>: its text content is the value.
                    node.children
                        .iter()
                        .filter_map(|c| document.text(*c))
                        .collect::<String>()
                });
                out.push((name.clone(), value));
            }
            "select" => {
                if let Some(value) = selected_option_value(document, node_id) {
                    out.push((name.clone(), value));
                }
            }
            _ => {}
        }
    }
    for child in &node.children {
        walk_form_subtree(document, *child, out);
    }
}

/// The `<option>` a `<select>` submits: the one marked `selected`, else
/// the first. Its `value` attribute, falling back to its text.
fn selected_option_value(document: &dom::Document, select_id: NodeId) -> Option<String> {
    fn options(document: &dom::Document, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(node) = document.get(id) else {
            return;
        };
        for &child in &node.children {
            if document
                .element_data(child)
                .is_some_and(|e| e.tag_name == "option")
            {
                out.push(child);
            }
            options(document, child, out);
        }
    }
    let mut found = Vec::new();
    options(document, select_id, &mut found);
    let chosen = found
        .iter()
        .copied()
        .find(|&id| {
            document
                .element_data(id)
                .is_some_and(|e| e.attributes.contains_key("selected"))
        })
        .or_else(|| found.first().copied())?;
    let elem = document.element_data(chosen)?;
    Some(elem.attributes.get("value").cloned().unwrap_or_else(|| {
        document
            .get(chosen)
            .map(|n| {
                n.children
                    .iter()
                    .filter_map(|c| document.text(*c))
                    .collect::<String>()
                    .trim()
                    .to_string()
            })
            .unwrap_or_default()
    }))
}

// Percent-encode a single form field per `application/x-www-form-urlencoded`
// — unreserved chars pass through, spaces become `+`, everything else
// becomes `%HH` per UTF-8 byte. Good enough for a toy GET form; the
// spec's full algorithm has more nuance around CR/LF normalisation that
// real apps rarely depend on.
fn url_encode(input: &str) -> String {
    let mut out = String::new();
    for ch in input.chars() {
        match ch {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => out.push(ch),
            ' ' => out.push('+'),
            _ => {
                let mut buf = [0u8; 4];
                let bytes = ch.encode_utf8(&mut buf);
                for &b in bytes.as_bytes() {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
        }
    }
    out
}

// Build the GET-form submission URL: `action` with the encoded query
// appended. If `action` already has a `?`, fields append with `&`;
// otherwise we introduce `?`. An empty data list returns `action`
// unchanged so a buttonless form with no fields still routes through
// the navigator (rare, but exercises the same path).
/// `name=value&...` in `application/x-www-form-urlencoded`. Shared by the
/// GET query string and the POST body.
fn encode_form_body(data: &[(String, String)]) -> String {
    data.iter()
        .map(|(name, value)| format!("{}={}", url_encode(name), url_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn build_form_submit_url(action: &str, data: &[(String, String)]) -> String {
    let query = encode_form_body(data);
    if query.is_empty() {
        return action.to_string();
    }
    let separator = if action.contains('?') { '&' } else { '?' };
    format!("{action}{separator}{query}")
}

// Walks a stored hover/focus path back to its NodeId. The path is a
// sequence of child indices starting at the document's last root —
// matching the convention in `view::build_document_view`, which
// picks `roots().last()` as the visible page root, and the hit-test in
// `compute_hovered_hit`, which produces paths against the same tree.
// Layout child positions still mirror DOM child positions today (no
// anonymous boxes are produced), so a path computed against the layout
// tree resolves to the same NodeId here.
fn node_id_for_dom_path(document: &dom::Document, path: &[usize]) -> Option<NodeId> {
    let mut current = *document.roots().last()?;
    for &idx in path {
        let node = document.get(current)?;
        current = *node.children.get(idx)?;
    }
    Some(current)
}

fn sample_html() -> &'static str {
    // The default landing page mimics Chrome's new tab page so the browser has
    // something visually meaningful to show before any URL is entered.
    r#"
        <div id="ntp">
            <div class="logo">mini browser</div>
            <div class="search-pill">Search the web or type a URL</div>
            <div class="shortcuts">
                <a href="https://example.com" class="tile">example</a>
                <a href="https://www.rust-lang.org" class="tile">rust</a>
                <a href="https://news.ycombinator.com" class="tile">hn</a>
                <a href="https://github.com" class="tile">github</a>
            </div>
        </div>
    "#
}

fn sample_css() -> &'static str {
    // Centering relies on the layout engine's new margin: auto + text-align: center
    // support, and the rounded surfaces rely on border-radius being wired through
    // the renderer. Together they sketch a Chrome-NTP silhouette without leaving
    // the block layout regime.
    r#"
        #ntp {
            width: 720px;
            margin-left: auto;
            margin-right: auto;
            padding-top: 48px;
            padding-bottom: 60px;
            text-align: center;
            background-color: #ffffff;
        }
        .logo {
            font-size: 48px;
            color: #5f6368;
            margin-bottom: 28px;
        }
        .search-pill {
            width: 472px;
            height: 22px;
            padding-top: 14px;
            margin-left: auto;
            margin-right: auto;
            margin-bottom: 40px;
            background-color: #f1f3f4;
            border-radius: 22px;
            color: #80868b;
            font-size: 14px;
        }
        .shortcuts {
            width: 600px;
            margin-left: auto;
            margin-right: auto;
        }
        .tile {
            width: 96px;
            height: 16px;
            padding-top: 36px;
            padding-bottom: 12px;
            padding-left: 8px;
            padding-right: 8px;
            background-color: #f1f3f4;
            border-radius: 12px;
            margin-left: 12px;
            margin-right: 12px;
            color: #3c4043;
            font-size: 12px;
            text-decoration: none;
        }
        .tile:hover {
            background-color: #e8eaed;
        }
        .tile:active {
            background-color: #dadce0;
        }
    "#
}

pub fn load_initial_state() -> BrowserState {
    match env::args().nth(1) {
        Some(raw_url) => match load_remote_document(&raw_url) {
            Ok(loaded) => {
                let mut state = BrowserState::new(
                    raw_url,
                    loaded.document_html,
                    loaded.stylesheet,
                    loaded.images,
                    loaded.font_data,
                    loaded.external_scripts,
                    Some(loaded.final_url),
                    "loaded",
                );
                state.content_language = loaded.content_language;
                state.apply_default_language();
                state.favicon = loaded.favicon;
                state
            }
            Err(error) => {
                eprintln!("{error}");
                let mut state = BrowserState::new(
                    raw_url,
                    String::new(),
                    String::new(),
                    HashMap::new(),
                    Vec::new(),
                    HashMap::new(),
                    None,
                    "load failed",
                );
                state.show_error_page("load failed", &error);
                state
            }
        },
        None => BrowserState::new(
            // NTP starts with an empty address bar so the placeholder text shows in
            // muted gray rather than as a real URL the user appears to have typed.
            String::new(),
            sample_html().to_string(),
            sample_css().to_string(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "",
        ),
    }
}

// Font system now lives in `mb-engine::font_system`; re-export the public
// helpers so `state::install_fonts` etc. remain valid call sites.
pub use mb_engine::font_system::{install_fonts, shared_font_system, shared_swash_cache};

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn url_encode_passes_unreserved_chars_unchanged() {
        // The four "unreserved" punctuation chars (- _ . ~) plus
        // alphanumerics ride through as-is; this matches RFC 3986's
        // unreserved set, which the form-urlencoded layer inherits.
        assert_eq!(url_encode("abc123-_.~"), "abc123-_.~");
    }

    #[test]
    fn url_encode_replaces_space_with_plus() {
        // application/x-www-form-urlencoded specifically maps space
        // to `+` (not `%20`) — the legacy form-encoding contract real
        // backends still parse against.
        assert_eq!(url_encode("hello world"), "hello+world");
    }

    #[test]
    fn url_encode_percent_encodes_special_ascii() {
        // `&` and `=` are the field separators in a query string;
        // they must escape so a value of "a&b=c" doesn't smuggle
        // extra fields into the URL.
        assert_eq!(url_encode("a&b=c"), "a%26b%3Dc");
    }

    #[test]
    fn url_encode_emits_one_percent_pair_per_utf8_byte() {
        // Korean "한" is three bytes in UTF-8; each byte gets its own
        // %HH pair so the server-side decoder can reassemble it.
        assert_eq!(url_encode("한"), "%ED%95%9C");
    }

    #[test]
    fn build_form_submit_url_appends_query_with_question_mark() {
        let data = vec![("q".to_string(), "hi".to_string())];
        assert_eq!(build_form_submit_url("/search", &data), "/search?q=hi");
    }

    #[test]
    fn build_form_submit_url_appends_with_amp_when_action_has_query() {
        // The action already carries a `?lang=en`, so the form data
        // joins with `&` instead of introducing a second `?`.
        let data = vec![("q".to_string(), "hi".to_string())];
        assert_eq!(
            build_form_submit_url("/search?lang=en", &data),
            "/search?lang=en&q=hi"
        );
    }

    #[test]
    fn build_form_submit_url_returns_action_unchanged_when_no_data() {
        // No name'd fields → no query string → action passes through.
        let data: Vec<(String, String)> = Vec::new();
        assert_eq!(build_form_submit_url("/search", &data), "/search");
    }

    #[test]
    fn build_form_submit_url_encodes_field_names_and_values() {
        // Both halves of each pair go through the encoder, so a name
        // with a space and a value with `&` both round-trip cleanly.
        let data = vec![
            ("first name".to_string(), "Alice".to_string()),
            ("note".to_string(), "a&b".to_string()),
        ];
        assert_eq!(
            build_form_submit_url("/save", &data),
            "/save?first+name=Alice&note=a%26b"
        );
    }

    #[test]
    fn is_classic_script_type_accepts_missing_empty_and_javascript_aliases() {
        // No type attribute → classic. Same for an empty / whitespace
        // attribute. The full JavaScript MIME alias table is treated
        // case-insensitively, and a `;version=...` parameter on the
        // type doesn't disqualify the script.
        assert!(is_classic_script_type(None));
        assert!(is_classic_script_type(Some("")));
        assert!(is_classic_script_type(Some("   ")));
        assert!(is_classic_script_type(Some("text/javascript")));
        assert!(is_classic_script_type(Some("TEXT/JAVASCRIPT")));
        assert!(is_classic_script_type(Some("application/javascript")));
        assert!(is_classic_script_type(Some(
            "text/javascript; charset=utf-8"
        )));
        assert!(is_classic_script_type(Some("text/jscript")));
    }

    #[test]
    fn is_classic_script_type_rejects_data_blocks_and_modules() {
        // The non-classic types real pages use most often: JSON-LD
        // SEO metadata, JSON config blocks, ES modules, import maps,
        // and arbitrary template MIMEs (Handlebars, etc.). Each must
        // be skipped — running them as classic JS would surface
        // SyntaxErrors that confuse the user.
        assert!(!is_classic_script_type(Some("application/ld+json")));
        assert!(!is_classic_script_type(Some("application/json")));
        assert!(!is_classic_script_type(Some("module")));
        assert!(!is_classic_script_type(Some("importmap")));
        assert!(!is_classic_script_type(Some(
            "application/x-handlebars-template"
        )));
        assert!(!is_classic_script_type(Some("text/template")));
    }

    #[test]
    fn collect_script_sources_skips_non_classic_script_types() {
        // The HTML-spec script type filter is enforced by the
        // collector — a JSON-LD block beside a real classic script
        // must produce only the classic source. Without this filter,
        // the JSON-LD body would be handed to the JS engine and
        // crash with a SyntaxError mid-page-load.
        let html = "<script type=\"application/ld+json\">{\"@context\":\"x\"}</script>\
                    <script>var ok = 1;</script>\
                    <script type=\"module\">import x from 'a';</script>";
        let document = crate::html::parse(html).unwrap();
        let externals: HashMap<String, String> = HashMap::new();
        let mut out = Vec::new();
        let mut counter = 0;
        for &root in document.roots() {
            collect_script_sources(
                &document,
                root,
                &externals,
                "https://example.com/page",
                &mut counter,
                &mut out,
            );
        }
        // Round 5 3d: the module is collected too (it runs), as a module
        // with its own label; the JSON-LD block still isn't.
        let out: Vec<(String, String, ScriptKind)> =
            out.into_iter().map(|s| (s.source, s.url, s.kind)).collect();
        assert_eq!(
            out,
            vec![
                (
                    "var ok = 1;".to_string(),
                    "https://example.com/page#inline-0".to_string(),
                    ScriptKind::Classic,
                ),
                (
                    "import x from 'a';".to_string(),
                    "https://example.com/page#module-0".to_string(),
                    ScriptKind::ModuleInline,
                ),
            ]
        );
    }

    #[test]
    fn collect_script_sources_labels_inline_scripts_with_running_index() {
        // Multiple inline scripts in the same document each get a unique
        // synthetic URL so the script-error log can name the offending
        // block. The counter is global (document order), not per-parent —
        // a script nested under a <body> still continues the sequence
        // started by an earlier <head> script.
        let html = "<head><script>var a = 1;</script></head>\
                    <body><script>var b = 2;</script>\
                    <div><script>var c = 3;</script></div></body>";
        let document = crate::html::parse(html).unwrap();
        let externals: HashMap<String, String> = HashMap::new();
        let mut out = Vec::new();
        let mut counter = 0;
        for &root in document.roots() {
            collect_script_sources(
                &document,
                root,
                &externals,
                "https://example.com/p",
                &mut counter,
                &mut out,
            );
        }
        let out: Vec<(String, String)> = out.into_iter().map(|s| (s.source, s.url)).collect();
        assert_eq!(
            out,
            vec![
                (
                    "var a = 1;".to_string(),
                    "https://example.com/p#inline-0".to_string(),
                ),
                (
                    "var b = 2;".to_string(),
                    "https://example.com/p#inline-1".to_string(),
                ),
                (
                    "var c = 3;".to_string(),
                    "https://example.com/p#inline-2".to_string(),
                ),
            ]
        );
    }

    fn make_state(html_source: &str) -> BrowserState {
        // Minimal BrowserState fixture for the view-cache tests below. The
        // empty fonts/images/url defaults match what `display_list` sees on
        // the NTP — the cache's behaviour is independent of those, but we
        // still need a parseable document so `build_document_view` produces
        // a real `Ok` result rather than the error-fallback path.
        BrowserState::new(
            String::new(),
            html_source.to_string(),
            String::new(),
            HashMap::new(),
            Vec::new(),
            HashMap::new(),
            None,
            "",
        )
    }

    // Scan a display list for a SolidRect painted in exactly (r,g,b).
    // A `background-color` declaration lands as one of these.
    fn has_solid_rect_rgb(cmds: &[render::DisplayCommand], r: u8, g: u8, b: u8) -> bool {
        cmds.iter().any(|c| {
            matches!(
                c,
                render::DisplayCommand::SolidRect(color, _)
                    if color.r == r && color.g == g && color.b == b
            )
        })
    }

    #[test]
    fn inline_style_element_css_applies_to_render() {
        // Tier 1 #14: a `<style>` block in the document must feed the
        // cascade. Before this gap was closed, only external `<link>` CSS
        // reached the styled tree, so even a static `<style>` was ignored.
        let mut state =
            make_state("<style>#t { background-color: #010203; }</style><div id=\"t\">x</div>");
        let input = input::WindowInput::default();
        let cmds = state.display_list(800, 600, &input);
        assert!(
            has_solid_rect_rgb(&cmds, 1, 2, 3),
            "inline <style> background-color should paint a SolidRect"
        );
        // One sheet per `<style>`, document order (round 5 3c2); no base
        // sheet and no links here.
        assert_eq!(state.parsed_stylesheets.len(), 1);
    }

    #[test]
    fn style_media_attribute_wraps_sheet() {
        // `<style media=print>` used to apply everywhere.
        let mut state = make_state(
            "<div><style media=\"print\">#t { background-color: #010203; }</style>\
             <style media=\"screen and (min-width: 1px)\">#u { background-color: #070809; }</style>\
             <div id=\"t\">x</div><div id=\"u\">y</div></div>",
        );
        let cmds = state.display_list(800, 600, &input::WindowInput::default());
        assert!(!has_solid_rect_rgb(&cmds, 1, 2, 3), "print sheet applied");
        assert!(has_solid_rect_rgb(&cmds, 7, 8, 9), "screen sheet lost");
    }

    #[test]
    fn resize_restyles_media_rules() {
        let mut state = make_state(
            "<div><style>@media (max-width: 600px) { #t { background-color: #0a0b0c; } }</style>\
             <div id=\"t\">x</div></div>",
        );
        let input = input::WindowInput::default();
        let wide = state.display_list(800, 600, &input);
        assert!(!has_solid_rect_rgb(&wide, 10, 11, 12));
        let narrow = state.display_list(500, 600, &input);
        assert!(has_solid_rect_rgb(&narrow, 10, 11, 12));
    }

    #[test]
    fn height_only_resize_restyles_only_across_a_query_boundary() {
        // The page height (window minus chrome) reaches style only through
        // `@media`: the cache key holds the block results, not the height.
        let mut state = make_state(
            "<div><style>@media (min-height: 500px) { #t { background-color: #0d0e0f; } }</style>\
             <div id=\"t\">x</div></div>",
        );
        let input = input::WindowInput::default();
        let chrome = CHROME_HEIGHT as usize;
        let tall = state.display_list(800, 700 + chrome, &input);
        assert!(has_solid_rect_rgb(&tall, 13, 14, 15));
        let first = Rc::clone(&state.cached_view.as_ref().unwrap().view);
        let _ = state.display_list(800, 650 + chrome, &input);
        let second = Rc::clone(&state.cached_view.as_ref().unwrap().view);
        assert!(
            Rc::ptr_eq(&first, &second),
            "no query flipped: reuse the view"
        );
        let short = state.display_list(800, 400 + chrome, &input);
        assert!(
            !has_solid_rect_rgb(&short, 13, 14, 15),
            "min-height flipped"
        );
    }

    #[test]
    fn height_resize_restyles_only_with_vh() {
        // Step 5a: a `vh` length makes the style depend on the page height
        // — the cache keys on it (`vh_height`); a page without one still
        // reuses its view across a height-only resize.
        let chrome = CHROME_HEIGHT as usize;
        let input = input::WindowInput::default();
        let height_of = |state: &BrowserState| {
            fn find(b: &crate::layout::LayoutBox) -> Option<f32> {
                use crate::layout::BoxType;
                let node = match &b.box_type {
                    BoxType::BlockNode(n)
                    | BoxType::FlexNode(n)
                    | BoxType::GridNode(n)
                    | BoxType::TableNode(n) => Some(n),
                    BoxType::AnonymousBlock => None,
                };
                let id = matches!(node,
                    Some(n) if matches!(&n.node_type, crate::dom::NodeType::Element(e)
                        if e.attributes.get("id").is_some_and(|i| i == "v")));
                if id {
                    return Some(b.dimensions.content.height);
                }
                b.children.iter().find_map(find)
            }
            find(&state.cached_view.as_ref().unwrap().view.layout_root).unwrap()
        };
        let mut state = make_state(
            "<div><style>#v { height: calc(50vh - 10px) }</style><div id=\"v\">x</div></div>",
        );
        let _ = state.display_list(800, 700 + chrome, &input);
        assert_eq!(height_of(&state), 340.0);
        let _ = state.display_list(800, 400 + chrome, &input);
        assert_eq!(height_of(&state), 190.0, "restyled at the new height");

        let mut plain =
            make_state("<div><style>#v { height: 50vw }</style><div id=\"v\">x</div></div>");
        let _ = plain.display_list(800, 700 + chrome, &input);
        let first = Rc::clone(&plain.cached_view.as_ref().unwrap().view);
        let _ = plain.display_list(800, 400 + chrome, &input);
        let second = Rc::clone(&plain.cached_view.as_ref().unwrap().view);
        assert!(Rc::ptr_eq(&first, &second), "no vh: reuse the view");
    }

    #[test]
    fn height_only_resize_relayouts_a_percent_height_root() {
        // `html, body {height: 100%}` resolves against the viewport height
        // (step 1p): a height-only resize must not reuse the old layout —
        // but a page whose root has no percentage height still does.
        let chrome = CHROME_HEIGHT as usize;
        let input = input::WindowInput::default();
        let mut state = make_state(
            "<!DOCTYPE html><html><body><style>html, body { height: 100%; margin: 0; }</style>\
             <div>x</div></body></html>",
        );
        let _ = state.display_list(800, 700 + chrome, &input);
        let tall = state
            .cached_view
            .as_ref()
            .unwrap()
            .view
            .layout_root
            .dimensions
            .content
            .height;
        assert_eq!(tall, 700.0);
        let _ = state.display_list(800, 400 + chrome, &input);
        let short = state
            .cached_view
            .as_ref()
            .unwrap()
            .view
            .layout_root
            .dimensions
            .content
            .height;
        assert_eq!(short, 400.0, "relaid out at the new viewport height");

        let mut plain = make_state(
            "<!DOCTYPE html><html><body><style>body { margin: 0; }</style><div>x</div></body></html>",
        );
        let _ = plain.display_list(800, 700 + chrome, &input);
        let first = Rc::clone(&plain.cached_view.as_ref().unwrap().view);
        let _ = plain.display_list(800, 400 + chrome, &input);
        let second = Rc::clone(&plain.cached_view.as_ref().unwrap().view);
        assert!(
            Rc::ptr_eq(&first, &second),
            "no percentage root height: reuse"
        );
    }

    #[test]
    fn js_injected_style_element_applies_on_next_frame() {
        // The styled-components / emotion / MUI pattern: a script builds a
        // <style> at runtime and appends it. The DOM mutation bumps the
        // revision, so the next frame's build re-collects the inline CSS
        // and the injected rule paints.
        let mut state = make_state(
            "<body><div id=\"t\">x</div>\
             <script>\
               var s = document.createElement('style');\
               s.textContent = '#t { background-color: #040506; }';\
               document.body.appendChild(s);\
             </script></body>",
        );
        let input = input::WindowInput::default();
        let cmds = state.display_list(800, 600, &input);
        assert!(
            has_solid_rect_rgb(&cmds, 4, 5, 6),
            "JS-injected <style> should apply on the next frame"
        );
    }

    #[test]
    fn element_geometry_reflects_layout_after_a_frame() {
        // Full pipeline for Tier 1 #6: layout -> collect_layout_rects ->
        // set_layout_rects -> __mb_elem_box_metrics -> JS getter. A block
        // <div> fills the content width, so offsetWidth must be a real,
        // large number after one frame — not the zero stub it'd be before.
        let mut state = make_state("<div id=\"d\">x</div>");
        let input = input::WindowInput::default();
        let _ = state.display_list(800, 600, &input);
        let w: f64 = state
            .js
            .execute("document.getElementById('d').offsetWidth")
            .unwrap()
            .parse()
            .expect("offsetWidth should be numeric");
        assert!(
            w > 100.0,
            "block div should fill most of the width, got {w}"
        );
        let h: f64 = state
            .js
            .execute("document.getElementById('d').getBoundingClientRect().height")
            .unwrap()
            .parse()
            .expect("rect height should be numeric");
        assert!(h > 0.0, "a line of text gives the box height, got {h}");
    }

    #[test]
    fn cached_view_populates_after_first_display_list_frame() {
        // The cache is empty until the first frame builds something —
        // `BrowserState::new` deliberately leaves it `None` so a build
        // failure on frame 1 doesn't get masked by a stale entry.
        let mut state = make_state("<div>hi</div>");
        assert!(state.cached_view.is_none());
        let input = input::WindowInput::default();
        let _ = state.display_list(800, 600, &input);
        assert!(state.cached_view.is_some());
    }

    #[test]
    fn cached_view_revision_unchanged_across_idle_frames() {
        // No DOM mutation, no hover/focus/viewport change → the second
        // frame must hit the cache, observable as the cached revision
        // staying put. (A miss would rebuild and rewrite cached_view
        // from scratch, but with the same inputs the revision would
        // also be equal — so we additionally verify the cache slot
        // wasn't dropped between frames by checking is_some both times.)
        let mut state = make_state("<div>hi</div>");
        let input = input::WindowInput::default();
        let _ = state.display_list(800, 600, &input);
        let rev_after_first = state
            .cached_view
            .as_ref()
            .map(|c| c.revision)
            .expect("first frame must populate the cache");
        let _ = state.display_list(800, 600, &input);
        let rev_after_second = state
            .cached_view
            .as_ref()
            .map(|c| c.revision)
            .expect("second frame must keep the cache populated");
        assert_eq!(rev_after_first, rev_after_second);
    }

    #[test]
    fn cached_view_picks_up_dom_mutations_via_revision_bump() {
        // A `Document::touch()` between frames stands in for any of the
        // real mutation paths (set_attribute, value setter, classList,
        // appendChild, …). The cache key check on the next frame must
        // notice the bumped revision and rebuild — otherwise a script
        // that mutates the DOM would leave the user staring at a stale
        // paint.
        let mut state = make_state("<div>hi</div>");
        let input = input::WindowInput::default();
        let _ = state.display_list(800, 600, &input);
        let rev_first = state.cached_view.as_ref().unwrap().revision;
        state.parsed_document.borrow_mut().touch();
        let _ = state.display_list(800, 600, &input);
        let rev_second = state.cached_view.as_ref().unwrap().revision;
        assert!(rev_second > rev_first);
    }

    #[test]
    fn install_document_drops_cached_view() {
        // Navigation replaces the parsed Document in place; the new
        // arena starts at revision 0 and would silently match a
        // previous cache entry that also happened to be at revision 0.
        // `install_document` therefore clears the cache explicitly so
        // the very next frame rebuilds against the new tree's images,
        // base URL, and stylesheet rather than serving the prior page.
        let mut state = make_state("<div>old</div>");
        let input = input::WindowInput::default();
        let _ = state.display_list(800, 600, &input);
        assert!(state.cached_view.is_some());
        state.install_document("<p>new</p>".to_string(), String::new(), HashMap::new());
        assert!(state.cached_view.is_none());
    }

    #[test]
    fn clamp_scroll_pins_to_zero_when_document_fits_viewport() {
        // Document shorter than the visible page area → no scrolling
        // possible; whatever the user accumulated must collapse to 0.
        // Otherwise the page would slide above the chrome and reveal a
        // blank band underneath.
        let mut state = make_state("<div>hi</div>");
        state.scroll_offset = 500.0;
        state.clamp_scroll(800, 100.0);
        assert_eq!(state.scroll_offset, 0.0);
    }

    #[test]
    fn clamp_scroll_caps_at_document_height_minus_visible() {
        // viewport_height=800 → visible = 800 - CHROME_HEIGHT (102) = 698.
        // doc_height=1000 → max scroll = 1000 - 698 = 302. A request
        // beyond that pins to the cap so the page bottom anchors to the
        // viewport bottom rather than scrolling into empty space.
        let mut state = make_state("<div>hi</div>");
        state.scroll_offset = 5_000.0;
        state.clamp_scroll(800, 1_000.0);
        assert_eq!(state.scroll_offset, 1_000.0 - (800.0 - CHROME_HEIGHT));
    }

    #[test]
    fn clamp_scroll_rejects_negative_offsets() {
        // Trackpad inertia + the `-=` accumulation in apply_input can
        // drift the raw scroll below zero; clamp must snap to 0 so the
        // user can't pull the page below the chrome.
        let mut state = make_state("<div>hi</div>");
        state.scroll_offset = -200.0;
        state.clamp_scroll(800, 2_000.0);
        assert_eq!(state.scroll_offset, 0.0);
    }

    #[test]
    fn show_caret_alternates_with_frame_index_when_address_bar_focused() {
        // The blink uses 30-frame buckets (`frame_index / 30`) with an
        // is-even gate, so frames 0..29 paint the caret and 30..59 hide
        // it. Verifying both halves of the same cycle locks the rhythm.
        let mut state = make_state("");
        state.address_bar_focused = true;
        state.address_bar_selected = false;
        state.frame_index = 0;
        assert!(state.show_caret());
        state.frame_index = 30;
        assert!(!state.show_caret());
        state.frame_index = 60;
        assert!(state.show_caret());
    }

    #[test]
    fn show_caret_off_when_address_bar_unfocused() {
        // No focus → no caret regardless of frame phase. Without this
        // guard, the caret would keep blinking after a page click moved
        // focus into the document.
        let mut state = make_state("");
        state.address_bar_focused = false;
        state.frame_index = 0;
        assert!(!state.show_caret());
    }

    #[test]
    fn show_caret_off_while_selection_active() {
        // Cmd-L / focus-after-navigate select-all the URL; in that state
        // the chrome paints a highlight band instead of a caret. Showing
        // both at once would look like two cursors stacked on the URL.
        let mut state = make_state("");
        state.address_bar_focused = true;
        state.address_bar_selected = true;
        state.frame_index = 0;
        assert!(!state.show_caret());
    }

    #[test]
    fn resolve_href_accepts_absolute_url_without_base() {
        // Anything containing `://` is treated as already-absolute and
        // parses directly, even when the browser has no current page —
        // matches Chrome's "Open Link in New Tab" semantics where the
        // target works fine on a fresh tab with no referrer.
        let state = make_state("");
        let url = state.resolve_href("https://example.com/path").unwrap();
        assert_eq!(url.scheme, "https");
        assert_eq!(url.host, "example.com");
    }

    #[test]
    fn resolve_href_rejects_relative_when_no_base() {
        // The NTP has no `current_url`, so a relative link has nothing
        // to resolve against. The error message goes straight into the
        // error page so the user sees *why* the click failed rather
        // than a generic "couldn't load".
        let state = make_state("");
        let err = state.resolve_href("/about").unwrap_err();
        assert!(err.contains("relative link"), "got: {err}");
    }

    #[test]
    fn resolve_href_joins_relative_against_current_url() {
        // Standard same-origin relative resolution. `/about` against
        // `https://example.com/blog/post` should land on the document
        // root, not append. This is the path most in-page <a href>
        // clicks take, so a regression here would break navigation
        // on essentially every real page.
        let mut state = make_state("");
        state.current_url = Some(net::Url::parse("https://example.com/blog/post").unwrap());
        let url = state.resolve_href("/about").unwrap();
        assert_eq!(url.scheme, "https");
        assert_eq!(url.host, "example.com");
        assert_eq!(url.path, "/about");
    }

    #[test]
    fn wants_continuous_redraw_true_when_address_bar_blinks() {
        // Caret blink is the canonical idle-but-animating case; the
        // shell needs to keep scheduling redraws so the cursor stays
        // alive. Without this the caret would freeze the moment input
        // stopped flowing.
        let mut state = make_state("");
        state.address_bar_focused = true;
        state.address_bar_selected = false;
        assert!(state.wants_continuous_redraw());
    }

    #[test]
    fn wants_continuous_redraw_false_when_idle_and_address_bar_blurred() {
        // No focus, no select-all band, no pending nav → fully idle.
        // The shell drops to `ControlFlow::Wait` and burns ~0% CPU.
        // This is the case that closes the regression Phase 5 chased.
        let mut state = make_state("");
        state.address_bar_focused = false;
        state.address_bar_selected = false;
        assert!(state.pending_navigation.is_none());
        assert!(!state.wants_continuous_redraw());
    }

    #[test]
    fn wants_continuous_redraw_false_when_address_bar_in_select_all() {
        // Select-all paints a static highlight band, not a blinking
        // caret. The shell can park itself until the next real event
        // (keystroke, click) without dropping frames the user would
        // perceive.
        let mut state = make_state("");
        state.address_bar_focused = true;
        state.address_bar_selected = true;
        assert!(!state.wants_continuous_redraw());
    }

    #[test]
    fn next_frame_is_the_next_caret_toggle_while_the_address_bar_blinks() {
        // A window sleeps until the caret's next toggle instead of drawing
        // frame after frame (idle CPU at 100% before). Toggles are every
        // 500 ms on the window's clock; +1 ms so the wake-up isn't early.
        let mut state = make_state("");
        state.address_bar_focused = true;
        state.address_bar_selected = false;
        assert_eq!(
            state.next_frame_delay(1_200),
            Some(Duration::from_millis(301))
        );
        assert_eq!(
            state.next_frame_delay(1_500),
            Some(Duration::from_millis(501))
        );
        // Select-all paints no caret: nothing is due.
        state.address_bar_selected = true;
        assert_eq!(state.next_frame_delay(1_200), None);
    }

    #[test]
    fn next_frame_waits_for_input_when_nothing_is_time_driven() {
        let mut state = make_state("<html><body><p>still</p></body></html>");
        state.address_bar_focused = false;
        state.display_list(400, 300, &input::WindowInput::default());
        assert_eq!(state.next_frame_delay(0), None);
    }

    #[test]
    fn next_frame_is_the_next_timer_deadline_not_every_frame() {
        // A 1 s interval that changes nothing kept the window at 100%:
        // `has_pending_work` only says "something is queued". The window
        // now sleeps until the deadline.
        let mut state = make_state("<html><body></body></html>");
        state.address_bar_focused = false;
        state
            .js
            .execute("setInterval(function(){}, 1000);")
            .unwrap();
        let delay = state.next_frame_delay(0).expect("a timer is queued");
        assert!(
            delay > Duration::from_millis(900) && delay <= Duration::from_millis(1_001),
            "{delay:?}"
        );
        // A cancelled timer is nothing to wake up for.
        state.js.execute("clearInterval(1);").unwrap();
        assert_eq!(state.next_frame_delay(0), None);
    }

    #[test]
    fn next_frame_is_now_for_an_animation_frame_callback() {
        let mut state = make_state("<html><body></body></html>");
        state.address_bar_focused = false;
        state
            .js
            .execute("requestAnimationFrame(function(){});")
            .unwrap();
        assert_eq!(state.next_frame_delay(0), Some(Duration::ZERO));
        // The shell's pacing: it ran, nothing is queued any more.
        state.display_list(400, 300, &input::WindowInput::default());
        assert_eq!(state.next_frame_delay(0), None);
    }

    #[test]
    fn next_frame_blinks_a_focused_page_text_field() {
        // The page caret blinks too (before, only when frames happened to
        // run): a toggle is due while a text field has focus.
        let mut state = make_state(r#"<html><body><input id="q"></body></html>"#);
        state.address_bar_focused = false;
        state.display_list(400, 300, &input::WindowInput::default());
        assert_eq!(state.next_frame_delay(0), None);
        state.focus_next(); // Tab onto the field
        assert!(state.focused_element().is_some());
        state.display_list(400, 300, &input::WindowInput::default());
        assert_eq!(
            state.next_frame_delay(100),
            Some(Duration::from_millis(401))
        );
    }

    #[test]
    fn caret_clock_sets_the_blink_phase_for_one_frame_only() {
        // The window's clock decides the phase of its own frame; a frame
        // without it (the agent's) keeps the frame-count cadence, so its
        // pixels never depend on the wall clock.
        let mut state = make_state("");
        state.address_bar_focused = true;
        state.address_bar_selected = false;
        let input = input::WindowInput::default();
        state.set_caret_clock(600); // second half-period: off
        state.display_list(400, 300, &input);
        assert!(!state.show_caret());
        state.set_caret_clock(1_100); // third: on
        state.display_list(400, 300, &input);
        assert!(state.show_caret());
        // No clock: frame-count cadence (frame 3 is in the first 30).
        state.display_list(400, 300, &input);
        assert!(state.frame_index < 30);
        assert!(state.show_caret());
    }

    #[test]
    fn wants_continuous_redraw_true_while_js_timer_outstanding() {
        // A page that installs `setInterval(fn, 16)` (or queues a rAF)
        // must keep getting frames even when the address bar is blurred
        // and no input is flowing — otherwise the timer never fires.
        // `JsRuntime` syncs the live timer/rAF count to Rust at every
        // queue mutation, and `wants_continuous_redraw` reads it via
        // `js.has_pending_work()`.
        let mut state = make_state("<html><body></body></html>");
        state.address_bar_focused = false;
        state.address_bar_selected = false;
        assert!(!state.wants_continuous_redraw());
        // Arm an interval through the JS surface — same path a real
        // page would use — and confirm the redraw signal flips on.
        state.js.execute("setInterval(function(){}, 16);").unwrap();
        assert!(state.wants_continuous_redraw());
    }

    #[test]
    fn snapshot_captures_visible_browser_state() {
        // The snapshot is the unit history pushes onto the back/forward
        // stacks; anything user-visible at the moment of capture must
        // make it across. Today that is: address bar text, the raw
        // HTML/CSS pair, the resolved current URL, and the status line.
        // Decoded images / font bytes / external scripts also travel
        // so back/forward can repaint without re-fetching.
        let mut state = make_state("<p>hello</p>");
        state.address_input = "https://example.com/".to_string();
        state.current_url = Some(net::Url::parse("https://example.com/").unwrap());
        state.status_text = "ready".to_string();

        let snap = state.snapshot();
        assert_eq!(snap.address_input, "https://example.com/");
        assert_eq!(snap.document_html, "<p>hello</p>");
        assert_eq!(
            snap.current_url.as_ref().map(|u| u.host.as_str()),
            Some("example.com")
        );
        assert_eq!(snap.status_text, "ready");
    }

    #[test]
    fn commit_navigation_pushes_previous_snapshot_onto_back_stack() {
        // A successful navigation pushes the page the user is leaving
        // onto the back stack, then swaps in the new one. Without this
        // half of the contract `go_back` would have nothing to pop.
        let mut state = make_state("<p>first</p>");
        state.address_input = "first".to_string();
        let next = HistoryEntry {
            address_input: "second".to_string(),
            document_html: "<p>second</p>".to_string(),
            stylesheet: String::new(),
            images: HashMap::new(),
            font_data: Vec::new(),
            external_scripts: HashMap::new(),
            link_sheets: HashMap::new(),
            current_url: None,
            status_text: String::new(),
            status_color: crate::palette::Tone::Ink,
            content_language: None,
        };

        state.commit_navigation(next);

        assert_eq!(state.back_stack.len(), 1);
        assert_eq!(state.back_stack[0].address_input, "first");
        assert_eq!(state.address_input, "second");
    }

    #[test]
    fn commit_navigation_clears_forward_stack() {
        // Following a `back` with a brand new navigation must drop the
        // forward stack — the linear-history model says the future
        // changes the moment the user diverges. Otherwise stale entries
        // would resurface on a later forward press.
        let mut state = make_state("<p>a</p>");
        state.forward_stack.push(HistoryEntry {
            address_input: "stale".to_string(),
            document_html: String::new(),
            stylesheet: String::new(),
            images: HashMap::new(),
            font_data: Vec::new(),
            external_scripts: HashMap::new(),
            link_sheets: HashMap::new(),
            current_url: None,
            status_text: String::new(),
            status_color: crate::palette::Tone::Ink,
            content_language: None,
        });

        state.commit_navigation(HistoryEntry {
            address_input: "fresh".to_string(),
            document_html: String::new(),
            stylesheet: String::new(),
            images: HashMap::new(),
            font_data: Vec::new(),
            external_scripts: HashMap::new(),
            link_sheets: HashMap::new(),
            current_url: None,
            status_text: String::new(),
            status_color: crate::palette::Tone::Ink,
            content_language: None,
        });

        assert!(state.forward_stack.is_empty());
    }

    #[test]
    fn go_back_restores_previous_and_routes_current_to_forward_stack() {
        // back/forward is the user's most-used navigation surface. The
        // invariant: pressing back pops the back stack, pushes the page
        // we were just on onto the forward stack, and restores the
        // popped entry. A second back press would then dig deeper into
        // history. Without the forward-push half, `forward` couldn't
        // undo a back press.
        let mut state = make_state("<p>start</p>");
        state.address_input = "start".to_string();
        state.commit_navigation(HistoryEntry {
            address_input: "next".to_string(),
            document_html: "<p>next</p>".to_string(),
            stylesheet: String::new(),
            images: HashMap::new(),
            font_data: Vec::new(),
            external_scripts: HashMap::new(),
            link_sheets: HashMap::new(),
            current_url: None,
            status_text: String::new(),
            status_color: crate::palette::Tone::Ink,
            content_language: None,
        });
        assert_eq!(state.address_input, "next");

        state.go_back();

        assert_eq!(state.address_input, "start");
        assert_eq!(state.forward_stack.len(), 1);
        assert_eq!(state.forward_stack[0].address_input, "next");
        assert!(state.back_stack.is_empty());
    }

    #[test]
    fn go_forward_undoes_go_back() {
        // After a back/forward round-trip the user should land back on
        // the exact entry they began with, with the back stack rebuilt
        // and the forward stack drained — a contract real users notice
        // when the URL bar text changes between presses.
        let mut state = make_state("<p>start</p>");
        state.address_input = "start".to_string();
        state.commit_navigation(HistoryEntry {
            address_input: "next".to_string(),
            document_html: "<p>next</p>".to_string(),
            stylesheet: String::new(),
            images: HashMap::new(),
            font_data: Vec::new(),
            external_scripts: HashMap::new(),
            link_sheets: HashMap::new(),
            current_url: None,
            status_text: String::new(),
            status_color: crate::palette::Tone::Ink,
            content_language: None,
        });
        state.go_back();

        state.go_forward();

        assert_eq!(state.address_input, "next");
        assert!(state.forward_stack.is_empty());
        assert_eq!(state.back_stack.len(), 1);
    }

    #[test]
    fn go_back_is_noop_on_empty_back_stack() {
        // The NTP has no prior page; pressing back must not corrupt
        // current state. Real browsers grey the button out, but the
        // toy keeps the chrome button hover-enabled and relies on this
        // guard for the actual no-op.
        let mut state = make_state("<p>only</p>");
        state.address_input = "only".to_string();
        assert!(state.back_stack.is_empty());

        state.go_back();

        assert_eq!(state.address_input, "only");
        assert!(state.back_stack.is_empty());
        assert!(state.forward_stack.is_empty());
    }

    #[test]
    fn restore_entry_resets_scroll_and_selection() {
        // Restoring a snapshot lands the user at the top of the
        // restored page with the address-bar select-all band cleared.
        // Without the resets, jumping back to a previously deep-
        // scrolled page would start mid-document and the URL bar would
        // appear highlighted as if the user had just pressed Cmd-L.
        let mut state = make_state("<p>start</p>");
        state.scroll_offset = 250.0;
        state.address_bar_selected = true;

        state.restore_entry(HistoryEntry {
            address_input: "restored".to_string(),
            document_html: "<p>restored</p>".to_string(),
            stylesheet: String::new(),
            images: HashMap::new(),
            font_data: Vec::new(),
            external_scripts: HashMap::new(),
            link_sheets: HashMap::new(),
            current_url: None,
            status_text: String::new(),
            status_color: crate::palette::Tone::Ink,
            content_language: None,
        });

        assert_eq!(state.scroll_offset, 0.0);
        assert!(!state.address_bar_selected);
        assert_eq!(state.address_input, "restored");
    }

    #[test]
    fn apply_input_focus_address_bar_flag_selects_existing_text() {
        // Cmd-L (the only producer of `focus_address_bar`) is the
        // "edit the URL" shortcut; both real browsers and this toy
        // select the current URL on focus so the next keystroke
        // replaces it instead of appending to the end.
        let mut state = make_state("");
        state.address_bar_focused = false;
        state.address_bar_selected = false;
        let input = input::WindowInput {
            focus_address_bar: true,
            ..Default::default()
        };

        state.apply_input(&input, 800, 600);

        assert!(state.address_bar_focused);
        assert!(state.address_bar_selected);
    }

    #[test]
    fn apply_input_typed_char_replaces_selection_then_appends() {
        // First keystroke after Cmd-L: the select-all band must clear
        // first, then the char appends to an empty buffer. Without the
        // clear, the user would see their typing concatenated onto the
        // previous URL, which would surprise anyone retyping a fresh
        // address.
        let mut state = make_state("");
        state.address_input = "https://old.example/".to_string();
        state.address_bar_focused = true;
        state.address_bar_selected = true;
        let input = input::WindowInput {
            typed: "a".to_string(),
            ..Default::default()
        };

        state.apply_input(&input, 800, 600);

        assert_eq!(state.address_input, "a");
        assert!(!state.address_bar_selected);
    }

    #[test]
    fn apply_input_subsequent_chars_append_after_selection_cleared() {
        // After the first keystroke cleared select-all, every later
        // char is a plain append. This is the steady-state typing
        // path and exercises the loop boundary inside `apply_input`.
        let mut state = make_state("");
        state.address_input = "ab".to_string();
        state.address_bar_focused = true;
        state.address_bar_selected = false;
        let input = input::WindowInput {
            typed: "cd".to_string(),
            ..Default::default()
        };

        state.apply_input(&input, 800, 600);

        assert_eq!(state.address_input, "abcd");
    }

    #[test]
    fn apply_input_backspace_pops_last_char_when_no_selection() {
        // Backspace with no selection deletes one trailing char; the
        // typed buffer stays empty so a paired typed event doesn't
        // confuse the two paths. Matches the legacy minifb behaviour
        // where Backspace was a level-press with `KeyRepeat::Yes`.
        let mut state = make_state("");
        state.address_input = "abc".to_string();
        state.address_bar_focused = true;
        state.address_bar_selected = false;
        let input = input::WindowInput {
            backspace_pressed: true,
            ..Default::default()
        };

        state.apply_input(&input, 800, 600);

        assert_eq!(state.address_input, "ab");
    }

    #[test]
    fn apply_input_backspace_during_selection_clears_entire_buffer() {
        // With select-all active, Backspace must empty the buffer
        // (not just pop one char). Mirrors the typing-replaces-
        // selection branch — both forms of "first edit after Cmd-L"
        // converge on the same blank-slate state.
        let mut state = make_state("");
        state.address_input = "https://old.example/".to_string();
        state.address_bar_focused = true;
        state.address_bar_selected = true;
        let input = input::WindowInput {
            backspace_pressed: true,
            ..Default::default()
        };

        state.apply_input(&input, 800, 600);

        assert!(state.address_input.is_empty());
        assert!(!state.address_bar_selected);
    }

    #[test]
    fn apply_input_typing_when_address_bar_blurred_does_not_mutate_url() {
        // Keystrokes outside the address bar route to page JS handlers,
        // never to the URL. Without this guard, typing in a search box
        // on the page would also append to the URL bar.
        let mut state = make_state("");
        state.address_input = "untouched".to_string();
        state.address_bar_focused = false;
        let input = input::WindowInput {
            typed: "x".to_string(),
            ..Default::default()
        };

        state.apply_input(&input, 800, 600);

        assert_eq!(state.address_input, "untouched");
    }

    #[test]
    fn apply_input_arrow_down_advances_scroll_by_one_step() {
        // Arrow keys move the page in 24-px increments — the same step
        // size the scroll wheel emits. Matches the legacy `minifb` feel
        // and keeps keyboard navigation at parity with mouse scrolling.
        let mut state = make_state("<div style='height: 5000px'></div>");
        state.scroll_offset = 100.0;
        let input = input::WindowInput {
            move_down: true,
            ..Default::default()
        };

        state.apply_input(&input, 800, 600);

        assert_eq!(state.scroll_offset, 124.0);
    }

    #[test]
    fn apply_input_arrow_up_retreats_scroll_by_one_step() {
        // Symmetric to arrow-down; the offset decreases by the same
        // 24-px constant. Together they pin the page to a uniform
        // keyboard step regardless of mouse vs trackpad scroll deltas.
        let mut state = make_state("<div style='height: 5000px'></div>");
        state.scroll_offset = 100.0;
        let input = input::WindowInput {
            move_up: true,
            ..Default::default()
        };

        state.apply_input(&input, 800, 600);

        assert_eq!(state.scroll_offset, 76.0);
    }

    #[test]
    fn apply_input_scroll_y_subtracts_from_offset_with_24_multiplier() {
        // Mouse-wheel / trackpad scroll arrives as "lines per second"
        // and gets multiplied by 24 px/line to match keyboard arrow
        // distance. The sign flips because positive scroll_y means
        // "wheel pushed up / page goes down" — a one-line spin should
        // *advance* the document.
        let mut state = make_state("<div style='height: 5000px'></div>");
        state.scroll_offset = 200.0;
        let input = input::WindowInput {
            scroll_y: -2.0,
            ..Default::default()
        };

        state.apply_input(&input, 800, 600);

        // -=  (-2.0 * 24.0) → +48 movement
        assert_eq!(state.scroll_offset, 248.0);
    }

    #[test]
    fn apply_input_back_pressed_pops_back_stack() {
        // Cmd-[ / Alt-Left both surface as `back_pressed`. They must
        // walk the history independently of mouse clicks on the
        // chrome back button — keyboard users never touch the
        // chrome strip. Both paths share `go_back`, so this just
        // verifies the wiring from the input bit to the stack pop.
        let mut state = make_state("<p>start</p>");
        state.address_input = "start".to_string();
        state.commit_navigation(HistoryEntry {
            address_input: "next".to_string(),
            document_html: "<p>next</p>".to_string(),
            stylesheet: String::new(),
            images: HashMap::new(),
            font_data: Vec::new(),
            external_scripts: HashMap::new(),
            link_sheets: HashMap::new(),
            current_url: None,
            status_text: String::new(),
            status_color: crate::palette::Tone::Ink,
            content_language: None,
        });
        let input = input::WindowInput {
            back_pressed: true,
            ..Default::default()
        };

        state.apply_input(&input, 800, 600);

        assert_eq!(state.address_input, "start");
    }

    #[test]
    fn collect_script_sources_labels_external_scripts_with_src_attr() {
        // External scripts (with a `src`) keep the raw attribute value as
        // the label. The page URL is unused here because the `src` is
        // already a more useful identifier — a developer scanning the
        // log can grep their HTML for the matching tag directly.
        let html = "<script src=\"/static/app.js\"></script>\
                    <script src=\"https://cdn.example.com/lib.js\"></script>";
        let document = crate::html::parse(html).unwrap();
        let mut externals: HashMap<String, String> = HashMap::new();
        externals.insert("/static/app.js".to_string(), "var app = 1;".to_string());
        externals.insert(
            "https://cdn.example.com/lib.js".to_string(),
            "var lib = 2;".to_string(),
        );
        let mut out = Vec::new();
        let mut counter = 0;
        for &root in document.roots() {
            collect_script_sources(
                &document,
                root,
                &externals,
                "https://example.com/page",
                &mut counter,
                &mut out,
            );
        }
        let out: Vec<(String, String)> = out.into_iter().map(|s| (s.source, s.url)).collect();
        assert_eq!(
            out,
            vec![
                ("var app = 1;".to_string(), "/static/app.js".to_string()),
                (
                    "var lib = 2;".to_string(),
                    "https://cdn.example.com/lib.js".to_string(),
                ),
            ]
        );
    }
}
