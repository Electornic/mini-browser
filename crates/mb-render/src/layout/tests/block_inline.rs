use std::sync::Arc;

use super::*;
use crate::layout::BoxType;

#[test]
fn stacks_block_children_vertically() {
    let styled = styled_root(
        r#"<div id="root"><p>One</p><p>Two</p></div>"#,
        r#"
                #root { width: 300px; }
                p { margin-top: 5px; margin-bottom: 7px; font-size: 20px; }
            "#,
    );

    let layout = layout_tree(&styled, 800.0);
    let first = &layout.children[0];
    let second = &layout.children[1];

    assert_eq!(layout.dimensions.content.width, 300.0);
    assert_eq!(first.dimensions.content.y, 5.0);
    // Adjacent vertical margins collapse: gap between blocks is max(7, 5) = 7,
    // not sum (12). First <p> contains one line at 20px font-size; with
    // `line-height: normal` ≈ 1.2× (Phase 6.B) the line box is 24, so first
    // bottom = 5 + 24 = 29 and second.content_y = 29 + 7 = 36.
    assert_eq!(second.dimensions.content.y, 36.0);
}

#[test]
fn display_none_children_drop_out_of_the_box_tree() {
    // <script>/<style> picked up `display: none` from the UA defaults, and
    // every flow algorithm now skips display:none children. The visible
    // <p> should be the root's only laid-out child, and its y position
    // should be the same with or without the hidden siblings around it.
    let styled = styled_root(
        r#"<div id="root"><script>var x = 1;</script><p>visible</p><style>p{color:red}</style></div>"#,
        r#"
                #root { width: 300px; }
                p { margin-top: 5px; font-size: 20px; }
            "#,
    );

    let layout = layout_tree(&styled, 800.0);
    // Root has exactly one child after the filter; <script> and <style>
    // contribute no boxes. Their absence also means the surviving <p>
    // starts at the top of the parent (margin: 5).
    assert_eq!(layout.children.len(), 1);
    assert_eq!(layout.children[0].dimensions.content.y, 5.0);
}

#[test]
fn uses_available_width_after_margin_and_padding() {
    let styled = styled_root(
        r#"<div id="root"><section class="card"></section></div>"#,
        r#"
                #root { width: 200px; }
                .card {
                    margin-left: 10px;
                    margin-right: 10px;
                    padding-left: 5px;
                    padding-right: 5px;
                }
            "#,
    );

    let layout = layout_tree(&styled, 500.0);
    let card = &layout.children[0];

    assert_eq!(card.dimensions.content.x, 15.0);
    assert_eq!(card.dimensions.content.width, 170.0);
}

#[test]
fn text_nodes_use_line_height_as_intrinsic_height() {
    // A single-line text run reserves one line box of vertical space.
    // Phase 6.B made `line-height: normal` resolve to font-size × 1.2,
    // so an 18px font-size gives a 21.6 line box (the spec's
    // metric-driven default that Chrome's body copy clusters around).
    let styled = styled_root(
        r#"<p class="copy">Hello</p>"#,
        r#"
                .copy { font-size: 18px; }
            "#,
    );

    let layout = layout_tree(&styled, 400.0);
    let text = &layout.children[0];

    assert_eq!(text.dimensions.content.height, 21.6);
}

#[test]
fn input_uses_widget_defaults_and_renders_atomically() {
    // The UA stylesheet (style::default_values) gives <input> a 200px
    // width, 1px border on all sides, and 4×2 padding. With 16px default
    // font-size driving intrinsic_height, the input's content box ends
    // up 200×16 and its border box (= what other inline-blocks see for
    // line packing) ends up 210×22. Wrap in a div so layout_tree picks
    // the parent as root and we can pluck the input as a child.
    let styled = styled_root(r#"<div><input type="text"/></div>"#, "");
    let layout = layout_tree(&styled, 400.0);
    let input = &layout.children[0];

    assert_eq!(input.dimensions.content.width, 200.0);
    assert_eq!(input.dimensions.content.height, 16.0);
    assert_eq!(input.dimensions.padding.left, 4.0);
    assert_eq!(input.dimensions.padding.right, 4.0);
    assert_eq!(input.dimensions.padding.top, 2.0);
    assert_eq!(input.dimensions.padding.bottom, 2.0);
    assert_eq!(input.dimensions.border.left, 1.0);
    assert_eq!(input.dimensions.border.top, 1.0);
    // Atomic widget: even if the parser somehow handed us children,
    // <input> shouldn't recurse into them. Void-element parsing already
    // guarantees this in practice; the assertion locks the contract.
    assert!(input.children.is_empty());
}

#[test]
fn img_uses_attribute_size_or_defaults() {
    let styled = styled_root(r#"<img src="/photo.png" width="64" height="48" />"#, "");
    let layout = layout_tree(&styled, 400.0);

    assert_eq!(layout.dimensions.content.width, 64.0);
    assert_eq!(layout.dimensions.content.height, 48.0);

    let fallback = styled_root(r#"<img src="/photo.png" />"#, "");
    let fallback_layout = layout_tree(&fallback, 400.0);
    assert_eq!(fallback_layout.dimensions.content.width, 200.0);
    assert_eq!(fallback_layout.dimensions.content.height, 150.0);
}

#[test]
fn border_widths_reduce_available_content_width() {
    let styled = styled_root(
        r#"<div class="panel"></div>"#,
        r#"
                .panel {
                    width: 100px;
                    /* A side shorthand needs a style to have a width
                       (step 1b: an omitted style is none → 0). */
                    border-left: 4px solid;
                    border-right: 6px solid;
                    border-top: 2px solid;
                    border-bottom: 3px solid;
                }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);

    assert_eq!(layout.dimensions.border.left, 4.0);
    assert_eq!(layout.dimensions.border.right, 6.0);
    assert_eq!(layout.dimensions.border.top, 2.0);
    assert_eq!(layout.dimensions.border.bottom, 3.0);
    assert_eq!(layout.dimensions.content.width, 100.0);
    assert_eq!(layout.dimensions.content.x, 4.0);
    assert_eq!(layout.dimensions.content.y, 2.0);
}

#[test]
fn inline_children_flow_horizontally() {
    let styled = styled_root(r#"<p><a href="/next">Go</a><span>Now</span></p>"#, "");
    let layout = layout_tree(&styled, 400.0);
    let link = &layout.children[0];
    let span = &layout.children[1];

    assert_eq!(link.dimensions.content.x, 0.0);
    assert!(span.dimensions.content.x > link.dimensions.content.x);
    assert_eq!(link.dimensions.content.y, span.dimensions.content.y);
}

#[test]
fn inline_run_beside_block_sibling_shares_one_line() {
    // A block parent mixing a block child with label + input + button
    // (the todo demo's form row): the inline siblings must share one
    // anonymous line instead of each stacking as a full-width block.
    let styled = styled_root(
        r#"<div id="root"><h1>Todo</h1><label>New</label> <input id="new"> <button>Add</button><p>after</p></div>"#,
        "#root { width: 600px; } h1 { font-size: 20px; }",
    );
    let layout = layout_tree(&styled, 800.0);
    let tags: Vec<_> = layout
        .children
        .iter()
        .map(|b| match box_styled_node(b).map(|n| &n.node_type) {
            Some(crate::dom::NodeType::Element(e)) => e.tag_name.clone(),
            Some(crate::dom::NodeType::Text(_)) => "#text".to_string(),
            Some(crate::dom::NodeType::Comment(_)) => "#comment".to_string(),
            Some(crate::dom::NodeType::DocumentFragment) => "#document-fragment".to_string(),
            None => "anon".to_string(),
        })
        .collect();
    let find = |tag: &str| {
        let i = tags.iter().position(|t| t == tag).unwrap_or_else(|| {
            panic!("no {tag} among {tags:?}");
        });
        &layout.children[i]
    };
    let (h1, label, input, button, p) = (
        find("h1"),
        find("label"),
        find("input"),
        find("button"),
        find("p"),
    );

    // Same line = same line-box top (the toy aligns outer tops, not
    // baselines, so compare outer rects — input has border+padding).
    let y = outer_rect(label).y;
    assert!(y > h1.dimensions.content.y, "row sits below the heading");
    assert_eq!(outer_rect(input).y, y, "input on the label's line");
    assert_eq!(outer_rect(button).y, y, "button on the label's line");
    assert!(input.dimensions.content.x > label.dimensions.content.x);
    assert!(button.dimensions.content.x > input.dimensions.content.x);
    assert!(
        button.dimensions.content.width < 200.0,
        "button shrink-wraps, got {}",
        button.dimensions.content.width
    );
    let row_bottom = outer_rect(input).y + outer_rect(input).height;
    assert!(
        p.dimensions.content.y >= row_bottom,
        "block after the run starts below it"
    );
}

#[test]
fn inline_run_groups_on_the_legacy_block_path_too() {
    // A float child makes the parent a taffy boundary leaf, so the
    // legacy `block::layout_node` lays it out — it must group too.
    let styled = styled_root(
        r#"<div id="root"><div id="f"></div><h1>Todo</h1><input id="new"> <button>Add</button></div>"#,
        "#root { width: 600px; } #f { float: right; width: 10px; height: 10px; }",
    );
    let layout = layout_tree(&styled, 800.0);
    let n = layout.children.len();
    let (input, button) = (&layout.children[n - 3], &layout.children[n - 1]);
    assert_eq!(outer_rect(input).y, outer_rect(button).y);
    assert!(button.dimensions.content.x > input.dimensions.content.x);
    assert!(button.dimensions.content.width < 200.0);
}

#[test]
fn text_run_beside_block_sibling_flows_inline() {
    // `<div>Intro <b>bold</b><div>block</div></div>`: the leading text
    // and <b> share a line; the block child goes below.
    let styled = styled_root(
        r#"<div id="root">Intro <b>bold</b><div>block</div></div>"#,
        "#root { width: 400px; }",
    );
    let layout = layout_tree(&styled, 800.0);
    assert_eq!(
        layout.children.len(),
        3,
        "text, b, div — whitespace kept inline"
    );
    let (text, bold, block) = (
        &layout.children[0],
        &layout.children[1],
        &layout.children[2],
    );
    assert_eq!(text.dimensions.content.y, bold.dimensions.content.y);
    assert!(bold.dimensions.content.x > text.dimensions.content.x);
    assert!(block.dimensions.content.y > bold.dimensions.content.y);
    assert_eq!(block.dimensions.content.width, 400.0);
}

#[test]
fn margin_auto_centers_block_horizontally() {
    let styled = styled_root(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 100px;
                    height: 40px;
                    margin-left: auto;
                    margin-right: auto;
                }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);

    // 400 viewport - 100 width = 300 leftover, split evenly across both margins.
    assert_eq!(layout.dimensions.content.width, 100.0);
    assert_eq!(layout.dimensions.content.x, 150.0);
    assert_eq!(layout.dimensions.margin.left, 150.0);
    assert_eq!(layout.dimensions.margin.right, 150.0);
}

#[test]
fn max_width_in_ch_with_margin_auto_produces_centered_reading_column() {
    // The Haskell-blog-style `article { max-width: 65ch; margin: 0 auto }`
    // pattern — wide viewport, `ch`-bounded reading width, auto-margin
    // centering. Confirms 5.2's three pieces work together end to end:
    // `ch` resolves at style time, taffy clamps the width via
    // max-width, and taffy's block algorithm distributes leftover into
    // the auto margins.
    //
    // The container holds a block child (`<p>`) so it routes through the
    // native taffy block path — boundary leaves with inline-only content
    // can clamp width but their cached LayoutBox carries pre-taffy
    // margins, so auto-margin centering would be lost on that path. Real
    // articles in the wild always have block children, which is what
    // this test exercises.
    //
    // Default font-size is 16px → 65ch ≈ 65 * 16 * 0.5 = 520px.
    // 1200 viewport → leftover 680, half on each side = 340px margins.
    let styled = styled_root(
        r#"<article class="copy"><p>x</p></article>"#,
        r#"
                .copy {
                    max-width: 65ch;
                    margin-left: auto;
                    margin-right: auto;
                }
            "#,
    );
    let layout = layout_tree(&styled, 1200.0);

    assert_eq!(layout.dimensions.content.width, 520.0);
    assert_eq!(layout.dimensions.content.x, 340.0);
    assert_eq!(layout.dimensions.margin.left, 340.0);
    assert_eq!(layout.dimensions.margin.right, 340.0);
}

#[test]
fn max_width_clamps_boundary_leaf_with_inline_only_content() {
    // Inline-only article goes through the boundary measure-callback
    // path. With max-width forwarded to the boundary leaf's taffy
    // style, taffy gives the measure callback a width already capped at
    // 65ch ≈ 520px instead of the full viewport. Auto-margin centering
    // is NOT re-applied on this path (the cached LayoutBox preserves
    // legacy's resolved margins) — that gap is logged as boundary-path
    // auto-margin limitation; the width clamp alone is what 5.2 needs
    // for the reading-width target.
    let styled = styled_root(
        r#"<article class="copy">just text</article>"#,
        r#"
                .copy {
                    max-width: 65ch;
                }
            "#,
    );
    let layout = layout_tree(&styled, 1200.0);

    assert_eq!(layout.dimensions.content.width, 520.0);
}

#[test]
fn right_float_inside_inline_flow_lands_at_container_right_edge() {
    // Tufte sidenote pattern: container with inline copy + a `float:
    // right` sibling. Before 5.3 the float was packed into the inline
    // run at line_x = text_width, so the note overlapped the body copy
    // as if it were another word. After 5.3, the float is filtered out
    // of line packing and placed at the parent's right edge at
    // content_y — the visual outcome real sidenotes need.
    //
    // We use `<div>` (not `<p>`) for the container because HTML5's <p>
    // auto-closes on flow-content children like <aside>, which would
    // hoist the float out of the paragraph entirely and defeat the test.
    let styled = styled_root(
        r#"<div class="para"><span class="copy">body</span><span class="note">side</span><span class="copy">tail</span></div>"#,
        r#"
                .para { width: 600px; }
                .note { float: right; width: 200px; height: 30px; display: block; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    // The float is laid out AFTER the line packing pass and appended to
    // the box list, so identify it by its 200px content width.
    let aside = layout
        .children
        .iter()
        .find(|child| (child.dimensions.content.width - 200.0).abs() < 0.001)
        .expect("expected the 200px-wide float child to land somewhere");

    // 600 container content - 200 aside width = 400.
    assert_eq!(aside.dimensions.content.x, 400.0);
    // Float sits at content_y, not at the bottom of the inline run.
    assert_eq!(aside.dimensions.content.y, 0.0);
}

#[test]
fn left_float_inside_inline_flow_lands_at_container_left_edge() {
    // Mirror of the right-float case: float lands at content_x, not at
    // line_x (which would put it at the end of the preceding inline run).
    let styled = styled_root(
        r#"<div class="para"><span class="copy">body</span><span class="note">side</span></div>"#,
        r#"
                .para { width: 600px; }
                .note { float: left; width: 150px; height: 30px; display: block; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let aside = layout
        .children
        .iter()
        .find(|child| (child.dimensions.content.width - 150.0).abs() < 0.001)
        .expect("expected the 150px-wide float child to land somewhere");

    assert_eq!(aside.dimensions.content.x, 0.0);
    assert_eq!(aside.dimensions.content.y, 0.0);
}

#[test]
fn float_inside_inline_flow_does_not_collapse_parent_height_below_float() {
    // The inline run is short (one word) but the float is tall; the
    // container must enclose the taller of the two so the float doesn't
    // visually spill below its parent's background box.
    let styled = styled_root(
        r#"<div class="para"><span>x</span><span class="note">note</span></div>"#,
        r#"
                .para { width: 400px; font-size: 16px; }
                .note { float: right; width: 100px; height: 200px; display: block; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    assert!(
        layout.dimensions.content.height >= 200.0,
        "container content height was {} but should enclose the 200px-tall float",
        layout.dimensions.content.height
    );
}

#[test]
fn one_sided_margin_auto_pushes_content_to_far_side() {
    let styled = styled_root(
        r#"<div id="card"></div>"#,
        r#"
                #card {
                    width: 100px;
                    margin-left: auto;
                    margin-right: 20px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);

    // 400 - 100 = 300 leftover, minus the explicit 20px right margin = 280 left margin.
    assert_eq!(layout.dimensions.margin.left, 280.0);
    assert_eq!(layout.dimensions.margin.right, 20.0);
    assert_eq!(layout.dimensions.content.x, 280.0);
}

#[test]
fn text_align_center_offsets_inline_line() {
    let styled = styled_root(
        r#"<p><a href="/x">Go</a></p>"#,
        r#"
                p { width: 200px; text-align: center; }
                a { width: 40px; }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);
    let link = &layout.children[0];

    // Line width is 40, container is 200, so the line offsets by (200-40)/2 = 80.
    assert_eq!(link.dimensions.content.x, 80.0);
}

#[test]
fn text_align_left_keeps_default_layout() {
    let styled = styled_root(
        r#"<p><a href="/x">Go</a></p>"#,
        r#"
                p { width: 200px; }
                a { width: 40px; }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);
    let link = &layout.children[0];

    // No alignment override means the line still starts at content_x = 0.
    assert_eq!(link.dimensions.content.x, 0.0);
}

#[test]
fn text_align_center_offsets_inline_children_inside_inline_element() {
    // text-align is inherited, so the <span> inside the <a> picks up the centered
    // alignment from <p> and offsets within the <a>'s own content box.
    let styled = styled_root(
        r#"<p><a href="/x"><span>Go</span></a></p>"#,
        r#"
                p { width: 200px; text-align: center; }
                a { width: 100px; }
                span { width: 40px; }
            "#,
    );
    let layout = layout_tree(&styled, 400.0);
    let link = &layout.children[0];
    let span = &link.children[0];

    // <a> centers within <p>: (200 - 100) / 2 = 50.
    assert_eq!(link.dimensions.content.x, 50.0);
    // <span> centers within <a>: (100 - 40) / 2 = 30, plus the link's content_x = 80.
    assert_eq!(span.dimensions.content.x, 80.0);
}

#[test]
fn percent_width_resolves_against_parent_content_width() {
    let styled = styled_root(
        r#"<div id="root"><section class="card"></section></div>"#,
        r#"
                #root { width: 400px; }
                .card { width: 50%; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let card = &layout.children[0];

    // 50% of #root's 400px content width = 200px.
    assert_eq!(card.dimensions.content.width, 200.0);
}

#[test]
fn percent_padding_uses_parent_width_even_for_vertical_sides() {
    // CSS spec quirk: percent padding/margin on top and bottom resolves against the
    // containing block's width, not its height.
    let styled = styled_root(
        r#"<div id="root"><div class="card"></div></div>"#,
        r#"
                #root { width: 200px; }
                .card { padding-top: 25%; padding-bottom: 10%; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let card = &layout.children[0];

    // 25% and 10% of 200 = 50 and 20 respectively.
    assert_eq!(card.dimensions.padding.top, 50.0);
    assert_eq!(card.dimensions.padding.bottom, 20.0);
}

#[test]
fn em_widths_compose_with_inherited_font_size() {
    // 1em width on the inner element should equal the parent's resolved font-size,
    // proving the style-time em resolution feeds layout correctly.
    let styled = styled_root(
        r#"<div id="root"><div class="inner"></div></div>"#,
        r#"
                #root { font-size: 24px; }
                .inner { width: 5em; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let inner = &layout.children[0];

    // Inner inherits 24px font-size, so 5em = 120px.
    assert_eq!(inner.dimensions.content.width, 120.0);
}

#[test]
fn inline_block_flows_horizontally_with_explicit_size() {
    // Two inline-block siblings should stack on a single line and respect
    // their explicit width/height instead of stretching to the container.
    let styled = styled_root(
        r#"<div id="row"><span class="chip">A</span><span class="chip">B</span></div>"#,
        r#"
                #row { width: 400px; }
                .chip {
                    display: inline-block;
                    width: 80px;
                    height: 30px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let first = &layout.children[0];
    let second = &layout.children[1];

    assert_eq!(first.dimensions.content.x, 0.0);
    assert_eq!(first.dimensions.content.y, 0.0);
    assert_eq!(first.dimensions.content.width, 80.0);
    assert_eq!(first.dimensions.content.height, 30.0);
    // Second box sits to the right of the first with the same baseline.
    assert_eq!(second.dimensions.content.x, 80.0);
    assert_eq!(second.dimensions.content.y, 0.0);
}

#[test]
fn inline_block_wraps_to_next_line_when_overflowing() {
    // Three 80px chips into a 200px row: third one wraps below the first two.
    let styled = styled_root(
        r#"<div id="row"><span class="chip">A</span><span class="chip">B</span><span class="chip">C</span></div>"#,
        r#"
                #row { width: 200px; }
                .chip {
                    display: inline-block;
                    width: 80px;
                    height: 30px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let third = &layout.children[2];

    assert_eq!(third.dimensions.content.x, 0.0);
    assert_eq!(third.dimensions.content.y, 30.0);
}

#[test]
fn inline_block_padding_and_margin_count_toward_outer_width() {
    // Outer width = margin(5+5) + padding(10+10) + width(40) = 70.
    let styled = styled_root(
        r#"<div id="row"><span class="chip"></span><span class="chip"></span></div>"#,
        r#"
                #row { width: 400px; }
                .chip {
                    display: inline-block;
                    width: 40px;
                    height: 20px;
                    margin-left: 5px;
                    margin-right: 5px;
                    padding-left: 10px;
                    padding-right: 10px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let first = &layout.children[0];
    let second = &layout.children[1];

    // First chip's content_x = 0 + margin-left(5) + padding-left(10) = 15.
    assert_eq!(first.dimensions.content.x, 15.0);
    assert_eq!(first.dimensions.content.width, 40.0);
    // Second chip's content_x = first outer end (70) + own margin/padding offsets.
    assert_eq!(second.dimensions.content.x, 70.0 + 15.0);
}

#[test]
fn inline_block_runs_block_layout_for_inner_block_children() {
    // An inline-block with two block children should stack them vertically inside
    // its own content box and report a height equal to their combined heights.
    let styled = styled_root(
        r#"<div id="row"><span class="card"><div class="row"></div><div class="row"></div></span></div>"#,
        r#"
                #row { width: 400px; }
                .card {
                    display: inline-block;
                    width: 100px;
                }
                .row { height: 25px; }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    let card = &layout.children[0];
    let inner_first = &card.children[0];
    let inner_second = &card.children[1];

    assert_eq!(card.dimensions.content.width, 100.0);
    assert_eq!(card.dimensions.content.height, 50.0);
    assert_eq!(inner_first.dimensions.content.y, 0.0);
    assert_eq!(inner_second.dimensions.content.y, 25.0);
    // Inner block children fill the inline-block's content width.
    assert_eq!(inner_first.dimensions.content.width, 100.0);
}

#[test]
fn inline_block_taller_sibling_sets_line_height() {
    // The line height should pick up the tallest inline-block on the line so
    // that the next line starts below the tallest box, not the first one.
    let styled = styled_root(
        r#"<div id="row"><span class="short">A</span><span class="tall">B</span><span class="short">C</span><span class="short">D</span></div>"#,
        r#"
                #row { width: 200px; }
                .short {
                    display: inline-block;
                    width: 60px;
                    height: 20px;
                }
                .tall {
                    display: inline-block;
                    width: 60px;
                    height: 50px;
                }
            "#,
    );
    let layout = layout_tree(&styled, 800.0);
    // Three 60px chips fit on the first line (180/200), the fourth wraps.
    let fourth = &layout.children[3];
    // Wrap row should clear the tallest box on the previous line (50px), not 20px.
    assert_eq!(fourth.dimensions.content.y, 50.0);
}

// ---- `<br>` (WPT `wpt-br`) ----------------------------------------------

/// The text boxes in document order: (text, x, y).
fn text_places(layout: &LayoutBox) -> Vec<(String, f32, f32)> {
    let mut out = Vec::new();
    let mut stack = vec![layout];
    while let Some(b) = stack.pop() {
        if let Some(node) = box_styled_node(b)
            && let crate::dom::NodeType::Text(text) = &node.node_type
            && !text.trim().is_empty()
        {
            let content = b.dimensions.content;
            out.push((text.trim().to_string(), content.x, content.y));
        }
        stack.extend(b.children.iter().rev());
    }
    out
}

#[test]
fn a_br_ends_its_line_and_an_empty_line_keeps_its_height() {
    both(
        r#"<div class="d">one<br>two<br><br>three<br></div><div class="after"></div>"#,
        ".d { line-height: 20px; } .after { height: 1px; }",
        800.0,
        |layout, label| {
            let places = text_places(layout);
            let at = |i: usize| (places[i].0.as_str(), places[i].1, places[i].2);
            assert_eq!(at(0), ("one", 0.0, 0.0), "{label}");
            assert_eq!(at(1), ("two", 0.0, 20.0), "{label}");
            assert_eq!(at(2), ("three", 0.0, 60.0), "{label}: a blank line between");
            // The last `<br>` ends a line and starts none.
            assert_eq!(content(layout, "after").y, 80.0, "{label}");
        },
    );
}

#[test]
fn a_br_breaks_the_line_from_inside_an_inline_element() {
    both(
        "<div class=\"d\">a<b>b<br></b>\n</div><div class=\"e\"><b>c<br>d</b>e</div>\
         <div class=\"w\">a<br><i> </i> <u><i> </i></u></div>",
        ".d, .e, .w { line-height: 20px; }",
        800.0,
        |layout, label| {
            // White space after the `<br>` collapses away: no line for it,
            // in an element of its own either.
            assert_eq!(height_of(layout, "d"), 20.0, "{label}");
            assert_eq!(height_of(layout, "w"), 20.0, "{label}");
            assert_eq!(height_of(layout, "e"), 40.0, "{label}");
            let places = text_places(layout);
            let d = places.iter().find(|p| p.0 == "d").unwrap();
            let e = places.iter().find(|p| p.0 == "e").unwrap();
            assert_eq!((d.1, d.2), (0.0, 40.0), "{label}");
            assert!(e.1 > 0.0 && e.2 == 40.0, "{label}: goes on after `d`");
        },
    );
}

#[test]
fn shrink_to_fit_width_is_the_widest_line_a_br_leaves() {
    // 12px a character at 16px without fonts.
    let layout = legacy(
        r#"<div class="f">abcd<br>ab</div><div class="s"><span class="i">ab<br>abc</span></div>
           <div class="z"><span>abcd<br></span></div>"#,
        ".f { float: left; } .s { float: left; clear: left; } .i { position: relative; } \
         .z { float: left; clear: left; line-height: 0; }",
    );
    assert_eq!(
        content(&layout, "z").width,
        48.0,
        "a line of no height counts"
    );
    assert_eq!(content(&layout, "f").width, 48.0);
    assert_eq!(content(&layout, "s").width, 36.0);
}

#[test]
fn a_hidden_br_breaks_nothing() {
    let layout = legacy(
        r#"<div class="d">one<br>two</div>"#,
        "br { display: none; } .d { line-height: 20px; }",
    );
    assert_eq!(height_of(&layout, "d"), 20.0);
}

#[test]
fn a_br_inside_an_inline_element_ends_the_line_around_it_when_measured() {
    // `ab` and `cd`, 12px a character — a float and a flex item.
    both(
        r#"<div class="f">a<b>b<br>c</b>d</div><div class="row"><div class="x">a<b><i>b<br></i>c</b>d</div></div>"#,
        ".f { float: left; } .row { display: flex; clear: left; }",
        800.0,
        |layout, label| {
            assert_eq!(content(layout, "f").width, 24.0, "{label}");
            assert_eq!(content(layout, "x").width, 24.0, "{label}");
        },
    );
}

#[test]
fn the_pieces_of_an_inline_box_all_share_its_style() {
    // (Each held a copy of all of it: a page in one `<span>` took the square
    // of its length, in time and in memory.)
    let links: String = (0..120)
        .map(|i| format!("word{i} <a href='/{i}'><b>link {i}</b></a><br>"))
        .collect();
    let styled = styled_root(
        &format!("<div><span>{links}</span></div>"),
        "div { width: 400px } span { padding: 0 2px }",
    );
    let span = &styled.children[0];
    let layout = layout_tree(&styled, 800.0);

    let (mut spans, mut on_lines) = (0, 0);
    let mut stack: Vec<&LayoutBox> = layout.children.iter().collect();
    while let Some(layout_box) = stack.pop() {
        let BoxType::BlockNode(own) = &layout_box.box_type else {
            panic!("{:?}", layout_box.box_type);
        };
        if own.node_id == span.node_id {
            spans += 1;
            assert!(Arc::ptr_eq(own, &span.own));
        }
        on_lines += 1;
        stack.extend(layout_box.children.iter());
    }
    assert_eq!(spans, 120);
    assert!(on_lines > 120 * 5, "{on_lines}");
}
