// CSS custom properties (`--*`) and `var()` substitution (compat round 3
// step 1c). Custom properties and every value containing `var()` arrive
// from the cascade as `Value::Unparsed` source text:
//
//   1. A node's own custom properties are substituted where they are
//      declared and the result is what descendants inherit (the spec's
//      computed value) — `CustomScope`, an `Rc` chain that only grows at
//      nodes declaring `--*` (step 1r).
//   2. Every other `Unparsed` value has its `var()`s replaced with text from
//      the scope, then is re-parsed with its property's parser — or its
//      shorthand's, taking its own longhand from the result — through a
//      per-style-pass memo keyed by (property or shorthand, text).
//   3. Failure at either step is "invalid at computed-value time": the
//      property becomes `unset` (inherited → the parent's value, otherwise
//      initial), never an earlier declaration from the cascade.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap},
    rc::Rc,
};

use cssparser::{Parser as CssParser, SourcePosition, Token};

use crate::css::{Declaration, MAX_VAR_NESTING, Value, properties};

use super::{PropertyMap, StyleReport, declaration_key};

/// The longest text a substitution may produce. `--a1: var(--a0) var(--a0)`
/// chains double it per level; past this the value is invalid (Chrome caps
/// substitution too). Robustness rule 3: bounded time and memory.
pub(super) const MAX_SUBSTITUTED_LEN: usize = 64 * 1024;

/// The custom properties in scope at a node: its own (substituted) values
/// over the parent's scope. `None` is the guaranteed-invalid value — a
/// cycle, a failed substitution, or `initial` — which shadows an ancestor's
/// definition. A node that declares none shares its parent's scope.
#[derive(Debug, Default)]
pub(super) struct CustomScope {
    vars: BTreeMap<String, Option<Rc<str>>>,
    parent: Option<Rc<CustomScope>>,
}

impl CustomScope {
    /// The scope of a node declaring `own` (`--*` → `Value::Unparsed`)
    /// under `parent`: each is substituted here, references to the node's
    /// other custom properties resolved first (cycles → invalid).
    pub(super) fn child(parent: &Rc<CustomScope>, own: PropertyMap) -> Rc<CustomScope> {
        let mut raws: BTreeMap<String, Option<String>> = BTreeMap::new();
        for (name, value) in own {
            let Value::Unparsed { raw, .. } = value else {
                continue;
            };
            match raw.to_ascii_lowercase().as_str() {
                // Custom properties inherit: these keep the parent's value.
                "inherit" | "unset" | "revert" | "revert-layer" => {}
                "initial" => {
                    raws.insert(name, None);
                }
                _ => {
                    raws.insert(name, Some(raw));
                }
            }
        }
        if raws.is_empty() {
            return Rc::clone(parent);
        }
        let mut own = OwnProperties {
            raws: &raws,
            parent,
            resolved: BTreeMap::new(),
            too_deep_from: BTreeMap::new(),
            in_progress: Vec::new(),
            cyclic: BTreeMap::new(),
        };
        for name in raws.keys() {
            own.resolve(name, 0, &Cell::new(false));
        }
        let resolved = own.resolved;
        Rc::new(CustomScope {
            vars: resolved,
            parent: Some(Rc::clone(parent)),
        })
    }

    /// Whether `self` and `other` give every `var()` the same text: the
    /// same scope, or the same own values over parents that are (compat
    /// round 8 3단계 — a node restyled with nothing changed keeps its
    /// children's values).
    pub(super) fn same_as(self: &Rc<Self>, other: &Rc<Self>) -> bool {
        let (mut a, mut b) = (self, other);
        loop {
            if Rc::ptr_eq(a, b) {
                return true;
            }
            if a.vars != b.vars {
                return false;
            }
            match (&a.parent, &b.parent) {
                (Some(pa), Some(pb)) => (a, b) = (pa, pb),
                (None, None) => return true,
                _ => return false,
            }
        }
    }

    /// The text `var(--name)` substitutes, or `None` (guaranteed-invalid
    /// or undefined anywhere: the fallback applies, else it fails).
    fn get(&self, name: &str) -> Option<&str> {
        let mut scope = self;
        loop {
            if let Some(value) = scope.vars.get(name) {
                return value.as_deref();
            }
            scope = scope.parent.as_deref()?;
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many custom properties have been substituted.
    pub(crate) static SUBSTITUTED: Cell<usize> = const { Cell::new(0) };
}

/// A node's own custom properties while they are being substituted.
struct OwnProperties<'a> {
    raws: &'a BTreeMap<String, Option<String>>,
    parent: &'a CustomScope,
    resolved: BTreeMap<String, Option<Rc<str>>>,
    /// Those that went past [`MAX_VAR_NESTING`], and the least depth they did
    /// so from: from there or deeper they will again.
    too_deep_from: BTreeMap<String, usize>,
    in_progress: Vec<String>,
    /// The properties of a cycle, each with the first one in progress that it
    /// leads back to.
    cyclic: BTreeMap<String, String>,
}

impl OwnProperties<'_> {
    /// If `name` is in progress, all from it on are in a cycle.
    fn note_cycle(&mut self, name: &str) -> bool {
        let position = |name: &str| self.in_progress.iter().position(|n| n == name);
        let Some(first) = position(name) else {
            return false;
        };
        for member in &self.in_progress[first..] {
            let earlier = self.cyclic.get(member).and_then(|known| position(known));
            if earlier.is_none_or(|known| known > first) {
                self.cyclic.insert(member.clone(), name.to_string());
            }
        }
        true
    }

    /// Substitute the one called `name`, recursing into the node's others it
    /// references. A name met again while in progress is a cycle:
    /// guaranteed-invalid. Each link counts towards [`MAX_VAR_NESTING`]
    /// together with block and fallback nesting; a result that failed only
    /// because of how deep *this* walk started is not cached — the same name
    /// resolved from the top may fit (order-independent).
    ///
    /// Only the property the walk began with falls back for a reference that
    /// was too deep. Were each link to try its fallback, a chain of
    /// `--a: var(--b, var(--b))` would double the walk at every one.
    fn resolve(&mut self, name: &str, depth: usize, too_deep: &Cell<bool>) -> Option<Rc<str>> {
        if let Some(done) = self.resolved.get(name) {
            let done = done.clone();
            // One that leads back to another in progress has us in its cycle.
            if let Some(first) = self.cyclic.get(name).cloned() {
                self.note_cycle(&first);
            }
            return done;
        }
        let fails_from = self.too_deep_from.get(name);
        if depth > MAX_VAR_NESTING || fails_from.is_some_and(|&from| depth >= from) {
            too_deep.set(true);
            return None;
        }
        if self.note_cycle(name) {
            return None;
        }
        let Some(Some(raw)) = self.raws.get(name) else {
            self.resolved.insert(name.to_string(), None);
            return None;
        };
        #[cfg(test)]
        SUBSTITUTED.with(|n| n.set(n.get() + 1));
        let (raws, parent) = (self.raws, self.parent);
        self.in_progress.push(name.to_string());
        let hit_cap = Cell::new(false);
        let text = substitute(raw, depth, &hit_cap, &mut |reference, at| {
            if depth > 0 && hit_cap.get() {
                return None;
            }
            if raws.contains_key(reference) {
                let text = self.resolve(reference, at, &hit_cap);
                text.map(|t| t.to_string())
            } else {
                parent.get(reference).map(str::to_string)
            }
        });
        self.in_progress.pop();
        if hit_cap.get() && depth > 0 {
            too_deep.set(true);
            self.too_deep_from.insert(name.to_string(), depth);
            return None;
        }
        // Every property of a cycle is invalid, whichever of them the walk
        // began with and whatever its fallback (CSS Variables 1 §2.3).
        let text = text.filter(|_| !self.cyclic.contains_key(name));
        let value: Option<Rc<str>> = text.map(Rc::from);
        self.resolved.insert(name.to_string(), value.clone());
        value
    }
}

/// Re-parsed `(property or shorthand, substituted text)` → declarations,
/// for one style pass. Results don't depend on lookup order (determinism).
pub(super) type VarMemo = HashMap<(String, String), Option<Vec<Declaration>>>;

/// Substitute and re-parse every `Value::Unparsed` in `values` (a node's
/// non-custom properties) against `scope`. A failure leaves `unset` for the
/// CSS-wide keyword pass. `report` (the compat probe's pass only) collects
/// the declarations that failed or re-parsed to a keyword the property
/// rejects.
pub(super) fn resolve_var_references(
    values: &mut PropertyMap,
    scope: &CustomScope,
    memo: &RefCell<VarMemo>,
    report: Option<&RefCell<StyleReport>>,
) {
    for (name, value) in values.iter_mut() {
        // The substituted text and the names it missed, for the report only.
        let mut reparsed_text = None;
        let mut missing: BTreeSet<String> = BTreeSet::new();
        let resolved = match &*value {
            Value::Unparsed { shorthand, raw } => {
                let parse_as = shorthand.as_deref().unwrap_or(name);
                substitute(raw, 0, &Cell::new(false), &mut |reference, _| {
                    let found = scope.get(reference).map(str::to_string);
                    if found.is_none() && report.is_some() {
                        missing.insert(reference.to_string());
                    }
                    found
                })
                .and_then(|text| {
                    if report.is_some() {
                        reparsed_text = Some(text.clone());
                    }
                    reparse(memo, parse_as, text, name)
                })
            }
            _ => continue,
        };
        let declared = value.clone();
        // A re-parsed single keyword the property's value kind doesn't
        // take (`color: var(--x)` with `--x: foo`; also an unsupported unit
        // the generic parser keeps as a keyword, `100vw`) would override
        // inheritance with a value nobody reads: treat it as invalid too,
        // counted apart from real failures (`var_keyword_fallback`).
        let rejected_keyword = matches!(
            (&resolved, properties::lookup(name)),
            (Some(Value::Keyword(keyword)), Some(kind)) if kind.is_typed() && !kind.accepts_keyword(keyword)
        );
        match resolved {
            Some(parsed) if !rejected_keyword => *value = parsed,
            _ => {
                if let Some(report) = report {
                    let mut report = report.borrow_mut();
                    let set = if rejected_keyword {
                        &mut report.var_keyword_fallback
                    } else {
                        &mut report.iacvt
                    };
                    let key = declaration_key(name, &declared);
                    set.insert(key.clone());
                    // A substitution that failed: the names it missed (a
                    // missed name with a working fallback never gets here).
                    if reparsed_text.is_none() && !rejected_keyword && !missing.is_empty() {
                        report.missing_vars.entry(key.clone()).or_insert(missing);
                    }
                    if let Some(text) = reparsed_text {
                        report.reparsed_text.entry(key).or_insert(text);
                    }
                }
                // Invalid at computed-value time = `unset`.
                *value = Value::Keyword("unset".into());
            }
        }
    }
}

/// The value `longhand` gets from parsing `text` as `parse_as`.
fn reparse(memo: &RefCell<VarMemo>, parse_as: &str, text: String, longhand: &str) -> Option<Value> {
    let key = (parse_as.to_string(), text);
    let cached = memo.borrow().get(&key).cloned();
    let declarations = match cached {
        Some(declarations) => declarations,
        None => {
            let parsed = crate::css::parse_property_value(parse_as, &key.1);
            memo.borrow_mut().insert(key, parsed.clone());
            parsed
        }
    }?;
    // A shorthand that parsed but doesn't name this longhand resets it to
    // its initial value (`background: var(--x)` with `--x: #fff` leaves the
    // position and size `initial` — compat round 4 step 5b). It used to
    // count as invalid at computed-value time, which also came out
    // `initial` for these non-inherited longhands, but put a valid
    // declaration in the IACVT report.
    Some(
        declarations
            .into_iter()
            .rev()
            .find(|declaration| declaration.name == longhand)
            .map_or(Value::Keyword("initial".into()), |declaration| {
                declaration.value
            }),
    )
}

/// What a substitution walk asks for a `var(--name)`: the name and the
/// nesting depth of that reference.
type LookupFn<'a> = dyn FnMut(&str, usize) -> Option<String> + 'a;

/// `raw` with every `var(--name[, fallback])` replaced: the looked-up
/// text, else the (itself substituted) fallback. `None` when a reference
/// fails with no fallback, `var()` is malformed, the result passes
/// [`MAX_SUBSTITUTED_LEN`], or blocks / fallbacks / references nest past
/// [`MAX_VAR_NESTING`] (counted from `depth`; then `too_deep` is set). The
/// walks recurse per level, so the cap is what keeps the stack bounded.
fn substitute(
    raw: &str,
    depth: usize,
    too_deep: &Cell<bool>,
    lookup: &mut LookupFn<'_>,
) -> Option<String> {
    if depth > MAX_VAR_NESTING {
        too_deep.set(true);
        return None;
    }
    let mut parser = CssParser::new(raw);
    let mut out = String::with_capacity(raw.len());
    let start = parser.position();
    let last = substitute_block(&mut parser, &mut out, start, depth, too_deep, lookup)?;
    out.push_str(parser.slice_from(last));
    (out.len() <= MAX_SUBSTITUTED_LEN).then_some(out)
}

/// Walk one block's tokens, copying source text up to each `var(` into
/// `out` and the substitution in its place. Returns the position the next
/// copy starts from (positions are offsets into the one source string, so
/// nested blocks share them).
fn substitute_block(
    parser: &mut CssParser<'_>,
    out: &mut String,
    mut last: SourcePosition,
    depth: usize,
    too_deep: &Cell<bool>,
    lookup: &mut LookupFn<'_>,
) -> Option<SourcePosition> {
    loop {
        let before = parser.position();
        let token = match parser.next_including_whitespace_and_comments() {
            Ok(token) => token.clone(),
            Err(_) => return Some(last),
        };
        let opens_block = matches!(
            token,
            Token::Function(_)
                | Token::ParenthesisBlock
                | Token::SquareBracketBlock
                | Token::CurlyBracketBlock
        );
        if opens_block && depth + 1 > MAX_VAR_NESTING {
            too_deep.set(true);
            return None;
        }
        match token {
            Token::Function(ref f) if f.eq_ignore_ascii_case("var") => {
                out.push_str(parser.slice(last..before));
                let text = parser
                    .parse_nested_block(|inner| {
                        substitute_var(inner, depth + 1, too_deep, lookup)
                            .ok_or(cssparser::ParseError::<()>::custom(()))
                    })
                    .ok()?;
                out.push_str(&text);
                if out.len() > MAX_SUBSTITUTED_LEN {
                    return None;
                }
                last = parser.position();
            }
            _ if opens_block => {
                last = parser
                    .parse_nested_block(|inner| {
                        substitute_block(inner, out, last, depth + 1, too_deep, lookup)
                            .ok_or(cssparser::ParseError::<()>::custom(()))
                    })
                    .ok()?;
            }
            _ => {}
        }
    }
}

/// Inside `var(`: the name, then an optional fallback.
fn substitute_var(
    inner: &mut CssParser<'_>,
    depth: usize,
    too_deep: &Cell<bool>,
    lookup: &mut LookupFn<'_>,
) -> Option<String> {
    let name = match inner.next() {
        Ok(Token::Ident(name)) if name.starts_with("--") => name.to_string(),
        _ => return None,
    };
    if let Some(text) = lookup(&name, depth) {
        // The fallback isn't needed — but `parse_nested_block` parses
        // entirely, so it must still be consumed (unread tokens = error).
        while inner.next_including_whitespace_and_comments().is_ok() {}
        return Some(text);
    }
    inner.expect_comma().ok()?;
    let fallback_start = inner.position();
    while inner.next_including_whitespace_and_comments().is_ok() {}
    let fallback = inner.slice_from(fallback_start).trim().to_string();
    substitute(&fallback, depth + 1, too_deep, lookup)
}

#[cfg(test)]
mod tests {
    //! `substitute` called directly — past the parse-time check — so the
    //! substitution walk's own depth accounting is what's tested. cssparser
    //! bounds nested blocks *within one parser* (75), but every fallback
    //! starts a new parser, so that limit alone doesn't hold here.
    use std::cell::Cell;

    use super::{MAX_VAR_NESTING, substitute};

    fn run(raw: &str) -> (Option<String>, bool) {
        let too_deep = Cell::new(false);
        let out = substitute(raw, 0, &too_deep, &mut |name, _| {
            (name == "--x").then(|| "1px".to_string())
        });
        (out, too_deep.get())
    }

    #[test]
    fn nested_fallbacks_stop_at_the_cap_not_at_cssparsers_per_parser_limit() {
        let nest = |n: usize| format!("{}2px{}", "var(--none, ".repeat(n), ")".repeat(n));
        assert_eq!(run(&nest(MAX_VAR_NESTING / 2)), (Some("2px".into()), false));
        // Each fallback is a new parser: without our count 1,000 levels
        // would recurse 1,000 deep. With it, it stops at the cap.
        assert_eq!(run(&nest(1000)), (None, true));
    }

    #[test]
    fn nested_blocks_count_with_fallbacks() {
        let blocks = |n: usize| format!("{}var(--x){}", "(".repeat(n), ")".repeat(n));
        assert_eq!(
            run(&blocks(10)).0.as_deref(),
            Some("((((((((((1px))))))))))")
        );
        assert_eq!(run(&blocks(MAX_VAR_NESTING + 5)), (None, true));
        // Blocks and fallbacks add up: 20 + 20 > 32.
        let mixed = format!(
            "{}{}3px{}{}",
            "(".repeat(20),
            "var(--none, ".repeat(20),
            ")".repeat(20),
            ")".repeat(20)
        );
        assert_eq!(run(&mixed), (None, true));
    }
}
