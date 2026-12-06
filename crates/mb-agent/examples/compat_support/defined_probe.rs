// Compat round 4 step 4 P (docs/compat-round4.md "4단계 구현 메모" — N5):
// what `:defined` would do to the observation, measured before it exists.
//
// The engine drops every rule naming `:defined` today (unsupported
// pseudo-class). This what-if rewrites the page's CSS so those rules parse —
// `:not(:defined)` → `[data-mb-p-undef]`, any other `:defined` →
// `:not([data-mb-p-undef])` (same specificity as the pseudo-class) — and
// observes the page twice:
//   나 (always true): no element carries the marker;
//   가 (spec): every connected custom element that is not defined at the
//             end of the load (`customElements.get(name)` empty) carries it.
// Runs last in the probe (after every other file and column is fixed): it
// mutates the document and the parsed sheets.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
};

use mb_agent::{AgentBrowser, Observation};
use mb_page::{
    css::{self, Value},
    dom::{Document, NodeId, NodeType},
    net, style,
};

pub const MARK: &str = "data-mb-p-undef";

/// Names a valid custom element name may not take (HTML "valid custom
/// element name" — SVG / MathML elements with a hyphen).
const RESERVED: [&str; 8] = [
    "annotation-xml",
    "color-profile",
    "font-face",
    "font-face-src",
    "font-face-uri",
    "font-face-format",
    "font-face-name",
    "missing-glyph",
];

#[derive(Default)]
pub struct DefinedProbe {
    /// Source rules whose selector names `:defined` (any `@media` depth;
    /// rules holding nested blocks — CSS nesting, D7 — not counted).
    pub rules: usize,
    /// … of which pair `:not(:defined)` with `visibility:hidden`,
    /// `display:none` or `opacity:0`.
    pub hide_rules: usize,
    /// … of which parse once `:defined` does (nothing else blocks them).
    pub hide_live: usize,
    /// Connected custom elements not defined at the end of the load.
    pub undef_ce: usize,
    pub undef_tags: usize,
    /// Elements the live hide rules match in 가, and how many of them are
    /// undefined custom elements themselves.
    pub matched: usize,
    pub matched_ce: usize,
    /// Matched elements that are rendered (styled, not `visibility`-hidden)
    /// in 나 — what 가 would hide.
    pub matched_rendered: usize,
    /// Observed elements (whole page) current → 나.
    pub na_plus: usize,
    pub na_minus: usize,
    /// Observed elements 나 → 가.
    pub ga_lost: usize,
    pub ga_gained: usize,
    /// … of the lost, those under an undefined custom element whose tag is
    /// in a module script or in no script on a page with module scripts
    /// (D3 — modules don't run).
    pub ga_lost_d3: usize,
    /// Module scripts on the page: `cached/total`.
    pub modules: String,
    pub text: String,
}

struct ScannedRule {
    at: Vec<String>,
    prelude: String,
    block: String,
}

/// Every qualified rule whose prelude names `:defined`, with its `@`-rule
/// context. A tiny brace scanner (comments and strings skipped): the real
/// parser drops these rules, so the report can't give the declarations.
fn scan_rules(css: &str, nested_skipped: &mut usize) -> Vec<ScannedRule> {
    let bytes = css.as_bytes();
    let mut out = Vec::new();
    let mut at: Vec<String> = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = css[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |p| i + 2 + p + 2);
                continue;
            }
            b'"' | b'\'' => {
                i = skip_string(bytes, i);
                continue;
            }
            b';' => start = i + 1,
            b'}' => {
                at.pop();
                start = i + 1;
            }
            b'{' => {
                let prelude = css[start..i].trim().to_string();
                if prelude.starts_with('@') {
                    at.push(prelude);
                    start = i + 1;
                } else {
                    let end = block_end(bytes, i + 1);
                    let block = &css[i + 1..end.min(bytes.len())];
                    if prelude.to_ascii_lowercase().contains(":defined") {
                        if block.contains('{') {
                            *nested_skipped += 1;
                        } else {
                            out.push(ScannedRule {
                                at: at.clone(),
                                prelude: prelude.clone(),
                                block: block.trim().to_string(),
                            });
                        }
                    }
                    i = end + 1;
                    start = i;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn skip_string(bytes: &[u8], open: usize) -> usize {
    let quote = bytes[open];
    let mut i = open + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b if b == quote => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

/// Index of the `}` closing the block whose body starts at `from`.
fn block_end(bytes: &[u8], from: usize) -> usize {
    let mut depth = 0usize;
    let mut i = from;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let rest = &bytes[i + 2..];
                i = rest
                    .windows(2)
                    .position(|w| w == b"*/")
                    .map_or(bytes.len(), |p| i + 2 + p + 2);
                continue;
            }
            b'"' | b'\'' => {
                i = skip_string(bytes, i);
                continue;
            }
            b'{' => depth += 1,
            b'}' if depth == 0 => return i,
            b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// `:not(:defined)` → marker, other `:defined` → not-marker (ASCII case
/// insensitive; the rest of the text untouched).
pub fn rewrite(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut from = 0;
    while let Some(p) = lower[from..].find(":defined").map(|p| p + from) {
        let not_start = p.checked_sub(5).filter(|&s| &lower[s..p] == ":not(");
        match not_start {
            Some(s) if lower[p + 8..].starts_with(')') && s >= last => {
                out.push_str(&text[last..s]);
                let _ = write!(out, "[{MARK}]");
                last = p + 9;
            }
            _ => {
                out.push_str(&text[last..p]);
                let _ = write!(out, ":not([{MARK}])");
                last = p + 8;
            }
        }
        from = last;
    }
    out.push_str(&text[last..]);
    out
}

fn hides(block: &str) -> bool {
    block.split(';').any(|decl| {
        let Some((name, value)) = decl.split_once(':') else {
            return false;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.to_ascii_lowercase();
        let value = value.split('!').next().unwrap_or("").trim().to_string();
        match name.as_str() {
            "visibility" => value == "hidden",
            "display" => value == "none",
            "opacity" => value
                .trim_end_matches('%')
                .parse::<f32>()
                .is_ok_and(|v| v == 0.0),
            _ => false,
        }
    })
}

fn is_custom_name(tag: &str) -> bool {
    tag.contains('-')
        && tag.starts_with(|c: char| c.is_ascii_lowercase())
        && !tag.chars().any(|c| c.is_ascii_uppercase())
        && !RESERVED.contains(&tag)
}

fn walk_elements(document: &Document, mut f: impl FnMut(NodeId, &str)) {
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(element) = &node.node_type {
            f(id, &element.tag_name);
            stack.extend(node.children.iter().rev().copied());
        }
    }
}

fn text_children(document: &Document, id: NodeId) -> Vec<(NodeId, String)> {
    document.get(id).map_or_else(Vec::new, |node| {
        node.children
            .iter()
            .filter_map(|&c| match document.get(c).map(|n| &n.node_type) {
                Some(NodeType::Text(t)) => Some((c, t.clone())),
                _ => None,
            })
            .collect()
    })
}

fn is_classic(type_attr: Option<&str>) -> bool {
    let Some(t) = type_attr.map(|t| t.trim().to_ascii_lowercase()) else {
        return true;
    };
    t.is_empty() || t.contains("javascript") || t.contains("ecmascript") || t.contains("jscript")
}

fn js_string_list(items: &[String]) -> String {
    let quoted: Vec<String> = items
        .iter()
        .map(|s| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    format!("[{}]", quoted.join(","))
}

fn js(browser: &mut AgentBrowser, source: &str) -> String {
    let value = browser.state_mut().js.execute(source).unwrap_or_default();
    value.trim().trim_matches('"').to_string()
}

fn ids(observation: &Observation) -> BTreeMap<NodeId, String> {
    observation
        .elements
        .iter()
        .map(|e| {
            let name: String = e.name.split_whitespace().collect::<Vec<_>>().join(" ");
            let name: String = name.chars().take(100).collect();
            (e.id, format!("{}\t{name}", e.role.as_str()))
        })
        .collect()
}

/// Styled node id → `visibility`-hidden (inherited), for every node in the
/// styled tree (`display: none` subtrees aren't there).
fn styled_visibility(root: &style::StyledNode) -> HashMap<NodeId, bool> {
    let mut out = HashMap::new();
    let mut stack = vec![(root, false)];
    while let Some((node, inherited)) = stack.pop() {
        let hidden = match node.value("visibility") {
            Some(Value::Keyword(k)) if k == "hidden" || k == "collapse" => true,
            Some(Value::Keyword(k)) if k == "visible" => false,
            _ => inherited,
        };
        out.insert(node.node_id, hidden);
        stack.extend(node.children.iter().map(|child| (child, hidden)));
    }
    out
}

fn styled_ids_with_z(root: &style::StyledNode, z: f32) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if matches!(node.value("z-index"), Some(Value::Number(n)) if *n == z) {
            out.push(node.node_id);
        }
        stack.extend(node.children.iter());
    }
    out
}

pub fn run(
    browser: &mut AgentBrowser,
    current: &Observation,
    external_css: &str,
    inline_css: &str,
    page_url: Option<&str>,
    media: (f32, f32),
) -> DefinedProbe {
    let mut p = DefinedProbe::default();
    let mut text = String::new();
    let _ = writeln!(
        text,
        "# compat round 4 step 4 P — :defined what-if (N5). 나 = always true, 가 = spec (undefined custom elements carry [{MARK}])"
    );

    // --- rules -----------------------------------------------------------
    let mut nested = 0;
    let mut rules = scan_rules(external_css, &mut nested);
    rules.extend(scan_rules(inline_css, &mut nested));
    p.rules = rules.len();
    let mut live_selectors: Vec<String> = Vec::new();
    let mut rule_lines = String::new();
    for rule in &rules {
        let negative = rule.prelude.to_ascii_lowercase().contains(":not(:defined)");
        if !(negative && hides(&rule.block)) {
            continue;
        }
        p.hide_rules += 1;
        let rewritten = rewrite(&rule.prelude);
        let live = css::parse(&format!("{rewritten} {{color:red}}"))
            .is_ok_and(|sheet| sheet.rules.len() == 1);
        if live {
            p.hide_live += 1;
            live_selectors.push(rewritten);
        }
        let at = if rule.at.is_empty() {
            String::new()
        } else {
            format!("[{}] ", rule.at.join(" › "))
        };
        let _ = writeln!(
            rule_lines,
            "  {}\t{at}{} {{ {} }}",
            if live { "live" } else { "still-dropped" },
            clip(&one_line(&rule.prelude), 200),
            clip(&one_line(&rule.block), 160)
        );
    }
    let _ = writeln!(
        text,
        "\nrules naming :defined: {} (nested-block rules skipped: {nested})\nhide rules (:not(:defined) + visibility:hidden|display:none|opacity:0): {}, live once :defined parses: {}",
        p.rules, p.hide_rules, p.hide_live
    );
    text.push_str(&rule_lines);
    let _ = writeln!(text, "other :defined rules:");
    for rule in &rules {
        let negative = rule.prelude.to_ascii_lowercase().contains(":not(:defined)");
        if negative && hides(&rule.block) {
            continue;
        }
        let _ = writeln!(
            text,
            "  {} {{ {} }}",
            clip(&one_line(&rule.prelude), 200),
            clip(&one_line(&rule.block), 160)
        );
    }

    // --- undefined custom elements and the scripts that name them ---------
    let doc_rc = browser.state().parsed_document.clone();
    let mut by_tag: BTreeMap<String, Vec<NodeId>> = BTreeMap::new();
    let mut scripts: Vec<(bool, Option<String>, String)> = Vec::new(); // (module, src, inline)
    {
        let document = doc_rc.borrow();
        walk_elements(&document, |id, tag| {
            let tag = tag.to_string();
            if is_custom_name(&tag) {
                by_tag.entry(tag.clone()).or_default().push(id);
            }
            if tag.eq_ignore_ascii_case("script") {
                let attrs = &document.get(id).and_then(|n| match &n.node_type {
                    NodeType::Element(e) => Some(e.attributes.clone()),
                    NodeType::Text(_) | NodeType::Comment(_) | NodeType::DocumentFragment => None,
                });
                let Some(attrs) = attrs else { return };
                let type_attr = attrs.get("type").map(String::as_str);
                let module = type_attr.is_some_and(|t| t.trim().eq_ignore_ascii_case("module"));
                if module || is_classic(type_attr) {
                    let inline: String = text_children(&document, id)
                        .into_iter()
                        .map(|(_, t)| t)
                        .collect();
                    scripts.push((module, attrs.get("src").cloned(), inline));
                }
            }
        });
    }
    let tags: Vec<String> = by_tag.keys().cloned().collect();
    let defined: HashSet<String> = js(
        browser,
        &format!(
            "(function(){{var t={};var o=[];for(var i=0;i<t.length;i++){{try{{if(customElements.get(t[i]))o.push(t[i]);}}catch(e){{}}}}return o.join(' ');}})()",
            js_string_list(&tags)
        ),
    )
    .split_whitespace()
    .map(str::to_string)
    .collect();
    let undefined: BTreeMap<String, Vec<NodeId>> = by_tag
        .into_iter()
        .filter(|(tag, _)| !defined.contains(tag))
        .collect();
    p.undef_tags = undefined.len();
    p.undef_ce = undefined.values().map(Vec::len).sum();

    let base = page_url.and_then(|u| net::Url::parse(u).ok());
    let (mut module_total, mut module_cached) = (0, 0);
    let mut module_src = String::new();
    let mut classic_src = String::new();
    for (module, src, inline) in &scripts {
        let body = match src {
            Some(src) => {
                if *module {
                    module_total += 1;
                }
                let loaded = base
                    .as_ref()
                    .and_then(|b| b.resolve(src).ok())
                    .and_then(|u| net::load_script(&u).ok());
                if loaded.is_some() && *module {
                    module_cached += 1;
                }
                loaded.unwrap_or_default()
            }
            None => {
                if *module {
                    module_total += 1;
                    module_cached += 1;
                }
                inline.clone()
            }
        };
        let into = if *module {
            &mut module_src
        } else {
            &mut classic_src
        };
        into.push_str(&body);
        into.push('\n');
    }
    p.modules = format!("{module_cached}/{module_total}");
    let names = |source: &str, tag: &str| {
        ["\"", "'", "`"]
            .iter()
            .any(|q| source.contains(&format!("{q}{tag}{q}")))
    };
    let category: BTreeMap<String, &'static str> = undefined
        .keys()
        .map(|tag| {
            let in_module = names(&module_src, tag);
            let in_classic = names(&classic_src, tag);
            let cat = match (in_module, in_classic) {
                (true, true) => "both",
                (true, false) => "module",
                (false, true) => "classic",
                (false, false) if module_total > 0 => "unseen-modpage",
                (false, false) => "unseen",
            };
            (tag.clone(), cat)
        })
        .collect();

    // --- scenario 나: rewritten sheets, no marker -------------------------
    // The linked sheets are rewritten at their source (compat round 5
    // 3c2: the cascade's sheets are one per `<style>`/`<link>`, document
    // order — there is no single external sheet to replace).
    browser.state_mut().rewrite_link_sheets(rewrite);
    {
        let mut document = doc_rc.borrow_mut();
        let mut style_texts = Vec::new();
        walk_elements(&document, |id, tag| {
            if tag.eq_ignore_ascii_case("style") {
                style_texts.push(id);
            }
        });
        for id in style_texts {
            for (child, t) in text_children(&document, id) {
                if t.to_ascii_lowercase().contains(":defined") {
                    document.set_text(child, rewrite(&t));
                }
            }
        }
        document.touch();
    }
    let na = browser.full_snapshot();
    let media_ctx = css::media::MediaContext::new(media.0, media.1);
    let na_visibility = {
        let document = doc_rc.borrow();
        document.roots().last().map_or_else(HashMap::new, |&root| {
            styled_visibility(&style::style_tree_with_state(
                &document,
                root,
                &browser.state().parsed_stylesheets,
                style::InteractionState::default(),
                &media_ctx,
            ))
        })
    };

    // --- scenario 가: mark the undefined custom elements ------------------
    let marked: HashMap<NodeId, String> = undefined
        .iter()
        .flat_map(|(tag, list)| list.iter().map(move |&id| (id, tag.clone())))
        .collect();
    {
        let mut document = doc_rc.borrow_mut();
        for &id in marked.keys() {
            if let Some(element) = document.element_data_mut(id) {
                element.attributes.insert(MARK.into(), String::new());
            }
        }
        document.touch();
    }
    let ga = browser.full_snapshot();

    // Matched elements: querySelectorAll (whole tree), then the styled tree
    // (a sentinel sheet with only the live hide selectors, nothing else).
    let counts = js(
        browser,
        &format!(
            "(function(){{var s={};var seen=new Set();var ce=0;for(var i=0;i<s.length;i++){{var l;try{{l=document.querySelectorAll(s[i]);}}catch(e){{continue;}}for(var j=0;j<l.length;j++){{var e=l[j];if(seen.has(e))continue;seen.add(e);if(e.hasAttribute('{MARK}'))ce++;}}}}return seen.size+' '+ce;}})()",
            js_string_list(&live_selectors)
        ),
    );
    let mut counts = counts.split_whitespace().map(|n| n.parse().unwrap_or(0));
    p.matched = counts.next().unwrap_or(0);
    p.matched_ce = counts.next().unwrap_or(0);
    const SENTINEL: f32 = 987_654.0;
    let sentinel_css: String = live_selectors
        .iter()
        .map(|s| format!("{s} {{z-index:{SENTINEL}}}\n"))
        .collect();
    let sentinel = css::parse(&sentinel_css).unwrap_or_default();
    let matched_styled = {
        let document = doc_rc.borrow();
        document.roots().last().map_or_else(Vec::new, |&root| {
            styled_ids_with_z(
                &style::style_tree_with_state(
                    &document,
                    root,
                    std::slice::from_ref(&sentinel),
                    style::InteractionState::default(),
                    &media_ctx,
                ),
                SENTINEL,
            )
        })
    };
    p.matched_rendered = matched_styled
        .iter()
        .filter(|id| na_visibility.get(id) == Some(&false))
        .count();

    // --- diffs --------------------------------------------------------------
    let cur_ids = ids(current);
    let na_ids = ids(&na);
    let ga_ids = ids(&ga);
    let plus: Vec<&String> = na_ids
        .iter()
        .filter(|(id, _)| !cur_ids.contains_key(id))
        .map(|(_, l)| l)
        .collect();
    let minus: Vec<&String> = cur_ids
        .iter()
        .filter(|(id, _)| !na_ids.contains_key(id))
        .map(|(_, l)| l)
        .collect();
    p.na_plus = plus.len();
    p.na_minus = minus.len();
    let document = doc_rc.borrow();
    let owner = |id: NodeId| -> Option<&String> {
        let mut at = Some(id);
        while let Some(cur) = at {
            if let Some(tag) = marked.get(&cur) {
                return Some(tag);
            }
            at = document.get(cur).and_then(|n| n.parent);
        }
        None
    };
    let mut lost_lines = String::new();
    let mut lost_by_tag: BTreeMap<String, usize> = BTreeMap::new();
    for (id, line) in &na_ids {
        if ga_ids.contains_key(id) {
            continue;
        }
        p.ga_lost += 1;
        let tag = owner(*id);
        let cat = tag.and_then(|t| category.get(t)).copied().unwrap_or("-");
        if matches!(cat, "module" | "unseen-modpage") {
            p.ga_lost_d3 += 1;
        }
        let label = tag.map_or("(no undefined ancestor)".to_string(), |t| {
            format!("{t} ({cat})")
        });
        *lost_by_tag.entry(label.clone()).or_default() += 1;
        let _ = writeln!(lost_lines, "  {line}\t{label}");
    }
    p.ga_gained = ga_ids.keys().filter(|id| !na_ids.contains_key(id)).count();

    let _ = writeln!(
        text,
        "\nundefined custom elements (connected, end of load): {} elements / {} tags · module scripts cached/total {}",
        p.undef_ce, p.undef_tags, p.modules
    );
    let matched_set: HashSet<NodeId> = matched_styled.iter().copied().collect();
    for (tag, list) in &undefined {
        let rendered = list
            .iter()
            .filter(|id| na_visibility.get(id) == Some(&false))
            .count();
        let hit = list.iter().filter(|id| matched_set.contains(id)).count();
        let _ = writeln!(
            text,
            "  {tag}\t{} elements\trendered in 나 {rendered}\tmatched by a live hide rule {hit}\t{}",
            list.len(),
            category.get(tag).copied().unwrap_or("-")
        );
    }
    let _ = writeln!(
        text,
        "\nmatched by live hide rules (가): {} elements, {} of them undefined custom elements; rendered in 나: {}",
        p.matched, p.matched_ce, p.matched_rendered
    );
    let _ = writeln!(
        text,
        "\ncurrent → 나 (observed elements, whole page): +{} −{}",
        p.na_plus, p.na_minus
    );
    for line in plus.iter().take(40) {
        let _ = writeln!(text, "  + {line}");
    }
    for line in minus.iter().take(40) {
        let _ = writeln!(text, "  - {line}");
    }
    let _ = writeln!(
        text,
        "\n나 → 가: lost {} (D3 = module | unseen-modpage: {}), gained {}",
        p.ga_lost, p.ga_lost_d3, p.ga_gained
    );
    for (label, n) in &lost_by_tag {
        let _ = writeln!(text, "  {n}\t{label}");
    }
    text.push_str("lost elements:\n");
    text.push_str(&lost_lines);
    p.text = text;
    p
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_string()
    } else {
        let cut: String = text.chars().take(limit).collect();
        format!("{cut}…")
    }
}
