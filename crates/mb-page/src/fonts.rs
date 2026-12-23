// The fonts a page brings: which `@font-face` rules count, which file of each
// the engine asks for, and the fonts for the font system
// (docs/font-family.md step 5). The navigation loads those of the document as
// it came (`load_page_fonts`); `state/fonts.rs` those that scripts add.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mb_render::font_system::{FontFile, PageFont, local_font, reads_font};

use crate::css::{self, FontFace, FontSource, Stylesheet, media::MediaContext};
use crate::dom::{Document, NodeId, NodeType};
use crate::js::{cssom::style_text, links::is_stylesheet_rel};
use crate::net::{self, Url};
use crate::resource::{LinkSheet, parallel_fetch};

/// Font files one document may ask for as it came, and as many again for the
/// rules its scripts add. A rule whose file is past it goes on to its next
/// source.
pub(crate) const MAX_FONTS: usize = 500;

/// Sources of one rule that are tried. Each may wait for the one before.
const MAX_SOURCES: usize = 32;

/// Once a document has waited this long for fonts, it waits for no further
/// source: they are asked for in the background, and the text is drawn
/// without them until they come. As long as Chrome keeps text back for one.
pub(crate) const FONT_WAIT: Duration = Duration::from_secs(3);

/// A font file; `None` when it didn't come or is no font the engine reads.
pub type Fetched = Option<Arc<Vec<u8>>>;

/// The font files a document asked for.
#[derive(Debug, Clone, Default)]
pub struct FontFiles {
    /// By the address they were asked for at.
    pub by_address: HashMap<String, Fetched>,
    /// The address the document came from, which its `<style>`s' addresses
    /// are relative to, also after `history.pushState`. `None` until the
    /// document is in.
    pub(crate) document: Option<Url>,
    /// The document's fonts are the ones of its rules. Fonts that were handed
    /// in with a document (tests) stay until a rule has one.
    pub(crate) by_rules: bool,
    /// How long the load waited for them, until the document is in.
    pub(crate) waited: Duration,
}

/// An `@font-face` rule and the sources of it the engine can use, in order.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FontRule {
    face: FontFace,
    sources: Vec<Source>,
}

#[derive(Debug, Clone, PartialEq)]
enum Source {
    Local(String),
    /// An absolute address, or a `data:` URL.
    File(String),
}

/// The rules of `sheet` that count under `media`. Their addresses are
/// relative to the sheet's own, `base`: the document's for a `<style>`.
pub(crate) fn rules_of<'a>(
    sheet: &'a Stylesheet,
    base: Option<&'a Url>,
    media: &MediaContext,
) -> impl Iterator<Item = FontRule> {
    sheet.font_faces_for(media).map(move |rule| FontRule {
        face: rule.face.clone(),
        sources: rule
            .sources
            .iter()
            .filter_map(|source| match source {
                FontSource::Local(name) => Some(Source::Local(name.clone())),
                FontSource::Url { url, .. } => {
                    is_readable(source).then(|| absolute(url.trim(), base).map(Source::File))?
                }
            })
            .take(MAX_SOURCES)
            .collect(),
    })
}

fn absolute(url: &str, base: Option<&Url>) -> Option<String> {
    if is_data(url) {
        return Some(url.to_string());
    }
    // `font.ttf#name` is the same file.
    let url = url.split('#').next().unwrap_or(url);
    let url = match base {
        Some(base) => base.resolve(url),
        None => Url::parse(url),
    };
    Some(url.ok()?.to_string())
}

fn is_data(url: &str) -> bool {
    url.get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("data:"))
}

/// Whether the engine would ask for the file of `source`: a TrueType or
/// OpenType one by its `format()` or its extension. One that says neither is
/// asked for too, as in Chrome. Nothing here unpacks a `woff` or a `woff2`
/// (step 6).
pub fn is_readable(source: &FontSource) -> bool {
    let FontSource::Url { url, format } = source else {
        return false;
    };
    let url = url.trim();
    let kind = if is_data(url) {
        // `data:font/ttf;base64,…`
        url[5..].split([';', ',']).next().unwrap_or("")
    } else {
        let path = url.split(['?', '#']).next().unwrap_or(url);
        let file = path.rsplit('/').next().unwrap_or(path);
        file.rsplit_once('.').map_or("", |(_, extension)| extension)
    };
    let kind = kind.to_ascii_lowercase();
    if ["ttf", "otf", "ttc", "otc"].contains(&kind.as_str()) {
        return true;
    }
    match format.as_deref() {
        // `truetype-variations` is an old way to say it.
        Some(format) => {
            ["truetype", "opentype", "collection"].contains(&format.trim_end_matches("-variations"))
        }
        None => !["woff", "eot", "fontobject", "svg"]
            .iter()
            .any(|other| kind.contains(other)),
    }
}

/// The font of each rule, as far as `files` has it: a rule tries its sources
/// in order and goes on past one that isn't there. `machine`: look for
/// `local()` names among the machine's fonts. `ask` is given each address that
/// `files` doesn't have, and says whether it is on its way.
pub(crate) fn choose(
    rules: &[FontRule],
    files: &FontFiles,
    machine: bool,
    mut ask: impl FnMut(&str) -> bool,
) -> Vec<PageFont> {
    let mut fonts = Vec::new();
    for FontRule { face, sources } in rules {
        for source in sources {
            let file = match source {
                Source::Local(name) => machine
                    .then(|| local_font(name).map(FontFile::Machine))
                    .flatten(),
                Source::File(url) => match files.by_address.get(url) {
                    Some(file) => file.clone().map(FontFile::Bytes),
                    None if ask(url) => break,
                    None => None,
                },
            };
            if let Some(file) = file {
                let face = face.clone();
                fonts.push(PageFont { face, file });
                break;
            }
        }
    }
    fonts
}

/// The font file at `url`.
pub(crate) fn fetch(url: &str) -> Fetched {
    let data = if is_data(url) {
        mb_dom::resource::data_url_bytes(url)?
    } else {
        let url = Url::parse(url).ok()?;
        let result = net::fetch_as(net::RequestKind::Font, &url, "GET", &[], &[]).ok()?;
        (result.response.status_code == 200).then_some(result.response.body)?
    };
    let data = Arc::new(data);
    reads_font(&data).then_some(data)
}

/// The fonts of a document as it came, one for each `@font-face` rule that
/// has one, and every file asked for. `links`: its `<link>` sheets that came,
/// parsed; `base`: the document's address.
pub(crate) fn load_page_fonts(
    document: &Document,
    links: &[(LinkSheet, Stylesheet)],
    base: &Url,
    media: &MediaContext,
    machine: bool,
) -> (Vec<PageFont>, FontFiles) {
    let rules = document_rules(document, links, base, media);
    let mut files = FontFiles {
        document: Some(base.clone()),
        by_rules: true,
        ..FontFiles::default()
    };
    let started = Instant::now();
    loop {
        let mut missing = HashSet::new();
        let left = MAX_FONTS - files.by_address.len();
        let fonts = choose(&rules, &files, machine, |url| {
            missing.contains(url) || missing.len() < left && missing.insert(url.to_string())
        });
        files.waited = started.elapsed();
        if missing.is_empty() || files.waited >= FONT_WAIT {
            return (fonts, files);
        }
        let missing: Vec<String> = missing.into_iter().collect();
        let fetched = parallel_fetch(&missing, |url| Some((url.clone(), fetch(url))));
        let files = &mut files.by_address;
        files.extend(missing.into_iter().map(|url| (url, None)));
        files.extend(fetched);
    }
}

/// The rules of a document's `<style>`s and `<link>`s in tree order, as the
/// sheet list will have them (`js/sheet_list.rs`).
fn document_rules(
    document: &Document,
    links: &[(LinkSheet, Stylesheet)],
    base: &Url,
    media: &MediaContext,
) -> Vec<FontRule> {
    let mut rules = Vec::new();
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    while let Some(node) = stack.pop().and_then(|id| document.get(id).map(|n| (id, n))) {
        let (id, node) = node;
        let NodeType::Element(element) = &node.node_type else {
            continue;
        };
        let its_media = element.attributes.get("media");
        if element.tag_name == "style" {
            let text = style_text(document, id);
            // Most have none, and are parsed again for the page.
            if text.to_ascii_lowercase().contains("@font-face") {
                let text = css::media::scope_sheet(&text, its_media.map(String::as_str));
                let sheet = css::parse(&text).unwrap_or_default();
                rules.extend(rules_of(&sheet, Some(base), media));
            }
            continue;
        }
        if element.tag_name == "link"
            && is_stylesheet_rel(element.attributes.get("rel"))
            && !element.attributes.contains_key("disabled")
            && let Some(href) = element.attributes.get("href")
            && let Ok(url) = base.resolve(href.trim())
            && let Some((link, sheet)) = links
                .iter()
                .find(|(link, _)| link.url == url && link.media.as_ref() == its_media)
        {
            rules.extend(rules_of(sheet, Some(&link.url), media));
        }
        stack.extend(node.children.iter().rev().copied());
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources(src: &str) -> String {
        let css = format!("@font-face {{ font-family: x; src: {src} }}");
        let sheet = css::parse(&css).unwrap();
        let base = Url::parse("https://a.test/css/site.css").unwrap();
        let rules: Vec<_> = rules_of(&sheet, Some(&base), &MediaContext::default()).collect();
        let shown = rules[0].sources.iter().map(|source| match source {
            Source::Local(name) => format!("local {name}"),
            Source::File(url) => url.replace("https://a.test", ""),
        });
        shown.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn the_files_a_font_may_be_in() {
        for (src, asked) in [
            ("url(a.ttf)", "/css/a.ttf"),
            ("url(../f/A.OTF?v=1#x)", "/f/A.OTF?v=1"),
            (
                "url(//b.test/a.ttf), url(http://c.test/a.ttf)",
                "https://b.test/a.ttf http://c.test/a.ttf",
            ),
            // By `format()`, or for want of one.
            ("url(/font?id=1) format(truetype)", "/font?id=1"),
            (
                "url(/font?id=1) format('opentype-variations')",
                "/font?id=1",
            ),
            ("url(/font?id=1) format(woff2)", ""),
            ("url(/font?file=a.woff2)", "/font?file=a.woff2"),
            ("url(/a.ttf/font)", "/a.ttf/font"),
            // What isn't unpacked, or is no font.
            (
                "url(a.woff2), url(a.WOFF?1), url(a.eot?#iefix), url(a.svg#a)",
                "",
            ),
            ("url(ftp://a.test/a.ttf)", ""),
            (
                "url(data:font/ttf;base64,AAEA)",
                "data:font/ttf;base64,AAEA",
            ),
            (
                "url(DATA:application/x-font-otf,x) format('opentype')",
                "DATA:application/x-font-otf,x",
            ),
            ("url(data:font/woff2;base64,AAEA)", ""),
            (
                "url(data:application/octet-stream;base64,AA) format('woff')",
                "",
            ),
            ("local(A b), url(b.ttf)", "local A b /css/b.ttf"),
        ] {
            assert_eq!(sources(src), asked, "{src}");
        }
    }
}
