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
//! When a compound requires none of these (`:hover`, `*:hover`,
//! `[data-x]:hover`), or the state is read where the element it is read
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

use selectors::parser::{Combinator, Component};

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
    /// Some compound reads the state with nothing to key it by.
    everywhere: bool,
    /// The first selector that made it so, and how many did, for the
    /// style plan's profile line (compat round 9: yna's one hover frame
    /// ran the style pass whole, ~135 ms, with no rule to show for it).
    everywhere_from: Option<String>,
    everywhere_count: usize,
}

/// One thing a compound requires of its element.
#[derive(Clone)]
enum Need {
    Id(String),
    Class(String),
    Tag(String),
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
                    if reach.everywhere_from.is_none() {
                        reach.everywhere_from = Some(cssparser::ToCss::to_css_string(selector));
                    }
                }
                reach.everywhere |= was;
            }
        }
        reach
    }

    /// Whether no selector reads `:hover` or `:active` at all.
    pub fn is_empty(&self) -> bool {
        !self.everywhere && self.ids.is_empty() && self.classes.is_empty() && self.tags.is_empty()
    }

    /// Whether some compound reads the state with nothing to key it by, or
    /// where its reach isn't the element's own subtree and later siblings
    /// (`:has()` and the like).
    pub fn reaches_everywhere(&self) -> bool {
        self.everywhere
    }

    /// The first selector that reaches everywhere, and how many do (`None`
    /// when none does).
    pub fn everywhere_from(&self) -> Option<(&str, usize)> {
        self.everywhere_from
            .as_deref()
            .map(|from| (from, self.everywhere_count))
    }

    /// Fold `other` in.
    pub fn merge(&mut self, other: &HoverReach) {
        self.everywhere |= other.everywhere;
        if self.everywhere_from.is_none() {
            self.everywhere_from = other.everywhere_from.clone();
        }
        self.everywhere_count += other.everywhere_count;
        self.ids.extend(other.ids.iter().cloned());
        self.classes.extend(other.classes.iter().cloned());
        self.tags.extend(other.tags.iter().cloned());
    }

    /// Whether a change of `:hover`/`:active` on an element with this `id`
    /// attribute, `class` attribute and tag name may restyle anything.
    pub fn may_reach(&self, id: Option<&str>, class: Option<&str>, tag: &str) -> bool {
        if self.everywhere {
            return true;
        }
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
        !self.tags.is_empty() && self.tags.contains(&tag.to_ascii_lowercase())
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

/// The rarest thing a compound requires of its element (id > class > tag),
/// top-level components only — like `rule_index::key`.
fn need(parts: &[&Component<MiniBrowserSelectorImpl>]) -> Option<Need> {
    let mut class = None;
    let mut tag = None;
    for part in parts {
        match part {
            Component::ID(id) => return Some(Need::Id(id.0.clone())),
            Component::Class(name) if class.is_none() => class = Some(name.0.clone()),
            Component::LocalName(local) if tag.is_none() => {
                tag = Some(local.lower_name.0.to_ascii_lowercase())
            }
            _ => {}
        }
    }
    class.map(Need::Class).or(tag.map(Need::Tag))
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

    fn reach(css: &str) -> HoverReach {
        HoverReach::of(&parse(css).unwrap().rules)
    }

    #[test]
    fn a_hover_compound_is_keyed_by_what_it_requires() {
        let r = reach(".nav:hover .item { color: red } #menu:hover {} A:hover {} .x .y {}");
        assert!(r.may_reach(None, Some("top nav"), "div"));
        assert!(r.may_reach(Some("menu"), None, "div"));
        assert!(r.may_reach(None, None, "a"));
        // `.item` and `.y`/`.x` don't read the state on their own element.
        assert!(!r.may_reach(None, Some("item x y"), "div"));
        // Case-sensitive ids and classes.
        assert!(!r.may_reach(Some("MENU"), Some("Nav"), "span"));
    }

    #[test]
    fn unkeyed_or_far_reaching_state_reaches_everywhere() {
        for css in [
            ":hover {}",
            "*:hover {}",
            "[data-x]:hover {}",
            ":is(.a, :hover) {}",
            ".a :not(:hover) {}",
        ] {
            assert_eq!(parse(css).unwrap().rules.len(), 1, "{css}");
            assert!(reach(css).may_reach(None, None, "p"), "{css}");
        }
    }

    #[test]
    fn the_reach_names_the_first_selector_that_reads_the_state_everywhere() {
        let r = reach(".a:hover {} .b, [data-x]:hover {} *:hover .c {}");
        assert_eq!(r.everywhere_from(), Some(("[data-x]:hover", 2)));
        assert_eq!(reach(".a:hover {}").everywhere_from(), None);
    }

    #[test]
    fn arguments_take_the_outer_compound_and_other_pseudo_elements_are_skipped() {
        // `.y:not(:hover)` is read on the `.y` element.
        let r = reach(".y:not(:hover) {} .z:is(.w:active .v) {}");
        assert!(r.may_reach(None, Some("y"), "p"));
        // `.w:active` sits on an ancestor of `.z` — keyed by `.w`.
        assert!(r.may_reach(None, Some("w"), "p"));
        assert!(!r.may_reach(None, Some("z v"), "p"));
        // Never matches an element.
        assert!(reach("::-webkit-scrollbar-thumb:hover {}").is_empty());
        // `::before` is styled: keyed by its element.
        let r = reach("i:hover::before { content: 'x' }");
        assert!(r.may_reach(None, None, "i") && !r.may_reach(None, None, "b"));
        assert!(reach(".a .b {}").is_empty());
    }
}
