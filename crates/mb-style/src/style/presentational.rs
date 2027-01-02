// Presentational HTML attribute translation. Maps the legacy
// `bgcolor`/`width`/`align`/`valign`/`border`/`cellspacing` attributes
// (and their `<font color>` cousins) into the equivalent CSS
// declarations, so the cascade can apply them just like any other
// stylesheet rule. The mapping runs at style time — once they land in
// the cascade as Specified Values, the rest of the engine (layout /
// render / queries) stays attribute-blind.
//
// Author CSS still wins because presentational hints are applied
// before matched declarations.

use crate::{css::Value, dom::ElementData};

use super::PropertyMap;

pub(super) fn presentational_hints(element: &ElementData) -> PropertyMap {
    let mut hints = PropertyMap::new();
    let tag = element.tag_name.as_str();

    // bgcolor → background-color, on every tag the historical HTML 4 spec
    // accepted (body/table/tr/td/th most often, but real pages put it on
    // <div> too). Keeping it tag-agnostic avoids whitelist drift.
    if let Some(color_str) = element.attributes.get("bgcolor")
        && let Some(color) = parse_html_color(color_str)
    {
        hints.insert("background-color".into(), Value::Color(color));
    }

    // <font color="..."> / <basefont color="..."> map to CSS color. Other tags
    // never used a `color` attribute, so the whitelist keeps a regular
    // `color="..."` on, say, an icon button from leaking into text color.
    if matches!(tag, "font" | "basefont")
        && let Some(color_str) = element.attributes.get("color")
        && let Some(color) = parse_html_color(color_str)
    {
        hints.insert("color".into(), Value::Color(color));
    }

    // width / height attribute → CSS width / height. Whitelisted to the tags
    // that historically accepted them as presentational hints; a stray
    // `<input width="...">` shouldn't suddenly resize the input via this
    // path (UA defaults already give inputs a fixed width).
    if matches!(
        tag,
        "img"
            | "table"
            | "td"
            | "th"
            | "col"
            | "colgroup"
            | "hr"
            | "iframe"
            | "video"
            | "embed"
            | "object"
    ) {
        if let Some(value) = element
            .attributes
            .get("width")
            .and_then(|s| html_dimension(s))
        {
            hints.insert("width".into(), value);
        }
        if let Some(value) = element
            .attributes
            .get("height")
            .and_then(|s| html_dimension(s))
        {
            hints.insert("height".into(), value);
        }
    }

    // An outer `<svg>`'s width / height attributes are presentation
    // attributes for CSS width / height (SVG 2 §8.4; Chrome): CSS lengths
    // — a bare number is px, `1em` icons follow the font, `%` the
    // container. Negative, non-finite or junk values are ignored (the
    // layout falls back to the viewBox ratio, then 300×150).
    if tag == "svg" {
        for name in ["width", "height"] {
            if let Some(value) = element
                .attributes
                .get(name)
                .and_then(|raw| svg_length(name, raw))
            {
                hints.insert(name.into(), value);
            }
        }
    }

    // align — meaning depends on the element. On floatable embeds (img,
    // table) "left"/"right" map to CSS float; on block / table-section
    // elements every keyword maps to text-align. We don't model "center"
    // for floatable embeds (modern CSS is `margin: auto`, but our layout
    // doesn't honor that automatically for floats).
    if let Some(raw_align) = element.attributes.get("align") {
        let align = raw_align.trim().to_ascii_lowercase();
        if matches!(tag, "img" | "table" | "figure") && matches!(align.as_str(), "left" | "right") {
            hints.insert("float".into(), Value::Keyword(align));
        } else if matches!(
            tag,
            "p" | "div"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "td"
                | "th"
                | "tr"
                | "tbody"
                | "thead"
                | "tfoot"
                | "caption"
        ) && matches!(align.as_str(), "left" | "right" | "center" | "justify")
        {
            hints.insert("text-align".into(), Value::Keyword(align));
        }
    }

    // valign on table cells → vertical-align. Only the four spec keywords
    // (top/middle/bottom/baseline) are accepted.
    if matches!(tag, "td" | "th" | "tr" | "tbody" | "thead" | "tfoot")
        && let Some(raw_valign) = element.attributes.get("valign")
    {
        let valign = raw_valign.trim().to_ascii_lowercase();
        if matches!(valign.as_str(), "top" | "middle" | "bottom" | "baseline") {
            hints.insert("vertical-align".into(), Value::Keyword(valign));
        }
    }

    // border on <img>/<table> → uniform border on all four sides plus a
    // solid style. `border="0"` is the most common case (image links that
    // explicitly drop the default link border) and our edge default of 0
    // already matches that, but emitting the explicit zero-length keeps
    // round-trip queries honest.
    if matches!(tag, "img" | "table")
        && let Some(width) = element
            .attributes
            .get("border")
            .and_then(|v| v.trim().parse::<f32>().ok())
    {
        for side in ["top", "right", "bottom", "left"] {
            hints.insert(
                format!("border-{side}"),
                Value::Length(width, crate::css::Unit::Px),
            );
        }
        if width > 0.0 {
            hints.insert("border-style".into(), Value::Keyword("solid".into()));
        }
    }

    // cellspacing on <table> → border-spacing. Only honored once table
    // layout lands; emitting the value now means the styled tree already
    // carries the correct number when we get there.
    if tag == "table"
        && let Some(spacing) = element
            .attributes
            .get("cellspacing")
            .and_then(|v| v.trim().parse::<f32>().ok())
    {
        hints.insert(
            "border-spacing".into(),
            Value::Length(spacing, crate::css::Unit::Px),
        );
    }

    hints
}

/// What a `width` or `height` attribute says, as HTML reads them ("rules for
/// parsing dimension values"): the number it starts with, a percentage when
/// a `%` follows it and px whatever else does. (Not a `2*` of `<col>`.)
pub fn html_dimension(raw: &str) -> Option<Value> {
    let raw = raw.trim_start();
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let whole = digits(raw);
    if whole == 0 {
        return None;
    }
    let fraction = raw[whole..]
        .strip_prefix('.')
        .map_or(0, |it| 1 + digits(it));
    let (number, rest) = raw.split_at(whole + fraction);
    let number = number.parse::<f32>().ok()?.min(super::MAX_CSS_LENGTH);
    match rest.chars().next() {
        Some('%') => Some(Value::Length(number, crate::css::Unit::Percent)),
        Some('*') => None,
        _ => Some(Value::Length(number, crate::css::Unit::Px)),
    }
}

fn parse_html_color(raw: &str) -> Option<crate::css::Color> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        return parse_hex_color_body(hex);
    }
    // Legacy HTML attributes also accept bare 6-digit hex without '#'
    // (`bgcolor="ffffff"`). Try that before falling back to named colors so
    // a value like "fff" doesn't get misrouted through the named lookup.
    if let Some(color) = parse_hex_color_body(trimmed) {
        return Some(color);
    }
    named_html_color(trimmed)
}

fn parse_hex_color_body(body: &str) -> Option<crate::css::Color> {
    // The byte-index slicing below is only sound on ASCII; a multibyte
    // attribute value of 3 or 6 bytes (`"한글"`) isn't hex anyway.
    if !body.is_ascii() {
        return None;
    }
    let bytes = body.as_bytes();
    let (r, g, b) = match bytes.len() {
        3 => (
            u8::from_str_radix(&body[0..1].repeat(2), 16).ok()?,
            u8::from_str_radix(&body[1..2].repeat(2), 16).ok()?,
            u8::from_str_radix(&body[2..3].repeat(2), 16).ok()?,
        ),
        6 => (
            u8::from_str_radix(&body[0..2], 16).ok()?,
            u8::from_str_radix(&body[2..4], 16).ok()?,
            u8::from_str_radix(&body[4..6], 16).ok()?,
        ),
        _ => return None,
    };
    Some(crate::css::Color { r, g, b, a: 255 })
}

fn named_html_color(name: &str) -> Option<crate::css::Color> {
    let lower = name.to_ascii_lowercase();
    let (r, g, b) = match lower.as_str() {
        // The HTML 4 named-color set, extended with the most common CSS
        // names that show up in legacy attributes. CSS3 has 140; this is
        // a survival subset, not a complete table.
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "lime" => (0, 255, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "cyan" | "aqua" => (0, 255, 255),
        "magenta" | "fuchsia" => (255, 0, 255),
        "silver" => (192, 192, 192),
        "gray" | "grey" => (128, 128, 128),
        "maroon" => (128, 0, 0),
        "olive" => (128, 128, 0),
        "purple" => (128, 0, 128),
        "teal" => (0, 128, 128),
        "navy" => (0, 0, 128),
        "orange" => (255, 165, 0),
        "pink" => (255, 192, 203),
        "brown" => (165, 42, 42),
        _ => return None,
    };
    Some(crate::css::Color { r, g, b, a: 255 })
}

/// An SVG `width`/`height` attribute as a CSS length (follow-up F1).
fn svg_length(name: &str, raw: &str) -> Option<Value> {
    let declarations = crate::css::parse_property_value(name, raw.trim())?;
    match declarations.into_iter().next()?.value {
        Value::Length(v, unit) if v.is_finite() && (0.0..=super::MAX_CSS_LENGTH).contains(&v) => {
            Some(Value::Length(v, unit))
        }
        Value::Number(v) if v.is_finite() && (0.0..=super::MAX_CSS_LENGTH).contains(&v) => {
            Some(Value::Length(v, crate::css::Unit::Px))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::parse_html_color;

    #[test]
    fn non_ascii_color_attribute_is_ignored_not_a_panic() {
        // Three or six *bytes* but multibyte characters: slicing by byte
        // index used to land inside a character and panic (any page with
        // `bgcolor="한글"` took the whole style pass down).
        for raw in ["한글", "#한글", "é1", "#é1", "ab€"] {
            assert_eq!(parse_html_color(raw), None, "{raw:?}");
        }
        assert!(parse_html_color("#fff").is_some());
        assert!(parse_html_color("ffffff").is_some());
    }
}
