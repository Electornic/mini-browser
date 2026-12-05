use super::*;

// ------------------------------------------------------ badge placement ---
//
// Where an id badge goes (docs/concept.md "배지 자리"). Since inline
// elements share line boxes there is no left margin to park badges in, so
// each badge tries a few spots around its element: full size above / left /
// below / right, then the same four compact.
//
// * Hard rules — a spot is dropped if it leaves the page area (never over
//   the chrome or the panel), touches another element's box (a badge must
//   never read as its neighbour's) or another badge.
// * Of the spots left, the one hiding the least wins: overlap area with the
//   badge's own element (past the allowed tuck) ×4 and page text ×1; the
//   first spot in the order above wins ties, so one that hides nothing is
//   taken as soon as it comes up.
// * No spot left: compact, inside the element's own on-page box (a corner
//   that's free of other badges). An element with no on-page area, or no
//   free corner, gets no badge rather than one somewhere unrelated.
//
// Badges are placed greedily in document order. The work is bounded: at
// most `MAX_BADGES` badges, and every overlap test only looks at rects in
// the same `INDEX_ROW` px band of the page (`RowIndex`).

/// The page's part of the window: below the chrome, left of the panel.
pub fn page_area(page_width: usize, window_height: usize) -> Rect {
    Rect {
        x: 0.0,
        y: CHROME_HEIGHT,
        width: page_width as f32,
        height: (window_height as f32 - CHROME_HEIGHT).max(0.0),
    }
}

/// Size and type of one badge variant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BadgeStyle {
    pub font: f32,
    pub height: f32,
    pub pad: f32,
    pub radius: f32,
}

impl BadgeStyle {
    /// Board 1: mono 11 semibold, 16 high, r4.
    pub const FULL: BadgeStyle = BadgeStyle {
        font: 11.0,
        height: 16.0,
        pad: 4.0,
        radius: 4.0,
    };
    /// For tight spots (a checkbox at the body margin, stacked list rows).
    pub const COMPACT: BadgeStyle = BadgeStyle {
        font: 9.0,
        height: 12.0,
        pad: 2.0,
        radius: 3.0,
    };

    /// (width, height) of a badge showing `label`.
    fn size(self, label: &str) -> (f32, f32) {
        (
            text_width(label, self.font, true, 600) + self.pad * 2.0,
            self.height,
        )
    }
}

/// One element's badge to place: its box in window coordinates, whether it
/// carries the orange target outline, and the badge's (width, height) in
/// both styles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BadgeRequest {
    pub element: Rect,
    pub outlined: bool,
    pub full: (f32, f32),
    pub compact: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedBadge {
    pub rect: Rect,
    pub compact: bool,
}

/// Space between a badge beside an element and the element.
const BADGE_GAP: f32 = 2.0;
/// How far a badge above / below may tuck into the element's box: a line
/// box has leading above and below the glyphs, so 2 px hides no ink.
pub(super) const BADGE_TUCK: f32 = 2.0;
/// The target outline's outer edge, past the element's box: 2 px clear + a
/// 2 px line. The outline is painted over the badges, so the target's badge
/// keeps outside it when it can.
pub(super) const OUTLINE_REACH: f32 = 4.0;
const HIDES_OWN: f32 = 4.0;
const HIDES_TEXT: f32 = 1.0;
/// Most badges drawn in one frame (document order; the target always gets
/// one). A screenful rarely holds more, and past it badges are noise anyway.
pub const MAX_BADGES: usize = 300;

/// Badge spots for `requests` (in order) inside `page`; `None` = no badge
/// (see the section comment). `ink` is where page text is.
pub fn place_badges(
    requests: &[BadgeRequest],
    ink: &[Rect],
    page: Rect,
) -> Vec<Option<PlacedBadge>> {
    let mut elements = RowIndex::new(page);
    for (i, r) in requests.iter().enumerate() {
        elements.insert(i, &r.element);
    }
    let mut text = RowIndex::new(page);
    for (i, t) in ink.iter().enumerate() {
        text.insert(i, t);
    }
    let mut badges = RowIndex::new(page);
    let mut placed_rects: Vec<Rect> = Vec::new();
    let mut near = Vec::new();

    let mut out = Vec::with_capacity(requests.len());
    for (i, request) in requests.iter().enumerate() {
        let own = request.element;
        // What the badge should not cover of its own element: the box past
        // the allowed tuck, or the whole outline around the target.
        let keep_clear = if request.outlined {
            inset(own, -OUTLINE_REACH)
        } else {
            inset(own, BADGE_TUCK)
        };
        let mut spots = Vec::new();
        if request.outlined {
            spots.extend(badge_spots(
                inset(own, -OUTLINE_REACH),
                0.0,
                request.full,
                request.compact,
            ));
        }
        spots.extend(badge_spots(own, BADGE_TUCK, request.full, request.compact));

        let mut best: Option<(f32, PlacedBadge)> = None;
        for spot in spots {
            let r = spot.rect;
            if !within(&page, &r)
                || elements.hits(&r, &mut near, |j| {
                    j != i && overlap(&r, &requests[j].element) > 0.0
                })
                || badges.hits(&r, &mut near, |j| {
                    overlap(&r, &inset(placed_rects[j], -1.0)) > 0.0
                })
            {
                continue;
            }
            let mut cost = HIDES_OWN * overlap(&r, &keep_clear);
            text.for_near(&r, &mut near, |j| cost += HIDES_TEXT * overlap(&r, &ink[j]));
            if best.is_none_or(|(b, _)| cost < b) {
                best = Some((cost, spot));
            }
            if cost == 0.0 {
                break;
            }
        }
        let badge = best.map(|(_, b)| b).or_else(|| {
            // Off other badges always; off other elements too if a corner
            // allows (a box narrower than the badge can't keep it all in).
            let corners: Vec<Rect> = inside_own_box(own, request.compact, page)
                .into_iter()
                .filter(|r| {
                    !badges.hits(r, &mut near, |j| {
                        overlap(r, &inset(placed_rects[j], -1.0)) > 0.0
                    })
                })
                .collect();
            let clear = corners.iter().find(|r| {
                !elements.hits(r, &mut near, |j| {
                    j != i && overlap(r, &requests[j].element) > 0.0
                })
            });
            clear.or(corners.first()).map(|&rect| PlacedBadge {
                rect,
                compact: true,
            })
        });
        if let Some(b) = badge {
            badges.insert(placed_rects.len(), &b.rect);
            placed_rects.push(b.rect);
        }
        out.push(badge);
    }
    out
}

/// Candidate spots around `r` in preference order (see the section
/// comment); above / below tuck `tuck` px into `r`.
fn badge_spots(r: Rect, tuck: f32, full: (f32, f32), compact: (f32, f32)) -> Vec<PlacedBadge> {
    let around = |(w, h): (f32, f32)| {
        // Beside: level with a one-line element, at the top of a tall one.
        let beside_y = if r.height <= h * 2.0 {
            r.y + (r.height - h) / 2.0
        } else {
            r.y
        };
        [
            (r.x, r.y - h + tuck),
            (r.x - w - BADGE_GAP, beside_y),
            (r.x, r.y + r.height - tuck),
            (r.x + r.width + BADGE_GAP, beside_y),
        ]
        .map(|(x, y)| Rect {
            x,
            y,
            width: w,
            height: h,
        })
    };
    let mut spots: Vec<PlacedBadge> = around(full)
        .into_iter()
        .map(|rect| PlacedBadge {
            rect,
            compact: false,
        })
        .collect();
    spots.extend(around(compact).into_iter().map(|rect| PlacedBadge {
        rect,
        compact: true,
    }));
    spots
}

/// Last resort: a `(w, h)` badge in a corner of the part of `r` that's on
/// the page (top-left first), pulled onto the page if the box is smaller
/// than the badge — so it always touches `r`. Empty when `r` is off-page.
fn inside_own_box(r: Rect, (w, h): (f32, f32), page: Rect) -> Vec<Rect> {
    let Some(clip) = intersection(&r, &page) else {
        return Vec::new();
    };
    let (left, right) = (clip.x, clip.x + clip.width - w);
    let (top, bottom) = (clip.y, clip.y + clip.height - h);
    [(left, top), (right, top), (left, bottom), (right, bottom)]
        .into_iter()
        .map(|(x, y)| Rect {
            x: x.min(page.x + page.width - w).max(page.x),
            y: y.min(page.y + page.height - h).max(page.y),
            width: w,
            height: h,
        })
        .collect()
}

fn intersection(a: &Rect, b: &Rect) -> Option<Rect> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right > x && bottom > y).then_some(Rect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

/// Rect indices bucketed into `INDEX_ROW` px bands of the page, so an overlap
/// test only looks at what's in the same bands — a page with thousands of
/// elements or text runs costs per badge what its neighbourhood costs.
/// Rects off the page are not kept (spots never leave the page).
pub(super) struct RowIndex {
    top: f32,
    pub(super) rows: Vec<Vec<usize>>,
}

const INDEX_ROW: f32 = 64.0;

impl RowIndex {
    pub(super) fn new(page: Rect) -> Self {
        let count = (page.height / INDEX_ROW).ceil().max(0.0) as usize + 1;
        RowIndex {
            top: page.y,
            rows: vec![Vec::new(); count],
        }
    }

    /// The bands `r` spans, clamped to the page; empty when it's off-page.
    fn rows_of(&self, r: &Rect) -> std::ops::Range<usize> {
        let last = self.rows.len() as f32 - 1.0;
        let first = ((r.y - self.top) / INDEX_ROW).floor();
        let end = ((r.y + r.height - self.top) / INDEX_ROW).floor();
        if end < 0.0 || first > last || r.height < 0.0 {
            return 0..0;
        }
        first.max(0.0) as usize..end.min(last) as usize + 1
    }

    pub(super) fn insert(&mut self, i: usize, r: &Rect) {
        for row in self.rows_of(r) {
            self.rows[row].push(i);
        }
    }

    /// Calls `f` once for each rect sharing a band with `r`.
    pub(super) fn for_near(&self, r: &Rect, scratch: &mut Vec<usize>, mut f: impl FnMut(usize)) {
        scratch.clear();
        for row in self.rows_of(r) {
            scratch.extend_from_slice(&self.rows[row]);
        }
        scratch.sort_unstable();
        scratch.dedup();
        scratch.iter().for_each(|&i| f(i));
    }

    /// Whether `test` holds for any rect sharing a band with `r`.
    fn hits(&self, r: &Rect, scratch: &mut Vec<usize>, test: impl Fn(usize) -> bool) -> bool {
        let mut hit = false;
        self.for_near(r, scratch, |i| hit = hit || test(i));
        hit
    }
}

pub(super) fn overlap(a: &Rect, b: &Rect) -> f32 {
    let w = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let h = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
}

pub(super) fn within(outer: &Rect, inner: &Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.width <= outer.x + outer.width
        && inner.y + inner.height <= outer.y + outer.height
}

/// `r` shrunk by `by` on every side (grown when negative).
pub(super) fn inset(r: Rect, by: f32) -> Rect {
    Rect {
        x: r.x + by,
        y: r.y + by,
        width: (r.width - 2.0 * by).max(0.0),
        height: (r.height - 2.0 * by).max(0.0),
    }
}

/// Where `commands` (a frame from `human_frame`, window coordinates) paint
/// page text inside `page`: one box per text run, cut to the glyphs' ink
/// band (a line box has leading above and below), so a badge may sit in
/// the gap between two lines.
///
/// Text inside `ClipGroup`s counts only where its clip lets it show (step
/// 3); text inside a `TransformGroup` is in that group's logical space and
/// isn't an obstacle (rotated text is rare and was never counted).
pub fn text_obstacles(commands: &[DisplayCommand], page: Rect) -> Vec<Rect> {
    let mut runs: Vec<(&mb_page::render::TextCommand, Option<Rect>)> = Vec::new();
    collect_text_runs(commands, None, &mut runs);
    runs.into_iter()
        .filter(|(t, _)| !t.text.trim().is_empty())
        // Measuring is the cost (a frame carries every run of the document,
        // most off screen): drop runs that can't reach the page first.
        .filter(|(t, _)| could_reach(t, &page))
        .filter_map(|(t, clip)| {
            let (width, lines) = mb_page::render::measure_text_wrap_with_family(
                &t.text,
                t.font_size,
                t.wrap_width,
                t.font_family.as_deref(),
                t.font_weight,
            );
            let width = t.wrap_width.map_or(width, |w| width.min(w.max(0.0)));
            let line = t.font_size * 1.2;
            let r = Rect {
                x: t.x,
                y: t.y + t.font_size * 0.15,
                width,
                height: line * lines as f32 - t.font_size * 0.25,
            };
            let r = match clip {
                Some(clip) => mb_page::layout::clip::intersect(r, clip)?,
                None => r,
            };
            (overlap(&r, &page) > 0.0).then_some(r)
        })
        .collect()
}

/// Page-space text runs with the clip each paints under (`None` =
/// unclipped); skips `TransformGroup` contents (see `text_obstacles`).
fn collect_text_runs<'a>(
    commands: &'a [DisplayCommand],
    clip: Option<Rect>,
    out: &mut Vec<(&'a mb_page::render::TextCommand, Option<Rect>)>,
) {
    for command in commands {
        match command {
            DisplayCommand::Text(t) => out.push((t, clip)),
            DisplayCommand::ClipGroup(rect, inner) => {
                let inner_clip = match clip {
                    None => Some(*rect),
                    Some(outer) => match mb_page::layout::clip::intersect(outer, *rect) {
                        Some(both) => Some(both),
                        None => continue,
                    },
                };
                collect_text_runs(inner, inner_clip, out);
            }
            // A frame's list has its scroll applied already; one that
            // doesn't reads at offset 0 (compat round 5 1c).
            DisplayCommand::ScrollGroup(_, inner) | DisplayCommand::PinGroup(_, inner) => {
                collect_text_runs(inner, clip, out)
            }
            _ => {}
        }
    }
}

/// Whether text run `t` might paint inside `page`, without measuring it:
/// it starts above the page's bottom edge and, if it starts above the top,
/// its tallest possible wrap (no glyph wider than 1.5 em, or one character
/// per line when the wrap width is narrower than that) reaches the page.
pub(super) fn could_reach(t: &TextCommand, page: &Rect) -> bool {
    if t.y >= page.y + page.height || t.x >= page.x + page.width {
        return false;
    }
    if t.y >= page.y {
        return true;
    }
    let chars = t.text.chars().count() as f32;
    let widest = 1.5 * t.font_size;
    let lines = match t.wrap_width {
        Some(w) if w >= widest => (chars * widest / w).ceil() + 1.0,
        Some(_) => chars,
        None => 1.0,
    };
    t.y + lines.min(chars).max(1.0) * t.font_size * 1.2 > page.y
}

// --------------------------------------------------------- page overlay ---

/// Badges and the target outline, in window coordinates. `scroll_y` is the
/// page's current scroll; `page` the page's area of the window (below the
/// chrome, left of the panel); `ink` where the page paints text
/// ([`text_obstacles`]), so badges can stay off it. `note` labels the target
/// ("The agent wants to press this"). Nothing is drawn over the browser
/// chrome.
pub fn page_overlay(
    elements: &[ElementObservation],
    target: Option<NodeId>,
    note: Option<&str>,
    scroll_y: f32,
    page: Rect,
    ink: &[Rect],
) -> Vec<DisplayCommand> {
    let to_window = |rect: Rect| Rect {
        y: rect.y - scroll_y + CHROME_HEIGHT,
        ..rect
    };
    let visible = |r: &Rect| intersection(r, &page).is_some();

    // Only what's on screen, and at most MAX_BADGES of it (the target
    // always): the placement and the label measuring are per badge.
    let shown: Vec<(String, Rect, bool)> = elements
        .iter()
        .map(|e| (e, to_window(e.rect)))
        .filter(|(_, r)| visible(r))
        .enumerate()
        .filter(|(n, (e, _))| *n < MAX_BADGES || Some(e.id) == target)
        .map(|(_, (e, r))| (format!("e{}", e.id.raw()), r, Some(e.id) == target))
        .collect();
    let wanted: Vec<BadgeRequest> = shown
        .iter()
        .map(|(label, r, outlined)| BadgeRequest {
            element: *r,
            outlined: *outlined,
            full: BadgeStyle::FULL.size(label),
            compact: BadgeStyle::COMPACT.size(label),
        })
        .collect();
    let mut commands = Vec::new();
    let placed = place_badges(&wanted, ink, page);
    for ((label, _, _), placed) in shown.iter().zip(placed) {
        let Some(placed) = placed else { continue };
        let style = if placed.compact {
            BadgeStyle::COMPACT
        } else {
            BadgeStyle::FULL
        };
        commands.push(rounded(p::agent(), placed.rect, style.radius));
        commands.push(text_cmd(
            label.clone(),
            placed.rect.x + style.pad,
            centered_text_y(placed.rect.y, placed.rect.height, style.font),
            style.font,
            p::on_fill(),
            600,
            true,
        ));
    }
    // The target's outline goes over the badges: on a small control
    // (a checkbox at the page margin) the badge would otherwise hide it.
    let mut note_at = None;
    if let Some(target) = target
        && let Some(element) = elements.iter().find(|e| e.id == target)
    {
        let r = to_window(element.rect);
        if visible(&r) {
            // 2 px orange, 2 px clear of the element (board 1 "target").
            // Square corners: the renderer can't stroke a rounded outline.
            commands.extend(outline(
                Rect {
                    x: r.x - 2.0,
                    y: r.y - 2.0,
                    width: r.width + 4.0,
                    height: r.height + 4.0,
                },
                2.0,
                p::person(),
            ));
            note_at = Some(r);
        }
    }
    if let (Some(r), Some(note)) = (note_at, note) {
        // A soft-orange label: what the person is asked about.
        let width = text_width(note, SMALL, false, 700) + 16.0;
        let height = 24.0;
        // Right of the target; the panel (painted later) covers any overflow.
        let (x, y) = (r.x + r.width + 10.0, r.y + (r.height - height) / 2.0);
        let chip = Rect {
            x,
            y: y.max(CHROME_HEIGHT),
            width,
            height,
        };
        commands.push(rounded(p::person_soft(), chip, 6.0));
        commands.push(text(
            note,
            chip.x + 8.0,
            centered_text_y(chip.y, height, SMALL),
            SMALL,
            p::ink(),
            true,
        ));
    }
    commands
}

pub(super) fn outline(r: Rect, w: f32, color: Color) -> [DisplayCommand; 4] {
    [
        DisplayCommand::SolidRect(
            color,
            Rect {
                x: r.x - w,
                y: r.y - w,
                width: r.width + 2.0 * w,
                height: w,
            },
        ),
        DisplayCommand::SolidRect(
            color,
            Rect {
                x: r.x - w,
                y: r.y + r.height,
                width: r.width + 2.0 * w,
                height: w,
            },
        ),
        DisplayCommand::SolidRect(
            color,
            Rect {
                x: r.x - w,
                y: r.y,
                width: w,
                height: r.height,
            },
        ),
        DisplayCommand::SolidRect(
            color,
            Rect {
                x: r.x + r.width,
                y: r.y,
                width: w,
                height: r.height,
            },
        ),
    ]
}
