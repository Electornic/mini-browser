// The always-on script insertion wrapper (compat round 5 step 0 P1 —
// docs/compat-round5.md "P1"; step 3b adds script preparation to it).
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
//     before setting "already started" — a later insertion may start it);
//   * started once: moving it again does nothing.
// Today preparing only counts JS-type ones (classic MIME or `module`;
// JSON-LD and templates are started and skipped) for the probe's ③
// `js_dynamic_*` (`js::survey`). Nothing runs: step 3b runs them here.
//
// The custom element reactions (`custom_elements.rs`, registered after this
// one) wrap these wrappers in turn. A new DOM-inserting JS method must be
// added to both lists (AGENTS.md). With no fresh script around the wrapper
// costs one Map size check per call.

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use crate::dom::{Document, NodeId, NodeType};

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

/// Prepare a connected, not-yet-started script made by a page script:
/// `false` = not started (no `src`, no text — stays eligible), `true` =
/// started now (counted when it is a JS type).
fn prepare(document: &Document, id: NodeId) -> bool {
    let Some(element) = document.element_data(id) else {
        return false;
    };
    if !element.attributes.contains_key("src") && !crate::state::has_script_text(document, id) {
        return false;
    }
    let type_attr = element.attributes.get("type").map(String::as_str);
    if crate::state::is_classic_script_type(type_attr)
        || crate::state::is_module_script_type(type_attr)
    {
        super::survey::note_dynamic_script();
    }
    true
}

pub(super) fn register_insertion(ctx: &Ctx<'_>, dom: Rc<RefCell<Document>>) -> Result<()> {
    let globals = ctx.globals();
    let dom_g = dom.clone();
    globals.set(
        "__mb_insertion_scripts",
        Func::from(move |roots: Vec<u32>| -> Vec<u32> {
            connected_scripts(&dom_g.borrow(), &roots)
        }),
    )?;
    let dom_g = dom;
    globals.set(
        "__mb_insertion_prepare",
        Func::from(move |id: u32| -> bool { prepare(&dom_g.borrow(), NodeId::from_raw(id)) }),
    )?;
    ctx.eval::<(), _>(INSERTION_BOOT)
}

const INSERTION_BOOT: &str = r#"
(function () {
    var scriptsUnder = globalThis.__mb_insertion_scripts;
    var prepareHook = globalThis.__mb_insertion_prepare;
    delete globalThis.__mb_insertion_scripts;
    delete globalThis.__mb_insertion_prepare;
    var apply = Function.prototype.call.bind(Function.prototype.apply);
    var push = Array.prototype.push;
    var MapCtor = Map;
    var mapHas = Map.prototype.has, mapSet = Map.prototype.set, mapDelete = Map.prototype.delete;
    var sizeGet = Object.getOwnPropertyDescriptor(Map.prototype, 'size').get;
    var StringCtor = String;
    var toLower = String.prototype.toLowerCase;

    // Scripts made by createElement[NS] and not started yet.
    var fresh = new MapCtor();
    function markIfScript(el, tag) {
        if (el && typeof el._nodeId === 'number' && apply(toLower, StringCtor(tag), []) === 'script') {
            apply(mapSet, fresh, [el._nodeId, true]);
        }
        return el;
    }
    var doc = globalThis.document;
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
            if (prepareHook(id)) apply(mapDelete, fresh, [id]);
        }
    }
    function wrap(proto, name, nodesOf) {
        var orig = proto && proto[name];
        if (typeof orig !== 'function') return;
        proto[name] = function () {
            if (apply(sizeGet, fresh, []) === 0) return apply(orig, this, arguments);
            var ids = idsOf(nodesOf(arguments));
            var result = apply(orig, this, arguments);
            settle(ids);
            return result;
        };
    }
    function first(a) { return [a[0]]; }
    function all(a) { var out = []; for (var i = 0; i < a.length; i++) apply(push, out, [a[i]]); return out; }
    function second(a) { return [a[1]]; }

    var nodeProto = globalThis.HTMLElement.prototype;
    var elementProto = globalThis.Element.prototype;
    var charProto = globalThis.CharacterData && globalThis.CharacterData.prototype;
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
})();
"#;
