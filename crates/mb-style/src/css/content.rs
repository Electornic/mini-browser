// `content` (compat round 4 step 5c-1): the value of `::before`/`::after`.
// The style pass resolves it to text for the agent's accessible names and,
// since compat round 5 4a, to the generated box's children
// (`style::GeneratedContent`) — text leaves and `url()` image boxes.

use cssparser::{Parser as CssParser, Token};

use super::error::{convert_basic_error_at, token_error};
use super::{ParseError, Value};

/// One piece of a `content` list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentItem {
    /// A `<string>`.
    Text(String),
    /// `attr(<name>)` — the element's attribute, read by the style pass.
    Attr(String),
    /// `counter(<name>, <style>?)` (compat round 6 3c): the innermost
    /// counter's value in the style (lower-cased, `decimal` when left out).
    Counter { name: String, style: String },
    /// `counters(<name>, <string>, <style>?)`: every counter of the name
    /// in scope, outermost first, joined by `separator`.
    Counters {
        name: String,
        separator: String,
        style: String,
    },
    /// `open-quote` (true) / `close-quote` (false).
    Quote(bool),
    /// `url(…)` (compat round 5 4a): an image box — nothing a name reads.
    Image(String),
    /// `no-open-quote`/`no-close-quote`, a gradient or `image-set()`:
    /// nothing a name reads, nothing laid out.
    Nothing,
}

/// `content: <items> [/ <alt>]?`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentValue {
    pub items: Vec<ContentItem>,
    /// The alternative text after `/` (CSS Content 3): what a name reads
    /// instead of `items`. `Some(empty)` = say nothing (`"\f8ff" / ""`).
    pub alt: Option<Vec<ContentItem>>,
}

/// `normal | none | [<string> | attr() | counter() | counters() |
/// open-quote | close-quote | no-open-quote | no-close-quote | <image>]+
/// [/ [<string> | attr()]+]?`
pub(super) fn parse_content<'i>(input: &mut CssParser<'i>) -> Result<Value, ParseError> {
    input.skip_whitespace();
    if let Ok(keyword) = input.try_parse(|i| -> Result<String, ()> {
        let ident = i
            .expect_ident_cloned()
            .map_err(|_| ())?
            .to_ascii_lowercase();
        i.skip_whitespace();
        i.expect_exhausted().map_err(|_| ())?;
        matches!(ident.as_str(), "normal" | "none")
            .then_some(ident)
            .ok_or(())
    }) {
        return Ok(Value::Keyword(keyword));
    }
    let items = parse_items(input, false)?;
    input.skip_whitespace();
    let alt = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        Some(parse_items(input, true)?)
    } else {
        None
    };
    input.skip_whitespace();
    input
        .expect_exhausted()
        .map_err(|e| convert_basic_error_at(input.position().byte_index(), e))?;
    Ok(Value::Content(Box::new(ContentValue { items, alt })))
}

/// Items up to `/` or the end. The alternative text (`alt`) takes only
/// strings and `attr()` — and may be empty (`/ ""` is one empty string).
fn parse_items<'i>(input: &mut CssParser<'i>, alt: bool) -> Result<Vec<ContentItem>, ParseError> {
    let mut items = Vec::new();
    loop {
        input.skip_whitespace();
        let state = input.state();
        let pos = input.position().byte_index();
        let token = match input.next() {
            Ok(token) => token.clone(),
            Err(_) => break,
        };
        let item = match token {
            Token::Delim('/') => {
                input.reset(&state);
                break;
            }
            Token::QuotedString(text) => ContentItem::Text(text.to_string()),
            Token::Function(name) => {
                let name = name.to_ascii_lowercase();
                input
                    .parse_nested_block(|inner| {
                        function_item(&name, inner, alt)
                            .map_err(cssparser::ParseError::<super::CssError>::custom)
                    })
                    .map_err(|_| ParseError::new(pos, "content: invalid function"))?
            }
            Token::UnquotedUrl(url) if !alt => ContentItem::Image(url.to_string()),
            Token::Ident(ident) if !alt => match ident.to_ascii_lowercase().as_str() {
                "open-quote" => ContentItem::Quote(true),
                "close-quote" => ContentItem::Quote(false),
                "no-open-quote" | "no-close-quote" => ContentItem::Nothing,
                _ => return Err(ParseError::new(pos, "content: unknown keyword")),
            },
            other => return Err(token_error(input, &other, "content: unexpected token")),
        };
        items.push(item);
    }
    if items.is_empty() {
        return Err(ParseError::new(
            input.position().byte_index(),
            "content: no value",
        ));
    }
    Ok(items)
}

fn function_item<'i>(
    name: &str,
    input: &mut CssParser<'i>,
    alt: bool,
) -> Result<ContentItem, ParseError> {
    let rest = |input: &mut CssParser<'i>| {
        while input.next_including_whitespace_and_comments().is_ok() {}
    };
    match name {
        "attr" => {
            input.skip_whitespace();
            let pos = input.position().byte_index();
            let attr = input
                .expect_ident_cloned()
                .map_err(|e| convert_basic_error_at(pos, e))?
                .to_ascii_lowercase();
            // A type or fallback after the name: accepted, not modelled.
            rest(input);
            Ok(ContentItem::Attr(attr))
        }
        "counter" | "counters" if !alt => {
            input.skip_whitespace();
            let pos = input.position().byte_index();
            let counter = input
                .expect_ident_cloned()
                .map_err(|e| convert_basic_error_at(pos, e))?
                .to_string();
            let comma = |input: &mut CssParser<'i>| {
                input.skip_whitespace();
                input.try_parse(|i| i.expect_comma()).is_ok()
            };
            let separator = if name == "counters" {
                if !comma(input) {
                    return Err(ParseError::new(pos, "counters(): no separator"));
                }
                input.skip_whitespace();
                let pos = input.position().byte_index();
                Some(
                    input
                        .expect_string_cloned()
                        .map_err(|e| convert_basic_error_at(pos, e))?
                        .to_string(),
                )
            } else {
                None
            };
            // The style: a name, or `symbols()` and the like — not
            // modelled, read as `decimal`.
            let style = if comma(input) {
                input.skip_whitespace();
                match input.next() {
                    Ok(Token::Ident(style)) => style.to_ascii_lowercase(),
                    _ => "decimal".to_string(),
                }
            } else {
                "decimal".to_string()
            };
            rest(input);
            Ok(match separator {
                Some(separator) => ContentItem::Counters {
                    name: counter,
                    separator,
                    style,
                },
                None => ContentItem::Counter {
                    name: counter,
                    style,
                },
            })
        }
        "url" if !alt => {
            input.skip_whitespace();
            let pos = input.position().byte_index();
            let url = input
                .expect_string_cloned()
                .map_err(|e| convert_basic_error_at(pos, e))?;
            rest(input);
            Ok(ContentItem::Image(url.to_string()))
        }
        "linear-gradient" | "radial-gradient" | "image-set" | "-webkit-image-set" if !alt => {
            rest(input);
            Ok(ContentItem::Nothing)
        }
        _ => Err(ParseError::new(
            input.position().byte_index(),
            "content: unsupported function",
        )),
    }
}
