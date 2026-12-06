use super::*;

// ---- 1p: percentage heights (CSS 2.1 §10.5, compat round 3 step 1p) ----

/// A `%` padding or margin is cyclic in an intrinsic-size probe (CSS
/// Sizing 3 §5.2.1): it contributes 0 there and resolves against the
/// real track / line afterwards. It used to resolve against the 1e6
/// max-content proxy, so a `max-content` grid column (or a flex item's
/// max-content basis) became ~820,000px wide — and each nested inline
/// box with `%` padding compounded it (layout fuzzer, past 1e7).
#[test]
fn percent_padding_does_not_inflate_intrinsic_track_sizes() {
    let cases = [
        // max-content grid column around a `%`-padded item.
        (
            r#"<div style="display:grid; grid-template-columns:max-content"><div class="i" style="padding-right:82%"><img></div></div>"#,
            "",
        ),
        // Nested inline boxes with `%` padding inside the item.
        (
            r#"<div style="display:grid; grid-template-columns:max-content"><div class="i"><span><span><span><img></span></span></span></div></div>"#,
            "div, span { padding-right: 82%; }",
        ),
        // `%` margins too.
        (
            r#"<div style="display:grid; grid-template-columns:max-content"><div class="i" style="margin-left:50%"><img></div></div>"#,
            "",
        ),
        // A flex item's max-content basis.
        (
            r#"<div style="display:flex"><div class="i" style="padding-right:82%; flex-shrink:0"><img></div></div>"#,
            "",
        ),
    ];
    for (html, css) in cases {
        let layout = page(html, css, (800.0, 600.0));
        let widest = widest_box(&layout);
        assert!(widest < 5_000.0, "widest box {widest}px for {html} {css}");
    }
    // The column is the image's 200px; the padding then resolves
    // against it (82% of 200 = 164) and overflows, as in Chrome.
    let layout = page(
        r#"<div style="display:grid; grid-template-columns:max-content"><div class="i" style="padding-right:82%"><img></div></div>"#,
        "",
        (800.0, 600.0),
    );
    let item = by_class(&layout, "i");
    assert_eq!(item.dimensions.padding.right, 164.0);
}

fn size_of(layout: &LayoutBox, class: &str) -> (f32, f32) {
    let d = &by_class(layout, class).dimensions.content;
    (d.width, d.height)
}

/// Inline `<svg>` is a replaced element (follow-up F1): its size comes
/// from `width`/`height` attributes, a missing one from the `viewBox`
/// ratio, else 300×150 — and CSS still wins. Every layout path: inline
/// flow, block, flex (taffy), legacy boundary. A `viewBox` alone (a ratio,
/// no size) fills the containing block's width like Chrome (compat round
/// 7 3e) — except as a flex item, still 300×150 there (not compared with
/// Chrome).
#[test]
fn inline_svg_takes_its_attribute_size() {
    let svg = |attrs: &str| {
        format!(r#"<svg class="s" {attrs}><path d="M0 0h1"/><title>Icon</title></svg>"#)
    };
    for (attrs, size) in [
        (r#"width="50" height="30""#, (50.0, 30.0)),
        (r#"width="16px" height="16px""#, (16.0, 16.0)),
        (r#"width="40" viewBox="0 0 20 10""#, (40.0, 20.0)),
        (r#"height="10" viewBox="0 0 20 10""#, (20.0, 10.0)),
        (r#"width="40""#, (40.0, 150.0)),
        (r#"viewBox="0 0 24 24""#, (300.0, 150.0)),
        ("", (300.0, 150.0)),
        (r#"width="inf" height="NaN""#, (300.0, 150.0)),
        (r#"width="-5" height="1e30""#, (300.0, 150.0)),
    ] {
        for (wrap_open, wrap_close, css) in [
            ("<p>", "</p>", ""),
            ("<p>text ", " text</p>", ""),
            ("<div>", "</div>", ".s { display: block; }"),
            (r#"<div style="display:flex">"#, "</div>", ""),
            (
                &format!("<div>{LEGACY}"),
                "</div>",
                ".s { display: block; }",
            ),
        ] {
            let layout = page(
                &format!("{wrap_open}{}{wrap_close}", svg(attrs)),
                css,
                (800.0, 600.0),
            );
            let size = if attrs == r#"viewBox="0 0 24 24""# && !wrap_open.contains("flex") {
                (800.0, 800.0)
            } else {
                size
            };
            assert_eq!(size_of(&layout, "s"), size, "{attrs} in {wrap_open}{css}");
        }
    }
    // The attributes are presentation hints (Chrome): CSS units work —
    // `1em` icons (react-icons) follow the font size.
    let layout = page(
        &format!(
            r#"<p style="font-size:20px">{}</p>"#,
            svg(r#"width="1em" height="1em""#)
        ),
        "",
        (800.0, 600.0),
    );
    assert_eq!(size_of(&layout, "s"), (20.0, 20.0));
    let layout = page(
        &format!(
            r#"<div style="width:200px">{}</div>"#,
            svg(r#"width="50%" height="10""#)
        ),
        ".s { display: block; }",
        (800.0, 600.0),
    );
    assert_eq!(size_of(&layout, "s"), (100.0, 10.0));
    // `width: auto` overrides the hint, but the intrinsic size still
    // comes from the attributes (Blink's `SVGSVGElement::IntrinsicWidth`;
    // apple.com's global-nav icons).
    let layout = page(
        &format!(
            "<p>{}</p>",
            svg(r#"width="30" height="44" viewBox="0 0 30 44""#)
        ),
        ".s { width: auto; height: auto; }",
        (800.0, 600.0),
    );
    assert_eq!(size_of(&layout, "s"), (30.0, 44.0));
    // A CSS size on one side takes the other from the viewBox ratio.
    let layout = page(
        &format!("<p>{}</p>", svg(r#"viewBox="0 0 100 26""#)),
        ".s { height: 26px; }",
        (800.0, 600.0),
    );
    assert_eq!(size_of(&layout, "s"), (100.0, 26.0));
    // CSS sizes override the attributes.
    let layout = page(
        &format!("<p>{}</p>", svg(r#"width="16" height="16""#)),
        ".s { width: 24px; height: 20px; display: inline-block; }",
        (800.0, 600.0),
    );
    assert_eq!(size_of(&layout, "s"), (24.0, 20.0));
}

#[test]
fn svg_icon_button_keeps_its_size() {
    // bbc "Open menu": a borderless, paddingless button whose only
    // content is an icon.
    let layout = page(
        r#"<p><button class="b" aria-label="Open menu"><svg width="50" height="30" viewBox="0 0 50 30"><path d="M0 0"/></svg></button></p>"#,
        ".b { border: 0; padding: 0; background: none; }",
        (800.0, 600.0),
    );
    let (w, h) = size_of(&layout, "b");
    assert!(w >= 50.0 && h >= 30.0, "button {w}x{h}");
}

#[test]
fn svg_children_get_no_boxes() {
    // `<title>`/`<text>` inside an icon must not lay out as page text.
    let layout = page(
        r#"<p><svg class="s" width="10" height="10"><title>Close</title><text>X</text></svg></p>"#,
        "",
        (800.0, 600.0),
    );
    assert!(by_class(&layout, "s").children.is_empty());
}

/// `css::supports::UNRENDERED` value entries are really unrendered:
/// when one of these starts failing, the feature works — take its
/// entry off the list (or `@supports` keeps choosing the fallback).
#[test]
fn supports_unrendered_list_matches_layout() {
    let unrendered =
        |property: &str, value: &str| css::supports::UNRENDERED.contains(&(property, Some(value)));
    // (`position: sticky` left the list in compat round 5 4b — it
    // moves at frame time, `view::ScrollState::pin_shift`.)
    assert!(!unrendered("position", "sticky"));
    // (`-webkit-sticky` left it in round 6 3d: parsed as `sticky`.)
    assert!(!unrendered("position", "-webkit-sticky"));
    // (`display: -webkit-box` / `-webkit-inline-box` left it in 4c:
    // a flex box, `webkit_box_lays_children_in_a_row`.)
    assert!(!unrendered("display", "-webkit-box"));
    assert!(!unrendered("display", "-webkit-inline-box"));
}

#[test]
fn webkit_box_lays_children_in_a_row() {
    // 4c: `display: -webkit-box` is Chrome's legacy flexbox — a row by
    // default (`-webkit-box-orient: horizontal`), a column when
    // vertical; `-webkit-box-flex` is both grow and shrink (0 by
    // default: items don't shrink); `-webkit-box-pack: justify`
    // spreads them.
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="w">{extra}<div class="a">a</div><div class="b">b</div></div>
                       <div class="v">{extra}<div class="c">c</div><div class="d">d</div></div>
                       <div class="p">{extra}<div class="e">e</div><div class="f">f</div></div>"#
            ),
            ".w { display: -webkit-box; width: 300px; } .b { width: 50px; } \
                 .a { -webkit-box-flex: 1; } \
                 .v { display: -webkit-box; -webkit-box-orient: vertical; width: 300px; } \
                 .p { display: -webkit-box; -webkit-box-pack: justify; width: 300px; } \
                 .c, .d, .e, .f { width: 50px; height: 10px; }",
            (800.0, 600.0),
        );
        let (a, b) = (
            by_class(&layout, "a").dimensions.content,
            by_class(&layout, "b").dimensions.content,
        );
        assert_eq!(a.y, b.y, "a row ({extra})");
        assert_eq!(a.width, 250.0, "box-flex grows ({extra})");
        assert_eq!(b.x, a.x + 250.0);
        let (c, d) = (
            by_class(&layout, "c").dimensions.content,
            by_class(&layout, "d").dimensions.content,
        );
        assert_eq!(
            (c.x, d.y),
            (d.x, c.y + 10.0),
            "vertical is a column ({extra})"
        );
        let (e, f) = (
            by_class(&layout, "e").dimensions.content,
            by_class(&layout, "f").dimensions.content,
        );
        assert_eq!(f.x - e.x, 250.0, "pack: justify ({extra})");
    }
}

#[test]
fn absolute_top_bottom_sets_height() {
    // 4c (compat round 4 S6 — korea-kr's `.visual_item { position:
    // absolute; top: 0; bottom: 0 }` was 580px for a 320px slide): an
    // auto height with both insets is what the containing block leaves
    // (CSS 2.1 §10.6.4), and the box is laid out again at it — a flex
    // row stretches its items to it, a taller child overflows.
    let layout = page(
        r#"<div class="cb"><div class="abs"><div class="item">x</div></div>
               <div class="abs2"><div class="tall"></div></div></div>"#,
        ".cb { position: relative; height: 300px; } \
             .abs { position: absolute; top: 10px; bottom: 20px; left: 0; width: 100px; \
                    padding: 5px; display: flex; } \
             .abs2 { position: absolute; top: 0; bottom: 0; left: 200px; } \
             .tall { height: 500px; width: 10px; }",
        (800.0, 600.0),
    );
    let abs = by_class(&layout, "abs").dimensions;
    assert_eq!(abs.content.height, 260.0, "300 - 10 - 20 - 2×5");
    assert_eq!(abs.content.y, 15.0);
    assert_eq!(
        by_class(&layout, "item").dimensions.content.height,
        260.0,
        "the item stretches to the used height"
    );
    assert_eq!(
        height_of(&layout, "abs2"),
        300.0,
        "a taller child overflows"
    );
}

#[test]
fn column_flex_wraps() {
    // 4c (compat round 4 S6 — yna's footer menu `flex-direction:
    // column; flex-wrap: wrap; max-height: 610px` piled 15 columns into
    // one): a wrapping column breaks its lines at the definite height,
    // or at `max-height` when the height is auto, and stacks the lines
    // side by side.
    for extra in ["", LEGACY] {
        let items = r#"<div class="i">1</div><div class="i">2</div><div class="i">3</div><div class="i">4</div><div class="i k">5</div>"#;
        let layout = page(
            &format!(r#"<div class="f">{extra}{items}</div><div class="g">{extra}{items}</div>"#),
            ".f { display: flex; flex-direction: column; flex-wrap: wrap; max-height: 100px; width: 300px; } \
                 .g { display: flex; flex-direction: column; flex-wrap: wrap; height: 100px; width: 300px; } \
                 .i { height: 40px; width: 50px; }",
            (800.0, 600.0),
        );
        for container in ["f", "g"] {
            let c = by_class(&layout, container);
            let items: Vec<super::super::Rect> = c
                .children
                .iter()
                .filter(|b| {
                    box_styled_node(b).is_some_and(|n| {
                        matches!(&n.node_type, crate::dom::NodeType::Element(e)
                            if e.attributes.get("class").is_some_and(|v| v.starts_with('i')))
                    })
                })
                .map(|b| b.dimensions.content)
                .collect();
            assert_eq!(items.len(), 5, "{container} ({extra})");
            let origin = c.dimensions.content;
            let at: Vec<(f32, f32)> = items
                .iter()
                .map(|r| (r.x - origin.x, r.y - origin.y))
                .collect();
            assert_eq!(
                at,
                // `align-content: normal` stretches the three lines
                // over the 300px width — 100px each.
                vec![
                    (0.0, 0.0),
                    (0.0, 40.0),
                    (100.0, 0.0),
                    (100.0, 40.0),
                    (200.0, 0.0)
                ],
                "{container} ({extra})"
            );
        }
    }
}

#[test]
fn percent_height_in_an_auto_height_parent_is_auto() {
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(r#"<div class="p">{extra}<div class="c">x</div></div>"#),
            ".c { height: 50%; }",
            (800.0, 600.0),
        );
        let h = height_of(&layout, "c");
        assert!(
            h < 40.0,
            "{extra:?}: height {h} should be the content height"
        );
    }
}

#[test]
fn percent_height_in_a_definite_parent_resolves_against_its_height() {
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(r#"<div class="p">{extra}<div class="c">x</div></div>"#),
            ".p { height: 200px; } .c { height: 50%; }",
            (800.0, 600.0),
        );
        assert_eq!(height_of(&layout, "c"), 100.0, "{extra:?}");
    }
}

#[test]
fn html_body_percent_height_chain_fills_the_viewport() {
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(r#"<div class="c">{extra}x</div>"#),
            "html, body { height: 100%; } .c { height: 50%; }",
            (800.0, 600.0),
        );
        assert_eq!(layout.dimensions.content.height, 600.0, "{extra:?}: html");
        assert_eq!(
            layout.children[0].dimensions.content.height, 600.0,
            "{extra:?}: body"
        );
        assert_eq!(height_of(&layout, "c"), 300.0, "{extra:?}");
    }
}

#[test]
fn percent_height_chain_breaks_at_an_auto_ancestor() {
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(r#"<div class="mid">{extra}<div class="c">x</div></div>"#),
            "html, body { height: 100%; } .c { height: 50%; }",
            (800.0, 600.0),
        );
        assert!(height_of(&layout, "c") < 40.0, "{extra:?}");
    }
}

#[test]
fn absolute_percent_height_resolves_against_the_containing_block_padding_box() {
    let layout = page(
        r#"<div class="rel"><div class="abs">x</div></div>
               <div class="rel2"><p>one line</p><div class="abs2"></div></div>"#,
        concat!(
            ".rel { position: relative; height: 80px; padding: 10px; } ",
            ".abs { position: absolute; top: 0; height: 50%; } ",
            ".rel2 { position: relative; } ",
            ".abs2 { position: absolute; top: 0; left: 0; width: 100%; height: 100%; }"
        ),
        (800.0, 600.0),
    );
    assert_eq!(
        height_of(&layout, "abs"),
        50.0,
        "50% of the 100px padding box"
    );
    let rel2 = by_class(&layout, "rel2").dimensions;
    let padding_box = rel2.padding.top + rel2.content.height + rel2.padding.bottom;
    assert_eq!(
        height_of(&layout, "abs2"),
        padding_box,
        "auto-height CB, known after layout"
    );
    assert!(padding_box < 60.0, "{padding_box}");
}

#[test]
fn fixed_and_unanchored_absolute_percent_heights_use_the_viewport() {
    // The initial containing block is the viewport, not the root box
    // (CSS 2.1 §10.1): a tall page must not stretch them.
    let layout = page(
        r#"<div class="tall"></div><div class="fixed"></div><div class="abs"></div>"#,
        concat!(
            ".tall { height: 3000px; } ",
            ".fixed { position: fixed; top: 0px; height: 50%; } ",
            ".abs { position: absolute; bottom: 0px; height: 25%; }"
        ),
        (800.0, 600.0),
    );
    assert_eq!(height_of(&layout, "fixed"), 300.0);
    assert_eq!(height_of(&layout, "abs"), 150.0);
    let abs = by_class(&layout, "abs").dimensions.content;
    assert_eq!(abs.y + abs.height, 600.0, "bottom: 0 of the viewport");
}

#[test]
fn percent_height_inside_an_absolute_box_with_a_definite_height() {
    // korea.kr's logo: an abs-pos box with a fixed height holds a link
    // with `height: 100%` whose only child is a visually-hidden span.
    let layout = page(
        r#"<header class="hd"><div class="logo"><a class="lnk" href="/"><span class="sr">Name</span></a></div></header>"#,
        concat!(
            ".hd { position: relative; height: 80px; } ",
            ".logo { position: absolute; width: 117px; height: 47px; } ",
            ".lnk { display: block; width: 100%; height: 100%; } ",
            ".sr { position: absolute; width: 1px; height: 1px; overflow: hidden; }"
        ),
        (1280.0, 800.0),
    );
    assert_eq!(height_of(&layout, "lnk"), 47.0);
}

#[test]
fn absolute_child_of_a_flex_or_inline_container_sizes_as_a_block() {
    // Absolutely positioned boxes are blockified (CSS 2.1 §9.7) and sized
    // shrink-to-fit: their children resolve `width`/`height` % against
    // the box itself, not the container it sits in. korea.kr's logo link
    // (`.container{display:flex}` > abs `.logo` > `a{height:100%}`)
    // came out 1,144 wide and 0 tall, so the agent lost it.
    for container in ["display: flex;", "display: grid;", ""] {
        let layout = page(
            r#"<div class="box">text <div class="logo"><a class="lnk" href="/"><span class="sr">Name</span></a></div></div>"#,
            &format!(
                ".box {{ {container} padding: 19px 60px; }} \
                     .logo {{ position: absolute; width: 117px; height: 47px; }} \
                     .lnk {{ display: block; width: 100%; height: 100%; }} \
                     .sr {{ position: absolute; width: 1px; height: 1px; overflow: hidden; }}"
            ),
            (1280.0, 800.0),
        );
        let lnk = by_class(&layout, "lnk").dimensions.content;
        assert_eq!((lnk.width, lnk.height), (117.0, 47.0), "{container:?}");
    }
}

#[test]
fn inline_flex_with_percent_height_in_an_auto_parent_keeps_its_content_height() {
    // GitHub's breadcrumb: `a { display: inline-flex; height: 100% }`
    // in an auto-height `li`, holding an inline-block `span`. With the
    // percentage auto, the box must still be as tall as its content —
    // legacy lays inline-flex out as an inline box, whose inline-block
    // children counted 0 tall.
    let layout = page(
        r#"<ol class="ol"><li class="li"><a class="crumb" href="/x"><span class="last">tokio</span></a></li></ol>"#,
        concat!(
            ".ol { margin: 0; padding-left: 0; } .li { list-style: none; } ",
            ".crumb { display: inline-flex; align-items: center; height: 100%; padding: 4px 6px; } ",
            ".last { display: inline-block; line-height: 24px; }"
        ),
        (1280.0, 800.0),
    );
    assert_eq!(height_of(&layout, "crumb"), 24.0);
}

#[test]
fn unitless_zero_offsets_pin_an_absolute_box_to_the_corner() {
    let layout = page(
        r#"<div class="gap"></div><div class="rel"><p>text</p><div class="abs">x</div></div>"#,
        concat!(
            ".gap { height: 50px; } ",
            ".rel { position: relative; margin-left: 30px; padding: 10px; } ",
            ".abs { position: absolute; top: 0; left: 0; width: 20px; }"
        ),
        (800.0, 600.0),
    );
    let rel = by_class(&layout, "rel").dimensions;
    let abs = by_class(&layout, "abs").dimensions;
    let padding_box = (
        rel.content.x - rel.padding.left,
        rel.content.y - rel.padding.top,
    );
    assert_eq!((abs.content.x, abs.content.y), padding_box);
}

#[test]
fn inset_zero_pins_an_absolute_box_to_the_padding_box() {
    let layout = page(
        r#"<div class="gap"></div><div class="rel"><p>text</p><div class="abs">x</div></div>"#,
        concat!(
            ".gap { height: 50px; } ",
            ".rel { position: relative; margin-left: 30px; padding: 10px; } ",
            ".abs { position: absolute; inset: 0; width: 20px; }"
        ),
        (800.0, 600.0),
    );
    let rel = by_class(&layout, "rel").dimensions;
    let abs = by_class(&layout, "abs").dimensions;
    assert_eq!(
        (abs.content.x, abs.content.y),
        (
            rel.content.x - rel.padding.left,
            rel.content.y - rel.padding.top
        )
    );
}

#[test]
fn flex_one_items_split_the_row_equally() {
    // `flex: 1` = `1 1 0%` (step 1b): the basis is 0, so the free space
    // splits evenly whatever the content widths.
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="row">{extra}<div class="a">short</div><div class="b">a much longer piece of text</div></div>"#
            ),
            ".row { display: flex; width: 600px; } .a, .b { flex: 1; }",
            (800.0, 600.0),
        );
        let a = by_class(&layout, "a").dimensions.content.width;
        let b = by_class(&layout, "b").dimensions.content.width;
        assert!(
            (a - 300.0).abs() < 0.5 && (b - 300.0).abs() < 0.5,
            "{extra:?}: {a} / {b}"
        );
    }
}

#[test]
fn min_and_max_height_percentages_need_a_definite_containing_block() {
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="p">{extra}<div class="min">x</div><div class="max">x</div></div>
                       <div class="q">{extra}<div class="min2">x</div><div class="max2">x</div></div>"#
            ),
            ".p { height: 200px; }                  .min, .min2 { min-height: 50%; }                  .max, .max2 { height: 150px; max-height: 10%; }",
            (800.0, 600.0),
        );
        assert_eq!(
            height_of(&layout, "min"),
            100.0,
            "{extra:?}: min-height 50% of 200"
        );
        assert_eq!(
            height_of(&layout, "max"),
            20.0,
            "{extra:?}: max-height 10% of 200"
        );
        assert!(
            height_of(&layout, "min2") < 40.0,
            "{extra:?}: min-height % → 0"
        );
        assert_eq!(
            height_of(&layout, "max2"),
            150.0,
            "{extra:?}: max-height % → none"
        );
    }
}

#[test]
fn percent_heights_in_an_auto_height_flex_header_stay_small() {
    // Wikipedia's Vector header: a logo with `height: 100%` and an
    // invisible full-size checkbox over a dropdown label, in auto-height
    // flex rows. Resolving % against the width made the header ~1,300px.
    let layout = page(
        r#"<header class="h"><div class="start">
                 <div class="dd"><input type="checkbox" class="cb">
                   <label class="lbl"><span>i</span><span class="sr">Main menu</span></label></div>
                 <a class="logo" href="/">Logo</a>
               </div></header><p>after</p>"#,
        concat!(
            ".h, .start { display: flex; } ",
            ".logo { display: flex; height: 100%; } ",
            ".dd { position: relative; } ",
            ".cb { position: absolute; top: 0; left: 0; width: 100%; height: 100%; } ",
            ".sr { position: absolute; width: 1px; height: 1px; overflow: hidden; }"
        ),
        (1280.0, 800.0),
    );
    for class in ["h", "logo", "cb"] {
        let h = height_of(&layout, class);
        assert!(h < 60.0, "{class}: height {h}");
    }
}
