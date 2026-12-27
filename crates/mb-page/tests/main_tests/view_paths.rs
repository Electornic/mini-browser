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
        assert_eq!(browser.check_view_against_whole(), Ok(()));
    }
    assert_eq!(browser.incremental_stats().fast_frames, 2);
}

#[test]
fn the_check_compares_against_the_hover_the_view_was_built_for() {
    // A frame builds its view with the last frame's hover, then hit-tests
    // the pointer for the next one: the check must not read that as a
    // difference.
    let mut browser = browser_with_html_and_css(
        r#"<div><p id=p>hover me</p></div>"#,
        "p { margin: 0; height: 40px } p:hover { color: rgb(200, 0, 0) }",
    );
    frame(&mut browser);
    browser.display_list(
        800,
        600,
        &input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
            ..input::WindowInput::default()
        },
    );
    assert!(browser.hovered_node.is_some());
    assert_eq!(browser.check_view_against_whole(), Ok(()));
}

// ---- compat round 8 1a: writing a value that is already there ----------

#[test]
fn writing_values_that_are_already_there_keeps_the_view() {
    let mut browser = browser_with_html_and_css(
        r#"<div id=d class="a b" style="color: red"><input id=q value="x"><p id=p>text</p></div>"#,
        ".b { padding: 4px }",
    );
    frame(&mut browser);
    for write in [
        "document.getElementById('d').setAttribute('class', 'a b')",
        "document.getElementById('d').className = 'a b'",
        "document.getElementById('d').classList.add('b')",
        "document.getElementById('d').classList.remove('zzz')",
        "document.getElementById('d').classList.toggle('a', true)",
        "document.getElementById('d').style.color = 'red'",
        "document.getElementById('d').style.cssText = document.getElementById('d').style.cssText",
        "document.getElementById('q').value = 'x'",
        "document.getElementById('p').firstChild.data = 'text'",
    ] {
        browser.js.execute(write).unwrap();
        frame(&mut browser);
        assert_eq!(path(&browser).0, Some(ViewPath::Reused), "{write}");
    }
    // A real change still rebuilds.
    browser
        .js
        .execute("document.getElementById('d').classList.toggle('a')")
        .unwrap();
    frame(&mut browser);
    assert_eq!(
        path(&browser),
        (Some(ViewPath::Whole), Some(MissCause::Document))
    );
}

#[test]
fn an_equal_set_attribute_still_reaches_mutation_observers() {
    // DOM "change an attribute" queues a record for an equal value too;
    // only the view is kept.
    let mut browser = browser_with_html(r#"<div id=d class="a"></div>"#);
    frame(&mut browser);
    browser
        .js
        .execute(
            "globalThis.seen = []; new MutationObserver(rs => rs.forEach(r => \
             seen.push(r.attributeName + ':' + r.oldValue))).observe(document.getElementById('d'), \
             { attributes: true, attributeOldValue: true }); \
             document.getElementById('d').setAttribute('class', 'a');",
        )
        .unwrap();
    frame(&mut browser);
    assert_eq!(browser.js.execute("seen.join(',')").unwrap(), "\"class:a\"");
    assert_eq!(path(&browser).0, Some(ViewPath::Reused));
}

// ---- compat round 8 1b: changed and changed back -----------------------

fn window_page(html: &str, css: &str) -> BrowserState {
    let mut browser = browser_with_html_and_css(html, css);
    browser.set_progressive_load(true);
    frame(&mut browser);
    browser
}

#[test]
fn a_class_flipped_and_flipped_back_keeps_the_view() {
    let html = r#"<div id=g class="group add"><p>text</p></div>"#;
    let css = ".on { padding: 10px }";
    let mut browser = window_page(html, css);
    browser
        .js
        .execute(
            "var g = document.getElementById('g'); g.className = 'group add on'; \
             g.style.color = 'red'; g.className = 'group add'; g.removeAttribute('style');",
        )
        .unwrap();
    frame(&mut browser);
    assert_eq!(path(&browser).0, Some(ViewPath::Reverted));
    assert_eq!(browser.check_view_against_whole(), Ok(()));
    // Not back: built again (the style pass partly — round 8 3단계).
    browser
        .js
        .execute("document.getElementById('g').className = 'group add on'")
        .unwrap();
    frame(&mut browser);
    let built = path(&browser).0;
    assert!(rebuilt(&mut browser, built), "{built:?}");
    // Back across two frames: the log runs from the last view, so it is
    // a change again.
    browser
        .js
        .execute("document.getElementById('g').className = 'group add'")
        .unwrap();
    frame(&mut browser);
    let built = path(&browser).0;
    assert!(rebuilt(&mut browser, built), "{built:?}");
    // Text or a node change is never "back", even when it reads the same
    // (a partial layout then finds nothing changed and keeps the layout).
    browser
        .js
        .execute(
            "var p = document.querySelector('p'); p.firstChild.data = 'x'; p.firstChild.data = 'text';",
        )
        .unwrap();
    frame(&mut browser);
    let built = path(&browser).0;
    assert!(rebuilt(&mut browser, built), "{built:?}");
    // Only a window takes the path (D3).
    let mut agent = browser_with_html_and_css(html, css);
    frame(&mut agent);
    agent
        .js
        .execute(
            "var g = document.getElementById('g'); g.className = 'x'; g.className = 'group add';",
        )
        .unwrap();
    frame(&mut agent);
    assert_eq!(path(&agent).0, Some(ViewPath::Whole));
}

#[test]
fn a_link_to_a_place_no_rule_styles_lays_nothing_out_again() {
    let html = "<div><a href='#one' style='display: block; height: 20px'>one</a>\
         <a href='#two' style='display: block; height: 20px'>two</a>\
         <div style='height: 900px'></div><h2 id=one>one</h2>\
         <div style='height: 900px'></div><p id=two>two</p>\
         <div style='height: 900px'></div></div>";
    let mut browser = window_page(
        html,
        "p:target { background: yellow } a:active { color: red }",
    );
    browser.current_url = Some(mb_page::net::Url::parse("http://a.test/").unwrap());
    let mut click = |y: f32| {
        let at = |pressed: bool| input::WindowInput {
            mouse_position: Some((10.0, CHROME_HEIGHT + y)),
            left_mouse_pressed: pressed,
            left_mouse_held: pressed,
            ..input::WindowInput::default()
        };
        browser.display_list(800, 600, &at(false));
        browser.display_list(800, 600, &at(true));
        browser.display_list(800, 600, &at(false));
        assert_eq!(browser.check_view_against_whole(), Ok(()));
        let scrolled = browser.scroll_offset;
        let took = path(&browser);
        // Back up, for the next.
        browser.scroll_offset = 0.0;
        frame(&mut browser);
        (scrolled > 500.0, took)
    };
    let document = Some(MissCause::Document);
    assert_eq!(click(10.0), (true, (Some(ViewPath::Reverted), document)));
    // A rule reads it there: only that is styled again.
    assert_eq!(click(30.0), (true, (Some(ViewPath::Partial), document)));
    assert_eq!(click(10.0), (true, (Some(ViewPath::Partial), document)));
}

#[test]
fn a_press_and_the_focus_it_moves_style_only_what_reads_them() {
    const YELLOW: css::Value = css::Value::Color(css::Color {
        r: 255,
        g: 255,
        b: 0,
        a: 255,
    });
    let html = "<div><p tabindex=0 id=one style='display: block; height: 20px'>one</p>\
         <p tabindex=0 id=two style='display: block; height: 20px'>two</p>\
         <p>a</p><p>b</p><p>c</p></div>";
    let mut browser = window_page(
        html,
        "p:active { color: red } p:focus { background-color: #ffff00 } p { margin: 0 }",
    );
    let mut at = |y: f32, pressed: bool, held: bool| {
        let input = input::WindowInput {
            // (Beside the text: the element is what is pressed.)
            mouse_position: Some((300.0, CHROME_HEIGHT + y)),
            left_mouse_pressed: pressed,
            left_mouse_held: held,
            ..input::WindowInput::default()
        };
        let _ = browser.display_list(800, 600, &input);
        assert_eq!(browser.check_view_against_whole(), Ok(()));
        let id = if y < 20.0 { "one" } else { "two" };
        let lit = frame_value(&browser, id, "background-color") == Some(YELLOW);
        (lit, browser.last_view_report().restyle)
    };
    let partly = |restyle: Option<mb_page::style::Restyle>| {
        restyle.is_some_and(mb_page::style::Restyle::is_partial)
    };
    at(10.0, false, false);
    for y in [10.0, 30.0] {
        at(y, false, false);
        // The press shows, then what it did to the focus.
        let (_, press) = at(y, true, true);
        assert!(partly(press), "{y}: {press:?}");
        let (focus, release) = at(y, false, false);
        assert!(focus && partly(release), "{y}: {release:?}");
    }
}

#[test]
fn a_link_given_another_address_goes_there_and_styles_only_itself() {
    // A wiki's script writes one after each jump.
    let mut browser = window_page(
        "<div><p>a</p><a id=l href='#a' style='display: block'>link</a><p>b</p></div>",
        "a[href='#b'] { color: red } p { margin: 0 }",
    );
    frame(&mut browser);
    browser
        .js
        .execute("document.getElementById('l').setAttribute('href', '#b')")
        .unwrap();
    frame(&mut browser);
    let restyle = browser.last_view_report().restyle;
    assert!(
        restyle.is_some_and(mb_page::style::Restyle::is_partial),
        "{restyle:?}"
    );
    // The view's link targets too.
    assert_eq!(browser.check_view_against_whole(), Ok(()));
}

#[test]
fn a_keystroke_whose_handler_flips_a_class_back_repaints_the_field() {
    // daum: the `input` handler adds `on` to the search group and a timer
    // takes it off again before the frame.
    let html = r#"<div><div id=g class="group add"><input id=q><p>after</p></div><script>
        var g = document.getElementById('g');
        document.getElementById('q').addEventListener('input', function () {
          g.className = 'group add on';
          setTimeout(function () { g.className = 'group add'; }, 0);
        });</script></div>"#;
    let css = ".on { border: 2px solid blue } input { width: 120px }";
    let mut browser = window_page(html, css);
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0, 0]);
    frame(&mut browser);
    for ch in ["a", "b", "c"] {
        browser.display_list(
            800,
            600,
            &input::WindowInput {
                typed: ch.into(),
                ..input::WindowInput::default()
            },
        );
        assert_eq!(path(&browser).0, Some(ViewPath::ValueRepaint), "{ch}");
        assert_eq!(browser.check_view_against_whole(), Ok(()));
    }
    assert!(
        browser
            .current_view()
            .unwrap()
            .commands
            .iter()
            .any(|c| matches!(c, render::DisplayCommand::Text(t) if t.text == "abc"))
    );
}

// ---- compat round 8 1c: a pointer move no rule reads ---------------------

/// Two frames with the pointer at `y` on the page: the first hit-tests the
/// hover, the second builds the view with it. The second's path.
fn hover_at(browser: &mut BrowserState, y: f32) -> Option<ViewPath> {
    let input = input::WindowInput {
        mouse_position: Some((10.0, CHROME_HEIGHT + y)),
        ..input::WindowInput::default()
    };
    browser.display_list(800, 600, &input);
    browser.display_list(800, 600, &input);
    path(browser).0
}

/// A view built again — partly (compat round 8 4b: the paint-only hover
/// colour keeps the layout) or whole — and the same as a whole build.
fn rebuilt(browser: &mut BrowserState, path: Option<ViewPath>) -> bool {
    matches!(path, Some(ViewPath::Partial | ViewPath::Whole))
        && browser.check_view_against_whole() == Ok(())
}

const TWO_ROWS: &str = r#"<div id=list><p id=a>one</p><p id=b class=menu>two</p></div>"#;

#[test]
fn a_hover_no_rule_reads_keeps_the_view() {
    let css = "p { margin: 0; height: 40px } .menu:hover { color: rgb(200, 0, 0) }";
    let mut browser = window_page(TWO_ROWS, css);
    // Over `#a`: no element of its chain is a `.menu`.
    assert_eq!(hover_at(&mut browser, 10.0), Some(ViewPath::Pointer));
    assert!(browser.hovered_node.is_some());
    assert_eq!(browser.check_view_against_whole(), Ok(()));
    // Onto `.menu`, and off it again: both restyle.
    let path = hover_at(&mut browser, 50.0);
    assert!(rebuilt(&mut browser, path), "{path:?}");
    let path = hover_at(&mut browser, 10.0);
    assert!(rebuilt(&mut browser, path), "{path:?}");
    // Off the rows: the chain is the list and up.
    assert_eq!(hover_at(&mut browser, 300.0), Some(ViewPath::Pointer));
    assert_eq!(browser.check_view_against_whole(), Ok(()));
    // Only a window takes the path (D3).
    let mut agent = browser_with_html_and_css(TWO_ROWS, css);
    frame(&mut agent);
    assert_eq!(hover_at(&mut agent, 10.0), Some(ViewPath::Whole));
}

#[test]
fn a_hover_rule_on_the_chain_or_anywhere_rebuilds() {
    for css in [
        // An ancestor of every row.
        "#list:hover p { color: rgb(200, 0, 0) }",
        // A tag on the chain.
        "div:hover { color: rgb(200, 0, 0) }",
        // Nothing to key it by: everywhere.
        ":hover { outline: 1px solid red }",
        "[id]:hover { color: rgb(200, 0, 0) }",
        // Read on the element itself, through `:not()`.
        "p:not(:hover) { color: rgb(200, 0, 0) }",
    ] {
        let css = format!("p {{ margin: 0; height: 40px }} {css}");
        let mut browser = window_page(TWO_ROWS, &css);
        let path = hover_at(&mut browser, 10.0);
        assert!(rebuilt(&mut browser, path), "{css} {path:?}");
    }
    // A shadow tree's sheet is not the document's: always a rebuild, even
    // with no hover rule in the document's own sheets.
    let mut browser = window_page(TWO_ROWS, "p { margin: 0; height: 40px }");
    browser
        .js
        .execute(
            "var root = document.getElementById('a').attachShadow({mode: 'open'}); \
             root.innerHTML = '<style>span:hover { color: rgb(200, 0, 0) }</style><span>one</span>';",
        )
        .unwrap();
    frame(&mut browser);
    let path = hover_at(&mut browser, 10.0);
    assert!(rebuilt(&mut browser, path), "{path:?}");
    // An `:active` rule keys the same way.
    let css = "p { margin: 0; height: 40px } .menu:active { color: rgb(200, 0, 0) }";
    let mut browser = window_page(TWO_ROWS, css);
    assert_eq!(hover_at(&mut browser, 10.0), Some(ViewPath::Pointer));
    let css = "p { margin: 0; height: 40px } p:active { color: rgb(200, 0, 0) }";
    let mut browser = window_page(TWO_ROWS, css);
    let path = hover_at(&mut browser, 10.0);
    assert!(rebuilt(&mut browser, path), "{path:?}");
}

// ---- compat round 8 4b: partial layout -----------------------------------

const SIDEBAR: &str = r#"<div class=row><nav><ul><li id=one>one</li><li>two</li></ul></nav>
    <main><p>article</p><p>more</p></main></div>"#;
const SIDEBAR_CSS: &str = ".row { display: grid; grid-template-columns: 160px minmax(0, 1fr) } \
    nav { overflow: hidden auto; max-height: 300px } .on { font-weight: bold } \
    .wide { padding-top: 30px }";

#[test]
fn a_class_inside_the_sidebar_lays_out_only_the_sidebar() {
    let mut browser = window_page(SIDEBAR, SIDEBAR_CSS);
    let flip = |browser: &mut BrowserState, class: &str| {
        browser
            .js
            .execute(&format!(
                "document.getElementById('one').className = '{class}'"
            ))
            .unwrap();
        frame(browser);
        let report = browser.last_view_report().clone();
        assert_eq!(browser.check_view_against_whole(), Ok(()), "{class}");
        report
    };
    let report = flip(&mut browser, "on");
    assert_eq!(report.path, Some(ViewPath::Partial), "{:?}", report.partial);
    assert_eq!(
        report.partial,
        Some(mb_page::view::PartialOutcome::Partial {
            boundaries: 1,
            patched: 0,
            sites: 1
        })
    );
    // From a partly laid out view, again.
    assert_eq!(flip(&mut browser, "").path, Some(ViewPath::Partial));
    // The article stays the row's tallest only up to a point: a sidebar
    // that grows past it is laid out whole.
    let report = flip(&mut browser, "wide on");
    assert!(report.partial.is_some(), "{report:?}");
    // Only a window takes the path (D3).
    let mut agent = browser_with_html_and_css(SIDEBAR, SIDEBAR_CSS);
    frame(&mut agent);
    agent
        .js
        .execute("document.getElementById('one').className = 'on'")
        .unwrap();
    frame(&mut agent);
    assert_eq!(path(&agent).0, Some(ViewPath::Whole));
    assert_eq!(agent.last_view_report().partial, None);
}

#[test]
fn a_value_cleared_by_script_after_typing_reaches_the_field() {
    // Typing repaints the field's box only; the styled tree the view keeps
    // for the next partial layout has to take the value too, or a script
    // clearing it back to what that tree held would change nothing.
    let mut browser = browser_with_html_and_css(
        r#"<div><input value=""><p>after</p></div>"#,
        "input { width: 120px }",
    );
    browser.set_progressive_load(true);
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0]);
    frame(&mut browser);
    browser.display_list(
        800,
        600,
        &input::WindowInput {
            typed: "abc".into(),
            ..input::WindowInput::default()
        },
    );
    assert_eq!(path(&browser).0, Some(ViewPath::ValueRepaint));
    browser
        .js
        .execute("document.querySelector('input').value = ''")
        .unwrap();
    frame(&mut browser);
    assert_eq!(browser.check_view_against_whole(), Ok(()));
    let text = format!("{:?}", browser.current_view().expect("a view").commands);
    assert!(!text.contains("\"abc\""), "the typed text is still painted");
}

#[test]
fn a_class_change_styles_again_only_what_it_reaches() {
    // Round 8 3단계: the style pass starts from the last one and matches
    // again only the item whose class moved and what its rules reach.
    let html = r#"<html><body><ul><li id=a class=item><a href="/a"><span>one</span></a></li>
                  <li id=b class=item><a href="/b"><span>two</span></a></li></ul><p>text</p></body></html>"#;
    let css = ".item.active > a { font-weight: bold } .item a span { color: rgb(1, 2, 3) }";
    let mut browser = window_page(html, css);
    for script in [
        "document.getElementById('a').className = 'item active'",
        "document.getElementById('a').className = 'item'; document.getElementById('b').className = 'item active'",
    ] {
        browser.js.execute(script).unwrap();
        frame(&mut browser);
        let report = browser.last_view_report().clone();
        match report.restyle {
            // The changed items and their links (bold reaches the text
            // below too) — and not the rest of the page.
            Some(mb_page::style::Restyle::Partial { restyled }) => {
                assert!((2..=8).contains(&restyled), "{restyled}");
            }
            other => panic!("{script}: {other:?}"),
        }
        let built = report.path;
        assert!(rebuilt(&mut browser, built), "{built:?}");
    }
}

#[test]
fn an_aria_or_inline_style_change_styles_again_only_what_it_reaches() {
    // Round 8 3단계: `aria-*`, `data-*` and `style` changes take the
    // partial style pass too (daum's search box sets them while typing).
    let html = r#"<html><body><div><button id=t aria-expanded="false">menu</button>
                  <ul class=menu><li><a href="/a">one</a></li></ul></div><p id=p>text</p><p>more</p></body></html>"#;
    let css =
        "[aria-expanded=true] + .menu { color: rgb(9, 9, 9) } [data-on] { font-weight: bold }";
    let mut browser = window_page(html, css);
    for script in [
        "document.getElementById('t').setAttribute('aria-expanded', 'true')",
        "document.getElementById('p').setAttribute('data-on', '')",
        "document.getElementById('p').style.color = 'red'",
        "document.getElementById('t').setAttribute('aria-expanded', 'false'); document.getElementById('p').removeAttribute('style')",
    ] {
        browser.js.execute(script).unwrap();
        frame(&mut browser);
        let report = browser.last_view_report().clone();
        match report.restyle {
            Some(mb_page::style::Restyle::Partial { restyled }) => {
                assert!((1..=8).contains(&restyled), "{script}: {restyled}");
            }
            other => panic!("{script}: {other:?}"),
        }
        let built = report.path;
        assert!(rebuilt(&mut browser, built), "{built:?}");
    }
}

#[test]
fn a_typed_value_reaches_the_kept_style_pass() {
    // Typing repaints the field and marks the log; the kept style pass takes
    // the value too, so a later partial pass doesn't put the old one back.
    let mut browser = browser_with_html_and_css(
        r#"<div><input value=""><p id=p>after</p></div>"#,
        "input { width: 120px } .on { color: rgb(200, 0, 0) }",
    );
    browser.set_progressive_load(true);
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0]);
    frame(&mut browser);
    browser.display_list(
        800,
        600,
        &input::WindowInput {
            typed: "abc".into(),
            ..input::WindowInput::default()
        },
    );
    assert_eq!(path(&browser).0, Some(ViewPath::ValueRepaint));
    browser
        .js
        .execute("document.getElementById('p').className = 'on'")
        .unwrap();
    frame(&mut browser);
    assert!(
        browser
            .last_view_report()
            .restyle
            .is_some_and(mb_page::style::Restyle::is_partial),
        "{:?}",
        browser.last_view_report().restyle
    );
    assert_eq!(browser.check_view_against_whole(), Ok(()));
}

#[test]
fn a_page_whose_style_passes_run_whole_stops_keeping_them_for_a_while() {
    // Keeping a pass copies the styled tree; after three partial passes in
    // a row that the sheets made run whole, the next rebuilds keep none —
    // and say so — then try again.
    let html =
        r#"<html><body><p id=p class=a>one</p><p id=q>two <i class=c>x</i></p></body></html>"#;
    let mut browser = window_page(
        html,
        ".on { color: rgb(200, 0, 0) } p:is(.b .c) { color: red }",
    );
    let restyle = |browser: &mut BrowserState, script: &str| {
        browser.js.execute(script).unwrap();
        frame(browser);
        browser.last_view_report().restyle
    };
    // A load's changes run whole but don't count.
    for n in 0..4 {
        let text = format!("document.getElementById('p').textContent = 'text {n}'");
        assert!(matches!(
            restyle(&mut browser, &text),
            Some(mb_page::style::Restyle::Whole(_))
        ));
    }
    assert!(matches!(
        restyle(
            &mut browser,
            "document.getElementById('p').className = 'a on'"
        ),
        Some(mb_page::style::Restyle::Partial { .. })
    ));
    // `.b` is read where no reach can place it: three of those in a row.
    for class in ["b", "", "b"] {
        let script = format!("document.getElementById('q').className = '{class}'");
        assert_eq!(
            restyle(&mut browser, &script),
            Some(mb_page::style::Restyle::Whole(
                "a class is read where its reach is unknown"
            ))
        );
    }
    let mut flips = 0;
    let mut partial = None;
    let mut rested = 0;
    while partial.is_none() && flips < 20 {
        flips += 1;
        let class = if flips % 2 == 1 { "a" } else { "a on" };
        let script = format!("document.getElementById('p').className = '{class}'");
        match restyle(&mut browser, &script) {
            Some(mb_page::style::Restyle::Partial { .. }) => partial = Some(flips),
            Some(mb_page::style::Restyle::Whole("resting after passes the sheets made whole")) => {
                rested += 1
            }
            other => assert!(flips == 9, "{flips}: {other:?}"),
        }
        assert_eq!(browser.check_view_against_whole(), Ok(()));
    }
    // Eight rebuilds keep nothing (and are reported), the ninth keeps a
    // pass, the tenth starts from it.
    assert_eq!((partial, rested), (Some(10), 8));
}

// ---- compat round 9 1b: a typed value with the page's own changes --------

#[test]
fn a_keystroke_whose_handler_changes_the_page_styles_again_partly() {
    // daum's first key: the `input` handler shows the clear button and
    // marks the group; the value-only repaint can't take it, and the style
    // pass used to run whole for the field's `value`.
    let html = r#"<div><div id=g class="group"><input id=q><button id=x>x</button></div><p>after</p><script>
        var g = document.getElementById('g');
        document.getElementById('q').addEventListener('input', function () {
          g.className = 'group on';
          document.getElementById('x').style.display = 'block';
        });</script></div>"#;
    let css = ".on { border: 2px solid blue } #x { display: none } input { width: 120px }";
    let mut browser = window_page(html, css);
    browser.address_bar_focused = false;
    browser.focused_node = browser.node_at_dom_path(&[0, 0]);
    frame(&mut browser);
    frame(&mut browser);
    browser.display_list(
        800,
        600,
        &input::WindowInput {
            typed: "a".into(),
            ..input::WindowInput::default()
        },
    );
    // The frame that built a view for the key and the handler's changes.
    let mut report = browser.last_view_report().clone();
    if report.restyle.is_none() {
        frame(&mut browser);
        report = browser.last_view_report().clone();
    }
    assert!(
        report
            .restyle
            .is_some_and(mb_page::style::Restyle::is_partial),
        "{report:?}"
    );
    let built = report.path;
    assert!(rebuilt(&mut browser, built), "{built:?}");
}

#[test]
fn a_built_view_says_what_the_change_log_could_not_read_past() {
    // hani's scroll frames ran their style pass whole with only same-value
    // writes in sight (compat round 9 1a): the report names the change.
    let html = r#"<div><p id=a class="x">a</p></div>"#;
    let mut browser = window_page(html, ".on { color: red }");
    frame(&mut browser);
    frame(&mut browser);
    // Only a class: the log can tell.
    browser
        .js
        .execute("document.getElementById('a').className = 'x on'")
        .unwrap();
    frame(&mut browser);
    let report = browser.last_view_report().clone();
    assert_eq!(report.log_opaque, None, "{report:?}");
    // A node appended: the first change it can't undo, and from where.
    browser
        .js
        .execute("document.getElementById('a').parentNode.appendChild(document.createElement('p'))")
        .unwrap();
    frame(&mut browser);
    let report = browser.last_view_report().clone();
    let why = report.log_opaque.clone().unwrap_or_default();
    assert!(
        why.starts_with("insert at crates/mb-page/src/js/") && why.ends_with(": p into div"),
        "{report:?}"
    );
    // The next view starts a new log.
    browser
        .js
        .execute("document.getElementById('a').className = 'x'")
        .unwrap();
    frame(&mut browser);
    assert_eq!(browser.last_view_report().log_opaque, None);
}

#[test]
fn an_empty_fragment_appended_keeps_the_view() {
    // hani's scroll handler appends a fragment with nothing in it on every
    // frame (compat round 9 1a): nothing is inserted, so the view stands.
    let html = r#"<div><ul id=list><li>a</li></ul></div>"#;
    let mut browser = window_page(html, "li { color: red }");
    frame(&mut browser);
    frame(&mut browser);
    let revision = browser.parsed_document.borrow().revision();
    browser
        .js
        .execute(
            "document.getElementById('list').appendChild(document.createDocumentFragment()); \
             document.getElementById('list').insertBefore(document.createDocumentFragment(), null)",
        )
        .unwrap();
    assert_eq!(browser.parsed_document.borrow().revision(), revision);
    frame(&mut browser);
    let report = browser.last_view_report().clone();
    assert_eq!(report.log_opaque, None, "{report:?}");
    assert_eq!(report.path, Some(ViewPath::Reused), "{report:?}");
}

#[test]
fn a_subtree_built_apart_keeps_the_style_pass_partial() {
    // hani's scroll handler inserts into a subtree that isn't attached yet
    // (compat round 9 1a): the page shows nothing new, and a class change
    // in the same frame still restyles partly.
    let html = r#"<div><p id=a class="x">a</p></div>"#;
    let mut browser = window_page(html, ".on { color: red }");
    frame(&mut browser);
    frame(&mut browser);
    browser
        .js
        .execute(
            "var apart = document.createElement('ul'); \
             apart.appendChild(document.createElement('li')); \
             apart.insertBefore(document.createElement('li'), null); \
             document.getElementById('a').className = 'x on'",
        )
        .unwrap();
    frame(&mut browser);
    let report = browser.last_view_report().clone();
    assert_eq!(report.log_opaque, None, "{report:?}");
    assert!(
        report
            .restyle
            .is_some_and(mb_page::style::Restyle::is_partial),
        "{report:?}"
    );
    assert!(rebuilt(&mut browser, report.path), "{report:?}");
}

#[test]
fn markup_parsed_into_a_scratch_element_keeps_the_style_pass_partial() {
    // hani decodes markup through an element that is never attached, on
    // every scroll frame (compat round 9 1a): `innerHTML` parses into
    // fresh nodes and swaps the scratch element's children.
    let html = r#"<div><p id=a class="x">a</p></div>"#;
    let mut browser = window_page(html, ".on { color: red }");
    frame(&mut browser);
    frame(&mut browser);
    browser
        .js
        .execute(
            "var scratch = document.createElement('div'); \
             scratch.innerHTML = '<b>one</b> &amp; two'; \
             scratch.innerHTML = '<i>three</i>'; \
             scratch.textContent; \
             document.getElementById('a').className = 'x on'",
        )
        .unwrap();
    frame(&mut browser);
    let report = browser.last_view_report().clone();
    assert_eq!(report.log_opaque, None, "{report:?}");
    assert!(
        report
            .restyle
            .is_some_and(mb_page::style::Restyle::is_partial),
        "{report:?}"
    );
    assert!(rebuilt(&mut browser, report.path), "{report:?}");
    // `innerHTML` on a rendered element is a change it can't read past.
    browser
        .js
        .execute("document.getElementById('a').innerHTML = '<b>b</b>'")
        .unwrap();
    frame(&mut browser);
    assert!(browser.last_view_report().log_opaque.is_some());
}
