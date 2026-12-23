//! Whose fonts a page is measured with. The font system is one for the
//! process, so these take turns and share it with no other test.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use mb_page::chrome::CHROME_HEIGHT;
use mb_page::input::WindowInput;
use mb_page::palette::Tone;
use mb_page::render::{DisplayCommand, rasterize};
use mb_page::state::{
    BrowserState, HistoryEntry, PageFont, install_fonts, shared_font_system, shared_swash_cache,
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
        external_scripts: HashMap::new(),
        current_url: None,
        status_text: String::new(),
        status_color: Tone::Ink,
        content_language: None,
        link_sheets: HashMap::new(),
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
fn a_link_that_goes_nowhere_shows_its_error_page_in_the_same_frame() {
    // The error page's fonts are in by the end of that frame: the page the
    // link was on can't be painted with them.
    let _turn = turn();
    let mut browser = browser(true);
    let mut entry = page(vec![font(1)]);
    entry.document_html = "<body style='margin:0'><a href='nowhere://' \
        style='font-size:40px'>\u{fbee5}</a></body>"
        .into();
    entry.current_url = mb_page::net::Url::parse("http://127.0.0.1:9/").ok();
    browser.commit_navigation(entry);
    let mut shown = |pressed| {
        let input = WindowInput {
            mouse_position: Some((20.0, CHROME_HEIGHT + 20.0)),
            left_mouse_pressed: pressed,
            left_mouse_held: pressed,
            ..WindowInput::default()
        };
        let commands = browser.display_list(800, 600, &input);
        let glyph =
            |c: &DisplayCommand| matches!(c, DisplayCommand::Text(t) if t.text == "\u{fbee5}");
        (commands.iter().any(glyph), browser.current_url.is_some())
    };
    assert_eq!(shown(true), (true, true));
    assert_eq!(shown(false), (false, false));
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
    // And not at any size.
    read(
        &mut one,
        "document.getElementById('s').style.fontSize = '1200px'",
    );
    paint(&mut one);
    assert!(glyphs() > 0);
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
