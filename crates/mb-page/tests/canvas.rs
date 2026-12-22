//! `<canvas>` with a 2D context: what the page draws is what the frame
//! shows. Pages run through `BrowserState`, scripts and all, and the test
//! looks at the frame's commands or its pixels.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;

use mb_page::chrome::CHROME_HEIGHT;
use mb_page::net;
use mb_page::render::{CanvasCommand, Damage, DisplayCommand, damage_between, rasterize};
use mb_page::state::{BrowserState, ViewPath};

const WIDTH: usize = 400;
const HEIGHT: usize = 300 + CHROME_HEIGHT as usize;

const WHITE: u32 = 0xff_ff_ff;
const RED: u32 = 0xff_00_00;
const LIME: u32 = 0x00_ff_00;

fn page(html: &str) -> BrowserState {
    page_at(None, html)
}

fn page_at(url: Option<net::Url>, html: &str) -> BrowserState {
    BrowserState::new(
        "https://example.test/page".into(),
        html.into(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        url,
        "",
    )
}

/// 4×2: red on the left, blue on the right, the right column half clear.
const PICTURE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="2" height="2" fill="#f00"/><rect x="2" width="1" height="2" fill="#00f"/><rect x="3" width="1" height="2" fill="#00f" fill-opacity="0.5"/></svg>"##;

/// Serves [`PICTURE`] at `/plain.svg` and `/shared.svg` (which allows any
/// origin to read it), and redirects `/away` to `away`. The origin.
fn picture_server(away: &str) -> String {
    let away = away.to_string();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0; 2048];
            let n = stream.read(&mut request).unwrap_or(0);
            let text = String::from_utf8_lossy(&request[..n]).to_string();
            let (status, extra, body) = match text.split_whitespace().nth(1) {
                Some("/plain.svg") => ("200 OK", String::new(), PICTURE),
                Some("/shared.svg") => (
                    "200 OK",
                    "Access-Control-Allow-Origin: *\r\n".into(),
                    PICTURE,
                ),
                Some("/away") => ("302 Found", format!("Location: {away}\r\n"), ""),
                _ => ("404 Not Found", String::new(), ""),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: image/svg+xml\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    origin
}

fn data_picture() -> String {
    format!("data:image/svg+xml,{}", PICTURE.replace('#', "%23"))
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

// ---- pictures and pixels ---------------------------------------------------

/// `log` holds what each step of a script read.
const READ: &str = "var log = [];\
    function px(ctx, x, y) { return Array.from(ctx.getImageData(x, y, 1, 1).data).join(); }\
    function read(name, f) { var got; try { got = f(); } catch (e) { got = e.name; } log.push(name + ' ' + got); }";

#[test]
fn a_loaded_picture_draws_whole_scaled_and_cut() {
    let html = format!(
        "<body><canvas id=c width=100 height=40></canvas><script>{READ}\
           var ctx = document.getElementById('c').getContext('2d'), i = new Image();\
           ctx.drawImage(i, 0, 0);\
           i.onload = function () {{\
             ctx.drawImage(i, 0, 0); log.push(px(ctx, 0, 0), px(ctx, 2, 0), px(ctx, 3, 0), px(ctx, 4, 0));\
             ctx.drawImage(i, 10, 0, 40, 20); log.push(px(ctx, 12, 10), px(ctx, 34, 10));\
             ctx.drawImage(i, 2, 0, 1, 2, 60, 0, 20, 20); log.push(px(ctx, 60, 0), px(ctx, 79, 19));\
             ctx.imageSmoothingEnabled = false; ctx.globalAlpha = 0.5;\
             ctx.drawImage(i, 0, 0, 2, 2, 90, 30, -10, -10); log.push(px(ctx, 85, 25));\
             read('arity', function () {{ ctx.drawImage(i, 0, 0, 1); }});\
             read('type', function () {{ ctx.drawImage({{}}, 0, 0); }});\
           }};\
           i.src = {:?};</script></body>",
        data_picture()
    );
    let mut b = page(&html);
    frame(&mut b);
    assert_eq!(
        run(&mut b, "log.join('|')"),
        "\"255,0,0,255|0,0,255,255|0,0,255,128|0,0,0,0\
         |255,0,0,255|13,0,242,255\
         |0,0,255,255|0,0,255,255\
         |255,0,0,128\
         |arity TypeError|type TypeError\""
    );
}

#[test]
fn canvases_draw_on_each_other_and_on_themselves() {
    let mut b = page(&format!(
        "<body><script>{READ}\
           function make(w, h) {{ var c = document.createElement('canvas'); c.width = w; c.height = h; return c; }}\
           var a = make(4, 4), b = make(8, 8), x = a.getContext('2d'), y = b.getContext('2d');\
           x.fillStyle = '#f00'; x.fillRect(0, 0, 2, 4);\
           y.drawImage(a, 2, 2); log.push(px(y, 2, 2), px(y, 4, 2));\
           x.drawImage(a, 2, 0); log.push(px(x, 3, 3));\
           read('empty', function () {{ y.drawImage(make(0, 5), 0, 0); }});\
           y.globalCompositeOperation = 'copy'; y.drawImage(make(1, 1), 0, 0); log.push(px(y, 2, 2));\
           y.globalCompositeOperation = 'source-over'; y.scale(2, 2);\
           y.fillStyle = y.createPattern(a, 'no-repeat'); y.fillRect(0, 0, 8, 8);\
           x.clearRect(0, 0, 4, 4); log.push(px(y, 7, 7), px(y, 0, 0));\
         </script></body>"
    ));
    assert_eq!(
        run(&mut b, "log.join('|')"),
        "\"255,0,0,255|0,0,0,0|255,0,0,255|empty InvalidStateError|0,0,0,0|255,0,0,255|255,0,0,255\""
    );
}

#[test]
fn image_data_goes_there_and_back() {
    let mut b = page(&format!(
        "<body><canvas id=c width=10 height=10></canvas><script>{READ}\
           var ctx = document.getElementById('c').getContext('2d');\
           var d = new ImageData(new Uint8ClampedArray([1, 2, 3, 255, 200, 100, 50, 255, 9, 9, 9, 0, 0, 255, 0, 255]), 2);\
           log.push([d.width, d.height, d.data.length].join());\
           ctx.beginPath(); ctx.clip(); ctx.globalAlpha = 0; ctx.translate(5, 5);\
           ctx.putImageData(d, 3, 4); log.push(px(ctx, 3, 4), px(ctx, 4, 4), px(ctx, 3, 5), px(ctx, 4, 5));\
           ctx.putImageData(d, 0, 0, 1, 1, 1, 1); log.push(px(ctx, 0, 0), px(ctx, 1, 1));\
           ctx.putImageData(d, -1, -1); log.push(px(ctx, 0, 0));\
           read('size', function () {{ new ImageData(new Uint8ClampedArray(12), 2); }});\
           read('array', function () {{ new ImageData([1, 2, 3, 4], 1); }});\
           read('fake', function () {{ ctx.putImageData({{ width: 1, height: 1, data: [] }}, 0, 0); }});\
         </script></body>"
    ));
    assert_eq!(
        run(&mut b, "log.join('|')"),
        "\"2,2,16|1,2,3,255|200,100,50,255|0,0,0,0|0,255,0,255|0,0,0,0|0,255,0,255|0,255,0,255\
         |size IndexSizeError|array TypeError|fake TypeError\""
    );
}

#[test]
fn a_canvas_becomes_a_file_and_the_file_a_picture() {
    let mut b = page(&format!(
        "<body><script>{READ}\
           var c = document.createElement('canvas'), ctx = c.getContext('2d'); c.width = 6; c.height = 3;\
           ctx.fillStyle = '#0080ff'; ctx.fillRect(0, 0, 3, 3);\
           var url = c.toDataURL(), jpeg = c.toDataURL('image/jpeg', 0.5);\
           log.push(url.slice(0, 22), jpeg.slice(0, 23), c.toDataURL('image/x-none').slice(0, 14));\
           var i = new Image(); i.onload = function () {{\
             var d = document.createElement('canvas').getContext('2d'); d.drawImage(i, 0, 0);\
             log.push([i.naturalWidth, i.naturalHeight].join('x'), px(d, 1, 1), px(d, 4, 1)); }}; i.src = url;\
           c.toBlob(function (blob) {{ log.push(blob.type + (blob.size > 50)); }});\
           c.height = 0; log.push(c.toDataURL()); c.toBlob(function (blob) {{ log.push('none ' + blob); }});\
         </script></body>"
    ));
    for _ in 0..3 {
        frame(&mut b);
    }
    let log = run(&mut b, "log.slice().sort().join('|')");
    assert_eq!(
        log,
        "\"0,0,0,0|0,128,255,255|6x3|data:,|data:image/jpeg;base64,|data:image/png\
         |data:image/png;base64,|image/pngtrue|none null\""
    );
}

#[test]
fn another_origins_picture_draws_but_its_pixels_stay_unread() {
    let other = picture_server("");
    let own = picture_server(&format!("{other}/plain.svg"));
    let url = net::Url::parse(&format!("{own}/page.html")).unwrap();
    let mut b = page_at(
        Some(url),
        &format!(
            "<!DOCTYPE html><html><body>\
             <img src='{own}/plain.svg'><img src='{other}/plain.svg'><img src='{other}/shared.svg'>\
             <img src='{other}/shared.svg' crossorigin><img src='{other}/plain.svg' crossorigin>\
             <img src='{own}/away'><canvas id=shown width=4 height=2></canvas><script>{READ}\
             window.addEventListener('load', function () {{\
               Array.from(document.images).forEach(function (img, n) {{\
                 var c = document.createElement('canvas'), ctx = c.getContext('2d');\
                 ctx.drawImage(img, 0, 0);\
                 read(n, function () {{ return px(ctx, 0, 0) + (c.toDataURL().length > 99); }});\
                 if (n !== 1) return;\
                 read('url', function () {{ c.toDataURL(); }}); read('blob', function () {{ c.toBlob(function () {{}}); }});\
                 var d = document.createElement('canvas').getContext('2d'); d.drawImage(c, 0, 0);\
                 read('canvas of it', function () {{ px(d, 0, 0); }});\
                 var e = document.createElement('canvas').getContext('2d'); e.fillStyle = e.createPattern(img, 'repeat');\
                 read('style only', function () {{ return px(e, 0, 0); }});\
                 e.fillRect(0, 0, 1, 1); read('pattern of it', function () {{ px(e, 0, 0); }});\
                 c.width = 5; read('cleared', function () {{ return px(ctx, 0, 0); }});\
                 document.getElementById('shown').getContext('2d').drawImage(img, 0, 0);\
               }});\
             }});</script></body></html>"
        ),
    );
    let commands = frame(&mut b);
    assert_eq!(
        run(&mut b, "log.join('|')"),
        "\"0 255,0,0,255true|1 SecurityError|url SecurityError|blob SecurityError\
         |canvas of it SecurityError|style only 0,0,0,0|pattern of it SecurityError|cleared 0,0,0,0\
         |2 SecurityError|3 255,0,0,255true|4 SecurityError|5 SecurityError\""
    );
    let shown = canvases(&commands)[0].bitmap.as_ref().unwrap();
    assert_eq!(shown.pixel(0, 0), Some([255, 0, 0, 255]));
}

#[test]
fn text_and_its_shadow_are_on_the_screen() {
    let mut browser = page(
        "<body style='margin:0'><canvas id='c' width='100' height='40'></canvas><script>\
         var x = document.getElementById('c').getContext('2d');\
         x.font = '16px sans-serif'; x.fillStyle = '#f00';\
         x.shadowColor = '#0f0'; x.shadowOffsetX = 50;\
         x.fillText('H', 10, 20);</script>",
    );
    let commands = frame(&mut browser);
    // The first column of the H, and of its shadow.
    assert_eq!(pixel(&commands, 11, 10), RED);
    assert_eq!(pixel(&commands, 61, 10), LIME);
    assert_eq!(pixel(&commands, 11, 30), WHITE);
}

#[test]
fn a_font_follows_the_element_and_text_its_direction() {
    let mut browser = page(
        "<html><body><div dir='rtl' style='font-size:20px'>\
         <canvas id='c' width='100' height='40'></canvas></div>\
         <script>var x = document.getElementById('c').getContext('2d');\
         var out = document.createElement('canvas').getContext('2d');</script></body></html>",
    );
    assert_eq!(
        run(
            &mut browser,
            "x.font = '2em Arial'; out.font = '200% Arial'; x.font + ' ' + out.font"
        ),
        r#""40px Arial 20px Arial""#
    );
    // `start` is the right end here, so the text goes left of the point.
    let left = |browser: &mut BrowserState, direction: &str| {
        let source = format!(
            "x.direction = '{direction}'; var m = x.measureText('ab');\
             (m.actualBoundingBoxLeft > m.width / 2) + ''"
        );
        run(browser, &source)
    };
    assert_eq!(left(&mut browser, "inherit"), r#""true""#);
    assert_eq!(left(&mut browser, "ltr"), r#""false""#);
    // save() keeps the font on both sides.
    assert_eq!(
        run(
            &mut browser,
            "x.save(); var w = x.measureText('ab').width; x.font = '8px Arial'; \
             var small = x.measureText('ab').width; x.restore(); \
             [small < w, x.measureText('ab').width === w, x.font].join()"
        ),
        r#""true,true,40px Arial""#
    );
    // Half an emoji, as cutting a string leaves.
    assert_eq!(
        run(
            &mut browser,
            "x.fillText('\\ud83d', 0, 0); x.measureText('a\\ud83d').width > 0 ? 'ok' : ''"
        ),
        r#""ok""#
    );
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

#[test]
fn a_tainted_canvas_cannot_be_exported_through_a_lookalike() {
    let away = picture_server("/plain.svg");
    let mut b = page_at(
        Some(net::Url::parse("https://example.test/page").unwrap()),
        &format!(
            "<html><body><img id='i' src='{away}/plain.svg'>\
             <canvas id='clean'></canvas><canvas id='dirty'></canvas><script>\
             var out = 'none', clean = document.getElementById('clean'),\
                 dirty = document.getElementById('dirty');\
             dirty.getContext('2d');\
             document.getElementById('i').onload = function () {{\
               dirty.getContext('2d').drawImage(this, 0, 0); out = [];\
               ['toDataURL', 'toBlob'].forEach(function (name) {{\
                 [0, 1].forEach(function (from) {{\
                   var asked = from;\
                   var it = {{ get _nodeId() {{ return asked++ ? dirty._nodeId : clean._nodeId; }} }};\
                   try {{ dirty[name].call(it, function () {{}}); out.push('clean'); }}\
                   catch (e) {{ out.push(e.name); }}\
                 }});\
               }});\
             }};</script></body></html>"
        ),
    );
    frame(&mut b);
    // The one it names first is the one it gets.
    assert_eq!(
        run(&mut b, "String(out)"),
        r#""clean,SecurityError,clean,SecurityError""#
    );
}

#[test]
fn text_direction_is_the_computed_one() {
    // Whether `text`, at its start, runs left from the point.
    let rtl = |css: &str, around: &str, canvas: &str| {
        let mut browser = page(&format!(
            "<html><head><style>{css}</style></head><body><div {around}>\
             <p><canvas id='c' {canvas}>\u{5d0}</canvas></p></div><script>\
             var x = document.getElementById('c').getContext('2d');</script></body></html>"
        ));
        let source = "var m = x.measureText('ab'); (m.actualBoundingBoxLeft > m.width / 2) + ''";
        run(&mut browser, source) == r#""true""#
    };
    assert!(rtl("canvas { direction: rtl }", "", ""));
    assert!(rtl("div { direction: rtl }", "", ""));
    assert!(rtl("", "style='direction: RTL'", ""));
    assert!(rtl("", "dir='RTL'", ""));
    assert!(rtl("", "", "dir='auto'"));
    assert!(rtl(
        "p { direction: ltr } canvas { direction: rtl }",
        "",
        ""
    ));
    // The style is over the attribute, and the nearest over the rest.
    assert!(!rtl("div { direction: ltr }", "dir='rtl'", ""));
    assert!(!rtl("div { direction: rtl }", "", "dir='ltr'"));
    assert!(!rtl("@media print { div { direction: rtl } }", "", ""));
    assert!(!rtl("", "style='flex-direction: row'", ""));

    // A sheet that comes later counts too.
    let mut browser = page(
        "<html><body><canvas id='c'></canvas><script>\
         var x = document.getElementById('c').getContext('2d');\
         function left() { var m = x.measureText('ab');\
           return m.actualBoundingBoxLeft > m.width / 2; }</script></body></html>",
    );
    let source = "var out = [left()], s = document.createElement('style');\
         s.textContent = 'body { direction: rtl }'; document.body.appendChild(s);\
         out.push(left()); s.remove(); out.push(left()); out.join()";
    assert_eq!(run(&mut browser, source), r#""false,true,false""#);
}

#[test]
fn an_images_cross_origin_is_its_attribute() {
    let mut b = page("<html><body><p></p></body></html>");
    assert_eq!(
        run(
            &mut b,
            "var i = new Image(), log = [i.crossOrigin];\
             i.crossOrigin = 'anonymous'; log.push(i.getAttribute('crossorigin'));\
             i.crossOrigin = 'USE-credentials'; log.push(i.crossOrigin);\
             i.crossOrigin = ''; log.push(i.crossOrigin);\
             i.crossOrigin = null; log.push(i.hasAttribute('crossorigin')); log.join('|')"
        ),
        r#""|anonymous|use-credentials|anonymous|false""#
    );
}
