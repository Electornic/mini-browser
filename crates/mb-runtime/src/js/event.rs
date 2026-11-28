// Event-listener registry + dispatcher. Lives entirely JS-side: the
// registry is closure-scoped, keyed by `nodeId` (elements), the strings
// 'window' / 'document', or — for any other EventTarget (`new
// EventTarget()`, a page subclass, the WebSocket stub) — the object itself
// in a WeakMap. One routine, `runPath`, walks a propagation path for every
// kind of dispatch: engine input events (`__mb_dispatch_chain`, Rust hands
// in the target-first ancestor chain), the lifecycle / history events
// (`__mb_dispatch_global`) and a page's own `target.dispatchEvent(event)`
// (compat round 4 step 2a — it used to be a stub returning true).
//
// Why JS-side: stashing `rquickjs::Persistent<Function>` Rust-side would
// re-introduce the multi-lifetime closure trap (Function<'js> + the
// surrounding `Ctx<'js>` for storing/restoring), and listener identity
// for dedup / removal still has to compare via `===` anyway. Keeping
// the registry in JS gets `===` semantics for free and leaves Rust to
// compute the ancestor chain (which needs the live `Document`).
//
// The path of a connected element ends `…, <html>, document, window`, as
// in a browser: a `document`-level click or keydown listener sees engine
// input too. `DOMContentLoaded` (document) bubbles to window.

use rquickjs::{Ctx, Result};

pub(super) fn register_events(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(EVENT_BOOT)
}

const EVENT_BOOT: &str = r#"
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
    var create = Object.create;
    var hasOwn = Object.prototype.hasOwnProperty;
    var WeakMapCtor = WeakMap;
    var weakGet = WeakMap.prototype.get;
    var weakSet = WeakMap.prototype.set;
    var TypeErrorCtor = TypeError;
    var ErrorCtor = Error;
    var doc = globalThis.document;
    var makeElement = globalThis.__mb_make_element;
    var reportError = globalThis.__mb_report_error;
    var eventPath = globalThis.__mb_event_path;
    var nodeConnected = globalThis.__mb_node_connected;
    delete globalThis.__mb_event_path;
    delete globalThis.__mb_node_connected;
    var EventProto = globalThis.Event.prototype;

    // { key: { type: [fn, ...] } } for numeric node ids and the two
    // strings; other targets in `objects`. Identity-based dedup: the same
    // `(target, type, callback)` registered twice counts once (WHATWG).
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

    function add(key, type, fn) {
        if (typeof fn !== 'function') return;
        var byType = byTypeFor(key, true);
        var arr = byType[type];
        if (!arr) arr = byType[type] = [];
        if (apply(indexOf, arr, [fn]) === -1) apply(push, arr, [fn]);
    }

    function remove(key, type, fn) {
        if (typeof fn !== 'function') return;
        var byType = byTypeFor(key, false);
        if (!byType) return;
        var arr = byType[type];
        if (!arr) return;
        var idx = apply(indexOf, arr, [fn]);
        if (idx >= 0) apply(splice, arr, [idx, 1]);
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

    // Drop every entry for the listed `nodeId`s. Used by the `innerHTML`
    // setter to reap listeners that lived on the soon-to-be-tombstoned
    // subtree.
    globalThis.__mb_listener_prune = function (nodeIds) {
        if (!nodeIds || !nodeIds.length) return;
        for (var i = 0; i < nodeIds.length; i++) delete registry[nodeIds[i]];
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
        if (typeof key === 'number') return makeElement(key);
        return key;
    }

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

    // Fire `key`'s listeners for the event's type. A snapshot, so a
    // handler that removes itself mid-iteration doesn't shorten the walk.
    function invoke(key, event, type) {
        var byType = byTypeFor(key, false);
        if (!byType) return;
        var arr = byType[type];
        if (!arr || arr.length === 0) return;
        var snapshot = apply(slice, arr, []);
        for (var j = 0; j < snapshot.length; j++) {
            if (event.__immediateStopped === true) break;
            try { apply(snapshot[j], event.currentTarget, [event]); }
            catch (err) { reportError('' + type + ' listener', err); }
        }
    }

    // `keys` is target-first. The target's listeners always run (phase
    // AT_TARGET); the rest only when the event bubbles (BUBBLING_PHASE).
    function runPath(event, keys, bubbles) {
        var type = String(event.type);
        for (var i = 0; i < keys.length; i++) {
            if (stopped(event)) break;
            if (i > 0 && !bubbles) break;
            setField(event, 'currentTarget', targetOf(keys[i]));
            setField(event, 'eventPhase', i === 0 ? 2 : 3);
            invoke(keys[i], event, type);
        }
    }

    function makeEvent(type, targetId, key, isKeyboard) {
        var event = {
            type: type,
            target: makeElement(targetId),
            currentTarget: null,
            eventPhase: 0,
            bubbles: true,
            cancelable: true,
            isTrusted: true,
            defaultPrevented: false,
            // Hidden flags — not part of the public Event surface but
            // observed by the dispatcher between handlers / ancestors.
            __propStopped: false,
            __immediateStopped: false,
            preventDefault: function () { this.defaultPrevented = true; },
            stopPropagation: function () { this.__propStopped = true; },
            stopImmediatePropagation: function () {
                this.__propStopped = true;
                this.__immediateStopped = true;
            },
        };
        if (isKeyboard) event.key = key == null ? '' : String(key);
        return event;
    }

    // Engine input: `ancestorIds` is target-first → root; `connected`
    // (the root is in the document) extends the path to document and
    // window. Returns `defaultPrevented` so the Rust caller can decide
    // whether to skip the default action (link navigate, form submit,
    // default text-input handling).
    globalThis.__mb_dispatch_chain = function (
        targetId, type, key, isKeyboard, ancestorIds, connected
    ) {
        var event = makeEvent(type, targetId, key, isKeyboard);
        var keys = apply(slice, ancestorIds, []);
        if (connected) apply(push, keys, ['document', 'window']);
        runPath(event, keys, true);
        return event.defaultPrevented;
    };

    // Window / document events from the lifecycle (`DOMContentLoaded` /
    // `load`) and history (`popstate` / `hashchange`). `detail`
    // shallow-copies onto the event (e.g. `{ state }` for popstate).
    // Returns `defaultPrevented`.
    globalThis.__mb_dispatch_global = function (which, type, detail) {
        var target = (which === 'window') ? globalThis : doc;
        var event = {
            type: type,
            target: target,
            currentTarget: target,
            eventPhase: 0,
            bubbles: type === 'DOMContentLoaded',
            cancelable: false,
            isTrusted: true,
            defaultPrevented: false,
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
        var keys = (which === 'document' && event.bubbles) ? ['document', 'window'] : [which];
        runPath(event, keys, true);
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
        var keys;
        if (typeof key === 'number') {
            keys = eventPath(key);
            if (keys.length && nodeConnected(keys[keys.length - 1])) {
                apply(push, keys, ['document', 'window']);
            }
        } else if (key === 'document') {
            keys = ['document', 'window'];
        } else {
            keys = [key];
        }
        hide(event, '__mb_dispatching', true);
        hide(event, '__propStopped', false);
        hide(event, '__immediateStopped', false);
        setField(event, 'target', target);
        setField(event, 'isTrusted', false);
        try {
            runPath(event, keys, event.bubbles === true);
        } finally {
            hide(event, '__mb_dispatching', false);
            hide(event, '__propStopped', false);
            hide(event, '__immediateStopped', false);
            if (event.cancelBubble === true) setField(event, 'cancelBubble', false);
            setField(event, 'currentTarget', null);
            setField(event, 'eventPhase', 0);
        }
        return event.defaultPrevented !== true;
    }

    // EventTarget methods for every target. Element wrappers, `document`
    // and `window` have their own add/remove (same registry), so these
    // serve the rest — `new EventTarget()`, page subclasses, the stubs.
    var ETProto = globalThis.EventTarget.prototype;
    ETProto.addEventListener = function (type, fn) { add(keyOf(this), String(type), fn); };
    ETProto.removeEventListener = function (type, fn) { remove(keyOf(this), String(type), fn); };
    ETProto.dispatchEvent = function (event) { return dispatchObject(this, event); };
    globalThis.HTMLElement.prototype.dispatchEvent = ETProto.dispatchEvent;
    doc.dispatchEvent = ETProto.dispatchEvent;
    globalThis.dispatchEvent = ETProto.dispatchEvent;

    // Event.prototype: the propagation flags the dispatcher reads, and the
    // legacy initialiser (`document.createEvent` makes an uninitialized
    // event; `initEvent` sets it up).
    EventProto.stopPropagation = function () { hide(this, '__propStopped', true); };
    EventProto.stopImmediatePropagation = function () {
        hide(this, '__propStopped', true);
        hide(this, '__immediateStopped', true);
    };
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
"#;
