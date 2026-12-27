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
// A window that shows an agent's work has tabs of the agent's (`agent`) and the
// person's beside them (docs/tabs.md "에이전트와 안전"). Without a window the
// agent's are all there are, and the one it uses is the one in front.

mod messages;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::{
    BrowserState, ImeRequest, MovedBy, Session, StartOptions, empty_tab, lifecycle::document_title,
    new_tabs::TabRequest, policy::PolicyEvent, start_state,
};
use crate::{
    chrome::{ChromeExtras, TAB_STRIP_HEIGHT},
    input::{ImeEvent, TabKey, WindowInput},
    net::Url,
    palette, profile,
    render::FrameScene,
    tab_strip::{self, StripPart, TabLabel, TabMark, TabStrip},
    view::DocumentView,
};

pub use messages::MESSAGE_HOPS;

/// The most tabs a person can have open.
pub const MAX_TABS: usize = crate::js::windows::MAX_WINDOWS;
/// The title of the page that takes the place of one that panicked the engine.
pub const CRASHED: &str = "this page crashed";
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
    agent: Option<AgentSide>,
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
    /// What is done to the tabs now is the person's doing.
    persons_doing: bool,
    /// Where the addresses the person gave the agent open that did not come yet.
    handing: Vec<Handing>,
    /// The strip as the person sees it, or made it since.
    strip_seen: StripSeen,
    hovered: Option<StripPart>,
    closed: Vec<BrowserState>,
    /// The views rebuilds behind let go of.
    retired: Vec<Rc<DocumentView>>,
    told: messages::Told,
    /// The window's clock at the last frame.
    clock_ms: u64,
    /// The strip that was last seen to lay out: the window's width and the
    /// titles of the tabs behind.
    checked: (usize, Vec<String>),
}

/// Which tabs are on the strip and which is in front, as the window last drew
/// it, and since when each is so.
#[derive(Default)]
struct StripSeen {
    tabs: Vec<u32>,
    front: u32,
    tabs_since: Option<Instant>,
    front_since: Option<Instant>,
}

impl StripSeen {
    fn draw(&mut self, tabs: Vec<u32>, front: u32) {
        let now = Some(Instant::now());
        if self.tabs != tabs {
            self.tabs_since = now;
        }
        if self.front != front {
            self.front_since = now;
        }
        (self.tabs, self.front) = (tabs, front);
    }
}

/// An address the person gave the agent ([`Tabs::hand_over`]).
struct Handing {
    /// The tab it opened in.
    tab: u32,
    /// The one it came from.
    from: u32,
    /// The agent had none, and got that one for it.
    gave: bool,
}

/// What there is to an agent's tabs. Those are the ones whose page is its
/// (`TabOwner`).
struct AgentSide {
    /// The tab it began in: only the person closes it.
    first: u32,
    /// The one it works in: the one in front, if that is one of its.
    used: u32,
    /// Makes the page of a tab of its.
    new_page: NewPage,
    /// While it has no tab, as the person closed them all: an empty page that
    /// stands in for the one it works in. It becomes its next tab.
    without_tab: Option<BrowserState>,
    /// The tab it got that way, and waits for the person in.
    waits_in: Option<u32>,
    /// The tab in which the person has something to answer.
    asks: Option<u32>,
    /// The page the agent works in, or asks in, panicked the engine: its tab.
    crashed: Option<u32>,
    /// How many tabs it has had.
    count: u32,
    /// How often one of its became the one in use.
    turns: u64,
    /// What the gate said to the pages of the tabs that are closed, and what
    /// was not sent from there as nobody could be asked. (True: it was still to
    /// be asked about.)
    events: Vec<(u32, PolicyEvent)>,
    unasked: Vec<(u32, bool, String)>,
    /// What their pages said by `alert` and `console` that nobody heard yet.
    said: Vec<Said>,
    /// The tabs that are closed.
    gone: Vec<GoneTab>,
    /// The tab whose page is at work for the agent now.
    runs: Option<u32>,
    /// Those of its tabs that a page of its sent somewhere since the last
    /// [`Tabs::serve_agent`].
    sent: Vec<u32>,
    by_person: ByPerson,
    /// The one it would work in if the person had not changed tabs, and when
    /// each was the one in use before they did.
    meant: u32,
    looks: Option<Vec<(u32, u64)>>,
}

/// Why an address of the person's can't go to the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandOver {
    /// Nothing is open in the tab.
    Nothing,
    /// The agent may not go there.
    Outside,
    /// It has as many tabs as it can.
    Full,
}

/// What the person did to the agent's tabs since [`Tabs::forget_by_person`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ByPerson {
    pub closed: bool,
    /// They went from one to another.
    pub changed: bool,
    /// And the agent is in another one now for that.
    pub elsewhere: bool,
    /// They went to another page in one, or opened or closed one from a page.
    pub went: bool,
}

/// What the page of a closed tab said last ([`Tabs::take_gone_said`]).
#[derive(Debug)]
pub struct Said {
    /// The number of the tab.
    pub tab: u32,
    pub dialogs: Vec<crate::js::DialogRecord>,
    pub console: Vec<crate::js::ConsoleMessage>,
}

/// So many closed tabs' words are kept.
const MAX_SAID: usize = 16;

/// A tab of an agent's that is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GoneTab {
    pub id: u32,
    pub number: u32,
    /// Not a script, or the agent.
    pub by_person: bool,
    /// A question was up for its page, and the person had sent what that was
    /// about there themselves.
    pub was_sent: bool,
    /// Which of these it was if not: a call of the agent's.
    pub by_agent: bool,
    /// There was no page in it.
    pub empty: bool,
    /// What its page may have said last is from there.
    window: u32,
}

/// A tab of an agent's, as the agent knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTabInfo {
    pub id: u32,
    /// Counted over its own tabs alone, and never used again.
    pub number: u32,
    pub used: bool,
}

struct Tab {
    id: u32,
    /// The tab it was opened from: the one shown when it closes.
    opener: Option<u32>,
    page: BrowserState,
    behind: Behind,
    /// An agent's tab: which it was of those, and when it last was the one in
    /// use.
    number: u32,
    turn: u64,
    awaits: Option<Awaits>,
}

/// An empty tab of the agent's that pages of its opened, or emptied, for an
/// address to come.
struct Awaits {
    /// The tab of each, and which document it was.
    from: Vec<(u32, u64)>,
    /// The tab is shown once it has the address.
    front: bool,
}

impl Awaits {
    fn also(&mut self, tab: u32, document: u64) {
        self.from.retain(|(id, _)| *id != tab);
        self.from.push((tab, document));
    }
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
            number: 0,
            turn: 0,
            awaits: None,
        }
    }

    /// How long until it may run, and has something to: tabs whose work is
    /// more frequent than that run `next` after they last did.
    fn delay(&self, clock_ms: u64, rings: u64, next: fn(u64) -> u64) -> Option<Duration> {
        let work = if self.behind.left {
            Duration::ZERO
        } else {
            self.page.behind_delay(self.behind.rings != rings)?
        };
        let may = next(self.behind.ran_ms).saturating_sub(clock_ms);
        Some(work.max(Duration::from_millis(may)))
    }
}

/// In a window they run together, as each second begins: it wakes up once.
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
    /// Another tab is in front, and the person did that.
    pub by_person: bool,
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
            persons_doing: false,
            handing: Vec::new(),
            strip_seen: StripSeen::default(),
            hovered: None,
            closed: Vec::new(),
            retired: Vec::new(),
            told: messages::Told::default(),
            clock_ms: 0,
            checked: (0, Vec::new()),
        }
    }

    /// An agent's `page`, and the tabs beside it: the agent's own, and in a
    /// window the person's, which share nothing with those. `new_page` makes a
    /// page of the agent's: for another tab, or one that panicked the engine.
    pub fn beside_agent(
        page: BrowserState,
        system_fonts: bool,
        new_page: impl Fn(&Session) -> BrowserState + 'static,
    ) -> Self {
        let mut tabs = Self::new(page, move |session| empty_tab(session, system_fonts));
        let first = &mut tabs.tabs[0];
        first.page.have_tabs();
        (first.number, first.turn) = (1, 1);
        tabs.agent = Some(AgentSide {
            first: first.id,
            used: first.id,
            new_page: Box::new(new_page),
            without_tab: None,
            waits_in: None,
            asks: None,
            crashed: None,
            count: 1,
            turns: 1,
            events: Vec::new(),
            gone: Vec::new(),
            runs: None,
            sent: Vec::new(),
            by_person: ByPerson::default(),
            meant: first.id,
            looks: None,
            unasked: Vec::new(),
            said: Vec::new(),
        });
        tabs
    }

    fn place(&self, id: u32) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    fn agent_index(&self) -> Option<usize> {
        self.place(self.agent.as_ref()?.used)
    }

    fn is_agents(&self, index: usize) -> bool {
        self.agent.is_some() && self.tabs[index].page.owner == TabOwner::Agent
    }

    fn agents_place(&self, id: u32) -> Option<usize> {
        self.place(id).filter(|index| self.is_agents(*index))
    }

    /// The tab of the agent's that neither it nor a script closes: the one it
    /// began in, or the last there is.
    fn kept(&self) -> Option<usize> {
        let first = self.place(self.agent.as_ref()?.first);
        first.or_else(|| {
            let mut own = (0..self.tabs.len()).filter(|index| self.is_agents(*index));
            own.next().filter(|_| own.next().is_none())
        })
    }

    /// The tab the person can't close: beside an agent, the last in the window.
    /// (The browser is the agent's: it is not closed by the way.)
    fn persons_kept(&self) -> Option<usize> {
        (self.agent.is_some() && self.tabs.len() == 1).then_some(0)
    }

    /// The agent's tabs, in the order it got them.
    pub fn agent_tabs(&self) -> Vec<AgentTabInfo> {
        let used = self.agent_index();
        let own = (0..self.tabs.len()).filter(|index| self.is_agents(*index));
        let mut own: Vec<_> = own
            .map(|index| AgentTabInfo {
                id: self.tabs[index].id,
                number: self.tabs[index].number,
                used: Some(index) == used,
            })
            .collect();
        own.sort_by_key(|tab| tab.number);
        own
    }

    /// The tab the agent works in.
    pub fn used_tab(&self) -> Option<u32> {
        self.agent.as_ref().map(|agent| agent.used)
    }

    /// How many tabs the agent has had: the number of its last one.
    pub fn last_agent_number(&self) -> u32 {
        self.agent.as_ref().map_or(0, |agent| agent.count)
    }

    /// The agent's tabs that are closed.
    pub fn gone_agent_tabs(&self) -> &[GoneTab] {
        self.agent.as_ref().map_or(&[], |agent| &agent.gone)
    }

    /// The agent's tab `id`, if it is closed.
    pub fn gone_agent_tab(&self, id: u32) -> Option<GoneTab> {
        let mut gone = self.gone_agent_tabs().iter();
        gone.find(|gone| gone.id == id).copied()
    }

    /// The page of the agent's tab `id`.
    pub fn agents_page(&self, id: u32) -> Option<&BrowserState> {
        let index = self.agents_place(id)?;
        Some(&self.tabs[index].page)
    }

    pub fn agents_page_mut(&mut self, id: u32) -> Option<&mut BrowserState> {
        let index = self.agents_place(id)?;
        Some(&mut self.tabs[index].page)
    }

    /// The agent goes to its tab `id`: that is in front from now on, unless
    /// the person is in a tab of theirs.
    pub fn use_agent_tab(&mut self, id: u32) {
        let Some(index) = self.agents_place(id) else {
            return;
        };
        if self.agent_in_front() {
            self.unseen(|tabs| tabs.show(index, &mut WindowInput::default()));
        } else {
            self.used_now(index);
        }
    }

    /// `work` may change the tab in front, where no input of the person's is:
    /// what they compose there is not for the next one.
    fn unseen<R>(&mut self, work: impl FnOnce(&mut Self) -> R) -> R {
        let front = self.tabs[self.front].id;
        let composing = self.tabs[self.front].page.is_composing();
        let result = work(self);
        if self.tabs[self.front].id != front {
            self.left_unseen = Some(composing);
        }
        result
    }

    /// Close the agent's tab `id`. False: it stays, as the one it began in
    /// does, and its last.
    pub fn close_agent_tab(&mut self, id: u32) -> bool {
        let index = self.agents_place(id);
        let Some(index) = index.filter(|index| Some(*index) != self.kept()) else {
            return false;
        };
        // (The person stays with it as it goes to another of its own.)
        self.turned_away(index);
        self.unseen(|tabs| tabs.close(index, &mut WindowInput::default(), false));
        let gone = self.agent.iter_mut().flat_map(|agent| &mut agent.gone);
        let mut number = None;
        for gone in gone.filter(|gone| gone.id == id) {
            gone.by_agent = true;
            number = Some(gone.number);
        }
        if let Some(agent) = &mut self.agent {
            // (It is done with that.)
            agent.said.retain(|said| Some(said.tab) != number);
        }
        true
    }

    /// Tab `index`, if it is the agent's, is the one it works in from now on.
    fn used_now(&mut self, index: usize) {
        if !self.is_agents(index) {
            return;
        }
        let site = self.agent().and_then(BrowserState::site_left);
        self.brings_site(index, site);
        let by_person = self.persons_doing;
        if let Some(agent) = &mut self.agent {
            agent.turns += 1;
            let other = agent.used != self.tabs[index].id;
            agent.used = self.tabs[index].id;
            if by_person {
                agent.by_person.changed |= other;
                let turns = || self.tabs.iter().map(|tab| (tab.id, tab.turn)).collect();
                let turns: &mut Vec<_> = agent.looks.get_or_insert_with(turns);
                // (Back where it was, or where they are asked: a look on the
                // way is no use of the others.)
                let back = agent.used == agent.meant;
                if back || agent.asks == Some(agent.used) {
                    for (id, turn) in turns.iter() {
                        let mut tabs = self.tabs.iter_mut();
                        if let Some(tab) = tabs.find(|tab| tab.id == *id) {
                            tab.turn = *turn;
                        }
                    }
                }
                if back {
                    agent.looks = None;
                    return;
                }
            } else {
                agent.meant = agent.used;
                agent.looks = None;
            }
            self.tabs[index].turn = agent.turns;
        }
    }

    /// The agent comes to tab `index` from `site`. Where no page ever loaded it
    /// is that site it leaves by going on (`BrowserState::site_left`): what it
    /// read there it still has.
    fn brings_site(&mut self, index: usize, site: Option<crate::net::Url>) {
        let page = &mut self.tabs[index].page;
        if let Some(site) = site.filter(|_| !page.has_shown()) {
            page.continue_from(site);
        }
    }

    /// Do what the agent's page in tab `id` asked of the tabs in a frame the
    /// agent ran. `size`: the window's. Which of its tabs that sent somewhere.
    pub fn serve_agent(&mut self, id: u32, size: (usize, usize)) -> Vec<u32> {
        let sent = |tabs: &mut Self| {
            let agent = tabs.agent.as_mut();
            agent.map_or_else(Vec::new, |agent| std::mem::take(&mut agent.sent))
        };
        sent(self);
        self.unseen(|tabs| tabs.serve(id, size));
        sent(self)
    }

    /// What the person did to the agent's tabs since the last
    /// [`Self::forget_by_person`].
    pub fn by_person(&self) -> ByPerson {
        self.agent.as_ref().map_or_else(ByPerson::default, |agent| {
            let went = |tab: &Tab| tab.page.by_hand;
            ByPerson {
                elsewhere: agent.used != agent.meant,
                went: agent.by_person.went || self.tabs.iter().any(went),
                ..agent.by_person
            }
        })
    }

    pub fn forget_by_person(&mut self) {
        if let Some(agent) = &mut self.agent {
            agent.by_person = ByPerson::default();
            agent.meant = agent.used;
            agent.looks = None;
        }
        for tab in &mut self.tabs {
            (tab.page.by_hand, tab.page.touched) = (false, false);
        }
    }

    // `work` is something the person does to the tabs.
    fn as_person<R>(&mut self, work: impl FnOnce(&mut Self) -> R) -> R {
        self.persons_doing = true;
        let result = work(self);
        self.persons_doing = false;
        result
    }

    /// A frame of the agent's tab `id` with `input` of the agent's. It may
    /// panic: then [`Self::renew_agent`] is to be called.
    pub fn agent_frame(&mut self, id: u32, (width, height): (usize, usize), input: &WindowInput) {
        self.at_work(id, |page, front| {
            if front && page.is_hidden() {
                page.come_to_front((width, height));
            }
            let _ = page.display_list(width, height, input);
        });
    }

    /// The pages the agent's tabs wait for land once all of them are in: in the
    /// order of the tabs, not of the servers' answers. No other script runs.
    /// Whether one is still on its way. (It may panic, as
    /// [`Self::agent_frame`].)
    pub fn land_agents(&mut self, size: (usize, usize)) -> bool {
        let tabs = self.agent_tabs();
        let is_in = |tabs: &mut Self, id| {
            let page = tabs.agents_page_mut(id);
            page.is_none_or(BrowserState::load_is_in)
        };
        if !tabs.iter().all(|tab| is_in(self, tab.id)) {
            return true;
        }
        for tab in tabs {
            let mut landed = false;
            self.at_work(tab.id, |page, front| match front {
                true => page.land_in_front(size),
                false => landed = page.land_behind(size),
            });
            // (Its turn comes, though what waited for it is in already.)
            if let Some(index) = self.agents_place(tab.id) {
                self.tabs[index].behind.left |= landed;
            }
        }
        let mut agents = self.agent_tabs().into_iter();
        agents.any(|tab| {
            let page = self.agents_page(tab.id);
            page.is_some_and(BrowserState::has_pending_navigation)
        })
    }

    fn at_work<R>(&mut self, id: u32, work: impl FnOnce(&mut BrowserState, bool) -> R) {
        let Some(index) = self.agents_place(id) else {
            // (The page that stands in while it has no tab.)
            if !self.has_agent_tab()
                && let Some(page) = self.agent_mut()
            {
                work(page, false);
            }
            return;
        };
        let runs = |tabs: &mut Self, id| {
            if let Some(agent) = &mut tabs.agent {
                agent.runs = id;
            }
        };
        runs(self, Some(id));
        work(&mut self.tabs[index].page, index == self.front);
        runs(self, None);
    }

    /// For an agent without a window: its tabs that are not among `running`
    /// get their turn, by its own clock. `lands`: also what is in for them by
    /// now, if not [`Self::land_agents`] does that.
    pub fn run_agents_behind(
        &mut self,
        size: (usize, usize),
        clock_ms: u64,
        running: &[u32],
        lands: bool,
    ) {
        self.clock_ms = clock_ms;
        for tab in &mut self.tabs {
            if std::mem::take(&mut tab.behind.leaves) {
                tab.behind.ran_ms = clock_ms;
            }
        }
        let rest = |index: &usize| !running.contains(&self.tabs[*index].id);
        let rest: Vec<usize> = (0..self.tabs.len()).filter(rest).collect();
        // (What the clock reads depends on how long the first page took, so not
        // by its seconds.)
        let next = |ran_ms| ran_ms + BEHIND_MS;
        self.unseen(|tabs| tabs.run_these(rest, size, (None, next), lands));
    }

    /// The gate's decisions about tab `id` of the agent's since the last call,
    /// also if it is closed by now.
    pub fn take_agent_events(&mut self, id: u32) -> Vec<PolicyEvent> {
        let mut events = Vec::new();
        if let Some(agent) = &mut self.agent {
            let all = std::mem::take(&mut agent.events);
            let (its, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|(tab, _)| *tab == id);
            agent.events = rest;
            events.extend(its.into_iter().map(|(_, event)| event));
        }
        if let Some(page) = self.agents_page_mut(id) {
            events.extend(page.take_policy_events());
        }
        events
    }

    /// The same about the agent's tabs that are closed, by their numbers.
    pub fn take_gone_events(&mut self) -> Vec<(u32, PolicyEvent)> {
        let Some(agent) = &mut self.agent else {
            return Vec::new();
        };
        let events = std::mem::take(&mut agent.events).into_iter();
        let gone = &agent.gone;
        let of = |id| gone.iter().find(|tab| tab.id == id).map(|tab| tab.number);
        events
            .filter_map(|(id, event)| Some((of(id)?, event)))
            .collect()
    }

    /// What was not sent from the agent's tabs that are closed, as nobody could
    /// be asked ([`BrowserState::take_unasked`]).
    pub fn take_gone_unasked(&mut self) -> Vec<String> {
        let agent = self.agent.as_mut();
        let all = agent.map_or_else(Vec::new, |agent| std::mem::take(&mut agent.unasked));
        all.into_iter().map(|(.., what)| what).collect()
    }

    /// What the pages of the tabs that are closed said that nobody heard yet.
    pub fn take_gone_said(&mut self) -> Vec<Said> {
        let agent = self.agent.as_mut();
        agent.map_or_else(Vec::new, |agent| std::mem::take(&mut agent.said))
    }

    /// The person was asked about what tab `id` held when it closed.
    pub fn forget_gone_held(&mut self, id: u32) {
        if let Some(agent) = &mut self.agent {
            agent.unasked.retain(|(tab, held, _)| *tab != id || !held);
        }
    }

    /// Forget those decisions, about all the agent's tabs.
    pub fn drop_agent_events(&mut self) {
        if let Some(agent) = &mut self.agent {
            agent.events.clear();
        }
        for tab in &mut self.tabs {
            tab.page.take_policy_events();
        }
    }

    /// The page the agent works in, whichever is in front. An empty one if it
    /// has no tab ([`Self::has_agent_tab`]).
    pub fn agent(&self) -> Option<&BrowserState> {
        match self.agent_index() {
            Some(index) => Some(&self.tabs[index].page),
            None => self.agent.as_ref()?.without_tab.as_ref(),
        }
    }

    pub fn agent_mut(&mut self) -> Option<&mut BrowserState> {
        match self.agent_index() {
            Some(index) => Some(&mut self.tabs[index].page),
            None => self.agent.as_mut()?.without_tab.as_mut(),
        }
    }

    /// Whether the agent has a tab. Not once the person closed them all.
    pub fn has_agent_tab(&self) -> bool {
        (0..self.tabs.len()).any(|index| self.is_agents(index))
    }

    // `site`: the one it was on, which it still has what it read of.
    fn leave_agent_without_tab(&mut self, site: Option<crate::net::Url>) {
        if let Some(agent) = &mut self.agent {
            let mut page = (agent.new_page)(&self.session);
            if let Some(site) = site {
                page.continue_from(site);
            }
            agent.without_tab = Some(page);
        }
    }

    /// The agent, which has no tab, gets an empty one, behind the person's. It
    /// waits for them there: nothing is loaded yet.
    pub fn give_agent_tab(&mut self) {
        let agent = self.agent.as_mut();
        let Some(mut page) = agent.and_then(|agent| agent.without_tab.take()) else {
            return;
        };
        page.have_tabs();
        page.set_hidden(true);
        let id = self.next_id;
        self.add(id, page);
        let index = self.count() - 1;
        // (No tab of the agent's opened it.)
        self.tabs[index].opener = None;
        self.used_now(index);
        if let Some(agent) = &mut self.agent {
            agent.waits_in = Some(id);
        }
    }

    /// The tab the agent got from [`Self::give_agent_tab`], while there is
    /// nothing in it.
    pub fn agent_waits_in(&self) -> Option<u32> {
        let id = self.agent.as_ref()?.waits_in?;
        let empty = self.agents_page(id).is_some_and(BrowserState::is_empty_tab);
        empty.then_some(id)
    }

    /// A tab of the agent's is the one in front.
    pub fn agent_in_front(&self) -> bool {
        self.is_agents(self.front)
    }

    /// A tab of the agent's is the one in front, and its page has been told so: a
    /// frame of it was drawn since.
    pub fn shows_agent(&self) -> bool {
        self.agent_in_front() && !self.front().is_hidden()
    }

    /// Why the address in front can't be given to the agent now. `None`: a tab of
    /// the agent's is in front.
    pub fn may_hand_over(&self) -> Option<Result<(), HandOver>> {
        if self.agent.is_none() || self.agent_in_front() {
            return None;
        }
        let url = self
            .front()
            .address()
            .map(|url| crate::net::Url::parse(&url));
        Some(match url {
            Some(Ok(url)) if !self.session.agent_policy().allows(&url) => Err(HandOver::Outside),
            _ if self.session.windows(TabOwner::Agent).is_full()
                && self.agent_waits_in().is_none() =>
            {
                Err(HandOver::Full)
            }
            Some(Ok(_)) => Ok(()),
            _ => Err(HandOver::Nothing),
        })
    }

    /// The person gives the agent the address of the tab in front (not the tab,
    /// nor anything of its page): it opens in a new one of the agent's, which is
    /// shown and the one it works in from then on. False: it can't be.
    pub fn hand_over(&mut self, size: (usize, usize), input: &mut WindowInput) -> bool {
        let Some(Ok(())) = self.may_hand_over() else {
            return false;
        };
        let url = self
            .front()
            .address()
            .map(|url| crate::net::Url::parse(&url));
        let Some(Ok(url)) = url else {
            return false;
        };
        let (from, before) = (self.tabs[self.front].id, self.next_id);
        let mut handing = std::mem::take(&mut self.handing);
        handing.retain(|one| {
            let page = self.agents_page(one.tab);
            page.is_some_and(|page| !page.has_shown())
        });
        self.handing = handing;
        // (Or only those they gave it a moment ago.)
        let of = |id: u32| self.handing.iter().find(|one| one.tab == id);
        let own = self.agent_tabs();
        let gave = own.iter().all(|tab| of(tab.id).is_some())
            && (own.is_empty() || self.handing.iter().any(|one| one.gave));
        self.give_agent_tab();
        let Some(used) = self.used_tab() else {
            return false;
        };
        let new = if let Some(id) = self.agent_waits_in() {
            // (Its only one, or one it asked for and has not come to use yet.)
            if let Some(page) = self.agents_page_mut(id) {
                page.go_to_handed(url, size);
            }
            self.agents_place(id)
        } else {
            if let Some(page) = self.agents_page_mut(used) {
                page.open_handed_tab(url);
            }
            self.serve(used, size);
            (before..self.next_id).find_map(|id| self.agents_place(id))
        };
        let Some(new) = new else {
            return false;
        };
        // (Nothing of the agent's opened it.)
        self.tabs[new].opener = None;
        let tab = self.tabs[new].id;
        self.handing.push(Handing { tab, from, gave });
        self.as_person(|tabs| tabs.show(new, input));
        true
    }

    /// Show the agent's tab `id`.
    pub fn show_agent(&mut self, id: u32, input: &mut WindowInput) {
        if let Some(index) = self.agents_place(id) {
            self.as_person(|tabs| tabs.show(index, input));
        }
    }

    /// The numbers of the agent's tabs that it was ever in, the one it was in
    /// last at the end.
    pub fn agent_order(&self) -> Vec<u32> {
        let own = self.tabs.iter().enumerate();
        let own = own.filter(|(index, tab)| self.is_agents(*index) && tab.turn > 0);
        let mut own: Vec<_> = own.map(|(_, tab)| (tab.turn, tab.number)).collect();
        own.sort_unstable();
        own.into_iter().map(|(_, number)| number).collect()
    }

    /// Replay: the agent was in its tabs in this order.
    pub fn set_agent_order(&mut self, order: &[u32]) {
        for index in 0..self.tabs.len() {
            if self.is_agents(index) {
                let number = self.tabs[index].number;
                let turn = order.iter().rposition(|one| *one == number);
                self.tabs[index].turn = turn.map_or(0, |turn| turn as u64 + 1);
            }
        }
        if let Some(agent) = &mut self.agent {
            agent.turns = order.len() as u64;
        }
    }

    /// What tab `id` of the agent's was opened from: that one's number, as long
    /// as it is open.
    pub fn agent_opener(&self, id: u32) -> Option<u32> {
        let opener = self.tabs[self.agents_place(id)?].opener?;
        Some(self.tabs[self.agents_place(opener)?].number)
    }

    /// Whether the page there reaches that one by `window.opener`.
    pub fn is_agent_linked(&self, id: u32) -> bool {
        self.linked_windows(id).is_some()
    }

    /// Whether what that said as it loaded was heard by a page before the one
    /// in the other tab. (Of the pages at the addresses the two tabs have: one
    /// may be on its way.)
    pub fn is_agent_unheard(&self, id: u32) -> bool {
        let Some((window, opener)) = self.linked_windows(id) else {
            return false;
        };
        let comes = |window| {
            let index = self.with_window(window);
            index.is_some_and(|index| self.tabs[index].page.has_pending_navigation())
        };
        let windows = self.session.windows(TabOwner::Agent);
        !comes(window) && (comes(opener) || windows.landed_after(opener, window))
    }

    // The windows of tab `id` and of its opener, if that is its.
    fn linked_windows(&self, id: u32) -> Option<(u32, u32)> {
        let page = self.agents_page(id)?;
        let opener = self.tabs[self.agents_place(id)?].opener?;
        let opener = self.agents_page(opener)?.window;
        let linked = page.windows().opener(page.window) == Some(opener);
        linked.then_some((page.window, opener))
    }

    /// Replay: tab `id` of the agent's was opened from `opener`, or none that is
    /// there. `linked`: [`Self::is_agent_linked`].
    pub fn set_agent_opener(&mut self, id: u32, opener: Option<u32>, linked: bool) {
        if let Some(index) = self.agents_place(id) {
            self.tabs[index].opener = opener;
        }
        let opener = opener.filter(|_| linked && !self.is_agent_linked(id));
        let opener = opener.and_then(|opener| self.agents_page(opener));
        if let Some((page, opener)) = self.agents_page(id).zip(opener) {
            page.windows().link(page.window, opener.window);
        }
    }

    /// `window.name` as the page there found it, and as it is now if it was given
    /// one since. (The page at the address the tab has: it may be on its way.)
    pub fn agent_window_names(&self, id: u32) -> (String, Option<String>) {
        let Some(page) = self.agents_page(id) else {
            return Default::default();
        };
        let going = page.address().filter(|_| page.has_pending_navigation());
        let comes = going.and_then(|url| Url::parse(&url).ok());
        let comes = comes.map(|url| super::policy::origin_of(&url));
        page.windows().names(page.window, comes.as_deref())
    }

    /// Replay: that tab of the agent's has that name.
    pub fn name_agent_window(&mut self, id: u32, name: &str) {
        if let Some(page) = self.agents_page(id) {
            page.windows().rename(page.window, name.to_string());
        }
    }

    /// Replay: as its page loads, the next tab of the agent's has that name, is
    /// one a page opened if `popup`, and is linked so to `opener`, or to none.
    /// `unheard`: [`Self::is_agent_unheard`].
    pub fn set_next_agent_window(
        &mut self,
        opener: Option<u32>,
        name: &str,
        popup: bool,
        unheard: bool,
    ) {
        let opener = opener.and_then(|id| self.agents_page(id));
        let opener = opener.map(|page| page.window);
        let windows = self.session.windows(TabOwner::Agent);
        windows.set_next(opener, name, popup, unheard);
    }

    /// Replay: that one is there, or does not come.
    pub fn end_next_agent_window(&mut self) {
        self.session.windows(TabOwner::Agent).end_next();
    }

    /// The numbers of the tabs whose pages may still send the agent's empty tab
    /// `id` somewhere, if it is for that, and whether that comes up then.
    pub fn agent_awaits(&self, id: u32) -> Option<(Vec<u32>, bool)> {
        let tab = &self.tabs[self.agents_place(id)?];
        let empty = tab.page.blank && !tab.page.has_pending_navigation();
        let awaits = tab.awaits.as_ref().filter(|_| empty)?;
        let there = self.still_there(awaits);
        let mut from: Vec<u32> = there.map(|index| self.tabs[index].number).collect();
        from.sort_unstable();
        Some((from, awaits.front))
    }

    // The places of the tabs whose documents `awaits` is for.
    fn still_there(&self, awaits: &Awaits) -> impl Iterator<Item = usize> {
        awaits.from.iter().filter_map(|(id, document)| {
            let index = self.agents_place(*id)?;
            let now = self.tabs[index].page.document_generation();
            (now == *document).then_some(index)
        })
    }

    /// Replay: make that so, for the tabs with the ids `awaits` has.
    pub fn set_agent_awaits(&mut self, id: u32, awaits: Option<(Vec<u32>, bool)>) {
        let awaits = awaits.map(|(from, front)| {
            let from = from.into_iter().filter_map(|id| {
                let page = self.agents_page(id)?;
                Some((id, page.document_generation()))
            });
            Awaits {
                from: from.collect(),
                front,
            }
        });
        if let Some(index) = self.agents_place(id) {
            self.tabs[index].awaits = awaits;
        }
    }

    /// Whether a page opened the agent's tab `id`, so that it may close itself.
    pub fn is_agent_popup(&self, id: u32) -> bool {
        let page = self.agents_page(id);
        page.is_some_and(|page| page.windows().is_by_page(page.window))
    }

    /// Replay: make it one.
    pub fn set_agent_popup(&mut self, id: u32) {
        if let Some(page) = self.agents_page(id) {
            page.windows().set_by_page(page.window);
        }
    }

    /// The agent can have no more tabs.
    pub fn agent_is_full(&self) -> bool {
        self.session.windows(TabOwner::Agent).is_full()
    }

    /// Replay: the person had closed tab `id` of the agent's.
    pub fn close_as_person(&mut self, id: u32) {
        if let Some(index) = self.agents_place(id) {
            let input = &mut WindowInput::default();
            self.as_person(|tabs| tabs.close(index, input, true));
        }
    }

    /// Replay: the agent's next tab has this number, as when it was recorded.
    pub fn number_next_agent_tab(&mut self, number: u32) {
        if let Some(agent) = &mut self.agent {
            agent.count = agent.count.max(number.saturating_sub(1));
        }
    }

    /// The tab of the agent's in which the person has something to answer: the
    /// strip says so.
    pub fn set_agent_asks(&mut self, asks: Option<u32>) {
        if let Some(agent) = &mut self.agent {
            agent.asks = asks;
        }
    }

    /// The tab whose page panicked the engine since the last call, in a frame
    /// of the person's or behind, if the agent works or asks there.
    pub fn take_agent_crash(&mut self) -> Option<u32> {
        self.agent.as_mut()?.crashed.take()
    }

    /// The agent's own work panicked the engine. What is left of that page is
    /// not to be used again: a new one takes its place, on nothing. In another
    /// tab than the one it works in that is an error page, and the answer.
    pub fn renew_agent(&mut self) -> Option<u32> {
        let runs = self.agent.as_mut().and_then(|agent| agent.runs.take());
        let index = self.agent_index()?;
        if let Some(other) = runs.and_then(|id| self.agents_place(id))
            && other != index
        {
            self.crash(other, true);
            return Some(self.tabs[other].id);
        }
        if let Some(agent) = &self.agent {
            let mut page = (agent.new_page)(&self.session);
            page.join_tabs(self.tabs[index].page.window);
            page.set_hidden(index != self.front);
            let mut old = std::mem::replace(&mut self.tabs[index].page, page);
            for request in std::mem::take(&mut old.tab_requests) {
                old.expect(&request, false);
            }
            self.closed.push(old);
        }
        None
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
            kept: self.persons_kept(),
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
            let strip = self.strip();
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
                    ime: page.take_ime_request(),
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
                self.strip_seen.draw(strip.0, strip.1);
                let front = self.tabs[self.front].id;
                if self.serve(front, (width, height)) {
                    shown.next = Some(Duration::ZERO);
                    shown.switched = self.tabs[self.front].id != front;
                    // (The button is down on the page that left.)
                    self.held_elsewhere |= shown.switched && input.left_mouse_held;
                }
                if self.has_one_to_close() {
                    shown.next = Some(Duration::ZERO);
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

    /// Take in the loads the page in front waits for, if they are in, ahead of the
    /// frame that would: the embedder has input for the page there was.
    pub fn land_front(&mut self) {
        let landed = self.on_front(BrowserState::land);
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
        for request in std::mem::take(&mut old.tab_requests) {
            old.expect(&request, false);
        }
        let size = old.script_viewport;
        let waits = !old.progressive_load;
        let asks = (old.can_ask, old.asks_alone, old.asks_only.clone());
        let _quiet = self.session.quiet_for(owner);
        page_log!("[tabs] the engine panicked in a tab; its page is replaced");
        let id = self.tabs[index].id;
        let agent = self.agent.as_mut().filter(|_| owner == TabOwner::Agent);
        let new_page = match agent {
            Some(agent) => {
                if agent.used == id || agent.asks == Some(id) {
                    agent.crashed = Some(id);
                }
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
            (page.can_ask, page.asks_alone, page.asks_only) = asks;
            page.keep_question(&mut self.tabs[index].page);
            page.set_waits(waits);
            page.set_viewport(size.0 as usize, size.1 as usize);
        }
        page.back_stack = back;
        page.forward_stack = forward;
        page.address_input = address;
        page.address_bar_focused = false;
        // (Nobody sent it there. In the tab in use that is an error of its own.)
        if !self.agent.as_ref().is_some_and(|agent| agent.used == id) {
            page.moved_by = MovedBy::Script;
            page.untold = true;
        }
        page.show_error_page(
            CRASHED,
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
        let mark = |tab: &Tab| match agent.filter(|_| tab.page.owner == TabOwner::Agent) {
            Some(agent) if agent.asks == Some(tab.id) => TabMark::Asking,
            Some(_) => TabMark::Agent,
            None => TabMark::None,
        };
        let label = |tab: &Tab| TabLabel {
            mark: mark(tab),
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
        self.let_go_early(input);
        let strip = self.strip();
        // The shortcut came first: a press in this input is the next tab's,
        // a button already down is the last one's.
        let dragging = input.left_mouse_held && !input.left_mouse_pressed;
        self.held_elsewhere |= dragging && left.is_some();
        if let Some(key) = input.tab_key.take() {
            routed.close_window = self.as_person(|tabs| tabs.press_key(key, input));
            self.held_elsewhere |= dragging && self.tabs[self.front].id != shown;
        }
        if !routed.close_window {
            routed.close_window = self.as_person(|tabs| tabs.click(input, window_width));
        }
        routed.by_person = self.tabs[self.front].id != shown;
        // (What they did themselves they know, also before it is drawn.)
        if self.strip() != strip
            && (&self.strip_seen.tabs, self.strip_seen.front) == (&strip.0, strip.1)
        {
            (self.strip_seen.tabs, self.strip_seen.front) = self.strip();
        }
        // (The page that went may have closed others as it did.)
        let closing = self.closing();
        // (But one where a refusal came goes back to being empty.)
        let goes = |index: usize| {
            let away = self.is_turned_away(index);
            !away && closing.contains(&self.tabs[index].page.window)
        };
        if (0..self.tabs.len()).all(goes) {
            routed.close_window = true;
        } else {
            let front = self.tabs[self.front].id;
            self.close_what_scripts_did(None);
            if self.tabs[self.front].id != front {
                // (Typed and pressed in the page that went.)
                input.tab_key = None;
                self.keep_from_pages(input);
            }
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

    fn strip(&self) -> (Vec<u32>, u32) {
        let ids = self.tabs.iter().map(|tab| tab.id).collect();
        (ids, self.tabs[self.front].id)
    }

    /// A press on the strip, or a shortcut, that came before the window showed
    /// the tabs as they are now was meant for others: a call of the agent's
    /// opened or closed some meanwhile, or brought one to the front (whose
    /// `×` is where its icon was).
    fn let_go_early(&mut self, input: &mut WindowInput) {
        let Some(came) = input.came else {
            return;
        };
        let (tabs, front) = self.strip();
        let seen = &self.strip_seen;
        let early = |since: Option<Instant>| since.is_some_and(|since| came < since);
        let other_tabs = seen.tabs != tabs || early(seen.tabs_since);
        let other_front = seen.front != front || early(seen.front_since);
        let on_strip = input
            .mouse_position
            .is_some_and(|(_, y)| y < TAB_STRIP_HEIGHT);
        if input.left_mouse_pressed && on_strip && (other_tabs || other_front) {
            input.left_mouse_pressed = false;
            self.strip_press = None;
            self.held_elsewhere = true;
        }
        let meant = match input.tab_key {
            Some(TabKey::New) => false,
            Some(TabKey::Close) => other_front,
            _ => other_tabs || other_front,
        };
        input.tab_key.take_if(|_| meant);
        // (A tab of the agent's went from under their hands. In one of its own
        // the window looks at what is for the page.)
        if other_front && self.agent.is_some() && !self.is_agents(self.front) {
            self.keep_from_pages(input);
        }
    }

    /// `input` does nothing in the page in front: it was meant for another.
    fn keep_from_pages(&mut self, input: &mut WindowInput) {
        self.held_elsewhere |= input.left_mouse_held;
        *input = WindowInput {
            mouse_position: input.mouse_position,
            left_mouse_held: input.left_mouse_held,
            tab_key: input.tab_key.take(),
            came: input.came,
            ..WindowInput::default()
        };
    }

    /// When a tab behind next has something to do, for a window that calls
    /// [`Self::run_behind`] after this frame.
    pub fn next_behind(&self) -> Option<Duration> {
        let rings = self.session.wake().rings();
        let delays = self.behind().filter_map(|index| {
            let delay = self.tabs[index].delay(self.clock_ms, rings, second_after)?;
            // Now is after this frame; what that leaves is for the next
            // second.
            let next = second_after(self.clock_ms) - self.clock_ms;
            Some(if delay.is_zero() {
                Duration::from_millis(next)
            } else {
                delay
            })
        });
        delays.chain(self.hears_in()).min()
    }

    /// Run the tabs behind that have something to do, and give all of them what
    /// they said to each other. `(width, height)`: the window's size. After a
    /// frame is shown, so that it is not theirs that is waited for. Rings the
    /// wake hook if another frame is due for it.
    pub fn run_behind(&mut self, size: (usize, usize)) {
        let behind = self.behind().collect();
        let ran = self
            .unseen(|tabs| tabs.run_these(behind, size, (Some(BEHIND_BUDGET), second_after), true));
        if self.windows_hear(size) || ran {
            self.session.wake().call();
        }
    }

    /// Give those of the tabs at `order` that have something to do their turn,
    /// within `budget`, `next` after the last. `lands`: also what is in
    /// for them by now (that is for [`Self::land_agents`] without a window).
    /// Whether another frame is due for what they did.
    fn run_these(
        &mut self,
        mut order: Vec<usize>,
        size: (usize, usize),
        (budget, next): (Option<Duration>, fn(u64) -> u64),
        lands: bool,
    ) -> bool {
        let started = Instant::now();
        // Whether what the window was told of this ([`Self::next_behind`],
        // the strip) is out of date.
        let mut again = false;
        let mut ran_tabs = Vec::new();
        // The one that has waited longest first: those left over have their
        // turn before the others' next.
        order.sort_by_key(|index| self.tabs[*index].behind.ran_ms);
        for index in order {
            let rings = self.session.wake().rings();
            let tab = &mut self.tabs[index];
            let due = tab.delay(self.clock_ms, rings, next) == Some(Duration::ZERO);
            let loads = lands && tab.page.has_pending_navigation();
            if !due && !loads {
                continue;
            }
            if budget.is_some_and(|budget| started.elapsed() >= budget) {
                again = true;
                continue;
            }
            let label = tab.page.tab_label();
            let ran = self.on(index, |page| {
                let landed = lands && page.land_behind(size);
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
        for tab in ran_tabs {
            again |= self.serve(tab, size);
        }
        again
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
            StripPart::Close(index) if Some(index) == self.persons_kept() => {
                Some(StripPart::Tab(index))
            }
            part => Some(part),
        }
    }

    /// The tab to show for the number in a folded strip: the agent's, when it
    /// asks something behind, else the next.
    fn next_wanted(&self) -> usize {
        let asks = self.agent.as_ref().and_then(|agent| agent.asks);
        let asking = asks.and_then(|id| self.place(id));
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
            TabKey::Close => return self.close(self.front, input, true),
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
                self.close(index, input, true)
            }
            _ => false,
        }
    }

    /// Open a tab at the right end and show it.
    fn open(&mut self, input: &mut WindowInput) {
        let persons = |tab: &&Tab| tab.page.owner == TabOwner::Person;
        let person = self.tabs.iter().filter(persons).count();
        if person >= MAX_TABS {
            let front = &mut self.tabs[self.front].page;
            front.set_status(format!("{MAX_TABS} tabs are open"), palette::Tone::Stop);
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
        let mut tab = Tab::new(self.next_id, Some(opener), page);
        if let Some(agent) = &mut self.agent
            && tab.page.owner == TabOwner::Agent
        {
            agent.count += 1;
            tab.number = agent.count;
        }
        self.tabs.push(tab);
        self.next_id += 1;
    }

    /// Do what the page of tab `id` asked of the tabs as it ran. Whether it
    /// asked for anything. `size`: the window's.
    fn serve(&mut self, id: u32, size: (usize, usize)) -> bool {
        let closed = self.close_what_scripts_did(Some(size));
        let asked = self.do_what_it_asked(id, size);
        // (One that was opened and closed at once.)
        self.close_what_scripts_did(Some(size)) || closed || asked
    }

    /// Those that were there and a page opened by their name are popups of that
    /// one now. (An empty one may have an address from it, too.)
    fn note_reopened(&mut self) {
        for owner in [TabOwner::Person, TabOwner::Agent] {
            for (window, from) in self.session.windows(owner).take_reopened() {
                let Some((tab, from)) = self.with_window(window).zip(self.with_window(from)) else {
                    continue;
                };
                let id = self.tabs[from].id;
                let document = self.tabs[from].page.document_generation();
                self.tabs[tab].opener = Some(id);
                if let Some(awaits) = &mut self.tabs[tab].awaits {
                    awaits.also(id, document);
                }
            }
        }
    }

    fn do_what_it_asked(&mut self, id: u32, size: (usize, usize)) -> bool {
        let Some(index) = self.place(id) else {
            return false;
        };
        let requests = std::mem::take(&mut self.tabs[index].page.tab_requests);
        let asked = !requests.is_empty();
        self.note_reopened();
        // Only the page in front brings another there: a person typing in one
        // tab stays in it, whatever goes on behind.
        let leads = index == self.front;
        for request in requests {
            // (Going to a tab is no more than that: as by the tab strip.)
            let by_person = matches!(&request, TabRequest::Focus { by_hand: true, .. });
            if let Some(shows) = self.serve_one(id, request, size)
                && leads
            {
                let input = &mut WindowInput::default();
                match by_person {
                    true => self.as_person(|tabs| tabs.show(shows, input)),
                    false => self.show(shows, input),
                }
            }
        }
        asked
    }

    /// Close the tabs whose windows a script closed. For the page that did it
    /// they are gone already, and it may be gone itself by now. Whether there
    /// were any. `size`: the window's, if a page may have asked for something
    /// since the last look.
    fn close_what_scripts_did(&mut self, size: Option<(usize, usize)>) -> bool {
        let mut any = false;
        let mut drained = Vec::new();
        self.note_reopened();
        // (One that got a page in another way awaits none, whatever comes after.)
        let filled = self.tabs.iter_mut().filter(|tab| !tab.page.blank);
        filled.for_each(|tab| tab.awaits = None);
        while let Some(index) = {
            let mut closing = self.closing().into_iter();
            // (Nor under a call of the agent's: this takes the person back to
            // their own tab, which the window does between two. Nor under a
            // question about where that went on to.)
            let now = |index: &usize| {
                let there = size.is_none() && !self.asks_there(*index);
                there || !self.is_turned_away(*index)
            };
            closing.find_map(|window| self.with_window(window).filter(now))
        } {
            any = true;
            // (Nor the one the agent began in.)
            if self.kept() == Some(index) {
                let there = index == self.front;
                let handing = self.turned_away(index);
                match &handing {
                    // (It has none again, as before.)
                    Some(handing) if handing.gave => {
                        self.close(index, &mut WindowInput::default(), true);
                        // (That is not to say they did it.)
                        let gone = self.agent.iter_mut().flat_map(|agent| &mut agent.gone);
                        gone.filter(|gone| gone.id == handing.tab)
                            .for_each(|gone| gone.by_person = false);
                    }
                    _ => self.reopen_window(index),
                }
                if let Some(handing) = handing {
                    self.back_from(&handing, there);
                }
                continue;
            }
            // (It sent a tab somewhere and closes. A form for one that it sent as
            // it heard something had no frame to go in: it has the one, however
            // much its handlers ask for as that goes.)
            let id = self.tabs[index].id;
            if size.is_some() && !drained.contains(&id) {
                drained.push(id);
                let ran = self.on(index, |page| page.drain_activation_queue());
                if ran.is_none() {
                    self.crash(index, true);
                    continue;
                }
            }
            if size.is_some_and(|size| self.do_what_it_asked(id, size)) {
                continue;
            }
            let page = &self.tabs[index].page;
            if page.windows().is_closed_by_hand(page.window)
                && let Some(agent) = &mut self.agent
            {
                agent.by_person.went |= page.owner == TabOwner::Agent;
            }
            // A script doesn't close the window the tabs are in.
            if self.count() == 1 {
                let _quiet = self.session.quiet_for(TabOwner::Person);
                let Some(page) = guarded(|| (self.new_page)(&self.session)) else {
                    break;
                };
                self.add(self.tabs[index].id, page);
            }
            self.close(index, &mut WindowInput::default(), false);
        }
        any
    }

    /// The windows a script closed whose tabs are still there, and the empty
    /// ones that nothing will come for: the page that opened them for an
    /// address to come has gone.
    fn closing(&self) -> Vec<u32> {
        let of = |owner| self.session.windows(owner).closing();
        let mut closing = of(TabOwner::Person);
        closing.extend(of(TabOwner::Agent));
        let left = |tab: &&Tab| {
            let window = tab.page.window;
            let windows = tab.page.windows();
            // (What one page was to send is refused: another may still.)
            let by = windows.left_by(window);
            let others = |awaits| {
                let mut there = self.still_there(awaits);
                there.any(|index| !by.contains(&self.tabs[index].page.window))
            };
            let awaits = tab.awaits.as_ref();
            let waits = awaits.is_some_and(others);
            let gone = awaits.is_some() && tab.page.blank && !tab.page.has_pending_navigation();
            // (Any page may have something for it that waits for a yes.)
            windows.is_idle(window)
                && !waits
                && (!by.is_empty() || gone)
                && !self.tabs.iter().any(|other| other.page.holds_for(window))
        };
        closing.extend(self.tabs.iter().filter(left).map(|tab| tab.page.window));
        closing
    }

    fn is_turned_away(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        tab.page.turned_away && self.handing.iter().any(|one| one.tab == tab.id)
    }

    /// The next [`Self::route`] closes a tab where an address was refused.
    fn has_one_to_close(&self) -> bool {
        let mut away = (0..self.tabs.len()).filter(|index| self.is_turned_away(*index));
        away.any(|index| {
            let window = self.tabs[index].page.window;
            !self.asks_there(index) && self.closing().contains(&window)
        })
    }

    /// The person has something to answer or to do in tab `index`.
    fn asks_there(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        let asks = self.agent.as_ref().and_then(|agent| agent.asks);
        asks == Some(tab.id) || tab.page.held_action().is_some()
    }

    /// A redirect led the address the person gave out of the allowed sites, in
    /// tab `index`. (Once: that is over then.)
    fn turned_away(&mut self, index: usize) -> Option<Handing> {
        let tab = &mut self.tabs[index];
        let away = std::mem::take(&mut tab.page.turned_away);
        let handing = self.handing.iter().position(|one| one.tab == tab.id)?;
        away.then(|| self.handing.swap_remove(handing))
    }

    /// They are told so. From that tab (`there`) they go back to the one the
    /// address came from; in any other they stay.
    fn back_from(&mut self, handing: &Handing, there: bool) {
        if let Some(from) = self.place(handing.from).filter(|_| there) {
            self.as_person(|tabs| tabs.show(from, &mut WindowInput::default()));
        }
        let page = &mut self.tabs[self.front].page;
        page.set_status("the agent may not go there", palette::Tone::Stop);
    }

    /// The window of tab `index` was closed, but the tab stays.
    fn reopen_window(&mut self, index: usize) {
        // (Nothing comes for an empty one from the page that opened it now.)
        self.tabs[index].awaits = None;
        let page = &mut self.tabs[index].page;
        page.windows().remove(page.window);
        page.have_tabs();
        // (The document is the same: others know it by its origin.)
        page.tell_window();
    }

    /// The tab to bring to the front for `request` of tab `id`.
    fn serve_one(&mut self, id: u32, request: TabRequest, size: (usize, usize)) -> Option<usize> {
        match request {
            TabRequest::Open {
                owner,
                window,
                load,
                front,
            } => {
                // (Closed before it was there.)
                if !self.session.windows(owner).is_open(window.id()) {
                    return None;
                }
                let from = &self.tabs[self.place(id)?].page;
                let document = from.document_generation();
                let agent = self.agent.as_ref();
                let agent = agent.filter(|_| owner == TabOwner::Agent);
                // An agent goes there once there is something to see. Until then
                // the page that will say what runs on as the one in front.
                let awaits = agent.filter(|_| load.is_none());
                let awaits = awaits.map(|_| Awaits {
                    from: vec![(id, document)],
                    front,
                });
                let front = front && awaits.is_none();
                let _quiet = self.session.quiet_for(owner);
                let page = guarded(|| {
                    let new_page = agent.map_or(&self.new_page, |agent| &agent.new_page);
                    let mut page = new_page(&self.session);
                    page.set_hidden(true);
                    if agent.is_some() {
                        page.come_from(from, size);
                    }
                    page.start_blank();
                    // (Kept only by a page that is there.)
                    page.join_tabs(window.keep());
                    if let Some(load) = load {
                        page.go_for_another(load, size);
                    }
                    page
                })?;
                let sent = page.has_pending_navigation();
                self.add(id, page);
                let place = self.count() - 1;
                if sent {
                    self.note_sent(place);
                }
                self.tabs[place].awaits = awaits;
                front.then_some(place)
            }
            TabRequest::Go {
                window,
                load,
                front,
                by_hand,
            } => {
                let to = self.with_window(window)?;
                self.tabs[to].behind.left = true;
                let blank = self.tabs[to].page.blank;
                let empties = load.is_none();
                // (Not what a page it has got in another way took the place of.)
                let awaited = self.tabs[to].awaits.take().filter(|_| blank);
                let front = front || awaited.as_ref().is_some_and(|awaited| awaited.front);
                self.note_sent(to);
                let went = self.on(to, |page| match load {
                    Some(load) => page.go_for_another(load, size),
                    None => page.go_blank(match by_hand {
                        true => MovedBy::Person,
                        false => MovedBy::Script,
                    }),
                });
                if went.is_none() {
                    self.crash(to, true);
                } else if empties && self.is_agents(to) && self.tabs[to].id != id {
                    // Like one opened empty.
                    let document = self.agents_page(id)?.document_generation();
                    let from = awaited.map_or_else(Vec::new, |awaited| awaited.from);
                    let mut awaits = Awaits { from, front };
                    awaits.also(id, document);
                    self.tabs[to].awaits = Some(awaits);
                    return None;
                } else if let Some(mut awaits) = awaited.filter(|_| !empties) {
                    // (If this is refused.)
                    awaits.from.retain(|(tab, _)| *tab != id);
                    let more = Some(awaits).filter(|awaits| !awaits.from.is_empty());
                    self.tabs[to].awaits = more;
                }
                front.then_some(to)
            }
            TabRequest::Take(window) => {
                let to = self.with_window(window)?;
                let document = self.agents_page(id)?.document_generation();
                let own = self.is_agents(to) && self.tabs[to].id != id;
                let tab = &mut self.tabs[to];
                if own && tab.page.blank && !tab.page.has_pending_navigation() {
                    let awaits = tab.awaits.get_or_insert_with(|| Awaits {
                        from: Vec::new(),
                        front: false,
                    });
                    awaits.also(id, document);
                }
                None
            }
            TabRequest::Focus { window, .. } => {
                let to = self.with_window(window)?;
                let tab = &mut self.tabs[to];
                if let Some(awaits) = tab.awaits.as_mut().filter(|_| tab.page.blank) {
                    // (Once there is something to see.)
                    awaits.front = true;
                    return None;
                }
                Some(to)
            }
        }
    }

    fn note_sent(&mut self, index: usize) {
        let id = self.tabs[index].id;
        if self.is_agents(index)
            && let Some(agent) = &mut self.agent
        {
            agent.sent.push(id);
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
        self.used_now(index);
    }

    /// Close tab `index`. The last one stays and the answer is true: it is
    /// the window that closes. `by_person`: they did it, no script.
    fn close(&mut self, index: usize, input: &mut WindowInput, by_person: bool) -> bool {
        let kept = match by_person {
            true => self.persons_kept(),
            false => self.kept(),
        };
        if kept == Some(index) {
            let page = &mut self.tabs[index].page;
            page.set_status("the last tab stays open", palette::Tone::Muted);
            return false;
        }
        if self.count() == 1 {
            return true;
        }
        let turned_away = self.turned_away(index).filter(|_| !by_person);
        let there = index == self.front;
        if there {
            self.leave_front(input);
        }
        let front = self.tabs[self.front].id;
        let agents = self.is_agents(index);
        let was_used = self.agent_index() == Some(index);
        let mut closed = self.tabs.remove(index);
        // (Nothing it asked for comes any more.)
        for request in std::mem::take(&mut closed.page.tab_requests) {
            closed.page.expect(&request, false);
        }
        closed.page.windows().remove(closed.page.window);
        let next = match agents {
            true => self.agents_after(index, &closed),
            // The tab it was opened from, else the one to its right, else to
            // its left.
            false => {
                let opener = closed.opener.and_then(|id| self.place(id));
                opener.unwrap_or(index.min(self.tabs.len() - 1))
            }
        };
        self.front = self.place(front).unwrap_or(next);
        if let Some(agent) = &mut self.agent {
            let events = closed.page.take_policy_events().into_iter();
            agent.events.extend(events.map(|event| (closed.id, event)));
            let not_sent = closed.page.take_unasked().into_iter();
            let not_sent = not_sent.map(|what| (closed.id, false, what));
            agent.unasked.extend(not_sent.filter(|_| agents));
            let was_sent = closed.page.held_was_sent();
            // (Then what the page after the one with the card held.)
            for asked in [true, false] {
                closed.page.drop_held();
                let held = closed.page.take_unasked().into_iter();
                let held = held.map(|what| (closed.id, asked, what));
                agent.unasked.extend(held.filter(|_| agents));
            }
            agent.by_person.went |= closed.page.by_hand;
            agent.asks.take_if(|id| *id == closed.id);
            if agents {
                let said = Said {
                    tab: closed.number,
                    dialogs: closed.page.js.take_dialogs(),
                    console: closed.page.js.take_console_messages(),
                };
                if !said.dialogs.is_empty() || !said.console.is_empty() {
                    let over = (agent.said.len() + 1).saturating_sub(MAX_SAID);
                    agent.said.drain(..over);
                    agent.said.push(said);
                }
                agent.by_person.closed |= by_person;
                agent.gone.push(GoneTab {
                    id: closed.id,
                    number: closed.number,
                    by_person,
                    was_sent,
                    by_agent: false,
                    empty: closed.page.is_empty_tab(),
                    window: closed.page.window,
                });
            }
        }
        if front == closed.id || self.agent_index().is_none() {
            self.used_now(next);
        }
        if was_used && self.is_agents(next) {
            self.brings_site(next, closed.page.site_left());
        }
        if agents && !self.has_agent_tab() {
            self.leave_agent_without_tab(closed.page.site_left());
        }
        if let Some(handing) = turned_away {
            self.back_from(&handing, there);
        }
        self.closed.push(closed.page);
        false
    }

    /// The agent's tab to go on in once `closed`, of its, is gone from `index`:
    /// the one it was opened from, else the one used last, else to the right,
    /// else to the left.
    fn agents_after(&self, index: usize, closed: &Tab) -> usize {
        let opener = closed.opener.and_then(|id| self.agents_place(id));
        let own = || (0..self.tabs.len()).filter(|index| self.is_agents(*index));
        let used = || {
            let used = own().filter(|index| self.tabs[*index].turn > 0);
            used.max_by_key(|index| self.tabs[*index].turn)
        };
        opener
            .or_else(used)
            .or_else(|| own().find(|own| *own >= index))
            .or_else(|| own().next_back())
            // (Its last one: the person's.)
            .unwrap_or(index.min(self.tabs.len() - 1))
    }

    /// The front page is about to go behind.
    fn leave_front(&mut self, input: &mut WindowInput) {
        let index = self.front;
        let page = &mut self.tabs[index].page;
        page.drop_late_typing(input);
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
