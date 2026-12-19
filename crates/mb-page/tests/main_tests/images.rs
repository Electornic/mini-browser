// `<img>` load events and state (`js/images.rs`).

use super::*;

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

/// A 30×20 SVG — decodes to a known natural size.
const PICTURE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20"><rect width="30" height="20" fill="red"/></svg>"#;

/// An 8×8 lossy WebP (made for these tests with libwebp), base64.
const WEBP_BASE64: &str = "UklGRmIAAABXRUJQVlA4IFYAAACwAwCdASoIAAgAAAAAJagCdLoB+AH6gfwClAfgBXf+4AAjA7lZgAD+//7BG//0KEYX/5WDkxern3Ic1zv5OQxf/8Ybf/2rJki7yJXPX40+ep7f+0IAAA==";

/// Serves `/a.svg` (and `/b.svg`, and `/a.webp`) as an image, everything
/// else 404, until the test ends. Returns the base URL and the count of
/// image requests.
fn image_server() -> (net::Url, Arc<AtomicUsize>) {
    image_server_with("")
}

/// [`image_server`] that also serves `page` at `/page.html`.
fn image_server_with(page: &str) -> (net::Url, Arc<AtomicUsize>) {
    let page = page.to_string();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0; 2048];
            let n = stream.read(&mut request).unwrap_or(0);
            let text = String::from_utf8_lossy(&request[..n]).to_string();
            let path = text.split_whitespace().nth(1).unwrap_or("").to_string();
            let response = if path == "/a.svg" || path == "/b.svg" {
                counter.fetch_add(1, Ordering::SeqCst);
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/svg+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PICTURE}",
                    PICTURE.len()
                )
                .into_bytes()
            } else if path == "/a.webp" {
                counter.fetch_add(1, Ordering::SeqCst);
                let body = mb_dom::resource::data_url_bytes(&format!(
                    "data:image/webp;base64,{WEBP_BASE64}"
                ))
                .unwrap();
                let mut response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/webp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .into_bytes();
                response.extend(body);
                response
            } else if path == "/page.html" {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                    page.len()
                )
                .into_bytes()
            } else {
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            };
            let _ = stream.write_all(&response);
        }
    });
    let url = net::Url::parse(&format!("http://127.0.0.1:{port}/page.html")).unwrap();
    (url, hits)
}

/// `body` as a whole document at `url` (a bare fragment parses to several
/// roots, of which the view lays out only the first).
fn browser_at(url: &net::Url, body: &str) -> BrowserState {
    BrowserState::new(
        url.to_string(),
        format!("<!DOCTYPE html><html><body>{body}</body></html>"),
        String::new(),
        HashMap::new(),
        Vec::new(),
        HashMap::new(),
        Some(url.clone()),
        "loaded",
    )
}

fn run(browser: &mut BrowserState, js: &str) -> String {
    browser.js.execute(js).unwrap()
}

#[test]
fn document_img_fires_load_before_the_window_load() {
    // A listener a later script adds still hears the document image's
    // `load` (events wait for the end of parsing), and it comes before
    // the window's.
    let (url, _) = image_server();
    let mut browser = browser_at(
        &url,
        r#"<img id="p" src="/a.svg" onload="log.push('attr')">
           <script>var log = [];</script>
           <script>
             document.getElementById('p').addEventListener('load', function (e) {
               log.push('load:' + e.target.naturalWidth + 'x' + e.target.naturalHeight);
             });
             window.addEventListener('load', function () { log.push('window'); });
           </script>"#,
    );
    assert_eq!(
        run(&mut browser, "log.join(',')"),
        "\"attr,load:30x20,window\""
    );
    assert_eq!(
        run(&mut browser, "document.getElementById('p').complete"),
        "true"
    );
    let key = url.resolve("/a.svg").unwrap().to_string();
    assert!(
        browser.images.contains_key(&key),
        "the fetched image is in the map"
    );
}

#[test]
fn webp_images_load_instead_of_erroring() {
    // daum's album pictures are WebP: before the decoder had the format
    // they fired `error`, and the page removed them with their link names.
    let (url, _) = image_server();
    let mut browser = browser_at(
        &url,
        &format!(
            r#"<img id="p" src="/a.webp">
               <script>
                 var log = [];
                 var p = document.getElementById('p');
                 p.onload = function () {{ log.push('doc:' + p.naturalWidth + 'x' + p.naturalHeight); }};
                 p.onerror = function () {{ log.push('doc:error'); }};
                 var i = new Image();
                 i.onload = function () {{ log.push('data:' + i.naturalWidth + 'x' + i.naturalHeight); }};
                 i.onerror = function () {{ log.push('data:error'); }};
                 i.src = 'data:image/webp;base64,{WEBP_BASE64}';
               </script>"#
        ),
    );
    assert_eq!(
        run(&mut browser, "log.slice().sort().join(',')"),
        "\"data:8x8,doc:8x8\""
    );
    let key = url.resolve("/a.webp").unwrap().to_string();
    let image = browser.images.get(&key).expect("the WebP is in the map");
    assert_eq!((image.width, image.height), (8, 8));
}

#[test]
fn lazy_loader_pattern_reveals_the_image_after_load() {
    // yna's shape (vanilla-lazyload): `opacity: 0` until the `load` of a
    // `src` the script copied from `data-src`.
    let (url, _) = image_server();
    let mut browser = browser_at(
        &url,
        r#"<style>img.lazy { opacity: 0 } img.loaded { opacity: 1 }</style>
           <img id="p" class="lazy" data-src="/b.svg" width="30" height="20">
           <script>
             var img = document.getElementById('p');
             img.addEventListener('load', function () {
               img.classList.add('loaded');
               img.setAttribute('data-ll-status', 'loaded');
             });
             img.setAttribute('data-ll-status', 'loading');
             img.src = img.getAttribute('data-src');
             var before = img.complete;
           </script>"#,
    );
    assert_eq!(
        run(&mut browser, "before"),
        "false",
        "loading right after the src set"
    );
    assert_eq!(
        run(
            &mut browser,
            "img.getAttribute('data-ll-status') + ' ' + img.className"
        ),
        "\"loaded lazy loaded\""
    );
    let key = url.resolve("/b.svg").unwrap().to_string();
    assert!(browser.images.contains_key(&key));
    let commands = browser.display_list(800, 600, &input::WindowInput::default());
    let mut opacities = Vec::new();
    render::walk_commands(&commands, &mut |command| {
        // The page's 30×20 picture (the toolbar draws icons as images too).
        if let render::DisplayCommand::Image(image) = command
            && image.width == 30.0
            && image.height == 20.0
        {
            opacities.push(image.opacity);
        }
    });
    assert_eq!(opacities, vec![1.0], "the late image is painted, revealed");

    // Without the `load` (no `data-src` to copy) it stays hidden.
    let mut browser = browser_at(
        &url,
        r#"<style>img.lazy { opacity: 0 }</style>
           <img class="lazy" src="/a.svg" width="30" height="20">"#,
    );
    let commands = browser.display_list(800, 600, &input::WindowInput::default());
    let mut opacities = Vec::new();
    render::walk_commands(&commands, &mut |command| {
        // The page's 30×20 picture (the toolbar draws icons as images too).
        if let render::DisplayCommand::Image(image) = command
            && image.width == 30.0
            && image.height == 20.0
        {
            opacities.push(image.opacity);
        }
    });
    assert_eq!(opacities, vec![0.0]);
}

#[test]
fn preloader_image_and_broken_src() {
    // `new Image()` loads without being connected; a 404 is `error`.
    let (url, hits) = image_server();
    let mut browser = browser_at(
        &url,
        r#"<script>
             var log = [];
             var pre = new Image();
             pre.onload = function () { log.push('pre:' + pre.naturalWidth); };
             pre.src = '/a.svg';
             var bad = new Image();
             bad.onerror = function () {
               log.push('bad:' + bad.complete + ':' + bad.naturalWidth);
             };
             bad.src = '/missing.png';
             var empty = new Image();
             empty.onerror = function () { log.push('empty'); };
             empty.src = '';
             var none = new Image();
             log.push('none:' + none.complete);
           </script>"#,
    );
    let log = run(&mut browser, "log.slice().sort().join(',')");
    assert_eq!(log, "\"bad:true:0,empty,none:true,pre:30\"");
    // Same URL again: settles from what is known, no second request.
    run(
        &mut browser,
        "var again = new Image(); again.onload = function () { log.push('again'); }; \
         again.src = '/a.svg';",
    );
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    assert_eq!(run(&mut browser, "log.indexOf('again') >= 0"), "true");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[test]
fn decode_resolves_once_loaded() {
    let (url, _) = image_server();
    let mut browser = browser_at(
        &url,
        r#"<script>
             var result = 'waiting';
             var i = new Image();
             i.src = '/a.svg';
             i.decode().then(function () { result = 'ok:' + i.naturalHeight; },
                             function (e) { result = 'failed:' + e.name; });
             var j = new Image();
             j.src = '/nope.png';
             var jresult = 'waiting';
             j.decode().then(function () { jresult = 'ok'; },
                             function (e) { jresult = e.name; });
           </script>"#,
    );
    assert_eq!(run(&mut browser, "result"), "\"ok:20\"");
    assert_eq!(run(&mut browser, "jresult"), "\"EncodingError\"");
}

#[test]
fn known_image_settles_without_a_fetch() {
    // An image the load already brought (here: none for the about:blank
    // page — a data: URL instead) fires without the network.
    let mut browser = browser_with_html(
        "<script>var log = []; var i = new Image(); \
           i.onload = function () { log.push(i.naturalWidth + 'x' + i.naturalHeight); }; \
           i.src = 'data:image/svg+xml,%3Csvg xmlns=%22http://www.w3.org/2000/svg%22 \
           width=%224%22 height=%225%22/%3E';</script>",
    );
    assert_eq!(run(&mut browser, "log.join()"), "\"4x5\"");
}

#[test]
fn a_window_settles_deferred_document_images_without_fetching_twice() {
    // The shell lands the page before its images (progressive load) and
    // fetches them itself: the `<img>` waits for that fetch — no second
    // request — and fires `load` once it arrives.
    let (url, hits) = image_server_with(
        "<html><body><img id=p src=/a.svg>\
         <script>var log = []; document.getElementById('p').onload = function () {\
           log.push('load:' + this.naturalWidth); };</script></body></html>",
    );
    let page = url.resolve("/page.html").unwrap().to_string();
    let mut browser = mb_page::state::initial_state_with(Some(page), true);
    for _ in 0..1000 {
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        if run(&mut browser, "log.join()") != "\"\"" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(run(&mut browser, "log.join()"), "\"load:30\"");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[test]
fn a_non_ascii_src_is_an_ordinary_request() {
    // Byte 5 of `한글.png` falls inside a character: the `data:` check
    // must not slice there (it panicked the browser thread).
    let (url, _) = image_server();
    let mut browser = browser_at(
        &url,
        r#"<img id="p" src="한글.png"><script>var log = [];
             document.getElementById('p').onerror = function () { log.push('error'); };</script>"#,
    );
    assert_eq!(run(&mut browser, "log.join()"), "\"error\"");
}

#[test]
fn a_handler_that_changes_another_images_src_drops_its_old_event() {
    // Both requests finish together; the first `load` handler empties the
    // second's `src` — the second hears only its new `error`.
    let (url, _) = image_server();
    let mut browser = browser_at(
        &url,
        r#"<script>
             var log = [];
             var first = new Image(), second = new Image();
             first.onload = function () { log.push('first'); second.src = ''; };
             second.onload = function () { log.push('second:load'); };
             second.onerror = function () { log.push('second:error'); };
             first.src = '/a.svg';
             second.src = '/a.svg';
           </script>"#,
    );
    assert_eq!(run(&mut browser, "log.join()"), "\"first,second:error\"");
}

#[test]
fn decode_settles_even_when_a_listener_stops_the_load_event() {
    let (url, _) = image_server();
    let mut browser = browser_at(
        &url,
        r#"<script>
             var result = 'waiting';
             var i = new Image();
             i.addEventListener('load', function (e) { e.stopImmediatePropagation(); });
             i.src = '/a.svg';
             i.decode().then(function () { result = 'ok'; }, function () { result = 'failed'; });
           </script>"#,
    );
    assert_eq!(run(&mut browser, "result"), "\"ok\"");
}

#[test]
fn template_content_images_wait_until_they_leave_the_template() {
    let (url, hits) = image_server();
    let mut browser = browser_at(
        &url,
        r#"<template id="t"><img id="p" src="/a.svg"></template>
           <script>var log = [];</script>"#,
    );
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    assert_eq!(hits.load(Ordering::SeqCst), 0, "inert: not fetched");
    run(
        &mut browser,
        "var t = document.getElementById('t'); var img = t.content.firstChild; \
         img.onload = function () { log.push('load'); }; document.body.appendChild(t.content);",
    );
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    assert_eq!(run(&mut browser, "log.join()"), "\"load\"");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[test]
fn a_finished_download_wakes_the_window() {
    // The shell sleeps between frames: a script's image that arrives then
    // must ask for a frame, as the deferred document images do.
    let (url, _) = image_server_with("<html><body><p>hi</p></body></html>");
    let page = url.resolve("/page.html").unwrap().to_string();
    let mut browser = mb_page::state::initial_state_with(Some(page), true);
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = wakes.clone();
    browser.set_navigation_wake(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    }));
    run(
        &mut browser,
        "var log = []; var i = new Image(); i.onload = function () { log.push('load'); }; \
         i.src = '/a.svg';",
    );
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    for _ in 0..1000 {
        if wakes.load(Ordering::SeqCst) > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        wakes.load(Ordering::SeqCst) > 0,
        "the download woke the window"
    );
    for _ in 0..200 {
        let _ = browser.display_list(800, 600, &input::WindowInput::default());
        if run(&mut browser, "log.join()") == "\"load\"" {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("load never came");
}

#[test]
fn decode_belongs_to_the_request_it_was_called_on() {
    // Removing `src` while loading rejects the waiting decode; replacing
    // it rejects too — the next request's `load` doesn't resolve it.
    let (url, _) = image_server();
    let mut browser = browser_at(
        &url,
        r#"<script>
             var log = [];
             function watch(name, img) {
               img.decode().then(function () { log.push(name + ':ok'); },
                                 function (e) { log.push(name + ':' + e.name); });
             }
             var removed = new Image();
             removed.src = '/a.svg';
             watch('removed', removed);
             removed.removeAttribute('src');
             var replaced = new Image();
             replaced.src = '/a.svg';
             watch('replaced', replaced);
             replaced.src = '/b.svg';
             watch('second', replaced);
           </script>"#,
    );
    assert_eq!(
        run(&mut browser, "log.slice().sort().join(',')"),
        "\"removed:EncodingError,replaced:EncodingError,second:ok\""
    );
}

#[test]
fn a_data_svg_reports_its_own_size_not_its_raster() {
    // The raster is capped at 4096 a side; `naturalWidth` is the SVG's.
    let mut browser = browser_with_html(
        "<script>var log = []; var i = new Image(); \
           i.onload = function () { log.push(i.naturalWidth + 'x' + i.naturalHeight); }; \
           i.src = 'data:image/svg+xml,%3Csvg xmlns=%22http://www.w3.org/2000/svg%22 \
           width=%228000%22 height=%222000%22/%3E';</script>",
    );
    assert_eq!(run(&mut browser, "log.join()"), "\"8000x2000\"");
}

#[test]
fn srcset_picks_the_request_and_scales_the_natural_size() {
    // Only a `2x` candidate: it is fetched and shown, `currentSrc` names
    // it and `naturalWidth` is half its pixels. `img.srcset =` reflects to
    // the attribute and starts a new request.
    let (url, hits) = image_server();
    let mut browser = browser_at(
        &url,
        r#"<img id="p" srcset="/a.svg 2x">
           <script>
             var log = [];
             var p = document.getElementById('p');
             p.onload = function () {
               log.push(p.currentSrc.split('/').pop() + ':' + p.naturalWidth + 'x' + p.naturalHeight);
             };
           </script>"#,
    );
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    assert_eq!(run(&mut browser, "log.join()"), "\"a.svg:15x10\"");
    run(&mut browser, "p.srcset = '/b.svg 1x';");
    assert_eq!(
        run(&mut browser, "p.getAttribute('srcset') + '|' + p.srcset"),
        "\"/b.svg 1x|/b.svg 1x\""
    );
    let _ = browser.display_list(800, 600, &input::WindowInput::default());
    assert_eq!(
        run(&mut browser, "log.join()"),
        "\"a.svg:15x10,b.svg:30x20\""
    );
    assert_eq!(hits.load(Ordering::SeqCst), 2);
}
