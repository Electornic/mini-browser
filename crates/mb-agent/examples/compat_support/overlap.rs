// Round 7 0c (docs/compat-round7.md 0단계): pairs of painted text boxes that
// overlap — the "글 겹침" symptom the corpus columns never saw
// (docs/live-qa-2026-12-06.md 3, `live_qa overlap`). Counted on the page's
// display list (page coordinates, the whole page).
//
// A text box: the command's origin, its width (`measure_text_width`, capped
// by the wrap width — the first line's extent), and one painted font size of
// height. The size is the one the rasterizer paints (`painted_font_size` —
// today `font-size: 0` text is painted at 8 px, so it counts; when round 7
// 3a stops painting it, the count follows). Left out: blank text,
// transparent colour, text inside a clip smaller than 2×2 (sr-only), and the
// part of a box outside its innermost clip. A pair counts when the
// intersection is at least 30% of the smaller box (live_qa's rule; live_qa
// also dropped text under 4 px — this column doesn't).
//
// Each pair gets a kind, for the doc's classification:
//   size0 — one of the two has a computed size under 4 px (painted anyway);
//   dup   — the same text within 1 px of the same origin (painted twice);
//   stack — different texts within 1 px of the same origin (boxes piled on
//           one point — enwiki's footer floats);
//   other — the rest (wrapped-text rows, a box over its neighbour, …: read
//           the list).

use std::fmt::Write as _;

use mb_page::layout::Rect;
use mb_page::render::{self, DisplayCommand};

#[derive(Debug, Default)]
pub struct TextOverlap {
    pub texts: usize,
    pub pairs: usize,
    pub size0: usize,
    pub dup: usize,
    pub stack: usize,
    pub other: usize,
    /// `overlap.txt`: counts, then every pair.
    pub text: String,
}

struct TextBox {
    text: String,
    rect: Rect,
    computed_size: f32,
}

fn walk(commands: &[DisplayCommand], clip: Option<Rect>, out: &mut Vec<TextBox>) {
    for command in commands {
        match command {
            DisplayCommand::ClipGroup(rect, inner) => {
                // The innermost clip, intersected with the outer one.
                let inner_clip = match clip {
                    Some(outer) => intersect(*rect, outer).unwrap_or(Rect {
                        x: rect.x,
                        y: rect.y,
                        width: 0.0,
                        height: 0.0,
                    }),
                    None => *rect,
                };
                walk(inner, Some(inner_clip), out);
            }
            DisplayCommand::TransformGroup(_, inner)
            | DisplayCommand::ScrollGroup(_, inner)
            | DisplayCommand::PinGroup(_, inner) => walk(inner, clip, out),
            DisplayCommand::Text(t) => {
                let text = t.text.trim();
                if text.is_empty() || t.color.a == 0 {
                    continue;
                }
                if clip.is_some_and(|r| r.width < 2.0 || r.height < 2.0) {
                    continue;
                }
                let size = render::painted_font_size(t.font_size);
                let (measured, _) = render::measure_text_wrap_with_family(
                    text,
                    t.font_size,
                    None,
                    t.font_family.as_deref(),
                    t.font_weight,
                );
                let width = t.wrap_width.map_or(measured, |w| w.min(measured));
                let mut rect = Rect {
                    x: t.x,
                    y: t.y,
                    width,
                    height: size,
                };
                if let Some(c) = clip {
                    match intersect(rect, c) {
                        Some(r) => rect = r,
                        None => continue,
                    }
                }
                out.push(TextBox {
                    text: text.chars().take(32).collect(),
                    rect,
                    computed_size: t.font_size,
                });
            }
            _ => {}
        }
    }
}

fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.width).min(b.x + b.width);
    let y1 = (a.y + a.height).min(b.y + b.height);
    (x1 > x0 && y1 > y0).then_some(Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    })
}

pub fn text_overlap(commands: &[DisplayCommand]) -> TextOverlap {
    let mut boxes = Vec::new();
    walk(commands, None, &mut boxes);
    let mut out = TextOverlap {
        texts: boxes.len(),
        ..TextOverlap::default()
    };
    let mut lines = String::new();
    // Sweep by x so a 2,000-text page doesn't compare every pair.
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|&a, &b| boxes[a].rect.x.total_cmp(&boxes[b].rect.x));
    for (k, &i) in order.iter().enumerate() {
        let a = &boxes[i];
        for &j in &order[k + 1..] {
            let b = &boxes[j];
            if b.rect.x >= a.rect.x + a.rect.width {
                break;
            }
            let Some(common) = intersect(a.rect, b.rect) else {
                continue;
            };
            let smaller = (a.rect.width * a.rect.height)
                .min(b.rect.width * b.rect.height)
                .max(1.0);
            if common.width * common.height / smaller < 0.3 {
                continue;
            }
            out.pairs += 1;
            let kind = if a.computed_size < 4.0 || b.computed_size < 4.0 {
                out.size0 += 1;
                "size0"
            } else if (a.rect.x - b.rect.x).abs() < 1.0 && (a.rect.y - b.rect.y).abs() < 1.0 {
                if a.text == b.text {
                    out.dup += 1;
                    "dup"
                } else {
                    out.stack += 1;
                    "stack"
                }
            } else {
                out.other += 1;
                "other"
            };
            // Document order inside the line (the first-painted first).
            let (first, second) = if i < j { (a, b) } else { (b, a) };
            let _ = writeln!(
                lines,
                "{kind}\t{:?} @({:.0},{:.0}) {:.0}px\t{:?} @({:.0},{:.0}) {:.0}px",
                first.text,
                first.rect.x,
                first.rect.y,
                first.computed_size,
                second.text,
                second.rect.x,
                second.rect.y,
                second.computed_size,
            );
        }
    }
    let _ = writeln!(
        out.text,
        "# round 7 0c — overlapping painted text pairs (page coordinates)\n\
         texts {}\tpairs {}\tsize0 {}\tdup {}\tstack {}\tother {}",
        out.texts, out.pairs, out.size0, out.dup, out.stack, out.other
    );
    out.text.push_str(&lines);
    out
}
