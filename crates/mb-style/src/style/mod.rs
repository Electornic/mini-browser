mod cascade;
mod counters;
mod defaults;
mod effects;
mod presentational;
mod property_map;
mod restyle;
mod shadow;
mod svg;
mod variables;

pub use effects::{PropertyEffect, is_inherited, property_effect};
pub use presentational::html_dimension;
pub use restyle::{KeptStyle, Restyle, restyle_tree, style_tree_kept, target_move_restyles};
pub use shadow::shadow_sheets_read_control_value;
pub use svg::InlineSvg;

use cascade::{
    PseudoHost, PseudoMatches, element_hashes, match_generated, resolve_generated, specified_values,
};
use variables::{CustomScope, VarMemo, resolve_var_references};

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use crate::{
    css::{
        Color, Stylesheet, TrackBreadth, TrackList, TrackSize, Unit, Value,
        calc::{Calc, Units},
        media::{self, MediaContext},
    },
    dom::{Document, NodeId, NodeType},
    dom_select::MatchingState,
};

pub use property_map::PropertyMap;

// Mirrors a real browser's user-agent default for fonts. Used as the baseline whenever
// no font-size is in scope (root with no font-size declaration, em/rem on the root, etc.).
const DEFAULT_FONT_SIZE: f32 = 16.0;

/// The largest magnitude a computed length, percentage or number can have —
/// Blink's `LayoutUnit` range (`INT_MAX / 64` ≈ 3.3e7 px). Page CSS can write
/// `1e39px` (f32 `inf` once parsed) or compound `font-size: 1000%` past f32;
/// the cascade saturates here so layout only ever adds finite values.
pub const MAX_CSS_LENGTH: f32 = 33_554_431.0;

// StyledNode mirrors the DOM tree but replaces raw attributes with resolved CSS properties.
//
// `node_id` is the back-reference into the arena that produced this tree —
// useful when callers (hit-testing, future mutation observers) need to find
// the underlying DOM node again. `node_type` is a snapshot taken at style
// time so layout/render can read tag and text without threading a `&Document`
// borrow through every helper. The snapshot is correct because style is
// always re-run against the current Document; layout/render never observe a
// post-mutation tree without a fresh styling pass.
#[derive(Debug, Clone, PartialEq)]
pub struct StyledNode {
    /// The node's own, shared by every copy of the tree and by the boxes laid
    /// out from it. Reads go through (`node.value(…)`); [`Self::own_mut`]
    /// writes.
    pub own: Arc<NodeStyle>,
    pub children: Vec<StyledNode>,
}

/// What is a styled node's own, without the nodes in it.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeStyle {
    pub node_id: NodeId,
    pub node_type: NodeType,
    pub specified_values: PropertyMap,
    /// `display: contents` elements this node was lifted through, innermost
    /// first — filled only by layout's flattening pass (compat round 4 3a,
    /// `layout::contents`), empty in the style pass's tree. Lets consumers
    /// of a layout box (link targets, the agent's rects) still find the
    /// box-less element: its `href`, its role's rect.
    pub contents_ancestors: Vec<NodeId>,
    /// `::before`/`::after` of this element: their text for accessible
    /// names (compat round 4 5c-1) and their boxes (compat round 5 4a).
    pub generated: Option<Box<GeneratedContent>>,
    /// `Some` on the nodes of a generated box (compat round 5 4a): the
    /// `::before`/`::after` box and its content children. They carry the
    /// host's `node_id` — hits, links and the agent go to the element —
    /// so tables keyed by node take this as part of the key (layout's
    /// inline size memo, the clip and scroll tables). Only layout's box
    /// tree (`layout::box_tree::prepare`) puts these nodes in a tree.
    pub pseudo: Option<PseudoPart>,
    /// An inline `<svg>`'s document (compat round 7 3e): its descendants
    /// are styled and serialized here instead of being `children` — the
    /// `<svg>` is one replaced box for layout, painted from this markup.
    pub svg: Option<Arc<InlineSvg>>,
}

impl std::ops::Deref for StyledNode {
    type Target = NodeStyle;

    fn deref(&self) -> &NodeStyle {
        &self.own
    }
}

impl From<NodeStyle> for StyledNode {
    /// A node with nothing in it.
    fn from(own: NodeStyle) -> Self {
        StyledNode {
            own: Arc::new(own),
            children: Vec::new(),
        }
    }
}

/// `::before` or `::after`, or the box around text that is right in a flex or
/// grid container (it has the id of the first node in it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Pseudo {
    Before,
    After,
    Text,
}

impl Pseudo {
    /// What a box of it has as its tag.
    pub fn tag(self) -> &'static str {
        match self {
            Pseudo::Before => "::before",
            Pseudo::After => "::after",
            Pseudo::Text => "::text",
        }
    }
}

/// One node of a generated box (compat round 5 4a): `item` 0 is the
/// pseudo-element's own box, `n` its `n`-th child (a text run or an
/// image of its `content`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PseudoPart {
    pub pseudo: Pseudo,
    pub item: u16,
}

/// An element's generated content (5c-1): the text a name reads, and
/// (compat round 5 4a) the boxes layout inserts as its first and last
/// child. A hidden pseudo-element (`visibility: hidden`) has a box but no
/// name text; `display: none` or no `content` has neither.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GeneratedContent {
    pub before: Option<GeneratedText>,
    pub after: Option<GeneratedText>,
    pub before_box: Option<StyledNode>,
    pub after_box: Option<StyledNode>,
    /// A list item's marker as text (compat round 6 3c, D6 A — `"1. "`,
    /// `"• "`): the observation reads it before the item's text. Nothing
    /// draws it, and it is no part of a name.
    pub marker: Option<String>,
}

impl GeneratedContent {
    /// Whether layout has a box to insert.
    pub fn has_boxes(&self) -> bool {
        self.before_box.is_some() || self.after_box.is_some()
    }
}

/// One pseudo-element's `content`: its text and, after `/`, the
/// alternative text a name reads instead.
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedText {
    pub text: String,
    pub alt: Option<String>,
}

impl StyledNode {
    /// The node's own, to change here alone: what other trees and boxes share
    /// is copied first.
    pub fn own_mut(&mut self) -> &mut NodeStyle {
        Arc::make_mut(&mut self.own)
    }
}

impl NodeStyle {
    /// A text node's own with another text: a part of it that has a box of
    /// its own (a line). (Not by [`Arc::make_mut`], which copies the whole text
    /// for each of its lines first.)
    pub fn with_text(&self, text: String) -> NodeStyle {
        NodeStyle {
            node_id: self.node_id,
            node_type: NodeType::Text(text),
            specified_values: self.specified_values.clone(),
            contents_ancestors: self.contents_ancestors.clone(),
            generated: self.generated.clone(),
            pseudo: self.pseudo,
            svg: self.svg.clone(),
        }
    }

    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn value(&self, name: &str) -> Option<&Value> {
        self.specified_values.get(name)
    }

    /// Computed `visibility` is `hidden` or `collapse` (compat round 4
    /// step 1a — inherited, so a text leaf answers for itself). The box
    /// keeps its space; paint, hit testing, links, Tab and the agent's
    /// observation and actions skip it. `collapse` on table rows/columns is
    /// approximated as `hidden`.
    pub fn visibility_hidden(&self) -> bool {
        matches!(self.value("visibility"), Some(Value::Keyword(k))
            if k.eq_ignore_ascii_case("hidden") || k.eq_ignore_ascii_case("collapse"))
    }

    /// Computed `pointer-events` is `none` (compat round 4 step 1b —
    /// inherited): the hit test passes through the box to what is under
    /// it; an `auto` descendant takes clicks again. HTML has only `auto`
    /// and `none`; the SVG values count as `auto`.
    pub fn pointer_events_none(&self) -> bool {
        matches!(self.value("pointer-events"), Some(Value::Keyword(k)) if k.eq_ignore_ascii_case("none"))
    }

    /// Inside an `inert` subtree (HTML §6.3; Blink keeps this as a computed
    /// style bit too). Painted as usual, but not hit-testable (as if
    /// `pointer-events: none`), not focusable, and not offered to the agent.
    pub fn inert(&self) -> bool {
        self.specified_values.contains_key(INERT_FLAG)
    }

    /// A node of a `::before`/`::after` box (compat round 5 4a) — not one
    /// of the element's own boxes: element geometry (JS rects, the agent's
    /// rects) skips it; paint, hits and links take it as the host's. (Nor the
    /// box around a text in a flex container: that is where the text is.)
    pub fn is_generated(&self) -> bool {
        self.pseudo.is_some() && !self.is_around_a_text()
    }

    /// The anonymous box around a text in a flex or grid container: it has the
    /// text's id, but where a script finds the text is the text's own box.
    pub fn is_around_a_text(&self) -> bool {
        self.pseudo.is_some_and(|part| part.pseudo == Pseudo::Text)
    }

    /// What an anonymous box around this node has of its values: those that
    /// come from its parent (`inert` does, though CSS doesn't inherit it).
    pub fn values_from_its_parent(&self) -> PropertyMap {
        let mut values = PropertyMap::new();
        for (name, value) in self.specified_values.iter() {
            if is_inherited(name) || name == INERT_FLAG {
                values.insert(name.clone(), value.clone());
            }
        }
        values
    }
}

/// The internal computed-value key behind [`StyledNode::inert`]. Set from
/// the `inert` attribute and inherited by the style pass itself — never by
/// a declaration (an author `-internal-inert` is dropped) and not in
/// `INHERITED_PROPERTIES`, so `all`/`unset` can't clear it.
const INERT_FLAG: &str = "-internal-inert";

/// User-facing interaction state passed into `style_tree_with_state`. Each field is the
/// node under that interaction, or `None` if the state is not active.
/// NodeIds, not child-index paths (compat round 6 4a): a node inside a
/// shadow tree has no path from the document root. [`node_at_path`] turns
/// a path into one for callers that think in paths (tests, probes).
#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
pub struct InteractionState {
    pub hover: Option<NodeId>,
    pub focus: Option<NodeId>,
    pub active: Option<NodeId>,
    /// The focus got there by keyboard (`:focus-visible`, compat round 3
    /// step 4b — `BrowserState` records the cause of each focus move).
    pub focus_visible: bool,
}

pub fn style_tree(document: &Document, root: NodeId, stylesheets: &[Stylesheet]) -> StyledNode {
    // Most callers do not care about interaction state — they get a "nothing engaged" tree,
    // with `@media` evaluated for the agent's default 1280×800 viewport.
    style_tree_with_state(
        document,
        root,
        stylesheets,
        InteractionState::default(),
        &MediaContext::default(),
    )
}

/// Backward-compatible convenience: same as `style_tree_with_state` with only the
/// hovered path filled in — a child-index path from `root` ([`node_at_path`]).
/// New callers should reach for `style_tree_with_state` directly.
pub fn style_tree_with_hover(
    document: &Document,
    root: NodeId,
    stylesheets: &[Stylesheet],
    hovered_path: Option<&[usize]>,
) -> StyledNode {
    style_tree_with_state(
        document,
        root,
        stylesheets,
        InteractionState {
            hover: hovered_path.and_then(|p| node_at_path(document, root, p)),
            ..Default::default()
        },
        &MediaContext::default(),
    )
}

/// Build the styled tree given a complete picture of interaction state. Each path slice
/// identifies the node under that interaction; matching uses CSS-spec semantics —
/// :hover and :active propagate to ancestors of the deepest engaged node, while :focus
/// only matches the focused node itself.
///
/// `media` is the viewport `@media` blocks are evaluated against — once,
/// here, for the whole pass (docs/compat-round3.md 2.1), never per node.
pub fn style_tree_with_state(
    document: &Document,
    root: NodeId,
    stylesheets: &[Stylesheet],
    state: InteractionState,
    media: &MediaContext,
) -> StyledNode {
    style_pass(document, root, stylesheets, state, media, None).0
}

/// [`style_tree_with_state`] plus whether the pass read the viewport
/// height (a `vh`/`vmin`/`vmax` length, step 5a) — the browser's view
/// cache then keys on the height (`@media` covers the rest).
pub fn style_tree_reading_viewport(
    document: &Document,
    root: NodeId,
    stylesheets: &[Stylesheet],
    state: InteractionState,
    media: &MediaContext,
) -> (StyledNode, bool) {
    style_pass(document, root, stylesheets, state, media, None)
}

/// What one style pass found at computed-value time — for the compat
/// probe only (docs/compat-round3.md 1단계 "probe 변경"); the browser never
/// asks for it. Entries are [`declaration_key`]s of the *declared* value,
/// so the probe can count the stylesheet declarations they came from.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StyleReport {
    /// Declarations that were invalid at computed-value time on at least
    /// one node: a `var()` that didn't resolve (undefined with no
    /// fallback, or a cycle).
    pub iacvt: BTreeSet<String>,
    /// Declarations whose `var()` substitution left a `Keyword` the
    /// property's value kind doesn't accept (`width: var(--w)` with
    /// `--w: 100vw`) — the computed-time twin of the parse-time keyword
    /// fallback count.
    pub var_keyword_fallback: BTreeSet<String>,
    /// For entries of either set whose substitution succeeded but whose
    /// re-parse failed or was rejected: the substituted text (the first
    /// node's), so the probe can tell what the parser didn't read — a
    /// `calc()` inside a custom property (step 5 P).
    pub reparsed_text: BTreeMap<String, String>,
    /// For IACVT entries: the `var()` names the substitution looked up and
    /// found nothing for (undefined, or guaranteed-invalid — a cycle) on
    /// the first node it failed at. The probe calls the declaration
    /// browser-too when the page declares none of them (step 5r).
    pub missing_vars: BTreeMap<String, BTreeSet<String>>,
}

/// The identity [`StyleReport`] records a declaration under: property name
/// plus the declared (unsubstituted) value. Two identical declarations in
/// different rules share a key — the probe counts every sheet occurrence of
/// a reported key.
pub fn declaration_key(name: &str, value: &Value) -> String {
    match value {
        // A shorthand's value sits on each of its longhands (step 1c): one
        // key for all of them, so it counts as the one declaration it was.
        Value::Unparsed {
            shorthand: Some(shorthand),
            raw,
        } => format!("{shorthand}: {raw:?}"),
        Value::Unparsed {
            shorthand: None,
            raw,
        } => format!("{name}: {raw:?}"),
        _ => format!("{name}: {value:?}"),
    }
}

/// [`style_tree_with_state`] plus the pass's [`StyleReport`]. Same styled
/// tree; only the bookkeeping differs.
pub fn style_tree_with_report(
    document: &Document,
    root: NodeId,
    stylesheets: &[Stylesheet],
    state: InteractionState,
    media: &MediaContext,
) -> (StyledNode, StyleReport) {
    let report = RefCell::new(StyleReport::default());
    let (styled, _) = style_pass(document, root, stylesheets, state, media, Some(&report));
    (styled, report.into_inner())
}

fn style_pass(
    document: &Document,
    root: NodeId,
    stylesheets: &[Stylesheet],
    state: InteractionState,
    media: &MediaContext,
    report: Option<&RefCell<StyleReport>>,
) -> (StyledNode, bool) {
    let setup = PassSetup {
        document,
        root,
        stylesheets,
        state,
        media,
        report,
    };
    setup.run(
        HashSet::new(),
        None,
        |cascade, matching_state, root_font_size| {
            let styled = style_tree_inner(
                document,
                root,
                cascade,
                None,
                &Rc::new(CustomScope::default()),
                root_font_size,
                matching_state,
            );
            (styled, cascade.viewport.read_height())
        },
    )
}

/// What a style pass starts from.
#[derive(Clone, Copy)]
struct PassSetup<'a> {
    document: &'a Document,
    root: NodeId,
    stylesheets: &'a [Stylesheet],
    state: InteractionState,
    media: &'a MediaContext,
    report: Option<&'a RefCell<StyleReport>>,
}

impl PassSetup<'_> {
    /// `pass` with this pass's cascade, matching state and root font size.
    /// `readers` are the nodes known to read the viewport height before it
    /// starts (a partial pass's kept ones); `scopes`, when given, is what
    /// [`Cascade::scopes`] starts from and fills.
    fn run<R>(
        self,
        readers: HashSet<NodeId>,
        scopes: Option<HashMap<NodeId, Rc<CustomScope>>>,
        pass: impl FnOnce(&Cascade<'_>, &MatchingState, f32) -> R,
    ) -> R {
        let PassSetup {
            document,
            root,
            stylesheets,
            state,
            media,
            report,
        } = self;
        let media_results: Vec<Vec<bool>> = stylesheets
            .iter()
            .map(|sheet| media::evaluate_blocks(&sheet.media, media))
            .collect();
        // One document-wide layer order across the sheets (step 2.2), once per
        // pass like the media results.
        let layer_ranks = crate::css::layer::document_layer_ranks(stylesheets);
        let var_memo = RefCell::new(VarMemo::new());
        let cascade = Cascade {
            stylesheets,
            media: &media_results,
            layer_ranks: &layer_ranks,
            report,
            var_memo: &var_memo,
            viewport: Viewport::new(media, readers),
            ancestor_filter: RefCell::new(root_ancestor_filter(document, root)),
            selector_caches: RefCell::default(),
            counters: RefCell::new(counters::CounterState::default()),
            media_context: media,
            shadow_scopes: RefCell::new(HashMap::new()),
            flat_depth: Cell::new(0),
            svg_ids: RefCell::new(svg::IdIndex::default()),
            scopes: scopes.map(RefCell::new),
        };
        let matching_state = MatchingState {
            hover: state.hover,
            focus: state.focus,
            active: state.active,
            focus_visible: state.focus_visible,
        };
        // The root font-size feeds rem resolution for every descendant. Compute it up front,
        // the way the root's own pass does (`var()` and all, but nothing besides it).
        let mut raw_root = specified_values(document, root, &cascade, &matching_state);
        // Its custom properties only for a `var()` in it: a design system puts
        // hundreds on `:root`, and every pass — one for a single node too —
        // comes through here.
        let reads_custom = matches!(raw_root.get("font-size"), Some(Value::Unparsed { .. }));
        raw_root.retain(|name, _| name == "font-size" || reads_custom && name.starts_with("--"));
        let scope = Rc::new(CustomScope::default());
        let (values, _) = computed_values(raw_root, None, &scope, DEFAULT_FONT_SIZE, &cascade);
        let root_font_size = match values.get("font-size") {
            Some(Value::Length(px, Unit::Px)) => *px,
            _ => DEFAULT_FONT_SIZE,
        };
        pass(&cascade, &matching_state, root_font_size)
    }
}

/// 1vw / 1vh of the page viewport in px, and whether the pass used the
/// height (step 5a).
pub(super) struct Viewport {
    vw: f32,
    vh: f32,
    /// The node whose values (or `::before`/`::after`) are being computed.
    current: Cell<Option<NodeId>>,
    /// The nodes whose values read the height (compat round 8 3단계: a
    /// partial pass keeps the others' and drops those it computes again).
    readers: RefCell<HashSet<NodeId>>,
    unattributed: Cell<bool>,
}

impl Viewport {
    pub(super) fn new(media: &MediaContext, readers: HashSet<NodeId>) -> Self {
        Viewport {
            vw: media.viewport_width / 100.0,
            vh: media.viewport_height / 100.0,
            current: Cell::new(None),
            readers: RefCell::new(readers),
            unattributed: Cell::new(false),
        }
    }

    /// `node`'s values are computed from here on: what it read before
    /// no longer counts.
    pub(super) fn start_node(&self, node: NodeId) {
        self.current.set(Some(node));
        self.readers.borrow_mut().remove(&node);
    }

    /// Back to `node` (its `::after`, after its children).
    pub(super) fn resume_node(&self, node: NodeId) {
        self.current.set(Some(node));
    }

    fn note_height_read(&self) {
        if let Some(node) = self.current.get() {
            self.readers.borrow_mut().insert(node);
        } else {
            // Read outside any node (none today): never dropped.
            self.unattributed.set(true);
        }
    }

    /// Whether some node's values read the height.
    pub(super) fn read_height(&self) -> bool {
        self.unattributed.get() || !self.readers.borrow().is_empty()
    }

    /// A viewport-unit length in px (`None` for other units).
    fn px(&self, value: f32, unit: Unit) -> Option<f32> {
        let px = match unit {
            Unit::Vw => value * self.vw,
            Unit::Vh => value * self.vh,
            Unit::Vmin => value * self.vw.min(self.vh),
            Unit::Vmax => value * self.vw.max(self.vh),
            _ => return None,
        };
        if unit != Unit::Vw {
            self.note_height_read();
        }
        Some(px)
    }

    fn units(&self, em: f32, rem: f32) -> Units {
        Units {
            em,
            rem,
            vw: self.vw,
            vh: self.vh,
        }
    }

    /// `calc` with its font and viewport units folded (`em` = `em`).
    fn resolve(&self, calc: &Calc, em: f32, rem: f32) -> Calc {
        if calc.uses_viewport_height() {
            self.note_height_read();
        }
        calc.resolve(&self.units(em, rem))
    }
}

/// The author sheets of one style pass plus which of their `@media` blocks
/// match (`media[sheet][block.index]`) and their layers' document-wide
/// ranks (`layer_ranks[sheet][layer]`).
pub(super) struct Cascade<'a> {
    pub stylesheets: &'a [Stylesheet],
    pub media: &'a [Vec<bool>],
    pub layer_ranks: &'a [Vec<u32>],
    /// Only the probe's pass collects one (`style_tree_with_report`).
    pub report: Option<&'a RefCell<StyleReport>>,
    /// `var()` re-parse results for this pass (step 1c).
    pub var_memo: &'a RefCell<VarMemo>,
    /// What viewport units resolve against (step 5a).
    pub viewport: Viewport,
    /// Hashes of the element ancestors of the node being styled (5c-1):
    /// the element cascade (compat round 6 3b) and the generated-content
    /// pass fast-reject selectors with it. Starts with the pass root's own
    /// ancestors ([`root_ancestor_filter`]).
    pub ancestor_filter: RefCell<selectors::bloom::BloomFilter>,
    /// What matching has worked out in this pass: each row's place under
    /// `:nth-child` from the one before it, what `:has()` found.
    pub selector_caches: RefCell<selectors::context::SelectorCaches>,
    /// The counters and list styles in scope at the node being styled
    /// (compat round 6 3c) — new for every pass: a pass over a node inside
    /// the tree (`getComputedStyle`) starts with none.
    pub counters: RefCell<counters::CounterState>,
    /// The viewport `@media` is evaluated against — shadow sheets
    /// (`shadow.rs`) evaluate theirs when first met.
    pub media_context: &'a MediaContext,
    /// Each shadow root's sheets met so far this pass (`None` = it has no
    /// `<style>`), compat round 6 4a.
    pub(super) shadow_scopes: RefCell<HashMap<NodeId, Option<Rc<shadow::ShadowSheets>>>>,
    /// Flat-tree depth of the node being styled below the pass root
    /// (`MAX_FLAT_DEPTH`).
    pub flat_depth: Cell<usize>,
    /// The document's ids, for inline `<svg>` references to elements
    /// outside the `<svg>` (compat round 7 3e) — built on first use.
    pub(crate) svg_ids: RefCell<svg::IdIndex>,
    /// Filled when the pass is kept for the next (compat round 8 3단계):
    /// each node whose custom-property scope isn't its parent's.
    scopes: Option<RefCell<HashMap<NodeId, Rc<CustomScope>>>>,
}

impl Cascade<'_> {
    /// Whether matching may use [`Cascade::ancestor_filter`] — always, but
    /// tests turn it off to check it changes no result.
    pub(super) fn bloom(&self) -> bool {
        #[cfg(test)]
        {
            !tests::BLOOM_OFF.with(std::cell::Cell::get)
        }
        #[cfg(not(test))]
        {
            true
        }
    }
}

/// The filter a pass over `root` starts from: the hashes of `root`'s
/// element ancestors (compat round 6 3b). A pass over a document root
/// starts empty; one over a node inside the tree must not — its selectors
/// can need those ancestors (`.page p` styled from the `<p>`), and an
/// empty filter would wrongly reject them. Its flat-tree ancestors (4a:
/// the style walk's — a superset of what any selector can step to: DOM
/// parents, the slot, the host), up to the first non-element.
fn root_ancestor_filter(document: &Document, root: NodeId) -> selectors::bloom::BloomFilter {
    let mut filter = selectors::bloom::BloomFilter::new();
    let mut parent = document.flat_parent(root);
    let mut steps = 0;
    while let Some(id) = parent {
        let Some(node) = document.get(id) else {
            break;
        };
        if !matches!(node.node_type, NodeType::Element(_)) {
            break;
        }
        for hash in element_hashes(document, id) {
            filter.insert_hash(hash);
        }
        steps += 1;
        if steps > crate::dom::MAX_FLAT_DEPTH {
            break;
        }
        parent = document.flat_parent(id);
    }
    filter
}

/// Walk a `Vec<usize>` child-index path starting from `root` (rather than
/// the document's first root, which is what `Document::resolve_path`
/// does) — for callers that name an [`InteractionState`] node by path:
/// the empty path means `root` itself, `[0]` means `root`'s first child,
/// etc. DOM children; a path never enters a shadow tree.
pub fn node_at_path(document: &Document, root: NodeId, path: &[usize]) -> Option<NodeId> {
    let mut current = root;
    for idx in path {
        let node = document.get(current)?;
        current = *node.children.get(*idx)?;
    }
    Some(current)
}

fn style_tree_inner(
    document: &Document,
    node_id: NodeId,
    cascade: &Cascade<'_>,
    parent_values: Option<&PropertyMap>,
    parent_custom: &Rc<CustomScope>,
    root_font_size: f32,
    state: &MatchingState,
) -> StyledNode {
    style_node(
        document,
        node_id,
        cascade,
        parent_values,
        parent_custom,
        root_font_size,
        state,
        Own::Match,
        &mut |child_id, values, custom| {
            style_tree_inner(
                document,
                child_id,
                cascade,
                Some(values),
                custom,
                root_font_size,
                state,
            )
        },
    )
}

/// Where [`style_node`] takes a node's own values from.
enum Own {
    /// The cascade: match the rules, compute the values.
    Match,
    /// The last pass's (compat round 8 3단계 — `restyle.rs`): nothing it
    /// reads moved. Its `::before`/`::after` are kept too; only the list
    /// marker is taken again, from this pass's counters.
    Kept {
        node_type: NodeType,
        values: PropertyMap,
        custom: Rc<CustomScope>,
        generated: Option<Box<GeneratedContent>>,
        /// Keep its list marker too: the pass doesn't run the counters
        /// that would give it, as it skips the lists around (compat round 9
        /// 1c).
        keep_marker: bool,
    },
}

/// One node of a style pass: its own values ([`Own`]), counters,
/// generated content and Bloom-filter bookkeeping around `child` — which
/// styles each flat-tree child (non-comment) under this node's values and
/// custom-property scope.
///
/// The pass recurses through here once per tree level, so the work before
/// and after the children lives in [`open_node`] and [`close_node`], which
/// keep their state on the heap: a debug build's frames for this function
/// stay small however deep the tree (the parser allows 256 levels, on a
/// 2 MiB test thread).
#[allow(clippy::too_many_arguments)]
fn style_node(
    document: &Document,
    node_id: NodeId,
    cascade: &Cascade<'_>,
    parent_values: Option<&PropertyMap>,
    parent_custom: &Rc<CustomScope>,
    root_font_size: f32,
    state: &MatchingState,
    own: Own,
    child: &mut dyn FnMut(NodeId, &PropertyMap, &Rc<CustomScope>) -> StyledNode,
) -> StyledNode {
    let open = open_node(
        document,
        node_id,
        cascade,
        parent_values,
        parent_custom,
        root_font_size,
        state,
        own,
    );
    let children = style_children(document, node_id, cascade, &open, child);
    close_node(
        document,
        node_id,
        cascade,
        parent_values,
        root_font_size,
        open,
        children,
    )
}

/// What [`open_node`] leaves for the children and [`close_node`].
struct Opened<'c> {
    values: PropertyMap,
    custom: Rc<CustomScope>,
    kept: Option<(NodeType, Option<Box<GeneratedContent>>, bool)>,
    entered: counters::Entered,
    marker: Option<String>,
    pseudo: Option<PseudoMatches<'c>>,
    before: Option<GeneratedText>,
    before_box: Option<StyledNode>,
    hashes: Vec<u32>,
}

/// A node's own values, its counters on the way in, `::before`, and its
/// hashes into the Bloom filter.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn open_node<'c>(
    document: &Document,
    node_id: NodeId,
    cascade: &Cascade<'c>,
    parent_values: Option<&PropertyMap>,
    parent_custom: &Rc<CustomScope>,
    root_font_size: f32,
    state: &MatchingState,
    own: Own,
) -> Box<Opened<'c>> {
    // The selectors crate walks the live DOM via the `Element` trait
    // implementation in `dom_select.rs`, so we no longer need to thread an
    // explicit ancestor chain through the recursion.
    // Arena invariant: children lists only hold live ids — every removal
    // path (remove_child, replace_with_text, innerHTML, replace_child)
    // detaches first; only innerHTML then tombstones. The root comes from
    // the caller.
    let node_data = document
        .get(node_id)
        .expect("style_tree_inner called with invalid NodeId");
    let (specified_values, custom, kept) = match own {
        Own::Match => {
            cascade.viewport.start_node(node_id);
            let cascaded = specified_values(document, node_id, cascade, state);
            let declared_paint = match &node_data.node_type {
                NodeType::Element(element) => svg::declared_paint(element, &cascaded),
                _ => None,
            };
            let (mut specified_values, custom) = computed_values(
                cascaded,
                parent_values,
                parent_custom,
                root_font_size,
                cascade,
            );
            specified_values.extend(declared_paint);
            // `inert` (step 1a): from the attribute or the parent, nothing else.
            specified_values.remove(INERT_FLAG);
            let own_inert = matches!(&node_data.node_type,
                NodeType::Element(element) if element.attributes.contains_key("inert"));
            if own_inert || parent_values.is_some_and(|values| values.contains_key(INERT_FLAG)) {
                specified_values.insert(INERT_FLAG.to_string(), Value::Keyword("inert".into()));
            }
            // A hidden input never has a box, whatever author CSS says: the HTML UA
            // sheet's only `!important` `display: none`. korea.kr's
            // `input { display: inline-block }` laid out a dozen of them at 200px,
            // and the header's menu shrank to make room.
            if matches!(&node_data.node_type, NodeType::Element(element) if defaults::is_hidden_input(element))
            {
                specified_values.insert("display".into(), Value::Keyword("none".into()));
            }
            (specified_values, custom, None)
        }
        Own::Kept {
            node_type,
            values,
            custom,
            generated,
            keep_marker,
        } => (values, custom, Some((node_type, generated, keep_marker))),
    };
    if let Some(scopes) = &cascade.scopes {
        let mut scopes = scopes.borrow_mut();
        if Rc::ptr_eq(&custom, parent_custom) {
            scopes.remove(&node_id);
        } else {
            scopes.insert(node_id, Rc::clone(&custom));
        }
    }
    // Counters (compat round 6 3c), in CSS Lists 3 order: the element's
    // own changes on the way in, then `::before` (its first child), the
    // children, `::after` (its last), and on the way out the counters its
    // children made go. `display: none` elements count nothing and
    // generate nothing (and have no box to name); their rules are matched
    // with the element's ancestors in the Bloom filter, before its own
    // hashes go in.
    let display_none =
        matches!(specified_values.get("display"), Some(Value::Keyword(k)) if k == "none");
    let (entered, marker) = cascade.counters.borrow_mut().enter(&counters::Entering {
        document,
        node_id,
        values: &specified_values,
        display_none,
    });
    let pseudo = if display_none || kept.is_some() {
        None
    } else {
        match_generated(document, node_id, cascade, state)
    };
    let (before, before_box) = pseudo.as_ref().map_or((None, None), |matches| {
        let host = PseudoHost {
            values: &specified_values,
            custom: &custom,
            root_font_size,
        };
        resolve_generated(document, node_id, matches, false, cascade, &host)
    });
    // This element is an ancestor of everything below it (Bloom filter);
    // taken out again after.
    let hashes = element_hashes(document, node_id);
    {
        let mut filter = cascade.ancestor_filter.borrow_mut();
        for &hash in &hashes {
            filter.insert_hash(hash);
        }
    }
    Box::new(Opened {
        values: specified_values,
        custom,
        kept,
        entered,
        marker,
        pseudo,
        before,
        before_box,
        hashes,
    })
}

/// The flat tree's children (4a: a host's shadow tree, a slot's assigned
/// nodes — down to `MAX_FLAT_DEPTH`), each styled by `child`.
#[inline(never)]
fn style_children(
    document: &Document,
    node_id: NodeId,
    cascade: &Cascade<'_>,
    open: &Opened<'_>,
    child: &mut dyn FnMut(NodeId, &PropertyMap, &Rc<CustomScope>) -> StyledNode,
) -> Vec<StyledNode> {
    // What stands between `<iframe>` and `</iframe>` is for browsers without
    // frames: its text never renders (HTML §4.8.5).
    if document
        .element_data(node_id)
        .is_some_and(|e| e.tag_name == "iframe")
    {
        return Vec::new();
    }
    let flat_children = document.flat_children(node_id);
    let too_deep = {
        let depth = cascade.flat_depth.get() + 1;
        cascade.flat_depth.set(depth);
        depth >= crate::dom::MAX_FLAT_DEPTH
    };
    let mut children = Vec::new();
    if !too_deep {
        for &child_id in flat_children.iter() {
            // Comments (round 6 1a) are tree nodes but never styled or laid
            // out — the styled tree, and everything built from it, has none.
            if !document.is_comment(child_id) {
                children.push(child(child_id, &open.values, &open.custom));
            }
        }
    }
    cascade.flat_depth.set(cascade.flat_depth.get() - 1);
    children
}

/// The Bloom filter back, `::after`, the counters on the way out, and the
/// node.
#[inline(never)]
fn close_node(
    document: &Document,
    node_id: NodeId,
    cascade: &Cascade<'_>,
    parent_values: Option<&PropertyMap>,
    root_font_size: f32,
    open: Box<Opened<'_>>,
    children: Vec<StyledNode>,
) -> StyledNode {
    let Opened {
        values: specified_values,
        custom,
        kept,
        entered,
        marker,
        pseudo,
        before,
        before_box,
        hashes,
    } = *open;
    {
        let mut filter = cascade.ancestor_filter.borrow_mut();
        for &hash in &hashes {
            filter.remove_hash(hash);
        }
    }
    let node_data = document
        .get(node_id)
        .expect("style_tree_inner called with invalid NodeId");
    // An inline `<svg>` is replaced content (follow-up F1): its
    // `<title>`/`<text>`/shapes must not lay out as page boxes — layout
    // sizes the `<svg>` box from its attributes. Its descendants are still
    // styled (page CSS reaches `path`, `g` …), then serialized into the
    // node's markup instead of its children (compat round 7 3e).
    let is_svg = matches!(&node_data.node_type,
        NodeType::Element(element) if element.tag_name == "svg");
    // So is a `<canvas>`: its children are fallback content for a browser
    // that can't draw, never boxes here.
    let is_canvas = matches!(&node_data.node_type,
        NodeType::Element(element) if element.tag_name == "canvas");
    if pseudo.is_some() {
        // `::after` reads the viewport for this node too.
        cascade.viewport.resume_node(node_id);
    }
    let (after, after_box) = pseudo.as_ref().map_or((None, None), |matches| {
        let host = PseudoHost {
            values: &specified_values,
            custom: &custom,
            root_font_size,
        };
        resolve_generated(document, node_id, matches, true, cascade, &host)
    });
    cascade.counters.borrow_mut().leave(entered);
    let (node_type, generated) = match kept {
        Some((node_type, kept_generated, keep_marker)) => {
            let mut generated = kept_generated.map(|g| *g).unwrap_or_default();
            if !keep_marker {
                generated.marker = marker;
            }
            (node_type, generated)
        }
        None => (
            node_data.node_type.clone(),
            GeneratedContent {
                before,
                after,
                before_box,
                after_box,
                marker,
            },
        ),
    };
    let generated = (generated.before.is_some()
        || generated.after.is_some()
        || generated.has_boxes()
        || generated.marker.is_some())
    .then(|| Box::new(generated));
    let mut node = StyledNode::from(NodeStyle {
        node_id,
        node_type,
        specified_values,
        contents_ancestors: Vec::new(),
        generated,
        pseudo: None,
        svg: None,
    });
    node.children = children;
    if is_svg {
        let svg = svg::serialize(
            &node,
            parent_values,
            document,
            &mut cascade.svg_ids.borrow_mut(),
        );
        node.own_mut().svg = svg.map(Arc::new);
    }
    if is_svg || is_canvas {
        node.children = Vec::new();
    }
    node
}

/// The UA `text-align` of a `<th>`, `center` unless
/// the parent has an alignment other than the initial one, which it
/// inherits (HTML rendering §15.3.8). Never leaves [`computed_values`].
const TH_ALIGN: &str = "-internal-th-center";

/// Computed values from one node's cascaded values (`cascaded` — custom
/// properties included): `var()`, CSS-wide keywords, inheritance,
/// `currentcolor`, border-style widths, overflow axes, then font, em/rem/
/// ch/pt, viewport units and `calc()` to px. Returns the values and the
/// node's custom-property scope. Elements and (compat round 5 4a) their
/// `::before`/`::after` boxes and those boxes' children all go through it.
fn computed_values(
    cascaded: PropertyMap,
    parent_values: Option<&PropertyMap>,
    parent_custom: &Rc<CustomScope>,
    root_font_size: f32,
    cascade: &Cascade<'_>,
) -> (PropertyMap, Rc<CustomScope>) {
    // Custom properties (`--*`) leave the property map: nothing downstream
    // reads them, they only feed `var()`. They inherit through a shared
    // scope chain instead of being copied into every node.
    let (own_custom, mut specified_values): (PropertyMap, PropertyMap) = cascaded
        .into_iter()
        .partition(|(name, _)| name.starts_with("--"));
    let custom = CustomScope::child(parent_custom, own_custom);

    // Resolve `var()` references against the `--*` declarations now in scope.
    // Done before the em/rem rewrite below so a custom property that holds
    // a length (e.g. `--gap: 1em`) goes through the same em/rem conversion
    // as if it had been written inline. Cycle-protected; unresolved
    // references with no fallback degrade to `Keyword("initial")`.
    resolve_var_references(
        &mut specified_values,
        &custom,
        cascade.var_memo,
        cascade.report,
    );

    // CSS-wide keywords (step 1b): `inherit` takes the parent's computed
    // value; `initial` drops the value (the consumer's default is the
    // initial value); `unset` — and `revert`/`revert-layer`, approximated
    // as `unset` (no UA-sheet rollback) — is `inherit` for an inherited
    // property and `initial` otherwise. After `var()`, so a substituted
    // keyword resolves too; before the inheritance copy below, which must
    // not refill an inherited property explicitly set to `initial`.
    let forced_initial = resolve_css_wide_keywords(&mut specified_values, parent_values);

    // Real browsers inherit many properties. Here we only inherit a few text-related ones
    // because they make documents readable without making the style system much more complex
    // (the list and why each is on it: `INHERITED_PROPERTIES`).
    // The parent's lookup first: most inherited properties (the SVG paint
    // ones — compat round 7 3e) are absent from most parents, and one miss
    // is cheaper than also asking the element's own map (per node × list).
    for &property in INHERITED_PROPERTIES {
        if let Some(value) = parent_values.and_then(|values| values.get(property))
            && !specified_values.contains_key(property)
            && !forced_initial.contains(&property)
        {
            specified_values.insert(property.to_string(), value.clone());
        }
    }

    if matches!(specified_values.get("text-align"), Some(Value::Keyword(k)) if k == TH_ALIGN) {
        let inherited = parent_values
            .and_then(|values| values.get("text-align"))
            .filter(|value| !matches!(value, Value::Keyword(k) if k == "start"));
        let value = inherited
            .cloned()
            .unwrap_or_else(|| Value::Keyword("center".into()));
        specified_values.insert("text-align".into(), value);
    }

    // `currentcolor` (follow-up F2) is the element's `color`; on `color`
    // itself it is the parent's. Resolved here, after inheritance, so
    // paint only ever sees colours (it understood the keyword for border
    // colours only).
    resolve_current_color(&mut specified_values, parent_values);

    // A side whose border style is `none`/`hidden` has a 0 border width
    // (CSS 2.1 §8.5.3) — `border: none`, or a `border-{side}` shorthand
    // that omitted the style (step 1b). Only an explicit style counts: UA
    // defaults and `border="1"` widths carry no style key and still paint.
    for side in ["top", "right", "bottom", "left"] {
        if matches!(
            specified_values.get(&format!("border-{side}-style")),
            Some(Value::Keyword(k)) if k == "none" || k == "hidden"
        ) {
            specified_values.insert(format!("border-{side}"), Value::Length(0.0, Unit::Px));
        }
    }
    resolve_overflow_axes(&mut specified_values);

    // Font-size is resolved first because every other em-based length on this node depends
    // on it. Parent font-size has already been resolved to Px during the parent's pass, so
    // looking it up here is a straightforward read.
    let parent_font_size = parent_values
        .and_then(|values| values.get("font-size"))
        .and_then(|value| match value {
            Value::Length(v, Unit::Px) => Some(*v),
            _ => None,
        })
        .unwrap_or(DEFAULT_FONT_SIZE);
    // (`rem` in the root's own is the initial size, not what it comes to.)
    let rem = parent_values.map_or(DEFAULT_FONT_SIZE, |_| root_font_size);
    let own_font_size = saturate(resolve_font_size(
        specified_values.get("font-size"),
        parent_font_size,
        rem,
        &cascade.viewport,
    ));
    // `line-height` (step 5a): a length calc is folded to px against the
    // element's own font — `%` included — so no `Calc` leaves the style
    // pass here; a unitless calc was already a `Number` (a factor that
    // inherits as such).
    // A percentage too: what descendants inherit is the length, not the share
    // of their own font size.
    let line_height = match specified_values.get("line-height") {
        Some(Value::Calc(calc)) => cascade
            .viewport
            .resolve(calc, own_font_size, root_font_size)
            .eval(own_font_size),
        Some(Value::Length(percent, Unit::Percent)) => percent / 100.0 * own_font_size,
        _ => f32::NAN,
    };
    if !line_height.is_nan() {
        let px = Value::Length(saturate(line_height), Unit::Px);
        specified_values.insert("line-height".into(), px);
    }

    // Replace own font-size with the resolved Px value so descendants see the cascaded
    // value, then resolve every other em/rem/ch to Px in place. Percent stays
    // untouched — it depends on layout-time containing-block dimensions.
    //
    // `ch` is the advance width of "0" in the element's font; spec asks for a
    // glyph metric, but the proportional fonts pages tend to use for body
    // copy hover around `font-size * 0.5`, which is what Chrome falls back to
    // for fonts that don't expose the metric. That approximation is enough
    // for `max-width: 65ch` style reading-width sizing to land within ~5% of
    // the spec value, which is what 5.2 actually targets.
    specified_values.insert("font-size".into(), Value::Length(own_font_size, Unit::Px));
    let own_color = match specified_values.get("color") {
        Some(Value::Color(color)) => *color,
        _ => Color::BLACK,
    };
    let ch_unit = own_font_size * 0.5;
    // 1pt = 1/72in, CSS pins 1in = 96px → 4/3 px.
    const PT_TO_PX: f32 = 4.0 / 3.0;
    for value in specified_values.values_mut() {
        match value {
            Value::Length(v, Unit::Em) => *value = Value::Length(*v * own_font_size, Unit::Px),
            Value::Length(v, Unit::Rem) => *value = Value::Length(*v * root_font_size, Unit::Px),
            Value::Length(v, Unit::Ch) => *value = Value::Length(*v * ch_unit, Unit::Px),
            Value::Length(v, Unit::Pt) => *value = Value::Length(*v * PT_TO_PX, Unit::Px),
            Value::Length(v, unit @ (Unit::Vw | Unit::Vh | Unit::Vmin | Unit::Vmax)) => {
                let px = cascade.viewport.px(*v, *unit).unwrap_or(0.0);
                *value = Value::Length(px, Unit::Px);
            }
            // Step 5a: font and viewport units folded; what is left is
            // `px + %` for layout, or a plain px length without a `%`.
            Value::Calc(calc) => {
                let resolved = cascade
                    .viewport
                    .resolve(calc, own_font_size, root_font_size);
                *value = if resolved.has_percent() {
                    Value::Calc(Box::new(resolved))
                } else {
                    Value::Length(saturate(resolved.eval(0.0)), Unit::Px)
                };
            }
            // Track lists (grid-template-columns/rows) can mix length tracks
            // with fr tracks; resolve em/rem/ch/pt inside Length tracks the same
            // way we resolve top-level lengths so layout only ever sees Px / %.
            // `background-size` lengths (step 1b): font-relative units to px.
            Value::BackgroundSize(crate::css::BackgroundSize::Size(width, height)) => {
                for axis in [width, height] {
                    if let crate::css::SizeAxis::Length(v, unit) = axis {
                        let px = match unit {
                            Unit::Em => Some(*v * own_font_size),
                            Unit::Rem => Some(*v * root_font_size),
                            Unit::Ch => Some(*v * ch_unit),
                            Unit::Pt => Some(*v * PT_TO_PX),
                            other => cascade.viewport.px(*v, *other),
                        };
                        if let Some(px) = px {
                            *axis = crate::css::SizeAxis::Length(saturate(px), Unit::Px);
                        }
                    }
                }
            }
            // Copy on write (`Arc`, step 5b): most lists are already px/fr.
            Value::TrackList(tracks) if track_list_needs_units(tracks) => {
                let viewport = &cascade.viewport;
                let to_px = |v: f32, unit: Unit| match unit {
                    Unit::Em => (v * own_font_size, Unit::Px),
                    Unit::Rem => (v * root_font_size, Unit::Px),
                    Unit::Ch => (v * ch_unit, Unit::Px),
                    Unit::Pt => (v * PT_TO_PX, Unit::Px),
                    other => match viewport.px(v, other) {
                        Some(px) => (px, Unit::Px),
                        None => (v, other),
                    },
                };
                let breadth_to_px = |breadth: &mut TrackBreadth| {
                    if let TrackBreadth::Length(v, unit) = *breadth {
                        let (v, unit) = to_px(v, unit);
                        *breadth = TrackBreadth::Length(v, unit);
                    }
                };
                let list = std::sync::Arc::make_mut(tracks);
                let auto = list
                    .auto_repeat
                    .iter_mut()
                    .flat_map(|a| a.tracks.iter_mut());
                for track in list.tracks.iter_mut().chain(auto) {
                    match track {
                        TrackSize::Length(v, unit) => {
                            let (v, unit) = to_px(*v, *unit);
                            *track = TrackSize::Length(v, unit);
                        }
                        TrackSize::MinMax(min, max) => {
                            breadth_to_px(min);
                            breadth_to_px(max);
                        }
                        TrackSize::FitContent(limit) => breadth_to_px(limit),
                        _ => {}
                    }
                }
                // Step 5b: a track calc keeps only `px + %` for layout.
                for calc in list.calcs.iter_mut() {
                    *calc = viewport.resolve(calc, own_font_size, root_font_size);
                }
            }
            Value::Relative(relative) => {
                *value = relative.resolve(own_color, &|calc| {
                    cascade
                        .viewport
                        .resolve(calc, own_font_size, root_font_size)
                });
            }
            _ => {}
        }
        saturate_value(value);
    }
    // (`border: calc(1px - 1em) solid`.)
    for side in ["border-top", "border-right", "border-bottom", "border-left"] {
        if let Some(Value::Length(width, _)) = specified_values.get_mut(side) {
            *width = width.max(0.0);
        }
    }

    (specified_values, custom)
}

/// The properties this engine inherits (CSS defines more; these are the
/// ones layout and paint read from a text leaf or rely on cascading down).
pub(super) const INHERITED_PROPERTIES: &[&str] = &[
    "color",
    "font-size",
    "text-align",
    "line-height",
    "text-shadow",
    // white-space inherits per CSS spec; the layout/render whitespace
    // collapse helper consults this on the text node, which is always a
    // child of an element — without inheritance the text wouldn't see
    // `<pre>`'s `white-space: pre` declaration.
    "white-space",
    // Layout asks a text whether its words may break.
    "overflow-wrap",
    "word-break",
    // Without it, the UA defaults that put `<pre>` / `<code>` / `<kbd>` /
    // `<samp>` / `<tt>` into a monospace family would never reach the text
    // child the renderer actually shapes.
    "font-family",
    // Same for font-weight: `<b>`, `<strong>`, `<th>`, headings are bold in
    // the UA defaults, but the renderer shapes the *text* child.
    "font-weight",
    // Compat round 4 step 1a: a `visibility: hidden` menu hides its links
    // and text; a `visible` descendant shows again. (`<col>`'s value never
    // reaches cells — they aren't its DOM children.)
    "visibility",
    // Step 1b: a `pointer-events: none` decoration's text and children
    // pass clicks through too.
    "pointer-events",
    // Compat round 7 3b: CSS inherits it — a block or inline-block inside
    // an indented container indents its own first line (Chrome too).
    "text-indent",
    // Compat round 7 3e: SVG paint inherits — `fill` on a button reaches
    // the icon `<svg>` in it, `fill` on the `<svg>` its paths (`style::svg`
    // writes what each element ends up with into the markup).
    "fill",
    "fill-opacity",
    "fill-rule",
    "stroke",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
    "stroke-width",
];

/// Replace `currentcolor` keywords with the computed `color` (see the call).
/// The computed `overflow-x`/`overflow-y` pair (CSS Overflow 3 §3.1, compat
/// round 4 step 5a): when one axis is neither `visible` nor `clip`, the
/// other's `visible` computes to `auto` and its `clip` to `hidden`. The
/// axes may come from different declarations, so this is a style-pass
/// step, not the shorthand parser's. An unset axis is `visible`. `overlay` is
/// another name for `auto`.
fn resolve_overflow_axes(values: &mut PropertyMap) {
    for name in ["overflow-x", "overflow-y"] {
        if matches!(values.get(name), Some(Value::Keyword(k)) if k.eq_ignore_ascii_case("overlay"))
        {
            values.insert(name.into(), Value::Keyword("auto".into()));
        }
    }
    let axis = |values: &PropertyMap, name: &str| match values.get(name) {
        Some(Value::Keyword(k)) => k.to_ascii_lowercase(),
        _ => "visible".to_string(),
    };
    let (x, y) = (axis(values, "overflow-x"), axis(values, "overflow-y"));
    let scrolls = |k: &str| !matches!(k, "visible" | "clip");
    fn fixed(k: &str) -> &str {
        match k {
            "visible" => "auto",
            "clip" => "hidden",
            other => other,
        }
    }
    if scrolls(&x) && !scrolls(&y) {
        values.insert("overflow-y".into(), Value::Keyword(fixed(&y).into()));
    } else if scrolls(&y) && !scrolls(&x) {
        values.insert("overflow-x".into(), Value::Keyword(fixed(&x).into()));
    }
}

fn resolve_current_color(values: &mut PropertyMap, parent_values: Option<&PropertyMap>) {
    let is_current = |v: &Value| matches!(v, Value::Keyword(k) if k == "currentcolor");
    if values.get("color").is_some_and(is_current) {
        match parent_values.and_then(|p| p.get("color")).cloned() {
            Some(parent) => {
                values.insert("color".into(), parent);
            }
            None => {
                values.remove("color");
            }
        }
    }
    let Some(own) = values.get("color").cloned() else {
        return;
    };
    for (name, value) in values.iter_mut() {
        if name != "color" && is_current(value) {
            *value = own.clone();
        }
    }
}

/// Resolve `inherit` / `initial` / `unset` / `revert` / `revert-layer` in
/// place (see the call site). Returns the inherited properties that became
/// `initial`, which the inheritance copy must leave alone.
fn resolve_css_wide_keywords(
    values: &mut PropertyMap,
    parent: Option<&PropertyMap>,
) -> Vec<&'static str> {
    let mut forced_initial = Vec::new();
    let keyworded: Vec<(String, String)> = values
        .iter()
        .filter_map(|(name, value)| match value {
            Value::Keyword(k)
                if crate::css::properties::CSS_WIDE_KEYWORDS.contains(&k.as_str()) =>
            {
                Some((name.clone(), k.clone()))
            }
            _ => None,
        })
        .collect();
    for (name, keyword) in keyworded {
        let inherited = INHERITED_PROPERTIES.iter().find(|p| **p == name).copied();
        let from_parent = keyword == "inherit" || (inherited.is_some() && keyword != "initial");
        match parent.and_then(|p| p.get(&name)).filter(|_| from_parent) {
            Some(value) => {
                values.insert(name, value.clone());
            }
            None => {
                values.remove(&name);
                if let (Some(property), false) = (inherited, from_parent) {
                    forced_initial.push(property);
                }
            }
        }
    }
    forced_initial
}

/// Clamp a computed number into the range layout can add up without
/// overflowing f32 (see [`MAX_CSS_LENGTH`]); NaN — which no parser should
/// produce — becomes 0.
fn saturate(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(-MAX_CSS_LENGTH, MAX_CSS_LENGTH)
    }
}

/// Saturate every number layout reads from a computed value: lengths and
/// percentages, bare numbers (`flex-grow`, `line-height`), grid track sizes.
/// Paint-only values (shadows, transforms, gradients) keep what they parsed.
fn saturate_value(value: &mut Value) {
    match value {
        Value::Length(v, _) | Value::Number(v) => *v = saturate(*v),
        Value::TrackList(tracks) if track_list_has_wild_numbers(tracks) => {
            let list = std::sync::Arc::make_mut(tracks);
            let saturate_breadth = |breadth: &mut TrackBreadth| {
                if let TrackBreadth::Length(v, _) | TrackBreadth::Fraction(v) = breadth {
                    *v = saturate(*v);
                }
            };
            let auto = list
                .auto_repeat
                .iter_mut()
                .flat_map(|a| a.tracks.iter_mut());
            for track in list.tracks.iter_mut().chain(auto) {
                match track {
                    TrackSize::Length(v, _) | TrackSize::Fraction(v) => *v = saturate(*v),
                    TrackSize::MinMax(min, max) => {
                        saturate_breadth(min);
                        saturate_breadth(max);
                    }
                    TrackSize::FitContent(limit) => saturate_breadth(limit),
                    TrackSize::Auto
                    | TrackSize::MinContent
                    | TrackSize::MaxContent
                    | TrackSize::Calc(_) => {}
                }
            }
        }
        _ => {}
    }
}

/// The tracks of a list, the auto repeat's included.
fn all_tracks(list: &TrackList) -> impl Iterator<Item = &TrackSize> {
    let auto: &[TrackSize] = list.auto_repeat.as_ref().map_or(&[], |a| &a.tracks);
    list.tracks.iter().chain(auto)
}

/// Whether the style pass must rewrite a track list: a calc, or a length
/// in a unit other than px / `%`.
fn track_list_needs_units(list: &TrackList) -> bool {
    let relative = |unit: &Unit| !matches!(unit, Unit::Px | Unit::Percent);
    let breadth = |b: &TrackBreadth| matches!(b, TrackBreadth::Length(_, unit) if relative(unit));
    !list.calcs.is_empty()
        || all_tracks(list).any(|track| match track {
            TrackSize::Length(_, unit) => relative(unit),
            TrackSize::MinMax(min, max) => breadth(min) || breadth(max),
            TrackSize::FitContent(limit) => breadth(limit),
            _ => false,
        })
}

/// Whether a track list holds a number [`saturate`] would change.
fn track_list_has_wild_numbers(list: &TrackList) -> bool {
    let wild = |v: f32| v.is_nan() || !(-MAX_CSS_LENGTH..=MAX_CSS_LENGTH).contains(&v);
    let breadth = |b: &TrackBreadth| matches!(b, TrackBreadth::Length(v, _) | TrackBreadth::Fraction(v) if wild(*v));
    all_tracks(list).any(|track| match track {
        TrackSize::Length(v, _) | TrackSize::Fraction(v) => wild(*v),
        TrackSize::MinMax(min, max) => breadth(min) || breadth(max),
        TrackSize::FitContent(limit) => breadth(limit),
        _ => false,
    })
}

/// `font-size: value` in px, for a font set outside the cascade (a canvas's):
/// `parent` and `root` are the sizes `em` and `rem` are of.
pub fn font_size_px(value: &Value, parent: f32, root: f32, media: &MediaContext) -> f32 {
    let viewport = Viewport::new(media, HashSet::new());
    resolve_font_size(Some(value), parent, root, &viewport)
}

fn resolve_font_size(
    raw: Option<&Value>,
    parent_font_size: f32,
    root_font_size: f32,
    viewport: &Viewport,
) -> f32 {
    match raw {
        // Step 5a: `em` and `%` are the parent's font size; folded to px
        // here — the font size is every descendant's `em` basis.
        Some(Value::Calc(calc)) => viewport
            .resolve(calc, parent_font_size, root_font_size)
            .eval(parent_font_size),
        Some(Value::Length(v, unit @ (Unit::Vw | Unit::Vh | Unit::Vmin | Unit::Vmax))) => {
            viewport.px(*v, *unit).unwrap_or(parent_font_size)
        }
        Some(Value::Length(v, Unit::Px)) => *v,
        Some(Value::Length(v, Unit::Em)) => *v * parent_font_size,
        Some(Value::Length(v, Unit::Rem)) => *v * root_font_size,
        // `font-size: 1ch` is unusual but legal; spec resolves the ch unit
        // against the parent's font (since the element's own font isn't
        // determined yet), so we use parent_font_size * 0.5 here — same
        // ratio the cascade applies to other ch lengths below, just rooted
        // one level up to break the chicken-and-egg.
        Some(Value::Length(v, Unit::Ch)) => *v * parent_font_size * 0.5,
        // 1pt = 4/3 px (1/72in × 96px/in). Common on legacy pages: HN sets
        // `font-size: 10pt` which lands at 13.33px — 25% larger than the bare
        // 10px we used to fall back to before pt was a first-class unit.
        Some(Value::Length(v, Unit::Pt)) => *v * (4.0 / 3.0),
        // CSS spec resolves font-size: <percent> against the parent's font-size, just like em.
        Some(Value::Length(v, Unit::Percent)) => *v / 100.0 * parent_font_size,
        // CSS keywords `smaller` / `larger` step relative to the parent.
        // The spec defines a scaling-factor table that varies per family;
        // browsers in practice use a single ratio close to 0.83 (= 5/6)
        // and 1.2 (= 6/5). That's the ratio Phase 6.D's `<sup>`/`<sub>` UA
        // defaults rely on — `font-size: smaller` lands the footnote
        // glyphs at ~10.6px next to a 13.3px body, matching Chrome's
        // default footnote rendering on Haskell-blog-style pages.
        Some(Value::Keyword(keyword)) => match keyword.as_str() {
            "smaller" => parent_font_size * 0.83,
            "larger" => parent_font_size * 1.2,
            _ => parent_font_size,
        },
        _ => parent_font_size,
    }
}

#[cfg(test)]
mod tests;
