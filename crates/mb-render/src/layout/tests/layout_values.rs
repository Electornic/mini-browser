use super::*;

// ---- compat round 4 step 5a: layout values. Grid and flex cases run
// on both paths: native taffy and legacy (`LEGACY` in the container). ----

#[test]
fn two_value_gap_spaces_grid_rows_and_columns() {
    for extra in ["", LEGACY] {
        for gap in ["gap: 10px 30px", "grid-gap: 10px 30px"] {
            let layout = page(
                &format!(
                    r#"<div class="g">{extra}<div class="a">a</div><div class="b">b</div><div class="c">c</div></div>"#
                ),
                &format!(
                    ".g {{ display: grid; grid-template-columns: 100px 100px; {gap}; }}
                         .a, .b, .c {{ height: 20px; }}"
                ),
                (800.0, 600.0),
            );
            let (a, b, c) = (
                content(&layout, "a"),
                content(&layout, "b"),
                content(&layout, "c"),
            );
            assert_eq!(b.x - a.x, 130.0, "{extra:?} {gap}: column gap");
            assert_eq!(c.y - a.y, 30.0, "{extra:?} {gap}: row gap");
        }
    }
}

#[test]
fn grid_area_slash_places_by_line_numbers_and_swaps_reversed() {
    // `grid-area: 2/2` = row 2, column 2; `grid-column: -1/1` spans the
    // whole explicit grid backwards (lines swap); `grid-row: 3/1` too.
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="g">{extra}<div class="a">a</div><div class="b">b</div><div class="c">c</div><div class="d">d</div></div>"#
            ),
            ".g { display: grid; grid-template-columns: 100px 100px 100px;
                      grid-template-rows: 20px 20px 20px 20px; }
                 .a { grid-area: 2/2; }
                 .b { grid-column: -1/1; grid-row: 4; }
                 .c { grid-row: 3/1; grid-column: 3; }
                 .d { grid-column: 3; }",
            (800.0, 600.0),
        );
        let g = content(&layout, "g");
        let a = content(&layout, "a");
        assert_eq!((a.x - g.x, a.y - g.y), (100.0, 20.0), "{extra:?} a");
        let b = content(&layout, "b");
        assert_eq!(
            (b.x - g.x, b.y - g.y, b.width),
            (0.0, 60.0, 300.0),
            "{extra:?} b"
        );
        let c = content(&layout, "c");
        assert_eq!((c.x - g.x, c.y - g.y), (200.0, 0.0), "{extra:?} c");
        // `c` holds rows 1-2 of column 3: the auto-placed `d` goes below.
        let d = content(&layout, "d");
        assert_eq!((d.x - g.x, d.y - g.y), (200.0, 40.0), "{extra:?} d");
    }
}

#[test]
fn grid_lines_by_name_and_template_area_edges() {
    // Legacy only (line names keep a grid off taffy): `header/footnote`
    // through the template areas' implicit `-start`/`-end` lines, and a
    // named line from the track list.
    let layout = page(
        r#"<div class="g"><div class="a">a</div><div class="b">b</div></div>"#,
        r#".g { display: grid; grid-template-columns: [left] 50px [mid] 50px;
                    grid-template-rows: 10px 10px 10px;
                    grid-template-areas: "header header" "body body" "footnote footnote"; }
               .a { grid-row: header/footnote; grid-column: mid; }
               .b { grid-row: 2; grid-column: left/mid; }"#,
        (800.0, 600.0),
    );
    let g = content(&layout, "g");
    let a = content(&layout, "a");
    assert_eq!((a.x - g.x, a.y - g.y, a.height), (50.0, 0.0, 30.0));
    let b = content(&layout, "b");
    assert_eq!((b.x - g.x, b.y - g.y, b.width), (0.0, 10.0, 50.0));
}

#[test]
fn aspect_ratio_gives_a_replaced_box_its_height() {
    // An image with a width and `aspect-ratio`, inline and as a block;
    // and a block with only a height gets its width from the ratio.
    let layout = page(
        r#"<p><img class="i" src="x.png"></p><img class="blk" src="x.png"><div class="h"></div>"#,
        ".i { width: 300px; aspect-ratio: 3 / 2; }
             .blk { display: block; width: 160px; aspect-ratio: 16 / 9; }
             .h { height: 50px; aspect-ratio: 2; }",
        (800.0, 600.0),
    );
    assert_eq!(height_of(&layout, "i"), 200.0);
    assert_eq!(height_of(&layout, "blk"), 90.0);
    assert_eq!(content(&layout, "h").width, 100.0);
}

#[test]
fn aspect_ratio_with_min_height_auto_grows_to_content() {
    // A square of width 100: empty it is 100 tall; taller content
    // grows it (automatic minimum); a scroll container stays square;
    // border-box puts the ratio on the border box. Both paths.
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="w">{extra}<div class="sq e"></div><div class="sq t"><div class="tall"></div></div>
                       <div class="sq s"><div class="tall"></div></div><div class="sq bb"></div></div>"#
            ),
            ".sq { width: 100px; aspect-ratio: 1; }
                 .tall { height: 300px; }
                 .s { overflow: hidden; }
                 .bb { box-sizing: border-box; padding: 10px; }",
            (800.0, 600.0),
        );
        assert_eq!(height_of(&layout, "e"), 100.0, "{extra:?} empty");
        assert_eq!(height_of(&layout, "t"), 300.0, "{extra:?} grows");
        assert_eq!(height_of(&layout, "s"), 100.0, "{extra:?} scroll container");
        assert_eq!(height_of(&layout, "bb"), 80.0, "{extra:?} border-box");
    }
}

#[test]
fn flex_flow_wrap_wraps() {
    // `flex-flow: row wrap` — three 150px items in 400px wrap to two
    // lines; without the shorthand they shrank onto one line. Both
    // paths (the legacy one since 5a′).
    for extra in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="f">{extra}<div class="a">a</div><div class="b">b</div><div class="c">c</div></div>"#
            ),
            ".f { display: flex; flex-flow: row wrap; width: 400px; }
                 .a, .b, .c { width: 150px; height: 20px; flex-shrink: 1; }",
            (800.0, 600.0),
        );
        let (a, c) = (content(&layout, "a"), content(&layout, "c"));
        assert_eq!(a.width, 150.0, "{extra:?}");
        assert_eq!(
            (c.x, c.y - a.y),
            (a.x, 20.0),
            "{extra:?} third item on line 2"
        );
    }
}

#[test]
fn legacy_flex_row_gap_spaces_items_and_lines() {
    // 5a′: `gap: 10px 20px` — 20px between items on a line, 10px
    // between lines; a nowrap row spaces its items too; and a
    // shrink-to-fit (absolute) row counts its gaps, so it doesn't wrap
    // its own line.
    let layout = legacy(
        r#"<div class="w"><div class="a">a</div><div class="b">b</div><div class="c">c</div></div>
               <div class="n"><div class="d">d</div><div class="e">e</div></div>
               <div class="s"><div class="g">g</div><div class="h">h</div></div>"#,
        ".w { display: flex; flex-wrap: wrap; gap: 10px 20px; width: 400px; }
             .n { display: flex; column-gap: 30px; }
             .s { display: flex; flex-wrap: wrap; column-gap: 25px; position: absolute; top: 300px; }
             .a, .b, .c, .d, .e, .g, .h { width: 150px; height: 20px; flex-shrink: 0; }",
    );
    let (a, b, c) = (
        content(&layout, "a"),
        content(&layout, "b"),
        content(&layout, "c"),
    );
    assert_eq!(b.x - a.x, 170.0, "column gap");
    assert_eq!((c.x, c.y - a.y), (a.x, 30.0), "row gap between lines");
    assert_eq!(height_of(&layout, "w"), 50.0);
    let (d, e) = (content(&layout, "d"), content(&layout, "e"));
    assert_eq!(e.x - d.x, 180.0, "nowrap gap");
    let (g, h) = (content(&layout, "g"), content(&layout, "h"));
    assert_eq!(
        (h.x - g.x, h.y),
        (175.0, g.y),
        "shrink-to-fit row keeps one line"
    );
    assert_eq!(content(&layout, "s").width, 325.0);
}

#[test]
fn legacy_flex_wrap_breaks_lines_and_grows_per_line() {
    // 5a′: each line flexes on its own — two items share line 1, the
    // third grows across line 2. `align-content: center` in a definite
    // height moves the lines; `wrap-reverse` stacks them from the
    // bottom; `align-self` aligns within the line.
    let layout = legacy(
        r#"<div class="w"><div class="a">a</div><div class="b">b</div><div class="c">c</div></div>
               <div class="v"><div class="p">p</div><div class="q">q</div><div class="r">r</div></div>
               <div class="x"><div class="t">t</div><div class="u">u</div></div>
               <div class="y"><div class="k">k</div><div class="m">m</div></div>"#,
        ".w { display: flex; flex-wrap: wrap; width: 400px; }
             .a, .b, .c { width: 150px; height: 20px; flex-grow: 1; }
             .v { display: flex; flex-wrap: wrap; width: 400px; height: 100px; align-content: center; }
             .p, .q, .r { width: 150px; height: 20px; }
             .x { display: flex; flex-wrap: wrap-reverse; width: 200px; }
             .t { width: 150px; height: 20px; }
             .u { width: 150px; height: 40px; }
             .y { display: flex; height: 50px; align-items: flex-start; }
             .k { height: 10px; align-self: flex-end; } .m { height: 10px; align-self: auto; }",
    );
    assert_eq!(content(&layout, "a").width, 200.0);
    assert_eq!(content(&layout, "b").width, 200.0);
    assert_eq!(content(&layout, "c").width, 400.0);
    let v = content(&layout, "v");
    let (p, r) = (content(&layout, "p"), content(&layout, "r"));
    assert_eq!(
        (p.y - v.y, r.y - v.y),
        (30.0, 50.0),
        "lines centred in 100px"
    );
    // wrap-reverse: the first line (`t`, 20px) at the bottom, the
    // second (`u`, 40px) above it.
    let x = content(&layout, "x");
    let (t, u) = (content(&layout, "t"), content(&layout, "u"));
    assert_eq!(height_of(&layout, "x"), 60.0);
    assert_eq!((u.y - x.y, t.y - x.y), (0.0, 40.0));
    // `align-self` against the container's `align-items`.
    let y = content(&layout, "y");
    assert_eq!(content(&layout, "k").y - y.y, 40.0);
    assert_eq!(content(&layout, "m").y - y.y, 0.0);
}

#[test]
fn full_span_percent_grid_saturates_finite() {
    // Fuzzer seed 185 (5a′, user decision 2026-11-29): `-1/1` spans all
    // 1,001 tracks, each `10px + 10%` of the container, in grids nested
    // four deep — ~100× wider per level, as the spec (and Chrome)
    // computes. The fuzzer's width check skips `repeat(1000`; this pins
    // what must still hold: no panic, every coordinate finite, the
    // width saturated at the layout cap rather than overflowing.
    let layout = page(
        "<p>\n <label></label></p>",
        "* { grid-template-columns: repeat(1000, calc(10px + 2 * max(1em, 5%))) 241px }
             * { grid-column: -1/1; display: grid }",
        (800.0, 600.0),
    );
    fn walk(b: &LayoutBox, widest: &mut f32) {
        let d = &b.dimensions;
        for v in [d.content.x, d.content.y, d.content.width, d.content.height] {
            assert!(v.is_finite(), "non-finite coordinate {v}");
        }
        *widest = widest.max(d.content.width);
        for child in &b.children {
            walk(child, widest);
        }
    }
    let mut widest = 0.0_f32;
    walk(&layout, &mut widest);
    assert!(widest >= 1e7, "the amplification is real: {widest}");
    assert!(
        widest <= super::super::MAX_LAYOUT_COORDINATE,
        "saturated at the cap: {widest}"
    );
}

// ---- iframes (docs/iframe.md): 300×150, no ratio, sized like a picture ----

#[test]
fn an_iframe_without_a_size_is_300_by_150_whatever_it_holds() {
    let layout = page(
        r#"<div>text <iframe class="a">fallback words</iframe></div>
           <iframe class="b"></iframe><iframe class="c" width="200"></iframe>"#,
        ".b { display: block; height: auto; } .c { display: block; }",
        (800.0, 600.0),
    );
    let size = |class: &str| {
        let r = content(&layout, class);
        (r.width, r.height)
    };
    assert_eq!(size("a"), (300.0, 150.0), "inline");
    assert_eq!(size("b"), (300.0, 150.0), "block, height: auto");
    // No ratio: one side given leaves the other alone.
    assert_eq!(size("c"), (200.0, 150.0), "width attribute");
}

#[test]
fn an_iframe_takes_css_sizes_and_limits() {
    let layout = page(
        r#"<div class="h"><iframe class="full"></iframe></div>
           <iframe class="max"></iframe>
           <div><iframe class="ratio"></iframe></div>
           <div class="row"><iframe class="grow"></iframe></div>
           <div class="rel"><iframe class="abs"></iframe></div>"#,
        ".h { height: 400px; } .full { width: 100%; height: 100%; }
         .ratio { width: 100%; max-width: 640px; aspect-ratio: 16/9; }
         .max { max-width: 120px; max-height: 60px; }
         .row { display: flex; height: 200px; width: 500px; } .grow { flex: 1; }
         .rel { position: relative; width: 600px; height: 300px; }
         .abs { position: absolute; top: 0; left: 0; right: 0; bottom: 0; }",
        (800.0, 600.0),
    );
    let size = |class: &str| {
        let r = content(&layout, class);
        (r.width, r.height)
    };
    assert_eq!(size("full").1, 400.0, "100% of a definite height");
    assert_eq!(size("max"), (120.0, 60.0));
    assert_eq!(size("ratio"), (640.0, 360.0), "a responsive embed");
    assert_eq!(
        size("grow"),
        (500.0, 200.0),
        "flex grows it and stretches it"
    );
    // A replaced box: the insets don't stretch it (CSS 2.1 §10.3.8).
    assert_eq!(size("abs"), (300.0, 150.0));
}

/// A flex item without a size of its own: the line stretches it and
/// `flex: 1` grows it, on both layout paths; one with a size keeps it.
#[test]
fn a_flex_line_stretches_an_iframe_without_a_size() {
    let css = ".row { display: flex; width: 600px; height: 400px } \
         .col { display: flex; flex-direction: column; width: 600px; height: 400px } \
         .side { width: 200px } .bar { height: 50px } iframe { border: 0 } \
         .grow { flex: 1 } .start { align-self: flex-start } .sized { height: 90px }";
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="row">{legacy}<p class="side">side</p><iframe class="grow r"></iframe></div>
                   <div class="col">{legacy}<div class="bar">bar</div><iframe class="grow c"></iframe></div>
                   <div class="row">{legacy}<iframe class="start"></iframe><iframe class="sized" width="120"></iframe></div>"#
            ),
            css,
            (800.0, 600.0),
        );
        let size = |class: &str| {
            let rect = content(&layout, class);
            (rect.width, rect.height)
        };
        assert_eq!(size("r"), (400.0, 400.0), "row, legacy {legacy:?}");
        assert_eq!(size("c"), (600.0, 350.0), "column, legacy {legacy:?}");
        assert_eq!(size("start"), (300.0, 150.0), "legacy {legacy:?}");
        assert_eq!(size("sized"), (120.0, 90.0), "legacy {legacy:?}");
    }
}

/// A percentage of a height nobody set is `auto`: the frame's own 150px.
#[test]
fn an_iframe_percent_height_without_a_base_is_its_own_height() {
    for (display, legacy) in [
        ("block", ""),
        ("block", LEGACY),
        ("inline", ""),
        ("inline", LEGACY),
    ] {
        let layout = page(
            &format!(
                r#"<div>{legacy}<iframe class="auto"></iframe></div>
                   <div class="tall">{legacy}<iframe class="half"></iframe></div>"#
            ),
            &format!(
                "iframe {{ display: {display}; border: 0; width: 100% }} .auto {{ height: 100% }} \
                 .tall {{ height: 400px }} .half {{ height: 50% }}"
            ),
            (800.0, 600.0),
        );
        let height = |class: &str| content(&layout, class).height;
        assert_eq!(
            (height("auto"), height("half")),
            (150.0, 200.0),
            "{display} {legacy:?}"
        );
    }
}
