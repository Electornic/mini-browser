use super::*;

// =============================================================================
// Declaration block parsing
// =============================================================================

/// Iterate the `{ ... }` body and collect declarations. Errors on individual
/// declarations are tolerated: the offending entry is dropped and the next one
/// continues. `RuleBodyParser` already scans past the next semicolon on error
/// so the tolerant behaviour matches the original parser.
pub(super) fn parse_declaration_block<'i>(
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let mut declarations = Vec::new();
    let mut handler = DeclHandler;
    let iter = cssparser::RuleBodyParser::new(input, &mut handler);
    for item in iter {
        match item {
            Ok(decls) => declarations.extend(decls),
            Err((_, source, _)) => note_dropped(source),
        }
    }
    Ok(declarations)
}

/// With a report active, notes what was dropped from a rule's body.
pub(super) fn note_dropped(source: &str) {
    if report::is_active() {
        // Classify outside `record`: it may re-parse the declaration.
        let dropped = report::dropped_declaration(source);
        report::record(|r| r.dropped_declarations.push(dropped));
    }
}

pub(super) struct DeclHandler;

impl<'i> cssparser::DeclarationParser<'i> for DeclHandler {
    type Declaration = Vec<Declaration>;
    type Error = CssError;

    fn parse_value<'t>(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut CssParser<'i>,
        _decl_start: &ParserState,
    ) -> Result<Self::Declaration, CssParseError<Self::Error>> {
        // Dispatch by property name to mirror the old `parse_declaration`. The
        // value-shape helpers each consume their delimited slice end-to-end so
        // `parse_value` itself just routes by name.
        // A Chrome `-webkit-` alias is the standard property (F2).
        let lower = name.to_ascii_lowercase();
        let name = properties::chrome_alias(&lower)
            .map(str::to_string)
            .unwrap_or_else(|| name.to_string());
        // The value ends before a `!`; what follows must be exactly
        // `!important` (any case, whitespace/comments allowed) — anything
        // else (`!ie`, `!important foo`) leaves input behind and the
        // declaration drops, as in Chrome. Value parsers never see the flag.
        let mut decls = input.parse_until_before(cssparser::Delimiter::Bang, |input| {
            // Custom properties are token sequences, and a value with
            // `var()` can only be parsed once substituted (step 1c): keep
            // both as source text for the cascade.
            let custom = name.starts_with("--");
            let state = input.state();
            let has_var = scan_var_references(input).map_err(CssParseError::custom)?;
            input.reset(&state);
            if custom || has_var {
                return Ok(unparsed_declarations(&name, take_raw(input)));
            }
            parse_declaration_value(&name, input).map_err(CssParseError::custom)
        })?;
        if input.try_parse(cssparser::parse_important).is_ok() {
            for decl in &mut decls {
                decl.important = true;
            }
        }
        Ok(decls)
    }
}

impl<'i> cssparser::AtRuleParser<'i> for DeclHandler {
    type Prelude = ();
    type AtRule = Vec<Declaration>;
    type Error = CssError;
}

impl<'i> cssparser::QualifiedRuleParser<'i> for DeclHandler {
    type Prelude = ();
    type QualifiedRule = Vec<Declaration>;
    type Error = CssError;
}

impl<'i> cssparser::RuleBodyItemParser<'i, Vec<Declaration>, CssError> for DeclHandler {
    fn parse_declarations(&self) -> bool {
        true
    }

    fn parse_qualified(&self) -> bool {
        false
    }
}

/// Per-property dispatch: returns the longhand declarations contributed by
/// a single source declaration. Shorthands like `border-radius` and `flex`
/// expand to several entries.
fn parse_declaration_value<'i>(
    name: &str,
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    // Flow-relative properties become physical ones (follow-up F1).
    if let Some(mapping) = logical::logical(name) {
        return parse_logical(mapping, input);
    }
    // CSS-wide keywords are valid for every property; a shorthand passes
    // them to each of its longhands (the cascade resolves them, step 1b).
    if let Ok(keyword) = input.try_parse(parse_css_wide_keyword) {
        return Ok(longhands_of(name)
            .into_iter()
            .map(|longhand| Declaration {
                name: longhand,
                value: Value::Keyword(keyword.clone()),
                important: false,
            })
            .collect());
    }
    if name == "all" {
        return Err(ParseError::new(
            input.position().byte_index(),
            "all: only CSS-wide keywords",
        ));
    }
    let single = |value: Value| {
        Ok(vec![Declaration {
            name: name.to_string(),
            value,
            important: false,
        }])
    };
    match name {
        "border" | "border-top" | "border-right" | "border-bottom" | "border-left" => {
            return parse_border_shorthand(name, input);
        }
        "border-width" | "border-style" | "border-color" => return parse_border_sides(name, input),
        "border-top-width" | "border-right-width" | "border-bottom-width" | "border-left-width" => {
            let side = &name["border-".len()..name.len() - "-width".len()];
            return parse_border_side_width(side, input);
        }
        "inset" => return parse_inset_shorthand(input),
        "font-family" => return single(parse_font_family(input)?),
        "font" => return parse_font_shorthand(input),
        "background-size" => return single(parse_background_size(input)?),
        "clip" | "clip-path" => return single(parse_clip(name, input)?),
        // Step 5a layout values (`grid-gap` arrives as `gap` — alias).
        "gap" => return parse_gap_shorthand(input),
        "overflow" => return parse_overflow_shorthand(input),
        "flex-flow" => return parse_flex_flow_shorthand(input),
        "aspect-ratio" => return single(parse_aspect_ratio(input)?),
        "content" => return single(parse_content(input)?),
        // Compat round 6 3c: counters and list markers.
        "counter-reset" | "counter-increment" | "counter-set" => {
            return single(parse_counter_changes(name, input)?);
        }
        "list-style" => return parse_list_style_shorthand(input),
        "text-decoration" | "text-decoration-line" => {
            return parse_text_decoration(name, input);
        }
        "list-style-type" => return single(parse_list_style_type(input)?),
        "outline" => return parse_outline_shorthand(input),
        "background-image" => return single(parse_background_image_list(input)?),
        // Compat round 7 3f: one mask image, painted as an alpha mask.
        "mask" => return parse_mask_shorthand(input),
        "mask-image" => return single(parse_background_image_list(input)?),
        "mask-size" => return single(parse_background_size(input)?),
        "mask-position" => return parse_mask_position(input),
        "mask-repeat" => return single(parse_mask_repeat(input)?),
        // Step 5c-4: parsed, nothing reads them yet.
        "object-position" => {
            return single(position::parse_position_property(
                input,
                position::Form::Position,
                false,
            )?);
        }
        "transform-origin" => {
            return single(position::parse_position_property(
                input,
                position::Form::Origin,
                true,
            )?);
        }
        "perspective-origin" => {
            return single(position::parse_position_property(
                input,
                position::Form::Origin,
                false,
            )?);
        }
        "grid-area" => return parse_grid_area(input),
        _ if is_parse_only(name) => return single(parse_raw(input)?),
        _ => {}
    }
    if name == "border-radius" {
        return parse_border_radius_shorthand(name, input);
    }
    if name == "padding" || name == "margin" {
        return parse_box_edge_shorthand(name, input);
    }
    if name == "box-shadow" {
        let value = parse_box_shadow_value(input)?;
        return Ok(vec![Declaration {
            name: name.to_string(),
            value,
            important: false,
        }]);
    }
    if name == "text-shadow" {
        let value = parse_text_shadow_value(input)?;
        return Ok(vec![Declaration {
            name: name.to_string(),
            value,
            important: false,
        }]);
    }
    if name == "transform" {
        let value = parse_transform_value(input)?;
        return Ok(vec![Declaration {
            name: name.to_string(),
            value,
            important: false,
        }]);
    }
    if name == "flex" {
        return parse_flex_shorthand(input);
    }
    if name == "background" {
        return parse_background_shorthand(input);
    }
    if name == "background-position" {
        return parse_background_position(input);
    }
    if matches!(
        name,
        "grid-template-columns" | "grid-template-rows" | "grid-auto-columns" | "grid-auto-rows"
    ) {
        let value = parse_grid_track_list(input)?;
        return Ok(vec![Declaration {
            name: name.to_string(),
            value,
            important: false,
        }]);
    }
    if name == "grid-auto-flow" {
        let value = parse_grid_auto_flow(input)?;
        return Ok(vec![Declaration {
            name: name.to_string(),
            value,
            important: false,
        }]);
    }
    if name == "grid-column" || name == "grid-row" {
        let value = parse_grid_placement(input)?;
        return Ok(vec![Declaration {
            name: name.to_string(),
            value,
            important: false,
        }]);
    }
    if name == "grid-template-areas" {
        let value = parse_grid_template_areas(input)?;
        return Ok(vec![Declaration {
            name: name.to_string(),
            value,
            important: false,
        }]);
    }
    if name == "grid-template" {
        return parse_grid_template_shorthand(input);
    }

    let from_math = parse::peek_math_function(input);
    let mut value = unitless_zero_as_length(name, parse_value(input)?);
    // `-webkit-sticky` is Chrome's spelling of `sticky` (compat round 6
    // 3d — kakaocorp writes it before `position: sticky`).
    if name == "position"
        && matches!(&value, Value::Keyword(k) if k.eq_ignore_ascii_case("-webkit-sticky"))
    {
        value = Value::Keyword("sticky".into());
    }
    // A system colour keyword in a colour-valued property (step 5b).
    if matches!(
        properties::lookup(name),
        Some(properties::ValueKind::Color(_))
    ) {
        value = parse::system_color_value(value);
    }
    // Where a length goes, neither a bare number nor an unknown unit does
    // (`width: 300`, `top: 2foo`): the declaration drops, so an earlier one
    // stays. (`line-height` takes a number.)
    let is_no_length = match &value {
        Value::Number(_) => name != "line-height",
        // (An unknown unit is a keyword by now: `2foo`, `-.5foo`.)
        Value::Keyword(keyword) => keyword
            .trim_start_matches(['-', '.'])
            .starts_with(|c: char| c.is_ascii_digit()),
        _ => false,
    };
    if is_no_length
        && matches!(
            properties::lookup(name),
            Some(properties::ValueKind::Length(_))
        )
    {
        return Err(ParseError::new(
            input.position().byte_index(),
            "not a length",
        ));
    }
    // A math function is a length only where a length goes (step 5a):
    // `color: calc(1px)` drops, as in Chrome.
    if matches!(value, Value::Calc(_))
        && !matches!(
            properties::lookup(name),
            Some(properties::ValueKind::Length(_))
        )
    {
        return Err(ParseError::new(
            input.position().byte_index(),
            "a length calc() where no length goes",
        ));
    }
    // Flexbox: negative flex factors are invalid (the declaration drops, as
    // in Chrome). A negative shrink weight would grow overflowing items.
    if matches!(name, "flex-grow" | "flex-shrink") && matches!(value, Value::Number(n) if n < 0.0) {
        return Err(ParseError::new(
            input.position().byte_index(),
            "negative flex factors are invalid",
        ));
    }
    // Sizes, padding, `font-size`, `line-height` and `flex-basis` take no
    // negative value (CSS 2.1 §10.2, §10.4, §10.5, §10.7, §8.4, §15.7,
    // §10.8.1; css-flexbox §7.2): the declaration drops, as in Chrome, so
    // an earlier one stays. A negative `calc()` is clamped at computed-value
    // time instead (CSS Values 4 §10.12) — it parses, and one that folded
    // to a constant here is clamped now.
    if takes_no_negative(name)
        && let Value::Length(n, _) | Value::Number(n) = &mut value
        && *n < 0.0
    {
        if !from_math {
            return Err(ParseError::new(
                input.position().byte_index(),
                "a negative value where none goes",
            ));
        }
        *n = 0.0;
    }
    Ok(vec![Declaration {
        name: name.to_string(),
        value,
        important: false,
    }])
}

/// The properties [`parse_declaration_value`]'s generic path refuses a
/// negative length or number for (their shorthands check their own parts).
fn takes_no_negative(name: &str) -> bool {
    matches!(
        name,
        "width"
            | "height"
            | "min-width"
            | "min-height"
            | "max-width"
            | "max-height"
            | "padding-top"
            | "padding-right"
            | "padding-bottom"
            | "padding-left"
            | "font-size"
            | "line-height"
            | "flex-basis"
    )
}

/// A logical property's value through its physical properties' parsers.
fn parse_logical<'i>(
    mapping: logical::Logical,
    input: &mut CssParser<'i>,
) -> Result<Vec<Declaration>, ParseError> {
    let invalid = |input: &CssParser<'i>| {
        ParseError::new(
            input.position().byte_index(),
            "invalid logical property value",
        )
    };
    let parse = |name: &str, text: &str, input: &CssParser<'i>| {
        parse_property_value(name, text).ok_or_else(|| invalid(input))
    };
    match mapping {
        logical::Logical::Rename(physical) => parse_declaration_value(physical, input),
        logical::Logical::Pair(start, end) => {
            // One or two top-level components (a function is one).
            let mut parts = Vec::new();
            loop {
                input.skip_whitespace();
                let from = input.position();
                let opens_block = match input.next() {
                    Err(_) => break,
                    Ok(token) => matches!(
                        token,
                        cssparser::Token::Function(_)
                            | cssparser::Token::ParenthesisBlock
                            | cssparser::Token::SquareBracketBlock
                            | cssparser::Token::CurlyBracketBlock
                    ),
                };
                // A function is one component: take its block too, or the
                // slice stops at `calc(` (step 5a).
                if opens_block {
                    let _ = input.parse_nested_block(|block| {
                        while block.next_including_whitespace_and_comments().is_ok() {}
                        Ok::<(), cssparser::ParseError<()>>(())
                    });
                }
                parts.push(input.slice_from(from));
            }
            let (first, second) = match parts.as_slice() {
                [one] => (*one, *one),
                [one, two] => (*one, *two),
                _ => return Err(invalid(input)),
            };
            let mut declarations = parse(start, first, input)?;
            declarations.extend(parse(end, second, input)?);
            Ok(declarations)
        }
        logical::Logical::Both(start, end) => {
            let from = input.position();
            while input.next().is_ok() {}
            let text = input.slice_from(from);
            let mut declarations = parse(start, text, input)?;
            declarations.extend(parse(end, text, input)?);
            Ok(declarations)
        }
    }
}

/// What the `font` shorthand sets (CSS Fonts 4 §2.8): everything it can
/// write, the omitted ones back to `normal`. The longhands it only resets
/// (`font-size-adjust`, `font-kerning`, the other `font-variant-*`…) are
/// not modelled here.
const FONT_LONGHANDS: [&str; 7] = [
    "font-style",
    "font-variant",
    "font-weight",
    "font-stretch",
    "font-size",
    "line-height",
    "font-family",
];

/// `font: [<style> || <variant-css2> || <weight> || <stretch-css3>]?
/// <size> [/ <line-height>]? <family>` (CSS Fonts 4 §2.8), each part
/// through its longhand's own parser. The system-font keywords (`caption`,
/// `menu`…) aren't modelled: the declaration drops, as before.
fn parse_font_shorthand<'i>(input: &mut CssParser<'i>) -> Result<Vec<Declaration>, ParseError> {
    let start = input.position().byte_index();
    let invalid = || ParseError::new(start, "font: invalid value");
    // One top-level component as source text (a function with its block).
    fn component<'i>(input: &mut CssParser<'i>) -> Option<&'i str> {
        input.skip_whitespace();
        let from = input.position();
        let opens_block = matches!(
            input.next().ok()?,
            cssparser::Token::Function(_)
                | cssparser::Token::ParenthesisBlock
                | cssparser::Token::SquareBracketBlock
        );
        if opens_block {
            let _ = input.parse_nested_block(|block| {
                while block.next_including_whitespace_and_comments().is_ok() {}
                Ok::<(), cssparser::ParseError<()>>(())
            });
        }
        Some(input.slice_from(from))
    }
    // The value a longhand gets from `text`, if it is one that longhand
    // takes: a typed value, or a keyword its table entry lists (the
    // generic parser keeps any identifier as a fallback `Keyword`).
    let longhand = |name: &str, text: &str| -> Option<Value> {
        let mut decls = parse_property_value(name, text)?;
        let value = (decls.len() == 1).then(|| decls.pop())??.value;
        let kind = properties::lookup(name)?;
        let typed = match &value {
            Value::Keyword(keyword) => kind.accepts_keyword(keyword),
            Value::Length(..) | Value::Calc(_) => matches!(kind, properties::ValueKind::Length(_)),
            Value::Number(n) => {
                name == "line-height" || (name == "font-weight" && (1.0..=1000.0).contains(n))
            }
            _ => name == "font-family",
        };
        (typed && !properties::CSS_WIDE_KEYWORDS.contains(&text.to_ascii_lowercase().as_str()))
            .then_some(value)
    };

    // The optional parts before the size, in any order, each at most once;
    // `normal` fills any of them.
    let mut slots: [Option<Value>; 4] = Default::default();
    let mut taken = 0;
    let size = loop {
        let text = component(input).ok_or_else(invalid)?;
        let lower = text.to_ascii_lowercase();
        let slot = match lower.as_str() {
            "normal" => None,
            "italic" | "oblique" => Some(0),
            "small-caps" => Some(1),
            "bold" | "bolder" | "lighter" => Some(2),
            "ultra-condensed" | "extra-condensed" | "condensed" | "semi-condensed"
            | "semi-expanded" | "expanded" | "extra-expanded" | "ultra-expanded" => Some(3),
            _ if longhand("font-weight", text).is_some_and(|v| matches!(v, Value::Number(_))) => {
                Some(2)
            }
            _ => break text,
        };
        taken += 1;
        if taken > 4 {
            return Err(invalid());
        }
        if let Some(slot) = slot {
            let name = FONT_LONGHANDS[slot];
            if slots[slot].is_some() {
                return Err(invalid());
            }
            slots[slot] = Some(match name {
                // Stored as written: nothing reads them yet.
                "font-variant" | "font-stretch" => Value::Keyword(lower),
                _ => longhand(name, text).ok_or_else(invalid)?,
            });
        }
    };
    let size = longhand("font-size", size).ok_or_else(invalid)?;
    input.skip_whitespace();
    let line_height = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        let text = component(input).ok_or_else(invalid)?;
        Some(longhand("line-height", text).ok_or_else(invalid)?)
    } else {
        None
    };
    input.skip_whitespace();
    let from = input.position();
    while input.next().is_ok() {}
    let family = longhand("font-family", input.slice_from(from)).ok_or_else(invalid)?;

    let normal = || Value::Keyword("normal".into());
    let [style, variant, weight, stretch] = slots;
    let values = [
        style.unwrap_or_else(normal),
        variant.unwrap_or_else(normal),
        weight.unwrap_or_else(normal),
        stretch.unwrap_or_else(normal),
        size,
        line_height.unwrap_or_else(normal),
        family,
    ];
    Ok(FONT_LONGHANDS
        .iter()
        .zip(values)
        .map(|(name, value)| Declaration {
            name: name.to_string(),
            value,
            important: false,
        })
        .collect())
}

/// How deeply a value may nest blocks, functions and `var()` fallbacks
/// before the engine gives up on it — the walks over them recurse, and a
/// stack overflow is an uncatchable abort (Robustness Rule 2). Past it a
/// declaration drops at parse time, or is invalid at computed-value time
/// during `var()` substitution (a custom-property chain counts each link).
/// Same as `media::MAX_MEDIA_NESTING`; real pages stay far below.
pub const MAX_VAR_NESTING: usize = MAX_MEDIA_NESTING;

/// Whether the value contains a `var()` (at any nesting depth); an error
/// for a malformed one — `var(` must start with a `--name`, optionally
/// followed by a comma and a fallback — or for nesting past
/// [`MAX_VAR_NESTING`], which drops the declaration.
fn scan_var_references<'i>(input: &mut CssParser<'i>) -> Result<bool, ParseError> {
    scan_var_references_at(input, 0)
}

fn scan_var_references_at<'i>(input: &mut CssParser<'i>, depth: usize) -> Result<bool, ParseError> {
    if depth > MAX_VAR_NESTING {
        return Err(ParseError::new(
            input.position().byte_index(),
            "value nested too deeply",
        ));
    }
    let mut found = false;
    loop {
        let token = match input.next() {
            Ok(token) => token.clone(),
            Err(_) => return Ok(found),
        };
        let nested = match token {
            cssparser::Token::Function(ref f) if f.eq_ignore_ascii_case("var") => {
                found = true;
                input
                    .parse_nested_block(|inner| {
                        check_var_arguments(inner, depth + 1).map_err(CssParseError::custom)
                    })
                    .map_err(error::convert_error)?;
                continue;
            }
            cssparser::Token::Function(_)
            | cssparser::Token::ParenthesisBlock
            | cssparser::Token::SquareBracketBlock
            | cssparser::Token::CurlyBracketBlock => input
                .parse_nested_block(|inner| {
                    scan_var_references_at(inner, depth + 1).map_err(CssParseError::custom)
                })
                .map_err(error::convert_error)?,
            _ => false,
        };
        found |= nested;
    }
}

fn check_var_arguments<'i>(input: &mut CssParser<'i>, depth: usize) -> Result<(), ParseError> {
    let position = input.position().byte_index();
    let name_ok =
        matches!(input.next(), Ok(cssparser::Token::Ident(name)) if name.starts_with("--"));
    if !name_ok {
        return Err(ParseError::new(
            position,
            "var() needs a --custom-property name",
        ));
    }
    if input.is_exhausted() {
        return Ok(());
    }
    if input.expect_comma().is_err() {
        return Err(ParseError::new(
            position,
            "var(): expected `,` before the fallback",
        ));
    }
    // The fallback is any tokens; nested `var()`s are checked too.
    scan_var_references_at(input, depth).map(|_| ())
}

/// The rest of the value as trimmed source text.
fn take_raw<'i>(input: &mut CssParser<'i>) -> String {
    let start = input.position();
    while input.next_including_whitespace_and_comments().is_ok() {}
    input.slice_from(start).trim().to_string()
}

/// `name: raw` kept for the cascade: a custom property as itself; any
/// other property on each longhand it sets (`longhands_of`), carrying the
/// shorthand to re-parse with.
fn unparsed_declarations(name: &str, raw: String) -> Vec<Declaration> {
    if name.starts_with("--") {
        return vec![Declaration {
            name: name.to_string(),
            value: Value::Unparsed {
                shorthand: None,
                raw,
            },
            important: false,
        }];
    }
    let longhands = longhands_of(name);
    let shorthand = (longhands.len() != 1 || longhands[0] != name).then(|| name.to_string());
    longhands
        .into_iter()
        .map(|longhand| Declaration {
            name: longhand,
            value: Value::Unparsed {
                shorthand: shorthand.clone(),
                raw: raw.clone(),
            },
            important: false,
        })
        .collect()
}

/// Parse `text` as the value of `name` (a property or a shorthand) — the
/// re-parse after `var()` substitution (step 1c). `None` when invalid.
pub fn parse_property_value(name: &str, text: &str) -> Option<Vec<Declaration>> {
    let name = properties::chrome_alias(name).unwrap_or(name);
    let mut parser = CssParser::new(text);
    parser
        .parse_entirely(|input| {
            parse_declaration_value(name, input).map_err(CssParseError::<CssError>::custom)
        })
        .ok()
}

/// `inherit | initial | unset | revert | revert-layer`, alone, lower-cased.
fn parse_css_wide_keyword<'i>(input: &mut CssParser<'i>) -> Result<String, ()> {
    let ident = input.expect_ident_cloned().map_err(|_| ())?;
    let lower = ident.to_ascii_lowercase();
    if !properties::CSS_WIDE_KEYWORDS.contains(&lower.as_str()) {
        return Err(());
    }
    input.skip_whitespace();
    input.expect_exhausted().map_err(|_| ())?;
    Ok(lower)
}

/// The longhands a shorthand sets, under the engine's keys; any other name
/// is its own single longhand.
fn longhands_of(name: &str) -> Vec<String> {
    if let Some(mapping) = logical::logical(name) {
        return logical::targets(mapping)
            .into_iter()
            .flat_map(longhands_of)
            .collect();
    }
    const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
    let each = |f: &dyn Fn(&str) -> String| SIDES.iter().map(|side| f(side)).collect();
    match name {
        "margin" | "padding" => each(&|side| format!("{name}-{side}")),
        "inset" => each(&|side| side.to_string()),
        "border" => SIDES
            .iter()
            .flat_map(|side| {
                [
                    format!("border-{side}"),
                    format!("border-{side}-style"),
                    format!("border-{side}-color"),
                ]
            })
            .collect(),
        "border-top" | "border-right" | "border-bottom" | "border-left" => {
            vec![
                name.to_string(),
                format!("{name}-style"),
                format!("{name}-color"),
            ]
        }
        "border-width" => each(&|side| format!("border-{side}")),
        "border-style" => each(&|side| format!("border-{side}-style")),
        "border-color" => each(&|side| format!("border-{side}-color")),
        "border-top-width" | "border-right-width" | "border-bottom-width" | "border-left-width" => {
            vec![name.trim_end_matches("-width").to_string()]
        }
        "border-radius" => [
            "border-top-left-radius",
            "border-top-right-radius",
            "border-bottom-right-radius",
            "border-bottom-left-radius",
        ]
        .map(String::from)
        .to_vec(),
        "gap" | "grid-gap" => ["row-gap", "column-gap"].map(String::from).to_vec(),
        "overflow" => ["overflow-x", "overflow-y"].map(String::from).to_vec(),
        "flex-flow" => ["flex-direction", "flex-wrap"].map(String::from).to_vec(),
        // (One value under both names, which is what both declare.)
        "text-decoration" | "text-decoration-line" => ["text-decoration", "text-decoration-line"]
            .map(String::from)
            .to_vec(),
        "list-style" => ["list-style-position", "list-style-image", "list-style-type"]
            .map(String::from)
            .to_vec(),
        "outline" => ["outline-width", "outline-style", "outline-color"]
            .map(String::from)
            .to_vec(),
        "grid-area" => ["grid-area", "grid-row", "grid-column"]
            .map(String::from)
            .to_vec(),
        "flex" => ["flex-grow", "flex-shrink", "flex-basis"]
            .map(String::from)
            .to_vec(),
        "font" => FONT_LONGHANDS.map(String::from).to_vec(),
        "background" => [
            "background-color",
            "background-image",
            "background-position-x",
            "background-position-y",
            "background-size",
        ]
        .map(String::from)
        .to_vec(),
        "background-position" => ["background-position-x", "background-position-y"]
            .map(String::from)
            .to_vec(),
        "mask" => [
            "mask-image",
            "mask-position-x",
            "mask-position-y",
            "mask-size",
            "mask-repeat",
        ]
        .map(String::from)
        .to_vec(),
        "mask-position" => ["mask-position-x", "mask-position-y"]
            .map(String::from)
            .to_vec(),
        "grid-template" => [
            "grid-template-rows",
            "grid-template-columns",
            "grid-template-areas",
        ]
        .map(String::from)
        .to_vec(),
        other => vec![other.to_string()],
    }
}

/// A bare `0` is a valid `<length>` (CSS Values 4 §6.1); for a length-valued
/// property store it as `0px` — layout and the taffy bridge read `Length`
/// only, so `top: 0` as `Number(0)` was silently ignored (step 1q).
/// `line-height` is length-kinded in the table but a unitless number there
/// is a multiplier; number-valued properties (`opacity`, `z-index`,
/// `flex-grow`…) aren't length-kinded and keep `Number`.
pub(crate) fn unitless_zero_as_length(name: &str, value: Value) -> Value {
    match value {
        Value::Number(n)
            if n == 0.0
                && name != "line-height"
                && matches!(
                    properties::lookup(name),
                    Some(properties::ValueKind::Length(_))
                ) =>
        {
            Value::Length(0.0, Unit::Px)
        }
        other => other,
    }
}
