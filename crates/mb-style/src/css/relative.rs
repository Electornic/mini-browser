//! Shadows and gradients with a part only the element knows: a length in
//! `em`, `rem` or a viewport unit, or a colour that is the element's own.
//! The parser keeps such a value as a [`Relative`], and the style pass makes
//! the plain one of it ([`Relative::resolve`]). One with nothing to resolve
//! is parsed to the plain value at once.

use cssparser::Parser as CssParser;

use super::calc::{Calc, CalcSum};
use super::parse::{parse_color_value, parse_length_or_number};
use super::position::length_sum;
use super::{
    BoxShadow, Color, ColorStop, Gradient, GradientKind, ParseError, StopPosition, TextShadow,
    Value,
};

#[derive(Debug, Clone, PartialEq)]
pub enum Relative {
    BoxShadow(ShadowParts),
    TextShadow(Vec<ShadowParts>),
    Gradient(GradientKind, Vec<StopParts>),
}

/// One shadow as written: x, y, blur, spread; no colour is the element's.
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowParts {
    pub(super) lengths: [Calc; 4],
    pub(super) color: Option<Color>,
}

/// One colour stop as written.
#[derive(Debug, Clone, PartialEq)]
pub struct StopParts {
    pub(super) color: Option<Color>,
    pub(super) position: Option<Calc>,
}

impl Relative {
    /// The plain value now if no part needs the element, else itself.
    pub(super) fn into_value(self) -> Value {
        let plain = |calc: &Calc| matches!(calc, Calc::Sum(s) if s.is_plain());
        let shadow = |s: &ShadowParts| s.color.is_some() && s.lengths.iter().all(plain);
        let needs_nothing = match &self {
            Relative::BoxShadow(parts) => shadow(parts),
            Relative::TextShadow(layers) => layers.iter().all(shadow),
            Relative::Gradient(_, stops) => stops
                .iter()
                .all(|s| s.color.is_some() && s.position.iter().all(plain)),
        };
        if needs_nothing {
            self.resolve(Color::BLACK, &|calc| calc.clone())
        } else {
            Value::Relative(Box::new(self))
        }
    }

    /// The plain value for an element whose colour is `own`; `units` folds a
    /// length's font and viewport units to px.
    pub(crate) fn resolve(&self, own: Color, units: &dyn Fn(&Calc) -> Calc) -> Value {
        let shadow = |parts: &ShadowParts| {
            let px = |i: usize| units(&parts.lengths[i]).eval(0.0);
            BoxShadow {
                offset_x: px(0),
                offset_y: px(1),
                blur_radius: px(2).max(0.0),
                spread_radius: px(3),
                color: parts.color.unwrap_or(own),
            }
        };
        match self {
            Relative::BoxShadow(parts) => Value::BoxShadow(shadow(parts)),
            Relative::TextShadow(layers) => {
                let layers = layers.iter().map(|parts| {
                    let BoxShadow {
                        offset_x,
                        offset_y,
                        blur_radius,
                        color,
                        ..
                    } = shadow(parts);
                    TextShadow {
                        offset_x,
                        offset_y,
                        blur_radius,
                        color,
                    }
                });
                Value::TextShadow(layers.collect())
            }
            Relative::Gradient(kind, stops) => {
                let position = |calc: &Calc| {
                    let calc = units(calc);
                    let px = calc.eval(0.0);
                    if !calc.has_percent() {
                        return StopPosition::Px(px);
                    }
                    let fraction = (calc.eval(100.0) - px) / 100.0;
                    if px == 0.0 {
                        StopPosition::Fraction(fraction)
                    } else {
                        StopPosition::Both { fraction, px }
                    }
                };
                let stops = stops.iter().map(|stop| ColorStop {
                    color: stop.color.unwrap_or(own),
                    position: stop.position.as_ref().map(position),
                });
                Value::Gradient(Gradient {
                    kind: *kind,
                    stops: stops.collect(),
                })
            }
        }
    }
}

/// A colour; `None` for `currentcolor`.
pub(super) fn parse_color_part<'i>(input: &mut CssParser<'i>) -> Result<Option<Color>, ParseError> {
    let at = input.position().byte_index();
    match parse_color_value(input)? {
        Value::Color(color) => Ok(Some(color)),
        Value::Keyword(k) if k == "currentcolor" => Ok(None),
        other => Err(ParseError::new(at, format!("not a colour: {other:?}"))),
    }
}

/// A length, with a percentage only where `percent` allows one (and then
/// not inside a `min()` or `max()`, whose line is not straight).
pub(super) fn parse_length_part<'i>(
    input: &mut CssParser<'i>,
    percent: bool,
) -> Result<Calc, ParseError> {
    let at = input.position().byte_index();
    let value = parse_length_or_number(input)?;
    let sum: Option<CalcSum> = length_sum(&value);
    match (sum, value) {
        (Some(sum), _) if percent || sum.percent == 0.0 => Ok(Calc::Sum(sum)),
        (None, Value::Calc(calc)) if !calc.has_percent() => Ok(*calc),
        _ => Err(ParseError::new(at, "not a length that goes here")),
    }
}
