// `AgentConfig::system_fonts`. The font system is one for the process, so
// this is the only test in it.

use mb_agent::{AgentBrowser, AgentConfig, ApproveMode};
use mb_page::state::shared_font_system;
use std::io::{Read, Write};

#[test]
fn a_page_is_laid_out_without_fonts_unless_they_are_asked_for() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    std::thread::spawn(move || {
        // Long enough to wrap: without fonts a paragraph is one line.
        let page = format!("<body><p>{}</p>", "several words ".repeat(20));
        for mut stream in server.incoming().flatten() {
            let _ = stream.read(&mut [0; 2048]);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{page}",
                page.len()
            );
        }
    });
    let height = |system_fonts| {
        let mut browser = AgentBrowser::new(AgentConfig {
            viewport_width: 800,
            viewport_height: 600,
            approve: ApproveMode::Auto,
            system_fonts,
            ..AgentConfig::default()
        });
        browser.navigate(&url).unwrap().document_height
    };
    let without = height(false);
    assert!(shared_font_system().is_none());
    // A machine with no font at all shows the same page.
    if height(true) == without {
        let slot = shared_font_system().unwrap();
        assert!(slot.lock().unwrap().db().is_empty());
    }
}
