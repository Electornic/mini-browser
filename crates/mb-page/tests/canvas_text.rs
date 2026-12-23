//! Canvas text with the system's fonts. They are process-wide, so these live
//! apart from `canvas.rs`, whose tests measure the bitmap font.

use std::collections::HashMap;

use mb_page::state::{BrowserState, PageFont, install_fonts};

/// One glyph, [`PICTURE`]: a red square a whole em wide, as a picture (`sbix`)
/// over an outline of two points — how Apple Color Emoji is made. Written with
/// fontTools for this test.
const PICTURE_FONT: &[u8] = include_bytes!("fixtures/picture-font.ttf");
const PICTURE: &str = "\u{fbee5}";

/// What `script` returns on a page with these: `fresh()`, a 120×100 context
/// at 40px; `inked(x)`, how many pixels have ink; `strongest(x)` alpha;
/// `differ(x, y)`, how many pixels do by more than a quarter.
fn run(script: &str) -> String {
    // The same for every test: they run side by side.
    install_fonts(&[PageFont::from_file(PICTURE_FONT)]);
    let mut browser = BrowserState::new(
        "https://example.test/page".into(),
        "<body></body>".into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    );
    let source = format!(
        "(function () {{\
         function fresh() {{ var c = document.createElement('canvas');\
           c.width = 120; c.height = 100; var x = c.getContext('2d');\
           x.font = '40px sans-serif'; return x; }}\
         function data(x) {{ return x.getImageData(0, 0, 120, 100).data; }}\
         function alphas(x) {{ return data(x).filter(function (v, i) {{ return i % 4 == 3; }}); }}\
         function inked(x) {{ return alphas(x).filter(Boolean).length; }}\
         function strongest(x) {{ return Math.max.apply(null, alphas(x)); }}\
         function differ(x, y) {{ var b = data(y); return data(x).filter(function (v, i) {{\
           return Math.abs(v - b[i]) > 64; }}).length; }}\
         {script} }})()"
    );
    let shown = browser.js.execute(&source);
    let shown = shown.unwrap_or_else(|error| panic!("{script}: {error}"));
    shown.trim_matches('"').to_string()
}

#[test]
fn direction_orders_the_text_whichever_way_it_is_aligned() {
    let shown = run("function line(direction, text, align) { var x = fresh();\
           x.font = '20px sans-serif'; x.direction = direction;\
           x.textAlign = align || 'left'; x.fillText(text, 60, 40); return x; }\
         return [differ(line('rtl', 'abc!'), line('ltr', '!abc')),\
           differ(line('rtl', 'abc!', 'center'), line('ltr', '!abc', 'center')),\
           differ(line('ltr', '\\u05d0\\u05d1!'), line('ltr', '\\u200e\\u05d0\\u05d1!')),\
           differ(line('rtl', 'abc!'), line('ltr', 'abc!')) > 0,\
           fresh().measureText('abc!').width].join()");
    let width = run("var x = fresh(); x.direction = 'rtl';\
         return '' + x.measureText('abc!').width");
    assert_eq!(shown, format!("0,0,0,true,{width}"));
}

#[test]
fn a_picture_over_an_empty_outline_is_drawn() {
    // 40px wide from x = 5, sitting on the baseline.
    let shown = run(&format!(
        "var x = fresh(); x.fillText('{PICTURE}', 5, 60);\
         function at(px, py) {{ return data(x).slice((py * 120 + px) * 4).slice(0, 4).join(' '); }}\
         return [x.measureText('{PICTURE}').width, at(7, 58), at(43, 22), at(47, 58), at(25, 63)].join()"
    ));
    assert_eq!(shown, "40,255 0 0 255,255 0 0 255,0 0 0 0,0 0 0 0");
}

#[test]
fn pictures_that_overlap_are_one_shape() {
    // 40px squares, 20px apart: `xor` one by one leaves holes.
    let shown = run(&format!(
        "function two(op) {{ var x = fresh(); x.letterSpacing = '-20px';\
           x.globalCompositeOperation = op; x.fillText('{PICTURE}{PICTURE}', 5, 60); return x; }}\
         var plain = two('source-over');\
         return [inked(plain), inked(two('xor')), differ(two('xor'), plain)].join()"
    ));
    assert_eq!(shown, "2400,2400,0");
}

#[test]
fn a_picture_repeated_or_at_many_sizes_is_still_drawn() {
    // The last of 400 on one line, each 256px square; then more sizes than
    // are kept.
    let shown = run(&format!(
        "function ends(size, times) {{ var x = fresh(); x.font = size + 'px sans-serif';\
           x.textAlign = 'right'; x.fillText('{PICTURE}'.repeat(times), 120, 100);\
           return inked(x); }}\
         var out = [ends(256, 400)];\
         for (var size = 156; size < 256; size += 0.5) {{ out.push(ends(size, 1)); }}\
         return out.length + ' ' + out.every(function (n) {{ return n == 12000; }})"
    ));
    assert_eq!(shown, "201 true");
}

#[test]
fn a_line_with_emoji_is_composited_as_one_shape() {
    // Fonts without colour glyphs: nothing to see here.
    let coloured = run(
        "var x = fresh(); x.fillText('🥺', 60, 60); var d = data(x);\
         return '' + d.some(function (v, i) { return i % 4 == 0 && d[i + 3] == 255 &&\
           Math.abs(v - d[i + 2]) > 60; })",
    );
    if coloured != "true" {
        return;
    }
    let shown = run("function over(op, text) { var x = fresh();\
           if (op.indexOf('in') > 0) { x.fillStyle = 'red'; x.fillRect(0, 0, 120, 100); }\
           x.globalCompositeOperation = op; x.fillText(text, 5, 60); return x; }\
         var plain = over('source-over', 'A🥺'), n = inked(plain);\
         return [inked(over('copy', 'A🥺')) == n, inked(over('source-in', 'A🥺')) == n,\
           inked(over('destination-in', 'A🥺')) == n, differ(over('copy', 'A🥺'), plain),\
           Array.from(data(over('destination-in', '🥺'))).some(function (v, i) {\
             return i % 4 == 1 && v > 0; })].join()");
    assert_eq!(shown, "true,true,true,0,false");

    // As see-through as the fill is.
    let shown = run(
        "return ['rgba(0, 0, 0, 0.2)', 'transparent', '#000'].map(function (fill) {\
           var x = fresh(); x.fillStyle = fill; x.fillText('🥺', 5, 60);\
           return strongest(x); }).join()",
    );
    assert_eq!(shown, "51,0,255");
}

/// A paragraph separator ends no paragraph here (a canvas line is one):
/// cosmic-text would panic where the two sides run opposite ways.
#[test]
fn text_that_runs_both_ways_around_a_separator_is_drawn() {
    let shown = run(
        "return ['\\u2029', '\\u0085', '\\u001c'].map(function (between) {\
           return ['ltr', 'rtl'].map(function (direction) {\
             var x = fresh(); x.font = '20px sans-serif'; x.direction = direction;\
             x.fillText('ab' + between + '\\u05d0\\u05d1', 60, 40);\
             return inked(x) > 0 && x.measureText('\\u05d0' + between + 'ab').width > 0;\
           }).join('+'); }).join()",
    );
    assert_eq!(shown, "true+true,true+true,true+true");
}
