// `document.cookie` (compat round 4 step 2b, decision D8 b): a session-long
// in-memory jar that only scripts read and write — it never meets HTTP
// `Cookie` / `Set-Cookie` (that is D8 c, a separate decision with the
// credential rules). The jar lives in `BrowserState`, so it outlives each
// document's JS runtime and is shared by every page of the session.
//
// RFC 6265 (+ 6265bis where scripts are concerned), trimmed to what a
// script can observe:
// - a cookie is keyed by (domain, path, name) — not by origin: no port,
//   non-`Secure` cookies are shared by http and https;
// - `Domain=` is accepted only when it equals the document's host (there is
//   no public-suffix list); such a cookie is shared with subdomains, a
//   cookie without it is host-only;
// - default path = the directory of the document's path (§5.1.4);
// - reads join `name=value` with "; ", longer paths first, then creation
//   order (§5.4);
// - `Max-Age` beats `Expires`; ≤ 0 or a past date deletes; the clock is the
//   engine clock (fixed under the agent's virtual clock);
// - `Secure` is accepted only from a secure document (https, or a
//   localhost / loopback host) and read only there; a script-set
//   `HttpOnly` cookie is ignored whole (6265bis); opaque origins (not
//   http/https) read "" and can't write;
// - limits: 4096 bytes per cookie (name + value), 180 cookies per domain
//   (Chrome) — the oldest goes.

use super::util::Text;
use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use super::timers::ClockSource;

const MAX_COOKIE_BYTES: usize = 4096;
const MAX_COOKIES_PER_DOMAIN: usize = 180;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Cookie {
    name: String,
    value: String,
    domain: String,
    host_only: bool,
    path: String,
    secure: bool,
    /// Engine-clock ms; `None` = a session cookie.
    expires_ms: Option<i64>,
    /// Creation order (kept when a cookie is replaced, §5.3 step 11.3).
    created: u64,
}

/// The session's script-visible cookies.
#[derive(Debug, Default)]
pub struct CookieJar {
    cookies: Vec<Cookie>,
    next_created: u64,
}

pub type SharedCookieJar = Rc<RefCell<CookieJar>>;

/// Where a document stands for cookies: its host, path and whether it is
/// a secure context. `None` = an opaque origin.
struct DocumentSite {
    host: String,
    path: String,
    secure: bool,
}

fn is_http_url(document_url: &str) -> bool {
    url::Url::parse(document_url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

fn site_of(document_url: &str) -> Option<DocumentSite> {
    let url = url::Url::parse(document_url).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let loopback = host == "localhost"
        || host.ends_with(".localhost")
        || host == "127.0.0.1"
        || host == "[::1]";
    Some(DocumentSite {
        secure: url.scheme() == "https" || loopback,
        path: url.path().to_string(),
        host,
    })
}

impl CookieJar {
    /// `document.cookie` for a document at `document_url`, at `now_ms`.
    pub fn read(&mut self, document_url: &str, now_ms: i64) -> String {
        let Some(site) = site_of(document_url) else {
            return String::new();
        };
        self.cookies
            .retain(|c| c.expires_ms.is_none_or(|exp| exp > now_ms));
        let mut visible: Vec<&Cookie> = self
            .cookies
            .iter()
            .filter(|c| {
                domain_matches(c, &site.host)
                    && path_matches(&site.path, &c.path)
                    && (!c.secure || site.secure)
            })
            .collect();
        visible.sort_by(|a, b| {
            b.path
                .len()
                .cmp(&a.path.len())
                .then(a.created.cmp(&b.created))
        });
        let parts: Vec<String> = visible
            .iter()
            .map(|c| {
                if c.name.is_empty() {
                    c.value.clone()
                } else {
                    format!("{}={}", c.name, c.value)
                }
            })
            .collect();
        parts.join("; ")
    }

    /// `document.cookie = line` for a document at `document_url`.
    pub fn write(&mut self, document_url: &str, line: &str, now_ms: i64) {
        let Some(site) = site_of(document_url) else {
            return;
        };
        let Some(parsed) = parse_cookie_line(line, now_ms) else {
            return;
        };
        if parsed.http_only {
            return; // 6265bis: a script can't set an HttpOnly cookie
        }
        if parsed.secure && !site.secure {
            return;
        }
        if parsed.name.len() + parsed.value.len() > MAX_COOKIE_BYTES {
            return;
        }
        let (domain, host_only) = match parsed.domain {
            Some(d) if d == site.host => (d, false),
            Some(_) => return, // no public-suffix list: only the host itself
            None => (site.host.clone(), true),
        };
        let path = parsed.path.unwrap_or_else(|| default_path(&site.path));
        // 6265bis §5.6 "leave secure cookies alone": a non-secure document
        // may not set a cookie that would overwrite or shadow a `Secure`
        // one — same name, domains domain-matching either way, and the new
        // path a prefix of (path-matching) the existing one's.
        if !site.secure
            && self.cookies.iter().any(|c| {
                c.secure
                    && c.name == parsed.name
                    && (domain_string_matches(&c.domain, &domain)
                        || domain_string_matches(&domain, &c.domain))
                    && path_matches(&path, &c.path)
            })
        {
            return;
        }
        let same = |c: &Cookie| c.name == parsed.name && c.domain == domain && c.path == path;
        let old = self.cookies.iter().position(same);
        let created = match old {
            Some(i) => self.cookies.remove(i).created,
            None => {
                self.next_created += 1;
                self.next_created
            }
        };
        if parsed.expires_ms.is_some_and(|exp| exp <= now_ms) {
            return; // an expired write deletes
        }
        self.cookies.push(Cookie {
            name: parsed.name,
            value: parsed.value,
            domain: domain.clone(),
            host_only,
            path,
            secure: parsed.secure,
            expires_ms: parsed.expires_ms,
            created,
        });
        let in_domain = self.cookies.iter().filter(|c| c.domain == domain).count();
        if in_domain > MAX_COOKIES_PER_DOMAIN
            && let Some(oldest) = self
                .cookies
                .iter()
                .enumerate()
                .filter(|(_, c)| c.domain == domain)
                .min_by_key(|(_, c)| c.created)
                .map(|(i, _)| i)
        {
            self.cookies.remove(oldest);
        }
    }
}

fn domain_matches(cookie: &Cookie, host: &str) -> bool {
    if cookie.host_only {
        return host == cookie.domain;
    }
    host == cookie.domain
        || (host.ends_with(&cookie.domain)
            && host[..host.len() - cookie.domain.len()].ends_with('.'))
}

/// RFC 6265 §5.1.3 domain-match of two domain strings: equal, or `string`
/// ends with "." + `domain`.
fn domain_string_matches(string: &str, domain: &str) -> bool {
    string == domain
        || (string.len() > domain.len()
            && string.ends_with(domain)
            && string[..string.len() - domain.len()].ends_with('.'))
}

/// RFC 6265 §5.1.4 path-match.
fn path_matches(request_path: &str, cookie_path: &str) -> bool {
    if request_path == cookie_path {
        return true;
    }
    request_path.starts_with(cookie_path)
        && (cookie_path.ends_with('/') || request_path[cookie_path.len()..].starts_with('/'))
}

/// RFC 6265 §5.1.4 default-path: the directory of the document's path.
fn default_path(document_path: &str) -> String {
    if !document_path.starts_with('/') {
        return "/".into();
    }
    match document_path.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => document_path[..i].to_string(),
    }
}

struct ParsedCookie {
    name: String,
    value: String,
    domain: Option<String>,
    path: Option<String>,
    secure: bool,
    http_only: bool,
    expires_ms: Option<i64>,
}

/// RFC 6265 §5.2 (the parts a script line can carry).
fn parse_cookie_line(line: &str, now_ms: i64) -> Option<ParsedCookie> {
    let mut parts = line.split(';');
    let pair = parts.next()?;
    let (name, value) = match pair.find('=') {
        Some(i) => (pair[..i].trim(), pair[i + 1..].trim()),
        // Chrome: a pair without `=` is a value with an empty name.
        None => ("", pair.trim()),
    };
    if name.is_empty() && value.is_empty() {
        return None;
    }
    let mut cookie = ParsedCookie {
        name: name.to_string(),
        value: value.to_string(),
        domain: None,
        path: None,
        secure: false,
        http_only: false,
        expires_ms: None,
    };
    let mut max_age: Option<i64> = None;
    let mut expires: Option<i64> = None;
    for attr in parts {
        let (key, val) = match attr.find('=') {
            Some(i) => (attr[..i].trim(), attr[i + 1..].trim()),
            None => (attr.trim(), ""),
        };
        match key.to_ascii_lowercase().as_str() {
            "max-age" => {
                let ok = !val.is_empty()
                    && val
                        .strip_prefix('-')
                        .unwrap_or(val)
                        .bytes()
                        .all(|b| b.is_ascii_digit());
                if ok {
                    let secs: i64 = val.parse().unwrap_or(if val.starts_with('-') {
                        i64::MIN / 1000
                    } else {
                        i64::MAX / 1000
                    });
                    max_age = Some(if secs <= 0 {
                        i64::MIN
                    } else {
                        now_ms.saturating_add(secs.saturating_mul(1000))
                    });
                }
            }
            "expires" => {
                if let Some(ms) = parse_cookie_date(val) {
                    expires = Some(ms);
                }
            }
            "domain" if !val.is_empty() => {
                cookie.domain = Some(val.trim_start_matches('.').to_ascii_lowercase());
            }
            "path" => {
                cookie.path = val.starts_with('/').then(|| val.to_string());
            }
            "secure" => cookie.secure = true,
            "httponly" => cookie.http_only = true,
            _ => {}
        }
    }
    cookie.expires_ms = max_age.or(expires);
    Some(cookie)
}

/// RFC 6265 §5.1.1 cookie-date → ms since the epoch (UTC).
fn parse_cookie_date(text: &str) -> Option<i64> {
    let mut time: Option<(i64, i64, i64)> = None;
    let mut day: Option<i64> = None;
    let mut month: Option<i64> = None;
    let mut year: Option<i64> = None;
    let is_delim = |c: char| {
        c == '\t'
            || (' '..='/').contains(&c)
            || (';'..='@').contains(&c)
            || ('['..='`').contains(&c)
            || ('{'..='~').contains(&c)
    };
    for token in text.split(is_delim).filter(|t| !t.is_empty()) {
        let digits_prefix = |t: &str, min: usize, max: usize| -> Option<i64> {
            let n = t.bytes().take_while(u8::is_ascii_digit).count();
            (n >= min && n <= max)
                .then(|| t[..n].parse().ok())
                .flatten()
        };
        if time.is_none() {
            let fields: Vec<&str> = token.split(':').collect();
            if fields.len() == 3
                && let (Some(h), Some(m), Some(s)) = (
                    digits_prefix(fields[0], 1, 2),
                    digits_prefix(fields[1], 1, 2),
                    digits_prefix(fields[2], 1, 2),
                )
            {
                time = Some((h, m, s));
                continue;
            }
        }
        if day.is_none()
            && let Some(d) = digits_prefix(token, 1, 2)
        {
            day = Some(d);
            continue;
        }
        if month.is_none()
            && let Some(head) = token.get(..3)
        {
            const MONTHS: [&str; 12] = [
                "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
            ];
            if let Some(i) = MONTHS.iter().position(|m| m.eq_ignore_ascii_case(head)) {
                month = Some(i as i64 + 1);
                continue;
            }
        }
        if year.is_none()
            && let Some(y) = digits_prefix(token, 2, 4)
        {
            year = Some(y);
        }
    }
    let (h, mi, s) = time?;
    let (d, mo, mut y) = (day?, month?, year?);
    if (70..=99).contains(&y) {
        y += 1900;
    } else if (0..=69).contains(&y) {
        y += 2000;
    }
    if !(1..=31).contains(&d) || y < 1601 || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    Some((days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s) * 1000)
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub(super) fn register_cookie(
    ctx: &Ctx<'_>,
    jar: SharedCookieJar,
    location_url: Rc<RefCell<String>>,
    clock: ClockSource,
) -> Result<()> {
    let globals = ctx.globals();
    let (jar_g, url_g, clock_g) = (jar.clone(), location_url.clone(), clock.clone());
    // Only an http(s) document URL reaches the jar: an unbound buffer
    // ("" before `set_location_url`), about:blank, data: and the like read
    // "" and write nothing (the jar's `site_of` says the same — this keeps
    // it explicit at the one place scripts come in).
    globals.set(
        "__mb_cookie_get",
        Func::from(move || -> String {
            let url = url_g.borrow().clone();
            if !is_http_url(&url) {
                return String::new();
            }
            jar_g.borrow_mut().read(&url, clock_g.now_ms() as i64)
        }),
    )?;
    globals.set(
        "__mb_cookie_set",
        Func::from(move |Text(line): Text| {
            let url = location_url.borrow().clone();
            if !is_http_url(&url) {
                return;
            }
            jar.borrow_mut().write(&url, &line, clock.now_ms() as i64);
        }),
    )?;
    ctx.eval::<(), _>(
        r#"
        (function () {
            var get = globalThis.__mb_cookie_get, set = globalThis.__mb_cookie_set;
            delete globalThis.__mb_cookie_get;
            delete globalThis.__mb_cookie_set;
            Object.defineProperty(globalThis.document, 'cookie', {
                get: function () { return get(); },
                set: function (v) { set(String(v)); },
                configurable: true, enumerable: true,
            });
        })();
        "#,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://www.example.test/docs/page.html";

    fn jar_with(lines: &[&str]) -> CookieJar {
        let mut jar = CookieJar::default();
        for line in lines {
            jar.write(PAGE, line, 1_000);
        }
        jar
    }

    #[test]
    fn document_cookie_follows_domain_path_and_order_rules() {
        let mut jar = jar_with(&[
            "a=1",                  // host-only, path /docs
            "b=2; path=/",          // root path
            "c=3; path=/docs/deep", // not visible from /docs/page.html
            "d=4; domain=.www.example.test; path=/docs",
            "e=5; domain=example.test", // not the host: refused (no PSL)
            "a=1b",                     // replaces a, keeps its place
        ]);
        // Longer path first, then creation order.
        assert_eq!(jar.read(PAGE, 2_000), "a=1b; d=4; b=2");
        assert_eq!(
            jar.read("https://www.example.test/docs/deep/x", 2_000),
            "c=3; a=1b; d=4; b=2"
        );
        // No port, http shares non-Secure cookies; a subdomain sees only
        // the Domain= cookie.
        assert_eq!(
            jar.read("http://www.example.test:8080/docs/x", 2_000),
            "a=1b; d=4; b=2"
        );
        assert_eq!(
            jar.read("https://sub.www.example.test/docs/x", 2_000),
            "d=4"
        );
        assert_eq!(jar.read("https://example.test/docs/x", 2_000), "");
    }

    #[test]
    fn document_cookie_ignores_httponly_from_script() {
        let mut jar = jar_with(&["sid=1; HttpOnly", "s=2; Secure", "ok=3"]);
        assert_eq!(jar.read(PAGE, 2_000), "s=2; ok=3");
        // Secure: not read over http, not written from http.
        assert_eq!(jar.read("http://www.example.test/docs/", 2_000), "ok=3");
        jar.write("http://www.example.test/", "t=4; Secure", 2_000);
        assert_eq!(jar.read(PAGE, 2_000), "s=2; ok=3");
        // Opaque origins read "" and can't write.
        jar.write("about:blank", "x=1", 2_000);
        assert_eq!(jar.read("about:blank", 2_000), "");
        assert_eq!(jar.read(PAGE, 2_000), "s=2; ok=3");
    }

    #[test]
    fn a_non_secure_page_cannot_overwrite_or_shadow_a_secure_cookie() {
        // 6265bis §5.6 "leave secure cookies alone".
        let mut jar = CookieJar::default();
        let https = "https://www.example.test/docs/page.html";
        let http = "http://www.example.test/docs/page.html";
        jar.write(https, "a=1; Secure; path=/", 0);
        jar.write(http, "a=2; path=/", 0); // same key: overwrite refused
        jar.write(http, "a=3; path=/docs", 0); // under the Secure path: shadow refused
        jar.write(http, "a=4; max-age=0; path=/", 0); // delete refused
        jar.write(http, "b=5", 0); // another name is fine
        assert_eq!(jar.read(https, 1), "b=5; a=1");
        // A secure page may still replace it.
        jar.write(https, "a=6; Secure; path=/", 0);
        assert_eq!(jar.read(https, 1), "b=5; a=6");
        // An unbound or opaque document never reaches the jar.
        assert!(!is_http_url("") && !is_http_url("about:blank") && is_http_url(http));
    }

    #[test]
    fn expiry_uses_the_engine_clock_and_max_age_beats_expires() {
        let mut jar = CookieJar::default();
        jar.write(
            PAGE,
            "m=1; max-age=10; expires=Thu, 01 Jan 1970 00:00:00 GMT",
            0,
        );
        jar.write(PAGE, "x=2; expires=Wed, 21 Oct 2015 07:28:00 GMT", 0);
        jar.write(PAGE, "f=3; expires=Fri, 01 Jan 2100 00:00:00 GMT", 0);
        assert_eq!(jar.read(PAGE, 9_999), "m=1; x=2; f=3");
        assert_eq!(jar.read(PAGE, 10_000), "x=2; f=3");
        jar.write(PAGE, "f=; max-age=0", 10_000);
        assert_eq!(jar.read(PAGE, 10_001), "x=2");
        assert_eq!(
            parse_cookie_date("Wed, 21 Oct 2015 07:28:00 GMT"),
            Some(1_445_412_480_000)
        );
        // (Code audit 2027-01: the month was cut out by bytes, and the tab was
        // gone.)
        for text in [
            "garbage",
            "화, 01 1월 2030 00:00:00 GMT",
            "01 é월 2030 00:00:00",
        ] {
            assert_eq!(parse_cookie_date(text), None);
        }
    }

    #[test]
    fn limits_drop_oversized_cookies_and_the_oldest_past_180() {
        let mut jar = CookieJar::default();
        jar.write(PAGE, &format!("big={}", "x".repeat(MAX_COOKIE_BYTES)), 0);
        assert_eq!(jar.read(PAGE, 0), "");
        for i in 0..181 {
            jar.write(PAGE, &format!("k{i}=v"), 0);
        }
        let read = jar.read(PAGE, 0);
        assert!(!read.contains("k0=") && read.contains("k1=v") && read.contains("k180=v"));
    }
}
