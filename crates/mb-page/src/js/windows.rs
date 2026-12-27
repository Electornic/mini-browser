// The windows scripts can open and reach (docs/tabs.md "새 탭 링크와
// window.open"): each tab of a person's window is one. `window.open` has to
// answer inside the call — a stand-in, or `null` — so what it answers from is
// a table the tabs share; the tab itself is made after the script returns
// (`state/new_tabs.rs`).
//
// Without tabs (a frame's document) a page has no window of its own here, and
// `open` answers `null` as it always did.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use rquickjs::{Ctx, Result, prelude::Func};

use super::activation::{ActionQueue, ActivationAction, MAX_QUEUED, Opening, QueuedAction};
use super::timers::ClockSource;
use crate::dom::{Document, NodeId};

/// How many tabs a person can have, and an agent.
pub(crate) const MAX_WINDOWS: usize = 20;
pub(crate) const MAX_AGENT_WINDOWS: usize = 8;
/// Where the ids of an agent's windows begin: no window of the person's has
/// one of them.
const AGENT_IDS: u32 = 1 << 30;
/// How long a press lets a page open a window (engine clock).
const PRESS_MS: u64 = 5000;

/// The windows of a session's person, or of its agent: these never reach each
/// other. A clone is the same table.
#[derive(Debug, Clone, Default)]
pub(crate) struct Windows(Rc<RefCell<Table>>);

#[derive(Debug, Default)]
struct Table {
    agents: bool,
    last_id: u32,
    last_group: u32,
    open: BTreeMap<u32, Window>,
}

#[derive(Debug)]
struct Window {
    /// What `target` and `window.open` find it by; empty: nothing does.
    name: String,
    /// Those that can reach each other (HTML's browsing context group).
    group: u32,
    /// The one it was opened from, and can reach it.
    opener: Option<u32>,
    /// Its document's origin; a blank one has its opener's.
    origin: String,
    /// Its document's `Cross-Origin-Opener-Policy`.
    policy: OpenerPolicy,
    /// No document has loaded in it yet.
    blank: bool,
    /// Something is to load in it: a blank one is not there for nothing.
    awaits: bool,
    /// The windows whose pages had something for it that does not come: an
    /// empty one goes.
    left: Vec<u32>,
    /// A script closed it: its tab goes ([`Windows::closing`]).
    closing: bool,
    /// As it handled something the person did.
    closed_by_hand: bool,
}

/// `Cross-Origin-Opener-Policy` (the values browsers enforce).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpenerPolicy {
    #[default]
    UnsafeNone,
    SameOriginAllowPopups,
    SameOrigin,
    NoopenerAllowPopups,
}

impl OpenerPolicy {
    /// The header's value: a token, then maybe parameters. Anything else is
    /// no policy.
    pub(crate) fn parse(header: &str) -> Self {
        match header.split(';').next().unwrap_or("").trim() {
            "same-origin" => Self::SameOrigin,
            "same-origin-allow-popups" => Self::SameOriginAllowPopups,
            "noopener-allow-popups" => Self::NoopenerAllowPopups,
            _ => Self::UnsafeNone,
        }
    }

    /// Whether the window goes to another group when a document with `new`
    /// takes the place of one with `self` (HTML "check if popup COOP values
    /// require a browsing context group switch").
    fn parts(self, new: Self, same_origin: bool, blank: bool) -> bool {
        // A page that lets its popups be keeps those that ask for nothing.
        let lets = matches!(
            self,
            Self::SameOriginAllowPopups | Self::NoopenerAllowPopups
        );
        if blank && new == Self::NoopenerAllowPopups {
            return true;
        }
        if blank && lets && new == Self::UnsafeNone {
            return false;
        }
        match (self, new) {
            (Self::UnsafeNone, Self::UnsafeNone) => false,
            (old, new) => old != new || !same_origin,
        }
    }
}

impl Table {
    fn room(&self) -> usize {
        match self.agents {
            true => MAX_AGENT_WINDOWS,
            false => MAX_WINDOWS,
        }
    }
}

impl Windows {
    pub(crate) fn of_an_agent() -> Self {
        Self(Rc::new(RefCell::new(Table {
            agents: true,
            last_id: AGENT_IDS,
            ..Table::default()
        })))
    }

    /// A new one, opened from `opener` if they are to reach each other.
    pub(crate) fn add(&self, opener: Option<u32>, name: &str) -> u32 {
        let table = &mut *self.0.borrow_mut();
        table.last_id += 1;
        let from = opener.and_then(|id| table.open.get(&id));
        let (group, origin, policy) = match from {
            Some(from) => (from.group, from.origin.clone(), from.policy),
            None => {
                table.last_group += 1;
                (table.last_group, String::new(), OpenerPolicy::default())
            }
        };
        table.open.insert(
            table.last_id,
            Window {
                name: name.to_string(),
                group,
                opener,
                origin,
                policy,
                blank: true,
                awaits: false,
                left: Vec::new(),
                closing: false,
                closed_by_hand: false,
            },
        );
        table.last_id
    }

    pub(crate) fn remove(&self, id: u32) {
        self.0.borrow_mut().open.remove(&id);
    }

    pub(crate) fn is_open(&self, id: u32) -> bool {
        self.0.borrow().open.get(&id).is_some_and(|w| !w.closing)
    }

    /// As good as gone: nothing finds it any more.
    pub(crate) fn close(&self, id: u32, by_hand: bool) {
        if let Some(window) = self.0.borrow_mut().open.get_mut(&id) {
            window.closing = true;
            window.closed_by_hand = by_hand;
        }
    }

    pub(crate) fn is_closed_by_hand(&self, id: u32) -> bool {
        let table = self.0.borrow();
        table.open.get(&id).is_some_and(|w| w.closed_by_hand)
    }

    /// The windows a script closed whose tabs are still there: these go,
    /// whatever becomes of the page that closed them.
    pub(crate) fn closing(&self) -> Vec<u32> {
        let table = self.0.borrow();
        let closing = table.open.iter().filter(|(_, w)| w.closing);
        closing.map(|(id, _)| *id).collect()
    }

    /// Scripts can find it by a name.
    pub(crate) fn is_named(&self, id: u32) -> bool {
        let table = self.0.borrow();
        table.open.get(&id).is_some_and(|w| !w.name.is_empty())
    }

    pub(crate) fn is_blank(&self, id: u32) -> bool {
        self.0.borrow().open.get(&id).is_some_and(|w| w.blank)
    }

    /// Nothing is in it, and nothing on its way there.
    pub(crate) fn is_idle(&self, id: u32) -> bool {
        let table = self.0.borrow();
        table.open.get(&id).is_some_and(|w| w.blank && !w.awaits)
    }

    /// Something is on its way there, or no more.
    pub(crate) fn set_awaits(&self, id: u32, awaits: bool) {
        if let Some(window) = self.0.borrow_mut().open.get_mut(&id) {
            window.awaits = awaits;
        }
    }

    /// Nothing comes any more for window `id`, as one page has it: it goes if
    /// it is empty and no other page has something for it
    /// ([`Self::left_by`]).
    pub(crate) fn leave(&self, id: u32, by: u32) {
        if let Some(window) = self.0.borrow_mut().open.get_mut(&id) {
            window.left.retain(|left| *left != by);
            window.left.push(by);
        }
    }

    /// The page in `by` has something for window `id` again.
    pub(crate) fn come_back(&self, id: u32, by: u32) {
        if let Some(window) = self.0.borrow_mut().open.get_mut(&id) {
            window.left.retain(|left| *left != by);
        }
    }

    pub(crate) fn left_by(&self, id: u32) -> Vec<u32> {
        let table = self.0.borrow();
        let window = table.open.get(&id).filter(|_| self.is_idle(id));
        window.map_or_else(Vec::new, |window| window.left.clone())
    }

    pub(crate) fn are_agents(&self) -> bool {
        self.0.borrow().agents
    }

    pub(crate) fn is_full(&self) -> bool {
        let table = self.0.borrow();
        table.open.values().filter(|w| !w.closing).count() >= table.room()
    }

    /// How many there can be.
    pub(crate) fn room(&self) -> usize {
        self.0.borrow().room()
    }

    /// The window called `name` as `from` sees it: its own name, else one it
    /// can reach and is "familiar with" — with a document of its origin, or
    /// opened from such a one. So no popup takes the page that opened it
    /// elsewhere by its name.
    pub(crate) fn find(&self, from: u32, name: &str) -> Option<u32> {
        let table = self.0.borrow();
        let own = table.open.get(&from)?;
        if name.is_empty() {
            return None;
        }
        if own.name == name {
            return Some(from);
        }
        let familiar = |id: u32| {
            let mut at = id;
            // (An opener is older than what it opened: this ends.)
            loop {
                let window = table.open.get(&at)?;
                if at == from || window.origin == own.origin {
                    return Some(());
                }
                at = window.opener?;
            }
        };
        table
            .open
            .iter()
            .filter(|(_, w)| w.group == own.group && w.name == name && !w.closing)
            .map(|(id, _)| *id)
            .find(|id| familiar(*id).is_some())
    }

    /// Window `id` is empty (again): the document is its opener's.
    pub(crate) fn emptied(&self, id: u32) {
        let table = &mut *self.0.borrow_mut();
        let opener = table.open.get(&id).and_then(|w| w.opener);
        let from = opener.and_then(|id| table.open.get(&id));
        let from = from.map(|w| (w.origin.clone(), w.policy));
        if let Some(window) = table.open.get_mut(&id) {
            (window.origin, window.policy) = from.unwrap_or_default();
            (window.blank, window.awaits) = (true, false);
            window.left.clear();
        }
    }

    /// A document of `origin` with `policy` is in window `id` now. The id it
    /// goes by from here on: another one if that parts it from the windows
    /// that knew it.
    pub(crate) fn landed(&self, id: u32, origin: String, policy: OpenerPolicy) -> u32 {
        let table = &mut *self.0.borrow_mut();
        let Some(window) = table.open.get_mut(&id) else {
            return id;
        };
        let same_origin = window.origin == origin;
        let parts = window.policy.parts(policy, same_origin, window.blank);
        window.origin = origin;
        window.policy = policy;
        (window.blank, window.awaits) = (false, false);
        if !parts {
            return id;
        }
        table.last_group += 1;
        table.last_id += 1;
        let (new_id, group) = (table.last_id, table.last_group);
        if let Some(window) = table.open.remove(&id) {
            table.open.insert(
                new_id,
                Window {
                    name: String::new(),
                    group,
                    opener: None,
                    ..window
                },
            );
        }
        new_id
    }
}

/// A window `open` promised and no tab shows yet: gone if none ever does.
#[derive(Debug, Clone)]
pub struct Promised(Rc<Promise>);

#[derive(Debug)]
struct Promise {
    id: u32,
    windows: Windows,
    kept: Cell<bool>,
}

impl Promised {
    pub(crate) fn new(windows: &Windows, opener: Option<u32>, name: &str) -> Self {
        Self(Rc::new(Promise {
            id: windows.add(opener, name),
            windows: windows.clone(),
            kept: Cell::new(false),
        }))
    }

    pub(crate) fn id(&self) -> u32 {
        self.0.id
    }

    /// A tab has it.
    pub(crate) fn keep(self) -> u32 {
        self.0.kept.set(true);
        self.0.id
    }
}

impl Drop for Promise {
    fn drop(&mut self) {
        if !self.kept.get() {
            self.windows.remove(self.id);
        }
    }
}

impl PartialEq for Promised {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Promised {}

/// What a script asked of a window, for after it returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowAction {
    /// A tab for a window `open` made; `url` as written, maybe empty.
    Open {
        window: Promised,
        url: String,
    },
    /// The same for one the page gets nothing of (`noopener`). `found`: the
    /// one that is there by its name.
    OpenApart {
        url: String,
        found: Option<u32>,
    },
    /// `url` in the window that is there, or in this page's own (`None`).
    Go {
        window: Option<u32>,
        url: String,
    },
    /// `url` in the frame of this page called so.
    GoInFrame {
        name: String,
        url: String,
    },
    Focus(u32),
    /// `open` of one that is there, for no address: to use it.
    Take(u32),
    /// `open` had no room for one more.
    Full,
    /// `open` without a press.
    Refused,
}

/// The document's own window, and the last press in it.
#[derive(Default)]
pub(super) struct OwnWindow {
    /// 0: there are no tabs.
    id: Cell<u32>,
    windows: RefCell<Windows>,
    pressed_at: Cell<Option<u64>>,
    used: Cell<bool>,
    /// The click being dispatched has Cmd (Ctrl) with it.
    pub(super) command: Cell<bool>,
    /// What the engine gave with the click being dispatched, for its default
    /// action to show that it is that click's; 0 when there is none.
    pub(super) ticket: Cell<f64>,
    /// The names of the frames inside the page's frames: their documents are
    /// not this one's.
    pub(super) inner_frames: RefCell<Vec<String>>,
}

pub(super) type SharedOwnWindow = Rc<OwnWindow>;

impl OwnWindow {
    pub(super) fn set(&self, id: u32, windows: Windows) {
        self.id.set(id);
        *self.windows.borrow_mut() = windows;
    }

    /// The person or the agent pressed a button or key on the page.
    pub(super) fn press(&self, now: u64) {
        self.pressed_at.set(Some(now));
        self.used.set(false);
    }

    /// The button of that press went up: it counts from now.
    pub(super) fn release(&self, now: u64) {
        if self.pressed_at.get().is_some() {
            self.pressed_at.set(Some(now));
        }
    }

    /// The last press may still open a window, or has.
    fn is_live(&self, now: u64) -> bool {
        self.pressed_at
            .get()
            .is_some_and(|at| now.saturating_sub(at) < PRESS_MS)
    }

    /// Use the last press for a new window: each opens one.
    pub(super) fn take_press(&self, now: u64) -> bool {
        self.is_live(now) && !self.used.replace(true)
    }

    fn has_frame(&self, document: &Document, name: &str) -> bool {
        has_iframe_named(document, name) || self.inner_frames.borrow().iter().any(|n| n == name)
    }

    /// How link or form `element` may open a window for `target` now.
    /// `trusted`: the person's (or agent's) own click on it, which needs no
    /// more.
    pub(super) fn opening(
        &self,
        document: &Document,
        element: NodeId,
        target: &str,
        (trusted, behind): (bool, bool),
        now: u64,
    ) -> Opening {
        let id = self.id.get();
        let target = target.trim();
        let windows = self.windows.borrow();
        let opens = id != 0
            && (behind
                || !(names_this_page(target)
                    || self.has_frame(document, target)
                    || windows.find(id, target).is_some()));
        let opener = super::activation::opener_wanted(document, element);
        // (The click itself uses the press only when the tab opens: a
        // `submit` handler may open the window its form names first.)
        let allowed = trusted || (opens && self.take_press(now));
        // As in browsers, what the script does next finds the window.
        let name = name_for(target);
        let named = !trusted && !behind && opener != Some(false) && !name.is_empty();
        let window = (named && allowed && !windows.is_full())
            .then(|| Promised::new(&windows, Some(id), name));
        Opening {
            trusted,
            allowed,
            elsewhere: !trusted && !opens,
            live: trusted || self.is_live(now),
            behind,
            opener,
            window,
            form: None,
        }
    }
}

/// For [`OwnWindow::ticket`]: nothing a page can guess. (0, no click's, when
/// the system has no random bytes.)
pub(super) fn new_ticket() -> f64 {
    let mut bytes = [0; 4];
    getrandom::fill(&mut bytes).map_or(0.0, |()| f64::from(u32::from_le_bytes(bytes)) + 1.0)
}

/// `target` is a keyword for the page itself (a page has nothing around it).
fn names_this_page(target: &str) -> bool {
    target.is_empty()
        || ["_self", "_parent", "_top"]
            .iter()
            .any(|keyword| target.eq_ignore_ascii_case(keyword))
}

/// What a window opened for `target` is called: `_blank` is no name (any other
/// `_word` that is no keyword is one, as in HTML).
pub(crate) fn name_for(target: &str) -> &str {
    if target.eq_ignore_ascii_case("_blank") {
        ""
    } else {
        target
    }
}

/// Whether `document` has an `<iframe>` called `name`, shown or not.
pub(crate) fn has_iframe_named(document: &Document, name: &str) -> bool {
    if name.is_empty() || name.starts_with('_') {
        return false;
    }
    let mut stack: Vec<NodeId> = document.roots().to_vec();
    while let Some(node) = stack.pop() {
        if document.element_data(node).is_some_and(|e| {
            e.tag_name == "iframe" && e.attributes.get("name").is_some_and(|n| n == name)
        }) {
            return true;
        }
        stack.extend(document.flat_children(node).iter());
    }
    false
}

// What `__mb_window_open` answers (a window's id is above 0).
const REFUSED: i64 = -1;
const THIS_PAGE: i64 = -2;
const A_FRAME: i64 = -3;
/// Done, but the page gets nothing to reach it by.
const NOTHING: i64 = -4;

pub(super) fn register_windows(
    ctx: &Ctx<'_>,
    dom: Rc<RefCell<Document>>,
    queue: ActionQueue,
    person: Rc<Cell<bool>>,
    own: SharedOwnWindow,
    clock: ClockSource,
) -> Result<()> {
    let globals = ctx.globals();
    let person_p = person.clone();
    let push = move |queue: &ActionQueue, action: WindowAction, live: bool| {
        let mut queue = queue.borrow_mut();
        if queue.len() < MAX_QUEUED {
            queue.push(QueuedAction {
                action: ActivationAction::Window(action),
                from_person: person_p.get(),
                opening: Opening {
                    live,
                    ..Opening::default()
                },
            });
        }
    };

    let (own_g, queue_g, clock_g) = (own.clone(), queue.clone(), clock.clone());
    let person_g = person.clone();
    let push_g = push.clone();
    globals.set(
        "__mb_window_open",
        Func::from(move |url: String, name: String, apart: bool| -> i64 {
            let id = own_g.id.get();
            if id == 0 {
                return REFUSED;
            }
            let now = clock_g.now_ms();
            let live = own_g.is_live(now);
            let push = |action| push_g(&queue_g, action, live);
            let (windows, name) = (own_g.windows.borrow(), name.as_str());
            let found = windows.find(id, name);
            if (names_this_page(name) && !name.is_empty()) || found == Some(id) {
                if !url.is_empty() {
                    push(WindowAction::Go { window: None, url });
                }
                return if apart { NOTHING } else { THIS_PAGE };
            }
            if own_g.has_frame(&dom.borrow(), name) {
                if !url.is_empty() {
                    let name = name.to_string();
                    push(WindowAction::GoInFrame { name, url });
                }
                return if apart { NOTHING } else { A_FRAME };
            }
            // What the person opens in an agent's page and that keeps nothing of
            // is a tab of theirs, if they have any: that is for the page to say.
            let persons = apart && person_g.get() && windows.are_agents();
            if let Some(found) = found {
                if !url.is_empty() && persons && own_g.take_press(now) {
                    let found = Some(found);
                    push(WindowAction::OpenApart { url, found });
                } else if !url.is_empty() {
                    let window = Some(found);
                    push(WindowAction::Go { window, url });
                } else {
                    push(WindowAction::Take(found));
                }
                return if apart { NOTHING } else { i64::from(found) };
            }
            if queue_g.borrow().len() >= MAX_QUEUED {
                return REFUSED;
            }
            if windows.is_full() && !persons {
                push(WindowAction::Full);
                return REFUSED;
            }
            if !own_g.take_press(now) {
                push(WindowAction::Refused);
                return REFUSED;
            }
            if apart {
                push(WindowAction::OpenApart { url, found: None });
                return NOTHING;
            }
            let window = Promised::new(&windows, Some(id), name_for(name));
            let answer = i64::from(window.id());
            push(WindowAction::Open { window, url });
            answer
        }),
    )?;
    let own_g = own.clone();
    globals.set(
        "__mb_window_is_blank",
        Func::from(move |id: u32| -> bool { own_g.windows.borrow().is_blank(id) }),
    )?;
    let own_g = own.clone();
    globals.set(
        "__mb_window_is_open",
        Func::from(move |id: u32| -> bool { own_g.windows.borrow().is_open(id) }),
    )?;
    globals.set(
        "__mb_window_act",
        Func::from(move |id: u32, kind: u32, url: String| {
            let windows = own.windows.borrow();
            if !windows.is_open(id) {
                return;
            }
            let action = match kind {
                0 => return windows.close(id, person.get()),
                1 => WindowAction::Focus(id),
                _ => WindowAction::Go {
                    window: Some(id),
                    url,
                },
            };
            // (Sent elsewhere, it stays where it is: in front or behind.)
            let live = kind == 1 && own.is_live(clock.now_ms());
            push(&queue, action, live);
        }),
    )?;
    ctx.eval::<(), _>(WINDOWS_BOOT)
}

const WINDOWS_BOOT: &str = include_str!("boot/windows_boot.js");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_found_by_those_that_may() {
        let windows = Windows::default();
        let page = windows.add(None, "");
        windows.landed(page, "https://a.test".into(), OpenerPolicy::UnsafeNone);
        let popup = windows.add(Some(page), "pop");
        assert_eq!(windows.find(page, "pop"), Some(popup));
        assert_eq!(windows.find(popup, "pop"), Some(popup));
        // Another site there: still the one that opened it finds it.
        windows.landed(popup, "https://b.test".into(), OpenerPolicy::UnsafeNone);
        assert_eq!(windows.find(page, "pop"), Some(popup));
        // Not the other way round, nor one nothing connects it to.
        let named = windows.add(Some(page), "first");
        windows.landed(named, "https://a.test".into(), OpenerPolicy::UnsafeNone);
        assert_eq!(windows.find(popup, "first"), None);
        assert_eq!(windows.find(named, "pop"), Some(popup));
        let stranger = windows.add(None, "");
        windows.landed(stranger, "https://a.test".into(), OpenerPolicy::UnsafeNone);
        assert_eq!(windows.find(stranger, "first"), None);
    }

    #[test]
    fn an_opener_policy_parts_windows() {
        use OpenerPolicy::*;
        // The opener's, the popup's, one origin, do they stay together: MDN's
        // table for a popup's first document.
        for (opener, popup, same_origin, together) in [
            (UnsafeNone, UnsafeNone, false, true),
            (UnsafeNone, SameOriginAllowPopups, true, false),
            (UnsafeNone, SameOrigin, true, false),
            (UnsafeNone, NoopenerAllowPopups, true, false),
            (SameOriginAllowPopups, UnsafeNone, false, true),
            (SameOriginAllowPopups, SameOriginAllowPopups, true, true),
            (SameOriginAllowPopups, SameOriginAllowPopups, false, false),
            (SameOriginAllowPopups, SameOrigin, true, false),
            (SameOriginAllowPopups, NoopenerAllowPopups, true, false),
            (SameOrigin, UnsafeNone, false, false),
            (SameOrigin, SameOriginAllowPopups, true, false),
            (SameOrigin, SameOrigin, true, true),
            (SameOrigin, SameOrigin, false, false),
            (NoopenerAllowPopups, UnsafeNone, false, true),
            (NoopenerAllowPopups, SameOriginAllowPopups, true, false),
            (NoopenerAllowPopups, SameOrigin, true, false),
            (NoopenerAllowPopups, NoopenerAllowPopups, true, false),
        ] {
            let windows = Windows::default();
            let page = windows.add(None, "");
            let page = windows.landed(page, "https://a.test".into(), opener);
            let window = windows.add(Some(page), "pop");
            let origin = if same_origin {
                "https://a.test"
            } else {
                "https://b.test"
            };
            let after = windows.landed(window, origin.into(), popup);
            let case = (opener, popup, same_origin);
            assert_eq!(after == window, together, "{case:?}");
            assert_eq!(windows.is_open(window), together, "{case:?}");
            assert_eq!(windows.find(page, "pop").is_some(), together, "{case:?}");
        }
    }

    #[test]
    fn a_page_keeps_its_windows_from_one_document_to_the_next() {
        use OpenerPolicy::*;
        // Only a popup's first document parts from its opener for wanting to.
        for policy in [SameOrigin, SameOriginAllowPopups, NoopenerAllowPopups] {
            let windows = Windows::default();
            let page = windows.landed(windows.add(None, ""), "a".into(), policy);
            assert_eq!(windows.landed(page, "a".into(), policy), page, "{policy:?}");
            assert_ne!(windows.landed(page, "b".into(), policy), page, "{policy:?}");
        }
    }

    #[test]
    fn a_press_is_good_for_a_while_and_for_one_window() {
        let own = OwnWindow::default();
        assert!(!own.is_live(0) && !own.take_press(0));
        own.press(1000);
        // Held down for long: it counts from when it is let go.
        own.release(9000);
        assert!(own.is_live(13_999) && !own.is_live(14_000));
        assert!(own.take_press(13_999));
        assert!(own.is_live(13_999) && !own.take_press(13_999));
        // (A release alone is no press: the button went down elsewhere.)
        own.release(20_000);
        assert!(!own.take_press(20_000));
        own.press(30_000);
        assert!(own.take_press(30_000) && !own.take_press(40_000));
    }

    #[test]
    fn a_window_no_tab_took_is_gone() {
        let windows = Windows::default();
        let promised = Promised::new(&windows, None, "");
        let id = promised.0.id;
        assert!(windows.is_open(id));
        drop(promised);
        assert!(!windows.is_open(id));
        let id = Promised::new(&windows, None, "").keep();
        assert!(windows.is_open(id));
    }
}
