use super::*;

#[test]
fn text_shadow_emits_offset_text_command_before_main_text() {
    // `text-shadow: 2px 3px red` should produce two Text commands: the
    // shadow at (offset_x, offset_y) under the main glyph in red, and
    // the regular text on top with the inherited color.
    let commands = display_list(
        r#"<p>Hi</p>"#,
        r#"
                p {
                    font-size: 16px;
                    color: black;
                    text-shadow: 2px 3px red;
                    margin-top: 0;
                    margin-bottom: 0;
                }
            "#,
    );

    let texts: Vec<&TextCommand> = text_commands(&commands).into_iter().collect();
    assert_eq!(texts.len(), 2, "shadow + main = 2 text commands");

    let shadow = texts[0];
    let main = texts[1];

    // Shadow color = red.
    assert_eq!(shadow.color.r, 255);
    assert_eq!(shadow.color.g, 0);
    assert_eq!(shadow.color.b, 0);
    // Main color = black (inherited).
    assert_eq!(main.color.r, 0);
    assert_eq!(main.color.g, 0);
    assert_eq!(main.color.b, 0);

    // Shadow sits at +2,+3 relative to the main text.
    assert!((shadow.x - main.x - 2.0).abs() < f32::EPSILON);
    assert!((shadow.y - main.y - 3.0).abs() < f32::EPSILON);
    // Same glyph string and size.
    assert_eq!(shadow.text, main.text);
    assert_eq!(shadow.font_size, main.font_size);
}

#[test]
fn text_without_text_shadow_emits_only_one_text_command() {
    // Sanity check: the shadow command shouldn't sneak in when no
    // text-shadow is declared on the element or any ancestor.
    let commands = display_list(
        r#"<p>Hi</p>"#,
        r#"
                p { font-size: 16px; }
            "#,
    );
    let text_count = commands
        .iter()
        .filter(|cmd| matches!(cmd, DisplayCommand::Text(_)))
        .count();
    assert_eq!(text_count, 1);
}

#[test]
fn box_shadow_offset_paints_solid_outside_box_with_no_blur() {
    // 2×2 box at (0, 0) with `box-shadow: 2px 2px 0 0 red`. Shadow lands
    // at (2, 2)–(4, 4) with no blur, so pixels there should be solid red
    // and pixels inside the box itself stay covered by its own bg.
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 2px;
                    height: 2px;
                    background-color: white;
                    box-shadow: 2px 2px 0 0 red;
                }
            "#,
    );
    let pixels = render::rasterize(&commands, 4, 4);

    // (3, 3): inside the shadow, fully red.
    assert_eq!(pixels[3 * 4 + 3], 0x00FF0000);
    // (0, 0): inside the box's own white background — shadow not visible there.
    assert_eq!(pixels[0], 0x00FFFFFF);
}

#[test]
fn box_shadow_blur_softens_alpha_outside_rect() {
    // `box-shadow: 0 0 4px black` with no offset. Inside the rect the
    // box's own white bg paints over the shadow, so the test focuses on
    // pixels OUTSIDE: ones close to the edge get a soft darken from the
    // linear-ramp blur, ones beyond the blur radius are untouched.
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 4px;
                    height: 4px;
                    background-color: white;
                    box-shadow: 0 0 4px black;
                }
            "#,
    );
    // 12×12 buffer leaves at least a 4px margin on every side of the box.
    let pixels = render::rasterize(&commands, 12, 12);

    // (5, 2): 1.5px past the right edge → coverage 1 - 1.5/4 = 0.625,
    // pixel reads roughly mid-gray.
    let near = pixels[2 * 12 + 5];
    let near_r = (near >> 16) & 0xFF;
    assert!(
        near_r < 200,
        "near-edge pixel should be visibly darkened, got r={near_r}"
    );

    // (8, 2): 4.5px past the right edge — beyond the blur radius, so
    // coverage clamps to 0 and the pixel stays full white.
    let far = pixels[2 * 12 + 8];
    assert_eq!(
        far, 0x00FFFFFF,
        "pixel beyond the blur radius should be untouched"
    );
}

#[test]
fn radial_gradient_centers_inner_color_with_outer_at_corners() {
    // 5×5 box with `radial-gradient(red, blue)` (ellipse, farthest-corner).
    // Center pixel should be the inner stop (red); corner pixels should
    // sample close to the outer stop (blue) since their normalised
    // distance from the centre approaches 1.
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 5px;
                    height: 5px;
                    background-image: radial-gradient(red, blue);
                }
            "#,
    );
    let pixels = render::rasterize(&commands, 5, 5);

    let center = pixels[2 * 5 + 2];
    let center_r = (center >> 16) & 0xFF;
    let center_b = center & 0xFF;
    assert!(
        center_r > 200,
        "center should be near red, got r={center_r}"
    );
    assert!(
        center_b < 50,
        "center should have little blue, got b={center_b}"
    );

    // Top-left corner: distance ≈ sqrt(2)/2·diag → progress ≈ 1 → blue.
    let corner = pixels[0];
    let corner_r = (corner >> 16) & 0xFF;
    let corner_b = corner & 0xFF;
    assert!(
        corner_b > 200,
        "corner should be near blue, got b={corner_b}"
    );
    assert!(
        corner_r < 50,
        "corner should have little red, got r={corner_r}"
    );
}

#[test]
fn fill_rect_alpha_blends_with_existing_pixel() {
    // White buffer + 50% red → red channel stays 255, green/blue mix to ~127.
    let red_half = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 128,
    };
    let pixels = render::rasterize(
        &[DisplayCommand::SolidRect(
            red_half,
            crate::layout::Rect {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
        )],
        1,
        1,
    );

    // Expected: r ≈ 255, g and b ≈ 127. Single u32 = 0xFF7F7F.
    assert_eq!(pixels[0], 0x00FF7F7F);
}

#[test]
fn transform_translate_shifts_emitted_solid_rect() {
    // `transform: translate(5px, 10px)` should leave the box's logical
    // size alone but move the painted rect by (5, 10).
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 20px;
                    height: 8px;
                    background-color: red;
                    transform: translate(5px, 10px);
                }
            "#,
    );

    let rect = match commands.as_slice() {
        [DisplayCommand::SolidRect(_, rect)] => *rect,
        other => panic!("expected one SolidRect, got {other:?}"),
    };
    // Logical box was at (0, 0) with width 20, height 8. The translate
    // shifts the origin only — width and height stay invariant for now.
    assert_eq!(rect.x, 5.0);
    assert_eq!(rect.y, 10.0);
    assert_eq!(rect.width, 20.0);
    assert_eq!(rect.height, 8.0);
}

#[test]
fn transform_percent_translate_uses_the_border_box() {
    // `translate(-50%, -50%)` (the centering idiom) moves by half the
    // box's own border box, not by 50px (F2).
    let commands = display_list(
        r#"<div id="card"></div>"#,
        "#card { width: 40px; height: 20px; padding: 0 10px; background-color: red;
                     transform: translate(-50%, -50%); }",
    );
    let rect = match commands.as_slice() {
        [DisplayCommand::SolidRect(_, rect)] => *rect,
        other => panic!("expected one SolidRect, got {other:?}"),
    };
    assert_eq!((rect.x, rect.y), (-30.0, -10.0));
    let commands = display_list(
        r#"<div id="card"></div>"#,
        "#card { width: 20px; height: 8px; background-color: red;
                     transform: matrix(1, 0, 0, 1, 5, 6); }",
    );
    let rect = match commands.as_slice() {
        [DisplayCommand::SolidRect(_, rect)] => *rect,
        other => panic!("expected one SolidRect, got {other:?}"),
    };
    assert_eq!((rect.x, rect.y), (5.0, 6.0));
}

#[test]
fn transform_translate_inherits_to_descendant() {
    // The parent's translate should compose into the child's emitted
    // commands as well (paint-pass thread of `inherited_transform`).
    let commands = display_list(
        r#"<div id="outer"><div id="inner"></div></div>"#,
        r#"
                #outer { transform: translate(50px, 0); }
                #inner {
                    width: 10px;
                    height: 4px;
                    background-color: blue;
                }
            "#,
    );

    let inner_rect = commands
        .iter()
        .find_map(|cmd| match cmd {
            DisplayCommand::SolidRect(_, rect) if rect.width == 10.0 => Some(*rect),
            _ => None,
        })
        .expect("inner rect must be emitted");
    assert_eq!(inner_rect.x, 50.0);
    assert_eq!(inner_rect.y, 0.0);
}

#[test]
fn transform_scale_grows_box_around_its_center() {
    // `scale(2)` doubles the rect dimensions and (because the default
    // origin is the box centre) the new origin is shifted by half the
    // growth along each axis. A 20x10 rect at (0, 0) → 40x20 at (-10, -5).
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 20px;
                    height: 10px;
                    background-color: red;
                    transform: scale(2);
                }
            "#,
    );

    let rect = match commands.as_slice() {
        [DisplayCommand::SolidRect(_, rect)] => *rect,
        other => panic!("expected one SolidRect, got {other:?}"),
    };
    assert!((rect.width - 40.0).abs() < 1e-4);
    assert!((rect.height - 20.0).abs() < 1e-4);
    assert!((rect.x - -10.0).abs() < 1e-4);
    assert!((rect.y - -5.0).abs() < 1e-4);
}

#[test]
fn transform_scale_combines_with_translate_in_source_order() {
    // `transform: translate(100px, 0) scale(2)` reads left-to-right as
    // "scale around the box centre, then translate". Composition follows
    // source order, so the post-scale rect is shifted by (100, 0).
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 10px;
                    height: 4px;
                    background-color: blue;
                    transform: translate(100px, 0) scale(2);
                }
            "#,
    );

    let rect = match commands.as_slice() {
        [DisplayCommand::SolidRect(_, rect)] => *rect,
        other => panic!("expected one SolidRect, got {other:?}"),
    };
    // Original 10x4 at (0,0). scale(2) around center → 20x8 at (-5,-2).
    // translate(100,0) → 20x8 at (95,-2).
    assert!((rect.width - 20.0).abs() < 1e-4);
    assert!((rect.height - 8.0).abs() < 1e-4);
    assert!((rect.x - 95.0).abs() < 1e-4);
    assert!((rect.y - -2.0).abs() < 1e-4);
}

#[test]
fn affine_inverse_undoes_scale_and_compose() {
    // Round-trip a non-trivial translate+scale: after applying T then T^-1
    // the point should be unchanged. This is the operation behind hit-test
    // for scaled boxes.
    let t =
        super::super::Affine::translate(50.0, 10.0).compose(super::super::Affine::scale(2.0, 4.0));
    let (x, y) = t.compose(t.inverse().unwrap()).apply_point(7.0, 3.0);
    assert!((x - 7.0).abs() < 1e-4);
    assert!((y - 3.0).abs() < 1e-4);
}

#[test]
fn transform_rotate_wraps_emitted_commands_in_transform_group() {
    // Rotation breaks axis-aligned baking, so apply_transform must
    // route the box's primitives through a TransformGroup with the
    // cumulative matrix attached. The inner SolidRect should still be
    // in the box's logical coordinates.
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 20px;
                    height: 10px;
                    background-color: red;
                    transform: rotate(45deg);
                }
            "#,
    );

    match commands.as_slice() {
        [DisplayCommand::TransformGroup(transform, inner)] => {
            assert!(
                !transform.is_axis_aligned(),
                "rotate must produce a non-axis-aligned matrix"
            );
            match inner.as_slice() {
                [DisplayCommand::SolidRect(_, rect)] => {
                    // Logical rect — pre-transform — at the box's
                    // own (0, 0) with the declared 20x10 size.
                    assert_eq!(rect.x, 0.0);
                    assert_eq!(rect.y, 0.0);
                    assert_eq!(rect.width, 20.0);
                    assert_eq!(rect.height, 10.0);
                }
                other => panic!("expected one SolidRect inside group, got {other:?}"),
            }
        }
        other => panic!("expected one TransformGroup, got {other:?}"),
    }
}

#[test]
fn transform_rotate_paints_pixel_at_post_rotation_position() {
    // 90deg rotates the box's right edge to the bottom. Centre of the
    // 10x4 logical box maps to roughly the same screen point (since
    // we rotate around the centre by default), so the centre pixel
    // should still be filled — but a corner pixel that was inside
    // the unrotated box must now miss.
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 10px;
                    height: 4px;
                    background-color: red;
                    transform: rotate(90deg);
                }
            "#,
    );
    // Larger canvas so the rotated quad (which now extends to ~10px
    // tall and ~4px wide centred on (5, 2)) lands cleanly in-frame.
    let pixels = render::rasterize(&commands, 16, 16);
    // Logical centre is (5, 2); rotation around that point keeps the
    // centre pixel painted. We pick (5, 2) on the screen and assert
    // it's red.
    let centre = pixels[2 * 16 + 5];
    assert_eq!(centre & 0x00FFFFFF, 0x00FF0000);

    // Pre-rotation, screen pixel (8, 2) sat inside the 10x4 box
    // (close to its right edge). After rotating 90° around (5, 2)
    // that screen position now maps to logical (5, -1) — outside
    // the box — so it should NOT be painted red.
    let outside = pixels[2 * 16 + 8];
    assert_ne!(outside & 0x00FFFFFF, 0x00FF0000);
}

// ---- F3: rounded borders ----

/// Pixel (x, y) of a `w`-wide raster, RGB only.
fn rgb_at(pixels: &[u32], w: usize, x: usize, y: usize) -> u32 {
    pixels[y * w + x] & 0x00FF_FFFF
}

#[test]
fn rounded_border_is_one_ring_not_square_strips() {
    let commands = display_list(
        r#"<div id="card"></div>"#,
        "#card { width: 30px; height: 30px; border: 4px solid red; border-radius: 12px; }",
    );
    assert!(
        commands
            .iter()
            .all(|c| !matches!(c, DisplayCommand::SolidRect(..))),
        "square strips: {commands:?}"
    );
    assert_eq!(
        commands
            .iter()
            .filter(|c| matches!(c, DisplayCommand::RoundedBorder(_)))
            .count(),
        1
    );
    // No radius: the four strips as before.
    let commands = display_list(
        r#"<div id="card"></div>"#,
        "#card { width: 30px; height: 30px; border: 4px solid red; }",
    );
    assert_eq!(commands.len(), 4, "{commands:?}");
}

#[test]
fn rounded_border_paints_a_ring_with_round_corners() {
    // 38×38 border box (30 + 2×4), radius 12, on a white page.
    let commands = display_list(
        r#"<div id="card"></div>"#,
        "#card { width: 30px; height: 30px; border: 4px solid red; border-radius: 12px; }",
    );
    let mut all = vec![DisplayCommand::SolidRect(
        Color {
            r: 255,
            g: 255,
            b: 255,
            a: 255,
        },
        layout::Rect {
            x: 0.0,
            y: 0.0,
            width: 40.0,
            height: 40.0,
        },
    )];
    all.extend(commands);
    let pixels = render::rasterize(&all, 40, 40);
    let red = 0x00FF_0000;
    let white = 0x00FF_FFFF;
    assert_eq!(rgb_at(&pixels, 40, 0, 0), white, "outer corner cut off");
    assert_eq!(rgb_at(&pixels, 40, 19, 1), red, "top edge");
    assert_eq!(rgb_at(&pixels, 40, 1, 19), red, "left edge");
    assert_eq!(rgb_at(&pixels, 40, 36, 19), red, "right edge");
    assert_eq!(rgb_at(&pixels, 40, 19, 36), red, "bottom edge");
    assert_eq!(
        rgb_at(&pixels, 40, 19, 19),
        white,
        "the hole stays unpainted"
    );
    // Just inside the outer arc, past the straight edge: the ring
    // follows the curve (diagonal point at ~2px in from the corner).
    assert_eq!(rgb_at(&pixels, 40, 4, 4), red, "ring along the corner arc");
    // Inside the inner arc (radius 8 around (12, 12)): hole.
    assert_eq!(
        rgb_at(&pixels, 40, 9, 9),
        white,
        "inner corner is rounded too"
    );
}

#[test]
fn rounded_border_keeps_per_side_colours() {
    let commands = display_list(
        r#"<div id="card"></div>"#,
        "#card { width: 30px; height: 30px; border: 4px solid blue; border-top-color: red;
                     border-radius: 10px; }",
    );
    let pixels = render::rasterize(&commands, 40, 40);
    assert_eq!(rgb_at(&pixels, 40, 19, 1), 0x00FF_0000, "top is red");
    assert_eq!(rgb_at(&pixels, 40, 1, 19), 0x0000_00FF, "left is blue");
    assert_eq!(rgb_at(&pixels, 40, 19, 36), 0x0000_00FF, "bottom is blue");
}

#[test]
fn rounded_border_wider_than_its_radius_has_square_inner_corners() {
    // Inner radius = max(0, 4 - 10): the hole is a plain rectangle.
    let commands = display_list(
        r#"<div id="card"></div>"#,
        "#card { width: 20px; height: 20px; border: 10px solid red; border-radius: 4px; }",
    );
    let pixels = render::rasterize(&commands, 40, 40);
    assert_ne!(
        rgb_at(&pixels, 40, 10, 10),
        0x00FF_0000,
        "inner corner pixel is in the hole"
    );
    assert_eq!(rgb_at(&pixels, 40, 9, 9), 0x00FF_0000);
}

#[test]
fn affine_rotate_round_trips_a_point_through_inverse() {
    let theta = std::f32::consts::FRAC_PI_3; // 60°
    let t = super::super::Affine::rotate(theta);
    let (x, y) = t.compose(t.inverse().unwrap()).apply_point(11.0, -4.0);
    assert!((x - 11.0).abs() < 1e-4);
    assert!((y + 4.0).abs() < 1e-4);
}

#[test]
fn affine_inverse_undoes_translate() {
    // Round-trip: applying a translate then its inverse to a point must
    // return the original point. This is the operation hit-test relies on.
    let t = super::super::Affine::translate(7.0, -3.5);
    let (x, y) = t.compose(t.inverse().unwrap()).apply_point(11.0, 22.0);
    assert!((x - 11.0).abs() < 1e-5);
    assert!((y - 22.0).abs() < 1e-5);

    // The inverse of a translate is just the negation of the offsets.
    let inv = t.inverse().unwrap();
    let (x, y) = inv.apply_point(10.0, 10.0);
    assert!((x - 3.0).abs() < 1e-5);
    assert!((y - 13.5).abs() < 1e-5);
}

/// Compat round 7 3c, live-qa G3 (enwiki's Article/Talk/Read row): an
/// outer shadow shows only outside the border box. With a transparent
/// background the whole offset rect showed — `0 1px` became a grey slab
/// instead of a 1px underline.
#[test]
fn box_shadow_is_clipped_to_outside_the_border_box() {
    let commands = display_list(
        r#"<div id="bar"></div>"#,
        "#bar { width: 6px; height: 4px; box-shadow: 0 1px 0 0 red; }",
    );
    let pixels = render::rasterize(&commands, 8, 8);
    let paper = pixels[7 * 8 + 7];
    // Inside the box: nothing painted, the box is transparent.
    for y in 0..4 {
        assert_eq!(pixels[y * 8 + 2], paper, "row {y} inside the box");
    }
    // The 1px row under it: the shadow.
    assert_eq!(pixels[4 * 8 + 2], 0x00FF0000);
    assert_eq!(pixels[5 * 8 + 2], paper);
}

/// A rounded box's shadow is clipped along the corner curve, so the
/// shadow still shows just outside the rounded corner.
#[test]
fn box_shadow_hole_follows_rounded_corners() {
    let commands = display_list(
        r#"<div id="pill"></div>"#,
        "#pill { margin: 4px; width: 20px; height: 20px; border-radius: 10px; box-shadow: 0 0 0 4px red; }",
    );
    let pixels = render::rasterize(&commands, 32, 32);
    let paper = pixels[31 * 32 + 31];
    // Centre of the circle: inside the box, not painted.
    assert_eq!(pixels[14 * 32 + 14], paper);
    // (5, 5): inside the border-box rect, outside the corner curve — the
    // spread shadow shows there.
    assert_eq!(pixels[5 * 32 + 5], 0x00FF0000);
}

#[test]
fn every_shadow_of_a_text_is_painted_the_first_on_top() {
    let css = "p { font-size: 10px; color: #010203; text-shadow: 0 1em red, 2px 0 }";
    let commands = display_list("<p>x</p>", css);
    let mut seen = Vec::new();
    render::walk_commands(&commands, &mut |command| {
        if let DisplayCommand::Text(text) = command {
            seen.push((text.color.r, text.x, text.y));
        }
    });
    let (_, x, y) = seen[2];
    assert_eq!(seen, [(1, x + 2.0, y), (255, x, y + 10.0), (1, x, y)]);
}

#[test]
fn a_box_that_is_scaled_has_corners_as_large_and_where_it_has_them() {
    let corners = |css: &str| {
        let css = format!(
            "div {{ width: 40px; height: 40px; border-radius: 8px 2px 4px 0; background: red;
             transform: {css} }}"
        );
        match display_list("<div></div>", &css).as_slice() {
            [DisplayCommand::RoundedRect(_, _, r)] => [r.tl, r.tr, r.br, r.bl],
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(corners("scale(2)"), [16.0, 4.0, 8.0, 0.0]);
    assert_eq!(corners("scaleX(-1)"), [2.0, 8.0, 0.0, 4.0]);
    assert_eq!(corners("scaleY(-1)"), [0.0, 4.0, 2.0, 8.0]);
    // A mirrored frame has its sides on the other side.
    let frame =
        "div { width: 40px; height: 40px; border: 1px solid red; border-left: 6px solid blue;
        border-radius: 8px; transform: scaleX(-1) }";
    let commands = display_list("<div></div>", frame);
    let [DisplayCommand::RoundedBorder(border)] = commands.as_slice() else {
        panic!("{commands:?}");
    };
    assert_eq!(border.widths, [1.0, 6.0, 1.0, 1.0]);
    assert_eq!(border.colors[1].b, 255);
}

/// (Tests have no fonts: this is the built-in one, that every text has then.)
#[test]
fn stretched_mirrored_and_turned_text_is_painted() {
    let painted = |transform: &str| {
        let css = format!("body {{ margin: 0 }} p {{ margin: 0; transform: {transform} }}");
        let commands = display_list("<body><p>HHH</p></body>", &css);
        let pixels = render::rasterize(&commands, 400, 100);
        pixels.iter().filter(|pixel| **pixel != 0xFFFFFF).count()
    };
    let plain = painted("none");
    assert!(plain > 50, "{plain}");
    assert_eq!(painted("translateX(-100px) scaleX(2)"), 0);
    let wide = painted("translateX(200px) scaleX(2)");
    assert_eq!(wide, 2 * plain);
    assert_eq!(painted("scaleX(-1)"), plain);
    assert!(painted("translateY(200px) rotate(90deg)") > plain / 4);
}
