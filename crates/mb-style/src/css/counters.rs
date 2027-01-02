// CSS counters and lists (compat round 6 3c, D6): `counter-reset`/
// `-increment`/`-set` and `list-style` with its longhand `list-style-type`.
// The style pass keeps the counter values (`style::counters`); nothing is
// drawn — a counter reaches the agent through a generated box's text and a
// list item's marker text in the observation.

use cssparser::{Parser as CssParser, Token};

use super::error::{convert_basic_error_at, token_error};
use super::{ContentItem, ContentValue, Declaration, ParseError, Value};

/// One entry of `counter-reset`/`-increment`/`-set`: the counter, the
/// number, and (`counter-reset` only) `reversed(<name>)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterChange {
    pub name: String,
    pub value: i32,
    /// `reversed(name)` with no number: the value is the number of list
    /// items it counts (`style::counters` works it out) — `value` is 0.
    pub reversed: bool,
    /// Whether a number was written (a reversed counter without one
    /// counts its items).
    pub explicit: bool,
}

/// `none | [<counter-name> <integer>?]+` — and, for `counter-reset`,
/// `reversed(<counter-name>)` in place of a name. The number defaults to 1
/// for `counter-increment` and 0 otherwise. `Keyword("none")` for `none`.
pub(super) fn parse_counter_changes<'i>(
    property: &str,
    input: &mut CssParser<'i>,
) -> Result<Value, ParseError> {
    input.skip_whitespace();
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        input.skip_whitespace();
        input
            .expect_exhausted()
            .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
        return Ok(Value::Keyword("none".into()));
    }
    let default = if property == "counter-increment" {
        1
    } else {
        0
    };
    let mut changes: Vec<CounterChange> = Vec::new();
    loop {
        input.skip_whitespace();
        let pos = input.position().byte_index();
        let token = match input.next() {
            Ok(token) => token.clone(),
            Err(_) => break,
        };
        match token {
            Token::Ident(name) => {
                let name = counter_name(&name, pos)?;
                changes.push(CounterChange {
                    name,
                    value: default,
                    reversed: false,
                    explicit: false,
                });
            }
            Token::Function(function)
                if property == "counter-reset" && function.eq_ignore_ascii_case("reversed") =>
            {
                let name = input
                    .parse_nested_block(|inner| {
                        inner.skip_whitespace();
                        let pos = inner.position().byte_index();
                        let name = inner.expect_ident_cloned()?;
                        inner.skip_whitespace();
                        inner.expect_exhausted()?;
                        counter_name(&name, pos)
                            .map_err(cssparser::ParseError::<super::CssError>::custom)
                    })
                    .map_err(|_| ParseError::new(pos, "counter-reset: invalid reversed()"))?;
                changes.push(CounterChange {
                    name,
                    value: 0,
                    reversed: true,
                    explicit: false,
                });
            }
            Token::Number {
                int_value: Some(n), ..
            } => {
                let Some(last) = changes.last_mut().filter(|c| !c.explicit) else {
                    return Err(ParseError::new(pos, "counter: a number with no name"));
                };
                last.value = n;
                last.explicit = true;
            }
            other => return Err(token_error(input, &other, "counter: unexpected token")),
        }
    }
    if changes.is_empty() {
        return Err(ParseError::new(
            input.position().byte_index(),
            "counter: no value",
        ));
    }
    Ok(Value::CounterChanges(changes))
}

/// A `<counter-name>`: any identifier but `none` and the CSS-wide keywords.
fn counter_name(name: &str, pos: usize) -> Result<String, ParseError> {
    let lower = name.to_ascii_lowercase();
    if lower == "none" || super::properties::CSS_WIDE_KEYWORDS.contains(&lower.as_str()) {
        return Err(ParseError::new(pos, "counter: reserved name"));
    }
    // Counter names are case-sensitive (they are `<custom-ident>`s).
    Ok(name.to_string())
}

/// `list-style-type: <counter-style> | <string> | none` — an identifier
/// (lower-cased) as a `Keyword`, a string as a one-text `Content` (the
/// marker is the string itself). `symbols()` isn't modelled.
pub(super) fn parse_list_style_type<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    input.skip_whitespace();
    let pos = input.position().byte_index();
    let token = input
        .next()
        .map_err(|e| convert_basic_error_at(pos, e))?
        .clone();
    let value = list_style_type_token(&token)
        .ok_or_else(|| token_error(input, &token, "list-style-type: unexpected token"))?;
    input.skip_whitespace();
    input
        .expect_exhausted()
        .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
    Ok(value)
}

fn list_style_type_token(token: &Token<'_>) -> Option<Value> {
    match token {
        Token::Ident(ident) => Some(Value::Keyword(ident.to_ascii_lowercase())),
        Token::QuotedString(text) => Some(string_marker(text)),
        _ => None,
    }
}

fn string_marker(text: &str) -> Value {
    Value::Content(Box::new(ContentValue {
        items: vec![ContentItem::Text(text.to_string())],
        alt: None,
    }))
}

/// `list-style: <position> || <image> || <type>` — each at most once, in
/// any order; the ones left out take their initial values (`outside`,
/// `none`, `disc`). A `none` goes to whichever of image and type is left
/// (both when it is the only one): `list-style: none` clears the marker.
pub(super) fn parse_list_style_shorthand<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let mut position: Option<Value> = None;
    let mut image: Option<Value> = None;
    let mut kind: Option<Value> = None;
    let mut nones = 0usize;
    let invalid = |pos: usize| ParseError::new(pos, "list-style: invalid value");
    loop {
        input.skip_whitespace();
        let state = input.state();
        let pos = input.position().byte_index();
        let token = match input.next() {
            Ok(token) => token.clone(),
            Err(_) => break,
        };
        match &token {
            Token::Ident(ident) if ident.eq_ignore_ascii_case("none") => nones += 1,
            Token::Ident(ident)
                if ident.eq_ignore_ascii_case("inside")
                    || ident.eq_ignore_ascii_case("outside") =>
            {
                if position.is_some() {
                    return Err(invalid(pos));
                }
                position = Some(Value::Keyword(ident.to_ascii_lowercase()));
            }
            Token::UnquotedUrl(_) | Token::Function(_) => {
                if image.is_some() {
                    return Err(invalid(pos));
                }
                input.reset(&state);
                let value = super::parse::parse_value(input)?;
                if !matches!(
                    value,
                    Value::ImageUrl(_) | Value::Gradient(_) | Value::Relative(_)
                ) {
                    return Err(invalid(pos));
                }
                image = Some(value);
            }
            other => {
                let Some(value) = list_style_type_token(other) else {
                    return Err(token_error(input, other, "list-style: unexpected token"));
                };
                if kind.is_some() {
                    return Err(invalid(pos));
                }
                kind = Some(value);
            }
        }
    }
    let none = || Value::Keyword("none".into());
    match (nones, image.is_some(), kind.is_some()) {
        (0, ..) => {}
        (1, false, true) => image = Some(none()),
        (1, true, false) => kind = Some(none()),
        (1 | 2, false, false) => {
            image = Some(none());
            kind = Some(none());
        }
        _ => return Err(invalid(input.position().byte_index())),
    }
    if position.is_none() && image.is_none() && kind.is_none() {
        return Err(invalid(input.position().byte_index()));
    }
    let declaration = |name: &str, value: Value| Declaration {
        name: name.to_string(),
        value,
        important: false,
    };
    Ok(vec![
        declaration(
            "list-style-position",
            position.unwrap_or_else(|| Value::Keyword("outside".into())),
        ),
        declaration("list-style-image", image.unwrap_or_else(none)),
        declaration(
            "list-style-type",
            kind.unwrap_or_else(|| Value::Keyword("disc".into())),
        ),
    ])
}
