
(function () {
    var ProxyCtor = Proxy;
    var create = Object.create;
    var defineProperty = Object.defineProperty;
    var reflectGet = Reflect.get;
    var reflectHas = Reflect.has;
    var StringCtor = String;
    var apply = Reflect.apply;
    var replace = String.prototype.replace;
    var ErrorCtor = Error, TypeErrorCtor = TypeError;
    var valueHook = globalThis.__mb_computed_value;
    var namesHook = globalThis.__mb_computed_names;
    delete globalThis.__mb_computed_value;
    delete globalThis.__mb_computed_names;

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }
    function kebab(name) {
        if (name === 'cssFloat') return 'float';
        var out = apply(replace, name, [/^(webkit|moz|ms|o)([A-Z])/, function (_, p, c) {
            return '-' + p + '-' + c.toLowerCase();
        }]);
        return apply(replace, out, [/[A-Z]/g, function (c) { return '-' + c.toLowerCase(); }]);
    }
    function isIndex(key) {
        if (typeof key !== 'string' || key === '') return false;
        var n = +key;
        return n >>> 0 === n && StringCtor(n) === key;
    }

    // A read-only, live CSSStyleDeclaration: every read asks the engine.
    function CSSStyleDeclaration() { throw new TypeErrorCtor('Illegal constructor'); }
    var declProto = CSSStyleDeclaration.prototype;
    declProto.getPropertyValue = function (name) {
        return this.__id === null ? '' : valueHook(this.__id, StringCtor(name));
    };
    declProto.getPropertyPriority = function () { return ''; };
    declProto.item = function (i) {
        var names = this.__id === null ? [] : namesHook(this.__id);
        var n = names[(+i) >>> 0];
        return n === undefined ? '' : n;
    };
    declProto.setProperty = function () {
        throw domError('NoModificationAllowedError', 'computed styles are read-only');
    };
    declProto.removeProperty = declProto.setProperty;
    defineProperty(declProto, 'length', {
        get: function () { return this.__id === null ? 0 : namesHook(this.__id).length; },
        configurable: true,
    });
    defineProperty(declProto, 'cssText', { get: function () { return ''; }, configurable: true });
    if (typeof globalThis.CSSStyleDeclaration !== 'function') {
        globalThis.CSSStyleDeclaration = CSSStyleDeclaration;
    }

    globalThis.getComputedStyle = function (element, pseudo) {
        if (!element || typeof element._nodeId !== 'number') {
            throw new TypeErrorCtor("getComputedStyle: parameter 1 is not of type 'Element'");
        }
        var target = create(declProto);
        // A pseudo-element: the engine matches none, so every value is "".
        var p = (pseudo === undefined || pseudo === null) ? '' : StringCtor(pseudo);
        defineProperty(target, '__id', { value: p === '' ? element._nodeId : null });
        return new ProxyCtor(target, {
            get: function (t, key, receiver) {
                if (typeof key !== 'string' || reflectHas(t, key)) return reflectGet(t, key, receiver);
                if (isIndex(key)) return t.item(+key);
                if (t.__id === null) return '';
                return valueHook(t.__id, key.indexOf('-') >= 0 ? key : kebab(key));
            },
            set: function () { return true; },
        });
    };
})();
