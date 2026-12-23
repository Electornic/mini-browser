// The descriptors of an `@font-face` rule that say which text its file is for
// (docs/font-family.md step 3).

use cssparser::{
    CowRcStr, ParseError as CssParseError, Parser as CssParser, ParserState, RuleBodyParser, Token,
};

use super::parse::parse_font_family;
use super::properties::{CSS_WIDE_KEYWORDS, GENERIC_FAMILIES};
use super::{CssError, ParseError, Value};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FontFaceStyle {
    #[default]
    Normal,
    Italic,
    Oblique,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFace {
    /// `font-family`: the name the page calls the font by.
    pub family: String,
    /// `font-weight`: the lightest and the heaviest text it is for.
    pub weight: (u16, u16),
    pub style: FontFaceStyle,
}

/// Reads the body of an `@font-face` rule. `None` without a name: no text
/// can ask for such a font. A descriptor that doesn't parse is left out, and
/// the one before it or the initial value stands.
pub fn parse_font_face(body: &str) -> Option<FontFace> {
    let mut face = Descriptors::default();
    let mut input = CssParser::new(body);
    for _ in RuleBodyParser::new(&mut input, &mut face) {}
    Some(FontFace {
        family: face.family?,
        weight: face.weight.unwrap_or((400, 400)),
        style: face.style,
    })
}

#[derive(Default)]
struct Descriptors {
    family: Option<String>,
    weight: Option<(u16, u16)>,
    style: FontFaceStyle,
}

impl<'i> cssparser::DeclarationParser<'i> for Descriptors {
    type Declaration = ();
    type Error = CssError;

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut CssParser<'i>,
        _start: &ParserState,
    ) -> Result<(), CssParseError<CssError>> {
        // Only a value that is right to its end counts.
        match name.to_ascii_lowercase().as_str() {
            "font-family" => self.family = Some(input.parse_entirely(family)?),
            "font-weight" => self.weight = Some(input.parse_entirely(weight)?),
            "font-style" => self.style = input.parse_entirely(style)?,
            _ => while input.next().is_ok() {},
        }
        Ok(())
    }
}

fn invalid(what: &'static str) -> CssParseError<CssError> {
    CssParseError::custom(ParseError::new(0, what))
}

/// One name, where the property takes a list. A keyword is one in quotes only.
fn family(input: &mut CssParser<'_>) -> Result<String, CssParseError<CssError>> {
    let start = input.state();
    let quoted = matches!(input.next(), Ok(Token::QuotedString(_)));
    input.reset(&start);
    match parse_font_family(input).map_err(CssParseError::custom)? {
        Value::FontFamilies(mut names)
            if names.len() == 1 && (quoted || !is_family_keyword(&names[0])) =>
        {
            Ok(names.remove(0))
        }
        _ => Err(invalid("font-family: expected one name")),
    }
}

/// Whether `name` means something of its own without quotes: a generic
/// family, or a word any property takes.
fn is_family_keyword(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    GENERIC_FAMILIES.contains(&name.as_str())
        || CSS_WIDE_KEYWORDS.contains(&name.as_str())
        || name == "default"
}

/// `auto | <font-weight-absolute>{1,2}`: a range is of a variable font.
fn weight(input: &mut CssParser<'_>) -> Result<(u16, u16), CssParseError<CssError>> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok((400, 400));
    }
    let first = one_weight(input)?;
    let last = input.try_parse(one_weight).unwrap_or(first);
    Ok((first.min(last), first.max(last)))
}

fn one_weight(input: &mut CssParser<'_>) -> Result<u16, CssParseError<CssError>> {
    match *input.next()? {
        Token::Ident(ref word) if word.eq_ignore_ascii_case("normal") => Ok(400),
        Token::Ident(ref word) if word.eq_ignore_ascii_case("bold") => Ok(700),
        Token::Number { value, .. } if (1.0..=1000.0).contains(&value) => Ok(value.round() as u16),
        _ => Err(invalid("font-weight: expected a weight")),
    }
}

/// `auto | normal | italic | oblique <angle>{0,2}`. The angles aren't kept.
fn style(input: &mut CssParser<'_>) -> Result<FontFaceStyle, CssParseError<CssError>> {
    let word = input.expect_ident_cloned()?.to_ascii_lowercase();
    match word.as_str() {
        "auto" | "normal" => Ok(FontFaceStyle::Normal),
        "italic" => Ok(FontFaceStyle::Italic),
        "oblique" => {
            for _ in 0..2 {
                let angle = |i: &mut CssParser<'_>| match i.next() {
                    Ok(Token::Dimension { unit, .. })
                        if ["deg", "grad", "rad", "turn"]
                            .iter()
                            .any(|angle| unit.eq_ignore_ascii_case(angle)) =>
                    {
                        Ok(())
                    }
                    _ => Err(()),
                };
                if input.try_parse(angle).is_err() {
                    break;
                }
            }
            Ok(FontFaceStyle::Oblique)
        }
        _ => Err(invalid("font-style: expected a style")),
    }
}

impl cssparser::AtRuleParser<'_> for Descriptors {
    type Prelude = ();
    type AtRule = ();
    type Error = CssError;
}

impl cssparser::QualifiedRuleParser<'_> for Descriptors {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = CssError;
}

impl cssparser::RuleBodyItemParser<'_, (), CssError> for Descriptors {
    fn parse_declarations(&self) -> bool {
        true
    }

    fn parse_qualified(&self) -> bool {
        false
    }
}
