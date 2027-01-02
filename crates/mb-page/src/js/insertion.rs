// The always-on script insertion wrapper (compat round 5 step 0 P1 counted
// through it; step 3b prepares and runs scripts from it —
// docs/compat-round5.md "3b").
//
// Every JS method that inserts nodes — `appendChild`, `insertBefore`,
// `replaceChild`, `append`, `prepend`, `before`, `after`, `replaceWith`,
// `insertAdjacentElement` — is wrapped once, here, at bootstrap. After the
// original insertion returns (so the Rust `dom.borrow_mut()` it took is
// released — calling back into Rust inside it would re-enter, the design
// review's first catch), the wrapper looks for `<script>` elements in the
// inserted subtrees that are now connected and "prepares" each one the HTML
// way, once:
//   * only scripts made by `document.createElement[NS]` — the parser's and
//     `innerHTML` / `insertAdjacentHTML`'s are "already started" (HTML), so
//     those paths never reach this wrapper's list (and `innerHTML` doesn't
//     call these methods at all — counting at Rust `Document::append_child`
//     couldn't tell the two apart, `element.rs` 216);
//   * a script with neither `src` nor text isn't started yet (HTML returns
//     before setting "already started"): a later insertion, a `src` set on
//     it while connected (`src =`, `setAttribute('src')`), or text put into
//     it while connected (`text`, `textContent`, `innerHTML`, a node
//     inserted into it) prepares it then;
//   * started once: moving it again does nothing.
//
// Preparing a classic script (3b):
//   * inline: it runs right there, inside the insertion call, through a
//     `Ctx`-taking hook (`__mb_insertion_run_inline`) — never through the
//     Rust `execute_script` / `context.with` (that re-takes the runtime's
//     `RefCell` lock and panics). `document.currentScript` is saved, set and
//     restored around it; no microtask drain inside (the outer script's end
//     drains). Its label is `{document}#dynamic-{n}`, its source goes into
//     `sources` for `near`, an exception goes through `__mb_report_error`
//     ("Uncaught in script: …");
//   * external: its fetch starts right there on a worker (`net::load_script`,
//     the same cache — http(s) only; compat round 7 4b: scripts a page
//     inserts together download together instead of one after another),
//     then it runs as a task from `drain_pending_jobs`
//     (`JsRuntime::run_script_tasks`), which waits for its body, and
//     `load` / `error` fire after it. Tasks still run in insertion order:
//     one FIFO serves both the async default and the `async = false` "in
//     insertion order" list.
// JSON-LD and other non-JS types are started and skipped; module scripts are
// counted and wait for step 3d. At most `MAX_DYNAMIC_SCRIPTS` run per
// document (one console line, then the rest are skipped).
//
// Stylesheet links (3c — `links.rs`) are prepared from the same wrapper: a
// `<link>` made by `document.createElement` is fetched (on a worker, as a
// script is; `net::load_css`, http(s) only) when it is connected as a stylesheet link
// with an `href`, and again when its `href` / `rel` changes while it is
// connected; its sheet becomes active in a task, which fires `load` /
// `error`. Moving a link whose sheet is already active does nothing.
// `media` / `disabled` changes need no hook: the composed sheet reads the
// attributes. At most `links::MAX_DYNAMIC_LINKS` fetches per document.
//
// The custom element reactions (`custom_elements.rs`, registered after this
// one) wrap these wrappers in turn. A new DOM-inserting JS method must be
// added to both lists (AGENTS.md). With no fresh script around the wrapper
// costs one Map size check per call.

use super::util::Text;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::mpsc;

use rquickjs::{Ctx, Result, prelude::Func};

use super::console::{self, ConsoleBuffer, ScriptSources};
use super::links::{self, LinkTask, SharedLinkSheets};
use super::wake::WakeSlot;
use crate::async_runtime::Line;
use crate::dom::{Document, NodeId, NodeType};
use crate::net;

/// Dynamic scripts one document may run (compat round 5 공통 규칙 — a
/// script that inserts scripts forever stops here).
pub(crate) const MAX_DYNAMIC_SCRIPTS: usize = 2_000;

/// A fetched (or failed) external dynamic script waiting for its task.
pub(super) struct ScriptTask {
    pub(super) node: NodeId,
    /// The `src` value as written — the label errors are located by, like a
    /// parser-inserted external script's.
    pub(super) label: String,
    /// Ready `None` = the fetch failed or the URL isn't http(s): `error`.
    pub(super) body: Body,
    /// A module script (round 5 3d): run through the module loader.
    /// `label` is then the absolute URL (external) or `{doc}#dynamic-n`.
    pub(super) module: bool,
    /// It has a `src` (only `load` / `error` for those; an inline module
    /// still gets `error` when its imports fail).
    pub(super) external: bool,
}

/// The text of an inserted script or sheet: there already, or still
/// downloading on a worker (compat round 7 4b).
pub(super) enum Body {
    Ready(Option<String>),
    Fetching {
        receiver: mpsc::Receiver<std::result::Result<String, net::NetworkError>>,
        /// What came back, once [`Self::arrived`] saw it.
        arrived: Option<std::result::Result<String, net::NetworkError>>,
        /// `[script]` / `[module]` — the stderr line a failure prints.
        tag: &'static str,
        shown: String,
    },
}

impl Body {
    /// Start downloading `url` with `load` on a worker of `line`.
    fn fetch(
        line: &Line,
        url: net::Url,
        tag: &'static str,
        load: fn(&net::Url) -> std::result::Result<String, net::NetworkError>,
        wake: WakeSlot,
    ) -> Self {
        let shown = super::error_location::display_url(&url.to_string());
        let (sender, receiver) = mpsc::channel();
        line.run(move || {
            let _ = sender.send(load(&url));
            wake.ring();
        });
        Body::Fetching {
            receiver,
            arrived: None,
            tag,
            shown,
        }
    }

    /// Whether the body is here (or the download is over), without
    /// waiting.
    pub(super) fn arrived(&mut self) -> bool {
        match self {
            Body::Ready(_) => true,
            Body::Fetching {
                receiver, arrived, ..
            } => {
                if arrived.is_none() {
                    match receiver.try_recv() {
                        Ok(result) => *arrived = Some(result),
                        Err(mpsc::TryRecvError::Empty) => return false,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            *arrived = Some(Err(net::NetworkError::Io(
                                "download worker went away".into(),
                            )));
                        }
                    }
                }
                true
            }
        }
    }

    /// The text, if it is in ([`Self::arrived`] saw it) and no failure.
    pub(super) fn text(&self) -> Option<&str> {
        match self {
            Body::Ready(text) => text.as_deref(),
            Body::Fetching { arrived, .. } => arrived.as_ref()?.as_deref().ok(),
        }
    }

    /// The body, waiting for the download if it is still running; a
    /// failure prints its line (and the D11 console line for a timeout).
    pub(super) fn wait(self, console: &ConsoleBuffer) -> Option<String> {
        match self {
            Body::Ready(body) => body,
            Body::Fetching {
                receiver,
                arrived,
                tag,
                shown,
            } => match arrived.or_else(|| receiver.recv().ok()) {
                Some(Ok(body)) => Some(body),
                Some(Err(err)) => {
                    page_log!("{tag} {shown}: {err:?}");
                    note_timeout(console, &shown, &err);
                    None
                }
                None => None,
            },
        }
    }
}

/// One document's dynamic script state (lives in its `JsRuntime`).
#[derive(Default)]
pub(super) struct DynamicScripts {
    tasks: VecDeque<ScriptTask>,
    line: Line,
    next_inline: usize,
    started: usize,
    cap_reported: bool,
}

impl DynamicScripts {
    /// The tasks queued so far, oldest first (tasks queued while they run
    /// wait for the next turn of the drain loop).
    pub(super) fn take_tasks(&mut self) -> Vec<ScriptTask> {
        self.tasks.drain(..).collect()
    }

    pub(super) fn has_tasks(&self) -> bool {
        !self.tasks.is_empty()
    }

    /// Put tasks back at the front, in order (their downloads are still
    /// running — compat round 7 4b).
    pub(super) fn requeue_front(&mut self, tasks: Vec<ScriptTask>) {
        for task in tasks.into_iter().rev() {
            self.tasks.push_front(task);
        }
    }
}

pub(super) type SharedDynamicScripts = Rc<RefCell<DynamicScripts>>;

/// What the wrapper does with a fresh connected script (mirrored in the
/// boot below).
const NOT_STARTED: i32 = -1;
const STARTED: i32 = 0;
const RUN_INLINE: i32 = 1;

/// `<script>` and `<link>` elements in the subtrees of the connected ones
/// of `roots` (roots included), tree order.
fn connected_scripts(document: &Document, roots: &[u32]) -> Vec<u32> {
    let mut out = Vec::new();
    for &root in roots {
        let root = NodeId::from_raw(root);
        if !connected(document, root) {
            continue;
        }
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            let Some(node) = document.get(id) else {
                continue;
            };
            if let NodeType::Element(element) = &node.node_type {
                if element.tag_name.eq_ignore_ascii_case("script")
                    || element.tag_name.eq_ignore_ascii_case("link")
                {
                    out.push(id.raw());
                }
                stack.extend(node.children.iter().rev().copied());
            }
        }
    }
    out
}

/// Whether `id` is in the document: its shadow-including root is a root
/// (compat round 6 4a — a shadow tree of a connected host is connected).
fn connected(document: &Document, id: NodeId) -> bool {
    document.is_connected(id)
}

/// Everything preparing a script or a link needs (the runtime's shared
/// handles — `JsRuntime::with_session` builds it).
#[derive(Clone)]
pub(super) struct Env {
    pub(super) dom: Rc<RefCell<Document>>,
    pub(super) location_url: Rc<RefCell<String>>,
    pub(super) current_script: Rc<Cell<Option<u32>>>,
    pub(super) sources: ScriptSources,
    pub(super) console: ConsoleBuffer,
    pub(super) dynamic: SharedDynamicScripts,
    pub(super) links: SharedLinkSheets,
    pub(super) modules: super::modules::SharedModuleHost,
    pub(super) wake: WakeSlot,
}

/// Prepare a connected, not-yet-started script made by a page script (HTML
/// "prepare the script element"): `NOT_STARTED` (no `src`, no text — stays
/// eligible), `STARTED` (nothing more to do now: not JS, a module, over the
/// cap, or an external one fetched and queued) or `RUN_INLINE`.
fn prepare(ctx: &Ctx<'_>, env: &Env, id: NodeId) -> i32 {
    let (src, type_attr, nomodule) = {
        let document = env.dom.borrow();
        let Some(element) = document.element_data(id) else {
            return NOT_STARTED;
        };
        let src = element.attributes.get("src").cloned();
        if src.is_none() && !crate::state::has_script_text(&document, id) {
            return NOT_STARTED;
        }
        (
            src,
            element.attributes.get("type").cloned(),
            element.attributes.contains_key("nomodule"),
        )
    };
    let classic = crate::state::is_classic_script_type(type_attr.as_deref());
    let module = crate::state::is_module_script_type(type_attr.as_deref());
    if crate::state::is_import_map_type(type_attr.as_deref()) {
        // An inserted import map merges (round 5 3d — HTML today); one with
        // `src` is not a thing.
        if src.is_none() {
            let text = script_text(env, id);
            let document_url = env.location_url.borrow().clone();
            super::modules::register_import_map(ctx, &env.modules, &text, &document_url);
        }
        return STARTED;
    }
    if !classic && !module {
        return STARTED;
    }
    // Modules run (3d), so a classic `nomodule` script never does (HTML
    // "prepare the script element").
    if classic && nomodule {
        return STARTED;
    }
    super::survey::note_dynamic_script();
    {
        let mut dynamic = env.dynamic.borrow_mut();
        if dynamic.started >= MAX_DYNAMIC_SCRIPTS {
            if !dynamic.cap_reported {
                dynamic.cap_reported = true;
                drop(dynamic);
                let text = format!(
                    "more than {MAX_DYNAMIC_SCRIPTS} dynamically inserted scripts in this document; the rest are skipped"
                );
                page_log!("[console.warn] {text}");
                console::push(&env.console, "warn", text);
            }
            return STARTED;
        }
        dynamic.started += 1;
    }
    let document_url = env.location_url.borrow().clone();
    if module {
        // A module runs in a task, once its graph is fetched: the entry here
        // like a classic one, MIME-checked, and its imports when that is in
        // (`ModuleHost::is_graph_in`), or by the module loader when the task
        // that waits for it imports it.
        let task = match src {
            Some(src) => {
                let url = super::util::resolve_against_document(&document_url, src.trim());
                let body = match net::Url::parse(&url) {
                    Ok(parsed) if !src.trim().is_empty() => Body::fetch(
                        &env.dynamic.borrow().line,
                        parsed,
                        "[module]",
                        net::load_module_script,
                        env.wake.clone(),
                    ),
                    _ => Body::Ready(None),
                };
                ScriptTask {
                    node: id,
                    label: url,
                    body,
                    module: true,
                    external: true,
                }
            }
            None => ScriptTask {
                node: id,
                label: next_dynamic_label(env),
                body: Body::Ready(Some(script_text(env, id))),
                module: true,
                external: false,
            },
        };
        env.dynamic.borrow_mut().tasks.push_back(task);
        return STARTED;
    }
    let Some(src) = src else {
        return RUN_INLINE;
    };
    // A `data:` one (10차 고침 묶음) is there already — labelled like an
    // inline one, as its URL can be megabytes long.
    let (label, body) = match crate::state::data_script_body(&src) {
        Some(body) => (next_dynamic_label(env), Body::Ready(body)),
        None => {
            let line = &env.dynamic.borrow().line;
            let body = fetch_script(line, &document_url, &src, env.wake.clone());
            (src, body)
        }
    };
    env.dynamic.borrow_mut().tasks.push_back(ScriptTask {
        node: id,
        label,
        body,
        module: false,
        external: true,
    });
    STARTED
}

/// One console line when the engine gave up on a slow subresource (D11) —
/// otherwise the page just sees an `error` event, as for any failure.
pub(super) fn note_timeout(console: &console::ConsoleBuffer, shown: &str, err: &net::NetworkError) {
    if net::is_timeout(err) {
        let text = format!(
            "{shown}: no response within the engine's limit ({} s to connect, {} s in all); treated as a network error",
            net::ENGINE_CONNECT_TIMEOUT.as_secs(),
            net::ENGINE_TOTAL_TIMEOUT.as_secs()
        );
        page_log!("[console.warn] {text}");
        console::push(console, "warn", text);
    }
}

/// A script element's text (its direct Text children).
fn script_text(env: &Env, id: NodeId) -> String {
    let document = env.dom.borrow();
    let mut text = String::new();
    if let Some(node) = document.get(id) {
        for &child in &node.children {
            if let Some(NodeType::Text(t)) = document.get(child).map(|n| &n.node_type) {
                text.push_str(t);
            }
        }
    }
    text
}

/// The next `{document}#dynamic-{n}` label.
fn next_dynamic_label(env: &Env) -> String {
    let mut dynamic = env.dynamic.borrow_mut();
    let n = dynamic.next_inline;
    dynamic.next_inline += 1;
    let page = super::error_location::display_url(&env.location_url.borrow());
    format!("{page}#dynamic-{n}")
}

/// The body of `src` resolved against the document, downloading on a
/// worker — or ready `None`: an empty `src`, a URL that isn't http(s)
/// (`blob:` / `javascript:` never run — compat round 5 보안; a `data:` one
/// never gets here, `prepare` reads it);
/// a failed or non-200 fetch is `None` when the task waits for it. The
/// same cache as every other subresource.
fn fetch_script(line: &Line, document_url: &str, src: &str, wake: WakeSlot) -> Body {
    let src = src.trim();
    if src.is_empty() {
        return Body::Ready(None);
    }
    let url = super::util::resolve_against_document(document_url, src);
    match net::Url::parse(&url) {
        Ok(url) => Body::fetch(line, url, "[script]", net::load_script, wake),
        Err(_) => Body::Ready(None),
    }
}

/// Prepare a stylesheet `<link>` a page script connected, or whose `href` /
/// `rel` it changed while connected (3c): `NOT_STARTED` (not connected,
/// not a stylesheet link, no `href` — a later change may start it) or
/// `STARTED` (fetched and queued, already active from that URL, or over
/// the cap).
fn prepare_link(env: &Env, id: NodeId) -> i32 {
    let href = {
        let document = env.dom.borrow();
        let Some(element) = document.element_data(id) else {
            return NOT_STARTED;
        };
        if !element.tag_name.eq_ignore_ascii_case("link")
            || !links::is_stylesheet_rel(element.attributes.get("rel"))
            || !connected(&document, id)
        {
            return NOT_STARTED;
        }
        match element.attributes.get("href").map(|h| h.trim()) {
            Some(h) if !h.is_empty() => h.to_string(),
            _ => return NOT_STARTED,
        }
    };
    let document_url = env.location_url.borrow().clone();
    let url = super::util::resolve_against_document(&document_url, &href);
    if env
        .links
        .borrow()
        .sheet(id)
        .is_some_and(|sheet| sheet.url == url)
    {
        return STARTED;
    }
    if let Err(first) = env.links.borrow_mut().start_fetch() {
        if first {
            let text = format!(
                "more than {} dynamically inserted style sheets in this document; the rest are skipped",
                links::MAX_DYNAMIC_LINKS
            );
            page_log!("[console.warn] {text}");
            console::push(&env.console, "warn", text);
        }
        return STARTED;
    }
    // http(s) only, like a script (`net::load_css`: a non-200 answer or one
    // that isn't `text/css` is no sheet).
    let css = match net::Url::parse(&url) {
        Ok(url) => {
            let line = &env.links.borrow().line;
            Body::fetch(line, url, "[css]", net::load_css, env.wake.clone())
        }
        Err(_) => Body::Ready(None),
    };
    env.links.borrow_mut().push_task(LinkTask {
        node: id,
        href,
        url,
        css,
    });
    STARTED
}

/// The URL of the sheet `link.sheet` shows: an active sheet of a connected
/// stylesheet link, else `None` (`null`).
fn link_sheet_url(env: &Env, id: NodeId) -> Option<String> {
    let document = env.dom.borrow();
    let element = document.element_data(id)?;
    if !element.tag_name.eq_ignore_ascii_case("link")
        || !links::is_stylesheet_rel(element.attributes.get("rel"))
        || !connected(&document, id)
    {
        return None;
    }
    env.links.borrow().sheet(id).map(|sheet| sheet.url.clone())
}

/// The node, and its sheet text, of a `<style>` (the CSSOM hooks' target).
fn style_target(env: &Env, id: u32) -> Option<(NodeId, String)> {
    let id = NodeId::from_raw(id);
    let document = env.dom.borrow();
    document
        .element_data(id)
        .is_some_and(|e| e.tag_name.eq_ignore_ascii_case("style"))
        .then(|| (id, super::cssom::style_text(&document, id)))
}

/// A CSSOM edit changed what the cascade reads: restyle (every
/// revision-keyed cache sees it — links.rs).
#[track_caller]
fn touch(env: &Env) {
    env.dom.borrow_mut().touch();
}

/// Whether `style.sheet` is a sheet: a connected `<style>` (in a shadow
/// tree too — that sheet just isn't in `document.styleSheets`).
fn style_has_sheet(env: &Env, id: NodeId) -> bool {
    let document = env.dom.borrow();
    document
        .element_data(id)
        .is_some_and(|e| e.tag_name.eq_ignore_ascii_case("style"))
        && connected(&document, id)
}

/// The owner nodes of `document.styleSheets` in tree order (compat round 7
/// 2f): every `<style>` in the document tree, and every link `link.sheet`
/// shows (`link_sheet_url`). The walk is `sheet_list::sources`' — shadow
/// trees and `<template>` contents are outside it — except that an empty
/// `<style>` counts (it has a sheet with no rules; the cascade skips it)
/// and a link keeps its sheet while it has `disabled` (`sheet.disabled`
/// reads true), so the list and `link.sheet` agree.
fn style_sheet_owners(env: &Env) -> Vec<u32> {
    let document = env.dom.borrow();
    let links = env.links.borrow();
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        let NodeType::Element(element) = &node.node_type else {
            continue;
        };
        if element.tag_name.eq_ignore_ascii_case("style") {
            out.push(id.raw());
            continue;
        }
        if element.tag_name.eq_ignore_ascii_case("link")
            && links::is_stylesheet_rel(element.attributes.get("rel"))
            && links.sheet(id).is_some()
        {
            out.push(id.raw());
        }
        stack.extend(node.children.iter().rev().copied());
    }
    out
}

/// Run a prepared inline dynamic script now, in this context (see the
/// header). An exception comes back to the JS caller, which reports it.
fn run_inline(ctx: &Ctx<'_>, env: &Env, id: NodeId) -> Result<()> {
    let source = script_text(env, id);
    let label = next_dynamic_label(env);
    env.sources
        .borrow_mut()
        .insert(label.clone(), Rc::from(source.as_str()));
    let mut options = super::classic_script_options();
    options.filename = Some(label.clone());
    let previous = env.current_script.get();
    env.current_script.set(Some(id.raw()));
    super::survey::enter_script(&label);
    let result = ctx.eval_with_options::<(), _>(source.into_bytes(), options);
    super::survey::leave_script();
    env.current_script.set(previous);
    if result.is_ok() {
        super::survey::note_dynamic_completed();
    } else {
        // The JS caller reports it (`insertion_boot.js`) after this run
        // has ended — round 6 P2 attributes that report here.
        super::survey::note_failed_inline(&label);
    }
    result
}

pub(super) fn register_insertion(ctx: &Ctx<'_>, env: Env) -> Result<()> {
    let globals = ctx.globals();
    let dom_g = env.dom.clone();
    globals.set(
        "__mb_insertion_scripts",
        Func::from(move |roots: Vec<u32>| -> Vec<u32> {
            connected_scripts(&dom_g.borrow(), &roots)
        }),
    )?;
    let env_g = env.clone();
    globals.set(
        "__mb_insertion_prepare",
        Func::from(move |ctx: Ctx<'_>, id: u32| -> i32 {
            prepare(&ctx, &env_g, NodeId::from_raw(id))
        }),
    )?;
    let env_l = env.clone();
    globals.set(
        "__mb_insertion_link_prepare",
        Func::from(move |id: u32| -> i32 { prepare_link(&env_l, NodeId::from_raw(id)) }),
    )?;
    let env_s = env.clone();
    globals.set(
        "__mb_insertion_link_sheet",
        Func::from(move |id: u32| -> Option<String> {
            link_sheet_url(&env_s, NodeId::from_raw(id))
        }),
    )?;
    let env_o = env.clone();
    globals.set(
        "__mb_insertion_sheet_owners",
        Func::from(move || -> Vec<u32> { style_sheet_owners(&env_o) }),
    )?;
    let env_c = env.clone();
    globals.set(
        "__mb_cssom_length",
        Func::from(move |id: u32| -> u32 {
            style_target(&env_c, id).map_or(0, |(node, text)| {
                env_c.links.borrow_mut().cssom.len(node, text) as u32
            })
        }),
    )?;
    let env_c = env.clone();
    globals.set(
        "__mb_cssom_rule",
        Func::from(move |id: u32, index: u32| -> Option<String> {
            let (node, text) = style_target(&env_c, id)?;
            env_c
                .links
                .borrow_mut()
                .cssom
                .rule(node, text, index as usize)
        }),
    )?;
    let env_c = env.clone();
    globals.set(
        "__mb_cssom_insert",
        Func::from(move |id: u32, Text(rule): Text, index: u32| -> i32 {
            let Some((node, text)) = style_target(&env_c, id) else {
                return super::cssom::EditError::Syntax.code();
            };
            let result = env_c
                .links
                .borrow_mut()
                .cssom
                .insert(node, text, &rule, index as usize);
            match result {
                Ok(at) => {
                    touch(&env_c);
                    at as i32
                }
                Err(err) => err.code(),
            }
        }),
    )?;
    // A constructed sheet's `insertRule` (4h): `rule` as exactly one rule,
    // else null (the `<style>` check, `CssomSheets::insert`).
    globals.set(
        "__mb_cssom_one_rule",
        Func::from(|Text(rule): Text| -> Option<String> {
            let mut parsed = super::cssom::split_rules(&rule);
            (parsed.len() == 1).then(|| parsed.remove(0))
        }),
    )?;
    let env_c = env.clone();
    globals.set(
        "__mb_cssom_delete",
        Func::from(move |id: u32, index: u32| -> i32 {
            let Some((node, text)) = style_target(&env_c, id) else {
                return super::cssom::EditError::IndexSize.code();
            };
            let result = env_c
                .links
                .borrow_mut()
                .cssom
                .delete(node, text, index as usize);
            match result {
                Ok(()) => {
                    touch(&env_c);
                    0
                }
                Err(err) => err.code(),
            }
        }),
    )?;
    let env_t = env.clone();
    globals.set(
        "__mb_insertion_style_sheet",
        Func::from(move |id: u32| -> bool { style_has_sheet(&env_t, NodeId::from_raw(id)) }),
    )?;
    globals.set(
        "__mb_insertion_run_inline",
        Func::from(move |ctx: Ctx<'_>, id: u32| -> Result<()> {
            run_inline(&ctx, &env, NodeId::from_raw(id))
        }),
    )?;
    ctx.eval::<(), _>(INSERTION_BOOT)
}

const INSERTION_BOOT: &str = include_str!("boot/insertion_boot.js");
