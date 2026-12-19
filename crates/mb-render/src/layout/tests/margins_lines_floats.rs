use super::*;

#[test]
fn adjacent_positive_margins_collapse_to_max() {
    // .a's margin-bottom (30) and .b's margin-top (10) collapse to the
    // larger of the two: gap = 30, not 40.
    let styled = styled_root(
        r#"<div id="root"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #root { width: 300px; }
                .a { height: 20px; margin-bottom: 30px; }
                .b { height: 15px; margin-top: 10px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let b = &layout.children[1];

    // a's content ends at 20; gap = max(30, 10) = 30 → b.y = 50.
    assert_eq!(b.dimensions.content.y, 50.0);
}

#[test]
fn adjacent_negative_margins_collapse_to_min() {
    // Two non-positive margins collapse to the most negative: gap pulls
    // siblings closer by the larger absolute value, not by the sum.
    let styled = styled_root(
        r#"<div id="root"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #root { width: 300px; }
                .a { height: 20px; margin-bottom: -10px; }
                .b { height: 15px; margin-top: -5px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let b = &layout.children[1];

    // a content ends at 20. min(-10, -5) = -10 from that bottom: b.y = 10.
    assert_eq!(b.dimensions.content.y, 10.0);
}

#[test]
fn mixed_sign_margins_sum_algebraically() {
    // CSS spec: when one margin is positive and the other negative, they
    // combine by simple addition.
    let styled = styled_root(
        r#"<div id="root"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #root { width: 300px; }
                .a { height: 20px; margin-bottom: 30px; }
                .b { height: 15px; margin-top: -10px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let b = &layout.children[1];

    // a content ends at 20; gap = 30 + (-10) = 20 → b.y = 40.
    assert_eq!(b.dimensions.content.y, 40.0);
}

#[test]
fn absolute_child_does_not_break_margin_collapse_chain() {
    // Out-of-flow children should not reset the in-flow margin-collapse
    // chain — .a and .b are still considered adjacent for collapse even
    // with an absolute box between them in the DOM.
    let styled = styled_root(
        r#"<div id="root"><div class="a"></div><div class="abs"></div><div class="b"></div></div>"#,
        r#"
                #root { width: 300px; }
                .a { height: 20px; margin-bottom: 30px; }
                .abs { position: absolute; width: 50px; height: 50px; }
                .b { height: 15px; margin-top: 10px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let b = &layout.children[2];

    // Same outcome as if .abs were not there: gap = max(30, 10) = 30.
    assert_eq!(b.dimensions.content.y, 50.0);
}

#[test]
fn line_height_normal_uses_metric_driven_ratio() {
    // Phase 6.B: `line-height: normal` (or unset) should resolve to a
    // metric-driven multiplier ≈ 1.2× the font-size, not the bare 1.0
    // identity that left HN body looking 17% tighter than Chrome.
    // Tested via two equivalent declarations to lock both code paths
    // (explicit `normal` keyword and missing declaration).
    let unset = styled_root(r#"<p>Hello</p>"#, r#"p { font-size: 20px; }"#);
    let normal = styled_root(
        r#"<p>Hello</p>"#,
        r#"p { font-size: 20px; line-height: normal; }"#,
    );
    let unset_text = &layout_tree(&unset, 400.0).children[0];
    let normal_text = &layout_tree(&normal, 400.0).children[0];

    assert_eq!(unset_text.dimensions.content.height, 24.0);
    assert_eq!(normal_text.dimensions.content.height, 24.0);
}

#[test]
fn line_height_number_multiplies_font_size() {
    // Unitless line-height applies as a multiplier of the element's own
    // font-size at every level — 16px × 1.5 = 24px tall text.
    let styled = styled_root(
        r#"<p>Hello</p>"#,
        r#"
                p { font-size: 16px; line-height: 1.5; }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);
    let text = &layout.children[0];

    assert_eq!(text.dimensions.content.height, 24.0);
}

#[test]
fn line_height_length_uses_absolute_value() {
    // A length value pins the line height regardless of the local
    // font-size — text is 16px tall but its line box stretches to 30.
    let styled = styled_root(
        r#"<p>Hello</p>"#,
        r#"
                p { font-size: 16px; line-height: 30px; }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);
    let text = &layout.children[0];

    assert_eq!(text.dimensions.content.height, 30.0);
}

#[test]
fn line_height_percent_resolves_against_own_font_size() {
    // 150% of 20px font-size = 30px line height.
    let styled = styled_root(
        r#"<p>Hi</p>"#,
        r#"
                p { font-size: 20px; line-height: 150%; }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);
    let text = &layout.children[0];

    assert_eq!(text.dimensions.content.height, 30.0);
}

#[test]
fn line_height_number_inherits_and_reapplies_per_descendant_font_size() {
    // Per CSS spec, a unitless line-height inherits as the bare number,
    // so descendants apply it against their *own* font-size — span's
    // 24px font × 1.5 multiplier = 36px line box, even though p itself
    // is 16px.
    let styled = styled_root(
        r#"<p><span>X</span></p>"#,
        r#"
                p { font-size: 16px; line-height: 1.5; }
                span { font-size: 24px; }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);
    let span = &layout.children[0];

    assert_eq!(span.dimensions.content.height, 36.0);
}

#[test]
fn sup_inline_shifts_baseline_up_relative_to_sibling_text() {
    // Phase 6.D: a `<sup>` inside a paragraph should sit above the
    // baseline of the sibling text run that lives on the same line.
    // The exact offset depends on the cascaded font-size (which
    // `<sup>` shrinks via `font-size: smaller`), so the test checks
    // the relative ordering rather than a specific pixel.
    let styled = styled_root(r#"<p>X<sup>1</sup></p>"#, r#""#);
    let layout = layout_tree(&styled, 400.0);

    let plain_text = &layout.children[0];
    let sup_element = &layout.children[1];

    assert!(
        sup_element.dimensions.content.y < plain_text.dimensions.content.y,
        "sup element should sit above the plain text baseline (sup y = {}, text y = {})",
        sup_element.dimensions.content.y,
        plain_text.dimensions.content.y,
    );
}

#[test]
fn line_box_stretches_to_tallest_inline_child() {
    // A line containing a 12px span and a 30px span should pick up the
    // taller child's line box, not the sum. With Phase 6.B's
    // metric-driven `line-height: normal` ≈ 1.2× the line heights are
    // 14.4 and 36 → max = 36.
    let styled = styled_root(
        r#"<p><span class="small">a</span><span class="big">b</span></p>"#,
        r#"
                p { font-size: 16px; }
                .small { font-size: 12px; }
                .big { font-size: 30px; }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);

    assert_eq!(layout.dimensions.content.height, 36.0);
}

#[test]
fn left_floats_stack_horizontally_at_same_y() {
    // Two `float: left` siblings should line up side by side at the
    // current cursor (y = 0), and the parent should grow to the float's
    // height even though no in-flow child contributes any height.
    let styled = styled_root(
        r#"<div id="root"><div class="f"></div><div class="f"></div></div>"#,
        r#"
                #root { width: 400px; }
                .f { float: left; width: 100px; height: 50px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let first = &layout.children[0];
    let second = &layout.children[1];

    assert_eq!(first.dimensions.content.x, 0.0);
    assert_eq!(first.dimensions.content.y, 0.0);
    assert_eq!(second.dimensions.content.x, 100.0);
    assert_eq!(second.dimensions.content.y, 0.0);
    // Parent height extends to cover the floats even with zero in-flow content.
    assert_eq!(layout.dimensions.content.height, 50.0);
}

#[test]
fn auto_width_floats_shrink_to_fit_their_content() {
    // Step 3d (d2's post meta line: `dt, dd {float: left}` in a 690px
    // `dl`): a float without a width is as wide as its content, so the
    // floats sit side by side at the start of the line — before, each
    // took the whole 690px and they marched off to x = 690, 1380, …
    let styled = styled_root(
        r#"<dl id="root"><dt>by</dt><dd>2026.11.26</dd><dd>509</dd></dl>"#,
        r#"
                #root { width: 690px; margin: 0; }
                dt, dd { float: left; margin: 0 5px 0 0; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let boxes: Vec<_> = layout.children.iter().map(outer_rect).collect();
    assert_eq!(boxes.len(), 3, "{boxes:?}");
    let mut x = 0.0;
    for b in &boxes {
        assert_eq!(b.y, 0.0, "one row: {boxes:?}");
        assert_eq!(b.x, x, "packed left to right: {boxes:?}");
        assert!(b.width < 150.0, "shrunk to its text: {boxes:?}");
        x += b.width;
    }
}

#[test]
fn absolute_float_in_inline_run_is_laid_out_once() {
    // Round 5 4a (fuzzer): a `float` that is also absolutely positioned
    // is out of flow — CSS 2.1 §9.7: with `position: absolute`/`fixed`
    // `float` computes to `none`. The inline-run path placed it twice
    // (once out of flow, once as a float), which doubled per nesting
    // level; generated boxes put inline runs in most elements.
    let styled = styled_root(
        r#"<div id="root">x <a style="position: absolute; float: right">y</a><b style="position: fixed; float: left">z</b></div>"#,
        "",
    );
    let layout = layout_tree(&styled, 800.0);
    fn count(b: &LayoutBox, tag: &str) -> usize {
        let own = b.styled_node().is_some_and(
            |n| matches!(&n.node_type, mb_dom::dom::NodeType::Element(e) if e.tag_name == tag),
        );
        usize::from(own) + b.children.iter().map(|c| count(c, tag)).sum::<usize>()
    }
    assert_eq!(count(&layout, "a"), 1, "absolute float laid out once");
    assert_eq!(count(&layout, "b"), 1, "fixed float laid out once");
}

#[test]
fn floats_that_do_not_fit_wrap_below_earlier_floats() {
    let styled = styled_root(
        r#"<div id="root"><div class="f"></div><div class="f"></div><div class="f"></div></div>"#,
        r#"
                #root { width: 100px; }
                .f { float: left; width: 40px; height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let at = |i: usize| {
        let d = layout.children[i].dimensions.content;
        (d.x, d.y)
    };
    assert_eq!(at(0), (0.0, 0.0));
    assert_eq!(at(1), (40.0, 0.0));
    assert_eq!(at(2), (0.0, 20.0), "no room for 40px after 80px");
    assert_eq!(layout.dimensions.content.height, 40.0);
}

#[test]
fn right_float_with_auto_width_shrinks_to_its_content() {
    let styled = styled_root(
        r#"<div id="root"><span class="f">ok</span></div>"#,
        r#"
                #root { width: 400px; }
                .f { float: right; margin: 0 auto; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let f = outer_rect(&layout.children[0]);
    assert!(f.width > 0.0 && f.width < 100.0, "{f:?}");
    // `auto` margins on a float are 0: flush with the right edge.
    assert_eq!(f.x + f.width, 400.0, "{f:?}");
}

#[test]
fn right_float_pins_to_parent_right_edge() {
    // The right float's outer right edge should land at parent's content
    // right edge — measured then shifted into place.
    let styled = styled_root(
        r#"<div id="root"><div class="f"></div></div>"#,
        r#"
                #root { width: 400px; }
                .f { float: right; width: 80px; height: 30px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let f = &layout.children[0];

    // 400 - 80 = 320: float starts there.
    assert_eq!(f.dimensions.content.x, 320.0);
    assert_eq!(f.dimensions.content.y, 0.0);
}

#[test]
fn float_does_not_advance_cursor_for_following_block_sibling() {
    // Without `clear`, an in-flow block sibling that follows a float
    // sits at the same y as the float — it does not get pushed below.
    let styled = styled_root(
        r#"<div id="root"><div class="f"></div><div class="b"></div></div>"#,
        r#"
                #root { width: 400px; }
                .f { float: left; width: 100px; height: 80px; }
                .b { height: 30px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let block = &layout.children[1];

    assert_eq!(block.dimensions.content.x, 0.0);
    assert_eq!(block.dimensions.content.y, 0.0);
    // Parent height covers the float (80) since the in-flow block (30) is shorter.
    assert_eq!(layout.dimensions.content.height, 80.0);
}

#[test]
fn clear_both_pushes_block_below_all_preceding_floats() {
    // `clear: both` jumps the cursor past the tallest float on either
    // side so the block lands cleanly below them.
    let styled = styled_root(
        r#"<div id="root"><div class="left"></div><div class="right"></div><div class="cleared"></div></div>"#,
        r#"
                #root { width: 400px; }
                .left { float: left; width: 100px; height: 80px; }
                .right { float: right; width: 80px; height: 50px; }
                .cleared { clear: both; height: 30px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let cleared = &layout.children[2];

    // Tallest float bottom = max(80, 50) = 80 → clear lands here.
    assert_eq!(cleared.dimensions.content.y, 80.0);
    // Parent height = 80 (clear pos) + 30 (cleared block).
    assert_eq!(layout.dimensions.content.height, 110.0);
}

#[test]
fn float_does_not_break_margin_collapse_chain() {
    // A float between two in-flow blocks behaves like an out-of-flow
    // box for margin collapse — it neither contributes to nor breaks
    // the collapse between its non-floated neighbours.
    let styled = styled_root(
        r#"<div id="root"><div class="a"></div><div class="f"></div><div class="b"></div></div>"#,
        r#"
                #root { width: 400px; }
                .a { height: 20px; margin-bottom: 30px; }
                .f { float: left; width: 50px; height: 40px; }
                .b { height: 15px; margin-top: 10px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let b = &layout.children[2];

    // Same outcome as if .f were a regular out-of-flow box: gap = max(30, 10) = 30.
    assert_eq!(b.dimensions.content.y, 50.0);
}

#[test]
fn clear_resets_float_stack_column_for_following_floats() {
    // After `clear: left`, the next left float starts at content_x again
    // (not stacked beside the cleared-out float), because the cleared
    // cursor is below all preceding left floats.
    let styled = styled_root(
        r#"<div id="root"><div class="f1"></div><div class="block"></div><div class="f2"></div></div>"#,
        r#"
                #root { width: 400px; }
                .f1 { float: left; width: 100px; height: 60px; }
                .block { clear: left; height: 20px; }
                .f2 { float: left; width: 100px; height: 40px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let f1 = &layout.children[0];
    let block = &layout.children[1];
    let f2 = &layout.children[2];

    assert_eq!(f1.dimensions.content.x, 0.0);
    assert_eq!(f1.dimensions.content.y, 0.0);
    // .block clears past f1 (60), then is laid out with height 20 → cursor=80.
    assert_eq!(block.dimensions.content.y, 60.0);
    // f2 lays out at the new cursor (80), restarting the left column at x=0.
    assert_eq!(f2.dimensions.content.x, 0.0);
    assert_eq!(f2.dimensions.content.y, 80.0);
}

#[test]
fn margin_auto_collapses_when_width_is_auto() {
    let styled = styled_root(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    margin-left: auto;
                    margin-right: auto;
                }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);

    // CSS spec: with width: auto, auto margins collapse to 0 and content fills.
    assert_eq!(layout.dimensions.margin.left, 0.0);
    assert_eq!(layout.dimensions.margin.right, 0.0);
    assert_eq!(layout.dimensions.content.width, 400.0);
}

// Parent–first-child top margins on the legacy block path (a block with an
// absolute, float or clear child is laid out there, not by taffy): the
// margins collapse as in Chrome — WPT's `#reference-overlapped-red`
// pages put `<body>` (8px) over a `<p>` (16px) and were drawn 8px low.

#[test]
fn legacy_block_collapses_top_margin_with_first_child() {
    let styled = styled_root(
        r#"<html><body><p>x</p><div class="abs"></div></body></html>"#,
        r#"
                body { margin: 8px; }
                p { margin: 16px 0; }
                .abs { position: absolute; width: 10px; height: 10px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let body = &layout.children[0];
    let p = &body.children[0];
    // Both border edges at max(8, 16) = 16; body's margin is the collapsed one.
    assert_eq!(body.dimensions.content.y, 16.0);
    assert_eq!(body.dimensions.margin.top, 16.0);
    assert_eq!(p.dimensions.content.y, 16.0);
}

#[test]
fn legacy_block_collapse_reaches_through_nested_blocks() {
    // body (8) → div (no margin, has the absolute child) → section (4) → p (20):
    // one collapsed margin of 20, every border edge at it.
    let styled = styled_root(
        r#"<html><body><div><div class="abs"></div><section><p>x</p></section></div></body></html>"#,
        r#"
                body { margin: 8px; }
                section { margin-top: 4px; }
                p { margin: 20px 0 0; }
                .abs { position: absolute; width: 10px; height: 10px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let body = &layout.children[0];
    let div = &body.children[0];
    let section = &div.children[1];
    let p = &section.children[0];
    assert_eq!(body.dimensions.content.y, 20.0);
    assert_eq!(div.dimensions.content.y, 20.0);
    assert_eq!(section.dimensions.content.y, 20.0);
    assert_eq!(p.dimensions.content.y, 20.0);
}

#[test]
fn legacy_block_top_border_or_new_context_stops_the_collapse() {
    for (css, p_y) in [
        // A border between the margins: body 8 + border 1 + p 16.
        ("body { border-top: 1px solid black; }", 25.0),
        // `overflow: hidden` starts a block formatting context.
        ("body { overflow: hidden; }", 24.0),
        // A float before the first child doesn't separate the margins.
        (".f { float: left; width: 5px; height: 5px; }", 16.0),
    ] {
        let styled = styled_root(
            r#"<html><body><div class="f"></div><p>x</p><div class="abs"></div></body></html>"#,
            &format!(
                "body {{ margin: 8px; }} p {{ margin: 16px 0; }} \
                 .abs {{ position: absolute; width: 10px; height: 10px; }} {css}"
            ),
        );
        let layout = layout_tree(&styled, 800.0);
        let body = &layout.children[0];
        let p = body
            .children
            .iter()
            .find(|child| child.dimensions.content.height > 10.0)
            .expect("the paragraph");
        assert_eq!(p.dimensions.content.y, p_y, "{css}");
    }
}

#[test]
fn legacy_block_collapses_bottom_margin_with_last_child() {
    // .box (legacy path: an absolute child) ends with a <p> whose 16px
    // bottom margin collapses with the box's own 10px: the next block
    // starts 16 below the paragraph, not 26, and the box ends at the
    // paragraph's border edge.
    let styled = styled_root(
        r#"<html><body><div class="box"><p>x</p><div class="abs"></div></div><div class="next">y</div></body></html>"#,
        r#"
                body { margin: 0; }
                p { margin: 0 0 16px; height: 20px; }
                .box { margin-bottom: 10px; }
                .abs { position: absolute; width: 10px; height: 10px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let body = &layout.children[0];
    let boxed = &body.children[0];
    let next = &body.children[1];
    assert_eq!(boxed.dimensions.content.height, 20.0);
    assert_eq!(boxed.dimensions.margin.bottom, 16.0);
    assert_eq!(next.dimensions.content.y, 36.0);
}

#[test]
fn legacy_block_collapse_resolves_each_childs_percentages_against_its_own_width() {
    // body (400 wide, legacy) → div (100 wide) → p (`margin-top: 10%` of
    // the div = 10). Predicting with the body's width said 40 and put the
    // body below its own child (Codex review on PR #5).
    let styled = styled_root(
        r#"<html><body><div class="box"><p>x</p></div><i class="abs"></i></body></html>"#,
        r#"
                body { margin: 0; width: 400px; }
                .box { width: 100px; }
                p { margin: 10% 0 0; }
                .abs { position: absolute; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let body = &layout.children[0];
    let div = &body.children[0];
    let p = &div.children[0];
    assert_eq!(body.dimensions.content.y, 10.0);
    assert_eq!(div.dimensions.content.y, 10.0);
    assert_eq!(p.dimensions.content.y, 10.0);
}

#[test]
fn legacy_block_sibling_collapse_keeps_both_signs_of_a_collapsed_margin() {
    // .a ends with a child whose -10px bottom margin collapses with .a's
    // 20px; .b's 15px top margin joins the set: max(20, 15) − 10 = 10.
    let styled = styled_root(
        r#"<html><body><div class="a"><div class="in"></div></div><div class="b"></div><i class="abs"></i></body></html>"#,
        r#"
                body { margin: 0; }
                .a { margin-bottom: 20px; }
                .in { height: 30px; margin-bottom: -10px; }
                .b { height: 5px; margin-top: 15px; }
                .abs { position: absolute; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let body = &layout.children[0];
    let b = &body.children[1];
    assert_eq!(b.dimensions.content.y, 40.0);
}

#[test]
fn legacy_block_percentage_min_height_reads_the_containing_block_height() {
    // `min-height: calc(10% - 40px)` of an 800px-high containing block is
    // 40px: the bottom margins must not collapse. Resolved against the
    // 400px width it was 0 (Codex review on PR #5).
    let styled = styled_root(
        r#"<html><body><div class="box"><div class="in"></div></div><div class="next"></div><i class="abs"></i></body></html>"#,
        r#"
                html { height: 800px; }
                body { margin: 0; height: 800px; }
                .box { min-height: calc(10% - 40px); margin-bottom: 10px; }
                .in { height: 20px; margin-bottom: 16px; }
                .next { height: 5px; }
                .abs { position: absolute; }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);
    let body = &layout.children[0];
    let next = &body.children[1];
    // The box is max(20 + 16, 40) = 40 tall, then its own 10px margin.
    assert_eq!(next.dimensions.content.y, 50.0);
}

#[test]
fn legacy_block_collapse_reads_its_own_padding_against_the_containing_width() {
    // `padding-top: calc(40px - 10%)` of the 400px body is 0: the
    // paragraph's 20px margin collapses through the 100px box (Codex
    // review on PR #5 — read against the box's own width it was 30px).
    let styled = styled_root(
        r#"<html><body><div class="box"><p>x</p></div><i class="abs"></i></body></html>"#,
        r#"
                body { margin: 8px 0 0; width: 400px; }
                .box { width: 100px; padding-top: calc(40px - 10%); }
                p { margin: 20px 0 0; }
                .abs { position: absolute; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let p = &layout.children[0].children[0].children[0];
    assert_eq!(p.dimensions.content.y, 20.0);
}

#[test]
fn legacy_block_collapse_predicts_a_child_inside_its_parents_height() {
    // A 200px-high box holds a `height: 50%; aspect-ratio: 1` block: 100
    // high, so 100 wide, so its paragraph's `margin-top: 10%` is 10. The
    // prediction used the body's 400px height (→ 200 wide, 20) and pushed
    // the subtree down (Codex review on PR #5).
    let styled = styled_root(
        r#"<html><body><div class="box"><div class="sq"><p>x</p></div></div><i class="abs"></i></body></html>"#,
        r#"
                body { margin: 0; height: 400px; }
                .box { height: 200px; }
                .sq { height: 50%; aspect-ratio: 1; }
                p { margin: 10% 0 0; }
                .abs { position: absolute; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let boxed = &layout.children[0].children[0];
    let sq = &boxed.children[0];
    let p = &sq.children[0];
    assert_eq!(sq.dimensions.content.width, 100.0);
    assert_eq!(boxed.dimensions.content.y, 10.0);
    assert_eq!(p.dimensions.content.y, 10.0);
}
