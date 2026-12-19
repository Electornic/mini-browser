// What a computed value can change downstream (compat round 8 0a).

use crate::style::{PropertyEffect, is_inherited, property_effect};

#[test]
fn colours_shadows_and_visibility_only_paint() {
    for name in [
        "color",
        "background-color",
        "border-left-color",
        "box-shadow",
        "border-top-left-radius",
        "border-end-start-radius",
        "opacity",
        "visibility",
        "text-decoration-color",
        "text-decoration-line",
        "fill",
        "stroke-width",
        "outline-width",
    ] {
        assert_eq!(property_effect(name), PropertyEffect::Paint, "{name}");
    }
}

#[test]
fn sizes_fonts_borders_and_unknown_names_reach_layout() {
    // A border's style and width size the box (`none` takes the width
    // away); a name the table doesn't know is treated as layout.
    for name in [
        "font-weight",
        "font-size",
        "display",
        "width",
        "padding-top",
        "border-top-style",
        "border-top-width",
        "line-height",
        "content",
        "position",
        // `none` ↔ a value changes fixed descendants' containing block.
        "transform",
        "filter",
        "made-up-property",
    ] {
        assert_eq!(property_effect(name), PropertyEffect::Layout, "{name}");
    }
}

#[test]
fn inheritance_follows_the_engines_list() {
    assert!(is_inherited("color"));
    assert!(is_inherited("font-weight"));
    assert!(!is_inherited("background-color"));
    assert!(!is_inherited("width"));
}
