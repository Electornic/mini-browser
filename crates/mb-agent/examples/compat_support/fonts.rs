// Which fonts a page asks for by name, and what the engine has under those
// names (docs/font-family.md).
//
// The engine paints every text in its default font, or in a monospace one
// when the `font-family` list names one; the other names are dropped. Before
// that changes, this says how much text of a page each kind of name covers:
// a web font that is loaded, one that is loaded but goes by another name
// inside its file, one that never loads (and why), a font of the system, a
// generic. Survey only — nothing in the browser reads it.

use std::{collections::BTreeMap, fmt::Write as _};

use mb_page::{
    css::Value,
    dom::NodeType,
    net::Url,
    resource::{font_face_blocks, font_face_url},
    style::StyledNode,
};

/// Where a rule was declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sheet {
    /// A `<link>` sheet the document came with — the only rules whose files
    /// the engine asks for.
    Linked,
    /// A `<link>` sheet a script added.
    Script,
    /// A `<style>` element.
    Inline,
}

/// One `@font-face` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    pub family: String,
    pub sheet: Sheet,
    /// The file the engine asks for, when it asks for one.
    pub fetched: Option<String>,
    /// Kinds of its sources, in order (`woff2`, `ttf?query`, `data`,
    /// `local`…), of every `src` it has.
    pub sources: Vec<String>,
    /// Its last `src`, the one that counts, has a file.
    pub file: bool,
    /// The names of the `local()` sources before the first file of that
    /// `src`: Chrome takes a font of the machine that has one of them, and
    /// loads nothing.
    pub local: Vec<String>,
    /// The engine asks for the file somewhere else than Chrome does: it
    /// resolves the URL against the document, CSS against the sheet.
    pub wrong_address: bool,
}

impl Face {
    /// Fills in [`Face::wrong_address`] for a rule of the sheet at `sheet`:
    /// the address CSS means isn't among `asked`, the font files the engine
    /// did ask for. An absolute address means the same from anywhere. Read
    /// it from an offline replay: a connection that fails while recording
    /// leaves no trace in the cache, so its file looks never asked for.
    pub fn note_address(&mut self, sheet: &str, asked: &[String]) {
        let (Some(file), Ok(sheet)) = (&self.fetched, Url::parse(sheet)) else {
            return;
        };
        if file.contains("://") {
            return;
        }
        if let Ok(meant) = sheet.resolve(file) {
            self.wrong_address = !asked.contains(&meant.to_string());
        }
    }
}

/// The `@font-face` rules of `css`, as the engine's own scan finds them, but
/// without the ones in comments (which the engine reads too).
pub fn faces(css: &str, sheet: Sheet) -> Vec<Face> {
    font_face_blocks(&without_comments(css))
        .into_iter()
        .filter_map(|block| {
            let used = descriptor(block, "src").map(sources).unwrap_or_default();
            Some(Face {
                family: family(block)?,
                sheet,
                fetched: (sheet == Sheet::Linked)
                    .then(|| font_face_url(block))
                    .flatten(),
                file: used.iter().any(|source| matches!(source, Source::File(_))),
                local: used
                    .into_iter()
                    .map_while(|source| match source {
                        Source::Local(name) => Some(name),
                        Source::File(_) => None,
                    })
                    .collect(),
                sources: sources(block)
                    .into_iter()
                    .map(|source| match source {
                        Source::Local(_) => "local".into(),
                        Source::File(kind) => kind,
                    })
                    .collect(),
                wrong_address: false,
            })
        })
        .collect()
}

fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut quotes = Quotes::default();
    let mut rest = css;
    while let Some(c) = rest.chars().next() {
        if !quotes.inside() && rest.starts_with("/*") {
            rest = rest[2..].split_once("*/").map_or("", |(_, after)| after);
            continue;
        }
        quotes.pass(c);
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Whether a scan of CSS is inside a string.
#[derive(Default)]
struct Quotes {
    open: Option<char>,
    escaped: bool,
}

impl Quotes {
    fn inside(&self) -> bool {
        self.open.is_some()
    }

    fn pass(&mut self, c: char) {
        if std::mem::take(&mut self.escaped) {
            return;
        }
        match (self.open, c) {
            (_, '\\') => self.escaped = true,
            (Some(open), _) if c == open => self.open = None,
            (None, '"' | '\'') => self.open = Some(c),
            _ => {}
        }
    }
}

/// The value of a rule's last `name` descriptor, the one that counts (old
/// sheets put a `src` for IE before the real one).
fn descriptor<'b>(block: &'b str, name: &str) -> Option<&'b str> {
    let mut quotes = Quotes::default();
    let (mut depth, mut start, mut last) = (0usize, 0, None);
    for (i, c) in block.char_indices().chain([(block.len(), ';')]) {
        let end = i == block.len();
        if !quotes.inside() || end {
            match c {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ';' if depth == 0 || end => {
                    if let Some((found, value)) = block[start..i].split_once(':')
                        && found.trim().eq_ignore_ascii_case(name)
                    {
                        last = Some(value);
                    }
                    start = i + 1;
                }
                _ => {}
            }
        }
        quotes.pass(c);
    }
    last
}

fn family(block: &str) -> Option<String> {
    let value = descriptor(block, "font-family")?.trim();
    let name = value.trim_matches(['"', '\'']).trim();
    (!name.is_empty()).then(|| name.to_string())
}

enum Source {
    Local(String),
    /// Its kind.
    File(String),
}

/// The sources of a rule, in order, lower-cased.
fn sources(block: &str) -> Vec<Source> {
    let lower = block.to_ascii_lowercase();
    let mut sources = Vec::new();
    let mut rest = lower.as_str();
    loop {
        let (url, local) = (rest.find("url("), rest.find("local("));
        let (at, is_local) = match (url, local) {
            (Some(u), Some(l)) if l < u => (l, true),
            (Some(u), _) => (u, false),
            (None, Some(l)) => (l, true),
            (None, None) => return sources,
        };
        let body = &rest[at..];
        let open = body.find('(').map_or(0, |i| i + 1);
        let body = body[open..].trim_start();
        let (inner, after) = match body.chars().next() {
            Some(quote @ ('"' | '\'')) => body[1..].split_once(quote),
            _ => body.split_once(')'),
        }
        .unwrap_or((body, ""));
        let inner = inner.trim();
        sources.push(if is_local {
            Source::Local(inner.to_string())
        } else {
            Source::File(url_kind(inner))
        });
        rest = after;
    }
}

fn url_kind(url: &str) -> String {
    if url.starts_with("data:") {
        return "data".into();
    }
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let extension = match path.rsplit('/').next().and_then(|f| f.rsplit_once('.')) {
        Some((_, extension)) => extension,
        None => "no-extension",
    };
    if path.len() == url.len() {
        extension.into()
    } else {
        format!("{extension}?query")
    }
}

/// Where the first usable name of a `font-family` list leads. Chrome uses a
/// declared `@font-face` before a system font of the same name, and skips
/// the names nobody has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Leads {
    /// A declared web font whose `local()` name the machine has.
    PageLocal,
    /// A web font the engine has, under this very name.
    Page,
    /// A declared web font whose file is asked for, but no loaded file goes
    /// by this name inside (or the download failed).
    PageOtherName,
    /// A declared web font whose file is asked for at the wrong address.
    PageWrongAddress,
    /// A declared web font the engine never asks for.
    PageNotFetched,
    /// A font of the machine.
    System,
    /// `serif`, `sans-serif`, `monospace`, `system-ui`…
    Generic,
    /// No name in the list, or none that exists.
    Nothing,
}

const LEADS: [(Leads, &str); 8] = [
    (Leads::PageLocal, "page-local"),
    (Leads::Page, "page"),
    (Leads::PageOtherName, "page-other-name"),
    (Leads::PageWrongAddress, "page-wrong-address"),
    (Leads::PageNotFetched, "page-not-fetched"),
    (Leads::System, "system"),
    (Leads::Generic, "generic"),
    (Leads::Nothing, "nothing"),
];

const GENERICS: &[&str] = &[
    "serif",
    "sans-serif",
    "monospace",
    "cursive",
    "fantasy",
    "system-ui",
    "ui-serif",
    "ui-sans-serif",
    "ui-monospace",
    "ui-rounded",
    "math",
    "emoji",
    "fangsong",
    "-apple-system",
    "blinkmacsystemfont",
];

/// What a page's names are looked up in. Names compare without case, as CSS
/// compares them.
pub struct Known {
    pub faces: Vec<Face>,
    /// Families inside the page's loaded font files.
    pub page: Vec<String>,
    /// Families of the machine's fonts.
    pub system: Vec<String>,
    /// PostScript names of the machine's faces.
    pub system_faces: Vec<String>,
}

impl Known {
    /// The name `list` leads to, and how.
    pub fn leads<'l>(&self, list: &'l [String]) -> (Leads, &'l str) {
        let has = |names: &[String], name: &str| names.iter().any(|n| same_name(n, name));
        for name in list {
            let declared: Vec<&Face> = self
                .faces
                .iter()
                .filter(|face| same_name(&face.family, name))
                // Nothing to load and nothing on the machine: as if the
                // rule weren't there.
                .filter(|face| face.file || self.is_local(face))
                .collect();
            let leads = if !declared.is_empty() {
                if declared.iter().any(|face| self.is_local(face)) {
                    Leads::PageLocal
                } else if declared.iter().all(|face| face.fetched.is_none()) {
                    Leads::PageNotFetched
                } else if has(&self.page, name) {
                    Leads::Page
                } else if declared.iter().any(|face| face.wrong_address) {
                    Leads::PageWrongAddress
                } else {
                    Leads::PageOtherName
                }
            } else if GENERICS.iter().any(|g| same_name(g, name)) {
                Leads::Generic
            } else if has(&self.system, name) {
                Leads::System
            } else {
                continue;
            };
            return (leads, name);
        }
        (Leads::Nothing, "")
    }

    fn is_local(&self, face: &Face) -> bool {
        face.local.iter().any(|name| self.has_local(name))
    }

    /// Whether `local(name)` finds a face of the machine. CSS matches the
    /// full name or the PostScript name; the font database keeps only the
    /// second, so both are compared without spaces and hyphens (`Fira Sans
    /// Medium`, `FiraSans-Medium`), and a family stands for its regular face.
    fn has_local(&self, name: &str) -> bool {
        let bare = |name: &str| name.to_lowercase().replace([' ', '-'], "");
        let name = bare(name);
        self.system_faces
            .iter()
            .chain(&self.system)
            .any(|known| bare(known) == name)
    }
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Characters, white space left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Chars {
    pub all: usize,
    /// Those that are Hangul, kana or Han. A Latin font has none of them, so
    /// Chrome paints them in a later name of the list, or in a fallback.
    pub cjk: usize,
}

impl Chars {
    fn of(text: &str) -> Self {
        let mut chars = Self::default();
        for c in text.chars().filter(|c| !c.is_whitespace()) {
            chars.all += 1;
            chars.cjk += usize::from(is_cjk(c));
        }
        chars
    }

    fn add(&mut self, other: Self) {
        self.all += other.all;
        self.cjk += other.cjk;
    }
}

fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{11ff}' // Hangul Jamo
        | '\u{2e80}'..='\u{9fff}' // radicals, CJK marks, kana, Han
        | '\u{a960}'..='\u{a97f}' // Hangul Jamo Extended-A
        | '\u{ac00}'..='\u{d7ff}' // Hangul
        | '\u{f900}'..='\u{faff}' // Han compatibility
        | '\u{ff00}'..='\u{ffef}' // full and half width
        | '\u{20000}'..='\u{3ffff}' // Han extensions
    )
}

/// How much text each `font-family` list covers, `::before` and `::after`
/// with it, in the elements that have a box.
pub fn text_by_list(root: &StyledNode) -> BTreeMap<Vec<String>, Chars> {
    let mut lists: BTreeMap<_, Chars> = BTreeMap::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if matches!(node.value("display"), Some(Value::Keyword(k)) if k == "none") {
            continue;
        }
        if let NodeType::Text(text) = &node.node_type {
            let chars = Chars::of(text);
            if chars.all > 0 {
                lists.entry(list_of(node)).or_default().add(chars);
            }
        }
        match closed_summary(node) {
            Some(summary) => stack.push(summary),
            None => stack.extend(node.children.iter()),
        }
        // Layout puts these among the children; here they stand apart.
        if let Some(generated) = &node.generated {
            stack.extend(generated.before_box.iter().chain(&generated.after_box));
        }
    }
    lists
}

/// The one child of a closed `<details>` that has a box: its first
/// `<summary>`, as layout has it.
fn closed_summary(node: &StyledNode) -> Option<&StyledNode> {
    let element = |node: &StyledNode, tag: &str| matches!(&node.node_type, NodeType::Element(e) if e.tag_name == tag);
    let open = matches!(&node.node_type, NodeType::Element(e) if e.attributes.contains_key("open"));
    if open || !element(node, "details") {
        return None;
    }
    node.children.iter().find(|child| element(child, "summary"))
}

fn list_of(node: &StyledNode) -> Vec<String> {
    match node.value("font-family") {
        Some(Value::FontFamilies(names)) => names.clone(),
        Some(Value::Keyword(name)) => vec![name.clone()],
        _ => Vec::new(),
    }
}

/// `fonts.txt`: two lines to add up over sites (all characters, then the
/// CJK ones among them), then the rules, the loaded files' names and the
/// lists by how much text they cover.
pub fn render(known: &Known, lists: &BTreeMap<Vec<String>, Chars>) -> String {
    let mut total = Chars::default();
    let mut by_lead: BTreeMap<Leads, Chars> = BTreeMap::new();
    for (list, chars) in lists {
        total.add(*chars);
        by_lead.entry(known.leads(list).0).or_default().add(*chars);
    }
    let mut out = String::new();
    let mut line = |name: &str, count: fn(&Chars) -> usize| {
        let _ = write!(out, "{name}\tchars={}", count(&total));
        for (lead, label) in LEADS {
            let _ = write!(out, "\t{label}={}", by_lead.get(&lead).map_or(0, count));
        }
        out.push('\n');
    };
    line("fonts", |chars| chars.all);
    line("cjk", |chars| chars.cjk);
    out.push_str("\n=== @font-face (where, name, file asked for, sources) ===\n");
    for face in &known.faces {
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}",
            match face.sheet {
                Sheet::Linked => "link",
                Sheet::Script => "script-link",
                Sheet::Inline => "style",
            },
            face.family,
            face.fetched.as_deref().unwrap_or("-"),
            face.sources.join(","),
        );
    }
    out.push_str("\n=== names inside the loaded files ===\n");
    for name in &known.page {
        let _ = writeln!(out, "{name}");
    }
    out.push_str("\n=== font-family lists (chars, cjk, leads to, name, list) ===\n");
    let mut rows: Vec<_> = lists.iter().collect();
    rows.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (list, chars) in rows {
        let (lead, name) = known.leads(list);
        let label = LEADS
            .iter()
            .find(|(l, _)| *l == lead)
            .map_or("", |(_, label)| label);
        let _ = writeln!(
            out,
            "{}\t{}\t{label}\t{name}\t{}",
            chars.all,
            chars.cjk,
            list.join(", ")
        );
    }
    out
}
