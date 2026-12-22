
(function () {
    var apply = Reflect.apply;
    var defineProperty = Object.defineProperty;
    var StringCtor = String;
    var NumberCtor = Number;
    var ErrorCtor = Error;
    var TypeErrorCtor = TypeError;
    var PromiseCtor = Promise;
    var promiseReject = Promise.reject;
    var execRe = RegExp.prototype.exec;
    var charCodeAt = String.prototype.charCodeAt;
    var linkParts = globalThis.__mb_link_parts;
    var linkSet = globalThis.__mb_link_set;
    var getAttr = globalThis.__mb_elem_get_attribute;
    var setAttr = globalThis.__mb_elem_set_attribute;
    var doc = globalThis.document;
    var createElement = doc.createElement;
    delete globalThis.__mb_link_parts;
    delete globalThis.__mb_link_set;

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }
    function accessor(proto, name, get, set) {
        defineProperty(proto, name, { get: get, set: set, configurable: true, enumerable: true });
    }
    function method(proto, name, fn) {
        defineProperty(proto, name, { value: fn, writable: true, configurable: true, enumerable: true });
    }

    // ---- <a> / <area>: HTMLHyperlinkElementUtils --------------------------
    // Parts are [href, origin, protocol, username, password, host,
    // hostname, port, pathname, search, hash] (`url_api.rs`).
    var PART = { origin: 1, protocol: 2, username: 3, password: 4, host: 5,
                 hostname: 6, port: 7, pathname: 8, search: 9, hash: 10 };
    function urlOf(el) {
        var raw = getAttr(el._nodeId, 'href');
        return raw == null ? null : linkParts(StringCtor(raw));
    }
    function hyperlink(proto) {
        accessor(proto, 'href', function () {
            var parts = urlOf(this);
            if (parts) return parts[0];
            var raw = getAttr(this._nodeId, 'href');
            return raw == null ? '' : StringCtor(raw);
        }, function (v) {
            setAttr(this._nodeId, 'href', StringCtor(v));
        });
        method(proto, 'toString', function () { return this.href; });
        accessor(proto, 'origin', function () {
            var parts = urlOf(this);
            return parts ? parts[PART.origin] : '';
        }, undefined);
        for (var name in PART) {
            if (name === 'origin') continue;
            (function (name, index) {
                accessor(proto, name, function () {
                    var parts = urlOf(this);
                    if (parts) return parts[index];
                    return name === 'protocol' ? ':' : '';
                }, function (v) {
                    var parts = urlOf(this);
                    if (!parts) return;
                    var next = linkSet(parts[0], name, StringCtor(v));
                    if (next) setAttr(this._nodeId, 'href', next[0]);
                });
            })(name, PART[name]);
        }
    }
    hyperlink(globalThis.HTMLAnchorElement.prototype);
    hyperlink(globalThis.HTMLAreaElement.prototype);

    // ---- URL-reflecting attributes (10차 루리웹 고침) ---------------------
    // HTML reflects `src` (script, img, iframe, …), `<base href>` and
    // `<form action>` as URLs: the getter answers the attribute resolved
    // against the document URL (the attribute itself when it doesn't
    // parse), so `new URL(script.src)` works. ruliweb's loader does that.
    // Only the getter changes — the setter stays the plain reflection
    // the script insertion wrapper hooks later. `<a>`/`<area>`/`<link>`
    // already resolve on their own prototypes.
    var tagNameOf = globalThis.__mb_elem_tag_name;
    var htmlProto = globalThis.HTMLElement.prototype;
    var getOwnDescriptor = Object.getOwnPropertyDescriptor;
    var URL_SRC = { SCRIPT: 1, IMG: 1, IFRAME: 1, FRAME: 1, EMBED: 1, AUDIO: 1,
                    VIDEO: 1, SOURCE: 1, TRACK: 1, INPUT: 1 };
    function resolved(raw) {
        var parts = linkParts(StringCtor(raw));
        return parts ? parts[0] : StringCtor(raw);
    }
    function urlReflection(name, tags, missing) {
        var d = getOwnDescriptor(htmlProto, name);
        if (!d || typeof d.get !== 'function') return;
        var plainGet = d.get;
        defineProperty(htmlProto, name, {
            get: function () {
                if (tags[tagNameOf(this._nodeId)] !== 1) return apply(plainGet, this, []);
                var raw = getAttr(this._nodeId, name);
                if (raw == null) return missing ? missing(this) : '';
                return resolved(raw);
            },
            set: d.set,
            configurable: true, enumerable: d.enumerable,
        });
    }
    urlReflection('src', URL_SRC, null);
    urlReflection('href', { BASE: 1 }, null);
    // A form with no `action` submits to the document itself.
    urlReflection('action', { FORM: 1 }, function () { return resolved(''); });

    // ---- 2D context: state only, no drawing ------------------------------
    // D10 changed by the user 2026-12-05 ("넣기"): daum's lottie-player
    // writes `fillStyle` on the context without a null check. The context
    // keeps its state (read back as set, Chrome's defaults, `save`/
    // `restore` stack) and every drawing call does nothing. Nothing here
    // reads the clock, real pixels or the machine's fonts: `measureText`
    // is 0.6em per code point and pixel reads are all zero.
    var WeakMapCtor = WeakMap;
    var wmGet = WeakMap.prototype.get;
    var wmSet = WeakMap.prototype.set;
    var objectCreate = Object.create;
    var isFiniteFn = isFinite;
    var mathAbs = Math.abs;
    var mathTrunc = Math.trunc;
    var RangeErrorCtor = RangeError;
    var Uint8ClampedArrayCtor = Uint8ClampedArray;
    var arraySlice = Array.prototype.slice;
    var arrayIndexOf = Array.prototype.indexOf;
    var arrayPush = Array.prototype.push;
    var arrayPop = Array.prototype.pop;
    var arrayConcat = Array.prototype.concat;
    var fontSizeRe = /(?:^|\s)([0-9]*\.?[0-9]+)(px|pt)(?:\s|\/|$)/;
    // Width × height of one ImageData (16 MiB of bytes); past it the
    // call throws like Chrome's out-of-memory path (robustness rule).
    var MAX_IMAGE_PIXELS = 4194304;
    var contexts = new WeakMapCtor();   // canvas → context
    var states = new WeakMapCtor();     // context → { canvas, cur, stack }

    function defaultState() {
        return {
            fillStyle: '#000000', strokeStyle: '#000000', font: '10px sans-serif',
            lineWidth: 1, lineCap: 'butt', lineJoin: 'miter', miterLimit: 10,
            lineDashOffset: 0, lineDash: [], globalAlpha: 1,
            globalCompositeOperation: 'source-over', shadowBlur: 0,
            shadowColor: 'rgba(0, 0, 0, 0)', shadowOffsetX: 0, shadowOffsetY: 0,
            textAlign: 'start', textBaseline: 'alphabetic', direction: 'inherit',
            imageSmoothingEnabled: true, imageSmoothingQuality: 'low', filter: 'none',
            letterSpacing: '0px', wordSpacing: '0px', fontKerning: 'auto',
            fontStretch: 'normal', fontVariantCaps: 'normal', textRendering: 'auto',
        };
    }
    function copyState(s) {
        var out = {};
        for (var k in s) out[k] = s[k];
        out.lineDash = apply(arraySlice, s.lineDash, []);
        return out;
    }
    function stateOf(ctx) {
        var st = apply(wmGet, states, [ctx]);
        if (!st) throw new TypeErrorCtor('Illegal invocation');
        return st;
    }
    function resetContext(ctx) {
        var st = stateOf(ctx);
        st.cur = defaultState();
        st.stack = [];
    }

    function CanvasRenderingContext2D() { throw new TypeErrorCtor('Illegal constructor'); }
    var ctxProto = CanvasRenderingContext2D.prototype;
    function CanvasGradient() { throw new TypeErrorCtor('Illegal constructor'); }
    method(CanvasGradient.prototype, 'addColorStop', function addColorStop(offset, color) {
        var o = NumberCtor(offset);
        if (!(o >= 0 && o <= 1)) throw domError('IndexSizeError', "Failed to execute 'addColorStop' on 'CanvasGradient': The provided value (" + o + ") is outside the range (0.0, 1.0).");
        StringCtor(color);
    });
    function CanvasPattern() { throw new TypeErrorCtor('Illegal constructor'); }
    method(CanvasPattern.prototype, 'setTransform', function setTransform() {});
    function TextMetrics() { throw new TypeErrorCtor('Illegal constructor'); }
    function ImageData() { throw new TypeErrorCtor('Illegal constructor'); }

    accessor(ctxProto, 'canvas', function () { return stateOf(this).canvas; }, undefined);

    // Setters follow the IDL: a style is a string or a gradient/pattern
    // (colors aren't parsed — read back as set, an approximation), numbers
    // ignore non-finite and out-of-range values, enums ignore unknown
    // keywords.
    function styleProp(name) {
        accessor(ctxProto, name, function () { return stateOf(this).cur[name]; }, function (v) {
            var st = stateOf(this);
            st.cur[name] = (v !== null && typeof v === 'object') ? v : StringCtor(v);
        });
    }
    function stringProp(name) {
        accessor(ctxProto, name, function () { return stateOf(this).cur[name]; }, function (v) {
            stateOf(this).cur[name] = StringCtor(v);
        });
    }
    function numberProp(name, ok) {
        accessor(ctxProto, name, function () { return stateOf(this).cur[name]; }, function (v) {
            var st = stateOf(this), n = NumberCtor(v);
            if (isFiniteFn(n) && ok(n)) st.cur[name] = n;
        });
    }
    function enumProp(name, values) {
        accessor(ctxProto, name, function () { return stateOf(this).cur[name]; }, function (v) {
            var st = stateOf(this), s = StringCtor(v);
            if (apply(arrayIndexOf, values, [s]) !== -1) st.cur[name] = s;
        });
    }
    function any() { return true; }
    function positive(n) { return n > 0; }
    function nonNegative(n) { return n >= 0; }
    styleProp('fillStyle');
    styleProp('strokeStyle');
    ['font', 'shadowColor', 'filter', 'letterSpacing', 'wordSpacing', 'fontKerning',
     'fontStretch', 'fontVariantCaps', 'textRendering'].forEach(stringProp);
    numberProp('lineWidth', positive);
    numberProp('miterLimit', positive);
    numberProp('lineDashOffset', any);
    numberProp('shadowBlur', nonNegative);
    numberProp('shadowOffsetX', any);
    numberProp('shadowOffsetY', any);
    numberProp('globalAlpha', function (n) { return n >= 0 && n <= 1; });
    enumProp('lineCap', ['butt', 'round', 'square']);
    enumProp('lineJoin', ['round', 'bevel', 'miter']);
    enumProp('textAlign', ['start', 'end', 'left', 'right', 'center']);
    enumProp('textBaseline', ['top', 'hanging', 'middle', 'alphabetic', 'ideographic', 'bottom']);
    enumProp('direction', ['ltr', 'rtl', 'inherit']);
    enumProp('imageSmoothingQuality', ['low', 'medium', 'high']);
    enumProp('globalCompositeOperation', ['source-over', 'source-in', 'source-out',
        'source-atop', 'destination-over', 'destination-in', 'destination-out',
        'destination-atop', 'lighter', 'copy', 'xor', 'multiply', 'screen', 'overlay',
        'darken', 'lighten', 'color-dodge', 'color-burn', 'hard-light', 'soft-light',
        'difference', 'exclusion', 'hue', 'saturation', 'color', 'luminosity']);
    accessor(ctxProto, 'imageSmoothingEnabled', function () {
        return stateOf(this).cur.imageSmoothingEnabled;
    }, function (v) { stateOf(this).cur.imageSmoothingEnabled = !!v; });

    method(ctxProto, 'save', function save() {
        var st = stateOf(this);
        apply(arrayPush, st.stack, [copyState(st.cur)]);
    });
    method(ctxProto, 'restore', function restore() {
        var st = stateOf(this);
        if (st.stack.length) st.cur = apply(arrayPop, st.stack, []);
    });
    method(ctxProto, 'reset', function reset() { resetContext(this); });
    method(ctxProto, 'isContextLost', function isContextLost() { stateOf(this); return false; });
    method(ctxProto, 'setLineDash', function setLineDash(segments) {
        var st = stateOf(this), out = [];
        var n = segments == null ? 0 : NumberCtor(segments.length) || 0;
        for (var i = 0; i < n; i++) {
            var v = NumberCtor(segments[i]);
            if (!isFiniteFn(v) || v < 0) return;
            apply(arrayPush, out, [v]);
        }
        st.cur.lineDash = out.length % 2 ? apply(arrayConcat, out, [out]) : out;
    });
    method(ctxProto, 'getLineDash', function getLineDash() {
        return apply(arraySlice, stateOf(this).cur.lineDash, []);
    });

    // Drawing, paths and transforms: nothing to draw on.
    ['fillRect', 'strokeRect', 'clearRect', 'beginPath', 'closePath', 'moveTo', 'lineTo',
     'bezierCurveTo', 'quadraticCurveTo', 'arc', 'arcTo', 'ellipse', 'rect', 'roundRect',
     'fill', 'stroke', 'clip', 'fillText', 'strokeText', 'drawImage', 'putImageData',
     'setTransform', 'transform', 'translate', 'rotate', 'scale', 'resetTransform',
     'drawFocusIfNeeded'].forEach(function (name) {
        method(ctxProto, name, function () { stateOf(this); });
    });

    function gradient() { stateOf(this); return objectCreate(CanvasGradient.prototype); }
    method(ctxProto, 'createLinearGradient', gradient);
    method(ctxProto, 'createRadialGradient', gradient);
    method(ctxProto, 'createConicGradient', gradient);
    method(ctxProto, 'createPattern', function createPattern() {
        stateOf(this);
        return objectCreate(CanvasPattern.prototype);
    });

    function fontSize(font) {
        var m = apply(execRe, fontSizeRe, [font]);
        if (!m) return 10;
        var n = NumberCtor(m[1]);
        return m[2] === 'pt' ? n * 4 / 3 : n;
    }
    method(ctxProto, 'measureText', function measureText(text) {
        var st = stateOf(this), s = StringCtor(text), points = 0;
        for (var i = 0; i < s.length; i++) {
            var c = apply(charCodeAt, s, [i]);
            if (c < 0xDC00 || c > 0xDFFF) points++;
        }
        var size = fontSize(st.cur.font), width = points * size * 3 / 5;
        var m = objectCreate(TextMetrics.prototype);
        m.width = width;
        m.actualBoundingBoxLeft = 0;
        m.actualBoundingBoxRight = width;
        m.actualBoundingBoxAscent = size * 4 / 5;
        m.actualBoundingBoxDescent = size / 5;
        m.fontBoundingBoxAscent = size * 4 / 5;
        m.fontBoundingBoxDescent = size / 5;
        return m;
    });

    function imageData(sw, sh, what) {
        var w = NumberCtor(sw), h = NumberCtor(sh);
        if (!isFiniteFn(w) || !isFiniteFn(h)) throw new TypeErrorCtor("Failed to execute '" + what + "' on 'CanvasRenderingContext2D': The provided double value is non-finite.");
        w = mathAbs(mathTrunc(w)); h = mathAbs(mathTrunc(h));
        if (w === 0 || h === 0) throw domError('IndexSizeError', "Failed to execute '" + what + "' on 'CanvasRenderingContext2D': The source " + (w === 0 ? 'width' : 'height') + ' is 0.');
        if (w * h > MAX_IMAGE_PIXELS) throw new RangeErrorCtor('Out of memory at ImageData creation');
        var d = objectCreate(ImageData.prototype);
        d.width = w;
        d.height = h;
        d.data = new Uint8ClampedArrayCtor(w * h * 4);
        d.colorSpace = 'srgb';
        return d;
    }
    method(ctxProto, 'getImageData', function getImageData(sx, sy, sw, sh) {
        stateOf(this);
        if (arguments.length < 4) throw new TypeErrorCtor("Failed to execute 'getImageData' on 'CanvasRenderingContext2D': 4 arguments required.");
        return imageData(sw, sh, 'getImageData');
    });
    method(ctxProto, 'createImageData', function createImageData(a, b) {
        stateOf(this);
        if (a !== null && typeof a === 'object') return imageData(a.width, a.height, 'createImageData');
        if (arguments.length < 2) throw new TypeErrorCtor("Failed to execute 'createImageData' on 'CanvasRenderingContext2D': 2 arguments required.");
        return imageData(a, b, 'createImageData');
    });
    defineProperty(globalThis, 'CanvasRenderingContext2D', { value: CanvasRenderingContext2D, writable: true, configurable: true });

    // 10차 1단계: the names pages test before they draw.
    // - `Path2D` (twitch builds one at startup): a path object a 2D
    //   context takes in `fill`/`stroke`/`clip`; like the context it
    //   records nothing, so `isPointInPath`/`isPointInStroke` are false.
    // - `WebGLRenderingContext` / `WebGL2RenderingContext` (kakaomap reads
    //   the name unguarded): the interfaces exist and `getContext('webgl')`
    //   is still `null` — what Chrome does on a machine whose GPU is
    //   blocked, so pages take their no-WebGL path.
    function Path2D(path) {
        if (!(this instanceof Path2D)) {
            throw new TypeErrorCtor("Failed to construct 'Path2D': Please use the 'new' operator.");
        }
        if (path !== undefined && !(path instanceof Path2D)) StringCtor(path);
    }
    ['addPath', 'closePath', 'moveTo', 'lineTo', 'bezierCurveTo', 'quadraticCurveTo', 'arc',
     'arcTo', 'ellipse', 'rect', 'roundRect'].forEach(function (name) {
        method(Path2D.prototype, name, function () {});
    });
    defineProperty(globalThis, 'Path2D', { value: Path2D, writable: true, configurable: true });
    ['isPointInPath', 'isPointInStroke'].forEach(function (name) {
        if (typeof ctxProto[name] !== 'function') {
            method(ctxProto, name, function () { stateOf(this); return false; });
        }
    });
    ['WebGLRenderingContext', 'WebGL2RenderingContext'].forEach(function (name) {
        if (typeof globalThis[name] === 'function') return;
        var ctor = function () { throw new TypeErrorCtor('Illegal constructor'); };
        try { defineProperty(ctor, 'name', { value: name, configurable: true }); } catch (e) {}
        defineProperty(globalThis, name, { value: ctor, writable: true, configurable: true });
    });

    // ---- <canvas> --------------------------------------------------------
    var canvasProto = globalThis.HTMLCanvasElement.prototype;
    method(canvasProto, 'getContext', function getContext(contextId) {
        if (arguments.length < 1) {
            throw new TypeErrorCtor("Failed to execute 'getContext' on 'HTMLCanvasElement': 1 argument required, but only 0 present.");
        }
        if (StringCtor(contextId) !== '2d') return null;
        var ctx = apply(wmGet, contexts, [this]);
        if (!ctx) {
            ctx = objectCreate(ctxProto);
            apply(wmSet, states, [ctx, { canvas: this, cur: defaultState(), stack: [] }]);
            apply(wmSet, contexts, [this, ctx]);
        }
        return ctx;
    });
    method(canvasProto, 'toDataURL', function toDataURL() { return 'data:,'; });
    // HTML "rules for parsing non-negative integers", the reflected
    // `unsigned long` with a default.
    var LEADING_INT = /^[\t\n\f\r ]*\+?([0-9]+)/;
    var MAX_LONG = 2147483647;
    function dimension(name, fallback) {
        accessor(canvasProto, name, function () {
            var raw = getAttr(this._nodeId, name);
            var m = raw == null ? null : apply(execRe, LEADING_INT, [StringCtor(raw)]);
            var n = m ? NumberCtor(m[1]) : fallback;
            return n <= MAX_LONG ? n : fallback;
        }, function (v) {
            var n = NumberCtor(v) >>> 0;
            setAttr(this._nodeId, name, StringCtor(n <= MAX_LONG ? n : fallback));
            // Setting a dimension resets the context's state (HTML).
            var ctx = apply(wmGet, contexts, [this]);
            if (ctx) resetContext(ctx);
        });
    }
    dimension('width', 300);
    dimension('height', 150);

    // ---- HTMLMediaElement: <audio> / <video> ------------------------------
    // The engine plays no media (round 5 2a for `<audio>`; round 7 4h moved
    // it up to `HTMLMediaElement` so `<video>` has it too). A media element
    // is one that never got its data: paused, nothing buffered, no
    // duration, `readyState` HAVE_NOTHING, no events. `play()` rejects
    // with NotAllowedError — the autoplay-blocked answer pages already
    // handle (`play().catch(…)` shows the poster / a play button); a
    // resolved promise would tell the page it is playing and wait for
    // frames that never come.
    var mediaCtor = globalThis.HTMLMediaElement;
    var mediaProto = mediaCtor.prototype;
    var audioProto = globalThis.HTMLAudioElement.prototype;
    var videoProto = globalThis.HTMLVideoElement.prototype;
    var MapCtor = Map;
    var mapGet = Map.prototype.get, mapSet = Map.prototype.set;
    var mediaStates = new MapCtor();
    function mediaState(el) {
        var st = apply(mapGet, mediaStates, [el._nodeId]);
        if (!st) {
            st = { currentTime: 0, muted: getAttr(el._nodeId, 'muted') != null, volume: 1,
                   playbackRate: 1, defaultPlaybackRate: 1 };
            apply(mapSet, mediaStates, [el._nodeId, st]);
        }
        return st;
    }
    var mediaConstants = { NETWORK_EMPTY: 0, NETWORK_IDLE: 1, NETWORK_LOADING: 2, NETWORK_NO_SOURCE: 3,
        HAVE_NOTHING: 0, HAVE_METADATA: 1, HAVE_CURRENT_DATA: 2, HAVE_FUTURE_DATA: 3, HAVE_ENOUGH_DATA: 4 };
    for (var mc in mediaConstants) {
        defineProperty(mediaCtor, mc, { value: mediaConstants[mc], enumerable: true });
        defineProperty(mediaProto, mc, { value: mediaConstants[mc], enumerable: true });
    }
    method(mediaProto, 'play', function play() {
        return apply(promiseReject, PromiseCtor, [domError('NotAllowedError',
            "play() failed because this browser does not play media.")]);
    });
    method(mediaProto, 'pause', function pause() {});
    method(mediaProto, 'load', function load() {});
    method(mediaProto, 'canPlayType', function canPlayType() { return ''; });
    method(mediaProto, 'fastSeek', function fastSeek(t) { mediaState(this).currentTime = NumberCtor(t) || 0; });
    function ro(proto, name, value) {
        accessor(proto, name, function () { return value; }, undefined);
    }
    ro(mediaProto, 'paused', true);
    ro(mediaProto, 'ended', false);
    ro(mediaProto, 'seeking', false);
    ro(mediaProto, 'readyState', 0);
    ro(mediaProto, 'networkState', 0);
    ro(mediaProto, 'error', null);
    ro(mediaProto, 'currentSrc', '');
    accessor(mediaProto, 'duration', function () { return NaN; }, undefined);
    // Empty TimeRanges for `buffered` / `played` / `seekable`.
    function emptyRanges() {
        var bad = function (i) {
            throw domError('IndexSizeError', 'The index provided (' + i + ') is greater than or equal to the maximum bound (0).');
        };
        return { length: 0, start: bad, end: bad };
    }
    accessor(mediaProto, 'buffered', emptyRanges, undefined);
    accessor(mediaProto, 'played', emptyRanges, undefined);
    accessor(mediaProto, 'seekable', emptyRanges, undefined);
    // Before any data, a set `currentTime` is the "default playback start
    // position", which the getter reads back (as Chrome does).
    accessor(mediaProto, 'currentTime', function () { return mediaState(this).currentTime; }, function (v) {
        var n = NumberCtor(v);
        if (n !== n || n === Infinity || n === -Infinity) {
            throw new TypeErrorCtor("Failed to set the 'currentTime' property on 'HTMLMediaElement': The provided double value is non-finite.");
        }
        mediaState(this).currentTime = n < 0 ? 0 : n;
    });
    accessor(mediaProto, 'muted', function () { return mediaState(this).muted; }, function (v) {
        mediaState(this).muted = !!v;
    });
    accessor(mediaProto, 'volume', function () { return mediaState(this).volume; }, function (v) {
        var n = NumberCtor(v);
        if (!(n >= 0 && n <= 1)) {
            throw domError('IndexSizeError', "Failed to set the 'volume' property on 'HTMLMediaElement': The volume provided (" + v + ') is outside the range [0, 1].');
        }
        mediaState(this).volume = n;
    });
    ['playbackRate', 'defaultPlaybackRate'].forEach(function (name) {
        accessor(mediaProto, name, function () { return mediaState(this)[name]; }, function (v) {
            mediaState(this)[name] = NumberCtor(v);
        });
    });
    function reflectBoolOn(proto, prop, attr) {
        accessor(proto, prop, function () { return getAttr(this._nodeId, attr) != null; }, function (v) {
            if (v) setAttr(this._nodeId, attr, '');
            else this.removeAttribute(attr);
        });
    }
    function reflectStringOn(proto, prop, attr) {
        accessor(proto, prop, function () {
            var v = getAttr(this._nodeId, attr);
            return v == null ? '' : StringCtor(v);
        }, function (v) { setAttr(this._nodeId, attr, StringCtor(v)); });
    }
    reflectBoolOn(mediaProto, 'autoplay', 'autoplay');
    reflectBoolOn(mediaProto, 'loop', 'loop');
    reflectBoolOn(mediaProto, 'controls', 'controls');
    reflectBoolOn(mediaProto, 'defaultMuted', 'muted');
    reflectStringOn(mediaProto, 'preload', 'preload');
    accessor(mediaProto, 'crossOrigin', function () {
        var v = getAttr(this._nodeId, 'crossorigin');
        if (v == null) return null;
        return StringCtor(v).toLowerCase() === 'use-credentials' ? 'use-credentials' : 'anonymous';
    }, function (v) {
        if (v == null) this.removeAttribute('crossorigin');
        else setAttr(this._nodeId, 'crossorigin', StringCtor(v));
    });
    reflectBoolOn(videoProto, 'playsInline', 'playsinline');
    reflectStringOn(videoProto, 'poster', 'poster');
    ro(videoProto, 'videoWidth', 0);
    ro(videoProto, 'videoHeight', 0);

    // ---- <a> / <area> reflected attributes (compat round 7 4h) ------------
    // `hreflang` and friends — plain reflected strings (apple's locale
    // switcher reads `hreflang.split(…)`). `<link>`'s are in
    // `insertion_boot.js`.
    var anchorProto = globalThis.HTMLAnchorElement.prototype;
    var areaProto = globalThis.HTMLAreaElement.prototype;
    reflectStringOn(anchorProto, 'hreflang', 'hreflang');
    reflectStringOn(anchorProto, 'type', 'type');
    [anchorProto, areaProto].forEach(function (proto) {
        reflectStringOn(proto, 'download', 'download');
        reflectStringOn(proto, 'ping', 'ping');
        reflectStringOn(proto, 'referrerPolicy', 'referrerpolicy');
    });
    function Audio(src) {
        if (!(this instanceof Audio) && new.target === undefined) {
            throw new TypeErrorCtor("Failed to construct 'Audio': Please use the 'new' operator.");
        }
        var el = apply(createElement, doc, ['audio']);
        setAttr(el._nodeId, 'preload', 'auto');
        if (src !== undefined) setAttr(el._nodeId, 'src', StringCtor(src));
        return el;
    }
    Audio.prototype = audioProto;
    defineProperty(globalThis, 'Audio', { value: Audio, writable: true, configurable: true });

    // ---- Image -------------------------------------------------------------
    // hani layer 4 (off-table 3/6, the user's one-time 4th layer): Swiper's
    // `loadImage` does `new window.Image()`. `width`/`height` arguments
    // become the attributes, as the `unsigned long` IDL setters would.
    var imageProto = globalThis.HTMLImageElement.prototype;
    function Image(width, height) {
        if (!(this instanceof Image) && new.target === undefined) {
            throw new TypeErrorCtor("Failed to construct 'Image': Please use the 'new' operator.");
        }
        var el = apply(createElement, doc, ['img']);
        if (width !== undefined) setAttr(el._nodeId, 'width', StringCtor(NumberCtor(width) >>> 0));
        if (height !== undefined) setAttr(el._nodeId, 'height', StringCtor(NumberCtor(height) >>> 0));
        return el;
    }
    Image.prototype = imageProto;
    // Lazy loaders copy `data-srcset` with `img.srcset = …` (the view picks
    // from the attribute — `image_source::img_source`).
    reflectStringOn(imageProto, 'srcset', 'srcset');
    reflectStringOn(imageProto, 'sizes', 'sizes');
    defineProperty(globalThis, 'Image', { value: Image, writable: true, configurable: true });
})();
