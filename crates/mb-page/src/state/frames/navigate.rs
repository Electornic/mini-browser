// Navigation from and into frames (docs/iframe.md, stage 2).
//
// A link or form in a frame (or a page's link whose `target` names a frame)
// asks for a `FrameNavigation`. It travels up to the page, finding on the
// way which document it is for (`target`), and only the page runs it —
// through the one policy gate, with the session's one memory of refusals.
//
// - `_self` / none: the frame. `_parent`: the document around it. `_top`,
//   `_blank` and names nobody has: the page (`Destination::NewTab`). Another frame's name: that
//   frame.
// - A frame shows only the page's own origin, so a link to another site
//   opens in the page (with the gate's question for the agent), where back
//   returns from it. A browser would load it into the frame.
// - A frame's navigation adds nothing to the page's history.

use super::*;
use crate::js;
use crate::state::new_tabs::Load;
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
    /// An `<iframe>` of the page that isn't shown: nothing is loaded in it,
    /// the page goes there itself.
    Hidden,
    /// `_blank` or a name nobody has. The page has no other windows: it goes
    /// there itself.
    NewTab,
    /// The same where there are tabs (`new_tabs.rs`): the one with this
    /// name, or a new one.
    Tab(String),
}

/// A frame of a page, as it was when something was asked for it — an
/// approval may come much later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FrameAddress {
    /// The page's `document_generation`.
    generation: u64,
    /// The `<iframe>`s down to it, each with the serial it showed. None:
    /// `Destination::Hidden` or, with `new_tab`, `NewTab`.
    steps: Vec<(NodeId, u32)>,
    new_tab: bool,
}

impl FrameAddress {
    /// Of two navigations of one call the higher is what the call was about:
    /// the page itself going, then a new tab, then what is sent into a frame
    /// on the side.
    pub(in crate::state) fn rank(aside: Option<&Self>) -> u8 {
        match aside {
            None => 2,
            Some(aside) if aside.new_tab => 1,
            Some(_) => 0,
        }
    }

    /// `other` is this frame, or in it.
    pub(in crate::state) fn holds(&self, other: &Self) -> bool {
        self.generation == other.generation
            && !self.steps.is_empty()
            && other.steps.starts_with(&self.steps)
    }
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
    /// `BrowserState::order` of the document it comes from.
    pub(in crate::state) order: u64,
    /// The `document_generation` of the document that has it.
    pub(in crate::state) document: u64,
    pub(in crate::state) opening: js::Opening,
}

impl BrowserState {
    /// The document `target` (a link's or form's, or `<base>`'s) names.
    pub(in crate::state) fn destination(&self, target: &str) -> Destination {
        let target = target.trim();
        let named = |name: &str| target.eq_ignore_ascii_case(name);
        // (The person's own click in an agent's page: a tab of theirs, not of
        // the agent's.)
        let theirs = self.opens_for_person();
        if (self.opens_tabs || theirs) && self.opening.behind {
            return Destination::Tab(String::new());
        }
        if target.is_empty() || named("_self") {
            return Destination::Here;
        }
        if theirs && named("_blank") && self.opening.opener != Some(true) {
            return Destination::Tab(String::new());
        }
        // (A frame can't take a `_word`: those are the keywords'.)
        if !target.starts_with('_')
            && let Some(path) = self.frame_named(target)
        {
            return Destination::Path(path);
        }
        let Some(embedding) = &self.embedding else {
            // The page has no other windows: it goes there itself.
            return if named("_top") || named("_parent") {
                Destination::Here
            } else if !target.starts_with('_')
                && js::windows::has_iframe_named(&self.parsed_document.borrow(), target)
            {
                Destination::Hidden
            } else if !self.opens_tabs {
                Destination::NewTab
            } else if self.windows().find(self.window, target) == Some(self.window) {
                Destination::Here
            } else {
                Destination::Tab(js::windows::name_for(target).to_string())
            };
        };
        if named("_parent") {
            Destination::Parent
        } else if self.opens_tabs && target.starts_with('_') && !named("_top") {
            Destination::Tab(js::windows::name_for(target).to_string())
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
        js::target_of(&self.parsed_document.borrow(), id, submitter)
    }

    /// The way to the first shown frame called `name` in this document or a
    /// frame of it, in tree order (now — a script may have named it since it
    /// loaded).
    fn frame_named(&self, name: &str) -> Option<Vec<NodeId>> {
        self.shown_frames().into_iter().find_map(|(node, frame)| {
            if self.frame_name(node) == name {
                return Some(vec![node]);
            }
            let mut path = frame.page.as_ref()?.frame_named(name)?;
            path.insert(0, node);
            Some(path)
        })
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
                Destination::Named(name) => {
                    let ours = std::mem::replace(&mut self.opening, navigation.opening.clone());
                    let found = self.destination(&name);
                    self.opening = ours;
                    match found {
                        Destination::Here => Destination::Path(Vec::new()),
                        found => found,
                    }
                }
                stays => stays,
            };
            navigation.document = self.document_generation;
            self.frame_navigations.push(navigation);
        }
    }

    /// Run what this page's frames asked for (the page only — a frame's
    /// document hands it on, `update_frames`).
    pub(in crate::state) fn run_frame_navigations(&mut self) {
        if self.is_embedded() {
            return;
        }
        // (What takes the page away for want of a tab or a frame goes last,
        // the other site a frame doesn't show after what is for a tab. Only
        // what needs no question: of the others the later one counts.)
        let mut asked = std::mem::take(&mut self.frame_navigations);
        let page = self.current_url.as_ref();
        asked.sort_by_key(|navigation| {
            let own = page.is_some_and(|page| same_origin(page, &navigation.url));
            let goes =
                !self.may_ask(navigation.from_agent) || (own && navigation.request.method == "GET");
            match &navigation.to {
                Destination::NewTab if goes => 1,
                Destination::Hidden if goes => 2,
                Destination::Path(path) if goes && !own && !path.is_empty() => 3,
                _ => 0,
            }
        });
        for navigation in asked {
            self.run_asked(navigation);
        }
    }

    /// Run what waited, as whoever asked for it.
    pub(in crate::state) fn run_asked(&mut self, navigation: FrameNavigation) {
        let previous = self.input_from_agent;
        self.input_from_agent = navigation.from_agent;
        self.order = navigation.order;
        self.orders = self.orders.max(self.order);
        self.run_frame_navigation(navigation);
        self.input_from_agent = previous;
    }

    /// Not a frame: a tab ([`FrameAddress::rank`]).
    pub(in crate::state) fn new_tab_address(&self) -> FrameAddress {
        FrameAddress {
            generation: self.document_generation,
            steps: Vec::new(),
            new_tab: true,
        }
    }

    pub(in crate::state) fn run_frame_navigation(&mut self, navigation: FrameNavigation) {
        let FrameNavigation {
            to,
            kind,
            url,
            request,
            error_title,
            document,
            opening,
            ..
        } = navigation;
        if let Destination::Tab(name) = &to {
            let load = Load {
                kind,
                url,
                request,
                error_title,
                form: opening.form,
                from_agent: None,
                approved: false,
                handed: false,
            };
            self.opening = opening;
            self.send_to_tab(name, load);
            self.opening = js::Opening::default();
            return;
        }
        // What it is for: the frame as it is now, or the page. (Something
        // else in the same turn may have put another document in the page,
        // or taken the frame out of it.)
        let aside = match &to {
            Destination::Path(path) if !path.is_empty() => self.frame_address(path.clone()),
            Destination::Hidden | Destination::NewTab => Some(FrameAddress {
                generation: self.document_generation,
                steps: Vec::new(),
                new_tab: to == Destination::NewTab,
            }),
            _ => None,
        };
        let is_for_a_frame = matches!(&to, Destination::Path(path) if !path.is_empty());
        if document != self.document_generation || (is_for_a_frame && aside.is_none()) {
            self.drop_lost(kind, url, &request);
            return;
        }
        let own = self
            .current_url
            .as_ref()
            .is_some_and(|page| same_origin(page, &url));
        let frame = match aside {
            Some(frame) if own && is_for_a_frame => frame,
            aside => {
                // (A frame takes no other site: the page goes there itself.)
                self.for_a_frame = aside;
                self.navigate_page(kind, url, request, error_title);
                self.for_a_frame = None;
                return;
            }
        };
        if kind == GatedKind::Navigate && self.frame_to_fragment(&frame, &url) {
            return;
        }
        if self.gate(kind, &url, &request, error_title, Some(frame.clone())) {
            self.load_in_frame(&frame, request);
        }
    }

    /// The frame at `path` as it is now.
    fn frame_address(&self, path: Vec<NodeId>) -> Option<FrameAddress> {
        let mut at = self;
        let mut steps = Vec::with_capacity(path.len());
        for (depth, node) in path.iter().enumerate() {
            let frame = at.frames.by_node.get(node)?;
            steps.push((*node, frame.serial));
            if depth + 1 < path.len() {
                at = frame.page.as_deref()?;
            }
        }
        Some(FrameAddress {
            generation: self.document_generation,
            steps,
            new_tab: false,
        })
    }

    /// Load `request` into `frame` (already allowed). False when it can't:
    /// the frame is gone, shows another document by now, is loading one, or
    /// a limit is reached (it stays as it is).
    pub(in crate::state) fn load_in_frame(
        &mut self,
        frame: &FrameAddress,
        request: NavigationRequest,
    ) -> bool {
        let guard = self.hop_guard();
        match self.holder_of(frame) {
            Some((holder, node)) => holder.navigate_frame(node, request, guard),
            None => false,
        }
    }

    /// `url` is `frame`'s own document at a `#fragment`: go there. Nothing
    /// loads, what was typed and the ids stay, as with a link inside it.
    fn frame_to_fragment(&mut self, frame: &FrameAddress, url: &Url) -> bool {
        let page = self.holder_of(frame).and_then(|(holder, node)| {
            let frame = holder.frames.by_node.get_mut(&node)?;
            frame.page.as_mut()
        });
        let Some(page) = page.filter(|page| page.is_same_document_fragment(url)) else {
            return false;
        };
        page.navigate_to_fragment(url.clone());
        // (It was painted before this: `:target` may look different now.)
        self.frames.repaint = true;
        true
    }

    /// Whether something can go into `frame` now (`holder_of`).
    pub(in crate::state) fn takes_navigations(&mut self, frame: &FrameAddress) -> bool {
        let no_frame = frame.steps.is_empty();
        (no_frame && frame.generation == self.document_generation)
            || self.holder_of(frame).is_some()
    }

    /// The document that holds `frame`'s `<iframe>`, and the element — while
    /// it shows the document it did, with no other on its way.
    fn holder_of(&mut self, frame: &FrameAddress) -> Option<(&mut Self, NodeId)> {
        if frame.generation != self.document_generation {
            return None;
        }
        let (&(node, serial), around) = frame.steps.split_last()?;
        let mut owner = self;
        for (step, serial) in around {
            let next = owner.frames.by_node.get_mut(step);
            owner = next.filter(|f| f.serial == *serial)?.page.as_mut()?;
        }
        let known = owner.frames.by_node.get(&node)?;
        (known.serial == serial && known.pending.is_none()).then_some((owner, node))
    }

    fn navigate_frame(
        &mut self,
        node: NodeId,
        request: NavigationRequest,
        guard: HopGuard,
    ) -> bool {
        let ancestors: Vec<Url> = self.frame_ancestors().into_iter().map(|a| a.url).collect();
        let wake = self.session.wake().clone();
        let depth = self.frame_depth();
        let Some(frame) = self.frames.by_node.get_mut(&node) else {
            return false;
        };
        let admitted = self.frames.budget.admit(depth, frame.ticket.as_ref());
        let Some((serial, ticket)) = admitted else {
            page_log!("[frame] too many frames or loads: a navigation was dropped");
            return false;
        };
        frame.ticket = Some(ticket);
        frame.loaded_for = page_area(&frame.slot);
        let options = frame_load_options(frame.loaded_for);
        frame.pending_serial = serial;
        frame.pending = Some(spawn_load(
            Source::Request(request, Box::new(guard)),
            ancestors,
            options,
            wake,
        ));
        true
    }
}
