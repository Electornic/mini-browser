use super::*;

#[test]
fn input_emits_background_border_and_value_text() {
    // Step 6.1: an unstyled <input value="hi"> renders as background +
    // four border edges + a Text command for the value attribute. UA
    // defaults give it 200×16 content, 1px borders, 4×2 padding, so
    // the value text sits at the content origin (5, 3).
    let commands = display_list(r#"<input type="text" value="hi"/>"#, "");

    let solid_rects: Vec<_> = commands
        .iter()
        .filter(|cmd| matches!(cmd, DisplayCommand::SolidRect(_, _)))
        .collect();
    // Expect: 1 white background + 4 border edges (top/bottom/left/right).
    assert_eq!(solid_rects.len(), 5);

    // The value attribute drives a Text command. We don't pin the exact
    // coordinates because the underlying intrinsic-height math may
    // legitimately drift; what matters is that the *value string* is
    // what gets painted (not, e.g., the placeholder, not nothing).
    let value_text = text_commands(&commands)
        .into_iter()
        .find(|text| text.text == "hi")
        .expect("input must paint its value attribute as a Text command");
    assert_eq!(value_text.font_size, 16.0);
}

#[test]
fn input_with_empty_value_skips_text_command() {
    // No value attribute → no Text command emitted (no placeholder
    // rendering yet). The bg + border still paint so the field is
    // visible as a clickable target.
    let commands = display_list(r#"<input type="text"/>"#, "");

    assert!(
        commands
            .iter()
            .all(|cmd| !matches!(cmd, DisplayCommand::Text(_))),
        "empty <input> should not emit any Text commands"
    );
    let solid_count = commands
        .iter()
        .filter(|cmd| matches!(cmd, DisplayCommand::SolidRect(_, _)))
        .count();
    assert_eq!(solid_count, 5, "bg + 4 borders still paint");
}

#[test]
fn textarea_emits_one_text_command_per_newline_delimited_line() {
    // <textarea value="a\nb\nc"> should emit three Text commands —
    // one per line — stacked top-to-bottom from the content origin.
    // The y deltas equal the cascaded font-size (16px UA default),
    // and each command's text is the line in source order.
    let commands = display_list("<textarea value=\"a\nb\nc\"></textarea>", "");

    let texts: Vec<_> = text_commands(&commands).into_iter().collect();
    assert_eq!(
        texts.len(),
        3,
        "three lines should produce three Text commands"
    );
    assert_eq!(texts[0].text, "a");
    assert_eq!(texts[1].text, "b");
    assert_eq!(texts[2].text, "c");
    // Lines stack vertically by font-size; x stays pinned to the
    // content origin since soft wrapping is not implemented.
    assert_eq!(texts[1].y - texts[0].y, 16.0);
    assert_eq!(texts[2].y - texts[1].y, 16.0);
    assert_eq!(texts[0].x, texts[1].x);
    assert_eq!(texts[0].x, texts[2].x);
}

#[test]
fn textarea_skips_empty_lines_in_paint_but_keeps_following_lines_offset() {
    // A blank middle line (`a\n\nb`) emits no Text command for the
    // empty entry — there's nothing to paint — but the following
    // line still sits two rows below the first because the caret
    // path counts blank rows separately.
    let commands = display_list("<textarea value=\"a\n\nb\"></textarea>", "");

    let texts: Vec<_> = text_commands(&commands).into_iter().collect();
    assert_eq!(texts.len(), 2);
    assert_eq!(texts[0].text, "a");
    assert_eq!(texts[1].text, "b");
    // Two-row gap between the two visible lines (the empty middle
    // line still consumes a row even though it didn't paint).
    assert_eq!(texts[1].y - texts[0].y, 32.0);
}

#[test]
fn scaling_a_display_list_scales_geometry_and_font_size() {
    let commands = vec![
        DisplayCommand::SolidRect(
            Color::BLACK,
            crate::layout::Rect {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            },
        ),
        DisplayCommand::Text(TextCommand {
            text: "hi".into(),
            x: 5.0,
            y: 6.0,
            color: Color::BLACK,
            font_size: 10.0,
            wrap_width: Some(100.0),
            font_family: None,
            font_weight: 400,
            line_height: None,
        }),
    ];
    let scaled = super::super::scale_display_list(&commands, 2.0);
    assert_eq!(
        scaled[0],
        DisplayCommand::SolidRect(
            Color::BLACK,
            crate::layout::Rect {
                x: 2.0,
                y: 4.0,
                width: 6.0,
                height: 8.0
            },
        )
    );
    let DisplayCommand::Text(t) = &scaled[1] else {
        panic!()
    };
    assert_eq!(
        (t.x, t.y, t.font_size, t.wrap_width),
        (10.0, 12.0, 20.0, Some(200.0))
    );
    assert_eq!(super::super::scale_display_list(&commands, 1.0), commands);
}

#[test]
fn password_field_paints_bullets_not_the_value() {
    let commands = display_list(r#"<input type="password" value="hunter22">"#, "");
    assert_eq!(texts(&commands), vec!["••••••••".to_string()]);
}

#[test]
fn checkbox_value_is_not_painted_as_text_and_check_mark_follows_checked() {
    let unchecked = display_list(r#"<input type="checkbox" value="on">"#, "");
    let checked = display_list(r#"<input type="checkbox" value="on" checked>"#, "");
    assert!(texts(&unchecked).is_empty());
    assert!(texts(&checked).is_empty());
    let rects = |cmds: &[DisplayCommand]| {
        cmds.iter()
            .filter(|c| matches!(c, DisplayCommand::SolidRect(_, _)))
            .count()
    };
    // Checked adds exactly one filled square on top of the box.
    assert_eq!(rects(&checked), rects(&unchecked) + 1);
}

#[test]
fn paints_rect_before_descendant_text() {
    let commands = display_list(
        r#"<div id="card"><p>Hello</p></div>"#,
        r#"
                #card {
                    background-color: #111111;
                }

                p {
                    font-size: 20px;
                }
            "#,
    );

    assert!(matches!(commands[0], DisplayCommand::SolidRect(_, _)));
    assert!(matches!(commands[1], DisplayCommand::Text(_)));
}

#[test]
fn absurd_font_size_text_is_skipped_by_the_rasterizer() {
    // `font-size` saturates at 3.3e7 px in the cascade, and a scale-only
    // transform is baked into the font size. With fonts installed swash
    // then rendered a 3e7 px glyph bitmap (minutes, gigabytes); the
    // no-font bitmap fallback overflowed `column * scale` (debug panic).
    // A glyph that size can't be seen on any surface we draw.
    let text_at = |x: f32, y: f32, font_size: f32| {
        DisplayCommand::Text(TextCommand {
            text: "Hi 안녕".into(),
            x,
            y,
            color: Color {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            font_size,
            wrap_width: None,
            font_family: None,
            font_weight: 400,
            line_height: None,
        })
    };
    let text = |font_size: f32| text_at(0.0, 0.0, font_size);
    for font_size in [3.3e7, 2e31, f32::INFINITY, f32::NAN] {
        let pixels = rasterize(&[text(font_size)], 8, 8);
        assert!(
            pixels.iter().all(|p| *p == 0xFFFFFF),
            "font-size {font_size} painted"
        );
    }
    let normal = rasterize(&[text(16.0)], 32, 32);
    assert!(
        normal.iter().any(|p| *p != 0xFFFFFF),
        "ordinary text still paints"
    );
    // A far-away position (a `text-shadow: 1e30px …` offset) is just
    // off-canvas: the bitmap fallback used to overflow `i32` adding to it.
    for (x, y) in [(1e30, 0.0), (0.0, -1e30), (3.3e7, 3.3e7)] {
        let pixels = rasterize(&[text_at(x, y, 64.0)], 8, 8);
        assert!(
            pixels.iter().all(|p| *p == 0xFFFFFF),
            "text at ({x}, {y}) painted"
        );
    }
}

#[test]
fn rasterizes_background_pixels() {
    let pixels = rasterize(
        &[DisplayCommand::SolidRect(
            Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
            crate::layout::Rect {
                x: 1.0,
                y: 1.0,
                width: 2.0,
                height: 2.0,
            },
        )],
        4,
        4,
    );

    assert_eq!(pixels[5], 0xFF0000);
    assert_eq!(pixels[10], 0xFF0000);
    assert_eq!(pixels[0], 0xFFFFFF);
}

#[test]
fn translates_display_commands() {
    let commands = translate(
        vec![
            DisplayCommand::SolidRect(
                Color::BLACK,
                crate::layout::Rect {
                    x: 1.0,
                    y: 2.0,
                    width: 3.0,
                    height: 4.0,
                },
            ),
            DisplayCommand::Text(TextCommand {
                text: "hello".into(),
                x: 5.0,
                y: 6.0,
                color: Color::BLACK,
                font_size: 8.0,
                wrap_width: None,
                font_family: None,
                font_weight: 400,
                line_height: None,
            }),
            DisplayCommand::Image(ImageCommand {
                x: 7.0,
                y: 8.0,
                width: 9.0,
                height: 10.0,
                source_width: 1,
                source_height: 1,
                pixels: std::sync::Arc::new(vec![0x112233]),
                source_x: 0.0,
                source_y: 0.0,
                tile: None,
                tint: None,
                repeat: false,
                opacity: 1.0,
            }),
        ],
        10.0,
        20.0,
    );

    assert_eq!(
        commands[0],
        DisplayCommand::SolidRect(
            Color::BLACK,
            crate::layout::Rect {
                x: 11.0,
                y: 22.0,
                width: 3.0,
                height: 4.0,
            },
        )
    );
    assert_eq!(
        commands[1],
        DisplayCommand::Text(TextCommand {
            text: "hello".into(),
            x: 15.0,
            y: 26.0,
            color: Color::BLACK,
            font_size: 8.0,
            wrap_width: None,
            font_family: None,
            font_weight: 400,
            line_height: None,
        })
    );
    assert_eq!(
        commands[2],
        DisplayCommand::Image(ImageCommand {
            x: 17.0,
            y: 28.0,
            width: 9.0,
            height: 10.0,
            source_width: 1,
            source_height: 1,
            pixels: std::sync::Arc::new(vec![0x112233]),
            source_x: 0.0,
            source_y: 0.0,
            tile: None,
            tint: None,
            repeat: false,
            opacity: 1.0,
        })
    );
}
