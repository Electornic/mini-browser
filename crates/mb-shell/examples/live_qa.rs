// Headless probes for the live-QA diagnosis of 2026-12-06
// (docs/live-qa-2026-12-06.md). Not a test and not a benchmark — each mode
// prints what the engine did so a person can compare it with a screenshot.
// Real-site pages only through the offline cache:
//
//   MB_NET_CACHE=$PWD/compat-cache/net MB_NET_CACHE_OFFLINE=1 \
//     cargo run --release -p mb-shell --example live_qa -- MODE ...
//
// Modes:
//   caret URL SELECTOR TEXT   click the field, compose TEXT through the input
//                             method (one preedit, not committed), then print
//                             where the composed text is painted against the
//                             caret / IME rect the engine computes.
//   text  FILE.html           a synthetic page (never a real site): every
//                             painted Text command with the clip it sits in —
//                             to see whether visually hidden text paints.
//   enter URL SELECTOR TEXT   click the field, commit TEXT, press Enter, run
//                             frames; print the field's value, the submit /
//                             keydown events the page saw and where the
//                             browser went (a cache miss for the target is
//                             expected offline).
//                             Times the press frame and the next.
//   boxes URL SELECTOR...     each selector's first match: its box, computed
//                             `display` / `width` / `float` / … and text.
//   js URL EXPR               settle 1.5 s (MB_QA_IDLE_MS), then print EXPR evaluated in the
//                             page (a read-only question about the layout).
//   overlap URL               pairs of visible painted Text commands whose
//                             boxes overlap (the 9.webp symptom), counted.
//   shot URL OUT.ppm          settle, then write the frame as a binary PPM
//                             (compat round 7 3-2 — for a person to look at;
//                             real-site frames stay outside the repo).
//
// MB_QA_SHELL_LOAD=1 loads the page the way mb-shell's start URL did
// before round 7 0a (no linked sheets) instead of the navigation's install
// (which the start URL uses since 0a).
//
// URL may be `file:PATH` for a synthetic page (caret / enter / boxes /
// overlap). Synthetic repros used by the doc live outside the repo; the
// doc quotes them.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use mb_page::input::{ImeEvent, WindowInput};
use mb_page::state::{BrowserState, install_fonts};
use mb_render::layout::Rect;
use mb_render::render::DisplayCommand;

/// The window, 1280x800 unless `MB_QA_WINDOW=WxH` (e.g. `800x600`, the
/// size `frame_replay` uses).
fn window() -> (usize, usize) {
    std::env::var("MB_QA_WINDOW")
        .ok()
        .and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or((1280, 800))
}

fn frame(browser: &mut BrowserState, input: WindowInput) -> Vec<DisplayCommand> {
    let (width, height) = window();
    browser.display_list(width, height, &input)
}

fn idle(browser: &mut BrowserState, span: Duration) {
    let until = Instant::now() + span;
    while Instant::now() < until {
        let _ = frame(browser, WindowInput::default());
        // MB_QA_SPIN=1: no pause between frames (what `frame_replay` does
        // when the page keeps asking for the next frame at once).
        if std::env::var_os("MB_QA_SPIN").is_none() {
            std::thread::sleep(Duration::from_millis(16));
        }
    }
}

fn js(browser: &mut BrowserState, source: &str) -> String {
    browser
        .js
        .execute(source)
        .unwrap_or_else(|e| format!("js error: {e}"))
}

/// The field's centre in window coordinates (page + chrome).
fn click(browser: &mut BrowserState, selector: &str) {
    let rect = js(
        browser,
        &format!(
            "(() => {{ const e = document.querySelector({selector:?}); if (!e) return 'none'; \
             const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2].join(','); }})()"
        ),
    );
    let rect = rect.trim_matches('"');
    if rect == "none" {
        panic!("no element for {selector}");
    }
    let mut parts = rect.split(',').map(|v| v.parse::<f32>().unwrap());
    let (x, y) = (
        parts.next().unwrap(),
        parts.next().unwrap() + mb_render::chrome::CHROME_HEIGHT,
    );
    println!("click {selector} at window ({x:.1}, {y:.1})");
    let at = Some((x, y));
    let _ = frame(
        browser,
        WindowInput {
            mouse_position: at,
            ..WindowInput::default()
        },
    );
    let _ = frame(
        browser,
        WindowInput {
            mouse_position: at,
            left_mouse_pressed: true,
            left_mouse_held: true,
            ..WindowInput::default()
        },
    );
    let _ = frame(
        browser,
        WindowInput {
            mouse_position: at,
            ..WindowInput::default()
        },
    );
}

/// Walk commands, tracking the innermost clip (page coordinates as emitted).
fn walk<'a>(
    commands: &'a [DisplayCommand],
    clip: Option<Rect>,
    transformed: bool,
    f: &mut impl FnMut(&'a DisplayCommand, Option<Rect>, bool),
) {
    for command in commands {
        f(command, clip, transformed);
        match command {
            DisplayCommand::ClipGroup(rect, inner) => walk(inner, Some(*rect), transformed, f),
            DisplayCommand::TransformGroup(_, inner) => walk(inner, clip, true, f),
            DisplayCommand::ScrollGroup(_, inner) | DisplayCommand::PinGroup(_, inner) => {
                walk(inner, clip, transformed, f)
            }
            _ => {}
        }
    }
}

fn fmt_rect(r: Rect) -> String {
    format!(
        "x={:.1} y={:.1} w={:.1} h={:.1}",
        r.x, r.y, r.width, r.height
    )
}

fn mode_caret(mut browser: BrowserState, selector: &str, text: &str) {
    idle(&mut browser, Duration::from_millis(1500));
    click(&mut browser, selector);
    let focus = js(
        &mut browser,
        &format!("String(document.activeElement === document.querySelector({selector:?}))"),
    );
    println!("focused by the click at the getBoundingClientRect centre: {focus}");
    if focus.trim_matches('"') != "true" {
        // gBCR ignores `transform` (see the doc): focus from script instead.
        let _ = js(
            &mut browser,
            &format!("document.querySelector({selector:?}).focus()"),
        );
        let _ = frame(&mut browser, WindowInput::default());
        println!(
            "focused by element.focus(): {}",
            js(
                &mut browser,
                &format!("String(document.activeElement === document.querySelector({selector:?}))")
            )
        );
    }
    let commands = frame(
        &mut browser,
        WindowInput {
            ime: vec![ImeEvent::Preedit(
                text.to_string(),
                Some((text.len(), text.len())),
            )],
            ..WindowInput::default()
        },
    );
    let bcr = js(
        &mut browser,
        &format!(
            "(() => {{ const r = document.querySelector({selector:?}).getBoundingClientRect(); \
             const s = getComputedStyle(document.querySelector({selector:?})); \
             return 'getBoundingClientRect x=' + r.x + ' y=' + r.y + ' w=' + r.width + ' h=' + r.height \
             + ' | font-size ' + s.fontSize + ' padding ' + s.paddingTop + ' ' + s.paddingRight + ' ' + s.paddingBottom + ' ' + s.paddingLeft \
             + ' line-height ' + s.lineHeight + ' text-indent ' + s.textIndent + ' text-align ' + s.textAlign; }})()"
        ),
    );
    println!("{}", bcr.trim_matches('"'));
    println!(
        "(window coordinates below: page y + chrome {}; scroll 0)",
        mb_render::chrome::CHROME_HEIGHT
    );
    walk(&commands, None, false, &mut |c, clip, transformed| {
        if let DisplayCommand::Text(t) = c
            && t.text.contains(text)
        {
            println!(
                "painted Text {:?}: x={:.1} y={:.1} font-size={:.1} transformed-group={transformed} clip={}",
                t.text,
                t.x,
                t.y,
                t.font_size,
                clip.map(fmt_rect).unwrap_or("-".into())
            );
        }
    });
    // The caret and composition underline are the last page commands
    // before the chrome: 1px-wide or 1px-tall black rects.
    for c in &commands {
        if let DisplayCommand::SolidRect(color, r) = c
            && color.r == 0
            && color.g == 0
            && color.b == 0
            && (r.width == 1.0 || r.height == 1.0)
            && r.y > mb_render::chrome::CHROME_HEIGHT
        {
            let kind = if r.height == 1.0 {
                "underline"
            } else {
                "caret"
            };
            println!("top-level {kind} SolidRect: {}", fmt_rect(*r));
        }
    }
    let request = browser.ime_request();
    println!(
        "ime_request: allowed={} cursor={}",
        request.allowed,
        request.cursor.map(fmt_rect).unwrap_or("-".into())
    );
    if let (Some(view), Some(id)) = (browser.current_view(), browser.focused_element()) {
        if let Some(caret) =
            mb_render::view::field_caret_rect(&view.layout_root, &view.transforms, id)
        {
            // Round 7 1d: through the box transform table.
            println!("field_caret_rect (page, painted): {}", fmt_rect(caret));
        }
        print_box_chain(&view.layout_root, id);
    }
}

fn styled(b: &mb_render::layout::LayoutBox) -> Option<&mb_page::style::StyledNode> {
    use mb_render::layout::BoxType;
    match &b.box_type {
        BoxType::BlockNode(n)
        | BoxType::FlexNode(n)
        | BoxType::GridNode(n)
        | BoxType::TableNode(n) => Some(n),
        _ => None,
    }
}

/// The focused field's layout box and every ancestor's, with any
/// `transform` / `position` on the way (what the caret math ignores).
fn print_box_chain(root: &mb_render::layout::LayoutBox, id: mb_page::dom::NodeId) {
    fn find<'a>(
        b: &'a mb_render::layout::LayoutBox,
        id: mb_page::dom::NodeId,
        chain: &mut Vec<&'a mb_render::layout::LayoutBox>,
    ) -> bool {
        chain.push(b);
        if styled(b).is_some_and(|n| n.node_id == id) {
            return true;
        }
        for c in &b.children {
            if find(c, id, chain) {
                return true;
            }
        }
        chain.pop();
        false
    }
    let mut chain = Vec::new();
    if !find(root, id, &mut chain) {
        return;
    }
    for b in chain.iter().rev().take(6) {
        let Some(n) = styled(b) else { continue };
        let mb_page::dom::NodeType::Element(e) = &n.node_type else {
            continue;
        };
        let class = e.attributes.get("class").cloned().unwrap_or_default();
        let id_attr = e.attributes.get("id").cloned().unwrap_or_default();
        let transform = n.value("transform").map(|v| format!("{v:?}"));
        let position = n.value("position").map(|v| format!("{v:?}"));
        println!(
            "  box <{}#{} .{}> content {} transform={} position={}",
            e.tag_name,
            id_attr,
            class,
            fmt_rect(b.dimensions.content),
            transform.unwrap_or("-".into()),
            position.unwrap_or("-".into())
        );
    }
}

fn synthetic(path: &str) -> BrowserState {
    let html = std::fs::read_to_string(path).expect("read html");
    // First: the page's scripts run in `new`, and may draw text on a canvas.
    install_fonts(&[]);
    BrowserState::new(
        "about:blank".into(),
        html,
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        None,
        "",
    )
}

fn mode_text(path: &str) {
    let mut browser = synthetic(path);
    let _ = frame(&mut browser, WindowInput::default());
    let commands = frame(&mut browser, WindowInput::default());
    walk(&commands, None, false, &mut |c, clip, _| {
        if let DisplayCommand::Text(t) = c
            && t.y >= mb_render::chrome::CHROME_HEIGHT - 1.0
        {
            println!(
                "Text {:<28} x={:>7.1} y={:>6.1} size={:>4.1} clip={}",
                format!("{:?}", t.text),
                t.x,
                t.y - mb_render::chrome::CHROME_HEIGHT,
                t.font_size,
                clip.map(|r| fmt_rect(Rect {
                    y: r.y - mb_render::chrome::CHROME_HEIGHT,
                    ..r
                }))
                .unwrap_or("-".into())
            );
        }
    });
}

fn mode_enter(mut browser: BrowserState, selector: &str, text: &str) {
    idle(&mut browser, Duration::from_millis(1500));
    // Listen before anything happens: what the page sees, and whether the
    // page's own handlers cancel Enter.
    println!(
        "{}",
        js(
            &mut browser,
            &("(() => { window.__qa = []; \
               document.addEventListener('keydown', e => __qa.push('keydown ' + e.key + ' target=' + e.target.tagName + ' prevented(capture)=' + e.defaultPrevented), true); \
               window.addEventListener('keydown', e => __qa.push('keydown(bubble end) ' + e.key + ' prevented=' + e.defaultPrevented)); \
               document.addEventListener('submit', e => __qa.push('submit target=' + e.target.tagName + ' action=' + e.target.getAttribute('action')), true); \
               const f = document.querySelector('form'); \
               const P = f && Object.getPrototypeOf(f); \
               const wrap = (o, k) => { if (!o || typeof o[k] !== 'function') return; const g = o[k]; o[k] = function () { __qa.push('called ' + k); return g.apply(this, arguments); }; }; \
               wrap(P, 'submit'); wrap(P, 'requestSubmit'); wrap(location, 'assign'); wrap(location, 'replace'); wrap(window, 'open'); \
               window.addEventListener('error', e => __qa.push('error ' + e.message)); \
               return 'document.forms=' + typeof document.forms + ' styleSheets=' + typeof document.styleSheets + ' requestSubmit=' + typeof (f && f.requestSubmit) + ' submit=' + typeof (f && f.submit) \
                 + ' field.form=' + (document.querySelector(" .to_string()
                + &format!("{selector:?}")
                + ").form ? 'yes' : 'no'); })()")
        )
        .trim_matches('"')
    );
    click(&mut browser, selector);
    let _ = frame(
        &mut browser,
        WindowInput {
            typed: text.to_string(),
            ..WindowInput::default()
        },
    );
    let url_before = browser.current_url.as_ref().map(|u| u.to_string());
    eprintln!("=== Enter ===");
    // The press's own frame (submit → navigation → the target's fetch,
    // a cache miss offline) and the next, timed: with MB_PROFILE=1 the
    // spans between the markers split it into phases.
    for n in 0..2 {
        let started = Instant::now();
        let _ = frame(
            &mut browser,
            WindowInput {
                enter_pressed: n == 0,
                ..WindowInput::default()
            },
        );
        println!(
            "frame {} after Enter: {:.1} ms",
            n,
            started.elapsed().as_secs_f64() * 1000.0
        );
        eprintln!("=== frame {n} done ===");
    }
    idle(&mut browser, Duration::from_millis(1500));
    println!(
        "{}",
        js(
            &mut browser,
            &format!(
                "'value=' + JSON.stringify(document.querySelector({selector:?}) && document.querySelector({selector:?}).value) \
                 + ' events=' + JSON.stringify(window.__qa || 'page replaced')"
            )
        )
        .trim_matches('"')
    );
    println!(
        "url before Enter: {}\nurl after:        {}\naddress bar: {}\nstatus: {}",
        url_before.unwrap_or_default(),
        browser
            .current_url
            .as_ref()
            .map(|u| u.to_string())
            .unwrap_or_default(),
        browser.address_input,
        browser.status_text
    );
}

fn mode_boxes(mut browser: BrowserState, selectors: &[String]) {
    idle(&mut browser, Duration::from_millis(1500));
    for selector in selectors {
        let out = js(
            &mut browser,
            &format!(
                "(() => {{ const e = document.querySelector({selector:?}); if (!e) return 'none'; \
                 const r = e.getBoundingClientRect(); const s = getComputedStyle(e); \
                 return 'x=' + r.x.toFixed(1) + ' y=' + r.y.toFixed(1) + ' w=' + r.width.toFixed(1) + ' h=' + r.height.toFixed(1) \
                 + ' | display ' + s.display + ' position ' + s.position + ' width ' + s.width + ' height ' + s.height \
                 + ' padding ' + s.padding + ' border-radius ' + s.borderRadius + ' white-space ' + s.whiteSpace \
                 + ' font-size ' + s.fontSize + ' line-height ' + s.lineHeight + ' flex ' + s.flex + ' float ' + s.float + ' parent-display ' + getComputedStyle(e.parentElement).display + ' parent-width ' + getComputedStyle(e.parentElement).width \
                 + ' | text ' + JSON.stringify((e.value !== undefined && e.tagName === 'INPUT') ? e.value : e.textContent.slice(0, 40)); }})()"
            ),
        );
        println!("{selector}: {}", out.trim_matches('"'));
    }
}

/// Pairs of painted Text commands whose boxes overlap (same row, both
/// visible: not inside a clip smaller than 2x2) — the symptom of 9.webp.
fn mode_overlap(mut browser: BrowserState) {
    idle(&mut browser, Duration::from_millis(1500));
    let commands = frame(&mut browser, WindowInput::default());
    let mut boxes: Vec<(String, Rect)> = Vec::new();
    walk(&commands, None, false, &mut |c, clip, _| {
        if let DisplayCommand::Text(t) = c {
            let text = t.text.trim();
            if text.is_empty() || t.font_size < 4.0 || t.color.a == 0 {
                return;
            }
            if clip.is_some_and(|r| r.width < 2.0 || r.height < 2.0) {
                return;
            }
            let (measured, _) = mb_render::render::measure_text_wrap_with_family(
                text,
                t.font_size,
                None,
                t.font_family.as_deref(),
                t.font_weight,
            );
            let width = t.wrap_width.map_or(measured, |w| w.min(measured));
            let mut r = Rect {
                x: t.x,
                y: t.y,
                width,
                height: t.font_size,
            };
            if let Some(c) = clip {
                let x0 = r.x.max(c.x);
                let y0 = r.y.max(c.y);
                let x1 = (r.x + r.width).min(c.x + c.width);
                let y1 = (r.y + r.height).min(c.y + c.height);
                if x1 <= x0 || y1 <= y0 {
                    return;
                }
                r = Rect {
                    x: x0,
                    y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                };
            }
            boxes.push((text.chars().take(24).collect(), r));
        }
    });
    let mut pairs = 0;
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            let (a, b) = (&boxes[i].1, &boxes[j].1);
            let w = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
            let h = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            let smaller = (a.width * a.height).min(b.width * b.height).max(1.0);
            if w * h / smaller >= 0.3 {
                pairs += 1;
                if pairs <= 12 {
                    println!(
                        "  overlap {:?} @({:.0},{:.0}) x {:?} @({:.0},{:.0})",
                        boxes[i].0, a.x, a.y, boxes[j].0, b.x, b.y
                    );
                }
            }
        }
    }
    println!("texts {} overlapping pairs {pairs}", boxes.len());
}

fn mode_shot(mut browser: BrowserState, out: &str) {
    idle(&mut browser, Duration::from_millis(1500));
    let commands = frame(&mut browser, WindowInput::default());
    let (width, height) = window();
    let pixels = mb_render::render::rasterize(&commands, width, height);
    let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();
    for pixel in pixels {
        bytes.extend_from_slice(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]);
    }
    std::fs::write(out, bytes).expect("write");
    println!("wrote {out}");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().expect("usage: live_qa MODE ...").clone();
    if mode == "text" {
        mode_text(&args[1]);
        return;
    }
    let url = args[1].clone();
    let rest: Vec<String> = args[2..].to_vec();
    let browser = load_with_url(&url);
    match mode.as_str() {
        "caret" => mode_caret(browser, &rest[0], &rest[1]),
        "enter" => mode_enter(browser, &rest[0], &rest[1]),
        "boxes" => mode_boxes(browser, &rest),
        "overlap" => mode_overlap(browser),
        "shot" => mode_shot(browser, &rest[0]),
        "js" => {
            let mut browser = browser;
            let settle = std::env::var("MB_QA_IDLE_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1500);
            idle(&mut browser, Duration::from_millis(settle));
            println!("{}", js(&mut browser, &rest[0]));
        }
        other => panic!("unknown mode {other}"),
    }
}

fn load_with_url(url: &str) -> BrowserState {
    if let Some(path) = url.strip_prefix("file:") {
        return synthetic(path);
    }
    use mb_page::navigation::load_remote_document;
    let loaded = load_remote_document(url).expect("load");
    install_fonts(&loaded.font_data);
    if std::env::var_os("MB_QA_SHELL_LOAD").is_some() {
        // What `load_initial_state` (mb-shell's start URL) built before
        // round 7 0a: `BrowserState::new` with the navigation's
        // `stylesheet` and scripts — and no `link_sheets`.
        return BrowserState::new(
            url.to_string(),
            loaded.document_html,
            loaded.stylesheet,
            loaded.images,
            loaded.font_data,
            loaded.external_scripts,
            Some(loaded.final_url),
            "loaded",
        );
    }
    let mut browser = BrowserState::new(
        loaded.final_url.to_string(),
        String::new(),
        String::new(),
        loaded.images,
        loaded.font_data,
        HashMap::new(),
        Some(loaded.final_url),
        "loaded",
    );
    browser.install_document_with_links(
        loaded.document_html,
        loaded.stylesheet,
        loaded.link_sheets,
        loaded.external_scripts,
    );
    browser
}
