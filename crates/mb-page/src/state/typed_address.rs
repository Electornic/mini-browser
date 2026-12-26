// What a person types in the address bar, as the address to open:
// `naver.com` is `https://naver.com`, as in Chrome.
//
// Only what is typed there: a page's links resolve against the page, and the
// agent's `navigate` takes whole URLs. The policy gate is asked about the
// address this makes.

use url::Host;

/// `typed` with the scheme it goes without: `https`, or `http` for a host of
/// one's own machine or network, which seldom has a certificate, and for a
/// port (as in Chrome: what listens there is as likely plain). Anything
/// that isn't a host's address stays as it is, for the loader to report.
pub(super) fn with_scheme(typed: &str) -> String {
    let as_typed = || typed.to_string();
    let authority = typed.split(['/', '\\', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || names_a_scheme(typed) {
        return as_typed();
    }
    let Ok(url) = url::Url::parse(&format!("https://{typed}")) else {
        return as_typed();
    };
    let local = match url.host() {
        Some(Host::Ipv6(_)) => true,
        // (`3.14` is an address too, 3.0.0.14.)
        Some(Host::Ipv4(ip)) if authority.split(':').next() == Some(&*ip.to_string()) => true,
        Some(Host::Domain(name)) if is_local_name(name) => true,
        // One word is a word, unless it is written as an address.
        Some(Host::Domain(name)) if !name.contains('.') => {
            let rest = &typed[authority.len()..];
            if !authority.contains(':') && !rest.starts_with('/') {
                return as_typed();
            }
            true
        }
        Some(Host::Domain(_)) => false,
        _ => return as_typed(),
    };
    // (443 is none: it goes with `https`.)
    let plain = local || url.port().is_some();
    let scheme = if plain { "http" } else { "https" };
    format!("{scheme}://{typed}")
}

/// `about:`, `https:8080` — but not the host of `localhost:3000`, which
/// reads like one.
fn names_a_scheme(typed: &str) -> bool {
    let Some((name, rest)) = typed.split_once(':') else {
        return false;
    };
    let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    let port = rest.split(['/', '\\', '?', '#']).next().unwrap_or("");
    let is_port = !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
    let is_web = ["http", "https"]
        .iter()
        .any(|s| name.eq_ignore_ascii_case(s));
    is_name && (is_web || !is_port)
}

/// Names nobody can own on the internet: no certificate is given for them.
const LOCAL_SUFFIXES: [&str; 6] = [
    ".localhost",
    ".test",
    ".local",
    ".internal",
    ".home.arpa",
    ".lan",
];

fn is_local_name(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    name == "localhost" || LOCAL_SUFFIXES.iter().any(|s| name.ends_with(s))
}

#[cfg(test)]
mod tests {
    use super::with_scheme;

    #[test]
    fn a_site_is_opened_over_https() {
        for typed in [
            "naver.com",
            "www.naver.com/",
            "naver.com/search?q=a:b#c",
            "naver.com?u=http://other.com/",
            "naver.com:443/x",
            "naver.com.",
            "한글.kr/경로",
            "NAVER.com",
        ] {
            assert_eq!(with_scheme(typed), format!("https://{typed}"));
        }
    }

    #[test]
    fn ones_own_machine_is_opened_over_http() {
        for typed in [
            "localhost",
            "localhost:3000",
            "localhost:3000/a?b",
            "app.localhost:8080",
            "shop.test",
            "127.0.0.1:8765/",
            "192.168.0.1",
            "[::1]:3000/",
            "nas/",
            "nas:5000",
            "nas.local",
            "homeassistant.local:8123",
            "router.lan/",
            "router.home.arpa",
            "git.internal",
            "localhost.:3000",
        ] {
            assert_eq!(with_scheme(typed), format!("http://{typed}"));
        }
    }

    #[test]
    fn a_port_is_opened_over_http() {
        for typed in ["naver.com:80", "naver.com:8080/x", "naver.com:8443?a"] {
            assert_eq!(with_scheme(typed), format!("http://{typed}"));
        }
    }

    #[test]
    fn a_whole_address_stays_as_it_is() {
        for typed in [
            "https://naver.com",
            "http://naver.com",
            "HTTP://naver.com",
            "https:naver.com",
            "http:8080/x",
            "ftp://naver.com",
            "about:blank",
            "data:text/html,hi",
            "javascript:alert(1)",
            "mailto:a@b.com",
        ] {
            assert_eq!(with_scheme(typed), typed);
        }
    }

    #[test]
    fn what_is_no_address_stays_as_it_is() {
        for typed in [
            "",
            "hello",
            "오늘 날씨",
            "what is this?",
            "3.14",
            "a@b.com",
            // Not google.com.
            "google.com@evil.com/",
            "/etc/hosts",
            "?q",
            "#top",
            "naver.com:99999",
            "naver.com:80a",
            ":80",
        ] {
            assert_eq!(with_scheme(typed), typed);
        }
    }
}
