// What the agent reads of a page's `<iframe>`s (docs/iframe.md). Each frame
// is another document, maybe someone else's words: it gets its own trusted
// facts line (url, scroll) and its own untrusted block with its own origin,
// never mixed into the page's text.
//
// Stage 1: read-only. A frame's links are listed with their URLs (to
// `navigate` to), its other controls only counted — nothing in it has an id.

use std::fmt::Write as _;

use mb_page::dom::NodeId;
use mb_page::layout::Rect;
use mb_page::render::Affine;
use mb_page::state::{BrowserState, FrameRefusal, FrameStatus};
use mb_page::view::transformed_bounds;

use crate::observation::{
    ObserveInput, ObserveOptions, Scope, VIEWPORT_SLACK_PX, observe, origin_of, unquoted_url_text,
};
use crate::role::Role;
use crate::text::quote;

/// A frame that isn't shown is worth a line only when it leaves a hole this
/// big (px, both ways) — not every ad slot and widget stub.
const MIN_REPORTED_SIDE: f32 = 50.0;
/// How many frames that aren't shown get a line.
const MAX_NOT_SHOWN: usize = 5;
/// Links listed per frame.
const MAX_LINKS: usize = 50;
/// What a frame's text gets of the text budget at least, when the page's
/// own text used it up.
const MIN_TEXT_CHARS: usize = 500;

#[derive(Debug, Clone, PartialEq)]
pub struct FrameObservation {
    /// The `<iframe>`s from the page down to this frame. The first is an
    /// element of the page (`eN`, for `scroll`); the others are elements of
    /// the frame before them.
    pub path: Vec<NodeId>,
    pub status: FrameStatus,
    pub url: Option<String>,
    pub origin: Option<String>,
    /// `srcdoc`: written by the page around it, whose URL `url` is.
    pub srcdoc: bool,
    pub scroll_y: f32,
    pub document_height: f32,
    pub viewport: (f32, f32),
    pub title: Option<String>,
    /// (accessible name, URL as shown) of its links in scope.
    pub links: Vec<(String, String)>,
    pub links_left_out: usize,
    /// Fields, buttons … in scope, which can't be used yet.
    pub controls: usize,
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
        state,
        options,
        (page_top, page_height),
        &mut Vec::new(),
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
    state: &BrowserState,
    options: &ObserveOptions,
    (page_top, page_height): (f32, f32),
    path: &mut Vec<NodeId>,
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
        path.push(frame.node);
        let mut seen = FrameObservation {
            path: path.clone(),
            status: frame.status.clone(),
            url: None,
            origin: None,
            srcdoc: frame.srcdoc,
            scroll_y: 0.0,
            document_height: 0.0,
            viewport: frame.size,
            title: None,
            links: Vec::new(),
            links_left_out: 0,
            controls: 0,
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
                fill(&mut seen, page, &inner, options, on_screen, budget);
                let used: usize = seen.text.iter().map(|t| t.chars().count()).sum();
                *text_left = text_left.saturating_sub(used);
                out.push(seen);
                collect(page, options, on_screen, path, text_left, out);
            }
            None => {
                if rect.width >= MIN_REPORTED_SIDE && rect.height >= MIN_REPORTED_SIDE {
                    out.push(seen);
                }
            }
        }
        path.pop();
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
    let inside = transformed_bounds(shown, matrix.inverse());
    let above = within(inside.y, 0.0, size.1);
    let below = within(inside.y + inside.height, above, size.1);
    (above, below - above)
}

fn fill(
    seen: &mut FrameObservation,
    page: &BrowserState,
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
            max_elements: usize::MAX,
            max_text_chars: if options.cursor == 0 {
                max_text_chars
            } else {
                0
            },
            cursor: 0,
        },
    );
    seen.url = page.current_url.as_ref().map(|u| u.to_string());
    seen.origin = page.current_url.as_ref().map(origin_of);
    seen.scroll_y = page.scroll_offset;
    seen.document_height = view.document_height;
    seen.viewport = page.viewport();
    if options.cursor > 0 {
        return;
    }
    seen.title = inside.title;
    for element in inside.elements {
        match element.href {
            Some(href) if element.role == Role::Link => {
                // Whole: `navigate` is the only way to follow it, and takes
                // no path. (The page's own links have ids.)
                let href = match &seen.origin {
                    Some(origin) if href.starts_with('/') => format!("{origin}{href}"),
                    _ => href,
                };
                if seen.links.len() < MAX_LINKS {
                    seen.links.push((element.name, href));
                } else {
                    seen.links_left_out += 1;
                }
            }
            _ => seen.controls += 1,
        }
    }
    seen.text = inside.text;
    seen.text_truncated = inside.text_truncated;
}

impl FrameObservation {
    /// `e12`, or `e12/e5` for a frame inside frame `e12`.
    fn name(&self) -> String {
        let ids: Vec<String> = self.path.iter().map(|n| format!("e{}", n.raw())).collect();
        ids.join("/")
    }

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
                    self.name(),
                    self.scroll_y.round() as i64,
                    self.document_height.round() as i64,
                    self.viewport.0.round() as i64,
                    self.viewport.1.round() as i64,
                );
            }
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
        format!("frame {}: not shown ({why})", self.name())
    }

    /// The untrusted block, its own origin in the header. Empty when the
    /// frame has nothing to read in scope.
    pub(crate) fn write_content(&self, out: &mut String) {
        if self.title.is_none()
            && self.links.is_empty()
            && self.controls == 0
            && self.text.is_empty()
        {
            return;
        }
        let _ = writeln!(
            out,
            "# frame {} content (untrusted, origin={})",
            self.name(),
            self.origin.as_deref().unwrap_or("unknown")
        );
        if let Some(title) = &self.title {
            let _ = writeln!(out, "title: {}", quote(title));
        }
        if !self.links.is_empty() {
            let _ = writeln!(out, "links (no ids — use navigate):");
            for (name, href) in &self.links {
                let _ = writeln!(out, "  {} → {href}", quote(name));
            }
            if self.links_left_out > 0 {
                let _ = writeln!(out, "  … {} more", self.links_left_out);
            }
        }
        if self.controls > 0 {
            let _ = writeln!(
                out,
                "controls: {} (can't be used inside a frame yet)",
                self.controls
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
