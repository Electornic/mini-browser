//! `mask-image` (compat round 7 3f) and image alpha: a box's background
//! colour painted through one `url()` image's alpha, and transparent image
//! pixels showing what is under them. Synthetic pages and images only.

use std::collections::HashMap;

use mb_dom::{html, resource, url::Url};
use mb_render::{render, view};
use mb_style::{css, style};

const WHITE: u32 = 0xFF_FF_FF;
const RED: u32 = 0xFF_00_00;

/// The page painted at 100 × 50 CSS px with `images` keyed by URL.
fn paint_with(
    body: &str,
    css_source: &str,
    images: &HashMap<String, resource::LoadedImage>,
) -> Vec<u32> {
    let document = html::parse(&format!("<html><body>{body}</body></html>")).unwrap();
    let sheet = css::parse(&format!("body {{ margin: 0; }} {css_source}")).unwrap();
    let view = view::build_document_view(
        &document,
        &[sheet],
        100,
        50,
        None,
        images,
        style::InteractionState::default(),
    )
    .unwrap();
    render::rasterize(&view.commands, 100, 50)
}

fn paint(body: &str, css_source: &str) -> Vec<u32> {
    paint_with(body, css_source, &HashMap::new())
}

fn at(pixels: &[u32], x: usize, y: usize) -> u32 {
    pixels[y * 100 + x]
}

/// A `width` × `height` image whose left half is opaque black and right
/// half fully clear, at `url`.
fn half_image(url: &str, width: usize, height: usize) -> HashMap<String, resource::LoadedImage> {
    let mut pixels = resource::Pixmap::new(width as u32, height as u32).unwrap();
    for (i, pixel) in pixels
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        pixel[3] = if i % width < width / 2 { 255 } else { 0 };
    }
    let image = resource::LoadedImage {
        natural: None,
        url: Url::parse(url).unwrap(),
        width,
        height,
        pixels: resource::Pixels::new(pixels),
        access: Default::default(),
    };
    HashMap::from([(url.to_string(), image)])
}

/// `<svg>` markup as a percent-encoded `data:` URL.
fn data_svg(svg: &str) -> String {
    let encoded = svg
        .replace('%', "%25")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace('"', "%22")
        .replace('#', "%23")
        .replace(' ', "%20");
    format!("data:image/svg+xml,{encoded}")
}

#[test]
fn a_data_svg_mask_cuts_the_background_colour_to_its_shape() {
    // The daum / naver pattern: a coloured box, a `data:` SVG mask (here a
    // square in the left half of a 20×20 box, behind `var()`).
    let svg = data_svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="10" height="20"/></svg>"#,
    );
    let pixels = paint(
        r#"<div class="i"></div>"#,
        &format!(
            ".i {{ --m: url(\"{svg}\"); width: 20px; height: 20px; background-color: #f00; -webkit-mask-image: var(--m); mask-size: 100% 100%; }}"
        ),
    );
    assert_eq!(at(&pixels, 5, 10), RED, "inside the shape");
    assert_eq!(at(&pixels, 15, 10), WHITE, "outside it");
    assert_eq!(at(&pixels, 40, 10), WHITE);
}

#[test]
fn mask_size_position_and_no_repeat_place_one_icon() {
    // enwiki's icon rule: `mask: url() no-repeat center / 10px` in a 20×20
    // box — a 10px icon centred (x 5–15), its left half (x 5–10) opaque.
    let images = half_image("http://t/i.png", 4, 4);
    let pixels = paint_with(
        r#"<span class="i"></span>"#,
        ".i { display: block; width: 20px; height: 20px; background: #f00; mask: url(http://t/i.png) no-repeat center / 10px; }",
        &images,
    );
    assert_eq!(at(&pixels, 3, 10), WHITE, "left of the icon: no repeat");
    assert_eq!(at(&pixels, 7, 10), RED);
    assert_eq!(at(&pixels, 12, 10), WHITE, "the clear half");
    assert_eq!(at(&pixels, 17, 10), WHITE, "right of the icon");
    assert_eq!(at(&pixels, 7, 2), WHITE, "above the icon");
}

#[test]
fn a_repeating_mask_tiles_across_the_box() {
    // `mask-repeat: repeat` (the initial value): a 10px tile, opaque left
    // half, repeats along a 40px box.
    let images = half_image("http://t/s.png", 2, 2);
    let pixels = paint_with(
        r#"<div class="s"></div>"#,
        ".s { width: 40px; height: 10px; background-color: #f00; mask-image: url(http://t/s.png); mask-size: 10px 10px; }",
        &images,
    );
    let row: Vec<bool> = (0..4)
        .flat_map(|tile| [tile * 10 + 2, tile * 10 + 7])
        .map(|x| at(&pixels, x, 5) == RED)
        .collect();
    assert_eq!(row, [true, false, true, false, true, false, true, false]);
}

#[test]
fn a_mask_that_did_not_load_hides_the_background_and_a_gradient_mask_is_ignored() {
    // Chrome: a mask image that failed is transparent — enwiki's black
    // squares came from painting the colour unmasked. A gradient mask
    // isn't drawn: the box paints as before.
    let pixels = paint(
        r#"<div class="gone"></div><div class="fade"></div>"#,
        ".gone { height: 10px; background: #f00; mask-image: url(http://t/missing.svg); }
         .fade { height: 10px; background: #f00; mask-image: linear-gradient(black, transparent); }",
    );
    assert_eq!(at(&pixels, 50, 5), WHITE);
    assert_eq!(at(&pixels, 50, 15), RED);
}

#[test]
fn supports_mask_image_takes_the_masked_branch() {
    // enwiki guards its icon colours with `@supports (mask-image: none)`;
    // the `not` branch is the black-square fallback.
    let svg = data_svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>"#,
    );
    let pixels = paint(
        r#"<div class="i"></div>"#,
        &format!(
            ".i {{ width: 10px; height: 10px; mask-image: url(\"{svg}\"); }}
             @supports (mask-image: none) {{ .i {{ background-color: #f00; }} }}
             @supports not (mask-image: none) {{ .i {{ background-color: #00f; }} }}"
        ),
    );
    assert_eq!(at(&pixels, 5, 5), RED);
}

#[test]
fn a_transparent_image_shows_the_page_under_it() {
    // An `<img>` and a background image keep their alpha: the clear half
    // shows the red page instead of black (daum's icon rims).
    let images = half_image("http://t/h.png", 2, 2);
    let pixels = paint_with(
        r#"<img src="http://t/h.png" width="20" height="20" style="display:block"><div class="b"></div>"#,
        "body { background: #f00; } .b { width: 20px; height: 20px; background-image: url(http://t/h.png); background-size: 20px 20px; }",
        &images,
    );
    assert_eq!(at(&pixels, 5, 10), 0x000000, "the opaque half");
    assert_eq!(at(&pixels, 15, 10), RED, "the clear half");
    assert_eq!(at(&pixels, 5, 30), 0x000000);
    assert_eq!(at(&pixels, 15, 30), RED);
}
