//! Which elements a `class` change can restyle (compat round 8 3단계).
//!
//! A class added to or taken off element E changes what a selector
//! matches only where a compound of it that reads that class is evaluated
//! against E. Where that compound sits in the selector says which
//! elements the result can change on:
//!
//! - the rightmost compound (`.on`, `a.on::before`): E itself;
//! - a compound further left, with only `>` and descendant combinators
//!   between it and the rightmost (`.open .item`): descendants of E —
//!   those with the one thing the rightmost compound requires (its id,
//!   else a class, else its tag, as [`super::rule_index`] files it), or all
//!   of them when it requires none;
//! - with only sibling combinators in between (`.on + li`, `.a ~ .b`):
//!   E's following siblings — those with what the rightmost compound
//!   requires, or all of them (compat round 9 1c″: a sticky header's
//!   `.fixed + .content` used to restyle the whole page below it);
//! - with a sibling combinator and others in between (`.a ~ .b .c`,
//!   `.a > .b + .c`): E's subtree and its following siblings' subtrees,
//!   all of them.
//!
//! Anything else that reads a class — inside `:has()`, `:nth-child(… of
//! …)`, `::slotted()`, `:host()`, `::part()`, or in an `:is()`/`:where()`/
//! `:not()` argument left of a combinator of its own (the `.a` of
//! `:not(.a .b)`; `.b` is read where the `:not()` is) — reaches everywhere: the
//! style pass runs whole. A `[class]` attribute selector reads every
//! class, so it files under any class; so does `content: attr(class)`. A
//! `[class…=value]` (`*=`, `^=`, `~=`…) files under its own condition: a
//! change of the class text reaches what it reaches only when the
//! condition's answer on the old and new text differs (compat round 9 1c⁗:
//! yna's `.comp-box [class*=img-con] [class*=label-box]` made every class
//! change on its body restyle all 6,607 nodes below).
//! Classes are filed lower-cased (quirks mode matches them so).
//!
//! Other attributes file the same way by their lower-cased name, from
//! attribute selectors (`[aria-expanded=true] .menu`) and `attr()` in
//! `content` — for the attributes that nothing else in the style pass
//! reads (`restyle`'s list: no state pseudo-class or presentational hint
//! looks at them).
//!
//! `:target`, `:active` and the focus states file the same way ([`Mark`]),
//! with what their own compound requires: a page's
//! `li:target` says nothing of a heading a link goes to, its `input:focus`
//! nothing of a link that was pressed.
//!
//! Wrong here means a stale style on screen, so this errs wide, as
//! [`super::hover_reach`] does.

use std::collections::{HashMap, HashSet};

use selectors::attr::{AttrSelectorOperator, CaseSensitivity};
use selectors::parser::{Combinator, Component};

use super::{ContentItem, MiniBrowserSelectorImpl, NonTSPseudoClass, Rule, Value};
use crate::dom::ElementData;

type InnerSelector = selectors::parser::Selector<MiniBrowserSelectorImpl>;

/// What a change of one class can restyle.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reach {
    /// The element itself.
    pub own: bool,
    /// Descendants with one of these (lower-cased tags).
    pub descendants: HashSet<Need>,
    /// Every descendant.
    pub all_descendants: bool,
    /// A selector that makes it so, for diagnostics (compat round 9 1c‴:
    /// yna's body class reached all 6,607 nodes below it).
    pub all_descendants_from: Option<String>,
    /// The element's subtree and its following siblings' subtrees.
    pub siblings: bool,
    /// Following siblings with one of these.
    pub later_siblings: HashSet<Need>,
    /// Every following sibling.
    pub all_later_siblings: bool,
    /// Anything: run the style pass whole.
    pub everywhere: bool,
}

/// One thing a compound requires of its element.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Need {
    Id(String),
    /// Lower-cased.
    Class(String),
    /// Lower-cased.
    Tag(String),
}

impl Need {
    /// Whether `element` has it.
    pub fn is_met_by(&self, element: &ElementData) -> bool {
        match self {
            Need::Id(want) => element.attributes.get("id") == Some(want),
            Need::Class(want) => element.attributes.get("class").is_some_and(|class| {
                class
                    .split_ascii_whitespace()
                    .any(|c| c.eq_ignore_ascii_case(want))
            }),
            Need::Tag(want) => element.tag_name.eq_ignore_ascii_case(want),
        }
    }
}

impl Reach {
    /// Fold `other` in.
    pub fn merge(&mut self, other: &Reach) {
        self.own |= other.own;
        self.descendants.extend(other.descendants.iter().cloned());
        self.all_descendants |= other.all_descendants;
        if self.all_descendants_from.is_none() {
            self.all_descendants_from = other.all_descendants_from.clone();
        }
        self.siblings |= other.siblings;
        self.later_siblings
            .extend(other.later_siblings.iter().cloned());
        self.all_later_siblings |= other.all_later_siblings;
        self.everywhere |= other.everywhere;
    }

    fn file(&mut self, relation: &Relation) {
        match relation {
            Relation::Own => self.own = true,
            Relation::Descendants(Some(need)) => {
                self.descendants.insert(need.clone());
            }
            Relation::Descendants(None) => self.all_descendants = true,
            Relation::Siblings => self.siblings = true,
            Relation::LaterSiblings(Some(need)) => {
                self.later_siblings.insert(need.clone());
            }
            Relation::LaterSiblings(None) => self.all_later_siblings = true,
            Relation::Everywhere => self.everywhere = true,
        }
    }

    fn note_from(&mut self, from: Option<String>) {
        if self.all_descendants && self.all_descendants_from.is_none() {
            self.all_descendants_from = from;
        }
    }

    /// Whether a change can restyle anything at all.
    pub fn is_empty(&self) -> bool {
        *self == Reach::default()
    }
}

/// Where the elements whose style a class change can move sit.
#[derive(Clone)]
enum Relation {
    Own,
    Descendants(Option<Need>),
    Siblings,
    LaterSiblings(Option<Need>),
    Everywhere,
}

/// One `[class<op>=value]` test on the whole class text.
#[derive(Clone, PartialEq, Eq)]
pub struct ClassCondition {
    operator: AttrSelectorOperator,
    value: String,
}

impl std::fmt::Debug for ClassCondition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut op = String::new();
        let _ = cssparser::ToCss::to_css(&self.operator, &mut op);
        write!(f, "[class{op}{:?}]", self.value)
    }
}

impl ClassCondition {
    /// The answer on a class text (`None` = no `class`), either case
    /// sensitivity — the reach errs wide: a flag or a document mode that
    /// changes it is not looked at.
    fn answers(&self, text: Option<&str>) -> [bool; 2] {
        [
            CaseSensitivity::CaseSensitive,
            CaseSensitivity::AsciiCaseInsensitive,
        ]
        .map(|case| text.is_some_and(|text| self.operator.eval_str(text, &self.value, case)))
    }
}

/// A state one element has, or one and those around it: it comes to an
/// element and leaves it, with no attribute that says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    Target,
    Active,
    Focus,
    FocusVisible,
    FocusWithin,
}

impl Mark {
    fn read_by(class: &NonTSPseudoClass) -> Option<Mark> {
        match class {
            NonTSPseudoClass::Target => Some(Mark::Target),
            NonTSPseudoClass::Active => Some(Mark::Active),
            NonTSPseudoClass::Focus => Some(Mark::Focus),
            NonTSPseudoClass::FocusVisible => Some(Mark::FocusVisible),
            NonTSPseudoClass::FocusWithin => Some(Mark::FocusWithin),
            _ => None,
        }
    }
}

/// What a `class` change can restyle in one sheet (or several,
/// [`ClassReach::merge`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClassReach {
    by_class: HashMap<String, Reach>,
    /// What any class change reaches (`[class…]`, `attr(class)`).
    any_class: Reach,
    /// What a change of another attribute reaches, by its lower-cased
    /// name (`[data-open]`, `[aria-expanded=true] .menu`,
    /// `content: attr(title)`).
    by_attribute: HashMap<String, Reach>,
    /// What a `[class…=value]` reaches, by its condition: applies to a
    /// class change only when the condition's answer moves.
    conditional: Vec<(ClassCondition, Reach)>,
    /// What a mark coming to or leaving an element reaches, by what the
    /// compound that reads it requires of that element.
    marks: HashMap<(Mark, Option<Need>), Reach>,
    /// The selector being scanned, as text, while it files every
    /// descendant (for [`Reach::all_descendants_from`]).
    from: Option<String>,
}

impl ClassReach {
    /// The reach of these rules.
    pub fn of(rules: &[Rule]) -> Self {
        let mut reach = ClassReach::default();
        for rule in rules {
            for declaration in &rule.declarations {
                if declaration.name != "content" {
                    continue;
                }
                if let Value::Content(content) = &declaration.value {
                    let reads_class = content
                        .items
                        .iter()
                        .chain(content.alt.iter().flatten())
                        .any(|item| {
                            matches!(item, ContentItem::Attr(name) if name.eq_ignore_ascii_case("class"))
                        });
                    if reads_class {
                        reach.any_class.own = true;
                    }
                    let items = content.items.iter().chain(content.alt.iter().flatten());
                    for item in items {
                        if let ContentItem::Attr(name) = item
                            && !name.eq_ignore_ascii_case("class")
                        {
                            reach.file_attribute(name, &Relation::Own);
                        }
                    }
                }
            }
            for selector in rule.selectors.list().slice() {
                // A pseudo-element other than `::before`/`::after` never
                // matches anything.
                if selector.has_pseudo_element()
                    && !super::rule_index::is_generated_content_selector(selector)
                {
                    continue;
                }
                reach.scan(selector);
            }
        }
        reach
    }

    /// Fold `other` in.
    pub fn merge(&mut self, other: &ClassReach) {
        for (class, reach) in &other.by_class {
            self.by_class.entry(class.clone()).or_default().merge(reach);
        }
        self.any_class.merge(&other.any_class);
        for (condition, reach) in &other.conditional {
            self.file_condition(condition.clone(), reach);
        }
        for (key, reach) in &other.marks {
            self.marks.entry(key.clone()).or_default().merge(reach);
        }
        for (name, reach) in &other.by_attribute {
            self.by_attribute
                .entry(name.clone())
                .or_default()
                .merge(reach);
        }
    }

    /// What any change of the `class` attribute's text can restyle — the
    /// rules that read it whole (`[class="a b"]`, `[class]`,
    /// `attr(class)`), even when its tokens stay (`"a b"` → `"b a"`).
    pub fn of_attribute(&self) -> &Reach {
        &self.any_class
    }

    /// What the `[class…=value]` conditions reach for a class text that
    /// went from `before` to `after` (`None` = absent): those whose answer
    /// moved.
    pub fn of_class_text(&self, before: Option<&str>, after: Option<&str>) -> Reach {
        let mut reach = Reach::default();
        for (condition, r) in &self.conditional {
            if condition.answers(before) != condition.answers(after) {
                reach.merge(r);
            }
        }
        reach
    }

    /// What `mark` coming to `element`, or leaving it, can restyle.
    pub fn of_mark(&self, mark: Mark, element: &ElementData) -> Reach {
        let mut reach = Reach::default();
        if self.marks.is_empty() {
            return reach;
        }
        let id = element.attributes.get("id").cloned().map(Need::Id);
        let class = element.attributes.get("class");
        let classes = class.into_iter().flat_map(|c| c.split_ascii_whitespace());
        let classes = classes.map(|class| Need::Class(class.to_ascii_lowercase()));
        let tag = Need::Tag(element.tag_name.to_ascii_lowercase());
        let needs = id.into_iter().chain(classes).chain([tag]).map(Some);
        for need in needs.chain([None]) {
            if let Some(r) = self.marks.get(&(mark, need)) {
                reach.merge(r);
            }
        }
        reach
    }

    fn file_condition(&mut self, condition: ClassCondition, reach: &Reach) {
        match self.conditional.iter_mut().find(|(c, _)| *c == condition) {
            Some((_, r)) => r.merge(reach),
            None => self.conditional.push((condition, reach.clone())),
        }
    }

    /// What a change of `class` (one token, any case) can restyle.
    pub fn of_class(&self, class: &str) -> Reach {
        let mut reach = self.any_class.clone();
        if let Some(own) = self.by_class.get(&class.to_ascii_lowercase()) {
            reach.merge(own);
        }
        reach
    }

    /// What a change of the attribute `name` (not `class`; any case) can
    /// restyle through the sheet's selectors and `attr()`.
    pub fn of_named_attribute(&self, name: &str) -> Reach {
        self.by_attribute
            .get(&name.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default()
    }

    fn file_attribute(&mut self, name: &str, relation: &Relation) {
        let from = self.from.clone();
        let reach = if name.eq_ignore_ascii_case("class") {
            &mut self.any_class
        } else {
            self.by_attribute
                .entry(name.to_ascii_lowercase())
                .or_default()
        };
        reach.file(relation);
        reach.note_from(from);
    }

    fn file_class(&mut self, class: &str, relation: &Relation) {
        let from = self.from.clone();
        let reach = self.by_class.entry(class.to_ascii_lowercase()).or_default();
        reach.file(relation);
        reach.note_from(from);
    }

    fn scan(&mut self, selector: &InnerSelector) {
        // Compounds right to left, each with the combinators between it
        // and the rightmost.
        let mut compounds: Vec<Vec<&Component<MiniBrowserSelectorImpl>>> = vec![Vec::new()];
        let mut combinators: Vec<Combinator> = Vec::new();
        for component in selector.iter_raw_match_order() {
            match component {
                // `a.on::before` — one element.
                Component::Combinator(Combinator::PseudoElement) => {}
                Component::Combinator(combinator) => {
                    combinators.push(*combinator);
                    compounds.push(Vec::new());
                }
                other => compounds
                    .last_mut()
                    .expect("one compound at least")
                    .push(other),
            }
        }
        let rightmost_need = need(&compounds[0]);
        for (k, compound) in compounds.iter().enumerate() {
            let between = &combinators[..k];
            let relation = if k == 0 {
                Relation::Own
            } else if between
                .iter()
                .any(|c| matches!(c, Combinator::SlotAssignment | Combinator::Part))
            {
                Relation::Everywhere
            } else if between
                .iter()
                .all(|c| matches!(c, Combinator::NextSibling | Combinator::LaterSibling))
            {
                Relation::LaterSiblings(rightmost_need.clone())
            } else if between
                .iter()
                .any(|c| matches!(c, Combinator::NextSibling | Combinator::LaterSibling))
            {
                Relation::Siblings
            } else {
                Relation::Descendants(rightmost_need.clone())
            };
            if matches!(relation, Relation::Descendants(None)) {
                self.from = Some(cssparser::ToCss::to_css_string(selector));
            }
            self.compound(compound, &relation);
            self.from = None;
        }
    }

    fn compound(&mut self, parts: &[&Component<MiniBrowserSelectorImpl>], relation: &Relation) {
        for part in parts {
            match part {
                Component::Class(name) => self.file_class(&name.0, relation),
                Component::AttributeInNoNamespace {
                    local_name,
                    operator,
                    value,
                    ..
                } if local_name.0.eq_ignore_ascii_case("class") => {
                    let mut reach = Reach::default();
                    reach.file(relation);
                    reach.note_from(self.from.clone());
                    let condition = ClassCondition {
                        operator: *operator,
                        value: value.0.clone(),
                    };
                    self.file_condition(condition, &reach);
                }
                Component::AttributeInNoNamespaceExists { local_name, .. }
                | Component::AttributeInNoNamespace { local_name, .. } => {
                    self.file_attribute(&local_name.0, relation);
                }
                Component::NonTSPseudoClass(class) => {
                    let Some(mark) = Mark::read_by(class) else {
                        continue;
                    };
                    let mut reach = Reach::default();
                    reach.file(relation);
                    reach.note_from(self.from.clone());
                    // (Everywhere: `parts` may be several compounds'.)
                    let need = need(parts).filter(|_| !reach.everywhere);
                    self.marks.entry((mark, need)).or_default().merge(&reach);
                }
                Component::AttributeOther(attribute) => {
                    self.file_attribute(&attribute.local_name.0, relation);
                }
                // An argument's rightmost compound is evaluated on this
                // same element; anything further left in it, elsewhere.
                Component::Is(list) | Component::Where(list) | Component::Negation(list) => {
                    for argument in list.slice() {
                        self.argument(argument, relation);
                    }
                }
                Component::Has(relative) => {
                    for r in relative.iter() {
                        self.everywhere_in(&r.selector);
                    }
                }
                Component::NthOf(data) => {
                    for selector in data.selectors() {
                        self.everywhere_in(selector);
                    }
                }
                Component::Slotted(inner) | Component::Host(Some(inner)) => {
                    self.everywhere_in(inner);
                }
                _ => {}
            }
        }
    }

    fn argument(&mut self, argument: &InnerSelector, relation: &Relation) {
        let (mut compound, mut elsewhere) = (Vec::new(), Vec::new());
        let mut further_left = false;
        for component in argument.iter_raw_match_order() {
            match component {
                Component::Combinator(Combinator::PseudoElement) => {}
                Component::Combinator(_) => further_left = true,
                other if further_left => elsewhere.push(other),
                other => compound.push(other),
            }
        }
        self.compound(&compound, relation);
        self.compound(&elsewhere, &Relation::Everywhere);
    }

    /// Every class `selector` reads reaches everywhere.
    fn everywhere_in(&mut self, selector: &InnerSelector) {
        let mut parts = Vec::new();
        for component in selector.iter_raw_match_order() {
            if !matches!(component, Component::Combinator(_)) {
                parts.push(component);
            }
        }
        self.compound(&parts, &Relation::Everywhere);
    }
}

/// The rarest thing a compound requires of its element (id > class > tag),
/// top-level components only — like `rule_index::key`.
fn need(parts: &[&Component<MiniBrowserSelectorImpl>]) -> Option<Need> {
    let mut class = None;
    let mut tag = None;
    for part in parts {
        match part {
            Component::ID(id) => return Some(Need::Id(id.0.clone())),
            Component::Class(name) if class.is_none() => {
                class = Some(name.0.to_ascii_lowercase());
            }
            Component::LocalName(local) if tag.is_none() => {
                tag = Some(local.lower_name.0.to_ascii_lowercase());
            }
            _ => {}
        }
    }
    class.map(Need::Class).or(tag.map(Need::Tag))
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::{ClassReach, Mark, Need};

    fn reach(css: &str) -> ClassReach {
        ClassReach::of(&parse(css).unwrap().rules)
    }

    #[test]
    fn where_a_class_sits_says_what_it_restyles() {
        let r = reach(
            ".on { color: red } .open .item { color: red } .open > b { color: red } \
             .x + li { color: red } .Mixed { color: red }",
        );
        assert!(r.of_class("on").own && !r.of_class("on").all_descendants);
        let open = r.of_class("open");
        assert!(!open.own && !open.siblings && !open.everywhere);
        assert!(open.descendants.contains(&Need::Class("item".into())));
        assert!(open.descendants.contains(&Need::Tag("b".into())));
        assert!(!r.of_class("x").siblings);
        assert!(
            r.of_class("x")
                .later_siblings
                .contains(&Need::Tag("li".into()))
        );
        assert!(r.of_class("mixed").own && r.of_class("MIXED").own);
        assert!(r.of_class("nowhere").is_empty());
    }

    #[test]
    fn siblings_alone_reach_the_siblings_and_more_reaches_their_subtrees() {
        let r =
            reach(".fixed + .content {} .a ~ * {} .b ~ .c .d {} .e > .f + .g {} .h ~ i ~ .j {}");
        let fixed = r.of_class("fixed");
        assert!(!fixed.siblings && !fixed.own);
        assert_eq!(fixed.later_siblings.len(), 1);
        assert!(r.of_class("a").all_later_siblings && !r.of_class("a").siblings);
        assert!(r.of_class("b").siblings);
        assert!(r.of_class("e").siblings);
        // `.f` sits one sibling step from the rightmost.
        assert!(
            r.of_class("f")
                .later_siblings
                .contains(&Need::Class("g".into()))
        );
        assert!(
            r.of_class("h")
                .later_siblings
                .contains(&Need::Class("j".into()))
        );
    }

    #[test]
    fn a_reach_to_every_descendant_keeps_a_selector_that_made_it() {
        let r = reach(".p .a {} .p [data-x] {} .q * {}");
        assert_eq!(
            r.of_class("p").all_descendants_from.as_deref(),
            Some(".p [data-x]")
        );
        assert_eq!(
            r.of_class("q").all_descendants_from.as_deref(),
            Some(".q *")
        );
        assert_eq!(r.of_class("a").all_descendants_from, None);
    }

    #[test]
    fn far_reads_reach_everywhere_and_class_attributes_reach_any_class() {
        assert!(reach(".a:is(.b .c) {}").of_class("b").everywhere);
        let c = reach(".a:is(.b .c) {}").of_class("c");
        assert!(c.own && !c.everywhere);
        assert!(reach(".a :not(.n) {}").of_class("n").own);
        assert!(reach(".p * {}").of_class("p").all_descendants);
        // `[class…=value]`: only when the answer on the class text moves.
        let z = reach("[class~=z] {}");
        assert!(z.of_class("anything").is_empty());
        assert!(z.of_class_text(Some("a"), Some("a z")).own);
        assert!(z.of_class_text(Some("a"), Some("a b")).is_empty());
        let span = reach("[class^=z] span {}");
        assert_eq!(span.of_class_text(None, Some("zed")).descendants.len(), 1);
        assert!(span.of_class_text(Some("a"), Some("b")).is_empty());
        assert!(reach("[class] {}").of_class("anything").own);
        assert!(
            reach("b::before { content: attr(class) }")
                .of_class("w")
                .own
        );
        assert!(reach("i.k::before { content: 'x' }").of_class("k").own);
        assert!(reach("::-webkit-scrollbar.k {}").of_class("k").is_empty());
    }

    #[test]
    fn other_attributes_file_by_their_name() {
        let r = reach(
            "[aria-expanded=true] + .menu {} [data-open] .item {} b[ROLE=tab] {} \
             p::after { content: attr(title) } i:is([data-far] *) {}",
        );
        assert!(
            r.of_named_attribute("aria-expanded")
                .later_siblings
                .contains(&Need::Class("menu".into()))
        );
        let open = r.of_named_attribute("data-open");
        assert!(open.descendants.contains(&Need::Class("item".into())) && !open.own);
        assert!(r.of_named_attribute("role").own);
        assert!(r.of_named_attribute("title").own);
        assert!(r.of_named_attribute("data-far").everywhere);
        assert!(r.of_named_attribute("data-none").is_empty());
        assert!(r.of_class("menu").own && r.of_attribute().is_empty());
    }

    #[test]
    fn a_target_reaches_only_where_its_compound_can_match() {
        let on = |css: &str, html: &str| {
            let document = crate::html::parse(html).unwrap();
            let mut node = document.body().unwrap();
            while let Some(&child) = document.get(node).unwrap().children.first() {
                node = child;
            }
            reach(css).of_mark(Mark::Target, document.element_data(node).unwrap())
        };
        let heading = "<body><h2 id=a class='t On'></h2></body>";
        assert!(on("li:target {} .x:target p {} #b:target {} h2 {}", heading).is_empty());
        assert!(on("ol li:target ~ p {} li:not(:has(p)):target {}", heading).is_empty());
        for css in [
            ":target {}",
            "h2:target {}",
            ".on:target {}",
            "#a:target {}",
            ":is(p, h2:target) {}",
            ":not(:target) {}",
            "h2:target::before {}",
        ] {
            let r = on(css, heading);
            assert!(r.own && !r.all_descendants && !r.everywhere, "{css}");
        }
        let r = on(":target > .x {} h2:target + p {}", heading);
        assert!(!r.own && r.descendants.contains(&Need::Class("x".into())));
        assert!(r.later_siblings.contains(&Need::Tag("p".into())));
        for css in [
            "p:has(:target) {}",
            "p:has(li:target) {}",
            "li:nth-child(1 of :target) {}",
        ] {
            if let Ok(sheet) = parse(css) {
                let everywhere = on(css, heading).everywhere;
                assert!(everywhere || sheet.rules.is_empty(), "{css}");
            }
        }
    }

    #[test]
    fn each_focus_state_files_for_itself() {
        let r = reach(
            "a:focus {} .f:focus-within > label {} input:focus-visible + i {} \
             :is(.p:focus b) {} :focus-within {}",
        );
        let element = |tag: &str, class: &str| {
            let html = format!("<body><{tag} class='{class}'></{tag}></body>");
            let document = crate::html::parse(&html).unwrap();
            let node = document.get(document.body().unwrap()).unwrap().children[0];
            document.element_data(node).unwrap().clone()
        };
        let a = element("a", "f");
        assert!(r.of_mark(Mark::Target, &a).is_empty());
        assert!(r.of_mark(Mark::FocusVisible, &a).is_empty());
        // `.p:focus` is read on an ancestor: any element's may matter...
        assert!(r.of_mark(Mark::Focus, &a).own && r.of_mark(Mark::Focus, &a).everywhere);
        // ...and `.q:focus` on the element itself, whatever is left of it.
        let r2 = reach("i:not(.p .q:focus) + b {} :not(.p:active > .q:focus) {}");
        assert!(r2.of_mark(Mark::Focus, &a).is_empty());
        assert!(r2.of_mark(Mark::Active, &a).everywhere);
        let q = r2.of_mark(Mark::Focus, &element("i", "q"));
        assert!(q.own && !q.everywhere);
        assert!(q.later_siblings.contains(&Need::Tag("b".into())));
        let within = r.of_mark(Mark::FocusWithin, &a);
        assert!(within.own && within.descendants.contains(&Need::Tag("label".into())));
        let input = element("input", "");
        assert!(r.of_mark(Mark::FocusWithin, &input).descendants.is_empty());
        let visible = r.of_mark(Mark::FocusVisible, &input);
        assert!(!visible.own && visible.later_siblings.contains(&Need::Tag("i".into())));
    }
}
