use super::*;

// =============================================================================
// cssparser glue: rule iteration via StyleSheetParser
// =============================================================================

pub(super) struct StylesheetHandler<'a> {
    /// The `@media` block being parsed (`None` at the top level).
    pub(super) media: Option<Rc<MediaBlock>>,
    /// The `@layer` being parsed, an index into the sheet's layers.
    pub(super) layer: Option<u32>,
    /// How many grouping blocks (`@media`, `@layer`) enclose this one —
    /// one cap, `MAX_MEDIA_NESTING`, for all of them.
    pub(super) depth: usize,
    /// Sheet-wide state, shared by nested handlers.
    pub(super) sheet: &'a mut SheetBuild,
}

/// What a sheet's parse collects besides rules.
#[derive(Default)]
pub(super) struct SheetBuild {
    pub(super) media: Vec<Rc<MediaBlock>>,
    pub(super) layers: layer::LayerRegistry,
    pub(super) font_faces: Vec<FontFaceRule>,
    /// How many selectors the blocks nested in the style rule being parsed
    /// have repeated ([`MAX_REPEATED_SELECTORS`]).
    repeated: usize,
}

/// Each `@media` in a style rule makes a rule with all its selectors, and one
/// more for the declarations after it. A rule that would make more than this
/// loses its further blocks: the work would be the square of the sheet.
const MAX_REPEATED_SELECTORS: usize = 10_000;

impl StylesheetHandler<'_> {
    /// A new `@media` block of the sheet, inside the one being parsed.
    fn media_block(&mut self, queries: MediaQueryList) -> Rc<MediaBlock> {
        let block = Rc::new(MediaBlock {
            queries,
            parent: self.media.clone(),
            index: self.sheet.media.len(),
        });
        self.sheet.media.push(Rc::clone(&block));
        block
    }

    /// Parse a grouping block's body with `media`/`layer` as the context
    /// of every rule in it.
    fn nested(
        &mut self,
        input: &mut CssParser<'_>,
        media: Option<Rc<MediaBlock>>,
        layer: Option<u32>,
        seen: Option<usize>,
    ) -> Vec<Rule> {
        report::enter_block(seen);
        let mut handler = StylesheetHandler {
            media,
            layer,
            depth: self.depth + 1,
            sheet: &mut *self.sheet,
        };
        let iter = StyleSheetParser::new(input, &mut handler);
        let mut rules = Vec::new();
        collect_rules(iter, &mut rules);
        report::leave_block(seen, rules.len());
        rules
    }
}

/// Consume a block that is not kept; with a report active, note its size
/// (and that it was skipped) on at-rule `seen` (the last one if `None`).
fn skip_block(input: &mut CssParser<'_>, seen: Option<usize>) {
    if !report::is_active() {
        return;
    }
    let start = input.position();
    while input.next().is_ok() {}
    let bytes = input.slice_from(start).len();
    report::skip_body(seen, bytes);
}

/// Keep every parsed rule; note the selector of each one dropped (an
/// at-rule that failed is already in the report under its name).
pub(super) fn collect_rules<'i, I>(iter: I, rules: &mut Vec<Rule>)
where
    I: Iterator<
        Item = Result<Vec<Rule>, (CssParseError<CssError>, &'i str, cssparser::SourceLocation)>,
    >,
{
    for item in iter {
        match item {
            Ok(batch) => rules.extend(batch),
            Err((_, source, _)) if !source.trim_start().starts_with('@') => {
                report::record(|r| r.dropped_rules.push(report::dropped_rule(source)))
            }
            Err(_) => {}
        }
    }
}

/// Bundle a parsed selector list with the source location where it
/// started, so `parse_block` can build a `Rule` with the original prelude.
pub(super) struct RulePrelude(Selector);

impl<'i> CssQualifiedRuleParser<'i> for StylesheetHandler<'_> {
    type Prelude = RulePrelude;
    // Vec<Rule> instead of a single `Rule` so the parse() iterator can fold
    // both qualified rules and at-rule expansions through the same channel.
    // Top-level `.foo {…}` always returns a single-element vec; `@media`
    // expands to N entries (Phase 6.F).
    type QualifiedRule = Vec<Rule>;
    type Error = CssError;

    fn parse_prelude<'t>(
        &mut self,
        input: &mut CssParser<'i>,
    ) -> Result<Self::Prelude, CssParseError<Self::Error>> {
        // Delegate the whole comma-separated selector grammar to the
        // selectors crate — it handles compound selectors, attribute
        // selectors, the descendant/child/sibling combinators,
        // pseudo-classes and pseudo-elements (via our `Parser` impl),
        // `:is()`/`:where()` (forgiving, compat round 3 step 4), `:not()`,
        // etc. `parse_has` / `parse_part` / `parse_slotted` stay off: we
        // don't model the matching machinery for them (`:has()` needs
        // relative-selector caching and invalidation).
        match SelectorsSelectorList::parse(&SelectorParserImpl, input, ParseRelative::No) {
            Ok(list) => capped(Selector(list))
                .map(RulePrelude)
                .map_err(CssParseError::custom),
            Err(err) => Err(CssParseError::custom(convert_selector_error(err))),
        }
    }

    fn parse_block<'t>(
        &mut self,
        prelude: Self::Prelude,
        _start: &ParserState,
        input: &mut CssParser<'i>,
    ) -> Result<Self::QualifiedRule, CssParseError<Self::Error>> {
        self.sheet.repeated = 0;
        Ok(self.style_rules(&prelude.0, input))
    }
}

/// What stands in a style rule's body.
enum BodyItem {
    Declarations(Vec<Declaration>),
    /// The rules that a nested `@media` makes.
    Rules(Vec<Rule>),
}

/// Parses the body of the style rule `selectors`: its declarations, and the
/// `@media` blocks nested in it (CSS Nesting 1 §3). A nested style rule
/// (`&:hover {…}`) is still dropped.
struct StyleBody<'a, 'b> {
    selectors: &'a Selector,
    handler: &'a mut StylesheetHandler<'b>,
}

impl StylesheetHandler<'_> {
    /// A rule for `selectors` with the declarations in `input`, and one for
    /// each run of them in or after a nested `@media`, in their order.
    fn style_rules(&mut self, selectors: &Selector, input: &mut CssParser<'_>) -> Vec<Rule> {
        let (media, layer) = (self.media.clone(), self.layer);
        let rule = |declarations| Rule {
            selectors: selectors.clone(),
            has_important: false,
            declarations,
            media: media.clone(),
            layer,
        };
        let mut rules = vec![rule(Vec::new())];
        // Whether the last rule is one of a nested block.
        let mut is_nested = false;
        let mut body = StyleBody {
            selectors,
            handler: self,
        };
        for item in cssparser::RuleBodyParser::new(input, &mut body) {
            match item {
                Ok(BodyItem::Declarations(declarations)) => {
                    if std::mem::take(&mut is_nested) {
                        rules.push(rule(Vec::new()));
                    }
                    if let Some(last) = rules.last_mut() {
                        last.has_important |= declarations.iter().any(|d| d.important);
                        last.declarations.extend(declarations);
                    }
                }
                Ok(BodyItem::Rules(nested)) => {
                    is_nested |= !nested.is_empty();
                    rules.extend(nested);
                }
                Err((_, source, _)) => declaration::note_dropped(source),
            }
        }
        rules
    }
}

impl<'i> cssparser::DeclarationParser<'i> for StyleBody<'_, '_> {
    type Declaration = BodyItem;
    type Error = CssError;

    fn parse_value<'t>(
        &mut self,
        name: cssparser::CowRcStr<'i>,
        input: &mut CssParser<'i>,
        start: &ParserState,
    ) -> Result<Self::Declaration, CssParseError<Self::Error>> {
        cssparser::DeclarationParser::parse_value(&mut declaration::DeclHandler, name, input, start)
            .map(BodyItem::Declarations)
    }
}

impl<'i> CssAtRuleParser<'i> for StyleBody<'_, '_> {
    type Prelude = (MediaQueryList, Option<usize>);
    type AtRule = BodyItem;
    type Error = CssError;

    fn parse_prelude<'t>(
        &mut self,
        name: cssparser::CowRcStr<'i>,
        input: &mut CssParser<'i>,
    ) -> Result<Self::Prelude, CssParseError<Self::Error>> {
        if !name.eq_ignore_ascii_case("media") {
            return Err(input.new_error_for_next_token());
        }
        let start = input.position();
        let queries = MediaQueryList::parse_from(input);
        let seen = report::record_at_rule(&name, input.slice_from(start), true);
        Ok((queries, seen))
    }

    fn parse_block<'t>(
        &mut self,
        (queries, seen): Self::Prelude,
        _start: &ParserState,
        input: &mut CssParser<'i>,
    ) -> Result<Self::AtRule, CssParseError<Self::Error>> {
        // (The same bound as for `@media` around rules.)
        let repeated = self.handler.sheet.repeated + self.selectors.0.slice().len();
        if self.handler.depth >= MAX_MEDIA_NESTING || repeated > MAX_REPEATED_SELECTORS {
            return Ok(BodyItem::Rules(Vec::new()));
        }
        self.handler.sheet.repeated = repeated;
        let media = self.handler.media_block(queries);
        report::enter_block(seen);
        let mut inside = StylesheetHandler {
            media: Some(media),
            layer: self.handler.layer,
            depth: self.handler.depth + 1,
            sheet: &mut *self.handler.sheet,
        };
        let mut rules = inside.style_rules(self.selectors, input);
        rules.retain(|rule| !rule.declarations.is_empty());
        report::leave_block(seen, rules.len());
        Ok(BodyItem::Rules(rules))
    }
}

impl<'i> CssQualifiedRuleParser<'i> for StyleBody<'_, '_> {
    type Prelude = ();
    type QualifiedRule = BodyItem;
    type Error = CssError;
}

impl<'i> cssparser::RuleBodyItemParser<'i, BodyItem, CssError> for StyleBody<'_, '_> {
    fn parse_declarations(&self) -> bool {
        true
    }

    // A nested style rule is an error (`parse_prelude` is the default one),
    // which ends at the rule's block and not at the next `;`.
    fn parse_qualified(&self) -> bool {
        true
    }
}

/// Discriminator the at-rule parser hands from `parse_prelude` to
/// `parse_block`. We model only `@media` today; everything else trips the
/// `Reject` arm so `parse_block` can return an empty Vec without invoking
/// any parsing.
pub(super) enum AtRulePrelude {
    /// The parsed query list, and the block's index in the parse report
    /// (when one is active).
    Media(MediaQueryList, Option<usize>),
    /// `@layer`: the names (none = anonymous block), and the report index.
    Layer(Vec<layer::LayerName>, Option<usize>),
    /// `@supports`: whether the condition holds, and the report index.
    Supports(bool, Option<usize>),
    FontFace,
    Reject,
}

impl<'i> CssAtRuleParser<'i> for StylesheetHandler<'_> {
    type Prelude = AtRulePrelude;
    // Vec<Rule>: `@media` unfolds into N qualified rules (Phase 6.F),
    // every other at-rule yields an empty vec.
    type AtRule = Vec<Rule>;
    type Error = CssError;

    fn parse_prelude<'t>(
        &mut self,
        name: cssparser::CowRcStr<'i>,
        input: &mut CssParser<'i>,
    ) -> Result<Self::Prelude, CssParseError<Self::Error>> {
        // `@media`: parse the query list (evaluated per style pass, see
        // `media::evaluate_blocks`) and let `parse_block` recurse into the
        // body. Every other at-rule's prelude is consumed and dropped.
        let start = input.position();
        if name.eq_ignore_ascii_case("media") {
            let queries = MediaQueryList::parse_from(input);
            let seen = report::record_at_rule(&name, input.slice_from(start), true);
            return Ok(AtRulePrelude::Media(queries, seen));
        }
        if name.eq_ignore_ascii_case("layer") {
            let names = layer::parse_prelude(input);
            while input.next().is_ok() {}
            let seen = report::record_at_rule(&name, input.slice_from(start), names.is_ok());
            return Ok(match names {
                Ok(names) => AtRulePrelude::Layer(names, seen),
                Err(()) => AtRulePrelude::Reject,
            });
        }
        if name.eq_ignore_ascii_case("supports") {
            let condition = supports::SupportsCondition::parse_from(input);
            while input.next().is_ok() {}
            let seen = report::record_at_rule(&name, input.slice_from(start), condition.is_some());
            return Ok(match condition {
                Some(condition) => AtRulePrelude::Supports(supports::evaluate(&condition), seen),
                None => AtRulePrelude::Reject,
            });
        }
        if name.eq_ignore_ascii_case("font-face") && input.is_exhausted() {
            report::record_at_rule(&name, "", true);
            return Ok(AtRulePrelude::FontFace);
        }
        while input.next().is_ok() {}
        report::record_at_rule(&name, input.slice_from(start), false);
        // Other at-rules (@charset, @keyframes, @page, …) keep the
        // pre-6.F behaviour: skip the prelude + body. parse_block returns
        // an empty Vec and the iter::flatten in `parse()` quietly drops it.
        Ok(AtRulePrelude::Reject)
    }

    fn parse_block<'t>(
        &mut self,
        prelude: Self::Prelude,
        _start: &ParserState,
        input: &mut CssParser<'i>,
    ) -> Result<Self::AtRule, CssParseError<Self::Error>> {
        match prelude {
            AtRulePrelude::Media(queries, seen) => {
                // Recursion is bounded: past the cap the block's rules are
                // dropped (cssparser skips the rest of the body).
                if self.depth >= MAX_MEDIA_NESTING {
                    return Ok(Vec::new());
                }
                // Recurse into the @media body with a handler that tags
                // every rule with this block; a nested `@media` chains onto
                // it through `parent` (nested conditions AND together).
                let block = self.media_block(queries);
                Ok(self.nested(input, Some(block), self.layer, seen))
            }
            AtRulePrelude::Layer(names, seen) => {
                // Same cap as `@media` (one depth for all grouping blocks).
                if self.depth >= MAX_MEDIA_NESTING {
                    return Ok(Vec::new());
                }
                // A block takes one name or none (anonymous); a list is
                // only valid as a statement.
                let layer = match names.as_slice() {
                    [] => self.sheet.layers.anonymous(self.layer),
                    [name] => self.sheet.layers.named(self.layer, name),
                    _ => None,
                };
                let Some(layer) = layer else {
                    skip_block(input, seen);
                    return Ok(Vec::new());
                };
                Ok(self.nested(input, self.media.clone(), Some(layer), seen))
            }
            AtRulePrelude::Supports(applies, seen) => {
                // Same cap as `@media` (one depth for all grouping blocks).
                if self.depth >= MAX_MEDIA_NESTING {
                    return Ok(Vec::new());
                }
                // A false block is still parsed — its layers take their
                // place (2.2's approximation) and the report counts its
                // rules — then dropped.
                let fonts = self.sheet.font_faces.len();
                let rules = self.nested(input, self.media.clone(), self.layer, seen);
                if !applies {
                    self.sheet.font_faces.truncate(fonts);
                }
                Ok(if applies { rules } else { Vec::new() })
            }
            AtRulePrelude::FontFace => {
                if let Some(rule) = font_face::parse_font_face(input) {
                    self.sheet.font_faces.push(FontFaceRule {
                        media: self.media.clone(),
                        ..rule
                    });
                }
                while input.next().is_ok() {}
                Ok(Vec::new())
            }
            AtRulePrelude::Reject => {
                skip_block(input, None);
                Ok(Vec::new())
            }
        }
    }

    fn rule_without_block(
        &mut self,
        prelude: Self::Prelude,
        _start: &ParserState,
    ) -> Result<Self::AtRule, ()> {
        report::mark_block_less();
        // `@layer a, b;` fixes the order of layers not seen yet (under the
        // enclosing layer); `@layer;` is invalid.
        if let AtRulePrelude::Layer(names, seen) = prelude {
            if names.is_empty() {
                report::skip_body(seen, 0);
            }
            for name in &names {
                self.sheet.layers.named(self.layer, name);
            }
        }
        // Other block-less forms (`@charset "utf-8";`) — drop quietly.
        Ok(Vec::new())
    }
}
