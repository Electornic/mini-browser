use super::*;

pub fn collect_link_targets(
    layout_box: &layout::LayoutBox,
    inherited_href: Option<&str>,
    inherited_no_underline: bool,
    inherited_transform: render::Affine,
) -> Vec<LinkTarget> {
    let mut targets = Vec::new();
    collect_link_targets_into(
        layout_box,
        inherited_href,
        inherited_no_underline,
        inherited_transform,
        &layout::ClipTable::default(),
        None,
        &mut targets,
    );
    targets
}

pub(super) fn collect_link_targets_into(
    layout_box: &layout::LayoutBox,
    inherited_href: Option<&str>,
    inherited_no_underline: bool,
    inherited_transform: render::Affine,
    clips: &layout::ClipTable,
    document: Option<&dom::Document>,
    targets: &mut Vec<LinkTarget>,
) {
    let own_href = href_for_layout_box(layout_box);
    // A `display: contents` link has no box: its `href` reaches the
    // children lifted out of it (3a).
    let current_href = own_href
        .or_else(|| contents_ancestor_href(layout_box, document))
        .or(inherited_href);
    // text-decoration: none on any ancestor (typically the <a> itself) suppresses
    // underlines for everything below it. So does one that can't be seen.
    let no_underline = inherited_no_underline
        || has_text_decoration_none(layout_box)
        || render::opacity_of(layout_box) <= 0.0;
    // Compose this box's own `transform` onto the inherited matrix the same
    // way the paint pass does. The link rect is stored in screen space so
    // click hit-testing and underline drawing can stay axis-aligned for the
    // translate-only support shipping in this commit.
    let effective_transform = inherited_transform.compose(render::transform_for(layout_box));

    // Link targets are collected separately from display commands because clicking needs rectangles,
    // not just painted pixels.
    // A hidden or inert box is no link target (step 1a — it doesn't
    // underline, hover or navigate); a `visible` child of a hidden link is.
    if let Some(href) = current_href
        .filter(|_| should_collect_link_target(layout_box, own_href) && hit_testable(layout_box))
    {
        let content = layout_box.dimensions.content;
        let (x, y) = effective_transform.apply_point(content.x, content.y);
        targets.push(LinkTarget {
            href: href.to_string(),
            rect: layout::Rect {
                x,
                y,
                width: content.width,
                height: content.height,
            },
            underline: own_href.is_none() && !no_underline && is_text(layout_box),
            clip: box_key(layout_box).and_then(|key| clips.clip_of(key)),
            node: box_key(layout_box),
        });
    }

    for child in &layout_box.children {
        collect_link_targets_into(
            child,
            current_href,
            no_underline,
            effective_transform,
            clips,
            document,
            targets,
        );
    }
}

/// The `href` of the nearest `display: contents` element this box was
/// lifted out of, if any.
fn contents_ancestor_href<'d>(
    layout_box: &layout::LayoutBox,
    document: Option<&'d dom::Document>,
) -> Option<&'d str> {
    let node = layout::box_styled_node(layout_box)?;
    let document = document?;
    node.contents_ancestors.iter().find_map(|&id| {
        document
            .element_data(id)?
            .attributes
            .get("href")
            .map(String::as_str)
    })
}

fn has_text_decoration_none(layout_box: &layout::LayoutBox) -> bool {
    match &layout_box.box_type {
        layout::BoxType::BlockNode(node)
        | layout::BoxType::FlexNode(node)
        | layout::BoxType::GridNode(node)
        | layout::BoxType::TableNode(node) => matches!(
            node.value("text-decoration"),
            Some(css::Value::Keyword(keyword)) if keyword == "none"
        ),
        layout::BoxType::AnonymousBlock => false,
    }
}

fn should_collect_link_target(layout_box: &layout::LayoutBox, own_href: Option<&str>) -> bool {
    if own_href.is_some() {
        return true;
    }

    // A float in a link can reach out of the link's box, or be all there
    // is of it (a floated picture: the link's own box is empty).
    is_text(layout_box) || layout::box_styled_node(layout_box).is_some_and(layout::is_floated)
}

fn is_text(layout_box: &layout::LayoutBox) -> bool {
    layout::box_styled_node(layout_box).is_some_and(|n| matches!(n.node_type, NodeType::Text(_)))
}

fn href_for_layout_box(layout_box: &layout::LayoutBox) -> Option<&str> {
    match &layout_box.box_type {
        layout::BoxType::BlockNode(styled_node)
        | layout::BoxType::FlexNode(styled_node)
        | layout::BoxType::GridNode(styled_node)
        | layout::BoxType::TableNode(styled_node) => match &styled_node.node_type {
            NodeType::Element(element) => element.attributes.get("href").map(String::as_str),
            NodeType::Text(_) | NodeType::Comment(_) | NodeType::DocumentFragment => None,
        },
        layout::BoxType::AnonymousBlock => None,
    }
}
