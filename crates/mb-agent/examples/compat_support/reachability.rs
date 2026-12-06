use super::*;

/// Round 4 P1/P2 for one page.
#[derive(Default)]
pub(super) struct Reachability {
    pub(super) hidden_visibility: usize,
    pub(super) pointer_none: usize,
    pub(super) total: usize,
    pub(super) ours: usize,
    pub(super) hidden: usize,
    pub(super) clipped: usize,
    /// Round 5 P2: `clipped` = `clipped5` + `scrollable`.
    pub(super) clipped5: usize,
    pub(super) scrollable: usize,
    /// Round 5 1c `②s`: the `scrollable` ones the click's own scroll and
    /// hit test reach (`ReachContext::scrollable_reaches`).
    pub(super) scrollable_reached: usize,
    pub(super) offscreen_x: usize,
    pub(super) offscreen_x_ours: usize,
    pub(super) intercepted: usize,
    pub(super) intercepted_ours: usize,
    /// The same two under the first frozen P2b table (no vertical row —
    /// kept beside the new definition, round-3 5r style).
    pub(super) ours_p2b0: usize,
    pub(super) intercepted_ours_p2b0: usize,
    /// Intercepted elements wholly above the page top (the vertical row).
    pub(super) above_page: usize,
    pub(super) pointer_none_overlay: usize,
    pub(super) z_order: usize,
    pub(super) other: usize,
    /// Diagnostic splits of `other` (not new categories): the point hits
    /// no box at all (the element is above the page top — skip links at
    /// `top: -100px`), or hits an ancestor of the element (the point falls
    /// in a gap of its boxes: a wrapped inline's union, its border).
    pub(super) other_no_hit: usize,
    pub(super) other_ancestor: usize,
    /// Round 5 D9 ②′ rule 5b: the ours `hidden` / `clipped` (round 5
    /// definition) / `offscreen_x` / `intercepted` counts without the
    /// elements the click reaches through a label, and how many those were.
    pub(super) hidden5b: usize,
    pub(super) clipped5b: usize,
    pub(super) offscreen_x5b: usize,
    pub(super) intercepted5b: usize,
    pub(super) label_reached: usize,
    /// Round 6 P3 (D8): `intercepted5b` with an element that is itself
    /// `pointer-events: none` counted browser-too (5차 apple 11 — the
    /// person's judgement, now the tool's).
    pub(super) intercepted6: usize,
    /// Of `intercepted5b`, the ones P3 moves to browser-too.
    pub(super) self_pointer_none: usize,
    /// `key<TAB>category[:cause]<TAB>ours|browser-too` per unreachable
    /// element (`unreachable.txt`).
    pub(super) unreachable: String,
    /// The key of every observed element (`element_keys.txt`), so a diff can
    /// tell "newly unreachable" from "new".
    pub(super) keys: String,
    /// Lines for `summary.txt`.
    pub(super) summary: String,
}

/// `revealed(element, hider)`: the pseudo whose rule shows `element` when
/// `hider` (the node whose `visibility` hides it) is hovered / focused.
pub(super) fn reachability(
    document: &Document,
    whole: &Observation,
    ctx: &ReachContext,
    revealed: &dyn Fn(NodeId, NodeId) -> Option<&'static str>,
) -> Reachability {
    let mut r = Reachability::default();
    let mut hidden_samples = Vec::new();
    let mut intercepted_samples = Vec::new();
    // Round 6 P3: the elements it moves to browser-too (summary only).
    let mut moved6_samples = Vec::new();
    let mut tested_hiders: BTreeMap<NodeId, Option<&'static str>> = BTreeMap::new();
    for element in &whole.elements {
        let key = element_key(document, element.id, element.role.as_str(), &element.name);
        let _ = writeln!(r.keys, "{key}");
        let hidden_visibility = ctx.visibility_hidden(element.id);
        r.hidden_visibility += usize::from(hidden_visibility);
        r.pointer_none += usize::from(ctx.pointer_events_none(element.id));
        if hidden_visibility && hidden_samples.len() < 40 {
            // Restyling is a whole style pass: only the samples' hiders,
            // at most 20 of them.
            let mark = match hider(document, ctx, element.id) {
                None => String::new(),
                Some(h) => {
                    let tested = match tested_hiders.get(&h) {
                        Some(&known) => Some(known),
                        None if tested_hiders.len() < 20 => {
                            let found = revealed(element.id, h);
                            tested_hiders.insert(h, found);
                            Some(found)
                        }
                        None => None,
                    };
                    match tested {
                        Some(Some(pseudo)) => format!(" [{pseudo}]"),
                        Some(None) => String::new(),
                        None => " [?]".to_string(),
                    }
                }
            };
            hidden_samples.push(format!(
                "    {} {:?}{mark}",
                element.role.as_str(),
                clip(&one_line(&element.name), 40)
            ));
        }
        let verdict = ctx.classify(element.id);
        let Some(category) = verdict.category() else {
            continue;
        };
        let browser_too = verdict.browser_too();
        let browser_too_p2b0 = match verdict {
            Reach::Intercepted(i) => i.overlay,
            other => other.browser_too(),
        };
        r.ours_p2b0 += usize::from(!browser_too_p2b0);
        r.total += 1;
        r.ours += usize::from(!browser_too);
        // Rule 5b applies to the ②′ ours components (not `scrollable` —
        // already reachable, nor browser-too ones — not counted).
        let via_label =
            !browser_too && !verdict.scrollable() && ctx.reached_through_label(element.id);
        r.label_reached += usize::from(via_label);
        let kept = usize::from(!via_label);
        let label = match verdict {
            Reach::Hidden => {
                r.hidden += 1;
                r.hidden5b += kept;
                category.to_string()
            }
            Reach::Clipped => {
                r.clipped += 1;
                r.clipped5 += 1;
                r.clipped5b += kept;
                category.to_string()
            }
            Reach::Scrollable => {
                r.clipped += 1;
                r.scrollable += 1;
                r.scrollable_reached += usize::from(ctx.scrollable_reaches(element.id));
                format!("{category}:scrollable")
            }
            Reach::OffscreenX { .. } => {
                r.offscreen_x += 1;
                r.offscreen_x_ours += usize::from(!browser_too);
                r.offscreen_x5b += usize::from(!browser_too) * kept;
                category.to_string()
            }
            Reach::Intercepted(i) => {
                r.intercepted += 1;
                r.intercepted_ours += usize::from(!browser_too);
                r.intercepted5b += usize::from(!browser_too) * kept;
                r.intercepted6 += usize::from(!i.browser_too6()) * kept;
                let moved6 = !browser_too && i.browser_too6() && kept == 1;
                r.self_pointer_none += usize::from(moved6);
                if moved6 && moved6_samples.len() < 40 {
                    moved6_samples.push(format!(
                        "    {} {:?}",
                        element.role.as_str(),
                        clip(&one_line(&element.name), 40)
                    ));
                }
                r.intercepted_ours_p2b0 += usize::from(!i.overlay);
                r.above_page += usize::from(i.above_page);
                let cause = match i.cause {
                    InterceptCause::PointerNoneOverlay => {
                        r.pointer_none_overlay += 1;
                        "pointer_none_overlay"
                    }
                    InterceptCause::ZOrder => {
                        r.z_order += 1;
                        "z_order"
                    }
                    InterceptCause::Other => {
                        r.other += 1;
                        match i.by {
                            None => {
                                r.other_no_hit += 1;
                                "other(no_hit)"
                            }
                            Some(by) if is_ancestor(document, by, element.id) => {
                                r.other_ancestor += 1;
                                "other(ancestor)"
                            }
                            Some(_) => "other",
                        }
                    }
                };
                if intercepted_samples.len() < 20 {
                    intercepted_samples.push(format!(
                        "    {} {:?} ← {} ({cause}{})",
                        element.role.as_str(),
                        clip(&one_line(&element.name), 40),
                        i.by.map_or_else(|| "-".into(), |by| ancestry(document, by, 1)),
                        if browser_too { ", browser-too" } else { "" }
                    ));
                }
                format!("{category}:{}", cause.split('(').next().unwrap_or(cause))
            }
            Reach::Reached | Reach::NoBox => unreachable!("no category"),
        };
        let _ = writeln!(
            r.unreachable,
            "{key}\t{label}\t{}",
            if browser_too { "browser-too" } else { "ours" }
        );
    }
    let _ = writeln!(
        r.summary,
        "reach: {} of {} observed elements unreachable ({} ours, {} under the first P2b table) — hidden {} · clipped {} (round 5: clipped {} · scrollable {}) · offscreen_x {} ({} ours) · intercepted {} ({} ours; pointer-none overlay {} · z-order {} · other {} [no hit {} · ancestor {}]; above the page top {}); visibility-hidden {} · pointer-events:none {}",
        r.total,
        whole.elements.len(),
        r.ours,
        r.ours_p2b0,
        r.hidden,
        r.clipped,
        r.clipped5,
        r.scrollable,
        r.offscreen_x,
        r.offscreen_x_ours,
        r.intercepted,
        r.intercepted_ours,
        r.pointer_none_overlay,
        r.z_order,
        r.other,
        r.other_no_hit,
        r.other_ancestor,
        r.above_page,
        r.hidden_visibility,
        r.pointer_none
    );
    let _ = writeln!(
        r.summary,
        "reach 5b (②′ rule — reached through a label counts as reached): hidden {} · clipped {} · offscreen_x {} · intercepted {} (ours) — {} reached through a label",
        r.hidden5b, r.clipped5b, r.offscreen_x5b, r.intercepted5b, r.label_reached
    );
    let _ = writeln!(
        r.summary,
        "reach 6 (P3 — an element that is itself pointer-events:none is browser-too): intercepted {} (ours) — {} moved to browser-too",
        r.intercepted6, r.self_pointer_none
    );
    if !moved6_samples.is_empty() {
        let _ = writeln!(r.summary, "  moved by P3 (first 40):");
        for line in &moved6_samples {
            let _ = writeln!(r.summary, "{line}");
        }
    }
    if !hidden_samples.is_empty() {
        let _ = writeln!(
            r.summary,
            "  visibility-hidden sample (first 40; [:hover]/[:focus-within] = that rule on the hiding box shows it, [?] = not tested):"
        );
        for line in &hidden_samples {
            let _ = writeln!(r.summary, "{line}");
        }
    }
    if !intercepted_samples.is_empty() {
        let _ = writeln!(
            r.summary,
            "  intercepted sample (first 20; ← what the hit test picks):"
        );
        for line in &intercepted_samples {
            let _ = writeln!(r.summary, "{line}");
        }
    }
    r
}

/// `ancestor` is a proper DOM ancestor of `id`.
fn is_ancestor(document: &Document, ancestor: NodeId, id: NodeId) -> bool {
    std::iter::successors(document.get(id).and_then(|n| n.parent), |&n| {
        document.get(n)?.parent
    })
    .any(|n| n == ancestor)
}

/// The element whose own `visibility` declaration hides `id` (itself or
/// the nearest ancestor that declares one — P1's walk).
pub(super) fn hider(document: &Document, ctx: &ReachContext, id: NodeId) -> Option<NodeId> {
    let mut current = Some(id);
    let mut last_hidden = None;
    while let Some(node) = current {
        if !ctx.visibility_hidden(node) {
            break;
        }
        last_hidden = Some(node);
        current = document.get(node)?.parent;
    }
    last_hidden
}

/// Does a `:hover` (or `:focus-within`) rule show `element` once `hider`
/// is hovered (focused)? One extra style pass each.
pub(super) fn revealed_by(
    document: &Document,
    sheets: &[css::Stylesheet],
    media: &css::media::MediaContext,
    element: NodeId,
    hider: NodeId,
) -> Option<&'static str> {
    let root = *document.roots().last()?;
    let path = dom_path(document, root, hider)?;
    let hover = style::InteractionState {
        hover: Some(&path),
        ..style::InteractionState::default()
    };
    let focus = style::InteractionState {
        focus: Some(&path),
        ..style::InteractionState::default()
    };
    [(":hover", hover), (":focus-within", focus)]
        .into_iter()
        .find(|(_, state)| {
            let styled = style::style_tree_with_state(document, root, sheets, *state, media);
            styled_hidden(&styled, element) == Some(false)
        })
        .map(|(pseudo, _)| pseudo)
}

/// `visibility` of `id` in a styled tree by the nearest declaration.
fn styled_hidden(root: &style::StyledNode, id: NodeId) -> Option<bool> {
    let mut stack = vec![(root, false)];
    while let Some((node, inherited)) = stack.pop() {
        let hidden = match node.value("visibility") {
            Some(Value::Keyword(k)) if k == "hidden" || k == "collapse" => true,
            Some(Value::Keyword(k)) if k == "visible" => false,
            _ => inherited,
        };
        if node.node_id == id {
            return Some(hidden);
        }
        stack.extend(node.children.iter().map(|child| (child, hidden)));
    }
    None
}

fn dom_path(document: &Document, root: NodeId, id: NodeId) -> Option<Vec<usize>> {
    let mut path = Vec::new();
    let mut current = id;
    while current != root {
        let parent = document.get(current)?.parent?;
        path.push(
            document
                .get(parent)?
                .children
                .iter()
                .position(|&c| c == current)?,
        );
        current = parent;
    }
    path.reverse();
    Some(path)
}

/// The label-to-label key of an observed element: its path below the
/// nearest ancestor with an `id` (`#nav/ul[1]/li[3]/a[1]` — element
/// siblings of the same tag counted), role and name. Layout changes and
/// inserted nodes elsewhere leave it alone.
fn element_key(document: &Document, id: NodeId, role: &str, name: &str) -> String {
    let mut parts = Vec::new();
    let mut current = id;
    let anchor = loop {
        let Some(element) = document.element_data(current) else {
            break String::new();
        };
        if let Some(id_attr) = element.attributes.get("id") {
            break format!("#{}", one_line(id_attr));
        }
        let Some(parent) = document.get(current).and_then(|n| n.parent) else {
            parts.push(format!("{}[1]", element.tag_name));
            break String::new();
        };
        let nth = document
            .get(parent)
            .map(|p| {
                p.children
                    .iter()
                    .take_while(|&&c| c != current)
                    .filter(|&&c| {
                        document
                            .element_data(c)
                            .is_some_and(|e| e.tag_name == element.tag_name)
                    })
                    .count()
                    + 1
            })
            .unwrap_or(1);
        parts.push(format!("{}[{nth}]", element.tag_name));
        current = parent;
    };
    parts.reverse();
    let path = std::iter::once(anchor)
        .chain(parts)
        .collect::<Vec<_>>()
        .join("/");
    format!("{path}\t{role}\t{}", clip(&one_line(name), 120))
}

/// P5: why an expected control (`role:name`) isn't in the observation.
pub(super) fn missing_reason(
    label: &str,
    document: &Document,
    whole: &Observation,
    ctx: &ReachContext,
) -> String {
    let (role, name) = label.split_once(':').unwrap_or(("", label));
    let alternatives: Vec<&str> = name.split('|').map(str::trim).collect();
    let matches = |text: &str| {
        let text = text.to_lowercase();
        alternatives
            .iter()
            .any(|a| !a.is_empty() && text.contains(a))
    };
    // The same name observed under another role.
    if let Some(e) = whole.elements.iter().find(|e| matches(&e.name)) {
        return format!(
            "observed as {} {:?}",
            e.role.as_str(),
            clip(&one_line(&e.name), 40)
        );
    }
    // The deepest element whose text or label attributes carry the name.
    let mut best: Option<(usize, NodeId)> = None;
    let mut stack: Vec<(NodeId, usize)> = document.roots().iter().map(|&r| (r, 0)).collect();
    while let Some((id, depth)) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(element) = &node.node_type {
            if matches!(
                element.tag_name.as_str(),
                "script" | "style" | "template" | "head"
            ) {
                continue;
            }
            let attrs = ["aria-label", "title", "alt", "value", "placeholder"]
                .iter()
                .filter_map(|a| element.attributes.get(*a))
                .any(|v| matches(v));
            if (attrs || matches(&dom_text_of(document, id)))
                && best.is_none_or(|(d, _)| depth >= d)
            {
                best = Some((depth, id));
            }
        }
        stack.extend(node.children.iter().map(|&c| (c, depth + 1)));
    }
    let Some((_, id)) = best else {
        return format!("no {role} named like that in the DOM — a script should have made it");
    };
    let in_noscript = std::iter::successors(Some(id), |&n| document.get(n)?.parent).any(|n| {
        document
            .element_data(n)
            .is_some_and(|e| e.tag_name == "noscript")
    });
    let why = if in_noscript {
        "inside <noscript>".to_string()
    } else if ctx.visibility_hidden(id) {
        "visibility: hidden".to_string()
    } else {
        match ctx.classify(id) {
            Reach::NoBox => "no box (display: none, or under one) or 0 size".to_string(),
            _ => "rendered, but not indexed as that role (not interactive here)".to_string(),
        }
    };
    format!("in the DOM as {} — {why}", ancestry(document, id, 2))
}
