//! A style pass that starts from the last one (compat round 8 3단계).
//!
//! The browser keeps what a pass made ([`KeptStyle`]: the styled tree as
//! the pass built it, before layout fixes it up, with each node's custom
//! property scope and the nodes that read the viewport height). When only
//! attributes moved since — `class`, or one that only selectors naming it
//! read (`style`, `data-*`, `aria-*`, `role`, `title`, `tabindex`, `alt`);
//! the document's change log says which and what they were
//! ([`Document::attribute_changes`]) — the next pass
//! ([`restyle_tree`]) matches and computes again only the elements a
//! changed class or attribute can restyle ([`ClassReach`]; an element
//! whose `style` moved is always one), the ones under a node whose
//! values or scope then came out different, and every inline `<svg>`; it
//! takes every other node's values, scope and `::before`/`::after` as they
//! were. `:target`, the focus and the press moving are filed the same way. A subtree with nothing in it to match is kept whole; the walk goes
//! into the rest, keeping the Bloom filter, depth and scopes what a whole
//! pass would have.
//!
//! Counters: every node walked takes its list marker from this pass's
//! counters, and an element whose `::before`/`::after` changed or read a
//! counter or an attribute last time is matched again (what is kept of a pseudo-element
//! can't replay its counters); subtrees that hold a list or set a counter
//! are walked even when nothing in them changed.
//!
//! Anything this doesn't model runs the pass whole: another attribute (a
//! state one like `checked`, `id`, `lang`, presentational ones, an `href`
//! other than a link's that stays one) or
//! any other change, other sheets or viewport, shadow trees,
//! a root font size that moved, a class read where [`ClassReach`] can't
//! place it. Wrong here is a stale style on screen — `MB_INCREMENTAL_CHECK`
//! and the tests hold the result to a whole pass.

use std::collections::{HashMap, HashSet};
use std::{rc::Rc, sync::Arc};

use super::{Cascade, CustomScope};
use super::{
    InteractionState, MatchingState, NodeStyle, Own, PassSetup, PropertyMap, StyledNode,
    style_node, style_tree_inner,
};
use crate::css::class_reach::{ClassReach, Mark, Need, Reach};
use crate::css::{Stylesheet, media::MediaContext};
use crate::dom::{Document, ElementData, NodeId, NodeType};

/// What a style pass leaves for the next to start from.
pub struct KeptStyle {
    tree: StyledNode,
    scopes: HashMap<NodeId, Rc<CustomScope>>,
    readers: HashSet<NodeId>,
    /// Nodes whose subtree holds a list (an `ol`, `ul`, `menu`, `dir`, an
    /// `li` or a `list-item`), counters an inline `style` sets, or an
    /// inline `<svg>`: a partial pass walks
    /// these even when nothing in them changed — the counters run through
    /// lists, and an `<svg>` is styled again each time.
    must_walk: HashSet<NodeId>,
    /// The nodes of [`Self::must_walk`] for an inline `<svg>` alone (one
    /// under them): walked even by a pass the counters don't reach (compat
    /// round 9 1c).
    svg_walk: HashSet<NodeId>,
    /// Elements whose `::before`/`::after` changed or read a counter, or
    /// read an attribute (perhaps through a `var()`): a partial pass
    /// matches them again, as what it keeps of them can't replay those.
    counter_hosts: HashSet<NodeId>,
    /// One of those pseudo-elements changes or reads a counter (not only
    /// an attribute — compat round 9 1c).
    pseudo_counted: bool,
    root: NodeId,
    root_font_size: f32,
    state: InteractionState,
    viewport: (f32, f32),
    sheets: Vec<(usize, usize)>,
}

impl KeptStyle {
    /// An attribute of `node` the browser changed and marked as seen
    /// without a style pass (a typed value it repainted — compat round 7
    /// 4e): the kept tree takes it too, so a later pass that keeps the node
    /// carries the document's attributes. `false` when the node isn't in
    /// the tree (the caller drops what it kept).
    pub fn note_attribute(&mut self, node: NodeId, name: &str, value: Option<&str>) -> bool {
        let mut stack = vec![&mut self.tree];
        while let Some(styled) = stack.pop() {
            if styled.node_id == node {
                let NodeType::Element(element) = &mut styled.own_mut().node_type else {
                    return false;
                };
                match value {
                    Some(value) => {
                        element.attributes.insert(name.into(), value.into());
                    }
                    None => {
                        element.attributes.remove(name);
                    }
                }
                return true;
            }
            stack.extend(styled.children.iter_mut());
        }
        false
    }
}

impl std::fmt::Debug for KeptStyle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KeptStyle({:?})", self.root)
    }
}

/// How [`restyle_tree`] went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restyle {
    /// Matched and computed again only `restyled` nodes.
    Partial { restyled: usize },
    /// The whole pass ran, and why.
    Whole(&'static str),
}

impl Restyle {
    pub fn is_partial(self) -> bool {
        matches!(self, Restyle::Partial { .. })
    }

    /// A whole pass the sheets themselves call for: a rule reads what
    /// moved where no reach can place it, so the next change of the same
    /// kind runs whole too. Other reasons pass with the change that caused
    /// them (a page still loading, a sheet that came, a state attribute).
    pub fn sheets_force_whole(self) -> bool {
        matches!(
            self,
            Restyle::Whole(CLASS_READ_ANYWHERE | ATTRIBUTE_READ_ANYWHERE | HOVER_READ_ANYWHERE)
        )
    }
}

const CLASS_READ_ANYWHERE: &str = "a class is read where its reach is unknown";
const ATTRIBUTE_READ_ANYWHERE: &str = "an attribute is read where its reach is unknown";
const TARGET_READ_ANYWHERE: &str = "`:target` moved where any rule may read it";
const FOCUS_READ_ANYWHERE: &str = "the focus moved where any rule may read it";
const PRESS_READ_ANYWHERE: &str = "the press moved where any rule may read it";
const HOVER_READ_ANYWHERE: &str = "the hover moved where any rule may read it";

/// Which sheets a pass ran with: their rule lists, by address and length.
/// A sheet the page edits is a new parse (and a DOM change); this only
/// guards against being handed other sheets.
fn sheets_key(stylesheets: &[Stylesheet]) -> Vec<(usize, usize)> {
    stylesheets
        .iter()
        .map(|sheet| (sheet.rules.as_ptr() as usize, sheet.rules.len()))
        .collect()
}

/// A whole style pass whose result is kept for [`restyle_tree`]: the styled
/// tree, whether it read the viewport height, and what to keep (holding a
/// copy of the tree).
pub fn style_tree_kept(
    document: &Document,
    root: NodeId,
    stylesheets: &[Stylesheet],
    state: InteractionState,
    media: &MediaContext,
) -> (StyledNode, bool, KeptStyle) {
    let setup = PassSetup {
        document,
        root,
        stylesheets,
        state,
        media,
        report: None,
    };
    setup.run(
        HashSet::new(),
        Some(HashMap::new()),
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
            finish(styled, cascade, root, root_font_size, setup)
        },
    )
}

/// Whether `values` take part in counting: a counter change, or a list
/// item (its `list-item` counter and marker).
fn counts(values: &PropertyMap) -> bool {
    matches!(values.get("display"),
        Some(crate::css::Value::Keyword(k)) if k.contains("list-item"))
        || values.keys().any(|name| name.starts_with("counter-"))
}

/// [`KeptStyle::must_walk`] and [`KeptStyle::svg_walk`] of a pass's tree.
fn must_walk(tree: &StyledNode) -> (HashSet<NodeId>, HashSet<NodeId>) {
    let is_svg = |node: &StyledNode| {
        matches!(&node.node_type, NodeType::Element(element)
            if element.tag_name.eq_ignore_ascii_case("svg"))
    };
    let walks = |node: &StyledNode| {
        let NodeType::Element(element) = &node.node_type else {
            return false;
        };
        is_svg(node)
            || matches!(
                element.tag_name.to_ascii_lowercase().as_str(),
                "ol" | "ul" | "menu" | "dir" | "li"
            )
            // Counters set where no sheet does: an inline `style`.
            || counts(&node.specified_values)
    };
    let (mut out, mut svgs) = (HashSet::new(), HashSet::new());
    // Post-order without recursion: (node, children done).
    let mut stack: Vec<(&StyledNode, bool)> = vec![(tree, false)];
    while let Some((node, done)) = stack.pop() {
        if done {
            if walks(node) || node.children.iter().any(|c| out.contains(&c.node_id)) {
                out.insert(node.node_id);
            }
            if is_svg(node) || node.children.iter().any(|c| svgs.contains(&c.node_id)) {
                svgs.insert(node.node_id);
            }
        } else {
            stack.push((node, true));
            stack.extend(node.children.iter().map(|c| (c, false)));
        }
    }
    (out, svgs)
}

/// Whether anything in `node`'s subtree takes part in counting.
fn subtree_counts(node: &StyledNode) -> bool {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if counts(&n.specified_values) {
            return true;
        }
        stack.extend(n.children.iter());
    }
    false
}

#[cfg(test)]
thread_local! {
    /// Nodes a partial pass went through without keeping them whole.
    pub(crate) static WALKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The last partial walk's profile detail (round 9 1c′).
    pub(crate) static LAST_WALK: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

const COUNTERS_MET: &str = "a pass the counters seemed not to reach met counters";

fn finish(
    styled: StyledNode,
    cascade: &Cascade<'_>,
    root: NodeId,
    root_font_size: f32,
    setup: PassSetup<'_>,
) -> (StyledNode, bool, KeptStyle) {
    let reads = cascade.viewport.read_height();
    // Spans (MB_PROFILE, compat round 9 0b): what a pass pays to keep
    // itself for the next frame — yna's partial passes took ~125 ms with
    // one element matched.
    let tree = mb_dom::profile::time_block("style::keep_tree_copy", || styled.clone());
    let (must_walk, svg_walk) =
        mb_dom::profile::time_block("style::keep_must_walk", || must_walk(&styled));
    let kept = KeptStyle {
        tree,
        scopes: cascade
            .scopes
            .as_ref()
            .map(|scopes| scopes.borrow().clone())
            .unwrap_or_default(),
        readers: cascade.viewport.readers.borrow().clone(),
        must_walk,
        svg_walk,
        counter_hosts: cascade.counters.borrow().pseudo_hosts.clone(),
        pseudo_counted: cascade.counters.borrow().pseudo_counted,
        root,
        root_font_size,
        state: setup.state,
        viewport: (setup.media.viewport_width, setup.media.viewport_height),
        sheets: sheets_key(setup.stylesheets),
    };
    (styled, reads, kept)
}

/// The style pass for the document as it is now, started from `kept` —
/// the last pass, made since the document's changes were marked: only
/// what the changed classes reach is matched again, when that is all that
/// moved; else the whole pass. The same as [`style_tree_kept`] either way.
pub fn restyle_tree(
    document: &Document,
    root: NodeId,
    stylesheets: &[Stylesheet],
    state: InteractionState,
    media: &MediaContext,
    kept: KeptStyle,
) -> (StyledNode, bool, KeptStyle, Restyle) {
    // Under MB_PROFILE the plan line names what sent the pass whole when
    // an attribute did (compat round 9 1d — yna's 18 whole passes said
    // only "an attribute the pass may read otherwise changed").
    let why = std::cell::RefCell::new(String::new());
    match mb_dom::profile::time_block_detail(
        "style::restyle_plan",
        || why.take(),
        || plan(document, root, stylesheets, state, media, &kept, &why),
    ) {
        Ok(plan) => {
            let setup = PassSetup {
                document,
                root,
                stylesheets,
                state,
                media,
                report: None,
            };
            let KeptStyle {
                tree,
                scopes: old_scopes,
                readers,
                must_walk,
                svg_walk,
                pseudo_counted,
                root_font_size: kept_font_size,
                ..
            } = kept;
            // A pass the counters don't reach (compat round 9 1c): no
            // pseudo-element reads or changes a counter, and no node it matches
            // again holds a list or a counter below it. Then no counter
            // value or list marker can move, and the lists it would walk for
            // them are kept as they were — yna walked nearly its whole tree
            // (118 ms) for one class. Checked as it goes: a node matched
            // again that comes out counting, or a pseudo-element that reads
            // counters, sends it whole. A list item above a change inside
            // it is walked, its marker kept (Codex #33 r1).
            let quiet = !pseudo_counted
                && plan
                    .nodes
                    .iter()
                    .chain(&plan.subtrees)
                    .chain(&plan.written)
                    .all(|node| !must_walk.contains(node));
            let scopes = old_scopes.clone();
            let outcome = setup.run(
                readers,
                Some(scopes),
                |cascade, matching_state, root_font_size| {
                    if root_font_size != kept_font_size {
                        return Err("the root font size moved");
                    }
                    let walk = Walk {
                        document,
                        cascade,
                        state: matching_state,
                        root_font_size,
                        plan: &plan,
                        old_scopes: &old_scopes,
                        must_walk: &must_walk,
                        svg_walk: &svg_walk,
                        quiet,
                        aborted: std::cell::Cell::new(None),
                        restyled: std::cell::Cell::new(0),
                        tally: WalkTally::default(),
                    };
                    let fresh = Rc::new(CustomScope::default());
                    // What the walk went through (MB_PROFILE, compat round 9
                    // 1c′): yna's walks took ~120 ms with one node matched and
                    // the lists skipped made no difference.
                    let styled = mb_dom::profile::time_block_detail(
                        "style::restyle_walk",
                        || {
                            walk.tally
                                .describe(document, quiet, pseudo_counted, &plan, &must_walk)
                        },
                        || walk.node(root, tree, None, &fresh, &fresh, false, false),
                    );
                    #[cfg(test)]
                    LAST_WALK.with(|last| {
                        *last.borrow_mut() =
                            walk.tally
                                .describe(document, quiet, pseudo_counted, &plan, &must_walk)
                    });
                    if let Some(reason) = walk.aborted.get() {
                        return Err(reason);
                    }
                    if quiet && cascade.counters.borrow().pseudo_counted {
                        return Err(COUNTERS_MET);
                    }
                    let restyled = walk.restyled.get();
                    let (styled, reads, kept) =
                        finish(styled, cascade, root, root_font_size, setup);
                    Ok((styled, reads, kept, Restyle::Partial { restyled }))
                },
            );
            match outcome {
                Ok(done) => done,
                Err(reason) => whole(document, root, stylesheets, state, media, reason),
            }
        }
        Err(reason) => whole(document, root, stylesheets, state, media, reason),
    }
}

fn whole(
    document: &Document,
    root: NodeId,
    stylesheets: &[Stylesheet],
    state: InteractionState,
    media: &MediaContext,
    reason: &'static str,
) -> (StyledNode, bool, KeptStyle, Restyle) {
    let (styled, reads, kept) = style_tree_kept(document, root, stylesheets, state, media);
    (styled, reads, kept, Restyle::Whole(reason))
}

/// The nodes a partial pass matches again.
#[derive(Default)]
struct Plan {
    /// Matched again (their children only if their values moved).
    nodes: HashSet<NodeId>,
    /// Matched again with everything below them.
    subtrees: HashSet<NodeId>,
    /// Their attributes were written: the node takes the document's.
    written: HashSet<NodeId>,
    /// Every node above (or at) one of the others: the walk goes into
    /// these; any other subtree with nothing to walk for is kept whole.
    above: HashSet<NodeId>,
    /// Why each of `subtrees` is (for the walk's profile line — compat
    /// round 9 1c″).
    subtree_why: HashMap<NodeId, String>,
}

fn plan(
    document: &Document,
    root: NodeId,
    stylesheets: &[Stylesheet],
    state: InteractionState,
    media: &MediaContext,
    kept: &KeptStyle,
    why: &std::cell::RefCell<String>,
) -> Result<Plan, &'static str> {
    if kept.root != root || kept.tree.node_id != root {
        return Err("another root");
    }
    if kept.viewport != (media.viewport_width, media.viewport_height) {
        return Err("the viewport moved");
    }
    if kept.sheets != sheets_key(stylesheets) {
        return Err("other sheets");
    }
    if document.has_shadow_roots() {
        return Err("shadow trees");
    }
    // An attribute written and put back to its value at the mark changed
    // nothing a selector or a value reads (compat round 9 1d — yna's lazy
    // images take `src` off and set the same one again, and every such
    // frame ran whole).
    let changes: Vec<(NodeId, String, Option<String>)> = document
        .attribute_changes()
        .ok_or("not only attributes changed")?
        .iter()
        .filter(|(node, name, before)| {
            document
                .element_data(*node)
                .map(|element| element.attributes.get(name.as_str()).map(String::as_str))
                != Some(before.as_deref())
        })
        .cloned()
        .collect();
    // A text field's typed value is read only by selectors that say so
    // (`[value]`, `:placeholder-shown`, `:invalid`, `:dir()` — 7차 4e's
    // `reads_control_value`) and `attr(value)`: with no such rule it is
    // filed like the attributes only selectors name (compat round 9 1b —
    // daum's first key wrote `value` with a class, and the pass ran whole).
    let value_unread = std::cell::OnceCell::new();
    let value_read_only_by_name = |node: NodeId| {
        is_text_field(document, node)
            && *value_unread.get_or_init(|| {
                !stylesheets.iter().any(|sheet| {
                    sheet
                        .rules
                        .iter()
                        .any(|r| r.selectors.reads_control_value())
                })
            })
    };
    // Another address on a link: `:link` reads only that there is one, and
    // the rest names the attribute (a wiki's script writes one on each jump).
    let link_stays = |node: NodeId, before: &Option<String>| {
        before.is_some()
            && document.element_data(node).is_some_and(|element| {
                element.tag_name.eq_ignore_ascii_case("a")
                    && element.attributes.contains_key("href")
            })
    };
    let unplaced = |(node, name, before): &&(NodeId, String, Option<String>)| {
        name != "class"
            && !(name == "href" && link_stays(*node, before))
            && !read_only_by_selectors(name)
            && !(name == "value" && value_read_only_by_name(*node))
    };
    if let Some((_, name, _)) = changes.iter().find(unplaced) {
        if mb_dom::profile::enabled() {
            *why.borrow_mut() = unplaced_detail(document, changes.iter().filter(unplaced));
        }
        return Err(if is_state_attribute(name) {
            "a state attribute changed"
        } else {
            "an attribute the pass may read otherwise changed"
        });
    }
    let reaches_by_sheet: Vec<&ClassReach> = stylesheets
        .iter()
        .map(|sheet| sheet.index.class_reach())
        .collect();
    let reach_of = |class: &str| {
        let mut out = Reach::default();
        for reach in &reaches_by_sheet {
            out.merge(&reach.of_class(class));
        }
        out
    };
    let mut plan = Plan::default();
    // Counters a pseudo-element changes or reads: matched again, with the
    // counters as this pass has them (a list item's marker, which comes
    // from the element itself, every node takes again anyway).
    plan.nodes.extend(kept.counter_hosts.iter().copied());
    if kept.state.hover != state.hover {
        hover_moved(
            document,
            stylesheets,
            kept.state.hover,
            state.hover,
            &mut plan,
        )
        .inspect_err(|_| {
            if mb_dom::profile::enabled() {
                *why.borrow_mut() = hover_everywhere_detail(stylesheets);
            }
        })?;
    }
    let (was, is) = (
        chain(document, kept.state.active),
        chain(document, state.active),
    );
    for &node in was.symmetric_difference(&is) {
        let Some(element) = document.element_data(node) else {
            continue;
        };
        let reach = mark_reach(stylesheets, Mark::Active, element);
        if reach.everywhere {
            return Err(PRESS_READ_ANYWHERE);
        }
        file_reach(document, node, &[reach], &mut plan);
    }
    for (node, reach) in focus_reaches(document, stylesheets, &kept.state, &state) {
        if reach.everywhere {
            return Err(FOCUS_READ_ANYWHERE);
        }
        file_reach(document, node, &[reach], &mut plan);
    }
    for (node, name, before) in &changes {
        plan.written.insert(*node);
        if name != "class" {
            let mut reach = Reach::default();
            for sheet in &reaches_by_sheet {
                reach.merge(&sheet.of_named_attribute(name));
            }
            // The inline declarations are the element's own.
            reach.own |= name == "style";
            if reach.everywhere {
                return Err(ATTRIBUTE_READ_ANYWHERE);
            }
            file_reach(document, *node, &[reach], &mut plan);
            continue;
        }
        let now = document
            .element_data(*node)
            .and_then(|element| element.attributes.get("class"));
        // Tokens as written: matching is case-sensitive (no quirks mode),
        // so `active` → `ACTIVE` is a change; only the reach is looked up
        // lower-cased.
        fn tokens(class: Option<&String>) -> HashSet<&str> {
            class
                .map(|c| c.split_ascii_whitespace().collect())
                .unwrap_or_default()
        }
        let (was, is) = (tokens(before.as_ref()), tokens(now));
        let mut reaches: Vec<Reach> = was
            .symmetric_difference(&is)
            .map(|class| reach_of(class))
            .collect();
        // The text itself moved (order, spaces, the attribute came or
        // went): what reads it whole.
        if before.as_ref() != now {
            let mut whole = Reach::default();
            for reach in &reaches_by_sheet {
                whole.merge(reach.of_attribute());
                // `[class*=…]` and kin: only where their answer moved.
                whole.merge(&reach.of_class_text(before.as_deref(), now.map(String::as_str)));
            }
            reaches.push(whole);
        }
        if reaches.iter().any(|r| r.everywhere) {
            return Err(CLASS_READ_ANYWHERE);
        }
        file_reach(document, *node, &reaches, &mut plan);
    }
    for (node, reach) in target_reaches(document, stylesheets) {
        if reach.everywhere {
            return Err(TARGET_READ_ANYWHERE);
        }
        file_reach(document, node, &[reach], &mut plan);
    }
    let starts: Vec<NodeId> = plan
        .nodes
        .iter()
        .chain(&plan.subtrees)
        .chain(&plan.written)
        .copied()
        .collect();
    for start in starts {
        let mut node = Some(start);
        while let Some(at) = node {
            if !plan.above.insert(at) {
                break;
            }
            node = document.flat_parent(at);
        }
    }
    Ok(plan)
}

/// The elements `:target` left and came to since the document's mark, each
/// with what that can restyle (nothing for one that didn't move).
fn target_reaches<'a>(
    document: &'a Document,
    stylesheets: &'a [Stylesheet],
) -> impl Iterator<Item = (NodeId, Reach)> + 'a {
    let moved = document.target_moved_from();
    let ends = moved.map(|from| [from, document.target()]);
    ends.into_iter()
        .flatten()
        .flatten()
        .filter_map(move |node| {
            let element = document.element_data(node)?;
            Some((node, mark_reach(stylesheets, Mark::Target, element)))
        })
}

fn mark_reach(stylesheets: &[Stylesheet], mark: Mark, element: &ElementData) -> Reach {
    let mut reach = Reach::default();
    for sheet in stylesheets {
        reach.merge(&sheet.index.class_reach().of_mark(mark, element));
    }
    reach
}

/// The elements the focus left and came to between two passes, and those
/// around them, each with what that can restyle.
fn focus_reaches(
    document: &Document,
    stylesheets: &[Stylesheet],
    was: &InteractionState,
    is: &InteractionState,
) -> Vec<(NodeId, Reach)> {
    let mut reaches = Vec::new();
    if (was.focus, was.focus_visible) == (is.focus, is.focus_visible) {
        return reaches;
    }
    let mut file = |node: NodeId, marks: &[Mark], own: bool| {
        let Some(element) = document.element_data(node) else {
            return;
        };
        let mut reach = Reach::default();
        for &mark in marks {
            reach.merge(&mark_reach(stylesheets, mark, element));
        }
        reach.own |= own;
        reaches.push((node, reach));
    };
    // Its own always: the ring no sheet asks for (`cascade`).
    if was.focus == is.focus {
        if let Some(node) = is.focus {
            file(node, &[Mark::FocusVisible], true);
        }
        return reaches;
    }
    for node in [was.focus, is.focus].into_iter().flatten() {
        file(node, &[Mark::Focus, Mark::FocusVisible], true);
    }
    for &node in chain(document, was.focus).symmetric_difference(&chain(document, is.focus)) {
        file(node, &[Mark::FocusWithin], false);
    }
    reaches
}

/// `leaf` and the elements around it: where `:hover`, `:active` and
/// `:focus-within` hold.
fn chain(document: &Document, leaf: Option<NodeId>) -> HashSet<NodeId> {
    let mut out = HashSet::new();
    let mut node = leaf;
    while let Some(at) = node {
        out.insert(at);
        node = document.flat_parent(at);
    }
    out
}

/// Whether `:target` moved since the document's mark in a way that can
/// change any element's style. (A shadow tree's sheets are not in
/// `stylesheets`: there it always may.)
pub fn target_move_restyles(document: &Document, stylesheets: &[Stylesheet]) -> bool {
    document.target_moved_from().is_some()
        && (document.has_shadow_roots()
            || target_reaches(document, stylesheets).any(|(_, reach)| !reach.is_empty()))
}

/// Attributes only selectors that name them (and `attr()`) read: no
/// state pseudo-class, presentational hint, `:lang`/`:dir`, link or
/// `:target` looks at them (`dom_select`, `presentational`). `style` is
/// the element's own declarations as well.
/// `whole on N attribute writes: `src` ×3 (img.thumb), …` — the names
/// that sent a pass whole, each with its count and its first element
/// (three names at most), for the plan's profile line.
pub(super) fn unplaced_detail<'a>(
    document: &Document,
    changes: impl Iterator<Item = &'a (NodeId, String, Option<String>)>,
) -> String {
    let mut names: Vec<(&str, usize, NodeId)> = Vec::new();
    let mut total = 0;
    for (node, name, _) in changes {
        total += 1;
        match names.iter_mut().find(|(n, ..)| *n == name.as_str()) {
            Some(entry) => entry.1 += 1,
            None => names.push((name.as_str(), 1, *node)),
        }
    }
    names.sort_by_key(|a| std::cmp::Reverse(a.1));
    let shown: Vec<String> = names
        .iter()
        .take(3)
        .map(|(name, count, node)| format!("`{name}` ×{count} ({})", name_of(document, *node)))
        .collect();
    let more = names.len().saturating_sub(3);
    let more = if more > 0 {
        format!(" and {more} more names")
    } else {
        String::new()
    };
    format!(
        "whole on {total} attribute writes: {}{more}",
        shown.join(", ")
    )
}

fn read_only_by_selectors(name: &str) -> bool {
    matches!(name, "style" | "title" | "role" | "tabindex" | "alt")
        || name.starts_with("data-")
        || name.starts_with("aria-")
}

/// An `<input>` or `<textarea>`: the elements whose `value` this engine
/// keeps as the typed text. Others read it otherwise (`li[value]` sets a
/// counter, `<progress>` without one is `:indeterminate`).
fn is_text_field(document: &Document, node: NodeId) -> bool {
    document.element_data(node).is_some_and(|element| {
        element.tag_name.eq_ignore_ascii_case("input")
            || element.tag_name.eq_ignore_ascii_case("textarea")
    })
}

/// Attributes that state pseudo-classes read (`:checked`, `:disabled`,
/// `:open`…) — named apart in the reason a pass runs whole.
fn is_state_attribute(name: &str) -> bool {
    matches!(
        name,
        "checked"
            | "selected"
            | "disabled"
            | "readonly"
            | "required"
            | "open"
            | "value"
            | "placeholder"
            | "multiple"
            | "popover"
            | "contenteditable"
            | "inert"
            | "hidden"
    )
}

/// What `reaches` (of a change on `node`) restyle, into `plan`.
fn file_reach(document: &Document, node: NodeId, reaches: &[Reach], plan: &mut Plan) {
    let mut needs: HashSet<Need> = HashSet::new();
    for r in reaches {
        if r.own {
            plan.nodes.insert(node);
        }
        if r.all_descendants || r.siblings {
            plan.subtrees.insert(node);
            plan.subtree_why.entry(node).or_insert_with(|| {
                if r.all_descendants {
                    match &r.all_descendants_from {
                        Some(selector) => {
                            format!("a change every descendant reads: `{selector}`")
                        }
                        None => "a change every descendant reads".to_string(),
                    }
                } else {
                    "a change its own and later siblings' subtrees read".to_string()
                }
            });
        }
        if r.siblings
            && let Some(parent) = document.flat_parent(node)
        {
            let siblings = document.flat_children(parent);
            let after = siblings.iter().skip_while(|&&s| s != node).skip(1);
            for &sibling in after {
                plan.subtrees.insert(sibling);
                plan.subtree_why
                    .entry(sibling)
                    .or_insert_with(|| "after a sibling whose change its subtree reads".into());
            }
        }
        // Only the following siblings themselves (compat round 9 1c″);
        // what inherits from one that moves follows it in the walk.
        if (r.all_later_siblings || !r.later_siblings.is_empty())
            && let Some(parent) = document.flat_parent(node)
        {
            let siblings = document.flat_children(parent);
            let after = siblings.iter().skip_while(|&&s| s != node).skip(1);
            for &sibling in after {
                if r.all_later_siblings
                    || document
                        .element_data(sibling)
                        .is_some_and(|e| r.later_siblings.iter().any(|need| need.is_met_by(e)))
                {
                    plan.nodes.insert(sibling);
                }
            }
        }
        needs.extend(r.descendants.iter().cloned());
    }
    if !needs.is_empty() {
        descendants_with(document, node, &needs, &mut plan.nodes);
    }
}

/// `whole on a hover: `:hover`, `*:hover > p` and 2 more selectors read
/// it anywhere` — what made the hover reach everywhere, for the plan's
/// profile line.
pub(super) fn hover_everywhere_detail(stylesheets: &[Stylesheet]) -> String {
    let mut named: Vec<&str> = Vec::new();
    let mut count = 0;
    for sheet in stylesheets {
        let (from, n) = sheet.index.hover_reach().everywhere_from();
        named.extend(from.iter().map(String::as_str));
        count += n;
    }
    named.truncate(3);
    if named.is_empty() {
        return "whole on a hover: no selector to name".into();
    }
    let shown: Vec<String> = named.iter().map(|from| format!("`{from}`")).collect();
    let more = match count.saturating_sub(shown.len()) {
        0 => String::new(),
        1 => " and 1 more selector".into(),
        n => format!(" and {n} more selectors"),
    };
    format!(
        "whole on a hover: {}{more} read it anywhere",
        shown.join(", ")
    )
}

/// The hover moved from `old` to `new` (compat round 8 1c's reach): an
/// element that entered or left the hovered chain can restyle only where
/// a rule reads `:hover` on it — its subtree and its later siblings'
/// (`.nav:hover .item`, `.a:hover + .b`) — and only if a rule's compound
/// with `:hover` could match it.
fn hover_moved(
    document: &Document,
    stylesheets: &[Stylesheet],
    old: Option<NodeId>,
    new: Option<NodeId>,
    plan: &mut Plan,
) -> Result<(), &'static str> {
    if stylesheets
        .iter()
        .any(|sheet| sheet.index.hover_reach().reaches_everywhere())
    {
        return Err(HOVER_READ_ANYWHERE);
    }
    let (was, is) = (chain(document, old), chain(document, new));
    for &node in was.symmetric_difference(&is) {
        let Some(element) = document.element_data(node) else {
            continue;
        };
        let reached = stylesheets.iter().any(|sheet| {
            sheet
                .index
                .hover_reach()
                .may_reach(&element.tag_name, &element.attributes)
        });
        if reached {
            plan.subtrees.insert(node);
            plan.subtree_why
                .entry(node)
                .or_insert_with(|| "hover".into());
            if let Some(parent) = document.flat_parent(node) {
                let siblings = document.flat_children(parent);
                let after = siblings.iter().skip_while(|&&s| s != node).skip(1);
                for &sibling in after {
                    plan.subtrees.insert(sibling);
                    plan.subtree_why
                        .entry(sibling)
                        .or_insert_with(|| "after a hover".into());
                }
            }
        }
    }
    Ok(())
}

/// Every flat-tree descendant of `node` that has one of `needs`, into `out`.
fn descendants_with(
    document: &Document,
    node: NodeId,
    needs: &HashSet<Need>,
    out: &mut HashSet<NodeId>,
) {
    let mut stack: Vec<NodeId> = document.flat_children(node).to_vec();
    while let Some(id) = stack.pop() {
        if let Some(element) = document.element_data(id)
            && needs.iter().any(|need| need.is_met_by(element))
        {
            out.insert(id);
        }
        stack.extend(document.flat_children(id).iter().copied());
    }
}

struct Walk<'a, 'c> {
    document: &'a Document,
    cascade: &'a Cascade<'c>,
    state: &'a MatchingState,
    root_font_size: f32,
    plan: &'a Plan,
    old_scopes: &'a HashMap<NodeId, Rc<CustomScope>>,
    must_walk: &'a HashSet<NodeId>,
    svg_walk: &'a HashSet<NodeId>,
    /// The counters don't reach this pass: lists are kept as they were,
    /// and the markers of items it walks through.
    quiet: bool,
    aborted: std::cell::Cell<Option<&'static str>>,
    restyled: std::cell::Cell<usize>,
    tally: WalkTally,
}

/// What a partial walk went through, for its profile line (compat round 9
/// 1c′). Counted always (a few adds a node); timed only under MB_PROFILE.
#[derive(Default)]
struct WalkTally {
    /// Nodes walked and kept (their values as they were).
    kept: std::cell::Cell<usize>,
    /// Nodes matched again on their own.
    matched: std::cell::Cell<usize>,
    /// Subtrees styled whole (an `<svg>`, a node whose subtree the plan
    /// names, everything after an abort), their nodes and time.
    svgs: std::cell::Cell<(usize, usize, f64)>,
    subtrees: std::cell::Cell<(usize, usize, f64)>,
    /// The largest subtree styled whole other than an `<svg>`: its root
    /// and nodes (compat round 9 1c″).
    largest: std::cell::Cell<(usize, Option<NodeId>)>,
}

impl WalkTally {
    fn add(cell: &std::cell::Cell<(usize, usize, f64)>, nodes: usize, ms: f64) {
        let (n, total, t) = cell.get();
        cell.set((n + 1, total + nodes, t + ms));
    }

    fn describe(
        &self,
        document: &Document,
        quiet: bool,
        pseudo_counted: bool,
        plan: &Plan,
        must_walk: &HashSet<NodeId>,
    ) -> String {
        let (svgs, svg_nodes, svg_ms) = self.svgs.get();
        let (subs, sub_nodes, sub_ms) = self.subtrees.get();
        let quiet = if quiet {
            "quiet".to_string()
        } else if pseudo_counted {
            "not quiet: a pseudo-element counts".to_string()
        } else {
            let in_lists = plan
                .nodes
                .iter()
                .chain(&plan.subtrees)
                .chain(&plan.written)
                .filter(|node| must_walk.contains(node))
                .count();
            format!("not quiet: {in_lists} planned nodes on the lists' walk")
        };
        let largest = match self.largest.get() {
            (nodes, Some(node)) => format!(
                " largest {} ({nodes} nodes, {})",
                name_of(document, node),
                plan.subtree_why
                    .get(&node)
                    .map_or("after an abort", String::as_str),
            ),
            _ => String::new(),
        };
        format!(
            "kept {} matched {} svg {svgs} ({svg_nodes} nodes, {svg_ms:.1}ms) \
             whole subtrees {subs} ({sub_nodes} nodes, {sub_ms:.1}ms){largest} above {} {quiet}",
            self.kept.get(),
            self.matched.get(),
            plan.above.len(),
        )
    }
}

/// `tag#id.class` (two classes at most) for a profile line.
fn name_of(document: &Document, node: NodeId) -> String {
    let Some(element) = document.element_data(node) else {
        return "#node".into();
    };
    let mut out = element.tag_name.to_ascii_lowercase();
    if let Some(id) = element.attributes.get("id") {
        out.push('#');
        out.push_str(id);
    }
    if let Some(class) = element.attributes.get("class") {
        for token in class.split_ascii_whitespace().take(2) {
            out.push('.');
            out.push_str(token);
        }
    }
    out
}

fn count_nodes(node: &StyledNode) -> usize {
    let mut stack = vec![node];
    let mut n = 0;
    while let Some(at) = stack.pop() {
        n += 1;
        stack.extend(at.children.iter());
    }
    n
}

impl Walk<'_, '_> {
    /// `node`, whose last pass gave `old`, under a parent with these new
    /// values and scope (`parent_old_custom` its scope last time).
    /// `all`: match everything here; `parent_moved`: the parent's values or
    /// scope came out different.
    #[allow(clippy::too_many_arguments)]
    fn node(
        &self,
        node: NodeId,
        old: StyledNode,
        parent_values: Option<&PropertyMap>,
        parent_custom: &Rc<CustomScope>,
        parent_old_custom: &Rc<CustomScope>,
        all: bool,
        parent_moved: bool,
    ) -> StyledNode {
        let svg = matches!(self.document.get(node).map(|n| &n.node_type),
            Some(NodeType::Element(element)) if element.tag_name == "svg");
        // A `<canvas>` something reaches: its children aren't in the tree
        // (`close_node`), so a partial walk has nothing to start from.
        let canvas =
            (parent_moved || self.plan.nodes.contains(&node) || self.plan.above.contains(&node))
                && matches!(self.document.get(node).map(|n| &n.node_type),
                Some(NodeType::Element(element)) if element.tag_name == "canvas");
        if all
            || svg
            || canvas
            || self.plan.subtrees.contains(&node)
            || self.aborted.get().is_some()
        {
            self.restyled.set(self.restyled.get() + 1);
            let started = (cfg!(test) || mb_dom::profile::enabled()).then(std::time::Instant::now);
            let styled = style_tree_inner(
                self.document,
                node,
                self.cascade,
                parent_values,
                parent_custom,
                self.root_font_size,
                self.state,
            );
            if self.quiet && subtree_counts(&styled) {
                self.aborted.set(Some(COUNTERS_MET));
            }
            if let Some(started) = started {
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                let cell = if svg {
                    &self.tally.svgs
                } else {
                    &self.tally.subtrees
                };
                let nodes = count_nodes(&styled);
                WalkTally::add(cell, nodes, ms);
                if !svg && nodes > self.tally.largest.get().0 {
                    self.tally.largest.set((nodes, Some(node)));
                }
            }
            return styled;
        }
        let matched = parent_moved || self.plan.nodes.contains(&node);
        let walks = if self.quiet {
            self.svg_walk.contains(&node)
        } else {
            self.must_walk.contains(&node)
        };
        if !matched && !self.plan.above.contains(&node) && !walks {
            // Nothing in it moved and nothing runs through it: as it was.
            return old;
        }
        #[cfg(test)]
        WALKED.with(|walked| walked.set(walked.get() + 1));
        let StyledNode {
            own,
            children: old_children,
        } = old;
        let NodeStyle {
            node_type,
            specified_values: old_values,
            generated,
            ..
        } = Arc::unwrap_or_clone(own);
        let old_custom = self
            .old_scopes
            .get(&node)
            .cloned()
            .unwrap_or_else(|| Rc::clone(parent_old_custom));
        let mut olds = old_children.into_iter();
        let (own, old_values) = if matched {
            self.restyled.set(self.restyled.get() + 1);
            self.tally.matched.set(self.tally.matched.get() + 1);
            (Own::Match, Some(old_values))
        } else {
            let node_type = if self.plan.written.contains(&node) {
                self.document
                    .get(node)
                    .map_or(node_type, |data| data.node_type.clone())
            } else {
                node_type
            };
            self.tally.kept.set(self.tally.kept.get() + 1);
            (
                Own::Kept {
                    node_type,
                    values: old_values,
                    custom: Rc::clone(&old_custom),
                    generated,
                    // A list item walked to reach a change inside it: the
                    // pass skipped the items before it, so its count here
                    // is short — and nothing that counts moved.
                    keep_marker: self.quiet,
                },
                None,
            )
        };
        let mut moved: Option<bool> = None;
        let styled = style_node(
            self.document,
            node,
            self.cascade,
            parent_values,
            parent_custom,
            self.root_font_size,
            self.state,
            own,
            &mut |child_id, values, custom| {
                let moved = *moved.get_or_insert_with(|| {
                    old_values
                        .as_ref()
                        .is_some_and(|old| old != values || !custom.same_as(&old_custom))
                });
                match olds.next() {
                    Some(old_child) if old_child.node_id == child_id => self.node(
                        child_id,
                        old_child,
                        Some(values),
                        custom,
                        &old_custom,
                        false,
                        moved,
                    ),
                    _ => {
                        self.aborted.set(Some("the tree's shape moved"));
                        style_tree_inner(
                            self.document,
                            child_id,
                            self.cascade,
                            Some(values),
                            custom,
                            self.root_font_size,
                            self.state,
                        )
                    }
                }
            },
        );
        if olds.next().is_some() {
            self.aborted.set(Some("the tree's shape moved"));
        }
        // A node outside every list that now counts (a class making it a
        // list item, say): the quiet pass can't keep the lists after it.
        if self.quiet && matched && counts(&styled.specified_values) {
            self.aborted.set(Some(COUNTERS_MET));
        }
        styled
    }
}
