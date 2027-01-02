use super::*;

#[test]
fn nested_positioned_descendants_belong_to_their_own_stacking_context() {
    // .outer is absolute. .inner (also absolute) is its child. From the
    // root's perspective .outer is one atomic z-layer — its children
    // should paint within that atom, NOT escape to the root's layer order.
    let commands = display_list(
        r#"<div id="root"><div class="flow"></div><div class="outer"><div class="inner"></div></div></div>"#,
        r#"
                #root { width: 200px; height: 100px; }
                .flow {
                    width: 200px;
                    height: 30px;
                    background-color: #888888;
                }
                .outer {
                    position: absolute;
                    width: 100px;
                    height: 60px;
                    background-color: #ff0000;
                }
                .inner {
                    position: absolute;
                    width: 30px;
                    height: 30px;
                    background-color: #00ff00;
                }
            "#,
    );

    let colors = solid_rect_colors(&commands);
    let gray = Color {
        r: 136,
        g: 136,
        b: 136,
        a: 255,
    };
    let red = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };
    let green = Color {
        r: 0,
        g: 255,
        b: 0,
        a: 255,
    };
    let gray_idx = colors
        .iter()
        .position(|c| *c == gray)
        .expect("gray painted");
    let red_idx = colors.iter().position(|c| *c == red).expect("red painted");
    let green_idx = colors
        .iter()
        .position(|c| *c == green)
        .expect("green painted");

    // Order: in-flow gray, then absolute outer (red), then nested inner (green).
    assert!(gray_idx < red_idx, "in-flow before outer absolute");
    assert!(
        red_idx < green_idx,
        "outer paints before its inner descendant"
    );
}

#[test]
fn text_glyph_is_offset_by_half_leading_inside_line_box() {
    // 40px line-height with a 20px font (a 24px glyph row) leaves
    // (40-24)/2 = 8px of half-leading above the row. The text command y should land at
    // line_box_top + half_leading, which centers the glyph in the line.
    let commands = display_list(
        r#"<p>X</p>"#,
        r#"
                p {
                    font-size: 20px;
                    line-height: 40px;
                    margin-top: 0;
                    margin-bottom: 0;
                }
            "#,
    );

    let text = text_commands(&commands)
        .into_iter()
        .next()
        .expect("paragraph emits a Text command");

    // p has no margin/padding, so its content origin is (0, 0). The line
    // box top is at content_y = 0; glyph row starts 8px below that.
    assert_eq!(text.y, 8.0);
    // font-size in the command stays 20 — line-height does not scale
    // glyph rendering, only the surrounding box.
    assert_eq!(text.font_size, 20.0);
}

fn first_solid_alpha_for(commands: &[DisplayCommand]) -> u8 {
    commands
        .iter()
        .find_map(|cmd| match cmd {
            DisplayCommand::SolidRect(color, _) => Some(color.a),
            _ => None,
        })
        .expect("at least one SolidRect")
}

#[test]
fn opacity_attenuates_emitted_color_alpha() {
    // `opacity: 0.5` should multiply the background color's alpha by 0.5
    // when the SolidRect is emitted — 255 * 0.5 = 127.
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 50px;
                    height: 50px;
                    background-color: #ff0000;
                    opacity: 0.5;
                }
            "#,
    );

    assert_eq!(first_solid_alpha_for(&commands), 127);
}

#[test]
fn nested_opacities_multiply() {
    // Inner `.b`'s alpha = parent 0.5 × own 0.5 = 0.25 → 255 × 0.25 = 63.
    let commands = display_list(
        r#"<div class="a"><div class="b"></div></div>"#,
        r#"
                .a {
                    width: 100px;
                    height: 100px;
                    background-color: #ff0000;
                    opacity: 0.5;
                }
                .b {
                    width: 50px;
                    height: 50px;
                    background-color: #0000ff;
                    opacity: 0.5;
                }
            "#,
    );

    let alphas: Vec<u8> = commands
        .iter()
        .filter_map(|cmd| match cmd {
            DisplayCommand::SolidRect(color, _) => Some(color.a),
            _ => None,
        })
        .collect();
    // Two rects: parent first (.a, alpha = 127), then child (.b, alpha = 63).
    assert_eq!(alphas[0], 127);
    assert_eq!(alphas[1], 63);
}

#[test]
fn opacity_inherits_through_non_positioned_ancestor_into_positioned_descendant() {
    // The hard case: positioned descendants jump out of the normal paint
    // walk into a z-layer, so the alpha they inherit must come from the
    // collected ancestor chain — not from the stacking context root.
    // Final alpha for `.c` = 0.5 × 0.5 × 0.5 = 0.125 → 255 × 0.125 = 31.
    let commands = display_list(
        r#"<div class="a"><div class="b"><div class="c"></div></div></div>"#,
        r#"
                .a { width: 200px; height: 200px; opacity: 0.5; }
                .b { width: 100px; height: 100px; opacity: 0.5; }
                .c {
                    position: absolute;
                    width: 50px;
                    height: 50px;
                    background-color: #ff0000;
                    opacity: 0.5;
                }
            "#,
    );

    // Find the red rect — that's `.c`'s background.
    let red_alpha = commands
        .iter()
        .find_map(|cmd| match cmd {
            DisplayCommand::SolidRect(color, _) if color.r == 255 && color.g == 0 => Some(color.a),
            _ => None,
        })
        .expect("red rect for .c");
    assert_eq!(red_alpha, 31);
}

#[test]
fn linear_gradient_vertical_red_to_blue_interpolates_top_to_bottom() {
    // 1×4 strip with `linear-gradient(red, blue)` — top row should be
    // mostly red, bottom row mostly blue. Exact midpoints depend on
    // pixel-center sampling, so we just check the dominant channel.
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 1px;
                    height: 4px;
                    background-image: linear-gradient(red, blue);
                }
            "#,
    );
    let pixels = render::rasterize(&commands, 1, 4);

    let top_r = (pixels[0] >> 16) & 0xFF;
    let top_b = pixels[0] & 0xFF;
    let bottom_r = (pixels[3] >> 16) & 0xFF;
    let bottom_b = pixels[3] & 0xFF;

    assert!(top_r > 200, "top should be mostly red, got r={top_r}");
    assert!(top_b < 50, "top should have little blue, got b={top_b}");
    assert!(
        bottom_r < 50,
        "bottom should have little red, got r={bottom_r}"
    );
    assert!(
        bottom_b > 200,
        "bottom should be mostly blue, got b={bottom_b}"
    );
}

#[test]
fn linear_gradient_to_right_interpolates_left_to_right() {
    // Same gradient, rotated to the horizontal axis — direction wins.
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 4px;
                    height: 1px;
                    background-image: linear-gradient(to right, red, blue);
                }
            "#,
    );
    let pixels = render::rasterize(&commands, 4, 1);

    let left_r = (pixels[0] >> 16) & 0xFF;
    let left_b = pixels[0] & 0xFF;
    let right_r = (pixels[3] >> 16) & 0xFF;
    let right_b = pixels[3] & 0xFF;

    assert!(left_r > 200, "left should be mostly red, got r={left_r}");
    assert!(
        right_b > 200,
        "right should be mostly blue, got b={right_b}"
    );
    assert!(left_b < 50);
    assert!(right_r < 50);
}

#[test]
fn gradient_angles_and_corners_set_the_gradient_line() {
    // 5c-3: 90deg = to right, 180deg = to bottom; a corner direction
    // runs perpendicular to the other diagonal; the line is long
    // enough for the corners to sit at 0% and 100%.
    use super::super::GradientGeometry;
    use crate::css::{GradientDirection, GradientKind};
    let rect = crate::layout::Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 100.0,
    };
    let line = |d| match GradientGeometry::of(&GradientKind::Linear(d), rect) {
        GradientGeometry::Linear { start, end } => (start, end),
        other => panic!("{other:?}"),
    };
    let close = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3;
    let (s, e) = line(GradientDirection::Angle(90.0));
    assert!(
        close(s, (0.0, 50.0)) && close(e, (200.0, 50.0)),
        "{s:?} {e:?}"
    );
    let (s, e) = line(GradientDirection::Angle(180.0));
    assert!(
        close(s, (100.0, 0.0)) && close(e, (100.0, 100.0)),
        "{s:?} {e:?}"
    );
    // `to bottom right` of a 200×100 box: direction (100, 200)/|…|,
    // half length (200·dx + 100·dy)/2 = 200/√5·… — the far corner is
    // at 100%: its projection equals the end's.
    let (s, e) = line(GradientDirection::Corner {
        right: true,
        bottom: true,
    });
    let dir = ((e.0 - s.0), (e.1 - s.1));
    let project = |p: (f32, f32)| (p.0 - s.0) * dir.0 + (p.1 - s.1) * dir.1;
    assert!((project((200.0, 100.0)) - project(e)).abs() < 1e-2);
    assert!(project((0.0, 0.0)).abs() < 1e-2);
    // The other two corners sit on the 50% line.
    assert!((project((200.0, 0.0)) - project((0.0, 100.0))).abs() < 1e-2);
}

#[test]
fn background_color_only_in_the_final_layer() {
    // 5c-3: `background: <gradient>, <color>` paints the gradient (the
    // top layer) over the final layer's colour; a colour in a non-final
    // layer makes the declaration invalid (the earlier one stays).
    let commands = display_list(
        r#"<div><div id="a"></div><div id="b"></div></div>"#,
        r#"
                #a, #b { width: 4px; height: 1px; background: lime; }
                #a { background: linear-gradient(90deg, red, red), blue; }
                #b { background: red, linear-gradient(blue, blue); }
            "#,
    );
    let colors: Vec<Color> = commands
        .iter()
        .filter_map(|c| match c {
            DisplayCommand::SolidRect(color, _) => Some(*color),
            _ => None,
        })
        .collect();
    let blue = Color {
        r: 0,
        g: 0,
        b: 255,
        a: 255,
    };
    let lime = Color {
        r: 0,
        g: 255,
        b: 0,
        a: 255,
    };
    assert!(colors.contains(&blue), "{colors:?}");
    assert!(
        colors.contains(&lime),
        "#b keeps its earlier background: {colors:?}"
    );
    let gradients = commands
        .iter()
        .filter(|c| matches!(c, DisplayCommand::Gradient(_)))
        .count();
    assert_eq!(gradients, 1, "only #a has a gradient");
}

#[test]
fn length_stops_divide_by_the_gradient_line() {
    // `red 0, red 2px, blue 2px` on a 4px row: the first half red, the
    // second blue (a px stop is a fraction of the line).
    let commands = display_list(
        r#"<div id="card"></div>"#,
        "#card { width: 4px; height: 1px; background-image: linear-gradient(90deg, red 0, red 2px, blue 2px); }",
    );
    let pixels = render::rasterize(&commands, 4, 1);
    let red = |p: u32| (p >> 16) & 0xFF;
    let blue = |p: u32| p & 0xFF;
    assert!(red(pixels[0]) > 200 && blue(pixels[3]) > 200, "{pixels:x?}");
}

#[test]
fn linear_gradient_explicit_stop_positions_pin_color_at_those_points() {
    // With `red 0%, blue 25%, blue 100%`, every pixel from x=1 onward in
    // a 4px wide row should already be pure blue (the second stop pins it).
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 4px;
                    height: 1px;
                    background-image: linear-gradient(to right, red 0%, blue 25%, blue 100%);
                }
            "#,
    );
    let pixels = render::rasterize(&commands, 4, 1);

    // Pixel index 1 sits at progress = 1.5/4 = 0.375 ≥ 0.25 → fully blue.
    assert_eq!(pixels[1], 0x000000FF);
    assert_eq!(pixels[2], 0x000000FF);
    assert_eq!(pixels[3], 0x000000FF);
}

#[test]
fn a_row_of_a_table_has_its_background_in_its_cells() {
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
        ..red
    };
    let cells = "<td></td><td></td>";
    let html = format!(
        "<table><thead><tr>{cells}</tr></thead><tbody><tr>{cells}</tr><tr class=x>{cells}</tr>\
         </tbody></table>"
    );
    let painted = |css: &str| -> Vec<(Color, [f32; 4])> {
        let css = format!("td {{ width: 20px; height: 10px }} {css}");
        let commands = display_list(&html, &css);
        let solid = commands.iter().filter_map(|command| match command {
            DisplayCommand::SolidRect(color, r) => Some((*color, [r.x, r.y, r.width, r.height])),
            _ => None,
        });
        solid.collect()
    };
    // (Between the cells is the table's.)
    for css in [
        "tbody tr:nth-child(even) { background: red }",
        ".x { background: red }",
        ".x { background-color: red; position: relative; overflow: hidden }",
    ] {
        assert_eq!(
            painted(css),
            [
                (red, [2.0, 26.0, 20.0, 10.0]),
                (red, [24.0, 26.0, 20.0, 10.0])
            ],
            "{css}"
        );
    }
    let close = "table { border-spacing: 0 }";
    assert_eq!(
        painted(&format!("{close} .x {{ background: red }}")),
        [(red, [0.0, 20.0, 40.0, 10.0])]
    );
    // A group, its rows and then the cells, each over the one before.
    assert_eq!(
        painted(&format!(
            "{close} thead {{ background: red }} .x {{ background: red }}
             .x td {{ background: blue }}"
        )),
        [
            (red, [0.0, 0.0, 40.0, 10.0]),
            (red, [0.0, 20.0, 40.0, 10.0]),
            (blue, [0.0, 20.0, 20.0, 10.0]),
            (blue, [20.0, 20.0, 20.0, 10.0]),
        ]
    );
}

#[test]
fn a_row_outside_a_table_is_a_block_with_its_background() {
    let css = "div { display: table-row; background: red }";
    for html in ["<div>text</div>", "<div><p>text</p></div>"] {
        assert_eq!(
            solid_rect_colors(&display_list(html, css)).len(),
            1,
            "{html}"
        );
    }
    // Whatever is in it, as large as it says to be.
    let css = "div { display: table-row; width: 100px; height: 90px; background: red }
        p { display: table-cell; width: 20px; height: 10px }";
    for html in ["<div><p></p></div>", "<div><p>a</p><p>b</p></div>"] {
        let commands = display_list(html, css);
        let sizes = commands.iter().filter_map(|command| match command {
            DisplayCommand::SolidRect(_, r) => Some((r.width, r.height)),
            _ => None,
        });
        assert_eq!(sizes.collect::<Vec<_>>(), [(100.0, 90.0)], "{html}");
    }
}

#[test]
fn a_table_is_as_wide_as_before_its_rows_are_moved() {
    for moved in ["tbody", "tr", "tbody, tr"] {
        let css = format!(
            "table {{ width: 100px; border-spacing: 0; background: blue }}
             td {{ width: 100px; height: 20px; background: red }}
             {moved} {{ position: relative; left: 30px }}"
        );
        let commands = display_list("<table><tbody><tr><td></td></tr></tbody></table>", &css);
        let rects = commands.iter().filter_map(|command| match command {
            DisplayCommand::SolidRect(_, r) => Some((r.x, r.width)),
            _ => None,
        });
        let x = if moved == "tbody, tr" { 60.0 } else { 30.0 };
        assert_eq!(
            rects.collect::<Vec<_>>(),
            [(0.0, 100.0), (x, 100.0)],
            "{moved}"
        );
    }
}

#[test]
fn a_row_that_is_moved_or_see_through_takes_its_cells_along() {
    let html = "<table><tr class=x><td>a</td></tr></table>";
    let text = |css: &str| {
        let css = format!("td {{ width: 20px; height: 10px }} .x {{ {css} }}");
        let commands = display_list(html, &css);
        let text = text_commands(&commands)[0].clone();
        (text.x, text.y, text.color.a)
    };
    let (x, y, a) = text("");
    assert_eq!(
        text("position: relative; left: 5px; top: 3px"),
        (x + 5.0, y + 3.0, a)
    );
    // (A percentage is of the table.)
    assert_eq!(
        text("position: relative; top: 50% } table { height: 100px"),
        (x, y + 50.0, a)
    );
    // (As wide as it got: its columns need more than it says.)
    let wider = "} table { width: 100px; border-spacing: 0 } td { min-width: 200px; padding: 0 ";
    let (x, y, _) = text(wider);
    assert_eq!(
        text(&format!("position: relative; left: 50% {wider}")),
        (x + 100.0, y, a)
    );
    assert!(text("opacity: 0.5").2 < a);
}
