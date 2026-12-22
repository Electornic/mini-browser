// The policy gate after a page without a URL of its own — a 404, a failed
// load, the start page: the agent still carries what it read on the site
// before it, so another site stays another site.

use super::*;

/// Another site (this server under its other name). It answers 404 there,
/// but what matters is whether the request went out.
fn elsewhere(server: &Server) -> String {
    format!(
        "{}/elsewhere",
        server.base.replace("127.0.0.1", "localhost")
    )
}

fn went(server: &Server) -> bool {
    server.paths().iter().any(|p| p == "GET /elsewhere")
}

/// A browser that read `/signup` and then ran into a 404 there.
fn after_a_404(server: &Server, approve: ApproveMode) -> AgentBrowser {
    let mut b = browser(approve);
    b.navigate(&server.url("/signup")).unwrap();
    let page = b.navigate(&server.url("/no-such-page")).unwrap();
    assert!(page.to_text().contains("http status 404"));
    b
}

#[test]
fn a_404_does_not_open_the_gate() {
    for (approve, code) in [
        (ApproveMode::Deny, "approval_denied"),
        (ApproveMode::Ask, "approval_pending"),
    ] {
        let server = Server::start();
        let mut b = after_a_404(&server, approve);
        let refused = b.navigate(&elsewhere(&server)).unwrap_err();
        assert_eq!(refused.code(), code);
        assert!(!went(&server));
        // The site itself stays open.
        if approve == ApproveMode::Deny {
            b.navigate(&server.url("/welcome")).unwrap();
        }
    }
}

#[test]
fn what_the_person_refused_stays_refused_after_a_404() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Ask);
    b.navigate(&server.url("/signup")).unwrap();
    let asked = b.navigate(&elsewhere(&server)).unwrap_err();
    assert_eq!(asked.code(), "approval_pending");
    assert_eq!(
        b.resolve_approval(false).unwrap_err().code(),
        "approval_denied"
    );
    b.navigate(&server.url("/no-such-page")).unwrap();
    // Refused as before, without asking again.
    let again = b.navigate(&elsewhere(&server)).unwrap_err();
    assert_eq!(again.code(), "approval_denied");
    assert!(!went(&server));
}

#[test]
fn a_redirect_after_a_404_is_judged_against_the_site_before_it() {
    let server = Server::start();
    let mut b = after_a_404(&server, ApproveMode::Deny);
    let refused = b.navigate(&server.url("/bounce")).unwrap_err();
    assert_eq!(refused.code(), "approval_denied");
}

#[test]
fn going_back_to_the_start_page_does_not_open_the_gate() {
    let server = Server::start();
    let mut b = browser(ApproveMode::Deny);
    b.navigate(&server.url("/signup")).unwrap();
    let start = b.back().unwrap();
    assert!(
        start.to_text().contains("url: (none)"),
        "{}",
        start.to_text()
    );
    let refused = b.navigate(&elsewhere(&server)).unwrap_err();
    assert_eq!(refused.code(), "approval_denied");
    assert!(!went(&server));
}

#[test]
fn a_first_load_that_failed_leaves_no_site() {
    // Nothing was read yet: like the start page, any site may come next.
    let server = Server::start();
    let mut b = browser(ApproveMode::Deny);
    b.navigate(&server.url("/no-such-page")).unwrap();
    b.navigate(&elsewhere(&server)).unwrap();
    assert!(went(&server));
}
