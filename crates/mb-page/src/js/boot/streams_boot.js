
(function () {
    var apply = Reflect.apply;
    var defineProperty = Object.defineProperty;
    var objectCreate = Object.create;
    var WeakMapCtor = WeakMap;
    var weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;
    var PromiseCtor = Promise;
    var promiseReject = Promise.reject;
    var promiseThen = Promise.prototype.then;
    var TypeErrorCtor = TypeError;
    var RangeErrorCtor = RangeError;
    var NumberCtor = Number;
    var push = Array.prototype.push, shift = Array.prototype.shift;
    var encode = TextEncoder.prototype.encode, encoder = new TextEncoder();
    var decode = TextDecoder.prototype.decode, decoder = new TextDecoder();
    var responseBody = globalThis.__mb_response_body;
    delete globalThis.__mb_response_body;

    // A high-water mark past this is clamped (robustness: a page's
    // `Infinity` would make "should call pull" true forever).
    var MAX_HIGH_WATER_MARK = 65536;

    function resolved(v) { return new PromiseCtor(function (res) { res(v); }); }
    function rejected(e) { return apply(promiseReject, PromiseCtor, [e]); }
    // `p` is one of ours. What it makes is a plain promise, whatever the page
    // did to `Promise.prototype.constructor` (read by `then`, only here).
    function then(p, onOk, onErr) {
        defineProperty(p, 'constructor', { value: undefined, configurable: true });
        try { return apply(promiseThen, p, [onOk, onErr]); } finally { delete p.constructor; }
    }
    function noop() {}
    function deferred() {
        var d = {};
        d.promise = new PromiseCtor(function (res, rej) { d.resolve = res; d.reject = rej; });
        return d;
    }
    // A promise whose rejection nobody has to handle (`reader.closed`).
    function quiet(d) { then(d.promise, undefined, noop); return d; }
    function result(value, done) { return { value: value, done: done }; }

    var streams = new WeakMapCtor();      // ReadableStream → state
    var controllers = new WeakMapCtor();  // controller → state
    var readers = new WeakMapCtor();      // reader → { st, closed, requests }
    function stateOf(map, obj, what) {
        var st = obj !== null && typeof obj === 'object' ? apply(weakGet, map, [obj]) : undefined;
        if (!st) throw new TypeErrorCtor("Illegal invocation: not a " + what);
        return st;
    }

    // ---- the stream's internal steps (Streams spec, default controller) ---
    function desiredSize(st) {
        if (st.state === 'errored') return null;
        if (st.state === 'closed') return 0;
        return st.highWaterMark - st.queue.length;
    }
    function pendingReads(st) { return st.reader ? st.reader.requests.length : 0; }
    function shouldPull(st) {
        if (st.state !== 'readable' || st.closeRequested || !st.started) return false;
        return pendingReads(st) > 0 || desiredSize(st) > 0;
    }
    function callPullIfNeeded(st) {
        if (!shouldPull(st)) return;
        if (st.pulling) { st.pullAgain = true; return; }
        if (typeof st.pull !== 'function') return;
        st.pulling = true;
        var p;
        try { p = resolved(apply(st.pull, st.source, [st.controller])); }
        catch (e) { errorStream(st, e); return; }
        then(p, function () {
            st.pulling = false;
            if (st.pullAgain) { st.pullAgain = false; callPullIfNeeded(st); }
        }, function (e) { errorStream(st, e); });
    }
    function closeStream(st) {
        st.state = 'closed';
        var r = st.reader;
        if (!r) return;
        while (r.requests.length) apply(shift, r.requests, []).resolve(result(undefined, true));
        r.closed.resolve(undefined);
    }
    function errorStream(st, e) {
        if (st.state !== 'readable') return;
        st.state = 'errored';
        st.storedError = e;
        st.queue = [];
        var r = st.reader;
        if (!r) return;
        while (r.requests.length) apply(shift, r.requests, []).reject(e);
        r.closed.reject(e);
    }
    // (Each response that it is the body of is used from then on.)
    function disturb(st) {
        st.disturbed = true;
        for (var i = 0; i < st.bodies.length; i++) st.bodies[i].used = true;
        st.bodies = [];
    }
    function cancelStream(st, reason) {
        disturb(st);
        if (st.state === 'closed') return resolved(undefined);
        if (st.state === 'errored') return rejected(st.storedError);
        st.queue = [];
        closeStream(st);
        var p;
        try {
            p = typeof st.cancel === 'function' ? resolved(apply(st.cancel, st.source, [reason])) : resolved(undefined);
        } catch (e) { return rejected(e); }
        return then(p, function () { return undefined; });
    }
    function readFrom(st) {
        disturb(st);
        if (st.queue.length) {
            var chunk = apply(shift, st.queue, []);
            if (st.closeRequested && !st.queue.length) closeStream(st);
            else callPullIfNeeded(st);
            return resolved(result(chunk, false));
        }
        if (st.state === 'closed') return resolved(result(undefined, true));
        if (st.state === 'errored') return rejected(st.storedError);
        var d = deferred();
        apply(push, st.reader.requests, [d]);
        callPullIfNeeded(st);
        return d.promise;
    }

    // ---- ReadableStreamDefaultController ----------------------------------
    function ReadableStreamDefaultController() { throw new TypeErrorCtor('Illegal constructor'); }
    var controllerProto = ReadableStreamDefaultController.prototype;
    function method(proto, name, fn) {
        defineProperty(proto, name, { value: fn, writable: true, configurable: true, enumerable: true });
    }
    function getter(proto, name, fn) {
        defineProperty(proto, name, { get: fn, configurable: true, enumerable: true });
    }
    getter(controllerProto, 'desiredSize', function () {
        return desiredSize(stateOf(controllers, this, 'ReadableStreamDefaultController'));
    });
    method(controllerProto, 'enqueue', function enqueue(chunk) {
        var st = stateOf(controllers, this, 'ReadableStreamDefaultController');
        if (st.closeRequested || st.state !== 'readable') {
            throw new TypeErrorCtor("Failed to execute 'enqueue' on 'ReadableStreamDefaultController': Cannot enqueue a chunk into a readable stream that is closed or has been requested to be closed");
        }
        if (pendingReads(st)) apply(shift, st.reader.requests, []).resolve(result(chunk, false));
        else apply(push, st.queue, [chunk]);
        callPullIfNeeded(st);
    });
    method(controllerProto, 'close', function close() {
        var st = stateOf(controllers, this, 'ReadableStreamDefaultController');
        if (st.closeRequested || st.state !== 'readable') {
            throw new TypeErrorCtor("Failed to execute 'close' on 'ReadableStreamDefaultController': Unable to close a stream that is closed or has been requested to be closed");
        }
        st.closeRequested = true;
        if (!st.queue.length) closeStream(st);
    });
    method(controllerProto, 'error', function error(e) {
        errorStream(stateOf(controllers, this, 'ReadableStreamDefaultController'), e);
    });

    // ---- ReadableStreamDefaultReader --------------------------------------
    function ReadableStreamDefaultReader(stream) {
        if (!(this instanceof ReadableStreamDefaultReader)) {
            throw new TypeErrorCtor("Failed to construct 'ReadableStreamDefaultReader': Please use the 'new' operator.");
        }
        var st = stateOf(streams, stream, 'ReadableStream');
        if (st.reader) {
            throw new TypeErrorCtor("Failed to construct 'ReadableStreamDefaultReader': ReadableStreamDefaultReader constructor can only accept readable streams that are not yet locked to a reader");
        }
        var r = { st: st, closed: quiet(deferred()), requests: [] };
        if (st.state === 'closed') r.closed.resolve(undefined);
        else if (st.state === 'errored') r.closed.reject(st.storedError);
        st.reader = r;
        apply(weakSet, readers, [this, r]);
    }
    var readerProto = ReadableStreamDefaultReader.prototype;
    function readerOf(reader) { return stateOf(readers, reader, 'ReadableStreamDefaultReader'); }
    getter(readerProto, 'closed', function () { return readerOf(this).closed.promise; });
    method(readerProto, 'read', function read() {
        var r;
        try { r = readerOf(this); } catch (e) { return rejected(e); }
        if (!r.st) return rejected(new TypeErrorCtor('This readable stream reader has been released and cannot be used to read from its previous owner stream'));
        return readFrom(r.st);
    });
    method(readerProto, 'releaseLock', function releaseLock() {
        var r = readerOf(this);
        if (!r.st) return;
        var released = new TypeErrorCtor('Releasing reader');
        while (r.requests.length) apply(shift, r.requests, []).reject(released);
        // A settled `closed` is replaced by a rejected one (spec).
        if (r.st.state !== 'readable') r.closed = quiet(deferred());
        r.closed.reject(released);
        r.st.reader = null;
        r.st = null;
    });
    method(readerProto, 'cancel', function cancel(reason) {
        var r;
        try { r = readerOf(this); } catch (e) { return rejected(e); }
        if (!r.st) return rejected(new TypeErrorCtor('This readable stream reader has been released and cannot be used to cancel its previous owner stream'));
        return cancelStream(r.st, reason);
    });

    // ---- ReadableStream ---------------------------------------------------
    function ReadableStream(source, strategy) {
        if (!(this instanceof ReadableStream)) {
            throw new TypeErrorCtor("Failed to construct 'ReadableStream': Please use the 'new' operator, this DOM object constructor cannot be called as a function.");
        }
        if (source === undefined || source === null) source = {};
        if (source.type !== undefined) {
            throw new RangeErrorCtor("Failed to construct 'ReadableStream': byte streams are not supported");
        }
        var hwm = strategy && strategy.highWaterMark !== undefined ? NumberCtor(strategy.highWaterMark) : 1;
        if (hwm !== hwm || hwm < 0) {
            throw new RangeErrorCtor("Failed to construct 'ReadableStream': Cannot construct a ReadableStream with a negative or NaN highWaterMark");
        }
        var st = {
            state: 'readable', queue: [], reader: null, disturbed: false, storedError: undefined,
            closeRequested: false, started: false, pulling: false, pullAgain: false,
            highWaterMark: hwm > MAX_HIGH_WATER_MARK ? MAX_HIGH_WATER_MARK : hwm,
            source: source, pull: source.pull, cancel: source.cancel, controller: null, bodies: [],
        };
        var controller = objectCreate(controllerProto);
        st.controller = controller;
        apply(weakSet, controllers, [controller, st]);
        apply(weakSet, streams, [this, st]);
        var started = typeof source.start === 'function' ? apply(source.start, source, [controller]) : undefined;
        then(resolved(started), function () {
            st.started = true;
            callPullIfNeeded(st);
        }, function (e) { errorStream(st, e); });
    }
    var streamProto = ReadableStream.prototype;
    getter(streamProto, 'locked', function () { return !!stateOf(streams, this, 'ReadableStream').reader; });
    method(streamProto, 'getReader', function getReader(options) {
        stateOf(streams, this, 'ReadableStream');
        if (options && options.mode !== undefined) {
            throw new RangeErrorCtor("Failed to execute 'getReader' on 'ReadableStream': BYOB readers are not supported");
        }
        return new ReadableStreamDefaultReader(this);
    });
    method(streamProto, 'cancel', function cancel(reason) {
        var st;
        try { st = stateOf(streams, this, 'ReadableStream'); } catch (e) { return rejected(e); }
        if (st.reader) return rejected(new TypeErrorCtor("Failed to execute 'cancel' on 'ReadableStream': Cannot cancel a locked stream"));
        return cancelStream(st, reason);
    });

    function expose(name, value) {
        defineProperty(globalThis, name, { value: value, writable: true, configurable: true });
    }
    expose('ReadableStream', ReadableStream);
    expose('ReadableStreamDefaultReader', ReadableStreamDefaultReader);
    expose('ReadableStreamDefaultController', ReadableStreamDefaultController);

    // ---- Response.body ------------------------------------------------------
    if (!responseBody) return;
    // A response made from a page's own stream.
    var Uint8ArrayCtor = Uint8Array, setBytes = Uint8Array.prototype.set;
    var typed = Object.getPrototypeOf(Uint8Array.prototype);
    var typedName = Object.getOwnPropertyDescriptor(typed, Symbol.toStringTag).get;
    var typedLength = Object.getOwnPropertyDescriptor(typed, 'length').get;
    function lengthOf(bytes) { return apply(typedLength, bytes, []); }
    responseBody.isStream = function (body) {
        return body !== null && typeof body === 'object' && !!apply(weakGet, streams, [body]);
    };
    responseBody.adopt = function (stream, body) {
        var st = apply(weakGet, streams, [stream]);
        if (st.reader || st.disturbed) {
            throw new TypeErrorCtor("Failed to construct 'Response': Response body object should not be disturbed or locked");
        }
        apply(push, st.bodies, [body]);
        body.isLocked = function () { return !!st.reader; };
    };
    // All its text, given to `use`.
    responseBody.readAll = function (stream, use) {
        var st = apply(weakGet, streams, [stream]), chunks = [], size = 0, all = deferred();
        new ReadableStreamDefaultReader(stream);
        function came(r) {
            try { take(r); } catch (e) { all.reject(e); }
        }
        function take(r) {
            if (r.done) {
                var bytes = new Uint8ArrayCtor(size);
                for (var i = 0, at = 0; i < chunks.length; at += lengthOf(chunks[i++])) apply(setBytes, bytes, [chunks[i], at]);
                all.resolve(use(apply(decode, decoder, [bytes])));
                return;
            }
            // (What only inherits from it has no bytes.)
            if (apply(typedName, r.value, []) !== 'Uint8Array') {
                var wrong = new TypeErrorCtor('Received non-Uint8Array chunk');
                quiet({ promise: cancelStream(st, wrong) });
                all.reject(wrong);
                return;
            }
            apply(push, chunks, [r.value]);
            size += lengthOf(r.value);
            next();
        }
        function next() { then(readFrom(st), came, all.reject); }
        next();
        return all.promise;
    };
    var NULL_BODY_STATUS = [101, 204, 205, 304];
    var indexOf = Array.prototype.indexOf;
    getter(responseBody.proto, 'body', function () {
        var b = responseBody.of(this);
        if (apply(indexOf, NULL_BODY_STATUS, [b.status]) !== -1) return null;
        if (b.stream) return b.stream;
        var bytes = apply(encode, encoder, [b.text]);
        var stream = new ReadableStream({
            start: function (c) { c.enqueue(bytes); c.close(); },
        });
        var st = apply(weakGet, streams, [stream]);
        apply(push, st.bodies, [b]);
        b.isLocked = function () { return !!st.reader; };
        // Already read through `text()` / `json()`: the stream is locked
        // and disturbed, as in browsers.
        if (b.used) { st.disturbed = true; new ReadableStreamDefaultReader(stream); }
        b.stream = stream;
        return stream;
    });
})();
