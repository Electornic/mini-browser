//! Text with real shaping (compat round 7 3a). The shared font system is
//! process-wide, so these live in their own test binary: installing fonts
//! in the library's unit tests would change every other test's toy
//! measurements underneath them.

use std::collections::HashMap;

use mb_dom::html;
use mb_render::layout;
use mb_render::render::{self, DisplayCommand, TextCommand};
use mb_style::{css, style};

/// Two glyphs a whole em wide, red on the left and half-clear blue on the
/// right: U+FBEE5 as a picture (`sbix`), U+FBEE6 as layers (`COLR`). Written
/// with fontTools for this test.
const COLOUR_FONT: &[u8] = include_bytes!("fixtures/colour-font.ttf");

fn fonts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        mb_render::font_system::install_fonts(&[mb_render::font_system::PageFont::from_file(
            COLOUR_FONT,
        )])
    });
}

fn display_list(html_source: &str, css_source: &str, width: f32) -> Vec<DisplayCommand> {
    fonts();
    let document = html::parse(html_source).unwrap();
    let root = *document.roots().last().unwrap();
    let sheet = css::parse(css_source).unwrap();
    let styled = style::style_tree(&document, root, &[sheet]);
    let tree = layout::layout_tree(&styled, width);
    let images = HashMap::new();
    render::build_display_list(&tree, &render::PaintContext::empty(&images))
}

fn texts(commands: &[DisplayCommand]) -> Vec<TextCommand> {
    let mut out = Vec::new();
    render::walk_commands(commands, &mut |c| {
        if let DisplayCommand::Text(t) = c {
            out.push(t.clone());
        }
    });
    out
}

fn text(commands: &[DisplayCommand], needle: &str) -> TextCommand {
    texts(commands)
        .into_iter()
        .find(|t| t.text.contains(needle))
        .unwrap_or_else(|| panic!("no text {needle:?}"))
}

/// Rows painted with ink, top to bottom, as (first, last) pixel rows.
fn ink_rows(commands: &[DisplayCommand], width: usize, height: usize) -> Vec<(usize, usize)> {
    let pixels = render::rasterize(commands, width, height);
    let paper = pixels[width * height - 1];
    let inked: Vec<bool> = (0..height)
        .map(|y| {
            pixels[y * width..(y + 1) * width]
                .iter()
                .any(|&p| p != paper)
        })
        .collect();
    let mut rows = Vec::new();
    let mut start = None;
    for (y, &ink) in inked.iter().enumerate() {
        match (ink, start) {
            (true, None) => start = Some(y),
            (false, Some(s)) => {
                rows.push((s, y - 1));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        rows.push((s, height - 1));
    }
    rows
}

/// live-qa N1: a wrapped paragraph's first row sat in the middle of the
/// whole N-row box and the rows were 1.2 × font size apart. The first row
/// gets one line box's half-leading; the rows are `line-height` apart.
#[test]
fn wrapped_text_rows_follow_line_height() {
    let commands = display_list(
        "<html><body><p id=p>one two three four five six seven eight nine ten</p></body></html>",
        "body { margin: 0; } p { margin: 0; width: 120px; font-size: 17px; line-height: 24px; }",
        400.0,
    );
    let t = text(&commands, "one two");
    assert_eq!(t.line_height, Some(24.0));
    // Compat round 7 3g: one box — one command — per row, each as wide
    // as its text (within the 120px line).
    assert!(t.wrap_width.is_some_and(|w| w <= 120.0), "{t:?}");
    // (24 − 17 × 1.2) / 2: the first line box's half-leading, not the box's.
    assert!((t.y - 1.8).abs() < 0.01, "first row y {}", t.y);
    let ys: Vec<f32> = texts(&commands).iter().map(|t| t.y).collect();
    assert!(ys.len() >= 3, "{ys:?}");
    assert!(
        ys.windows(2).all(|w| (w[1] - w[0] - 24.0).abs() < 0.01),
        "{ys:?}"
    );

    let rows = ink_rows(&commands, 200, 200);
    assert!(rows.len() >= 3, "wrapped into rows: {rows:?}");
    let gaps: Vec<usize> = rows.windows(2).map(|w| w[1].0 - w[0].0).collect();
    // Row tops 24px apart (± a pixel for glyph shapes: ascenders differ).
    assert!(
        gaps.iter().all(|g| (23..=25).contains(g)),
        "row gaps {gaps:?} (rows {rows:?})"
    );
    // The last row ends inside the box layout reserved.
    let rows_reserved = rows.len() * 24;
    assert!(rows.last().unwrap().1 < rows_reserved, "{rows:?}");
}

/// A row of text gets the half-leading of its line.
#[test]
fn single_row_text_keeps_its_half_leading() {
    let commands = display_list(
        "<html><body><p>Hi</p></body></html>",
        "body { margin: 0; } p { margin: 0; font-size: 20px; line-height: 40px; }",
        400.0,
    );
    let t = text(&commands, "Hi");
    assert!((t.y - 8.0).abs() < 0.01, "y {}", t.y);
}

/// The glyphs' em box sits in the middle of the line, also of one shorter
/// than they are.
#[test]
fn glyphs_are_centred_in_their_line_field_and_button() {
    let css = "body { margin: 0; } p, input { display: block; width: 90px; margin: 30px 0 0;\
        border: 0; padding: 0; font-size: 20px; background: white; }";
    let glyph = '\u{fbee6}';
    for height in [40, 20, 10, 0] {
        // The box is an em tall and stands on the baseline, 0.8em down the
        // em box: 4px higher than that.
        let top = 30 + height / 2 - 10 - 4;
        for page in [
            format!("<p style='line-height: {height}px'>{glyph}"),
            format!("<input style='height: {height}px' value='{glyph}'>"),
            format!("<input type=button style='height: {height}px' value='{glyph}'>"),
        ] {
            let commands = display_list(&format!("<html><body>{page}</body></html>"), css, 100.0);
            assert_eq!(ink_rows(&commands, 100, 100), [(top, top + 19)], "{page}");
        }
    }
}

/// Bare text in a flex or grid container is an item as tall as its glyph
/// row: level with the text beside it, also a level up (reviews 1-8 of #86).
#[test]
fn bare_text_lines_up_with_the_items_beside_it() {
    let css = "body { margin: 0; font-size: 20px; } p { margin: 0; }";
    let glyph = "\u{fbee6}";
    let tops = |style: &str, items: &str| -> Vec<f32> {
        let page = format!("<div style='display: {style}'>{items}</div>");
        let commands = display_list(&format!("<html><body>{page}</body></html>"), css, 100.0);
        texts(&commands).iter().map(|t| t.y).collect()
    };
    let beside = format!("{glyph}<p>{glyph}</p>");
    let nested = format!(
        "<div style='display: flex; align-items: center; padding: 4px'>{glyph}</div><p>{glyph}</p>"
    );
    for (style, items, y) in [
        ("flex", &beside, 0.0),
        ("flex; align-items: center", &beside, 0.0),
        ("flex; align-items: center; height: 60px", &beside, 18.0),
        ("flex; align-items: center; height: 60px", &nested, 18.0),
        ("flex; align-items: center; line-height: 40px", &beside, 8.0),
        ("flex; align-items: center; height: 16px", &beside, -4.0),
        ("flex; align-items: flex-end; height: 60px", &beside, 36.0),
        (
            "grid; align-items: center; grid-template-columns: 1fr 1fr",
            &beside,
            0.0,
        ),
    ] {
        assert_eq!(tops(style, items), [y, y], "{style}");
    }
    for (style, y) in [
        ("flex", 0.0),
        ("flex; height: 48px", 12.0),
        ("flex; align-items: center; height: 48px", 12.0),
        ("flex; align-items: flex-end; min-height: 48px", 0.0),
        ("grid; line-height: 40px", 0.0),
        ("flex; flex-direction: column; height: 12px", 0.0),
        (
            "flex; flex-direction: column; justify-content: center; height: 48px",
            12.0,
        ),
    ] {
        assert_eq!(tops(style, glyph), [y], "{style}");
    }
    let above = format!("<p>{glyph}</p>{glyph}");
    for style in [
        "flex; flex-direction: column; gap: 8px; align-items: center",
        "flex; flex-wrap: wrap; gap: 8px; align-items: center; width: 30px",
        "grid; gap: 8px; align-items: center",
    ] {
        assert_eq!(tops(style, &above), [0.0, 32.0], "{style}");
    }
}

#[test]
fn a_colour_glyph_keeps_its_colours() {
    for glyph in ['\u{fbee5}', '\u{fbee6}'] {
        let commands = display_list(
            &format!("<html><body><p>{glyph}</p></body></html>"),
            "body, p { margin: 0; } p { font-size: 20px; line-height: 40px; }",
            100.0,
        );
        let pixels = render::rasterize(&commands, 100, 40);
        let near = |x: usize, rgb: [u32; 3]| {
            let pixel = pixels[20 * 100 + x];
            (0..3).all(|i| ((pixel >> (16 - 8 * i)) & 0xff).abs_diff(rgb[i]) <= 2)
        };
        assert!(near(5, [255, 0, 0]), "{glyph:?}: {:06x}", pixels[2005]);
        assert!(near(15, [127, 127, 255]), "{glyph:?}: {:06x}", pixels[2015]);
        assert!(near(25, [255; 3]));
    }
}

/// live-qa 6 "글자 크기 0": `font-size: 0` text painted at 8 px. It paints
/// nothing and takes no width (the spaces between inline-blocks that
/// `font-size: 0` exists to remove).
#[test]
fn zero_font_size_text_is_not_painted_or_measured() {
    assert_eq!(render::painted_font_size(0.0), 0.0);
    assert_eq!(render::measure_text_width("Name", 0.0), 0.0);
    let commands = display_list(
        "<html><body><div class=row><span class=b>A</span> <span class=b>B</span></div><p class=z>Name</p></body></html>",
        "body { margin: 0; } .row { font-size: 0; } .b { display: inline-block; width: 50px; height: 10px; background: red; }
         .z { font-size: 0; margin: 0; }",
        400.0,
    );
    let pixels = render::rasterize(&texts_only(&commands, "Name"), 200, 100);
    assert!(pixels.iter().all(|&p| p == pixels[0]), "0px text painted");
    // The two inline-blocks touch: the space between them is 0px wide.
    let reds: Vec<f32> = rects(&commands);
    assert_eq!(reds.len(), 2, "{reds:?}");
    assert!((reds[1] - reds[0] - 50.0).abs() < 0.01, "{reds:?}");
}

fn texts_only(commands: &[DisplayCommand], needle: &str) -> Vec<DisplayCommand> {
    vec![DisplayCommand::Text(text(commands, needle))]
}

/// x of each solid red box, in paint order.
fn rects(commands: &[DisplayCommand]) -> Vec<f32> {
    let mut out = Vec::new();
    render::walk_commands(commands, &mut |c| {
        if let DisplayCommand::SolidRect(color, rect) = c
            && color.r == 255
            && color.g == 0
        {
            out.push(rect.x);
        }
    });
    out
}

/// live-qa C (github "Branche/s") and D (daum one-line titles):
/// `white-space: nowrap` text was counted and painted wrapped — and inside
/// a word. It is one row: one line box, painted unwrapped.
#[test]
fn nowrap_text_is_one_row() {
    let commands = display_list(
        "<html><body><div id=d><span>Branches and more words</span></div></body></html>",
        "body { margin: 0; } #d { width: 60px; white-space: nowrap; font-size: 16px; line-height: 20px; }",
        400.0,
    );
    let t = text(&commands, "Branches");
    assert_eq!(t.wrap_width, None);
    let rows = ink_rows(&commands, 400, 100);
    assert_eq!(rows.len(), 1, "one row: {rows:?}");
    // And layout reserved one line box for it.
    let tree = {
        let document = html::parse(
            "<html><body><div id=d><span>Branches and more words</span></div></body></html>",
        )
        .unwrap();
        let root = *document.roots().last().unwrap();
        let sheet = css::parse(
            "body { margin: 0; } #d { width: 60px; white-space: nowrap; font-size: 16px; line-height: 20px; }",
        )
        .unwrap();
        let styled = style::style_tree(&document, root, &[sheet]);
        layout::layout_tree(&styled, 400.0)
    };
    assert_eq!(tree.dimensions.content.height, 20.0);
}

/// cosmic-text asserts that the paragraphs of one line all run the same
/// way: a paragraph separator between Latin and Hebrew in one text node
/// panicked the engine (measuring, wrapping and painting alike).
#[test]
fn paragraph_separators_between_directions_do_not_panic() {
    for separator in ['\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2029}'] {
        for (first, second) in [("abc", "שלום"), ("שלום", "abc")] {
            let source = format!("<html><body><p>{first}{separator}{second} end</p></body></html>");
            let commands = display_list(&source, "p { width: 60px; }", 200.0);
            assert!(!ink_rows(&commands, 200, 200).is_empty());
            // No line begins inside a separator of two bytes.
            for width in (0..100).step_by(7) {
                let body = format!("Hello {first}{separator}{separator}{second} עולם");
                let css = format!("p {{ width: {width}px; }}");
                display_list(
                    &format!("<html><body><p>{body}</p></body></html>"),
                    &css,
                    200.0,
                );
            }
        }
    }
}

/// A line still breaks at a separator, changed for cosmic-text or not.
#[test]
fn separators_keep_their_line_breaks() {
    fonts();
    let words = ["aaaa", "line", "שלוםש", "עולםע"];
    for (first, second) in words.iter().flat_map(|a| words.map(|b| (a, b))) {
        for separator in ['\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2029}'] {
            let text = format!("{first}{separator}{second}");
            let starts = render::wrap_line_starts(&text, 16.0, 50.0, None, 400, true).unwrap();
            // Beside the separator, whichever line that one is on.
            let beside = first.len()..=first.len() + separator.len_utf8();
            assert!(
                starts.len() == 2 && beside.contains(&starts[1]),
                "{text:?} {starts:?}"
            );
        }
    }
}

/// Only a line that would panic is changed: elsewhere U+2029 still keeps a
/// number after the Hebrew before it, and ends an override.
#[test]
fn only_paragraphs_that_run_both_ways_become_one() {
    let one_paragraph = mb_render::font_system::one_paragraph;
    for text in [
        "ab ש\u{2029}12. MMM",
        "ש iii\u{2029}12 ש",
        "\u{202e}abcM\u{2029}defi ש",
        "שלום\u{85}עולם\u{85}",
        "abc\u{1e}\nשלום",
        "😀 한글 ש\u{2029}「글」",
    ] {
        assert_eq!(one_paragraph(text), text);
    }
    for (text, one) in [
        ("abc\u{2029}שלום", "abc\u{2028}שלום"),
        ("ש\u{85}\u{1c}ש", "ש   ש"),
        ("12\u{1d}ש\nab ש\u{2029}c", "12 ש\nab ש\u{2029}c"),
        ("\u{2067}a\u{2069}\u{2029}ש", "\u{2067}a\u{2069}\u{2028}ש"),
    ] {
        assert_eq!(one_paragraph(text), one);
    }
}

/// The shared font system outlives the browser that panicked while it held
/// the lock: text must still shape with the real fonts afterwards.
#[test]
fn text_still_shapes_after_a_panic_while_the_fonts_were_held() {
    fonts();
    let width = |text: &str| render::measure_text_width(text, 16.0);
    let before = width("poisoned mmmm");
    let fonts = mb_render::font_system::shared_font_system().unwrap();
    let glyphs = mb_render::font_system::shared_swash_cache().unwrap();
    let hit = std::panic::catch_unwind(|| {
        let _fonts = mb_render::font_system::hold(fonts);
        let _glyphs = mb_render::font_system::hold(glyphs);
        panic!("while shaping");
    });
    assert!(hit.is_err() && fonts.is_poisoned());
    render::clear_measure_cache();
    assert_eq!(width("poisoned mmmm"), before);
    let commands = display_list(
        "<html><body><p>한글</p></body></html>",
        "body { margin: 0; } p { margin: 0; font-size: 20px; }",
        200.0,
    );
    // Real glyphs, not the 7x7 test font's: antialiased edges.
    let pixels = render::rasterize(&commands, 200, 60);
    let shades: std::collections::HashSet<u32> = pixels.into_iter().collect();
    assert!(shades.len() > 2, "{} shades", shades.len());
}

/// Lines that end where only we end one (after a hyphen, before a wide
/// bracket, at a syllable), in a text with line breaks of its own.
#[test]
fn every_line_of_a_preserved_text_has_all_its_letters() {
    let css = "body { margin: 0; } div { white-space: pre-wrap; font-size: 16px; }";
    let after = "abcdefg hijklm nopq the quick brown fox jumps over it";
    for first in [
        "a 2026-12-23 b",
        "Backup finished on 2026-12-23 at 10:30 (010-1234-5678) by the night job",
        "iPhone\u{ff08}256GB\u{ff09}iPhone\u{ff08}256GB\u{ff09}",
        "ลิขสิทธิ์บริสุทธิ์และศักดิ์ศรีมนุษย์",
    ] {
        for width in [80, 130, 200, 300] {
            let picture = |lines: &[String]| {
                let divs: String = lines
                    .iter()
                    .map(|line| format!("<div style='width:{width}px'>{line}</div>"))
                    .collect();
                let page = display_list(&format!("<body>{divs}</body>"), css, 400.0);
                render::rasterize(&page, 400, 700)
            };
            let [a, b] = [first, after].map(str::to_string);
            let one = picture(&[format!("{a}\n{b}\n\n{a}")]);
            let own = picture(&[a.clone(), b, "&nbsp;".into(), a]);
            assert!(one == own, "{first} at {width}");
        }
    }
}

/// The shaper loses glyphs of a part that is wider than the row, in a text
/// that runs right to left.
#[test]
fn a_number_in_a_narrow_hebrew_text_is_all_there() {
    let css = "body { margin: 0; } div { overflow-wrap: break-word; font-size: 16px; }";
    let picture = |number: &str, width: usize| {
        let text =
            format!("<div style='width:{width}px'>\u{5e9}\u{5dc}\u{5d5}\u{5dd} {number}</div>");
        let page = display_list(&format!("<body>{text}</body>"), css, 400.0);
        (
            render::rasterize(&page, 400, 400),
            ink_rows(&page, 400, 400).len(),
        )
    };
    for width in (30..200).step_by(4) {
        let number = picture("010-1234-5678", width);
        for other in [
            "090-1234-5678",
            "010-1934-5678",
            "010-1234-5698",
            "010-1239-5678",
        ] {
            assert!(number.0 != picture(other, width).0, "{other} at {width}");
        }
        let paper = number.0[0];
        let inked = |x: usize| (0..400).any(|y| number.0[y * 400 + x] != paper);
        assert!(!(width + 1..400).any(inked), "at {width}");
    }
    // Where the parts fit, the rows end at them.
    assert_eq!(picture("010-1234-5678", 56).1, 4);
}

/// What a transform does to a text: as large, mirrored or flattened, in the
/// same rows.
#[test]
fn a_transformed_text_is_the_same_text() {
    let html = "<html><body><p>The quick brown fox jumps over the lazy dog again</p></body></html>";
    let css = |transform: &str| {
        format!(
            "body {{ margin: 0 }} p {{ margin: 0; width: 120px; font-size: 16px; line-height: 20px;
             transform: {transform} }}"
        )
    };
    // How far right the ink of each line goes, in the text's own pixels.
    let lines = |x_scale: f32, y_scale: f32| -> Vec<f32> {
        // (A transform is around the middle of the 120 by 100 box.)
        let (x, y) = (60.0 * (x_scale - 1.0), 50.0 * (y_scale - 1.0));
        let transform = format!("translate({x}px, {y}px) scale({x_scale}, {y_scale})");
        let commands = display_list(html, &css(&transform), 400.0);
        let pixels = render::rasterize(&commands, 1000, 1000);
        let paper = pixels[1000 * 1000 - 1];
        let row = 20.0 * y_scale;
        let ends = (0..(1000.0 / row) as usize).map(|line| {
            let rows = (line as f32 * row) as usize..((line + 1) as f32 * row) as usize;
            let right = rows
                .filter_map(|y| (0..1000).rev().find(|x| pixels[y * 1000 + x] != paper))
                .max();
            right.map(|x| (x + 1) as f32 / x_scale)
        });
        ends.map_while(|end| end).collect()
    };
    let own = lines(1.0, 1.0);
    assert!(own.len() >= 3);
    for (x, y) in [
        (1.5, 1.5),
        (3.0, 3.0),
        (7.0, 7.0),
        (0.6, 0.6),
        (0.5, 1.0),
        (1.0, 2.0),
    ] {
        let shown = lines(x, y);
        assert_eq!(shown.len(), own.len(), "{x} {y}: {shown:?} {own:?}");
        for (a, b) in shown.iter().zip(&own) {
            assert!((a - b).abs() < 4.0, "{x} {y}: {shown:?} {own:?}");
        }
    }
    let ink = |transform: &str| -> Vec<usize> {
        let commands = display_list(html, &css(transform), 400.0);
        let pixels = render::rasterize(&commands, 200, 100);
        let paper = pixels[200 * 100 - 1];
        (0..200)
            .map(|x| (0..100).filter(|y| pixels[y * 200 + x] != paper).count())
            .collect()
    };
    let (plain, mirrored) = (ink("none"), ink("translateX(80px) scaleX(-1)"));
    assert!(plain.iter().sum::<usize>() > 300);
    let back: Vec<usize> = mirrored.into_iter().rev().collect();
    assert_eq!(back, plain);
}

/// An emoji has its colours turned or mirrored too.
#[test]
fn a_picture_glyph_is_drawn_through_a_transform() {
    let css = "body { margin: 0 } p { margin: 0; width: 40px; font-size: 40px; line-height: 48px;
        transform: scaleX(-1) }";
    let commands = display_list("<html><body><p>\u{FBEE5}</p></body></html>", css, 400.0);
    let pixels = render::rasterize(&commands, 60, 60);
    let red = |x: usize| (0..60).any(|y| pixels[y * 60 + x] & 0x00ff_ffff == 0x00ff_0000);
    // (It is red on its left.)
    assert!(
        !red(5) && red(30),
        "{:?}",
        (0..60).filter(|x| red(*x)).collect::<Vec<_>>()
    );
}

/// The pictures of very large glyphs are not kept: a page of them is gigabytes.
#[test]
fn large_glyphs_are_drawn_and_not_kept() {
    let html = "<html><body><p>ABCDEFGHIJKLMNOPQRSTUVWXYZ</p></body></html>";
    let css = "body { margin: 0 } p { margin: 0; font-size: 900px; white-space: nowrap }";
    let commands = display_list(html, css, 400.0);
    let pixels = render::rasterize(&commands, 600, 1000);
    let paper = pixels[0];
    assert!(pixels.iter().filter(|p| **p != paper).count() > 10_000);
    let glyphs = mb_render::font_system::shared_swash_cache().unwrap();
    let glyphs = mb_render::font_system::hold(glyphs);
    let large = glyphs.image_cache.values().flatten();
    assert_eq!(large.filter(|image| image.data.len() > 200_000).count(), 0);
}
