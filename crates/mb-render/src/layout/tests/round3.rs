use super::*;

// ---- 5m: min-width / max-width on the legacy path (CSS 2.1 §10.4,
// compat round 3 step 5m). Every case puts `LEGACY` first so the
// container is a boundary leaf (the shape of every real site's
// `<body>`, docs/compat-round3.md 5s). ----

#[test]
fn legacy_max_width_with_auto_margins_centres() {
    let layout = legacy(
        r#"<div class="wrap"><p>x</p></div><div class="text">only text</div>"#,
        ".wrap, .text { max-width: 300px; margin: 0 auto; }",
    );
    for class in ["wrap", "text"] {
        let c = content(&layout, class);
        assert_eq!((c.width, c.x), (300.0, 250.0), "{class}");
    }
}

#[test]
fn legacy_max_width_percent_and_min_wins() {
    let layout = legacy(
        r#"<div class="half">x</div><div class="both">x</div><div class="raise">x</div>"#,
        ".half { max-width: 50%; }
             .both { max-width: 100px; min-width: 200px; }
             .raise { width: 100px; min-width: 150px; }",
    );
    assert_eq!(content(&layout, "half").width, 400.0);
    assert_eq!(content(&layout, "both").width, 200.0);
    assert_eq!(content(&layout, "raise").width, 150.0);
}

#[test]
fn legacy_sizes_respect_border_box() {
    // box-sizing: border-box — `width`, `min-width` and `max-width` all
    // name the border box; the content box is what's left after
    // padding and borders.
    let layout = legacy(
        r#"<div class="w">x</div><div class="max">x</div><div class="min">x</div>"#,
        "div { box-sizing: border-box; padding: 0 20px; border: 5px solid; }
             .w { width: 300px; }
             .max { max-width: 300px; }
             .min { width: 10px; min-width: 100px; }",
    );
    assert_eq!(content(&layout, "w").width, 250.0);
    assert_eq!(content(&layout, "max").width, 250.0);
    assert_eq!(content(&layout, "min").width, 50.0);
}

#[test]
fn legacy_shrink_to_fit_boxes_are_clamped() {
    // Floats, inline-blocks and absolutes size shrink-to-fit, then
    // clamp: a long text stops at max-width, a short one grows to
    // min-width.
    let long = "word ".repeat(40);
    let layout = legacy(
        &format!(
            r#"<div class="fl">{long}</div><div class="fs">x</div>
                   <span class="ib">{long}</span><span class="is">x</span>
                   <div class="ab">{long}</div>"#
        ),
        ".fl, .fs { float: left; }
             .ib, .is { display: inline-block; }
             .ab { position: absolute; }
             .fl, .ib, .ab { max-width: 120px; }
             .fs, .is { min-width: 150px; }",
    );
    for class in ["fl", "ib", "ab"] {
        assert_eq!(content(&layout, class).width, 120.0, "{class}");
    }
    for class in ["fs", "is"] {
        assert_eq!(content(&layout, class).width, 150.0, "{class}");
    }
}

#[test]
fn legacy_flex_items_respect_min_and_max_width() {
    // A capped item freezes at its max and the others share the rest
    // (CSS Flexbox §9.7); a min-width item doesn't shrink below it.
    let layout = legacy(
        r#"<div class="row"><div class="a">x</div><div class="b">x</div><div class="c">x</div></div>
               <div class="tight"><div class="m">x</div><div class="n">x</div></div>"#,
        ".row, .tight { display: flex; width: 600px; }
             .row > div { flex: 1; }
             .a { max-width: 100px; }
             .tight > div { width: 400px; }
             .m { min-width: 350px; }",
    );
    assert_eq!(content(&layout, "a").width, 100.0);
    assert_eq!(content(&layout, "b").width, 250.0);
    assert_eq!(content(&layout, "c").width, 250.0);
    assert_eq!(content(&layout, "m").width, 350.0);
    assert_eq!(content(&layout, "n").width, 250.0);
}

#[test]
fn legacy_grid_item_stretch_stops_at_max_width() {
    let layout = legacy(
        r#"<div class="g"><div class="cap">x</div><div class="free">x</div></div>"#,
        ".g { display: grid; grid-template-columns: 1fr 1fr; width: 600px; }
             .cap { max-width: 120px; }",
    );
    assert_eq!(content(&layout, "cap").width, 120.0);
    assert_eq!(content(&layout, "free").width, 300.0);
}

#[test]
fn legacy_table_width_is_clamped() {
    let layout = legacy(
        r#"<table class="t"><tr><td>x</td></tr></table>"#,
        ".t { width: 100%; max-width: 200px; }",
    );
    assert_eq!(content(&layout, "t").width, 200.0);
}

// ---- 5a: calc() in layout (compat round 3 step 5a). Each case runs on
// the taffy path (no `LEGACY`) and the legacy path; option (b) of the
// 5s spike sends a `%` calc box (and its parent) to the legacy path,
// so both must agree. ----

#[test]
fn width_calc_percent_minus_px() {
    both(
        r#"<div class="box"><div class="c">x</div><div class="d"><p>y</p></div></div>"#,
        ".box { width: 200px } .c, .d { width: calc(100% - 16px) }",
        800.0,
        |layout, label| {
            assert_eq!(content(layout, "c").width, 184.0, "{label}");
            assert_eq!(content(layout, "d").width, 184.0, "{label}");
        },
    );
}

#[test]
fn margin_calc_of_vars() {
    both(
        r#"<div class="box"><div class="c"><p>x</p></div></div>"#,
        ".box { width: 200px; --g: 8px } .c { margin-left: calc(var(--g) * 2 + 10%) }",
        800.0,
        |layout, label| {
            let c = content(layout, "c");
            let x0 = content(layout, "box").x;
            assert_eq!((c.x - x0, c.width), (36.0, 164.0), "{label}");
        },
    );
}

#[test]
fn clamp_respects_bounds() {
    both(
        r#"<div class="s"><div class="c a">x</div></div><div class="m"><div class="c b">x</div></div><div class="l"><div class="c z">x</div></div>"#,
        ".s { width: 100px } .m { width: 400px } .l { width: 1000px }
             .c { width: clamp(150px, 50%, 300px) }",
        1280.0,
        |layout, label| {
            assert_eq!(content(layout, "a").width, 150.0, "{label}");
            assert_eq!(content(layout, "b").width, 200.0, "{label}");
            assert_eq!(content(layout, "z").width, 300.0, "{label}");
        },
    );
}

#[test]
fn flex_basis_percent_uses_main_axis() {
    both(
        r#"<div class="row"><div class="r">x</div><div>y</div></div><div class="col"><div class="k">x</div><div>y</div></div>"#,
        ".row { display: flex; width: 600px } .r { flex: 0 0 calc(50% - 10px) }
             .col { display: flex; flex-direction: column; height: 400px; width: 100px }
             .k { flex: 0 0 calc(50% + 10px) }",
        800.0,
        |layout, label| {
            assert_eq!(content(layout, "r").width, 290.0, "{label}");
            assert_eq!(content(layout, "k").height, 210.0, "{label}");
        },
    );
}

#[test]
fn calc_width_on_flex_container_resolves() {
    // The 5s reference case: on the taffy path the container (it has a
    // `%` calc) goes to the legacy path, which resolves it.
    for (viewport, width, x) in [(1280.0, 1200.0, 40.0), (768.0, 736.0, 16.0)] {
        for grid in [false, true] {
            let display = if grid {
                "display: grid; grid-template-columns: 1fr 1fr"
            } else {
                "display: flex"
            };
            both(
                r#"<div class="f"><div class="i">a</div><div class="j">b</div></div>"#,
                &format!(
                    ".f {{ {display}; width: min(100% - 32px, 1200px); margin: 0 auto }}
                         .f > div {{ flex: 1 }}"
                ),
                viewport,
                |layout, label| {
                    let f = content(layout, "f");
                    assert_eq!((f.width, f.x), (width, x), "{label} grid={grid} {viewport}");
                    assert_eq!(
                        content(layout, "i").width,
                        width / 2.0,
                        "{label} grid={grid}"
                    );
                },
            );
        }
    }
}

#[test]
fn explicit_width_check_accepts_calc() {
    // A grid item with a calc width is not stretched to its area, and a
    // flex column item with one is not stretched across: "has a width"
    // must not be `matches!(Value::Length)` (which reads a calc as auto).
    both(
        r#"<div class="g"><div class="gi">x</div><div>y</div></div><div class="col"><div class="ci">x</div></div>"#,
        ".g { display: grid; grid-template-columns: 1fr 1fr; width: 600px }
             .gi { width: calc(50% - 10px) }
             .col { display: flex; flex-direction: column; width: 400px }
             .ci { width: calc(25% + 4px) }",
        800.0,
        |layout, label| {
            assert_eq!(content(layout, "gi").width, 140.0, "{label}");
            assert_eq!(content(layout, "ci").width, 104.0, "{label}");
        },
    );
}

#[test]
fn viewport_units_lay_out() {
    both(
        r#"<div class="v">x</div>"#,
        // `page` styles at the default 1280×800 viewport.
        ".v { width: 50vw; height: calc(50vh - 10px) }",
        1280.0,
        |layout, label| {
            let v = content(layout, "v");
            assert_eq!((v.width, v.height), (640.0, 390.0), "{label}");
        },
    );
}

// ---- 5b: grid track functions (compat round 3 step 5b) ----

fn grid_items(n: usize) -> String {
    let items: String = (0..n)
        .map(|i| format!(r#"<div class="i{i}">x</div>"#))
        .collect();
    format!(r#"<div class="g">{items}</div>"#)
}

#[test]
fn grid_repeat_n() {
    both(
        &grid_items(3),
        ".g { display: grid; width: 600px; grid-template-columns: repeat(3, 1fr) }",
        800.0,
        |l, label| {
            for i in 0..3 {
                let c = content(l, &format!("i{i}"));
                assert_eq!(
                    (c.width, c.x - content(l, "g").x),
                    (200.0, 200.0 * i as f32),
                    "{label} {i}"
                );
            }
        },
    );
}

#[test]
fn grid_repeat_auto_fill_count_includes_gap() {
    // 500px with a 20px gap: four 100px columns fit (4·100 + 3·20 =
    // 460), five don't (560) — the fifth item wraps.
    both(
        &grid_items(5),
        ".g { display: grid; width: 500px; column-gap: 20px; grid-template-columns: repeat(auto-fill, 100px) }",
        800.0,
        |l, label| {
            let x0 = content(l, "g").x;
            assert_eq!(content(l, "i3").x - x0, 360.0, "{label}");
            assert_eq!(content(l, "i4").x - x0, 0.0, "{label}");
            assert!(content(l, "i4").y > content(l, "i0").y, "{label}");
        },
    );
}

#[test]
fn grid_auto_fit_collapses_empty() {
    // Five 100px-minimum tracks fit in 500px; with two items `auto-fill`
    // keeps all five (100 each), `auto-fit` collapses the three empty
    // ones so the two items share the row.
    for (kind, width) in [("auto-fill", 100.0), ("auto-fit", 250.0)] {
        both(
            &grid_items(2),
            &format!(
                ".g {{ display: grid; width: 500px; grid-template-columns: repeat({kind}, minmax(100px, 1fr)) }}"
            ),
            800.0,
            |l, label| {
                assert_eq!(content(l, "i0").width, width, "{label} {kind}");
                assert_eq!(
                    content(l, "i1").x - content(l, "g").x,
                    width,
                    "{label} {kind}"
                );
            },
        );
    }
}

#[test]
fn grid_fit_content_caps_track() {
    let long = "word ".repeat(40);
    both(
        &format!(
            r#"<div class="g"><div class="a">{long}</div><div class="b">x</div></div><div class="h"><div class="c">x</div><div>y</div></div>"#
        ),
        ".g, .h { display: grid; width: 600px; grid-template-columns: fit-content(150px) 1fr }",
        800.0,
        |l, label| {
            assert_eq!(content(l, "a").width, 150.0, "{label}");
            assert_eq!(content(l, "b").width, 450.0, "{label}");
            assert!(
                content(l, "c").width < 50.0,
                "{label}: {}",
                content(l, "c").width
            );
        },
    );
}

#[test]
fn grid_area_name_resolves_against_line_names() {
    // mdn's layout: columns named by lines, items placed with
    // `grid-area: <name>` (its `<name>-start` / `<name>-end` lines),
    // the column list coming through a custom property.
    both(
        r#"<div class="g"><div class="c">x</div><div class="s">y</div></div>"#,
        ".g { display: grid; width: 600px;
                  --cols: [full-start side-start] 100px [side-end] 20px [content-start] 1fr [content-end full-end];
                  grid-template-columns: var(--cols) }
             .c { grid-area: content } .s { grid-area: side }",
        800.0,
        |l, label| {
            let x0 = content(l, "g").x;
            let (c, s) = (content(l, "c"), content(l, "s"));
            assert_eq!((c.x - x0, c.width), (120.0, 480.0), "{label}");
            assert_eq!((s.x - x0, s.width), (0.0, 100.0), "{label}");
            assert_eq!(c.y, s.y, "{label}: same row");
        },
    );
}

#[test]
fn grid_calc_track() {
    both(
        &grid_items(2),
        ".g { display: grid; width: 600px; column-gap: 32px; grid-template-columns: repeat(2, calc(50% - 16px)) }",
        800.0,
        |l, label| {
            assert_eq!(content(l, "i0").width, 284.0, "{label}");
            assert_eq!(content(l, "i1").x - content(l, "g").x, 316.0, "{label}");
        },
    );
}

// ---- 5f: two bugs found in step 5a (compat round 3 step 5f) ----

#[test]
fn percent_width_in_a_max_content_probe_does_not_reach_the_proxy() {
    // Layout fuzzer seed 26412, shrunk by hand: a flex item that must
    // not shrink is sized by a max-content probe, which lays the legacy
    // leaf out against a 1e6 proxy width — and `width: 100%` of the
    // proxy came back as the item's content size. The page was
    // 1,000,000px wide (6,000,200 nested). A percentage width is cyclic
    // there and behaves as `auto` (CSS Sizing 3 §5.2.1, like `%`
    // padding — F1b).
    let layout = page(
        r#"<div class="f"><img class="m" width="100%"></div><div class="f"><div class="t" style="width: 50%">x</div></div><div class="f"><div class="u" style="width: calc(50% + 1px)">x</div></div>"#,
        "body, .f { display: flex; flex-shrink: 0 }",
        (800.0, 600.0),
    );
    assert!(
        widest_box(&layout) <= 800.0,
        "widest {}",
        widest_box(&layout)
    );
    for class in ["m", "t", "u"] {
        assert!(
            content(&layout, class).width < 800.0,
            "{class}: {}",
            content(&layout, class).width
        );
    }
}

#[test]
fn boundary_container_max_content_is_not_the_proxy_width() {
    // The rest of seed 26412: a block-level boundary leaf (here a flex
    // container made a boundary by a child's `top: 0%`, and nested
    // tables) laid out against the 1e6 max-content proxy fills it — its
    // width *was* the proxy, reported as its max-content size. Inline
    // leaves were re-measured by their lines (F11); now any proxy-filled
    // leaf reports its shrink-to-fit content width.
    let layout = page(
        r#"<div class="f"><div class="b"><p style="top: 0%">x</p></div></div>
               <div class="f"><table><tr><td><table><tr><td>w</td></tr></table></td></tr></table></div>"#,
        "body, .f, .b { display: flex; flex-shrink: 0 }",
        (800.0, 600.0),
    );
    assert!(
        widest_box(&layout) <= 800.0,
        "widest {}",
        widest_box(&layout)
    );
    // The seed itself, shrunk: every element a non-shrinking flex box.
    let layout = page(
        r#"<table><td><form><table><span><img width="100%"></span><td><table><table><img>w</table></table>,</td> 안녕<li><ul style="clear: right"></ul></li><ul style="top: 0%"></ul></table></form></td></table>"#,
        "* { display: flex !important; flex-shrink: 0 !important }",
        (800.0, 600.0),
    );
    assert!(
        widest_box(&layout) <= 800.0,
        "widest {}",
        widest_box(&layout)
    );
}

#[test]
fn boundary_leaf_percent_width_resolves_once() {
    // On the taffy path a boundary leaf (inline content) with a `%`
    // width was sized twice: taffy resolved 26% of the container, then
    // handed that width to the legacy layout as the *parent* width,
    // which took 26% again (400 → 104 → 27).
    let layout = page(
        r#"<div class="col"><div class="a">x</div></div><div class="blk"><div class="b">x</div><div class="c">x</div></div>"#,
        ".col { display: flex; flex-direction: column; width: 400px }
             .a { width: 26% }
             .blk { width: 400px }
             .b { width: 50% }
             .c { width: 50%; box-sizing: border-box; padding: 0 10px; margin-left: 10% }",
        (800.0, 600.0),
    );
    assert_eq!(content(&layout, "a").width, 104.0);
    assert_eq!(content(&layout, "b").width, 200.0);
    let c = content(&layout, "c");
    assert_eq!(c.width, 180.0);
    assert_eq!(
        c.x - content(&layout, "blk").x,
        50.0,
        "10% margin of 400 + 10px padding"
    );
}
