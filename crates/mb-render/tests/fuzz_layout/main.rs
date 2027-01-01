//! Structured layout fuzzer + CSS parser token fuzzer — compat round 3 step
//! 0c (docs/compat-round3.md "0.3 퍼징").
//!
//! No new dependencies and no cargo-fuzz (the toolchain is pinned to stable):
//! a seeded xorshift builds HTML + CSS *structurally* (a tree of elements and
//! a list of rules), runs the whole engine pipeline
//! `html::parse → css::parse → style_tree → layout_tree(800) → build_document_view`
//! and judges the result. Everything is deterministic for a given seed.
//!
//! Verdicts (both modes): a panic, a NaN/infinite layout coordinate, a box
//! wider than 1e7 px (an *amplification* — the 2nd-round GitHub 187M px box;
//! only judged on cases whose own values are bounded, see [`Values`]), and
//! a per-case cap. The default `cargo test` run (200 seeds) caps a case at 5 s
//! (debug build, parallel tests — only catches runaway loops); the `#[ignore]`d
//! long run also fails any case over 1 s:
//!
//! ```sh
//! MB_FUZZ_CASES=100000 cargo test --release -p mb-render --test fuzz_layout -- --ignored --nocapture
//! ```
//!
//! `MB_FUZZ_SEED` moves the first seed (default 1), `MB_FUZZ_FONTS=1` installs
//! the macOS system fonts so text goes through cosmic-text shaping instead of
//! the toy width estimate (slower; skipped silently if the files are missing).
//!
//! On a failure the case is **shrunk** — remove one child / one declaration /
//! one rule at a time while the same kind of failure still reproduces — and
//! the seed plus the shrunk HTML/CSS is printed. Turn that into a hand-cleaned
//! unit test in the owning module, named after the symptom; never paste
//! fuzzer seeds into tests (they lose their meaning when the generator
//! changes).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Once, mpsc};
use std::time::{Duration, Instant};

use mb_dom::html;
use mb_render::layout::{self, LayoutBox};
use mb_render::render::{self, DisplayCommand};
use mb_render::view;
use mb_style::{css, style};

mod css_soup;
mod generator;
mod images;
mod judge;
mod shrink;
mod steps;
use css_soup::*;
use generator::*;
use judge::*;
use shrink::*;

// ---------------------------------------------------------------- rng ----

/// xorshift64 seeded through splitmix64 (so seeds 1, 2, 3… don't start in
/// correlated states and seed 0 is not the stuck all-zero state).
#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        Rng(z | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// Uniform-ish in `0..n` (`n > 0`).
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// Inclusive range.
    fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + self.below(hi - lo + 1)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    fn pick_str(&mut self, items: &[&'static str]) -> &'static str {
        items[self.below(items.len())]
    }
}

// ---------------------------------------------------------- the model ----

#[derive(Clone, Debug)]
enum Node {
    Element(Element),
    Text(String),
}

#[derive(Clone, Debug)]
struct Element {
    tag: &'static str,
    /// Plain attributes (`class`, `hidden`, `colspan`, …) — fixed once made.
    attrs: Vec<(&'static str, String)>,
    /// `style=""` declarations, shrinkable one by one.
    style: Vec<String>,
    children: Vec<Node>,
}

#[derive(Clone, Debug)]
struct Rule {
    selector: String,
    decls: Vec<String>,
}

#[derive(Clone, Debug)]
struct Case {
    body: Vec<Node>,
    rules: Vec<Rule>,
}

const VOID_TAGS: &[&str] = &["input", "img", "br"];

impl Case {
    fn html(&self) -> String {
        let mut out = String::from("<!DOCTYPE html><html><head></head><body>");
        for node in &self.body {
            write_node(&mut out, node, 0);
        }
        out.push_str("</body></html>");
        out
    }

    fn css(&self) -> String {
        let mut out = String::new();
        for rule in &self.rules {
            let _ = writeln!(out, "{} {{ {} }}", rule.selector, rule.decls.join("; "));
        }
        out
    }

    /// Whether any value in the case is from the unbounded pool — those
    /// legitimately make enormous boxes, so the 1e7 px amplification verdict
    /// is not judged on them (NaN/inf, panics and time still are).
    fn has_unbounded_values(&self) -> bool {
        let unbounded = |decl: &String| UNBOUNDED_MARKERS.iter().any(|m| decl.contains(m));
        self.rules.iter().any(|r| r.decls.iter().any(unbounded))
            || self.body.iter().any(|n| node_any_style(n, &unbounded))
    }
}

fn node_any_style(node: &Node, pred: &dyn Fn(&String) -> bool) -> bool {
    match node {
        Node::Text(_) => false,
        Node::Element(el) => {
            el.style.iter().any(pred) || el.children.iter().any(|c| node_any_style(c, pred))
        }
    }
}

fn write_node(out: &mut String, node: &Node, depth: usize) {
    match node {
        Node::Text(text) => escape_into(out, text, false),
        Node::Element(el) => {
            // Pretty enough to read a shrunk case: one element per line.
            if depth > 0 {
                out.push('\n');
                out.extend(std::iter::repeat_n(' ', depth.min(40)));
            }
            out.push('<');
            out.push_str(el.tag);
            for (name, value) in &el.attrs {
                out.push(' ');
                out.push_str(name);
                if !value.is_empty() {
                    out.push_str("=\"");
                    escape_into(out, value, true);
                    out.push('"');
                }
            }
            if !el.style.is_empty() {
                out.push_str(" style=\"");
                escape_into(out, &el.style.join("; "), true);
                out.push('"');
            }
            out.push('>');
            if VOID_TAGS.contains(&el.tag) {
                return;
            }
            for child in &el.children {
                write_node(out, child, depth + 1);
            }
            let _ = write!(out, "</{}>", el.tag);
        }
    }
}

fn escape_into(out: &mut String, text: &str, attr: bool) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' if attr => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}

// ------------------------------------------------------------- drivers ----

struct Report {
    cases: u64,
    elapsed: Duration,
    slowest: (Duration, u64),
    unbounded_cases: u64,
    max_nodes: usize,
    /// First failure per (kind, detail prefix) signature.
    failures: BTreeMap<(Kind, String), (u64, Case, Failure)>,
}

fn count_nodes(nodes: &[Node]) -> usize {
    nodes
        .iter()
        .map(|n| match n {
            Node::Text(_) => 1,
            Node::Element(el) => 1 + count_nodes(&el.children),
        })
        .sum()
}

fn signature(failure: &Failure) -> String {
    // Group panics by location, the rest by what failed (not by values).
    match failure.kind {
        Kind::Panic => failure
            .detail
            .rsplit(" at ")
            .next()
            .unwrap_or("")
            .to_string(),
        _ => failure
            .detail
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_string(),
    }
}

fn run_seeds(
    first: u64,
    count: u64,
    hard: Duration,
    slow: Option<Duration>,
    keep_going: bool,
) -> Report {
    install_quiet_panic_hook();
    let started = Instant::now();
    let mut report = Report {
        cases: 0,
        elapsed: Duration::ZERO,
        slowest: (Duration::ZERO, first),
        unbounded_cases: 0,
        max_nodes: 0,
        failures: BTreeMap::new(),
    };
    for seed in first..first + count {
        let case = Gen::case(seed);
        report.cases += 1;
        report.max_nodes = report.max_nodes.max(count_nodes(&case.body));
        if case.has_unbounded_values() {
            report.unbounded_cases += 1;
        }
        let (result, took) = judge_timed(&case, hard, slow);
        if took > report.slowest.0 {
            report.slowest = (took, seed);
        }
        if let Err(failure) = result {
            let key = (failure.kind.clone(), signature(&failure));
            report.failures.entry(key).or_insert((seed, case, failure));
            if !keep_going || report.failures.len() >= 10 {
                break;
            }
        }
        if count >= 10_000 && report.cases.is_multiple_of(10_000) {
            eprintln!(
                "[fuzz] {} cases, {:.1}s, {} failure signature(s)",
                report.cases,
                started.elapsed().as_secs_f64(),
                report.failures.len()
            );
        }
    }
    report.elapsed = started.elapsed();
    report
}

/// Shrink and print every failure, then panic with a summary.
fn fail_with(report: &Report, hard: Duration, slow: Option<Duration>) {
    if report.failures.is_empty() {
        return;
    }
    let mut message = String::new();
    for ((kind, _), (seed, case, failure)) in &report.failures {
        let (small, small_failure) = shrink(case, kind, hard, slow);
        let _ = writeln!(
            message,
            "\n=== seed {seed}: {kind:?} — {}\n--- shrunk: {}\n--- shrunk html:\n{}\n--- shrunk css:\n{}",
            failure.detail,
            small_failure.detail,
            small.html(),
            small.css()
        );
    }
    eprintln!("{message}");
    panic!(
        "layout fuzzer found {} failure signature(s) in {} cases (details above)",
        report.failures.len(),
        report.cases
    );
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

fn maybe_install_fonts() {
    if std::env::var("MB_FUZZ_FONTS").is_ok_and(|v| v == "1") {
        mb_render::font_system::install_fonts(&[]);
    }
}

#[test]
fn layout_fuzz_default_seeds_hold_the_invariants() {
    let hard = Duration::from_secs(5);
    let report = run_seeds(1, 200, hard, None, false);
    fail_with(&report, hard, None);
}

#[test]
#[ignore = "long run: MB_FUZZ_CASES=100000 cargo test --release -p mb-render --test fuzz_layout -- --ignored --nocapture"]
fn layout_fuzz_long_run() {
    maybe_install_fonts();
    let first = env_u64("MB_FUZZ_SEED", 1);
    let count = env_u64("MB_FUZZ_CASES", 10_000);
    let hard = Duration::from_secs(5);
    let slow = Some(Duration::from_secs(1));
    let report = run_seeds(first, count, hard, slow, true);
    eprintln!(
        "[fuzz] layout: {} cases (seeds {first}..{}), {:.1}s total, {:.2} ms/case, slowest {:?} (seed {}), \
         unbounded-value cases {}, largest tree {} nodes, {} failure signature(s)",
        report.cases,
        first + report.cases,
        report.elapsed.as_secs_f64(),
        report.elapsed.as_secs_f64() * 1000.0 / report.cases.max(1) as f64,
        report.slowest.0,
        report.slowest.1,
        report.unbounded_cases,
        report.max_nodes,
        report.failures.len()
    );
    fail_with(&report, hard, slow);
}

/// A view made from the last frame's is the one a whole build makes
/// (`steps.rs`).
#[test]
fn a_page_changed_step_by_step_stays_what_a_whole_build_makes() {
    let (paths, failures) = steps::run_steps(1, 300, 1);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Each fast path ran, or this says nothing about it.
    let least = paths.steps / 5;
    assert!(
        paths.partial_layouts > least
            && paths.layouts_with_boxes_taken > least
            && paths.partial_styles > least,
        "{paths:?}"
    );
}

#[test]
#[ignore = "long run: MB_FUZZ_CASES=100000 cargo test --release -p mb-render --test fuzz_layout steps_long -- --ignored --nocapture"]
fn steps_long_run() {
    maybe_install_fonts();
    let first = env_u64("MB_FUZZ_SEED", 1);
    let count = env_u64("MB_FUZZ_CASES", 10_000);
    let started = Instant::now();
    let (paths, failures) = steps::run_steps(first, count, 20);
    eprintln!(
        "[fuzz] steps: seeds {first}..{}, {:.1}s, {paths:?}, {} failure(s)",
        first + count,
        started.elapsed().as_secs_f64(),
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// ------------------------------------------------ D1: deep nesting ----

const DEEP_CHILD_ENV: &str = "MB_FUZZ_DEEP_CHILD";

/// docs/compat-round3.md D1: the structured generator stops at depth 40, so
/// one fixed case nests 10 000 levels (mixed block / inline / flex / grid
/// wrappers). Recursion that deep is a stack overflow — an **abort**, which
/// `catch_unwind` can't turn into a test failure — so the case runs in a
/// child process (this same test binary, filtered to this test) and the
/// parent checks its exit status. The child uses a 6 MB thread: the browser
/// runs on 8 MB (the main thread of mb-mcp / mb-shell), and the rest is for
/// what calls the layout.
#[test]
fn ten_thousand_levels_of_nesting_do_not_overflow_the_stack() {
    if std::env::var_os(DEEP_CHILD_ENV).is_some() {
        run_deep_case();
        return;
    }
    let exe = std::env::current_exe().expect("test binary path");
    let output = std::process::Command::new(exe)
        .args([
            "ten_thousand_levels_of_nesting_do_not_overflow_the_stack",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(DEEP_CHILD_ENV, "1")
        .output()
        .expect("run the child test process");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("[deep] ok"),
        "deep nesting child failed ({:?}):\n{stderr}\n{stdout}",
        output.status
    );
}

fn run_deep_case() {
    const DEPTH: usize = 10_000;
    // Block-level only: an inline wrapper re-sums its whole subtree and so
    // does every inline below it — O(n × inline depth), 6.9 s in release
    // for 10 000 nested `<span>`s (docs/compat-round3.md D1 notes). That's
    // a time problem, tracked separately; this test is about the stack.
    const WRAPPERS: &[&str] = &[
        "<div>",
        "<div class=\"f\">",
        "<ul>",
        "<div class=\"g\">",
        "<form>",
        "<div>",
        "<section>",
    ];
    let mut html_src = String::from("<!DOCTYPE html><html><body>");
    let mut closers = Vec::with_capacity(DEPTH);
    for i in 0..DEPTH {
        let open = WRAPPERS[i % WRAPPERS.len()];
        html_src.push_str(open);
        if i % 97 == 0 {
            html_src.push_str("text 안녕 ");
        }
        let tag = open
            .trim_start_matches('<')
            .split([' ', '>'])
            .next()
            .unwrap_or("div");
        closers.push(format!("</{tag}>"));
    }
    html_src.push_str("<a href=\"#x\">deepest</a>");
    for closer in closers.iter().rev() {
        html_src.push_str(closer);
    }
    html_src.push_str("</body></html>");
    let css_src = ".f { display: flex; padding: 1px } .g { display: grid; grid-template-columns: 1fr 1fr } ul { margin-left: 1px }";
    let worker = std::thread::Builder::new()
        .name("deep-case".into())
        .stack_size(6 << 20)
        .spawn(move || {
            let view = run_pipeline(&html_src, css_src);
            check_box(&view.layout_root, true, &mut Vec::new()).map_err(|f| f.detail)?;
            check_commands(&view.commands).map_err(|f| f.detail)?;
            Ok::<usize, String>(view.commands.len())
        })
        .expect("spawn deep-case thread");
    match worker.join() {
        Ok(Ok(commands)) => println!("[deep] ok ({commands} paint commands)"),
        Ok(Err(detail)) => panic!("deep case broke a layout invariant: {detail}"),
        Err(_) => panic!("deep case panicked"),
    }
}

/// Media evaluation is bounded (docs/compat-round3.md 2.1): 10 000 nested
/// `@media` blocks, 10 000 nested parentheses and a 50 000-query list (and
/// the `@layer` shapes of 2.2) go
/// through parse + cascade + layout on [`SOUP_PAGE`] without blowing the
/// stack (it would abort the binary) or the time. The time bound is loose
/// (debug build): it catches exponential, not slow.
#[test]
fn media_extremes_stay_bounded() {
    let depth = 10_000;
    let nested = format!(
        "{}.a{{color:red}}{}",
        "@media screen and (min-width: 1px){".repeat(depth),
        "}".repeat(depth)
    );
    let parens = format!(
        "@media {}(min-width: 1px){} {{ p {{ color: blue }} }}",
        "(".repeat(depth),
        ")".repeat(depth)
    );
    let list = format!(
        "@media {}, screen {{ div {{ padding: 1px }} }}",
        vec!["(max-width: 1px)"; 50_000].join(", ")
    );
    // `@layer` (2.2): nested blocks under the same cap, a name with
    // 10 000 segments, 50 000 anonymous layers + a statement naming
    // 50 000 layers (the document-wide ranking runs every style pass).
    let layers_nested = format!(
        "{}.a{{color:red}}{}",
        "@layer a{@media screen{".repeat(depth / 2),
        "}".repeat(depth)
    );
    let long_name = format!(
        "@layer {} {{ p {{ color: blue }} }}",
        vec!["a"; depth].join(".")
    );
    let many_layers = format!(
        "@layer {}; {}",
        (0..50_000)
            .map(|i| format!("l{i}"))
            .collect::<Vec<_>>()
            .join(", "),
        "@layer { div { padding: 1px } }".repeat(50_000)
    );
    // `@supports` (2.3): nested blocks, 10 000 parentheses in a condition,
    // a 50 000-term `and` chain.
    let supports_nested = format!(
        "{}.a{{color:red}}{}",
        "@supports (display:grid){".repeat(depth),
        "}".repeat(depth)
    );
    let supports_parens = format!(
        "@supports {}display:grid{} {{ p {{ color: blue }} }}",
        "(".repeat(depth),
        ")".repeat(depth)
    );
    let supports_chain = format!(
        "@supports {} {{ div {{ padding: 1px }} }}",
        vec!["(display: grid)"; 50_000].join(" and ")
    );
    for css_src in [
        nested,
        parens,
        list,
        layers_nested,
        long_name,
        many_layers,
        supports_nested,
        supports_parens,
        supports_chain,
    ] {
        let started = Instant::now();
        let view = run_pipeline(SOUP_PAGE, &css_src);
        check_commands(&view.commands).expect("finite paint commands");
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "took {:?} on a {}-byte sheet",
            started.elapsed(),
            css_src.len()
        );
    }
}

// ------------------------------------------------- generator sanity ----

/// The generator must actually reach its advertised shape — deep trees,
/// both value pools, every verdict path — or a green run means nothing.
#[test]
fn fuzz_generator_covers_its_spec() {
    let mut deepest = 0;
    let mut unbounded = 0;
    let mut with_areas = 0;
    let mut with_shorthand = 0;
    let mut with_minmax = 0;
    let mut with_calc = 0;
    let mut important_rules = 0;
    let mut important_inline = 0;
    let mut root_rules = 0;
    let mut var_uses = 0;
    let mut korean = 0;
    let mut clip_shapes = 0;
    let mut clip_kinds = [0usize; 4];
    let mut hit_kinds = [0usize; 4];
    let mut contents = 0;
    let mut layout_values = [0usize; 3];
    let mut flex_lines = [0usize; 2];
    let mut colors = 0;
    for seed in 1..=200 {
        let case = Gen::case(seed);
        let css = case.css() + &case.html();
        contents += usize::from(case.html().contains("display: contents"));
        for (i, p) in ["aspect-ratio:", "flex-flow:", "overflow: hidden auto"]
            .iter()
            .enumerate()
        {
            layout_values[i] += usize::from(css.contains(p));
        }
        colors += usize::from(
            ["hsl", "rgb(", "Canvas", "ButtonFace"]
                .iter()
                .any(|p| css.contains(p)),
        );
        for (i, p) in [": wrap", "align-content:"].iter().enumerate() {
            flex_lines[i] += usize::from(css.contains(p));
        }
        for (i, p) in [
            "visibility: hidden",
            "pointer-events: none",
            "z-index: -",
            " inert",
        ]
        .iter()
        .enumerate()
        {
            hit_kinds[i] += usize::from(css.contains(p));
        }
        for (i, p) in ["overflow", "clip:", "clip-path:", "transform:"]
            .iter()
            .enumerate()
        {
            clip_kinds[i] += usize::from(css.contains(p));
        }
        if ["clip:", "clip-path:", "transform:"]
            .iter()
            .all(|p| css.contains(p))
            && css.contains("overflow")
        {
            clip_shapes += 1;
        }
        deepest = deepest.max(tree_depth(&case.body));
        if case.has_unbounded_values() {
            unbounded += 1;
        }
        if case.css().contains("grid-template-areas") {
            with_areas += 1;
        }
        if case.css().contains("grid-template:") {
            with_shorthand += 1;
        }
        if case.css().contains("minmax(") {
            with_minmax += 1;
        }
        if ["calc(", "min(", "clamp(", "vw", "vh"]
            .iter()
            .any(|f| case.css().contains(f) || case.html().contains(f))
        {
            with_calc += 1;
        }
        if case.css().contains("!important") {
            important_rules += 1;
        }
        if case.css().contains("html, body {") {
            root_rules += 1;
        }
        if case.css().contains("var(--g") || case.html().contains("var(--g") {
            var_uses += 1;
        }
        if case.html().contains("!important") {
            important_inline += 1;
        }
        if case.html().contains('한') || case.html().contains('안') || case.html().contains('가')
        {
            korean += 1;
        }
    }
    assert!(
        deepest >= 30,
        "deepest generated tree is only {deepest} levels"
    );
    assert!(
        (20..=80).contains(&unbounded),
        "{unbounded}/200 unbounded cases"
    );
    assert!(
        with_areas >= 10,
        "{with_areas}/200 cases with grid-template-areas"
    );
    assert!(korean >= 20, "{korean}/200 cases with Korean text");
    // 3a: `display: contents` from its own stream in many cases.
    assert!(
        contents >= 60,
        "{contents}/200 cases with an inline `display: contents`"
    );
    // Round 4 step 5a: the new value syntax from its own stream.
    assert!(
        layout_values[..2].iter().all(|&n| n >= 20) && layout_values[2] >= 5,
        "5a values per 200 cases: aspect-ratio, flex-flow, overflow: hidden auto = {layout_values:?}"
    );
    // 5a′: wrapping flex lines and their alignment.
    assert!(
        flex_lines.iter().all(|&n| n >= 15),
        "5a′ per 200 cases: flex-wrap: wrap, align-content = {flex_lines:?}"
    );
    // 5b: the colour syntax from its own stream.
    assert!(colors >= 20, "{colors}/200 cases with 5b colour syntax");
    // Step 1: what the hit test passes through, and paint-order layers.
    assert!(
        hit_kinds.iter().all(|&n| n >= 20),
        "hit-test inputs per 200 cases: visibility hidden, pointer-events none, negative z-index, inert = {hit_kinds:?}"
    );
    // Step 3: overflow / clip / clip-path / transform each in many cases,
    // all four together in some (nested clips under a transform).
    assert!(
        clip_kinds.iter().all(|&n| n >= 40) && clip_shapes >= 5,
        "clip shapes per 200 cases: overflow, clip, clip-path, transform = {clip_kinds:?}, all four {clip_shapes}"
    );
    assert!(
        with_shorthand >= 10,
        "{with_shorthand}/200 cases with the grid-template shorthand"
    );
    assert!(with_minmax >= 10, "{with_minmax}/200 cases with minmax()");
    assert!(
        with_calc >= 20,
        "{with_calc}/200 cases with calc()/min()/clamp() or viewport units"
    );
    assert!(
        important_rules >= 50,
        "{important_rules}/200 cases with an !important rule declaration"
    );
    assert!(
        important_inline >= 10,
        "{important_inline}/200 cases with an inline !important"
    );
    assert!(
        root_rules >= 20,
        "{root_rules}/200 cases with an `html, body` rule"
    );
    assert!(var_uses >= 20, "{var_uses}/200 cases using var(--g)");
    // Round 5 4a: generated boxes from their own stream — boxes of every
    // content kind, some taken out of flow.
    let generated = (1..=200)
        .filter(|&seed| Gen::case(seed).css().contains("content: "))
        .count();
    let generated_out_of_flow = (1..=200)
        .filter(|&seed| {
            let css = Gen::case(seed).css();
            css.contains("content: ")
                && (css.contains("position: absolute") || css.contains("position: fixed"))
        })
        .count();
    assert!(
        generated >= 40 && generated_out_of_flow >= 10,
        "4a per 200 cases: generated content {generated}, of which out of flow {generated_out_of_flow}"
    );
    // Round 5 4b: pins from their own stream — sticky with an inset, fixed
    // under a fixed-box holder (`transform` / `filter` / `contain`), and
    // either next to a scroll container.
    let (mut sticky, mut held_fixed, mut pinned_scroll) = (0, 0, 0);
    for seed in 1..=200 {
        let css = Gen::case(seed).css();
        let has_inset = ["top:", "bottom:", "left:", "right:", "inset:"]
            .iter()
            .any(|p| css.contains(p));
        sticky += usize::from(css.contains("position: sticky") && has_inset);
        held_fixed += usize::from(
            css.contains("position: fixed")
                && ["filter: blur", "contain: ", "transform: "]
                    .iter()
                    .any(|p| css.contains(p)),
        );
        pinned_scroll += usize::from(
            (css.contains("position: sticky") || css.contains("position: fixed"))
                && ["overflow: auto", "overflow: hidden", "overflow: scroll"]
                    .iter()
                    .any(|p| css.contains(p)),
        );
    }
    assert!(
        sticky >= 30 && held_fixed >= 20 && pinned_scroll >= 30,
        "4b per 200 cases: sticky with an inset {sticky}, held fixed {held_fixed}, pins next to a scroller {pinned_scroll}"
    );
    // Round 5 4c: line clamps, both-insets absolute boxes and wrapping
    // columns from their own stream.
    let (mut clamp, mut insets, mut column_wrap) = (0, 0, 0);
    for seed in 1..=200 {
        let css = Gen::case(seed).css();
        clamp += usize::from(css.contains("-webkit-line-clamp: ") && css.contains("-webkit-box"));
        insets += usize::from(css.contains("top: ") && css.contains("bottom: "));
        column_wrap += usize::from(css.contains("flex-direction: column; flex-wrap: wrap"));
    }
    assert!(
        clamp >= 15 && insets >= 15 && column_wrap >= 15,
        "4c per 200 cases: line clamps {clamp}, both insets {insets}, wrapping columns {column_wrap}"
    );
    // Round 5 4d: outlines from their own stream, some offset.
    let (mut outline, mut offset) = (0, 0);
    for seed in 1..=200 {
        let css = Gen::case(seed).css();
        outline += usize::from(css.contains("outline: ") || css.contains("outline-style: "));
        offset += usize::from(css.contains("outline-offset: "));
    }
    assert!(
        outline >= 30 && offset >= 15,
        "4d per 200 cases: outlines {outline}, with an offset {offset}"
    );
    // Step 4: `:is()`/`:where()` and pseudo-elements reach the cascade
    // (the indexed == flat check).
    let step4 = (1..=200)
        .filter(|&seed| {
            let css = Gen::case(seed).css();
            (css.contains(":is(") || css.contains(":where(")) && css.contains("::")
        })
        .count();
    assert!(
        step4 >= 20,
        "{step4}/200 cases with :is or :where and a pseudo-element"
    );
    let states = (1..=200)
        .filter(|&seed| {
            let case = Gen::case(seed);
            let css = case.css();
            (css.contains(":checked") || css.contains(":focus-within"))
                && (case.html().contains(" checked") || case.html().contains(" disabled"))
        })
        .count();
    assert!(
        states >= 10,
        "{states}/200 cases with state pseudo-classes and the attributes they read"
    );
    // The CSS soup wraps rules in `@media`/`@layer`, sometimes past the
    // nesting cap (one cap for both).
    let mut media = 0;
    let mut layers = 0;
    let mut supports = 0;
    let mut past_cap = 0;
    for seed in 1..=500 {
        let mut rng = Rng::new(seed ^ 0xC55_F022);
        let mut val_rng = Rng::new(seed ^ 0x0005_50FA);
        let mut color_rng = Rng::new(seed ^ 0x00C0_50FA);
        let mut content_rng = Rng::new(seed ^ 0x00C0_4E47);
        let mut paint_rng = Rng::new(seed ^ 0x0050_C4A1);
        let (source, _) = css_input(
            &mut rng,
            &mut val_rng,
            &mut color_rng,
            &mut content_rng,
            &mut paint_rng,
        );
        let media_blocks = source.matches("@media").count();
        let layer_blocks = source.matches("@layer").count();
        let supports_blocks = source.matches("@supports").count();
        if supports_blocks > 0 {
            supports += 1;
        }
        if media_blocks > 0 {
            media += 1;
        }
        if layer_blocks > 0 {
            layers += 1;
        }
        if media_blocks + layer_blocks + supports_blocks > css::media::MAX_MEDIA_NESTING {
            past_cap += 1;
        }
    }
    assert!(media >= 70, "{media}/500 CSS inputs with @media");
    assert!(layers >= 50, "{layers}/500 CSS inputs with @layer");
    assert!(supports >= 30, "{supports}/500 CSS inputs with @supports");
    assert!(
        past_cap >= 10,
        "{past_cap}/500 CSS inputs nested past the cap"
    );
    // Determinism: the same seed builds the same case.
    assert_eq!(Gen::case(42).html(), Gen::case(42).html());
    assert_eq!(Gen::case(42).css(), Gen::case(42).css());
}

fn tree_depth(nodes: &[Node]) -> usize {
    nodes
        .iter()
        .map(|n| match n {
            Node::Text(_) => 1,
            Node::Element(el) => 1 + tree_depth(&el.children),
        })
        .max()
        .unwrap_or(0)
}

/// The shrinker itself: a synthetic predicate ("contains a `td` with
/// `colspan`") must shrink a big case down to just that element.
#[test]
fn shrinker_reduces_to_the_failing_part() {
    let case = (1..500)
        .map(Gen::case)
        .find(|c| c.html().contains("colspan") && count_nodes(&c.body) > 20)
        .expect("some seed generates a colspan cell in a big tree");
    let fails = |c: &Case| c.html().contains("colspan");
    let mut current = case.clone();
    'outer: loop {
        for candidate in smaller_variants(&current) {
            if fails(&candidate) {
                current = candidate;
                continue 'outer;
            }
        }
        break;
    }
    assert!(current.rules.is_empty());
    assert_eq!(count_nodes(&current.body), 1, "{}", current.html());
    assert!(
        current.html().contains("<td colspan="),
        "{}",
        current.html()
    );
}
