
(function () {
    var apply = Reflect.apply;
    var defineProperty = Object.defineProperty;
    var keys = Object.keys;
    var push = Array.prototype.push;
    var splice = Array.prototype.splice;
    var iteratorSymbol = Symbol.iterator;
    var StringCtor = String;
    var TypeErrorCtor = TypeError;
    var parse = globalThis.__mb_url_parse;
    var setPart = globalThis.__mb_url_set;
    var formParse = globalThis.__mb_form_parse;
    var formSerialize = globalThis.__mb_form_serialize;
    delete globalThis.__mb_url_parse;
    delete globalThis.__mb_url_set;
    delete globalThis.__mb_form_parse;
    delete globalThis.__mb_form_serialize;

    var HREF = 0, ORIGIN = 1, PROTOCOL = 2, USERNAME = 3, PASSWORD = 4, HOST = 5,
        HOSTNAME = 6, PORT = 7, PATHNAME = 8, SEARCH = 9, HASH = 10;

    function hide(obj, name, value) {
        defineProperty(obj, name, { value: value, writable: true, configurable: true, enumerable: false });
    }

    // ---- URLSearchParams ----------------------------------------------
    function pairsFromQuery(query) {
        if (query.charAt(0) === '?') query = query.slice(1);
        var flat = formParse(query), out = [];
        for (var i = 0; i + 1 < flat.length; i += 2) apply(push, out, [[flat[i], flat[i + 1]]]);
        return out;
    }
    function serialize(list) {
        var flat = [];
        for (var i = 0; i < list.length; i++) apply(push, flat, [list[i][0], list[i][1]]);
        return formSerialize(flat);
    }
    // A params object attached to a URL writes the URL's query back.
    function update(params) {
        var url = params.__url;
        if (!url) return;
        var s = serialize(params.__list);
        var next = setPart(url.__parts[HREF], 'search', s);
        if (next) url.__parts = next;
    }

    function URLSearchParams(init) {
        if (!(this instanceof URLSearchParams)) {
            throw new TypeErrorCtor("Failed to construct 'URLSearchParams': use 'new'");
        }
        var list = [];
        if (init === undefined || init === null) {
            // empty
        } else if (init instanceof URLSearchParams) {
            for (var i = 0; i < init.__list.length; i++) apply(push, list, [[init.__list[i][0], init.__list[i][1]]]);
        } else if (typeof init === 'object' && typeof init[iteratorSymbol] === 'function') {
            for (var pair of init) {
                var p = [];
                for (var item of pair) apply(push, p, [item]);
                if (p.length !== 2) {
                    throw new TypeErrorCtor("Failed to construct 'URLSearchParams': each pair needs 2 items");
                }
                apply(push, list, [[StringCtor(p[0]), StringCtor(p[1])]]);
            }
        } else if (typeof init === 'object') {
            var ks = keys(init);
            for (var k = 0; k < ks.length; k++) apply(push, list, [[ks[k], StringCtor(init[ks[k]])]]);
        } else {
            list = pairsFromQuery(StringCtor(init));
        }
        hide(this, '__list', list);
        hide(this, '__url', null);
    }
    var usp = URLSearchParams.prototype;
    usp.append = function (name, value) {
        apply(push, this.__list, [[StringCtor(name), StringCtor(value)]]);
        update(this);
    };
    usp['delete'] = function (name, value) {
        name = StringCtor(name);
        var byValue = arguments.length > 1 && value !== undefined;
        var v = byValue ? StringCtor(value) : null;
        var list = this.__list;
        for (var i = list.length - 1; i >= 0; i--) {
            if (list[i][0] === name && (!byValue || list[i][1] === v)) apply(splice, list, [i, 1]);
        }
        update(this);
    };
    usp.get = function (name) {
        name = StringCtor(name);
        for (var i = 0; i < this.__list.length; i++) if (this.__list[i][0] === name) return this.__list[i][1];
        return null;
    };
    usp.getAll = function (name) {
        name = StringCtor(name);
        var out = [];
        for (var i = 0; i < this.__list.length; i++) if (this.__list[i][0] === name) apply(push, out, [this.__list[i][1]]);
        return out;
    };
    usp.has = function (name, value) {
        name = StringCtor(name);
        var byValue = arguments.length > 1 && value !== undefined;
        for (var i = 0; i < this.__list.length; i++) {
            if (this.__list[i][0] === name && (!byValue || this.__list[i][1] === StringCtor(value))) return true;
        }
        return false;
    };
    usp.set = function (name, value) {
        name = StringCtor(name);
        value = StringCtor(value);
        var list = this.__list, found = false;
        for (var i = 0; i < list.length; i++) {
            if (list[i][0] !== name) continue;
            if (!found) { list[i][1] = value; found = true; }
            else { apply(splice, list, [i, 1]); i--; }
        }
        if (!found) apply(push, list, [[name, value]]);
        update(this);
    };
    usp.sort = function () {
        // Stable, by code units of the name.
        var list = this.__list;
        for (var i = 1; i < list.length; i++) {
            var cur = list[i], j = i - 1;
            while (j >= 0 && list[j][0] > cur[0]) { list[j + 1] = list[j]; j--; }
            list[j + 1] = cur;
        }
        update(this);
    };
    usp.forEach = function (fn, thisArg) {
        for (var i = 0; i < this.__list.length; i++) apply(fn, thisArg, [this.__list[i][1], this.__list[i][0], this]);
    };
    usp.entries = function* () { for (var i = 0; i < this.__list.length; i++) yield [this.__list[i][0], this.__list[i][1]]; };
    usp.keys = function* () { for (var i = 0; i < this.__list.length; i++) yield this.__list[i][0]; };
    usp.values = function* () { for (var i = 0; i < this.__list.length; i++) yield this.__list[i][1]; };
    usp[iteratorSymbol] = usp.entries;
    usp.toString = function () { return serialize(this.__list); };
    defineProperty(usp, 'size', { get: function () { return this.__list.length; }, configurable: true });

    // ---- URL ------------------------------------------------------------
    function URL(url, base) {
        if (!(this instanceof URL)) throw new TypeErrorCtor("Failed to construct 'URL': use 'new'");
        var p = parse(StringCtor(url), base === undefined ? null : StringCtor(base));
        if (!p) throw new TypeErrorCtor("Failed to construct 'URL': Invalid URL");
        hide(this, '__parts', p);
        var params = new URLSearchParams(p[SEARCH]);
        params.__url = this;
        hide(this, '__params', params);
    }
    var up = URL.prototype;
    function reread(url) { url.__params.__list = pairsFromQuery(url.__parts[SEARCH]); }
    function accessor(name, index, settable) {
        var desc = {
            get: function () { return this.__parts[index]; },
            configurable: true, enumerable: true,
        };
        if (settable) {
            desc.set = function (v) {
                var next = setPart(this.__parts[HREF], name, StringCtor(v));
                if (!next) {
                    if (name === 'href') throw new TypeErrorCtor("Failed to set 'href' on 'URL': Invalid URL");
                    return;
                }
                this.__parts = next;
                if (name === 'href' || name === 'search') reread(this);
            };
        }
        defineProperty(up, name, desc);
    }
    accessor('href', HREF, true);
    accessor('origin', ORIGIN, false);
    accessor('protocol', PROTOCOL, true);
    accessor('username', USERNAME, true);
    accessor('password', PASSWORD, true);
    accessor('host', HOST, true);
    accessor('hostname', HOSTNAME, true);
    accessor('port', PORT, true);
    accessor('pathname', PATHNAME, true);
    accessor('search', SEARCH, true);
    accessor('hash', HASH, true);
    defineProperty(up, 'searchParams', {
        get: function () { return this.__params; }, configurable: true, enumerable: true,
    });
    up.toString = function () { return this.__parts[HREF]; };
    up.toJSON = up.toString;
    URL.canParse = function (url, base) {
        return parse(StringCtor(url), base === undefined ? null : StringCtor(base)) !== null;
    };
    URL.parse = function (url, base) {
        try { return new URL(url, base); } catch (e) { return null; }
    };

    if (typeof globalThis.URL !== 'function') globalThis.URL = URL;
    if (typeof globalThis.URLSearchParams !== 'function') globalThis.URLSearchParams = URLSearchParams;
})();
