
(function () {
    var apply = Reflect.apply;
    var construct = Reflect.construct;
    var setPrototypeOf = Object.setPrototypeOf;
    var ownKeys = Reflect.ownKeys;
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
    var childIds = globalThis.__mb_node_child_nodes;
    var documentHook = globalThis.__mb_ce_document;
    var connectedHook = globalThis.__mb_ce_connected;
    var definedHook = globalThis.__mb_ce_defined;
    delete globalThis.__mb_ce_defined;
    delete globalThis.__mb_ce_subtree;
    delete globalThis.__mb_ce_document;
    delete globalThis.__mb_ce_connected;
    var createElementHook = globalThis.__mb_doc_create_element;
    var getAttr = globalThis.__mb_elem_get_attribute;
    var setAttr = globalThis.__mb_elem_set_attribute;
    var tagName = globalThis.__mb_elem_tag_name;
    var makeElement = globalThis.__mb_make_element;
    var reportError = globalThis.__mb_report_error;
    // Round 6 P2: reactions run under the script that defined the element.
    var survey = globalThis.__mb_survey, stops = globalThis.__mb_stops;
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
    // Wrappers being upgraded: one stack per definition (HTML "definition's
    // construction stack", `def.construction`) — a constructor that makes
    // another kind of custom element (`document.createElement('dom-if')`,
    // `new Other()`) after its `super()` gets a new element, not "already
    // constructed" (10차 — youtube's Polymer `dom-if`, s10-5).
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
        survey.enter(def.src);
        try { apply(fn, el, args); }
        catch (err) { reportError(def.name + ' ' + name, err); }
        finally { survey.leave(); }
    }

    // ---- upgrade (HTML "upgrade an element") ---------------------------------
    function upgrade(id, def) {
        var rec = apply(mapGet, records, [id]);
        if (rec && rec.state !== 'undefined') return;
        var el = makeElement(id);
        rec = { def: def, state: 'undefined', connected: false };
        apply(mapSet, records, [id, rec]);
        var stack = def.construction;
        apply(push, stack, [el]);
        var result;
        try {
            result = construct(def.ctor, []);
        } catch (err) {
            rec.state = 'failed';
            reportError(def.name + ' constructor', err);
            return;
        } finally {
            stack.length -= 1;
        }
        if (result !== el) {
            rec.state = 'failed';
            reportError(def.name + ' constructor',
                domError('TypeError', 'the custom element constructor did not produce the element being upgraded'));
            return;
        }
        rec.state = 'custom';
        definedHook(id);
        // Reactions queued by the upgrade, in order.
        var reactions = [];
        for (var i = 0; i < def.observed.length; i++) apply(push, reactions, [def.observed[i]]);
        apply(push, reactions, [null]);
        stops.each(reactions, function (name) {
            if (name !== null) {
                var v = getAttr(id, name);
                if (v != null) call(def, el, 'attributeChangedCallback', [name, null, v]);
            } else if (connectedHook(id) && !rec.connected) {
                rec.connected = true;
                call(def, el, 'connectedCallback', []);
            }
        });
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
        var stack = def.construction;
        if (stack.length) {
            var top = stack[stack.length - 1];
            if (top === ALREADY_CONSTRUCTED) {
                throw domError('TypeError', 'the custom element is already constructed');
            }
            setPrototypeOf(top, nt.prototype);
            stack[stack.length - 1] = ALREADY_CONSTRUCTED;
            return top;
        }
        var id = createElementHook(def.name);
        var el = makeElement(id);
        setPrototypeOf(el, nt.prototype);
        apply(mapSet, records, [id, { def: def, state: 'custom', connected: false }]);
        definedHook(id);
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
            if (typeof n._nodeId === 'number' && n.nodeType === 11) {
                // Its children, taken before the insertion empties it.
                var kids = childIds(n._nodeId);
                for (var k = 0; k < kids.length; k++) {
                    var a = subtreeHook(kids[k]);
                    for (var j = 0; j < a.length; j++) apply(push, out, [a[j]]);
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
        stops.each(ids, function (id) {
            if (seen[id]) return;
            seen[id] = true;
            var rec = apply(mapGet, records, [id]);
            if (!rec || rec.state === 'undefined') { tryUpgrade(id, true); return; }
            if (rec.state !== 'custom') return;
            var now = connectedHook(id);
            if (now === rec.connected) return;
            rec.connected = now;
            call(rec.def, makeElement(id), now ? 'connectedCallback' : 'disconnectedCallback', []);
        });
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
    // `replaceChildren`: the children it drops and the nodes it puts in.
    function childrenAndArgs(self, a) {
        var out = [];
        for (var c = self.firstChild; c; c = c.nextSibling) apply(push, out, [c]);
        apply(push, out, args(a));
        return out;
    }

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
    wrapTree(ElementProto, 'replaceChildren', childrenAndArgs);
    wrapTree(ElementProto, 'insertAdjacentElement', function (s, a) { return [a[1]]; });
    wrapTree(ElementProto, 'insertAdjacentHTML', parentOrSelf);
    // A shadow root's own copies of the tree methods (compat round 6 4b —
    // components rendered into a shadow tree connect and upgrade).
    var ShadowRootProto = globalThis.ShadowRoot.prototype;
    wrapTree(ShadowRootProto, 'appendChild', function (s, a) { return [a[0]]; });
    wrapTree(ShadowRootProto, 'insertBefore', function (s, a) { return [a[0]]; });
    wrapTree(ShadowRootProto, 'removeChild', function (s, a) { return [a[0]]; });
    wrapTree(ShadowRootProto, 'replaceChild', function (s, a) { return [a[0], a[1]]; });
    wrapTree(ShadowRootProto, 'append', function (s, a) { return args(a); });
    wrapTree(ShadowRootProto, 'prepend', function (s, a) { return args(a); });
    wrapTree(ShadowRootProto, 'replaceChildren', childrenAndArgs);
    wrapTreeSetter(ShadowRootProto, 'innerHTML', onlySelf);
    wrapTreeSetter(ShadowRootProto, 'textContent', onlySelf);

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
    // The namespaced attribute methods (10차 고침 묶음 — youtube's player
    // sets `xlink:href` with `setAttributeNS` and stops when it is missing,
    // s10-3). The engine's attributes have no namespace: the parser keeps
    // only the local name (`xlink:href` → `href`, mb-dom html.rs), so these
    // do the same — the namespace is dropped and a prefix cut off. Defined
    // here, after every wrapper, so they go through the same
    // `setAttribute` / `removeAttribute` the page sees at startup (script
    // `src` insertion, `attributeChangedCallback`) — captured now, never
    // looked up on a page-modifiable object later.
    var setAttributeAll = elemProto.setAttribute;
    var removeAttributeAll = elemProto.removeAttribute;
    var strIndexOf = String.prototype.indexOf, strSlice = String.prototype.slice;
    function localName(qualified) {
        var q = StringCtor(qualified);
        var colon = apply(strIndexOf, q, [':']);
        return colon === -1 ? q : apply(strSlice, q, [colon + 1]);
    }
    elemProto.setAttributeNS = function (namespace, qualifiedName, value) {
        return apply(setAttributeAll, this, [localName(qualifiedName), value]);
    };
    elemProto.getAttributeNS = function (namespace, name) {
        var v = getAttr(this._nodeId, StringCtor(name));
        return v == null ? null : v;
    };
    elemProto.hasAttributeNS = function (namespace, name) {
        return getAttr(this._nodeId, StringCtor(name)) != null;
    };
    elemProto.removeAttributeNS = function (namespace, name) {
        return apply(removeAttributeAll, this, [StringCtor(name)]);
    };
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
    var CLASS_LIST_WRITES = { add: 1, remove: 1, toggle: 1, replace: 1 };
    if (classListDesc && classListDesc.get) {
        var getList = classListDesc.get;
        defineProperty(elemProto, 'classList', {
            get: function () {
                var list = apply(getList, this, []);
                var rec = anyDefined ? observedOf(this) : null;
                if (!rec) return list;
                // Every own member, the iterator and the live accessors
                // (`length`, `value`) included; methods and the `value`
                // setter report observed changes (Codex #71).
                var el = this, wrapped = {}, keys = ownKeys(list);
                for (var k = 0; k < keys.length; k++) {
                    (function (key) {
                        var d = getOwnDesc(list, key);
                        var report = function (fn) {
                            return function () {
                                var before = snapshot(rec, el._nodeId);
                                var r = apply(fn, list, arguments);
                                diff(rec, el, before);
                                return r;
                            };
                        };
                        if (d.get || d.set) {
                            defineProperty(wrapped, key, {
                                get: d.get ? function () { return apply(d.get, list, []); } : undefined,
                                set: d.set ? report(d.set) : undefined,
                                configurable: true, enumerable: d.enumerable,
                            });
                        } else if (typeof d.value !== 'function') {
                            wrapped[key] = d.value;
                        } else if (CLASS_LIST_WRITES[key] === 1) {
                            wrapped[key] = report(d.value);
                        } else {
                            // A read (`forEach`, `item`, an iterator…) — its
                            // callback's own writes report themselves
                            // (Codex #71).
                            // Called on the wrapper, so `forEach` hands its
                            // callback this list, not the bare one.
                            var read = d.value;
                            wrapped[key] = function () { return apply(read, wrapped, arguments); };
                        }
                    })(keys[k]);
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

    // `iframe.contentWindow` (compat round 6 1c, D7 — approximation): no
    // frames are loaded, so a connected iframe gets a stand-in whose
    // `postMessage` does nothing — what a sender can observe of a
    // cross-origin frame anyway (send and done). Disconnected: `null`.
    var frameWindows = new WeakMap();
    var weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;
    defineProperty(globalThis.HTMLIFrameElement.prototype, 'contentWindow', {
        get: function () {
            if (typeof this._nodeId !== 'number' || !connectedHook(this._nodeId)) return null;
            var w = apply(weakGet, frameWindows, [this]);
            if (w === undefined) {
                w = create(null);
                defineProperty(w, 'postMessage', { value: function () {}, enumerable: true });
                defineProperty(w, 'closed', { value: false, enumerable: true });
                defineProperty(w, 'parent', { value: globalThis, enumerable: true });
                defineProperty(w, 'top', { value: globalThis, enumerable: true });
                apply(weakSet, frameWindows, [this, w]);
            }
            return w;
        },
        configurable: true, enumerable: true,
    });

    // `iframe.srcdoc` reflects its attribute: `f.srcdoc = '<p>…'` is how
    // editors and ad tags fill a frame.
    defineProperty(globalThis.HTMLIFrameElement.prototype, 'srcdoc', {
        get: function () {
            var v = typeof this._nodeId === 'number' ? getAttr(this._nodeId, 'srcdoc') : null;
            return v == null ? '' : v;
        },
        set: function (v) {
            if (typeof this._nodeId === 'number') setAttr(this._nodeId, 'srcdoc', '' + v);
        },
        configurable: true, enumerable: true,
    });

    // ---- CustomElementRegistry ------------------------------------------------
    function CustomElementRegistry() { throw new TypeErrorCtor('Illegal constructor'); }
    var registry = create(CustomElementRegistry.prototype);
    var defining = false;
    function settleWaiting(name) {
        var resolvers = waiting[name];
        if (!resolvers) return;
        delete waiting[name];
        for (var r = 0; r < resolvers.length; r++) resolvers[r](byName[name].ctor);
    }
    stops.onStop(function () {
        defining = false;
        for (var name in byName) {
            byName[name].construction.length = 0;
            settleWaiting(name);
        }
    });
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
            def = { name: name, ctor: ctor, callbacks: callbacks, observed: observed, extendsName: extendsName, src: survey.src(), construction: [] };
        } finally {
            defining = false;
        }
        byName[name] = def;
        apply(mapSet, byCtor, [ctor, def]);
        anyDefined = true;
        // Upgrade the connected elements of this name, in document order,
        // before returning.
        if (!extendsName) {
            stops.each(documentHook(), function (id) {
                if (localNameOf(id) === name) tryUpgrade(id, true);
            });
        }
        settleWaiting(name);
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
        stops.each(subtreeHook(root._nodeId), function (id) { tryUpgrade(id, false); });
    };
    // `document.write` (10th survey A6): the host put these subtrees in
    // without a tree method — upgrade and connect what is in them, as the
    // wrappers above do after an insertion.
    defineProperty(globalThis, '__mb_ce_settle_inserted', {
        value: function (rootIds) {
            if (!anyDefined) return;
            var ids = [];
            for (var i = 0; i < rootIds.length; i++) {
                var under = subtreeHook(rootIds[i]);
                for (var j = 0; j < under.length; j++) apply(push, ids, [under[j]]);
            }
            settle(ids);
        },
        writable: false, configurable: false, enumerable: false,
    });
    globalThis.CustomElementRegistry = CustomElementRegistry;
    defineProperty(globalThis, 'customElements', { value: registry, configurable: true, enumerable: true, writable: false });
})();
