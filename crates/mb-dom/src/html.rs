// Phase 4.1: html5ever drives the actual tokeniser + tree-construction; this
// module is the thin glue that pumps the parser, then walks the resulting
// `markup5ever_rcdom::RcDom` tree into our `Document` arena.
//
// We pick between two of html5ever's entry points based on what the source
// explicitly wrote:
//   * If the source contains `<html>`, `<head>`, or `<body>` openers, we use
//     `parse_document` so those wrappers survive intact (tests style the
//     real `<body>` and read `document.body` / `document.head`). With
//     `<html` (every real page) the `<html>` element is the single root,
//     as in the spec tree; with only `<head>`/`<body>` those are the roots.
//     A source that opens with `<!DOCTYPE` counts as having written
//     `<html>` — the WPT style of `<!DOCTYPE html><title>…<style>…<div>`.
//   * Otherwise we use `parse_fragment` with a `<body>` context. The tree
//     builder is already in "in body" insertion mode, so siblings written
//     at the top of the source — including `<script>` and `<style>` — stay
//     siblings instead of getting hoisted into a synthetic `<head>`.

use crate::dom::{AttrMap, Document, NodeId};

use html5ever::tendril::TendrilSink;
use html5ever::tree_builder::TreeBuilderOpts;
use html5ever::{
    LocalName, ParseOpts, QualName, ns, parse_document as h5e_document,
    parse_fragment as h5e_fragment,
};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

/// Parser error — kept for source compatibility with the previous hand-rolled
/// parser. html5ever's whole point is permissive recovery, so we never produce
/// `Err` in practice; the type still exists because `navigation.rs` and
/// `js/element.rs` formatted error fields and we'd rather not churn callers
/// just to delete an unused branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub position: usize,
    pub message: String,
}

/// The deepest a node can sit in a parsed tree (counting the tree's root
/// as 1) — the document-wide cap, defined with its rationale in
/// [`crate::dom::MAX_DOM_DEPTH`]. The parser **flattens** at it: deeper
/// content is attached to the capped element's parent instead — a run of
/// siblings at the cap, in document order — the same idea as Blink/WebKit's
/// `kMaximumHTMLParserDOMTreeDepth` (512). Script mutations are refused
/// instead (`dom.rs`).
pub use crate::dom::MAX_DOM_DEPTH;

pub fn parse(source: &str) -> Result<Document, ParseError> {
    let mut document = Document::new();

    // A source that opens with a doctype is a whole document by its
    // author's word, `<html>` tag or not — the spec builds the `<html>`
    // root either way. WPT tests mostly skip `<html>`/`<body>`, and the
    // fixture path below drew them blank or without their `<style>` (WPT
    // reftest runner, docs/wpt-reftest.md). Fixtures don't write doctypes.
    let saw_html = starts_with_doctype(source) || contains_tag_open(source, "html");
    let saw_head = contains_tag_open(source, "head");
    let saw_body = contains_tag_open(source, "body");

    if saw_html || saw_head || saw_body {
        let dom = h5e_document(RcDom::default(), parser_opts()).one(source);
        // `parse_document` always builds  #Document → <html> → [<head>, <body>],
        // synthesising any wrapper the source didn't write.
        let document_kids = dom.document.children.borrow();
        let html_handle = first_element_named(&document_kids, "html");
        if saw_html {
            // A real page: the `<html>` element (attributes kept, for
            // `html[data-theme]` / `html.dark`) is the single root with the
            // head and body html5ever built under it — the spec tree, so
            // `:root`, inheritance from `<html>` and rem work (compat round
            // 3 step 1r).
            if let Some(html_handle) = html_handle
                && let Some(id) = build_into_arena(&mut document, html_handle)
            {
                document.append_root(id);
            }
        } else if let Some(html_handle) = html_handle {
            // Only `<head>`/`<body>` were spelt out (test fixtures): expose
            // just those wrappers as roots — `roots()[0]` == `<body>` for the
            // common `<body>...</body>` fixture, and `document.body` /
            // `document.head` still resolve to the real elements.
            for child in html_handle.children.borrow().iter() {
                if let NodeData::Element { name, .. } = &child.data {
                    let include = match name.local.as_ref() {
                        "head" => saw_head,
                        "body" => saw_body,
                        _ => true,
                    };
                    if include && let Some(id) = build_into_arena(&mut document, child) {
                        document.append_root(id);
                    }
                }
            }
        }
    } else {
        let roots = parse_top_level(source, &mut document)?;
        for root in roots {
            document.append_root(root);
        }
    }
    Ok(document)
}

/// Parse `source` as a fragment — zero or more sibling nodes — into the
/// existing `document`. Returns the freshly created top-level NodeIds; they
/// are detached (not in `document.roots()` and have no parent) so callers
/// can splice them under any existing element via `append_child`. The
/// top-level nodes count as depth 1 for the cap; to insert under an
/// element, use [`parse_fragment_at`] with that element's depth + 1.
pub fn parse_fragment(source: &str, document: &mut Document) -> Result<Vec<NodeId>, ParseError> {
    parse_fragment_at(source, document, 1)
}

/// [`parse_fragment`] for nodes that will sit at `depth` (the context
/// element's depth + 1) — the JS `innerHTML` setter. Content that would go
/// past [`MAX_DOM_DEPTH`] is flattened as in a document parse; a fragment
/// whose top level itself would be past the cap yields no nodes at all
/// (the caller refuses).
pub fn parse_fragment_at(
    source: &str,
    document: &mut Document,
    depth: usize,
) -> Result<Vec<NodeId>, ParseError> {
    parse_fragment_in(source, document, depth, "body")
}

/// [`parse_fragment_at`] with the HTML fragment-parsing **context element**
/// `context` (a lowercase tag name) — `"template"` for a `<template>`'s
/// `innerHTML`, where `<tr>`/`<td>`/`<option>` survive (compat round 6 1b).
pub fn parse_fragment_in(
    source: &str,
    document: &mut Document,
    depth: usize,
    context: &str,
) -> Result<Vec<NodeId>, ParseError> {
    fragment_nodes(source, document, depth, context, false)
}

/// The context `innerHTML` of `id` is parsed in: the element itself
/// (`<tr>` in a `<tbody>` stays one; in `<textarea>` nothing is a tag), or
/// for a shadow root its host.
pub fn fragment_context(document: &Document, id: NodeId) -> String {
    let element = document.shadow_host(id).unwrap_or(id);
    let tag = document.element_data(element).map(|e| &e.tag_name);
    tag.map_or_else(|| "body".to_string(), |tag| tag.to_ascii_lowercase())
}

/// A document source without `<html>`/`<head>`/`<body>` (test fixtures,
/// snippets): parsed as a fragment, but it *is* the document — so its
/// declarative shadow roots attach, unlike an `innerHTML` fragment's.
fn parse_top_level(source: &str, document: &mut Document) -> Result<Vec<NodeId>, ParseError> {
    fragment_nodes(source, document, 1, "body", true)
}

fn fragment_nodes(
    source: &str,
    document: &mut Document,
    depth: usize,
    context: &str,
    declarative_shadow: bool,
) -> Result<Vec<NodeId>, ParseError> {
    if depth > MAX_DOM_DEPTH {
        return Ok(Vec::new());
    }
    let context = QualName::new(None, ns!(html), LocalName::from(context));
    // Last arg = `context_element_allows_scripting` (only matters for a
    // `<noscript>` context). Scripting itself is on in `parser_opts` — see
    // there.
    let dom = h5e_fragment(RcDom::default(), parser_opts(), context, Vec::new(), false).one(source);

    // `parse_fragment` builds:
    //   #Document → <html> (synthetic context wrapper) → ...real siblings...
    let document_kids = dom.document.children.borrow();
    let Some(context_root) = document_kids.first() else {
        return Ok(Vec::new());
    };
    let top_level: Vec<Handle> = context_root.children.borrow().clone();
    Ok(build_nodes(document, &top_level, depth, declarative_shadow))
}

/// Scripting is on (compat round 4 step 1e): we run page scripts
/// (`BrowserState::run_scripts`), so `<noscript>` content is raw text, as in
/// Chrome — its `<style>`/`<link>` don't apply and its `<img>` doesn't load.
/// html5ever reads the flag only for `<noscript>`; inline `<script>` text
/// is kept either way.
fn parser_opts() -> ParseOpts {
    ParseOpts {
        tree_builder: TreeBuilderOpts {
            scripting_enabled: true,
            drop_doctype: true,
            ..TreeBuilderOpts::default()
        },
        ..ParseOpts::default()
    }
}

fn first_element_named<'a>(handles: &'a [Handle], local: &str) -> Option<&'a Handle> {
    handles.iter().find(|h| {
        matches!(
            &h.data,
            NodeData::Element { name, .. } if &*name.local == local
        )
    })
}

/// Cheap heuristic: did the source spell out `<tag` followed by a non-name
/// character? Catches `<body>`, `<body ...>`, `<BODY/>` (case-insensitive).
/// Misses content inside HTML comments, but our test inputs don't put real
/// `<body>` strings inside comments and a false positive only forces the
/// heavier `parse_document` path — still produces correct output.
/// Does `source` open with `<!DOCTYPE` — after an optional byte-order
/// mark, whitespace, comments and an XML declaration (`.xht` files start
/// `<?xml …?>`)?
fn starts_with_doctype(source: &str) -> bool {
    let mut rest = source.trim_start_matches('\u{feff}');
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("<!--") {
            match after.find("-->") {
                Some(end) => rest = &after[end + 3..],
                None => return false,
            }
        } else if let Some(after) = rest.strip_prefix("<?") {
            match after.find('>') {
                Some(end) => rest = &after[end + 1..],
                None => return false,
            }
        } else {
            break;
        }
    }
    rest.as_bytes()
        .get(..9)
        .is_some_and(|head| head.eq_ignore_ascii_case(b"<!doctype"))
}

fn contains_tag_open(source: &str, tag: &str) -> bool {
    let needle = format!("<{tag}");
    let bytes = source.as_bytes();
    let needle_bytes = needle.as_bytes();
    let mut i = 0;
    while i + needle_bytes.len() <= bytes.len() {
        if bytes[i..i + needle_bytes.len()].eq_ignore_ascii_case(needle_bytes) {
            let next = bytes.get(i + needle_bytes.len()).copied().unwrap_or(b' ');
            if !next.is_ascii_alphanumeric() && next != b'-' && next != b'_' {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Translate one rcdom `Handle` and its subtree into our arena (a document
/// root: depth 1). `None` for nodes we don't model.
fn build_into_arena(document: &mut Document, handle: &Handle) -> Option<NodeId> {
    build_nodes(document, std::slice::from_ref(handle), 1, true)
        .into_iter()
        .next()
}

/// Translate rcdom `handles` (siblings) and their subtrees into our arena;
/// returns the top-level NodeIds, detached, in document order. The handles
/// sit at `top_depth` (≤ [`MAX_DOM_DEPTH`]). Nodes we don't model (Document,
/// Doctype, ProcessingInstruction) are skipped with their subtree; comments
/// are nodes (compat round 6 1a).
///
/// A `<template>`'s parsed content (html5ever's `template_contents`) goes
/// into a fresh `DocumentFragment` recorded as its content
/// ([`Document::set_template_content`]); the template element itself has
/// no children (compat round 6 1b). The fragment counts as one level below
/// the template; past the cap the content is dropped, not flattened: it
/// would be live outside of the template.
///
/// Iterative, and depth-capped at [`MAX_DOM_DEPTH`]: the children of a node
/// at the cap are attached to that node's parent instead, right after it
/// (pre-order = document order) — for a top-level node at the cap, they
/// become top-level nodes too. rcdom itself drops iteratively, so a
/// 100 000-deep source is fine up to here. Fresh nodes and the cap make
/// the unchecked attach safe.
fn build_nodes(
    document: &mut Document,
    handles: &[Handle],
    top_depth: usize,
    declarative_shadow: bool,
) -> Vec<NodeId> {
    let mut top = Vec::new();
    // (handle, arena parent — None = top level, depth the handle will sit at)
    let mut stack: Vec<(Handle, Option<NodeId>, usize)> = handles
        .iter()
        .rev()
        .map(|h| (h.clone(), None, top_depth))
        .collect();
    while let Some((handle, parent, depth)) = stack.pop() {
        // At the node cap (D11) the rest of the source is dropped.
        if document.node_room() == 0 {
            break;
        }
        if declarative_shadow
            && depth < MAX_DOM_DEPTH
            && let Some(root) = declarative_shadow_root(document, &handle, parent)
        {
            // The template itself is gone; its content becomes the root's
            // children, one level below the host — where the template sat.
            push_template_contents(&mut stack, &handle, root, depth + 1);
            continue;
        }
        let Some(id) = create_node(document, &handle) else {
            continue;
        };
        match parent {
            Some(parent) => document.attach_unchecked(parent, id),
            None => top.push(id),
        }
        if let NodeData::Element {
            template_contents, ..
        } = &handle.data
            && let Some(contents) = template_contents.borrow().as_ref()
            && document.node_room() > 0
        {
            let fragment = document.create_fragment();
            document.set_template_content(id, fragment);
            if depth + 2 <= MAX_DOM_DEPTH {
                push_children(&mut stack, contents, Some(fragment), depth + 2);
            }
        }
        if depth < MAX_DOM_DEPTH {
            push_children(&mut stack, &handle, Some(id), depth + 1);
        } else {
            push_children(&mut stack, &handle, parent, depth);
        }
    }
    top
}

/// HTML "declarative shadow root" (compat round 6 4a): a `<template
/// shadowrootmode=open|closed>` whose parent element can host a shadow
/// root and doesn't have one yet attaches one to the parent and returns
/// the root; otherwise (`None`) it stays an ordinary template. Only on a
/// document parse — never for `innerHTML` (Chrome's `setHTMLUnsafe` /
/// `parseHTMLUnsafe` aren't modelled). `shadowrootdelegatesfocus` /
/// `shadowrootclonable` / `shadowrootserializable` are ignored.
fn declarative_shadow_root(
    document: &mut Document,
    handle: &Handle,
    parent: Option<NodeId>,
) -> Option<NodeId> {
    let NodeData::Element { name, attrs, .. } = &handle.data else {
        return None;
    };
    if &*name.local != "template" || name.ns != ns!(html) {
        return None;
    }
    let mode = attrs
        .borrow()
        .iter()
        .find_map(|a| (&*a.name.local == "shadowrootmode").then(|| a.value.to_ascii_lowercase()))?;
    let open = match mode.as_str() {
        "open" => true,
        "closed" => false,
        _ => return None,
    };
    document.attach_shadow(parent?, open).ok()
}

/// Queue a template handle's parsed content under `parent` at `depth`.
fn push_template_contents(
    stack: &mut Vec<(Handle, Option<NodeId>, usize)>,
    handle: &Handle,
    parent: NodeId,
    depth: usize,
) {
    if let NodeData::Element {
        template_contents, ..
    } = &handle.data
        && let Some(contents) = template_contents.borrow().as_ref()
    {
        push_children(stack, contents, Some(parent), depth);
    }
}

/// Queue `handle`'s children (reversed, so they pop in document order) to
/// be attached under `parent` (None = top level) at `depth`.
fn push_children(
    stack: &mut Vec<(Handle, Option<NodeId>, usize)>,
    handle: &Handle,
    parent: Option<NodeId>,
    depth: usize,
) {
    for child in handle.children.borrow().iter().rev() {
        stack.push((child.clone(), parent, depth));
    }
}

/// The arena node for one rcdom node, without its children.
fn create_node(document: &mut Document, handle: &Handle) -> Option<NodeId> {
    match &handle.data {
        NodeData::Element { name, attrs, .. } => {
            let mut attrmap = AttrMap::new();
            for attr in attrs.borrow().iter() {
                // Flatten namespaced attribute names to their local part —
                // our AttrMap is `BTreeMap<String, String>`, so we'd lose
                // any prefix anyway, and the rest of the engine only ever
                // reads attributes by their local name.
                attrmap.insert(attr.name.local.to_string(), attr.value.to_string());
            }
            Some(document.create_element(name.local.to_string(), attrmap))
        }
        NodeData::Text { contents } => Some(document.create_text(contents.borrow().to_string())),
        NodeData::Comment { contents } => Some(document.create_comment(contents.to_string())),
        _ => None,
    }
}

/// HTML5 void elements — see <https://html.spec.whatwg.org/#void-elements>.
/// The JS `outerHTML` getter consults this to decide whether to emit a
/// closing tag for an element that html5ever's tokenizer treats as
/// self-closing.
pub fn is_void_element(tag_name: &str) -> bool {
    matches!(
        tag_name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "source"
            | "track"
            | "wbr"
    )
}

#[cfg(test)]
mod tests {
    use super::{MAX_DOM_DEPTH, parse, parse_fragment, parse_fragment_at, parse_fragment_in};
    use crate::dom::{Document, NodeId, NodeType};

    /// (deepest element depth, element count, text) — iteratively, because
    /// the point is trees too deep to recurse over.
    fn shape(document: &Document, root: NodeId) -> (usize, usize, String) {
        let (mut deepest, mut elements, mut text) = (0, 0, String::new());
        let mut stack = vec![(root, 1)];
        while let Some((id, depth)) = stack.pop() {
            let node = document.get(id).expect("live node");
            match &node.node_type {
                NodeType::Element(_) => {
                    elements += 1;
                    deepest = deepest.max(depth);
                }
                NodeType::Text(t) => text.push_str(t),
                NodeType::Comment(_) | NodeType::DocumentFragment => {}
            }
            for child in node.children.iter().rev() {
                stack.push((*child, depth + 1));
            }
        }
        (deepest, elements, text)
    }

    fn tag(document: &Document, id: NodeId) -> String {
        match &document.get(id).unwrap().node_type {
            NodeType::Element(e) => e.tag_name.clone(),
            NodeType::Text(t) => format!("#text {t:?}"),
            NodeType::Comment(c) => format!("#comment {c:?}"),
            NodeType::DocumentFragment => "#document-fragment".to_string(),
        }
    }

    #[test]
    fn document_with_html_tag_has_the_html_element_as_its_single_root() {
        // Compat round 3 step 1r: `:root`, `html[data-*]` and rem need the
        // real document element (Chrome: #document → <html> → head, body).
        let document = parse(
            r#"<!DOCTYPE html><html lang="ko" data-theme="dark" class="js"><head><title>t</title></head><body><p>x</p></body></html>"#,
        )
        .unwrap();
        assert_eq!(document.roots().len(), 1);
        let html = document.document_element().expect("document element");
        assert_eq!(html, document.roots()[0]);
        assert_eq!(tag(&document, html), "html");
        let attrs = &document.element_data(html).unwrap().attributes;
        assert_eq!(attrs.get("data-theme").map(String::as_str), Some("dark"));
        assert_eq!(attrs.get("lang").map(String::as_str), Some("ko"));
        let kids: Vec<String> = document
            .get(html)
            .unwrap()
            .children
            .iter()
            .map(|&c| tag(&document, c))
            .collect();
        assert_eq!(kids, ["head", "body"]);
        assert_eq!(
            document.head().map(|h| tag(&document, h)).as_deref(),
            Some("head")
        );
        assert_eq!(
            document.body().map(|b| tag(&document, b)).as_deref(),
            Some("body")
        );
    }

    #[test]
    fn html_tag_without_head_or_body_gets_the_synthesised_ones() {
        let document = parse("<html><title>t</title><p>x</p></html>").unwrap();
        assert_eq!(document.roots().len(), 1);
        let html = document.document_element().unwrap();
        let kids: Vec<String> = document
            .get(html)
            .unwrap()
            .children
            .iter()
            .map(|&c| tag(&document, c))
            .collect();
        assert_eq!(kids, ["head", "body"]);
        let body = document.body().unwrap();
        let body_kids: Vec<String> = document
            .get(body)
            .unwrap()
            .children
            .iter()
            .map(|&c| tag(&document, c))
            .collect();
        assert_eq!(body_kids, ["p"]);
    }

    #[test]
    fn doctype_without_html_tag_is_a_whole_document() {
        // The WPT style: no `<html>`/`<head>`/`<body>` written. The `<style>`
        // must land in the head (kept) and the `<div>` in the body, under
        // one `<html>` root — the fixture path drew this blank.
        let document = parse(
            "<!DOCTYPE html>\n<title>t</title>\n<style>div{color:red}</style>\n<div>x</div>\n",
        )
        .unwrap();
        assert_eq!(document.roots().len(), 1);
        assert_eq!(document.document_element(), Some(document.roots()[0]));
        let head = document.head().expect("head");
        let head_kids: Vec<String> = document
            .get(head)
            .unwrap()
            .children
            .iter()
            .map(|&c| tag(&document, c))
            .filter(|t| !t.starts_with('#'))
            .collect();
        assert_eq!(head_kids, ["title", "style"]);
        let body = document.body().expect("body");
        let body_kids: Vec<String> = document
            .get(body)
            .unwrap()
            .children
            .iter()
            .map(|&c| tag(&document, c))
            .filter(|t| !t.starts_with('#'))
            .collect();
        assert_eq!(body_kids, ["div"]);
    }

    #[test]
    fn doctype_after_bom_comment_or_xml_declaration_still_counts() {
        for source in [
            "\u{feff}<!doctype html><p>x</p>",
            "<!-- licence -->\n<!DOCTYPE html><p>x</p>",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"x\"><body><p>x</p></body>",
        ] {
            let document = parse(source).unwrap();
            assert_eq!(document.roots().len(), 1, "{source:?}");
            assert!(document.document_element().is_some(), "{source:?}");
        }
        // No doctype, no wrappers: still the fixture path (every top-level
        // sibling a root).
        let fixture = parse("<p>a</p><p>b</p>").unwrap();
        assert_eq!(fixture.roots().len(), 2);
        assert_eq!(fixture.document_element(), None);
    }

    #[test]
    fn fragment_and_body_only_sources_keep_their_roots() {
        // No `<html`: unchanged — top-level siblings / the `<body>` are roots,
        // and there is no document element.
        let fragment = parse("<div>a</div>").unwrap();
        assert_eq!(fragment.roots().len(), 1);
        assert_eq!(tag(&fragment, fragment.roots()[0]), "div");
        assert_eq!(fragment.document_element(), None);
        let body_only = parse("<body><p>x</p></body>").unwrap();
        assert_eq!(tag(&body_only, body_only.roots()[0]), "body");
        assert_eq!(body_only.body(), Some(body_only.roots()[0]));
        assert_eq!(body_only.document_element(), None);
    }

    #[test]
    fn html_root_counts_as_depth_one_for_the_cap() {
        // <html> is depth 1, <body> 2: the cap still bounds the whole tree.
        let depth = MAX_DOM_DEPTH + 10;
        let source = format!(
            "<html><body>{}x{}</body></html>",
            "<div>".repeat(depth),
            "</div>".repeat(depth)
        );
        let document = parse(&source).unwrap();
        let (deepest, elements, _) = shape(&document, document.roots()[0]);
        assert_eq!(deepest, MAX_DOM_DEPTH);
        assert_eq!(elements, depth + 3, "html, head, body and every div");
    }

    #[test]
    fn deeply_nested_source_is_flattened_at_the_depth_cap() {
        // Every pass over the tree (style, layout, paint, the agent's index)
        // recurses per level; ~10 000 nested `<div>`s overflowed the stack —
        // an abort that `catch_unwind` can't catch. Like Blink/WebKit's
        // parser cap, content deeper than the cap becomes siblings at the
        // cap's level: nothing is dropped, document order is kept.
        let depth = MAX_DOM_DEPTH + 44;
        let mut source = String::new();
        for i in 0..depth {
            source.push_str(&format!("<div>{}", i % 10));
        }
        source.push_str(&"</div>".repeat(depth));
        let document = parse(&source).unwrap();
        let root = document.roots()[0];
        let (deepest, elements, text) = shape(&document, root);
        assert_eq!(deepest, MAX_DOM_DEPTH);
        assert_eq!(elements, depth, "no element is lost");
        let expected: String = (0..depth)
            .map(|i| char::from(b'0' + (i % 10) as u8))
            .collect();
        assert_eq!(text, expected, "document order is kept");
    }

    #[test]
    fn fragment_parsed_below_a_deep_element_flattens_within_the_cap() {
        // innerHTML at depth d parses at d + 1: the fragment's own depth
        // budget is what is left under the cap. At the cap itself the top
        // level's children become top-level nodes; past it, nothing.
        let source = "<div>".repeat(20) + "x";
        let mut document = Document::new();
        let tops = parse_fragment_at(&source, &mut document, MAX_DOM_DEPTH - 4).unwrap();
        assert_eq!(tops.len(), 1);
        let (deepest, elements, text) = shape(&document, tops[0]);
        assert_eq!(deepest, 5, "depth MAX-4 ..= MAX");
        assert_eq!((elements, text.as_str()), (20, "x"));

        let tops = parse_fragment_at(&source, &mut document, MAX_DOM_DEPTH).unwrap();
        assert_eq!(tops.len(), 21, "every node a top-level sibling at the cap");
        assert!(
            parse_fragment_at(&source, &mut document, MAX_DOM_DEPTH + 1)
                .unwrap()
                .is_empty()
        );
    }

    // Every element tag under `id`, in document order.
    fn element_tags(document: &Document, id: NodeId) -> Vec<String> {
        let mut tags = Vec::new();
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            let node = document.get(id).unwrap();
            if let NodeType::Element(e) = &node.node_type {
                tags.push(e.tag_name.clone());
            }
            stack.extend(node.children.iter().rev());
        }
        tags
    }

    fn noscripts(document: &Document, root: NodeId) -> Vec<NodeId> {
        let mut found = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            let node = document.get(id).unwrap();
            if matches!(&node.node_type, NodeType::Element(e) if e.tag_name == "noscript") {
                found.push(id);
            }
            stack.extend(node.children.iter().rev());
        }
        found
    }

    #[test]
    fn noscript_is_raw_text_when_scripting_is_enabled() {
        // Compat round 4 step 1e: we run scripts, so `<noscript>` content is
        // raw text (HTML §13.2.6.4.4 — "in head noscript" and the body rule
        // apply only with scripting off): no `<style>`/`<link>` applies, no
        // tracking `<img>` loads, the DOM shows text — as in Chrome.
        let document = parse(
            r#"<html><head><noscript><style>.js-search { display: none; }</style><link rel="stylesheet" href="/nojs.css"></noscript></head><body><noscript><img src="/t.gif"><a href="/">Plain site</a></noscript><p>after</p></body></html>"#,
        )
        .unwrap();
        let html = document.document_element().unwrap();
        let found = noscripts(&document, html);
        assert_eq!(found.len(), 2);
        for (&noscript, raw) in found.iter().zip([
            r#"<style>.js-search { display: none; }</style><link rel="stylesheet" href="/nojs.css">"#,
            r#"<img src="/t.gif"><a href="/">Plain site</a>"#,
        ]) {
            assert_eq!(element_tags(&document, noscript), ["noscript"]);
            assert_eq!(shape(&document, noscript).2, raw);
        }
        let tags = element_tags(&document, html);
        for absent in ["style", "link", "img", "a"] {
            assert!(!tags.iter().any(|t| t == absent), "{absent}: {tags:?}");
        }
        assert!(tags.iter().any(|t| t == "p"), "{tags:?}");

        // innerHTML parses the same way.
        let mut fragment = Document::new();
        let tops =
            parse_fragment(r#"<noscript><a href="/">x</a></noscript>"#, &mut fragment).unwrap();
        assert_eq!(element_tags(&fragment, tops[0]), ["noscript"]);
        assert_eq!(shape(&fragment, tops[0]).2, r#"<a href="/">x</a>"#);
    }

    #[test]
    fn inline_script_text_survives_scripting_enabled() {
        // The old comment in `parse_fragment_at` said scripting on would
        // swallow inline `<script>` bodies. It doesn't: html5ever reads the
        // flag only for `<noscript>` (the fragment's `false` argument is
        // `context_element_allows_scripting`).
        let source = r#"var s = "<b>x</b>"; if (1 < 2) { done(); }"#;
        let document = parse(&format!(
            "<html><head><script>{source}</script></head><body><script>{source}</script></body></html>"
        ))
        .unwrap();
        let html = document.document_element().unwrap();
        let scripts: Vec<NodeId> = {
            let mut found = Vec::new();
            let mut stack = vec![html];
            while let Some(id) = stack.pop() {
                let node = document.get(id).unwrap();
                if matches!(&node.node_type, NodeType::Element(e) if e.tag_name == "script") {
                    found.push(id);
                }
                stack.extend(node.children.iter().rev());
            }
            found
        };
        assert_eq!(scripts.len(), 2);
        for script in scripts {
            assert_eq!(shape(&document, script), (1, 1, source.to_string()));
        }
        let mut fragment = Document::new();
        let tops = parse_fragment(&format!("<script>{source}</script>"), &mut fragment).unwrap();
        assert_eq!(shape(&fragment, tops[0]), (1, 1, source.to_string()));
    }

    #[test]
    fn fragment_parsing_has_the_same_depth_cap() {
        let source = "<span>".repeat(MAX_DOM_DEPTH * 2);
        let mut document = Document::new();
        let roots = parse_fragment(&source, &mut document).unwrap();
        let (deepest, elements, _) = shape(&document, roots[0]);
        assert_eq!(deepest, MAX_DOM_DEPTH);
        assert_eq!(elements, MAX_DOM_DEPTH * 2);
    }

    #[test]
    fn comments_are_nodes_where_the_source_put_them() {
        // Compat round 6 1a: comments survive parsing, in place — the
        // document, a fragment and inside a table (foster-parented text
        // around them is html5ever's business).
        let document = parse("<div><!--a-->x<!-- b --><p>y<!--c--></p></div>").unwrap();
        let div = document.roots()[0];
        let kids: Vec<String> = document
            .get(div)
            .unwrap()
            .children
            .iter()
            .map(|&k| tag(&document, k))
            .collect();
        assert_eq!(
            kids,
            ["#comment \"a\"", "#text \"x\"", "#comment \" b \"", "p"]
        );
        let p = document.get(div).unwrap().children[3];
        let inner: Vec<String> = document
            .get(p)
            .unwrap()
            .children
            .iter()
            .map(|&k| tag(&document, k))
            .collect();
        assert_eq!(inner, ["#text \"y\"", "#comment \"c\""]);

        let mut fragment_doc = Document::new();
        let top = parse_fragment("<!--lit-part-->t<!--/lit-part-->", &mut fragment_doc).unwrap();
        let tops: Vec<String> = top.iter().map(|&k| tag(&fragment_doc, k)).collect();
        assert_eq!(
            tops,
            [
                "#comment \"lit-part\"",
                "#text \"t\"",
                "#comment \"/lit-part\""
            ]
        );
        assert!(fragment_doc.is_comment(top[0]));
        assert_eq!(fragment_doc.character_data(top[0]), Some("lit-part"));
        assert_eq!(fragment_doc.text(top[0]), None, "text() is Text only");
    }

    #[test]
    fn parsing_stops_at_the_node_cap() {
        // Compat round 6 D11: the rest of the source is dropped.
        let mut doc = Document::new();
        doc.set_node_limit(3);
        let top = parse_fragment("<p>a</p><p>b</p><p>c</p>", &mut doc).unwrap();
        assert_eq!(doc.live_node_count(), 3);
        assert_eq!(top.len(), 2, "p, a, p — then the cap");
        assert_eq!(doc.node_room(), 0);
    }

    #[test]
    fn template_content_is_a_fragment_parsed_in_template_context() {
        // Compat round 6 1b: the template element has no children; its
        // content is a fragment (not a root), where `<tr>` survives.
        let document =
            parse("<div><template id=t><tr><td>a</td></tr><!--c--></template></div>").unwrap();
        let div = document.roots()[0];
        let template = document.get(div).unwrap().children[0];
        assert_eq!(tag(&document, template), "template");
        assert!(document.get(template).unwrap().children.is_empty());
        let content = document.template_content(template).expect("content");
        assert!(document.is_fragment(content));
        assert!(!document.roots().contains(&content));
        let top: Vec<String> = document
            .get(content)
            .unwrap()
            .children
            .iter()
            .map(|&k| tag(&document, k))
            .collect();
        assert_eq!(top, ["tr", "#comment \"c\""]);

        // The `innerHTML` path: body context drops the row tags, template
        // context keeps them.
        let mut doc = Document::new();
        let body = parse_fragment("<tr><td>x</td></tr>", &mut doc).unwrap();
        assert_eq!(tag(&doc, body[0]), "#text \"x\"");
        let kept = parse_fragment_in("<tr><td>x</td></tr>", &mut doc, 2, "template").unwrap();
        assert_eq!(tag(&doc, kept[0]), "tr");
    }
}
