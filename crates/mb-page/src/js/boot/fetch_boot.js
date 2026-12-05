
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

    function makeResponse(ok, status, statusText, url, body) {
        var res = Object.create(responseProto);
        res.ok = ok;
        res.status = status;
        res.statusText = statusText;
        res.url = url;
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
            return Promise.resolve(makeResponse(t[0], t[1], t[2], t[3], t[4]));
        } catch (err) {
            return Promise.reject(err);
        }
    };
})();
