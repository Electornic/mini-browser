//! Where a box goes: auto margins of boxes out of the flow, text around
//! them, and the cells of a grid.

use super::*;

/// The border box: x, y, width, height.
fn border(layout: &LayoutBox, class: &str) -> (f32, f32, f32, f32) {
    let d = &by_class(layout, class).dimensions;
    let (left, top) = (d.padding.left + d.border.left, d.padding.top + d.border.top);
    (
        d.content.x - left,
        d.content.y - top,
        d.content.width + left + d.padding.right + d.border.right,
        d.content.height + top + d.padding.bottom + d.border.bottom,
    )
}

#[test]
fn a_box_out_of_the_flow_shares_out_only_the_room_between_its_sides() {
    for (css, x, y) in [
        // (§10.3.5: `auto` is 0 for a float.)
        ("float: left; margin: 0 auto", 0.0, 0.0),
        ("float: right; margin: 0 auto", 300.0, 0.0),
        ("position: absolute; margin: 0 auto", 0.0, 0.0),
        ("position: absolute; margin: 0 auto; left: 20px", 20.0, 0.0),
        ("position: absolute; margin: auto; right: 20px", 280.0, 0.0),
        (
            "position: absolute; margin: auto; left: 0; right: 0",
            150.0,
            0.0,
        ),
        ("position: absolute; margin: auto; inset: 0", 150.0, 120.0),
        (
            "position: absolute; margin: auto; inset: 0 100px 40px 0",
            100.0,
            100.0,
        ),
        ("position: absolute; margin: auto 0; inset: 0", 0.0, 120.0),
        (
            "position: absolute; margin: 10px auto auto 0; inset: 0",
            0.0,
            10.0,
        ),
        (
            "position: absolute; margin: auto auto 10px; inset: 0",
            150.0,
            230.0,
        ),
        // What is wider keeps its left side in.
        (
            "position: absolute; margin: auto; left: 320px; right: 0",
            320.0,
            0.0,
        ),
        // (With the one side that it may have out.)
        (
            "position: absolute; margin-left: auto; left: 320px; right: 0",
            300.0,
            0.0,
        ),
        // What is taller is out at both.
        (
            "position: absolute; margin: auto; top: 280px; bottom: 0",
            0.0,
            260.0,
        ),
    ] {
        let css = format!(
            ".o {{ position: relative; width: 400px; height: 300px }}
             .b {{ width: 100px; height: 60px; {css} }}"
        );
        both(
            "<div class=o><div class=b></div></div>",
            &css,
            800.0,
            |layout, path| {
                assert_eq!(border(layout, "b"), (x, y, 100.0, 60.0), "{path} {css}");
            },
        );
    }
    let modal = page(
        "<div class=b>x</div>",
        ".b { position: fixed; inset: 0; margin: auto; width: 200px; height: 100px }",
        (800.0, 600.0),
    );
    assert_eq!(border(&modal, "b"), (300.0, 250.0, 200.0, 100.0));
}

#[test]
fn what_is_in_a_box_as_tall_as_its_container_follows_its_height() {
    let css = ".o { position: relative; width: 200px } .n { height: 40px }
        .b { position: absolute; top: 0; height: 100%; display: flex; align-items: center }
        .i { width: 10px; height: 10px }";
    both(
        "<div class=o><div class=n></div><div class=b><div class=i></div></div></div>",
        css,
        800.0,
        |layout, path| {
            assert_eq!(border(layout, "i"), (0.0, 15.0, 10.0, 10.0), "{path}");
        },
    );
    // A limit makes the box that tall and no more: its height is still `auto`
    // for the percentages in it.
    for (limit, height) in [("min-height: 100%", 200.0), ("max-height: 10%", 20.0)] {
        let css = format!(
            ".o {{ position: relative; height: 200px }}
             .a {{ position: absolute; width: 100px; {limit} }} .c {{ height: 50% }}
             .s {{ height: 40px }}"
        );
        let html = "<div class=o><div><div class=a><div class=c>\
                    <div class=s></div></div></div></div></div>";
        both(html, &css, 800.0, |layout, path| {
            let heights = (height_of(layout, "a"), height_of(layout, "c"));
            assert_eq!(heights, (height, 40.0), "{path} {limit}");
        });
    }
}

#[test]
fn a_block_out_of_the_flow_in_a_line_is_a_block() {
    // As wide as its two sides leave, with nothing in it.
    let css = ".p { position: relative; width: 400px; line-height: 20px }
        .a { position: absolute; left: 0; right: 0; height: 10px }";
    both(
        "<div class=p>text<div class=a></div><div></div></div>",
        css,
        800.0,
        |layout, path| assert_eq!(border(layout, "a").2, 400.0, "{path}"),
    );
    // Below the line that it came after, though the next word is there too.
    let css = ".p { position: relative; width: 100px; font-size: 16px; line-height: 20px }
        .c { display: inline-block; width: 80px; height: 20px; vertical-align: top }
        .a { position: absolute; width: 10px; height: 10px }";
    both(
        "<div class=p><span class=c></span> <div class=a></div><span class='c z'></span></div>",
        css,
        800.0,
        |layout, path| {
            assert_eq!(border(layout, "z").1, 20.0, "{path}");
            assert_eq!(border(layout, "a"), (0.0, 20.0, 10.0, 10.0), "{path}");
        },
    );
}

#[test]
fn what_is_out_of_the_flow_does_not_end_a_line() {
    for around in [("", ""), ("<b>", "</b>"), ("", "<div></div>")] {
        let body = format!(
            "<div class=p>{}one <span class=h>not seen</span> two <i class=t>three</i>{}</div>",
            around.0, around.1
        );
        let css = ".p { font-size: 20px; line-height: 20px }
            .h { position: absolute; width: 1px; height: 1px; overflow: hidden }";
        both(&body, css, 800.0, |layout, path| {
            assert_eq!(height_of(layout, "p"), 20.0, "{path} {body}");
            let (x, y, ..) = border(layout, "t");
            assert!(x > 40.0 && y < 20.0, "{path} {body}: {x} {y}");
        });
    }
}

#[test]
fn a_tooltip_after_a_text_is_after_it() {
    let css = "p { margin: 0; font-size: 20px; line-height: 20px }
        .tip { position: absolute }";
    both(
        "<p>some words<span class=tip>tip</span></p>",
        css,
        800.0,
        |layout, path| {
            let (x, y, ..) = border(layout, "tip");
            assert!(x > 40.0 && y < 20.0, "{path}: {x} {y}");
        },
    );
    // (A block starts on a line of its own.)
    both(
        "<p>some words<div class=tip>tip</div></p>",
        css,
        800.0,
        |layout, path| {
            let (x, y, ..) = border(layout, "tip");
            assert_eq!((x, y), (0.0, 20.0), "{path}");
        },
    );
}

#[test]
fn grid_items_with_a_cell_have_it_before_the_others() {
    let css = ".g { display: grid; grid-template-columns: 50px 50px; grid-auto-rows: 20px }
        .a { grid-area: 1 / 1 / 2 / 2 } .r { grid-row: 1 }";
    both(
        "<div class=g><i class=x>1</i><i class=y>2</i><i class=a>3</i><i class=r>4</i></div>",
        css,
        800.0,
        |layout, path| {
            let at = |class| {
                let (x, y, ..) = border(layout, class);
                (x, y)
            };
            assert_eq!(
                [at("a"), at("r"), at("x"), at("y")],
                [(0.0, 0.0), (50.0, 0.0), (0.0, 20.0), (50.0, 20.0)],
                "{path}"
            );
        },
    );
}

#[test]
fn rows_nobody_named_are_as_tall_as_grid_auto_rows_says() {
    for (rows, heights) in [
        ("grid-auto-rows: 30px", [30.0, 30.0, 30.0]),
        ("grid-auto-rows: 30px 50px", [30.0, 50.0, 30.0]),
        (
            "grid-auto-rows: 30px 50px; grid-template-rows: 10px",
            [10.0, 30.0, 50.0],
        ),
        ("grid-auto-rows: minmax(40px, auto)", [40.0, 40.0, 40.0]),
        (
            "height: 200px; grid-auto-rows: calc(10px + 10%)",
            [30.0, 30.0, 30.0],
        ),
        (
            "height: 200px; grid-template-rows: calc(5px + 10%); \
             grid-auto-rows: minmax(calc(10px + 10%), 30px) 20px",
            [25.0, 30.0, 20.0],
        ),
    ] {
        let css = format!(".g {{ display: grid; {rows} }}");
        both(
            "<div class=g><i class=a></i><i class=b></i><i class=c></i></div>",
            &css,
            800.0,
            |layout, path| {
                let found = ["a", "b", "c"].map(|class| border(layout, class).3);
                assert_eq!(found, heights, "{path} {rows}");
            },
        );
    }
}

#[test]
fn text_ends_at_the_end() {
    for (css, right) in [
        ("text-align: end", true),
        ("text-align: end; direction: rtl", false),
    ] {
        both(
            "<p class=p><span class=s>word</span></p>",
            &format!("p {{ margin: 0; width: 200px; {css} }}"),
            800.0,
            |layout, path| {
                let (x, _, width, _) = border(layout, "s");
                assert_eq!(
                    (x + width - 200.0).abs() < 1.0,
                    right,
                    "{path} {css}: {x} {width}"
                );
            },
        );
    }
}

#[test]
fn flex_items_shrink_by_their_own_size_and_not_their_margins() {
    let css = ".f { display: flex; width: 300px } .f div { height: 10px }
        .a { width: 200px; margin-right: 100px } .b { width: 200px }";
    both(
        "<div class=f><div class=a></div><div class=b></div></div>",
        css,
        800.0,
        |layout, path| {
            assert_eq!(
                (border(layout, "a").2, border(layout, "b").2),
                (100.0, 100.0),
                "{path}"
            );
        },
    );
}

#[test]
fn a_picture_reads_its_attributes_as_html_does() {
    // (`data:` pictures aren't decoded here, so the ratio is the attributes'.)
    for (attributes, css, size) in [
        ("width=100 height=50", "", (100.0, 50.0)),
        ("width=100px height=' 50.5 '", "", (100.0, 50.5)),
        ("width=100 height=50", "width: 40px", (40.0, 50.0)),
        (
            "width=100 height=50",
            "width: 40px; height: auto",
            (40.0, 20.0),
        ),
        (
            "width=100 height=50",
            "height: auto; max-width: 60px",
            (60.0, 30.0),
        ),
    ] {
        both(
            &format!("<div><img class=i {attributes}></div>"),
            &format!("img {{ display: block; {css} }}"),
            800.0,
            |layout, path| {
                let (_, _, width, height) = border(layout, "i");
                assert_eq!((width, height), size, "{path} {attributes} {css}");
            },
        );
    }
    for bad in ["-5", "inf", "NaN", "50%", "x", "1e9"] {
        both(
            &format!("<div><img class=i width={bad} height={bad}></div>"),
            "img { display: block }",
            800.0,
            |layout, path| {
                let (_, _, width, height) = border(layout, "i");
                assert!(
                    (0.0..=1000.0).contains(&width) && (0.0..=1000.0).contains(&height),
                    "{path} {bad}: {width} {height}"
                );
            },
        );
    }
}

#[test]
fn an_empty_box_that_cuts_what_is_in_it_keeps_its_margins_apart() {
    for overflow in ["hidden", "auto", "overlay", "scroll", "hidden auto"] {
        for inside in [
            "",
            "<i class=a></i>",
            "<div></div>",
            "<div class=c></div>",
            "<div></div><i class=a></i>",
        ] {
            both(
                &format!("<div class=o><h2 class=h>{inside}</h2></div><div class=n>x</div>"),
                &format!(
                    "body {{ margin: 0 }} .o {{ border-top: 1px solid }} .c {{ clear: both }}
                     .a {{ position: absolute }}
                     h2 {{ margin: 10px 0 20px; overflow: {overflow} }}"
                ),
                800.0,
                |layout, path| {
                    let y = border(layout, "n").1;
                    assert_eq!(y, 31.0, "{path} {overflow} {inside}");
                },
            );
        }
    }
}

#[test]
fn a_ratio_gives_the_width_that_the_height_limits_leave() {
    for (css, size) in [
        ("max-height: 50px", (100.0, 50.0)),
        ("max-height: 50px; padding: 10px", (120.0, 70.0)),
        (
            "max-height: 50px; padding: 10px; box-sizing: border-box",
            (80.0, 50.0),
        ),
    ] {
        both(
            "<div><img class=i width=200 height=100></div>",
            &format!("img {{ width: auto; height: auto; {css} }}"),
            800.0,
            |layout, path| {
                let (_, _, width, height) = border(layout, "i");
                assert!(
                    (width - size.0).abs() < 0.5 && (height - size.1).abs() < 0.5,
                    "{path} {css}: {width} {height}"
                );
            },
        );
    }
}

#[test]
fn a_block_out_of_the_flow_after_a_line_break_is_where_the_next_block_is() {
    for before in ["<br>", "text", "text<br>", "<b>text</b> "] {
        let body = format!("<div class=o>{before} <div class=a></div> <div class=n></div></div>");
        let css = "br { margin: 50px } .o { font-size: 20px; line-height: 20px }
            .a { position: absolute; width: 10px; height: 10px } .n { height: 5px }";
        both(&body, css, 800.0, |layout, path| {
            assert_eq!(
                (border(layout, "a").0, border(layout, "a").1),
                (0.0, border(layout, "n").1),
                "{path} {before}"
            );
            assert_eq!(border(layout, "n").1, 20.0, "{path} {before}");
        });
    }
}

#[test]
fn a_box_that_is_not_positioned_stays_whatever_its_sides_say() {
    for css in ["right: 100px", "left: 100px", "top: 50px", "bottom: 50px"] {
        for more in [
            "",
            "overflow: hidden auto",
            "position: static",
            "position: sticky",
        ] {
            let css = format!("html, body, div, p {{ margin: 0; {css}; {more} }}");
            both(
                "<div><p class=a>x</p></div>",
                &css,
                800.0,
                |layout, path| {
                    let (x, y, ..) = border(layout, "a");
                    assert_eq!((x, y), (0.0, 0.0), "{path} {css}");
                },
            );
        }
    }
}
