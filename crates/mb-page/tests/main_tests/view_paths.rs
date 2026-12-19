// How each frame got its view (compat round 8 0a·0d): the report the
// round's measurements read, and the sameness check of the fast paths.

use super::*;
use mb_page::state::{MissCause, ViewPath};

fn path(browser: &BrowserState) -> (Option<ViewPath>, Option<MissCause>) {
    let report = browser.last_view_report();
    (report.path, report.cause)
}

#[test]
fn the_report_names_the_path_and_why_the_cache_missed() {
    let mut browser = browser_with_html_and_css(
        r#"<div><p id=p>one</p><p>two</p></div>"#,
        ".on { color: red }",
    );
    frame(&mut browser);
    assert_eq!(
        path(&browser),
        (Some(ViewPath::Whole), Some(MissCause::NoView))
    );
    let first = browser
        .last_view_report()
        .times
        .expect("a whole build is timed");
    assert!(first.total_ms() >= first.style_ms);
    frame(&mut browser);
    assert_eq!(path(&browser), (Some(ViewPath::Reused), None));
    browser
        .js
        .execute("document.getElementById('p').classList.add('on')")
        .unwrap();
    frame(&mut browser);
    assert_eq!(
        path(&browser),
        (Some(ViewPath::Whole), Some(MissCause::Document))
    );
    // Diagnostics off: no diff.
    assert!(browser.last_view_report().changes.is_none());
}

#[test]
fn diagnostics_say_what_a_rebuild_changed() {
    let mut browser = browser_with_html_and_css(
        r#"<div><p id=p>one</p><p>two</p></div>"#,
        ".on { color: rgb(0, 0, 200) } .big { font-size: 40px }",
    );
    browser.set_view_diagnostics(true);
    frame(&mut browser);
    browser
        .js
        .execute("document.getElementById('p').classList.add('on')")
        .unwrap();
    frame(&mut browser);
    let changes = browser.last_view_report().changes.clone().expect("diff");
    assert!(changes.paint_only(), "{changes:?}");
    let restyled: Vec<String> = changes
        .restyled
        .keys()
        .map(|key| browser.node_label(key.node))
        .collect();
    assert!(
        restyled.iter().any(|label| label == "p#p.on"),
        "{restyled:?}"
    );
    browser
        .js
        .execute("document.getElementById('p').classList.add('big')")
        .unwrap();
    frame(&mut browser);
    let changes = browser.last_view_report().changes.clone().expect("diff");
    assert!(!changes.paint_only());
    assert!(!changes.moved.is_empty());
}

#[test]
fn a_typed_value_repaint_matches_a_whole_build() {
    let mut browser = browser_with_html_and_css(
        r#"<div><input placeholder="search"><p>after</p></div>"#,
        "input { width: 120px }",
    );
    browser.set_progressive_load(true);
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0]);
    frame(&mut browser);
    for ch in ["a", "b"] {
        browser.display_list(
            800,
            600,
            &input::WindowInput {
                typed: ch.into(),
                ..input::WindowInput::default()
            },
        );
        assert_eq!(path(&browser).0, Some(ViewPath::ValueRepaint));
        assert_eq!(browser.check_view_against_whole(800, 600), Ok(()));
    }
    assert_eq!(browser.incremental_stats().fast_frames, 2);
}
