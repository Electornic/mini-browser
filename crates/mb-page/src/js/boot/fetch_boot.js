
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

    // `response.headers` (compat round 6 2d — velog: the Next router reads
    // `res.headers.get('content-type')` before it takes an RSC payload).
    // Read-only, like a response's guard: names lower-cased, a repeated
    // name's values joined with ", ", iteration in sorted name order. No
    // global `Headers` constructor — only what a fetched response carries.
    var lists = new WeakMapCtor();
    function listOf(h) {
        var l = apply(weakGet, lists, [h]);
        if (!l) throw new TypeErrorCtor('Illegal invocation');
        return l;
    }
    function lower(name) { return String(name).toLowerCase(); }
    function pairs(h) {
        var l = listOf(h), out = [];
        for (var i = 0; i < l.length; i++) out.push([l[i][0], l[i][1]]);
        return out;
    }
    function iterate(h, pick) {
        var p = pairs(h), i = 0;
        var it = {
            next: function () {
                return i < p.length ? { value: pick(p[i++]), done: false } : { value: undefined, done: true };
            },
        };
        it[Symbol.iterator] = function () { return it; };
        return it;
    }
    var headersProto = {
        get: function (name) {
            var l = listOf(this), n = lower(name);
            for (var i = 0; i < l.length; i++) if (l[i][0] === n) return l[i][1];
            return null;
        },
        has: function (name) { return this.get(name) !== null; },
        forEach: function (callback, thisArg) {
            var p = pairs(this);
            for (var i = 0; i < p.length; i++) apply(callback, thisArg, [p[i][1], p[i][0], this]);
        },
        entries: function () { return iterate(this, function (e) { return e; }); },
        keys: function () { return iterate(this, function (e) { return e[0]; }); },
        values: function () { return iterate(this, function (e) { return e[1]; }); },
    };
    headersProto[Symbol.iterator] = headersProto.entries;
    function makeHeaders(flat) {
        var byName = {}, names = [];
        for (var i = 0; i + 1 < flat.length; i += 2) {
            var n = lower(flat[i]);
            if (Object.prototype.hasOwnProperty.call(byName, n)) byName[n] += ', ' + flat[i + 1];
            else { byName[n] = String(flat[i + 1]); names.push(n); }
        }
        names.sort();
        var list = [];
        for (var j = 0; j < names.length; j++) list.push([names[j], byName[names[j]]]);
        var h = Object.create(headersProto);
        apply(weakSet, lists, [h, list]);
        return h;
    }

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

    globalThis.fetch = function (url, init) {
        var method = 'GET';
        var headers_flat = [];
        var body = '';
        // init must be undefined / null / object — primitives are
        // explicitly rejected per the WHATWG spec, mirroring boa's
        // parse_request_init synchronous TypeError.
        if (init != null) {
            var t = typeof init;
            if (t !== 'object' && t !== 'function') {
                return Promise.reject(new TypeError('fetch: init argument must be an object'));
            }
            if (init.method != null) method = String(init.method).toUpperCase();
            if (init.headers != null) {
                var ht = typeof init.headers;
                if (ht !== 'object') {
                    return Promise.reject(new TypeError('fetch: headers must be an object'));
                }
                var h = init.headers;
                // Walk own keys only — symbol-keyed entries are not HTTP
                // headers (matching boa) and inherited prototype slots
                // shouldn't leak through.
                var keys = Object.keys(h);
                for (var i = 0; i < keys.length; i++) {
                    var k = keys[i];
                    headers_flat.push(String(k));
                    headers_flat.push(String(h[k]));
                }
            }
            if (init.body != null) body = String(init.body);
            // AbortSignal (compat round 4 2b): the request runs to completion
            // inside this call, so only an already-aborted signal can stop
            // it — rejected with the signal's reason, as in a browser.
            if (init.signal != null && init.signal.aborted === true) {
                return Promise.reject(init.signal.reason);
            }
        }
        try {
            var t = globalThis.__mb_fetch_sync(String(url), method, headers_flat, body);
            return Promise.resolve(makeResponse(t[0], t[1], t[2], t[3], t[4], t[5]));
        } catch (err) {
            return Promise.reject(err);
        }
    };
})();
