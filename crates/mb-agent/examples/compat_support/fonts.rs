// Which fonts a page asks for by name, and what the engine has under those
// names (docs/font-family.md).
//
// The engine takes the first name of a `font-family` list that is there. This
// says how much text of a page each kind of name covers:
// a web font that is loaded, one that isn't (and why), a font of the system,
// a generic. Survey only — nothing in the browser reads it.

use std::{collections::BTreeMap, fmt::Write as _};

use mb_page::{
    css::{self, FontSource, Value},
    dom::NodeType,
    style::StyledNode,
};

/// Where a rule was declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sheet {
    /// A `<link>` sheet the document came with.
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
    /// The first file the engine asks for, as it is written, when it asks
    /// for one.
    pub asked: Option<String>,
    /// Kinds of its sources, in order (`woff2`, `ttf?query`, `data`,
    /// `local`…).
    pub sources: Vec<String>,
}

/// The `@font-face` rules of `css` that have a name, under any `@media`.
pub fn faces(css: &str, sheet: Sheet) -> Vec<Face> {
    let parsed = css::parse(css).unwrap_or_default();
    let kind = |source: &FontSource| match source {
        FontSource::Local(_) => "local".into(),
        FontSource::Url { url, .. } => url_kind(url),
    };
    let rules = parsed.font_faces.iter().map(|rule| Face {
        family: rule.face.family.clone(),
        sheet,
        asked: rule.sources.iter().find_map(|source| match source {
            FontSource::Url { url, .. } if source.is_readable() => {
                // Not the whole file, for one that is in the address.
                Some(if css::is_data_url(url) {
                    "data:".into()
                } else {
                    url.clone()
                })
            }
            _ => None,
        }),
        sources: rule.sources.iter().map(kind).collect(),
    });
    rules.collect()
}

fn url_kind(url: &str) -> String {
    let url = url.to_ascii_lowercase();
    if url.starts_with("data:") {
        return "data".into();
    }
    let path = url.split(['?', '#']).next().unwrap_or(&url);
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
    /// A declared web font the engine has.
    Page,
    /// One whose file the engine asked for in vain.
    PageMissing,
    /// One that comes in a format the engine doesn't ask for.
    PageNotFetched,
    /// A font of the machine.
    System,
    /// `serif`, `sans-serif`, `monospace`, `system-ui`…
    Generic,
    /// No name in the list, or none that exists.
    Nothing,
}

const LEADS: [(Leads, &str); 7] = [
    (Leads::PageLocal, "page-local"),
    (Leads::Page, "page"),
    (Leads::PageMissing, "page-missing"),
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
    "math",
    "-apple-system",
    "blinkmacsystemfont",
];

/// What a page's names are looked up in. Names compare without case, as CSS
/// compares them.
pub struct Known {
    pub faces: Vec<Face>,
    /// The rules' names the engine has a file for.
    pub page: Vec<String>,
    /// The ones it has a font of the machine for (`local()`).
    pub local: Vec<String>,
    /// Families of the machine's fonts.
    pub system: Vec<String>,
}

impl Known {
    /// The name `list` leads to, and how.
    pub fn leads<'l>(&self, list: &'l [String]) -> (Leads, &'l str) {
        let has = |names: &[String], name: &str| names.iter().any(|n| same_name(n, name));
        for name in list {
            let mut files = self
                .faces
                .iter()
                .filter(|face| same_name(&face.family, name))
                // Only `local()`: without that font it is as if the rule
                // weren't there.
                .filter(|face| face.sources.iter().any(|kind| kind != "local"))
                .peekable();
            let leads = if has(&self.local, name) {
                Leads::PageLocal
            } else if has(&self.page, name) {
                Leads::Page
            } else if files.peek().is_some() {
                if files.any(|face| face.asked.is_some()) {
                    Leads::PageMissing
                } else {
                    Leads::PageNotFetched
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
/// CJK ones among them), then the rules, the names there is a font for and
/// the lists by how much text they cover.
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
            face.asked.as_deref().unwrap_or("-"),
            face.sources.join(","),
        );
    }
    out.push_str("\n=== names of the loaded fonts ===\n");
    for name in known.page.iter().chain(&known.local) {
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
