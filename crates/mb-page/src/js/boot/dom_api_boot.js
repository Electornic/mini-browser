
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
    var WeakMapCtor = WeakMap, weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;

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
    var clientRects = globalThis.__mb_elem_client_rects;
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
        if (typeof key !== 'string') return false;
        var n = +key;
        return n >>> 0 === n && '' + n === key && n !== 4294967295;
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
    // (The array's own ones, as WebIDL has it. They ask for `length` and the
    // next index each time, so they go along with a live list.)
    var arrayProto = Array.prototype;
    collectionProto[iteratorSymbol] = arrayProto[iteratorSymbol];
    defineCtor('HTMLCollection', collectionProto);

    var nodeListProto = create(Object.prototype);
    nodeListProto.item = collectionProto.item;
    nodeListProto.forEach = arrayProto.forEach;
    nodeListProto[iteratorSymbol] = collectionProto[iteratorSymbol];
    nodeListProto.values = arrayProto.values;
    nodeListProto.keys = arrayProto.keys;
    nodeListProto.entries = arrayProto.entries;
    defineCtor('NodeList', nodeListProto);

    // The handler object has the collection's root and the ids it last had.
    // The rest is shared, between all `childNodes` too: a page reads those of
    // every node it walks over.
    var liveTraps = {
        rootId: null, key: -1, list: null,
        ids: function () {
            var now = this.revision();
            if (now !== this.key) {
                this.list = collectIds(this.kind, this.rootId, this.arg);
                this.key = now;
            }
            return this.list;
        },
        get: function (target, prop, receiver) {
            if (prop === 'length') return this.ids().length;
            if (isIndex(prop)) {
                var list = this.ids(), i = +prop;
                return i < list.length ? this.make(list[i]) : undefined;
            }
            if (this.named && typeof prop === 'string' && !reflectHas(target, prop)) {
                var hit = apply(collectionProto.namedItem, receiver, [prop]);
                if (hit !== null) return hit;
            }
            return reflectGet(target, prop, receiver);
        },
        has: function (target, prop) {
            if (prop === 'length') return true;
            if (isIndex(prop)) return +prop < this.ids().length;
            return reflectHas(target, prop);
        },
        set: function (target, prop, value, receiver) {
            if (prop === 'length' || isIndex(prop)) return true;
            return reflectSet(target, prop, value, receiver);
        },
        ownKeys: function (target) {
            var keys = [], n = this.ids().length;
            for (var i = 0; i < n; i++) apply(push, keys, [StringCtor(i)]);
            var own = reflectOwnKeys(target);
            for (var j = 0; j < own.length; j++) apply(push, keys, [own[j]]);
            return keys;
        },
        getOwnPropertyDescriptor: function (target, prop) {
            if (isIndex(prop)) {
                var list = this.ids(), i = +prop;
                if (i >= list.length) return undefined;
                return {
                    value: this.make(list[i]), writable: false,
                    enumerable: true, configurable: true,
                };
            }
            return reflectGetOwn(target, prop);
        },
    };

    function trapsFor(kind, arg, proto, revision) {
        var traps = create(liveTraps);
        traps.kind = kind;
        traps.arg = arg;
        traps.revision = revision;
        traps.named = proto !== nodeListProto;
        traps.make = kind === CHILD_NODES ? makeNode : makeElement;
        return traps;
    }

    function liveCollection(kind, rootId, arg, proto, revision) {
        var handler = trapsFor(kind, arg, proto, revision);
        handler.rootId = rootId;
        return new ProxyCtor(create(proto), handler);
    }

    var BY_TAG = 0, BY_CLASS = 1, BY_NAME = 2;
    var CHILD_ELEMENTS = 4, CHILD_NODES = 5;

    // `childNodes` and `children`, the same object at every read. A page
    // empties a node with `while (kids.length) kids[0].remove()`.
    // `count`: how many there are, where that is known without a list (one
    // that a page fills by `list[list.length] = …` has a new one each time).
    function defineChildren(proto, name, kind, listProto, revision, set, count) {
        var lists = new WeakMapCtor();
        var traps = trapsFor(kind, '', listProto, revision || treeRevision);
        if (set) traps.set = set;
        var getFromList = traps.get;
        if (count) {
            traps.counted = -1;
            traps.get = function (target, prop, receiver) {
                if (prop !== 'length') return apply(getFromList, this, [target, prop, receiver]);
                var now = this.revision();
                if (now !== this.counted) {
                    this.count = count(this.rootId);
                    this.counted = now;
                }
                return this.count;
            };
        }
        defineProperty(proto, name, {
            get: function () {
                var list = apply(weakGet, lists, [this]);
                if (list === undefined) {
                    var handler = create(traps);
                    handler.rootId = this._nodeId;
                    list = new ProxyCtor(create(listProto), handler);
                    apply(weakSet, lists, [this, list]);
                }
                return list;
            },
            configurable: true, enumerable: true,
        });
    }
    defineChildren(globalThis.Node.prototype, 'childNodes', CHILD_NODES, nodeListProto);
    // (Texts and comments share one: they have none, and are half of a page.)
    var noNodes = liveCollection(CHILD_NODES, null, '', nodeListProto, function () { return 0; });
    defineProperty(charProto, 'childNodes', {
        get: function () { return noNodes; },
        configurable: true, enumerable: true,
    });
    defineChildren(htmlProto, 'children', CHILD_ELEMENTS, collectionProto);
    defineChildren(fragProto, 'children', CHILD_ELEMENTS, collectionProto);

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

    // Forms (compat round 7 1a — google and daum submit their search from
    // a keydown handler: `form.submit()`, `this.form`, `form.elements`).
    // `document.forms` is the live `<form>` collection; `form.elements`
    // the form's listed controls, `form=` owners outside it included
    // (keyed on every DOM write — `form=` is an attribute). Named access
    // (`form.elements.q`) comes with the collection.
    var BY_FORM = 3;
    defineProperty(doc, 'forms', {
        get: function () { return byTag(null, 'form'); },
        configurable: true, enumerable: true,
    });
    // `document.images` (round 8 — the MacBook corpus check found
    // `typeof document.images` undefined): the live `<img>` collection,
    // the same object on every read (HTML [SameObject]), named access by
    // id / name like `document.forms`.
    var imagesCollection = null;
    defineProperty(doc, 'images', {
        get: function () {
            if (imagesCollection === null) imagesCollection = byTag(null, 'img');
            return imagesCollection;
        },
        configurable: true, enumerable: true,
    });
    // `XPathResult` (10차 1단계 — google maps reads its constants
    // unguarded): the interface and its type constants only. There is no
    // XPath, so `document.evaluate` stays undefined and pages that test
    // it take their other path.
    if (typeof globalThis.XPathResult !== 'function') {
        var XPathResult = function () { throw new TypeError('Illegal constructor'); };
        var xpathTypes = ['ANY_TYPE', 'NUMBER_TYPE', 'STRING_TYPE', 'BOOLEAN_TYPE',
            'UNORDERED_NODE_ITERATOR_TYPE', 'ORDERED_NODE_ITERATOR_TYPE',
            'UNORDERED_NODE_SNAPSHOT_TYPE', 'ORDERED_NODE_SNAPSHOT_TYPE',
            'ANY_UNORDERED_NODE_TYPE', 'FIRST_ORDERED_NODE_TYPE'];
        for (var xi = 0; xi < xpathTypes.length; xi++) {
            defineProperty(XPathResult, xpathTypes[xi], { value: xi, enumerable: true });
            defineProperty(XPathResult.prototype, xpathTypes[xi], { value: xi, enumerable: true });
        }
        defineProperty(globalThis, 'XPathResult', { value: XPathResult, writable: true, configurable: true });
    }
    // `document.scripts` (10차 1단계 — ruliweb iterates it with
    // `for…of`): the live `<script>` collection, same object every read.
    var scriptsCollection = null;
    defineProperty(doc, 'scripts', {
        get: function () {
            if (scriptsCollection === null) scriptsCollection = byTag(null, 'script');
            return scriptsCollection;
        },
        configurable: true, enumerable: true,
    });
    var formProto = globalThis.HTMLFormElement.prototype;
    defineProperty(formProto, 'elements', {
        get: function () {
            return liveCollection(BY_FORM, this._nodeId, '', collectionProto, docRevision);
        },
        configurable: true, enumerable: true,
    });
    defineProperty(formProto, 'length', {
        get: function () { return this.elements.length; },
        configurable: true, enumerable: true,
    });
    // `form.q` / `form[0]` (compat round 7 4h — daum's search box finds
    // its hidden fields with `formEl[name]` and, finding none, added a
    // second `<input name=q>`, so the search URL carried `q` twice): a
    // form wrapper is a Proxy whose missing names fall to its controls
    // (`elements` by id or name, then by index). Unlike Chrome
    // ([LegacyOverrideBuiltIns]) a control never shadows a member or an
    // expando — `<input name=submit>` leaves `form.submit` callable;
    // engine code reads forms through these wrappers too.
    var formElementsGet = reflectGetOwn(formProto, 'elements').get;
    var setWrapperHook = globalThis.__mb_set_wrapper_hook;
    delete globalThis.__mb_set_wrapper_hook;
    setWrapperHook(formProto, function (wrapper) {
        return new ProxyCtor(wrapper, {
            get: function (target, prop, receiver) {
                if (typeof prop === 'string' && !reflectHas(target, prop)) {
                    var els = apply(formElementsGet, target, []);
                    if (isIndex(prop)) return els[prop];
                    var hit = apply(collectionProto.namedItem, els, [prop]);
                    if (hit !== null) return hit;
                }
                return reflectGet(target, prop, receiver);
            },
            has: function (target, prop) {
                if (reflectHas(target, prop)) return true;
                if (typeof prop !== 'string') return false;
                var els = apply(formElementsGet, target, []);
                if (isIndex(prop)) return +prop < els.length;
                return apply(collectionProto.namedItem, els, [prop]) !== null;
            },
        });
    });

    // ---- <select> and <option> -----------------------------------------
    // What is chosen is asked of the document each time (`select.rs`): an
    // option's `selected` is whether it is the chosen one, marked or not.
    var OPTIONS = 6, CHOSEN_OPTIONS = 7;
    var choose = take('__mb_select_choose'), selectOption = take('__mb_option_select');
    var isChosen = take('__mb_option_selected'), ownerOf = take('__mb_option_owner');
    var optionText = take('__mb_option_text'), countOptions = take('__mb_select_count');
    var optionIdAt = take('__mb_select_option_at'), indexOfOption = take('__mb_select_index_of');
    function take(name) {
        var native = globalThis[name];
        delete globalThis[name];
        return native;
    }
    function member(proto, name, get, set) {
        defineProperty(proto, name, { get: get, set: set, configurable: true, enumerable: true });
    }
    function toInt(value) { return value >> 0; }
    var optionCtor = globalThis.HTMLOptionElement, groupCtor = globalThis.HTMLOptGroupElement;
    function isOption(value) { return value instanceof optionCtor; }

    var selectProto = globalThis.HTMLSelectElement.prototype;
    var optionProto = globalThis.HTMLOptionElement.prototype;
    var optionsProto = create(collectionProto);
    defineCtor('HTMLOptionsCollection', optionsProto);
    var selectOfList = new WeakMapCtor();
    var elemRemoveChild = htmlProto.removeChild, elemReplaceChild = htmlProto.replaceChild;
    function optionAt(select, index) {
        var id = optionIdAt(select._nodeId, index);
        return id < 0 ? null : makeElement(id);
    }
    // Before an element, or the option of that number (whatever can be read
    // as one: an attribute's `'2'`).
    function placeOption(select, option, before) {
        if (!isOption(option) && !(option instanceof groupCtor)) {
            throw new TypeErrorCtor("Failed to execute 'add' on 'HTMLSelectElement': The " +
                "provided value is not of type '(HTMLOptGroupElement or HTMLOptionElement)'.");
        }
        if (before != null && before._nodeId == null) before = optionAt(select, toInt(before));
        if (before == null) {
            apply(elemAppend, select, [option]);
            return;
        }
        for (var at = before._nodeId; at != null && at !== select._nodeId;) at = nodeParent(at);
        if (at == null || before._nodeId === select._nodeId) {
            throw domError('NotFoundError', "Failed to execute 'add' on 'HTMLSelectElement': The " +
                'node before which the new node is to be inserted is not a descendant of this node.');
        }
        if (before !== option) apply(elemInsertBefore, parentOf(before), [option, before]);
    }
    function removeOption(select, index) {
        var option = optionAt(select, toInt(index));
        if (option) apply(elemRemoveChild, parentOf(option), [option]);
    }
    // `options.length = 0` empties the select, `options[i] = option` puts
    // one there (null: takes it away).
    function setLength(select, length) {
        length = length >>> 0;
        var count = countOptions(select._nodeId);
        var list = length < count ? collectIds(OPTIONS, select._nodeId, '') : null;
        for (var i = count - 1; i >= length; i--) {
            var option = makeElement(list[i]);
            apply(elemRemoveChild, parentOf(option), [option]);
        }
        // (Chrome's limit for a list made longer.)
        if (length > 100000) return;
        for (i = count; i < length; i++) {
            apply(elemAppend, select, [apply(createElement, doc, ['option'])]);
        }
    }
    defineChildren(selectProto, 'options', OPTIONS, optionsProto, treeRevision,
        function (target, prop, value, receiver) {
            var select = makeElement(this.rootId);
            if (prop === 'length') {
                setLength(select, value);
            } else if (isIndex(prop)) {
                if (value != null && !isOption(value)) {
                    throw new TypeErrorCtor("Failed to set an indexed property on " +
                        "'HTMLOptionsCollection': parameter 2 is not of type 'HTMLOptionElement'.");
                }
                if (value == null) {
                    removeOption(select, prop);
                } else if (+prop < this.get(target, 'length')) {
                    var old = optionAt(select, +prop);
                    apply(elemReplaceChild, parentOf(old), [value, old]);
                } else {
                    if (+prop > this.count) setLength(select, prop);
                    apply(elemAppend, select, [value]);
                }
            } else {
                return reflectSet(target, prop, value, receiver);
            }
            return true;
        }, countOptions);
    defineChildren(selectProto, 'selectedOptions', CHOSEN_OPTIONS, collectionProto, docRevision);
    var optionsGet = reflectGetOwn(selectProto, 'options').get;
    member(selectProto, 'options', function () {
        var list = apply(optionsGet, this, []);
        apply(weakSet, selectOfList, [list, this]);
        return list;
    });
    function selectOf(list) { return apply(weakGet, selectOfList, [list]); }
    member(selectProto, 'length', function () {
        return this.options.length;
    }, function (length) { setLength(this, length); });
    member(selectProto, 'selectedIndex', function () {
        return indexOfOption(this._nodeId);
    }, function (index) { choose(this._nodeId, toInt(index)); });
    member(selectProto, 'type', function () {
        return getAttr(this._nodeId, 'multiple') != null ? 'select-multiple' : 'select-one';
    });
    member(selectProto, 'size', function () {
        var size = +getAttr(this._nodeId, 'size');
        return size > 0 && size < 2147483648 ? toInt(size) : 0;
    }, function (size) { setAttr(this._nodeId, 'size', StringCtor(size >>> 0)); });
    selectProto.item = function (index) { return this.options.item(index); };
    selectProto.namedItem = function (name) { return this.options.namedItem(name); };
    selectProto.add = function (option, before) { placeOption(this, option, before); };
    // (Without a number it is any node's `remove()`.)
    selectProto.remove = function (index) {
        if (arguments.length === 0) return apply(remove, this, []);
        removeOption(this, index);
    };
    selectProto[iteratorSymbol] = arrayProto[iteratorSymbol];
    optionsProto.add = function (option, before) { placeOption(selectOf(this), option, before); };
    optionsProto.remove = function (index) { removeOption(selectOf(this), index); };
    member(optionsProto, 'selectedIndex', function () { return selectOf(this).selectedIndex; },
        function (index) { selectOf(this).selectedIndex = index; });
    // `select[2]`.
    setWrapperHook(selectProto, function (wrapper) {
        return new ProxyCtor(wrapper, {
            get: function (target, prop, receiver) {
                if (isIndex(prop)) return target.options[prop];
                return reflectGet(target, prop, receiver);
            },
            has: function (target, prop) {
                if (isIndex(prop)) return +prop < target.length;
                return reflectHas(target, prop);
            },
            set: function (target, prop, value, receiver) {
                if (isIndex(prop)) {
                    target.options[prop] = value;
                    return true;
                }
                return reflectSet(target, prop, value, receiver);
            },
        });
    });

    member(optionProto, 'selected', function () { return isChosen(this._nodeId); },
        function (on) { selectOption(this._nodeId, !!on); });
    member(optionProto, 'defaultSelected', function () {
        return getAttr(this._nodeId, 'selected') != null;
    }, function (on) {
        if (on) setAttr(this._nodeId, 'selected', '');
        else removeAttr(this._nodeId, 'selected');
    });
    member(optionProto, 'text', function () { return optionText(this._nodeId); },
        function (text) { this.textContent = StringCtor(text); });
    member(optionProto, 'label', function () {
        var label = getAttr(this._nodeId, 'label');
        return label == null || label === '' ? optionText(this._nodeId) : label;
    }, function (label) { setAttr(this._nodeId, 'label', StringCtor(label)); });
    member(optionProto, 'index', function () {
        var select = ownerOf(this._nodeId);
        return select < 0 ? 0 : indexOfOption(select, this._nodeId);
    });
    member(optionProto, 'form', function () {
        var select = ownerOf(this._nodeId);
        return select < 0 ? null : makeElement(select).form;
    });
    member(globalThis.HTMLOptGroupElement.prototype, 'label', function () {
        var label = getAttr(this._nodeId, 'label');
        return label == null ? '' : label;
    }, function (label) { setAttr(this._nodeId, 'label', StringCtor(label)); });
    // (An option marked but not chosen can't be told from a chosen one here:
    // `defaultSelected` alone marks nothing.)
    function Option(text, value, defaultSelected, selected) {
        if (new.target === undefined) {
            throw new TypeErrorCtor("Failed to construct 'Option': Please use the 'new' operator.");
        }
        var option = apply(createElement, doc, ['option']);
        if (text !== undefined && text !== '') option.textContent = StringCtor(text);
        if (value !== undefined) setAttr(option._nodeId, 'value', StringCtor(value));
        if (selected) setAttr(option._nodeId, 'selected', '');
        return option;
    }
    Option.prototype = optionProto;
    defineProperty(globalThis, 'Option', { value: Option, writable: true, configurable: true });

    // A `<textarea>`'s text is what it starts with; `value` is that until
    // something is typed (`Document::control_value`).
    var textareaProto = globalThis.HTMLTextAreaElement.prototype;
    member(textareaProto, 'defaultValue', function () { return this.textContent; },
        function (text) { this.textContent = StringCtor(text); });
    member(textareaProto, 'textLength', function () { return this.value.length; });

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
    // `removeAttributeNode` (compat round 6 1c, D7 — velog/React 19's
    // `while (attrs.length) el.removeAttributeNode(attrs[0])`): really
    // removes, and `attributes` is live, so that loop ends.
    elementProto.removeAttributeNode = function (attr) {
        var name = attr !== null && typeof attr === 'object' ? StringCtor(attr.name) : '';
        if (getAttr(this._nodeId, name) == null) {
            throw domError('NotFoundError', "removeAttributeNode: the attribute is not on this element");
        }
        removeAttr(this._nodeId, name);
        return attr;
    };
    // `getAttributeNode` / `setAttributeNode` (compat round 7 3h — google's
    // search box keydown handler): the same fresh Attr objects as
    // `attributes`. `setAttributeNode` takes any Attr-shaped object by its
    // name and value and returns the replaced one detached (no live value).
    defineProperty(elementProto, 'getAttributeNode', {
        value: function getAttributeNode(name) {
            var n = StringCtor(name).toLowerCase();
            return getAttr(this._nodeId, n) == null ? null : makeAttr(this._nodeId, n);
        },
        writable: true, configurable: true,
    });
    defineProperty(elementProto, 'setAttributeNode', {
        value: function setAttributeNode(attr) {
            if (attr === null || typeof attr !== 'object') {
                throw new TypeErrorCtor("Failed to execute 'setAttributeNode' on 'Element': parameter 1 is not of type 'Attr'.");
            }
            var n = StringCtor(attr.name).toLowerCase();
            var old = this.getAttributeNode(n);
            var oldValue = old === null ? null : old.value;
            setAttr(this._nodeId, n, StringCtor(attr.value));
            if (old === null) return null;
            var detached = create(attrProto);
            detached.name = n;
            detached.value = oldValue;
            return detached;
        },
        writable: true, configurable: true,
    });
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
    // `getAttributeNames()` / `hasAttributes()` (compat round 6 4c — mdn:
    // Lit's template preparation walks attributes with them; table-outside
    // 1/2 and 2/2 of step 4). Names in the element's attribute order.
    defineProperty(elementProto, 'getAttributeNames', {
        value: function getAttributeNames() {
            var names = attrNames(this._nodeId), out = [];
            for (var i = 0; i < names.length; i++) apply(push, out, [names[i]]);
            return out;
        },
        writable: true, configurable: true,
    });
    defineProperty(elementProto, 'hasAttributes', {
        value: function hasAttributes() { return attrNames(this._nodeId).length > 0; },
        writable: true, configurable: true,
    });

    // ---- ChildNode / ParentNode ----------------------------------------
    // Strings become Text nodes; nodes go through the element hooks
    // (fragments included — `appendChild` / `insertBefore` splice them).
    function toNode(value) {
        if (value !== null && typeof value === 'object' &&
            typeof value._nodeId === 'number') {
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
        return p == null ? null : makeNode(p);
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
    // A fragment is an arena node (compat round 6 1b): ParentNode works
    // on it as on an element.
    fragProto.append = elementProto.append;
    fragProto.prepend = elementProto.prepend;
    // ParentNode's element-child members and `replaceChildren` (compat
    // round 7 4h — github's <relative-time> renders its text into its
    // shadow root through `firstElementChild` / `replaceChildren` and threw
    // at the first, so every commit time kept the server's date). Old
    // children are detached (alive — 2a-keep), then the new ones go in;
    // MutationObserver sees one record per node, not Chrome's one.
    function elementChildIds(self) {
        var out = [];
        var id = nodeFirst(self._nodeId);
        while (id != null) {
            var n = makeNode(id);
            if (n !== null && n.nodeType === 1) apply(push, out, [id]);
            id = nodeNext(id);
        }
        return out;
    }
    var parentNodeProtos = [elementProto, fragProto];
    for (var pi = 0; pi < parentNodeProtos.length; pi++) {
        defineProperty(parentNodeProtos[pi], 'firstElementChild', {
            get: function () { var ids = elementChildIds(this); return ids.length ? makeNode(ids[0]) : null; },
            configurable: true, enumerable: true,
        });
        defineProperty(parentNodeProtos[pi], 'lastElementChild', {
            get: function () {
                var ids = elementChildIds(this);
                return ids.length ? makeNode(ids[ids.length - 1]) : null;
            },
            configurable: true, enumerable: true,
        });
        defineProperty(parentNodeProtos[pi], 'childElementCount', {
            get: function () { return elementChildIds(this).length; },
            configurable: true, enumerable: true,
        });
        parentNodeProtos[pi].replaceChildren = function () {
            var nodes = toNodes(arguments);
            var id = nodeFirst(this._nodeId);
            while (id != null) {
                var next = nodeNext(id);
                removeChildHook(this._nodeId, id);
                id = next;
            }
            insertAll(this, nodes, null);
        };
    }

    // ---- What jQuery reads off existing objects ---------------------------
    // Sizzle's setDocument only adopts a document whose nodeType is 9, and
    // its support tests clone fragments; both builds die without these.
    defineProperty(doc, 'nodeType', { value: 9, configurable: true, enumerable: true });
    defineProperty(doc, 'nodeName', { value: '#document', configurable: true, enumerable: true });
    defineProperty(doc, 'defaultView', { value: globalThis, configurable: true, enumerable: true });
    defineProperty(globalThis.Node.prototype, 'ownerDocument', {
        get: function () { return doc; }, configurable: true, enumerable: true,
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

    // ---- outerHTML (compat round 7 4h) -----------------------------------
    // Getter: the element's own markup (`__mb_elem_outer_html`, the
    // `innerHTML` serializer). Setter: the markup parsed in the parent's
    // context takes the element's place (`insertAdjacentHTML('beforebegin')`
    // then `remove()`); no parent — nothing happens; the document as parent
    // — NoModificationAllowedError (HTML).
    var outerHtml = globalThis.__mb_elem_outer_html;
    delete globalThis.__mb_elem_outer_html;
    defineProperty(elementProto, 'outerHTML', {
        get: function () { return outerHtml(this._nodeId); },
        set: function (v) {
            var parent = parentOf(this);
            if (parent === null) return;
            if (parent === doc) {
                throw domError('NoModificationAllowedError',
                    "Failed to set the 'outerHTML' property on 'Element': This element's parent is of type '#document', which is not an element node.");
            }
            this.insertAdjacentHTML('beforebegin', StringCtor(v));
            this.remove();
        },
        configurable: true, enumerable: true,
    });

    // ---- Geometry --------------------------------------------------------
    // One rectangle per box from the (one-frame-late) layout map; no box
    // (display:none, not laid out yet) → an empty list.
    elementProto.getClientRects = function () {
        var m = boxMetrics(this._nodeId);
        var list = [];
        // One rectangle per line for an inline laid out across lines
        // (compat round 7 3g).
        var lines = m ? clientRects(this._nodeId) : null;
        if (lines) {
            for (var i = 0; i + 3 < lines.length; i += 4) {
                apply(push, list, [{
                    x: lines[i], y: lines[i + 1], width: lines[i + 2], height: lines[i + 3],
                    left: lines[i], top: lines[i + 1],
                    right: lines[i] + lines[i + 2], bottom: lines[i + 1] + lines[i + 3],
                }]);
            }
        } else if (m) {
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
        d.createComment = doc.createComment;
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
        var detachedImages = null;
        defineProperty(d, 'images', {
            get: function () {
                if (!html) return null;
                if (detachedImages === null) detachedImages = byTag(html._nodeId, 'img');
                return detachedImages;
            },
            configurable: true, enumerable: true,
        });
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
    // Is the node in a `createHTMLDocument()`/`DOMParser` document (no
    // window)? `<body on*>` forwarding asks (`dom_bootstrap.js`).
    globalThis.__mb_in_detached_document = function (id) {
        for (var up = nodeParent(id); up != null; up = nodeParent(id)) id = up;
        return apply(mapGet, detachedRoots, [id]) !== undefined;
    };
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
    // have their root.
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
    // nodes, otherwise the topmost ancestor. A node inside a fragment
    // answers the fragment (an arena node since compat round 6 1b), one in
    // a shadow tree its shadow root — or, with `{ composed: true }`, the
    // host's root (minimal shadow roots, round 6).
    var shadowHost = globalThis.__mb_shadow_host;
    function getRootNode(options) {
        if (this === doc || apply(weakSetHas, detachedDocs, [this])) return this;
        var id = this._nodeId;
        if (id == null) return this;
        var composed = options != null && !!options.composed;
        for (;;) {
            for (var up = nodeParent(id); up != null; up = nodeParent(id)) id = up;
            var host = composed ? shadowHost(id) : null;
            if (host == null) break;
            id = host;
        }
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
