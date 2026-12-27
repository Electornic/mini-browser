// App-facing document loader and the small set of canned HTML/CSS templates
// the browser falls back to when the network path can't produce a real page
// (load errors, plain-text bodies). Pure functions — no state — so the
// `BrowserState` side stays focused on history/JS lifecycle.

use std::collections::HashMap;

use mb_render::font_system::PageFont;

use crate::{css, fonts, html, net, profile, resource};

// Bundle of everything `load_remote_document` produces. `external_scripts`
// holds external `<script src>` bodies keyed by the raw `src` attribute
// string; `install_document` looks them up by attribute when walking the
// DOM, so no extra URL resolution is needed at execution time. `favicon`
// is the icon for the tab strip when the page exposed `<link rel="icon">`
// and the fetch + decode succeeded (added in Phase 5.9c).
#[derive(Debug)]
pub struct LoadedDocument {
    pub document_html: String,
    /// A non-link base sheet (the plain-text view's); an HTML document's
    /// linked CSS is in `link_sheets`.
    pub stylesheet: String,
    /// `<link rel=stylesheet>` bodies by absolute URL (compat round 5 3c —
    /// kept per link, composed from the live tree after install).
    pub link_sheets: HashMap<String, String>,
    pub images: HashMap<String, resource::LoadedImage>,
    pub font_data: Vec<PageFont>,
    /// The font files asked for (`font_data` holds the ones in use).
    pub font_files: fonts::FontFiles,
    pub external_scripts: HashMap<String, String>,
    pub final_url: net::Url,
    pub favicon: Option<resource::LoadedImage>,
    /// The response's `Content-Language` header, as sent (`:lang()`'s last
    /// fallback — compat round 4 step 4c).
    pub content_language: Option<String>,
    /// The response's `Cross-Origin-Opener-Policy`.
    pub opener_policy: crate::js::OpenerPolicy,
    /// What [`LoadOptions::defer_images`] left for after the first paint.
    pub deferred: Deferred,
}

/// How a navigation loads its subresources.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LoadOptions {
    /// Leave images and the favicon out of the load (compat round 7 4b):
    /// the document lands — sheets, fonts and scripts as always — and the
    /// window fetches them after its first paint (`Deferred`), so a slow
    /// image no longer holds the first frame back. Off for every caller
    /// that observes the page (tests, the agent, the corpus probe): they
    /// see the images in the first frame as before.
    pub defer_images: bool,
    /// The viewport the page will be shown in: an `<img srcset>` with `w`
    /// candidates is fetched for it (the default is the agent's 1280×800).
    pub viewport: crate::css::media::MediaContext,
    /// Leave the document's scripts and favicon unfetched: a frame's
    /// document that won't run them (`state/frames.rs`).
    pub skip_scripts: bool,
    /// Leave its fonts unfetched: a frame's document is drawn with the
    /// page's.
    pub skip_fonts: bool,
    /// Take no font of the machine for an `@font-face` `local()` name: a
    /// browser that draws without the machine's fonts.
    pub skip_local_fonts: bool,
}

/// Subresources a load left for after the first paint.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Deferred {
    pub images: Vec<net::Url>,
    pub favicon: Option<net::Url>,
}

impl Deferred {
    pub fn is_empty(&self) -> bool {
        self.images.is_empty() && self.favicon.is_none()
    }
}

/// The HTTP request behind a navigation. Link clicks and the URL bar are a
/// plain GET; a POST form submission carries its encoded body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl NavigationRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            method: "GET".into(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// `application/x-www-form-urlencoded` POST, the default form encoding.
    pub fn form_post(url: impl Into<String>, encoded_body: String) -> Self {
        Self {
            url: url.into(),
            method: "POST".into(),
            headers: vec![(
                "content-type".into(),
                "application/x-www-form-urlencoded".into(),
            )],
            body: encoded_body.into_bytes(),
        }
    }
}

pub fn load_remote_document(raw_url: &str) -> Result<LoadedDocument, String> {
    load_remote_document_request(&NavigationRequest::get(raw_url))
}

pub fn load_remote_document_request(request: &NavigationRequest) -> Result<LoadedDocument, String> {
    match load_remote_document_guarded(request, &mut |_| true) {
        LoadOutcome::Loaded(result) => *result,
        LoadOutcome::Refused => Err("navigation refused".into()),
    }
}

/// Result of a guarded load: either the page (or a load error to show), or
/// a redirect hop the guard refused — in which case nothing should change.
#[derive(Debug)]
pub enum LoadOutcome {
    // Boxed: a LoadedDocument is large and the Refused arm is empty.
    Loaded(Box<Result<LoadedDocument, String>>),
    Refused,
}

const MAX_REDIRECTS: usize = 10;

/// Load a document, following redirects one hop at a time and asking
/// `allow_hop` before each one. This is what keeps the agent policy gate in
/// charge of redirects: ureq following them internally would let a
/// same-origin link or POST bounce to any origin unseen.
///
/// Hop rules match browsers: 303 always becomes a GET without body, 301/302
/// turn a POST into a GET, 307/308 keep method and body.
pub fn load_remote_document_guarded(
    request: &NavigationRequest,
    allow_hop: &mut dyn FnMut(&NavigationRequest) -> bool,
) -> LoadOutcome {
    load_remote_document_guarded_with(request, LoadOptions::default(), allow_hop)
}

/// [`load_remote_document_guarded`] with [`LoadOptions`].
pub fn load_remote_document_guarded_with(
    request: &NavigationRequest,
    options: LoadOptions,
    allow_hop: &mut dyn FnMut(&NavigationRequest) -> bool,
) -> LoadOutcome {
    load_checking_response(request, options, allow_hop, &mut |_| true)
}

/// [`load_remote_document_guarded_with`], also asking `allow_response`
/// about the final response's headers before anything of its body is read
/// or any subresource fetched (a frame: `X-Frame-Options`,
/// `frame-ancestors`). Refusing either way is [`LoadOutcome::Refused`].
pub(crate) fn load_checking_response(
    request: &NavigationRequest,
    options: LoadOptions,
    allow_hop: &mut dyn FnMut(&NavigationRequest) -> bool,
    allow_response: &mut dyn FnMut(&net::FetchResult) -> bool,
) -> LoadOutcome {
    let mut current = request.clone();
    for _ in 0..=MAX_REDIRECTS {
        let url = match net::Url::parse(&current.url) {
            Ok(url) => url,
            Err(error) => {
                return LoadOutcome::Loaded(Box::new(Err(format!("url error: {error:?}"))));
            }
        };
        let fetched = profile::time_block("navigation::fetch_html", || {
            net::fetch_without_redirects(&url, &current.method, &current.headers, &current.body)
        });
        let fetch_result = match fetched {
            Ok(result) => result,
            Err(error) => {
                return LoadOutcome::Loaded(Box::new(Err(describe_network_error(&error))));
            }
        };
        let status = fetch_result.response.status_code;
        if !matches!(status, 301 | 302 | 303 | 307 | 308) {
            if !allow_response(&fetch_result) {
                return LoadOutcome::Refused;
            }
            let mut fetch_result = fetch_result;
            fetch_result.final_url = keep_fragment(fetch_result.final_url, &url);
            return LoadOutcome::Loaded(Box::new(document_from_response(fetch_result, options)));
        }
        let Some(location) = fetch_result.response.header("location") else {
            return LoadOutcome::Loaded(Box::new(Err(describe_network_error(
                &net::NetworkError::MissingLocationHeader,
            ))));
        };
        let next_url = match url.resolve(location) {
            Ok(next) => keep_fragment(next, &url),
            Err(error) => {
                return LoadOutcome::Loaded(Box::new(Err(describe_network_error(&error))));
            }
        };
        let keeps_body = matches!(status, 307 | 308)
            || (matches!(status, 301 | 302) && current.method != "POST");
        current = if keeps_body {
            NavigationRequest {
                url: next_url.to_string(),
                ..current
            }
        } else {
            NavigationRequest::get(next_url.to_string())
        };
        if !allow_hop(&current) {
            return LoadOutcome::Refused;
        }
    }
    LoadOutcome::Loaded(Box::new(Err(describe_network_error(
        &net::NetworkError::RedirectLimitExceeded,
    ))))
}

/// The fragment never goes over the wire, so a response (or a redirect
/// target) without one keeps the request's (HTML "navigate" / Fetch
/// redirect fragment inheritance). `:target` and the `url:` line read it
/// (compat round 4 step 4b).
fn keep_fragment(url: net::Url, request: &net::Url) -> net::Url {
    if url.path.contains('#') {
        return url;
    }
    let Some((_, fragment)) = request.path.split_once('#') else {
        return url;
    };
    net::Url::parse(&format!("{url}#{fragment}")).unwrap_or(url)
}

fn document_from_response(
    fetch_result: net::FetchResult,
    options: LoadOptions,
) -> Result<LoadedDocument, String> {
    // This function is the app-facing loader. It translates low-level fetch/content-type details
    // into "what document should the browser show?".
    let total = profile::Span::start("navigation::load_remote_document");
    let response = fetch_result.response;
    let final_url = fetch_result.final_url;

    if response.status_code != 200 {
        return Err(describe_network_error(&net::NetworkError::HttpStatus(
            response.status_code,
            response.reason_phrase,
        )));
    }

    let content_language = response.header("content-language").map(str::to_string);
    // (Only where nobody on the way could have put it there, as browsers do.)
    let secure = final_url.scheme == "https"
        || matches!(final_url.host.as_str(), "localhost" | "127.0.0.1" | "[::1]");
    let opener_policy = response
        .header("cross-origin-opener-policy")
        .filter(|_| secure)
        .map(crate::js::OpenerPolicy::parse)
        .unwrap_or_default();
    let content_type = response.header("content-type").unwrap_or("text/html");
    if content_type.starts_with("text/plain") {
        let body = String::from_utf8(response.body)
            .map_err(|_| describe_network_error(&net::NetworkError::InvalidBodyEncoding))?;
        let (document_html, stylesheet) = text_document(&body, &final_url.to_string());
        total.end();
        return Ok(LoadedDocument {
            document_html,
            stylesheet,
            images: HashMap::new(),
            font_data: Vec::new(),
            font_files: fonts::FontFiles::default(),
            external_scripts: HashMap::new(),
            final_url,
            favicon: None,
            content_language,
            opener_policy,
            link_sheets: HashMap::new(),
            deferred: Deferred::default(),
        });
    }

    if !is_html_type(content_type) {
        return Err(format!("unsupported content type {content_type}"));
    }

    let xhtml = is_xhtml_type(content_type);
    let html = String::from_utf8(response.body)
        .map_err(|_| describe_network_error(&net::NetworkError::InvalidBodyEncoding))?;
    let html = if xhtml { xhtml_as_html(&html) } else { html };
    let mut loaded = document_from_html(html, final_url, content_language, options);
    if let Ok(loaded) = &mut loaded {
        loaded.opener_policy = opener_policy;
    }
    total.end();
    loaded
}

/// An HTML document and everything it names: `html` came from `final_url`
/// (or, for an `<iframe srcdoc>`, resolves its URLs against it).
pub(crate) fn document_from_html(
    html: String,
    final_url: net::Url,
    content_language: Option<String>,
    options: LoadOptions,
) -> Result<LoadedDocument, String> {
    let document = profile::time_block("navigation::parse_html", || html::parse(&html))
        .map_err(|error| format!("html parse error {}", error.position))?;
    // Subresources below never fail the navigation — only the document
    // response above can (AGENTS.md "Robustness Rules" 1).
    //
    // Two rounds of parallel fetches (compat round 7 4b — they used to be
    // five in a row: sheets, fonts, images, scripts, favicon): what the
    // document names (sheets, scripts, the favicon), then what the sheets
    // name (fonts, `background-image`s) with the `<img>`s. With
    // `defer_images` the images and the favicon are left to the window.
    let favicon_url =
        resource::favicon_url(&document, &final_url).filter(|_| !options.skip_scripts);
    let script_requests = if options.skip_scripts {
        Vec::new()
    } else {
        resource::script_requests(&document, &final_url)
    };
    let sheet_requests = resource::link_sheet_requests(&document, &final_url);
    let (link_sheets, external_scripts, favicon) = std::thread::scope(|scope| {
        let scripts = scope.spawn(|| {
            profile::time_block("navigation::load_scripts", || {
                resource::fetch_scripts(&script_requests)
            })
        });
        // Favicon failures (no `<link rel="icon">`, broken URL, network
        // 404, unsupported codec) silently fall back to "no icon" — the
        // rest of the page is still useful, mirroring how broken
        // stylesheets and missing images degrade.
        let favicon = (!options.defer_images).then(|| {
            scope.spawn(|| {
                profile::time_block("navigation::load_favicon", || {
                    favicon_url.as_ref().and_then(resource::fetch_favicon)
                })
            })
        });
        let link_sheets = profile::time_block("navigation::load_stylesheets", || {
            resource::fetch_link_sheets(&sheet_requests)
        });
        (
            link_sheets,
            scripts.join().unwrap_or_default(),
            favicon.and_then(|f| f.join().ok().flatten()),
        )
    });
    // `background-image`s come from the sheets as the document loaded them (a
    // dynamic link's are not fetched — 3c), and so do the first fonts.
    let (link_sheets, stylesheets): (Vec<_>, Vec<_>) = link_sheets
        .into_iter()
        .map(|sheet| {
            let parsed = css::parse(&sheet.scoped()).unwrap_or_default();
            (sheet, parsed)
        })
        .unzip();
    let image_urls =
        resource::image_urls_to_load(&document, &stylesheets, &final_url, &options.viewport);
    let link_sheets: Vec<_> = link_sheets.into_iter().zip(stylesheets).collect();
    let ((font_data, font_files), images) = std::thread::scope(|scope| {
        let images = (!options.defer_images).then(|| {
            scope.spawn(|| {
                profile::time_block("navigation::load_images", || {
                    resource::fetch_images(&image_urls)
                })
            })
        });
        let font_data = profile::time_block("navigation::load_fonts", || {
            if options.skip_fonts {
                return Default::default();
            }
            let machine = !options.skip_local_fonts;
            fonts::load_page_fonts(
                &document,
                &link_sheets,
                &final_url,
                &options.viewport,
                machine,
            )
        });
        (
            font_data,
            images.and_then(|i| i.join().ok()).unwrap_or_default(),
        )
    });
    let images = images
        .into_iter()
        .map(|image| (image.url.to_string(), image))
        .collect();
    let deferred = if options.defer_images {
        Deferred {
            images: image_urls,
            favicon: favicon_url,
        }
    } else {
        Deferred::default()
    };
    Ok(LoadedDocument {
        document_html: html,
        stylesheet: String::new(),
        link_sheets: link_sheets
            .into_iter()
            .map(|(sheet, _)| (sheet.url.to_string(), sheet.css))
            .collect(),
        images,
        font_data,
        font_files,
        external_scripts,
        final_url,
        favicon,
        content_language,
        opener_policy: crate::js::OpenerPolicy::default(),
        deferred,
    })
}

/// Content types shown as an HTML document. XHTML goes through the HTML
/// parser — no XML parser here; well-formed XHTML is valid-enough HTML
/// for layout, though XML-only rules (case-sensitive names, CDATA,
/// self-closing `<div/>`) are not honoured. Most of WPT's `css/CSS2` is
/// `.xht` (WPT reftest runner, docs/wpt-reftest.md).
fn is_html_type(content_type: &str) -> bool {
    mime_essence(content_type) == "text/html" || is_xhtml_type(content_type)
}

fn is_xhtml_type(content_type: &str) -> bool {
    mime_essence(content_type) == "application/xhtml+xml"
}

fn mime_essence(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// The one XML rule XHTML pages lean on that the HTML parser gets wrong:
/// `<![CDATA[ … ]]>` sections. XML keeps their text and drops the markers;
/// HTML leaves the markers inside `<style>`/`<script>` (the first CSS rule
/// and the whole script fail to parse) and hides the text elsewhere. So
/// the markers go before parsing. `]]>` cannot appear in XML text outside
/// a CDATA end, so dropping it is safe.
fn xhtml_as_html(source: &str) -> String {
    source.replace("<![CDATA[", "").replace("]]>", "")
}

pub fn describe_network_error(error: &net::NetworkError) -> String {
    match error {
        net::NetworkError::UnsupportedScheme(_) => "unsupported scheme".into(),
        net::NetworkError::InvalidUrl(_) => "invalid url".into(),
        net::NetworkError::Io(_) => "network connection failed".into(),
        net::NetworkError::Tls(_) => "tls connection failed".into(),
        net::NetworkError::InvalidResponse(_) => "invalid server response".into(),
        net::NetworkError::MissingLocationHeader => "redirect missing location".into(),
        net::NetworkError::RedirectLimitExceeded => "too many redirects".into(),
        net::NetworkError::HttpStatus(code, _) => format!("http status {code}"),
        net::NetworkError::InvalidBodyEncoding => "invalid response body encoding".into(),
        net::NetworkError::UnexpectedContentType(content_type) => {
            format!("unsupported content type {content_type}")
        }
    }
}

pub fn describe_resource_error(error: &resource::ResourceError) -> String {
    match error {
        resource::ResourceError::MissingHref => "stylesheet missing href".into(),
        resource::ResourceError::MissingSrc => "image missing src".into(),
        resource::ResourceError::DecodeImage(_) => "image decode failed".into(),
        resource::ResourceError::Network(network_error) => describe_network_error(network_error),
    }
}

/// Whether `html` is one [`error_document`] made.
pub(crate) fn is_error_document(html: &str) -> bool {
    html.trim_start().starts_with(ERROR_ROOT)
}

/// The title and message of the [`error_document`] `html`, if it is one.
pub(crate) fn error_words(html: &str) -> Option<(String, String)> {
    let part = |tag: &str| {
        let (_, rest) = html.split_once(&format!("<{tag}>"))?;
        let (text, _) = rest.split_once(&format!("</{tag}>"))?;
        Some(unescape_html(text))
    };
    is_error_document(html).then(|| part("h1").zip(part("p")))?
}

const ERROR_ROOT: &str = r#"<div id="app" class="error">"#;

pub fn error_document(title: &str, message: &str, target: &str) -> (String, String) {
    // Error pages are rendered with the same browser pipeline as normal documents.
    let escaped_title = escape_html(title);
    let escaped_message = escape_html(message);
    let escaped_target = escape_html(target);

    let detail = if escaped_target.is_empty() {
        String::new()
    } else {
        format!("<p>{escaped_target}</p>")
    };

    let html = format!(
        r#"
        {ERROR_ROOT}
            <h1>{escaped_title}</h1>
            <p>{escaped_message}</p>
            {detail}
        </div>
    "#
    );

    let css = r#"
        #app {
            width: 520px;
            padding-top: 16px;
            padding-left: 12px;
            background-color: #fff3f0;
        }
        h1 { font-size: 24px; margin-bottom: 8px; color: #8a1c1c; }
        p { font-size: 14px; margin-top: 6px; color: #4a2d2d; }
    "#
    .to_string();

    // Trimmed: whitespace around the wrapper would become sibling roots of
    // the fragment, and only the last root is laid out (a blank page).
    (html.trim().to_string(), css)
}

pub fn text_document(body: &str, target: &str) -> (String, String) {
    // `text/plain` is wrapped in a simple HTML shell so the browser can display it without a
    // separate rendering path.
    let escaped_body = escape_html(body);
    let escaped_target = escape_html(target);
    let detail = if escaped_target.is_empty() {
        String::new()
    } else {
        format!("<p>{escaped_target}</p>")
    };

    let html = format!(
        r#"
        <div id="app" class="plain-text">
            <h1>text document</h1>
            {detail}
            <pre>{escaped_body}</pre>
        </div>
    "#
    );

    let css = r#"
        #app {
            width: 680px;
            padding-top: 16px;
            padding-left: 12px;
            background-color: #f7f4ee;
        }
        h1 { font-size: 22px; margin-bottom: 8px; color: #433526; }
        p { font-size: 14px; margin-top: 6px; color: #6b5947; }
        pre {
            margin-top: 10px;
            color: #2f2a24;
        }
    "#
    .to_string();

    // Trimmed: whitespace around the wrapper would become sibling roots of
    // the fragment, and only the last root is laid out (a blank page).
    (html.trim().to_string(), css)
}

pub(crate) fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn unescape_html(value: &str) -> String {
    value
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_page_says_what_it_was_made_with() {
        let (title, message) = ("load failed", r#"no <b>"x"</b> & &lt; it's"#);
        let (html, _) = error_document(title, message, "https://a.test/?a&b");
        let words = error_words(&html);
        assert_eq!(words, Some((title.into(), message.into())));
        assert_eq!(error_words("<h1>load failed</h1><p>no</p>"), None);
    }

    #[test]
    fn describe_network_error_maps_each_variant_to_a_stable_phrase() {
        // The status bar paints these strings directly; user-facing
        // text is part of the public contract. Renaming a variant
        // without updating its phrase would silently degrade the
        // message users see on a failed load.
        assert_eq!(
            describe_network_error(&net::NetworkError::UnsupportedScheme("ftp".into())),
            "unsupported scheme"
        );
        assert_eq!(
            describe_network_error(&net::NetworkError::InvalidUrl("::".into())),
            "invalid url"
        );
        assert_eq!(
            describe_network_error(&net::NetworkError::Io("ECONNREFUSED".into())),
            "network connection failed"
        );
        assert_eq!(
            describe_network_error(&net::NetworkError::Tls("handshake".into())),
            "tls connection failed"
        );
        assert_eq!(
            describe_network_error(&net::NetworkError::InvalidResponse("garbage".into())),
            "invalid server response"
        );
        assert_eq!(
            describe_network_error(&net::NetworkError::MissingLocationHeader),
            "redirect missing location"
        );
        assert_eq!(
            describe_network_error(&net::NetworkError::RedirectLimitExceeded),
            "too many redirects"
        );
        assert_eq!(
            describe_network_error(&net::NetworkError::InvalidBodyEncoding),
            "invalid response body encoding"
        );
    }

    #[test]
    fn describe_network_error_embeds_http_status_code_in_message() {
        // HttpStatus is the only variant whose human phrase has to
        // carry numeric context — without the code, "http status" on
        // its own would tell the user nothing diagnostic. The reason
        // phrase is intentionally dropped: most servers send terse or
        // marketing-flavoured reasons that confuse rather than help.
        assert_eq!(
            describe_network_error(&net::NetworkError::HttpStatus(404, "Not Found".to_string())),
            "http status 404"
        );
        assert_eq!(
            describe_network_error(&net::NetworkError::HttpStatus(500, String::new())),
            "http status 500"
        );
    }

    #[test]
    fn html_and_xhtml_content_types_are_documents() {
        for ok in [
            "text/html",
            "text/html; charset=utf-8",
            "Text/HTML",
            "application/xhtml+xml",
            "application/xhtml+xml; charset=UTF-8",
        ] {
            assert!(is_html_type(ok), "{ok}");
        }
        for not in ["application/pdf", "text/htmlx", "application/xml", ""] {
            assert!(!is_html_type(not), "{not}");
        }
    }

    #[test]
    fn xhtml_cdata_markers_are_dropped() {
        // WPT CSS2 `.xht`: style and script bodies wrapped in CDATA.
        let source =
            "<style><![CDATA[ p { color: green } ]]></style><script><![CDATA[ f(); ]]></script>";
        assert_eq!(
            xhtml_as_html(source),
            "<style> p { color: green } </style><script> f(); </script>"
        );
    }

    #[test]
    fn xhtml_response_loads_as_a_document() {
        // WPT's `.xht` tests are served as `application/xhtml+xml`; they
        // used to become the "unsupported content type" error page.
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();
            let body = "<?xml version=\"1.0\"?><!DOCTYPE html><html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p id=\"x\">xhtml</p></body></html>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/xhtml+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        });
        let loaded =
            load_remote_document(&format!("http://127.0.0.1:{port}/t.xht")).expect("xhtml loads");
        assert!(loaded.document_html.contains("<p id=\"x\">xhtml</p>"));
        server.join().unwrap();
    }

    #[test]
    fn describe_network_error_embeds_unexpected_content_type() {
        // Content-type mismatches happen on every misconfigured server
        // (e.g. `image/jpeg` returned where the link expected HTML);
        // showing the offending value lets the user spot the issue
        // without DevTools.
        assert_eq!(
            describe_network_error(&net::NetworkError::UnexpectedContentType(
                "application/pdf".into()
            )),
            "unsupported content type application/pdf"
        );
    }

    #[test]
    fn describe_resource_error_delegates_network_variant_to_network_describer() {
        // ResourceError wraps NetworkError for fetch failures during
        // sub-resource loads (stylesheets, images, scripts). The
        // resource path therefore inherits the same phrasing as the
        // top-level fetch — anything else would create two divergent
        // glossaries for the same underlying failure.
        let inner = net::NetworkError::HttpStatus(503, "Service Unavailable".into());
        let wrapped = resource::ResourceError::Network(inner);
        assert_eq!(describe_resource_error(&wrapped), "http status 503");
    }

    #[test]
    fn describe_resource_error_maps_local_variants_to_human_strings() {
        assert_eq!(
            describe_resource_error(&resource::ResourceError::MissingHref),
            "stylesheet missing href"
        );
        assert_eq!(
            describe_resource_error(&resource::ResourceError::MissingSrc),
            "image missing src"
        );
        assert_eq!(
            describe_resource_error(&resource::ResourceError::DecodeImage("png".into())),
            "image decode failed"
        );
    }

    #[test]
    fn text_document_escapes_html_special_chars_in_body() {
        // Plain-text bodies routinely contain `<` / `>` / `&` — log
        // files, source code, raw JSON. Without escaping, that text
        // would be parsed as markup and either render as garbage or
        // (worse) execute unintended elements. The wrapper has to
        // neutralise every meta char before injection.
        let (html, _) = text_document("<script>alert(1)</script>", "https://example.com/file.txt");
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("&lt;/script&gt;"));
        assert!(!html.contains("<script>"));
    }

    #[test]
    fn text_document_omits_target_paragraph_when_empty() {
        // An empty target string means the loader couldn't resolve a
        // URL (rare but possible during the bootstrap path). The
        // wrapper must not emit a stray `<p></p>` band — the page
        // would paint an empty highlight strip where the URL ought to be.
        let (html, _) = text_document("hello", "");
        assert!(!html.contains("<p></p>"));
    }

    #[test]
    fn text_document_escapes_target_url_special_chars() {
        // URLs can technically carry `&` (query-string separators), and
        // exotic ones can include `<` / `>` via percent-decoded smuggled
        // values. The display paragraph must escape them so the URL
        // shows as text, not as HTML.
        let (html, _) = text_document("body", "https://example.com/?a=1&b=<x>");
        assert!(html.contains("a=1&amp;b=&lt;x&gt;"));
    }

    #[test]
    fn error_document_escapes_title_and_message() {
        // The error path frequently feeds it back text that came from
        // server responses or untrusted input (e.g. a status line). If
        // the wrapper failed to escape, a crafted server message could
        // inject DOM into the user's error page — a low-impact but
        // real XSS-shaped bug.
        let (html, _) = error_document("<bad>", "value & \"more\"", "javascript:alert('x')");
        assert!(html.contains("&lt;bad&gt;"));
        assert!(html.contains("value &amp; &quot;more&quot;"));
        assert!(html.contains("javascript:alert(&#39;x&#39;)"));
        assert!(!html.contains("<bad>"));
    }

    #[test]
    fn error_document_omits_target_paragraph_when_empty() {
        // Same contract as text_document: no stray `<p></p>` band when
        // there's no target URL to display (the user pressed Enter on
        // an empty address bar).
        let (html, _) = error_document("oops", "details", "");
        assert!(!html.contains("<p></p>"));
    }

    #[test]
    fn canned_documents_parse_to_a_single_root() {
        // `html::parse` of a fragment makes every top-level sibling a root
        // and only the last one is laid out (AGENTS.md "테스트 HTML 과 루트"),
        // so whitespace after the wrapper `<div>` made these pages blank.
        for (html, _) in [
            error_document("load failed", "http status 404", "https://a.test/"),
            text_document("plain body", "https://a.test/a.txt"),
        ] {
            let document = html::parse(&html).expect("canned html parses");
            assert_eq!(document.roots().len(), 1, "{html:?}");
        }
    }
}
