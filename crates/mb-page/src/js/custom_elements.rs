// `customElements` (compat round 4 step 2c — yna's first error, daum's later
// line; docs/compat-round4.md "2c"). Autonomous custom elements without
// Shadow DOM: `attachShadow` stays undefined (an "itself" stand-in would
// let `shadowRoot.innerHTML =` overwrite the light DOM).
//
// - `define(name, ctor)` validates the name and the constructor, reads the
//   lifecycle callbacks and `observedAttributes` once, then upgrades the
//   connected elements of that name in document order **before it
//   returns**; `get`, `getName`, `whenDefined` (a promise), `upgrade(root)`.
// - `HTMLElement` becomes constructible: called through `super()` it finds
//   the definition by `new.target`. During an upgrade it hands back the
//   element being upgraded — the node's one wrapper, re-prototyped with
//   `Object.setPrototypeOf` (AGENTS.md "JS 래퍼는 노드마다 하나") — and
//   otherwise (`new XFoo()`, `document.createElement('x-foo')`) it makes a
//   fresh element of the defined name. `createElement` runs the
//   constructor synchronously.
// - Reactions ([CEReactions]) run as the DOM method that caused them
//   returns: the tree / attribute methods of the wrapper prototypes are
//   wrapped once, here, at bootstrap. An upgrade fires
//   `attributeChangedCallback` for each observed attribute present, then
//   `connectedCallback` if connected; later insertions / removals fire
//   `connectedCallback` / `disconnectedCallback`, attribute writes on an
//   observed name fire `attributeChangedCallback(name, old, new)`.
// - A constructor (or callback) that throws is reported to the console
//   (`__mb_report_error`); that element is left "failed" and the page goes
//   on.
//
// Kept out (noted in the step-2 memo): customized built-ins (`extends` is
// recorded but nothing upgrades through `is`); `adoptedCallback`; moving an
// already-connected custom element fires nothing (the DOM fires
// disconnected + connected). `:defined` does not read this registry: it is
// always true in round 4 (decision N5 나, step 4d — `dom_select.rs`).

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use crate::dom::{Document, NodeId, NodeType};

/// Elements whose name can be a custom element name (has a `-`), in tree
/// order — `root`'s subtree, root included.
fn custom_candidates(document: &Document, roots: &[NodeId]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = roots.iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(element) = &node.node_type {
            if element.tag_name.contains('-') {
                out.push(id.raw());
            }
            stack.extend(node.children.iter().rev().copied());
        }
    }
    out
}

/// Whether `id` is in the document (its top ancestor is a root).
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

pub(super) fn register_custom_elements(ctx: &Ctx<'_>, dom: Rc<RefCell<Document>>) -> Result<()> {
    let globals = ctx.globals();
    let d = dom.clone();
    globals.set(
        "__mb_ce_subtree",
        Func::from(move |id: u32| -> Vec<u32> {
            custom_candidates(&d.borrow(), &[NodeId::from_raw(id)])
        }),
    )?;
    let d = dom.clone();
    globals.set(
        "__mb_ce_document",
        Func::from(move || -> Vec<u32> {
            let document = d.borrow();
            let roots = document.roots().to_vec();
            custom_candidates(&document, &roots)
        }),
    )?;
    globals.set(
        "__mb_ce_connected",
        Func::from(move |id: u32| -> bool { connected(&dom.borrow(), NodeId::from_raw(id)) }),
    )?;
    ctx.eval::<(), _>(CUSTOM_ELEMENTS_BOOT)
}

const CUSTOM_ELEMENTS_BOOT: &str = r#"
(function () {
    var apply = Reflect.apply;
    var construct = Reflect.construct;
    var setPrototypeOf = Object.setPrototypeOf;
    var getOwnDesc = Object.getOwnPropertyDescriptor;
    var defineProperty = Object.defineProperty;
    var create = Object.create;
    var push = Array.prototype.push;
    var indexOf = Array.prototype.indexOf;
    var MapCtor = Map, mapGet = Map.prototype.get, mapSet = Map.prototype.set, mapHas = Map.prototype.has;
    var PromiseCtor = Promise;
    var StringCtor = String;
    var ErrorCtor = Error, TypeErrorCtor = TypeError;
    var subtreeHook = globalThis.__mb_ce_subtree;
    var documentHook = globalThis.__mb_ce_document;
    var connectedHook = globalThis.__mb_ce_connected;
    delete globalThis.__mb_ce_subtree;
    delete globalThis.__mb_ce_document;
    delete globalThis.__mb_ce_connected;
    var createElementHook = globalThis.__mb_doc_create_element;
    var getAttr = globalThis.__mb_elem_get_attribute;
    var tagName = globalThis.__mb_elem_tag_name;
    var makeElement = globalThis.__mb_make_element;
    var reportError = globalThis.__mb_report_error;
    var doc = globalThis.document;

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }

    // ---- registry ----------------------------------------------------------
    var byName = create(null);           // name → definition
    var byCtor = new MapCtor();          // constructor → definition
    var waiting = create(null);          // name → [resolve, …]
    var records = new MapCtor();         // nodeId → { def, state, connected }
    var anyDefined = false;
    var constructing = [];               // wrappers being upgraded (stack)
    var ALREADY_CONSTRUCTED = {};

    var RESERVED = ['annotation-xml', 'color-profile', 'font-face', 'font-face-src',
                    'font-face-uri', 'font-face-format', 'font-face-name', 'missing-glyph'];
    // HTML "valid custom element name" (PCENChar simplified to: no ASCII
    // upper case, starts with a–z, contains '-').
    function validName(name) {
        if (apply(indexOf, RESERVED, [name]) !== -1) return false;
        var c0 = name.charCodeAt(0);
        if (!(c0 >= 97 && c0 <= 122) || name.indexOf('-') < 0) return false;
        for (var i = 0; i < name.length; i++) {
            var c = name.charCodeAt(i);
            if (c >= 65 && c <= 90) return false;
            if (c < 0x2D || c === 0x2F || (c >= 0x3A && c <= 0x40) || (c >= 0x5B && c <= 0x5E) ||
                c === 0x60 || (c >= 0x7B && c <= 0xB6 && c !== 0xB7)) return false;
        }
        return true;
    }

    function localNameOf(id) { return StringCtor(tagName(id)).toLowerCase(); }

    function call(def, el, name, args) {
        var fn = def.callbacks[name];
        if (typeof fn !== 'function') return;
        try { apply(fn, el, args); }
        catch (err) { reportError(def.name + ' ' + name, err); }
    }

    // ---- upgrade (HTML "upgrade an element") ---------------------------------
    function upgrade(id, def) {
        var rec = apply(mapGet, records, [id]);
        if (rec && rec.state !== 'undefined') return;
        var el = makeElement(id);
        rec = { def: def, state: 'undefined', connected: false };
        apply(mapSet, records, [id, rec]);
        apply(push, constructing, [el]);
        var result;
        try {
            result = construct(def.ctor, []);
        } catch (err) {
            rec.state = 'failed';
            reportError(def.name + ' constructor', err);
            return;
        } finally {
            constructing.length -= 1;
        }
        if (result !== el) {
            rec.state = 'failed';
            reportError(def.name + ' constructor',
                domError('TypeError', 'the custom element constructor did not produce the element being upgraded'));
            return;
        }
        rec.state = 'custom';
        // Reactions queued by the upgrade, in order.
        for (var i = 0; i < def.observed.length; i++) {
            var v = getAttr(id, def.observed[i]);
            if (v != null) call(def, el, 'attributeChangedCallback', [def.observed[i], null, v]);
        }
        if (connectedHook(id)) {
            rec.connected = true;
            call(def, el, 'connectedCallback', []);
        }
    }

    function tryUpgrade(id, needConnected) {
        if (!anyDefined) return;
        var def = byName[localNameOf(id)];
        if (!def || def.extendsName) return;
        if (needConnected && !connectedHook(id)) return;
        upgrade(id, def);
    }

    // ---- constructible HTMLElement -------------------------------------------
    var NativeHTMLElement = globalThis.HTMLElement;
    var elemProto = NativeHTMLElement.prototype;
    function HTMLElement() {
        var nt = new.target;
        var def = nt === undefined ? undefined : apply(mapGet, byCtor, [nt]);
        if (def === undefined) throw new TypeErrorCtor('Illegal constructor');
        if (constructing.length) {
            var top = constructing[constructing.length - 1];
            if (top === ALREADY_CONSTRUCTED) {
                throw domError('TypeError', 'the custom element is already constructed');
            }
            setPrototypeOf(top, nt.prototype);
            constructing[constructing.length - 1] = ALREADY_CONSTRUCTED;
            return top;
        }
        var id = createElementHook(def.name);
        var el = makeElement(id);
        setPrototypeOf(el, nt.prototype);
        apply(mapSet, records, [id, { def: def, state: 'custom', connected: false }]);
        return el;
    }
    HTMLElement.prototype = elemProto;
    defineProperty(elemProto, 'constructor', { value: HTMLElement, writable: true, configurable: true });
    try { defineProperty(HTMLElement, 'name', { value: 'HTMLElement', configurable: true }); } catch (e) {}
    globalThis.HTMLElement = HTMLElement;

    // ---- reactions -------------------------------------------------------------
    // After a tree change: every custom element in the touched subtrees
    // whose connectedness flipped gets its callback; undefined ones that
    // are now connected get upgraded.
    function idsUnder(nodes) {
        var out = [];
        for (var i = 0; i < nodes.length; i++) {
            var n = nodes[i];
            if (!n) continue;
            if (n._isFragment) {
                var kids = n._fragmentChildren;
                for (var k = 0; k < kids.length; k++) {
                    if (kids[k] && typeof kids[k]._nodeId === 'number') {
                        var a = subtreeHook(kids[k]._nodeId);
                        for (var j = 0; j < a.length; j++) apply(push, out, [a[j]]);
                    }
                }
            } else if (typeof n._nodeId === 'number') {
                var b = subtreeHook(n._nodeId);
                for (var m = 0; m < b.length; m++) apply(push, out, [b[m]]);
            }
        }
        return out;
    }
    function settle(ids) {
        var seen = create(null);
        for (var i = 0; i < ids.length; i++) {
            var id = ids[i];
            if (seen[id]) continue;
            seen[id] = true;
            var rec = apply(mapGet, records, [id]);
            if (!rec || rec.state === 'undefined') { tryUpgrade(id, true); continue; }
            if (rec.state !== 'custom') continue;
            var now = connectedHook(id);
            if (now === rec.connected) continue;
            rec.connected = now;
            call(rec.def, makeElement(id), now ? 'connectedCallback' : 'disconnectedCallback', []);
        }
    }
    // `roots(self, args)` → the nodes whose subtrees the call may move.
    function wrapTree(proto, name, roots) {
        var orig = proto[name];
        if (typeof orig !== 'function') return;
        proto[name] = function () {
            if (!anyDefined) return apply(orig, this, arguments);
            var touched = roots(this, arguments);
            var before = idsUnder(touched);
            var result = apply(orig, this, arguments);
            var after = idsUnder(touched);
            apply(push, before, after);
            settle(before);
            return result;
        };
    }
    function wrapTreeSetter(proto, name, roots) {
        var desc = getOwnDesc(proto, name);
        if (!desc || !desc.set) return;
        var set = desc.set;
        defineProperty(proto, name, {
            get: desc.get,
            set: function (v) {
                if (!anyDefined) { apply(set, this, [v]); return; }
                var touched = roots(this, [v]);
                var before = idsUnder(touched);
                apply(set, this, [v]);
                apply(push, before, idsUnder(touched));
                settle(before);
            },
            configurable: true, enumerable: desc.enumerable,
        });
    }
    function args(list) { var out = []; for (var i = 0; i < list.length; i++) apply(push, out, [list[i]]); return out; }
    function selfAndArgs(self, a) { var out = args(a); apply(push, out, [self]); return out; }
    function onlySelf(self) { return [self]; }
    function parentOrSelf(self) { return [self.parentNode || self]; }

    var ElementProto = globalThis.Element.prototype;
    var CharProto = globalThis.CharacterData.prototype;
    wrapTree(elemProto, 'appendChild', function (s, a) { return [a[0]]; });
    wrapTree(elemProto, 'insertBefore', function (s, a) { return [a[0]]; });
    wrapTree(elemProto, 'removeChild', function (s, a) { return [a[0]]; });
    wrapTree(elemProto, 'replaceChild', function (s, a) { return [a[0], a[1]]; });
    wrapTreeSetter(elemProto, 'innerHTML', onlySelf);
    wrapTreeSetter(elemProto, 'textContent', onlySelf);
    var childNodeMethods = ['remove', 'before', 'after', 'replaceWith'];
    for (var ci = 0; ci < childNodeMethods.length; ci++) {
        wrapTree(ElementProto, childNodeMethods[ci], selfAndArgs);
        wrapTree(CharProto, childNodeMethods[ci], function (s, a) { return args(a); });
    }
    wrapTree(ElementProto, 'append', function (s, a) { return args(a); });
    wrapTree(ElementProto, 'prepend', function (s, a) { return args(a); });
    wrapTree(ElementProto, 'insertAdjacentElement', function (s, a) { return [a[1]]; });
    wrapTree(ElementProto, 'insertAdjacentHTML', parentOrSelf);

    // Attribute writes on an observed name.
    function observedOf(self) {
        if (typeof self._nodeId !== 'number') return null;
        var rec = apply(mapGet, records, [self._nodeId]);
        return rec && rec.state === 'custom' && rec.def.observed.length ? rec : null;
    }
    function wrapAttr(proto, name) {
        var orig = proto[name];
        if (typeof orig !== 'function') return;
        proto[name] = function (attr) {
            var rec = anyDefined ? observedOf(this) : null;
            if (!rec) return apply(orig, this, arguments);
            var n = StringCtor(attr).toLowerCase();
            var old = getAttr(this._nodeId, n);
            var result = apply(orig, this, arguments);
            var now = getAttr(this._nodeId, n);
            var watched = apply(indexOf, rec.def.observed, [n]) !== -1;
            if (watched && !(old == null && now == null)) {
                call(rec.def, this, 'attributeChangedCallback', [n, old == null ? null : old, now == null ? null : now]);
            }
            return result;
        };
    }
    wrapAttr(elemProto, 'setAttribute');
    wrapAttr(elemProto, 'removeAttribute');
    wrapAttr(elemProto, 'toggleAttribute');
    // Reflected properties and classList: compare the observed values.
    function snapshot(rec, id) {
        var out = [];
        for (var i = 0; i < rec.def.observed.length; i++) apply(push, out, [getAttr(id, rec.def.observed[i])]);
        return out;
    }
    function diff(rec, el, before) {
        var after = snapshot(rec, el._nodeId);
        for (var i = 0; i < after.length; i++) {
            if (before[i] !== after[i]) {
                call(rec.def, el, 'attributeChangedCallback', [rec.def.observed[i],
                    before[i] == null ? null : before[i], after[i] == null ? null : after[i]]);
            }
        }
    }
    var reflected = ['id', 'className', 'htmlFor', 'readOnly', 'noValidate', 'type', 'value', 'name',
        'placeholder', 'title', 'alt', 'href', 'src', 'rel', 'target', 'lang', 'dir', 'action',
        'autocomplete', 'pattern', 'accept', 'min', 'max', 'step', 'disabled', 'hidden', 'required',
        'multiple', 'autofocus', 'checked', 'selected', 'open', 'popover'];
    for (var ri = 0; ri < reflected.length; ri++) {
        (function (prop) {
            var desc = getOwnDesc(elemProto, prop);
            if (!desc || !desc.set) return;
            var set = desc.set;
            defineProperty(elemProto, prop, {
                get: desc.get,
                set: function (v) {
                    var rec = anyDefined ? observedOf(this) : null;
                    if (!rec) { apply(set, this, [v]); return; }
                    var before = snapshot(rec, this._nodeId);
                    apply(set, this, [v]);
                    diff(rec, this, before);
                },
                configurable: true, enumerable: desc.enumerable,
            });
        })(reflected[ri]);
    }
    // `dataset` writes (round 5 2a): same snapshot / diff around the
    // map's set and delete.
    var datasetDesc = getOwnDesc(elemProto, 'dataset');
    if (datasetDesc && datasetDesc.get) {
        var getDataset = datasetDesc.get;
        var ProxyCtor = Proxy, reflectSet = Reflect.set, reflectDelete = Reflect.deleteProperty;
        defineProperty(elemProto, 'dataset', {
            get: function () {
                var map = apply(getDataset, this, []);
                var rec = anyDefined ? observedOf(this) : null;
                if (!rec) return map;
                var el = this;
                function watched(op) {
                    return function (t, prop, value) {
                        var before = snapshot(rec, el._nodeId);
                        var r = op === 'set' ? reflectSet(map, prop, value) : reflectDelete(map, prop);
                        diff(rec, el, before);
                        return r;
                    };
                }
                return new ProxyCtor(map, { set: watched('set'), deleteProperty: watched('delete') });
            },
            configurable: true, enumerable: datasetDesc.enumerable,
        });
    }
    var classListDesc = getOwnDesc(elemProto, 'classList');
    if (classListDesc && classListDesc.get) {
        var getList = classListDesc.get;
        defineProperty(elemProto, 'classList', {
            get: function () {
                var list = apply(getList, this, []);
                var rec = anyDefined ? observedOf(this) : null;
                if (!rec) return list;
                var el = this, wrapped = {};
                for (var k in list) {
                    (function (key) {
                        var fn = list[key];
                        wrapped[key] = typeof fn !== 'function' ? fn : function () {
                            var before = snapshot(rec, el._nodeId);
                            var r = apply(fn, list, arguments);
                            diff(rec, el, before);
                            return r;
                        };
                    })(k);
                }
                return wrapped;
            },
            configurable: true, enumerable: classListDesc.enumerable,
        });
    }

    // createElement runs a defined element's constructor synchronously.
    var nativeCreate = doc.createElement;
    doc.createElement = function (tag) {
        if (anyDefined) {
            var def = byName[StringCtor(tag).toLowerCase()];
            if (def && !def.extendsName) {
                try {
                    var el = construct(def.ctor, []);
                    if (el && typeof el._nodeId === 'number') return el;
                    throw domError('TypeError', 'the custom element constructor did not return an element');
                } catch (err) {
                    reportError(def.name + ' constructor', err);
                    var failed = apply(nativeCreate, doc, [tag]);
                    apply(mapSet, records, [failed._nodeId, { def: def, state: 'failed', connected: false }]);
                    return failed;
                }
            }
        }
        return apply(nativeCreate, doc, arguments);
    };

    // `document.location` — the same object as `window.location` (a missing
    // member of `document`, not off-table; yna reads
    // `document.location.pathname` in a class field).
    defineProperty(doc, 'location', {
        get: function () { return globalThis.location; },
        configurable: true, enumerable: true,
    });

    // `Node.isConnected` — a missing member of an existing object (not
    // off-table); custom element code checks it in its callbacks.
    defineProperty(globalThis.Node.prototype, 'isConnected', {
        get: function () {
            return typeof this._nodeId === 'number' ? connectedHook(this._nodeId) : false;
        },
        configurable: true, enumerable: true,
    });

    // ---- CustomElementRegistry ------------------------------------------------
    function CustomElementRegistry() { throw new TypeErrorCtor('Illegal constructor'); }
    var registry = create(CustomElementRegistry.prototype);
    var defining = false;
    CustomElementRegistry.prototype.define = function (name, ctor, options) {
        name = StringCtor(name);
        if (typeof ctor !== 'function' || ctor.prototype === undefined) {
            throw new TypeErrorCtor("Failed to execute 'define' on 'CustomElementRegistry': The provided value is not a constructor.");
        }
        if (!validName(name)) {
            throw domError('SyntaxError', "Failed to execute 'define' on 'CustomElementRegistry': \"" + name + "\" is not a valid custom element name");
        }
        if (byName[name]) {
            throw domError('NotSupportedError', "Failed to execute 'define' on 'CustomElementRegistry': the name \"" + name + "\" has already been used with this registry");
        }
        if (apply(mapHas, byCtor, [ctor])) {
            throw domError('NotSupportedError', "Failed to execute 'define' on 'CustomElementRegistry': this constructor has already been used with this registry");
        }
        if (defining) {
            throw domError('NotSupportedError', "Failed to execute 'define' on 'CustomElementRegistry': a definition is running");
        }
        defining = true;
        var def;
        try {
            var proto = ctor.prototype;
            if (proto === null || typeof proto !== 'object') {
                throw new TypeErrorCtor("Failed to execute 'define': the constructor's prototype is not an object");
            }
            var callbacks = {};
            var names = ['connectedCallback', 'disconnectedCallback', 'adoptedCallback', 'attributeChangedCallback'];
            for (var i = 0; i < names.length; i++) {
                var cb = proto[names[i]];
                if (cb !== undefined && typeof cb !== 'function') {
                    throw new TypeErrorCtor("Failed to execute 'define': '" + names[i] + "' is not a function");
                }
                callbacks[names[i]] = cb;
            }
            var observed = [];
            if (typeof callbacks.attributeChangedCallback === 'function') {
                var list = ctor.observedAttributes;
                if (list !== undefined && list !== null) {
                    for (var a of list) apply(push, observed, [StringCtor(a).toLowerCase()]);
                }
            }
            var extendsName = options && options['extends'] != null ? StringCtor(options['extends']) : null;
            def = { name: name, ctor: ctor, callbacks: callbacks, observed: observed, extendsName: extendsName };
        } finally {
            defining = false;
        }
        byName[name] = def;
        apply(mapSet, byCtor, [ctor, def]);
        anyDefined = true;
        // Upgrade the connected elements of this name, in document order,
        // before returning.
        if (!extendsName) {
            var ids = documentHook();
            for (var j = 0; j < ids.length; j++) {
                if (localNameOf(ids[j]) === name) tryUpgrade(ids[j], true);
            }
        }
        var resolvers = waiting[name];
        if (resolvers) {
            delete waiting[name];
            for (var r = 0; r < resolvers.length; r++) resolvers[r](ctor);
        }
    };
    CustomElementRegistry.prototype.get = function (name) {
        var def = byName[StringCtor(name)];
        return def ? def.ctor : undefined;
    };
    CustomElementRegistry.prototype.getName = function (ctor) {
        var def = apply(mapGet, byCtor, [ctor]);
        return def ? def.name : null;
    };
    CustomElementRegistry.prototype.whenDefined = function (name) {
        name = StringCtor(name);
        if (!validName(name)) {
            return PromiseCtor.reject(domError('SyntaxError', "\"" + name + "\" is not a valid custom element name"));
        }
        var def = byName[name];
        if (def) return PromiseCtor.resolve(def.ctor);
        return new PromiseCtor(function (resolve) {
            (waiting[name] || (waiting[name] = [])).push(resolve);
        });
    };
    CustomElementRegistry.prototype.upgrade = function (root) {
        if (!root || typeof root._nodeId !== 'number') return;
        var ids = subtreeHook(root._nodeId);
        for (var i = 0; i < ids.length; i++) tryUpgrade(ids[i], false);
    };
    globalThis.CustomElementRegistry = CustomElementRegistry;
    defineProperty(globalThis, 'customElements', { value: registry, configurable: true, enumerable: true, writable: false });
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_are_dashed_elements_in_tree_order() {
        let d = crate::html::parse(
            "<html><body><x-a><p><x-b></x-b></p></x-a><x-c></x-c></body></html>",
        )
        .unwrap();
        let roots = d.roots().to_vec();
        let ids = custom_candidates(&d, &roots);
        let names: Vec<String> = ids
            .iter()
            .map(|id| {
                d.element_data(NodeId::from_raw(*id))
                    .unwrap()
                    .tag_name
                    .clone()
            })
            .collect();
        assert_eq!(names, ["x-a", "x-b", "x-c"]);
        assert!(connected(&d, NodeId::from_raw(ids[1])));
    }
}
