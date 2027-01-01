// `mb-mcp --window`: the observation window (docs/concept.md G3).
//
// winit must own the main thread (macOS), so here the browser lives inside
// the window loop instead of `worker::run`. Each frame:
//   1. run every agent job that arrived (the MCP thread wakes the loop
//      after queueing one),
//   2. render the page for the person at the window (their input is
//      ordinary human input — the policy gate never judges it),
//   3. paint the overlay (id badges, target outline), the agent panel and
//      the ⋮ menu when open.
// The ⋮ menu and the panel are where the person runs the agent — pause /
// resume, approval mode, recording the session. They are window input
// only: no MCP tool reaches them (docs/concept.md "⋮ 메뉴"). The menu also
// opens "What the agent sees", a read-only viewer of the observation text
// (nothing in it goes to the agent).
// When the window closes, remaining and future tool calls get
// `browser_closed`. When the MCP client goes away, the process exits.
// The person has tabs of their own beside the agent's (docs/tabs.md): while
// one of those is in front, the agent's calls wait and nothing of the agent's
// is painted over it.
// With `--http` (G3b) the person owns the process instead: clients come
// and go, and closing the window ends it.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use mb_page::chrome::{CHROME_HEIGHT, ChromeExtras, menu_button_rect};
use mb_page::input::{ImeEvent, WindowInput};
use mb_page::layout::Rect;
use mb_page::palette;
use mb_page::render::{DisplayCommand, rasterize, scale_display_list};
use mb_page::state::{HandOver, Routed, Shown, discard};
use mb_shell::window::NextFrame;

use crate::cli::Options;
use crate::overlay;
use crate::worker::{self, Job, Worker};

/// How long after a question's card is gone presses where it was are held
/// back.
const CARD_GHOST: Duration = Duration::from_secs(1);
/// How often a frame that panicked the engine is drawn anew.
const DRAW_TRIES: usize = 4;

/// Where the MCP thread finds the wake hook once the window exists.
pub type WakeSlot = Arc<OnceLock<Arc<dyn Fn() + Send + Sync>>>;

pub fn run(options: Options, jobs: Receiver<Job>, wake_slot: WakeSlot) {
    let (width, height) = (
        overlay::window_width_for(options.agent.viewport_width),
        options.agent.viewport_height + CHROME_HEIGHT as usize,
    );
    // What a page of the person's writes, or panics with, is not for the agent
    // that may read our stderr.
    mb_page::page_log::hush_panics();
    let shared = Rc::new(RefCell::new(Worker::in_window(options)));
    let worker = shared.borrow();
    let mut wake_registered = false;
    let mut client_gone = false;
    // Card buttons painted last frame, for hit-testing this frame's click.
    let mut buttons: Vec<overlay::Button> = Vec::new();
    // The ⋮ menu: open or not, and its items / bounds as painted last frame.
    let mut menu_open = false;
    let mut menu: Option<(Vec<overlay::Button>, Rect)> = None;
    let mut copied = false;
    let mut record_failed = false;
    // "What the agent sees", while open.
    let mut viewer: Option<Viewer> = None;
    // "Allowed sites", while open.
    let mut sites: Option<Sites> = None;
    // Appearance (⋮ menu, `--theme`): System follows the OS each frame.
    let mut theme = worker.options().theme;
    // Narrow window: the sheet, and where the panel was painted.
    let mut sheet = SheetState::default();
    let mut owned: Vec<Rect> = Vec::new();
    // Where the buttons of a question are, or were and since when not.
    let mut card: Option<Rect> = None;
    let mut gone_card: Option<(Rect, Instant)> = None;
    // The buttons there were before those, and until when.
    let mut before: Option<(Vec<overlay::Button>, Instant)> = None;
    // The person at the agent's page (`Person`).
    let mut person = Person::default();
    // The parked-call deadline a wake-up is already scheduled for.
    let mut wake_scheduled: Option<std::time::Instant> = None;
    // The next REC-clock second a wake-up is scheduled for.
    let mut tick_scheduled: Option<std::time::Instant> = None;
    let attached = worker.options().attach.is_some();
    drop(worker);

    // Escape closes the viewer / menu; it must not close the agent's browser.
    let result = mb_shell::window::run_tabs(
        "mini-browser — agent view",
        width,
        height,
        // (The agent may read stderr.)
        false,
        |frame, input, wake| {
            let mut worker = shared.borrow_mut();
            let (window_width, window_height) = (frame.width, frame.height);
            // `mb_shell` set the OS theme for this frame; a pinned choice
            // overrides it. Everything painted below reads it.
            palette::set_theme(theme.resolve(frame.system_dark));
            if !wake_registered {
                let hook = wake.as_arc();
                let _ = wake_slot.set(hook.clone());
                worker.browser().state_mut().set_navigation_wake(hook);
                wake_registered = true;
            }
            // Agent actions lay out against the same page area the person
            // sees (compose() sets it again before painting).
            let (page_width, _) = overlay::layout(window_width);
            let page_height = window_height.saturating_sub(CHROME_HEIGHT as usize);
            worker.browser().set_viewport(page_width, page_height);

            // 1. The person's answer to a question card, if they clicked one.
            //    Clicks in the panel never reach the page.
            let mut page_input = input.clone();
            // "What the agent sees" is modal: while it is open nothing
            // reaches the page, the panel or the menu.
            if let Some(open) = &mut viewer {
                let routed = route_viewer_input(open.painted.as_ref(), input);
                open.scroll = open.scroll.saturating_add_signed(routed.scroll);
                match routed.click {
                    ViewerClick::None | ViewerClick::Swallow => {}
                    ViewerClick::Close => viewer = None,
                    ViewerClick::Act(action) => match action {
                        overlay::WindowAction::Scope(scope) if scope != open.scope => {
                            open.scope = scope;
                            open.scroll = 0;
                            open.copied = false;
                        }
                        overlay::WindowAction::CopyAgentView => {
                            open.copied = open
                                .shown
                                .as_ref()
                                .is_some_and(|(b, p)| copy_to_clipboard(&format!("{b}\n{p}")));
                        }
                        overlay::WindowAction::CloseAgentView => viewer = None,
                        _ => {}
                    },
                }
                page_input = WindowInput::default();
            }
            // "Allowed sites" is modal too, and its field takes every
            // keystroke: none of them reaches the page or the address bar.
            if let Some(open) = &mut sites {
                match route_sites_input(open, worker.allow_origins(), input) {
                    SitesOutcome::Nothing => {}
                    SitesOutcome::Close => sites = None,
                    SitesOutcome::Set(origins) => set_sites(&mut worker, origins),
                }
                page_input = WindowInput::default();
            }
            let modal = viewer.is_some() || sites.is_some();
            // The ⋮ menu takes clicks first: the button toggles it; while
            // it is open, a click picks an item or closes it, and never
            // reaches the page (or the panel) below.
            let routed = if modal {
                RoutedInput {
                    click: MenuClick::None,
                    over_menu: false,
                }
            } else {
                route_menu_input(menu_open, menu.as_ref(), page_width as f32, input)
            };
            let consumed = modal || routed.click != MenuClick::None;
            let mut handed = false;
            match routed.click {
                MenuClick::None | MenuClick::Swallow => {}
                MenuClick::Toggle => menu_open = !menu_open,
                MenuClick::Close | MenuClick::Escape => menu_open = false,
                MenuClick::Pick(overlay::PanelAction::Control(overlay::Control::HandOver)) => {
                    menu_open = false;
                    // (Not under a card: `may_hand_over`.)
                    handed =
                        worker.waiting().is_none() && worker.browser().hand_over(&mut page_input);
                }
                MenuClick::Pick(overlay::PanelAction::Control(control)) => {
                    let ok = apply(&mut worker, control);
                    record_failed = matches!(control, overlay::Control::StartRecording) && !ok;
                    // The mode switch stays open to show the new
                    // selection (and a failed Record, its error); pause /
                    // resume / record are commands.
                    menu_open = matches!(control, overlay::Control::Approve(_)) || record_failed;
                }
                MenuClick::Pick(overlay::PanelAction::Window(
                    overlay::WindowAction::ShowAgentView,
                )) => {
                    menu_open = false;
                    viewer = Some(Viewer::default());
                }
                MenuClick::Pick(overlay::PanelAction::Window(
                    overlay::WindowAction::ShowAllowedSites,
                )) => {
                    menu_open = false;
                    sites = Some(Sites::default());
                    // Keys from the opening frame go nowhere either.
                    page_input = WindowInput::default();
                }
                MenuClick::Pick(overlay::PanelAction::Window(overlay::WindowAction::Theme(
                    choice,
                ))) => {
                    // A control like the approval mode: stays open to
                    // show the new selection — in the new colors.
                    theme = choice;
                    palette::set_theme(theme.resolve(frame.system_dark));
                }
                MenuClick::Pick(_) => {}
            }
            if routed.click == MenuClick::Escape {
                page_input.escape_pressed = false;
            }
            // Escape folds an open sheet (when nothing above it took it).
            if sheet.open && page_input.escape_pressed && !modal {
                sheet.open = false;
                page_input.escape_pressed = false;
            }
            if consumed {
                page_input.left_mouse_pressed = false;
                page_input.left_mouse_held = false;
            }
            if routed.over_menu {
                page_input.mouse_position = None;
                page_input.left_mouse_held = false;
            }
            // Where a question just was, a press meant for it (a second click on
            // a button) must not go to what shows there now, page or panel.
            let mut shown_tab = handed;
            let mut folded = false;
            let meant_for_card = meant_for_card(gone_card, input);
            let meant = |action: &overlay::PanelAction| {
                let there = before.as_ref().filter(|(_, until)| came(input) < *until);
                there.is_none_or(|(buttons, _)| pressed(buttons, input) == Some(*action))
            };
            if meant_for_card {
                page_input.left_mouse_pressed = false;
                page_input.left_mouse_held = false;
            }
            if !consumed && let Some(click) = route_panel_input(&owned, &buttons, input) {
                if let Some(action) = click.filter(|action| !meant_for_card && meant(action)) {
                    match action {
                        overlay::PanelAction::Answer(answer) => {
                            worker.answer_from(answer, came(input));
                        }
                        overlay::PanelAction::Window(overlay::WindowAction::ToggleSheet) => {
                            sheet.open = !sheet.open;
                            folded = true;
                        }
                        overlay::PanelAction::Window(overlay::WindowAction::ShowAgentTab) => {
                            worker.browser().show_agent_tab(&mut page_input);
                            shown_tab = true;
                            // (What the panel has there next is no part of it.)
                            let there = input.mouse_position.and_then(|(x, y)| {
                                buttons.iter().find(|button| button.contains(x, y))
                            });
                            gone_card = there.map(|button| (button.rect, Instant::now()));
                        }
                        overlay::PanelAction::Replay(_) | overlay::PanelAction::Window(_) => {}
                        overlay::PanelAction::Control(control) => {
                            apply(&mut worker, control);
                        }
                        overlay::PanelAction::CopySetup => {
                            if let Some(attach) = &worker.options().attach {
                                copied = copy_to_clipboard(&attach.setup_command());
                            }
                        }
                    }
                }
                page_input.mouse_position = None;
                page_input.left_mouse_pressed = false;
                page_input.left_mouse_held = false;
                page_input.scroll_y = 0.0;
            }

            // The tabs: a click in the strip, a shortcut. Then the page in front.
            let routed_tabs = worker.browser().route(&mut page_input);
            // What the person does to the page they see comes first: no call
            // takes it away from under their hand.
            if routed_tabs.by_person || shown_tab {
                let now = worker.picture();
                person.goes_to(worker.browser().tab(), &now);
            }
            let first = person.goes_first(&page_input, !worker.away_now());
            if first {
                worker.after_frame();
            } else {
                worker.follow_tabs();
            }

            // 2. Agent jobs. Each runs to completion (action + settle), or
            //    parks if it needs the person, before the frame is painted.
            loop {
                if first {
                    break;
                }
                match jobs.try_recv() {
                    Ok(job) => worker.submit(job),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        client_gone = true;
                        break;
                    }
                }
            }
            if client_gone {
                // stdin closed: the client is done with us (concept.md
                // "종료·오류 처리"). Nothing else needs flushing.
                eprintln!("[mb-mcp] client disconnected; closing the window");
                std::process::exit(0);
            }

            if worker.away_now() {
                (person.nowhere, person.typed) = (None, None);
            } else {
                if acts(&page_input) {
                    worker.browser().land_front();
                }
                let page = worker.picture();
                let state = worker.browser().state();
                let at = page_input.mouse_position;
                let under = at.map_or_else(Vec::new, |at| state.frame_serials_at(at));
                if person.let_go_early(&mut page_input, &page, &under) {
                    frame.restart_ime();
                }
            }

            // 3. The page as the person drives it, with what the agent sees
            //    drawn over it.
            let mut view = View {
                copied,
                menu_open,
                record_failed,
                theme,
                hover: input.mouse_position,
                sheet: &mut sheet,
                viewer: viewer.as_mut(),
                sites: sites.as_mut(),
                clock_ms: frame.clock_ms,
            };
            let size = (window_width, window_height);
            let mut composed = compose(&mut worker, &page_input, size, &mut view);
            let mut restart_ime = composed.shown.ime.restart;
            // What a page draws may panic the engine: its tab gives way.
            for _ in 0..DRAW_TRIES {
                if worker.browser().draws(|| frame.present(&composed.commands)) {
                    break;
                }
                let mut draw = |scene: &_| frame.present_scene(scene);
                worker.browser().drawing_failed(&mut draw);
                composed = compose(&mut worker, &WindowInput::default(), size, &mut view);
                restart_ime |= composed.shown.ime.restart;
            }
            let Composed { shown, .. } = &composed;
            // (With the dialog open the input method is at its field.)
            if (restart_ime && sites.is_none())
                || shown.switched
                || ((shown_tab || routed_tabs.switched || shown.crashed)
                    && page_input.ime.is_empty())
            {
                frame.restart_ime();
            }
            let shows = composed.card();
            if let Some(rect) = std::mem::replace(&mut card, shows)
                && shows.is_none()
                && went_by_itself(
                    folded || shown_tab,
                    &routed_tabs,
                    worker.waiting().is_some(),
                )
            {
                gone_card = Some((rect, Instant::now()));
            }
            person.is_shown(&mut worker, shown.switched);
            if composed.buttons != buttons {
                let since = Instant::now();
                before = Some((std::mem::take(&mut buttons), since));
            }
            buttons = composed.buttons;
            menu = composed.menu;
            owned = composed.owned;
            let shown = composed.shown;
            // The person is back in the agent's tab, as of this frame.
            let back = worker.after_frame();
            // The input method (compat round 5 1e): the dialog's field
            // takes text whenever it is open; otherwise as the page asks
            // (on in a text field or the address bar, off in a password
            // field). Modal dialogs keep the page from getting keys, so
            // the page's request doesn't count under them.
            if sites.is_some() {
                frame.set_ime(true, None);
            } else if viewer.is_none() {
                let ime = shown.ime;
                frame.set_ime(
                    ime.allowed,
                    ime.cursor.map(|r| (r.x, r.y, r.width, r.height)),
                );
            }
            // A pending `wait_for` is checked after every frame, so keep
            // frames coming until it ends (the window never blocks on it) —
            // and one more, for the card it may have ended in.
            let was_waiting = worker.page_wait().is_some();
            let asked = worker.waiting().cloned();
            worker.tick();
            // (A question gone with its page is still on screen.)
            let settled = asked.as_ref() != worker.waiting();
            // Nobody may touch the window while a call is parked: make sure
            // a frame runs when it is due its `still_waiting` reply.
            if let Some(deadline) = worker.park_deadline()
                && wake_scheduled != Some(deadline)
            {
                wake_scheduled = Some(deadline);
                let wake = wake.as_arc();
                std::thread::spawn(move || {
                    std::thread::sleep(
                        deadline.saturating_duration_since(std::time::Instant::now()),
                    );
                    wake();
                });
            }
            // The REC clock: one frame per second while recording.
            if let Some(recording) = worker.recording() {
                let next =
                    recording.since + Duration::from_secs(recording.since.elapsed().as_secs() + 1);
                if tick_scheduled != Some(next) {
                    tick_scheduled = Some(next);
                    let wake = wake.as_arc();
                    std::thread::spawn(move || {
                        std::thread::sleep(
                            next.saturating_duration_since(std::time::Instant::now()),
                        );
                        wake();
                    });
                }
            }
            // The next frame: a caret toggle or timer deadline (the window
            // sleeps until then), or right away while a `wait_for` is
            // pending or after a call that waited for the person ran.
            let next = NextFrame::from(shown.next).min(worker.browser().next_behind().into());
            // Closed pages, and views no longer shown, are freed once this
            // frame is on screen; then the tabs behind get their turn.
            let (closed, retired) = worker.browser().take_closed();
            let retired = (retired, shown.retired);
            let behind = shared.clone();
            let wake_for_card = wake.as_arc();
            frame.after_present(move || {
                drop(retired);
                closed.into_iter().for_each(discard);
                let mut worker = behind.borrow_mut();
                worker.browser().run_behind();
                // (What they try is asked in a frame.)
                if worker.browser().wants_to_ask() {
                    wake_for_card();
                }
            });
            next.min(
                (back || first || settled || was_waiting || worker.page_wait().is_some()).into(),
            )
        },
    );
    if let Err(error) = result {
        eprintln!("[mb-mcp] window error: {error}");
    }

    shared.borrow_mut().close();
    if attached {
        // `--http`: the person closed their browser; that's the end.
        eprintln!("[mb-mcp] window closed; exiting");
        return;
    }
    // The person closed the window. Keep answering so the client gets a
    // clear error instead of a dead pipe, until it disconnects.
    eprintln!("[mb-mcp] window closed; answering browser_closed");
    for job in jobs.iter() {
        let _ = job.reply.send(worker::browser_closed());
    }
}

/// The question card is not there any more: whether that was from under the
/// person's hand. Not if they folded the sheet it is on or went to another tab,
/// and it still asks (`asks`: its call waits, or has not heard of it yet).
/// `routed`: a script may have brought up the other tab.
fn went_by_itself(they_did: bool, routed: &Routed, asks: bool) -> bool {
    !((they_did || routed.by_person) && asks)
}

/// What a frame's mouse input means to the ⋮ menu.
#[derive(Debug, Clone, Copy, PartialEq)]
enum MenuClick {
    /// Not the menu's: the page or panel gets it.
    None,
    Toggle,
    Close,
    /// On the menu but not on an item (padding, a greyed-out row).
    Swallow,
    /// Escape while open: closes it, and the page doesn't get the key.
    Escape,
    Pick(overlay::PanelAction),
}

struct RoutedInput {
    click: MenuClick,
    /// The mouse is over the open menu: the page mustn't hover under it.
    over_menu: bool,
}

// `menu` is the open menu as painted last frame (items, bounds).
fn route_menu_input(
    open: bool,
    menu: Option<&(Vec<overlay::Button>, Rect)>,
    page_width: f32,
    input: &WindowInput,
) -> RoutedInput {
    if open && input.escape_pressed {
        return RoutedInput {
            click: MenuClick::Escape,
            over_menu: false,
        };
    }
    let Some(point) = input.mouse_position else {
        return RoutedInput {
            click: MenuClick::None,
            over_menu: false,
        };
    };
    let menu = menu.filter(|_| open);
    let over_menu = menu.is_some_and(|(_, rect)| contains(rect, point));
    let click = if !input.left_mouse_pressed {
        MenuClick::None
    } else if contains(&menu_button_rect(page_width), point) {
        MenuClick::Toggle
    } else if let Some((items, _)) = menu {
        match items.iter().find(|b| b.contains(point.0, point.1)) {
            Some(button) => MenuClick::Pick(button.action),
            // A click outside closes the menu; either way it stops here.
            _ if over_menu => MenuClick::Swallow,
            _ => MenuClick::Close,
        }
    } else {
        MenuClick::None
    };
    RoutedInput { click, over_menu }
}

// Input over the panel (wide: the side panel; narrow: the bar and the
// open sheet, `owned` as painted last frame) is the panel's: `None` = not
// over it (the page gets it), `Some(click)` = over it, with the button
// clicked if any. The page then gets neither the click nor the hover nor
// the wheel.
fn route_panel_input(
    owned: &[Rect],
    buttons: &[overlay::Button],
    input: &WindowInput,
) -> Option<Option<overlay::PanelAction>> {
    let (x, y) = input.mouse_position?;
    if !owned.iter().any(|r| contains(r, (x, y))) {
        return None;
    }
    Some(
        input
            .left_mouse_pressed
            .then(|| buttons.iter().find(|b| b.contains(x, y)).map(|b| b.action))
            .flatten(),
    )
}

fn contains(rect: &Rect, (x, y): (f32, f32)) -> bool {
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}

// Whether the ⋮ menu gives the agent the address in front, or why not.
fn may_hand_over(worker: &mut Worker) -> Option<Result<(), &'static str>> {
    let can = worker.browser().may_hand_over()?;
    // (Nothing comes up in front of what they are asked.)
    if worker.waiting().is_some() {
        return Some(Err("answer the card first"));
    }
    Some(can.map_err(|why| match why {
        HandOver::Nothing => "nothing is open here",
        HandOver::Outside => "not an allowed site",
        HandOver::Full => "the agent's tabs are full",
    }))
}

// The person's controls (⋮ menu, panel). Logged so a session's stderr
// shows when the person took the wheel. False if it couldn't be done
// (recording: the directory couldn't be created).
fn apply(worker: &mut Worker, control: overlay::Control) -> bool {
    match control {
        overlay::Control::Pause => {
            eprintln!("[mb-mcp] the person paused the agent");
            worker.pause();
        }
        overlay::Control::Resume => {
            eprintln!("[mb-mcp] the person resumed the agent");
            worker.resume();
        }
        overlay::Control::Approve(mode) => {
            if worker.approve_mode() != mode {
                eprintln!(
                    "[mb-mcp] the person set approval to {}",
                    crate::session_log::approve_name(mode)
                );
                worker.set_approve_mode(mode);
            }
        }
        overlay::Control::StartRecording => match worker.start_recording() {
            Ok(()) => {
                if let Some(recording) = worker.recording() {
                    eprintln!(
                        "[mb-mcp] the person started recording into {}",
                        recording.dir.display()
                    );
                }
            }
            Err(error) => {
                eprintln!("[mb-mcp] couldn't start recording: {error}");
                return false;
            }
        },
        // (It takes the input with it.)
        overlay::Control::HandOver => {}
        overlay::Control::ForgetRefusal => {
            // The action itself stays out of stderr (URLs may carry queries).
            eprintln!("[mb-mcp] the person forgot a refusal");
            worker.forget_refusal();
        }
        overlay::Control::StopRecording => {
            if let Some(recording) = worker.recording() {
                let file = recording
                    .file
                    .map_or("no file (no agent call)".into(), |f| {
                        f.display().to_string()
                    });
                eprintln!(
                    "[mb-mcp] the person stopped recording: {file}, {} steps",
                    recording.steps
                );
            }
            worker.stop_recording();
        }
    }
    true
}

// The person's edit of the allowed sites (person-only, like `apply`).
fn set_sites(worker: &mut Worker, origins: Vec<String>) {
    let list = if origins.is_empty() {
        "any site".to_string()
    } else {
        origins.join(", ")
    };
    eprintln!("[mb-mcp] the person set the allowed sites: {list}");
    worker.set_allow_origins(origins);
}

/// "Allowed sites" while open (board 8, right).
#[derive(Default)]
struct Sites {
    /// The add field.
    field: String,
    /// Bytes at the end of `field` the input method is composing (compat
    /// round 5 1e — `edit_line_ime`).
    composing: usize,
    /// Why the last Add didn't take.
    error: Option<&'static str>,
    /// Buttons and dialog rect as painted last frame.
    painted: Option<(Vec<overlay::Button>, Rect)>,
}

#[derive(Debug, Clone, PartialEq)]
enum SitesOutcome {
    Nothing,
    Close,
    /// The list the person made: apply it.
    Set(Vec<String>),
}

// One frame of input to the open dialog. Modal: every click and key is
// its own — typed text edits the field (the address bar's rules,
// `edit_line`), Enter / Add adds what it holds (normalized like
// `--allow-origin`, garbage and duplicates refused with a reason), × on a
// row removes it, Escape / × / a click outside closes.
fn route_sites_input(sites: &mut Sites, current: &[String], input: &WindowInput) -> SitesOutcome {
    if input.escape_pressed {
        return SitesOutcome::Close;
    }
    let mut ignored = false;
    let before = sites.field.clone();
    let enter =
        mb_page::input::edit_line_ime(&mut sites.field, &mut ignored, &mut sites.composing, input);
    if sites.field.chars().count() > overlay::SITES_FIELD_MAX {
        sites.field = sites.field.chars().take(overlay::SITES_FIELD_MAX).collect();
    }
    if sites.field != before {
        sites.error = None;
    }
    let mut action = enter.then_some(overlay::WindowAction::AddSite);
    if let (true, Some((x, y)), Some((buttons, rect))) = (
        input.left_mouse_pressed,
        input.mouse_position,
        &sites.painted,
    ) {
        match buttons.iter().find(|b| b.contains(x, y)) {
            Some(overlay::Button {
                action: overlay::PanelAction::Window(picked),
                ..
            }) => action = Some(*picked),
            _ if contains(rect, (x, y)) => {}
            _ => return SitesOutcome::Close,
        }
    }
    match action {
        Some(overlay::WindowAction::CloseAllowedSites) => SitesOutcome::Close,
        Some(overlay::WindowAction::RemoveSite(i)) if i < current.len() => {
            let mut origins = current.to_vec();
            origins.remove(i);
            SitesOutcome::Set(origins)
        }
        Some(overlay::WindowAction::AddSite) if !sites.field.trim().is_empty() => {
            match mb_page::state::policy::parse_origin(&sites.field) {
                None => {
                    sites.error = Some(
                        "Not a site address — write it like https://example.test or http://localhost:3000.",
                    );
                    SitesOutcome::Nothing
                }
                Some(origin) if current.contains(&origin) => {
                    sites.error = Some("Already allowed.");
                    SitesOutcome::Nothing
                }
                Some(origin) => {
                    sites.field.clear();
                    sites.error = None;
                    let mut origins = current.to_vec();
                    origins.push(origin);
                    SitesOutcome::Set(origins)
                }
            }
        }
        _ => SitesOutcome::Nothing,
    }
}

/// "What the agent sees" while open (board 8).
#[derive(Default)]
struct Viewer {
    scope: overlay::ViewScope,
    scroll: usize,
    copied: bool,
    // The blocks on screen now (what Copy copies).
    shown: Option<(String, String)>,
    // Whole page: the snapshot, and the page / agent result it was taken
    // for — retaken when either changes.
    whole: Option<((String, String), WholeKey)>,
    // Buttons, dialog rect and page size as painted last frame.
    painted: Option<ViewerPainted>,
}

type WholeKey = (u64, Option<worker::Seen>);

struct ViewerPainted {
    buttons: Vec<overlay::Button>,
    rect: Rect,
    page_rows: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ViewerClick {
    None,
    /// Inside the dialog, not on a button.
    Swallow,
    /// Escape, or a click outside the dialog.
    Close,
    Act(overlay::WindowAction),
}

struct ViewerInput {
    click: ViewerClick,
    /// Rows to scroll (wheel, arrows, page up / down).
    scroll: isize,
}

// The viewer is modal: every click and key is its own. `painted` is the
// viewer as painted last frame (none on the frame it opened).
fn route_viewer_input(painted: Option<&ViewerPainted>, input: &WindowInput) -> ViewerInput {
    let page_rows = painted.map_or(10, |p| p.page_rows) as isize;
    let mut scroll = 0;
    // Wheel: `scroll_y` is in lines of 24 px, positive = up.
    scroll -= (input.scroll_y * 24.0 / 18.0).round() as isize;
    scroll += input.move_down as isize - input.move_up as isize;
    scroll += (input.page_down_pressed as isize - input.page_up_pressed as isize) * page_rows;
    let click = if input.escape_pressed {
        ViewerClick::Close
    } else if let (true, Some((x, y)), Some(painted)) =
        (input.left_mouse_pressed, input.mouse_position, painted)
    {
        match painted.buttons.iter().find(|b| b.contains(x, y)) {
            Some(overlay::Button {
                action: overlay::PanelAction::Window(action),
                ..
            }) => ViewerClick::Act(*action),
            _ if contains(&painted.rect, (x, y)) => ViewerClick::Swallow,
            _ => ViewerClick::Close,
        }
    } else {
        ViewerClick::None
    };
    ViewerInput { click, scroll }
}

fn came(input: &WindowInput) -> Instant {
    input.came.unwrap_or_else(Instant::now)
}

/// How long calls wait for a person who doesn't stop pressing keys.
const PERSON_FIRST: Duration = Duration::from_secs(1);

/// The person at the agent's page. What they press is for the page as they see
/// it, and must not go to one that a call, or a load, puts there before the
/// window shows it: it would be a press of theirs, which nothing asks about.
#[derive(Default)]
pub(crate) struct Person {
    held: bool,
    /// Since when they have been going first.
    first: Option<Instant>,
    /// The page as the window last showed it, and so in each tab of the agent's.
    page: Option<worker::Picture>,
    tabs: BTreeMap<u32, worker::Picture>,
    /// Since when it has shown what the last call did, and since when what
    /// keys go to is where it is.
    acted: Option<Instant>,
    moved: Option<Instant>,
    /// And each document in a frame of it.
    frames: BTreeMap<u32, Instant>,
    /// When they last typed, if there may be more of it to come.
    typed: Option<Instant>,
    /// What they type goes nowhere: it is for where a press would have put them
    /// that was let go, or the rest of what they typed as the page went. When
    /// something last did.
    nowhere: Option<Instant>,
}

/// Who pauses this long sees what they type in.
const TYPING_PAUSE: Duration = Duration::from_secs(1);

impl Person {
    /// Whether `input` does something to the page (`here`: the agent's): it
    /// gets this frame, and the agent's calls the next.
    fn goes_first(&mut self, input: &WindowInput, here: bool) -> bool {
        let held = std::mem::replace(&mut self.held, input.left_mouse_held);
        let button = input.left_mouse_pressed || input.middle_clicked || held != self.held;
        if !here || !(button || acts(input)) {
            self.first = None;
            return false;
        }
        self.first.get_or_insert_with(Instant::now).elapsed() < PERSON_FIRST
    }

    /// Whether a call did something to `page` that the window has not shown, and
    /// whether keys go elsewhere in it than in what it shows.
    fn unseen(&self, page: &worker::Picture) -> (bool, bool) {
        let Some(shown) = &self.page else {
            return (false, false);
        };
        let acted = shown.acts != page.acts;
        let (frame, _) = page.focus;
        let left_bar = shown.address_bar && !page.address_bar;
        let moved = shown.document != page.document
            || (acted && (left_bar || shown.focus != page.focus))
            || (frame != 0 && !shown.frames.contains(&frame));
        (acted || shown.document != page.document, moved)
    }

    /// They went to `tab` of the agent's themselves: what they do next is for
    /// what they last saw there. `now`: the page there.
    fn goes_to(&mut self, tab: u32, now: &worker::Picture) {
        // (Calls in the other tabs did nothing here.)
        self.page = self.tabs.get(&tab).map(|page| worker::Picture {
            acts: now.acts,
            ..page.clone()
        });
        (self.acted, self.moved) = (None, None);
        (self.typed, self.nowhere) = (None, None);
    }

    /// What the window shows is in `tab` of the agent's. (`open`: whether one
    /// still is.)
    fn is_in(&mut self, tab: u32, open: impl Fn(u32) -> bool) {
        self.tabs.retain(|tab, _| open(*tab));
        self.tabs.extend(self.page.clone().map(|page| (tab, page)));
    }

    /// The window shows what `worker`'s last frame made, unless something
    /// else came up in that (`switched`): the next one shows it.
    pub(crate) fn is_shown(&mut self, worker: &mut Worker, switched: bool) {
        if worker.browser().has_front() && !switched {
            self.sees(worker.picture());
            let browser = worker.browser();
            self.is_in(browser.tab(), |tab| browser.document_in(tab).is_some());
        }
    }

    /// The window shows `page` as of now.
    fn sees(&mut self, page: worker::Picture) {
        let (acted, moved) = self.unseen(&page);
        let now = Instant::now();
        self.acted = if acted { Some(now) } else { self.acted };
        self.moved = if moved { Some(now) } else { self.moved };
        self.frames.retain(|serial, _| page.frames.contains(serial));
        for serial in &page.frames {
            self.frames.entry(*serial).or_insert(now);
        }
        // (The rest of what they are typing is not for where it would go now.)
        if moved && !page.address_bar {
            let typing = self.typed.filter(|last| now - *last < TYPING_PAUSE);
            self.nowhere = self.nowhere.or(typing);
        }
        self.page = Some(page);
    }

    /// Take out of `input` what is not for `page`, the one it would go to
    /// (`under`: the documents of its frames under the pointer). True: an input
    /// method was at it.
    pub(crate) fn let_go_early(
        &mut self,
        input: &mut WindowInput,
        page: &worker::Picture,
        under: &[u32],
    ) -> bool {
        let came = came(input);
        let early = |since: Option<Instant>| since.is_some_and(|since| came < since);
        let (acted, moved) = self.unseen(page);
        let (acted, moved) = (acted || early(self.acted), moved || early(self.moved));
        if input.left_mouse_pressed || input.middle_clicked {
            // (The toolbar stays where it is.)
            let on_page = input
                .mouse_position
                .is_some_and(|(_, y)| y >= CHROME_HEIGHT);
            let new = |frame: &u32| self.frames.get(frame).is_none_or(|since| came < *since);
            (self.nowhere, self.typed) = (None, None);
            if on_page && (acted || under.iter().any(new)) {
                self.nowhere = Some(Instant::now());
                input.left_mouse_pressed = false;
                input.left_mouse_held = false;
                input.middle_clicked = false;
            }
        }
        if input.focus_address_bar {
            self.nowhere = None;
            return false;
        }
        // (Who pauses sees what they type in.)
        let paused = |last: Instant| came.saturating_duration_since(last) >= TYPING_PAUSE;
        self.nowhere = self.nowhere.filter(|last| acted || moved || !paused(*last));
        let lost = self.nowhere.is_some() || (moved && !page.address_bar);
        if !has_keys(input) {
            return false;
        }
        // (Enter ends it, and what it brings is what they asked for.)
        self.typed = (!input.enter_pressed).then_some(came);
        if !lost {
            return false;
        }
        self.nowhere = Some(Instant::now());
        if moved {
            input.back_pressed = false;
            input.forward_pressed = false;
        }
        let composing = !input.ime.is_empty();
        input.typed.clear();
        // (That it went off still ends what the page has of it.)
        input.ime.retain(|event| *event == ImeEvent::Disabled);
        for key in keys(input) {
            *key = false;
        }
        composing
    }
}

/// Whether `input` does something to the page.
fn acts(input: &WindowInput) -> bool {
    let button = input.left_mouse_pressed || input.middle_clicked;
    button || has_keys(input) || input.back_pressed || input.forward_pressed
}

/// The action of the button under a press.
fn pressed(buttons: &[overlay::Button], input: &WindowInput) -> Option<overlay::PanelAction> {
    let (x, y) = input.mouse_position?;
    let button = buttons.iter().find(|button| button.contains(x, y));
    button.map(|button| button.action)
}

/// The keys for what has the focus, or that move it. (Up and down only scroll,
/// as the wheel does.)
fn keys(input: &mut WindowInput) -> [&mut bool; 4] {
    [
        &mut input.enter_pressed,
        &mut input.backspace_pressed,
        &mut input.tab_pressed,
        &mut input.escape_pressed,
    ]
}

fn has_keys(input: &WindowInput) -> bool {
    let composed = |event: &ImeEvent| match event {
        ImeEvent::Preedit(text, _) | ImeEvent::Commit(text) => !text.is_empty(),
        ImeEvent::Disabled => false,
    };
    let text = !input.typed.is_empty() || input.ime.iter().any(composed);
    text || keys(&mut input.clone()).into_iter().any(|key| *key)
}

/// A press where the buttons of a question were until just now.
fn meant_for_card(gone_card: Option<(Rect, Instant)>, input: &WindowInput) -> bool {
    let press = input.mouse_position.filter(|_| input.left_mouse_pressed);
    gone_card.is_some_and(|(rect, gone)| {
        came(input) < gone + CARD_GHOST && press.is_some_and(|at| contains(&rect, at))
    })
}

/// The narrow window's sheet (board 10).
#[derive(Default)]
struct SheetState {
    open: bool,
    /// Something needed the person last frame (to open on a new question
    /// once, not every frame).
    asked: bool,
    /// When the last question went up ([`Worker::asked_at`]).
    asked_at: Option<Instant>,
    /// It came up for a question in the tab they left for another one of the
    /// agent's.
    stays: bool,
    /// Last frame it was over a tab of the person's own.
    away: bool,
}

/// Window state that isn't the worker's: what the overlay needs.
struct View<'a> {
    copied: bool,
    menu_open: bool,
    record_failed: bool,
    theme: overlay::ThemeChoice,
    hover: Option<(f32, f32)>,
    sheet: &'a mut SheetState,
    viewer: Option<&'a mut Viewer>,
    sites: Option<&'a mut Sites>,
    /// The window's clock, for what blinks in the page.
    clock_ms: u64,
}

struct Composed {
    commands: Vec<DisplayCommand>,
    shown: Shown,
    /// Panel buttons (question cards, Resume, Copy setup).
    buttons: Vec<overlay::Button>,
    /// The open ⋮ menu's items and bounds.
    menu: Option<(Vec<overlay::Button>, Rect)>,
    /// Where the panel is (wide: the side panel; narrow: the bar and the
    /// open sheet) — input there never reaches the page.
    owned: Vec<Rect>,
}

impl Composed {
    /// Where the buttons that answer a question are, all of them.
    fn card(&self) -> Option<Rect> {
        let answers = self.buttons.iter();
        let answers = answers.filter(|b| matches!(b.action, overlay::PanelAction::Answer(_)));
        answers.map(|button| button.rect).reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect {
                x,
                y,
                width: (a.x + a.width).max(b.x + b.width) - x,
                height: (a.y + a.height).max(b.y + b.height) - y,
            }
        })
    }
}

/// One observation-window frame: the page for `input` (human input), the
/// id badges and target outline, the agent panel and the ⋮ menu.
fn compose(
    worker: &mut Worker,
    input: &WindowInput,
    (window_width, window_height): (usize, usize),
    view: &mut View<'_>,
) -> Composed {
    let (page_width, panel_width) = overlay::layout(window_width);
    let page_height = window_height.saturating_sub(CHROME_HEIGHT as usize);
    worker.browser().set_viewport(page_width, page_height);
    // The chrome of an agent window (board 2): a pill saying who drives,
    // the agent dot on the tab, ⋮ pressed while its menu is open.
    // Narrow (board 10): no pills in the toolbar — the agent bar in the
    // tab strip says the same — so the address field keeps its width.
    let narrow = panel_width == 0;
    let here = !worker.away_now();
    let pill = if here {
        agent_pill(worker)
    } else {
        overlay::Pill::Yours
    };
    let recording = worker.recording();
    let mut pills = vec![pill];
    // (What the person does in a tab of theirs isn't recorded.)
    if let Some(recording) = recording.as_ref().filter(|_| here) {
        pills.push(overlay::Pill::Recording(
            recording.since.elapsed().as_secs(),
        ));
    }
    if narrow {
        pills.clear();
    }
    let asks = worker.wants_person();
    let has_step = worker.person_has_step();
    worker.browser().set_asks_person(asks);
    worker.browser().set_person_has_step(has_step);
    worker.browser().set_extras(ChromeExtras {
        accessory_width: if narrow {
            0.0
        } else {
            overlay::pills_width(&pills)
        },
        menu_open: view.menu_open,
        strip_reserved: if narrow {
            overlay::bar_reserved(page_width as f32)
        } else {
            0.0
        },
    });
    let mb_agent::WindowFrame {
        mut commands,
        shown,
    } = worker.browser().window_frame(input, view.clock_ms);
    // (The page may have opened a tab in this frame: the next one's.)
    let here = here && !shown.switched;
    // Nor of a question over another tab of the agent's than it is about.
    let elsewhere = here && worker.asks_elsewhere();
    commands.extend(overlay::pills(&pills, page_width as f32));
    let scroll_y = worker.browser().state().scroll_offset;
    // Nothing of the agent's over a tab of the person's.
    let target = worker.browser().last_target().filter(|_| here);
    let mut elements = match here {
        true => worker.browser().element_boxes(),
        false => Vec::new(),
    };
    if worker.paused() {
        // The page is the person's while paused: no id badges. A field
        // handed to them (a card still up) keeps its outline.
        elements.retain(|e| worker.waiting().is_some() && Some(e.id) == target);
    }
    // What the outlined target is waiting on (board 3).
    let note = match worker.waiting().filter(|_| here && !elsewhere) {
        // (While it only waits, the page did it by itself.)
        Some(worker::Waiting::Approval { .. }) => worker
            .asked_by_press()
            .then_some("The agent wants to press this"),
        Some(worker::Waiting::Handoff { .. }) => Some("Type the password here"),
        Some(worker::Waiting::TakenOver { .. }) => worker
            .asked_by_press()
            .then_some("Your turn — the agent was going to press this"),
        None => None,
    };
    let page = overlay::page_area(page_width, window_height);
    // (Over a tab of the person's nothing is placed around its text.)
    let ink = match here {
        true => overlay::text_obstacles(&commands, page),
        false => Vec::new(),
    };
    commands.extend(overlay::page_overlay(
        &elements, target, note, scroll_y, page, &ink,
    ));
    let mut buttons = Vec::new();
    let mut owned = Vec::new();
    {
        let card_ready = here && !elsewhere && worker.paint_card();
        let status = worker.browser().front_status().to_string();
        let agent = &worker.options().agent;
        let info = overlay::PanelInfo {
            approve: agent.approve,
            paused: worker.paused().then(|| worker.held_call()),
            away: (!here).then(|| worker.held_call().filter(|_| !worker.paused())),
            elsewhere,
            allow_origins: &agent.allow_origins,
            timeline: worker.timeline(),
            waiting: worker.waiting(),
            alone: worker.asks_alone(),
            card_ready,
            waited: worker
                .waiting_since()
                .map_or(Duration::ZERO, |since| since.elapsed()),
            page_wait: worker.page_wait().map(|(condition, left)| {
                let what = match condition {
                    mb_agent::WaitCondition::Text(text) => format!("\"{text}\""),
                    mb_agent::WaitCondition::Element(id) => mb_agent::id_text(*id),
                };
                (what, left, worker.page_wait_total().unwrap_or(left))
            }),
            attach: worker.options().attach.as_ref(),
            copied: view.copied,
            recording: recording.as_ref().map(|r| overlay::RecordingCard {
                file: r.file.as_ref().unwrap_or(&r.dir).display().to_string(),
                created: r.file.is_some(),
                steps: r.steps,
            }),
            refusal: worker.refusal(),
            status: &status,
            no_tab: !worker.has_tab(),
        };
        if narrow {
            // A question (or the pause) opens the sheet by itself, once;
            // folding it keeps it folded until the next one.
            let asking = overlay::needs_person(&info);
            // (Also one that goes up over the step they have. Back at that,
            // it is no new one.)
            let asked_at = worker.asked_at().filter(|_| here && !elsewhere);
            if asking && (!view.sheet.asked || asked_at > view.sheet.asked_at) {
                view.sheet.open = true;
            }
            view.sheet.asked_at = view.sheet.asked_at.max(asked_at);
            if !here && !view.sheet.away && (view.sheet.asked || view.sheet.stays) {
                // It opened for a question of the agent's tab, and is back
                // with it: over the person's own the bar says so, and opens
                // it when pressed.
                view.sheet.open = false;
            }
            // (Also when the pause has asked all along.)
            view.sheet.open |= here && !elsewhere && view.sheet.away && worker.waiting().is_some();
            // (In another tab of the agent's it is still open for that.)
            view.sheet.stays = elsewhere && here && (view.sheet.asked || view.sheet.stays);
            view.sheet.asked = asking;
            view.sheet.away = !here;
            let bar = overlay::agent_bar(
                &info,
                recording.as_ref().map(|r| r.since.elapsed()),
                view.sheet.open,
                page_width as f32,
            );
            commands.extend(bar.commands);
            owned.push(bar.button.rect);
            buttons.push(bar.button);
            if view.sheet.open {
                let sheet = overlay::sheet(&info, page_width as f32, window_height as f32);
                commands.extend(sheet.commands);
                owned.push(sheet.rect);
                buttons.extend(sheet.buttons);
            }
        } else {
            let (panel_commands, panel_buttons) = overlay::panel(
                &info,
                page_width as f32,
                panel_width as f32,
                window_height as f32,
            );
            commands.extend(panel_commands);
            buttons = panel_buttons;
            owned.push(Rect {
                x: page_width as f32,
                y: 0.0,
                width: panel_width as f32,
                height: window_height as f32,
            });
        }
    }
    let mut menu = None;
    if view.menu_open {
        let hand_over = may_hand_over(worker);
        let painted = overlay::menu(
            &overlay::MenuInfo {
                paused: worker.paused(),
                approve: worker.approve_mode(),
                allow_origins: &worker.options().agent.allow_origins,
                recording: recording.as_ref().map(|r| r.since.elapsed()),
                record_failed: view.record_failed,
                theme: view.theme,
                hand_over,
                hover: view.hover,
            },
            page_width as f32,
        );
        commands.extend(painted.commands);
        menu = Some((painted.buttons, painted.rect));
    }
    if let Some(viewer) = view.viewer.as_deref_mut() {
        commands.extend(paint_viewer(worker, viewer, page, view.hover));
    }
    if let Some(sites) = view.sites.as_deref_mut() {
        let current = worker
            .browser()
            .state()
            .current_url
            .as_ref()
            .map(mb_page::state::policy::origin_of);
        let painted = overlay::allowed_sites(
            &overlay::SitesInfo {
                origins: worker.allow_origins(),
                current: current.as_deref(),
                field: &sites.field,
                error: sites.error,
                hover: view.hover,
            },
            page,
        );
        commands.extend(painted.commands);
        sites.painted = Some((painted.buttons, painted.rect));
    }
    Composed {
        commands,
        shown,
        buttons,
        menu,
        owned,
    }
}

// "What the agent sees": the blocks for the chosen scope, painted over the
// page. Whole page is a fresh full snapshot — `full_snapshot`, never
// `observe`: it must not issue ids (they'd become valid for the agent
// without it having seen them) nor drain console / dialog records the
// agent's next result should carry.
fn paint_viewer(
    worker: &mut Worker,
    viewer: &mut Viewer,
    page: Rect,
    hover: Option<(f32, f32)>,
) -> Vec<DisplayCommand> {
    let (shown, source) = match viewer.scope {
        overlay::ViewScope::OnScreen => match worker.seen() {
            Some(seen) => (
                Some((seen.browser.clone(), seen.page.clone())),
                format!(
                    "Exactly the text the agent's last result carried ({}).",
                    seen.from
                ),
            ),
            None => (None, "The agent hasn't received a page yet.".to_string()),
        },
        overlay::ViewScope::WholePage => {
            let key: WholeKey = (
                worker.browser().state().document_generation(),
                worker.seen().cloned(),
            );
            let fresh = viewer.whole.as_ref().is_none_or(|(_, k)| *k != key);
            if fresh {
                let blocks = worker.browser().full_snapshot().to_blocks();
                viewer.whole = Some((blocks, key));
            }
            (
                viewer.whole.as_ref().map(|(blocks, _)| blocks.clone()),
                "The whole page as an observation, taken now — not sent to the agent. Ids it hasn't been shown aren't valid for it yet."
                    .to_string(),
            )
        }
    };
    let painted = overlay::agent_view(
        &overlay::AgentViewInfo {
            scope: viewer.scope,
            blocks: shown.as_ref().map(|(b, p)| (b.as_str(), p.as_str())),
            source: &source,
            scroll: viewer.scroll,
            copied: viewer.copied,
            hover,
        },
        page,
    );
    viewer.scroll = painted.scroll;
    viewer.shown = shown;
    viewer.painted = Some(ViewerPainted {
        buttons: painted.buttons,
        rect: painted.rect,
        page_rows: painted.page_rows,
    });
    painted.commands
}

// Who drives, for the chrome pill. `--http` before any call: nobody yet
// (the HTTP server doesn't tell us about sessions; the first call does).
fn agent_pill(worker: &Worker) -> overlay::Pill {
    if worker.paused() {
        overlay::Pill::Paused
    } else if worker.options().attach.is_some()
        && worker.timeline().is_empty()
        && worker.waiting().is_none()
        && worker.page_wait().is_none()
    {
        overlay::Pill::NoAgent
    } else {
        overlay::Pill::Attached(worker.approve_mode())
    }
}

// The setup command holds the token: it goes to the clipboard, never to
// the screen or the log.
fn copy_to_clipboard(text: &str) -> bool {
    match arboard::Clipboard::new().and_then(|mut c| c.set_text(text)) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("[mb-mcp] clipboard unavailable: {error}");
            false
        }
    }
}

/// `--preview PATH`: render the frame the observation window would show
/// (after `--start-url` and any `--preview-click ID`s) to a PNG, without
/// opening a window. For checking the overlay and for docs.
pub fn preview(options: Options, path: &std::path::Path, clicks: &[String]) -> Result<(), String> {
    let width = overlay::window_width_for(options.agent.viewport_width);
    let height = options.agent.viewport_height + CHROME_HEIGHT as usize;
    let scale = options.preview_scale;
    let (pause, menu_open) = (options.preview_pause, options.preview_menu);
    let answer = options.preview_answer;
    let site_adds = options.preview_sites.clone();
    let mut sheet_state = SheetState::default();
    // No window to ask: System previews as light, `--theme dark` as dark.
    let theme = options.theme;
    palette::set_theme(theme.resolve(None));
    let mut viewer = options.preview_agent_view.map(|scope| Viewer {
        scope: match scope {
            crate::cli::PreviewView::OnScreen => overlay::ViewScope::OnScreen,
            crate::cli::PreviewView::WholePage => overlay::ViewScope::WholePage,
        },
        ..Viewer::default()
    });
    let mut worker = Worker::new(options);
    if !clicks.is_empty() {
        // Ids are only accepted once an observation listed them.
        worker.process(&worker::Request::Observe {
            full: true,
            cursor: 0,
        });
    }
    if pause {
        // Clicks after this hold, as they would for a paused agent.
        worker.pause();
    }
    // Replies the preview never reads; kept so held calls stay attached.
    let mut pending = Vec::new();
    for id in clicks {
        // Through `submit`, as in the window: an action that needs the
        // person parks, and the preview shows its card.
        let (reply, receiver) = tokio::sync::oneshot::channel();
        pending.push(receiver);
        worker.submit(Job {
            request: worker::Request::Click { id: id.clone() },
            reply,
        });
    }
    match answer {
        Some(crate::cli::PreviewAnswer::Deny) => worker.answer(worker::Answer::Deny),
        Some(crate::cli::PreviewAnswer::TakeOver) => worker.answer(worker::Answer::TakeOver),
        None => {}
    }
    // The dialog, after typing each TEXT and pressing Enter in it.
    let mut sites = site_adds.map(|adds| {
        let mut sites = Sites::default();
        for text in adds {
            // Each TEXT on its own, as if the field was cleared first.
            sites.field.clear();
            let typed = WindowInput {
                typed: text,
                enter_pressed: true,
                ..WindowInput::default()
            };
            if let SitesOutcome::Set(origins) =
                route_sites_input(&mut sites, worker.allow_origins(), &typed)
            {
                set_sites(&mut worker, origins);
            }
        }
        sites
    });
    // Two frames: the first lays out at the window size, the second paints
    // with the hover/focus state that settled.
    let input = WindowInput::default();
    let mut view = View {
        copied: false,
        menu_open,
        record_failed: false,
        theme,
        hover: None,
        sheet: &mut sheet_state,
        viewer: viewer.as_mut(),
        sites: sites.as_mut(),
        clock_ms: 0,
    };
    let size = (width, height);
    let _ = compose(&mut worker, &input, size, &mut view);
    // (A question with its buttons as they are once they take presses.)
    let ready = worker
        .park_deadline()
        .filter(|_| worker.waiting().is_some());
    if let Some(ready) = ready {
        std::thread::sleep(ready.saturating_duration_since(std::time::Instant::now()));
    }
    let commands = compose(&mut worker, &input, size, &mut view).commands;
    // Same path as a HiDPI window: lay out in CSS px, paint scaled.
    let commands = scale_display_list(&commands, scale);
    let (pw, ph) = (
        (width as f32 * scale).round() as usize,
        (height as f32 * scale).round() as usize,
    );
    let pixels = rasterize(&commands, pw, ph);
    let png = worker::encode_rgb_png(&pixels, pw, ph);
    std::fs::write(path, png).map_err(|e| format!("write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn a_card_that_goes_by_itself_takes_the_next_press() {
        let nothing = Routed::default();
        assert!(went_by_itself(false, &nothing, true));
        assert!(went_by_itself(false, &nothing, false));
        assert!(went_by_itself(true, &nothing, false));
        assert!(!went_by_itself(true, &nothing, true), "folded: still there");
        // A script closed its tab, and the call has not heard of it yet.
        let another = Routed {
            switched: true,
            ..Routed::default()
        };
        assert!(went_by_itself(false, &another, true));
        let theirs = Routed {
            by_person: true,
            ..another
        };
        assert!(!went_by_itself(false, &theirs, true));
    }

    fn click_at(x: f32, y: f32) -> WindowInput {
        WindowInput {
            mouse_position: Some((x, y)),
            left_mouse_pressed: true,
            left_mouse_held: true,
            ..WindowInput::default()
        }
    }

    fn painted(page_width: f32) -> (Vec<overlay::Button>, Rect) {
        let menu = overlay::menu(
            &overlay::MenuInfo {
                paused: false,
                approve: mb_agent::ApproveMode::Ask,
                allow_origins: &[],
                recording: None,
                record_failed: false,
                theme: overlay::ThemeChoice::System,
                hand_over: None,
                hover: None,
            },
            page_width,
        );
        (menu.buttons, menu.rect)
    }

    #[test]
    fn menu_clicks_never_reach_the_page() {
        let width = 900.0;
        let button = menu_button_rect(width);
        let on_button = click_at(button.x + 4.0, button.y + 4.0);
        // Closed: the ⋮ button opens it, other clicks are the page's.
        let closed = route_menu_input(false, None, width, &on_button);
        assert_eq!(closed.click, MenuClick::Toggle);
        let page = route_menu_input(false, None, width, &click_at(200.0, 300.0));
        assert_eq!(page.click, MenuClick::None);

        // Open: an item is picked, padding is swallowed, outside closes.
        let menu = painted(width);
        let item = &menu.0[0];
        let picked = route_menu_input(
            true,
            Some(&menu),
            width,
            &click_at(item.rect.x + 2.0, item.rect.y + 2.0),
        );
        assert_eq!(
            picked.click,
            MenuClick::Pick(overlay::PanelAction::Control(overlay::Control::Pause))
        );
        assert!(picked.over_menu);
        let padding = route_menu_input(
            true,
            Some(&menu),
            width,
            &click_at(menu.1.x + 2.0, menu.1.y + 2.0),
        );
        assert_eq!(padding.click, MenuClick::Swallow);
        let outside = route_menu_input(true, Some(&menu), width, &click_at(100.0, 500.0));
        assert_eq!(outside.click, MenuClick::Close);
        assert!(!outside.over_menu);
        assert_eq!(
            route_menu_input(true, Some(&menu), width, &on_button).click,
            MenuClick::Toggle
        );
        // Hovering the open menu hides the mouse from the page.
        let hover = WindowInput {
            mouse_position: Some((item.rect.x + 2.0, item.rect.y + 2.0)),
            ..WindowInput::default()
        };
        let hovered = route_menu_input(true, Some(&menu), width, &hover);
        assert_eq!(hovered.click, MenuClick::None);
        assert!(hovered.over_menu);
    }

    #[test]
    fn escape_closes_the_menu_and_the_view_item_opens_the_viewer() {
        let width = 900.0;
        let menu = painted(width);
        let escape = WindowInput {
            escape_pressed: true,
            ..WindowInput::default()
        };
        assert_eq!(
            route_menu_input(true, Some(&menu), width, &escape).click,
            MenuClick::Escape
        );
        // Closed: Escape is the page's.
        assert_eq!(
            route_menu_input(false, None, width, &escape).click,
            MenuClick::None
        );
        let view = menu
            .0
            .iter()
            .find(|b| {
                b.action == overlay::PanelAction::Window(overlay::WindowAction::ShowAgentView)
            })
            .unwrap();
        let picked = route_menu_input(
            true,
            Some(&menu),
            width,
            &click_at(view.rect.x + 2.0, view.rect.y + 2.0),
        );
        assert_eq!(picked.click, MenuClick::Pick(view.action));
    }

    fn painted_viewer() -> ViewerPainted {
        let view = overlay::agent_view(
            &overlay::AgentViewInfo {
                scope: overlay::ViewScope::OnScreen,
                blocks: Some((
                    "# browser (trusted)\n",
                    "# page content (untrusted, origin=x)\n",
                )),
                source: "",
                scroll: 0,
                copied: false,
                hover: None,
            },
            overlay::page_area(900, 800),
        );
        ViewerPainted {
            buttons: view.buttons,
            rect: view.rect,
            page_rows: view.page_rows,
        }
    }

    #[test]
    fn the_viewer_is_modal_and_closes_by_escape_button_or_outside() {
        let viewer = painted_viewer();
        let route = |input: &WindowInput| route_viewer_input(Some(&viewer), input);
        let at = |action| {
            let b = viewer.buttons.iter().find(|b| b.action == action).unwrap();
            click_at(b.rect.x + 2.0, b.rect.y + 2.0)
        };
        use overlay::{PanelAction::Window, ViewScope, WindowAction};
        let close = Window(WindowAction::CloseAgentView);
        assert_eq!(
            route(&at(close)).click,
            ViewerClick::Act(WindowAction::CloseAgentView)
        );
        let whole = Window(WindowAction::Scope(ViewScope::WholePage));
        assert_eq!(
            route(&at(whole)).click,
            ViewerClick::Act(WindowAction::Scope(ViewScope::WholePage))
        );
        // Inside but not on a button: nothing, and it goes nowhere else.
        let inside = click_at(
            viewer.rect.x + 30.0,
            viewer.rect.y + viewer.rect.height - 60.0,
        );
        assert_eq!(route(&inside).click, ViewerClick::Swallow);
        // Outside (page or panel): closes.
        assert_eq!(route(&click_at(4.0, 120.0)).click, ViewerClick::Close);
        assert_eq!(route(&click_at(1000.0, 400.0)).click, ViewerClick::Close);
        let escape = WindowInput {
            escape_pressed: true,
            ..WindowInput::default()
        };
        assert_eq!(route(&escape).click, ViewerClick::Close);
        // Wheel down (negative = down) / page down scroll the text.
        let wheel = WindowInput {
            scroll_y: -3.0,
            ..WindowInput::default()
        };
        assert_eq!(route(&wheel).scroll, 4);
        let page_down = WindowInput {
            page_down_pressed: true,
            ..WindowInput::default()
        };
        assert_eq!(route(&page_down).scroll, viewer.page_rows as isize);
        // The frame it opened on (nothing painted yet): Escape still works.
        assert_eq!(route_viewer_input(None, &escape).click, ViewerClick::Close);
    }

    fn typing(text: &str, enter: bool) -> WindowInput {
        WindowInput {
            typed: text.into(),
            enter_pressed: enter,
            ..WindowInput::default()
        }
    }

    fn paint_sites(sites: &mut Sites, origins: &[String]) {
        let painted = overlay::allowed_sites(
            &overlay::SitesInfo {
                origins,
                current: None,
                field: &sites.field,
                error: sites.error,
                hover: None,
            },
            overlay::page_area(900, 800),
        );
        sites.painted = Some((painted.buttons, painted.rect));
    }

    #[test]
    fn the_sites_field_takes_the_keys_and_adds_only_real_sites() {
        let list = vec!["http://127.0.0.1:8765".to_string()];
        let mut sites = Sites::default();
        // Typed text and Backspace edit the field (the address bar's rules).
        let route = |sites: &mut Sites, input: &WindowInput| route_sites_input(sites, &list, input);
        assert_eq!(
            route(&mut sites, &typing("localhost:30001", false)),
            SitesOutcome::Nothing
        );
        let back = WindowInput {
            backspace_pressed: true,
            ..WindowInput::default()
        };
        route(&mut sites, &back);
        assert_eq!(sites.field, "localhost:3000");
        // Garbage: refused with a reason, the text stays to fix.
        assert_eq!(route(&mut sites, &typing("", true)), SitesOutcome::Nothing);
        assert!(
            sites
                .error
                .is_some_and(|e| e.contains("http://localhost:3000"))
        );
        assert_eq!(sites.field, "localhost:3000");
        // Editing clears the error; a real site is normalized and added.
        sites.field.clear();
        assert_eq!(
            route(&mut sites, &typing("HTTP://LocalHost:3000/app?x=1", true)),
            SitesOutcome::Set(vec![
                "http://127.0.0.1:8765".into(),
                "http://localhost:3000".into()
            ])
        );
        assert!(sites.error.is_none());
        assert!(sites.field.is_empty());
        // Already there: refused, nothing set.
        assert_eq!(
            route(&mut sites, &typing("http://127.0.0.1:8765/", true)),
            SitesOutcome::Nothing
        );
        assert_eq!(sites.error, Some("Already allowed."));
        // Enter on an empty field does nothing; the field is capped.
        sites.field.clear();
        assert_eq!(route(&mut sites, &typing("", true)), SitesOutcome::Nothing);
        route(&mut sites, &typing(&"x".repeat(500), false));
        assert_eq!(sites.field.chars().count(), overlay::SITES_FIELD_MAX);
    }

    #[test]
    fn the_sites_dialog_is_modal_removes_by_row_and_closes() {
        let list = vec![
            "http://127.0.0.1:8765".to_string(),
            "http://localhost:8765".to_string(),
        ];
        let mut sites = Sites::default();
        paint_sites(&mut sites, &list);
        let (buttons, rect) = sites.painted.clone().unwrap();
        let at = |action: overlay::WindowAction| {
            let b = buttons
                .iter()
                .find(|b| b.action == overlay::PanelAction::Window(action))
                .unwrap();
            click_at(b.rect.x + 2.0, b.rect.y + 2.0)
        };
        assert_eq!(
            route_sites_input(&mut sites, &list, &at(overlay::WindowAction::RemoveSite(1))),
            SitesOutcome::Set(vec!["http://127.0.0.1:8765".into()])
        );
        // Removing the last one = any site.
        assert_eq!(
            route_sites_input(
                &mut sites,
                &list[..1],
                &at(overlay::WindowAction::RemoveSite(0))
            ),
            SitesOutcome::Set(Vec::new())
        );
        // No Add button while the field is empty.
        assert!(
            !buttons
                .iter()
                .any(|b| b.action == overlay::PanelAction::Window(overlay::WindowAction::AddSite))
        );
        // Inside, not on a button: swallowed. Outside, ×, Escape: close.
        let inside = click_at(rect.x + 4.0, rect.y + rect.height - 8.0);
        assert_eq!(
            route_sites_input(&mut sites, &list, &inside),
            SitesOutcome::Nothing
        );
        assert_eq!(
            route_sites_input(&mut sites, &list, &click_at(4.0, 700.0)),
            SitesOutcome::Close
        );
        assert_eq!(
            route_sites_input(
                &mut sites,
                &list,
                &at(overlay::WindowAction::CloseAllowedSites)
            ),
            SitesOutcome::Close
        );
        let escape = WindowInput {
            escape_pressed: true,
            ..WindowInput::default()
        };
        assert_eq!(
            route_sites_input(&mut sites, &list, &escape),
            SitesOutcome::Close
        );
        // The menu row opens it (no longer greyed out).
        let menu = painted(900.0);
        assert!(
            menu.0.iter().any(|b| b.action
                == overlay::PanelAction::Window(overlay::WindowAction::ShowAllowedSites))
        );
    }

    #[test]
    fn a_narrow_window_folds_the_panel_without_moving_the_agents_page() {
        let base = crate::worker::tests::serve_page();
        let (mut worker, _, link) =
            crate::worker::tests::worker_on(&base, mb_agent::ApproveMode::Ask);
        let (width, height) = (480, 816);
        let mut sheet = SheetState::default();
        let frame = |worker: &mut Worker, sheet: &mut SheetState| {
            compose(
                worker,
                &WindowInput::default(),
                (width, height),
                &mut View {
                    copied: false,
                    menu_open: false,
                    record_failed: false,
                    theme: overlay::ThemeChoice::Light,
                    hover: None,
                    sheet,
                    viewer: None,
                    sites: None,
                    clock_ms: 0,
                },
            )
        };
        let idle = frame(&mut worker, &mut sheet);
        // The page is the whole width, right under the unchanged chrome:
        // the agent's viewport and coordinates are those of a page of
        // that size (the bar lives in the tab strip, not over the page).
        let boxes_before = worker.browser().element_boxes();
        assert_eq!(
            worker.options().agent.viewport_width,
            800,
            "--viewport is untouched"
        );
        let bar = idle.owned[0];
        assert!(bar.y + bar.height <= mb_page::chrome::TAB_STRIP_HEIGHT);
        assert!(!sheet.open, "nothing to ask yet");
        assert_eq!(idle.owned.len(), 1);

        // A question opens the sheet by itself, from the bottom.
        let (reply, _rx) = tokio::sync::oneshot::channel();
        worker.submit(crate::worker::Job {
            request: crate::worker::Request::Click { id: link },
            reply,
        });
        let asking = frame(&mut worker, &mut sheet);
        assert!(sheet.open);
        let sheet_rect = asking.owned[1];
        assert_eq!(sheet_rect.y + sheet_rect.height, height as f32);
        assert!(sheet_rect.y > CHROME_HEIGHT);
        assert_eq!(worker.browser().element_boxes(), boxes_before);
        // Approve is in the sheet, and a click on it is the panel's.
        let approve = asking
            .buttons
            .iter()
            .find(|b| b.action == overlay::PanelAction::Answer(crate::worker::Answer::Approve))
            .unwrap();
        assert!(contains(
            &sheet_rect,
            (approve.rect.x + 2.0, approve.rect.y + 2.0)
        ));
        let click = click_at(approve.rect.x + 2.0, approve.rect.y + 2.0);
        assert_eq!(
            route_panel_input(&asking.owned, &asking.buttons, &click),
            Some(Some(overlay::PanelAction::Answer(
                crate::worker::Answer::Approve
            )))
        );
        // Over the sheet but not on a button: still not the page's.
        let blank = click_at(2.0, sheet_rect.y + sheet_rect.height - 2.0);
        assert_eq!(
            route_panel_input(&asking.owned, &asking.buttons, &blank),
            Some(None)
        );
        // Above the sheet: the page's.
        assert_eq!(
            route_panel_input(&asking.owned, &asking.buttons, &click_at(40.0, 200.0)),
            None
        );
        // The bar folds it; it stays folded while the same question waits.
        let on_bar = click_at(bar.x + 4.0, bar.y + 4.0);
        assert_eq!(
            route_panel_input(&asking.owned, &asking.buttons, &on_bar),
            Some(Some(overlay::PanelAction::Window(
                overlay::WindowAction::ToggleSheet
            )))
        );
        sheet.open = false;
        let folded = frame(&mut worker, &mut sheet);
        assert!(!sheet.open);
        assert_eq!(folded.owned.len(), 1);
    }

    #[test]
    fn whole_page_shows_everything_but_issues_no_ids() {
        let base = crate::worker::tests::serve_page();
        let (mut worker, _, _) =
            crate::worker::tests::worker_on(&base, mb_agent::ApproveMode::Auto);
        let reply = worker.process(&worker::Request::Navigate {
            url: format!("{base}/long"),
        });
        let worker::Reply::Observation { browser, page } = reply else {
            panic!("navigate");
        };
        assert!(!page.contains("Far away"), "below the first screen");
        let navigated = (browser, page);
        let mut viewer = Viewer {
            scope: overlay::ViewScope::WholePage,
            ..Viewer::default()
        };
        paint_viewer(&mut worker, &mut viewer, overlay::page_area(800, 696), None);
        let (_, whole) = viewer.shown.clone().unwrap();
        let line = whole.lines().find(|l| l.contains("Far away")).unwrap();
        let id = line[1..line.find(']').unwrap()].to_string();
        // The agent was never shown it: still not a valid id for it.
        let reply = worker.process(&worker::Request::Click { id });
        let worker::Reply::Error(report) = reply else {
            panic!("an id the agent never saw must not work");
        };
        assert_eq!(report.code, "stale_element");
        assert!(report.observation.is_none());
        // On screen = exactly what the agent got last (the navigate; the
        // error carried no observation), not the snapshot.
        viewer.scope = overlay::ViewScope::OnScreen;
        paint_viewer(&mut worker, &mut viewer, overlay::page_area(800, 696), None);
        assert_eq!(viewer.shown, Some(navigated));
    }

    fn on_page(press: bool, came: Instant) -> WindowInput {
        WindowInput {
            left_mouse_pressed: press,
            left_mouse_held: press,
            mouse_position: Some((10.0, CHROME_HEIGHT + 10.0)),
            came: Some(came),
            ..WindowInput::default()
        }
    }

    fn page(document: u64, acts: u64) -> worker::Picture {
        worker::Picture {
            document,
            frames: BTreeSet::new(),
            focus: (0, None),
            address_bar: false,
            acts,
        }
    }

    fn typed(came: Instant) -> WindowInput {
        WindowInput {
            typed: "a".into(),
            enter_pressed: true,
            scroll_y: 1.0,
            ..on_page(false, came)
        }
    }

    /// (press, keys) of `input` that get to `page`.
    fn left(person: &mut Person, mut input: WindowInput, page: worker::Picture) -> (bool, bool) {
        person.let_go_early(&mut input, &page, &[]);
        (input.left_mouse_pressed, has_keys(&input))
    }

    #[test]
    fn what_was_pressed_on_the_page_before_does_not_go_to_the_next() {
        let before = Instant::now() - Duration::from_secs(3);
        let mut person = Person::default();
        person.sees(page(1, 0));
        // A call did something that isn't shown yet: a click is let go, and what
        // is typed after it, until one that counts.
        let now = Instant::now();
        assert_eq!(left(&mut person, typed(now), page(1, 1)), (false, true));
        assert_eq!(
            left(&mut person, on_page(true, now), page(1, 1)),
            (false, false)
        );
        assert_eq!(left(&mut person, typed(now), page(1, 1)), (false, false));
        // The same once it is, however long the click waited.
        person.sees(page(1, 1));
        let mut go = |input| left(&mut person, input, page(1, 1));
        assert_eq!(go(on_page(true, Instant::now())), (true, false));
        assert_eq!(go(on_page(true, before)), (false, false));
        assert_eq!(go(typed(Instant::now())), (false, false));
        // Who then waits sees where they are.
        let later = Instant::now() + Duration::from_millis(1_100);
        assert_eq!(go(typed(later)), (false, true));
        assert_eq!(go(on_page(true, before)), (false, false));
        // The address bar is where it was.
        let toolbar = WindowInput {
            mouse_position: Some((300.0, CHROME_HEIGHT - 10.0)),
            ..on_page(true, before)
        };
        assert_eq!(go(toolbar), (true, false));
        assert_eq!(go(typed(before)), (false, true));
    }

    #[test]
    fn who_goes_to_another_tab_types_there() {
        let mut person = Person::default();
        let shows = |person: &mut Person, page, tab| {
            person.sees(page);
            person.is_in(tab, |_| true);
        };
        let keys = |person: &mut Person, page| {
            left(
                person,
                WindowInput {
                    enter_pressed: false,
                    ..typed(Instant::now())
                },
                page,
            )
            .1
        };
        shows(&mut person, page(1, 0), 1);
        assert!(keys(&mut person, page(1, 0)));
        // They go to one they have not seen: before it is shown, and after.
        person.goes_to(2, &page(2, 0));
        assert!(keys(&mut person, page(2, 0)));
        shows(&mut person, page(2, 0), 2);
        assert!(keys(&mut person, page(2, 0)));
        // And back. (A call did something in the other.)
        shows(&mut person, page(2, 1), 2);
        person.goes_to(1, &page(1, 1));
        assert!(keys(&mut person, page(1, 1)));
        shows(&mut person, page(1, 1), 1);
        assert!(keys(&mut person, page(1, 1)));
        // Not in a page that came there since they saw it.
        person.goes_to(2, &page(3, 1));
        assert!(!keys(&mut person, page(3, 1)));
        // Nor if a call brought the tab up.
        let mut person = Person::default();
        shows(&mut person, page(1, 0), 1);
        assert!(keys(&mut person, page(1, 0)));
        shows(&mut person, page(2, 1), 2);
        assert!(!keys(&mut person, page(2, 1)));
    }

    #[test]
    fn what_was_typed_for_the_page_before_does_not_go_to_the_next() {
        let mut person = Person::default();
        person.sees(page(1, 0));
        let early = Instant::now();
        // It landed by itself: no call did anything.
        let mut go = |input| left(&mut person, input, page(2, 0));
        assert_eq!(go(on_page(true, early)), (false, false));
        assert_eq!(go(typed(early)), (false, false));
        person.sees(page(2, 0));
        // The rest of what they were typing as it went; not what they type once
        // they see it. Back is no text.
        let after = |ms| Instant::now() + Duration::from_millis(ms);
        let mut go = |input| left(&mut person, input, page(2, 0));
        assert_eq!(go(typed(after(500))), (false, false));
        assert_eq!(go(typed(after(1_100))), (false, true));
        assert_eq!(go(typed(after(0))), (false, true));
        let mut back = WindowInput {
            back_pressed: true,
            ..on_page(false, after(0))
        };
        person.let_go_early(&mut back, &page(2, 0), &[]);
        assert!(back.back_pressed);
        // In the address bar it stays theirs.
        let bar = |acts, address_bar| worker::Picture {
            address_bar,
            ..page(3, acts)
        };
        assert_eq!(left(&mut person, typed(early), bar(0, true)), (false, true));
        // Not once a call took them out of it; they may leave it themselves.
        let mut there = Person::default();
        there.sees(bar(0, true));
        assert_eq!(left(&mut there, typed(early), bar(0, false)), (false, true));
        assert_eq!(
            left(&mut there, typed(early), bar(1, false)),
            (false, false)
        );
        // Nor the rest of what they typed there, though that has been shown.
        for enter in [false, true] {
            let mut there = Person::default();
            there.sees(bar(0, true));
            let mut word = typed(Instant::now());
            word.enter_pressed = enter;
            assert_eq!(left(&mut there, word, bar(0, true)), (false, true));
            there.sees(bar(1, false));
            let later = typed(after(300));
            assert_eq!(left(&mut there, later, bar(1, false)), (false, enter));
            let later = typed(after(1_500));
            assert_eq!(left(&mut there, later, bar(1, false)), (false, true));
        }
        // Escape is a key for what has the focus too.
        let mut escape = WindowInput {
            escape_pressed: true,
            ..on_page(false, early)
        };
        person.let_go_early(&mut escape, &page(3, 0), &[]);
        assert!(!escape.escape_pressed);
        person.nowhere = None;
        // A call took the focus; Korean the same. That the input method went off
        // is nobody typing.
        let elsewhere = worker::Picture {
            focus: (0, Some(mb_page::dom::NodeId::from_raw(7))),
            ..page(2, 1)
        };
        let ime = |event| WindowInput {
            ime: vec![event],
            ..on_page(false, early)
        };
        let mut off = ime(ImeEvent::Disabled);
        assert!(!person.let_go_early(&mut off, &elsewhere, &[]));
        assert!(off.ime.len() == 1 && person.nowhere.is_none());
        let mut korean = ime(ImeEvent::Commit("한".into()));
        assert!(person.let_go_early(&mut korean, &elsewhere, &[]));
        assert!(korean.ime.is_empty());
    }

    #[test]
    fn a_new_document_in_a_frame_is_another_page_where_it_shows() {
        let with = |serial: u32, focus: u32| worker::Picture {
            frames: BTreeSet::from([serial]),
            focus: (focus, None),
            ..page(1, 0)
        };
        let mut person = Person::default();
        person.sees(with(1, 0));
        let early = Instant::now();
        let press = |person: &mut Person, under: &[u32], came| {
            let mut input = on_page(true, came);
            person.let_go_early(&mut input, &with(2, 0), under);
            input.left_mouse_pressed
        };
        assert!(!press(&mut person, &[2], early));
        assert!(press(&mut person, &[], early));
        person.sees(with(2, 0));
        assert!(!press(&mut person, &[2], early));
        assert!(press(&mut person, &[2], Instant::now()));
        // And for the keys if they are in it.
        assert_eq!(left(&mut person, typed(early), with(3, 0)), (false, true));
        assert_eq!(left(&mut person, typed(early), with(3, 3)), (false, false));
        person.sees(with(3, 3));
        assert_eq!(left(&mut person, typed(early), with(3, 3)), (false, false));
    }

    #[test]
    fn the_persons_press_comes_before_a_call() {
        let mut person = Person::default();
        let now = Instant::now();
        let held = WindowInput {
            left_mouse_pressed: false,
            ..on_page(true, now)
        };
        assert!(person.goes_first(&on_page(true, now), true));
        // (Not for as long as it is held.)
        assert!(!person.goes_first(&held, true));
        assert!(person.goes_first(&on_page(false, now), true));
        assert!(!person.goes_first(&on_page(false, now), true));
        // In a tab of theirs nothing waits for it; and nobody types for ever.
        assert!(!person.goes_first(&on_page(true, now), false));
        assert!(person.goes_first(&on_page(false, now), true));
        person.first = Some(now - PERSON_FIRST);
        assert!(!person.goes_first(&on_page(true, now), true));
    }

    #[test]
    fn a_question_over_the_step_they_folded_opens_the_sheet() {
        let page = "<input type=password aria-label=Password>
            <form id=f method=post action='/order'></form><script>
            setTimeout(() => document.getElementById('f').submit(), 1500);</script>";
        let (base, _) = worker::tests::tabs::serve(Box::leak(Box::new([("/", page)])));
        let of = worker::tests::worker_on(&worker::tests::serve_page(), mb_agent::ApproveMode::Ask);
        let mut options = of.0.options().clone();
        options.agent.clock = mb_agent::ClockMode::System;
        let mut worker = Worker::in_window(options);
        let began = Instant::now();
        let mut sheet = SheetState::default();
        let mut look = |worker: &mut Worker, fold: bool| {
            sheet.open &= !fold;
            worker.follow_tabs();
            let mut view = View {
                copied: false,
                menu_open: false,
                record_failed: false,
                theme: overlay::ThemeChoice::Light,
                hover: None,
                sheet: &mut sheet,
                viewer: None,
                sites: None,
                clock_ms: began.elapsed().as_millis() as u64,
            };
            compose(worker, &WindowInput::default(), (480, 816), &mut view);
            worker.after_frame();
            worker.tick();
            std::thread::sleep(Duration::from_millis(5));
            sheet.open
        };
        let call = |worker: &mut Worker, request| {
            let (reply, rx) = tokio::sync::oneshot::channel();
            worker.submit(Job { request, reply });
            rx
        };
        look(&mut worker, false);
        let url = format!("{base}/");
        call(&mut worker, worker::Request::Navigate { url });
        look(&mut worker, false);
        let boxes = worker.browser().element_boxes();
        let field = boxes.iter().find(|e| e.name == "Password").unwrap().id;
        let request = worker::Request::Type {
            id: mb_agent::id_text(field),
            text: "x".into(),
            clear: false,
            submit: false,
        };
        let _rx = call(&mut worker, request);
        assert!(look(&mut worker, false) && worker.person_has_step());
        assert!(!look(&mut worker, true));
        while !worker.asks_alone() {
            assert!(!look(&mut worker, false));
        }
        assert!(look(&mut worker, false));
        // Folded again, it stays so, also back at the step.
        assert!(!look(&mut worker, true) && !look(&mut worker, false));
        worker.answer(worker::Answer::Deny);
        assert!(worker.person_has_step() && !look(&mut worker, false));
    }

    #[test]
    fn a_sheet_for_a_question_folds_on_the_way_to_their_own_tab() {
        use mb_page::input::TabKey;
        let base = crate::worker::tests::serve_page();
        let (mut worker, _, link) =
            crate::worker::tests::worker_on(&base, mb_agent::ApproveMode::Ask);
        worker.browser().open_window();
        let url = worker.browser().state().address().unwrap();
        worker.browser().open_tab(&url).unwrap();
        worker.browser().select_tab(1).unwrap();
        let (reply, _rx) = tokio::sync::oneshot::channel();
        worker.submit(Job {
            request: worker::Request::Click { id: link },
            reply,
        });
        assert!(worker.waiting().is_some());
        let mut sheet = SheetState::default();
        let fold = std::cell::Cell::new(false);
        let mut look = |tab: TabKey| {
            sheet.open &= !fold.take();
            let mut input = WindowInput {
                tab_key: Some(tab),
                ..WindowInput::default()
            };
            worker.browser().route(&mut input);
            worker.follow_tabs();
            let mut view = View {
                copied: false,
                menu_open: false,
                record_failed: false,
                theme: overlay::ThemeChoice::Light,
                hover: None,
                sheet: &mut sheet,
                viewer: None,
                sites: None,
                clock_ms: 0,
            };
            let composed = compose(&mut worker, &input, (480, 816), &mut view);
            worker.after_frame();
            (composed.card().is_some(), sheet.open)
        };
        assert_eq!(look(TabKey::New), (false, false));
        assert_eq!(look(TabKey::Nth(1)), (true, true));
        // By way of another tab of the agent's.
        look(TabKey::Nth(2));
        assert_eq!(look(TabKey::Nth(3)), (false, false));
        assert_eq!(look(TabKey::Nth(1)), (true, true));
        // One folded in that other tab is for the one there.
        look(TabKey::Nth(2));
        fold.set(true);
        assert!(!look(TabKey::Nth(2)).1);
        assert_eq!(look(TabKey::Nth(1)), (true, true));
    }

    #[test]
    fn nothing_of_the_agents_is_painted_over_a_tab_of_the_persons() {
        let base = crate::worker::tests::serve_page();
        let (mut worker, _, link) =
            crate::worker::tests::worker_on(&base, mb_agent::ApproveMode::Ask);
        worker.browser().open_window();
        let (reply, _rx) = tokio::sync::oneshot::channel();
        worker.submit(Job {
            request: worker::Request::Click { id: link },
            reply,
        });
        // Wide and narrow: (texts, answers, a way to the agent's tab).
        let mut sheet = SheetState::default();
        let mut look = |worker: &mut Worker, width: usize, tab: Option<mb_page::input::TabKey>| {
            let mut input = WindowInput {
                tab_key: tab,
                ..WindowInput::default()
            };
            worker.browser().route(&mut input);
            worker.follow_tabs();
            let mut view = View {
                copied: false,
                menu_open: false,
                record_failed: false,
                theme: overlay::ThemeChoice::Light,
                hover: None,
                sheet: &mut sheet,
                viewer: None,
                sites: None,
                clock_ms: 0,
            };
            let composed = compose(worker, &input, (width, 816), &mut view);
            worker.after_frame();
            let card = composed.card().is_some();
            let back = overlay::PanelAction::Window(overlay::WindowAction::ShowAgentTab);
            let back = composed.buttons.iter().any(|b| b.action == back);
            let mut words = String::new();
            for command in &composed.commands {
                if let DisplayCommand::Text(text) = command {
                    words.push_str(&text.text);
                    words.push('\n');
                }
            }
            (words, card, back, sheet.open)
        };
        use mb_page::input::TabKey;
        let (words, card, back, _) = look(&mut worker, 1140, None);
        assert!(card && !back && words.contains("Agent attached"), "{words}");
        let (words, card, back, _) = look(&mut worker, 1140, Some(TabKey::New));
        assert!(!card && back, "{words}");
        assert!(words.contains("Your tab") && words.contains("It needs an answer from you"));
        assert!(!words.contains("Agent attached") && !words.contains("The agent wants"));
        // Narrow: the bar says it; the sheet doesn't come up over their page.
        let (words, card, _, open) = look(&mut worker, 480, None);
        assert!(!card && !open && words.contains("Needs you"), "{words}");
        let (_, card, _, open) = look(&mut worker, 480, Some(TabKey::Nth(1)));
        assert!(card && open);
        // Nor does it stay there from before.
        for (tab, shown) in [(2, false), (1, true)] {
            let (_, card, _, open) = look(&mut worker, 480, Some(TabKey::Nth(tab)));
            assert_eq!((card, open), (shown, shown));
        }
        // What they do over their own page opens it there, until they fold it.
        look(&mut worker, 480, Some(TabKey::Nth(2)));
        worker.pause();
        for _ in 0..3 {
            let (_, card, back, open) = look(&mut worker, 480, None);
            assert_eq!((card, back, open), (false, true, true));
        }
        // Back there, the question comes up again, paused or not.
        for (tab, shown) in [(1, true), (2, false), (1, true)] {
            let (_, card, _, open) = look(&mut worker, 480, Some(TabKey::Nth(tab)));
            assert_eq!((card, open), (shown, shown));
        }
    }

    #[test]
    fn a_second_click_on_a_card_presses_nothing_that_comes_up_there() {
        let base = crate::worker::tests::serve_page();
        let (mut worker, _, link) =
            crate::worker::tests::worker_on(&base, mb_agent::ApproveMode::Ask);
        let (reply, _rx) = tokio::sync::oneshot::channel();
        worker.submit(Job {
            request: worker::Request::Click { id: link },
            reply,
        });
        worker.answer(worker::Answer::TakeOver);
        let mut sheet = SheetState::default();
        let mut look = |worker: &mut Worker| {
            let mut view = View {
                copied: false,
                menu_open: false,
                record_failed: false,
                theme: overlay::ThemeChoice::Light,
                hover: None,
                sheet: &mut sheet,
                viewer: None,
                sites: None,
                clock_ms: 0,
            };
            compose(worker, &WindowInput::default(), (480, 816), &mut view)
        };
        let card = look(&mut worker).card().unwrap();
        std::thread::sleep(Duration::from_millis(1_050));
        worker.answer(worker::Answer::WontDo);
        assert!(worker.waiting().is_none());
        let after = look(&mut worker);
        let forget = overlay::PanelAction::Control(overlay::Control::ForgetRefusal);
        let forget = after.buttons.iter().find(|b| b.action == forget).unwrap();
        let input = WindowInput {
            mouse_position: Some((
                forget.rect.x + forget.rect.width / 2.0,
                forget.rect.y + forget.rect.height / 2.0,
            )),
            left_mouse_pressed: true,
            ..WindowInput::default()
        };
        // It is where "I won't do it" was.
        assert!(meant_for_card(Some((card, Instant::now())), &input));
        let before = Instant::now().checked_sub(CARD_GHOST).unwrap();
        assert!(!meant_for_card(Some((card, before)), &input));
    }
}
