// The script side of `<canvas>` 2D drawing (`canvas.rs`): argument
// conversion, exceptions and the attributes' values. Pixels, transform,
// paths and the state drawing reads are on the Rust side.
(function () {
    var g = globalThis;
    var native = g.__mb_canvas;
    delete g.__mb_canvas;
    // Taken off the object: a page can't reach it, and a property read per
    // call is saved.
    var open = native.open, resetNative = native.reset, save = native.save,
        restore = native.restore, setNumber = native.number, setKeyword = native.keyword,
        setDash = native.dash, paintColor = native.paintColor,
        paintGradient = native.paintGradient, makeGradient = native.gradient,
        gradientStop = native.gradientStop, setMatrix = native.setMatrix,
        transformBy = native.transform, readMatrix = native.matrix, makePath = native.newPath,
        copyPath = native.copyPath, appendPath = native.addPath, pathStep = native.pathStep,
        beginPath = native.begin, step = native.step, drawRect = native.rect,
        draw = native.draw, hit = native.hit, readPixels = native.read,
        sourceOf = native.source, drawImageNative = native.image, makePattern = native.pattern,
        patternMatrix = native.patternMatrix, paintPattern = native.paintPattern,
        isClean = native.clean, putPixels = native.put, dataUrl = native.dataUrl,
        encodeFile = native.file, setFont = native.font, setSpacing = native.spacing,
        drawText = native.text, measureNative = native.measure, setShadowColor = native.shadowColor;

    var apply = Reflect.apply;
    var defineProperty = Object.defineProperty;
    var objectCreate = Object.create;
    var StringCtor = String;
    var NumberCtor = Number;
    var ErrorCtor = Error;
    var TypeErrorCtor = TypeError;
    var RangeErrorCtor = RangeError;
    var Uint8ClampedArrayCtor = Uint8ClampedArray;
    var DOMMatrixCtor = g.DOMMatrix;
    var WeakMapCtor = WeakMap;
    var wmGet = WeakMap.prototype.get;
    var wmSet = WeakMap.prototype.set;
    var MapCtor = Map;
    var mapGet = Map.prototype.get;
    var mapSet = Map.prototype.set;
    var isFiniteFn = isFinite;
    var isArray = Array.isArray;
    var arrayFrom = Array.from;
    var iteratorSymbol = Symbol.iterator;
    var mathAbs = Math.abs;
    var mathTrunc = Math.trunc;
    var execRe = RegExp.prototype.exec;
    var toWellFormed = String.prototype.toWellFormed;
    var toLower = String.prototype.toLowerCase;
    var arraySlice = Array.prototype.slice;
    var arrayIndexOf = Array.prototype.indexOf;
    var arrayPush = Array.prototype.push;
    var arrayPop = Array.prototype.pop;
    var arrayConcat = Array.prototype.concat;
    var getAttr = g.__mb_elem_get_attribute;
    var setAttr = g.__mb_elem_set_attribute;

    // Width × height of one ImageData (64 MiB of bytes — a canvas's own
    // limit, `canvas::MAX_CANVAS_PIXELS`); past it the call throws like
    // Chrome's out-of-memory path (robustness rule).
    var MAX_IMAGE_PIXELS = 16777216;
    var MAX_LONG = 2147483647;

    var FILL = 0, STROKE = 1, CLIP = 2, CLEAR = 2;
    var WIDTH = 0, MITER = 1, DASH_OFFSET = 2, ALPHA = 3, SMOOTH = 4,
        SHADOW_BLUR = 5, SHADOW_X = 6, SHADOW_Y = 7;
    // What `sourceOf` says of an element.
    var NOT_A_SOURCE = 0, NOT_YET = 1, BROKEN = 2, EMPTY = 3;
    var CAP = 0, JOIN = 1, COMPOSITE = 2, ALIGN = 3, BASELINE = 4, DIRECTION = 5;
    var PATH_CLOSE = 0, PATH_MOVE = 1, PATH_LINE = 2, PATH_QUAD = 3, PATH_CUBIC = 4,
        PATH_ARC_TO = 5, PATH_RECT = 6, PATH_ELLIPSE = 7, PATH_ROUND_RECT = 8;

    var contexts = new WeakMapCtor();   // canvas → context
    var byNode = new MapCtor();         // node id → context
    var states = new WeakMapCtor();     // context → { canvas, id, cur, stack, … }
    var gradients = new WeakMapCtor();  // CanvasGradient → handle
    var patterns = new WeakMapCtor();   // CanvasPattern → handle (none: paints nothing)
    var paths = new WeakMapCtor();      // Path2D → handle
    var images = new WeakMapCtor();     // ImageData → { width, height, data }

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }
    function accessor(proto, name, get, set) {
        defineProperty(proto, name, { get: get, set: set, configurable: true, enumerable: true });
    }
    function method(proto, name, fn) {
        if (fn.name !== name) defineProperty(fn, 'name', { value: name, configurable: true });
        defineProperty(proto, name, { value: fn, writable: true, configurable: true, enumerable: true });
    }
    function failed(name, on) {
        return "Failed to execute '" + name + "' on '" + (on || 'CanvasRenderingContext2D') + "': ";
    }
    function need(args, count, name, on) {
        if (args.length < count) {
            throw new TypeErrorCtor(failed(name, on) + count + ' argument' + (count === 1 ? '' : 's') +
                ' required, but only ' + args.length + ' present.');
        }
    }

    // ---- state ---------------------------------------------------------------
    // What the attributes read back. Chrome's defaults. The setters tell the
    // native side what drawing needs of it.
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
            fontStretch: 'normal', fontVariantCaps: 'normal', textRendering: 'auto', lang: 'inherit',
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
    function resetState(st) {
        st.cur = defaultState();
        st.stack = [];
    }
    // The canvas's `width` / `height` was written: the native side has
    // started over, and so does this.
    defineProperty(g, '__mb_canvas_context_reset', { value: function (id) {
        var ctx = apply(mapGet, byNode, [id]);
        if (ctx) resetState(stateOf(ctx));
    } });

    function CanvasRenderingContext2D() { throw new TypeErrorCtor('Illegal constructor'); }
    var ctxProto = CanvasRenderingContext2D.prototype;
    function CanvasGradient() { throw new TypeErrorCtor('Illegal constructor'); }
    method(CanvasGradient.prototype, 'addColorStop', function addColorStop(offset, color) {
        var handle = apply(wmGet, gradients, [this]);
        if (!handle) throw new TypeErrorCtor('Illegal invocation');
        need(arguments, 2, 'addColorStop', 'CanvasGradient');
        var o = NumberCtor(offset);
        color = StringCtor(color);
        if (!isFiniteFn(o)) throw new TypeErrorCtor(failed('addColorStop', 'CanvasGradient') + 'The provided double value is non-finite.');
        if (!(o >= 0 && o <= 1)) throw domError('IndexSizeError', failed('addColorStop', 'CanvasGradient') + 'The provided value (' + o + ') is outside the range (0.0, 1.0).');
        if (!gradientStop(handle, o, color)) throw domError('SyntaxError', failed('addColorStop', 'CanvasGradient') + "The value provided ('" + color + "') could not be parsed as a color.");
    });
    function CanvasPattern() { throw new TypeErrorCtor('Illegal constructor'); }
    method(CanvasPattern.prototype, 'setTransform', function setTransform(transform) {
        if (!(this instanceof CanvasPattern)) throw new TypeErrorCtor('Illegal invocation');
        var handle = apply(wmGet, patterns, [this]), m = matrixInit(transform);
        if (handle && finite(m, 6)) patternMatrix(handle, m[0], m[1], m[2], m[3], m[4], m[5]);
    });
    function TextMetrics() { throw new TypeErrorCtor('Illegal constructor'); }

    accessor(ctxProto, 'canvas', function () { return stateOf(this).canvas; }, undefined);
    method(ctxProto, 'getContextAttributes', function getContextAttributes() {
        var st = stateOf(this);
        return { alpha: st.alpha, colorSpace: 'srgb', colorType: 'unorm8', desynchronized: false, willReadFrequently: st.willReadFrequently };
    });

    // Setters follow the IDL: a style is a gradient / pattern or a string,
    // which is ignored when it isn't a colour; numbers ignore non-finite and
    // out-of-range values, enums unknown keywords.
    function styleProp(name, slot) {
        accessor(ctxProto, name, function () { return stateOf(this).cur[name]; }, function (v) {
            var st = stateOf(this);
            if (v !== null && typeof v === 'object') {
                var gradient = apply(wmGet, gradients, [v]);
                if (gradient) {
                    paintGradient(st.id, slot, gradient);
                    st.cur[name] = v;
                    return;
                }
                if (v instanceof CanvasPattern) {
                    var pattern = apply(wmGet, patterns, [v]);
                    if (pattern) paintPattern(st.id, slot, pattern);
                    else paintColor(st.id, slot, 'transparent');
                    st.cur[name] = v;
                    return;
                }
            }
            v = StringCtor(v);
            // The same colour again (a loop that sets it before each shape).
            if (v === st.cur[name]) return;
            var color = paintColor(st.id, slot, v);
            if (color != null) st.cur[name] = color;
        });
    }
    function stringProp(name) {
        accessor(ctxProto, name, function () { return stateOf(this).cur[name]; }, function (v) {
            stateOf(this).cur[name] = StringCtor(v);
        });
    }
    function numberProp(name, ok, which) {
        accessor(ctxProto, name, function () { return stateOf(this).cur[name]; }, function (v) {
            var st = stateOf(this), n = NumberCtor(v);
            if (!isFiniteFn(n) || !ok(n)) return;
            st.cur[name] = n;
            if (which !== undefined) setNumber(st.id, which, n);
        });
    }
    function enumProp(name, values, which) {
        accessor(ctxProto, name, function () { return stateOf(this).cur[name]; }, function (v) {
            var st = stateOf(this), s = StringCtor(v);
            if (apply(arrayIndexOf, values, [s]) === -1) return;
            st.cur[name] = s;
            if (which !== undefined) setKeyword(st.id, which, s);
        });
    }
    function any() { return true; }
    function positive(n) { return n > 0; }
    function nonNegative(n) { return n >= 0; }
    styleProp('fillStyle', FILL);
    styleProp('strokeStyle', STROKE);
    ['filter', 'lang'].forEach(stringProp);
    accessor(ctxProto, 'font', function () { return stateOf(this).cur.font; }, function (v) {
        var st = stateOf(this);
        v = wellFormed(v);
        // Its own value again: sizes read back in px, so nothing changes.
        if (v === st.cur.font) return;
        var font = setFont(st.id, v);
        if (font != null) st.cur.font = font;
    });
    // Kept in the unit it was written in; em-like ones follow the font.
    var LENGTH = /^[\t\n\f\r ]*([+-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:e[+-]?[0-9]+)?)([a-z]+)[\t\n\f\r ]*$/i;
    var PX = { __proto__: null, px: 1, pt: 4 / 3, pc: 16, 'in': 96, cm: 96 / 2.54, mm: 96 / 25.4, q: 96 / 101.6, rem: 16 };
    var EM = { __proto__: null, em: 1, ex: 0.5, ch: 0.5, ic: 1 };
    function spacingProp(name, word) {
        accessor(ctxProto, name, function () { return stateOf(this).cur[name]; }, function (v) {
            var st = stateOf(this), m = apply(execRe, LENGTH, [StringCtor(v)]);
            if (!m) return;
            var n = NumberCtor(m[1]), unit = apply(toLower, m[2], []);
            if (!isFiniteFn(n) || (PX[unit] === undefined && EM[unit] === undefined)) return;
            st.cur[name] = n + unit;
            setSpacing(st.id, word, n * (PX[unit] || 0), n * (EM[unit] || 0));
        });
    }
    spacingProp('letterSpacing', false);
    spacingProp('wordSpacing', true);
    // These read back but don't change the letters.
    enumProp('fontKerning', ['auto', 'normal', 'none']);
    enumProp('fontStretch', ['ultra-condensed', 'extra-condensed', 'condensed', 'semi-condensed',
        'normal', 'semi-expanded', 'expanded', 'extra-expanded', 'ultra-expanded']);
    enumProp('fontVariantCaps', ['normal', 'small-caps', 'all-small-caps', 'petite-caps',
        'all-petite-caps', 'unicase', 'titling-caps']);
    enumProp('textRendering', ['auto', 'optimizeSpeed', 'optimizeLegibility', 'geometricPrecision']);
    accessor(ctxProto, 'shadowColor', function () { return stateOf(this).cur.shadowColor; }, function (v) {
        var st = stateOf(this), color = setShadowColor(st.id, StringCtor(v));
        if (color != null) st.cur.shadowColor = color;
    });
    numberProp('lineWidth', positive, WIDTH);
    numberProp('miterLimit', positive, MITER);
    numberProp('lineDashOffset', any, DASH_OFFSET);
    numberProp('shadowBlur', nonNegative, SHADOW_BLUR);
    numberProp('shadowOffsetX', any, SHADOW_X);
    numberProp('shadowOffsetY', any, SHADOW_Y);
    numberProp('globalAlpha', function (n) { return n >= 0 && n <= 1; }, ALPHA);
    enumProp('lineCap', ['butt', 'round', 'square'], CAP);
    enumProp('lineJoin', ['round', 'bevel', 'miter'], JOIN);
    enumProp('textAlign', ['start', 'end', 'left', 'right', 'center'], ALIGN);
    enumProp('textBaseline', ['top', 'hanging', 'middle', 'alphabetic', 'ideographic', 'bottom'], BASELINE);
    enumProp('direction', ['ltr', 'rtl', 'inherit'], DIRECTION);
    enumProp('imageSmoothingQuality', ['low', 'medium', 'high']);
    enumProp('globalCompositeOperation', ['source-over', 'source-in', 'source-out',
        'source-atop', 'destination-over', 'destination-in', 'destination-out',
        'destination-atop', 'lighter', 'copy', 'xor', 'multiply', 'screen', 'overlay',
        'darken', 'lighten', 'color-dodge', 'color-burn', 'hard-light', 'soft-light',
        'difference', 'exclusion', 'hue', 'saturation', 'color', 'luminosity', 'clear'], COMPOSITE);
    accessor(ctxProto, 'imageSmoothingEnabled', function () {
        return stateOf(this).cur.imageSmoothingEnabled;
    }, function (v) {
        var st = stateOf(this);
        st.cur.imageSmoothingEnabled = !!v;
        setNumber(st.id, SMOOTH, v ? 1 : 0);
    });

    method(ctxProto, 'save', function () {
        var st = stateOf(this);
        apply(arrayPush, st.stack, [copyState(st.cur)]);
        save(st.id);
    });
    method(ctxProto, 'restore', function () {
        var st = stateOf(this);
        if (!st.stack.length) return;
        st.cur = apply(arrayPop, st.stack, []);
        restore(st.id);
    });
    method(ctxProto, 'reset', function () {
        var st = stateOf(this);
        resetNative(st.id);
        resetState(st);
    });
    method(ctxProto, 'isContextLost', function isContextLost() { stateOf(this); return false; });
    method(ctxProto, 'setLineDash', function setLineDash(segments) {
        var st = stateOf(this), out = [];
        need(arguments, 1, 'setLineDash');
        if (segments === null || typeof segments !== 'object') {
            throw new TypeErrorCtor(failed('setLineDash') + 'The provided value cannot be converted to a sequence.');
        }
        var n = NumberCtor(segments.length) || 0;
        for (var i = 0; i < n; i++) {
            var v = NumberCtor(segments[i]);
            if (!isFiniteFn(v) || v < 0) return;
            apply(arrayPush, out, [v]);
        }
        st.cur.lineDash = out.length % 2 ? apply(arrayConcat, out, [out]) : out;
        setDash(st.id, st.cur.lineDash);
    });
    method(ctxProto, 'getLineDash', function getLineDash() {
        return apply(arraySlice, stateOf(this).cur.lineDash, []);
    });

    // ---- transform -----------------------------------------------------------
    // Calls with a non-finite number do nothing (HTML), here and below.
    function finite(args, count) {
        for (var i = 0; i < count; i++) {
            if (!isFiniteFn(args[i])) return false;
        }
        return true;
    }
    function numbers(args, count, name, on) {
        need(args, count, name, on);
        var out = [];
        for (var i = 0; i < count; i++) out[i] = +args[i];
        return finite(out, count) ? out : null;
    }
    // A `DOMMatrix2DInit`.
    function matrixInit(m) {
        if (m === undefined || m === null) return [1, 0, 0, 1, 0, 0];
        if (typeof m !== 'object' && typeof m !== 'function') {
            throw new TypeErrorCtor("The provided value is not of type 'DOMMatrixInit'.");
        }
        function field(short, long, fallback) {
            var a = m[short], b = m[long];
            if (a !== undefined && b !== undefined && +a !== +b && !(a !== a && b !== b)) {
                throw new TypeErrorCtor("The '" + short + "' property should equal the '" + long + "' property.");
            }
            return a !== undefined ? +a : b !== undefined ? +b : fallback;
        }
        return [field('a', 'm11', 1), field('b', 'm12', 0), field('c', 'm21', 0),
                field('d', 'm22', 1), field('e', 'm41', 0), field('f', 'm42', 0)];
    }
    method(ctxProto, 'setTransform', function setTransform(a, b, c, d, e, f) {
        var st = stateOf(this), m;
        if (arguments.length <= 1) m = matrixInit(a);
        else {
            need(arguments, 6, 'setTransform');
            m = [+a, +b, +c, +d, +e, +f];
        }
        if (finite(m, 6)) setMatrix(st.id, m[0], m[1], m[2], m[3], m[4], m[5]);
    });
    method(ctxProto, 'transform', function transform() {
        var st = stateOf(this), m = numbers(arguments, 6, 'transform');
        if (m) transformBy(st.id, m[0], m[1], m[2], m[3], m[4], m[5]);
    });
    method(ctxProto, 'translate', function translate() {
        var st = stateOf(this), v = numbers(arguments, 2, 'translate');
        if (v) transformBy(st.id, 1, 0, 0, 1, v[0], v[1]);
    });
    method(ctxProto, 'scale', function scale() {
        var st = stateOf(this), v = numbers(arguments, 2, 'scale');
        if (v) transformBy(st.id, v[0], 0, 0, v[1], 0, 0);
    });
    var sin = Math.sin, cos = Math.cos;
    method(ctxProto, 'rotate', function rotate() {
        var st = stateOf(this), v = numbers(arguments, 1, 'rotate');
        if (v) transformBy(st.id, cos(v[0]), sin(v[0]), -sin(v[0]), cos(v[0]), 0, 0);
    });
    method(ctxProto, 'resetTransform', function resetTransform() {
        setMatrix(stateOf(this).id, 1, 0, 0, 1, 0, 0);
    });
    method(ctxProto, 'getTransform', function getTransform() {
        return new DOMMatrixCtor(readMatrix(stateOf(this).id));
    });

    // ---- paths: the context's own and `Path2D` --------------------------------
    function Path2D(path) {
        if (new.target === undefined) {
            throw new TypeErrorCtor("Failed to construct 'Path2D': Please use the 'new' operator.");
        }
        var other = path !== null && typeof path === 'object' ? apply(wmGet, paths, [path]) : undefined;
        apply(wmSet, paths, [this, other ? copyPath(other)
            : path === undefined ? makePath(undefined) : makePath(StringCtor(path))]);
    }
    function pathOf(path) {
        var handle = path !== null && typeof path === 'object' ? apply(wmGet, paths, [path]) : undefined;
        if (!handle) throw new TypeErrorCtor("parameter 1 is not of type 'Path2D'.");
        return handle;
    }
    method(Path2D.prototype, 'addPath', function addPath(path, transform) {
        need(arguments, 1, 'addPath', 'Path2D');
        var to = pathOf(this), from = pathOf(path), m = matrixInit(transform);
        if (finite(m, 6)) appendPath(to, from, m[0], m[1], m[2], m[3], m[4], m[5]);
    });

    // `roundRect`'s radii: a number, a point, or a list of one to four, as
    // CSS `border-radius` spreads them. Null when one isn't finite.
    function cornerRadii(radii, on) {
        var list;
        if (radii === undefined) list = [0];
        else if (radii !== null && typeof radii === 'object' && typeof radii[iteratorSymbol] === 'function') list = arrayFrom(radii);
        else list = [radii];
        if (list.length < 1 || list.length > 4) {
            throw new RangeErrorCtor(failed('roundRect', on) + list.length + ' radii provided. Between one and four radii are necessary.');
        }
        var each = [], ok = true;
        for (var i = 0; i < list.length; i++) {
            var r = list[i], x, y;
            if (r !== null && typeof r === 'object') {
                x = r.x === undefined ? 0 : +r.x;
                y = r.y === undefined ? 0 : +r.y;
            } else x = y = +r;
            if (!isFiniteFn(x) || !isFiniteFn(y)) ok = false;
            else if (x < 0 || y < 0) {
                throw new RangeErrorCtor(failed('roundRect', on) + 'Radius value ' + (x < 0 ? x : y) + ' is negative.');
            }
            each[i] = [x, y];
        }
        if (!ok) return null;
        var tl = each[0], tr = each.length > 1 ? each[1] : tl;
        var br = each.length > 2 ? each[2] : tl, bl = each.length > 3 ? each[3] : tr;
        return [tl[0], tl[1], tr[0], tr[1], br[0], br[1], bl[0], bl[1]];
    }
    function checkRadius(r, name, on) {
        if (r < 0) throw domError('IndexSizeError', failed(name, on) + 'The radius provided (' + r + ') is negative.');
    }

    // The path methods on `proto`; `target(this)` is what `step(target, …)`
    // adds to.
    function pathMethods(proto, on, target, step) {
        method(proto, 'closePath', function closePath() { step(target(this), PATH_CLOSE); });
        method(proto, 'moveTo', function moveTo(x, y) {
            var t = target(this);
            if (arguments.length < 2) need(arguments, 2, 'moveTo', on);
            x = +x; y = +y;
            if (isFiniteFn(x) && isFiniteFn(y)) step(t, PATH_MOVE, x, y);
        });
        method(proto, 'lineTo', function lineTo(x, y) {
            var t = target(this);
            if (arguments.length < 2) need(arguments, 2, 'lineTo', on);
            x = +x; y = +y;
            if (isFiniteFn(x) && isFiniteFn(y)) step(t, PATH_LINE, x, y);
        });
        method(proto, 'quadraticCurveTo', function quadraticCurveTo(cpx, cpy, x, y) {
            var t = target(this), v = numbers(arguments, 4, 'quadraticCurveTo', on);
            if (v) step(t, PATH_QUAD, v[0], v[1], v[2], v[3]);
        });
        method(proto, 'bezierCurveTo', function bezierCurveTo(cp1x, cp1y, cp2x, cp2y, x, y) {
            var t = target(this), v = numbers(arguments, 6, 'bezierCurveTo', on);
            if (v) step(t, PATH_CUBIC, v[0], v[1], v[2], v[3], v[4], v[5]);
        });
        method(proto, 'arcTo', function arcTo(x1, y1, x2, y2, radius) {
            var t = target(this), v = numbers(arguments, 5, 'arcTo', on);
            if (!v) return;
            checkRadius(v[4], 'arcTo', on);
            step(t, PATH_ARC_TO, v[0], v[1], v[2], v[3], v[4]);
        });
        method(proto, 'rect', function rect(x, y, w, h) {
            var t = target(this), v = numbers(arguments, 4, 'rect', on);
            if (v) step(t, PATH_RECT, v[0], v[1], v[2], v[3]);
        });
        method(proto, 'arc', function arc(x, y, radius, startAngle, endAngle, counterclockwise) {
            var t = target(this), v = numbers(arguments, 5, 'arc', on);
            if (!v) return;
            checkRadius(v[2], 'arc', on);
            step(t, PATH_ELLIPSE, v[0], v[1], v[2], v[2], 0, v[3], v[4], counterclockwise ? 1 : 0);
        });
        method(proto, 'ellipse', function ellipse(x, y, radiusX, radiusY, rotation, startAngle, endAngle, counterclockwise) {
            var t = target(this), v = numbers(arguments, 7, 'ellipse', on);
            if (!v) return;
            checkRadius(v[2], 'ellipse', on);
            checkRadius(v[3], 'ellipse', on);
            step(t, PATH_ELLIPSE, v[0], v[1], v[2], v[3], v[4], v[5], v[6], counterclockwise ? 1 : 0);
        });
        method(proto, 'roundRect', function roundRect(x, y, w, h, radii) {
            var t = target(this), v = numbers(arguments, 4, 'roundRect', on);
            var r = cornerRadii(radii, on);
            if (v && r) step(t, PATH_ROUND_RECT, v[0], v[1], v[2], v[3], r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7]);
        });
    }
    pathMethods(ctxProto, 'CanvasRenderingContext2D', function (ctx) { return stateOf(ctx).id; }, step);
    pathMethods(Path2D.prototype, 'Path2D', pathOf, pathStep);
    method(ctxProto, 'beginPath', function () { beginPath(stateOf(this).id); });

    // ---- drawing --------------------------------------------------------------
    function rectMethod(name, op) {
        method(ctxProto, name, function (x, y, w, h) {
            var st = stateOf(this);
            if (arguments.length < 4) need(arguments, 4, name);
            x = +x; y = +y; w = +w; h = +h;
            if (isFiniteFn(x) && isFiniteFn(y) && isFiniteFn(w) && isFiniteFn(h)) drawRect(st.id, op, x, y, w, h);
        });
    }
    rectMethod('fillRect', FILL);
    rectMethod('strokeRect', STROKE);
    rectMethod('clearRect', CLEAR);

    function evenOdd(rule, name) {
        if (rule === undefined) return false;
        rule = StringCtor(rule);
        if (rule !== 'nonzero' && rule !== 'evenodd') {
            throw new TypeErrorCtor(failed(name) + "The provided value '" + rule + "' is not a valid enum value of type CanvasFillRule.");
        }
        return rule === 'evenodd';
    }
    function isObject(v) { return v !== null && typeof v === 'object'; }
    // `fill()`, `fill(rule)`, `fill(path)`, `fill(path, rule)`.
    function areaMethod(name, op) {
        method(ctxProto, name, function (path, rule) {
            var st = stateOf(this);
            if (isObject(path)) draw(st.id, op, pathOf(path), evenOdd(rule, name));
            else draw(st.id, op, undefined, evenOdd(path, name));
        });
    }
    areaMethod('fill', FILL);
    areaMethod('clip', CLIP);
    method(ctxProto, 'stroke', function (path) {
        var st = stateOf(this);
        draw(st.id, STROKE, arguments.length ? pathOf(path) : undefined, false);
    });
    method(ctxProto, 'isPointInPath', function isPointInPath(a, b, c, d) {
        var st = stateOf(this), own = !isObject(a);
        need(arguments, own ? 2 : 3, 'isPointInPath');
        var path = own ? undefined : pathOf(a);
        var x = +(own ? a : b), y = +(own ? b : c), rule = evenOdd(own ? c : d, 'isPointInPath');
        return isFiniteFn(x) && isFiniteFn(y) && hit(st.id, false, path, x, y, rule);
    });
    method(ctxProto, 'isPointInStroke', function isPointInStroke(a, b, c) {
        var st = stateOf(this), own = !isObject(a);
        need(arguments, own ? 2 : 3, 'isPointInStroke');
        var path = own ? undefined : pathOf(a);
        var x = +(own ? a : b), y = +(own ? b : c);
        return isFiniteFn(x) && isFiniteFn(y) && hit(st.id, true, path, x, y, false);
    });
    // The focus ring isn't drawn.
    method(ctxProto, 'drawFocusIfNeeded', function drawFocusIfNeeded() { stateOf(this); });

    // Half a surrogate pair (text cut inside an emoji) can't cross over.
    function wellFormed(v) { return apply(toWellFormed, StringCtor(v), []); }
    function textMethod(name, slot) {
        method(ctxProto, name, function (text, x, y, maxWidth) {
            var st = stateOf(this);
            if (arguments.length < 3) need(arguments, 3, name);
            text = wellFormed(text); x = +x; y = +y;
            if (!isFiniteFn(x) || !isFiniteFn(y)) return;
            if (maxWidth === undefined) drawText(st.id, slot, text, x, y);
            else {
                maxWidth = +maxWidth;
                if (isFiniteFn(maxWidth)) drawText(st.id, slot, text, x, y, maxWidth);
            }
        });
    }
    textMethod('fillText', FILL);
    textMethod('strokeText', STROKE);

    function gradientMethod(name, count, kind) {
        method(ctxProto, name, function () {
            stateOf(this);
            need(arguments, count, name);
            var v = [];
            for (var i = 0; i < count; i++) {
                v[i] = +arguments[i];
                if (!isFiniteFn(v[i])) throw new TypeErrorCtor(failed(name) + 'The provided double value is non-finite.');
            }
            if (kind === 1 && (v[2] < 0 || v[5] < 0)) {
                throw domError('IndexSizeError', failed(name) + 'The r' + (v[2] < 0 ? '0' : '1') + ' provided is less than 0.');
            }
            var gradient = objectCreate(CanvasGradient.prototype);
            apply(wmSet, gradients, [gradient, makeGradient(kind, v[0], v[1], v[2], v[3] || 0, v[4] || 0, v[5] || 0)]);
            return gradient;
        });
    }
    gradientMethod('createLinearGradient', 4, 0);
    gradientMethod('createRadialGradient', 6, 1);
    gradientMethod('createConicGradient', 3, 2);
    // ---- pictures ---------------------------------------------------------------
    // [status, width, height, node id] of an `<img>` or `<canvas>`. The id is
    // read once: a page's object can answer differently the next time.
    function imageSource(source, name) {
        var id = source !== null && typeof source === 'object' ? source._nodeId : undefined;
        var found = typeof id === 'number' ? sourceOf(id) : [NOT_A_SOURCE];
        if (found[0] === NOT_A_SOURCE) {
            throw new TypeErrorCtor(failed(name) + "The provided value is not of type '(CSSImageValue or HTMLCanvasElement or HTMLImageElement or HTMLVideoElement or ImageBitmap or OffscreenCanvas or SVGImageElement or VideoFrame)'.");
        }
        if (found[0] === BROKEN) {
            throw domError('InvalidStateError', failed(name) + "The HTMLImageElement provided is in the 'broken' state.");
        }
        if (found[0] === EMPTY) {
            throw domError('InvalidStateError', failed(name) + 'The image argument is a canvas element with a width or height of 0.');
        }
        found[3] = id;
        return found;
    }
    // (image, dx, dy), (image, dx, dy, dw, dh),
    // (image, sx, sy, sw, sh, dx, dy, dw, dh).
    method(ctxProto, 'drawImage', function drawImage(image) {
        var st = stateOf(this), count = arguments.length;
        need(arguments, 3, 'drawImage');
        if (count !== 3 && count !== 5 && count !== 9) {
            if (count > 9) count = 9;
            else throw new TypeErrorCtor(failed('drawImage') + 'Valid arities are: [3, 5, 9], but ' + count + ' arguments provided.');
        }
        var v = [];
        for (var i = 1; i < count; i++) v[i - 1] = +arguments[i];
        var source = imageSource(image, 'drawImage');
        if (source[0] === NOT_YET || !finite(v, count - 1)) return;
        if (count === 3) v = [0, 0, source[1], source[2], v[0], v[1], source[1], source[2]];
        else if (count === 5) v = [0, 0, source[1], source[2], v[0], v[1], v[2], v[3]];
        drawImageNative(st.id, source[3], v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7]);
    });
    method(ctxProto, 'createPattern', function createPattern(image, repetition) {
        stateOf(this);
        need(arguments, 2, 'createPattern');
        var how = repetition === null ? '' : StringCtor(repetition);
        var source = imageSource(image, 'createPattern');
        if (how === '') how = 'repeat';
        if (how !== 'repeat' && how !== 'repeat-x' && how !== 'repeat-y' && how !== 'no-repeat') {
            throw domError('SyntaxError', failed('createPattern') + "The provided type ('" + how + "') is not one of 'repeat', 'no-repeat', 'repeat-x', or 'repeat-y'.");
        }
        if (source[0] === NOT_YET) return null;
        var pattern = objectCreate(CanvasPattern.prototype);
        var handle = makePattern(source[3], how === 'repeat' || how === 'repeat-x', how === 'repeat' || how === 'repeat-y');
        if (handle) apply(wmSet, patterns, [pattern, handle]);
        return pattern;
    });

    var METRICS = ['width', 'actualBoundingBoxLeft', 'actualBoundingBoxRight',
        'actualBoundingBoxAscent', 'actualBoundingBoxDescent', 'fontBoundingBoxAscent',
        'fontBoundingBoxDescent', 'emHeightAscent', 'emHeightDescent', 'hangingBaseline',
        'alphabeticBaseline', 'ideographicBaseline'];
    method(ctxProto, 'measureText', function measureText(text) {
        var st = stateOf(this);
        need(arguments, 1, 'measureText');
        var v = measureNative(st.id, wellFormed(text)), m = objectCreate(TextMetrics.prototype);
        for (var i = 0; i < 12; i++) m[METRICS[i]] = v[i];
        return m;
    });

    // `data` stays an own property: pages index it in their pixel loops.
    function fillImageData(d, w, h, data) {
        apply(wmSet, images, [d, { width: w, height: h, data: data }]);
        defineProperty(d, 'width', { value: w, enumerable: true });
        defineProperty(d, 'height', { value: h, enumerable: true });
        defineProperty(d, 'data', { value: data, enumerable: true });
        defineProperty(d, 'colorSpace', { value: 'srgb', enumerable: true });
        return d;
    }
    // `data`: the pixels, or none for clear ones.
    function imageData(w, h, data) {
        return fillImageData(objectCreate(ImageData.prototype), w, h,
            data ? new Uint8ClampedArrayCtor(data) : new Uint8ClampedArrayCtor(w * h * 4));
    }
    function checkPixels(w, h) {
        if (w * h > MAX_IMAGE_PIXELS) throw new RangeErrorCtor('Out of memory at ImageData creation');
    }
    var CONSTRUCT = "Failed to construct 'ImageData': ";
    // (width, height), (data, width), (data, width, height).
    function ImageData(a, b, c) {
        if (new.target === undefined) {
            throw new TypeErrorCtor(CONSTRUCT + "Please use the 'new' operator.");
        }
        if (arguments.length < 2) {
            throw new TypeErrorCtor(CONSTRUCT + '2 arguments required, but only ' + arguments.length + ' present.');
        }
        function size(v, which) {
            v = NumberCtor(v) >>> 0;
            if (v === 0) throw domError('IndexSizeError', CONSTRUCT + 'The source ' + which + ' is zero or not a number.');
            return v;
        }
        if (a === null || typeof a !== 'object') {
            var w = size(a, 'width'), h = size(b, 'height');
            checkPixels(w, h);
            fillImageData(this, w, h, new Uint8ClampedArrayCtor(w * h * 4));
            return;
        }
        if (!isClamped(a)) {
            throw new TypeErrorCtor(CONSTRUCT + "parameter 1 is not of type 'Uint8ClampedArray'.");
        }
        var length = a.length;
        if (length === 0 || length % 4) {
            throw domError('InvalidStateError', CONSTRUCT + 'The input data length is not a multiple of 4.');
        }
        var width = size(b, 'width');
        if (length / 4 % width) {
            throw domError('IndexSizeError', CONSTRUCT + 'The input data length is not a multiple of (4 * width).');
        }
        var height = length / 4 / width;
        if (c !== undefined && NumberCtor(c) >>> 0 !== height) {
            throw domError('IndexSizeError', CONSTRUCT + 'The input data length is not equal to (4 * width * height).');
        }
        fillImageData(this, width, height, a);
    }
    function typedGetter(name) {
        return Object.getOwnPropertyDescriptor(Object.getPrototypeOf(Uint8Array.prototype), name).get;
    }
    var typedTag = typedGetter(Symbol.toStringTag), typedBuffer = typedGetter('buffer'),
        typedOffset = typedGetter('byteOffset'), typedLength = typedGetter('byteLength');
    function isClamped(v) { return apply(typedTag, v, []) === 'Uint8ClampedArray'; }

    // A width or height argument (IDL `long`), as a size.
    function side(v, which, name) {
        v = NumberCtor(v);
        if (!isFiniteFn(v)) throw new TypeErrorCtor(failed(name) + 'The provided double value is non-finite.');
        v = mathAbs(mathTrunc(v));
        if (v === 0) throw domError('IndexSizeError', failed(name) + 'The source ' + which + ' is 0.');
        return v;
    }
    function readable(id, what) {
        if (!isClean(id)) throw domError('SecurityError', what);
    }
    method(ctxProto, 'getImageData', function getImageData(sx, sy, sw, sh) {
        var st = stateOf(this);
        need(arguments, 4, 'getImageData');
        var x = +sx, y = +sy;
        if (!isFiniteFn(x) || !isFiniteFn(y)) throw new TypeErrorCtor(failed('getImageData') + 'The provided double value is non-finite.');
        var w = side(sw, 'width', 'getImageData'), h = side(sh, 'height', 'getImageData');
        readable(st.id, failed('getImageData') + 'The canvas has been tainted by cross-origin data.');
        checkPixels(w, h);
        x = mathTrunc(x);
        y = mathTrunc(y);
        if (mathAbs(x) > MAX_LONG || mathAbs(y) > MAX_LONG) throw new TypeErrorCtor(failed('getImageData') + "Value is outside the 'long' value range.");
        // A negative size reaches back from (sx, sy).
        x = x - (+sw < 0 ? w : 0);
        y = y - (+sh < 0 ? h : 0);
        return imageData(w, h, readPixels(st.id, x, y, w, h));
    });
    method(ctxProto, 'putImageData', function putImageData(image, dx, dy, dirtyX, dirtyY, dirtyWidth, dirtyHeight) {
        var st = stateOf(this);
        need(arguments, 3, 'putImageData');
        var d = image !== null && typeof image === 'object' ? apply(wmGet, images, [image]) : undefined;
        if (!d) throw new TypeErrorCtor(failed('putImageData') + "parameter 1 is not of type 'ImageData'.");
        var v = [dx, dy, 0, 0, d.width, d.height];
        if (arguments.length > 3) {
            need(arguments, 7, 'putImageData');
            v = [dx, dy, dirtyX, dirtyY, dirtyWidth, dirtyHeight];
        }
        for (var i = 0; i < 6; i++) {
            v[i] = NumberCtor(v[i]);
            if (!isFiniteFn(v[i])) throw new TypeErrorCtor(failed('putImageData') + 'The provided double value is non-finite.');
            v[i] = v[i] | 0;
        }
        var length = apply(typedLength, d.data, []);
        if (length !== d.width * d.height * 4) {
            throw domError('InvalidStateError', failed('putImageData') + 'The source data has been detached.');
        }
        putPixels(st.id, apply(typedBuffer, d.data, []), apply(typedOffset, d.data, []), length, d.width,
            v[0], v[1], v[2], v[3], v[4], v[5]);
    });
    method(ctxProto, 'createImageData', function createImageData(a, b) {
        stateOf(this);
        need(arguments, 1, 'createImageData');
        var like = a !== null && typeof a === 'object' ? apply(wmGet, images, [a]) : undefined;
        if (!like) need(arguments, 2, 'createImageData');
        var w = like ? like.width : side(a, 'width', 'createImageData');
        var h = like ? like.height : side(b, 'height', 'createImageData');
        checkPixels(w, h);
        return imageData(w, h);
    });
    // As interface objects are: `prototype` fixed, and
    // `Object.prototype.toString` naming the interface (libraries look for
    // `[object CanvasRenderingContext2D]`).
    [CanvasRenderingContext2D, CanvasGradient, CanvasPattern, Path2D, ImageData, TextMetrics].forEach(function (ctor) {
        defineProperty(ctor.prototype, Symbol.toStringTag, { value: ctor.name, configurable: true });
        defineProperty(ctor, 'prototype', { writable: false });
    });
    defineProperty(g, 'CanvasRenderingContext2D', { value: CanvasRenderingContext2D, writable: true, configurable: true });
    defineProperty(g, 'CanvasGradient', { value: CanvasGradient, writable: true, configurable: true });
    defineProperty(g, 'CanvasPattern', { value: CanvasPattern, writable: true, configurable: true });
    defineProperty(g, 'ImageData', { value: ImageData, writable: true, configurable: true });
    defineProperty(g, 'TextMetrics', { value: TextMetrics, writable: true, configurable: true });
    defineProperty(g, 'Path2D', { value: Path2D, writable: true, configurable: true });
    // `WebGLRenderingContext` / `WebGL2RenderingContext` (kakaomap reads the
    // name unguarded): the interfaces exist and `getContext('webgl')` is
    // still `null` — what Chrome does on a machine whose GPU is blocked, so
    // pages take their no-WebGL path.
    ['WebGLRenderingContext', 'WebGL2RenderingContext'].forEach(function (name) {
        if (typeof g[name] === 'function') return;
        var ctor = function () { throw new TypeErrorCtor('Illegal constructor'); };
        try { defineProperty(ctor, 'name', { value: name, configurable: true }); } catch (e) {}
        defineProperty(g, name, { value: ctor, writable: true, configurable: true });
    });

    // ---- <canvas> --------------------------------------------------------------
    var canvasProto = g.HTMLCanvasElement.prototype;
    method(canvasProto, 'getContext', function getContext(contextId, options) {
        need(arguments, 1, 'getContext', 'HTMLCanvasElement');
        if (StringCtor(contextId) !== '2d') return null;
        var ctx = apply(wmGet, contexts, [this]);
        if (!ctx) {
            var asked = options !== null && typeof options === 'object' ? options : {};
            var st = { canvas: this, id: this._nodeId, cur: null, stack: null,
                       alpha: asked.alpha === undefined || !!asked.alpha,
                       willReadFrequently: !!asked.willReadFrequently };
            resetState(st);
            ctx = objectCreate(ctxProto);
            apply(wmSet, states, [ctx, st]);
            apply(wmSet, contexts, [this, ctx]);
            apply(mapSet, byNode, [st.id, ctx]);
            open(st.id, !st.alpha);
        }
        return ctx;
    });
    // PNG unless JPEG is asked for by name (HTML: a type that isn't supported
    // is PNG). JPEG's quality is 0.92 when not given, as Chrome's.
    function isJpeg(type) {
        return type !== undefined && apply(toLower, StringCtor(type), []) === 'image/jpeg';
    }
    function qualityOf(v) { return typeof v === 'number' && v >= 0 && v <= 1 ? v : 0.92; }
    method(canvasProto, 'toDataURL', function toDataURL(type, quality) {
        var id = this._nodeId, jpeg = isJpeg(type);
        readable(id, "Failed to execute 'toDataURL' on 'HTMLCanvasElement': Tainted canvases may not be exported.");
        return dataUrl(id, jpeg, qualityOf(quality));
    });
    var BlobCtor = g.Blob;
    var later = g.setTimeout;
    method(canvasProto, 'toBlob', function toBlob(callback, type, quality) {
        need(arguments, 1, 'toBlob', 'HTMLCanvasElement');
        if (typeof callback !== 'function') {
            throw new TypeErrorCtor("Failed to execute 'toBlob' on 'HTMLCanvasElement': parameter 1 is not of type 'Function'.");
        }
        var id = this._nodeId, jpeg = isJpeg(type);
        readable(id, "Failed to execute 'toBlob' on 'HTMLCanvasElement': Tainted canvases may not be exported.");
        // The pixels as they are now; the callback in a task.
        var bytes = encodeFile(id, jpeg, qualityOf(quality));
        var blob = bytes ? new BlobCtor([bytes], { type: jpeg ? 'image/jpeg' : 'image/png' }) : null;
        later(function () { callback(blob); }, 0);
    });
    // HTML "rules for parsing non-negative integers", the reflected
    // `unsigned long` with a default (`canvas::canvas_size` reads the same).
    var LEADING_INT = /^[\t\n\f\r ]*\+?([0-9]+)/;
    function dimension(name, fallback) {
        accessor(canvasProto, name, function () {
            var raw = getAttr(this._nodeId, name);
            var m = raw == null ? null : apply(execRe, LEADING_INT, [StringCtor(raw)]);
            var n = m ? NumberCtor(m[1]) : fallback;
            return n <= MAX_LONG ? n : fallback;
        }, function (v) {
            // The attribute write starts the context over, for an equal
            // value too (`element.rs`).
            var n = NumberCtor(v) >>> 0;
            setAttr(this._nodeId, name, StringCtor(n <= MAX_LONG ? n : fallback));
        });
    }
    dimension('width', 300);
    dimension('height', 150);
})();
