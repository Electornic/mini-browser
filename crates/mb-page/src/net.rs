use std::{sync::OnceLock, time::Duration};

use ureq::{
    Agent, ResponseExt,
    config::Config,
    http::{Method, Request},
};

// The network layer is a thin shim over `ureq`. The toy's higher levels still
// speak in our own `Url` / `HttpResponse` / `FetchResult` shapes, which
// predate the migration; the body of `fetch_with_request` rebuilds an
// `http::Request`, hands it to a process-wide `Agent` (which owns the
// connection pool, TLS, redirect loop, and keep-alive), then folds the
// resulting `http::Response<Body>` back into our shapes.
//
// `Url` and `NetworkError` themselves now live in `mb-dom::url` so the engine
// can reference them without depending on this fetcher; we re-export here so
// existing `crate::net::Url` paths keep resolving.
use mb_dom::resource::ImageAccess;
pub use mb_dom::url::{NetworkError, Url};

mod cache;
pub use cache::{
    SurveyCacheStats, SurveyMiss, SurveyServed, cache_key, survey_cache_key, survey_stats,
};

/// What a request is for. The survey cache records it with each offline
/// miss (`compat_probe`'s `misses.tsv`, compat round 4 P7), so a targeted
/// re-fetch can tell a stylesheet from a page API call or a beacon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RequestKind {
    /// A navigation (the document itself, and each redirect hop).
    Document,
    Css,
    Script,
    Image,
    Font,
    /// `fetch()` from a page script.
    Fetch,
    /// `XMLHttpRequest` from a page script.
    Xhr,
    /// Anything else (`net::fetch` / `http_get` callers).
    Other,
}

impl RequestKind {
    /// The kind's name in survey reports (`misses.tsv`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Css => "css",
            Self::Script => "js",
            Self::Image => "img",
            Self::Font => "font",
            Self::Fetch => "fetch",
            Self::Xhr => "xhr",
            Self::Other => "other",
        }
    }

    /// The kind named by [`RequestKind::as_str`].
    pub fn parse(name: &str) -> Option<Self> {
        [
            Self::Document,
            Self::Css,
            Self::Script,
            Self::Image,
            Self::Font,
            Self::Fetch,
            Self::Xhr,
            Self::Other,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == name)
    }

    /// The `Accept` Chrome sends for this kind of request (compat round 4
    /// K5: some servers pick the response by it — crates.io answers a
    /// document request without an HTML `Accept` with 404). Page scripts
    /// can set their own (`fetch`/XHR headers win). An image request names
    /// only formats `decode_image` reads: an image CDN picks the format by
    /// it, and AVIF (Chrome's first choice) we can't decode — without it
    /// the server falls back to WebP. A document's keeps Chrome's list; no
    /// server picks an HTML page by its image types.
    pub fn default_accept(self) -> &'static str {
        match self {
            Self::Document => {
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8"
            }
            Self::Css => "text/css,*/*;q=0.1",
            Self::Image => "image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8",
            Self::Script | Self::Font | Self::Fetch | Self::Xhr | Self::Other => "*/*",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status_code: u16,
    pub reason_phrase: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header_name, _)| header_name == name)
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchResult {
    pub final_url: Url,
    pub response: HttpResponse,
}

pub fn load_html(url: &Url) -> Result<String, NetworkError> {
    let (document, _) = load_html_document(url)?;
    Ok(document)
}

pub fn load_html_document(url: &Url) -> Result<(String, Url), NetworkError> {
    let fetch_result = fetch(url)?;
    let response = fetch_result.response;

    if response.status_code != 200 {
        return Err(NetworkError::HttpStatus(
            response.status_code,
            response.reason_phrase,
        ));
    }

    if let Some(content_type) = response.header("content-type")
        && !content_type.starts_with("text/html")
    {
        return Err(NetworkError::UnexpectedContentType(
            content_type.to_string(),
        ));
    }

    let document =
        String::from_utf8(response.body).map_err(|_| NetworkError::InvalidBodyEncoding)?;
    Ok((document, fetch_result.final_url))
}

/// A sheet's or a script's text. Bytes that are no UTF-8 (one letter of an
/// old encoding in a comment) are U+FFFD, as in Chrome: the rest of it runs.
fn text_of(body: Vec<u8>) -> String {
    String::from_utf8(body)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

pub fn load_css(url: &Url) -> Result<String, NetworkError> {
    let response = fetch_as(RequestKind::Css, url, "GET", &[], &[])?.response;

    if response.status_code != 200 {
        return Err(NetworkError::HttpStatus(
            response.status_code,
            response.reason_phrase,
        ));
    }

    if let Some(content_type) = response.header("content-type")
        && !content_type.starts_with("text/css")
    {
        return Err(NetworkError::UnexpectedContentType(
            content_type.to_string(),
        ));
    }

    let css = text_of(response.body);
    // A byte order mark isn't part of the text. Left in, it would be the
    // start of the first rule.
    Ok(match css.strip_prefix('\u{feff}') {
        Some(css) => css.to_string(),
        None => css,
    })
}

// Skips the strict Content-Type check that `load_css` does. Real browsers
// happily run scripts served as `text/javascript`, `application/javascript`,
// `application/x-javascript`, or even `text/plain`, and many static hosts
// label JS files inconsistently — enforcing a whitelist here would silently
// break otherwise-working pages.
pub fn load_script(url: &Url) -> Result<String, NetworkError> {
    let response = fetch_as(RequestKind::Script, url, "GET", &[], &[])?.response;

    if response.status_code != 200 {
        return Err(NetworkError::HttpStatus(
            response.status_code,
            response.reason_phrase,
        ));
    }

    Ok(text_of(response.body))
}

/// A module script (compat round 5 3d): like [`load_script`] — same request
/// kind, so the same cache entry — but, as Chrome does for modules only,
/// the response must carry a JavaScript MIME type (HTML "JavaScript MIME
/// type essence match"); anything else (a cached HTML soft-404, a
/// `text/plain` file) is refused, which the page sees as the script's
/// `error`, not a syntax error. Classic scripts stay lenient
/// (`load_script` is not changed).
pub fn load_module_script(url: &Url) -> Result<String, NetworkError> {
    let response = fetch_as(RequestKind::Script, url, "GET", &[], &[])?.response;

    if response.status_code != 200 {
        return Err(NetworkError::HttpStatus(
            response.status_code,
            response.reason_phrase,
        ));
    }

    let content_type = response.header("content-type").unwrap_or("");
    if !is_javascript_mime(content_type) {
        return Err(NetworkError::UnexpectedContentType(
            content_type.to_string(),
        ));
    }

    Ok(text_of(response.body))
}

/// HTML's JavaScript MIME type essences (parameters such as `charset`
/// ignored, ASCII case-insensitive).
pub fn is_javascript_mime(content_type: &str) -> bool {
    let essence = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(
        essence.as_str(),
        "application/ecmascript"
            | "application/javascript"
            | "application/x-ecmascript"
            | "application/x-javascript"
            | "text/ecmascript"
            | "text/javascript"
            | "text/javascript1.0"
            | "text/javascript1.1"
            | "text/javascript1.2"
            | "text/javascript1.3"
            | "text/javascript1.4"
            | "text/javascript1.5"
            | "text/jscript"
            | "text/livescript"
            | "text/x-ecmascript"
            | "text/x-javascript"
    )
}

/// An image's bytes and what its response says about reading them.
pub fn load_image(url: &Url) -> Result<(Vec<u8>, ImageAccess), NetworkError> {
    let FetchResult {
        final_url,
        response,
    } = fetch_as(RequestKind::Image, url, "GET", &[], &[])?;

    if response.status_code != 200 {
        return Err(NetworkError::HttpStatus(
            response.status_code,
            response.reason_phrase,
        ));
    }

    if let Some(content_type) = response.header("content-type")
        && !content_type.starts_with("image/")
    {
        return Err(NetworkError::UnexpectedContentType(
            content_type.to_string(),
        ));
    }

    let access = ImageAccess {
        redirected_to: (final_url != *url).then_some(final_url),
        allow_origin: response
            .header("access-control-allow-origin")
            .map(|v| v.trim().to_string()),
    };
    Ok((response.body, access))
}

pub fn fetch(url: &Url) -> Result<FetchResult, NetworkError> {
    fetch_with_request(url, "GET", &[], &[])
}

/// Generalised fetch that lets callers pick the HTTP method, tack on extra
/// headers, and ship a request body. ureq drives the wire protocol — it
/// chooses HTTP/1.1 framing, manages keep-alive in its agent-wide pool,
/// follows up to ten redirects, and decompresses gzip/deflate transparently.
///
/// `extra_headers` are forwarded verbatim, in order; ureq adds `Host`,
/// `User-Agent`, `Accept`, etc, by default and lets author-supplied
/// duplicates ride alongside. Body bytes are sent as-is (ureq fills in
/// `Content-Length` for non-empty bodies).
///
/// Redirects use ureq's spec-compliant rules: 301/302/303 collapse the
/// method to GET with the body dropped, while 307/308 keep both. (The
/// previous hand-rolled loop preserved the method on every status, which
/// real browsers do not.) The toy's `final_url` mirrors what ureq's
/// `ResponseExt::get_uri` reports after redirects.
pub fn fetch_with_request(
    url: &Url,
    method: &str,
    extra_headers: &[(String, String)],
    body: &[u8],
) -> Result<FetchResult, NetworkError> {
    fetch_as(RequestKind::Other, url, method, extra_headers, body)
}

/// `fetch_with_request` for a request of a known `kind` (redirects
/// followed — every subresource).
pub fn fetch_as(
    kind: RequestKind,
    url: &Url,
    method: &str,
    extra_headers: &[(String, String)],
    body: &[u8],
) -> Result<FetchResult, NetworkError> {
    cached_fetch(kind, true, url, method, extra_headers, body)
}

/// Like `fetch_with_request`, but a 3xx comes back as the response instead
/// of being followed. Navigations use this so every redirect hop can be
/// checked by the agent policy gate before it is fetched — following them
/// inside ureq would let a same-origin URL bounce the agent (and a 307/308
/// POST body) to any origin.
pub fn fetch_without_redirects(
    url: &Url,
    method: &str,
    extra_headers: &[(String, String)],
    body: &[u8],
) -> Result<FetchResult, NetworkError> {
    cached_fetch(
        RequestKind::Document,
        false,
        url,
        method,
        extra_headers,
        body,
    )
}

/// Goes through the `MB_NET_CACHE` record/replay cache when it is set (real
/// site surveys, see `cache.rs`), straight to the wire otherwise.
fn cached_fetch(
    kind: RequestKind,
    follows_redirects: bool,
    url: &Url,
    method: &str,
    extra_headers: &[(String, String)],
    body: &[u8],
) -> Result<FetchResult, NetworkError> {
    let fetch = || wire_fetch(kind, follows_redirects, url, method, extra_headers, body);
    match cache::Cache::from_env() {
        Some(cache) => cache.fetch(kind, (url, method, follows_redirects, body), fetch),
        None => fetch(),
    }
}

/// The network request itself. The `Accept` default rides on the wire
/// request only: it is not part of the cache key (the frozen survey cache
/// stays valid, K5).
fn wire_fetch(
    kind: RequestKind,
    follows_redirects: bool,
    url: &Url,
    method: &str,
    extra_headers: &[(String, String)],
    body: &[u8],
) -> Result<FetchResult, NetworkError> {
    let agent = if follows_redirects {
        agent()
    } else {
        agent_without_redirects()
    };
    let has_accept = extra_headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("accept"));
    if has_accept {
        return fetch_with_agent(agent, url, method, extra_headers, body);
    }
    let mut headers = extra_headers.to_vec();
    headers.push(("accept".to_string(), kind.default_accept().to_string()));
    fetch_with_agent(agent, url, method, &headers, body)
}

/// Survey tooling only (compat round 4 S, `examples/survey_cache.rs`):
/// fetch one GET of `url` as `kind` from the network — the engine's own
/// wire path (`Accept` by kind; a document doesn't follow redirects) —
/// and store it in `MB_NET_CACHE` only when it is a 200, replacing what is
/// there. Returns (status, stored). Errors without `MB_NET_CACHE` or with
/// `MB_NET_CACHE_OFFLINE`.
///
/// Round 6 P1 (docs/compat-round6.md D1·D8): its own agent, not the
/// engine's — the survey's descriptive User-Agent ([`SURVEY_USER_AGENT`],
/// user decision D1 "나") instead of the engine's desktop-Chrome string,
/// and a whole-request time limit ([`SURVEY_TIMEOUT`]) so a server that
/// never answers can't stall the re-fetch run.
///
/// A 429 is retried **once** (D1): after its `Retry-After` (seconds or an
/// HTTP date; 60 s without one), unless that asks for more than
/// [`SURVEY_MAX_RETRY_AFTER`] — then the 429 stands. The wait goes to
/// stderr; the result is the second answer.
pub fn survey_refetch(kind: RequestKind, url: &Url) -> Result<(u16, bool), NetworkError> {
    let cache = cache::Cache::from_env()
        .ok_or_else(|| NetworkError::Io("MB_NET_CACHE is not set".into()))?;
    let mut wait = None;
    let first = cache.refetch(kind, url, || {
        let result = survey_fetch(kind, url, SURVEY_TIMEOUT)?;
        if result.response.status_code == 429 {
            wait = Some(retry_after_delay(
                &result.response.headers,
                std::time::SystemTime::now(),
            ));
        }
        Ok(result)
    })?;
    match wait {
        Some(Some(delay)) => {
            eprintln!(
                "429: retrying once after {}s (Retry-After) {url}",
                delay.as_secs()
            );
            std::thread::sleep(delay);
            cache.refetch(kind, url, || survey_fetch(kind, url, SURVEY_TIMEOUT))
        }
        Some(None) => {
            eprintln!("429: Retry-After over {SURVEY_MAX_RETRY_AFTER:?} — not retried {url}");
            Ok(first)
        }
        None => Ok(first),
    }
}

/// The longest `Retry-After` the survey waits for before its one retry.
pub const SURVEY_MAX_RETRY_AFTER: Duration = Duration::from_secs(120);

/// How long a 429 asks to wait (D1): `Retry-After` as delta-seconds or an
/// IMF-fixdate (`Sun, 06 Nov 1994 08:49:37 GMT`), 60 s when absent or
/// unreadable; `None` past [`SURVEY_MAX_RETRY_AFTER`].
fn retry_after_delay(headers: &[(String, String)], now: std::time::SystemTime) -> Option<Duration> {
    let value = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
        .map(|(_, value)| value.trim());
    let delay = match value {
        Some(v) if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => {
            Duration::from_secs(v.parse().unwrap_or(u64::MAX))
        }
        Some(v) => match http_date_seconds(v) {
            Some(at) => {
                let now = now
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                Duration::from_secs(at.saturating_sub(now))
            }
            None => Duration::from_secs(60),
        },
        None => Duration::from_secs(60),
    };
    (delay <= SURVEY_MAX_RETRY_AFTER).then_some(delay)
}

/// Seconds since the Unix epoch of an IMF-fixdate.
fn http_date_seconds(text: &str) -> Option<u64> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    let [_, day, month, year, time, "GMT"] = parts.as_slice() else {
        return None;
    };
    let day: u64 = day.parse().ok()?;
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|m| m == month)? as u64
        + 1;
    let year: u64 = year.parse().ok()?;
    let hms: Vec<u64> = time
        .split(':')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let [h, m, s] = hms.as_slice() else {
        return None;
    };
    if year < 1970 || !(1..=31).contains(&day) || *h > 23 || *m > 59 || *s > 60 {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm), March-based.
    let (y, mo) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let era = y / 400;
    let yoe = y - era * 400;
    let doy = (153 * mo + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + m * 60 + s)
}

/// What the survey re-fetch tells the sites it visits (D1 "나": the public
/// repository's address as the contact, no email). The engine's own
/// requests keep [`build_agent`]'s string.
pub const SURVEY_USER_AGENT: &str =
    "MiniBrowserCompatSurvey/6 (+https://github.com/Electornic/mini-browser)";

/// The survey re-fetch's whole-request limit (connect, redirects, body).
pub const SURVEY_TIMEOUT: Duration = Duration::from_secs(30);

/// One survey GET on a fresh agent (a re-fetch run is one request per
/// process — nothing to pool): the engine's wire shape (`Accept` by kind,
/// a document doesn't follow redirects), the survey UA, `timeout`.
fn survey_fetch(
    kind: RequestKind,
    url: &Url,
    timeout: Duration,
) -> Result<FetchResult, NetworkError> {
    let max_redirects = if kind == RequestKind::Document { 0 } else { 10 };
    let agent: Agent = Config::builder()
        .user_agent(SURVEY_USER_AGENT)
        .max_redirects(max_redirects)
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .build()
        .into();
    let headers = [("accept".to_string(), kind.default_accept().to_string())];
    fetch_with_agent(&agent, url, "GET", &headers, &[])
}

fn fetch_with_agent(
    agent: &Agent,
    url: &Url,
    method: &str,
    extra_headers: &[(String, String)],
    body: &[u8],
) -> Result<FetchResult, NetworkError> {
    let url_str = url.to_string();
    let parsed_method = Method::from_bytes(method.as_bytes())
        .map_err(|error| NetworkError::InvalidUrl(format!("invalid http method: {error}")))?;

    let mut request_builder = Request::builder()
        .method(parsed_method)
        .uri(url_str.as_str());
    for (name, value) in extra_headers {
        request_builder = request_builder.header(name.as_str(), value.as_str());
    }
    let request = request_builder
        .body(body.to_vec())
        .map_err(|error| NetworkError::InvalidUrl(error.to_string()))?;

    let mut response = agent.run(request).map_err(map_ureq_error)?;

    let status = response.status();
    let status_code = status.as_u16();
    let reason_phrase = status.canonical_reason().unwrap_or("").to_string();

    // ureq returns `&Uri` for the final URL after any redirects; we round-trip
    // it back through our `Url::parse` so callers keep getting our flat shape.
    let final_url = Url::parse(&response.get_uri().to_string())?;

    let headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_ascii_lowercase(),
                header_text(name.as_str(), value.as_bytes()),
            )
        })
        .collect();

    // The original implementation had no body cap. ureq's default is 10 MB,
    // which would chop pages with embedded fonts/images; bump to 50 MB so the
    // toy can still load the kinds of resources the rest of the pipeline
    // expects to handle.
    let body = response
        .body_mut()
        .with_config()
        .limit(50 * 1024 * 1024)
        .read_to_vec()
        .map_err(|error| NetworkError::Io(error.to_string()))?;

    Ok(FetchResult {
        final_url,
        response: HttpResponse {
            status_code,
            reason_phrase,
            headers,
            body,
        },
    })
}

/// A header's value as Chrome reads it: one character a byte, but a
/// `Location` is an address, whose bytes past ASCII (a server that writes
/// Korean into it as it is) are percent-encoded.
fn header_text(name: &str, value: &[u8]) -> String {
    let address = name.eq_ignore_ascii_case("location");
    let mut text = String::with_capacity(value.len());
    for &byte in value {
        if byte.is_ascii() || !address {
            text.push(char::from(byte));
        } else {
            text.push_str(&format!("%{byte:02X}"));
        }
    }
    text
}

pub fn http_get(url: &Url) -> Result<HttpResponse, NetworkError> {
    Ok(fetch_with_request(url, "GET", &[], &[])?.response)
}

// Process-wide ureq agent. Keeps connection pooling, redirect bookkeeping,
// and TLS state in one place so resource fan-out (stylesheets / images /
// fonts) reuses sockets across same-host fetches just like the previous
// hand-rolled `ConnectionPool` did.
fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| build_agent(10))
}

fn agent_without_redirects() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| build_agent(0))
}

/// The engine's request limits (compat round 6 D11): dynamic scripts, CSS
/// and modules are fetched while a page script waits, so a server that
/// never answers would freeze a live session. Past a limit the request
/// fails like any network error ([`is_timeout`] tells them apart).
pub const ENGINE_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const ENGINE_TOTAL_TIMEOUT: Duration = Duration::from_secs(30);

/// Whether `error` is the engine giving up on a slow request.
pub fn is_timeout(error: &NetworkError) -> bool {
    matches!(error, NetworkError::Io(message) if message.starts_with(TIMEOUT_PREFIX))
}

const TIMEOUT_PREFIX: &str = "timed out";

fn build_agent(max_redirects: u32) -> Agent {
    Config::builder()
        .timeout_connect(Some(ENGINE_CONNECT_TIMEOUT))
        .timeout_global(Some(ENGINE_TOTAL_TIMEOUT))
        // Identify as a stock desktop Chrome on macOS. Some sites
        // (Coupang, Naver subdomains, Cloudflare-fronted endpoints)
        // 403 anything that doesn't look like a known browser; using
        // a generic mini-browser/0.1 string trips that filter. The
        // exact Chrome major version drifts in the wild — pin to a
        // recent stable so the string stays plausible without
        // chasing the upstream every release.
        .user_agent(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
                 AppleWebKit/537.36 (KHTML, like Gecko) \
                 Chrome/126.0.0.0 Safari/537.36",
        )
        .max_redirects(max_redirects)
        // 4xx/5xx must surface as a Response (not an Error) so the high
        // level loaders can read the body / headers and turn the status
        // into our own `NetworkError::HttpStatus`.
        .http_status_as_error(false)
        .build()
        .into()
}

// Maps `ureq::Error` to the toy's pre-existing `NetworkError` variants. The
// concrete ureq variant set is large and version-volatile, so we lean on the
// stringified message and only special-case the cases the rest of the code
// distinguishes (`RedirectLimitExceeded`, `MissingLocationHeader`).
fn map_ureq_error(error: ureq::Error) -> NetworkError {
    if let ureq::Error::Timeout(which) = &error {
        return NetworkError::Io(format!("{TIMEOUT_PREFIX} ({which})"));
    }
    let message = error.to_string();
    let lower = message.to_ascii_lowercase();
    if lower.contains("too many redirects") {
        NetworkError::RedirectLimitExceeded
    } else if lower.contains("missing a location header") || lower.contains("missing location") {
        NetworkError::MissingLocationHeader
    } else {
        NetworkError::Io(message)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn retry_after_reads_seconds_and_http_dates_and_caps_the_wait() {
        use std::time::{Duration, UNIX_EPOCH};
        let now = UNIX_EPOCH + Duration::from_secs(784_111_717); // Sun, 06 Nov 1994 08:48:37 GMT
        let h = |v: &str| vec![("Retry-After".to_string(), v.to_string())];
        assert_eq!(
            super::retry_after_delay(&h("5"), now),
            Some(Duration::from_secs(5))
        );
        assert_eq!(
            super::retry_after_delay(&[], now),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            super::retry_after_delay(&h("Sun, 06 Nov 1994 08:49:37 GMT"), now),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            super::retry_after_delay(&h("soon"), now),
            Some(Duration::from_secs(60))
        );
        assert_eq!(super::retry_after_delay(&h("121"), now), None);
        assert_eq!(
            super::retry_after_delay(&h("99999999999999999999"), now),
            None
        );
        assert_eq!(
            super::http_date_seconds("Thu, 26 Nov 2026 14:37:06 GMT"),
            Some(1_795_703_826)
        );
    }

    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    use super::{
        NetworkError, RequestKind, SURVEY_USER_AGENT, Url, fetch, fetch_as,
        fetch_without_redirects, http_get, load_css, load_html, load_html_document, load_image,
        load_script, survey_fetch,
    };

    #[test]
    fn an_engine_timeout_is_a_network_error_the_loaders_can_tell_apart() {
        // Compat round 6 D11: connect 10 s, total 30 s.
        let timed_out = super::map_ureq_error(ureq::Error::Timeout(ureq::Timeout::Global));
        assert!(super::is_timeout(&timed_out), "{timed_out:?}");
        assert!(!super::is_timeout(&NetworkError::Io(
            "connection refused".into()
        )));
        assert_eq!(super::ENGINE_CONNECT_TIMEOUT.as_secs(), 10);
        assert_eq!(super::ENGINE_TOTAL_TIMEOUT.as_secs(), 30);
    }

    #[test]
    fn survey_fetch_sends_the_survey_user_agent_and_the_kind_accept() {
        // Round 6 P1 / D1: the re-fetch says what it is; the engine's own
        // requests keep the desktop-Chrome string.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0; 4096];
            let read = stream.read(&mut buffer).unwrap();
            let text = String::from_utf8_lossy(&buffer[..read]).into_owned();
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .unwrap();
            text.to_ascii_lowercase()
        });
        let url = Url::parse(&format!("http://127.0.0.1:{port}/a.js")).unwrap();
        let result =
            survey_fetch(RequestKind::Script, &url, std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(result.response.status_code, 200);
        let request = server.join().unwrap();
        let ua = format!("user-agent: {}", SURVEY_USER_AGENT.to_ascii_lowercase());
        assert!(request.lines().any(|l| l == ua), "{request}");
        assert!(!request.contains("chrome/"), "{request}");
        assert!(
            request.lines().any(|l| l.starts_with("accept: ")),
            "{request}"
        );
    }

    #[test]
    fn survey_fetch_gives_up_on_a_server_that_never_answers() {
        // Round 6 P1: accepts the connection, reads, never answers — the
        // whole-request limit ends it (the real limit is 30 s; 1 s here).
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0; 4096];
            let _ = stream.read(&mut buffer);
            thread::sleep(std::time::Duration::from_secs(2));
        });
        let url = Url::parse(&format!("http://127.0.0.1:{port}/slow")).unwrap();
        let started = std::time::Instant::now();
        let result = survey_fetch(
            RequestKind::Document,
            &url,
            std::time::Duration::from_secs(1),
        );
        assert!(result.is_err(), "{result:?}");
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
        server.join().unwrap();
    }

    /// Serves one request with `content_type` and returns the request's
    /// `accept` header lines (ureq sends names lower-cased).
    fn accept_lines_of(content_type: &'static str, request: impl FnOnce(Url)) -> Vec<String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0; 4096];
            let read = stream.read(&mut buffer).unwrap();
            let text = String::from_utf8_lossy(&buffer[..read]).into_owned();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
            );
            stream.write_all(response.as_bytes()).unwrap();
            text
        });
        request(Url::parse(&format!("http://127.0.0.1:{port}/r")).unwrap());
        let text = server.join().unwrap();
        text.lines()
            .filter(|line| line.to_ascii_lowercase().starts_with("accept:"))
            .map(|line| line.to_ascii_lowercase())
            .collect()
    }

    #[test]
    fn document_requests_send_an_html_accept_header() {
        // compat round 4 K5: crates.io answers a request without an HTML
        // `Accept` with 404 and an empty body.
        let lines = accept_lines_of("text/html", |url| {
            fetch_without_redirects(&url, "GET", &[], &[]).unwrap();
        });
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].starts_with("accept: text/html,application/xhtml+xml"),
            "{lines:?}"
        );
    }

    #[test]
    fn subresource_requests_send_a_kind_specific_accept() {
        let css = accept_lines_of("text/css", |url| {
            load_css(&url).unwrap();
        });
        assert_eq!(css, ["accept: text/css,*/*;q=0.1"]);
        let image = accept_lines_of("image/png", |url| {
            let _ = load_image(&url);
        });
        assert_eq!(image.len(), 1, "{image:?}");
        assert!(image[0].starts_with("accept: image/webp,"), "{image:?}");
        assert!(!image[0].contains("avif"), "not decoded: {image:?}");
        let script = accept_lines_of("text/javascript", |url| {
            load_script(&url).unwrap();
        });
        assert_eq!(script, ["accept: */*"]);
    }

    #[test]
    fn a_page_supplied_accept_is_sent_alone() {
        // fetch()/XHR may set their own `Accept`: it replaces the default.
        let lines = accept_lines_of("application/json", |url| {
            let headers = [("Accept".to_string(), "application/json".to_string())];
            fetch_as(RequestKind::Fetch, &url, "GET", &headers, &[]).unwrap();
        });
        assert_eq!(lines, ["accept: application/json"]);
    }

    #[test]
    fn parses_default_http_port_and_root_path() {
        let url = Url::parse("http://example.com").unwrap();

        assert_eq!(url.scheme, "http");
        assert_eq!(url.host, "example.com");
        assert_eq!(url.port, 80);
        assert_eq!(url.path, "/");
    }

    #[test]
    fn parses_default_https_port_and_root_path() {
        let url = Url::parse("https://example.com").unwrap();

        assert_eq!(url.scheme, "https");
        assert_eq!(url.host, "example.com");
        assert_eq!(url.port, 443);
        assert_eq!(url.path, "/");
    }

    #[test]
    fn parses_explicit_port_and_path() {
        let url = Url::parse("http://localhost:8080/index.html").unwrap();

        assert_eq!(url.host, "localhost");
        assert_eq!(url.port, 8080);
        assert_eq!(url.path, "/index.html");
    }

    #[test]
    fn rejects_non_http_scheme() {
        let error = Url::parse("ftp://example.com").unwrap_err();

        assert_eq!(error, NetworkError::UnsupportedScheme("ftp".into()));
    }

    #[test]
    fn resolves_relative_paths_against_base_url() {
        let base = Url::parse("http://example.com/articles/intro/index.html").unwrap();

        assert_eq!(
            base.resolve("../styles/site.css").unwrap(),
            Url {
                scheme: "http".into(),
                host: "example.com".into(),
                port: 80,
                path: "/articles/styles/site.css".into(),
            }
        );
        assert_eq!(
            base.resolve("/reset.css").unwrap(),
            Url {
                scheme: "http".into(),
                host: "example.com".into(),
                port: 80,
                path: "/reset.css".into(),
            }
        );
    }

    #[test]
    fn display_omits_default_https_port() {
        let url = Url::parse("https://example.com/secure").unwrap();
        assert_eq!(url.to_string(), "https://example.com/secure");

        let custom = Url::parse("https://example.com:8443/secure").unwrap();
        assert_eq!(custom.to_string(), "https://example.com:8443/secure");
    }

    #[test]
    fn downloads_html_body_from_local_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let bytes_read = stream.read(&mut request).unwrap();
            let request_text = String::from_utf8_lossy(&request[..bytes_read]);
            assert!(request_text.starts_with("GET / HTTP/1.1"));

            let body = "<html><body>Hello</body></html>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let url = Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        let html = load_html(&url).unwrap();

        server.join().unwrap();
        assert_eq!(html, "<html><body>Hello</body></html>");
    }

    /// Answer one request with `head` (after the status line) and `body`.
    fn answer_once(status: &str, head: &[u8], body: &[u8]) -> Url {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let length = format!(
            "\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let status = format!("HTTP/1.1 {status}\r\n");
        let answer = [status.as_bytes(), head, length.as_bytes(), body].concat();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            stream.write_all(&answer).unwrap();
        });
        Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap()
    }

    #[test]
    fn an_address_in_a_header_may_have_any_bytes() {
        let head = ["Location: /검색?q=a".as_bytes(), b"\r\nX-Name: \xe9t\xe9"].concat();
        let url = answer_once("302 Found", &head, b"");
        let response = fetch_without_redirects(&url, "GET", &[], &[])
            .unwrap()
            .response;
        assert_eq!(response.header("location"), Some("/%EA%B2%80%EC%83%89?q=a"));
        assert_eq!(response.header("x-name"), Some("été"));
    }

    #[test]
    fn a_sheet_or_a_script_with_bytes_of_another_encoding_is_read() {
        let css = b"/* \xb0\xa1 */ a { color: red }";
        let url = answer_once("200 OK", b"Content-Type: text/css", css);
        assert!(load_css(&url).unwrap().ends_with("*/ a { color: red }"));
        let js = b"// \xb0\xa1\nrun()";
        let url = answer_once("200 OK", b"Content-Type: text/javascript", js);
        assert!(load_script(&url).unwrap().ends_with("\nrun()"));
        let url = answer_once("200 OK", b"Content-Type: text/javascript", js);
        assert!(
            super::load_module_script(&url)
                .unwrap()
                .ends_with("\nrun()")
        );
    }

    #[test]
    fn follows_redirect_and_returns_final_url() {
        let first = TcpListener::bind("127.0.0.1:0").unwrap();
        let second = TcpListener::bind("127.0.0.1:0").unwrap();
        let first_port = first.local_addr().unwrap().port();
        let second_port = second.local_addr().unwrap().port();

        let redirect_server = thread::spawn(move || {
            let (mut stream, _) = first.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();

            let response = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{second_port}/final.html\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let target_server = thread::spawn(move || {
            let (mut stream, _) = second.accept().unwrap();
            let mut request = [0; 1024];
            let bytes_read = stream.read(&mut request).unwrap();
            let request_text = String::from_utf8_lossy(&request[..bytes_read]);
            assert!(request_text.starts_with("GET /final.html HTTP/1.1"));

            let body = "<html>done</html>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let result =
            fetch(&Url::parse(&format!("http://127.0.0.1:{first_port}/start")).unwrap()).unwrap();

        redirect_server.join().unwrap();
        target_server.join().unwrap();
        assert_eq!(
            result.final_url,
            Url::parse(&format!("http://127.0.0.1:{second_port}/final.html")).unwrap()
        );
        assert_eq!(result.response.body, b"<html>done</html>");
    }

    #[test]
    fn html_loader_reports_final_redirect_url() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            for request_index in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 1024];
                let bytes_read = stream.read(&mut request).unwrap();
                let request_text = String::from_utf8_lossy(&request[..bytes_read]);

                if request_index == 0 {
                    assert!(request_text.starts_with("GET /start HTTP/1.1"));
                    let response = "HTTP/1.1 301 Moved Permanently\r\nLocation: /final.html\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    stream.write_all(response.as_bytes()).unwrap();
                } else {
                    assert!(request_text.starts_with("GET /final.html HTTP/1.1"));
                    let body = "<html>final</html>";
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(response.as_bytes()).unwrap();
                }
            }
        });

        let url = Url::parse(&format!("http://127.0.0.1:{port}/start")).unwrap();
        let (html, final_url) = load_html_document(&url).unwrap();

        server.join().unwrap();
        assert_eq!(html, "<html>final</html>");
        assert_eq!(
            final_url,
            Url::parse(&format!("http://127.0.0.1:{port}/final.html")).unwrap()
        );
    }

    #[test]
    fn errors_when_redirect_has_no_location() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();

            let response = "HTTP/1.1 302 Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            stream.write_all(response.as_bytes()).unwrap();
        });

        let error = fetch(&Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap()).unwrap_err();

        server.join().unwrap();
        assert_eq!(error, NetworkError::MissingLocationHeader);
    }

    #[test]
    fn returns_response_headers_and_status() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();

            let body = "missing";
            let response = format!(
                "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let url = Url::parse(&format!("http://127.0.0.1:{port}/missing")).unwrap();
        let response = http_get(&url).unwrap();

        server.join().unwrap();
        assert_eq!(response.status_code, 404);
        assert_eq!(response.reason_phrase, "Not Found");
        assert_eq!(response.body, b"missing");
    }

    #[test]
    fn downloads_css_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();

            let body = "body { margin-top: 8px; }";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/css\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });

        let url = Url::parse(&format!("http://127.0.0.1:{port}/styles.css")).unwrap();
        let css = load_css(&url).unwrap();

        server.join().unwrap();
        assert_eq!(css, "body { margin-top: 8px; }");
    }

    #[test]
    fn downloads_image_bytes() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();

            let png: &[u8] = &[
                0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
                0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
                0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
                0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99,
                0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
            ];
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                png.len()
            );
            stream.write_all(header.as_bytes()).unwrap();
            stream.write_all(png).unwrap();
        });

        let url = Url::parse(&format!("http://127.0.0.1:{port}/pixel.png")).unwrap();
        let (bytes, _) = load_image(&url).unwrap();

        server.join().unwrap();
        assert!(!bytes.is_empty());
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn decodes_chunked_response_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();

            // "Wikipedia in\r\n\r\nchunks." spread over two chunks plus terminator.
            let response = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n";
            stream.write_all(response.as_bytes()).unwrap();
        });

        let url = Url::parse(&format!("http://127.0.0.1:{port}/chunked")).unwrap();
        let response = http_get(&url).unwrap();

        server.join().unwrap();
        assert_eq!(response.body, b"Wikipedia");
    }

    #[test]
    fn reuses_pooled_connection_for_same_host() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        // Server accepts ONE connection and serves TWO requests over it. If our
        // client opens a second TCP connection instead of reusing the pooled
        // one, accept() never returns and the test hangs.
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            for index in 0..2 {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap();
                assert!(n > 0, "request {index} read 0 bytes");
                let body = format!("payload-{index}");
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).unwrap();
            }
        });

        let url = Url::parse(&format!("http://127.0.0.1:{port}/x")).unwrap();
        let first = http_get(&url).unwrap();
        let second = http_get(&url).unwrap();

        server.join().unwrap();
        assert_eq!(first.body, b"payload-0");
        assert_eq!(second.body, b"payload-1");
    }
}
