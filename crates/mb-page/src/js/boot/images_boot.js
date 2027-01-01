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
    // Pending `decode()` promises per element, each bound to the request it
    // was called on (`s[4]`), settled by the event loop's tasks themselves —
    // not through a `load` listener, which a page's
    // `stopImmediatePropagation()` (or a capturing ancestor) could cut off.
    var MapCtor = Map;
    var mapGet = MapCtor.prototype.get, mapSet = MapCtor.prototype.set;
    var mapDelete = MapCtor.prototype.delete;
    var survey = globalThis.__mb_survey;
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
                apply(push, list, [{ generation: s[4], resolve: resolve, reject: reject }]);
            });
        },
        writable: true, configurable: true, enumerable: true,
    });
    // Settle `id`'s decodes of request `generation` (`ok`) and of every
    // earlier one (rejected — replaced); later ones keep waiting.
    function settleDecodes(id, generation, ok) {
        var list = apply(mapGet, decodes, [id]);
        if (!list) return;
        var keep = [];
        for (var i = 0; i < list.length; i++) {
            var entry = list[i];
            if (entry.generation > generation) apply(push, keep, [entry]);
            else if (ok && entry.generation === generation) entry.resolve(undefined);
            else entry.reject(encodingError());
        }
        if (keep.length) apply(mapSet, decodes, [id, keep]);
        else apply(mapDelete, decodes, [id]);
    }

    // The event loop's tasks (`JsRuntime::run_image_tasks`): a request
    // ended — the element's `load` / `error`, then its decodes; or a
    // request was replaced or dropped while loading — its decodes reject.
    defineProperty(g, '__mb_image_settled', {
        value: function (id, ok, generation) {
            survey.always(function () {
                fireResource(id, ok ? 'load' : 'error');
            }, function () {
                settleDecodes(id, generation, ok);
            });
        },
        enumerable: false,
    });
    defineProperty(g, '__mb_image_superseded', {
        value: function (id, generation) { settleDecodes(id, generation, false); },
        enumerable: false,
    });
})();
