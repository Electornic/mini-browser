use super::*;

/// Parse a client error before it reaches the browser.
#[derive(Debug)]
pub(crate) enum ToolError {
    Agent(AgentError),
    InvalidId(String),
    InvalidArguments(&'static str),
    /// The person did the held action themselves and handed back: the
    /// page now, with what they changed.
    TakenOver((String, String)),
    /// The person took the held action over, then chose not to do it.
    NotDone((String, String)),
    /// The person declined to fill in the field handed to them.
    HandoffDeclined,
    /// The engine panicked; the browser was rebuilt, on the same page if
    /// that one opened again.
    Crashed {
        /// The number of the tab it was, if the agent has several.
        tab: Option<u32>,
        reopened: bool,
    },
    /// The same in another tab of the agent's (its number) than the one it
    /// works in: that one is as it was.
    TabCrashed(u32),
    /// Another call is waiting for the person (approval / password).
    Busy(Waiting),
    /// This call waited a while; the question is still on screen.
    StillWaiting(Waiting),
    /// The person paused the agent from the window.
    Paused,
    /// The person is in a tab of their own.
    PersonAway,
    /// Another page came in before the call could run: while the person was
    /// away, or it was still loading. It was not run. The page now.
    PageMoved((String, String)),
    /// An approval card of a page's own is up: no call runs under it.
    PageAsks(String),
    /// The person answered it while this call waited, which was not run. The
    /// page now.
    Asked((String, String)),
}

impl ToolError {
    pub(super) fn code(&self) -> &'static str {
        match self {
            ToolError::Agent(e) => e.code(),
            ToolError::InvalidId(_) => "invalid_id",
            ToolError::InvalidArguments(_) => "invalid_arguments",
            ToolError::TakenOver(_) => "taken_over",
            ToolError::NotDone(_) => "approval_denied",
            ToolError::HandoffDeclined => "handoff_declined",
            ToolError::Crashed { .. } | ToolError::TabCrashed(_) => "engine_crashed",
            ToolError::Busy(Waiting::Approval { .. }) | ToolError::PageAsks(_) => {
                "approval_pending"
            }
            ToolError::Busy(Waiting::Handoff { .. } | Waiting::TakenOver { .. }) => {
                "handoff_pending"
            }
            ToolError::StillWaiting(_) => "still_waiting",
            ToolError::Paused => "paused",
            ToolError::PersonAway => "person_away",
            ToolError::PageMoved(_) | ToolError::Asked(_) => "page_changed",
        }
    }

    fn message(&self) -> String {
        match self {
            ToolError::Agent(e) => e.message(),
            ToolError::InvalidId(raw) => format!("{raw:?} is not an element id."),
            ToolError::InvalidArguments(why) => (*why).to_string(),
            ToolError::TakenOver(_) => {
                "The person watching did this step themselves in the browser window and handed control back. The observation below is the page now; `changed:` says what changed while they had it.".into()
            }
            ToolError::NotDone(_) => {
                "The person watching took this step over, then decided not to do it; it is refused for the rest of this session.".into()
            }
            ToolError::HandoffDeclined => {
                "The person watching declined to fill in that field.".into()
            }
            ToolError::Crashed { reopened, tab } => {
                let how = match reopened {
                    true => "on the same URL",
                    false => "without a page",
                };
                match tab {
                    Some(tab) => format!(
                        "The browser engine crashed on the page of your tab t{tab}, which was restarted {how}. You are in that tab; your others are as they were."
                    ),
                    None => format!("The browser engine crashed and was restarted {how}."),
                }
            }
            ToolError::TabCrashed(tab) => format!(
                "The browser engine crashed on the page of your tab t{tab}, which is gone. The tab you are in is as it was."
            ),
            ToolError::Paused => {
                "The person watching paused the agent from the browser window; nothing was done."
                    .into()
            }
            ToolError::PersonAway => {
                "The person watching is in another tab of the browser window. Your tab waits until they are back in it.".into()
            }
            ToolError::PageMoved(_) => {
                "Nothing was done: your tab is not on the page you last saw, or is on its way to another. The observation below is the page now.".into()
            }
            ToolError::Asked(_) => {
                "Nothing was done: while your call waited, the person was asked about something the page tried by itself. The observation below is the page now.".into()
            }
            ToolError::PageAsks(action) => format!(
                "Nothing was done: the page tried \"{action}\" by itself, and the person is asked about that in the browser window. No call runs until they answer."
            ),
            ToolError::Busy(waiting) | ToolError::StillWaiting(waiting) => {
                let prefix = if matches!(self, ToolError::Busy(_)) {
                    "Another call is waiting for the person: "
                } else {
                    "The person hasn't answered yet: "
                };
                let what = match waiting {
                    Waiting::Approval { action, follow_up } => format!(
                        "{}an approval card for \"{action}\" is shown in the browser window (Approve / Deny / Do it myself).",
                        earlier(*follow_up)
                    ),
                    Waiting::Handoff { id } => format!(
                        "they are typing the password into field {id} in the browser window and press Done when finished."
                    ),
                    Waiting::TakenOver { action, follow_up } => format!(
                        "{}they are doing \"{action}\" themselves in the browser window and hand control back when done.",
                        earlier(*follow_up)
                    ),
                };
                format!("{prefix}{what}")
            }
        }
    }

    fn hint(&self) -> String {
        let hint = match self {
            ToolError::Agent(e) => return e.hint(),
            ToolError::InvalidId(_) => {
                "Element ids look like \"e21\"; copy one from the latest observation."
            }
            ToolError::InvalidArguments(_) => "Check the tool's parameters.",
            ToolError::TakenOver(_) => {
                "Don't repeat the action: the person already did it. Read the observation and continue from the page as it is now."
            }
            ToolError::NotDone(_) => {
                "Do not retry or look for a workaround; report this to the user."
            }
            ToolError::HandoffDeclined => "Ask the user how they want to proceed.",
            ToolError::Crashed { reopened: true, .. } => {
                "Call `observe` to see the reloaded page; form input was lost."
            }
            ToolError::TabCrashed(_) => {
                "Part of what your call was to do may be done: `observe`, and check before you do it again. The page of the other tab may crash the engine again."
            }
            ToolError::Crashed {
                reopened: false,
                tab: Some(_),
            } => {
                "No page is open in it now. The page you asked for may crash the engine again: navigate to a different one, go to another of your tabs (`tabs`), or tell the user."
            }
            ToolError::Crashed {
                reopened: false, ..
            } => {
                "No page is open now. The page you asked for may crash the engine again: navigate to a different one, or tell the user."
            }
            ToolError::Busy(_) => {
                "Repeat the call that is waiting (same tool, same arguments) to keep waiting for the answer, or tell the user what they need to do in the window."
            }
            ToolError::StillWaiting(
                Waiting::Approval {
                    follow_up: true, ..
                }
                | Waiting::TakenOver {
                    follow_up: true, ..
                },
            ) => {
                "Call the same tool with the same arguments again to keep waiting (it won't run again), or tell the user what they need to do in the window."
            }
            ToolError::StillWaiting(_) => {
                "Call the same tool with the same arguments again to keep waiting (nothing was done yet), or tell the user what they need to do in the window."
            }
            ToolError::Paused => {
                "Call the same tool with the same arguments again to wait until they resume (it runs then), or tell the user the browser is paused."
            }
            ToolError::PersonAway => {
                "Call the same tool with the same arguments again to wait until they come back, or tell the user you need the browser window's agent tab and stop."
            }
            ToolError::PageAsks(_) => {
                "Call the same tool with the same arguments again to wait for their answer (you get the page as it is then), or tell the user that the browser window asks them something."
            }
            ToolError::PageMoved(_) | ToolError::Asked(_) => {
                "Read the observation (earlier ids are invalid), then decide what to do."
            }
        };
        hint.to_string()
    }

    fn observation_blocks(&self) -> Option<(String, String)> {
        match self {
            ToolError::Agent(e) => e.observation().map(Observation::to_blocks),
            ToolError::TakenOver(blocks)
            | ToolError::NotDone(blocks)
            | ToolError::PageMoved(blocks)
            | ToolError::Asked(blocks) => Some(blocks.clone()),
            _ => None,
        }
    }
}

impl ToolError {
    // Waiting for the person or the page: repeating the call is the
    // right move, so the repeat warning doesn't apply.
    fn is_waiting(&self) -> bool {
        matches!(
            self.code(),
            "approval_pending"
                | "handoff_pending"
                | "still_waiting"
                | "wait_timeout"
                | "wait_interrupted"
                | "paused"
                | "person_away"
                | "page_changed"
                | "tab_switched"
                | "tab_closed"
        )
    }

    fn person_changed_page(&self) -> bool {
        matches!(self, ToolError::Agent(e) if e.observation().is_some_and(|o| o.changed_by_person))
    }
}

pub(crate) fn error_reply(error: &ToolError, repeat_count: u32) -> Reply {
    let hint = if repeat_count >= REPEAT_LIMIT && !error.is_waiting() {
        STOP_REPEATING.to_string()
    } else {
        error.hint()
    };
    let mut message = error.message();
    if error.person_changed_page() {
        // Errors are read by code first; don't let this hide in the
        // observation block.
        message.push_str(
            " Meanwhile the person changed the page in the window: read the observation below (earlier ids are invalid).",
        );
    }
    Reply::Error(ErrorReport {
        code: error.code().to_string(),
        message,
        hint,
        repeat_count,
        observation: error.observation_blocks(),
        page: match error {
            ToolError::Agent(e) => e.page_content(),
            _ => None,
        },
    })
}

impl From<AgentError> for ToolError {
    fn from(error: AgentError) -> Self {
        ToolError::Agent(error)
    }
}

pub(super) fn parse_id(raw: &str) -> Result<NodeId, ToolError> {
    mb_agent::parse_id(raw).ok_or_else(|| ToolError::InvalidId(raw.to_string()))
}

// A browser-written note at the end of the trusted block (never page text).
// A question after an approval: what came before it did run.
fn earlier(follow_up: bool) -> &'static str {
    if follow_up {
        "they approved an earlier action of this call, and it ran; now "
    } else {
        ""
    }
}

/// The final result of a call in which the person approved something says so:
/// an error would read as if nothing was done, or as if they refused. `sent`:
/// something went out; `outcome`: of the last card (after a crash nobody knows
/// how far what they approved got).
pub(super) fn tell_approval(reply: &mut Reply, sent: bool, outcome: &str) {
    let just_now = outcome == "approved";
    if let Reply::Error(report) = reply
        && report.code != "wait_interrupted"
    {
        if outcome == NOT_SENT && report.code == "approval_denied" {
            report.message = "The person approved this, but it could not be sent any more: the page or window it was for had gone, or was on its way elsewhere.".into();
            report.hint =
                "Nobody refused it. Look at the page now, and ask again if it is still needed."
                    .into();
        }
        if sent {
            report.message.push_str(" Earlier in this call the person approved an action, and it ran: this is about what came after it.");
        }
        if just_now && report.code == "engine_crashed" {
            report.message.push_str(" The person had just approved an action, and it may already have gone out: check before you do it again.");
        }
        return;
    }
    // Instant or after minutes, it was the person.
    let what = match sent && !just_now {
        true => "the person approved an earlier action of this call, and it ran",
        false => "the person approved this action in the window",
    };
    add_note(reply, what);
}

/// `reply` says that the agent's tab `gone` was closed, and by whom if that was
/// the person.
pub(super) fn tells_of_closing(reply: &Reply, gone: &GoneTab) -> bool {
    let tab = format!("t{}", gone.number);
    let what = match gone.by_person {
        true => vec![format!("closed your tab {tab}")],
        false => vec![
            format!("{tab} closed itself"),
            format!("{tab} was closed"),
            format!("{tab} is closed"),
            format!(
                "tab {tab} was refused (by the person or the approval mode, or outside the allowed sites), and that tab is closed"
            ),
        ],
    };
    trusted(reply, |text| {
        what.iter().any(|what| {
            let mut found = text.match_indices(what);
            found.any(|(at, _)| !text[at + what.len()..].starts_with(|c: char| c.is_ascii_digit()))
        })
    })
}

/// `reply` has the trusted `note`.
pub(super) fn tells(reply: &Reply, note: &str) -> bool {
    trusted(reply, |text| text.contains(note))
}

// Whether what `reply` says itself, not the page, `says` that.
fn trusted(reply: &Reply, says: impl Fn(&str) -> bool) -> bool {
    match reply {
        Reply::Observation { browser, .. } => says(browser),
        Reply::Error(report) => {
            let block = report.observation.as_ref();
            says(&report.message) || block.is_some_and(|(browser, _)| says(browser))
        }
        Reply::Screenshot { .. } => false,
    }
}

pub(super) fn add_note(reply: &mut Reply, note: &str) {
    let browser = match reply {
        Reply::Observation { browser, .. } => browser,
        Reply::Error(ErrorReport {
            observation: Some((browser, _)),
            ..
        }) => browser,
        _ => return,
    };
    if !browser.ends_with('\n') {
        browser.push('\n');
    }
    browser.push_str(&format!("note: {note}\n"));
}

pub(crate) fn observation_reply(observation: Observation) -> Reply {
    let (browser, page) = observation.to_blocks();
    Reply::Observation { browser, page }
}

pub(crate) fn execute(browser: &mut AgentBrowser, request: &Request) -> Result<Reply, ToolError> {
    let observation = match request {
        Request::Navigate { url } => browser.navigate(url)?,
        Request::Observe { full, cursor } => browser.observe(&ObserveOptions {
            scope: if *full { Scope::Full } else { Scope::Viewport },
            cursor: *cursor,
            ..ObserveOptions::default()
        }),
        Request::Click { id } => browser.click(parse_id(id)?)?,
        Request::Hover { id } => browser.hover(parse_id(id)?)?,
        Request::Type {
            id,
            text,
            clear,
            submit,
        } => browser.type_text(parse_id(id)?, text, *clear, *submit)?,
        Request::Press { key } => browser.press(key)?,
        Request::Scroll { dy, id } => {
            let target = id.as_deref().map(parse_id).transpose()?;
            browser.scroll_in(*dy as f32, target)?
        }
        Request::Back => browser.back()?,
        Request::Forward => browser.forward()?,
        Request::Screenshot => {
            let shot = browser.screenshot();
            return Ok(Reply::Screenshot {
                png: encode_png(&shot),
                width: shot.width,
                height: shot.height,
                origin: browser
                    .state()
                    .current_url
                    .as_ref()
                    .map(mb_page::state::policy::origin_of),
            });
        }
        Request::WaitFor {
            text,
            id,
            timeout_ms,
        } => {
            let condition = wait_condition(text, id)?;
            browser.wait_for(condition, Duration::from_millis(*timeout_ms))?
        }
        Request::Tabs(action) => match action {
            TabsAction::List => browser.list_tabs(),
            TabsAction::Open { url } => browser.open_tab(url)?,
            TabsAction::Select { tab } => browser.select_tab(*tab)?,
            TabsAction::Close { tab } => browser.close_tab(*tab)?,
        },
    };
    Ok(observation_reply(observation))
}

pub(super) fn wait_condition(
    text: &Option<String>,
    id: &Option<String>,
) -> Result<WaitCondition, ToolError> {
    match (text, id) {
        (Some(text), None) if !text.is_empty() => Ok(WaitCondition::Text(text.clone())),
        (None, Some(id)) => Ok(WaitCondition::Element(parse_id(id)?)),
        _ => Err(ToolError::InvalidArguments(
            "wait_for needs exactly one of `text` or `id`.",
        )),
    }
}

fn encode_png(shot: &Screenshot) -> Vec<u8> {
    encode_rgb_png(&shot.pixels, shot.width, shot.height)
}

/// `0x00RRGGBB` pixels → PNG bytes.
pub fn encode_rgb_png(pixels: &[u32], width: usize, height: usize) -> Vec<u8> {
    use image::ImageEncoder;
    let mut rgb = Vec::with_capacity(pixels.len() * 3);
    for pixel in pixels {
        rgb.push((pixel >> 16) as u8);
        rgb.push((pixel >> 8) as u8);
        rgb.push(*pixel as u8);
    }
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(
            &rgb,
            width as u32,
            height as u32,
            image::ExtendedColorType::Rgb8,
        )
        .expect("encoding an in-memory RGB buffer as PNG can't fail");
    png
}
