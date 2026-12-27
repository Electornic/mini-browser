// What pages of a window say to each other with `postMessage` (docs/tabs.md
// "팝업이 결과를 돌려주는 길"): who hears it, and when. Scripts leave it with
// the table of their windows (`js/windows.rs`), so it arrives whatever becomes
// of the tab that sent it.
//
// It wakes a tab behind: that has its turn then, not at the next second. Two
// pages that answer each other forever have an end in every turn.

use std::time::{Duration, Instant};

use super::{BEHIND_BUDGET, Behind, Tabs, second_after};
use crate::state::{BrowserState, TabOwner};

/// How often a message may go one way in a frame of a window: there and back
/// eight times. The rest waits for the next second.
pub const MESSAGE_HOPS: usize = 16;

/// How far the messages of a window's tabs have come.
#[derive(Default)]
pub(super) struct Told {
    /// How often they went one way since none was left.
    hops: usize,
    /// The window's clock: what is said waits until then.
    rests_until: u64,
}

impl Tabs {
    /// Whether something that a page said is still to be heard.
    pub fn has_messages(&self) -> bool {
        self.session.windows(TabOwner::Person).has_messages() || self.agents_have_messages()
    }

    /// The same among the agent's tabs.
    pub fn agents_have_messages(&self) -> bool {
        self.session.windows(TabOwner::Agent).has_messages()
    }

    /// The agent's tabs that pages in its tabs `from` have told something.
    pub fn agents_told_by(&self, from: &[u32]) -> Vec<u32> {
        let mut told = Vec::new();
        for (sender, hearer) in self.session.windows(TabOwner::Agent).messages_between() {
            let tab = |window| self.with_window(window).map(|index| self.tabs[index].id);
            // (Said, and closed.)
            let gone = self.agent.iter().flat_map(|agent| &agent.gone);
            let gone = gone
                .filter(|tab| tab.window == sender)
                .map(|tab| tab.id)
                .last();
            if tab(sender)
                .or(gone)
                .is_some_and(|sender| from.contains(&sender))
                && let Some(hearer) = tab(hearer)
                && !told.contains(&hearer)
            {
                told.push(hearer);
            }
        }
        told
    }

    /// The agent's tabs hear what they said to each other so far; what they say
    /// to that is for the next call. `running`: the ones that get a frame each
    /// anyway. Whether there was anything. (It may panic, as
    /// [`Self::agent_frame`].)
    pub fn agents_hear(&mut self, size: (usize, usize), running: &[u32]) -> bool {
        self.unseen(|tabs| tabs.hear(TabOwner::Agent, size, running, true))
    }

    /// When [`Self::windows_hear`] has something to do that it left.
    pub(super) fn hears_in(&self) -> Option<Duration> {
        let rests = self.told.rests_until.checked_sub(self.clock_ms)?;
        (rests > 0 && self.has_messages()).then(|| Duration::from_millis(rests))
    }

    /// In a window, after its frame: all of the above, for a while. Whether
    /// another frame is due for it.
    pub(super) fn windows_hear(&mut self, size: (usize, usize)) -> bool {
        if self.clock_ms < self.told.rests_until {
            return false;
        }
        let started = Instant::now();
        let mut heard = false;
        loop {
            if !self.has_messages() {
                self.told.hops = 0;
                return heard;
            }
            if self.told.hops >= MESSAGE_HOPS {
                self.told = Told {
                    hops: 0,
                    rests_until: second_after(self.clock_ms),
                };
                return true;
            }
            if heard && started.elapsed() >= BEHIND_BUDGET {
                return true;
            }
            for owner in [TabOwner::Person, TabOwner::Agent] {
                let front = self.tabs[self.front].id;
                self.unseen(|tabs| tabs.hear(owner, size, &[front], false));
            }
            self.told.hops += 1;
            heard = true;
        }
    }

    /// What was said to `owner`'s tabs so far is heard. The `running` ones only
    /// hear it, and what they do about it is for their next frame; those behind
    /// have their turn. `at_work`: for the agent, whose call ends if its page
    /// panics.
    fn hear(
        &mut self,
        owner: TabOwner,
        size: (usize, usize),
        running: &[u32],
        at_work: bool,
    ) -> bool {
        let messages = self.session.windows(owner).take_messages();
        let any = !messages.is_empty();
        let mut heard: Vec<(u32, Vec<_>)> = Vec::new();
        for message in messages {
            // (One whose tab is not there, or not yet: nobody listens.)
            let Some(index) = self.with_window(message.to) else {
                continue;
            };
            let id = self.tabs[index].id;
            match heard.iter_mut().find(|(tab, _)| *tab == id) {
                Some((_, its)) => its.push(message),
                None => heard.push((id, vec![message])),
            }
        }
        for (id, messages) in heard {
            // (What the one before it heard closed it.)
            let Some(index) = self.place(id) else {
                continue;
            };
            if running.contains(&id) {
                let hear = |page: &mut BrowserState| {
                    page.hear(messages);
                    let gone = !page.windows().is_open(page.window);
                    if gone {
                        // (It gets no frame any more: a form it sends first.)
                        page.tick_behind();
                    }
                    gone
                };
                if at_work {
                    // (The caller serves those.)
                    self.at_work(id, |page, _| hear(page));
                    continue;
                }
                match self.on(index, hear) {
                    Some(false) => {}
                    Some(true) => _ = self.serve(id, size),
                    None => self.crash(index, true),
                }
                continue;
            }
            let rings = self.session.wake().rings();
            let ran = self.on(index, |page| {
                page.hear(messages);
                page.tick_behind();
            });
            self.tabs[index].behind = Behind {
                ran_ms: self.clock_ms,
                rings,
                ..Behind::default()
            };
            let retired = self.tabs[index].page.take_retired_view();
            self.retired.extend(retired);
            if ran.is_none() {
                self.crash(index, true);
            }
            self.serve(id, size);
        }
        self.session.windows(owner).all_heard();
        any
    }
}
