// ES modules (compat round 5 step 3d — docs/compat-round5.md "3d", D2 가).
//
// QuickJS does the module semantics (linking, evaluation order, cycles,
// top-level `await`, `import()` as a job); this file is the host part it
// asks for through `Runtime::set_loader`:
//
// - **Resolver** (HTML "resolve a module specifier"): the base is the
//   importer — a module's name (its absolute URL), or for `import()` in a
//   classic script that script's label (the raw `src`, or
//   `{page}#inline-n` / `#dynamic-n`), resolved against the document URL —
//   which turns a relative `src` label into the script's own URL. Then the
//   merged import map (scopes, then top-level `imports`), then URL-like
//   specifiers; a bare specifier nothing maps is a `TypeError`. Only
//   `http(s)` results load — `data:` / `blob:` / `javascript:` never run
//   (compat round 5 보안). A load the host starts itself (a document or
//   inserted `<script type=module src>`) has no importer and skips the
//   map (HTML: a `src` is a URL, not a specifier).
// - **Loader**: a pre-fetched entry body, else a blocking
//   `net::load_module_script` (same cache; 200 and a JavaScript MIME type
//   only). Caps: 1,000 modules a document, 64 deep (one warning line). The
//   body is kept under the module URL in the console's script sources so
//   errors can point into it.
// - `import.meta.url`: QuickJS leaves `import.meta` empty, and rquickjs
//   only exposes it on an evaluated module — too late for a top-level
//   `new URL('./x', import.meta.url)`. So the module is compiled through
//   `Module::from_load_fn` with [`compile_pending`], which sets `url`
//   before anything runs (the one `unsafe` here — see its comment).
//
// Import maps merge (HTML today, Chrome 133): a later map's rule for a
// specifier already mapped, or already resolved, is ignored.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::{CString, c_char};
use std::rc::Rc;
use std::sync::mpsc;

use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{Ctx, Exception, Module, Object, Result, Value, qjs};

use super::console::{self, ConsoleBuffer, ScriptSources};
use super::wake::WakeSlot;
use crate::async_runtime::Line;
use crate::net;

/// Modules one document may load (compat round 5 공통 규칙).
pub(crate) const MAX_MODULES: usize = 1000;
/// How deep a static import chain may go below its entry.
pub(crate) const MAX_MODULE_DEPTH: usize = 64;

/// The message a graph fetch failure rejects with — the host tells it from
/// an evaluation error by this prefix (a fetch failure is the script's
/// `error` event, not an "Uncaught" line).
pub(crate) const FETCH_FAILED: &str = "Failed to fetch module";

/// One import map's rules: normalized specifier key → resolved URL
/// (`None` = the map blocks it). Kept sorted by key, longest-first order
/// (descending code units), as HTML iterates them.
type Rules = Vec<(String, Option<String>)>;

#[derive(Default, Debug)]
struct ImportMap {
    imports: Rules,
    /// Scope prefix (absolute URL) → rules, sorted like the rules.
    scopes: Vec<(String, Rules)>,
}

/// One document's module state (lives in its `JsRuntime`).
#[derive(Default)]
pub(crate) struct ModuleHost {
    map: ImportMap,
    /// Normalized specifiers resolved so far (a later map may not remap
    /// them).
    resolved: HashSet<String>,
    /// Module URL → how deep below an entry it was first imported.
    depth: HashMap<String, usize>,
    loaded: usize,
    cap_reported: bool,
    /// What came before the loader asked for it (absolute URL → source): an
    /// entry's body, from the navigation or an inserted module's fetch, and
    /// the downloads of `inflight` that are over.
    prefetched: HashMap<String, Fetched>,
    /// Static imports downloading ahead of the loader asking for them
    /// (compat round 7 4b): absolute URL → the worker's answer.
    inflight: HashMap<String, Download>,
    line: Line,
    /// URLs loaded or started already (no second prefetch), and how deep
    /// below its entry each was found.
    seen: HashMap<String, usize>,
    /// The http(s) modules each one read so far imports (static imports):
    /// what its run waits for.
    imports: HashMap<String, Vec<String>>,
    /// Rung for each download that is over.
    wake: WakeSlot,
}

type Fetched = std::result::Result<String, net::NetworkError>;
type Download = mpsc::Receiver<Fetched>;

fn worker_gone() -> net::NetworkError {
    net::NetworkError::Io("download worker went away".into())
}

/// Prefetches one document may start (on top of what the loader asks).
const MAX_PREFETCHES: usize = MAX_MODULES;

pub(crate) type SharedModuleHost = Rc<RefCell<ModuleHost>>;

impl ModuleHost {
    /// Hand the loader an entry's body so `import`ing its URL doesn't fetch
    /// it again.
    pub(crate) fn prefetch(&mut self, url: &str, body: String) {
        self.prefetched.insert(url.to_string(), Ok(body));
    }

    pub(crate) fn set_wake(&mut self, wake: WakeSlot) {
        self.wake = wake;
    }

    /// The body of a module script from `url`, which waits for what it imports:
    /// what imports it back has it here.
    pub(crate) fn has_entry(&mut self, url: &str, body: &str) {
        if !matches!(self.prefetched.get(url), Some(Ok(_))) {
            self.prefetch(url, body.to_string());
            self.inflight.remove(url);
            self.seen.insert(url.to_string(), 0);
        }
    }

    /// Whether the module `source`, which goes by `name`, can run with nothing
    /// to wait for: all it imports, and what that imports, is in. Starts the
    /// downloads of what isn't. (Static imports; an `import()` is asked for
    /// when it runs.)
    pub(crate) fn is_graph_in(&mut self, name: &str, source: &str) -> bool {
        self.prefetch_imports(name, source);
        loop {
            let over: Vec<(String, Fetched)> = self
                .inflight
                .iter()
                .filter_map(|(url, download)| match download.try_recv() {
                    Ok(fetched) => Some((url.clone(), fetched)),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Some((url.clone(), Err(worker_gone())))
                    }
                })
                .collect();
            if over.is_empty() {
                break;
            }
            for (url, fetched) in over {
                self.inflight.remove(&url);
                if let Ok(source) = &fetched {
                    self.prefetch_imports(&url, source);
                }
                self.prefetched.insert(url, fetched);
            }
        }
        // (What is too deep isn't loaded, so nothing waits for it: none of it
        // was started.)
        let mut seen = HashSet::new();
        let mut next = vec![name];
        while let Some(name) = next.pop() {
            if self.inflight.contains_key(name) {
                return false;
            }
            if seen.insert(name) {
                next.extend(
                    self.imports
                        .get(name)
                        .into_iter()
                        .flatten()
                        .map(String::as_str),
                );
            }
        }
        true
    }

    /// Start downloading, on workers, the static imports `source` names
    /// (compat round 7 4b): QuickJS asks for a graph's modules one at a
    /// time, depth first, so without this each level of imports waited
    /// for the one above it. Resolution here has no side effects (a
    /// speculative resolve must not pin an import map rule); a specifier
    /// that resolves to nothing, or not to http(s), is left to the
    /// loader. A wrong guess (an `import` inside a string) costs one
    /// download nobody uses.
    fn prefetch_imports(&mut self, importer: &str, source: &str) {
        if self.imports.contains_key(importer) {
            return;
        }
        let mut imports = Vec::new();
        if let Ok(base) = url::Url::parse(importer) {
            self.prefetch_from(importer, &base, source, &mut imports);
        }
        self.imports.insert(importer.to_string(), imports);
    }

    fn prefetch_from(
        &mut self,
        importer: &str,
        base: &url::Url,
        source: &str,
        imports: &mut Vec<String>,
    ) {
        let depth = self.seen.get(importer).map_or(1, |above| above + 1);
        if depth > MAX_MODULE_DEPTH {
            return;
        }
        for (specifier, is_sure) in static_import_specifiers(source) {
            if self.seen.len() >= MAX_PREFETCHES {
                return;
            }
            let as_url = url_like(&specifier, Some(base));
            let normalized = as_url
                .as_ref()
                .map_or_else(|| specifier.clone(), |u| u.to_string());
            let url = match self.map.lookup(importer, &normalized) {
                Ok(Some(mapped)) => mapped,
                Ok(None) => match as_url {
                    Some(url) => url.to_string(),
                    None => continue,
                },
                Err(_) => continue,
            };
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                continue;
            }
            if is_sure {
                imports.push(url.clone());
            }
            if self.prefetched.contains_key(&url) || self.seen.contains_key(&url) {
                continue;
            }
            self.seen.insert(url.clone(), depth);
            let Ok(parsed) = net::Url::parse(&url) else {
                continue;
            };
            let (sender, receiver) = mpsc::channel();
            let wake = self.wake.clone();
            self.line.run(move || {
                let _ = sender.send(net::load_module_script(&parsed));
                wake.ring();
            });
            self.inflight.insert(url, receiver);
        }
    }

    /// Merge one `<script type=importmap>`'s rules (already parsed).
    fn merge(&mut self, new: ImportMap) {
        let resolved = &self.resolved;
        let blocked = |key: &str| {
            resolved.contains(key)
                || (key.ends_with('/') && resolved.iter().any(|r| r.starts_with(key)))
        };
        for (scope, rules) in new.scopes {
            let index = match self.map.scopes.iter().position(|(s, _)| *s == scope) {
                Some(i) => i,
                None => {
                    self.map.scopes.push((scope, Vec::new()));
                    self.map.scopes.len() - 1
                }
            };
            let existing = &mut self.map.scopes[index].1;
            for (key, value) in rules {
                if existing.iter().any(|(k, _)| *k == key) || blocked(&key) {
                    continue;
                }
                existing.push((key, value));
            }
            sort_rules(existing);
        }
        self.map
            .scopes
            .sort_by(|(a, _), (b, _)| b.as_bytes().cmp(a.as_bytes()));
        for (key, value) in new.imports {
            if self.map.imports.iter().any(|(k, _)| *k == key) || blocked(&key) {
                continue;
            }
            self.map.imports.push((key, value));
        }
        sort_rules(&mut self.map.imports);
    }

    /// HTML "resolve a module specifier": `Err` is the `TypeError` text.
    fn resolve(
        &mut self,
        specifier: &str,
        base: Option<&url::Url>,
        use_map: bool,
    ) -> std::result::Result<String, String> {
        let as_url = url_like(specifier, base);
        let normalized = as_url
            .as_ref()
            .map_or_else(|| specifier.to_string(), |u| u.to_string());
        let mapped = if use_map {
            let base = base.map_or("", url::Url::as_str);
            self.map.lookup(base, &normalized)?
        } else {
            None
        };
        let Some(result) = mapped.or_else(|| as_url.map(|u| u.to_string())) else {
            return Err(format!(
                "Failed to resolve module specifier \"{specifier}\": relative references must start with \"/\", \"./\" or \"../\""
            ));
        };
        self.resolved.insert(normalized);
        let scheme = result.split(':').next().unwrap_or("");
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return Err(format!(
                "{FETCH_FAILED}: only http(s) modules run (not \"{scheme}:\")"
            ));
        }
        Ok(result)
    }
}

impl ImportMap {
    fn lookup(&self, base: &str, normalized: &str) -> std::result::Result<Option<String>, String> {
        for (prefix, rules) in &self.scopes {
            if (prefix == base || (prefix.ends_with('/') && base.starts_with(prefix.as_str())))
                && let Some(found) = match_rules(rules, normalized)?
            {
                return Ok(Some(found));
            }
        }
        match_rules(&self.imports, normalized)
    }
}

/// HTML "resolve an imports match".
fn match_rules(rules: &Rules, normalized: &str) -> std::result::Result<Option<String>, String> {
    let blocked =
        || format!("Failed to resolve module specifier \"{normalized}\": blocked by an import map");
    for (key, value) in rules {
        if key == normalized {
            return value.clone().map(Some).ok_or_else(blocked);
        }
        // HTML also asks that a URL-like specifier be "special" for a
        // prefix match — every URL that loads here (http(s)) is.
        if key.ends_with('/') && normalized.starts_with(key.as_str()) {
            let Some(value) = value else {
                return Err(blocked());
            };
            let after = &normalized[key.len()..];
            let joined = url::Url::parse(value)
                .and_then(|v| v.join(after))
                .map_err(|_| blocked())?;
            // A prefix match must stay under its target (no `../` escape).
            if !joined.as_str().starts_with(value.as_str()) {
                return Err(blocked());
            }
            return Ok(Some(joined.to_string()));
        }
    }
    Ok(None)
}

fn sort_rules(rules: &mut Rules) {
    rules.sort_by(|(a, _), (b, _)| b.as_bytes().cmp(a.as_bytes()));
}

/// HTML "resolve a URL-like module specifier".
fn url_like(specifier: &str, base: Option<&url::Url>) -> Option<url::Url> {
    if specifier.starts_with('/') || specifier.starts_with("./") || specifier.starts_with("../") {
        return base?.join(specifier).ok();
    }
    url::Url::parse(specifier).ok()
}

/// What an importer's name or a script label resolves against: itself if
/// it is an absolute URL, else the document URL (relative labels are raw
/// `src` values — resolving them gives the script's own URL).
fn base_url(document_url: &str, base: &str) -> Option<url::Url> {
    if let Ok(document) = url::Url::parse(document_url) {
        if base.is_empty() {
            return Some(document);
        }
        if let Ok(joined) = document.join(base) {
            return Some(joined);
        }
    }
    url::Url::parse(base).ok()
}

/// Parse one import map's JSON text against the document URL (HTML "parse
/// an import map string"; invalid entries are dropped, not fatal). `None`
/// when the text isn't a JSON object.
fn parse_import_map(ctx: &Ctx<'_>, text: &str, document_url: &str) -> Option<ImportMap> {
    let value: Value = ctx.json_parse(text.as_bytes().to_vec()).ok()?;
    let top = value.as_object()?;
    let base = url::Url::parse(document_url).ok();
    let rules_of = |object: &Object<'_>| -> Rules {
        let mut rules = Rules::new();
        for (key, value) in object.props::<String, Value>().flatten() {
            if key.is_empty() {
                continue;
            }
            let key = url_like(&key, base.as_ref()).map_or(key, |u| u.to_string());
            let target = value
                .as_string()
                .and_then(|s| s.to_string().ok())
                .and_then(|s| url_like(&s, base.as_ref()))
                .map(|u| u.to_string());
            rules.push((key, target));
        }
        sort_rules(&mut rules);
        rules
    };
    let imports = top
        .get::<_, Object<'_>>("imports")
        .ok()
        .map(|o| rules_of(&o))
        .unwrap_or_default();
    let mut scopes = Vec::new();
    if let Ok(object) = top.get::<_, Object<'_>>("scopes") {
        for (prefix, rules) in object.props::<String, Object<'_>>().flatten() {
            let prefix = match base.as_ref().map(|b| b.join(&prefix)) {
                Some(Ok(url)) => url.to_string(),
                _ => match url::Url::parse(&prefix) {
                    Ok(url) => url.to_string(),
                    Err(_) => continue,
                },
            };
            scopes.push((prefix, rules_of(&rules)));
        }
    }
    Some(ImportMap { imports, scopes })
}

/// Register a `<script type=importmap>`'s text (document or inserted).
/// Text that isn't a JSON object is ignored (Chrome reports it; nothing
/// changes).
pub(crate) fn register_import_map(
    ctx: &Ctx<'_>,
    host: &SharedModuleHost,
    text: &str,
    document_url: &str,
) {
    match parse_import_map(ctx, text, document_url) {
        Some(map) => host.borrow_mut().merge(map),
        None => page_log!("[module] ignored an import map that is not a JSON object"),
    }
}

/// The resolver half `Runtime::set_loader` takes.
pub(crate) struct HostResolver {
    pub(crate) host: SharedModuleHost,
    pub(crate) location_url: Rc<RefCell<String>>,
}

impl Resolver for HostResolver {
    fn resolve<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> Result<String> {
        let document_url = self.location_url.borrow().clone();
        let base_url = base_url(&document_url, base);
        let mut host = self.host.borrow_mut();
        // No importer = the host's own entry load: a `src` URL, not mapped.
        let resolved = host
            .resolve(name, base_url.as_ref(), !base.is_empty())
            .map_err(|message| Exception::throw_type(ctx, &message))?;
        let below = host.depth.get(base).copied().unwrap_or(0);
        host.depth.entry(resolved.clone()).or_insert(below + 1);
        Ok(resolved)
    }
}

/// The loader half `Runtime::set_loader` takes.
pub(crate) struct HostLoader {
    pub(crate) host: SharedModuleHost,
    pub(crate) sources: ScriptSources,
    pub(crate) console: ConsoleBuffer,
}

impl Loader for HostLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> Result<Module<'js, Declared>> {
        let shown = super::error_location::display_url(name);
        let prefetched = {
            let mut host = self.host.borrow_mut();
            let depth = host.depth.get(name).copied().unwrap_or(0);
            if depth > MAX_MODULE_DEPTH || host.loaded >= MAX_MODULES {
                if !host.cap_reported {
                    host.cap_reported = true;
                    let text = format!(
                        "module graph over its limit ({MAX_MODULES} modules, {MAX_MODULE_DEPTH} deep) — {shown} and the rest are not loaded"
                    );
                    page_log!("[console.warn] {text}");
                    console::push(&self.console, "warn", text);
                }
                return Err(Exception::throw_type(
                    ctx,
                    &format!("{FETCH_FAILED} {shown}: over the module graph limit"),
                ));
            }
            host.loaded += 1;
            host.seen.entry(name.to_string()).or_insert(depth);
            match host.prefetched.remove(name) {
                Some(fetched) => Ok(fetched),
                None => Err(host.inflight.remove(name)),
            }
        };
        let fetched = match prefetched {
            Ok(fetched) => fetched,
            Err(Some(download)) => download.recv().unwrap_or_else(|_| Err(worker_gone())),
            Err(None) => net::Url::parse(name).and_then(|url| net::load_module_script(&url)),
        };
        let body = match fetched {
            Ok(body) => body,
            Err(err) => {
                page_log!("[module] {shown}: {err:?}");
                super::insertion::note_timeout(&self.console, &shown, &err);
                return Err(Exception::throw_type(
                    ctx,
                    &format!("{FETCH_FAILED} {shown}"),
                ));
            }
        };
        self.host.borrow_mut().prefetch_imports(name, &body);
        self.sources
            .borrow_mut()
            .insert(name.to_string(), Rc::from(body.as_str()));
        compile(ctx, name, name, &body)
    }
}

/// The specifiers of `source`'s static `import … from "x"`, `import "x"`
/// and `export … from "x"` statements, found by a light scan (no parse):
/// the keyword, then only import-clause characters (names, `{ } , *`,
/// spaces) up to a quote, with `from` right before it (or nothing, for a
/// bare `import "x"`). `import(` and `import.meta` are not imports. `false`
/// beside one that stands in a comment or a text (see [`in_code`]).
fn static_import_specifiers(source: &str) -> Vec<(String, bool)> {
    let bytes = source.as_bytes();
    let is_name = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$';
    let mut found = Vec::new();
    let mut at = 0;
    // Where the last scan ended, and where the text before that ended but for
    // spaces: a keyword in between comes to the same place.
    let (mut i, mut end) = (0, 0);
    while let Some(offset) = source[at..].find("port") {
        let keyword_end = at + offset + 4;
        at = keyword_end;
        if keyword_end < 6 {
            continue;
        }
        let start = keyword_end - 6;
        let export = match &bytes[start..keyword_end] {
            b"import" => false,
            b"export" => true,
            _ => continue,
        };
        if start > 0 && (is_name(bytes[start - 1]) || bytes[start - 1] == b'.') {
            continue;
        }
        if i < keyword_end {
            i = keyword_end;
            while bytes.get(i).is_some_and(|&b| {
                is_name(b) || b.is_ascii_whitespace() || matches!(b, b'{' | b'}' | b',' | b'*')
            }) {
                i += 1;
            }
            end = keyword_end + source[keyword_end..i].trim_end().len();
        }
        let Some(&quote) = bytes.get(i).filter(|&&b| b == b'"' || b == b'\'') else {
            continue;
        };
        let clause = &source[keyword_end..end.max(keyword_end)];
        let from = clause.ends_with("from")
            && (clause.len() == 4 || !is_name(clause.as_bytes()[clause.len() - 5]));
        if !(from || (clause.is_empty() && !export)) {
            continue;
        }
        let Some(len) = source[i + 1..].find(quote as char) else {
            break;
        };
        let specifier = &source[i + 1..i + 1 + len];
        if !specifier.is_empty() && !specifier.contains('\n') {
            found.push((specifier.to_string(), start));
        }
        at = i + 1 + len;
        if found.len() >= 256 {
            break;
        }
    }
    let starts: Vec<usize> = found.iter().map(|(_, start)| *start).collect();
    let sure = in_code(bytes, &starts);
    let specifiers = found.into_iter().map(|(specifier, _)| specifier);
    specifiers.zip(sure).collect()
}

/// Which of `places` (ascending) of a script's text are code, and not in a
/// comment, a string, a template or a regular expression. Whether a `/`
/// starts one of those last is told from what comes before it, which is a
/// guess after a `)` or a `}`.
fn in_code(bytes: &[u8], places: &[usize]) -> Vec<bool> {
    // The end of a text that starts at `at`, past its `quote`.
    let skip = |mut at: usize, quote: u8, one_line: bool| {
        let mut in_class = false;
        while let Some(&b) = bytes.get(at) {
            at += 1;
            match b {
                b'\\' => at += 1,
                b'\n' if one_line => break,
                b'[' if quote == b'/' => in_class = true,
                b']' => in_class = false,
                _ if b == quote && !in_class => break,
                b'$' if quote == b'`' && bytes.get(at) == Some(&b'{') => break,
                _ => {}
            }
        }
        at
    };
    // Past a template's text, or past the `${` in it (`false`).
    let template = |at: usize, braces: &mut Vec<bool>| {
        let end = skip(at, b'`', false);
        let is_hole = bytes.get(end) == Some(&b'{') && bytes[end - 1] == b'$';
        braces.extend(is_hole.then_some(true));
        (end + usize::from(is_hole), !is_hole)
    };
    let is_name = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 0x80;
    let mut answers = Vec::with_capacity(places.len());
    // Each open `{`: whether it is a template's `${`.
    let mut braces: Vec<bool> = Vec::new();
    // Whether a value ended last, so that a `/` divides it.
    let mut after_value = false;
    let mut at = 0;
    while answers.len() < places.len() {
        let Some(&b) = bytes.get(at) else {
            answers.resize(places.len(), false);
            break;
        };
        // Code from here on, as far as `at` gets by the end of this turn
        // for a word; a text only starts here.
        let start = at;
        at += 1;
        let is_word = is_name(b);
        match b {
            b'/' if bytes.get(at) == Some(&b'/') => {
                while bytes.get(at).is_some_and(|&b| b != b'\n') {
                    at += 1;
                }
            }
            b'/' if bytes.get(at) == Some(&b'*') => {
                at += 1;
                while at < bytes.len() && !bytes[at..].starts_with(b"*/") {
                    at += 1;
                }
                at += 2;
            }
            b'/' if !after_value => {
                at = skip(at, b'/', true);
                after_value = true;
            }
            b'"' | b'\'' => {
                at = skip(at, b, true);
                after_value = true;
            }
            b'`' => {
                (at, after_value) = template(at, &mut braces);
            }
            b'{' => {
                braces.push(false);
                after_value = false;
            }
            b'}' if braces.pop() == Some(true) => {
                (at, after_value) = template(at, &mut braces);
            }
            b')' | b']' => after_value = true,
            _ if is_word => {
                while bytes.get(at).is_some_and(|&b| is_name(b)) {
                    at += 1;
                }
                after_value = !matches!(
                    &bytes[start..at],
                    b"return"
                        | b"typeof"
                        | b"case"
                        | b"in"
                        | b"of"
                        | b"delete"
                        | b"void"
                        | b"new"
                        | b"do"
                        | b"else"
                        | b"throw"
                        | b"await"
                        | b"yield"
                        | b"instanceof"
                );
            }
            _ if b.is_ascii_whitespace() => {}
            _ => after_value = false,
        }
        while places.get(answers.len()).is_some_and(|&place| place < at) {
            answers.push(is_word && places[answers.len()] == start);
        }
    }
    answers
}

/// Compile `source` as the module `name` with `import.meta.url` =
/// `meta_url`, not evaluated (its imports load when it is).
pub(crate) fn compile<'js>(
    ctx: &Ctx<'js>,
    name: &str,
    meta_url: &str,
    source: &str,
) -> Result<Module<'js, Declared>> {
    let pending = (CString::new(source)?, CString::new(meta_url)?);
    PENDING.with(|slot| *slot.borrow_mut() = Some(pending));
    // SAFETY: `compile_pending` is a `ModuleLoadFn` that returns either
    // null (with the context's exception set, or nothing to compile) or a
    // module it just compiled in this same `ctx` — what `from_load_fn`
    // requires. It runs synchronously inside this call, on this thread,
    // and takes the source this call put in `PENDING`.
    let module = unsafe { Module::from_load_fn(ctx.clone(), name, compile_pending) };
    PENDING.with(|slot| slot.borrow_mut().take());
    module
}

thread_local! {
    /// The (source, `import.meta.url`) `compile_pending` compiles next.
    static PENDING: RefCell<Option<(CString, CString)>> = const { RefCell::new(None) };
}

/// Compile the pending source as a module named `name` and set its
/// `import.meta.url` (what quickjs-libc's own loader does —
/// `js_module_set_import_meta`).
///
/// # Safety
/// `ctx` must be a live context and `name` a NUL-terminated string, as
/// QuickJS passes them; called only through [`compile`].
unsafe extern "C" fn compile_pending(
    ctx: *mut qjs::JSContext,
    name: *const c_char,
) -> *mut qjs::JSModuleDef {
    let Some((source, meta_url)) = PENDING.with(|slot| slot.borrow_mut().take()) else {
        return std::ptr::null_mut();
    };
    let flags = (qjs::JS_EVAL_TYPE_MODULE
        | qjs::JS_EVAL_FLAG_STRICT
        | qjs::JS_EVAL_FLAG_COMPILE_ONLY) as std::ffi::c_int;
    // SAFETY: `source` is NUL-terminated and `input_len` excludes the NUL,
    // as `JS_Eval` requires (rquickjs's own `eval_raw` does the same).
    let value = unsafe {
        qjs::JS_Eval(
            ctx,
            source.as_ptr(),
            source.as_bytes().len() as _,
            name,
            flags as _,
        )
    };
    // A compile error leaves the exception set on `ctx`; `from_load_fn`
    // turns the null into `Error::Exception`, which the caller catches.
    // SAFETY: reading the tag of a value `JS_Eval` returned.
    if unsafe { qjs::JS_VALUE_GET_TAG(value) } != qjs::JS_TAG_MODULE {
        if !unsafe { qjs::JS_IsException(value) } {
            // SAFETY: a value we own and won't use again.
            unsafe { qjs::JS_FreeValue(ctx, value) };
        }
        return std::ptr::null_mut();
    }
    // SAFETY: a `JS_TAG_MODULE` value's pointer is its `JSModuleDef`;
    // the module stays owned by the context (like `Module::declare`, the
    // compiled value is not freed).
    let module = unsafe { qjs::JS_VALUE_GET_PTR(value) }.cast::<qjs::JSModuleDef>();
    // SAFETY: `module` was just compiled in `ctx`. `JS_GetImportMeta`
    // returns a new reference (freed below); `JS_NewStringLen` makes a
    // string `JS_SetPropertyStr` takes ownership of.
    unsafe {
        let meta = qjs::JS_GetImportMeta(ctx, module);
        if qjs::JS_IsException(meta) {
            return std::ptr::null_mut();
        }
        let url = qjs::JS_NewStringLen(ctx, meta_url.as_ptr(), meta_url.as_bytes().len() as _);
        qjs::JS_SetPropertyStr(ctx, meta, c"url".as_ptr(), url);
        qjs::JS_FreeValue(ctx, meta);
    }
    module
}

#[cfg(test)]
mod tests {
    use super::static_import_specifiers;

    /// The ones a run waits for.
    fn sure(source: &str) -> Vec<String> {
        let found = static_import_specifiers(source);
        let sure = found.into_iter().filter(|(_, is_sure)| *is_sure);
        sure.map(|(specifier, _)| specifier).collect()
    }

    #[test]
    fn an_import_in_a_comment_or_a_text_is_a_guess() {
        let source = r#"
            // import './comment.js'
            /* import './block.js'; */
            import './a.js'; // it's
            const text = "import './text.js'", other = 'it\'s import "./other.js"';
            const long = `import './template.js' ${ f({ a: `import './inner.js'` }) } import './rest.js'`;
            const half = w / 2; const re = /['"`/]import '.\/re.js'/g.test(x) / 2;
            if (x) return /'/;
            export * from './b.js';
        "#;
        assert_eq!(sure(source), ["./a.js", "./b.js"]);
        // (Each may still be fetched ahead.)
        assert!(static_import_specifiers(source).len() > 5);
        for cut in 0..source.len() {
            static_import_specifiers(&source[..cut]);
        }
    }

    #[test]
    fn the_import_scan_finds_static_imports_only() {
        let source = "import a from './a.js';import{b as c,d}from\"./b.js\";import'./side.js';\
                      import * as ns from '../ns.js'; export { e } from './e.js'; export*from'./f.js';\
                      const lazy = import('./lazy.js'); const u = import.meta.url;\
                      x.import('./prop.js'); export const s = './not.js'; reimport('./no.js');\
                      const from = 1; import g, { h } from 'https://cdn.example/g.js';";
        assert_eq!(
            sure(source),
            [
                "./a.js",
                "./b.js",
                "./side.js",
                "../ns.js",
                "./e.js",
                "./f.js",
                "https://cdn.example/g.js"
            ]
        );
    }

    #[test]
    fn the_import_scan_looks_at_a_long_text_once() {
        // (A script with a long text of words in it took seconds.)
        let source = format!("`{}` ; import x from './x.js'", "import ".repeat(100_000));
        let started = std::time::Instant::now();
        assert_eq!(sure(&source), ["./x.js"]);
        assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
        let source = "import a import b from './b.js'; import import './c.js'";
        assert_eq!(sure(source), ["./b.js", "./c.js"]);
    }
}
