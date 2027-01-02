//! What a script that writes an inline `style` needs to know: where one
//! declaration of the text ends, and which properties a shorthand is short
//! for.

use super::Value;
use super::properties::{self, ValueKind};

/// The declarations of a `style` attribute's text, each as it is written. A
/// `;` in brackets, in quotes or in a `url(…)` ends none (`data:` addresses
/// have one). A comment is left out, or is an empty one where it is all that
/// keeps two words apart.
pub fn declaration_texts(text: &str) -> Vec<String> {
    let mut all = Vec::new();
    let mut one = String::new();
    let mut depth = 0usize;
    let mut quote = None;
    let mut in_address = false;
    let mut rest = text;
    while let Some(ch) = rest.chars().next() {
        let mut taken = ch.len_utf8();
        match ch {
            // (A line that goes on in the next may end in two characters.)
            '\\' if rest[taken..].starts_with("\r\n") => taken += 2,
            '\\' => taken += rest[taken..].chars().next().map_or(0, char::len_utf8),
            _ if quote.is_some() => {
                // (A line's end closes one that was left open.)
                if Some(ch) == quote || matches!(ch, '\n' | '\r' | '\x0c') {
                    quote = None;
                }
            }
            ')' if in_address => {
                in_address = false;
                depth = depth.saturating_sub(1);
            }
            _ if in_address => {}
            '/' if rest.starts_with("/*") => {
                while let Some(inside) = rest.strip_prefix("/*") {
                    rest = inside.split_once("*/").map_or("", |(_, after)| after);
                }
                let is_apart = |ch: Option<char>| {
                    ch.is_none_or(|ch| ch.is_whitespace() || matches!(ch, ':' | ';'))
                };
                if !is_apart(one.chars().next_back()) && !is_apart(rest.chars().next()) {
                    one.push_str("/**/");
                }
                continue;
            }
            '"' | '\'' => quote = Some(ch),
            '(' | '[' | '{' => {
                depth += 1;
                let value = rest[1..].trim_start();
                let named = one.len() >= 3 && one.is_char_boundary(one.len() - 3);
                in_address = ch == '('
                    && named
                    && one[one.len() - 3..].eq_ignore_ascii_case("url")
                    && !value.starts_with(['"', '\'']);
            }
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => {
                all.push(std::mem::take(&mut one));
                rest = &rest[1..];
                continue;
            }
            _ => {}
        }
        one.push_str(&rest[..taken]);
        rest = &rest[taken..];
    }
    all.push(one);
    all.retain(|one| !one.trim().is_empty());
    all
}

/// The properties `name` sets: itself, or what it is short for.
pub fn longhands_of<'a>(name: &'a &'a str) -> &'a [&'a str] {
    let of = SHORTHANDS.iter().find(|(shorthand, _)| shorthand == name);
    of.map_or(std::slice::from_ref(name), |(_, longhands)| longhands)
}

/// Whether `value` is one that the shorthand `name` takes, as far as the
/// engine knows: a wrong one sets none of what it is short for.
pub fn is_shorthand_value(name: &str, value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    // (What these are is only known later.)
    if lower.contains("var(") || lower.contains("env(") {
        return true;
    }
    super::parse_property_value(name, value).is_some_and(|all| {
        all.iter().all(|one| {
            match (properties::lookup(&one.name), &one.value) {
                (Some(ValueKind::Other) | None, _) => true,
                // (A word that the property doesn't have, kept as it was.)
                (Some(kind), Value::Keyword(word)) => kind.accepts_keyword(word),
                (Some(kind), Value::Color(_)) => !matches!(kind, ValueKind::Length(_)),
                _ => true,
            }
        })
    })
}

const SHORTHANDS: &[(&str, &[&str])] = &[
    (
        "animation",
        &[
            "animation-delay",
            "animation-direction",
            "animation-duration",
            "animation-fill-mode",
            "animation-iteration-count",
            "animation-name",
            "animation-play-state",
            "animation-timing-function",
        ],
    ),
    (
        "background",
        &[
            "background-attachment",
            "background-clip",
            "background-color",
            "background-image",
            "background-origin",
            "background-position-x",
            "background-position-y",
            "background-repeat",
            "background-size",
        ],
    ),
    (
        "background-position",
        &["background-position-x", "background-position-y"],
    ),
    (
        "border",
        &[
            "border-top-width",
            "border-right-width",
            "border-bottom-width",
            "border-left-width",
            "border-top-style",
            "border-right-style",
            "border-bottom-style",
            "border-left-style",
            "border-top-color",
            "border-right-color",
            "border-bottom-color",
            "border-left-color",
            "border-image-outset",
            "border-image-repeat",
            "border-image-slice",
            "border-image-source",
            "border-image-width",
        ],
    ),
    (
        "border-width",
        &[
            "border-top-width",
            "border-right-width",
            "border-bottom-width",
            "border-left-width",
        ],
    ),
    (
        "border-style",
        &[
            "border-top-style",
            "border-right-style",
            "border-bottom-style",
            "border-left-style",
        ],
    ),
    (
        "border-color",
        &[
            "border-top-color",
            "border-right-color",
            "border-bottom-color",
            "border-left-color",
        ],
    ),
    (
        "border-top",
        &["border-top-width", "border-top-style", "border-top-color"],
    ),
    (
        "border-right",
        &[
            "border-right-width",
            "border-right-style",
            "border-right-color",
        ],
    ),
    (
        "border-bottom",
        &[
            "border-bottom-width",
            "border-bottom-style",
            "border-bottom-color",
        ],
    ),
    (
        "border-left",
        &[
            "border-left-width",
            "border-left-style",
            "border-left-color",
        ],
    ),
    (
        "border-image",
        &[
            "border-image-outset",
            "border-image-repeat",
            "border-image-slice",
            "border-image-source",
            "border-image-width",
        ],
    ),
    (
        "border-radius",
        &[
            "border-top-left-radius",
            "border-top-right-radius",
            "border-bottom-right-radius",
            "border-bottom-left-radius",
        ],
    ),
    ("columns", &["column-count", "column-width"]),
    ("flex", &["flex-basis", "flex-grow", "flex-shrink"]),
    ("flex-flow", &["flex-direction", "flex-wrap"]),
    (
        "font",
        &[
            "font-family",
            "font-size",
            "font-stretch",
            "font-style",
            "font-variant",
            "font-weight",
            "line-height",
        ],
    ),
    ("gap", &["row-gap", "column-gap"]),
    (
        "grid-area",
        &[
            "grid-row-start",
            "grid-column-start",
            "grid-row-end",
            "grid-column-end",
        ],
    ),
    ("grid-column", &["grid-column-start", "grid-column-end"]),
    ("grid-row", &["grid-row-start", "grid-row-end"]),
    (
        "grid",
        &[
            "grid-auto-columns",
            "grid-auto-flow",
            "grid-auto-rows",
            "grid-template-areas",
            "grid-template-columns",
            "grid-template-rows",
        ],
    ),
    (
        "grid-template",
        &[
            "grid-template-areas",
            "grid-template-columns",
            "grid-template-rows",
        ],
    ),
    ("inset", &["top", "right", "bottom", "left"]),
    ("inset-block", &["inset-block-start", "inset-block-end"]),
    ("inset-inline", &["inset-inline-start", "inset-inline-end"]),
    (
        "list-style",
        &["list-style-image", "list-style-position", "list-style-type"],
    ),
    (
        "margin",
        &["margin-top", "margin-right", "margin-bottom", "margin-left"],
    ),
    ("margin-block", &["margin-block-start", "margin-block-end"]),
    (
        "margin-inline",
        &["margin-inline-start", "margin-inline-end"],
    ),
    (
        "outline",
        &["outline-color", "outline-style", "outline-width"],
    ),
    ("overflow", &["overflow-x", "overflow-y"]),
    (
        "padding",
        &[
            "padding-top",
            "padding-right",
            "padding-bottom",
            "padding-left",
        ],
    ),
    (
        "padding-block",
        &["padding-block-start", "padding-block-end"],
    ),
    (
        "padding-inline",
        &["padding-inline-start", "padding-inline-end"],
    ),
    ("place-content", &["align-content", "justify-content"]),
    ("place-items", &["align-items", "justify-items"]),
    ("place-self", &["align-self", "justify-self"]),
    (
        "text-decoration",
        &[
            "text-decoration-color",
            "text-decoration-line",
            "text-decoration-style",
            "text-decoration-thickness",
        ],
    ),
    (
        "transition",
        &[
            "transition-delay",
            "transition-duration",
            "transition-property",
            "transition-timing-function",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_declaration_ends_where_it_does() {
        for (text, parts) in [
            ("a: 1; b:2 ;; ", "a: 1| b:2 "),
            (
                "background: url(data:image/png;base64,AA==); color: red",
                "background: url(data:image/png;base64,AA==)| color: red",
            ),
            // (Quotes in a bare address are nothing but characters of it.)
            (
                "b: URL( data:image/svg+xml;utf8,<svg a='1\"(;>); c: d",
                "b: URL( data:image/svg+xml;utf8,<svg a='1\"(;>)| c: d",
            ),
            ("c: ';' \"a\\\";b\"; d: e", "c: ';' \"a\\\";b\"| d: e"),
            ("a: [x;{y;}]; b: 1", "a: [x;{y;}]| b: 1"),
            ("/* a;b */ a: 1 /*", " a: 1 "),
            (
                "a/**/: A/*;*//**/B; b:/**/1/*x*/px/**/",
                "a: A/**/B| b:1/**/px",
            ),
            ("a: 'x\n; b: 1", "a: 'x\n| b: 1"),
            ("a: 'x\r; b: 1", "a: 'x\r| b: 1"),
            ("a: 'x\\\r\n;y'; b: 1", "a: 'x\\\r\n;y'| b: 1"),
            ("a: 'x\\\n;y'; b: 1", "a: 'x\\\n;y'| b: 1"),
            ("가: url(나;) 다\\", "가: url(나;) 다\\"),
            ("a: ); b: 1", "a: )| b: 1"),
        ] {
            assert_eq!(declaration_texts(text).join("|"), parts, "{text}");
        }
    }

    #[test]
    fn a_shorthand_takes_only_its_values() {
        for (name, value, takes) in [
            ("margin", "1px auto", true),
            ("margin", "inherit", true),
            ("margin", "calc(1px + 2%)", true),
            ("margin", "var(--space)", true),
            ("margin", "nonsense", false),
            ("margin", "1px !important", false),
            ("margin-block", "1px auto", true),
            ("margin-block", "nonsense", false),
            ("margin-block", "red", false),
            ("border", "1px solid red", true),
            ("border", "0", true),
            ("border", "1px nonsense", false),
            ("background", "url(a.png) no-repeat", true),
            ("font", "bold 12px/1.5 serif", true),
            ("flex", "1 1 0%", true),
            // (Not read by the engine, so it can't tell.)
            ("transition", "all 1s", true),
        ] {
            assert_eq!(is_shorthand_value(name, value), takes, "{name}: {value}");
        }
    }

    #[test]
    fn what_a_shorthand_is_short_for_exists() {
        for (shorthand, longhands) in SHORTHANDS {
            for name in std::iter::once(shorthand).chain(*longhands) {
                assert!(super::super::properties::lookup(name).is_some(), "{name}");
            }
            // None is short for another shorthand.
            for name in *longhands {
                assert_eq!(longhands_of(name), [*name], "{shorthand}");
            }
        }
    }
}
