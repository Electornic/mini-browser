// Navigation from and into frames (docs/iframe.md, stage 2).
//
// A link or form in a frame (or a page's link whose `target` names a frame)
// asks for a `FrameNavigation`. It travels up to the page, finding on the
// way which document it is for (`target`), and only the page runs it —
// through the one policy gate, with the session's one memory of refusals.
//
// - `_self` / none: the frame. `_parent`: the document around it. `_top`,
//   `_blank` and names nobody has: the page. Another frame's name: that
//   frame.
// - A frame shows only the page's own origin, so a link to another site
//   opens in the page (with the gate's question for the agent), where back
//   returns from it. A browser would load it into the frame.
// - A frame's navigation adds nothing to the page's history.

use super::*;
use crate::state::policy::{GatedKind, HopGuard};

/// Which document a navigation is for, as seen from the one it began in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::state) enum Destination {
    Here,
    Parent,
    Page,
    /// A `target` name this document knows nothing of.
    Named(String),
    /// Found: the `<iframe>`s down to it from the document that holds this
    /// (empty: that document itself).
    Path(Vec<NodeId>),
}

/// A navigation on its way up to the page.
#[derive(Debug, Clone)]
pub(in crate::state) struct FrameNavigation {
    pub(in crate::state) to: Destination,
    pub(in crate::state) kind: GatedKind,
    pub(in crate::state) url: Url,
    pub(in crate::state) request: NavigationRequest,
    pub(in crate::state) error_title: &'static str,
    pub(in crate::state) from_agent: bool,
}

impl BrowserState {
    /// The document `target` (a link's or form's, or `<base>`'s) names.
    pub(in crate::state) fn destination(&self, target: &str) -> Destination {
        let target = target.trim();
        let named = |name: &str| target.eq_ignore_ascii_case(name);
        if target.is_empty() || named("_self") {
            return Destination::Here;
        }
        if let Some(node) = self.frame_named(target) {
            return Destination::Path(vec![node]);
        }
        let Some(embedding) = &self.embedding else {
            // The page has no other windows: every target is itself.
            return Destination::Here;
        };
        if named("_parent") {
            Destination::Parent
        } else if target.starts_with('_') {
            Destination::Page
        } else if embedding.name == target {
            Destination::Here
        } else {
            Destination::Named(target.to_string())
        }
    }

    /// The `target` of link or form `id`, else the first `<base target>`'s.
    /// `submitter`: its `formtarget` wins.
    pub(in crate::state) fn target_of(&self, id: NodeId, submitter: Option<NodeId>) -> String {
        let document = self.parsed_document.borrow();
        let read = |node: NodeId, name: &str| {
            let element = document.element_data(node)?;
            element.attributes.get(name).cloned()
        };
        submitter
            .and_then(|s| read(s, "formtarget"))
            .or_else(|| read(id, "target"))
            .or_else(|| {
                let head = document.head()?;
                let children = document.get(head)?.children.iter();
                children.copied().find_map(|child| {
                    let element = document.element_data(child)?;
                    (element.tag_name == "base")
                        .then(|| element.attributes.get("target").cloned())
                        .flatten()
                })
            })
            .unwrap_or_default()
    }

    /// The shown frame of this document with `name`.
    fn frame_named(&self, name: &str) -> Option<NodeId> {
        self.frames
            .by_node
            .iter()
            .find(|(_, frame)| frame.shown && frame.name == name)
            .map(|(&node, _)| node)
    }

    /// Take what frame `node`'s document asked for: resolved as far as this
    /// document can.
    pub(super) fn hear_from_frame(&mut self, node: NodeId, asked: Vec<FrameNavigation>) {
        for mut navigation in asked {
            navigation.to = match navigation.to {
                Destination::Here => Destination::Path(vec![node]),
                Destination::Parent => Destination::Path(Vec::new()),
                Destination::Path(mut path) => {
                    path.insert(0, node);
                    Destination::Path(path)
                }
                Destination::Named(name) => match self.destination(&name) {
                    Destination::Here => Destination::Path(Vec::new()),
                    found => found,
                },
                Destination::Page => Destination::Page,
            };
            self.frame_navigations.push(navigation);
        }
    }

    /// Run what this page's frames asked for (the page only — a frame's
    /// document hands it on, `update_frames`).
    pub(in crate::state) fn run_frame_navigations(&mut self) {
        if self.is_embedded() {
            return;
        }
        for navigation in std::mem::take(&mut self.frame_navigations) {
            let previous = self.input_from_agent;
            self.input_from_agent = navigation.from_agent;
            self.run_frame_navigation(navigation);
            self.input_from_agent = previous;
        }
    }

    fn run_frame_navigation(&mut self, navigation: FrameNavigation) {
        let FrameNavigation {
            to,
            kind,
            url,
            request,
            error_title,
            ..
        } = navigation;
        let own = self
            .current_url
            .as_ref()
            .is_some_and(|page| same_origin(page, &url));
        let path = match to {
            Destination::Path(path) if own => path,
            _ => Vec::new(),
        };
        if path.is_empty() {
            self.navigate_page(kind, url, request, error_title);
            return;
        }
        if !self.gate(kind, &url, &request, error_title) {
            if let Some(held) = self.held_navigation.as_mut() {
                held.frame = path;
            }
            return;
        }
        self.load_in_frame(&path, request);
    }

    /// Load `request` into the frame at `path` (already allowed).
    pub(in crate::state) fn load_in_frame(&mut self, path: &[NodeId], request: NavigationRequest) {
        let guard = self.hop_guard();
        let Some((&node, around)) = path.split_last() else {
            return;
        };
        let mut owner = self;
        for step in around {
            let next = owner.frames.by_node.get_mut(step);
            match next.and_then(|frame| frame.page.as_mut()) {
                Some(page) => owner = page,
                None => return,
            }
        }
        owner.navigate_frame(node, request, guard);
    }

    fn navigate_frame(&mut self, node: NodeId, request: NavigationRequest, guard: HopGuard) {
        let ancestors: Vec<Url> = self.frame_ancestors().into_iter().map(|a| a.url).collect();
        let Some(serial) = self.frames.budget.next_serial() else {
            return;
        };
        let wake = self.navigation_wake.clone();
        let Some(frame) = self.frames.by_node.get_mut(&node) else {
            return;
        };
        if frame.pending.is_some() {
            // First click owns, as for the page.
            return;
        }
        let options = frame_load_options(&frame.slot);
        frame.pending_serial = serial;
        frame.pending = Some(spawn_load(
            Source::Request(request, Box::new(guard)),
            ancestors,
            options,
            wake,
        ));
    }
}
