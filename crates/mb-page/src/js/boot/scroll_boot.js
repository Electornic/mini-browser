
(function () {
    var g = globalThis;
    function take(name) { var f = g[name]; delete g[name]; return f; }
    var getScroll = take('__mb_scroll_get');
    var setScroll = take('__mb_scroll_set');
    var scrollSize = take('__mb_scroll_size');
    var intoView = take('__mb_scroll_into_view');
    var boxMetrics = g.__mb_elem_box_metrics;
    var elemProto = g.HTMLElement.prototype;
    var defineProperty = Object.defineProperty;
    var doc = g.document;
    var NumberCtor = Number;
    var NaNValue = NaN;

    function num(v) {
        var n = NumberCtor(v);
        return n;
    }
    // `scrollTo(x, y)` / `scrollTo({left, top})`: the new offsets (NaN =
    // keep that axis).
    function target(args, base) {
        var x = NaNValue, y = NaNValue;
        if (args.length === 1 && args[0] !== null && typeof args[0] === 'object') {
            if (args[0].left !== undefined) x = num(args[0].left) + base[0];
            if (args[0].top !== undefined) y = num(args[0].top) + base[1];
        } else if (args.length >= 2) {
            x = num(args[0]) + base[0];
            y = num(args[1]) + base[1];
        }
        return [x, y];
    }
    function scrollFn(relative, idOf) {
        return function () {
            var id = idOf(this);
            var base = relative ? getScroll(id) : [0, 0];
            var t = target(arguments, base);
            setScroll(id, t[0], t[1]);
        };
    }
    var elemId = function (el) { return el._nodeId; };
    var pageId = function () { return -1; };

    function axisProp(name, index) {
        defineProperty(elemProto, name, {
            get: function () { return getScroll(this._nodeId)[index]; },
            set: function (v) {
                var n = num(v);
                if (index === 0) setScroll(this._nodeId, n, NaNValue);
                else setScroll(this._nodeId, NaNValue, n);
            },
            configurable: true, enumerable: true,
        });
    }
    axisProp('scrollLeft', 0);
    axisProp('scrollTop', 1);
    function sizeProp(name, index, fallback) {
        defineProperty(elemProto, name, {
            get: function () {
                var s = scrollSize(this._nodeId);
                if (s) return Math.round(s[index]);
                var m = boxMetrics(this._nodeId);
                return m ? Math.round(m[fallback]) : 0;
            },
            configurable: true, enumerable: true,
        });
    }
    // Not a scroll container: its client size (content overflow of a box
    // that doesn't scroll isn't measured — an approximation).
    sizeProp('scrollWidth', 0, 4);
    sizeProp('scrollHeight', 1, 5);
    // The root's client size is the viewport's (CSSOM View).
    defineProperty(elemProto, 'clientWidth', {
        get: function () {
            var s = scrollSize(this._nodeId);
            var m = boxMetrics(this._nodeId);
            if (s && s[4]) return Math.round(s[2]);
            return m ? Math.round(m[4]) : 0;
        },
        configurable: true, enumerable: true,
    });
    defineProperty(elemProto, 'clientHeight', {
        get: function () {
            var s = scrollSize(this._nodeId);
            var m = boxMetrics(this._nodeId);
            if (s && s[4]) return Math.round(s[3]);
            return m ? Math.round(m[5]) : 0;
        },
        configurable: true, enumerable: true,
    });
    elemProto.scrollTo = scrollFn(false, elemId);
    elemProto.scroll = elemProto.scrollTo;
    elemProto.scrollBy = scrollFn(true, elemId);
    var BLOCKS = { start: 0, center: 1, end: 2, nearest: 3 };
    elemProto.scrollIntoView = function (arg) {
        var block = 0;
        if (arg === false) block = 2;
        else if (arg !== null && typeof arg === 'object' && arg.block !== undefined) {
            var b = BLOCKS[String(arg.block)];
            if (b !== undefined) block = b;
        }
        intoView(this._nodeId, block);
    };
    // Chrome's spelling (WebKit): if needed, centred.
    elemProto.scrollIntoViewIfNeeded = function (center) {
        intoView(this._nodeId, center === false ? 3 : 1);
    };

    function pageGetter(index) {
        return { get: function () { return getScroll(-1)[index]; }, configurable: true, enumerable: true };
    }
    defineProperty(g, 'scrollX', pageGetter(0));
    defineProperty(g, 'scrollY', pageGetter(1));
    defineProperty(g, 'pageXOffset', pageGetter(0));
    defineProperty(g, 'pageYOffset', pageGetter(1));
    g.scrollTo = scrollFn(false, pageId);
    g.scroll = g.scrollTo;
    g.scrollBy = scrollFn(true, pageId);
    defineProperty(doc, 'scrollingElement', {
        get: function () { return doc.documentElement; },
        configurable: true, enumerable: true,
    });
})();
