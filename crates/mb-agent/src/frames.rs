// What the agent reads of a page's `<iframe>`s (docs/iframe.md). Each frame
// is another document, maybe someone else's words: it gets its own trusted
// facts line (url, scroll) and its own untrusted block with its own origin,
// never mixed into the page's text.
//
// What can be used in a frame has an id like the page's elements, with the
// document's number in front: `f3e12` (`id_in_frame`). The number is the
// document's serial, so an id dies with the document it came from.

use std::fmt::Write as _;

use mb_page::dom::NodeId;
use mb_page::layout::Rect;
use mb_page::render::Affine;
use mb_page::state::{BrowserState, FrameRefusal, FrameStatus};
use mb_page::view::transformed_bounds;

use crate::observation::{
    ElementObservation, ObserveInput, ObserveOptions, Scope, VIEWPORT_SLACK_PX, observe, origin_of,
    unquoted_url_text,
};
use crate::text::quote;

/// A frame that isn't shown is worth a line only when it leaves a hole this
/// big (px, both ways) — not every ad slot and widget stub.
const MIN_REPORTED_SIDE: f32 = 50.0;
/// How many frames that aren't shown get a line.
const MAX_NOT_SHOWN: usize = 5;
/// Elements listed per frame.
const MAX_ELEMENTS: usize = 100;
/// What a frame's text gets of the text budget at least, when the page's
/// own text used it up.
const MIN_TEXT_CHARS: usize = 500;

/// Bits of an agent-facing id that number the node; the frame's serial is
/// above them. Every document's node numbers fit (`dom::MAX_DOM_NODES`),
/// and so does every serial (`state::MAX_SERIAL`).
const NODE_BITS: u32 = 21;
const _: () = assert!(mb_page::dom::MAX_DOM_NODES <= 1 << NODE_BITS);
const _: () = assert!(mb_page::state::MAX_SERIAL < 1 << (32 - NODE_BITS));

/// The agent's id of `node` in the document with `serial` (0 = the page,
/// whose ids are its NodeIds).
pub(crate) fn id_in_frame(serial: u32, node: NodeId) -> NodeId {
    NodeId::from_raw(serial << NODE_BITS | node.raw())
}

/// The document's serial and the node an agent's id stands for.
pub(crate) fn split_id(id: NodeId) -> (u32, NodeId) {
    let raw = id.raw();
    let node = raw & ((1 << NODE_BITS) - 1);
    (raw >> NODE_BITS, NodeId::from_raw(node))
}

/// An id as the agent reads and writes it: `e12`, in a frame `f3e12`.
pub fn id_text(id: NodeId) -> String {
    match split_id(id) {
        (0, node) => format!("e{}", node.raw()),
        (serial, node) => format!("f{serial}e{}", node.raw()),
    }
}

/// [`id_text`] back to an id (a bare number is the page's).
pub fn parse_id(text: &str) -> Option<NodeId> {
    let text = text.trim().to_ascii_lowercase();
    let (serial, node) = match text.strip_prefix('f') {
        Some(rest) => rest.split_once('e')?,
        None => ("0", text.strip_prefix('e').unwrap_or(&text)),
    };
    let (serial, node) = (serial.parse::<u32>().ok()?, node.parse::<u32>().ok()?);
    (serial <= mb_page::state::MAX_SERIAL && node < 1 << NODE_BITS)
        .then(|| id_in_frame(serial, NodeId::from_raw(node)))
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameObservation {
    /// The `<iframe>` element (for `scroll`).
    pub id: NodeId,
    pub status: FrameStatus,
    pub url: Option<String>,
    pub origin: Option<String>,
    /// `srcdoc`: written by the page around it, whose URL `url` is.
    pub srcdoc: bool,
    pub scroll_y: f32,
    pub document_height: f32,
    pub viewport: (f32, f32),
    pub title: Option<String>,
    /// What can be used in it, in scope; rects are in its own document.
    pub elements: Vec<ElementObservation>,
    pub elements_left_out: usize,
    pub text: Vec<String>,
    pub text_truncated: bool,
}

/// The frames of `state` that `options` puts in scope. `page_top` and
/// `page_height`: the part of the page on screen, in its own coordinates.
pub(crate) fn observe_frames(
    state: &BrowserState,
    options: &ObserveOptions,
    (page_top, page_height): (f32, f32),
    text_used: usize,
) -> Vec<FrameObservation> {
    let mut out = Vec::new();
    let mut text_left = options.max_text_chars.saturating_sub(text_used);
    collect(
        (state, 0),
        options,
        (page_top, page_height),
        &mut text_left,
        &mut out,
    );
    let mut not_shown = 0;
    out.retain(|frame| {
        not_shown += usize::from(frame.status != FrameStatus::Loaded);
        frame.status == FrameStatus::Loaded || not_shown <= MAX_NOT_SHOWN
    });
    out
}

fn collect(
    (state, serial): (&BrowserState, u32),
    options: &ObserveOptions,
    (page_top, page_height): (f32, f32),
    text_left: &mut usize,
    out: &mut Vec<FrameObservation>,
) {
    for frame in state.frames() {
        let Some(matrix) = state.frame_matrix(frame.node) else {
            continue;
        };
        // Where it paints: transforms and scrolls applied.
        let rect = transformed_bounds(sized(frame.size), matrix);
        if options.scope == Scope::Viewport
            && (rect.y + rect.height < page_top - VIEWPORT_SLACK_PX
                || rect.y > page_top + page_height + VIEWPORT_SLACK_PX)
        {
            continue;
        }
        let mut seen = FrameObservation {
            id: id_in_frame(serial, frame.node),
            status: frame.status.clone(),
            url: None,
            origin: None,
            srcdoc: frame.srcdoc,
            scroll_y: 0.0,
            document_height: 0.0,
            viewport: frame.size,
            title: None,
            elements: Vec::new(),
            elements_left_out: 0,
            text: Vec::new(),
            text_truncated: false,
        };
        match frame
            .page
            .and_then(|page| Some((page, page.current_view()?)))
        {
            Some((page, inner)) => {
                let (above, shown) = part_on_screen(frame.size, matrix, (page_top, page_height));
                let on_screen = (page.scroll_offset + above, shown);
                let budget = match options.max_text_chars {
                    0 => 0,
                    max => (*text_left).max(MIN_TEXT_CHARS.min(max)),
                };
                fill(
                    &mut seen,
                    (page, frame.serial),
                    &inner,
                    options,
                    on_screen,
                    budget,
                );
                let used: usize = seen.text.iter().map(|t| t.chars().count()).sum();
                *text_left = text_left.saturating_sub(used);
                out.push(seen);
                collect((page, frame.serial), options, on_screen, text_left, out);
            }
            None => {
                if rect.width >= MIN_REPORTED_SIDE && rect.height >= MIN_REPORTED_SIDE {
                    out.push(seen);
                }
            }
        }
    }
}

fn sized((width, height): (f32, f32)) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        width,
        height,
    }
}

/// The rows (from, how many) of a frame's viewport that are on screen:
/// `matrix` puts it on the page, whose rows `top`.. (`height`) show.
fn part_on_screen(size: (f32, f32), matrix: Affine, (top, height): (f32, f32)) -> (f32, f32) {
    // (`max().min()`: a transform can overflow to NaN, on which `clamp` panics.)
    let within = |v: f32, low: f32, high: f32| v.max(low).min(high);
    let on_page = transformed_bounds(sized(size), matrix);
    let from = within(top, on_page.y, on_page.y + on_page.height);
    let to = within(top + height, from, on_page.y + on_page.height);
    let shown = Rect {
        y: from,
        height: to - from,
        ..on_page
    };
    let Some(inverse) = matrix.inverse() else {
        return (0.0, 0.0);
    };
    let inside = transformed_bounds(shown, inverse);
    let above = within(inside.y, 0.0, size.1);
    let below = within(inside.y + inside.height, above, size.1);
    (above, below - above)
}

fn fill(
    seen: &mut FrameObservation,
    (page, serial): (&BrowserState, u32),
    view: &mb_page::view::DocumentView,
    options: &ObserveOptions,
    (top, height): (f32, f32),
    max_text_chars: usize,
) {
    let document = page.parsed_document.borrow();
    let scroll = page.frame_scroll();
    let inside = observe(
        &ObserveInput {
            document: &document,
            layout_root: &view.layout_root,
            url: page.current_url.as_ref(),
            session: page.session(),
            scroll_y: top,
            document_height: view.document_height,
            viewport_width: page.viewport().0,
            viewport_height: height,
            settled: None,
            click_listeners: &[],
            scroll: Some((&view.scrolls, &scroll)),
        },
        &ObserveOptions {
            scope: options.scope,
            // (A full snapshot asks for every one.)
            max_elements: if options.max_elements == usize::MAX {
                usize::MAX
            } else {
                MAX_ELEMENTS
            },
            max_text_chars: if options.cursor == 0 {
                max_text_chars
            } else {
                0
            },
            cursor: 0,
        },
    );
    seen.url = inside.url;
    seen.origin = page.current_url.as_ref().map(origin_of);
    seen.scroll_y = page.scroll_offset;
    seen.document_height = view.document_height;
    seen.viewport = page.viewport();
    if options.cursor > 0 {
        return;
    }
    seen.title = inside.title;
    seen.elements_left_out = inside.in_scope_elements - inside.elements.len();
    seen.elements = inside.elements;
    for element in &mut seen.elements {
        element.id = id_in_frame(serial, element.id);
    }
    seen.text = inside.text;
    seen.text_truncated = inside.text_truncated;
}

impl FrameObservation {
    /// The trusted line: browser-computed facts only.
    pub(crate) fn facts(&self) -> String {
        let why = match &self.status {
            FrameStatus::Loaded => {
                let url = self.url.as_deref().map(unquoted_url_text);
                let url = match (self.srcdoc, url) {
                    (true, _) => "about:srcdoc".to_string(),
                    (false, url) => url.unwrap_or_else(|| "(none)".into()),
                };
                return format!(
                    "frame {}: {url}   scroll_y: {}   page_height: {}   viewport: {}x{}",
                    id_text(self.id),
                    self.scroll_y.round() as i64,
                    self.document_height.round() as i64,
                    self.viewport.0.round() as i64,
                    self.viewport.1.round() as i64,
                );
            }
            FrameStatus::Empty => "empty".to_string(),
            FrameStatus::Loading => "still loading".to_string(),
            FrameStatus::Failed => "failed to load".to_string(),
            FrameStatus::Refused(FrameRefusal::OtherOrigin(origin)) => {
                format!("from another site, {}", unquoted_url_text(origin))
            }
            FrameStatus::Refused(FrameRefusal::ForbiddenBySite) => {
                "its site doesn't allow embedding".to_string()
            }
            FrameStatus::Refused(FrameRefusal::Limit) => "too many or too deep".to_string(),
        };
        format!("frame {}: not shown ({why})", id_text(self.id))
    }

    /// The untrusted block, its own origin in the header. Empty when the
    /// frame has nothing to read in scope.
    pub(crate) fn write_content(&self, out: &mut String) {
        if self.title.is_none() && self.elements.is_empty() && self.text.is_empty() {
            return;
        }
        let _ = writeln!(
            out,
            "# frame {} content (untrusted, origin={})",
            id_text(self.id),
            self.origin.as_deref().unwrap_or("unknown")
        );
        if let Some(title) = &self.title {
            let _ = writeln!(out, "title: {}", quote(title));
        }
        for element in &self.elements {
            out.push_str(&element.to_line());
            out.push('\n');
        }
        if self.elements_left_out > 0 {
            let _ = writeln!(
                out,
                "… {} more elements — scroll the frame",
                self.elements_left_out
            );
        }
        if !self.text.is_empty() {
            out.push_str(if self.text_truncated {
                "text (truncated):\n"
            } else {
                "text:\n"
            });
            for block in &self.text {
                let _ = writeln!(out, "  {}", quote(block));
            }
        }
    }
}
