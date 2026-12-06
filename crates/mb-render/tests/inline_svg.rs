//! Inline `<svg>` painting (compat round 7 3e): the `<svg>` subtree is
//! styled, serialized by the style pass and drawn through the resvg path
//! `<img src=*.svg>` uses. Synthetic pages only.

use std::collections::HashMap;

use mb_dom::html;
use mb_render::{render, view};
use mb_style::{css, style};

const WHITE: u32 = 0xFF_FF_FF;

/// The page painted at `width` × `height` (CSS px) — `factor` is the
/// device pixel ratio.
fn paint_scaled(
    body: &str,
    css_source: &str,
    width: usize,
    height: usize,
    factor: f32,
) -> Vec<u32> {
    let document = html::parse(&format!("<html><body>{body}</body></html>")).unwrap();
    let sheet = css::parse(&format!("body {{ margin: 0; }} {css_source}")).unwrap();
    let images = HashMap::new();
    let view = view::build_document_view(
        &document,
        &[sheet],
        width,
        height,
        None,
        &images,
        style::InteractionState::default(),
    )
    .unwrap();
    let commands = render::scale_display_list(&view.commands, factor);
    let (w, h) = (
        (width as f32 * factor) as usize,
        (height as f32 * factor) as usize,
    );
    render::rasterize(&commands, w, h)
}

fn paint(body: &str, css_source: &str) -> Vec<u32> {
    paint_scaled(body, css_source, 100, 50, 1.0)
}

fn at(pixels: &[u32], width: usize, x: usize, y: usize) -> u32 {
    pixels[y * width + x]
}

#[test]
fn path_fills_with_current_color_and_leaves_the_rest_transparent() {
    // The left half of the box is a path in the parent's `color`; the
    // right half stays the page white (the raster keeps its alpha).
    let pixels = paint(
        r#"<div style="color: #0000ff"><svg width="20" height="20" viewBox="0 0 10 10" fill="currentColor"><path d="M0 0H5V10H0Z"/></svg></div>"#,
        "svg { display: block; }",
    );
    assert_eq!(at(&pixels, 100, 4, 10), 0x00_00_FF);
    assert_eq!(at(&pixels, 100, 15, 10), WHITE);
    assert_eq!(at(&pixels, 100, 30, 10), WHITE, "nothing past the box");
}

#[test]
fn page_css_reaches_the_svg_children() {
    // `fill` from a rule on the `<path>` (not an attribute), `stroke` and
    // `stroke-width` from a rule on the `<svg>` reaching its `<line>`.
    let pixels = paint(
        r#"<svg class="icon" width="40" height="20"><path d="M0 0H10V10H0Z"/><line x1="20" y1="15" x2="40" y2="15"/></svg>"#,
        ".icon { display: block; stroke: #00ff00; stroke-width: 4px; } .icon path { fill: #ff0000; stroke: none; }",
    );
    assert_eq!(at(&pixels, 100, 5, 5), 0xFF_00_00);
    assert_eq!(at(&pixels, 100, 30, 15), 0x00_FF_00);
    assert_eq!(at(&pixels, 100, 30, 5), WHITE);
}

#[test]
fn view_box_scales_into_the_css_box_centered() {
    // A square viewBox in a 40×20 box: `xMidYMid meet` — the content is
    // 20×20, centered (x 10–30).
    let pixels = paint(
        r#"<svg width="10" height="10" viewBox="0 0 10 10"><rect width="10" height="10" fill="black"/></svg>"#,
        "svg { display: block; width: 40px; height: 20px; }",
    );
    assert_eq!(at(&pixels, 100, 5, 10), WHITE);
    assert_eq!(at(&pixels, 100, 20, 10), 0);
    assert_eq!(at(&pixels, 100, 35, 10), WHITE);
}

#[test]
fn shapes_arcs_and_even_odd_fill() {
    // `circle`, `ellipse`, `polygon`, `polyline` and an arc path; the
    // even-odd ring has a hole.
    let pixels = paint(
        r##"<svg width="100" height="50" style="display:block">
            <path fill-rule="evenodd" fill="black" d="M25 5 A20 20 0 1 1 24.99 5 Z M25 15 A10 10 0 1 1 24.99 15 Z"/>
            <circle cx="60" cy="10" r="5" fill="#f00"/>
            <ellipse cx="80" cy="10" rx="8" ry="4" fill="#0f0"/>
            <polygon points="55,30 65,30 60,40" fill="#00f"/>
            <polyline points="70,35 90,35" stroke="#f00" stroke-width="4" fill="none"/>
        </svg>"##,
        "",
    );
    assert_eq!(at(&pixels, 100, 8, 25), 0, "ring");
    assert_eq!(at(&pixels, 100, 25, 25), WHITE, "even-odd hole");
    assert_eq!(at(&pixels, 100, 60, 10), 0xFF_00_00);
    assert_eq!(at(&pixels, 100, 80, 10), 0x00_FF_00);
    assert_eq!(at(&pixels, 100, 60, 34), 0x00_00_FF);
    assert_eq!(at(&pixels, 100, 80, 35), 0xFF_00_00);
}

#[test]
fn use_draws_a_symbol_from_a_sprite_sheet_elsewhere_in_the_page() {
    // The sprite `<svg>` is hidden; `<use>` in another `<svg>` pulls its
    // `<symbol>` in, and the fill inherits from the `<use>`'s `<svg>`.
    let pixels = paint(
        r##"<svg style="display:none"><symbol id="sq" viewBox="0 0 2 2"><rect width="1" height="2"/></symbol></svg>
            <svg class="i" width="20" height="20"><use href="#sq"/></svg>"##,
        ".i { display: block; fill: #ff0000; }",
    );
    assert_eq!(at(&pixels, 100, 5, 10), 0xFF_00_00);
    assert_eq!(at(&pixels, 100, 15, 10), WHITE);
}

#[test]
fn group_transform_and_opacity_and_the_box_opacity() {
    // `<g transform>` moves its square; the box's `opacity: .5` blends it
    // with the white page.
    let pixels = paint(
        r#"<svg width="40" height="20" style="display:block; opacity: 0.5"><g transform="translate(20 0)"><rect width="10" height="10" fill="black"/></g></svg>"#,
        "",
    );
    assert_eq!(at(&pixels, 100, 5, 5), WHITE);
    let blended = at(&pixels, 100, 25, 5);
    let red = blended >> 16;
    assert!(
        (120..=135).contains(&red),
        "half black over white, got {blended:06x}"
    );
}

#[test]
fn drawn_at_the_device_scale_not_stretched() {
    // At 2× a 1-CSS-px stripe is 2 device pixels wide with a sharp edge.
    let pixels = paint_scaled(
        r#"<svg width="10" height="10" viewBox="0 0 10 10" style="display:block"><rect x="4" width="1" height="10" fill="black"/></svg>"#,
        "",
        20,
        10,
        2.0,
    );
    let row: Vec<u32> = (6..12).map(|x| at(&pixels, 40, x, 10)).collect();
    assert_eq!(row, vec![WHITE, WHITE, 0, 0, WHITE, WHITE]);
}

#[test]
fn a_broken_document_paints_nothing_and_keeps_its_box() {
    // A path with junk data and an element name roxmltree would reject
    // (`x:y` — no namespace) don't stop the page.
    let pixels = paint(
        r#"<svg width="20" height="20" style="display:block"><path d="M0 0 L junk"/></svg><div style="height:10px;background:#f00"></div>"#,
        "",
    );
    assert_eq!(
        at(&pixels, 100, 5, 25),
        0xFF_00_00,
        "the box below still sits at y 20"
    );
    assert_eq!(at(&pixels, 100, 5, 5), WHITE);
}

#[test]
fn svg_with_only_a_view_box_is_as_wide_as_its_container() {
    // No width/height anywhere: Chrome sizes it from the containing block
    // (24px) and the ratio, not 300×150 — the google apps icon.
    let pixels = paint(
        r#"<span style="display:inline-block; width:24px"><svg viewBox="0 0 2 2"><rect width="2" height="2" fill="red"/></svg></span><div style="height:4px; background:blue"></div>"#,
        "",
    );
    assert_eq!(at(&pixels, 100, 12, 12), 0xFF_00_00);
    assert_eq!(at(&pixels, 100, 40, 12), WHITE, "not 300px wide");
    let below = (0..50).find(|&y| at(&pixels, 100, 60, y) == 0x00_00_FF);
    assert!(below.is_some_and(|y| y < 40), "not 150px tall: {below:?}");
}

#[test]
fn an_inherited_fill_loses_to_the_svg_attribute_and_a_mirror_flips_it() {
    // `fill` inherited from the HTML parent doesn't override the `<svg>`'s
    // own `fill` attribute (a CSS rule on the `<svg>` would); `scaleX(-1)`
    // mirrors the drawing (a chevron).
    let pixels = paint(
        r#"<div style="fill: red"><svg width="20" height="10" fill="blue" style="display:block; transform: scaleX(-1)"><rect width="5" height="10"/></svg></div>"#,
        "",
    );
    assert_eq!(at(&pixels, 100, 17, 5), 0x00_00_FF, "mirrored to the right");
    assert_eq!(at(&pixels, 100, 2, 5), WHITE);
}
