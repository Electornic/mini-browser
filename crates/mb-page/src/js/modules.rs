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

use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{Ctx, Exception, Module, Object, Result, Value, qjs};

use super::console::{self, ConsoleBuffer, ScriptSources};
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
    /// Entry bodies the host already has (absolute URL → source): the
    /// navigation's pre-fetch, an inserted module's fetch.
    prefetched: HashMap<String, String>,
}

pub(crate) type SharedModuleHost = Rc<RefCell<ModuleHost>>;

impl ModuleHost {
    /// Hand the loader an entry's body so `import`ing its URL doesn't fetch
    /// it again.
    pub(crate) fn prefetch(&mut self, url: &str, body: String) {
        self.prefetched.insert(url.to_string(), body);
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
        None => eprintln!("[module] ignored an import map that is not a JSON object"),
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
                    eprintln!("[console.warn] {text}");
                    console::push(&self.console, "warn", text);
                }
                return Err(Exception::throw_type(
                    ctx,
                    &format!("{FETCH_FAILED} {shown}: over the module graph limit"),
                ));
            }
            host.loaded += 1;
            host.prefetched.remove(name)
        };
        let body = match prefetched {
            Some(body) => body,
            None => {
                let fetched = net::Url::parse(name).and_then(|url| net::load_module_script(&url));
                match fetched {
                    Ok(body) => body,
                    Err(err) => {
                        eprintln!("[module] {shown}: {err:?}");
                        super::insertion::note_timeout(&self.console, &shown, &err);
                        return Err(Exception::throw_type(
                            ctx,
                            &format!("{FETCH_FAILED} {shown}"),
                        ));
                    }
                }
            }
        };
        self.sources
            .borrow_mut()
            .insert(name.to_string(), Rc::from(body.as_str()));
        compile(ctx, name, name, &body)
    }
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
