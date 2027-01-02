//! What a script that writes an inline `style` needs to know: where one
//! declaration of the text ends, and which properties a shorthand is short
//! for.

use super::properties::{self, ValueKind};
use super::{Declaration, Value, declaration, logical};

/// The declarations of a `style` attribute's text, each as it is written. A
/// `;` in brackets, in quotes or in a `url(…)` ends none (`data:` addresses
/// have one). A comment is left out, or is an empty one where it is all that
/// keeps two words apart. What the last leaves open is closed.
pub fn declaration_texts(text: &str) -> Vec<String> {
    let Split {
        texts: mut all,
        closers,
    } = split(text);
    if let Some(last) = all.last_mut() {
        last.push_str(&closers);
    }
    all.retain(|one| !one.trim().is_empty());
    all
}

/// `text` as the value of one declaration, with what it left open closed (as
/// a parser reads it); none if more declarations come after it.
pub fn one_value(text: &str) -> Option<String> {
    let Split { mut texts, closers } = split(text);
    let one = texts.pop()?;
    texts
        .is_empty()
        .then(|| format!("{}{closers}", one.trim()).trim().to_string())
}

/// The texts between the `;`, and what closes the last one.
struct Split {
    texts: Vec<String>,
    closers: String,
}

fn split(text: &str) -> Split {
    let mut texts = Vec::new();
    let mut one = String::new();
    // What closes each bracket that is open.
    let mut open: Vec<u8> = Vec::new();
    let mut quote = None;
    let mut in_address = false;
    let mut rest = text;
    loop {
        // (An address can be long: what means nothing goes in one piece.)
        let stop = rest.bytes().position(|ch| match ch {
            b'\\' => true,
            b'\n' | b'\r' | b'\x0c' => quote.is_some(),
            _ if quote.is_some() => Some(ch) == quote,
            b')' => true,
            _ if in_address => false,
            _ => matches!(
                ch,
                b'/' | b'"' | b'\'' | b'(' | b'[' | b'{' | b']' | b'}' | b';'
            ),
        });
        let (plain, after) = rest.split_at(stop.unwrap_or(rest.len()));
        one.push_str(plain);
        rest = after;
        let Some(ch) = rest.bytes().next() else {
            break;
        };
        let mut taken = 1;
        match ch {
            // (A line that goes on in the next may end in two characters.)
            b'\\' if rest[1..].starts_with("\r\n") => taken = 3,
            b'\\' => match rest[1..].chars().next() {
                Some(next) => taken += next.len_utf8(),
                // (Nothing is left that it could be for.)
                None => break,
            },
            // (A line's end closes one that was left open.)
            _ if quote.is_some() => quote = None,
            b'/' if rest.starts_with("/*") => {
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
            b'"' | b'\'' => quote = Some(ch),
            b'(' => {
                let named = one.len() >= 3 && one.is_char_boundary(one.len() - 3);
                in_address = named
                    && one[one.len() - 3..].eq_ignore_ascii_case("url")
                    && !rest[1..].trim_start().starts_with(['"', '\'']);
                open.push(b')');
            }
            b'[' => open.push(b']'),
            b'{' => open.push(b'}'),
            b')' | b']' | b'}' => {
                in_address = false;
                if open.last() == Some(&ch) {
                    open.pop();
                }
            }
            b';' if open.is_empty() => {
                texts.push(std::mem::take(&mut one));
                rest = &rest[1..];
                continue;
            }
            _ => {}
        }
        one.push_str(&rest[..taken]);
        rest = &rest[taken..];
    }
    texts.push(one);
    let closers = quote.into_iter().chain(open.into_iter().rev());
    Split {
        texts,
        closers: closers.map(char::from).collect(),
    }
}

/// The properties `name` sets: itself, or what it is short for, by their
/// physical names.
fn longhands_of(name: &str) -> Vec<&str> {
    let name = properties::chrome_alias(name).unwrap_or(name);
    if let Some(mapping) = logical::logical(name) {
        let targets = logical::targets(mapping).into_iter();
        return targets.flat_map(longhands_of).collect();
    }
    let of = SHORTHANDS.iter().find(|(shorthand, _)| *shorthand == name);
    of.map_or(vec![name], |(_, longhands)| longhands.to_vec())
}

/// Whether `all` is not for it: custom properties and the two of direction.
fn is_outside_all(name: &str) -> bool {
    name.starts_with("--") || matches!(name, "direction" | "unicode-bidi" | "all")
}

/// Whether `name` sets all that `other` does.
pub fn sets_all_of(name: &str, other: &str) -> bool {
    if name == "all" {
        return other == "all" || !is_outside_all(other);
    }
    let all = longhands_of(name);
    longhands_of(other).iter().all(|one| all.contains(one))
}

/// Whether both set some property, so that the later one wins.
pub fn sets_some_of(name: &str, other: &str) -> bool {
    if name == "all" || other == "all" {
        return name == other || !is_outside_all(name) || !is_outside_all(other);
    }
    let all = longhands_of(name);
    longhands_of(other).iter().any(|one| all.contains(one))
}

/// Whether `value` is one that the property `name` takes, for a shorthand:
/// a wrong one sets none of what it is short for. None if the engine can't
/// tell: it reads all the values of the box's shorthands only. (Any other
/// property is its own, so it is as good as right.)
pub fn is_shorthand_value(name: &str, value: &str) -> Option<bool> {
    let name = properties::unprefixed(name);
    if name != "all" && longhands_of(name).len() < 2 {
        return Some(true);
    }
    let all_read = ["margin", "padding", "inset"]
        .iter()
        .any(|box_side| name.starts_with(box_side))
        || matches!(
            name,
            "gap"
                | "border"
                | "border-top"
                | "border-right"
                | "border-bottom"
                | "border-left"
                | "border-width"
                | "border-style"
                | "border-color"
        );
    match declaration::has_references(value) {
        // (What they are is only known later.)
        Some(true) => return Some(true),
        Some(false) => {}
        None => return Some(false),
    }
    let lower = value.to_ascii_lowercase();
    let Some(all) = super::parse_property_value(name, &lower) else {
        // (It may have what the engine doesn't know yet.)
        let is_known = all_read && !lower.split_ascii_whitespace().any(is_unknown_word);
        return is_known.then_some(false);
    };
    let mut is_sure = true;
    for one in &all {
        let is_right = match (properties::lookup(&one.name), &one.value) {
            (Some(ValueKind::Other) | None, _) => true,
            // (A word that the property doesn't have, kept as it was.)
            (Some(kind), Value::Keyword(word)) => {
                is_sure &= !is_unknown_word(word);
                kind.accepts_keyword(word) || is_unknown_word(word)
            }
            // (Only a zero is a length without its unit.)
            (Some(ValueKind::Length(_)), Value::Number(number)) => *number == 0.0,
            (Some(ValueKind::Length(_)), Value::Color(_)) => false,
            _ => true,
        };
        if !is_right {
            return all_read.then_some(false);
        }
    }
    is_sure.then_some(true)
}

/// Whether `word` of a value may be one that a browser knows and the engine
/// doesn't: a function, a number with some unit, a browser's own name.
fn is_unknown_word(word: &str) -> bool {
    let number = word.trim_start_matches(['+', '-', '.']);
    word.contains('(')
        || word.starts_with("-webkit-")
        || word == "anchor-center"
        || number.starts_with(|ch: char| ch.is_ascii_digit())
            && number.ends_with(|ch: char| ch.is_ascii_lowercase())
            && super::parse_property_value("margin-top", word).is_none_or(|all| {
                matches!(
                    all[..],
                    [Declaration {
                        value: Value::Keyword(_),
                        ..
                    }]
                )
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
    (
        "list-style",
        &["list-style-image", "list-style-position", "list-style-type"],
    ),
    (
        "margin",
        &["margin-top", "margin-right", "margin-bottom", "margin-left"],
    ),
    (
        "outline",
        &["outline-color", "outline-style", "outline-width"],
    ),
    (
        "mask",
        &[
            "mask-clip",
            "mask-composite",
            "mask-image",
            "mask-mode",
            "mask-origin",
            "mask-position-x",
            "mask-position-y",
            "mask-repeat",
            "mask-size",
        ],
    ),
    ("mask-position", &["mask-position-x", "mask-position-y"]),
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
            ("가: url(나;) 다\\", "가: url(나;) 다"),
            ("a: ); b: 1", "a: )| b: 1"),
        ] {
            assert_eq!(declaration_texts(text).join("|"), parts, "{text}");
        }
    }

    #[test]
    fn a_shorthand_refuses_what_is_surely_none_of_its_values() {
        for (name, value, takes) in [
            ("margin", "1px auto", Some(true)),
            ("margin", "AUTO", Some(true)),
            ("margin", "0", Some(true)),
            ("margin", "inherit", Some(true)),
            ("margin", "calc(1px + 2%)", Some(true)),
            ("margin", "var(--space)", Some(true)),
            ("margin", "var(space)", Some(false)),
            ("margin", "nonsense", Some(false)),
            ("margin", "5", Some(false)),
            ("margin", "1px 5", Some(false)),
            ("margin", "1px !important", Some(false)),
            ("margin-block", "1px auto", Some(true)),
            ("margin-block", "nonsense", Some(false)),
            ("margin-block", "red", Some(false)),
            ("border", "1px solid red", Some(true)),
            ("border", "0", Some(true)),
            ("border", "1px solid color-mix(in srgb, red, blue)", None),
            ("border", "1px solid -webkit-link", None),
            ("margin", "1cqw", None),
            ("border", "1px nonsense", Some(false)),
            // (Not all read by the engine, so it can't tell.)
            ("text-decoration", "underline dotted red", None),
            ("place-content", "center space-between", None),
            ("border-radius", "10px / 20px", None),
            ("transition", "all 1s", Some(true)),
            ("background", "#undefined", None),
            ("all", "nonsense", None),
            ("all", "inherit", Some(true)),
            ("color", "nonsense", Some(true)),
        ] {
            assert_eq!(is_shorthand_value(name, value), takes, "{name}: {value}");
        }
    }

    #[test]
    fn a_value_is_closed_and_is_only_one() {
        for (text, value) in [
            (" red ", Some("red")),
            ("translate(10px", Some("translate(10px)")),
            ("calc((1px + 2px", Some("calc((1px + 2px))")),
            ("url(a;b.png", Some("url(a;b.png)")),
            ("url(\"a.png", Some("url(\"a.png\")")),
            ("[a (b] c", Some("[a (b] c)]")),
            ("a\\", Some("a")),
            ("red /* ; ", Some("red")),
            ("", Some("")),
            ("red;", None),
            (";width: 1px", None),
            ("red; width: 1px", None),
        ] {
            assert_eq!(one_value(text).as_deref(), value, "{text}");
        }
    }

    #[test]
    fn names_of_one_property_are_one() {
        for (name, other, all, some) in [
            ("margin", "margin-top", true, true),
            ("margin-top", "margin", false, true),
            ("margin", "margin-inline", true, true),
            ("margin-inline", "margin-left", true, true),
            ("margin-inline", "margin-top", false, false),
            ("border", "border-inline-color", true, true),
            ("grid-gap", "gap", true, true),
            ("-webkit-transform", "transform", true, true),
            ("mask", "mask-position", true, true),
            ("all", "color", true, true),
            ("color", "all", false, true),
            ("all", "--x", false, false),
            ("--x", "--X", false, false),
        ] {
            assert_eq!(sets_all_of(name, other), all, "{name} {other}");
            assert_eq!(sets_some_of(name, other), some, "{name} {other}");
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
