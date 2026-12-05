// Compat round 4 step 2a — the small lookup / manipulation surface classic
// scripts expect (docs/compat-round4.md "2단계"): live `getElementsBy*`
// on `document` and `Element`, `remove()` / `before` / `after` /
// `replaceWith` / `append` / `prepend` / `insertAdjacent*`,
// `getClientRects`, `document.createEvent`, `document.currentScript`,
// `document.implementation.createHTMLDocument`.
//
// Same shape as `element.rs`: flat `__mb_*` Rust hooks taking primitives,
// assembled into prototype members by a JS bootstrap. Every tree change
// goes through the existing element hooks (`appendChild` / `insertBefore`
// / `removeChild` — the round-3 R3 path with the cycle and depth checks);
// the one new Rust mutation entry is the fragment parse for
// `insertAdjacentHTML`, which parses at the context's depth like the
// `innerHTML` setter. The bootstrap binds the built-ins and hooks it uses
// once (compat round 3 K3/K4).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rquickjs::{Ctx, Exception, Result, prelude::Func};

use super::element::{stale_node, tree_error};
use crate::dom::{Document, MAX_DOM_DEPTH, NodeId, NodeType, TreeError};
use crate::html;

/// What a live collection selects (`__mb_collect`'s `kind`).
const BY_TAG: u32 = 0;
const BY_CLASS: u32 = 1;
const BY_NAME: u32 = 2;

/// Hooks the event bootstrap captures (registered before `event.rs`).
pub(super) fn register_event_path_hooks(ctx: &Ctx<'_>, dom: Rc<RefCell<Document>>) -> Result<()> {
    let globals = ctx.globals();

    // The target-first chain of a node and its ancestors (the event path
    // before document / window).
    let dom_g = dom.clone();
    globals.set(
        "__mb_event_path",
        Func::from(move |id: u32| -> Vec<u32> {
            let document = dom_g.borrow();
            let mut chain = Vec::new();
            let mut cur = Some(NodeId::from_raw(id));
            while let Some(node) = cur {
                let Some(data) = document.get(node) else {
                    break;
                };
                chain.push(node.raw());
                cur = data.parent;
            }
            chain
        }),
    )?;

    // Whether `id` is one of the document's top-level nodes — the end of
    // a connected node's ancestor chain.
    globals.set(
        "__mb_node_connected",
        Func::from(move |id: u32| -> bool { dom.borrow().roots().contains(&NodeId::from_raw(id)) }),
    )?;
    Ok(())
}

pub(super) fn register_dom_api(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    current_script: Rc<Cell<Option<u32>>>,
) -> Result<()> {
    let globals = ctx.globals();

    // Live collections: the ids a collection holds right now, in tree
    // order. `root` = None is the document (top-level nodes included);
    // Some(id) is that element's descendants (the element excluded).
    let dom_g = dom.clone();
    globals.set(
        "__mb_collect",
        Func::from(
            move |kind: u32, root: Option<u32>, arg: String| -> Vec<u32> {
                let document = dom_g.borrow();
                collect(&document, kind, root.map(NodeId::from_raw), &arg)
                    .into_iter()
                    .map(NodeId::raw)
                    .collect()
            },
        ),
    )?;

    // Cache keys for the collections: a tag-name collection changes only
    // with the tree's shape; class / name collections with attributes too.
    let dom_g = dom.clone();
    globals.set(
        "__mb_tree_revision",
        Func::from(move || -> f64 { dom_g.borrow().tree_revision() as f64 }),
    )?;
    let dom_g = dom.clone();
    globals.set(
        "__mb_doc_revision",
        Func::from(move || -> f64 { dom_g.borrow().revision() as f64 }),
    )?;

    let dom_g = dom.clone();
    globals.set(
        "__mb_doc_roots",
        Func::from(move || -> Vec<u32> {
            dom_g.borrow().roots().iter().map(|n| n.raw()).collect()
        }),
    )?;

    // `insertAdjacentHTML`: parse `html` as children of `context` (the
    // element itself, or its parent for beforebegin/afterend), at its depth
    // like the `innerHTML` setter. Returns the detached top-level nodes;
    // the bootstrap inserts them through the checked hooks. `<script>`s in
    // the fragment are inert (only the document's own scripts ever run).
    let dom_g = dom.clone();
    globals.set(
        "__mb_parse_html_for",
        Func::from(
            move |ctx: Ctx<'_>, context: u32, source: String| -> Result<Vec<u32>> {
                let mut document = dom_g.borrow_mut();
                let cid = NodeId::from_raw(context);
                if document.get(cid).is_none() {
                    return Err(stale_node(&ctx));
                }
                let depth = document.depth(cid);
                let parsed =
                    html::parse_fragment_at(&source, &mut document, depth + 1).map_err(|err| {
                        Exception::throw_syntax(
                            &ctx,
                            &format!(
                                "insertAdjacentHTML: parse error at byte {}: {}",
                                err.position, err.message
                            ),
                        )
                    })?;
                if depth >= MAX_DOM_DEPTH && !source.trim().is_empty() {
                    for node in parsed {
                        document.tombstone_subtree(node);
                    }
                    return Err(tree_error(&ctx, "insertAdjacentHTML", TreeError::TooDeep));
                }
                Ok(parsed.into_iter().map(NodeId::raw).collect())
            },
        ),
    )?;

    // `Element.attributes`: the attribute names, in the arena's order (a
    // BTreeMap — sorted, where Chrome keeps insertion order).
    let dom_g = dom.clone();
    globals.set(
        "__mb_elem_attribute_names",
        Func::from(move |id: u32| -> Vec<String> {
            dom_g
                .borrow()
                .element_data(NodeId::from_raw(id))
                .map(|e| e.attributes.keys().cloned().collect())
                .unwrap_or_default()
        }),
    )?;

    globals.set(
        "__mb_doc_current_script",
        Func::from(move || -> Option<u32> { current_script.get() }),
    )?;

    // `compareDocumentPosition` (round 5 2a): the bitmask for two nodes,
    // `-1` standing for the document.
    let dom_g = dom.clone();
    globals.set(
        "__mb_node_position",
        Func::from(move |reference: i64, other: i64| -> u32 {
            node_position(&dom_g.borrow(), reference, other)
        }),
    )?;
    // `isEqualNode` (hani layer 4 — off-table 4/6).
    let dom_g = dom.clone();
    globals.set(
        "__mb_node_equal",
        Func::from(move |a: u32, b: u32| -> bool {
            nodes_equal(&dom_g.borrow(), NodeId::from_raw(a), NodeId::from_raw(b))
        }),
    )?;

    ctx.eval::<(), _>(DOM_API_BOOT)?;
    Ok(())
}

const POSITION_DISCONNECTED: u32 = 0x01;
const POSITION_PRECEDING: u32 = 0x02;
const POSITION_FOLLOWING: u32 = 0x04;
const POSITION_CONTAINS: u32 = 0x08;
const POSITION_CONTAINED_BY: u32 = 0x10;
const POSITION_IMPLEMENTATION_SPECIFIC: u32 = 0x20;

/// The node and its ancestors, root last; a connected node's chain ends
/// with `None` — the document above the top-level nodes.
fn ancestor_chain(document: &Document, id: i64) -> Vec<Option<NodeId>> {
    if id < 0 {
        return vec![None];
    }
    let Ok(raw) = u32::try_from(id) else {
        return Vec::new();
    };
    let mut chain = Vec::new();
    let mut cur = Some(NodeId::from_raw(raw));
    while let Some(node) = cur {
        let Some(data) = document.get(node) else {
            break;
        };
        chain.push(Some(node));
        cur = data.parent;
    }
    if chain
        .last()
        .copied()
        .flatten()
        .is_some_and(|top| document.roots().contains(&top))
    {
        chain.push(None);
    }
    chain
}

/// DOM `compareDocumentPosition(other)` called on `reference` — the flags
/// describe where `other` is. Disconnected trees order by node id (the
/// spec only asks for a consistent answer).
fn node_position(document: &Document, reference: i64, other: i64) -> u32 {
    if reference == other {
        return 0;
    }
    let mine = ancestor_chain(document, reference);
    let theirs = ancestor_chain(document, other);
    if mine.is_empty() || theirs.is_empty() || mine.last() != theirs.last() {
        let order = if reference < other {
            POSITION_FOLLOWING
        } else {
            POSITION_PRECEDING
        };
        return POSITION_DISCONNECTED | POSITION_IMPLEMENTATION_SPECIFIC | order;
    }
    // Walk down from the shared top until the chains part.
    let (mut i, mut j) = (mine.len(), theirs.len());
    while i > 0 && j > 0 && mine[i - 1] == theirs[j - 1] {
        i -= 1;
        j -= 1;
    }
    if i == 0 {
        return POSITION_CONTAINED_BY | POSITION_FOLLOWING;
    }
    if j == 0 {
        return POSITION_CONTAINS | POSITION_PRECEDING;
    }
    // Siblings under the shared parent (`None` = among the top-level nodes).
    let siblings: &[NodeId] = match mine.get(i) {
        Some(Some(parent)) => document
            .get(*parent)
            .map(|n| n.children.as_slice())
            .unwrap_or(&[]),
        _ => document.roots(),
    };
    let index = |node: Option<NodeId>| node.and_then(|n| siblings.iter().position(|&s| s == n));
    match (index(mine[i - 1]), index(theirs[j - 1])) {
        (Some(a), Some(b)) if b < a => POSITION_PRECEDING,
        _ => POSITION_FOLLOWING,
    }
}

/// DOM `isEqualNode`: the same kind, tag, attributes (as a set — the map
/// is ordered) and text, with children equal pairwise. A work list, not
/// recursion, so a deep tree can't overflow the stack.
fn nodes_equal(document: &Document, a: NodeId, b: NodeId) -> bool {
    let mut pending = vec![(a, b)];
    while let Some((x, y)) = pending.pop() {
        if x == y {
            continue;
        }
        let (Some(nx), Some(ny)) = (document.get(x), document.get(y)) else {
            return false;
        };
        if nx.node_type != ny.node_type || nx.children.len() != ny.children.len() {
            return false;
        }
        pending.extend(nx.children.iter().copied().zip(ny.children.iter().copied()));
    }
    true
}

fn collect(document: &Document, kind: u32, root: Option<NodeId>, arg: &str) -> Vec<NodeId> {
    let classes: Vec<&str> = arg.split_ascii_whitespace().collect();
    if kind == BY_CLASS && classes.is_empty() {
        return Vec::new();
    }
    let matches = |id: NodeId| -> bool {
        let Some(element) = document.element_data(id) else {
            return false;
        };
        match kind {
            // HTML names compare ASCII case-insensitively; `*` is every element.
            BY_TAG => arg == "*" || element.tag_name.eq_ignore_ascii_case(arg),
            BY_CLASS => element.attributes.get("class").is_some_and(|value| {
                let own: Vec<&str> = value.split_ascii_whitespace().collect();
                classes.iter().all(|c| own.contains(c))
            }),
            BY_NAME => element.attributes.get("name").is_some_and(|v| v == arg),
            _ => false,
        }
    };
    // Pre-order, iteratively (trees are ≤ MAX_DOM_DEPTH deep anyway).
    let mut stack: Vec<NodeId> = match root {
        Some(id) => match document.get(id) {
            Some(node) => node.children.iter().rev().copied().collect(),
            None => return Vec::new(),
        },
        None => document.roots().iter().rev().copied().collect(),
    };
    let mut hits = Vec::new();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if matches!(node.node_type, NodeType::Element(_)) {
            if matches(id) {
                hits.push(id);
            }
            stack.extend(node.children.iter().rev().copied());
        }
    }
    hits
}

const DOM_API_BOOT: &str = r#"
(function () {
    var apply = Reflect.apply;
    var ProxyCtor = Proxy;
    var reflectGet = Reflect.get;
    var reflectSet = Reflect.set;
    var reflectHas = Reflect.has;
    var reflectOwnKeys = Reflect.ownKeys;
    var reflectGetOwn = Reflect.getOwnPropertyDescriptor;
    var defineProperty = Object.defineProperty;
    var create = Object.create;
    var iteratorSymbol = Symbol.iterator;
    var push = Array.prototype.push;
    var indexOf = Array.prototype.indexOf;
    var ErrorCtor = Error;
    var TypeErrorCtor = TypeError;
    var StringCtor = String;

    var collectIds = globalThis.__mb_collect;
    var treeRevision = globalThis.__mb_tree_revision;
    var docRevision = globalThis.__mb_doc_revision;
    var parseHtmlFor = globalThis.__mb_parse_html_for;
    var currentScriptId = globalThis.__mb_doc_current_script;
    var markUninitialized = globalThis.__mb_mark_uninitialized;
    var nodeParent = globalThis.__mb_node_parent;
    var docRoots = globalThis.__mb_doc_roots;
    var nodeNext = globalThis.__mb_node_next_sibling;
    var nodeFirst = globalThis.__mb_node_first_child;
    var boxMetrics = globalThis.__mb_elem_box_metrics;
    var getAttr = globalThis.__mb_elem_get_attribute;
    var setAttr = globalThis.__mb_elem_set_attribute;
    var removeAttr = globalThis.__mb_elem_remove_attribute;
    var attrNames = globalThis.__mb_elem_attribute_names;
    var makeElement = globalThis.__mb_make_element;
    var makeNode = globalThis.__mb_make_node;
    var removeChildHook = globalThis.__mb_elem_remove_child;
    var nodePosition = globalThis.__mb_node_position;
    delete globalThis.__mb_node_position;
    var nodeEqual = globalThis.__mb_node_equal;
    delete globalThis.__mb_node_equal;
    delete globalThis.__mb_collect;
    delete globalThis.__mb_tree_revision;
    delete globalThis.__mb_doc_revision;
    delete globalThis.__mb_parse_html_for;
    delete globalThis.__mb_doc_current_script;
    delete globalThis.__mb_elem_attribute_names;
    delete globalThis.__mb_mark_uninitialized;

    var doc = globalThis.document;
    var elementProto = globalThis.Element.prototype;
    var htmlProto = globalThis.HTMLElement.prototype;
    var charProto = globalThis.CharacterData.prototype;
    var fragProto = globalThis.DocumentFragment.prototype;
    var elemAppend = htmlProto.appendChild;
    var elemInsertBefore = htmlProto.insertBefore;
    var createText = doc.createTextNode;
    var createElement = doc.createElement;

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }

    function defineCtor(name, proto) {
        var ctor = function () { throw new TypeErrorCtor('Illegal constructor'); };
        ctor.prototype = proto;
        defineProperty(proto, 'constructor', { value: ctor, writable: true, configurable: true });
        try { defineProperty(ctor, 'name', { value: name, configurable: true }); } catch (e) {}
        if (typeof globalThis[name] !== 'function') globalThis[name] = ctor;
        return ctor;
    }

    // ---- Live collections (HTMLCollection / NodeList) -----------------
    //
    // A Proxy whose `length` and indices re-read the tree when the cache
    // key moved — a static array would make `while (c.length) c[0].remove()`
    // spin forever. Tag-name collections key on the tree's shape, class /
    // name collections on every DOM write.
    function isIndex(key) {
        if (typeof key !== 'string' || key === '') return false;
        var n = +key;
        return n >>> 0 === n && StringCtor(n) === key && n !== 4294967295;
    }

    var collectionProto = create(Object.prototype);
    collectionProto.item = function (i) {
        var el = this[(+i) >>> 0];
        return el === undefined ? null : el;
    };
    collectionProto.namedItem = function (name) {
        name = StringCtor(name);
        if (name === '') return null;
        for (var i = 0; i < this.length; i++) {
            var el = this[i];
            if (getAttr(el._nodeId, 'id') === name || getAttr(el._nodeId, 'name') === name) {
                return el;
            }
        }
        return null;
    };
    collectionProto[iteratorSymbol] = function* () {
        for (var i = 0; i < this.length; i++) yield this[i];
    };
    defineCtor('HTMLCollection', collectionProto);

    var nodeListProto = create(Object.prototype);
    nodeListProto.item = collectionProto.item;
    nodeListProto.forEach = function (fn, thisArg) {
        for (var i = 0; i < this.length; i++) apply(fn, thisArg, [this[i], i, this]);
    };
    nodeListProto[iteratorSymbol] = collectionProto[iteratorSymbol];
    nodeListProto.values = collectionProto[iteratorSymbol];
    nodeListProto.keys = function* () { for (var i = 0; i < this.length; i++) yield i; };
    nodeListProto.entries = function* () { for (var i = 0; i < this.length; i++) yield [i, this[i]]; };
    defineCtor('NodeList', nodeListProto);

    function liveCollection(kind, rootId, arg, proto, revision) {
        var key = -1, ids = [];
        function current() {
            var now = revision();
            if (now !== key) { ids = collectIds(kind, rootId, arg); key = now; }
            return ids;
        }
        var named = proto === collectionProto;
        return new ProxyCtor(create(proto), {
            get: function (target, prop, receiver) {
                if (prop === 'length') return current().length;
                if (isIndex(prop)) {
                    var list = current(), i = +prop;
                    return i < list.length ? makeElement(list[i]) : undefined;
                }
                if (named && typeof prop === 'string' && !reflectHas(target, prop)) {
                    var hit = apply(collectionProto.namedItem, receiver, [prop]);
                    if (hit !== null) return hit;
                }
                return reflectGet(target, prop, receiver);
            },
            has: function (target, prop) {
                if (prop === 'length') return true;
                if (isIndex(prop)) return +prop < current().length;
                return reflectHas(target, prop);
            },
            set: function (target, prop, value, receiver) {
                if (prop === 'length' || isIndex(prop)) return true;
                return reflectSet(target, prop, value, receiver);
            },
            ownKeys: function (target) {
                var keys = [], n = current().length;
                for (var i = 0; i < n; i++) apply(push, keys, [StringCtor(i)]);
                var own = reflectOwnKeys(target);
                for (var j = 0; j < own.length; j++) apply(push, keys, [own[j]]);
                return keys;
            },
            getOwnPropertyDescriptor: function (target, prop) {
                if (isIndex(prop)) {
                    var list = current(), i = +prop;
                    if (i >= list.length) return undefined;
                    return {
                        value: makeElement(list[i]), writable: false,
                        enumerable: true, configurable: true,
                    };
                }
                return reflectGetOwn(target, prop);
            },
        });
    }

    var BY_TAG = 0, BY_CLASS = 1, BY_NAME = 2;
    function byTag(rootId, name) {
        return liveCollection(BY_TAG, rootId, StringCtor(name), collectionProto, treeRevision);
    }
    function byClass(rootId, names) {
        return liveCollection(BY_CLASS, rootId, StringCtor(names), collectionProto, docRevision);
    }

    doc.getElementsByTagName = function (name) { return byTag(null, name); };
    doc.getElementsByClassName = function (names) { return byClass(null, names); };
    doc.getElementsByName = function (name) {
        return liveCollection(BY_NAME, null, StringCtor(name), nodeListProto, docRevision);
    };
    elementProto.getElementsByTagName = function (name) { return byTag(this._nodeId, name); };
    elementProto.getElementsByClassName = function (names) { return byClass(this._nodeId, names); };

    // ---- Element.attributes (off-table API 1/6 — jQuery 1.9.1) ----------
    // A minimal live NamedNodeMap: `length`, indices, `item`,
    // `getNamedItem`, `removeNamedItem`, named access and iteration. Each
    // read makes a fresh Attr-shaped object whose `value` writes through
    // (no Attr identity — `attributes[0] !== attributes[0]`).
    function Attr() { throw new TypeErrorCtor('Illegal constructor'); }
    var attrProto = Attr.prototype;
    if (typeof globalThis.Attr !== 'function') globalThis.Attr = Attr;
    function makeAttr(nodeId, name) {
        var a = create(attrProto);
        defineProperty(a, 'name', { value: name, enumerable: true });
        defineProperty(a, 'localName', { value: name, enumerable: true });
        defineProperty(a, 'nodeName', { value: name, enumerable: true });
        defineProperty(a, 'nodeType', { value: 2, enumerable: true });
        defineProperty(a, 'namespaceURI', { value: null, enumerable: true });
        defineProperty(a, 'prefix', { value: null, enumerable: true });
        defineProperty(a, 'specified', { value: true, enumerable: true });
        defineProperty(a, 'ownerElement', { value: makeElement(nodeId), enumerable: true });
        var value = {
            get: function () { var v = getAttr(nodeId, name); return v == null ? '' : v; },
            set: function (v) { setAttr(nodeId, name, StringCtor(v)); },
            enumerable: true,
        };
        defineProperty(a, 'value', value);
        defineProperty(a, 'nodeValue', value);
        defineProperty(a, 'textContent', value);
        return a;
    }
    var attrMapProto = create(Object.prototype);
    attrMapProto.item = function (i) {
        var a = this[(+i) >>> 0];
        return a === undefined ? null : a;
    };
    attrMapProto.getNamedItem = function (name) {
        var n = StringCtor(name).toLowerCase();
        return getAttr(this.__mb_owner, n) == null ? null : makeAttr(this.__mb_owner, n);
    };
    attrMapProto.removeNamedItem = function (name) {
        var a = this.getNamedItem(name);
        if (a === null) throw domError('NotFoundError', "removeNamedItem: no attribute '" + name + "'");
        var old = { name: a.name, value: a.value };
        removeAttr(this.__mb_owner, a.name);
        return old;
    };
    attrMapProto.setNamedItem = function (attr) {
        var old = this.getNamedItem(attr.name);
        setAttr(this.__mb_owner, StringCtor(attr.name).toLowerCase(), StringCtor(attr.value));
        return old;
    };
    attrMapProto[iteratorSymbol] = collectionProto[iteratorSymbol];
    defineCtor('NamedNodeMap', attrMapProto);
    defineProperty(elementProto, 'attributes', {
        get: function () {
            var nodeId = this._nodeId;
            var target = create(attrMapProto);
            defineProperty(target, '__mb_owner', { value: nodeId });
            return new ProxyCtor(target, {
                get: function (t, prop, receiver) {
                    if (prop === 'length') return attrNames(nodeId).length;
                    if (isIndex(prop)) {
                        var names = attrNames(nodeId), i = +prop;
                        return i < names.length ? makeAttr(nodeId, names[i]) : undefined;
                    }
                    if (typeof prop === 'string' && !reflectHas(t, prop) &&
                        getAttr(nodeId, prop) != null) {
                        return makeAttr(nodeId, prop);
                    }
                    return reflectGet(t, prop, receiver);
                },
                has: function (t, prop) {
                    if (prop === 'length') return true;
                    if (isIndex(prop)) return +prop < attrNames(nodeId).length;
                    return reflectHas(t, prop);
                },
            });
        },
        configurable: true, enumerable: true,
    });

    // ---- ChildNode / ParentNode ----------------------------------------
    // Strings become Text nodes; nodes go through the element hooks
    // (fragments included — `appendChild` / `insertBefore` splice them).
    function toNode(value) {
        if (value !== null && typeof value === 'object' &&
            (typeof value._nodeId === 'number' || value._isFragment)) {
            return value;
        }
        return apply(createText, doc, [StringCtor(value)]);
    }
    function toNodes(args) {
        var out = [];
        for (var i = 0; i < args.length; i++) apply(push, out, [toNode(args[i])]);
        return out;
    }
    function parentOf(node) {
        var p = nodeParent(node._nodeId);
        return p == null ? null : makeElement(p);
    }
    // The first following sibling that isn't one of `nodes` (DOM "viable
    // next sibling").
    function viableNext(node, nodes) {
        var id = nodeNext(node._nodeId);
        while (id != null) {
            var sib = makeNode(id);
            if (sib === null || apply(indexOf, nodes, [sib]) === -1) return sib;
            id = nodeNext(id);
        }
        return null;
    }
    function insertAll(parent, nodes, ref) {
        for (var i = 0; i < nodes.length; i++) {
            if (ref === null) apply(elemAppend, parent, [nodes[i]]);
            else apply(elemInsertBefore, parent, [nodes[i], ref]);
        }
    }

    function remove() {
        var p = nodeParent(this._nodeId);
        if (p != null) removeChildHook(p, this._nodeId);
    }
    function before() {
        var parent = parentOf(this);
        if (parent === null) return;
        var nodes = toNodes(arguments);
        var self = this;
        insertAll(parent, nodes, apply(indexOf, nodes, [self]) === -1 ? self : viableNext(self, nodes));
    }
    function after() {
        var parent = parentOf(this);
        if (parent === null) return;
        var nodes = toNodes(arguments);
        insertAll(parent, nodes, viableNext(this, nodes));
    }
    function replaceWith() {
        var parent = parentOf(this);
        if (parent === null) return;
        var nodes = toNodes(arguments);
        // `this` among the arguments just moves with them. Otherwise insert
        // first, then detach `this` (alive — 2a-keep): a refused insert
        // (cycle, depth) leaves `this` where it was.
        if (apply(indexOf, nodes, [this]) !== -1) {
            insertAll(parent, nodes, viableNext(this, nodes));
            return;
        }
        insertAll(parent, nodes, this);
        removeChildHook(parent._nodeId, this._nodeId);
    }
    var childNodeProtos = [elementProto, charProto];
    for (var ci = 0; ci < childNodeProtos.length; ci++) {
        childNodeProtos[ci].remove = remove;
        childNodeProtos[ci].before = before;
        childNodeProtos[ci].after = after;
        childNodeProtos[ci].replaceWith = replaceWith;
    }
    elementProto.append = function () { insertAll(this, toNodes(arguments), null); };
    elementProto.prepend = function () {
        var first = nodeFirst(this._nodeId);
        insertAll(this, toNodes(arguments), first == null ? null : makeNode(first));
    };
    fragProto.append = function () {
        var nodes = toNodes(arguments);
        for (var i = 0; i < nodes.length; i++) this.appendChild(nodes[i]);
    };
    fragProto.prepend = function () {
        var nodes = toNodes(arguments), kids = this._fragmentChildren, front = [];
        for (var i = 0; i < nodes.length; i++) {
            var n = nodes[i];
            if (n._isFragment) {
                var inner = n._fragmentChildren;
                for (var j = 0; j < inner.length; j++) apply(push, front, [inner[j]]);
                inner.length = 0;
            } else {
                apply(push, front, [n]);
            }
        }
        apply(Array.prototype.splice, kids, [0, 0].concat(front));
    };

    // ---- What jQuery reads off existing objects ---------------------------
    // Sizzle's setDocument only adopts a document whose nodeType is 9, and
    // its support tests clone fragments; both builds die without these.
    defineProperty(doc, 'nodeType', { value: 9, configurable: true, enumerable: true });
    defineProperty(doc, 'nodeName', { value: '#document', configurable: true, enumerable: true });
    defineProperty(doc, 'defaultView', { value: globalThis, configurable: true, enumerable: true });
    defineProperty(globalThis.Node.prototype, 'ownerDocument', {
        get: function () { return doc; }, configurable: true, enumerable: true,
    });
    // The fragment is a JS-side holder (`element.rs` makeFragment): the
    // rest of its Node surface works on that child array.
    function fragKids(frag) { return frag._fragmentChildren; }
    fragProto.cloneNode = function (deep) {
        var copy = apply(doc.createDocumentFragment, doc, []);
        if (deep) {
            var kids = fragKids(this);
            for (var i = 0; i < kids.length; i++) copy.appendChild(kids[i].cloneNode(true));
        }
        return copy;
    };
    fragProto.removeChild = function (child) {
        var kids = fragKids(this), i = apply(indexOf, kids, [child]);
        if (i < 0) throw domError('NotFoundError', 'removeChild: the node is not a child of this node');
        apply(Array.prototype.splice, kids, [i, 1]);
        return child;
    };
    fragProto.insertBefore = function (node, ref) {
        if (ref === null || ref === undefined) return this.appendChild(node);
        var kids = fragKids(this), i = apply(indexOf, kids, [ref]);
        if (i < 0) throw domError('NotFoundError', 'insertBefore: the reference node is not a child of this node');
        apply(Array.prototype.splice, kids, [i, 0, node]);
        return node;
    };
    fragProto.hasChildNodes = function () { return fragKids(this).length > 0; };
    defineProperty(fragProto, 'lastChild', {
        get: function () { var k = fragKids(this); return k.length ? k[k.length - 1] : null; },
        configurable: true, enumerable: true,
    });
    defineProperty(fragProto, 'textContent', {
        get: function () {
            var k = fragKids(this), out = '';
            for (var i = 0; i < k.length; i++) out += k[i].textContent;
            return out;
        },
        set: function (v) {
            var k = fragKids(this);
            k.length = 0;
            var text = v == null ? '' : StringCtor(v);
            if (text !== '') this.appendChild(apply(createText, doc, [text]));
        },
        configurable: true, enumerable: true,
    });

    // ---- insertAdjacent* -----------------------------------------------
    function adjacent(self, where, node, strict) {
        var w = StringCtor(where).toLowerCase();
        var parent;
        switch (w) {
            case 'beforebegin':
            case 'afterend':
                parent = parentOf(self);
                if (parent === null) {
                    if (strict) {
                        throw domError('NoModificationAllowedError',
                            "insertAdjacentHTML: the element has no parent element");
                    }
                    return null;
                }
                if (node === undefined) return parent;
                apply(elemInsertBefore, parent,
                    [node, w === 'beforebegin' ? self : makeNode(nodeNext(self._nodeId))]);
                return node;
            case 'afterbegin':
                if (node === undefined) return self;
                var first = nodeFirst(self._nodeId);
                apply(elemInsertBefore, self, [node, first == null ? null : makeNode(first)]);
                return node;
            case 'beforeend':
                if (node === undefined) return self;
                apply(elemAppend, self, [node]);
                return node;
        }
        throw domError('SyntaxError', "insertAdjacent*: '" + where +
            "' is not one of beforebegin, afterbegin, beforeend, afterend");
    }
    elementProto.insertAdjacentElement = function (where, element) {
        if (element === null || typeof element !== 'object' || typeof element._nodeId !== 'number') {
            throw new TypeErrorCtor("insertAdjacentElement: parameter 2 is not of type 'Element'");
        }
        return adjacent(this, where, element, false);
    };
    elementProto.insertAdjacentText = function (where, text) {
        adjacent(this, where, apply(createText, doc, [StringCtor(text)]), false);
    };
    elementProto.insertAdjacentHTML = function (where, source) {
        // Resolve the context first: a bad position or a parentless
        // element throws before anything is parsed.
        var context = adjacent(this, where, undefined, true);
        var ids = parseHtmlFor(context._nodeId, StringCtor(source));
        var w = StringCtor(where).toLowerCase();
        var ref;
        if (w === 'beforebegin') ref = this;
        else if (w === 'afterend') ref = makeNode(nodeNext(this._nodeId));
        else if (w === 'afterbegin') ref = makeNode(nodeFirst(this._nodeId));
        else ref = null;
        var nodes = [];
        for (var i = 0; i < ids.length; i++) apply(push, nodes, [makeNode(ids[i])]);
        insertAll(context, nodes, ref);
    };

    // ---- Geometry --------------------------------------------------------
    // One rectangle per box from the (one-frame-late) layout map; no box
    // (display:none, not laid out yet) → an empty list.
    elementProto.getClientRects = function () {
        var m = boxMetrics(this._nodeId);
        var list = [];
        if (m) {
            apply(push, list, [{
                x: m[0], y: m[1], width: m[2], height: m[3],
                left: m[0], top: m[1], right: m[0] + m[2], bottom: m[1] + m[3],
            }]);
        }
        list.item = function (i) { var r = this[(+i) >>> 0]; return r === undefined ? null : r; };
        return list;
    };

    // ---- document.createEvent -------------------------------------------
    var eventInterfaces = {
        event: 'Event', events: 'Event', htmlevents: 'Event', svgevents: 'Event',
        customevent: 'CustomEvent', uievent: 'UIEvent', uievents: 'UIEvent',
        mouseevent: 'MouseEvent', mouseevents: 'MouseEvent',
        keyboardevent: 'KeyboardEvent', focusevent: 'FocusEvent',
        messageevent: 'MessageEvent', storageevent: 'StorageEvent',
        hashchangeevent: 'HashChangeEvent', touchevent: 'TouchEvent',
        compositionevent: 'CompositionEvent', dragevent: 'DragEvent',
        beforeunloadevent: 'BeforeUnloadEvent', textevent: 'CompositionEvent',
    };
    var eventCtors = {};
    for (var en in eventInterfaces) {
        var ctorName = eventInterfaces[en];
        if (typeof globalThis[ctorName] === 'function') eventCtors[en] = globalThis[ctorName];
    }
    doc.createEvent = function (name) {
        var key = StringCtor(name).toLowerCase();
        var Ctor = eventCtors[key];
        if (Ctor === undefined) {
            throw domError('NotSupportedError', "createEvent: '" + name + "' is not a supported interface");
        }
        return markUninitialized(new Ctor(''));
    };
    var EventProto = globalThis.Event.prototype;
    var initEvent = EventProto.initEvent;
    globalThis.CustomEvent.prototype.initCustomEvent = function (type, bubbles, cancelable, detail) {
        apply(initEvent, this, [type, bubbles, cancelable]);
        this.detail = detail === undefined ? null : detail;
    };
    globalThis.UIEvent.prototype.initUIEvent = function (type, bubbles, cancelable, view, detail) {
        apply(initEvent, this, [type, bubbles, cancelable]);
        this.view = view === undefined ? null : view;
        this.detail = detail | 0;
    };
    globalThis.MouseEvent.prototype.initMouseEvent = function (
        type, bubbles, cancelable, view, detail, screenX, screenY, clientX, clientY,
        ctrlKey, altKey, shiftKey, metaKey, button, relatedTarget
    ) {
        apply(initEvent, this, [type, bubbles, cancelable]);
        this.view = view === undefined ? null : view;
        this.detail = detail | 0;
        this.screenX = +screenX || 0; this.screenY = +screenY || 0;
        this.clientX = +clientX || 0; this.clientY = +clientY || 0;
        this.ctrlKey = !!ctrlKey; this.altKey = !!altKey;
        this.shiftKey = !!shiftKey; this.metaKey = !!metaKey;
        this.button = button | 0;
        this.relatedTarget = relatedTarget === undefined ? null : relatedTarget;
    };

    // ---- document.currentScript -----------------------------------------
    // The running document script's element (set by the host around each
    // top-level run); null in listeners, timers and after load.
    defineProperty(doc, 'currentScript', {
        get: function () {
            var id = currentScriptId();
            return id == null ? null : makeElement(id);
        },
        configurable: true, enumerable: true,
    });

    // ---- document.implementation.createHTMLDocument ----------------------
    // A detached `<html><head>[<title>]</head><body>` tree in this
    // document's arena, behind a small document-shaped object — the range
    // jQuery uses (feature detection, `parseHTML`): its nodes can be moved
    // into the page. Scripts in it never run.
    var implementation = {
        hasFeature: function () { return true; },
        createHTMLDocument: function (title) {
            var mk = function (tag) { return apply(createElement, doc, [tag]); };
            var html = mk('html'), head = mk('head'), body = mk('body');
            apply(elemAppend, html, [head]);
            if (title !== undefined) {
                var t = mk('title');
                apply(elemAppend, t, [apply(createText, doc, [StringCtor(title)])]);
                apply(elemAppend, head, [t]);
            }
            apply(elemAppend, html, [body]);
            return detachedDocument(html, head, body);
        },
    };
    function detachedDocument(html, head, body) {
        var d = create(globalThis.Document.prototype);
        apply(weakSetAdd, detachedDocs, [d]);
        if (html) apply(mapSet, detachedRoots, [html._nodeId, d]);
        var ro = function (name, value) {
            defineProperty(d, name, { value: value, configurable: true, enumerable: true });
        };
        ro('nodeType', 9);
        ro('nodeName', '#document');
        ro('documentElement', html);
        ro('head', head);
        ro('body', body);
        ro('implementation', implementation);
        ro('defaultView', null);
        ro('readyState', 'complete');
        d.createElement = doc.createElement;
        d.createElementNS = doc.createElementNS;
        d.createTextNode = doc.createTextNode;
        d.createDocumentFragment = doc.createDocumentFragment;
        d.createEvent = doc.createEvent;
        d.getElementById = function (id) {
            id = StringCtor(id);
            var all = html.getElementsByTagName('*');
            for (var i = 0; i < all.length; i++) if (all[i].id === id) return all[i];
            return null;
        };
        d.getElementsByTagName = function (n) {
            // The root itself is part of a document's tree.
            var name = StringCtor(n).toLowerCase();
            if (name === StringCtor(html.nodeName).toLowerCase()) return [html];
            return html.getElementsByTagName(n);
        };
        d.getElementsByClassName = function (n) { return html.getElementsByClassName(n); };
        d.querySelector = function (s) { return html.querySelector(s); };
        d.querySelectorAll = function (s) { return html.querySelectorAll(s); };
        return d;
    }
    defineProperty(doc, 'implementation', {
        value: implementation, configurable: true, enumerable: true, writable: false,
    });

    // ---- DOMParser + createDocument (round 5 2, hani layer 2 — off-table 1/6)
    // hani's DOMPurify parses with `parseFromString(…, 'text/html')`; with
    // no DOMParser it fell back to `implementation.createDocument` (also
    // missing) and threw. The result is a detached document like
    // `createHTMLDocument`'s: nodes in this arena, never rendered, scripts
    // never run (they go in through `innerHTML`). Approximations: the
    // fragment parser has no context, so `<head>` content of the string
    // lands in the body too; XML types use the HTML parser (names are
    // lower-cased, no `<parsererror>`).
    var detachedDocs = new WeakSet();
    var weakSetAdd = WeakSet.prototype.add, weakSetHas = WeakSet.prototype.has;
    // A detached document's root node id → that document (`getRootNode`).
    var detachedRoots = new Map();
    var mapSet = Map.prototype.set, mapGet = Map.prototype.get;
    var PARSE_TYPES = ['text/html', 'text/xml', 'application/xml', 'application/xhtml+xml', 'image/svg+xml'];
    implementation.createDocument = function (namespace, qualifiedName, doctype) {
        var root = null;
        if (qualifiedName != null && StringCtor(qualifiedName) !== '') {
            root = namespace == null ? apply(createElement, doc, [StringCtor(qualifiedName)])
                : apply(doc.createElementNS, doc, [StringCtor(namespace), StringCtor(qualifiedName)]);
        }
        return xmlDocument(root);
    };
    function xmlDocument(root) {
        if (root === null) root = apply(createElement, doc, ['html']);
        return detachedDocument(root, null, null);
    }
    function DOMParser() {
        if (!(this instanceof DOMParser)) {
            throw new TypeErrorCtor("Failed to construct 'DOMParser': Please use the 'new' operator.");
        }
    }
    DOMParser.prototype.parseFromString = function (string, type) {
        type = StringCtor(type);
        if (apply(indexOf, PARSE_TYPES, [type]) === -1) {
            throw new TypeErrorCtor("Failed to execute 'parseFromString' on 'DOMParser': The provided value '" +
                type + "' is not a valid enum value of type DOMParserSupportedType.");
        }
        if (type === 'text/html') {
            var d = implementation.createHTMLDocument();
            d.body.innerHTML = StringCtor(string);
            return d;
        }
        var holder = apply(createElement, doc, ['div']);
        holder.innerHTML = StringCtor(string);
        var root = null;
        for (var n = holder.firstChild; n; n = n.nextSibling) {
            if (n.nodeType === 1) { root = n; break; }
        }
        if (root !== null) holder.removeChild(root);
        return xmlDocument(root);
    };
    defineProperty(globalThis, 'DOMParser', { value: DOMParser, writable: true, configurable: true });
    // `hasChildNodes` (hani layer 3 — off-table 2/6): DOMPurify asks it of
    // every node it walks. Documents (the page's and parsed ones) always
    // have their root; fragments keep their own (JS-side children).
    function hasChildNodes() {
        if (this === doc || apply(weakSetHas, detachedDocs, [this])) return true;
        return nodeFirst(this._nodeId) != null;
    }
    defineProperty(globalThis.Node.prototype, 'hasChildNodes',
                   { value: hasChildNodes, writable: true, configurable: true });
    defineProperty(doc, 'hasChildNodes', { value: hasChildNodes, writable: true, configurable: true });
    // `getRootNode` (velog layer 2 — off-table 5/6): React 19 finds its
    // resource root with it and falls back to `ownerDocument`, which is
    // null for `document` (#446). The root of the node's tree: the page
    // document for connected nodes, a parsed/created document for its
    // nodes, otherwise the topmost ancestor. No shadow roots exist, so
    // `{ composed }` changes nothing. Approximation: a node inside a
    // fragment answers its topmost ancestor, not the fragment (fragment
    // children are held on the JS side).
    function getRootNode(options) {
        if (this === doc || apply(weakSetHas, detachedDocs, [this]) || this._isFragment) return this;
        var id = this._nodeId;
        if (id == null) return this;
        for (var up = nodeParent(id); up != null; up = nodeParent(id)) id = up;
        if (apply(indexOf, docRoots(), [id]) !== -1) return doc;
        var owner = apply(mapGet, detachedRoots, [id]);
        if (owner !== undefined) return owner;
        return id === this._nodeId ? this : makeNode(id);
    }
    defineProperty(globalThis.Node.prototype, 'getRootNode',
                   { value: getRootNode, writable: true, configurable: true });
    defineProperty(doc, 'getRootNode', { value: getRootNode, writable: true, configurable: true });
    // `document.title` (d2 — stage 3 off-table 1/6): Naver's `wcslog.js`
    // reads `document.title.substring` in its `load` listener. HTML: the
    // first `<title>` in tree order, its text with ASCII whitespace
    // stripped and collapsed; the setter replaces that text, or appends a
    // new `<title>` to `<head>` (nothing when there is no head).
    defineProperty(doc, 'title', {
        get: function () {
            var t = doc.querySelector('title');
            if (!t) return '';
            return apply(String.prototype.replace,
                         apply(String.prototype.replace, t.textContent, [/[\t\n\f\r ]+/g, ' ']),
                         [/^ | $/g, '']);
        },
        set: function (value) {
            var t = doc.querySelector('title');
            if (!t) {
                var head = doc.head;
                if (!head) return;
                t = doc.createElement('title');
                head.appendChild(t);
            }
            t.textContent = StringCtor(value);
        },
        configurable: true, enumerable: true,
    });
    // The page document's lookups called on a parsed document (DOMPurify:
    // `getElementsByTagName.call(parsed, 'body')`) look in that document.
    var lookups = ['getElementsByTagName', 'getElementsByClassName', 'getElementById',
                   'querySelector', 'querySelectorAll'];
    for (var li = 0; li < lookups.length; li++) {
        (function (name) {
            var orig = doc[name];
            if (typeof orig !== 'function') return;
            doc[name] = function () {
                if (this !== doc && this !== null && typeof this === 'object' &&
                    apply(weakSetHas, detachedDocs, [this])) {
                    return apply(this[name], this, arguments);
                }
                return apply(orig, this, arguments);
            };
        })(lookups[li]);
    }

    // ---- compareDocumentPosition / contains (round 5 2a) ---------------
    // korea-kr: jQuery 3.7.1 sorts its sets with these. Nodes are wrappers
    // with `_nodeId`; the document is the parent of the top-level nodes.
    var nodeProto = globalThis.Node.prototype;
    function positionId(node, method) {
        if (node === doc) return -1;
        if (node !== null && typeof node === 'object' && typeof node._nodeId === 'number') {
            return node._nodeId;
        }
        throw new TypeErrorCtor("Failed to execute '" + method + "' on 'Node': parameter 1 is not of type 'Node'.");
    }
    function compareDocumentPosition(other) {
        return nodePosition(positionId(this, 'compareDocumentPosition'),
                            positionId(other, 'compareDocumentPosition'));
    }
    function contains(other) {
        if (other == null) return false;
        var self = positionId(this, 'contains'), them = positionId(other, 'contains');
        return self === them || (nodePosition(self, them) & 0x10) !== 0;
    }
    // `isEqualNode` (hani layer 4 — off-table 4/6, the user's one-time
    // 4th layer): Next's `updateHead` compares head tags with it. The
    // document only equals itself.
    function isEqualNode(other) {
        if (other == null) return false;
        var a = positionId(this, 'isEqualNode'), b = positionId(other, 'isEqualNode');
        if (a === b) return true;
        if (a === -1 || b === -1) return false;
        return nodeEqual(a, b);
    }
    var methods = { compareDocumentPosition: compareDocumentPosition, contains: contains,
                    isEqualNode: isEqualNode };
    for (var m in methods) {
        defineProperty(nodeProto, m, { value: methods[m], writable: true, configurable: true });
        defineProperty(doc, m, { value: methods[m], writable: true, configurable: true });
    }

    // ---- dataset (round 5 2a) ------------------------------------------
    // `data-*` through a DOMStringMap: kakaocorp's tiara reads
    // `c.dataset.cookieMonsterSync`, google `b.dataset.ved`. One map per
    // element; reads and writes go straight to the attributes.
    var datasets = new WeakMap();
    var weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;
    var replace = String.prototype.replace, strSlice = String.prototype.slice;
    var test = RegExp.prototype.test;
    var DASH_LOWER = /-[a-z]/;
    function attrToProp(attr) {
        return apply(replace, apply(strSlice, attr, [5]), [/-([a-z])/g, function (_, c) { return c.toUpperCase(); }]);
    }
    function propToAttr(prop) {
        if (apply(test, DASH_LOWER, [prop])) {
            throw domError('SyntaxError', "'" + prop + "' is not a valid dataset property name");
        }
        return 'data-' + apply(replace, prop, [/[A-Z]/g, function (c) { return '-' + c.toLowerCase(); }]);
    }
    function dataNames(nodeId) {
        var out = [], names = attrNames(nodeId);
        for (var i = 0; i < names.length; i++) {
            var n = names[i];
            if (n.length > 5 && apply(strSlice, n, [0, 5]) === 'data-') apply(push, out, [attrToProp(n)]);
        }
        return out;
    }
    var mapProto = {};
    defineCtor('DOMStringMap', mapProto);
    function makeDataset(nodeId) {
        function key(prop) {
            return typeof prop === 'string' && !apply(test, DASH_LOWER, [prop]) ? propToAttr(prop) : null;
        }
        return new ProxyCtor(create(mapProto), {
            get: function (t, prop, receiver) {
                var attr = key(prop);
                var v = attr === null ? null : getAttr(nodeId, attr);
                return v == null ? reflectGet(t, prop, receiver) : v;
            },
            set: function (t, prop, value) {
                if (typeof prop !== 'string') return reflectSet(t, prop, value);
                setAttr(nodeId, propToAttr(prop), StringCtor(value));
                return true;
            },
            deleteProperty: function (t, prop) {
                var attr = key(prop);
                if (attr !== null) removeAttr(nodeId, attr);
                return true;
            },
            has: function (t, prop) {
                var attr = key(prop);
                return (attr !== null && getAttr(nodeId, attr) != null) || reflectHas(t, prop);
            },
            ownKeys: function () { return dataNames(nodeId); },
            getOwnPropertyDescriptor: function (t, prop) {
                var attr = key(prop);
                var v = attr === null ? null : getAttr(nodeId, attr);
                if (v == null) return undefined;
                return { value: v, writable: true, enumerable: true, configurable: true };
            },
            defineProperty: function () { return false; },
        });
    }
    defineProperty(htmlProto, 'dataset', {
        get: function () {
            var map = apply(weakGet, datasets, [this]);
            if (map === undefined) {
                map = makeDataset(this._nodeId);
                apply(weakSet, datasets, [this, map]);
            }
            return map;
        },
        configurable: true, enumerable: true,
    });
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(html_src: &str) -> Document {
        crate::html::parse(html_src).unwrap()
    }

    fn tags(document: &Document, ids: &[NodeId]) -> Vec<String> {
        ids.iter()
            .map(|id| document.element_data(*id).unwrap().tag_name.clone())
            .collect()
    }

    #[test]
    fn collect_by_tag_excludes_the_root_element_and_keeps_tree_order() {
        let d = doc("<html><body><div id=a><p><span></span></p><DIV></DIV></div></body></html>");
        let all = collect(&d, BY_TAG, None, "div");
        assert_eq!(all.len(), 2);
        let outer = all[0];
        let inner = collect(&d, BY_TAG, Some(outer), "*");
        assert_eq!(tags(&d, &inner), ["p", "span", "div"]);
    }

    #[test]
    fn collect_by_class_needs_every_token() {
        let d = doc("<div><i class='a b'></i><i class='a'></i><i class='b a c'></i></div>");
        assert_eq!(collect(&d, BY_CLASS, None, " a  b ").len(), 2);
        assert!(collect(&d, BY_CLASS, None, "   ").is_empty());
    }
}
