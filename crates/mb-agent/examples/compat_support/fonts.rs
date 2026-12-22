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

/// One `@font-face` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    pub family: String,
    /// In a `<style>` element: the engine fetches only what linked sheets
    /// declare.
    pub inline: bool,
    /// The file the engine asks for, when it asks for one.
    pub fetched: Option<String>,
    /// Kinds of its sources, in order (`woff2`, `ttf?query`, `data`,
    /// `local`…).
    pub sources: Vec<String>,
    /// The engine asks for the file somewhere else than Chrome does: it
    /// resolves the URL against the document, CSS against the sheet.
    pub wrong_address: bool,
}

impl Face {
    /// Fills in [`Face::wrong_address`] for a rule of the sheet at `sheet`.
    pub fn note_address(&mut self, sheet: &str, document: Option<&Url>) {
        let (Some(file), Ok(sheet), Some(document)) = (&self.fetched, Url::parse(sheet), document)
        else {
            return;
        };
        let resolved = |base: &Url| base.resolve(file).ok().map(|url| url.to_string());
        self.wrong_address = resolved(&sheet) != resolved(document);
    }
}

/// The `@font-face` rules of `css`, as the engine's own scan finds them.
pub fn faces(css: &str, inline: bool) -> Vec<Face> {
    font_face_blocks(css)
        .into_iter()
        .filter_map(|block| {
            Some(Face {
                family: family_descriptor(block)?,
                inline,
                fetched: (!inline).then(|| font_face_url(block)).flatten(),
                sources: source_kinds(block),
                wrong_address: false,
            })
        })
        .collect()
}

fn family_descriptor(block: &str) -> Option<String> {
    let lower = block.to_ascii_lowercase();
    let at = lower.find("font-family")? + "font-family".len();
    let value = block[at..].trim_start().strip_prefix(':')?;
    let value = value.split([';', '}']).next()?.trim();
    let name = value.trim_matches(['"', '\'']).trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn source_kinds(block: &str) -> Vec<String> {
    let lower = block.to_ascii_lowercase();
    let mut kinds = Vec::new();
    let mut rest = lower.as_str();
    loop {
        let (url, local) = (rest.find("url("), rest.find("local("));
        let (at, is_local) = match (url, local) {
            (Some(u), Some(l)) if l < u => (l, true),
            (Some(u), _) => (u, false),
            (None, Some(l)) => (l, true),
            (None, None) => return kinds,
        };
        let body = &rest[at..];
        let open = body.find('(').map_or(0, |i| i + 1);
        let body = body[open..].trim_start();
        let (inner, after) = match body.chars().next() {
            Some(quote @ ('"' | '\'')) => body[1..].split_once(quote),
            _ => body.split_once(')'),
        }
        .unwrap_or((body, ""));
        kinds.push(if is_local {
            "local".into()
        } else {
            url_kind(inner.trim())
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

const LEADS: [(Leads, &str); 7] = [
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
    /// Every installed family.
    pub installed: Vec<String>,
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
                .collect();
            let leads = if !declared.is_empty() {
                if declared.iter().all(|face| face.fetched.is_none()) {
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
            } else if has(&self.installed, name) {
                Leads::System
            } else {
                continue;
            };
            return (leads, name);
        }
        (Leads::Nothing, "")
    }
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// How many characters (white space left out) each `font-family` list
/// covers, in the elements that have a box.
pub fn text_by_list(root: &StyledNode) -> BTreeMap<Vec<String>, usize> {
    let mut lists = BTreeMap::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if matches!(node.value("display"), Some(Value::Keyword(k)) if k == "none") {
            continue;
        }
        if let NodeType::Text(text) = &node.node_type {
            let chars = text.chars().filter(|c| !c.is_whitespace()).count();
            if chars > 0 {
                *lists.entry(list_of(node)).or_insert(0) += chars;
            }
        }
        stack.extend(node.children.iter());
    }
    lists
}

fn list_of(node: &StyledNode) -> Vec<String> {
    match node.value("font-family") {
        Some(Value::FontFamilies(names)) => names.clone(),
        Some(Value::Keyword(name)) => vec![name.clone()],
        _ => Vec::new(),
    }
}

/// `fonts.txt`: a line to add up over sites, then the rules, the loaded
/// files' names and the lists by how much text they cover.
pub fn render(known: &Known, lists: &BTreeMap<Vec<String>, usize>) -> String {
    let mut by_lead: BTreeMap<Leads, usize> = BTreeMap::new();
    for (list, chars) in lists {
        *by_lead.entry(known.leads(list).0).or_insert(0) += chars;
    }
    let mut out = format!("fonts\tchars={}", lists.values().sum::<usize>());
    for (lead, label) in LEADS {
        let _ = write!(out, "\t{label}={}", by_lead.get(&lead).unwrap_or(&0));
    }
    out.push_str("\n\n=== @font-face (where, name, file asked for, sources) ===\n");
    for face in &known.faces {
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}",
            if face.inline { "style" } else { "link" },
            face.family,
            face.fetched.as_deref().unwrap_or("-"),
            face.sources.join(","),
        );
    }
    out.push_str("\n=== names inside the loaded files ===\n");
    for name in &known.page {
        let _ = writeln!(out, "{name}");
    }
    out.push_str("\n=== font-family lists (chars, leads to, name, list) ===\n");
    let mut rows: Vec<_> = lists.iter().collect();
    rows.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (list, chars) in rows {
        let (lead, name) = known.leads(list);
        let label = LEADS
            .iter()
            .find(|(l, _)| *l == lead)
            .map_or("", |(_, label)| label);
        let _ = writeln!(out, "{chars}\t{label}\t{name}\t{}", list.join(", "));
    }
    out
}
