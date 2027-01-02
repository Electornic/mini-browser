// What a person types into a password field stays theirs, whatever the page
// does with the field or the value afterwards.

use super::*;

const PASSWORD: &str = "hunter 22&";

pub(super) fn page(path: &str, other_origin: &str) -> (&'static str, String, String) {
    let field = "<input id=pw name=pw type=password aria-label=Password>";
    let button = |js: &str| format!("<button type=button onclick=\"{js}\">Go</button>");
    let form = |action: &str| format!("<form action='{action}'>{field}<button>Go</button></form>");
    let pw = "document.getElementById('pw')";
    let sent = "encodeURIComponent(document.getElementById('pw').value)";
    let name = path.trim_start_matches("/secret/");
    let name = name.split('?').next().unwrap_or_default();
    let body = match name {
        "show" => field.to_string() + &button(&format!("{pw}.type='text'")),
        "strip" => field.to_string() + &button(&format!("{pw}.removeAttribute('type')")),
        "copy" => {
            let copy = "var c=p.cloneNode(true);p.replaceWith(c);c.id='new'";
            field.to_string() + &button(&format!("var p={pw};p.type='text';{copy}"))
        }
        "focus" => "<input aria-label=Password onfocus=\"this.type='password'\">".into(),
        "jump" => format!(
            "<input aria-label=Code oninput=\"{pw}.focus()\">{field}<input aria-label=Fixed readonly value=7>"
        ),
        "jump-shown" => format!(
            "<input aria-label=Code oninput=\"{pw}.type='text';{pw}.focus()\">{field}"
        ),
        "form" => form("/secret/next"),
        "gone" => form("/gone"),
        "away" => form(&format!("{other_origin}/secret/next")),
        "script" => {
            let to = format!("var a=document.createElement('a');a.href='/secret/next?user=kim&p='+{sent};document.body.appendChild(a);a.click()");
            field.to_string() + &button(&to)
        }
        "push" => {
            let to = format!("history.pushState(null,'','?p='+{sent})");
            field.to_string() + &button(&to)
        }
        _ => "<p>Next</p><a id=more href='#'>More</a><script>
            document.getElementById('more').href = '/secret/list?page=2&' + location.search.slice(1);
            </script>"
            .into(),
    };
    let html = format!("<html><body>{body}</body></html>");
    ("200 OK", String::new(), html)
}

/// `page`, with the person's password in its field.
fn filled(server: &Server, approve: ApproveMode, page: &str) -> AgentBrowser {
    filled_with(server, approve, page, PASSWORD)
}

fn filled_with(server: &Server, approve: ApproveMode, page: &str, text: &str) -> AgentBrowser {
    let mut b = browser(approve);
    let seen = b.navigate(&server.url(&format!("/secret/{page}"))).unwrap();
    let field = find(&seen, Role::Textbox, "Password");
    b.fill_as_person(field, text).unwrap();
    b
}

fn press_go(b: &mut AgentBrowser) -> Result<Observation, AgentError> {
    let seen = b.observe(&ObserveOptions::default());
    b.click(find(&seen, Role::Button, "Go"))
}

fn assert_hidden(text: &str) {
    for form in [PASSWORD, "hunter", "22%26"] {
        assert!(!text.contains(form), "{form} in:\n{text}");
    }
}

#[test]
fn a_field_shown_in_plain_is_still_a_password_field() {
    for page in ["show", "strip", "copy"] {
        let server = Server::start();
        let mut b = filled(&server, ApproveMode::Deny, page);
        let seen = press_go(&mut b).unwrap();
        assert_hidden(&seen.to_text());
        let field = find(&seen, Role::Textbox, "Password");
        let at = seen.elements.iter().find(|e| e.id == field).unwrap();
        let chars = PASSWORD.len();
        assert_eq!(
            at.value,
            Some(mb_agent::ElementValue::Hidden { chars }),
            "{page}"
        );
        let typed = b.type_text(field, "mine", true, false).unwrap_err();
        assert_eq!(typed.code(), "handoff_required", "{page}");
    }
}

#[test]
fn a_screenshot_shows_no_password_either() {
    let server = Server::start();
    let shot = |text: &str| {
        let mut b = filled_with(&server, ApproveMode::Deny, "show", text);
        press_go(&mut b).unwrap();
        b.screenshot().pixels
    };
    assert!(shot("wwwwwwww") == shot("iiii1111"));
}

#[test]
fn a_field_that_becomes_a_password_field_as_it_is_pressed_is_the_persons() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Deny);
    let seen = b.navigate(&server.url("/secret/focus")).unwrap();
    let field = find(&seen, Role::Textbox, "Password");
    let typed = b.type_text(field, "mine", false, false).unwrap_err();
    assert_eq!(typed.code(), "handoff_required");
    assert!(b.typed_a_secret());
    let seen = b.observe(&ObserveOptions::default());
    let at = seen.elements.iter().find(|e| e.id == field).unwrap();
    assert_eq!(at.value, Some(mb_agent::ElementValue::Hidden { chars: 0 }));
}

#[test]
fn a_password_sent_in_an_address_is_not_told() {
    for (page, param) in [
        ("form", "pw"),
        ("gone", "pw"),
        ("script", "p"),
        ("push", "p"),
    ] {
        let server = Server::start();
        let mut b = filled(&server, ApproveMode::Deny, page);
        let seen = press_go(&mut b).unwrap();
        assert_hidden(&seen.to_text());
        let url = seen.url.clone().unwrap_or_default();
        // (An error page has no address but in its text.)
        let told = if page == "gone" { seen.to_text() } else { url };
        assert!(told.contains(&format!("{param}=•••")), "{page}: {told}");
        // It went out as it was.
        if page != "push" {
            let paths = server.paths().join(" ");
            assert!(paths.contains("hunter"), "{page}: {paths}");
        }
        if page == "form" {
            let link = seen.elements.iter().find(|e| e.role == Role::Link).unwrap();
            assert_eq!(link.href.as_deref(), Some("/secret/list?page=2&pw=•••"));
            let next = b.click(link.id).unwrap();
            assert_hidden(&next.to_text());
            assert!(server.paths().last().unwrap().contains("hunter"));
        }
    }
}

#[test]
fn a_refused_address_is_told_without_the_password() {
    for approve in [ApproveMode::Deny, ApproveMode::Ask, ApproveMode::Auto] {
        let server = Server::start();
        let mut b = filled(&server, approve, "away");
        if approve == ApproveMode::Auto {
            b.set_allow_origins(vec![server.base.clone()]);
        }
        let error = press_go(&mut b).unwrap_err();
        assert!(error.to_string().contains("pw=•••"), "{error}");
        assert_hidden(&format!("{error} {error:?}"));
    }
}

/// Keys go where the page's handlers put the focus, but what an agent types
/// into another field does not go on into a password.
#[test]
fn an_agents_keys_stop_before_a_password() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Auto);
    let seen = b.navigate(&server.url("/secret/jump")).unwrap();
    let code = find(&seen, Role::Textbox, "Code");
    let after = b.type_text(code, "123", false, true).unwrap().to_text();
    assert!(after.contains("name=\"Code\" value=\"1\""), "{after}");
    assert!(
        after.contains("name=\"Password\" value=(hidden, 0 chars)"),
        "{after}"
    );
    // Nor into one that the handler shows as plain text first.
    let shown = b.navigate(&server.url("/secret/jump-shown")).unwrap();
    let code = find(&shown, Role::Textbox, "Code");
    let after = b.type_text(code, "123", false, true).unwrap().to_text();
    assert!(after.contains("name=\"Code\" value=\"1\""), "{after}");
    assert!(
        after.contains("name=\"Password\" value=(hidden, 0 chars)"),
        "{after}"
    );
    let seen = b.navigate(&server.url("/secret/jump")).unwrap();
    // A read-only one takes none at all.
    let fixed = find(&seen, Role::Textbox, "Fixed");
    let err = b.type_text(fixed, "1", false, false).unwrap_err();
    assert_eq!(err.code(), "not_a_text_field");
}
