
(function () {
    var apply = Reflect.apply;
    var defineProperty = Object.defineProperty;
    var StringCtor = String;
    var NumberCtor = Number;
    var ErrorCtor = Error;
    var TypeErrorCtor = TypeError;
    var PromiseCtor = Promise;
    var promiseReject = Promise.reject;
    var linkParts = globalThis.__mb_link_parts;
    var linkSet = globalThis.__mb_link_set;
    var getAttr = globalThis.__mb_elem_get_attribute;
    var setAttr = globalThis.__mb_elem_set_attribute;
    var doc = globalThis.document;
    var createElement = doc.createElement;
    delete globalThis.__mb_link_parts;
    delete globalThis.__mb_link_set;

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }
    function accessor(proto, name, get, set) {
        defineProperty(proto, name, { get: get, set: set, configurable: true, enumerable: true });
    }
    function method(proto, name, fn) {
        defineProperty(proto, name, { value: fn, writable: true, configurable: true, enumerable: true });
    }

    // ---- <a> / <area>: HTMLHyperlinkElementUtils --------------------------
    // Parts are [href, origin, protocol, username, password, host,
    // hostname, port, pathname, search, hash] (`url_api.rs`).
    var PART = { origin: 1, protocol: 2, username: 3, password: 4, host: 5,
                 hostname: 6, port: 7, pathname: 8, search: 9, hash: 10 };
    function urlOf(el) {
        var raw = getAttr(el._nodeId, 'href');
        return raw == null ? null : linkParts(StringCtor(raw));
    }
    function hyperlink(proto) {
        accessor(proto, 'href', function () {
            var parts = urlOf(this);
            if (parts) return parts[0];
            var raw = getAttr(this._nodeId, 'href');
            return raw == null ? '' : StringCtor(raw);
        }, function (v) {
            setAttr(this._nodeId, 'href', StringCtor(v));
        });
        method(proto, 'toString', function () { return this.href; });
        accessor(proto, 'origin', function () {
            var parts = urlOf(this);
            return parts ? parts[PART.origin] : '';
        }, undefined);
        for (var name in PART) {
            if (name === 'origin') continue;
            (function (name, index) {
                accessor(proto, name, function () {
                    var parts = urlOf(this);
                    if (parts) return parts[index];
                    return name === 'protocol' ? ':' : '';
                }, function (v) {
                    var parts = urlOf(this);
                    if (!parts) return;
                    var next = linkSet(parts[0], name, StringCtor(v));
                    if (next) setAttr(this._nodeId, 'href', next[0]);
                });
            })(name, PART[name]);
        }
    }
    hyperlink(globalThis.HTMLAnchorElement.prototype);
    hyperlink(globalThis.HTMLAreaElement.prototype);

    // ---- URL-reflecting attributes (10차 루리웹 고침) ---------------------
    // HTML reflects `src` (script, img, iframe, …), `<base href>` and
    // `<form action>` as URLs: the getter answers the attribute resolved
    // against the document URL (the attribute itself when it doesn't
    // parse), so `new URL(script.src)` works. ruliweb's loader does that.
    // Only the getter changes — the setter stays the plain reflection
    // the script insertion wrapper hooks later. `<a>`/`<area>`/`<link>`
    // already resolve on their own prototypes.
    var tagNameOf = globalThis.__mb_elem_tag_name;
    var htmlProto = globalThis.HTMLElement.prototype;
    var getOwnDescriptor = Object.getOwnPropertyDescriptor;
    var URL_SRC = { SCRIPT: 1, IMG: 1, IFRAME: 1, FRAME: 1, EMBED: 1, AUDIO: 1,
                    VIDEO: 1, SOURCE: 1, TRACK: 1, INPUT: 1 };
    function resolved(raw) {
        var parts = linkParts(StringCtor(raw));
        return parts ? parts[0] : StringCtor(raw);
    }
    function urlReflection(name, tags, missing) {
        var d = getOwnDescriptor(htmlProto, name);
        if (!d || typeof d.get !== 'function') return;
        var plainGet = d.get;
        defineProperty(htmlProto, name, {
            get: function () {
                if (tags[tagNameOf(this._nodeId)] !== 1) return apply(plainGet, this, []);
                var raw = getAttr(this._nodeId, name);
                if (raw == null) return missing ? missing(this) : '';
                return resolved(raw);
            },
            set: d.set,
            configurable: true, enumerable: d.enumerable,
        });
    }
    urlReflection('src', URL_SRC, null);
    urlReflection('href', { BASE: 1 }, null);
    // A form with no `action` submits to the document itself.
    urlReflection('action', { FORM: 1 }, function () { return resolved(''); });

    // ---- HTMLMediaElement: <audio> / <video> ------------------------------
    // The engine plays no media (round 5 2a for `<audio>`; round 7 4h moved
    // it up to `HTMLMediaElement` so `<video>` has it too). A media element
    // is one that never got its data: paused, nothing buffered, no
    // duration, `readyState` HAVE_NOTHING, no events. `play()` rejects
    // with NotAllowedError — the autoplay-blocked answer pages already
    // handle (`play().catch(…)` shows the poster / a play button); a
    // resolved promise would tell the page it is playing and wait for
    // frames that never come.
    var mediaCtor = globalThis.HTMLMediaElement;
    var mediaProto = mediaCtor.prototype;
    var audioProto = globalThis.HTMLAudioElement.prototype;
    var videoProto = globalThis.HTMLVideoElement.prototype;
    var MapCtor = Map;
    var mapGet = Map.prototype.get, mapSet = Map.prototype.set;
    var mediaStates = new MapCtor();
    function mediaState(el) {
        var st = apply(mapGet, mediaStates, [el._nodeId]);
        if (!st) {
            st = { currentTime: 0, muted: getAttr(el._nodeId, 'muted') != null, volume: 1,
                   playbackRate: 1, defaultPlaybackRate: 1 };
            apply(mapSet, mediaStates, [el._nodeId, st]);
        }
        return st;
    }
    var mediaConstants = { NETWORK_EMPTY: 0, NETWORK_IDLE: 1, NETWORK_LOADING: 2, NETWORK_NO_SOURCE: 3,
        HAVE_NOTHING: 0, HAVE_METADATA: 1, HAVE_CURRENT_DATA: 2, HAVE_FUTURE_DATA: 3, HAVE_ENOUGH_DATA: 4 };
    for (var mc in mediaConstants) {
        defineProperty(mediaCtor, mc, { value: mediaConstants[mc], enumerable: true });
        defineProperty(mediaProto, mc, { value: mediaConstants[mc], enumerable: true });
    }
    method(mediaProto, 'play', function play() {
        return apply(promiseReject, PromiseCtor, [domError('NotAllowedError',
            "play() failed because this browser does not play media.")]);
    });
    method(mediaProto, 'pause', function pause() {});
    method(mediaProto, 'load', function load() {});
    method(mediaProto, 'canPlayType', function canPlayType() { return ''; });
    method(mediaProto, 'fastSeek', function fastSeek(t) { mediaState(this).currentTime = NumberCtor(t) || 0; });
    function ro(proto, name, value) {
        accessor(proto, name, function () { return value; }, undefined);
    }
    ro(mediaProto, 'paused', true);
    ro(mediaProto, 'ended', false);
    ro(mediaProto, 'seeking', false);
    ro(mediaProto, 'readyState', 0);
    ro(mediaProto, 'networkState', 0);
    ro(mediaProto, 'error', null);
    ro(mediaProto, 'currentSrc', '');
    accessor(mediaProto, 'duration', function () { return NaN; }, undefined);
    // Empty TimeRanges for `buffered` / `played` / `seekable`.
    function emptyRanges() {
        var bad = function (i) {
            throw domError('IndexSizeError', 'The index provided (' + i + ') is greater than or equal to the maximum bound (0).');
        };
        return { length: 0, start: bad, end: bad };
    }
    accessor(mediaProto, 'buffered', emptyRanges, undefined);
    accessor(mediaProto, 'played', emptyRanges, undefined);
    accessor(mediaProto, 'seekable', emptyRanges, undefined);
    // Before any data, a set `currentTime` is the "default playback start
    // position", which the getter reads back (as Chrome does).
    accessor(mediaProto, 'currentTime', function () { return mediaState(this).currentTime; }, function (v) {
        var n = NumberCtor(v);
        if (n !== n || n === Infinity || n === -Infinity) {
            throw new TypeErrorCtor("Failed to set the 'currentTime' property on 'HTMLMediaElement': The provided double value is non-finite.");
        }
        mediaState(this).currentTime = n < 0 ? 0 : n;
    });
    accessor(mediaProto, 'muted', function () { return mediaState(this).muted; }, function (v) {
        mediaState(this).muted = !!v;
    });
    accessor(mediaProto, 'volume', function () { return mediaState(this).volume; }, function (v) {
        var n = NumberCtor(v);
        if (!(n >= 0 && n <= 1)) {
            throw domError('IndexSizeError', "Failed to set the 'volume' property on 'HTMLMediaElement': The volume provided (" + v + ') is outside the range [0, 1].');
        }
        mediaState(this).volume = n;
    });
    ['playbackRate', 'defaultPlaybackRate'].forEach(function (name) {
        accessor(mediaProto, name, function () { return mediaState(this)[name]; }, function (v) {
            mediaState(this)[name] = NumberCtor(v);
        });
    });
    function reflectBoolOn(proto, prop, attr) {
        accessor(proto, prop, function () { return getAttr(this._nodeId, attr) != null; }, function (v) {
            if (v) setAttr(this._nodeId, attr, '');
            else this.removeAttribute(attr);
        });
    }
    function reflectStringOn(proto, prop, attr) {
        accessor(proto, prop, function () {
            var v = getAttr(this._nodeId, attr);
            return v == null ? '' : StringCtor(v);
        }, function (v) { setAttr(this._nodeId, attr, StringCtor(v)); });
    }
    reflectBoolOn(mediaProto, 'autoplay', 'autoplay');
    reflectBoolOn(mediaProto, 'loop', 'loop');
    reflectBoolOn(mediaProto, 'controls', 'controls');
    reflectBoolOn(mediaProto, 'defaultMuted', 'muted');
    reflectStringOn(mediaProto, 'preload', 'preload');
    function reflectCrossOriginOn(proto) {
        accessor(proto, 'crossOrigin', function () {
            var v = getAttr(this._nodeId, 'crossorigin');
            if (v == null) return null;
            return StringCtor(v).toLowerCase() === 'use-credentials' ? 'use-credentials' : 'anonymous';
        }, function (v) {
            if (v == null) this.removeAttribute('crossorigin');
            else setAttr(this._nodeId, 'crossorigin', StringCtor(v));
        });
    }
    reflectCrossOriginOn(mediaProto);
    reflectBoolOn(videoProto, 'playsInline', 'playsinline');
    reflectStringOn(videoProto, 'poster', 'poster');
    ro(videoProto, 'videoWidth', 0);
    ro(videoProto, 'videoHeight', 0);

    // ---- <a> / <area> reflected attributes (compat round 7 4h) ------------
    // `hreflang` and friends — plain reflected strings (apple's locale
    // switcher reads `hreflang.split(…)`). `<link>`'s are in
    // `insertion_boot.js`.
    var anchorProto = globalThis.HTMLAnchorElement.prototype;
    var areaProto = globalThis.HTMLAreaElement.prototype;
    reflectStringOn(anchorProto, 'hreflang', 'hreflang');
    reflectStringOn(anchorProto, 'type', 'type');
    [anchorProto, areaProto].forEach(function (proto) {
        reflectStringOn(proto, 'download', 'download');
        reflectStringOn(proto, 'ping', 'ping');
        reflectStringOn(proto, 'referrerPolicy', 'referrerpolicy');
    });
    function Audio(src) {
        if (!(this instanceof Audio) && new.target === undefined) {
            throw new TypeErrorCtor("Failed to construct 'Audio': Please use the 'new' operator.");
        }
        var el = apply(createElement, doc, ['audio']);
        setAttr(el._nodeId, 'preload', 'auto');
        if (src !== undefined) setAttr(el._nodeId, 'src', StringCtor(src));
        return el;
    }
    Audio.prototype = audioProto;
    defineProperty(globalThis, 'Audio', { value: Audio, writable: true, configurable: true });

    // ---- Image -------------------------------------------------------------
    // hani layer 4 (off-table 3/6, the user's one-time 4th layer): Swiper's
    // `loadImage` does `new window.Image()`. `width`/`height` arguments
    // become the attributes, as the `unsigned long` IDL setters would.
    var imageProto = globalThis.HTMLImageElement.prototype;
    function Image(width, height) {
        if (!(this instanceof Image) && new.target === undefined) {
            throw new TypeErrorCtor("Failed to construct 'Image': Please use the 'new' operator.");
        }
        var el = apply(createElement, doc, ['img']);
        if (width !== undefined) setAttr(el._nodeId, 'width', StringCtor(NumberCtor(width) >>> 0));
        if (height !== undefined) setAttr(el._nodeId, 'height', StringCtor(NumberCtor(height) >>> 0));
        return el;
    }
    Image.prototype = imageProto;
    // Lazy loaders copy `data-srcset` with `img.srcset = …` (the view picks
    // from the attribute — `image_source::img_source`).
    reflectStringOn(imageProto, 'srcset', 'srcset');
    reflectStringOn(imageProto, 'sizes', 'sizes');
    // Whether a canvas it is drawn on stays readable (`canvas.rs`).
    reflectCrossOriginOn(imageProto);
    defineProperty(globalThis, 'Image', { value: Image, writable: true, configurable: true });
})();
