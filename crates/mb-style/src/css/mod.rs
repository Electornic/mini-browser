// CSS support is now driven by Servo's `selectors` crate for selector
// parsing + matching, and by `cssparser` for the rest of the rule body.
// The selector AST is no longer ours — `Selector` is a thin newtype around
// `selectors::SelectorList<MiniBrowserSelectorImpl>` so callers can hold
// owned, parsed selector lists without dragging the generic parameter
// through every file.
pub mod calc;
pub mod class_reach;
mod color;
mod content;
mod counters;
mod declaration;
use declaration::parse_declaration_block;
pub use declaration::{MAX_VAR_NESTING, parse_property_value};
mod error;
mod font_face;
pub use font_face::{FontFace, FontFaceRule, FontFaceStyle, FontSource, is_data_url};
mod gradient;
mod grid;
pub mod hover_reach;
pub mod layer;
mod layout_values;
mod logical;
pub mod media;
mod parse;
mod position;
pub mod properties;
mod relative;
mod report;
pub mod rule_index;
mod selector;
mod shadow;
mod sheet;
mod shorthand;
use sheet::{SheetBuild, StylesheetHandler, collect_rules};
pub mod supports;
mod transform;

use content::parse_content;
pub use content::{ContentItem, ContentValue};
pub use counters::CounterChange;
use counters::{parse_counter_changes, parse_list_style_shorthand, parse_list_style_type};
use grid::{
    parse_grid_area, parse_grid_auto_flow, parse_grid_placement, parse_grid_template_areas,
    parse_grid_template_shorthand, parse_grid_track_list,
};
use layout_values::{
    parse_aspect_ratio, parse_flex_flow_shorthand, parse_gap_shorthand, parse_overflow_shorthand,
};
use parse::{is_parse_only, parse_clip, parse_font_family, parse_raw, parse_value};
pub use relative::{Relative, ShadowParts, StopParts};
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
    parse_inset_shorthand, parse_mask_position, parse_mask_repeat, parse_mask_shorthand,
    parse_outline_shorthand, parse_text_decoration,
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
    /// The `@font-face` rules that have a name, in source order.
    pub font_faces: Vec<FontFaceRule>,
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
    // `text-shadow` layers, the topmost first. Same shape as box-shadow
    // minus the spread. The blur radius is parsed but not applied to glyph
    // rendering yet; sharpness vs softness on glyphs needs a real blur
    // kernel. Shared (`Arc`): every text in the element inherits it.
    TextShadow(std::sync::Arc<[TextShadow]>),
    // A shadow or gradient whose lengths or colours the element decides
    // (`css::relative`). The style pass makes the plain one of it: none
    // reaches the styled tree.
    Relative(Box<Relative>),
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
    // Shared like the track lists.
    TemplateAreas(std::sync::Arc<Vec<Vec<Option<String>>>>),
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
    // `counter-reset`/`-increment`/`-set` (compat round 6 3c): the
    // counters and their numbers, in order (`none` is a `Keyword`).
    CounterChanges(Vec<CounterChange>),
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
    /// `calc(100% - 20px)`.
    Both {
        fraction: f32,
        px: f32,
    },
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
        font_faces: build.font_faces,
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

/// `cssparser` requires a custom error type; the toy parser converts everything
/// back into the legacy `ParseError` shape on the way out.
type CssError = ParseError;

#[cfg(test)]
mod tests;
