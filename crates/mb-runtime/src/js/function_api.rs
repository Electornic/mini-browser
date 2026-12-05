// Compat round 5 step 2b — the `f.arguments` approximation (D10,
// docs/compat-round5.md "2b"): korea-kr's Nethru cookie helper reads
// `Nethru_SetCookie.arguments.length`. quickjs-ng's
// `Function.prototype.arguments` accessor answers `undefined` for a sloppy
// function with a prototype (`quickjs.c` 16557) and throws for strict
// functions, arrows and methods; Chrome gives the running call's
// arguments. We can't give the real arguments without an engine patch,
// so a sloppy function's `f.arguments` is one shared, frozen, empty
// arguments object — `length` 0, never the real values. Every case the
// original accessor throws for still throws.
//
// The original accessor is bound here, at bootstrap, before any page
// script can replace it (AGENTS.md: bootstrap shims don't read what a page
// can change).

use rquickjs::{Ctx, Result};

pub(super) fn register_function_api(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(FUNCTION_API_BOOT)
}

const FUNCTION_API_BOOT: &str = r#"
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
"#;
