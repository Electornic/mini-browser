// Frame-to-frame damage: where a new display list paints differently from
// the last one presented, so a window can skip a frame that changed nothing
// and repaint only a small area for one that changed a little (the caret
// blink, a keystroke in a field — idle and typing CPU, not correctness:
// the result must be pixel-identical to a full raster).
//
// The diff matches the two lists' equal commands in order (round 5.5
// stage 6, Q4′): the common prefix and suffix, then, in between, a greedy
// walk that pairs equal commands at the same place or a few places ahead.
// Every command left unpaired (on either side) is what changed; the union
// of their bounds is the damaged area. Any order-preserving pairing of
// equal commands is sound: at a pixel outside that union, the commands
// that cover it are the paired ones — the same commands, in the same
// order, on both sides — so it paints the same. (Positional prefix and
// suffix alone lumped everything between a field's text near the top of
// the list and its caret near the bottom into the damage: 5153 commands
// for 3 changed ones on enwiki.)
//
// Text has no width known without shaping: its bounds run to the right
// edge (and, wrapped, to the bottom) — a band the caller clamps to the
// frame, not the whole frame.

use super::DisplayCommand;
use super::raster::{conservative_bounds, rasterize_into, rasterize_region_of_into};
use crate::layout::Rect;

/// How a new frame differs from the last one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Damage {
    /// Nothing changed: the last frame's pixels stand.
    None,
    /// Only pixels inside this rectangle (the lists' coordinates) can differ.
    /// Its width or height can be infinite (text: up to the frame's right
    /// or bottom edge) — clamp it to the frame ([`PixelRegion::covering`]).
    Rect(Rect),
    /// Repaint everything.
    Full,
}

/// How far ahead the in-between walk looks for a command that was
/// inserted or removed (a preedit run, a caret, an underline appearing).
const LOOKAHEAD: usize = 8;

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
    let old = &old[prefix..old.len() - suffix];
    let new = &new[prefix..new.len() - suffix];
    let mut area: Option<Rect> = None;
    let mut add = |command: &DisplayCommand| -> bool {
        // No bounds at all (a non-finite position): give up on a region.
        let Some(bounds) = conservative_bounds(command) else {
            return false;
        };
        area = Some(match area {
            None => bounds,
            Some(acc) => union(acc, bounds),
        });
        true
    };
    let (mut i, mut j) = (0, 0);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            i += 1;
            j += 1;
            continue;
        }
        // The nearest resync: `d` commands removed from `old`, or `d`
        // inserted into `new`; otherwise this pair was replaced.
        let resync = (1..=LOOKAHEAD).find_map(|d| {
            if old.get(i + d) == Some(&new[j]) {
                Some((d, 0))
            } else if new.get(j + d) == Some(&old[i]) {
                Some((0, d))
            } else {
                None
            }
        });
        let (skip_old, skip_new) = resync.unwrap_or((1, 1));
        for command in old[i..i + skip_old].iter().chain(&new[j..j + skip_new]) {
            if !add(command) {
                return Damage::Full;
            }
        }
        i += skip_old;
        j += skip_new;
    }
    for command in old[i..].iter().chain(&new[j..]) {
        if !add(command) {
            return Damage::Full;
        }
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
        // An infinite width or height (text — see `Damage::Rect`) runs to
        // the buffer's edge.
        if !(rect.x.is_finite()
            && rect.y.is_finite()
            && !rect.width.is_nan()
            && !rect.height.is_nan())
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
    rasterize_region_of_into(
        &cull(commands, area),
        width,
        height,
        target,
        (region.x0, region.y0, region.x1, region.y1),
    );
}

/// Where `command` may paint (text: open to the right and, wrapped,
/// downwards); `None` = unknown (a non-finite position).
pub fn painted_bounds(command: &DisplayCommand) -> Option<Rect> {
    conservative_bounds(command)
}

/// The commands that may paint inside `area` (in the commands' own
/// coordinates), groups kept with only their reaching children so clipping
/// and paint order are unchanged — rastering the result inside `area` gives
/// the same pixels as rastering all of `commands` there. For a window that
/// repaints a few regions of a long page (round 7 4a): cut first, then
/// translate and scale only what is left.
pub fn cull_to(commands: &[DisplayCommand], area: Rect) -> Vec<DisplayCommand> {
    cull(commands, area)
}

/// The commands that may paint inside `area`, groups kept (with only their
/// reaching children) so clipping and paint order are unchanged.
fn cull(commands: &[DisplayCommand], area: Rect) -> Vec<DisplayCommand> {
    // A pixel's worth of slack: the rasterizer snaps edges to pixels (a
    // non-anti-aliased rect half a pixel wide just off the left edge still
    // fills column 0), so a command can paint up to a pixel outside its
    // bounds. Keeping one more command never changes a pixel.
    cull_within(
        commands,
        Rect {
            x: area.x - 1.0,
            y: area.y - 1.0,
            width: area.width + 2.0,
            height: area.height + 2.0,
        },
    )
}

fn cull_within(commands: &[DisplayCommand], area: Rect) -> Vec<DisplayCommand> {
    let mut out = Vec::new();
    for command in commands {
        match command {
            DisplayCommand::ClipGroup(clip, inner) => {
                if overlaps(*clip, area) {
                    let inner = cull_within(inner, area);
                    if !inner.is_empty() {
                        out.push(DisplayCommand::ClipGroup(*clip, inner));
                    }
                }
            }
            DisplayCommand::ScrollGroup(node, inner) => {
                let inner = cull_within(inner, area);
                if !inner.is_empty() {
                    out.push(DisplayCommand::ScrollGroup(*node, inner));
                }
            }
            DisplayCommand::PinGroup(node, inner) => {
                let inner = cull_within(inner, area);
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
            line_height: None,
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
    fn changed_one_line_text_damages_a_band_to_the_right_edge() {
        // Where text ends is only known after shaping: from a glyph's size
        // left of and above its origin, four sizes tall, to the right edge.
        let mut changed = frame(true);
        changed[1] = text("other text", 4.0, 40.0);
        assert_eq!(
            damage_between(&frame(true), &changed),
            Damage::Rect(rect(-12.0, 24.0, f32::INFINITY, 64.0))
        );
        // The caller's clamp makes it a band of the frame.
        let Damage::Rect(band) = damage_between(&frame(true), &changed) else {
            unreachable!()
        };
        assert_eq!(
            PixelRegion::covering(band, 2.0, 120, 90),
            Some(PixelRegion {
                x0: 0,
                y0: 22,
                x1: 120,
                y1: 90
            })
        );
    }

    #[test]
    fn an_inserted_or_removed_command_damages_only_itself() {
        let mut more = frame(false);
        let dot = rect(30.0, 60.0, 4.0, 4.0);
        more.insert(2, solid(0, dot));
        assert_eq!(damage_between(&frame(false), &more), Damage::Rect(dot));
        assert_eq!(damage_between(&more, &frame(false)), Damage::Rect(dot));
    }

    #[test]
    fn changes_far_apart_in_the_list_leave_out_what_lies_between() {
        // A field's text near the top of the list and its caret near the
        // bottom (enwiki: 5153 commands between) — only those two count.
        let row = |r: u8, caret_x: f32| {
            let mut list = vec![solid(r, rect(0.0, 0.0, 10.0, 10.0))];
            list.extend((0..50).map(|i| solid(9, rect(i as f32 * 2.0, 50.0, 1.0, 1.0))));
            list.push(solid(0, rect(caret_x, 2.0, 1.0, 6.0)));
            list
        };
        assert_eq!(
            damage_between(&row(1, 4.0), &row(2, 6.0)),
            Damage::Rect(rect(0.0, 0.0, 10.0, 10.0))
        );
    }

    /// xorshift64 — the property test's own small generator.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }

        fn coord(&mut self, max: u64) -> f32 {
            self.below(max * 2) as f32 / 2.0 - 4.0
        }

        fn command(&mut self, depth: u32) -> DisplayCommand {
            let (x, y) = (self.coord(64), self.coord(48));
            match self.below(if depth > 0 { 9 } else { 7 }) {
                0 | 1 => solid(
                    self.below(256) as u8,
                    rect(
                        x,
                        y,
                        self.below(30) as f32 + 0.5,
                        self.below(20) as f32 + 0.5,
                    ),
                ),
                2 => text(
                    ["a", "ab", "가", "x y", "안녕"][self.below(5) as usize],
                    x,
                    y,
                ),
                3 => DisplayCommand::RoundedRect(
                    crate::css::Color::BLACK,
                    rect(x, y, 9.0, 7.0),
                    Default::default(),
                ),
                4 => {
                    let r = self.below(5) as f32;
                    DisplayCommand::RoundedBorder(crate::render::RoundedBorderCommand {
                        rect: rect(x, y, 12.5, 9.0),
                        radii: crate::render::CornerRadii {
                            tl: r,
                            tr: r,
                            br: 0.0,
                            bl: r,
                        },
                        widths: [1.0, 2.5, 1.0, 0.5],
                        colors: [crate::css::Color::BLACK; 4],
                    })
                }
                5 => DisplayCommand::BoxShadow(crate::render::ShadowCommand {
                    rect: rect(x, y, 10.0, 6.0),
                    blur_radius: self.below(9) as f32,
                    color: crate::css::Color::BLACK,
                    hole: None,
                }),
                6 => DisplayCommand::RoundedRect(
                    crate::css::Color::BLACK,
                    rect(x, y, 11.0, 8.5),
                    crate::render::CornerRadii {
                        tl: 3.0,
                        tr: 3.0,
                        br: 3.0,
                        bl: 3.0,
                    },
                ),
                7 => {
                    let matrix = crate::render::Affine::translate(x, y)
                        .compose(crate::render::Affine::rotate(self.below(7) as f32 * 0.2));
                    let inner = (0..1 + self.below(3))
                        .map(|_| self.command(depth - 1))
                        .collect();
                    DisplayCommand::TransformGroup(matrix, inner)
                }
                _ => {
                    let clip = rect(x, y, 20.0, 14.0);
                    let inner = (0..1 + self.below(3))
                        .map(|_| self.command(depth - 1))
                        .collect();
                    DisplayCommand::ClipGroup(clip, inner)
                }
            }
        }
    }

    #[test]
    fn a_region_repaint_after_random_edits_matches_a_full_raster() {
        // Any order-preserving pairing of equal commands is sound: repaint
        // only the damage over the old pixels and get the new frame's.
        let (width, height) = (64, 48);
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let (mut regions, mut nothing) = (0, 0);
        for case in 0..1000 {
            let old: Vec<_> = (0..4 + rng.below(20)).map(|_| rng.command(1)).collect();
            let mut new = old.clone();
            for _ in 0..1 + rng.below(4) {
                let at = rng.below(new.len() as u64 + 1) as usize;
                match rng.below(4) {
                    0 => new.insert(at, rng.command(1)),
                    1 if at < new.len() => {
                        new.remove(at);
                    }
                    2 if at < new.len() => new[at] = rng.command(1),
                    _ if at + 1 < new.len() => new.swap(at, at + 1),
                    _ => {}
                }
            }
            let mut pixels = rasterize(&old, width, height);
            match damage_between(&old, &new) {
                Damage::Full => continue,
                Damage::None => nothing += 1,
                Damage::Rect(area) => {
                    if let Some(region) = PixelRegion::covering(area, 2.0, width, height) {
                        regions += 1;
                        rasterize_region_into(&new, width, height, &mut pixels, region);
                    }
                }
            }
            assert_eq!(pixels, rasterize(&new, width, height), "case {case}");
        }
        // The property ran on real regions, not only full repaints.
        assert!(
            regions > 150 && nothing > 0,
            "{regions} regions, {nothing} none"
        );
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
