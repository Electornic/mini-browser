// The descriptors of an `@font-face` rule: which text its font is for, and
// where the font is (docs/font-family.md steps 3 and 5).

use std::rc::Rc;

use cssparser::{
    CowRcStr, Delimiter, ParseError as CssParseError, Parser as CssParser, ParserState,
    RuleBodyParser, Token, UnicodeRange,
};

use super::media::{MediaBlock, MediaContext, evaluate_blocks};
use super::parse::parse_font_family;
use super::properties::{CSS_WIDE_KEYWORDS, GENERIC_FAMILIES};
use super::{CssError, ParseError, Stylesheet, Value};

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
    /// `unicode-range`: the characters it is for. Empty: all.
    pub range: Vec<(u32, u32)>,
}

/// One place a font may come from (`src`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontSource {
    /// `local()`: a font of the machine, by its full or PostScript name.
    Local(String),
    /// `url()` as it is written, and what its `format()` says it is, in
    /// lower case.
    Url { url: String, format: Option<String> },
}

impl FontSource {
    /// Whether the engine would ask for its file: a TrueType or OpenType one,
    /// packed (`woff`, `woff2`) or not, by its `format()` or its extension.
    /// One that says neither is asked for too, as in Chrome.
    pub fn is_readable(&self) -> bool {
        let FontSource::Url { url, format } = self else {
            return false;
        };
        let url = url.trim();
        let kind = if is_data_url(url) {
            // `data:font/ttf;base64,…`
            url[5..].split([';', ',']).next().unwrap_or("")
        } else {
            let path = url.split(['?', '#']).next().unwrap_or(url);
            let file = path.rsplit('/').next().unwrap_or(path);
            file.rsplit_once('.').map_or("", |(_, extension)| extension)
        };
        let kind = kind.to_ascii_lowercase();
        if ["ttf", "otf", "ttc", "otc", "woff", "woff2"].contains(&kind.as_str()) {
            return true;
        }
        match format.as_deref() {
            // `truetype-variations` is an old way to say it.
            Some(format) => ["truetype", "opentype", "collection", "woff", "woff2"]
                .contains(&format.trim_end_matches("-variations")),
            None => !["eot", "fontobject", "svg"]
                .iter()
                .any(|other| kind.contains(other)),
        }
    }

    fn is_usable(&self) -> bool {
        matches!(self, FontSource::Local(_)) || self.is_readable()
    }
}

pub fn is_data_url(url: &str) -> bool {
    url.get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("data:"))
}

/// An `@font-face` rule with a name.
#[derive(Debug, Clone, PartialEq)]
pub struct FontFaceRule {
    pub face: FontFace,
    /// In the order to try them in; empty when `src` is missing.
    pub sources: Vec<FontSource>,
    /// The innermost `@media` block it is in, as [`super::Rule::media`].
    pub media: Option<Rc<MediaBlock>>,
}

impl Stylesheet {
    /// The `@font-face` rules that count under `media`.
    pub fn font_faces_for(&self, media: &MediaContext) -> impl Iterator<Item = &FontFaceRule> {
        let conditional = self.font_faces.iter().any(|rule| rule.media.is_some());
        let blocks = if conditional {
            evaluate_blocks(&self.media, media)
        } else {
            Vec::new()
        };
        self.font_faces.iter().filter(move |rule| {
            let block = rule.media.as_ref();
            block.is_none_or(|block| blocks.get(block.index).copied().unwrap_or(false))
        })
    }
}

/// Reads the body of an `@font-face` rule. `None` without a name: no text
/// can ask for such a font. A descriptor that doesn't parse is left out, and
/// the one before it or the initial value stands.
pub(super) fn parse_font_face(input: &mut CssParser<'_>) -> Option<FontFaceRule> {
    let mut face = Descriptors::default();
    for _ in RuleBodyParser::new(input, &mut face) {}
    Some(FontFaceRule {
        face: FontFace {
            family: face.family?,
            weight: face.weight.unwrap_or((400, 400)),
            style: face.style,
            range: face.range,
        },
        sources: face.sources,
        media: None,
    })
}

#[derive(Default)]
struct Descriptors {
    family: Option<String>,
    weight: Option<(u16, u16)>,
    style: FontFaceStyle,
    range: Vec<(u32, u32)>,
    sources: Vec<FontSource>,
    /// Whether the engine can use one of them.
    usable: bool,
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
            "unicode-range" => self.range = input.parse_entirely(range)?,
            "src" => {
                // To a browser that can use none of a list, it is no `src`
                // (CSS Fonts 4 §4.3.1). Without another one it is kept, to
                // tell what the page wanted.
                let sources = sources(input)?;
                let usable = sources.iter().any(FontSource::is_usable);
                if usable || !self.usable {
                    (self.sources, self.usable) = (sources, usable);
                }
            }
            _ => while input.next().is_ok() {},
        }
        Ok(())
    }
}

fn invalid(what: &'static str) -> CssParseError<CssError> {
    CssParseError::custom(ParseError::new(0, what))
}

/// `unicode-range`, in order; empty when it is every character.
fn range(input: &mut CssParser<'_>) -> Result<Vec<(u32, u32)>, CssParseError<CssError>> {
    let ranges = input.parse_comma_separated(|i| Ok(UnicodeRange::parse(i)?))?;
    let mut ranges: Vec<_> = ranges
        .iter()
        .map(|range| (range.start, range.end))
        .collect();
    ranges.sort_unstable();
    ranges.dedup_by(|next, range| {
        let joined = next.0 <= range.1.saturating_add(1);
        if joined {
            range.1 = range.1.max(next.1);
        }
        joined
    });
    if ranges == [(0, u32::from(char::MAX))] {
        ranges.clear();
    }
    Ok(ranges)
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

/// `src`: the entries that are right, in order. One that isn't is left out
/// (CSS Fonts 4 §4.3.1); with none, so is the descriptor.
fn sources(input: &mut CssParser<'_>) -> Result<Vec<FontSource>, CssParseError<CssError>> {
    let mut sources = Vec::new();
    loop {
        let entry = input.parse_until_before(Delimiter::Comma, |entry| {
            let source = entry.try_parse(source);
            while entry.next().is_ok() {}
            source
        });
        sources.extend(entry.ok());
        if input.next().is_err() {
            break;
        }
    }
    if sources.is_empty() {
        return Err(invalid("src: expected a source"));
    }
    Ok(sources)
}

/// `local(<name>) | <url> [format(<name>)]? [tech(…)]?`
fn source(input: &mut CssParser<'_>) -> Result<FontSource, CssParseError<CssError>> {
    if input
        .try_parse(|i| i.expect_function_matching("local"))
        .is_ok()
    {
        let name = input.parse_nested_block(|name| name.parse_entirely(local_name))?;
        input.expect_exhausted()?;
        return Ok(FontSource::Local(name));
    }
    let url = input.expect_url()?.to_string();
    if url.trim().is_empty() {
        return Err(invalid("src: expected an address"));
    }
    let mut format = None;
    while !input.is_exhausted() {
        let hint = input.expect_function()?.to_ascii_lowercase();
        let word = input.parse_nested_block(|i| {
            let word = i.expect_ident_or_string()?.to_ascii_lowercase();
            // `format("woff2" supports variations)`, `tech(a, b)`.
            while i.next().is_ok() {}
            Ok::<_, CssParseError<CssError>>(word)
        })?;
        match hint.as_str() {
            "format" => format = Some(word),
            "tech" => {}
            _ => return Err(invalid("src: expected format()")),
        }
    }
    Ok(FontSource::Url { url, format })
}

/// A string, or words as they are written with one space between.
fn local_name(input: &mut CssParser<'_>) -> Result<String, CssParseError<CssError>> {
    if let Ok(name) = input.try_parse(|i| i.expect_string_cloned()) {
        return Ok(name.to_string());
    }
    let mut name = input.expect_ident()?.to_string();
    while !input.is_exhausted() {
        name.push(' ');
        name.push_str(input.expect_ident()?);
    }
    Ok(name)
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
