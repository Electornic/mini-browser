
(function () {
    var g = globalThis;
    function take(name) { var f = g[name]; delete g[name]; return f; }
    var openHook = take('__mb_window_open');
    var isOpen = take('__mb_window_is_open');
    var isBlank = take('__mb_window_is_blank');
    var act = take('__mb_window_act');
    var ownName = take('__mb_window_name'), rename = take('__mb_window_rename');
    var openerOf = take('__mb_window_opener'), disown = take('__mb_window_disown');
    var isClosed = take('__mb_window_is_closed'), closeOwn = take('__mb_window_close');
    var post = take('__mb_window_post');
    // Records the address for the console and answers `null`.
    var refuse = g.open;
    var StringCtor = String, ErrorCtor = Error, number = parseInt;
    var getAttribute = g.__mb_elem_get_attribute;
    var create = Object.create, defineProperty = Object.defineProperty;
    var apply = Reflect.apply;
    var split = StringCtor.prototype.split, lower = StringCtor.prototype.toLowerCase;
    var indexOf = StringCtor.prototype.indexOf, slice = StringCtor.prototype.slice;
    var trim = StringCtor.prototype.trim, wellFormed = StringCtor.prototype.toWellFormed;
    var shift = Array.prototype.shift, push = Array.prototype.push, join = Array.prototype.join;
    var getElements = g.document.getElementsByTagName;
    var frameWindow = Object.getOwnPropertyDescriptor(
        g.HTMLIFrameElement.prototype, 'contentWindow').get;
    var TypeErrorCtor = TypeError, URLCtor = g.URL, clone = g.structuredClone;
    var Channel = g.MessageChannel, PortCtor = g.MessagePort;
    var tellPort = PortCtor.prototype.postMessage;
    var setOnMessage = Object.getOwnPropertyDescriptor(PortCtor.prototype, 'onmessage').set;
    var messageEvent = g.MessageEvent.prototype;
    var isArray = Array.isArray, keysOf = Object.keys, quote = JSON.stringify, parse = JSON.parse;
    var protoOf = Object.getPrototypeOf, objectProto = Object.prototype;
    var consoleObj = g.console, consoleWarn = consoleObj.warn;
    var dispatchGlobal = g.__mb_dispatch_global;
    var place = g.location;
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

    function domError(name, code, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        err.code = code;
        return err;
    }

    function securityError() {
        return domError('SecurityError', 18,
            'Blocked a page from reading the address of another window.');
    }

    function warn(message) { apply(consoleWarn, consoleObj, [message]); }

    // ---- postMessage -----------------------------------------------------
    // A window's script runs in a runtime of its own, so what goes to another
    // goes as JSON: what that has no way to write down is refused, not
    // changed. (`structuredClone` had its say: these are plain values.) It ends
    // at the most there may be, as a value that holds another twice, and that
    // one the next, has no end worth waiting for. (Letters: the host counts the
    // bytes, which are no fewer.)
    var UNCARRIED = {}, TOO_LONG = {}, MOST = 1 << 20;
    var out = [], room = 0;
    function write(text) {
        if ((room -= text.length) < 0) throw TOO_LONG;
        out[out.length] = text;
    }
    function toJson(value) {
        out = [];
        room = MOST;
        try {
            writeJson(value, null);
            return apply(join, out, ['']);
        } finally { out = []; }
    }
    function writeJson(value, within) {
        var kind = typeof value;
        if (value === null || kind === 'boolean') return write('' + value);
        // (`NaN` and the like, as in JSON.)
        if (kind === 'number') return write(value - value === 0 ? '' + value : 'null');
        if (kind === 'string') {
            if (value.length > room) throw TOO_LONG;
            return write(quote(value));
        }
        if (kind !== 'object') throw UNCARRIED;
        for (var up = within; up; up = up.up) if (up.value === value) throw UNCARRIED;
        var inside = { value: value, up: within };
        if (isArray(value)) {
            write('[');
            for (var i = 0; i < value.length; i++) {
                if (i) write(',');
                if (value[i] === undefined) write('null');
                else writeJson(value[i], inside);
            }
            return write(']');
        }
        if (protoOf(value) !== objectProto) throw UNCARRIED;
        var keys = keysOf(value), any = false;
        write('{');
        for (var j = 0; j < keys.length; j++) {
            var one = value[keys[j]];
            // (Not in it, but it was looked at.)
            if (one === undefined) { room--; continue; }
            if (keys[j].length > room) throw TOO_LONG;
            write((any ? ',' : '') + quote(keys[j]) + ':');
            writeJson(one, inside);
            any = true;
        }
        write('}');
    }

    // The arguments of `postMessage`: what is said, and to which origin.
    function letter(args) {
        if (args.length < 1) {
            throw new TypeErrorCtor("Failed to execute 'postMessage' on 'Window': 1 argument required, but only 0 present.");
        }
        var target = args[1], transfer = args[2];
        if (target === undefined || target === null || typeof target === 'object') {
            transfer = target ? target.transfer : undefined;
            target = target ? target.targetOrigin : undefined;
            if (target === undefined) target = '/';
        }
        target = StringCtor(target);
        if (target !== '*' && target !== '/') {
            try { target = new URLCtor(target).origin; } catch (e) {
                throw domError('SyntaxError', 12, "Failed to execute 'postMessage' on 'Window': Invalid target origin '" +
                    target + "' in a call to 'postMessage'.");
            }
        }
        return {
            data: clone(args[0], { transfer: transfer }),
            target: target,
            moves: transfer && transfer.length ? transfer : null,
        };
    }

    var NOT_SENT = ['', 'it is over 1 MB', '100 others wait for that window'];
    function send(id, args) {
        var said = letter(args), why;
        try {
            if (said.moves) throw UNCARRIED;
            var json = said.data === undefined ? '' : toJson(said.data);
            why = NOT_SENT[post(id, said.target, json)];
        } catch (e) {
            if (e !== UNCARRIED && e !== TOO_LONG) throw e;
            why = e === TOO_LONG ? NOT_SENT[1] : 'it holds more than JSON can';
        }
        if (why) warn('A message to another window was not sent: ' + why + '.');
    }

    // What another window said is here.
    g.__mb_window_message = function (from, origin, json) {
        hear(json === '' ? undefined : parse(json), origin, standIn(from), []);
    };

    // (Pages log the event as JSON, which a window has no end in.)
    function toJSON() { return { isTrusted: true }; }
    function hear(data, origin, source, ports) {
        dispatchGlobal('window', 'message',
            { data: data, origin: origin, source: source, lastEventId: '', ports: ports },
            messageEvent, toJSON);
    }

    // A page tells itself something, mostly to go on in a task of its own.
    // That is what a channel's two ends do. (Ports go along as they are: there
    // is only this runtime.)
    var channel = null, waiting = [];
    function toSelf(args) {
        var said = letter(args);
        var own = place.origin || 'null';
        if (said.target !== '*' && said.target !== '/' && said.target !== own) {
            warn('A message for ' + said.target + ' was dropped: ' + own + ' is there.');
            return;
        }
        var ports = [];
        for (var i = 0; said.moves && i < said.moves.length; i++) {
            if (said.moves[i] instanceof PortCtor) apply(push, ports, [said.moves[i]]);
        }
        if (channel === null) {
            channel = new Channel();
            apply(setOnMessage, channel.port2, [function () {
                var next = apply(shift, waiting, []);
                hear(next.data, own, g, next.ports);
            }]);
        }
        apply(push, waiting, [{ data: said.data, ports: ports }]);
        apply(tellPort, channel.port1, [null]);
    }

    function method(target, name, value) {
        defineProperty(target, name, {
            value: value, enumerable: true, configurable: true, writable: true,
        });
    }

    // What a page holds of another window: enough to open it blank and send
    // it on, to bring it back and to close it, and to tell it something. What
    // it shows can't be read. The page that opened this one is not to be sent
    // elsewhere: its person would take what comes for that page.
    function standIn(id) {
        if (known[id]) return known[id];
        var w = create(null);
        function go(url) {
            if (!act(id, GO, '' + url)) stays();
        }
        function stays() {
            warn('Blocked a page from changing the address of a window it did not open.');
        }
        // (Blank, it is its opener's: pages look whether there is something
        // in it already.)
        function address() {
            if (isBlank(id)) return 'about:blank';
            throw securityError();
        }
        var location = create(null);
        method(location, 'assign', go);
        method(location, 'replace', go);
        method(location, 'reload', function () { if (openerOf() === id) stays(); });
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
        method(w, 'postMessage', function () { send(id, arguments); });
        var idle = ['blur', 'moveTo', 'moveBy', 'resizeTo', 'resizeBy',
            'scrollTo', 'scrollBy', 'addEventListener', 'removeEventListener'];
        for (var j = 0; j < idle.length; j++) method(w, idle[j], function () {});
        // (`w.opener = null` is how pages cut the tie.)
        var tie = openerOf() === id ? null : g;
        defineProperty(w, 'opener', {
            get: function () { return tie; },
            set: function (value) {
                tie = value;
                if (value === null) disown(id);
            },
            enumerable: true, configurable: true,
        });
        var itself = ['window', 'self', 'top', 'parent', 'frames'];
        for (var i = 0; i < itself.length; i++) method(w, itself[i], w);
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

    // ---- the page's own window -------------------------------------------
    method(g, 'postMessage', function postMessage() { toSelf(arguments); });
    method(g, 'close', function close() {
        if (!closeOwn()) warn('Scripts may close only the windows that were opened by them.');
    });
    defineProperty(g, 'closed', { get: isClosed, enumerable: true, configurable: true });
    defineProperty(g, 'name', {
        get: ownName, set: function (value) { rename(apply(wellFormed, StringCtor(value), [])); },
        enumerable: true, configurable: true,
    });
    defineProperty(g, 'opener', {
        get: function () {
            var id = openerOf();
            return id ? standIn(id) : null;
        },
        // (Set to anything else it is a variable like any other.)
        set: function (value) {
            if (value === null) disown(0);
            else method(g, 'opener', value);
        },
        enumerable: true, configurable: true,
    });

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
