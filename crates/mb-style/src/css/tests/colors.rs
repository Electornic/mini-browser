use super::*;

// ---- compat round 4 step 5b: colours ----

#[test]
fn modern_rgb_with_slash_alpha_and_none() {
    let color = |v: &str| decls(&format!("color: {v}")).get("color").cloned();
    assert_eq!(color("rgb(241 245 249)"), Some(rgb(241, 245, 249)));
    assert_eq!(
        color("rgb(255 255 255 / 70%)"),
        Some(rgba(255, 255, 255, 179))
    );
    assert_eq!(color("rgb(0 0 0 / .5)"), Some(rgba(0, 0, 0, 128)));
    // `none` = 0, numbers and percentages mix in the modern syntax.
    assert_eq!(color("rgb(none 100% 0 / none)"), Some(rgba(0, 255, 0, 0)));
    // `rgba()` is the same function: either takes an alpha or not.
    assert_eq!(color("rgba(1 2 3)"), Some(rgb(1, 2, 3)));
    assert_eq!(color("rgb(0, 0, 0, 16%)"), Some(rgba(0, 0, 0, 41)));
    assert_eq!(
        color("rgba(245, 245, 247, .8)"),
        Some(rgba(245, 245, 247, 204))
    );
    // Clamped, rounded.
    assert_eq!(color("rgb(300 -5 127.5 / 2)"), Some(rgb(255, 0, 128)));
    for bad in [
        "rgb(1 2)",
        "rgb(1 2 3 4)",
        "rgb(1 2 3 / 4 5)",
        "rgb(1, 2 3)",
        "rgb(1 2 3, .5)",
        "rgb(1deg 2 3)",
    ] {
        assert_eq!(color(bad), None, "{bad}");
    }
}

#[test]
fn comma_rgb_rejects_mixed_number_and_percent() {
    let color = |v: &str| decls(&format!("color: {v}")).get("color").cloned();
    assert_eq!(color("rgb(100%, 0%, 50%)"), Some(rgb(255, 0, 128)));
    assert_eq!(color("rgb(100%, 0, 50%)"), None);
    // `none` needs the space syntax.
    assert_eq!(color("rgb(none, 0, 0)"), None);
    // The alpha may be either kind.
    assert_eq!(color("rgba(10, 20, 30, 50%)"), Some(rgba(10, 20, 30, 128)));
}

#[test]
fn hsl_both_syntaxes_and_hue_units() {
    let color = |v: &str| decls(&format!("color: {v}")).get("color").cloned();
    assert_eq!(color("hsla(0,0%,100%,.9)"), Some(rgba(255, 255, 255, 230)));
    assert_eq!(color("hsl(120, 100%, 50%)"), Some(rgb(0, 255, 0)));
    assert_eq!(
        color("hsl(240deg 100% 50% / 50%)"),
        Some(rgba(0, 0, 255, 128))
    );
    assert_eq!(color("hsl(0.5turn 100 25)"), Some(rgb(0, 128, 128)));
    assert_eq!(color("hsl(-120 100% 50%)"), Some(rgb(0, 0, 255)));
    assert_eq!(color("hsl(3.14159rad 100% 50%)"), Some(rgb(0, 255, 255)));
    // Legacy saturation/lightness must be percentages.
    assert_eq!(color("hsl(0, 100, 50)"), None);
    assert_eq!(color("hsl(10%, 100%, 50%)"), None);
    // `oklch()` and `color-mix()` stay unsupported (step 5b memo).
    assert_eq!(color("oklch(70% 0.1 200)"), None);
    assert_eq!(color("color-mix(in srgb, red, blue)"), None);
}

#[test]
fn system_colors_resolve_to_light_values() {
    // Measured in Chrome's light theme (5b memo); any case.
    let d = decls(
        "color: CanvasText; background-color: buttonface; border-color: canvastext; \
             outline-color: GrayText",
    );
    assert_eq!(d["color"], rgb(0, 0, 0));
    assert_eq!(d["background-color"], rgb(239, 239, 239));
    assert_eq!(d["border-top-color"], rgb(0, 0, 0));
    assert_eq!(d["outline-color"], rgb(128, 128, 128));
    assert_eq!(decls("color: Highlight")["color"], rgba(128, 188, 254, 153));
    // In the colour slots of shorthands and dedicated parsers too.
    assert_eq!(
        decls("background: windowText")["background-color"],
        rgb(0, 0, 0)
    );
    assert_eq!(
        decls("border: 1px solid CanvasText")["border-top-color"],
        rgb(0, 0, 0)
    );
    assert!(matches!(
        decls("box-shadow: 0 0 1px Highlight")["box-shadow"],
        Value::BoxShadow(_)
    ));
    // Only where a colour goes: elsewhere the names are identifiers.
    assert_eq!(decls("grid-area: menu")["grid-area"], kw("menu"));
    assert_eq!(
        decls("transition-property: background")["transition-property"],
        kw("background")
    );
    // Every listed name parses, the table is sorted.
    for (name, _) in super::super::color::SYSTEM_COLORS {
        assert!(
            matches!(decls(&format!("color: {name}"))["color"], Value::Color(_)),
            "{name}"
        );
    }
    assert!(
        super::super::color::SYSTEM_COLORS
            .windows(2)
            .all(|w| w[0].0 < w[1].0)
    );
}
