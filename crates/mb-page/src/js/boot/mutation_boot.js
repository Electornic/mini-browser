// MutationObserver (compat round 6 2a, D3 A) — the JS half of
// `js/mutation.rs`. Records are queued in Rust by NodeId; this file wraps
// them at delivery (one notify microtask per "queue a mutation observer
// microtask") and owns the observer objects.
(function () {
    var g = globalThis;
    function take(name) { var f = g[name]; delete g[name]; return f; }
    var create = take('__mb_mo_create');
    var observeNative = take('__mb_mo_observe');
    var disconnectNative = take('__mb_mo_disconnect');
    var takeNative = take('__mb_mo_take');
    var begin = take('__mb_mo_begin');
    // Captured now: pages replace these (bootstrap rule — AGENTS.md).
    var parse = JSON.parse;
    var queueMicrotask = g.queueMicrotask;
    var makeNode = g.__mb_make_node;
    var reportError = g.__mb_report_error;
    var doc = g.document;
    var apply = Reflect.apply;
    var StringCtor = String;
    var mapGet = Map.prototype.get, mapSet = Map.prototype.set, mapDelete = Map.prototype.delete;
    var wmGet = WeakMap.prototype.get, wmSet = WeakMap.prototype.set;

    // id → observer while it has registrations (they keep it alive, as
    // nodes do in the spec); observer → { id, callback }.
    var live = new Map();
    var state = new WeakMap();

    function stateOf(o) {
        var s = (o !== null && typeof o === 'object') ? apply(wmGet, state, [o]) : undefined;
        if (!s) throw new TypeError("Illegal invocation");
        return s;
    }

    function nodeList(ids) {
        var out = [];
        for (var i = 0; i < ids.length; i++) {
            var n = makeNode(ids[i]);
            if (n !== null) out.push(n);
        }
        out.item = function (i) { return i >= 0 && i < this.length ? this[i] : null; };
        return out;
    }

    function MutationRecord() { throw new TypeError("Illegal constructor"); }
    var recordProto = MutationRecord.prototype;

    function wrap(json) {
        var raw = parse(json), out = [];
        for (var i = 0; i < raw.length; i++) {
            var r = raw[i];
            var rec = Object.create(recordProto);
            rec.type = r[0];
            rec.target = makeNode(r[1]);
            rec.addedNodes = nodeList(r[2]);
            rec.removedNodes = nodeList(r[3]);
            rec.previousSibling = r[4] == null ? null : makeNode(r[4]);
            rec.nextSibling = r[5] == null ? null : makeNode(r[5]);
            rec.attributeName = r[6];
            rec.attributeNamespace = null;
            rec.oldValue = r[7];
            out.push(rec);
        }
        return out;
    }

    function MutationObserver(callback) {
        if (!new.target) {
            throw new TypeError("Failed to construct 'MutationObserver': Please use the 'new' operator");
        }
        if (typeof callback !== 'function') {
            throw new TypeError("Failed to construct 'MutationObserver': parameter 1 is not of type 'Function'.");
        }
        apply(wmSet, state, [this, { id: create(), callback: callback }]);
    }
    var proto = MutationObserver.prototype;

    proto.observe = function (target, options) {
        var s = stateOf(this);
        var key;
        if (target === doc) {
            key = -1;
        } else if (target !== null && typeof target === 'object' && typeof target._nodeId === 'number') {
            key = target._nodeId;
        } else if (target !== null && typeof target === 'object' && target.nodeType === 9) {
            return; // a detached document (createHTMLDocument …): no records
        } else {
            throw new TypeError("Failed to execute 'observe' on 'MutationObserver': parameter 1 is not of type 'Node'.");
        }
        var o = options == null ? {} : options;
        var childList = !!o.childList;
        var attributes = o.attributes;
        var characterData = o.characterData;
        var subtree = !!o.subtree;
        var attributeOldValue = o.attributeOldValue;
        var characterDataOldValue = o.characterDataOldValue;
        var filter = o.attributeFilter;
        if ((attributeOldValue !== undefined || filter !== undefined) && attributes === undefined) {
            attributes = true;
        }
        if (characterDataOldValue !== undefined && characterData === undefined) {
            characterData = true;
        }
        attributes = !!attributes;
        characterData = !!characterData;
        if (!childList && !attributes && !characterData) {
            throw new TypeError("Failed to execute 'observe' on 'MutationObserver': " +
                "The options object must set at least one of 'attributes', 'characterData', or 'childList' to true.");
        }
        if (attributeOldValue && !attributes) {
            throw new TypeError("Failed to execute 'observe' on 'MutationObserver': " +
                "The options object may only set 'attributeOldValue' to true when 'attributes' is true or not present.");
        }
        if (filter !== undefined && !attributes) {
            throw new TypeError("Failed to execute 'observe' on 'MutationObserver': " +
                "The options object may only set 'attributeFilter' when 'attributes' is true or not present.");
        }
        if (characterDataOldValue && !characterData) {
            throw new TypeError("Failed to execute 'observe' on 'MutationObserver': " +
                "The options object may only set 'characterDataOldValue' to true when 'characterData' is true or not present.");
        }
        var names = null;
        if (filter !== undefined) {
            names = [];
            for (var i = 0; i < filter.length; i++) names.push(StringCtor(filter[i]));
        }
        var flags = (childList ? 1 : 0) | (attributes ? 2 : 0) | (characterData ? 4 : 0) |
            (subtree ? 8 : 0) | (attributeOldValue ? 16 : 0) | (characterDataOldValue ? 32 : 0);
        observeNative(s.id, key, flags, names);
        apply(mapSet, live, [s.id, this]);
    };

    proto.disconnect = function () {
        var s = stateOf(this);
        disconnectNative(s.id);
        apply(mapDelete, live, [s.id]);
    };

    proto.takeRecords = function () {
        return wrap(takeNative(stateOf(this).id));
    };

    // The notify microtask ("notify mutation observers"): every observer
    // with queued records, in creation order; past the delivery cap
    // (D11) Rust drops the records and returns null.
    var delivering = false;
    function deliver() {
        var ids = begin();
        if (ids == null) return;
        delivering = true;
        for (var i = 0; i < ids.length; i++) {
            var observer = apply(mapGet, live, [ids[i]]);
            var records = wrap(takeNative(ids[i]));
            if (!observer || !records.length) continue;
            var s = apply(wmGet, state, [observer]);
            try {
                apply(s.callback, observer, [records, observer]);
            } catch (err) {
                reportError('MutationObserver callback', err);
            }
        }
        delivering = false;
    }
    // (The observers after the one that was stopped have their turn.)
    g.__mb_survey.onStop(function () {
        if (!delivering) return;
        delivering = false;
        queueMicrotask(deliver);
    });
    g.__mb_mo_schedule = function () { queueMicrotask(deliver); };

    Object.defineProperty(g, 'MutationObserver', {
        value: MutationObserver, writable: true, configurable: true, enumerable: false,
    });
    Object.defineProperty(g, 'MutationRecord', {
        value: MutationRecord, writable: true, configurable: true, enumerable: false,
    });
})();
