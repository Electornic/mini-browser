use super::*;
use std::time::Duration;

#[test]
fn url_encode_passes_unreserved_chars_unchanged() {
    // The four "unreserved" punctuation chars (- _ . ~) plus
    // alphanumerics ride through as-is; this matches RFC 3986's
    // unreserved set, which the form-urlencoded layer inherits.
    assert_eq!(url_encode("abc123-_.~"), "abc123-_.~");
}

#[test]
fn url_encode_replaces_space_with_plus() {
    // application/x-www-form-urlencoded specifically maps space
    // to `+` (not `%20`) — the legacy form-encoding contract real
    // backends still parse against.
    assert_eq!(url_encode("hello world"), "hello+world");
}

#[test]
fn url_encode_percent_encodes_special_ascii() {
    // `&` and `=` are the field separators in a query string;
    // they must escape so a value of "a&b=c" doesn't smuggle
    // extra fields into the URL.
    assert_eq!(url_encode("a&b=c"), "a%26b%3Dc");
}

#[test]
fn url_encode_emits_one_percent_pair_per_utf8_byte() {
    // Korean "한" is three bytes in UTF-8; each byte gets its own
    // %HH pair so the server-side decoder can reassemble it.
    assert_eq!(url_encode("한"), "%ED%95%9C");
}

#[test]
fn build_form_submit_url_appends_query_with_question_mark() {
    let data = vec![("q".to_string(), "hi".to_string())];
    assert_eq!(build_form_submit_url("/search", &data), "/search?q=hi");
}

#[test]
fn build_form_submit_url_puts_the_fields_in_place_of_the_actions_query() {
    // HTML "mutate action URL", as Chrome: a search form sent from its own
    // results doesn't carry the last words along.
    let data = vec![("q".to_string(), "hi".to_string())];
    for (action, sent) in [
        ("/search?q=before&lang=en", "/search?q=hi"),
        ("/search?q=before#results", "/search?q=hi#results"),
        ("?", "?q=hi"),
        ("#a?b", "?q=hi#a?b"),
    ] {
        assert_eq!(build_form_submit_url(action, &data), sent);
    }
    assert_eq!(build_form_submit_url("/search?q=before", &[]), "/search?");
}

#[test]
fn build_form_submit_url_encodes_field_names_and_values() {
    // Both halves of each pair go through the encoder, so a name
    // with a space and a value with `&` both round-trip cleanly.
    let data = vec![
        ("first name".to_string(), "Alice".to_string()),
        ("note".to_string(), "a&b".to_string()),
    ];
    assert_eq!(
        build_form_submit_url("/save", &data),
        "/save?first+name=Alice&note=a%26b"
    );
}

#[test]
fn is_classic_script_type_accepts_missing_empty_and_javascript_aliases() {
    // No type attribute → classic. Same for an empty / whitespace
    // attribute. The full JavaScript MIME alias table is treated
    // case-insensitively, and a `;version=...` parameter on the
    // type doesn't disqualify the script.
    assert!(is_classic_script_type(None));
    assert!(is_classic_script_type(Some("")));
    assert!(is_classic_script_type(Some("   ")));
    assert!(is_classic_script_type(Some("text/javascript")));
    assert!(is_classic_script_type(Some("TEXT/JAVASCRIPT")));
    assert!(is_classic_script_type(Some("application/javascript")));
    assert!(is_classic_script_type(Some(
        "text/javascript; charset=utf-8"
    )));
    assert!(is_classic_script_type(Some("text/jscript")));
}

#[test]
fn is_classic_script_type_rejects_data_blocks_and_modules() {
    // The non-classic types real pages use most often: JSON-LD
    // SEO metadata, JSON config blocks, ES modules, import maps,
    // and arbitrary template MIMEs (Handlebars, etc.). Each must
    // be skipped — running them as classic JS would surface
    // SyntaxErrors that confuse the user.
    assert!(!is_classic_script_type(Some("application/ld+json")));
    assert!(!is_classic_script_type(Some("application/json")));
    assert!(!is_classic_script_type(Some("module")));
    assert!(!is_classic_script_type(Some("importmap")));
    assert!(!is_classic_script_type(Some(
        "application/x-handlebars-template"
    )));
    assert!(!is_classic_script_type(Some("text/template")));
}

#[test]
fn collect_script_sources_skips_non_classic_script_types() {
    // The HTML-spec script type filter is enforced by the
    // collector — a JSON-LD block beside a real classic script
    // must produce only the classic source. Without this filter,
    // the JSON-LD body would be handed to the JS engine and
    // crash with a SyntaxError mid-page-load.
    let html = "<script type=\"application/ld+json\">{\"@context\":\"x\"}</script>\
                    <script>var ok = 1;</script>\
                    <script type=\"module\">import x from 'a';</script>";
    let document = crate::html::parse(html).unwrap();
    let externals: HashMap<String, String> = HashMap::new();
    let mut out = Vec::new();
    let mut counter = 0;
    for &root in document.roots() {
        collect_script_sources(
            &document,
            root,
            &externals,
            "https://example.com/page",
            &mut counter,
            &mut out,
        );
    }
    // Round 5 3d: the module is collected too (it runs), as a module
    // with its own label; the JSON-LD block still isn't.
    let out: Vec<(String, String, ScriptKind)> =
        out.into_iter().map(|s| (s.source, s.url, s.kind)).collect();
    assert_eq!(
        out,
        vec![
            (
                "var ok = 1;".to_string(),
                "https://example.com/page#inline-0".to_string(),
                ScriptKind::Classic,
            ),
            (
                "import x from 'a';".to_string(),
                "https://example.com/page#module-0".to_string(),
                ScriptKind::ModuleInline,
            ),
        ]
    );
}

#[test]
fn collect_script_sources_labels_inline_scripts_with_running_index() {
    // Multiple inline scripts in the same document each get a unique
    // synthetic URL so the script-error log can name the offending
    // block. The counter is global (document order), not per-parent —
    // a script nested under a <body> still continues the sequence
    // started by an earlier <head> script.
    let html = "<head><script>var a = 1;</script></head>\
                    <body><script>var b = 2;</script>\
                    <div><script>var c = 3;</script></div></body>";
    let document = crate::html::parse(html).unwrap();
    let externals: HashMap<String, String> = HashMap::new();
    let mut out = Vec::new();
    let mut counter = 0;
    for &root in document.roots() {
        collect_script_sources(
            &document,
            root,
            &externals,
            "https://example.com/p",
            &mut counter,
            &mut out,
        );
    }
    let out: Vec<(String, String)> = out.into_iter().map(|s| (s.source, s.url)).collect();
    assert_eq!(
        out,
        vec![
            (
                "var a = 1;".to_string(),
                "https://example.com/p#inline-0".to_string(),
            ),
            (
                "var b = 2;".to_string(),
                "https://example.com/p#inline-1".to_string(),
            ),
            (
                "var c = 3;".to_string(),
                "https://example.com/p#inline-2".to_string(),
            ),
        ]
    );
}

fn make_state(html_source: &str) -> BrowserState {
    // Minimal BrowserState fixture for the view-cache tests below. The
    // empty fonts/images/url defaults match what `display_list` sees on
    // the NTP — the cache's behaviour is independent of those, but we
    // still need a parseable document so `build_document_view` produces
    // a real `Ok` result rather than the error-fallback path.
    BrowserState::new(
        String::new(),
        html_source.to_string(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    )
}

// Scan a display list for a SolidRect painted in exactly (r,g,b).
// A `background-color` declaration lands as one of these.
fn has_solid_rect_rgb(cmds: &[render::DisplayCommand], r: u8, g: u8, b: u8) -> bool {
    cmds.iter().any(|c| {
        matches!(
            c,
            render::DisplayCommand::SolidRect(color, _)
                if color.r == r && color.g == g && color.b == b
        )
    })
}

#[test]
fn inline_style_element_css_applies_to_render() {
    // Tier 1 #14: a `<style>` block in the document must feed the
    // cascade. Before this gap was closed, only external `<link>` CSS
    // reached the styled tree, so even a static `<style>` was ignored.
    let mut state =
        make_state("<style>#t { background-color: #010203; }</style><div id=\"t\">x</div>");
    let input = input::WindowInput::default();
    let cmds = state.display_list(800, 600, &input);
    assert!(
        has_solid_rect_rgb(&cmds, 1, 2, 3),
        "inline <style> background-color should paint a SolidRect"
    );
    // One sheet per `<style>`, document order (round 5 3c2); no base
    // sheet and no links here.
    assert_eq!(state.parsed_stylesheets.len(), 1);
}

#[test]
fn style_media_attribute_wraps_sheet() {
    // `<style media=print>` used to apply everywhere.
    let mut state = make_state(
        "<div><style media=\"print\">#t { background-color: #010203; }</style>\
             <style media=\"screen and (min-width: 1px)\">#u { background-color: #070809; }</style>\
             <div id=\"t\">x</div><div id=\"u\">y</div></div>",
    );
    let cmds = state.display_list(800, 600, &input::WindowInput::default());
    assert!(!has_solid_rect_rgb(&cmds, 1, 2, 3), "print sheet applied");
    assert!(has_solid_rect_rgb(&cmds, 7, 8, 9), "screen sheet lost");
}

#[test]
fn resize_restyles_media_rules() {
    let mut state = make_state(
        "<div><style>@media (max-width: 600px) { #t { background-color: #0a0b0c; } }</style>\
             <div id=\"t\">x</div></div>",
    );
    let input = input::WindowInput::default();
    let wide = state.display_list(800, 600, &input);
    assert!(!has_solid_rect_rgb(&wide, 10, 11, 12));
    let narrow = state.display_list(500, 600, &input);
    assert!(has_solid_rect_rgb(&narrow, 10, 11, 12));
}

#[test]
fn height_only_resize_restyles_only_across_a_query_boundary() {
    // The page height (window minus chrome) reaches style only through
    // `@media`: the cache key holds the block results, not the height.
    let mut state = make_state(
        "<div><style>@media (min-height: 500px) { #t { background-color: #0d0e0f; } }</style>\
             <div id=\"t\">x</div></div>",
    );
    let input = input::WindowInput::default();
    let chrome = CHROME_HEIGHT as usize;
    let tall = state.display_list(800, 700 + chrome, &input);
    assert!(has_solid_rect_rgb(&tall, 13, 14, 15));
    let first = Rc::clone(&state.cached_view.as_ref().unwrap().view);
    let _ = state.display_list(800, 650 + chrome, &input);
    let second = Rc::clone(&state.cached_view.as_ref().unwrap().view);
    assert!(
        Rc::ptr_eq(&first, &second),
        "no query flipped: reuse the view"
    );
    let short = state.display_list(800, 400 + chrome, &input);
    assert!(
        !has_solid_rect_rgb(&short, 13, 14, 15),
        "min-height flipped"
    );
}

#[test]
fn a_window_keeps_the_view_a_rebuild_let_go_of_until_taken() {
    // Compat round 8 1d: freed after the frame is presented, not inside it.
    let mut state = make_state("<div id=\"t\">x</div>");
    state.set_progressive_load(true);
    let input = input::WindowInput::default();
    let _ = state.display_list(800, 600, &input);
    assert!(
        state.take_retired_view().is_none(),
        "the first view retires none"
    );
    let first = Rc::clone(&state.cached_view.as_ref().unwrap().view);
    state.parsed_document.borrow_mut().touch();
    let _ = state.display_list(800, 600, &input);
    let retired = state
        .take_retired_view()
        .expect("the rebuild retired the old view");
    assert!(Rc::ptr_eq(&retired, &first));
    assert!(state.take_retired_view().is_none(), "taken once");
    drop((first, retired));
    // Never taken: only the newest is kept (the older one is freed at the
    // next rebuild, as before).
    let second = Rc::clone(&state.cached_view.as_ref().unwrap().view);
    for _ in 0..2 {
        state.parsed_document.borrow_mut().touch();
        let _ = state.display_list(800, 600, &input);
    }
    assert!(
        Rc::strong_count(&second) == 1,
        "the older retired view was freed"
    );
    assert!(state.take_retired_view().is_some());
    // Not a window: freed at once.
    let mut agent = make_state("<div id=\"t\">x</div>");
    let _ = agent.display_list(800, 600, &input);
    agent.parsed_document.borrow_mut().touch();
    let _ = agent.display_list(800, 600, &input);
    assert!(agent.take_retired_view().is_none());
}

#[test]
fn height_resize_restyles_only_with_vh() {
    // Step 5a: a `vh` length makes the style depend on the page height
    // — the cache keys on it (`vh_height`); a page without one still
    // reuses its view across a height-only resize.
    let chrome = CHROME_HEIGHT as usize;
    let input = input::WindowInput::default();
    let height_of = |state: &BrowserState| {
        fn find(b: &crate::layout::LayoutBox) -> Option<f32> {
            use crate::layout::BoxType;
            let node = match &b.box_type {
                BoxType::BlockNode(n)
                | BoxType::FlexNode(n)
                | BoxType::GridNode(n)
                | BoxType::TableNode(n) => Some(n),
                BoxType::AnonymousBlock => None,
            };
            let id = matches!(node,
                Some(n) if matches!(&n.node_type, crate::dom::NodeType::Element(e)
                    if e.attributes.get("id").is_some_and(|i| i == "v")));
            if id {
                return Some(b.dimensions.content.height);
            }
            b.children.iter().find_map(find)
        }
        find(&state.cached_view.as_ref().unwrap().view.layout_root).unwrap()
    };
    let mut state = make_state(
        "<div><style>#v { height: calc(50vh - 10px) }</style><div id=\"v\">x</div></div>",
    );
    let _ = state.display_list(800, 700 + chrome, &input);
    assert_eq!(height_of(&state), 340.0);
    let _ = state.display_list(800, 400 + chrome, &input);
    assert_eq!(height_of(&state), 190.0, "restyled at the new height");

    let mut plain =
        make_state("<div><style>#v { height: 50vw }</style><div id=\"v\">x</div></div>");
    let _ = plain.display_list(800, 700 + chrome, &input);
    let first = Rc::clone(&plain.cached_view.as_ref().unwrap().view);
    let _ = plain.display_list(800, 400 + chrome, &input);
    let second = Rc::clone(&plain.cached_view.as_ref().unwrap().view);
    assert!(Rc::ptr_eq(&first, &second), "no vh: reuse the view");
}

#[test]
fn height_only_resize_relayouts_a_percent_height_root() {
    // `html, body {height: 100%}` resolves against the viewport height
    // (step 1p): a height-only resize must not reuse the old layout —
    // but a page whose root has no percentage height still does.
    let chrome = CHROME_HEIGHT as usize;
    let input = input::WindowInput::default();
    let mut state = make_state(
        "<!DOCTYPE html><html><body><style>html, body { height: 100%; margin: 0; }</style>\
             <div>x</div></body></html>",
    );
    let _ = state.display_list(800, 700 + chrome, &input);
    let tall = state
        .cached_view
        .as_ref()
        .unwrap()
        .view
        .layout_root
        .dimensions
        .content
        .height;
    assert_eq!(tall, 700.0);
    let _ = state.display_list(800, 400 + chrome, &input);
    let short = state
        .cached_view
        .as_ref()
        .unwrap()
        .view
        .layout_root
        .dimensions
        .content
        .height;
    assert_eq!(short, 400.0, "relaid out at the new viewport height");

    let mut plain = make_state(
        "<!DOCTYPE html><html><body><style>body { margin: 0; }</style><div>x</div></body></html>",
    );
    let _ = plain.display_list(800, 700 + chrome, &input);
    let first = Rc::clone(&plain.cached_view.as_ref().unwrap().view);
    let _ = plain.display_list(800, 400 + chrome, &input);
    let second = Rc::clone(&plain.cached_view.as_ref().unwrap().view);
    assert!(
        Rc::ptr_eq(&first, &second),
        "no percentage root height: reuse"
    );
}

#[test]
fn js_injected_style_element_applies_on_next_frame() {
    // The styled-components / emotion / MUI pattern: a script builds a
    // <style> at runtime and appends it. The DOM mutation bumps the
    // revision, so the next frame's build re-collects the inline CSS
    // and the injected rule paints.
    let mut state = make_state(
        "<body><div id=\"t\">x</div>\
             <script>\
               var s = document.createElement('style');\
               s.textContent = '#t { background-color: #040506; }';\
               document.body.appendChild(s);\
             </script></body>",
    );
    let input = input::WindowInput::default();
    let cmds = state.display_list(800, 600, &input);
    assert!(
        has_solid_rect_rgb(&cmds, 4, 5, 6),
        "JS-injected <style> should apply on the next frame"
    );
}

#[test]
fn element_geometry_reflects_layout_after_a_frame() {
    // Full pipeline for Tier 1 #6: layout -> collect_layout_rects ->
    // set_layout_rects -> __mb_elem_box_metrics -> JS getter. A block
    // <div> fills the content width, so offsetWidth must be a real,
    // large number after one frame — not the zero stub it'd be before.
    let mut state = make_state("<div id=\"d\">x</div>");
    let input = input::WindowInput::default();
    let _ = state.display_list(800, 600, &input);
    let w: f64 = state
        .js
        .execute("document.getElementById('d').offsetWidth")
        .unwrap()
        .parse()
        .expect("offsetWidth should be numeric");
    assert!(
        w > 100.0,
        "block div should fill most of the width, got {w}"
    );
    let h: f64 = state
        .js
        .execute("document.getElementById('d').getBoundingClientRect().height")
        .unwrap()
        .parse()
        .expect("rect height should be numeric");
    assert!(h > 0.0, "a line of text gives the box height, got {h}");
}

#[test]
fn cached_view_populates_after_first_display_list_frame() {
    // The cache is empty until the first frame builds something —
    // `BrowserState::new` deliberately leaves it `None` so a build
    // failure on frame 1 doesn't get masked by a stale entry.
    let mut state = make_state("<div>hi</div>");
    assert!(state.cached_view.is_none());
    let input = input::WindowInput::default();
    let _ = state.display_list(800, 600, &input);
    assert!(state.cached_view.is_some());
}

#[test]
fn cached_view_revision_unchanged_across_idle_frames() {
    // No DOM mutation, no hover/focus/viewport change → the second
    // frame must hit the cache, observable as the cached revision
    // staying put. (A miss would rebuild and rewrite cached_view
    // from scratch, but with the same inputs the revision would
    // also be equal — so we additionally verify the cache slot
    // wasn't dropped between frames by checking is_some both times.)
    let mut state = make_state("<div>hi</div>");
    let input = input::WindowInput::default();
    let _ = state.display_list(800, 600, &input);
    let rev_after_first = state
        .cached_view
        .as_ref()
        .map(|c| c.revision)
        .expect("first frame must populate the cache");
    let _ = state.display_list(800, 600, &input);
    let rev_after_second = state
        .cached_view
        .as_ref()
        .map(|c| c.revision)
        .expect("second frame must keep the cache populated");
    assert_eq!(rev_after_first, rev_after_second);
}

#[test]
fn cached_view_picks_up_dom_mutations_via_revision_bump() {
    // A `Document::touch()` between frames stands in for any of the
    // real mutation paths (set_attribute, value setter, classList,
    // appendChild, …). The cache key check on the next frame must
    // notice the bumped revision and rebuild — otherwise a script
    // that mutates the DOM would leave the user staring at a stale
    // paint.
    let mut state = make_state("<div>hi</div>");
    let input = input::WindowInput::default();
    let _ = state.display_list(800, 600, &input);
    let rev_first = state.cached_view.as_ref().unwrap().revision;
    state.parsed_document.borrow_mut().touch();
    let _ = state.display_list(800, 600, &input);
    let rev_second = state.cached_view.as_ref().unwrap().revision;
    assert!(rev_second > rev_first);
}

#[test]
fn install_document_drops_cached_view() {
    // Navigation replaces the parsed Document in place; the new
    // arena starts at revision 0 and would silently match a
    // previous cache entry that also happened to be at revision 0.
    // `install_document` therefore clears the cache explicitly so
    // the very next frame rebuilds against the new tree's images,
    // base URL, and stylesheet rather than serving the prior page.
    let mut state = make_state("<div>old</div>");
    let input = input::WindowInput::default();
    let _ = state.display_list(800, 600, &input);
    assert!(state.cached_view.is_some());
    state.install_document("<p>new</p>".to_string(), String::new(), HashMap::new());
    assert!(state.cached_view.is_none());
}

#[test]
fn clamp_scroll_pins_to_zero_when_document_fits_viewport() {
    // Document shorter than the visible page area → no scrolling
    // possible; whatever the user accumulated must collapse to 0.
    // Otherwise the page would slide above the chrome and reveal a
    // blank band underneath.
    let mut state = make_state("<div>hi</div>");
    state.scroll_offset = 500.0;
    state.clamp_scroll(800, 100.0);
    assert_eq!(state.scroll_offset, 0.0);
}

#[test]
fn clamp_scroll_caps_at_document_height_minus_visible() {
    // viewport_height=800 → visible = 800 - CHROME_HEIGHT (102) = 698.
    // doc_height=1000 → max scroll = 1000 - 698 = 302. A request
    // beyond that pins to the cap so the page bottom anchors to the
    // viewport bottom rather than scrolling into empty space.
    let mut state = make_state("<div>hi</div>");
    state.scroll_offset = 5_000.0;
    state.clamp_scroll(800, 1_000.0);
    assert_eq!(state.scroll_offset, 1_000.0 - (800.0 - CHROME_HEIGHT));
}

#[test]
fn clamp_scroll_rejects_negative_offsets() {
    // Trackpad inertia + the `-=` accumulation in apply_input can
    // drift the raw scroll below zero; clamp must snap to 0 so the
    // user can't pull the page below the chrome.
    let mut state = make_state("<div>hi</div>");
    state.scroll_offset = -200.0;
    state.clamp_scroll(800, 2_000.0);
    assert_eq!(state.scroll_offset, 0.0);
}

#[test]
fn show_caret_alternates_with_frame_index_when_address_bar_focused() {
    // The blink uses 30-frame buckets (`frame_index / 30`) with an
    // is-even gate, so frames 0..29 paint the caret and 30..59 hide
    // it. Verifying both halves of the same cycle locks the rhythm.
    let mut state = make_state("");
    state.address_bar_focused = true;
    state.address_bar_selected = false;
    state.frame_index = 0;
    assert!(state.show_caret());
    state.frame_index = 30;
    assert!(!state.show_caret());
    state.frame_index = 60;
    assert!(state.show_caret());
}

#[test]
fn show_caret_off_when_address_bar_unfocused() {
    // No focus → no caret regardless of frame phase. Without this
    // guard, the caret would keep blinking after a page click moved
    // focus into the document.
    let mut state = make_state("");
    state.address_bar_focused = false;
    state.frame_index = 0;
    assert!(!state.show_caret());
}

#[test]
fn show_caret_off_while_selection_active() {
    // Cmd-L / focus-after-navigate select-all the URL; in that state
    // the chrome paints a highlight band instead of a caret. Showing
    // both at once would look like two cursors stacked on the URL.
    let mut state = make_state("");
    state.address_bar_focused = true;
    state.address_bar_selected = true;
    state.frame_index = 0;
    assert!(!state.show_caret());
}

#[test]
fn resolve_href_accepts_absolute_url_without_base() {
    // Anything containing `://` is treated as already-absolute and
    // parses directly, even when the browser has no current page —
    // matches Chrome's "Open Link in New Tab" semantics where the
    // target works fine on a fresh tab with no referrer.
    let state = make_state("");
    let url = state.resolve_href("https://example.com/path").unwrap();
    assert_eq!(url.scheme, "https");
    assert_eq!(url.host, "example.com");
}

#[test]
fn resolve_href_rejects_relative_when_no_base() {
    // The NTP has no `current_url`, so a relative link has nothing
    // to resolve against. The error message goes straight into the
    // error page so the user sees *why* the click failed rather
    // than a generic "couldn't load".
    let state = make_state("");
    let err = state.resolve_href("/about").unwrap_err();
    assert!(err.contains("relative link"), "got: {err}");
}

#[test]
fn resolve_href_joins_relative_against_current_url() {
    // Standard same-origin relative resolution. `/about` against
    // `https://example.com/blog/post` should land on the document
    // root, not append. This is the path most in-page <a href>
    // clicks take, so a regression here would break navigation
    // on essentially every real page.
    let mut state = make_state("");
    state.current_url = Some(net::Url::parse("https://example.com/blog/post").unwrap());
    let url = state.resolve_href("/about").unwrap();
    assert_eq!(url.scheme, "https");
    assert_eq!(url.host, "example.com");
    assert_eq!(url.path, "/about");
}

#[test]
fn an_address_with_another_in_its_query_is_still_relative() {
    let mut state = make_state("");
    state.current_url = Some(net::Url::parse("https://example.com/blog/post").unwrap());
    for (href, url) in [
        (
            "/login?next=https://example.com/me",
            "https://example.com/login?next=https://example.com/me",
        ),
        (
            "?u=http://a.test",
            "https://example.com/blog/post?u=http://a.test",
        ),
        ("#://", "https://example.com/blog/post#://"),
        (" http://b.test/x ", "http://b.test/x"),
    ] {
        assert_eq!(state.resolve_href(href).unwrap().to_string(), url);
    }
}

#[test]
fn an_address_set_by_a_script_is_a_move_once() {
    // Kept as it was written, it was never the same as the page's own: the
    // page "moved" in every frame.
    let mut state = make_state("");
    state.current_url = Some(net::Url::parse("https://example.com/a/b").unwrap());
    state.js.set_location_url("https://example.com/a/b");
    state
        .js
        .execute("history.pushState(null, '', '../한글')")
        .unwrap();
    assert!(state.sync_url_from_js());
    assert!(!state.sync_url_from_js());
    assert_eq!(
        state.current_url.as_ref().unwrap().to_string(),
        "https://example.com/%ED%95%9C%EA%B8%80"
    );
}

#[test]
fn a_new_document_starts_with_nothing_focused() {
    // (Its elements have the numbers the last document's had.)
    let page = "<a id=a href='#a'>a</a><a id=b href='#b'>b</a>";
    let mut state = make_state(page);
    let link = state.parsed_document.borrow().roots()[0];
    state.set_focus(Some(link), FocusCause::Keyboard);
    assert_eq!(state.focused_element(), Some(link));
    state.install_document(page.into(), String::new(), HashMap::new());
    assert_eq!(state.focused_element(), None);
    assert!(!state.focus_from_keyboard);
}

#[test]
fn wants_continuous_redraw_true_when_address_bar_blinks() {
    // Caret blink is the canonical idle-but-animating case; the
    // shell needs to keep scheduling redraws so the cursor stays
    // alive. Without this the caret would freeze the moment input
    // stopped flowing.
    let mut state = make_state("");
    state.address_bar_focused = true;
    state.address_bar_selected = false;
    assert!(state.wants_continuous_redraw());
}

#[test]
fn wants_continuous_redraw_false_when_idle_and_address_bar_blurred() {
    // No focus, no select-all band, no pending nav → fully idle.
    // The shell drops to `ControlFlow::Wait` and burns ~0% CPU.
    // This is the case that closes the regression Phase 5 chased.
    let mut state = make_state("");
    state.address_bar_focused = false;
    state.address_bar_selected = false;
    assert!(state.pending_navigation.is_none());
    assert!(!state.wants_continuous_redraw());
}

#[test]
fn wants_continuous_redraw_false_when_address_bar_in_select_all() {
    // Select-all paints a static highlight band, not a blinking
    // caret. The shell can park itself until the next real event
    // (keystroke, click) without dropping frames the user would
    // perceive.
    let mut state = make_state("");
    state.address_bar_focused = true;
    state.address_bar_selected = true;
    assert!(!state.wants_continuous_redraw());
}

#[test]
fn next_frame_is_the_next_caret_toggle_while_the_address_bar_blinks() {
    // A window sleeps until the caret's next toggle instead of drawing
    // frame after frame (idle CPU at 100% before). Toggles are every
    // 500 ms on the window's clock; +1 ms so the wake-up isn't early.
    let mut state = make_state("");
    state.address_bar_focused = true;
    state.address_bar_selected = false;
    assert_eq!(
        state.next_frame_delay(1_200),
        Some(Duration::from_millis(301))
    );
    assert_eq!(
        state.next_frame_delay(1_500),
        Some(Duration::from_millis(501))
    );
    // Select-all paints no caret: nothing is due.
    state.address_bar_selected = true;
    assert_eq!(state.next_frame_delay(1_200), None);
}

#[test]
fn next_frame_waits_for_input_when_nothing_is_time_driven() {
    let mut state = make_state("<html><body><p>still</p></body></html>");
    state.address_bar_focused = false;
    state.display_list(400, 300, &input::WindowInput::default());
    assert_eq!(state.next_frame_delay(0), None);
}

#[test]
fn next_frame_is_the_next_timer_deadline_not_every_frame() {
    // A 1 s interval that changes nothing kept the window at 100%:
    // `has_pending_work` only says "something is queued". The window
    // now sleeps until the deadline.
    let mut state = make_state("<html><body></body></html>");
    state.address_bar_focused = false;
    state
        .js
        .execute("setInterval(function(){}, 1000);")
        .unwrap();
    let delay = state.next_frame_delay(0).expect("a timer is queued");
    assert!(
        delay > Duration::from_millis(900) && delay <= Duration::from_millis(1_001),
        "{delay:?}"
    );
    // A cancelled timer is nothing to wake up for.
    state.js.execute("clearInterval(1);").unwrap();
    assert_eq!(state.next_frame_delay(0), None);
}

#[test]
fn next_frame_is_now_for_an_animation_frame_callback() {
    let mut state = make_state("<html><body></body></html>");
    state.address_bar_focused = false;
    state
        .js
        .execute("requestAnimationFrame(function(){});")
        .unwrap();
    assert_eq!(state.next_frame_delay(0), Some(Duration::ZERO));
    // The shell's pacing: it ran, nothing is queued any more.
    state.display_list(400, 300, &input::WindowInput::default());
    assert_eq!(state.next_frame_delay(0), None);
}

#[test]
fn next_frame_blinks_a_focused_page_text_field() {
    // The page caret blinks too (before, only when frames happened to
    // run): a toggle is due while a text field has focus.
    let mut state = make_state(r#"<html><body><input id="q"></body></html>"#);
    state.address_bar_focused = false;
    state.display_list(400, 300, &input::WindowInput::default());
    assert_eq!(state.next_frame_delay(0), None);
    state.focus_next(true); // Tab onto the field
    assert!(state.focused_element().is_some());
    state.display_list(400, 300, &input::WindowInput::default());
    assert_eq!(
        state.next_frame_delay(100),
        Some(Duration::from_millis(401))
    );
}

#[test]
fn caret_clock_sets_the_blink_phase_for_one_frame_only() {
    // The window's clock decides the phase of its own frame; a frame
    // without it (the agent's) keeps the frame-count cadence, so its
    // pixels never depend on the wall clock.
    let mut state = make_state("");
    state.address_bar_focused = true;
    state.address_bar_selected = false;
    let input = input::WindowInput::default();
    state.set_caret_clock(600); // second half-period: off
    state.display_list(400, 300, &input);
    assert!(!state.show_caret());
    state.set_caret_clock(1_100); // third: on
    state.display_list(400, 300, &input);
    assert!(state.show_caret());
    // No clock: frame-count cadence (frame 3 is in the first 30).
    state.display_list(400, 300, &input);
    assert!(state.frame_index < 30);
    assert!(state.show_caret());
}

#[test]
fn wants_continuous_redraw_true_while_js_timer_outstanding() {
    // A page that installs `setInterval(fn, 16)` (or queues a rAF)
    // must keep getting frames even when the address bar is blurred
    // and no input is flowing — otherwise the timer never fires.
    // `JsRuntime` syncs the live timer/rAF count to Rust at every
    // queue mutation, and `wants_continuous_redraw` reads it via
    // `js.has_pending_work()`.
    let mut state = make_state("<html><body></body></html>");
    state.address_bar_focused = false;
    state.address_bar_selected = false;
    assert!(!state.wants_continuous_redraw());
    // Arm an interval through the JS surface — same path a real
    // page would use — and confirm the redraw signal flips on.
    state.js.execute("setInterval(function(){}, 16);").unwrap();
    assert!(state.wants_continuous_redraw());
}

#[test]
fn snapshot_captures_visible_browser_state() {
    // The snapshot is the unit history pushes onto the back/forward
    // stacks; anything user-visible at the moment of capture must
    // make it across. Today that is: address bar text, the raw
    // HTML/CSS pair, the resolved current URL, and the status line.
    // Decoded images / font bytes / external scripts also travel
    // so back/forward can repaint without re-fetching.
    let mut state = make_state("<p>hello</p>");
    state.address_input = "https://example.com/".to_string();
    state.current_url = Some(net::Url::parse("https://example.com/").unwrap());
    state.page_status = ("ready".to_string(), crate::palette::Tone::Muted);
    // (About the navigation that leaves it.)
    state.status_text = "loading…".to_string();

    let snap = state.snapshot();
    assert_eq!(snap.address_input, "https://example.com/");
    assert_eq!(snap.document_html, "<p>hello</p>");
    assert_eq!(
        snap.current_url.as_ref().map(|u| u.host.as_str()),
        Some("example.com")
    );
    assert_eq!(snap.status_text, "ready");
}

#[test]
fn a_tab_remembers_so_many_pages_and_the_pictures_of_the_nearest() {
    let url = |n: usize| net::Url::parse(&format!("http://127.0.0.1:9/{n}")).unwrap();
    let mut state = make_state("<p>0</p>");
    state.set_progressive_load(true);
    for n in 0..60 {
        let mut entry = state.error_entry("", "", "");
        entry.current_url = Some(url(n));
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='1' height='1'/>";
        let picture = resource::decode_image(url(1000 + n), svg).unwrap();
        entry.images.insert(picture.url.to_string(), picture);
        state.commit_navigation(entry);
    }
    assert_eq!(state.back_stack.len(), 50);
    let kept = |state: &BrowserState| -> Vec<(usize, usize)> {
        let pages = state.back_stack.iter().rev().take(7);
        pages
            .map(|page| (page.images.len(), page.due.images.len()))
            .collect()
    };
    assert_eq!(
        kept(&state),
        [(1, 0), (1, 0), (1, 0), (1, 0), (1, 0), (0, 1), (0, 1)]
    );
    // Back at one without, it asks for them again.
    for _ in 0..7 {
        state.go_back();
    }
    assert_eq!(state.current_url, Some(url(52)));
    assert!(state.images.is_empty() && state.has_deferred_loads());
    assert_eq!(state.forward_stack.len(), 7);
    assert_eq!(state.forward_stack[0].due.images, [url(1059)]);
}

#[test]
fn a_navigation_that_is_refused_leaves_the_bar_at_the_page() {
    for typed in [None, Some("typed since")] {
        let mut state = make_state("<p>here</p>");
        state.current_url = Some(net::Url::parse("https://example.com/").unwrap());
        state.address_input = "https://other.test/hop".into();
        let (sender, receiver) = mpsc::channel();
        state.pending_navigation = Some(PendingNavigation {
            kind: PendingKind::Navigate { error_title: "" },
            request: crate::navigation::NavigationRequest::get("https://other.test/hop"),
            bar: state.address_input.clone(),
            receiver,
            came: None,
            by_hand: false,
            unsaid: false,
        });
        let outcome = crate::navigation::LoadOutcome::Refused;
        let refused = WorkerResult {
            outcome,
            hop_events: Vec::new(),
        };
        sender.send(refused).unwrap();
        if let Some(typed) = typed {
            state.address_input = typed.into();
        }
        state.poll_pending_navigation();
        assert_eq!(state.status_text, "blocked by policy");
        let bar = typed.unwrap_or("https://example.com/");
        assert_eq!(state.address_input, bar);
    }
}

#[test]
fn commit_navigation_pushes_previous_snapshot_onto_back_stack() {
    // A successful navigation pushes the page the user is leaving
    // onto the back stack, then swaps in the new one. Without this
    // half of the contract `go_back` would have nothing to pop.
    let mut state = make_state("<p>first</p>");
    state.current_url = net::Url::parse("https://first.test/").ok();
    let next = HistoryEntry {
        address_input: "https://second.test/".to_string(),
        document_html: "<p>second</p>".to_string(),
        stylesheet: String::new(),
        images: HashMap::new(),
        font_data: Vec::new(),
        font_files: crate::fonts::FontFiles::default(),
        external_scripts: HashMap::new(),
        link_sheets: HashMap::new(),
        current_url: net::Url::parse("https://second.test/").ok(),
        status_text: String::new(),
        status_color: crate::palette::Tone::Ink,
        content_language: None,
        opener_policy: Default::default(),
        favicon: None,
        due: Default::default(),
    };

    state.commit_navigation(next);

    assert_eq!(state.back_stack.len(), 1);
    assert_eq!(state.back_stack[0].address_input, "https://first.test/");
    assert_eq!(state.address_input, "https://second.test/");
}

#[test]
fn commit_navigation_clears_forward_stack() {
    // Following a `back` with a brand new navigation must drop the
    // forward stack — the linear-history model says the future
    // changes the moment the user diverges. Otherwise stale entries
    // would resurface on a later forward press.
    let mut state = make_state("<p>a</p>");
    state.forward_stack.push(HistoryEntry {
        address_input: "stale".to_string(),
        document_html: String::new(),
        stylesheet: String::new(),
        images: HashMap::new(),
        font_data: Vec::new(),
        font_files: crate::fonts::FontFiles::default(),
        external_scripts: HashMap::new(),
        link_sheets: HashMap::new(),
        current_url: None,
        status_text: String::new(),
        status_color: crate::palette::Tone::Ink,
        content_language: None,
        opener_policy: Default::default(),
        favicon: None,
        due: Default::default(),
    });

    state.commit_navigation(HistoryEntry {
        address_input: "fresh".to_string(),
        document_html: String::new(),
        stylesheet: String::new(),
        images: HashMap::new(),
        font_data: Vec::new(),
        font_files: crate::fonts::FontFiles::default(),
        external_scripts: HashMap::new(),
        link_sheets: HashMap::new(),
        current_url: None,
        status_text: String::new(),
        status_color: crate::palette::Tone::Ink,
        content_language: None,
        opener_policy: Default::default(),
        favicon: None,
        due: Default::default(),
    });

    assert!(state.forward_stack.is_empty());
}

#[test]
fn go_back_restores_previous_and_routes_current_to_forward_stack() {
    // back/forward is the user's most-used navigation surface. The
    // invariant: pressing back pops the back stack, pushes the page
    // we were just on onto the forward stack, and restores the
    // popped entry. A second back press would then dig deeper into
    // history. Without the forward-push half, `forward` couldn't
    // undo a back press.
    let mut state = make_state("<p>start</p>");
    state.current_url = net::Url::parse("https://start.test/").ok();
    state.commit_navigation(HistoryEntry {
        address_input: "https://next.test/".to_string(),
        document_html: "<p>next</p>".to_string(),
        stylesheet: String::new(),
        images: HashMap::new(),
        font_data: Vec::new(),
        font_files: crate::fonts::FontFiles::default(),
        external_scripts: HashMap::new(),
        link_sheets: HashMap::new(),
        current_url: net::Url::parse("https://next.test/").ok(),
        status_text: String::new(),
        status_color: crate::palette::Tone::Ink,
        content_language: None,
        opener_policy: Default::default(),
        favicon: None,
        due: Default::default(),
    });
    assert_eq!(state.address_input, "https://next.test/");

    state.go_back();

    assert_eq!(state.address_input, "https://start.test/");
    assert_eq!(state.forward_stack.len(), 1);
    assert_eq!(state.forward_stack[0].address_input, "https://next.test/");
    assert!(state.back_stack.is_empty());
}

#[test]
fn go_forward_undoes_go_back() {
    // After a back/forward round-trip the user should land back on
    // the exact entry they began with, with the back stack rebuilt
    // and the forward stack drained — a contract real users notice
    // when the URL bar text changes between presses.
    let mut state = make_state("<p>start</p>");
    state.current_url = net::Url::parse("https://start.test/").ok();
    state.commit_navigation(HistoryEntry {
        address_input: "https://next.test/".to_string(),
        document_html: "<p>next</p>".to_string(),
        stylesheet: String::new(),
        images: HashMap::new(),
        font_data: Vec::new(),
        font_files: crate::fonts::FontFiles::default(),
        external_scripts: HashMap::new(),
        link_sheets: HashMap::new(),
        current_url: net::Url::parse("https://next.test/").ok(),
        status_text: String::new(),
        status_color: crate::palette::Tone::Ink,
        content_language: None,
        opener_policy: Default::default(),
        favicon: None,
        due: Default::default(),
    });
    state.go_back();

    state.go_forward();

    assert_eq!(state.address_input, "https://next.test/");
    assert!(state.forward_stack.is_empty());
    assert_eq!(state.back_stack.len(), 1);
}

#[test]
fn go_back_is_noop_on_empty_back_stack() {
    // The NTP has no prior page; pressing back must not corrupt
    // current state. Real browsers grey the button out, but the
    // toy keeps the chrome button hover-enabled and relies on this
    // guard for the actual no-op.
    let mut state = make_state("<p>only</p>");
    state.address_input = "only".to_string();
    assert!(state.back_stack.is_empty());

    state.go_back();

    assert_eq!(state.address_input, "only");
    assert!(state.back_stack.is_empty());
    assert!(state.forward_stack.is_empty());
}

#[test]
fn restore_entry_resets_scroll_and_selection() {
    // Restoring a snapshot lands the user at the top of the
    // restored page with the address-bar select-all band cleared.
    // Without the resets, jumping back to a previously deep-
    // scrolled page would start mid-document and the URL bar would
    // appear highlighted as if the user had just pressed Cmd-L.
    let mut state = make_state("<p>start</p>");
    state.scroll_offset = 250.0;
    state.address_bar_selected = true;

    state.restore_entry(HistoryEntry {
        address_input: "restored".to_string(),
        document_html: "<p>restored</p>".to_string(),
        stylesheet: String::new(),
        images: HashMap::new(),
        font_data: Vec::new(),
        font_files: crate::fonts::FontFiles::default(),
        external_scripts: HashMap::new(),
        link_sheets: HashMap::new(),
        current_url: None,
        status_text: String::new(),
        status_color: crate::palette::Tone::Ink,
        content_language: None,
        opener_policy: Default::default(),
        favicon: None,
        due: Default::default(),
    });

    assert_eq!(state.scroll_offset, 0.0);
    assert!(!state.address_bar_selected);
    assert_eq!(state.address_input, "restored");
}

#[test]
fn apply_input_focus_address_bar_flag_selects_existing_text() {
    // Cmd-L (the only producer of `focus_address_bar`) is the
    // "edit the URL" shortcut; both real browsers and this toy
    // select the current URL on focus so the next keystroke
    // replaces it instead of appending to the end.
    let mut state = make_state("");
    state.address_bar_focused = false;
    state.address_bar_selected = false;
    let input = input::WindowInput {
        focus_address_bar: true,
        ..Default::default()
    };

    state.apply_input(&input, 800, 600);

    assert!(state.address_bar_focused);
    assert!(state.address_bar_selected);
}

#[test]
fn apply_input_typed_char_replaces_selection_then_appends() {
    // First keystroke after Cmd-L: the select-all band must clear
    // first, then the char appends to an empty buffer. Without the
    // clear, the user would see their typing concatenated onto the
    // previous URL, which would surprise anyone retyping a fresh
    // address.
    let mut state = make_state("");
    state.address_input = "https://old.example/".to_string();
    state.address_bar_focused = true;
    state.address_bar_selected = true;
    let input = input::WindowInput {
        typed: "a".to_string(),
        ..Default::default()
    };

    state.apply_input(&input, 800, 600);

    assert_eq!(state.address_input, "a");
    assert!(!state.address_bar_selected);
}

#[test]
fn apply_input_subsequent_chars_append_after_selection_cleared() {
    // After the first keystroke cleared select-all, every later
    // char is a plain append. This is the steady-state typing
    // path and exercises the loop boundary inside `apply_input`.
    let mut state = make_state("");
    state.address_input = "ab".to_string();
    state.address_bar_focused = true;
    state.address_bar_selected = false;
    let input = input::WindowInput {
        typed: "cd".to_string(),
        ..Default::default()
    };

    state.apply_input(&input, 800, 600);

    assert_eq!(state.address_input, "abcd");
}

#[test]
fn apply_input_backspace_pops_last_char_when_no_selection() {
    // Backspace with no selection deletes one trailing char; the
    // typed buffer stays empty so a paired typed event doesn't
    // confuse the two paths. Matches the legacy minifb behaviour
    // where Backspace was a level-press with `KeyRepeat::Yes`.
    let mut state = make_state("");
    state.address_input = "abc".to_string();
    state.address_bar_focused = true;
    state.address_bar_selected = false;
    let input = input::WindowInput {
        backspace_pressed: true,
        ..Default::default()
    };

    state.apply_input(&input, 800, 600);

    assert_eq!(state.address_input, "ab");
}

#[test]
fn apply_input_backspace_during_selection_clears_entire_buffer() {
    // With select-all active, Backspace must empty the buffer
    // (not just pop one char). Mirrors the typing-replaces-
    // selection branch — both forms of "first edit after Cmd-L"
    // converge on the same blank-slate state.
    let mut state = make_state("");
    state.address_input = "https://old.example/".to_string();
    state.address_bar_focused = true;
    state.address_bar_selected = true;
    let input = input::WindowInput {
        backspace_pressed: true,
        ..Default::default()
    };

    state.apply_input(&input, 800, 600);

    assert!(state.address_input.is_empty());
    assert!(!state.address_bar_selected);
}

#[test]
fn apply_input_typing_when_address_bar_blurred_does_not_mutate_url() {
    // Keystrokes outside the address bar route to page JS handlers,
    // never to the URL. Without this guard, typing in a search box
    // on the page would also append to the URL bar.
    let mut state = make_state("");
    state.address_input = "untouched".to_string();
    state.address_bar_focused = false;
    let input = input::WindowInput {
        typed: "x".to_string(),
        ..Default::default()
    };

    state.apply_input(&input, 800, 600);

    assert_eq!(state.address_input, "untouched");
}

#[test]
fn apply_input_arrow_down_advances_scroll_by_one_step() {
    // Arrow keys move the page in 24-px increments — the same step
    // size the scroll wheel emits. Matches the legacy `minifb` feel
    // and keeps keyboard navigation at parity with mouse scrolling.
    let mut state = make_state("<div style='height: 5000px'></div>");
    state.scroll_offset = 100.0;
    let input = input::WindowInput {
        move_down: true,
        ..Default::default()
    };

    state.apply_input(&input, 800, 600);

    assert_eq!(state.scroll_offset, 124.0);
}

#[test]
fn apply_input_arrow_up_retreats_scroll_by_one_step() {
    // Symmetric to arrow-down; the offset decreases by the same
    // 24-px constant. Together they pin the page to a uniform
    // keyboard step regardless of mouse vs trackpad scroll deltas.
    let mut state = make_state("<div style='height: 5000px'></div>");
    state.scroll_offset = 100.0;
    let input = input::WindowInput {
        move_up: true,
        ..Default::default()
    };

    state.apply_input(&input, 800, 600);

    assert_eq!(state.scroll_offset, 76.0);
}

#[test]
fn apply_input_scroll_y_subtracts_from_offset_with_24_multiplier() {
    // Mouse-wheel / trackpad scroll arrives as "lines per second"
    // and gets multiplied by 24 px/line to match keyboard arrow
    // distance. The sign flips because positive scroll_y means
    // "wheel pushed up / page goes down" — a one-line spin should
    // *advance* the document.
    let mut state = make_state("<div style='height: 5000px'></div>");
    state.scroll_offset = 200.0;
    let input = input::WindowInput {
        scroll_y: -2.0,
        ..Default::default()
    };

    state.apply_input(&input, 800, 600);

    // -=  (-2.0 * 24.0) → +48 movement
    assert_eq!(state.scroll_offset, 248.0);
}

#[test]
fn apply_input_back_pressed_pops_back_stack() {
    // Cmd-[ / Alt-Left both surface as `back_pressed`. They must
    // walk the history independently of mouse clicks on the
    // chrome back button — keyboard users never touch the
    // chrome strip. Both paths share `go_back`, so this just
    // verifies the wiring from the input bit to the stack pop.
    let mut state = make_state("<p>start</p>");
    state.current_url = net::Url::parse("https://start.test/").ok();
    state.commit_navigation(HistoryEntry {
        address_input: "https://next.test/".to_string(),
        document_html: "<p>next</p>".to_string(),
        stylesheet: String::new(),
        images: HashMap::new(),
        font_data: Vec::new(),
        font_files: crate::fonts::FontFiles::default(),
        external_scripts: HashMap::new(),
        link_sheets: HashMap::new(),
        current_url: net::Url::parse("https://next.test/").ok(),
        status_text: String::new(),
        status_color: crate::palette::Tone::Ink,
        content_language: None,
        opener_policy: Default::default(),
        favicon: None,
        due: Default::default(),
    });
    let input = input::WindowInput {
        back_pressed: true,
        ..Default::default()
    };

    state.apply_input(&input, 800, 600);

    assert_eq!(state.address_input, "https://start.test/");
}

#[test]
fn collect_script_sources_labels_external_scripts_with_src_attr() {
    // External scripts (with a `src`) keep the raw attribute value as
    // the label. The page URL is unused here because the `src` is
    // already a more useful identifier — a developer scanning the
    // log can grep their HTML for the matching tag directly.
    let html = "<script src=\"/static/app.js\"></script>\
                    <script src=\"https://cdn.example.com/lib.js\"></script>";
    let document = crate::html::parse(html).unwrap();
    let mut externals: HashMap<String, String> = HashMap::new();
    externals.insert("/static/app.js".to_string(), "var app = 1;".to_string());
    externals.insert(
        "https://cdn.example.com/lib.js".to_string(),
        "var lib = 2;".to_string(),
    );
    let mut out = Vec::new();
    let mut counter = 0;
    for &root in document.roots() {
        collect_script_sources(
            &document,
            root,
            &externals,
            "https://example.com/page",
            &mut counter,
            &mut out,
        );
    }
    let out: Vec<(String, String)> = out.into_iter().map(|s| (s.source, s.url)).collect();
    assert_eq!(
        out,
        vec![
            ("var app = 1;".to_string(), "/static/app.js".to_string()),
            (
                "var lib = 2;".to_string(),
                "https://cdn.example.com/lib.js".to_string(),
            ),
        ]
    );
}
