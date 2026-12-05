// Compat round 5 step 2a — the `CSS` namespace (docs/compat-round5.md
// "2단계"): google calls `CSS.supports(…)` at top level. `supports` asks
// the cascade's own `@supports` evaluator (`css::supports` — "supported"
// means rendered), so a script and a sheet guarding the same feature take
// the same branch. `escape` is CSSOM's serialize-an-identifier.

use rquickjs::{Ctx, Result, prelude::Func};

use crate::css::supports::{self, SupportsCondition};

/// `CSS.supports(property, value)`.
fn declaration_supported(property: &str, value: &str) -> bool {
    let name = if property.starts_with("--") {
        property.to_string()
    } else {
        property.to_ascii_lowercase()
    };
    supports::evaluate(&SupportsCondition::Declaration {
        name,
        value: value.to_string(),
    })
}

/// `CSS.supports(conditionText)`: the text as a condition, else wrapped in
/// parentheses (so `"display: flex"` works, as in browsers).
fn condition_supported(text: &str) -> bool {
    SupportsCondition::parse(text)
        .or_else(|| SupportsCondition::parse(&format!("({text})")))
        .is_some_and(|condition| supports::evaluate(&condition))
}

pub(super) fn register_css_api(ctx: &Ctx<'_>) -> Result<()> {
    let globals = ctx.globals();
    globals.set(
        "__mb_css_supports",
        Func::from(|first: String, value: Option<String>| -> bool {
            match value {
                Some(value) => declaration_supported(&first, &value),
                None => condition_supported(&first),
            }
        }),
    )?;
    ctx.eval::<(), _>(CSS_API_BOOT)
}

const CSS_API_BOOT: &str = r#"
(function () {
    var supportsHook = globalThis.__mb_css_supports;
    delete globalThis.__mb_css_supports;
    var StringCtor = String;
    var TypeErrorCtor = TypeError;
    var charCodeAt = String.prototype.charCodeAt;
    var charAt = String.prototype.charAt;
    var toString = Number.prototype.toString;
    var apply = Reflect.apply;

    function escape(value) {
        if (arguments.length < 1) throw new TypeErrorCtor("Failed to execute 'escape' on 'CSS': 1 argument required.");
        var s = StringCtor(value), out = '', first = apply(charCodeAt, s, [0]);
        if (s.length === 1 && first === 0x2D) return '\\' + s;
        for (var i = 0; i < s.length; i++) {
            var c = apply(charCodeAt, s, [i]);
            if (c === 0) { out += '�'; continue; }
            var digit = c >= 0x30 && c <= 0x39;
            if ((c >= 0x01 && c <= 0x1F) || c === 0x7F || (i === 0 && digit) ||
                (i === 1 && digit && first === 0x2D)) {
                out += '\\' + apply(toString, c, [16]) + ' ';
                continue;
            }
            if (c >= 0x80 || c === 0x2D || c === 0x5F || digit ||
                (c >= 0x41 && c <= 0x5A) || (c >= 0x61 && c <= 0x7A)) {
                out += apply(charAt, s, [i]);
                continue;
            }
            out += '\\' + apply(charAt, s, [i]);
        }
        return out;
    }
    function supports(first, value) {
        if (arguments.length < 1) throw new TypeErrorCtor("Failed to execute 'supports' on 'CSS': 1 argument required.");
        return arguments.length >= 2 ? supportsHook(StringCtor(first), StringCtor(value))
                                     : supportsHook(StringCtor(first), null);
    }
    Object.defineProperty(globalThis, 'CSS', {
        value: { supports: supports, escape: escape },
        writable: true, configurable: true,
    });
})();
"#;
