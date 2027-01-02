//! Whose fonts a page is measured with. The font system is one for the
//! process, so these take turns and share it with no other test.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use mb_page::chrome::CHROME_HEIGHT;
use mb_page::input::{TabKey, WindowInput};
use mb_page::palette::Tone;
use mb_page::render::{DisplayCommand, rasterize};
use mb_page::state::{
    BrowserState, FontFile, HistoryEntry, PageFont, Session, StartOptions, TabOwner, Tabs,
    install_fonts, shared_font_system, shared_swash_cache, start_state,
};
use mb_render::font_system::hold;

/// One glyph, U+FBEE5, a whole em wide (also in `canvas_text.rs`).
const FONT: &[u8] = include_bytes!("fixtures/picture-font.ttf");

/// A page of one such character at 40px, and what its script measures it
/// at while the page loads.
const PAGE: &str = "<body style='margin:0'><span id=s \
    style='font-size:40px'>\u{fbee5}</span><script>\
    var x = document.createElement('canvas').getContext('2d');\
    x.font = '40px sans-serif';\
    var early = x.measureText('\u{fbee5}').width;\
    </script></body>";

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// [`FONT`] with its glyphs `ems` wide.
fn font(ems: u16) -> PageFont {
    let u16_at = |at: usize| u16::from_be_bytes([FONT[at], FONT[at + 1]]);
    let table = |tag: &[u8]| {
        (0..u16_at(4) as usize)
            .map(|i| 12 + 16 * i)
            .find(|at| &FONT[*at..at + 4] == tag)
            .map(|at| ((u16_at(at + 8) as usize) << 16) + u16_at(at + 10) as usize)
            .unwrap()
    };
    let em = u16_at(table(b"head") + 18);
    let mut data = FONT.to_vec();
    for i in 0..u16_at(table(b"hhea") + 34) as usize {
        let at = table(b"hmtx") + 4 * i;
        data[at..at + 2].copy_from_slice(&(em * ems).to_be_bytes());
    }
    PageFont::from_file(data)
}

fn page(font_data: Vec<PageFont>) -> HistoryEntry {
    HistoryEntry {
        address_input: String::new(),
        document_html: PAGE.into(),
        stylesheet: String::new(),
        images: HashMap::new(),
        font_data,
        font_files: mb_page::fonts::FontFiles::default(),
        external_scripts: HashMap::new(),
        current_url: None,
        status_text: String::new(),
        status_color: Tone::Ink,
        content_language: None,
        link_sheets: HashMap::new(),
        opener_policy: Default::default(),
        favicon: None,
        due: Default::default(),
    }
}

fn browser(system_fonts: bool) -> BrowserState {
    let mut browser = BrowserState::new(
        String::new(),
        String::new(),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    );
    browser.set_system_fonts(system_fonts);
    browser
}

fn frame(browser: &mut BrowserState) {
    browser.display_list(800, 600, &WindowInput::default());
}

fn read(browser: &mut BrowserState, script: &str) -> String {
    let shown = browser.js.execute(script).unwrap();
    shown.trim_matches('"').to_string()
}

/// How wide the page's script saw the character, and how wide it is in the
/// next frame.
fn widths(browser: &mut BrowserState) -> String {
    frame(browser);
    read(
        browser,
        "early + ',' + document.getElementById('s').offsetWidth",
    )
}

#[test]
fn a_page_is_measured_with_its_own_fonts_from_its_first_script_on() {
    let _turn = turn();
    let mut browser = browser(true);
    browser.commit_navigation(page(vec![font(1)]));
    assert_eq!(widths(&mut browser), "40,40");
    // As many fonts, but others.
    browser.commit_navigation(page(vec![font(2)]));
    assert_eq!(widths(&mut browser), "80,80");
    browser.go_back();
    assert_eq!(widths(&mut browser), "40,40");
    browser.go_forward();
    assert_eq!(widths(&mut browser), "80,80");
}

#[test]
fn a_view_measured_with_other_fonts_is_not_reused() {
    let _turn = turn();
    let (mut one, mut other) = (browser(true), browser(true));
    one.commit_navigation(page(vec![font(1)]));
    assert_eq!(widths(&mut one), "40,40");
    other.commit_navigation(page(vec![font(3)]));
    assert_eq!(widths(&mut other), "120,120");
    // Nothing changed on the first page, but its fonts have to come back.
    assert_eq!(widths(&mut one), "40,40");
    assert_eq!(
        read(&mut one, "'' + x.measureText('\u{fbee5}').width"),
        "40"
    );

    // Its scripts come before its layout in a frame.
    read(
        &mut one,
        "requestAnimationFrame(function () { early = x.measureText('\u{fbee5}').width; })",
    );
    other.commit_navigation(page(vec![font(2)]));
    assert_eq!(widths(&mut one), "40,40");

    // One that installs none is measured with whatever is there.
    let mut without = browser(false);
    without.commit_navigation(page(vec![font(2)]));
    assert_eq!(widths(&mut without), "40,40");
    install_fonts(&[font(2)]);
    assert_eq!(widths(&mut without), "40,80");
}

#[test]
fn an_error_page_shows_in_the_frame_that_asks_for_it() {
    // (Enter in an empty address bar.) The error page's fonts are in by the
    // end of that frame: the page before it can't be painted with them.
    let _turn = turn();
    let mut browser = browser(true);
    let mut entry = page(vec![font(1)]);
    entry.document_html = "<body style='margin:0;font-size:40px'>\u{fbee5}</body>".into();
    entry.current_url = mb_page::net::Url::parse("http://127.0.0.1:9/").ok();
    browser.commit_navigation(entry);
    let mut shown = |enter| {
        browser.address_input.clear();
        browser.address_bar_focused = enter;
        let input = WindowInput {
            enter_pressed: enter,
            ..WindowInput::default()
        };
        let commands = browser.display_list(800, 600, &input);
        let glyph =
            |c: &DisplayCommand| matches!(c, DisplayCommand::Text(t) if t.text == "\u{fbee5}");
        (commands.iter().any(glyph), browser.current_url.is_some())
    };
    assert_eq!(shown(false), (true, true));
    assert_eq!(shown(true), (false, false));
}

#[test]
fn a_page_that_is_back_has_its_painted_glyphs() {
    // Tabs take turns: painting every glyph again took the page's next frame.
    let _turn = turn();
    let glyphs = || hold(shared_swash_cache().unwrap()).image_cache.len();
    let paint = |browser: &mut BrowserState| {
        let commands = browser.display_list(800, 600, &WindowInput::default());
        rasterize(&commands, 800, 600);
    };
    let (mut one, mut other) = (browser(true), browser(true));
    one.commit_navigation(page(vec![font(4)]));
    paint(&mut one);
    let painted = glyphs();
    assert!(painted > 0);
    other.commit_navigation(page(vec![font(5)]));
    frame(&mut other);
    assert_eq!(glyphs(), 0);
    frame(&mut one);
    assert_eq!(glyphs(), painted);
    // Not for good: the ones used longest ago go.
    for ems in 6..16 {
        other.commit_navigation(page(vec![font(ems)]));
    }
    frame(&mut one);
    assert_eq!(glyphs(), 0);
    // A very large one isn't kept, to be painted again as it is.
    read(
        &mut one,
        "document.getElementById('s').style.fontSize = '1200px'",
    );
    paint(&mut one);
    let largest = || {
        let cache = hold(shared_swash_cache().unwrap());
        let images = cache.image_cache.values().flatten();
        images.map(|image| image.data.len()).max()
    };
    assert!(largest() < Some(300 * 300), "{:?}", largest());
    // And not so many that they take megabytes.
    read(
        &mut one,
        "var s = document.getElementById('s'), glyph = s.textContent;\
         for (var size = 128; size <= 256; size++) {\
             var one = document.createElement('b');\
             one.style = 'position: absolute; top: 0; left: 0; font-size: ' + size + 'px';\
             one.textContent = glyph;\
             s.append(one);\
         } ''",
    );
    paint(&mut one);
    assert!(glyphs() > 128);
    frame(&mut other);
    frame(&mut one);
    assert_eq!(glyphs(), 0);
}

#[test]
fn a_page_font_is_for_the_weight_its_rule_says() {
    let _turn = turn();
    let mut bold = font(2);
    bold.face.weight = (700, 700);
    let mut browser = browser(true);
    browser.commit_navigation(page(vec![font(1), bold]));
    assert_eq!(widths(&mut browser), "40,40");
    read(&mut browser, "document.body.style.fontWeight = 'bold'");
    assert_eq!(widths(&mut browser), "40,80");
}

fn named(name: &str, ems: u16) -> PageFont {
    let mut font = font(ems);
    font.face.family = name.into();
    font
}

#[test]
fn a_page_font_goes_by_the_name_in_its_rule() {
    let _turn = turn();
    let mut browser = browser(true);
    browser.commit_navigation(page(vec![named("One", 1), named("Two Three", 2)]));
    frame(&mut browser);
    let mut width = |family: &str| {
        let script = format!(
            "document.getElementById('s').style.fontFamily = `{family}`;\
             x.font = `40px {family}`; early = x.measureText('\u{fbee5}').width"
        );
        read(&mut browser, &script);
        widths(&mut browser)
    };
    assert_eq!(width("One"), "40,40");
    assert_eq!(width("'Two Three'"), "80,80");
    // The first one there, in any case.
    assert_eq!(width("Nowhere, 'TWO three', One, monospace"), "80,80");
}

#[test]
fn bold_text_stays_in_a_page_font_that_has_no_bold() {
    let _turn = turn();
    let mut browser = browser(true);
    let mut other = named("Other", 3);
    other.face.weight = (700, 700);
    browser.commit_navigation(page(vec![named("One", 1), other]));
    frame(&mut browser);
    let script = "var s = document.getElementById('s').style;\
        s.fontWeight = 'bold'; s.fontFamily = 'One'";
    read(&mut browser, script);
    assert_eq!(widths(&mut browser), "40,40");
    read(&mut browser, "s.fontFamily = 'One, Other'");
    assert_eq!(widths(&mut browser), "40,40");
    read(&mut browser, "s.fontFamily = 'Other'; s.fontWeight = 400");
    assert_eq!(widths(&mut browser), "40,120");
}

#[test]
fn text_a_light_page_font_has_not_is_in_the_default_font() {
    let _turn = turn();
    let mut browser = browser(true);
    let mut light = named("One", 1);
    light.face.weight = (300, 300);
    browser.commit_navigation(page(vec![light]));
    frame(&mut browser);
    let mut width = |family: &str| {
        let script = format!(
            "document.getElementById('s').style.fontFamily = '{family}';\
             document.getElementById('s').textContent = '2026 \u{fbee5}'"
        );
        read(&mut browser, &script);
        widths(&mut browser)
    };
    assert_eq!(width("One"), width("sans-serif"));
}

#[test]
fn a_button_and_the_caret_are_measured_in_the_font_they_are_in() {
    let _turn = turn();
    let mut browser = browser(true);
    let mut bold = named("One", 2);
    bold.face.weight = (700, 700);
    let mut entry = page(vec![named("One", 1), bold]);
    entry.document_html =
        "<body style='margin:0'><style>input { font: 40px One; padding: 0; border: 0 }</style>\
        <input id=b type=button value='\u{fbee5}'><br><input id=t value='\u{fbee5}'>"
            .into();
    browser.commit_navigation(entry);
    frame(&mut browser);
    let mut measure = |weight: u16| {
        let script = format!(
            "var t = document.getElementById('t'), b = document.getElementById('b');\
             t.style.fontWeight = b.style.fontWeight = {weight}; t.focus()"
        );
        read(&mut browser, &script);
        let commands = browser.display_list(800, 600, &WindowInput::default());
        let shown = read(
            &mut browser,
            "b.offsetWidth + ',' + t.getBoundingClientRect().x",
        );
        let (button, left) = shown.split_once(',').unwrap();
        let mut caret = None;
        mb_page::render::walk_commands(&commands, &mut |command| {
            if let DisplayCommand::SolidRect(_, bar) = command
                && (bar.width, bar.height) == (1.0, 42.0)
            {
                caret = Some(bar.x - left.parse::<f32>().unwrap());
            }
        });
        (button.to_string(), caret)
    };
    assert_eq!(measure(400), ("40".into(), Some(40.0)));
    assert_eq!(measure(700), ("80".into(), Some(80.0)));
}

#[test]
fn the_name_inside_a_page_font_calls_nothing() {
    // `monospace` is looked up as "Noto Sans Mono", other text as "Open
    // Sans": a page's file with that name inside took all of its text.
    let _turn = turn();
    let mut browser = browser(true);
    browser.commit_navigation(page(vec![font(1)]));
    frame(&mut browser);
    let fonts = hold(shared_font_system().unwrap());
    let own: Vec<_> = fonts
        .db()
        .faces()
        .filter(|face| face.families[0].0.starts_with('@'))
        .collect();
    assert!(!own.is_empty());
    for face in own {
        assert_eq!(face.families.len(), 1);
        assert_eq!(face.post_script_name, "@0");
    }
}

// ---- Which files a page's fonts come from ----------------------------------

type Asked = std::sync::Arc<Mutex<Vec<String>>>;

/// A server of pages (`text/html`), sheets (`.css`) and files, and every path
/// it was asked for. A path that ends in `slow` waits for `release`.
fn serve(files: Vec<(&str, Vec<u8>)>) -> (String, Asked, std::sync::mpsc::Sender<()>) {
    use std::io::{Read, Write};
    let files: HashMap<String, Vec<u8>> = files
        .into_iter()
        .map(|(path, body)| (path.into(), body))
        .collect();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let site = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let asked = Asked::default();
    let (release, released) = std::sync::mpsc::channel();
    let seen = asked.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 4096];
            let n = stream.read(&mut request).unwrap_or(0);
            let head = String::from_utf8_lossy(&request[..n]).to_string();
            let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
            hold(&seen).push(path.clone());
            if path.ends_with("slow") {
                let _ = released.recv();
            }
            if path.ends_with("late.ttf") {
                // Past `FONT_WAIT`.
                std::thread::sleep(std::time::Duration::from_millis(3100));
            }
            let kind = match path.rsplit('.').next() {
                Some("css") => "text/css",
                _ if path.contains('.') => "font/ttf",
                _ => "text/html",
            };
            let (status, body) = match files.get(&path) {
                Some(body) => ("200 OK", body.clone()),
                None => ("404 Not Found", Vec::new()),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&[head.as_bytes(), &body].concat());
        }
    });
    (site, asked, release)
}

fn hold_sorted(asked: &Asked) -> String {
    let mut paths = std::mem::take(&mut *hold(asked));
    paths.sort();
    paths.join(" ")
}

fn file(ems: u16) -> Vec<u8> {
    match font(ems).file {
        FontFile::Bytes(data) => data.to_vec(),
        FontFile::Machine(_) | FontFile::Unasked(_) => unreachable!(),
    }
}

/// [`file`], but the character is `ch`.
fn file_of(ch: char, ems: u16) -> Vec<u8> {
    let mut data = file(ems);
    let old = 0xfbee5_u32.to_be_bytes().repeat(2);
    let at = data.windows(8).position(|bytes| bytes == old).unwrap();
    data[at..at + 8].copy_from_slice(&u32::from(ch).to_be_bytes().repeat(2));
    data
}

/// A page with `css` and an inline `<p id=s>` of `text` at 40px in `family`.
fn text_page(css: &str, family: &str, text: &str) -> Vec<u8> {
    format!(
        "<html><head><style>{css} #s {{ font: 40px {family}; display: inline-block }}</style>\
         </head><body style='margin:0'><p id=s>{text}</p></body></html>"
    )
    .into_bytes()
}

/// How many ems wide `#s` is in the next frame.
fn ems(browser: &mut BrowserState) -> f32 {
    frame(browser);
    let width = "'' + document.getElementById('s').getBoundingClientRect().width";
    read(browser, width).parse::<f32>().unwrap() / 40.0
}

fn visit(url: &str, progressive: bool, system_fonts: bool) -> BrowserState {
    let options = StartOptions {
        progressive,
        system_fonts,
        ..StartOptions::default()
    };
    start_state(Some(url.into()), options)
}

/// [`PAGE`] with `head` in it, its character in `family`.
fn page_in(family: &str, head: &str) -> Vec<u8> {
    PAGE.replace("font-size:40px", &format!("font:40px {family}"))
        .replace("40px sans-serif", &format!("40px {family}"))
        .replace("<body", &format!("<html><head>{head}</head><body"))
        .into_bytes()
}

#[test]
fn a_font_file_is_where_its_sheet_says() {
    let _turn = turn();
    // With a byte order mark, as some editors write it.
    let sheet = "\u{feff}@charset 'utf-8';\
        @font-face{font-family:A;src:url(../fonts/a.ttf?v=4.7#x)}\
        @font-face{font-family:B;src:url(b)}\
        @media print{@font-face{font-family:P;src:url(print.ttf)}}";
    let inline = "<link rel=stylesheet href=/static/css/s.css><style>\
        /* @font-face{font-family:C;src:url(comment.ttf)} */\
        @font-face{font-family:C;src:url(c.ttf) format('truetype')}</style>";
    let mut files = vec![
        ("/static/css/s.css", sheet.as_bytes().to_vec()),
        ("/static/fonts/a.ttf?v=4.7", file(2)),
        ("/static/css/b", file(3)),
        ("/post/c.ttf", file(4)),
    ];
    let pages = [("/post/a", "A"), ("/post/b", "B"), ("/post/c", "C")];
    files.extend(pages.map(|(path, family)| (path, page_in(family, inline))));
    let (site, asked, _) = serve(files);
    for ((path, _), ems) in pages.into_iter().zip([2, 3, 4]) {
        let mut browser = visit(&format!("{site}{path}"), false, true);
        // The page's script sees it already.
        assert_eq!(widths(&mut browser), format!("{0},{0}", 40 * ems));
        assert_eq!(
            hold_sorted(&asked),
            format!("{path} /post/c.ttf /static/css/b /static/css/s.css /static/fonts/a.ttf?v=4.7")
        );
    }
}

#[test]
fn a_rule_goes_on_to_its_next_source() {
    let _turn = turn();
    let data: String = file(5).iter().map(|byte| format!("%{byte:02x}")).collect();
    let head = format!(
        "<style>@font-face{{font-family:A;src:url(a.eot);src:url(a.eot?#iefix) format('embedded-opentype'),\
         url(a.woff2) format('woff2'),url(gone.ttf),url(text.ttf),url(a.ttf),url(never.ttf)}}\
         @font-face{{font-family:B;src:local('no such font'),url('data:font/ttf,{data}')}}</style>"
    );
    let (site, asked, _) = serve(vec![
        ("/a", page_in("A", &head)),
        ("/b", page_in("B", &head)),
        ("/text.ttf", b"no font".to_vec()),
        ("/a.ttf", file(2)),
    ]);
    let mut browser = visit(&format!("{site}/a"), false, true);
    assert_eq!(widths(&mut browser), "80,80");
    // The frame doesn't ask again for what it knows.
    assert_eq!(
        hold_sorted(&asked),
        "/a /a.ttf /a.woff2 /gone.ttf /text.ttf"
    );
    let mut browser = visit(&format!("{site}/b"), false, true);
    assert_eq!(widths(&mut browser), "200,200");
}

#[test]
fn a_packed_font_is_unpacked() {
    let _turn = turn();
    const WOFF: &[u8] = include_bytes!("fixtures/picture-font.woff");
    const WOFF2: &[u8] = include_bytes!("fixtures/picture-font.woff2");
    let css = "\
        @font-face{font-family:A;src:url(a.woff2) format('woff2'),url(never.ttf)}\
        @font-face{font-family:B;src:url(b.woff)}\
        @font-face{font-family:C;src:url(half.woff2) format('woff2'),url(half.woff),url(c.ttf)}\
        @font-face{font-family:D;src:url(d.ttf)}";
    // Longer than a font can unpack to, the file says.
    let mut huge = WOFF.to_vec();
    huge[44 + 12..44 + 16].copy_from_slice(&u32::MAX.to_be_bytes());
    let mut files = vec![
        ("/a.woff2", WOFF2.to_vec()),
        ("/b.woff", WOFF.to_vec()),
        ("/half.woff2", WOFF2[..WOFF2.len() / 2].to_vec()),
        ("/half.woff", huge),
        ("/c.ttf", file(7)),
        (
            "/d.ttf",
            include_bytes!("fixtures/picture-font.ttf").to_vec(),
        ),
    ];
    for (path, family) in [("/A", "A"), ("/B", "B"), ("/C", "C"), ("/D", "D")] {
        files.push((path, text_page(css, family, "&#xfbee5;")));
    }
    let (site, asked, _) = serve(files);
    let wide = |path: &str| ems(&mut visit(&format!("{site}{path}"), false, true));
    let font = wide("/D");
    assert_ne!(font, 7.0);
    assert_eq!([wide("/A"), wide("/B"), wide("/C")], [font, font, 7.0]);
    assert!(!hold_sorted(&asked).contains("never"));
}

#[test]
fn a_font_a_script_adds_is_there_in_the_next_frame() {
    let _turn = turn();
    let (site, asked, _) = serve(vec![
        ("/", page_in("A, B, C, D", "<style id=st>p{}</style>")),
        (
            "/css/s.css",
            b"@font-face{font-family:B;src:url(b.ttf)}".to_vec(),
        ),
        ("/css/b.ttf", file(3)),
        ("/a.ttf", file(2)),
        ("/c.ttf", file(4)),
        ("/d.ttf", file(5)),
    ]);
    let mut browser = visit(&format!("{site}/"), false, true);
    frame(&mut browser);
    hold_sorted(&asked);
    let mut after = |script: &str| {
        read(&mut browser, script);
        let width = widths(&mut browser);
        let width = width.split(',').nth(1).unwrap().to_string();
        frame(&mut browser);
        (width, hold_sorted(&asked))
    };
    let is = |width: &str, asked: &str| (width.to_string(), asked.to_string());
    // `insertRule`.
    let rule = "document.getElementById('st').sheet.insertRule('@font-face{font-family:D;src:url(d.ttf)}', 0)";
    assert_eq!(after(rule), is("200", "/d.ttf"));
    // A `<style>`.
    let style = "var s = document.createElement('style'); document.body.appendChild(s);\
         s.textContent = '@font-face{font-family:C;src:url(gone.ttf),url(c.ttf)}'";
    assert_eq!(after(style), is("160", "/c.ttf /gone.ttf"));
    // A `<link>`, relative to the sheet.
    let link = "var l = document.createElement('link'); l.rel = 'stylesheet';\
         l.href = '/css/s.css'; document.body.appendChild(l)";
    assert_eq!(after(link), is("120", "/css/b.ttf /css/s.css"));
    // Back and forth, nothing is asked for twice.
    assert_eq!(after("l.media = 'print'"), is("160", ""));
    assert_eq!(after("l.media = 'all'"), is("120", ""));
    let wide = "s.textContent = '@media (min-width: 800px) {\
         @font-face{font-family:A;src:url(a.ttf)}}'";
    assert_eq!(after(wide), is("80", "/a.ttf"));
    browser.display_list(700, 600, &WindowInput::default());
    let now = "'' + document.getElementById('s').offsetWidth";
    assert_eq!(read(&mut browser, now), "120");
}

#[test]
fn a_window_goes_on_drawing_while_an_added_font_is_on_its_way() {
    let _turn = turn();
    let (site, _, release) = serve(vec![("/", page_in("A", "")), ("/a.ttf?slow", file(2))]);
    let mut browser = visit(&format!("{site}/"), true, true);
    let before = widths(&mut browser);
    read(
        &mut browser,
        "var s = document.createElement('style'); document.body.appendChild(s);\
         s.textContent = '@font-face{font-family:A;src:url(a.ttf?slow)}'",
    );
    assert_eq!(widths(&mut browser), before);
    // Without a window to wake it looks again soon.
    let delay = browser.next_frame_delay(0).unwrap();
    assert!(delay.as_millis() <= 16);
    release.send(()).unwrap();
    until_wide(&mut browser);
}

/// Frames until a font two ems wide is in.
fn until_wide(browser: &mut BrowserState) {
    let started = std::time::Instant::now();
    while !widths(browser).ends_with(",80") {
        assert!(started.elapsed().as_secs() < 10);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn a_page_waits_only_so_long_for_its_fonts() {
    let _turn = turn();
    let rule = "@font-face{font-family:A;src:url(late.ttf),url(gone.ttf),url(a.ttf?slow)}";
    let (site, asked, release) = serve(vec![
        ("/", page_in("A", &format!("<style>{rule}</style>"))),
        ("/later", page_in("A", "")),
        ("/a.ttf?slow", file(2)),
    ]);
    // It lands after the first source, and has the font later.
    let mut browser = visit(&format!("{site}/"), true, true);
    assert_eq!(hold_sorted(&asked), "/ /late.ttf");
    assert!(!widths(&mut browser).ends_with(",80"));
    release.send(()).unwrap();
    until_wide(&mut browser);
    assert_eq!(hold_sorted(&asked), "/a.ttf?slow /gone.ttf");
    // A browser that waits has waited enough: its first frame doesn't.
    let mut browser = visit(&format!("{site}/"), false, true);
    let started = std::time::Instant::now();
    assert!(!widths(&mut browser).ends_with(",80"));
    assert!(started.elapsed().as_secs() < 2);
    release.send(()).unwrap();
    until_wide(&mut browser);
    hold_sorted(&asked);
    // A frame of its own waits as long for a rule that a script adds.
    release.send(()).unwrap();
    let mut browser = visit(&format!("{site}/later"), false, true);
    let add = format!(
        "var s = document.createElement('style'); document.head.appendChild(s);\
         s.textContent = '{rule}'"
    );
    read(&mut browser, &add);
    let started = std::time::Instant::now();
    until_wide(&mut browser);
    assert!(started.elapsed().as_secs() >= 3);
    assert_eq!(
        hold_sorted(&asked),
        "/a.ttf?slow /gone.ttf /late.ttf /later"
    );
}

/// A server that takes a font's request and says nothing held the page back
/// until the request timed out, 30 s, not [`FONT_WAIT`].
#[test]
fn a_font_that_never_answers_holds_a_page_only_so_long() {
    let _turn = turn();
    let rules = "@font-face{font-family:A;src:url(a.ttf?slow)}";
    let (site, asked, release) = serve(vec![
        ("/", page_in("A", &format!("<style>{rules}</style>"))),
        ("/later", page_in("A", "")),
        ("/a.ttf?slow", file(2)),
    ]);
    // (Should it wait for the font: that comes, late.)
    let late = release.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(8));
        let _ = late.send(());
        std::thread::sleep(std::time::Duration::from_secs(8));
        let _ = late.send(());
    });
    for progressive in [true, false] {
        let started = std::time::Instant::now();
        let mut browser = visit(&format!("{site}/"), progressive, true);
        assert!(!widths(&mut browser).ends_with(",80"));
        let took = started.elapsed().as_secs_f32();
        assert!((3.0..6.0).contains(&took), "{took}");
        // The one that was asked for is the one that comes.
        until_wide(&mut browser);
        assert_eq!(hold_sorted(&asked), "/ /a.ttf?slow");
    }
    // Nobody waits for the files of one that is drawn without fonts.
    let mut browser = visit(&format!("{site}/"), false, false);
    browser.display_list(800, 600, &WindowInput::default());
    assert!(!browser.is_loading());
}

#[test]
fn a_rule_tries_only_so_many_sources() {
    let _turn = turn();
    let many: String = (0..100_000).map(|k| format!("url(data:,{k}),")).collect();
    let rule = |family| format!("@font-face{{font-family:{family};src:{many}url(never.ttf)}}");
    let head = format!(
        "<style>{}@font-face{{font-family:A;src:url(a.ttf)}}</style>",
        rule("B")
    );
    let (site, asked, _) = serve(vec![("/", page_in("A", &head)), ("/a.ttf", file(2))]);
    let mut browser = visit(&format!("{site}/"), false, true);
    assert_eq!(widths(&mut browser), "80,80");
    let started = std::time::Instant::now();
    let add = format!(
        "var s = document.createElement('style'); document.head.appendChild(s);\
         s.textContent = '{}'",
        rule("C")
    );
    read(&mut browser, &add);
    assert_eq!(widths(&mut browser), "80,80");
    assert!(started.elapsed().as_secs() < 5);
    assert_eq!(hold_sorted(&asked), "/ /a.ttf");
}

#[test]
fn a_local_font_of_the_machine_needs_no_file() {
    let _turn = turn();
    install_fonts(&[]);
    let mono = hold(shared_font_system().unwrap())
        .db()
        .faces()
        .find_map(|face| {
            let name = &face.post_script_name;
            let family = &face.families[0].0;
            // macOS hides some, whose names start with a dot.
            let shown = !family.starts_with('.') && face.weight.0 == 400;
            (shown && name.contains("Mono")).then(|| (name.clone(), family.clone()))
        });
    let Some((name, family)) = mono else {
        return;
    };
    let head =
        format!("<style id=st>@font-face{{font-family:A;src:local('{name}'),url(a.ttf)}}</style>");
    let gone = "document.getElementById('st').remove()";
    let at_once = format!("{head}<script>{gone}</script>");
    let (site, asked, _) = serve(vec![
        ("/", page_in("A", &head)),
        ("/gone", page_in("A", &at_once)),
        ("/a.ttf", file(2)),
    ]);
    let mut browser = visit(&format!("{site}/"), false, true);
    frame(&mut browser);
    assert_eq!(hold_sorted(&asked), "/");
    let width = |browser: &mut BrowserState, family: &str| {
        let script = format!(
            "var s = document.getElementById('s'); s.textContent = 'iiii';\
             s.style.fontFamily = '{family}'"
        );
        read(browser, &script);
        widths(browser)
    };
    let without = width(&mut browser, "no such font");
    assert_ne!(width(&mut browser, "A"), without);
    assert_eq!(width(&mut browser, "A"), width(&mut browser, &family));
    // It goes with its rule, also before the first frame.
    read(&mut browser, gone);
    assert_eq!(width(&mut browser, "A"), without);
    let mut browser = visit(&format!("{site}/gone"), false, true);
    frame(&mut browser);
    assert_eq!(width(&mut browser, "A"), without);
    hold_sorted(&asked);
    // Without the machine's fonts it is as if none of them were there.
    visit(&format!("{site}/"), false, false);
    assert_eq!(hold_sorted(&asked), "/ /a.ttf");
}

#[test]
fn a_frame_asks_for_no_fonts() {
    let _turn = turn();
    let head = "<style>@font-face{font-family:A;src:url(a.ttf)}</style>";
    let (site, asked, _) = serve(vec![
        ("/", b"<body><iframe src=/in></iframe></body>".to_vec()),
        ("/in", page_in("A", head)),
        ("/a.ttf", file(2)),
    ]);
    let mut browser = visit(&format!("{site}/"), false, true);
    // Its document lands with its fonts, had it asked for them.
    let started = std::time::Instant::now();
    loop {
        let commands = browser.display_list(800, 600, &WindowInput::default());
        let mut landed = false;
        mb_page::render::walk_commands(&commands, &mut |command| {
            landed |= matches!(command, DisplayCommand::Text(t) if t.text == "\u{fbee5}");
        });
        if landed {
            break;
        }
        assert!(started.elapsed().as_secs() < 10);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(hold_sorted(&asked), "/ /in");
}

#[test]
fn a_font_stays_where_its_document_was() {
    let _turn = turn();
    let style = "<style>@font-face{font-family:A;src:url(a.ttf)}</style>";
    let moved = PAGE.replace(
        "var x",
        "history.replaceState(null, '', '/app/items/5'); var x",
    );
    let moved = moved
        .replace("font-size:40px", "font:40px A")
        .replace("<body", &format!("<html><head>{style}</head><body"));
    let (site, asked, _) = serve(vec![
        ("/post/a", page_in("A", style)),
        ("/post/moved", moved.into_bytes()),
        ("/post/a.ttf", file(2)),
    ]);
    let mut browser = visit(&format!("{site}/post/a"), false, true);
    assert_eq!(widths(&mut browser), "80,80");
    read(&mut browser, "history.pushState(null, '', '/app/items/5')");
    frame(&mut browser);
    let add = "var s = document.createElement('style'); document.body.appendChild(s);\
         s.textContent = 'q{}'";
    read(&mut browser, add);
    assert_eq!(widths(&mut browser), "80,80");
    assert_eq!(hold_sorted(&asked), "/post/a /post/a.ttf");

    let mut browser = visit(&format!("{site}/post/moved"), false, true);
    assert!(widths(&mut browser).ends_with(",80"));
    assert_eq!(hold_sorted(&asked), "/post/a.ttf /post/moved");
}

#[test]
fn a_font_goes_with_its_rule() {
    let _turn = turn();
    let style = "<style id=st>@font-face{font-family:A;src:url(a.ttf)}</style>";
    let gone = String::from_utf8(page_in("A", style)).unwrap().replace(
        "</script>",
        "document.getElementById('st').remove()</script>",
    );
    let (site, _, _) = serve(vec![
        ("/", page_in("A", "")),
        ("/gone", gone.into_bytes()),
        ("/a.ttf", file(2)),
    ]);
    let mut browser = visit(&format!("{site}/"), false, true);
    let without = widths(&mut browser);
    let mut browser = visit(&format!("{site}/gone"), false, true);
    frame(&mut browser);
    let now = "'' + document.getElementById('s').offsetWidth";
    assert!(without.ends_with(&format!(",{}", read(&mut browser, now))));
}

#[test]
fn a_style_sheet_a_script_adds_lays_out_only_what_it_changes() {
    let _turn = turn();
    let mut rows = String::from("<html><body>");
    for k in 0..200 {
        rows += &format!("<p class=r{k}>row</p>");
    }
    let (site, _, _) = serve(vec![("/", rows.into_bytes())]);
    let mut browser = visit(&format!("{site}/"), true, true);
    frame(&mut browser);
    let mut after = |script: &str| {
        read(&mut browser, script);
        frame(&mut browser);
        browser.last_view_report().path
    };
    let partial = Some(mb_page::state::ViewPath::Partial);
    let add = "var s = document.createElement('style'); document.head.appendChild(s);\
         s.textContent = '.r3{color:red}'";
    assert_eq!(after(add), partial);
    let media = "s.sheet.insertRule('@media (min-width:1px){.r4{color:red}}', 0)";
    assert_eq!(after(media), partial);
}

#[test]
fn bold_text_in_a_local_font_is_in_the_bold_one_of_the_machine() {
    let _turn = turn();
    install_fonts(&[]);
    // A family with a regular and a bold font that differ in width.
    let families: Vec<String> = {
        let fonts = hold(shared_font_system().unwrap());
        let faces = || fonts.db().faces();
        let has = |family: &str, weight| {
            faces().any(|face| face.families[0].0 == family && face.weight.0 == weight)
        };
        let names = faces().map(|face| face.families[0].0.clone());
        let names = names.filter(|name| !name.starts_with('.') && has(name, 400) && has(name, 700));
        names.filter(|name| name.contains("Sans")).collect()
    };
    let width = |family: &str, weight: u16, rule: &str| {
        let page = PAGE
            .replace("font-size:40px", &format!("font:{weight} 40px {family}"))
            .replace('\u{fbee5}', "Handgloves")
            .replace("<body", &format!("<html><head>{rule}</head><body"));
        let (site, _, _) = serve(vec![("/", page.into_bytes())]);
        let mut browser = visit(&format!("{site}/"), false, true);
        widths(&mut browser)
    };
    // One that is heavier than a bold stays as it is. These have the letters.
    let latin = ["Inter", "Avenir", "Helvetica Neue"];
    let black = hold(shared_font_system().unwrap())
        .db()
        .faces()
        .find(|face| face.weight.0 > 700 && latin.contains(&face.families[0].0.as_str()))
        .map(|face| face.post_script_name.clone());
    if let Some(name) = black {
        let rule = format!("<style>@font-face{{font-family:A;src:local('{name}')}}</style>");
        assert_eq!(width("A", 700, &rule), width("A", 400, &rule), "{name}");
    }
    let Some(family) = families.iter().find(|family| {
        let family = format!("&quot;{family}&quot;");
        width(&family, 400, "") != width(&family, 700, "")
    }) else {
        return;
    };
    let rule = format!("<style>@font-face{{font-family:A;src:local('{family}')}}</style>");
    let named = format!("&quot;{family}&quot;");
    for weight in [400, 700, 900] {
        assert_eq!(
            width("A", weight, &rule),
            width(&named, weight, ""),
            "{weight}"
        );
    }
}

#[test]
fn a_character_is_in_the_first_font_that_has_it() {
    const ICON: &str = "@font-face{font-family:I;src:url(icon.ttf)}";
    let _turn = turn();
    let css = "@font-face{font-family:A;src:url(a.ttf)} @font-face{font-family:B;src:url(b.ttf)}";
    let (site, ..) = serve(vec![
        ("/", text_page(css, "A, B, monospace", "abab")),
        ("/turned", text_page(css, "B, A", "abab")),
        ("/more", text_page(css, "A, B, monospace", "axb")),
        ("/after", text_page(ICON, "monospace, I", "\u{fbee5}b")),
        ("/x", text_page(css, "monospace", "x")),
        ("/a.ttf", file_of('a', 2)),
        ("/b.ttf", file_of('b', 3)),
        ("/icon.ttf", file(5)),
    ]);
    let width = |path: &str| ems(&mut visit(&format!("{site}{path}"), false, true));
    assert_eq!(width("/"), 10.0);
    assert_eq!(width("/turned"), 10.0);
    // One that neither has is in the font it is in alone.
    let x = width("/x");
    assert!(x > 0.0 && x < 1.0, "{x}");
    assert!((width("/more") - (5.0 + x)).abs() < 0.05);
    // A generic name has not everything either.
    let after = width("/after");
    assert!((after - (5.0 + x)).abs() < 0.05, "{after}");
}

#[test]
fn text_in_two_fonts_has_the_lines_of_text_in_one() {
    let _turn = turn();
    let css = "\
        @font-face{font-family:A;src:url(a.ttf)}\
        @font-face{font-family:B;src:url(b.ttf)}\
        #s{white-space:pre-wrap;width:400px}";
    let files = [("/a.ttf", file_of('a', 1)), ("/b.ttf", file_of('b', 1))];
    let mut files = files.to_vec();
    let texts = [
        "ab\n\nab",
        "ab\n\n\n",
        "ab&#13;&#10;ab",
        "ab&#x2029;ab",
        "aab aaab&#x2029;aaaaab aaaaab aab",
        "\n\nab",
    ];
    let paths: Vec<_> = (0..texts.len() * 2).map(|k| format!("/{k}")).collect();
    for (k, path) in paths.iter().enumerate() {
        let text = texts[k / 2];
        let text = if k % 2 == 0 {
            text.into()
        } else {
            text.replace('b', "a")
        };
        let page = format!("{text}<b id=c>a</b>");
        files.push((path, text_page(css, "A, B", &page)));
    }
    let (site, ..) = serve(files);
    let boxes = |k: usize| {
        let mut browser = visit(&format!("{site}/{k}"), false, true);
        frame(&mut browser);
        read(
            &mut browser,
            "var c = document.getElementById('c').getBoundingClientRect();\
             [c.x, c.y, document.getElementById('s').offsetHeight].join()",
        )
    };
    for (k, text) in texts.iter().enumerate() {
        assert_eq!(boxes(2 * k), boxes(2 * k + 1), "{text:?}");
    }
}

#[test]
fn a_long_text_in_many_fonts_stays_in_its_box() {
    let _turn = turn();
    let css = "\
        @font-face{font-family:A;src:url(a.ttf)}\
        @font-face{font-family:B;src:url(b.ttf)}\
        #s{width:600px}";
    let (site, ..) = serve(vec![
        ("/", text_page(css, "A, B", &"ab b ".repeat(3000))),
        ("/a.ttf", file_of('a', 1)),
        ("/b.ttf", file_of('b', 2)),
    ]);
    let mut browser = visit(&format!("{site}/"), false, true);
    let texts = browser.display_list(800, 600, &WindowInput::default());
    let widths = texts.iter().filter_map(|command| match command {
        DisplayCommand::Text(text) => {
            let family = text.font_family.as_deref();
            let line = text.text.trim_end();
            Some(
                mb_render::render::measure_text_wrap_with_family(
                    line,
                    text.font_size,
                    None,
                    family,
                    400,
                )
                .0,
            )
        }
        _ => None,
    });
    let widest = widths.fold(0.0, f32::max);
    assert!(widest > 500.0 && widest <= 600.5, "{widest}");
}

#[test]
fn a_word_in_two_fonts_still_runs_right_to_left() {
    let _turn = turn();
    let css = "\
        @font-face{font-family:A;src:url(a.ttf)}\
        @font-face{font-family:B;src:url(b.ttf);unicode-range:U+5E9}\
        @font-face{font-family:B;src:url(c.ttf);unicode-range:U+5D0}\
        #s{direction:rtl}";
    // `.` is one em wide, `ש` three and `א` five; each has a picture one em
    // wide at its left end.
    let texts = [
        ("&#x5e9;.", vec![0, 1]),
        ("&#x5e9;&#x5d0;", vec![0, 5]),
        ("&#x5d0;&#x5e9;", vec![0, 3]),
        (".&#x5e9;.", vec![0, 1, 4]),
        ("&#x5d0;.&#x5e9;.", vec![0, 1, 4, 5]),
        ("&#x5e9;.&#x200f;", vec![0, 1]),
    ];
    let mut files = vec![
        ("/a.ttf", file_of('.', 1)),
        ("/b.ttf", file_of('\u{5e9}', 3)),
        ("/c.ttf", file_of('\u{5d0}', 5)),
    ];
    let paths: Vec<_> = (0..texts.len()).map(|k| format!("/{k}")).collect();
    for (path, (text, _)) in paths.iter().zip(&texts) {
        files.push((path, text_page(css, "A, B", text)));
    }
    let (site, ..) = serve(files);
    for (path, (text, places)) in paths.iter().zip(texts) {
        let mut browser = visit(&format!("{site}{path}"), false, true);
        let list = browser.display_list(800, 600, &WindowInput::default());
        let picture = rasterize(&list, 800, 600);
        let pixel = |x: usize, y: usize| picture[(CHROME_HEIGHT as usize + y) * 800 + x];
        let inked = |x: usize| (4..44).any(|y| pixel(x, y) != pixel(700, y));
        let ink: Vec<usize> = (0..12).filter(|em| inked(em * 40 + 20)).collect();
        assert_eq!(ink, places, "{text}");
    }
    // A word that is too wide goes on in the next row where it is full.
    let css = &format!("{css} body{{width:320px;overflow-wrap:anywhere}}");
    let word = "&#x5e9;&#x5d0;".repeat(3);
    let (site, ..) = serve(vec![
        ("/a.ttf", file_of('.', 1)),
        ("/b.ttf", file_of('\u{5e9}', 3)),
        ("/c.ttf", file_of('\u{5d0}', 5)),
        ("/", text_page(css, "A, B", &word)),
    ]);
    let mut browser = visit(&site, false, true);
    let list = browser.display_list(800, 600, &WindowInput::default());
    let picture = rasterize(&list, 800, 600);
    let mut rows: Vec<Vec<usize>> = Vec::new();
    for y in 0..200 {
        let pixel = |x: usize| picture[(CHROME_HEIGHT as usize + y) * 800 + x];
        let ink: Vec<usize> = (0..12)
            .filter(|em| pixel(em * 40 + 20) != pixel(700))
            .collect();
        if rows.last() != Some(&ink) {
            rows.push(ink);
        }
    }
    rows.retain(|row| !row.is_empty());
    assert_eq!(rows, [[0, 5]; 3]);
}

#[test]
fn the_longest_word_is_found_in_a_wide_page_font() {
    let _turn = turn();
    // Its `a` is two ems wide, more than a letter of the machine's fonts.
    let css = "@font-face{font-family:A;src:url(a.ttf);unicode-range:U+61} body{width:1px}";
    let page = |text: &str| text_page(css, "A, monospace", text);
    let (site, ..) = serve(vec![
        ("/", page("x wwwwwwww aaaaa x")),
        ("/a.ttf", file_of('a', 2)),
    ]);
    let mut browser = visit(&site, false, true);
    assert_eq!(ems(&mut browser), 10.0);
}

#[test]
fn text_in_two_fonts_breaks_where_text_in_one_does() {
    let _turn = turn();
    // Where a line may end beside where the shaper ends one: after a hyphen,
    // before a wide bracket, at a syllable. With a zero-width space there
    // (`|`) the shaper ends one too.
    for (a, b, text) in [
        ('5', '6', "56-|55-|66-|6"),
        ('5', '（', "55|（55|（5"),
        ('ก', 'ข', "ก|ก|ข|ข|ก|ข|ก"),
    ] {
        let css = &format!(
            "@font-face{{font-family:A;src:url(a.ttf);unicode-range:U+{:x}}}\
             @font-face{{font-family:A;src:url(b.ttf);unicode-range:U+{:x}}}\
             #s{{width:130px}}",
            u32::from(a),
            u32::from(b),
        );
        let page = |break_: &str| {
            let text: String = text
                .replace('|', break_)
                .chars()
                .fold(String::new(), |text, ch| {
                    text + &format!("&#{};", u32::from(ch))
                });
            text_page(css, "A, monospace", &text)
        };
        let (site, ..) = serve(vec![
            ("/", page("")),
            ("/told", page("\u{200b}")),
            ("/a.ttf", file_of(a, 1)),
            ("/b.ttf", file_of(b, 2)),
        ]);
        let [own, told] = ["/", "/told"].map(|path| {
            let mut browser = visit(&format!("{site}{path}"), false, true);
            let list = browser.display_list(800, 600, &WindowInput::default());
            let height = "'' + document.getElementById('s').offsetHeight";
            let height: f32 = read(&mut browser, height).parse().unwrap();
            assert!(height > 100.0, "{text}: {height}");
            let picture = rasterize(&list, 800, 600);
            (height, picture[CHROME_HEIGHT as usize * 800..].to_vec())
        });
        assert!(own.0 == told.0, "{text}: {} {}", own.0, told.0);
        assert!(own.1 == told.1, "{text}");
    }
}

#[test]
fn letters_that_are_joined_break_where_they_are_painted() {
    let _turn = turn();
    let css = "\
        @font-face{font-family:A;src:url(a.ttf);unicode-range:U+628}\
        @font-face{font-family:A;src:url(b.ttf);unicode-range:U+633}\
        body{width:200px;overflow-wrap:anywhere}";
    // `ب` and `س`. The first row is in the font of its first letter, the rows
    // after it begin with the other one: three ems wide, with a picture of one
    // at its left end.
    let text = format!("&#x628;{}", "&#x633;".repeat(8));
    let (site, asked, _) = serve(vec![
        ("/", text_page(css, "A", &text)),
        ("/a.ttf", file_of('\u{628}', 1)),
        ("/b.ttf", file_of('\u{633}', 3)),
    ]);
    let mut browser = visit(&format!("{site}/"), false, true);
    let list = browser.display_list(800, 600, &WindowInput::default());
    assert_eq!(hold_sorted(&asked), "/ /a.ttf /b.ttf");
    let picture = rasterize(&list, 800, 600);
    let inked = |x: usize| {
        (0..500).any(|y| {
            let pixel = |x| picture[(CHROME_HEIGHT as usize + y) * 800 + x];
            pixel(x) != pixel(700)
        })
    };
    assert!((0..200).any(inked));
    assert!(!(201..700).any(inked));
    // From its second line on, the first paragraph of this one runs the other
    // way, unlike the one after it.
    let (site, ..) = serve(vec![
        ("/", text_page(css, "A", &format!("abc {text}\u{2029}abc"))),
        ("/a.ttf", file_of('\u{628}', 1)),
        ("/b.ttf", file_of('\u{633}', 3)),
    ]);
    frame(&mut visit(&format!("{site}/"), false, true));
}

#[test]
fn a_tab_is_as_wide_after_any_font() {
    let _turn = turn();
    let css = "@font-face{font-family:K;src:url(k.ttf)} #s{white-space:pre}";
    let (site, ..) = serve(vec![
        ("/mono", text_page(css, "monospace, K", "x\t<b id=c>x</b>")),
        (
            "/k",
            text_page(css, "monospace, K", "&#xd55c;\t<b id=c>x</b>"),
        ),
        ("/k.ttf", file_of('한', 1)),
    ]);
    let at = |path: &str| {
        let mut browser = visit(&format!("{site}{path}"), false, true);
        frame(&mut browser);
        read(
            &mut browser,
            "'' + document.getElementById('c').getBoundingClientRect().x",
        )
    };
    assert_eq!(at("/k"), at("/mono"));
}

#[test]
fn a_syllable_in_letters_is_in_the_font_that_has_it_whole() {
    let _turn = turn();
    let css = "@font-face{font-family:A;src:url(a.ttf);unicode-range:U+AC00-D7A3}";
    let page = |text: &str| text_page(css, "A, monospace", &text.replace("한", "&#xd55c;"));
    let (site, ..) = serve(vec![
        ("/whole", page("한한")),
        (
            "/letters",
            page("&#x1112;&#x1161;&#x11ab;&#x1112;&#x1161;&#x11ab;"),
        ),
        ("/a.ttf", file_of('한', 2)),
    ]);
    for path in ["/whole", "/letters"] {
        let mut browser = visit(&format!("{site}{path}"), false, true);
        assert_eq!(ems(&mut browser), 4.0, "{path}");
    }
}

const IN_PARTS: &str = "\
    @font-face{font-family:A;src:url(a.ttf);unicode-range:U+61}\
    @font-face{font-family:A;src:url(b.ttf);unicode-range:U+62, U+7000-7fff}\
    @font-face{font-family:A;src:url(c.ttf);unicode-range:U+63}";

fn parts(page: Vec<u8>) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("/", page),
        ("/a.ttf", file_of('a', 2)),
        ("/b.ttf", file_of('b', 3)),
        ("/c.ttf", file_of('c', 4)),
    ]
}

#[test]
fn only_the_parts_of_a_font_that_text_needs_are_asked_for() {
    let _turn = turn();
    let (site, asked, _) = serve(parts(text_page(IN_PARTS, "A", "ab")));
    let mut browser = visit(&format!("{site}/"), false, true);
    assert_eq!(hold_sorted(&asked), "/");
    assert_eq!(ems(&mut browser), 5.0);
    assert_eq!(hold_sorted(&asked), "/a.ttf /b.ttf");
    let add = "document.getElementById('s').textContent = 'abc'";
    read(&mut browser, add);
    assert_eq!(ems(&mut browser), 9.0);
    assert_eq!(hold_sorted(&asked), "/c.ttf");
    frame(&mut browser);
    assert_eq!(hold_sorted(&asked), "");

    // Again, when its text has been measured without the parts before.
    let mut again = visit(&format!("{site}/"), false, true);
    assert_eq!(ems(&mut again), 5.0);
    assert_eq!(hold_sorted(&asked), "/ /a.ttf /b.ttf");
}

#[test]
fn a_font_is_only_for_the_characters_its_rule_names() {
    let _turn = turn();
    let two = "\
        @font-face{font-family:A;src:url(bold.ttf);unicode-range:U+61}\
        @font-face{font-family:B;src:url(first.ttf);unicode-range:U+61}\
        @font-face{font-family:B;src:url(b.ttf);unicode-range:U+62}";
    // Each file has more than its rule says, or less.
    let css = "\
        @font-face{font-family:A;src:url(first.ttf);unicode-range:U+61}\
        @font-face{font-family:A;src:url(empty.ttf);unicode-range:U+61}\
        @font-face{font-family:A;src:url(gone.ttf);unicode-range:U+61}\
        @font-face{font-family:A;src:url(b.ttf);unicode-range:U+63}\
        @font-face{font-family:A;src:url(bold.ttf);unicode-range:U+61;font-weight:700}";
    let (site, asked, _) = serve(vec![
        ("/", text_page(css, "A, monospace", "a")),
        ("/b", text_page(css, "A, monospace", "b")),
        ("/two", text_page(two, "A, B", "ab")),
        ("/first.ttf", file_of('a', 2)),
        ("/empty.ttf", file_of('z', 3)),
        ("/b.ttf", file_of('b', 4)),
        ("/bold.ttf", file_of('a', 5)),
    ]);
    // The last rule counts, then the ones before it.
    let mut browser = visit(&format!("{site}/"), false, true);
    assert_eq!(ems(&mut browser), 2.0);
    assert_eq!(hold_sorted(&asked), "/ /empty.ttf /first.ttf /gone.ttf");
    let mut browser = visit(&format!("{site}/b"), false, true);
    assert!(ems(&mut browser) < 1.0);
    assert_eq!(hold_sorted(&asked), "/b");
    // Not while the one before it may do.
    let mut browser = visit(&format!("{site}/two"), false, true);
    assert_eq!(ems(&mut browser), 9.0);
    assert_eq!(hold_sorted(&asked), "/b.ttf /bold.ttf /two");
}

#[test]
fn text_that_is_no_element_s_asks_for_its_parts_too() {
    let _turn = turn();
    let page = format!(
        "<html><head><style>{IN_PARTS} i::before {{ font: 40px A; content: 'a' }} input {{ font: 40px A }}\
         </style></head><body><i></i><input value=b><script>\
         var x = document.createElement('canvas').getContext('2d'); x.font = '40px A';\
         x.measureText('c')</script>"
    );
    let (site, asked, _) = serve(parts(page.into_bytes()));
    let mut browser = visit(&format!("{site}/"), false, true);
    // As in a window: what is on its way wakes it, but this isn't yet.
    browser.set_navigation_wake(std::sync::Arc::new(|| {}));
    let list = browser.display_list(800, 600, &WindowInput::default());
    assert_eq!(hold_sorted(&asked), "/ /a.ttf /c.ttf");
    // What a field holds is measured when it is painted. The window is told
    // to look again.
    rasterize(&list, 800, 600);
    assert_eq!(browser.next_frame_delay(0).unwrap().as_millis(), 0);
    frame(&mut browser);
    assert_eq!(hold_sorted(&asked), "/b.ttf");
    let width = "'' + x.measureText('c').width";
    assert_eq!(read(&mut browser, width), "160");
}

#[test]
fn a_window_goes_on_drawing_while_a_part_is_on_its_way() {
    let _turn = turn();
    let css = "@font-face{font-family:A;src:url(a.ttf?slow);unicode-range:U+61}";
    let (site, asked, release) = serve(vec![
        ("/", text_page(css, "A", "a")),
        ("/a.ttf?slow", file_of('a', 2)),
    ]);
    let mut browser = visit(&format!("{site}/"), true, true);
    let started = std::time::Instant::now();
    let mut asked_for = String::new();
    while !asked_for.contains("slow") {
        assert!(started.elapsed().as_secs() < 10);
        assert!(ems(&mut browser) < 2.0);
        asked_for += &hold_sorted(&asked);
    }
    assert!(browser.next_frame_delay(0).unwrap().as_millis() <= 16);
    release.send(()).unwrap();
    while ems(&mut browser) != 2.0 {
        assert!(started.elapsed().as_secs() < 10);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(hold_sorted(&asked), "");
}

#[test]
fn the_text_of_a_frame_asks_for_the_parts_of_the_page() {
    let _turn = turn();
    let page = format!(
        "<html><head><style>{IN_PARTS}</style></head><body><iframe src=/f></iframe></body></html>"
    );
    let mut files = parts(page.into_bytes());
    files.push(("/f", text_page("", "A", "b")));
    let (site, asked, _) = serve(files);
    let mut browser = visit(&format!("{site}/"), true, true);
    browser.set_navigation_wake(std::sync::Arc::new(|| {}));
    let started = std::time::Instant::now();
    let mut asked_for = String::new();
    while !asked_for.contains("b.ttf") {
        assert!(started.elapsed().as_secs() < 10, "{asked_for}");
        frame(&mut browser);
        if asked_for.contains("/f") && browser.next_frame_delay(0).is_none() {
            // Only what is on its way.
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        asked_for += &hold_sorted(&asked);
    }
    assert!(!asked_for.contains("a.ttf") && !asked_for.contains("c.ttf"));
}

#[test]
fn a_page_that_goes_behind_measures_with_its_own_fonts() {
    let _turn = turn();
    let mut tabs = Tabs::new(browser(true), |_: &Session| browser(true));
    let mut clock = 0;
    let mut go = |tabs: &mut Tabs, key: Option<TabKey>| {
        clock += 1000;
        let mut input = WindowInput {
            tab_key: key,
            ..WindowInput::default()
        };
        tabs.route(&mut input, 800);
        tabs.frame((800, 600), clock, &input, &mut |_| {});
        std::thread::sleep(std::time::Duration::from_millis(5));
        tabs.run_behind((800, 600));
    };
    tabs.front_mut().commit_navigation(page(vec![font(3)]));
    let _ = tabs.front_mut().js.execute("setInterval(() => 0, 1)");
    go(&mut tabs, Some(TabKey::New));
    tabs.front_mut().commit_navigation(page(vec![font(1)]));
    let _ = tabs.front_mut().js.execute(
        "document.onvisibilitychange = () => \
         { early += ',' + x.measureText('\u{fbee5}').width }",
    );
    go(&mut tabs, None);
    go(&mut tabs, Some(TabKey::Nth(1)));
    go(&mut tabs, Some(TabKey::Nth(2)));
    assert_eq!(read(tabs.front_mut(), "early"), "40,40,40");
}

#[test]
fn a_tab_sent_to_a_place_is_measured_with_its_own_fonts() {
    let _turn = turn();
    let link =
        |to: &str| format!("<a href={to} target=help style='display:block;height:100px'>link</a>");
    let from = format!("<body style='margin:0'>{}{}", link("/b"), link("/b#x"));
    let text = "\u{fbee5} ".repeat(300);
    let to = format!(
        "<html><head><style>@font-face {{ font-family: F; src: url(/f.ttf) }}</style></head>\
         <body><p style='font:40px F'>{text}</p><p id=x>x</p><div style='height:9000px'></div></body></html>"
    );
    let (site, _, _) = serve(vec![
        ("/", from.into_bytes()),
        ("/b", to.into_bytes()),
        ("/f.ttf", file(3)),
    ]);
    let open = |url: Option<String>, session: &Session| {
        let options = StartOptions {
            progressive: true,
            system_fonts: true,
            session: session.clone(),
            owner: TabOwner::Person,
            ..StartOptions::default()
        };
        start_state(url, options)
    };
    let first = open(Some(format!("{site}/")), &Session::default());
    let mut tabs = Tabs::new(first, move |session| open(None, session));
    let mut clock = 0;
    let mut go = |tabs: &mut Tabs, mut input: WindowInput| {
        clock += 1000;
        tabs.route(&mut input, 800);
        tabs.frame((800, 600), clock, &input, &mut |_| {});
        tabs.run_behind((800, 600));
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    for _ in 0..20 {
        go(&mut tabs, WindowInput::default());
    }
    let mut press = |tabs: &mut Tabs, y: f32| {
        for down in [true, false] {
            let input = WindowInput {
                mouse_position: Some((20.0, CHROME_HEIGHT + y)),
                left_mouse_pressed: down,
                left_mouse_held: down,
                ..WindowInput::default()
            };
            go(tabs, input);
        }
        for _ in 0..20 {
            go(tabs, WindowInput::default());
        }
    };
    press(&mut tabs, 50.0);
    let mut back = WindowInput {
        tab_key: Some(TabKey::Nth(1)),
        ..WindowInput::default()
    };
    tabs.route(&mut back, 800);
    press(&mut tabs, 150.0);
    let shown = "scrollY > 1000 && document.getElementById('x').getBoundingClientRect().top";
    assert_eq!(read(tabs.front_mut(), shown), "0");
}
