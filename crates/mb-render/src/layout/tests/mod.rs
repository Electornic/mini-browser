use crate::{css, html, style};

use super::{box_styled_node, layout_tree, outer_rect};

use super::{LayoutBox, layout_tree_with_viewport};

mod block_inline;
mod box_tree;
mod contents;
mod flex;
mod floats;
mod grid;
mod images;
mod layout_values;
mod margins_lines_floats;
mod percent_heights;
mod places;
mod position;
mod reuse;
mod robustness;
mod round3;
mod round7;

fn styled_root(html_source: &str, css_source: &str) -> style::StyledNode {
    let document = html::parse(html_source).unwrap();
    let root = document.roots()[0];
    let stylesheet = css::parse(css_source).unwrap();
    style::style_tree(&document, root, &[stylesheet])
}

/// An absolutely positioned child pushes its parent onto the legacy
/// path (taffy_bridge boundary rule); every case runs with and without.
const LEGACY: &str = r#"<i style="position:absolute"></i>"#;

fn page(body: &str, css: &str, viewport: (f32, f32)) -> LayoutBox {
    let document =
        html::parse(&format!("<!DOCTYPE html><html><body>{body}</body></html>")).unwrap();
    let root = *document.roots().last().unwrap();
    let sheet = css::parse(&format!("body {{ margin: 0; }} {css}")).unwrap();
    let styled = style::style_tree(&document, root, &[sheet]);
    layout_tree_with_viewport(&styled, viewport.0, Some(viewport.1))
}

fn by_class<'a>(layout: &'a LayoutBox, class: &str) -> &'a LayoutBox {
    fn find<'a>(b: &'a LayoutBox, class: &str) -> Option<&'a LayoutBox> {
        let hit = box_styled_node(b).is_some_and(|n| {
            matches!(&n.node_type, crate::dom::NodeType::Element(e)
                if e.attributes.get("class").is_some_and(|c| c.split_whitespace().any(|w| w == class)))
        });
        if hit {
            return Some(b);
        }
        b.children.iter().find_map(|c| find(c, class))
    }
    find(layout, class).unwrap_or_else(|| panic!("no box with class {class}"))
}

/// The widest border box in the tree.
fn widest_box(layout: &LayoutBox) -> f32 {
    let d = &layout.dimensions;
    let own = d.content.width + d.padding.left + d.padding.right + d.border.left + d.border.right;
    layout.children.iter().map(widest_box).fold(own, f32::max)
}

fn height_of(layout: &LayoutBox, class: &str) -> f32 {
    by_class(layout, class).dimensions.content.height
}

fn legacy(body: &str, css: &str) -> LayoutBox {
    page(&format!("{LEGACY}{body}"), css, (800.0, 600.0))
}

fn content(layout: &LayoutBox, class: &str) -> super::Rect {
    by_class(layout, class).dimensions.content
}

fn both(body: &str, css: &str, viewport: f32, check: impl Fn(&LayoutBox, &str)) {
    for (label, prefix) in [("taffy", ""), ("legacy", LEGACY)] {
        let layout = page(&format!("{prefix}{body}"), css, (viewport, 600.0));
        check(&layout, label);
    }
}
