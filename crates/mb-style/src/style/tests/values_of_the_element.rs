//! Values that the element decides: shadows and gradients in its font size
//! and colour, and what the audit of 2027-01 found beside them.

use super::*;
use crate::css::StopPosition;

/// The computed `name` of the `.t` in `<div><p class=t>`.
fn computed(css: &str, name: &str) -> Option<Value> {
    computed_in(r#"<div><p class="t">x</p></div>"#, css, name)
}

/// The same of the first child of the root of `html`.
fn computed_in(html: &str, css: &str, name: &str) -> Option<Value> {
    let (document, root) = parse_html(html);
    let styled = style::style_tree(&document, root, &[parse_css(css)]);
    styled.children[0].value(name).cloned()
}

#[test]
fn a_shadow_is_in_the_units_and_the_colour_of_its_element() {
    let css = ".t { font-size: 20px; color: #102030; box-shadow: 0 .5em 1rem -1px }";
    let Some(Value::BoxShadow(shadow)) = computed(css, "box-shadow") else {
        panic!("no shadow");
    };
    assert_eq!((shadow.offset_x, shadow.offset_y), (0.0, 10.0));
    assert_eq!((shadow.blur_radius, shadow.spread_radius), (16.0, -1.0));
    assert_eq!(Some(Value::Color(shadow.color)), rgb(0x10, 0x20, 0x30));

    // Every shadow of a text, its colour before the lengths too.
    let css = ".t { color: red; font-size: 10px;
        text-shadow: 1px 1px 2px black, blue 0 0 1em, 0 calc(1em + 2px) currentColor }";
    let Some(Value::TextShadow(shadows)) = computed(css, "text-shadow") else {
        panic!("no shadow");
    };
    let seen: Vec<_> = shadows
        .iter()
        .map(|s| (s.offset_y, s.blur_radius, s.color.r, s.color.b))
        .collect();
    assert_eq!(
        seen,
        [(1.0, 2.0, 0, 0), (0.0, 10.0, 0, 255), (12.0, 0.0, 255, 0)]
    );
    // One that is wrong takes all with it.
    let css = ".t { text-shadow: 1px 1px red } .t { text-shadow: 1px 1px blue, 5 5 }";
    assert!(
        matches!(computed(css, "text-shadow"), Some(Value::TextShadow(s)) if s[0].color.r == 255)
    );
}

#[test]
fn a_gradient_is_in_the_units_and_the_colour_of_its_element() {
    let css = ".t { color: #0a0b0c; font-size: 20px;
        background: linear-gradient(currentColor, red 2em, blue calc(100% - 1rem)) }";
    let Some(Value::Gradient(gradient)) = computed(css, "background-image") else {
        panic!("no gradient");
    };
    let stops = &gradient.stops;
    assert_eq!(Some(Value::Color(stops[0].color)), rgb(10, 11, 12));
    assert_eq!(stops[1].position, Some(StopPosition::Px(40.0)));
    let end = StopPosition::Both {
        fraction: 1.0,
        px: -16.0,
    };
    assert_eq!(stops[2].position, Some(end));
}

#[test]
fn what_is_no_length_leaves_the_earlier_value() {
    for (css, name) in [
        ("margin: 7px; margin: 5", "margin-left"),
        ("margin: 7px; margin: 1foo auto", "margin-left"),
        ("padding: 7px; padding: 1px 2zz", "padding-left"),
        ("width: 7px; width: 300", "width"),
        ("width: 7px; width: 2foo", "width"),
        (
            "border-left-width: 7px; border-left-width: 3",
            "border-left",
        ),
    ] {
        let css = format!(".t {{ {css} }}");
        assert_eq!(
            computed(&css, name),
            Some(Value::Length(7.0, Unit::Px)),
            "{css}"
        );
    }
    // A border is never under 0 wide.
    for width in ["calc(1px - 3px)", "calc(1px - 1em)"] {
        let css = format!(".t {{ border: {width} solid }}");
        assert_eq!(
            computed(&css, "border-left"),
            Some(Value::Length(0.0, Unit::Px)),
            "{css}"
        );
    }
    let keyword = |k: &str| Some(Value::Keyword(k.into()));
    assert_eq!(
        computed(".t { flex: 1 1 max-content }", "flex-basis"),
        keyword("max-content")
    );
}

#[test]
fn a_background_position_takes_its_centre_first() {
    let css = ".t { background: url(a.png) center bottom 10px no-repeat }";
    assert_eq!(
        computed(css, "background-position-x"),
        Some(Value::Length(50.0, Unit::Percent))
    );
    assert!(matches!(
        computed(css, "background-position-y"),
        Some(Value::Calc(_))
    ));
    assert!(computed(css, "background-image").is_some());
}

#[test]
fn a_line_height_in_percent_is_inherited_as_a_length() {
    let html = r#"<div><p><span class="t">x</span></p></div>"#;
    let (document, root) = parse_html(html);
    let css = "p { font-size: 10px; line-height: 150% } .t { font-size: 40px }";
    let styled = style::style_tree(&document, root, &[parse_css(css)]);
    let inner = &styled.children[0].children[0];
    assert_eq!(
        inner.value("line-height"),
        Some(&Value::Length(15.0, Unit::Px))
    );
}

#[test]
fn either_name_of_a_text_decoration_sets_its_lines() {
    let html = r#"<div><a class="t" href="/x">x</a></div>"#;
    let line = |css: &str| match computed_in(html, &format!(".t {{ {css} }}"), "text-decoration") {
        Some(Value::Keyword(k)) => k,
        other => panic!("{other:?}"),
    };
    assert_eq!(line(""), "underline");
    assert_eq!(line("text-decoration-line: none"), "none");
    assert_eq!(
        line("text-decoration-line: none; text-decoration: underline dotted red 2px"),
        "underline"
    );
    assert_eq!(line("text-decoration: none; text-decoration: foo"), "none");
    assert_eq!(line("--d: none; text-decoration: var(--d)"), "none");
    assert_eq!(line("text-decoration: rgb(1, 2, 3) wavy"), "none");
}

#[test]
fn every_property_of_a_cycle_is_invalid_whatever_its_name() {
    for (a, b) in [("--a", "--b"), ("--b", "--a")] {
        let css = format!(
            ".t {{ {a}: var({b}, red); {b}: var({a}, blue); --out: var({a}, green);
             color: var({b}, black) }}"
        );
        assert_eq!(computed(&css, "color"), rgb(0, 0, 0), "{css}");
        let css = css
            .replace("color: var(--b", "color: var(--out")
            .replace("color: var(--a", "color: var(--out");
        assert_eq!(computed(&css, "color"), rgb(0, 128, 0), "{css}");
    }
    // Two cycles that share a property are one.
    let css = ".t { --a: var(--b, red) var(--d, red); --b: var(--a, red); --d: var(--b, red);
        color: var(--d, blue) }";
    assert_eq!(computed(css, "color"), rgb(0, 0, 255));
}

#[test]
fn the_css_of_a_shape_wins_over_its_attributes_and_brings_what_it_names() {
    let html = r##"<div><svg viewBox="0 0 9 9"><g><path class="p" fill="#ff0000"/></g>
        <path class="q" style="fill:url(#g)"/></svg><b><linearGradient id="g"></linearGradient></b></div>"##;
    let (document, root) = parse_html(html);
    let css = "svg, .p { fill: #0000ff }";
    let styled = style::style_tree(&document, root, &[parse_css(css)]);
    let svg = styled.children[0].svg.as_ref().unwrap();
    let markup = svg.markup(9.0, 9.0);
    let path = &markup[markup.find("<path").unwrap()..];
    let path = &path[..path.find("/>").unwrap()];
    assert!(path.contains("style=\"fill:#0000ff\""), "{markup}");
    assert!(
        markup.contains("<defs>") && markup.contains("id=\"g\""),
        "{markup}"
    );
}
