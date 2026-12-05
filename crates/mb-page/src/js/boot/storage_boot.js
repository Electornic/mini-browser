
(function () {
    function makeStorage() {
        var entries = []; // [[key, value], ...] preserves insertion order.
        var find = function (k) {
            for (var i = 0; i < entries.length; i++) {
                if (entries[i][0] === k) return i;
            }
            return -1;
        };
        var store = {
            getItem: function (k) {
                var i = find(String(k));
                return i < 0 ? null : entries[i][1];
            },
            setItem: function (k, v) {
                var key = String(k);
                var val = String(v);
                var i = find(key);
                if (i < 0) {
                    entries.push([key, val]);
                } else {
                    entries[i][1] = val;
                }
            },
            removeItem: function (k) {
                var i = find(String(k));
                if (i >= 0) entries.splice(i, 1);
            },
            clear: function () { entries.length = 0; },
            key: function (idx) {
                idx = +idx | 0;
                if (idx < 0 || idx >= entries.length) return null;
                return entries[idx][0];
            },
        };
        Object.defineProperty(store, 'length', {
            get: function () { return entries.length; },
            configurable: true, enumerable: true,
        });
        return store;
    }
    globalThis.localStorage = makeStorage();
    globalThis.sessionStorage = makeStorage();
})();
