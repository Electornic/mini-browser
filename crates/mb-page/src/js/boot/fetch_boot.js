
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
        return [true, b];
    }
    // `text()` and `json()` of a response or a request.
    function read(res, method, use) {
        var t = take(res, method);
        if (!t[0]) return apply(promiseReject, PromiseCtor, [t[1]]);
        // (A page's own stream is read to its end first.)
        if (t[1].source) return slot.readAll(t[1].source, use);
        try { return apply(promiseResolve, PromiseCtor, [use(t[1].text)]); }
        catch (err) { return apply(promiseReject, PromiseCtor, [err]); }
    }
    function asItIs(text) { return text; }
    var responseProto = {
        text: function () { return read(this, 'text', asItIs); },
        json: function () { return read(this, 'json', parseJson); },
    };
    Object.defineProperty(responseProto, 'bodyUsed', {
        get: function () { return bodyOf(this).used; },
        configurable: true,
    });
    // (`streams_boot.js` fills in the rest.)
    var slot = { proto: responseProto, of: bodyOf, isStream: function () { return false; } };
    globalThis.__mb_response_body = slot;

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
    slot.bytes = function (text, bytes) { return bodySlot.bytes(text, bytes); };

    function makeResponse(ok, status, statusText, url, body, headers, bytes) {
        var res = Object.create(responseProto);
        res.ok = ok;
        res.status = status;
        res.statusText = statusText;
        res.url = url;
        res.headers = makeHeaders(headers || []);
        res.type = 'basic';
        res.redirected = false;
        apply(weakSet, bodies, [res, { text: body, bytes: bytes, used: false, stream: null, isLocked: null,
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

    // `Request` / `Response` constructors (compat round 7 4h — github's
    // React Router wraps every route loader in `new Request(url, {signal})`;
    // with no `Request` the loader threw and the code view never asked for
    // its commit cells). `fetch` responses are `Response`s (one prototype).
    // Bodies are text: a binary payload (Blob, buffer) reads back as its
    // UTF-8 decoding, though a `Request` sends it as it was (`sent`) and the
    // stream of a `Response` gives its bytes (`bytes`, a char for each). No
    // `arrayBuffer()` / `blob()` / `formData()` yet.
    var objectCreate = Object.create, defineProp = Object.defineProperty;
    var StringCtor = String, RangeErrorCtor = RangeError;
    var strToUpper = String.prototype.toUpperCase;
    var stringify = JSON.stringify;
    var URLCtor = null, AbortControllerCtor = null;
    function resolveUrl(input, what) {
        // URL and AbortController register after this file; bound on first use.
        if (URLCtor === null) URLCtor = globalThis.URL;
        var base = globalThis.location ? globalThis.location.href : undefined;
        try { return new URLCtor(StringCtor(input), base).href; }
        catch (err) { throw new TypeErrorCtor("Failed to construct '" + what + "': Invalid URL"); }
    }
    function bytesToText(payload) {
        try { return decodeURIComponent(escape(payload)); } catch (err) { return payload; }
    }
    // [text, content type | null, what `extract` gave] of a BodyInit; null
    // body → null.
    function extractBody(body) {
        if (body == null) return null;
        var e = bodySlot.extract(body);
        return [e[1] ? bytesToText(e[0]) : e[0], e[2], e];
    }
    function streamError() { return new TypeErrorCtor('A request cannot send a ReadableStream here'); }
    function freshHeaders(init) {
        return init === undefined ? new Headers() : new Headers(init);
    }
    function setDefaultType(headers, type) {
        if (type !== null && !headers.has('content-type')) headers.set('content-type', type);
    }
    function bodyReaders(proto, what) {
        proto.text = function () { return read(this, 'text', asItIs); };
        proto.json = function () { return read(this, 'json', parseJson); };
        defineProp(proto, 'bodyUsed', {
            get: function () { return bodyOf(this).used; }, configurable: true,
        });
        defineProp(proto, Symbol.toStringTag, { value: what, configurable: true });
    }

    function Response(body, init) {
        if (!(this instanceof Response)) {
            throw new TypeErrorCtor("Failed to construct 'Response': Please use the 'new' operator, " +
                'this DOM object constructor cannot be called as a function.');
        }
        if (init != null && typeof init !== 'object') {
            throw new TypeErrorCtor("Failed to construct 'Response': The provided value is not of type 'ResponseInit'.");
        }
        init = init || {};
        var status = init.status === undefined ? 200 : +init.status;
        if (!(status >= 200 && status <= 599) || status !== Math.floor(status)) {
            throw new RangeErrorCtor("Failed to construct 'Response': The status provided (" + init.status +
                ') is outside the range [200, 599].');
        }
        var headers = freshHeaders(init.headers);
        var source = slot.isStream(body) ? body : null;
        var b = source ? ['', null] : extractBody(body);
        if (b !== null && (status === 204 || status === 205 || status === 304)) {
            throw new TypeErrorCtor("Failed to construct 'Response': Response with null body status cannot have body");
        }
        if (b !== null) setDefaultType(headers, b[1]);
        this.ok = status >= 200 && status <= 299;
        this.status = status;
        this.statusText = init.statusText === undefined ? '' : StringCtor(init.statusText);
        this.url = '';
        this.headers = headers;
        this.type = 'default';
        this.redirected = false;
        var state = { text: b === null ? '' : b[0], bytes: b !== null && b[2] && b[2][1] ? b[2][0] : null,
                      used: false, stream: source, isLocked: null,
                      status: status, source: source };
        if (source) slot.adopt(source, state);
        apply(weakSet, bodies, [this, state]);
    }
    Response.prototype = responseProto;
    defineProp(responseProto, 'constructor', { value: Response, writable: true, configurable: true });
    defineProp(responseProto, Symbol.toStringTag, { value: 'Response', configurable: true });
    responseProto.clone = function () {
        var b = bodyOf(this);
        if (b.used) throw new TypeErrorCtor("Failed to execute 'clone' on 'Response': Response body is already used");
        if (b.source) throw new TypeErrorCtor("Failed to execute 'clone' on 'Response': a body that is a page's ReadableStream cannot be cloned here");
        var copy = objectCreate(responseProto);
        copy.ok = this.ok; copy.status = this.status; copy.statusText = this.statusText;
        copy.url = this.url; copy.type = this.type; copy.redirected = this.redirected;
        copy.headers = this.headers;
        var hs = apply(weakGet, states, [this.headers]);
        if (hs) {
            var h = objectCreate(headersProto);
            var list = [];
            for (var i = 0; i < hs.list.length; i++) apply(arrPush, list, [[hs.list[i][0], hs.list[i][1]]]);
            apply(weakSet, states, [h, { list: list, immutable: hs.immutable }]);
            copy.headers = h;
        }
        apply(weakSet, bodies, [copy, { text: b.text, bytes: b.bytes, used: false, stream: null, isLocked: null,
                                        status: b.status }]);
        return copy;
    };
    Response.json = function (data, init) {
        var text = stringify(data);
        if (text === undefined) throw new TypeErrorCtor("Failed to execute 'json' on 'Response': The data is not JSON serializable");
        // `application/json` unless the init's headers name a type.
        var headers = freshHeaders(init != null ? init.headers : undefined);
        if (!headers.has('content-type')) headers.set('content-type', 'application/json');
        var opts = { headers: headers };
        if (init != null) { opts.status = init.status; opts.statusText = init.statusText; }
        return new Response(text, opts);
    };
    Response.error = function () {
        var res = new Response(null, { status: 200 });
        res.ok = false; res.status = 0; res.type = 'error';
        return res;
    };
    Response.redirect = function (url, status) {
        status = status === undefined ? 302 : +status;
        if (status !== 301 && status !== 302 && status !== 303 && status !== 307 && status !== 308) {
            throw new RangeErrorCtor("Failed to execute 'redirect' on 'Response': Invalid status code");
        }
        return new Response(null, { status: status, headers: { location: resolveUrl(url, 'Response') } });
    };
    globalThis.Response = Response;

    var requests = new WeakMapCtor();
    var FORBIDDEN_METHODS = { CONNECT: 1, TRACE: 1, TRACK: 1 };
    var NORMAL_METHODS = { DELETE: 1, GET: 1, HEAD: 1, OPTIONS: 1, POST: 1, PUT: 1, PATCH: 1 };
    function Request(input, init) {
        if (!(this instanceof Request)) {
            throw new TypeErrorCtor("Failed to construct 'Request': Please use the 'new' operator, " +
                'this DOM object constructor cannot be called as a function.');
        }
        if (init != null && typeof init !== 'object' && typeof init !== 'function') {
            throw new TypeErrorCtor("Failed to construct 'Request': The provided value is not of type 'RequestInit'.");
        }
        init = init || {};
        var from = input instanceof Request ? apply(weakGet, requests, [input]) : null;
        var st = {
            url: from ? from.url : resolveUrl(input, 'Request'),
            method: from ? from.method : 'GET',
            headers: null,
            body: from ? from.body : null,
            sent: from ? from.sent : null,
            stream: from ? from.stream : false,
            signal: init.signal !== undefined ? init.signal : from ? from.signal : null,
            credentials: StringCtor(init.credentials || (from ? from.credentials : 'same-origin')),
            mode: StringCtor(init.mode || (from ? from.mode : 'cors')),
            cache: StringCtor(init.cache || (from ? from.cache : 'default')),
            redirect: StringCtor(init.redirect || (from ? from.redirect : 'follow')),
        };
        if (from && init.body === undefined && bodyOf(input).used) {
            throw new TypeErrorCtor("Failed to construct 'Request': Cannot construct a Request with a Request object that has already been used.");
        }
        if (init.method !== undefined) {
            var m = StringCtor(init.method);
            var upper = apply(strToUpper, m, []);
            if (FORBIDDEN_METHODS[upper]) {
                throw new TypeErrorCtor("Failed to construct 'Request': '" + m + "' HTTP method is unsupported.");
            }
            st.method = NORMAL_METHODS[upper] ? upper : m;
        }
        st.headers = freshHeaders(init.headers !== undefined ? init.headers : from ? from.headers : undefined);
        if (init.body !== undefined) {
            var b = extractBody(init.body);
            st.body = b === null ? null : b[0];
            st.sent = b === null ? null : b[2];
            // (Made as in a browser that sends no streams, whose text it is:
            // pages look at its type to find out. Only sending it fails.)
            st.stream = slot.isStream(init.body);
            if (b !== null) setDefaultType(st.headers, b[1]);
        }
        if (st.body !== null && (st.method === 'GET' || st.method === 'HEAD')) {
            throw new TypeErrorCtor("Failed to construct 'Request': Request with GET/HEAD method cannot have body.");
        }
        if (st.signal == null) {
            if (AbortControllerCtor === null) AbortControllerCtor = globalThis.AbortController;
            st.signal = AbortControllerCtor ? new AbortControllerCtor().signal : null;
        }
        apply(weakSet, requests, [this, st]);
        apply(weakSet, bodies, [this, { text: st.body === null ? '' : st.body, used: false, stream: null,
                                        isLocked: null, status: 0 }]);
    }
    var requestProto = Request.prototype;
    function reqState(r, name) {
        var st = apply(weakGet, requests, [r]);
        if (!st) throw new TypeErrorCtor("Failed to read the '" + name + "' property from 'Request': Illegal invocation");
        return st;
    }
    ['url', 'method', 'headers', 'signal', 'credentials', 'mode', 'cache', 'redirect'].forEach(function (name) {
        defineProp(requestProto, name, {
            get: function () { return reqState(this, name)[name]; }, configurable: true, enumerable: true,
        });
    });
    var REQUEST_CONSTANTS = { referrer: 'about:client', referrerPolicy: '', integrity: '',
                              keepalive: false, destination: '', isHistoryNavigation: false };
    for (var rk in REQUEST_CONSTANTS) {
        (function (value) {
            defineProp(requestProto, rk, { get: function () { return value; }, configurable: true, enumerable: true });
        })(REQUEST_CONSTANTS[rk]);
    }
    bodyReaders(requestProto, 'Request');
    requestProto.clone = function () {
        reqState(this, 'clone');
        if (bodyOf(this).used) throw new TypeErrorCtor("Failed to execute 'clone' on 'Request': Request body is already used");
        return new Request(this);
    };
    globalThis.Request = Request;

    globalThis.fetch = function (url, init) {
        // What a `Request` sends: as it was, not as text reads it.
        var sent = null;
        // `fetch(request, init)`: the request's parts, `init` over them.
        if (url instanceof Request && apply(weakHas, requests, [url])) {
            var req;
            try { req = new Request(url, init); } catch (err) { return Promise.reject(err); }
            var rs = apply(weakGet, requests, [req]);
            if (rs.body !== null && init == null) bodyOf(url).used = true;
            init = { method: rs.method, headers: rs.headers, signal: rs.signal,
                     body: rs.body === null ? undefined : rs.body };
            url = rs.url;
            sent = rs.sent;
            if (rs.stream) return Promise.reject(streamError());
        }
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
                    if (slot.isStream(init.body)) throw streamError();
                    var e = sent || bodySlot.extract(init.body);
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
                    else resolve(makeResponse(t[0], t[1], t[2], t[3], t[4], t[5], t[6]));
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
