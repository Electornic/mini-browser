//! Compat round 7 stage 3-1 (글·배치) — docs/compat-round7.md.

use super::*;

/// 3a (enwiki navbox): a table narrower than its columns' max-content
/// shrank every column by one factor, so a `white-space: nowrap` header
/// column ended up narrower than its text — which, unwrapped since 3a, ran
/// over the next cell. The header keeps its text's width; the wrappable
/// column gives up the room.
#[test]
fn shrinking_table_keeps_a_nowrap_column_at_its_text_width() {
    // Toy measure: 16px × 0.75 = 12px a character.
    let layout = page(
        r#"<table><tr><th class="h">Web standards</th><td class="d">aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm nnnn oooo</td></tr></table>"#,
        "th { white-space: nowrap; padding: 0; } td { padding: 0; } table { border-spacing: 0; }",
        (400.0, 600.0),
    );
    let header = content(&layout, "h");
    let data = content(&layout, "d");
    assert!(header.width >= 13.0 * 12.0 - 0.5, "header {}", header.width);
    assert!(
        data.x >= header.x + header.width - 0.5,
        "{data:?} after {header:?}"
    );
}

/// 3b, live-qa N2 (daum's 2×2 card boards): a float that drops to a new
/// row moves the row down for the floats after it (CSS 2.1 §9.5.1 rule
/// 5). The fourth card went back up beside the second, over it.
#[test]
fn a_float_after_a_new_row_stays_on_that_row() {
    let layout = legacy(
        r#"<div class="board"><div class="c c1"></div><div class="c c2"></div><div class="c c3"></div><div class="c c4"></div></div>"#,
        ".board { width: 350px; } .c { float: left; width: 167px; height: 40px; }",
    );
    let at = |class: &str| {
        let c = content(&layout, class);
        (c.x, c.y)
    };
    let (x1, y1) = at("c1");
    assert_eq!(at("c2"), (x1 + 167.0, y1));
    assert_eq!(at("c3"), (x1, y1 + 40.0));
    assert_eq!(at("c4"), (x1 + 167.0, y1 + 40.0));
}

/// 3b: floats among real inline content sit side by side at their own
/// width, not each at the content origin across the whole line.
#[test]
fn floats_beside_text_sit_side_by_side() {
    let layout = legacy(
        r#"<p class="p">Lead text <span class="f fa">One</span> <span class="f fb">Two</span> tail</p>"#,
        ".p { width: 400px; margin: 0; } .f { float: left; }",
    );
    let a = content(&layout, "fa");
    let b = content(&layout, "fb");
    assert!(a.width < 100.0, "shrinks to fit: {a:?}");
    assert!(b.x >= a.x + a.width - 0.5, "{b:?} after {a:?}");
    assert_eq!(a.y, b.y);
}

/// 3b: `text-indent` moves a block's first line — a percentage of the
/// block's width — on the taffy path and the legacy one.
#[test]
fn text_indent_moves_the_first_line() {
    for prefix in ["", LEGACY] {
        let layout = page(
            &format!(r#"{prefix}<div class="d"><span class="s">first line</span></div>"#),
            ".d { text-indent: 10%; width: 300px; }",
            (800.0, 600.0),
        );
        let d = content(&layout, "d");
        let s = content(&layout, "s");
        assert!(
            (s.x - (d.x + 30.0)).abs() < 0.01,
            "{prefix:?}: {s:?} in {d:?}"
        );
    }
}

/// 3c, live-qa F1 (github's repo tabs spread over the whole width):
/// `inline-flex` and `inline-grid` boxes sit on the line beside text like
/// any atomic inline, and lay their items out as flex/grid containers —
/// the flex gap; the grid's one implicit column. The legacy path only knew
/// `flex` and `grid`, and laid them out as inline content.
#[test]
fn inline_flex_and_inline_grid_sit_on_the_line() {
    for (display, step, width) in [
        ("inline-flex", (25.0, 0.0), 45.0),
        ("inline-grid", (0.0, 10.0), 20.0),
    ] {
        both(
            &format!(
                r#"<div class="row">ab <span class="f" style="display:{display}"><i class="a"></i><i class="b"></i></span> cd</div>"#
            ),
            ".a, .b { display: block; width: 20px; height: 10px; } .f { column-gap: 5px; }",
            400.0,
            |layout, label| {
                let f = content(layout, "f");
                let (a, b) = (content(layout, "a"), content(layout, "b"));
                assert!(f.x > 0.0, "{display} {label}: beside the text, {f:?}");
                assert!(f.y < 19.2, "{display} {label}: on the first line, {f:?}");
                assert_eq!(f.width, width, "{display} {label}: {f:?}");
                assert_eq!(
                    (b.x - a.x, b.y - a.y),
                    step,
                    "{display} {label}: {a:?} {b:?}"
                );
            },
        );
    }
}

/// 3c, live-qa G1a: whitespace between the block children of an
/// inline-block takes no line of its own. It came out as an empty line
/// box between them, so the inline-block grew a line taller per gap.
#[test]
fn whitespace_between_blocks_in_an_inline_block_takes_no_line() {
    let layout = legacy(
        "<span class=\"ib\">\n  <div class=\"x\"></div>\n  <div class=\"y\"></div>\n</span>",
        ".ib { display: inline-block; } .x, .y { width: 30px; height: 10px; }",
    );
    let (x, y) = (content(&layout, "x"), content(&layout, "y"));
    assert_eq!(y.y, x.y + 10.0, "{x:?} {y:?}");
    assert_eq!(height_of(&layout, "ib"), 20.0);
}

/// 3c, live-qa G1b (enwiki's logo 290px for Chrome's 140): a shrink-to-fit
/// box is as wide as its widest line, and each block child is a line of
/// its own — not the sum of its block children. Floats beside each other
/// and a column flex container's items work the same way.
#[test]
fn shrink_to_fit_takes_the_widest_block_not_their_sum() {
    both(
        r#"<span class="ib"><div class="p"></div><div class="q"></div></span><span class="fl"><i class="l"></i><i class="r"></i></span><span class="col"><i class="p"></i><i class="q"></i></span>"#,
        ".ib, .fl { display: inline-block; vertical-align: top; } .p { display: block; width: 100px; height: 5px; } .q { display: block; width: 140px; height: 5px; }
         .l, .r { float: left; width: 30px; height: 5px; }
         .col { display: inline-flex; flex-direction: column; }",
        800.0,
        |layout, label| {
            assert_eq!(content(layout, "ib").width, 140.0, "{label}: widest block");
            assert_eq!(content(layout, "fl").width, 60.0, "{label}: floats side by side");
            assert_eq!(content(layout, "col").width, 140.0, "{label}: column flex");
        },
    );
}

/// 3d, live-qa 5 (google "Google 정보" on two lines): inside a
/// shrink-to-fit box a percentage width is cyclic and acts as `auto` for
/// its natural width. `width: 100%` took the whole line, so a `flex-grow`
/// inline-block's flex base size was the line and flex-shrink squeezed its
/// sibling. Once sized, the percentage fills the box.
#[test]
fn percent_width_inside_shrink_to_fit_does_not_take_the_line() {
    let body = |inner: &str| {
        format!(
            r#"<div class="n"><a class="w">Google about</a><div class="g"><div><header class="h {inner}"><span>Gmail</span></header></div></div></div>"#
        )
    };
    let css = ".n { display: flex; } .w { display: inline-block; padding: 5px; }
               .g { display: inline-block; flex-grow: 1; } .h { display: flex; } .full { width: 100%; }";
    both(&body("auto"), css, 800.0, |plain, label| {
        let full = if label == "taffy" {
            page(&body("full"), css, (800.0, 600.0))
        } else {
            legacy(&body("full"), css)
        };
        // Toy measure: 12 characters × 12px.
        assert_eq!(content(plain, "w").width, 144.0, "{label}");
        assert_eq!(content(&full, "w").width, 144.0, "{label}");
        // The percentage fills the grown box.
        assert_eq!(
            content(&full, "h").width,
            content(&full, "g").width,
            "{label}"
        );
    });
}
