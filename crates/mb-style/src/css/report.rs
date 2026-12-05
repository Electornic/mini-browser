//! What the stylesheet parser threw away, for compatibility surveys.
//!
//! The parser is tolerant: a rule whose selector it can't read, a
//! declaration whose value it can't read and every at-rule except `@media`
//! and `@layer` are dropped silently (that's the CSS error-recovery contract). On a real
//! site those silent drops are most of what goes wrong, so
//! [`parse_with_report`] runs the same parse and also hands back the dropped
//! pieces, each with a [`DropReason`]. Normal parsing never records (or
//! classifies) anything.
//!
//! [`DropReason::origin`] splits drops into **ours** (Chrome would keep it —
//! an engine gap to close) and **browser-too** (Chrome drops it as well — not
//! a target). The split is frozen for compat round 3
//! (docs/compat-round3.md "0b 분류표"); change the doc before the code.

use std::cell::RefCell;

use cssparser::{Parser as CssParser, Token};

use super::Stylesheet;
use super::media;
use super::properties::{self, ValueKind};
use super::supports;

/// Longest source excerpt kept per dropped item.
const EXCERPT_LIMIT: usize = 160;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParseReport {
    /// Rules dropped because the selector didn't parse.
    pub dropped_rules: Vec<DroppedRule>,
    /// Declarations dropped because the value (or the name) didn't parse —
    /// including nested rules inside a block, which the declaration parser
    /// sees as one broken declaration ([`DropReason::NestedRule`]).
    pub dropped_declarations: Vec<DroppedDeclaration>,
    /// Every at-rule seen, in source order.
    pub at_rules: Vec<AtRuleSeen>,
    /// Indexes (into `at_rules`) of the kept blocks being parsed, outer
    /// first — how a nested at-rule finds its [`AtRuleSeen::parent`].
    open_blocks: Vec<usize>,
}

/// Why something was dropped. Mechanical (what the parser hit), checked in
/// the order the variants are listed for declarations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DropReason {
    /// The block held a nested rule (`&:hover{…}`, `.child{…}`) — CSS
    /// nesting, which Chrome supports and we don't parse.
    NestedRule,
    /// No browser knows the property: a typo, `-moz-`/`-ms-`/`-o-`, an
    /// unknown `-webkit-` name, an IE hack name (`*zoom`).
    UnknownProperty,
    /// A known property with an old-IE value hack (`progid:`,
    /// `expression(`, `\9`, `\0`, `!ie`) — invalid in every modern browser.
    LegacyHack,
    /// The value carries `!important` and the same declaration without it
    /// parses — the flag itself broke it (before step 1a: every
    /// `!important`; since: a bug).
    Important,
    /// A known property without a dedicated parser got more than one
    /// token (`border: 1px solid`, comma lists, `calc(a) b`).
    MultiToken,
    /// A known property's value didn't parse for another reason (a
    /// dedicated parser rejected it, or one token nothing accepts). Chrome
    /// may or may not accept it; ambiguous counts as ours.
    InvalidValue,
    /// A rule whose selector uses something we don't parse.
    UnsupportedSelector,
    /// A selector with another engine's prefix (`::-moz-selection`,
    /// `:-ms-input-placeholder`) — Chrome drops the whole rule too.
    ForeignSelector,
    /// An at-rule whose body is skipped (`@supports`, `@font-face`, an
    /// invalid `@layer`…).
    SkippedAtRule,
    /// An at-rule with another engine's prefix (`@-moz-document`).
    ForeignAtRule,
    /// A value the spec makes invalid, so Chrome drops the declaration too
    /// — only the listed cases (compat round 4 step 5a, frozen table row
    /// `spec-invalid`): a grid line integer `0` or `span 0`.
    SpecInvalid,
}

/// Whether a drop is an engine gap ([`Origin::Ours`]) or what a real
/// browser does too ([`Origin::BrowserToo`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Origin {
    Ours,
    BrowserToo,
}

impl DropReason {
    /// Stable short code for reports (`summary.tsv`, `css.txt`).
    pub fn code(self) -> &'static str {
        match self {
            DropReason::NestedRule => "nested-rule",
            DropReason::UnknownProperty => "unknown-property",
            DropReason::LegacyHack => "legacy-hack",
            DropReason::Important => "important",
            DropReason::MultiToken => "multi-token",
            DropReason::InvalidValue => "invalid-value",
            DropReason::UnsupportedSelector => "unsupported-selector",
            DropReason::ForeignSelector => "foreign-selector",
            DropReason::SkippedAtRule => "skipped-at-rule",
            DropReason::ForeignAtRule => "foreign-at-rule",
            DropReason::SpecInvalid => "spec-invalid",
        }
    }

    /// The frozen ours / browser-too table.
    pub fn origin(self) -> Origin {
        match self {
            DropReason::UnknownProperty
            | DropReason::LegacyHack
            | DropReason::ForeignSelector
            | DropReason::ForeignAtRule
            | DropReason::SpecInvalid => Origin::BrowserToo,
            DropReason::NestedRule
            | DropReason::Important
            | DropReason::MultiToken
            | DropReason::InvalidValue
            | DropReason::UnsupportedSelector
            | DropReason::SkippedAtRule => Origin::Ours,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DroppedDeclaration {
    /// Lower-cased property name as written (`""` for a nested rule).
    pub property: String,
    /// `name: value` excerpt.
    pub text: String,
    pub reason: DropReason,
    /// [`value_features`] of the whole value (not the excerpt).
    pub features: Vec<&'static str>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DroppedRule {
    /// Selector excerpt (the end is kept: that's where it usually fails).
    pub selector: String,
    pub reason: DropReason,
    /// The pseudo-classes and pseudo-elements in the selector the engine
    /// can't parse on their own, in source order without repeats
    /// ([`selector_blockers`]). Empty = it failed on something else
    /// (nesting `&`, a namespace, a syntax error).
    pub blockers: Vec<String>,
    /// It parses, but stacks more combinator levels through `:is()`/
    /// `:where()`/`:not()` than `selector::MAX_COMBINATOR_NESTING`.
    pub over_nesting_cap: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AtRuleSeen {
    /// Lower-cased, without the `@`.
    pub name: String,
    /// The text between the name and the block (`(min-width: 768px)`).
    pub prelude: String,
    /// Whether the body's rules were kept (`@media` — evaluated per style
    /// pass, see [`media_verdict`]; `@layer`, statement form included) or
    /// the whole rule skipped.
    pub kept: bool,
    /// Size of a skipped body in source bytes (0 when kept or block-less).
    pub skipped_bytes: usize,
    /// Rules kept from a kept body, nested blocks' rules included.
    pub rules: usize,
    /// Index in [`ParseReport::at_rules`] of the kept block (`@media`,
    /// `@layer`) this one sits in (`None` at the top level).
    pub parent: Option<usize>,
    /// `false` for the statement form (`@layer a, b;`, `@import …;`).
    pub has_block: bool,
}

/// What the engine does with one `@media` block, for surveys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaVerdict {
    /// Whether the block's rules apply at the given viewport (on its own;
    /// an enclosing block is evaluated separately).
    pub applies: bool,
    /// Comma-separated queries in the prelude that failed to parse (each
    /// one counts as `not all`).
    pub invalid_queries: usize,
}

/// How the engine treats a `@media` block with this prelude at a
/// `viewport_width` × `viewport_height` CSS px viewport (light theme) —
/// the same parse and [`media::evaluate`] the cascade uses.
pub fn media_verdict(prelude: &str, viewport_width: f32, viewport_height: f32) -> MediaVerdict {
    let list = media::MediaQueryList::parse(prelude);
    MediaVerdict {
        applies: media::evaluate(
            &list,
            &media::MediaContext::new(viewport_width, viewport_height),
        ),
        invalid_queries: list.invalid_queries(),
    }
}

/// Whether the engine applies the body of a `@supports` block with this
/// prelude (on its own; an enclosing block is evaluated separately) — the
/// same parse and [`supports::evaluate`] the stylesheet parser uses. An
/// invalid prelude is false (the rule is dropped).
pub fn supports_verdict(prelude: &str) -> bool {
    supports::SupportsCondition::parse(prelude).is_some_and(|c| supports::evaluate(&c))
}

impl AtRuleSeen {
    /// Why the rule was dropped, or `None` when nothing was lost: a kept
    /// body, or `@charset` (an encoding hint, no content).
    pub fn drop_reason(&self) -> Option<DropReason> {
        if self.kept || self.name == "charset" {
            None
        } else if properties::is_foreign_vendor_prefix(&self.name) {
            Some(DropReason::ForeignAtRule)
        } else {
            Some(DropReason::SkippedAtRule)
        }
    }
}

thread_local! {
    static REPORT: RefCell<Option<ParseReport>> = const { RefCell::new(None) };
}

/// [`super::parse`] plus the list of what it dropped.
pub fn parse_with_report(source: &str) -> (Stylesheet, ParseReport) {
    REPORT.with(|slot| *slot.borrow_mut() = Some(ParseReport::default()));
    let sheet = super::parse(source).unwrap_or_default();
    let report = REPORT
        .with(|slot| slot.borrow_mut().take())
        .unwrap_or_default();
    (sheet, report)
}

pub(super) fn record(update: impl FnOnce(&mut ParseReport)) {
    REPORT.with(|slot| {
        if let Some(report) = slot.borrow_mut().as_mut() {
            update(report);
        }
    });
}

pub(super) fn is_active() -> bool {
    REPORT.with(|slot| slot.borrow().is_some())
}

/// Note an at-rule; returns its index in [`ParseReport::at_rules`] (`None`
/// when no report is being collected).
pub(super) fn record_at_rule(name: &str, prelude: &str, kept: bool) -> Option<usize> {
    REPORT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let report = slot.as_mut()?;
        let name = name.to_ascii_lowercase();
        // Conditions and layer name lists are kept whole: the probe
        // re-reads them.
        let prelude = if matches!(name.as_str(), "media" | "supports" | "layer") {
            excerpt_unbounded(prelude)
        } else {
            excerpt(prelude)
        };
        report.at_rules.push(AtRuleSeen {
            name,
            prelude,
            kept,
            skipped_bytes: 0,
            rules: 0,
            parent: report.open_blocks.last().copied(),
            has_block: true,
        });
        Some(report.at_rules.len() - 1)
    })
}

/// Note that the at-rule just recorded had no block (`@layer a, b;`).
pub(super) fn mark_block_less() {
    record(|r| {
        if let Some(seen) = r.at_rules.last_mut() {
            seen.has_block = false;
        }
    });
}

/// An at-rule whose body is not kept after all (an invalid
/// `@layer a, b { }`), or a skipped one's body size: `seen` (or, without
/// an index, the last at-rule recorded) is not kept and lost `bytes`.
pub(super) fn skip_body(seen: Option<usize>, bytes: usize) {
    record(|r| {
        let at_rule = match seen {
            Some(index) => r.at_rules.get_mut(index),
            None => r.at_rules.last_mut(),
        };
        if let Some(at_rule) = at_rule {
            at_rule.kept = false;
            at_rule.skipped_bytes = bytes;
        }
    });
}

/// Bracket the parse of a kept block's body: `enter` before, `leave`
/// with the number of rules it produced after.
pub(super) fn enter_block(index: Option<usize>) {
    if let Some(index) = index {
        record(|r| r.open_blocks.push(index));
    }
}

pub(super) fn leave_block(index: Option<usize>, rules: usize) {
    if let Some(index) = index {
        record(|r| {
            r.open_blocks.pop();
            if let Some(seen) = r.at_rules.get_mut(index) {
                seen.rules = rules;
            }
        });
    }
}

/// Classify a declaration the parser rejected, from its full source text.
pub(super) fn dropped_declaration(source: &str) -> DroppedDeclaration {
    let source = source.trim().trim_end_matches(';');
    let text = excerpt(source);
    if source.contains('{') {
        return DroppedDeclaration {
            property: String::new(),
            text,
            reason: DropReason::NestedRule,
            features: Vec::new(),
        };
    }
    let (name, value) = source.split_once(':').unwrap_or((source, ""));
    let property = name.trim().to_ascii_lowercase();
    let reason = declaration_reason(&property, value);
    let features = value_features(&property, value);
    DroppedDeclaration {
        property,
        text,
        reason,
        features,
    }
}

fn declaration_reason(property: &str, value: &str) -> DropReason {
    let Some(kind) = properties::lookup(property) else {
        return DropReason::UnknownProperty;
    };
    let lower = value.to_ascii_lowercase();
    if ["progid:", "expression(", "\\9", "\\0", "!ie"]
        .iter()
        .any(|hack| lower.contains(hack))
    {
        return DropReason::LegacyHack;
    }
    // A trailing `!important`: blame the flag only if the value before it
    // is accepted on its own; otherwise classify that value (step 1a — the
    // flag is parsed, so a drop that carries it is usually the value's).
    if let Some(before) = strip_trailing_important(value) {
        if parses_alone(property, before) {
            return DropReason::Important;
        }
        return value_reason(property, kind, before);
    }
    if has_important(&lower) {
        // `!important` followed by more tokens: invalid everywhere.
        return DropReason::InvalidValue;
    }
    value_reason(property, kind, value)
}

/// The frozen `spec-invalid` list (round 4 step 5a): a grid placement
/// property whose value has a line integer `0` or `span 0` — invalid per
/// css-grid-1 §8.3, so Chrome drops the declaration as well.
fn spec_invalid(property: &str, value: &str) -> bool {
    const GRID_LINES: [&str; 7] = [
        "grid-row",
        "grid-column",
        "grid-area",
        "grid-row-start",
        "grid-row-end",
        "grid-column-start",
        "grid-column-end",
    ];
    if !GRID_LINES.contains(&property) {
        return false;
    }
    value.split('/').any(|part| {
        let mut words = part.split_whitespace();
        match (words.next(), words.next(), words.next()) {
            (Some("0"), None, _) => true,
            (Some(span), Some("0"), None) => span.eq_ignore_ascii_case("span"),
            _ => false,
        }
    })
}

fn value_reason(property: &str, kind: ValueKind, value: &str) -> DropReason {
    if spec_invalid(property, value) {
        return DropReason::SpecInvalid;
    }
    if kind != ValueKind::Dedicated && top_level_tokens(value) > 1 {
        return DropReason::MultiToken;
    }
    DropReason::InvalidValue
}

/// `value` without a final `!important` (whitespace/comments allowed
/// around and inside it), or `None` when it doesn't end with one.
fn strip_trailing_important(value: &str) -> Option<&str> {
    let lower = value.to_ascii_lowercase();
    let at = lower.rfind('!')?;
    let rest = lower[at + 1..].replace("/**/", " ");
    (rest.trim() == "important").then(|| &value[..at])
}

/// Whether `property: value` is a declaration the parser keeps. Runs with
/// the report put aside so the probe parse doesn't record anything.
fn parses_alone(property: &str, value: &str) -> bool {
    let saved = REPORT.with(|slot| slot.borrow_mut().take());
    let kept = !super::parse_inline_style(&format!("{property}:{value}")).is_empty();
    REPORT.with(|slot| *slot.borrow_mut() = saved);
    kept
}

/// `!important` with any whitespace or comment between `!` and the word.
fn has_important(lower_value: &str) -> bool {
    lower_value.match_indices('!').any(|(at, _)| {
        lower_value[at + 1..]
            .trim_start()
            .trim_start_matches("/**/")
            .trim_start()
            .starts_with("important")
    })
}

/// Tokens at the top level of a value (a function or block is one).
fn top_level_tokens(value: &str) -> usize {
    let mut parser = CssParser::new(value);
    let mut count = 0;
    while parser.next().is_ok() {
        count += 1;
    }
    count
}

/// Classify a rule whose selector didn't parse.
pub(super) fn dropped_rule(source: &str) -> DroppedRule {
    let prelude_source = source.split('{').next().unwrap_or(source);
    let prelude = source
        .split('{')
        .next()
        .unwrap_or(source)
        .to_ascii_lowercase();
    let foreign = ["::-moz-", ":-moz-", "::-ms-", ":-ms-", "::-o-", ":-o-"]
        .iter()
        .any(|prefix| prelude.contains(prefix));
    DroppedRule {
        selector: rule_prelude(source),
        reason: if foreign {
            DropReason::ForeignSelector
        } else {
            DropReason::UnsupportedSelector
        },
        blockers: selector_blockers(prelude_source),
        over_nesting_cap: super::selector_over_nesting_cap(prelude_source),
    }
}

/// How deep [`selector_blockers`] looks into nested functions (`:not(:is(…))`).
const BLOCKER_DEPTH: usize = 32;

/// The pseudo-classes and pseudo-elements in `selector` the engine can't
/// parse on their own — what a dropped rule is blamed on. Each one is
/// tried alone through the real selector parser (`*:name`, `*::name`,
/// `*:name(args)`), so the answer follows the engine as it learns more.
/// A function whose arguments hold a blocker is blamed only if it fails
/// with a trivial argument too (`:not(:frob)` blames `:frob`, `:has(.a)`
/// blames `:has()`). Labels: `:name`, `::name`, `:name()`; `::-webkit-*`,
/// `::-moz-*` and the other vendor prefixes are one label each.
pub fn selector_blockers(selector: &str) -> Vec<String> {
    let mut out = Vec::new();
    collect_blockers(&mut CssParser::new(selector), &mut out, 0);
    out
}

/// Adds the blockers in `input` to `out`; whether it found any (repeats
/// of ones already in `out` included).
fn collect_blockers(input: &mut CssParser<'_>, out: &mut Vec<String>, depth: usize) -> bool {
    use cssparser::Token;
    let mut found = false;
    loop {
        let token = match input.next_including_whitespace() {
            Ok(token) => token.clone(),
            Err(_) => return found,
        };
        match token {
            Token::Colon => {
                let (double, next) = match input.next_including_whitespace() {
                    Ok(Token::Colon) => (true, input.next_including_whitespace().cloned()),
                    Ok(other) => (false, Ok(other.clone())),
                    Err(_) => return found,
                };
                match next {
                    Ok(Token::Ident(name)) => {
                        let element = double || is_css2_pseudo_element(&name);
                        if !pseudo_parses(element, &name, None) {
                            found = true;
                            push_blocker(out, out.len(), blocker_label(element, &name, false));
                        }
                    }
                    Ok(Token::Function(name)) => {
                        let element = double;
                        let at = out.len();
                        let mut inner_blamed = false;
                        let args = input
                            .parse_nested_block(|args| {
                                let start = args.position();
                                if depth < BLOCKER_DEPTH {
                                    inner_blamed = collect_blockers(args, out, depth + 1);
                                }
                                while args.next().is_ok() {}
                                Ok::<_, cssparser::ParseError<()>>(
                                    args.slice_from(start).to_owned(),
                                )
                            })
                            .unwrap_or_default();
                        found |= inner_blamed;
                        let fails = !pseudo_parses(element, &name, Some(&args))
                            && (!inner_blamed || !pseudo_parses(element, &name, Some("*")));
                        if fails {
                            found = true;
                            push_blocker(out, at, blocker_label(element, &name, true));
                        }
                    }
                    _ => {}
                }
            }
            Token::Function(_) | Token::ParenthesisBlock if depth < BLOCKER_DEPTH => {
                let _ = input.parse_nested_block(|inner| {
                    found |= collect_blockers(inner, out, depth + 1);
                    Ok::<_, cssparser::ParseError<()>>(())
                });
            }
            _ => {}
        }
    }
}

/// `:before`, `:after`, `:first-line`, `:first-letter` are pseudo-elements
/// even with one colon (CSS 2.1).
fn is_css2_pseudo_element(name: &str) -> bool {
    ["before", "after", "first-line", "first-letter"]
        .iter()
        .any(|legacy| name.eq_ignore_ascii_case(legacy))
}

fn pseudo_parses(element: bool, name: &str, args: Option<&str>) -> bool {
    let colons = if element { "::" } else { ":" };
    let selector = match args {
        Some(args) => format!("*{colons}{name}({args})"),
        None => format!("*{colons}{name}"),
    };
    super::parse_selector(&selector).is_ok()
}

/// `:before` and `::before` are one label (`::before`): the same
/// pseudo-element. `:-webkit-*` pseudo-classes keep their names (Chrome
/// knows some, `:-webkit-autofill`); every other vendor prefix collapses.
fn blocker_label(element: bool, name: &str, function: bool) -> String {
    let name = name.to_ascii_lowercase();
    let colons = if element { "::" } else { ":" };
    for prefix in ["-webkit-", "-moz-", "-ms-", "-o-"] {
        if name.starts_with(prefix) && (element || prefix != "-webkit-") {
            return format!("{colons}{prefix}*");
        }
    }
    let parens = if function { "()" } else { "" };
    format!("{colons}{name}{parens}")
}

fn push_blocker(out: &mut Vec<String>, at: usize, label: String) {
    if !out.contains(&label) {
        out.insert(at.min(out.len()), label);
    }
}

fn excerpt_unbounded(source: &str) -> String {
    source.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn excerpt(source: &str) -> String {
    let flat = excerpt_unbounded(source);
    match flat.char_indices().nth(EXCERPT_LIMIT) {
        Some((cut, _)) => format!("{}…", &flat[..cut]),
        None => flat,
    }
}

/// The step-5 value features (docs/compat-round3.md 5단계) in a
/// declaration's value, for the compat probe: math functions, viewport
/// units, `ex`, grid track functions and line names — each label once, in
/// first-seen order. Labels: `calc()` (vendor spellings too) `min()`
/// `max()` `clamp()` `viewport-unit` `ex` `repeat()` `fit-content()`
/// `line-names` (only in a track-list property) — and, named but not step
/// 5, `math()` (the other CSS math functions) and `env()`. Strings and
/// `url()` are opaque. Nesting past [`super::MAX_VAR_NESTING`] is not read.
pub fn value_features(property: &str, value: &str) -> Vec<&'static str> {
    let tracks = matches!(
        property,
        "grid-template-columns" | "grid-template-rows" | "grid-template" | "grid"
    );
    let mut out = Vec::new();
    collect_features(&mut CssParser::new(value), tracks, 0, &mut out);
    out
}

/// The labels [`value_features`] may return that step 5 is meant to read.
pub const STEP5_FEATURES: &[&str] = &[
    "calc()",
    "min()",
    "max()",
    "clamp()",
    "viewport-unit",
    "ex",
    "repeat()",
    "fit-content()",
    "line-names",
];

fn collect_features(
    parser: &mut CssParser<'_>,
    tracks: bool,
    depth: usize,
    out: &mut Vec<&'static str>,
) {
    while let Ok(token) = parser.next_including_whitespace_and_comments() {
        let (label, nested) = match token {
            Token::Function(name) => (function_feature(name), true),
            Token::Dimension { unit, .. } => (unit_feature(unit), false),
            Token::SquareBracketBlock => (tracks.then_some("line-names"), true),
            Token::ParenthesisBlock | Token::CurlyBracketBlock => (None, true),
            _ => (None, false),
        };
        if let Some(label) = label
            && !out.contains(&label)
        {
            out.push(label);
        }
        if nested && depth < super::MAX_VAR_NESTING {
            // Reads the block to its end, as `parse_nested_block` requires.
            let _ = parser.parse_nested_block(|inner| {
                collect_features(inner, tracks, depth + 1, out);
                Ok::<(), cssparser::ParseError<()>>(())
            });
        }
    }
}

fn function_feature(name: &str) -> Option<&'static str> {
    let name = name.to_ascii_lowercase();
    Some(match name.as_str() {
        "calc" | "-webkit-calc" | "-moz-calc" => "calc()",
        "min" => "min()",
        "max" => "max()",
        "clamp" => "clamp()",
        "repeat" => "repeat()",
        "fit-content" => "fit-content()",
        "env" => "env()",
        "round" | "mod" | "rem" | "abs" | "sign" | "sin" | "cos" | "tan" | "asin" | "acos"
        | "atan" | "atan2" | "pow" | "sqrt" | "hypot" | "log" | "exp" => "math()",
        _ => return None,
    })
}

fn unit_feature(unit: &str) -> Option<&'static str> {
    let unit = unit.to_ascii_lowercase();
    let viewport = matches!(
        unit.trim_start_matches(['d', 's', 'l']),
        "vw" | "vh" | "vi" | "vb" | "vmin" | "vmax"
    );
    if viewport {
        Some("viewport-unit")
    } else {
        (unit == "ex").then_some("ex")
    }
}

/// Who drops a kept declaration whose value is a `Keyword` its property
/// doesn't take (the probe's keyword fallback, step 5r): another engine's
/// prefixed value (`display: -ms-flexbox`, `width: -moz-fit-content`) is
/// invalid in Chrome too — browser-too; anything else is ours (frozen
/// table, docs/compat-round3.md "계산값 시점 분류").
pub fn keyword_fallback_origin(keyword: &str) -> Origin {
    let lower = keyword.to_ascii_lowercase();
    if ["-ms-", "-moz-", "-o-", "-khtml-"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
    {
        Origin::BrowserToo
    } else {
        Origin::Ours
    }
}

/// Who an invalid-at-computed-value-time declaration is on (step 5r):
/// browser-too when every `var()` its substitution couldn't find names a
/// custom property the page declares nowhere (`declared`: every `--*` in
/// its sheets and `style` attributes) — Chrome fails it the same way. A
/// declared name we couldn't reach (cascade gap, cycle) is ours.
pub fn iacvt_origin(
    missing: &std::collections::BTreeSet<String>,
    declared: &std::collections::BTreeSet<String>,
) -> Origin {
    if !missing.is_empty() && missing.iter().all(|name| !declared.contains(name)) {
        Origin::BrowserToo
    } else {
        Origin::Ours
    }
}

/// The selector part of a dropped rule's source (everything before `{`).
fn rule_prelude(source: &str) -> String {
    let prelude = source.split('{').next().unwrap_or(source);
    // Keep the end: the part a selector fails on is usually the last
    // compound (`…:before`), which a front excerpt would cut off.
    let flat = excerpt_unbounded(prelude);
    match flat.char_indices().rev().nth(EXCERPT_LIMIT) {
        Some((cut, _)) => format!("…{}", &flat[cut..]),
        None => flat,
    }
}

#[cfg(test)]
mod tests {
    use super::{DropReason, Origin, dropped_declaration, dropped_rule, parse_with_report};

    #[test]
    fn report_lists_dropped_rules_declarations_and_at_rules() {
        let (sheet, report) = parse_with_report(
            ".a { width: 1px !imp; color: red }
             .b:frobnicate { color: blue }
             @media (min-width: 1px) { .c { colour-ish: 1 2 3 } }
             @supports (display: grid) { .d { display: grid } }",
        );
        assert_eq!(
            sheet.rules.len(),
            3,
            "the .a, @media .c and @supports .d rules"
        );
        let rules: Vec<_> = report
            .dropped_rules
            .iter()
            .map(|r| (r.selector.as_str(), r.reason))
            .collect();
        assert_eq!(rules, [(".b:frobnicate", DropReason::UnsupportedSelector)]);
        let decls: Vec<_> = report
            .dropped_declarations
            .iter()
            .map(|d| (d.property.as_str(), d.text.as_str(), d.reason))
            .collect();
        assert_eq!(
            decls,
            [
                ("width", "width: 1px !imp", DropReason::MultiToken),
                (
                    "colour-ish",
                    "colour-ish: 1 2 3",
                    DropReason::UnknownProperty
                )
            ]
        );
        let at_rules: Vec<_> = report
            .at_rules
            .iter()
            .map(|a| (a.name.as_str(), a.prelude.as_str(), a.kept, a.skipped_bytes))
            .collect();
        assert_eq!(
            at_rules,
            [
                ("media", "(min-width: 1px)", true, 0),
                ("supports", "(display: grid)", true, 0)
            ]
        );
    }

    #[test]
    fn media_blocks_count_their_rules_and_know_their_parent() {
        let (_, report) = parse_with_report(
            "@media screen { .a{} @supports (x:y) { .s{} } @media (min-width: 1px) { .b{} .c{} } .d{} }
             @media print { .e{} }",
        );
        let seen: Vec<_> = report
            .at_rules
            .iter()
            .map(|a| (a.name.as_str(), a.rules, a.parent))
            .collect();
        assert_eq!(
            seen,
            [
                ("media", 4, None),
                // A false `@supports` body is parsed (its rule counted
                // here) and dropped (not in the enclosing block's 4).
                ("supports", 1, Some(0)),
                ("media", 2, Some(0)),
                ("media", 1, None)
            ]
        );
    }

    #[test]
    fn layer_and_supports_at_rules_are_recorded() {
        let long = format!("(display: grid){}", " and (gap: 1px)".repeat(20));
        let (_, report) = parse_with_report(&format!(
            "@layer reset, base; @layer base {{ .a{{}} }} @layer {{ .b{{}} }} @supports {long} {{ .c{{}} }}"
        ));
        let seen: Vec<_> = report
            .at_rules
            .iter()
            .map(|a| (a.name.as_str(), a.prelude.as_str(), a.has_block))
            .collect();
        assert_eq!(
            seen,
            [
                ("layer", "reset, base", false),
                ("layer", "base", true),
                ("layer", "", true),
                ("supports", long.as_str(), true),
            ]
        );
    }

    #[test]
    fn layer_blocks_are_kept_and_enclose_their_at_rules() {
        let (_, report) = parse_with_report(
            "@layer a, b; @layer a { .x{} @media screen { .y{} } @layer c { .z{} } }
             @layer a b { .bad{} } @layer;",
        );
        let seen: Vec<_> = report
            .at_rules
            .iter()
            .map(|a| {
                (
                    a.prelude.as_str(),
                    a.kept,
                    a.rules,
                    a.parent,
                    a.drop_reason(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("a, b", true, 0, None, None),
                ("a", true, 3, None, None),
                ("screen", true, 1, Some(1), None),
                ("c", true, 1, Some(1), None),
                ("a b", false, 0, None, Some(DropReason::SkippedAtRule)),
                ("", false, 0, None, Some(DropReason::SkippedAtRule)),
            ]
        );
    }

    #[test]
    fn media_prelude_is_kept_whole() {
        let long = format!("(min-width: 1px){}", ", print".repeat(40));
        let (_, report) = parse_with_report(&format!("@media {long} {{ .a{{}} }}"));
        assert_eq!(report.at_rules[0].prelude, long);
    }

    #[test]
    fn plain_parse_records_nothing() {
        let _ = super::super::parse(".b:frobnicate { color: blue }");
        let (_, report) = parse_with_report(".a { color: red }");
        assert!(report.dropped_rules.is_empty());
    }

    #[test]
    fn declaration_reasons_follow_the_frozen_order() {
        let reason = |source: &str| dropped_declaration(source).reason;
        assert_eq!(reason("&:hover { color: red }"), DropReason::NestedRule);
        assert_eq!(
            reason("-moz-appearance: none !important"),
            DropReason::UnknownProperty
        );
        assert_eq!(reason("*zoom: 1"), DropReason::UnknownProperty);
        assert_eq!(reason("-webkit-frobnicate: 1"), DropReason::UnknownProperty);
        assert_eq!(
            reason("filter: progid:DXImageTransform.Microsoft.gradient(enabled=false)"),
            DropReason::LegacyHack
        );
        assert_eq!(reason("width: 100px\\9"), DropReason::LegacyHack);
        // `!important` is parsed (step 1a): a drop that carries it is
        // classified by the value before it — `important` would mean the
        // flag itself broke an otherwise valid declaration (a bug).
        assert_eq!(
            reason("scroll-snap-type: x mandatory !important"),
            DropReason::MultiToken
        );
        assert_eq!(
            reason("width: calc(1px * 2px) ! important"),
            DropReason::InvalidValue
        );
        assert_eq!(
            reason("color: red !important foo"),
            DropReason::InvalidValue
        );
        assert_eq!(
            reason("scroll-snap-type: x mandatory"),
            DropReason::MultiToken
        );
        // `border` has a dedicated parser since step 1b: a value it rejects
        // is `invalid-value`, not `multi-token`.
        assert_eq!(
            reason("border: 1px solid red blue"),
            DropReason::InvalidValue
        );
        assert_eq!(reason("--shadow: 0 1px 2px red"), DropReason::MultiToken);
        assert_eq!(
            reason("-webkit-transition: opacity .2s"),
            DropReason::MultiToken
        );
        assert_eq!(
            reason("margin: 1px 2px 3px 4px 5px"),
            DropReason::InvalidValue
        );
        assert_eq!(reason("width: calc(100% - 2px)"), DropReason::InvalidValue);
        assert_eq!(dropped_declaration("Color: red;").property, "color");
        // Round 4 step 5a: the listed spec-invalid values (Chrome drops
        // them too) — nothing else that merely looks invalid.
        assert_eq!(reason("grid-column: span 0"), DropReason::SpecInvalid);
        assert_eq!(reason("grid-row: 0 / 3"), DropReason::SpecInvalid);
        assert_eq!(reason("grid-area: 1 / span 0"), DropReason::SpecInvalid);
        assert_eq!(
            reason("grid-column: span 0 !important"),
            DropReason::SpecInvalid
        );
        assert_eq!(reason("flex-grow: -1"), DropReason::InvalidValue);
    }

    #[test]
    fn origin_table_is_frozen() {
        use DropReason::*;
        let ours = [
            NestedRule,
            Important,
            MultiToken,
            InvalidValue,
            UnsupportedSelector,
            SkippedAtRule,
        ];
        let browser_too = [
            UnknownProperty,
            LegacyHack,
            ForeignSelector,
            ForeignAtRule,
            SpecInvalid,
        ];
        assert!(ours.iter().all(|r| r.origin() == Origin::Ours));
        assert!(browser_too.iter().all(|r| r.origin() == Origin::BrowserToo));
    }

    #[test]
    fn dropped_rule_names_the_pseudos_that_block_it() {
        let blockers = |source: &str| dropped_rule(source).blockers;
        assert_eq!(
            blockers(".a:frobnicate, .b::frob, .c:frobnicate {}"),
            [":frobnicate", "::frob"]
        );
        // A supported pseudo is never blamed, nor a supported function
        // whose argument is what fails.
        assert_eq!(blockers(".a:hover:not(:frob) {}"), [":frob"]);
        // ... also when the inner blocker was already seen.
        assert_eq!(blockers(".a:frob, .b:not(:frob) {}"), [":frob"]);
        // An unsupported function is blamed before what's inside it.
        assert_eq!(
            blockers(":has(> img) p, .c:has(.d:frob) {}"),
            [":has()", ":frob"]
        );
        assert_eq!(
            blockers("a::-moz-selection, a::-moz-focus-inner {}"),
            ["::-moz-*"]
        );
        // No pseudo at all: a namespace prefix.
        assert!(blockers("svg|a {}").is_empty());
        assert!(!dropped_rule("svg|a {}").over_nesting_cap);
        assert!(dropped_rule(":is(:is(i b) b) b {}").over_nesting_cap);
    }

    #[test]
    fn foreign_selectors_and_at_rules_are_browser_too() {
        assert_eq!(
            dropped_rule("a::-moz-selection, a::selection { }").reason,
            DropReason::ForeignSelector
        );
        assert_eq!(
            dropped_rule("input:-ms-input-placeholder{}").reason,
            DropReason::ForeignSelector
        );
        assert_eq!(
            dropped_rule("::-webkit-scrollbar{}").reason,
            DropReason::UnsupportedSelector
        );
        // (`@charset` never reaches the at-rule parser: cssparser eats it.)
        // An invalid `@supports` prelude drops the rule (ours, as filed).
        let (_, report) = parse_with_report(
            "@charset \"utf-8\"; @-moz-document url-prefix() { a{} } @font-face { src: url(a) }
             @supports display: grid { a{} }",
        );
        let reasons: Vec<_> = report.at_rules.iter().map(|a| a.drop_reason()).collect();
        assert_eq!(
            reasons,
            [
                Some(DropReason::ForeignAtRule),
                Some(DropReason::SkippedAtRule),
                Some(DropReason::SkippedAtRule)
            ]
        );
    }

    #[test]
    fn value_features_name_step5_functions_and_units() {
        use super::value_features;
        // Functions anywhere in the value (nested too), each label once,
        // in first-seen order; vendor `calc` is `calc()`.
        assert_eq!(
            value_features("width", "min(100% - 2rem, calc(1200px + 1vw))"),
            ["min()", "calc()", "viewport-unit"]
        );
        assert_eq!(
            value_features(
                "margin",
                "-webkit-calc(1px + 2px) clamp(1px, 2vmax, 3px) max(1px,2px)"
            ),
            ["calc()", "clamp()", "viewport-unit", "max()"]
        );
        // `minmax()` is not `min()`/`max()` (2.1a reads it); `rem` and `em`
        // are units, not features; `ex` is.
        assert_eq!(
            value_features("grid-template-columns", "minmax(0, 1fr) 2rem"),
            [] as [&str; 0]
        );
        assert_eq!(value_features("width", "2ex"), ["ex"]);
        // Every viewport unit spelling.
        for unit in [
            "vw", "vh", "vmin", "vmax", "dvh", "svh", "lvh", "dvw", "svw", "lvw", "vi", "vb",
        ] {
            assert_eq!(
                value_features("height", &format!("100{unit}")),
                ["viewport-unit"],
                "{unit}"
            );
        }
        // Grid track functions and line names — `[` only counts in a
        // track-list property (it is an attribute selector elsewhere).
        assert_eq!(
            value_features(
                "grid-template-columns",
                "[full-start] repeat(auto-fill, minmax(10px, 1fr)) fit-content(20px) [full-end]"
            ),
            ["line-names", "repeat()", "fit-content()"]
        );
        assert_eq!(value_features("content", "\"[a]\""), [] as [&str; 0]);
        // Functions inside strings and `url()` don't count; other math
        // functions and `env()` are named but are not step 5.
        assert_eq!(
            value_features("background", "url(calc.png) \"calc(\""),
            [] as [&str; 0]
        );
        assert_eq!(
            value_features("width", "round(1.5px) env(safe-area-inset-left)"),
            ["math()", "env()"]
        );
    }

    #[test]
    fn computed_time_drops_chrome_makes_too_are_browser_too() {
        use super::{iacvt_origin, keyword_fallback_origin};
        // Step 5r: other engines' prefixed values Chrome rejects too.
        for keyword in [
            "-ms-flexbox",
            "-MS-inline-flexbox",
            "-moz-fit-content",
            "-o-box",
            "-khtml-box",
        ] {
            assert_eq!(
                keyword_fallback_origin(keyword),
                Origin::BrowserToo,
                "{keyword}"
            );
        }
        for keyword in ["-webkit-box", "100vw", "flexbox", "\"quoted\""] {
            assert_eq!(keyword_fallback_origin(keyword), Origin::Ours, "{keyword}");
        }
        // A `var()` naming nothing the page declares is IACVT in Chrome
        // too; one the page declares (out of our reach, or a cycle) is ours.
        let declared: std::collections::BTreeSet<String> = ["--a".to_string()].into();
        let missing = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
        assert_eq!(
            iacvt_origin(&missing(&["--nope"]), &declared),
            Origin::BrowserToo
        );
        assert_eq!(
            iacvt_origin(&missing(&["--nope", "--a"]), &declared),
            Origin::Ours
        );
        assert_eq!(iacvt_origin(&missing(&[]), &declared), Origin::Ours);
    }
}
