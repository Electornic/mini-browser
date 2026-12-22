// The floats of a block formatting context (WPT `wpt-floats`, `floats.rs`).

use super::*;

const CSS: &str = ".f { float: left; width: 100px; height: 50px; } \
     .r { float: right; width: 100px; height: 50px; } \
     .i { display: inline-block; width: 80px; height: 20px; } \
     .own { overflow: hidden; } .h30 { height: 30px; }";

/// The corner of a box's border box.
fn corner(layout: &LayoutBox, class: &str) -> (f32, f32) {
    let d = &by_class(layout, class).dimensions;
    (
        d.content.x - d.padding.left - d.border.left,
        d.content.y - d.padding.top - d.border.top,
    )
}

#[test]
fn lines_run_beside_the_floats_of_an_earlier_block() {
    // The float leaves its own block: the next one's lines start after it
    // and take the whole width once they are below it.
    both(
        r#"<div class="page"><div class="holder"><div class="f"></div></div>
           <div class="text"><b class="i a"></b><b class="i b"></b><b class="i c"></b
           ><b class="i d"></b></div></div>"#,
        &format!("{CSS} .page {{ width: 200px; }}"),
        800.0,
        |layout, label| {
            assert_eq!(height_of(layout, "holder"), 0.0, "{label}: holds no float");
            assert_eq!(corner(layout, "text"), (0.0, 0.0), "{label}: runs behind");
            assert_eq!(corner(layout, "a"), (100.0, 0.0), "{label}");
            assert_eq!(corner(layout, "b"), (100.0, 20.0), "{label}");
            // From 40 to 60 the float still takes some of the line.
            assert_eq!(corner(layout, "c"), (100.0, 40.0), "{label}");
            assert_eq!(corner(layout, "d"), (0.0, 60.0), "{label}");
        },
    );
}

#[test]
fn only_a_box_with_a_context_of_its_own_grows_to_hold_its_floats() {
    let layout = legacy(
        r#"<div class="plain"><div class="f"></div></div>
           <div class="own o"><div><div class="r"></div></div></div>
           <div class="fix"><div class="f"></div></div>"#,
        &format!(
            "{CSS} .plain {{ margin-bottom: 60px; }} \
             .fix::after {{ content: ''; display: table; clear: both; }}"
        ),
    );
    assert_eq!(height_of(&layout, "plain"), 0.0);
    assert_eq!(height_of(&layout, "o"), 50.0);
    assert_eq!(height_of(&layout, "fix"), 50.0, "the clearfix");
}

#[test]
fn a_box_with_a_context_of_its_own_sits_beside_a_float_or_below_it() {
    let layout = legacy(
        r#"<div class="page"><div class="f"></div><div class="own a h30"></div>
           <div class="own b h30"></div></div>"#,
        &format!(
            "{CSS} .page {{ width: 300px; }} .a {{ margin-left: 20px; }} .b {{ width: 250px; }}"
        ),
    );
    // `auto` fills the room; its margin runs under the float.
    assert_eq!(corner(&layout, "a"), (100.0, 0.0));
    assert_eq!(content(&layout, "a").width, 200.0);
    // 250 doesn't fit beside it.
    assert_eq!(corner(&layout, "b"), (0.0, 50.0));
}

#[test]
fn a_box_taller_than_the_room_beside_it_gets_the_room_further_down() {
    // The right float starts at 20 (it clears the first): a box 30 tall at
    // the top reaches down to it.
    let layout = legacy(
        r#"<div class="page"><div class="r one"></div><div class="r two"></div>
           <div class="own a h30"></div></div>"#,
        &format!(
            "{CSS} .page {{ width: 300px; }} .one {{ width: 50px; height: 20px; }} \
             .two {{ clear: right; }}"
        ),
    );
    assert_eq!(corner(&layout, "a"), (0.0, 0.0));
    assert_eq!(content(&layout, "a").width, 200.0);
}

#[test]
fn clear_reaches_the_floats_of_earlier_blocks_and_swallows_the_margin() {
    both(
        r#"<div><div class="f"></div></div><div class="h30"></div>
           <div class="c"></div><div class="d"></div>"#,
        &format!(
            "{CSS} .c {{ clear: left; margin-top: 10px; height: 5px; }} \
             .d {{ clear: both; margin-top: 10px; }}"
        ),
        800.0,
        |layout, label| {
            assert_eq!(corner(layout, "c").1, 50.0, "{label}: 40 without the clear");
            assert_eq!(corner(layout, "d").1, 65.0, "{label}: nothing to clear");
        },
    );
}

#[test]
fn a_float_among_inline_content_goes_beside_its_line_or_below_it() {
    let page = |second: &str| {
        legacy(
            &format!(
                r#"<div class="page"><b class="i a"></b><span><b class="{second} x"></b></span
                ><b class="i b"></b></div>"#
            ),
            &format!(
                "{CSS} .page {{ width: 200px; }} .big {{ float: left; width: 150px; height: 10px; }}"
            ),
        )
    };
    // It fits: the line moves over.
    let fits = page("f");
    assert_eq!(corner(&fits, "x"), (0.0, 0.0));
    assert_eq!(corner(&fits, "a"), (100.0, 0.0));
    assert_eq!(corner(&fits, "b"), (100.0, 20.0));
    // It doesn't: it waits for the line to end.
    let waits = page("big");
    assert_eq!(corner(&waits, "a"), (0.0, 0.0));
    assert_eq!(corner(&waits, "b"), (80.0, 0.0));
    assert_eq!(corner(&waits, "x"), (0.0, 20.0));
}

#[test]
fn a_br_with_clear_starts_the_next_line_below_the_floats() {
    let layout = legacy(
        r#"<div class="own"><div class="f"></div><b class="i a"></b><br clear="all"
           ><b class="i b"></b></div>"#,
        CSS,
    );
    assert_eq!(corner(&layout, "a"), (100.0, 0.0));
    assert_eq!(corner(&layout, "b"), (0.0, 50.0));
}

#[test]
fn negative_margins_let_a_float_go_over_the_one_before_it() {
    // The "holy grail" columns: a full-width float, then one pulled back
    // over its left edge.
    let layout = legacy(
        r#"<div class="page"><div class="main"></div><div class="side"></div></div>"#,
        ".page { width: 300px; } .main { float: left; width: 300px; height: 40px; } \
         .side { float: left; width: 100px; height: 20px; margin-left: -300px; }",
    );
    assert_eq!(corner(&layout, "side"), (0.0, 0.0));
}

#[test]
fn margins_collapse_through_a_box_with_nothing_in_it() {
    let css = format!("{CSS} .m {{ margin: 20px 0; }} .t {{ margin-top: 15px; height: 5px; }}");
    let layout = legacy(
        r#"<div class="h30"></div><div class="m"><div class="f x"></div></div><div class="t"></div>"#,
        &css,
    );
    assert_eq!(corner(&layout, "x").1, 50.0);
    assert_eq!(corner(&layout, "t").1, 50.0, "20, 20 and 15 are one margin");
    // …and with its parent's, as the first child and as the last.
    let layout = legacy(
        r#"<div class="h30"></div><div class="p"><div class="m"></div><div class="t"></div
           ><div class="m"></div></div><div class="h30 e"></div>"#,
        &css,
    );
    assert_eq!(corner(&layout, "p").1, 50.0);
    assert_eq!(corner(&layout, "t").1, 50.0);
    assert_eq!(height_of(&layout, "p"), 5.0);
    assert_eq!(corner(&layout, "e").1, 75.0);
}

#[test]
fn floats_paint_over_later_blocks_and_under_inline_content() {
    let layout = legacy(
        r#"<div class="f"></div><div class="later"><b class="i"></b></div>"#,
        &format!("{CSS} .f {{ margin-right: -100px; }}"),
    );
    let order: Vec<&str> = crate::render::paint_order(&layout)
        .into_iter()
        .filter_map(|(b, _)| {
            let node = box_styled_node(b)?;
            let crate::dom::NodeType::Element(e) = &node.node_type else {
                return None;
            };
            e.attributes.get("class").map(String::as_str)
        })
        .collect();
    assert_eq!(order, ["later", "f", "i"]);
}

#[test]
fn a_float_below_its_line_stays_in_its_inline_box() {
    // It waits for the line's end, and still moves with its ancestor.
    let layout = legacy(
        r#"<div class="own"><b class="i"></b><span class="up"><div class="wide"></div></span
           ><b class="i"></b></div>"#,
        &format!(
            "{CSS} .own {{ width: 200px; }} .i {{ width: 80px; }} \
             .up {{ position: relative; left: 30px; }} \
             .wide {{ float: left; width: 150px; height: 20px; }}"
        ),
    );
    let (x, y) = corner(&layout, "wide");
    assert_eq!(x, 30.0);
    assert!(y > 0.0, "below the line");
    let up = by_class(&layout, "up");
    assert_eq!(up.children.len(), 1, "in its span");
}

#[test]
fn a_box_with_a_context_of_its_own_goes_below_a_float_that_leaves_no_room() {
    // A full-width float nothing clears: an `auto` width beside it would
    // be none at all, and hide what the box holds.
    let layout = legacy(
        r#"<div class="page"><div class="head"></div><div class="own a h30"></div></div>"#,
        ".page { width: 300px; } .head { float: left; width: 100%; height: 40px; } \
         .own { overflow: hidden; } .h30 { height: 30px; }",
    );
    assert_eq!(corner(&layout, "a"), (0.0, 40.0));
    assert_eq!(content(&layout, "a").width, 300.0);
}

#[test]
fn an_absolute_box_in_an_empty_float_is_as_wide_as_its_containing_block_lets_it() {
    // The float holds nothing in flow, so it has no width: that is not the
    // room its absolute child has.
    for wrap in ["div", "span"] {
        let layout = legacy(
            &format!(
                r#"<div class="page"><{wrap}><div class="none"><div class="abs"><b class="i"></b
                   ><b class="i"></b></div></div></{wrap}></div>"#
            ),
            &format!(
                "{CSS} .page {{ position: relative; width: 300px; }} .none {{ float: left; }} \
                 .abs {{ position: absolute; right: 0; }}"
            ),
        );
        assert_eq!(content(&layout, "none").width, 0.0, "{wrap}");
        let abs = content(&layout, "abs");
        assert_eq!(
            (abs.x, abs.width, abs.height),
            (140.0, 160.0, 20.0),
            "{wrap}"
        );
    }
    let layout = legacy(
        r#"<div class="page"><div class="none"><div class="abs"></div></div></div>"#,
        ".page { position: relative; width: 300px; } .none { float: left; } \
         .abs { position: absolute; left: 0; width: 50%; height: 10px; }",
    );
    assert_eq!(content(&layout, "abs").width, 150.0);
}

#[test]
fn an_inline_block_clears_the_floats_its_whole_height_meets() {
    // Its height is its content's as laid out — two floats under each other.
    // It meets the lower float, so it goes beside it.
    let css = "html, body { display: block; } .page { width: 300px; } \
               .r { float: right; width: 50px; height: 50px; } \
               .l { float: left; clear: right; width: 100px; height: 100px; } \
               .atom { display: inline-block; width: 80px; } .lead { display: inline-block; width: 40px; } \
               .in { float: left; clear: left; width: 80px; height: 40px; }";
    for before in ["", r#"<b class="lead"></b>"#] {
        let layout = legacy(
            &format!(
                r#"<div class="page"><div class="r"></div><div class="l"></div>{before}<div
                   class="atom a"><div class="in b"></div><div class="in"></div></div></div>"#
            ),
            css,
        );
        let atom = content(&layout, "a");
        assert_eq!(atom.height, 80.0);
        assert_eq!(
            corner(&layout, "a").0,
            if before.is_empty() { 100.0 } else { 140.0 }
        );
        // Its content went along.
        assert_eq!(corner(&layout, "b"), corner(&layout, "a"));
    }
}

#[test]
fn containment_and_columns_start_a_formatting_context() {
    // The cleared box is in a context of its own: the float outside is
    // none of its, and its own float stays inside.
    for style in [
        "contain: layout",
        "contain: paint",
        "container-type: inline-size",
        "columns: 2",
        "column-count: 1",
        "column-width: 100px",
    ] {
        let layout = legacy(
            r#"<div class="page"><div class="l"></div><div class="own a"><div class="cleared b"></div
               ><div class="l"></div></div></div>"#,
            &format!(
                ".page {{ width: 300px; }} .l {{ float: left; width: 10px; height: 50px; }} \
                 .own {{ {style}; }} .cleared {{ clear: left; height: 20px; }}"
            ),
        );
        assert_eq!(corner(&layout, "a"), (10.0, 0.0), "{style}");
        assert_eq!(corner(&layout, "b"), (10.0, 0.0), "{style}");
        assert_eq!(content(&layout, "a").height, 70.0, "{style}");
    }
    let layout = legacy(
        r#"<div class="page"><div class="l"></div><div class="a"></div></div>"#,
        ".page { width: 300px; } .l { float: left; width: 10px; height: 50px; } \
         .a { contain: size; columns: auto; height: 20px; }",
    );
    assert_eq!(corner(&layout, "a"), (0.0, 0.0));
}

#[test]
fn a_margin_after_an_empty_cleared_box_stays_in_its_parent() {
    let css = ".page { width: 300px; } .l { float: left; width: 10px; height: 1px; } \
               .clear { clear: left; } .next { margin-top: 99px; }";
    let layout = legacy(
        r#"<div class="page a"><div class="l"></div><div class="clear"></div><div class="next"></div></div>"#,
        css,
    );
    assert_eq!(content(&layout, "a").height, 100.0);
    // Nothing to clear: the margins go through.
    let layout = legacy(
        r#"<div class="page a"><div class="clear"></div><div class="next"></div></div>"#,
        css,
    );
    assert_eq!(content(&layout, "a").height, 0.0);
}

#[test]
fn lines_of_no_height_keep_the_margins_around_them_apart() {
    let layout = legacy(
        r#"<div class="page"><p class="a">text</p><p class="b">text</p></div>"#,
        ".page { width: 300px; } p { display: block; margin: 20px 0; line-height: 0; }",
    );
    assert_eq!(corner(&layout, "b").1 - corner(&layout, "a").1, 20.0);
}

#[test]
fn a_box_beside_a_staircase_of_floats_is_laid_out_a_few_times() {
    // Every step gives it another width: laid out at each, two of these in
    // one another took 15 seconds (Claude review on PR #66).
    let steps = 120;
    let mut html = String::from(r#"<div class="page">"#);
    for own in ["a", "b"] {
        for step in 0..steps {
            html.push_str(&format!(r#"<div class="step w{}"></div>"#, step % 2));
        }
        html.push_str(&format!(
            r#"<div class="full"></div><div class="own {own}">"#
        ));
    }
    html.push_str(&r#"<p class="row"></p>"#.repeat(steps));
    html.push_str("</div></div></div>");
    let layout = legacy(
        &html,
        ".page { width: 300px; } .step { float: right; clear: right; height: 1px; } \
         .w0 { width: 1px; } .w1 { width: 2px; } .full { float: left; width: 100%; height: 1px; } \
         .own { overflow: hidden; } .row { display: block; height: 3px; margin: 0; }",
    );
    // The full-width float ends the staircase: the box goes below it.
    let below = steps as f32 + 1.0;
    assert_eq!(corner(&layout, "a"), (0.0, below));
    assert_eq!(corner(&layout, "b"), (0.0, 2.0 * below));
    assert_eq!(content(&layout, "b").height, 3.0 * steps as f32);
}

#[test]
fn content_is_as_wide_as_its_floats_and_what_is_beside_them() {
    let css = ".f { float: left; width: 50px; height: 50px; } \
               .i { display: inline-block; width: 80px; height: 20px; } \
               .own { overflow: hidden; width: 200px; height: 50px; } \
               .cleared { clear: left; overflow: hidden; width: 200px; height: 50px; } \
               .flex { display: flex; width: 400px; }";
    // A flex item's lines.
    let html = r#"<div class="flex"><div class="a"><div class="f"></div><b class="i"></b><b class="i b"></b></div></div>"#;
    both(html, css, 800.0, |layout, label| {
        assert_eq!(content(layout, "a").width, 210.0, "{label}");
        assert_eq!(corner(layout, "b"), (130.0, 0.0), "{label}");
    });
    // A shrink-to-fit box's blocks: beside the float, or below it.
    for (class, width, at) in [("own", 250.0, (50.0, 0.0)), ("cleared", 200.0, (0.0, 50.0))] {
        for outer in ["float: left", "display: inline-block", "position: absolute"] {
            let layout = legacy(
                &format!(
                    r#"<div class="a" style="{outer}"><div class="f"></div><div class="{class} b"></div></div>"#
                ),
                css,
            );
            assert_eq!(content(&layout, "a").width, width, "{class} {outer}");
            assert_eq!(corner(&layout, "b"), at, "{class} {outer}");
        }
    }
}

#[test]
fn an_inline_wider_than_its_line_goes_where_its_pieces_fit() {
    let layout = |float: u32| {
        legacy(
            &format!(
                r#"<div class="page"><div style="float: left; width: {float}px; height: 50px"></div><span><i class="abs"></i><b class="i a"></b><b class="i b"></b><b class="i"></b><b class="i d"></b></span></div>"#
            ),
            ".page { width: 300px; } .abs { position: absolute; } \
             .i { display: inline-block; width: 80px; height: 20px; }",
        )
    };
    let below = layout(300);
    assert_eq!(corner(&below, "a"), (0.0, 50.0));
    assert_eq!(corner(&below, "b"), (80.0, 50.0));
    assert_eq!(corner(&below, "d"), (0.0, 70.0));
    // Room for one of them: one under the other beside the float.
    let beside = layout(200);
    assert_eq!(corner(&beside, "a"), (200.0, 0.0));
    assert_eq!(corner(&beside, "b"), (200.0, 20.0));
}

#[test]
fn a_cleared_box_keeps_its_margin_after_an_empty_one() {
    let css = "section { display: block; } .f { width: 50px; height: 50px; } \
               .c { clear: left; margin-top: 20px; height: 10px; }";
    for (side, at) in [("right", 20.0), ("left", 50.0)] {
        for first in ["", "<div></div>"] {
            let layout = legacy(
                &format!(
                    r#"<section>{first}<div class="f" style="float: {side}"></div><div class="c"></div></section>"#
                ),
                css,
            );
            assert_eq!(corner(&layout, "c").1, at, "{side} {first:?}");
        }
    }
}

#[test]
fn fit_content_and_tables_take_the_room_beside_a_float() {
    let css = ".page { width: 400px; } .f { float: left; width: 100px; height: 100px; } \
               .wide { float: left; width: 350px; height: 100px; } \
               .i { display: inline-block; width: 90px; height: 20px; } \
               .own { overflow: hidden; width: fit-content; }";
    let layout = legacy(
        &format!(
            r#"<div class="page"><div class="f"></div><div class="own a">{}</div></div>"#,
            r#"<b class="i"></b>"#.repeat(5)
        ),
        css,
    );
    assert_eq!(corner(&layout, "a"), (100.0, 0.0));
    assert_eq!(content(&layout, "a").width, 300.0);
    // A table whose cells need more than there is goes below, not over
    // the float; one that can't be as wide as they need anywhere stays.
    for (max_width, at) in [("none", (0.0, 100.0)), ("40px", (0.0, 100.0))] {
        let layout = legacy(
            r#"<div class="page"><div class="wide"></div><table class="a"><tr><td><b class="i"></b></td></tr></table></div>"#,
            &format!("{css} table {{ max-width: {max_width}; }}"),
        );
        assert_eq!(corner(&layout, "a"), at, "{max_width}");
    }
}

#[test]
fn white_space_alone_makes_no_line() {
    // As tall as with no white space, whichever path lays it out: a parent
    // of no height held a child 19px tall.
    let css = "ul, .pre { margin: 0; } .pre { white-space: pre; }";
    for float in [
        "",
        r#"<div style="float: left; width: 9px; height: 9px"></div>"#,
    ] {
        let layout = legacy(
            &format!(
                "{float}<div class=\"o\">\n<div class=\"k\">\n<!-- - -->\t</div>\n</div>\
                 <div class=\"m\"><div class=\"h\"></div><ul class=\"u\">\n\n</ul></div>\
                 <div class=\"pre\"> </div>"
            ),
            css,
        );
        for class in ["o", "k", "m", "u"] {
            assert_eq!(height_of(&layout, class), 0.0, "{class} {float:?}");
        }
        assert!(height_of(&layout, "pre") > 0.0, "{float:?}");
    }
}
