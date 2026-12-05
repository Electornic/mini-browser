use super::*;

#[test]
fn parses_keyword_and_shorthand_hex_values() {
    let stylesheet = parse(
        r#"
                p {
                    display: block;
                    color: #0f0;
                }
            "#,
    )
    .unwrap();

    let declarations = &stylesheet.rules[0].declarations;
    assert_eq!(declarations[0].value, Value::Keyword("block".into()));
    assert_eq!(
        declarations[1].value,
        Value::Color(Color {
            r: 0,
            g: 255,
            b: 0,
            a: 255,
        })
    );
}

#[test]
fn border_radius_single_value_expands_to_uniform_corners() {
    let stylesheet = parse("div { border-radius: 8px; }").unwrap();
    let names: Vec<&str> = stylesheet.rules[0]
        .declarations
        .iter()
        .map(|decl| decl.name.as_str())
        .collect();

    assert_eq!(
        names,
        vec![
            "border-top-left-radius",
            "border-top-right-radius",
            "border-bottom-right-radius",
            "border-bottom-left-radius",
        ]
    );
    for decl in &stylesheet.rules[0].declarations {
        assert_eq!(decl.value, Value::Length(8.0, Unit::Px));
    }
}

#[test]
fn border_radius_two_values_pair_diagonal_corners() {
    let stylesheet = parse("div { border-radius: 8px 12px; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;

    assert_eq!(decls[0].name, "border-top-left-radius");
    assert_eq!(decls[0].value, Value::Length(8.0, Unit::Px));
    assert_eq!(decls[1].name, "border-top-right-radius");
    assert_eq!(decls[1].value, Value::Length(12.0, Unit::Px));
    assert_eq!(decls[2].name, "border-bottom-right-radius");
    assert_eq!(decls[2].value, Value::Length(8.0, Unit::Px));
    assert_eq!(decls[3].name, "border-bottom-left-radius");
    assert_eq!(decls[3].value, Value::Length(12.0, Unit::Px));
}

#[test]
fn border_radius_four_values_assign_each_corner() {
    let stylesheet = parse("div { border-radius: 1px 2px 3px 4px; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;

    assert_eq!(decls[0].value, Value::Length(1.0, Unit::Px));
    assert_eq!(decls[1].value, Value::Length(2.0, Unit::Px));
    assert_eq!(decls[2].value, Value::Length(3.0, Unit::Px));
    assert_eq!(decls[3].value, Value::Length(4.0, Unit::Px));
}

#[test]
fn border_radius_three_values_share_minor_diagonal() {
    let stylesheet = parse("div { border-radius: 1px 2px 3px; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;

    assert_eq!(decls[0].value, Value::Length(1.0, Unit::Px));
    assert_eq!(decls[1].value, Value::Length(2.0, Unit::Px));
    assert_eq!(decls[2].value, Value::Length(3.0, Unit::Px));
    assert_eq!(decls[3].value, Value::Length(2.0, Unit::Px));
}

#[test]
fn explicit_corner_property_overrides_shorthand_when_listed_after() {
    let stylesheet = parse("div { border-radius: 8px; border-top-left-radius: 12px; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;

    assert_eq!(decls.len(), 5);
    assert_eq!(decls[4].name, "border-top-left-radius");
    assert_eq!(decls[4].value, Value::Length(12.0, Unit::Px));
}

#[test]
fn parses_named_colors_into_color_values() {
    let stylesheet = parse(
        r#"
                .a { color: red; background-color: transparent; }
                .b { color: SkyBlue; border-color: cyan; }
            "#,
    )
    .unwrap();

    assert_eq!(
        stylesheet.rules[0].declarations[0].value,
        Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        })
    );
    assert_eq!(
        stylesheet.rules[0].declarations[1].value,
        Value::Color(Color {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        })
    );
    // Every CSS named colour since follow-up F2 (was the 22 basics).
    assert_eq!(
        stylesheet.rules[1].declarations[0].value,
        Value::Color(Color {
            r: 135,
            g: 206,
            b: 235,
            a: 255,
        })
    );
    assert_eq!(
        stylesheet.rules[1].declarations[1].value,
        Value::Color(Color {
            r: 0,
            g: 255,
            b: 255,
            a: 255,
        })
    );
}

#[test]
fn parses_rgb_function_into_opaque_color() {
    let stylesheet = parse("p { color: rgb(34, 68, 102); }").unwrap();
    assert_eq!(
        stylesheet.rules[0].declarations[0].value,
        Value::Color(Color {
            r: 34,
            g: 68,
            b: 102,
            a: 255,
        })
    );
}

#[test]
fn parses_rgba_function_with_fractional_alpha() {
    let stylesheet = parse("p { background-color: rgba(255, 0, 0, 0.5); }").unwrap();
    assert_eq!(
        stylesheet.rules[0].declarations[0].value,
        Value::Color(Color {
            r: 255,
            g: 0,
            b: 0,
            a: 128,
        })
    );
}

#[test]
fn rgb_function_clamps_out_of_range_components() {
    let stylesheet = parse("p { color: rgb(300, 12, 0); }").unwrap();
    assert_eq!(
        stylesheet.rules[0].declarations[0].value,
        Value::Color(Color {
            r: 255,
            g: 12,
            b: 0,
            a: 255,
        })
    );
}

#[test]
fn parses_percent_em_and_rem_length_units() {
    let stylesheet = parse(
        r#"
                .a {
                    width: 50%;
                    padding: 1.5em;
                    font-size: 0.875rem;
                }
            "#,
    )
    .unwrap();

    let decls = &stylesheet.rules[0].declarations;
    // Phase 6.K expands `padding` into the four per-side longhands,
    // so look up properties by name rather than by index.
    let by_name = |target: &str| {
        decls
            .iter()
            .find(|d| d.name == target)
            .unwrap_or_else(|| panic!("missing declaration {target}"))
    };
    assert_eq!(by_name("width").value, Value::Length(50.0, Unit::Percent));
    assert_eq!(by_name("padding-top").value, Value::Length(1.5, Unit::Em));
    assert_eq!(by_name("padding-right").value, Value::Length(1.5, Unit::Em));
    assert_eq!(
        by_name("padding-bottom").value,
        Value::Length(1.5, Unit::Em)
    );
    assert_eq!(by_name("padding-left").value, Value::Length(1.5, Unit::Em));
    assert_eq!(by_name("font-size").value, Value::Length(0.875, Unit::Rem));
}

#[test]
fn skips_invalid_declarations() {
    let stylesheet = parse("div { color red; font-size: 16px; }").unwrap();

    assert_eq!(stylesheet.rules.len(), 1);
    assert_eq!(stylesheet.rules[0].declarations.len(), 1);
    assert_eq!(stylesheet.rules[0].declarations[0].name, "font-size");
}

#[test]
fn parses_unitless_integer_as_number() {
    let stylesheet = parse(".a { z-index: 5; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;

    assert_eq!(decls[0].name, "z-index");
    assert_eq!(decls[0].value, Value::Number(5.0));
}

#[test]
fn parses_negative_number_for_z_index() {
    let stylesheet = parse(".a { z-index: -2; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;

    assert_eq!(decls[0].value, Value::Number(-2.0));
}

#[test]
fn parses_negative_length_with_unit() {
    let stylesheet = parse(".a { margin-left: -10px; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;

    assert_eq!(decls[0].value, Value::Length(-10.0, Unit::Px));
}

#[test]
fn parses_unitless_decimal_as_number() {
    let stylesheet = parse(".a { line-height: 1.5; }").unwrap();
    let decls = &stylesheet.rules[0].declarations;

    assert_eq!(decls[0].value, Value::Number(1.5));
}

#[test]
fn parses_linear_gradient_default_direction_and_auto_stops() {
    let stylesheet = parse(".a { background-image: linear-gradient(red, blue); }").unwrap();
    let decl = &stylesheet.rules[0].declarations[0];

    let gradient = match &decl.value {
        Value::Gradient(gradient) => gradient,
        other => panic!("expected Gradient, got {other:?}"),
    };
    assert_eq!(
        gradient.kind,
        GradientKind::Linear(GradientDirection::ToBottom)
    );
    assert_eq!(gradient.stops.len(), 2);
    assert_eq!(gradient.stops[0].position, None);
    assert_eq!(gradient.stops[1].position, None);
    assert_eq!(gradient.stops[0].color.r, 255);
    assert_eq!(gradient.stops[1].color.b, 255);
}

#[test]
fn parses_linear_gradient_with_explicit_direction() {
    let stylesheet =
        parse(".a { background-image: linear-gradient(to right, red, blue); }").unwrap();
    let gradient = match &stylesheet.rules[0].declarations[0].value {
        Value::Gradient(gradient) => gradient,
        other => panic!("expected Gradient, got {other:?}"),
    };
    assert_eq!(
        gradient.kind,
        GradientKind::Linear(GradientDirection::ToRight)
    );
}
