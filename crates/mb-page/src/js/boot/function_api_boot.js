
(function () {
    var apply = Reflect.apply;
    var proto = Function.prototype;
    var original = Object.getOwnPropertyDescriptor(proto, 'arguments');
    if (!original || typeof original.get !== 'function') return;
    var originalGet = original.get;
    var empty = Object.freeze((function () { return arguments; })());
    Object.defineProperty(proto, 'arguments', {
        get: function () {
            var value = apply(originalGet, this, []);
            return value === undefined ? empty : value;
        },
        set: original.set,
        enumerable: original.enumerable,
        configurable: original.configurable,
    });
})();
