// CSS support is now driven by Servo's `selectors` crate for selector
// parsing + matching, and by `cssparser` for the rest of the rule body.
// The selector AST is no longer ours — `Selector` is a thin newtype around
// `selectors::SelectorList<MiniBrowserSelectorImpl>` so callers can hold
// owned, parsed selector lists without dragging the generic parameter
// through every file.
pub mod calc;
mod color;
mod content;
mod error;
mod gradient;
mod grid;
pub mod layer;
mod layout_values;
mod logical;
pub mod media;
mod parse;
mod position;
pub mod properties;
mod report;
pub mod rule_index;
mod selector;
mod shadow;
mod shorthand;
pub mod supports;
mod transform;

use content::parse_content;
pub use content::{ContentItem, ContentValue};
use grid::{
    parse_grid_area, parse_grid_placement, parse_grid_template_areas,
    parse_grid_template_shorthand, parse_grid_track_list,
};
use layout_values::{
    parse_aspect_ratio, parse_flex_flow_shorthand, parse_gap_shorthand, parse_overflow_shorthand,
};
use parse::{is_parse_only, parse_clip, parse_font_family, parse_raw, parse_value};
pub use report::{
    AtRuleSeen, DropReason, DroppedDeclaration, DroppedRule, MediaVerdict, Origin, ParseReport,
    STEP5_FEATURES, iacvt_origin, keyword_fallback_origin, media_verdict, parse_with_report,
    supports_verdict, value_features,
};
use selector::SelectorParserImpl;
pub use selector::{
    CssString, MAX_COMBINATOR_NESTING, MiniBrowserSelectorImpl, NonTSPseudoClass, PseudoElement,
    Selector,
};
use shadow::{parse_box_shadow_value, parse_text_shadow_value};
use shorthand::{
    parse_background_image_list, parse_background_position, parse_background_shorthand,
    parse_background_size, parse_border_radius_shorthand, parse_border_shorthand,
    parse_border_side_width, parse_border_sides, parse_box_edge_shorthand, parse_flex_shorthand,
    parse_inset_shorthand, parse_outline_shorthand,
};
use transform::parse_transform_value;

use std::rc::Rc;

use media::{MAX_MEDIA_NESTING, MediaBlock, MediaQueryList};

use cssparser::{
    AtRuleParser as CssAtRuleParser, CowRcStr, ParseError as CssParseError, Parser as CssParser,
    ParserState, QualifiedRuleParser as CssQualifiedRuleParser, StyleSheetParser,
};
use selectors::parser::{ParseRelative, SelectorList as SelectorsSelectorList};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stylesheet {
    pub rules: Vec<Rule>,
    /// Every `@media` block, in source order (an enclosing block before
    /// the ones nested in it); `MediaBlock::index` is the position here.
    pub media: Vec<Rc<MediaBlock>>,
    /// The sheet's `@layer` tree, one entry per name segment in first-
    /// appearance order (a parent before its children);
    /// [`Rule::layer`] indexes it. Ranked per style pass across all sheets
    /// by [`layer::document_layer_ranks`].
    pub layers: Vec<layer::Layer>,
    /// Which rules' selectors each node needs to try (follow-up F4), built
    /// by [`parse`] from `rules` — rebuild it ([`Stylesheet::reindex`]) if
    /// you change `rules` afterwards.
    pub index: rule_index::RuleIndex,
}

impl Stylesheet {
    /// Rebuild [`Stylesheet::index`] from the current rules.
    pub fn reindex(&mut self) {
        self.index = rule_index::RuleIndex::build(&self.rules);
    }

    /// This sheet with every selector in the index's universal list: the
    /// cascade then tries all of them on every node, as before the index.
    /// For checking that the index changes nothing (tests, fuzzer).
    pub fn with_flat_index(mut self) -> Self {
        self.index = rule_index::RuleIndex::flat(&self.rules);
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// Comma-separated selector list (e.g. `h1, .title`). Wrapped in a
    /// newtype so the `selectors`-crate generic doesn't leak into our
    /// public surface and so we can derive `PartialEq` for snapshot tests.
    pub selectors: Selector,
    pub declarations: Vec<Declaration>,
    /// The innermost `@media` block the rule sits in, shared by every rule
    /// of that block (`None` = applies everywhere). The cascade skips the
    /// rule when the block's chain doesn't match.
    pub media: Option<Rc<MediaBlock>>,
    /// The innermost `@layer` the rule sits in, as an index into
    /// [`Stylesheet::layers`] (`None` = unlayered).
    pub layer: Option<u32>,
    /// Some declaration is `!important` — the cascade's second (important)
    /// pass skips rules without one.
    pub has_important: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Declaration {
    pub name: String,
    pub value: Value,
    /// `!important` (compat round 3 step 1a). A shorthand's longhands all
    /// carry the shorthand's flag.
    pub important: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Keyword(String),
    Length(f32, Unit),
    Color(Color),
    // Unitless number — used for properties like `z-index`, `line-height`,
    // `opacity` where the value is a bare number rather than a length.
    Number(f32),
    // Functional `linear-gradient(...)` / `radial-gradient(...)` value, used
    // as a `background-image`. The shared `Gradient` carries the stops and
    // a `kind` enum that distinguishes the variant.
    Gradient(Gradient),
    // `box-shadow` value. MVP supports a single outset shadow with optional
    // blur, spread, and color — no inset, no comma-separated shadow lists.
    BoxShadow(BoxShadow),
    // `text-shadow` value. Same shape as box-shadow minus the spread.
    // The blur radius is parsed but not applied to glyph rendering yet;
    // sharpness vs softness on glyphs needs a real blur kernel.
    TextShadow(TextShadow),
    // `transform` value: an ordered list of transform functions applied
    // right-to-left to the box. The list grows by appending more variants
    // to `TransformOp` (translate first; scale/rotate land in later commits).
    TransformList(Vec<TransformOp>),
    // CSS Grid `grid-template-columns` / `grid-template-rows` value: an
    // ordered list of track sizes. `fr` is scoped to the track-list context
    // (it has no meaning as a stand-alone length), so it lives on `TrackSize`
    // instead of growing the global `Unit` enum.
    // Shared (`Arc`): a page can write 1000 tracks with names on `*`, and
    // every styled node clones its values (step 5b).
    TrackList(std::sync::Arc<TrackList>),
    // CSS Grid `grid-column` / `grid-row` placement. Encodes a (start, end)
    // pair of grid lines or spans; the layout pass turns this into a
    // (cell_start, cell_end) cell range that may be auto-resolved against the
    // running grid cursor.
    GridPlacement(GridPlacement),
    // CSS Grid `grid-template-areas` value: a row-major map of cells to
    // optional area names. `None` represents the `.` token (empty cell).
    // Layout looks up an item's `grid-area` keyword in this map and uses
    // the bounding rectangle of matching cells as the item's placement.
    TemplateAreas(Vec<Vec<Option<String>>>),
    // `url("…")` reference, used as a `background-image` value. The string
    // is the raw CSS URL — the resolver in `resource::load_images` joins it
    // against the document's base URL when fetching, and the painter does
    // the same when looking the loaded pixels back up at paint time.
    ImageUrl(String),
    // `font-family` list, in order, names unquoted (step 1b). Only the
    // monospace check reads it today; real font selection is out of scope.
    FontFamilies(Vec<String>),
    // `background-size` (step 1b) — painted by `background_image_command`.
    BackgroundSize(BackgroundSize),
    // `clip: rect(…)` / `clip-path: inset(…)` (step 1b) — kept for the
    // overflow-clipping step (compat round 3 step 3); nothing reads it yet.
    ClipBox(ClipBox),
    // A value kept as source text until the cascade (step 1c): every
    // custom property (`--*`, the spec's token sequence), and any value
    // containing `var(` — substituted, then re-parsed after the cascade
    // (`style::variables`). A shorthand's value is stored on each of its
    // longhands with `shorthand` set, so the cascade orders longhands as
    // usual and the re-parse runs the shorthand parser. Never reaches the
    // styled tree.
    Unparsed {
        shorthand: Option<String>,
        raw: String,
    },
    // `calc()` / `min()` / `max()` / `clamp()` that still needs a basis or
    // a unit resolved (step 5a, `css::calc`). After the style pass only
    // `px` + `%` remain — and only when there is a percentage (otherwise
    // it is a plain `Length`).
    Calc(Box<calc::Calc>),
    // `content` (compat round 4 step 5c-1): read by the style pass for
    // `::before`/`::after` text (accessible names); never painted.
    Content(Box<ContentValue>),
}

/// `background-size`: a keyword, or a width and height (`auto` keeps the
/// image's ratio; both `auto` = natural size).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BackgroundSize {
    Cover,
    Contain,
    Size(SizeAxis, SizeAxis),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SizeAxis {
    Auto,
    Length(f32, Unit),
}

/// `clip: rect(top, right, bottom, left)` (edges from the box's top-left)
/// or `clip-path: inset(top right bottom left)` (insets from each side).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipBox {
    pub function: ClipFunction,
    /// top, right, bottom, left.
    pub edges: [ClipEdge; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipFunction {
    Rect,
    Inset,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClipEdge {
    Auto,
    Length(f32, Unit),
}

#[derive(Debug, Clone, PartialEq)]
pub struct GridPlacement {
    pub start: GridLine,
    pub end: GridLine,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GridLine {
    /// Auto: the layout pass either picks the next available line via
    /// auto-flow (when used as `start`) or treats the placement as span-1
    /// (when used as `end`).
    Auto,
    /// Explicit grid line, 1-based per CSS spec; negative counts from the
    /// end of the explicit grid (`-1` = its last line, step 5a). Never 0
    /// (invalid — the parser drops it). Layout maps it to a 0-based cell.
    Index(i32),
    /// `span <n>` form. Used for `start` ("auto-place but with span n") or
    /// `end` ("starts wherever, ends n cells later").
    Span(u32),
    /// `<custom-ident>` or `<integer> <custom-ident>` (step 5a): the nth
    /// line with this name (1-based, negative from the end) — also the
    /// `<name>-start`/`<name>-end` lines a template area implies.
    Named(String, i32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackSize {
    /// A fixed track sized via `<length>`. After style resolution this is
    /// always `Unit::Px` (em/rem already converted), but percent stays as-is
    /// to be resolved against the container at layout time.
    Length(f32, Unit),
    /// A flexible track sized via `<n>fr`. `1fr` carries weight 1.0, `2fr`
    /// carries 2.0, etc. Distribution against free space mirrors flex-grow.
    Fraction(f32),
    /// `auto` track — sizes to fit its widest item (the column's max-content
    /// natural width). Resolution requires a pre-pass to lay each item out
    /// without a track constraint and read its natural outer width.
    Auto,
    /// `min-content` / `max-content` tracks. The legacy grid measures one
    /// natural width per item, so both size to it there; taffy tells them
    /// apart.
    MinContent,
    MaxContent,
    /// `minmax(min, max)`. `min` is never `Fraction` (the parser rejects a
    /// flexible minimum, as browsers do).
    MinMax(TrackBreadth, TrackBreadth),
    /// `fit-content(<length-percentage>)` (step 5b): sizes to the content
    /// but no wider than the limit. The limit is a `Length` or a `Calc`.
    FitContent(TrackBreadth),
    /// A `calc()` that keeps a `%` (step 5b): `TrackList::calcs[i]`.
    Calc(u16),
}

/// A `grid-template-columns` / `-rows` value (step 5b). `repeat(<n>, …)`
/// is already expanded (at most [`TrackList::MAX_TRACKS`]); a
/// `repeat(auto-fill | auto-fit, …)` waits for layout, which knows how
/// many fit.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrackList {
    pub tracks: Vec<TrackSize>,
    /// Line names: `names[i]` are the names of the line before
    /// `tracks[i]` (`names[tracks.len()]` after the last). Empty when the
    /// list names no line. Names inside an auto repeat are not kept.
    pub names: Vec<Vec<String>>,
    pub auto_repeat: Option<AutoRepeat>,
    /// The `calc()` breadths `TrackSize::Calc` / `TrackBreadth::Calc` index.
    pub calcs: Vec<calc::Calc>,
}

/// `repeat(auto-fill | auto-fit, <tracks>)`, inserted before
/// `TrackList::tracks[at]`. Every track has a definite minimum or maximum.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoRepeat {
    /// `auto-fit`: repetitions that end up empty collapse.
    pub fit: bool,
    pub at: usize,
    pub tracks: Vec<TrackSize>,
}

impl TrackList {
    /// Grid lines past this are clamped (Blink's implicit-grid cap, the
    /// layout's `MAX_GRID_LINES`); `repeat(99999999, …)` stops here.
    pub const MAX_TRACKS: usize = 1000;

    /// Tracks only — no names, no repeat, no calc.
    pub fn plain(tracks: Vec<TrackSize>) -> TrackList {
        TrackList {
            tracks,
            ..TrackList::default()
        }
    }
}

/// One side of `minmax()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackBreadth {
    Length(f32, Unit),
    Fraction(f32),
    Auto,
    MinContent,
    MaxContent,
    /// `TrackList::calcs[i]` (step 5b).
    Calc(u16),
}

/// Single function in a `transform: ...` list. Stored in source order so the
/// renderer can compose them right-to-left when building the affine matrix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TransformOp {
    /// `translate(x[, y])` / `translateX(x)` / `translateY(y)`. Both axes
    /// are absolute pixel offsets — percent / em are deferred until the
    /// renderer carries the box's own size into the transform pass.
    Translate { x: f32, y: f32 },
    /// `scale(x[, y])` / `scaleX(x)` / `scaleY(y)`. Negative factors are
    /// allowed in spec land (mirroring); for the rasterizer's axis-aligned
    /// fast path here, scale-only matrices stay axis-aligned and the rect
    /// dimensions are multiplied through directly.
    Scale { x: f32, y: f32 },
    /// `rotate(<angle>)` in radians (the parser converts deg/rad/turn/grad
    /// into this canonical unit so the renderer never has to look at a
    /// CSS unit again). Rotation breaks axis-aligned rasterizing and
    /// triggers the slow inverse-pixel-sample path.
    Rotate(f32),
    /// The percentage part of a translate (follow-up F2), in percent of the
    /// box's own border box — paint resolves it (`translate(-50%, -50%)`).
    TranslatePercent { x: f32, y: f32 },
    /// `matrix(a, b, c, d, e, f)` — the affine itself (e, f in px).
    Matrix([f32; 6]),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur_radius: f32,
    pub spread_radius: f32,
    pub color: Color,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur_radius: f32,
    pub color: Color,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub kind: GradientKind,
    pub stops: Vec<ColorStop>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GradientKind {
    Linear(GradientDirection),
    /// Radial: an ellipse with the box's aspect, its radii reaching the
    /// farther side on each axis from the centre. `at` is the centre
    /// (step 5c-3; the shape and size keywords parse but don't change the
    /// approximation).
    Radial {
        at: GradientCenter,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GradientDirection {
    ToTop,
    ToBottom,
    ToLeft,
    ToRight,
    /// An angle in degrees, CSS convention: 0 = up, clockwise (5c-3).
    Angle(f32),
    /// `to <vertical> <horizontal>` (5c-3): `right`, `bottom` say which.
    Corner {
        right: bool,
        bottom: bool,
    },
}

/// A radial gradient's centre: per axis a fraction of the box plus px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GradientCenter {
    pub x: (f32, f32),
    pub y: (f32, f32),
}

impl GradientCenter {
    pub const CENTER: GradientCenter = GradientCenter {
        x: (0.5, 0.0),
        y: (0.5, 0.0),
    };
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorStop {
    pub color: Color,
    /// Where along the gradient line. `None` means "let the renderer place
    /// it automatically by distributing evenly between defined neighbours."
    pub position: Option<StopPosition>,
}

/// A colour stop's position (5c-3): a fraction of the gradient line (from
/// a percentage) or px (a length — the painter divides by the line).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StopPosition {
    Fraction(f32),
    Px(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Px,
    // Em and Rem are font-relative; resolution happens at style time once font-size
    // for the current node and the document root is known.
    Em,
    Rem,
    // `ch` is the advance width of the glyph "0" in the element's font; resolved at
    // style time alongside em/rem. We approximate it as `0.5 * font-size`, which is
    // close enough for the typical proportional fonts pages use to set reading
    // widths (`max-width: 65ch` ≈ 8 words / line at 16px). A real implementation
    // would query cosmic-text for the "0" glyph advance.
    Ch,
    // Absolute typographic unit: 1pt = 1/72in, with CSS pinning 1in = 96px → 1pt = 4/3 px.
    // Resolved to Px during the cascade alongside em/rem so downstream layout only
    // sees Px / Percent. Common on legacy pages that set `font-size: 10pt` on body.
    Pt,
    // Percent is containing-block-relative; resolution happens at layout time once
    // the parent's content box is known.
    Percent,
    // Viewport units (step 5a): 1% of the page viewport's width / height /
    // smaller / larger side, resolved to Px by the style pass like em.
    // `dvh`/`svh`/`lvh`, `vi`/`vb` … parse to these (a desktop viewport
    // has no dynamic toolbar).
    Vw,
    Vh,
    Vmin,
    Vmax,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };

    pub const BLACK: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub position: usize,
    pub message: String,
}

impl ParseError {
    fn new(position: usize, message: impl Into<String>) -> Self {
        Self {
            position,
            message: message.into(),
        }
    }
}

pub fn parse(source: &str) -> Result<Stylesheet, ParseError> {
    let mut parser = CssParser::new(source);
    let mut build = SheetBuild::default();
    let mut rules = Vec::new();
    {
        let mut handler = StylesheetHandler {
            media: None,
            layer: None,
            depth: 0,
            sheet: &mut build,
        };
        let iter = StyleSheetParser::new(&mut parser, &mut handler);
        // Tolerant recovery: `StyleSheetParser` itself walks past a broken rule's
        // block before yielding the next item, so we just keep the successes and
        // discard the errors — same semantic as the previous `skip_to_end_of_block`.
        // Each yielded item is a Vec<Rule>: top-level qualified rules contribute
        // a single entry, `@media` blocks contribute N (Phase 6.F).
        collect_rules(iter, &mut rules);
    }
    let index = rule_index::RuleIndex::build(&rules);
    Ok(Stylesheet {
        rules,
        media: build.media,
        layers: build.layers.layers,
        index,
    })
}

/// Parse the contents of a `style="..."` attribute as a flat declaration
/// list (no surrounding braces). The returned declarations carry the same
/// shape as a stylesheet rule's body — including longhand expansion for
/// shorthand properties — so the cascade applies them through the same
/// `apply_declarations` path. Errors on individual declarations are
/// tolerated; the offending entry is dropped and the rest continue,
/// matching the stylesheet parser's recovery behaviour.
pub fn parse_inline_style(source: &str) -> Vec<Declaration> {
    let mut parser = CssParser::new(source);
    parse_declaration_block(&mut parser).unwrap_or_default()
}

/// Parse a single complex selector (e.g. `div.card > a`). Used by JS-facing
/// `document.querySelector` to reuse the same selector grammar as the
/// stylesheet parser without going through a full stylesheet rule.
/// Trailing input after the selector is rejected so callers can't smuggle
/// declarations through the same entry point.
pub fn parse_selector(input: &str) -> Result<Selector, ParseError> {
    let mut parser = CssParser::new(input);
    let parsed = parser
        .parse_entirely(|input| {
            SelectorsSelectorList::parse(&SelectorParserImpl, input, ParseRelative::No)
        })
        .map_err(convert_selector_error)?;
    capped(Selector(parsed))
}

/// Whether `input` parses as a selector list but is past
/// [`selector::MAX_COMBINATOR_NESTING`] (for the drop report).
fn selector_over_nesting_cap(input: &str) -> bool {
    CssParser::new(input.trim())
        .parse_entirely(|input| {
            SelectorsSelectorList::parse(&SelectorParserImpl, input, ParseRelative::No)
        })
        .is_ok_and(|list| !Selector(list).within_nesting_cap())
}

/// The selector, or an error past [`selector::MAX_COMBINATOR_NESTING`].
fn capped(selector: Selector) -> Result<Selector, ParseError> {
    if selector.within_nesting_cap() {
        Ok(selector)
    } else {
        Err(ParseError::new(0, "selector nests combinators too deeply"))
    }
}

/// Convert a `selectors`-crate parse error into our `ParseError` shape.
/// We lose the structured `SelectorParseErrorKind` variant data because
/// it carries `Token<'_>` borrows, but the message string is enough for
/// the JS bridge's `SyntaxError` payload and the legacy stylesheet
/// recovery path drops parse failures wholesale anyway.
fn convert_selector_error(
    err: CssParseError<selectors::parser::SelectorParseErrorKind>,
) -> ParseError {
    let position = 0; // cssparser 0.38 errors no longer carry a location
    let message = format!("{:?}", err.kind);
    ParseError::new(position, message)
}

// =============================================================================
// cssparser glue: rule iteration via StyleSheetParser
// =============================================================================

struct StylesheetHandler<'a> {
    /// The `@media` block being parsed (`None` at the top level).
    media: Option<Rc<MediaBlock>>,
    /// The `@layer` being parsed, an index into the sheet's layers.
    layer: Option<u32>,
    /// How many grouping blocks (`@media`, `@layer`) enclose this one —
    /// one cap, `MAX_MEDIA_NESTING`, for all of them.
    depth: usize,
    /// Sheet-wide state, shared by nested handlers.
    sheet: &'a mut SheetBuild,
}

/// What a sheet's parse collects besides rules.
#[derive(Default)]
struct SheetBuild {
    media: Vec<Rc<MediaBlock>>,
    layers: layer::LayerRegistry,
}

impl StylesheetHandler<'_> {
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
fn collect_rules<'i, I>(iter: I, rules: &mut Vec<Rule>)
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
struct RulePrelude(Selector);

/// `cssparser` requires a custom error type; the toy parser converts everything
/// back into the legacy `ParseError` shape on the way out.
type CssError = ParseError;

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
        let declarations = parse_declaration_block(input).map_err(CssParseError::custom)?;
        Ok(vec![Rule {
            selectors: prelude.0,
            has_important: declarations.iter().any(|d| d.important),
            declarations,
            media: self.media.clone(),
            layer: self.layer,
        }])
    }
}

/// Discriminator the at-rule parser hands from `parse_prelude` to
/// `parse_block`. We model only `@media` today; everything else trips the
/// `Reject` arm so `parse_block` can return an empty Vec without invoking
/// any parsing.
enum AtRulePrelude {
    /// The parsed query list, and the block's index in the parse report
    /// (when one is active).
    Media(MediaQueryList, Option<usize>),
    /// `@layer`: the names (none = anonymous block), and the report index.
    Layer(Vec<layer::LayerName>, Option<usize>),
    /// `@supports`: whether the condition holds, and the report index.
    Supports(bool, Option<usize>),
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
        while input.next().is_ok() {}
        report::record_at_rule(&name, input.slice_from(start), false);
        // Other at-rules (@charset, @keyframes, @font-face, …) keep the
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
                let block = Rc::new(MediaBlock {
                    queries,
                    parent: self.media.clone(),
                    index: self.sheet.media.len(),
                });
                self.sheet.media.push(Rc::clone(&block));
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
                let rules = self.nested(input, self.media.clone(), self.layer, seen);
                Ok(if applies { rules } else { Vec::new() })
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

// =============================================================================
// Declaration block parsing
// =============================================================================

/// Iterate the `{ ... }` body and collect declarations. Errors on individual
/// declarations are tolerated: the offending entry is dropped and the next one
/// continues. `RuleBodyParser` already scans past the next semicolon on error
/// so the tolerant behaviour matches the original parser.
fn parse_declaration_block<'i>(input: &mut CssParser<'i>) -> Result<Vec<Declaration>, ParseError> {
    let mut declarations = Vec::new();
    let mut handler = DeclHandler;
    let iter = cssparser::RuleBodyParser::new(input, &mut handler);
    for item in iter {
        match item {
            Ok(decls) => declarations.extend(decls),
            // Classify outside `record`: it may re-parse the declaration.
            Err((_, source, _)) if report::is_active() => {
                let dropped = report::dropped_declaration(source);
                report::record(|r| r.dropped_declarations.push(dropped));
            }
            Err(_) => {}
        }
    }
    Ok(declarations)
}

struct DeclHandler;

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
        "background-size" => return single(parse_background_size(input)?),
        "clip" | "clip-path" => return single(parse_clip(name, input)?),
        // Step 5a layout values (`grid-gap` arrives as `gap` — alias).
        "gap" => return parse_gap_shorthand(input),
        "overflow" => return parse_overflow_shorthand(input),
        "flex-flow" => return parse_flex_flow_shorthand(input),
        "aspect-ratio" => return single(parse_aspect_ratio(input)?),
        "content" => return single(parse_content(input)?),
        "outline" => return parse_outline_shorthand(input),
        "background-image" => return single(parse_background_image_list(input)?),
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
    if name == "grid-template-columns" || name == "grid-template-rows" {
        let value = parse_grid_track_list(input)?;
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

    let mut value = unitless_zero_as_length(name, parse_value(input)?);
    // A system colour keyword in a colour-valued property (step 5b).
    if matches!(
        properties::lookup(name),
        Some(properties::ValueKind::Color(_))
    ) {
        value = parse::system_color_value(value);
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
    Ok(vec![Declaration {
        name: name.to_string(),
        value,
        important: false,
    }])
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
        "outline" => ["outline-width", "outline-style", "outline-color"]
            .map(String::from)
            .to_vec(),
        "grid-area" => ["grid-area", "grid-row", "grid-column"]
            .map(String::from)
            .to_vec(),
        "flex" => ["flex-grow", "flex-shrink", "flex-basis"]
            .map(String::from)
            .to_vec(),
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

#[cfg(test)]
mod tests {
    use super::{
        BackgroundSize, BoxShadow, ClipBox, ClipEdge, ClipFunction, Color, GradientDirection,
        GradientKind, GridLine, SizeAxis, Stylesheet, TextShadow, TrackSize, TransformOp, Unit,
        Value, parse,
    };

    /// `(name, value, important)` of every declaration in the sheet.
    fn flagged(css: &str) -> Vec<(String, Value, bool)> {
        parse(css)
            .unwrap()
            .rules
            .iter()
            .flat_map(|r| &r.declarations)
            .map(|d| (d.name.clone(), d.value.clone(), d.important))
            .collect()
    }

    #[test]
    fn important_declaration_is_kept_and_flagged() {
        let px = |v| Value::Length(v, Unit::Px);
        assert_eq!(
            flagged(".a{width:1px !important; height:2px}"),
            [
                ("width".to_string(), px(1.0), true),
                ("height".to_string(), px(2.0), false)
            ]
        );
        // Whitespace/comments between `!` and the word, any case.
        for css in [
            ".a{width:1px ! important}",
            ".a{width:1px!IMPORTANT}",
            ".a{width:1px !/**/important }",
        ] {
            assert_eq!(
                flagged(css),
                [("width".to_string(), px(1.0), true)],
                "{css}"
            );
        }
        let sheet = parse(".a{width:1px !important} .b{width:1px}").unwrap();
        assert!(sheet.rules[0].has_important);
        assert!(!sheet.rules[1].has_important);
    }

    #[test]
    fn important_garbage_suffix_drops() {
        // Anything after `!important`, or a `!` that isn't `!important`
        // (the old-IE `!ie` hack), drops the declaration — as in Chrome.
        let decls =
            flagged(".a{color:red !important foo; width:1px !ie; top:1px !imp; height:2px}");
        assert_eq!(
            decls,
            [("height".to_string(), Value::Length(2.0, Unit::Px), false)]
        );
    }

    #[test]
    fn custom_property_important_strips_flag() {
        let decls = flagged(":root{--x: 5px !important}");
        assert_eq!(
            decls,
            [(
                "--x".to_string(),
                Value::Unparsed {
                    shorthand: None,
                    raw: "5px".into()
                },
                true
            )]
        );
    }

    #[test]
    fn shorthand_longhands_inherit_important() {
        for css in [
            ".a{margin:1px 2px !important}",
            ".a{padding:1px !important}",
            ".a{border-radius:3px !important}",
            ".a{flex:1 !important}",
            ".a{background:red !important}",
        ] {
            let decls = flagged(css);
            assert!(!decls.is_empty(), "{css}");
            assert!(
                decls.iter().all(|(_, _, important)| *important),
                "{css}: {decls:?}"
            );
        }
    }

    #[test]
    fn important_inside_keyframes_is_ignored() {
        // @keyframes bodies aren't modelled; their `!important` (ignored by
        // spec) must not leak into normal rules.
        let sheet = parse("@keyframes k{from{color:red !important}to{color:blue}} .a{color:green}")
            .unwrap();
        assert_eq!(sheet.rules.len(), 1);
        assert!(!sheet.rules[0].has_important);
    }

    #[test]
    fn inline_style_important_is_flagged() {
        let decls = super::parse_inline_style("color: red !important; width: 1px");
        let flags: Vec<_> = decls
            .iter()
            .map(|d| (d.name.as_str(), d.important))
            .collect();
        assert_eq!(flags, [("color", true), ("width", false)]);
    }

    #[test]
    fn unitless_zero_is_a_px_length_for_length_properties() {
        // CSS allows a bare `0` wherever a length goes; layout and taffy only
        // read `Length`, so `top: 0` as `Number(0)` was ignored (step 1q).
        let decls = flagged(
            ".a{top:0;left:0;width:0;min-height:0;gap:0;text-indent:0;margin-top:0;flex-basis:0;\
             line-height:0;z-index:0;opacity:0;flex-grow:0}",
        );
        let value = |name: &str| decls.iter().find(|d| d.0 == name).unwrap().1.clone();
        for name in [
            "top",
            "left",
            "width",
            "min-height",
            "row-gap",
            "column-gap",
            "text-indent",
            "margin-top",
            "flex-basis",
        ] {
            assert_eq!(value(name), Value::Length(0.0, Unit::Px), "{name}");
        }
        // Number-valued (and line-height, where a number is a multiplier).
        for name in ["line-height", "z-index", "opacity", "flex-grow"] {
            assert_eq!(value(name), Value::Number(0.0), "{name}");
        }
        // Only zero: a unitless non-zero length stays invalid-ish as before.
        assert_eq!(flagged(".a{top:5}")[0].1, Value::Number(5.0));
    }

    // ---- 1b: value parsers (docs/compat-round3.md 1단계) ----

    /// Every declaration of `.a{…}` as `name → value`, in order (a later
    /// duplicate wins, like the cascade).
    fn decls(body: &str) -> std::collections::BTreeMap<String, Value> {
        flagged(&format!(".a{{{body}}}"))
            .into_iter()
            .map(|(name, value, _)| (name, value))
            .collect()
    }

    fn px(v: f32) -> Value {
        Value::Length(v, Unit::Px)
    }

    fn kw(k: &str) -> Value {
        Value::Keyword(k.into())
    }

    fn rgb(r: u8, g: u8, b: u8) -> Value {
        Value::Color(Color { r, g, b, a: 255 })
    }

    #[test]
    fn border_shorthand_expands_to_longhands() {
        let d = decls("border: 1px solid #ccc");
        for side in ["top", "right", "bottom", "left"] {
            assert_eq!(d[&format!("border-{side}")], px(1.0), "{side}");
            assert_eq!(d[&format!("border-{side}-style")], kw("solid"), "{side}");
            assert_eq!(
                d[&format!("border-{side}-color")],
                rgb(0xcc, 0xcc, 0xcc),
                "{side}"
            );
        }
        let d = decls("border-top: 2px dashed red");
        assert_eq!(d["border-top"], px(2.0));
        assert_eq!(d["border-top-style"], kw("dashed"));
        assert_eq!(d["border-top-color"], rgb(255, 0, 0));
        assert!(!d.contains_key("border-left"));
        // Any order; omitted parts reset to their initial values (medium /
        // none / currentcolor), as in Chrome.
        let d = decls("border-bottom: red solid");
        assert_eq!(d["border-bottom"], px(3.0));
        assert_eq!(d["border-bottom-style"], kw("solid"));
        let d = decls("border: 2px solid");
        assert_eq!(d["border-left-color"], kw("currentcolor"));
        let d = decls("border: none");
        assert_eq!(d["border-top-style"], kw("none"));
        let d = decls("border: 0");
        assert_eq!(d["border-top"], px(0.0));
        let d = decls("border-width: 1px 2px");
        assert_eq!(
            [
                &d["border-top"],
                &d["border-right"],
                &d["border-bottom"],
                &d["border-left"]
            ],
            [&px(1.0), &px(2.0), &px(1.0), &px(2.0)]
        );
        let d = decls("border-width: thin medium thick 0");
        assert_eq!(
            [
                &d["border-top"],
                &d["border-right"],
                &d["border-bottom"],
                &d["border-left"]
            ],
            [&px(1.0), &px(3.0), &px(5.0), &px(0.0)]
        );
        let d = decls("border-style: solid none");
        assert_eq!(
            (&d["border-top-style"], &d["border-left-style"]),
            (&kw("solid"), &kw("none"))
        );
        let d = decls("border-color: red blue");
        assert_eq!(
            (&d["border-top-color"], &d["border-right-color"]),
            (&rgb(255, 0, 0), &rgb(0, 0, 255))
        );
        // A real longhand width folds onto the existing key.
        let d = decls("border-left-width: 4px");
        assert_eq!(d["border-left"], px(4.0));
        // Junk drops the whole declaration.
        assert!(decls("border: 1px solid red blue").is_empty());
        assert!(decls("border: 1px 2px solid").is_empty());
    }

    #[test]
    fn font_family_list_parses() {
        let d = decls(r#"font-family: "Helvetica Neue", Arial, sans-serif"#);
        assert_eq!(
            d["font-family"],
            Value::FontFamilies(vec![
                "Helvetica Neue".into(),
                "Arial".into(),
                "sans-serif".into()
            ])
        );
        let d = decls("font-family: Apple SD Gothic Neo, monospace");
        assert_eq!(
            d["font-family"],
            Value::FontFamilies(vec!["Apple SD Gothic Neo".into(), "monospace".into()])
        );
        assert!(decls("font-family: Arial,, serif").is_empty());
    }

    #[test]
    fn box_shadow_list_keeps_first_layer() {
        let d = decls("box-shadow: 0 1px 2px red, 0 2px 4px rgba(0,0,0,.5)");
        match &d["box-shadow"] {
            Value::BoxShadow(BoxShadow {
                offset_y, color, ..
            }) => {
                assert_eq!((*offset_y, color.r), (1.0, 255));
            }
            other => panic!("{other:?}"),
        }
        // `inset` layers parse but aren't painted: the first outset one is.
        let d = decls("box-shadow: inset 0 1px red, 0 3px blue");
        assert!(matches!(&d["box-shadow"], Value::BoxShadow(s) if s.offset_y == 3.0));
        let d = decls("box-shadow: inset 0 1px red");
        assert_eq!(d["box-shadow"], kw("none"));
        assert_eq!(decls("box-shadow: none")["box-shadow"], kw("none"));
        assert!(decls("box-shadow: 0 1px red,").is_empty());
    }

    #[test]
    fn transition_parses_without_drop() {
        for (name, value) in [
            (
                "transition",
                "opacity .2s ease, transform .3s cubic-bezier(.2,0,0,1)",
            ),
            ("animation", "spin 1s linear infinite"),
            ("transition-property", "opacity, transform"),
            ("animation-timing-function", "steps(4, end)"),
        ] {
            let d = decls(&format!("{name}: {value}"));
            assert!(d.contains_key(name), "{name}: {d:?}");
        }
    }

    #[test]
    fn clip_rect_and_clip_path_inset_are_kept() {
        let rect = |top, right, bottom, left| {
            Value::ClipBox(ClipBox {
                function: ClipFunction::Rect,
                edges: [top, right, bottom, left],
            })
        };
        let l = |v| ClipEdge::Length(v, Unit::Px);
        assert_eq!(
            decls("clip: rect(0 0 0 0)")["clip"],
            rect(l(0.0), l(0.0), l(0.0), l(0.0))
        );
        assert_eq!(
            decls("clip: rect(1px, 1px, 1px, 1px)")["clip"],
            rect(l(1.0), l(1.0), l(1.0), l(1.0))
        );
        assert_eq!(
            decls("clip: rect(0, auto, 10px, auto)")["clip"],
            rect(l(0.0), ClipEdge::Auto, l(10.0), ClipEdge::Auto)
        );
        let inset = |v| ClipEdge::Length(v, Unit::Percent);
        assert_eq!(
            decls("clip-path: inset(50%)")["clip-path"],
            Value::ClipBox(ClipBox {
                function: ClipFunction::Inset,
                edges: [inset(50.0); 4]
            })
        );
        assert!(matches!(
            decls("clip-path: inset(0 0 0 0 round 4px)")["clip-path"],
            Value::ClipBox(_)
        ));
        assert_eq!(decls("clip: auto")["clip"], kw("auto"));
    }

    #[test]
    fn light_dark_picks_first() {
        assert_eq!(
            decls("color: light-dark(#fff, #000)")["color"],
            rgb(255, 255, 255)
        );
        assert_eq!(
            decls("background-color: light-dark(red, blue)")["background-color"],
            rgb(255, 0, 0)
        );
        assert!(decls("color: light-dark(#fff)").is_empty());
    }

    #[test]
    fn flex_shorthand_three_values_with_auto_basis() {
        let flex = |body: &str| {
            let d = decls(body);
            (
                d.get("flex-grow").cloned(),
                d.get("flex-shrink").cloned(),
                d.get("flex-basis").cloned(),
            )
        };
        let n = |v| Some(Value::Number(v));
        let pct = |v| Some(Value::Length(v, Unit::Percent));
        assert_eq!(flex("flex: 1 1 auto"), (n(1.0), n(1.0), Some(kw("auto"))));
        assert_eq!(flex("flex: 0 0 120px"), (n(0.0), n(0.0), Some(px(120.0))));
        assert_eq!(flex("flex: 1 1 0"), (n(1.0), n(1.0), Some(px(0.0))));
        assert_eq!(flex("flex: 1 1 0%"), (n(1.0), n(1.0), pct(0.0)));
        assert_eq!(
            flex("flex: 1"),
            (n(1.0), n(1.0), pct(0.0)),
            "<number> → basis 0%"
        );
        assert_eq!(flex("flex: 2 3"), (n(2.0), n(3.0), pct(0.0)));
        assert_eq!(flex("flex: 100px"), (n(1.0), n(1.0), Some(px(100.0))));
        assert_eq!(flex("flex: auto 2"), (n(2.0), n(1.0), Some(kw("auto"))));
        assert_eq!(flex("flex: none"), (n(0.0), n(0.0), Some(kw("auto"))));
        assert_eq!(flex("flex: auto"), (n(1.0), n(1.0), Some(kw("auto"))));
        // `initial` is a CSS-wide keyword: every longhand gets it and the
        // cascade resolves it to the initial `0 1 auto`.
        assert_eq!(
            flex("flex: initial"),
            (
                Some(kw("initial")),
                Some(kw("initial")),
                Some(kw("initial"))
            )
        );
        assert!(decls("flex: 1 2 3").is_empty());
    }

    #[test]
    fn background_size_two_lengths_and_keywords() {
        let size = |body: &str| decls(body)["background-size"].clone();
        let l = |v| SizeAxis::Length(v, Unit::Px);
        assert_eq!(
            size("background-size: 224px 242px"),
            Value::BackgroundSize(BackgroundSize::Size(l(224.0), l(242.0)))
        );
        assert_eq!(
            size("background-size: cover"),
            Value::BackgroundSize(BackgroundSize::Cover)
        );
        assert_eq!(
            size("background-size: contain"),
            Value::BackgroundSize(BackgroundSize::Contain)
        );
        assert_eq!(
            size("background-size: auto"),
            Value::BackgroundSize(BackgroundSize::Size(SizeAxis::Auto, SizeAxis::Auto))
        );
        assert_eq!(
            size("background-size: 50%"),
            Value::BackgroundSize(BackgroundSize::Size(
                SizeAxis::Length(50.0, Unit::Percent),
                SizeAxis::Auto
            ))
        );
        assert_eq!(
            size("background-size: auto 0"),
            Value::BackgroundSize(BackgroundSize::Size(SizeAxis::Auto, l(0.0)))
        );
        // The shorthand's `<position> / <size>` and its position.
        let d = decls("background: url(s.png) no-repeat -10px -20px / 224px 242px");
        assert_eq!(
            d["background-size"],
            Value::BackgroundSize(BackgroundSize::Size(l(224.0), l(242.0)))
        );
        assert_eq!(
            (&d["background-position-x"], &d["background-position-y"]),
            (&px(-10.0), &px(-20.0))
        );
        assert!(matches!(d["background-image"], Value::ImageUrl(_)));
        assert!(decls("background-size: 1px 2px 3px").is_empty());
    }

    #[test]
    fn inset_shorthand_expands_to_offsets() {
        let d = decls("inset: 0");
        for side in ["top", "right", "bottom", "left"] {
            assert_eq!(d[side], px(0.0), "{side}");
        }
        let d = decls("inset: 1px auto");
        assert_eq!(
            (&d["top"], &d["right"], &d["bottom"], &d["left"]),
            (&px(1.0), &kw("auto"), &px(1.0), &kw("auto"))
        );
    }

    #[test]
    fn global_keywords_and_all_are_kept() {
        for value in ["inherit", "initial", "unset", "revert", "revert-layer"] {
            assert_eq!(decls(&format!("color: {value}"))["color"], kw(value));
            assert_eq!(
                decls(&format!("border: {value}"))["border-top"],
                kw(value),
                "shorthands take them too"
            );
            assert_eq!(decls(&format!("all: {value}"))["all"], kw(value));
        }
        assert!(decls("all: red").is_empty());
    }

    #[test]
    fn negative_flex_factors_are_invalid_and_dropped() {
        // CSS Flexbox: "Negative numbers are invalid" for flex-grow and
        // flex-shrink, so Chrome drops the declaration (an earlier valid one
        // still applies). Kept, a negative shrink weight *grows* overflowing
        // items — the fuzzer saw 1.7e7 px from `flex-shrink: -1`.
        for css in [
            "a{flex-shrink:-1}",
            "a{flex-grow:-0.5}",
            "a{flex:-1}",
            "a{flex:1 -1}",
            "a{flex:1 -1 0px}",
        ] {
            let sheet = parse(css).expect("sheet parses");
            let decls: Vec<_> = sheet.rules.iter().flat_map(|r| &r.declarations).collect();
            assert!(decls.is_empty(), "{css:?}: {decls:?}");
        }
        let sheet = parse("a{flex-shrink:2; flex-shrink:-1; flex: 0 3}").unwrap();
        let decls = &sheet.rules[0].declarations;
        assert_eq!(decls[0].value, Value::Number(2.0));
        assert_eq!(
            decls.len(),
            4,
            "valid declarations stay (flex: grow, shrink, basis): {decls:?}"
        );
    }

    #[test]
    fn non_ascii_hash_color_drops_the_declaration_not_a_panic() {
        // A `#` token's value is an identifier, so it may hold multibyte
        // characters. Three or six bytes of those used to index past the
        // char list or slice inside a character.
        for css in [
            "a{color:#\u{e9}1}",
            "a{color:#\u{d55c}\u{ae00}}",
            "a{color:#ab\u{20ac}}",
        ] {
            let sheet = parse(css).expect("sheet parses");
            let decls: Vec<_> = sheet.rules.iter().flat_map(|r| &r.declarations).collect();
            assert!(
                decls.iter().all(|d| !matches!(d.value, Value::Color(_))),
                "{css:?}: {decls:?}"
            );
        }
    }

    // The selector AST is now opaque (owned by the `selectors` crate),
    // so parser tests assert the public surface (rule count + declarations
    // + selector list length) rather than diving into specific selector
    // components. Behavioural coverage of combinators / pseudo-classes /
    // compound selectors lives in `style::tests`, where it can observe the
    // cascade output the parsing actually drives.
    #[test]
    fn parses_multiple_rules_and_selectors() {
        let stylesheet = parse(
            r#"
                h1, .title {
                    color: #ff0000;
                    font-size: 24px;
                }

                #app {
                    display: block;
                }
            "#,
        )
        .unwrap();

        assert_eq!(stylesheet.rules.len(), 2);
        // First rule: a comma-separated list (`h1, .title`) parses into
        // two branches inside the `SelectorList`.
        assert_eq!(stylesheet.rules[0].selectors.list().len(), 2);
        assert_eq!(
            stylesheet.rules[0].declarations[0].value,
            Value::Color(Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            })
        );
        assert_eq!(
            stylesheet.rules[0].declarations[1].value,
            Value::Length(24.0, Unit::Px)
        );
        // Second rule: a lone `#app` is a single-branch list.
        assert_eq!(stylesheet.rules[1].selectors.list().len(), 1);
    }

    #[test]
    fn parses_descendant_selector_chain() {
        // Successful parse + a single comma-branch is the only contract
        // we still verify at this level — descendant matching itself is
        // covered in `style::tests::descendant_selector_matches_nested_target`.
        let stylesheet = parse(".outer .inner { color: red; }").unwrap();
        assert_eq!(stylesheet.rules[0].selectors.list().len(), 1);
    }

    #[test]
    fn parses_hover_pseudo_class_attached_to_simple_selector() {
        // The selectors crate encodes specificity in three bit-packed fields
        // (ids in the high byte, classes/pseudos in the middle, elements in
        // the low). `.btn:hover` is one class + one pseudo-class — both
        // count as "class-like" — so its specificity is two class units.
        let stylesheet = parse(".btn:hover { color: red; }").unwrap();
        assert_eq!(stylesheet.rules.len(), 1);
        let class_unit = parse(".x { }").unwrap().rules[0].selectors.specificity();
        assert_eq!(stylesheet.rules[0].selectors.specificity(), 2 * class_unit);
    }

    #[test]
    fn parses_focus_and_active_pseudo_classes() {
        let stylesheet = parse(
            r#"
                a:focus { color: red; }
                .btn:active { color: blue; }
            "#,
        )
        .unwrap();

        assert_eq!(stylesheet.rules.len(), 2);
        let element_unit = parse("a { }").unwrap().rules[0].selectors.specificity();
        let class_unit = parse(".x { }").unwrap().rules[0].selectors.specificity();
        // a:focus = 1 element + 1 pseudo-class.
        assert_eq!(
            stylesheet.rules[0].selectors.specificity(),
            element_unit + class_unit
        );
        // .btn:active = 1 class + 1 pseudo-class.
        assert_eq!(stylesheet.rules[1].selectors.specificity(), 2 * class_unit);
    }

    #[test]
    fn parses_link_and_visited_pseudo_classes() {
        let stylesheet = parse(
            r#"
                a:link { color: red; }
                a:visited { color: blue; }
            "#,
        )
        .unwrap();

        assert_eq!(stylesheet.rules.len(), 2);
        // Same specificity (tag + pseudo); cascade tie-break is by source order
        // — that's what the style-layer `link_pseudo_*` tests exercise.
        let combined = stylesheet.rules[0].selectors.specificity();
        assert_eq!(stylesheet.rules[1].selectors.specificity(), combined);
        // Sanity: both selectors carry > 0 specificity.
        assert!(combined > 0);
    }

    #[test]
    fn unknown_pseudo_class_drops_the_whole_rule() {
        // Previously our hand-rolled parser silently turned `:totally-fake`
        // into "no pseudo" so the rule still applied to bare `.btn`. The
        // selectors crate is stricter — an unsupported pseudo-class is a
        // parse error, which our top-level rule iteration tolerates by
        // dropping the rule. Net result: `.btn:totally-fake` produces zero
        // matched rules, which is the spec-correct behaviour.
        let stylesheet = parse(".btn:totally-fake { color: red; }").unwrap();
        assert_eq!(stylesheet.rules.len(), 0);
    }

    #[test]
    fn parses_child_combinator_with_optional_surrounding_whitespace() {
        // Both forms must parse; matching semantics are covered in
        // `style::tests::child_selector_*`.
        assert!(parse(".outer > .inner { color: red; }").is_ok());
        assert!(parse(".outer>.inner { color: red; }").is_ok());
    }

    #[test]
    fn parses_mixed_descendant_and_child_combinators() {
        let stylesheet = parse("nav ul > li { display: block; }").unwrap();
        assert_eq!(stylesheet.rules.len(), 1);
        assert_eq!(stylesheet.rules[0].selectors.list().len(), 1);
    }

    #[test]
    fn descendant_chain_supports_three_levels() {
        let stylesheet = parse("nav ul li { display: block; }").unwrap();
        assert_eq!(stylesheet.rules.len(), 1);
        // Three tag selectors → 3 element units of specificity.
        let element_unit = parse("a { }").unwrap().rules[0].selectors.specificity();
        assert_eq!(
            stylesheet.rules[0].selectors.specificity(),
            3 * element_unit
        );
    }

    #[test]
    fn parses_keyword_and_shorthand_hex_values() {
        let stylesheet = parse(
            r#"
                p {
                    display: block;
                    color: #0f0;
                }
            "#,
        )
        .unwrap();

        let declarations = &stylesheet.rules[0].declarations;
        assert_eq!(declarations[0].value, Value::Keyword("block".into()));
        assert_eq!(
            declarations[1].value,
            Value::Color(Color {
                r: 0,
                g: 255,
                b: 0,
                a: 255,
            })
        );
    }

    #[test]
    fn border_radius_single_value_expands_to_uniform_corners() {
        let stylesheet = parse("div { border-radius: 8px; }").unwrap();
        let names: Vec<&str> = stylesheet.rules[0]
            .declarations
            .iter()
            .map(|decl| decl.name.as_str())
            .collect();

        assert_eq!(
            names,
            vec![
                "border-top-left-radius",
                "border-top-right-radius",
                "border-bottom-right-radius",
                "border-bottom-left-radius",
            ]
        );
        for decl in &stylesheet.rules[0].declarations {
            assert_eq!(decl.value, Value::Length(8.0, Unit::Px));
        }
    }

    #[test]
    fn border_radius_two_values_pair_diagonal_corners() {
        let stylesheet = parse("div { border-radius: 8px 12px; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;

        assert_eq!(decls[0].name, "border-top-left-radius");
        assert_eq!(decls[0].value, Value::Length(8.0, Unit::Px));
        assert_eq!(decls[1].name, "border-top-right-radius");
        assert_eq!(decls[1].value, Value::Length(12.0, Unit::Px));
        assert_eq!(decls[2].name, "border-bottom-right-radius");
        assert_eq!(decls[2].value, Value::Length(8.0, Unit::Px));
        assert_eq!(decls[3].name, "border-bottom-left-radius");
        assert_eq!(decls[3].value, Value::Length(12.0, Unit::Px));
    }

    #[test]
    fn border_radius_four_values_assign_each_corner() {
        let stylesheet = parse("div { border-radius: 1px 2px 3px 4px; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;

        assert_eq!(decls[0].value, Value::Length(1.0, Unit::Px));
        assert_eq!(decls[1].value, Value::Length(2.0, Unit::Px));
        assert_eq!(decls[2].value, Value::Length(3.0, Unit::Px));
        assert_eq!(decls[3].value, Value::Length(4.0, Unit::Px));
    }

    #[test]
    fn border_radius_three_values_share_minor_diagonal() {
        let stylesheet = parse("div { border-radius: 1px 2px 3px; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;

        assert_eq!(decls[0].value, Value::Length(1.0, Unit::Px));
        assert_eq!(decls[1].value, Value::Length(2.0, Unit::Px));
        assert_eq!(decls[2].value, Value::Length(3.0, Unit::Px));
        assert_eq!(decls[3].value, Value::Length(2.0, Unit::Px));
    }

    #[test]
    fn explicit_corner_property_overrides_shorthand_when_listed_after() {
        let stylesheet =
            parse("div { border-radius: 8px; border-top-left-radius: 12px; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;

        assert_eq!(decls.len(), 5);
        assert_eq!(decls[4].name, "border-top-left-radius");
        assert_eq!(decls[4].value, Value::Length(12.0, Unit::Px));
    }

    #[test]
    fn parses_named_colors_into_color_values() {
        let stylesheet = parse(
            r#"
                .a { color: red; background-color: transparent; }
                .b { color: SkyBlue; border-color: cyan; }
            "#,
        )
        .unwrap();

        assert_eq!(
            stylesheet.rules[0].declarations[0].value,
            Value::Color(Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            })
        );
        assert_eq!(
            stylesheet.rules[0].declarations[1].value,
            Value::Color(Color {
                r: 0,
                g: 0,
                b: 0,
                a: 0,
            })
        );
        // Every CSS named colour since follow-up F2 (was the 22 basics).
        assert_eq!(
            stylesheet.rules[1].declarations[0].value,
            Value::Color(Color {
                r: 135,
                g: 206,
                b: 235,
                a: 255,
            })
        );
        assert_eq!(
            stylesheet.rules[1].declarations[1].value,
            Value::Color(Color {
                r: 0,
                g: 255,
                b: 255,
                a: 255,
            })
        );
    }

    #[test]
    fn parses_rgb_function_into_opaque_color() {
        let stylesheet = parse("p { color: rgb(34, 68, 102); }").unwrap();
        assert_eq!(
            stylesheet.rules[0].declarations[0].value,
            Value::Color(Color {
                r: 34,
                g: 68,
                b: 102,
                a: 255,
            })
        );
    }

    #[test]
    fn parses_rgba_function_with_fractional_alpha() {
        let stylesheet = parse("p { background-color: rgba(255, 0, 0, 0.5); }").unwrap();
        assert_eq!(
            stylesheet.rules[0].declarations[0].value,
            Value::Color(Color {
                r: 255,
                g: 0,
                b: 0,
                a: 128,
            })
        );
    }

    #[test]
    fn rgb_function_clamps_out_of_range_components() {
        let stylesheet = parse("p { color: rgb(300, 12, 0); }").unwrap();
        assert_eq!(
            stylesheet.rules[0].declarations[0].value,
            Value::Color(Color {
                r: 255,
                g: 12,
                b: 0,
                a: 255,
            })
        );
    }

    #[test]
    fn parses_percent_em_and_rem_length_units() {
        let stylesheet = parse(
            r#"
                .a {
                    width: 50%;
                    padding: 1.5em;
                    font-size: 0.875rem;
                }
            "#,
        )
        .unwrap();

        let decls = &stylesheet.rules[0].declarations;
        // Phase 6.K expands `padding` into the four per-side longhands,
        // so look up properties by name rather than by index.
        let by_name = |target: &str| {
            decls
                .iter()
                .find(|d| d.name == target)
                .unwrap_or_else(|| panic!("missing declaration {target}"))
        };
        assert_eq!(by_name("width").value, Value::Length(50.0, Unit::Percent));
        assert_eq!(by_name("padding-top").value, Value::Length(1.5, Unit::Em));
        assert_eq!(by_name("padding-right").value, Value::Length(1.5, Unit::Em));
        assert_eq!(
            by_name("padding-bottom").value,
            Value::Length(1.5, Unit::Em)
        );
        assert_eq!(by_name("padding-left").value, Value::Length(1.5, Unit::Em));
        assert_eq!(by_name("font-size").value, Value::Length(0.875, Unit::Rem));
    }

    #[test]
    fn skips_invalid_declarations() {
        let stylesheet = parse("div { color red; font-size: 16px; }").unwrap();

        assert_eq!(stylesheet.rules.len(), 1);
        assert_eq!(stylesheet.rules[0].declarations.len(), 1);
        assert_eq!(stylesheet.rules[0].declarations[0].name, "font-size");
    }

    #[test]
    fn parses_unitless_integer_as_number() {
        let stylesheet = parse(".a { z-index: 5; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;

        assert_eq!(decls[0].name, "z-index");
        assert_eq!(decls[0].value, Value::Number(5.0));
    }

    #[test]
    fn parses_negative_number_for_z_index() {
        let stylesheet = parse(".a { z-index: -2; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;

        assert_eq!(decls[0].value, Value::Number(-2.0));
    }

    #[test]
    fn parses_negative_length_with_unit() {
        let stylesheet = parse(".a { margin-left: -10px; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;

        assert_eq!(decls[0].value, Value::Length(-10.0, Unit::Px));
    }

    #[test]
    fn parses_unitless_decimal_as_number() {
        let stylesheet = parse(".a { line-height: 1.5; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;

        assert_eq!(decls[0].value, Value::Number(1.5));
    }

    #[test]
    fn parses_linear_gradient_default_direction_and_auto_stops() {
        let stylesheet = parse(".a { background-image: linear-gradient(red, blue); }").unwrap();
        let decl = &stylesheet.rules[0].declarations[0];

        let gradient = match &decl.value {
            Value::Gradient(gradient) => gradient,
            other => panic!("expected Gradient, got {other:?}"),
        };
        assert_eq!(
            gradient.kind,
            GradientKind::Linear(GradientDirection::ToBottom)
        );
        assert_eq!(gradient.stops.len(), 2);
        assert_eq!(gradient.stops[0].position, None);
        assert_eq!(gradient.stops[1].position, None);
        assert_eq!(gradient.stops[0].color.r, 255);
        assert_eq!(gradient.stops[1].color.b, 255);
    }

    #[test]
    fn parses_linear_gradient_with_explicit_direction() {
        let stylesheet =
            parse(".a { background-image: linear-gradient(to right, red, blue); }").unwrap();
        let gradient = match &stylesheet.rules[0].declarations[0].value {
            Value::Gradient(gradient) => gradient,
            other => panic!("expected Gradient, got {other:?}"),
        };
        assert_eq!(
            gradient.kind,
            GradientKind::Linear(GradientDirection::ToRight)
        );
    }

    #[test]
    fn parses_box_shadow_full_form() {
        let stylesheet = parse(".a { box-shadow: 5px 10px 15px 2px black; }").unwrap();
        let value = &stylesheet.rules[0].declarations[0].value;
        let shadow = match value {
            Value::BoxShadow(shadow) => *shadow,
            other => panic!("expected BoxShadow, got {other:?}"),
        };
        assert_eq!(
            shadow,
            BoxShadow {
                offset_x: 5.0,
                offset_y: 10.0,
                blur_radius: 15.0,
                spread_radius: 2.0,
                color: Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 255,
                },
            }
        );
    }

    #[test]
    fn parses_box_shadow_minimal_form_uses_defaults() {
        let stylesheet = parse(".a { box-shadow: 5px 10px; }").unwrap();
        let shadow = match &stylesheet.rules[0].declarations[0].value {
            Value::BoxShadow(shadow) => *shadow,
            other => panic!("expected BoxShadow, got {other:?}"),
        };
        assert_eq!(shadow.offset_x, 5.0);
        assert_eq!(shadow.offset_y, 10.0);
        assert_eq!(shadow.blur_radius, 0.0);
        assert_eq!(shadow.spread_radius, 0.0);
        assert_eq!(
            shadow.color,
            Color {
                r: 0,
                g: 0,
                b: 0,
                a: 255
            }
        );
    }

    #[test]
    fn parses_box_shadow_with_negative_offsets() {
        let stylesheet = parse(".a { box-shadow: -3px -4px 8px red; }").unwrap();
        let shadow = match &stylesheet.rules[0].declarations[0].value {
            Value::BoxShadow(shadow) => *shadow,
            other => panic!("expected BoxShadow, got {other:?}"),
        };
        assert_eq!(shadow.offset_x, -3.0);
        assert_eq!(shadow.offset_y, -4.0);
        assert_eq!(shadow.blur_radius, 8.0);
        assert_eq!(shadow.color.r, 255);
    }

    #[test]
    fn parses_text_shadow_full_form() {
        let stylesheet = parse(".a { text-shadow: 2px 3px 4px red; }").unwrap();
        let shadow = match &stylesheet.rules[0].declarations[0].value {
            Value::TextShadow(shadow) => *shadow,
            other => panic!("expected TextShadow, got {other:?}"),
        };
        assert_eq!(
            shadow,
            TextShadow {
                offset_x: 2.0,
                offset_y: 3.0,
                blur_radius: 4.0,
                color: Color {
                    r: 255,
                    g: 0,
                    b: 0,
                    a: 255,
                },
            }
        );
    }

    #[test]
    fn parses_text_shadow_minimal_form_uses_defaults() {
        let stylesheet = parse(".a { text-shadow: 2px 3px; }").unwrap();
        let shadow = match &stylesheet.rules[0].declarations[0].value {
            Value::TextShadow(shadow) => *shadow,
            other => panic!("expected TextShadow, got {other:?}"),
        };
        assert_eq!(shadow.offset_x, 2.0);
        assert_eq!(shadow.offset_y, 3.0);
        assert_eq!(shadow.blur_radius, 0.0);
        assert_eq!(
            shadow.color,
            Color {
                r: 0,
                g: 0,
                b: 0,
                a: 255
            }
        );
    }

    #[test]
    fn parses_radial_gradient_as_radial_kind() {
        let stylesheet = parse(".a { background-image: radial-gradient(red, blue); }").unwrap();
        let gradient = match &stylesheet.rules[0].declarations[0].value {
            Value::Gradient(gradient) => gradient,
            other => panic!("expected Gradient, got {other:?}"),
        };
        assert_eq!(
            gradient.kind,
            GradientKind::Radial {
                at: super::GradientCenter::CENTER
            }
        );
        assert_eq!(gradient.stops.len(), 2);
    }

    #[test]
    fn parses_double_quoted_url_as_image_url() {
        let stylesheet = parse(r#".a { background-image: url("img/logo.png"); }"#).unwrap();
        let value = &stylesheet.rules[0].declarations[0].value;
        assert_eq!(value, &Value::ImageUrl("img/logo.png".to_string()));
    }

    #[test]
    fn parses_single_quoted_url_as_image_url() {
        let stylesheet = parse(".a { background-image: url('logo.png'); }").unwrap();
        let value = &stylesheet.rules[0].declarations[0].value;
        assert_eq!(value, &Value::ImageUrl("logo.png".to_string()));
    }

    #[test]
    fn parses_unquoted_url_trims_outer_whitespace() {
        let stylesheet = parse(".a { background-image: url(  /static/bg.png  ); }").unwrap();
        let value = &stylesheet.rules[0].declarations[0].value;
        assert_eq!(value, &Value::ImageUrl("/static/bg.png".to_string()));
    }

    #[test]
    fn parses_transform_translate_two_args() {
        let stylesheet = parse(".a { transform: translate(10px, 20px); }").unwrap();
        let value = &stylesheet.rules[0].declarations[0].value;
        let ops = match value {
            Value::TransformList(ops) => ops,
            other => panic!("expected TransformList, got {other:?}"),
        };
        assert_eq!(
            ops.as_slice(),
            &[TransformOp::Translate { x: 10.0, y: 20.0 }]
        );
    }

    #[test]
    fn parses_transform_translate_one_arg_defaults_y_to_zero() {
        let stylesheet = parse(".a { transform: translate(10px); }").unwrap();
        let ops = match &stylesheet.rules[0].declarations[0].value {
            Value::TransformList(ops) => ops.clone(),
            other => panic!("expected TransformList, got {other:?}"),
        };
        assert_eq!(
            ops.as_slice(),
            &[TransformOp::Translate { x: 10.0, y: 0.0 }]
        );
    }

    #[test]
    fn parses_transform_translate_axis_helpers() {
        let stylesheet = parse(".a { transform: translateX(5px) translateY(-7px); }").unwrap();
        let ops = match &stylesheet.rules[0].declarations[0].value {
            Value::TransformList(ops) => ops.clone(),
            other => panic!("expected TransformList, got {other:?}"),
        };
        assert_eq!(
            ops.as_slice(),
            &[
                TransformOp::Translate { x: 5.0, y: 0.0 },
                TransformOp::Translate { x: 0.0, y: -7.0 },
            ]
        );
    }

    #[test]
    fn parses_transform_scale_uniform_one_arg() {
        let stylesheet = parse(".a { transform: scale(2); }").unwrap();
        let ops = match &stylesheet.rules[0].declarations[0].value {
            Value::TransformList(ops) => ops.clone(),
            other => panic!("expected TransformList, got {other:?}"),
        };
        assert_eq!(ops.as_slice(), &[TransformOp::Scale { x: 2.0, y: 2.0 }]);
    }

    #[test]
    fn parses_transform_scale_two_args_and_axis_helpers() {
        let stylesheet =
            parse(".a { transform: scale(1.5, 0.5) scaleX(3) scaleY(0.25); }").unwrap();
        let ops = match &stylesheet.rules[0].declarations[0].value {
            Value::TransformList(ops) => ops.clone(),
            other => panic!("expected TransformList, got {other:?}"),
        };
        assert_eq!(
            ops.as_slice(),
            &[
                TransformOp::Scale { x: 1.5, y: 0.5 },
                TransformOp::Scale { x: 3.0, y: 1.0 },
                TransformOp::Scale { x: 1.0, y: 0.25 },
            ]
        );
    }

    #[test]
    fn parses_transform_rotate_in_degrees_and_radians() {
        let stylesheet = parse(".a { transform: rotate(45deg) rotate(2rad); }").unwrap();
        let ops = match &stylesheet.rules[0].declarations[0].value {
            Value::TransformList(ops) => ops.clone(),
            other => panic!("expected TransformList, got {other:?}"),
        };
        let expected = [std::f32::consts::FRAC_PI_4, 2.0];
        let actual: Vec<f32> = ops
            .iter()
            .map(|op| match op {
                TransformOp::Rotate(theta) => *theta,
                other => panic!("expected Rotate, got {other:?}"),
            })
            .collect();
        for (got, want) in actual.iter().zip(expected.iter()) {
            assert!((got - want).abs() < 1e-4, "got {got}, want {want}");
        }
    }

    #[test]
    fn parses_transform_rotate_negative_and_turn_unit() {
        let stylesheet = parse(".a { transform: rotate(-0.25turn); }").unwrap();
        let ops = match &stylesheet.rules[0].declarations[0].value {
            Value::TransformList(ops) => ops.clone(),
            other => panic!("expected TransformList, got {other:?}"),
        };
        match ops.as_slice() {
            [TransformOp::Rotate(theta)] => {
                assert!((theta + std::f32::consts::FRAC_PI_2).abs() < 1e-4);
            }
            other => panic!("expected single Rotate, got {other:?}"),
        }
    }

    #[test]
    fn parses_linear_gradient_with_explicit_stop_positions() {
        let stylesheet =
            parse(".a { background-image: linear-gradient(red 0%, yellow 50%, blue 100%); }")
                .unwrap();
        let gradient = match &stylesheet.rules[0].declarations[0].value {
            Value::Gradient(gradient) => gradient,
            other => panic!("expected Gradient, got {other:?}"),
        };
        let positions: Vec<_> = gradient.stops.iter().map(|s| s.position).collect();
        assert_eq!(
            positions,
            vec![
                Some(super::StopPosition::Fraction(0.0)),
                Some(super::StopPosition::Fraction(0.5)),
                Some(super::StopPosition::Fraction(1.0))
            ]
        );
    }

    #[test]
    fn grid_column_parses_index_slash_index() {
        let stylesheet = parse(".a { grid-column: 1 / 3; }").unwrap();
        let value = &stylesheet.rules[0].declarations[0].value;
        match value {
            Value::GridPlacement(p) => {
                assert_eq!(p.start, GridLine::Index(1));
                assert_eq!(p.end, GridLine::Index(3));
            }
            other => panic!("expected GridPlacement, got {other:?}"),
        }
    }

    #[test]
    fn grid_column_parses_span_form() {
        let stylesheet = parse(".a { grid-column: 2 / span 4; }").unwrap();
        match &stylesheet.rules[0].declarations[0].value {
            Value::GridPlacement(p) => {
                assert_eq!(p.start, GridLine::Index(2));
                assert_eq!(p.end, GridLine::Span(4));
            }
            other => panic!("expected GridPlacement, got {other:?}"),
        }
    }

    #[test]
    fn grid_row_single_index_defaults_end_to_auto() {
        let stylesheet = parse(".a { grid-row: 5; }").unwrap();
        match &stylesheet.rules[0].declarations[0].value {
            Value::GridPlacement(p) => {
                assert_eq!(p.start, GridLine::Index(5));
                assert_eq!(p.end, GridLine::Auto);
            }
            other => panic!("expected GridPlacement, got {other:?}"),
        }
    }

    #[test]
    fn grid_template_areas_parses_quoted_rows_into_cell_map() {
        let stylesheet = parse(r#".g { grid-template-areas: "h h h" "s m m" "f f f"; }"#).unwrap();
        match &stylesheet.rules[0].declarations[0].value {
            Value::TemplateAreas(rows) => {
                assert_eq!(rows.len(), 3);
                assert_eq!(
                    rows[0],
                    vec![Some("h".into()), Some("h".into()), Some("h".into())]
                );
                assert_eq!(
                    rows[1],
                    vec![Some("s".into()), Some("m".into()), Some("m".into())]
                );
                assert_eq!(
                    rows[2],
                    vec![Some("f".into()), Some("f".into()), Some("f".into())]
                );
            }
            other => panic!("expected TemplateAreas, got {other:?}"),
        }
    }

    #[test]
    fn grid_template_areas_recognizes_dot_as_empty_cell() {
        let stylesheet = parse(r#".g { grid-template-areas: "a . b"; }"#).unwrap();
        match &stylesheet.rules[0].declarations[0].value {
            Value::TemplateAreas(rows) => {
                assert_eq!(rows[0], vec![Some("a".into()), None, Some("b".into())]);
            }
            other => panic!("expected TemplateAreas, got {other:?}"),
        }
    }

    #[test]
    fn flex_shorthand_one_number_emits_grow_with_default_shrink() {
        // `flex: <number>` = `<number> 1 0%` (step 1b: the basis was left
        // unset — auto — before).
        let stylesheet = parse(".a { flex: 2; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;
        assert_eq!(decls.len(), 3);
        assert_eq!(decls[0].name, "flex-grow");
        assert_eq!(decls[0].value, Value::Number(2.0));
        assert_eq!(decls[1].name, "flex-shrink");
        assert_eq!(decls[1].value, Value::Number(1.0));
        assert_eq!(decls[2].value, Value::Length(0.0, Unit::Percent));
    }

    #[test]
    fn grid_template_columns_parses_lengths_and_fractions() {
        let stylesheet = parse(".g { grid-template-columns: 100px 1fr 2fr 50px; }").unwrap();
        let value = &stylesheet.rules[0].declarations[0].value;
        let tracks = match value {
            Value::TrackList(tracks) => &tracks.tracks,
            other => panic!("expected TrackList, got {other:?}"),
        };
        assert_eq!(tracks.len(), 4);
        assert_eq!(tracks[0], TrackSize::Length(100.0, Unit::Px));
        assert_eq!(tracks[1], TrackSize::Fraction(1.0));
        assert_eq!(tracks[2], TrackSize::Fraction(2.0));
        assert_eq!(tracks[3], TrackSize::Length(50.0, Unit::Px));
    }

    fn decl<'a>(sheet: &'a Stylesheet, name: &str) -> Option<&'a Value> {
        sheet.rules[0]
            .declarations
            .iter()
            .find(|d| d.name == name)
            .map(|d| &d.value)
    }

    #[test]
    fn grid_track_list_parses_minmax_and_content_keywords() {
        use super::TrackBreadth as B;
        let sheet = parse(
            ".g { grid-template-columns: minmax(0,1fr) min-content max-content minmax(100px, 59.25rem) minmax(min-content, auto); }",
        )
        .unwrap();
        assert_eq!(
            decl(&sheet, "grid-template-columns"),
            Some(&Value::TrackList(std::sync::Arc::new(
                super::TrackList::plain(vec![
                    TrackSize::MinMax(B::Length(0.0, Unit::Px), B::Fraction(1.0)),
                    TrackSize::MinContent,
                    TrackSize::MaxContent,
                    TrackSize::MinMax(B::Length(100.0, Unit::Px), B::Length(59.25, Unit::Rem)),
                    TrackSize::MinMax(B::MinContent, B::Auto),
                ])
            )))
        );
    }

    #[test]
    fn grid_minmax_rejects_a_flexible_minimum_and_bad_arity() {
        // `fr` is not a valid minimum (css-grid-1 §7.2.3); the whole
        // declaration is invalid, like in a browser.
        for bad in [
            "minmax(1fr, 10px)",
            "minmax(10px)",
            "minmax(1px, 2px, 3px)",
            "minmax(5, 1fr)",
        ] {
            let sheet = parse(&format!(".g {{ grid-template-columns: {bad}; }}")).unwrap();
            assert_eq!(decl(&sheet, "grid-template-columns"), None, "{bad}");
        }
    }

    #[test]
    fn grid_template_none_keywords_parse() {
        let sheet =
            parse(".g { grid-template-areas: none; grid-template-columns: none; }").unwrap();
        assert_eq!(
            decl(&sheet, "grid-template-areas"),
            Some(&Value::Keyword("none".into()))
        );
        assert_eq!(
            decl(&sheet, "grid-template-columns"),
            Some(&Value::Keyword("none".into()))
        );
    }

    #[test]
    fn grid_template_shorthand_rows_slash_columns() {
        // Vector 2022 (Wikipedia): `grid-template: <rows> / <columns>`.
        // The shorthand also resets `grid-template-areas` to `none`.
        let sheet =
            parse(".g { grid-template: min-content 1fr min-content / 12.25rem minmax(0,1fr); }")
                .unwrap();
        assert_eq!(
            decl(&sheet, "grid-template-rows"),
            Some(&Value::TrackList(std::sync::Arc::new(
                super::TrackList::plain(vec![
                    TrackSize::MinContent,
                    TrackSize::Fraction(1.0),
                    TrackSize::MinContent
                ])
            )))
        );
        assert_eq!(
            decl(&sheet, "grid-template-columns"),
            Some(&Value::TrackList(std::sync::Arc::new(
                super::TrackList::plain(vec![
                    TrackSize::Length(12.25, Unit::Rem),
                    TrackSize::MinMax(
                        super::TrackBreadth::Length(0.0, Unit::Px),
                        super::TrackBreadth::Fraction(1.0)
                    ),
                ])
            )))
        );
        assert_eq!(
            decl(&sheet, "grid-template-areas"),
            Some(&Value::Keyword("none".into()))
        );
    }

    #[test]
    fn grid_template_shorthand_areas_form() {
        // `[ <string> <track-size>? ]+ [ / <track-list> ]?`
        let sheet = parse(r#".g { grid-template: "a b" 40px 'c d' / 1fr 2fr; }"#).unwrap();
        assert_eq!(
            decl(&sheet, "grid-template-areas"),
            Some(&Value::TemplateAreas(vec![
                vec![Some("a".into()), Some("b".into())],
                vec![Some("c".into()), Some("d".into())],
            ]))
        );
        assert_eq!(
            decl(&sheet, "grid-template-rows"),
            Some(&Value::TrackList(std::sync::Arc::new(
                super::TrackList::plain(vec![TrackSize::Length(40.0, Unit::Px), TrackSize::Auto])
            )))
        );
        assert_eq!(
            decl(&sheet, "grid-template-columns"),
            Some(&Value::TrackList(std::sync::Arc::new(
                super::TrackList::plain(vec![TrackSize::Fraction(1.0), TrackSize::Fraction(2.0)])
            )))
        );
        // Without columns: rows only, columns reset to none.
        let sheet = parse(r#".g { grid-template: "a" "b"; }"#).unwrap();
        assert_eq!(
            decl(&sheet, "grid-template-columns"),
            Some(&Value::Keyword("none".into()))
        );
    }

    #[test]
    fn grid_template_shorthand_rejects_garbage_whole() {
        for bad in [
            "/ 1fr",
            "1fr /",
            "1fr / 1fr / 1fr",
            "\"a\" 1fr 2fr",
            "1fr \"a\"",
        ] {
            let sheet = parse(&format!(".g {{ grid-template: {bad}; }}")).unwrap();
            assert!(sheet.rules[0].declarations.is_empty(), "{bad}");
        }
        let sheet = parse(".g { grid-template: none; }").unwrap();
        assert_eq!(sheet.rules[0].declarations.len(), 3);
    }

    #[test]
    fn grid_template_columns_rejects_unitless_number() {
        let stylesheet = parse(".g { grid-template-columns: 5; }");
        if let Ok(stylesheet) = stylesheet {
            for rule in stylesheet.rules {
                for decl in rule.declarations {
                    if decl.name == "grid-template-columns"
                        && let Value::TrackList(tracks) = decl.value
                    {
                        assert!(tracks.tracks.is_empty(), "unitless number should not parse");
                    }
                }
            }
        }
    }

    #[test]
    fn flex_shorthand_three_values_emits_all_longhands() {
        let stylesheet = parse(".a { flex: 1 0 80px; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;
        assert_eq!(decls.len(), 3);
        assert_eq!(
            (&decls[0].name, &decls[0].value),
            (&"flex-grow".to_string(), &Value::Number(1.0))
        );
        assert_eq!(
            (&decls[1].name, &decls[1].value),
            (&"flex-shrink".to_string(), &Value::Number(0.0))
        );
        assert_eq!(
            (&decls[2].name, &decls[2].value),
            (&"flex-basis".to_string(), &Value::Length(80.0, Unit::Px))
        );
    }

    #[test]
    fn background_shorthand_with_url_and_repeat_keyword_expands_to_image_longhand() {
        // Phase 5.6: HN's `.votearrow { background: url(grayarrow.gif)
        // no-repeat; }` shape. Pre-5.6 the trailing `no-repeat` token
        // tripped the generic parse_value path so the entire declaration
        // got dropped, which in turn meant the resource fetcher and the
        // painter never saw the URL. The longhand expansion is what
        // lands the value where the rest of the pipeline expects it.
        let stylesheet = parse(r#".vote { background: url("grayarrow.gif") no-repeat; }"#).unwrap();
        let decls = &stylesheet.rules[0].declarations;
        let image = decls
            .iter()
            .find(|d| d.name == "background-image")
            .expect("image longhand missing");
        assert_eq!(image.value, Value::ImageUrl("grayarrow.gif".to_string()),);
        // The trailing `no-repeat` keyword is silently discarded — the
        // toy renderer only paints non-tiled bg images today, so
        // splitting it into its own longhand would be dead plumbing
        // that future work would just delete.
        assert!(
            !decls.iter().any(|d| d.name == "background-repeat"),
            "no-repeat keyword should not synthesise a background-repeat longhand yet",
        );
    }

    #[test]
    fn background_shorthand_with_color_and_url_emits_both_longhands() {
        // Order-insensitive: token role is decided by value shape (Color
        // vs ImageUrl), not position. A page that authors the URL first
        // would also work — important because real CSS authors mix the
        // order freely.
        let stylesheet =
            parse(r#".panel { background: #ff0000 url("foo.png") no-repeat; }"#).unwrap();
        let decls = &stylesheet.rules[0].declarations;
        let color = decls
            .iter()
            .find(|d| d.name == "background-color")
            .expect("color longhand missing");
        let image = decls
            .iter()
            .find(|d| d.name == "background-image")
            .expect("image longhand missing");
        assert_eq!(
            color.value,
            Value::Color(Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            }),
        );
        assert_eq!(image.value, Value::ImageUrl("foo.png".to_string()));
    }

    #[test]
    fn background_shorthand_with_color_only_emits_background_color() {
        // Plain `background: red` — used by pages that want a flat
        // panel without an image. The shorthand walker must handle this
        // without insisting on an image too, otherwise legacy pages
        // that wrote bg colors via the shorthand would lose them.
        // The shorthand also resets the image to `none` (step 1b).
        let stylesheet = parse(r#".panel { background: red; }"#).unwrap();
        let decls = &stylesheet.rules[0].declarations;
        assert_eq!(decls.len(), 2);
        assert_eq!(decls[0].name, "background-color");
        assert!(matches!(decls[0].value, Value::Color(_)));
        assert_eq!(decls[1].value, Value::Keyword("none".into()));
    }

    #[test]
    fn parses_ch_length_unit() {
        // `65ch` is the canonical reading-width unit pages use for body
        // copy. The parser preserves the raw value + unit; cascade later
        // converts it to Px against the element's resolved font-size.
        let stylesheet = parse(".article { max-width: 65ch; }").unwrap();
        let value = &stylesheet.rules[0].declarations[0].value;
        assert_eq!(*value, Value::Length(65.0, Unit::Ch));
    }

    #[test]
    fn parses_background_position_into_two_longhands() {
        // Phase 6.G: HN's vote arrow uses `background-position: 0 -10px`
        // to slice a vertical sprite strip. The parser splits the
        // 2-value form into the per-axis longhands `background-position-x`
        // / `-y` so the renderer can read them independently at paint
        // time without reparsing the shorthand.
        let stylesheet = parse(".vote { background-position: -10px -20px; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;
        let x = decls
            .iter()
            .find(|d| d.name == "background-position-x")
            .expect("x longhand");
        let y = decls
            .iter()
            .find(|d| d.name == "background-position-y")
            .expect("y longhand");
        assert_eq!(x.value, Value::Length(-10.0, Unit::Px));
        assert_eq!(y.value, Value::Length(-20.0, Unit::Px));
    }

    #[test]
    fn background_position_omitted_y_is_center() {
        // Single-value form (only x): the other axis is `center` (5c-4 —
        // it used to fall back to 0; the tile-less painter still reads px
        // only, so an untiled sprite paints as before).
        let stylesheet = parse(".vote { background-position: 5px; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;
        let x = decls
            .iter()
            .find(|d| d.name == "background-position-x")
            .expect("x longhand");
        let y = decls
            .iter()
            .find(|d| d.name == "background-position-y")
            .expect("y longhand");
        assert_eq!(x.value, Value::Length(5.0, Unit::Px));
        assert_eq!(y.value, Value::Length(50.0, Unit::Percent));
    }

    #[test]
    fn padding_shorthand_expands_to_four_longhands_clockwise() {
        // Phase 6.K: HN's orange header uses `<table style="padding:2px">`,
        // which never reached layout before because `padding` only landed
        // under the literal shorthand key. The cascade reads
        // `padding-{top|right|bottom|left}`, so the shorthand has to
        // expand at parse time.
        let stylesheet = parse(".hd { padding: 1px 2px 3px 4px; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;
        let by_name = |target: &str| {
            decls
                .iter()
                .find(|d| d.name == target)
                .unwrap_or_else(|| panic!("missing {target}"))
                .value
                .clone()
        };
        assert_eq!(by_name("padding-top"), Value::Length(1.0, Unit::Px));
        assert_eq!(by_name("padding-right"), Value::Length(2.0, Unit::Px));
        assert_eq!(by_name("padding-bottom"), Value::Length(3.0, Unit::Px));
        assert_eq!(by_name("padding-left"), Value::Length(4.0, Unit::Px));
    }

    #[test]
    fn padding_single_value_expands_uniformly() {
        // The HN orange-header form: `padding:2px` (no spaces) — every
        // side ends up at the same length.
        let stylesheet = parse(".hd { padding: 2px; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;
        for side in ["top", "right", "bottom", "left"] {
            let target = format!("padding-{side}");
            let decl = decls
                .iter()
                .find(|d| d.name == target)
                .unwrap_or_else(|| panic!("missing {target}"));
            assert_eq!(decl.value, Value::Length(2.0, Unit::Px));
        }
    }

    #[test]
    fn margin_shorthand_accepts_auto_keyword_for_horizontal_centering() {
        // `margin: 0 auto` is the canonical centering trick; `auto` must
        // round-trip as a Keyword so layout's auto-margin path picks it
        // up, while the numeric sides stay as Length.
        let stylesheet = parse(".centered { margin: 0 auto; }").unwrap();
        let decls = &stylesheet.rules[0].declarations;
        let by_name = |target: &str| {
            decls
                .iter()
                .find(|d| d.name == target)
                .unwrap_or_else(|| panic!("missing {target}"))
                .value
                .clone()
        };
        assert_eq!(by_name("margin-top"), Value::Length(0.0, Unit::Px));
        assert_eq!(by_name("margin-right"), Value::Keyword("auto".into()));
        assert_eq!(by_name("margin-bottom"), Value::Length(0.0, Unit::Px));
        assert_eq!(by_name("margin-left"), Value::Keyword("auto".into()));
    }

    #[test]
    fn media_block_is_shared_by_its_rules_and_nested_blocks_chain() {
        let sheet =
            parse(".top{} @media screen { .a{} .b{} @media (min-width: 1px) { .c{} } .d{} } .e{}")
                .unwrap();
        let media: Vec<_> = sheet
            .rules
            .iter()
            .map(|rule| rule.media.as_ref().map(|block| block.index))
            .collect();
        assert_eq!(media, [None, Some(0), Some(0), Some(1), Some(0), None]);
        assert!(std::rc::Rc::ptr_eq(
            sheet.rules[1].media.as_ref().unwrap(),
            sheet.rules[2].media.as_ref().unwrap()
        ));
        assert_eq!(sheet.media.len(), 2);
        let parent = sheet.media[1].parent.as_ref().expect("nested block");
        assert!(std::rc::Rc::ptr_eq(parent, &sheet.media[0]));
    }

    #[test]
    fn deeply_nested_media_blocks_are_bounded() {
        // 10,000 nested blocks must neither overflow the stack nor keep
        // rules past the cap; what follows the nest still parses.
        let depth = 10_000;
        let css = format!(
            "{}.deep{{color:red}}{} .after{{color:blue}}",
            "@media screen{".repeat(depth),
            "}".repeat(depth)
        );
        let sheet = parse(&css).unwrap();
        assert_eq!(sheet.media.len(), super::media::MAX_MEDIA_NESTING);
        assert_eq!(
            sheet.rules.len(),
            1,
            "only .after survives: {:?}",
            sheet.rules.len()
        );
        assert!(sheet.rules[0].media.is_none());
    }

    #[test]
    fn layer_blocks_unfold_and_record_the_layer_tree() {
        let sheet = parse(
            "@layer reset, base.x;
             @layer base { .a{} @layer x { .b{} } @media screen { .c{} } }
             @layer { .d{} }
             .e{}",
        )
        .unwrap();
        let layers: Vec<_> = sheet
            .layers
            .iter()
            .map(|l| (l.name.as_deref(), l.parent))
            .collect();
        assert_eq!(
            layers,
            [
                (Some("reset"), None),
                (Some("base"), None),
                (Some("x"), Some(1)),
                (None, None)
            ]
        );
        let rule_layers: Vec<_> = sheet.rules.iter().map(|r| r.layer).collect();
        assert_eq!(rule_layers, [Some(1), Some(2), Some(1), Some(3), None]);
        assert!(sheet.rules[2].media.is_some(), "@media inside a layer");
    }

    #[test]
    fn layer_ranks_are_post_order() {
        // docs/compat-round3.md 2.2: a.b=0, a (direct rules)=1, c=2.
        let sheet = parse("@layer a { @layer b { .x{} } .y{} } @layer c { .z{} }").unwrap();
        let ranks = super::layer::document_layer_ranks(std::slice::from_ref(&sheet));
        let rule_ranks: Vec<_> = sheet
            .rules
            .iter()
            .map(|r| r.layer.map(|l| ranks[0][l as usize]))
            .collect();
        assert_eq!(rule_ranks, [Some(0), Some(1), Some(2)]);
    }

    #[test]
    fn deeply_nested_layer_blocks_are_bounded() {
        // Nested `@layer`/`@media` blocks share one depth cap; past it the
        // block's rules are dropped and what follows still parses.
        let depth = 10_000;
        for open in [
            "@layer{",
            "@layer a{",
            "@media screen{@layer{",
            "@supports (display:grid){",
            "@supports not (x:y){@layer{",
        ] {
            let css = format!(
                "{}.deep{{color:red}}{} .after{{color:blue}}",
                open.repeat(depth),
                "}".repeat(depth * open.matches('{').count())
            );
            let sheet = parse(&css).unwrap();
            assert_eq!(sheet.rules.len(), 1, "only .after survives ({open})");
            assert!(sheet.rules[0].layer.is_none());
            assert!(sheet.layers.len() <= super::media::MAX_MEDIA_NESTING);
            let ranks = super::layer::document_layer_ranks(&[sheet]);
            assert!(ranks[0].len() <= super::media::MAX_MEDIA_NESTING);
        }
    }

    #[test]
    fn long_layer_names_and_many_layers_stay_bounded() {
        // A dotted name deeper than the nesting cap is invalid (block
        // dropped); 50,000 anonymous layers rank in linear time.
        let long = vec!["a"; 10_000].join(".");
        let sheet = parse(&format!("@layer {long} {{ .x{{}} }} @layer {long}; .y{{}}")).unwrap();
        assert_eq!(sheet.rules.len(), 1);
        assert!(sheet.layers.is_empty());
        let many = "@layer { .x{} }".repeat(50_000);
        let sheet = parse(&many).unwrap();
        let ranks = super::layer::document_layer_ranks(std::slice::from_ref(&sheet));
        assert_eq!(ranks[0].len(), 50_000);
        assert_eq!(ranks[0][49_999], 49_999);
        // Deeply nested names in one chain rank without recursion.
        let chain: String = (0..super::media::MAX_MEDIA_NESTING)
            .map(|i| format!("@layer l{i};@layer l{i}{{"))
            .collect::<String>()
            + &"}".repeat(super::media::MAX_MEDIA_NESTING);
        let sheet = parse(&chain).unwrap();
        let ranks = super::layer::document_layer_ranks(std::slice::from_ref(&sheet));
        assert_eq!(ranks[0].first(), Some(&(ranks[0].len() as u32 - 1)));
    }

    // ---- F2: value parser gaps ----

    fn rgba(r: u8, g: u8, b: u8, a: u8) -> Value {
        Value::Color(Color { r, g, b, a })
    }

    #[test]
    fn all_css_named_colors_parse() {
        let d = decls(
            "color: tan; background-color: RebeccaPurple; border-top-color: darkgrey;
             outline-color: lightgoldenrodyellow; caret-color: transparent",
        );
        assert_eq!(d["color"], rgba(0xd2, 0xb4, 0x8c, 255));
        assert_eq!(d["background-color"], rgba(0x66, 0x33, 0x99, 255));
        assert_eq!(d["border-top-color"], rgba(0xa9, 0xa9, 0xa9, 255));
        assert_eq!(d["outline-color"], rgba(0xfa, 0xfa, 0xd2, 255));
        assert_eq!(d["caret-color"], rgba(0, 0, 0, 0));
        // All 148 names (the CSS Color 4 list) and `transparent`.
        assert_eq!(super::color::NAMED_COLORS.len(), 148);
        assert!(
            super::color::NAMED_COLORS
                .iter()
                .all(|(name, _)| super::color::named_color(name).is_some())
        );
        assert_eq!(decls("color: currentColor")["color"], kw("currentcolor"));
    }

    #[test]
    fn hex_colors_take_four_and_eight_digits() {
        let d = decls("color: #f008; background-color: #11223380; border-top-color: #ABCD");
        assert_eq!(d["color"], rgba(255, 0, 0, 0x88));
        assert_eq!(d["background-color"], rgba(0x11, 0x22, 0x33, 0x80));
        assert_eq!(d["border-top-color"], rgba(0xaa, 0xbb, 0xcc, 0xdd));
        for bad in ["#12345", "#1234567", "#ggg", "#123456789"] {
            assert!(
                !decls(&format!("color: {bad}")).contains_key("color"),
                "{bad}"
            );
        }
    }

    #[test]
    fn chrome_webkit_aliases_use_the_standard_parser() {
        let d = decls(
            "-webkit-transform: rotate(90deg); -webkit-box-shadow: 0 1px 2px red;
             -webkit-border-radius: 4px; -webkit-flex: 1; -webkit-margin-start: 3px;
             -webkit-transition: opacity .2s; -webkit-box-sizing: border-box",
        );
        assert!(matches!(d["transform"], Value::TransformList(_)), "{d:?}");
        assert!(matches!(d["box-shadow"], Value::BoxShadow(_)), "{d:?}");
        assert_eq!(d["border-top-left-radius"], px(4.0));
        assert_eq!(d["flex-grow"], Value::Number(1.0));
        assert_eq!(d["margin-left"], px(3.0));
        assert_eq!(d["box-sizing"], kw("border-box"));
        assert!(d.contains_key("transition"));
        assert!(!d.keys().any(|k| k.starts_with("-webkit-")), "{d:?}");
        // Not a Chrome alias: no routing (and `-moz-` is never one).
        let d = decls("-webkit-display: grid; -moz-transform: rotate(1deg)");
        assert!(!d.contains_key("display"), "{d:?}");
        assert!(!d.contains_key("transform"), "{d:?}");
    }

    #[test]
    fn transform_values_beyond_translate_and_scale() {
        use super::TransformOp::{Matrix, Rotate, Scale, Translate, TranslatePercent};
        let list = |v: &str| match decls(&format!("transform: {v}")).remove("transform") {
            Some(Value::TransformList(ops)) => Some(ops),
            _ => None,
        };
        assert_eq!(list("none"), Some(vec![]));
        assert_eq!(list("translateZ(0)"), Some(vec![]));
        assert_eq!(
            list("translate3d(1px, 2px, 3px)"),
            Some(vec![Translate { x: 1.0, y: 2.0 }])
        );
        assert_eq!(
            list("translate(-50%, 10px)"),
            Some(vec![
                TranslatePercent { x: -50.0, y: 0.0 },
                Translate { x: 0.0, y: 10.0 }
            ])
        );
        assert_eq!(
            list("translateY(-50%)"),
            Some(vec![TranslatePercent { x: 0.0, y: -50.0 }])
        );
        assert_eq!(
            list("TRANSLATEX(1px)"),
            Some(vec![Translate { x: 1.0, y: 0.0 }])
        );
        assert_eq!(list("scale(150%)"), Some(vec![Scale { x: 1.5, y: 1.5 }]));
        assert_eq!(
            list("scale3d(2, 3, 4)"),
            Some(vec![Scale { x: 2.0, y: 3.0 }])
        );
        assert_eq!(
            list("rotateZ(180deg)"),
            Some(vec![Rotate(std::f32::consts::PI)])
        );
        assert_eq!(
            list("matrix(1, 0, 0, 1, 5, 6)"),
            Some(vec![Matrix([1.0, 0.0, 0.0, 1.0, 5.0, 6.0])])
        );
        // Units the renderer can't place are invalid, not silently px.
        assert_eq!(list("translate(1em)"), None);
        assert_eq!(list("scale(2px)"), None);
        assert_eq!(list("none translate(1px)"), None);
        assert_eq!(list("matrix(1, 0, 0, 1, 5)"), None);
    }

    fn ordered(css: &str) -> Vec<(String, Value)> {
        super::parse_inline_style(css)
            .into_iter()
            .map(|d| (d.name, d.value))
            .collect()
    }

    fn length(v: f32) -> Value {
        Value::Length(v, super::Unit::Px)
    }

    #[test]
    fn logical_longhands_map_to_physical_ones() {
        // Follow-up F1: horizontal-tb, ltr only.
        let got = ordered(
            "inline-size: 10px; block-size: 11px; min-inline-size: 1px; max-block-size: 2px;
             margin-inline-start: 3px; margin-block-end: 4px; padding-inline-end: 5px;
             padding-block-start: 6px; inset-inline-start: 7px; inset-block-end: 8px;
             border-start-end-radius: 9px",
        );
        let names: Vec<_> = got.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "width",
                "height",
                "min-width",
                "max-height",
                "margin-left",
                "margin-bottom",
                "padding-right",
                "padding-top",
                "left",
                "bottom",
                "border-top-right-radius"
            ]
        );
        assert_eq!(got[0].1, length(10.0));
        assert_eq!(got[8].1, length(7.0));
        // Border sides take the side parsers.
        let got = ordered("border-inline-start: 2px solid red; border-block-end-width: 3px");
        let names: Vec<_> = got.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"border-left"), "{names:?}");
        assert!(names.contains(&"border-left-style"), "{names:?}");
        assert!(names.contains(&"border-bottom"), "{names:?}");
        // CSS-wide keywords go to the physical longhand.
        assert_eq!(
            ordered("inline-size: inherit"),
            [("width".to_string(), Value::Keyword("inherit".into()))]
        );
    }

    #[test]
    fn logical_pairs_split_into_start_and_end() {
        assert_eq!(
            ordered("margin-inline: 1px 2px"),
            [
                ("margin-left".into(), length(1.0)),
                ("margin-right".into(), length(2.0))
            ]
        );
        assert_eq!(
            ordered("padding-block: 3px"),
            [
                ("padding-top".into(), length(3.0)),
                ("padding-bottom".into(), length(3.0))
            ]
        );
        assert_eq!(
            ordered("inset-inline: auto 0"),
            [
                ("left".into(), Value::Keyword("auto".into())),
                ("right".into(), length(0.0))
            ]
        );
        assert_eq!(
            ordered("margin-block: auto"),
            [
                ("margin-top".into(), Value::Keyword("auto".into())),
                ("margin-bottom".into(), Value::Keyword("auto".into()))
            ]
        );
        let names: Vec<_> = ordered("border-inline: 2px solid red")
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert!(names.contains(&"border-left".to_string()), "{names:?}");
        assert!(
            names.contains(&"border-right-color".to_string()),
            "{names:?}"
        );
        let names: Vec<_> = ordered("border-block-color: red blue")
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert_eq!(names, ["border-top-color", "border-bottom-color"]);
        // Three values, or junk: the declaration drops.
        assert!(ordered("margin-inline: 1px 2px 3px").is_empty());
        assert!(ordered("margin-inline:").is_empty());
    }

    #[test]
    fn logical_properties_with_var_expand_to_physical_longhands() {
        let names: Vec<_> = ordered("margin-inline: var(--a) 2px; inline-size: var(--w)")
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert_eq!(names, ["margin-left", "margin-right", "width"]);
    }

    #[test]
    fn media_rule_unfolds_inner_rules_into_top_level_stylesheet() {
        // Phase 6.F: `@media` blocks unfold into the top-level rule list;
        // since compat round 3 2.1 each rule also carries its block, which
        // the cascade evaluates against the viewport.
        let stylesheet = parse(
            r#"
                .foo { color: blue; }
                @media (min-width: 768px) {
                    .foo { color: red; }
                    .bar { display: flex; }
                }
                .baz { font-size: 14px; }
            "#,
        )
        .unwrap();

        assert_eq!(stylesheet.rules.len(), 4);
        // Final cascade order: .foo (mobile) then .foo (desktop), the
        // selectors-crate sort will pick the later one. Source-order
        // here verifies the @media block kept its inner rules.
        let names: Vec<_> = stylesheet
            .rules
            .iter()
            .flat_map(|r| r.declarations.iter().map(|d| d.name.as_str()))
            .collect();
        assert!(names.contains(&"display"), "@media inner rule lost");
    }

    #[test]
    fn unknown_at_rules_are_skipped_without_error() {
        // `@charset` and `@font-face` aren't modeled; the parser must
        // walk past them and keep returning the surrounding qualified
        // rules. Pre-Phase 6.F this was the at-rule behaviour for
        // every variant, including @media — Phase 6.F only carves out
        // @media as a recognised at-rule.
        let stylesheet = parse(
            r#"
                @charset "utf-8";
                @font-face { font-family: "X"; src: url("x.woff"); }
                .foo { color: red; }
            "#,
        )
        .unwrap();

        assert_eq!(stylesheet.rules.len(), 1);
        assert_eq!(stylesheet.rules[0].declarations[0].name, "color");
    }

    #[test]
    fn parses_pt_length_unit() {
        // `10pt` is HN's body font-size; before Phase 6.A the parser fell
        // through to `Keyword("10pt")` and the cascade defaulted body to 16px,
        // making text look 25% small. Now it round-trips as Length(_, Pt) so
        // the cascade can scale it to 13.33px (10 × 4/3).
        let stylesheet = parse(".body { font-size: 10pt; }").unwrap();
        let value = &stylesheet.rules[0].declarations[0].value;
        assert_eq!(*value, Value::Length(10.0, Unit::Pt));
    }

    #[test]
    fn parses_custom_property_declaration() {
        // A custom property is a token sequence, kept as source text (step
        // 1c) — what it means depends on where it is substituted.
        let stylesheet = parse(":root { --accent: #ff0000; }").unwrap();
        let decl = &stylesheet.rules[0].declarations[0];
        assert_eq!(decl.name, "--accent");
        assert_eq!(decl.value, unparsed(None, "#ff0000"));
    }

    fn unparsed(shorthand: Option<&str>, raw: &str) -> Value {
        Value::Unparsed {
            shorthand: shorthand.map(String::from),
            raw: raw.into(),
        }
    }

    #[test]
    fn parses_var_reference_with_no_fallback() {
        // Step 1c: any `var(` keeps the value unparsed until the cascade.
        let stylesheet = parse(".a { color: var(--accent); }").unwrap();
        let value = &stylesheet.rules[0].declarations[0].value;
        assert_eq!(value, &unparsed(None, "var(--accent)"));
    }

    #[test]
    fn parses_var_reference_with_color_fallback() {
        let stylesheet = parse(".a { color: var(--accent, #00ff00); }").unwrap();
        let value = &stylesheet.rules[0].declarations[0].value;
        assert_eq!(value, &unparsed(None, "var(--accent, #00ff00)"));
    }

    #[test]
    fn custom_property_keeps_raw_tokens() {
        let d = decls("--x: 255,255,255; --y: 0 5px 2px rgba(0,0,0,.2); --e:; --z: red !important");
        assert_eq!(d["--x"], unparsed(None, "255,255,255"));
        assert_eq!(d["--y"], unparsed(None, "0 5px 2px rgba(0,0,0,.2)"));
        assert_eq!(
            d["--e"],
            unparsed(None, ""),
            "an empty custom property is valid"
        );
        assert_eq!(
            d["--z"],
            unparsed(None, "red"),
            "the !important flag is not part of the value"
        );
        let flags = flagged(".a{--z: red !important}");
        assert!(flags[0].2);
    }

    #[test]
    fn var_values_stay_unparsed_and_shorthands_expand_per_longhand() {
        let d = decls("color: rgb(var(--x)); padding: 5px var(--p); border-top-width: var(--w)");
        assert_eq!(d["color"], unparsed(None, "rgb(var(--x))"));
        for side in ["top", "right", "bottom", "left"] {
            assert_eq!(
                d[&format!("padding-{side}")],
                unparsed(Some("padding"), "5px var(--p)")
            );
        }
        // A name the engine stores under another key re-parses through it.
        assert_eq!(
            d["border-top"],
            unparsed(Some("border-top-width"), "var(--w)")
        );
        // `var(` anywhere, even nested in a function or a fallback.
        let d = decls("width: calc(var(--a) + 1px)");
        assert_eq!(d["width"], unparsed(None, "calc(var(--a) + 1px)"));
        // A broken `var()` (not a custom name) drops the declaration.
        assert!(decls("color: var(accent)").is_empty());
    }

    #[test]
    fn calc_declarations_parse_where_lengths_go() {
        let d = decls(
            "width: calc(100% - 16px); margin: 0 calc(50% - 10px); \
             border-width: max(1px, .0625rem); flex: 1 1 min(50%, 200px); \
             height: 100vh; line-height: calc(1 + .5); padding-top: calc(2 * 8px); \
             inset: calc(10% + 1px) 0",
        );
        let is_calc = |name: &str| matches!(d.get(name), Some(Value::Calc(_)));
        for name in [
            "width",
            "margin-right",
            "margin-left",
            "border-top",
            "flex-basis",
            "top",
        ] {
            assert!(is_calc(name), "{name}: {:?}", d.get(name));
        }
        assert_eq!(d.get("margin-top"), Some(&px(0.0)));
        assert_eq!(d.get("height"), Some(&Value::Length(100.0, Unit::Vh)));
        assert_eq!(d.get("line-height"), Some(&Value::Number(1.5)));
        assert_eq!(d.get("padding-top"), Some(&px(16.0)));
        assert_eq!(d.get("left"), Some(&px(0.0)));
    }

    #[test]
    fn calc_is_dropped_where_no_length_goes() {
        let d = decls("color: calc(1px + 1%); display: min(1px, 1%); width: calc(1px * 2px)");
        assert!(d.is_empty(), "{d:?}");
        // A shadow reads its lengths as px: viewport units stay invalid.
        assert!(decls("box-shadow: 0 0 1vw red").is_empty());
    }

    #[test]
    fn logical_pairs_take_functions() {
        // A two-value logical shorthand splits at top-level components; a
        // function is one component (it was cut at `calc(` — step 5a).
        let d = decls(
            "padding-inline: calc(1px + 2px) min(1px, 1%); margin-block: calc(-1 * 4px); \
             padding-block: max(1rem, calc(50vw - 720px + 1rem))",
        );
        assert_eq!(d.get("padding-left"), Some(&px(3.0)));
        assert!(
            matches!(d.get("padding-right"), Some(Value::Calc(_))),
            "{d:?}"
        );
        assert_eq!(d.get("margin-top"), Some(&px(-4.0)));
        assert_eq!(d.get("margin-bottom"), Some(&px(-4.0)));
        assert!(
            matches!(d.get("padding-top"), Some(Value::Calc(_))),
            "{d:?}"
        );
        assert_eq!(d.get("padding-top"), d.get("padding-bottom"));
    }

    // ---- step 5b: grid track functions ----

    fn tracks_of(css: &str) -> Option<super::TrackList> {
        let sheet = parse(&format!(".g {{ grid-template-columns: {css}; }}")).ok()?;
        match decl(&sheet, "grid-template-columns")? {
            Value::TrackList(list) => Some((**list).clone()),
            _ => None,
        }
    }

    #[test]
    fn grid_repeat_n_expands() {
        use TrackSize as T;
        let px = |v| T::Length(v, Unit::Px);
        assert_eq!(
            tracks_of("repeat(3, 1fr)").unwrap().tracks,
            [T::Fraction(1.0); 3]
        );
        assert_eq!(
            tracks_of("repeat(2, 10px 1fr) 5px").unwrap().tracks,
            [
                px(10.0),
                T::Fraction(1.0),
                px(10.0),
                T::Fraction(1.0),
                px(5.0)
            ]
        );
        assert_eq!(
            tracks_of("REPEAT(2,auto)").unwrap().tracks,
            [T::Auto, T::Auto]
        );
        // A hostile count stops at the grid's 1000 tracks.
        assert_eq!(
            tracks_of("repeat(99999999, 1px)").unwrap().tracks.len(),
            1000
        );
        for bad in [
            "repeat(0, 1px)",
            "repeat(-1, 1px)",
            "repeat(2)",
            "repeat(2, )",
            "repeat(1.5, 1px)",
            "repeat(2, repeat(2, 1px))",
        ] {
            assert_eq!(tracks_of(bad), None, "{bad}");
        }
    }

    #[test]
    fn grid_auto_repeat_and_fit_content_parse() {
        use super::TrackBreadth as B;
        use TrackSize as T;
        let list = tracks_of("100px repeat(auto-fit, minmax(10rem, 1fr)) 1fr").unwrap();
        assert_eq!(list.tracks, [T::Length(100.0, Unit::Px), T::Fraction(1.0)]);
        let auto = list.auto_repeat.unwrap();
        assert!(auto.fit);
        assert_eq!(auto.at, 1);
        assert_eq!(
            auto.tracks,
            [T::MinMax(B::Length(10.0, Unit::Rem), B::Fraction(1.0))]
        );
        assert!(
            !tracks_of("repeat(auto-fill, 50px 20%)")
                .unwrap()
                .auto_repeat
                .unwrap()
                .fit
        );
        // One auto repeat per list, with definite sizes only.
        for bad in [
            "repeat(auto-fill, 1px) repeat(auto-fit, 1px)",
            "repeat(auto-fill, auto)",
            "repeat(auto-fill, 1fr)",
            "repeat(auto-fill, minmax(min-content, 1fr))",
        ] {
            assert_eq!(tracks_of(bad), None, "{bad}");
        }
        assert_eq!(
            tracks_of("fit-content(200px) fit-content(20%)")
                .unwrap()
                .tracks,
            [
                T::FitContent(B::Length(200.0, Unit::Px)),
                T::FitContent(B::Length(20.0, Unit::Percent))
            ]
        );
        assert_eq!(tracks_of("fit-content(1fr)"), None);
    }

    #[test]
    fn grid_line_names_are_kept() {
        let list =
            tracks_of("[full-start a] 1fr [content-start] minmax(0, 48rem) [content-end] [x]")
                .unwrap();
        assert_eq!(list.tracks.len(), 2);
        let names: Vec<Vec<&str>> = list
            .names
            .iter()
            .map(|n| n.iter().map(String::as_str).collect())
            .collect();
        assert_eq!(
            names,
            [
                vec!["full-start", "a"],
                vec!["content-start"],
                vec!["content-end", "x"]
            ]
        );
        // Names inside `repeat()` repeat with the tracks.
        let list = tracks_of("repeat(2, [col] 1px)").unwrap();
        assert_eq!(
            list.names,
            [vec!["col".to_string()], vec!["col".to_string()], vec![]]
        );
        // A list without names keeps none.
        assert!(tracks_of("1px 2px").unwrap().names.is_empty());
        assert_eq!(tracks_of("[a 1px] 1fr"), None);
    }

    #[test]
    fn grid_tracks_take_calc_and_viewport_units() {
        use super::TrackBreadth as B;
        use TrackSize as T;
        let list = tracks_of("repeat(2, calc(50% - 16px)) calc(1px + 2px) 10vw").unwrap();
        assert_eq!(list.tracks.len(), 4);
        assert!(matches!(list.tracks[0], T::Calc(_)));
        assert_eq!(list.tracks[0], list.tracks[1]);
        assert_eq!(list.calcs.len(), 1);
        assert_eq!(list.tracks[2], T::Length(3.0, Unit::Px));
        assert_eq!(list.tracks[3], T::Length(10.0, Unit::Vw));
        let list = tracks_of("minmax(calc(10% + 1px), 1fr)").unwrap();
        assert!(matches!(
            list.tracks[0],
            T::MinMax(B::Calc(0), B::Fraction(_))
        ));
    }

    #[test]
    fn grid_template_shorthand_takes_repeat_and_names() {
        let sheet = parse(".g { grid-template: auto 1fr / [a] repeat(2, 1fr) [b]; }").unwrap();
        match decl(&sheet, "grid-template-columns") {
            Some(Value::TrackList(list)) => {
                assert_eq!(list.tracks, [TrackSize::Fraction(1.0); 2]);
                assert_eq!(list.names.len(), 3);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn text_shadow_none_parses() {
        // Was a parse drop (17 in the corpus, step 5r).
        assert_eq!(
            decls("text-shadow: none").get("text-shadow"),
            Some(&Value::Keyword("none".into()))
        );
        assert!(decls("text-shadow: none 1px 1px").is_empty());
    }

    // ---- compat round 4 step 5a: layout values ----

    #[test]
    fn two_value_gap_sets_row_and_column() {
        let d = decls("gap: 40px 20px");
        assert_eq!(
            (d["row-gap"].clone(), d["column-gap"].clone()),
            (px(40.0), px(20.0))
        );
        let d = decls("gap: 0 8%");
        assert_eq!(d["row-gap"], px(0.0));
        assert_eq!(d["column-gap"], Value::Length(8.0, Unit::Percent));
        // One value sets both; `normal` is a value; `grid-gap` (and the
        // per-axis legacy names) are Chrome's aliases.
        let d = decls("gap: 12px");
        assert_eq!(
            (d["row-gap"].clone(), d["column-gap"].clone()),
            (px(12.0), px(12.0))
        );
        assert_eq!(decls("gap: normal 4px")["row-gap"], kw("normal"));
        let d = decls("grid-gap: 80px 16px");
        assert_eq!(
            (d["row-gap"].clone(), d["column-gap"].clone()),
            (px(80.0), px(16.0))
        );
        assert_eq!(decls("grid-column-gap: 5px")["column-gap"], px(5.0));
        assert!(!decls("gap: 1px").contains_key("gap"));
        // Invalid: negative, three values, a bare number.
        for bad in ["gap: -1px", "gap: 1px 2px 3px", "gap: 4"] {
            assert!(decls(bad).is_empty(), "{bad}");
        }
    }

    #[test]
    fn two_value_overflow_sets_each_axis() {
        let d = decls("overflow: hidden auto");
        assert_eq!(
            (d["overflow-x"].clone(), d["overflow-y"].clone()),
            (kw("hidden"), kw("auto"))
        );
        let d = decls("overflow: clip");
        assert_eq!(
            (d["overflow-x"].clone(), d["overflow-y"].clone()),
            (kw("clip"), kw("clip"))
        );
        assert!(decls("overflow: hidden frob").is_empty());
        assert!(decls("overflow: auto auto auto").is_empty());
    }

    #[test]
    fn flex_flow_sets_direction_and_wrap() {
        let d = decls("flex-flow: column wrap");
        assert_eq!(
            (d["flex-direction"].clone(), d["flex-wrap"].clone()),
            (kw("column"), kw("wrap"))
        );
        // Either order; an omitted one is its initial value.
        let d = decls("flex-flow: wrap");
        assert_eq!(
            (d["flex-direction"].clone(), d["flex-wrap"].clone()),
            (kw("row"), kw("wrap"))
        );
        let d = decls("flex-flow: nowrap row-reverse");
        assert_eq!(d["flex-direction"], kw("row-reverse"));
        for bad in [
            "flex-flow: row column",
            "flex-flow: wrap nowrap",
            "flex-flow: up",
        ] {
            assert!(decls(bad).is_empty(), "{bad}");
        }
    }

    #[test]
    fn aspect_ratio_parses_ratios_and_auto() {
        assert_eq!(
            decls("aspect-ratio: 16 / 9")["aspect-ratio"],
            Value::Number(16.0 / 9.0)
        );
        assert_eq!(
            decls("aspect-ratio: 16/9")["aspect-ratio"],
            Value::Number(16.0 / 9.0)
        );
        assert_eq!(
            decls("aspect-ratio: 1.5")["aspect-ratio"],
            Value::Number(1.5)
        );
        assert_eq!(decls("aspect-ratio: auto")["aspect-ratio"], kw("auto"));
        assert_eq!(
            decls("aspect-ratio: auto 2/1")["aspect-ratio"],
            Value::Number(2.0)
        );
        // A 0 side is degenerate: `auto` (css-sizing-4 §5.1).
        assert_eq!(decls("aspect-ratio: 0 / 1")["aspect-ratio"], kw("auto"));
        for bad in [
            "aspect-ratio: -1",
            "aspect-ratio: 1 / 2 / 3",
            "aspect-ratio: 1px",
        ] {
            assert!(decls(bad).is_empty(), "{bad}");
        }
    }

    #[test]
    fn grid_line_pairs_take_negative_lines_names_and_four_value_areas() {
        let placement = |body: &str, name: &str| match &decls(body)[name] {
            Value::GridPlacement(p) => (p.start.clone(), p.end.clone()),
            other => panic!("{body}: {other:?}"),
        };
        assert_eq!(
            placement("grid-row: 2/-1", "grid-row"),
            (GridLine::Index(2), GridLine::Index(-1))
        );
        assert_eq!(
            placement("grid-row: header/footnote", "grid-row"),
            (
                GridLine::Named("header".into(), 1),
                GridLine::Named("footnote".into(), 1)
            )
        );
        // A lone name copies to the end; `2 a` is the 2nd line named `a`.
        assert_eq!(
            placement("grid-column: feature-list", "grid-column"),
            (
                GridLine::Named("feature-list".into(), 1),
                GridLine::Named("feature-list".into(), 1)
            )
        );
        assert_eq!(
            placement("grid-column: 2 a / span 3", "grid-column").0,
            GridLine::Named("a".into(), 2)
        );
        // `grid-area`: row-start / column-start / row-end / column-end.
        let d = decls("grid-area: 1/2/auto/-1");
        assert_eq!(d["grid-area"], kw("auto"));
        assert_eq!(
            placement("grid-area: 1/2/auto/-1", "grid-row"),
            (GridLine::Index(1), GridLine::Auto)
        );
        assert_eq!(
            placement("grid-area: 1/2/auto/-1", "grid-column"),
            (GridLine::Index(2), GridLine::Index(-1))
        );
        // Omitted lines: `auto` after a number, a copy after a name.
        assert_eq!(
            placement("grid-area: 1/1", "grid-row"),
            (GridLine::Index(1), GridLine::Auto)
        );
        assert_eq!(
            placement("grid-area: labels/1/labels/-1", "grid-row"),
            (
                GridLine::Named("labels".into(), 1),
                GridLine::Named("labels".into(), 1)
            )
        );
        // One name is also the area.
        assert_eq!(decls("grid-area: main")["grid-area"], kw("main"));
        assert_eq!(
            placement("grid-area: main", "grid-column"),
            (
                GridLine::Named("main".into(), 1),
                GridLine::Named("main".into(), 1)
            )
        );
        // Invalid: line 0, `span 0`, five lines, `span` alone.
        for bad in [
            "grid-row: 0",
            "grid-column: span 0",
            "grid-area: 1/2/3/4/5",
            "grid-row: span",
            "grid-row: auto 1",
        ] {
            assert!(decls(bad).is_empty(), "{bad}");
        }
    }

    // ---- compat round 4 step 5b: colours ----

    #[test]
    fn modern_rgb_with_slash_alpha_and_none() {
        let color = |v: &str| decls(&format!("color: {v}")).get("color").cloned();
        assert_eq!(color("rgb(241 245 249)"), Some(rgb(241, 245, 249)));
        assert_eq!(
            color("rgb(255 255 255 / 70%)"),
            Some(rgba(255, 255, 255, 179))
        );
        assert_eq!(color("rgb(0 0 0 / .5)"), Some(rgba(0, 0, 0, 128)));
        // `none` = 0, numbers and percentages mix in the modern syntax.
        assert_eq!(color("rgb(none 100% 0 / none)"), Some(rgba(0, 255, 0, 0)));
        // `rgba()` is the same function: either takes an alpha or not.
        assert_eq!(color("rgba(1 2 3)"), Some(rgb(1, 2, 3)));
        assert_eq!(color("rgb(0, 0, 0, 16%)"), Some(rgba(0, 0, 0, 41)));
        assert_eq!(
            color("rgba(245, 245, 247, .8)"),
            Some(rgba(245, 245, 247, 204))
        );
        // Clamped, rounded.
        assert_eq!(color("rgb(300 -5 127.5 / 2)"), Some(rgb(255, 0, 128)));
        for bad in [
            "rgb(1 2)",
            "rgb(1 2 3 4)",
            "rgb(1 2 3 / 4 5)",
            "rgb(1, 2 3)",
            "rgb(1 2 3, .5)",
            "rgb(1deg 2 3)",
        ] {
            assert_eq!(color(bad), None, "{bad}");
        }
    }

    #[test]
    fn comma_rgb_rejects_mixed_number_and_percent() {
        let color = |v: &str| decls(&format!("color: {v}")).get("color").cloned();
        assert_eq!(color("rgb(100%, 0%, 50%)"), Some(rgb(255, 0, 128)));
        assert_eq!(color("rgb(100%, 0, 50%)"), None);
        // `none` needs the space syntax.
        assert_eq!(color("rgb(none, 0, 0)"), None);
        // The alpha may be either kind.
        assert_eq!(color("rgba(10, 20, 30, 50%)"), Some(rgba(10, 20, 30, 128)));
    }

    #[test]
    fn hsl_both_syntaxes_and_hue_units() {
        let color = |v: &str| decls(&format!("color: {v}")).get("color").cloned();
        assert_eq!(color("hsla(0,0%,100%,.9)"), Some(rgba(255, 255, 255, 230)));
        assert_eq!(color("hsl(120, 100%, 50%)"), Some(rgb(0, 255, 0)));
        assert_eq!(
            color("hsl(240deg 100% 50% / 50%)"),
            Some(rgba(0, 0, 255, 128))
        );
        assert_eq!(color("hsl(0.5turn 100 25)"), Some(rgb(0, 128, 128)));
        assert_eq!(color("hsl(-120 100% 50%)"), Some(rgb(0, 0, 255)));
        assert_eq!(color("hsl(3.14159rad 100% 50%)"), Some(rgb(0, 255, 255)));
        // Legacy saturation/lightness must be percentages.
        assert_eq!(color("hsl(0, 100, 50)"), None);
        assert_eq!(color("hsl(10%, 100%, 50%)"), None);
        // `oklch()` and `color-mix()` stay unsupported (step 5b memo).
        assert_eq!(color("oklch(70% 0.1 200)"), None);
        assert_eq!(color("color-mix(in srgb, red, blue)"), None);
    }

    #[test]
    fn system_colors_resolve_to_light_values() {
        // Measured in Chrome's light theme (5b memo); any case.
        let d = decls(
            "color: CanvasText; background-color: buttonface; border-color: canvastext; \
             outline-color: GrayText",
        );
        assert_eq!(d["color"], rgb(0, 0, 0));
        assert_eq!(d["background-color"], rgb(239, 239, 239));
        assert_eq!(d["border-top-color"], rgb(0, 0, 0));
        assert_eq!(d["outline-color"], rgb(128, 128, 128));
        assert_eq!(decls("color: Highlight")["color"], rgba(128, 188, 254, 153));
        // In the colour slots of shorthands and dedicated parsers too.
        assert_eq!(
            decls("background: windowText")["background-color"],
            rgb(0, 0, 0)
        );
        assert_eq!(
            decls("border: 1px solid CanvasText")["border-top-color"],
            rgb(0, 0, 0)
        );
        assert!(matches!(
            decls("box-shadow: 0 0 1px Highlight")["box-shadow"],
            Value::BoxShadow(_)
        ));
        // Only where a colour goes: elsewhere the names are identifiers.
        assert_eq!(decls("grid-area: menu")["grid-area"], kw("menu"));
        assert_eq!(
            decls("transition-property: background")["transition-property"],
            kw("background")
        );
        // Every listed name parses, the table is sorted.
        for (name, _) in super::color::SYSTEM_COLORS {
            assert!(
                matches!(decls(&format!("color: {name}"))["color"], Value::Color(_)),
                "{name}"
            );
        }
        assert!(
            super::color::SYSTEM_COLORS
                .windows(2)
                .all(|w| w[0].0 < w[1].0)
        );
    }

    // ---- compat round 4 step 5c-1: `content` ----

    #[test]
    fn content_parses_strings_attr_counters_quotes_and_alt_text() {
        use super::{ContentItem, ContentValue};
        let content = |v: &str| decls(&format!("content: {v}")).get("content").cloned();
        let list = |items: Vec<ContentItem>, alt: Option<Vec<ContentItem>>| {
            Some(Value::Content(Box::new(ContentValue { items, alt })))
        };
        let text = |s: &str| ContentItem::Text(s.into());
        assert_eq!(
            content("\"\\f8ff\"/\"\""),
            list(vec![text("\u{f8ff}")], Some(vec![text("")]))
        );
        assert_eq!(
            content("attr(data-mw-footnote-number) '. '"),
            list(
                vec![
                    ContentItem::Attr("data-mw-footnote-number".into()),
                    text(". ")
                ],
                None
            )
        );
        assert_eq!(
            content("counter(li) \".\""),
            list(vec![ContentItem::Counter, text(".")], None)
        );
        assert_eq!(
            content("open-quote \"x\" close-quote"),
            list(
                vec![
                    ContentItem::Quote(true),
                    text("x"),
                    ContentItem::Quote(false)
                ],
                None
            )
        );
        // Compat round 5 4a: `url()` is an image item (both spellings).
        assert_eq!(
            content("url(a.png) 'x'"),
            list(vec![ContentItem::Image("a.png".into()), text("x")], None)
        );
        assert_eq!(
            content("url('b.svg')"),
            list(vec![ContentItem::Image("b.svg".into())], None)
        );
        assert_eq!(content("none"), Some(kw("none")));
        assert_eq!(content("normal"), Some(kw("normal")));
        for bad in [
            "content: frob",
            "content: \"a\" /",
            "content: / \"a\"",
            "content: \"a\" / counter(x)",
        ] {
            assert!(decls(bad).is_empty(), "{bad}");
        }
    }

    // ---- compat round 4 step 5c-2: `outline` ----

    #[test]
    fn outline_shorthand_sets_width_style_and_color() {
        let d = decls("outline: 1px solid #0000");
        assert_eq!(d["outline-width"], px(1.0));
        assert_eq!(d["outline-style"], kw("solid"));
        assert_eq!(d["outline-color"], rgba(0, 0, 0, 0));
        // Any order; omitted parts reset (medium / none / currentcolor).
        let d = decls("outline: dotted thin #fff");
        assert_eq!(
            (d["outline-width"].clone(), d["outline-style"].clone()),
            (px(1.0), kw("dotted"))
        );
        let d = decls("outline: 0 none");
        assert_eq!(d["outline-color"], kw("currentcolor"));
        let d = decls("outline: auto");
        assert_eq!(
            (d["outline-width"].clone(), d["outline-style"].clone()),
            (px(3.0), kw("auto"))
        );
        assert_eq!(
            decls("outline: 2px solid CanvasText")["outline-color"],
            rgb(0, 0, 0)
        );
        // `hidden` is a border style, not an outline one; one of each part.
        for bad in [
            "outline: hidden",
            "outline: 1px 2px",
            "outline: solid dashed",
            "outline: frob",
        ] {
            assert!(decls(bad).is_empty(), "{bad}");
        }
        // CSS-wide keywords reach each longhand.
        assert_eq!(decls("outline: inherit")["outline-style"], kw("inherit"));
    }

    // ---- compat round 4 step 5c-3: gradients and background layers ----

    #[test]
    fn gradients_take_angles_corners_length_stops_and_radial_preludes() {
        use super::{GradientCenter, GradientDirection, GradientKind, StopPosition};
        let gradient =
            |v: &str| match decls(&format!("background-image: {v}")).get("background-image") {
                Some(Value::Gradient(g)) => Some(g.clone()),
                _ => None,
            };
        let g = gradient("linear-gradient(180deg, rgba(0, 0, 0, 0.00) 50%, #000 100%)").unwrap();
        assert_eq!(
            g.kind,
            GradientKind::Linear(GradientDirection::Angle(180.0))
        );
        assert_eq!(g.stops[0].position, Some(StopPosition::Fraction(0.5)));
        let g = gradient("linear-gradient(0.25turn, #fff 0, red 20px)").unwrap();
        assert_eq!(g.kind, GradientKind::Linear(GradientDirection::Angle(90.0)));
        assert_eq!(g.stops[0].position, Some(StopPosition::Px(0.0)));
        assert_eq!(g.stops[1].position, Some(StopPosition::Px(20.0)));
        let g = gradient("linear-gradient(to top right, red, blue)").unwrap();
        assert_eq!(
            g.kind,
            GradientKind::Linear(GradientDirection::Corner {
                right: true,
                bottom: false
            })
        );
        // Two positions = two stops; a colour hint is accepted.
        let g = gradient("linear-gradient(red 10% 20%, 30%, blue)").unwrap();
        assert_eq!(g.stops.len(), 3);
        let g = gradient("radial-gradient(100% 33% at left bottom, red 0%, blue 100%)").unwrap();
        assert_eq!(
            g.kind,
            GradientKind::Radial {
                at: GradientCenter {
                    x: (0.0, 0.0),
                    y: (1.0, 0.0)
                }
            }
        );
        let g = gradient("radial-gradient(circle at 10px 25%, red, blue)").unwrap();
        assert_eq!(
            g.kind,
            GradientKind::Radial {
                at: GradientCenter {
                    x: (0.0, 10.0),
                    y: (0.25, 0.0)
                }
            }
        );
        assert!(gradient("radial-gradient(farthest-corner, red, blue)").is_some());
        // Chrome drops these too (old unprefixed syntax), and a bad unit.
        assert!(gradient("linear-gradient(top, red, blue)").is_none());
        assert!(gradient("linear-gradient(10px, red, blue)").is_none());
        assert!(gradient("linear-gradient(to top bottom, red, blue)").is_none());
    }

    #[test]
    fn background_layers_keep_the_top_image_and_the_final_colour() {
        let d = decls("background: linear-gradient(#34b75926,#2ea44f00),#2ea44f");
        assert!(matches!(d["background-image"], Value::Gradient(_)));
        assert_eq!(d["background-color"], rgb(0x2e, 0xa4, 0x4f));
        let d = decls(
            "background: url(\"t.svg\"), linear-gradient(transparent, transparent) no-repeat",
        );
        assert_eq!(d["background-image"], Value::ImageUrl("t.svg".into()));
        // A colour before the final layer: invalid.
        assert!(decls("background: red, url(a.png)").is_empty());
        let d = decls(
            "background-image: linear-gradient(#fdecff,#fbefff), linear-gradient(to right,#ffde00,#fff)",
        );
        assert!(matches!(d["background-image"], Value::Gradient(_)));
        assert_eq!(
            decls("background-image: none, url(b.png)")["background-image"],
            Value::ImageUrl("b.png".into())
        );
        assert!(decls("background-image: url(a.png), red").is_empty());
        assert_eq!(
            decls("background: currentColor")["background-color"],
            kw("currentcolor")
        );
    }

    // ---- compat round 4 step 5c-4: position values ----

    #[test]
    fn positions_take_keywords_in_either_order_and_edge_offsets() {
        let pct = |v: f32| Value::Length(v, Unit::Percent);
        let axes = |v: &str| {
            let d = decls(&format!("background-position: {v}"));
            (
                d.get("background-position-x").cloned(),
                d.get("background-position-y").cloned(),
            )
        };
        let some = |x: Value, y: Value| (Some(x), Some(y));
        assert_eq!(axes("top"), some(pct(50.0), pct(0.0)));
        assert_eq!(axes("right"), some(pct(100.0), pct(50.0)));
        assert_eq!(axes("10px"), some(px(10.0), pct(50.0)));
        assert_eq!(axes("top left"), some(pct(0.0), pct(0.0)));
        assert_eq!(axes("center bottom"), some(pct(50.0), pct(100.0)));
        assert_eq!(axes("-10px -20px"), some(px(-10.0), px(-20.0)));
        // Edge offsets: `right 8px` = calc(100% - 8px); `top 50%` = 50%.
        let (x, y) = axes("top 50% right 20px");
        assert_eq!(y, Some(pct(50.0)));
        assert!(matches!(x, Some(Value::Calc(_))), "{x:?}");
        let (x, y) = axes("right 8px center");
        assert!(matches!(x, Some(Value::Calc(_))));
        assert_eq!(y, Some(pct(50.0)));
        assert_eq!(axes("left 10px top 25%"), some(px(10.0), pct(25.0)));
        // A list keeps the first layer.
        assert_eq!(axes("left top, right bottom"), some(pct(0.0), pct(0.0)));
        for bad in [
            "top 10px",
            "left right",
            "10px left",
            "center 10px top",
            "top 1px bottom 2px",
            "a b",
        ] {
            assert_eq!(axes(bad), (None, None), "{bad}");
        }
        // In the shorthand too.
        let d = decls("background: url(a.png) no-repeat right 8px center / 4px");
        assert!(matches!(d["background-position-x"], Value::Calc(_)));
        // Parsed only (5c-4): validated, kept as text.
        assert_eq!(
            decls("object-position: center top")["object-position"],
            kw("center top")
        );
        assert_eq!(
            decls("transform-origin: top left")["transform-origin"],
            kw("top left")
        );
        assert_eq!(
            decls("transform-origin: 0 0 10px")["transform-origin"],
            kw("0 0 10px")
        );
        assert_eq!(
            decls("perspective-origin: 49% 50%")["perspective-origin"],
            kw("49% 50%")
        );
        assert!(
            decls("object-position: right 10px top").is_empty(),
            "3 values: background only"
        );
        assert!(decls("transform-origin: left 10px top 5px").is_empty());
        assert!(decls("transform-origin: 1px 2px 3%").is_empty());
    }
}
