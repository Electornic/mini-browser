// Round 6 ⑥ (docs/compat-round6.md D8 P5): mdn's frozen shadow controls
// (`scripts/compat-shadow-mdn.tsv`) — for each, (i) is it in the whole-page
// observation, (ii) does the click reach it (the ②′ `reach`), (iii) does it
// react: clicked on a fresh load of the page, the document changed
// (`Document::revision` moved — a DOM write) or the page navigated.
// Only for the list's host; (iii) reloads the page once per reached
// control, so it runs last.
//
// Round 7 (docs/compat-round7.md D6, 0f): a second list
// (`scripts/compat-shadow-mdn-r7.tsv`) whose "reacts" also counts a text
// field that has focus after the click ([`Reacts::RevisionOrFocus`]) — the
// round-6 list and definition stay as they were.

use std::fmt::Write as _;

use mb_agent::reach::{Reach, ReachContext};
use mb_agent::{AgentBrowser, Observation, ObserveOptions, Scope};
use mb_page::dom::NodeId;

/// The list file, parsed: the host it applies to and its controls.
pub struct ShadowList {
    pub host: String,
    pub controls: Vec<(String, String)>,
}

impl ShadowList {
    pub fn parse(tsv: &str) -> Self {
        let mut list = Self {
            host: String::new(),
            controls: Vec::new(),
        };
        for line in tsv.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let Some((role, name)) = line.split_once('\t') else {
                continue;
            };
            if role == "host" {
                list.host = name.trim().to_string();
            } else {
                list.controls
                    .push((role.trim().to_ascii_lowercase(), name.trim().to_lowercase()));
            }
        }
        list
    }

    pub fn applies_to(&self, url: &str) -> bool {
        !self.host.is_empty()
            && url
                .split_once("://")
                .is_some_and(|(_, rest)| rest.split(['/', '?', '#']).next() == Some(&self.host))
    }
}

/// Each control's element in `whole` (`None` = not observed): role equal,
/// name equal ignoring case and surrounding space, each element once, in
/// document order.
pub fn find_controls(list: &ShadowList, whole: &Observation) -> Vec<Option<NodeId>> {
    let mut used: Vec<NodeId> = Vec::new();
    list.controls
        .iter()
        .map(|(role, name)| {
            let hit = whole.elements.iter().find(|e| {
                e.role.as_str() == role
                    && e.name.trim().to_lowercase() == *name
                    && !used.contains(&e.id)
            })?;
            used.push(hit.id);
            Some(hit.id)
        })
        .collect()
}

/// What (iii) counts as a reaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reacts {
    /// Round 6: a DOM write (`Document::revision` moved) or a navigation.
    Revision,
    /// Round 7: the same, or a text field (`textbox`/`combobox`/
    /// `searchbox`) that holds focus after the click.
    RevisionOrFocus,
}

#[derive(Debug, Default)]
pub struct ShadowControls {
    pub applies: bool,
    pub total: usize,
    pub found: usize,
    pub reached: usize,
    pub reacts: usize,
    pub text: String,
}

/// (i) and (ii) on the page as loaded.
pub fn found_and_reached(
    list: &ShadowList,
    whole: &Observation,
    ctx: &ReachContext,
) -> (Vec<Option<NodeId>>, Vec<bool>) {
    let found = find_controls(list, whole);
    let reached = found
        .iter()
        .map(|id| {
            id.is_some_and(|id| match ctx.classify(id) {
                Reach::Reached => true,
                Reach::Scrollable => ctx.scrollable_reaches(id),
                _ => false,
            })
        })
        .collect();
    (found, reached)
}

/// (iii) for every reached control, each on a fresh load of `url`.
pub fn run(
    browser: &mut AgentBrowser,
    url: &str,
    list: &ShadowList,
    found: &[Option<NodeId>],
    reached: &[bool],
    rule: Reacts,
) -> ShadowControls {
    let mut out = ShadowControls {
        applies: true,
        total: list.controls.len(),
        found: found.iter().filter(|f| f.is_some()).count(),
        reached: reached.iter().filter(|r| **r).count(),
        ..ShadowControls::default()
    };
    let _ = writeln!(
        out.text,
        "{}",
        match rule {
            Reacts::Revision => {
                "# round 6 ⑥ — mdn shadow controls: found / reached / reacts (fresh load per click)"
            }
            Reacts::RevisionOrFocus => {
                "# round 7 ⑥ — mdn shadow controls (r7 list): found / reached / reacts \
                 (fresh load per click; a text field taking focus reacts)"
            }
        }
    );
    for (index, (role, name)) in list.controls.iter().enumerate() {
        let mut reacts = false;
        let mut note = String::new();
        if reached[index] {
            match react(browser, url, list, index, rule) {
                Ok(changed) => reacts = changed,
                Err(error) => note = format!(" ({error})"),
            }
        }
        out.reacts += usize::from(reacts);
        let mark = |b: bool| if b { "yes" } else { "no" };
        let _ = writeln!(
            out.text,
            "{role}\t{name}\tfound {}\treached {}\treacts {}{note}",
            mark(found[index].is_some()),
            mark(reached[index]),
            mark(reacts)
        );
    }
    out
}

fn react(
    browser: &mut AgentBrowser,
    url: &str,
    list: &ShadowList,
    index: usize,
    rule: Reacts,
) -> Result<bool, String> {
    let loaded = browser
        .navigate(url)
        .map_err(|e| format!("reload: {e:?}"))?;
    let _ = loaded;
    // A whole-page observation that issues its ids (4b fix: the snapshot
    // didn't, so a control below the fold — the feedback Yes / No — was
    // refused as stale).
    let whole = browser.observe(&ObserveOptions {
        scope: Scope::Full,
        max_elements: usize::MAX,
        max_text_chars: 100_000,
        cursor: 0,
    });
    let Some(id) = find_controls(list, &whole)[index] else {
        return Err("not found after reload".into());
    };
    let before_url = browser.state().current_url.as_ref().map(|u| u.to_string());
    let before = browser.state().parsed_document.borrow().revision();
    browser.click(id).map_err(|e| format!("click: {e:?}"))?;
    let after_url = browser.state().current_url.as_ref().map(|u| u.to_string());
    let after = browser.state().parsed_document.borrow().revision();
    let text_field = matches!(
        list.controls[index].0.as_str(),
        "textbox" | "combobox" | "searchbox"
    );
    let focused =
        rule == Reacts::RevisionOrFocus && text_field && browser.state().focused_node == Some(id);
    Ok(after != before || after_url != before_url || focused)
}
