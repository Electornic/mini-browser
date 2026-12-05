use crate::{css, html, layout, render, style};

use super::{Color, CornerRadii, DisplayCommand, ImageCommand, TextCommand, rasterize, translate};

mod controls_order;
mod raster;
mod shadows_gradients_transforms;
mod stacking_effects;
mod text_boxes;

/// Every text command, grouped ones included (step 3: page text sits
/// in `ClipGroup`s — a flat `iter()` misses it).
fn text_commands(commands: &[DisplayCommand]) -> Vec<&TextCommand> {
    let mut out = Vec::new();
    super::walk_commands(commands, &mut |c| {
        if let DisplayCommand::Text(t) = c {
            out.push(t);
        }
    });
    out
}

fn display_list(html_source: &str, css_source: &str) -> Vec<DisplayCommand> {
    let document = html::parse(html_source).unwrap();
    let root = document.roots()[0];
    let stylesheet = css::parse(css_source).unwrap();
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let layout = layout::layout_tree(&styled, 400.0);
    let images = std::collections::HashMap::new();
    render::build_display_list(&layout, &render::PaintContext::empty(&images))
}

fn texts(commands: &[DisplayCommand]) -> Vec<String> {
    text_commands(commands)
        .into_iter()
        .map(|t| t.text.clone())
        .collect()
}

fn solid_rect_colors(commands: &[DisplayCommand]) -> Vec<Color> {
    commands
        .iter()
        .filter_map(|cmd| match cmd {
            DisplayCommand::SolidRect(color, _) => Some(*color),
            _ => None,
        })
        .collect()
}
