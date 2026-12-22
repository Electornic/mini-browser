use super::*;

#[test]
fn paints_background_image_from_url() {
    // `background-image: url(...)` resolves the raw CSS string against
    // the document's base URL and looks up an entry in the images map
    // keyed by the resolved URL. The emitted Image command is anchored
    // to the padding box (matching the bg-color path) and stretches the
    // source pixels to fill it. Layout pads aren't required to make the
    // assertion meaningful here — a 50×30 box keeps the math obvious.
    let document = html::parse(r#"<div id="card"></div>"#).unwrap();
    let root = document.roots()[0];
    let stylesheet = css::parse(
        r#"
                #card {
                    width: 50px;
                    height: 30px;
                    background-image: url("/bg.png");
                }
            "#,
    )
    .unwrap();
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let layout = layout::layout_tree(&styled, 400.0);

    let base = crate::url::Url::parse("http://example.com/page").unwrap();
    let resolved = base.resolve("/bg.png").unwrap();
    let mut images: std::collections::HashMap<String, crate::resource::LoadedImage> =
        std::collections::HashMap::new();
    images.insert(
        resolved.to_string(),
        crate::resource::LoadedImage {
            natural: None,
            url: resolved,
            width: 2,
            height: 2,
            pixels: std::sync::Arc::new(vec![0xFF0000, 0x00FF00, 0x0000FF, 0xFFFFFF]),
            access: Default::default(),
        },
    );
    let ctx = render::PaintContext {
        base_url: Some(&base),
        images: &images,
        viewport: Default::default(),
    };
    let commands = render::build_display_list(&layout, &ctx);

    let image = commands
        .iter()
        .find_map(|cmd| match cmd {
            DisplayCommand::Image(image) => Some(image),
            _ => None,
        })
        .expect("background-image url(...) must emit an Image command");
    assert_eq!(image.x, 0.0);
    assert_eq!(image.y, 0.0);
    assert_eq!(image.width, 50.0);
    assert_eq!(image.height, 30.0);
    assert_eq!(image.source_width, 2);
    assert_eq!(image.source_height, 2);
}

#[test]
fn paints_background_rect_from_padding_box() {
    let commands = display_list(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 100px;
                    height: 40px;
                    padding-left: 5px;
                    padding-right: 7px;
                    padding-top: 3px;
                    padding-bottom: 9px;
                    background-color: #336699;
                }
            "#,
    );

    assert_eq!(
        commands,
        vec![DisplayCommand::SolidRect(
            Color {
                r: 51,
                g: 102,
                b: 153,
                a: 255,
            },
            crate::layout::Rect {
                x: 0.0,
                y: 0.0,
                width: 112.0,
                height: 52.0,
            }
        )]
    );
}

#[test]
fn paints_text_nodes_with_inherited_style() {
    let commands = display_list(
        r#"<p class="copy">Hello</p>"#,
        r#"
                .copy {
                    color: #0f0;
                    font-size: 18px;
                }
            "#,
    );

    assert_eq!(
        commands,
        vec![DisplayCommand::Text(TextCommand {
            text: "Hello".into(),
            x: 0.0,
            // Paint y = content_y (12, from <p> UA margin-top) + half-leading.
            // With Phase 6.B normal line-height = 1.2× the line box is 21.6
            // for an 18px font; half-leading = (21.6 - 18) / 2 = 1.8 → y = 13.8.
            y: 13.8,
            color: Color {
                r: 0,
                g: 255,
                b: 0,
                a: 255,
            },
            font_size: 18.0,
            // Paragraph text emits with the layout box's content width as
            // its wrap budget. "Hello" measures 67.5px under the toy
            // estimate (5 chars * 18 * 0.75) and never reaches the 400px
            // viewport cap, so the box settles at the shrink-to-fit
            // measured width and that becomes the wrap budget too.
            wrap_width: Some(67.5),
            font_family: None,
            font_weight: 400,
            // Rows of a wrapped run are the CSS line height apart (7차 3a).
            line_height: Some(21.6),
        })]
    );
}

#[test]
fn code_inline_emits_text_with_monospace_family_keyword() {
    // Phase 5.5: a bare `<code>` arrives at the renderer with the UA
    // default `font-family: monospace`, which inherits down to the
    // text leaf. The text-leaf LayoutBox is what emits the
    // TextCommand, so the `font_family` field is what proves the
    // cascade reached the rasteriser — without it, raster's
    // `attrs_for_run` falls back to sans-serif and the glyph row
    // shapes with the wrong font even when Menlo is loaded.
    let commands = display_list(r#"<code>x</code>"#, "");
    let text = text_commands(&commands)
        .into_iter()
        .find(|text| text.text == "x")
        .expect("code element must paint its text leaf");
    assert_eq!(text.font_family.as_deref(), Some("monospace"));
}

#[test]
fn bold_inline_emits_text_with_700_font_weight() {
    // Phase 6.C mirror of the monospace test: a UA-bold `<b>` run
    // must arrive at the rasteriser with `font_weight = 700` so
    // cosmic-text picks the bold face from the matched family. A
    // sibling plain-text run must stay at the 400 default to prove
    // inheritance only flows through the bolded subtree.
    let commands = display_list(r#"<p>plain<b>bold</b></p>"#, "");
    let mut bold_weight = None;
    let mut plain_weight = None;
    for cmd in &commands {
        if let DisplayCommand::Text(text) = cmd {
            match text.text.as_str() {
                "bold" => bold_weight = Some(text.font_weight),
                "plain" => plain_weight = Some(text.font_weight),
                _ => {}
            }
        }
    }
    assert_eq!(bold_weight, Some(700));
    assert_eq!(plain_weight, Some(400));
}

#[test]
fn inline_code_paints_author_background_and_padding() {
    // Phase 5.5 / 6.H: an author-styled inline `<code>` (background +
    // padding) must paint at its padding-box. The inline whitelist
    // (layout::inline) already gives `<code>` its own LayoutBox with
    // padding folded into the box dims, so this test is what catches
    // any future regression where inline elements stop running through
    // the paint_self/background_command path. Phase 6.H adds a UA
    // 3px border-radius, so the emitted command is a RoundedRect
    // rather than a SolidRect. The padding-box width is measured("x")
    // + 4px*2 ≈ 16.5px under the toy text estimate.
    let commands = display_list(
        r#"<p><code>x</code></p>"#,
        r#"
                code {
                    background-color: #ff0000;
                    padding-left: 4px;
                    padding-right: 4px;
                    padding-top: 2px;
                    padding-bottom: 2px;
                }
            "#,
    );

    let red_rect = commands
        .iter()
        .find_map(|cmd| match cmd {
            DisplayCommand::RoundedRect(color, rect, _)
                if *color
                    == (Color {
                        r: 255,
                        g: 0,
                        b: 0,
                        a: 255,
                    }) =>
            {
                Some(rect)
            }
            _ => None,
        })
        .expect("inline <code>'s author background must paint as a RoundedRect (UA border-radius)");
    // Padding-box height = content_height + top + bottom. Default font-size is
    // 16, content_height = 16 × 1.2 = 19.2 (Phase 6.B normal line-height),
    // plus 2+2 padding gives 23.2.
    assert_eq!(red_rect.height, 23.2);
    // Padding-box width = inline content width + 4 + 4 = at least 8px wider than 0.
    assert!(
        red_rect.width >= 8.0,
        "padding-box width must include 4px left+right padding (got {})",
        red_rect.width,
    );
}

#[test]
fn hr_paints_one_pixel_gray_top_border() {
    // Phase 6.I: bare `<hr>` lands a 1px-tall gray rectangle
    // spanning the containing block's width via the UA `border-top`.
    // This catches a regression in either the cascade default or
    // the border paint path the same way the inline-code test
    // catches background-color regressions.
    let commands = display_list(r#"<hr>"#, "");
    let divider = commands
        .iter()
        .find_map(|cmd| match cmd {
            DisplayCommand::SolidRect(color, rect)
                if rect.height == 1.0
                    && *color
                        == (Color {
                            r: 204,
                            g: 204,
                            b: 204,
                            a: 255,
                        }) =>
            {
                Some(rect)
            }
            _ => None,
        })
        .expect("<hr> must paint a 1px gray top border");
    // The divider should span the viewport (400px in display_list's
    // helper). We just check it's wider than zero rather than pin
    // an exact width — a future layout tweak that switches the
    // containing block size shouldn't rip this test.
    assert!(
        divider.width > 0.0,
        "<hr>'s border must span a non-zero width (got {})",
        divider.width
    );
}

#[test]
fn border_top_falls_back_to_currentcolor_when_no_border_color_set() {
    // Phase 6.I: a `<div style="border-top: 1px solid">` with no
    // explicit `border-color` should paint in the element's `color`
    // (the CSS spec's `currentColor` fallback). Before 6.I the paint
    // path bailed early when border-color was absent, leaving the
    // divider invisible.
    let commands = display_list(
        r#"<div></div>"#,
        // `border-top: 2px` alone resets the style to none (no border,
        // as in Chrome — step 1b); the style makes it paint.
        r#"div { color: red; border-top: 2px solid; height: 10px; }"#,
    );
    let red_top = commands.iter().find(|cmd| {
        matches!(
            cmd,
            DisplayCommand::SolidRect(color, rect)
                if rect.height == 2.0
                    && *color == (Color { r: 255, g: 0, b: 0, a: 255 })
        )
    });
    assert!(
        red_top.is_some(),
        "border-top should paint in the element's `color` when border-color is unset",
    );
}

#[test]
fn border_side_color_paints() {
    // Per-side colours (step 1b): `border-left-color` beats the
    // `border` shorthand's colour on that side only.
    let commands = display_list(
        r#"<div>x</div>"#,
        "div { border: 2px solid #00ff00; border-left-color: #0000ff; height: 10px; }",
    );
    let rect_of = |pred: &dyn Fn(&crate::layout::Rect) -> bool| {
        commands.iter().find_map(|cmd| match cmd {
            DisplayCommand::SolidRect(color, rect) if pred(rect) => Some(*color),
            _ => None,
        })
    };
    let top = rect_of(&|r| r.height == 2.0 && r.width > 2.0).expect("top border");
    let left = rect_of(&|r| r.width == 2.0 && r.height > 2.0).expect("left border");
    assert_eq!((top.g, top.b), (255, 0));
    assert_eq!((left.g, left.b), (0, 255));
}

#[test]
fn font_family_list_with_monospace_reaches_the_text_command() {
    let commands = display_list(
        r#"<p>x</p>"#,
        "p { font-family: Menlo, Consolas, monospace; }",
    );
    let text = text_commands(&commands)
        .into_iter()
        .find(|text| text.text == "x")
        .expect("text");
    assert_eq!(text.font_family.as_deref(), Some("monospace"));
    let commands = display_list(
        r#"<p>x</p>"#,
        r#"p { font-family: "Helvetica Neue", Arial; }"#,
    );
    assert!(
        text_commands(&commands)
            .iter()
            .any(|t| t.text == "x" && t.font_family.as_deref() != Some("monospace"))
    );
}

fn sprite_commands(css: &str) -> Vec<DisplayCommand> {
    let document = html::parse(r##"<a class="s"></a>"##).unwrap();
    let root = document.roots()[0];
    let stylesheet = css::parse(css).unwrap();
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let layout = layout::layout_tree(&styled, 400.0);
    let base = crate::url::Url::parse("http://example.com/").unwrap();
    let resolved = base.resolve("/s.png").unwrap();
    let mut images = std::collections::HashMap::new();
    // A 4×4 source.
    images.insert(
        resolved.to_string(),
        crate::resource::LoadedImage {
            natural: None,
            url: resolved,
            width: 4,
            height: 4,
            pixels: std::sync::Arc::new(vec![0; 16]),
            access: Default::default(),
        },
    );
    render::build_display_list(
        &layout,
        &render::PaintContext {
            base_url: Some(&base),
            images: &images,
            viewport: Default::default(),
        },
    )
}

fn image_of(commands: &[DisplayCommand]) -> &ImageCommand {
    commands
        .iter()
        .find_map(|cmd| match cmd {
            DisplayCommand::Image(img) => Some(img),
            _ => None,
        })
        .expect("an Image command")
}

#[test]
fn background_position_percentages_and_edge_offsets_place_the_tile() {
    // 5c-4: with a tile, `%` and far-edge offsets resolve against box −
    // tile: a 4px tile in a 10px box — `right 2px bottom` puts it at
    // (10 − 4 − 2, 10 − 4); `50% 25%` at (3, 1.5). Without a tile only
    // px count (the legacy sprite / stretch shapes).
    let base = ".s { display: inline-block; width: 10px; height: 10px; \
                    background-image: url(/s.png); background-size: 4px 4px; ";
    let place = |position: &str| {
        let commands = sprite_commands(&format!("{base} background-position: {position}; }}"));
        let img = image_of(&commands);
        let tile = img.tile.unwrap();
        (tile.x - img.x, tile.y - img.y)
    };
    assert_eq!(place("right 2px bottom"), (4.0, 6.0));
    assert_eq!(place("50% 25%"), (3.0, 1.5));
    assert_eq!(place("top left"), (0.0, 0.0));
    assert_eq!(place("center"), (3.0, 3.0));
    let commands = sprite_commands(
        ".s { display: inline-block; width: 10px; height: 10px; \
              background-image: url(/s.png); background-position: right 2px top 50%; }",
    );
    let img = image_of(&commands);
    assert_eq!((img.tile, img.source_x, img.source_y), (None, 0.0, 0.0));
}

#[test]
fn background_size_scales_sprite() {
    // `background-size` places the scaled image (the tile) and the box
    // clips it; `background-position` offsets the tile (step 1b).
    let base =
        ".s { display: inline-block; width: 8px; height: 8px; background-image: url(/s.png); ";
    let commands = sprite_commands(&format!("{base} background-size: 8px 8px; }}"));
    let img = image_of(&commands);
    let tile = img.tile.expect("a sized background places a tile");
    assert_eq!(
        (tile.x - img.x, tile.y - img.y, tile.width, tile.height),
        (0.0, 0.0, 8.0, 8.0)
    );

    let commands = sprite_commands(&format!(
        "{base} background-size: 16px auto; background-position: -8px 0; }}"
    ));
    let tile = image_of(&commands).tile.unwrap();
    assert_eq!(
        (tile.x - image_of(&commands).x, tile.width, tile.height),
        (-8.0, 16.0, 16.0),
        "auto keeps the ratio"
    );

    let commands = sprite_commands(&format!("{base} background-size: contain; }}"));
    assert_eq!(image_of(&commands).tile.unwrap().width, 8.0);
    let commands = sprite_commands(&format!("{base} background-size: auto; }}"));
    assert_eq!(
        image_of(&commands).tile.unwrap().width,
        4.0,
        "auto auto = natural size"
    );

    // No `background-size`: the existing stretch / sprite paths.
    let commands = sprite_commands(&format!("{base} }}"));
    assert!(image_of(&commands).tile.is_none());
}

#[test]
fn background_size_tile_rasterises_at_the_given_scale() {
    // 2×2 source, red top-left pixel, drawn into a 4×4 box at 4×4: the
    // red pixel covers the top-left 2×2 device pixels. (The top byte is
    // transparency since compat round 7 3f — 0 is opaque.)
    let mut pixels = vec![0x00_00_00_FF_u32; 4];
    pixels[0] = 0x00_FF_00_00;
    let commands = vec![DisplayCommand::Image(ImageCommand {
        x: 0.0,
        y: 0.0,
        width: 4.0,
        height: 4.0,
        source_width: 2,
        source_height: 2,
        pixels: std::sync::Arc::new(pixels),
        source_x: 0.0,
        source_y: 0.0,
        tile: Some(crate::layout::Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        }),
        tint: None,
        repeat: false,
        opacity: 1.0,
    })];
    let buffer = render::rasterize(&commands, 4, 4);
    let red = |x: usize, y: usize| {
        (buffer[y * 4 + x] >> 16) & 0xFF == 0xFF && buffer[y * 4 + x] & 0xFF == 0
    };
    assert!(red(0, 0) && red(1, 1), "scaled red pixel");
    assert!(!red(2, 2) && !red(3, 0), "the rest is blue");
}

#[test]
fn background_position_emits_image_with_source_offset() {
    // Phase 6.G: a sprite-style sliced background should arrive at
    // the rasteriser with `source_x`/`source_y` set so it switches
    // to native-pixel rendering with the source clipped to the box.
    // CSS `background-position: -10px -20px` flips sign in the
    // pipeline (positive `source_x`/`y` = clip from the left/top of
    // the source).
    let document = html::parse(r##"<a class="vote"></a>"##).unwrap();
    let root = document.roots()[0];
    let stylesheet = css::parse(
        r#"
                .vote {
                    display: inline-block;
                    width: 10px;
                    height: 10px;
                    background-image: url("/sprite.png");
                    background-position: -10px -20px;
                }
            "#,
    )
    .unwrap();
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let layout = layout::layout_tree(&styled, 400.0);

    let base = crate::url::Url::parse("http://example.com/").unwrap();
    let resolved = base.resolve("/sprite.png").unwrap();
    let mut images: std::collections::HashMap<String, crate::resource::LoadedImage> =
        std::collections::HashMap::new();
    // 30×30 source: the box reveals a 10×10 slice starting at (10, 20).
    images.insert(
        resolved.to_string(),
        crate::resource::LoadedImage {
            natural: None,
            url: resolved,
            width: 30,
            height: 30,
            pixels: std::sync::Arc::new(vec![0; 900]),
            access: Default::default(),
        },
    );
    let ctx = render::PaintContext {
        base_url: Some(&base),
        images: &images,
        viewport: Default::default(),
    };
    let commands = render::build_display_list(&layout, &ctx);

    let sprite = commands
        .iter()
        .find_map(|cmd| match cmd {
            DisplayCommand::Image(img) => Some(img),
            _ => None,
        })
        .expect("sprite must paint as an Image command");
    assert_eq!(sprite.source_x, 10.0);
    assert_eq!(sprite.source_y, 20.0);
}

#[test]
fn hn_votearrow_inline_block_paints_sprite_via_background_shorthand() {
    // Phase 5.6: end-to-end probe of the HN-style sprite. An
    // inline-block sized purely by author CSS, with the sprite
    // installed via the `background:` shorthand, must paint as an
    // Image command at the box's padding box. This catches future
    // regressions in any of three pieces — shorthand parsing,
    // image lookup, or padding-box geometry — under a single
    // assertion. Inline-block already takes width/height correctly
    // and the renderer already resolves `background-image`; the
    // pre-5.6 gap was that the shorthand silently dropped on the
    // trailing `no-repeat` token, so neither side ever saw the URL.
    let document = html::parse(r##"<a class="vote"></a>"##).unwrap();
    let root = document.roots()[0];
    let stylesheet = css::parse(
        r#"
                .vote {
                    display: inline-block;
                    width: 10px;
                    height: 10px;
                    background: url("/grayarrow.gif") no-repeat;
                }
            "#,
    )
    .unwrap();
    let styled = style::style_tree(&document, root, &[stylesheet]);
    let layout = layout::layout_tree(&styled, 400.0);

    let base = crate::url::Url::parse("http://example.com/").unwrap();
    let resolved = base.resolve("/grayarrow.gif").unwrap();
    let mut images: std::collections::HashMap<String, crate::resource::LoadedImage> =
        std::collections::HashMap::new();
    images.insert(
        resolved.to_string(),
        crate::resource::LoadedImage {
            natural: None,
            url: resolved,
            width: 1,
            height: 1,
            pixels: std::sync::Arc::new(vec![0x808080]),
            access: Default::default(),
        },
    );
    let ctx = render::PaintContext {
        base_url: Some(&base),
        images: &images,
        viewport: Default::default(),
    };
    let commands = render::build_display_list(&layout, &ctx);

    let sprite = commands
        .iter()
        .find_map(|cmd| match cmd {
            DisplayCommand::Image(img) => Some(img),
            _ => None,
        })
        .expect("sprite must paint as an Image command");
    assert_eq!(sprite.width, 10.0);
    assert_eq!(sprite.height, 10.0);
}

#[test]
fn pre_paints_ua_default_background_panel() {
    // Phase 5.5: even with no author CSS, a `<pre>` should arrive at
    // the painter as a panel — the faint #f6f8fa background is what
    // separates a code block from surrounding prose. This test pins
    // the UA color so a future cascade tweak that drops the bg shows
    // up here instead of silently regressing the page's look.
    let commands = display_list(r#"<pre>x</pre>"#, "");
    let bg = commands
        .iter()
        .find_map(|cmd| match cmd {
            DisplayCommand::SolidRect(color, rect)
                if *color
                    == (Color {
                        r: 246,
                        g: 248,
                        b: 250,
                        a: 255,
                    }) =>
            {
                Some(rect)
            }
            _ => None,
        })
        .expect("<pre> UA-default background must paint as a SolidRect");
    // 8px top + 8px bottom padding wraps a one-line glyph row, so the
    // padding-box is taller than the glyph itself (>= 16 + 16).
    assert!(
        bg.height >= 32.0,
        "padding-box height must include 8px top+bottom padding (got {})",
        bg.height,
    );
}

#[test]
fn paints_a_data_url_img_and_a_srcset_pick() {
    // A `data:` picture is decoded at paint (not in the image map); a
    // `srcset` candidate is looked up under its own key.
    let svg = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='4' height='2'%3E%3Crect width='4' height='2' fill='green'/%3E%3C/svg%3E";
    let document = html::parse(&format!(
        r#"<div><img src="{svg}" style="display:block;width:40px;height:20px"><img src="small.png" srcset="big.png 2x, small.png 1x, huge.png 3x" sizes="10px" style="display:block;width:10px;height:10px"></div>"#
    ))
    .unwrap();
    let root = document.roots()[0];
    let styled = style::style_tree(&document, root, &[]);
    let layout = layout::layout_tree(&styled, 400.0);
    let base = crate::url::Url::parse("http://example.com/page").unwrap();
    let mut images = std::collections::HashMap::new();
    for (name, width) in [("small.png", 1), ("big.png", 2), ("huge.png", 3)] {
        let url = base.resolve(name).unwrap();
        images.insert(
            url.to_string(),
            crate::resource::LoadedImage {
                natural: None,
                url,
                width,
                height: 1,
                pixels: std::sync::Arc::new(vec![0; width]),
                access: Default::default(),
            },
        );
    }
    let ctx = render::PaintContext {
        base_url: Some(&base),
        images: &images,
        viewport: Default::default(),
    };
    let sources: Vec<(usize, usize)> = render::build_display_list(&layout, &ctx)
        .iter()
        .filter_map(|cmd| match cmd {
            DisplayCommand::Image(image) => Some((image.source_width, image.source_height)),
            _ => None,
        })
        .collect();
    // The SVG's raster, then `small.png` (the `1x` candidate).
    assert_eq!(sources, [(4, 2), (1, 1)]);
}
