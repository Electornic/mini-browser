use super::*;

#[test]
fn important_beats_more_specific_normal() {
    let p = styled_p(
        r#"<p id="x" class="a">x</p>"#,
        "#x { width: 1px; } .a { width: 2px !important; } p.a { width: 3px; }",
    );
    assert_eq!(p.value("width"), Some(&px(2.0)));
}

#[test]
fn important_declarations_cascade_by_specificity_then_order() {
    let p = styled_p(
        r#"<p id="x" class="a">x</p>"#,
        "#x { width: 1px !important; } .a { width: 2px !important; }              .a { height: 3px !important; } p { height: 4px !important; } .a { height: 5px !important; }",
    );
    assert_eq!(
        p.value("width"),
        Some(&px(1.0)),
        "more specific important wins"
    );
    assert_eq!(
        p.value("height"),
        Some(&px(5.0)),
        "later important of equal specificity wins"
    );
}

#[test]
fn important_inline_beats_important_author() {
    let p = styled_p(
        r#"<p class="a" style="width: 9px !important; height: 8px">x</p>"#,
        ".a { width: 1px !important; height: 2px !important; } #none, p { top: 1px; }",
    );
    assert_eq!(
        p.value("width"),
        Some(&px(9.0)),
        "inline important > author important"
    );
    assert_eq!(
        p.value("height"),
        Some(&px(2.0)),
        "author important > inline normal"
    );
}

#[test]
fn important_shorthand_beats_more_specific_normal_longhand() {
    let p = styled_p(
        r#"<p class="a b">x</p>"#,
        ".a.b { margin-left: 3px; } .a { margin: 1px !important; }",
    );
    assert_eq!(p.value("margin-left"), Some(&px(1.0)));
}

#[test]
fn important_inside_a_non_matching_media_block_does_not_apply() {
    let p = styled_p(
        r#"<p class="a">x</p>"#,
        ".a { width: 1px; } @media (max-width: 600px) { .a { width: 2px !important; } }",
    );
    assert_eq!(
        p.value("width"),
        Some(&px(1.0)),
        "1280px viewport: the block is false"
    );
}

#[test]
fn root_custom_property_reaches_body_descendants() {
    let styled = style_page(PAGE, ":root { --x: 5px; } p { margin-left: var(--x); }");
    let p = find_tag(&styled, "p").unwrap();
    assert_eq!(p.value("margin-left"), Some(&Value::Length(5.0, Unit::Px)));
}

#[test]
fn html_attribute_selector_matches_the_document_element() {
    let styled = style_page(
        PAGE,
        "html[data-theme=dark] p { width: 7px; } html { height: 9px; }",
    );
    assert_eq!(
        find_tag(&styled, "p").unwrap().value("width"),
        Some(&Value::Length(7.0, Unit::Px))
    );
    assert_eq!(
        find_tag(&styled, "html").unwrap().value("height"),
        Some(&Value::Length(9.0, Unit::Px))
    );
}

#[test]
fn rem_resolves_against_the_html_font_size() {
    let styled = style_page(PAGE, "html { font-size: 10px; } p { width: 2rem; }");
    assert_eq!(
        find_tag(&styled, "p").unwrap().value("width"),
        Some(&Value::Length(20.0, Unit::Px))
    );
}

#[test]
fn root_font_size_does_not_override_a_body_rule() {
    // `:root` (0,1,0) only matches <html>; `body` (0,0,1) still sets the
    // body's size, and rem is still the html one — as in Chrome.
    let styled = style_page(
        PAGE,
        ":root { font-size: 10px; } body { font-size: 14px; } p { width: 1rem; }",
    );
    let p = find_tag(&styled, "p").unwrap();
    assert_eq!(p.value("font-size"), Some(&Value::Length(14.0, Unit::Px)));
    assert_eq!(p.value("width"), Some(&Value::Length(10.0, Unit::Px)));
    assert_eq!(
        find_tag(&styled, "body").unwrap().value("font-size"),
        Some(&Value::Length(14.0, Unit::Px))
    );
}

#[test]
fn custom_properties_inherit_without_being_copied_into_each_node() {
    // Hundreds of `:root` tokens copied into every node made GitHub's
    // style pass blow the budget (step 1r); they live in a shared scope.
    let styled = style_page(
        PAGE,
        ":root { --x: 5px; --unused: 1px; } div { --y: 3px; } p { margin-left: var(--x); width: var(--y); }",
    );
    let p = find_tag(&styled, "p").unwrap();
    assert_eq!(p.value("margin-left"), Some(&Value::Length(5.0, Unit::Px)));
    assert_eq!(p.value("width"), Some(&Value::Length(3.0, Unit::Px)));
    for node in [&styled, find_tag(&styled, "div").unwrap(), p] {
        assert!(
            node.specified_values
                .keys()
                .all(|name| !name.starts_with("--")),
            "{:?}",
            node.specified_values.keys().collect::<Vec<_>>()
        );
    }
}

#[test]
fn unitless_zero_through_var_is_a_px_length() {
    let styled = style_page(
        PAGE,
        ":root { --z: 0; } p { top: var(--z); line-height: var(--z); }",
    );
    let p = find_tag(&styled, "p").unwrap();
    assert_eq!(p.value("top"), Some(&Value::Length(0.0, Unit::Px)));
    assert_eq!(p.value("line-height"), Some(&Value::Number(0.0)));
}

#[test]
fn border_none_zeroes_width() {
    // A side whose computed style is none/hidden has a 0 border width —
    // later `border: none` beats an earlier width, and a shorthand that
    // omits the style resets it to none (CSS 2.1 §8.5.3).
    let border = |html_class: &str, css: &str| {
        let styled = styled_p(&format!(r#"<p class="{html_class}">x</p>"#), css);
        ["top", "right", "bottom", "left"]
            .map(|side| styled.value(&format!("border-{side}")).cloned())
    };
    let zero = Some(px(0.0));
    assert_eq!(
        border("a b", ".a { border: 1px solid red; } .b { border: none; }"),
        [zero.clone(), zero.clone(), zero.clone(), zero.clone()]
    );
    assert_eq!(
        border(
            "a",
            ".a { border-top: 2px solid; border-style: hidden none; }"
        )[0],
        zero
    );
    assert_eq!(
        border("a", ".a { border-top: 2px; }")[0],
        zero,
        "style omitted = none"
    );
    assert_eq!(border("a", ".a { border: 2px solid; }")[0], Some(px(2.0)));
    assert_eq!(
        border("a", ".a { border-bottom: 3px dotted; }")[2],
        Some(px(3.0))
    );
}

#[test]
fn global_keywords_resolve_in_the_cascade() {
    let page =
        r#"<!DOCTYPE html><html><body><div class="d"><p class="p">x</p></div></body></html>"#;
    let p_of = |css: &str| {
        find_tag(
            &style_page(
                page,
                &format!(".d {{ color: #ff0000; margin-left: 5px; }} {css}"),
            ),
            "p",
        )
        .unwrap()
        .clone()
    };
    let red = Value::Color(Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    });
    let blue = Value::Color(Color {
        r: 0,
        g: 0,
        b: 255,
        a: 255,
    });
    // inherit: the parent's computed value, inherited property or not.
    let p = p_of("p { color: blue; } .p { color: inherit; margin-left: inherit; }");
    assert_eq!(p.value("color"), Some(&red));
    assert_eq!(p.value("margin-left"), Some(&px(5.0)));
    // initial: no value (the consumer's initial), even for an inherited one.
    let p = p_of(".p { color: initial; margin-left: initial; }");
    assert_eq!(p.value("color"), None);
    assert_eq!(p.value("margin-left"), None);
    // unset / revert / revert-layer (≈ unset): inherited → parent, else initial.
    for kw in ["unset", "revert", "revert-layer"] {
        let p = p_of(&format!(
            "p {{ color: blue; margin-left: 9px; }} .p {{ color: {kw}; margin-left: {kw}; }}"
        ));
        assert_eq!(p.value("color"), Some(&red), "{kw}");
        assert_eq!(p.value("margin-left"), None, "{kw}");
    }
    let _ = blue;
}

#[test]
fn all_unset_resets_earlier_declarations_and_ua_defaults() {
    let page = r#"<!DOCTYPE html><html><body><div class="d"><button class="b">x</button></div></body></html>"#;
    let styled = style_page(
        page,
        ".d { color: #ff0000; } button { margin-left: 7px; } .b { all: unset; padding-left: 2px; }",
    );
    let button = find_tag(&styled, "button").unwrap();
    assert_eq!(
        button.value("margin-left"),
        None,
        "earlier author value reset"
    );
    assert_eq!(
        button.value("padding-left"),
        Some(&px(2.0)),
        "later declaration applies"
    );
    assert_eq!(button.value("border-top"), None, "UA border reset");
    assert_eq!(
        button.value("color"),
        Some(&Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255
        })),
        "unset inherits"
    );
}
