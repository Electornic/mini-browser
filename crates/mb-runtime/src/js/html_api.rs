// Compat round 5 step 2a — element interfaces the round-4 diagnosis table
// found missing (docs/compat-round5.md "2단계"):
//
// - `<a>` / `<area>` URL parts (HTMLHyperlinkElementUtils): hani's axios
//   parses URLs with an `<a>` and reads `a.pathname.charAt(0)`. `href` is
//   resolved against the document URL — the same base link navigation
//   uses (`<base>` isn't honoured anywhere in the engine).
// - `<canvas>`: `getContext('2d')` is a context that keeps its state and
//   draws nothing (D10 as changed by the user 2026-12-05 — daum's
//   lottie-player sets `fillStyle` without a null check); every other
//   context id is `null`. `toDataURL` is `"data:,"` (an approximation: the
//   spec gives that only for a 0×0 canvas), `width`/`height` reflect with
//   300×150.
// - `Audio` / `<audio>`: no sound, so `play()` rejects with
//   `NotAllowedError`, the shape an autoplay-blocked browser gives
//   (korea-kr builds `new Audio()` up front).
//
// The wrappers get these prototypes from `element.rs`' `protoFor`.

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use super::url_api;

pub(super) fn register_html_api(ctx: &Ctx<'_>, location_url: Rc<RefCell<String>>) -> Result<()> {
    let globals = ctx.globals();
    // The parts of `raw` (an `href` attribute) resolved against the
    // document URL, or None when it doesn't parse — the getters then
    // answer "" (and `href` the attribute itself).
    globals.set(
        "__mb_link_parts",
        Func::from(move |raw: String| -> Option<Vec<String>> {
            let base = location_url.borrow();
            url_api::parse(&raw, Some(base.as_str()))
                .or_else(|| url_api::parse(&raw, None))
                .map(|u| url_api::parts(&u))
        }),
    )?;
    globals.set(
        "__mb_link_set",
        Func::from(
            |href: String, which: String, value: String| -> Option<Vec<String>> {
                url_api::set_part(&href, &which, &value)
            },
        ),
    )?;
    ctx.eval::<(), _>(HTML_API_BOOT)
}

const HTML_API_BOOT: &str = r#"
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

    // ---- Audio / <audio> ---------------------------------------------------
    var audioProto = globalThis.HTMLAudioElement.prototype;
    method(audioProto, 'play', function play() {
        return apply(promiseReject, PromiseCtor, [domError('NotAllowedError',
            "play() failed because this browser does not play media.")]);
    });
    method(audioProto, 'pause', function pause() {});
    method(audioProto, 'load', function load() {});
    method(audioProto, 'canPlayType', function canPlayType() { return ''; });
    accessor(audioProto, 'paused', function () { return true; }, undefined);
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
    defineProperty(globalThis, 'Image', { value: Image, writable: true, configurable: true });
})();
"#;
