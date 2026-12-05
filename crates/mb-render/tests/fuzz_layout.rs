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

// ---------------------------------------------------------- generator ----

const TAGS: &[&str] = &[
    "div", "span", "p", "a", "button", "input", "table", "tr", "td", "ul", "li", "img", "label",
    "form", "svg",
];
const CLASSES: &[&str] = &["a", "b", "c", "d", "e"];
const AREA_NAMES: &[&str] = &["a", "b", "c", "."];

/// Words for text nodes: Korean, mixed spaces, long unbreakable words,
/// punctuation, zero-width / no-break spaces, an emoji and a combining mark.
const WORDS: &[&str] = &[
    "hello",
    "world",
    "안녕하세요",
    "가나다라마바사아자차카타파하",
    "한",
    " ",
    "   ",
    "\t",
    "\n",
    "\u{a0}",
    "\u{200b}",
    "—",
    ",",
    ".",
    "😀",
    "e\u{301}",
    "supercalifragilisticexpialidocious",
    "https://example.test/a/very/long/path/without/any/break/opportunities",
];

/// Which value pool a case draws from. Most cases are **bounded**: every
/// length, percentage and font-size is small enough that no legitimate
/// layout of ≤ 40 levels reaches 1e7 px, so a wider box is an engine
/// amplification bug. A minority are **unbounded** (1e9 px, 1e30 px, 1e39 px
/// = f32 overflow, 1000 % font sizes compounding, 100 000 grid tracks): they
/// probe NaN/inf arithmetic (D3) and allocation limits, and skip only the
/// width verdict.
#[derive(Clone, Copy, PartialEq)]
enum Values {
    Bounded,
    Unbounded,
}

/// Every unbounded value contains one of these, so a shrunk case can be
/// re-classified from its text alone.
const UNBOUNDED_MARKERS: &[&str] = &[
    "e9",
    "e30",
    "e38",
    "e39",
    "1000%",
    "100000",
    "000000000",
    "20em",
    "-60%",
    "-100%",
    "99999px",
    "20000px",
    // A 1,000-track grid: since 5a a line pair like `-1/1` spans all of it,
    // and with `%` tracks each nested grid is ~100× its container — the
    // spec's (and Chrome's) arithmetic, like nested `margin: -52%` (user
    // decision 2026-11-29, docs/compat-round4.md 5a′). Only the width
    // judgment is skipped; NaN, time and panics still count. The shape is
    // pinned by `full_span_percent_grid_saturates_finite` (layout/mod.rs).
    "repeat(1000",
];

struct Gen {
    rng: Rng,
    /// A second stream for the step 5a math-function lengths, so adding
    /// them didn't reshuffle every other choice (and coverage) per seed.
    calc_rng: Rng,
    /// A third stream for what the hit test reads (compat round 4 step 1:
    /// `visibility`, `pointer-events`, `z-index`, `inert`) — same reason.
    hit_rng: Rng,
    /// A fourth stream for `display: contents` (compat round 4 3a — the
    /// flattening every layout path sees), same reason.
    contents_rng: Rng,
    /// Round 4 step 4's attributes and selectors, on their own stream so
    /// the other generators' cases stay as they were.
    sel_rng: Rng,
    /// Round 4 step 5's value syntax (two-value `gap`/`overflow`, grid
    /// line pairs, `aspect-ratio`, `flex-flow`), on its own stream: it only
    /// replaces a declaration the main stream already drew.
    val_rng: Rng,
    /// 5a′: flex wrapping and gaps (the legacy flex lines), its own stream
    /// — only replaces a declaration the main stream already drew.
    flex_rng: Rng,
    /// Round 4 step 5b colour syntax (modern `rgb()`/`hsl()`, system
    /// colours) on its own stream, added next to a drawn declaration.
    color_rng: Rng,
    /// Round 5 4a: `::before`/`::after` rules that make generated boxes
    /// (content items, display, position, overflow, em lengths), on their
    /// own stream and appended after the drawn rules.
    pseudo_rng: Rng,
    /// Round 5 4b: `position: fixed` / `sticky` with insets, scroll
    /// containers and `transform` / `filter` / `contain` holders (the
    /// containing block of fixed boxes) — rules on their own stream,
    /// appended after the drawn ones.
    pin_rng: Rng,
    /// Round 5 4c: `-webkit-box` (flex-mapped or line-clamped), absolute
    /// boxes with both vertical insets, wrapping columns — rules on their
    /// own stream, appended after the drawn ones.
    lay_rng: Rng,
    /// Round 5 4d: `outline` (every style, odd widths and offsets, radii)
    /// — rules on their own stream, appended after the drawn ones.
    outline_rng: Rng,
    values: Values,
    budget: usize,
    max_depth: usize,
}

impl Gen {
    fn case(seed: u64) -> Case {
        let mut rng = Rng::new(seed);
        let values = if rng.chance(20) {
            Values::Unbounded
        } else {
            Values::Bounded
        };
        let budget = if rng.chance(10) {
            rng.range(1, 400)
        } else {
            rng.range(1, 120)
        };
        let max_depth = rng.range(0, 40);
        let mut generator = Gen {
            rng,
            calc_rng: Rng::new(seed ^ 0x5CA1_C0DE),
            hit_rng: Rng::new(seed ^ 0x0001_B17E),
            contents_rng: Rng::new(seed ^ 0xC047_E475),
            sel_rng: Rng::new(seed ^ 0x5E1E_C704),
            val_rng: Rng::new(seed ^ 0x0005_7A1E),
            flex_rng: Rng::new(seed ^ 0x00F1_E3A9),
            color_rng: Rng::new(seed ^ 0x00C0_10B5),
            pseudo_rng: Rng::new(seed ^ 0x0BEF_0AF7),
            pin_rng: Rng::new(seed ^ 0x0F1C_5E7D),
            lay_rng: Rng::new(seed ^ 0x04C1_A3B5),
            outline_rng: Rng::new(seed ^ 0x04D0_7114),
            values,
            budget,
            max_depth,
        };
        let body = generator.children(0);
        let rule_count = generator.rng.range(0, 12);
        let mut rules: Vec<Rule> = (0..rule_count).map(|_| generator.rule()).collect();
        if generator.pseudo_rng.chance(30) {
            let extra = generator.pseudo_rng.range(1, 5);
            rules.extend((0..extra).map(|_| generator.pseudo_rule()));
        }
        if generator.pin_rng.chance(35) {
            let extra = generator.pin_rng.range(1, 5);
            rules.extend((0..extra).map(|_| generator.pin_rule()));
        }
        if generator.lay_rng.chance(30) {
            let extra = generator.lay_rng.range(1, 4);
            rules.extend((0..extra).map(|_| generator.lay_rule()));
        }
        if generator.outline_rng.chance(25) {
            let extra = generator.outline_rng.range(1, 3);
            rules.extend((0..extra).map(|_| generator.outline_rule()));
        }
        Case { body, rules }
    }

    fn children(&mut self, depth: usize) -> Vec<Node> {
        let mut out = Vec::new();
        if depth > self.max_depth {
            return out;
        }
        let count = if depth == 0 {
            self.rng.range(1, 4)
        } else {
            self.rng.range(0, 4)
        };
        // One child of each element is a "spine" that keeps descending with
        // high probability, so deep trees (up to `max_depth`) actually occur.
        // The spine is not limited by the node budget (it adds at most
        // `max_depth` nodes); siblings are.
        let spine = self.rng.below(count.max(1));
        for i in 0..count {
            let is_spine = i == spine && self.rng.chance(97);
            if !is_spine {
                if self.budget == 0 {
                    continue;
                }
                self.budget -= 1;
            }
            if !is_spine && self.rng.chance(25) {
                out.push(Node::Text(self.text()));
            } else {
                out.push(Node::Element(self.element(depth, is_spine)));
            }
        }
        out
    }

    fn element(&mut self, depth: usize, descend: bool) -> Element {
        let tag = *self.rng.pick(TAGS);
        let mut attrs = Vec::new();
        if self.rng.chance(40) {
            let class = if self.rng.chance(20) {
                format!("{} {}", self.rng.pick(CLASSES), self.rng.pick(CLASSES))
            } else {
                self.rng.pick(CLASSES).to_string()
            };
            attrs.push(("class", class));
        }
        if self.rng.chance(5) {
            attrs.push(("hidden", String::new()));
        }
        // Round 4 step 4c: `:lang()` / `:dir()` read the ancestor chain.
        if self.sel_rng.chance(5) {
            let lang = *self.sel_rng.pick(&["en", "en-US", "", "zh-Hant", "eng"]);
            attrs.push(("lang", lang.to_string()));
        }
        if self.sel_rng.chance(5) {
            let dir = *self.sel_rng.pick(&["rtl", "ltr", "auto", "bogus"]);
            attrs.push(("dir", dir.to_string()));
        }
        match tag {
            "td" if self.rng.chance(20) => {
                let span = *self.rng.pick(&["0", "1", "2", "3", "-1", "1000", "99999"]);
                attrs.push((*self.rng.pick(&["colspan", "rowspan"]), span.to_string()));
            }
            "img" => {
                if self.rng.chance(50) {
                    let size = *self.rng.pick(&["0", "1", "50", "-3", "100%", "abc"]);
                    attrs.push((*self.rng.pick(&["width", "height"]), size.to_string()));
                }
                if self.rng.chance(30) {
                    attrs.push(("alt", self.text()));
                }
            }
            // Follow-up F1: inline SVG sized from attributes and viewBox.
            "svg" => {
                for name in ["width", "height", "viewBox"] {
                    if self.rng.chance(50) {
                        let value = *self.rng.pick(&[
                            "0",
                            "16",
                            "24px",
                            "-3",
                            "1e30",
                            "inf",
                            "NaN",
                            "100%",
                            "abc",
                            "0 0 24 24",
                            "0 0 0 0",
                            "0,0,1e-30,1e30",
                            "1 2 3",
                        ]);
                        attrs.push((name, value.to_string()));
                    }
                }
            }
            "input" => {
                let kind = *self
                    .rng
                    .pick(&["text", "checkbox", "radio", "submit", "password", "hidden"]);
                attrs.push(("type", kind.to_string()));
                if self.rng.chance(40) {
                    attrs.push(("value", self.text()));
                }
                // Round 4 step 4c: what `:placeholder-shown`/`:read-*`/
                // `:invalid` read.
                if self.sel_rng.chance(20) {
                    attrs.push(("placeholder", "Find".to_string()));
                }
                if self.sel_rng.chance(10) {
                    attrs.push(("required", String::new()));
                }
                // Step 4b: the state `:checked`/`:disabled` read.
                if self.rng.chance(30) {
                    attrs.push(("checked", String::new()));
                }
                if self.rng.chance(15) {
                    attrs.push(("disabled", String::new()));
                }
            }
            "button" | "form" if self.rng.chance(15) => attrs.push(("disabled", String::new())),
            "a" if self.rng.chance(70) => attrs.push(("href", "#x".to_string())),
            _ => {}
        }
        let mut style: Vec<String> = if self.rng.chance(20) {
            let n = self.rng.range(1, 4);
            (0..n).map(|_| self.flagged_declaration()).collect()
        } else {
            Vec::new()
        };
        if self.hit_rng.chance(15) {
            style.push(self.hit_declaration());
        }
        if self.hit_rng.chance(3) {
            attrs.push(("inert", String::new()));
        }
        // 3a: any element may be `display: contents` (form controls and
        // replaced elements act as `none`, nested ones chain).
        if self.contents_rng.chance(8) {
            style.push("display: contents".to_string());
        }
        let children = if VOID_TAGS.contains(&tag) {
            Vec::new()
        } else if descend {
            // Spine: always at least one more level until `max_depth`.
            let mut kids = self.children(depth + 1);
            if kids.is_empty() && depth < self.max_depth {
                kids.push(Node::Element(self.element(depth + 1, true)));
            }
            kids
        } else if self.rng.chance(40) {
            self.children(depth + 1)
        } else {
            Vec::new()
        };
        Element {
            tag,
            attrs,
            style,
            children,
        }
    }

    fn text(&mut self) -> String {
        let target = self.rng.range(0, 200);
        let mut out = String::new();
        while out.chars().count() < target {
            if self.rng.chance(5) {
                // A long word with no break opportunity.
                let n = self.rng.range(20, 150);
                out.extend(std::iter::repeat_n('w', n));
            } else {
                out.push_str(self.rng.pick_str(WORDS));
            }
            if self.rng.chance(60) {
                out.push(' ');
            }
        }
        out.chars().take(target).collect()
    }

    fn selector(&mut self) -> String {
        let simple = |g: &mut Gen| -> String {
            match g.rng.below(4) {
                0 => g.rng.pick(TAGS).to_string(),
                1 | 2 => format!(".{}", g.rng.pick(CLASSES)),
                _ => format!("{}.{}", g.rng.pick(TAGS), g.rng.pick(CLASSES)),
            }
        };
        match self.rng.below(7) {
            0 => "*".to_string(),
            1 | 2 => simple(self),
            3 => format!("{} {}", simple(self), simple(self)),
            4 => format!("{} > {}", simple(self), simple(self)),
            5 => self.step4_selector(),
            _ => format!("{} {} {}", simple(self), simple(self), simple(self)),
        }
    }

    /// Step 4 selector syntax: `:is()`/`:where()` (forgiving — some
    /// arguments invalid, some nested, some past the combinator cap),
    /// pseudo-elements (never match) in comma lists next to ones that do.
    fn step4_selector(&mut self) -> String {
        let simple = |g: &mut Gen| -> String {
            match g.rng.below(3) {
                0 => g.rng.pick(TAGS).to_string(),
                _ => format!(".{}", g.rng.pick(CLASSES)),
            }
        };
        let a = simple(self);
        let b = simple(self);
        let c = simple(self);
        let picked = match self.rng.below(14) {
            0 => format!(":is({a}, {b}) {c}"),
            1 => format!(":where({a}) > {b}"),
            2 => format!("{a}:is({b}, :frob, ::before)"),
            3 => format!(":is({a} {b}) {c}"),
            4 => format!(":where(:is({a}, {b}) {c})"),
            5 => format!("{a}::before, {b}"),
            6 => format!("::-webkit-scrollbar-thumb:hover, {a} {b}"),
            7 => format!("{a}:not(:is({b} {c}))"),
            // Past the combinator cap: dropped whole.
            8 => format!(":is(:is({a} {b}) {c}) {a}"),
            9 => format!("{a}:after, :where({b}):first-line, {c}::-moz-selection"),
            // Step 4b state pseudo-classes, the checkbox hack among them.
            10 => format!("input:checked ~ {a}"),
            11 => format!("{a}:focus-within {b}"),
            12 => format!("{a}:focus-visible, {b}:disabled"),
            _ => format!(":is(:enabled, :checked) {a}, {b}:not(:disabled)"),
        };
        // Round 4 step 4: the selector part's pseudo-classes.
        if !self.sel_rng.chance(25) {
            return picked;
        }
        match self.sel_rng.below(5) {
            0 => format!("{a}:lang(en, \"zh-hant\") {b}, {c}:dir(rtl)"),
            1 => format!("{a}:not(:target) > {b}, [popover]:popover-open"),
            2 => format!("input:placeholder-shown + {a}, {b}:read-write"),
            3 => format!("{a}:read-only:not(:indeterminate), {b}:invalid"),
            _ => format!("{a}:-webkit-autofill, :modal {b}, {c}:window-inactive"),
        }
    }

    /// Round 5 4a: a `::before`/`::after` rule from `pseudo_rng` — the
    /// generated box (or its content children) goes through every layout
    /// mode the host can be in.
    fn pseudo_rule(&mut self) -> Rule {
        let rng = &mut self.pseudo_rng;
        let host = match rng.below(3) {
            0 => format!(".{}", rng.pick(CLASSES)),
            1 => rng.pick(TAGS).to_string(),
            _ => "*".to_string(),
        };
        let side = *rng.pick(&["::before", "::after", ":before", ":after"]);
        let content = *rng.pick(&[
            "''",
            "'x'",
            // A private-use icon (not `e900`: `e9` marks the unbounded pool).
            "'\\f101'",
            "'\\2191  top'",
            "url(a.png)",
            "url('b.svg') 'y'",
            "attr(class)",
            "open-quote 'q' close-quote",
            "counter(c)",
            "none",
            "normal",
            "var(--c, 'v')",
            "'a' attr(missing) url(c.png) 'b'",
        ]);
        let mut decls = vec![format!("content: {content}")];
        let n = rng.range(0, 5);
        for _ in 0..n {
            decls.push(match rng.below(9) {
                0 => format!(
                    "display: {}",
                    rng.pick(&[
                        "block",
                        "inline-block",
                        "none",
                        "flex",
                        "table",
                        "table-cell",
                        "contents",
                        "list-item",
                        "grid",
                    ])
                ),
                1 => format!(
                    "position: {}",
                    rng.pick(&["absolute", "fixed", "relative", "sticky"])
                ),
                2 => format!("float: {}", rng.pick(&["left", "right", "none"])),
                3 => format!(
                    "width: {}",
                    rng.pick(&["0", "1em", "50%", "100vw", "auto", "calc(100% - 2em)"])
                ),
                4 => format!("height: {}", rng.pick(&["0", "1em", "40px", "100%"])),
                5 => format!("padding: {}", rng.pick(&["0 1em", "2em", "1rem 0"])),
                6 => format!("overflow: {}", rng.pick(&["hidden", "auto", "scroll"])),
                7 => format!(
                    "{}: {}",
                    rng.pick(&["top", "left", "right", "bottom", "inset"]),
                    rng.pick(&["0", "-1em", "50%", "auto"])
                ),
                _ => rng
                    .pick(&[
                        "clear: both",
                        "--c: 'w'",
                        "font-size: 2em",
                        "visibility: hidden",
                        "white-space: nowrap",
                        "line-height: 0",
                        "z-index: -1",
                    ])
                    .to_string(),
            });
        }
        Rule {
            selector: format!("{host}{side}"),
            decls,
        }
    }

    /// Round 5 4b: a rule that pins boxes (`fixed` / `sticky` with
    /// insets), makes scroll containers for them to stick in, or holds
    /// fixed descendants (`transform` / `filter` / `contain`) — from
    /// `pin_rng`.
    fn pin_rule(&mut self) -> Rule {
        let rng = &mut self.pin_rng;
        let selector = match rng.below(3) {
            0 => format!(".{}", rng.pick(CLASSES)),
            1 => rng.pick(TAGS).to_string(),
            _ => format!(".{} > *", rng.pick(CLASSES)),
        };
        let mut decls = Vec::new();
        match rng.below(4) {
            0 => decls.push("position: sticky".to_string()),
            1 => decls.push("position: fixed".to_string()),
            2 => decls.push(format!(
                "overflow: {}",
                rng.pick(&["auto", "hidden", "scroll", "clip"])
            )),
            _ => decls.push(
                rng.pick(&[
                    "transform: translateX(3px)",
                    "transform: scale(2)",
                    "transform: rotate(10deg)",
                    "filter: blur(1px)",
                    "contain: paint",
                    "contain: strict",
                    "will-change: transform",
                ])
                .to_string(),
            ),
        }
        let n = rng.range(0, 4);
        for _ in 0..n {
            decls.push(match rng.below(6) {
                0..=2 => format!(
                    "{}: {}",
                    rng.pick(&["top", "bottom", "left", "right", "inset"]),
                    rng.pick(&[
                        "0",
                        "10px",
                        "-20px",
                        "50%",
                        "auto",
                        "calc(10% + 5px)",
                        "1e6px"
                    ])
                ),
                3 => format!("height: {}", rng.pick(&["30px", "200px", "50%", "100vh"])),
                4 => format!("margin: {}", rng.pick(&["0", "20px", "-10px auto"])),
                _ => format!("z-index: {}", rng.pick(&["auto", "0", "3", "-1"])),
            });
        }
        Rule { selector, decls }
    }

    /// Round 5 4d: an `outline` — shorthand or longhands, every style,
    /// widths and offsets from none to negative (huge only in unbounded
    /// cases, so the marker classification holds), sometimes with rounded
    /// corners or a transform — from `outline_rng`.
    fn outline_rule(&mut self) -> Rule {
        let odd = self.values == Values::Unbounded;
        let rng = &mut self.outline_rng;
        let selector = match rng.below(3) {
            0 => format!(".{}", rng.pick(CLASSES)),
            1 => rng.pick(TAGS).to_string(),
            _ => "*".to_string(),
        };
        let style = *rng.pick(&[
            "auto", "solid", "dashed", "dotted", "double", "groove", "none", "inset",
        ]);
        let width = if odd && rng.chance(40) {
            *rng.pick(&["1e9px", "1e39px"])
        } else {
            *rng.pick(&[
                "1px",
                "3px",
                "thin",
                "thick",
                "0",
                "0.5em",
                "calc(1px - 2px)",
            ])
        };
        let color = *rng.pick(&[
            "red",
            "#0000",
            "currentcolor",
            "rgb(0 0 255 / 50%)",
            "invert",
        ]);
        let mut decls = Vec::new();
        if rng.chance(50) {
            decls.push(format!("outline: {width} {style} {color}"));
        } else {
            decls.push(format!("outline-style: {style}"));
            decls.push(format!("outline-width: {width}"));
            decls.push(format!("outline-color: {color}"));
        }
        if rng.chance(60) {
            let offset = if odd && rng.chance(40) {
                *rng.pick(&["-1e9px", "1e9px"])
            } else {
                *rng.pick(&["2px", "-2px", "-30px", "0.25em", "50%"])
            };
            decls.push(format!("outline-offset: {offset}"));
        }
        if rng.chance(30) {
            decls.push(format!(
                "border-radius: {}",
                rng.pick(&["4px", "50%", "0 8px", "9px 0 3px"])
            ));
        }
        if rng.chance(15) {
            decls.push(format!(
                "transform: {}",
                rng.pick(&["rotate(10deg)", "scale(2)", "translate(5px, 5px)"])
            ));
        }
        Rule { selector, decls }
    }

    /// Round 5 4c: a `-webkit-box` / line clamp, a both-insets absolute box
    /// or a wrapping column, from `lay_rng`.
    fn lay_rule(&mut self) -> Rule {
        let rng = &mut self.lay_rng;
        let selector = match rng.below(3) {
            0 => format!(".{}", rng.pick(CLASSES)),
            1 => rng.pick(TAGS).to_string(),
            _ => format!(".{} > *", rng.pick(CLASSES)),
        };
        let mut decls = Vec::new();
        match rng.below(3) {
            0 => {
                decls.push(
                    rng.pick(&["display: -webkit-box", "display: -webkit-inline-box"])
                        .to_string(),
                );
                if rng.chance(70) {
                    decls.push(
                        rng.pick(&[
                            "-webkit-box-orient: vertical",
                            "-webkit-box-orient: horizontal",
                            "-webkit-box-orient: block-axis",
                        ])
                        .to_string(),
                    );
                }
                if rng.chance(60) {
                    decls.push(format!(
                        "-webkit-line-clamp: {}",
                        rng.pick(&["1", "2", "3", "0", "none", "1.5", "1e9"])
                    ));
                }
                if rng.chance(40) {
                    decls.push(format!(
                        "{}: {}",
                        rng.pick(&["-webkit-box-pack", "-webkit-box-align"]),
                        rng.pick(&["start", "end", "center", "justify", "baseline", "stretch"])
                    ));
                }
                if rng.chance(30) {
                    decls.push(format!(
                        "-webkit-box-flex: {}",
                        rng.pick(&["0", "1", "2", "-1"])
                    ));
                }
            }
            1 => {
                decls.push(
                    rng.pick(&["position: absolute", "position: fixed"])
                        .to_string(),
                );
                for side in ["top", "bottom"] {
                    decls.push(format!(
                        "{side}: {}",
                        rng.pick(&["0", "10px", "-20px", "50%", "calc(10% + 5px)", "1e6px"])
                    ));
                }
                if rng.chance(50) {
                    decls.push(
                        rng.pick(&[
                            "height: auto",
                            "min-height: 30px",
                            "max-height: 40px",
                            "display: flex",
                            "padding: 5px",
                        ])
                        .to_string(),
                    );
                }
            }
            _ => {
                decls.push("display: flex".to_string());
                decls.push("flex-direction: column".to_string());
                decls.push(
                    rng.pick(&["flex-wrap: wrap", "flex-wrap: wrap-reverse"])
                        .to_string(),
                );
                decls.push(format!(
                    "{}: {}",
                    rng.pick(&["max-height", "height"]),
                    rng.pick(&["0", "30px", "100px", "50%", "1e6px"])
                ));
                if rng.chance(40) {
                    decls.push(format!(
                        "{}: {}",
                        rng.pick(&["column-gap", "row-gap", "align-content"]),
                        rng.pick(&["5px", "10%", "center", "space-between"])
                    ));
                }
            }
        }
        Rule { selector, decls }
    }

    fn rule(&mut self) -> Rule {
        // Sometimes the root chain (step 1p): `html, body {height: N%}`
        // resolves against the viewport height.
        let selector = if self.rng.chance(8) {
            "html, body".to_string()
        } else {
            self.selector()
        };
        let n = self.rng.range(1, 8);
        let decls = (0..n).map(|_| self.flagged_declaration()).collect();
        Rule { selector, decls }
    }

    /// A declaration, sometimes `!important` (step 1a: the two-pass cascade
    /// — important rules over normal ones, inline important last).
    fn flagged_declaration(&mut self) -> String {
        let mut declaration = self.declaration();
        if self.val_rng.chance(12) {
            declaration = self.value_declaration();
        }
        if self.flex_rng.chance(10) {
            declaration = self.flex_line_declaration();
        }
        if self.color_rng.chance(6) {
            let property = *self.color_rng.pick(&[
                "color",
                "background-color",
                "border-color",
                "background",
                "box-shadow",
            ]);
            let odd = self.values == Values::Unbounded;
            let value = soup_color(&mut self.color_rng, odd);
            // Added next to the drawn declaration, not instead of it, so
            // the other pools' coverage stays as it was.
            let extra = if property == "box-shadow" {
                format!("{property}: 0 0 4px {value}")
            } else {
                format!("{property}: {value}")
            };
            declaration = format!("{declaration}; {extra}");
        }
        if self.rng.chance(12) {
            format!("{declaration} !important")
        } else {
            declaration
        }
    }

    /// 5a′ flex lines from `flex_rng`: wrapping, gaps (hostile ones in
    /// the unbounded pool), `align-content`, `align-self`.
    fn flex_line_declaration(&mut self) -> String {
        let rng = &mut self.flex_rng;
        let hostile = self.values == Values::Unbounded && rng.chance(50);
        let (name, value) = match rng.below(5) {
            0 => ("display", *rng.pick(&["flex", "flex", "inline-flex"])),
            1 => (
                *rng.pick(&["flex-wrap", "flex-flow"]),
                *rng.pick(&["wrap", "wrap-reverse", "row wrap", "nowrap", "column wrap"]),
            ),
            2 => (
                *rng.pick(&["gap", "row-gap", "column-gap"]),
                *rng.pick(if hostile {
                    &[
                        "1e39px",
                        "1000%",
                        "3e38px 3e38px",
                        "-5px",
                        "calc(100% * 1e9)",
                    ][..]
                } else {
                    &["10px", "5px 20px", "10%", "1em 0", "calc(10% + 2px)"][..]
                }),
            ),
            3 => (
                "align-content",
                *rng.pick(&[
                    "normal",
                    "stretch",
                    "center",
                    "flex-end",
                    "space-between",
                    "space-around",
                    "start",
                ]),
            ),
            _ => (
                "align-self",
                *rng.pick(&[
                    "auto",
                    "flex-start",
                    "center",
                    "flex-end",
                    "stretch",
                    "baseline",
                ]),
            ),
        };
        format!("{name}: {value}")
    }

    /// Round 4 step 5a syntax, all from `val_rng` (the unbounded pool's
    /// hostile ratios and lines included).
    fn value_declaration(&mut self) -> String {
        let rng = &mut self.val_rng;
        let hostile = self.values == Values::Unbounded && rng.chance(50);
        let (name, value) = match rng.below(6) {
            0 => (
                *rng.pick(&["gap", "grid-gap"]),
                *rng.pick(if hostile {
                    &["1e39px 1e39px", "-1px 2px", "1000% 1e9px", "normal 3e38px"][..]
                } else {
                    &["10px 20px", "0 15px", "normal 4px", "5% 1em", "8px"][..]
                }),
            ),
            1 => (
                "overflow",
                *rng.pick(&[
                    "hidden auto",
                    "auto hidden",
                    "clip visible",
                    "hidden visible",
                    "scroll clip",
                    "visible",
                ]),
            ),
            2 => (
                *rng.pick(&["grid-area", "grid-row", "grid-column"]),
                *rng.pick(if hostile {
                    &[
                        "-2000000000 / 2000000000",
                        "1/1/-1/-1",
                        "-1/1",
                        "span 1000000000 / -5",
                        "a / -1 b / 99999 / c",
                    ][..]
                } else {
                    &[
                        "1/2",
                        "2/-1",
                        "-1/1",
                        "1/1/span 2/span 2",
                        "a-start / a-end",
                        "a / b",
                        "2 a / 3",
                        "3/1",
                    ][..]
                }),
            ),
            3 => (
                "aspect-ratio",
                *rng.pick(if hostile {
                    &["1e39 / 1", "1 / 1e-39", "0.000001", "3e38", "1 / 0"][..]
                } else {
                    &["16 / 9", "1", "auto 4/3", "9/16", "auto", "0 / 1"][..]
                }),
            ),
            4 => (
                *rng.pick(&["flex-flow", "-webkit-flex-flow"]),
                *rng.pick(&[
                    "row wrap",
                    "column",
                    "wrap-reverse row-reverse",
                    "column nowrap",
                    "wrap",
                ]),
            ),
            _ => (
                *rng.pick(&["grid-template-rows", "grid-template-columns"]),
                "subgrid",
            ),
        };
        format!("{name}: {value}")
    }

    // ------------------------------------------------------- values ----

    fn length(&mut self) -> String {
        // Step 5a: math functions and viewport units. The unbounded pool
        // holds the hostile ones — division by zero, overflow, nesting past
        // the cap, huge viewport multiples.
        if self.calc_rng.chance(8) {
            if self.values == Values::Unbounded && self.calc_rng.chance(50) {
                let deep = format!("{}1px{}", "calc(".repeat(40), ")".repeat(40));
                return self
                    .calc_rng
                    .pick(&[
                        "calc(1px / 0)",
                        "calc(1e30px * 1e30)",
                        "calc(3e38px + 3e38px)",
                        "calc(100% * 1e9)",
                        "min(1e39px, 1e39%)",
                        "100000vw",
                        "clamp(1e30px, 1%, -1e30px)",
                        "calc(1px * 2px)",
                        deep.as_str(),
                    ])
                    .to_string();
            }
            return self
                .calc_rng
                .pick(&[
                    "calc(100% - 16px)",
                    "min(100% - 2rem, 300px)",
                    "clamp(10px, 50%, 200px)",
                    "calc(50vw - 10px)",
                    "max(1px, .5em)",
                    "10vh",
                    "calc((100% - 2 * 8px) / 3)",
                    "calc(10px + 2 * max(1em, 5%))",
                    "-webkit-calc(1% + 1px)",
                    "20dvh",
                    "5vmin",
                ])
                .to_string();
        }
        if self.values == Values::Unbounded && self.rng.chance(30) {
            return self
                .rng
                .pick(&[
                    "1e9px", "-1e9px", "1e30px", "3e38px", "1e39px", "-1e39px", "1000%", "1e30%",
                    "1e9em", "-60%", "-100%", "99999px", "20000px",
                ])
                .to_string();
        }
        match self.rng.below(12) {
            0 => "0".to_string(),
            1 => "auto".to_string(),
            2 => format!("-{}px", self.rng.range(1, 2000)),
            3 => format!("{}%", self.rng.range(0, 120)),
            // Small negative percentages only: nested `margin: -50%` legitimately
            // doubles the width per level (Chrome too) — that is unbounded.
            4 => format!("-{}%", self.rng.range(1, 5)),
            5 => format!("{}.{}em", self.rng.range(0, 3), self.rng.range(0, 9)),
            6 => format!("{}rem", self.rng.range(0, 4)),
            7 => self
                .rng
                .pick(&[
                    "min-content",
                    "max-content",
                    "fit-content",
                    "0.0001px",
                    "0px",
                    "-0px",
                ])
                .to_string(),
            // ≤ 1500px: a nowrap line of ~800 boxes each with six such edges
            // stays under the 1e7 verdict (20 000px moved to the unbounded pool).
            8 => format!("{}px", self.rng.range(1000, 1500)),
            _ => format!("{}px", self.rng.range(0, 400)),
        }
    }

    fn number(&mut self) -> String {
        if self.values == Values::Unbounded && self.rng.chance(30) {
            return self
                .rng
                .pick(&["1e30", "1e39", "-1e39", "3e38"])
                .to_string();
        }
        self.rng
            .pick(&["0", "1", "2", "0.5", "-1", "10", "1000"])
            .to_string()
    }

    fn font_size(&mut self) -> String {
        if self.values == Values::Unbounded && self.rng.chance(40) {
            return self
                .rng
                .pick(&["1000%", "1e9px", "1e39px", "20em", "-1e9px"])
                .to_string();
        }
        match self.rng.below(6) {
            0 => format!("{}px", self.rng.range(0, 64)),
            1 => format!("-{}px", self.rng.range(1, 20)),
            // Relative sizes never grow: `* { font-size: 110% }` compounds
            // over 40 levels, and every em edge with it.
            2 => format!("{}%", self.rng.range(50, 100)),
            3 => "1em".to_string(),
            4 => format!("0.{}em", self.rng.range(0, 9)),
            _ => self
                .rng
                .pick(&["0", "small", "larger", "smaller", "xx-large", "medium"])
                .to_string(),
        }
    }

    fn track(&mut self) -> String {
        // Step 5b: auto repeats, fit-content, line names, calc tracks —
        // from the separate stream like the calc lengths.
        if self.calc_rng.chance(12) {
            if self.values == Values::Unbounded && self.calc_rng.chance(50) {
                return self
                    .calc_rng
                    .pick(&[
                        "repeat(auto-fill, 0.0001px)",
                        "repeat(auto-fit, minmax(1e39px, 1fr))",
                        "repeat(auto-fill, 0px)",
                        "repeat(auto-fill, calc(1% - 1e9px))",
                        "fit-content(1e39px)",
                        "repeat(99999999, [a] 1px)",
                    ])
                    .to_string();
            }
            return self
                .calc_rng
                .pick(&[
                    "repeat(auto-fill, 100px)",
                    "repeat(auto-fit, minmax(50px, 1fr))",
                    "fit-content(150px)",
                    "fit-content(20%)",
                    "[a-start] 1fr [a-end]",
                    "calc(50% - 16px)",
                    "repeat(2, [x] minmax(0, 1fr) [y])",
                    "minmax(calc(10% + 1px), 1fr)",
                ])
                .to_string();
        }
        match self.rng.below(9) {
            0 => format!("{}fr", self.rng.range(0, 3)),
            1 => "auto".to_string(),
            2 => self.rng.pick(&["min-content", "max-content"]).to_string(),
            3 => format!("minmax({}, {})", self.length(), self.track_simple()),
            4 => {
                let count = if self.values == Values::Unbounded && self.rng.chance(30) {
                    "100000".to_string()
                } else {
                    self.rng.pick(&["0", "1", "3", "1000"]).to_string()
                };
                format!("repeat({count}, {})", self.track_simple())
            }
            5 => self
                .rng
                .pick(&[
                    "-1fr",
                    "-10px",
                    "fit-content(100px)",
                    "repeat(auto-fill, 50px)",
                ])
                .to_string(),
            _ => self.length(),
        }
    }

    fn track_simple(&mut self) -> String {
        match self.rng.below(3) {
            0 => format!("{}fr", self.rng.range(0, 3)),
            1 => "auto".to_string(),
            _ => self.length(),
        }
    }

    fn grid_line(&mut self) -> String {
        let one = |g: &mut Gen| -> String {
            if g.values == Values::Unbounded && g.rng.chance(20) {
                return g
                    .rng
                    .pick(&["2000000000", "span 1000000000", "-2000000000"])
                    .to_string();
            }
            match g.rng.below(6) {
                0 => "auto".to_string(),
                1 => format!("span {}", g.rng.range(0, 5)),
                2 => format!("-{}", g.rng.range(1, 5)),
                3 => g.rng.pick(&["a", "b", "c", "span a"]).to_string(),
                _ => g.rng.range(0, 6).to_string(),
            }
        };
        if self.rng.chance(50) {
            format!("{} / {}", one(self), one(self))
        } else {
            one(self)
        }
    }

    fn areas(&mut self) -> String {
        // Rows of inconsistent widths on purpose (area/track mismatch).
        let rows = self.rng.range(1, 4);
        let mut out = String::new();
        for _ in 0..rows {
            let cols = self.rng.range(0, 4);
            let names: Vec<&str> = (0..cols).map(|_| *self.rng.pick(AREA_NAMES)).collect();
            let _ = write!(out, "\"{}\" ", names.join(" "));
        }
        out.trim_end().to_string()
    }

    /// What the hit test and the painter's order read (step 1).
    fn hit_declaration(&mut self) -> String {
        let rng = &mut self.hit_rng;
        match rng.below(3) {
            0 => format!(
                "visibility: {}",
                rng.pick(&["visible", "hidden", "collapse", "VISIBLE"])
            ),
            1 => format!(
                "pointer-events: {}",
                rng.pick(&["auto", "none", "visiblePainted", "all", "NONE"])
            ),
            _ => format!(
                "z-index: {}",
                rng.pick(&["auto", "0", "1", "-1", "5", "-99999", "99999", "2147483647"])
            ),
        }
    }

    fn declaration(&mut self) -> String {
        const DISPLAY: &[&str] = &[
            "block",
            "inline",
            "inline-block",
            "flex",
            "inline-flex",
            "grid",
            "inline-grid",
            "table",
            "table-row",
            "table-cell",
            "table-row-group",
            "table-header-group",
            "list-item",
            "none",
            "contents",
            "flow-root",
        ];
        let (name, value): (&str, String) = match self.rng.below(32) {
            0..=3 => ("display", self.rng.pick(DISPLAY).to_string()),
            4 => (
                "position",
                self.rng
                    .pick(&["static", "relative", "absolute", "fixed", "sticky"])
                    .to_string(),
            ),
            5 => (
                *self.rng.pick(&["top", "left", "right", "bottom"]),
                self.length(),
            ),
            6 => (
                "float",
                self.rng.pick(&["left", "right", "none"]).to_string(),
            ),
            7 => (
                "clear",
                self.rng
                    .pick(&["left", "right", "both", "none"])
                    .to_string(),
            ),
            8 | 9 => (
                *self.rng.pick(&[
                    "width",
                    "height",
                    "min-width",
                    "max-width",
                    "min-height",
                    "max-height",
                ]),
                self.length(),
            ),
            10 | 11 => {
                let n = self.rng.range(1, 4);
                let parts: Vec<String> = (0..n).map(|_| self.length()).collect();
                (*self.rng.pick(&["margin", "padding"]), parts.join(" "))
            }
            12 => (
                *self.rng.pick(&[
                    "margin-top",
                    "margin-left",
                    "padding-right",
                    "padding-bottom",
                    "border-width",
                ]),
                self.length(),
            ),
            13 => match self.rng.below(4) {
                0 => ("border", format!("{} solid red", self.length())),
                1 => (
                    *self.rng.pick(&["border-top", "border-left"]),
                    format!(
                        "{} {}",
                        self.length(),
                        self.rng.pick(&["solid", "none", "dashed"])
                    ),
                ),
                2 => (
                    "border-style",
                    self.rng
                        .pick(&["none", "solid hidden", "hidden"])
                        .to_string(),
                ),
                _ => match self.rng.below(3) {
                    0 => ("inset", self.length()),
                    // Step 1c: define and use custom properties.
                    1 => (*self.rng.pick(&["--g", "--h"]), self.length()),
                    _ => (
                        *self
                            .rng
                            .pick(&["width", "margin", "padding-left", "height"]),
                        format!("var(--g, {})", self.length()),
                    ),
                },
            },
            14 => (
                "box-sizing",
                self.rng.pick(&["border-box", "content-box"]).to_string(),
            ),
            15 => {
                let flex = match self.rng.below(4) {
                    0 => self.number(),
                    1 => format!("{} {} {}", self.number(), self.number(), self.length()),
                    2 => self
                        .rng
                        .pick(&["none", "auto", "1 1 0%", "0 0 auto", "1 1 0", "1", "auto 2"])
                        .to_string(),
                    _ => format!("{} {}", self.number(), self.length()),
                };
                ("flex", flex)
            }
            16 => (*self.rng.pick(&["flex-grow", "flex-shrink"]), self.number()),
            17 => ("flex-basis", self.length()),
            18 => (
                *self.rng.pick(&["flex-direction", "flex-wrap"]),
                self.rng
                    .pick(&[
                        "row",
                        "column",
                        "row-reverse",
                        "column-reverse",
                        "wrap",
                        "nowrap",
                        "wrap-reverse",
                    ])
                    .to_string(),
            ),
            19 => (
                *self.rng.pick(&[
                    "justify-content",
                    "align-items",
                    "align-self",
                    "align-content",
                ]),
                self.rng
                    .pick(&[
                        "center",
                        "stretch",
                        "flex-start",
                        "flex-end",
                        "space-between",
                        "baseline",
                        "start",
                    ])
                    .to_string(),
            ),
            20 => (
                *self.rng.pick(&["gap", "row-gap", "column-gap"]),
                self.length(),
            ),
            21 | 22 => {
                let n = self.rng.range(0, 6);
                let tracks: Vec<String> = (0..n).map(|_| self.track()).collect();
                let value = if tracks.is_empty() {
                    "none".to_string()
                } else {
                    tracks.join(" ")
                };
                (
                    *self
                        .rng
                        .pick(&["grid-template-columns", "grid-template-rows"]),
                    value,
                )
            }
            23 if self.rng.chance(50) => ("grid-template-areas", self.areas()),
            // The `grid-template` shorthand: `<rows> / <columns>` or the
            // areas form with optional row sizes.
            23 => {
                let value = if self.rng.chance(50) {
                    let rows: Vec<String> =
                        (0..self.rng.range(1, 4)).map(|_| self.track()).collect();
                    let cols: Vec<String> =
                        (0..self.rng.range(1, 4)).map(|_| self.track()).collect();
                    format!("{} / {}", rows.join(" "), cols.join(" "))
                } else {
                    let mut value = String::new();
                    for _ in 0..self.rng.range(1, 4) {
                        let cols = self.rng.range(0, 4);
                        let names: Vec<&str> =
                            (0..cols).map(|_| *self.rng.pick(AREA_NAMES)).collect();
                        let _ = write!(value, "\"{}\" ", names.join(" "));
                        if self.rng.chance(50) {
                            value.push_str(&self.track());
                            value.push(' ');
                        }
                    }
                    if self.rng.chance(50) {
                        let _ = write!(value, "/ {} {}", self.track(), self.track());
                    }
                    value.trim_end().to_string()
                };
                ("grid-template", value)
            }
            24 => (
                *self.rng.pick(&["grid-column", "grid-row"]),
                self.grid_line(),
            ),
            25 => (
                "grid-area",
                self.rng
                    .pick(&["a", "b", "c", "1 / 2 / 3 / 4", "auto"])
                    .to_string(),
            ),
            26 => (
                "grid-auto-flow",
                self.rng
                    .pick(&["row", "column", "dense", "column dense"])
                    .to_string(),
            ),
            // Step 3: clip shapes — nested overflow boxes come from the
            // tree itself; `clip`/`clip-path` (zero-area, partial, `auto`
            // edges, huge) and transforms the clip table maps or skips.
            27 => match self.rng.below(5) {
                0 | 1 => (
                    *self.rng.pick(&["overflow", "overflow-x", "overflow-y"]),
                    self.rng
                        .pick(&["visible", "hidden", "scroll", "auto", "clip"])
                        .to_string(),
                ),
                2 => (
                    "clip",
                    self.rng
                        .pick(&[
                            "rect(0 0 0 0)",
                            "rect(1px, auto, 1px, auto)",
                            "rect(0, 5px, 5px, 0)",
                            "rect(-10px, 1e9px, 2px, auto)",
                            "rect(5px, 1px, 1px, 5px)",
                            "auto",
                        ])
                        .to_string(),
                ),
                3 => (
                    "clip-path",
                    self.rng
                        .pick(&[
                            "inset(50%)",
                            "inset(10%)",
                            "inset(2px 1e9px)",
                            "inset(-5px)",
                            "inset(0 1px round 1px)",
                            "none",
                        ])
                        .to_string(),
                ),
                _ => (
                    "transform",
                    self.rng
                        .pick(&[
                            "translateX(-50px)",
                            "translate(10px, 5px) scale(0.5)",
                            "scale(2)",
                            "scale(-1, 1)",
                            "scale(0)",
                            "rotate(10deg)",
                            "translate(50%, -50%)",
                        ])
                        .to_string(),
                ),
            },
            28 => (
                "white-space",
                self.rng
                    .pick(&[
                        "normal",
                        "nowrap",
                        "pre",
                        "pre-wrap",
                        "pre-line",
                        "break-spaces",
                    ])
                    .to_string(),
            ),
            29 => {
                let value = match self.rng.below(3) {
                    0 => self.number(),
                    1 => self.length(),
                    _ => "normal".to_string(),
                };
                ("line-height", value)
            }
            30 => ("font-size", self.font_size()),
            _ => (
                "text-align",
                self.rng
                    .pick(&["left", "right", "center", "justify"])
                    .to_string(),
            ),
        };
        format!("{name}: {value}")
    }
}

// ------------------------------------------------------------ running ----

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Panic,
    NonFinite,
    TooWide,
    Slow,
    /// The rule-indexed cascade styled differently from the flat one
    /// (every selector tried on every node — follow-up F4).
    IndexMismatch,
    /// The hit test stopped on a box it must pass through, or its path
    /// didn't lead back to the box it named (compat round 4 step 1).
    HitMismatch,
}

#[derive(Clone, Debug)]
struct Failure {
    kind: Kind,
    detail: String,
}

thread_local! {
    /// Where the last panic on this thread happened — filled by the quiet
    /// panic hook so a failure report can name the panicking line.
    static PANIC_AT: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Set while a fuzz case runs: its panics are expected findings, caught
    /// and reported (shrink steps would otherwise print hundreds).
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Wrap the default panic hook: inside [`quietly`] only record the
/// location; everywhere else (a test's own assertion) print as usual.
fn install_quiet_panic_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let default_hook = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if QUIET.with(std::cell::Cell::get) {
                let at = info
                    .location()
                    .map(|l| format!("{}:{}", l.file(), l.line()))
                    .unwrap_or_default();
                PANIC_AT.with(|slot| *slot.borrow_mut() = Some(at));
            } else {
                default_hook(info);
            }
        }));
    });
}

/// `catch_unwind` with this thread's panics kept quiet.
fn quietly<R>(f: impl FnOnce() -> R) -> std::thread::Result<R> {
    install_quiet_panic_hook();
    QUIET.with(|q| q.set(true));
    let result = panic::catch_unwind(AssertUnwindSafe(f));
    QUIET.with(|q| q.set(false));
    result
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    let message = if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic>".to_string()
    };
    let at = PANIC_AT
        .with(|slot| slot.borrow_mut().take())
        .unwrap_or_default();
    format!("{message} at {at}")
}

/// The pipeline the 0.3 spec names, exactly as `BrowserState` runs it per
/// frame (minus the network).
fn run_pipeline(html_src: &str, css_src: &str) -> view::DocumentView {
    let document = html::parse(html_src).expect("html5ever never fails");
    let stylesheet = css::parse(css_src).expect("css::parse recovers");
    view::build_document_view(
        &document,
        &[stylesheet],
        800,
        600,
        None,
        &HashMap::new(),
        style::InteractionState::default(),
    )
    .expect("a parsed document always has a root")
}

const MAX_WIDTH: f32 = 1e7;

/// Whether the rule index changes nothing: the styled tree with the
/// sheet's real index equals the one with every selector tried everywhere.
fn index_matches_flat(
    document: &mb_dom::dom::Document,
    sheet: &css::Stylesheet,
    css_src: &str,
) -> bool {
    let Some(&root) = document.roots().last() else {
        return true;
    };
    let flat = sheet.clone().with_flat_index();
    let media = css::media::MediaContext::default();
    let same = |state: style::InteractionState<'_>| {
        style::style_tree_with_state(document, root, std::slice::from_ref(sheet), state, &media)
            == style::style_tree_with_state(
                document,
                root,
                std::slice::from_ref(&flat),
                state,
                &media,
            )
    };
    // Step 4b: with focus too (`:focus-within` walks the ancestors of the
    // focused node, `:focus-visible` reads the keyboard flag) — only when
    // the sheet can tell the difference, to keep the fuzzer fast.
    let path = [0, 0, 0];
    let focused = style::InteractionState {
        focus: Some(&path),
        focus_visible: true,
        ..Default::default()
    };
    same(style::InteractionState::default()) && (!css_src.contains(":focus") || same(focused))
}

fn index_mismatch(css_src: &str) -> Failure {
    Failure {
        kind: Kind::IndexMismatch,
        detail: format!("indexed cascade differs from the flat one — css: {css_src:?}"),
    }
}

/// Judge one case on the current thread: panic, then layout invariants.
fn judge(case: &Case) -> Result<(), Failure> {
    let html_src = case.html();
    let css_src = case.css();
    let outcome = quietly(|| run_pipeline(&html_src, &css_src));
    let view = match outcome {
        Ok(view) => view,
        Err(payload) => {
            return Err(Failure {
                kind: Kind::Panic,
                detail: panic_message(payload.as_ref()),
            });
        }
    };
    let check_width = !case.has_unbounded_values();
    check_box(&view.layout_root, check_width, &mut Vec::new())?;
    check_commands(&view.commands)?;
    check_hits(&view)?;
    check_scrolled(&view, &format!("{html_src}{css_src}"))?;
    // Step 3: the scissor paths (byte-loop clamps, cropped scratch
    // pixmaps) see every generated clip shape. A small surface keeps it
    // cheap; scaling down keeps most of the page on it.
    if let Err(payload) = quietly(|| {
        let scaled = render::scale_display_list(&view.commands, 0.25);
        render::rasterize(&scaled, 200, 160)
    }) {
        return Err(Failure {
            kind: Kind::Panic,
            detail: format!("raster: {}", panic_message(payload.as_ref())),
        });
    }
    let same = quietly(|| {
        let document = html::parse(&html_src).expect("html5ever never fails");
        let sheet = css::parse(&css_src).expect("css::parse recovers");
        index_matches_flat(&document, &sheet, &css_src)
    });
    match same {
        Ok(true) => Ok(()),
        Ok(false) => Err(index_mismatch(&css_src)),
        Err(payload) => Err(Failure {
            kind: Kind::Panic,
            detail: panic_message(payload.as_ref()),
        }),
    }
}

fn box_tag(layout_box: &LayoutBox) -> String {
    match &layout_box.box_type {
        layout::BoxType::BlockNode(s)
        | layout::BoxType::FlexNode(s)
        | layout::BoxType::GridNode(s)
        | layout::BoxType::TableNode(s) => match &s.node_type {
            mb_dom::dom::NodeType::Element(el) => el.tag_name.clone(),
            mb_dom::dom::NodeType::Text(_) => "#text".to_string(),
        },
        layout::BoxType::AnonymousBlock => "#anon".to_string(),
    }
}

fn check_box(
    layout_box: &LayoutBox,
    check_width: bool,
    path: &mut Vec<String>,
) -> Result<(), Failure> {
    let d = &layout_box.dimensions;
    let numbers = [
        ("x", d.content.x),
        ("y", d.content.y),
        ("width", d.content.width),
        ("height", d.content.height),
        ("padding-left", d.padding.left),
        ("padding-right", d.padding.right),
        ("padding-top", d.padding.top),
        ("padding-bottom", d.padding.bottom),
        ("border-left", d.border.left),
        ("border-right", d.border.right),
        ("border-top", d.border.top),
        ("border-bottom", d.border.bottom),
        ("margin-left", d.margin.left),
        ("margin-right", d.margin.right),
        ("margin-top", d.margin.top),
        ("margin-bottom", d.margin.bottom),
    ];
    path.push(box_tag(layout_box));
    for (name, value) in numbers {
        if !value.is_finite() {
            return Err(Failure {
                kind: Kind::NonFinite,
                detail: format!("{name} = {value} on {}", path.join(" > ")),
            });
        }
    }
    let border_box =
        d.content.width + d.padding.left + d.padding.right + d.border.left + d.border.right;
    if check_width && border_box.abs() > MAX_WIDTH {
        return Err(Failure {
            kind: Kind::TooWide,
            detail: format!("border-box width {border_box} on {}", path.join(" > ")),
        });
    }
    for child in &layout_box.children {
        check_box(child, check_width, path)?;
    }
    path.pop();
    Ok(())
}

/// Step 1: at a grid of points the hit test (paint order, 1b-z) never stops
/// on a box it must pass through — `visibility: hidden`, `pointer-events:
/// none`, inert — and its path leads back to the box it named.
fn check_hits(view: &view::DocumentView) -> Result<(), Failure> {
    check_hits_with(view, &view::ScrollState::default())
}

/// Round 5 1c: element scrolling. Every scroll container gets a random
/// offset in its range from a stream of its own (seeded by the case text,
/// so the generator's streams and shrinking are untouched), then the hit
/// test is judged again under it and the scrolled display list checked.
/// Also: nothing scrolled, the paint walk's clip pieces meet to the clip
/// table's clip for every box in a container (what lets the hit test use
/// the table while nothing is scrolled).
///
/// Round 5 4b: pins. The page gets a random scroll too (fixed boxes move
/// against it), and the pieces check covers pinned boxes while no pin
/// moves at rest (a sticky pushed by its inset at rest moves its boxes
/// off the clip table's positions — the table is the unscrolled layout).
fn check_scrolled(view: &view::DocumentView, text: &str) -> Result<(), Failure> {
    if view.scrolls.is_empty() && !view.scrolls.has_pins() {
        return Ok(());
    }
    let zero = view::ScrollState::default().with_page(0.0, Some((800.0, 600.0)));
    let pins_rest = view
        .scrolls
        .pins()
        .all(|(id, _)| zero.pin_shift(&view.scrolls, id) == (0.0, 0.0));
    let mut stack = vec![&view.layout_root];
    while let Some(b) = stack.pop() {
        let node = match &b.box_type {
            layout::BoxType::BlockNode(n)
            | layout::BoxType::FlexNode(n)
            | layout::BoxType::GridNode(n)
            | layout::BoxType::TableNode(n) => Some(n),
            layout::BoxType::AnonymousBlock => None,
        };
        if let Some(node) = node
            && match view.scrolls.frame(layout::BoxKey::of(node)) {
                Some(_) => pins_rest,
                None => view.scrolls.member(layout::BoxKey::of(node)).is_some(),
            }
        {
            // Keyed per box: a generated box has its own clip (4a).
            let key = layout::BoxKey::of(node);
            let table = view.clips.clip_of(key);
            let pieces = zero.clip_from_pieces(&view.scrolls, &view.clips, key);
            let hidden =
                |c: Option<layout::Rect>| c.is_some_and(|c| c.width <= 0.0 || c.height <= 0.0);
            if table != pieces && !(hidden(table) && hidden(pieces)) {
                return Err(Failure {
                    kind: Kind::HitMismatch,
                    detail: format!(
                        "scroll clip pieces {pieces:?} differ from the clip table {table:?}"
                    ),
                });
            }
        }
        stack.extend(b.children.iter());
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    let mut rng = Rng::new(hash ^ 0x0005_C201_1ED0);
    let mut ids: Vec<_> = view.scrolls.containers().map(|(id, _)| id).collect();
    ids.sort();
    let mut state = view::ScrollState::default();
    for id in ids {
        let Some(b) = view.scrolls.scroll_box(id) else {
            continue;
        };
        let pick = |rng: &mut Rng, max: f32| {
            if max <= 0.0 || !max.is_finite() {
                0.0
            } else {
                (rng.below(1001) as f32 / 1000.0) * max
            }
        };
        let x = pick(&mut rng, b.max_scroll_x());
        let y = pick(&mut rng, b.max_scroll_y());
        state.set(&view.scrolls, id, (x, y));
    }
    // The page's scroll (its range is the document's height less a
    // viewport's), drawn after the containers' so their draws are as
    // before.
    let page = if view.scrolls.has_pins() {
        let max = (view.document_height - 600.0).max(0.0);
        if max.is_finite() {
            (rng.below(1001) as f32 / 1000.0) * max
        } else {
            0.0
        }
    } else {
        0.0
    };
    let state = state.with_page(page, Some((800.0, 600.0)));
    let scrolled = match quietly(|| view::apply_scroll(&view.commands, &state, &view.scrolls)) {
        Ok(commands) => commands,
        Err(payload) => {
            return Err(Failure {
                kind: Kind::Panic,
                detail: format!("apply_scroll: {}", panic_message(payload.as_ref())),
            });
        }
    };
    check_commands(&scrolled)?;
    check_hits_with(view, &state)
}

fn check_hits_with(view: &view::DocumentView, state: &view::ScrollState) -> Result<(), Failure> {
    for gx in 0..6 {
        for gy in 0..5 {
            let point = (gx as f32 * 150.0 + 7.0, gy as f32 * 140.0 + 9.0);
            let input = mb_render::input::WindowInput {
                mouse_position: Some((point.0, point.1 + mb_render::chrome::CHROME_HEIGHT)),
                ..Default::default()
            };
            let hit = quietly(|| {
                view::compute_hovered_hit_scrolled(
                    &input,
                    &view.layout_root,
                    &view.clips,
                    &view.scrolls,
                    state,
                    state.page(),
                )
            });
            let hit = match hit {
                Ok(hit) => hit,
                Err(payload) => {
                    return Err(Failure {
                        kind: Kind::Panic,
                        detail: format!("hit test: {}", panic_message(payload.as_ref())),
                    });
                }
            };
            let Some(hit) = hit else {
                continue;
            };
            let mut layout_box = &view.layout_root;
            for &i in &hit.path {
                match layout_box.children.get(i) {
                    Some(child) => layout_box = child,
                    None => {
                        return Err(Failure {
                            kind: Kind::HitMismatch,
                            detail: format!("hit-path {:?} at {point:?} leads nowhere", hit.path),
                        });
                    }
                }
            }
            let node = match &layout_box.box_type {
                layout::BoxType::BlockNode(n)
                | layout::BoxType::FlexNode(n)
                | layout::BoxType::GridNode(n)
                | layout::BoxType::TableNode(n) => Some(n),
                layout::BoxType::AnonymousBlock => None,
            };
            if node.map(|n| n.node_id) != hit.node_id {
                return Err(Failure {
                    kind: Kind::HitMismatch,
                    detail: format!("hit-path {:?} at {point:?} names another box", hit.path),
                });
            }
            if let Some(n) = node
                && (n.visibility_hidden() || n.pointer_events_none() || n.inert())
            {
                return Err(Failure {
                    kind: Kind::HitMismatch,
                    detail: format!(
                        "hit-through-box at {point:?} stopped on <{}>",
                        box_tag(layout_box)
                    ),
                });
            }
        }
    }
    Ok(())
}

fn check_commands(commands: &[DisplayCommand]) -> Result<(), Failure> {
    for command in commands {
        let rect = match command {
            DisplayCommand::SolidRect(_, r) | DisplayCommand::RoundedRect(_, r, _) => Some(*r),
            DisplayCommand::Gradient(g) => Some(g.rect),
            DisplayCommand::BoxShadow(s) => Some(s.rect),
            DisplayCommand::RoundedBorder(b) => {
                let r = &b.radii;
                if !b
                    .widths
                    .iter()
                    .chain([r.tl, r.tr, r.br, r.bl].iter())
                    .all(|v| v.is_finite())
                {
                    return Err(Failure {
                        kind: Kind::NonFinite,
                        detail: format!("rounded border with non-finite widths/radii: {b:?}"),
                    });
                }
                Some(b.rect)
            }
            DisplayCommand::Text(t) => Some(layout::Rect {
                x: t.x,
                y: t.y,
                width: t.font_size,
                height: t.wrap_width.unwrap_or(0.0),
            }),
            DisplayCommand::Image(i) => Some(layout::Rect {
                x: i.x,
                y: i.y,
                width: i.width,
                height: i.height,
            }),
            DisplayCommand::TransformGroup(_, inner) => {
                check_commands(inner)?;
                None
            }
            // Step 3: a clip group is never empty nor zero-area (a hidden
            // box emits nothing), and its rect is finite like any geometry.
            DisplayCommand::ClipGroup(clip, inner) => {
                if inner.is_empty() || clip.width <= 0.0 || clip.height <= 0.0 {
                    return Err(Failure {
                        kind: Kind::NonFinite,
                        detail: format!(
                            "clip group {clip:?} with {} commands (empty or zero-area)",
                            inner.len()
                        ),
                    });
                }
                check_commands(inner)?;
                Some(*clip)
            }
            // Round 5 1c / 4b: a scroll or pin group is never empty either.
            DisplayCommand::ScrollGroup(_, inner) | DisplayCommand::PinGroup(_, inner) => {
                if inner.is_empty() {
                    return Err(Failure {
                        kind: Kind::NonFinite,
                        detail: "empty scroll or pin group".into(),
                    });
                }
                check_commands(inner)?;
                None
            }
        };
        if let Some(r) = rect
            && !(r.x.is_finite() && r.y.is_finite() && r.width.is_finite() && r.height.is_finite())
        {
            return Err(Failure {
                kind: Kind::NonFinite,
                detail: format!("paint command with non-finite geometry: {r:?}"),
            });
        }
    }
    Ok(())
}

/// Run one case on a fresh thread so a runaway case can be abandoned after
/// `cap` instead of hanging the test binary. The thread is leaked on a
/// timeout; the test then fails, which ends the process.
fn judge_with_cap(case: &Case, cap: Duration) -> (Result<(), Failure>, Duration) {
    let (tx, rx) = mpsc::channel();
    let owned = case.clone();
    let started = Instant::now();
    std::thread::Builder::new()
        .name("fuzz-case".into())
        .spawn(move || {
            let _ = tx.send(judge(&owned));
        })
        .expect("spawn fuzz thread");
    match rx.recv_timeout(cap) {
        Ok(result) => (result, started.elapsed()),
        Err(_) => (
            Err(Failure {
                kind: Kind::Slow,
                detail: format!("no result within {cap:?} (runaway?)"),
            }),
            started.elapsed(),
        ),
    }
}

/// Judge with the per-case caps of the mode: `hard` abandons the case,
/// `slow` (long mode only) fails a case that finished but took too long.
fn judge_timed(
    case: &Case,
    hard: Duration,
    slow: Option<Duration>,
) -> (Result<(), Failure>, Duration) {
    let (result, took) = judge_with_cap(case, hard);
    if result.is_ok()
        && let Some(limit) = slow
        && took > limit
    {
        return (
            Err(Failure {
                kind: Kind::Slow,
                detail: format!("took {took:?} (> {limit:?})"),
            }),
            took,
        );
    }
    (result, took)
}

// ----------------------------------------------------------- shrinking ----

/// Every case one step smaller than `case`: one node removed, one node
/// replaced by its children (unwrapping), one inline declaration, one rule
/// or one rule declaration removed. Order = biggest cuts first.
fn smaller_variants(case: &Case) -> Vec<Case> {
    let mut out = Vec::new();
    for i in 0..case.rules.len() {
        let mut c = case.clone();
        c.rules.remove(i);
        out.push(c);
    }
    let paths = node_paths(&case.body);
    for path in &paths {
        let mut c = case.clone();
        remove_at(&mut c.body, path);
        out.push(c);
    }
    for path in &paths {
        let mut c = case.clone();
        if unwrap_at(&mut c.body, path) {
            out.push(c);
        }
    }
    for (ri, rule) in case.rules.iter().enumerate() {
        for di in 0..rule.decls.len() {
            let mut c = case.clone();
            c.rules[ri].decls.remove(di);
            if c.rules[ri].decls.is_empty() {
                c.rules.remove(ri);
            }
            out.push(c);
        }
    }
    for path in &paths {
        let count = element_at(&case.body, path).map_or(0, |el| el.style.len() + el.attrs.len());
        for k in 0..count {
            let mut c = case.clone();
            if let Some(el) = element_at_mut(&mut c.body, path) {
                if k < el.style.len() {
                    el.style.remove(k);
                } else {
                    el.attrs.remove(k - el.style.len());
                }
            }
            out.push(c);
        }
    }
    for path in &paths {
        // Shorten text nodes (halve them).
        if let Some(Node::Text(t)) = node_at(&case.body, path)
            && t.chars().count() > 1
        {
            let mut c = case.clone();
            if let Some(Node::Text(t)) = node_at_mut(&mut c.body, path) {
                let half = t.chars().count() / 2;
                *t = t.chars().take(half).collect();
            }
            out.push(c);
        }
    }
    out
}

fn node_paths(nodes: &[Node]) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    fn walk(nodes: &[Node], prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        for (i, node) in nodes.iter().enumerate() {
            prefix.push(i);
            out.push(prefix.clone());
            if let Node::Element(el) = node {
                walk(&el.children, prefix, out);
            }
            prefix.pop();
        }
    }
    walk(nodes, &mut Vec::new(), &mut out);
    out
}

fn node_at<'a>(nodes: &'a [Node], path: &[usize]) -> Option<&'a Node> {
    let (first, rest) = path.split_first()?;
    let node = nodes.get(*first)?;
    if rest.is_empty() {
        return Some(node);
    }
    match node {
        Node::Element(el) => node_at(&el.children, rest),
        Node::Text(_) => None,
    }
}

fn node_at_mut<'a>(nodes: &'a mut [Node], path: &[usize]) -> Option<&'a mut Node> {
    let (first, rest) = path.split_first()?;
    let node = nodes.get_mut(*first)?;
    if rest.is_empty() {
        return Some(node);
    }
    match node {
        Node::Element(el) => node_at_mut(&mut el.children, rest),
        Node::Text(_) => None,
    }
}

fn element_at<'a>(nodes: &'a [Node], path: &[usize]) -> Option<&'a Element> {
    match node_at(nodes, path)? {
        Node::Element(el) => Some(el),
        Node::Text(_) => None,
    }
}

fn element_at_mut<'a>(nodes: &'a mut [Node], path: &[usize]) -> Option<&'a mut Element> {
    match node_at_mut(nodes, path)? {
        Node::Element(el) => Some(el),
        Node::Text(_) => None,
    }
}

fn siblings_mut<'a>(nodes: &'a mut Vec<Node>, parent: &[usize]) -> Option<&'a mut Vec<Node>> {
    if parent.is_empty() {
        return Some(nodes);
    }
    match node_at_mut(nodes, parent)? {
        Node::Element(el) => Some(&mut el.children),
        Node::Text(_) => None,
    }
}

fn remove_at(nodes: &mut Vec<Node>, path: &[usize]) {
    let (last, parent) = path.split_last().expect("non-empty path");
    if let Some(list) = siblings_mut(nodes, parent)
        && *last < list.len()
    {
        list.remove(*last);
    }
}

/// Replace the element at `path` by its children. False for text / leaves.
fn unwrap_at(nodes: &mut Vec<Node>, path: &[usize]) -> bool {
    let (last, parent) = path.split_last().expect("non-empty path");
    let Some(list) = siblings_mut(nodes, parent) else {
        return false;
    };
    match list.get(*last) {
        Some(Node::Element(el)) if !el.children.is_empty() => {}
        _ => return false,
    }
    let Node::Element(el) = list.remove(*last) else {
        unreachable!("checked above");
    };
    for (offset, child) in el.children.into_iter().enumerate() {
        list.insert(*last + offset, child);
    }
    true
}

/// Greedy delta-debugging: take the first smaller variant that still fails
/// with the same kind, repeat until no variant does (or the step budget).
fn shrink(case: &Case, kind: &Kind, hard: Duration, slow: Option<Duration>) -> (Case, Failure) {
    let mut current = case.clone();
    let mut failure = judge_timed(&current, hard, slow)
        .0
        .expect_err("shrink starts from a failing case");
    let mut steps = 0;
    'outer: while steps < 20_000 {
        for candidate in smaller_variants(&current) {
            steps += 1;
            if let Err(f) = judge_timed(&candidate, hard, slow).0
                && f.kind == *kind
            {
                current = candidate;
                failure = f;
                continue 'outer;
            }
        }
        break;
    }
    (current, failure)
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

// ------------------------------------------------- CSS token fuzzing ----

/// Token soup for the CSS parsers: unbalanced brackets, odd units, huge and
/// non-finite numbers, `!important` in every position, unterminated strings
/// and comments, escapes, non-ASCII.
const CSS_TOKENS: &[&str] = &[
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    ";",
    ":",
    ",",
    "!",
    "!important",
    "! important",
    "!IMPORTANT",
    "/",
    "*",
    "+",
    ">",
    "~",
    "|",
    "#",
    ".",
    "&",
    "%",
    "@media",
    "@media screen and (min-width: 1px)",
    "@font-face",
    "@import",
    "@supports",
    "@layer",
    "@keyframes",
    "@",
    "url(",
    "url(\"a\")",
    "url(x",
    "\"",
    "'",
    "\"unterminated",
    "'é",
    "/*",
    "*/",
    "<!--",
    "-->",
    "\\",
    "\\66 oo",
    "\\0",
    "\\fffffff",
    "-",
    "--x",
    "--",
    "var(--x)",
    "var(",
    "calc(",
    "calc(1px + )",
    "min(",
    "max(1px,",
    "clamp(",
    "-webkit-calc(",
    "calc(1px / 0)",
    "calc(1px * 2px)",
    "calc(100%-1px)",
    "calc(((((1px)))))",
    "min(100% - 2rem, 1200px)",
    "clamp(1rem, 2.5vw, 2rem)",
    "calc(var(--x) * -1)",
    "1vw",
    "100dvh",
    "1e39vmax",
    "rgb(",
    "rgba(1,2,3,4,5)",
    "hsl(",
    "#fff",
    "#é1",
    "#한글",
    "#12345678",
    "#",
    "repeat(",
    "repeat(0,",
    "repeat(99999999, 1px)",
    "repeat(auto-fill,",
    "repeat(auto-fit, minmax(1px, 1fr))",
    "repeat(auto-fill, 0px)",
    "fit-content(",
    "fit-content(1px)",
    "[a]",
    "[a-start b]",
    "grid-area: a",
    "minmax(",
    "span",
    "fr",
    "1fr",
    "0",
    "-0",
    "1",
    "-1",
    "0.5",
    ".5e",
    "1e",
    "1e39",
    "-1e39",
    "1e-999",
    "3.4e38",
    "99999999999999999999",
    "NaN",
    "inf",
    "1px",
    "-1px",
    "1em",
    "1qq",
    "1\\px",
    "1%",
    "1e39%",
    "100vw",
    "1dppx",
    "+-1",
    "1.2.3",
    "a",
    "div",
    "*",
    "*|*",
    "|a",
    "a|",
    "::before",
    "::after",
    ":before",
    "::-webkit-",
    "::-webkit-scrollbar-thumb",
    "::placeholder",
    ":is(a,",
    ":where(",
    ":where(:is(",
    ":checked",
    ":lang(",
    ":lang(en",
    ":lang(\"\")",
    ":dir(",
    ":dir(rtl)",
    ":target",
    ":popover-open",
    ":placeholder-shown",
    ":indeterminate",
    ":disabled",
    ":enabled",
    ":focus-visible",
    ":focus-within",
    ":hover",
    ":not(",
    ":not(a)",
    ":nth-child(2n+1)",
    ":nth-child(",
    ":is(",
    ":has(",
    "[a=",
    "[a=\"b\"]",
    "[a~",
    "a > > b",
    "display",
    "width",
    "margin",
    "padding",
    "flex",
    "grid-template-columns",
    "grid-template-areas",
    "grid-row",
    "background",
    "border-radius",
    "box-shadow",
    "transform",
    "rotate(",
    "matrix(1,2,3,4,5,6)",
    "translate(1e39px)",
    "scale(",
    "linear-gradient(",
    "radial-gradient(red,",
    "inset",
    "solid",
    "none",
    "auto",
    "inherit",
    "\"a b\" \"c\"",
    "\"\"",
    "\".\"",
    "안녕",
    "😀",
    "\u{0}",
    "\u{feff}",
    "\u{fffd}",
    " ",
    "  ",
    "\n",
    "\t",
];

/// Property names whose values go through a dedicated parser — the token
/// soup is aimed at them half the time.
const CSS_DEDICATED: &[&str] = &[
    "background",
    "background-position",
    "border-radius",
    "box-shadow",
    "text-shadow",
    "transform",
    "flex",
    "margin",
    "padding",
    "grid-template-columns",
    "grid-template-rows",
    "grid-template-areas",
    "grid-template",
    "grid-column",
    "grid-row",
    "font-size",
    "width",
    "color",
    "background-color",
    "line-height",
    "border",
    "font",
    "gap",
    // Follow-up F2: Chrome `-webkit-` aliases.
    "-webkit-transform",
    "-webkit-box-shadow",
    "-webkit-flex",
    // Follow-up F1: logical properties.
    "inline-size",
    "margin-inline",
    "padding-block",
    "inset-inline",
    "border-inline",
    "border-block-color",
    // Step 1b value parsers.
    "border-top",
    "border-width",
    "border-style",
    "border-color",
    "font-family",
    "background-size",
    "clip",
    "clip-path",
    "inset",
    "transition",
    "animation",
    "all",
    // Step 1c: custom properties and `var()` (cycles, doubling chains,
    // shorthands and functions around a reference).
    "--a",
    "--b",
    "padding",
]; // (padding twice: weights var() inside a shorthand)

/// Pieces of `@media` preludes: real features, values, range operators,
/// `calc`, logic words, and the token soup's breakage.
const MEDIA_TOKENS: &[&str] = &[
    "screen",
    "print",
    "all",
    "not",
    "only",
    "and",
    "or",
    ",",
    "(",
    ")",
    "(min-width: 768px)",
    "(max-width:1e39px)",
    "(width >= 1px)",
    "(1px < width <= 2e9px)",
    "(width<calc(48rem - .02px))",
    "(width < calc(1px + ))",
    "calc(",
    "(prefers-color-scheme: dark)",
    "(hover)",
    "(orientation: portrait)",
    "(aspect-ratio: 0/0)",
    "(min-aspect-ratio: 16/9)",
    "(-webkit-min-device-pixel-ratio: 2)",
    "(min-resolution: 1e39dpi)",
    "(color)",
    "(frobnicate)",
    "(--custom)",
    "(min-width: -1px)",
    "(height: 0)",
    "(width: 50vmin)",
    "<",
    "<=",
    ">",
    "=",
    "1px",
    "1e39px",
    "NaN",
    "width",
    ":",
    "{",
    "}",
    ";",
    "\"",
    "/*",
    "\\",
    "안녕",
];

/// An `@media` prelude: a few media tokens, sometimes very deep `(((…`.
fn media_prelude(rng: &mut Rng) -> String {
    let mut out = String::new();
    if rng.chance(5) {
        let depth = rng.range(30, 400);
        out.push_str(&"(".repeat(depth));
        out.push_str("min-width: 1px");
        out.push_str(&")".repeat(rng.range(0, depth + 1)));
        return out;
    }
    for _ in 0..rng.range(0, 7) {
        out.push_str(rng.pick_str(MEDIA_TOKENS));
        if rng.chance(70) {
            out.push(' ');
        }
    }
    out
}

/// `@layer` preludes: names, dotted names, lists, anonymous, and the
/// invalid forms (space-separated, dangling dots, digits, CSS-wide words).
const LAYER_PRELUDES: &[&str] = &[
    "",
    "a",
    "b",
    "base",
    "a.b",
    "a.b.c",
    "a, b",
    "reset, base, a.b",
    "b, a",
    "a b",
    "a.",
    ".a",
    "a..b",
    "1x",
    "inherit",
    "a,",
    "(a)",
    "안녕",
    "{",
];

/// Pieces of `@supports` conditions: declarations (known, unknown,
/// unrendered, fallback values, custom), `selector()`, logic words, odd
/// functions, and breakage.
const SUPPORTS_TOKENS: &[&str] = &[
    "(display: grid)",
    "(display:flexbox)",
    "(position: sticky)",
    "(--x: 0)",
    "(width: 100vw)",
    "(color: var(--x))",
    "(-webkit-mask-image: none)",
    "(frobnicate: 1)",
    "(colour)",
    "selector(:is(a, :foo))",
    "selector(div > p)",
    "selector(",
    "font-tech(color-COLRv1)",
    "not",
    "and",
    "or",
    "(",
    ")",
    ":",
    "{",
    "}",
    ";",
    "\"",
    "안녕",
];

/// A `@supports` prelude: a few condition tokens, sometimes very deep `(((…`.
fn supports_prelude(rng: &mut Rng) -> String {
    if rng.chance(5) {
        let depth = rng.range(30, 400);
        return format!(
            "{}display: grid{}",
            "(".repeat(depth),
            ")".repeat(rng.range(0, depth + 1))
        );
    }
    let mut out = String::new();
    for _ in 0..rng.range(0, 6) {
        out.push_str(rng.pick_str(SUPPORTS_TOKENS));
        if rng.chance(70) {
            out.push(' ');
        }
    }
    out
}

/// A layer prelude; now and then a dotted name past the nesting cap.
fn layer_prelude(rng: &mut Rng) -> String {
    if rng.chance(3) {
        return vec!["a"; rng.range(30, 200)].join(".");
    }
    rng.pick_str(LAYER_PRELUDES).to_string()
}

/// The opening of one grouping block: `@media`, `@layer` or `@supports`.
fn group_open(rng: &mut Rng) -> String {
    match rng.below(10) {
        0..=4 => format!("@media {}{{", media_prelude(rng)),
        5..=7 => format!("@layer {}{{", layer_prelude(rng)),
        _ => format!("@supports {}{{", supports_prelude(rng)),
    }
}

fn token_soup(rng: &mut Rng, len: usize) -> String {
    let mut out = String::new();
    for _ in 0..len {
        out.push_str(rng.pick_str(CSS_TOKENS));
        if rng.chance(50) {
            out.push(' ');
        }
    }
    out
}

/// A CSS input: pure soup, or rule-shaped text with soup values (so the
/// dedicated value parsers actually see the garbage). Returns the
/// stylesheet text and, separately, the declaration bodies (what a
/// `style=""` attribute would hold).
/// `val_rng`: round 4 step 5's value syntax, a separate stream that only
/// adds declarations, so the main stream's sheets stay as they were.
fn css_input(
    rng: &mut Rng,
    val_rng: &mut Rng,
    color_rng: &mut Rng,
    content_rng: &mut Rng,
    paint_rng: &mut Rng,
) -> (String, String) {
    if rng.chance(30) {
        let len = rng.range(0, 60);
        let soup = token_soup(rng, len);
        return (soup.clone(), soup);
    }
    const SELECTORS: &[&str] = &[
        "*",
        "div",
        ".a",
        "p span",
        "div > a",
        "td",
        "ul li",
        "input",
        "button",
        ":is(.a, :frob) p",
        ":where(#x, div) a",
        "a::before, .a",
        "::-webkit-scrollbar-thumb:hover, div",
        ":is(:is(:is(:where(a))))",
        ":is(:is(a b) c) d",
        "a::-moz-selection, .a",
        ":has(a), p",
        "p::before::marker",
        ":is(",
        "input:checked ~ div",
        ":focus-within > a, button:disabled",
        "select:enabled option:checked",
        "fieldset:disabled input:focus-visible",
    ];
    let mut sheet = String::new();
    let mut bodies = String::new();
    // `@media`/`@layer` blocks around the rules: usually 1–3 deep,
    // sometimes past the parser's nesting cap; not always closed. Layer
    // statements (`@layer a, b;`) now and then, inside or outside.
    let media_depth = match rng.below(10) {
        0..=5 => 0,
        6..=8 => rng.range(1, 4),
        _ => rng.range(30, 200),
    };
    if rng.chance(10) {
        sheet.push_str(&format!("@layer {};", layer_prelude(rng)));
    }
    for _ in 0..media_depth {
        sheet.push_str(&group_open(rng));
    }
    if rng.chance(10) {
        sheet.push_str(&format!("@layer {};", layer_prelude(rng)));
    }
    for _ in 0..rng.range(1, 5) {
        if rng.chance(25) {
            let selector_len = rng.range(1, 4);
            sheet.push_str(&token_soup(rng, selector_len));
        } else {
            sheet.push_str(rng.pick_str(SELECTORS));
        }
        sheet.push('{');
        let mut body = String::new();
        for _ in 0..rng.range(1, 5) {
            let property = *rng.pick(CSS_DEDICATED);
            body.push_str(property);
            body.push(':');
            body.push_str(&soup_value(rng, property));
            if rng.chance(85) {
                body.push(';');
            }
        }
        if val_rng.chance(30) {
            body.push_str(&soup_layout_value(val_rng));
        }
        if paint_rng.chance(30) {
            body.push_str(&soup_paint_value(paint_rng));
        }
        if color_rng.chance(30) {
            let property =
                *color_rng.pick(&["color", "background", "border-color", "outline-color"]);
            body.push_str(&format!("{property}:{};", soup_color(color_rng, true)));
        }
        sheet.push_str(&body);
        bodies.push_str(&body);
        if rng.chance(90) {
            sheet.push('}');
        }
    }
    for _ in 0..media_depth {
        if rng.chance(90) {
            sheet.push('}');
        }
    }
    // Round 4 5c-1: `::before`/`::after` rules with `content` (their own
    // cascade), from a separate stream.
    if content_rng.chance(40) {
        for _ in 0..content_rng.range(1, 4) {
            sheet.push_str(&soup_generated_rule(content_rng));
        }
    }
    // Step 1c review: `var()` nesting far past `css::MAX_VAR_NESTING` —
    // nested blocks in a fallback, nested fallbacks, nested functions, and
    // a long custom-property chain on one node (each a recursion if
    // unbounded; an overflow aborts).
    if rng.chance(6) {
        let depth = rng.range(20, 5000);
        let deep = match rng.below(4) {
            0 => format!(
                "p{{width:var(--x,{}1px{})}}",
                "(".repeat(depth),
                ")".repeat(depth)
            ),
            1 => format!(
                "p{{width:{}1px{}}}",
                "var(--x,".repeat(depth),
                ")".repeat(depth)
            ),
            2 => format!(
                "p{{color:{}red{}}}",
                "light-dark(".repeat(depth),
                ",blue)".repeat(depth)
            ),
            _ => {
                let mut chain = String::from(":root{");
                for i in 0..depth.min(3000) {
                    chain.push_str(&format!("--c{i}:var(--c{});", i + 1));
                }
                chain.push_str("} p{width:var(--c0)}");
                chain
            }
        };
        sheet.push_str(&deep);
    }
    (sheet, bodies)
}

/// Round 4 5c-2… paint-side values for the soup (their own stream):
/// `outline` (5c-2), gradients and background layers (5c-3), positions
/// (5c-4), with odd numbers swapped in.
fn soup_paint_value(rng: &mut Rng) -> String {
    let template = *rng.pick(&[
        "outline:1px solid #0000",
        "outline:thin dotted",
        "outline:0 none",
        "outline:auto",
        "outline:1px 1px",
        "outline:hidden",
        "outline:1px solid CanvasText",
        "outline:max(1px,.1rem) dashed currentcolor",
        // 5c-3: gradients and layers.
        "background:linear-gradient(1deg,red 1%,blue 1px)",
        "background:linear-gradient(to top right,red,blue),green",
        "background:radial-gradient(circle 1px at left 1px,red,blue 1%)",
        "background:radial-gradient(1px 1% at 1% 1px,red 1px 1px,1%,blue)",
        "background:red,url(a.png)",
        "background-image:none,linear-gradient(1turn,red,blue),url(b.png)",
        "background:linear-gradient(1rad,#fff 0,rgba(1,1,1,.1) 1%,#000 1e1px)",
        "background:currentColor",
        // 5c-4: positions.
        "background-position:top 1% right 1px",
        "background-position:right 1px center,left top",
        "background:url(a.png) right 1px bottom 1% / 1px 1px",
        "background-position:center 1px top",
        "object-position:1% 1px",
        "transform-origin:top left 1px",
        "-webkit-transform-origin:center center",
        "perspective-origin:left 1% top",
    ]);
    const ODD: &[&str] = &["1e39", "-1", "0", "1e-39", "2147483648", "auto", "/"];
    let mut out = String::new();
    for ch in template.chars() {
        if ch == '1' && rng.chance(40) {
            out.push_str(rng.pick_str(ODD));
        } else {
            out.push(ch);
        }
    }
    if rng.chance(10) {
        out.push_str(" !important");
    }
    out.push(';');
    out
}

/// A `::before`/`::after` rule for the soup (5c-1, its own stream):
/// `content` lists, alternative text, `attr()`, counters, quotes, hostile
/// strings, `display: none`, `!important`, stateful pseudo-classes.
fn soup_generated_rule(rng: &mut Rng) -> String {
    let selector = *rng.pick(&[
        "p::before",
        ".a::after",
        "a:before",
        "span::after, div",
        "*::before",
        "button:hover::before",
        "::before",
        "li::marker",
    ]);
    let content = *rng.pick(&[
        "\"x\"",
        "\"\\f8ff\" / \"alt\"",
        "\"\\e93f\" / \"\"",
        "attr(href) \" \" attr(title)",
        "counter(li) \".\"",
        "counters(x, \".\", lower-alpha)",
        "open-quote \"q\" close-quote close-quote",
        "url(a.png) / \"img\"",
        "none",
        "normal",
        "\"a\" /",
        "attr()",
        "\"unterminated",
        "inherit",
    ]);
    let extra = *rng.pick(&[
        "",
        "display: none;",
        "display: block;",
        "content: \"later\" !important;",
    ]);
    let long = if rng.chance(5) {
        "x".repeat(70_000)
    } else {
        String::new()
    };
    format!("{selector} {{ content: {content}{long}; {extra} }}")
}

/// Round 4 step 5b colour syntax (from its own stream): modern and legacy
/// `rgb()`/`hsl()` with odd numbers, units and `none`, system colours.
/// `odd`: swap numbers for odd ones (the layout generator's bounded pool
/// passes false so its cases stay bounded).
fn soup_color(rng: &mut Rng, odd: bool) -> String {
    let template = *rng.pick(&[
        "rgb(1 2 3)",
        "rgb(1 2 3 / 1%)",
        "rgba(1, 2, 3, .1)",
        "rgb(1%, 1%, 1%)",
        "rgb(1, 1%, 1)",
        "rgb(none 1 none / none)",
        "hsl(1 1% 1%)",
        "hsla(1, 1%, 1%, .1)",
        "hsl(1turn 1 1 / 1)",
        "hsl(1rad, 1%, 1%)",
        "hsl(none none none)",
        "CanvasText",
        "highlight",
        "ButtonFace",
        "GRAYTEXT",
        "oklch(1% 1 1)",
        "color-mix(in srgb, red 1%, blue)",
    ]);
    const ODD: &[&str] = &[
        "1e39",
        "-1",
        "0",
        "-0",
        "1e-39",
        "2147483648",
        "none",
        "1deg",
        "/",
    ];
    let mut out = String::new();
    for ch in template.chars() {
        if odd && ch == '1' && rng.chance(40) {
            out.push_str(rng.pick_str(ODD));
        } else {
            out.push(ch);
        }
    }
    out
}

/// Round 4 step 5a's syntax for the soup (`val_rng` only): near-valid
/// values with a number or a token sometimes swapped for an odd one.
fn soup_layout_value(rng: &mut Rng) -> String {
    let template = *rng.pick(&[
        "gap:1px 2px",
        "grid-gap:1px 2%",
        "grid-row-gap:1px",
        "overflow:hidden auto",
        "overflow:clip visible",
        "grid-area:1/2/-1/-1",
        "grid-area:1/1/span 1/span 1",
        "grid-row:1/-1",
        "grid-column:a 1/span 1",
        "grid-area:a/b",
        "grid-column:span 0",
        "aspect-ratio:1/1",
        "aspect-ratio:auto 1",
        "flex-flow:row wrap",
        "flex-flow:column wrap-reverse",
        "grid-template-rows:subgrid",
    ]);
    const ODD: &[&str] = &[
        "1e39",
        "-1",
        "0",
        "-0",
        "2147483648",
        "1e-39",
        "/",
        "span",
        "auto",
    ];
    let mut out = String::new();
    for ch in template.chars() {
        if ch == '1' && rng.chance(40) {
            out.push_str(rng.pick_str(ODD));
        } else {
            out.push(ch);
        }
    }
    if rng.chance(10) {
        out.push_str(" !important");
    }
    out.push(';');
    out
}

/// Mostly a near-valid value for `property` with its numbers swapped for
/// odd ones (huge, negative, non-finite, strange units) and a stray token
/// sometimes spliced in; otherwise plain soup.
fn soup_value(rng: &mut Rng, property: &str) -> String {
    if rng.chance(30) {
        let len = rng.range(0, 8);
        return token_soup(rng, len);
    }
    if property != "--a" && property != "--b" && rng.chance(15) {
        return rng
            .pick(&[
                "var(--a)",
                "1px var(--b, 2px)",
                "rgb(var(--a))",
                "calc(var(--a) + 1px)",
                "var(--b, var(--a, red))",
                "var(--nope)",
                "var(--a",
            ])
            .to_string();
    }
    let template = match property {
        "margin-inline" | "padding-block" | "inset-inline" => *rng.pick(&[
            "1px 2px",
            "auto",
            "0",
            "1px 2px 3px",
            "-1e39px auto",
            "50% 1em",
        ]),
        "border-inline" => *rng.pick(&["1px solid red", "0", "thick dashed", "1e39px solid"]),
        "border-block-color" => *rng.pick(&["red blue", "red", "red blue green"]),
        "inline-size" => *rng.pick(&["10px", "-1px", "1e39px", "50%", "auto"]),
        "background" => *rng.pick(&[
            "red url(a.png) 1px 2px no-repeat",
            "url(s.png) -1px -1px / 1px 1px no-repeat",
            "none",
            "linear-gradient(90deg, red 1%, blue)",
            "#fff",
        ]),
        "background-position" => *rng.pick(&["1px 2px", "left 1px top", "center 50%"]),
        "border-radius" => *rng.pick(&["1px", "1px 2px 3px 4px / 5px", "50%"]),
        "box-shadow" | "text-shadow" => *rng.pick(&[
            "1px 2px 3px red",
            "inset 0 0 1px 2px #000",
            "1px 1px",
            "0 1px red, inset 0 1px blue",
            "red 0 0 1px",
        ]),
        "transform" | "-webkit-transform" => *rng.pick(&[
            "rotate(1deg) translate(1px, 2px)",
            "scale(2) matrix(1,0,0,1,1,1)",
            "translateX(1%)",
            // Follow-up F2.
            "none",
            "translate(-50%, -50%)",
            "translate3d(1e39px, 0, 1px) translateZ(0)",
            "matrix(1e39, 0, 0, -1e39, 1e39, 0)",
            "matrix(0, 0, 0, 0, 0, 0) scale3d(150%, -1, 0)",
            "rotateZ(1turn) TRANSLATEY(-1e39%)",
        ]),
        "color" | "background-color" => *rng.pick(&[
            "tan",
            "RebeccaPurple",
            "#f008",
            "#11223380",
            "#12345",
            "currentcolor",
            "transparent",
        ]),
        "flex" => *rng.pick(&["1 1 0%", "2 3", "1px", "none", "1 1 0", "auto 1", "1"]),
        "grid-template-columns" | "grid-template-rows" => *rng.pick(&[
            "1fr 2fr",
            "repeat(3, 1px) minmax(1px, 1fr)",
            "1px auto 1%",
            "repeat(2, 1fr 1px)",
            "minmax(0,1fr) min-content",
            "minmax(1px,59.25rem) max-content minmax(min-content, auto)",
        ]),
        "grid-template" => *rng.pick(&[
            "min-content 1fr min-content / 12.25rem minmax(0,1fr)",
            "auto / 1px minmax(0,1fr)",
            "\"a b\" 1px 'c d' / 1fr 1fr",
            "none",
            "1fr / ",
        ]),
        "grid-template-areas" => *rng.pick(&["\"a b\" \"c d\"", "\"a\" \"a b\"", "\". .\""]),
        "grid-column" | "grid-row" => *rng.pick(&["1 / span 2", "-1 / 1", "a / b", "span 1"]),
        "font" => *rng.pick(&["bold 1px/2 serif", "1px a", "italic 1em b"]),
        "border" | "border-top" => *rng.pick(&[
            "1px solid red",
            "1px",
            "thick dashed",
            "none",
            "0",
            "medium currentcolor inset",
            "red 1px solid",
            "light-dark(red, blue) 1px solid",
        ]),
        "border-width" => *rng.pick(&["1px 2px", "thin medium thick 1px", "0"]),
        "border-style" => *rng.pick(&["solid none", "hidden", "dotted dashed solid double"]),
        "border-color" => *rng.pick(&["red blue", "currentcolor", "#123 #456 #789 #abc"]),
        "font-family" => *rng.pick(&[
            "\"Helvetica Neue\", Arial, sans-serif",
            "Menlo, monospace",
            "a b c",
        ]),
        "background-size" => {
            *rng.pick(&["224px 242px", "cover", "auto 50%", "contain, 1px", "1em"])
        }
        "clip" => *rng.pick(&["rect(0 0 0 0)", "rect(1px, auto, 1px, auto)", "auto"]),
        "clip-path" => *rng.pick(&["inset(50%)", "inset(0 1px round 1px)", "none"]),
        "inset" => *rng.pick(&["0", "1px auto 1px", "1% 1px 1px 1px"]),
        "transition" | "animation" => *rng.pick(&[
            "opacity .2s ease, transform 1s",
            "spin 1s linear infinite",
            "none",
        ]),
        "all" => *rng.pick(&["unset", "inherit", "initial", "revert"]),
        "--a" => *rng.pick(&[
            "1px",
            "var(--b) var(--b)",
            "255,0,0",
            "var(--a)",
            "",
            "inherit",
        ]),
        "--b" => *rng.pick(&["var(--a, 1px)", "1px 2px", "var(--b)", "solid red"]),
        _ => *rng.pick(&[
            "1px",
            "1px 2px 3px 4px",
            "1%",
            "1em",
            "1",
            "red",
            "calc(1% - 1px)",
            "min(1px, 2%) max(1vw, 1px)",
        ]),
    };
    const NUMBERS: &[&str] = &[
        "0",
        "-1",
        "1e39",
        "-1e39",
        "3e38",
        "1e-39",
        "99999999999",
        "0.0000001",
        "1e9",
        "-0",
        "2147483648",
    ];
    const UNITS: &[&str] = &["px", "%", "em", "fr", "deg", "qq", "", "e", "vw", "rem"];
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '1' && rng.chance(50) {
            out.push_str(rng.pick_str(NUMBERS));
            // Swallow the template's own unit sometimes and put a strange one.
            if rng.chance(30) {
                while chars
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphabetic() || *c == '%')
                {
                    chars.next();
                }
                out.push_str(rng.pick_str(UNITS));
            }
        } else {
            out.push(ch);
        }
        if ch == ' ' && rng.chance(5) {
            out.push_str(rng.pick_str(CSS_TOKENS));
            out.push(' ');
        }
    }
    if rng.chance(10) {
        out.push_str(" !important");
    }
    out
}

/// A small fixed page whose elements every soup stylesheet can match, so
/// whatever survives parsing also goes through cascade + layout + paint.
const SOUP_PAGE: &str = "<!DOCTYPE html><html><body><div class=\"a\"><p>text 안녕</p><span>x</span>\
     <div style=\"display:grid\"><a href=\"#\">l</a><div>g</div></div><table><tr><td>c</td></tr></table>\
     <ul><li>i</li></ul><input type=\"text\"><button>b</button><img alt=\"i\">\
     <input type=\"checkbox\" checked><fieldset disabled><input></fieldset>\
     <select><optgroup><option>o</option></optgroup><option>p</option></select></div></body></html>";

/// One soup input through every parser entry point, then (if anything
/// survived) cascade + layout + paint + rasterization on [`SOUP_PAGE`]. Ok = how many
/// declarations survived parsing, so the long run can show the soup
/// actually reaches the value parsers.
fn css_soup_case(seed: u64) -> Result<usize, Failure> {
    let mut rng = Rng::new(seed ^ 0xC55_F022);
    let mut val_rng = Rng::new(seed ^ 0x0005_50FA);
    let mut color_rng = Rng::new(seed ^ 0x00C0_50FA);
    let mut content_rng = Rng::new(seed ^ 0x00C0_4E47);
    let mut paint_rng = Rng::new(seed ^ 0x0050_C4A1);
    let (source, bodies) = css_input(
        &mut rng,
        &mut val_rng,
        &mut color_rng,
        &mut content_rng,
        &mut paint_rng,
    );
    let short_len = rng.range(0, 12);
    let prelude = media_prelude(&mut rng);
    let condition = supports_prelude(&mut rng);
    let outcome = quietly(|| {
        // `@supports` on its own (the public `CSS.supports()` entry).
        if let Some(parsed) = css::supports::SupportsCondition::parse(&condition) {
            let _ = css::supports::evaluate(&parsed);
        }
        // `@media` on its own: a soup query list at odd viewports, and a
        // soup `media` attribute wrapping the soup sheet.
        let list = css::media::MediaQueryList::parse(&prelude);
        for (w, h) in [(0.0, 0.0), (800.0, 600.0), (f32::MAX, 1.0), (1.0, f32::MAX)] {
            let _ = css::media::evaluate(&list, &css::media::MediaContext::new(w, h));
        }
        let scoped = css::media::scope_sheet(&source, Some(&prelude));
        let _ = css::parse(&scoped).expect("css::parse recovers");
        let sheet = css::parse(&source).expect("css::parse recovers");
        let _ = css::parse_with_report(&source);
        let inline = css::parse_inline_style(&bodies);
        let _ = css::parse_inline_style(&source);
        let _ = css::parse_selector(&source);
        // Short prefixes too: `parse_selector` mostly sees short inputs.
        let short: String = source.chars().take(short_len).collect();
        let _ = css::parse_selector(&short);
        let survived = sheet
            .rules
            .iter()
            .map(|r| r.declarations.len())
            .sum::<usize>()
            + inline.len();
        let mut same = true;
        if !sheet.rules.is_empty() {
            let document = html::parse(SOUP_PAGE).expect("html5ever never fails");
            same = index_matches_flat(&document, &sheet, &source);
            let view = view::build_document_view(
                &document,
                &[sheet],
                800,
                600,
                None,
                &HashMap::new(),
                style::InteractionState::default(),
            )
            .expect("a parsed document always has a root");
            // And the pixels: soup transforms / shadows / radii reach
            // tiny-skia the way the window and agent screenshots do.
            let _ = mb_render::render::rasterize(&view.commands, 400, 300);
        }
        (survived, same)
    });
    match outcome {
        Ok((survived, true)) => Ok(survived),
        Ok((_, false)) => Err(index_mismatch(&source)),
        Err(payload) => Err(Failure {
            kind: Kind::Panic,
            detail: format!("{} — css: {source:?}", panic_message(payload.as_ref())),
        }),
    }
}

struct SoupReport {
    failures: Vec<(u64, Failure)>,
    survived_declarations: usize,
}

fn run_css_soup(first: u64, count: u64) -> SoupReport {
    install_quiet_panic_hook();
    let mut report = SoupReport {
        failures: Vec::new(),
        survived_declarations: 0,
    };
    let mut seen = std::collections::BTreeSet::new();
    for seed in first..first + count {
        match css_soup_case(seed) {
            Ok(n) => report.survived_declarations += n,
            Err(failure) => {
                if seen.insert(signature(&failure)) {
                    report.failures.push((seed, failure));
                    if report.failures.len() >= 10 {
                        break;
                    }
                }
            }
        }
    }
    report
}

fn fail_css(failures: &[(u64, Failure)], count: u64) {
    if failures.is_empty() {
        return;
    }
    for (seed, failure) in failures {
        eprintln!("=== css seed {seed}: {}", failure.detail);
    }
    panic!(
        "css token fuzzer: {} panic site(s) in {count} inputs",
        failures.len()
    );
}

#[test]
fn css_token_fuzz_never_panics() {
    let report = run_css_soup(1, 500);
    fail_css(&report.failures, 500);
    // The soup must reach the value parsers, not just bounce off selectors.
    assert!(
        report.survived_declarations > 100,
        "only {} declarations survived 500 inputs",
        report.survived_declarations
    );
}

#[test]
#[ignore = "long run: MB_FUZZ_CASES=100000 cargo test --release -p mb-render --test fuzz_layout -- --ignored --nocapture"]
fn css_token_fuzz_long_run() {
    let first = env_u64("MB_FUZZ_SEED", 1);
    let count = env_u64("MB_FUZZ_CASES", 10_000);
    let started = Instant::now();
    let report = run_css_soup(first, count);
    eprintln!(
        "[fuzz] css: {count} inputs, {:.1}s, {} declarations survived parsing, {} panic site(s)",
        started.elapsed().as_secs_f64(),
        report.survived_declarations,
        report.failures.len()
    );
    fail_css(&report.failures, count);
}

// --------------------------------------------- D2: image byte fuzzing ----

/// docs/compat-round3.md D2: image bytes are untrusted input too. Cheap and
/// structured rather than coverage-guided: the risk worth hunting is a
/// header that *claims* a size (an SVG `width="1e9"`, a PNG IHDR of
/// 2^31 × 2^31) and gets an allocation — an abort, not a panic — or a
/// decode that takes seconds. The raster decoders themselves are the
/// `image` crate's (fuzzed upstream); this checks our glue and its limits.
fn image_case(seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed ^ 0x1_3A6E);
    let is_svg = rng.below(6) < 2;
    let mut bytes = match rng.below(6) {
        _ if is_svg => svg_bytes(&mut rng),
        2 => png_bytes(&mut rng),
        3 => {
            let mut b = b"GIF89a".to_vec();
            b.extend(odd_u16(&mut rng).to_le_bytes());
            b.extend(odd_u16(&mut rng).to_le_bytes());
            b.push(*rng.pick(&[0x00, 0x80, 0xF7, 0xFF]));
            b
        }
        4 => {
            let mut b = b"BM".to_vec();
            b.extend([0u8; 12]);
            b.extend(40u32.to_le_bytes());
            b.extend((odd_u32(&mut rng) as i32).to_le_bytes());
            b.extend((odd_u32(&mut rng) as i32).to_le_bytes());
            b.extend(1u16.to_le_bytes());
            b.extend((*rng.pick(&[1u16, 4, 8, 16, 24, 32, 0, 65535])).to_le_bytes());
            b
        }
        _ => {
            let mut b = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08];
            b.extend(odd_u16(&mut rng).to_be_bytes());
            b.extend(odd_u16(&mut rng).to_be_bytes());
            b.push(3);
            b
        }
    };
    // Noise: random tail, truncation, or a few flipped bytes. Rarer for
    // SVG, where any noise mostly just makes the XML invalid.
    let noise = if is_svg && rng.chance(75) {
        3
    } else {
        rng.below(4)
    };
    match noise {
        0 => {
            for _ in 0..rng.range(0, 256) {
                bytes.push(rng.next() as u8);
            }
        }
        1 => {
            let keep = rng.range(0, bytes.len());
            bytes.truncate(keep);
        }
        2 if !bytes.is_empty() => {
            for _ in 0..rng.range(1, 4) {
                let i = rng.below(bytes.len());
                bytes[i] ^= 1 << rng.below(8);
            }
        }
        _ => {}
    }
    bytes
}

fn odd_u16(rng: &mut Rng) -> u16 {
    *rng.pick(&[0, 1, 2, 255, 4096, 32767, 65535])
}

fn odd_u32(rng: &mut Rng) -> u32 {
    *rng.pick(&[
        0,
        1,
        3,
        4096,
        65535,
        1 << 20,
        0x7FFF_FFFF,
        0x8000_0000,
        u32::MAX,
    ])
}

fn svg_bytes(rng: &mut Rng) -> Vec<u8> {
    const SIZES: &[&str] = &[
        "1", "16.5", "4097", "50000", "1e9", "3e38", "1e39", "1", "16", "300", "0", "-1", "100%",
        "NaN", "abc",
    ];
    const BODIES: &[&str] = &[
        "",
        "<rect width=\"100%\" height=\"100%\" fill=\"red\"/>",
        "<circle r=\"1e30\" stroke-width=\"1e30\" stroke=\"blue\"/>",
        "<g transform=\"scale(1e30) rotate(1e9)\"><rect width=\"1\" height=\"1\"/></g>",
        "<path d=\"M0 0 L1e39 1e39 Z M NaN 1 C\"/>",
        "<filter id=\"f\"><feGaussianBlur stdDeviation=\"1e6\"/></filter><rect width=\"9\" height=\"9\" filter=\"url(#f)\"/>",
        "<use href=\"#u\" id=\"u\"/>",
        "<text font-size=\"1e9\">안녕</text>",
        "<image width=\"1e9\" height=\"1e9\" href=\"data:image/png;base64,AAAA\"/>",
    ];
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">{}</svg>",
        rng.pick(SIZES),
        rng.pick(SIZES),
        rng.pick(SIZES),
        rng.pick(SIZES),
        rng.pick(BODIES)
    )
    .into_bytes()
}

/// A PNG signature + IHDR with odd dimensions and a *correct* CRC (so the
/// decoder gets as far as the size check) + a junk IDAT.
fn png_bytes(rng: &mut Rng) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = b"IHDR".to_vec();
    ihdr.extend(odd_u32(rng).to_be_bytes());
    ihdr.extend(odd_u32(rng).to_be_bytes());
    ihdr.push(*rng.pick(&[1, 8, 16]));
    ihdr.push(*rng.pick(&[0, 2, 3, 4, 6]));
    ihdr.extend([0, 0, *rng.pick(&[0, 1])]);
    push_chunk(&mut b, &ihdr);
    let mut idat = b"IDAT".to_vec();
    idat.extend([0x78, 0x9C]);
    for _ in 0..rng.range(0, 64) {
        idat.push(rng.next() as u8);
    }
    push_chunk(&mut b, &idat);
    push_chunk(&mut b, b"IEND");
    b
}

fn push_chunk(out: &mut Vec<u8>, type_and_data: &[u8]) {
    out.extend(((type_and_data.len() - 4) as u32).to_be_bytes());
    out.extend(type_and_data);
    out.extend(crc32(type_and_data).to_be_bytes());
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// One image case on a capped thread: panic, time, and the decoded
/// buffer's consistency.
/// Ok(Some(size)) = decoded, Ok(None) = rejected cleanly.
type ImageVerdict = Result<Option<(usize, usize)>, Failure>;

fn judge_image(seed: u64, cap: Duration) -> (ImageVerdict, Duration) {
    let bytes = image_case(seed);
    // An abort (allocation failure, a panic that can't unwind) kills the
    // process before any report: `MB_FUZZ_DUMP=1` prints each input first.
    if std::env::var_os("MB_FUZZ_DUMP").is_some() {
        eprintln!(
            "[fuzz] image seed {seed}: {:?}",
            String::from_utf8_lossy(&bytes)
        );
    }
    let (tx, rx) = mpsc::channel();
    let started = Instant::now();
    std::thread::spawn(move || {
        let url = mb_dom::url::Url::parse("http://fuzz.test/i").expect("static url");
        let outcome = quietly(|| mb_dom::resource::decode_image(url, &bytes));
        let verdict = match outcome {
            Err(payload) => Err(Failure {
                kind: Kind::Panic,
                detail: format!(
                    "{} — bytes {:?}",
                    panic_message(payload.as_ref()),
                    String::from_utf8_lossy(&bytes)
                ),
            }),
            Ok(Ok(image)) if image.pixels.len() != image.width * image.height => Err(Failure {
                kind: Kind::NonFinite,
                detail: format!(
                    "{}×{} image with {} pixels",
                    image.width,
                    image.height,
                    image.pixels.len()
                ),
            }),
            Ok(Ok(image)) => Ok(Some((image.width, image.height))),
            Ok(Err(_)) => Ok(None),
        };
        let _ = tx.send(verdict);
    });
    match rx.recv_timeout(cap) {
        Ok(verdict) => (verdict, started.elapsed()),
        Err(_) => (
            Err(Failure {
                kind: Kind::Slow,
                detail: format!("image seed {seed}: no result within {cap:?}"),
            }),
            started.elapsed(),
        ),
    }
}

struct ImageReport {
    failures: Vec<(u64, Failure)>,
    decoded: usize,
    largest: (usize, usize),
    slowest: Duration,
}

fn run_images(first: u64, count: u64, hard: Duration, slow: Option<Duration>) -> ImageReport {
    install_quiet_panic_hook();
    let mut report = ImageReport {
        failures: Vec::new(),
        decoded: 0,
        largest: (0, 0),
        slowest: Duration::ZERO,
    };
    for seed in first..first + count {
        let (mut verdict, took) = judge_image(seed, hard);
        report.slowest = report.slowest.max(took);
        if verdict.is_ok()
            && let Some(limit) = slow
            && took > limit
        {
            verdict = Err(Failure {
                kind: Kind::Slow,
                detail: format!("image seed {seed} took {took:?}"),
            });
        }
        match verdict {
            Ok(Some((w, h))) => {
                report.decoded += 1;
                if w * h > report.largest.0 * report.largest.1 {
                    report.largest = (w, h);
                }
            }
            Ok(None) => {}
            Err(failure) => {
                report.failures.push((seed, failure));
                if report.failures.len() >= 10 {
                    break;
                }
            }
        }
    }
    report
}

#[test]
fn image_bytes_fuzz_never_panics_or_balloons() {
    let report = run_images(1, 300, Duration::from_secs(5), None);
    fail_css(&report.failures, 300);
    assert!(
        report.decoded >= 30,
        "only {} of 300 images decoded",
        report.decoded
    );
}

#[test]
#[ignore = "long run: MB_FUZZ_CASES=100000 cargo test --release -p mb-render --test fuzz_layout -- --ignored --nocapture"]
fn image_bytes_fuzz_long_run() {
    let first = env_u64("MB_FUZZ_SEED", 1);
    let count = env_u64("MB_FUZZ_CASES", 10_000);
    let started = Instant::now();
    let report = run_images(
        first,
        count,
        Duration::from_secs(5),
        Some(Duration::from_secs(1)),
    );
    eprintln!(
        "[fuzz] images: {count} inputs, {:.1}s, {} decoded (largest {}×{}), slowest {:?}, {} failure(s)",
        started.elapsed().as_secs_f64(),
        report.decoded,
        report.largest.0,
        report.largest.1,
        report.slowest,
        report.failures.len()
    );
    fail_css(&report.failures, count);
}

// ------------------------------------------------ D1: deep nesting ----

const DEEP_CHILD_ENV: &str = "MB_FUZZ_DEEP_CHILD";

/// docs/compat-round3.md D1: the structured generator stops at depth 40, so
/// one fixed case nests 10 000 levels (mixed block / inline / flex / grid
/// wrappers). Recursion that deep is a stack overflow — an **abort**, which
/// `catch_unwind` can't turn into a test failure — so the case runs in a
/// child process (this same test binary, filtered to this test) and the
/// parent checks its exit status. The child uses an 8 MB thread: the stack
/// the browser actually runs on (the main thread of mb-mcp / mb-shell).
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
        .stack_size(8 << 20)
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
