// Compat round 5 step 2a — the `CSS` namespace (docs/compat-round5.md
// "2단계"): google calls `CSS.supports(…)` at top level. `supports` asks
// the cascade's own `@supports` evaluator (`css::supports` — "supported"
// means rendered), so a script and a sheet guarding the same feature take
// the same branch. `escape` is CSSOM's serialize-an-identifier.

use super::util::Text;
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
        Func::from(|Text(first): Text, value: Option<Text>| -> bool {
            match value {
                Some(Text(value)) => declaration_supported(&first, &value),
                None => condition_supported(&first),
            }
        }),
    )?;
    ctx.eval::<(), _>(CSS_API_BOOT)?;
    // `DOMMatrix` / `DOMPoint` (compat round 7 3h) — pure JS, the CSS
    // transform side of the geometry interfaces.
    ctx.eval::<(), _>(GEOMETRY_BOOT)
}

const CSS_API_BOOT: &str = include_str!("boot/css_api_boot.js");
const GEOMETRY_BOOT: &str = include_str!("boot/geometry_boot.js");
