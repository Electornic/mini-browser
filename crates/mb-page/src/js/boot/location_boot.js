
(function () {
    var src = {
        href:     globalThis.__mb_loc_href,
        protocol: globalThis.__mb_loc_protocol,
        host:     globalThis.__mb_loc_host,
        hostname: globalThis.__mb_loc_hostname,
        pathname: globalThis.__mb_loc_pathname,
        search:   globalThis.__mb_loc_search,
        hash:     globalThis.__mb_loc_hash,
        origin:   globalThis.__mb_loc_origin,
    };
    var loc = {};
    Object.keys(src).forEach(function (name) {
        Object.defineProperty(loc, name, {
            get: src[name],
            configurable: true,
            enumerable: true,
        });
    });
    loc.toString = function () { return this.href; };
    globalThis.location = loc;
    Object.keys(src).forEach(function (name) {
        delete globalThis['__mb_loc_' + name];
    });
})();
