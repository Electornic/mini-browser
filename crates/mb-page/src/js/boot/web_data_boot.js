(function () {
    // Web data objects (compat round 7 stage 2 — docs/compat-round7.md).
    // naver's body modules statically import a logger (`nlog2`) that
    // touches `FormData` / `Blob` / `navigator.sendBeacon` while it is
    // evaluated; without them the whole module graph failed and the page
    // body never ran.
    //
    // Every built-in is bound here, at bootstrap (pages replace them).
    var g = globalThis;
    var apply = Reflect.apply;
    var defineProperty = Object.defineProperty;
    var create = Object.create;
    var WeakMapCtor = WeakMap;
    var weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set, weakHas = WeakMap.prototype.has;
    var Uint8ArrayCtor = Uint8Array, ArrayBufferCtor = ArrayBuffer;
    var isView = ArrayBuffer.isView;
    var abSlice = ArrayBuffer.prototype.slice;
    var u8Set = Uint8Array.prototype.set;
    var u8Slice = Uint8Array.prototype.slice;
    var encoder = new TextEncoder(), encode = TextEncoder.prototype.encode;
    var decoder = new TextDecoder(), decode = TextDecoder.prototype.decode;
    var PromiseCtor = Promise, promiseResolve = Promise.resolve;
    var TypeErrorCtor = TypeError, StringCtor = String, NumberCtor = Number;
    var fromCharCode = String.fromCharCode;
    var mathTrunc = Math.trunc, mathMax = Math.max, mathMin = Math.min;
    var dateNow = Date.now, DateCtor = Date;
    var replace = String.prototype.replace, toLowerCase = String.prototype.toLowerCase;
    var charCodeAt = String.prototype.charCodeAt;
    var iteratorSym = Symbol.iterator, tagSym = Symbol.toStringTag;
    var push = Array.prototype.push;

    function newOnly(self, Ctor, name) {
        if (!(self instanceof Ctor)) {
            throw new TypeErrorCtor("Failed to construct '" + name + "': Please use the 'new' " +
                'operator, this DOM object constructor cannot be called as a function.');
        }
    }
    function tag(proto, name) {
        defineProperty(proto, tagSym, { value: name, configurable: true });
    }
    function getter(proto, name, get) {
        defineProperty(proto, name, { get: get, configurable: true, enumerable: true });
    }

    // ---- Blob / File ------------------------------------------------------
    // Bytes live in `blobs` (Blob → { bytes: Uint8Array, type }), never on
    // the object, so a page can't reach or swap them.
    var blobs = new WeakMapCtor();
    function blobState(b, what) {
        var s = apply(weakGet, blobs, [b]);
        if (!s) throw new TypeErrorCtor("Failed to execute '" + what + "' on 'Blob': Illegal invocation");
        return s;
    }
    function isBlob(x) {
        return x !== null && (typeof x === 'object' || typeof x === 'function') && apply(weakHas, blobs, [x]);
    }
    // A MIME type as Blob keeps it: lower-cased, or "" when it has a
    // character outside U+0020–U+007E (File API).
    function normalizeType(t) {
        var s = StringCtor(t);
        for (var i = 0; i < s.length; i++) {
            var c = apply(charCodeAt, s, [i]);
            if (c < 0x20 || c > 0x7E) return '';
        }
        return apply(toLowerCase, s, []);
    }
    function copyBytes(buffer, offset, length) {
        return new Uint8ArrayCtor(apply(abSlice, buffer, [offset, offset + length]));
    }
    function partBytes(part, native) {
        if (isBlob(part)) return apply(weakGet, blobs, [part]).bytes;
        if (part instanceof ArrayBufferCtor) return copyBytes(part, 0, part.byteLength);
        if (isView(part)) return copyBytes(part.buffer, part.byteOffset, part.byteLength);
        var s = StringCtor(part);
        // `endings: 'native'` — "\n" on this platform (macOS / Linux).
        if (native) s = apply(replace, s, [/\r\n|\r/g, '\n']);
        return apply(encode, encoder, [s]);
    }
    function concat(chunks) {
        var total = 0, i;
        for (i = 0; i < chunks.length; i++) total += chunks[i].length;
        var out = new Uint8ArrayCtor(total), at = 0;
        for (i = 0; i < chunks.length; i++) {
            apply(u8Set, out, [chunks[i], at]);
            at += chunks[i].length;
        }
        return out;
    }
    function initBlob(self, parts, options, ctorName) {
        var chunks = [];
        var type = '';
        var native = false;
        if (options !== undefined && options !== null) {
            if (typeof options !== 'object' && typeof options !== 'function') {
                throw new TypeErrorCtor("Failed to construct '" + ctorName + "': The provided value is not of type '" +
                    (ctorName === 'File' ? 'FilePropertyBag' : 'BlobPropertyBag') + "'.");
            }
            if (options.type !== undefined) type = normalizeType(options.type);
            if (options.endings !== undefined) {
                var e = StringCtor(options.endings);
                if (e !== 'transparent' && e !== 'native') {
                    throw new TypeErrorCtor("Failed to construct '" + ctorName + "': The provided value '" + e +
                        "' is not a valid enum value of type EndingType.");
                }
                native = e === 'native';
            }
        }
        if (parts !== undefined) {
            if (parts === null || (typeof parts !== 'object' && typeof parts !== 'function') ||
                typeof parts[iteratorSym] !== 'function') {
                throw new TypeErrorCtor("Failed to construct '" + ctorName +
                    "': The provided value cannot be converted to a sequence.");
            }
            var it = parts[iteratorSym]();
            for (var step = it.next(); !step.done; step = it.next()) {
                apply(push, chunks, [partBytes(step.value, native)]);
            }
        }
        apply(weakSet, blobs, [self, { bytes: concat(chunks), type: type }]);
    }
    function makeBlob(bytes, type) {
        var b = create(Blob.prototype);
        apply(weakSet, blobs, [b, { bytes: bytes, type: type }]);
        return b;
    }
    // `Blob.slice` / `ArrayBuffer.slice` index rules.
    function relative(value, size, fallback) {
        if (value === undefined) return fallback;
        var n = NumberCtor(value);
        n = n !== n ? 0 : mathTrunc(n);
        return n < 0 ? mathMax(size + n, 0) : mathMin(n, size);
    }

    function Blob(parts, options) {
        newOnly(this, Blob, 'Blob');
        initBlob(this, parts, options, 'Blob');
    }
    var blobProto = Blob.prototype;
    getter(blobProto, 'size', function () { return blobState(this, 'size').bytes.length; });
    getter(blobProto, 'type', function () { return blobState(this, 'type').type; });
    blobProto.slice = function (start, end, contentType) {
        var s = blobState(this, 'slice'), size = s.bytes.length;
        var from = relative(start, size, 0), to = relative(end, size, size);
        var span = mathMax(to - from, 0);
        var bytes = apply(u8Slice, s.bytes, [from, from + span]);
        return makeBlob(bytes, contentType === undefined ? '' : normalizeType(contentType));
    };
    blobProto.text = function () {
        var s = blobState(this, 'text');
        return apply(promiseResolve, PromiseCtor, [apply(decode, decoder, [s.bytes])]);
    };
    blobProto.arrayBuffer = function () {
        var s = blobState(this, 'arrayBuffer');
        return apply(promiseResolve, PromiseCtor, [copyBytes(s.bytes.buffer, s.bytes.byteOffset, s.bytes.length).buffer]);
    };
    blobProto.bytes = function () {
        var s = blobState(this, 'bytes');
        return apply(promiseResolve, PromiseCtor, [apply(u8Slice, s.bytes, [])]);
    };
    tag(blobProto, 'Blob');

    // File: a Blob with a name and a time (File API). Its own state rides
    // in `files`; the bytes are the Blob's.
    var files = new WeakMapCtor();
    function fileState(f, what) {
        var s = apply(weakGet, files, [f]);
        if (!s) throw new TypeErrorCtor("Failed to execute '" + what + "' on 'File': Illegal invocation");
        return s;
    }
    function isFile(x) {
        return x !== null && typeof x === 'object' && apply(weakHas, files, [x]);
    }
    function File(bits, name, options) {
        newOnly(this, File, 'File');
        if (arguments.length < 2) {
            throw new TypeErrorCtor("Failed to construct 'File': 2 arguments required, but only " +
                arguments.length + ' present.');
        }
        initBlob(this, bits, options, 'File');
        var modified;
        if (options !== undefined && options !== null && options.lastModified !== undefined) {
            modified = NumberCtor(options.lastModified);
            modified = modified !== modified ? 0 : mathTrunc(modified);
        } else {
            modified = apply(dateNow, DateCtor, []);
        }
        apply(weakSet, files, [this, { name: StringCtor(name), lastModified: modified }]);
    }
    File.prototype = create(blobProto, {
        constructor: { value: File, writable: true, configurable: true },
    });
    defineProperty(File, 'prototype', { writable: false });
    Object.setPrototypeOf(File, Blob);
    var fileProto = File.prototype;
    getter(fileProto, 'name', function () { return fileState(this, 'name').name; });
    getter(fileProto, 'lastModified', function () { return fileState(this, 'lastModified').lastModified; });
    getter(fileProto, 'webkitRelativePath', function () { fileState(this, 'webkitRelativePath'); return ''; });
    tag(fileProto, 'File');

    g.Blob = Blob;
    g.File = File;

    // ---- FormData ---------------------------------------------------------
    // An entry list of [name, value]; a value is a string or a File (XHR
    // spec). `new FormData(form, submitter)` starts from the form data set
    // a submission of `form` by `submitter` would send — the same Rust
    // walk as the submission path (`state::collect_form_data`, round 7
    // 1a). The `formdata` event is not fired.
    var formDataSet = g.__mb_form_data_set;
    delete g.__mb_form_data_set;
    var lists = new WeakMapCtor();
    function listOf(fd, what) {
        var l = apply(weakGet, lists, [fd]);
        if (!l) throw new TypeErrorCtor("Failed to execute '" + what + "' on 'FormData': Illegal invocation");
        return l;
    }
    function isFormData(x) {
        return x !== null && typeof x === 'object' && apply(weakHas, lists, [x]);
    }
    function domError(name, message) {
        var err = new Error(name + ': ' + message);
        err.name = name;
        return err;
    }
    function nodeIdOf(x) {
        return x !== null && typeof x === 'object' && typeof x._nodeId === 'number' ? x._nodeId : -1;
    }
    function needArgs(n, what, args) {
        if (args.length < n) {
            throw new TypeErrorCtor("Failed to execute '" + what + "' on 'FormData': " + n +
                ' arguments required, but only ' + args.length + ' present.');
        }
    }
    // "Create an entry": a Blob that isn't a File (or with a filename
    // given) becomes a File named "blob" / the filename.
    function entryValue(value, filename, hasFilename, what) {
        if (isBlob(value)) {
            if (isFile(value) && !hasFilename) return value;
            var name = hasFilename ? StringCtor(filename) : (isFile(value) ? value.name : 'blob');
            var options = { type: value.type };
            if (isFile(value)) options.lastModified = value.lastModified;
            return new File([value], name, options);
        }
        if (hasFilename) {
            throw new TypeErrorCtor("Failed to execute '" + what +
                "' on 'FormData': parameter 2 is not of type 'Blob'.");
        }
        return StringCtor(value);
    }

    function FormData(form, submitter) {
        newOnly(this, FormData, 'FormData');
        var list = [];
        if (form !== undefined) {
            var formId = nodeIdOf(form);
            var by = -1;
            if (submitter !== undefined && submitter !== null) {
                by = nodeIdOf(submitter);
                if (by < 0) {
                    throw new TypeErrorCtor("Failed to construct 'FormData': The specified element is not a submit button.");
                }
            }
            var r = formId < 0 ? [1, []] : formDataSet(formId, by);
            if (r[0] === 1) {
                throw new TypeErrorCtor("Failed to construct 'FormData': parameter 1 is not of type 'HTMLFormElement'.");
            }
            if (r[0] === 2) {
                throw new TypeErrorCtor("Failed to construct 'FormData': The specified element is not a submit button.");
            }
            if (r[0] === 3) {
                throw domError('NotFoundError', "Failed to construct 'FormData': The specified element " +
                    'is not owned by this form element.');
            }
            var flat = r[1];
            for (var i = 0; i + 1 < flat.length; i += 2) apply(push, list, [[flat[i], flat[i + 1]]]);
        }
        apply(weakSet, lists, [this, list]);
    }
    var fdProto = FormData.prototype;
    fdProto.append = function (name, value, filename) {
        var l = listOf(this, 'append');
        needArgs(2, 'append', arguments);
        apply(push, l, [[StringCtor(name), entryValue(value, filename, arguments.length > 2, 'append')]]);
    };
    fdProto.set = function (name, value, filename) {
        var l = listOf(this, 'set');
        needArgs(2, 'set', arguments);
        var n = StringCtor(name);
        var entry = [n, entryValue(value, filename, arguments.length > 2, 'set')];
        var at = -1;
        for (var i = 0; i < l.length; i++) {
            if (l[i][0] !== n) continue;
            if (at < 0) { at = i; l[i] = entry; } else { l.splice(i, 1); i--; }
        }
        if (at < 0) apply(push, l, [entry]);
    };
    fdProto['delete'] = function (name) {
        var l = listOf(this, 'delete');
        needArgs(1, 'delete', arguments);
        var n = StringCtor(name);
        for (var i = l.length - 1; i >= 0; i--) if (l[i][0] === n) l.splice(i, 1);
    };
    fdProto.get = function (name) {
        var l = listOf(this, 'get');
        needArgs(1, 'get', arguments);
        var n = StringCtor(name);
        for (var i = 0; i < l.length; i++) if (l[i][0] === n) return l[i][1];
        return null;
    };
    fdProto.getAll = function (name) {
        var l = listOf(this, 'getAll');
        needArgs(1, 'getAll', arguments);
        var n = StringCtor(name), out = [];
        for (var i = 0; i < l.length; i++) if (l[i][0] === n) apply(push, out, [l[i][1]]);
        return out;
    };
    fdProto.has = function (name) {
        var l = listOf(this, 'has');
        needArgs(1, 'has', arguments);
        var n = StringCtor(name);
        for (var i = 0; i < l.length; i++) if (l[i][0] === n) return true;
        return false;
    };
    // Iterators walk the live list by index (WebIDL pair iterators).
    function iterate(fd, what, pick) {
        var l = listOf(fd, what), i = 0;
        var it = create(iteratorProto);
        it.next = function () {
            if (i >= l.length) return { value: undefined, done: true };
            var e = l[i++];
            return { value: pick(e), done: false };
        };
        return it;
    }
    var iteratorProto = {};
    iteratorProto[iteratorSym] = function () { return this; };
    defineProperty(iteratorProto, tagSym, { value: 'FormData Iterator', configurable: true });
    fdProto.entries = function () { return iterate(this, 'entries', function (e) { return [e[0], e[1]]; }); };
    fdProto.keys = function () { return iterate(this, 'keys', function (e) { return e[0]; }); };
    fdProto.values = function () { return iterate(this, 'values', function (e) { return e[1]; }); };
    fdProto.forEach = function (callback, thisArg) {
        var l = listOf(this, 'forEach');
        if (typeof callback !== 'function') {
            throw new TypeErrorCtor("Failed to execute 'forEach' on 'FormData': The callback provided as parameter 1 is not a function.");
        }
        for (var i = 0; i < l.length; i++) apply(callback, thisArg, [l[i][1], l[i][0], this]);
    };
    fdProto[iteratorSym] = fdProto.entries;
    tag(fdProto, 'FormData');
    g.FormData = FormData;

    // ---- Request bodies (2c) ---------------------------------------------
    // Fetch "extract a body" for what fetch / XHR / sendBeacon are given:
    // [payload, binary, content type | null]. A binary payload is a byte
    // string (one char per byte) the Rust hooks turn back into bytes.
    var bodySlot = g.__mb_body_slot;
    delete g.__mb_body_slot;
    var URLSearchParamsCtor = g.URLSearchParams;
    var uspToString = URLSearchParamsCtor.prototype.toString;
    var CHUNK = 8192;
    function byteString(bytes) {
        var out = '';
        for (var i = 0; i < bytes.length; i += CHUNK) {
            out += apply(fromCharCode, null, apply(u8Slice, bytes, [i, i + CHUNK]));
        }
        return out;
    }
    // multipart/form-data (HTML "multipart/form-data encoding algorithm").
    // The boundary is a counter, not random: requests stay deterministic
    // (AGENTS.md) and so does the replay cache's key (it hashes the body).
    var boundaryCount = 0;
    function escapeName(n) {
        return apply(replace, apply(replace, StringCtor(n), [/\r\n|\r|\n/g, '\r\n']),
            [/[\n\r"]/g, function (c) { return c === '\n' ? '%0A' : c === '\r' ? '%0D' : '%22'; }]);
    }
    function multipart(list) {
        boundaryCount++;
        var boundary = '----MiniBrowserFormBoundary' + StringCtor(1000000 + boundaryCount);
        var chunks = [];
        function text(s) { apply(push, chunks, [apply(encode, encoder, [s])]); }
        for (var i = 0; i < list.length; i++) {
            var name = list[i][0], value = list[i][1];
            text('--' + boundary + '\r\nContent-Disposition: form-data; name="' + escapeName(name) + '"');
            if (isFile(value)) {
                var type = value.type || 'application/octet-stream';
                text('; filename="' + escapeName(value.name) + '"\r\nContent-Type: ' + type + '\r\n\r\n');
                apply(push, chunks, [apply(weakGet, blobs, [value]).bytes]);
                text('\r\n');
            } else {
                text('\r\n\r\n' + apply(replace, value, [/\r\n|\r|\n/g, '\r\n']) + '\r\n');
            }
        }
        text('--' + boundary + '--\r\n');
        return [byteString(concat(chunks)), true, 'multipart/form-data; boundary=' + boundary];
    }
    function extract(body) {
        if (typeof body === 'string') return [body, false, 'text/plain;charset=UTF-8'];
        if (isBlob(body)) {
            var s = apply(weakGet, blobs, [body]);
            return [byteString(s.bytes), true, s.type === '' ? null : s.type];
        }
        if (isFormData(body)) return multipart(apply(weakGet, lists, [body]));
        if (body instanceof URLSearchParamsCtor) {
            return [apply(uspToString, body, []), false, 'application/x-www-form-urlencoded;charset=UTF-8'];
        }
        if (body instanceof ArrayBufferCtor) return [byteString(new Uint8ArrayCtor(body)), true, null];
        if (isView(body)) {
            return [byteString(new Uint8ArrayCtor(body.buffer, body.byteOffset, body.byteLength)), true, null];
        }
        return [StringCtor(body), false, 'text/plain;charset=UTF-8'];
    }
    // ---- navigator.sendBeacon (2d) ---------------------------------------
    // Beacon spec: the URL and the body are read at the call (TypeError
    // for a bad URL or a non-HTTP(S) scheme, false over 64 KiB); the POST
    // itself is queued (a 0 ms engine timer) and leaves through `fetch` —
    // the same network path, cache and (no) policy as a page's own fetch.
    // The agent policy gate judges navigations only (`state/policy.rs`),
    // so a beacon is never "refused"; offline (`MB_NET_CACHE_OFFLINE`) the
    // POST misses the cache and the rejection is dropped here. Returns
    // true once queued. A beacon queued as the page goes away is lost
    // with the page's timers (Chrome would still send it).
    var prepared = new WeakMapCtor();
    var fetchFn = g.fetch, setTimeoutFn = g.setTimeout, URLCtor = g.URL, loc = g.location;
    var promiseThen = Promise.prototype.then;
    var BEACON_LIMIT = 65536;
    function noop() {}
    function beaconError(message) {
        return new TypeErrorCtor("Failed to execute 'sendBeacon' on 'Navigator': " + message);
    }
    function sendBeacon(url, data) {
        if (arguments.length < 1) throw beaconError('1 argument required, but only 0 present.');
        var target;
        try { target = new URLCtor(StringCtor(url), loc.href); } catch (e) { throw beaconError('Invalid URL'); }
        if (target.protocol !== 'http:' && target.protocol !== 'https:') {
            throw beaconError('Beacons are only supported over HTTP(S).');
        }
        var init = { method: 'POST', keepalive: true };
        if (data !== undefined && data !== null) {
            var body = extract(data);
            var size = body[1] ? body[0].length : apply(encode, encoder, [body[0]]).length;
            if (size > BEACON_LIMIT) return false;
            var token = {};
            apply(weakSet, prepared, [token, body]);
            init.body = token;
        }
        var href = target.href;
        apply(setTimeoutFn, g, [function () {
            apply(promiseThen, apply(fetchFn, g, [href, init]), [noop, noop]);
        }, 0]);
        return true;
    }
    defineProperty(g.navigator, 'sendBeacon', {
        value: sendBeacon, writable: true, configurable: true, enumerable: true,
    });

    // What came, for XMLHttpRequest's `responseType`: the bytes of a text, or
    // those of a byte string.
    bodySlot.blob = function (bytes, type) { return makeBlob(bytes, normalizeType(type)); };
    var bytesOf = g.__mb_bytes_of;
    delete g.__mb_bytes_of;
    bodySlot.bytes = function (text, byteText) {
        return byteText === null ? bytesOf(text, false) : bytesOf(byteText, true);
    };

    // ---- FileReader -------------------------------------------------------
    // How code older than `blob.text()` reads a Blob. Where there is an XHR
    // with a `responseType` but no FileReader, whatwg-fetch takes every
    // answer as an ArrayBuffer and makes a character of each of its bytes.
    var fileReaders = new WeakMapCtor();  // reader → { state, result, error, run }
    var targetProto = g.EventTarget.prototype, EventCtor = g.Event;
    var listen = targetProto.addEventListener, dispatch = targetProto.dispatchEvent;
    var TextDecoderCtor = TextDecoder, toBase64 = g.btoa;
    var READER_EVENTS = ['loadstart', 'progress', 'load', 'abort', 'error', 'loadend'];
    function readerOf(r, what) {
        var st = apply(weakGet, fileReaders, [r]);
        if (!st) throw new TypeErrorCtor("Failed to execute '" + what + "' on 'FileReader': Illegal invocation");
        return st;
    }
    function callHandler(event) {
        var handler = this['on' + event.type];
        if (typeof handler === 'function') apply(handler, this, [event]);
    }
    function FileReader() {
        newOnly(this, FileReader, 'FileReader');
        apply(weakSet, fileReaders, [this, { state: 0, result: null, error: null, run: 0 }]);
        for (var i = 0; i < READER_EVENTS.length; i++) {
            this['on' + READER_EVENTS[i]] = null;
            apply(listen, this, [READER_EVENTS[i], callHandler]);
        }
    }
    FileReader.prototype = create(targetProto);
    defineProperty(FileReader.prototype, 'constructor', { value: FileReader, writable: true, configurable: true });
    var readerProto = FileReader.prototype;
    function tell(reader, type, size) {
        var event = new EventCtor(type);
        event.lengthComputable = true;
        event.loaded = event.total = size;
        apply(dispatch, reader, [event]);
    }
    function reads(name, make) {
        readerProto[name] = function (blob, more) {
            var reader = this, st = readerOf(this, name);
            if (!isBlob(blob)) {
                throw new TypeErrorCtor("Failed to execute '" + name + "' on 'FileReader': parameter 1 is not of type 'Blob'.");
            }
            if (st.state === 1) throw domError('InvalidStateError', 'The object is already busy reading Blobs.');
            var from = blobState(blob, name), run = ++st.run;
            st.state = 1;
            st.result = st.error = null;
            apply(setTimeoutFn, g, [function () {
                if (st.run !== run) return;
                tell(reader, 'loadstart', 0);
                if (st.run !== run) return;
                var size = from.bytes.length;
                st.result = make(from, more);
                if (size) tell(reader, 'progress', size);
                if (st.run !== run) return;
                st.state = 2;
                tell(reader, 'load', size);
                if (st.state === 2) tell(reader, 'loadend', size);
            }, 0]);
        };
    }
    reads('readAsArrayBuffer', function (from) { return apply(u8Slice, from.bytes, []).buffer; });
    reads('readAsBinaryString', function (from) { return byteString(from.bytes); });
    reads('readAsText', function (from, encoding) {
        var as = decoder;
        try { if (encoding !== undefined) as = new TextDecoderCtor(StringCtor(encoding)); } catch (e) {}
        return apply(decode, as, [from.bytes]);
    });
    reads('readAsDataURL', function (from) {
        return 'data:' + (from.type || 'application/octet-stream') + ';base64,' +
            apply(toBase64, g, [byteString(from.bytes)]);
    });
    readerProto.abort = function () {
        var st = readerOf(this, 'abort');
        st.result = null;
        if (st.state !== 1) return;
        st.state = 2;
        st.run++;
        st.error = domError('AbortError', 'An ongoing operation was aborted.');
        tell(this, 'abort', 0);
        if (st.state === 2) tell(this, 'loadend', 0);
    };
    getter(readerProto, 'readyState', function () { return readerOf(this, 'readyState').state; });
    getter(readerProto, 'result', function () { return readerOf(this, 'result').result; });
    getter(readerProto, 'error', function () { return readerOf(this, 'error').error; });
    [['EMPTY', 0], ['LOADING', 1], ['DONE', 2]].forEach(function (one) {
        defineProperty(FileReader, one[0], { value: one[1], enumerable: true });
        defineProperty(readerProto, one[0], { value: one[1], enumerable: true });
    });
    tag(readerProto, 'FileReader');
    g.FileReader = FileReader;

    bodySlot.extract = function (body) {
        if (body !== null && typeof body === 'object' && apply(weakHas, prepared, [body])) {
            return apply(weakGet, prepared, [body]);
        }
        return extract(body);
    };
})();
