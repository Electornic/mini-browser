use super::*;

#[test]
fn position_relative_offsets_box_without_shifting_siblings() {
    // The relative box visually moves by (left, top), but the next sibling
    // still starts where the relative box would have ended in normal flow.
    let styled = styled_root(
        r#"<div id="root"><div class="shifted"></div><div class="next"></div></div>"#,
        r#"
                #root { width: 300px; }
                .shifted {
                    position: relative;
                    left: 20px;
                    top: 30px;
                    height: 40px;
                }
                .next { height: 25px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let shifted = &layout.children[0];
    let next = &layout.children[1];

    // Visual position picks up the offset.
    assert_eq!(shifted.dimensions.content.x, 20.0);
    assert_eq!(shifted.dimensions.content.y, 30.0);
    // Sibling still stacks at the unoffset bottom (40px), not 70px.
    assert_eq!(next.dimensions.content.x, 0.0);
    assert_eq!(next.dimensions.content.y, 40.0);
}

#[test]
fn percent_top_uses_height_basis() {
    // Step 3c: a relative box's `top`/`bottom` percentage is of the
    // containing block's *height* (here 200px), not its width (400px).
    let styled = styled_root(
        r#"<div id="root"><div class="top"></div><div class="bottom"></div></div>"#,
        r#"
                #root { width: 400px; height: 200px; }
                .top { position: relative; top: 10%; height: 10px; }
                .bottom { position: relative; bottom: 25%; height: 10px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[0].dimensions.content.y, 20.0);
    // In flow at y = 10, moved up by 25% of 200.
    assert_eq!(layout.children[1].dimensions.content.y, 10.0 - 50.0);
}

#[test]
fn percent_top_with_an_auto_height_parent_is_auto() {
    // An indefinite containing-block height makes the percentage `auto`:
    // no shift, or the other side takes over.
    let styled = styled_root(
        r#"<div id="root"><div class="top"></div><div class="both"></div></div>"#,
        r#"
                #root { width: 400px; }
                .top { position: relative; top: 10%; height: 10px; }
                .both { position: relative; top: 50%; bottom: 4px; height: 10px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[0].dimensions.content.y, 0.0);
    assert_eq!(layout.children[1].dimensions.content.y, 10.0 - 4.0);
}

#[test]
fn position_relative_propagates_offset_to_descendants() {
    // Children should visually shift by the same amount as the relative
    // ancestor: their on-screen rects are computed by translating the whole
    // subtree, not by re-laying out the children.
    let styled = styled_root(
        r#"<div id="root"><div class="outer"><div class="inner"></div></div></div>"#,
        r#"
                #root { width: 300px; }
                .outer {
                    position: relative;
                    left: 15px;
                    top: 25px;
                    height: 80px;
                }
                .inner { height: 30px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let outer = &layout.children[0];
    let inner = &outer.children[0];

    assert_eq!(outer.dimensions.content.x, 15.0);
    assert_eq!(outer.dimensions.content.y, 25.0);
    // Inner sits flush inside the outer's content box, then shares the shift.
    assert_eq!(inner.dimensions.content.x, 15.0);
    assert_eq!(inner.dimensions.content.y, 25.0);
}

#[test]
fn position_relative_with_right_and_bottom_uses_negative_offset() {
    // `right`/`bottom` push the box away from those edges, which is just a
    // negative shift along the normal-flow axes for a relative element.
    let styled = styled_root(
        r#"<div id="root"><div class="floater"></div><div class="after"></div></div>"#,
        r#"
                #root { width: 300px; }
                .floater {
                    position: relative;
                    right: 10px;
                    bottom: 5px;
                    height: 20px;
                }
                .after { height: 15px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let floater = &layout.children[0];
    let after = &layout.children[1];

    // right: 10 → dx = -10, bottom: 5 → dy = -5.
    assert_eq!(floater.dimensions.content.x, -10.0);
    assert_eq!(floater.dimensions.content.y, -5.0);
    // Sibling cursor ignores the shift; flow continues at unoffset bottom.
    assert_eq!(after.dimensions.content.y, 20.0);
}

#[test]
fn position_relative_left_wins_over_right() {
    // CSS spec for LTR: when both `left` and `right` are set on a relative
    // box, `left` wins and `right` is ignored.
    let styled = styled_root(
        r#"<div id="root"><div class="box"></div></div>"#,
        r#"
                #root { width: 300px; }
                .box {
                    position: relative;
                    left: 12px;
                    right: 50px;
                    height: 10px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let shifted = &layout.children[0];

    assert_eq!(shifted.dimensions.content.x, 12.0);
}

#[test]
fn position_relative_works_on_inline_block() {
    // Relative shift should compose on top of inline-block placement so the
    // chip moves visually but does not change where the next chip sits.
    let styled = styled_root(
        r#"<div id="row"><span class="chip"></span><span class="chip shifted"></span><span class="chip"></span></div>"#,
        r#"
                #row { width: 400px; }
                .chip {
                    display: inline-block;
                    width: 60px;
                    height: 20px;
                }
                .shifted {
                    position: relative;
                    left: 100px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let first = &layout.children[0];
    let middle = &layout.children[1];
    let third = &layout.children[2];

    // First sits at the left edge.
    assert_eq!(first.dimensions.content.x, 0.0);
    // Middle would be at 60, then shifts +100 visually.
    assert_eq!(middle.dimensions.content.x, 160.0);
    // Third sits at 120 — the inline cursor advanced as if middle were unshifted.
    assert_eq!(third.dimensions.content.x, 120.0);
}

#[test]
fn position_relative_resolves_percent_offsets_against_parent_width() {
    // `left` % is of the containing block's width; `top` % of its height
    // (step 3c — this test used to pin the old width-for-both shortcut).
    let styled = styled_root(
        r#"<div id="root"><div class="box"></div></div>"#,
        r#"
                #root { width: 200px; height: 100px; }
                .box {
                    position: relative;
                    left: 25%;
                    top: 10%;
                    height: 10px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let shifted = &layout.children[0];

    // 25% of 200px = 50px, 10% of 100px = 10px.
    assert_eq!(shifted.dimensions.content.x, 50.0);
    assert_eq!(shifted.dimensions.content.y, 10.0);
}

#[test]
fn position_relative_zero_offsets_keep_box_in_place() {
    // `position: relative` with no offsets is a no-op for layout (the only
    // visible effect is becoming a containing block for absolutes, which we
    // do not yet support). The box should land exactly where a static box
    // would.
    let styled = styled_root(
        r#"<div id="root"><div class="box"></div></div>"#,
        r#"
                #root { width: 200px; }
                .box {
                    position: relative;
                    height: 30px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let shifted = &layout.children[0];

    assert_eq!(shifted.dimensions.content.x, 0.0);
    assert_eq!(shifted.dimensions.content.y, 0.0);
}

#[test]
fn position_absolute_is_removed_from_in_flow_cursor() {
    // Sibling after the absolute box should layout where the absolute
    // would have been, since absolutes do not advance the block cursor.
    let styled = styled_root(
        r#"<div id="root"><div class="spacer"></div><div class="abs"></div><div class="next"></div></div>"#,
        r#"
                #root { width: 400px; }
                .spacer { height: 30px; }
                .abs {
                    position: absolute;
                    width: 100px;
                    height: 50px;
                }
                .next { height: 25px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let abs = &layout.children[1];
    let next = &layout.children[2];

    // With no offsets, the absolute keeps its static position (under spacer).
    assert_eq!(abs.dimensions.content.y, 30.0);
    // .next sits flush below .spacer, ignoring the absolute box.
    assert_eq!(next.dimensions.content.y, 30.0);
}

#[test]
fn position_absolute_uses_initial_containing_block_when_no_positioned_ancestor() {
    // Without a positioned ancestor, the containing block is the viewport
    // (origin 0,0). top/left land the outer edge there.
    let styled = styled_root(
        r#"<div id="root"><div class="abs"></div></div>"#,
        r#"
                #root { width: 400px; }
                .abs {
                    position: absolute;
                    left: 50px;
                    top: 80px;
                    width: 100px;
                    height: 30px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let abs = &layout.children[0];

    assert_eq!(abs.dimensions.content.x, 50.0);
    assert_eq!(abs.dimensions.content.y, 80.0);
}

#[test]
fn position_absolute_resolves_against_nearest_positioned_ancestor_padding_box() {
    // The .container is `position: relative` so it becomes the CB. The
    // CB is its padding box, so left/top land relative to that — including
    // its own padding offset on the inside.
    let styled = styled_root(
        r#"<div id="root"><div class="container"><div class="abs"></div></div></div>"#,
        r#"
                #root { width: 400px; }
                .container {
                    position: relative;
                    margin-top: 100px;
                    padding-left: 20px;
                    padding-top: 20px;
                    padding-right: 20px;
                    padding-bottom: 20px;
                    height: 200px;
                }
                .abs {
                    position: absolute;
                    left: 30px;
                    top: 40px;
                    width: 50px;
                    height: 25px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let container = &layout.children[0];
    let abs = &container.children[0];

    // .container starts at margin-top 100. CB origin = padding-box top-left
    // = (0, 100). Offsets land outer edge at (30, 140).
    assert_eq!(abs.dimensions.content.x, 30.0);
    assert_eq!(abs.dimensions.content.y, 140.0);
}

#[test]
fn position_absolute_right_and_bottom_pin_to_far_edges_of_cb() {
    // right/bottom anchor the OUTER far edges to (cb.right - right) and
    // (cb.bottom - bottom). Outer width/height get subtracted so the box
    // sits inside the cb, not flush against the edge.
    let styled = styled_root(
        r#"<div id="root"><div class="container"><div class="abs"></div></div></div>"#,
        r#"
                #root { width: 400px; }
                .container {
                    position: relative;
                    width: 200px;
                    height: 100px;
                }
                .abs {
                    position: absolute;
                    right: 10px;
                    bottom: 20px;
                    width: 30px;
                    height: 25px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let container = &layout.children[0];
    let abs = &container.children[0];

    // CB = (0, 0, 200, 100). x = 200 - 10 - 30 = 160. y = 100 - 20 - 25 = 55.
    assert_eq!(abs.dimensions.content.x, 160.0);
    assert_eq!(abs.dimensions.content.y, 55.0);
}

#[test]
fn position_absolute_keeps_static_position_when_no_offsets_set() {
    // Auto on every offset means the absolute box stays where it would
    // have been laid out in normal flow — useful as a containing block
    // marker without actually moving the box.
    let styled = styled_root(
        r#"<div id="root"><div class="spacer"></div><div class="abs"></div></div>"#,
        r#"
                #root { width: 400px; }
                .spacer { height: 75px; }
                .abs {
                    position: absolute;
                    width: 100px;
                    height: 30px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let abs = &layout.children[1];

    // Static position lands directly below the 75px spacer.
    assert_eq!(abs.dimensions.content.x, 0.0);
    assert_eq!(abs.dimensions.content.y, 75.0);
}

#[test]
fn position_absolute_resolves_percent_against_cb_dimensions() {
    // Percent left/right resolves against cb width, top/bottom against cb
    // height — unlike most other percent properties in our toy that share
    // the width base.
    let styled = styled_root(
        r#"<div id="root"><div class="container"><div class="abs"></div></div></div>"#,
        r#"
                #root { width: 400px; }
                .container {
                    position: relative;
                    width: 200px;
                    height: 100px;
                }
                .abs {
                    position: absolute;
                    left: 25%;
                    top: 50%;
                    width: 30px;
                    height: 20px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let container = &layout.children[0];
    let abs = &container.children[0];

    // 25% of 200 = 50, 50% of 100 = 50.
    assert_eq!(abs.dimensions.content.x, 50.0);
    assert_eq!(abs.dimensions.content.y, 50.0);
}

#[test]
fn nested_absolute_compounds_through_each_containing_block() {
    // Inner absolute resolves against outer's padding box, then outer's
    // own offsets shift the whole subtree (including inner) by another
    // delta. Both shifts compose in the natural top-down order.
    let styled = styled_root(
        r#"<div id="root"><div class="outer"><div class="inner"></div></div></div>"#,
        r#"
                #root { width: 400px; }
                .outer {
                    position: absolute;
                    left: 50px;
                    top: 100px;
                    width: 200px;
                    height: 150px;
                }
                .inner {
                    position: absolute;
                    left: 20px;
                    top: 30px;
                    width: 30px;
                    height: 20px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let outer = &layout.children[0];
    let inner = &outer.children[0];

    // Inner gets shifted to (20, 30) within outer's CB (originally at 0,0),
    // then outer's own (50, 100) shift carries inner along.
    assert_eq!(outer.dimensions.content.x, 50.0);
    assert_eq!(outer.dimensions.content.y, 100.0);
    assert_eq!(inner.dimensions.content.x, 70.0);
    assert_eq!(inner.dimensions.content.y, 130.0);
}

#[test]
fn position_absolute_inside_inline_flow_does_not_break_lines() {
    // An absolute child inside an inline parent must not contribute to
    // line packing — three normal chips should still fit on one line of
    // a 200px row even with an absolute chip mixed in between.
    let styled = styled_root(
        r#"<div id="row"><span class="chip"></span><span class="chip abs"></span><span class="chip"></span><span class="chip"></span></div>"#,
        r#"
                #row { width: 200px; position: relative; height: 50px; }
                .chip {
                    display: inline-block;
                    width: 60px;
                    height: 20px;
                }
                .abs {
                    position: absolute;
                    top: 5px;
                    left: 5px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    // Children in the order of the document, the absolute one among them.
    let chip0 = &layout.children[0];
    let abs = &layout.children[1];
    let chip1 = &layout.children[2];
    let chip2 = &layout.children[3];

    // Three in-flow chips occupy 0, 60, 120 on the same line.
    assert_eq!(chip0.dimensions.content.x, 0.0);
    assert_eq!(chip0.dimensions.content.y, 0.0);
    assert_eq!(chip1.dimensions.content.x, 60.0);
    assert_eq!(chip1.dimensions.content.y, 0.0);
    assert_eq!(chip2.dimensions.content.x, 120.0);
    assert_eq!(chip2.dimensions.content.y, 0.0);
    // Absolute chip lands at #row's CB origin + (5, 5).
    assert_eq!(abs.dimensions.content.x, 5.0);
    assert_eq!(abs.dimensions.content.y, 5.0);
}

#[test]
fn phrasing_tags_keep_their_parent_in_inline_flow() {
    // The HN nav bar packs `<b><a>Hacker News</a></b>` next to plain
    // `<a>new</a>` and pipe-separated text inside one `<span>`. With a
    // narrow inline whitelist, `<b>` would be classified as block and
    // flip the span into block flow, stacking every link on its own
    // row — exactly the visual regression that motivated widening the
    // whitelist. The assertion here is that every visible child of
    // the span shares the same y coordinate (one line) on a wide
    // viewport. The toy HTML parser drops pure-whitespace text
    // between elements, so the four element siblings sit directly
    // next to each other in the child vector; a fifth text-bearing
    // sibling proves text rides the same line too.
    let styled = styled_root(
        r#"<span><b>One</b><em>Two</em><a>Three</a><strong>Four</strong>tail</span>"#,
        r#""#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children.len(), 5);
    let line_y = layout.children[0].dimensions.content.y;
    for child in &layout.children {
        assert_eq!(
            child.dimensions.content.y, line_y,
            "every inline child must sit on the same line"
        );
    }
    // Failure mode pre-fix would have second child at line_y +
    // line_height (vertical stacking). After the fix the children
    // are packed left-to-right, so each sibling's x advances over
    // the previous one's width.
    for window in layout.children.windows(2) {
        assert!(
            window[1].dimensions.content.x > window[0].dimensions.content.x,
            "siblings must advance horizontally, not stack vertically"
        );
    }
}

#[test]
fn position_fixed_is_removed_from_in_flow_cursor() {
    // Same out-of-flow semantics as absolute: a fixed sibling should not
    // shift the next in-flow box down.
    let styled = styled_root(
        r#"<div id="root"><div class="spacer"></div><div class="fix"></div><div class="next"></div></div>"#,
        r#"
                #root { width: 400px; }
                .spacer { height: 30px; }
                .fix {
                    position: fixed;
                    width: 100px;
                    height: 50px;
                }
                .next { height: 25px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let next = &layout.children[2];

    assert_eq!(next.dimensions.content.y, 30.0);
}

#[test]
fn position_fixed_ignores_positioned_ancestor_and_uses_viewport() {
    // Even with a `position: relative` container that would normally be the
    // CB for an absolute descendant, fixed boxes resolve against the
    // viewport (initial CB).
    let styled = styled_root(
        r#"<div id="root"><div class="container"><div class="fix"></div></div></div>"#,
        r#"
                #root { width: 400px; }
                .container {
                    position: relative;
                    margin-top: 100px;
                    padding-left: 30px;
                    padding-top: 30px;
                    padding-right: 30px;
                    padding-bottom: 30px;
                    height: 200px;
                }
                .fix {
                    position: fixed;
                    left: 50px;
                    top: 80px;
                    width: 100px;
                    height: 30px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let container = &layout.children[0];
    let fix = &container.children[0];

    // If this were `position: absolute`, the CB would be the container's
    // padding box at (0, 100), placing the box at (50, 180). Fixed lands
    // at the viewport origin instead: (50, 80).
    assert_eq!(fix.dimensions.content.x, 50.0);
    assert_eq!(fix.dimensions.content.y, 80.0);
}

#[test]
fn position_fixed_resolves_percent_against_viewport_size() {
    // Initial CB width is the viewport width passed to layout_tree; height
    // falls back to the laid-out root's outer height. Setting an explicit
    // height on the root pins both axes to known values.
    let styled = styled_root(
        r#"<div id="root"><div class="fix"></div></div>"#,
        r#"
                #root { width: 400px; height: 600px; }
                .fix {
                    position: fixed;
                    left: 25%;
                    top: 50%;
                    width: 30px;
                    height: 20px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let fix = &layout.children[0];

    // 25% of 800 viewport width = 200. 50% of 600 root outer height = 300.
    assert_eq!(fix.dimensions.content.x, 200.0);
    assert_eq!(fix.dimensions.content.y, 300.0);
}

#[test]
fn a_fixed_box_stays_in_its_place_when_what_it_is_in_moves() {
    // The box around it goes to the right edge, and it stays at the left one
    // of the window.
    for around in ["absolute", "fixed"] {
        let styled = styled_root(
            r#"<div id="root"><div class="menu"><div class="fix"></div><p></p></div></div>"#,
            &format!(
                "#root {{ width: 400px }} .menu {{ position: {around}; right: 4px; top: 90px; width: 50px }} \
                 .fix {{ position: fixed; left: 0; width: 20px; height: 20px }} p {{ height: 10px; margin: 0 }}"
            ),
        );
        let layout = layout_tree(&styled, 400.0);
        let menu = &layout.children[0];
        let (fix, p) = (&menu.children[0], &menu.children[1]);
        assert_eq!(p.dimensions.content.x, 346.0, "{around}");
        assert_eq!(fix.dimensions.content.x, 0.0, "{around}");
        // It says no `top`: where it would be in the flow.
        assert_eq!(fix.dimensions.content.y, 90.0, "{around}");
    }
}

#[test]
fn what_a_box_that_is_not_there_says_changes_nothing() {
    let heights = |hidden: &str| {
        let styled = styled_root(
            &format!(
                r#"<div id="root"><p style="display: none; {hidden}"></p><div class="odd"> <p></p></div></div>"#
            ),
            "#root { width: 400px } .odd > p { padding: 3px } .odd { height: 50% }",
        );
        let layout = layout_tree(&styled, 400.0);
        let boxes = [
            &layout,
            &layout.children[0],
            &layout.children[0].children[0],
        ];
        boxes.map(|b| (b.dimensions.content.y, b.dimensions.content.height))
    };
    for hidden in [
        "float: left",
        "position: absolute",
        "clear: both",
        "width: calc(50% - 1px)",
    ] {
        assert_eq!(heights(hidden), heights(""), "{hidden}");
    }
}
