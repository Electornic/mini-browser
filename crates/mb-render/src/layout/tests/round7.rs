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
