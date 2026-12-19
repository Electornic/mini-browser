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
    // underlines for everything below it.
    let no_underline = inherited_no_underline || has_text_decoration_none(layout_box);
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
            underline: own_href.is_none() && !no_underline,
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

pub fn collect_image_commands(
    layout_box: &layout::LayoutBox,
    base_url: Option<&url::Url>,
    images: &HashMap<String, resource::LoadedImage>,
) -> Vec<render::DisplayCommand> {
    let mut commands = Vec::new();
    collect_image_commands_into(
        layout_box,
        base_url,
        images,
        render::Affine::IDENTITY,
        &layout::ClipTable::default(),
        &layout::ScrollTable::default(),
        &mut commands,
    );
    commands
}

/// `<img>` commands under each image's `transform` (its own and its
/// ancestors'), then its overflow clip and, inside scroll containers, its
/// scroll groups — the paint walk's own order and functions
/// (`render::finalize_box_transform`, `render::wrap_box_commands`); nothing
/// when the clip hides it.
pub(super) fn collect_image_commands_into(
    layout_box: &layout::LayoutBox,
    base_url: Option<&url::Url>,
    images: &HashMap<String, resource::LoadedImage>,
    inherited_transform: render::Affine,
    clips: &layout::ClipTable,
    scrolls: &layout::ScrollTable,
    commands: &mut Vec<render::DisplayCommand>,
) {
    let transform = inherited_transform.compose(render::transform_for(layout_box));
    if let Some(command) = image_command_for_layout_box(layout_box, base_url, images)
        .filter(|_| !render::is_visibility_hidden(layout_box))
    {
        let start = commands.len();
        commands.push(command);
        render::finalize_box_transform(commands, start, transform);
        if let Some(key) = box_key(layout_box) {
            render::wrap_box_commands(commands, start, key, clips, scrolls);
        }
    }

    for child in &layout_box.children {
        collect_image_commands_into(child, base_url, images, transform, clips, scrolls, commands);
    }
}

fn should_collect_link_target(layout_box: &layout::LayoutBox, own_href: Option<&str>) -> bool {
    if own_href.is_some() {
        return true;
    }

    matches!(
        &layout_box.box_type,
        layout::BoxType::BlockNode(styled_node)
            | layout::BoxType::FlexNode(styled_node)
            | layout::BoxType::GridNode(styled_node)
            | layout::BoxType::TableNode(styled_node)
            if matches!(styled_node.node_type, NodeType::Text(_))
    )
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

fn src_for_layout_box(layout_box: &layout::LayoutBox) -> Option<&str> {
    match &layout_box.box_type {
        layout::BoxType::BlockNode(styled_node)
        | layout::BoxType::FlexNode(styled_node)
        | layout::BoxType::GridNode(styled_node)
        | layout::BoxType::TableNode(styled_node) => match &styled_node.node_type {
            NodeType::Element(element) if element.tag_name == "img" => {
                element.attributes.get("src").map(String::as_str)
            }
            _ => None,
        },
        layout::BoxType::AnonymousBlock => None,
    }
}

fn image_command_for_layout_box(
    layout_box: &layout::LayoutBox,
    base_url: Option<&url::Url>,
    images: &HashMap<String, resource::LoadedImage>,
) -> Option<render::DisplayCommand> {
    // Layout decides *where* an image box goes; the image cache supplies *what* pixels fill it.
    let src = src_for_layout_box(layout_box)?;
    let image_key = if src.contains("://") {
        src.to_string()
    } else {
        base_url?.resolve(src).ok()?.to_string()
    };
    let image = images.get(&image_key)?;

    Some(render::DisplayCommand::Image(render::ImageCommand {
        x: layout_box.dimensions.content.x,
        y: layout_box.dimensions.content.y,
        width: layout_box.dimensions.content.width,
        height: layout_box.dimensions.content.height,
        source_width: image.width,
        source_height: image.height,
        pixels: std::rc::Rc::new(image.pixels.clone()),
        source_x: 0.0,
        source_y: 0.0,
        tile: None,
        tint: None,
        repeat: false,
    }))
}
