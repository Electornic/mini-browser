
(function () {
    // Built-ins the dispatcher uses, bound once: a page that replaces them
    // (polyfills do) can't change how events are delivered (compat round 3
    // K3/K4).
    var apply = Reflect.apply;
    var slice = Array.prototype.slice;
    var indexOf = Array.prototype.indexOf;
    var splice = Array.prototype.splice;
    var push = Array.prototype.push;
    var defineProperty = Object.defineProperty;
    var create = Object.create, setProto = Object.setPrototypeOf;
    var hasOwn = Object.prototype.hasOwnProperty;
    var WeakMapCtor = WeakMap;
    var weakGet = WeakMap.prototype.get;
    var weakSet = WeakMap.prototype.set;
    var TypeErrorCtor = TypeError;
    var ErrorCtor = Error;
    var doc = globalThis.document;
    var makeNode = globalThis.__mb_make_node;
    var reportError = globalThis.__mb_report_error;
    // Round 6 P2: a listener record keeps the script that added it (`src`)
    // and runs under it — the probe's error attribution only.
    var survey = globalThis.__mb_survey, stops = globalThis.__mb_stops;
    var nativeEventPath = globalThis.__mb_event_path;
    delete globalThis.__mb_event_path;
    var EventProto = globalThis.Event.prototype;

    // { key: { type: [record, ...] } } for numeric node ids and the two
    // strings; other targets in `objects`. A record is one listener:
    // `{ callback, capture, once, removed }` (DOM "event listener"). The
    // same `(type, callback, capture)` registered twice counts once, and
    // removeEventListener matches on all three (compat round 4 2a-cap).
    var registry = create(null);
    var objects = new WeakMapCtor();

    function isObjectKey(key) {
        return (typeof key === 'object' && key !== null) || typeof key === 'function';
    }

    function byTypeFor(key, make) {
        if (isObjectKey(key)) {
            var found = apply(weakGet, objects, [key]);
            if (!found && make) {
                found = create(null);
                apply(weakSet, objects, [key, found]);
            }
            return found;
        }
        var byNode = registry[key];
        if (!byNode && make) byNode = registry[key] = create(null);
        return byNode;
    }

    // A function, or an object with `handleEvent` (looked up at dispatch).
    function isCallback(fn) {
        return typeof fn === 'function' || (typeof fn === 'object' && fn !== null);
    }

    // `options`: a boolean (capture) or a dictionary. `passive` is read
    // too (and ignored — there is no default to block): pages detect
    // support with a getter on it.
    function flagsOf(options) {
        if (typeof options === 'boolean') return { capture: options, once: false, signal: null };
        if (options === null || typeof options !== 'object') {
            return { capture: false, once: false, signal: null };
        }
        var flags = { capture: !!options.capture, once: !!options.once, signal: null };
        void options.passive;
        // `signal` (an AbortSignal): aborting it removes the listener.
        var signal = options.signal;
        if (signal !== null && typeof signal === 'object') flags.signal = signal;
        return flags;
    }

    function findRecord(arr, fn, capture) {
        for (var i = 0; i < arr.length; i++) {
            if (arr[i].callback === fn && arr[i].capture === capture) return i;
        }
        return -1;
    }

    function add(key, type, fn, options) {
        if (!isCallback(fn)) return;
        var flags = flagsOf(options);
        if (flags.signal !== null && flags.signal.aborted === true) return;
        var byType = byTypeFor(key, true);
        var arr = byType[type];
        if (!arr) arr = byType[type] = [];
        if (findRecord(arr, fn, flags.capture) !== -1) return;
        apply(push, arr, [{ callback: fn, capture: flags.capture, once: flags.once, removed: false, src: survey.src() }]);
        if (flags.signal !== null && typeof flags.signal.addEventListener === 'function') {
            var capture = flags.capture;
            flags.signal.addEventListener('abort', function () {
                remove(key, type, fn, capture);
            }, { once: true });
        }
    }

    function remove(key, type, fn, options) {
        if (!isCallback(fn)) return;
        var byType = byTypeFor(key, false);
        if (!byType) return;
        var arr = byType[type];
        if (!arr) return;
        var idx = findRecord(arr, fn, flagsOf(options).capture);
        if (idx >= 0) {
            // A snapshot being dispatched skips it from now on.
            arr[idx].removed = true;
            apply(splice, arr, [idx, 1]);
        }
    }

    globalThis.__mb_listener_add = add;
    globalThis.__mb_listener_remove = remove;

    // Node ids (numbers only — not 'window'/'document') that have at
    // least one live `type` listener. The agent layer uses it to list
    // elements made clickable purely through addEventListener / `on*`.
    globalThis.__mb_listener_nodes = function (type) {
        var out = [];
        for (var key in registry) {
            var id = +key;
            if (id !== id) continue;
            var arr = registry[key][type];
            if (arr && arr.length) out.push(id);
        }
        return out;
    };

    // The registry key of an event target.
    function keyOf(target) {
        if (target === globalThis) return 'window';
        if (target === doc) return 'document';
        if (target && typeof target._nodeId === 'number') return target._nodeId;
        return target;
    }

    function targetOf(key) {
        if (key === 'window') return globalThis;
        if (key === 'document') return doc;
        if (typeof key === 'number') return makeNode(key);
        return key;
    }

    // A node's event path (compat round 6 4b — `Document::event_path`):
    // `keys` target-first through slots and shadow roots (a shadow root
    // goes on to its host unless the event isn't `composed` and it is the
    // target's own tree's root), then `document` / `window` when it
    // reaches the document; `targets[i]` is the node id `event.target`
    // is at `keys[i]` (retargeted to the outermost host that entry can
    // see).
    function pathOf(targetId, composed, type) {
        var raw = nativeEventPath(targetId, !!composed);
        var n = (raw.length - 1) / 2;
        var keys = apply(slice, raw, [0, n]);
        var targets = apply(slice, raw, [n, 2 * n]);
        var docTarget = raw[raw.length - 1];
        if (docTarget >= 0) {
            apply(push, keys, ['document']);
            apply(push, targets, [docTarget]);
            if (!stopsAtDocument(type)) {
                apply(push, keys, ['window']);
                apply(push, targets, [docTarget]);
            }
        }
        return { keys: keys, targets: targets };
    }

    // DOM "get the parent" of a document: null for a `load` event — an
    // element's `load` (a `<script>`, `<img>`, `<link>`) never reaches
    // `window`, not even its capture listeners (10차 트위치 고침: a
    // web-vitals helper re-adds a capture `load` listener on window each
    // time one fires, so every script load doubled them — 32,769 by the
    // 16th, s10-5a). The window's own `load` is fired at window itself.
    function stopsAtDocument(type) {
        return type === 'load';
    }

    // Engine events that are not `composed` (stay in the target's shadow
    // tree); every other engine event — UI, mouse, pointer, key, focus,
    // input, composition — is (UI Events / HTML).
    var NOT_COMPOSED = create(null);
    var notComposedList = ['change', 'submit', 'reset', 'toggle', 'beforetoggle', 'load',
        'error', 'invalid', 'slotchange', 'scroll', 'select', 'cancel', 'close', 'formdata',
        'abort', 'loadstart', 'loadend', 'progress', 'readystatechange'];
    for (var nci = 0; nci < notComposedList.length; nci++) NOT_COMPOSED[notComposedList[nci]] = true;
    function composedByDefault(type) { return NOT_COMPOSED[type] !== true; }

    function hide(obj, name, value) {
        try {
            defineProperty(obj, name, {
                value: value, writable: true, configurable: true, enumerable: false,
            });
        } catch (e) { /* a frozen page object: leave it */ }
    }

    function setField(event, name, value) {
        try { event[name] = value; } catch (e) { /* read-only on a page object */ }
        if (event[name] !== value) hide(event, name, value);
    }

    function stopped(event) {
        return event.__propStopped === true || event.cancelBubble === true;
    }

    var CAPTURE_ONLY = 1, BUBBLE_ONLY = 2;

    // Fire `key`'s listeners of one kind (capture or not) for the event's
    // type. A snapshot, so a handler that adds or removes listeners
    // mid-iteration doesn't change this walk (removed ones are skipped).
    function invoke(key, event, type, which) {
        var byType = byTypeFor(key, false);
        if (!byType) return;
        var arr = byType[type];
        if (!arr || arr.length === 0) return;
        var snapshot = apply(slice, arr, []);
        for (var j = 0; j < snapshot.length; j++) {
            if (event.__immediateStopped === true) break;
            var record = snapshot[j];
            if (record.removed) continue;
            if (which === CAPTURE_ONLY && !record.capture) continue;
            if (which === BUBBLE_ONLY && record.capture) continue;
            if (record.once) {
                var idx = apply(indexOf, arr, [record]);
                if (idx >= 0) apply(splice, arr, [idx, 1]);
                record.removed = true;
            }
            var fn = record.callback;
            survey.enter(record.src);
            try {
                if (typeof fn === 'function') apply(fn, event.currentTarget, [event]);
                else if (typeof fn.handleEvent === 'function') apply(fn.handleEvent, fn, [event]);
            }
            catch (err) { reportError('' + type + ' listener', err); }
            finally { survey.leave(); }
        }
    }

    function visit(event, key, phase, type, which, seen) {
        if (seen !== undefined) {
            var shown = targetOf(seen);
            if (event.target !== shown) setField(event, 'target', shown);
        }
        setField(event, 'currentTarget', targetOf(key));
        setField(event, 'eventPhase', phase);
        invoke(key, event, type, which);
    }

    // `keys` is target-first (target, parent, …, document, window).
    // Capture (phase 1) walks it root-first over the ancestors' capture
    // listeners; at the target (phase 2) capture listeners run before the
    // rest (Chrome 89+ / current DOM); then, if the event bubbles, the
    // ancestors' non-capture listeners (phase 3). stopPropagation ends the
    // walk after the current target.
    //
    // `targets` (node paths only) is what `event.target` is at each key —
    // retargeted across shadow boundaries; a key whose target is not
    // itself is "at target" for its own listeners (a host seeing an event
    // from inside its shadow tree runs capture then bubble listeners in
    // phase 2, DOM "invoke" with AT_TARGET). `composedPath()` answers the
    // keys while the walk runs.
    function runPath(event, keys, bubbles, targets) {
        hide(event, '__mb_path', keys);
        stops.always(function () {
            walk(event, keys, bubbles, targets);
        }, function () {
            hide(event, '__mb_path', null);
        });
    }

    function walk(event, keys, bubbles, targets) {
        var type = String(event.type);
        var seen = function (i) { return targets === undefined ? undefined : targets[i]; };
        var atTarget = function (i) { return i === 0 || (targets !== undefined && targets[i] === keys[i]); };
        var i;
        for (i = keys.length - 1; i > 0; i--) {
            if (stopped(event)) return;
            if (atTarget(i)) {
                visit(event, keys[i], 2, type, CAPTURE_ONLY, seen(i));
            } else {
                visit(event, keys[i], 1, type, CAPTURE_ONLY, seen(i));
            }
        }
        if (keys.length === 0 || stopped(event)) return;
        visit(event, keys[0], 2, type, CAPTURE_ONLY, seen(0));
        if (stopped(event)) return;
        visit(event, keys[0], 2, type, BUBBLE_ONLY, seen(0));
        for (i = 1; i < keys.length; i++) {
            if (stopped(event)) return;
            if (atTarget(i)) {
                visit(event, keys[i], 2, type, BUBBLE_ONLY, seen(i));
            } else if (bubbles) {
                visit(event, keys[i], 3, type, BUBBLE_ONLY, seen(i));
            }
        }
    }

    function composedPath() {
        var keys = this.__mb_path;
        if (!keys) return [];
        var out = [];
        for (var i = 0; i < keys.length; i++) apply(push, out, [targetOf(keys[i])]);
        return out;
    }

    function makeEvent(type, targetId, key, isKeyboard, bubbles) {
        var event = {
            type: type,
            target: makeNode(targetId),
            currentTarget: null,
            eventPhase: 0,
            bubbles: bubbles,
            composed: composedByDefault(type),
            cancelable: true,
            isTrusted: true,
            defaultPrevented: false,
            // Hidden flags — not part of the public Event surface but
            // observed by the dispatcher between handlers / ancestors.
            timeStamp: globalThis.__mb_elapsed(),
            __propStopped: false,
            __immediateStopped: false,
            preventDefault: function () { this.defaultPrevented = true; },
            stopPropagation: function () { this.__propStopped = true; },
            stopImmediatePropagation: function () {
                this.__propStopped = true;
                this.__immediateStopped = true;
            },
            composedPath: composedPath,
        };
        if (isKeyboard) {
            event.key = key == null ? '' : String(key);
            // The legacy fields pages still test (compat round 7 1a — a
            // search box's `e.keyCode === 13`). No modifier is tracked.
            var code = legacyKeyCode(event.key);
            event.keyCode = code;
            event.which = code;
            event.charCode = type === 'keypress' && event.key.length === 1 ?
                event.key.charCodeAt(0) : (type === 'keypress' && code === 13 ? 13 : 0);
            event.code = keyCodeName(event.key);
            event.location = 0;
            event.repeat = false;
            event.isComposing = false;
            event.ctrlKey = false; event.shiftKey = false;
            event.altKey = false; event.metaKey = false;
        }
        return event;
    }

    // Null prototype: `in` reads nothing the page can change.
    var NAMED_KEY_CODES = Object.assign(Object.create(null), {
        Enter: 13, Tab: 9, Escape: 27, Backspace: 8, Delete: 46, ' ': 32,
        ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40,
        Home: 36, End: 35, PageUp: 33, PageDown: 34,
    });
    // `keyCode` as Chrome gives it for a US layout: named keys from the
    // table, letters their upper-case code, digits theirs, anything else
    // (Hangul, punctuation) 229 like a composing key — 0 if empty.
    function legacyKeyCode(key) {
        if (key in NAMED_KEY_CODES) return NAMED_KEY_CODES[key];
        if (key.length !== 1) return 0;
        var c = key >= 'a' && key <= 'z' ? key.charCodeAt(0) - 32 : key.charCodeAt(0);
        if ((c >= 65 && c <= 90) || (c >= 48 && c <= 57)) return c;
        return 229;
    }
    function keyCodeName(key) {
        if (key === ' ') return 'Space';
        if (key in NAMED_KEY_CODES) return key;
        var c = legacyKeyCode(key);
        if (c >= 65 && c <= 90) return 'Key' + String.fromCharCode(c);
        if (c >= 48 && c <= 57) return 'Digit' + key;
        return '';
    }

    // Engine input at `targetId` ([`pathOf`] — a connected node's path
    // goes on to document and window). A non-bubbling event (`focus` /
    // `blur`) still has the whole path for capture listeners
    // (`document.addEventListener('focus', f, true)`). Returns
    // `defaultPrevented` so the Rust caller can decide whether to skip
    // the default action (link navigate, form submit, default text-input
    // handling).
    globalThis.__mb_dispatch_chain = function (targetId, type, key, isKeyboard, bubbles) {
        var event = makeEvent(type, targetId, key, isKeyboard, bubbles);
        var path = pathOf(targetId, event.composed, type);
        runPath(event, path.keys, bubbles, path.targets);
        return event.defaultPrevented;
    };

    // Window / document events from the lifecycle (`DOMContentLoaded` /
    // `load`) and history (`popstate` / `hashchange`). `detail`
    // shallow-copies onto the event (e.g. `{ state }` for popstate).
    // Returns `defaultPrevented`.
    // An engine event fired from bootstrap JS (compat round 5 1a — the
    // activation steps run inside JS, `js/activation.rs`): the same event
    // shape and path as `__mb_dispatch_chain`, with `props` copied on
    // (`detail`, `clientX`, `oldState`, ...). Taken and deleted by the
    // activation boot; returns whether the event was NOT canceled.
    globalThis.__mb_fire_internal = function (targetId, type, props, bubbles, cancelable, trusted) {
        var event = makeEvent(type, targetId, null, false, bubbles);
        event.cancelable = cancelable;
        event.isTrusted = trusted;
        if (props) {
            for (var k in props) {
                if (apply(hasOwn, props, [k])) event[k] = props[k];
            }
        }
        var path = pathOf(targetId, event.composed, type);
        runPath(event, path.keys, bubbles, path.targets);
        return !(cancelable && event.defaultPrevented);
    };

    // `slotchange` at a slot whose assigned nodes changed (compat round 6
    // 4b — fired by the microtask checkpoint, `exec.rs`): bubbles, not
    // composed, not cancelable.
    globalThis.__mb_fire_slotchange = function (slotId) {
        var event = makeEvent('slotchange', slotId, null, false, true);
        event.cancelable = false;
        var path = pathOf(slotId, false, 'slotchange');
        runPath(event, path.keys, true, path.targets);
    };

    // A resource's `load` / `error` at an element (compat round 5 3b — a
    // dynamic `<script>`; 3c `<link>`): not bubbling, not cancelable. Taken
    // and deleted by the insertion boot.
    globalThis.__mb_fire_resource_event = function (targetId, type) {
        var event = makeEvent(type, targetId, null, false, false);
        event.cancelable = false;
        var path = pathOf(targetId, false, type);
        runPath(event, path.keys, false, path.targets);
    };

    globalThis.__mb_dispatch_global = function (which, type, detail, proto, toJSON) {
        var target = (which === 'window') ? globalThis : doc;
        var event = {
            type: type,
            target: target,
            currentTarget: target,
            eventPhase: 0,
            // The page's `scroll` fires at document and bubbles to window.
            bubbles: type === 'DOMContentLoaded' || type === 'scroll' ||
                type === 'visibilitychange',
            cancelable: false,
            isTrusted: true,
            defaultPrevented: false,
            timeStamp: globalThis.__mb_elapsed(),
            __propStopped: false,
            __immediateStopped: false,
            preventDefault: function () { this.defaultPrevented = true; },
            stopPropagation: function () { this.__propStopped = true; },
            stopImmediatePropagation: function () {
                this.__propStopped = true;
                this.__immediateStopped = true;
            },
        };
        if (detail) {
            for (var k in detail) {
                if (apply(hasOwn, detail, [k])) event[k] = detail[k];
            }
        }
        if (proto) {
            setProto(event, proto);
            defineProperty(event, 'toJSON', { value: toJSON, configurable: true, writable: true });
        }
        var keys = (which === 'document' && event.bubbles) ? ['document', 'window'] : [which];
        runPath(event, keys, event.bubbles);
        return event.defaultPrevented;
    };

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }

    // `target.dispatchEvent(event)` — the page's own event object goes
    // down the same path as engine input. Returns `!defaultPrevented`.
    function dispatchObject(target, event) {
        if (event === null || typeof event !== 'object') {
            throw new TypeErrorCtor("dispatchEvent: parameter 1 is not of type 'Event'");
        }
        if (event.__mb_dispatching === true) {
            throw domError('InvalidStateError', 'the event is already being dispatched');
        }
        if (event.__mb_uninitialized === true) {
            throw domError('InvalidStateError', 'the event is not initialized (initEvent)');
        }
        var key = keyOf(target);
        var eventType = event.type;
        var keys;
        var targets;
        if (typeof key === 'number') {
            var path = pathOf(key, event.composed === true, eventType);
            keys = path.keys;
            targets = path.targets;
        } else if (key === 'document') {
            keys = stopsAtDocument(eventType) ? ['document'] : ['document', 'window'];
        } else {
            keys = [key];
        }
        hide(event, '__mb_dispatching', true);
        hide(event, '__propStopped', false);
        hide(event, '__immediateStopped', false);
        setField(event, 'target', target);
        setField(event, 'isTrusted', false);
        stops.always(function () {
            runPath(event, keys, event.bubbles === true, targets);
        }, function () {
            hide(event, '__mb_dispatching', false);
            hide(event, '__propStopped', false);
            hide(event, '__immediateStopped', false);
            if (event.cancelBubble === true) setField(event, 'cancelBubble', false);
            setField(event, 'currentTarget', null);
            setField(event, 'eventPhase', 0);
        });
        return event.defaultPrevented !== true;
    }

    // EventTarget methods for every target. Element wrappers, `document`
    // and `window` have their own add/remove (same registry), so these
    // serve the rest — `new EventTarget()`, page subclasses, the stubs.
    var ETProto = globalThis.EventTarget.prototype;
    ETProto.addEventListener = function (type, fn, options) {
        add(keyOf(this), String(type), fn, options);
    };
    ETProto.removeEventListener = function (type, fn, options) {
        remove(keyOf(this), String(type), fn, options);
    };
    ETProto.dispatchEvent = function (event) { return dispatchObject(this, event); };
    // One definition for every target: element wrappers and `document`
    // don't inherit EventTarget.prototype in this engine; `window` does
    // (10차, dom_globals_boot.js) but keeps its own copies too.
    var targets = [globalThis.HTMLElement.prototype, doc, globalThis];
    for (var ti = 0; ti < targets.length; ti++) {
        targets[ti].addEventListener = ETProto.addEventListener;
        targets[ti].removeEventListener = ETProto.removeEventListener;
        targets[ti].dispatchEvent = ETProto.dispatchEvent;
    }

    // Event handler IDL attributes of `window` and `document` (compat round
    // 5 3b): `window.onload = f` is a listener in the same registry, and so
    // are the elements'.
    // Assigning replaces the previous handler; a non-function clears it.
    // As in HTML ("event handler" activation), one listener stands for the
    // slot from the first assignment until it is cleared, so replacing
    // the handler keeps its place among the other listeners (`<body
    // onload>` stays ahead of a script's `addEventListener('load')` even
    // after `window.onload = f`); a `false` return cancels the event
    // ("event handler processing"). `beforeunload` is accepted and never
    // fired (no unload model).
    // The window's slots, by type, for the engine's own callers (`<body
    // on*>` and `document.body.onload` — never through `window.onX`,
    // which a page can redefine).
    var windowSlots = Object.create(null);
    function handlerSlot(key, type) {
        var current = null;
        var listener = null;
        function get() { return current; }
        function set(fn) {
            current = typeof fn === 'function' ? fn : null;
            if (!current && listener) {
                remove(key, type, listener, false);
                listener = null;
            } else if (current && !listener) {
                listener = function (event) {
                    if (!current) return undefined;
                    var result = apply(current, this, [event]);
                    if (result === false && event && event.preventDefault) event.preventDefault();
                    return result;
                };
                add(key, type, listener, false);
            } else if (current) {
                // Same listener, new handler: it runs under the script
                // that assigned it now (round 6 P2 attribution), not the
                // one that first filled the slot.
                var byType = byTypeFor(key, false);
                var arr = byType ? byType[type] : null;
                var at = arr ? findRecord(arr, listener, false) : -1;
                if (at >= 0) arr[at].src = survey.src();
            }
        }
        return { get: get, set: set };
    }
    function defineHandler(obj, key, type) {
        var slot = handlerSlot(key, type);
        if (obj === globalThis) windowSlots[type] = slot;
        defineProperty(obj, 'on' + type, {
            get: slot.get,
            set: slot.set,
            configurable: true, enumerable: true,
        });
    }
    // An element's, by node: `el.onclick = f` and its `onclick` attribute
    // (dom_bootstrap.js, inline_handlers_boot.js) are one and the same.
    var elementSlots = create(null);
    globalThis.__mb_element_handler_get = function (id, type) {
        var slots = elementSlots[id];
        return slots && slots[type] ? slots[type].get() : null;
    };
    globalThis.__mb_element_handler_set = function (id, type, fn) {
        var slots = elementSlots[id];
        if (!slots) slots = elementSlots[id] = create(null);
        if (!slots[type]) slots[type] = handlerSlot(id, type);
        slots[type].set(fn);
    };
    // Window's own handlers, and the ones `<body>`/`<frameset>` forward to
    // it (HTML "Window-reflecting body element event handler set" +
    // `WindowEventHandlers` — `state/editing.rs`
    // `WINDOW_REFLECTING_BODY_HANDLERS`), so `<body onhashchange>` has a
    // slot to land in. Most never fire here; the slot is what pages read.
    var windowHandlers = [
        'load', 'error', 'resize', 'scroll', 'focus', 'blur',
        'afterprint', 'beforeprint', 'beforeunload', 'hashchange',
        'languagechange', 'message', 'messageerror', 'offline', 'online',
        'pagehide', 'pagereveal', 'pageshow', 'pageswap', 'popstate',
        'rejectionhandled', 'storage', 'unhandledrejection', 'unload',
    ];
    for (var wh = 0; wh < windowHandlers.length; wh++) {
        defineHandler(globalThis, 'window', windowHandlers[wh]);
    }
    globalThis.__mb_window_handler_get = function (type) {
        var slot = windowSlots[type];
        return slot ? slot.get() : null;
    };
    globalThis.__mb_window_handler_set = function (type, fn) {
        var slot = windowSlots[type];
        if (slot) slot.set(fn);
    };
    defineHandler(doc, 'document', 'readystatechange');
    defineHandler(doc, 'document', 'visibilitychange');

    // Event.prototype: the propagation flags the dispatcher reads, and the
    // legacy initialiser (`document.createEvent` makes an uninitialized
    // event; `initEvent` sets it up).
    EventProto.stopPropagation = function () { hide(this, '__propStopped', true); };
    EventProto.stopImmediatePropagation = function () {
        hide(this, '__propStopped', true);
        hide(this, '__immediateStopped', true);
    };
    EventProto.composedPath = composedPath;
    EventProto.initEvent = function (type, bubbles, cancelable) {
        if (this.__mb_dispatching === true) return;
        hide(this, '__mb_uninitialized', false);
        this.type = String(type);
        this.bubbles = !!bubbles;
        this.cancelable = !!cancelable;
        this.defaultPrevented = false;
        this.target = null;
        hide(this, '__propStopped', false);
        hide(this, '__immediateStopped', false);
    };
    globalThis.__mb_mark_uninitialized = function (event) {
        hide(event, '__mb_uninitialized', true);
        return event;
    };
})();
