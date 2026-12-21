// 10th survey prelude (docs/compat-survey10.md "진단"): run with
//   MB_NET_CACHE=… MB_JS_PRELUDE=$PWD/scripts/survey-missing-names.js
// and every `document` / `navigator` / `performance` / `location` /
// `screen` property that page code reads or tests (`'x' in document`)
// and the engine doesn't have is printed once to stderr as
//   [mb-missing] document.visibilityState
// (through the engine's prelude sink, never the console — the probe's
// console.txt and error counts stay as without the prelude)
// — the silent feature tests that send a page down another path.
// Diagnostic only: the reads still answer `undefined` / `false` as before.
//
// How: a Proxy goes into each object's prototype chain right above the
// object, so a name the object and its real prototypes lack reaches the
// proxy's `has` / `get`; `getPrototypeOf` answers the real prototype, so
// `instanceof` still holds. The global object is not watched: in QuickJS
// any proxy in its chain makes an unknown bare identifier read
// `undefined` instead of throwing a ReferenceError, which would change
// the page. Missing globals show as ReferenceErrors in the console, and
// `apis10.txt` lists the names scripts mention. Symbols and names starting
// with `__mb` are not logged; at most 2,000 names.
(function () {
    var sink = globalThis.__mb_survey_stderr;
    if (typeof sink !== 'function') return;
    var has = Reflect.has;
    var get = Reflect.get;
    var getProto = Object.getPrototypeOf;
    var setProto = Object.setPrototypeOf;
    var seen = Object.create(null);
    var count = 0;
    function note(owner, key) {
        if (typeof key !== 'string' || key.slice(0, 4) === '__mb') return;
        var name = owner + '.' + key;
        if (seen[name] || count >= 2000) return;
        seen[name] = true;
        count++;
        sink('[mb-missing] ' + name);
    }
    function watch(object, owner) {
        if (!object) return;
        var proto = getProto(object);
        if (!proto) return;
        var proxy = new Proxy(proto, {
            getPrototypeOf: function (target) { return target; },
            has: function (target, key) {
                var found = has(target, key);
                if (!found) note(owner, key);
                return found;
            },
            get: function (target, key, receiver) {
                if (!has(target, key)) note(owner, key);
                return get(target, key, receiver);
            },
        });
        try {
            setProto(object, proxy);
        } catch (e) {
            sink('[mb-missing] (cannot watch ' + owner + ': ' + e + ')');
        }
    }
    watch(globalThis.document, 'document');
    watch(globalThis.navigator, 'navigator');
    watch(globalThis.performance, 'performance');
    watch(globalThis.location, 'location');
    watch(globalThis.screen, 'screen');
})();
