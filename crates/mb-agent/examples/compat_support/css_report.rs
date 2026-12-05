use super::*;

// ---------------------------------------------------------------------------
// CSS drops
// ---------------------------------------------------------------------------

pub(super) struct CssReport {
    pub(super) headline: String,
    pub(super) text: String,
    pub(super) counts: CssCounts,
}

/// The `summary.tsv` CSS columns (classification: docs/compat-round3.md
/// "0b 분류표", reasons and origins from `css::DropReason`).
#[derive(Default)]
pub(super) struct CssCounts {
    pub(super) rule_kept: usize,
    pub(super) decl_kept: usize,
    pub(super) decl_ours: usize,
    pub(super) decl_browser: usize,
    /// Of `decl_browser`: the frozen `spec-invalid` list (round 4 step 5a
    /// — `span 0`), ours under the table before it.
    pub(super) spec_invalid: usize,
    pub(super) rule_ours: usize,
    pub(super) rule_browser: usize,
    pub(super) at_ours: usize,
    pub(super) at_browser: usize,
    pub(super) at_skipped_bytes: usize,
    /// `name:bytes` of skipped at-rule bodies, largest first.
    pub(super) at_skipped_by_name: String,
    /// Kept declarations of a property with a modelled value kind whose
    /// value is a `Keyword` that kind doesn't accept (`width: 100vw`).
    pub(super) keyword_fallback: usize,
    /// Kept declarations nothing downstream reads (`properties::RENDERED`).
    pub(super) parse_only: usize,
    /// Kept declarations invalid at computed-value time on at least one
    /// node (`style::StyleReport::iacvt`) — a `var()` that didn't resolve.
    pub(super) iacvt: usize,
    /// Kept declarations whose `var()` substitution left a keyword the
    /// property rejects (`StyleReport::var_keyword_fallback`).
    pub(super) var_keyword_fallback: usize,
    pub(super) imports: usize,
    /// Round 4 P6: the distinct `@import` targets (URL as written).
    pub(super) import_targets: BTreeSet<String>,
    /// Nested rules inside blocks + top-level selectors with `&`; kept out
    /// of the declaration counts.
    pub(super) nesting: usize,
    /// `@media` blocks (nested ones included).
    pub(super) media: usize,
    /// Rules inside `@media` blocks / of those, the ones the engine applies
    /// at the probe's viewport.
    pub(super) media_rules: usize,
    pub(super) media_applied: usize,
    /// Rules inside a block `media_kind` says must not apply at 1280x800
    /// light (`… (wrong…)`, the block or an enclosing one) / of those, the
    /// ones the engine applies anyway. The goal is `media_wrong_applied` 0.
    pub(super) media_wrong: usize,
    pub(super) media_wrong_applied: usize,
    /// Comma-separated queries the engine couldn't parse (`not all`).
    pub(super) media_invalid: usize,
    /// `<link rel=stylesheet>` / `<style>` with a limiting `media` attribute.
    pub(super) media_attr_sheets: usize,
    /// `@layer` with a block (named or anonymous; nested ones included,
    /// once the engine reads layer bodies) / statements (`@layer a, b;`).
    pub(super) layer_blocks: usize,
    pub(super) layer_statements: usize,
    /// Rules the engine kept from inside `@layer` blocks.
    pub(super) layer_rules: usize,
    /// `@supports` blocks / of those, whose condition the engine holds
    /// true or false (on its own, ignoring enclosing blocks).
    pub(super) supports: usize,
    pub(super) supports_true: usize,
    pub(super) supports_false: usize,
    /// Rules the engine kept from inside `@supports` blocks / of those,
    /// the ones it applies at the probe's viewport (every enclosing
    /// condition included).
    pub(super) supports_rules: usize,
    pub(super) supports_applied: usize,
    /// `code:count` of every declaration drop reason.
    pub(super) decl_reasons: String,
    /// Dropped rules (ours) blamed on a pseudo step 4 makes parse
    /// ([`STEP4_BLOCKERS`]) / on any pseudo-element / on no pseudo at all
    /// (nesting, namespaces, syntax).
    pub(super) rule_step4: usize,
    pub(super) rule_pseudo_element: usize,
    pub(super) rule_no_pseudo: usize,
    /// `label:rules` over dropped rules (ours), most first — a rule counts
    /// once under every pseudo that blocks it (`css::selector_blockers`).
    pub(super) rule_blockers: String,
    /// The browser's style pass at the probe viewport, min of five (ms).
    pub(super) style_ms: f64,
    /// Drops in [`CssCounts::drop_total`] with a step-5 feature
    /// (`css::STEP5_FEATURES`): parser drops (ours) / IACVT / keyword
    /// fallback / var keyword fallback.
    pub(super) step5: [usize; 4],
    /// Of `keyword_fallback` + `var_keyword_fallback` / of `iacvt`: what
    /// step 5r reclassified browser-too (Chrome drops them as well).
    pub(super) keyword_fallback_browser: usize,
    pub(super) iacvt_browser: usize,
    /// `feature:drops` over every drop in the total, most first — a drop
    /// counts once under each feature in its value (non-step-5 `math()` /
    /// `env()` included).
    pub(super) step5_causes: String,
}

/// The pseudos step 4 (docs/compat-round3.md 4단계) makes parse — once it
/// is done, no rule (ours) is blamed on one of these.
const STEP4_BLOCKERS: &[&str] = &[
    ":is()",
    ":where()",
    ":focus-visible",
    ":focus-within",
    ":checked",
    ":disabled",
    ":enabled",
    "::before",
    "::after",
    "::placeholder",
    "::marker",
    "::selection",
    "::first-line",
    "::first-letter",
    "::backdrop",
    "::file-selector-button",
    "::-webkit-*",
];

impl CssCounts {
    /// The step-1 target metric (docs/compat-round3.md "측정 프로토콜"):
    /// parser drops (ours) + invalid at computed-value time + both keyword
    /// fallbacks — so a failure moving from parse time to substitution
    /// time doesn't vanish from the count.
    pub(super) fn drop_total(&self) -> usize {
        // `spec_invalid` keeps the round-3 meaning: it was a parser drop
        // (ours) under the table this total was frozen with.
        self.decl_ours
            + self.spec_invalid
            + self.iacvt
            + self.keyword_fallback
            + self.var_keyword_fallback
    }

    /// The same total without what step 5r reclassified as browser-too
    /// (docs/compat-round3.md "계산값 시점 분류"): other engines' prefixed
    /// keywords and `var()`s naming nothing the page declares — and, since
    /// round 4 step 5a, the `spec-invalid` parser drops.
    pub(super) fn drop_total_ours(&self) -> usize {
        self.drop_total() - self.keyword_fallback_browser - self.iacvt_browser - self.spec_invalid
    }
}

/// The URL an `@import` prelude names: `url(x)`, `url("x")` or `"x"`.
fn import_target(prelude: &str) -> Option<String> {
    let p = prelude.trim();
    let inner = match p.strip_prefix("url(") {
        Some(rest) => rest.split(')').next()?.trim(),
        None => p,
    };
    let quoted = inner
        .strip_prefix(['"', '\''])
        .and_then(|rest| rest.split(['"', '\'']).next());
    let target = quoted.unwrap_or_else(|| inner.split_whitespace().next().unwrap_or(""));
    (!target.is_empty()).then(|| target.to_string())
}

/// How many `targets` the survey cache holds — by URL path suffix, since
/// the sheet a relative `@import` sits in (its base) isn't kept once the
/// sheets are joined. Reads the cache's own `index.tsv` (`status, type,
/// bytes, url`).
pub(super) fn imports_cached(targets: &BTreeSet<String>) -> usize {
    let Some(dir) = std::env::var_os("MB_NET_CACHE") else {
        return 0;
    };
    let index = fs::read_to_string(Path::new(&dir).join("index.tsv")).unwrap_or_default();
    let cached: Vec<&str> = index
        .lines()
        .filter_map(|line| line.rsplit('\t').next())
        .map(without_query)
        .collect();
    targets
        .iter()
        .filter(|t| {
            let path = without_query(t).trim_start_matches("./");
            let path = path.rsplit("../").next().unwrap_or(path);
            !path.is_empty() && cached.iter().any(|url| url.ends_with(path))
        })
        .count()
}

/// Every custom property name the DOM's `style` attributes declare (the
/// sheets' own are collected in [`css_drops`]).
pub(super) fn style_attribute_vars(document: &Document) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut stack: Vec<NodeId> = document.roots().iter().rev().copied().collect();
    while let Some(id) = stack.pop() {
        let Some(node) = document.get(id) else {
            continue;
        };
        if let NodeType::Element(element) = &node.node_type
            && let Some(style) = element.attributes.get("style")
            && style.contains("--")
            && let Ok(sheet) = css::parse(&format!("x{{{style}}}"))
        {
            for rule in &sheet.rules {
                for decl in &rule.declarations {
                    if decl.name.starts_with("--") {
                        names.insert(decl.name.clone());
                    }
                }
            }
        }
        stack.extend(node.children.iter().rev().copied());
    }
    names
}

pub(super) fn css_drops(
    external: &str,
    inline: &str,
    (width, height): (f32, f32),
    computed: &style::StyleReport,
    attribute_vars: &BTreeSet<String>,
) -> CssReport {
    let mut text = String::new();
    let mut c = CssCounts::default();
    // Every `--*` the page declares (step 5r: a `var()` naming none of
    // them is IACVT in Chrome too).
    let mut declared_vars = attribute_vars.clone();
    for source in [external, inline] {
        if let Ok(sheet) = css::parse(source) {
            for rule in &sheet.rules {
                for decl in &rule.declarations {
                    if decl.name.starts_with("--") {
                        declared_vars.insert(decl.name.clone());
                    }
                }
            }
        }
    }
    // property → (count, sample) of what 5r moved to browser-too
    let mut moved: BTreeMap<(&'static str, String), (usize, String)> = BTreeMap::new();
    // property → (count, sample) of the computed-value-time failures
    let mut iacvt_props: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut var_fallback_props: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut ignored: BTreeMap<String, usize> = BTreeMap::new();
    let mut fallbacks: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut dropped_props: BTreeMap<(Origin, DropReason, String), (usize, String)> =
        BTreeMap::new();
    let mut decl_reasons: BTreeMap<DropReason, usize> = BTreeMap::new();
    let mut rule_causes: BTreeMap<(Origin, &'static str), (usize, String)> = BTreeMap::new();
    // (origin, blocking pseudo) → (rules, sample)
    let mut blocker_rules: BTreeMap<(Origin, String), (usize, String)> = BTreeMap::new();
    let mut at_rules: BTreeMap<String, (usize, bool, usize)> = BTreeMap::new();
    // kind → (blocks, rules, rules applied)
    let mut media_kinds: BTreeMap<&'static str, (usize, usize, usize)> = BTreeMap::new();
    // prelude → (blocks, verdict, rules, rules applied)
    let mut supports_conditions: BTreeMap<String, (usize, bool, usize, usize)> = BTreeMap::new();
    // layer name → (blocks, statements, rules)
    let mut layer_names: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    // (feature, kind, property) → (drops, sample), and feature → drops
    let mut features: BTreeMap<(&'static str, &'static str, String), (usize, String)> =
        BTreeMap::new();
    let mut feature_drops: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut record_features =
        |c: &mut CssCounts, kind: usize, property: &str, found: &[&'static str], sample: &str| {
            const KINDS: [&str; 4] = ["ours", "iacvt", "keyword", "var-keyword"];
            if found.iter().any(|f| css::STEP5_FEATURES.contains(f)) {
                c.step5[kind] += 1;
            }
            let labels: &[&'static str] = if found.is_empty() { &["(none)"] } else { found };
            for &label in labels {
                if label != "(none)" {
                    *feature_drops.entry(label).or_default() += 1;
                }
                let entry = features
                    .entry((label, KINDS[kind], property.to_string()))
                    .or_insert((0, sample.to_string()));
                entry.0 += 1;
            }
        };

    for source in [external, inline] {
        let (sheet, report) = css::parse_with_report(source);
        c.rule_kept += sheet.rules.len();
        for rule in &sheet.rules {
            // A key counts once per rule (a shorthand expanded into
            // longhands that share one declared value is one declaration).
            let mut seen_keys: Vec<String> = Vec::new();
            for decl in &rule.declarations {
                let key = style::declaration_key(&decl.name, &decl.value);
                let first_in_rule = !seen_keys.contains(&key);
                if first_in_rule {
                    let failed = if computed.iacvt.contains(&key) {
                        c.iacvt += 1;
                        let missing = computed.missing_vars.get(&key).cloned().unwrap_or_default();
                        if css::iacvt_origin(&missing, &declared_vars) == Origin::BrowserToo {
                            c.iacvt_browser += 1;
                            let names = missing.iter().cloned().collect::<Vec<_>>().join(" ");
                            let entry = moved
                                .entry(("iacvt (undeclared var)", decl.name.clone()))
                                .or_insert((0, format!("{key}  missing: {names}")));
                            entry.0 += 1;
                        }
                        Some((1, &mut iacvt_props))
                    } else if computed.var_keyword_fallback.contains(&key) {
                        c.var_keyword_fallback += 1;
                        let keyword = computed.reparsed_text.get(&key).map_or("", String::as_str);
                        if css::keyword_fallback_origin(keyword.trim()) == Origin::BrowserToo {
                            c.keyword_fallback_browser += 1;
                            let entry = moved
                                .entry(("var keyword (prefixed)", decl.name.clone()))
                                .or_insert((0, format!("{key} → {keyword}")));
                            entry.0 += 1;
                        }
                        Some((3, &mut var_fallback_props))
                    } else {
                        None
                    };
                    let failed = failed.map(|(kind, props)| {
                        // What the re-parse saw; none = `var()` itself failed.
                        let text = computed.reparsed_text.get(&key);
                        let found = text
                            .map_or_else(Vec::new, |text| css::value_features(&decl.name, text));
                        let sample = text.map_or_else(|| key.clone(), |t| format!("{key} → {t}"));
                        record_features(&mut c, kind, &decl.name, &found, &sample);
                        props
                    });
                    if let Some(props) = failed {
                        let entry = props.entry(decl.name.clone()).or_insert((0, key.clone()));
                        entry.0 += 1;
                    }
                    seen_keys.push(key);
                }
                c.decl_kept += 1;
                if !decl.name.starts_with("--") && !properties::is_rendered(&decl.name) {
                    c.parse_only += 1;
                    *ignored.entry(decl.name.clone()).or_default() += 1;
                }
                if let (Some(kind), Value::Keyword(keyword)) =
                    (properties::lookup(&decl.name), &decl.value)
                    && kind.is_typed()
                    && !kind.accepts_keyword(keyword)
                {
                    c.keyword_fallback += 1;
                    if css::keyword_fallback_origin(keyword) == Origin::BrowserToo {
                        c.keyword_fallback_browser += 1;
                        let entry = moved
                            .entry(("keyword (prefixed)", decl.name.clone()))
                            .or_insert((0, format!("{}: {keyword}", decl.name)));
                        entry.0 += 1;
                    }
                    let found = css::value_features(&decl.name, keyword);
                    record_features(
                        &mut c,
                        2,
                        &decl.name,
                        &found,
                        &format!("{}: {keyword}", decl.name),
                    );
                    let entry = fallbacks
                        .entry(decl.name.clone())
                        .or_insert((0, keyword.clone()));
                    entry.0 += 1;
                }
            }
        }
        for decl in &report.dropped_declarations {
            *decl_reasons.entry(decl.reason).or_default() += 1;
            if decl.reason == DropReason::NestedRule {
                c.nesting += 1;
            } else if decl.reason.origin() == Origin::Ours {
                c.decl_ours += 1;
                record_features(&mut c, 0, &decl.property, &decl.features, &decl.text);
            } else {
                c.decl_browser += 1;
                if decl.reason == DropReason::SpecInvalid {
                    c.spec_invalid += 1;
                }
            }
            let entry = dropped_props
                .entry((decl.reason.origin(), decl.reason, decl.property.clone()))
                .or_insert((0, decl.text.clone()));
            entry.0 += 1;
        }
        for rule in &report.dropped_rules {
            if rule.selector.contains('&') {
                c.nesting += 1;
            }
            match rule.reason.origin() {
                Origin::Ours => c.rule_ours += 1,
                Origin::BrowserToo => c.rule_browser += 1,
            }
            let entry = rule_causes
                .entry((rule.reason.origin(), selector_cause(&rule.selector)))
                .or_insert((0, rule.selector.clone()));
            entry.0 += 1;
            let ours = rule.reason.origin() == Origin::Ours;
            let fallback = [if rule.over_nesting_cap {
                "(combinator nesting cap)".to_string()
            } else if rule.selector.contains('&') {
                "(nesting &)".to_string()
            } else {
                "(no pseudo)".to_string()
            }];
            let labels = if rule.blockers.is_empty() {
                &fallback[..]
            } else {
                &rule.blockers[..]
            };
            for label in labels {
                let entry = blocker_rules
                    .entry((rule.reason.origin(), label.clone()))
                    .or_insert((0, rule.selector.clone()));
                entry.0 += 1;
            }
            if ours {
                c.rule_step4 += usize::from(
                    rule.blockers
                        .iter()
                        .any(|b| STEP4_BLOCKERS.contains(&b.as_str())),
                );
                c.rule_pseudo_element +=
                    usize::from(rule.blockers.iter().any(|b| b.starts_with("::")));
                c.rule_no_pseudo += usize::from(rule.blockers.is_empty());
            }
        }
        count_blocks(
            &report.at_rules,
            (width, height),
            &mut c,
            BlockTables {
                media_kinds: &mut media_kinds,
                supports_conditions: &mut supports_conditions,
                layer_names: &mut layer_names,
            },
        );
        for at_rule in &report.at_rules {
            if at_rule.name == "import" {
                c.imports += 1;
                if let Some(target) = import_target(&at_rule.prelude) {
                    c.import_targets.insert(target);
                }
            }
            match at_rule.drop_reason().map(DropReason::origin) {
                Some(Origin::Ours) => c.at_ours += 1,
                Some(Origin::BrowserToo) => c.at_browser += 1,
                None => {}
            }
            c.at_skipped_bytes += at_rule.skipped_bytes;
            let entry = at_rules
                .entry(at_rule.name.clone())
                .or_insert((0, at_rule.kept, 0));
            entry.0 += 1;
            entry.2 += at_rule.skipped_bytes;
        }
    }
    let mut by_drops: Vec<_> = feature_drops.into_iter().collect();
    by_drops.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    c.step5_causes = by_drops
        .iter()
        .map(|(label, n)| format!("{label}:{n}"))
        .collect::<Vec<_>>()
        .join(",");
    c.decl_reasons = decl_reasons
        .iter()
        .map(|(reason, count)| format!("{}:{count}", reason.code()))
        .collect::<Vec<_>>()
        .join(",");
    let mut skipped_by_name: Vec<_> = at_rules
        .iter()
        .filter(|(_, (_, _, bytes))| *bytes > 0)
        .map(|(name, (_, _, bytes))| (*bytes, name.as_str()))
        .collect();
    skipped_by_name.sort_by(|a, b| b.cmp(a));
    c.at_skipped_by_name = skipped_by_name
        .iter()
        .map(|(bytes, name)| format!("{name}:{bytes}"))
        .collect::<Vec<_>>()
        .join(",");

    let headline = format!(
        "css: {} rules kept, rules dropped {} ours / {} browser-too, declarations dropped {} ours / {} browser-too ({}), {} declarations kept ({} keyword fallbacks, {} parse-only; computed time: {} invalid (IACVT), {} var keyword fallbacks; drop total {}), {} nested rules, {} @import, {} @media ({} rules, {} applied; {} should not apply, {} of them applied; {} invalid queries), {} @layer blocks + {} statements ({} rules), {} @supports ({} true / {} false; {} rules, {} applied), at-rules skipped {} ours / {} browser-too ({} bytes)",
        c.rule_kept,
        c.rule_ours,
        c.rule_browser,
        c.decl_ours,
        c.decl_browser,
        c.decl_reasons,
        c.decl_kept,
        c.keyword_fallback,
        c.parse_only,
        c.iacvt,
        c.var_keyword_fallback,
        c.drop_total(),
        c.nesting,
        c.imports,
        c.media,
        c.media_rules,
        c.media_applied,
        c.media_wrong,
        c.media_wrong_applied,
        c.media_invalid,
        c.layer_blocks,
        c.layer_statements,
        c.layer_rules,
        c.supports,
        c.supports_true,
        c.supports_false,
        c.supports_rules,
        c.supports_applied,
        c.at_ours,
        c.at_browser,
        c.at_skipped_bytes
    );
    let _ = writeln!(text, "{headline}\n");

    let _ = writeln!(
        text,
        "## dropped declarations by origin / reason / property (count, sample)"
    );
    let mut props: Vec<_> = dropped_props.into_iter().collect();
    props.sort_by(|a, b| a.0.0.cmp(&b.0.0).then(b.1.0.cmp(&a.1.0)));
    for ((origin, reason, name), (count, sample)) in props.iter().take(80) {
        let _ = writeln!(
            text,
            "{count:6}  {:11} {:16} {name:28} {}",
            origin_code(*origin),
            reason.code(),
            clip(sample, 80)
        );
    }

    let _ = writeln!(
        text,
        "\n## dropped rules by origin / selector cause (count, sample)"
    );
    let mut causes: Vec<_> = rule_causes.into_iter().collect();
    causes.sort_by(|a, b| a.0.0.cmp(&b.0.0).then(b.1.0.cmp(&a.1.0)));
    for ((origin, cause), (count, sample)) in causes {
        let _ = writeln!(
            text,
            "{count:6}  {:11} {cause:28} {}",
            origin_code(origin),
            clip(&sample, 80)
        );
    }

    let _ = writeln!(
        text,
        "\n## dropped rules by blocking pseudo (rules, sample; a rule counts under each pseudo that blocks it)"
    );
    let mut blockers: Vec<_> = blocker_rules.into_iter().collect();
    blockers.sort_by(|a, b| {
        a.0.0
            .cmp(&b.0.0)
            .then(b.1.0.cmp(&a.1.0))
            .then(a.0.1.cmp(&b.0.1))
    });
    let mut ours_blockers = Vec::new();
    for ((origin, label), (count, sample)) in &blockers {
        if *origin == Origin::Ours {
            ours_blockers.push(format!("{label}:{count}"));
        }
        let step4 = if STEP4_BLOCKERS.contains(&label.as_str()) {
            "step4"
        } else {
            "-"
        };
        let _ = writeln!(
            text,
            "{count:6}  {:11} {step4:5} {label:28} {}",
            origin_code(*origin),
            clip(sample, 80)
        );
    }
    c.rule_blockers = ours_blockers.join(",");

    let _ = writeln!(
        text,
        "\n## step 5: dropped declarations (the drop total) by value feature / kind / property (drops, sample; a drop counts under each feature; (none) = no feature — for iacvt, var() itself failed)"
    );
    let mut rows: Vec<_> = features.into_iter().collect();
    rows.sort_by(|a, b| {
        let step5 = |f: &str| !css::STEP5_FEATURES.contains(&f);
        step5(a.0.0)
            .cmp(&step5(b.0.0))
            .then(b.1.0.cmp(&a.1.0))
            .then(a.0.cmp(&b.0))
    });
    for ((label, kind, property), (count, sample)) in rows.iter().take(120) {
        let _ = writeln!(
            text,
            "{count:6}  {label:14} {kind:11} {property:28} {}",
            clip(sample, 100)
        );
    }

    let _ = writeln!(
        text,
        "\n## step 5r: computed-time drops reclassified browser-too (count, sample)"
    );
    let mut moved: Vec<_> = moved.into_iter().collect();
    moved.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(&b.0)));
    for ((kind, property), (count, sample)) in moved.iter().take(60) {
        let _ = writeln!(
            text,
            "{count:6}  {kind:24} {property:24} {}",
            clip(sample, 90)
        );
    }

    let _ = writeln!(text, "\n## at-rules (count, body kept?, skipped bytes)");
    for (name, (count, kept, bytes)) in &at_rules {
        let _ = writeln!(
            text,
            "{count:6}  @{name} {} {bytes}",
            if *kept { "kept" } else { "SKIPPED" }
        );
    }

    let _ = writeln!(
        text,
        "\n## @media conditions (blocks, rules, rules applied by the engine at {width}x{height}; 'wrong at 1280x800 light' = should NOT apply)"
    );
    for (kind, (blocks, rules, applied)) in &media_kinds {
        let _ = writeln!(text, "{blocks:6} {rules:6} {applied:6}  {kind}");
    }

    let _ = writeln!(
        text,
        "\n## @supports conditions (blocks, engine verdict, rules, rules applied at {width}x{height}; most blocks first)"
    );
    let mut conditions: Vec<_> = supports_conditions.into_iter().collect();
    conditions.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(&b.0)));
    for (prelude, (blocks, verdict, rules, applied)) in conditions.iter().take(60) {
        let _ = writeln!(
            text,
            "{blocks:6} {:5} {rules:6} {applied:6}  {}",
            if *verdict { "true" } else { "false" },
            clip(prelude, 100)
        );
    }

    let _ = writeln!(
        text,
        "\n## @layer names (blocks, statements naming it, rules; '' = anonymous)"
    );
    for (name, (blocks, statements, rules)) in &layer_names {
        let _ = writeln!(text, "{blocks:6} {statements:6} {rules:6}  {name}");
    }

    let _ = writeln!(
        text,
        "\n## keyword fallbacks: typed property kept a Keyword it doesn't accept (count, sample)"
    );
    let mut fallbacks: Vec<_> = fallbacks.into_iter().collect();
    fallbacks.sort_by_key(|a| std::cmp::Reverse(a.1.0));
    for (name, (count, sample)) in fallbacks.iter().take(40) {
        let _ = writeln!(text, "{count:6}  {name:28} {}", clip(sample, 60));
    }

    for (title, props) in [
        (
            "invalid at computed-value time (IACVT): declarations whose var() didn't resolve on some node (count, sample)",
            iacvt_props,
        ),
        (
            "var keyword fallbacks: substitution left a keyword the property rejects (count, sample)",
            var_fallback_props,
        ),
    ] {
        let _ = writeln!(text, "\n## {title}");
        let mut props: Vec<_> = props.into_iter().collect();
        props.sort_by_key(|a| std::cmp::Reverse(a.1.0));
        for (name, (count, sample)) in props.iter().take(40) {
            let _ = writeln!(text, "{count:6}  {name:28} {}", clip(sample, 80));
        }
    }

    let _ = writeln!(text, "\n## parsed but never read downstream (count)");
    let mut ignored: Vec<_> = ignored.into_iter().collect();
    ignored.sort_by_key(|a| std::cmp::Reverse(a.1));
    for (name, count) in ignored.iter().take(50) {
        let _ = writeln!(text, "{count:6}  {name}");
    }
    CssReport {
        headline,
        text,
        counts: c,
    }
}

/// The per-condition / per-name tables [`count_blocks`] fills.
struct BlockTables<'a> {
    media_kinds: &'a mut BTreeMap<&'static str, (usize, usize, usize)>,
    supports_conditions: &'a mut BTreeMap<String, (usize, bool, usize, usize)>,
    layer_names: &'a mut BTreeMap<String, (usize, usize, usize)>,
}

/// What an at-rule's enclosing chain says about the rules directly in it.
#[derive(Clone, Copy)]
struct Chain {
    /// The engine applies them (every enclosing condition holds).
    applies: bool,
    /// Some enclosing `@media` should not match at 1280x800 light.
    wrong: bool,
    /// The innermost enclosing `@media` (self included): its kind.
    media_kind: Option<&'static str>,
    /// The innermost enclosing `@layer` / `@supports` (self included):
    /// its index in the sheet's at-rules.
    layer: Option<usize>,
    supports: Option<usize>,
}

/// Fold one sheet's at-rules into the counts. A nested block applies when
/// it and every enclosing block do; a rule is counted once, in the
/// innermost block, and attributed to every kind of block around it (a
/// rule in `@layer x { @media … { } }` is both a layer rule and a media
/// rule).
fn count_blocks(
    at_rules: &[css::AtRuleSeen],
    (width, height): (f32, f32),
    c: &mut CssCounts,
    tables: BlockTables<'_>,
) {
    let mut chain: Vec<Chain> = Vec::with_capacity(at_rules.len());
    // Rules of the kept blocks directly inside each at-rule.
    let mut nested_rules = vec![0usize; at_rules.len()];
    for at_rule in at_rules {
        // A false `@supports` body is parsed (its rules counted in it) but
        // hands none to the enclosing block.
        let handed_up = if at_rule.name == "supports" && !css::supports_verdict(&at_rule.prelude) {
            0
        } else {
            at_rule.rules
        };
        if let Some(parent) = at_rule.parent
            && let Some(slot) = nested_rules.get_mut(parent)
        {
            *slot += handed_up;
        }
    }
    let top = Chain {
        applies: true,
        wrong: false,
        media_kind: None,
        layer: None,
        supports: None,
    };
    for (index, at_rule) in at_rules.iter().enumerate() {
        let outer = at_rule
            .parent
            .and_then(|p| chain.get(p).copied())
            .unwrap_or(top);
        let mut here = outer;
        match at_rule.name.as_str() {
            "media" => {
                let verdict = css::media_verdict(&at_rule.prelude, width, height);
                let kind = media_kind(&at_rule.prelude);
                here.applies &= verdict.applies;
                here.wrong |= kind.contains("(wrong");
                here.media_kind = Some(kind);
                c.media += 1;
                c.media_invalid += verdict.invalid_queries;
                tables.media_kinds.entry(kind).or_default().0 += 1;
            }
            "supports" if at_rule.has_block => {
                let verdict = css::supports_verdict(&at_rule.prelude);
                here.applies &= verdict;
                here.supports = Some(index);
                c.supports += 1;
                if verdict {
                    c.supports_true += 1;
                } else {
                    c.supports_false += 1;
                }
                let entry = tables
                    .supports_conditions
                    .entry(at_rule.prelude.clone())
                    .or_insert((0, verdict, 0, 0));
                entry.0 += 1;
            }
            "layer" => {
                if at_rule.has_block {
                    here.layer = Some(index);
                    c.layer_blocks += 1;
                    tables
                        .layer_names
                        .entry(at_rule.prelude.trim().to_string())
                        .or_default()
                        .0 += 1;
                } else {
                    c.layer_statements += 1;
                    for name in at_rule.prelude.split(',') {
                        tables
                            .layer_names
                            .entry(name.trim().to_string())
                            .or_default()
                            .1 += 1;
                    }
                }
            }
            _ => {}
        }
        chain.push(here);
        // Rules directly in this block (0 for a skipped one).
        let rules = at_rule.rules.saturating_sub(nested_rules[index]);
        let applied = if here.applies { rules } else { 0 };
        if let Some(kind) = here.media_kind {
            c.media_rules += rules;
            c.media_applied += applied;
            if here.wrong {
                c.media_wrong += rules;
                c.media_wrong_applied += applied;
            }
            let entry = tables.media_kinds.entry(kind).or_default();
            entry.1 += rules;
            entry.2 += applied;
        }
        if let Some(supports) = here.supports {
            c.supports_rules += rules;
            c.supports_applied += applied;
            if let Some(entry) = at_rules
                .get(supports)
                .and_then(|s| tables.supports_conditions.get_mut(&s.prelude))
            {
                entry.2 += rules;
                entry.3 += applied;
            }
        }
        if let Some(layer) = here.layer {
            c.layer_rules += rules;
            if let Some(entry) = at_rules
                .get(layer)
                .and_then(|l| tables.layer_names.get_mut(l.prelude.trim()))
            {
                entry.2 += rules;
            }
        }
    }
}

fn origin_code(origin: Origin) -> &'static str {
    match origin {
        Origin::Ours => "ours",
        Origin::BrowserToo => "browser-too",
    }
}

/// What a `@media` condition is about, and whether it should match on a
/// 1280x800 light-mode screen (the probe's viewport). Crude, first match
/// wins; good enough to size the "every @media matches" gap.
fn media_kind(prelude: &str) -> &'static str {
    let p = prelude.to_ascii_lowercase().replace(' ', "");
    let max_width = p
        .split("max-width:")
        .nth(1)
        .and_then(|rest| rest.split("px").next())
        .and_then(|n| n.parse::<f32>().ok());
    let min_width = p
        .split("min-width:")
        .nth(1)
        .and_then(|rest| rest.split("px").next())
        .and_then(|n| n.parse::<f32>().ok());
    if p.contains("prefers-color-scheme:dark") {
        "prefers-color-scheme: dark (wrong at 1280x800 light)"
    } else if p.starts_with("print") || p.contains("onlyprint") {
        "print (wrong at 1280x800 light)"
    } else if p.contains("prefers-reduced-motion:reduce") {
        "prefers-reduced-motion: reduce (wrong)"
    } else if p.contains("forced-colors:active") || p.contains("-ms-high-contrast") {
        "forced-colors / high-contrast (wrong)"
    } else if max_width.is_some_and(|w| w < 1280.0) {
        "max-width < 1280 (wrong at 1280x800 light)"
    } else if min_width.is_some_and(|w| w > 1280.0) {
        "min-width > 1280 (wrong at 1280x800 light)"
    } else if min_width.is_some() || max_width.is_some() {
        "width query that does match 1280"
    } else if p.contains("hover") || p.contains("pointer") {
        "hover/pointer"
    } else if p.is_empty() || p == "screen" || p == "all" || p.starts_with("screen") {
        "screen / all"
    } else {
        "other"
    }
}

fn selector_cause(selector: &str) -> &'static str {
    let s = selector.to_ascii_lowercase();
    const CAUSES: &[(&str, &str)] = &[
        ("::-webkit-", "::-webkit-* pseudo-element"),
        ("::-moz-", "::-moz-* pseudo-element"),
        (":-webkit-", ":-webkit-* pseudo-class"),
        (":-moz-", ":-moz-* pseudo-class"),
        (":-ms-", ":-ms-* pseudo-class"),
        ("::placeholder", "::placeholder"),
        ("::selection", "::selection"),
        ("::before", "::before/::after"),
        ("::after", "::before/::after"),
        (":before", ":before/:after (legacy)"),
        (":after", ":before/:after (legacy)"),
        (":is(", ":is()"),
        (":where(", ":where()"),
        (":has(", ":has()"),
        (":focus-visible", ":focus-visible"),
        (":focus-within", ":focus-within"),
        (":not(", ":not()"),
        (":nth-", ":nth-*()"),
        (":first-child", ":first/last/only-child"),
        (":last-child", ":first/last/only-child"),
        (":only-child", ":first/last/only-child"),
        (":first-of-type", ":*-of-type"),
        (":last-of-type", ":*-of-type"),
        (":disabled", ":disabled/:enabled/:checked"),
        (":checked", ":disabled/:enabled/:checked"),
        (":empty", ":empty"),
        (":root", ":root"),
        ("::", "other ::pseudo-element"),
        ("&", "nesting (&)"),
    ];
    for (needle, cause) in CAUSES {
        if s.contains(needle) {
            return cause;
        }
    }
    if s.contains(':') {
        "other pseudo-class"
    } else {
        "other"
    }
}
