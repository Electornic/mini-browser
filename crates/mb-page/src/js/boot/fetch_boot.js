
(function () {
    // Responses share one prototype; each one's body lives in `bodies`
    // (round 5 2c): `text()` / `json()` read it once (`bodyUsed`, a second
    // read rejects — as in browsers). `streams.rs` adds `body` (a
    // `ReadableStream` of the whole body) to the same prototype through
    // `__mb_response_body`, which it takes and deletes at bootstrap.
    var WeakMapCtor = WeakMap;
    var weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;
    var PromiseCtor = Promise;
    var promiseResolve = Promise.resolve, promiseReject = Promise.reject;
    var TypeErrorCtor = TypeError;
    var parseJson = JSON.parse;
    var apply = Reflect.apply;
    var bodies = new WeakMapCtor();
    function bodyOf(res) {
        var b = apply(weakGet, bodies, [res]);
        if (!b) throw new TypeErrorCtor('Illegal invocation');
        return b;
    }
    // The body for a reader: `null` once it was read (or its stream is
    // locked), else the text — now marked read.
    function take(res, method) {
        var b = bodyOf(res);
        if (b.used || (b.isLocked && b.isLocked())) {
            return [false, new TypeErrorCtor("Failed to execute '" + method + "' on 'Response': body stream already read")];
        }
        b.used = true;
        return [true, b.text];
    }
    var responseProto = {
        text: function () {
            var t = take(this, 'text');
            return t[0] ? apply(promiseResolve, PromiseCtor, [t[1]])
                        : apply(promiseReject, PromiseCtor, [t[1]]);
        },
        json: function () {
            var t = take(this, 'json');
            if (!t[0]) return apply(promiseReject, PromiseCtor, [t[1]]);
            try { return apply(promiseResolve, PromiseCtor, [parseJson(t[1])]); }
            catch (err) { return apply(promiseReject, PromiseCtor, [err]); }
        },
    };
    Object.defineProperty(responseProto, 'bodyUsed', {
        get: function () { return bodyOf(this).used; },
        configurable: true,
    });
    globalThis.__mb_response_body = { proto: responseProto, of: bodyOf };

    // `Headers` (compat round 6 2d gave responses read-only headers —
    // velog's Next router reads `res.headers.get('content-type')`; round 7
    // 2c makes it the global constructor velog's GraphQL client calls).
    // A header list of [lower-cased name, value] in insertion order; `get`
    // joins a name's values with ", ", iteration sorts by name and combines
    // (each `set-cookie` value separately — Fetch "sort and combine"). A
    // response's headers are immutable (its guard). Request-guard
    // filtering of forbidden names is not done.
    var states = new WeakMapCtor();
    var weakHas = WeakMap.prototype.has;
    var reTest = RegExp.prototype.test, strReplace = String.prototype.replace;
    var sortFn = Array.prototype.sort, arrPush = Array.prototype.push, arrSplice = Array.prototype.splice;
    var iteratorSym = Symbol.iterator;
    var HEADER_NAME = /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/;
    var BAD_VALUE = /[\0\r\n]/;
    var EDGE_WS = /^[\t\n\r ]+|[\t\n\r ]+$/g;
    function stateOf(h, what) {
        var st = apply(weakGet, states, [h]);
        if (!st) throw new TypeErrorCtor("Failed to execute '" + what + "' on 'Headers': Illegal invocation");
        return st;
    }
    function isHeaders(x) {
        return x !== null && typeof x === 'object' && apply(weakHas, states, [x]);
    }
    function headerName(name, what) {
        var n = String(name);
        if (!apply(reTest, HEADER_NAME, [n])) {
            throw new TypeErrorCtor("Failed to execute '" + what + "' on 'Headers': Invalid name");
        }
        return n.toLowerCase();
    }
    function headerValue(value, what) {
        var v = apply(strReplace, String(value), [EDGE_WS, '']);
        if (apply(reTest, BAD_VALUE, [v])) {
            throw new TypeErrorCtor("Failed to execute '" + what + "' on 'Headers': Invalid value");
        }
        return v;
    }
    function mutable(st, what) {
        if (st.immutable) throw new TypeErrorCtor("Failed to execute '" + what + "' on 'Headers': Headers are immutable");
    }
    function appendTo(st, name, value, what) {
        apply(arrPush, st.list, [[headerName(name, what), headerValue(value, what)]]);
    }
    // HeadersInit: Headers, a sequence of [name, value] pairs, or a record.
    function fill(st, init) {
        if (isHeaders(init)) {
            var from = stateOf(init, 'constructor').list;
            for (var i = 0; i < from.length; i++) apply(arrPush, st.list, [[from[i][0], from[i][1]]]);
            return;
        }
        if (init === null || (typeof init !== 'object' && typeof init !== 'function')) {
            throw new TypeErrorCtor("Failed to construct 'Headers': The provided value is not of type " +
                "'(record<ByteString, ByteString> or sequence<sequence<ByteString>>)'.");
        }
        if (typeof init[iteratorSym] === 'function') {
            var it = init[iteratorSym]();
            for (var step = it.next(); !step.done; step = it.next()) {
                var pair = step.value;
                if (pair === null || typeof pair !== 'object' || typeof pair[iteratorSym] !== 'function') {
                    throw new TypeErrorCtor("Failed to construct 'Headers': The provided value cannot be converted to a sequence.");
                }
                var items = [], pit = pair[iteratorSym]();
                for (var ps = pit.next(); !ps.done; ps = pit.next()) apply(arrPush, items, [ps.value]);
                if (items.length !== 2) {
                    throw new TypeErrorCtor("Failed to construct 'Headers': Invalid value");
                }
                appendTo(st, items[0], items[1], 'append');
            }
            return;
        }
        // Own keys only — symbol-keyed and inherited slots aren't headers.
        var keys = Object.keys(init);
        for (var k = 0; k < keys.length; k++) appendTo(st, keys[k], init[keys[k]], 'append');
    }
    function Headers(init) {
        if (!(this instanceof Headers)) {
            throw new TypeErrorCtor("Failed to construct 'Headers': Please use the 'new' operator, " +
                'this DOM object constructor cannot be called as a function.');
        }
        var st = { list: [], immutable: false };
        if (init !== undefined) fill(st, init);
        apply(weakSet, states, [this, st]);
    }
    function sortedPairs(h, what) {
        var l = stateOf(h, what).list, byName = {}, names = [], out = [];
        for (var i = 0; i < l.length; i++) {
            var n = l[i][0];
            if (!Object.prototype.hasOwnProperty.call(byName, n)) { byName[n] = []; apply(arrPush, names, [n]); }
            apply(arrPush, byName[n], [l[i][1]]);
        }
        apply(sortFn, names, []);
        for (var j = 0; j < names.length; j++) {
            var vs = byName[names[j]];
            if (names[j] === 'set-cookie') {
                for (var c = 0; c < vs.length; c++) apply(arrPush, out, [[names[j], vs[c]]]);
            } else {
                apply(arrPush, out, [[names[j], vs.join(', ')]]);
            }
        }
        return out;
    }
    var headersIterProto = {};
    headersIterProto[iteratorSym] = function () { return this; };
    Object.defineProperty(headersIterProto, Symbol.toStringTag, { value: 'Headers Iterator', configurable: true });
    function iterate(h, what, pick) {
        var p = sortedPairs(h, what), i = 0;
        var it = Object.create(headersIterProto);
        it.next = function () {
            return i < p.length ? { value: pick(p[i++]), done: false } : { value: undefined, done: true };
        };
        return it;
    }
    var headersProto = Headers.prototype;
    headersProto.append = function (name, value) {
        var st = stateOf(this, 'append');
        mutable(st, 'append');
        appendTo(st, name, value, 'append');
    };
    headersProto.set = function (name, value) {
        var st = stateOf(this, 'set');
        mutable(st, 'set');
        var n = headerName(name, 'set'), v = headerValue(value, 'set'), l = st.list, found = false;
        for (var i = 0; i < l.length; i++) {
            if (l[i][0] !== n) continue;
            if (!found) { l[i] = [n, v]; found = true; } else { apply(arrSplice, l, [i, 1]); i--; }
        }
        if (!found) apply(arrPush, l, [[n, v]]);
    };
    headersProto['delete'] = function (name) {
        var st = stateOf(this, 'delete');
        mutable(st, 'delete');
        var n = headerName(name, 'delete'), l = st.list;
        for (var i = l.length - 1; i >= 0; i--) if (l[i][0] === n) apply(arrSplice, l, [i, 1]);
    };
    headersProto.get = function (name) {
        var l = stateOf(this, 'get').list, n = headerName(name, 'get'), vs = [];
        for (var i = 0; i < l.length; i++) if (l[i][0] === n) apply(arrPush, vs, [l[i][1]]);
        return vs.length ? vs.join(', ') : null;
    };
    headersProto.has = function (name) {
        var l = stateOf(this, 'has').list, n = headerName(name, 'has');
        for (var i = 0; i < l.length; i++) if (l[i][0] === n) return true;
        return false;
    };
    headersProto.getSetCookie = function () {
        var l = stateOf(this, 'getSetCookie').list, out = [];
        for (var i = 0; i < l.length; i++) if (l[i][0] === 'set-cookie') apply(arrPush, out, [l[i][1]]);
        return out;
    };
    headersProto.forEach = function (callback, thisArg) {
        var p = sortedPairs(this, 'forEach');
        for (var i = 0; i < p.length; i++) apply(callback, thisArg, [p[i][1], p[i][0], this]);
    };
    headersProto.entries = function () { return iterate(this, 'entries', function (e) { return e; }); };
    headersProto.keys = function () { return iterate(this, 'keys', function (e) { return e[0]; }); };
    headersProto.values = function () { return iterate(this, 'values', function (e) { return e[1]; }); };
    headersProto[iteratorSym] = headersProto.entries;
    Object.defineProperty(headersProto, Symbol.toStringTag, { value: 'Headers', configurable: true });
    globalThis.Headers = Headers;
    // A response's headers, from the hook's flat [name, value, …] list.
    function makeHeaders(flat) {
        var h = Object.create(headersProto);
        var st = { list: [], immutable: true };
        for (var i = 0; i + 1 < flat.length; i += 2) apply(arrPush, st.list, [[String(flat[i]).toLowerCase(), String(flat[i + 1])]]);
        apply(weakSet, states, [h, st]);
        return h;
    }

    // Request bodies (round 7 2c): `web_data.rs` fills `extract` (Blob,
    // FormData, URLSearchParams, buffers) after it registers — fetch and
    // XHR share this slot (XHR takes it from `__mb_body_slot`, web_data
    // takes and deletes it). Until then a body is its string.
    // `extract(body)` → [payload, binary, content type | null]; a binary
    // payload is a byte string (one char per byte) the hook turns back
    // into bytes.
    var bodySlot = { extract: function (body) { return [String(body), false, 'text/plain;charset=UTF-8']; } };
    globalThis.__mb_body_slot = bodySlot;

    function makeResponse(ok, status, statusText, url, body, headers) {
        var res = Object.create(responseProto);
        res.ok = ok;
        res.status = status;
        res.statusText = statusText;
        res.url = url;
        res.headers = makeHeaders(headers || []);
        apply(weakSet, bodies, [res, { text: body, used: false, stream: null, isLocked: null,
                                       status: status }]);
        return res;
    }

    // Requests off the main thread (round 7 4c — `requests.rs`): the
    // hook starts one and returns its id; the event loop calls
    // `__mb_net_settle(id, response, error)` when it is done. Shared with
    // the asynchronous XMLHttpRequest (`xhr_boot.js`).
    var inflight = Object.create(null);
    globalThis.__mb_net_request = function (kind, url, method, headers, body, binary, done) {
        var id = globalThis.__mb_net_start(kind, url, method, headers, body, binary);
        inflight[id] = done;
        return id;
    };
    globalThis.__mb_net_settle = function (id, t, error) {
        var done = inflight[id];
        if (!done) return;
        delete inflight[id];
        done(t, error);
    };

    globalThis.fetch = function (url, init) {
        var method = 'GET';
        var headers_flat = [];
        var body = '', binary = false, contentType = null;
        // init must be undefined / null / object — primitives are
        // explicitly rejected per the WHATWG spec, mirroring boa's
        // parse_request_init synchronous TypeError.
        if (init != null) {
            var t = typeof init;
            if (t !== 'object' && t !== 'function') {
                return Promise.reject(new TypeError('fetch: init argument must be an object'));
            }
            if (init.method != null) method = String(init.method).toUpperCase();
            try {
                if (init.headers != null) {
                    var l = stateOf(isHeaders(init.headers) ? init.headers : new Headers(init.headers), 'fetch').list;
                    for (var i = 0; i < l.length; i++) apply(arrPush, headers_flat, [l[i][0], l[i][1]]);
                }
                if (init.body != null) {
                    var e = bodySlot.extract(init.body);
                    body = e[0]; binary = e[1]; contentType = e[2];
                }
            } catch (err) {
                return Promise.reject(err);
            }
            // The body's own type unless the page set one (Fetch "extract").
            if (contentType !== null) {
                var has = false;
                for (var j = 0; j < headers_flat.length; j += 2) if (headers_flat[j] === 'content-type') has = true;
                if (!has) apply(arrPush, headers_flat, ['content-type', contentType]);
            }
            // AbortSignal (compat round 4 2b): an already-aborted signal
            // rejects at once; one aborted while the request is out
            // rejects then (round 7 4c), with the signal's reason, as in a
            // browser.
            if (init.signal != null && init.signal.aborted === true) {
                return Promise.reject(init.signal.reason);
            }
        }
        var signal = init != null ? init.signal : null;
        return new PromiseCtor(function (resolve, reject) {
            var settled = false;
            globalThis.__mb_net_request('fetch', String(url), method, headers_flat, body, binary,
                function (t, error) {
                    if (settled) return;
                    settled = true;
                    if (error) reject(new TypeErrorCtor('fetch: network error: ' + error));
                    else resolve(makeResponse(t[0], t[1], t[2], t[3], t[4], t[5]));
                });
            if (signal != null && typeof signal.addEventListener === 'function') {
                signal.addEventListener('abort', function () {
                    if (settled) return;
                    settled = true;
                    reject(signal.reason);
                });
            }
        });
    };
})();
