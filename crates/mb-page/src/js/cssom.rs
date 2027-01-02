// CSSOM rule lists of `<style>` sheets (compat round 7 2f —
// docs/compat-round7.md "2f").
//
// `style.sheet.cssRules` is the sheet's top-level rules, each as its source
// text (`cssText` — not re-serialized). `insertRule` / `deleteRule` edit
// that list, and the edited list *is* the sheet the cascade sees: the
// sheet list (`sheet_list.rs`) takes a `<style>`'s text from here while the
// edits stand. That is the CSS-in-JS "speedy" path: styled-components
// rehydrates by removing its server-rendered `<style data-styled>` and
// inserting every rule into its own empty `<style>` (bbc); emotion inserts
// at `cssRules.length`.
//
// Reading `cssRules` only splits the text; the text stays the sheet until
// an edit. An edit list remembers the element text it was split from. When the text
// changes (`textContent = …`, a text node added) the sheet is that new text
// again and the edits are gone — Chrome makes a new sheet then too.
//
// `<link>` sheets stay read-only (`insertion_boot.js`).

use std::collections::HashMap;

use crate::dom::{Document, NodeId, NodeType};

/// Rules one `<style>` sheet may hold through `insertRule` (a page loop
/// can't grow it without bound).
pub(crate) const MAX_RULES_PER_SHEET: usize = 100_000;

/// One `<style>`'s edited rule list.
pub(crate) struct CssomSheet {
    /// The element text the list was split from.
    base: String,
    rules: Vec<String>,
    /// An `insertRule` / `deleteRule` changed the list. Until then the
    /// list is only a reading (`cssRules`) and the text stays the sheet.
    edited: bool,
}

/// Every `<style>` sheet with a materialized rule list, by node.
#[derive(Default)]
pub(crate) struct CssomSheets {
    sheets: HashMap<u32, CssomSheet>,
}

/// Why an edit failed (the JS side throws the DOM error of that name).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum EditError {
    IndexSize,
    Syntax,
    Quota,
}

impl EditError {
    /// The hook's code (negative; a success is the index, ≥ 0).
    pub(crate) fn code(&self) -> i32 {
        match self {
            EditError::IndexSize => -1,
            EditError::Syntax => -2,
            EditError::Quota => -3,
        }
    }
}

impl CssomSheets {
    /// The sheet's rules while edits stand on text that is still `text`,
    /// else `None` — the text is the sheet.
    pub(crate) fn rules(&self, node: NodeId, text: &str) -> Option<&[String]> {
        self.sheets
            .get(&node.raw())
            .filter(|sheet| sheet.edited && sheet.base == text)
            .map(|sheet| sheet.rules.as_slice())
    }

    /// The sheet for `text`, its list split from it when there is none (or
    /// the text moved on).
    fn list(&mut self, node: NodeId, text: String) -> &mut CssomSheet {
        let sheet = self.sheets.entry(node.raw()).or_insert_with(|| CssomSheet {
            base: String::new(),
            rules: Vec::new(),
            edited: false,
        });
        if sheet.base != text {
            sheet.rules = split_rules(&text);
            sheet.base = text;
            sheet.edited = false;
        }
        sheet
    }

    pub(crate) fn len(&mut self, node: NodeId, text: String) -> usize {
        self.list(node, text).rules.len()
    }

    pub(crate) fn rule(&mut self, node: NodeId, text: String, index: usize) -> Option<String> {
        self.list(node, text).rules.get(index).cloned()
    }

    /// CSSOM `insertRule`: `rule` must be exactly one rule; `index` at
    /// most the length. Returns the index.
    pub(crate) fn insert(
        &mut self,
        node: NodeId,
        text: String,
        rule: &str,
        index: usize,
    ) -> Result<usize, EditError> {
        let mut parsed = split_rules(rule);
        if parsed.len() != 1 {
            return Err(EditError::Syntax);
        }
        let sheet = self.list(node, text);
        if index > sheet.rules.len() {
            return Err(EditError::IndexSize);
        }
        if sheet.rules.len() >= MAX_RULES_PER_SHEET {
            return Err(EditError::Quota);
        }
        sheet.rules.insert(index, parsed.remove(0));
        sheet.edited = true;
        Ok(index)
    }

    /// CSSOM `deleteRule`.
    pub(crate) fn delete(
        &mut self,
        node: NodeId,
        text: String,
        index: usize,
    ) -> Result<(), EditError> {
        let sheet = self.list(node, text);
        if index >= sheet.rules.len() {
            return Err(EditError::IndexSize);
        }
        sheet.rules.remove(index);
        sheet.edited = true;
        Ok(())
    }
}

/// A `<style>`'s sheet text: its direct Text children (how `textContent =
/// …` / `appendChild(textNode)` land CSS — the sheet list's reading).
pub(crate) fn style_text(document: &Document, id: NodeId) -> String {
    let mut text = String::new();
    if let Some(node) = document.get(id) {
        for child in &node.children {
            if let Some(NodeType::Text(chunk)) = document.get(*child).map(|n| &n.node_type) {
                text.push_str(chunk);
            }
        }
    }
    text
}

/// The top-level rules of a sheet's text, each as its source slice
/// (trimmed): a `{…}` block with its prelude, or an at-statement up to its
/// `;`. Comments between rules and stray `}` are dropped; a block left
/// open at the end runs to the end and is closed there, as CSS does at EOF: the
/// rule after it must not end up inside. A trailing
/// prelude with no block is not a rule.
pub(crate) fn split_rules(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    // The closing token of each block that is open.
    let mut open: Vec<char> = Vec::new();
    // What ends the comment, string or escape that the text breaks off in.
    let mut cut_off = String::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let end = text[i + 2..].find("*/");
                if end.is_none() {
                    cut_off.push_str("*/");
                }
                i = end.map_or(bytes.len(), |end| i + 2 + end + 2);
                continue;
            }
            quote @ (b'"' | b'\'') => {
                start.get_or_insert(i);
                i += 1;
                // (A line's end ends a string that is not closed.)
                while i < bytes.len() && bytes[i] != quote && bytes[i] != b'\n' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                if i > bytes.len() {
                    cut_off.push('\\');
                }
                if i >= bytes.len() {
                    cut_off.push(char::from(quote));
                }
            }
            b'\\' => {
                start.get_or_insert(i);
                i += 1;
                if i == bytes.len() {
                    cut_off.push('\\');
                }
            }
            b'{' => {
                start.get_or_insert(i);
                open.push('}');
            }
            bracket @ (b'(' | b'[') => {
                start.get_or_insert(i);
                open.push(if bracket == b'(' { ')' } else { ']' });
            }
            closer @ (b')' | b']' | b'}') => {
                let closes = open.last() == Some(&char::from(closer));
                if closes {
                    open.pop();
                }
                if closer != b'}' {
                    start.get_or_insert(i);
                } else if closes
                    && open.is_empty()
                    && let Some(s) = start.take()
                {
                    out.push(text[s..=i].trim().to_string());
                }
            }
            b';' if open.is_empty() => {
                if let Some(s) = start.take() {
                    out.push(text[s..=i].trim().to_string());
                }
            }
            c if c.is_ascii_whitespace() => {}
            _ => {
                start.get_or_insert(i);
            }
        }
        i += 1;
    }
    if open.contains(&'}')
        && let Some(s) = start
    {
        let mut rule = text[s..].trim_start().to_string();
        rule.push_str(&cut_off);
        rule.extend(open.iter().rev());
        out.push(rule);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_rules_keeps_blocks_statements_and_nesting() {
        assert_eq!(
            split_rules(
                "/* c */ @import url(a.css);\n.a{color:red}\n@media (min-width:1px){.b{x:1}.c{y:2}}\
                 \n}  .d[title=\"}{;\"]{content:'}'} @font-face{src:url(x)"
            ),
            vec![
                "@import url(a.css);",
                ".a{color:red}",
                "@media (min-width:1px){.b{x:1}.c{y:2}}",
                ".d[title=\"}{;\"]{content:'}'}",
                "@font-face{src:url(x)}",
            ]
        );
        // What breaks off ends where it does, so the rule after it is apart.
        for (cut, whole) in [
            ("a{b:c", "a{b:c}"),
            ("@media x{a{b:calc(1px", "@media x{a{b:calc(1px)}}"),
            ("a{b:'c", "a{b:'c'}"),
            ("a{b:'c\\", "a{b:'c\\\\'}"),
            ("a{b:c /* d", "a{b:c /* d*/}"),
            ("a{b:c\\", "a{b:c\\\\}"),
        ] {
            assert_eq!(split_rules(cut), [whole]);
            assert_eq!(split_rules(&format!("{whole} z{{}}")).len(), 2, "{whole}");
        }
        assert!(split_rules("  /* only */ ").is_empty());
        assert!(split_rules(".a").is_empty());
        assert_eq!(split_rules(".a{}.b{}").len(), 2);
    }

    #[test]
    fn edits_stand_until_the_text_changes() {
        let mut sheets = CssomSheets::default();
        let node = NodeId::from_raw(7);
        assert_eq!(sheets.len(node, ".a{}".into()), 1);
        // Read only: the text is still the sheet.
        assert!(sheets.rules(node, ".a{}").is_none());
        assert_eq!(sheets.insert(node, ".a{}".into(), ".b{}", 1), Ok(1));
        assert_eq!(sheets.insert(node, ".a{}".into(), ".c{}", 0), Ok(0));
        assert_eq!(
            sheets.rules(node, ".a{}").unwrap(),
            &[".c{}".to_string(), ".a{}".into(), ".b{}".into()]
        );
        assert_eq!(
            sheets.insert(node, ".a{}".into(), ".x{}", 9),
            Err(EditError::IndexSize)
        );
        assert_eq!(
            sheets.insert(node, ".a{}".into(), ".x{} .y{}", 0),
            Err(EditError::Syntax)
        );
        assert_eq!(
            sheets.insert(node, ".a{}".into(), "", 0),
            Err(EditError::Syntax)
        );
        assert_eq!(sheets.delete(node, ".a{}".into(), 1), Ok(()));
        assert_eq!(
            sheets.delete(node, ".a{}".into(), 5),
            Err(EditError::IndexSize)
        );
        assert_eq!(sheets.rule(node, ".a{}".into(), 1).as_deref(), Some(".b{}"));
        // New text: the sheet is that text again.
        assert!(sheets.rules(node, ".z{}").is_none());
        assert_eq!(sheets.len(node, ".z{}".into()), 1);
        assert!(sheets.rules(node, ".z{}").is_none());
    }
}
