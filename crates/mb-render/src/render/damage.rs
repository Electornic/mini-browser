// Frame-to-frame damage: where a new display list paints differently from
// the last one presented, so a window can skip a frame that changed nothing
// and repaint only a small area for one that changed a little (the caret
// blink — idle CPU, not correctness: the result must be pixel-identical to
// a full raster).
//
// The diff is positional: the common prefix and suffix of the two lists are
// unchanged, and the commands in between (on both sides) are what moved.
// Their union is the damaged area — or the whole frame when one of them has
// no bounds known without shaping (text) or is too big to be worth it.

use super::DisplayCommand;
use super::raster::{conservative_bounds, rasterize_into};
use crate::layout::Rect;

/// How a new frame differs from the last one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Damage {
    /// Nothing changed: the last frame's pixels stand.
    None,
    /// Only pixels inside this rectangle (the lists' coordinates) can differ.
    Rect(Rect),
    /// Repaint everything.
    Full,
}

/// What differs between `old` and `new`. Same coordinates (and scale) on
/// both sides; the caller handles a size or scale change as `Full`.
pub fn damage_between(old: &[DisplayCommand], new: &[DisplayCommand]) -> Damage {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if prefix == old.len() && prefix == new.len() {
        return Damage::None;
    }
    let max_suffix = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    let changed = old[prefix..old.len() - suffix]
        .iter()
        .chain(&new[prefix..new.len() - suffix]);
    let mut area: Option<Rect> = None;
    for command in changed {
        // Text paints where its shaping says: not known here.
        let Some(bounds) = conservative_bounds(command).filter(|b| b.width.is_finite()) else {
            return Damage::Full;
        };
        area = Some(match area {
            None => bounds,
            Some(acc) => union(acc, bounds),
        });
    }
    match area {
        // Only empty commands changed (or moved): nothing to paint.
        None => Damage::None,
        Some(rect) => Damage::Rect(rect),
    }
}

/// A device-pixel rectangle `x0..x1` × `y0..y1` (half-open).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRegion {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl PixelRegion {
    /// `rect` grown to whole pixels plus `pad` on every side, inside a
    /// `width` × `height` buffer. `None` when nothing of it is inside.
    pub fn covering(rect: Rect, pad: f32, width: usize, height: usize) -> Option<Self> {
        if !(rect.x.is_finite()
            && rect.y.is_finite()
            && rect.width.is_finite()
            && rect.height.is_finite())
        {
            return None;
        }
        let clamp = |v: f32, hi: usize| v.clamp(0.0, hi as f32) as usize;
        let region = Self {
            x0: clamp((rect.x - pad).floor(), width),
            y0: clamp((rect.y - pad).floor(), height),
            x1: clamp((rect.x + rect.width + pad).ceil(), width),
            y1: clamp((rect.y + rect.height + pad).ceil(), height),
        };
        (region.x1 > region.x0 && region.y1 > region.y0).then_some(region)
    }

    pub fn width(&self) -> usize {
        self.x1 - self.x0
    }

    pub fn height(&self) -> usize {
        self.y1 - self.y0
    }

    pub fn area(&self) -> usize {
        self.width() * self.height()
    }
}

/// Repaint only `region` of a `width` × `height` frame in `target` (the
/// rest of `target` keeps the last frame's pixels): the same pixels a full
/// `rasterize_into` of `commands` would put there. Commands that can't
/// reach the region are left out before anything is shaped, so a caret
/// blink in the chrome doesn't reshape the page's text.
pub fn rasterize_region_into(
    commands: &[DisplayCommand],
    width: usize,
    height: usize,
    target: &mut [u32],
    region: PixelRegion,
) {
    if region.x1 > width || region.y1 > height || target.len() < width * height {
        rasterize_into(commands, width, height, target);
        return;
    }
    let area = Rect {
        x: region.x0 as f32,
        y: region.y0 as f32,
        width: region.width() as f32,
        height: region.height() as f32,
    };
    // An integer shift: every primitive covers the same pixels, moved.
    let reaching = super::translate(cull(commands, area), -area.x, -area.y);
    let mut scratch = vec![0u32; region.area()];
    rasterize_into(&reaching, region.width(), region.height(), &mut scratch);
    for (row, line) in scratch.chunks_exact(region.width()).enumerate() {
        let start = (region.y0 + row) * width + region.x0;
        target[start..start + region.width()].copy_from_slice(line);
    }
}

/// The commands that may paint inside `area`, groups kept (with only their
/// reaching children) so clipping and paint order are unchanged.
fn cull(commands: &[DisplayCommand], area: Rect) -> Vec<DisplayCommand> {
    let mut out = Vec::new();
    for command in commands {
        match command {
            DisplayCommand::ClipGroup(clip, inner) => {
                if overlaps(*clip, area) {
                    let inner = cull(inner, area);
                    if !inner.is_empty() {
                        out.push(DisplayCommand::ClipGroup(*clip, inner));
                    }
                }
            }
            DisplayCommand::ScrollGroup(node, inner) => {
                let inner = cull(inner, area);
                if !inner.is_empty() {
                    out.push(DisplayCommand::ScrollGroup(*node, inner));
                }
            }
            DisplayCommand::PinGroup(node, inner) => {
                let inner = cull(inner, area);
                if !inner.is_empty() {
                    out.push(DisplayCommand::PinGroup(*node, inner));
                }
            }
            other => match conservative_bounds(other) {
                Some(bounds) if !overlaps(bounds, area) => {}
                _ => out.push(other.clone()),
            },
        }
    }
    out
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn union(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::css::Color;
    use crate::render::{TextCommand, rasterize};

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn solid(r: u8, area: Rect) -> DisplayCommand {
        DisplayCommand::SolidRect(
            Color {
                r,
                g: 40,
                b: 90,
                a: 255,
            },
            area,
        )
    }

    fn text(s: &str, x: f32, y: f32) -> DisplayCommand {
        DisplayCommand::Text(TextCommand {
            text: s.into(),
            x,
            y,
            color: Color::BLACK,
            font_size: 16.0,
            wrap_width: None,
            font_family: None,
            font_weight: 400,
        })
    }

    /// A page (text, a clipped group) under a chrome strip, with or
    /// without the address bar caret.
    fn frame(caret: bool) -> Vec<DisplayCommand> {
        let mut commands = vec![
            solid(200, rect(0.0, 0.0, 120.0, 90.0)),
            text("page text", 4.0, 40.0),
            DisplayCommand::ClipGroup(
                rect(10.0, 50.0, 60.0, 30.0),
                vec![
                    solid(10, rect(0.0, 45.0, 100.0, 50.0)),
                    text("clipped", 12.0, 55.0),
                ],
            ),
            solid(240, rect(0.0, 0.0, 120.0, 20.0)),
            text("example.com", 6.0, 4.0),
        ];
        if caret {
            commands.push(solid(0, rect(70.0, 4.0, 1.0, 12.0)));
        }
        commands
    }

    #[test]
    fn an_unchanged_frame_has_no_damage() {
        assert_eq!(damage_between(&frame(true), &frame(true)), Damage::None);
    }

    #[test]
    fn a_caret_toggle_damages_only_the_caret() {
        let caret = rect(70.0, 4.0, 1.0, 12.0);
        assert_eq!(
            damage_between(&frame(false), &frame(true)),
            Damage::Rect(caret)
        );
        assert_eq!(
            damage_between(&frame(true), &frame(false)),
            Damage::Rect(caret)
        );
    }

    #[test]
    fn changed_text_damages_everything() {
        // Where text paints is only known after shaping.
        let mut changed = frame(true);
        changed[1] = text("other text", 4.0, 40.0);
        assert_eq!(damage_between(&frame(true), &changed), Damage::Full);
    }

    #[test]
    fn a_region_repaint_matches_a_full_raster() {
        // The caret toggle repainted in place gives the same pixels as
        // drawing the new frame from scratch — both ways.
        let (width, height) = (120, 90);
        for (before, after) in [(false, true), (true, false)] {
            let mut pixels = rasterize(&frame(before), width, height);
            let Damage::Rect(area) = damage_between(&frame(before), &frame(after)) else {
                panic!("a caret toggle is a small damage");
            };
            let region = PixelRegion::covering(area, 2.0, width, height).unwrap();
            rasterize_region_into(&frame(after), width, height, &mut pixels, region);
            assert_eq!(pixels, rasterize(&frame(after), width, height));
        }
    }

    #[test]
    fn a_region_repaint_matches_inside_a_clip_and_over_text() {
        // A region over the clipped group and the page text: the group's
        // clip and the text's glyphs land exactly as in a full raster.
        let (width, height) = (120, 90);
        let old = frame(false);
        let mut new = frame(false);
        new[0] = solid(150, rect(0.0, 0.0, 120.0, 90.0));
        let mut pixels = rasterize(&old, width, height);
        let region = PixelRegion {
            x0: 2,
            y0: 30,
            x1: 90,
            y1: 70,
        };
        rasterize_region_into(&new, width, height, &mut pixels, region);
        let full = rasterize(&new, width, height);
        let old_pixels = rasterize(&old, width, height);
        for y in 0..height {
            for x in 0..width {
                let i = y * width + x;
                let inside =
                    (region.x0..region.x1).contains(&x) && (region.y0..region.y1).contains(&y);
                let want = if inside { full[i] } else { old_pixels[i] };
                assert_eq!(pixels[i], want, "pixel ({x}, {y})");
            }
        }
    }

    #[test]
    fn far_away_commands_are_left_out_before_shaping() {
        // A chrome-strip repaint doesn't touch the page's text further
        // down (shaping it was the idle cost), nor a clip group off to
        // the side.
        let commands = vec![
            text("chrome", 4.0, 4.0),
            text("page paragraph", 4.0, 300.0),
            DisplayCommand::ClipGroup(
                rect(0.0, 400.0, 100.0, 100.0),
                vec![text("inside", 0.0, 410.0)],
            ),
            solid(0, rect(500.0, 0.0, 10.0, 10.0)),
        ];
        let kept = cull(&commands, rect(0.0, 0.0, 200.0, 40.0));
        assert_eq!(kept, vec![commands[0].clone()]);
    }
}
