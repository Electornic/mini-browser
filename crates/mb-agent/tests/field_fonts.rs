// The font system is one for the process, so this is the only test in it.

use mb_agent::{AgentBrowser, AgentConfig, ApproveMode, ObserveOptions};
use mb_page::input::WindowInput;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

/// It has U+FBEE5 alone.
const FONT: &[u8] = include_bytes!("../../mb-page/tests/fixtures/picture-font.ttf");

/// A field's text is first measured when it is painted (docs/font-family.md
/// 6a): the picture that finds out which font it needs is not the one to give.
#[test]
fn a_screenshot_has_the_fonts_of_its_fields() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    std::thread::spawn(move || {
        let page = "<html><head><style>\
            @font-face{font-family:A;src:url(a.ttf);unicode-range:U+FBEE5}\
            input{font:40px A;width:300px}</style></head>\
            <body><input value='&#xfbee5;'><script>let n = 0;\
            requestAnimationFrame(function f() {\
              document.title = ++n; requestAnimationFrame(f); })</script></body></html>";
        let other = "<html><head><style>\
            @font-face{font-family:A;src:url(b.ttf);unicode-range:U+FBEE5}</style></head>\
            <body></body></html>";
        for mut stream in server.incoming().flatten() {
            let mut request = [0; 2048];
            let n = stream.read(&mut request).unwrap_or(0);
            let head = String::from_utf8_lossy(&request[..n]).to_string();
            let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
            // A field in the page, a link in a frame or in a frame of that.
            let framed = |font: &str, inner: &str| {
                format!(
                    "<html><head><style>input{{font:40px A;width:100px}}\
                     @font-face{{font-family:A;src:url({font});unicode-range:U+FBEE5}}</style>\
                     </head><body><input value='&#xfbee5;'><br>\
                     <iframe width=300 height=100 src='{inner}'></iframe></body></html>"
                )
            };
            // As wide as the text beside it leaves.
            let beside = "<body style='margin:0'><div style='display:flex'>\
                <span style='font:40px A'>&#xfbee5;&#xfbee5;&#xfbee5;&#xfbee5;</span>\
                <iframe src=/words style='flex:1;width:0;height:80px;border:0'></iframe></div>";
            let (one, two) = (framed("c.ttf", "/link"), framed("d.ttf", "/nest"));
            let (kind, body) = match path.as_str() {
                "/one" => ("text/html", one.as_bytes()),
                "/two" => ("text/html", two.as_bytes()),
                "/nest" => (
                    "text/html",
                    &b"<iframe width=200 height=60 src='/link'>"[..],
                ),
                "/link" => (
                    "text/html",
                    &b"<style>a:hover{background:yellow}</style><a href='/x'>some link</a>"[..],
                ),
                "/beside" => ("text/html", beside.as_bytes()),
                "/words" => (
                    "text/html",
                    &b"<body style='margin:0'>one two three four five six"[..],
                ),
                "/a.ttf" | "/b.ttf" | "/c.ttf" | "/d.ttf" | "/e.ttf" => ("font/ttf", FONT),
                "/b" => ("text/html", other.as_bytes()),
                "/e" => (
                    "text/html",
                    other.replace("b.ttf", "e.ttf").leak().as_bytes(),
                ),
                _ => ("text/html", page.as_bytes()),
            };
            seen.lock().unwrap().push(path);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&[head.as_bytes(), body].concat());
        }
    });
    let mut browser = AgentBrowser::new(AgentConfig {
        viewport_width: 400,
        viewport_height: 200,
        approve: ApproveMode::Auto,
        system_fonts: true,
        ..AgentConfig::default()
    });
    browser.navigate(&url).unwrap();
    let frames = |browser: &mut AgentBrowser| {
        let seen = browser.observe(&ObserveOptions::default());
        seen.title.unwrap().parse::<u32>().unwrap()
    };
    let before = frames(&mut browser);
    let first = browser.screenshot();
    assert!(asked.lock().unwrap().contains(&"/a.ttf".to_string()));
    let between = frames(&mut browser);
    assert!(first.pixels == browser.screenshot().pixels);
    // It takes no frame of the page more than any other.
    assert_eq!(between - before, frames(&mut browser) - between);

    // The text of a frame is laid out after the page's fonts are looked at.
    // One frame of the page starts its load, the screenshot's takes it in.
    let one = "srcdoc=\"<body style=&quot;margin:0;font:40px A\
        &quot;><span>&#xfbee5;&#xfbee5;</span>x<p>&#xfbee5;</p>\"";
    // A font for the text in one changes the box of another in it.
    let two = "width=360 height=100 src=/beside";
    for (path, font, frame) in [("b", "/b.ttf", one), ("e", "/e.ttf", two)] {
        browser.navigate(&format!("{url}{path}")).unwrap();
        let add = format!("document.body.innerHTML = '<iframe {frame}></iframe>'");
        browser.state_mut().js.execute(&add).unwrap();
        let input = WindowInput::default();
        browser.state_mut().display_list(400, 296, &input);
        std::thread::sleep(std::time::Duration::from_millis(500));
        asked.lock().unwrap().clear();
        let first = browser.screenshot();
        assert!(asked.lock().unwrap().contains(&font.to_string()));
        assert!(first.pixels == browser.screenshot().pixels, "{path}");
    }

    // The pointer stays where it is, in a frame too.
    for (path, font) in [("one", "/c.ttf"), ("two", "/d.ttf")] {
        browser.navigate(&format!("{url}{path}")).unwrap();
        browser.settle();
        let seen = browser.observe(&ObserveOptions::default());
        let mut links = seen.all_elements();
        let link = links.find(|e| format!("{e:?}").contains("some link"));
        browser.hover(link.unwrap().id).unwrap();
        asked.lock().unwrap().clear();
        let first = browser.screenshot();
        assert_eq!(*asked.lock().unwrap(), [font]);
        assert!(
            first
                .pixels
                .iter()
                .any(|pixel| pixel & 0xffffff == 0xffff00)
        );
        for _ in 0..3 {
            assert!(first.pixels == browser.screenshot().pixels, "{path}");
        }
    }
}
