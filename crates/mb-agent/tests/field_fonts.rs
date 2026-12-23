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
            let (kind, body) = match path.as_str() {
                "/a.ttf" | "/b.ttf" => ("font/ttf", FONT),
                "/b" => ("text/html", other.as_bytes()),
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
    browser.navigate(&format!("{url}b")).unwrap();
    let add = "document.body.innerHTML = '<iframe srcdoc=\"<body style=&quot;margin:0;font:40px A\\
        &quot;><span>&#xfbee5;&#xfbee5;</span>x<p>&#xfbee5;</p>\"></iframe>'";
    browser.state_mut().js.execute(add).unwrap();
    let page = |browser: &mut AgentBrowser| {
        let input = WindowInput::default();
        browser.state_mut().display_list(400, 296, &input);
    };
    page(&mut browser);
    std::thread::sleep(std::time::Duration::from_millis(500));
    asked.lock().unwrap().clear();
    let first = browser.screenshot();
    assert_eq!(*asked.lock().unwrap(), ["/b.ttf"]);
    assert!(first.pixels == browser.screenshot().pixels);
}
