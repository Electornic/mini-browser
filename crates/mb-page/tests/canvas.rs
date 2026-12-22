//! `<canvas>` with a 2D context: what the page draws is what the frame
//! shows. Pages run through `BrowserState`, scripts and all, and the test
//! looks at the frame's commands or its pixels.

use std::collections::HashMap;

use mb_page::chrome::CHROME_HEIGHT;
use mb_page::render::{CanvasCommand, Damage, DisplayCommand, damage_between, rasterize};
use mb_page::state::{BrowserState, ViewPath};

const WIDTH: usize = 400;
const HEIGHT: usize = 300 + CHROME_HEIGHT as usize;

const WHITE: u32 = 0xff_ff_ff;
const RED: u32 = 0xff_00_00;
const LIME: u32 = 0x00_ff_00;

fn page(html: &str) -> BrowserState {
    BrowserState::new(
        "https://example.test/page".into(),
        html.into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    )
}

fn run(browser: &mut BrowserState, source: &str) -> String {
    browser
        .js
        .execute(source)
        .unwrap_or_else(|e| panic!("{source}: {e}"))
}

fn frame(browser: &mut BrowserState) -> Vec<DisplayCommand> {
    browser.display_list(WIDTH, HEIGHT, &Default::default())
}

/// The canvases in a frame, inside clips and all.
fn canvases(commands: &[DisplayCommand]) -> Vec<&CanvasCommand> {
    commands
        .iter()
        .filter_map(|c| match c {
            DisplayCommand::Canvas(canvas) => Some(canvas),
            _ => None,
        })
        .collect()
}

/// The colour of a page pixel (page coordinates, unscrolled).
fn pixel(commands: &[DisplayCommand], x: usize, y: usize) -> u32 {
    let pixels = rasterize(commands, WIDTH, HEIGHT);
    pixels[(y + CHROME_HEIGHT as usize) * WIDTH + x] & WHITE
}

fn warnings(browser: &BrowserState) -> Vec<String> {
    browser
        .js
        .take_console_messages()
        .into_iter()
        .filter(|m| m.level == "warn")
        .map(|m| m.text)
        .collect()
}

#[test]
fn what_a_page_draws_is_on_the_screen() {
    let mut b = page(
        "<body style='margin:0'><canvas id=c width=100 height=50></canvas><script>\
           var ctx = document.getElementById('c').getContext('2d');\
           ctx.fillStyle = 'red'; ctx.fillRect(10, 10, 20, 20);\
           ctx.beginPath(); ctx.arc(70, 25, 15, 0, 7); ctx.fillStyle = '#0f0'; ctx.fill();\
         </script></body>",
    );
    let commands = frame(&mut b);
    assert_eq!(pixel(&commands, 15, 15), RED);
    assert_eq!(pixel(&commands, 70, 25), LIME);
    assert_eq!(pixel(&commands, 45, 5), WHITE);
    assert_eq!(pixel(&commands, 57, 12), WHITE, "outside the circle");
}

#[test]
fn css_scales_the_bitmap_and_the_box_keeps_its_ratio() {
    let mut b = page(
        "<body style='margin:0'><canvas id=c width=50 height=25 style='width:200px'></canvas>\
         <script>var ctx = document.getElementById('c').getContext('2d');\
           ctx.fillStyle = 'red'; ctx.fillRect(25, 0, 25, 25);</script></body>",
    );
    let commands = frame(&mut b);
    let rect = canvases(&commands)[0].rect;
    assert_eq!((rect.width, rect.height), (200.0, 100.0));
    assert_eq!(pixel(&commands, 50, 50), WHITE);
    assert_eq!(pixel(&commands, 150, 90), RED);
}

#[test]
fn drawing_repaints_the_canvas_and_lays_nothing_out() {
    let mut b = page(
        "<body style='margin:0'><p>text</p><canvas id=c width=40 height=40></canvas>\
         <script>var ctx = document.getElementById('c').getContext('2d');</script></body>",
    );
    frame(&mut b);
    let before = frame(&mut b);
    let idle = frame(&mut b);
    assert!(matches!(damage_between(&before, &idle), Damage::None));

    run(&mut b, "ctx.fillStyle = 'red'; ctx.fillRect(0, 0, 40, 40);");
    let after = frame(&mut b);
    assert_eq!(b.last_view_report().path, Some(ViewPath::Reused));
    let rect = canvases(&after)[0].rect;
    match damage_between(&before, &after) {
        Damage::Rect(damage) => assert!(
            damage.width <= rect.width + 4.0 && damage.height <= rect.height + 4.0,
            "{damage:?}"
        ),
        other => panic!("{other:?}"),
    }
    // The frame that was shown keeps what it showed.
    let y = (rect.y - CHROME_HEIGHT) as usize + 20;
    assert_eq!(pixel(&before, 20, y), WHITE);
    assert_eq!(pixel(&after, 20, y), RED);
}

#[test]
fn an_animation_draws_a_new_frame_each_time() {
    let mut b = page(
        "<body style='margin:0'><canvas id=c width=40 height=40></canvas><script>\
           var ctx = document.getElementById('c').getContext('2d'), n = 0;\
           (function step() { ctx.fillStyle = n++ % 2 ? 'red' : 'lime';\
             ctx.fillRect(0, 0, 40, 40); requestAnimationFrame(step); })();\
         </script></body>",
    );
    let first = frame(&mut b);
    let second = frame(&mut b);
    let mut seen = [pixel(&first, 5, 5), pixel(&second, 5, 5)];
    seen.sort();
    assert_eq!(seen, [LIME, RED]);
}

#[test]
fn fallback_content_is_not_shown_and_the_default_size_is_300_by_150() {
    let mut b = page(
        "<body style='margin:0'><canvas id=c>your browser is <b>old</b></canvas>\
         <p id=after>after</p></body>",
    );
    let commands = frame(&mut b);
    assert!(
        !commands
            .iter()
            .any(|c| matches!(c, DisplayCommand::Text(t) if t.text.contains("browser")))
    );
    assert_eq!(
        run(
            &mut b,
            "var c = document.getElementById('c'), s = getComputedStyle(c);\
             [c.offsetWidth, c.offsetHeight, s.width, s.height, c.textContent].join()"
        ),
        "\"300,150,300px,150px,your browser is old\""
    );
}

#[test]
fn a_canvas_sits_on_a_line_with_text() {
    let mut b = page(
        "<body style='margin:0'>a<canvas id=c width=30 height=20></canvas>\
         <canvas id=d width=30 height=20></canvas></body>",
    );
    frame(&mut b);
    assert_eq!(
        run(
            &mut b,
            "var c = document.getElementById('c').getBoundingClientRect(),\
                 d = document.getElementById('d').getBoundingClientRect();\
             [c.left > 0, c.top === d.top, d.left >= c.right, c.width].join()"
        ),
        "\"true,true,true,30\""
    );
}

#[test]
fn writing_a_size_clears_the_canvas_however_it_is_written() {
    for write in [
        "c.width = c.width",
        "c.setAttribute('height', '40')",
        "c.removeAttribute('width')",
    ] {
        let mut b = page(
            "<body style='margin:0'><canvas id=c width=40 height=40></canvas><script>\
               var c = document.getElementById('c'), ctx = c.getContext('2d');\
               ctx.fillStyle = 'red'; ctx.translate(5, 5); ctx.save();\
               ctx.fillRect(0, 0, 40, 40);</script></body>",
        );
        run(&mut b, write);
        assert_eq!(
            run(&mut b, "[ctx.fillStyle, ctx.getTransform().e].join()"),
            "\"#000000,0\"",
            "{write}"
        );
        let commands = frame(&mut b);
        assert_eq!(pixel(&commands, 20, 20), WHITE, "{write}");
    }
}

#[test]
fn a_canvas_drawn_on_before_it_is_in_the_page_shows_once_it_is() {
    let mut b = page("<body style='margin:0'></body>");
    frame(&mut b);
    run(
        &mut b,
        "var c = document.createElement('canvas'); c.width = c.height = 30;\
         c.getContext('2d').fillStyle = 'red'; c.getContext('2d').fillRect(0, 0, 30, 30);\
         document.body.appendChild(c);",
    );
    let commands = frame(&mut b);
    assert_eq!(pixel(&commands, 10, 10), RED);
}

#[test]
fn a_canvas_past_the_limits_keeps_its_box_and_the_page_its_script() {
    let mut b = page(
        "<body><canvas id=c width=100000 height=100000 style='width:50px;height:50px'></canvas>\
         <script>var c = document.getElementById('c'), ctx = c.getContext('2d');\
           ctx.fillRect(0, 0, 9, 9); ctx.fillRect(0, 0, 9, 9);\
           var ok = [c.width, ctx.isPointInPath(0, 0)].join();</script></body>",
    );
    let commands = frame(&mut b);
    assert_eq!(run(&mut b, "ok"), "\"100000,false\"");
    assert_eq!(canvases(&commands)[0].rect.width, 50.0);
    assert!(canvases(&commands)[0].bitmap.is_none());
    let warnings = warnings(&b);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("too large"), "{warnings:?}");
}

#[test]
fn a_new_document_starts_with_no_bitmaps() {
    let mut b = page(
        "<body style='margin:0'><canvas id=c width=40 height=40></canvas><script>\
           var ctx = document.getElementById('c').getContext('2d');\
           ctx.fillStyle = 'red'; ctx.fillRect(0, 0, 40, 40);</script></body>",
    );
    frame(&mut b);
    b.install_document(
        "<body style='margin:0'><canvas width=40 height=40></canvas></body>".into(),
        String::new(),
        HashMap::new(),
    );
    let commands = frame(&mut b);
    assert!(canvases(&commands)[0].bitmap.is_none());
    assert_eq!(pixel(&commands, 10, 10), WHITE);
}

#[test]
fn reading_pixels_from_out_of_range_throws_and_the_page_goes_on() {
    let mut browser = page(
        "<canvas id='c'></canvas><script>\
         var x = document.getElementById('c').getContext('2d'); x.fillRect(0, 0, 9, 9);\
         function read(at) { try { return x.getImageData(at, 0, -1, 1).data[3]; }\
                             catch (e) { return e.name; } }</script>",
    );
    assert_eq!(
        run(
            &mut browser,
            "[read(-1e20), read(3e9), read(-2147483647), read(4)].join()"
        ),
        r#""TypeError,TypeError,0,255""#
    );
}
