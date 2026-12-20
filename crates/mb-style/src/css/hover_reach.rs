//! Which elements a `:hover` / `:active` change can restyle (compat round
//! 8 1c).
//!
//! A pointer move changes what `:hover` matches — and, while the button is
//! down, `:active` — only on the elements of the old and the new hovered
//! chain (the hovered element and its flat-tree ancestors,
//! `dom_select::ancestor_chain_engaged`). A selector can change its result
//! only if one of its compounds that reads that state is evaluated against
//! such an element. So for every compound that reads it, filed at parse
//! time, one thing that compound requires of its element — its id, else a
//! class, else its tag (as [`super::rule_index`] files a selector), the
//! same matching rules — and a chain element that has none of them can't
//! restyle anything.
//!
//! A compound with no id, class or tag but an attribute test is keyed by
//! that test (compat round 9 3단계: yna's
//! `[class*=btn-type][class*=tip0]:hover::after` sent every hover on the
//! page through a whole style pass, ~140 ms): the element must have the
//! attribute and, where the test has a value, pass it — either case
//! sensitivity, so it errs wide.
//!
//! When a compound requires none of these (`:hover`, `*:hover`), or the state is read where the element it is read
//! on isn't the compound's own or on the chain — `:has()` (`.a:has(+ .b:hover)`
//! restyles a sibling), `:nth-child(… of …)`, `::slotted()`, `:host()` —
//! the reach is everywhere and every change counts. (The parser rejects
//! `:has()` and `of` today; they are here so the day it takes them this
//! stays right.)
//!
//! Wrong here means a stale hover style on screen, so this errs wide: a
//! selector that reads the state anywhere it doesn't understand reaches
//! everywhere.

use std::collections::HashSet;

use selectors::attr::{AttrSelectorOperator, CaseSensitivity};
use selectors::parser::{Combinator, Component};

use crate::dom::AttrMap;

use super::{MiniBrowserSelectorImpl, NonTSPseudoClass, Rule};

type InnerSelector = selectors::parser::Selector<MiniBrowserSelectorImpl>;

/// What a `:hover`/`:active` change can reach in one sheet (or several,
/// [`HoverReach::merge`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HoverReach {
    ids: HashSet<String>,
    classes: HashSet<String>,
    /// Lower-cased.
    tags: HashSet<String>,
    /// Attribute tests of compounds with no id, class or tag.
    attributes: Vec<AttributeNeed>,
    /// Some compound reads the state with nothing to key it by.
    everywhere: bool,
    /// The first selectors that made it so (three at most), and how many
    /// did, for the style plan's profile line (compat round 9: yna's one
    /// hover frame ran the style pass whole, ~135 ms, with no rule to show
    /// for it).
    everywhere_from: Vec<String>,
    everywhere_count: usize,
}

/// How many selectors [`HoverReach::everywhere_from`] names.
const NAMED: usize = 3;

/// `[name]` or `[name<op>value]`; the name lower-cased.
#[derive(Clone, PartialEq, Eq)]
struct AttributeNeed {
    name: String,
    test: Option<(AttrSelectorOperator, String)>,
}

impl std::fmt::Debug for AttributeNeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.test {
            None => write!(f, "[{}]", self.name),
            Some((operator, value)) => {
                let mut op = String::new();
                let _ = cssparser::ToCss::to_css(operator, &mut op);
                write!(f, "[{}{op}{value:?}]", self.name)
            }
        }
    }
}

impl AttributeNeed {
    fn holds(&self, attributes: &AttrMap) -> bool {
        attributes
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(&self.name))
            .any(|(_, value)| match &self.test {
                None => true,
                Some((operator, expected)) => [
                    CaseSensitivity::CaseSensitive,
                    CaseSensitivity::AsciiCaseInsensitive,
                ]
                .into_iter()
                .any(|case| operator.eval_str(value, expected, case)),
            })
    }
}

/// One thing a compound requires of its element.
#[derive(Clone)]
enum Need {
    Id(String),
    Class(String),
    Tag(String),
    Attribute(AttributeNeed),
}

impl HoverReach {
    /// The reach of these rules' selectors.
    pub fn of(rules: &[Rule]) -> Self {
        let mut reach = HoverReach::default();
        for rule in rules {
            for selector in rule.selectors.list().slice() {
                // A pseudo-element other than `::before`/`::after` never
                // matches anything (`::-webkit-scrollbar-thumb:hover`).
                if selector.has_pseudo_element()
                    && !super::rule_index::is_generated_content_selector(selector)
                {
                    continue;
                }
                let was = reach.everywhere;
                reach.everywhere = false;
                reach.scan(selector, None);
                if reach.everywhere {
                    reach.everywhere_count += 1;
                    if reach.everywhere_from.len() < NAMED {
                        reach
                            .everywhere_from
                            .push(cssparser::ToCss::to_css_string(selector));
                    }
                }
                reach.everywhere |= was;
            }
        }
        reach
    }

    /// Whether no selector reads `:hover` or `:active` at all.
    pub fn is_empty(&self) -> bool {
        !self.everywhere
            && self.ids.is_empty()
            && self.classes.is_empty()
            && self.tags.is_empty()
            && self.attributes.is_empty()
    }

    /// Whether some compound reads the state with nothing to key it by, or
    /// where its reach isn't the element's own subtree and later siblings
    /// (`:has()` and the like).
    pub fn reaches_everywhere(&self) -> bool {
        self.everywhere
    }

    /// The first selectors that reach everywhere (three at most), and how
    /// many do (empty and 0 when none does).
    pub fn everywhere_from(&self) -> (&[String], usize) {
        (&self.everywhere_from, self.everywhere_count)
    }

    /// Fold `other` in.
    pub fn merge(&mut self, other: &HoverReach) {
        self.everywhere |= other.everywhere;
        for from in &other.everywhere_from {
            if self.everywhere_from.len() < NAMED {
                self.everywhere_from.push(from.clone());
            }
        }
        self.everywhere_count += other.everywhere_count;
        for attribute in &other.attributes {
            if !self.attributes.contains(attribute) {
                self.attributes.push(attribute.clone());
            }
        }
        self.ids.extend(other.ids.iter().cloned());
        self.classes.extend(other.classes.iter().cloned());
        self.tags.extend(other.tags.iter().cloned());
    }

    /// Whether a change of `:hover`/`:active` on an element with this tag
    /// name and these attributes may restyle anything.
    pub fn may_reach(&self, tag: &str, attributes: &AttrMap) -> bool {
        if self.everywhere {
            return true;
        }
        let id = attributes.get("id").map(String::as_str);
        let class = attributes.get("class").map(String::as_str);
        if id.is_some_and(|id| self.ids.contains(id)) {
            return true;
        }
        if class.is_some_and(|class| {
            class
                .split_ascii_whitespace()
                .any(|token| self.classes.contains(token))
        }) {
            return true;
        }
        if !self.tags.is_empty() && self.tags.contains(&tag.to_ascii_lowercase()) {
            return true;
        }
        self.attributes
            .iter()
            .any(|attribute| attribute.holds(attributes))
    }

    fn file(&mut self, need: Option<Need>) {
        match need {
            Some(Need::Id(id)) => {
                self.ids.insert(id);
            }
            Some(Need::Class(class)) => {
                self.classes.insert(class);
            }
            Some(Need::Tag(tag)) => {
                self.tags.insert(tag);
            }
            Some(Need::Attribute(attribute)) => {
                if !self.attributes.contains(&attribute) {
                    self.attributes.push(attribute);
                }
            }
            None => self.everywhere = true,
        }
    }

    /// File every compound of `selector` that reads the state. `outer` is
    /// what the compound around a `:is()`/`:where()`/`:not()` argument
    /// requires: the argument's rightmost compound is evaluated on that
    /// same element.
    fn scan(&mut self, selector: &InnerSelector, outer: Option<&Need>) {
        let mut compound: Vec<&Component<MiniBrowserSelectorImpl>> = Vec::new();
        let mut rightmost = true;
        let finish = |reach: &mut Self, parts: &mut Vec<_>, rightmost: bool| {
            reach.compound(parts, if rightmost { outer } else { None });
            parts.clear();
        };
        for component in selector.iter_raw_match_order() {
            match component {
                // `a:hover::before` — one element.
                Component::Combinator(Combinator::PseudoElement) => {}
                Component::Combinator(_) => {
                    finish(self, &mut compound, rightmost);
                    rightmost = false;
                }
                other => compound.push(other),
            }
        }
        finish(self, &mut compound, rightmost);
    }

    fn compound(&mut self, parts: &[&Component<MiniBrowserSelectorImpl>], outer: Option<&Need>) {
        let own = need(parts);
        let need = own.as_ref().or(outer);
        for part in parts {
            match part {
                Component::NonTSPseudoClass(NonTSPseudoClass::Hover | NonTSPseudoClass::Active) => {
                    self.file(need.cloned());
                }
                Component::Is(list) | Component::Where(list) | Component::Negation(list) => {
                    for argument in list.slice() {
                        self.scan(argument, need);
                    }
                }
                Component::Has(relative) if relative.iter().any(|r| reads_state(&r.selector)) => {
                    self.everywhere = true;
                }
                Component::NthOf(data) if data.selectors().iter().any(reads_state) => {
                    self.everywhere = true;
                }
                Component::Slotted(inner) | Component::Host(Some(inner)) if reads_state(inner) => {
                    self.everywhere = true;
                }
                _ => {}
            }
        }
    }
}

/// The rarest thing a compound requires of its element (an id, else a
/// class, else a tag, else an attribute test), top-level components only —
/// like `rule_index::key` for the first three.
fn need(parts: &[&Component<MiniBrowserSelectorImpl>]) -> Option<Need> {
    let mut class = None;
    let mut tag = None;
    let mut attribute = None;
    for part in parts {
        match part {
            Component::ID(id) => return Some(Need::Id(id.0.clone())),
            Component::Class(name) if class.is_none() => class = Some(name.0.clone()),
            Component::LocalName(local) if tag.is_none() => {
                tag = Some(local.lower_name.0.to_ascii_lowercase())
            }
            Component::AttributeInNoNamespaceExists { local_name, .. } if attribute.is_none() => {
                attribute = Some(AttributeNeed {
                    name: local_name.0.to_ascii_lowercase(),
                    test: None,
                });
            }
            Component::AttributeInNoNamespace {
                local_name,
                operator,
                value,
                ..
            } if attribute.is_none() => {
                attribute = Some(AttributeNeed {
                    name: local_name.0.to_ascii_lowercase(),
                    test: Some((*operator, value.0.clone())),
                });
            }
            _ => {}
        }
    }
    class
        .map(Need::Class)
        .or(tag.map(Need::Tag))
        .or(attribute.map(Need::Attribute))
}

/// Whether `selector` reads `:hover`/`:active` anywhere in it.
fn reads_state(selector: &InnerSelector) -> bool {
    selector
        .iter_raw_match_order()
        .any(|component| match component {
            Component::NonTSPseudoClass(class) => {
                matches!(class, NonTSPseudoClass::Hover | NonTSPseudoClass::Active)
            }
            Component::Is(list) | Component::Where(list) | Component::Negation(list) => {
                list.slice().iter().any(reads_state)
            }
            Component::Has(relative) => relative.iter().any(|r| reads_state(&r.selector)),
            Component::NthOf(data) => data.selectors().iter().any(reads_state),
            Component::Slotted(inner) | Component::Host(Some(inner)) => reads_state(inner),
            _ => false,
        })
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::HoverReach;
    use crate::dom::AttrMap;

    fn reach(css: &str) -> HoverReach {
        HoverReach::of(&parse(css).unwrap().rules)
    }

    /// Whether `r` may reach an element with this tag and these
    /// attributes.
    fn at(r: &HoverReach, tag: &str, attributes: &[(&str, &str)]) -> bool {
        let map: AttrMap = attributes
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        r.may_reach(tag, &map)
    }

    #[test]
    fn a_hover_compound_is_keyed_by_what_it_requires() {
        let r = reach(".nav:hover .item { color: red } #menu:hover {} A:hover {} .x .y {}");
        assert!(at(&r, "div", &[("class", "top nav")]));
        assert!(at(&r, "div", &[("id", "menu")]));
        assert!(at(&r, "a", &[]));
        // `.item` and `.y`/`.x` don't read the state on their own element.
        assert!(!at(&r, "div", &[("class", "item x y")]));
        // Case-sensitive ids and classes.
        assert!(!at(&r, "span", &[("id", "MENU"), ("class", "Nav")]));
    }

    #[test]
    fn a_compound_with_only_attribute_tests_is_keyed_by_the_first() {
        // yna (compat round 9 3단계): every hover on the page went whole.
        let r = reach(
            "[class*=btn-type][class*=tip0]:hover::after { content: 'x' } [data-open]:hover {}",
        );
        assert!(r.everywhere_from().0.is_empty());
        assert!(at(&r, "a", &[("class", "link btn-type2 tip01")]));
        assert!(at(&r, "div", &[("data-open", "")]));
        assert!(!at(&r, "div", &[("class", "item tip0")]));
        assert!(!at(&r, "div", &[]));
        // Either case: the reach errs wide.
        assert!(at(&r, "a", &[("class", "BTN-TYPE")]));
        let r = reach("[lang|=en]:hover {} [type=\"checkbox\" i]:hover {}");
        assert!(at(&r, "p", &[("lang", "en-GB")]));
        assert!(at(&r, "input", &[("type", "CheckBox")]));
        assert!(!at(&r, "input", &[("type", "radio"), ("lang", "ko")]));
    }

    #[test]
    fn unkeyed_or_far_reaching_state_reaches_everywhere() {
        for css in [
            ":hover {}",
            "*:hover {}",
            ":is(.a, :hover) {}",
            ".a :not(:hover) {}",
        ] {
            assert_eq!(parse(css).unwrap().rules.len(), 1, "{css}");
            assert!(at(&reach(css), "p", &[]), "{css}");
        }
    }

    #[test]
    fn the_reach_names_the_first_selectors_that_read_the_state_everywhere() {
        let r = reach(
            ".a:hover {} .b, :hover {} [x]:hover {} *:hover .c {} .d :not(:hover) {} :active {}",
        );
        let (named, count) = r.everywhere_from();
        assert_eq!(named, [":hover", ":hover .c", ".d :not(:hover)"]);
        assert_eq!(count, 4);
        assert_eq!(reach(".a:hover {}").everywhere_from(), (&[][..], 0));
    }

    #[test]
    fn arguments_take_the_outer_compound_and_other_pseudo_elements_are_skipped() {
        // `.y:not(:hover)` is read on the `.y` element.
        let r = reach(".y:not(:hover) {} .z:is(.w:active .v) {}");
        assert!(at(&r, "p", &[("class", "y")]));
        // `.w:active` sits on an ancestor of `.z` — keyed by `.w`.
        assert!(at(&r, "p", &[("class", "w")]));
        assert!(!at(&r, "p", &[("class", "z v")]));
        // Never matches an element.
        assert!(reach("::-webkit-scrollbar-thumb:hover {}").is_empty());
        // `::before` is styled: keyed by its element.
        let r = reach("i:hover::before { content: 'x' }");
        assert!(at(&r, "i", &[]) && !at(&r, "b", &[]));
        assert!(reach(".a .b {}").is_empty());
    }
}
