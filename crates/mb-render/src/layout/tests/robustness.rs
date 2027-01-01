use super::*;

#[test]
fn display_none_children_get_no_box_in_any_container() {
    // Google nests `<style>` inside a button; its CSS text was laid out
    // and painted although `style` is `display: none`.
    fn has_style_box(layout: &super::super::LayoutBox) -> bool {
        let own = box_styled_node(layout).is_some_and(|node| {
            matches!(&node.node_type, crate::dom::NodeType::Element(e) if e.tag_name == "style")
        });
        own || layout.children.iter().any(has_style_box)
    }
    for display in [
        "block",
        "inline",
        "inline-block",
        "flex",
        "inline-flex",
        "grid",
        "table-cell",
    ] {
        let styled = styled_root(
            &format!(
                r#"<div><p>x <button style="display:{display}"><style>.x{{color:red}}</style>Search</button> y</p></div>"#
            ),
            "",
        );
        let layout = layout_tree(&styled, 800.0);
        assert!(
            !has_style_box(&layout),
            "display:{display} container laid out its <style>"
        );
        // Google's shape: the button is itself a flex item.
        let styled = styled_root(
            &format!(
                r#"<div style="display:flex"><button style="display:{display}; position:relative"><style>.x{{color:red}}</style><div><div></div></div><div></div><div><span>Search</span></div></button></div>"#
            ),
            "",
        );
        let layout = layout_tree(&styled, 800.0);
        assert!(
            !has_style_box(&layout),
            "display:{display} flex item laid out its <style>"
        );
    }
}

#[test]
fn deeply_nested_inline_elements_lay_out_in_linear_time() {
    // Measuring an inline box walked its children once for the width and
    // again for the height, and each child did the same: 2^depth work.
    // Wikipedia's nested `<span>`s took minutes. 28 levels would be
    // ~268M visits the old way; one walk is a few hundred.
    let depth = 28;
    let html = format!(
        "<div>{}x{}</div>",
        "<span>".repeat(depth),
        "</span>".repeat(depth)
    );
    let styled = styled_root(&html, "");
    let started = std::time::Instant::now();
    let _ = layout_tree(&styled, 800.0);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "took {:?}",
        started.elapsed()
    );
}

// Vector 2022 (Wikipedia) desktop shape, synthetic: an areas grid (the
// legacy path) with `grid-template: <rows> / <columns>`, `minmax()` and
// a column gap. Chrome: side 200, gap 20, main = 1000 - 220 = 780.
const VECTOR_LIKE_CSS: &str = r#"
        #g {
            display: grid;
            width: 1000px;
            column-gap: 20px;
            grid-template: min-content 1fr min-content / 200px minmax(0,1fr);
            grid-template-areas: 'note note' 'side main' 'foot foot';
        }
        .note { grid-area: note; height: 10px; }
        .side { grid-area: side; }
        .main { grid-area: main; }
        .foot { grid-area: foot; height: 10px; }
    "#;

fn vector_like_html(main: &str) -> String {
    format!(
        r#"<div id="g"><div class="note"></div><div class="side">menu</div><div class="main">{main}</div><div class="foot"></div></div>"#
    )
}

#[test]
fn grid_areas_item_is_laid_out_at_its_track_width() {
    // A long paragraph in the `minmax(0,1fr)` column used to be laid
    // out at the container's full width and then shifted right, so it
    // overflowed by the side column's width.
    let long = "word ".repeat(400);
    let styled = styled_root(
        &vector_like_html(&format!("<p>{long}</p>")),
        VECTOR_LIKE_CSS,
    );
    let layout = layout_tree(&styled, 1200.0);
    let side = &layout.children[1];
    let main = &layout.children[2];
    assert_eq!(side.dimensions.content.x, 0.0);
    assert_eq!(side.dimensions.content.width, 200.0);
    assert_eq!(main.dimensions.content.x, 220.0, "after the 20px gap");
    assert_eq!(main.dimensions.content.width, 780.0);
    let paragraph = &main.children[0];
    assert!(
        paragraph.dimensions.content.width <= 780.0,
        "content fits its column: {}",
        paragraph.dimensions.content.width
    );
}

#[test]
fn grid_areas_table_in_a_minmax_column_keeps_a_width() {
    // The enwiki symptom: a navbox table under the main column ended
    // up 0px wide, so every link in it was a sliver.
    let styled = styled_root(
        &vector_like_html(
            r##"<table style="width:100%"><tr><th>Web browsers</th></tr><tr><td><a href="#b">Bookmarks</a></td></tr></table>"##,
        ),
        VECTOR_LIKE_CSS,
    );
    let layout = layout_tree(&styled, 1200.0);
    let main = &layout.children[2];
    let table = &main.children[0];
    assert_eq!(table.dimensions.content.x, 220.0);
    assert_eq!(table.dimensions.content.width, 780.0);
    fn min_cell_width(b: &super::super::LayoutBox) -> f32 {
        b.children
            .iter()
            .map(min_cell_width)
            .fold(b.dimensions.content.width, f32::min)
    }
    assert!(min_cell_width(table) > 100.0, "no collapsed cell");
}

#[test]
fn grid_areas_minmax_capped_column_and_min_content_column() {
    // `.mw-body`: `minmax(0, 59.25rem) min-content` — the first column
    // stops at its max (948px), the second fits its content.
    let styled = styled_root(
        r#"<div id="g"><div class="c">content</div><div class="e"><div style="width:120px">x</div></div></div>"#,
        r#"
                #g {
                    display: grid;
                    width: 1200px;
                    grid-template: min-content / minmax(0,59.25rem) min-content;
                    grid-template-areas: 'c e';
                }
                .c { grid-area: c; }
                .e { grid-area: e; }
            "#,
    );
    let layout = layout_tree(&styled, 1300.0);
    let content = &layout.children[0];
    let end = &layout.children[1];
    assert_eq!(content.dimensions.content.width, 948.0);
    assert_eq!(end.dimensions.content.x, 948.0);
    assert_eq!(end.dimensions.content.width, 120.0);
}

#[test]
fn grid_minmax_min_not_added_to_fr_share() {
    // css-grid-1 "find the size of an fr": `minmax(300px,1fr) 1fr` in
    // 400px is 300 / 100 — a track whose floor beats its fr share is
    // taken out and the rest re-split. Both layout paths.
    for areas in ["grid-template-areas: 'a b';", ""] {
        let styled = styled_root(
            r#"<div id="g"><div class="a">a</div><div class="b">b</div></div>"#,
            &format!(
                "#g {{ display: grid; width: 400px; grid-template-columns: minmax(300px,1fr) 1fr; {areas} }}
                     .a {{ grid-area: a; }} .b {{ grid-area: b; }}"
            ),
        );
        let layout = layout_tree(&styled, 800.0);
        let (a, b) = (&layout.children[0], &layout.children[1]);
        assert_eq!(a.dimensions.content.width, 300.0, "{areas}");
        assert_eq!(b.dimensions.content.x, 300.0, "{areas}");
        assert_eq!(b.dimensions.content.width, 100.0, "{areas}");
    }
}

#[test]
fn grid_minmax_tracks_reach_taffy() {
    // A grid without areas is laid out natively by taffy; `minmax()`
    // used to drop the whole `grid-template-columns` declaration.
    let styled = styled_root(
        r#"<div id="g"><div class="a">a</div><div class="b">b</div></div>"#,
        r#"
                #g { display: grid; width: 600px; column-gap: 10px;
                     grid-template-columns: 100px minmax(0,1fr); }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let b = &layout.children[1];
    assert_eq!(b.dimensions.content.x, 110.0);
    assert_eq!(b.dimensions.content.width, 490.0);
}

#[test]
fn grid_template_areas_wider_than_column_tracks_does_not_panic() {
    // Wikipedia's Vector skin: `grid-template-areas` names two columns
    // while `grid-template-columns` uses a value we can't parse, so only
    // the areas say how wide the grid is. The area in column 2 used to
    // index past the one-column track table and panic the layout.
    let styled = styled_root(
        r#"<div id="g"><div class="side"></div><div class="main"></div></div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-areas: "side main";
                    width: 200px;
                }
                .side { grid-area: side; height: 10px; }
                .main { grid-area: main; height: 10px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let side = &layout.children[0];
    let main = &layout.children[1];
    assert!(
        main.dimensions.content.x > side.dimensions.content.x,
        "main sits right of side"
    );
}

#[test]
fn grid_item_on_an_absurd_line_number_lays_out_bounded() {
    // `grid-row: 2000000000` used to size the occupancy map and the row
    // table by the line number (gigabytes). Lines clamp at 1000 now.
    let styled = styled_root(
        r#"<div id="g"><div class="far"></div><div class="wide"></div></div>"#,
        r#"
                #g { display: grid; grid-template-columns: 50px 50px; }
                .far { grid-row: 2000000000; height: 1px; }
                .wide { grid-row: span 1000000000; height: 1px; }
            "#,
    );
    let started = std::time::Instant::now();
    let layout = layout_tree(&styled, 800.0);
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    for item in &layout.children {
        assert!(item.dimensions.content.y.is_finite());
    }
}

#[test]
fn grid_explicit_item_width_keeps_declared_size() {
    // When the item has explicit width, the post-hoc track-fill stays out
    // of its way — the item keeps its 50px width inside the 100px track.
    let styled = styled_root(
        r#"<div id="g"><div class="a"></div></div>"#,
        r#"
                #g { display: grid; grid-template-columns: 100px; width: 100px; }
                .a { width: 50px; height: 30px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    assert_eq!(a.dimensions.content.width, 50.0);
}

#[test]
fn flex_items_skip_margin_collapse() {
    // Two flex siblings with vertical margins should not collapse — flex
    // flow ignores margin collapse entirely. Each item's margin-top
    // contributes a fresh top offset within the container.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #row { display: flex; width: 400px; }
                .a { width: 50px; height: 30px; margin-top: 10px; }
                .b { width: 50px; height: 30px; margin-top: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    // Each item sits at its own margin-top below the container's content
    // top. (Block flow would have collapsed these against each other; flex
    // flow keeps them independent on the cross axis.)
    assert_eq!(a.dimensions.content.y, 10.0);
    assert_eq!(b.dimensions.content.y, 20.0);
    // Main-axis stacking still works.
    assert_eq!(a.dimensions.content.x, 0.0);
    assert_eq!(b.dimensions.content.x, 50.0);
}

#[test]
fn collapsed_text_normalises_runs_of_whitespace_to_single_space() {
    // Default white-space:normal — the helper reduces every run of
    // whitespace (spaces, tabs, newlines) to one ASCII space. A
    // multi-space inline like "Hello   world" must paint with a
    // single visual gap, matching what real browsers display.
    let styled = styled_root(r#"<p>x</p>"#, r#"p { font-size: 16px; }"#);
    let collapsed = super::super::collapsed_text(&styled, "Hello   world\n\t  again");
    assert_eq!(collapsed, "Hello world again");
}

#[test]
fn collapsed_text_keeps_a_leading_or_trailing_whitespace_as_single_space() {
    // The helper doesn't trim — a leading space is preserved (just
    // collapsed) so the gap between adjacent inlines like
    // `<b>foo</b> bar` still shows.
    let styled = styled_root(r#"<p>x</p>"#, r#"p { font-size: 16px; }"#);
    assert_eq!(super::super::collapsed_text(&styled, "   foo"), " foo");
    assert_eq!(super::super::collapsed_text(&styled, "foo   "), "foo ");
}

#[test]
fn collapsed_text_preserves_source_when_white_space_is_pre() {
    // `white-space: pre` opts out of the collapse — newlines, tabs,
    // and runs of spaces stay verbatim, so `<pre>` source can carry
    // ASCII art / code samples without the renderer eating gaps.
    let styled = styled_root(r#"<pre>x</pre>"#, r#"pre { white-space: pre; }"#);
    assert_eq!(
        super::super::collapsed_text(&styled, "Hello\n  world"),
        "Hello\n  world"
    );
}

#[test]
fn nested_percent_widths_saturate_instead_of_overflowing_to_inf() {
    // `width: 1000%` per level is legal CSS; 45 levels is 800 × 10^45 px —
    // past f32. Like Blink's LayoutUnit, layout saturates instead of
    // handing paint / hit testing / the agent's rects an `inf` or `NaN`.
    let mut source = String::new();
    for _ in 0..45 {
        source.push_str(r#"<div class="w">"#);
    }
    source.push('x');
    for _ in 0..45 {
        source.push_str("</div>");
    }
    let styled = styled_root(&source, ".w { width: 1000%; padding-left: 50%; }");

    let layout = layout_tree(&styled, 800.0);
    fn check(layout_box: &super::super::LayoutBox) {
        let d = &layout_box.dimensions;
        for v in [
            d.content.x,
            d.content.y,
            d.content.width,
            d.content.height,
            d.padding.left,
            d.padding.right,
            d.margin.left,
            d.margin.right,
        ] {
            assert!(
                v.is_finite() && v.abs() <= super::super::MAX_LAYOUT_COORDINATE,
                "{v} in {d:?}"
            );
        }
        layout_box.children.iter().for_each(check);
    }
    check(&layout);
}

#[test]
fn shrink_to_fit_width_is_never_negative_around_negative_margins() {
    // An inline box around a block with negative side margins: the
    // children's outer widths sum to -200px. Shrink-to-fit is a size —
    // floored at 0 — otherwise each wrapper with several such children
    // multiplies the negative width (fuzzer: -1e7 px at depth 10).
    let styled = styled_root(
        r#"<body><span><table style="margin: 0 -100px"></table></span></body>"#,
        "",
    );
    let layout = layout_tree(&styled, 800.0);
    let span = &layout.children[0];
    assert!(
        span.dimensions.content.width >= 0.0,
        "{:?}",
        span.dimensions
    );
    // Same for an inline-block's shrink-to-fit width.
    let styled = styled_root(
        r#"<body><span style="display: inline-block"><table style="margin: 0 -100px"></table></span></body>"#,
        "",
    );
    let layout = layout_tree(&styled, 800.0);
    let inline_block = &layout.children[0];
    assert!(
        inline_block.dimensions.content.width >= 0.0,
        "{:?}",
        inline_block.dimensions
    );

    // Two such children per level, four levels deep: stays bounded.
    let leaf = r#"<table style="margin: 0 -100px"></table>"#;
    let mut html = format!("{leaf}{leaf}");
    for _ in 0..4 {
        html = format!("<span>{html}</span><span>{html}</span>");
    }
    let styled = styled_root(&format!("<body>{html}</body>"), "");
    let layout = layout_tree(&styled, 800.0);
    fn check(b: &super::super::LayoutBox) {
        assert!(b.dimensions.content.width >= 0.0, "{:?}", b.dimensions);
        b.children.iter().for_each(check);
    }
    check(&layout);
}

#[test]
fn percent_padding_inside_an_inline_box_resolves_against_the_block_container() {
    // An inline box is not a containing block: `50%` inside a `<span>`
    // is half of the block container's width, not half of the span. Using the span's own (content-sized) width made
    // every nested level resolve against an already-grown base — the
    // fuzzer saw 1.8e7 px ten levels down.
    let styled = styled_root(
        r#"<body><span><span class="p">x</span></span></body>"#,
        ".p { padding-left: 50%; }",
    );
    let layout = layout_tree(&styled, 800.0);
    let body_width = layout.dimensions.content.width;
    let inner = &layout.children[0].children[0];
    assert_eq!(
        inner.dimensions.padding.left,
        body_width / 2.0,
        "{:?}",
        inner.dimensions
    );

    // Nested ten deep, nothing grows past the viewport-derived base.
    let mut html = "x".to_string();
    for _ in 0..10 {
        html = format!(r#"<span class="p">{html}</span>"#);
    }
    let styled = styled_root(&format!("<body>{html}</body>"), ".p { padding-left: 50%; }");
    let layout = layout_tree(&styled, 800.0);
    let half = layout.dimensions.content.width / 2.0;
    fn check(b: &super::super::LayoutBox, half: f32) {
        assert!(b.dimensions.padding.left <= half, "{:?}", b.dimensions);
        b.children.iter().for_each(|c| check(c, half));
    }
    check(&layout, half);
}

#[test]
fn flex_items_with_inline_content_size_to_their_text_not_the_probe_width() {
    // A block flex item holding inline text is a legacy boundary leaf.
    // Its max-content probe laid it out against a 1e6 px stand-in and
    // reported that whole width, so the items' flex bases were all 1e6:
    // shrinking split the row evenly instead of by content, and with
    // `flex-shrink: 0` nested rows stayed 1e6 px wide (fuzzer).
    let styled = styled_root(
        r#"<body><header id="nav"><a class="link">Posts</a><a class="link">Categories</a><a class="link">About</a></header></body>"#,
        "#nav { display: flex; } .link { display: block; font-size: 16px; }",
    );
    let layout = layout_tree(&styled, 800.0);
    let nav = &layout.children[0];
    let widths: Vec<f32> = nav
        .children
        .iter()
        .map(|c| c.dimensions.content.width)
        .collect();
    let text: Vec<f32> = nav
        .children
        .iter()
        .map(|c| c.children[0].dimensions.content.width)
        .collect();
    assert_eq!(widths, text, "items are as wide as their text");
    // Centered / right-aligned lines sit in the middle / at the end of
    // the probe width: the line's span counts, not its right edge.
    for align in ["center", "right"] {
        let styled = styled_root(
            r#"<body><header id="nav"><a class="link">Posts</a><a class="link">Categories</a></header></body>"#,
            &format!(
                "#nav {{ display: flex; }} .link {{ display: block; font-size: 16px; text-align: {align}; flex-shrink: 0; }}"
            ),
        );
        let layout = layout_tree(&styled, 800.0);
        let widths: Vec<f32> = layout.children[0]
            .children
            .iter()
            .map(|c| c.dimensions.content.width)
            .collect();
        assert_eq!(widths, vec![60.0, 120.0], "text-align: {align}");
    }

    let mut html = "<i></i>".to_string();
    for _ in 0..4 {
        html = format!("<div><i></i>{html}</div>");
    }
    let styled = styled_root(
        &format!("<body>{html}</body>"),
        "div { display: flex; flex-shrink: 0; }",
    );
    let layout = layout_tree(&styled, 800.0);
    fn check(b: &super::super::LayoutBox) {
        assert!(b.dimensions.content.width <= 800.0, "{:?}", b.dimensions);
        b.children.iter().for_each(check);
    }
    check(&layout);
}

#[test]
fn boundary_leaf_margins_are_subtracted_once() {
    // taffy hands a leaf's measure callback the space for its *border
    // box* — margins already taken off. The legacy layout behind a
    // boundary leaf took them off again: a `<body>` holding only inline
    // content was 768px wide in an 800px viewport instead of 784.
    let styled = styled_root(r#"<body><span>x</span></body>"#, "");
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.dimensions.content.width, 784.0);
    assert_eq!(layout.dimensions.content.x, 8.0);

    // Any boundary leaf (inline content) with side margins, in block flow…
    let styled = styled_root(
        r#"<body><div><blockquote class="q">quoted text</blockquote></div></body>"#,
        ".q { margin: 0 40px; padding: 0 5px; border-left: 2px solid; border-right: 2px solid; }",
    );
    let layout = layout_tree(&styled, 800.0);
    let quote = &layout.children[0].children[0];
    assert_eq!(quote.dimensions.content.x, 8.0 + 40.0 + 2.0 + 5.0);
    assert_eq!(quote.dimensions.content.width, 784.0 - 80.0 - 4.0 - 10.0);

    // …and as a flex item.
    let styled = styled_root(
        r#"<body><div class="row"><div class="item">a</div></div></body>"#,
        ".row { display: flex; } .item { flex-grow: 1; margin: 0 10px; }",
    );
    let layout = layout_tree(&styled, 800.0);
    let item = &layout.children[0].children[0];
    assert_eq!(item.dimensions.content.x, 18.0);
    assert_eq!(item.dimensions.content.width, 784.0 - 20.0);
}

#[test]
fn flex_grow_item_with_inline_content_fills_the_row() {
    // An item with inline content is a legacy boundary leaf, and its
    // taffy style carried only margin / size — not flex-grow. Before 0c
    // F11 its max-content basis was the 1e6 probe width, so shrinking
    // to the row hid that it never grew; now it kept its text width.
    let styled = styled_root(
        r#"<body><div class="row"><div class="a">a</div><div class="b">bb</div></div></body>"#,
        ".row { display: flex; } .a { flex-grow: 1; } .b { flex-grow: 3; }",
    );
    let layout = layout_tree(&styled, 800.0);
    let row = &layout.children[0];
    let (a, b) = (&row.children[0], &row.children[1]);
    let free = 784.0 - 12.0 - 24.0;
    assert_eq!(a.dimensions.content.width, 12.0 + free / 4.0);
    assert_eq!(b.dimensions.content.width, 24.0 + free * 3.0 / 4.0);
    assert_eq!(b.dimensions.content.x, 8.0 + a.dimensions.content.width);
}

#[test]
fn grid_placement_of_an_item_with_inline_content_is_honoured() {
    // Same gap as flex-grow: `grid-column` wasn't forwarded for
    // boundary leaves, so text items were auto-placed in order.
    let styled = styled_root(
        r#"<body><div class="g"><div class="a">a</div><div class="b">b</div></div></body>"#,
        ".g { display: grid; grid-template-columns: 100px 100px 100px; } .a { grid-column: 3; } .b { grid-column: 1; }",
    );
    let layout = layout_tree(&styled, 800.0);
    let grid = &layout.children[0];
    assert_eq!(grid.children[0].dimensions.content.x, 208.0);
    assert_eq!(grid.children[1].dimensions.content.x, 8.0);
}

#[test]
fn nested_inline_boxes_are_sized_once_per_layout_not_once_per_ancestor() {
    // Every inline box re-summed its whole subtree to find its own
    // size, and each descendant box did it again: O(n × inline depth) —
    // 7.8 s in release for 10 000 nested `<span>`s (flattened to depth
    // 256). Sizes are now memoised for one layout pass.
    let depth = 200;
    let html = format!(
        "<body>{}x{}</body>",
        "<span>a ".repeat(depth),
        "</span>".repeat(depth)
    );
    let styled = styled_root(&html, "");
    let nodes = 2 * depth + 1; // a span and a text node per level, + "x"
    super::super::inline::INLINE_SIZE_COMPUTATIONS.with(|c| c.set(0));
    let layout = layout_tree(&styled, 800.0);
    let computed = super::super::inline::INLINE_SIZE_COMPUTATIONS.with(|c| c.get());
    assert!(
        computed <= 4 * nodes,
        "{computed} inline size computations for {nodes} nodes"
    );
    assert!(layout.dimensions.content.width > 0.0);
}

#[test]
fn a_cell_is_measured_once_however_deep_its_table() {
    // Code audit 2027-01: measuring a cell lays out the table in it, which
    // measured that table's cells once more — 2^25 layouts for 25 tables.
    let depth = 25;
    let open = r#"<table class="t"><tr><td>"#.repeat(depth);
    let close = "</td></tr></table>".repeat(depth);
    let measured = || super::super::table::MEASURE_CELL_CALLS.with(|c| c.get());
    let before = measured();
    let css = "table { display: table; } tr { display: table-row; } \
               td { display: table-cell; } .w { width: 30px; height: 10px; }";
    let layout = page(
        &format!(r#"{open}<div class="w"></div>{close}"#),
        css,
        (800.0, 600.0),
    );
    assert_eq!(by_class(&layout, "w").dimensions.content.width, 30.0);
    let calls = measured() - before;
    assert!(calls <= 4 * depth as u64, "{calls} cells measured");
}

#[test]
fn rows_that_grid_items_span_have_a_limit() {
    // Code audit 2027-01: 2,000 items of 1,000 rows each made two million
    // rows: 2 GB and half a minute.
    let items = |count: usize, css: &str| {
        let body = r#"<div class="i"></div>"#.repeat(count);
        let body = format!(r#"<div class="g">{body}</div>"#);
        let css = format!(".g {{ display: grid; }} .i {{ height: 1px; grid-column: 1; {css} }}");
        // (Names send it to our own grid, not taffy's.)
        let ours = format!("{css} .g {{ grid-template-columns: [a] auto; }}");
        [css, ours].map(|css| {
            let layout = page(&body, &css, (800.0, 600.0));
            content(&layout, "g").height
        })
    };
    let started = std::time::Instant::now();
    items(2_000, "grid-row: span 1000;");
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    // More items than that, in one row each, still get a row each.
    let [_, ours] = items(10_500, "");
    assert_eq!(ours, 10_500.0);
}
