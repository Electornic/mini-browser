// Generic CSS value parsing. `parse_value` is the fallback dispatch the
// per-property parsers fall through to when they don't have a custom
// shape (keywords, numbers, hex/named colors, the `rgb()` / `url()` /
// `var()` functions). Length / number tokenisers used by the shorthand
// and transform/shadow parsers live here too, alongside `length_with_unit`
// which maps a CSS dimension to a `Value::Length(_, Unit)`.

use cssparser::{Parser as CssParser, Token};

use super::color::{named_color, system_color};
use super::error::{convert_basic_error_at, convert_error, token_error};
use super::gradient::{parse_linear_gradient, parse_radial_gradient};
use super::{ClipBox, ClipEdge, ClipFunction, Color, ParseError, Unit, Value};

pub(super) fn parse_value<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    input.skip_whitespace();
    let position = input.position();
    let token = input
        .next()
        .map_err(|err| convert_basic_error_at(position.byte_index(), err))?
        .clone();

    let value = match token {
        Token::Hash(hex) | Token::IDHash(hex) => parse_hex_color_str(hex.as_ref(), input)?,
        Token::Number { value, .. } => Value::Number(value),
        Token::Percentage { unit_value, .. } => Value::Length(unit_value * 100.0, Unit::Percent),
        Token::Dimension { value, unit, .. } => length_with_unit(value, unit.as_ref()),
        Token::Ident(ident) => {
            let raw = ident.to_string();
            if let Some(color) = named_color(&raw) {
                Value::Color(color)
            } else if raw.eq_ignore_ascii_case("currentcolor") {
                // One spelling for the style pass to resolve (F2).
                Value::Keyword("currentcolor".into())
            } else {
                Value::Keyword(raw)
            }
        }
        Token::Function(name) => parse_function(name.as_ref(), input)?,
        // Unquoted URL: cssparser turns the entire `url(  /a/b  )` into a single
        // `UnquotedUrl` token (already trimmed of inner whitespace), so the
        // outer `Function("url")` route only fires on the quoted form.
        Token::UnquotedUrl(url) => Value::ImageUrl(url.to_string()),
        Token::QuotedString(s) => Value::Keyword(s.to_string()),
        other => {
            return Err(token_error(input, &other, "unexpected token in value"));
        }
    };

    Ok(value)
}

/// A system colour keyword (`CanvasText`, `ButtonFace`…) as its
/// light-theme colour (step 5b); any other value unchanged. Applied where a
/// colour is expected — colour-valued properties and the colour slots of
/// dedicated parsers — never in `parse_value` itself, since the names are
/// ordinary identifiers elsewhere (`transition-property: background`).
pub(super) fn system_color_value(value: Value) -> Value {
    match value {
        Value::Keyword(ref keyword) => system_color(keyword).map_or(value, Value::Color),
        other => other,
    }
}

/// [`parse_value`] in a colour slot: system colour keywords become colours.
pub(super) fn parse_color_value<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    parse_value(input).map(system_color_value)
}

pub(super) fn length_with_unit(value: f32, unit: &str) -> Value {
    match super::calc::length(value, unit) {
        Some((value, unit)) => Value::Length(value, unit),
        // Unsupported dimensions fall back to a keyword that mirrors the original
        // tokens so callers can still distinguish them at the cascade layer.
        None => Value::Keyword(format!("{value}{unit}")),
    }
}

fn parse_hex_color_str<'i>(hex: &str, input: &CssParser<'i>) -> Result<Value, ParseError> {
    // A hash token's value is an identifier and may be multibyte; the
    // length match and byte slicing below assume ASCII.
    let len = if hex.is_ascii() { hex.len() } else { 0 };
    let digit = |i: usize| -> Result<u8, ParseError> {
        let c = hex.as_bytes().get(i).copied().unwrap_or(b'x') as char;
        expand_hex(c)
    };
    let pair = |i: usize| -> Result<u8, ParseError> { parse_hex_pair(&hex[i..i + 2]) };
    // #rgb, #rgba (CSS Color 4 — follow-up F2), #rrggbb, #rrggbbaa.
    let (r, g, b, a) = match len {
        3 => (digit(0)?, digit(1)?, digit(2)?, 255),
        4 => (digit(0)?, digit(1)?, digit(2)?, digit(3)?),
        6 => (pair(0)?, pair(2)?, pair(4)?, 255),
        8 => (pair(0)?, pair(2)?, pair(4)?, pair(6)?),
        _ => {
            return Err(ParseError::new(
                input.position().byte_index(),
                "hex colors use 3, 4, 6 or 8 digits",
            ));
        }
    };
    Ok(Value::Color(Color { r, g, b, a }))
}

fn parse_hex_pair(pair: &str) -> Result<u8, ParseError> {
    u8::from_str_radix(pair, 16)
        .map_err(|_| ParseError::new(0, format!("invalid hex color pair '{pair}'")))
}

fn expand_hex(ch: char) -> Result<u8, ParseError> {
    let mut pair = String::with_capacity(2);
    pair.push(ch);
    pair.push(ch);
    parse_hex_pair(&pair)
}

thread_local! {
    /// How many `parse_function` calls are open on this thread: value
    /// functions nest through `parse_value` (`light-dark(light-dark(…))`,
    /// gradient stops), each a recursion.
    static FUNCTION_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Drive a function-call value (`rgb()`, `linear-gradient()`, etc). The caller
/// has already consumed the leading `Function(name)` token, so we open a nested
/// block and route by name.
fn parse_function<'i>(name: &str, input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    // Bounded like the `var()` walks (Robustness Rule 2 — an overflow is an
    // abort): past `MAX_VAR_NESTING` the value is invalid.
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            FUNCTION_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
        }
    }
    let depth = FUNCTION_DEPTH.with(|d| {
        d.set(d.get() + 1);
        d.get()
    });
    let _leave = Leave;
    if depth > super::MAX_VAR_NESTING {
        return Err(ParseError::new(
            input.position().byte_index(),
            "functions nested too deeply",
        ));
    }
    let lower = name.to_ascii_lowercase();
    if super::calc::is_math_function(&lower) {
        // Step 5a. Same depth cap: the calc parser counts its own levels.
        return input
            .parse_nested_block(|inner| {
                super::calc::parse_math_function(&lower, inner).ok_or_else(|| {
                    cssparser::ParseError::custom(ParseError::new(
                        inner.position().byte_index(),
                        "invalid math function",
                    ))
                })
            })
            .map_err(convert_error);
    }
    input
        .parse_nested_block(|inner| {
            let result: Result<Value, ParseError> = match lower.as_str() {
                // CSS Color 4: `rgba()`/`hsla()` are the same functions.
                "rgb" | "rgba" => parse_rgb_function(inner),
                "hsl" | "hsla" => parse_hsl_function(inner),
                "linear-gradient" => parse_linear_gradient(inner),
                "radial-gradient" => parse_radial_gradient(inner),
                "url" => parse_url_function(inner),
                "light-dark" => parse_light_dark(inner),
                other => Err(ParseError::new(
                    inner.position().byte_index(),
                    format!("unsupported function '{other}'"),
                )),
            };
            result.map_err(cssparser::ParseError::custom)
        })
        .map_err(convert_error)
}

/// `light-dark(<light>, <dark>)` → the light value: the engine renders the
/// light scheme only (step 1b). Both arguments must parse.
fn parse_light_dark<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    let light = parse_color_value(input)?;
    expect_token_comma(input)?;
    parse_color_value(input)?;
    input.skip_whitespace();
    input
        .expect_exhausted()
        .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
    Ok(light)
}

/// `font-family`: a comma list of family names — a quoted string, or one
/// or more identifiers joined by single spaces (`Apple SD Gothic Neo`).
/// Generic families (`monospace`) are names like any other here.
pub(super) fn parse_font_family<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    let mut families = Vec::new();
    loop {
        input.skip_whitespace();
        let position = input.position().byte_index();
        let mut words: Vec<String> = Vec::new();
        loop {
            input.skip_whitespace();
            let state = input.state();
            match input.next() {
                Ok(Token::QuotedString(s)) if words.is_empty() => {
                    words.push(s.to_string());
                    break;
                }
                Ok(Token::Ident(ident)) => words.push(ident.to_string()),
                _ => {
                    input.reset(&state);
                    break;
                }
            }
        }
        if words.is_empty() {
            return Err(ParseError::new(
                position,
                "font-family: expected a family name",
            ));
        }
        families.push(words.join(" "));
        input.skip_whitespace();
        if input.is_exhausted() {
            return Ok(Value::FontFamilies(families));
        }
        expect_token_comma(input)?;
    }
}

/// Properties the engine accepts and keeps but nothing downstream reads
/// (step 1b "parse-only": `transition*`, `animation*` and their `-webkit-`
/// forms): any token sequence, stored as its source text, so they stop
/// counting as dropped declarations.
pub(super) fn is_parse_only(name: &str) -> bool {
    let name = name.strip_prefix("-webkit-").unwrap_or(name);
    name.starts_with("transition") || name.starts_with("animation")
}

pub(super) fn parse_raw<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    input.skip_whitespace();
    let start = input.position();
    while input.next().is_ok() {}
    let raw = input.slice_from(start).trim().to_string();
    if raw.is_empty() {
        return Err(ParseError::new(start.byte_index(), "empty value"));
    }
    Ok(Value::Keyword(raw))
}

/// `clip: rect(<top>, <right>, <bottom>, <left>)` (commas or spaces;
/// lengths or `auto`) and `clip-path: inset(<1–4 lengths> [round …]?)`
/// (step 1b — kept for step 3's clipping). Anything else goes through the
/// generic single-token parser (`auto`, `none`).
pub(super) fn parse_clip<'i>(name: &str, input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    let function = if name == "clip" { "rect" } else { "inset" };
    let state = input.state();
    let is_function =
        matches!(input.next(), Ok(Token::Function(f)) if f.eq_ignore_ascii_case(function));
    if !is_function {
        input.reset(&state);
        return parse_value(input);
    }
    let edges = input
        .parse_nested_block(|inner| {
            parse_clip_edges(function, inner).map_err(cssparser::ParseError::custom)
        })
        .map_err(convert_error)?;
    Ok(Value::ClipBox(ClipBox {
        function: if function == "rect" {
            ClipFunction::Rect
        } else {
            ClipFunction::Inset
        },
        edges,
    }))
}

fn parse_clip_edges<'i>(
    function: &str,
    input: &mut CssParser<'i>,
) -> Result<[ClipEdge; 4], ParseError> {
    let mut edges = Vec::new();
    loop {
        input.skip_whitespace();
        if function == "inset"
            && input
                .try_parse(|i| i.expect_ident_matching("round"))
                .is_ok()
        {
            // Corner radii: parsed, not kept (rounded clipping is out of scope).
            while input.next().is_ok() {}
            break;
        }
        if input.is_exhausted() || edges.len() == 4 {
            break;
        }
        if function == "rect" && !edges.is_empty() {
            let _ = input.try_parse(|i| i.expect_comma());
            input.skip_whitespace();
        }
        if function == "rect" && input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
            edges.push(ClipEdge::Auto);
            continue;
        }
        edges.push(match parse_length_or_number(input)? {
            Value::Number(0.0) => ClipEdge::Length(0.0, Unit::Px),
            Value::Length(v, unit) => ClipEdge::Length(v, unit),
            _ => {
                return Err(ParseError::new(
                    input.position().byte_index(),
                    "clip: expected a length",
                ));
            }
        });
    }
    input.skip_whitespace();
    input
        .expect_exhausted()
        .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
    match (function, edges.as_slice()) {
        ("rect", [t, r, b, l]) => Ok([*t, *r, *b, *l]),
        ("inset", [v]) => Ok([*v; 4]),
        ("inset", [v, h]) => Ok([*v, *h, *v, *h]),
        ("inset", [t, h, b]) => Ok([*t, *h, *b, *h]),
        ("inset", [t, r, b, l]) => Ok([*t, *r, *b, *l]),
        _ => Err(ParseError::new(
            input.position().byte_index(),
            "clip: wrong number of edges",
        )),
    }
}

/// One `rgb()`/`hsl()` component as written: a number, a percentage, an
/// angle (hue only), or `none` (modern syntax only).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Component {
    Number(f32),
    Percent(f32),
    Degrees(f32),
    None,
}

fn parse_component<'i>(input: &mut CssParser<'i>) -> Result<Component, ParseError> {
    input.skip_whitespace();
    let pos = input.position().byte_index();
    let token = input
        .next()
        .map_err(|err| convert_basic_error_at(pos, err))?
        .clone();
    let component = match token {
        Token::Number { value, .. } => Component::Number(value),
        Token::Percentage { unit_value, .. } => Component::Percent(unit_value * 100.0),
        Token::Dimension {
            value, ref unit, ..
        } => {
            let degrees = match unit.to_ascii_lowercase().as_str() {
                "deg" => value,
                "rad" => value.to_degrees(),
                "grad" => value * 0.9,
                "turn" => value * 360.0,
                _ => return Err(token_error(input, &token, "invalid colour component unit")),
            };
            Component::Degrees(degrees)
        }
        Token::Ident(ref ident) if ident.eq_ignore_ascii_case("none") => Component::None,
        other => return Err(token_error(input, &other, "invalid colour component")),
    };
    match component {
        Component::Number(v) | Component::Percent(v) | Component::Degrees(v) if !v.is_finite() => {
            Err(ParseError::new(pos, "non-finite colour component"))
        }
        _ => Ok(component),
    }
}

/// The components of an `rgb()`/`hsl()` argument list (CSS Color 4 §4.1,
/// compat round 4 step 5b): three, then an optional alpha — after a comma
/// in the legacy syntax (`rgb(1, 2, 3, .5)`), after `/` in the modern one
/// (`rgb(1 2 3 / 50%)`). `none` only in the modern syntax.
fn parse_color_components<'i>(
    input: &mut CssParser<'i>,
) -> Result<([Component; 3], Option<Component>, bool), ParseError> {
    let first = parse_component(input)?;
    input.skip_whitespace();
    let legacy = input.try_parse(|i| i.expect_comma()).is_ok();
    let second = parse_component(input)?;
    if legacy {
        expect_token_comma(input)?;
    }
    let third = parse_component(input)?;
    input.skip_whitespace();
    let alpha = if legacy {
        if input.try_parse(|i| i.expect_comma()).is_ok() {
            Some(parse_component(input)?)
        } else {
            None
        }
    } else if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        Some(parse_component(input)?)
    } else {
        None
    };
    input.skip_whitespace();
    input
        .expect_exhausted()
        .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
    let components = [first, second, third];
    if legacy
        && components
            .iter()
            .chain(alpha.iter())
            .any(|c| matches!(c, Component::None))
    {
        return Err(ParseError::new(
            input.position().byte_index(),
            "`none` needs the modern (space) syntax",
        ));
    }
    Ok((components, alpha, legacy))
}

/// Alpha: a number (0–1) or a percentage, clamped; `none` = 0.
fn alpha_byte(alpha: Option<Component>, input: &CssParser<'_>) -> Result<u8, ParseError> {
    let a = match alpha {
        None => 1.0,
        Some(Component::Number(v)) => v,
        Some(Component::Percent(v)) => v / 100.0,
        Some(Component::None) => 0.0,
        Some(Component::Degrees(_)) => {
            return Err(ParseError::new(
                input.position().byte_index(),
                "alpha takes a number or a percentage",
            ));
        }
    };
    Ok((a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// `rgb()`/`rgba()`: numbers 0–255 or percentages (the legacy comma
/// syntax can't mix the two), clamped; `none` = 0.
fn parse_rgb_function<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    let (components, alpha, legacy) = parse_color_components(input)?;
    if legacy {
        let percents = components
            .iter()
            .filter(|c| matches!(c, Component::Percent(_)))
            .count();
        if percents != 0 && percents != 3 {
            return Err(ParseError::new(
                input.position().byte_index(),
                "rgb(): the comma syntax can't mix numbers and percentages",
            ));
        }
    }
    let mut channels = [0u8; 3];
    for (channel, component) in channels.iter_mut().zip(components) {
        let value = match component {
            Component::Number(v) => v,
            Component::Percent(v) => v * 255.0 / 100.0,
            Component::None => 0.0,
            Component::Degrees(_) => {
                return Err(ParseError::new(
                    input.position().byte_index(),
                    "rgb(): an angle is no channel",
                ));
            }
        };
        *channel = value.clamp(0.0, 255.0).round() as u8;
    }
    let [r, g, b] = channels;
    Ok(Value::Color(Color {
        r,
        g,
        b,
        a: alpha_byte(alpha, input)?,
    }))
}

/// `hsl()`/`hsla()`: a hue (number = degrees, or an angle), saturation and
/// lightness as percentages — the modern syntax also takes plain numbers
/// (the same scale) and `none` (= 0).
fn parse_hsl_function<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    let (components, alpha, legacy) = parse_color_components(input)?;
    let [hue, saturation, lightness] = components;
    let invalid = |message: &'static str| ParseError::new(input.position().byte_index(), message);
    let hue = match hue {
        Component::Number(v) | Component::Degrees(v) => v,
        Component::None => 0.0,
        Component::Percent(_) => return Err(invalid("hsl(): the hue is no percentage")),
    };
    let percent = |c: Component| match c {
        Component::Percent(v) => Ok(v),
        Component::Number(v) if !legacy => Ok(v),
        Component::None => Ok(0.0),
        _ => Err(invalid("hsl(): saturation and lightness are percentages")),
    };
    let (s, l) = (
        (percent(saturation)? / 100.0).clamp(0.0, 1.0),
        (percent(lightness)? / 100.0).clamp(0.0, 1.0),
    );
    let [r, g, b] = hsl_to_rgb(hue, s, l);
    Ok(Value::Color(Color {
        r,
        g,
        b,
        a: alpha_byte(alpha, input)?,
    }))
}

/// CSS Color 4 §7.1 `hslToRgb`, channels rounded to bytes.
fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let hue = hue.rem_euclid(360.0);
    let channel = |n: f32| {
        let k = (n + hue / 30.0).rem_euclid(12.0);
        let a = saturation * lightness.min(1.0 - lightness);
        let v = lightness - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (v * 255.0).clamp(0.0, 255.0).round() as u8
    };
    [channel(0.0), channel(8.0), channel(4.0)]
}

fn expect_token_comma<'i>(input: &mut CssParser<'i>) -> Result<(), ParseError> {
    input.skip_whitespace();
    let pos = input.position().byte_index();
    input
        .expect_comma()
        .map_err(|err| convert_basic_error_at(pos, err))
}

fn parse_url_function<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    // Inside the nested block opened by `Function("url")`. The token for the URL
    // is either an `UnquotedUrl` (cssparser already trimmed surrounding
    // whitespace) or a `QuotedString`. Anything else is a parse error.
    input.skip_whitespace();
    let pos = input.position().byte_index();
    let token = input
        .next()
        .map_err(|err| convert_basic_error_at(pos, err))?
        .clone();
    let url = match token {
        Token::UnquotedUrl(url) => url.to_string(),
        Token::QuotedString(url) => url.to_string(),
        other => {
            return Err(token_error(input, &other, "expected URL token"));
        }
    };
    input.skip_whitespace();
    Ok(Value::ImageUrl(url))
}

/// Parse a single number-or-length token where a leading sign is allowed. Used
/// by transform / shadow / flex / border-radius — anywhere we want to accept
/// `-10px` or `1.5` without the generic `parse_value` machinery.
pub(super) fn parse_length_or_number<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    input.skip_whitespace();
    let pos = input.position().byte_index();
    let token = input
        .next()
        .map_err(|err| convert_basic_error_at(pos, err))?
        .clone();
    match token {
        Token::Number { value, .. } => Ok(Value::Number(value)),
        Token::Percentage { unit_value, .. } => {
            Ok(Value::Length(unit_value * 100.0, Unit::Percent))
        }
        Token::Dimension { value, unit, .. } => Ok(length_with_unit(value, unit.as_ref())),
        // `calc()`/`min()`/`max()`/`clamp()` (step 5a): a number, a length
        // or a `Calc`.
        Token::Function(name) if super::calc::is_math_function(&name) => {
            parse_function(name.as_ref(), input)
        }
        other => Err(token_error(input, &other, "expected a length or number")),
    }
}

pub(super) fn parse_length_token<'i>(input: &mut CssParser<'i>) -> Result<f32, ParseError> {
    match parse_length_or_number(input)? {
        // Read as px (shadows): a viewport unit or a `Calc` would be wrong
        // here, so they stay invalid as before step 5a.
        Value::Length(_, Unit::Vw | Unit::Vh | Unit::Vmin | Unit::Vmax) => Err(ParseError::new(
            input.position().byte_index(),
            "viewport units are not read here",
        )),
        Value::Length(v, _) => Ok(v),
        Value::Number(v) => Ok(v),
        other => Err(ParseError::new(
            input.position().byte_index(),
            format!("expected a length token, got {other:?}"),
        )),
    }
}

/// `true` if the next token opens `calc()`/`min()`/`max()`/`clamp()`.
pub(super) fn peek_math_function<'i>(input: &mut CssParser<'i>) -> bool {
    let saved = input.state();
    let result =
        matches!(input.next(), Ok(Token::Function(name)) if super::calc::is_math_function(name));
    input.reset(&saved);
    result
}

/// `true` if the next token can begin a numeric value (number, dimension,
/// percentage). Used by shadow / flex parsers that greedily consume a variable
/// number of leading lengths.
pub(super) fn peek_starts_length<'i>(input: &mut CssParser<'i>) -> bool {
    let saved = input.state();
    let result = match input.next() {
        Ok(Token::Number { .. }) | Ok(Token::Dimension { .. }) | Ok(Token::Percentage { .. }) => {
            true
        }
        Ok(Token::Function(name)) => super::calc::is_math_function(name),
        _ => false,
    };
    input.reset(&saved);
    result
}
