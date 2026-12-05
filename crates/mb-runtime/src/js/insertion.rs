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
//   * external: fetched right there (blocking `net::load_script`, the same
//     cache — http(s) only), then run as a task from `drain_pending_jobs`
//     (`JsRuntime::run_script_tasks`), `load` / `error` fired after it. The
//     fetch is blocking, so arrival order = insertion order: one FIFO serves
//     both the async default and the `async = false` "in insertion order"
//     list.
// JSON-LD and other non-JS types are started and skipped; module scripts are
// counted and wait for step 3d. At most `MAX_DYNAMIC_SCRIPTS` run per
// document (one console line, then the rest are skipped).
//
// The custom element reactions (`custom_elements.rs`, registered after this
// one) wrap these wrappers in turn. A new DOM-inserting JS method must be
// added to both lists (AGENTS.md). With no fresh script around the wrapper
// costs one Map size check per call.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use super::console::{self, ConsoleBuffer, ScriptSources};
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
    /// `None` = the fetch failed or the URL isn't http(s): `error`.
    pub(super) body: Option<String>,
}

/// One document's dynamic script state (lives in its `JsRuntime`).
#[derive(Default)]
pub(super) struct DynamicScripts {
    tasks: VecDeque<ScriptTask>,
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
}

pub(super) type SharedDynamicScripts = Rc<RefCell<DynamicScripts>>;

/// What the wrapper does with a fresh connected script (mirrored in the
/// boot below).
const NOT_STARTED: i32 = -1;
const STARTED: i32 = 0;
const RUN_INLINE: i32 = 1;

/// `<script>` elements in the subtrees of the connected ones of `roots`
/// (roots included), tree order.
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
                if element.tag_name.eq_ignore_ascii_case("script") {
                    out.push(id.raw());
                }
                stack.extend(node.children.iter().rev().copied());
            }
        }
    }
    out
}

fn connected(document: &Document, id: NodeId) -> bool {
    let mut cur = id;
    let mut steps = 0usize;
    while let Some(parent) = document.get(cur).and_then(|n| n.parent) {
        cur = parent;
        steps += 1;
        if steps > crate::dom::MAX_DOM_DEPTH * 4 {
            return false;
        }
    }
    document.get(cur).is_some() && document.roots().contains(&cur)
}

/// Everything preparing a script needs.
#[derive(Clone)]
struct Env {
    dom: Rc<RefCell<Document>>,
    location_url: Rc<RefCell<String>>,
    current_script: Rc<Cell<Option<u32>>>,
    sources: ScriptSources,
    console: ConsoleBuffer,
    dynamic: SharedDynamicScripts,
}

/// Prepare a connected, not-yet-started script made by a page script (HTML
/// "prepare the script element"): `NOT_STARTED` (no `src`, no text — stays
/// eligible), `STARTED` (nothing more to do now: not JS, a module, over the
/// cap, or an external one fetched and queued) or `RUN_INLINE`.
fn prepare(env: &Env, id: NodeId) -> i32 {
    let (src, type_attr) = {
        let document = env.dom.borrow();
        let Some(element) = document.element_data(id) else {
            return NOT_STARTED;
        };
        let src = element.attributes.get("src").cloned();
        if src.is_none() && !crate::state::has_script_text(&document, id) {
            return NOT_STARTED;
        }
        (src, element.attributes.get("type").cloned())
    };
    let classic = crate::state::is_classic_script_type(type_attr.as_deref());
    if !classic && !crate::state::is_module_script_type(type_attr.as_deref()) {
        return STARTED;
    }
    super::survey::note_dynamic_script();
    if !classic {
        // Module scripts run from step 3d.
        return STARTED;
    }
    {
        let mut dynamic = env.dynamic.borrow_mut();
        if dynamic.started >= MAX_DYNAMIC_SCRIPTS {
            if !dynamic.cap_reported {
                dynamic.cap_reported = true;
                drop(dynamic);
                let text = format!(
                    "more than {MAX_DYNAMIC_SCRIPTS} dynamically inserted scripts in this document; the rest are skipped"
                );
                eprintln!("[console.warn] {text}");
                console::push(&env.console, "warn", text);
            }
            return STARTED;
        }
        dynamic.started += 1;
    }
    let Some(src) = src else {
        return RUN_INLINE;
    };
    let document_url = env.location_url.borrow().clone();
    let body = fetch_script(&document_url, &src);
    env.dynamic.borrow_mut().tasks.push_back(ScriptTask {
        node: id,
        label: src,
        body,
    });
    STARTED
}

/// The body of `src` resolved against the document, or `None`: an empty
/// `src`, a URL that isn't http(s) (`data:` / `blob:` / `javascript:` never
/// run — compat round 5 보안), a failed or non-200 fetch. Blocking, through
/// the same cache as every other subresource.
fn fetch_script(document_url: &str, src: &str) -> Option<String> {
    let src = src.trim();
    if src.is_empty() {
        return None;
    }
    let url = super::util::resolve_against_document(document_url, src);
    let url = net::Url::parse(&url).ok()?;
    match net::load_script(&url) {
        Ok(body) => Some(body),
        Err(err) => {
            let shown = super::error_location::display_url(&url.to_string());
            eprintln!("[script] {shown}: {err:?}");
            None
        }
    }
}

/// Run a prepared inline dynamic script now, in this context (see the
/// header). An exception comes back to the JS caller, which reports it.
fn run_inline(ctx: &Ctx<'_>, env: &Env, id: NodeId) -> Result<()> {
    let source = {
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
    };
    let label = {
        let mut dynamic = env.dynamic.borrow_mut();
        let n = dynamic.next_inline;
        dynamic.next_inline += 1;
        let page = super::error_location::display_url(&env.location_url.borrow());
        format!("{page}#dynamic-{n}")
    };
    env.sources
        .borrow_mut()
        .insert(label.clone(), Rc::from(source.as_str()));
    let mut options = super::classic_script_options();
    options.filename = Some(label);
    let previous = env.current_script.get();
    env.current_script.set(Some(id.raw()));
    let result = ctx.eval_with_options::<(), _>(source.into_bytes(), options);
    env.current_script.set(previous);
    if result.is_ok() {
        super::survey::note_dynamic_completed();
    }
    result
}

pub(super) fn register_insertion(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    location_url: Rc<RefCell<String>>,
    current_script: Rc<Cell<Option<u32>>>,
    sources: ScriptSources,
    console: ConsoleBuffer,
    dynamic: SharedDynamicScripts,
) -> Result<()> {
    let env = Env {
        dom,
        location_url,
        current_script,
        sources,
        console,
        dynamic,
    };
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
        Func::from(move |id: u32| -> i32 { prepare(&env_g, NodeId::from_raw(id)) }),
    )?;
    globals.set(
        "__mb_insertion_run_inline",
        Func::from(move |ctx: Ctx<'_>, id: u32| -> Result<()> {
            run_inline(&ctx, &env, NodeId::from_raw(id))
        }),
    )?;
    ctx.eval::<(), _>(INSERTION_BOOT)
}

const INSERTION_BOOT: &str = r#"
(function () {
    var g = globalThis;
    function take(name) { var f = g[name]; delete g[name]; return f; }
    var scriptsUnder = take('__mb_insertion_scripts');
    var prepareHook = take('__mb_insertion_prepare');
    var runInline = take('__mb_insertion_run_inline');
    var fireResource = take('__mb_fire_resource_event');
    var reportError = g.__mb_report_error;
    var getAttr = g.__mb_elem_get_attribute;
    var setAttr = g.__mb_elem_set_attribute;
    var removeAttr = g.__mb_elem_remove_attribute;
    var NOT_STARTED = -1, RUN_INLINE = 1;
    var apply = Function.prototype.call.bind(Function.prototype.apply);
    var push = Array.prototype.push;
    var MapCtor = Map;
    var mapHas = Map.prototype.has, mapSet = Map.prototype.set, mapDelete = Map.prototype.delete;
    var sizeGet = Object.getOwnPropertyDescriptor(Map.prototype, 'size').get;
    var defineProperty = Object.defineProperty;
    var getOwnDescriptor = Object.getOwnPropertyDescriptor;
    var StringCtor = String;
    var toLower = String.prototype.toLowerCase;

    // Scripts made by createElement[NS] and not started yet.
    var fresh = new MapCtor();
    // HTML's "force async" flag: set on a script made by a page script,
    // cleared once the page sets `async` itself.
    var forceAsync = new MapCtor();
    function markIfScript(el, tag) {
        if (el && typeof el._nodeId === 'number' && apply(toLower, StringCtor(tag), []) === 'script') {
            apply(mapSet, fresh, [el._nodeId, true]);
            apply(mapSet, forceAsync, [el._nodeId, true]);
        }
        return el;
    }
    var doc = g.document;
    var nativeCreate = doc.createElement;
    doc.createElement = function (tag) {
        return markIfScript(apply(nativeCreate, this, arguments), tag);
    };
    var nativeCreateNS = doc.createElementNS;
    if (typeof nativeCreateNS === 'function') {
        doc.createElementNS = function (ns, qualified) {
            var el = apply(nativeCreateNS, this, arguments);
            return ns === 'http://www.w3.org/1999/xhtml' ? markIfScript(el, qualified) : el;
        };
    }

    // Node ids the call may connect, taken before it runs (a fragment is
    // emptied by the insertion).
    function idsOf(nodes) {
        var out = [];
        for (var i = 0; i < nodes.length; i++) {
            var n = nodes[i];
            if (!n) continue;
            if (n._isFragment) {
                var kids = n._fragmentChildren;
                for (var k = 0; k < kids.length; k++) {
                    if (kids[k] && typeof kids[k]._nodeId === 'number') apply(push, out, [kids[k]._nodeId]);
                }
            } else if (typeof n._nodeId === 'number') {
                apply(push, out, [n._nodeId]);
            }
        }
        return out;
    }
    function settle(ids) {
        if (!ids.length) return;
        var scripts = scriptsUnder(ids);
        for (var i = 0; i < scripts.length; i++) {
            var id = scripts[i];
            if (!apply(mapHas, fresh, [id])) continue;
            var code = prepareHook(id);
            if (code === NOT_STARTED) continue;
            apply(mapDelete, fresh, [id]);
            if (code === RUN_INLINE) {
                try { runInline(id); } catch (err) { reportError('script', err); }
            }
        }
    }
    // A fresh script whose own children / `src` a call changes.
    function freshSelf(node) {
        if (apply(sizeGet, fresh, []) === 0) return -1;
        return node && typeof node._nodeId === 'number' && apply(mapHas, fresh, [node._nodeId])
            ? node._nodeId : -1;
    }
    function wrap(proto, name, nodesOf) {
        var orig = proto && proto[name];
        if (typeof orig !== 'function') return;
        proto[name] = function () {
            if (apply(sizeGet, fresh, []) === 0) return apply(orig, this, arguments);
            var ids = idsOf(nodesOf(arguments));
            var self = freshSelf(this);
            if (self !== -1) apply(push, ids, [self]);
            var result = apply(orig, this, arguments);
            settle(ids);
            return result;
        };
    }
    function first(a) { return [a[0]]; }
    function all(a) { var out = []; for (var i = 0; i < a.length; i++) apply(push, out, [a[i]]); return out; }
    function second(a) { return [a[1]]; }
    // A setter whose change may start the fresh script it is set on.
    function wrapSetter(proto, name) {
        var d = getOwnDescriptor(proto, name);
        if (!d || typeof d.set !== 'function') return;
        var origSet = d.set;
        defineProperty(proto, name, {
            get: d.get,
            set: function (v) {
                var self = freshSelf(this);
                apply(origSet, this, [v]);
                if (self !== -1) settle([self]);
            },
            configurable: true, enumerable: d.enumerable,
        });
    }

    var nodeProto = g.HTMLElement.prototype;
    var elementProto = g.Element.prototype;
    var charProto = g.CharacterData && g.CharacterData.prototype;
    wrap(nodeProto, 'appendChild', first);
    wrap(nodeProto, 'insertBefore', first);
    wrap(nodeProto, 'replaceChild', first);
    var childNode = ['before', 'after', 'replaceWith'];
    for (var c = 0; c < childNode.length; c++) {
        wrap(elementProto, childNode[c], all);
        wrap(charProto, childNode[c], all);
    }
    wrap(elementProto, 'append', all);
    wrap(elementProto, 'prepend', all);
    wrap(elementProto, 'insertAdjacentElement', second);
    wrapSetter(nodeProto, 'textContent');
    wrapSetter(nodeProto, 'innerHTML');
    wrapSetter(nodeProto, 'src');
    var nativeSetAttribute = nodeProto.setAttribute;
    nodeProto.setAttribute = function (name) {
        var self = freshSelf(this);
        var result = apply(nativeSetAttribute, this, arguments);
        if (self !== -1 && apply(toLower, StringCtor(name), []) === 'src') settle([self]);
        return result;
    };

    // HTMLScriptElement members (the `SCRIPT` row of `element.rs` protoFor).
    var scriptProto = g.HTMLScriptElement && g.HTMLScriptElement.prototype;
    if (scriptProto) {
        defineProperty(scriptProto, 'text', {
            get: function () { return this.textContent; },
            set: function (v) { this.textContent = v; },
            configurable: true, enumerable: true,
        });
        defineProperty(scriptProto, 'async', {
            get: function () {
                return getAttr(this._nodeId, 'async') != null
                    || apply(mapHas, forceAsync, [this._nodeId]);
            },
            set: function (v) {
                apply(mapDelete, forceAsync, [this._nodeId]);
                if (v) setAttr(this._nodeId, 'async', '');
                else removeAttr(this._nodeId, 'async');
            },
            configurable: true, enumerable: true,
        });
        defineProperty(scriptProto, 'defer', {
            get: function () { return getAttr(this._nodeId, 'defer') != null; },
            set: function (v) {
                if (v) setAttr(this._nodeId, 'defer', '');
                else removeAttr(this._nodeId, 'defer');
            },
            configurable: true, enumerable: true,
        });
    }

    // An external dynamic script's task ended (`JsRuntime::run_script_tasks`):
    // `load` when it was fetched (even if it threw), else `error`.
    defineProperty(g, '__mb_script_settled', {
        value: function (id, ok) { fireResource(id, ok ? 'load' : 'error'); },
        enumerable: false,
    });
})();
"#;
