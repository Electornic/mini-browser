use super::*;

use mb_dom::dom::{AttrMap, Document, NodeId, NodeType};
use mb_render::view::{PartialOutcome, StyleKeep, Updated};

// ------------------------------ a page that changes, fast against whole ----

// A window's frame after a change starts from the last one: the style pass
// redoes what the change reaches, the layout only the boundaries it sits in
// (`view::partial`), and a layout that has to run whole takes the boxes that
// hold no change (`layout::reuse`). Each has unit tests for the shapes it was
// written against; what went wrong since was a shape nobody thought of. So:
// random pages, changed a step at a time the way a script changes them, and
// after every step the view made from the last one must be the view a whole
// build makes.

/// One step: what a script, the pointer or the focus did. Nodes are named
/// by their `id`; a step whose node is gone (shrinking) does nothing.
#[derive(Clone, Debug)]
pub(super) enum Step {
    Attribute(String, &'static str, Option<String>),
    /// The element's first text.
    Text(String, String),
    Remove(String),
    /// Into the element, before its child of that number (or last).
    Insert(String, usize, Node),
    Move(String, String, usize),
    Hover(Option<String>),
    Focus(Option<String>),
}

#[derive(Clone, Debug)]
pub(super) struct Steps {
    pub(super) page: Case,
    pub(super) steps: Vec<Step>,
}

/// How often each fast path ran, so the test can tell that it tests them.
#[derive(Default, Debug)]
pub(super) struct Paths {
    pub(super) steps: u64,
    pub(super) partial_layouts: u64,
    pub(super) layouts_with_boxes_taken: u64,
    pub(super) partial_styles: u64,
}

// ---- what is generated ----

/// Rules whose shapes the fast paths decide by: boundaries (scrollers,
/// fixed sizes, a sidebar), what breaks them (pins, percentages, floats)
/// and what moves boxes.
const PAGE_RULES: &[(&str, &str)] = &[
    (".row", "display: flex"),
    (
        ".grid",
        "display: grid; grid-template-columns: 120px minmax(0, 1fr)",
    ),
    (".auto", "display: grid; grid-template-columns: auto 1fr"),
    (
        ".side",
        "overflow: hidden auto; max-height: 200px; position: sticky; top: 0",
    ),
    (".scroll", "overflow: auto; height: 90px"),
    (".fixed", "overflow: hidden; width: 200px; height: 60px"),
    (".clip", "overflow: hidden"),
    (".col", "display: flex; flex-direction: column; gap: 4px"),
    (".grow", "flex: 1 1 0; min-width: 0"),
    (".in", "display: inline-block"),
    (".rel", "position: relative; top: 5px; left: 3px"),
    (".pin", "position: absolute; top: 2px; right: 4px"),
    (".under", "position: absolute"),
    (".out", "position: fixed; bottom: 0; left: 0"),
    (".flt", "float: left; width: 50px"),
    (".fltr", "float: right"),
    (".clr", "clear: both"),
    (".flow", "display: flow-root"),
    (".half", "height: 50%"),
    (".wide", "width: 50%; margin: 0 auto"),
    (".tall", "padding-top: 30px"),
    (".mt", "margin-top: 30px"),
    (".neg", "margin-top: -12px"),
    (".big", "font-size: 24px"),
    (".em", "padding: 1em; margin: 0.5em"),
    (".bold", "font-weight: bold"),
    (".red", "color: rgb(200, 0, 0)"),
    (".back", "background: rgb(0, 200, 0)"),
    (".line", "border: 2px solid blue"),
    (".up", "opacity: 0.5"),
    (".turn", "transform: translate(3px, 4px)"),
    (".hide", "display: none"),
    (".ghost", "visibility: hidden"),
    (".thin", "line-height: 1"),
    (".nowrap", "white-space: nowrap"),
    (".pre", "white-space: pre-wrap"),
    (".mid", "vertical-align: middle"),
    (".end", "text-align: right"),
    (".tbl", "display: table"),
    (".cell", "display: table-cell"),
    (".none", "display: contents"),
    (".lim", "min-height: 40px; max-width: 150px"),
    (
        ".clamp",
        "display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden",
    ),
    (".mark::before", "content: \"» \""),
    (".mark::after", "content: \"\"; display: block; clear: both"),
    (".z", "position: relative; z-index: 2"),
    // What a class reaches: below it, beside it, and by its children.
    (".on p", "padding-left: 6px"),
    (".on > .row", "flex-direction: column"),
    (".on + *", "margin-left: 9px"),
    (".on ~ p", "color: rgb(0, 0, 200)"),
    (".odd > :nth-child(odd)", "padding: 3px"),
    (":has(> .on)", "border-top: 1px solid red"),
    (".on:not(.off)", "text-indent: 5px"),
    ("li:first-child", "font-weight: bold"),
    ("a:hover", "font-weight: bold"),
    (".row:hover .in", "padding: 4px"),
    (":focus", "border: 3px solid red"),
    (":focus-within", "background: rgb(240, 240, 240)"),
    (".vars", "--gap: 11px; --ink: rgb(9, 9, 9)"),
    (".uses", "padding: var(--gap, 2px); color: var(--ink, red)"),
    (".count", "counter-increment: n"),
    (".count::before", "content: counter(n)"),
];

const PAGE_TAGS: &[&str] = &[
    "div", "div", "div", "section", "p", "p", "span", "b", "a", "ul", "ol", "li", "table", "tr",
    "td", "button", "label", "input", "br", "h2",
];

const PAGE_TEXTS: &[&str] = &[
    "a",
    "one two",
    "plain text that wraps around a few times in a narrow box and goes on",
    "가나다라 마바사",
    "supercalifragilisticexpialidocious",
    " ",
    "",
];

const PAGE_STYLES: &[&str] = &[
    "width: 80px",
    "width: 100%",
    "height: 40px",
    "height: 100%",
    "margin: 10px 0",
    "margin-bottom: 20px",
    "padding: 5px",
    "overflow: auto; height: 50px",
    "display: none",
    "display: inline",
    "position: absolute",
    "position: absolute; bottom: 0",
    "color: red",
    "font-size: 2em",
    "float: left",
    "flex: 1",
    "align-self: center",
    "min-width: 50px",
    "line-height: 30px",
    "--gap: 3px",
];

struct PageGen {
    rng: Rng,
    budget: usize,
    next_id: usize,
}

impl PageGen {
    fn classes(&mut self) -> String {
        let count = self.rng.range(1, 3);
        let names: Vec<&str> = (0..count)
            .map(|_| {
                let (selector, _) = self.rng.pick(PAGE_RULES);
                match selector.strip_prefix('.') {
                    Some(name) => name.split([':', ' ']).next().unwrap_or("on"),
                    None => "on",
                }
            })
            .collect();
        names.join(" ")
    }

    fn id(&mut self) -> String {
        self.next_id += 1;
        format!("n{}", self.next_id)
    }

    fn node(&mut self, depth: usize) -> Node {
        if self.rng.chance(30) {
            return Node::Text(self.rng.pick_str(PAGE_TEXTS).to_string());
        }
        let tag = *self.rng.pick(PAGE_TAGS);
        let mut attrs = vec![("id", self.id())];
        if self.rng.chance(60) {
            attrs.push(("class", self.classes()));
        }
        match tag {
            "a" => attrs.push(("href", "/there".to_string())),
            "input" => attrs.push(("value", "typed".to_string())),
            _ => {}
        }
        let style = if self.rng.chance(20) {
            vec![self.rng.pick_str(PAGE_STYLES).to_string()]
        } else {
            Vec::new()
        };
        let children = if VOID_TAGS.contains(&tag) {
            Vec::new()
        } else {
            self.nodes(depth + 1)
        };
        Node::Element(Element {
            tag,
            attrs,
            style,
            children,
        })
    }

    fn nodes(&mut self, depth: usize) -> Vec<Node> {
        let most = if depth > 6 { 1 } else { 4 };
        let count = self.rng.range(usize::from(depth == 0) * 2, most);
        let mut out = Vec::new();
        for _ in 0..count {
            if self.budget == 0 {
                break;
            }
            self.budget -= 1;
            out.push(self.node(depth));
        }
        out
    }

    fn step(&mut self, ids: &[String]) -> Step {
        let id = self.rng.pick(ids).clone();
        match self.rng.below(16) {
            0..=5 => {
                let value = self.rng.chance(75).then(|| self.classes());
                Step::Attribute(id, "class", value)
            }
            6 | 7 => {
                let value = self
                    .rng
                    .chance(75)
                    .then(|| self.rng.pick_str(PAGE_STYLES).to_string());
                Step::Attribute(id, "style", value)
            }
            8 => Step::Attribute(id, "hidden", self.rng.chance(50).then(String::new)),
            9 | 10 => Step::Text(id, self.rng.pick_str(PAGE_TEXTS).to_string()),
            11 => Step::Remove(id),
            12 => {
                self.budget = self.rng.range(1, 6);
                Step::Insert(id, self.rng.below(4), self.node(5))
            }
            13 => Step::Move(id, self.rng.pick(ids).clone(), self.rng.below(4)),
            14 => Step::Hover(self.rng.chance(80).then_some(id)),
            _ => Step::Focus(self.rng.chance(80).then_some(id)),
        }
    }
}

fn give_ids(nodes: &mut [Node], page: &mut PageGen) {
    for node in nodes {
        if let Node::Element(element) = node {
            element.attrs.push(("id", page.id()));
            give_ids(&mut element.children, page);
        }
    }
}

fn ids_of(nodes: &[Node], out: &mut Vec<String>) {
    for node in nodes {
        if let Node::Element(element) = node {
            out.extend(
                element
                    .attrs
                    .iter()
                    .filter(|(n, _)| *n == "id")
                    .map(|(_, id)| id.clone()),
            );
            ids_of(&element.children, out);
        }
    }
}

/// A page and up to eight changes of it. One in four pages is the layout
/// fuzzer's own ([`Gen`]: any value anywhere), the rest are built of
/// [`PAGE_RULES`].
pub(super) fn steps_case(seed: u64) -> Steps {
    let mut page = PageGen {
        rng: Rng::new(seed ^ 0x57E9_5000),
        budget: 0,
        next_id: 0,
    };
    let case = if page.rng.chance(25) {
        let mut case = Gen::case(seed);
        give_ids(&mut case.body, &mut page);
        // A scale on every box multiplies at each level, the last bits with it.
        for rule in case.rules.iter_mut().filter(|r| r.selector.contains('*')) {
            rule.decls.retain(|decl| !decl.contains("scale("));
        }
        case
    } else {
        page.budget = page.rng.range(3, 60);
        let body = page.nodes(0);
        let keep = page.rng.range(30, 100) as u64;
        let mut rules = Vec::new();
        for (selector, decls) in PAGE_RULES {
            if page.rng.chance(keep) {
                rules.push(Rule {
                    selector: (*selector).to_string(),
                    decls: decls.split("; ").map(str::to_string).collect(),
                });
            }
        }
        Case { body, rules }
    };
    let mut ids = Vec::new();
    ids_of(&case.body, &mut ids);
    let mut steps = Vec::new();
    if !ids.is_empty() {
        for _ in 0..page.rng.range(1, 8) {
            let step = page.step(&ids);
            if let Step::Insert(_, _, node) = &step {
                ids_of(std::slice::from_ref(node), &mut ids);
            }
            steps.push(step);
        }
    }
    Steps { page: case, steps }
}

// ---- running it ----

fn by_id(document: &Document, id: &str) -> Option<NodeId> {
    let mut stack: Vec<NodeId> = document.roots().to_vec();
    while let Some(node) = stack.pop() {
        let data = document.get(node)?;
        if let NodeType::Element(element) = &data.node_type
            && element.attributes.get("id").is_some_and(|v| v == id)
        {
            return Some(node);
        }
        stack.extend(data.children.iter().rev());
    }
    None
}

fn is_void(document: &Document, node: NodeId) -> bool {
    let element = document.element_data(node);
    element.is_some_and(|e| VOID_TAGS.contains(&e.tag_name.as_str()))
}

fn create(document: &mut Document, node: &Node) -> NodeId {
    match node {
        Node::Text(text) => document.create_text(text.clone()),
        Node::Element(element) => {
            let mut attributes = AttrMap::default();
            for (name, value) in &element.attrs {
                attributes.insert((*name).to_string(), value.clone());
            }
            if !element.style.is_empty() {
                attributes.insert("style".to_string(), element.style.join("; "));
            }
            let made = document.create_element(element.tag, attributes);
            for child in &element.children {
                let child = create(document, child);
                document.append_child(made, child).expect("a shallow tree");
            }
            made
        }
    }
}

fn take(document: &mut Document, interaction: &mut style::InteractionState, step: &Step) {
    // (A refused insert — into a descendant, too deep — changes nothing.)
    let place = |document: &mut Document, parent: NodeId, at: usize, node: NodeId| {
        let before = document
            .get(parent)
            .and_then(|p| p.children.get(at).copied());
        if before != Some(node) {
            let _ = document.insert_node(parent, node, before);
        }
    };
    match step {
        Step::Attribute(id, name, value) => {
            let Some(node) = by_id(document, id) else {
                return;
            };
            let Some(element) = document.element_data_mut(node) else {
                return;
            };
            let old = match value {
                Some(value) => element
                    .attributes
                    .insert((*name).to_string(), value.clone()),
                None => element.attributes.remove(*name),
            };
            if old != *value {
                document.touch_attribute(node, name, old.as_deref());
            }
        }
        Step::Text(id, text) => {
            let children = by_id(document, id).and_then(|node| document.get(node));
            let child = children
                .into_iter()
                .flat_map(|data| data.children.iter().copied())
                .find(|child| document.text(*child).is_some());
            if let Some(child) = child {
                document.set_text(child, text.clone());
            }
        }
        Step::Remove(id) => {
            if let Some(node) = by_id(document, id) {
                document.detach(node);
            }
        }
        Step::Insert(parent, at, node) => {
            if let Some(parent) = by_id(document, parent).filter(|&p| !is_void(document, p)) {
                let made = create(document, node);
                place(document, parent, *at, made);
            }
        }
        Step::Move(id, parent, at) => {
            if let (Some(node), Some(parent)) = (by_id(document, id), by_id(document, parent))
                && !is_void(document, parent)
            {
                place(document, parent, *at, node);
            }
        }
        Step::Hover(id) => {
            interaction.hover = id.as_ref().and_then(|id| by_id(document, id));
        }
        Step::Focus(id) => {
            interaction.focus = id.as_ref().and_then(|id| by_id(document, id));
        }
    }
    // What has gone is no longer pointed at.
    for node in [&mut interaction.hover, &mut interaction.focus] {
        if node.is_some_and(|node| !document.is_connected(node)) {
            *node = None;
        }
    }
}

/// Which of the fast paths are on.
#[derive(Clone, Copy, Debug)]
struct Fast {
    style: bool,
    reuse: bool,
}

/// The first step whose view isn't a whole build's, and where they part.
fn run(case: &Steps, fast: Fast, paths: &mut Paths) -> Result<(), String> {
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            layout::reuse::force(None);
        }
    }
    layout::reuse::force(Some(fast.reuse));
    let _off = Off;
    let mut document = html::parse(&case.page.html()).expect("html5ever never fails");
    let sheets = [css::parse(&case.page.css()).expect("css::parse recovers")];
    let images = HashMap::new();
    let mut interaction = style::InteractionState::default();
    let whole = |document: &Document, interaction| {
        view::build_document_view(document, &sheets, 400, 300, None, &images, interaction)
            .expect("a parsed document always has a root")
    };
    let (mut last, mut kept, _) = view::build_document_view_keeping(
        &document,
        &sheets,
        400,
        300,
        None,
        &images,
        interaction,
        if fast.style {
            StyleKeep::Start
        } else {
            StyleKeep::No
        },
    )
    .expect("a parsed document always has a root");
    document.mark_changes();
    let mut most = largest(&last);
    for (number, step) in case.steps.iter().enumerate() {
        take(&mut document, &mut interaction, step);
        let keep = match kept.take() {
            Some(kept) => StyleKeep::From(Box::new(kept)),
            None => StyleKeep::No,
        };
        let Updated {
            view: next,
            layout: outcome,
            kept: kept_now,
            restyle,
            ..
        } = view::update_document_view(
            last,
            keep,
            &document,
            &sheets,
            400,
            300,
            None,
            &images,
            interaction,
        )
        .expect("a parsed document always has a root");
        document.mark_changes();
        paths.steps += 1;
        match outcome {
            PartialOutcome::Partial { .. } => paths.partial_layouts += 1,
            PartialOutcome::Whole(_) => {
                paths.layouts_with_boxes_taken += u64::from(layout::reuse::last_taken().0 > 0);
            }
        }
        paths.partial_styles += u64::from(restyle.is_some_and(style::Restyle::is_partial));
        let whole = whole(&document, interaction);
        most = most.max(largest(&whole));
        if let Err(at) = same_view(&next, &whole, most) {
            return Err(format!(
                "{at} [step {number}: {step:?}, {outcome:?}, {restyle:?}]"
            ));
        }
        last = next;
        kept = kept_now;
    }
    Ok(())
}

/// A box, for a person to read and to compare.
#[derive(Clone, Debug)]
struct Seen {
    name: String,
    /// Its content box. (Not its margins: the two layouts a whole build is
    /// made of write a collapsed one down differently, for the same place.)
    numbers: [f32; 4],
    clip: Option<layout::Rect>,
}

/// Every box in tree order.
fn boxes(view: &view::DocumentView) -> Vec<Seen> {
    let mut out = Vec::new();
    let mut stack = vec![&view.layout_root];
    while let Some(b) = stack.pop() {
        let node = match &b.box_type {
            layout::BoxType::BlockNode(n)
            | layout::BoxType::FlexNode(n)
            | layout::BoxType::GridNode(n)
            | layout::BoxType::TableNode(n) => Some(n),
            layout::BoxType::AnonymousBlock => None,
        };
        let name = node.map_or_else(
            || "anonymous".to_string(),
            |node| match &node.node_type {
                NodeType::Element(e) => {
                    let id = e.attributes.get("id").map_or("", String::as_str);
                    format!("<{}>#{id} {:?}", e.tag_name, layout::BoxKey::of(node))
                }
                other => format!("{other:?}"),
            },
        );
        let c = b.dimensions.content;
        out.push(Seen {
            name,
            numbers: [c.x, c.y, c.width, c.height],
            clip: node.and_then(|n| view.clips.clip_of(layout::BoxKey::of(n))),
        });
        stack.extend(b.children.iter().rev());
    }
    out
}

/// A clip that leaves nothing to see is that wherever it is.
fn seen_clip(clip: Option<layout::Rect>) -> Option<layout::Rect> {
    clip.map(|c| {
        if c.width > 0.01 && c.height > 0.01 {
            c
        } else {
            layout::Rect {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            }
        }
    })
}

/// The first box that differs. A size is a difference of coordinates, so it
/// may be off by the last bits of the largest one on the page.
fn same_boxes(fast: &[Seen], whole: &[Seen], largest: f32) -> Result<(), String> {
    let slack = (largest / 524_288.0).max(0.002);
    let near = |a: f32, b: f32| (a - b).abs() <= slack;
    for (f, w) in fast.iter().zip(whole) {
        let clip = match (seen_clip(f.clip), seen_clip(w.clip)) {
            (None, None) => true,
            (Some(f), Some(w)) => {
                near(f.x, w.x)
                    && near(f.y, w.y)
                    && near(f.width, w.width)
                    && near(f.height, w.height)
            }
            _ => false,
        };
        if f.name != w.name || !clip || !f.numbers.iter().zip(w.numbers).all(|(f, w)| near(*f, w)) {
            return Err(format!("fast {f:?}\n    whole {w:?}"));
        }
    }
    if fast.len() != whole.len() {
        return Err(format!("{} boxes, whole {}", fast.len(), whole.len()));
    }
    Ok(())
}

/// The largest coordinate on a page.
fn largest(view: &view::DocumentView) -> f32 {
    let numbers = boxes(view).into_iter().flat_map(|b| b.numbers);
    numbers.fold(0.0, |most, n| most.max(n.abs()))
}

/// `largest`: the largest coordinate the page has had (a box moved from
/// there keeps what its last bits were).
fn same_view(
    fast: &view::DocumentView,
    whole: &view::DocumentView,
    largest: f32,
) -> Result<(), String> {
    let links = |v: &view::DocumentView| {
        v.links
            .iter()
            .map(|l| (l.href.clone(), l.rect, seen_clip(l.clip), l.node))
            .collect::<Vec<_>>()
    };
    same_boxes(&boxes(fast), &boxes(whole), largest).map_err(|e| format!("boxes: {e}"))?;
    // (The rest is made of the boxes, and compared as tightly as
    // `same_but_rounding` does: not on a page with coordinates whose last
    // bits are more.)
    if largest > 2_000.0 {
        return Ok(());
    }
    view::same_but_rounding(&fast.commands, &whole.commands)
        .map_err(|e| format!("display-list: {e}"))?;
    view::same_but_rounding(&links(fast), &links(whole)).map_err(|e| format!("links: {e}"))?;
    view::same_but_rounding(&fast.document_height, &whole.document_height)
        .map_err(|e| format!("height: {e}"))
}

/// Judges `case`; a panic of the fast side alone is a failure too (the
/// whole build's own are the layout fuzzer's to find).
fn judge_steps(case: &Steps, fast: Fast, paths: &mut Paths) -> Result<(), Failure> {
    match quietly(|| run(case, fast, paths)) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(detail)) => Err(Failure {
            kind: Kind::FastMismatch,
            detail,
        }),
        Err(payload) => Err(Failure {
            kind: Kind::Panic,
            detail: panic_message(payload.as_ref()),
        }),
    }
}

/// Smaller and smaller, as long as it fails the same way.
fn shrink_steps(case: &Steps, kind: &Kind, fast: Fast) -> (Steps, Failure) {
    let mut current = case.clone();
    let mut paths = Paths::default();
    let mut failure = judge_steps(&current, fast, &mut paths).expect_err("a failing case");
    let mut tries = 0;
    'outer: loop {
        let fewer = (0..current.steps.len()).map(|i| {
            let mut smaller = current.clone();
            smaller.steps.remove(i);
            smaller
        });
        let pages = smaller_variants(&current.page)
            .into_iter()
            .map(|page| Steps {
                page,
                steps: current.steps.clone(),
            });
        let candidates: Vec<Steps> = fewer.chain(pages).collect();
        for candidate in candidates {
            tries += 1;
            if tries > 1_500 {
                break 'outer;
            }
            if let Err(smaller) = judge_steps(&candidate, fast, &mut paths)
                && smaller.kind == *kind
            {
                current = candidate;
                failure = smaller;
                continue 'outer;
            }
        }
        break;
    }
    (current, failure)
}

/// Runs `count` seeds from `first`; up to `most` failures, shrunk, each
/// with which fast path it takes to see it.
pub(super) fn run_steps(first: u64, count: u64, most: usize) -> (Paths, Vec<String>) {
    let all = Fast {
        style: true,
        reuse: true,
    };
    let mut paths = Paths::default();
    let mut failures = Vec::new();
    for seed in first..first + count {
        let case = steps_case(seed);
        // Huge values: coordinates whose last bits are whole pixels.
        if case.page.has_unbounded_values() {
            continue;
        }
        let Err(failure) = judge_steps(&case, all, &mut paths) else {
            continue;
        };
        eprintln!("[fuzz] seed {seed}: {}", failure.detail);
        let (small, small_failure) = shrink_steps(&case, &failure.kind, all);
        let without = |fast: Fast| judge_steps(&small, fast, &mut Paths::default()).is_ok();
        let needs = [
            (
                "the partial style pass",
                Fast {
                    style: false,
                    ..all
                },
            ),
            (
                "the layout cache",
                Fast {
                    reuse: false,
                    ..all
                },
            ),
        ];
        let needs: Vec<&str> = needs
            .iter()
            .filter(|(_, fast)| without(*fast))
            .map(|(name, _)| *name)
            .collect();
        failures.push(format!(
            "=== seed {seed}: {:?} — {}\n--- needs: {needs:?}\n--- html: {}\n--- css:\n{}--- steps: {:#?}",
            small_failure.kind,
            small_failure.detail,
            small.page.html(),
            small.page.css(),
            small.steps
        ));
        if failures.len() >= most {
            break;
        }
    }
    (paths, failures)
}
