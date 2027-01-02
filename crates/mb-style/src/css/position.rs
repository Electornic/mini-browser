// `<position>` (CSS Values 4 §8.3) and `<bg-position>` (CSS Backgrounds 3
// §3.6) — compat round 4 step 5c-4. Shared by `background-position` (and
// the `background` shorthand), `object-position`, `transform-origin` and
// `perspective-origin`. Each axis comes out as a length-percentage `Value`:
// `left`/`top` = 0%, `center` = 50%, `right`/`bottom` = 100%, an offset
// from the far edge = `calc(100% − offset)`.

use cssparser::{Parser as CssParser, Token};

use super::calc::{Calc, CalcSum};
use super::error::convert_basic_error_at;
use super::parse::parse_length_or_number;
use super::{ParseError, Unit, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keyword {
    Left,
    Right,
    Top,
    Bottom,
    Center,
}

impl Keyword {
    fn horizontal(self) -> bool {
        matches!(self, Keyword::Left | Keyword::Right)
    }
    fn vertical(self) -> bool {
        matches!(self, Keyword::Top | Keyword::Bottom)
    }
    /// From the far edge (`right`/`bottom`).
    fn far(self) -> bool {
        matches!(self, Keyword::Right | Keyword::Bottom)
    }
    fn value(self) -> Value {
        let percent = match self {
            Keyword::Left | Keyword::Top => 0.0,
            Keyword::Center => 50.0,
            Keyword::Right | Keyword::Bottom => 100.0,
        };
        Value::Length(percent, Unit::Percent)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Keyword(Keyword),
    Length(CalcSum),
}

/// How many values a property's position takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Form {
    /// `<bg-position>`: 1–4 values.
    Background,
    /// `<position>`: 1, 2 or 4 values.
    Position,
    /// `transform-origin`/`perspective-origin`: 1–2 values, no offsets.
    Origin,
}

/// One position: the x and y values. Stops before anything that isn't a
/// position part (a `/`, a comma, another component of a shorthand).
pub(super) fn parse_position<'i>(
    input: &mut CssParser<'i>,
    form: Form,
) -> Result<(Value, Value), ParseError> {
    let start = input.position().byte_index();
    let max = match form {
        Form::Origin => 2,
        _ => 4,
    };
    let mut parts = Vec::new();
    while parts.len() < max {
        input.skip_whitespace();
        match input.try_parse(parse_part) {
            Ok(part) => parts.push(part),
            Err(_) => break,
        }
    }
    let invalid = || ParseError::new(start, "invalid position");
    match parts.as_slice() {
        [] => Err(invalid()),
        [Part::Keyword(k)] if k.vertical() => Ok((Keyword::Center.value(), k.value())),
        [Part::Keyword(k)] => Ok((k.value(), Keyword::Center.value())),
        [Part::Length(x)] => Ok((sum_value(*x), Keyword::Center.value())),
        [a, b] => two(a, b).ok_or_else(invalid),
        [_, _, _] if form != Form::Background => Err(invalid()),
        [_, _, _] | [_, _, _, _] if form == Form::Origin => Err(invalid()),
        parts => edge_offsets(parts).ok_or_else(invalid),
    }
}

/// Two values: horizontal first, unless keywords say otherwise
/// (`top left`); `top 10px` is invalid.
fn two(a: &Part, b: &Part) -> Option<(Value, Value)> {
    let value = |p: &Part| match p {
        Part::Keyword(k) => k.value(),
        Part::Length(sum) => sum_value(*sum),
    };
    match (a, b) {
        (Part::Keyword(ka), Part::Keyword(kb)) if ka.vertical() || kb.horizontal() => {
            (!kb.vertical() && !ka.horizontal()).then(|| (value(b), value(a)))
        }
        (Part::Keyword(ka), _) if ka.vertical() => None,
        (_, Part::Keyword(kb)) if kb.horizontal() => None,
        _ => Some((value(a), value(b))),
    }
}

/// Three or four values: each keyword optionally followed by its offset;
/// one horizontal and one vertical side (`center` takes no offset).
fn edge_offsets(parts: &[Part]) -> Option<(Value, Value)> {
    let mut x = None;
    let mut y = None;
    let mut i = 0;
    while i < parts.len() {
        let Part::Keyword(k) = parts[i] else {
            return None;
        };
        let offset = match parts.get(i + 1) {
            Some(Part::Length(sum)) => {
                i += 2;
                Some(*sum)
            }
            _ => {
                i += 1;
                None
            }
        };
        if k == Keyword::Center && offset.is_some() {
            return None;
        }
        let value = match offset {
            None => k.value(),
            Some(o) if k.far() => {
                let mut sum = negate(o);
                sum.percent += 100.0;
                sum_value(sum)
            }
            Some(o) => sum_value(o),
        };
        // `center` goes to the axis that the other side is not on, which may
        // come after it (`center bottom 10px`).
        let other = parts.iter().find_map(|part| match part {
            Part::Keyword(k) if *k != Keyword::Center => Some(*k),
            _ => None,
        });
        let slot =
            if k.horizontal() || (k == Keyword::Center && other.is_some_and(Keyword::vertical)) {
                &mut x
            } else {
                &mut y
            };
        if slot.replace(value).is_some() {
            return None;
        }
    }
    Some((x?, y?))
}

fn parse_part<'i>(input: &mut CssParser<'i>) -> Result<Part, ParseError> {
    let state = input.state();
    let pos = input.position().byte_index();
    if let Ok(Token::Ident(ident)) = input.next() {
        let keyword = match ident.to_ascii_lowercase().as_str() {
            "left" => Keyword::Left,
            "right" => Keyword::Right,
            "top" => Keyword::Top,
            "bottom" => Keyword::Bottom,
            "center" => Keyword::Center,
            _ => return Err(ParseError::new(pos, "not a position keyword")),
        };
        return Ok(Part::Keyword(keyword));
    }
    input.reset(&state);
    let value = parse_length_or_number(input).map_err(|_| ParseError::new(pos, "not a length"))?;
    length_sum(&value)
        .map(Part::Length)
        .ok_or_else(|| ParseError::new(pos, "not a length-percentage"))
}

/// A length-percentage as a linear sum (a bare `0` is `0px`; a
/// non-linear calc is not taken).
pub(super) fn length_sum(value: &Value) -> Option<CalcSum> {
    let mut sum = CalcSum::default();
    match value {
        Value::Number(n) if *n == 0.0 => {}
        Value::Length(v, unit) if v.is_finite() => match unit {
            Unit::Px => sum.px = *v,
            Unit::Percent => sum.percent = *v,
            Unit::Em => sum.em = *v,
            Unit::Rem => sum.rem = *v,
            // As `calc` reads them: `ch` ≈ 0.5em, `pt` = 4/3 px.
            Unit::Ch => sum.em = *v * 0.5,
            Unit::Pt => sum.px = *v * 4.0 / 3.0,
            Unit::Vw => sum.vw = *v,
            Unit::Vh => sum.vh = *v,
            Unit::Vmin => sum.vmin = *v,
            Unit::Vmax => sum.vmax = *v,
        },
        Value::Calc(calc) => match calc.as_ref() {
            Calc::Sum(s) => sum = *s,
            _ => return None,
        },
        _ => return None,
    }
    Some(sum)
}

fn negate(sum: CalcSum) -> CalcSum {
    CalcSum {
        px: -sum.px,
        percent: -sum.percent,
        em: -sum.em,
        rem: -sum.rem,
        vw: -sum.vw,
        vh: -sum.vh,
        vmin: -sum.vmin,
        vmax: -sum.vmax,
    }
}

fn sum_value(sum: CalcSum) -> Value {
    Calc::Sum(sum).into_value()
}

/// `transform-origin`/`perspective-origin`/`object-position` are read by
/// nothing yet (5c-4 — parse-only): validate, keep the text.
pub(super) fn parse_position_property<'i>(
    input: &mut CssParser<'i>,
    form: Form,
    z: bool,
) -> Result<Value, ParseError> {
    input.skip_whitespace();
    let start = input.position();
    parse_position(input, form)?;
    if z {
        input.skip_whitespace();
        if !input.is_exhausted() {
            match parse_length_or_number(input)? {
                Value::Length(_, unit) if unit != Unit::Percent => {}
                Value::Number(0.0) => {}
                _ => {
                    return Err(ParseError::new(
                        input.position().byte_index(),
                        "transform-origin: z is a length",
                    ));
                }
            }
        }
    }
    input.skip_whitespace();
    input
        .expect_exhausted()
        .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
    Ok(Value::Keyword(input.slice_from(start).trim().to_string()))
}
