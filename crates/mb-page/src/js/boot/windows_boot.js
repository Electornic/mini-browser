
(function () {
    var g = globalThis;
    function take(name) { var f = g[name]; delete g[name]; return f; }
    var openHook = take('__mb_window_open');
    var isOpen = take('__mb_window_is_open');
    var isBlank = take('__mb_window_is_blank');
    var act = take('__mb_window_act');
    // Records the address for the console and answers `null`.
    var refuse = g.open;
    var StringCtor = String, ErrorCtor = Error, number = parseInt;
    var getAttribute = g.__mb_elem_get_attribute;
    var create = Object.create, defineProperty = Object.defineProperty;
    var apply = Reflect.apply;
    var split = StringCtor.prototype.split, lower = StringCtor.prototype.toLowerCase;
    var indexOf = StringCtor.prototype.indexOf, slice = StringCtor.prototype.slice;
    var trim = StringCtor.prototype.trim;
    var getElements = g.document.getElementsByTagName;
    var frameWindow = Object.getOwnPropertyDescriptor(
        g.HTMLIFrameElement.prototype, 'contentWindow').get;
    var REFUSED = -1, THIS_PAGE = -2, A_FRAME = -3;
    var CLOSE = 0, FOCUS = 1, GO = 2;
    var known = create(null);

    // HTML's "tokenize the features argument", as far as `noopener` needs.
    function wants(features, name) {
        var parts = apply(split, features, [/[\s,]+/]);
        for (var i = 0; i < parts.length; i++) {
            var part = apply(lower, parts[i], []);
            var at = apply(indexOf, part, ['=']);
            var key = at < 0 ? part : apply(slice, part, [0, at]);
            if (key !== name) continue;
            var value = at < 0 ? '' : apply(slice, part, [at + 1]);
            return value === '' || value === 'yes' || value === 'true' || number(value, 10) > 0 ||
                number(value, 10) < 0;
        }
        return false;
    }

    function securityError() {
        var err = new ErrorCtor('SecurityError: Blocked a page from reading the address of another window.');
        err.name = 'SecurityError';
        err.code = 18;
        return err;
    }

    function method(target, name, value) {
        defineProperty(target, name, {
            value: value, enumerable: true, configurable: true, writable: true,
        });
    }

    // What a page holds of another window: enough to open it blank and send
    // it on, to bring it back and to close it. What it shows can't be read.
    function standIn(id) {
        if (known[id]) return known[id];
        var w = create(null);
        function go(url) { act(id, GO, '' + url); }
        // (Blank, it is its opener's: pages look whether there is something
        // in it already.)
        function address() {
            if (isBlank(id)) return 'about:blank';
            throw securityError();
        }
        var location = create(null);
        method(location, 'assign', go);
        method(location, 'replace', go);
        method(location, 'reload', function () {});
        method(location, 'toString', address);
        defineProperty(location, 'href', {
            get: address, set: go, enumerable: true,
        });
        defineProperty(w, 'location', {
            get: function () { return location; }, set: go, enumerable: true,
        });
        defineProperty(w, 'closed', { get: function () { return !isOpen(id); }, enumerable: true });
        method(w, 'close', function () { act(id, CLOSE, ''); });
        method(w, 'focus', function () { act(id, FOCUS, ''); });
        // (A tab has no place or size to change; pages do it all the same.)
        var idle = ['blur', 'postMessage', 'moveTo', 'moveBy', 'resizeTo', 'resizeBy',
            'scrollTo', 'scrollBy', 'addEventListener', 'removeEventListener'];
        for (var j = 0; j < idle.length; j++) method(w, idle[j], function () {});
        // (`w.opener = null` is how pages cut the tie.)
        method(w, 'opener', g);
        var self = ['window', 'self', 'top', 'parent', 'frames'];
        for (var i = 0; i < self.length; i++) method(w, self[i], w);
        method(w, 'length', 0);
        method(w, 'toString', function () { return '[object Window]'; });
        known[id] = w;
        return w;
    }

    // The same for a frame inside a frame: its element is in no document of
    // this page's.
    function innerFrame(name) {
        var w = create(null);
        function go(url) { openHook('' + url, name, true); }
        defineProperty(w, 'location', { set: go, enumerable: true });
        method(w, 'closed', false);
        method(w, 'postMessage', function () {});
        method(w, 'focus', function () {});
        method(w, 'close', function () {});
        return w;
    }

    g.open = function (url, name, features) {
        url = url === undefined ? '' : StringCtor(url);
        name = name === undefined ? '_blank' : apply(trim, StringCtor(name), []);
        features = features === undefined || features === null ? '' : StringCtor(features);
        var apart = wants(features, 'noopener') || wants(features, 'noreferrer');
        var answer = openHook(url, name, apart);
        if (answer > 0) return standIn(answer);
        if (answer === REFUSED) return refuse(url);
        if (answer === THIS_PAGE) return g;
        if (answer === A_FRAME) {
            var frames = apply(getElements, g.document, ['iframe']);
            for (var i = 0; i < frames.length; i++) {
                if (getAttribute(frames[i]._nodeId, 'name') === name) {
                    return apply(frameWindow, frames[i], []);
                }
            }
            return innerFrame(name);
        }
        return null;
    };
})();
