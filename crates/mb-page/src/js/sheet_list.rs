// The document's author style sheets in document order (compat round 5
// step 3c2 — docs/compat-round5.md "3c2").
//
// The cascade used to get two sheets: every `<link>` sheet joined, then
// every `<style>` joined — so a `<style>` always beat a link of the same
// specificity, wherever each sat (google's head `<style>` hiding `.gb_R`
// beat the late `ogb_ss` link showing it). Now the list is the install-time
// base sheet (a test's CSS, a text document's — first) and then, in tree
// order, one sheet per `<style>` and one per active `<link
// rel=stylesheet>` (wrapped by its current `media`; skipped while it has
// `disabled` — 3c's rules). The cascade itself is unchanged: it already
// orders matches by (sheet, rule).
//
// Each sheet remembers its source, and a refresh re-parses only the sources
// that are new: the same `<style>` text, the same link sheet (`serial`) with
// the same `media` keep their parse. Both style passes use this: the view's
// (`BrowserState::parsed_stylesheets`) and `getComputedStyle`'s
// (`computed_style.rs`).

use crate::css;
use crate::dom::{Document, NodeId, NodeType};

use super::links::{LinkSheets, is_stylesheet_rel};

/// Where one sheet of the list comes from.
#[derive(Debug, Clone, PartialEq)]
enum Source {
    /// The base sheet, or a `<style>`'s text already wrapped by its
    /// `media`.
    Text(String),
    /// An active link sheet (`LinkSheet::serial`) under its `media` now.
    Link {
        node: u32,
        serial: u64,
        media: Option<String>,
    },
}

/// The sources the parsed sheets beside it were built from.
#[derive(Debug, Default)]
pub(crate) struct SheetList {
    sources: Vec<Source>,
}

impl SheetList {
    /// Forget every source: the next refresh parses everything.
    pub(crate) fn clear(&mut self) {
        self.sources.clear();
    }

    /// What the relative addresses in each sheet are relative to: a link
    /// sheet's URL, or `None` for the document's.
    pub(crate) fn addresses(&self, links: &LinkSheets) -> Vec<Option<String>> {
        let address = |source: &Source| match source {
            Source::Text(_) => None,
            Source::Link { node, .. } => links.by_node(*node).map(|sheet| sheet.url.clone()),
        };
        self.sources.iter().map(address).collect()
    }

    /// Bring `sheets` up to date with `document`: `base` first, then its
    /// `<style>` and stylesheet `<link>` sheets in tree order. Unchanged
    /// sources keep their parsed sheet. Returns whether `sheets` changed.
    pub(crate) fn refresh(
        &mut self,
        sheets: &mut Vec<css::Stylesheet>,
        base: &str,
        document: &Document,
        links: &LinkSheets,
    ) -> bool {
        let sources = sources(base, document, links);
        if sources == self.sources && sheets.len() == sources.len() {
            return false;
        }
        let old_sources = std::mem::take(&mut self.sources);
        let mut old: Vec<Option<css::Stylesheet>> = if old_sources.len() == sheets.len() {
            std::mem::take(sheets).into_iter().map(Some).collect()
        } else {
            Vec::new()
        };
        let mut fresh = Vec::with_capacity(sources.len());
        for (i, source) in sources.iter().enumerate() {
            // The same place first (the common case: nothing moved), then
            // anywhere unused.
            let reused = if old_sources.get(i) == Some(source) {
                old.get_mut(i).and_then(Option::take)
            } else {
                None
            }
            .or_else(|| {
                let j = old_sources
                    .iter()
                    .enumerate()
                    .position(|(j, s)| s == source && old.get(j).is_some_and(Option::is_some))?;
                old.get_mut(j).and_then(Option::take)
            });
            fresh.push(reused.unwrap_or_else(|| parse(source, links)));
        }
        *sheets = fresh;
        self.sources = sources;
        true
    }
}

fn parse(source: &Source, links: &LinkSheets) -> css::Stylesheet {
    let text = match source {
        Source::Text(text) => std::borrow::Cow::Borrowed(text.as_str()),
        Source::Link { node, media, .. } => match links.sheet(NodeId::from_raw(*node)) {
            Some(sheet) => css::media::scope_sheet(&sheet.css, media.as_deref()),
            None => std::borrow::Cow::Borrowed(""),
        },
    };
    css::parse(&text).unwrap_or_default()
}

/// The list's sources for `document` now.
fn sources(base: &str, document: &Document, links: &LinkSheets) -> Vec<Source> {
    let mut out = Vec::new();
    if !base.trim().is_empty() {
        out.push(Source::Text(base.to_string()));
    }
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        let NodeType::Element(element) = &node.node_type else {
            continue;
        };
        if element.tag_name.eq_ignore_ascii_case("style") {
            // A `<style>`'s sheet is the text of its direct Text children
            // (how `textContent = …` / `appendChild(textNode)` land CSS);
            // don't descend.
            let mut text = super::cssom::style_text(document, id);
            // While `insertRule` / `deleteRule` edits stand, the sheet is
            // the edited rule list (compat round 7 2f — `cssom.rs`).
            if let Some(rules) = links.cssom.rules(id, &text) {
                text = rules.join("\n");
            }
            if !text.trim().is_empty() {
                let media = element.attributes.get("media").map(String::as_str);
                out.push(Source::Text(
                    css::media::scope_sheet(&text, media).into_owned(),
                ));
            }
            continue;
        }
        if element.tag_name.eq_ignore_ascii_case("link")
            && is_stylesheet_rel(element.attributes.get("rel"))
            && !element.attributes.contains_key("disabled")
            && let Some(sheet) = links.sheet(id)
        {
            out.push(Source::Link {
                node: id.raw(),
                serial: sheet.serial,
                media: element.attributes.get("media").cloned(),
            });
        }
        stack.extend(node.children.iter().rev().copied());
    }
    out
}
