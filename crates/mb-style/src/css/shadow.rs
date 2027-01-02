// `box-shadow` and `text-shadow` value parsers. Grammar:
//
//     box-shadow:  <offset-x> <offset-y> [blur [spread]]? && <color>? && inset?
//     text-shadow: <offset-x> <offset-y> [blur]?          && <color>?
//
// A missing colour is the element's own.

use cssparser::{Delimiter, Parser as CssParser};

use super::calc::{Calc, CalcSum};
use super::error::{convert_basic_error_at, convert_error};
use super::parse::peek_starts_length;
use super::relative::{Relative, ShadowParts, parse_color_part, parse_length_part};
use super::{ParseError, Value};

/// The most shadows of a text that are painted: each is the text again.
const MAX_TEXT_SHADOWS: usize = 32;

/// `box-shadow`: a comma list of layers, each `inset? && <x> <y> [blur
/// [spread]]? && <color>?` (colour before or after the lengths). Every
/// layer must parse; the first **outset** layer is kept and painted (one
/// shadow is modelled) — an all-inset list paints nothing (`none`), rather
/// than drawing an inset shadow outside the box (step 1b).
pub(super) fn parse_box_shadow_value<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    let layers = parse_layers(input, true)?;
    let first_outset = layers.into_iter().find(|(inset, _)| !inset);
    Ok(
        first_outset.map_or(Value::Keyword("none".into()), |(_, shadow)| {
            Relative::BoxShadow(shadow).into_value()
        }),
    )
}

/// `text-shadow`: the same without `inset` and a spread, every layer kept.
pub(super) fn parse_text_shadow_value<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    let mut layers = parse_layers(input, false)?;
    layers.truncate(MAX_TEXT_SHADOWS);
    if layers.is_empty() {
        return Ok(Value::Keyword("none".into()));
    }
    let layers = layers.into_iter().map(|(_, shadow)| shadow).collect();
    Ok(Relative::TextShadow(layers).into_value())
}

/// The layers of either, each with whether it is `inset`; none for `none`.
fn parse_layers<'i>(
    input: &mut CssParser<'i>,
    of_a_box: bool,
) -> Result<Vec<(bool, ShadowParts)>, ParseError> {
    let none = input.try_parse(|i| {
        i.expect_ident_matching("none")?;
        i.expect_exhausted()
    });
    let mut layers = Vec::new();
    if none.is_ok() {
        return Ok(layers);
    }
    loop {
        layers.push(
            input
                .parse_until_before(Delimiter::Comma, |layer| {
                    parse_layer(layer, of_a_box).map_err(cssparser::ParseError::custom)
                })
                .map_err(convert_error)?,
        );
        if input.is_exhausted() {
            return Ok(layers);
        }
        input
            .expect_comma()
            .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
    }
}

fn parse_layer<'i>(
    input: &mut CssParser<'i>,
    of_a_box: bool,
) -> Result<(bool, ShadowParts), ParseError> {
    let most = if of_a_box { 4 } else { 3 };
    let mut inset = false;
    let mut color = None;
    let mut lengths: Vec<Calc> = Vec::new();
    loop {
        input.skip_whitespace();
        if input.is_exhausted() {
            break;
        }
        if of_a_box
            && !inset
            && input
                .try_parse(|i| i.expect_ident_matching("inset"))
                .is_ok()
        {
            inset = true;
            continue;
        }
        if lengths.is_empty() && peek_starts_length(input) {
            while lengths.len() < most && peek_starts_length(input) {
                lengths.push(parse_length_part(input, false)?);
                input.skip_whitespace();
            }
            continue;
        }
        if color.is_some() {
            return Err(ParseError::new(
                input.position().byte_index(),
                "shadow: unexpected value",
            ));
        }
        color = Some(parse_color_part(input)?);
    }
    if lengths.len() < 2 {
        return Err(ParseError::new(
            input.position().byte_index(),
            "shadow: needs at least 2 lengths",
        ));
    }
    let mut lengths = lengths.into_iter();
    let shadow = ShadowParts {
        lengths: [(); 4].map(|()| {
            let zero = || Calc::Sum(CalcSum::default());
            lengths.next().unwrap_or_else(zero)
        }),
        color: color.flatten(),
    };
    Ok((inset, shadow))
}
