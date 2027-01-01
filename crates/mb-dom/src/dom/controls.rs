//! What a form control holds: a field's text, a `<select>`'s choice. One
//! answer for scripts, form submission, `:checked` and the agent.
//!
//! The state is in the attributes: what is typed is `value`, what is chosen
//! has `selected`. A `<select>` a script left with nothing chosen
//! (`selectedIndex = -1`) has [`ElementData::none_chosen_of`] besides, since
//! one with no `selected` shows its first option.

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
    pub fn select_options(&self, select: NodeId) -> Vec<NodeId> {
        let children = |id: NodeId| self.get(id).map_or(&[][..], |node| &node.children);
        let mut options = Vec::new();
        for &child in children(select) {
            if self.has_tag(child, "option") {
                options.push(child);
            } else if self.has_tag(child, "optgroup") {
                let grouped = children(child).iter().copied();
                options.extend(grouped.filter(|&c| self.has_tag(c, "option")));
            }
        }
        options
    }

    /// The chosen options of a `<select>`: every marked one where several may
    /// be, else the last marked one. With none marked, a select that shows one
    /// option shows the first that isn't disabled.
    pub fn chosen_options(&self, select: NodeId) -> Vec<NodeId> {
        let Some(element) = self.element_data(select) else {
            return Vec::new();
        };
        let options = self.select_options(select);
        let marked = options.iter().copied().filter(|&o| self.has_mark(o));
        if element.attributes.contains_key("multiple") {
            return marked.collect();
        }
        let size = element.attributes.get("size");
        let rows = size.and_then(|size| size.trim().parse::<u32>().ok());
        let first = || {
            let none = element.none_chosen_of.as_ref() == Some(&options);
            (!none && rows.is_none_or(|rows| rows <= 1))
                .then(|| options.iter().copied().find(|&o| !self.is_disabled(o)))
                .flatten()
        };
        marked.last().or_else(first).into_iter().collect()
    }

    /// A script chose `option` of `select` and no other (`None`: nothing).
    pub fn choose_option(&mut self, select: NodeId, option: Option<NodeId>) {
        let options = self.select_options(select);
        for &other in &options {
            self.mark_option(other, Some(other) == option);
        }
        self.set_none_chosen_of(select, option.is_none().then_some(options));
    }

    /// A script set an option's `selected`. Where one option is chosen at a
    /// time the others let go, and one let go of leaves the first.
    pub fn set_option_selected(&mut self, option: NodeId, on: bool) {
        let select = self.select_of(option);
        let single = select.filter(|&select| {
            self.element_data(select)
                .is_some_and(|e| !e.attributes.contains_key("multiple"))
        });
        match single {
            Some(select) if on => self.choose_option(select, Some(option)),
            Some(select) => {
                let was_chosen = self.chosen_options(select).contains(&option);
                self.mark_option(option, false);
                if was_chosen {
                    self.set_none_chosen_of(select, None);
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

    fn set_none_chosen_of(&mut self, select: NodeId, options: Option<Vec<NodeId>>) {
        if let Some(element) = self.element_data_mut(select)
            && element.none_chosen_of != options
        {
            element.none_chosen_of = options;
            self.touch();
        }
    }
}
