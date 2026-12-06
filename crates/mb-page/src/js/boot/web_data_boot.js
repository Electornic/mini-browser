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
    void isFile; // FormData (2b)
})();
