use super::*;

#[test]
fn flex_container_box_type_is_flex_node() {
    // The container itself becomes a FlexNode so render/hit-test code can
    // tell it apart from a plain block. Children stay as BlockNodes — only
    // the container changes box_type.
    let styled = styled_root(
        r#"<div id="row"><div class="item"></div></div>"#,
        r#"
                #row { display: flex; width: 400px; }
                .item { width: 100px; height: 50px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert!(matches!(
        layout.box_type,
        super::super::BoxType::FlexNode(_)
    ));
    assert!(matches!(
        layout.children[0].box_type,
        super::super::BoxType::BlockNode(_)
    ));
}

#[test]
fn native_flex_row_with_inline_content_block_children_does_not_squash_to_zero() {
    // HN/Haskell-blog-style nav: a flex row containing children that
    // each hold inline text. Forcing `display: block` on the children
    // pushes the parent through the *native* taffy flex path (it would
    // otherwise route through the boundary path because all children
    // are inline-displayed by default). The block children themselves
    // become boundary leaves because their content is inline.
    //
    // Before 5.4 the MinContent probe in `measure_boundary` ran the
    // legacy block algorithm at `parent_width = 0`, which collapsed
    // the inline shrink-to-fit width to 0. taffy then saw items with
    // zero min-content size and could legally shrink them all the way
    // down — the whole nav collapsed.
    //
    // After 5.4 the measure callback returns the legacy box width even
    // for the MinContent probe (using a finite non-zero width that
    // mirrors the unconstrained natural-text size), so taffy refuses
    // to shrink each item below its content and the row stays visible.
    let styled = styled_root(
        r#"<header id="nav"><a class="link">Posts</a><a class="link">Categories</a><a class="link">About</a><a class="link">Search</a></header>"#,
        r#"
                #nav { display: flex; }
                .link { display: block; font-size: 16px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(
        layout.children.len(),
        4,
        "all four nav items should survive flex sizing"
    );
    for (i, child) in layout.children.iter().enumerate() {
        assert!(
            child.dimensions.content.width > 0.0,
            "child {i} squashed to zero width — got {}",
            child.dimensions.content.width
        );
        assert!(
            child.dimensions.content.height > 0.0,
            "child {i} squashed to zero height — got {}",
            child.dimensions.content.height
        );
    }
    let first = &layout.children[0];
    let second = &layout.children[1];
    let first_right = first.dimensions.content.x + first.dimensions.content.width;
    assert!(
        second.dimensions.content.x >= first_right,
        "second item should sit to the right of the first, got x={} after right={}",
        second.dimensions.content.x,
        first_right
    );
}

#[test]
fn native_flex_row_with_nested_inline_children_keeps_natural_widths() {
    // Closer to real-world nav: each flex item is itself an `<a>`
    // wrapping nested inline spans, and the link is forced to
    // `display: block` so the container goes through the native taffy
    // flex path. The nested structure exercises the inline-flow branch
    // of `measure_boundary` more thoroughly than a single text child.
    let styled = styled_root(
        r#"<header id="nav"><a class="link"><span>Posts</span></a><a class="link"><span>Categories</span></a></header>"#,
        r#"
                #nav { display: flex; }
                .link { display: block; font-size: 16px; padding: 4px 8px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    for child in layout.children.iter() {
        assert!(
            child.dimensions.content.width > 0.0,
            "nested-inline link child squashed: got width {}",
            child.dimensions.content.width
        );
    }
}

#[test]
fn native_flex_row_with_padded_inline_block_children_preserves_widths() {
    // Some pages render nav links as inline-block with padding. Forcing
    // a native flex row over inline-block children stresses the
    // boundary measure path because inline-block items also flow
    // through `layout_inline_block_node` shrink-to-fit, where a
    // parent_width of 0 used to collapse the natural text size.
    let styled = styled_root(
        r#"<header id="nav"><a class="link">Posts</a><a class="link">Categories</a><div></div></header>"#,
        r#"
                #nav { display: flex; }
                .link { display: inline-block; padding: 6px 12px; font-size: 16px; }
                div { width: 1px; height: 1px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    // Two link items + the spacer div.
    assert_eq!(layout.children.len(), 3);
    for (i, child) in layout.children.iter().take(2).enumerate() {
        assert!(
            child.dimensions.content.width > 0.0,
            "inline-block link {i} squashed: got width {}",
            child.dimensions.content.width
        );
    }
}

#[test]
fn flex_row_lays_children_horizontally_at_flex_start() {
    // Three explicit-width items in a flex row should sit shoulder-to-shoulder
    // starting at the container's content_x, not stacked vertically.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div><div class="c"></div></div>"#,
        r#"
                #row { display: flex; width: 400px; }
                .a { width: 60px; height: 40px; }
                .b { width: 80px; height: 30px; }
                .c { width: 100px; height: 50px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];
    let c = &layout.children[2];

    assert_eq!(a.dimensions.content.x, 0.0);
    assert_eq!(b.dimensions.content.x, 60.0);
    assert_eq!(c.dimensions.content.x, 140.0);
    // All sit on the same baseline (commit 1 has no align-items, so they
    // all start at content_y = 0).
    assert_eq!(a.dimensions.content.y, 0.0);
    assert_eq!(b.dimensions.content.y, 0.0);
    assert_eq!(c.dimensions.content.y, 0.0);
    // Container's auto height = tallest child outer height = 50.
    assert_eq!(layout.dimensions.content.height, 50.0);
}

#[test]
fn flex_direction_column_stacks_children_vertically() {
    // With flex-direction: column the main axis flips to y. Items still
    // pack at flex-start by default, so they stack at increasing content_y
    // and share content_x. Container's auto height becomes the cumulative
    // main-axis size (sum of children), not the max.
    let styled = styled_root(
        r#"<div id="col"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #col { display: flex; flex-direction: column; width: 200px; }
                .a { width: 80px; height: 30px; }
                .b { width: 60px; height: 40px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    assert_eq!(a.dimensions.content.x, 0.0);
    assert_eq!(b.dimensions.content.x, 0.0);
    assert_eq!(a.dimensions.content.y, 0.0);
    assert_eq!(b.dimensions.content.y, 30.0);
    // Auto height in column flow = sum of children outer heights = 70.
    assert_eq!(layout.dimensions.content.height, 70.0);
}

#[test]
fn justify_content_center_offsets_items_by_half_leftover() {
    // 3 items totaling 180px in a 400px row → 220px leftover. center
    // pushes the start of the run by half (110px) so the cluster sits
    // centered; items remain shoulder-to-shoulder within the cluster.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div><div class="c"></div></div>"#,
        r#"
                #row { display: flex; justify-content: center; width: 400px; }
                .a { width: 60px; height: 20px; }
                .b { width: 60px; height: 20px; }
                .c { width: 60px; height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[0].dimensions.content.x, 110.0);
    assert_eq!(layout.children[1].dimensions.content.x, 170.0);
    assert_eq!(layout.children[2].dimensions.content.x, 230.0);
}

#[test]
fn justify_content_flex_end_pins_run_to_main_axis_end() {
    // 100 + 80 + 60 = 240 used; 400 - 240 = 160 leftover all up front so
    // the run ends at the container's right edge.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div><div class="c"></div></div>"#,
        r#"
                #row { display: flex; justify-content: flex-end; width: 400px; }
                .a { width: 100px; height: 20px; }
                .b { width: 80px; height: 20px; }
                .c { width: 60px; height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[0].dimensions.content.x, 160.0);
    assert_eq!(layout.children[1].dimensions.content.x, 260.0);
    assert_eq!(layout.children[2].dimensions.content.x, 340.0);
}

#[test]
fn justify_content_space_between_distributes_leftover_into_n_minus_1_gaps() {
    // 3 items × 60px = 180 used; 400 - 180 = 220 leftover; n-1 = 2 gaps;
    // each gap = 110. First item pinned to start, last to end.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div><div class="c"></div></div>"#,
        r#"
                #row { display: flex; justify-content: space-between; width: 400px; }
                .a { width: 60px; height: 20px; }
                .b { width: 60px; height: 20px; }
                .c { width: 60px; height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[0].dimensions.content.x, 0.0);
    assert_eq!(layout.children[1].dimensions.content.x, 170.0);
    assert_eq!(layout.children[2].dimensions.content.x, 340.0);
}

#[test]
fn justify_content_center_works_in_column_direction_with_explicit_height() {
    // Column flex needs an explicit container height for justify-content
    // to mean anything — without it, container height = total used and
    // there is no leftover to distribute. With height: 200 and total = 100,
    // leftover = 100, center offsets the run by 50.
    let styled = styled_root(
        r#"<div id="col"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #col {
                    display: flex;
                    flex-direction: column;
                    justify-content: center;
                    width: 200px;
                    height: 200px;
                }
                .a { width: 50px; height: 40px; }
                .b { width: 50px; height: 60px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(layout.children[0].dimensions.content.y, 50.0);
    assert_eq!(layout.children[1].dimensions.content.y, 90.0);
}

#[test]
fn align_items_default_stretches_items_to_container_cross_size() {
    // align-items defaults to stretch. The shorter item (height: 20) grows
    // to match the container's cross size. Container has explicit height
    // 100, so both items end up at outer_height = 100.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #row { display: flex; width: 400px; height: 100px; }
                .a { width: 60px; }
                .b { width: 60px; height: 40px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    // Item .a has no explicit height → stretched to fill 100.
    assert_eq!(a.dimensions.content.height, 100.0);
    // Item .b had explicit height 40 → stretch leaves it alone.
    assert_eq!(b.dimensions.content.height, 40.0);
    // Both items align at content_y = 0 (stretch and flex-start both pin
    // the cross-start to the container start).
    assert_eq!(a.dimensions.content.y, 0.0);
    assert_eq!(b.dimensions.content.y, 0.0);
}

#[test]
fn align_items_center_offsets_each_item_by_half_cross_leftover() {
    // Items have different heights (40, 60). Container height = 100.
    // center: each item shifts down by (100 - item_height) / 2.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #row {
                    display: flex;
                    align-items: center;
                    width: 400px;
                    height: 100px;
                }
                .a { width: 60px; height: 40px; }
                .b { width: 60px; height: 60px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    assert_eq!(a.dimensions.content.y, 30.0);
    assert_eq!(b.dimensions.content.y, 20.0);
    // Heights stay as declared (no stretch when align is not stretch).
    assert_eq!(a.dimensions.content.height, 40.0);
    assert_eq!(b.dimensions.content.height, 60.0);
}

#[test]
fn align_items_flex_end_pins_each_item_to_cross_end() {
    // Each item shifts down by (container_cross - item_cross), so both
    // bottoms land at the container's content-bottom (y = 100).
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #row {
                    display: flex;
                    align-items: flex-end;
                    width: 400px;
                    height: 100px;
                }
                .a { width: 60px; height: 40px; }
                .b { width: 60px; height: 60px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    assert_eq!(a.dimensions.content.y, 60.0);
    assert_eq!(b.dimensions.content.y, 40.0);
}

#[test]
fn align_items_flex_start_keeps_items_at_cross_origin() {
    // flex-start matches the original commit-1 behavior: items pinned to
    // the cross-start regardless of size differences. Crucially this
    // disables the default stretch, so the shorter item keeps its natural
    // (zero) height.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #row {
                    display: flex;
                    align-items: flex-start;
                    width: 400px;
                    height: 100px;
                }
                .a { width: 60px; }
                .b { width: 60px; height: 60px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    assert_eq!(a.dimensions.content.y, 0.0);
    assert_eq!(b.dimensions.content.y, 0.0);
    // No stretch — .a's auto height stays 0 (no children, no font-size
    // intrinsic on a div).
    assert_eq!(a.dimensions.content.height, 0.0);
}

#[test]
fn align_items_stretch_grows_cross_axis_in_column_direction() {
    // In column flow, cross axis = width. Stretch grows items without an
    // explicit width to fill the container's content width (200).
    let styled = styled_root(
        r#"<div id="col"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #col { display: flex; flex-direction: column; width: 200px; }
                .a { height: 30px; }
                .b { width: 80px; height: 30px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    // Item .a stretches across the cross axis to 200; .b's explicit width
    // wins.
    assert_eq!(a.dimensions.content.width, 200.0);
    assert_eq!(b.dimensions.content.width, 80.0);
}

#[test]
fn flex_grow_distributes_positive_free_space_proportionally() {
    // Container = 400px. Two items at 50px each → 100px used, 300px free.
    // .a has flex-grow: 1, .b has flex-grow: 2 → split 100 : 200, so
    // .a outer becomes 50+100 = 150, .b outer becomes 50+200 = 250.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #row { display: flex; width: 400px; }
                .a { width: 50px; height: 30px; flex-grow: 1; }
                .b { width: 50px; height: 30px; flex-grow: 2; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    assert_eq!(a.dimensions.content.width, 150.0);
    assert_eq!(b.dimensions.content.width, 250.0);
    // After grow, items pack shoulder-to-shoulder again from the start.
    assert_eq!(a.dimensions.content.x, 0.0);
    assert_eq!(b.dimensions.content.x, 150.0);
}

#[test]
fn flex_grow_zero_keeps_item_at_basis() {
    // Default flex-grow is 0, so an item without an explicit flex-grow
    // should not absorb any of the 300px free space — only .b grows.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #row { display: flex; width: 400px; }
                .a { width: 50px; height: 30px; }
                .b { width: 50px; height: 30px; flex-grow: 1; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    assert_eq!(a.dimensions.content.width, 50.0);
    assert_eq!(b.dimensions.content.width, 350.0);
}

#[test]
fn flex_shrink_distributes_overflow_weighted_by_basis() {
    // Container = 200px but items demand 300px (3 × 100). Default shrink
    // is 1 for each, total weight = sum(1 × 100) = 300. Each item shrinks
    // by 100 × (100/300) ≈ 33.33 → final width ≈ 66.67.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div><div class="c"></div></div>"#,
        r#"
                #row { display: flex; width: 200px; }
                .a { width: 100px; height: 20px; }
                .b { width: 100px; height: 20px; }
                .c { width: 100px; height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];

    // 100 - (100 * (1*100) / (3*100)) = 100 - 33.333 ≈ 66.67
    let expected = 100.0 - 100.0 / 3.0;
    assert!((a.dimensions.content.width - expected).abs() < 0.01);
}

#[test]
fn flex_shrink_zero_pins_item_to_basis_during_shrink() {
    // flex-shrink: 0 opts out of shrinking. .a stays at 200px and .b
    // absorbs the entire overflow. With container = 250px, .b has
    // basis = 100px and overflow = -50px; .b ends up at 100 - 50 = 50.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #row { display: flex; width: 250px; }
                .a { width: 200px; height: 20px; flex-shrink: 0; }
                .b { width: 100px; height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    assert_eq!(a.dimensions.content.width, 200.0);
    assert_eq!(b.dimensions.content.width, 50.0);
}

#[test]
fn flex_basis_overrides_explicit_width() {
    // CSS spec: flex-basis takes precedence over width on flex items. With
    // basis = 80, the item starts at 80 regardless of width = 200, so
    // free space = 400 - (80 + 50) = 270 and grow:1 makes .a = 80+270=350.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #row { display: flex; width: 400px; }
                .a { width: 200px; height: 20px; flex-basis: 80px; flex-grow: 1; }
                .b { width: 50px; height: 20px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    assert_eq!(a.dimensions.content.width, 350.0);
    assert_eq!(b.dimensions.content.width, 50.0);
}

#[test]
fn flex_shorthand_one_number_sets_grow_only() {
    // `flex: 2` = `2 1 0%` (step 1b — the basis used to stay unset,
    // i.e. the 50px width): all 400px are free space, split 2:1.
    let styled = styled_root(
        r#"<div id="row"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #row { display: flex; width: 400px; }
                .a { width: 50px; height: 20px; flex: 2; }
                .b { width: 50px; height: 20px; flex: 1; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    assert!((a.dimensions.content.width - 800.0 / 3.0).abs() < 0.01);
    assert!((b.dimensions.content.width - 400.0 / 3.0).abs() < 0.01);
}

#[test]
fn flex_grow_works_in_column_direction_with_explicit_height() {
    // Column flex needs an explicit container height for grow to find any
    // free space. Container height = 200, items use 60 total → 140 free,
    // split equally between two flex-grow:1 items → +70 each.
    let styled = styled_root(
        r#"<div id="col"><div class="a"></div><div class="b"></div></div>"#,
        r#"
                #col {
                    display: flex;
                    flex-direction: column;
                    width: 200px;
                    height: 200px;
                }
                .a { width: 50px; height: 30px; flex-grow: 1; }
                .b { width: 50px; height: 30px; flex-grow: 1; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let a = &layout.children[0];
    let b = &layout.children[1];

    assert_eq!(a.dimensions.content.height, 100.0);
    assert_eq!(b.dimensions.content.height, 100.0);
    assert_eq!(a.dimensions.content.y, 0.0);
    assert_eq!(b.dimensions.content.y, 100.0);
}

/// Compat round 6 3d: a flex item laid out by the legacy block algorithm
/// (a taffy boundary leaf) with its own `width` takes the width taffy
/// resolved — grown, or from a percentage — not the declared one
/// (it kept `width: 100px` while taffy placed it 300 wide: 5차 4c, github
/// and korea-kr). A content-box item with padding keeps its padding
/// outside the width, as before (`ResizeObserver` test in mb-agent).
/// (Shrinking is out of 3d: such a leaf's min-content probe reports its
/// declared width, so taffy's automatic minimum keeps it from shrinking.)
#[test]
fn a_boundary_leaf_with_a_width_takes_the_flex_resolved_width() {
    let border_box = |b: &LayoutBox| {
        let d = &b.dimensions;
        d.content.width + d.padding.left + d.padding.right + d.border.left + d.border.right
    };
    let layout = page(
        r#"<div style="display:flex; width:400px"><div class="a" style="width:100px; flex-grow:1; padding:0 10px; box-sizing:border-box">a</div><div class="b" style="width:100px">b</div></div>
           <div style="display:flex; width:400px"><div class="e" style="width:25%; flex-grow:1">e</div><div class="f" style="width:100px">f</div></div>"#,
        "",
        (800.0, 600.0),
    );
    let a = by_class(&layout, "a");
    assert_eq!(border_box(a), 300.0);
    assert_eq!(a.dimensions.content.width, 280.0);
    assert_eq!(border_box(by_class(&layout, "b")), 100.0);
    assert_eq!(border_box(by_class(&layout, "e")), 300.0);
    // The next item starts after the grown one.
    let b = by_class(&layout, "b");
    let a_left = a.dimensions.content.x - a.dimensions.padding.left;
    assert_eq!(b.dimensions.content.x - a_left, 300.0);
}

// `width: max-content` / `fit-content` and a wrapping column's max-content
// width (WPT `col-wrap-*`): the keywords used to read as `auto` and fill
// the line, and a column-wrap container measured as its widest item.

#[test]
fn max_content_width_is_the_content_not_the_line() {
    for legacy in ["", LEGACY] {
        for (width, expected) in [
            ("max-content", 60.0),
            ("fit-content", 60.0),
            ("auto", 800.0),
        ] {
            let layout = page(
                &format!(r#"<div class="box"><div class="in"></div></div>{legacy}"#),
                &format!(".box {{ width: {width}; }} .in {{ width: 60px; height: 10px; }}"),
                (800.0, 600.0),
            );
            let content = by_class(&layout, "box").dimensions.content;
            assert_eq!(
                content.width,
                expected,
                "{width} legacy={}",
                !legacy.is_empty()
            );
        }
    }
}

#[test]
fn a_wrapping_column_is_as_wide_as_its_lines_side_by_side() {
    // Two 100px-tall items in a 100px column wrap onto two lines: the
    // max-content width is both lines (50 + 30) plus the 20px column gap,
    // not the widest item.
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="col"><div class="a"></div><div class="b"></div></div>{legacy}"#
            ),
            ".col { display: flex; flex-flow: column wrap; height: 100px; \
                    width: max-content; column-gap: 20px; } \
             .a { width: 50px; flex: 0 0 100px; min-height: 0; } \
             .b { width: 30px; height: 100px; min-height: 0; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "col").dimensions.content;
        assert_eq!(content.width, 100.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn content_keyword_widths_leave_replaced_elements_and_grids_alone() {
    // Codex review on PR #7: a picture keeps its own width (the generic
    // measure saw no children: 0), a grid its tracks (the generic measure
    // summed its items: 100 for 400px of tracks).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<img class="pic" width="60" height="30" style="display: block; width: max-content">
                <div class="grid"><div></div><div></div></div>{legacy}"#
            ),
            ".grid { display: grid; grid-template-columns: 200px 200px; width: max-content; } \
             .grid div { width: 50px; height: 10px; }",
            (800.0, 600.0),
        );
        let legacy = !legacy.is_empty();
        assert_eq!(
            by_class(&layout, "pic").dimensions.content.width,
            60.0,
            "legacy={legacy}"
        );
        assert!(
            by_class(&layout, "grid").dimensions.content.width >= 400.0,
            "legacy={legacy}"
        );
    }
}

#[test]
fn a_wrapping_columns_width_breaks_lines_at_its_clamped_height() {
    // `height: 200px; max-height: 100px`: the layout breaks at 100, so the
    // max-content width must too — two lines, 50 + 30 (Codex review on
    // PR #7; the unclamped 200 gave one line, 50).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="col"><div class="a"></div><div class="b"></div></div>{legacy}"#
            ),
            ".col { display: flex; flex-flow: column wrap; height: 200px; max-height: 100px; \
                    width: max-content; } \
             .a { width: 50px; height: 100px; min-height: 0; } \
             .b { width: 30px; height: 100px; min-height: 0; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "col").dimensions.content;
        assert_eq!(content.width, 80.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_wrapping_columns_width_reads_percentage_bases_against_its_height() {
    // `flex: 0 0 100%` of a 100px column: each item is a line, 50 + 30 —
    // the measure skipped percentage bases and saw one empty line (Codex
    // review on PR #7).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="col"><div class="a"></div><div class="b"></div></div>{legacy}"#
            ),
            ".col { display: flex; flex-flow: column wrap; height: 100px; width: max-content; } \
             .a { width: 50px; flex: 0 0 100%; min-height: 0; } \
             .b { width: 30px; flex: 0 0 100%; min-height: 0; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "col").dimensions.content;
        assert_eq!(content.width, 80.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_reversed_flex_row_keeps_its_direction_with_a_content_keyword_width() {
    // Taffy lays out `row-reverse`; the legacy flex doesn't, so a
    // `width: max-content` container stays native (Codex review on PR #7).
    let layout = page(
        r#"<div class="row"><div class="a"></div><div class="b"></div></div>"#,
        ".row { display: flex; flex-direction: row-reverse; width: max-content; } \
         .a { width: 50px; height: 10px; } .b { width: 30px; height: 10px; }",
        (800.0, 600.0),
    );
    let a = by_class(&layout, "a").dimensions.content.x;
    let b = by_class(&layout, "b").dimensions.content.x;
    assert!(a > b, "a at {a}, b at {b}");
}

#[test]
fn a_wrapping_columns_width_measures_items_as_the_column_lays_them_out() {
    // Codex review on PR #7: an item of two stacked 40px blocks is 80 tall
    // (the inline measure took the taller child, 40), and `height: 100%`
    // items are 100 tall against the column's own height (they measured
    // against the body's auto height, 0). Both make two lines: 50 + 30.
    for (items, css) in [
        (
            r#"<div class="a"><div class="h"></div><div class="h"></div></div><div class="b"></div>"#,
            ".a { width: 50px; min-height: 0; } .h { height: 40px; } \
             .b { width: 30px; height: 40px; min-height: 0; }",
        ),
        (
            r#"<div class="a"></div><div class="b"></div>"#,
            ".a { width: 50px; height: 100%; min-height: 0; } \
             .b { width: 30px; height: 100%; min-height: 0; }",
        ),
    ] {
        for legacy in ["", LEGACY] {
            let layout = page(
                &format!(r#"<div class="col">{items}</div>{legacy}"#),
                &format!(
                    ".col {{ display: flex; flex-flow: column wrap; height: 100px; \
                     width: max-content; }} {css}"
                ),
                (800.0, 600.0),
            );
            let content = by_class(&layout, "col").dimensions.content;
            assert_eq!(content.width, 80.0, "{css} legacy={}", !legacy.is_empty());
        }
    }
}

#[test]
fn a_wrapping_columns_width_reads_percentage_row_gaps_against_its_height() {
    // Codex review on PR #7: `row-gap: 50%` of a 100px column is 50px, so
    // two 40px items make two lines (50 + 30). The measurement ran inside
    // an intrinsic probe and dropped the percentage gap (one line, 50).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="col"><div class="a"></div><div class="b"></div></div>{legacy}"#
            ),
            ".col { display: flex; flex-flow: column wrap; height: 100px; row-gap: 50%; \
             width: max-content; } .a { width: 50px; height: 40px; min-height: 0; } \
             .b { width: 30px; height: 40px; min-height: 0; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "col").dimensions.content;
        assert_eq!(content.width, 80.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_wrapping_columns_width_keeps_percentage_bases_indefinite_under_max_height() {
    // Codex review on PR #7: with only `max-height`, the column's height is
    // indefinite, so `flex: 0 0 0%` falls back to the content (100px) and
    // the two items make two lines (50 + 30) — not 0px items on one line.
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="col"><div class="a"></div><div class="b"></div></div>{legacy}"#
            ),
            ".col { display: flex; flex-flow: column wrap; max-height: 100px; \
             width: max-content; } .a { width: 50px; height: 100px; flex: 0 0 0%; } \
             .b { width: 30px; height: 100px; flex: 0 0 0%; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "col").dimensions.content;
        assert_eq!(content.width, 80.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_max_content_block_measures_a_nested_block_wrapper_as_stacked_lines() {
    // Codex review on PR #7: a wrapper of two stacked 60px blocks is 60
    // wide, not 120 (the inline measure summed its block children).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="parent"><div class="outer"><div><div class="w"></div><div class="w"></div></div></div></div>{legacy}"#
            ),
            ".parent { width: 100px; } .outer { width: max-content; } \
             .w { width: 60px; height: 10px; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "outer").dimensions.content;
        assert_eq!(content.width, 60.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn nested_wrapping_columns_are_measured_once_per_level() {
    // Codex review on PR #7: each column measured its item through both
    // its width and a trial layout, and the item's own measurement did the
    // same one level down — 2^depth item layouts.
    let depth = 12;
    let open = r#"<div class="c">"#.repeat(depth);
    let close = "</div>".repeat(depth);
    for legacy in ["", LEGACY] {
        super::super::flex::COLUMN_WRAP_ITEM_LAYOUTS.with(|c| c.set(0));
        let layout = page(
            &format!(r#"{open}<div class="leaf"></div>{close}{legacy}"#),
            ".c { display: flex; flex-flow: column wrap; height: 100px; width: max-content; } \
             .leaf { width: 30px; height: 40px; }",
            (800.0, 600.0),
        );
        let laid = super::super::flex::COLUMN_WRAP_ITEM_LAYOUTS.with(|c| c.get());
        assert!(
            laid <= 4 * depth,
            "{laid} item layouts for {depth} nested columns, legacy={}",
            !legacy.is_empty()
        );
        assert_eq!(by_class(&layout, "leaf").dimensions.content.width, 30.0);
    }
}

#[test]
fn a_content_keyword_width_row_flex_counts_its_items_flex_bases() {
    // Codex review on PR #7: two `width: 0; flex: 0 0 100px` items make a
    // 200px max-content row (a non-shrinkable item contributes at least
    // its flex base size, css-flexbox §9.9.1) — not the 0 their widths sum.
    for keyword in ["max-content", "fit-content"] {
        for legacy in ["", LEGACY] {
            let layout = page(
                &format!(
                    r#"<div class="row"><div class="i"></div><div class="i"></div></div>{legacy}"#
                ),
                &format!(
                    ".row {{ display: flex; width: {keyword}; }} \
                     .i {{ width: 0; height: 10px; flex: 0 0 100px; }}"
                ),
                (800.0, 600.0),
            );
            let content = by_class(&layout, "row").dimensions.content;
            assert_eq!(
                content.width,
                200.0,
                "{keyword} legacy={}",
                !legacy.is_empty()
            );
        }
    }
}

#[test]
fn a_content_keyword_width_keeps_a_reversed_flex_inside_it_native() {
    // Codex review on PR #7: a `column-reverse` flex inside a max-content
    // block stays a column, last item on top (the legacy flex reads the
    // reverse directions as a forward row).
    let layout = page(
        r#"<div class="outer"><div class="rev"><div class="a"></div><div class="b"></div></div></div>"#,
        ".outer { width: max-content; } \
         .rev { display: flex; flex-direction: column-reverse; width: 50px; } \
         .a, .b { height: 10px; }",
        (800.0, 600.0),
    );
    let a = by_class(&layout, "a").dimensions.content;
    let b = by_class(&layout, "b").dimensions.content;
    assert_eq!((a.x, a.y), (b.x, b.y + 10.0), "a {a:?} b {b:?}");
}

#[test]
fn a_content_keyword_width_keeps_its_subtree_native() {
    // Codex review on PR #7: a keyword-width box used to become a boundary
    // leaf, so everything inside it lost what only taffy lays out — here
    // `justify-content: space-around` (the legacy flex packs at the start).
    // The box now stays native with its measured width.
    let layout = page(
        r#"<div class="outer"><div class="row"><div class="a"></div><div class="b"></div></div></div>"#,
        ".outer { width: max-content; } \
         .row { display: flex; justify-content: space-around; width: 200px; } \
         .a, .b { width: 50px; height: 10px; }",
        (800.0, 600.0),
    );
    assert_eq!(by_class(&layout, "outer").dimensions.content.width, 200.0);
    assert_eq!(by_class(&layout, "a").dimensions.content.x, 25.0);
    assert_eq!(by_class(&layout, "b").dimensions.content.x, 125.0);
}

#[test]
fn a_reversed_columns_content_keyword_width_is_its_widest_item() {
    // Codex review on PR #7: a `column-reverse` flex is a column — its
    // max-content width is its widest item (50), not the sum (80).
    for keyword in ["max-content", "fit-content"] {
        for legacy in ["", LEGACY] {
            let layout = page(
                &format!(
                    r#"<div class="col"><div class="a"></div><div class="b"></div></div>{legacy}"#
                ),
                &format!(
                    ".col {{ display: flex; flex-direction: column-reverse; width: {keyword}; }} \
                     .a {{ width: 50px; height: 10px; }} .b {{ width: 30px; height: 10px; }}"
                ),
                (800.0, 600.0),
            );
            let content = by_class(&layout, "col").dimensions.content;
            assert_eq!(
                content.width,
                50.0,
                "{keyword} legacy={}",
                !legacy.is_empty()
            );
        }
    }
}

#[test]
fn a_native_keyword_width_reads_percentage_heights_against_its_parent() {
    // Codex review on PR #7: the taffy tree measured a keyword-width box
    // against the viewport's height, so `height: 100%` of a 100px parent
    // broke lines at 600 (one column, 50) instead of 100 (two, 80).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="box"><div class="col"><div class="a"></div><div class="b"></div></div></div>{legacy}"#
            ),
            ".box { height: 100px; } \
             .col { display: flex; flex-flow: column wrap; height: 100%; width: max-content; } \
             .a { width: 50px; height: 100px; flex-shrink: 0; } \
             .b { width: 30px; height: 100px; flex-shrink: 0; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "col").dimensions.content;
        assert_eq!(content.width, 80.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_fit_content_flex_item_still_grows() {
    // Codex review on PR #7: `fit-content` became a `max-width` on the
    // taffy side, which stopped `flex-grow` (50 instead of 400).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="row"><div class="item"><div class="c"></div></div></div>{legacy}"#
            ),
            ".row { display: flex; width: 400px; } \
             .item { width: fit-content; flex-grow: 1; } .c { width: 50px; height: 10px; }",
            (800.0, 600.0),
        );
        let item = by_class(&layout, "item").dimensions.content;
        assert_eq!(item.width, 400.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_wrapping_columns_width_reads_flex_bases_in_the_box_sizing_box() {
    // Codex review on PR #7: a `border-box` item's 50px basis is its border
    // box, so two fit one 100px column (50 wide) — not 70px each (80).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="col"><div class="a"></div><div class="b"></div></div>{legacy}"#
            ),
            ".col { display: flex; flex-flow: column wrap; height: 100px; width: max-content; } \
             .a, .b { box-sizing: border-box; padding: 10px 0; flex: 0 0 50px; min-height: 0; } \
             .a { width: 50px; } .b { width: 30px; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "col").dimensions.content;
        assert_eq!(content.width, 50.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_wrapping_columns_width_counts_an_items_automatic_minimum_height() {
    // Codex review on PR #7: `flex: 0 0 0px` items with a 100px child keep
    // a 100px automatic minimum height (`min-height: auto`), so they make
    // two lines (80), not one 0px-item line (50).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="col"><div class="a"><div class="t"></div></div><div class="b"><div class="t"></div></div></div>{legacy}"#
            ),
            ".col { display: flex; flex-flow: column wrap; height: 100px; width: max-content; } \
             .a, .b { flex: 0 0 0px; } .a { width: 50px; } .b { width: 30px; } \
             .t { height: 100px; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "col").dimensions.content;
        assert_eq!(content.width, 80.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_border_box_keyword_width_keeps_its_percentage_padding() {
    // Codex review on PR #7: a border-box `max-content` box with `padding:
    // 0 10%` (80px each side of an 800px parent) keeps its 60px child's
    // width as its content box — 220px border box, not 60.
    let layout = page(
        r#"<div class="box"><div class="w"></div></div>"#,
        ".box { width: max-content; box-sizing: border-box; padding: 0 10%; } \
         .w { width: 60px; height: 10px; }",
        (800.0, 600.0),
    );
    let content = by_class(&layout, "box").dimensions.content;
    assert_eq!(content.width, 60.0);
}

#[test]
fn a_fit_content_box_keeps_its_content_width_under_a_percentage_max_width() {
    // Codex review on PR #7: `width: fit-content; max-width: 100%` fell
    // back to `auto` on the taffy side and filled the 800px parent.
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(r#"<div class="box"><div class="w"></div></div>{legacy}"#),
            ".box { width: fit-content; max-width: 100%; } .w { width: 50px; height: 10px; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "box").dimensions.content;
        assert_eq!(content.width, 50.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_content_keyword_width_flex_row_ignores_white_space_between_items() {
    // Codex review on PR #7: the white space between two 50px items isn't
    // an item, so the max-content row is 100 and `space-between` leaves
    // no gap.
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                "<div class=\"row\">\n  <div class=\"i\"></div>\n  <div class=\"i\"></div>\n</div>{legacy}"
            ),
            ".row { display: flex; width: max-content; justify-content: space-between; } \
             .i { width: 50px; height: 10px; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "row").dimensions.content;
        assert_eq!(content.width, 100.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_content_keyword_width_flex_row_measures_its_items_as_block_flows() {
    // Codex review on PR #7: a flex item is blockified — its two stacked
    // 60px blocks make it 60 wide, not the 120 the inline measure summed.
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="parent"><div class="row"><div class="item"><div class="w"></div><div class="w"></div></div></div></div>{legacy}"#
            ),
            ".parent { width: 100px; } .row { display: flex; width: max-content; } \
             .w { width: 60px; height: 10px; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "row").dimensions.content;
        assert_eq!(content.width, 60.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_fit_content_box_stays_within_its_parent_under_a_large_percentage_max_width() {
    // Codex review on PR #7: `max-width: 200%` is no bound in a 400px
    // parent, so fit-content's other bound — the available space — keeps
    // the box at 400 around a 600px child (it came out 600).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="parent"><div class="box"><div class="w"></div></div></div>{legacy}"#
            ),
            ".parent { width: 400px; } .box { width: fit-content; max-width: 200%; } \
             .w { width: 600px; height: 10px; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "box").dimensions.content;
        assert_eq!(content.width, 400.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_max_content_block_measures_a_nested_column_flex_by_its_axis() {
    // Codex review on PR #7: a column flex inside a max-content block is
    // as wide as its widest item (60), not the sum of its items (120).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="parent"><div class="outer"><div class="col"><div class="w"></div><div class="w"></div></div></div></div>{legacy}"#
            ),
            ".parent { width: 100px; } .outer { width: max-content; } \
             .col { display: flex; flex-direction: column; } .w { width: 60px; height: 10px; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "outer").dimensions.content;
        assert_eq!(content.width, 60.0, "legacy={}", !legacy.is_empty());
    }
}

#[test]
fn a_wrapping_columns_width_reads_a_border_box_max_height_as_its_content_limit() {
    // Codex review on PR #7: a border-box `max-height: 100px` with 10px
    // padding top and bottom leaves 80px for items, so two 50px items
    // make two lines (80 wide), not one (50).
    for legacy in ["", LEGACY] {
        let layout = page(
            &format!(
                r#"<div class="col"><div class="a"></div><div class="b"></div></div>{legacy}"#
            ),
            ".col { display: flex; flex-flow: column wrap; box-sizing: border-box; \
             max-height: 100px; padding: 10px 0; width: max-content; } \
             .a { width: 50px; height: 50px; flex-shrink: 0; } \
             .b { width: 30px; height: 50px; flex-shrink: 0; }",
            (800.0, 600.0),
        );
        let content = by_class(&layout, "col").dimensions.content;
        assert_eq!(content.width, 80.0, "legacy={}", !legacy.is_empty());
    }
}
