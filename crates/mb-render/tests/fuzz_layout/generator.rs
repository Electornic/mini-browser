use super::*;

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
pub(super) enum Values {
    Bounded,
    Unbounded,
}

/// Every unbounded value contains one of these, so a shrunk case can be
/// re-classified from its text alone.
pub(super) const UNBOUNDED_MARKERS: &[&str] = &[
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

pub(super) struct Gen {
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
    pub(super) fn case(seed: u64) -> Case {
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
