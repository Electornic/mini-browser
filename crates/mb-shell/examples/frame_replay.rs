// Headless frame-time replay (round 5.5 stage 6): what a person does in
// the mb-shell window — open a page, click a text field, type Korean
// through the input method, scroll with a trackpad — replayed without a
// window, timing every frame the way the shell builds it:
// `BrowserState::display_list` then `window::Canvas::paint` (damage-only
// raster at the window's scale), with the wall clock driving the caret
// and the page's timers like the shell's `next_frame_delay` wake-ups.
//
//   MB_NET_CACHE=$PWD/compat-cache/net MB_NET_CACHE_OFFLINE=1 \
//     cargo run --release -p mb-shell --example frame_replay -- \
//     https://www.naver.com/ '#query' 안녕하세요
//
// Arguments: URL, a CSS selector for the field to click (its box comes
// from the page's own `getBoundingClientRect`), and the text — Hangul
// syllables are typed as a 2-set Korean IME delivers them (preedit per
// jamo, commit when the next syllable starts). Enter is never pressed.
// SELECTOR `-` skips the click and the typing (scroll only).
// MB_REPLAY_LIST=1 lists every frame over 16.7 ms.
// MB_REPLAY_NO_POINTER=1 scrolls with no pointer over the page (a
// what-if: no hover change while the content moves — not something a
// person's wheel can do).
// The page loads the way mb-shell's start URL does (`state::initial_state`
// — since round 7 0a the navigation's install, `<link>` sheets included;
// round 7's baselines are measured this way). MB_REPLAY_SHELL_LOAD=1 builds
// it the way the start URL did before 0a — the joined `stylesheet` only, no
// linked sheets — to compare with round 5.5's numbers.
// "first paint" = the load (fetch + parse + scripts, before any frame) +
// the first frame; with MB_NET_CACHE_DELAY_MS (round 7 0d) the load pays a
// round trip per request. Images arrive after the first paint as in
// mb-shell (round 7 4b — "images in" says when); MB_REPLAY_ALL_IMAGES=1
// loads them first, as before. MB_REPLAY_OPEN_ONLY=1 stops after the open
// phase.
// MB_REPLAY_MUTATIONS=1 records the page's own DOM changes (a
// MutationObserver) through the typing and the scroll and prints them by
// kind after each — what makes a frame restyle besides our own edits.
// MB_REPLAY_SCALE (default 2 — a Retina display) and MB_PROFILE=1 (span
// lines; each frame is preceded by `[replay] frame N <phase>`) as usual.
// Round 8 0a·0b: the table counts frames over 50 ms and their sum (the
// scroll metric — p95 flips with the number of spikes); MB_REPLAY_LIST
// shows how each slow frame got its view (`whole`/`value`/`reused`, why
// the cache missed, style·layout·tables·paint·links ms) and, with
// MB_VIEW_DIFF=1, what the rebuild changed — restyled boxes, the
// properties and whether all were paint-only, boxes that moved.
// Round 9 0b: with MB_VIEW_DIFF=1, a change with no boundary above it
// names its nearest ancestors and the boundary rules each fails (`why …`
// on the frame's line), and the summary counts those rules over the frames
// after the page opened — with the ones an ancestor fails alone ("one rule
// away").
// Round 9 1a: a built view's line says what first made the change log
// opaque since the last view (`log opaque: touch at <file>:<line>` — the
// caller of the document method that touched — or `over 64 attributes`),
// and the summary counts them after the page opened.
// MB_INCREMENTAL_CHECK=1 builds every fast-path frame whole too and counts
// the differences (round 8 D5).
// MB_REPLAY_WINDOW=WxH (round 8 4b′, default 800x600 — mb-shell's window)
// sets the window in CSS px: enwiki's table of contents is a closed
// dropdown at 800 and a sidebar from 1120.
// A view a rebuild let go of is freed on a second thread, as mb-shell does
// since round 8 1d′: "freed" is what the frame's thread still pays (handing
// it over), "freed off the frame" what the second thread took.
// MB_REPLAY_FREE_INLINE=1 frees it on the frame's thread, as round 8 1d.
// Not a test: wall-clock numbers, for a person to read.

use std::time::{Duration, Instant};

use mb_page::input::{ImeEvent, WindowInput};
use mb_page::state::{BrowserState, initial_state_with, install_fonts};
use mb_shell::window::Canvas;

/// The window in CSS px — `MB_REPLAY_WINDOW=WxH`, else mb-shell's 800×600.
fn window() -> (usize, usize) {
    static WINDOW: std::sync::OnceLock<(usize, usize)> = std::sync::OnceLock::new();
    *WINDOW.get_or_init(|| {
        std::env::var("MB_REPLAY_WINDOW")
            .ok()
            .map(|value| {
                parse_window(&value).unwrap_or_else(|| {
                    panic!("MB_REPLAY_WINDOW={value}: expected WxH, e.g. 1280x800")
                })
            })
            .unwrap_or((800, 600))
    })
}

fn parse_window(value: &str) -> Option<(usize, usize)> {
    let (w, h) = value.trim().split_once(['x', 'X'])?;
    let (w, h) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

fn width() -> usize {
    window().0
}

fn height() -> usize {
    window().1
}
const FRAME_BUDGET_MS: f64 = 1000.0 / 60.0;

struct Sample {
    phase: &'static str,
    input: bool,
    display_list_ms: f64,
    raster_ms: f64,
    total_ms: f64,
    /// Share of the window's pixels rastered (0 none … 1 full) —
    /// `Canvas::report`.
    damage: f32,
    /// How the frame got its view, and what that took (round 8 0a).
    view: String,
    /// How a partial layout went, when the frame tried one (round 8 4b).
    partial: Option<mb_page::view::PartialOutcome>,
    /// How a style pass started from the last one went (round 8 3단계).
    restyle: Option<mb_page::style::Restyle>,
    /// What first made the change log opaque before a built view (round
    /// 9 1a).
    log_opaque: Option<String>,
    /// Freeing the view a rebuild let go of, after the frame (round 8 1d
    /// — the shell drops it once the frame is presented; not in
    /// `total_ms`). `None` when nothing was retired.
    freed_ms: Option<f64>,
    /// With MB_VIEW_DIFF=1, each changed box the frame found no boundary
    /// above (round 9 0b).
    unbounded: Vec<Unbounded>,
}

/// Why one changed box found no layout boundary above it (round 9 0b):
/// the rules its nearest ancestors fail, and those an ancestor fails alone
/// (one rule away from being its boundary).
struct Unbounded {
    why: std::collections::BTreeSet<&'static str>,
    one_away: std::collections::BTreeSet<&'static str>,
}

fn unbounded(browser: &BrowserState) -> Vec<Unbounded> {
    let report = browser.last_view_report();
    let Some(changes) = &report.changes else {
        return Vec::new();
    };
    changes
        .boundaries
        .misses
        .values()
        .map(|misses| Unbounded {
            why: misses.iter().flat_map(|m| m.why.iter().copied()).collect(),
            one_away: misses
                .iter()
                .filter(|m| m.why.len() == 1)
                .map(|m| m.why[0])
                .collect(),
        })
        .collect()
}

const SPIKE_MS: f64 = 50.0;

struct Replay {
    browser: BrowserState,
    canvas: Canvas,
    scale: f32,
    start: Instant,
    font_count: usize,
    mouse: Option<(f32, f32)>,
    left_held: bool,
    samples: Vec<Sample>,
    /// Ms after the load when deferred images landed (round 7 4b).
    images_in: Option<f64>,
    /// The second thread that frees retired views, as mb-shell's
    /// `view-free` (round 8 1d′); `None` with MB_REPLAY_FREE_INLINE=1.
    freer: Option<Freer>,
}

/// Frees views off the frame's thread and keeps how long each took.
struct Freer {
    views: Option<std::sync::mpsc::Sender<mb_page::view::DocumentView>>,
    thread: Option<std::thread::JoinHandle<Vec<f64>>>,
}

impl Freer {
    fn start() -> Self {
        let (views, freeing) = std::sync::mpsc::channel::<mb_page::view::DocumentView>();
        let thread = std::thread::Builder::new()
            .name("view-free".into())
            .spawn(move || {
                freeing
                    .into_iter()
                    .map(|view| {
                        let started = Instant::now();
                        drop(view);
                        ms(started.elapsed())
                    })
                    .collect()
            })
            .expect("view-free thread");
        Freer {
            views: Some(views),
            thread: Some(thread),
        }
    }

    /// Hands `view` to the thread, or frees it here if the thread is gone.
    fn hand_over(&self, view: mb_page::view::DocumentView) {
        if let Some(views) = &self.views
            && let Err(unsent) = views.send(view)
        {
            drop(unsent.0);
        }
    }

    /// Waits for the thread and returns each view's freeing time.
    fn finish(&mut self) -> Vec<f64> {
        self.views = None;
        self.thread
            .take()
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default()
    }
}

impl Replay {
    /// Stops the freeing thread once it has freed what it was handed.
    fn finish_freeing(&mut self) -> Vec<f64> {
        self.freer.as_mut().map(Freer::finish).unwrap_or_default()
    }

    fn clock_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    /// One shell frame (`mb-shell/src/main.rs`), timed. Returns when the
    /// page wants the next one without input.
    fn frame(&mut self, phase: &'static str, mut input: WindowInput) -> Option<Duration> {
        let moved = input.mouse_position.is_some() && input.mouse_position != self.mouse;
        let has_input =
            moved || input.left_mouse_pressed || !input.ime.is_empty() || input.scroll_y != 0.0;
        input.mouse_position = input.mouse_position.or(self.mouse);
        input.left_mouse_held = self.left_held;
        self.mouse = input.mouse_position;
        eprintln!("[replay] frame {} {phase}", self.samples.len());
        if self.browser.font_data.len() != self.font_count {
            install_fonts(&self.browser.font_data);
            self.font_count = self.browser.font_data.len();
        }
        let started = Instant::now();
        let clock = self.clock_ms();
        self.browser.set_caret_clock(clock);
        let images_pending = self.browser.has_deferred_loads();
        let scene = self.browser.display_scene(width(), height(), &input);
        if images_pending && !self.browser.has_deferred_loads() {
            self.images_in = Some(ms(started - self.start));
        }
        let listed = Instant::now();
        let built = self.clock_ms();
        self.browser.set_frame_built_clock(built);
        let (w, h) = (
            (width() as f32 * self.scale) as usize,
            (height() as f32 * self.scale) as usize,
        );
        self.canvas.paint_scene(&scene, w, h, self.scale);
        let _ = self.browser.ime_request();
        let done = Instant::now();
        let freed_ms = self.browser.take_retired_view().map(|retired| {
            let freeing = Instant::now();
            // As mb-shell: an unshared view goes to the second thread; a
            // shared one, or with no thread, is dropped here.
            match (std::rc::Rc::try_unwrap(retired), &self.freer) {
                (Ok(view), Some(freer)) => freer.hand_over(view),
                (Ok(view), None) => drop(view),
                (Err(shared), _) => drop(shared),
            }
            ms(freeing.elapsed())
        });
        // How much of the window was rastered (a scroll's blit moves the
        // rest).
        let damage = self.canvas.report().rastered as f32 / (w * h) as f32;
        let view = describe_view(&self.browser);
        let partial = self.browser.last_view_report().partial;
        let restyle = self.browser.last_view_report().restyle;
        let log_opaque = self.browser.last_view_report().log_opaque.clone();
        let unbounded = unbounded(&self.browser);
        self.samples.push(Sample {
            phase,
            input: has_input,
            display_list_ms: ms(listed - started),
            raster_ms: ms(done - listed),
            total_ms: ms(done - started),
            damage,
            view,
            partial,
            restyle,
            log_opaque,
            freed_ms,
            unbounded,
        });
        self.browser.next_frame_delay(self.clock_ms())
    }

    /// No input for `span`: frames only when the page asks (caret blink,
    /// timers), like the shell sleeping on `ControlFlow::WaitUntil`.
    fn idle(&mut self, phase: &'static str, span: Duration) {
        let until = Instant::now() + span;
        loop {
            let now = Instant::now();
            if now >= until {
                return;
            }
            match self.frame(phase, WindowInput::default()) {
                Some(delay) => std::thread::sleep(delay.min(until - now)),
                None => {
                    std::thread::sleep(until - now);
                    return;
                }
            }
        }
    }

    fn input(&mut self, phase: &'static str, input: WindowInput, then: Duration) {
        let _ = self.frame(phase, input);
        self.idle(phase, then);
    }
}

impl Replay {
    /// Read page state for the report (not timed).
    fn probe(&mut self, source: &str) -> String {
        self.browser
            .js
            .execute(source)
            .unwrap_or_else(|e| format!("probe error: {e}"))
    }
}

/// `whole document 12.0 = style 3.1 + layout 7.2 + tables 0.4 + paint 1.1 +
/// links 0.2 | restyled 3 (layout) font-weight 2, color 1; moved 14; e.g.
/// li#toc-a.vector-toc-list-item`.
fn describe_view(browser: &BrowserState) -> String {
    let report = browser.last_view_report();
    let Some(path) = report.path else {
        return String::new();
    };
    let mut out = path.name().to_string();
    if let Some(cause) = report.cause {
        out.push(' ');
        out.push_str(cause.name());
    }
    if let Some(t) = report.times {
        out.push_str(&format!(
            " {:.1} = style {:.1} + layout {:.1} + tables {:.1} + paint {:.1} + links {:.1}",
            t.total_ms(),
            t.style_ms,
            t.layout_ms,
            t.tables_ms,
            t.paint_ms,
            t.links_ms
        ));
    }
    match report.partial {
        Some(mb_page::view::PartialOutcome::Partial {
            boundaries,
            patched,
            sites,
        }) => out.push_str(&format!(
            " | partial layout: {boundaries} boundaries, {patched} boxes repainted, {sites} places"
        )),
        Some(mb_page::view::PartialOutcome::Whole(why)) => {
            out.push_str(&format!(" | partial layout no: {why}"))
        }
        None => {}
    }
    match report.restyle {
        Some(mb_page::style::Restyle::Partial { restyled }) => {
            out.push_str(&format!(" | partial style: {restyled} nodes matched"))
        }
        Some(mb_page::style::Restyle::Whole(why)) => {
            out.push_str(&format!(" | partial style no: {why}"))
        }
        None => {}
    }
    // Round 9 1a: what the change log couldn't read past.
    if let Some(opaque) = &report.log_opaque {
        out.push_str(&format!(" | log opaque: {opaque}"));
    }
    if let Some(changes) = &report.changes {
        let props: Vec<String> = changes
            .property_counts()
            .into_iter()
            .take(6)
            .map(|(name, n)| format!("{name} {n}"))
            .collect();
        out.push_str(&format!(
            " | restyled {} ({}) {}; moved {}; appeared {}; gone {}",
            changes.restyled.len(),
            if changes.paint_only() {
                "paint only"
            } else {
                "layout"
            },
            props.join(", "),
            changes.moved.len(),
            changes.appeared.len(),
            changes.disappeared.len()
        ));
        let named: Vec<String> = changes
            .restyled
            .keys()
            .take(3)
            .map(|key| browser.node_label(key.node))
            .collect();
        if !named.is_empty() {
            out.push_str(&format!("; e.g. {}", named.join(" ")));
        }
        // Where a partial layout could have started (round 8 4단계).
        let found = &changes.boundaries;
        if !changes.paint_only() {
            let at: Vec<String> = found
                .boundaries
                .iter()
                .take(3)
                .map(|key| browser.node_label(key.node))
                .collect();
            out.push_str(&format!(
                "; partial layout {} at [{}], unbounded {}, changed outside {}, broken {}",
                if found.would_hold() { "holds" } else { "no" },
                at.join(" "),
                found.unbounded.len(),
                found.changed_outside.len(),
                found.broken.len()
            ));
            // Why the first of them found none (round 9 0b): its nearest
            // ancestors, each with the rules it fails.
            if let Some((key, misses)) = found.misses.iter().next() {
                let chain: Vec<String> = misses
                    .iter()
                    .take(5)
                    .map(|m| format!("{} [{}]", browser.node_label(m.key.node), m.why.join(", ")))
                    .collect();
                out.push_str(&format!(
                    "; why {}: {}",
                    browser.node_label(key.node),
                    chain.join(" < ")
                ));
            }
        }
    }
    if let Some(Err(difference)) = &report.check {
        out.push_str(&format!(" | CHECK FAILED: {difference}"));
    }
    out
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// What a 2-set Korean IME sends per key for `text`: each jamo updates
/// the composition; a syllable is committed when the next one starts
/// (including when its final consonant moves on as the next initial).
fn ime_keys(text: &str) -> Vec<Vec<ImeEvent>> {
    const INITIALS: [char; 19] = [
        'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ',
        'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
    ];
    let preedit = |s: String| {
        let len = s.len();
        ImeEvent::Preedit(s, Some((len, len)))
    };
    let mut keys: Vec<Vec<ImeEvent>> = Vec::new();
    let syllables: Vec<char> = text.chars().collect();
    for (i, &c) in syllables.iter().enumerate() {
        let code = c as u32;
        if !(0xAC00..=0xD7A3).contains(&code) {
            keys.push(vec![ImeEvent::Commit(c.to_string())]);
            continue;
        }
        let index = code - 0xAC00;
        let (initial, medial, fin) = (index / 588, (index % 588) / 28, index % 28);
        let open = char::from_u32(0xAC00 + initial * 588 + medial * 28).unwrap();
        let mut steps = vec![INITIALS[initial as usize].to_string(), open.to_string()];
        if fin != 0 {
            steps.push(c.to_string());
        }
        for (k, step) in steps.into_iter().enumerate() {
            let mut events = Vec::new();
            // The first jamo of a syllable commits the previous one.
            if k == 0 && i > 0 {
                events.push(ImeEvent::Commit(syllables[i - 1].to_string()));
            }
            events.push(preedit(step));
            keys.push(events);
        }
    }
    keys
}

/// `off_frame`: what the second thread took to free each retired view.
fn summary(samples: &[Sample], off_frame: &[f64]) {
    let mut phases: Vec<&str> = Vec::new();
    for s in samples {
        if !phases.contains(&s.phase) {
            phases.push(s.phase);
        }
    }
    println!(
        "{:<8} {:<6} {:>6} {:>8} {:>8} {:>8} {:>7} {:>7} {:>8} {:>9} {:>11}",
        "phase",
        "frames",
        "count",
        "median",
        "p95",
        "max",
        "over16",
        "over50",
        "sum50",
        "list-med",
        "raster-med"
    );
    for phase in phases {
        for (kind, input) in [("input", true), ("other", false)] {
            let rows: Vec<&Sample> = samples
                .iter()
                .filter(|s| s.phase == phase && s.input == input)
                .collect();
            if rows.is_empty() {
                continue;
            }
            let pick = |f: &dyn Fn(&Sample) -> f64, q: f64| {
                let mut v: Vec<f64> = rows.iter().map(|s| f(s)).collect();
                v.sort_by(f64::total_cmp);
                v[((v.len() - 1) as f64 * q).round() as usize]
            };
            let over = rows.iter().filter(|s| s.total_ms > FRAME_BUDGET_MS).count();
            let spikes: Vec<f64> = rows
                .iter()
                .map(|s| s.total_ms)
                .filter(|&t| t > SPIKE_MS)
                .collect();
            println!(
                "{:<8} {:<6} {:>6} {:>8.1} {:>8.1} {:>8.1} {:>7} {:>7} {:>8.0} {:>9.1} {:>11.1}",
                phase,
                kind,
                rows.len(),
                pick(&|s| s.total_ms, 0.5),
                pick(&|s| s.total_ms, 0.95),
                pick(&|s| s.total_ms, 1.0),
                over,
                spikes.len(),
                spikes.iter().fold(0.0, |a, b| a + b),
                pick(&|s| s.display_list_ms, 0.5),
                pick(&|s| s.raster_ms, 0.5),
            );
        }
    }
    // Round 8 4b: the frames that tried a partial layout, and why the
    // others were laid out whole.
    let tried: Vec<mb_page::view::PartialOutcome> =
        samples.iter().filter_map(|s| s.partial).collect();
    if !tried.is_empty() {
        let mut whole: std::collections::BTreeMap<&str, usize> = Default::default();
        for outcome in &tried {
            if let mb_page::view::PartialOutcome::Whole(why) = outcome {
                *whole.entry(why).or_default() += 1;
            }
        }
        let partly = tried.iter().filter(|o| o.is_partial()).count();
        let why: Vec<String> = whole.iter().map(|(w, n)| format!("{w} {n}")).collect();
        println!(
            "partial layout (round 8 4b): {partly} of {} frames{}",
            tried.len(),
            if why.is_empty() {
                String::new()
            } else {
                format!(", whole: {}", why.join(", "))
            }
        );
    }
    // Round 8 3단계: the frames whose style pass started from the last
    // one, and why the others ran whole.
    let restyles: Vec<mb_page::style::Restyle> = samples.iter().filter_map(|s| s.restyle).collect();
    if !restyles.is_empty() {
        let mut whole: std::collections::BTreeMap<&str, usize> = Default::default();
        for outcome in &restyles {
            if let mb_page::style::Restyle::Whole(why) = outcome {
                *whole.entry(why).or_default() += 1;
            }
        }
        let partly = restyles.iter().filter(|o| o.is_partial()).count();
        let why: Vec<String> = whole.iter().map(|(w, n)| format!("{w} {n}")).collect();
        println!(
            "partial style (round 8 3): {partly} of {} frames{}",
            restyles.len(),
            if why.is_empty() {
                String::new()
            } else {
                format!(", whole: {}", why.join(", "))
            }
        );
    }
    // Round 9 1a: what first made the change log opaque before each built
    // view after the page opened — what kept a style pass from starting
    // from the last one.
    let mut opaque: std::collections::BTreeMap<&str, usize> = Default::default();
    for s in samples.iter().filter(|s| s.phase != "open") {
        if let Some(why) = &s.log_opaque {
            *opaque.entry(why).or_default() += 1;
        }
    }
    if !opaque.is_empty() {
        let mut rows: Vec<(&str, usize)> = opaque.into_iter().collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        println!(
            "change log opaque (round 9 1a), built views after open: {}",
            rows.iter()
                .take(8)
                .map(|(w, n)| format!("{w} {n}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    // Round 9 0b (MB_VIEW_DIFF=1): why changes found no boundary, after
    // the page opened — each rule counted once a box over its nearest
    // ancestors, and the rules an ancestor fails alone.
    let after_open: Vec<&Sample> = samples
        .iter()
        .filter(|s| s.phase != "open" && !s.unbounded.is_empty())
        .collect();
    if !after_open.is_empty() {
        let mut why: std::collections::BTreeMap<&str, usize> = Default::default();
        let mut one_away: std::collections::BTreeMap<&str, usize> = Default::default();
        let mut boxes = 0;
        for s in &after_open {
            for u in &s.unbounded {
                boxes += 1;
                for w in &u.why {
                    *why.entry(w).or_default() += 1;
                }
                for w in &u.one_away {
                    *one_away.entry(w).or_default() += 1;
                }
            }
        }
        let ranked = |counts: std::collections::BTreeMap<&str, usize>| {
            let mut rows: Vec<(&str, usize)> = counts.into_iter().collect();
            rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
            rows.iter()
                .map(|(w, n)| format!("{w} {n}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        println!(
            "no boundary (round 9 0b): {boxes} boxes in {} frames after open; nearest {} ancestors miss: {}; \
             one rule away: {}",
            after_open.len(),
            mb_page::view::MISSES_KEPT,
            ranked(why),
            if one_away.is_empty() {
                "none".to_string()
            } else {
                ranked(one_away)
            }
        );
    }
    let mut freed: Vec<f64> = samples.iter().filter_map(|s| s.freed_ms).collect();
    if !freed.is_empty() {
        freed.sort_by(f64::total_cmp);
        println!(
            "freed after the frame (round 8 1d, not in the times above): {} frames, median {:.1} ms, max {:.1} ms",
            freed.len(),
            freed[(freed.len() - 1) / 2],
            freed[freed.len() - 1],
        );
    }
    if !off_frame.is_empty() {
        let mut off: Vec<f64> = off_frame.to_vec();
        off.sort_by(f64::total_cmp);
        println!(
            "freed off the frame (round 8 1d′, second thread): {} views, median {:.1} ms, max {:.1} ms",
            off.len(),
            off[(off.len() - 1) / 2],
            off[off.len() - 1],
        );
    }
    if std::env::var_os("MB_REPLAY_LIST").is_some() {
        println!(
            "\nframes over {FRAME_BUDGET_MS:.1} ms (index phase input total = list + raster, rastered share; view):"
        );
        for (i, s) in samples.iter().enumerate() {
            if s.total_ms > FRAME_BUDGET_MS {
                println!(
                    "  #{i:<4} {:<8} {:<5} {:>7.1} = {:>7.1} + {:>6.1}  {:>4.0}%  {}",
                    s.phase,
                    s.input,
                    s.total_ms,
                    s.display_list_ms,
                    s.raster_ms,
                    s.damage * 100.0,
                    s.view
                );
            }
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let url = args.next().expect("usage: frame_replay URL SELECTOR TEXT");
    let selector = args.next().expect("usage: frame_replay URL SELECTOR TEXT");
    let text = args.next().expect("usage: frame_replay URL SELECTOR TEXT");
    let scale: f32 = std::env::var("MB_REPLAY_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2.0);

    // mb-shell's start URL (round 7 0a: the navigation's install), or the
    // pre-0a start path for comparing with round 5.5.
    // First, for what the page's scripts draw on a canvas while it loads.
    install_fonts(&[]);
    let load = Instant::now();
    let delayed_before = mb_page::net::survey_stats().delayed;
    let browser = if std::env::var_os("MB_REPLAY_SHELL_LOAD").is_some() {
        pre_0a_start(&url)
    } else {
        // As mb-shell loads it: images after the first paint (round 7
        // 4b); MB_REPLAY_ALL_IMAGES=1 waits for them as before.
        initial_state_with(
            Some(url.clone()),
            std::env::var_os("MB_REPLAY_ALL_IMAGES").is_none(),
        )
    };
    install_fonts(&browser.font_data);
    let load_ms = ms(load.elapsed());
    let delayed = mb_page::net::survey_stats().delayed - delayed_before;
    println!(
        "load {url}: {load_ms:.0} ms (not a frame){}",
        if delayed > 0 {
            format!(", {delayed} cache answers held by MB_NET_CACHE_DELAY_MS")
        } else {
            String::new()
        }
    );
    let font_count = browser.font_data.len();
    let mut replay = Replay {
        browser,
        canvas: Canvas::default(),
        scale,
        start: Instant::now(),
        font_count,
        mouse: None,
        left_held: false,
        samples: Vec::new(),
        images_in: None,
        freer: std::env::var_os("MB_REPLAY_FREE_INLINE")
            .is_none()
            .then(Freer::start),
    };

    // 1. The first frame and the page settling (timers, late scripts).
    replay.idle("open", Duration::from_secs(3));
    if let Some(first) = replay.samples.first() {
        println!(
            "first paint: {:.0} ms (load {load_ms:.0} + first frame {:.0})",
            load_ms + first.total_ms,
            first.total_ms
        );
    }
    if let Some(at) = replay.images_in {
        println!(
            "images in: {:.0} ms (load {load_ms:.0} + {at:.0})",
            load_ms + at
        );
    }
    if std::env::var_os("MB_REPLAY_OPEN_ONLY").is_some() {
        let off_frame = replay.finish_freeing();
        summary(&replay.samples, &off_frame);
        return;
    }

    let mutations = std::env::var_os("MB_REPLAY_MUTATIONS").is_some();
    if mutations {
        watch_mutations(&mut replay);
    }
    if selector != "-" {
        point_and_type(&mut replay, &selector, &text);
        if mutations {
            println!(
                "page mutations while typing:\n{}",
                take_mutations(&mut replay)
            );
        }
    }
    scroll(&mut replay);
    if mutations {
        println!(
            "page mutations while scrolling:\n{}",
            take_mutations(&mut replay)
        );
    }
    println!("scale {scale}, window {}x{} CSS px\n", width(), height());
    let off_frame = replay.finish_freeing();
    summary(&replay.samples, &off_frame);
    if std::env::var_os("MB_INCREMENTAL_CHECK").is_some() {
        let stats = replay.browser.incremental_stats();
        println!(
            "\nsameness check (round 8 D5): {} fast frames, {} checked, {} differed{}",
            stats.fast_frames,
            stats.checked,
            stats.differed,
            if stats.fast_frames == 0 {
                " — no fast frame, nothing measured"
            } else {
                ""
            }
        );
    }
}

/// The start URL before round 7 0a: `BrowserState::new` with the joined
/// `stylesheet` (empty for an HTML document since round 5 3c) and no
/// `link_sheets` — what round 5.5's numbers measured.
fn pre_0a_start(url: &str) -> BrowserState {
    let loaded = mb_page::navigation::load_remote_document(url).expect("load");
    let mut browser = BrowserState::new(
        url.to_string(),
        loaded.document_html,
        loaded.stylesheet,
        loaded.images,
        loaded.font_data,
        loaded.external_scripts,
        Some(loaded.final_url),
        "loaded",
    );
    browser.favicon = loaded.favicon;
    browser
}

/// A MutationObserver on the whole document counting records by kind:
/// `childList <parent>`, `attributes <attr> <element>`, `characterData`.
fn watch_mutations(replay: &mut Replay) {
    // `MB_REPLAY_MUTATIONS=2`: a changed attribute's old → new value too.
    let detail = std::env::var("MB_REPLAY_MUTATIONS").as_deref() == Ok("2");
    let _ = replay.probe(&format!(
        "(() => {{ const detail = {detail}; const name = n => n && n.nodeType === 1 ? n.localName \
           + (n.id ? '#' + n.id : '') + (typeof n.className === 'string' && n.className \
           ? '.' + n.className.trim().split(/\\s+/).slice(0, 2).join('.') : '') : String(n && n.nodeName); \
         globalThis.__replayMutations = {{}}; \
         new MutationObserver(records => {{ for (const r of records) {{ \
           const now = r.type === 'attributes' ? r.target.getAttribute(r.attributeName) : null; \
           const same = r.type === 'attributes' && r.oldValue === now; \
           const key = r.type + ' ' + (r.type === 'attributes' ? r.attributeName + ' ' : '') + name(r.target) \
             + (same ? ' (value unchanged)' : '') \
             + (detail && r.type === 'attributes' && !same ? ' [' + r.oldValue + ' -> ' + now + ']' : ''); \
           __replayMutations[key] = (__replayMutations[key] || 0) + 1; }} }}) \
         .observe(document, {{ subtree: true, childList: true, attributes: true, attributeOldValue: true, characterData: true }}); \
         return 'watching'; }})()"
    ));
}

fn take_mutations(replay: &mut Replay) -> String {
    let out = replay.probe(
        "(() => { const m = globalThis.__replayMutations || {}; globalThis.__replayMutations = {}; \
         const rows = Object.entries(m).sort((a, b) => b[1] - a[1]); \
         return rows.length ? rows.map(([k, v]) => '  ' + v + ' ' + k).join('\\n') : '  (none)'; })()",
    );
    out.trim_matches('"').replace("\\n", "\n")
}

fn point_and_type(replay: &mut Replay, selector: &str, text: &str) {
    // 2. Pointer to the field and a click.
    let rect = replay
        .browser
        .js
        .execute(&format!(
            "(() => {{ const r = document.querySelector({selector:?}).getBoundingClientRect(); \
             return [r.x + r.width / 2, r.y + r.height / 2].join(','); }})()"
        ))
        .expect("field box");
    let mut parts = rect
        .trim_matches('"')
        .split(',')
        .map(|v| v.parse::<f32>().unwrap());
    // The page sits below the browser chrome (tab strip + toolbar).
    let (cx, cy) = (
        parts.next().unwrap(),
        parts.next().unwrap() + mb_render::chrome::CHROME_HEIGHT,
    );
    println!("field {selector} centre in the window: ({cx:.0}, {cy:.0}) CSS px");
    let from = (width() as f32 / 2.0, height() as f32 * 0.8);
    for step in 1..=12 {
        let t = step as f32 / 12.0;
        let input = WindowInput {
            mouse_position: Some((from.0 + (cx - from.0) * t, from.1 + (cy - from.1) * t)),
            ..WindowInput::default()
        };
        replay.input("point", input, Duration::from_millis(16));
    }
    replay.left_held = true;
    replay.input(
        "point",
        WindowInput {
            left_mouse_pressed: true,
            ..WindowInput::default()
        },
        Duration::from_millis(90),
    );
    replay.left_held = false;
    replay.input("point", WindowInput::default(), Duration::from_millis(300));

    // 3. Typing, a key every 150 ms (no Enter).
    for events in ime_keys(text) {
        let input = WindowInput {
            ime: events,
            ..WindowInput::default()
        };
        replay.input("type", input, Duration::from_millis(150));
    }
    replay.idle("type", Duration::from_millis(500));
    println!("{}", replay.probe(&format!(
        "'after typing: focus=' + (document.activeElement === document.querySelector({selector:?})) \
         + ' value=' + JSON.stringify(document.querySelector({selector:?}).value)"
    )));
}

fn scroll(replay: &mut Replay) {
    // 4. Trackpad scroll over the page: 50 px a frame down, then back up.
    println!(
        "{}",
        replay.probe(
            "'page: scrollHeight=' + document.documentElement.scrollHeight + ' innerHeight=' + window.innerHeight \
             + ' bodyHeight=' + document.body.scrollHeight"
        )
    );
    let over_page = Some((width() as f32 / 2.0, height() as f32 / 2.0));
    if std::env::var_os("MB_REPLAY_NO_POINTER").is_some() {
        replay.mouse = None;
    }
    let pointer = if replay.mouse.is_none() && std::env::var_os("MB_REPLAY_NO_POINTER").is_some() {
        None
    } else {
        over_page
    };
    replay.input(
        "scroll",
        WindowInput {
            mouse_position: pointer,
            ..WindowInput::default()
        },
        Duration::from_millis(16),
    );
    for (frames, lines) in [(90, -2.5f32), (45, 5.0)] {
        for _ in 0..frames {
            if replay.samples.len().is_multiple_of(30) {
                let y = replay.probe("String(window.scrollY)");
                println!(
                    "  frame {}: page scroll {:.0} px (scrollY {y})",
                    replay.samples.len(),
                    replay.browser.scroll_offset
                );
            }
            let input = WindowInput {
                scroll_y: lines,
                ..WindowInput::default()
            };
            replay.input("scroll", input, Duration::from_millis(16));
        }
    }
    replay.idle("scroll", Duration::from_millis(500));
}
