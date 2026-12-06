use super::*;

// ---- Live QA 2026-12-06 (docs/live-qa-2026-12-06.md): the causes the
// diagnosis confirmed, each as a synthetic page that fails today. All
// `#[ignore]` until round 7 picks them up — no engine change came with
// the diagnosis. Run them with `--ignored`. ----

fn texts(commands: &[render::DisplayCommand]) -> Vec<render::TextCommand> {
    let mut out = Vec::new();
    render::walk_commands(commands, &mut |c| {
        if let render::DisplayCommand::Text(t) = c {
            out.push(t.clone());
        }
    });
    out
}

fn rect_of(b: &mut BrowserState, selector: &str) -> (f32, f32, f32, f32) {
    let r = act_js(
        b,
        &format!(
            "var r = document.querySelector({selector:?}).getBoundingClientRect(); \
             [r.x, r.y, r.width, r.height].join(',')"
        ),
    );
    let v: Vec<f32> = r
        .trim_matches('"')
        .split(',')
        .map(|s| s.parse().unwrap())
        .collect();
    (v[0], v[1], v[2], v[3])
}

/// Problem 5 (google): the page's own keydown handler cancels Enter in the
/// search `<textarea>` and calls `form.submit()` — which we don't have, so
/// the guarded call (`f.submit && f.submit()`) silently does nothing.
#[test]
fn script_submit_from_enter_handler_navigates() {
    let mut b = act_page(concat!(
        r#"<form id="f" action="/search" method="get"><textarea id="q" name="q"></textarea></form>"#,
        "<script>var f = document.querySelector('form');",
        "f.addEventListener('keydown', function (e) {",
        "  if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); f.submit && f.submit(); } });",
        "</script>",
    ));
    assert_eq!(
        act_js(
            &mut b,
            "[typeof f.submit, typeof f.requestSubmit, !!document.getElementById('q').form, typeof document.forms].join()"
        ),
        "\"function,function,true,object\""
    );
    act_focus(&mut b, "q");
    act_key(
        &mut b,
        input::WindowInput {
            typed: "abc".into(),
            ..input::WindowInput::default()
        },
    );
    act_key(
        &mut b,
        input::WindowInput {
            enter_pressed: true,
            ..input::WindowInput::default()
        },
    );
    frame(&mut b);
    // The request leaves (the address bar shows its URL the same frame);
    // the test port refuses it, so `current_url` never gets there.
    assert!(
        b.address_input.ends_with("/search?q=abc"),
        "{}",
        b.address_input
    );
}

/// Problem 1 (naver): `nlog2` — a static import of both body modules —
/// throws `FormData is not defined` while it evaluates, so the whole
/// module graph (the page) never runs. The minimal surface a logger uses.
#[test]
#[ignore = "live-qa 1: FormData / Blob / navigator.sendBeacon / global Headers missing"]
fn logger_globals_exist() {
    let mut b = act_page(r#"<form id="f"><input name="q" value="v"></form>"#);
    assert_eq!(
        act_js(
            &mut b,
            "[typeof FormData, typeof Blob, typeof navigator.sendBeacon, typeof Headers].join()"
        ),
        "\"function,function,function,function\""
    );
    assert_eq!(
        act_js(
            &mut b,
            "var d = new FormData(document.getElementById('f')); d.append('k', '1'); \
             var blob = new Blob(['ab', 'c'], { type: 'text/plain' }); \
             [d.get('q'), d.get('k'), blob.size, blob.type].join()"
        ),
        "\"v,1,3,text/plain\""
    );
}

/// Problems 2 and 5 (naver box 92px tall, google "로그인" pill 60px): a
/// block's `box-sizing: border-box` applies to its width but not its
/// height / min-height (`layout/properties.rs` `definite_height`).
#[test]
fn border_box_height_includes_padding_and_border() {
    let mut b = act_page_css(
        r#"<div id="h" class="bb">a</div><div id="m" class="bb mh">b</div>"#,
        ".bb { display: block; box-sizing: border-box; width: 100px; padding: 10px; border: 2px solid; }
         #h { height: 50px; }  #m { height: auto; min-height: 40px; line-height: 10px; }",
    );
    let (_, _, w, h) = rect_of(&mut b, "#h");
    assert_eq!((w, h), (100.0, 50.0));
    let (_, _, _, mh) = rect_of(&mut b, "#m");
    assert_eq!(mh, 40.0, "min-height names the border box too");
}

/// Problem 2 (naver): the caret and the composition underline sit at the
/// untransformed layout box — `.search_area { left: 50%; transform:
/// translate(-50%) }` put them 353px right of the painted text.
#[test]
#[ignore = "live-qa 2: caret/IME rect ignores ancestor transform (view/caret.rs)"]
fn caret_follows_a_transformed_field() {
    let mut b = act_page_css(
        r#"<div class="wrap"><input id="q" value="abc"></div>"#,
        ".wrap { position: absolute; left: 400px; top: 0; width: 300px; transform: translate(-50%); }
         #q { width: 300px; padding: 0; border: 0; font-size: 20px; }",
    );
    act_focus(&mut b, "q");
    let commands = b.display_list(800, 600, &input::WindowInput::default());
    let text = texts(&commands)
        .into_iter()
        .find(|t| t.text == "abc")
        .expect("the value paints");
    let caret = b.ime_request().cursor.expect("a caret rect");
    let end = text.x + render::measure_text_width("abc", text.font_size);
    assert!(
        (caret.x - end).abs() < 2.0,
        "caret x {} vs painted text end {end}",
        caret.x
    );
}

/// Problem 2: the caret's y is the content box top, the value's glyph row
/// is centred in it (`display_list.rs` half-leading) — 19px apart on naver.
#[test]
#[ignore = "live-qa 2: caret/underline y not centred like the painted value"]
fn caret_row_matches_the_value_row() {
    let mut b = act_page_css(
        r#"<input id="q" value="abc">"#,
        "#q { height: 60px; padding: 0; border: 0; font-size: 20px; }",
    );
    act_focus(&mut b, "q");
    let commands = b.display_list(800, 600, &input::WindowInput::default());
    let text = texts(&commands)
        .into_iter()
        .find(|t| t.text == "abc")
        .expect("the value paints");
    let caret = b.ime_request().cursor.expect("a caret rect");
    assert!(
        (caret.y - text.y).abs() <= 2.0,
        "caret y {} vs text y {}",
        caret.y,
        text.y
    );
}

/// Problem 5 (google): `<input type=submit value="Google 검색">` paints its
/// box but never its label (`field_display_value` returns None for button
/// types and nothing else draws it).
#[test]
fn submit_input_paints_its_label() {
    let mut b = act_page(r#"<form><input type="submit" value="Go search"></form>"#);
    let commands = b.display_list(800, 600, &input::WindowInput::default());
    assert!(
        texts(&commands)
            .iter()
            .any(|t| t.text.contains("Go search")),
        "no label text"
    );
}

/// Problem 3 class (enwiki footer, 9 links on one spot): floats among
/// whitespace text take the inline-flow path, which puts every float at
/// the container's content origin at full width (`layout/inline.rs` float
/// MVP) instead of side by side.
#[test]
#[ignore = "live-qa 3: floats in an inline-flow container overlap at the content origin"]
fn floats_between_whitespace_sit_side_by_side() {
    let mut b = act_page_css(
        "<ul id=\"u\">\n\t<li id=\"a\">Privacy policy</li>\n\t<li id=\"b\">About</li>\n</ul>",
        "ul { margin: 0; padding: 0; list-style: none; } li { float: left; margin-right: 10px; height: auto; }",
    );
    let (ax, _, aw, _) = rect_of(&mut b, "#a");
    let (bx, _, _, _) = rect_of(&mut b, "#b");
    assert!(aw < 400.0, "a float shrinks to fit, got {aw}");
    assert!(
        bx >= ax + aw,
        "second float after the first: {bx} vs {}",
        ax + aw
    );
}

/// Problem 5 (google "Google 정보"/"스토어" on two lines): a `width: 100%`
/// descendant makes a flex item's content size the whole line, so
/// flex-shrink squeezes its siblings (Chrome: a cyclic percentage is auto
/// for the intrinsic size).
#[test]
#[ignore = "live-qa 5: percentage width inside shrink-to-fit sizes the flex item to the line"]
fn percent_width_descendant_does_not_squeeze_flex_siblings() {
    let html = |inner: &str| {
        format!(
            r#"<div class="n"><a class="w" id="l">Google about</a><div class="g"><div><header class="{inner}"><span>Gmail</span></header></div></div></div>"#
        )
    };
    let css = ".n { display: flex; } a.w { display: inline-block; height: auto; padding: 5px; }
               .g { display: inline-block; flex-grow: 1; } .full { display: flex; width: 100%; }";
    let mut plain = act_page_css(&html("auto"), css);
    let mut full = act_page_css(&html("full"), css);
    assert_eq!(rect_of(&mut full, "#l").2, rect_of(&mut plain, "#l").2);
}

/// Problem 3 candidate: `text-indent` is parsed but never applied, so
/// image-replacement text (`text-indent: -9999px`) paints in place.
#[test]
#[ignore = "live-qa 3: text-indent not applied"]
fn text_indent_moves_the_first_line() {
    let mut b = act_page_css(
        r#"<p id="p">Hidden label</p>"#,
        "#p { text-indent: -9999px; height: auto; }",
    );
    let commands = b.display_list(800, 600, &input::WindowInput::default());
    let t = texts(&commands)
        .into_iter()
        .find(|t| t.text.contains("Hidden"))
        .expect("text");
    assert!(t.x < -9000.0, "x {}", t.x);
}

/// Problem 2 aside: `getBoundingClientRect` ignores `transform` (naver's
/// field reports x=738 where it paints at 385) — scripts and the agent's
/// click point miss transformed boxes.
#[test]
#[ignore = "live-qa 2: getBoundingClientRect ignores transform"]
fn bounding_rect_includes_translate() {
    let mut b = act_page_css(
        r#"<div id="t">x</div>"#,
        "#t { position: absolute; left: 400px; top: 0; width: 200px; transform: translate(-50%); }",
    );
    assert_eq!(rect_of(&mut b, "#t").0, 300.0);
}

/// Round 7 1b: a button-type `<input>`'s label is centred both ways, keeps
/// its spaces, sizes an `auto`-width box, and falls back to the default
/// label; `type=button` without a value paints nothing.
#[test]
fn button_inputs_center_their_labels() {
    let mut b = act_page_css(
        concat!(
            r#"<input id="s" type="submit" value="Go  search">"#,
            r#"<input id="r" type="reset"><input id="n" type="button">"#,
            r#"<input id="w" type="submit" value="Wide">"#,
        ),
        "input { display: inline-block; font-size: 20px; height: 40px; padding: 0; border: 0; }
         #w { width: 200px; }",
    );
    let commands = b.display_list(800, 600, &input::WindowInput::default());
    let all = texts(&commands);
    let label = all
        .iter()
        .find(|t| t.text == "Go  search")
        .expect("label with both spaces");
    assert!(all.iter().any(|t| t.text == "Reset"), "default label");
    let (sx, sy, sw, sh) = rect_of(&mut b, "#s");
    let width = render::measure_text_width("Go  search", 20.0);
    assert!(
        (sw - width).abs() < 1.0,
        "auto width = label {sw} vs {width}"
    );
    assert!(
        (label.x - sx).abs() < 1.0,
        "label at the box's left: {}",
        label.x
    );
    // The display list is in window coordinates: the page starts below
    // the chrome strip.
    assert!(
        (label.y - CHROME_HEIGHT - (sy + (sh - 20.0) / 2.0)).abs() < 1.0,
        "vertically centred: {} in {sy}+{sh}",
        label.y - CHROME_HEIGHT
    );
    let wide = all.iter().find(|t| t.text == "Wide").expect("label");
    let (wx, _, ww, _) = rect_of(&mut b, "#w");
    let w = render::measure_text_width("Wide", 20.0);
    assert!(
        (wide.x - (wx + (ww - w) / 2.0)).abs() < 1.0,
        "centred in a 200px box: {} vs {}",
        wide.x,
        wx + (ww - w) / 2.0
    );
    let (_, _, nw, _) = rect_of(&mut b, "#n");
    assert!(nw < 1.0, "empty type=button is as wide as no label: {nw}");
}

/// Round 7 1c: `box-sizing: border-box` names the border box for every
/// vertical size, in each layout path — naver's inline-block search field
/// (58px, was 92), a `max-height`, a flex item, an `aspect-ratio` box with
/// a definite height, and a percentage height.
#[test]
fn border_box_heights_in_each_layout_path() {
    let mut b = act_page_css(
        concat!(
            r#"<span><input id="q" class="bb"></span>"#,
            r#"<div id="max" class="bb">tall<br>tall<br>tall<br>tall<br>tall</div>"#,
            r#"<div class="flex"><div id="item" class="bb">x</div></div>"#,
            r#"<div id="ratio" class="bb"></div>"#,
            r#"<div class="parent"><div id="pct" class="bb"></div></div>"#,
        ),
        ".bb { box-sizing: border-box; padding: 10px 0 7px; border: 2px solid; }
         #q { display: inline-block; height: 58px; padding: 15px 0 15px; border: 2px solid; }
         #max { display: block; height: auto; max-height: 40px; line-height: 20px; overflow: hidden; }
         .flex { display: flex; } #item { height: 50px; }
         #ratio { display: inline-block; height: 60px; width: auto; aspect-ratio: 2; }
         .parent { display: block; height: 200px; } #pct { display: block; height: 50%; }",
    );
    assert_eq!(rect_of(&mut b, "#q").3, 58.0, "inline-block input");
    assert_eq!(rect_of(&mut b, "#max").3, 40.0, "max-height");
    assert_eq!(rect_of(&mut b, "#item").3, 50.0, "flex item");
    let (_, _, rw, rh) = rect_of(&mut b, "#ratio");
    assert_eq!(
        (rw, rh),
        (120.0, 60.0),
        "the ratio holds for the border box"
    );
    assert_eq!(rect_of(&mut b, "#pct").3, 100.0, "percentage height");
}

/// Padding and borders taller than a border-box height: the content box is
/// 0, the box as tall as its padding and borders (CSS — never negative).
#[test]
fn border_box_height_smaller_than_its_edges() {
    let mut b = act_page_css(
        r#"<div id="h">x</div>"#,
        "#h { display: block; box-sizing: border-box; height: 10px; padding: 8px 0; border: 1px solid; }",
    );
    assert_eq!(rect_of(&mut b, "#h").3, 18.0);
}
