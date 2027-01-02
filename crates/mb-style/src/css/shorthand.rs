// Shorthand declaration expanders. Each function takes the trailing
// value-side of a `name: ...` declaration and returns the per-property
// longhand declarations the cascade actually reads. The cascade dispatches
// on the declaration name in `parse_declaration_value`; everything that
// expands to multiple longhands lives here.

use cssparser::{Parser as CssParser, Token};

use super::error::convert_basic_error_at;
use super::parse::{
    length_with_unit, parse_color_value, parse_length_or_number, peek_math_function,
    peek_starts_length,
};
use super::properties::{self, CSS_WIDE_KEYWORDS};
use super::{BackgroundSize, Declaration, ParseError, SizeAxis, Unit, Value};

// -----------------------------------------------------------------------------
// border-radius
// -----------------------------------------------------------------------------

pub(super) fn parse_border_radius_shorthand<'i>(
    name: &str,
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let _ = name; // shorthand always expands to fixed longhand names
    let mut lengths = Vec::new();
    loop {
        input.skip_whitespace();
        if !peek_starts_length(input) {
            break;
        }
        lengths.push(parse_length_or_number(input)?);
        if lengths.len() == 4 {
            break;
        }
    }

    if lengths.is_empty() {
        return Err(ParseError::new(
            input.position().byte_index(),
            "border-radius requires at least one length",
        ));
    }

    let (tl, tr, br, bl) = match lengths.as_slice() {
        [v] => (v.clone(), v.clone(), v.clone(), v.clone()),
        [tl_br, tr_bl] => (tl_br.clone(), tr_bl.clone(), tl_br.clone(), tr_bl.clone()),
        [tl, tr_bl, br] => (tl.clone(), tr_bl.clone(), br.clone(), tr_bl.clone()),
        [tl, tr, br, bl] => (tl.clone(), tr.clone(), br.clone(), bl.clone()),
        _ => unreachable!(),
    };

    Ok(vec![
        Declaration {
            name: "border-top-left-radius".into(),
            value: tl,
            important: false,
        },
        Declaration {
            name: "border-top-right-radius".into(),
            value: tr,
            important: false,
        },
        Declaration {
            name: "border-bottom-right-radius".into(),
            value: br,
            important: false,
        },
        Declaration {
            name: "border-bottom-left-radius".into(),
            value: bl,
            important: false,
        },
    ])
}

// -----------------------------------------------------------------------------
// padding / margin (CSS clockwise convention)
// -----------------------------------------------------------------------------

/// Expand `padding: 2px` / `margin: 8px 4px` etc. into the four per-side
/// longhands (`padding-top`, `-right`, `-bottom`, `-left`). Phase 6.K
/// catches the HN homepage's `<td style="padding: 2px">` and the orange
/// header's `<table style="padding:2px">` — both shorthand-only forms
/// the toy parser previously dropped on the floor (the value landed
/// under the literal `padding` key, which the cascade never reads).
///
/// `margin` accepts the same value grammar; `auto` is also legal there
/// per spec (used for horizontal centering) and folds through as a
/// `Keyword("auto")` so layout's existing auto-margin path picks it up.
pub(super) fn parse_box_edge_shorthand<'i>(
    name: &str,
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let mut values: Vec<Value> = Vec::new();
    let allow_auto = name == "margin";
    loop {
        input.skip_whitespace();
        if input.is_exhausted() {
            break;
        }
        // `margin: auto` and `margin: 0 auto` are common; only attempt
        // the keyword path on margin so we don't accidentally accept
        // `padding: auto` (which has no spec meaning).
        if allow_auto {
            let probe = input.state();
            if let Ok(Token::Ident(ident)) = input.next()
                && ident.as_ref() == "auto"
            {
                values.push(Value::Keyword("auto".into()));
                if values.len() == 4 {
                    break;
                }
                continue;
            }
            input.reset(&probe);
        }
        if !peek_starts_length(input) {
            break;
        }
        // CSS spec: bare zero is the only unitless number that's legal
        // in a length context (`margin: 0 auto`). Promote it to a Px
        // length here so the cascade / layout always consume a Length,
        // not a Number — `lpa_or_zero` would silently treat any other
        // unitless number as zero, which would mask malformed input.
        let from_math = peek_math_function(input);
        let mut value = match parse_length_or_number(input)? {
            Value::Number(0.0) => Value::Length(0.0, Unit::Px),
            length @ (Value::Length(..) | Value::Calc(_)) => length,
            // `margin: 5`, `padding: 2foo`: an earlier one stays.
            _ => {
                return Err(ParseError::new(
                    input.position().byte_index(),
                    format!("{name}: not a length"),
                ));
            }
        };
        // Padding takes no negative length (CSS 2.1 §8.4): the whole
        // declaration drops, as in Chrome. A negative math function is
        // valid and clamps instead (CSS Values 4 §10.12) — one that folded
        // to a constant here clamps now, one with a `%` at layout.
        if !allow_auto
            && let Value::Length(n, _) = &mut value
            && *n < 0.0
        {
            if !from_math {
                return Err(ParseError::new(
                    input.position().byte_index(),
                    "padding: negative length",
                ));
            }
            *n = 0.0;
        }
        values.push(value);
        if values.len() == 4 {
            break;
        }
    }

    if values.is_empty() {
        return Err(ParseError::new(
            input.position().byte_index(),
            format!("{name} requires at least one value"),
        ));
    }

    let (top, right, bottom, left) = match values.as_slice() {
        [v] => (v.clone(), v.clone(), v.clone(), v.clone()),
        [v0, v1] => (v0.clone(), v1.clone(), v0.clone(), v1.clone()),
        [v0, v1, v2] => (v0.clone(), v1.clone(), v2.clone(), v1.clone()),
        [v0, v1, v2, v3] => (v0.clone(), v1.clone(), v2.clone(), v3.clone()),
        _ => unreachable!(),
    };

    Ok(vec![
        Declaration {
            name: format!("{name}-top"),
            value: top,
            important: false,
        },
        Declaration {
            name: format!("{name}-right"),
            value: right,
            important: false,
        },
        Declaration {
            name: format!("{name}-bottom"),
            value: bottom,
            important: false,
        },
        Declaration {
            name: format!("{name}-left"),
            value: left,
            important: false,
        },
    ])
}

// -----------------------------------------------------------------------------
// flex
// -----------------------------------------------------------------------------

pub(super) fn parse_flex_shorthand<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    // `none | [ <grow> <shrink>? || <basis> ]` (CSS Flexbox §7.1.1, step 1b).
    // An omitted basis is `0%` when a grow factor is given (`flex: 1` =
    // `1 1 0%`), an omitted grow/shrink is 1. A bare `0` after both factors
    // is the basis (`flex: 1 1 0`).
    let keyword = input.try_parse(|i| i.expect_ident_cloned());
    if let Ok(keyword) = &keyword {
        let lower = keyword.to_ascii_lowercase();
        let triple = match lower.as_str() {
            "none" => Some((0.0, 0.0)),
            "initial" => Some((0.0, 1.0)),
            "auto" if input.is_exhausted() => Some((1.0, 1.0)),
            _ => None,
        };
        if let Some((grow, shrink)) = triple {
            input
                .expect_exhausted()
                .map_err(|e| convert_basic_error_at(0, e))?;
            return Ok(flex_decls(grow, shrink, Value::Keyword("auto".into())));
        }
    }
    let error = |input: &CssParser<'i>, message: &str| {
        Err(ParseError::new(
            input.position().byte_index(),
            format!("flex shorthand: {message}"),
        ))
    };
    let mut grow: Option<f32> = None;
    let mut shrink: Option<f32> = None;
    let mut basis: Option<Value> = match keyword {
        Ok(keyword) if is_basis_keyword(&keyword) => {
            Some(Value::Keyword(keyword.to_ascii_lowercase()))
        }
        Ok(_) => return error(input, "unknown keyword"),
        Err(_) => None,
    };
    // Whether the previous component was the grow factor (shrink must
    // follow it directly).
    let mut after_grow = false;
    loop {
        input.skip_whitespace();
        if input.is_exhausted() {
            break;
        }
        if basis.is_none()
            && let Ok(keyword) = input.try_parse(|i| i.expect_ident_cloned())
        {
            if !is_basis_keyword(&keyword) {
                return error(input, "unknown keyword");
            }
            basis = Some(Value::Keyword(keyword.to_ascii_lowercase()));
            after_grow = false;
            continue;
        }
        if !peek_starts_length(input) {
            return error(input, "unexpected token");
        }
        match parse_length_or_number(input)? {
            Value::Number(n) if grow.is_none() => {
                grow = Some(n);
                after_grow = true;
                continue;
            }
            Value::Number(n) if shrink.is_none() && after_grow => shrink = Some(n),
            Value::Number(0.0) if basis.is_none() => basis = Some(Value::Length(0.0, Unit::Px)),
            length @ (Value::Length(_, _) | Value::Calc(_)) if basis.is_none() => {
                basis = Some(length)
            }
            _ => return error(input, "too many values"),
        }
        after_grow = false;
    }
    if grow.is_none() && basis.is_none() {
        return error(input, "requires a factor or a basis");
    }
    let grow_value = grow.unwrap_or(1.0);
    let shrink_value = shrink.unwrap_or(1.0);
    // Negative flex factors are invalid — the whole shorthand drops.
    if grow_value < 0.0 || shrink_value < 0.0 {
        return error(input, "negative flex factors are invalid");
    }
    let basis = basis.unwrap_or(Value::Length(0.0, Unit::Percent));
    Ok(flex_decls(grow_value, shrink_value, basis))
}

/// `text-decoration` and its `-line`: both set the lines, which is all that
/// is painted of it. The shorthand's style, colour and thickness must parse.
pub(super) fn parse_text_decoration<'i>(
    name: &str,
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    const LINES: [&str; 4] = ["underline", "overline", "line-through", "blink"];
    const STYLES: [&str; 5] = ["solid", "double", "dotted", "dashed", "wavy"];
    let shorthand = name == "text-decoration";
    let mut lines: Vec<&str> = Vec::new();
    let (mut none, mut style, mut thickness, mut color) = (false, false, false, false);
    let mut parts = 0;
    loop {
        input.skip_whitespace();
        if input.is_exhausted() {
            break;
        }
        parts += 1;
        let at = input.position().byte_index();
        let keyword = input
            .try_parse(|i| i.expect_ident_cloned())
            .map(|ident| ident.to_ascii_lowercase());
        let first_time = match keyword.as_deref() {
            Ok("none") => !std::mem::replace(&mut none, true),
            Ok(word) if LINES.contains(&word) => {
                let new = !lines.contains(&word);
                lines.extend(LINES.iter().find(|line| **line == word));
                new
            }
            _ if !shorthand => false,
            Ok(word) if STYLES.contains(&word) => !std::mem::replace(&mut style, true),
            Ok("auto" | "from-font") => !std::mem::replace(&mut thickness, true),
            Ok(word) => {
                let is_color = word == "currentcolor"
                    || word == "transparent"
                    || matches!(
                        super::parse_property_value("color", word).as_deref(),
                        Some([Declaration {
                            value: Value::Color(_),
                            ..
                        }])
                    );
                is_color && !std::mem::replace(&mut color, true)
            }
            Err(_) if peek_starts_length(input) => {
                let length = parse_length_or_number(input)?;
                matches!(length, Value::Length(..) | Value::Calc(_))
                    && !std::mem::replace(&mut thickness, true)
            }
            Err(_) => {
                matches!(parse_color_value(input)?, Value::Color(_))
                    && !std::mem::replace(&mut color, true)
            }
        };
        if !first_time {
            return Err(ParseError::new(at, "text-decoration: unexpected value"));
        }
    }
    if parts == 0 || none && !lines.is_empty() {
        return Err(ParseError::new(
            input.position().byte_index(),
            "text-decoration: no value",
        ));
    }
    let value = match lines.as_slice() {
        [] => "none".to_string(),
        lines => lines.join(" "),
    };
    Ok(["text-decoration", "text-decoration-line"]
        .map(|name| decl(name, Value::Keyword(value.clone())))
        .to_vec())
}

/// A `flex-basis` keyword.
fn is_basis_keyword(keyword: &str) -> bool {
    properties::lookup("flex-basis").is_some_and(|kind| {
        kind.accepts_keyword(keyword)
            && !CSS_WIDE_KEYWORDS.contains(&keyword.to_ascii_lowercase().as_str())
    })
}

fn flex_decls(grow: f32, shrink: f32, basis: Value) -> Vec<Declaration> {
    vec![
        decl("flex-grow", Value::Number(grow)),
        decl("flex-shrink", Value::Number(shrink)),
        decl("flex-basis", basis),
    ]
}

fn decl(name: &str, value: Value) -> Declaration {
    Declaration {
        name: name.to_string(),
        value,
        important: false,
    }
}

// -----------------------------------------------------------------------------
// background + background-position
// -----------------------------------------------------------------------------

/// Expand `background: <bg-image> | <bg-color> | <repeat> | <position>` into
/// the longhand declarations the cascade actually reads. The MVP handles the
/// two pieces real pages care about — the color (`background-color`) and the
/// image (`background-image`, either `url(...)` or a `linear-gradient(...)`)
/// — and discards everything else (`no-repeat`, position keywords / percents,
/// `repeat-x`, etc.). Without this expansion HN's `.votearrow { background:
/// url(grayarrow.gif) no-repeat; }` silently dropped because cssparser
/// errored on the trailing tokens after the URL, which left the painter
/// with no image to draw.
/// One `background` layer: `<color> || <image> || <repeat> || <position>
/// [/ <size>]?` and the box keywords (step 1b).
struct BackgroundLayer {
    color: Option<Value>,
    image: Option<Value>,
    position: Vec<Value>,
    size: Option<Value>,
    /// The `<repeat-style>` keywords as written (one or two).
    repeat: Vec<String>,
}

fn parse_background_layer<'i>(input: &mut CssParser<'i>) -> Result<BackgroundLayer, ParseError> {
    parse_layer(input, false)
}

/// One `mask` layer (compat round 7 3f): a `background` layer without a
/// colour, plus the mask-only keywords (mode, composite, the SVG boxes).
fn parse_mask_layer<'i>(input: &mut CssParser<'i>) -> Result<BackgroundLayer, ParseError> {
    parse_layer(input, true)
}

fn parse_layer<'i>(input: &mut CssParser<'i>, mask: bool) -> Result<BackgroundLayer, ParseError> {
    let mut color: Option<Value> = None;
    let mut image: Option<Value> = None;
    let mut position: Vec<Value> = Vec::new();
    let mut size: Option<Value> = None;
    let mut repeat: Vec<String> = Vec::new();
    loop {
        input.skip_whitespace();
        if input.is_exhausted() {
            break;
        }
        if input.try_parse(|i| i.expect_delim('/')).is_ok() {
            if position.is_empty() || size.is_some() {
                return Err(ParseError::new(
                    input.position().byte_index(),
                    "background: `/ size` must follow a position",
                ));
            }
            size = Some(parse_background_size_layer(input)?);
            continue;
        }
        if position.is_empty()
            && size.is_none()
            && let Ok((x, y)) = input.try_parse(|i| {
                super::position::parse_position(i, super::position::Form::Background)
            })
        {
            position = vec![x, y];
            continue;
        }
        let start = input.position().byte_index();
        let value = parse_color_value(input)?;
        match value {
            Value::Color(_) if color.is_none() && !mask => color = Some(value),
            // `background: currentColor` (5c-3).
            Value::Keyword(ref k) if k == "currentcolor" && color.is_none() && !mask => {
                color = Some(value)
            }
            Value::ImageUrl(_) | Value::Gradient(_) | Value::Relative(_) if image.is_none() => {
                image = Some(value)
            }
            Value::Keyword(ref k) if k.eq_ignore_ascii_case("none") && image.is_none() => {
                image = Some(Value::Keyword("none".into()))
            }
            Value::Keyword(ref k) if is_repeat_keyword(k) && repeat.len() < 2 => {
                repeat.push(k.to_ascii_lowercase());
            }
            // attachment / box keywords: accepted, not modelled.
            Value::Keyword(ref k) if is_background_keyword(k) => {}
            Value::Keyword(ref k) if mask && is_mask_keyword(k) => {}
            other => {
                return Err(ParseError::new(
                    start,
                    format!("background: unexpected {other:?}"),
                ));
            }
        }
    }
    Ok(BackgroundLayer {
        color,
        image,
        position,
        size,
        repeat,
    })
}

fn is_repeat_keyword(keyword: &str) -> bool {
    matches!(
        keyword.to_ascii_lowercase().as_str(),
        "repeat" | "no-repeat" | "repeat-x" | "repeat-y" | "space" | "round"
    )
}

/// `mask` layer keywords besides the background ones: `<masking-mode>`,
/// `<compositing-operator>` and the SVG `<geometry-box>`es — parsed, not
/// modelled.
fn is_mask_keyword(keyword: &str) -> bool {
    matches!(
        keyword.to_ascii_lowercase().as_str(),
        "alpha"
            | "luminance"
            | "match-source"
            | "add"
            | "subtract"
            | "intersect"
            | "exclude"
            | "no-clip"
            | "margin-box"
            | "fill-box"
            | "stroke-box"
            | "view-box"
    )
}

/// `<repeat-style>` as one keyword: `repeat`, `no-repeat`, `repeat-x` or
/// `repeat-y` — the two-value form folded (`repeat no-repeat` is
/// `repeat-x`); `space` / `round` tile like `repeat` (approximation).
fn repeat_style(words: &[String]) -> Option<&'static str> {
    let axis = |word: &str| word != "no-repeat";
    match words {
        [one] => Some(match one.as_str() {
            "no-repeat" => "no-repeat",
            "repeat-x" => "repeat-x",
            "repeat-y" => "repeat-y",
            _ => "repeat",
        }),
        [x, y] if !x.starts_with("repeat-") && !y.starts_with("repeat-") => {
            Some(match (axis(x), axis(y)) {
                (true, true) => "repeat",
                (true, false) => "repeat-x",
                (false, true) => "repeat-y",
                (false, false) => "no-repeat",
            })
        }
        _ => None,
    }
}

/// The `,`-separated items of a list value, each through `item` (5c-3).
fn comma_list<'i, T>(
    input: &mut CssParser<'i>,
    item: fn(&mut CssParser<'i>) -> Result<T, ParseError>,
) -> Result<Vec<T>, ParseError> {
    let mut items = Vec::new();
    loop {
        let parsed = input
            .parse_until_before(cssparser::Delimiter::Comma, |i| {
                item(i).map_err(cssparser::ParseError::custom)
            })
            .map_err(super::error::convert_error)?;
        items.push(parsed);
        if input.try_parse(|i| i.expect_comma()).is_err() {
            break;
        }
    }
    Ok(items)
}

pub(super) fn parse_background_shorthand<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    // Like Chrome, the shorthand resets what it doesn't name: an omitted
    // color is `transparent`, an omitted image `none`. Position and size
    // are emitted only when written (an omitted one would reset to `0 0` /
    // `auto` — not modelled, so earlier longhands survive; a known
    // approximation).
    //
    // Layers (5c-3): a colour is valid in the final layer only (CSS
    // Backgrounds 3 §3.10). The engine paints one image, so the topmost
    // layer with an image gives the image, position and size — the layers
    // under it aren't painted (approximation).
    let layers = comma_list(input, parse_background_layer)?;
    let (last, upper) = layers
        .split_last()
        .ok_or_else(|| ParseError::new(input.position().byte_index(), "background: empty"))?;
    if upper.iter().any(|layer| layer.color.is_some()) {
        return Err(ParseError::new(
            input.position().byte_index(),
            "background: a colour only in the final layer",
        ));
    }
    let top = layers
        .iter()
        .find(|layer| {
            matches!(
                layer.image,
                Some(Value::ImageUrl(_) | Value::Gradient(_) | Value::Relative(_))
            )
        })
        .unwrap_or(last);
    let color = last.color.clone();
    let image = top.image.clone();
    let position = top.position.clone();
    let size = top.size.clone();
    let mut decls = vec![
        decl(
            "background-color",
            color.unwrap_or(Value::Color(super::Color {
                r: 0,
                g: 0,
                b: 0,
                a: 0,
            })),
        ),
        decl(
            "background-image",
            image.unwrap_or(Value::Keyword("none".into())),
        ),
    ];
    if !position.is_empty() {
        let x = position[0].clone();
        // One value: the other axis is `center`.
        let y = position
            .get(1)
            .cloned()
            .unwrap_or(Value::Length(50.0, Unit::Percent));
        decls.push(decl("background-position-x", x));
        decls.push(decl("background-position-y", y));
    }
    if let Some(size) = size {
        decls.push(decl("background-size", size));
    }
    Ok(decls)
}

fn is_background_keyword(keyword: &str) -> bool {
    matches!(
        keyword.to_ascii_lowercase().as_str(),
        "repeat"
            | "no-repeat"
            | "repeat-x"
            | "repeat-y"
            | "space"
            | "round"
            | "scroll"
            | "fixed"
            | "local"
            | "border-box"
            | "padding-box"
            | "content-box"
            | "text"
    )
}

/// `background-size` (step 1b): `cover | contain | <axis> <axis>?` per
/// layer; a comma list keeps the first layer (one background image is
/// modelled) but must parse throughout.
pub(super) fn parse_background_size<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    let first = parse_background_size_layer(input)?;
    loop {
        input.skip_whitespace();
        if input.is_exhausted() {
            return Ok(first);
        }
        input
            .expect_comma()
            .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
        parse_background_size_layer(input)?;
    }
}

fn parse_background_size_layer<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    input.skip_whitespace();
    if let Ok(keyword) = input.try_parse(|i| -> Result<String, ()> {
        let ident = i.expect_ident_cloned().map_err(|_| ())?;
        let lower = ident.to_ascii_lowercase();
        if lower == "cover" || lower == "contain" {
            Ok(lower)
        } else {
            Err(())
        }
    }) {
        return Ok(Value::BackgroundSize(if keyword == "cover" {
            BackgroundSize::Cover
        } else {
            BackgroundSize::Contain
        }));
    }
    let width = parse_size_axis(input)?;
    input.skip_whitespace();
    let height = input.try_parse(parse_size_axis).unwrap_or(SizeAxis::Auto);
    Ok(Value::BackgroundSize(BackgroundSize::Size(width, height)))
}

fn parse_size_axis<'i>(input: &mut CssParser<'i>) -> Result<SizeAxis, ParseError> {
    input.skip_whitespace();
    let position = input.position().byte_index();
    let token = input
        .next()
        .map_err(|err| convert_basic_error_at(position, err))?
        .clone();
    match token {
        Token::Ident(ident) if ident.eq_ignore_ascii_case("auto") => Ok(SizeAxis::Auto),
        Token::Number { value: 0.0, .. } => Ok(SizeAxis::Length(0.0, Unit::Px)),
        Token::Percentage { unit_value, .. } if unit_value >= 0.0 => {
            Ok(SizeAxis::Length(unit_value * 100.0, Unit::Percent))
        }
        Token::Dimension { value, unit, .. } if value >= 0.0 => {
            match length_with_unit(value, unit.as_ref()) {
                Value::Length(v, unit) => Ok(SizeAxis::Length(v, unit)),
                _ => Err(ParseError::new(position, "background-size: unknown unit")),
            }
        }
        _ => Err(ParseError::new(
            position,
            "background-size: expected a size",
        )),
    }
}

/// Expand `background-position: <x> <y>` into the per-axis longhands
/// `background-position-x` and `background-position-y`. The toy renderer
/// only acts on numeric (length / percentage) values today — the keyword
/// forms (`top`, `left`, `center`, etc.) drop through to a no-op so the
/// declaration still validates without contributing a longhand. HN's
/// vote arrow uses `background-position: 0 -10px` to slice a vertical
/// sprite strip, which the longhands let `background_image_command`
/// pick up at paint time.
pub(super) fn parse_background_position<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    // `<bg-position>` (1–4 values, step 5c-4); a comma list keeps the
    // first (top) layer's — the one image the engine paints.
    fn layer<'i>(input: &mut CssParser<'i>) -> Result<(Value, Value), ParseError> {
        input.skip_whitespace();
        let position = super::position::parse_position(input, super::position::Form::Background)?;
        input.skip_whitespace();
        input
            .expect_exhausted()
            .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
        Ok(position)
    }
    let mut layers = comma_list(input, layer)?.into_iter();
    let (x, y) = layers.next().ok_or_else(|| {
        ParseError::new(input.position().byte_index(), "background-position: empty")
    })?;
    Ok(vec![
        decl("background-position-x", x),
        decl("background-position-y", y),
    ])
}

/// `mask` (compat round 7 3f): the `background` layer grammar without a
/// colour. Like `background` the topmost layer with an image wins (one
/// mask image is painted); unlike it, an omitted position / size / repeat
/// resets to its initial value (`0% 0%`, `auto`, `repeat`) — all four are
/// read by paint.
pub(super) fn parse_mask_shorthand<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let layers = comma_list(input, parse_mask_layer)?;
    let top = layers
        .iter()
        .find(|layer| {
            matches!(
                layer.image,
                Some(Value::ImageUrl(_) | Value::Gradient(_) | Value::Relative(_))
            )
        })
        .or(layers.first())
        .ok_or_else(|| ParseError::new(input.position().byte_index(), "mask: empty"))?;
    let repeat = if top.repeat.is_empty() {
        "repeat"
    } else {
        repeat_style(&top.repeat).ok_or_else(|| {
            ParseError::new(input.position().byte_index(), "mask: bad repeat style")
        })?
    };
    let zero = Value::Length(0.0, Unit::Percent);
    let x = top.position.first().cloned().unwrap_or(zero.clone());
    let y = top.position.get(1).cloned().unwrap_or(zero);
    Ok(vec![
        decl(
            "mask-image",
            top.image.clone().unwrap_or(Value::Keyword("none".into())),
        ),
        decl("mask-position-x", x),
        decl("mask-position-y", y),
        decl(
            "mask-size",
            top.size
                .clone()
                .unwrap_or(Value::BackgroundSize(BackgroundSize::Size(
                    SizeAxis::Auto,
                    SizeAxis::Auto,
                ))),
        ),
        decl("mask-repeat", Value::Keyword(repeat.into())),
    ])
}

/// `mask-position` (3f): `<position>` like `background-position`, into
/// `mask-position-x` / `-y`; a comma list keeps the first layer.
pub(super) fn parse_mask_position<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let mut decls = parse_background_position(input)?;
    for decl in &mut decls {
        decl.name = decl.name.replacen("background", "mask", 1);
    }
    Ok(decls)
}

/// `mask-repeat` (3f): one `<repeat-style>` per layer, the first kept, as
/// a single keyword (see `repeat_style`).
pub(super) fn parse_mask_repeat<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    fn layer<'i>(input: &mut CssParser<'i>) -> Result<&'static str, ParseError> {
        let mut words = Vec::new();
        loop {
            input.skip_whitespace();
            if input.is_exhausted() {
                break;
            }
            let pos = input.position().byte_index();
            let word = input
                .expect_ident_cloned()
                .map_err(|e| convert_basic_error_at(pos, e))?
                .to_ascii_lowercase();
            if !is_repeat_keyword(&word) || words.len() == 2 {
                return Err(ParseError::new(pos, "mask-repeat: not a repeat style"));
            }
            words.push(word);
        }
        repeat_style(&words).ok_or_else(|| {
            ParseError::new(
                input.position().byte_index(),
                "mask-repeat: bad repeat style",
            )
        })
    }
    let layers = comma_list(input, layer)?;
    Ok(Value::Keyword(layers[0].into()))
}

// -----------------------------------------------------------------------------
// border family (step 1b) — on the existing key scheme: widths under
// `border-{side}`, styles `border-{side}-style`, colours
// `border-{side}-color` (the painter prefers these over `border-color`).
// -----------------------------------------------------------------------------

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

const BORDER_STYLES: &[&str] = &[
    "none", "hidden", "dotted", "dashed", "solid", "double", "groove", "ridge", "inset", "outset",
];

/// `border` / `border-{side}`: `<width> || <style> || <color>`, any order,
/// each at most once; an omitted part resets to its initial value
/// (`medium` = 3px, `none`, `currentcolor`).
pub(super) fn parse_border_shorthand<'i>(
    name: &str,
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let mut width: Option<Value> = None;
    let mut style: Option<String> = None;
    let mut color: Option<Value> = None;
    loop {
        input.skip_whitespace();
        if input.is_exhausted() {
            break;
        }
        let start = input.position().byte_index();
        if style.is_none()
            && let Ok(s) = input.try_parse(parse_border_style)
        {
            style = Some(s);
            continue;
        }
        if width.is_none()
            && let Ok(w) = input.try_parse(parse_border_width)
        {
            width = Some(w);
            continue;
        }
        if color.is_none()
            && let Ok(c) = input.try_parse(parse_border_color)
        {
            color = Some(c);
            continue;
        }
        return Err(ParseError::new(start, format!("{name}: unexpected value")));
    }
    if width.is_none() && style.is_none() && color.is_none() {
        return Err(ParseError::new(
            input.position().byte_index(),
            format!("{name}: empty"),
        ));
    }
    let width = width.unwrap_or(Value::Length(3.0, Unit::Px));
    let style = Value::Keyword(style.unwrap_or_else(|| "none".into()));
    let color = color.unwrap_or(Value::Keyword("currentcolor".into()));
    let sides: Vec<&str> = match name.strip_prefix("border-") {
        Some(side) => vec![side],
        None => SIDES.to_vec(),
    };
    let mut decls = Vec::new();
    for side in sides {
        decls.push(decl(&format!("border-{side}"), width.clone()));
        decls.push(decl(&format!("border-{side}-style"), style.clone()));
        decls.push(decl(&format!("border-{side}-color"), color.clone()));
    }
    Ok(decls)
}

/// `outline: <color> || <style> || <width>` (compat round 4 5c-2) →
/// `outline-width`/`-style`/`-color`; what it omits resets (`medium`,
/// `none`, `currentcolor`). The style takes `auto` but not `hidden`.
/// Painted by `render::display_list` (compat round 5 4d).
pub(super) fn parse_outline_shorthand<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let mut width: Option<Value> = None;
    let mut style: Option<String> = None;
    let mut color: Option<Value> = None;
    loop {
        input.skip_whitespace();
        if input.is_exhausted() {
            break;
        }
        let start = input.position().byte_index();
        if style.is_none()
            && let Ok(s) = input.try_parse(parse_outline_style)
        {
            style = Some(s);
            continue;
        }
        if width.is_none()
            && let Ok(w) = input.try_parse(parse_border_width)
        {
            width = Some(w);
            continue;
        }
        if color.is_none()
            && let Ok(c) = input.try_parse(parse_border_color)
        {
            color = Some(c);
            continue;
        }
        return Err(ParseError::new(start, "outline: unexpected value"));
    }
    if width.is_none() && style.is_none() && color.is_none() {
        return Err(ParseError::new(
            input.position().byte_index(),
            "outline: empty",
        ));
    }
    Ok(vec![
        decl(
            "outline-width",
            width.unwrap_or(Value::Length(3.0, Unit::Px)),
        ),
        decl(
            "outline-style",
            Value::Keyword(style.unwrap_or_else(|| "none".into())),
        ),
        decl(
            "outline-color",
            color.unwrap_or(Value::Keyword("currentcolor".into())),
        ),
    ])
}

fn parse_outline_style<'i>(input: &mut CssParser<'i>) -> Result<String, ParseError> {
    let position = input.position().byte_index();
    let ident = input
        .expect_ident_cloned()
        .map_err(|e| convert_basic_error_at(position, e))?
        .to_ascii_lowercase();
    if ident == "auto" || (ident != "hidden" && BORDER_STYLES.contains(&ident.as_str())) {
        Ok(ident)
    } else {
        Err(ParseError::new(position, "outline style: unknown keyword"))
    }
}

/// `border-width` / `border-style` / `border-color`: 1–4 values, top /
/// right / bottom / left as for `margin`.
pub(super) fn parse_border_sides<'i>(
    name: &str,
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let mut values = Vec::new();
    loop {
        input.skip_whitespace();
        if input.is_exhausted() || values.len() == 4 {
            break;
        }
        let value = match name {
            "border-width" => parse_border_width(input)?,
            "border-style" => Value::Keyword(parse_border_style(input)?),
            _ => parse_border_color(input)?,
        };
        values.push(value);
    }
    input
        .expect_exhausted()
        .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
    let [top, right, bottom, left] = four_sides(values).ok_or_else(|| {
        ParseError::new(input.position().byte_index(), format!("{name}: no value"))
    })?;
    let key = |side: &str| match name {
        "border-width" => format!("border-{side}"),
        "border-style" => format!("border-{side}-style"),
        _ => format!("border-{side}-color"),
    };
    Ok(vec![
        decl(&key("top"), top),
        decl(&key("right"), right),
        decl(&key("bottom"), bottom),
        decl(&key("left"), left),
    ])
}

/// `border-{side}-width` folds onto the width key `border-{side}`.
pub(super) fn parse_border_side_width<'i>(
    side: &str,
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    Ok(vec![decl(
        &format!("border-{side}"),
        parse_border_width(input)?,
    )])
}

/// `inset`: 1–4 of `top/right/bottom/left` (lengths, percentages, `auto`).
pub(super) fn parse_inset_shorthand<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let mut values = Vec::new();
    loop {
        input.skip_whitespace();
        if input.is_exhausted() || values.len() == 4 {
            break;
        }
        if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
            values.push(Value::Keyword("auto".into()));
            continue;
        }
        values.push(match parse_length_or_number(input)? {
            Value::Number(0.0) => Value::Length(0.0, Unit::Px),
            length @ (Value::Length(_, _) | Value::Calc(_)) => length,
            _ => {
                return Err(ParseError::new(
                    input.position().byte_index(),
                    "inset: expected a length",
                ));
            }
        });
    }
    input
        .expect_exhausted()
        .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
    let [top, right, bottom, left] = four_sides(values)
        .ok_or_else(|| ParseError::new(input.position().byte_index(), "inset: no value"))?;
    Ok(vec![
        decl("top", top),
        decl("right", right),
        decl("bottom", bottom),
        decl("left", left),
    ])
}

fn four_sides(values: Vec<Value>) -> Option<[Value; 4]> {
    Some(match values.as_slice() {
        [v] => [v.clone(), v.clone(), v.clone(), v.clone()],
        [v0, v1] => [v0.clone(), v1.clone(), v0.clone(), v1.clone()],
        [v0, v1, v2] => [v0.clone(), v1.clone(), v2.clone(), v1.clone()],
        [v0, v1, v2, v3] => [v0.clone(), v1.clone(), v2.clone(), v3.clone()],
        _ => return None,
    })
}

fn parse_border_style<'i>(input: &mut CssParser<'i>) -> Result<String, ParseError> {
    let position = input.position().byte_index();
    let ident = input
        .expect_ident_cloned()
        .map_err(|e| convert_basic_error_at(position, e))?;
    let lower = ident.to_ascii_lowercase();
    if BORDER_STYLES.contains(&lower.as_str()) {
        Ok(lower)
    } else {
        Err(ParseError::new(position, "border style: unknown keyword"))
    }
}

/// A border width: a non-negative length, a bare `0`, or `thin` /
/// `medium` / `thick` (1 / 3 / 5px, as Chrome) — or a math function
/// (step 5a; GitHub's `max(1px, .0625rem)`).
fn parse_border_width<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    input.skip_whitespace();
    if peek_math_function(input) {
        return match parse_length_or_number(input)? {
            Value::Number(0.0) => Ok(Value::Length(0.0, Unit::Px)),
            // (A negative result is clamped, CSS Values 4 §10.12: here, or
            // by the style pass once the units are known.)
            Value::Length(width, unit) => Ok(Value::Length(width.max(0.0), unit)),
            length @ Value::Calc(_) => Ok(length),
            _ => Err(ParseError::new(
                input.position().byte_index(),
                "border width: expected a length",
            )),
        };
    }
    let position = input.position().byte_index();
    let token = input
        .next()
        .map_err(|err| convert_basic_error_at(position, err))?
        .clone();
    let px = |v: f32| Ok(Value::Length(v, Unit::Px));
    match token {
        Token::Ident(ident) => match ident.to_ascii_lowercase().as_str() {
            "thin" => px(1.0),
            "medium" => px(3.0),
            "thick" => px(5.0),
            _ => Err(ParseError::new(position, "border width: unknown keyword")),
        },
        Token::Number { value: 0.0, .. } => px(0.0),
        Token::Dimension { value, unit, .. } if value >= 0.0 => {
            match length_with_unit(value, unit.as_ref()) {
                length @ Value::Length(_, _) => Ok(length),
                _ => Err(ParseError::new(position, "border width: unknown unit")),
            }
        }
        _ => Err(ParseError::new(position, "border width: expected a length")),
    }
}

fn parse_border_color<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    input.skip_whitespace();
    let position = input.position().byte_index();
    match parse_color_value(input)? {
        color @ Value::Color(_) => Ok(color),
        Value::Keyword(k) if k.eq_ignore_ascii_case("currentcolor") => {
            Ok(Value::Keyword("currentcolor".into()))
        }
        other => Err(ParseError::new(
            position,
            format!("border color: got {other:?}"),
        )),
    }
}

/// `background-image: <image> [, <image>]*` (5c-3): the topmost layer
/// that has an image (`none` if none does) — one image is all the engine
/// paints.
pub(super) fn parse_background_image_list<'i>(
    input: &mut CssParser<'i>,
) -> Result<Value, ParseError> {
    fn image<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
        input.skip_whitespace();
        let pos = input.position().byte_index();
        let value = super::parse::parse_value(input)?;
        input.skip_whitespace();
        input
            .expect_exhausted()
            .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
        match value {
            Value::ImageUrl(_) | Value::Gradient(_) | Value::Relative(_) => Ok(value),
            Value::Keyword(ref k) if k.eq_ignore_ascii_case("none") => {
                Ok(Value::Keyword("none".into()))
            }
            _ => Err(ParseError::new(pos, "background-image: not an image")),
        }
    }
    let images = comma_list(input, image)?;
    Ok(images
        .iter()
        .find(|v| !matches!(v, Value::Keyword(_)))
        .cloned()
        .unwrap_or(Value::Keyword("none".into())))
}
