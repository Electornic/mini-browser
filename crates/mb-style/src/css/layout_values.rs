// Layout-value shorthands of compat round 4 step 5a (docs/compat-round4.md
// "5단계 — CSS 값"): two-value `gap` (and the legacy `grid-gap`), two-value
// `overflow`, `flex-flow` and `aspect-ratio`. `grid-area` and the grid
// line pairs live in `grid.rs`. Each expander lists its longhands in
// `css::longhands_of` too, so CSS-wide keywords and `var()` reach them.

use cssparser::{Parser as CssParser, Token};

use super::error::convert_basic_error_at;
use super::parse::parse_length_or_number;
use super::{Declaration, ParseError, Unit, Value};

fn decl(name: &str, value: Value) -> Declaration {
    Declaration {
        name: name.to_string(),
        value,
        important: false,
    }
}

fn exhausted<'i>(input: &mut CssParser<'i>) -> Result<(), ParseError> {
    input.skip_whitespace();
    input
        .expect_exhausted()
        .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))
}

fn invalid<'i>(input: &CssParser<'i>, message: &'static str) -> ParseError {
    ParseError::new(input.position().byte_index(), message)
}

// -----------------------------------------------------------------------------
// gap: <row-gap> <column-gap>?
// -----------------------------------------------------------------------------

/// `gap` / `grid-gap`: one or two of `normal | <length-percentage [0,∞]>`
/// → `row-gap`, `column-gap` (one value sets both).
pub(super) fn parse_gap_shorthand<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let row = parse_gap_value(input)?;
    input.skip_whitespace();
    let column = if input.is_exhausted() {
        row.clone()
    } else {
        parse_gap_value(input)?
    };
    exhausted(input)?;
    Ok(vec![decl("row-gap", row), decl("column-gap", column)])
}

fn parse_gap_value<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    input.skip_whitespace();
    if input
        .try_parse(|i| i.expect_ident_matching("normal"))
        .is_ok()
    {
        return Ok(Value::Keyword("normal".into()));
    }
    match parse_length_or_number(input)? {
        Value::Number(0.0) => Ok(Value::Length(0.0, Unit::Px)),
        Value::Length(n, _) if n < 0.0 => Err(invalid(input, "gap: negative length")),
        length @ (Value::Length(..) | Value::Calc(_)) => Ok(length),
        _ => Err(invalid(input, "gap: expected a length")),
    }
}

// -----------------------------------------------------------------------------
// overflow: <overflow-x> <overflow-y>?
// -----------------------------------------------------------------------------

const OVERFLOW_KEYWORDS: [&str; 6] = ["visible", "hidden", "clip", "scroll", "auto", "overlay"];

/// `overflow`: one or two keywords → `overflow-x`, `overflow-y` (x first;
/// one value sets both). The computed-value rule between the axes
/// (`visible`/`clip` next to a scrolling axis) is the style pass's
/// (`style::resolve_overflow_axes`) — the axes can come from different
/// declarations.
pub(super) fn parse_overflow_shorthand<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let x = parse_overflow_keyword(input)?;
    input.skip_whitespace();
    let y = if input.is_exhausted() {
        x.clone()
    } else {
        parse_overflow_keyword(input)?
    };
    exhausted(input)?;
    Ok(vec![
        decl("overflow-x", Value::Keyword(x)),
        decl("overflow-y", Value::Keyword(y)),
    ])
}

fn parse_overflow_keyword<'i>(input: &mut CssParser<'i>) -> Result<String, ParseError> {
    input.skip_whitespace();
    let pos = input.position().byte_index();
    let ident = input
        .expect_ident_cloned()
        .map_err(|e| convert_basic_error_at(pos, e))?
        .to_ascii_lowercase();
    OVERFLOW_KEYWORDS
        .contains(&ident.as_str())
        .then_some(ident)
        .ok_or_else(|| ParseError::new(pos, "overflow: unknown keyword"))
}

// -----------------------------------------------------------------------------
// flex-flow: <flex-direction> || <flex-wrap>
// -----------------------------------------------------------------------------

/// `flex-flow`: a direction and/or a wrap keyword in either order, each at
/// most once; an omitted one is its initial value (`row` / `nowrap`).
pub(super) fn parse_flex_flow_shorthand<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    const DIRECTIONS: [&str; 4] = ["row", "row-reverse", "column", "column-reverse"];
    const WRAPS: [&str; 3] = ["nowrap", "wrap", "wrap-reverse"];
    let mut direction = None;
    let mut wrap = None;
    loop {
        input.skip_whitespace();
        if input.is_exhausted() {
            break;
        }
        let pos = input.position().byte_index();
        let ident = input
            .expect_ident_cloned()
            .map_err(|e| convert_basic_error_at(pos, e))?
            .to_ascii_lowercase();
        let slot = if DIRECTIONS.contains(&ident.as_str()) {
            &mut direction
        } else if WRAPS.contains(&ident.as_str()) {
            &mut wrap
        } else {
            return Err(ParseError::new(pos, "flex-flow: unknown keyword"));
        };
        if slot.replace(ident).is_some() {
            return Err(ParseError::new(pos, "flex-flow: repeated component"));
        }
    }
    if direction.is_none() && wrap.is_none() {
        return Err(invalid(input, "flex-flow: no value"));
    }
    Ok(vec![
        decl(
            "flex-direction",
            Value::Keyword(direction.unwrap_or_else(|| "row".into())),
        ),
        decl(
            "flex-wrap",
            Value::Keyword(wrap.unwrap_or_else(|| "nowrap".into())),
        ),
    ])
}

// -----------------------------------------------------------------------------
// aspect-ratio: auto || <ratio>
// -----------------------------------------------------------------------------

/// `aspect-ratio`: `auto`, `<ratio>` (`w / h` or one number) or both →
/// `Number(w / h)`, or `Keyword("auto")`. A degenerate ratio (a 0 side)
/// behaves as `auto` (css-sizing-4 §5.1), so it is stored as `auto`.
/// `auto && <ratio>` keeps the ratio: it differs only for a replaced
/// element with a natural ratio, and the engine's replaced boxes have none
/// (their size is the `width`/`height` attributes or 200×150).
pub(super) fn parse_aspect_ratio<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    let mut auto = false;
    let mut ratio = None;
    loop {
        input.skip_whitespace();
        if input.is_exhausted() {
            break;
        }
        if !auto && input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
            auto = true;
            continue;
        }
        if ratio.is_some() {
            return Err(invalid(input, "aspect-ratio: unexpected token"));
        }
        let width = parse_ratio_number(input)?;
        input.skip_whitespace();
        let height = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
            parse_ratio_number(input)?
        } else {
            1.0
        };
        ratio = Some((width, height));
    }
    match ratio {
        None if auto => Ok(Value::Keyword("auto".into())),
        None => Err(invalid(input, "aspect-ratio: no value")),
        Some((w, h)) if w == 0.0 || h == 0.0 || !(w / h).is_finite() => {
            Ok(Value::Keyword("auto".into()))
        }
        Some((w, h)) => Ok(Value::Number(w / h)),
    }
}

fn parse_ratio_number<'i>(input: &mut CssParser<'i>) -> Result<f32, ParseError> {
    input.skip_whitespace();
    let pos = input.position().byte_index();
    match input.next().map_err(|e| convert_basic_error_at(pos, e))? {
        Token::Number { value, .. } if *value >= 0.0 && value.is_finite() => Ok(*value),
        _ => Err(ParseError::new(
            pos,
            "aspect-ratio: expected a non-negative number",
        )),
    }
}
