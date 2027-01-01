// The agent's browser in a window a person watches (docs/tabs.md "에이전트와
// 안전"): the agent's tabs are there, and beside them any the person opened. The
// agent is never told of those, and nothing of them is in what it gets. All
// that shows is that it has to wait while the person looks at one
// ([`AgentBrowser::shows_agent`]).
//
// Without a window (`mb-mcp` over stdio, tests, a replay) there are only the
// agent's tabs, and the one it works in is always in front.

use std::ops::{Deref, DerefMut};
use std::rc::Rc;
use std::time::Duration;

use mb_page::chrome::{CHROME_HEIGHT, ChromeExtras};
use mb_page::input::WindowInput;
use mb_page::js::{FixedClock, JsOptions};
use mb_page::net::Url;
use mb_page::render::{DisplayCommand, FrameScene};
use mb_page::state::policy::AgentPolicy;
use mb_page::state::{BrowserState, HandOver, Routed, Session, Shown, Tabs, agent_tab, discard};
use mb_page::view::DocumentView;

use crate::browser::{AgentBrowser, AgentConfig, TabCrash};

/// The tabs, as the agent has them: the page in its own.
pub(crate) struct AgentTabs(pub(crate) Tabs);

impl AgentTabs {
    pub(crate) fn new(config: &AgentConfig, clock: Option<FixedClock>) -> Self {
        let session = Session::default();
        *session.agent_policy() = AgentPolicy::new(config.approve, config.allow_origins.clone());
        let first = agent_page(config, clock.clone(), &session);
        let config = config.clone();
        let fonts = config.system_fonts;
        Self(Tabs::beside_agent(first, fonts, move |session| {
            agent_page(&config, clock.clone(), session)
        }))
    }

    /// The tab the agent works in, or did before the person closed them all.
    pub(crate) fn used(&self) -> u32 {
        self.0.used_tab().expect(STAYS)
    }
}

const STAYS: &str = "the agent has a page, if only an empty one";

impl Deref for AgentTabs {
    type Target = BrowserState;

    fn deref(&self) -> &BrowserState {
        self.0.agent().expect(STAYS)
    }
}

impl DerefMut for AgentTabs {
    fn deref_mut(&mut self) -> &mut BrowserState {
        self.0.agent_mut().expect(STAYS)
    }
}

fn agent_page(config: &AgentConfig, clock: Option<FixedClock>, session: &Session) -> BrowserState {
    let mut page = agent_tab(session);
    page.set_system_fonts(config.system_fonts);
    // Scripts of the first page already see the agent's page area.
    page.set_viewport(config.viewport_width, config.viewport_height);
    page.set_js_options(JsOptions {
        fixed_clock: clock,
        random_seed: Some(config.seed),
    });
    page
}

/// One frame of the window ([`AgentBrowser::window_frame`]).
pub struct WindowFrame {
    /// The page in front, with the browser chrome.
    pub commands: Vec<DisplayCommand>,
    pub shown: Shown,
}

impl AgentBrowser {
    /// From here on this browser is in a window, driven by
    /// [`Self::route`] and [`Self::window_frame`]. The person can open tabs
    /// of their own, and nothing those pages write goes to stderr (an agent
    /// may read it). The window is never held up by what the agent's page is
    /// waiting for, unless a call of the agent's runs.
    pub fn open_window(&mut self) {
        self.windowed = true;
        self.state.0.session().keep_private();
        self.forget_told();
    }

    /// A tab of the agent's is in front, as its page knows. Else the person is in
    /// one of theirs: no call of the agent's is to run.
    pub fn shows_agent(&self) -> bool {
        self.state.0.shows_agent()
    }

    /// How many tabs the window has, the person's too: not for the agent.
    pub fn all_tabs(&self) -> usize {
        self.state.0.count()
    }

    /// A tab of the agent's is the one the window shows.
    pub fn has_front(&self) -> bool {
        self.state.0.agent_in_front()
    }

    /// The person does a step for the agent on its page: links they open in a
    /// new tab stay in it, for the agent to have what comes of it.
    pub fn set_person_has_step(&mut self, step: bool) {
        self.state.0.session().set_person_tabs(!step);
    }

    /// The person has something to answer: the strip marks the tab in which.
    pub fn set_asks_person(&mut self, asks: bool) {
        let tab = self.question_tab().unwrap_or(self.tab);
        self.state.0.set_agent_asks(asks.then_some(tab));
    }

    /// What the window adds to the chrome of the page in front.
    pub fn set_extras(&mut self, extras: ChromeExtras) {
        self.state.0.set_extras(extras);
    }

    /// Do what the person's input asks of the tabs, and take it out of
    /// `input`.
    pub fn route(&mut self, input: &mut WindowInput) -> Routed {
        let routed = self.state.0.route(input, self.config.viewport_width);
        self.follow();
        routed
    }

    /// A frame of the tab in front, with the person's input ([`Self::route`]
    /// had it first). `clock_ms`: the window's.
    pub fn window_frame(&mut self, input: &WindowInput, clock_ms: u64) -> WindowFrame {
        self.caught_up = false;
        let input = if self.state.0.agent_in_front() {
            self.with_pointer(input)
        } else {
            // (They come back to the agent's page with theirs.)
            self.pointer = input.mouse_position;
            self.person_pointer = input.mouse_position;
            input.clone()
        };
        let mut commands = Vec::new();
        let size = self.window_size();
        let shown = self.state.0.frame(size, clock_ms, &input, &mut |scene| {
            commands = scene.clone().into_commands();
        });
        self.follow();
        WindowFrame { commands, shown }
    }

    /// What the page in front waits for lands now, if it is in, and not in the
    /// next frame.
    pub fn land_front(&mut self) {
        self.state.0.land_front();
    }

    /// Whether the person can give the agent the address in front
    /// (`Tabs::may_hand_over`).
    pub fn may_hand_over(&self) -> Option<Result<(), HandOver>> {
        self.state.0.may_hand_over()
    }

    /// They do: it opens in a new tab of the agent's, which comes to the front.
    pub fn hand_over(&mut self, input: &mut WindowInput) -> bool {
        let size = self.window_size();
        let done = self.state.0.hand_over(size, input);
        self.follow();
        done
    }

    /// The status text of the page in front: for where the chrome has no room
    /// for it.
    pub fn front_status(&self) -> &str {
        &self.state.0.front().status_text
    }

    /// The person goes to the tab the agent works in, or asks them something
    /// in. (`input`: what they did besides, as for [`Self::route`].)
    pub fn show_agent_tab(&mut self, input: &mut WindowInput) {
        let tab = self.question_tab().unwrap_or(self.tab);
        self.state.0.show_agent(tab, input);
        self.follow();
    }

    /// The tab in front is the one the question is about.
    pub fn shows_question(&self) -> bool {
        self.shows_agent() && self.question_tab().is_none_or(|tab| tab == self.tab)
    }

    /// Whether `draw`, of what the last frame made, gets through without a
    /// panic.
    pub fn draws(&self, draw: impl FnOnce()) -> bool {
        self.state.0.draws(draw)
    }

    /// The window drew what the last frame made and that panicked the engine:
    /// whatever page or title it was gives way. `draw`: as the window does.
    pub fn drawing_failed(&mut self, draw: &mut dyn FnMut(&FrameScene)) {
        self.state
            .0
            .drawing_failed(self.config.viewport_width, draw);
    }

    /// Whether the engine panicked in the agent's page since the last call
    /// though no call of the agent's ran it: an error page is there now.
    pub fn take_crash(&mut self) -> Option<TabCrash> {
        let tab = self.state.0.take_agent_crash()?;
        // (A page's own card tells by itself what became of it: `question_gone`.)
        let step = self.step_tab();
        let asks = self.pending_approval.as_ref().map(|pending| pending.tab);
        if asks.or(step).unwrap_or(self.tab) != tab {
            // (That goes on in its own tab, or the agent does in its.)
            self.reported.remove(&tab);
            return Some(TabCrash {
                tab,
                ends_question: false,
                was_sent: false,
            });
        }
        let was_sent = self.pending_approval.is_some() && self.question_was_sent();
        self.drop_question();
        self.forget_page();
        self.reported.remove(&tab);
        Some(TabCrash {
            tab,
            ends_question: true,
            was_sent,
        })
    }

    /// After the frame is shown: the tabs behind get their turn.
    pub fn run_behind(&mut self) {
        self.caught_up = false;
        let size = self.window_size();
        self.state.0.run_behind(size);
        self.follow();
    }

    /// When a tab behind has something to do.
    pub fn next_behind(&self) -> Option<Duration> {
        self.state.0.next_behind()
    }

    /// The pages of closed tabs, and views no longer shown: to be freed once
    /// the frame is on screen (a page with `mb_page::state::discard`).
    pub fn take_closed(&mut self) -> (Vec<BrowserState>, Vec<Rc<DocumentView>>) {
        (self.state.0.take_closed(), self.state.0.take_retired())
    }

    /// The engine panicked on the agent's page in a call of the agent's: a new
    /// one takes its place, come from `site`, and nothing of the old is left.
    /// The person's tabs stay as they are. The number of the tab, if it was
    /// another one than the agent works in: then only that one is new, with an
    /// error page.
    pub fn restart(&mut self, site: Option<Url>) -> Option<u32> {
        self.end_running();
        let other = self.state.0.renew_agent();
        self.state.0.take_agent_crash();
        self.drop_question();
        self.follow();
        if let Some(other) = other {
            self.reported.remove(&other);
            self.forget_told();
            return self.number_of(other);
        }
        self.forget_page();
        self.set_approve_mode(self.config.approve);
        self.set_allow_origins(self.config.allow_origins.clone());
        self.set_viewport(self.config.viewport_width, self.config.viewport_height);
        self.forget_told();
        if let Some(site) = site {
            self.state.continue_from(site);
        }
        self.settle();
        if !self.windowed {
            // (No frame comes after which to free them.)
            self.take_closed().0.into_iter().for_each(discard);
        }
        None
    }

    pub(crate) fn window_size(&self) -> (usize, usize) {
        let height = self.config.viewport_height + CHROME_HEIGHT as usize;
        (self.config.viewport_width, height)
    }
}
