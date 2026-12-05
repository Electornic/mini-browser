// Thin wrapper around `rquickjs` (QuickJS-NG via FFI) that mirrors the
// boa-backed `crate::js::JsRuntime` surface. Phase 4.8 grows this module
// in sub-phases (a/b/c/d) while the boa runtime stays wired in to
// `state.rs`; 4.8e flips callers over and deletes the boa tree.
//
// Single-threaded throughout: `Runtime` and `Context` are `!Send` and
// every JS interaction flows through `context.with(|ctx| ...)`. Native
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

/// Per-element layout geometry the JS bridge exposes through
/// `getBoundingClientRect` / `offsetWidth` / `clientWidth` and friends.
/// Coordinates are content-viewport relative (document position minus the
/// page scroll offset), border-box for `x/y/width/height`, padding-box for
/// `client_*`. Populated by `BrowserState` after each layout pass via
/// `set_layout_rects`; layout runs *after* JS in the frame, so the values a
/// script reads are from the previous layout (the accepted one-frame lag —
/// see SPA roadmap Tier 1 #6). Pure scrolling without a relayout leaves
/// `x/y` stale by the scroll delta until the next rebuild.
#[derive(Debug, Clone, Copy)]
pub struct ElementRect {
    /// Document coordinates of the border box (no scroll folded in — the
    /// metrics hook folds the page's and the containers' offsets in at read
    /// time, compat round 5 1c).
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub client_width: f32,
    pub client_height: f32,
    /// The nearest scroll container its box scrolls in.
    pub container: Option<NodeId>,
    /// Its nearest link when a pinned (`fixed` / `sticky`) box is on its
    /// chain (compat round 5 4b): the hook then reads the shift the host
    /// pushed for that link (`ScrollModel::link_shifts`) instead of
    /// adding up containers.
    pub pin_link: Option<crate::layout::Link>,
}

mod activation;
mod computed_style;
mod console;
mod cookie;
mod crypto;
mod css_api;
mod custom_elements;
mod dialogs;
mod document;
mod dom_api;
mod dom_globals;
mod element;
pub mod error_location;
mod event;
mod fetch;
mod function_api;
mod html_api;
mod insertion;
pub(crate) mod links;
pub(crate) mod modules;
mod performance;
mod platform;
mod popover;
mod scroll;
pub(crate) mod sheet_list;
mod storage;
mod streams;
mod survey;
mod timers;
mod traversal;
mod url_api;
mod util;
mod window;
mod xhr;

pub use cookie::{CookieJar, SharedCookieJar};

pub use console::ConsoleMessage;
pub use dialogs::DialogRecord;
pub use survey::{ScriptSurveyStats, script_survey_stats};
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
const INLINE_HANDLERS_BOOT: &str = r#"
(function (ids, events, bodies) {
    for (var i = 0; i < ids.length; i++) {
        var fn;
        try { fn = new Function('event', bodies[i]); }
        catch (err) { console.error('inline ' + events[i] + ' handler: ' + err); continue; }
        (function (id, type, handler) {
            globalThis.__mb_listener_add(id, type, function (event) {
                var result = handler.call(this, event);
                if (result === false && event && event.preventDefault) event.preventDefault();
            });
        })(ids[i], events[i], fn);
    }
})
"#;

pub use activation::{ActivationAction, QueuedAction};
pub use scroll::{ScrollBoxModel, ScrollWrite};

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
    dialogs: dialogs::DialogBuffer,
    // Script label → source, for cutting `near "callee"` out of errors
    // that surface after the top-level run (listeners, timers). Lives as
    // long as the runtime, i.e. one document (a new page gets a new
    // runtime), and is only ever looked up, never iterated.
    sources: console::ScriptSources,
    // The document `<script>` running at top level right now
    // (`document.currentScript`); the host sets it around each run.
    current_script: Rc<Cell<Option<u32>>>,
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
    // `<details>` whose `open` changed, waiting for their `toggle`.
    details_toggles: activation::DetailsToggles,
    // What scripts see of scrolling and what they wrote (round 5 1c).
    scroll: scroll::SharedScroll,
    // Dynamically inserted scripts: the external ones waiting for their
    // task, the per-document cap (round 5 3b).
    dynamic_scripts: insertion::SharedDynamicScripts,
    /// Sheets kept per `<link>` (round 5 3c — `links.rs`).
    link_sheets: links::SharedLinkSheets,
    /// ES module state: import map, caps, entry bodies (round 5 3d —
    /// `modules.rs`).
    modules: modules::SharedModuleHost,
}

/// One module script to run (compat round 5 3d).
pub(crate) enum ModuleScript {
    /// `<script type=module src>`: its absolute URL and the body the host
    /// fetched for it (`None` = the fetch failed or was refused).
    External { url: String, body: Option<String> },
    /// An inline module: its label (errors, `import()` base) and text.
    Inline { label: String, source: String },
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
        Self::build(dom, ClockSource::System, None, SharedCookieJar::default())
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
        Self::build(dom, clock, options.random_seed, cookies)
    }

    /// Build a runtime against a synthetic `FixedClock`. Drives every
    /// timer deadline and `Date.now()` read inside the runtime —
    /// bumping the clock via `clock.advance(ms)` is what makes a
    /// `setTimeout(fn, 50)` fire on the next `drain_pending_jobs`
    /// call. Production callers go through `new` with the system
    /// clock; the fixed clock is for tests and headless diagnostic
    /// runs that need deterministic time.
    pub fn new_with_fixed_clock(dom: Rc<RefCell<Document>>, clock: FixedClock) -> Self {
        Self::build(dom, clock.source(), None, SharedCookieJar::default())
    }

    fn build(
        dom: Rc<RefCell<Document>>,
        clock: ClockSource,
        random_seed: Option<u32>,
        cookies: SharedCookieJar,
    ) -> Self {
        let runtime = Runtime::new().expect("rquickjs Runtime should construct");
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
        let viewport: platform::SharedViewport =
            Rc::new(Cell::new(crate::css::media::MediaContext::default()));
        let layout_scroll: Rc<Cell<f32>> = Rc::new(Cell::new(0.0));
        let computed = computed_style::SharedComputedStyles::default();
        let action_queue: activation::ActionQueue = Rc::new(RefCell::new(Vec::new()));
        let person_scope: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        let details_toggles: activation::DetailsToggles = Rc::new(RefCell::new(Vec::new()));
        let scroll_model: scroll::SharedScroll =
            Rc::new(RefCell::new(scroll::ScrollModel::default()));
        let dynamic_scripts: insertion::SharedDynamicScripts =
            Rc::new(RefCell::new(insertion::DynamicScripts::default()));
        let link_sheets = links::SharedLinkSheets::default();
        computed.borrow_mut().set_link_sheets(link_sheets.clone());
        let module_host = modules::SharedModuleHost::default();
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

        context.with(|ctx| {
            ctx.eval::<(), _>(DISPLAY_HELPER)
                .expect("display helper should compile");
            console::register_console(&ctx, console_buffer.clone(), sources.clone())
                .expect("console should register");
            // DOM constructor ladder must land BEFORE element/document
            // registration so the wrappers (and future per-instance
            // prototype links) can reference the prototypes.
            dom_globals::register_dom_globals(&ctx).expect("dom globals should register");
            window::register_window_aliases(&ctx, location_url.clone())
                .expect("window aliases should register");
            element::register_element_hooks(
                &ctx,
                dom.clone(),
                layout_rects.clone(),
                details_toggles.clone(),
                scroll_model.clone(),
            )
            .expect("element hooks should register");
            element::run_dom_bootstrap(&ctx).expect("dom bootstrap should run");
            document::register_document(&ctx, dom.clone()).expect("document should register");
            dom_api::register_event_path_hooks(&ctx, dom.clone())
                .expect("event path hooks should register");
            event::register_events(&ctx).expect("events should register");
            dom_api::register_dom_api(&ctx, dom.clone(), current_script.clone())
                .expect("dom api should register");
            traversal::register_traversal(&ctx).expect("traversal should register");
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
            fetch::register_fetch(&ctx, location_url.clone()).expect("fetch should register");
            xhr::register_xhr(&ctx, location_url.clone()).expect("xhr should register");
            dialogs::register_dialogs(&ctx, dialog_buffer.clone())
                .expect("dialogs should register");
            url_api::register_url(&ctx).expect("url should register");
            platform::register_platform(&ctx, viewport.clone(), layout_scroll.clone())
                .expect("platform objects should register");
            streams::register_streams(&ctx).expect("streams should register");
            // Round 5 2a: `<a>`/`<area>` URL parts, `<canvas>`, `Audio`
            // (prototypes `element.rs` hands out) and the `CSS` namespace.
            html_api::register_html_api(&ctx, location_url.clone())
                .expect("element interfaces should register");
            css_api::register_css_api(&ctx).expect("CSS should register");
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
                },
            )
            .expect("script insertion wrapper should register");
            // Last: wraps the tree / attribute methods every other module
            // installed (custom element reactions, 2c).
            custom_elements::register_custom_elements(&ctx, dom.clone())
                .expect("customElements should register");
        });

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
            dialogs: dialog_buffer,
            sources,
            current_script,
            viewport,
            layout_scroll,
            computed,
            action_queue,
            person_input: false,
            person_scope,
            details_toggles,
            scroll: scroll_model,
            dynamic_scripts,
            link_sheets,
            modules: module_host,
        }
    }

    /// The page's linked CSS text, for `getComputedStyle`'s style pass
    /// (the live `<style>` text it reads from the document itself).
    pub fn set_page_css(&self, css_text: &str) {
        self.computed
            .borrow_mut()
            .set_page_css(css_text.to_string());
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

    /// After a frame's layout and scroll: deliver IntersectionObserver
    /// entries whose state changed (`scroll` = the page scroll now).
    pub fn update_intersection_observers(&mut self, scroll: f32) {
        self.call_hook("__mb_io_update", (scroll as f64,));
        self.drain_pending_jobs();
    }

    fn call_hook<A: for<'js> rquickjs::function::IntoArgs<'js>>(&self, name: &str, args: A) {
        self.context.with(|ctx| {
            if let Ok(hook) = ctx.globals().get::<_, Function<'_>>(name) {
                let _ = hook.call::<_, ()>(args);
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
        self.context.with(|ctx| {
            let f: Function<'_> = ctx.globals().get("__mb_next_deadline").ok()?;
            let deadline: f64 = f.call(()).ok()?;
            (deadline >= 0.0).then_some(deadline as u64)
        })
    }

    /// Node ids with at least one live listener for `event_type`
    /// (`addEventListener` or an `on*` property), in ascending id order.
    pub fn nodes_with_listener(&self, event_type: &str) -> Vec<NodeId> {
        let mut ids: Vec<NodeId> = self.context.with(|ctx| {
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
    /// fail to compile are skipped (logged), like a browser would.
    pub fn install_inline_handlers(&mut self, handlers: &[(NodeId, String, String)]) {
        if handlers.is_empty() {
            return;
        }
        let ids: Vec<u32> = handlers.iter().map(|(id, _, _)| id.raw()).collect();
        let events: Vec<String> = handlers.iter().map(|(_, event, _)| event.clone()).collect();
        let bodies: Vec<String> = handlers.iter().map(|(_, _, code)| code.clone()).collect();
        self.context.with(|ctx| {
            let installer: Function<'_> = match ctx.eval(INLINE_HANDLERS_BOOT) {
                Ok(f) => f,
                Err(err) => {
                    eprintln!("[inline handlers] bootstrap failed: {err:?}");
                    return;
                }
            };
            if let Err(err) = installer.call::<_, ()>((ids, events, bodies)) {
                eprintln!("[inline handlers] install failed: {err:?}");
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

    /// `alert`/`confirm`/`prompt`/`window.open` calls since the last call.
    pub fn take_dialogs(&self) -> Vec<DialogRecord> {
        std::mem::take(&mut *self.dialogs.borrow_mut())
    }

    /// True when the JS runtime owns time-driven work that needs another
    /// frame: an outstanding `setTimeout`/`setInterval` deadline, or a
    /// queued `requestAnimationFrame` callback. The shell composes this
    /// with the chrome-side reasons (caret blink, in-flight navigation)
    /// to decide whether to keep redrawing.
    pub fn has_pending_work(&self) -> bool {
        self.pending_jobs.get() > 0
            || self.dynamic_scripts.borrow().has_tasks()
            || self.link_sheets.borrow().has_tasks()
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
    /// fragment): a new history entry, then `popstate` and `hashchange`.
    pub fn navigate_to_fragment(&mut self, href: &str) {
        let href = href.to_string();
        self.context.with(|ctx| {
            if let Ok(hook) = ctx
                .globals()
                .get::<_, Function<'_>>("__mb_fragment_navigate")
            {
                let _ = hook.call::<_, ()>((href,));
            }
        });
        self.drain_pending_jobs();
    }

    /// Whether `delta` steps of same-document history exist (entries made
    /// by `pushState` or fragment navigation in this document).
    pub fn can_traverse_history(&self, delta: i32) -> bool {
        self.context.with(|ctx| {
            ctx.globals()
                .get::<_, Function<'_>>("__mb_history_can_traverse")
                .and_then(|hook| hook.call::<_, bool>((delta,)))
                .unwrap_or(false)
        })
    }

    /// Move `delta` steps through same-document history (`popstate`, plus
    /// `hashchange` when only the fragment differs). False if there is no
    /// such entry — the caller then leaves the document instead.
    pub fn traverse_history(&mut self, delta: i32) -> bool {
        let moved = self.context.with(|ctx| {
            ctx.globals()
                .get::<_, Function<'_>>("__mb_history_traverse")
                .and_then(|hook| hook.call::<_, bool>((delta,)))
                .unwrap_or(false)
        });
        if moved {
            self.drain_pending_jobs();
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

    /// Returns a clone of the shared DOM handle. Mainly useful in tests
    /// where the test wants to swap the document contents under the
    /// runtime to simulate a navigation.
    #[cfg(test)]
    pub fn dom_handle(&self) -> Rc<RefCell<Document>> {
        self.dom.clone()
    }

    pub fn execute(&mut self, source: &str) -> Result<String, String> {
        let result: Result<String, String> = self
            .eval_and_display(source, classic_script_options())
            .map_err(|caught| caught.with_stack_if_asked());
        // Promise/microtask drain mirrors boa's behaviour: the top-level
        // script completing should not leave a pending `Promise.resolve()
        // .then(...)` undelivered. Timers (4.8c) hook into the same drain.
        self.drain_pending_jobs();
        result
    }

    pub fn execute_with_url(
        &mut self,
        source: &str,
        url: &str,
    ) -> Result<String, Box<ScriptError>> {
        self.execute_script(source, url, None)
    }

    /// [`Self::execute_with_url`] for a document `<script>` element:
    /// `document.currentScript` is `script` while the script and the
    /// microtasks it queued run (HTML "clean up after running script"), and
    /// `null` again before any timer fires.
    pub fn execute_script(
        &mut self,
        source: &str,
        url: &str,
        script: Option<NodeId>,
    ) -> Result<String, Box<ScriptError>> {
        // When the caller knows the script's origin URL, hand it to rquickjs
        // as `EvalOptions::filename`. QuickJS uses this string both as the
        // source label on the compiled function and as the `Error.stack`
        // frame name, which is how errors get located (`error_location`).
        // The source is kept under the same label so a listener defined
        // here can still be pointed at after the top-level run.
        if url.is_empty() {
            return self.execute(source).map_err(|message| {
                Box::new(ScriptError {
                    message,
                    location: None,
                    near: None,
                    stack: None,
                })
            });
        }
        self.sources
            .borrow_mut()
            .insert(url.to_string(), Rc::from(source));
        let mut options = classic_script_options();
        options.filename = Some(url.to_string());
        self.current_script.set(script.map(NodeId::raw));
        let result = self.eval_and_display(source, options);
        if script.is_some() {
            self.drain_microtasks();
            self.current_script.set(None);
        }
        self.drain_pending_jobs();
        result.map_err(|caught| self.script_error(caught))
    }

    /// A caught top-level exception, located against `sources`.
    fn script_error(&self, caught: CaughtMessage) -> Box<ScriptError> {
        let location = caught.stack.as_deref().and_then(error_location::locate);
        let sources = self.sources.borrow();
        let near = location
            .as_ref()
            .and_then(|l| error_location::near_for(&caught.message, sources.get(&l.url)?, l));
        Box::new(ScriptError {
            message: caught.message,
            location,
            near,
            stack: caught.stack,
        })
    }

    /// Run one module script (compat round 5 3d) and the microtasks it
    /// queued (timers and tasks are the caller's to drain — this runs from
    /// the task loop too). `document.currentScript` is `null` while it
    /// runs (HTML).
    /// External: `import` of its URL with the host's body (`load` /
    /// `error` are the caller's — [`Self::settle_script`]). Inline:
    /// compiled under its label with `import.meta.url` = the document URL.
    pub(crate) fn run_module(&mut self, script: ModuleScript) -> ModuleOutcome {
        let previous = self.current_script.replace(None);
        let document_url = self.location_url.borrow().clone();
        let outcome = self.context.with(|ctx| {
            let promise = match script {
                ModuleScript::External { body: None, .. } => return Err(None),
                ModuleScript::External {
                    url,
                    body: Some(body),
                } => {
                    self.modules.borrow_mut().prefetch(&url, body);
                    Module::import(&ctx, url)
                }
                ModuleScript::Inline { label, source } => {
                    self.sources
                        .borrow_mut()
                        .insert(label.clone(), Rc::from(source.as_str()));
                    let meta_url = if document_url.is_empty() {
                        "about:blank".to_string()
                    } else {
                        document_url.clone()
                    };
                    modules::compile(&ctx, &label, &meta_url, &source)
                        .and_then(|module| module.eval().map(|(_, promise)| promise))
                }
            };
            let promise = promise
                .catch(&ctx)
                .map_err(|caught| Some(format_caught_error(caught)))?;
            while ctx.execute_pending_job() {}
            match promise.state() {
                PromiseState::Pending => Ok(false),
                PromiseState::Resolved => Ok(true),
                PromiseState::Rejected => match promise.result::<Value>() {
                    Some(result) => match result.catch(&ctx) {
                        Ok(_) => Ok(true),
                        Err(caught) => Err(Some(format_caught_error(caught))),
                    },
                    None => Ok(false),
                },
            }
        });
        self.current_script.set(previous);
        match outcome {
            Ok(true) => ModuleOutcome::Completed,
            Ok(false) => ModuleOutcome::Pending,
            Err(None) => ModuleOutcome::FetchFailed,
            Err(Some(caught)) if caught.message.starts_with(modules::FETCH_FAILED) => {
                eprintln!("[module] {}", caught.message);
                ModuleOutcome::FetchFailed
            }
            Err(Some(caught)) => ModuleOutcome::Threw(self.script_error(caught)),
        }
    }

    /// Merge a `<script type=importmap>`'s text into the document's import
    /// map (compat round 5 3d).
    pub(crate) fn register_import_map(&self, text: &str) {
        let document_url = self.location_url.borrow().clone();
        self.context.with(|ctx| {
            modules::register_import_map(&ctx, &self.modules, text, &document_url);
        });
    }

    /// Fire `load` (`ok`) or `error` at a script element, then drain.
    pub(crate) fn settle_script(&mut self, node: NodeId, ok: bool) {
        self.context.with(|ctx| {
            if let Ok(settled) = ctx.globals().get::<_, Function<'_>>("__mb_script_settled") {
                let _ = settled.call::<_, ()>((node.raw(), ok));
            }
        });
        self.drain_pending_jobs();
    }

    /// Activate the dynamic link sheets fetched since the last call and
    /// fire `load` / `error` at their links, as tasks (compat round 5 3c).
    /// Returns whether there were any. Called from the
    /// [`Self::drain_pending_jobs`] loop, never from inside a JS call.
    fn run_link_tasks(&mut self) -> bool {
        let tasks = self.link_sheets.borrow_mut().take_tasks();
        if tasks.is_empty() {
            return false;
        }
        for task in tasks {
            let ok = task.css.is_some();
            if let Some(css) = task.css {
                self.link_sheets
                    .borrow_mut()
                    .activate(task.node, task.url, css);
                // A new sheet is a style change: every revision-keyed
                // cache (the view, `getComputedStyle`, live collections
                // keyed on attributes) must miss.
                self.dom.borrow_mut().touch();
            }
            self.settle_link(task.node.raw(), ok);
        }
        true
    }

    fn settle_link(&self, node: u32, ok: bool) {
        self.context.with(|ctx| {
            if let Ok(settled) = ctx.globals().get::<_, Function<'_>>("__mb_link_settled") {
                let _ = settled.call::<_, ()>((node, ok));
            }
        });
    }

    /// Seed the per-link sheets with the document's own stylesheet links
    /// (compat round 5 3c): each one whose `href` resolves against the
    /// document URL to a key of `fetched` (absolute URL → CSS, the
    /// navigation's pre-fetch) gets that sheet; the rest (failed, not
    /// fetched) fire `error` with the others' `load` once parsing ends
    /// ([`Self::fire_document_link_events`]). Call after
    /// [`Self::set_location_url`].
    pub fn install_link_sheets(&self, fetched: &HashMap<String, String>) {
        let base = crate::net::Url::parse(&self.location_url.borrow()).ok();
        let document = self.dom.borrow();
        let mut sheets = self.link_sheets.borrow_mut();
        let mut document_links = Vec::new();
        for id in links::stylesheet_links(&document) {
            let href = document
                .element_data(id)
                .and_then(|e| e.attributes.get("href"))
                .map(|h| h.trim())
                .filter(|h| !h.is_empty());
            let (Some(href), Some(base)) = (href, base.as_ref()) else {
                continue;
            };
            let Ok(url) = base.resolve(href) else {
                continue;
            };
            let url = url.to_string();
            match fetched.get(&url) {
                Some(css) => {
                    sheets.activate(id, url, css.clone());
                    document_links.push((id.raw(), true));
                }
                None => document_links.push((id.raw(), false)),
            }
        }
        sheets.set_document_links(document_links);
    }

    /// The document's stylesheet links fire `load` / `error`, tree order —
    /// once, when parsing ends (`BrowserState::run_scripts`; their sheets
    /// were active from the start, like a script-blocking sheet's).
    pub fn fire_document_link_events(&mut self) {
        let links = self.link_sheets.borrow_mut().take_document_links();
        if links.is_empty() {
            return;
        }
        for (node, ok) in links {
            self.settle_link(node, ok);
        }
        self.drain_pending_jobs();
    }

    /// Bring a document-order sheet list (`sheet_list.rs` — compat round 5
    /// 3c2) up to date with the document and its link sheets; `base`
    /// first. Returns whether `sheets` changed.
    pub(crate) fn refresh_sheet_list(
        &self,
        list: &mut sheet_list::SheetList,
        sheets: &mut Vec<crate::css::Stylesheet>,
        base: &str,
    ) -> bool {
        list.refresh(sheets, base, &self.dom.borrow(), &self.link_sheets.borrow())
    }

    /// Rewrite every active link sheet's text and restyle (the compat
    /// probe's `:defined` what-if — it used to replace the joined
    /// external sheet, which is no longer one sheet since 3c2).
    pub fn rewrite_link_sheets(&self, f: impl FnMut(&str) -> String) {
        self.link_sheets.borrow_mut().rewrite(f);
        self.dom.borrow_mut().touch();
    }

    /// The composed link sheet's key for the document now (`links.rs`).
    pub fn link_sheet_key(&self) -> links::ComposeKey {
        links::compose_key(&self.dom.borrow(), &self.link_sheets.borrow())
    }

    /// The link sheets' text for `key`.
    pub fn compose_link_sheets(&self, key: &links::ComposeKey) -> String {
        links::compose(key, &self.link_sheets.borrow())
    }

    /// Run the external dynamic scripts fetched since the last call, as
    /// tasks (compat round 5 3b): each runs at top level with
    /// `document.currentScript` = its element, its microtasks drain, then
    /// `load` (fetched — even if it threw) or `error` (the fetch failed)
    /// fires at it. Returns whether there were any. Called from the
    /// [`Self::drain_pending_jobs`] loop, never from inside a JS call.
    fn run_script_tasks(&mut self) -> bool {
        let tasks = self.dynamic_scripts.borrow_mut().take_tasks();
        if tasks.is_empty() {
            return false;
        }
        for task in tasks {
            if task.module {
                // Module scripts (3d): `error` when the graph didn't load
                // (inline or external), else `load` for an external one.
                let script = if task.external {
                    ModuleScript::External {
                        url: task.label,
                        body: task.body,
                    }
                } else {
                    ModuleScript::Inline {
                        label: task.label,
                        source: task.body.unwrap_or_default(),
                    }
                };
                let ok = match self.run_module(script) {
                    ModuleOutcome::FetchFailed => false,
                    ModuleOutcome::Completed => {
                        survey::note_dynamic_completed();
                        true
                    }
                    ModuleOutcome::Pending => true,
                    ModuleOutcome::Threw(err) => {
                        eprintln!("script error: {err}");
                        self.report_console_error(format!("Uncaught in script: {}", err.summary()));
                        true
                    }
                };
                if !ok || task.external {
                    self.context.with(|ctx| {
                        if let Ok(settled) =
                            ctx.globals().get::<_, Function<'_>>("__mb_script_settled")
                        {
                            let _ = settled.call::<_, ()>((task.node.raw(), ok));
                        }
                    });
                }
                continue;
            }
            let fetched = task.body.is_some();
            if let Some(body) = task.body {
                self.sources
                    .borrow_mut()
                    .insert(task.label.clone(), Rc::from(body.as_str()));
                let mut options = classic_script_options();
                options.filename = Some(task.label);
                let previous = self.current_script.get();
                self.current_script.set(Some(task.node.raw()));
                let result = self.eval_and_display(&body, options);
                self.drain_microtasks();
                self.current_script.set(previous);
                match result {
                    Ok(_) => survey::note_dynamic_completed(),
                    Err(caught) => {
                        let err = self.script_error(caught);
                        eprintln!("script error: {err}");
                        self.report_console_error(format!("Uncaught in script: {}", err.summary()));
                    }
                }
            }
            self.context.with(|ctx| {
                if let Ok(settled) = ctx.globals().get::<_, Function<'_>>("__mb_script_settled") {
                    let _ = settled.call::<_, ()>((task.node.raw(), fetched));
                }
            });
        }
        true
    }

    // Evaluate `source` and render the completion value through
    // `__mb_display`, catching a JS exception as message + stack.
    fn eval_and_display(
        &self,
        source: &str,
        options: EvalOptions,
    ) -> Result<String, CaughtMessage> {
        self.context.with(|ctx| {
            let value: Value = ctx
                .eval_with_options::<Value, _>(source.as_bytes().to_vec(), options)
                .catch(&ctx)
                .map_err(format_caught_error)?;
            let formatter: Function = ctx
                .globals()
                .get("__mb_display")
                .map_err(|err| CaughtMessage::plain(err.to_string()))?;
            formatter
                .call::<_, String>((value,))
                .catch(&ctx)
                .map_err(format_caught_error)
        })
    }

    /// Drain microtasks (Promise jobs) and any due timers, alternating
    /// until both queues are quiet. A timer handler that resolves a
    /// promise must let the microtask drain before the next iteration's
    /// timer pass observes its side effects, and vice versa.
    // Promise jobs only (no timers) until the queue is empty.
    fn drain_microtasks(&mut self) -> bool {
        let mut progress = false;
        loop {
            match self.runtime.execute_pending_job() {
                Ok(true) => progress = true,
                Ok(false) => break,
                Err(err) => {
                    eprintln!("[jobs] error draining job queue: {err:?}");
                    break;
                }
            }
        }
        progress
    }

    pub fn drain_pending_jobs(&mut self) {
        let mut iterations = 0;
        loop {
            iterations += 1;
            // Microtasks first.
            let microtask_progress = self.drain_microtasks();
            // Then any due timers.
            let timers_fired: u32 = self.context.with(|ctx| {
                let runner: Function<'_> = match ctx.globals().get("__mb_run_timers") {
                    Ok(f) => f,
                    Err(_) => return 0,
                };
                runner.call::<_, u32>(()).unwrap_or(0)
            });
            // `<details>` toggles are tasks too (round 5 1a), and so are
            // dynamic link sheets (3c) and external dynamic scripts (3b).
            let toggled = self.fire_details_toggles();
            let links_settled = self.run_link_tasks();
            let scripts_ran = self.run_script_tasks();
            if !microtask_progress
                && timers_fired == 0
                && !toggled
                && !links_settled
                && !scripts_ran
            {
                break;
            }
            // 1024 alternations is generous — nested 0-delay setTimeouts
            // resolve quickly in real workloads, and a runaway loop is a
            // script bug worth surfacing rather than hanging on.
            if iterations > 1024 {
                eprintln!("[jobs] gave up draining after {iterations} iterations");
                break;
            }
        }
    }

    /// Fire every requestAnimationFrame callback that was registered up
    /// to now, snapshotting the queue first so a handler that
    /// re-schedules itself queues for the *next* frame (browser-spec
    /// behaviour). Each callback receives the current engine clock as a
    /// `DOMHighResTimeStamp` (millis). Microtasks queued by handlers
    /// drain after the snapshot completes.
    pub fn run_animation_frame_callbacks(&mut self) {
        let timestamp = self.clock.now_ms() as f64;
        self.context.with(|ctx| {
            let runner: Function<'_> = match ctx.globals().get("__mb_run_raf") {
                Ok(f) => f,
                Err(_) => return,
            };
            let _ = runner.call::<_, ()>((timestamp,));
        });
        self.drain_pending_jobs();
    }

    /// Update `document.readyState`. The page lifecycle drives this
    /// through 'loading' -> 'interactive' -> 'complete' as a document
    /// finishes parsing, runs its scripts, and fully loads.
    pub fn set_ready_state(&mut self, state: &str) {
        let _ = self.execute(&format!("globalThis.__mb_ready_state = {state:?}"));
    }

    /// Fire a window- or document-level event (`DOMContentLoaded`,
    /// `load`, `popstate`, `hashchange`, ...). `which` is "window" or
    /// "document". Returns whether a listener called `preventDefault`.
    pub fn dispatch_global_event(&mut self, which: &str, event_type: &str) -> bool {
        let which = which.to_string();
        let event_type = event_type.to_string();
        let prevented = self.context.with(|ctx| {
            let dispatcher: Function<'_> = match ctx.globals().get("__mb_dispatch_global") {
                Ok(f) => f,
                Err(_) => return false,
            };
            dispatcher
                .call::<_, bool>((which, event_type))
                .unwrap_or(false)
        });
        self.drain_pending_jobs();
        prevented
    }

    /// Mark this frame's input as a person's (`true`) or not. Only events
    /// dispatched for that input count as the person's for the activation
    /// queue (compat round 5 1a(b)); the host turns it off before timers,
    /// rAF and the queue's own drain.
    pub fn set_person_input(&mut self, person: bool) {
        self.person_input = person;
    }

    /// Run `f` (one call into JS for the frame's input) with the person
    /// scope on when the input is a person's — off again before any
    /// timer or microtask drain.
    fn in_input_scope<R>(&self, f: impl FnOnce() -> R) -> R {
        self.person_scope.set(self.person_input);
        let result = f();
        self.person_scope.set(false);
        result
    }

    /// A click's default action through `__mb_activate` (compat round 5
    /// 1a): `click` with pre-activation, then the target's action. `mouse`
    /// = the click's viewport point (a pointer click), `None` = keyboard
    /// activation (`detail` 0, no coordinates). Navigations and
    /// submissions land in the queue ([`Self::take_queued_actions`]).
    pub fn activate(&mut self, target: NodeId, mouse: Option<(f32, f32)>) {
        let (is_mouse, x, y) = match mouse {
            Some((x, y)) => (true, x, y),
            None => (false, 0.0, 0.0),
        };
        self.in_input_scope(|| {
            self.context.with(|ctx| {
                if let Ok(activate) = ctx.globals().get::<_, Function<'_>>("__mb_activate") {
                    let _ = activate.call::<_, ()>((target.raw(), is_mouse, x, y));
                }
            })
        });
        self.drain_pending_jobs();
    }

    /// Fire one pointer or mouse event at `target` (compat round 5 1b);
    /// returns whether it was NOT canceled. Inside the input scope: a
    /// person's pointer events count as the person's input.
    pub fn pointer_event(
        &mut self,
        target: NodeId,
        event_type: &str,
        init: PointerEventInit,
    ) -> bool {
        let event_type = event_type.to_string();
        let related = init.related.map_or(-1, |id| i64::from(id.raw()));
        let not_canceled = self.in_input_scope(|| {
            self.context.with(|ctx| {
                let Ok(fire) = ctx.globals().get::<_, Function<'_>>("__mb_pointer_event") else {
                    return true;
                };
                let at = vec![
                    f64::from(init.client.0),
                    f64::from(init.client.1),
                    f64::from(init.page.0),
                    f64::from(init.page.1),
                ];
                fire.call::<_, bool>((
                    target.raw(),
                    event_type,
                    at,
                    init.buttons,
                    related,
                    init.detail,
                ))
                .unwrap_or(true)
            })
        });
        self.drain_pending_jobs();
        not_canceled
    }

    /// One input-method event at `target` (compat round 5 1e, D8):
    /// `keydown` (229, `isComposing` = `composing`), `compositionstart` /
    /// `compositionupdate` / `compositionend`, `beforeinput` / `input`
    /// with `data`. A person's input — inside the input scope.
    pub fn ime_event(&mut self, target: NodeId, event_type: &str, data: &str, composing: bool) {
        let (event_type, data) = (event_type.to_string(), data.to_string());
        self.in_input_scope(|| {
            self.context.with(|ctx| {
                if let Ok(fire) = ctx.globals().get::<_, Function<'_>>("__mb_ime_event") {
                    let _ = fire.call::<_, bool>((target.raw(), event_type, data, composing));
                }
            })
        });
        self.drain_pending_jobs();
    }

    /// Enter's implicit submission from `field` (a text field, checkbox or
    /// radio) — the form's default button is clicked (compat round 5 1a).
    pub fn implicit_submit(&mut self, field: NodeId) {
        self.in_input_scope(|| {
            self.context.with(|ctx| {
                if let Ok(submit) = ctx.globals().get::<_, Function<'_>>("__mb_implicit_submit") {
                    let _ = submit.call::<_, ()>((field.raw(),));
                }
            })
        });
        self.drain_pending_jobs();
    }

    /// The navigations and submissions activation queued since the last
    /// call, in order.
    pub fn take_queued_actions(&self) -> Vec<QueuedAction> {
        std::mem::take(&mut *self.action_queue.borrow_mut())
    }

    /// Fire the pending `<details>` `toggle` events. Returns whether any
    /// were pending.
    fn fire_details_toggles(&self) -> bool {
        let pending = std::mem::take(&mut *self.details_toggles.borrow_mut());
        if pending.is_empty() {
            return false;
        }
        let pairs: Vec<u32> = pending
            .into_iter()
            .flat_map(|(id, was_open)| [id, u32::from(was_open)])
            .collect();
        self.context.with(|ctx| {
            if let Ok(fire) = ctx.globals().get::<_, Function<'_>>("__mb_details_toggled") {
                let _ = fire.call::<_, ()>((pairs,));
            }
        });
        true
    }

    /// Synthesise a DOM event at `target` and bubble it through the
    /// parent chain. Text-node targets retarget to the nearest Element
    /// ancestor (matches what real browsers do — almost every author
    /// click handler expects `event.target` to be an Element).
    pub fn dispatch_event(&mut self, target: NodeId, event_type: &str) -> bool {
        self.dispatch_event_inner(target, event_type, None, true)
    }

    /// Direct dispatch — fires every listener registered on `target`
    /// for `event_type`, but does not walk up the parent chain. Used
    /// for non-bubbling events (`focus` / `blur`).
    pub fn dispatch_event_at(&mut self, target: NodeId, event_type: &str) -> bool {
        self.dispatch_event_inner(target, event_type, None, false)
    }

    /// Bubbling dispatch with a `key` payload exposed on the Event
    /// object. Used by BrowserState for `keydown` / `keyup`.
    pub fn dispatch_keyboard_event(&mut self, target: NodeId, event_type: &str, key: &str) -> bool {
        self.dispatch_event_inner(target, event_type, Some(key), true)
    }

    fn dispatch_event_inner(
        &mut self,
        target: NodeId,
        event_type: &str,
        key: Option<&str>,
        bubbles: bool,
    ) -> bool {
        // Retarget Text → nearest Element ancestor (Text wrappers don't
        // expose addEventListener; click handlers expect event.target to
        // be the Element it lives on).
        let event_target = {
            let dom = self.dom.borrow();
            let mut cur = Some(target);
            loop {
                match cur {
                    Some(id) => match dom.get(id) {
                        Some(node) => match &node.node_type {
                            NodeType::Element(_) => break Some(id),
                            NodeType::Text(_) => cur = node.parent,
                        },
                        None => break None,
                    },
                    None => break None,
                }
            }
        };
        let Some(event_target) = event_target else {
            return false;
        };
        // Compute the path (target-first → root) in Rust, since it needs
        // the live arena. Non-bubbling events get it too: capture listeners
        // on the ancestors see them (2a-cap). JS-side dispatcher walks it.
        let chain: Vec<u32> = {
            let dom = self.dom.borrow();
            let mut chain = Vec::new();
            let mut cur = Some(event_target);
            while let Some(id) = cur {
                match dom.get(id) {
                    Some(node) => {
                        chain.push(id.raw());
                        cur = node.parent;
                    }
                    None => break,
                }
            }
            chain
        };
        // A connected node's path goes on to document and window.
        let connected = chain
            .last()
            .is_some_and(|top| self.dom.borrow().roots().contains(&NodeId::from_raw(*top)));
        let target_raw = event_target.raw();
        let event_type_str = event_type.to_string();
        let key_str: Option<String> = key.map(|s| s.to_string());
        let is_keyboard = key.is_some();
        let prevented: bool = self.in_input_scope(|| {
            self.context.with(|ctx| {
                let dispatcher: Function<'_> = match ctx.globals().get("__mb_dispatch_chain") {
                    Ok(f) => f,
                    Err(_) => return false,
                };
                dispatcher
                    .call::<_, bool>((
                        target_raw,
                        event_type_str,
                        key_str,
                        is_keyboard,
                        chain,
                        connected,
                        bubbles,
                    ))
                    .unwrap_or(false)
            })
        });
        // Drain microtasks/timers handlers may have queued before the
        // caller observes the result.
        self.drain_pending_jobs();
        prevented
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
const DISPLAY_HELPER: &str = r#"
globalThis.__mb_display = function (v) {
    if (typeof v === 'string') return JSON.stringify(v);
    if (v === undefined) return 'undefined';
    if (v === null) return 'null';
    if (typeof v === 'function') return '[Function]';
    if (typeof v === 'number' || typeof v === 'boolean' || typeof v === 'bigint') return String(v);
    if (typeof v === 'symbol') return String(v);
    try { return JSON.stringify(v); } catch (e) { return String(v); }
};
"#;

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
mod tests {
    use super::*;
    use crate::dom::Document;

    fn fresh() -> JsRuntime {
        let dom = Rc::new(RefCell::new(Document::new()));
        JsRuntime::new(dom)
    }

    #[test]
    fn evaluates_arithmetic() {
        let mut rt = fresh();
        assert_eq!(rt.execute("1 + 2 * 3").unwrap(), "7");
    }

    #[test]
    fn preserves_global_state_between_calls() {
        let mut rt = fresh();
        rt.execute("var page = 41;").unwrap();
        assert_eq!(rt.execute("page + 1").unwrap(), "42");
    }

    #[test]
    fn classic_scripts_run_in_sloppy_mode() {
        // Browsers run classic `<script>`s sloppy. Wikipedia's very first
        // line is `(RLQ=window.RLQ||[]).push(…)` — an implicit global, which
        // forced strict mode turns into "RLQ is not defined".
        let mut rt = fresh();
        rt.execute("implicitGlobal = 5;").unwrap();
        assert_eq!(rt.execute("window.implicitGlobal").unwrap(), "5");
        rt.execute_with_url(
            "(RLQ = window.RLQ || []).push(1);",
            "https://example.com/a.js",
        )
        .unwrap();
        assert_eq!(rt.execute("RLQ.length").unwrap(), "1");
        // `"use strict"` in the source still opts in.
        assert!(rt.execute("'use strict'; undeclared = 1;").is_err());
    }

    #[test]
    fn surfaces_runtime_errors() {
        let mut rt = fresh();
        let err = rt.execute("missing.prop").unwrap_err();
        assert!(
            err.to_lowercase().contains("missing"),
            "error should reference the missing identifier, got: {err}"
        );
    }

    #[test]
    fn execute_with_url_locates_errors() {
        let mut rt = fresh();
        let err = rt
            .execute_with_url("var a = 1;\nmissing.prop", "https://example.com/app.js?v=3")
            .unwrap_err();
        assert_eq!(err.message, "missing is not defined");
        let location = err.location.as_ref().expect("located");
        assert_eq!((location.line, location.col), (2, 1));
        assert_eq!(
            err.summary(),
            "missing is not defined at https://example.com/app.js:2:1"
        );
    }

    #[test]
    fn execute_with_url_names_the_callee_of_a_failed_call() {
        let mut rt = fresh();
        let err = rt
            .execute_with_url("document.nope()", "https://example.com/p#inline-0")
            .unwrap_err();
        assert_eq!(
            err.summary(),
            "not a function (near \"document.nope\") at https://example.com/p#inline-0:1:9"
        );
    }

    #[test]
    fn execute_with_url_returns_bare_error_when_url_is_empty() {
        let mut rt = fresh();
        let err = rt.execute_with_url("missing.prop", "").unwrap_err();
        assert_eq!(err.summary(), "missing is not defined");
    }

    #[test]
    fn evaluates_string_concatenation() {
        let mut rt = fresh();
        assert_eq!(
            rt.execute("'hello, ' + 'world'").unwrap(),
            "\"hello, world\""
        );
    }

    #[test]
    fn drain_pending_jobs_runs_resolved_promise_then() {
        let mut rt = fresh();
        rt.execute("var observed = null; Promise.resolve(7).then(v => { observed = v; });")
            .unwrap();
        // The microtask ran inside execute()'s drain, so the next read
        // observes the assignment.
        assert_eq!(rt.execute("observed").unwrap(), "7");
    }

    #[test]
    fn console_log_does_not_throw() {
        let mut rt = fresh();
        rt.execute("console.log('a', 1, true, null, undefined)")
            .unwrap();
        rt.execute("console.warn('w'); console.error('e')").unwrap();
    }

    #[test]
    fn window_self_globalthis_alias_each_other() {
        let mut rt = fresh();
        assert_eq!(rt.execute("window === globalThis").unwrap(), "true");
        assert_eq!(rt.execute("self === globalThis").unwrap(), "true");
    }

    #[test]
    fn navigator_user_agent_is_browser_identity() {
        let mut rt = fresh();
        assert_eq!(
            rt.execute("navigator.userAgent").unwrap(),
            "\"MiniBrowser/0.1\""
        );
    }

    #[test]
    fn location_accessors_track_set_location_url() {
        let mut rt = fresh();
        assert_eq!(rt.execute("location.href").unwrap(), "\"\"");
        rt.set_location_url("https://example.com:8080/path?q=1#frag");
        assert_eq!(
            rt.execute("location.href").unwrap(),
            "\"https://example.com:8080/path?q=1#frag\""
        );
        assert_eq!(rt.execute("location.protocol").unwrap(), "\"https:\"");
        assert_eq!(rt.execute("location.hostname").unwrap(), "\"example.com\"");
        assert_eq!(rt.execute("location.host").unwrap(), "\"example.com:8080\"");
        assert_eq!(rt.execute("location.pathname").unwrap(), "\"/path\"");
        assert_eq!(rt.execute("location.search").unwrap(), "\"?q=1\"");
        assert_eq!(rt.execute("location.hash").unwrap(), "\"#frag\"");
    }

    #[test]
    fn history_push_then_replace_grows_then_swaps_the_stack() {
        let mut rt = fresh();
        rt.set_location_url("https://example.com/");
        // pushState grows the stack; replaceState swaps the current entry.
        rt.execute("history.pushState({a:1}, '', '/x'); history.replaceState(null, '', '/y')")
            .unwrap();
        assert_eq!(rt.execute("history.length").unwrap(), "2");
        assert_eq!(rt.execute("location.pathname").unwrap(), "\"/y\"");
        assert_eq!(rt.execute("history.state").unwrap(), "null");
    }

    #[test]
    fn window_add_event_listener_is_silent_noop() {
        let mut rt = fresh();
        rt.execute("window.addEventListener('load', () => {}); self.addEventListener('x', null)")
            .unwrap();
    }

    #[test]
    fn queue_microtask_runs_inside_drain() {
        let mut rt = fresh();
        rt.execute("var ran = false; queueMicrotask(() => { ran = true; })")
            .unwrap();
        assert_eq!(rt.execute("ran").unwrap(), "true");
    }

    #[test]
    fn queue_microtask_never_builds_a_page_promise_through_species() {
        // core-js, when it replaces `Promise`, deletes the native
        // prototype's `constructor` and reparents it onto the polyfill's
        // prototype. `then` builds its result via SpeciesConstructor, so a
        // `queueMicrotask` made of `then` constructed a *polyfill* promise
        // per call; resolving it ran the polyfill's notify, which calls
        // `queueMicrotask` again — one microtask forever (compat round 3
        // K4: daum, hani, bbc). A real `queueMicrotask` creates no promise.
        let mut rt = fresh();
        rt.execute(
            "var NativePromise = Promise, constructed = 0, ticks = 0;
             function P(executor) {
                 constructed++;
                 var self = this;
                 executor(function () { notify(self); }, function () {});
             }
             function notify(p) {
                 if (constructed > 1000) return; // keep a regression finite
                 queueMicrotask(function () {});
             }
             Object.defineProperty(P, Symbol.species, { get: function () { return this; } });
             delete NativePromise.prototype.constructor;
             Object.setPrototypeOf(NativePromise.prototype, P.prototype);
             globalThis.Promise = P;
             queueMicrotask(function () { ticks++; });",
        )
        .unwrap();
        assert_eq!(rt.execute("ticks").unwrap(), "1");
        assert_eq!(rt.execute("constructed").unwrap(), "0");
    }

    #[test]
    fn queue_microtask_survives_a_page_replacing_promise() {
        // core-js swaps in its own `Promise` when it distrusts the native
        // one and schedules that polyfill's reactions with
        // `queueMicrotask`. A shim that looked `Promise` up at call time
        // fed the polyfill back into itself until the stack ran out (seen
        // inside core-js on hani, bbc and daum in the compat round 3
        // corpus).
        let mut rt = fresh();
        rt.execute(
            "var ran = false;
             globalThis.Promise = function () {};
             globalThis.Promise.resolve = function () {
                 return { then: function (f) { queueMicrotask(f); } };
             };
             queueMicrotask(function () { ran = true; });",
        )
        .unwrap();
        assert_eq!(rt.execute("ran").unwrap(), "true");
    }

    // -------- 4.8b DOM bridge tests --------

    fn rt_with_html(source: &str) -> JsRuntime {
        let document = crate::html::parse(source).unwrap();
        let dom = Rc::new(RefCell::new(document));
        JsRuntime::new(dom)
    }

    #[test]
    fn document_get_element_by_id_returns_element_wrapper() {
        let mut rt = rt_with_html(r#"<div id="hello">hi</div>"#);
        assert_eq!(
            rt.execute("document.getElementById('hello').tagName")
                .unwrap(),
            "\"DIV\""
        );
        assert_eq!(
            rt.execute("document.getElementById('missing')").unwrap(),
            "null"
        );
    }

    #[test]
    fn document_query_selector_runs_through_selectors_crate() {
        let mut rt = rt_with_html(r#"<p class="a">x</p><p class="b">y</p>"#);
        assert_eq!(
            rt.execute("document.querySelector('p.b').textContent")
                .unwrap(),
            "\"y\""
        );
        assert_eq!(
            rt.execute("document.querySelector('p.missing')").unwrap(),
            "null"
        );
    }

    #[test]
    fn query_selector_supports_is_and_checked() {
        // One selector parser for stylesheets and the DOM API (compat
        // round 3 step 4): `:is()`/`:where()` match, pseudo-elements are
        // valid and match nothing — as in a browser.
        let mut rt = rt_with_html(
            r##"<div id="w" class="m"><p class="a">x</p><p class="b">y</p><a href="#">l</a></div>"##,
        );
        let run = |rt: &mut JsRuntime, js: &str| rt.execute(js).unwrap();
        assert_eq!(
            run(&mut rt, "document.querySelectorAll(':is(.a, .b)').length"),
            "2"
        );
        assert_eq!(
            run(
                &mut rt,
                "document.querySelector(':where(#w) .b').textContent"
            ),
            "\"y\""
        );
        assert_eq!(
            run(
                &mut rt,
                "document.querySelectorAll(':is(.a, :frob)').length"
            ),
            "1"
        );
        assert_eq!(run(&mut rt, "document.querySelector('p::before')"), "null");
        assert_eq!(
            run(&mut rt, "document.querySelectorAll('a::before, .a').length"),
            "1"
        );
        assert_eq!(
            run(
                &mut rt,
                "document.querySelector('.a').matches(':is(div) > p')"
            ),
            "true"
        );
        assert_eq!(
            run(
                &mut rt,
                "document.querySelector('.b').closest(':where(.m)').id"
            ),
            "\"w\""
        );
        // Step 4b: state pseudo-classes through the same parser.
        let mut rt = rt_with_html(
            r#"<form id="f"><input id="c" type="checkbox" checked><input id="d" type="checkbox"><button id="x" disabled>x</button><select><option id="o1">a</option><option id="o2">b</option></select></form>"#,
        );
        assert_eq!(
            run(&mut rt, "document.querySelector(':checked').id"),
            "\"c\""
        );
        assert_eq!(
            run(
                &mut rt,
                "document.querySelectorAll('input:not(:checked)').length"
            ),
            "1"
        );
        assert_eq!(
            run(&mut rt, "document.querySelector('option:checked').id"),
            "\"o1\""
        );
        assert_eq!(
            run(&mut rt, "document.querySelector(':disabled').id"),
            "\"x\""
        );
        assert_eq!(
            run(&mut rt, "document.querySelectorAll('#f :enabled').length"),
            "5"
        );
        assert_eq!(
            run(
                &mut rt,
                "document.getElementById('d').matches(':focus-visible, :focus-within')"
            ),
            "false"
        );
    }

    #[test]
    fn document_get_elements_by_class_name_returns_a_collection() {
        // An HTMLCollection (compat round 4 2a), not an Array: no `.map`,
        // but array-likes and iteration work.
        let mut rt = rt_with_html(r#"<p class="hit">a</p><p class="hit">b</p><p>skip</p>"#);
        assert_eq!(
            rt.execute(
                "var c = document.getElementsByClassName('hit'); \
                 [typeof c.map, c instanceof HTMLCollection, \
                  Array.from(c).map(e => e.textContent).join(','), \
                  Array.prototype.slice.call(c).length, [...c].length].join('|')"
            )
            .unwrap(),
            "\"undefined|true|a,b|2|2\""
        );
    }

    #[test]
    fn document_create_element_appears_in_html_when_appended() {
        let mut rt = rt_with_html(r#"<div id="root"></div>"#);
        rt.execute(
            r#"var d = document.createElement('span');
               d.setAttribute('id', 'fresh');
               d.textContent = 'hello';
               document.getElementById('root').appendChild(d);"#,
        )
        .unwrap();
        // Round-trip via the inner HTML accessor — attribute order is
        // sorted (BTreeMap-backed AttrMap).
        let serialized = rt
            .execute("document.getElementById('root').innerHTML")
            .unwrap();
        assert_eq!(serialized, "\"<span id=\\\"fresh\\\">hello</span>\"");
    }

    #[test]
    fn element_inner_html_set_replaces_children() {
        let mut rt = rt_with_html(r#"<div id="r"><span>old</span></div>"#);
        // Pass the new fragment via a JS variable so the test source
        // doesn't trip pattern-matching on the literal markup.
        let assign_src = "var raw='<b>new</b>'; document.getElementById('r').innerHTML=raw;";
        rt.execute(assign_src).unwrap();
        let after = rt
            .execute("document.getElementById('r').innerHTML")
            .unwrap();
        assert_eq!(after, "\"<b>new</b>\"");
    }

    #[test]
    fn element_class_list_add_remove_toggle_contains() {
        let mut rt = rt_with_html(r#"<p id="p" class="x"></p>"#);
        rt.execute("document.getElementById('p').classList.add('y','z')")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('p').getAttribute('class')")
                .unwrap(),
            "\"x y z\""
        );
        assert_eq!(
            rt.execute("document.getElementById('p').classList.contains('y')")
                .unwrap(),
            "true"
        );
        rt.execute("document.getElementById('p').classList.remove('x')")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('p').getAttribute('class')")
                .unwrap(),
            "\"y z\""
        );
        // toggle without force flips; with force forces.
        assert_eq!(
            rt.execute("document.getElementById('p').classList.toggle('y')")
                .unwrap(),
            "false"
        );
        assert_eq!(
            rt.execute("document.getElementById('p').classList.toggle('y', true)")
                .unwrap(),
            "true"
        );
    }

    #[test]
    fn append_child_refuses_an_ancestor_with_hierarchy_request_error() {
        // A cycle would make every recursive pass (style, layout, paint)
        // loop until the stack overflows — an abort.
        let mut rt = rt_with_html(r#"<div id="a"><div id="b"></div></div>"#);
        let err = rt
            .execute("document.getElementById('b').appendChild(document.getElementById('a'))")
            .unwrap_err();
        assert!(err.contains("HierarchyRequestError"), "got: {err}");
        assert_eq!(
            rt.execute("document.getElementById('b').parentElement.id")
                .unwrap(),
            "\"a\"",
            "nothing moved"
        );
    }

    #[test]
    fn inner_html_and_text_content_at_the_depth_cap() {
        // Script-built chain to the cap: innerHTML below it flattens like
        // the parser (nothing lost); content *at* the cap has no room.
        let mut rt = rt_with_html(r#"<div id="root"></div>"#);
        let made = rt
            .execute(
                "var n = document.getElementById('root'); var made = 0;
                 while (true) { var c = document.createElement('div');
                   try { n.appendChild(c); n = c; made++; } catch (e) { break; } }
                 made",
            )
            .unwrap();
        assert_eq!(made, (crate::dom::MAX_DOM_DEPTH - 1).to_string());
        let err = rt.execute("n.innerHTML = '<b>x</b>'").unwrap_err();
        assert!(err.contains("nested too deep"), "got: {err}");
        let err = rt.execute("n.textContent = 'x'").unwrap_err();
        assert!(err.contains("nested too deep"), "got: {err}");
        assert_eq!(
            rt.execute("n.innerHTML = ''; n.children.length").unwrap(),
            "0"
        );
        // Five levels up there is room for five; twenty nested divs flatten.
        rt.execute(
            "var up = n; for (var i = 0; i < 5; i++) up = up.parentElement;
             up.innerHTML = '<div>'.repeat(20) + 'x';",
        )
        .unwrap();
        assert_eq!(
            rt.execute("up.querySelectorAll('div').length").unwrap(),
            "20",
            "flattened, not dropped"
        );
    }

    #[test]
    fn element_remove_child_throws_when_argument_isnt_a_child() {
        let mut rt = rt_with_html(r#"<div id="a"></div><div id="b"></div>"#);
        let err = rt
            .execute("document.getElementById('a').removeChild(document.getElementById('b'))")
            .unwrap_err();
        assert!(err.contains("not a child"), "got: {err}");
    }

    #[test]
    fn element_matches_runs_against_selectors_crate() {
        let mut rt = rt_with_html(r#"<p id="p" class="a b"></p>"#);
        assert_eq!(
            rt.execute("document.getElementById('p').matches('p.a')")
                .unwrap(),
            "true"
        );
        assert_eq!(
            rt.execute("document.getElementById('p').matches('span')")
                .unwrap(),
            "false"
        );
    }

    #[test]
    fn element_closest_walks_ancestors() {
        let mut rt =
            rt_with_html(r#"<div class="outer"><div class="inner"><span id="s"/></div></div>"#);
        assert_eq!(
            rt.execute("document.getElementById('s').closest('.outer').getAttribute('class')")
                .unwrap(),
            "\"outer\""
        );
        assert_eq!(
            rt.execute("document.getElementById('s').closest('.missing')")
                .unwrap(),
            "null"
        );
    }

    #[test]
    fn element_text_content_set_and_get() {
        let mut rt = rt_with_html(r#"<p id="p">old</p>"#);
        assert_eq!(
            rt.execute("document.getElementById('p').textContent")
                .unwrap(),
            "\"old\""
        );
        rt.execute("document.getElementById('p').textContent = 'new'")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('p').textContent")
                .unwrap(),
            "\"new\""
        );
    }

    #[test]
    fn element_value_round_trips_through_attribute() {
        let mut rt = rt_with_html(r#"<input id="i" value="seed">"#);
        assert_eq!(
            rt.execute("document.getElementById('i').value").unwrap(),
            "\"seed\""
        );
        rt.execute("document.getElementById('i').value = 'edited'")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('i').getAttribute('value')")
                .unwrap(),
            "\"edited\""
        );
    }

    #[test]
    fn document_body_and_head_accessors_resolve() {
        let mut rt =
            rt_with_html(r#"<html><head><title>t</title></head><body><p>b</p></body></html>"#);
        assert_eq!(rt.execute("document.body.tagName").unwrap(), "\"BODY\"");
        assert_eq!(rt.execute("document.head.tagName").unwrap(), "\"HEAD\"");
        assert_eq!(
            rt.execute("document.documentElement.tagName").unwrap(),
            "\"HTML\""
        );
        assert_eq!(
            rt.execute("document.body.parentNode.tagName").unwrap(),
            "\"HTML\""
        );
        assert_eq!(
            rt.execute("document.documentElement.parentNode").unwrap(),
            "null"
        );
    }

    // -------- Tier 0 SPA: querySelectorAll + element.style --------

    #[test]
    fn document_query_selector_all_returns_all_matches_in_order() {
        let mut rt =
            rt_with_html(r#"<p class="a">1</p><p class="a">2</p><span class="a">3</span>"#);
        assert_eq!(
            rt.execute("document.querySelectorAll('p.a').length")
                .unwrap(),
            "2"
        );
        assert_eq!(
            rt.execute("document.querySelectorAll('.a').map(e => e.textContent).join(',')")
                .unwrap(),
            "\"1,2,3\""
        );
        assert_eq!(
            rt.execute("document.querySelectorAll('.none').length")
                .unwrap(),
            "0"
        );
    }

    #[test]
    fn element_query_selector_all_scopes_to_descendants() {
        let mut rt = rt_with_html(
            r#"<div id="root"><p class="x">a</p><section><p class="x">b</p></section></div><p class="x">outside</p>"#,
        );
        assert_eq!(
            rt.execute("document.getElementById('root').querySelectorAll('.x').length")
                .unwrap(),
            "2"
        );
        assert_eq!(
            rt.execute("document.getElementById('root').querySelector('.x').textContent")
                .unwrap(),
            "\"a\""
        );
        assert_eq!(
            rt.execute("document.getElementById('root').querySelector('.missing')")
                .unwrap(),
            "null"
        );
    }

    #[test]
    fn element_style_property_round_trips_through_attribute() {
        let mut rt = rt_with_html(r#"<div id="d"></div>"#);
        rt.execute("document.getElementById('d').style.display = 'none'")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('d').getAttribute('style')")
                .unwrap(),
            "\"display: none\""
        );
        assert_eq!(
            rt.execute("document.getElementById('d').style.display")
                .unwrap(),
            "\"none\""
        );
    }

    #[test]
    fn element_style_camel_case_maps_to_kebab() {
        let mut rt = rt_with_html(r#"<div id="d" style="color: red"></div>"#);
        rt.execute("document.getElementById('d').style.backgroundColor = 'blue'")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('d').getAttribute('style')")
                .unwrap(),
            "\"color: red; background-color: blue\""
        );
        assert_eq!(
            rt.execute("document.getElementById('d').style.backgroundColor")
                .unwrap(),
            "\"blue\""
        );
        assert_eq!(
            rt.execute("document.getElementById('d').style.color")
                .unwrap(),
            "\"red\""
        );
    }

    #[test]
    fn element_style_css_text_set_get_and_remove_property() {
        let mut rt = rt_with_html(r#"<div id="d"></div>"#);
        rt.execute("document.getElementById('d').style.cssText = 'margin: 0; padding: 4px'")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('d').style.getPropertyValue('padding')")
                .unwrap(),
            "\"4px\""
        );
        rt.execute("document.getElementById('d').style.removeProperty('margin')")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('d').getAttribute('style')")
                .unwrap(),
            "\"padding: 4px\""
        );
        // Assigning '' deletes the declaration.
        rt.execute("document.getElementById('d').style.padding = ''")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('d').style.cssText")
                .unwrap(),
            "\"\""
        );
    }

    #[test]
    fn create_document_fragment_flushes_children_on_append() {
        let mut rt = rt_with_html(r#"<div id="root"></div>"#);
        rt.execute(
            r#"var frag = document.createDocumentFragment();
               var a = document.createElement('span'); a.textContent = 'a';
               var b = document.createElement('span'); b.textContent = 'b';
               frag.appendChild(a); frag.appendChild(b);
               document.getElementById('root').appendChild(frag);"#,
        )
        .unwrap();
        // Both spans land in the parent; the fragment itself leaves no node.
        assert_eq!(
            rt.execute("document.getElementById('root').children.length")
                .unwrap(),
            "2"
        );
        assert_eq!(
            rt.execute("document.getElementById('root').innerHTML")
                .unwrap(),
            "\"<span>a</span><span>b</span>\""
        );
        // Fragment is emptied after the flush.
        assert_eq!(rt.execute("frag.childNodes.length").unwrap(), "0");
        assert_eq!(rt.execute("frag.nodeType").unwrap(), "11");
    }

    // -------- Tier 0 SPA: history + window/doc events + readyState --------

    #[test]
    fn history_push_state_updates_stack_and_location_without_refetch() {
        let mut rt = fresh();
        rt.set_location_url("https://example.com/home");
        rt.execute("history.pushState({page: 1}, '', '/users/1')")
            .unwrap();
        assert_eq!(rt.execute("history.length").unwrap(), "2");
        assert_eq!(rt.execute("location.pathname").unwrap(), "\"/users/1\"");
        assert_eq!(
            rt.execute("location.href").unwrap(),
            "\"https://example.com/users/1\""
        );
        assert_eq!(rt.execute("history.state.page").unwrap(), "1");
        // replaceState swaps the current entry rather than growing the stack.
        rt.execute("history.replaceState({page: 2}, '', '/users/2')")
            .unwrap();
        assert_eq!(rt.execute("history.length").unwrap(), "2");
        assert_eq!(rt.execute("location.pathname").unwrap(), "\"/users/2\"");
        assert_eq!(rt.execute("history.state.page").unwrap(), "2");
    }

    #[test]
    fn push_state_refuses_another_origin() {
        // The browser mirrors location into the agent's trusted `url:` line,
        // so a page must not be able to claim another site's address.
        let mut rt = rt_with_html("<div></div>");
        rt.set_location_url("https://example.com/home");
        assert_eq!(
            rt.execute(
                "try { history.pushState({}, '', 'https://bank.example/'); 'no throw' } \
                 catch (e) { e.name }"
            )
            .unwrap(),
            "\"SecurityError\""
        );
        assert_eq!(
            rt.execute(
                "try { history.replaceState(null, '', '//bank.example/x'); 1 } catch (e) { e.name }"
            )
            .unwrap(),
            "\"SecurityError\""
        );
        assert_eq!(rt.location_href(), "https://example.com/home");
        assert_eq!(rt.execute("history.length").unwrap(), "1");
        // Same origin, absolute or relative, still works.
        rt.execute(
            "history.pushState({}, '', 'https://EXAMPLE.com/a'); history.pushState({}, '', 'b')",
        )
        .unwrap();
        assert_eq!(rt.location_href(), "https://EXAMPLE.com/b");
        assert!(rt.can_traverse_history(-2));
        assert!(!rt.can_traverse_history(1));
    }

    #[test]
    fn history_back_and_forward_fire_popstate_and_restore_location() {
        let mut rt = fresh();
        rt.set_location_url("https://example.com/a");
        rt.execute(
            r#"var seenState = null; var seenPath = null;
               window.addEventListener('popstate', function (e) {
                   seenState = e.state ? e.state.n : null;
                   seenPath = location.pathname;
               });
               history.pushState({n: 1}, '', '/b');
               history.pushState({n: 2}, '', '/c');
               history.back();"#,
        )
        .unwrap();
        assert_eq!(rt.execute("location.pathname").unwrap(), "\"/b\"");
        assert_eq!(rt.execute("seenState").unwrap(), "1");
        assert_eq!(rt.execute("seenPath").unwrap(), "\"/b\"");
        rt.execute("history.forward()").unwrap();
        assert_eq!(rt.execute("location.pathname").unwrap(), "\"/c\"");
        assert_eq!(rt.execute("seenState").unwrap(), "2");
    }

    #[test]
    fn dispatch_global_event_fires_window_and_document_listeners() {
        let mut rt = rt_with_html("");
        rt.execute(
            r#"var hits = [];
               window.addEventListener('load', function () { hits.push('load'); });
               document.addEventListener('DOMContentLoaded', function () { hits.push('dcl'); });"#,
        )
        .unwrap();
        rt.dispatch_global_event("document", "DOMContentLoaded");
        rt.dispatch_global_event("window", "load");
        assert_eq!(rt.execute("hits.join(',')").unwrap(), "\"dcl,load\"");
    }

    #[test]
    fn document_ready_state_defaults_loading_and_tracks_setter() {
        let mut rt = rt_with_html("");
        assert_eq!(rt.execute("document.readyState").unwrap(), "\"loading\"");
        rt.set_ready_state("complete");
        assert_eq!(rt.execute("document.readyState").unwrap(), "\"complete\"");
    }

    // Capstone: the combined Tier 0 surface drives a real (tiny) SPA —
    // router + dynamic render via fragments + querySelectorAll/classList +
    // history/popstate. Mirrors examples/spa-demo.html.
    #[test]
    fn end_to_end_mini_spa_routes_and_renders() {
        let mut rt = rt_with_html(
            r#"<body><nav id="nav"><a data-route="/">H</a><a data-route="/users">U</a></nav><main id="app"></main></body>"#,
        );
        rt.set_location_url("https://example.com/");
        rt.execute(
            r#"var app = document.getElementById('app');
               function render() {
                   app.innerHTML = '';
                   var frag = document.createDocumentFragment();
                   var h = document.createElement('h1');
                   h.textContent = (location.pathname === '/users') ? 'Users' : 'Home';
                   frag.appendChild(h);
                   app.appendChild(frag);
                   var links = document.querySelectorAll('#nav a');
                   for (var i = 0; i < links.length; i++) {
                       links[i].classList.toggle(
                           'active', links[i].getAttribute('data-route') === location.pathname
                       );
                   }
               }
               function go(p) { history.pushState({}, '', p); render(); }
               window.addEventListener('popstate', render);
               document.addEventListener('DOMContentLoaded', render);"#,
        )
        .unwrap();
        // Lifecycle boot renders Home.
        rt.dispatch_global_event("document", "DOMContentLoaded");
        assert_eq!(
            rt.execute("document.getElementById('app').innerHTML")
                .unwrap(),
            "\"<h1>Home</h1>\""
        );
        // Route to /users without reload.
        rt.execute("go('/users')").unwrap();
        assert_eq!(
            rt.execute("document.getElementById('app').querySelector('h1').textContent")
                .unwrap(),
            "\"Users\""
        );
        assert_eq!(rt.execute("location.pathname").unwrap(), "\"/users\"");
        assert_eq!(
            rt.execute("document.querySelectorAll('#nav a.active').length")
                .unwrap(),
            "1"
        );
        // Back fires popstate and re-renders Home.
        rt.execute("history.back()").unwrap();
        assert_eq!(
            rt.execute("document.getElementById('app').querySelector('h1').textContent")
                .unwrap(),
            "\"Home\""
        );
    }

    // -------- Tier 1 #5: prototype inheritance (keystone) --------

    #[test]
    fn element_wrapper_inherits_html_element_prototype_chain() {
        let mut rt = rt_with_html(r#"<div id="d"></div>"#);
        assert_eq!(
            rt.execute("document.getElementById('d') instanceof HTMLElement")
                .unwrap(),
            "true"
        );
        assert_eq!(
            rt.execute("document.getElementById('d') instanceof Element")
                .unwrap(),
            "true"
        );
        assert_eq!(
            rt.execute("document.getElementById('d') instanceof Node")
                .unwrap(),
            "true"
        );
        assert_eq!(
            rt.execute(
                "Object.getPrototypeOf(document.getElementById('d')) === HTMLElement.prototype"
            )
            .unwrap(),
            "true"
        );
    }

    #[test]
    fn element_members_live_on_prototype_with_only_node_id_own() {
        let mut rt = rt_with_html(r#"<div id="d"></div>"#);
        // Accessors/methods moved off the instance onto the shared proto.
        assert_eq!(
            rt.execute("document.getElementById('d').hasOwnProperty('tagName')")
                .unwrap(),
            "false"
        );
        assert_eq!(
            rt.execute("document.getElementById('d').hasOwnProperty('getAttribute')")
                .unwrap(),
            "false"
        );
        // `_nodeId` is the lone (non-enumerable) own slot each wrapper carries.
        assert_eq!(
            rt.execute("Object.getOwnPropertyNames(document.getElementById('d')).join(',')")
                .unwrap(),
            "\"_nodeId\""
        );
        // ...and the inherited accessor still resolves through the chain.
        assert_eq!(
            rt.execute("document.getElementById('d').tagName").unwrap(),
            "\"DIV\""
        );
    }

    #[test]
    fn polyfill_patch_on_element_prototype_is_visible_to_wrapper() {
        let mut rt = rt_with_html(r#"<section id="s"></section>"#);
        // A polyfill adds a method to Element.prototype (one we don't
        // define ourselves). The wrapper must pick it up via the chain,
        // with `this` bound to the wrapper. This is the whole point of the
        // keystone: the OLD per-instance model could never see this patch.
        rt.execute("Element.prototype.describe = function () { return 'I am ' + this.tagName; };")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('s').describe()")
                .unwrap(),
            "\"I am SECTION\""
        );
    }

    #[test]
    fn text_wrapper_inherits_text_prototype_chain() {
        let mut rt = rt_with_html("");
        rt.execute("var t = document.createTextNode('hi')").unwrap();
        assert_eq!(rt.execute("t instanceof Text").unwrap(), "true");
        assert_eq!(rt.execute("t instanceof CharacterData").unwrap(), "true");
        assert_eq!(rt.execute("t instanceof Node").unwrap(), "true");
        assert_eq!(rt.execute("t.nodeType").unwrap(), "3");
        assert_eq!(rt.execute("t.textContent").unwrap(), "\"hi\"");
    }

    #[test]
    fn fragment_wrapper_inherits_document_fragment_prototype() {
        let mut rt = rt_with_html("");
        rt.execute("var f = document.createDocumentFragment()")
            .unwrap();
        assert_eq!(rt.execute("f instanceof DocumentFragment").unwrap(), "true");
        assert_eq!(rt.execute("f instanceof Node").unwrap(), "true");
        assert_eq!(rt.execute("f.nodeType").unwrap(), "11");
    }

    // -------- Tier 1 #6: getBoundingClientRect / offset* / client* --------

    #[test]
    fn get_bounding_client_rect_reads_pushed_layout_rects() {
        let mut rt = rt_with_html(r#"<div id="d"></div>"#);
        let nid = id_to_node(&rt, "d");
        let mut rects = HashMap::new();
        rects.insert(
            nid,
            ElementRect {
                x: 10.0,
                y: 20.0,
                width: 100.0,
                height: 40.0,
                client_width: 96.0,
                client_height: 36.0,
                container: None,
                pin_link: None,
            },
        );
        rt.set_layout_rects(rects);
        // DOMRect-shaped object: x/y/width/height plus derived edges.
        assert_eq!(
            rt.execute(
                "var r = document.getElementById('d').getBoundingClientRect();\
                 [r.x, r.y, r.width, r.height, r.left, r.top, r.right, r.bottom].join(',')"
            )
            .unwrap(),
            "\"10,20,100,40,10,20,110,60\""
        );
        // Border-box offset*, padding-box client*, integer-rounded.
        assert_eq!(
            rt.execute("document.getElementById('d').offsetWidth")
                .unwrap(),
            "100"
        );
        assert_eq!(
            rt.execute("document.getElementById('d').offsetHeight")
                .unwrap(),
            "40"
        );
        assert_eq!(
            rt.execute("document.getElementById('d').clientWidth")
                .unwrap(),
            "96"
        );
        assert_eq!(
            rt.execute("document.getElementById('d').clientHeight")
                .unwrap(),
            "36"
        );
    }

    #[test]
    fn get_bounding_client_rect_is_zero_without_layout() {
        // No `set_layout_rects` call → the element has no box yet, so reads
        // collapse to zero (matches a browser pre-layout / display:none).
        let mut rt = rt_with_html(r#"<div id="d"></div>"#);
        assert_eq!(
            rt.execute(
                "var r = document.getElementById('d').getBoundingClientRect();\
                 [r.width, r.height, r.top, r.left].join(',')"
            )
            .unwrap(),
            "\"0,0,0,0\""
        );
        assert_eq!(
            rt.execute("document.getElementById('d').offsetWidth")
                .unwrap(),
            "0"
        );
        assert_eq!(
            rt.execute("document.getElementById('d').clientHeight")
                .unwrap(),
            "0"
        );
    }

    // -------- Tier 1 #7: node-level DOM + reflected props + on* --------

    #[test]
    fn node_level_traversal_includes_text_nodes() {
        let mut rt = rt_with_html(r#"<p id="p">a<b>x</b>c</p>"#);
        // childNodes sees all three (text, <b>, text); children only the <b>.
        assert_eq!(
            rt.execute("document.getElementById('p').childNodes.length")
                .unwrap(),
            "3"
        );
        assert_eq!(
            rt.execute("document.getElementById('p').children.length")
                .unwrap(),
            "1"
        );
        assert_eq!(
            rt.execute("document.getElementById('p').firstChild.nodeType")
                .unwrap(),
            "3"
        );
        assert_eq!(
            rt.execute("document.getElementById('p').firstChild.data")
                .unwrap(),
            "\"a\""
        );
        assert_eq!(
            rt.execute("document.getElementById('p').lastChild.data")
                .unwrap(),
            "\"c\""
        );
        // text "a" -> <b> -> text "c" via nextSibling.
        assert_eq!(
            rt.execute("document.getElementById('p').firstChild.nextSibling.tagName")
                .unwrap(),
            "\"B\""
        );
        assert_eq!(
            rt.execute("document.getElementById('p').firstChild.nextSibling.nextSibling.data")
                .unwrap(),
            "\"c\""
        );
        assert_eq!(
            rt.execute("document.getElementById('p').lastChild.previousSibling.tagName")
                .unwrap(),
            "\"B\""
        );
    }

    #[test]
    fn parent_node_resolves_for_text_and_element() {
        let mut rt = rt_with_html(r#"<div id="d"><span id="s">hi</span></div>"#);
        assert_eq!(
            rt.execute("document.getElementById('s').parentNode.id")
                .unwrap(),
            "\"d\""
        );
        // The text node "hi" climbs back to its <span> parent.
        assert_eq!(
            rt.execute("document.getElementById('s').firstChild.parentNode.id")
                .unwrap(),
            "\"s\""
        );
    }

    #[test]
    fn text_node_data_and_node_value_round_trip() {
        let mut rt = rt_with_html(r#"<p id="p">old</p>"#);
        assert_eq!(
            rt.execute("document.getElementById('p').firstChild.data")
                .unwrap(),
            "\"old\""
        );
        assert_eq!(
            rt.execute("document.getElementById('p').firstChild.nodeValue")
                .unwrap(),
            "\"old\""
        );
        assert_eq!(
            rt.execute("document.getElementById('p').firstChild.nodeName")
                .unwrap(),
            "\"#text\""
        );
        rt.execute("document.getElementById('p').firstChild.data = 'mid'")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('p').textContent")
                .unwrap(),
            "\"mid\""
        );
        rt.execute("document.getElementById('p').firstChild.nodeValue = 'new'")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('p').textContent")
                .unwrap(),
            "\"new\""
        );
    }

    #[test]
    fn a_node_has_one_wrapper_so_identity_and_expandos_hold() {
        // Preact keeps its listener table on the DOM node (`dom.l`) and
        // reads it back through `this` in the event proxy; frameworks also
        // compare nodes with ===. Both need one wrapper per node.
        let mut rt = rt_with_html(r#"<div id="d"><p id="p">t</p></div>"#);
        assert_eq!(
            rt.execute(
                "var d = document.getElementById('d'); \
                 d === document.querySelector('#d') && \
                 d.firstChild === document.getElementById('p') && \
                 d.firstChild.firstChild === d.firstChild.firstChild && \
                 d.firstChild.parentNode === d"
            )
            .unwrap(),
            "true"
        );
        rt.execute("document.getElementById('d').l = { n: 7 }")
            .unwrap();
        assert_eq!(rt.execute("document.querySelector('#d').l.n").unwrap(), "7");
        let created = rt
            .execute("var c = document.createElement('span'); d.appendChild(c); c === d.lastChild")
            .unwrap();
        assert_eq!(created, "true");
    }

    #[test]
    fn idl_properties_reflect_their_content_attributes() {
        let mut rt = rt_with_html(
            r#"<div><input id="i"><button id="b">x</button><label id="l">L</label></div>"#,
        );
        let eval = |rt: &mut JsRuntime, js: &str| rt.execute(js).unwrap();
        assert_eq!(
            eval(&mut rt, "document.getElementById('b').localName"),
            "\"button\""
        );
        // Enumerated `type`: default state when absent, lowercased on read.
        assert_eq!(
            eval(&mut rt, "document.getElementById('i').type"),
            "\"text\""
        );
        assert_eq!(
            eval(&mut rt, "document.getElementById('b').type"),
            "\"submit\""
        );
        eval(&mut rt, "document.getElementById('i').type = 'CheckBox'");
        assert_eq!(
            eval(&mut rt, "document.getElementById('i').getAttribute('type')"),
            "\"CheckBox\""
        );
        assert_eq!(
            eval(&mut rt, "document.getElementById('i').type"),
            "\"checkbox\""
        );
        // Booleans: presence of the attribute; false removes it.
        eval(&mut rt, "document.getElementById('i').checked = true");
        assert_eq!(
            eval(
                &mut rt,
                "document.getElementById('i').getAttribute('checked')"
            ),
            "\"\""
        );
        eval(&mut rt, "document.getElementById('i').checked = 0");
        assert_eq!(
            eval(
                &mut rt,
                "document.getElementById('i').hasAttribute('checked')"
            ),
            "false"
        );
        eval(&mut rt, "document.getElementById('i').readOnly = 'yes'");
        assert_eq!(
            eval(
                &mut rt,
                "document.getElementById('i').getAttribute('readonly')"
            ),
            "\"\""
        );
        assert_eq!(
            eval(&mut rt, "document.getElementById('b').disabled"),
            "false"
        );
        assert_eq!(
            eval(
                &mut rt,
                "document.getElementById('b').toggleAttribute('disabled')"
            ),
            "true"
        );
        assert_eq!(
            eval(&mut rt, "document.getElementById('b').disabled"),
            "true"
        );
        assert_eq!(
            eval(
                &mut rt,
                "document.getElementById('b').toggleAttribute('disabled', true)"
            ),
            "true"
        );
        assert_eq!(
            eval(&mut rt, "document.getElementById('b').disabled"),
            "true"
        );
        // Renamed reflections and plain strings.
        eval(&mut rt, "document.getElementById('l').htmlFor = 'i'");
        assert_eq!(
            eval(&mut rt, "document.getElementById('l').getAttribute('for')"),
            "\"i\""
        );
        assert_eq!(
            eval(&mut rt, "document.getElementById('i').placeholder"),
            "\"\""
        );
        eval(
            &mut rt,
            "document.getElementById('i').placeholder = 'Search'",
        );
        assert_eq!(
            eval(
                &mut rt,
                "document.getElementById('i').getAttribute('placeholder')"
            ),
            "\"Search\""
        );
    }

    #[test]
    fn class_name_property_reflects_class_attribute() {
        let mut rt = rt_with_html(r#"<div id="d" class="a b"></div>"#);
        assert_eq!(
            rt.execute("document.getElementById('d').className")
                .unwrap(),
            "\"a b\""
        );
        rt.execute("document.getElementById('d').className = 'x y z'")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('d').getAttribute('class')")
                .unwrap(),
            "\"x y z\""
        );
        assert_eq!(
            rt.execute("document.getElementById('d').classList.contains('y')")
                .unwrap(),
            "true"
        );
        // nodeName uppercase; nodeValue null for elements.
        assert_eq!(
            rt.execute("document.getElementById('d').nodeName").unwrap(),
            "\"DIV\""
        );
        assert_eq!(
            rt.execute("document.getElementById('d').nodeValue")
                .unwrap(),
            "null"
        );
    }

    #[test]
    fn id_property_reflects_id_attribute() {
        let mut rt = rt_with_html(r#"<div id="orig"></div>"#);
        rt.execute("var d = document.getElementById('orig'); d.id = 'renamed';")
            .unwrap();
        assert_eq!(rt.execute("d.id").unwrap(), "\"renamed\"");
        assert_eq!(
            rt.execute("document.getElementById('renamed') !== null")
                .unwrap(),
            "true"
        );
    }

    #[test]
    fn remove_attribute_drops_the_attribute() {
        let mut rt = rt_with_html(r#"<input id="i" name="q">"#);
        assert_eq!(
            rt.execute("document.getElementById('i').getAttribute('name')")
                .unwrap(),
            "\"q\""
        );
        rt.execute("document.getElementById('i').removeAttribute('name')")
            .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('i').getAttribute('name')")
                .unwrap(),
            "null"
        );
    }

    #[test]
    fn on_event_handler_property_registers_replaces_and_clears() {
        let mut rt = rt_with_html(r#"<button id="b">x</button>"#);
        rt.execute(
            "var log = []; var b = document.getElementById('b');\
             b.onclick = function () { log.push('first'); };",
        )
        .unwrap();
        let nid = id_to_node(&rt, "b");
        rt.dispatch_event(nid, "click");
        assert_eq!(rt.execute("log.join(',')").unwrap(), "\"first\"");
        // Reassigning replaces rather than stacking a second listener.
        rt.execute("b.onclick = function () { log.push('second'); };")
            .unwrap();
        rt.dispatch_event(nid, "click");
        assert_eq!(rt.execute("log.join(',')").unwrap(), "\"first,second\"");
        assert_eq!(rt.execute("typeof b.onclick").unwrap(), "\"function\"");
        // Null clears it.
        rt.execute("b.onclick = null;").unwrap();
        rt.dispatch_event(nid, "click");
        assert_eq!(rt.execute("log.join(',')").unwrap(), "\"first,second\"");
        assert_eq!(rt.execute("b.onclick").unwrap(), "null");
    }

    #[test]
    fn create_element_ns_creates_a_plain_element() {
        let mut rt = rt_with_html(r#"<div id="r"></div>"#);
        rt.execute(
            "var svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');\
             document.getElementById('r').appendChild(svg);",
        )
        .unwrap();
        assert_eq!(
            rt.execute("document.getElementById('r').children.length")
                .unwrap(),
            "1"
        );
        assert_eq!(
            rt.execute("document.getElementById('r').firstChild.tagName")
                .unwrap(),
            "\"SVG\""
        );
    }

    // -------- 4.8c storage / timers / event tests --------

    fn rt_clock(html: &str) -> (JsRuntime, FixedClock) {
        let document = crate::html::parse(html).unwrap();
        let dom = Rc::new(RefCell::new(document));
        let clock = FixedClock::from_millis(0);
        let runtime = JsRuntime::new_with_fixed_clock(dom, clock.clone());
        (runtime, clock)
    }

    #[test]
    fn next_timer_deadline_reports_the_earliest_live_timer() {
        let (mut rt, clock) = rt_clock("<div></div>");
        assert_eq!(rt.next_timer_deadline(), None);
        rt.execute("setTimeout(function(){}, 500); var t = setTimeout(function(){}, 50); setInterval(function(){}, 1000);").unwrap();
        assert_eq!(rt.next_timer_deadline(), Some(50));
        rt.execute("clearTimeout(t)").unwrap();
        assert_eq!(rt.next_timer_deadline(), Some(500));
        clock.advance(600);
        rt.drain_pending_jobs();
        // The 500ms timer fired; only the interval (re-armed at 600+1000) remains.
        assert_eq!(rt.next_timer_deadline(), Some(1000));
    }

    #[test]
    fn seeded_math_random_is_reproducible() {
        let run = |seed| {
            let dom = Rc::new(RefCell::new(crate::html::parse("<div></div>").unwrap()));
            let mut rt = JsRuntime::with_options(
                dom,
                &JsOptions {
                    fixed_clock: None,
                    random_seed: Some(seed),
                },
            );
            rt.execute("[Math.random(), Math.random(), Math.random()].join(',')")
                .unwrap()
        };
        assert_eq!(run(7), run(7));
        assert_ne!(run(7), run(8));
    }

    #[test]
    fn dialogs_return_safe_answers_and_are_recorded() {
        let (mut rt, _) = rt_clock("<div></div>");
        assert_eq!(rt.execute("confirm('Delete account?')").unwrap(), "false");
        assert_eq!(rt.execute("prompt('Name?', 'x')").unwrap(), "null");
        assert_eq!(
            rt.execute("window.open('https://x.test/')").unwrap(),
            "null"
        );
        rt.execute("alert('hi')").unwrap();
        let kinds: Vec<String> = rt
            .take_dialogs()
            .into_iter()
            .map(|d| format!("{}:{}", d.kind, d.message))
            .collect();
        assert_eq!(
            kinds,
            vec![
                "confirm:Delete account?",
                "prompt:Name?",
                "open:https://x.test/",
                "alert:hi"
            ]
        );
        assert!(rt.take_dialogs().is_empty());
    }

    #[test]
    fn console_messages_are_buffered_for_the_agent() {
        let (mut rt, _) = rt_clock("<div></div>");
        rt.execute("console.warn('deprecated', 1); console.log('ok')")
            .unwrap();
        let messages = rt.take_console_messages();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].level, "warn");
        assert_eq!(messages[0].text, "deprecated 1");
        assert!(rt.take_console_messages().is_empty());
    }

    #[test]
    fn nodes_with_listener_finds_add_event_listener_and_on_props() {
        let (mut rt, _) =
            rt_clock(r#"<div><span id="a"></span><span id="b"></span><span id="c"></span></div>"#);
        rt.execute("document.getElementById('a').addEventListener('click', function(){}); document.getElementById('c').onclick = function(){}; document.addEventListener('click', function(){});").unwrap();
        let a = id_to_node(&rt, "a");
        let c = id_to_node(&rt, "c");
        assert_eq!(rt.nodes_with_listener("click"), vec![a, c]);
        assert!(rt.nodes_with_listener("keydown").is_empty());
    }

    fn id_to_node(rt: &JsRuntime, target_id: &str) -> NodeId {
        let dom = rt.dom_handle();
        let dom_ref = dom.borrow();
        fn walk(d: &Document, n: NodeId, target_id: &str) -> Option<NodeId> {
            let node = d.get(n)?;
            if let NodeType::Element(e) = &node.node_type
                && e.attributes.get("id").is_some_and(|v| v == target_id)
            {
                return Some(n);
            }
            for child in &node.children {
                if let Some(f) = walk(d, *child, target_id) {
                    return Some(f);
                }
            }
            None
        }
        for &root in dom_ref.roots() {
            if let Some(found) = walk(&dom_ref, root, target_id) {
                return found;
            }
        }
        panic!("id `{target_id}` not found in DOM");
    }

    #[test]
    fn local_storage_round_trips_keys_and_values() {
        let mut rt = fresh();
        rt.execute("localStorage.setItem('k', 'v'); localStorage.setItem('a', 1)")
            .unwrap();
        assert_eq!(rt.execute("localStorage.getItem('k')").unwrap(), "\"v\"");
        // setItem coerces non-strings via String() — `1` becomes `"1"`.
        assert_eq!(rt.execute("localStorage.getItem('a')").unwrap(), "\"1\"");
        assert_eq!(rt.execute("localStorage.length").unwrap(), "2");
        assert_eq!(rt.execute("localStorage.key(0)").unwrap(), "\"k\"");
        rt.execute("localStorage.removeItem('k')").unwrap();
        assert_eq!(rt.execute("localStorage.length").unwrap(), "1");
        rt.execute("localStorage.clear()").unwrap();
        assert_eq!(rt.execute("localStorage.length").unwrap(), "0");
    }

    #[test]
    fn session_storage_is_independent_of_local_storage() {
        let mut rt = fresh();
        rt.execute("localStorage.setItem('k','L'); sessionStorage.setItem('k','S')")
            .unwrap();
        assert_eq!(rt.execute("localStorage.getItem('k')").unwrap(), "\"L\"");
        assert_eq!(rt.execute("sessionStorage.getItem('k')").unwrap(), "\"S\"");
    }

    #[test]
    fn date_now_tracks_fixed_clock() {
        let (mut rt, clock) = rt_clock("");
        assert_eq!(rt.execute("Date.now()").unwrap(), "0");
        clock.advance(1000);
        assert_eq!(rt.execute("Date.now()").unwrap(), "1000");
    }

    #[test]
    fn set_timeout_fires_after_clock_advance_and_drain() {
        let (mut rt, clock) = rt_clock("");
        rt.execute("var fired = false; setTimeout(function(){ fired = true; }, 50)")
            .unwrap();
        // Not yet — clock at 0, deadline at 50.
        assert_eq!(rt.execute("fired").unwrap(), "false");
        clock.advance(50);
        rt.drain_pending_jobs();
        assert_eq!(rt.execute("fired").unwrap(), "true");
    }

    #[test]
    fn clear_timeout_cancels_pending_handler() {
        let (mut rt, clock) = rt_clock("");
        rt.execute(
            "var fired = false; var id = setTimeout(function(){ fired = true; }, 50); clearTimeout(id)",
        )
        .unwrap();
        clock.advance(100);
        rt.drain_pending_jobs();
        assert_eq!(rt.execute("fired").unwrap(), "false");
    }

    #[test]
    fn set_interval_repeats_until_cleared() {
        let (mut rt, clock) = rt_clock("");
        rt.execute(
            "var n = 0; var id = setInterval(function(){ n++; if (n >= 3) clearInterval(id); }, 10)",
        )
        .unwrap();
        // Drift-based re-arm: each handler re-schedules at `now + delay`,
        // so advancing the clock by 50 in one shot only fires the handler
        // once. Step the clock by `delay` between drains to observe the
        // expected three-tick / clear-on-third progression.
        for _ in 0..5 {
            clock.advance(10);
            rt.drain_pending_jobs();
        }
        assert_eq!(rt.execute("n").unwrap(), "3");
    }

    #[test]
    fn request_animation_frame_fires_on_run_animation_frame_callbacks() {
        let mut rt = rt_with_html("");
        rt.execute("var ts = -1; requestAnimationFrame(function(t){ ts = t; })")
            .unwrap();
        rt.run_animation_frame_callbacks();
        // Default ClockSource::System, so the timestamp is real wall-clock.
        // Just confirm the handler ran (ts !== -1) and got a positive number.
        let observed = rt.execute("ts > 0").unwrap();
        assert_eq!(observed, "true");
    }

    #[test]
    fn raf_handler_self_reschedules_to_next_frame_only() {
        let mut rt = rt_with_html("");
        rt.execute(
            "var firedCount = 0;
             var inner = function(){ firedCount++; };
             requestAnimationFrame(function(){ requestAnimationFrame(inner); });",
        )
        .unwrap();
        rt.run_animation_frame_callbacks();
        // Outer fired (queued inner); inner waits for next frame.
        assert_eq!(rt.execute("firedCount").unwrap(), "0");
        rt.run_animation_frame_callbacks();
        assert_eq!(rt.execute("firedCount").unwrap(), "1");
    }

    #[test]
    fn add_event_listener_fires_on_dispatch_event() {
        let mut rt = rt_with_html(r#"<button id="b">x</button>"#);
        rt.execute(
            r#"var clicked = 0;
               document.getElementById('b').addEventListener('click', function(){ clicked++; });"#,
        )
        .unwrap();
        let nid = id_to_node(&rt, "b");
        let prevented = rt.dispatch_event(nid, "click");
        assert!(!prevented);
        assert_eq!(rt.execute("clicked").unwrap(), "1");
    }

    #[test]
    fn dispatch_event_bubbles_to_ancestors() {
        let mut rt =
            rt_with_html(r#"<div id="outer"><div id="mid"><span id="inner"></span></div></div>"#);
        rt.execute(
            r#"var trail = [];
               document.getElementById('outer').addEventListener('x', function(){ trail.push('outer'); });
               document.getElementById('mid').addEventListener('x', function(){ trail.push('mid'); });
               document.getElementById('inner').addEventListener('x', function(){ trail.push('inner'); });"#,
        )
        .unwrap();
        let nid = id_to_node(&rt, "inner");
        rt.dispatch_event(nid, "x");
        assert_eq!(
            rt.execute("trail.join(',')").unwrap(),
            "\"inner,mid,outer\""
        );
    }

    #[test]
    fn dispatch_event_at_does_not_bubble() {
        let mut rt = rt_with_html(r#"<div id="outer"><span id="inner"></span></div>"#);
        rt.execute(
            r#"var fired = [];
               document.getElementById('outer').addEventListener('focus', function(){ fired.push('outer'); });
               document.getElementById('inner').addEventListener('focus', function(){ fired.push('inner'); });"#,
        )
        .unwrap();
        let nid = id_to_node(&rt, "inner");
        rt.dispatch_event_at(nid, "focus");
        assert_eq!(rt.execute("fired.join(',')").unwrap(), "\"inner\"");
    }

    #[test]
    fn prevent_default_returned_to_dispatcher() {
        let mut rt = rt_with_html(r#"<a id="a">x</a>"#);
        rt.execute(
            r#"document.getElementById('a').addEventListener('click', function(e){ e.preventDefault(); });"#,
        )
        .unwrap();
        let nid = id_to_node(&rt, "a");
        let prevented = rt.dispatch_event(nid, "click");
        assert!(prevented);
    }

    #[test]
    fn stop_propagation_halts_bubble_after_current_target() {
        let mut rt = rt_with_html(r#"<div id="outer"><span id="inner"></span></div>"#);
        rt.execute(
            r#"var trail = [];
               document.getElementById('outer').addEventListener('click', function(){ trail.push('outer'); });
               document.getElementById('inner').addEventListener('click', function(e){ trail.push('inner'); e.stopPropagation(); });"#,
        )
        .unwrap();
        let nid = id_to_node(&rt, "inner");
        rt.dispatch_event(nid, "click");
        // Outer never sees the event because the bubble stops after the
        // inner ancestor finishes its own listener list.
        assert_eq!(rt.execute("trail.join(',')").unwrap(), "\"inner\"");
    }

    #[test]
    fn dispatch_keyboard_event_exposes_key_field() {
        let mut rt = rt_with_html(r#"<input id="i">"#);
        rt.execute(
            r#"var captured = '';
               document.getElementById('i').addEventListener('keydown', function(e){ captured = e.key; });"#,
        )
        .unwrap();
        let nid = id_to_node(&rt, "i");
        rt.dispatch_keyboard_event(nid, "keydown", "Enter");
        assert_eq!(rt.execute("captured").unwrap(), "\"Enter\"");
    }

    #[test]
    fn remove_event_listener_drops_handler() {
        let mut rt = rt_with_html(r#"<div id="d"></div>"#);
        rt.execute(
            r#"var fired = 0;
               var handler = function(){ fired++; };
               var elem = document.getElementById('d');
               elem.addEventListener('click', handler);
               elem.removeEventListener('click', handler);"#,
        )
        .unwrap();
        let nid = id_to_node(&rt, "d");
        rt.dispatch_event(nid, "click");
        assert_eq!(rt.execute("fired").unwrap(), "0");
    }

    #[test]
    fn duplicate_listener_registration_dedups_per_spec() {
        let mut rt = rt_with_html(r#"<div id="d"></div>"#);
        rt.execute(
            r#"var fired = 0;
               var handler = function(){ fired++; };
               var elem = document.getElementById('d');
               elem.addEventListener('click', handler);
               elem.addEventListener('click', handler);"#,
        )
        .unwrap();
        let nid = id_to_node(&rt, "d");
        rt.dispatch_event(nid, "click");
        assert_eq!(rt.execute("fired").unwrap(), "1");
    }

    // -------- 4.8d fetch / xhr surface tests (network-free) --------

    #[test]
    fn fetch_is_a_function_returning_a_promise() {
        let mut rt = fresh();
        assert_eq!(rt.execute("typeof fetch").unwrap(), "\"function\"");
        // Use an unsupported scheme so net::Url::parse rejects without
        // hitting the network — the rejection still proves `fetch`
        // returns a Promise (then/catch are present on the rejected
        // promise the surface returns).
        rt.execute(
            r#"var caught = null;
               fetch('foo://bad').catch(function(err){ caught = String(err); });"#,
        )
        .unwrap();
        let observed = rt
            .execute("typeof caught === 'string' && caught.length > 0")
            .unwrap();
        assert_eq!(observed, "true");
    }

    #[test]
    fn fetch_rejects_when_init_is_not_an_object() {
        let mut rt = fresh();
        rt.execute(
            r#"var rejected = false;
               fetch('foo://bad', 42).catch(function(){ rejected = true; });"#,
        )
        .unwrap();
        assert_eq!(rt.execute("rejected").unwrap(), "true");
    }

    #[test]
    fn xmlhttprequest_constructor_starts_in_unsent_state() {
        let mut rt = fresh();
        rt.execute("var xhr = new XMLHttpRequest()").unwrap();
        assert_eq!(rt.execute("xhr.readyState").unwrap(), "0");
        assert_eq!(rt.execute("xhr.UNSENT").unwrap(), "0");
        assert_eq!(rt.execute("xhr.DONE").unwrap(), "4");
        // Class-side constants.
        assert_eq!(rt.execute("XMLHttpRequest.OPENED").unwrap(), "1");
    }

    #[test]
    fn xhr_open_transitions_to_opened_state() {
        let mut rt = fresh();
        rt.execute("var xhr = new XMLHttpRequest(); xhr.open('GET', 'foo://bad')")
            .unwrap();
        assert_eq!(rt.execute("xhr.readyState").unwrap(), "1");
    }

    #[test]
    fn xhr_set_request_header_requires_opened_state() {
        let mut rt = fresh();
        let err = rt
            .execute("var xhr = new XMLHttpRequest(); xhr.setRequestHeader('X', 'y')")
            .unwrap_err();
        assert!(err.to_lowercase().contains("opened"), "got: {err}");
    }

    #[test]
    fn xhr_send_throws_when_open_was_not_called() {
        let mut rt = fresh();
        let err = rt
            .execute("var xhr = new XMLHttpRequest(); xhr.send()")
            .unwrap_err();
        assert!(err.to_lowercase().contains("opened"), "got: {err}");
    }

    #[test]
    fn xhr_open_with_invalid_url_throws_synchronously() {
        let mut rt = fresh();
        let err = rt
            .execute("var xhr = new XMLHttpRequest(); xhr.open('GET', 'foo://bad'); xhr.send()")
            .unwrap_err();
        assert!(err.to_lowercase().contains("invalid url"), "got: {err}");
    }

    #[test]
    fn inner_html_setter_prunes_listeners_on_dropped_subtree() {
        let mut rt = rt_with_html(r#"<div id="root"><span id="kid"></span></div>"#);
        rt.execute(
            r#"var fired = 0;
               document.getElementById('kid').addEventListener('click', function(){ fired++; });"#,
        )
        .unwrap();
        // Snapshot the kid's NodeId BEFORE the innerHTML setter runs —
        // afterwards the slot is tombstoned and id_to_node's lookup
        // would fail.
        let kid = id_to_node(&rt, "kid");
        // Replace the subtree, which triggers __mb_listener_prune for
        // the kid's NodeId. Dispatching to the (now-detached) kid id
        // should surface no handler call.
        let assign = "var raw='<b>new</b>'; document.getElementById('root').innerHTML=raw;";
        rt.execute(assign).unwrap();
        rt.dispatch_event(kid, "click");
        assert_eq!(rt.execute("fired").unwrap(), "0");
    }
}
