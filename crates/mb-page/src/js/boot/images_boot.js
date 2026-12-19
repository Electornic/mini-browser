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
    defineProperty(imageProto, 'decode', {
        value: function decode() {
            var el = this;
            return new PromiseCtor(function (resolve, reject) {
                var s = stateOf(el);
                if (s[0] === LOADED) { resolve(undefined); return; }
                if (s[0] !== LOADING) { reject(encodingError()); return; }
                function done(event) {
                    el.removeEventListener('load', done);
                    el.removeEventListener('error', done);
                    if (event.type === 'load') resolve(undefined);
                    else reject(encodingError());
                }
                el.addEventListener('load', done);
                el.addEventListener('error', done);
            });
        },
        writable: true, configurable: true, enumerable: true,
    });

    // The event loop's task (`JsRuntime::run_image_tasks`).
    defineProperty(g, '__mb_image_settled', {
        value: function (id, ok) { fireResource(id, ok ? 'load' : 'error'); },
        enumerable: false,
    });
})();
