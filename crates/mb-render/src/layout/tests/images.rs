// `<img>` boxes at their picture's natural size and ratio (WPT
// `flex-aspect-ratio-img-*`): before, every image without size attributes
// was laid out 200×150 whatever it showed.

use std::collections::HashMap;

use super::*;
use crate::layout::with_natural_image_sizes;
use crate::resource::LoadedImage;
use crate::url::Url;

/// `page` with `http://t/a.png` loaded as a `width`×`height` picture.
fn page_with_image(body: &str, css: &str, width: usize, height: usize) -> LayoutBox {
    let url = Url::parse("http://t/a.png").unwrap();
    let image = LoadedImage {
        natural: None,
        url: url.clone(),
        width,
        height,
        pixels: crate::resource::Pixels::opaque(width, &vec![0; width * height]).unwrap(),
        access: Default::default(),
    };
    let images = HashMap::from([(url.to_string(), image)]);
    let base = Url::parse("http://t/page.html").unwrap();
    with_natural_image_sizes(&images, Some(&base), Default::default(), || {
        page(body, css, (800.0, 600.0))
    })
}

fn size(layout: &LayoutBox, class: &str) -> (f32, f32) {
    let content = by_class(layout, class).dimensions.content;
    (content.width, content.height)
}

#[test]
fn an_image_takes_its_pictures_size_and_ratio() {
    for legacy in ["", LEGACY] {
        let cases = [
            // Natural size; a relative `src` resolves like paint's key.
            ("", (100.0, 50.0)),
            // One side given: the other follows the ratio.
            ("height: 20px;", (40.0, 20.0)),
            ("width: 30px;", (30.0, 15.0)),
            // A height limit moves the width through the ratio (CSS 2.1 §10.4).
            ("max-height: 25px;", (50.0, 25.0)),
            ("max-width: 60px;", (60.0, 30.0)),
        ];
        for (css, expected) in cases {
            let layout = page_with_image(
                &format!(
                    r#"<div><img class="i" src="a.png" style="display: block; {css}">{legacy}</div>"#
                ),
                "",
                100,
                50,
            );
            assert_eq!(
                size(&layout, "i"),
                expected,
                "{css} legacy={}",
                !legacy.is_empty()
            );
        }
    }
}

#[test]
fn an_image_still_loading_keeps_its_attribute_ratio() {
    // No picture yet: the `width`/`height` attributes give the ratio
    // (HTML's `aspect-ratio: auto w / h`), so `width: 100px` halves the
    // 200×100 box instead of keeping its 100px height.
    let layout = page(
        r#"<img class="i" src="b.png" width="200" height="100" style="display: block; width: 100px; height: auto">"#,
        "",
        (800.0, 600.0),
    );
    assert_eq!(size(&layout, "i"), (100.0, 50.0));
    // Nothing at all: the 200×150 placeholder, as before.
    let layout = page(
        r#"<img class="i" src="b.png" style="display: block">"#,
        "",
        (800.0, 600.0),
    );
    assert_eq!(size(&layout, "i"), (200.0, 150.0));
}

#[test]
fn a_stretched_flex_image_takes_its_width_from_the_line_height() {
    // A single-line row with a definite height stretches the image to it;
    // its base size comes from that height through the ratio (css-flexbox
    // §9.2 3B), so a 200×200 picture in a 100px row is 100 wide.
    for legacy in ["", LEGACY] {
        let layout = page_with_image(
            &format!(r#"<div class="row"><img class="i" src="a.png">{legacy}</div>"#),
            ".row { display: flex; width: 150px; height: 100px; } \
             .i { min-width: 0; flex-shrink: 0; }",
            200,
            200,
        );
        assert_eq!(
            size(&layout, "i"),
            (100.0, 100.0),
            "legacy={}",
            !legacy.is_empty()
        );
    }
}

#[test]
fn a_pictures_ratio_holds_for_its_content_box_under_border_box_sizing() {
    // A natural ratio is the content box's: 100px border box, 10px
    // padding → 80 wide, 40 tall (Codex review on PR #6 — 30 before).
    for legacy in ["", LEGACY] {
        let layout = page_with_image(
            &format!(
                r#"<div><img class="i" src="a.png" style="display: block; width: 100px; height: auto; padding: 10px; box-sizing: border-box">{legacy}</div>"#
            ),
            "",
            100,
            50,
        );
        assert_eq!(
            size(&layout, "i"),
            (80.0, 40.0),
            "legacy={}",
            !legacy.is_empty()
        );
    }
}

#[test]
fn a_flex_row_reserves_an_images_ratio_width() {
    // `height: 20px` on a 100×50 picture: 40 wide, and its next item
    // starts there — taffy used to reserve the natural 100 (Codex review
    // on PR #6).
    let layout = page_with_image(
        r#"<div class="row"><img class="i" src="a.png" style="display: block; height: 20px; flex-shrink: 0"><div class="next"></div></div>"#,
        ".row { display: flex; } .next { width: 10px; height: 10px; }",
        100,
        50,
    );
    assert_eq!(size(&layout, "i"), (40.0, 20.0));
    assert_eq!(by_class(&layout, "next").dimensions.content.x, 40.0);
}

#[test]
fn a_stretched_ratio_item_goes_through_its_border_box() {
    // `aspect-ratio: 2` under `box-sizing: border-box` in a 100px row: the
    // 100px-tall border box is 200 wide, so the content is 180 (Codex
    // review on PR #6 — 160 before). The legacy flex's transfer; taffy
    // sizes such an item itself.
    {
        let legacy = LEGACY;
        let layout = page(
            &format!(r#"<div class="row"><div class="i"></div>{legacy}</div>"#),
            ".row { display: flex; height: 100px; } \
             .i { aspect-ratio: 2; box-sizing: border-box; padding: 10px; flex-shrink: 0; }",
            (800.0, 600.0),
        );
        assert_eq!(size(&layout, "i").0, 180.0);
    }
}

#[test]
fn a_flex_row_reserves_a_padded_images_border_box() {
    // A content-box picture 100 wide with 10px padding is 120 wide: its
    // next item starts there, not at 100 (Codex review on PR #6).
    let layout = page_with_image(
        r#"<div class="row"><img class="i" src="a.png" style="display: block; width: 100px; height: 50px; padding: 10px; flex-shrink: 0"><div class="next"></div></div>"#,
        ".row { display: flex; } .next { width: 10px; height: 10px; }",
        100,
        50,
    );
    assert_eq!(size(&layout, "i"), (100.0, 50.0));
    assert_eq!(by_class(&layout, "next").dimensions.content.x, 120.0);
}

#[test]
fn a_percentage_height_image_reserves_its_width_in_its_own_row() {
    // `height: 50%` of a 200px row is 100, so a 200×100 picture is 200 wide
    // — taffy reserved 600 (50% of the 600px viewport through the ratio,
    // read before the row's height was in scope; Codex review on PR #6).
    let layout = page_with_image(
        r#"<div class="row"><img class="i" src="a.png" style="display: block; height: 50%; flex-shrink: 0"><div class="next"></div></div>"#,
        ".row { display: flex; height: 200px; } .next { width: 10px; height: 10px; }",
        200,
        100,
    );
    assert_eq!(size(&layout, "i"), (200.0, 100.0));
    assert_eq!(by_class(&layout, "next").dimensions.content.x, 200.0);
}

#[test]
fn an_svgs_own_size_wins_over_its_raster() {
    // An SVG is rastered at a rounded-up (or capped) size; layout reads its
    // own: a 100×0.5 SVG drawn 200 wide is 1 tall, not 2 (Codex review on
    // PR #6).
    let url = Url::parse("http://t/a.svg").unwrap();
    let image = LoadedImage {
        url: url.clone(),
        width: 100,
        height: 1,
        natural: Some((100.0, 0.5)),
        pixels: crate::resource::Pixels::opaque(100, &[0; 100]).unwrap(),
        access: Default::default(),
    };
    let images = HashMap::from([(url.to_string(), image)]);
    let base = Url::parse("http://t/page.html").unwrap();
    let layout = with_natural_image_sizes(&images, Some(&base), Default::default(), || {
        page(
            r#"<img class="i" src="a.svg" style="display: block; width: 200px">"#,
            "",
            (800.0, 600.0),
        )
    });
    assert_eq!(size(&layout, "i"), (200.0, 1.0));
}

#[test]
fn a_shrunk_flex_image_takes_its_flexed_width() {
    // A 100×50 picture in a 60px row beside a 10px item that doesn't
    // shrink: taffy gives the picture 50 and the box must be 50, not its
    // natural 100 over its neighbour (Codex review on PR #6).
    let layout = page_with_image(
        r#"<div class="row"><img class="i" src="a.png" style="display: block; min-width: 0"><div class="next"></div></div>"#,
        ".row { display: flex; width: 60px; } .next { width: 10px; height: 10px; flex-shrink: 0; }",
        100,
        50,
    );
    assert_eq!(size(&layout, "i").0, 50.0);
    assert_eq!(by_class(&layout, "next").dimensions.content.x, 50.0);
}

#[test]
fn an_inline_image_keeps_its_width_limits() {
    // rust-lang.org's icons: 512×512 SVGs under `max-width: 8rem`, inline in
    // a block. They were laid out 512 wide and pushed the cards off the page
    // — only a `display: block` picture was limited.
    for legacy in ["", LEGACY] {
        let cases = [
            ("max-width: 8rem;", (128.0, 128.0)),
            // A percentage reads the containing block (200px here).
            ("max-width: 100%;", (200.0, 200.0)),
            ("min-width: 600px;", (600.0, 600.0)),
            // A declared width is limited too; the ratio follows.
            ("width: 300px; max-width: 50%;", (100.0, 100.0)),
            // A definite height stays (CSS 2.1 §10.4).
            ("height: 300px; max-width: 100px;", (100.0, 300.0)),
            // A declared width with a height limit: the height alone gives.
            ("width: 100px; max-height: 40px;", (100.0, 40.0)),
            (
                "box-sizing: border-box; padding: 10px; max-width: 100px;",
                (80.0, 80.0),
            ),
        ];
        for (css, expected) in cases {
            let layout = page_with_image(
                &format!(
                    r#"<div style="width: 200px"><img class="i" src="a.png" style="{css}">{legacy}</div>"#
                ),
                "",
                512,
                512,
            );
            assert_eq!(
                size(&layout, "i"),
                expected,
                "{css} legacy={}",
                !legacy.is_empty()
            );
        }
    }
}

#[test]
fn a_cards_inline_image_limit_holds_its_column() {
    // The rust-lang.org row: four `width: 100%` column cards share 1128px
    // when each picture is at most 128px wide.
    let card = r#"<div class="card"><div><img class="i" src="a.png"></div><p>text</p></div>"#;
    let layout = page_with_image(
        &format!(r#"<div class="row">{}</div>{LEGACY}"#, card.repeat(4)),
        ".row { display: flex; width: 600px; } \
         .card { display: flex; flex-direction: column; width: 100%; } \
         .i { max-width: 128px; }",
        512,
        512,
    );
    assert_eq!(size(&layout, "i"), (128.0, 128.0));
    assert_eq!(size(&layout, "card").0, 150.0);
}

#[test]
fn a_srcset_picture_lays_out_at_its_density() {
    // The lazy-loader shape: a placeholder `src`, the real 100×50 picture
    // as a `2x` candidate — no `1x` candidate, so `src` would join; here
    // there is none, so the 2x picture shows at half its pixel size.
    let layout = page_with_image(
        r#"<img class="i" srcset="a.png 2x" style="display: block">"#,
        "",
        100,
        50,
    );
    assert_eq!(size(&layout, "i"), (50.0, 25.0));
    // A `w` candidate: 100w in a 50px slot is 2x too.
    let layout = page_with_image(
        r#"<img class="i" srcset="a.png 100w" sizes="50px" style="display: block">"#,
        "",
        100,
        50,
    );
    assert_eq!(size(&layout, "i"), (50.0, 25.0));
}

#[test]
fn a_data_url_picture_has_its_natural_size() {
    // WPT `flex-aspect-ratio-img-row-008`: a `data:` SVG, 50px wide with a
    // 200×400 viewBox → 50×100. The image map holds fetched pictures only;
    // layout decodes a `data:` one itself.
    let images = HashMap::new();
    let svg = "data:image/svg+xml,%3Csvg viewBox='0 0 200 400' width='50px' xmlns='http://www.w3.org/2000/svg'%3E%3C/svg%3E";
    let layout = with_natural_image_sizes(&images, None, Default::default(), || {
        page(
            &format!(r#"<img class="i" src="{svg}" style="display: block">"#),
            "",
            (800.0, 600.0),
        )
    });
    assert_eq!(size(&layout, "i"), (50.0, 100.0));
}

/// Beside a title that doesn't wrap, a picture with a percentage keeps its own
/// width, with its padding around it.
#[test]
fn a_picture_with_a_percentage_keeps_its_padding_in_a_full_row() {
    for legacy in ["", LEGACY] {
        for (css, width) in [
            ("width: 33%; padding: 12px", 100.0),
            ("width: 33%; padding: 12px; box-sizing: border-box", 100.0),
            ("width: 200px; max-width: 40%", 100.0),
            ("width: 200px; max-width: 20%", 80.0),
        ] {
            let html = format!(
                r#"<div style="display: flex; width: 400px"><img class="i" src="a.png" style="{css}"><p style="flex: 1; white-space: nowrap">The council approved a new budget for the harbour works</p>{legacy}</div>"#
            );
            let layout = page_with_image(&html, "", 100, 50);
            let got = size(&layout, "i").0;
            assert!((got - width).abs() < 0.5, "{css} {legacy}: {got}");
        }
    }
}
