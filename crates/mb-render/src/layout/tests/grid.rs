use super::*;

#[test]
fn grid_container_box_type_is_grid_node() {
    let styled = styled_root(
        r#"<div id="g"><div></div></div>"#,
        r#"
                #g { display: grid; grid-template-columns: 100px 100px; width: 200px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert!(matches!(
        layout.box_type,
        super::super::BoxType::GridNode(_)
    ));
}

#[test]
fn grid_two_fixed_columns_place_items_side_by_side() {
    // Two 100px columns → first item at x=0 width=100, second at x=100
    // width=100. With one row, container height = max child outer height.
    let styled = styled_root(
        r#"<div id="g"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #g { display: grid; grid-template-columns: 100px 100px; width: 200px; }
                .a { height: 50px; }
                .b { height: 70px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    assert_eq!(a.dimensions.content.x, 0.0);
    assert_eq!(b.dimensions.content.x, 100.0);
    assert_eq!(a.dimensions.content.y, 0.0);
    assert_eq!(b.dimensions.content.y, 0.0);
    // Items without explicit width fill their track.
    assert_eq!(a.dimensions.content.width, 100.0);
    assert_eq!(b.dimensions.content.width, 100.0);
    // Container height = single-row max = 70.
    assert_eq!(layout.dimensions.content.height, 70.0);
}

#[test]
fn grid_auto_flow_wraps_to_next_row_after_columns_full() {
    // Three 100px columns + 4 items → 4th item wraps to row 2 col 0.
    // Row 1 height = max(20, 30, 40) = 40, row 2 height = 25.
    // 4th item should land at y = 40, x = 0.
    let styled = styled_root(
        r#"<div id="g">
                <div class="a"></div>
                <div class="b"></div>
                <div class="c"></div>
                <div class="d"></div>
            </div>"#,
        r#"
                #g { display: grid; grid-template-columns: 100px 100px 100px; width: 300px; }
                .a { height: 20px; }
                .b { height: 30px; }
                .c { height: 40px; }
                .d { height: 25px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let d = &layout.children[3];

    assert_eq!(d.dimensions.content.x, 0.0);
    assert_eq!(d.dimensions.content.y, 40.0);
    // Container height = sum(row heights) = 40 + 25 = 65.
    assert_eq!(layout.dimensions.content.height, 65.0);
}

#[test]
fn grid_fr_unit_distributes_free_space_proportionally() {
    // Container = 400px; tracks = 100px 1fr 3fr → fixed=100, free=300,
    // total_fr=4 → 1fr=75, 3fr=225. Columns: 100, 75, 225.
    let styled = styled_root(
        r#"<div id="g"><div class="a"></div><div class="b"></div><div class="c"></div></div>"#,
        r#"
                #g { display: grid; grid-template-columns: 100px 1fr 3fr; width: 400px; }
                .a { height: 20px; }
                .b { height: 20px; }
                .c { height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];
    let c = &layout.children[2];

    assert_eq!(a.dimensions.content.width, 100.0);
    assert_eq!(b.dimensions.content.width, 75.0);
    assert_eq!(c.dimensions.content.width, 225.0);
    assert_eq!(a.dimensions.content.x, 0.0);
    assert_eq!(b.dimensions.content.x, 100.0);
    assert_eq!(c.dimensions.content.x, 175.0);
}

#[test]
fn grid_auto_track_sizes_to_widest_column_item() {
    // 3 columns: 100px, auto, 1fr. Container = 400px.
    // Items in col 1 (the auto column) have natural widths 80 and 60 →
    // auto track = 80. Fixed budget = 100 + 80 = 180. Free = 220 → 1fr = 220.
    // So columns = [100, 80, 220], offsets = [0, 100, 180].
    let styled = styled_root(
        r#"<div id="g">
                <div class="a"></div>
                <div class="b"></div>
                <div class="c"></div>
                <div class="d"></div>
                <div class="e"></div>
                <div class="f"></div>
            </div>"#,
        r#"
                #g { display: grid; grid-template-columns: 100px auto 1fr; width: 400px; }
                .a, .d { height: 20px; }
                .b { width: 80px; height: 20px; }
                .c, .f { height: 20px; }
                .e { width: 60px; height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);

    // First row: a (col 0), b (col 1, auto), c (col 2, fr)
    let a = &layout.children[0];
    let b = &layout.children[1];
    let c = &layout.children[2];
    // Second row: d, e, f
    let e = &layout.children[4];

    // Column offsets should be 0, 100, 180.
    assert_eq!(a.dimensions.content.x, 0.0);
    assert_eq!(b.dimensions.content.x, 100.0);
    assert_eq!(c.dimensions.content.x, 180.0);
    // Auto track width = 80 (max of items in col 1) → b stays at 80,
    // and e (60) stays at 60 (post-hoc fill won't shrink below explicit width).
    assert_eq!(b.dimensions.content.width, 80.0);
    assert_eq!(e.dimensions.content.width, 60.0);
    // 1fr column = leftover = 400 - 180 = 220.
    assert_eq!(c.dimensions.content.width, 220.0);
}

#[test]
fn grid_auto_track_with_no_items_collapses_to_zero() {
    // Auto track with no items in the column → natural max = 0 → track = 0.
    // Useful for testing that fr tracks still share leftover correctly.
    let styled = styled_root(
        r#"<div id="g"><div class="a"></div></div>"#,
        r#"
                #g { display: grid; grid-template-columns: auto 1fr; width: 200px; }
                .a { height: 20px; width: 60px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];

    // Item lands in col 0 (auto). Natural width = 60 → auto track = 60.
    // 1fr in col 1 takes leftover 140 (no items).
    assert_eq!(a.dimensions.content.x, 0.0);
    assert_eq!(a.dimensions.content.width, 60.0);
    // Container width is set; child of col 1 is none, so no test there.
}

#[test]
fn grid_template_rows_overrides_natural_row_heights() {
    // Two-column grid with grid-template-rows: 80px 50px. Items have
    // natural heights that would auto-fit to smaller rows, but the
    // explicit template forces row 0 = 80, row 1 = 50.
    let styled = styled_root(
        r#"<div id="g">
                <div class="a"></div>
                <div class="b"></div>
                <div class="c"></div>
                <div class="d"></div>
            </div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: 100px 100px;
                    grid-template-rows: 80px 50px;
                    width: 200px;
                }
                .a, .b, .c, .d { height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);

    // Row 1 items (c, d) should sit at y = 80 (row 0 height).
    let c = &layout.children[2];
    let d = &layout.children[3];
    assert_eq!(c.dimensions.content.y, 80.0);
    assert_eq!(d.dimensions.content.y, 80.0);
    // Container height = 80 + 50 = 130.
    assert_eq!(layout.dimensions.content.height, 130.0);
}

#[test]
fn grid_template_rows_auto_keyword_sizes_to_content() {
    // Mixed template: row 0 = auto (sizes to its tallest item), row 1 =
    // 100px (fixed). Items in row 0 are 30 and 50 → row 0 = 50.
    let styled = styled_root(
        r#"<div id="g">
                <div class="a"></div>
                <div class="b"></div>
                <div class="c"></div>
                <div class="d"></div>
            </div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: 100px 100px;
                    grid-template-rows: auto 100px;
                    width: 200px;
                }
                .a { height: 30px; }
                .b { height: 50px; }
                .c, .d { height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let c = &layout.children[2];

    // Row 0 collapsed to max(30, 50) = 50; row 1 starts at y=50.
    assert_eq!(c.dimensions.content.y, 50.0);
    // Container height = 50 + 100 = 150.
    assert_eq!(layout.dimensions.content.height, 150.0);
}

#[test]
fn grid_template_rows_fr_distributes_against_explicit_height() {
    // Container height = 300, two rows: 100px and 1fr → free = 200, 1fr = 200.
    let styled = styled_root(
        r#"<div id="g">
                <div class="a"></div>
                <div class="b"></div>
                <div class="c"></div>
                <div class="d"></div>
            </div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: 100px 100px;
                    grid-template-rows: 100px 1fr;
                    width: 200px;
                    height: 300px;
                }
                .a, .b, .c, .d { height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let c = &layout.children[2];

    // Row 1 starts at y = 100 (row 0 height).
    assert_eq!(c.dimensions.content.y, 100.0);
    // Container's auto height (sum) = 100 + 200 = 300.
    assert_eq!(layout.dimensions.content.height, 300.0);
}

#[test]
fn grid_template_rows_falls_back_to_natural_for_extra_rows() {
    // 3 rows of items but only 2 declared → row 2 falls back to its
    // natural max height (here a single 70px item).
    let styled = styled_root(
        r#"<div id="g">
                <div class="a"></div>
                <div class="b"></div>
                <div class="c"></div>
                <div class="d"></div>
                <div class="e"></div>
            </div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: 100px 100px;
                    grid-template-rows: 50px 50px;
                    width: 200px;
                }
                .a, .b, .c, .d { height: 20px; }
                .e { height: 70px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let e = &layout.children[4];

    // Row 2 starts at y = 100 (50 + 50), and fills to 70 (natural).
    assert_eq!(e.dimensions.content.y, 100.0);
    // Container height = 50 + 50 + 70 = 170.
    assert_eq!(layout.dimensions.content.height, 170.0);
}

#[test]
fn grid_column_explicit_placement_anchors_item_to_specified_track() {
    // 4-column grid, single item with grid-column: 3 → item lands at
    // col 2 (line 3 - 1), not col 0.
    let styled = styled_root(
        r#"<div id="g"><div class="a"></div></div>"#,
        r#"
                #g { display: grid; grid-template-columns: 50px 50px 50px 50px; width: 200px; }
                .a { height: 30px; }
                .a { grid-column: 3; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    // col 2 starts at x = 100 (50 + 50).
    assert_eq!(a.dimensions.content.x, 100.0);
    // Single-cell span keeps width at the track width = 50.
    assert_eq!(a.dimensions.content.width, 50.0);
}

#[test]
fn grid_column_span_widens_item_across_multiple_tracks() {
    // grid-column: 1 / span 3 → cells 0..3, sum widths = 50+50+50 = 150.
    let styled = styled_root(
        r#"<div id="g"><div class="a"></div></div>"#,
        r#"
                #g { display: grid; grid-template-columns: 50px 50px 50px 50px; width: 200px; }
                .a { height: 30px; grid-column: 1 / span 3; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    assert_eq!(a.dimensions.content.x, 0.0);
    assert_eq!(a.dimensions.content.width, 150.0);
}

#[test]
fn grid_row_span_grows_height_to_cover_span() {
    // 2 columns, items #1 spans both rows. Items #2 and #3 fill row 0
    // col 1 and row 1 col 1 via auto-flow.
    let styled = styled_root(
        r#"<div id="g">
                <div class="span"></div>
                <div class="b"></div>
                <div class="c"></div>
            </div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: 100px 100px;
                    grid-template-rows: 40px 60px;
                    width: 200px;
                }
                .span { grid-row: 1 / span 2; }
                .b { height: 20px; }
                .c { height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let span_box = &layout.children[0];
    let b = &layout.children[1];
    let c = &layout.children[2];

    // Spanning item lives at (0, 0) and grows to row 0 + row 1 = 100 high.
    assert_eq!(span_box.dimensions.content.x, 0.0);
    assert_eq!(span_box.dimensions.content.y, 0.0);
    assert_eq!(span_box.dimensions.content.height, 100.0);
    // Auto-flow lands b at (0, 1) and c at (1, 1) — column 0 of row 1
    // is occupied by the spanning item.
    assert_eq!(b.dimensions.content.x, 100.0);
    assert_eq!(b.dimensions.content.y, 0.0);
    assert_eq!(c.dimensions.content.x, 100.0);
    assert_eq!(c.dimensions.content.y, 40.0);
}

#[test]
fn grid_auto_flow_skips_cells_occupied_by_explicit_placement() {
    // Item .first explicitly occupies col 0 / row 1. Auto-flow items go
    // around it: a → (0, 0), b → (0, 1), .first → (1, 0), c → (1, 1).
    let styled = styled_root(
        r#"<div id="g">
                <div class="a"></div>
                <div class="b"></div>
                <div class="first"></div>
                <div class="c"></div>
            </div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: 50px 50px;
                    grid-template-rows: 30px 30px;
                    width: 100px;
                }
                .a, .b, .c { height: 20px; }
                .first { grid-column: 1; grid-row: 2; height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];
    let first = &layout.children[2];
    let c = &layout.children[3];

    assert_eq!((a.dimensions.content.x, a.dimensions.content.y), (0.0, 0.0));
    assert_eq!(
        (b.dimensions.content.x, b.dimensions.content.y),
        (50.0, 0.0)
    );
    assert_eq!(
        (first.dimensions.content.x, first.dimensions.content.y),
        (0.0, 30.0)
    );
    assert_eq!(
        (c.dimensions.content.x, c.dimensions.content.y),
        (50.0, 30.0)
    );
}

#[test]
fn grid_template_areas_places_named_items() {
    // 3-column grid; header spans all 3, sidebar takes (1,0), main takes
    // (1,1) and (1,2), footer spans all 3 in row 2. Items reference areas
    // by name via grid-area.
    let styled = styled_root(
        r#"<div id="g">
                <div class="header"></div>
                <div class="sidebar"></div>
                <div class="main"></div>
                <div class="footer"></div>
            </div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: 50px 50px 50px;
                    grid-template-rows: 30px 60px 40px;
                    grid-template-areas: "h h h" "s m m" "f f f";
                    width: 150px;
                }
                .header { grid-area: h; }
                .sidebar { grid-area: s; }
                .main { grid-area: m; }
                .footer { grid-area: f; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let header = &layout.children[0];
    let sidebar = &layout.children[1];
    let main_box = &layout.children[2];
    let footer = &layout.children[3];

    // header spans the whole top row
    assert_eq!(header.dimensions.content.x, 0.0);
    assert_eq!(header.dimensions.content.y, 0.0);
    assert_eq!(header.dimensions.content.width, 150.0);
    assert_eq!(header.dimensions.content.height, 30.0);

    // sidebar = single cell at (1, 0)
    assert_eq!(sidebar.dimensions.content.x, 0.0);
    assert_eq!(sidebar.dimensions.content.y, 30.0);
    assert_eq!(sidebar.dimensions.content.width, 50.0);
    assert_eq!(sidebar.dimensions.content.height, 60.0);

    // main spans cols 1-2 of row 1
    assert_eq!(main_box.dimensions.content.x, 50.0);
    assert_eq!(main_box.dimensions.content.y, 30.0);
    assert_eq!(main_box.dimensions.content.width, 100.0);
    assert_eq!(main_box.dimensions.content.height, 60.0);

    // footer spans the whole bottom row
    assert_eq!(footer.dimensions.content.x, 0.0);
    assert_eq!(footer.dimensions.content.y, 90.0);
    assert_eq!(footer.dimensions.content.width, 150.0);
    assert_eq!(footer.dimensions.content.height, 40.0);
}

#[test]
fn grid_template_areas_dot_skips_cells_for_auto_flow() {
    // template-areas leaves cell (0, 1) unnamed (`.`). An item without a
    // grid-area name should auto-flow into that empty slot.
    let styled = styled_root(
        r#"<div id="g">
                <div class="a"></div>
                <div class="filler"></div>
                <div class="b"></div>
            </div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: 50px 50px 50px;
                    grid-template-rows: 30px;
                    grid-template-areas: "a . b";
                    width: 150px;
                }
                .a { grid-area: a; }
                .b { grid-area: b; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let filler = &layout.children[1];
    let b = &layout.children[2];

    // a anchored at col 0, b anchored at col 2 (both via template-areas)
    assert_eq!(a.dimensions.content.x, 0.0);
    assert_eq!(b.dimensions.content.x, 100.0);
    // filler has no grid-area → auto-flows into the open cell at (0, 1).
    assert_eq!(filler.dimensions.content.x, 50.0);
    assert_eq!(filler.dimensions.content.y, 0.0);
}

#[test]
fn grid_sidebar_spanning_an_fr_row_leaves_the_title_row_alone() {
    // enwiki's `.mw-body` (survey 10 s10-7): a right column spans the
    // title, toolbar and `1fr` content rows. Its height used to go into
    // the title row, pushing the article down by the sidebar's height.
    // In an auto-height grid the `fr` row takes what the sidebar lacks.
    let styled = styled_root(
        r#"<div id="g">
                <div class="t"></div>
                <div class="tb"></div>
                <div class="c"></div>
                <div class="end"></div>
            </div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: 200px 100px;
                    grid-template-rows: min-content min-content 1fr;
                    grid-template-areas: 'title end' 'toolbar end' 'content end';
                    width: 300px;
                }
                .t { grid-area: title; height: 30px; }
                .tb { grid-area: toolbar; height: 20px; }
                .c { grid-area: content; height: 100px; }
                .end { grid-area: end; height: 500px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let ys: Vec<f32> = layout.children[..3]
        .iter()
        .map(|b| b.dimensions.content.y)
        .collect();
    assert_eq!(ys, vec![0.0, 30.0, 50.0]);
    assert_eq!(layout.children[3].dimensions.content.y, 0.0);
    // The content row grew to 450 so the three rows cover the sidebar.
    assert_eq!(layout.dimensions.content.height, 500.0);
}

#[test]
fn grid_row_span_over_auto_rows_splits_what_they_lack() {
    // Rows 20 + 20 from the single-row items; the 100px item spanning both
    // adds the 60 they lack, 30 to each (css-grid-1 §12.5), not 80 to the
    // first row. (The line name keeps the grid on the engine's own grid
    // layout, as enwiki's template areas do; taffy lays out a plain one.)
    let styled = styled_root(
        r#"<div id="g">
                <div class="span"></div>
                <div class="b"></div>
                <div class="c"></div>
            </div>"#,
        r#"
                #g { display: grid; grid-template-columns: [a] 100px 100px; width: 200px; }
                .span { grid-row: 1 / span 2; height: 100px; }
                .b { height: 20px; }
                .c { height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[1].dimensions.content.y, 0.0);
    assert_eq!(layout.children[2].dimensions.content.y, 50.0);
    assert_eq!(layout.dimensions.content.height, 100.0);
}

#[test]
fn grid_row_span_over_an_fr_row_of_a_fixed_height_grid_adds_nothing() {
    // A definite-height grid: the `fr` row takes the free space, and an
    // item spanning it doesn't size any row (it overflows). The line name
    // keeps the engine's own grid layout.
    let styled = styled_root(
        r#"<div id="g">
                <div class="span"></div>
                <div class="b"></div>
                <div class="c"></div>
            </div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: [a] 100px 100px;
                    grid-template-rows: auto 1fr;
                    height: 200px;
                    width: 200px;
                }
                .span { grid-row: 1 / span 2; height: 400px; }
                .b { height: 20px; }
                .c { height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[2].dimensions.content.y, 20.0);
    assert_eq!(layout.dimensions.content.height, 200.0);
}

#[test]
fn grid_row_span_over_percent_rows_of_an_auto_height_grid_sizes_them() {
    // Codex #78: `50% 50%` rows of an auto-height grid behave as `auto`,
    // so the spanning item still gives them height (50 each), not 0.
    let styled = styled_root(
        r#"<div id="g"><div class="span"></div><div class="b"></div></div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: [a] 100px 100px;
                    grid-template-rows: 50% 50%;
                    width: 200px;
                }
                .span { grid-row: 1 / span 2; height: 100px; }
                .b { grid-column: 2; grid-row: 2; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.dimensions.content.height, 100.0);
    assert_eq!(layout.children[1].dimensions.content.y, 50.0);
}

#[test]
fn grid_row_span_moves_height_a_capped_row_rejects_to_the_other_rows() {
    // Codex #78: `fit-content(20px)` keeps its row at 20, so the first
    // row takes the other 80 of the 100px spanning item.
    let styled = styled_root(
        r#"<div id="g"><div class="span"></div><div class="b"></div></div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: [a] 100px 100px;
                    grid-template-rows: auto fit-content(20px);
                    width: 200px;
                }
                .span { grid-row: 1 / span 2; height: 100px; }
                .b { grid-column: 2; grid-row: 2; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[1].dimensions.content.y, 80.0);
    assert_eq!(layout.dimensions.content.height, 100.0);
}

#[test]
fn grid_row_spans_of_the_same_count_do_not_depend_on_source_order() {
    // Codex #78: a 100px item over rows 1–2 and a 200px item over rows
    // 2–3 plan 50/50 and 100/100; each row takes the larger plan, in
    // either order: rows 50, 100, 100.
    for order in [["a", "b"], ["b", "a"]] {
        let html = format!(
            r#"<div id="g"><div class="{}"></div><div class="{}"></div></div>"#,
            order[0], order[1]
        );
        let styled = styled_root(
            &html,
            r#"
                    #g { display: grid; grid-template-columns: [x] 100px 100px; width: 200px; }
                    .a { grid-column: 1; grid-row: 1 / span 2; height: 100px; }
                    .b { grid-column: 2; grid-row: 2 / span 2; height: 200px; }
                "#,
        );
        let layout = layout_tree(&styled, 800.0);
        let b = layout
            .children
            .iter()
            .find(|c| c.dimensions.content.x == 100.0)
            .unwrap();
        assert_eq!(b.dimensions.content.y, 50.0, "order {order:?}");
        assert_eq!(layout.dimensions.content.height, 250.0, "order {order:?}");
    }
}

#[test]
fn many_row_spanning_items_stack_their_rows() {
    // Codex #78: 2,000 items spanning two implicit rows each (the rows are
    // now resolved once a round, not once an item, which was quadratic).
    let html = format!(
        r#"<div id="g">{}</div>"#,
        r#"<div class="s"></div>"#.repeat(2000)
    );
    let styled = styled_root(
        &html,
        r#"
                #g { display: grid; grid-template-columns: [a] 100px; width: 100px; }
                .s { grid-row: span 2; height: 10px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.dimensions.content.height, 20_000.0);
}

#[test]
fn grid_row_span_measures_against_rows_without_their_free_space() {
    // Codex #78 2nd: in a 200px grid the `minmax(min-content, 200px)` row
    // takes the free space, but that space is no content of its own: rows
    // 50, 50 for the spanning item, and the capped row gets the 100 left.
    let styled = styled_root(
        r#"<div id="g"><div class="span"></div><div class="e"></div><div class="f"></div></div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: [a] 100px;
                    grid-template-rows: auto auto minmax(min-content, 200px);
                    height: 200px;
                    width: 100px;
                }
                .span { grid-row: 1 / span 2; height: 100px; }
                .e { grid-row: 3; }
                .f { grid-row: 2; height: 0px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[1].dimensions.content.y, 100.0);
    assert_eq!(layout.children[1].dimensions.content.height, 100.0);
}

#[test]
fn grid_row_span_over_zero_fr_rows_splits_equally() {
    // Codex #78 2nd: `0fr 0fr` rows still take a spanning item's height,
    // split equally (css-grid-1 §11.5), in an auto-height grid.
    let styled = styled_root(
        r#"<div id="g"><div class="span"></div><div class="b"></div></div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: [a] 100px 100px;
                    grid-template-rows: 0fr 0fr;
                    width: 200px;
                }
                .span { grid-row: 1 / span 2; height: 100px; }
                .b { grid-column: 2; grid-row: 2; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.dimensions.content.height, 100.0);
    assert_eq!(layout.children[1].dimensions.content.y, 50.0);
}

#[test]
fn grid_row_span_grows_capped_minmax_rows() {
    // Codex #78 3rd: `minmax(auto, 200px)` rows follow their content up to
    // the cap, so a 100px item spanning two of them gives each 50.
    let styled = styled_root(
        r#"<div id="g"><div class="span"></div><div class="b"></div></div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: [a] 100px 100px;
                    grid-template-rows: minmax(auto, 200px) minmax(auto, 200px);
                    width: 200px;
                }
                .span { grid-row: 1 / span 2; height: 100px; }
                .b { grid-column: 2; grid-row: 2; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.dimensions.content.height, 100.0);
    assert_eq!(layout.children[1].dimensions.content.y, 50.0);
}

#[test]
fn grid_row_span_raises_a_content_sized_fr_minimum_in_a_fixed_height_grid() {
    // §12.5 step 4: an item crossing `minmax(min-content, 1fr)` rows of a
    // 100px grid raises their minimum (60 + 60 for a 120px item), so the
    // rows overflow the grid rather than squeeze the item.
    let styled = styled_root(
        r#"<div id="g"><div class="span"></div><div class="b"></div></div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: [a] 100px 100px;
                    grid-template-rows: minmax(min-content, 1fr) minmax(min-content, 1fr);
                    height: 100px;
                    width: 200px;
                }
                .span { grid-row: 1 / span 2; height: 120px; }
                .b { grid-column: 2; grid-row: 2; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[1].dimensions.content.y, 60.0);
}

#[test]
fn grid_row_span_in_a_fixed_height_grid_gives_its_lack_to_content_minimums_only() {
    // Codex #78 4th: of `minmax(min-content, 1fr) minmax(0px, 1fr)` in a
    // 100px grid only the first row keeps a content floor, so it takes all
    // 120px of the spanning item and the second row starts at 120.
    let styled = styled_root(
        r#"<div id="g"><div class="span"></div><div class="b"></div></div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: [a] 100px 100px;
                    grid-template-rows: minmax(min-content, 1fr) minmax(0px, 1fr);
                    height: 100px;
                    width: 200px;
                }
                .span { grid-row: 1 / span 2; height: 120px; }
                .b { grid-column: 2; grid-row: 2; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[1].dimensions.content.y, 120.0);
}

#[test]
fn grid_row_span_in_a_fixed_height_grid_ignores_heights_a_fixed_floor_drops() {
    // Codex #78 5th: the 80px item in row 2 doesn't hold row 2 open in a
    // 100px grid (its `minmax(0px, 1fr)` floor is 0), so the spanning
    // 120px item still lacks all 120 and row 1's content floor takes it.
    let styled = styled_root(
        r#"<div id="g"><div class="span"></div><div class="b"></div></div>"#,
        r#"
                #g {
                    display: grid;
                    grid-template-columns: [a] 100px 100px;
                    grid-template-rows: minmax(min-content, 1fr) minmax(0px, 1fr);
                    height: 100px;
                    width: 200px;
                }
                .span { grid-row: 1 / span 2; height: 120px; }
                .b { grid-column: 2; grid-row: 2; height: 80px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[1].dimensions.content.y, 120.0);
}

#[test]
fn grid_row_span_over_many_rows_keeps_its_small_shares() {
    // Codex #78 6th: a 9px item over 1,000 implicit rows plans 0.009px a
    // row; those shares still add up to the item's 9px.
    let styled = styled_root(
        r#"<div id="g"><div class="span"></div></div>"#,
        r#"
                #g { display: grid; grid-template-columns: [a] 100px; width: 100px; }
                .span { grid-row: span 1000; height: 9px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert!((layout.dimensions.content.height - 9.0).abs() < 0.01);
}
