use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use mb_render::font_system::PageFont;
use mb_style::css::{FontFace, parse_font_face};

use crate::{
    css::{self, media::MediaContext},
    dom::{Document, NodeId, NodeType},
    net::{self, Url},
};

// Resource loading stays separate from HTML parsing so the app can decide when
// to fetch extras. `LoadedImage` + `decode_image` + `ResourceError` now live
// in `mb-dom::resource` so the engine can paint images without depending on
// this fetcher; we re-export here so `crate::resource::LoadedImage` paths
// keep resolving.
pub use mb_dom::resource::{LoadedImage, ResourceError, decode_image};

// Subresource loaders return plain collections, never `Result`: one bad
// link, src or response skips that resource only and must not fail the
// navigation (AGENTS.md "Robustness Rules" 1). Keep it that way — a `?`
// here would bring back the blank-page bug.
pub fn load_stylesheets(document: &Document, base_url: &Url) -> Vec<String> {
    load_link_sheets(document, base_url)
        .iter()
        .map(LinkSheet::scoped)
        .collect()
}

/// One fetched `<link rel=stylesheet>` (compat round 5 3c — sheets are
/// kept per link and composed from the live tree after install).
#[derive(Debug, Clone)]
pub struct LinkSheet {
    pub url: Url,
    pub media: Option<String>,
    pub css: String,
}

impl LinkSheet {
    /// The body wrapped in `@media` by the link's `media` as loaded
    /// (`css::media::scope_sheet` — compat round 3 2.1).
    pub fn scoped(&self) -> String {
        css::media::scope_sheet(&self.css, self.media.as_deref()).into_owned()
    }
}

/// Every `<link rel=stylesheet>` body, document order. Fetched in parallel;
/// per-resource failures are silently dropped so one broken link does not
/// kill the whole page.
pub fn load_link_sheets(document: &Document, base_url: &Url) -> Vec<LinkSheet> {
    fetch_link_sheets(&link_sheet_requests(document, base_url))
}

/// What [`load_link_sheets`] fetches: each link's URL and `media`.
pub fn link_sheet_requests(document: &Document, base_url: &Url) -> Vec<(Url, Option<String>)> {
    stylesheet_links(document, base_url)
}

/// Fetch [`link_sheet_requests`] in parallel (off the document — it isn't
/// `Sync`).
pub fn fetch_link_sheets(links: &[(Url, Option<String>)]) -> Vec<LinkSheet> {
    parallel_fetch(links, |(url, media)| {
        let css = net::load_css(url).ok()?;
        Some(LinkSheet {
            url: url.clone(),
            media: media.clone(),
            css,
        })
    })
}

// Fetches every `<script src="…">` body referenced by `document` in parallel
// and returns a map from the raw `src` attribute string to the JS body. The
// caller (install_document) walks the DOM in document order and looks up each
// `<script>` element by its `src` attribute, which matches what's stored as
// the key — so no further URL resolution is needed at execution time.
//
// Per-script failures are dropped (the entry is simply absent from the map),
// mirroring how `load_stylesheets` and `load_images` degrade.
pub fn load_scripts(document: &Document, base_url: &Url) -> HashMap<String, String> {
    fetch_scripts(&script_requests(document, base_url))
}

/// What [`load_scripts`] fetches: `(raw src, URL, is a module)` per
/// external script, document order.
pub fn script_requests(document: &Document, base_url: &Url) -> Vec<(String, Url, bool)> {
    let mut pairs = Vec::new();
    for &root in document.roots() {
        collect_script_src_pairs(document, root, base_url, &mut pairs);
    }
    pairs
}

/// [`script_requests`] for the subtrees of `roots` only — what
/// `document.write` put in (10th survey A6).
pub fn script_requests_under(
    document: &Document,
    roots: &[NodeId],
    base_url: &Url,
) -> Vec<(String, Url, bool)> {
    let mut pairs = Vec::new();
    for &root in roots {
        collect_script_src_pairs(document, root, base_url, &mut pairs);
    }
    pairs
}

/// Fetch [`script_requests`] in parallel; the map is keyed by raw `src`.
pub fn fetch_scripts(pairs: &[(String, Url, bool)]) -> HashMap<String, String> {
    if pairs.is_empty() {
        return HashMap::new();
    }
    // Custom scoped-thread fan-out (rather than reusing `parallel_fetch`)
    // because we need to keep the raw `src` key paired with its fetched body
    // — `parallel_fetch` only carries forward `T` values and would lose that
    // mapping on per-URL failures.
    let fetched: Vec<(String, String)> = std::thread::scope(|scope| {
        let handles: Vec<_> = pairs
            .iter()
            .map(|(raw_src, url, module)| {
                scope.spawn(move || {
                    // A module entry (round 5 3d) must be JavaScript by
                    // MIME, as the module loader checks for the rest of
                    // its graph; a refused one is simply not here, which
                    // the document sees as its `error`.
                    let body = if *module {
                        net::load_module_script(url)
                    } else {
                        net::load_script(url)
                    };
                    body.ok().map(|body| (raw_src.clone(), body))
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok().flatten())
            .collect()
    });
    fetched.into_iter().collect()
}

pub fn load_images(
    document: &Document,
    stylesheets: &[String],
    base_url: &Url,
) -> Vec<LoadedImage> {
    fetch_images(&image_urls_to_load(
        document,
        stylesheets,
        base_url,
        &MediaContext::default(),
    ))
}

/// The images a document needs (`<img>` and matching `background-image` /
/// `mask-image` rules), deduplicated, in fetch order — what
/// [`load_images`] fetches; apart so a window can fetch them after the
/// first paint (compat round 7 4b). `viewport` picks an `<img srcset>`
/// candidate, as the view will.
pub fn image_urls_to_load(
    document: &Document,
    stylesheets: &[String],
    base_url: &Url,
    viewport: &MediaContext,
) -> Vec<Url> {
    let mut urls = image_urls(document, base_url, viewport);
    urls.extend(stylesheet_image_urls(document, stylesheets, base_url));
    // De-dupe by stringified URL — the same asset is often referenced from
    // both an `<img>` tag and a CSS rule, and fetching twice is a waste.
    let mut seen = std::collections::HashSet::new();
    urls.retain(|url| seen.insert(url.to_string()));
    urls
}

/// Fetch and decode `urls` in parallel; failures drop, order is kept.
pub fn fetch_images(urls: &[Url]) -> Vec<LoadedImage> {
    // Same parallel pattern as stylesheets: failures drop, order is preserved.
    parallel_fetch(urls, load_image)
}

/// The favicon at `url` (see [`load_favicon`]).
pub fn fetch_favicon(url: &Url) -> Option<LoadedImage> {
    load_image(url)
}

/// Fetch and decode the image at `url`.
pub(crate) fn load_image(url: &Url) -> Option<LoadedImage> {
    let (bytes, access) = net::load_image(url).ok()?;
    let image = decode_image(url.clone(), &bytes).ok()?;
    Some(LoadedImage { access, ..image })
}

// Parses every stylesheet body looking for `background-image: url(...)`
// declarations and resolves each value against `base_url`. Bad URLs and
// unparseable stylesheets are silently skipped; the rest of the page still
// loads, mirroring how broken stylesheet links are tolerated upstream.
fn stylesheet_image_urls(document: &Document, stylesheets: &[String], base_url: &Url) -> Vec<Url> {
    let mut urls = Vec::new();
    for css in stylesheets {
        let Ok(parsed) = crate::css::parse(css) else {
            continue;
        };
        // A rule only pseudo-elements can match is never painted (no
        // generated content): don't fetch its images.
        for rule in parsed
            .rules
            .iter()
            .filter(|r| r.selectors.can_match_elements())
        {
            // Whether the rule matches an element now, asked once.
            let mut matched = None;
            for decl in &rule.declarations {
                let crate::css::Value::ImageUrl(raw) = &decl.value else {
                    continue;
                };
                // `mask-image` (compat round 7 3f) only for a rule that
                // matches: icon sets declare a mask per icon (enwiki ~150,
                // a handful used), unlike backgrounds. A `data:` mask isn't
                // fetched (paint decodes it).
                let wanted = match decl.name.as_str() {
                    "background-image" => true,
                    "mask-image" => {
                        !raw.get(..5)
                            .is_some_and(|s| s.eq_ignore_ascii_case("data:"))
                            && *matched.get_or_insert_with(|| {
                                crate::js::find_first_match(document, &rule.selectors).is_some()
                            })
                    }
                    _ => false,
                };
                if wanted && let Ok(resolved) = base_url.resolve(raw) {
                    urls.push(resolved);
                }
            }
        }
    }
    urls
}

// Runs `fetch` against every URL on its own scoped thread and collects the
// successful results in original URL order. Failures (None returns / panics
// in worker threads) are filtered out so the rest of the page can still load.
//
// scoped threads keep this safe without `'static` — the fetch closure can
// borrow whatever the caller already had on the stack. There is no thread
// pool: one thread per URL is fine because the bottleneck is network I/O,
// not CPU, and pages rarely reference more than a handful of resources.
fn parallel_fetch<I, T, F>(items: &[I], fetch: F) -> Vec<T>
where
    I: Sync,
    T: Send,
    F: Fn(&I) -> Option<T> + Send + Sync,
{
    if items.is_empty() {
        return Vec::new();
    }
    std::thread::scope(|scope| {
        let fetch = &fetch;
        let handles: Vec<_> = items
            .iter()
            .map(|item| scope.spawn(move || fetch(item)))
            .collect();
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok().flatten())
            .collect()
    })
}

/// Loads the page's favicon, if `<link rel="icon" href="...">` is present
/// and reachable. The `rel` match is case-insensitive and accepts either
/// "icon" or "shortcut icon" (legacy HTML4) — the first matching link
/// wins, so multi-resolution sites take whichever icon hint comes first
/// in document order. No `/favicon.ico` fallback yet (would need the
/// `image` crate's `ico` feature, which we have not opted into).
///
/// Returns `None` for: no `<link rel="icon">` in the document, missing
/// `href`, unresolvable URL, network failure, or decode failure. Each
/// of those falls back to "no favicon"; the user just sees the tab
/// title without an icon, matching the pre-5.9c behaviour.
pub fn load_favicon(document: &Document, base_url: &Url) -> Option<LoadedImage> {
    fetch_favicon(&favicon_url(document, base_url)?)
}

pub fn favicon_url(document: &Document, base_url: &Url) -> Option<Url> {
    for &root in document.roots() {
        if let Some(url) = first_favicon_link(document, root, base_url) {
            return Some(url);
        }
    }
    None
}

fn first_favicon_link(document: &Document, id: NodeId, base_url: &Url) -> Option<Url> {
    let node = document.get(id)?;
    if let NodeType::Element(element) = &node.node_type
        && element.tag_name.eq_ignore_ascii_case("link")
    {
        let rel = element
            .attributes
            .get("rel")
            .map(|s| s.as_str())
            .unwrap_or("");
        let is_icon = rel
            .split_ascii_whitespace()
            .any(|token| token.eq_ignore_ascii_case("icon"));
        if is_icon
            && let Some(href) = element.attributes.get("href")
            && let Ok(resolved) = base_url.resolve(href)
        {
            return Some(resolved);
        }
    }
    for &child in &node.children {
        if let Some(url) = first_favicon_link(document, child, base_url) {
            return Some(url);
        }
    }
    None
}

/// Every `<link rel=stylesheet>` with a usable href, with its `media`.
fn stylesheet_links(document: &Document, base_url: &Url) -> Vec<(Url, Option<String>)> {
    let mut links = Vec::new();
    for &root in document.roots() {
        collect_stylesheet_links(document, root, base_url, &mut links);
    }
    links
}

fn image_urls(document: &Document, base_url: &Url, viewport: &MediaContext) -> Vec<Url> {
    let mut urls = Vec::new();
    for &root in document.roots() {
        collect_image_urls(document, root, base_url, viewport, &mut urls);
    }
    urls
}

fn collect_stylesheet_links(
    document: &Document,
    id: NodeId,
    base_url: &Url,
    links: &mut Vec<(Url, Option<String>)>,
) {
    let Some(node) = document.get(id) else {
        return;
    };
    if let NodeType::Element(element) = &node.node_type {
        // Only explicit stylesheet links are treated as CSS resources.
        if element.tag_name == "link"
            && element
                .attributes
                .get("rel")
                .is_some_and(|value| value.eq_ignore_ascii_case("stylesheet"))
        {
            // A link without a usable href loads nothing, like in browsers —
            // it must not fail the page.
            if let Some(url) =
                resolve_attr(element.attributes.get("href").map(String::as_str), base_url)
            {
                links.push((url, element.attributes.get("media").cloned()));
            }
        }
    }

    for &child in &node.children {
        collect_stylesheet_links(document, child, base_url, links);
    }
}

fn collect_script_src_pairs(
    document: &Document,
    id: NodeId,
    base_url: &Url,
    out: &mut Vec<(String, Url, bool)>,
) {
    let Some(node) = document.get(id) else {
        return;
    };
    if let NodeType::Element(element) = &node.node_type
        && element.tag_name.eq_ignore_ascii_case("script")
    {
        // Inline scripts (no `src`) are handled later by walking the parsed
        // document directly; only external scripts need fetching here.
        if let Some(src) = element.attributes.get("src")
            && let Some(url) = resolve_attr(Some(src.as_str()), base_url)
        {
            let module = crate::state::is_module_script_type(
                element.attributes.get("type").map(String::as_str),
            );
            out.push((src.clone(), url, module));
        }
        // `<script>` content is never nested HTML — don't recurse into it.
        return;
    }

    for &child in &node.children {
        collect_script_src_pairs(document, child, base_url, out);
    }
}

/// A subresource URL from an attribute, or `None` when it's missing, empty
/// or doesn't resolve. One bad attribute skips that resource only.
fn resolve_attr(value: Option<&str>, base_url: &Url) -> Option<Url> {
    let raw = value?.trim();
    if raw.is_empty() {
        return None;
    }
    base_url.resolve(raw).ok()
}

fn collect_image_urls(
    document: &Document,
    id: NodeId,
    base_url: &Url,
    viewport: &MediaContext,
    urls: &mut Vec<Url>,
) {
    let Some(node) = document.get(id) else {
        return;
    };
    if let NodeType::Element(element) = &node.node_type {
        // Images are fetched lazily from DOM attributes after the main document is parsed.
        if element.tag_name == "img" {
            // `<img>` without src is common (JS fills it in, lazy loaders
            // use `data-src`); it just shows nothing. The `srcset` candidate
            // the view will pick, else `src` (a `data:` one isn't fetched —
            // paint decodes it).
            let source = crate::image_source::img_source(&element.attributes, viewport);
            if let Some(url) = resolve_attr(source.map(|s| s.url), base_url) {
                urls.push(url);
            }
        }
    }

    for &child in &node.children {
        collect_image_urls(document, child, base_url, viewport, urls);
    }
}

/// The page's own fonts: one per `@font-face` rule that has a file the font
/// system reads, in the order of the rules.
pub fn load_fonts(css_sources: &[String], base_url: &Url) -> Vec<PageFont> {
    // Resolve every @font-face URL up front, then fetch them all in parallel
    // through the shared connection pool — same-origin font files reuse the
    // already-warmed TLS session that the stylesheet fetch primed.
    let faces: Vec<(FontFace, Url)> = css_sources
        .iter()
        .flat_map(|css| font_faces(css))
        .filter_map(|(face, url)| {
            let url = if url.contains("://") {
                Url::parse(&url)
            } else {
                base_url.resolve(&url)
            };
            Some((face, url.ok()?))
        })
        .collect();
    // Two rules may name one file, for two weights.
    let mut seen = HashSet::new();
    let urls: Vec<&Url> = faces
        .iter()
        .map(|(_, url)| url)
        .filter(|url| seen.insert(url.to_string()))
        .collect();
    let files = parallel_fetch(&urls, |url| {
        match net::fetch_as(net::RequestKind::Font, url, "GET", &[], &[]) {
            Ok(result) if result.response.status_code == 200 => {
                Some((url.to_string(), Arc::new(result.response.body)))
            }
            _ => None,
        }
    });
    let files: HashMap<String, Arc<Vec<u8>>> = files.into_iter().collect();
    faces
        .into_iter()
        .filter_map(|(face, url)| {
            let data = files.get(&url.to_string())?;
            Some(PageFont {
                face,
                data: Arc::clone(data),
            })
        })
        .collect()
}

/// Every `@font-face` rule with a name and a file to fetch.
fn font_faces(css: &str) -> Vec<(FontFace, String)> {
    font_face_blocks(css)
        .into_iter()
        .filter_map(|block| Some((parse_font_face(block)?, font_face_url(block)?)))
        .collect()
}

/// The body of every `@font-face { … }` in `css`, in order — what
/// [`load_fonts`] reads (the compat probe reads the same blocks).
pub fn font_face_blocks(css: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let lower = css.to_ascii_lowercase();
    let mut search_pos = 0;

    while let Some(offset) = lower[search_pos..].find("@font-face") {
        let abs_pos = search_pos + offset;
        let after_keyword = abs_pos + "@font-face".len();

        // Find the opening '{' of the @font-face block.
        let brace_start = match css[after_keyword..].find('{') {
            Some(pos) => after_keyword + pos + 1,
            None => break,
        };

        // Find the matching '}'. An unclosed block ends the scan: there is
        // no well-formed `@font-face` after it, and resuming one byte past
        // the `{` could land inside a multibyte character.
        let mut depth = 1;
        let mut block_end = None;
        for (i, ch) in css[brace_start..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        block_end = Some(brace_start + i);
                        break;
                    }
                }
                _ => {}
            }
        }

        let Some(block_end) = block_end else {
            break;
        };
        blocks.push(&css[brace_start..block_end]);
        search_pos = block_end + 1;
    }

    blocks
}

/// The one file of a `@font-face` body that [`load_fonts`] fetches; `None`
/// when no `url()` ends in `.ttf` / `.otf`.
pub fn font_face_url(block: &str) -> Option<String> {
    // Collect all url() values from the block, then pick the best format the font system loads.
    let mut urls = Vec::new();
    let lower = block.to_ascii_lowercase();
    let mut search_pos = 0;

    while let Some(url_offset) = lower[search_pos..].find("url(") {
        let start = search_pos + url_offset + 4;
        let rest = &block[start..];

        let (url, skip) = if rest.starts_with('"') || rest.starts_with('\'') {
            let quote = rest.as_bytes()[0] as char;
            let inner = &rest[1..];
            // Resume right after the closing quote (ASCII, so a char
            // boundary) — not one byte further, which may split a char.
            match inner.find(quote) {
                Some(end) => (&inner[..end], start + 1 + end + 1),
                None => break,
            }
        } else {
            match rest.find(')') {
                Some(end) => (rest[..end].trim(), start + end + 1),
                None => break,
            }
        };

        if !url.is_empty() {
            urls.push(url.to_string());
        }
        search_pos = skip;
    }

    // Only pick TTF/OTF — what cosmic-text's fontdb backend can ingest directly.
    urls.into_iter().find(|u| {
        let l = u.to_ascii_lowercase();
        l.ends_with(".ttf") || l.ends_with(".otf")
    })
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    use crate::{html, net::Url};

    use super::{
        favicon_url, font_faces, image_urls, load_images, load_scripts, load_stylesheets,
        stylesheet_links,
    };

    #[test]
    fn pseudo_element_only_rules_fetch_no_images() {
        // `::before`/`::after` parse (compat round 3 step 4a) but are never
        // painted: their sprites would be requests for nothing.
        let base = Url::parse("https://example.com/").unwrap();
        let css = "a::before { background-image: url(a.png) }
                   .b, .c::after { background-image: url(b.png) }
                   .d:before, ::-webkit-scrollbar { background-image: url(d.png) }"
            .to_string();
        let document = html::parse("<p></p>").unwrap();
        let urls: Vec<String> = super::stylesheet_image_urls(&document, &[css], &base)
            .iter()
            .map(|u| u.to_string())
            .collect();
        assert_eq!(urls, ["https://example.com/b.png"]);
    }

    #[test]
    fn mask_images_are_fetched_only_for_rules_that_match() {
        // Compat round 7 3f: an icon set declares a mask per icon; only
        // the ones on the page are requested, and `data:` masks never.
        let base = Url::parse("https://example.com/").unwrap();
        let css = ".i-a { mask-image: url(a.svg) }
                   .i-b { -webkit-mask-image: url(b.svg); mask-image: url(b.svg) }
                   .i-c { mask: url(c.svg) no-repeat }
                   .i-d { mask-image: url(data:image/svg+xml,%3Csvg%2F%3E) }"
            .to_string();
        let document =
            html::parse(r#"<span class="i-b"></span><span class="i-c i-d"></span>"#).unwrap();
        let urls: Vec<String> = super::stylesheet_image_urls(&document, &[css], &base)
            .iter()
            .map(|u| u.to_string())
            .collect();
        assert_eq!(
            urls,
            [
                "https://example.com/b.svg",
                "https://example.com/b.svg",
                "https://example.com/c.svg"
            ]
        );
    }

    #[test]
    fn font_face_scan_survives_multibyte_text_after_a_brace_or_quote() {
        // An unclosed `@font-face {` (or a quoted url not followed by `)`)
        // advanced the scan one *byte* past an ASCII delimiter; when the
        // next character was multibyte the slice landed inside it and the
        // whole navigation panicked.
        assert!(font_faces("@font-face{\u{d55c}").is_empty());
        let css = "@font-face{font-family:x;src:url(\"a.ttf\")\u{d55c}}";
        assert_eq!(font_faces(css)[0].1, "a.ttf");
        // No text can ask for a font without a name.
        assert!(font_faces("@font-face{src:url(a.ttf)}").is_empty());
    }

    #[test]
    fn img_without_src_or_link_without_href_is_skipped_not_fatal() {
        // Google's home page has an `<img>` whose src JS fills in later;
        // GitHub has a `<link rel=stylesheet>` without href. Either one used
        // to fail the whole navigation ("image missing src").
        let document = html::parse(
            r#"<html><head>
                <link rel="stylesheet">
                <link rel="stylesheet" href="/a.css">
              </head><body>
                <img alt="later">
                <img src="/b.png">
              </body></html>"#,
        )
        .unwrap();
        let base = Url::parse("https://example.com/").unwrap();
        let sheets: Vec<_> = stylesheet_links(&document, &base)
            .into_iter()
            .map(|(url, _)| url)
            .collect();
        let images = image_urls(
            &document,
            &base,
            &crate::css::media::MediaContext::default(),
        );
        assert_eq!(
            sheets.iter().map(|u| u.to_string()).collect::<Vec<_>>(),
            ["https://example.com/a.css"]
        );
        assert_eq!(
            images.iter().map(|u| u.to_string()).collect::<Vec<_>>(),
            ["https://example.com/b.png"]
        );
    }

    #[test]
    fn img_srcset_fetches_the_candidate_the_view_picks() {
        // The `srcset` pick for the viewport is fetched, not the `src`
        // placeholder; a `data:` source isn't fetched (paint decodes it).
        let document = html::parse(
            r#"<html><body>
                <img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" srcset="/a.jpg 400w, /b.jpg 1200w" sizes="(max-width: 500px) 100vw, 400px">
                <img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=">
                <img src="/c.png" srcset="/c2.png 2x">
              </body></html>"#,
        )
        .unwrap();
        let base = Url::parse("https://example.com/").unwrap();
        let urls = |width: f32| {
            image_urls(
                &document,
                &base,
                &crate::css::media::MediaContext::new(width, 800.0),
            )
            .iter()
            .map(|u| u.to_string())
            .collect::<Vec<_>>()
        };
        assert_eq!(
            urls(1280.0),
            ["https://example.com/a.jpg", "https://example.com/c.png"]
        );
        // A narrow viewport: the slot is 100vw = 480px → `b.jpg`.
        assert_eq!(
            urls(480.0),
            ["https://example.com/b.jpg", "https://example.com/c.png"]
        );
    }

    #[test]
    fn favicon_url_resolves_link_rel_icon_against_base_url() {
        // The first matching `<link rel="icon">` in document order wins.
        // The href can be a relative path; resolution uses the page's
        // base URL the same way stylesheets and images do.
        let document =
            html::parse(r#"<head><link rel="icon" href="/static/icon.png"/></head>"#).unwrap();
        let base = Url::parse("https://example.com/page").unwrap();
        let resolved = favicon_url(&document, &base).expect("favicon URL");
        assert_eq!(resolved.to_string(), "https://example.com/static/icon.png");
    }

    #[test]
    fn favicon_url_accepts_shortcut_icon_legacy_rel_value() {
        // HTML4-era pages used `rel="shortcut icon"` (two whitespace-
        // separated tokens). The matcher tokenises on whitespace and
        // accepts any token equal-ignore-case to "icon", so this still
        // resolves.
        let document =
            html::parse(r#"<head><link rel="shortcut icon" href="favicon.png"/></head>"#).unwrap();
        let base = Url::parse("https://example.com/").unwrap();
        let resolved = favicon_url(&document, &base).expect("favicon URL");
        assert_eq!(resolved.to_string(), "https://example.com/favicon.png");
    }

    #[test]
    fn favicon_url_returns_none_when_no_link_rel_icon_present() {
        // No `<link rel="icon">` and no fallback to `/favicon.ico` (yet)
        // — the loader must report `None` so the chrome can skip the
        // favicon area entirely.
        let document =
            html::parse(r#"<head><link rel="stylesheet" href="/base.css"/></head>"#).unwrap();
        let base = Url::parse("https://example.com/").unwrap();
        assert!(favicon_url(&document, &base).is_none());
    }

    #[test]
    fn link_media_attribute_is_evaluated() {
        // `<link media=print>` used to apply everywhere (the attribute was
        // ignored). The body now joins the other sheets as an `@media`
        // block, so the cascade evaluates it like any other.
        let document = html::parse(
            r#"<html><head>
                <link rel="stylesheet" href="/print.css" media="print">
                <link rel="stylesheet" href="/narrow.css" media="(max-width: 600px)">
              </head><body><p class="t">x</p></body></html>"#,
        )
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 1024];
                let bytes_read = stream.read(&mut request).unwrap();
                let request_text = String::from_utf8_lossy(&request[..bytes_read]);
                let body = if request_text.starts_with("GET /print.css ") {
                    ".t { color: #000001; }"
                } else {
                    ".t { color: #000002; }"
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/css\r\nConnection: close\r\n\r\n{body}"
                );
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        let base_url = Url::parse(&format!("http://127.0.0.1:{port}/")).unwrap();
        let stylesheets = load_stylesheets(&document, &base_url);
        server.join().unwrap();
        assert!(
            stylesheets[0].starts_with("@media print {"),
            "{stylesheets:?}"
        );

        // Joined the way navigation joins them.
        let sheet = crate::css::parse(&stylesheets.join("\n")).unwrap();
        let color = |width: f32| {
            let body = *document.roots().last().unwrap();
            let styled = crate::style::style_tree_with_state(
                &document,
                body,
                std::slice::from_ref(&sheet),
                crate::style::InteractionState::default(),
                &crate::css::media::MediaContext::new(width, 800.0),
            );
            fn find(node: &crate::style::StyledNode) -> Option<crate::css::Value> {
                if matches!(&node.node_type, crate::dom::NodeType::Element(e) if e.tag_name == "p")
                {
                    return node.value("color").cloned();
                }
                node.children.iter().find_map(find)
            }
            find(&styled)
        };
        let rgb = |b| {
            Some(crate::css::Value::Color(crate::css::Color {
                r: 0,
                g: 0,
                b,
                a: 255,
            }))
        };
        assert_eq!(
            color(1280.0),
            None,
            "neither sheet applies on a wide screen"
        );
        assert_eq!(color(500.0), rgb(2), "narrow applies, print never");
    }

    #[test]
    fn resolves_stylesheet_links_from_document() {
        let document = html::parse(
            r#"
                <html>
                    <head>
                        <link rel="stylesheet" href="/base.css" />
                        <link rel="stylesheet" href="nested/site.css" />
                    </head>
                </html>
            "#,
        )
        .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 1024];
                let bytes_read = stream.read(&mut request).unwrap();
                let request_text = String::from_utf8_lossy(&request[..bytes_read]);
                let body = if request_text.starts_with("GET /base.css HTTP/1.1") {
                    "body { color: #111111; }"
                } else if request_text.starts_with("GET /articles/nested/site.css HTTP/1.1") {
                    "p { color: #222222; }"
                } else {
                    panic!("unexpected request: {request_text}");
                };

                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/css\r\nConnection: close\r\n\r\n{body}"
                );
                stream.write_all(response.as_bytes()).unwrap();
            }
        });

        let base_url = Url::parse(&format!("http://127.0.0.1:{port}/articles/index.html")).unwrap();
        let stylesheets = load_stylesheets(&document, &base_url);

        server.join().unwrap();
        assert_eq!(stylesheets.len(), 2);
        assert_eq!(stylesheets[0], "body { color: #111111; }");
        assert_eq!(stylesheets[1], "p { color: #222222; }");
    }

    #[test]
    fn fetches_external_scripts_keyed_by_raw_src() {
        // Two `<script src>` references — one absolute path, one relative —
        // both resolve through the document's base URL and the returned map
        // keys back the original raw `src` attributes (so the install_document
        // walker can look them up directly while traversing the DOM).
        let document = html::parse(
            r#"
                <html>
                    <head>
                        <script src="/lib.js"></script>
                        <script src="nested/page.js"></script>
                    </head>
                </html>
            "#,
        )
        .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 1024];
                let bytes_read = stream.read(&mut request).unwrap();
                let request_text = String::from_utf8_lossy(&request[..bytes_read]);
                let body = if request_text.starts_with("GET /lib.js HTTP/1.1") {
                    "var lib = 1;"
                } else if request_text.starts_with("GET /pages/nested/page.js HTTP/1.1") {
                    "var page = 2;"
                } else {
                    panic!("unexpected request: {request_text}");
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nConnection: close\r\n\r\n{body}"
                );
                stream.write_all(response.as_bytes()).unwrap();
            }
        });

        let base_url = Url::parse(&format!("http://127.0.0.1:{port}/pages/index.html")).unwrap();
        let scripts = load_scripts(&document, &base_url);

        server.join().unwrap();
        assert_eq!(scripts.len(), 2);
        assert_eq!(
            scripts.get("/lib.js").map(String::as_str),
            Some("var lib = 1;")
        );
        assert_eq!(
            scripts.get("nested/page.js").map(String::as_str),
            Some("var page = 2;"),
        );
    }

    #[test]
    fn load_scripts_returns_empty_map_when_document_has_no_external_scripts() {
        // Inline `<script>` (no `src`) must not appear in the externals map —
        // those are handled by the DOM walker reading text-child contents.
        let document =
            html::parse("<html><body><script>var x = 1;</script></body></html>").unwrap();
        let base = Url::parse("http://example.com/").unwrap();
        let scripts = load_scripts(&document, &base);
        assert!(scripts.is_empty());
    }

    #[test]
    fn loads_image_resources_from_document() {
        let document = html::parse(
            r#"
                <html>
                    <body>
                        <img src="/pixel.png" />
                    </body>
                </html>
            "#,
        )
        .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let bytes_read = stream.read(&mut request).unwrap();
            let request_text = String::from_utf8_lossy(&request[..bytes_read]);
            assert!(request_text.starts_with("GET /pixel.png HTTP/1.1"));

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

        let base_url = Url::parse(&format!("http://127.0.0.1:{port}/index.html")).unwrap();
        let images = load_images(&document, &[], &base_url);

        server.join().unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].width, 1);
        assert_eq!(images[0].height, 1);
        assert_eq!(*images[0].pixels, vec![0xFF0000]);
    }
}
