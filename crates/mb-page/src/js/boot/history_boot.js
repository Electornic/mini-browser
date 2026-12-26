
(function () {
    var takeScroll = globalThis.__mb_scroll_keep;
    var returnScroll = globalThis.__mb_scroll_return;
    delete globalThis.__mb_scroll_keep;
    delete globalThis.__mb_scroll_return;

    // entries[index] is the current entry. Each: { state, url, scroll }
    // (`scroll`: where the page and its boxes were when it was left).
    var entries = [{ state: null, url: null }];
    var index = 0;

    var history = {};
    Object.defineProperty(history, 'length', {
        get: function () { return entries.length; },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(history, 'state', {
        get: function () { return entries[index].state; },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(history, 'scrollRestoration', {
        value: 'auto', writable: true, configurable: true, enumerable: true,
    });

    function normState(s) { return s === undefined ? null : s; }
    function hashOf(href) { var i = href.indexOf('#'); return i < 0 ? '' : href.slice(i); }
    function withoutHash(href) { var i = href.indexOf('#'); return i < 0 ? href : href.slice(0, i); }

    // Resolve + write the location buffer, or throw like browsers do when
    // a same-document entry would change the origin.
    function moveTo(url, method) {
        var resolved = globalThis.__mb_loc_set(String(url));
        if (resolved === '') {
            var err = new Error("Failed to execute '" + method + "' on 'History': " +
                "a history state object with URL '" + url + "' cannot be created " +
                "in a document with a different origin.");
            err.name = 'SecurityError';
            throw err;
        }
        return resolved;
    }

    // The first entry's URL is bound after this module boots (the host
    // calls set_location_url post-construction), so capture the live href
    // onto the current entry before leaving it — otherwise back() to
    // entry 0 would have no URL to restore.
    function bindCurrentUrl() {
        if (entries[index].url == null) entries[index].url = globalThis.location.href;
    }

    function keepScroll() { entries[index].scroll = takeScroll(); }

    function push(state, resolved) {
        // Drop any forward entries, then append.
        entries.length = index + 1;
        entries.push({ state: normState(state), url: resolved });
        index = entries.length - 1;
    }

    history.pushState = function (state, title, url) {
        bindCurrentUrl();
        keepScroll();
        var resolved = (url == null) ? globalThis.location.href : moveTo(url, 'pushState');
        push(state, resolved);
    };

    history.replaceState = function (state, title, url) {
        var resolved = (url == null) ? globalThis.location.href : moveTo(url, 'replaceState');
        entries[index] = { state: normState(state), url: resolved };
    };

    // What is left of a navigation after popstate: the host (or a promise,
    // when a script called) does it once the promises of the handlers have
    // run, so that a view they draw is there.
    var arrival = null;
    function arrive() {
        var run = arrival;
        arrival = null;
        if (run) run();
    }
    var then = Promise.prototype.then;
    var done = Promise.resolve();

    // Returns whether it moved. Traversing between entries of one address
    // up to the fragment also returns to where the page was scrolled, and
    // fires hashchange when the fragment differs (after popstate, as
    // browsers do). An app's own entries (another path) show another view,
    // whose place only it knows.
    function go(delta) {
        delta = delta | 0;
        if (delta === 0) return false;
        arrive();
        var target = index + delta;
        if (target < 0 || target >= entries.length) return false;
        bindCurrentUrl();
        keepScroll();
        var from = globalThis.location.href;
        index = target;
        var entry = entries[index];
        // (Now: a popstate handler may replace the entry it is on.)
        var scroll = entry.scroll;
        if (entry.url != null) globalThis.__mb_loc_set(entry.url);
        var to = globalThis.location.href;
        if (withoutHash(from) === withoutHash(to)) {
            arrival = function () {
                if (scroll && index === target && history.scrollRestoration !== 'manual') {
                    returnScroll(scroll);
                }
                if (hashOf(from) !== hashOf(to)) {
                    globalThis.__mb_dispatch_global('window', 'hashchange', { oldURL: from, newURL: to });
                }
            };
        }
        globalThis.__mb_dispatch_global('window', 'popstate', { state: entry.state });
        return true;
    }
    function goAndArrive(delta) {
        if (!go(delta)) return;
        var mine = arrival;
        then.call(done, function () { if (arrival === mine) arrive(); });
    }
    history.go = function (delta) { goAndArrive(delta); };
    history.back = function () { goAndArrive(-1); };
    history.forward = function () { goAndArrive(1); };

    globalThis.history = history;

    // Host hooks (BrowserState): the chrome's back/forward walk these
    // same-document entries before leaving the document, and a link to
    // `#fragment` of the current document becomes a new entry here
    // instead of a reload.
    function hostHook(name, fn) {
        Object.defineProperty(globalThis, name, { value: fn, enumerable: false });
    }
    hostHook('__mb_history_traverse', go);
    hostHook('__mb_history_keep_scroll', keepScroll);
    hostHook('__mb_history_can_traverse', function (delta) {
        var target = index + (delta | 0);
        return delta !== 0 && target >= 0 && target < entries.length;
    });
    // The host scrolls to the place before the arrival, on what a popstate
    // handler drew.
    hostHook('__mb_fragment_navigate', function (href) {
        arrive();
        bindCurrentUrl();
        var from = globalThis.location.href;
        var to = globalThis.__mb_loc_set(String(href));
        if (to === '') return;
        // (The same link again: the entry it made is the one it is on.)
        if (to === from) {
            entries[index] = { state: null, url: to };
        } else {
            push(null, to);
            arrival = function () {
                globalThis.__mb_dispatch_global('window', 'hashchange', { oldURL: from, newURL: to });
            };
        }
        globalThis.__mb_dispatch_global('window', 'popstate', { state: null });
    });
    hostHook('__mb_history_arrive', arrive);
})();
