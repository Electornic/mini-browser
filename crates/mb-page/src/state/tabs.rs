// A window's tabs (docs/tabs.md): the pages that are open and which of them
// is in front — the one that is drawn and takes the input.
//
// The window hands every frame's input to `Tabs::route` first. It takes
// what is the tabs' own — a click in the tab strip, a tab shortcut — and
// leaves the rest for the page in front, which knows of no other: it only
// gets the labels it draws in the strip.
//
// A tab behind goes on slowly (`behind.rs`): `run_behind`, after the frame
// is shown, gives those with something to do a tick a second.
//
// A page that panics the engine takes only its own tab down (docs/tabs.md
// "2b단계"): whatever runs a page here is guarded, and the page is replaced
// by an error page.
//
// A window that shows an agent's work has one tab of the agent's (`agent`) and
// the person's beside it (docs/tabs.md "에이전트와 안전").

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::{
    BrowserState, ImeRequest, Session, StartOptions, empty_tab, lifecycle::document_title,
    new_tabs::TabRequest, start_state,
};
use crate::{
    chrome::ChromeExtras,
    input::{ImeEvent, TabKey, WindowInput},
    net::Url,
    palette, profile,
    render::FrameScene,
    tab_strip::{self, StripPart, TabLabel, TabMark, TabStrip},
    view::DocumentView,
};

/// The most tabs a person can have open.
pub const MAX_TABS: usize = crate::js::windows::MAX_WINDOWS;
/// The longest title a label carries, in characters: more never fits.
const MAX_TITLE_CHARS: usize = 120;
/// How often one frame is tried: as it is, after a title was replaced, and
/// with an error page, with and without the address.
const FRAME_TRIES: usize = 4;
/// The names a tab can go by: its title, its host, "New tab".
const TAB_NAMES: usize = 3;
/// A tab behind runs once in each of these.
const BEHIND_MS: u64 = 1000;
/// How long the tabs behind may take at a time: the ones left over run after
/// the next frame. (One that has begun is not interrupted.)
const BEHIND_BUDGET: Duration = Duration::from_millis(8);

/// Whose tab it is: decided when it opens, and never changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabOwner {
    /// An agent works in it (a person may too). What a script does there
    /// may be the agent's doing, so the policy gate is asked.
    #[default]
    Agent,
    /// Only a person uses it. Its pages go where they go, as in any browser.
    Person,
}

type NewPage = Box<dyn Fn(&Session) -> BrowserState>;

pub struct Tabs {
    /// The session of every page in `tabs`.
    session: Session,
    /// In the tab strip's order; never empty.
    tabs: Vec<Tab>,
    front: usize,
    /// Makes the page of a new tab.
    new_page: NewPage,
    agent: Option<AgentTab>,
    /// What the embedder adds to the chrome of the page in front.
    extras: ChromeExtras,
    next_id: u32,
    /// The `×` or `+` the button went down on: it acts on the release, if
    /// that is there too.
    strip_press: Option<(StripPart, u32)>,
    /// The button that is down was pressed on the strip, or in a tab that
    /// is no longer in front: nothing to the page in front.
    held_elsewhere: bool,
    /// Another tab came to the front since the last frame, behind the window's
    /// back ([`Self::run_behind`]). Whether the one that left was composing.
    left_unseen: Option<bool>,
    hovered: Option<StripPart>,
    closed: Vec<BrowserState>,
    /// The views rebuilds behind let go of.
    retired: Vec<Rc<DocumentView>>,
    /// The window's clock at the last frame.
    clock_ms: u64,
    /// The strip that was last seen to lay out: the window's width and the
    /// titles of the tabs behind.
    checked: (usize, Vec<String>),
}

/// The tab an agent works in. It stays open.
struct AgentTab {
    id: u32,
    /// Makes its page anew, for one that panicked the engine.
    new_page: NewPage,
    /// The person has something to answer there.
    asks: bool,
    crashed: bool,
}

struct Tab {
    id: u32,
    /// The tab it was opened from: the one shown when it closes.
    opener: Option<u32>,
    page: BrowserState,
    behind: Behind,
}

/// The time a tab behind keeps.
#[derive(Default)]
struct Behind {
    /// When it last ran, on the window's clock: the next time is in another
    /// second of it.
    ran_ms: u64,
    /// What it did as it went behind is still to be seen to.
    left: bool,
    /// It went behind since the last frame: the next one has the time.
    /// (What `route` could tell is the last frame's, maybe long ago.)
    leaves: bool,
    /// The wake hook's count before it last ran.
    rings: u64,
}

impl Tab {
    fn new(id: u32, opener: Option<u32>, page: BrowserState) -> Self {
        Self {
            id,
            opener,
            page,
            behind: Behind::default(),
        }
    }

    /// How long until it may run, and has something to: tabs whose work is
    /// more frequent than that run together, as each second begins.
    fn delay(&self, clock_ms: u64, rings: u64) -> Option<Duration> {
        let work = if self.behind.left {
            Duration::ZERO
        } else {
            self.page.behind_delay(self.behind.rings != rings)?
        };
        let may = second_after(self.behind.ran_ms).saturating_sub(clock_ms);
        Some(work.max(Duration::from_millis(may)))
    }
}

fn second_after(clock_ms: u64) -> u64 {
    (clock_ms / BEHIND_MS + 1) * BEHIND_MS
}

/// A frame of the page in front, drawn ([`Tabs::frame`]).
pub struct Shown {
    pub ime: ImeRequest,
    /// When the page wants its next frame without input.
    pub next: Option<Duration>,
    /// The view a rebuild let go of: to be freed off the frame.
    pub retired: Option<Rc<DocumentView>>,
    /// The page panicked the engine, and this is an error page.
    pub crashed: bool,
    /// The page brought another tab to the front: the next frame's.
    pub switched: bool,
}

/// What `Tabs::route` did that the window has a part in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Routed {
    /// The last tab was closed: so is the window.
    pub close_window: bool,
    /// Another tab came to the front.
    pub switched: bool,
}

impl Tabs {
    /// A window that opens with `page`. `new_page` makes the page of each
    /// tab opened later, a tab of the session it is given.
    pub fn new(page: BrowserState, new_page: impl Fn(&Session) -> BrowserState + 'static) -> Self {
        Self {
            session: page.session().clone(),
            tabs: vec![Tab::new(0, None, page)],
            front: 0,
            new_page: Box::new(new_page),
            agent: None,
            extras: ChromeExtras::default(),
            next_id: 1,
            strip_press: None,
            held_elsewhere: false,
            left_unseen: None,
            hovered: None,
            closed: Vec::new(),
            retired: Vec::new(),
            clock_ms: 0,
            checked: (0, Vec::new()),
        }
    }

    /// A window on an agent's `page`. The tabs opened beside it are the
    /// person's: empty ones, that share nothing with it. `new_page` makes the
    /// agent's page anew should it panic the engine.
    pub fn beside_agent(
        page: BrowserState,
        system_fonts: bool,
        new_page: impl Fn(&Session) -> BrowserState + 'static,
    ) -> Self {
        let mut tabs = Self::new(page, move |session| empty_tab(session, system_fonts));
        tabs.agent = Some(AgentTab {
            id: tabs.tabs[0].id,
            new_page: Box::new(new_page),
            asks: false,
            crashed: false,
        });
        tabs
    }

    fn agent_index(&self) -> Option<usize> {
        let id = self.agent.as_ref()?.id;
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// The page the agent works in, whichever is in front.
    pub fn agent(&self) -> Option<&BrowserState> {
        self.agent_index().map(|index| &self.tabs[index].page)
    }

    pub fn agent_mut(&mut self) -> Option<&mut BrowserState> {
        self.agent_index().map(|index| &mut self.tabs[index].page)
    }

    /// The agent's tab is the one in front.
    pub fn agent_in_front(&self) -> bool {
        self.agent_index() == Some(self.front)
    }

    /// The agent's tab is the one in front, and its page has been told so: a
    /// frame of it was drawn since.
    pub fn shows_agent(&self) -> bool {
        self.agent_in_front() && !self.front().is_hidden()
    }

    /// Show the agent's tab.
    pub fn show_agent(&mut self, input: &mut WindowInput) {
        if let Some(index) = self.agent_index() {
            self.show(index, input);
        }
    }

    /// Whether the person has something to answer in the agent's tab: the
    /// strip says so.
    pub fn set_agent_asks(&mut self, asks: bool) {
        if let Some(agent) = &mut self.agent {
            agent.asks = asks;
        }
    }

    /// Whether the agent's page has panicked the engine since the last call,
    /// in a frame of the person's or behind.
    pub fn take_agent_crash(&mut self) -> bool {
        let agent = self.agent.as_mut();
        agent.is_some_and(|agent| std::mem::take(&mut agent.crashed))
    }

    /// What is left of the agent's page is not to be used again: a new one
    /// takes its place, on nothing. The agent's own work panicked it.
    pub fn renew_agent(&mut self) {
        let Some(index) = self.agent_index() else {
            return;
        };
        if let Some(agent) = &self.agent {
            let mut page = (agent.new_page)(&self.session);
            page.set_hidden(index != self.front);
            let old = std::mem::replace(&mut self.tabs[index].page, page);
            self.closed.push(old);
        }
    }

    /// What the embedder adds to the chrome, from the next frame on.
    pub fn set_extras(&mut self, extras: ChromeExtras) {
        self.extras = extras;
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The page in front.
    pub fn front(&self) -> &BrowserState {
        &self.tabs[self.front].page
    }

    /// The page in front, with the strip it draws as it is now.
    pub fn front_mut(&mut self) -> &mut BrowserState {
        let strip = TabStrip {
            tabs: self.labels(),
            front: self.front,
            hovered: self.hovered,
            kept: self.agent_index(),
            reserved: self.extras.strip_reserved,
        };
        let page = &mut self.tabs[self.front].page;
        page.tab_strip = Some(strip);
        page.chrome_extras = self.extras;
        page
    }

    /// One frame of the page in front, for a window `width` × `height` CSS px
    /// at `clock_ms` on the window's clock: runs it with `input`, what
    /// `route` left, and hands the scene to `draw`.
    ///
    /// Neither may take the window down. A page that panics the engine is
    /// replaced by an error page and that is drawn instead; a panic in `draw`
    /// can also be the title of a tab behind, which then gives way to its
    /// host. `draw` must be able to start over after a panic.
    pub fn frame(
        &mut self,
        (width, height): (usize, usize),
        clock_ms: u64,
        input: &WindowInput,
        draw: &mut dyn FnMut(&FrameScene),
    ) -> Shown {
        self.check_titles(width);
        self.clock_ms = clock_ms;
        for tab in &mut self.tabs {
            if std::mem::take(&mut tab.behind.leaves) {
                tab.behind.ran_ms = clock_ms;
            }
        }
        // The input was for the page that panicked, and part of it is done.
        let mut rest = WindowInput {
            mouse_position: input.mouse_position,
            left_mouse_held: input.left_mouse_held,
            ..WindowInput::default()
        };
        let mut crashed = false;
        for attempt in 0..FRAME_TRIES {
            let input = if attempt == 0 { input } else { &rest };
            self.front_mut();
            let scene = self.on_front(|page| {
                if page.is_hidden() {
                    page.come_to_front((width, height));
                }
                // The caret blinks by the window's clock: frames come only
                // when something is due (see `Shown::next`), not 60 times a
                // second.
                page.set_caret_clock(clock_ms);
                let built = std::time::Instant::now();
                let scene = profile::time_block("frame::display_list", || {
                    page.display_scene(width, height, input)
                });
                // A wheel step's hover hold counts from here (compat round 7
                // 4a).
                page.set_frame_built_clock(clock_ms + built.elapsed().as_millis() as u64);
                scene
            });
            let shown = match scene {
                None => None,
                Some(scene) if self.draws(|| draw(&scene)) => self.on_front(|page| Shown {
                    ime: page.ime_request(),
                    next: page.next_frame_delay(clock_ms),
                    retired: page.take_retired_view(),
                    crashed,
                    switched: false,
                }),
                // Not the page's doing, if a title is.
                Some(_) if self.drop_bad_titles(width, draw) => continue,
                Some(_) => None,
            };
            if let Some(mut shown) = shown {
                let front = self.tabs[self.front].id;
                if self.serve(front, (width, height)) {
                    shown.next = Some(Duration::ZERO);
                    shown.switched = self.tabs[self.front].id != front;
                    // (The button is down on the page that left.)
                    self.held_elsewhere |= shown.switched && input.left_mouse_held;
                }
                return shown;
            }
            // What the button is down on is gone.
            self.held_elsewhere |= input.left_mouse_held;
            rest.left_mouse_held = false;
            // Twice in a row: the address itself may be what does it.
            self.crash(self.front, !crashed);
            crashed = true;
        }
        Shown {
            ime: ImeRequest::default(),
            next: None,
            retired: None,
            crashed,
            switched: false,
        }
    }

    /// Take in the load the page in front waits for, if that is in, ahead of the
    /// frame that would: the embedder has input for the page there was.
    pub fn land_front(&mut self) {
        let landed = self.on_front(|page| {
            page.sync_fonts();
            page.poll_pending_navigation();
        });
        if landed.is_none() {
            self.crash(self.front, true);
        }
    }

    /// Drawing what the last frame made of the page in front panicked, and the
    /// embedder drew it itself. As in [`Self::frame`]: a title gives way, or
    /// an error page takes its place.
    pub fn drawing_failed(&mut self, width: usize, draw: &mut dyn FnMut(&FrameScene)) {
        if !self.drop_bad_titles(width, draw) {
            self.held_elsewhere = true;
            self.crash(self.front, true);
        }
    }

    /// Runs `work` on the page in front. `None`: it panicked.
    fn on_front<R>(&mut self, work: impl FnOnce(&mut BrowserState) -> R) -> Option<R> {
        self.on(self.front, work)
    }

    fn on<R>(&mut self, index: usize, work: impl FnOnce(&mut BrowserState) -> R) -> Option<R> {
        let page = &mut self.tabs[index].page;
        let _quiet = self.session.quiet_for(page.owner);
        guarded(|| work(page))
    }

    /// Whether `draw`, of what the page in front made, gets through without a
    /// panic.
    pub fn draws(&self, draw: impl FnOnce()) -> bool {
        let _quiet = self.session.quiet_for(self.front().owner);
        guarded(draw).is_some()
    }

    /// The page of tab `index` panicked the engine: what is left of it may be
    /// half done, so nothing more runs in it. An error page takes its place,
    /// with its address (unless that is not to be kept) and its history. It is
    /// not opened again by itself: it would panic again.
    fn crash(&mut self, index: usize, keep_address: bool) {
        let old = &mut self.tabs[index].page;
        let site = old.site_left();
        let address = match (&old.current_url, &old.failed_address) {
            _ if !keep_address => String::new(),
            (Some(url), _) => url.to_string(),
            (None, Some(address)) => address.clone(),
            (None, None) => String::new(),
        };
        let back = std::mem::take(&mut old.back_stack);
        let forward = std::mem::take(&mut old.forward_stack);
        let owner = old.owner;
        let window = old.window;
        // (The tabs it asked for go with it.)
        old.tab_requests.clear();
        let policy = old.agent_policy.clone();
        let size = old.script_viewport;
        let waits = !old.progressive_load;
        let _quiet = self.session.quiet_for(owner);
        page_log!("[tabs] the engine panicked in a tab; its page is replaced");
        let agent = self.agent.as_mut();
        let agent = agent.filter(|agent| agent.id == self.tabs[index].id);
        let new_page = match agent {
            Some(agent) => {
                agent.crashed = true;
                &agent.new_page
            }
            None => &self.new_page,
        };
        let page = guarded(|| new_page(&self.session));
        // The start page lists titles of other sites.
        let mut page = page.unwrap_or_else(|| {
            let session = self.session.clone();
            start_state(
                None,
                StartOptions {
                    progressive: true,
                    session,
                    owner,
                    ..StartOptions::default()
                },
            )
        });
        if owner == TabOwner::Agent {
            // (What was refused stays refused.)
            page.agent_policy = policy;
            page.can_ask = false;
            page.set_waits(waits);
            page.set_viewport(size.0 as usize, size.1 as usize);
        }
        page.back_stack = back;
        page.forward_stack = forward;
        page.address_input = address;
        page.address_bar_focused = false;
        page.show_error_page(
            "this page crashed",
            "The browser engine failed on this page. Your other tabs are fine.",
        );
        if let Some(site) = site {
            page.continue_from(site);
        }
        if window != 0 {
            page.join_tabs(window);
        }
        if index != self.front {
            page.set_hidden(true);
        }
        let old = std::mem::replace(&mut self.tabs[index].page, page);
        self.closed.push(old);
    }

    /// What each tab goes by.
    fn labels(&self) -> Vec<TabLabel> {
        let agent = self.agent.as_ref();
        let mark = |id| match agent.filter(|agent| agent.id == id) {
            Some(agent) if agent.asks => TabMark::Asking,
            Some(_) => TabMark::Agent,
            None => TabMark::None,
        };
        let label = |tab: &Tab| TabLabel {
            mark: mark(tab.id),
            ..tab.page.tab_label()
        };
        self.tabs.iter().map(label).collect()
    }

    /// Lay the strip out before a frame does, when it changed: a title of a
    /// tab behind that panics the engine must not look like the front page's
    /// doing.
    fn check_titles(&mut self, width: usize) {
        if self.checked != (width, self.titles_behind()) {
            self.drop_bad_titles(width, &mut |_| {});
            self.checked = (width, self.titles_behind());
        }
    }

    fn titles_behind(&self) -> Vec<String> {
        let tabs = self.tabs.iter().enumerate();
        let behind = tabs.filter(|(index, _)| *index != self.front);
        behind.map(|(_, tab)| tab.page.tab_label().title).collect()
    }

    /// Lay out and `draw` the title of each tab behind alone, and stop using
    /// those that panic the engine. True: there was one.
    fn drop_bad_titles(&mut self, width: usize, draw: &mut dyn FnMut(&FrameScene)) -> bool {
        let nameless = TabStrip {
            tabs: vec![TabLabel::default(); self.tabs.len()],
            front: self.front,
            hovered: None,
            kept: None,
            reserved: 0.0,
        };
        // (Whose title it is shows only once it fails.)
        let _quiet = self.session.quiet_for(TabOwner::Person);
        let mut drawn = |strip: &TabStrip| {
            let commands = || tab_strip::commands(strip, width as f32);
            guarded(|| draw(&FrameScene::from_commands(commands()))).is_some()
        };
        // No title is to blame if the strip can't be drawn without them.
        if self.tabs.len() == 1 || !drawn(&nameless) {
            return false;
        }
        let mut found = false;
        for index in (0..self.tabs.len()).filter(|index| *index != self.front) {
            for _ in 0..TAB_NAMES {
                let label = self.tabs[index].page.tab_label();
                let mut strip = nameless.clone();
                strip.tabs[index] = label.clone();
                if drawn(&strip) {
                    break;
                }
                let bad = &mut self.tabs[index].page.undrawable_names;
                // The title and the host it has now.
                if bad.len() >= TAB_NAMES - 1 {
                    bad.remove(0);
                }
                bad.push(label.title);
                found = true;
            }
        }
        found
    }

    /// Which tab is in front, counted from the left.
    pub fn front_index(&self) -> usize {
        self.front
    }

    /// How many tabs are open.
    pub fn count(&self) -> usize {
        self.tabs.len()
    }

    /// Do what `input` asks of the tabs, in a window `window_width` wide,
    /// and take it out of `input`: what is left is for the page in front.
    pub fn route(&mut self, input: &mut WindowInput, window_width: usize) -> Routed {
        let mut routed = Routed::default();
        let shown = self.tabs[self.front].id;
        let left = self.left_unseen.take();
        if left == Some(true) {
            // (Composed in the page that went.)
            input.ime.clear();
        }
        if input.left_mouse_pressed {
            self.held_elsewhere = false;
        }
        // The shortcut came first: a press in this input is the next tab's,
        // a button already down is the last one's.
        let dragging = input.left_mouse_held && !input.left_mouse_pressed;
        self.held_elsewhere |= dragging && left.is_some();
        if let Some(key) = input.tab_key.take() {
            routed.close_window = self.press_key(key, input);
            self.held_elsewhere |= dragging && self.tabs[self.front].id != shown;
        }
        if !routed.close_window {
            routed.close_window = self.click(input, window_width);
        }
        // (The page that went may have closed others as it did.)
        let closing = self.session.windows().closing();
        let goes = |tab: &Tab| closing.contains(&tab.page.window);
        if self.tabs.iter().all(goes) {
            routed.close_window = true;
        } else {
            self.close_what_scripts_did();
        }
        self.hovered = self.part_under(input, window_width);
        let held = input.left_mouse_held;
        if self.held_elsewhere {
            input.left_mouse_pressed = false;
            input.left_mouse_held = false;
        }
        self.held_elsewhere &= held;
        routed.switched = left.is_some() || self.tabs[self.front].id != shown;
        routed
    }

    /// When a tab behind next has something to do, for a window that calls
    /// [`Self::run_behind`] after this frame.
    pub fn next_behind(&self) -> Option<Duration> {
        let rings = self.session.wake().rings();
        let delays = self.behind().filter_map(|index| {
            let delay = self.tabs[index].delay(self.clock_ms, rings)?;
            // Now is after this frame; what that leaves is for the next
            // second.
            let next = second_after(self.clock_ms) - self.clock_ms;
            Some(if delay.is_zero() {
                Duration::from_millis(next)
            } else {
                delay
            })
        });
        delays.min()
    }

    /// Run the tabs behind that have something to do. `(width, height)`: the
    /// window's size. After a frame is shown, so that it is not theirs that
    /// is waited for. Rings the wake hook if another frame is due for it.
    pub fn run_behind(&mut self, size: (usize, usize)) {
        let started = Instant::now();
        // Whether what the window was told of this ([`Self::next_behind`],
        // the strip) is out of date.
        let mut again = false;
        let mut ran_tabs = Vec::new();
        // The one that has waited longest first: those left over have their
        // turn before the others' next.
        let mut order: Vec<usize> = self.behind().collect();
        order.sort_by_key(|index| self.tabs[*index].behind.ran_ms);
        for index in order {
            let rings = self.session.wake().rings();
            let tab = &mut self.tabs[index];
            let due = tab.delay(self.clock_ms, rings) == Some(Duration::ZERO);
            let loads = tab.page.has_pending_navigation();
            if !due && !loads {
                continue;
            }
            if started.elapsed() >= BEHIND_BUDGET {
                again = true;
                continue;
            }
            let label = tab.page.tab_label();
            let ran = self.on(index, |page| {
                let landed = page.land_behind(size);
                if landed || due {
                    page.tick_behind();
                }
                landed
            });
            let tab = &mut self.tabs[index];
            if ran == Some(false) && !due {
                continue;
            }
            tab.behind = Behind {
                ran_ms: self.clock_ms,
                rings,
                ..Behind::default()
            };
            self.retired.extend(tab.page.take_retired_view());
            if ran.is_none() {
                self.crash(index, true);
            }
            ran_tabs.push(self.tabs[index].id);
            // A new document has its own timers, which were not counted.
            again |= ran != Some(false) || self.tabs[index].page.tab_label() != label;
        }
        let front = self.tabs[self.front].id;
        let composing = self.tabs[self.front].page.is_composing();
        for tab in ran_tabs {
            again |= self.serve(tab, size);
        }
        if self.tabs[self.front].id != front {
            self.left_unseen = Some(composing);
        }
        if again {
            self.session.wake().call();
        }
    }

    fn behind(&self) -> impl Iterator<Item = usize> + use<> {
        let front = self.front;
        (0..self.tabs.len()).filter(move |index| *index != front)
    }

    /// The views that tabs behind let go of since the last call.
    pub fn take_retired(&mut self) -> Vec<Rc<DocumentView>> {
        std::mem::take(&mut self.retired)
    }

    /// The pages of the tabs closed since the last call. Freeing one takes a
    /// while: after the frame is shown.
    pub fn take_closed(&mut self) -> Vec<BrowserState> {
        std::mem::take(&mut self.closed)
    }

    fn part_under(&self, input: &WindowInput, window_width: usize) -> Option<StripPart> {
        let point = input.mouse_position?;
        let (width, reserved) = (window_width as f32, self.extras.strip_reserved);
        let tabs = (self.count(), self.front);
        if reserved > 0.0 {
            return tab_strip::folded_part_at(width, reserved, tabs, point);
        }
        match tab_strip::part_at(width, tabs.0, tabs.1, point)? {
            StripPart::Close(index) if Some(index) == self.agent_index() => {
                Some(StripPart::Tab(index))
            }
            part => Some(part),
        }
    }

    /// The tab to show for the number in a folded strip: the agent's, when it
    /// asks something behind, else the next.
    fn next_wanted(&self) -> usize {
        let asks = self.agent.as_ref().is_some_and(|agent| agent.asks);
        let asking = self.agent_index().filter(|_| asks);
        let asking = asking.filter(|index| *index != self.front);
        asking.unwrap_or((self.front + 1) % self.count())
    }

    fn press_key(&mut self, key: TabKey, input: &mut WindowInput) -> bool {
        let count = self.count();
        let to = match key {
            TabKey::New => {
                self.open(input);
                return false;
            }
            TabKey::Close => return self.close(self.front, input),
            TabKey::Nth(place) => place.wrapping_sub(1),
            TabKey::Last => count - 1,
            TabKey::Next => (self.front + 1) % count,
            TabKey::Previous => (self.front + count - 1) % count,
        };
        if to < count {
            self.show(to, input);
        }
        false
    }

    /// The button on the strip: a tab comes to the front on the press, `×`
    /// and `+` act on the release. True: the last tab was closed.
    fn click(&mut self, input: &mut WindowInput, window_width: usize) -> bool {
        let part = self.part_under(input, window_width);
        if input.left_mouse_pressed {
            self.strip_press = None;
            match part {
                Some(StripPart::Tab(index)) if index != self.front => {
                    self.held_elsewhere = true;
                    self.show(index, input);
                }
                Some(StripPart::Close(index)) => {
                    self.held_elsewhere = true;
                    self.strip_press = part.zip(Some(self.tabs[index].id));
                }
                Some(StripPart::New) => {
                    self.held_elsewhere = true;
                    self.strip_press = Some((StripPart::New, 0));
                }
                Some(StripPart::Count) => {
                    self.held_elsewhere = true;
                    self.show(self.next_wanted(), input);
                }
                // The front tab itself, or nothing: a press on the chrome,
                // which takes the focus off the address bar.
                _ => {}
            }
        }
        if input.left_mouse_held {
            return false;
        }
        match (self.strip_press.take(), part) {
            (Some((StripPart::New, _)), Some(StripPart::New)) => {
                self.open(input);
                false
            }
            // (By its id: a shortcut may have closed a tab since the press.)
            (Some((StripPart::Close(_), id)), Some(StripPart::Close(index)))
                if self.tabs[index].id == id =>
            {
                self.close(index, input)
            }
            _ => false,
        }
    }

    /// Open a tab at the right end and show it.
    fn open(&mut self, input: &mut WindowInput) {
        let person = self.count() - usize::from(self.agent.is_some());
        if person >= MAX_TABS {
            self.tabs[self.front].page.tell_full();
            return;
        }
        let Some(page) = guarded(|| (self.new_page)(&self.session)) else {
            let front = &mut self.tabs[self.front].page;
            front.set_status("no new tab: it crashed", palette::Tone::Stop);
            return;
        };
        let opener = self.tabs[self.front].id;
        self.add(opener, page);
        self.show(self.count() - 1, input);
    }

    /// `page` in a new tab at the right end, opened from tab `opener`.
    fn add(&mut self, opener: u32, page: BrowserState) {
        self.tabs.push(Tab::new(self.next_id, Some(opener), page));
        self.next_id += 1;
    }

    /// Do what the page of tab `id` asked of the tabs as it ran. Whether it
    /// asked for anything. `size`: the window's.
    fn serve(&mut self, id: u32, size: (usize, usize)) -> bool {
        let closed = self.close_what_scripts_did();
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return closed;
        };
        let requests = std::mem::take(&mut self.tabs[index].page.tab_requests);
        let asked = !requests.is_empty();
        // Only the page in front brings another there: a person typing in one
        // tab stays in it, whatever goes on behind.
        let leads = index == self.front;
        for request in requests {
            if let Some(shows) = self.serve_one(id, request, size)
                && leads
            {
                self.show(shows, &mut WindowInput::default());
            }
        }
        // (One that was opened and closed at once.)
        self.close_what_scripts_did() || closed || asked
    }

    /// Close the tabs whose windows a script closed. For the page that did it
    /// they are gone already, and it may be gone itself by now. Whether there
    /// were any.
    fn close_what_scripts_did(&mut self) -> bool {
        let mut any = false;
        while let Some(index) = {
            let mut closing = self.session.windows().closing().into_iter();
            closing.find_map(|window| self.with_window(window))
        } {
            any = true;
            // A script doesn't close the window the tabs are in.
            if self.count() == 1 {
                let _quiet = self.session.quiet_for(TabOwner::Person);
                let Some(page) = guarded(|| (self.new_page)(&self.session)) else {
                    break;
                };
                self.add(self.tabs[index].id, page);
            }
            self.close(index, &mut WindowInput::default());
        }
        any
    }

    /// The tab to bring to the front for `request` of tab `id`.
    fn serve_one(&mut self, id: u32, request: TabRequest, size: (usize, usize)) -> Option<usize> {
        match request {
            TabRequest::Open {
                window,
                load,
                front,
            } => {
                // (Closed before it was there.)
                if !self.session.windows().is_open(window.id()) {
                    return None;
                }
                let _quiet = self.session.quiet_for(TabOwner::Person);
                let page = guarded(|| {
                    let mut page = (self.new_page)(&self.session);
                    page.set_hidden(true);
                    page.start_blank();
                    // (Kept only by a page that is there.)
                    page.join_tabs(window.keep());
                    if let Some(load) = load {
                        page.go_for_another(load, size);
                    }
                    page
                })?;
                self.add(id, page);
                front.then(|| self.count() - 1)
            }
            TabRequest::Go {
                window,
                load,
                front,
            } => {
                let to = self.with_window(window)?;
                self.tabs[to].behind.left = true;
                let went = self.on(to, |page| match load {
                    Some(load) => page.go_for_another(load, size),
                    None => page.go_blank(),
                });
                if went.is_none() {
                    self.crash(to, true);
                }
                front.then_some(to)
            }
            TabRequest::Focus(window) => self.with_window(window),
        }
    }

    fn with_window(&self, window: u32) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.page.window == window)
    }

    /// Bring tab `index` to the front.
    fn show(&mut self, index: usize, input: &mut WindowInput) {
        if index == self.front {
            return;
        }
        self.leave_front(input);
        self.front = index;
    }

    /// Close tab `index`. The last one stays and the answer is true: it is
    /// the window that closes.
    fn close(&mut self, index: usize, input: &mut WindowInput) -> bool {
        if self.agent_index() == Some(index) {
            let page = &mut self.tabs[index].page;
            page.set_status("the agent's tab stays open", palette::Tone::Muted);
            return false;
        }
        if self.count() == 1 {
            return true;
        }
        if index == self.front {
            self.leave_front(input);
        }
        let front = self.tabs[self.front].id;
        let closed = self.tabs.remove(index);
        self.session.windows().remove(closed.page.window);
        let place = |id: u32| self.tabs.iter().position(|tab| tab.id == id);
        self.front = place(front)
            // It was the front one: the tab it was opened from, else the one
            // to its right, else to its left.
            .or_else(|| closed.opener.and_then(place))
            .unwrap_or(index.min(self.tabs.len() - 1));
        self.closed.push(closed.page);
        false
    }

    /// The front page is about to go behind.
    fn leave_front(&mut self, input: &mut WindowInput) {
        let index = self.front;
        let page = &mut self.tabs[index].page;
        if page.is_composing() {
            // The input method finishing what was composed in the page that
            // leaves, which keeps that text (`leave_front`): not typing for
            // the page that comes. (winit sends an empty preedit before
            // every commit.)
            let empty =
                |event: &&ImeEvent| matches!(event, ImeEvent::Preedit(t, _) if t.is_empty());
            let emptied = input.ime.iter().take_while(empty).count();
            if matches!(input.ime.get(emptied), Some(ImeEvent::Commit(_))) {
                input.ime.drain(..=emptied);
            }
        }
        let left = self.on(index, |page| {
            page.by_nobody();
            page.leave_front();
            page.set_hidden(true);
        });
        self.tabs[index].behind = Behind {
            ran_ms: self.clock_ms,
            left: true,
            leaves: true,
            rings: self.session.wake().rings(),
        };
        if left.is_none() {
            self.crash(index, true);
            self.tabs[index].page.set_hidden(true);
        }
    }
}

/// Runs `work`, which runs or draws a page. `None`: it panicked, and what it
/// was changing is not to be used again. (The message went to stderr.)
fn guarded<R>(work: impl FnOnce() -> R) -> Option<R> {
    catch_unwind(AssertUnwindSafe(work)).ok()
}

/// Free a page that may have panicked: what it was in the middle of can
/// panic again.
pub fn discard(page: BrowserState) {
    guarded(move || drop(page));
}

impl BrowserState {
    /// What the tab strip shows of this page: its document's title, else
    /// its host — whichever can be drawn.
    pub(super) fn tab_label(&self) -> TabLabel {
        let title = document_title(&self.parsed_document.borrow());
        let title = title.split_whitespace().take(MAX_TITLE_CHARS);
        let title: String = title.collect::<Vec<_>>().join(" ");
        let title: String = title.chars().take(MAX_TITLE_CHARS).collect();
        let good = |name: &String| !name.is_empty() && !self.undrawable_names.contains(name);
        let title = Some(title).filter(good);
        let title = title.or_else(|| Some(self.tab_host()).filter(good));
        let title = title.unwrap_or_else(|| "New tab".into());
        TabLabel {
            title,
            favicon: self.favicon.clone(),
            mark: TabMark::None,
        }
    }

    fn tab_host(&self) -> String {
        let failed = self.failed_address.as_ref();
        // (An empty tab goes by the page that is on its way.)
        let coming = self.pending_navigation.as_ref().filter(|_| self.blank);
        let address = failed.or(coming.map(|pending| &pending.request.url));
        let address = address.and_then(|address| Url::parse(address).ok());
        let host = self.current_url.as_ref().or(address.as_ref());
        host.map(|url| url.host.clone()).unwrap_or_default()
    }

    /// Take the view this page was last painted from: the largest part of a
    /// closed tab, and one that another thread can free.
    pub fn take_view(&mut self) -> Option<Rc<DocumentView>> {
        self.cached_view.take().map(|cached| cached.view)
    }
}
