// Whether a response lets the pages around a frame embed it: CSP
// `frame-ancestors` (CSP 3 §6.4.2), else `X-Frame-Options` (HTML §7.7).
// Every document around the frame must be allowed, not only the nearest.
// Anything unclear in a policy that does speak about framing refuses.

use crate::net::{HttpResponse, Url};

pub(super) fn allows(response: &HttpResponse, url: &Url, ancestors: &[Url]) -> bool {
    // Header names arrive lower-case. Several headers, or several policies
    // in one (`,`), all apply.
    let policies = values(response, "content-security-policy");
    let framing: Vec<&str> = policies.iter().filter_map(|p| frame_ancestors(p)).collect();
    if !framing.is_empty() {
        // The policy replaces `X-Frame-Options`.
        return framing.iter().all(|sources| {
            ancestors.iter().all(|page| {
                sources
                    .split_whitespace()
                    .any(|s| source_matches(s, page, url))
            })
        });
    }
    let options: Vec<String> = values(response, "x-frame-options")
        .iter()
        .map(|v| v.to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .collect();
    let same_origin_only = options.iter().any(|v| v == "sameorigin");
    let known = |v: &String| matches!(v.as_str(), "deny" | "sameorigin" | "allowall");
    // Two different answers, one of them real: refuse (HTML).
    let conflicting = options.iter().any(|v| *v != options[0]) && options.iter().any(known);
    if conflicting || options.iter().any(|v| v == "deny") {
        return false;
    }
    !same_origin_only || ancestors.iter().all(|page| super::same_origin(page, url))
}

/// Every comma-separated value of every `name` header.
fn values<'a>(response: &'a HttpResponse, name: &str) -> Vec<&'a str> {
    response
        .headers
        .iter()
        .filter(|(header, _)| header.eq_ignore_ascii_case(name))
        .flat_map(|(_, value)| value.split(','))
        .map(str::trim)
        .collect()
}

/// The sources of a policy's (first) `frame-ancestors` directive.
fn frame_ancestors(policy: &str) -> Option<&str> {
    policy.split(';').find_map(|directive| {
        let directive = directive.trim();
        let (name, sources) = directive
            .split_once(|c: char| c.is_ascii_whitespace())
            .unwrap_or((directive, ""));
        name.eq_ignore_ascii_case("frame-ancestors")
            .then_some(sources)
    })
}

/// One `frame-ancestors` source against one page around the frame, whose
/// own URL is `own`. `'none'` and anything unknown match nothing.
fn source_matches(source: &str, page: &Url, own: &Url) -> bool {
    let source = source.to_ascii_lowercase();
    match source.as_str() {
        "'self'" => return super::same_origin(page, own),
        "*" => return true,
        _ => {}
    }
    // `http:` also lets the secure page in.
    let scheme_ok =
        |scheme: &str| page.scheme == scheme || (scheme == "http" && page.scheme == "https");
    if let Some(scheme) = source.strip_suffix(':') {
        return scheme_ok(scheme);
    }
    let (scheme, rest) = match source.split_once("://") {
        Some((scheme, rest)) => (Some(scheme), rest),
        None => (None, source.as_str()),
    };
    // Without a scheme: the framed document's own.
    if !scheme_ok(scheme.unwrap_or(&own.scheme)) {
        return false;
    }
    let host_port = rest.split('/').next().unwrap_or("");
    let (host, port) = match host_port.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (host, Some(port)),
        _ => (host_port, None),
    };
    let host_ok = match host.strip_prefix("*.") {
        Some(domain) => {
            !domain.is_empty()
                && page
                    .host
                    .strip_suffix(domain)
                    .is_some_and(|sub| sub.len() > 1 && sub.ends_with('.'))
        }
        None => host == "*" || (!host.is_empty() && host == page.host),
    };
    let default_port = |scheme: &str| if scheme == "https" { 443 } else { 80 };
    let port_ok = match port {
        Some("*") => true,
        Some(port) => {
            port.parse() == Ok(page.port)
                // `:80` lets the secure page's 443 in.
                || (port == "80" && page.scheme == "https" && page.port == 443)
        }
        None => page.port == default_port(&page.scheme),
    };
    host_ok && port_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn allowed(headers: &[(&str, &str)], ancestors: &[&str]) -> bool {
        let response = HttpResponse {
            status_code: 200,
            reason_phrase: String::new(),
            headers: headers
                .iter()
                .map(|(n, v)| (n.to_string(), v.to_string()))
                .collect(),
            body: Vec::new(),
        };
        let ancestors: Vec<Url> = ancestors.iter().map(|a| url(a)).collect();
        allows(&response, &url("https://a.test/frame"), &ancestors)
    }

    #[test]
    fn x_frame_options_decides_without_a_policy() {
        let own = ["https://a.test/"];
        let other = ["https://b.test/"];
        let xfo = |v| [("x-frame-options", v)];
        assert!(allowed(&[], &other));
        assert!(!allowed(&xfo("DENY"), &own));
        assert!(allowed(&xfo("SameOrigin"), &own));
        assert!(!allowed(&xfo("SAMEORIGIN"), &other));
        // Every page around it counts.
        assert!(!allowed(
            &xfo("SAMEORIGIN"),
            &["https://a.test/", "https://b.test/"]
        ));
        // Junk says nothing; two different answers refuse.
        assert!(allowed(&xfo("ALLOW-FROM https://c.test"), &other));
        assert!(allowed(&xfo("SAMEORIGIN, SAMEORIGIN"), &own));
        assert!(!allowed(&xfo("SAMEORIGIN, ALLOWALL"), &own));
    }

    #[test]
    fn frame_ancestors_replaces_x_frame_options() {
        let csp = |v| [("x-frame-options", "DENY"), ("content-security-policy", v)];
        let own = ["https://a.test/"];
        assert!(allowed(
            &csp("default-src 'none'; Frame-Ancestors 'self'"),
            &own
        ));
        assert!(!allowed(&csp("frame-ancestors 'none'"), &own));
        assert!(!allowed(&csp("frame-ancestors"), &own));
        // A policy that doesn't speak of framing leaves the header standing.
        assert!(!allowed(&csp("default-src *"), &own));
        // Every policy must allow.
        assert!(!allowed(
            &csp("frame-ancestors *, frame-ancestors 'none'"),
            &own
        ));
    }

    #[test]
    fn frame_ancestors_host_sources() {
        let csp = |v| [("content-security-policy", v)];
        let page = |policy: &'static str, page: &str| allowed(&csp(policy), &[page]);
        assert!(page("frame-ancestors *.b.test", "https://x.b.test/"));
        assert!(!page("frame-ancestors *.b.test", "https://b.test/"));
        assert!(!page("frame-ancestors *.b.test", "https://evilb.test/"));
        assert!(page("frame-ancestors https://b.test", "https://b.test/any"));
        assert!(!page("frame-ancestors https://b.test", "http://b.test/"));
        assert!(page("frame-ancestors http://b.test", "https://b.test/"));
        assert!(!page("frame-ancestors b.test", "https://b.test:8443/"));
        assert!(page("frame-ancestors b.test:8443", "https://b.test:8443/"));
        assert!(page("frame-ancestors b.test:*", "https://b.test:8443/"));
        assert!(page("frame-ancestors https:", "https://any.test/"));
        assert!(!page("frame-ancestors https:", "http://any.test/"));
        assert!(!page("frame-ancestors 'unsafe-inline'", "https://a.test/"));
    }
}
