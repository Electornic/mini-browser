
(function () {
    // Shared prototypes from the dom_globals.rs constructor ladder. Every
    // wrapper inherits from one of these; the accessors/methods below are
    // installed ONCE here and read `this._nodeId`. See the module header
    // for the full rationale (SPA Tier 1 #5 — prototype inheritance).
    var nodeProto = globalThis.Node.prototype;
    var elemProto = globalThis.HTMLElement.prototype;
    var textProto = globalThis.Text.prototype;
    var commentProto = globalThis.Comment.prototype;
    var charProto = globalThis.CharacterData.prototype;
    var fragProto = globalThis.DocumentFragment.prototype;

    // `el.onclick = fn` style event-handler IDL attributes store the
    // current handler here, keyed by nodeId then event type, so the getter
    // can return it and a re-assignment can unregister the previous one.
    // The handler is also a normal entry in the event.rs listener registry
    // (added/removed via the same hooks), so dispatch treats it like any
    // addEventListener handler. Not pruned on node removal (same bounded
    // leak as the listener registry itself).
    var onHandlers = Object.create(null);

    // ---- Node.prototype: node-level tree traversal -------------------
    // Inherited by BOTH element and text wrappers (their protos chain to
    // Node.prototype). Returns are routed through makeNode so a text child
    // comes back as a Text wrapper, an element child as an Element wrapper.
    Object.defineProperty(nodeProto, 'parentNode', {
        get: function () { return makeNode(globalThis.__mb_node_parent(this._nodeId)); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(nodeProto, 'firstChild', {
        get: function () { return makeNode(globalThis.__mb_node_first_child(this._nodeId)); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(nodeProto, 'lastChild', {
        get: function () { return makeNode(globalThis.__mb_node_last_child(this._nodeId)); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(nodeProto, 'nextSibling', {
        get: function () { return makeNode(globalThis.__mb_node_next_sibling(this._nodeId)); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(nodeProto, 'previousSibling', {
        get: function () { return makeNode(globalThis.__mb_node_prev_sibling(this._nodeId)); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(nodeProto, 'childNodes', {
        get: function () {
            var ids = globalThis.__mb_node_child_nodes(this._nodeId);
            var out = [];
            for (var i = 0; i < ids.length; i++) out.push(makeNode(ids[i]));
            return out;
        },
        configurable: true, enumerable: true,
    });

    // ---- HTMLElement.prototype: accessors ----------------------------
    Object.defineProperty(elemProto, 'nodeType', {
        value: 1, writable: false, configurable: true, enumerable: false,
    });
    Object.defineProperty(elemProto, 'tagName', {
        get: function () { return globalThis.__mb_elem_tag_name(this._nodeId); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'textContent', {
        get: function () {
            if (!globalThis.__mb_elem_text_content_alive(this._nodeId)) return null;
            return globalThis.__mb_elem_text_content(this._nodeId);
        },
        set: function (v) { globalThis.__mb_elem_set_text_content(this._nodeId, String(v)); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'children', {
        get: function () {
            var ids = globalThis.__mb_elem_children(this._nodeId);
            var out = [];
            for (var i = 0; i < ids.length; i++) out.push(makeElement(ids[i]));
            return out;
        },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'parentElement', {
        get: function () {
            var pid = globalThis.__mb_elem_parent_element(this._nodeId);
            return pid == null ? null : makeElement(pid);
        },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'previousElementSibling', {
        get: function () {
            var sid = globalThis.__mb_elem_previous_element_sibling(this._nodeId);
            return sid == null ? null : makeElement(sid);
        },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'nextElementSibling', {
        get: function () {
            var sid = globalThis.__mb_elem_next_element_sibling(this._nodeId);
            return sid == null ? null : makeElement(sid);
        },
        configurable: true, enumerable: true,
    });
    // Text and comments have them too (DOM `NonDocumentTypeChildNode` on
    // `CharacterData` — compat round 6 4c, mdn: Lit hydration reads the
    // element after a `<!--lit-node N-->` marker; table-outside 2/2).
    Object.defineProperty(charProto, 'previousElementSibling',
        Object.getOwnPropertyDescriptor(elemProto, 'previousElementSibling'));
    Object.defineProperty(charProto, 'nextElementSibling',
        Object.getOwnPropertyDescriptor(elemProto, 'nextElementSibling'));
    Object.defineProperty(elemProto, 'classList', {
        get: function () { return makeClassList(this._nodeId); },
        configurable: true, enumerable: true,
    });
    // `el.style = "…"` writes `cssText` (CSSOM [PutForwards=cssText] —
    // compat round 7 4h-4: daum's sticky header does it; with no setter a
    // strict-mode write threw).
    Object.defineProperty(elemProto, 'style', {
        get: function () { return makeStyle(this._nodeId); },
        set: function (v) { makeStyle(this._nodeId).cssText = String(v); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'value', {
        get: function () { return globalThis.__mb_elem_value(this._nodeId); },
        set: function (v) { globalThis.__mb_elem_set_value(this._nodeId, String(v)); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'innerHTML', {
        get: function () { return globalThis.__mb_elem_inner_html(this._nodeId); },
        set: function (v) { globalThis.__mb_elem_set_inner_html(this._nodeId, String(v)); },
        configurable: true, enumerable: true,
    });

    // ---- HTMLElement.prototype: methods ------------------------------
    elemProto.getAttribute = function (name) {
        var v = globalThis.__mb_elem_get_attribute(this._nodeId, String(name));
        return v == null ? null : v;
    };
    elemProto.setAttribute = function (name, value) {
        globalThis.__mb_elem_set_attribute(this._nodeId, String(name), String(value));
    };
    elemProto.hasAttribute = function (name) {
        return globalThis.__mb_elem_get_attribute(this._nodeId, String(name)) != null;
    };
    elemProto.toggleAttribute = function (name, force) {
        var present = this.hasAttribute(name);
        var want = (force === undefined) ? !present : !!force;
        if (want && !present) globalThis.__mb_elem_set_attribute(this._nodeId, String(name), '');
        if (!want && present) globalThis.__mb_elem_remove_attribute(this._nodeId, String(name));
        return want;
    };
    // A DocumentFragment is an arena node (compat round 6 1b): the Rust
    // hooks move its children in, in order, and leave it empty.
    elemProto.appendChild = function (child) {
        globalThis.__mb_elem_append_child(this._nodeId, child._nodeId);
        return child;
    };
    elemProto.removeChild = function (child) {
        globalThis.__mb_elem_remove_child(this._nodeId, child._nodeId);
        return child;
    };
    elemProto.insertBefore = function (newNode, refNode) {
        var refId = (refNode == null) ? null : refNode._nodeId;
        globalThis.__mb_elem_insert_before(this._nodeId, newNode._nodeId, refId);
        return newNode;
    };
    elemProto.replaceChild = function (newNode, oldNode) {
        globalThis.__mb_elem_replace_child(this._nodeId, newNode._nodeId, oldNode._nodeId);
        return oldNode;
    };
    // Every arena node clones the same way — elements, text and comments
    // (compat round 6 1a; text used to have no `cloneNode`).
    nodeProto.cloneNode = function (deep) {
        var newId = globalThis.__mb_elem_clone_node(this._nodeId, !!deep);
        return makeNode(newId);
    };
    elemProto.cloneNode = nodeProto.cloneNode;
    elemProto.matches = function (selector) {
        return globalThis.__mb_elem_matches(this._nodeId, String(selector));
    };
    elemProto.closest = function (selector) {
        var hit = globalThis.__mb_elem_closest(this._nodeId, String(selector));
        return hit == null ? null : makeElement(hit);
    };
    elemProto.querySelector = function (selector) {
        var hit = globalThis.__mb_elem_query_selector(this._nodeId, String(selector));
        return hit == null ? null : makeElement(hit);
    };
    elemProto.querySelectorAll = function (selector) {
        var ids = globalThis.__mb_elem_query_selector_all(this._nodeId, String(selector));
        var out = [];
        for (var i = 0; i < ids.length; i++) out.push(makeElement(ids[i]));
        return out;
    };
    // addEventListener / removeEventListener / dispatchEvent are installed
    // on this prototype by `event.rs` (one definition for every target).

    // ---- Layout geometry ---------------------------------------------
    // All four reads hit the same hook (one map lookup each). Metrics are
    // [x, y, w, h, clientW, clientH, borderW, borderH] or null (no box
    // yet): the first four where the box paints (transforms applied —
    // compat round 7 1d), the last two its layout size.
    elemProto.getBoundingClientRect = function () {
        var m = globalThis.__mb_elem_box_metrics(this._nodeId);
        var x = m ? m[0] : 0, y = m ? m[1] : 0;
        var w = m ? m[2] : 0, h = m ? m[3] : 0;
        return {
            x: x, y: y, width: w, height: h,
            left: x, top: y, right: x + w, bottom: y + h,
        };
    };
    Object.defineProperty(elemProto, 'offsetWidth', {
        get: function () {
            var m = globalThis.__mb_elem_box_metrics(this._nodeId);
            return m ? Math.round(m[6]) : 0;
        },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'offsetHeight', {
        get: function () {
            var m = globalThis.__mb_elem_box_metrics(this._nodeId);
            return m ? Math.round(m[7]) : 0;
        },
        configurable: true, enumerable: true,
    });
    // offsetParent / offsetLeft / offsetTop (compat round 7 3h): the hook
    // answers [parent id or -1, left, top] from the same layout rects
    // (CSSOM View; `element.rs` `offset_metrics`).
    Object.defineProperty(elemProto, 'offsetParent', {
        get: function () {
            var m = globalThis.__mb_elem_offset(this._nodeId);
            return m && m[0] >= 0 ? makeElement(m[0]) : null;
        },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'offsetLeft', {
        get: function () {
            var m = globalThis.__mb_elem_offset(this._nodeId);
            return m ? Math.round(m[1]) : 0;
        },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'offsetTop', {
        get: function () {
            var m = globalThis.__mb_elem_offset(this._nodeId);
            return m ? Math.round(m[2]) : 0;
        },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'clientWidth', {
        get: function () {
            var m = globalThis.__mb_elem_box_metrics(this._nodeId);
            return m ? Math.round(m[4]) : 0;
        },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'clientHeight', {
        get: function () {
            var m = globalThis.__mb_elem_box_metrics(this._nodeId);
            return m ? Math.round(m[5]) : 0;
        },
        configurable: true, enumerable: true,
    });

    // ---- HTMLElement.prototype: reflected props + removeAttribute -----
    elemProto.removeAttribute = function (name) {
        globalThis.__mb_elem_remove_attribute(this._nodeId, String(name));
    };
    // className reflects the `class` attribute. React assigns it directly
    // (`dom.className = 'a b'`) rather than going through classList.
    Object.defineProperty(elemProto, 'className', {
        get: function () {
            var v = globalThis.__mb_elem_get_attribute(this._nodeId, 'class');
            return v == null ? '' : v;
        },
        set: function (v) {
            globalThis.__mb_elem_set_attribute(this._nodeId, 'class', v == null ? '' : String(v));
        },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'id', {
        get: function () {
            var v = globalThis.__mb_elem_get_attribute(this._nodeId, 'id');
            return v == null ? '' : v;
        },
        set: function (v) {
            globalThis.__mb_elem_set_attribute(this._nodeId, 'id', v == null ? '' : String(v));
        },
        configurable: true, enumerable: true,
    });
    // localName: lowercase tag (Preact matches existing DOM children
    // against it when reusing them on render/hydrate). Every element we
    // create is an HTML element, hence the fixed namespace.
    Object.defineProperty(elemProto, 'localName', {
        get: function () {
            return String(globalThis.__mb_elem_tag_name(this._nodeId)).toLowerCase();
        },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'namespaceURI', {
        value: 'http://www.w3.org/1999/xhtml', writable: false, configurable: true, enumerable: true,
    });
    // nodeName == uppercase tag for elements; nodeValue is null (spec).
    Object.defineProperty(elemProto, 'nodeName', {
        get: function () { return globalThis.__mb_elem_tag_name(this._nodeId); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(elemProto, 'nodeValue', {
        get: function () { return null; },
        set: function () { /* no-op: elements have no nodeValue */ },
        configurable: true, enumerable: true,
    });

    // Reflected IDL attributes. Frameworks set these as properties
    // (`el.type = 'checkbox'`, `el.checked = true`, `el.disabled = x`) and
    // never call setAttribute, while style matching, layout, form
    // submission and the agent's observation all read the content
    // attribute — so each property writes straight through to it.
    // `checked` / `selected` deviate from the spec (there the attribute is
    // only the *default* state): this engine keeps live checkedness in the
    // attribute itself (a click toggles it), so the property must too.
    function reflectString(prop, attr) {
        Object.defineProperty(elemProto, prop, {
            get: function () {
                var v = globalThis.__mb_elem_get_attribute(this._nodeId, attr);
                return v == null ? '' : v;
            },
            set: function (v) {
                globalThis.__mb_elem_set_attribute(this._nodeId, attr, v == null ? '' : String(v));
            },
            configurable: true, enumerable: true,
        });
    }
    // `checked`/`selected` are IDL state in Chrome — the `_state`
    // writers queue no MutationObserver record (compat round 6 2a).
    var stateProps = { checked: true, selected: true };
    function reflectBool(prop, attr) {
        var setName = stateProps[prop] ? '__mb_elem_set_attribute_state' : '__mb_elem_set_attribute';
        var removeName = stateProps[prop] ? '__mb_elem_remove_attribute_state' : '__mb_elem_remove_attribute';
        Object.defineProperty(elemProto, prop, {
            get: function () {
                return globalThis.__mb_elem_get_attribute(this._nodeId, attr) != null;
            },
            set: function (v) {
                if (v) globalThis[setName](this._nodeId, attr, '');
                else globalThis[removeName](this._nodeId, attr);
            },
            configurable: true, enumerable: true,
        });
    }
    var stringProps = [
        'name', 'placeholder', 'title', 'alt', 'href', 'src', 'rel', 'target',
        'lang', 'dir', 'action', 'autocomplete', 'pattern', 'accept', 'min',
        'max', 'step',
    ];
    for (var si = 0; si < stringProps.length; si++) {
        reflectString(stringProps[si], stringProps[si]);
    }
    reflectString('htmlFor', 'for');
    var boolProps = [
        'disabled', 'hidden', 'required', 'multiple', 'autofocus', 'checked',
        'selected', 'open',
    ];
    for (var bi = 0; bi < boolProps.length; bi++) {
        reflectBool(boolProps[bi], boolProps[bi]);
    }
    reflectBool('readOnly', 'readonly');
    reflectBool('noValidate', 'novalidate');
    // `type` is an enumerated attribute: the getter lowercases and falls
    // back to the element's default state (an <input> with no type is a
    // text field, a <button> a submit button).
    var typeDefaults = { INPUT: 'text', BUTTON: 'submit' };
    Object.defineProperty(elemProto, 'type', {
        get: function () {
            var v = globalThis.__mb_elem_get_attribute(this._nodeId, 'type');
            if (v != null && v !== '') return String(v).toLowerCase();
            return typeDefaults[globalThis.__mb_elem_tag_name(this._nodeId)] || '';
        },
        set: function (v) {
            globalThis.__mb_elem_set_attribute(this._nodeId, 'type', v == null ? '' : String(v));
        },
        configurable: true, enumerable: true,
    });

    // Event-handler IDL attributes (`onclick`, `oninput`, ...). Assigning a
    // function registers it for that event type (replacing any previous
    // on-handler); assigning null/non-function clears it. Reads return the
    // current handler or null. Wired through the same listener registry as
    // addEventListener, so dispatch/bubble/preventDefault all just work.
    // `<body>`/`<frameset>` forward these to the window (HTML
    // "Window-reflecting body element event handler set" +
    // `WindowEventHandlers` — the same list as `state/editing.rs`
    // `WINDOW_REFLECTING_BODY_HANDLERS`): `document.body.onload` is
    // `window.onload`. Only for the page's own document — a body in a
    // `createHTMLDocument()`/`DOMParser` document has no window and keeps
    // its handlers to itself.
    var windowReflecting = ['load', 'error', 'focus', 'blur', 'resize', 'scroll'];
    var windowEventHandlers = [
        'afterprint', 'beforeprint', 'beforeunload', 'hashchange',
        'languagechange', 'message', 'messageerror', 'offline', 'online',
        'pagehide', 'pagereveal', 'pageshow', 'pageswap', 'popstate',
        'rejectionhandled', 'storage', 'unhandledrejection', 'unload',
    ];
    var forwardedToWindow = Object.create(null);
    for (var fw = 0; fw < windowReflecting.length; fw++) forwardedToWindow[windowReflecting[fw]] = true;
    for (fw = 0; fw < windowEventHandlers.length; fw++) forwardedToWindow[windowEventHandlers[fw]] = true;
    function forwardsToWindow(nodeId, type) {
        if (!forwardedToWindow[type]) return false;
        var tag = String(globalThis.__mb_elem_tag_name(nodeId) || '').toUpperCase();
        if (tag !== 'BODY' && tag !== 'FRAMESET') return false;
        return !globalThis.__mb_in_detached_document(nodeId);
    }
    function defineEventHandler(prop, type) {
        Object.defineProperty(elemProto, prop, {
            get: function () {
                if (forwardsToWindow(this._nodeId, type)) return globalThis.__mb_window_handler_get(type);
                var byNode = onHandlers[this._nodeId];
                return (byNode && byNode[type]) || null;
            },
            set: function (fn) {
                if (forwardsToWindow(this._nodeId, type)) {
                    globalThis.__mb_window_handler_set(type, fn);
                    return;
                }
                var nodeId = this._nodeId;
                var byNode = onHandlers[nodeId] || (onHandlers[nodeId] = Object.create(null));
                if (byNode[type]) {
                    globalThis.__mb_listener_remove(nodeId, type, byNode[type]);
                }
                if (typeof fn === 'function') {
                    byNode[type] = fn;
                    globalThis.__mb_listener_add(nodeId, type, fn);
                } else {
                    byNode[type] = null;
                }
            },
            configurable: true, enumerable: true,
        });
    }
    var handlerTypes = [
        'click', 'dblclick', 'input', 'change', 'submit',
        'keydown', 'keyup', 'keypress',
        'mousedown', 'mouseup', 'mouseover', 'mouseout', 'mousemove',
        'focus', 'blur', 'resize', 'scroll',
        // A resource's `load` / `error` (compat round 5 3b — `<script>`,
        // `<link>`, `<img>`; every element has them, HTML GlobalEventHandlers).
        'load', 'error',
    ];
    for (var hi = 0; hi < handlerTypes.length; hi++) {
        defineEventHandler('on' + handlerTypes[hi], handlerTypes[hi]);
    }
    // `WindowEventHandlers` exist only on `<body>`/`<frameset>` (forwarded
    // to the window); on any other element they act as a plain property
    // (approximation: `'onhashchange' in div` is true here).
    var plainProps = Object.create(null);
    function defineWindowEventHandler(prop, type) {
        Object.defineProperty(elemProto, prop, {
            get: function () {
                if (forwardsToWindow(this._nodeId, type)) return globalThis.__mb_window_handler_get(type);
                var byNode = plainProps[this._nodeId];
                return byNode ? byNode[prop] : undefined;
            },
            set: function (v) {
                if (forwardsToWindow(this._nodeId, type)) {
                    globalThis.__mb_window_handler_set(type, v);
                    return;
                }
                var nodeId = this._nodeId;
                (plainProps[nodeId] || (plainProps[nodeId] = Object.create(null)))[prop] = v;
            },
            configurable: true, enumerable: true,
        });
    }
    for (var wi = 0; wi < windowEventHandlers.length; wi++) {
        defineWindowEventHandler('on' + windowEventHandlers[wi], windowEventHandlers[wi]);
    }

    // ---- Text.prototype ----------------------------------------------
    Object.defineProperty(textProto, 'nodeType', {
        value: 3, writable: false, configurable: true, enumerable: false,
    });
    Object.defineProperty(textProto, 'textContent', {
        get: function () { return globalThis.__mb_text_content(this._nodeId); },
        set: function (v) { globalThis.__mb_text_set(this._nodeId, String(v)); },
        configurable: true, enumerable: true,
    });
    // CharacterData.data / Node.nodeValue / nodeName for text nodes.
    Object.defineProperty(textProto, 'data', {
        get: function () { return globalThis.__mb_text_content(this._nodeId); },
        set: function (v) { globalThis.__mb_text_set(this._nodeId, String(v)); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(textProto, 'nodeValue', {
        get: function () { return globalThis.__mb_text_content(this._nodeId); },
        set: function (v) { globalThis.__mb_text_set(this._nodeId, String(v)); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(textProto, 'nodeName', {
        value: '#text', writable: false, configurable: true, enumerable: true,
    });

    // ---- Comment.prototype (compat round 6 1a) -------------------------
    // A real arena node: `data`/`nodeValue`/`textContent` read and write
    // its data through the same hooks as Text (`CharacterData`).
    Object.defineProperty(commentProto, 'nodeType', {
        value: 8, writable: false, configurable: true, enumerable: false,
    });
    Object.defineProperty(commentProto, 'nodeName', {
        value: '#comment', writable: false, configurable: true, enumerable: true,
    });
    var charDataAccessor = {
        get: function () { return globalThis.__mb_text_content(this._nodeId); },
        set: function (v) { globalThis.__mb_text_set(this._nodeId, String(v)); },
        configurable: true, enumerable: true,
    };
    Object.defineProperty(commentProto, 'data', charDataAccessor);
    Object.defineProperty(commentProto, 'nodeValue', charDataAccessor);
    Object.defineProperty(commentProto, 'textContent', charDataAccessor);
    // CharacterData.length (UTF-16 code units, like the string's own).
    Object.defineProperty(charProto, 'length', {
        get: function () {
            var d = globalThis.__mb_text_content(this._nodeId);
            return d == null ? 0 : d.length;
        },
        configurable: true, enumerable: true,
    });

    // ---- factories ---------------------------------------------------
    // Each instance carries only `_nodeId`; everything else is inherited.
    function attachNodeId(obj, nodeId) {
        Object.defineProperty(obj, '_nodeId', {
            value: nodeId, writable: false, configurable: false, enumerable: false,
        });
        return obj;
    }

    // One wrapper per node, for the life of the document: `a === b` holds
    // for the same node however it was reached, and expando properties
    // survive — Preact keeps its listener table on the node (`dom.l`) and
    // reads it back through `this` in its event proxy. NodeIds are never
    // reused within a document (removed nodes stay or are tombstoned) and each
    // document gets a fresh runtime, so entries never go stale.
    var wrappers = new Map();
    // An interface whose wrappers are wrapped once more when made (compat
    // round 7 4h — `<form>`'s named access, `dom_api_boot.js`), by
    // prototype. Registered at boot, before any page script makes one.
    var wrapHooks = new Map();
    globalThis.__mb_set_wrapper_hook = function (proto, hook) { wrapHooks.set(proto, hook); };
    function wrapperFor(nodeId, proto) {
        var w = wrappers.get(nodeId);
        if (w === undefined) {
            w = attachNodeId(Object.create(proto), nodeId);
            var hook = wrapHooks.get(proto);
            if (hook !== undefined) w = hook(w);
            wrappers.set(nodeId, w);
        }
        return w;
    }

    // Elements with members of their own inherit their interface's
    // prototype (which chains to `HTMLElement.prototype`): `<dialog>` for
    // `show`/`showModal`/`close` (compat round 4 step 4a′, `popover.rs`),
    // `<a>`/`<area>` URL parts, `<canvas>` and `<audio>` (round 5 2a,
    // `html_api.rs`), `<img>` for `new Image()` (hani layer 4), `<script>` (round 5 3b,
    // `insertion.rs`), `<link>` (3c), `<slot>` (round 6 4b), forms with their
    // controls (round 7 1a) and `<style>` (round 7 2f). Every other element uses
    // `HTMLElement.prototype`.
    var tagProtos = new Map();
    var tagInterfaces = [['DIALOG', 'HTMLDialogElement'], ['A', 'HTMLAnchorElement'],
        ['AREA', 'HTMLAreaElement'], ['CANVAS', 'HTMLCanvasElement'], ['AUDIO', 'HTMLAudioElement'],
        // `<video>` (round 7 4h — the `HTMLMediaElement` stubs).
        ['VIDEO', 'HTMLVideoElement'],
        ['IMG', 'HTMLImageElement'], ['SCRIPT', 'HTMLScriptElement'],
        ['LINK', 'HTMLLinkElement'], ['TEMPLATE', 'HTMLTemplateElement'],
        ['TABLE', 'HTMLTableElement'], ['IFRAME', 'HTMLIFrameElement'],
        ['SLOT', 'HTMLSlotElement'],
        // `<style>` for `sheet` (round 7 2f, `insertion_boot.js`).
        ['STYLE', 'HTMLStyleElement'],
        // Forms and their controls (compat round 7 1a — `submit()`,
        // `elements`, `form`; `activation_boot.js`, `dom_api_boot.js`).
        ['FORM', 'HTMLFormElement'], ['INPUT', 'HTMLInputElement'],
        ['BUTTON', 'HTMLButtonElement'], ['SELECT', 'HTMLSelectElement'],
        ['TEXTAREA', 'HTMLTextAreaElement'], ['FIELDSET', 'HTMLFieldSetElement'],
        ['OUTPUT', 'HTMLOutputElement'], ['OBJECT', 'HTMLObjectElement']];
    for (var ti = 0; ti < tagInterfaces.length; ti++) {
        var iface = globalThis[tagInterfaces[ti][1]];
        if (iface) tagProtos.set(tagInterfaces[ti][0], iface.prototype);
    }
    var tagProtoGet = Map.prototype.get;
    function protoFor(nodeId) {
        var proto = Reflect.apply(tagProtoGet, tagProtos, [globalThis.__mb_elem_tag_name(nodeId)]);
        return proto === undefined ? elemProto : proto;
    }

    function makeElement(nodeId) {
        if (nodeId == null) return null;
        return wrapperFor(nodeId, protoFor(nodeId));
    }

    function makeText(nodeId) {
        if (nodeId == null) return null;
        return wrapperFor(nodeId, textProto);
    }

    function makeComment(nodeId) {
        if (nodeId == null) return null;
        return wrapperFor(nodeId, commentProto);
    }

    function makeNode(nodeId) {
        if (nodeId == null) return null;
        var nt = globalThis.__mb_elem_node_type(nodeId);
        if (nt === 1) return makeElement(nodeId);
        if (nt === 3) return makeText(nodeId);
        if (nt === 8) return makeComment(nodeId);
        if (nt === 11) {
            return wrapperFor(nodeId, globalThis.__mb_shadow_host(nodeId) == null ? fragProto : shadowProto);
        }
        return null;
    }

    // The `class` attribute's tokens, duplicates dropped (DOMTokenList's
    // ordered set). Plain loops and string indexing only, like `replace`
    // below (a page may have replaced `Array.prototype` methods).
    var iteratorSymbol = Symbol.iterator;
    var reflectApply = Reflect.apply;
    function classTokens(nodeId) {
        var raw = globalThis.__mb_elem_get_attribute(nodeId, 'class');
        var out = [], n = 0, cur = '';
        if (raw == null) return out;
        raw = '' + raw;
        for (var i = 0; i <= raw.length; i++) {
            var c = i === raw.length ? ' ' : raw[i];
            if (c === ' ' || c === '\t' || c === '\n' || c === '\f' || c === '\r') {
                if (cur !== '') {
                    var seen = false;
                    for (var k = 0; k < n; k++) if (out[k] === cur) { seen = true; break; }
                    if (!seen) out[n++] = cur;
                    cur = '';
                }
            } else {
                cur += c;
            }
        }
        return out;
    }
    // An iterator over a snapshot of the tokens: `kind` 0 = values,
    // 1 = keys, 2 = entries (10차 유튜브 — `for (const c of el.classList)`).
    function tokenIterator(nodeId, kind) {
        var list = classTokens(nodeId), at = 0;
        var it = {
            next: function () {
                if (at >= list.length) return { value: undefined, done: true };
                var i = at++;
                var value = kind === 0 ? list[i] : kind === 1 ? i : [i, list[i]];
                return { value: value, done: false };
            },
        };
        it[iteratorSymbol] = function () { return this; };
        return it;
    }

    function makeClassList(nodeId) {
        var list = {
            // DOMTokenList's read side (10차 유튜브 고침): `length`,
            // `item`, `value`, iteration and `forEach`.
            get length() { return classTokens(nodeId).length; },
            item: function (index) {
                var tokens = classTokens(nodeId);
                var i = +index;
                return i >= 0 && i < tokens.length && (i | 0) === i ? tokens[i] : null;
            },
            get value() {
                var raw = globalThis.__mb_elem_get_attribute(nodeId, 'class');
                return raw == null ? '' : '' + raw;
            },
            set value(v) {
                globalThis.__mb_elem_set_attribute(nodeId, 'class', '' + v);
            },
            toString: function () { return this.value; },
            values: function () { return tokenIterator(nodeId, 0); },
            keys: function () { return tokenIterator(nodeId, 1); },
            entries: function () { return tokenIterator(nodeId, 2); },
            forEach: function (callback, thisArg) {
                var tokens = classTokens(nodeId);
                for (var i = 0; i < tokens.length; i++) {
                    reflectApply(callback, thisArg, [tokens[i], i, list]);
                }
            },
            add: function () {
                globalThis.__mb_elem_class_list_add(nodeId, Array.from(arguments).map(String));
            },
            remove: function () {
                globalThis.__mb_elem_class_list_remove(nodeId, Array.from(arguments).map(String));
            },
            toggle: function (token, force) {
                var hasForce = arguments.length >= 2 && force !== undefined;
                return globalThis.__mb_elem_class_list_toggle(
                    nodeId, String(token), hasForce ? !!force : null
                );
            },
            contains: function (token) {
                return globalThis.__mb_elem_class_list_contains(nodeId, String(token));
            },
            // 10차 1단계 (dcinside): DOMTokenList.replace — in place, the
            // first of the two tokens keeps its spot, later copies go.
            // Same token errors as `add` (SyntaxError).
            replace: function (token, newToken) {
                // Plain loops and string indexing only: a page may have
                // replaced `Array.prototype` methods or `String` by now
                // (docs/gotchas/js.md).
                if (arguments.length < 2) {
                    throw new TypeError("Failed to execute 'replace' on 'DOMTokenList': 2 arguments required.");
                }
                token = '' + token;
                newToken = '' + newToken;
                function isSpace(c) {
                    return c === ' ' || c === '\t' || c === '\n' || c === '\f' || c === '\r';
                }
                function check(t) {
                    if (t === '') throw new SyntaxError('classList: token must not be empty');
                    for (var i = 0; i < t.length; i++) {
                        if (isSpace(t[i])) throw new SyntaxError('classList: token must not contain whitespace');
                    }
                }
                check(token);
                check(newToken);
                var raw = globalThis.__mb_elem_get_attribute(nodeId, 'class');
                if (raw == null) return false;
                raw = '' + raw;
                var tokens = [], n = 0, cur = '';
                for (var i = 0; i <= raw.length; i++) {
                    if (i === raw.length || isSpace(raw[i])) {
                        if (cur !== '') { tokens[n++] = cur; cur = ''; }
                    } else {
                        cur += raw[i];
                    }
                }
                var found = false, out = [], m = 0, joined = '';
                for (var j = 0; j < n; j++) {
                    var keep = tokens[j];
                    if (keep === token) { found = true; keep = newToken; }
                    var seen = false;
                    for (var k = 0; k < m; k++) if (out[k] === keep) { seen = true; break; }
                    if (!seen) {
                        out[m++] = keep;
                        joined += (joined === '' ? '' : ' ') + keep;
                    }
                }
                if (!found) return false;
                globalThis.__mb_elem_set_attribute(nodeId, 'class', joined);
                return true;
            },
        };
        list[iteratorSymbol] = function () { return tokenIterator(nodeId, 0); };
        return list;
    }

    // CSSStyleDeclaration shim. The element's inline `style` attribute is
    // the backing store; a Proxy maps camelCase JS property names to
    // kebab-case CSS and routes everything that isn't a known method
    // through the style get/set hooks. `el.style.display = 'none'` etc.
    function camelToKebab(name) {
        return String(name)
            .replace(/^(webkit|moz|ms|o)([A-Z])/, function (_, p, c) {
                return '-' + p + '-' + c.toLowerCase();
            })
            .replace(/[A-Z]/g, function (c) { return '-' + c.toLowerCase(); });
    }

    function styleProp(key) {
        return key === 'cssFloat' ? 'float' : camelToKebab(key);
    }
    function kebabToCamel(name) {
        return name.replace(/^-webkit-/, 'webkit-')
            .replace(/-([a-z])/g, function (_, c) { return c.toUpperCase(); });
    }
    // camelCase names of every known property, made once on first use.
    var styleNames = null;
    function styleKeys() {
        if (styleNames === null) {
            styleNames = [];
            var raw = globalThis.__mb_css_property_names();
            for (var i = 0; i < raw.length; i++) styleNames.push(kebabToCamel(raw[i]));
            styleNames.push('cssFloat');
        }
        return styleNames;
    }

    function makeStyle(nodeId) {
        var methods = {
            getPropertyValue: function (prop) {
                return globalThis.__mb_elem_style_get(nodeId, String(prop));
            },
            setProperty: function (prop, value) {
                globalThis.__mb_elem_style_set(
                    nodeId, String(prop), value == null ? '' : String(value)
                );
            },
            removeProperty: function (prop) {
                var old = globalThis.__mb_elem_style_get(nodeId, String(prop));
                globalThis.__mb_elem_style_set(nodeId, String(prop), '');
                return old;
            },
        };
        Object.defineProperty(methods, 'cssText', {
            get: function () { return globalThis.__mb_elem_style_css_text(nodeId); },
            set: function (v) {
                globalThis.__mb_elem_set_style_css_text(nodeId, v == null ? '' : String(v));
            },
            configurable: true, enumerable: false,
        });
        return new Proxy(methods, {
            get: function (target, key) {
                if (typeof key !== 'string') return target[key];
                if (key in target) return target[key];
                return globalThis.__mb_elem_style_get(nodeId, styleProp(key));
            },
            // `'visibility' in el.style` — Vue 2 and kakaocorp feature
            // checks (compat round 6 1c, D7): known properties only.
            has: function (target, key) {
                if (key in target) return true;
                return typeof key === 'string' && globalThis.__mb_css_known_property(styleProp(key));
            },
            ownKeys: function (target) {
                return Reflect.ownKeys(target).concat(styleKeys());
            },
            getOwnPropertyDescriptor: function (target, key) {
                var own = Reflect.getOwnPropertyDescriptor(target, key);
                if (own !== undefined || typeof key !== 'string') return own;
                if (!globalThis.__mb_css_known_property(styleProp(key))) return undefined;
                return {
                    value: globalThis.__mb_elem_style_get(nodeId, styleProp(key)),
                    writable: true, enumerable: true, configurable: true,
                };
            },
            set: function (target, key, value) {
                if (typeof key !== 'string') { target[key] = value; return true; }
                if (key === 'cssText') { target.cssText = value; return true; }
                globalThis.__mb_elem_style_set(
                    nodeId, styleProp(key), value == null ? '' : String(value)
                );
                return true;
            },
        });
    }

    // DocumentFragment: an arena node with no parent, never a root
    // (compat round 6 1b, D4 A). Its ParentNode surface is the element
    // one — the hooks read only `_nodeId` — so it shares those members.
    function makeFragment() {
        return wrapperFor(globalThis.__mb_doc_create_fragment(), fragProto);
    }
    Object.defineProperty(fragProto, 'nodeType', {
        value: 11, writable: false, configurable: true, enumerable: false,
    });
    Object.defineProperty(fragProto, 'nodeName', {
        value: '#document-fragment', writable: false, configurable: true, enumerable: false,
    });
    Object.defineProperty(fragProto, 'nodeValue', {
        get: function () { return null; }, set: function () {},
        configurable: true, enumerable: true,
    });
    var shared = ['textContent', 'children', 'appendChild', 'removeChild', 'insertBefore',
        'replaceChild', 'querySelector', 'querySelectorAll'];
    for (var si = 0; si < shared.length; si++) {
        Object.defineProperty(fragProto, shared[si],
            Object.getOwnPropertyDescriptor(elemProto, shared[si]));
    }
    fragProto.getElementById = function (id) {
        id = String(id);
        var all = this.querySelectorAll('[id]');
        for (var i = 0; i < all.length; i++) if (all[i].id === id) return all[i];
        return null;
    };

    // ShadowRoot (compat round 6 — minimal `attachShadow` pulled forward
    // to 1d for d2/velog's Next route announcer; rendered, slotted and
    // observed through the flat tree since 4a; slots, `assignedSlot` and
    // event retargeting since 4b). The root is an arena fragment
    // (`dom::ShadowRoot`). A closed root acts as an open one except for
    // `mode` — `host.shadowRoot` answers it too (D5 가, an approximation).
    var shadowProto = globalThis.ShadowRoot.prototype;
    Object.defineProperty(shadowProto, 'host', {
        get: function () { return makeNode(globalThis.__mb_shadow_host(this._nodeId)); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(shadowProto, 'mode', {
        get: function () { return globalThis.__mb_shadow_open(this._nodeId) ? 'open' : 'closed'; },
        configurable: true, enumerable: true,
    });
    var shadowConstants = [['delegatesFocus', false], ['slotAssignment', 'named'],
        ['clonable', false], ['serializable', false], ['activeElement', null]];
    for (var sci = 0; sci < shadowConstants.length; sci++) {
        Object.defineProperty(shadowProto, shadowConstants[sci][0], {
            value: shadowConstants[sci][1], writable: false, configurable: true, enumerable: true,
        });
    }
    Object.defineProperty(shadowProto, 'innerHTML',
        Object.getOwnPropertyDescriptor(elemProto, 'innerHTML'));
    elemProto.attachShadow = function (init) {
        if (init === undefined || init === null || typeof init !== 'object') {
            throw new TypeError("Failed to execute 'attachShadow' on 'Element': " +
                "required member mode is undefined.");
        }
        var mode = init.mode === undefined ? undefined : String(init.mode);
        if (mode !== 'open' && mode !== 'closed') {
            throw new TypeError("Failed to execute 'attachShadow' on 'Element': " +
                (mode === undefined ? 'required member mode is undefined.'
                    : "The provided value '" + mode + "' is not a valid enum value of type ShadowRootMode."));
        }
        return wrapperFor(globalThis.__mb_elem_attach_shadow(this._nodeId, mode === 'open'), shadowProto);
    };
    Object.defineProperty(elemProto, 'shadowRoot', {
        get: function () { return makeNode(globalThis.__mb_elem_shadow_root(this._nodeId)); },
        configurable: true, enumerable: true,
    });
    // Slots (round 6 4b): `assignedSlot` on elements and text,
    // `assignedNodes` / `assignedElements` (with `{ flatten: true }`: a
    // slot's fallback when nothing is assigned, and nested slots replaced
    // by theirs — DOM "find flattened slottables").
    var assignedSlotDesc = {
        get: function () { return makeNode(globalThis.__mb_assigned_slot(this._nodeId)); },
        configurable: true, enumerable: true,
    };
    Object.defineProperty(elemProto, 'assignedSlot', assignedSlotDesc);
    Object.defineProperty(textProto, 'assignedSlot', assignedSlotDesc);
    function isSlotId(id) {
        return globalThis.__mb_elem_node_type(id) === 1
            && String(globalThis.__mb_elem_tag_name(id)).toLowerCase() === 'slot';
    }
    function flattenedIds(slotId, out, depth) {
        var ids = globalThis.__mb_assigned_nodes(slotId);
        if (ids.length === 0) {
            var kids = globalThis.__mb_node_child_nodes(slotId);
            ids = [];
            for (var k = 0; k < kids.length; k++) {
                var t = globalThis.__mb_elem_node_type(kids[k]);
                if (t === 1 || t === 3) ids.push(kids[k]);
            }
        }
        for (var i = 0; i < ids.length; i++) {
            if (depth < 32 && isSlotId(ids[i]) && globalThis.__mb_in_shadow_tree(ids[i])) {
                flattenedIds(ids[i], out, depth + 1);
            } else {
                out.push(ids[i]);
            }
        }
        return out;
    }
    function assignedIds(slot, options) {
        var flatten = options != null && typeof options === 'object' && !!options.flatten;
        if (!flatten) return globalThis.__mb_assigned_nodes(slot._nodeId);
        if (!globalThis.__mb_in_shadow_tree(slot._nodeId)) return [];
        return flattenedIds(slot._nodeId, [], 0);
    }
    var slotProto = globalThis.HTMLSlotElement.prototype;
    slotProto.assignedNodes = function (options) {
        var ids = assignedIds(this, options);
        var out = [];
        for (var i = 0; i < ids.length; i++) out.push(makeNode(ids[i]));
        return out;
    };
    slotProto.assignedElements = function (options) {
        var ids = assignedIds(this, options);
        var out = [];
        for (var i = 0; i < ids.length; i++) {
            if (globalThis.__mb_elem_node_type(ids[i]) === 1) out.push(makeElement(ids[i]));
        }
        return out;
    };

    // `<template>`: `content` is its content fragment (made on first ask
    // for a created template); its markup is the content's (`element.rs`).
    Object.defineProperty(globalThis.HTMLTemplateElement.prototype, 'content', {
        get: function () { return makeNode(globalThis.__mb_template_content(this._nodeId)); },
        configurable: true, enumerable: true,
    });
    // `table.tBodies` — the `<tbody>` children (a snapshot array, like
    // `children` here).
    Object.defineProperty(globalThis.HTMLTableElement.prototype, 'tBodies', {
        get: function () {
            var kids = this.children, out = [];
            for (var i = 0; i < kids.length; i++) if (kids[i].localName === 'tbody') out.push(kids[i]);
            return out;
        },
        configurable: true, enumerable: true,
    });

    globalThis.__mb_make_element = makeElement;
    globalThis.__mb_make_text = makeText;
    globalThis.__mb_make_comment = makeComment;
    globalThis.__mb_make_node = makeNode;
    globalThis.__mb_make_fragment = makeFragment;
})();
