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
