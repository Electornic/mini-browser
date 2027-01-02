use super::*;

#[test]
fn rasterizes_image_pixels() {
    let pixels = rasterize(
        &[DisplayCommand::Image(ImageCommand {
            x: 0.0,
            y: 0.0,
            width: 2.0,
            height: 2.0,
            pixels: crate::resource::Pixels::opaque(2, &[0xFF0000, 0x00FF00, 0x0000FF, 0xFFFFFF])
                .unwrap(),
            source_x: 0.0,
            source_y: 0.0,
            tile: None,
            tint: None,
            repeat: false,
            opacity: 1.0,
        })],
        2,
        2,
    );

    assert_eq!(pixels, vec![0xFF0000, 0x00FF00, 0x0000FF, 0xFFFFFF]);
}

#[test]
fn an_image_command_paints_through_its_opacity() {
    let image = |opacity: f32| {
        rasterize(
            &[DisplayCommand::Image(ImageCommand {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
                pixels: crate::resource::Pixels::opaque(1, &[0xFF0000]).unwrap(),
                source_x: 0.0,
                source_y: 0.0,
                tile: None,
                tint: None,
                repeat: false,
                opacity,
            })],
            1,
            1,
        )[0]
    };
    assert_eq!(image(1.0), 0xFF0000);
    assert_eq!(image(0.0), 0xFFFFFF, "nothing over the white page");
    let half = image(0.5);
    assert_eq!(half >> 16, 0xFF);
    assert!((0x7c..=0x83).contains(&((half >> 8) & 0xFF)), "{half:06x}");
}

#[test]
fn paints_borders_when_color_and_width_are_present() {
    let commands = display_list(
        r#"<div class="panel"></div>"#,
        r#"
                .panel {
                    width: 20px;
                    height: 10px;
                    border-left: 2px solid;
                    border-right: 2px solid;
                    border-top: 1px solid;
                    border-bottom: 3px solid;
                    border-color: #112233;
                }
            "#,
    );

    assert_eq!(
        commands,
        vec![
            DisplayCommand::SolidRect(
                Color {
                    r: 17,
                    g: 34,
                    b: 51,
                    a: 255,
                },
                crate::layout::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 24.0,
                    height: 1.0,
                },
            ),
            DisplayCommand::SolidRect(
                Color {
                    r: 17,
                    g: 34,
                    b: 51,
                    a: 255,
                },
                crate::layout::Rect {
                    x: 0.0,
                    y: 11.0,
                    width: 24.0,
                    height: 3.0,
                },
            ),
            DisplayCommand::SolidRect(
                Color {
                    r: 17,
                    g: 34,
                    b: 51,
                    a: 255,
                },
                crate::layout::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 2.0,
                    height: 14.0,
                },
            ),
            DisplayCommand::SolidRect(
                Color {
                    r: 17,
                    g: 34,
                    b: 51,
                    a: 255,
                },
                crate::layout::Rect {
                    x: 22.0,
                    y: 0.0,
                    width: 2.0,
                    height: 14.0,
                },
            ),
        ]
    );
}

#[test]
fn css_border_radius_emits_rounded_rect_background() {
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 100px;
                    height: 40px;
                    background-color: #336699;
                    border-radius: 8px;
                }
            "#,
    );

    // First command is the background; non-zero border-radius selects RoundedRect.
    match &commands[0] {
        DisplayCommand::RoundedRect(_, _, radii) => {
            assert_eq!(radii.tl, 8.0);
            assert_eq!(radii.tr, 8.0);
            assert_eq!(radii.br, 8.0);
            assert_eq!(radii.bl, 8.0);
        }
        other => panic!("expected RoundedRect background, got {other:?}"),
    }
}

#[test]
fn css_border_radius_four_value_shorthand_assigns_each_corner() {
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 100px;
                    height: 40px;
                    background-color: #336699;
                    border-radius: 1px 2px 3px 4px;
                }
            "#,
    );

    // 4-value shorthand maps to tl/tr/br/bl in source order.
    match &commands[0] {
        DisplayCommand::RoundedRect(_, _, radii) => {
            assert_eq!(radii.tl, 1.0);
            assert_eq!(radii.tr, 2.0);
            assert_eq!(radii.br, 3.0);
            assert_eq!(radii.bl, 4.0);
        }
        other => panic!("expected RoundedRect background, got {other:?}"),
    }
}

#[test]
fn rounded_rect_with_zero_radius_matches_solid_rect() {
    let rect = crate::layout::Rect {
        x: 0.0,
        y: 0.0,
        width: 4.0,
        height: 4.0,
    };
    let color = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };

    let solid = rasterize(&[DisplayCommand::SolidRect(color, rect)], 4, 4);
    let rounded = rasterize(
        &[DisplayCommand::RoundedRect(
            color,
            rect,
            CornerRadii::default(),
        )],
        4,
        4,
    );

    assert_eq!(solid, rounded);
}

#[test]
fn rounded_rect_uniform_radius_clips_all_four_corners() {
    let pixels = rasterize(
        &[DisplayCommand::RoundedRect(
            Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
            crate::layout::Rect {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 4.0,
            },
            CornerRadii::uniform(2.0),
        )],
        4,
        4,
    );

    // All four corner pixels lie outside the inscribed circle and stay white.
    assert_eq!(pixels[0], 0xFFFFFF, "(0,0) clipped by tl");
    assert_eq!(pixels[3], 0xFFFFFF, "(3,0) clipped by tr");
    assert_eq!(pixels[12], 0xFFFFFF, "(0,3) clipped by bl");
    assert_eq!(pixels[15], 0xFFFFFF, "(3,3) clipped by br");

    // Pixels just inside each corner stay filled.
    assert_eq!(pixels[5], 0xFF0000, "(1,1) inside tl arc");
    assert_eq!(pixels[10], 0xFF0000, "(2,2) inside br arc");
}

#[test]
fn rounded_rect_per_corner_radii_only_clip_specified_corner() {
    let pixels = rasterize(
        &[DisplayCommand::RoundedRect(
            Color {
                r: 255,
                g: 0,
                b: 0,
                a: 255,
            },
            crate::layout::Rect {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 4.0,
            },
            CornerRadii {
                tl: 2.0,
                tr: 0.0,
                br: 0.0,
                bl: 0.0,
            },
        )],
        4,
        4,
    );

    // Only the top-left corner is rounded; the other three corners stay sharp.
    assert_eq!(pixels[0], 0xFFFFFF, "(0,0) clipped by tl");
    assert_eq!(pixels[3], 0xFF0000, "(3,0) tr is sharp");
    assert_eq!(pixels[12], 0xFF0000, "(0,3) bl is sharp");
    assert_eq!(pixels[15], 0xFF0000, "(3,3) br is sharp");
}

#[test]
fn translate_moves_rounded_rect_position_only() {
    let commands = translate(
        vec![DisplayCommand::RoundedRect(
            Color::BLACK,
            crate::layout::Rect {
                x: 1.0,
                y: 2.0,
                width: 10.0,
                height: 6.0,
            },
            CornerRadii::uniform(3.0),
        )],
        4.0,
        5.0,
    );

    assert_eq!(
        commands[0],
        DisplayCommand::RoundedRect(
            Color::BLACK,
            crate::layout::Rect {
                x: 5.0,
                y: 7.0,
                width: 10.0,
                height: 6.0,
            },
            CornerRadii::uniform(3.0),
        )
    );
}

#[test]
fn positioned_box_paints_after_in_flow_sibling_even_when_earlier_in_dom() {
    // .abs is a position:absolute box that comes BEFORE .flow in DOM order.
    // Without stacking-context handling it would paint first and end up
    // covered by .flow. With the new pass it gets pushed to the positioned
    // layer and paints AFTER .flow.
    let commands = display_list(
        r#"<div id="root"><div class="abs"></div><div class="flow"></div></div>"#,
        r#"
                #root { width: 200px; height: 100px; background-color: #ffffff; }
                .abs {
                    position: absolute;
                    width: 50px;
                    height: 50px;
                    background-color: #ff0000;
                }
                .flow {
                    width: 200px;
                    height: 30px;
                    background-color: #0000ff;
                }
            "#,
    );

    let colors = solid_rect_colors(&commands);
    let red = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };
    let blue = Color {
        r: 0,
        g: 0,
        b: 255,
        a: 255,
    };
    let red_idx = colors.iter().position(|c| *c == red).expect("red painted");
    let blue_idx = colors
        .iter()
        .position(|c| *c == blue)
        .expect("blue painted");

    assert!(
        blue_idx < red_idx,
        "in-flow blue ({blue_idx}) should paint before absolute red ({red_idx})"
    );
}

#[test]
fn z_index_orders_positioned_siblings_ascending() {
    // Two absolutes; the one with z=1 should paint first, z=2 second.
    let commands = display_list(
        r#"<div id="root"><div class="back"></div><div class="front"></div></div>"#,
        r#"
                #root { width: 200px; height: 100px; }
                .back {
                    position: absolute;
                    z-index: 2;
                    width: 50px;
                    height: 50px;
                    background-color: #00ff00;
                }
                .front {
                    position: absolute;
                    z-index: 1;
                    width: 50px;
                    height: 50px;
                    background-color: #ff8800;
                }
            "#,
    );

    let colors = solid_rect_colors(&commands);
    let green = Color {
        r: 0,
        g: 255,
        b: 0,
        a: 255,
    };
    let orange = Color {
        r: 255,
        g: 136,
        b: 0,
        a: 255,
    };
    let green_idx = colors
        .iter()
        .position(|c| *c == green)
        .expect("green painted");
    let orange_idx = colors
        .iter()
        .position(|c| *c == orange)
        .expect("orange painted");

    // z=1 (orange) paints before z=2 (green). DOM order is reversed —
    // proves z-index drives ordering, not source order.
    assert!(
        orange_idx < green_idx,
        "z=1 ({orange_idx}) should paint before z=2 ({green_idx})"
    );
}

#[test]
fn negative_z_index_paints_behind_in_flow_content() {
    // .behind has z=-1, so it sits underneath the in-flow .flow even
    // though the absolute would otherwise paint after.
    let commands = display_list(
        r#"<div id="root"><div class="behind"></div><div class="flow"></div></div>"#,
        r#"
                #root { width: 200px; height: 100px; }
                .behind {
                    position: absolute;
                    z-index: -1;
                    width: 50px;
                    height: 50px;
                    background-color: #ff0000;
                }
                .flow {
                    width: 200px;
                    height: 30px;
                    background-color: #0000ff;
                }
            "#,
    );

    let colors = solid_rect_colors(&commands);
    let red = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };
    let blue = Color {
        r: 0,
        g: 0,
        b: 255,
        a: 255,
    };
    let red_idx = colors.iter().position(|c| *c == red).expect("red painted");
    let blue_idx = colors
        .iter()
        .position(|c| *c == blue)
        .expect("blue painted");

    assert!(
        red_idx < blue_idx,
        "z=-1 red ({red_idx}) should paint before in-flow blue ({blue_idx})"
    );
}

#[test]
fn inline_svg_raster_is_cached_across_frames() {
    // Compat round 7 3e: a repaint of the same document draws from the
    // cache; a new device size renders once more.
    let commands = display_list(
        r#"<html><body style="margin:0"><svg width="16" height="16" viewBox="0 0 2 2"><rect width="1" height="2" fill="red"/></svg></body></html>"#,
        "",
    );
    let before = crate::render::raster::svg_renders_so_far();
    let first = rasterize(&commands, 40, 40);
    let after_first = crate::render::raster::svg_renders_so_far();
    assert_eq!(after_first, before + 1);
    assert_eq!(first[8 * 40 + 4], 0xFF_00_00);
    let second = rasterize(&commands, 40, 40);
    assert_eq!(first, second);
    assert_eq!(crate::render::raster::svg_renders_so_far(), after_first);
    let _ = rasterize(&render::scale_display_list(&commands, 2.0), 80, 80);
    assert_eq!(crate::render::raster::svg_renders_so_far(), after_first + 1);
}

/// A frame draws every picture that is on the screen.
#[test]
fn a_big_picture_drawn_small_costs_what_is_drawn() {
    let big = crate::resource::Pixels::opaque(4000, &vec![0x336699; 4000 * 3000]).unwrap();
    let command = DisplayCommand::Image(ImageCommand {
        x: 0.0,
        y: 0.0,
        width: 40.0,
        height: 30.0,
        pixels: big,
        source_x: 0.0,
        source_y: 0.0,
        tile: None,
        tint: None,
        repeat: false,
        opacity: 1.0,
    });
    let start = std::time::Instant::now();
    for _ in 0..50 {
        let pixels = rasterize(std::slice::from_ref(&command), 40, 30);
        assert!(pixels.iter().all(|&pixel| pixel == 0x336699));
    }
    let took = start.elapsed();
    assert!(took.as_secs() < 2, "{took:?}");
}
