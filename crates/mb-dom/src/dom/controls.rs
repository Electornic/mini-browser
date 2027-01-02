//! What a form control holds: a field's text, a `<select>`'s choice. One
//! answer for scripts, form submission, `:checked` and the agent.
//!
//! The state is in the attributes: what is typed is `value`, what is chosen
//! has `selected`. A `<select>` a script left with nothing chosen
//! (`selectedIndex = -1`) is in `Document::none_chosen` besides, since one
//! with no `selected` shows its first option.

use super::{Document, ElementData, NodeId};

fn is(element: &ElementData, tag: &str) -> bool {
    element.tag_name.eq_ignore_ascii_case(tag)
}

impl Document {
    fn has_tag(&self, id: NodeId, tag: &str) -> bool {
        self.element_data(id).is_some_and(|e| is(e, tag))
    }

    fn has_mark(&self, option: NodeId) -> bool {
        self.element_data(option)
            .is_some_and(|e| e.attributes.contains_key("selected"))
    }

    /// The current value of a control: what is typed in a field (a
    /// `<textarea>` nobody typed in holds its text), the first chosen
    /// option's value, or the `value` of anything else.
    pub fn control_value(&self, id: NodeId) -> String {
        let Some(element) = self.element_data(id) else {
            return String::new();
        };
        if is(element, "select") {
            let chosen = self.chosen_options(id);
            return chosen
                .first()
                .map_or_else(String::new, |&option| self.control_value(option));
        }
        match element.attributes.get("value") {
            Some(value) => value.clone(),
            None if is(element, "textarea") => self.own_text(id),
            None if is(element, "option") => self.option_text(id),
            None => String::new(),
        }
    }

    /// The texts right under `id`, joined.
    fn own_text(&self, id: NodeId) -> String {
        let children = self.get(id).map_or(&[][..], |node| &node.children);
        children.iter().filter_map(|&c| self.text(c)).collect()
    }

    /// An option's text: every text in it, runs of spaces as one.
    pub fn option_text(&self, option: NodeId) -> String {
        let mut text = String::new();
        let mut stack = vec![option];
        while let Some(id) = stack.pop() {
            if let Some(own) = self.text(id) {
                text.push_str(own);
            } else if let Some(node) = self.get(id)
                && !self.has_tag(id, "script")
            {
                stack.extend(node.children.iter().rev());
            }
        }
        let words: Vec<&str> = text.split_ascii_whitespace().collect();
        words.join(" ")
    }

    /// The `<select>` an option belongs to: its parent, or its
    /// `<optgroup>`'s parent.
    pub fn select_of(&self, option: NodeId) -> Option<NodeId> {
        let parent = self.get(option)?.parent?;
        if self.has_tag(parent, "select") {
            return Some(parent);
        }
        let around = self.get(parent)?.parent?;
        (self.has_tag(parent, "optgroup") && self.has_tag(around, "select")).then_some(around)
    }

    /// A `<select>`'s options in tree order, those in its groups too.
    pub fn select_options(&self, select: NodeId) -> impl DoubleEndedIterator<Item = NodeId> + '_ {
        let children = |id: NodeId| self.get(id).map_or(&[][..], |node| &node.children);
        let own = children(select).iter().flat_map(move |child| {
            if self.has_tag(*child, "optgroup") {
                children(*child)
            } else {
                std::slice::from_ref(child)
            }
        });
        own.copied().filter(|&id| self.has_tag(id, "option"))
    }

    fn is_multiple(&self, select: NodeId) -> bool {
        self.element_data(select)
            .is_some_and(|e| e.attributes.contains_key("multiple"))
    }

    /// The option a `<select>` with none marked shows: the first that isn't
    /// disabled, where it shows one at a time.
    fn shown_first(&self, select: NodeId) -> Option<NodeId> {
        let size = self.element_data(select)?.attributes.get("size");
        let rows = size.and_then(|size| size.trim().parse::<u32>().ok());
        let none = self.none_chosen.iter().any(|(id, _)| *id == select);
        if none || rows.is_some_and(|rows| rows > 1) {
            return None;
        }
        self.select_options(select).find(|&o| !self.is_disabled(o))
    }

    /// The chosen options of a `<select>`: every marked one where several may
    /// be, else the last marked one, else the one it shows first.
    pub fn chosen_options(&self, select: NodeId) -> Vec<NodeId> {
        let mut marked = self.select_options(select).filter(|&o| self.has_mark(o));
        if self.is_multiple(select) {
            return marked.collect();
        }
        let chosen = marked.next_back().or_else(|| self.shown_first(select));
        chosen.into_iter().collect()
    }

    /// Whether `option` is among the [`Self::chosen_options`] of its select
    /// (on its own: whether it is marked). Asked of every option in a style
    /// pass, so most answers don't look at the others.
    pub fn is_chosen(&self, option: NodeId) -> bool {
        let marked = self.has_mark(option);
        let Some(select) = self.select_of(option) else {
            return marked;
        };
        if self.is_multiple(select) {
            return marked;
        }
        if !marked && self.shown_first(select) != Some(option) {
            return false;
        }
        let last = self.select_options(select).rfind(|&o| self.has_mark(o));
        last.is_none_or(|last| last == option)
    }

    /// A script chose `option` of `select` and no other (`None`: nothing).
    pub fn choose_option(&mut self, select: NodeId, option: Option<NodeId>) {
        let options: Vec<NodeId> = self.select_options(select).collect();
        for &other in &options {
            self.mark_option(other, Some(other) == option);
        }
        self.set_none_chosen(select, option.is_none().then_some(options));
    }

    /// A script set an option's `selected`. Where one option is chosen at a
    /// time the others let go, and one let go of leaves the first.
    pub fn set_option_selected(&mut self, option: NodeId, on: bool) {
        let single = self.select_of(option).filter(|&s| !self.is_multiple(s));
        match single {
            Some(select) if on => self.choose_option(select, Some(option)),
            Some(select) => {
                let was_chosen = self.is_chosen(option);
                self.mark_option(option, false);
                if was_chosen {
                    self.set_none_chosen(select, None);
                }
            }
            None => self.mark_option(option, on),
        }
    }

    fn mark_option(&mut self, option: NodeId, on: bool) {
        if self.has_mark(option) == on {
            return;
        }
        let Some(element) = self.element_data_mut(option) else {
            return;
        };
        let old = if on {
            element.attributes.insert("selected".into(), String::new())
        } else {
            element.attributes.remove("selected")
        };
        self.touch_attribute(option, "selected", old.as_deref());
    }

    /// `options`: those `select` has, none of them chosen; `None`: not so.
    fn set_none_chosen(&mut self, select: NodeId, options: Option<Vec<NodeId>>) {
        let before = self.none_chosen.len();
        self.none_chosen.retain(|(id, _)| *id != select);
        let had = self.none_chosen.len() < before;
        let has = options.is_some();
        self.none_chosen.extend(options.map(|o| (select, o)));
        if had != has {
            self.touch();
        }
    }

    /// The children of `parent` changed: a `<select>` that got or lost an
    /// option by it has its first one chosen again.
    pub(super) fn recheck_none_chosen(&mut self, parent: NodeId) {
        if self.none_chosen.is_empty() {
            return;
        }
        let around = self.get(parent).and_then(|group| group.parent);
        let changed = |(select, options): &(NodeId, Vec<NodeId>)| {
            (*select == parent || Some(*select) == around)
                && !self.select_options(*select).eq(options.iter().copied())
        };
        if let Some(at) = self.none_chosen.iter().position(changed) {
            self.none_chosen.remove(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::dom::{AttrMap, Document, NodeId};

    fn select(document: &mut Document, attrs: &[&str], options: usize) -> (NodeId, Vec<NodeId>) {
        let attrs: AttrMap = attrs
            .iter()
            .map(|a| (a.to_string(), String::new()))
            .collect();
        let select = document.create_element("select", attrs);
        let options = (0..options).map(|_| {
            let option = document.create_element("option", AttrMap::new());
            document.append_child(select, option).unwrap();
            option
        });
        (select, options.collect())
    }

    #[test]
    fn a_select_with_nothing_chosen_has_its_first_once_its_options_change() {
        let mut document = Document::default();
        let (menu, options) = select(&mut document, &[], 2);
        let text = document.create_text("between");
        document.choose_option(menu, None);
        document.append_child(menu, text).unwrap();
        assert_eq!(document.chosen_options(menu), []);
        // Gone and back: the list is the one it was, the state is not.
        let more = document.create_element("option", AttrMap::new());
        document.append_child(menu, more).unwrap();
        assert_eq!(document.chosen_options(menu), [options[0]]);
        document.detach(more);
        assert_eq!(document.chosen_options(menu), [options[0]]);
        // In a group too.
        let group = document.create_element("optgroup", AttrMap::new());
        document.append_child(menu, group).unwrap();
        document.choose_option(menu, None);
        document.append_child(group, more).unwrap();
        assert!(document.is_chosen(options[0]));
    }

    /// A style pass asks it of every option.
    #[test]
    fn asking_every_option_whether_it_is_chosen_does_not_walk_them_all_each_time() {
        for attrs in [&["multiple"][..], &[]] {
            let mut document = Document::default();
            let (menu, options) = select(&mut document, attrs, 20_000);
            document.choose_option(menu, Some(options[7]));
            let start = std::time::Instant::now();
            let chosen = options.iter().filter(|&&o| document.is_chosen(o));
            assert_eq!(chosen.collect::<Vec<_>>(), [&options[7]]);
            let took = start.elapsed();
            assert!(took.as_secs() < 2, "{attrs:?}: {took:?}");
        }
    }
}
