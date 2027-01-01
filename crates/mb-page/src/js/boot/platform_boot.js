
(function () {
    var apply = Reflect.apply;
    var defineProperty = Object.defineProperty;
    var create = Object.create;
    var getPrototypeOf = Object.getPrototypeOf;
    var ownKeys = Object.keys;
    var isArray = Array.isArray;
    var push = Array.prototype.push;
    var indexOf = Array.prototype.indexOf;
    var splice = Array.prototype.splice;
    var sortFn = Array.prototype.sort;
    var MapCtor = Map, SetCtor = Set, DateCtor = Date, RegExpCtor = RegExp;
    var mapGet = Map.prototype.get, mapSet = Map.prototype.set, mapHas = Map.prototype.has;
    var mapForEach = Map.prototype.forEach, setAdd = Set.prototype.add, setForEach = Set.prototype.forEach;
    var dateGetTime = Date.prototype.getTime;
    var ArrayBufferCtor = ArrayBuffer, abSlice = ArrayBuffer.prototype.slice;
    var DataViewCtor = DataView;
    var Uint8ArrayCtor = Uint8Array;
    var typedArrayProto = getPrototypeOf(Uint8Array.prototype);
    var isView = ArrayBuffer.isView;
    var fromCharCode = String.fromCharCode;
    var StringCtor = String;
    var ErrorCtor = Error, TypeErrorCtor = TypeError, RangeErrorCtor = RangeError;
    var errorCtors = {
        Error: Error, EvalError: EvalError, RangeError: RangeError,
        ReferenceError: ReferenceError, SyntaxError: SyntaxError,
        TypeError: TypeError, URIError: URIError,
    };
    var setTimeoutFn = globalThis.setTimeout;
    var EventCtor = globalThis.Event;
    var ETProto = globalThis.EventTarget.prototype;
    var addListener = ETProto.addEventListener;
    var removeListenerFn = ETProto.removeEventListener;
    var dispatch = ETProto.dispatchEvent;
    var reportError = globalThis.__mb_report_error;
    // Round 6 P2: observers run under the script that made them.
    var survey = globalThis.__mb_survey, stops = globalThis.__mb_stops;
    var boxMetrics = globalThis.__mb_elem_box_metrics;
    var contentBox = globalThis.__mb_elem_content_box;
    var matchMediaHook = globalThis.__mb_match_media;
    var viewportHook = globalThis.__mb_viewport;
    var layoutScroll = globalThis.__mb_layout_scroll;
    var clockNow = globalThis.Date.now;
    var URLCtor = globalThis.URL;
    delete globalThis.__mb_match_media;
    delete globalThis.__mb_viewport;
    delete globalThis.__mb_layout_scroll;

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }
    function hide(obj, name, value) {
        defineProperty(obj, name, { value: value, writable: true, configurable: true, enumerable: false });
    }
    function eventCtor(name, fields) {
        if (typeof globalThis[name] === 'function') return globalThis[name];
        var ctor = function (type, init) {
            apply(EventCtor, this, [type, init]);
            for (var i = 0; i < fields.length; i++) {
                var f = fields[i][0];
                this[f] = (init && init[f] !== undefined) ? init[f] : fields[i][1];
            }
        };
        ctor.prototype = create(EventCtor.prototype);
        ctor.prototype.constructor = ctor;
        try { defineProperty(ctor, 'name', { value: name, configurable: true }); } catch (e) {}
        globalThis[name] = ctor;
        return ctor;
    }
    // An `on<type>` property backed by the listener registry.
    function onProperty(proto, type) {
        defineProperty(proto, 'on' + type, {
            get: function () { return this['__on' + type] || null; },
            set: function (fn) {
                var old = this['__on' + type];
                if (old) apply(removeListenerFn, this, [type, old]);
                hide(this, '__on' + type, typeof fn === 'function' ? fn : null);
                if (typeof fn === 'function') apply(addListener, this, [type, fn]);
            },
            configurable: true, enumerable: true,
        });
    }

    // ---- matchMedia -----------------------------------------------------
    // The cascade's evaluator (`css::media::evaluate`) on the same page
    // area. `change` fires only when a frame finds the result flipped
    // (`__mb_media_flush`, run by the host when the viewport moves), and
    // only lists with a listener are watched.
    var MQLEvent = eventCtor('MediaQueryListEvent', [['matches', false], ['media', '']]);
    function MediaQueryList() { throw new TypeErrorCtor('Illegal constructor'); }
    MediaQueryList.prototype = create(ETProto);
    MediaQueryList.prototype.constructor = MediaQueryList;
    var mqlProto = MediaQueryList.prototype;
    var watched = [];
    function watch(mql) {
        if (apply(indexOf, watched, [mql]) === -1) apply(push, watched, [mql]);
    }
    defineProperty(mqlProto, 'matches', {
        get: function () { return matchMediaHook(this.__query)[0]; },
        configurable: true, enumerable: true,
    });
    defineProperty(mqlProto, 'media', {
        get: function () { return this.__media; }, configurable: true, enumerable: true,
    });
    mqlProto.addEventListener = function (type, fn, options) {
        if (StringCtor(type) === 'change') watch(this);
        apply(addListener, this, [type, fn, options]);
    };
    mqlProto.addListener = function (fn) { this.addEventListener('change', fn); };
    mqlProto.removeListener = function (fn) { apply(removeListenerFn, this, ['change', fn]); };
    onProperty(mqlProto, 'change');
    var onchangeDesc = Object.getOwnPropertyDescriptor(mqlProto, 'onchange');
    defineProperty(mqlProto, 'onchange', {
        get: onchangeDesc.get,
        set: function (fn) { watch(this); apply(onchangeDesc.set, this, [fn]); },
        configurable: true, enumerable: true,
    });
    globalThis.MediaQueryList = MediaQueryList;
    globalThis.matchMedia = function (query) {
        if (arguments.length < 1) throw new TypeErrorCtor("matchMedia: 1 argument required");
        var q = StringCtor(query);
        var result = matchMediaHook(q);
        var mql = create(mqlProto);
        hide(mql, '__query', q);
        hide(mql, '__media', result[1]);
        hide(mql, '__last', result[0]);
        return mql;
    };
    globalThis.__mb_media_flush = function () {
        var snapshot = watched.slice();
        for (var i = 0; i < snapshot.length; i++) {
            var mql = snapshot[i], now = matchMediaHook(mql.__query)[0];
            if (now === mql.__last) continue;
            mql.__last = now;
            try { apply(dispatch, mql, [new MQLEvent('change', { matches: now, media: mql.__media })]); }
            catch (err) { reportError('change listener', err); }
        }
    };

    // ---- screen ------------------------------------------------------------
    // A screen the size of the page area (no window chrome or taskbar to
    // subtract): deterministic, and what `@media (device-width)` would say.
    var orientation = create(ETProto);
    defineProperty(orientation, 'type', {
        get: function () { var v = viewportHook(); return v[0] >= v[1] ? 'landscape-primary' : 'portrait-primary'; },
        enumerable: true,
    });
    defineProperty(orientation, 'angle', { value: 0, enumerable: true });
    var screen = {};
    var dims = { width: 0, height: 1, availWidth: 0, availHeight: 1 };
    for (var dk in dims) {
        (function (index) {
            defineProperty(screen, dk, { get: function () { return viewportHook()[index]; }, enumerable: true });
        })(dims[dk]);
    }
    defineProperty(screen, 'availLeft', { value: 0, enumerable: true });
    defineProperty(screen, 'availTop', { value: 0, enumerable: true });
    defineProperty(screen, 'colorDepth', { value: 24, enumerable: true });
    defineProperty(screen, 'pixelDepth', { value: 24, enumerable: true });
    defineProperty(screen, 'orientation', { value: orientation, enumerable: true });
    globalThis.screen = screen;
    // Window sizes (compat round 6 1c, D7): the page area, like `screen` —
    // no browser chrome to add for the outer size.
    var windowDims = { innerWidth: 0, innerHeight: 1, outerWidth: 0, outerHeight: 1 };
    for (var wk in windowDims) {
        (function (name, index) {
            // A page may assign over them (a `var innerWidth` polyfill):
            // the value then sticks, as for a replaceable attribute.
            defineProperty(globalThis, name, {
                get: function () { return viewportHook()[index]; },
                set: function (v) {
                    defineProperty(globalThis, name, { value: v, writable: true, configurable: true, enumerable: true });
                },
                configurable: true, enumerable: true,
            });
        })(wk, windowDims[wk]);
    }

    // ---- TextEncoder / TextDecoder (UTF-8) -------------------------------
    function TextEncoder() {}
    defineProperty(TextEncoder.prototype, 'encoding', { value: 'utf-8', enumerable: true });
    function utf8Bytes(str, out) {
        for (var i = 0; i < str.length; i++) {
            var c = str.charCodeAt(i);
            if (c >= 0xD800 && c <= 0xDBFF && i + 1 < str.length) {
                var d = str.charCodeAt(i + 1);
                if (d >= 0xDC00 && d <= 0xDFFF) { c = 0x10000 + ((c - 0xD800) << 10) + (d - 0xDC00); i++; }
                else c = 0xFFFD;
            } else if (c >= 0xD800 && c <= 0xDFFF) {
                c = 0xFFFD;
            }
            if (c < 0x80) apply(push, out, [c]);
            else if (c < 0x800) apply(push, out, [0xC0 | (c >> 6), 0x80 | (c & 63)]);
            else if (c < 0x10000) apply(push, out, [0xE0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63)]);
            else apply(push, out, [0xF0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63)]);
        }
        return out;
    }
    TextEncoder.prototype.encode = function (input) {
        return new Uint8ArrayCtor(utf8Bytes(input === undefined ? '' : StringCtor(input), []));
    };
    TextEncoder.prototype.encodeInto = function (input, dest) {
        var str = StringCtor(input), read = 0, written = 0;
        for (var i = 0; i < str.length; i++) {
            var unit = str.charCodeAt(i), pairLen = (unit >= 0xD800 && unit <= 0xDBFF && i + 1 < str.length) ? 2 : 1;
            var bytes = utf8Bytes(str.substr(i, pairLen), []);
            if (written + bytes.length > dest.length) break;
            for (var b = 0; b < bytes.length; b++) dest[written++] = bytes[b];
            read += pairLen;
            i += pairLen - 1;
        }
        return { read: read, written: written };
    };

    var UTF8_LABELS = ['unicode-1-1-utf-8', 'unicode11utf8', 'unicode20utf8', 'utf-8', 'utf8', 'x-unicode20utf8'];
    function TextDecoder(label, options) {
        var l = label === undefined ? 'utf-8' : StringCtor(label).trim().toLowerCase();
        if (apply(indexOf, UTF8_LABELS, [l]) === -1) {
            throw new RangeErrorCtor("Failed to construct 'TextDecoder': The encoding label provided ('" + label + "') is invalid.");
        }
        hide(this, '__fatal', !!(options && options.fatal));
        hide(this, '__ignoreBOM', !!(options && options.ignoreBOM));
    }
    defineProperty(TextDecoder.prototype, 'encoding', { value: 'utf-8', enumerable: true });
    defineProperty(TextDecoder.prototype, 'fatal', { get: function () { return this.__fatal; }, enumerable: true });
    defineProperty(TextDecoder.prototype, 'ignoreBOM', { get: function () { return this.__ignoreBOM; }, enumerable: true });
    function bytesOf(input) {
        if (input === undefined || input === null) return new Uint8ArrayCtor(0);
        if (input instanceof ArrayBufferCtor) return new Uint8ArrayCtor(input);
        if (isView(input)) return new Uint8ArrayCtor(input.buffer, input.byteOffset, input.byteLength);
        throw new TypeErrorCtor("TextDecoder.decode: parameter 1 is not of type 'BufferSource'");
    }
    // WHATWG UTF-8 decoder: each maximal bad subsequence → U+FFFD.
    TextDecoder.prototype.decode = function (input) {
        var bytes = bytesOf(input), out = '', i = 0, fatal = this.__fatal;
        if (!this.__ignoreBOM && bytes.length >= 3 && bytes[0] === 0xEF && bytes[1] === 0xBB && bytes[2] === 0xBF) i = 3;
        function bad() {
            if (fatal) throw new TypeErrorCtor('TextDecoder.decode: the encoded data was not valid');
            out += '�';
        }
        while (i < bytes.length) {
            var b = bytes[i];
            if (b < 0x80) { out += fromCharCode(b); i++; continue; }
            var need, cp, lower = 0x80, upper = 0xBF;
            if (b >= 0xC2 && b <= 0xDF) { need = 1; cp = b & 0x1F; }
            else if (b >= 0xE0 && b <= 0xEF) { need = 2; cp = b & 0x0F; if (b === 0xE0) lower = 0xA0; if (b === 0xED) upper = 0x9F; }
            else if (b >= 0xF0 && b <= 0xF4) { need = 3; cp = b & 0x07; if (b === 0xF0) lower = 0x90; if (b === 0xF4) upper = 0x8F; }
            else { bad(); i++; continue; }
            var j = i + 1, ok = true;
            for (var k = 0; k < need; k++, j++) {
                var nb = bytes[j];
                if (j >= bytes.length || nb < lower || nb > upper) { ok = false; break; }
                cp = (cp << 6) | (nb & 0x3F);
                lower = 0x80; upper = 0xBF;
            }
            if (!ok) { bad(); i = j; continue; }
            if (cp >= 0x10000) {
                cp -= 0x10000;
                out += fromCharCode(0xD800 + (cp >> 10), 0xDC00 + (cp & 0x3FF));
            } else {
                out += fromCharCode(cp);
            }
            i = j;
        }
        return out;
    };
    if (typeof globalThis.TextEncoder !== 'function') globalThis.TextEncoder = TextEncoder;
    if (typeof globalThis.TextDecoder !== 'function') globalThis.TextDecoder = TextDecoder;

    // ---- structuredClone ---------------------------------------------------
    // HTML StructuredSerialize/Deserialize in one pass: primitives, the
    // wrapper objects, Date, RegExp, Map, Set, Error, ArrayBuffer, typed
    // arrays, DataView, arrays and plain objects (own enumerable string
    // keys — prototypes are dropped), cycles kept. Functions, symbols and
    // DOM nodes throw DataCloneError.
    function cloneError(what) {
        return domError('DataCloneError', what + ' could not be cloned.');
    }
    function cloneValue(value, memory) {
        var t = typeof value;
        if (value === null || t === 'undefined' || t === 'boolean' || t === 'number' ||
            t === 'string' || t === 'bigint') {
            return value;
        }
        if (t === 'symbol') throw cloneError('Symbol()');
        if (t === 'function') throw cloneError(StringCtor(value).slice(0, 40));
        if (apply(mapHas, memory, [value])) return apply(mapGet, memory, [value]);
        if (typeof value._nodeId === 'number' || value === globalThis) {
            throw cloneError('A DOM node');
        }
        var out;
        if (value instanceof DateCtor) {
            out = new DateCtor(apply(dateGetTime, value, []));
        } else if (value instanceof RegExpCtor) {
            out = new RegExpCtor(value.source, value.flags);
        } else if (value instanceof ArrayBufferCtor) {
            out = apply(abSlice, value, [0]);
        } else if (value instanceof DataViewCtor) {
            out = new DataViewCtor(cloneValue(value.buffer, memory), value.byteOffset, value.byteLength);
        } else if (isView(value) && value instanceof typedArrayProto.constructor) {
            var Typed = value.constructor;
            out = new Typed(cloneValue(value.buffer, memory), value.byteOffset, value.length);
        } else if (value instanceof MapCtor) {
            out = new MapCtor();
            apply(mapSet, memory, [value, out]);
            apply(mapForEach, value, [function (v, k) { apply(mapSet, out, [cloneValue(k, memory), cloneValue(v, memory)]); }]);
            return out;
        } else if (value instanceof SetCtor) {
            out = new SetCtor();
            apply(mapSet, memory, [value, out]);
            apply(setForEach, value, [function (v) { apply(setAdd, out, [cloneValue(v, memory)]); }]);
            return out;
        } else if (value instanceof ErrorCtor) {
            var name = errorCtors[value.name] ? value.name : 'Error';
            out = new errorCtors[name](StringCtor(value.message));
            if (typeof value.stack === 'string') hide(out, 'stack', value.stack);
        } else if (value instanceof Boolean || value instanceof Number || value instanceof String) {
            out = Object(value.valueOf());
        } else if (isArray(value)) {
            out = new Array(value.length);
            apply(mapSet, memory, [value, out]);
            var akeys = ownKeys(value);
            for (var a = 0; a < akeys.length; a++) out[akeys[a]] = cloneValue(value[akeys[a]], memory);
            return out;
        } else if (value instanceof Promise || value instanceof WeakMap || value instanceof WeakSet) {
            throw cloneError('#<' + (value.constructor && value.constructor.name) + '>');
        } else {
            out = {};
            apply(mapSet, memory, [value, out]);
            var okeys = ownKeys(value);
            for (var o = 0; o < okeys.length; o++) out[okeys[o]] = cloneValue(value[okeys[o]], memory);
            return out;
        }
        apply(mapSet, memory, [value, out]);
        return out;
    }
    globalThis.structuredClone = function (value) {
        if (arguments.length < 1) throw new TypeErrorCtor('structuredClone: 1 argument required');
        var memory = new MapCtor(), moved = arguments[1] && arguments[1].transfer;
        // (A port that goes along is the one it was: there is only this
        // runtime.)
        for (var i = 0; moved && i < moved.length; i++) {
            if (moved[i] instanceof MessagePort) apply(mapSet, memory, [moved[i], moved[i]]);
        }
        return cloneValue(value, memory);
    };

    // ---- IntersectionObserver (minimal) -----------------------------------
    // Root = the viewport, rootMargin 0. After each frame's layout the host
    // calls `__mb_io_update(scroll)`: a target's rect (from the layout map,
    // moved by any scroll since that layout) against the page area; the
    // callback gets an entry per target whose threshold index or
    // isIntersecting changed (the first check always reports).
    var observers = [];
    function IntersectionObserverEntry(init) { for (var k in init) this[k] = init[k]; }
    function IntersectionObserver(callback, options) {
        if (typeof callback !== 'function') {
            throw new TypeErrorCtor("Failed to construct 'IntersectionObserver': parameter 1 is not a function");
        }
        var th = options && options.threshold !== undefined ? options.threshold : [0];
        if (!isArray(th)) th = [th];
        var list = [];
        for (var i = 0; i < th.length; i++) {
            var n = +th[i];
            if (!(n >= 0 && n <= 1)) throw new RangeErrorCtor('IntersectionObserver: threshold must be in [0, 1]');
            apply(push, list, [n]);
        }
        apply(sortFn, list, [function (a, b) { return a - b; }]);
        hide(this, '__callback', callback);
        hide(this, '__src', survey.src());
        hide(this, '__targets', []);
        hide(this, '__records', []);
        defineProperty(this, 'root', { value: (options && options.root) || null, enumerable: true });
        defineProperty(this, 'rootMargin', { value: '0px 0px 0px 0px', enumerable: true });
        defineProperty(this, 'thresholds', { value: list, enumerable: true });
    }
    var ioProto = IntersectionObserver.prototype;
    ioProto.observe = function (target) {
        if (!target || typeof target._nodeId !== 'number') {
            throw new TypeErrorCtor("IntersectionObserver.observe: parameter 1 is not of type 'Element'");
        }
        for (var i = 0; i < this.__targets.length; i++) if (this.__targets[i].el === target) return;
        apply(push, this.__targets, [{ el: target, index: -1, intersecting: false }]);
        if (apply(indexOf, observers, [this]) === -1) apply(push, observers, [this]);
    };
    ioProto.unobserve = function (target) {
        for (var i = 0; i < this.__targets.length; i++) {
            if (this.__targets[i].el === target) { apply(splice, this.__targets, [i, 1]); return; }
        }
    };
    ioProto.disconnect = function () {
        this.__targets.length = 0;
        var i = apply(indexOf, observers, [this]);
        if (i >= 0) apply(splice, observers, [i, 1]);
    };
    ioProto.takeRecords = function () {
        var r = this.__records;
        this.__records = [];
        return r;
    };
    function rectOf(x, y, w, h) {
        return { x: x, y: y, width: w, height: h, top: y, left: x, right: x + w, bottom: y + h };
    }
    globalThis.__mb_io_update = function (scroll) {
        if (observers.length === 0) return;
        var vp = viewportHook(), vw = vp[0], vh = vp[1];
        var shift = layoutScroll() - scroll;
        var time = clockNow();
        var snapshot = observers.slice();
        for (var o = 0; o < snapshot.length; o++) {
            var io = snapshot[o];
            for (var t = 0; t < io.__targets.length; t++) {
                var rec = io.__targets[t];
                var m = boxMetrics(rec.el._nodeId);
                var x = m ? m[0] : 0, y = m ? m[1] + shift : 0, w = m ? m[2] : 0, h = m ? m[3] : 0;
                var ix = Math.max(x, 0), iy = Math.max(y, 0);
                var ir = Math.min(x + w, vw), ib = Math.min(y + h, vh);
                var intersecting = !!m && ir >= ix && ib >= iy;
                var iw = intersecting ? ir - ix : 0, ih = intersecting ? ib - iy : 0;
                var area = w * h;
                var ratio = !intersecting ? 0 : (area > 0 ? (iw * ih) / area : 1);
                var index = 0;
                while (index < io.thresholds.length && io.thresholds[index] <= ratio) index++;
                if (!intersecting) index = 0;
                if (index === rec.index && intersecting === rec.intersecting) continue;
                rec.index = index;
                rec.intersecting = intersecting;
                apply(push, io.__records, [new IntersectionObserverEntry({
                    target: rec.el, time: time, isIntersecting: intersecting,
                    intersectionRatio: ratio,
                    boundingClientRect: rectOf(x, y, w, h),
                    intersectionRect: intersecting ? rectOf(ix, iy, iw, ih) : rectOf(0, 0, 0, 0),
                    rootBounds: rectOf(0, 0, vw, vh),
                })]);
            }
            if (io.__records.length) {
                var records = io.takeRecords();
                survey.enter(io.__src);
                try { apply(io.__callback, io, [records, io]); }
                catch (err) { reportError('IntersectionObserver callback', err); }
                finally { survey.leave(); }
            }
        }
    };
    if (typeof globalThis.IntersectionObserver !== 'function') {
        globalThis.IntersectionObserver = IntersectionObserver;
        globalThis.IntersectionObserverEntry = IntersectionObserverEntry;
    }

    // ---- ResizeObserver (compat round 6 2b) -------------------------------
    // After each frame's layout (before the IntersectionObserver pass) the
    // host calls `__mb_ro_update()`: every observed element's box (from the
    // layout map — an element without a box, inline or not rendered, is
    // 0×0) against the size last reported; changed ones are delivered, one
    // callback per observer. The first check always reports (last size
    // starts at −1×−1). One pass per frame — a size a callback changes is
    // seen at the next frame's layout, not in a loop inside this one (the
    // spec's depth loop is left out). `__mb_ro_pending()` (a new
    // observation not yet checked, or a delivery this frame) asks the host
    // for another frame.
    var resizeObservers = [];
    var resizePending = false;
    var BOXES = { 'content-box': 1, 'border-box': 1, 'device-pixel-content-box': 1 };
    function ResizeObserverSize() { throw new TypeErrorCtor('Illegal constructor'); }
    function ResizeObserverEntry() { throw new TypeErrorCtor('Illegal constructor'); }
    function sizeOf(inline, block) {
        var s = create(ResizeObserverSize.prototype);
        defineProperty(s, 'inlineSize', { value: inline, enumerable: true });
        defineProperty(s, 'blockSize', { value: block, enumerable: true });
        return s;
    }
    function ResizeObserver(callback) {
        if (!new.target) {
            throw new TypeErrorCtor("Failed to construct 'ResizeObserver': Please use the 'new' operator");
        }
        if (typeof callback !== 'function') {
            throw new TypeErrorCtor("Failed to construct 'ResizeObserver': parameter 1 is not of type 'Function'.");
        }
        hide(this, '__callback', callback);
        hide(this, '__src', survey.src());
        hide(this, '__targets', []);
    }
    var roProto = ResizeObserver.prototype;
    function roIndex(ro, target) {
        for (var i = 0; i < ro.__targets.length; i++) if (ro.__targets[i].el === target) return i;
        return -1;
    }
    roProto.observe = function (target, options) {
        if (!target || typeof target._nodeId !== 'number' || target.nodeType !== 1) {
            throw new TypeErrorCtor("Failed to execute 'observe' on 'ResizeObserver': parameter 1 is not of type 'Element'.");
        }
        var box = options && options.box !== undefined ? StringCtor(options.box) : 'content-box';
        if (!BOXES[box]) {
            throw new TypeErrorCtor("Failed to execute 'observe' on 'ResizeObserver': The provided value '" +
                box + "' is not a valid enum value of type ResizeObserverBoxOptions.");
        }
        var i = roIndex(this, target);
        if (i >= 0) apply(splice, this.__targets, [i, 1]);
        apply(push, this.__targets, [{ el: target, box: box, inline: -1, block: -1 }]);
        if (apply(indexOf, resizeObservers, [this]) === -1) apply(push, resizeObservers, [this]);
        resizePending = true;
    };
    roProto.unobserve = function (target) {
        var i = roIndex(this, target);
        if (i >= 0) apply(splice, this.__targets, [i, 1]);
    };
    roProto.disconnect = function () {
        this.__targets.length = 0;
        var i = apply(indexOf, resizeObservers, [this]);
        if (i >= 0) apply(splice, resizeObservers, [i, 1]);
    };
    globalThis.__mb_ro_pending = function () { return resizePending; };
    globalThis.__mb_ro_update = function () {
        resizePending = false;
        if (resizeObservers.length === 0) return;
        var snapshot = resizeObservers.slice();
        for (var o = 0; o < snapshot.length; o++) {
            var ro = snapshot[o];
            var entries = [];
            for (var t = 0; t < ro.__targets.length; t++) {
                var rec = ro.__targets[t];
                // [paddingLeft, paddingTop, contentW, contentH, borderW, borderH]
                var m = contentBox(rec.el._nodeId) || [0, 0, 0, 0, 0, 0];
                var inline = rec.box === 'border-box' ? m[4] : m[2];
                var block = rec.box === 'border-box' ? m[5] : m[3];
                if (inline === rec.inline && block === rec.block) continue;
                rec.inline = inline;
                rec.block = block;
                var entry = create(ResizeObserverEntry.prototype);
                defineProperty(entry, 'target', { value: rec.el, enumerable: true });
                defineProperty(entry, 'contentRect', { value: rectOf(m[0], m[1], m[2], m[3]), enumerable: true });
                defineProperty(entry, 'contentBoxSize', { value: [sizeOf(m[2], m[3])], enumerable: true });
                defineProperty(entry, 'borderBoxSize', { value: [sizeOf(m[4], m[5])], enumerable: true });
                // devicePixelRatio is 1 here.
                defineProperty(entry, 'devicePixelContentBoxSize', { value: [sizeOf(m[2], m[3])], enumerable: true });
                apply(push, entries, [entry]);
            }
            if (entries.length) {
                resizePending = true;
                survey.enter(ro.__src);
                try { apply(ro.__callback, ro, [entries, ro]); }
                catch (err) { reportError('ResizeObserver callback', err); }
                finally { survey.leave(); }
            }
        }
    };
    globalThis.ResizeObserver = ResizeObserver;
    globalThis.ResizeObserverEntry = ResizeObserverEntry;
    globalThis.ResizeObserverSize = ResizeObserverSize;

    // ---- AbortController / AbortSignal (off-table API 3/6 — google) ------
    // An AbortSignal is an EventTarget (the real registry): `abort()` sets
    // `aborted` and `reason` (default an AbortError) once and fires
    // `abort`. `AbortSignal.abort(reason)` makes an aborted one,
    // `AbortSignal.timeout(ms)` aborts with a TimeoutError on the engine
    // timer queue, `AbortSignal.any(signals)` follows the first. `fetch`
    // and `addEventListener` honour `signal`.
    function AbortSignal() { throw new TypeErrorCtor('Illegal constructor'); }
    AbortSignal.prototype = create(ETProto);
    AbortSignal.prototype.constructor = AbortSignal;
    var asProto = AbortSignal.prototype;
    function newSignal() {
        var sig = create(asProto);
        hide(sig, '__aborted', false);
        hide(sig, '__reason', undefined);
        return sig;
    }
    function signalAbort(sig, reason) {
        if (sig.__aborted) return;
        sig.__aborted = true;
        sig.__reason = reason === undefined
            ? domError('AbortError', 'signal is aborted without reason')
            : reason;
        try { apply(dispatch, sig, [new EventCtor('abort')]); }
        catch (err) { reportError('abort listener', err); }
    }
    defineProperty(asProto, 'aborted', { get: function () { return this.__aborted; }, enumerable: true });
    defineProperty(asProto, 'reason', { get: function () { return this.__reason; }, enumerable: true });
    asProto.throwIfAborted = function () { if (this.__aborted) throw this.__reason; };
    onProperty(asProto, 'abort');
    AbortSignal.abort = function (reason) {
        var sig = newSignal();
        sig.__aborted = true;
        sig.__reason = reason === undefined ? domError('AbortError', 'signal is aborted without reason') : reason;
        return sig;
    };
    AbortSignal.timeout = function (ms) {
        var sig = newSignal();
        setTimeoutFn(function () {
            signalAbort(sig, domError('TimeoutError', 'signal timed out'));
        }, +ms || 0);
        return sig;
    };
    AbortSignal.any = function (signals) {
        var sig = newSignal();
        var list = [];
        for (var s of signals) apply(push, list, [s]);
        for (var i = 0; i < list.length; i++) {
            if (list[i].aborted) { signalAbort(sig, list[i].reason); return sig; }
        }
        for (var j = 0; j < list.length; j++) {
            (function (src) {
                apply(addListener, src, ['abort', function () { signalAbort(sig, src.reason); }, { once: true }]);
            })(list[j]);
        }
        return sig;
    };
    function AbortController() {
        if (!(this instanceof AbortController)) {
            throw new TypeErrorCtor("Failed to construct 'AbortController': use 'new'");
        }
        defineProperty(this, 'signal', { value: newSignal(), enumerable: true });
    }
    AbortController.prototype.abort = function (reason) { signalAbort(this.signal, reason); };
    if (typeof globalThis.AbortController !== 'function') {
        globalThis.AbortController = AbortController;
        globalThis.AbortSignal = AbortSignal;
    }

    // ---- WebSocket (stub) ------------------------------------------------
    // Constructs, never connects: on the next task `error`, then `close`
    // (code 1006, not clean), readyState CLOSED — what a page sees when the
    // server is unreachable. Events go through the engine timer queue.
    var CloseEventCtor = eventCtor('CloseEvent', [['code', 0], ['reason', ''], ['wasClean', false]]);
    var MessageEventCtor = eventCtor('MessageEvent', [['data', null], ['origin', ''], ['lastEventId', ''], ['source', null], ['ports', []]]);
    function WebSocket(url, protocols) {
        if (!(this instanceof WebSocket)) throw new TypeErrorCtor("Failed to construct 'WebSocket': use 'new'");
        var href = StringCtor(url);
        var parsed;
        try { parsed = new URLCtor(href, (globalThis.location && globalThis.location.href) || undefined); }
        catch (e) { throw domError('SyntaxError', "Failed to construct 'WebSocket': The URL '" + href + "' is invalid."); }
        var scheme = parsed.protocol;
        if (scheme === 'http:') parsed.protocol = 'ws:';
        else if (scheme === 'https:') parsed.protocol = 'wss:';
        else if (scheme !== 'ws:' && scheme !== 'wss:') {
            throw domError('SyntaxError', "Failed to construct 'WebSocket': The URL's scheme must be 'ws' or 'wss'.");
        }
        if (parsed.hash) throw domError('SyntaxError', "Failed to construct 'WebSocket': The URL contains a fragment identifier.");
        defineProperty(this, 'url', { value: parsed.href, enumerable: true });
        hide(this, '__state', 0);
        this.binaryType = 'blob';
        var self = this;
        setTimeoutFn(function () {
            if (self.__state === 3) return;
            self.__state = 3;
            apply(dispatch, self, [new EventCtor('error')]);
            apply(dispatch, self, [new CloseEventCtor('close', { code: 1006, reason: '', wasClean: false })]);
        }, 0);
    }
    WebSocket.prototype = create(ETProto);
    WebSocket.prototype.constructor = WebSocket;
    var wsProto = WebSocket.prototype;
    var states = { CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 };
    for (var sk in states) {
        defineProperty(WebSocket, sk, { value: states[sk], enumerable: true });
        defineProperty(wsProto, sk, { value: states[sk], enumerable: true });
    }
    defineProperty(wsProto, 'readyState', { get: function () { return this.__state; }, enumerable: true });
    defineProperty(wsProto, 'bufferedAmount', { value: 0, enumerable: true });
    defineProperty(wsProto, 'extensions', { value: '', enumerable: true });
    defineProperty(wsProto, 'protocol', { value: '', enumerable: true });
    wsProto.send = function () {
        if (this.__state === 0) throw domError('InvalidStateError', "Failed to execute 'send' on 'WebSocket': Still in CONNECTING state.");
    };
    wsProto.close = function (code, reason) {
        if (code !== undefined && code !== 1000 && !(code >= 3000 && code <= 4999)) {
            throw domError('InvalidAccessError', "Failed to execute 'close' on 'WebSocket': invalid code");
        }
        if (this.__state >= 2) return;
        this.__state = 2;
        var self = this;
        setTimeoutFn(function () {
            if (self.__state === 3) return;
            self.__state = 3;
            apply(dispatch, self, [new CloseEventCtor('close', {
                code: code === undefined ? 1005 : code, reason: reason === undefined ? '' : StringCtor(reason), wasClean: false,
            })]);
        }, 0);
    };
    var wsEvents = ['open', 'message', 'error', 'close'];
    for (var we = 0; we < wsEvents.length; we++) onProperty(wsProto, wsEvents[we]);
    if (typeof globalThis.WebSocket !== 'function') globalThis.WebSocket = WebSocket;

    // ---- MessageChannel (10차 1단계 — youtube's startup code calls
    // `new MessageChannel()` unguarded; React-style schedulers post to a
    // port to get a task) -------------------------------------------------
    // Two entangled ports. `postMessage` clones the data (structuredClone
    // rules) and delivers a `message` event to the other port on a later
    // task — the engine timer queue, 0 ms, in order — once that port is
    // started: `start()`, or setting `onmessage`, as in browsers (an
    // `addEventListener` alone waits for `start()`). A closed port neither
    // sends nor receives. Transfer lists are ignored.
    //
    // One message per task, with a microtask checkpoint between: the
    // engine's timer pass runs every due callback before it drains
    // microtasks, so a port keeps one delivery queued at a time and queues
    // the next from a microtask after the handler's — the handler's
    // Promise reactions run before the next message (Codex on #55).
    // `constructor: undefined` keeps `then` off page-defined species (a
    // polyfill that replaces `Promise.prototype.constructor`), as
    // `queueMicrotask` does (docs/gotchas/js.md, Codex on #55).
    var resolvedPromise = Promise.resolve();
    defineProperty(resolvedPromise, 'constructor', { value: undefined });
    var promiseThen = Promise.prototype.then;
    var arrayShift = Array.prototype.shift;
    function MessagePort() { throw new TypeErrorCtor('Illegal constructor'); }
    MessagePort.prototype = create(ETProto);
    MessagePort.prototype.constructor = MessagePort;
    var portProto = MessagePort.prototype;
    function newPort() {
        var port = create(portProto);
        hide(port, '__other', null);
        hide(port, '__started', false);
        hide(port, '__closed', false);
        hide(port, '__queue', []);
        hide(port, '__scheduled', false);
        return port;
    }
    function pump(port) {
        if (port.__scheduled || !port.__started || port.__closed || port.__queue.length === 0) return;
        port.__scheduled = true;
        setTimeoutFn(function () {
            port.__scheduled = false;
            if (port.__closed || port.__queue.length === 0) return;
            var data = apply(arrayShift, port.__queue, []);
            stops.always(function () {
                apply(dispatch, port, [new MessageEventCtor('message', { data: data })]);
            }, function () {
                if (port.__queue.length > 0) {
                    apply(promiseThen, resolvedPromise, [function () { pump(port); }]);
                }
            });
        }, 0);
    }
    function startPort(port) {
        if (port.__started || port.__closed) return;
        port.__started = true;
        pump(port);
    }
    portProto.postMessage = function (message) {
        if (arguments.length < 1) {
            throw new TypeErrorCtor("Failed to execute 'postMessage' on 'MessagePort': 1 argument required, but only 0 present.");
        }
        var other = this.__other;
        if (this.__closed || !other || other.__closed) return;
        var data = cloneValue(message, new MapCtor());
        apply(push, other.__queue, [data]);
        pump(other);
    };
    portProto.start = function () { startPort(this); };
    portProto.close = function () {
        this.__closed = true;
        this.__queue = [];
    };
    onProperty(portProto, 'message');
    onProperty(portProto, 'messageerror');
    var onMessageDesc = Object.getOwnPropertyDescriptor(portProto, 'onmessage');
    defineProperty(portProto, 'onmessage', {
        get: onMessageDesc.get,
        set: function (fn) {
            apply(onMessageDesc.set, this, [fn]);
            if (typeof fn === 'function') startPort(this);
        },
        configurable: true, enumerable: true,
    });
    function MessageChannel() {
        if (!(this instanceof MessageChannel)) {
            throw new TypeErrorCtor("Failed to construct 'MessageChannel': Please use the 'new' operator.");
        }
        var a = newPort(), b = newPort();
        a.__other = b;
        b.__other = a;
        defineProperty(this, 'port1', { value: a, enumerable: true });
        defineProperty(this, 'port2', { value: b, enumerable: true });
    }
    if (typeof globalThis.MessageChannel !== 'function') {
        defineProperty(globalThis, 'MessageChannel', { value: MessageChannel, writable: true, configurable: true });
        defineProperty(globalThis, 'MessagePort', { value: MessagePort, writable: true, configurable: true });
    }
})();
