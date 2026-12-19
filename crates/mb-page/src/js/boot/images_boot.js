(function () {
    // `<img>` load state for scripts (`images.rs`): `complete`,
    // `naturalWidth` / `naturalHeight`, `currentSrc`, `decode()`, and the
    // hook the event loop fires `load` / `error` through.
    var g = globalThis;
    var state = g.__mb_img_state;
    delete g.__mb_img_state;
    var fireResource = g.__mb_fire_resource_event;
    var defineProperty = Object.defineProperty;
    var PromiseCtor = Promise;
    var ErrorCtor = Error;
    var NONE = 0, LOADING = 1, LOADED = 2;
    var imageProto = g.HTMLImageElement && g.HTMLImageElement.prototype;
    if (!imageProto) return;

    function stateOf(el) {
        return typeof el._nodeId === 'number' ? state(el._nodeId) : [NONE, 0, 0, ''];
    }
    function getter(name, read) {
        defineProperty(imageProto, name, {
            get: function () { return read(stateOf(this)); },
            configurable: true, enumerable: true,
        });
    }
    // HTML: true with nothing to load, once loaded, and once broken.
    getter('complete', function (s) { return s[0] !== LOADING; });
    getter('naturalWidth', function (s) { return s[0] === LOADED ? s[1] : 0; });
    getter('naturalHeight', function (s) { return s[0] === LOADED ? s[2] : 0; });
    getter('currentSrc', function (s) { return s[3]; });

    function encodingError() {
        var err = new ErrorCtor('EncodingError: The source image cannot be decoded.');
        err.name = 'EncodingError';
        return err;
    }
    // Pending `decode()` promises per element, settled by the event loop's
    // task itself — not through a `load` listener, which a page's
    // `stopImmediatePropagation()` (or a capturing ancestor) could cut off.
    var MapCtor = Map;
    var mapGet = MapCtor.prototype.get, mapSet = MapCtor.prototype.set;
    var mapDelete = MapCtor.prototype.delete;
    var apply = Function.prototype.call.bind(Function.prototype.apply);
    var push = Array.prototype.push;
    var decodes = new MapCtor();
    defineProperty(imageProto, 'decode', {
        value: function decode() {
            var el = this;
            return new PromiseCtor(function (resolve, reject) {
                var s = stateOf(el);
                if (s[0] === LOADED) { resolve(undefined); return; }
                if (s[0] !== LOADING) { reject(encodingError()); return; }
                var id = el._nodeId;
                var list = apply(mapGet, decodes, [id]);
                if (!list) { list = []; apply(mapSet, decodes, [id, list]); }
                apply(push, list, [{ resolve: resolve, reject: reject }]);
            });
        },
        writable: true, configurable: true, enumerable: true,
    });

    // The event loop's task (`JsRuntime::run_image_tasks`): the element's
    // `load` / `error`, then its waiting `decode()`s.
    defineProperty(g, '__mb_image_settled', {
        value: function (id, ok) {
            try {
                fireResource(id, ok ? 'load' : 'error');
            } finally {
                var list = apply(mapGet, decodes, [id]);
                if (list) {
                    apply(mapDelete, decodes, [id]);
                    for (var i = 0; i < list.length; i++) {
                        if (ok) list[i].resolve(undefined);
                        else list[i].reject(encodingError());
                    }
                }
            }
        },
        enumerable: false,
    });
})();
