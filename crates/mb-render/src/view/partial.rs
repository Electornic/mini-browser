// Partial layout (compat round 8 4b — docs/compat-round8.md 4단계). A
// rebuild whose style changes all sit under layout boundaries
// (`boundary.rs`) lays out again only those boundaries' subtrees and keeps
// the old layout tree everywhere else:
//
// 1. The style pass runs whole (stage 3 makes it partial). Its tree, fixed
//    up for layout (`box_tree::prepare`), is compared with the old view's —
//    the root box holds the whole prepared tree it was laid out from. Each
//    difference is a site: a node whose own values changed (paint-only
//    ones, `style::property_effect`, or not), or whose children did.
// 2. A site that reaches layout needs a boundary: the nearest box above it
//    in the old tree that is one (`boundary::is_boundary`) — at the site
//    itself when only its children changed. It also has to be one in the
//    new tree (no fixed descendant, no absolute one it doesn't hold, no
//    percentage height that would read a height it only gets from its
//    parent). A site with none sends the frame to a whole layout.
// 3. Each boundary's new styled subtree is laid out alone, its border box
//    held to the old one's width (and height, when that is set): `px`,
//    `border-box`, no margins, no limits. The result check keeps it only
//    when it came out the size the old box was; then it is moved to where
//    the old box sat and put in its place. A paint-only site outside every
//    boundary keeps its boxes and gets the new values.
// 4. The root box gets the new prepared tree (the next rebuild compares
//    against it); the clip, scroll and transform tables, the display list
//    and the link targets are built whole from the tree.
//
// What stays old outside the boundaries is the styled subtree each box
// carries a copy of: paint reads a box's own node only, and the boxes' own
// values there are the new ones. `MB_INCREMENTAL_CHECK=1` compares every
// such view with a whole build (D5).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::*;
use crate::layout::{BoxKey, LayoutBox};

/// What [`update_document_view`] gives back: the new view, what of the old
/// one it let go of, how the layout went, and the style pass kept for the
/// next frame with how it went (compat round 8 3단계).
pub struct Updated {
    pub view: DocumentView,
    pub husk: DocumentView,
    pub layout: PartialOutcome,
    pub kept: Option<style::KeptStyle>,
    pub restyle: Option<style::Restyle>,
}

/// How a [`update_document_view`] went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartialOutcome {
    /// Laid out again under `boundaries` boundaries; `patched` boxes
    /// outside them took paint-only values; `sites` places changed.
    Partial {
        boundaries: usize,
        patched: usize,
        sites: usize,
    },
    /// Laid out whole, and why.
    Whole(&'static str),
}

impl PartialOutcome {
    pub fn is_partial(self) -> bool {
        matches!(self, PartialOutcome::Partial { .. })
    }
}

/// The view for these inputs, built from `old` (a view of the same
/// document at the same viewport, an earlier revision or interaction
/// state) with a partial layout where the changes allow one, else whole.
/// Gives back what of `old` is let go of, to free off the frame.
#[allow(clippy::too_many_arguments)]
pub fn update_document_view(
    old: DocumentView,
    keep: StyleKeep,
    parsed_document: &dom::Document,
    stylesheets: &[css::Stylesheet],
    viewport_width: usize,
    viewport_height: usize,
    current_url: Option<&url::Url>,
    images: &HashMap<String, resource::LoadedImage>,
    interaction: style::InteractionState,
) -> Result<Updated, String> {
    let inputs = ViewInputs {
        document: parsed_document,
        viewport_width,
        viewport_height,
        current_url,
        images,
    };
    let Styled {
        tree: styled,
        reads_viewport_height: style_reads_viewport_height,
        mut times,
        lap,
        kept,
        restyle,
    } = inputs.style_keeping(stylesheets, interaction, keep)?;
    let done = |view, husk, layout| Updated {
        view,
        husk,
        layout,
        kept,
        restyle,
    };
    let prepared = layout::prepare_owned(styled);
    let mut old = old;
    // `plan` asks how a box is laid out of the new tree only.
    let plan = match layout::asking_about_one_tree(|| plan(&old.layout_root, &prepared)) {
        Ok(plan) => plan,
        Err(reason) => {
            let view = lay_out_whole(
                &inputs,
                &mut old,
                prepared,
                style_reads_viewport_height,
                &mut times,
                lap,
            );
            return Ok(done(view, old, PartialOutcome::Whole(reason)));
        }
    };
    let (relaid, relaid_records) = layout::reuse::recording(|| {
        relay_out(&inputs, &old.layout_root, &old.stretched_heights, &plan)
    });
    let relaid = match relaid {
        Ok(relaid) => relaid,
        Err(reason) => {
            drop(plan);
            let view = lay_out_whole(
                &inputs,
                &mut old,
                prepared,
                style_reads_viewport_height,
                &mut times,
                lap,
            );
            return Ok(done(view, old, PartialOutcome::Whole(reason)));
        }
    };
    let Plan {
        boundaries,
        patches,
        sites,
    } = plan;
    let outcome = PartialOutcome::Partial {
        boundaries: boundaries.len(),
        patched: patches.iter().map(|(_, paths)| paths.len()).sum(),
        sites,
    };
    drop(boundaries);

    let root_reads_viewport_height = root_reads_viewport_height(&prepared);
    let DocumentView {
        commands,
        links,
        mut layout_root,
        clips,
        scrolls,
        transforms,
        reads_viewport_height,
        style_reads_viewport_height: _,
        document_height,
        build_times,
        mut stretched_heights,
        layout_records,
        images_key,
    } = old;
    // Heights kept for boxes laid out again are the new layout's.
    for (_, new_box) in &relaid.boxes {
        let mut stack = vec![new_box];
        while let Some(b) = stack.pop() {
            if let Some(key) = b.styled_node().map(BoxKey::of) {
                stretched_heights.remove(&key);
            }
            stack.extend(b.children.iter());
        }
    }
    stretched_heights.extend(relaid.heights);
    let mut let_go = Vec::with_capacity(relaid.boxes.len());
    for (path, new_box) in relaid.boxes {
        let slot = box_at_mut(&mut layout_root, &path).expect("a planned path");
        let_go.push(std::mem::replace(slot, new_box));
    }
    for (new, paths) in patches {
        for path in paths {
            if let Some(node) = box_at_mut(&mut layout_root, &path).and_then(styled_node_mut) {
                let node = node.own_mut();
                node.specified_values = new.specified_values.clone();
                // A text box holds its line's text: only an element's
                // attributes are taken.
                if matches!(new.node_type, dom::NodeType::Element(_)) {
                    node.node_type = new.node_type.clone();
                }
            }
        }
    }
    let husk_root = match styled_node_mut(&mut layout_root) {
        Some(root) => std::mem::replace(root, prepared),
        None => prepared,
    };
    let lap = split(lap, &mut times.layout_ms);
    let mut view = inputs.finish(
        layout_root,
        reads_viewport_height || root_reads_viewport_height || relaid.read_viewport_height,
        style_reads_viewport_height,
        &mut times,
        lap,
    );
    view.stretched_heights = stretched_heights;
    // The boxes outside the boundaries stand, with their records; the
    // boundaries' come new.
    view.layout_records = layout_records.updated_with(relaid_records);
    view.images_key = images_key;
    let husk = DocumentView {
        commands,
        links,
        layout_root: LayoutBox {
            box_type: layout::BoxType::BlockNode(husk_root),
            dimensions: layout::Dimensions::default(),
            children: let_go,
        },
        clips,
        scrolls,
        transforms,
        reads_viewport_height,
        style_reads_viewport_height,
        document_height,
        build_times,
        stretched_heights: HashMap::new(),
        layout_records: layout::reuse::Records::default(),
        images_key: 0,
    };
    Ok(done(view, husk, outcome))
}

/// A whole layout of `prepared` after a frame that could not lay out
/// partly: with the layout cache on (`layout::reuse`, compat round 9
/// 2단계 C1), the boxes that hold no change come from `old`'s tree (what
/// is left of it stays in `old`, to free); under `MB_PROFILE` the reuse
/// line says how the measure time split (C0).
fn lay_out_whole(
    inputs: &ViewInputs<'_>,
    old: &mut DocumentView,
    prepared: style::StyledNode,
    style_reads_viewport_height: bool,
    times: &mut BuildTimes,
    lap: std::time::Instant,
) -> DocumentView {
    let reuse = layout::reuse::enabled()
        && !old.layout_records.is_empty()
        && old.images_key == inputs.images_key();
    let changed = (reuse || profile::enabled())
        .then(|| changed_since(&old.layout_root, &prepared))
        .flatten();
    let lay_out =
        || inputs.lay_out_prepared_and_finish(prepared, style_reads_viewport_height, times, lap);
    match changed {
        Some(changed) if reuse => {
            let root = std::mem::replace(
                &mut old.layout_root,
                LayoutBox {
                    box_type: layout::BoxType::AnonymousBlock,
                    dimensions: layout::Dimensions::default(),
                    children: Vec::new(),
                },
            );
            let records = std::mem::take(&mut old.layout_records);
            let (view, left, _) = layout::reuse::with_source(
                layout::reuse::Source::new(root, records),
                changed,
                lay_out,
            );
            old.layout_root = left;
            view
        }
        Some(changed) => layout::reuse::with_changed(changed, lay_out),
        None => lay_out(),
    }
}

/// Which nodes changed from the tree `old_root` was laid out from to
/// `new_root` (`None` when the trees can't be compared).
fn changed_since(
    old_root: &LayoutBox,
    new_root: &style::StyledNode,
) -> Option<layout::reuse::Changed> {
    let sites = sites(old_root.styled_node()?, new_root).ok()?;
    let mut changed = layout::reuse::Changed::default();
    for site in &sites {
        changed
            .chain
            .extend(site.chain.iter().map(|node| BoxKey::of(node)));
        if site.kind != SiteKind::Paint
            && let Some(node) = site.chain.last()
        {
            changed.blocking.insert(BoxKey::of(node));
        }
    }
    Some(changed)
}

/// Where the old tree is laid out again and patched.
#[derive(Default)]
struct Plan<'o, 'n> {
    /// Each boundary's box path in the old tree and its styled node in the
    /// new tree and in the old.
    boundaries: Vec<Boundary<'o, 'n>>,
    /// The new node (paint-only values, attributes layout never reads)
    /// for the boxes at these paths (outside every boundary).
    patches: Vec<(&'n style::StyledNode, Vec<Vec<usize>>)>,
    sites: usize,
}

struct Boundary<'o, 'n> {
    path: Vec<usize>,
    new: &'n style::StyledNode,
    old: &'o style::StyledNode,
    /// An ancestor is one taffy hands to the legacy paths (a table cell,
    /// a grid with template areas…): the box was laid out by them, and is
    /// laid out alone by them again (`layout::lays_out_natively`).
    legacy: bool,
}

/// A place where the new styled tree differs from the old.
struct Site<'o, 'n> {
    /// The new tree's nodes from the root down to the site.
    chain: Vec<&'n style::StyledNode>,
    /// The old tree's (the same places: above a site nothing differs).
    old_chain: Vec<&'o style::StyledNode>,
    kind: SiteKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SiteKind {
    /// The node's own values changed, in a way layout reads (or its text,
    /// attributes, generated content): its boundary is above it.
    Own,
    /// Its children changed (came, went, reordered): the node can be the
    /// boundary.
    Children,
    /// Only paint-only values of its own.
    Paint,
}

fn styled_node_mut(layout_box: &mut LayoutBox) -> Option<&mut style::StyledNode> {
    match &mut layout_box.box_type {
        layout::BoxType::BlockNode(node)
        | layout::BoxType::FlexNode(node)
        | layout::BoxType::GridNode(node)
        | layout::BoxType::TableNode(node) => Some(node),
        layout::BoxType::AnonymousBlock => None,
    }
}

fn box_at<'a>(root: &'a LayoutBox, path: &[usize]) -> Option<&'a LayoutBox> {
    path.iter()
        .try_fold(root, |layout_box, &i| layout_box.children.get(i))
}

fn box_at_mut<'a>(root: &'a mut LayoutBox, path: &[usize]) -> Option<&'a mut LayoutBox> {
    path.iter()
        .try_fold(root, |layout_box, &i| layout_box.children.get_mut(i))
}

/// Attributes layout never reads: they reach a box only through the
/// selectors that match them (the values) or the document (link targets).
fn attribute_layout_ignores(name: &str) -> bool {
    matches!(
        name,
        "class" | "id" | "style" | "title" | "role" | "tabindex" | "href" | "target" | "rel"
    ) || name.starts_with("data-")
        || name.starts_with("aria-")
}

/// Whether two nodes are the same node in what layout reads of it apart
/// from its values: the same text, the same tag, attributes that differ
/// only where layout never reads.
fn same_node_for_layout(old: &dom::NodeType, new: &dom::NodeType) -> bool {
    match (old, new) {
        (dom::NodeType::Element(a), dom::NodeType::Element(b)) => {
            a.tag_name == b.tag_name
                && a.attributes
                    .iter()
                    .filter(|(name, _)| !attribute_layout_ignores(name))
                    .eq(b
                        .attributes
                        .iter()
                        .filter(|(name, _)| !attribute_layout_ignores(name)))
        }
        _ => old == new,
    }
}

/// Whether two nodes differ in anything besides their values, their
/// children and attributes layout never reads.
fn own_differs(old: &style::StyledNode, new: &style::StyledNode) -> bool {
    !same_node_for_layout(&old.node_type, &new.node_type)
        || old.generated != new.generated
        || old.svg != new.svg
        || old.contents_ancestors != new.contents_ancestors
        || old.pseudo != new.pseudo
}

/// Whether any value that differs between `old` and `new` reaches layout.
fn values_reach_layout(old: &style::PropertyMap, new: &style::PropertyMap) -> bool {
    let differs = |name: &String| old.get(name) != new.get(name);
    old.keys()
        .chain(new.keys().filter(|name| !old.contains_key(name)))
        .filter(|name| differs(name))
        .any(|name| style::property_effect(name) != style::PropertyEffect::Paint)
}

/// Whether every value that differs is one children inherit (and not a
/// text decoration, which reaches the text below without inheriting).
fn only_inherited_values_differ(old: &style::PropertyMap, new: &style::PropertyMap) -> bool {
    let differs = |name: &String| old.get(name) != new.get(name);
    old.keys()
        .chain(new.keys().filter(|name| !old.contains_key(name)))
        .filter(|name| differs(name))
        .all(|name| style::is_inherited(name) && !name.starts_with("text-decoration"))
}

/// Every place the new prepared tree differs from the old one. `Err` when
/// the roots are different nodes.
fn sites<'o, 'n>(
    old: &'o style::StyledNode,
    new: &'n style::StyledNode,
) -> Result<Vec<Site<'o, 'n>>, &'static str> {
    if BoxKey::of(old) != BoxKey::of(new) {
        return Err("another root");
    }
    let mut out = Vec::new();
    // Iterative walk (trees can be very deep): (old, new, depth), with
    // the new chain kept alongside.
    let mut chain: Vec<&'n style::StyledNode> = Vec::new();
    let mut old_chain: Vec<&'o style::StyledNode> = Vec::new();
    let mut stack: Vec<(&'o style::StyledNode, &'n style::StyledNode, usize)> = vec![(old, new, 0)];
    while let Some((old, new, depth)) = stack.pop() {
        chain.truncate(depth);
        chain.push(new);
        old_chain.truncate(depth);
        old_chain.push(old);
        if hidden_both_times(old, new, &chain) {
            continue;
        }
        // (A node the style pass kept is the same one, shared.)
        let kept = Arc::ptr_eq(&old.own, &new.own);
        if !kept && own_differs(old, new) {
            out.push(Site {
                chain: chain.clone(),
                old_chain: old_chain.clone(),
                kind: SiteKind::Own,
            });
            continue;
        }
        if !kept && (old.specified_values != new.specified_values || old.node_type != new.node_type)
        {
            if values_reach_layout(&old.specified_values, &new.specified_values) {
                out.push(Site {
                    chain: chain.clone(),
                    old_chain: old_chain.clone(),
                    kind: SiteKind::Own,
                });
                continue;
            }
            out.push(Site {
                chain: chain.clone(),
                old_chain: old_chain.clone(),
                kind: SiteKind::Paint,
            });
        }
        let same_children = old.children.len() == new.children.len()
            && old
                .children
                .iter()
                .zip(&new.children)
                .all(|(a, b)| BoxKey::of(a) == BoxKey::of(b));
        if !same_children {
            out.push(Site {
                chain: chain.clone(),
                old_chain: old_chain.clone(),
                kind: SiteKind::Children,
            });
            continue;
        }
        for (a, b) in old.children.iter().zip(&new.children).rev() {
            stack.push((a, b, depth + 1));
        }
    }
    Ok(out)
}

/// `display: none` in the old tree and in the new: no box comes from it
/// or anything under it, so what changed there changes no layout and no
/// paint (enwiki's titlebar contents button, hidden at 1280, flips a class
/// on its label as the page scrolls). The new values still reach the
/// view's tree, which the root box takes whole. Not under a `<select>`,
/// whose box shows its options' text.
fn hidden_both_times(
    old: &style::StyledNode,
    new: &style::StyledNode,
    chain: &[&style::StyledNode],
) -> bool {
    layout::is_display_none(old)
        && layout::is_display_none(new)
        && BoxKey::of(old) == BoxKey::of(new)
        && !chain.iter().any(
            |node| matches!(&node.node_type, dom::NodeType::Element(e) if e.tag_name == "select"),
        )
}

/// Each key's box paths in `root`.
fn box_paths(root: &LayoutBox) -> HashMap<BoxKey, Vec<Vec<usize>>> {
    let mut out: HashMap<BoxKey, Vec<Vec<usize>>> = HashMap::new();
    let mut stack: Vec<(&LayoutBox, Vec<usize>)> = vec![(root, Vec::new())];
    while let Some((layout_box, path)) = stack.pop() {
        for (i, child) in layout_box.children.iter().enumerate() {
            let mut child_path = path.clone();
            child_path.push(i);
            stack.push((child, child_path));
        }
        if let Some(key) = layout_box.styled_node().map(BoxKey::of) {
            out.entry(key).or_default().push(path);
        }
    }
    out
}

/// No descendant of `node` is placed against something outside it — no
/// fixed box, no absolute one unless `node` is positioned — and, when its
/// height comes from its content, none sizes a height by a percentage
/// (laid out alone, the boundary has no height a parent gave it).
fn new_subtree_holds(node: &style::StyledNode) -> bool {
    let keyword = |n: &style::StyledNode, name: &str| match n.value(name) {
        Some(css::Value::Keyword(k)) => Some(k.to_ascii_lowercase()),
        _ => None,
    };
    let positioned = matches!(
        keyword(node, "position").as_deref(),
        Some("relative" | "sticky")
    );
    let height_from_content = height_is_auto(node);
    let reads_percent = |n: &style::StyledNode| {
        ["height", "min-height", "max-height"]
            .iter()
            .any(|name| match n.value(name) {
                Some(css::Value::Length(_, css::Unit::Percent)) => true,
                Some(css::Value::Calc(calc)) => calc.has_percent(),
                _ => false,
            })
    };
    if height_from_content && reads_percent(node) {
        return false;
    }
    let mut stack: Vec<&style::StyledNode> = node.children.iter().collect();
    while let Some(n) = stack.pop() {
        match keyword(n, "position").as_deref() {
            Some("fixed") => return false,
            Some("absolute") if !positioned => return false,
            _ => {}
        }
        if height_from_content && reads_percent(n) {
            return false;
        }
        stack.extend(n.children.iter());
    }
    true
}

fn height_is_auto(node: &style::StyledNode) -> bool {
    match node.value("height") {
        None => true,
        Some(css::Value::Keyword(k)) => k.eq_ignore_ascii_case("auto"),
        _ => false,
    }
}

fn plan<'o, 'n>(
    old_root: &'o LayoutBox,
    new_root: &'n style::StyledNode,
) -> Result<Plan<'o, 'n>, &'static str> {
    let old_styled = old_root.styled_node().ok_or("no styled root")?;
    // No site: the layout stands as it was (a rule matched and changed
    // nothing).
    let sites = sites(old_styled, new_root)?;
    let paths = box_paths(old_root);
    let mut boundary_memo: HashMap<Vec<usize>, bool> = HashMap::new();
    let mut boundaries: Vec<Boundary<'o, 'n>> = Vec::new();
    let mut seen: HashSet<Vec<usize>> = HashSet::new();
    let mut grids = boundary::GridMemo::new();
    // Each new-tree ancestor's (laid out natively, clamps lines) — once,
    // however many sites share it (`is_native_block` reads its children).
    let mut ancestor_memo: HashMap<*const style::StyledNode, (bool, bool)> = HashMap::new();
    let mut paint_sites: Vec<&Site<'o, 'n>> = Vec::new();
    for site in &sites {
        let node = *site.chain.last().expect("a site has a node");
        let kind = match site.kind {
            // A box-less element whose inherited values alone changed
            // paints nothing itself: what inherited them has a site of its
            // own. Anything else without a box reaches whatever paints it:
            // its parent's content.
            SiteKind::Paint if !paths.contains_key(&BoxKey::of(node)) => {
                let old = *site.old_chain.last().expect("a site has a node");
                if only_inherited_values_differ(&old.specified_values, &node.specified_values) {
                    continue;
                }
                SiteKind::Children
            }
            kind => kind,
        };
        if kind == SiteKind::Paint {
            paint_sites.push(site);
            continue;
        }
        // The deepest node of the chain with one box (at or above the
        // site; above it when its own values changed).
        let last = match kind {
            SiteKind::Own => site.chain.len().checked_sub(2),
            _ => site.chain.len().checked_sub(1),
        };
        let Some(last) = last else {
            return Err("the root changed");
        };
        // Over each node's ancestors (`above[i]` for `chain[i]`): one laid
        // out by the legacy paths, one that clamps lines.
        let mut above = Vec::with_capacity(site.chain.len());
        let (mut legacy, mut clamped) = (false, false);
        let mut holds_items = false;
        for a in &site.chain {
            // (So is all in a box on a line: a button, an inline-block.)
            legacy |= !holds_items && layout::is_inline_level(a);
            holds_items = layout::is_flex_or_grid_container(a);
            above.push((legacy, clamped));
            let (native, clamps) = *ancestor_memo
                .entry(*a as *const style::StyledNode)
                .or_insert_with(|| (layout::lays_out_natively(a), layout::clamps_lines(a)));
            legacy |= !native;
            clamped |= clamps;
        }
        let found = (0..=last).rev().find_map(|i| {
            let (node, old) = (site.chain[i], site.old_chain[i]);
            let key = BoxKey::of(node);
            let box_path = match paths.get(&key).map(Vec::as_slice) {
                Some([one]) => one,
                _ => return None,
            };
            let holds = *boundary_memo.entry(box_path.clone()).or_insert_with(|| {
                let mut ancestors = Vec::with_capacity(box_path.len());
                let mut at = old_root;
                for &step in box_path {
                    ancestors.push(at);
                    at = &at.children[step];
                }
                boundary::is_boundary(at, &ancestors, &mut grids)
                    && boundary::is_layout_boundary_style(node)
                    && new_subtree_holds(node)
            });
            // A clamping ancestor rewrites the text boxes below it after
            // laying them out: the boundary has to be at or above it.
            let (legacy, clamped) = above[i];
            (holds && !clamped).then(|| Boundary {
                path: box_path.clone(),
                new: node,
                old,
                legacy,
            })
        });
        let Some(found) = found else {
            return Err("a change with no boundary above it");
        };
        if seen.insert(found.path.clone()) {
            boundaries.push(found);
        }
    }
    // A boundary inside another is laid out with it. In path order an
    // ancestor comes first and its descendants right after it: one sweep.
    boundaries.sort_by(|a, b| a.path.cmp(&b.path));
    let mut kept: Vec<Boundary<'o, 'n>> = Vec::with_capacity(boundaries.len());
    for boundary in boundaries {
        if kept
            .last()
            .is_some_and(|outer| boundary.path.starts_with(&outer.path))
        {
            continue;
        }
        kept.push(boundary);
    }
    let boundaries = kept;
    // A path is inside a boundary when one of its prefixes is one.
    let boundary_paths: HashSet<&[usize]> = boundaries.iter().map(|b| b.path.as_slice()).collect();
    let inside_a_boundary =
        |path: &[usize]| (0..=path.len()).any(|n| boundary_paths.contains(&path[..n]));
    let mut patches = Vec::new();
    let mut patched_keys: HashSet<BoxKey> = HashSet::new();
    for site in paint_sites {
        let node = *site.chain.last().expect("a site has a node");
        let key = BoxKey::of(node);
        if !patched_keys.insert(key) {
            continue;
        }
        let outside: Vec<Vec<usize>> = paths[&key]
            .iter()
            .filter(|path| !inside_a_boundary(path))
            .cloned()
            .collect();
        if !outside.is_empty() {
            patches.push((node, outside));
        }
    }
    Ok(Plan {
        boundaries,
        patches,
        sites: sites.len(),
    })
}

/// The boundaries laid out again, each moved to where its old box sat.
struct Relaid {
    boxes: Vec<(Vec<usize>, LayoutBox)>,
    /// The content height of each stretched boundary laid out alone.
    heights: HashMap<BoxKey, f32>,
    read_viewport_height: bool,
}

fn border_box(layout_box: &LayoutBox) -> layout::Rect {
    let d = &layout_box.dimensions;
    layout::Rect {
        x: d.content.x - d.padding.left - d.border.left,
        y: d.content.y - d.padding.top - d.border.top,
        width: d.content.width + d.padding.left + d.padding.right + d.border.left + d.border.right,
        height: d.content.height
            + d.padding.top
            + d.padding.bottom
            + d.border.top
            + d.border.bottom,
    }
}

fn same(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn same_edges(a: &layout::EdgeSizes, b: &layout::EdgeSizes) -> bool {
    same(a.left, b.left) && same(a.right, b.right) && same(a.top, b.top) && same(a.bottom, b.bottom)
}

/// Whether `layout_box` is a grid item stretched to its row's height
/// (`align-self` stretch, `height: auto`): its height is the row's, which
/// its content is only one of the contributions to.
fn stretched_in_its_row(
    parent: Option<&LayoutBox>,
    node: &style::StyledNode,
    legacy: bool,
) -> bool {
    let Some(layout::BoxType::GridNode(grid)) = parent.map(|p| &p.box_type) else {
        return false;
    };
    let keyword = |n: &style::StyledNode, name: &str| match n.value(name) {
        Some(css::Value::Keyword(k)) => Some(k.to_ascii_lowercase()),
        _ => None,
    };
    let auto_margin = |name: &str| keyword(node, name).as_deref() == Some("auto");
    // (In the legacy grid what `align-self` puts somewhere isn't stretched
    // either: it comes out at another size, the result check.)
    height_is_auto(node)
        && (legacy
            || !auto_margin("margin-top")
                && !auto_margin("margin-bottom")
                && match keyword(node, "align-self").as_deref() {
                    None | Some("auto") => keyword(grid, "align-items")
                        .as_deref()
                        .is_none_or(|a| matches!(a, "normal" | "stretch")),
                    Some(a) => matches!(a, "normal" | "stretch"),
                })
}

/// Whether the row of `item`, a box in the grid `layout_box` that is in `around`,
/// may be taller than what is in it: `auto` rows share what is left of a height
/// that the grid has from elsewhere (css-grid §12.8), so each is as tall as its
/// content and that share. (Nothing is left where what is in a box [`beside`] it
/// is as tall as that.)
fn row_may_take_a_share(
    layout_box: &LayoutBox,
    around: Option<&LayoutBox>,
    item: &LayoutBox,
) -> bool {
    let layout::BoxType::GridNode(grid) = &layout_box.box_type else {
        return false;
    };
    let is_item = around.is_some_and(|around| {
        (around.styled_node()).is_some_and(layout::is_flex_or_grid_container)
    });
    let least = match grid.value("min-height") {
        None | Some(css::Value::Keyword(_)) => 0.0,
        Some(css::Value::Length(px, css::Unit::Px)) => *px,
        Some(_) => f32::INFINITY,
    };
    let content = layout_box.dimensions.content;
    // (`min-height` may be of the border box, which is taller.)
    if !is_item && height_is_auto(grid) && content.height > least + 0.01 {
        return false;
    }
    let row = border_box(item);
    let is_the_only_row =
        same(row.y, content.y) && same(row.y + row.height, content.y + content.height);
    // (An `fr` row leaves nothing to the others, unless it is less than 1.)
    let is_flexible = |track: &css::TrackSize| {
        matches!(
            track,
            css::TrackSize::Fraction(weight)
            | css::TrackSize::MinMax(_, css::TrackBreadth::Fraction(weight)) if *weight >= 1.0
        )
    };
    // (One row alone gets all that is left, whatever is in it.)
    let is_said = matches!(grid.value("grid-template-rows"), Some(css::Value::TrackList(rows))
    if rows.auto_repeat.is_none()
        && (rows.tracks.iter().any(is_flexible) || {
            let is_px = |row: &&css::TrackSize| matches!(row, css::TrackSize::Length(..));
            let of_content = rows.tracks.len() - rows.tracks.iter().filter(is_px).count();
            let tops = layout_box.children.iter().map(|b| border_box(b).y.to_bits());
            let count = tops.collect::<std::collections::HashSet<_>>().len();
            of_content < 2 && !rows.tracks.is_empty() && count <= rows.tracks.len()
        }));
    let keeps_rows = matches!(grid.value("align-content"), Some(css::Value::Keyword(k))
        if !matches!(k.as_str(), "normal" | "stretch" | "baseline"));
    !(is_the_only_row || is_said || keeps_rows)
}

/// The boxes in the row of `item` of the grid `layout_box` that are as tall as it.
fn beside<'a>(
    layout_box: &'a LayoutBox,
    item: &'a LayoutBox,
) -> impl Iterator<Item = &'a LayoutBox> {
    let row = border_box(item);
    layout_box.children.iter().filter(move |other| {
        let other_box = border_box(other);
        !std::ptr::eq(*other, item)
            && same(other_box.y, row.y)
            && same(other_box.height, row.height)
            && other
                .styled_node()
                .is_some_and(|node| !layout::is_out_of_flow(node))
    })
}

/// Lays `node` out alone with its border box `width` wide — and `height`
/// tall when given — and no margins: what its parent decided for it.
fn lay_out_alone(
    inputs: &ViewInputs<'_>,
    node: &style::StyledNode,
    width: f32,
    height: Option<f32>,
    legacy: bool,
) -> (LayoutBox, bool) {
    let px = |v: f32| css::Value::Length(v, css::Unit::Px);
    let mut overrides: Vec<(&str, css::Value)> = vec![
        ("box-sizing", css::Value::Keyword("border-box".into())),
        ("width", px(width)),
        ("min-width", px(0.0)),
        ("max-width", css::Value::Keyword("none".into())),
        ("margin-top", px(0.0)),
        ("margin-right", px(0.0)),
        ("margin-bottom", px(0.0)),
        ("margin-left", px(0.0)),
    ];
    if let Some(height) = height {
        overrides.extend([
            ("height", px(height)),
            ("min-height", px(0.0)),
            ("max-height", css::Value::Keyword("none".into())),
        ]);
    }
    let mut alone = node.clone();
    let values = &mut alone.own_mut().specified_values;
    for (name, value) in overrides {
        values.insert(name.to_string(), value);
    }
    // A subtree of a prepared tree: not prepared again.
    inputs.with_layout_context(|| {
        if legacy {
            layout::layout_prepared_tree_legacy(&alone, width)
        } else {
            layout::layout_prepared_tree(&alone, width, None)
        }
    })
}

fn relay_out(
    inputs: &ViewInputs<'_>,
    old_root: &LayoutBox,
    old_heights: &HashMap<BoxKey, f32>,
    plan: &Plan<'_, '_>,
) -> Result<Relaid, &'static str> {
    let mut boxes = Vec::with_capacity(plan.boundaries.len());
    let mut heights = HashMap::new();
    let mut read_viewport_height = false;
    for boundary in &plan.boundaries {
        let path = &boundary.path;
        let old_box = box_at(old_root, path).ok_or("a boundary path that isn't there")?;
        let parent = path
            .split_last()
            .and_then(|(_, above)| box_at(old_root, above));
        let old_border = border_box(old_box);
        let fixed_height = !height_is_auto(boundary.new);
        let (mut laid, read_height) = if fixed_height {
            lay_out_alone(
                inputs,
                boundary.new,
                old_border.width,
                Some(old_border.height),
                boundary.legacy,
            )
        } else if stretched_in_its_row(parent, boundary.new, boundary.legacy) {
            // Its row is as tall as before if its content didn't grow past
            // it, and it didn't shrink from being what made the row that
            // tall (the content height laid out alone, kept from the last
            // time, else measured on the old tree).
            let (content, read) = lay_out_alone(
                inputs,
                boundary.new,
                old_border.width,
                None,
                boundary.legacy,
            );
            read_viewport_height |= read;
            let content_height = border_box(&content).height;
            heights.insert(BoxKey::of(boundary.new), content_height);
            if content_height > old_border.height + 0.01 {
                return Err("a boundary changed size");
            }
            let is_as_tall = same(content_height, old_border.height);
            let around = path.len().checked_sub(2).map(|above| &path[..above]);
            let around = around.and_then(|above| box_at(old_root, above));
            let shares = !boundary.legacy
                && parent.is_some_and(|grid| row_may_take_a_share(grid, around, old_box));
            if !is_as_tall || shares {
                let key = BoxKey::of(boundary.old);
                let old_content = match old_heights.get(&key) {
                    Some(height) => *height,
                    None => {
                        let (old_alone, read) = lay_out_alone(
                            inputs,
                            boundary.old,
                            old_border.width,
                            None,
                            boundary.legacy,
                        );
                        read_viewport_height |= read;
                        border_box(&old_alone).height
                    }
                };
                if !is_as_tall && old_content >= old_border.height - 0.01 {
                    return Err("a stretched boundary was its row's tallest");
                }
                let is_full = |other: &LayoutBox| {
                    let Some(node) = other.styled_node() else {
                        return false;
                    };
                    let other = border_box(other);
                    if !height_is_auto(node) {
                        let height = node.value("height");
                        return matches!(height, Some(css::Value::Length(_, css::Unit::Px)));
                    }
                    let (alone, read) = lay_out_alone(inputs, node, other.width, None, false);
                    read_viewport_height |= read;
                    same(border_box(&alone).height, other.height)
                };
                if shares
                    && !same(content_height, old_content)
                    && !parent.is_some_and(|grid| beside(grid, old_box).any(is_full))
                {
                    return Err("a stretched boundary's row takes a share of its grid's height");
                }
            }
            if is_as_tall {
                (content, false)
            } else {
                if boundary.legacy {
                    // The legacy grid grows the item's content box after
                    // laying it out at its content height.
                    let mut grown = content;
                    grown.dimensions.content.height += old_border.height - content_height;
                    (grown, false)
                } else {
                    lay_out_alone(
                        inputs,
                        boundary.new,
                        old_border.width,
                        Some(old_border.height),
                        boundary.legacy,
                    )
                }
            }
        } else {
            lay_out_alone(
                inputs,
                boundary.new,
                old_border.width,
                None,
                boundary.legacy,
            )
        };
        read_viewport_height |= read_height;
        // The result check: the same box, the same size.
        let new_border = border_box(&laid);
        if std::mem::discriminant(&laid.box_type) != std::mem::discriminant(&old_box.box_type)
            || !same(new_border.width, old_border.width)
            || !same(new_border.height, old_border.height)
            || !same_edges(&laid.dimensions.padding, &old_box.dimensions.padding)
            || !same_edges(&laid.dimensions.border, &old_box.dimensions.border)
        {
            return Err("a boundary changed size");
        }
        // Its own node as styled (the overrides were for this layout only)
        // and its margins as its parent placed it.
        if let Some(own) = styled_node_mut(&mut laid) {
            own.own = Arc::clone(&boundary.new.own);
        }
        laid.dimensions.margin = old_box.dimensions.margin;
        let (dx, dy) = (old_border.x - new_border.x, old_border.y - new_border.y);
        if !layout::far_from_the_coordinate_limit(&laid, dx, dy) {
            return Err("a boundary reaches toward the coordinate limit");
        }
        layout::shift_layout_subtree(&mut laid, dx, dy);
        boxes.push((path.clone(), laid));
    }
    Ok(Relaid {
        boxes,
        heights,
        read_viewport_height,
    })
}

/// Whether two values print the same but for their numbers, and every
/// number within a thousandth of a pixel of its counterpart — what a
/// partial layout's view is held to against a whole build's. It lays a
/// subtree out from its own origin and moves it to where the old box sat,
/// so its coordinates are summed in another order than a whole layout's
/// (`1070.2004` against `1070.2003`): the same layout, not the same bits.
/// `Err` shows where they part.
/// How far apart, relative to their size, two numbers may be for
/// [`same_but_rounding`]: 2⁻²⁰, eight units in the last place of an `f32`.
const LAST_BITS: f64 = 1.0 / 1_048_576.0;

pub fn same_but_rounding<T: std::fmt::Debug>(a: &T, b: &T) -> Result<(), String> {
    rounding_gap(a, b).map(|_| ())
}

/// [`same_but_rounding`] with what it let through: `None` when the two
/// print the same, else the largest gap between two numbers and the value
/// it was at (compat round 9 2단계 C1 — so a check can tell "the same"
/// from "the same but for the last bits").
pub fn rounding_gap<T: std::fmt::Debug>(a: &T, b: &T) -> Result<Option<(f64, f64)>, String> {
    let (a, b) = (format!("{a:?}"), format!("{b:?}"));
    if a == b {
        return Ok(None);
    }
    fn tokens(text: &str) -> Vec<(bool, &str)> {
        // (is a number, text); a number is digits with an optional sign,
        // point and exponent.
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            // A quoted string (text, a URL) is compared as it is: its
            // digits are not coordinates.
            if bytes[i] == b'"' {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(bytes.len());
                out.push((false, &text[start..i]));
                continue;
            }
            let starts_number = bytes[i].is_ascii_digit()
                || (bytes[i] == b'-' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit));
            let start = i;
            if starts_number {
                i += 1;
                while i < bytes.len()
                    && (bytes[i].is_ascii_digit()
                        || bytes[i] == b'.'
                        || bytes[i] == b'e'
                        || (bytes[i] == b'-' && bytes[i - 1] == b'e'))
                {
                    i += 1;
                }
                out.push((true, &text[start..i]));
            } else {
                while i < bytes.len()
                    && bytes[i] != b'"'
                    && !bytes[i].is_ascii_digit()
                    && !(bytes[i] == b'-' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
                {
                    i += 1;
                }
                out.push((false, &text[start..i]));
            }
        }
        out
    }
    let (ta, tb) = (tokens(&a), tokens(&b));
    let context = |tokens: &[(bool, &str)], at: usize| {
        tokens[at.saturating_sub(12)..(at + 4).min(tokens.len())]
            .iter()
            .map(|(_, t)| *t)
            .collect::<String>()
    };
    if ta.len() != tb.len() {
        let at = ta
            .iter()
            .zip(&tb)
            .position(|(x, y)| x.0 != y.0 || (!x.0 && x.1 != y.1))
            .unwrap_or(ta.len().min(tb.len()));
        return Err(format!("{} against {}", context(&ta, at), context(&tb, at)));
    }
    let mut largest: Option<(f64, f64)> = None;
    for (at, (x, y)) in ta.iter().zip(&tb).enumerate() {
        let same = match (x, y) {
            ((true, x), (true, y)) => match (x.parse::<f64>(), y.parse::<f64>()) {
                // The last bits of an `f32`: a thousandth of a pixel, or
                // a few units in the last place of a large coordinate
                // (at y ≈ 100,000 one unit is 0.0078 — r9-11, kowiki).
                (Ok(x), Ok(y)) => {
                    let gap = (x - y).abs();
                    if gap > 0.0 && largest.is_none_or(|(g, _)| gap > g) {
                        largest = Some((gap, x));
                    }
                    gap <= (x.abs().max(y.abs()) * LAST_BITS).max(0.001)
                }
                _ => x == y,
            },
            ((false, x), (false, y)) => x == y,
            _ => false,
        };
        if !same {
            return Err(format!("{} against {}", context(&ta, at), context(&tb, at)));
        }
    }
    Ok(largest)
}
