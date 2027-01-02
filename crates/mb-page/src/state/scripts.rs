use super::*;
use std::collections::VecDeque;

/// What is left of a document's scripts once it is parsed.
#[derive(Debug, Default)]
pub(super) struct AfterParse {
    /// In no order.
    async_scripts: Vec<ScriptSource>,
    /// In order, before `DOMContentLoaded`. `None`: that has fired.
    deferred: Option<VecDeque<ScriptSource>>,
    /// As `BrowserState::insert_written` has them.
    events: HashMap<NodeId, bool>,
    /// A visit to record once they ran: the title may be theirs.
    pub(super) visited: bool,
}

impl AfterParse {
    /// One waits for the modules it imports.
    pub(super) fn is_waiting(&self) -> bool {
        self.deferred.is_some() || !self.async_scripts.is_empty()
    }
}

impl BrowserState {
    // Walks the parsed document in tree order and runs every `<script>` tag
    // through the JS runtime. Inline scripts use their text-child content;
    // external scripts (with a `src` attribute) look up their pre-fetched body
    // in `external_scripts`, keyed by the raw `src` value. Lookups that miss
    // (network failure, missing entry) are silently dropped — same degradation
    // pattern as broken stylesheets / images.
    pub(super) fn run_scripts(&mut self) {
        // A frame's document runs none (docs/iframe.md, stage 1).
        if self.is_embedded() {
            self.indicate_fragment();
            return;
        }
        self.load_event_pending = false;
        self.after_parse = AfterParse::default();
        self.js.set_wait_for_downloads(!self.progressive_load);
        profile::time_block("js::run_scripts", || self.run_scripts_inner());
    }

    fn run_scripts_inner(&mut self) {
        // Collect script bodies under a short-lived borrow so JS execution
        // (which may take a borrow_mut via the shared Document handle to
        // mutate the DOM) doesn't overlap with our read.
        let mut sources: Vec<ScriptSource> = Vec::new();
        let page_url = self
            .current_url
            .as_ref()
            .map(|u| u.to_string())
            .unwrap_or_else(|| "about:blank".to_string());
        {
            let document = self.parsed_document.borrow();
            let mut inline_counter = 0usize;
            for &root in document.roots() {
                collect_script_sources(
                    &document,
                    root,
                    &self.external_scripts,
                    &page_url,
                    &mut inline_counter,
                    &mut sources,
                );
            }
        }
        // HTML `on*` attributes become listeners before any script runs,
        // as they would during parsing in a real browser.
        let inline_handlers = {
            let document = self.parsed_document.borrow();
            let mut out = Vec::new();
            for &root in document.roots() {
                collect_inline_handlers(&document, root, &mut out);
            }
            out
        };
        self.js.install_inline_handlers(&inline_handlers);
        // Compat round 5 3a: parser-blocking scripts in document order
        // (the parse), then the end of parsing — readiness `interactive`,
        // the async ones, the deferred ones, `DOMContentLoaded` — then
        // readiness `complete` and `load`.
        let (blocking, after_parse): (Vec<ScriptSource>, Vec<ScriptSource>) = sources
            .into_iter()
            .partition(|s| s.timing == ScriptTiming::Blocking);
        let (async_scripts, deferred): (Vec<ScriptSource>, Vec<ScriptSource>) = after_parse
            .into_iter()
            .partition(|s| s.timing == ScriptTiming::Async);
        let mut async_scripts = async_scripts;
        let mut deferred = deferred;
        // `document.write` (10th survey A6): what a parser-blocking classic
        // script wrote goes in right after it, and its scripts run next.
        let mut queue: std::collections::VecDeque<ScriptSource> = blocking.into();
        let mut written = 0usize;
        // Written external classics: `load` after they ran (`true`) or
        // `error` in their place when the fetch failed (`false`) — Codex
        // #64 (the parsed ones get neither yet).
        let mut events: HashMap<NodeId, bool> = HashMap::new();
        while let Some(script) = queue.pop_front() {
            let node = script.node;
            let classic = script.kind == ScriptKind::Classic;
            let event = events.get(&node).copied();
            if event == Some(false) {
                self.js.settle_script(node, false);
                continue;
            }
            if classic {
                self.js.open_document_write(node);
            }
            self.run_document_script(script);
            let html = if classic {
                self.js.close_document_write()
            } else {
                None
            };
            let mut now = Vec::new();
            if let Some(html) = html {
                for script in self.insert_written(node, &html, &page_url, &mut written, &mut events)
                {
                    match script.timing {
                        ScriptTiming::Blocking => now.push(script),
                        ScriptTiming::Async => async_scripts.push(script),
                        ScriptTiming::Defer => deferred.push(script),
                    }
                }
                // Written `async` / `defer` ones take their place in
                // document order among the parsed ones (Codex #64).
                let order = tree_positions(&self.parsed_document.borrow());
                let at = |s: &ScriptSource| order.get(&s.node).copied().unwrap_or(usize::MAX);
                async_scripts.sort_by_key(at);
                deferred.sort_by_key(at);
            }
            // A written external one's `load` once what it wrote is in the
            // tree (the parser took the writes in as they came), before the
            // scripts it wrote run (Codex #64).
            if event == Some(true) {
                self.js.settle_script(node, true);
            }
            for script in now.into_iter().rev() {
                queue.push_front(script);
            }
        }
        // The document's stylesheet links (3c): their sheets were active
        // from the start; `load` / `error` fire as parsing ends.
        self.js.fire_document_link_events();
        // `:target` (4b): the parser's "scroll to the fragment" once the
        // tree (scripts included) is there, and again at load if a later
        // script made the element.
        self.indicate_fragment();
        self.set_ready_state("interactive");
        self.after_parse = AfterParse {
            async_scripts,
            deferred: Some(deferred.into()),
            events,
            visited: false,
        };
        self.run_after_parse();
    }

    /// The scripts that run once the document is parsed, then
    /// `DOMContentLoaded` and, when nothing else holds it, `load`. A window
    /// doesn't stand still for the modules that one imports: those not in yet
    /// run from a later frame ([`Self::finish_load_when_ready`]), and with one
    /// of the deferred all that comes after it.
    fn run_after_parse(&mut self) {
        let waits = !self.progressive_load;
        let mut scripts = std::mem::take(&mut self.after_parse);
        let all = std::mem::take(&mut scripts.async_scripts);
        for script in all {
            if waits || self.is_script_in(&script) {
                self.run_parsed_script(script, &scripts.events);
            } else {
                scripts.async_scripts.push(script);
            }
        }
        if let Some(deferred) = &mut scripts.deferred {
            // (All of them start their downloads.)
            let ready = deferred.iter().map(|script| self.is_script_in(script));
            let ready: Vec<bool> = ready.collect();
            for ready in ready {
                if !(waits || ready) {
                    break;
                }
                if let Some(script) = deferred.pop_front() {
                    self.run_parsed_script(script, &scripts.events);
                }
            }
            if deferred.is_empty() {
                scripts.deferred = None;
                // `DOMContentLoaded` fires on document (and bubbles to
                // window), `load` on window.
                self.js
                    .dispatch_global_event("document", "DOMContentLoaded");
                // `<img>` `load` / `error` from here on (`js/images.rs`):
                // after the listeners the document's scripts added, before
                // the window's `load`.
                self.js.open_image_events();
            }
        }
        self.after_parse = scripts;
        // Scripts a page inserted still downloading (the shell — compat
        // round 7 4b): `load` waits for them, as in HTML, but the page
        // paints meanwhile; a frame finishes the load once they ran.
        if self.progressive_load && (self.after_parse.is_waiting() || self.js.holds_load()) {
            self.load_event_pending = true;
            return;
        }
        self.finish_load();
    }

    /// Whether `script` has nothing more to wait for.
    fn is_script_in(&self, script: &ScriptSource) -> bool {
        let (url, source) = (&script.url, &script.source);
        match script.kind {
            ScriptKind::ModuleExternal { fetched: true } => self.js.is_module_in(url, source, true),
            ScriptKind::ModuleInline => self.js.is_module_in(url, source, false),
            _ => true,
        }
    }

    /// Put what `script` wrote (`document.write` — 10th survey A6) right
    /// after it and return the scripts in it, in tree order. A written
    /// external script the document didn't already fetch is fetched here
    /// (the parser would wait for it); inline and `data:` ones are
    /// labelled `{page}#written-{k}-{n}` (the k-th writing script's n-th). Nothing goes in for a script that is
    /// no longer in the tree, or past the node cap (D11), or after
    /// `MAX_WRITES` writing scripts.
    fn insert_written(
        &mut self,
        script: NodeId,
        html: &str,
        page_url: &str,
        written: &mut usize,
        events: &mut HashMap<NodeId, bool>,
    ) -> Vec<ScriptSource> {
        const MAX_WRITES: usize = 1_000;
        if *written >= MAX_WRITES {
            if *written == MAX_WRITES {
                let line = format!(
                    "document.write(): more than {MAX_WRITES} scripts wrote into this document; the rest is dropped"
                );
                page_log!("[console.warn] {line}");
                self.js.report_console_warning(line);
            }
            *written += 1;
            return Vec::new();
        }
        *written += 1;
        let (parent, next, roots) = {
            let mut document = self.parsed_document.borrow_mut();
            // A top-level script (a snippet document without `<html>`)
            // writes into the top level (Codex #64); one that left the
            // tree writes nowhere.
            let parent = document.get(script).and_then(|n| n.parent);
            if parent.is_none() && !document.roots().contains(&script) {
                return Vec::new();
            }
            let depth = parent.map_or(0, |p| document.depth(p));
            // Parsed in the parent's context, so a `<tr>` written inside a
            // `<tbody>` stays a row (Codex #64).
            let context = parent
                .and_then(|p| document.element_data(p))
                .map(|e| e.tag_name.to_ascii_lowercase())
                .filter(|tag| tag != "html")
                .unwrap_or_else(|| "body".to_string());
            let Ok(nodes) =
                crate::html::parse_fragment_in(html, &mut document, depth + 1, &context)
            else {
                return Vec::new();
            };
            if document.node_room() == 0 {
                for node in nodes {
                    document.tombstone_subtree(node);
                }
                return Vec::new();
            }
            let next = parent.and_then(|parent| {
                let p = document.get(parent)?;
                let at = p.children.iter().position(|c| *c == script)?;
                p.children.get(at + 1).copied()
            });
            let mut roots = Vec::new();
            let mut after = script;
            for node in nodes {
                let placed = match (parent, next) {
                    (Some(parent), Some(reference)) => {
                        document.insert_before(parent, node, reference)
                    }
                    (Some(parent), None) => document.append_child(parent, node),
                    (None, _) => {
                        document.insert_root_after(after, node);
                        after = node;
                        Ok(())
                    }
                };
                match placed {
                    Ok(()) => roots.push(node),
                    Err(_) => document.tombstone_subtree(node),
                }
            }
            (parent, next, roots)
        };
        self.cached_view = None;
        // Observers hear of the written nodes like of a script's own
        // insertion (Codex #64).
        if let Some(parent) = parent {
            self.js
                .note_inserted_children(parent, &roots, Some(script), next);
        }
        if let Some(base) = self.current_url.clone() {
            let requests = {
                let document = self.parsed_document.borrow();
                crate::resource::script_requests_under(&document, &roots, &base)
            };
            let missing: Vec<_> = requests
                .into_iter()
                .filter(|(src, _, _)| !self.external_scripts.contains_key(src))
                .collect();
            for (src, body) in crate::resource::fetch_scripts(&missing) {
                self.external_scripts.insert(src, body);
            }
        }
        let mut sources = Vec::new();
        {
            let document = self.parsed_document.borrow();
            let mut inline_counter = 0usize;
            for &root in &roots {
                collect_script_sources(
                    &document,
                    root,
                    &self.external_scripts,
                    page_url,
                    &mut inline_counter,
                    &mut sources,
                );
            }
            // An external classic whose body didn't come: a stand-in that
            // fires `error` where it would have run.
            for (node, src, timing) in written_externals(&document, &roots) {
                let arrived = self.external_scripts.contains_key(&src);
                events.insert(node, arrived);
                if !arrived {
                    sources.push(ScriptSource {
                        source: String::new(),
                        url: src,
                        node,
                        kind: ScriptKind::Classic,
                        nomodule: false,
                        timing,
                    });
                }
            }
            let order = tree_positions(&document);
            sources.sort_by_key(|s| order.get(&s.node).copied().unwrap_or(usize::MAX));
        }
        // What the parser does for each element it makes: `on*` attributes
        // become listeners, defined custom elements upgrade and connect
        // (Codex #64) — after the scripts above were taken, so one a
        // `connectedCallback` inserts (and runs) isn't queued again.
        let handlers = {
            let document = self.parsed_document.borrow();
            let mut out = Vec::new();
            for &root in &roots {
                collect_inline_handlers(&document, root, &mut out);
            }
            out
        };
        self.js.install_inline_handlers(&handlers);
        self.js.settle_inserted_custom_elements(&roots);
        // Their own labels: the document's `#inline-n` / `#data-n` /
        // `#module-n` count only the parsed ones.
        let page = crate::js::error_location::display_url(page_url);
        let local = format!("{page}#");
        for (n, source) in sources
            .iter_mut()
            .filter(|s| s.url.starts_with(&local))
            .enumerate()
        {
            source.url = format!("{page}#written-{}-{n}", *written - 1);
        }
        sources
    }

    /// A document script, with the `load` / `error` a written external
    /// one gets (`events` — `document.write`).
    fn run_parsed_script(&mut self, script: ScriptSource, events: &HashMap<NodeId, bool>) {
        let node = script.node;
        match events.get(&node) {
            Some(false) => self.js.settle_script(node, false),
            Some(true) => {
                self.run_document_script(script);
                self.js.settle_script(node, true);
            }
            None => self.run_document_script(script),
        }
    }

    /// Readiness `complete` and the window's `load` — at the end of
    /// [`Self::run_scripts`], or from the frame where the last dynamic
    /// script inserted before it ran.
    fn finish_load(&mut self) {
        self.load_event_pending = false;
        // The images' `load` / `error` (all of them for the probe, the
        // agent and tests, which wait for downloads; the ones in so far
        // for the shell) come before the window's.
        self.js.drain_pending_jobs();
        self.set_ready_state("complete");
        self.js.dispatch_global_event("window", "load");
        if self.parsed_document.borrow().target().is_none() {
            self.indicate_fragment();
        }
    }

    /// A frame's part of the load (compat round 7 4b): the document's scripts
    /// whose modules came, and `load` once those and the inserted scripts that
    /// held it are done.
    pub(super) fn finish_load_when_ready(&mut self) {
        if self.after_parse.is_waiting() {
            self.run_after_parse();
            self.js.drain_pending_jobs();
            if !self.after_parse.is_waiting() && std::mem::take(&mut self.after_parse.visited) {
                self.record_visit();
            }
        } else if self.load_event_pending && !self.js.holds_load() {
            self.finish_load();
            self.js.drain_pending_jobs();
        }
    }

    /// Images the page's scripts asked for and that arrived (`js/images.rs`)
    /// into the image map — the next view paints and sizes them.
    pub(super) fn absorb_script_images(&mut self) {
        let arrived = self.js.take_arrived_images();
        if arrived.is_empty() {
            return;
        }
        for (key, image) in arrived {
            self.images.insert(key, image);
        }
        self.cached_view = None;
    }

    /// Run one document `<script>` (`document.currentScript` = its
    /// element while it runs — compat round 4 2a); an error becomes the
    /// console's "Uncaught …" line.
    fn run_document_script(&mut self, script: ScriptSource) {
        let label = script.url.clone();
        profile::time_block_detail(
            "js::eval",
            || profile::url_without_query(&label),
            || self.run_document_script_inner(script),
        );
    }

    fn run_document_script_inner(&mut self, script: ScriptSource) {
        let ScriptSource {
            source,
            url,
            node,
            kind,
            nomodule,
            timing: _,
        } = script;
        match kind {
            ScriptKind::Classic => {}
            ScriptKind::ImportMap => {
                self.js.register_import_map(&source);
                return;
            }
            ScriptKind::ModuleExternal { fetched } => {
                let script = js::ModuleScript::External {
                    url,
                    body: fetched.then_some(source),
                };
                self.run_document_module(node, script, true);
                return;
            }
            ScriptKind::ModuleInline => {
                let script = js::ModuleScript::Inline { label: url, source };
                self.run_document_module(node, script, false);
                return;
            }
        }
        let result = self.js.execute_script(&source, &url, Some(node));
        crate::js::note_script_run(result.is_ok(), nomodule);
        if let Err(err) = result {
            page_log!("script error: {err}");
            // Like a browser's "Uncaught …" line: the agent sees it in
            // the page block's `console:` (never a trusted note — the
            // summary quotes page source).
            self.js.report_uncaught(&url, &err);
        }
    }

    /// Run one document module script (compat round 5 3d): `error` at it
    /// when its graph didn't load, `load` after an external one ran (even
    /// if it threw — HTML), the "Uncaught" line for an exception.
    fn run_document_module(&mut self, node: NodeId, script: js::ModuleScript, external: bool) {
        let label = script.label().to_string();
        let ok = match self.js.run_module(script) {
            js::ModuleOutcome::FetchFailed => false,
            js::ModuleOutcome::Completed => {
                crate::js::note_module_completed();
                true
            }
            js::ModuleOutcome::Pending => true,
            js::ModuleOutcome::Threw(err) => {
                page_log!("script error: {err}");
                self.js.report_uncaught(&label, &err);
                true
            }
        };
        if !ok || external {
            self.js.settle_script(node, ok);
        } else {
            self.js.drain_pending_jobs();
        }
    }

    /// Document readiness changes fire `readystatechange` at the document
    /// (HTML "update the current document readiness" — it does not bubble).
    fn set_ready_state(&mut self, state: &str) {
        self.js.set_ready_state(state);
        self.js
            .dispatch_global_event("document", "readystatechange");
    }
}

// Recursive helper that appends every `<script>` body found under `node` to
// `out`, in document (tree) order. Each entry is paired with a label used
// for error reporting: external scripts (with a `src` attribute) keep the
// raw `src` value; inline scripts get a synthetic `{page_url}#inline-N` (page
// URL without query) where `N` is a 0-based index per inline script in
// document order — the label script error locations print.
// `inline_counter` is threaded through the recursion so siblings and nested
// trees share a single sequence — that keeps the labels stable across the
// whole document. A `src` whose body is missing from the map silently
// produces no entry (fetch failure already logged upstream). Recursion stops
// at the script tag itself so a `<script>` is captured exactly once.
/// One document `<script>` to run: its text, the label errors are located
/// by, and the element (`document.currentScript`).
#[derive(Debug)]
pub(super) struct ScriptSource {
    pub(super) source: String,
    pub(super) url: String,
    node: NodeId,
    /// Classic, module or import map (round 5 3d).
    pub(super) kind: ScriptKind,
    /// `nomodule` is set — runs today, skipped once modules run (round 5
    /// 3d); counted apart for the probe's ③ (P1).
    nomodule: bool,
    /// When it runs relative to the end of parsing (round 5 3a).
    timing: ScriptTiming,
}

/// When a document script runs (compat round 5 3a). HTML runs a
/// parser-blocking script where the parser meets it, an `async` one as
/// soon as it arrives, a `defer` one after parsing, before
/// `DOMContentLoaded`. Every body is fetched before the document is
/// installed, so `async` is approximated as "at the end of parsing, before
/// the deferred ones, in document order" — a cached async script also
/// runs before `DOMContentLoaded` in Chrome, and later would miss the
/// listeners it adds for that event (docs/compat-round5.md 3a).
/// What a document `<script>` is (compat round 5 3d).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ScriptKind {
    Classic,
    /// `src` set: `url` is its absolute URL and `source` the pre-fetched
    /// body (`fetched` false = missing — `error`).
    ModuleExternal {
        fetched: bool,
    },
    /// `url` is its `{page}#module-{n}` label.
    ModuleInline,
    /// `source` is the map's JSON text; merged where the parser meets it.
    ImportMap,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ScriptTiming {
    Blocking,
    Async,
    Defer,
}

impl ScriptTiming {
    /// `async` / `defer` only mean something on an external script (an
    /// inline classic ignores both — HTML); `async` wins over `defer`.
    fn of_classic(element: &dom::ElementData) -> Self {
        if !element.attributes.contains_key("src") {
            ScriptTiming::Blocking
        } else if element.attributes.contains_key("async") {
            ScriptTiming::Async
        } else if element.attributes.contains_key("defer") {
            ScriptTiming::Defer
        } else {
            ScriptTiming::Blocking
        }
    }

    /// A module script is deferred unless it has `async` (inline ones
    /// too — HTML).
    fn of_module(element: &dom::ElementData) -> Self {
        if element.attributes.contains_key("async") {
            ScriptTiming::Async
        } else {
            ScriptTiming::Defer
        }
    }
}

pub(super) fn collect_script_sources(
    document: &dom::Document,
    node_id: NodeId,
    externals: &HashMap<String, String>,
    page_url: &str,
    inline_counter: &mut usize,
    out: &mut Vec<ScriptSource>,
) {
    let Some(node) = document.get(node_id) else {
        return;
    };
    if let NodeType::Element(elem) = &node.node_type
        && elem.tag_name.eq_ignore_ascii_case("script")
    {
        // HTML spec: only "classic" script types execute as JS. Real
        // pages routinely embed `<script type="application/ld+json">`
        // (SEO metadata) and `<script type="application/json">`
        // (config blocks); evaluating those as JS produces spurious
        // SyntaxErrors. ES modules (`type="module"`) need a module
        // loader the toy doesn't have — skipping them avoids running
        // module code in a script context where `import` / `export`
        // would also fail to parse.
        let type_attr = elem.attributes.get("type").map(String::as_str);
        if is_module_script_type(type_attr) {
            collect_module_script(document, node_id, elem, externals, page_url, out);
            return;
        }
        if is_import_map_type(type_attr) {
            // An external import map is not a thing (HTML) — ignored.
            if !elem.attributes.contains_key("src") {
                out.push(ScriptSource {
                    source: script_text(document, node_id),
                    url: String::new(),
                    node: node_id,
                    kind: ScriptKind::ImportMap,
                    nomodule: false,
                    timing: ScriptTiming::Blocking,
                });
            }
            return;
        }
        if !is_classic_script_type(type_attr) {
            return;
        }
        let nomodule = elem.attributes.contains_key("nomodule");
        if nomodule {
            // Modules run (round 5 3d): a `nomodule` classic is the
            // fallback for browsers without them — skipped (HTML).
            return;
        }
        let timing = ScriptTiming::of_classic(elem);
        if let Some(src) = elem.attributes.get("src") {
            if let Some(body) = data_script_body(src) {
                // A `data:` script (10차 고침 묶음): its text is in the
                // page; one that doesn't decode is skipped like a failed
                // fetch. Labelled `{page}#data-{n}` — the URL itself can
                // be megabytes long.
                if let Some(body) = body {
                    let n = out.iter().filter(|s| is_data_label(&s.url)).count();
                    let page = crate::js::error_location::display_url(page_url);
                    out.push(ScriptSource {
                        source: body,
                        url: format!("{page}#data-{n}"),
                        node: node_id,
                        kind: ScriptKind::Classic,
                        nomodule,
                        timing,
                    });
                }
                return;
            }
            if let Some(body) = externals.get(src) {
                out.push(ScriptSource {
                    source: body.clone(),
                    url: src.clone(),
                    node: node_id,
                    kind: ScriptKind::Classic,
                    nomodule,
                    timing,
                });
            }
            return;
        }
        let mut source = String::new();
        for child_id in &node.children {
            if let Some(NodeType::Text(text)) = document.get(*child_id).map(|n| &n.node_type) {
                source.push_str(text);
            }
        }
        if !source.trim().is_empty() {
            // `{page url without query}#inline-{n}`, n counting from 0 —
            // the label error locations print (docs/compat-round3.md 0.5).
            let page = crate::js::error_location::display_url(page_url);
            out.push(ScriptSource {
                source,
                url: format!("{page}#inline-{inline_counter}"),
                node: node_id,
                kind: ScriptKind::Classic,
                nomodule,
                timing,
            });
            *inline_counter += 1;
        }
        return;
    }
    for child in &node.children {
        collect_script_sources(document, *child, externals, page_url, inline_counter, out);
    }
}

/// The external classic scripts (not `data:`, not `nomodule`) under
/// `roots`, tree order: element, raw `src`, timing.
fn written_externals(
    document: &dom::Document,
    roots: &[NodeId],
) -> Vec<(NodeId, String, ScriptTiming)> {
    let mut out = Vec::new();
    let mut stack: Vec<NodeId> = roots.iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(elem) = &node.node_type {
            if elem.tag_name.eq_ignore_ascii_case("script") {
                let type_attr = elem.attributes.get("type").map(String::as_str);
                if let Some(src) = elem.attributes.get("src")
                    && is_classic_script_type(type_attr)
                    && !elem.attributes.contains_key("nomodule")
                    && data_script_body(src).is_none()
                {
                    out.push((id, src.clone(), ScriptTiming::of_classic(elem)));
                }
                continue;
            }
            stack.extend(node.children.iter().rev().copied());
        }
    }
    out
}

/// Each node's place in tree order (`document.write` keeps the `async` /
/// `defer` lists in document order with it — 10th survey A6).
fn tree_positions(document: &dom::Document) -> HashMap<NodeId, usize> {
    let mut order = HashMap::new();
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let next = order.len();
        order.insert(id, next);
        if let Some(node) = document.get(id) {
            stack.extend(node.children.iter().rev().copied());
        }
    }
    order
}

/// Whether `label` is a parser-inserted `data:` script's `{page}#data-{n}`.
fn is_data_label(label: &str) -> bool {
    label
        .rsplit_once('#')
        .is_some_and(|(_, fragment)| fragment.starts_with("data-"))
}

/// The classic script a `data:` URL `src` holds (10차 고침 묶음 —
/// instagram and threads keep most of their boot code in `<script
/// src="data:…">`, which the engine used to skip without a word, s10-3):
/// `None` when `src` isn't a `data:` URL, `Some(None)` when it doesn't
/// decode to UTF-8 text (the script's `error`). Running it trusts nothing
/// new — the text is in the page, as an inline script's is (HTML runs it
/// in the page's origin too). `blob:` and `javascript:` stay refused, and
/// module scripts and `import()` still load only `http(s)` (compat round
/// 5 보안).
pub(crate) fn data_script_body(src: &str) -> Option<Option<String>> {
    let src = src.trim();
    if !src
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("data:"))
    {
        return None;
    }
    Some(mb_dom::resource::data_url_bytes(src).and_then(|bytes| String::from_utf8(bytes).ok()))
}

/// A document `<script type=module>` (compat round 5 3d): external ones
/// carry their absolute URL and pre-fetched body (MIME-checked by
/// `resource::load_scripts`), inline ones a `{page}#module-{n}` label (`n`
/// counts the document's inline modules — the classic `#inline-n` labels
/// keep their numbers).
fn collect_module_script(
    document: &dom::Document,
    node_id: NodeId,
    elem: &dom::ElementData,
    externals: &HashMap<String, String>,
    page_url: &str,
    out: &mut Vec<ScriptSource>,
) {
    let timing = ScriptTiming::of_module(elem);
    if let Some(src) = elem.attributes.get("src") {
        crate::js::note_module_script();
        let body = externals.get(src);
        out.push(ScriptSource {
            source: body.cloned().unwrap_or_default(),
            url: crate::js::resolve_module_src(page_url, src),
            node: node_id,
            kind: ScriptKind::ModuleExternal {
                fetched: body.is_some(),
            },
            nomodule: false,
            timing,
        });
        return;
    }
    let source = script_text(document, node_id);
    if source.trim().is_empty() {
        return;
    }
    crate::js::note_module_script();
    let n = out
        .iter()
        .filter(|s| s.kind == ScriptKind::ModuleInline)
        .count();
    let page = crate::js::error_location::display_url(page_url);
    out.push(ScriptSource {
        source,
        url: format!("{page}#module-{n}"),
        node: node_id,
        kind: ScriptKind::ModuleInline,
        nomodule: false,
        timing,
    });
}

/// A script element's text: its direct Text children.
fn script_text(document: &dom::Document, node_id: NodeId) -> String {
    let mut text = String::new();
    if let Some(node) = document.get(node_id) {
        for child_id in &node.children {
            if let Some(NodeType::Text(chunk)) = document.get(*child_id).map(|n| &n.node_type) {
                text.push_str(chunk);
            }
        }
    }
    text
}

// Whether a `<script type="...">` value identifies a *classic* script
// (i.e. the kind we should hand to the JS engine). Per HTML spec the
// type attribute's value, case-insensitively trimmed of leading and
// trailing ASCII whitespace, runs through these rules:
//
//   - missing or empty → classic
//   - "module" → ES module (we don't run it; future module-loader work)
//   - "importmap" → import map data (we don't run it)
//   - any of the JavaScript MIME-type aliases → classic
//   - anything else (json, ld+json, application/x-handlebars-template, …)
//     is a *data block* and must NOT execute
//
// The MIME alias list mirrors the spec's "JavaScript MIME type" table
// (text/javascript and friends). MIME parameters like ";version=1.7"
// are stripped before matching since real pages occasionally include
// them. Any leading/trailing whitespace on the attribute value is
// trimmed too — `type=" text/javascript "` is technically malformed
// but appears in older hand-written HTML.
pub(crate) fn is_classic_script_type(type_attr: Option<&str>) -> bool {
    let Some(value) = type_attr else {
        return true;
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return true;
    }
    // Strip MIME parameters (everything after the first `;`) before
    // matching. The spec's "JavaScript MIME type" check is essentially
    // a lookup against the bare type/subtype.
    let bare = trimmed
        .split_once(';')
        .map(|(prefix, _)| prefix.trim())
        .unwrap_or(trimmed);
    matches!(
        bare.to_ascii_lowercase().as_str(),
        "application/ecmascript"
            | "application/javascript"
            | "application/x-ecmascript"
            | "application/x-javascript"
            | "text/ecmascript"
            | "text/javascript"
            | "text/javascript1.0"
            | "text/javascript1.1"
            | "text/javascript1.2"
            | "text/javascript1.3"
            | "text/javascript1.4"
            | "text/javascript1.5"
            | "text/jscript"
            | "text/livescript"
            | "text/x-ecmascript"
            | "text/x-javascript"
    )
}

/// `type="module"` (ASCII case-insensitive, trimmed — HTML).
pub(crate) fn is_module_script_type(type_attr: Option<&str>) -> bool {
    type_attr.is_some_and(|t| t.trim().eq_ignore_ascii_case("module"))
}

/// `type="importmap"` (compat round 5 3d).
pub(crate) fn is_import_map_type(type_attr: Option<&str>) -> bool {
    type_attr.is_some_and(|t| t.trim().eq_ignore_ascii_case("importmap"))
}

/// A `<script>` has non-blank text among its text children (what an
/// inline script would run).
pub(crate) fn has_script_text(document: &dom::Document, script: NodeId) -> bool {
    document.get(script).is_some_and(|node| {
        node.children.iter().any(|&child| {
            matches!(document.get(child).map(|n| &n.node_type), Some(NodeType::Text(t)) if !t.trim().is_empty())
        })
    })
}
