// The fonts a page brings: which `@font-face` rules count, which file of each
// the engine asks for, and the fonts for the font system
// (docs/font-family.md step 5). The navigation loads those of the document as
// it came (`load_page_fonts`); `state/fonts.rs` those that scripts add.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

use mb_render::font_system::{FontFile, PageFont, local_font, reads_font};

use crate::css::{self, FontFace, FontSource, Stylesheet, media::MediaContext};
use crate::dom::{Document, NodeId, NodeType};
use crate::js::{cssom::style_text, links::is_stylesheet_rel, wake::WakeSlot};
use crate::net::{self, Url};
use crate::resource::{LinkSheet, MAX_AT_ONCE};
use crate::woff::{Room, unpacked};

/// Font files one document may ask for as it came, and as many again for the
/// rules its scripts add. A rule whose file is past it goes on to its next
/// source.
pub(crate) const MAX_FONTS: usize = 500;

/// Sources of one rule that are tried. Each may wait for the one before.
const MAX_SOURCES: usize = 32;

/// Once a document has waited this long for fonts, it waits no more: what is
/// still out comes in the background, as does any further source, and the text
/// is drawn without them until they come. As long as Chrome keeps text back
/// for one.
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
    pub(crate) room: Room,
    /// The ones the load didn't wait for, until the document is in.
    still_out: Arc<Mutex<Option<Downloads>>>,
}

impl FontFiles {
    /// The downloads the load left running, for the document it was for.
    pub(crate) fn take_still_out(&mut self) -> Downloads {
        let mut out = self
            .still_out
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        out.take().unwrap_or_default()
    }
}

/// Font files on their way, [`MAX_AT_ONCE`] of them each on a worker and the
/// rest in line.
#[derive(Debug)]
pub(crate) struct Downloads {
    /// The addresses nobody answered for yet.
    out: HashSet<String>,
    line: Arc<Mutex<Line>>,
    tell: mpsc::Sender<(String, Fetched)>,
    came: mpsc::Receiver<(String, Fetched)>,
    /// Rung for each that comes.
    wake: WakeSlot,
}

#[derive(Debug, Default)]
struct Line {
    waiting: VecDeque<(String, Room)>,
    workers: usize,
}

impl Line {
    /// The next for a worker, which is done when there is none.
    fn next(&mut self) -> Option<(String, Room)> {
        let next = self.waiting.pop_front();
        self.workers -= usize::from(next.is_none());
        next
    }
}

fn hold(line: &Mutex<Line>) -> MutexGuard<'_, Line> {
    line.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Default for Downloads {
    fn default() -> Self {
        let (tell, came) = mpsc::channel();
        Self {
            out: HashSet::new(),
            line: Arc::default(),
            tell,
            came,
            wake: WakeSlot::default(),
        }
    }
}

impl Downloads {
    pub(crate) fn is_empty(&self) -> bool {
        self.out.is_empty()
    }

    pub(crate) fn contains(&self, url: &str) -> bool {
        self.out.contains(url)
    }

    /// The window to wake when one comes, also of those out already.
    pub(crate) fn wake(&self, window: &WakeSlot) {
        self.wake.set(window.forward());
    }

    pub(crate) fn start(&mut self, url: &str, room: &Room) {
        self.out.insert(url.to_string());
        let mut line = hold(&self.line);
        line.waiting.push_back((url.to_string(), room.clone()));
        if line.workers == MAX_AT_ONCE {
            return;
        }
        line.workers += 1;
        drop(line);
        let (line, tell, wake) = (self.line.clone(), self.tell.clone(), self.wake.clone());
        crate::async_runtime::handle().spawn_blocking(move || {
            loop {
                let Some((url, room)) = hold(&line).next() else {
                    return;
                };
                // (Somebody waits for an answer, whatever the file did.)
                let file =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fetch(&url, &room)));
                // The page is gone, and with it the line.
                if tell.send((url, file.unwrap_or(None))).is_err() {
                    return;
                }
                wake.ring();
            }
        });
    }

    /// Those that came, waiting for one until `until`.
    pub(crate) fn arrived(&mut self, until: Option<Instant>) -> Vec<(String, Fetched)> {
        let mut arrived: Vec<_> = self.came.try_iter().collect();
        if arrived.is_empty()
            && !self.out.is_empty()
            && let Some(until) = until
        {
            let left = until.saturating_duration_since(Instant::now());
            arrived.extend(self.came.recv_timeout(left));
            arrived.extend(self.came.try_iter());
        }
        for (url, _) in &arrived {
            self.out.remove(url);
        }
        arrived
    }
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
                FontSource::Url { url, .. } => source
                    .is_readable()
                    .then(|| absolute(url.trim(), base).map(Source::File))?,
            })
            .take(MAX_SOURCES)
            .collect(),
    })
}

fn absolute(url: &str, base: Option<&Url>) -> Option<String> {
    if css::is_data_url(url) {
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

/// The font of each rule, as far as `files` has it: a rule tries its sources
/// in order and goes on past one that isn't there. `machine`: look for
/// `local()` names among the machine's fonts. `ask` is given each address that
/// `files` doesn't have, and says whether it is on its way. For a rule with a
/// `unicode-range` that is only when text has a character of it, which is when
/// its address is one of the `wanted`.
pub(crate) fn choose(
    rules: &[FontRule],
    files: &FontFiles,
    machine: bool,
    wanted: &HashSet<Arc<str>>,
    mut ask: impl FnMut(&str) -> bool,
) -> Vec<PageFont> {
    let mut fonts = Vec::new();
    for FontRule { face, sources } in rules {
        let in_parts = !face.range.is_empty();
        for source in sources {
            let file = match source {
                Source::Local(name) => machine
                    .then(|| local_font(name).map(FontFile::Machine))
                    .flatten(),
                Source::File(url) => match files.by_address.get(url) {
                    Some(file) => file.clone().map(FontFile::Bytes),
                    // It stays in the set while it is on its way: when it
                    // comes is soon enough to lay the page out again.
                    None if in_parts
                        && !css::is_data_url(url)
                        && (!wanted.contains(url.as_str()) || ask(url)) =>
                    {
                        Some(FontFile::Unasked(url.as_str().into()))
                    }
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

/// The font at `url`, unpacked if its document has `room` for it.
pub(crate) fn fetch(url: &str, room: &Room) -> Fetched {
    let data = if css::is_data_url(url) {
        mb_dom::resource::data_url_bytes(url)?
    } else {
        let url = Url::parse(url).ok()?;
        let result = net::fetch_as(net::RequestKind::Font, &url, "GET", &[], &[]).ok()?;
        (result.response.status_code == 200).then_some(result.response.body)?
    };
    let data = Arc::new(unpacked(data, room)?);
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
    let mut downloads = Downloads::default();
    loop {
        // Which characters the text has is for its layout to say.
        let wanted = HashSet::new();
        let fonts = choose(&rules, &files, machine, &wanted, |url| {
            if downloads.contains(url) {
                return true;
            }
            let room = files.by_address.len() + downloads.out.len() < MAX_FONTS;
            if room {
                downloads.start(url, &files.room);
            }
            room
        });
        files.waited = started.elapsed();
        if downloads.is_empty() || files.waited >= FONT_WAIT {
            files.still_out = Arc::new(Mutex::new(Some(downloads)));
            return (fonts, files);
        }
        let arrived = downloads.arrived(Some(started + FONT_WAIT));
        files.by_address.extend(arrived);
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

    #[test]
    fn only_so_many_files_are_on_their_way_at_once() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let site = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut downloads = Downloads::default();
        let asked = MAX_AT_ONCE + 6;
        for k in 0..asked {
            downloads.start(&format!("http://{site}/{k}.ttf"), &Room::default());
        }
        // Who comes while nobody is answered, for a second after the last.
        let come = || {
            let (mut callers, mut last) = (Vec::new(), Instant::now());
            while last.elapsed() < Duration::from_secs(1) {
                match listener.accept() {
                    Ok((caller, _)) => {
                        callers.push(caller);
                        last = Instant::now();
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
            callers
        };
        let first = come();
        assert_eq!(first.len(), MAX_AT_ONCE);
        drop(first);
        drop(come());
        drop(listener);
        let until = Instant::now() + Duration::from_secs(20);
        while !downloads.is_empty() {
            assert!(!downloads.arrived(Some(until)).is_empty());
        }
    }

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
            ("url(/font?id=1) format(woff2)", "/font?id=1"),
            ("url(/font?file=a.woff2)", "/font?file=a.woff2"),
            ("url(/a.ttf/font)", "/a.ttf/font"),
            (
                "url(a.woff2), url(a.WOFF?1), url(a.ttf)",
                "/css/a.woff2 /css/a.WOFF?1 /css/a.ttf",
            ),
            ("url(a) format('woff2-variations')", "/css/a"),
            // What isn't read, or is no font.
            ("url(a.eot?#iefix), url(a.svg#a)", ""),
            ("url(a) format('embedded-opentype')", ""),
            ("url(ftp://a.test/a.ttf)", ""),
            (
                "url(data:font/ttf;base64,AAEA)",
                "data:font/ttf;base64,AAEA",
            ),
            (
                "url(DATA:application/x-font-otf,x) format('opentype')",
                "DATA:application/x-font-otf,x",
            ),
            (
                "url(data:font/woff2;base64,AAEA)",
                "data:font/woff2;base64,AAEA",
            ),
            (
                "url(data:application/octet-stream;base64,AA) format('woff')",
                "data:application/octet-stream;base64,AA",
            ),
            ("url(data:application/vnd.ms-fontobject;base64,AA)", ""),
            ("local(A b), url(b.ttf)", "local A b /css/b.ttf"),
        ] {
            assert_eq!(sources(src), asked, "{src}");
        }
    }
}
