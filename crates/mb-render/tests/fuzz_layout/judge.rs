use super::*;

// ------------------------------------------------------------ running ----

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    Panic,
    NonFinite,
    TooWide,
    Slow,
    /// The rule-indexed cascade styled differently from the flat one
    /// (every selector tried on every node — follow-up F4).
    IndexMismatch,
    /// The hit test stopped on a box it must pass through, or its path
    /// didn't lead back to the box it named (compat round 4 step 1).
    HitMismatch,
    /// A view made from the last one isn't the one a whole build makes
    /// (`steps.rs`).
    FastMismatch,
}

#[derive(Clone, Debug)]
pub(super) struct Failure {
    pub(super) kind: Kind,
    pub(super) detail: String,
}

thread_local! {
    /// Where the last panic on this thread happened — filled by the quiet
    /// panic hook so a failure report can name the panicking line.
    static PANIC_AT: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Set while a fuzz case runs: its panics are expected findings, caught
    /// and reported (shrink steps would otherwise print hundreds).
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Wrap the default panic hook: inside [`quietly`] only record the
/// location; everywhere else (a test's own assertion) print as usual.
pub(super) fn install_quiet_panic_hook() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let default_hook = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if QUIET.with(std::cell::Cell::get) {
                let at = info
                    .location()
                    .map(|l| format!("{}:{}", l.file(), l.line()))
                    .unwrap_or_default();
                PANIC_AT.with(|slot| *slot.borrow_mut() = Some(at));
            } else {
                default_hook(info);
            }
        }));
    });
}

/// `catch_unwind` with this thread's panics kept quiet.
pub(super) fn quietly<R>(f: impl FnOnce() -> R) -> std::thread::Result<R> {
    install_quiet_panic_hook();
    QUIET.with(|q| q.set(true));
    let result = panic::catch_unwind(AssertUnwindSafe(f));
    QUIET.with(|q| q.set(false));
    result
}

pub(super) fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    let message = if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic>".to_string()
    };
    let at = PANIC_AT
        .with(|slot| slot.borrow_mut().take())
        .unwrap_or_default();
    format!("{message} at {at}")
}

/// The pipeline the 0.3 spec names, exactly as `BrowserState` runs it per
/// frame (minus the network).
pub(super) fn run_pipeline(html_src: &str, css_src: &str) -> view::DocumentView {
    let document = html::parse(html_src).expect("html5ever never fails");
    let stylesheet = css::parse(css_src).expect("css::parse recovers");
    view::build_document_view(
        &document,
        &[stylesheet],
        800,
        600,
        None,
        &HashMap::new(),
        style::InteractionState::default(),
    )
    .expect("a parsed document always has a root")
}

const MAX_WIDTH: f32 = 1e7;

/// Whether the rule index changes nothing: the styled tree with the
/// sheet's real index equals the one with every selector tried everywhere.
pub(super) fn index_matches_flat(
    document: &mb_dom::dom::Document,
    sheet: &css::Stylesheet,
    css_src: &str,
) -> bool {
    let Some(&root) = document.roots().last() else {
        return true;
    };
    let flat = sheet.clone().with_flat_index();
    let media = css::media::MediaContext::default();
    let same = |state: style::InteractionState| {
        style::style_tree_with_state(document, root, std::slice::from_ref(sheet), state, &media)
            == style::style_tree_with_state(
                document,
                root,
                std::slice::from_ref(&flat),
                state,
                &media,
            )
    };
    // Step 4b: with focus too (`:focus-within` walks the ancestors of the
    // focused node, `:focus-visible` reads the keyboard flag) — only when
    // the sheet can tell the difference, to keep the fuzzer fast.
    let focused = style::InteractionState {
        focus: style::node_at_path(document, root, &[0, 0, 0]),
        focus_visible: true,
        ..Default::default()
    };
    same(style::InteractionState::default()) && (!css_src.contains(":focus") || same(focused))
}

pub(super) fn index_mismatch(css_src: &str) -> Failure {
    Failure {
        kind: Kind::IndexMismatch,
        detail: format!("indexed cascade differs from the flat one — css: {css_src:?}"),
    }
}

/// Judge one case on the current thread: panic, then layout invariants.
pub(super) fn judge(case: &Case) -> Result<(), Failure> {
    let html_src = case.html();
    let css_src = case.css();
    let outcome = quietly(|| run_pipeline(&html_src, &css_src));
    let view = match outcome {
        Ok(view) => view,
        Err(payload) => {
            return Err(Failure {
                kind: Kind::Panic,
                detail: panic_message(payload.as_ref()),
            });
        }
    };
    let check_width = !case.has_unbounded_values();
    check_box(&view.layout_root, check_width, &mut Vec::new())?;
    check_commands(&view.commands)?;
    check_hits(&view)?;
    check_scrolled(&view, &format!("{html_src}{css_src}"))?;
    // Step 3: the scissor paths (byte-loop clamps, cropped scratch
    // pixmaps) see every generated clip shape. A small surface keeps it
    // cheap; scaling down keeps most of the page on it.
    if let Err(payload) = quietly(|| {
        let scaled = render::scale_display_list(&view.commands, 0.25);
        render::rasterize(&scaled, 200, 160)
    }) {
        return Err(Failure {
            kind: Kind::Panic,
            detail: format!("raster: {}", panic_message(payload.as_ref())),
        });
    }
    let same = quietly(|| {
        let document = html::parse(&html_src).expect("html5ever never fails");
        let sheet = css::parse(&css_src).expect("css::parse recovers");
        index_matches_flat(&document, &sheet, &css_src)
    });
    match same {
        Ok(true) => Ok(()),
        Ok(false) => Err(index_mismatch(&css_src)),
        Err(payload) => Err(Failure {
            kind: Kind::Panic,
            detail: panic_message(payload.as_ref()),
        }),
    }
}

fn box_tag(layout_box: &LayoutBox) -> String {
    match &layout_box.box_type {
        layout::BoxType::BlockNode(s)
        | layout::BoxType::FlexNode(s)
        | layout::BoxType::GridNode(s)
        | layout::BoxType::TableNode(s) => match &s.node_type {
            mb_dom::dom::NodeType::Element(el) => el.tag_name.clone(),
            mb_dom::dom::NodeType::Text(_) => "#text".to_string(),
            mb_dom::dom::NodeType::Comment(_) => "#comment".to_string(),
            mb_dom::dom::NodeType::DocumentFragment => "#document-fragment".to_string(),
        },
        layout::BoxType::AnonymousBlock => "#anon".to_string(),
    }
}

pub(super) fn check_box(
    layout_box: &LayoutBox,
    check_width: bool,
    path: &mut Vec<String>,
) -> Result<(), Failure> {
    let d = &layout_box.dimensions;
    let numbers = [
        ("x", d.content.x),
        ("y", d.content.y),
        ("width", d.content.width),
        ("height", d.content.height),
        ("padding-left", d.padding.left),
        ("padding-right", d.padding.right),
        ("padding-top", d.padding.top),
        ("padding-bottom", d.padding.bottom),
        ("border-left", d.border.left),
        ("border-right", d.border.right),
        ("border-top", d.border.top),
        ("border-bottom", d.border.bottom),
        ("margin-left", d.margin.left),
        ("margin-right", d.margin.right),
        ("margin-top", d.margin.top),
        ("margin-bottom", d.margin.bottom),
    ];
    path.push(box_tag(layout_box));
    for (name, value) in numbers {
        if !value.is_finite() {
            return Err(Failure {
                kind: Kind::NonFinite,
                detail: format!("{name} = {value} on {}", path.join(" > ")),
            });
        }
    }
    let border_box =
        d.content.width + d.padding.left + d.padding.right + d.border.left + d.border.right;
    if check_width && border_box.abs() > MAX_WIDTH {
        return Err(Failure {
            kind: Kind::TooWide,
            detail: format!("border-box width {border_box} on {}", path.join(" > ")),
        });
    }
    for child in &layout_box.children {
        check_box(child, check_width, path)?;
    }
    path.pop();
    Ok(())
}

/// Step 1: at a grid of points the hit test (paint order, 1b-z) never stops
/// on a box it must pass through — `visibility: hidden`, `pointer-events:
/// none`, inert — and its path leads back to the box it named.
fn check_hits(view: &view::DocumentView) -> Result<(), Failure> {
    check_hits_with(view, &view::ScrollState::default())
}

/// Round 5 1c: element scrolling. Every scroll container gets a random
/// offset in its range from a stream of its own (seeded by the case text,
/// so the generator's streams and shrinking are untouched), then the hit
/// test is judged again under it and the scrolled display list checked.
/// Also: nothing scrolled, the paint walk's clip pieces meet to the clip
/// table's clip for every box in a container (what lets the hit test use
/// the table while nothing is scrolled).
///
/// Round 5 4b: pins. The page gets a random scroll too (fixed boxes move
/// against it), and the pieces check covers pinned boxes while no pin
/// moves at rest (a sticky pushed by its inset at rest moves its boxes
/// off the clip table's positions — the table is the unscrolled layout).
fn check_scrolled(view: &view::DocumentView, text: &str) -> Result<(), Failure> {
    if view.scrolls.is_empty() && !view.scrolls.has_pins() {
        return Ok(());
    }
    let zero = view::ScrollState::default().with_page(0.0, Some((800.0, 600.0)));
    let pins_rest = view
        .scrolls
        .pins()
        .all(|(id, _)| zero.pin_shift(&view.scrolls, id) == (0.0, 0.0));
    let mut stack = vec![&view.layout_root];
    while let Some(b) = stack.pop() {
        let node = match &b.box_type {
            layout::BoxType::BlockNode(n)
            | layout::BoxType::FlexNode(n)
            | layout::BoxType::GridNode(n)
            | layout::BoxType::TableNode(n) => Some(n),
            layout::BoxType::AnonymousBlock => None,
        };
        if let Some(node) = node
            && match view.scrolls.frame(layout::BoxKey::of(node)) {
                Some(_) => pins_rest,
                None => view.scrolls.member(layout::BoxKey::of(node)).is_some(),
            }
        {
            // Keyed per box: a generated box has its own clip (4a).
            let key = layout::BoxKey::of(node);
            let table = view.clips.clip_of(key);
            let pieces = zero.clip_from_pieces(&view.scrolls, &view.clips, key);
            let hidden =
                |c: Option<layout::Rect>| c.is_some_and(|c| c.width <= 0.0 || c.height <= 0.0);
            if table != pieces && !(hidden(table) && hidden(pieces)) {
                return Err(Failure {
                    kind: Kind::HitMismatch,
                    detail: format!(
                        "scroll clip pieces {pieces:?} differ from the clip table {table:?}"
                    ),
                });
            }
        }
        stack.extend(b.children.iter());
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    let mut rng = Rng::new(hash ^ 0x0005_C201_1ED0);
    let mut ids: Vec<_> = view.scrolls.containers().map(|(id, _)| id).collect();
    ids.sort();
    let mut state = view::ScrollState::default();
    for id in ids {
        let Some(b) = view.scrolls.scroll_box(id) else {
            continue;
        };
        let pick = |rng: &mut Rng, max: f32| {
            if max <= 0.0 || !max.is_finite() {
                0.0
            } else {
                (rng.below(1001) as f32 / 1000.0) * max
            }
        };
        let x = pick(&mut rng, b.max_scroll_x());
        let y = pick(&mut rng, b.max_scroll_y());
        state.set(&view.scrolls, id, (x, y));
    }
    // The page's scroll (its range is the document's height less a
    // viewport's), drawn after the containers' so their draws are as
    // before.
    let page = if view.scrolls.has_pins() {
        let max = (view.document_height - 600.0).max(0.0);
        if max.is_finite() {
            (rng.below(1001) as f32 / 1000.0) * max
        } else {
            0.0
        }
    } else {
        0.0
    };
    let state = state.with_page(page, Some((800.0, 600.0)));
    let scrolled = match quietly(|| view::apply_scroll(&view.commands, &state, &view.scrolls)) {
        Ok(commands) => commands,
        Err(payload) => {
            return Err(Failure {
                kind: Kind::Panic,
                detail: format!("apply_scroll: {}", panic_message(payload.as_ref())),
            });
        }
    };
    check_commands(&scrolled)?;
    check_hits_with(view, &state)
}

fn check_hits_with(view: &view::DocumentView, state: &view::ScrollState) -> Result<(), Failure> {
    for gx in 0..6 {
        for gy in 0..5 {
            let point = (gx as f32 * 150.0 + 7.0, gy as f32 * 140.0 + 9.0);
            let input = mb_render::input::WindowInput {
                mouse_position: Some((point.0, point.1 + mb_render::chrome::CHROME_HEIGHT)),
                ..Default::default()
            };
            let hit = quietly(|| {
                view::compute_hovered_hit_scrolled(
                    &input,
                    &view.layout_root,
                    &view.clips,
                    &view.scrolls,
                    state,
                    state.page(),
                )
            });
            let hit = match hit {
                Ok(hit) => hit,
                Err(payload) => {
                    return Err(Failure {
                        kind: Kind::Panic,
                        detail: format!("hit test: {}", panic_message(payload.as_ref())),
                    });
                }
            };
            let Some(hit) = hit else {
                continue;
            };
            let mut layout_box = &view.layout_root;
            for &i in &hit.path {
                match layout_box.children.get(i) {
                    Some(child) => layout_box = child,
                    None => {
                        return Err(Failure {
                            kind: Kind::HitMismatch,
                            detail: format!("hit-path {:?} at {point:?} leads nowhere", hit.path),
                        });
                    }
                }
            }
            let node = match &layout_box.box_type {
                layout::BoxType::BlockNode(n)
                | layout::BoxType::FlexNode(n)
                | layout::BoxType::GridNode(n)
                | layout::BoxType::TableNode(n) => Some(n),
                layout::BoxType::AnonymousBlock => None,
            };
            if node.map(|n| n.node_id) != hit.node_id {
                return Err(Failure {
                    kind: Kind::HitMismatch,
                    detail: format!("hit-path {:?} at {point:?} names another box", hit.path),
                });
            }
            if let Some(n) = node
                && (n.visibility_hidden() || n.pointer_events_none() || n.inert())
            {
                return Err(Failure {
                    kind: Kind::HitMismatch,
                    detail: format!(
                        "hit-through-box at {point:?} stopped on <{}>",
                        box_tag(layout_box)
                    ),
                });
            }
        }
    }
    Ok(())
}

pub(super) fn check_commands(commands: &[DisplayCommand]) -> Result<(), Failure> {
    for command in commands {
        let rect = match command {
            DisplayCommand::SolidRect(_, r) | DisplayCommand::RoundedRect(_, r, _) => Some(*r),
            DisplayCommand::Gradient(g) => Some(g.rect),
            DisplayCommand::BoxShadow(s) => Some(s.rect),
            DisplayCommand::RoundedBorder(b) => {
                let r = &b.radii;
                if !b
                    .widths
                    .iter()
                    .chain([r.tl, r.tr, r.br, r.bl].iter())
                    .all(|v| v.is_finite())
                {
                    return Err(Failure {
                        kind: Kind::NonFinite,
                        detail: format!("rounded border with non-finite widths/radii: {b:?}"),
                    });
                }
                Some(b.rect)
            }
            DisplayCommand::Text(t) => Some(layout::Rect {
                x: t.x,
                y: t.y,
                width: t.font_size,
                height: t.wrap_width.unwrap_or(0.0),
            }),
            DisplayCommand::Image(i) => Some(layout::Rect {
                x: i.x,
                y: i.y,
                width: i.width,
                height: i.height,
            }),
            DisplayCommand::Svg(s) => Some(s.rect),
            DisplayCommand::Frame(f) => Some(f.rect()),
            DisplayCommand::Canvas(c) => Some(c.rect),
            DisplayCommand::TransformGroup(_, inner) => {
                check_commands(inner)?;
                None
            }
            // Step 3: a clip group is never empty nor zero-area (a hidden
            // box emits nothing), and its rect is finite like any geometry.
            DisplayCommand::ClipGroup(clip, inner) => {
                if inner.is_empty() || clip.width <= 0.0 || clip.height <= 0.0 {
                    return Err(Failure {
                        kind: Kind::NonFinite,
                        detail: format!(
                            "clip group {clip:?} with {} commands (empty or zero-area)",
                            inner.len()
                        ),
                    });
                }
                check_commands(inner)?;
                Some(*clip)
            }
            // Round 5 1c / 4b: a scroll or pin group is never empty either.
            DisplayCommand::ScrollGroup(_, inner) | DisplayCommand::PinGroup(_, inner) => {
                if inner.is_empty() {
                    return Err(Failure {
                        kind: Kind::NonFinite,
                        detail: "empty scroll or pin group".into(),
                    });
                }
                check_commands(inner)?;
                None
            }
        };
        if let Some(r) = rect
            && !(r.x.is_finite() && r.y.is_finite() && r.width.is_finite() && r.height.is_finite())
        {
            return Err(Failure {
                kind: Kind::NonFinite,
                detail: format!("paint command with non-finite geometry: {r:?}"),
            });
        }
    }
    Ok(())
}

/// Run one case on a fresh thread so a runaway case can be abandoned after
/// `cap` instead of hanging the test binary. The thread is leaked on a
/// timeout; the test then fails, which ends the process.
fn judge_with_cap(case: &Case, cap: Duration) -> (Result<(), Failure>, Duration) {
    let (tx, rx) = mpsc::channel();
    let owned = case.clone();
    let started = Instant::now();
    std::thread::Builder::new()
        .name("fuzz-case".into())
        .spawn(move || {
            let _ = tx.send(judge(&owned));
        })
        .expect("spawn fuzz thread");
    match rx.recv_timeout(cap) {
        Ok(result) => (result, started.elapsed()),
        Err(_) => (
            Err(Failure {
                kind: Kind::Slow,
                detail: format!("no result within {cap:?} (runaway?)"),
            }),
            started.elapsed(),
        ),
    }
}

/// Judge with the per-case caps of the mode: `hard` abandons the case,
/// `slow` (long mode only) fails a case that finished but took too long.
pub(super) fn judge_timed(
    case: &Case,
    hard: Duration,
    slow: Option<Duration>,
) -> (Result<(), Failure>, Duration) {
    let (result, took) = judge_with_cap(case, hard);
    if result.is_ok()
        && let Some(limit) = slow
        && took > limit
    {
        return (
            Err(Failure {
                kind: Kind::Slow,
                detail: format!("took {took:?} (> {limit:?})"),
            }),
            took,
        );
    }
    (result, took)
}
