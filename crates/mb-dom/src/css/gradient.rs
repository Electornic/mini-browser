// `linear-gradient(...)` / `radial-gradient(...)` value parsers. Both feed
// into the same `Value::Gradient(Gradient { kind, stops })` shape. Linear
// takes an angle or a `to <side> [<side>]` direction (compat round 4
// 5c-3); radial takes `[<shape> || <size>] [at <position>]`, of which the
// painter uses the centre. Stops are a colour and 0–2 positions.

use cssparser::{Parser as CssParser, Token};

use super::error::{convert_basic_error_at, token_error};
use super::parse::{parse_color_value, parse_length_or_number};
use super::{
    ColorStop, Gradient, GradientCenter, GradientDirection, GradientKind, ParseError, StopPosition,
    Unit, Value,
};

pub(super) fn parse_linear_gradient<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    input.skip_whitespace();
    let direction = if let Ok(direction) = input.try_parse(parse_direction) {
        input.skip_whitespace();
        let comma_pos = input.position().byte_index();
        input
            .expect_comma()
            .map_err(|err| convert_basic_error_at(comma_pos, err))?;
        direction
    } else {
        GradientDirection::ToBottom
    };
    let stops = parse_gradient_stops(input, "linear-gradient")?;
    Ok(Value::Gradient(Gradient {
        kind: GradientKind::Linear(direction),
        stops,
    }))
}

/// `<angle> | to <side> [<side>]`.
fn parse_direction<'i>(input: &mut CssParser<'i>) -> Result<GradientDirection, ParseError> {
    let pos = input.position().byte_index();
    let token = input
        .next()
        .map_err(|err| convert_basic_error_at(pos, err))?
        .clone();
    match token {
        Token::Dimension {
            value, ref unit, ..
        } if value.is_finite() => {
            let degrees = match unit.to_ascii_lowercase().as_str() {
                "deg" => value,
                "rad" => value.to_degrees(),
                "grad" => value * 0.9,
                "turn" => value * 360.0,
                _ => return Err(ParseError::new(pos, "gradient: unknown angle unit")),
            };
            Ok(GradientDirection::Angle(degrees))
        }
        // A bare `0` is an angle here.
        Token::Number { value: 0.0, .. } => Ok(GradientDirection::Angle(0.0)),
        Token::Ident(ref ident) if ident.eq_ignore_ascii_case("to") => {
            let mut horizontal = None;
            let mut vertical = None;
            for _ in 0..2 {
                input.skip_whitespace();
                let side = input.try_parse(|i| {
                    i.expect_ident_cloned()
                        .map(|s| s.to_ascii_lowercase())
                        .map_err(|_| ())
                });
                match side.as_deref() {
                    Ok("left") if horizontal.is_none() => horizontal = Some(false),
                    Ok("right") if horizontal.is_none() => horizontal = Some(true),
                    Ok("top") if vertical.is_none() => vertical = Some(false),
                    Ok("bottom") if vertical.is_none() => vertical = Some(true),
                    Ok(_) => return Err(ParseError::new(pos, "gradient: bad direction")),
                    Err(()) => break,
                }
            }
            match (horizontal, vertical) {
                (None, Some(false)) => Ok(GradientDirection::ToTop),
                (None, Some(true)) => Ok(GradientDirection::ToBottom),
                (Some(false), None) => Ok(GradientDirection::ToLeft),
                (Some(true), None) => Ok(GradientDirection::ToRight),
                (Some(right), Some(bottom)) => Ok(GradientDirection::Corner { right, bottom }),
                (None, None) => Err(ParseError::new(pos, "gradient: `to` needs a side")),
            }
        }
        other => Err(token_error(input, &other, "gradient: not a direction")),
    }
}

pub(super) fn parse_radial_gradient<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    input.skip_whitespace();
    let at = match input.try_parse(parse_radial_prelude) {
        Ok(at) => {
            input.skip_whitespace();
            let comma_pos = input.position().byte_index();
            input
                .expect_comma()
                .map_err(|err| convert_basic_error_at(comma_pos, err))?;
            at
        }
        Err(_) => GradientCenter::CENTER,
    };
    let stops = parse_gradient_stops(input, "radial-gradient")?;
    Ok(Value::Gradient(Gradient {
        kind: GradientKind::Radial { at },
        stops,
    }))
}

/// `[<shape> || <size>]? [at <position>]?` before the first comma — at
/// least one part. Returns the centre.
fn parse_radial_prelude<'i>(input: &mut CssParser<'i>) -> Result<GradientCenter, ParseError> {
    const SIZES: [&str; 4] = [
        "closest-side",
        "closest-corner",
        "farthest-side",
        "farthest-corner",
    ];
    let start = input.position().byte_index();
    let mut parts = 0;
    let mut lengths = 0;
    let mut at = GradientCenter::CENTER;
    loop {
        input.skip_whitespace();
        let state = input.state();
        match input.next() {
            Ok(Token::Ident(ident)) => {
                let ident = ident.to_ascii_lowercase();
                if ident == "at" {
                    at = parse_center(input)?;
                    parts += 1;
                    break;
                }
                if !(ident == "circle" || ident == "ellipse" || SIZES.contains(&ident.as_str())) {
                    return Err(ParseError::new(start, "radial-gradient: bad shape or size"));
                }
                parts += 1;
            }
            Ok(Token::Dimension { .. } | Token::Percentage { .. } | Token::Number { .. })
                if lengths < 2 =>
            {
                lengths += 1;
                parts += 1;
            }
            Ok(Token::Function(name)) if super::calc::is_math_function(name) && lengths < 2 => {
                input.reset(&state);
                parse_length_or_number(input)?;
                lengths += 1;
                parts += 1;
            }
            _ => {
                input.reset(&state);
                break;
            }
        }
    }
    if parts == 0 {
        return Err(ParseError::new(start, "radial-gradient: no prelude"));
    }
    Ok(at)
}

/// `at <position>`: one or two keywords / percentages / lengths (the
/// four-value form with offsets isn't modelled — dropped).
fn parse_center<'i>(input: &mut CssParser<'i>) -> Result<GradientCenter, ParseError> {
    let mut parts: Vec<(Option<bool>, (f32, f32))> = Vec::new();
    for _ in 0..2 {
        input.skip_whitespace();
        let state = input.state();
        let pos = input.position().byte_index();
        let part = match input.next().cloned() {
            Ok(Token::Ident(ident)) => match ident.to_ascii_lowercase().as_str() {
                "left" => (Some(true), (0.0, 0.0)),
                "right" => (Some(true), (1.0, 0.0)),
                "top" => (Some(false), (0.0, 0.0)),
                "bottom" => (Some(false), (1.0, 0.0)),
                "center" => (None, (0.5, 0.0)),
                _ => return Err(ParseError::new(pos, "gradient: bad position")),
            },
            Ok(Token::Percentage { unit_value, .. }) => (None, (unit_value, 0.0)),
            Ok(_) => {
                input.reset(&state);
                match parse_length_or_number(input) {
                    Ok(Value::Length(v, Unit::Px)) => (None, (0.0, v)),
                    Ok(Value::Number(0.0)) => (None, (0.0, 0.0)),
                    _ => return Err(ParseError::new(pos, "gradient: bad position")),
                }
            }
            Err(_) => {
                input.reset(&state);
                break;
            }
        };
        parts.push(part);
    }
    match parts.as_slice() {
        [] => Err(ParseError::new(
            input.position().byte_index(),
            "gradient: `at` needs a position",
        )),
        // One value: a vertical keyword sets y (x centred), else x.
        [(Some(false), y)] => Ok(GradientCenter {
            x: (0.5, 0.0),
            y: *y,
        }),
        [(_, x)] => Ok(GradientCenter {
            x: *x,
            y: (0.5, 0.0),
        }),
        // Two: keywords may come in either order.
        [(Some(false), y), (_, x)] | [(_, x), (Some(false), y)] => {
            Ok(GradientCenter { x: *x, y: *y })
        }
        [(_, x), (_, y)] => Ok(GradientCenter { x: *x, y: *y }),
        _ => Err(ParseError::new(
            input.position().byte_index(),
            "gradient: bad position",
        )),
    }
}

fn parse_gradient_stops<'i>(
    input: &mut CssParser<'i>,
    label: &str,
) -> Result<Vec<ColorStop>, ParseError> {
    let mut stops = Vec::new();
    loop {
        input.skip_whitespace();
        // A colour hint (a lone position between two stops): accepted, not
        // modelled — the transition stays linear.
        if !stops.is_empty() && input.try_parse(parse_stop_position).is_ok() {
            input.skip_whitespace();
            input
                .expect_comma()
                .map_err(|err| convert_basic_error_at(input.position().byte_index(), err))?;
            continue;
        }
        stops.extend(parse_color_stop(input)?);
        input.skip_whitespace();
        // We're inside `parse_nested_block`, so `next()` returns `Err` once we
        // hit the closing `)`. A comma means another stop follows; anything
        // else (including end-of-block) ends the list.
        let probe = input.state();
        match input.next() {
            Ok(Token::Comma) => continue,
            Ok(other) => {
                let other = other.clone();
                return Err(token_error(
                    input,
                    &other,
                    &format!("expected ',' or ')' in {label}"),
                ));
            }
            Err(_) => {
                input.reset(&probe);
                break;
            }
        }
    }
    if stops.len() < 2 {
        return Err(ParseError::new(
            input.position().byte_index(),
            format!("{label} requires at least two color stops"),
        ));
    }
    Ok(stops)
}

/// A colour and up to two positions (`red 10% 20%` = two stops).
fn parse_color_stop<'i>(input: &mut CssParser<'i>) -> Result<Vec<ColorStop>, ParseError> {
    let color = match parse_color_value(input)? {
        Value::Color(color) => color,
        other => {
            return Err(ParseError::new(
                input.position().byte_index(),
                format!("expected a color in gradient stop, got {other:?}"),
            ));
        }
    };
    let mut stops = Vec::with_capacity(2);
    for _ in 0..2 {
        input.skip_whitespace();
        match input.try_parse(parse_stop_position) {
            Ok(position) => stops.push(ColorStop {
                color,
                position: Some(position),
            }),
            Err(_) => break,
        }
    }
    if stops.is_empty() {
        stops.push(ColorStop {
            color,
            position: None,
        });
    }
    Ok(stops)
}

/// A percentage, a length or `0` (a calc keeps only a plain length).
fn parse_stop_position<'i>(input: &mut CssParser<'i>) -> Result<StopPosition, ParseError> {
    let pos = input.position().byte_index();
    match parse_length_or_number(input)? {
        Value::Length(v, Unit::Percent) if v.is_finite() => Ok(StopPosition::Fraction(v / 100.0)),
        Value::Length(v, Unit::Px) if v.is_finite() => Ok(StopPosition::Px(v)),
        Value::Number(0.0) => Ok(StopPosition::Px(0.0)),
        _ => Err(ParseError::new(pos, "gradient: bad stop position")),
    }
}
