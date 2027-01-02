use super::*;

#[test]
fn parses_box_shadow_full_form() {
    let stylesheet = parse(".a { box-shadow: 5px 10px 15px 2px black; }").unwrap();
    let value = &stylesheet.rules[0].declarations[0].value;
    let shadow = match value {
        Value::BoxShadow(shadow) => *shadow,
        other => panic!("expected BoxShadow, got {other:?}"),
    };
    assert_eq!(
        shadow,
        BoxShadow {
            offset_x: 5.0,
            offset_y: 10.0,
            blur_radius: 15.0,
            spread_radius: 2.0,
            color: Color {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
        }
    );
}

#[test]
fn parses_box_shadow_minimal_form_uses_defaults() {
    let stylesheet = parse(".a { box-shadow: 5px 10px #000; }").unwrap();
    let shadow = match &stylesheet.rules[0].declarations[0].value {
        Value::BoxShadow(shadow) => *shadow,
        other => panic!("expected BoxShadow, got {other:?}"),
    };
    assert_eq!(shadow.offset_x, 5.0);
    assert_eq!(shadow.offset_y, 10.0);
    assert_eq!(shadow.blur_radius, 0.0);
    assert_eq!(shadow.spread_radius, 0.0);
    assert_eq!(
        shadow.color,
        Color {
            r: 0,
            g: 0,
            b: 0,
            a: 255
        }
    );
}

#[test]
fn parses_box_shadow_with_negative_offsets() {
    let stylesheet = parse(".a { box-shadow: -3px -4px 8px red; }").unwrap();
    let shadow = match &stylesheet.rules[0].declarations[0].value {
        Value::BoxShadow(shadow) => *shadow,
        other => panic!("expected BoxShadow, got {other:?}"),
    };
    assert_eq!(shadow.offset_x, -3.0);
    assert_eq!(shadow.offset_y, -4.0);
    assert_eq!(shadow.blur_radius, 8.0);
    assert_eq!(shadow.color.r, 255);
}

#[test]
fn parses_text_shadow_full_form() {
    let stylesheet = parse(".a { text-shadow: 2px 3px 4px red; }").unwrap();
    let shadow = match &stylesheet.rules[0].declarations[0].value {
        Value::TextShadow(shadows) => shadows[0],
        other => panic!("expected TextShadow, got {other:?}"),
    };
    assert_eq!(
        shadow,
        TextShadow {
            offset_x: 2.0,
            offset_y: 3.0,
            blur_radius: 4.0,
            color: Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
        }
    );
}

#[test]
fn parses_text_shadow_minimal_form_uses_defaults() {
    let stylesheet = parse(".a { text-shadow: 2px 3px black; }").unwrap();
    let shadow = match &stylesheet.rules[0].declarations[0].value {
        Value::TextShadow(shadows) => shadows[0],
        other => panic!("expected TextShadow, got {other:?}"),
    };
    assert_eq!(shadow.offset_x, 2.0);
    assert_eq!(shadow.offset_y, 3.0);
    assert_eq!(shadow.blur_radius, 0.0);
    assert_eq!(
        shadow.color,
        Color {
            r: 0,
            g: 0,
            b: 0,
            a: 255
        }
    );
}

#[test]
fn parses_radial_gradient_as_radial_kind() {
    let stylesheet = parse(".a { background-image: radial-gradient(red, blue); }").unwrap();
    let gradient = match &stylesheet.rules[0].declarations[0].value {
        Value::Gradient(gradient) => gradient,
        other => panic!("expected Gradient, got {other:?}"),
    };
    assert_eq!(
        gradient.kind,
        GradientKind::Radial {
            at: super::super::GradientCenter::CENTER
        }
    );
    assert_eq!(gradient.stops.len(), 2);
}

#[test]
fn parses_double_quoted_url_as_image_url() {
    let stylesheet = parse(r#".a { background-image: url("img/logo.png"); }"#).unwrap();
    let value = &stylesheet.rules[0].declarations[0].value;
    assert_eq!(value, &Value::ImageUrl("img/logo.png".to_string()));
}

#[test]
fn parses_single_quoted_url_as_image_url() {
    let stylesheet = parse(".a { background-image: url('logo.png'); }").unwrap();
    let value = &stylesheet.rules[0].declarations[0].value;
    assert_eq!(value, &Value::ImageUrl("logo.png".to_string()));
}

#[test]
fn parses_unquoted_url_trims_outer_whitespace() {
    let stylesheet = parse(".a { background-image: url(  /static/bg.png  ); }").unwrap();
    let value = &stylesheet.rules[0].declarations[0].value;
    assert_eq!(value, &Value::ImageUrl("/static/bg.png".to_string()));
}

#[test]
fn parses_transform_translate_two_args() {
    let stylesheet = parse(".a { transform: translate(10px, 20px); }").unwrap();
    let value = &stylesheet.rules[0].declarations[0].value;
    let ops = match value {
        Value::TransformList(ops) => ops,
        other => panic!("expected TransformList, got {other:?}"),
    };
    assert_eq!(
        ops.as_slice(),
        &[TransformOp::Translate { x: 10.0, y: 20.0 }]
    );
}

#[test]
fn parses_transform_translate_one_arg_defaults_y_to_zero() {
    let stylesheet = parse(".a { transform: translate(10px); }").unwrap();
    let ops = match &stylesheet.rules[0].declarations[0].value {
        Value::TransformList(ops) => ops.clone(),
        other => panic!("expected TransformList, got {other:?}"),
    };
    assert_eq!(
        ops.as_slice(),
        &[TransformOp::Translate { x: 10.0, y: 0.0 }]
    );
}

#[test]
fn parses_transform_translate_axis_helpers() {
    let stylesheet = parse(".a { transform: translateX(5px) translateY(-7px); }").unwrap();
    let ops = match &stylesheet.rules[0].declarations[0].value {
        Value::TransformList(ops) => ops.clone(),
        other => panic!("expected TransformList, got {other:?}"),
    };
    assert_eq!(
        ops.as_slice(),
        &[
            TransformOp::Translate { x: 5.0, y: 0.0 },
            TransformOp::Translate { x: 0.0, y: -7.0 },
        ]
    );
}

#[test]
fn parses_transform_scale_uniform_one_arg() {
    let stylesheet = parse(".a { transform: scale(2); }").unwrap();
    let ops = match &stylesheet.rules[0].declarations[0].value {
        Value::TransformList(ops) => ops.clone(),
        other => panic!("expected TransformList, got {other:?}"),
    };
    assert_eq!(ops.as_slice(), &[TransformOp::Scale { x: 2.0, y: 2.0 }]);
}

#[test]
fn parses_transform_scale_two_args_and_axis_helpers() {
    let stylesheet = parse(".a { transform: scale(1.5, 0.5) scaleX(3) scaleY(0.25); }").unwrap();
    let ops = match &stylesheet.rules[0].declarations[0].value {
        Value::TransformList(ops) => ops.clone(),
        other => panic!("expected TransformList, got {other:?}"),
    };
    assert_eq!(
        ops.as_slice(),
        &[
            TransformOp::Scale { x: 1.5, y: 0.5 },
            TransformOp::Scale { x: 3.0, y: 1.0 },
            TransformOp::Scale { x: 1.0, y: 0.25 },
        ]
    );
}

#[test]
fn parses_transform_rotate_in_degrees_and_radians() {
    let stylesheet = parse(".a { transform: rotate(45deg) rotate(2rad); }").unwrap();
    let ops = match &stylesheet.rules[0].declarations[0].value {
        Value::TransformList(ops) => ops.clone(),
        other => panic!("expected TransformList, got {other:?}"),
    };
    let expected = [std::f32::consts::FRAC_PI_4, 2.0];
    let actual: Vec<f32> = ops
        .iter()
        .map(|op| match op {
            TransformOp::Rotate(theta) => *theta,
            other => panic!("expected Rotate, got {other:?}"),
        })
        .collect();
    for (got, want) in actual.iter().zip(expected.iter()) {
        assert!((got - want).abs() < 1e-4, "got {got}, want {want}");
    }
}

#[test]
fn parses_transform_rotate_negative_and_turn_unit() {
    let stylesheet = parse(".a { transform: rotate(-0.25turn); }").unwrap();
    let ops = match &stylesheet.rules[0].declarations[0].value {
        Value::TransformList(ops) => ops.clone(),
        other => panic!("expected TransformList, got {other:?}"),
    };
    match ops.as_slice() {
        [TransformOp::Rotate(theta)] => {
            assert!((theta + std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        }
        other => panic!("expected single Rotate, got {other:?}"),
    }
}

#[test]
fn parses_linear_gradient_with_explicit_stop_positions() {
    let stylesheet =
        parse(".a { background-image: linear-gradient(red 0%, yellow 50%, blue 100%); }").unwrap();
    let gradient = match &stylesheet.rules[0].declarations[0].value {
        Value::Gradient(gradient) => gradient,
        other => panic!("expected Gradient, got {other:?}"),
    };
    let positions: Vec<_> = gradient.stops.iter().map(|s| s.position).collect();
    assert_eq!(
        positions,
        vec![
            Some(super::super::StopPosition::Px(0.0)),
            Some(super::super::StopPosition::Fraction(0.5)),
            Some(super::super::StopPosition::Fraction(1.0))
        ]
    );
}

#[test]
fn grid_column_parses_index_slash_index() {
    let stylesheet = parse(".a { grid-column: 1 / 3; }").unwrap();
    let value = &stylesheet.rules[0].declarations[0].value;
    match value {
        Value::GridPlacement(p) => {
            assert_eq!(p.start, GridLine::Index(1));
            assert_eq!(p.end, GridLine::Index(3));
        }
        other => panic!("expected GridPlacement, got {other:?}"),
    }
}
