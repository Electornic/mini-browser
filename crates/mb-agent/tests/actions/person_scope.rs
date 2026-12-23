// Whose submit it is, in the watch window (docs/concept.md "정책 게이트"):
// only what the person's press, release or key causes is the person's. A
// pointer that passes, rests, or is the agent's last one starts nothing on
// their behalf (docs/tabs.md 0e).

use super::*;
use mb_page::chrome::CHROME_HEIGHT;
use mb_page::input::{ImeEvent, WindowInput};
use std::time::{Duration, Instant};

/// `/person/<name>`: a page whose `send()` submits a form to another site.
pub(super) fn route(path: &str, other_origin: &str) -> (&'static str, String, String) {
    // Puts an element that sends on `pointerenter` where the box was.
    let under = "function under() { var d = document.createElement('div');\
         d.style.height = '300px'; d.textContent = 'new';\
         d.addEventListener('pointerenter', send);\
         var box = document.getElementById('box'); box.textContent = ''; box.appendChild(d); }";
    let page = match path.trim_start_matches("/person/") {
        "move" => "<div style='height:300px' onpointermove='send()'>x</div>".to_string(),
        "mousemove" => "<div style='height:300px' onmousemove='send()'>x</div>".to_string(),
        "leave" => "<div id=box style='height:300px'>x</div>\
             <script>document.getElementById('box').addEventListener('mouseleave', send)</script>"
            .to_string(),
        "over-link" => format!(
            "<div style='height:300px' onmouseover=\"document.getElementById('go').click()\">x</div>\
             <a id=go href='{other_origin}/elsewhere'>go</a>"
        ),
        // The person's first move puts the element there; then the mouse rests.
        "rest" => format!(
            "<div id=box style='height:300px'>x</div><script>{under}\
             document.addEventListener('pointermove', under, {{ once: true }})</script>"
        ),
        // The person's wheel does, with their mouse nowhere on the page.
        "agent" => format!(
            "<div id=box><button style='width:300px;height:100px'>Next</button></div>\
             <div style='height:3000px'></div><script>{under}\
             document.addEventListener('scroll', under, {{ once: true }})</script>"
        ),
        "click" => "<div style='height:300px' onclick='send()'>x</div>".to_string(),
        "down" => "<div style='height:300px' onpointerdown='send()'>x</div>".to_string(),
        "up" => "<div style='height:300px' onmouseup='send()'>x</div>".to_string(),
        "focus" => "<input style='height:300px' onfocus='send()'>".to_string(),
        "code" => "<input style='height:100px' oninput='if (this.value.length == 6) send()'>\
             <div style='height:300px'>x</div>"
            .to_string(),
        "change" => "<input style='height:100px' onchange='send()'>\
             <div style='height:300px'>x</div>"
            .to_string(),
        "blur" => "<input style='height:100px' onblur='send()'>\
             <div style='height:300px'>x</div>"
            .to_string(),
        "key" => "<input style='height:100px' onkeydown=\"if (event.key == 'Enter') send()\">"
            .to_string(),
        _ => return ("404 Not Found", String::new(), String::new()),
    };
    (
        "200 OK",
        String::new(),
        format!(
            "<!doctype html><html><head><title>Person</title><script>\
             function send() {{ document.getElementById('f').submit(); }}</script></head>\
             <body style='margin:0'>{page}\
             <form id=f method=post action='{other_origin}/elsewhere'><input name=a value=1></form>\
             </body></html>"
        ),
    )
}

fn at(x: f32, y: f32) -> WindowInput {
    WindowInput {
        mouse_position: Some((x, y + CHROME_HEIGHT)),
        ..WindowInput::default()
    }
}

fn press(b: &mut AgentBrowser, x: f32, y: f32) {
    b.human_frame(&WindowInput {
        left_mouse_pressed: true,
        left_mouse_held: true,
        ..at(x, y)
    });
    b.human_frame(&at(x, y));
}

/// Whether the other site hears from the page: the person's frames go on
/// until it does, or (`within`) long after it would have.
fn sent(server: &Server, b: &mut AgentBrowser, last: &WindowInput, within: Duration) -> bool {
    let end = Instant::now() + within;
    loop {
        if server.paths().iter().any(|p| p.ends_with(" /elsewhere")) {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        b.human_frame(last);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_pointer_that_passes_or_rests_sends_nothing_for_the_person() {
    for page in ["move", "mousemove", "leave", "over-link", "rest", "agent"] {
        for (approve, only_here) in [
            (ApproveMode::Deny, false),
            (ApproveMode::Ask, false),
            (ApproveMode::Ask, true),
        ] {
            let server = Server::start();
            let mut b = AgentBrowser::new(AgentConfig {
                viewport_width: 800,
                viewport_height: 600,
                approve,
                allow_origins: if only_here {
                    vec![server.base.clone()]
                } else {
                    Vec::new()
                },
                ..AgentConfig::default()
            });
            let seen = b.navigate(&server.url(&format!("/person/{page}"))).unwrap();
            let last = if page == "agent" {
                // The person's mouse isn't on the page: their frames carry
                // the agent's pointer, where it clicked.
                b.click(find(&seen, Role::Button, "Next")).unwrap();
                b.human_frame(&WindowInput::default());
                b.human_frame(&WindowInput {
                    scroll_y: -1.0,
                    ..WindowInput::default()
                });
                WindowInput::default()
            } else {
                b.human_frame(&at(100.0, 100.0));
                if page != "rest" {
                    b.human_frame(&at(120.0, 100.0));
                }
                if page == "leave" {
                    b.human_frame(&at(120.0, 500.0));
                    at(120.0, 500.0)
                } else {
                    at(120.0, 100.0)
                }
            };
            assert!(
                !sent(&server, &mut b, &last, Duration::from_millis(100)),
                "{page} in {approve:?} (allowed sites: {only_here}): {:?}",
                server.paths()
            );
        }
    }
}

#[test]
fn what_the_persons_press_or_key_causes_goes_out() {
    let key = |typed: &str| WindowInput {
        typed: typed.to_string(),
        ..at(50.0, 50.0)
    };
    for page in [
        "click", "down", "up", "focus", "code", "code-ime", "change", "blur", "key",
    ] {
        let server = Server::start();
        let mut b = browser(ApproveMode::Deny);
        let name = page.trim_end_matches("-ime");
        b.navigate(&server.url(&format!("/person/{name}"))).unwrap();
        b.human_frame(&at(50.0, 50.0));
        press(&mut b, 50.0, 50.0);
        let mut last = at(50.0, 50.0);
        match page {
            "code" => {
                b.human_frame(&key("12345"));
                b.human_frame(&key("6"));
            }
            "code-ime" => {
                b.human_frame(&WindowInput {
                    ime: vec![ImeEvent::Commit("가나다라마바".into())],
                    ..at(50.0, 50.0)
                });
            }
            "change" | "blur" => {
                b.human_frame(&key("a"));
                assert!(server.posts().is_empty());
                last = at(50.0, 200.0);
                press(&mut b, 50.0, 200.0);
            }
            "key" => {
                b.human_frame(&WindowInput {
                    enter_pressed: true,
                    ..at(50.0, 50.0)
                });
            }
            _ => {}
        }
        assert!(
            sent(&server, &mut b, &last, Duration::from_secs(10)),
            "{page}: {:?}",
            server.paths()
        );
    }
}
