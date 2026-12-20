// CSS cascade for a single node: walk all stylesheets, collect every rule
// whose selector matches, fold UA defaults + presentational hints + author
// rules + inline `style="…"` together by specificity + source order, and
// emit the resulting `PropertyMap`. The `<center>` quirks-mode auto-margin
// shim folds in last because real browsers run it regardless of author CSS.

use std::cmp::Reverse;

use selectors::context::{
    MatchingContext, MatchingForInvalidation, MatchingMode, NeedsSelectorFlags, QuirksMode,
    SelectorCaches,
};

use crate::{
    css::{
        ContentItem, Declaration, MiniBrowserSelectorImpl, PseudoElement, Rule, Value,
        layer::UNLAYERED,
    },
    dom::{Document, NodeId, NodeType},
    dom_select::{MatchingElement, MatchingState},
};

use super::shadow::{ShadowSheets, match_scopes, own_tree_depth};

use std::rc::Rc;

use super::{
    Cascade, GeneratedText, INERT_FLAG, PropertyMap, Pseudo, PseudoPart, StyledNode,
    computed_values, defaults::default_values, presentational::presentational_hints,
    variables::CustomScope,
};

pub(super) fn specified_values(
    document: &Document,
    node_id: NodeId,
    cascade: &Cascade<'_>,
    state: &MatchingState,
) -> PropertyMap {
    let mut matched = Vec::new();
    let element = MatchingElement::new(node_id, document, state);

    // The selectors crate's `MatchingContext` carries caches that get
    // mutated during a match (the nth-index cache, the relative-selector
    // cache, etc.). We rebuild it once per node — the caches grow over
    // the course of one styling pass which is exactly the reuse window
    // the design intends; recreating per-rule would erase that benefit.
    let mut caches = SelectorCaches::default();
    // The ancestor Bloom filter (compat round 6 3b) holds the element
    // ancestors of `node_id` — `style_tree_inner` adds each element's
    // hashes before styling its children and `style_pass` puts the root's
    // own ancestors in first — so a selector needing an ancestor that is
    // not there is rejected without walking up.
    let ancestors = cascade.ancestor_filter.borrow();
    let mut ctx = MatchingContext::<MiniBrowserSelectorImpl>::new(
        MatchingMode::Normal,
        cascade.bloom().then_some(&*ancestors),
        &mut caches,
        QuirksMode::NoQuirks,
        NeedsSelectorFlags::No,
        MatchingForInvalidation::No,
    );

    // First collect every rule that matches this node together with its
    // layer rank, specificity and source order. Only the selectors the
    // sheet's rule index files under this node's id / classes / tag (plus
    // the universal ones) can match — the rest are never tried (F4). Rules
    // come out in source order, as the old all-rules walk produced them.
    // A rule in a `@media` block that doesn't match is skipped; its slot
    // in `rule_order` stays, so source order is unchanged for the rest.
    // Per tree scope (compat round 6 4a — `shadow.rs`): on a page without
    // shadow roots, the document's sheets alone.
    let (id, class, tag) = match document.get(node_id).map(|n| &n.node_type) {
        Some(NodeType::Element(e)) => (
            e.attributes.get("id").map(String::as_str),
            e.attributes.get("class").map(String::as_str),
            Some(e.tag_name.as_str()),
        ),
        _ => (None, None, None),
    };
    let scopes = match_scopes(document, node_id, cascade);
    let mut candidates = Vec::new();
    for (scope_i, scope) in scopes.iter().enumerate() {
        let (sheets, media_results, layer_ranks) = cascade.scope_sheets(scope);
        let host = scope.host.map(|h| MatchingElement::new(h, document, state));
        let context = Context {
            depth: scope.depth,
            scope: scope_i as u32,
        };
        ctx.with_shadow_host(host, |ctx| {
            ctx.with_featureless(scope.featureless, |ctx| {
                let no_ranks = Vec::new();
                let no_media = Vec::new();
                let mut sheet_offset = 0usize;
                for (sheet_i, sheet) in sheets.iter().enumerate() {
                    let media = media_results.get(sheet_i).unwrap_or(&no_media);
                    let ranks = layer_ranks.get(sheet_i).unwrap_or(&no_ranks);
                    candidates.clear();
                    sheet.index.candidates(id, class, tag, &mut candidates);
                    candidates.sort_unstable();
                    candidates.dedup();
                    let mut at = 0;
                    while let Some(&(rule_i, _)) = candidates.get(at) {
                        // This rule's candidate selectors are consecutive.
                        let end = candidates[at..]
                            .iter()
                            .position(|&(r, _)| r != rule_i)
                            .map_or(candidates.len(), |n| at + n);
                        let selectors = &candidates[at..end];
                        at = end;
                        let Some(rule) = sheet.rules.get(rule_i as usize) else {
                            continue;
                        };
                        let applies = rule
                            .media
                            .as_ref()
                            .is_none_or(|block| media.get(block.index).copied().unwrap_or(false));
                        if !applies {
                            continue;
                        }
                        let list = rule.selectors.list().slice();
                        let specificity = selectors
                            .iter()
                            .filter_map(|&entry| Some((list.get(entry.1 as usize)?, entry)))
                            .filter(|&(selector, entry)| {
                                scope.kind.admits(selector) && {
                                    let hashes = sheet.index.ancestor_hashes(entry);
                                    selectors::matching::matches_selector(
                                        selector, 0, hashes, element, ctx,
                                    )
                                }
                            })
                            .map(|(selector, _)| selector.specificity())
                            .max();
                        if let Some(specificity) = specificity {
                            let rank = rule
                                .layer
                                .and_then(|layer| ranks.get(layer as usize).copied())
                                .unwrap_or(UNLAYERED);
                            matched.push(Matched {
                                context,
                                attached: false,
                                rank,
                                specificity,
                                rule_order: sheet_offset + rule_i as usize,
                                declarations: &rule.declarations,
                                has_important: rule.has_important,
                            });
                        }
                    }
                    sheet_offset += sheet.rules.len();
                }
            })
        });
    }
    let mut values = default_values(document, node_id);
    // The UA `:focus-visible { outline: auto }` (compat round 5 4d): the
    // focus ring. A UA default, so any author `outline` wins.
    if element.focus_visible() {
        values.insert("outline-style".into(), Value::Keyword("auto".into()));
    }
    // Presentational hints fold in between UA defaults and any author rules —
    // the HTML spec calls them "presentational hints" and gives them less
    // weight than every selector match, so a `<table border="1">` value
    // surrenders to `table { border: none; }` in author CSS but still wins
    // over an unstyled UA fallback.
    if let Some(NodeType::Element(elem_data)) = document.get(node_id).map(|n| &n.node_type) {
        for (name, value) in presentational_hints(elem_data) {
            values.insert(name, value);
        }
    }
    // Inline `style="..."` (element-attached, CSS Cascade 5 §6.1): in the
    // element's own tree context, after every rule of that context and
    // before layers — so it beats every selector match there, even an ID
    // selector, whatever its layer.
    let inline_decls = match document.get(node_id).map(|n| &n.node_type) {
        Some(NodeType::Element(elem_data)) => elem_data
            .attributes
            .get("style")
            .map(|source| crate::css::parse_inline_style(source))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    if !inline_decls.is_empty() {
        // Its tree's context: the own-tree scope is the first
        // (`match_scopes`) — and no other scope has the own tree's depth.
        matched.push(Matched {
            context: Context {
                depth: own_tree_depth(document, node_id),
                scope: 0,
            },
            attached: true,
            rank: UNLAYERED,
            specificity: 0,
            rule_order: 0,
            declarations: &inline_decls,
            has_important: inline_decls.iter().any(|d| d.important),
        });
    }

    // Two passes in the spec's origin order (CSS Cascade 5 §6.1; no UA
    // `!important` or user sheets here): normal, then `!important`. Within
    // a pass: context (a normal declaration from the outer tree wins, an
    // important one from the inner), then element-attached (the style
    // attribute), then layer (an earlier layer loses to a later one and
    // every layer to unlayered rules — reversed for `!important`, step
    // 2.2), specificity, source order. Rules without an `!important`
    // declaration skip the second pass (`Rule::has_important`).
    matched.sort_by_key(|m| {
        (
            Reverse(m.context.depth),
            m.context.scope,
            m.attached,
            m.rank,
            m.specificity,
            m.rule_order,
        )
    });
    for m in &matched {
        apply_declarations(&mut values, m.declarations, false);
    }
    let mut important: Vec<&Matched<'_>> = matched.iter().filter(|m| m.has_important).collect();
    important.sort_by_key(|m| {
        (
            m.context.depth,
            m.context.scope,
            m.attached,
            Reverse(m.rank),
            m.specificity,
            m.rule_order,
        )
    });
    for m in important {
        apply_declarations(&mut values, m.declarations, true);
    }

    // Legacy `<center>` element: real browsers center every block child
    // through quirks-mode magic (effectively `margin: 0 auto`). HN still
    // wraps its main table in `<center>` for that reason. Without this
    // shim the table renders left-aligned, leaving a wide empty band on
    // the right. We only fill in auto-margins when the cascade hasn't
    // already supplied a horizontal margin — author CSS / presentational
    // hints stay authoritative if they declared one.
    if parent_is_center(document, node_id)
        && !values.contains_key("margin-left")
        && !values.contains_key("margin-right")
    {
        values.insert("margin-left".into(), Value::Keyword("auto".into()));
        values.insert("margin-right".into(), Value::Keyword("auto".into()));
    }

    values
}

/// A rule matching the node — or its style attribute (`attached`) — with
/// what the cascade sorts it by.
struct Matched<'a> {
    context: Context,
    attached: bool,
    /// Layer rank within its tree ([`UNLAYERED`] outside every layer).
    rank: u32,
    specificity: u32,
    rule_order: usize,
    declarations: &'a [Declaration],
    has_important: bool,
}

/// The tree context a declaration comes from (CSS Cascade 5 §6.1): its
/// tree's shadow-including depth (0 = the document), then the scope's
/// place in `match_scopes` — two scopes of one depth (rare: a host's own
/// shadow tree and its slot's) keep a fixed order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Context {
    depth: u32,
    scope: u32,
}

fn parent_is_center(document: &Document, node_id: NodeId) -> bool {
    let Some(parent_id) = document.flat_parent(node_id) else {
        return false;
    };
    matches!(
        document.get(parent_id).map(|n| &n.node_type),
        Some(NodeType::Element(element)) if element.tag_name.eq_ignore_ascii_case("center")
    )
}

/// Fold the declarations of one importance into `values`; later ones with
/// the same property name overwrite earlier ones.
fn apply_declarations(values: &mut PropertyMap, declarations: &[Declaration], important: bool) {
    for declaration in declarations.iter().filter(|d| d.important == important) {
        if declaration.name == "all" {
            apply_all(values, &declaration.value);
            continue;
        }
        values.insert(declaration.name.clone(), declaration.value.clone());
    }
}

/// `all: <css-wide keyword>` (step 1b): every property set so far — UA
/// defaults and lower-priority declarations included — and every inherited
/// one takes the keyword; custom properties are exempt (CSS Cascade 4
/// §3.2). Declarations after it in the cascade still win. The keyword is
/// resolved per property afterwards (`resolve_css_wide_keywords`).
fn apply_all(values: &mut PropertyMap, keyword: &Value) {
    for (name, value) in values.iter_mut() {
        if !name.starts_with("--") {
            *value = keyword.clone();
        }
    }
    for &name in super::INHERITED_PROPERTIES {
        values
            .entry(name.to_string())
            .or_insert_with(|| keyword.clone());
    }
}

/// What a host element passes its `::before`/`::after` (compat round 5
/// 4a): its computed values and custom-property scope — the pseudo-
/// elements inherit from it like children.
pub(super) struct PseudoHost<'a> {
    pub values: &'a PropertyMap,
    pub custom: &'a Rc<CustomScope>,
    pub root_font_size: f32,
}

/// The rules of an element's `::before`/`::after` (compat round 4 5c-1;
/// boxes since compat round 5 4a): the sheets' `generated` index, matched
/// in `MatchingMode::ForStatelessPseudoElement`. Matched once, before the
/// children (compat round 6 3c — `::before` is resolved before them and
/// `::after` after, for counters); [`resolve_generated`] resolves each.
/// Per tree scope like the element's own rules (4a — `:host::before`).
pub(super) struct PseudoMatches<'a> {
    matched: Vec<GeneratedMatch<'a>>,
}

struct GeneratedMatch<'a> {
    after: bool,
    context: Context,
    rank: u32,
    specificity: u32,
    order: usize,
    rule: RuleRef<'a>,
}

/// A matched rule: the document's borrowed, a shadow tree's held by its
/// scope (which outlives no pass, so it can't be borrowed for `'a`).
enum RuleRef<'a> {
    Document(&'a Rule),
    Shadow(Rc<ShadowSheets>, usize, usize),
}

impl RuleRef<'_> {
    fn get(&self) -> &Rule {
        match self {
            RuleRef::Document(rule) => rule,
            RuleRef::Shadow(scope, sheet, rule) => &scope.parsed.sheets[*sheet].rules[*rule],
        }
    }
}

/// The `::before`/`::after` rules matching an element; `None` when there
/// are none.
pub(super) fn match_generated<'a>(
    document: &Document,
    node_id: NodeId,
    cascade: &Cascade<'a>,
    state: &MatchingState,
) -> Option<PseudoMatches<'a>> {
    let Some(NodeType::Element(element_data)) = document.get(node_id).map(|n| &n.node_type) else {
        return None;
    };
    let (id, class, tag) = (
        element_data.attributes.get("id").map(String::as_str),
        element_data.attributes.get("class").map(String::as_str),
        Some(element_data.tag_name.as_str()),
    );
    let element = MatchingElement::new(node_id, document, state);
    let mut caches = None;
    let no_ranks = Vec::new();
    let no_media = Vec::new();
    let mut candidates = Vec::new();
    let mut matched: Vec<GeneratedMatch<'a>> = Vec::new();
    let scopes = match_scopes(document, node_id, cascade);
    for (scope_i, scope) in scopes.iter().enumerate() {
        let context = Context {
            depth: scope.depth,
            scope: scope_i as u32,
        };
        let host = scope.host.map(|h| MatchingElement::new(h, document, state));
        let sheet_count = match &scope.sheets {
            None => cascade.stylesheets.len(),
            Some(shadow) => shadow.parsed.sheets.len(),
        };
        let mut sheet_offset = 0usize;
        for sheet_i in 0..sheet_count {
            let (sheet, media, ranks) = match &scope.sheets {
                None => (
                    &cascade.stylesheets[sheet_i],
                    cascade.media.get(sheet_i).unwrap_or(&no_media),
                    cascade.layer_ranks.get(sheet_i).unwrap_or(&no_ranks),
                ),
                Some(shadow) => (
                    &shadow.parsed.sheets[sheet_i],
                    shadow.media.get(sheet_i).unwrap_or(&no_media),
                    shadow.parsed.layer_ranks.get(sheet_i).unwrap_or(&no_ranks),
                ),
            };
            candidates.clear();
            sheet
                .index
                .generated_candidates(id, class, tag, &mut candidates);
            if candidates.is_empty() {
                sheet_offset += sheet.rules.len();
                continue;
            }
            candidates.sort_unstable();
            candidates.dedup();
            let caches = caches.get_or_insert_with(SelectorCaches::default);
            let ancestors = cascade.ancestor_filter.borrow();
            let mut ctx = MatchingContext::<MiniBrowserSelectorImpl>::new(
                MatchingMode::ForStatelessPseudoElement,
                cascade.bloom().then_some(&*ancestors),
                caches,
                QuirksMode::NoQuirks,
                NeedsSelectorFlags::No,
                MatchingForInvalidation::No,
            );
            for &(rule_i, selector_i) in &candidates {
                let Some(rule) = sheet.rules.get(rule_i as usize) else {
                    continue;
                };
                let applies = rule
                    .media
                    .as_ref()
                    .is_none_or(|block| media.get(block.index).copied().unwrap_or(false));
                let Some(selector) = rule.selectors.list().slice().get(selector_i as usize) else {
                    continue;
                };
                let after = match selector.pseudo_element() {
                    Some(PseudoElement::Before) => false,
                    Some(PseudoElement::After) => true,
                    _ => continue,
                };
                if !applies || !scope.kind.admits(selector) {
                    continue;
                }
                // The ancestor Bloom filter rejects most candidates before an
                // ancestor walk (`span[rel] a::after` is tried on every link) —
                // with the hashes the index made once (compat round 6 3b).
                let hashes = sheet.index.ancestor_hashes((rule_i, selector_i));
                let hit = ctx.with_shadow_host(host, |ctx| {
                    ctx.with_featureless(scope.featureless, |ctx| {
                        selectors::matching::matches_selector(selector, 0, hashes, element, ctx)
                    })
                });
                if !hit {
                    continue;
                }
                let rank = rule
                    .layer
                    .and_then(|layer| ranks.get(layer as usize).copied())
                    .unwrap_or(UNLAYERED);
                let rule = match &scope.sheets {
                    None => RuleRef::Document(&cascade.stylesheets[sheet_i].rules[rule_i as usize]),
                    Some(shadow) => RuleRef::Shadow(Rc::clone(shadow), sheet_i, rule_i as usize),
                };
                matched.push(GeneratedMatch {
                    after,
                    context,
                    rank,
                    specificity: selector.specificity(),
                    order: sheet_offset + rule_i as usize,
                    rule,
                });
            }
            sheet_offset += sheet.rules.len();
        }
    }
    (!matched.is_empty()).then_some(PseudoMatches { matched })
}

/// One pseudo-element of an element, ordered like the element cascade:
/// its name text and its box. The box takes every declaration through the
/// element's computed-value steps with the host as parent (`var()`,
/// em/rem, `currentcolor`, inheritance) — when its `content` computes to a
/// list and it isn't `display: none` — and applies its own counter changes
/// and reads the counters (compat round 6 3c). The name text reads the
/// box's computed `content` (counters and `var()` resolved, 3c); with no
/// box, the winning `content` as declared (5c-1). `display` and
/// `visibility` are read as declared.
pub(super) fn resolve_generated(
    document: &Document,
    node_id: NodeId,
    matches: &PseudoMatches<'_>,
    after: bool,
    cascade: &Cascade<'_>,
    host: &PseudoHost<'_>,
) -> (Option<GeneratedText>, Option<StyledNode>) {
    let Some(NodeType::Element(element_data)) = document.get(node_id).map(|n| &n.node_type) else {
        return (None, None);
    };
    let mut rules: Vec<_> = matches
        .matched
        .iter()
        .filter(|m| m.after == after)
        .collect();
    if !rules.iter().any(|m| {
        m.rule
            .get()
            .declarations
            .iter()
            .any(|d| d.name == "content")
    }) {
        // No `content`: `normal`, which is `none` here — nothing.
        return (None, None);
    }
    // A selector list can match twice through the same rule: keep the
    // highest specificity once (as the element cascade does).
    rules.sort_by_key(|m| (m.context, m.order, Reverse(m.specificity)));
    rules.dedup_by_key(|m| (m.context, m.order));
    // Ordered as the element cascade orders its rules (context, layer,
    // specificity, order — reversed context and layer for `!important`).
    rules.sort_by_key(|m| {
        (
            Reverse(m.context.depth),
            m.context.scope,
            m.rank,
            m.specificity,
            m.order,
        )
    });
    let mut values = PropertyMap::new();
    let mut cascaded = PropertyMap::new();
    for m in &rules {
        let declarations = &m.rule.get().declarations;
        apply_generated(&mut values, declarations, false);
        apply_declarations(&mut cascaded, declarations, false);
    }
    rules.sort_by_key(|m| {
        (
            m.context.depth,
            m.context.scope,
            Reverse(m.rank),
            m.specificity,
            m.order,
        )
    });
    for m in rules.iter().filter(|m| m.rule.get().has_important) {
        let declarations = &m.rule.get().declarations;
        apply_generated(&mut values, declarations, true);
        apply_declarations(&mut cascaded, declarations, true);
    }
    let pseudo = if after { Pseudo::After } else { Pseudo::Before };
    let boxed = has_generated_boxes(&element_data.tag_name)
        .then(|| pseudo_box(node_id, pseudo, cascaded, element_data, host, cascade))
        .flatten();
    // No box, or a hidden one (github's `[data-content]::before`
    // reserves the bold width with `visibility: hidden`): nothing to
    // read. `visibility` inherits from the element, whose own hiding the
    // name already handles.
    if matches!(values.get("display"), Some(Value::Keyword(k)) if k == "none")
        || matches!(values.get("visibility"), Some(Value::Keyword(k))
            if k.eq_ignore_ascii_case("hidden") || k.eq_ignore_ascii_case("collapse"))
    {
        return (None, boxed);
    }
    let computed = boxed
        .as_ref()
        .and_then(|b| match b.specified_values.get("content") {
            Some(Value::Content(content)) => Some(content.as_ref().clone()),
            _ => None,
        });
    let content = match computed {
        Some(content) => Some(content),
        None => match values.get("content") {
            Some(Value::Content(content)) => {
                let mut counters = cascade.counters.borrow_mut();
                Some(crate::css::ContentValue {
                    items: counters.resolve_content(
                        &content.items,
                        content.alt.as_deref(),
                        node_id,
                    ),
                    alt: content.alt.clone(),
                })
            }
            _ => None,
        },
    };
    let text = content.map(|content| GeneratedText {
        text: content_text(&content.items, element_data),
        alt: content
            .alt
            .as_ref()
            .map(|alt| content_text(alt, element_data)),
    });
    (text, boxed)
}

/// Whether an element's `::before`/`::after` make boxes: not on replaced
/// elements and form controls whose rendering is their own (Chrome draws
/// none there — HTML's "unusual elements", layout's `display: contents`
/// list).
fn has_generated_boxes(tag: &str) -> bool {
    !matches!(
        tag,
        "br" | "wbr"
            | "meter"
            | "progress"
            | "canvas"
            | "embed"
            | "object"
            | "audio"
            | "iframe"
            | "img"
            | "video"
            | "frame"
            | "frameset"
            | "input"
            | "textarea"
            | "select"
            | "svg"
    )
}

/// The `::before`/`::after` box (compat round 5 4a): an inline-by-default
/// box tagged with the pseudo-element's name, whose children are its
/// `content` — one text leaf per run of text, an image box per `url()` —
/// styled as children of the box. `None` when `display` computes to
/// `none` or `content` to anything but a list.
fn pseudo_box(
    node_id: NodeId,
    pseudo: Pseudo,
    cascaded: PropertyMap,
    element: &crate::dom::ElementData,
    host: &PseudoHost<'_>,
    cascade: &Cascade<'_>,
) -> Option<StyledNode> {
    let (mut values, custom) = computed_values(
        cascaded,
        Some(host.values),
        host.custom,
        host.root_font_size,
        cascade,
    );
    if matches!(values.get("display"), Some(Value::Keyword(k)) if k == "none") {
        return None;
    }
    let Some(Value::Content(mut content)) = values.get("content").cloned() else {
        return None;
    };
    // Its own counter changes, then its counters as text (compat round 6
    // 3c); the box keeps the resolved `content`.
    {
        let mut counters = cascade.counters.borrow_mut();
        counters.apply_pseudo(&values, node_id);
        content.items = counters.resolve_content(&content.items, content.alt.as_deref(), node_id);
    }
    values.insert("content".to_string(), Value::Content(content.clone()));
    values
        .entry("display".to_string())
        .or_insert_with(|| Value::Keyword("inline".into()));
    if host.values.contains_key(INERT_FLAG) {
        values.insert(INERT_FLAG.to_string(), Value::Keyword("inert".into()));
    }
    let part = |item: usize| PseudoPart {
        pseudo,
        item: u16::try_from(item).unwrap_or(u16::MAX),
    };
    let tag = match pseudo {
        Pseudo::Before => "::before",
        Pseudo::After => "::after",
    };
    let mut children = Vec::new();
    for segment in content_segments(&content.items, element) {
        let leaf = |node_type: NodeType| {
            let (mut leaf_values, _) = computed_values(
                PropertyMap::new(),
                Some(&values),
                &custom,
                host.root_font_size,
                cascade,
            );
            if values.contains_key(INERT_FLAG) {
                leaf_values.insert(INERT_FLAG.to_string(), Value::Keyword("inert".into()));
            }
            (leaf_values, node_type)
        };
        let (mut leaf_values, node_type) = match segment {
            Segment::Text(text) => leaf(NodeType::Text(text)),
            Segment::Image(url) => leaf(NodeType::Element(crate::dom::ElementData {
                tag_name: "img".into(),
                attributes: [("src".to_string(), url)].into_iter().collect(),
            })),
        };
        // An image's natural size isn't known to layout (the `<img>` path
        // uses its attributes or 200×150): a generated image — an icon in
        // practice — is a 1em square.
        if matches!(&node_type, NodeType::Element(_)) {
            let em = leaf_values.get("font-size").cloned();
            if let Some(em @ Value::Length(_, crate::css::Unit::Px)) = em {
                leaf_values.insert("width".into(), em.clone());
                leaf_values.insert("height".into(), em);
            }
        }
        children.push(StyledNode {
            node_id,
            node_type,
            specified_values: leaf_values,
            children: Vec::new(),
            contents_ancestors: Vec::new(),
            generated: None,
            pseudo: Some(part(children.len() + 1)),
            svg: None,
        });
    }
    Some(StyledNode {
        node_id,
        node_type: NodeType::Element(crate::dom::ElementData {
            tag_name: tag.into(),
            attributes: Default::default(),
        }),
        specified_values: values,
        children,
        contents_ancestors: Vec::new(),
        generated: None,
        pseudo: Some(part(0)),
        svg: None,
    })
}

/// The declarations a name's generated text depends on (5c-1).
fn apply_generated(values: &mut PropertyMap, declarations: &[Declaration], important: bool) {
    for declaration in declarations {
        if declaration.important == important
            && matches!(
                declaration.name.as_str(),
                "content" | "display" | "visibility"
            )
        {
            values.insert(declaration.name.clone(), declaration.value.clone());
        }
    }
}

/// A generated box's children: runs of text and images.
enum Segment {
    Text(String),
    Image(String),
}

/// `items` as box children: text pieces joined into runs (quotes and
/// `attr()` as [`content_text`] reads them), each `url()` an image between
/// them (counters are already text — `CounterState::resolve_content`).
/// Empty runs make no leaf.
fn content_segments(items: &[ContentItem], element: &crate::dom::ElementData) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut run: Vec<ContentItem> = Vec::new();
    let mut depth = 0usize;
    let flush = |run: &mut Vec<ContentItem>, depth: &mut usize, out: &mut Vec<Segment>| {
        let (text, end) = content_text_from(run, element, *depth);
        *depth = end;
        run.clear();
        if !text.is_empty() {
            out.push(Segment::Text(text));
        }
    };
    for item in items {
        match item {
            ContentItem::Image(url) => {
                flush(&mut run, &mut depth, &mut out);
                out.push(Segment::Image(url.clone()));
            }
            other => run.push(other.clone()),
        }
    }
    flush(&mut run, &mut depth, &mut out);
    out
}

/// A `content` list as text: strings as written, `attr()` from the element
/// (missing = empty), quotes as `“ ” ‘ ’` (one nesting level), images —
/// and counters not resolved to text first — as nothing.
fn content_text(items: &[ContentItem], element: &crate::dom::ElementData) -> String {
    content_text_from(items, element, 0).0
}

/// [`content_text`] from quote nesting `depth`, with the depth after.
fn content_text_from(
    items: &[ContentItem],
    element: &crate::dom::ElementData,
    mut depth: usize,
) -> (String, usize) {
    let mut text = String::new();
    for item in items {
        match item {
            ContentItem::Text(s) => text.push_str(s),
            ContentItem::Attr(name) => {
                if let Some(value) = element.attributes.get(name) {
                    text.push_str(value);
                }
            }
            ContentItem::Quote(true) => {
                text.push(if depth == 0 { '\u{201C}' } else { '\u{2018}' });
                depth += 1;
            }
            ContentItem::Quote(false) => {
                depth = depth.saturating_sub(1);
                text.push(if depth == 0 { '\u{201D}' } else { '\u{2019}' });
            }
            ContentItem::Counter { .. }
            | ContentItem::Counters { .. }
            | ContentItem::Image(_)
            | ContentItem::Nothing => {}
        }
    }
    (text, depth)
}

/// The hashes an element puts in the ancestor Bloom filter while its
/// descendants are styled — the same ones `AncestorHashes` takes from a
/// selector: lower-case tag, id, each class (5c-1).
pub(super) fn element_hashes(document: &Document, node_id: NodeId) -> Vec<u32> {
    use precomputed_hash::PrecomputedHash;
    let Some(NodeType::Element(element)) = document.get(node_id).map(|n| &n.node_type) else {
        return Vec::new();
    };
    let hash = |s: &str| crate::css::CssString(s.to_string()).precomputed_hash();
    let mut hashes = vec![hash(&element.tag_name.to_ascii_lowercase())];
    if let Some(id) = element.attributes.get("id") {
        hashes.push(hash(id));
    }
    if let Some(class) = element.attributes.get("class") {
        hashes.extend(class.split_ascii_whitespace().map(hash));
    }
    hashes
}
