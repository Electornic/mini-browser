// BrowserState owns everything the per-frame loop has to keep coherent: the
// parsed document/CSS caches, the JS runtime that shares the document arena,
// the address bar / scroll / history state, and the `display_list` driver
// that calls into `crate::view` for view building and `crate::chrome`
// for chrome painting. Pure helpers (sample HTML/CSS, the env-arg loader, the
// font cache builder) live at the bottom so `main` can stay a one-liner.

mod behind;
mod budget;
mod deferred;
mod events;
mod fonts;
pub use fonts::MAX_FONT_ROUNDS;
mod frames;
mod hover_view;
mod value_repaint;
mod view_report;
pub use events::clamped_scroll;
pub use frames::{FrameRefusal, FrameStatus, FrameView, MAX_SERIAL};
pub use view_report::{IncrementalStats, MissCause, ViewPath, ViewReport};
mod history;
mod ime;
mod lifecycle;
mod new_tabs;
mod place;
mod pointer;
pub mod policy;
mod scroll;
mod secret_params;
mod session;
mod tabs;
mod typed_address;

pub use ime::ImeRequest;
pub use secret_params::HIDDEN as HIDDEN_SECRET;
pub use session::Session;
pub use tabs::{
    AgentTabInfo, ByPerson, CRASHED, GoneTab, HandOver, MAX_TABS, MESSAGE_HOPS, Routed, Shown,
    TabOwner, Tabs, discard,
};

use std::{cell::RefCell, collections::HashMap, env, rc::Rc, sync::Arc, sync::mpsc};

mod scripts;
#[cfg(test)]
use scripts::{ScriptKind, collect_script_sources};
mod editing;
mod frame;
use editing::{
    collect_box_node_ids, collect_focusable, collect_inline_handlers, indicated_element,
    keyboard_kind, pop_char_from_input_value, push_char_to_input_value,
};
mod forms;
pub(crate) use forms::collect_form_data;
#[cfg(test)]
use forms::url_encode;
use forms::{build_form_submit_url, encode_form_body, node_id_for_dom_path};
mod boot;
pub use boot::{
    StartOptions, agent_tab, empty_tab, initial_state, initial_state_with, load_initial_state,
    new_tab, start_page, start_state,
};
pub use editing::{is_editable, is_text_field, page_step};
pub(crate) use scripts::{
    data_script_body, has_script_text, is_classic_script_type, is_import_map_type,
    is_module_script_type,
};

use crate::{
    chrome::{CHROME_HEIGHT, ChromeAction, ChromeExtras, ChromeState, chrome_commands},
    css, dom,
    dom::{NodeId, NodeType},
    html, input, js, layout, net, profile, render, resource, style,
    tab_strip::TabStrip,
    view::{
        self as view, DocumentView, caret_commands_for_focused_input, link_decoration_commands,
    },
};

#[derive(Debug)]
pub struct BrowserState {
    /// What this page has in common with the browser's other tabs.
    session: Session,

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
    pub font_data: Vec<PageFont>,
    /// The font files this page asked for, in use or not (`fonts.rs`).
    pub font_files: crate::fonts::FontFiles,
    font_loads: fonts::FontLoads,
    // `fonts.rs`: whether `font_data` is installed, and its key once made.
    system_fonts: bool,
    font_set: Option<u64>,
    pub current_url: Option<net::Url>,
    /// The site shown last before a document without a URL of its own (an
    /// error page, the start page) — see `site_left`.
    last_site: Option<net::Url>,
    /// Some page had loaded here before a replay began.
    had_shown: bool,
    /// Favicon for the current document, if `<link rel="icon">` was
    /// present and the fetch + decode succeeded. The chrome paints it
    /// in the tab strip when present and shifts the title right to
    /// make room. Cleared on every fresh navigation; back/forward brings
    /// it back with the document.
    pub favicon: Option<resource::LoadedImage>,

    // UI state that is shown in the chrome.
    pub status_text: String,
    pub status_color: crate::palette::Tone,
    /// The status the page itself came with: to go back to it by. What is
    /// shown may be about the navigation that leaves it.
    page_status: (String, crate::palette::Tone),
    /// What the embedder adds to the chrome (an agent window's pill slot,
    /// tab marker, ⋮ pressed). `mb-shell` leaves it at the default.
    pub chrome_extras: ChromeExtras,
    /// On an error page (a load that failed, a page that crashed), the
    /// address it is about: its tab says which site that was.
    pub(super) failed_address: Option<String>,
    /// Names of this page's tab that panicked the engine when they were drawn
    /// (`Tabs`): its title, its host.
    pub(super) undrawable_names: Vec<String>,
    /// The window's tabs, for a page in front of a window that has them
    /// (`Tabs`): the chrome draws them instead of its one tab. This page's
    /// own label in it is read when it is drawn.
    pub(super) tab_strip: Option<TabStrip>,
    /// Whose tab it is.
    owner: TabOwner,
    pub scroll_offset: f32,

    // History stores whole snapshots so back/forward can restore instantly without refetching.
    pub back_stack: Vec<HistoryEntry>,
    pub forward_stack: Vec<HistoryEntry>,

    // The node under the mouse, computed from the previous frame's layout and fed into
    // the next frame's style pass so :hover rules light up. Carries one frame of latency,
    // which is invisible at 60fps. A NodeId, not a child-index path (compat round 6 4a):
    // a node in a shadow tree has no path from the document root.
    pub hovered_node: Option<NodeId>,
    // The most recently clicked (or tabbed-to) page element. Persists across frames so
    // :focus rules keep matching after the click; cleared when the user clicks anywhere
    // outside the page (chrome buttons, the address bar, off-window). Read it through
    // `focused_element()`, which drops a node that left the document.
    pub focused_node: Option<NodeId>,

    // True once the focused <input> has had its value mutated by a user
    // keystroke since focus arrived. Read on focus-change to decide
    // whether to fire `change` before `blur`; reset whenever focus
    // moves. Pure JS-driven `.value =` never sets this — per the HTML
    // spec, programmatic value assignments don't fire input/change.
    pub focused_input_dirty: bool,

    // Whether the last focus move came from the keyboard (Tab) rather than
    // the pointer — Chrome's `:focus-visible` heuristic (compat round 3
    // step 4b). Deterministic: set only by `set_focus`'s caller.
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
    // A view the cache let go of, freed after the frame is presented
    // (compat round 8 1d — `frame.rs` `retire_view`).
    retired_view: Option<Rc<DocumentView>>,
    /// Behind another tab (`behind.rs`).
    hidden: bool,
    /// The tab it is, as scripts reach it (`js/windows.rs`). 0: no tabs.
    window: u32,
    /// Links for a new tab open one (a frame's too: its page asks for it).
    opens_tabs: bool,
    /// An opened tab that no document has loaded in.
    blank: bool,
    /// The document's `Cross-Origin-Opener-Policy`.
    opener_policy: js::OpenerPolicy,
    /// How what is being run from the queue may open a tab.
    opening: js::Opening,
    /// What this page wants of the tabs, for when it has run.
    tab_requests: Vec<new_tabs::TabRequest>,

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
    /// Images a progressive load is still fetching (compat round 7 4b —
    /// `deferred.rs`).
    pending_images: Option<deferred::PendingImages>,
    /// The image URLs the landing load left for `pending_images`, for the
    /// next document's scripts to wait on instead of fetching them again
    /// (`js/images.rs` — taken by `install_document_with_links`).
    expected_images: Vec<String>,
    /// Land navigations before their images (a window's — `deferred.rs`).
    progressive_load: bool,
    // Where landed pages are recorded for the start page (compat round 7
    // stage 5). Only a person's window sets one — never the agent browser.
    recent: Option<crate::recent::RecentStore>,
    /// The window's `load` waits for dynamic scripts still downloading
    /// (compat round 7 4b — the shell only).
    load_event_pending: bool,
    /// The document's own scripts that are still to run.
    after_parse: scripts::AfterParse,
    /// Typed edits the cached view hasn't seen (compat round 7 4e).
    value_edit: Option<value_repaint::ValueEdit>,
    /// Frames that took that path (for tests).
    value_repaints: usize,
    // Partial style passes (compat round 8 3단계) that ran whole in a row,
    // and how many rebuilds to go without keeping a pass after too many:
    // keeping copies the styled tree, which only pays when the next pass
    // can start from it.
    restyle_misses: u8,
    restyle_rest: u8,
    /// Going to a `#fragment` or back (`place.rs`).
    place: place::Place,
    /// What the last frame did to get its view (compat round 8 0a).
    view_report: view_report::ViewReport,
    /// Diff each whole build against the view before it (`view_report`).
    view_diff: bool,
    /// Fast-path frames and their sameness checks (`view_report`).
    incremental_stats: view_report::IncrementalStats,

    // Provenance of the frame currently being processed — copied from
    // `WindowInput::from_agent` at the top of `display_list`, read by the
    // navigation entry points through `gate`.
    input_from_agent: bool,
    // An agent's page: the person went elsewhere from it ([`Self::note_hand`]).
    by_hand: bool,
    // An agent's page: the person pressed something in it since it is there, or
    // since a call began.
    touched: bool,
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
    // What the input method has open, and where (`ime.rs`).
    typed_with: ime::TypedWith,
    // Gate decisions since the agent layer last asked (`take_policy_events`).
    policy_events: Vec<policy::PolicyEvent>,
    // One of them refused something behind another tab, for the first time.
    refused_unseen: bool,
    // Applied to every JsRuntime this state builds (each install).
    js_options: js::JsOptions,
    // The page area (width, page height in CSS px) scripts see through
    // `matchMedia` / `screen`: set by the embedder before a page's scripts
    // run (`set_viewport`), then tracked from every frame.
    script_viewport: (f32, f32),
    // Ask mode: the agent navigation waiting for a person's answer. What it
    // holds is what the person's card shows, so nothing replaces it once
    // the card is up (`can_ask` is off): a second one is dropped (`unasked`).
    held_navigation: Option<HeldNavigation>,
    // The one on the card, once its page is gone and it can't go out any more.
    // (What the next page tries is a question of its own.)
    left_held: Option<HeldNavigation>,
    // The frame the navigation of the page being started was meant for.
    for_a_frame: Option<frames::FrameAddress>,
    /// The window of the tab that is for, if there is one yet.
    for_window: Option<u32>,
    /// What a question for a tab was about that another took the place of,
    /// until that one is noted.
    replaced: Option<new_tabs::TabRequest>,
    // Which of the navigations of this page comes later: a higher number.
    // What the `submit` handlers of a form start comes before the form's
    // own submission, though it runs after (`drain_activation_queue`).
    order: u64,
    // The highest given out so far.
    orders: u64,
    // Queued, with their order, and not run yet: too many in one frame.
    queued: Vec<(Option<u64>, js::QueuedAction)>,
    // A form for this page itself, till what was asked for with it has run:
    // sent again, it goes elsewhere (`take_back_submission`).
    waiting_form: Option<frames::FrameNavigation>,
    /// Ask mode: whether a question can be put right now. The agent layer
    /// turns it off while no call of the agent's is running: nobody would
    /// get the answer, and the navigation would stay held with no card.
    pub can_ask: bool,
    /// What is held now is no call's to answer for: it gets a card of its own.
    pub asks_alone: bool,
    /// The card that is up is about what this page holds: the page after it may
    /// ask on its own.
    pub has_card: bool,
    // What it is on its way to is an address the person gave the agent: no
    // doing of the agent's, whatever becomes of it.
    handed: bool,
    // The page that was to be there first was one, and a redirect led out of the
    // allowed sites.
    turned_away: bool,
    // While what the person approved starts: where to (`HopGuard::approved`).
    approved: Option<net::Url>,
    /// Replay: only these become questions (`policy::loggable`), the rest is
    /// dropped as if nobody could be asked. `None`: any.
    pub asks_only: Option<Vec<String>>,
    /// How often this document changed as it heard what another window's page
    /// told it.
    pub changed_by_told: u64,
    /// Who sent the tab where it is on its way to, and who brought it where it
    /// is. (Whoever drives it clears the second.)
    sent_by: MovedBy,
    pub moved_by: MovedBy,
    /// The agent was not told of that yet.
    pub untold: bool,
    /// In an agent's page: the person's own hand sent it here.
    pub came_by_hand: bool,
    /// A script had brought it here, or sent it, before a call had to do with
    /// it ([`Self::note_sent_before`]), and the agent was not told.
    pub came_unsaid: bool,
    // Dropped because no question could be put, since the agent layer last
    // asked (`take_unasked`): method and address, each once.
    unasked: Vec<String>,
    // The document's number (`Session::number_document`): a new one on
    // every `install_document`. NodeIds restart from zero in each new
    // Document, so an id is only meaningful together with the generation it
    // was observed in.
    document_generation: u64,
    // The document's `<iframe>`s (`frames.rs`), and — when this page is one
    // — what is around it.
    frames: frames::Frames,
    /// How long an agent's frames wait for a page's `<iframe>` documents,
    /// all of them together (`frames.rs`).
    pub frame_patience: std::time::Duration,
    embedding: Option<frames::Embedding>,
    // Which frame this frame's pointer and keys are for.
    frame_aim: frames::Aim,
    // Navigations frames asked for, on their way to the page's gate.
    frame_navigations: Vec<frames::FrameNavigation>,
    // Links of a frame's document that didn't open, for the page to tell of
    // (`hear_unopened`).
    unopened: Vec<(&'static str, String)>,
    // A frame's document: input reached it, so it has the page API.
    awake: bool,
}

/// Who brought a page of the agent's to where it is, as far as is known.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MovedBy {
    /// Nothing says it was another: the person.
    #[default]
    Person,
    /// A script, behind another tab or in one.
    Script,
    /// A call of the agent's that was about another page, or over by then.
    Call,
}

#[derive(Debug)]
struct PendingNavigation {
    kind: PendingKind,
    /// What was asked for.
    request: crate::navigation::NavigationRequest,
    /// What was in the address bar then.
    bar: String,
    receiver: mpsc::Receiver<WorkerResult>,
    /// What came of it, until that lands.
    came: Option<WorkerResult>,
    /// [`BrowserState::note_hand`].
    by_hand: bool,
    /// [`BrowserState::note_sent_before`].
    unsaid: bool,
}

impl PendingNavigation {
    /// Whether the worker is done.
    fn is_in(&mut self) -> bool {
        if self.came.is_none() {
            match self.receiver.try_recv() {
                Ok(result) => self.came = Some(result),
                Err(error) => return error == mpsc::TryRecvError::Disconnected,
            }
        }
        true
    }
}

// A navigation the gate parked in Ask mode, with everything needed to
// start it later exactly as the agent asked.
#[derive(Debug)]
struct HeldNavigation {
    action: policy::GatedAction,
    request: crate::navigation::NavigationRequest,
    error_title: &'static str,
    /// The frame it is for (`None`: the page).
    frame: Option<frames::FrameAddress>,
    /// The same, or `BrowserState::for_a_frame`.
    aside: Option<frames::FrameAddress>,
    /// `BrowserState::order` when it was held.
    order: u64,
    /// The page's `document_generation`.
    document: u64,
    /// It is for a tab, a new one or another: what that is to be asked.
    for_tab: bool,
    /// The form it sends (`Opening::form`).
    form: Option<(u64, NodeId)>,
    tab: Option<new_tabs::TabRequest>,
    /// Under its card its window went elsewhere: it can't be sent any more.
    /// `Some(true)`: just there, so it was sent.
    overtaken: Option<bool>,
    /// `BrowserState::asks_alone` when it was held.
    alone: bool,
}

impl HeldNavigation {
    /// It goes to the same place: this page (or frame of it), window `goal`,
    /// or the new tab that `form` was to open.
    fn goes_where(&self, for_tab: bool, goal: Option<u32>, form: Option<(u64, NodeId)>) -> bool {
        if !for_tab || !self.for_tab {
            return for_tab == self.for_tab;
        }
        match goal {
            Some(_) => self.tab.as_ref().and_then(|tab| tab.window()) == goal,
            None => form.is_some() && form == self.form,
        }
    }
}

// The status line about something nobody could be asked about.
fn not_sent(what: &str) -> String {
    format!("{NOT_SENT}{what}")
}
const NOT_SENT: &str = "not sent: ";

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
    // The fonts its text was measured with (`font_system::fonts_key`).
    fonts: u64,
    hover: Option<NodeId>,
    focus: Option<NodeId>,
    focus_from_keyboard: bool,
    active: bool,
    view: Rc<DocumentView>,
    // The style pass the view was built from, kept for the next one to
    // start from (compat round 8 3단계 — a window's fast path). Taken out
    // by the next build.
    style: Option<style::KeptStyle>,
}

/// What moved page focus — `:focus-visible` matches after a keyboard move
/// (text entry matches either way).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FocusCause {
    Pointer,
    Keyboard,
    /// `el.focus()` / `el.blur()` from a script.
    Script,
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub address_input: String,
    pub document_html: String,
    pub stylesheet: String,
    pub images: HashMap<String, resource::LoadedImage>,
    pub font_data: Vec<PageFont>,
    pub font_files: crate::fonts::FontFiles,
    pub external_scripts: HashMap<String, String>,
    pub current_url: Option<net::Url>,
    pub status_text: String,
    pub status_color: crate::palette::Tone,
    /// The document's HTTP `Content-Language` (4c).
    pub content_language: Option<String>,
    /// Pre-fetched `<link rel=stylesheet>` sheets (absolute URL → CSS —
    /// compat round 5 3c), restored with the document.
    pub link_sheets: HashMap<String, String>,
    /// Its `Cross-Origin-Opener-Policy`: which windows it may reach.
    pub opener_policy: js::OpenerPolicy,
    /// What a tab shows it by.
    pub favicon: Option<resource::LoadedImage>,
    /// What is to be fetched once it is in: what its load left for then, what
    /// hadn't come when it was left, and the pictures it let go of since
    /// (`history.rs`).
    pub due: crate::navigation::Deferred,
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
        font_data: Vec<PageFont>,
        external_scripts: HashMap<String, String>,
        current_url: Option<net::Url>,
        status_text: impl Into<String>,
    ) -> Self {
        Self::first_page(
            HistoryEntry {
                address_input,
                document_html,
                stylesheet,
                images,
                font_data,
                font_files: crate::fonts::FontFiles::default(),
                external_scripts,
                current_url,
                status_text: status_text.into(),
                status_color: crate::palette::Tone::Ink,
                content_language: None,
                link_sheets: HashMap::new(),
                opener_policy: Default::default(),
                favicon: None,
                due: Default::default(),
            },
            (Session::default(), TabOwner::default()),
            js::JsOptions::default(),
            DEFAULT_SCRIPT_VIEWPORT,
            None,
        )
    }

    /// A tab of `session` (or a frame of one of its pages) on its first
    /// document, `page`, and whose it is. `frame`: that document is an `<iframe>`'s
    /// (`frames.rs`), which decides whether its scripts run — known before
    /// they would.
    fn first_page(
        page: HistoryEntry,
        (session, owner): (Session, TabOwner),
        js_options: js::JsOptions,
        script_viewport: (f32, f32),
        frame: Option<(frames::Embedding, frames::Frames)>,
    ) -> Self {
        let HistoryEntry {
            address_input,
            document_html,
            stylesheet,
            images,
            font_data,
            font_files,
            external_scripts,
            current_url,
            status_text,
            status_color,
            content_language,
            link_sheets,
            opener_policy,
            favicon,
            due,
        } = page;
        let (embedding, frames) = match frame {
            Some((embedding, frames)) => (Some(embedding), frames),
            None => (None, frames::Frames::default()),
        };
        let parsed_document = Rc::new(RefCell::new(
            html::parse(&document_html).unwrap_or_default(),
        ));
        // The sheet list is built lazily on the first `build_or_reuse_view`
        // (driven by `inline_style_revision == None` below).
        let parsed_stylesheets = Vec::new();
        // The runtime shares the document handle so JS-side mutations land
        // in the same arena BrowserState reads for layout.
        let js = if embedding.is_some() {
            js::JsRuntime::without_page_api(parsed_document.clone(), &js_options)
        } else {
            let cookies = session.cookies(owner);
            js::JsRuntime::with_session(parsed_document.clone(), &js_options, cookies)
        };
        js.start_viewport(script_viewport.0, script_viewport.1);
        js.set_page_css(&stylesheet);
        // Bind the URL the script-bound globals (`location.href` etc.)
        // observe. Pages with no resolved URL yet (the about:blank
        // bootstrap and most tests) leave the buffer empty — every
        // location accessor collapses to "" in that state.
        if let Some(url) = current_url.as_ref() {
            js.set_location_url(url.to_string());
        }
        js.install_link_sheets(&link_sheets);
        js.seed_images(&images);
        js.expect_images(due.images.iter().map(net::Url::to_string));
        let mut font_files = font_files;
        if font_files.document.is_none() {
            font_files.document = current_url.clone();
        }
        let font_loads = fonts::FontLoads::after(&mut font_files, session.wake());
        let mut state = Self {
            document_generation: session.number_document(),
            session,
            address_input,
            address_bar_focused: true,
            address_bar_selected: false,
            frame_index: 0,
            caret_clock: None,
            frame_caret_clock: None,
            document_html,
            base_stylesheet: stylesheet.clone(),
            stylesheet,
            link_sheets,
            link_sheet_key: None,
            parsed_document,
            parsed_stylesheets,
            sheet_list: js::sheet_list::SheetList::default(),
            inline_style_revision: None,
            images,
            font_data,
            font_files,
            font_loads,
            system_fonts: false,
            font_set: None,
            current_url,
            last_site: None,
            had_shown: false,
            page_status: (status_text.clone(), status_color),
            status_text,
            status_color,
            chrome_extras: ChromeExtras::default(),
            failed_address: None,
            undrawable_names: Vec::new(),
            tab_strip: None,
            owner,
            scroll_offset: 0.0,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            hovered_node: None,
            focused_node: None,
            focused_input_dirty: false,
            focus_from_keyboard: false,
            js,
            external_scripts,
            content_language,
            cached_view: None,
            retired_view: None,
            hidden: false,
            window: 0,
            opens_tabs: false,
            blank: false,
            opener_policy,
            opening: js::Opening::default(),
            tab_requests: Vec::new(),
            pending_navigation: None,
            pending_images: None,
            expected_images: Vec::new(),
            progressive_load: false,
            recent: None,
            load_event_pending: false,
            after_parse: scripts::AfterParse::default(),
            value_edit: None,
            value_repaints: 0,
            restyle_misses: 0,
            restyle_rest: 0,
            place: place::Place::default(),
            view_report: view_report::ViewReport::default(),
            view_diff: false,
            incremental_stats: view_report::IncrementalStats::default(),
            favicon,
            input_from_agent: false,
            by_hand: false,
            touched: false,
            pointer: pointer::PointerState::default(),
            element_scroll: view::ScrollState::default(),
            scroll_seen: (0.0, view::ScrollState::default()),
            scroll_boxes_dirty: true,
            composition: None,
            address_composing: 0,
            typed_with: ime::TypedWith::default(),
            policy_events: Vec::new(),
            refused_unseen: false,
            js_options,
            script_viewport,
            held_navigation: None,
            left_held: None,
            for_a_frame: None,
            for_window: None,
            replaced: None,
            order: 0,
            orders: 0,
            queued: Vec::new(),
            waiting_form: None,
            can_ask: true,
            asks_alone: false,
            has_card: false,
            approved: None,
            handed: false,
            turned_away: false,
            asks_only: None,
            changed_by_told: 0,
            sent_by: MovedBy::default(),
            moved_by: MovedBy::default(),
            untold: false,
            came_by_hand: false,
            came_unsaid: false,
            unasked: Vec::new(),
            frames,
            frame_patience: frames::MAX_WAIT,
            embedding,
            frame_aim: frames::Aim::default(),
            frame_navigations: Vec::new(),
            unopened: Vec::new(),
            awake: false,
        };
        // The first page seen on construction also runs its scripts so the
        // initial document follows the same lifecycle as later navigations
        // (which all funnel through `install_document`).
        state.js.set_wake(state.session.wake().forward());
        state.apply_default_language();
        state.run_scripts();
        state.absorb_script_images();
        state.start_deferred_loads(due);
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
        self.document_generation = self.session.number_document();
        self.leave_question();
        // The sheet list is rebuilt on the first build of the new document
        // (forced by clearing the revision memo below).
        self.parsed_stylesheets = Vec::new();
        self.sheet_list.clear();
        self.inline_style_revision = None;
        self.font_loads = self
            .font_loads
            .next(&mut self.font_files, self.session.wake());
        if self.font_files.document.is_none() {
            self.font_files.document = self.current_url.clone();
        }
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
            self.session.cookies(self.owner),
        );
        self.queued.clear();
        self.waiting_form = None;
        self.js.start_hidden(self.hidden);
        self.tell_window();
        self.js
            .start_viewport(self.script_viewport.0, self.script_viewport.1);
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
        // `<img>` requests settle against the images the load brought
        // (`js/images.rs`); a progressive load's deferred ones are on
        // their way.
        self.js.seed_images(&self.images);
        self.js.set_wake(self.session.wake().forward());
        self.js
            .expect_images(std::mem::take(&mut self.expected_images));
        self.refresh_link_stylesheet();
        // Nothing in it has focus yet. (Its elements have the numbers the
        // last document's had: Enter would press one of them.)
        self.focused_node = None;
        self.focus_from_keyboard = false;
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
        // So do its frames.
        self.frames.reset(self.is_embedded());
        // Element scroll belongs to one document (NodeIds are reused).
        self.element_scroll.clear();
        self.place = place::Place::default();
        self.scroll_seen = (0.0, view::ScrollState::default());
        self.scroll_boxes_dirty = true;
        self.composition = None;
        self.run_scripts();
        self.absorb_script_images();
        // A top-level script's `a.click()` / `form.requestSubmit`-like
        // activation leaves now, as the agent's (compat round 5 1a(b)).
        self.drain_activation_queue();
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
        self.display_scene(viewport_width, viewport_height, input)
            .into_commands()
    }

    /// [`Self::display_list`] with the page part kept apart (compat round 7
    /// 4a): what a window paints from, so a scroll moves pixels instead of
    /// rastering the whole page again (`mb-shell`'s `Canvas::paint_scene`).
    pub fn display_scene(
        &mut self,
        viewport_width: usize,
        viewport_height: usize,
        input: &input::WindowInput,
    ) -> render::FrameScene {
        // The browser re-builds its visible scene every frame from current state + fresh input.
        self.frame_index = self.frame_index.wrapping_add(1);
        self.frame_caret_clock = self.caret_clock.take();
        self.input_from_agent = input.from_agent;
        let document_view = self.run_frame(viewport_width, viewport_height, input);
        self.end_typing();
        self.scene(viewport_width, &document_view, input)
    }

    /// What `document_view` looks like in the window.
    fn scene(
        &self,
        viewport_width: usize,
        document_view: &DocumentView,
        input: &input::WindowInput,
    ) -> render::FrameScene {
        let hovered_href = self.hovered_href(document_view, input);
        let hovered_action = self.hovered_chrome_action(input, viewport_width);
        profile::time_block("frame::assemble_display_commands", || {
            self.assemble_display_commands(
                viewport_width,
                document_view,
                hovered_href.as_deref(),
                hovered_action,
            )
        })
    }

    /// The link under the pointer.
    fn hovered_href(&self, view: &DocumentView, input: &input::WindowInput) -> Option<String> {
        let links = view::scrolled_links(
            &view.links,
            &view.scrolls,
            &view.clips,
            &self.frame_scroll(),
        );
        self.hovered_link(input, &links)
            .map(|link| link.href.to_string())
    }

    /// One frame of this document — input, scripts, style and layout, the
    /// hit test and what a click starts — for the page and, in its own
    /// coordinates, for a frame's document (`frames.rs`). The view it left.
    fn run_frame(
        &mut self,
        viewport_width: usize,
        viewport_height: usize,
        input: &input::WindowInput,
    ) -> Rc<DocumentView> {
        // Before any script of this frame can measure.
        self.sync_fonts();
        // Drain any completed async load before input dispatch. Refresh today,
        // navigate / navigate_to_href once 5.8b lands. Doing it before
        // `apply_input` matters: a click that lands the same frame the load
        // resolves should see the freshly installed document, not the stale
        // one whose paint we're about to discard.
        self.poll_pending_navigation();
        self.poll_deferred_loads();
        if input.left_mouse_pressed || input.enter_pressed {
            self.frames.renew_loads();
        }
        self.note_keys(input);
        self.js.set_person_input(!input.from_agent);
        let taken = self.apply_input(input, viewport_width, viewport_height);
        let input = taken.as_ref().unwrap_or(input);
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
        self.resize_page(viewport_width, viewport_height);
        self.js.drain_pending_jobs();
        self.finish_load_when_ready();
        // The rendering step: `scroll` events, then rAF (compat round 5 1c).
        self.sync_scroll_from_js();
        self.fire_scroll_events(viewport_height);
        self.js.run_animation_frame_callbacks();
        self.sync_scroll_from_js();
        // (What a page says of itself as it comes is nobody's doing.)
        if self.sync_url_from_js() && self.touched {
            self.note_moved();
        }
        self.absorb_script_images();
        self.poll_added_fonts();

        // `:active` matches only while the left button is held over an
        // already-hovered element — capturing it as a bool here means a
        // mouse-still page hits the view cache every frame, while a
        // press/release cycle naturally produces two cache misses.
        let active = input.left_mouse_held && self.hovered_node.is_some();
        let document_view = self.settled_view(viewport_width, viewport_height, active);
        if self.go_to_due_place(&document_view) {
            self.clamp_scroll(viewport_height, document_view.document_height);
        }

        // Compute the deepest layout-box hit once: `path` feeds the next
        // frame's :hover/:focus styling, `node_id` feeds the click dispatch
        // below. Doing it before `clicked_link` matters because link
        // navigation rebuilds the JS runtime — handlers must run against
        // the page they were registered on, not the next one.
        // A person's wheel holds the hover still (Q3 — `pointer.rs`): no
        // hit test, no pointer events, last frame's `:hover`.
        let hold_hover = self.hover_held_by_wheel(input);
        let hover_hit = if hold_hover {
            None
        } else {
            view::compute_hovered_hit_scrolled(
                input,
                &document_view.layout_root,
                &document_view.clips,
                &document_view.scrolls,
                &self.frame_scroll(),
                self.scroll_offset,
            )
        };

        // The pointer's events and the click (compat round 5 1b —
        // `pointer.rs`): boundary and move events, `pointerdown` /
        // `mousedown` / focus on the press, `pointerup` / `mouseup` and the
        // click on the release — the click's default action through the
        // one activation path (1a). Same hit as `:hover`, so a cover takes
        // the click as in Chrome and a hidden / `pointer-events: none` /
        // inert element is never hit.
        //
        // Over a frame the press is its document's (`frames/input.rs`):
        // here the pointer only rests on the `<iframe>`, which takes focus.
        self.frame_aim.pointer = if hold_hover {
            self.frame_aim.pointer
        } else {
            self.aimed_frame(
                hover_hit.as_ref().and_then(|hit| hit.node_id),
                input.mouse_position,
            )
        };
        if !hold_hover {
            let hit_path = hover_hit.as_ref().map(|hit| hit.path.clone());
            let in_frame = self.frame_aim.pointer.map(|frame| {
                if input.left_mouse_pressed {
                    // (The press moves the page's focus: the person's.)
                    self.js.set_person_input(!input.from_agent);
                    self.set_focus(Some(frame), FocusCause::Pointer);
                    self.js.set_person_input(false);
                }
                input::WindowInput {
                    left_mouse_pressed: false,
                    left_mouse_held: false,
                    middle_clicked: false,
                    ..input.clone()
                }
            });
            self.dispatch_pointer(
                in_frame.as_ref().unwrap_or(input),
                pointer::page_point(input),
                hover_hit.as_ref().and_then(|hit| hit.node_id),
                hit_path,
            );
        }
        self.sync_scroll_from_js();

        self.clamp_scroll(viewport_height, document_view.document_height);
        self.push_scroll_to_js(&document_view, viewport_width, viewport_height);
        // ResizeObserver, then IntersectionObserver: after this frame's
        // layout and scroll (compat round 6 2b).
        self.js.update_resize_observers();
        self.js.update_intersection_observers(self.scroll_offset);
        // The next frame's style pass picks up `hovered_node` — a
        // deliberate one-frame lag that keeps style and layout strictly
        // forward, no double-pass per frame required.
        //
        // The hit's NodeId; for a hit without one, its layout path read as
        // a DOM path (the fallback the path era had — layout drops
        // `display:none` children and whitespace text, so it can drift).
        if !hold_hover {
            let hovered = hover_hit.and_then(|hit| {
                hit.node_id
                    .or_else(|| node_id_for_dom_path(&self.parsed_document.borrow(), &hit.path))
            });
            self.hover_hit_tested(hovered != self.hovered_node);
            self.hovered_node = hovered;
        }

        self.update_frames(&document_view, input);
        // Held by nobody but the cache: a link to a place in the page lays
        // it out again, and only then in part (`scroll_to_fragment`).
        drop(document_view);
        // The frame's one drain (after input, timers and rAF).
        self.drain_activation_queue();
        self.run_frame_navigations();
        match self.current_view() {
            Some(view) => view,
            None => self.build_or_reuse_view(viewport_width, viewport_height, active),
        }
    }

    // Tab: next focusable element after the focused one, in document order,
    // wrapping around when `wrap` (else false at the end). Only rendered
    // elements are candidates, and of `<iframe>`s the loaded ones.
    pub(super) fn focus_next(&mut self, wrap: bool) -> bool {
        let rendered = match self.cached_view.as_ref() {
            Some(cached) => {
                let mut ids = std::collections::BTreeSet::new();
                collect_box_node_ids(&cached.view.layout_root, &mut ids);
                ids
            }
            None => return false,
        };
        let (candidates, current) = {
            let document = self.parsed_document.borrow();
            let mut order = Vec::new();
            if let Some(&root) = document.roots().last() {
                collect_focusable(&document, root, &mut order);
            }
            let candidates: Vec<NodeId> = order
                .into_iter()
                .filter(|&id| {
                    let frame = document
                        .element_data(id)
                        .is_some_and(|e| e.tag_name == "iframe");
                    rendered.contains(&id) && (!frame || self.takes_input(id))
                })
                .collect();
            (candidates, self.focused_element())
        };
        let next = match current.and_then(|c| candidates.iter().position(|&id| id == c)) {
            Some(i) if wrap => candidates.get((i + 1) % candidates.len()),
            Some(i) => candidates.get(i + 1),
            None => candidates.first(),
        };
        let Some(&next) = next else {
            return false;
        };
        self.set_focus(Some(next), FocusCause::Keyboard);
        true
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

    /// The session this page is a tab of.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// A new number every time a new document is installed (navigation,
    /// back/forward, refresh), never the same as another tab's. See the
    /// field comment.
    pub fn document_generation(&self) -> u64 {
        self.document_generation
    }

    /// The element that currently has page focus, if any.
    pub fn focused_element(&self) -> Option<NodeId> {
        self.focused_node_id()
    }

    /// The page an agent's navigation leaves, for the policy gate. An error
    /// page (a 404, a failed load) and the start page have no URL, but the
    /// agent still carries what it read on the site before them: that site
    /// stays the one being left until another loads.
    pub fn site_left(&self) -> Option<net::Url> {
        self.current_url
            .as_ref()
            .or(self.last_site.as_ref())
            .cloned()
    }

    /// Some page loaded here.
    pub(super) fn has_shown(&self) -> bool {
        let mut kept = self.back_stack.iter().chain(&self.forward_stack);
        self.had_shown
            || self.current_url.is_some()
            || kept.any(|entry| entry.current_url.is_some())
    }

    /// The origin of the site that is still being left here, where the page has
    /// no address of its own, and whether that is this tab's: some page loaded
    /// in it. (Else it is the site of the tab before it.)
    pub fn unseen_site(&self) -> Option<(String, bool)> {
        let site = self.last_site.as_ref();
        let site = site.filter(|_| self.current_url.is_none() && !self.has_pending_navigation());
        site.map(|site| (policy::origin_of(site), self.has_shown()))
    }

    /// Replay: have that.
    pub fn restore_unseen_site(&mut self, site: Option<&(String, bool)>) {
        self.last_site = site.and_then(|(origin, _)| net::Url::parse(origin).ok());
        self.had_shown = site.is_some_and(|(_, shown)| *shown);
    }

    /// Take over from a browser whose `site_left` was `site` (rebuilt after
    /// a panic): should that page not load again, the gate still knows
    /// which site the agent comes from.
    pub fn continue_from(&mut self, site: net::Url) {
        self.last_site = Some(site);
    }

    /// Ask the policy gate whether a navigation may start. Records what it
    /// decided (for risky or blocked actions) and returns false to stop it.
    pub(super) fn gate(
        &mut self,
        kind: policy::GatedKind,
        target: &net::Url,
        request: &crate::navigation::NavigationRequest,
        error_title: &'static str,
        frame: Option<frames::FrameAddress>,
    ) -> bool {
        // (The frame that was for may have gone.)
        self.leave_question();
        let method = request.method.as_str();
        let action = policy::GatedAction {
            kind,
            method: method.to_string(),
            target: target.clone(),
        };
        let leaving = self.site_left();
        let decision = policy::decide(
            &mut self.session.agent_policy(),
            self.input_from_agent,
            leaving.as_ref(),
            &action,
        );
        let asks = match &self.asks_only {
            Some(only) => only.contains(&policy::loggable(&action)),
            None => true,
        };
        let allowed = matches!(
            decision,
            policy::PolicyDecision::Allowed | policy::PolicyDecision::Approved
        );
        let aside = frame.clone().or_else(|| self.for_a_frame.clone());
        // (With no tabs the page itself goes where a new one would.)
        let for_tab = self.opens_tabs && frames::FrameAddress::rank(aside.as_ref()) == 1;
        if decision == policy::PolicyDecision::Held
            && let Some(held) = &mut self.held_navigation
            && held.action == action
            && held.request == *request
            && held.frame == frame
            && held.goes_where(for_tab, self.for_window, self.opening.form)
        {
            // (The same once more — a button that calls `submit()` and lets
            // its default action run too — is that question.)
            held.order = held.order.max(self.order);
            return false;
        }
        // (The person did it on the page under its card: an answer sends it no
        // second time.)
        if allowed
            && !self.can_ask
            && let Some(held) = &mut self.held_navigation
            && held.action == action
            && held.request == *request
            && held.frame == frame
            && held.goes_where(for_tab, self.for_window, self.opening.form)
        {
            held.overtaken = Some(true);
        }
        // As long as the call runs no card shows what is held, and as in any
        // browser the later one goes: an autosave, then the submit or the
        // link the agent pressed. But not what is only sent into a frame on
        // the side (`FrameAddress::rank`). One that really goes into another
        // frame without a question leaves both.
        let stays = kind == policy::GatedKind::Navigate
            && frame.is_none()
            && self.is_same_document_fragment(target);
        // (While the page or the frame is on its way elsewhere, nothing goes
        // into the frame.)
        let nowhere = decision == policy::PolicyDecision::Held
            && !for_tab
            && aside.as_ref().is_some_and(|aside| {
                self.pending_navigation.is_some() || !self.takes_navigations(aside)
            });
        let asks = asks && self.can_ask && !nowhere;
        // (What goes to another tab, and what goes here, keep out of each
        // other's way: only two questions do not.)
        if let Some(held) = &self.held_navigation
            && self.can_ask
            && !stays
            && !(allowed && (for_tab || held.for_tab))
            && (allowed || (decision == policy::PolicyDecision::Held && asks))
        {
            let later = self.order >= held.order;
            let of = |aside: &Option<_>| frames::FrameAddress::rank(aside.as_ref());
            let (rank, held_rank) = (of(&aside), of(&held.aside));
            let same_frame = match (&held.aside, &frame) {
                (Some(held), Some(frame)) => frame.holds(held),
                _ => false,
            };
            let form = self.opening.form;
            let goes = if form.is_some() && held.form == form {
                // (A form is on its way to one place, wherever that is.)
                Some(later)
            } else if rank != held_rank && !(allowed && frame.is_some()) {
                Some(rank > held_rank)
            } else if allowed && rank == 0 && !same_frame {
                // (For want of its frame the page would go.)
                frame.is_none().then_some(false)
            } else if rank == 1
                && held.action.kind == policy::GatedKind::Submit
                && kind == policy::GatedKind::Navigate
            {
                // (Two new tabs don't replace each other: the form counts.)
                Some(false)
            } else {
                Some(later)
            };
            // (The one that goes says nothing of the other then.)
            let twice = held.action == action && (held.form.is_none() || held.form != form);
            match goes {
                Some(true) => {
                    let (what, aside) = (held.action.clone(), held.for_tab);
                    let tab = self.held_navigation.take().and_then(|held| held.tab);
                    self.drop_unasked(&what, twice && aside);
                    match for_tab {
                        true => self.replaced = tab,
                        false => self.drop_tab(tab),
                    }
                }
                Some(false) => {
                    self.drop_unasked(&action, twice && for_tab);
                    return false;
                }
                None => {}
            }
        }
        if decision == policy::PolicyDecision::Held && (!asks || self.held_navigation.is_some()) {
            self.drop_unasked(&action, false);
            return false;
        }
        if decision != policy::PolicyDecision::Allowed {
            if !allowed {
                let what = match decision {
                    policy::PolicyDecision::Denied { remembered: true } => {
                        "refused (refused before)"
                    }
                    policy::PolicyDecision::Denied { .. } => "refused",
                    policy::PolicyDecision::Blocked => "blocked (not an allowed origin)",
                    _ => "held for the person's answer",
                };
                page_log!(
                    "[policy] agent action {what}: {}",
                    policy::loggable(&action)
                );
            }
            if decision == policy::PolicyDecision::Held {
                // Ask mode: park the exact request until a person answers.
                self.held_navigation = Some(HeldNavigation {
                    action: action.clone(),
                    request: request.clone(),
                    error_title,
                    frame,
                    aside,
                    order: self.order,
                    document: self.document_generation,
                    for_tab,
                    form: self.opening.form,
                    tab: None,
                    overtaken: None,
                    alone: self.asks_alone,
                });
            }
            if allowed {
                self.forget_unasked(&action);
            }
            self.note_event(policy::PolicyEvent { action, decision });
        } else {
            self.forget_unasked(&action);
        }
        allowed
    }

    // Ask mode, and no question can be put for `action`: it isn't sent. The
    // person and the agent are both told, once however often a page tries.
    // `other_tab`: it says that it was for one.
    fn drop_unasked(&mut self, action: &policy::GatedAction, other_tab: bool) {
        const MAX: usize = 20;
        let mut what = policy::loggable(action);
        if other_tab {
            what.push_str(" (in another tab)");
        }
        self.set_status(not_sent(&what), crate::palette::Tone::Stop);
        if self.unasked.len() >= MAX || self.unasked.contains(&what) {
            return;
        }
        page_log!("[policy] agent action dropped (nobody could be asked): {what}");
        self.unasked.push(what);
    }

    // `action` goes out now, whatever became of an earlier try.
    fn forget_unasked(&mut self, action: &policy::GatedAction) {
        let sent = policy::loggable(action);
        self.unasked.retain(|what| *what != sent);
        if self.status_text == not_sent(&sent) {
            self.status_text.clear();
        }
    }

    /// What the gate dropped because no question could be put for it, since
    /// the last call. Nobody refused these, so none is remembered.
    pub fn take_unasked(&mut self) -> Vec<String> {
        std::mem::take(&mut self.unasked)
    }

    /// The question for the held action goes away without an answer (its
    /// call ended some other way): dropped, not refused.
    pub fn drop_held(&mut self) {
        if let Some(held) = self.take_question() {
            if held.overtaken != Some(true) {
                self.drop_unasked(&held.action, false);
            }
            self.drop_tab(held.tab);
        }
    }

    /// The same for what a call was to answer for. (What is no call's is still to
    /// be asked.)
    pub fn drop_calls_held(&mut self) {
        if self.left_held.as_ref().is_some_and(|left| !left.alone) {
            self.drop_held();
        }
        if self.left_held.is_none() && !self.holds_alone() {
            self.drop_held();
        }
    }

    /// The one on the card, if one is up.
    fn question(&self) -> Option<&HeldNavigation> {
        self.left_held.as_ref().or(self.held_navigation.as_ref())
    }

    fn take_question(&mut self) -> Option<HeldNavigation> {
        self.left_held
            .take()
            .or_else(|| self.held_navigation.take())
    }

    /// `old`, whose place this page takes, crashed. The card is still to say what
    /// became of its question.
    fn keep_question(&mut self, old: &mut Self) {
        self.has_card = old.has_card;
        if let Some(mut held) = old.take_question().filter(|_| old.has_card) {
            held.overtaken.get_or_insert(false);
            // (The new tab it was for is never made.)
            held.tab = None;
            self.left_held = Some(held);
        }
    }

    /// The card is up for a page (or frame) that is gone: it is in nobody's way,
    /// and what the next one tries gets one after it.
    fn leave_question(&mut self) {
        if !self.has_card || self.left_held.is_some() || !self.is_lost() {
            return;
        }
        if let Some(mut held) = self.held_navigation.take() {
            held.overtaken.get_or_insert(false);
            self.left_held = Some(held);
            (self.can_ask, self.asks_alone) = (true, true);
        }
    }

    /// The gate just held what a tab is to load, and nobody said yet which.
    fn waits_for_tab(&self) -> bool {
        let held = self.held_navigation.as_ref();
        held.is_some_and(|held| held.for_tab && held.tab.is_none() && held.overtaken.is_none())
    }

    fn hold_tab(&mut self, request: new_tabs::TabRequest) {
        if let Some(held) = &mut self.held_navigation {
            held.tab = Some(request);
        }
    }

    /// `tab` is not going to load anything. (A new one is never made.)
    fn drop_tab(&self, tab: Option<new_tabs::TabRequest>) {
        if let Some(new_tabs::TabRequest::Go { window, .. }) = tab {
            self.leave_blank(window);
        }
    }

    /// The same when it can't go out any more: the page it is of left, or
    /// its frame did. For before its card is put up.
    pub fn drop_stale_held(&mut self) {
        let here = self.held_navigation.as_ref();
        let leaves = here.is_some_and(|held| !held.for_tab) && self.pending_navigation.is_some();
        if leaves || self.is_lost() {
            self.drop_held();
        }
    }

    /// The page that held it is gone, or the frame it was for. (What is for
    /// another tab can go still.)
    pub fn held_is_lost(&mut self) -> bool {
        self.left_held.is_some() || self.is_lost()
    }

    /// An answer sends it no more: that, or what it was to load or to replace
    /// went out without one.
    pub fn held_is_over(&self) -> bool {
        self.question().is_some_and(|held| held.overtaken.is_some())
    }

    /// The card is about a page before this one.
    pub fn asked_before(&self) -> bool {
        self.left_held.is_some()
    }

    fn is_lost(&mut self) -> bool {
        let Some(held) = self.held_navigation.as_ref().filter(|held| !held.for_tab) else {
            return false;
        };
        let (document, aside) = (held.document, held.aside.clone());
        document != self.document_generation
            || aside.is_some_and(|frame| !self.takes_navigations(&frame))
    }

    // A navigation that goes nowhere — the page is on its way elsewhere, or
    // what it is of or for is gone: told where it would have been a question.
    fn drop_lost(
        &mut self,
        kind: policy::GatedKind,
        target: net::Url,
        request: &crate::navigation::NavigationRequest,
    ) {
        // (Not what is on its way itself, once more.)
        let same = self.pending_navigation.as_ref().is_some_and(|pending| {
            let going = &pending.request;
            (&going.method, &going.body) == (&request.method, &request.body)
                && net::Url::parse(&going.url).is_ok_and(|url| url == target)
        });
        if same || self.session.agent_policy().approve != policy::ApproveMode::Ask {
            return;
        }
        let action = policy::GatedAction {
            kind,
            method: request.method.clone(),
            target,
        };
        let leaving = self.site_left();
        let agent = self.input_from_agent;
        let decision = {
            let mut policy = self.session.agent_policy();
            policy::decide(&mut policy, agent, leaving.as_ref(), &action)
        };
        if decision == policy::PolicyDecision::Held {
            self.drop_unasked(&action, false);
        }
    }

    /// The agent action waiting for a person's answer (Ask mode), if any.
    pub fn held_action(&self) -> Option<&policy::GatedAction> {
        self.question().map(|held| &held.action)
    }

    /// It was held while no call ran that could answer for it.
    pub fn holds_alone(&self) -> bool {
        let held = self.held_navigation.as_ref();
        held.is_some_and(|held| held.alone)
    }

    /// The same request went out meanwhile, without an answer: the person sent
    /// it on the page.
    pub fn held_was_sent(&self) -> bool {
        self.question()
            .is_some_and(|held| held.overtaken == Some(true))
    }

    /// That is to open or to go to another tab.
    pub fn holds_for_a_tab(&self) -> bool {
        self.question().is_some_and(|held| held.for_tab)
    }

    /// Answer the held action. Approved: the parked request starts now
    /// (still as an agent navigation, so its redirect hops are gated).
    /// Refused: it's dropped and remembered for the session. Either way a
    /// policy event records the answer. Returns false if nothing was held.
    pub fn resolve_held(&mut self, approve: bool) -> bool {
        let Some(held) = self.take_question() else {
            return false;
        };
        if approve {
            if !self.session.agent_policy().allows(&held.action.target) {
                // (The list comes before any answer, now too.)
                self.policy_events.push(policy::PolicyEvent {
                    action: held.action,
                    decision: policy::PolicyDecision::Blocked,
                });
                self.drop_tab(held.tab);
                return true;
            }
            if let Some(sent) = held.overtaken {
                self.policy_events.push(policy::PolicyEvent {
                    action: held.action,
                    decision: match sent {
                        true => policy::PolicyDecision::Approved,
                        false => policy::PolicyDecision::Denied { remembered: false },
                    },
                });
                return true;
            }
            if let Some(mut tab) = held.tab {
                if !self.has_window(&tab) {
                    // It was closed meanwhile: nothing goes out.
                    self.policy_events.push(policy::PolicyEvent {
                        action: held.action,
                        decision: policy::PolicyDecision::Denied { remembered: false },
                    });
                    return true;
                }
                // (Whatever this page is doing.)
                self.forget_unasked(&held.action);
                self.expect(&tab, true);
                tab.approve();
                self.tab_requests.push(tab);
                self.policy_events.push(policy::PolicyEvent {
                    action: held.action,
                    decision: policy::PolicyDecision::Approved,
                });
                return true;
            }
            if self.pending_navigation.is_some() {
                // Something else is already loading; refuse rather than
                // silently dropping the person's approval.
                self.policy_events.push(policy::PolicyEvent {
                    action: held.action,
                    decision: policy::PolicyDecision::Denied { remembered: false },
                });
                return true;
            }
            self.forget_unasked(&held.action);
            let previous = self.input_from_agent;
            self.input_from_agent = true;
            self.approved = Some(held.action.target.clone());
            let started = if let Some(frame) = &held.frame {
                self.renew_frame_patience();
                self.load_in_frame(frame, held.request)
            } else {
                self.address_input = held.request.url.clone();
                self.address_bar_selected = false;
                self.address_bar_focused = false;
                self.spawn_navigation(held.request, held.error_title);
                true
            };
            self.input_from_agent = previous;
            self.approved = None;
            self.policy_events.push(policy::PolicyEvent {
                action: held.action,
                decision: if started {
                    policy::PolicyDecision::Approved
                } else {
                    // Its frame is gone or shows something else by now.
                    policy::PolicyDecision::Denied { remembered: false }
                },
            });
        } else {
            self.session.agent_policy().record_denial(&held.action);
            self.drop_tab(held.tab);
            self.policy_events.push(policy::PolicyEvent {
                action: held.action,
                decision: policy::PolicyDecision::Denied { remembered: false },
            });
        }
        true
    }

    /// The person does the held step themselves: it isn't sent, and nobody
    /// refused it. What it was; `None` if nothing was held.
    pub fn take_held(&mut self) -> Option<policy::GatedAction> {
        let held = self.take_question()?;
        self.drop_tab(held.tab);
        Some(held.action)
    }

    /// The person changed the allowed sites while an action was held and
    /// its target is outside them now: drop it as the gate would have
    /// (`Blocked` — not a refusal, so nothing is remembered). Returns false
    /// if nothing was held.
    pub fn block_held(&mut self) -> bool {
        let Some(held) = self.take_question() else {
            return false;
        };
        self.drop_tab(held.tab);
        self.policy_events.push(policy::PolicyEvent {
            action: held.action,
            decision: policy::PolicyDecision::Blocked,
        });
        true
    }

    pub(super) fn note_event(&mut self, event: policy::PolicyEvent) {
        let refused = matches!(
            event.decision,
            policy::PolicyDecision::Denied { remembered: false } | policy::PolicyDecision::Blocked
        );
        self.refused_unseen |= refused && self.is_hidden();
        self.policy_events.push(event);
    }

    /// The last one alone: of the answer just given.
    pub fn take_last_event(&mut self) -> Option<policy::PolicyEvent> {
        self.policy_events.pop()
    }

    /// Whether it was refused something while it was behind, of what
    /// [`Self::take_policy_events`] would give.
    pub fn was_refused_unseen(&self) -> bool {
        self.refused_unseen
    }

    /// Gate decisions (approved / denied / blocked) since the last call.
    pub fn take_policy_events(&mut self) -> Vec<policy::PolicyEvent> {
        self.refused_unseen = false;
        std::mem::take(&mut self.policy_events)
    }

    /// Run the navigations and submissions activation queued (compat
    /// round 5 1a(b)) — once per frame and at the end of
    /// `install_document`. Each goes through the policy gate as the
    /// person's only when it was queued while an event a person's press,
    /// release or key caused was being dispatched; anything a timer, rAF, a
    /// top-level script, a passing pointer or the agent caused is the
    /// agent's (`from_agent`). In a person's own tab ([`TabOwner`]) it is
    /// all the person's: no agent can be behind it. A submit handler can
    /// queue more, so a few rounds.
    pub(super) fn drain_activation_queue(&mut self) {
        self.run_activation_queue();
        if let Some(form) = self.waiting_form.take() {
            self.run_asked(form);
        }
    }

    fn run_activation_queue(&mut self) {
        for _ in 0..8 {
            let new = self.js.take_queued_actions().into_iter();
            self.queued.extend(new.map(|item| (None, item)));
            if self.queued.is_empty() {
                return;
            }
            for (order, item) in std::mem::take(&mut self.queued) {
                // (Room for what its handlers start, and theirs.)
                self.order = order.unwrap_or_else(|| {
                    self.orders += 16;
                    self.orders
                });
                let submits = matches!(item.action, js::ActivationAction::Submit { .. });
                let next = self.order.saturating_sub(submits.into());
                let previous = self.input_from_agent;
                self.input_from_agent = !item.from_person && self.owner == TabOwner::Agent;
                self.opening = item.opening;
                match item.action {
                    js::ActivationAction::Navigate { href, target } => {
                        self.navigate_in(&href, &target);
                    }
                    js::ActivationAction::Submit {
                        form,
                        submitter,
                        target,
                    } => self.try_submit_form(form, submitter, target),
                    js::ActivationAction::Focus(id) => self.focus_from_script(id),
                    js::ActivationAction::Blur(id) => self.blur_from_script(id),
                    js::ActivationAction::Window(action) => self.act_on_window(action),
                }
                self.input_from_agent = previous;
                self.opening = js::Opening::default();
                let started = self.js.take_queued_actions().into_iter();
                self.queued.extend(started.map(|item| (Some(next), item)));
                // (As many as script can queue at once.)
                self.queued.truncate(js::MAX_QUEUED);
            }
        }
    }

    /// Carry out the `focus()` and `blur()` calls that wait in the queue, and
    /// only them: before the next key of the same frame.
    fn follow_script_focus(&mut self) {
        for action in self.js.take_queued_focus() {
            match action {
                js::ActivationAction::Focus(id) => self.focus_from_script(id),
                js::ActivationAction::Blur(id) => self.blur_from_script(id),
                _ => {}
            }
        }
    }

    // Move page focus to `new_focus`, firing change/blur on the old
    // element and focus on the new one. Shared by click and Tab. `cause`
    // is recorded even when the target doesn't change: Tab onto the
    // element a click already focused shows the ring (Chrome does too).
    pub(super) fn set_focus(&mut self, new_focus: Option<NodeId>, cause: FocusCause) {
        self.focus_from_keyboard = cause == FocusCause::Keyboard;
        if new_focus == self.focused_node {
            return;
        }
        // An old focus that left the document gets no blur.
        let old_id = self.focused_element();
        let new_id = new_focus;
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
            // `document.activeElement` is the body while `blur` runs
            // (Chrome), the new element while `focus` runs.
            self.js.set_focused_element(None);
            self.js.dispatch_event_at(id, "blur");
        }
        // Reset for the next focus session whether or not we
        // fired change — the new input starts with a clean slate.
        self.focused_input_dirty = false;
        self.js.set_focused_element(new_id);
        if let Some(id) = new_id {
            self.js.dispatch_event_at(id, "focus");
        }
        self.focused_node = new_focus;
    }

    /// `el.focus()` (compat round 6 2d): the element takes page focus when
    /// it is in the document and Tab could reach it (`is_focusable` — the
    /// same rule as sequential focus); otherwise nothing, as in Chrome for
    /// an element that isn't focusable. No focus ring (`Script` — not the
    /// keyboard).
    fn focus_from_script(&mut self, id: NodeId) {
        let focusable = {
            let document = self.parsed_document.borrow();
            document.is_connected(id) && editing::is_focusable(&document, id)
        };
        if focusable {
            self.set_focus(Some(id), FocusCause::Script);
        }
    }

    /// `el.blur()`: page focus goes to nothing if `id` has it.
    fn blur_from_script(&mut self, id: NodeId) {
        if self.focused_node_id() == Some(id) {
            self.set_focus(None, FocusCause::Script);
        }
    }

    /// The focused page element while it is still in the document (a
    /// removed element keeps no focus — Chrome moves it to the body).
    fn focused_node_id(&self) -> Option<NodeId> {
        self.focused_node
            .filter(|&id| self.parsed_document.borrow().is_connected(id))
    }

    /// The node at child-index `path` from the page root (`roots().last()`
    /// — what the view renders), for tests and probes that name nodes by
    /// position. DOM children: never inside a shadow tree.
    pub fn node_at_dom_path(&self, path: &[usize]) -> Option<NodeId> {
        node_id_for_dom_path(&self.parsed_document.borrow(), path)
    }
}

/// The page area scripts see until the embedder says otherwise — the
/// agent's default (`MediaContext::DESKTOP`, 1280 × 800).
const DEFAULT_SCRIPT_VIEWPORT: (f32, f32) = (1280.0, 800.0);

/// Half a caret blink, ms: on this long, then off this long (30 frames at
/// 60 fps — what the frame-count cadence gives).
const CARET_BLINK_MS: u64 = 500;

// Font system now lives in `mb-render::font_system`; re-export the public
// helpers so `state::install_fonts` etc. remain valid call sites.
pub use mb_render::font_system::{
    FontFile, PageFont, install_fonts, shared_font_system, shared_swash_cache, system_families,
};

#[cfg(test)]
mod tests;
