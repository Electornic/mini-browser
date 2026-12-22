//! Canvas paths: points are kept in canvas pixels — the transform is applied
//! as each is added (HTML: a later `scale()` doesn't move what is already in
//! the path).

use std::borrow::Cow;

use tiny_skia::{Path, PathBuilder, PathStroker, Transform};

use super::LineStyle;

type Point = (f64, f64);

/// The most segments one path takes; the rest are dropped (a page that adds
/// points forever without `beginPath()`).
const MAX_SEGMENTS: usize = 1_000_000;

/// How far past the canvas's edges a path goes to the rasteriser; what is
/// further out is folded onto that border ([`CanvasPath::fitted`]).
const MARGIN: f64 = 16.0;

/// Coordinates handed to the stroker stay inside this (`f32` arithmetic).
const MAX_COORDINATE: f64 = 1e9;

/// Points are kept inside this, so that arithmetic on them (a hit test's
/// products) stays finite under a transform of any scale.
const FAR: f64 = 1e30;

/// `[a, b, c, d, e, f]` of `setTransform`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix(pub [f64; 6]);

impl Matrix {
    pub const IDENTITY: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn apply(&self, (x, y): Point) -> Point {
        let [a, b, c, d, e, f] = self.0;
        // Infinities can cancel out. No comparison holds for a NaN, and
        // everything after this decides by comparing.
        let near = |v: f64| {
            if v.is_nan() { 0.0 } else { v.clamp(-FAR, FAR) }
        };
        (near(a * x + c * y + e), near(b * x + d * y + f))
    }

    /// `self` with `next` applied first (`ctx.transform`).
    pub fn then(&self, next: Matrix) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [na, nb, nc, nd, ne, nf] = next.0;
        Self([
            a * na + c * nb,
            b * na + d * nb,
            a * nc + c * nd,
            b * nc + d * nd,
            a * ne + c * nf + e,
            b * ne + d * nf + f,
        ])
    }

    /// `None` when it squashes the plane (or isn't finite): nothing drawn
    /// through it shows.
    pub fn inverse(&self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if det == 0.0 || !det.is_finite() || !e.is_finite() || !f.is_finite() {
            return None;
        }
        Some(Self([
            d / det,
            -b / det,
            -c / det,
            a / det,
            (c * f - d * e) / det,
            (b * e - a * f) / det,
        ]))
    }

    pub(super) fn to_skia(self) -> Transform {
        let [a, b, c, d, e, f] = self.0.map(|v| v as f32);
        Transform::from_row(a, b, c, d, e, f)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Segment {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CanvasPath {
    segments: Vec<Segment>,
    /// The current subpath's first and last points.
    start: Option<Point>,
    last: Option<Point>,
}

/// An ellipse arc as `arc()` / `ellipse()` name it.
#[derive(Debug, Clone, Copy)]
pub struct Arc {
    pub center: Point,
    pub radii: (f64, f64),
    pub rotation: f64,
    pub from: f64,
    pub to: f64,
    pub counterclockwise: bool,
}

/// A rectangle's four corner radii (`roundRect`), clockwise from its
/// (x, y) corner.
pub type CornerRadii = [(f64, f64); 4];

impl CanvasPath {
    /// The path an SVG `d` string draws, up to its first error.
    pub fn from_svg(d: &str) -> Self {
        use svgtypes::SimplePathSegment as S;
        let mut path = Self::default();
        let m = &Matrix::IDENTITY;
        for segment in svgtypes::SimplifyingPathParser::from(d) {
            let Ok(segment) = segment else { break };
            match segment {
                S::MoveTo { x, y } => path.move_to(m, (x, y)),
                S::LineTo { x, y } => path.line_to(m, (x, y)),
                S::CurveTo {
                    x1,
                    y1,
                    x2,
                    y2,
                    x,
                    y,
                } => path.cubic_to(m, (x1, y1), (x2, y2), (x, y)),
                S::Quadratic { x1, y1, x, y } => path.quad_to(m, (x1, y1), (x, y)),
                S::ClosePath => path.close(),
            }
        }
        path
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    fn push(&mut self, segment: Segment) {
        if self.segments.len() < MAX_SEGMENTS {
            self.segments.push(segment);
        }
    }

    pub fn move_to(&mut self, m: &Matrix, p: Point) {
        let p = m.apply(p);
        self.push(Segment::Move(p));
        self.start = Some(p);
        self.last = Some(p);
    }

    pub fn close(&mut self) {
        // A path with no subpath, or one of a single `moveTo`, has nothing
        // to close.
        if self.last.is_some() && !matches!(self.segments.last(), Some(Segment::Close) | None) {
            self.push(Segment::Close);
            self.last = self.start;
        }
    }

    pub fn line_to(&mut self, m: &Matrix, p: Point) {
        if self.last.is_none() {
            return self.move_to(m, p);
        }
        let p = m.apply(p);
        self.push(Segment::Line(p));
        self.last = Some(p);
    }

    pub fn quad_to(&mut self, m: &Matrix, c: Point, p: Point) {
        if self.last.is_none() {
            self.move_to(m, c);
        }
        let p = m.apply(p);
        self.push(Segment::Quad(m.apply(c), p));
        self.last = Some(p);
    }

    pub fn cubic_to(&mut self, m: &Matrix, c1: Point, c2: Point, p: Point) {
        if self.last.is_none() {
            self.move_to(m, c1);
        }
        let p = m.apply(p);
        self.push(Segment::Cubic(m.apply(c1), m.apply(c2), p));
        self.last = Some(p);
    }

    pub fn rect(&mut self, m: &Matrix, (x, y): Point, (w, h): Point) {
        self.move_to(m, (x, y));
        self.line_to(m, (x + w, y));
        self.line_to(m, (x + w, y + h));
        self.line_to(m, (x, y + h));
        self.close();
    }

    /// `radii` non-negative; scaled down together where two don't fit a
    /// side (CSS corner overlap). A negative width or height mirrors.
    pub fn round_rect(&mut self, m: &Matrix, (x, y): Point, (w, h): Point, mut radii: CornerRadii) {
        let (aw, ah) = (w.abs(), h.abs());
        let fit = |side: f64, sum: f64| if sum > side { side / sum } else { 1.0 };
        let scale = fit(aw, radii[0].0 + radii[1].0)
            .min(fit(ah, radii[1].1 + radii[2].1))
            .min(fit(aw, radii[2].0 + radii[3].0))
            .min(fit(ah, radii[3].1 + radii[0].1));
        for r in &mut radii {
            *r = (r.0 * scale, r.1 * scale);
        }
        // From the (x, y) corner, growing along the signs of w and h.
        let (sx, sy) = (w.signum(), h.signum());
        let at = |dx: f64, dy: f64| (x + sx * dx, y + sy * dy);
        // How far a quarter circle's control points sit from its corner.
        const K: f64 = 1.0 - 0.552_284_749_8;
        let [tl, tr, br, bl] = radii;
        self.move_to(m, at(tl.0, 0.0));
        self.line_to(m, at(aw - tr.0, 0.0));
        self.cubic_to(m, at(aw - tr.0 * K, 0.0), at(aw, tr.1 * K), at(aw, tr.1));
        self.line_to(m, at(aw, ah - br.1));
        self.cubic_to(
            m,
            at(aw, ah - br.1 * K),
            at(aw - br.0 * K, ah),
            at(aw - br.0, ah),
        );
        self.line_to(m, at(bl.0, ah));
        self.cubic_to(
            m,
            at(bl.0 * K, ah),
            at(0.0, ah - bl.1 * K),
            at(0.0, ah - bl.1),
        );
        self.line_to(m, at(0.0, tl.1));
        self.cubic_to(m, at(0.0, tl.1 * K), at(tl.0 * K, 0.0), at(tl.0, 0.0));
        self.close();
        self.move_to(m, (x, y));
    }

    pub fn arc(&mut self, m: &Matrix, arc: Arc) {
        use std::f64::consts::{FRAC_PI_4, TAU};
        let (cx, cy) = arc.center;
        let (rx, ry) = arc.radii;
        let (sin_r, cos_r) = arc.rotation.sin_cos();
        let at = |x: f64, y: f64| {
            let (x, y) = (x * rx, y * ry);
            (cx + x * cos_r - y * sin_r, cy + x * sin_r + y * cos_r)
        };
        // HTML: a turn or more in the drawing direction is the whole
        // ellipse; else the way round from `from` to `to`.
        let turn = arc.to - arc.from;
        let sweep = if arc.counterclockwise {
            if turn <= -TAU {
                -TAU
            } else if turn > 0.0 {
                -(TAU - turn % TAU)
            } else {
                turn
            }
        } else if turn >= TAU {
            TAU
        } else if turn < 0.0 {
            TAU - (-turn) % TAU
        } else {
            turn
        };
        // Within a turn: adding a step to a huge angle would lose it.
        let from = arc.from % TAU;
        self.line_to(m, at(from.cos(), from.sin()));
        if sweep == 0.0 {
            return;
        }
        // An eighth of a turn each, at most: a cubic that long is off a
        // circle by 4e-6 of its radius.
        let pieces = (sweep.abs() / FRAC_PI_4 - 1e-9).ceil().clamp(1.0, 8.0);
        let step = sweep / pieces;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        for i in 0..pieces as u32 {
            let a = from + step * f64::from(i);
            let b = a + step;
            let ((sa, ca), (sb, cb)) = (a.sin_cos(), b.sin_cos());
            self.cubic_to(
                m,
                at(ca - k * sa, sa + k * ca),
                at(cb + k * sb, sb - k * cb),
                at(cb, sb),
            );
        }
    }

    /// `arcTo(x1, y1, x2, y2, radius)`.
    pub fn arc_to(&mut self, m: &Matrix, p1: Point, p2: Point, radius: f64) {
        let Some(last) = self.last else {
            return self.move_to(m, p1);
        };
        // The tangent circle is found in user space.
        let Some(p0) = m.inverse().map(|inverse| inverse.apply(last)) else {
            return;
        };
        let (ax, ay) = (p0.0 - p1.0, p0.1 - p1.1);
        let (bx, by) = (p2.0 - p1.0, p2.1 - p1.1);
        let (la, lb) = (ax.hypot(ay), bx.hypot(by));
        let cross = ax * by - ay * bx;
        // Points on one line (or the same), or no radius: a straight line.
        if la == 0.0 || lb == 0.0 || radius == 0.0 || (cross / (la * lb)).abs() < 1e-9 {
            return self.line_to(m, p1);
        }
        let cos = (ax * bx + ay * by) / (la * lb);
        // Corner to tangent point: r / tan(θ/2).
        let tangent = radius * ((1.0 + cos) / (1.0 - cos)).sqrt();
        let t0 = (p1.0 + ax / la * tangent, p1.1 + ay / la * tangent);
        let t1 = (p1.0 + bx / lb * tangent, p1.1 + by / lb * tangent);
        // The centre: from the first tangent point, a radius towards the
        // second leg.
        let side = if cross > 0.0 { 1.0 } else { -1.0 };
        let center = (
            t0.0 - side * ay / la * radius,
            t0.1 + side * ax / la * radius,
        );
        self.arc(
            m,
            Arc {
                center,
                radii: (radius, radius),
                rotation: 0.0,
                from: (t0.1 - center.1).atan2(t0.0 - center.0),
                to: (t1.1 - center.1).atan2(t1.0 - center.0),
                counterclockwise: cross > 0.0,
            },
        );
    }

    /// Add another path's subpaths through `m` (`Path2D.addPath`).
    pub fn add(&mut self, other: &CanvasPath, m: &Matrix) {
        for segment in &other.segments {
            let mapped = match *segment {
                Segment::Move(p) => Segment::Move(m.apply(p)),
                Segment::Line(p) => Segment::Line(m.apply(p)),
                Segment::Quad(c, p) => Segment::Quad(m.apply(c), m.apply(p)),
                Segment::Cubic(c1, c2, p) => Segment::Cubic(m.apply(c1), m.apply(c2), m.apply(p)),
                Segment::Close => Segment::Close,
            };
            self.push(mapped);
        }
        if !other.segments.is_empty() {
            self.start = other.start.map(|p| m.apply(p));
            self.last = other.last.map(|p| m.apply(p));
        }
    }

    /// For `tiny-skia`. `None` when there is nothing to draw.
    pub(super) fn to_skia(&self) -> Option<Path> {
        let point = |(x, y): Point| {
            let clamp = |v: f64| v.clamp(-MAX_COORDINATE, MAX_COORDINATE) as f32;
            (clamp(x), clamp(y))
        };
        let mut out = PathBuilder::with_capacity(self.segments.len(), self.segments.len() * 2);
        for segment in &self.segments {
            match *segment {
                Segment::Move(p) => {
                    let (x, y) = point(p);
                    out.move_to(x, y);
                }
                Segment::Line(p) => {
                    let (x, y) = point(p);
                    out.line_to(x, y);
                }
                Segment::Quad(c, p) => {
                    let ((cx, cy), (x, y)) = (point(c), point(p));
                    out.quad_to(cx, cy, x, y);
                }
                Segment::Cubic(c1, c2, p) => {
                    let ((ax, ay), (bx, by), (x, y)) = (point(c1), point(c2), point(p));
                    out.cubic_to(ax, ay, bx, by, x, y);
                }
                Segment::Close => out.close(),
            }
        }
        out.finish()
    }

    /// The path as it shows on a `width` × `height` canvas, with nothing far
    /// outside it: the rasteriser's fixed-point edges are neither exact nor
    /// always in order for coordinates in the millions, which a zoomed map
    /// or chart does pass. Points past the border are moved straight onto
    /// it, after splitting every line and curve where it crosses — that
    /// leaves the winding of each pixel inside as it was. Only for filling
    /// (a stroke's outline is filled).
    pub(super) fn fitted(&self, width: u32, height: u32) -> Cow<'_, Self> {
        let fit = Area {
            low: (-MARGIN, -MARGIN),
            high: (f64::from(width) + MARGIN, f64::from(height) + MARGIN),
        };
        let inside = |s: &Segment| match *s {
            Segment::Move(p) | Segment::Line(p) => fit.has(p),
            Segment::Quad(c, p) => fit.has(c) && fit.has(p),
            Segment::Cubic(a, b, p) => fit.has(a) && fit.has(b) && fit.has(p),
            Segment::Close => true,
        };
        if self.segments.iter().all(inside) {
            return Cow::Borrowed(self);
        }
        let mut out = Self::default();
        let (mut start, mut last) = ((0.0, 0.0), (0.0, 0.0));
        for segment in &self.segments {
            match *segment {
                Segment::Move(p) => {
                    // A fill closes an open subpath: along its own line,
                    // not the one between the folded points.
                    fit.line(&mut out, last, start);
                    out.segments.push(Segment::Move(fit.fold(p)));
                    start = p;
                    last = p;
                }
                Segment::Line(p) => {
                    fit.line(&mut out, last, p);
                    last = p;
                }
                Segment::Quad(c, p) => {
                    fit.cubic(&mut out, raised(last, c, p), 0);
                    last = p;
                }
                Segment::Cubic(a, b, p) => {
                    fit.cubic(&mut out, [last, a, b, p], 0);
                    last = p;
                }
                Segment::Close => {
                    fit.line(&mut out, last, start);
                    out.segments.push(Segment::Close);
                    last = start;
                }
            }
        }
        fit.line(&mut out, last, start);
        Cow::Owned(out)
    }

    /// The path as lines, fine enough where a pen of radius `pen` reaches one
    /// of `seen` and coarse elsewhere.
    fn flattened(&self, seen: &[Area], pen: f64) -> Self {
        let reach = pen.min(FAR) * 1.5 + MARGIN;
        let near: Vec<Area> = seen.iter().map(|area| area.grown(reach)).collect();
        // A pen this wide has the whole canvas inside its edge or outside
        // it, so its curves need not be as exact.
        let tolerance = (reach / 10_000.0).max(0.1);
        let mut out = Self::default();
        let (mut start, mut last) = ((0.0, 0.0), (0.0, 0.0));
        for segment in &self.segments {
            match *segment {
                Segment::Move(p) => start = p,
                Segment::Line(_) => {}
                Segment::Quad(c, p) => {
                    flatten(&near, &mut out, raised(last, c, p), tolerance, 0);
                }
                Segment::Cubic(a, b, p) => {
                    flatten(&near, &mut out, [last, a, b, p], tolerance, 0);
                }
                Segment::Close => last = start,
            }
            match *segment {
                Segment::Move(p) | Segment::Line(p) => {
                    out.segments.push(*segment);
                    last = p;
                }
                Segment::Quad(_, p) | Segment::Cubic(_, _, p) => last = p,
                Segment::Close => out.segments.push(Segment::Close),
            }
        }
        out
    }

    /// The largest coordinate in the path.
    fn extent(&self) -> f64 {
        let far = |p: Point| p.0.abs().max(p.1.abs());
        self.segments.iter().fold(0.0, |most: f64, s| {
            most.max(match *s {
                Segment::Move(p) | Segment::Line(p) => far(p),
                Segment::Quad(c, p) => far(c).max(far(p)),
                Segment::Cubic(a, b, p) => far(a).max(far(b)).max(far(p)),
                Segment::Close => 0.0,
            })
        })
    }

    /// Left, top, right, bottom of the path's points (a curve's control
    /// points too, so no smaller than what it covers). `None` when empty.
    pub(super) fn bounds(&self) -> Option<[f64; 4]> {
        let mut found: Option<[f64; 4]> = None;
        let mut take = |(x, y): Point| {
            let [left, top, right, bottom] = found.unwrap_or([x, y, x, y]);
            found = Some([left.min(x), top.min(y), right.max(x), bottom.max(y)]);
        };
        for segment in &self.segments {
            match *segment {
                Segment::Move(p) | Segment::Line(p) => take(p),
                Segment::Quad(c, p) => [c, p].into_iter().for_each(&mut take),
                Segment::Cubic(a, b, p) => [a, b, p].into_iter().for_each(&mut take),
                Segment::Close => {}
            }
        }
        found
    }

    /// The length of the path's lines (a curve's as its control polygon).
    fn length(&self) -> f64 {
        let (mut start, mut last, mut sum) = ((0.0, 0.0), (0.0, 0.0), 0.0);
        let mut to = |p: Point, last: &mut Point| {
            sum += (p.0 - last.0).hypot(p.1 - last.1);
            *last = p;
        };
        for segment in &self.segments {
            match *segment {
                Segment::Move(p) => {
                    start = p;
                    last = p;
                }
                Segment::Line(p) => to(p, &mut last),
                Segment::Quad(c, p) => {
                    to(c, &mut last);
                    to(p, &mut last);
                }
                Segment::Cubic(a, b, p) => {
                    to(a, &mut last);
                    to(b, &mut last);
                    to(p, &mut last);
                }
                Segment::Close => to(start, &mut last),
            }
        }
        sum
    }

    /// The path without its zero-length lines, and without subpaths that
    /// have nothing else (HTML "trace a path" step 2 — a dot has no line to
    /// put caps on).
    pub(super) fn pruned(&self) -> Self {
        let mut out = Self::default();
        let mut start = (0.0, 0.0);
        let mut last = (0.0, 0.0);
        // The `Move` of a subpath, held until a segment of it is kept.
        let mut pending = None;
        for &segment in &self.segments {
            let end = match segment {
                Segment::Move(p) => {
                    pending = Some(p);
                    start = p;
                    last = p;
                    continue;
                }
                Segment::Close => {
                    // Nothing kept since the move: nothing to close.
                    if pending.is_none() {
                        out.segments.push(Segment::Close);
                    }
                    last = start;
                    // What follows a close starts a subpath there.
                    pending = Some(start);
                    continue;
                }
                Segment::Line(p) if p == last => continue,
                Segment::Quad(c, p) if c == last && p == last => continue,
                Segment::Cubic(a, b, p) if a == last && b == last && p == last => continue,
                Segment::Line(p) | Segment::Quad(_, p) | Segment::Cubic(_, _, p) => p,
            };
            if let Some(p) = pending.take() {
                out.segments.push(Segment::Move(p));
            }
            out.segments.push(segment);
            last = end;
        }
        out
    }

    /// `isPointInPath`: `p` in canvas pixels; a point on the outline is in.
    pub fn contains(&self, p: Point, even_odd: bool) -> bool {
        if !(p.0.is_finite() && p.1.is_finite()) {
            return false;
        }
        let mut hit = Winding::new(p);
        let mut start = (0.0, 0.0);
        let mut last = (0.0, 0.0);
        for segment in &self.segments {
            match *segment {
                Segment::Move(to) => {
                    // An open subpath counts as closed.
                    hit.edge(last, start);
                    start = to;
                    last = to;
                }
                Segment::Line(to) => {
                    hit.edge(last, to);
                    last = to;
                }
                Segment::Quad(c, to) => {
                    let from = last;
                    last = hit.curve(from, to, |t| {
                        let u = 1.0 - t;
                        let mix = |a: f64, b: f64, c: f64| u * u * a + 2.0 * u * t * b + t * t * c;
                        (mix(from.0, c.0, to.0), mix(from.1, c.1, to.1))
                    });
                }
                Segment::Cubic(a, b, to) => {
                    let from = last;
                    last = hit.curve(from, to, |t| {
                        let u = 1.0 - t;
                        let mix = |p: f64, q: f64, r: f64, s: f64| {
                            u * u * u * p
                                + 3.0 * u * u * t * q
                                + 3.0 * u * t * t * r
                                + t * t * t * s
                        };
                        (mix(from.0, a.0, b.0, to.0), mix(from.1, a.1, b.1, to.1))
                    });
                }
                Segment::Close => {
                    hit.edge(last, start);
                    last = start;
                }
            }
        }
        hit.edge(last, start);
        hit.on_edge
            || if even_odd {
                !hit.crossings.is_multiple_of(2)
            } else {
                hit.winding != 0
            }
    }

    /// The outline of a stroke, in the same space as the path.
    pub(super) fn from_skia(path: &Path) -> Self {
        use tiny_skia::PathSegment as S;
        let point = |p: tiny_skia::Point| (f64::from(p.x), f64::from(p.y));
        let mut out = Self::default();
        for segment in path.segments() {
            out.segments.push(match segment {
                S::MoveTo(p) => Segment::Move(point(p)),
                S::LineTo(p) => Segment::Line(point(p)),
                S::QuadTo(c, p) => Segment::Quad(point(c), point(p)),
                S::CubicTo(a, b, p) => Segment::Cubic(point(a), point(b), point(p)),
                S::Close => Segment::Close,
            });
        }
        out
    }
}

/// An upright rectangle: what a path is folded into
/// ([`CanvasPath::fitted`]) or seen in.
#[derive(Debug, Clone, Copy)]
pub(super) struct Area {
    pub(super) low: Point,
    pub(super) high: Point,
}

/// Halvings of one curve at most: past this a piece is a line.
const MAX_SPLITS: u32 = 24;

impl Area {
    /// `by` further out on every side.
    pub(super) fn grown(&self, by: f64) -> Self {
        Self {
            low: (self.low.0 - by, self.low.1 - by),
            high: (self.high.0 + by, self.high.1 + by),
        }
    }

    fn has(&self, p: Point) -> bool {
        p.0 >= self.low.0 && p.0 <= self.high.0 && p.1 >= self.low.1 && p.1 <= self.high.1
    }

    fn fold(&self, p: Point) -> Point {
        (
            p.0.clamp(self.low.0, self.high.0),
            p.1.clamp(self.low.1, self.high.1),
        )
    }

    /// The line `a`–`b`, folded: a point at each border it crosses.
    fn line(&self, out: &mut CanvasPath, a: Point, b: Point) {
        if a == b {
            return;
        }
        if !(self.has(a) && self.has(b)) {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let mut cuts = [
                (self.low.0 - a.0) / dx,
                (self.high.0 - a.0) / dx,
                (self.low.1 - a.1) / dy,
                (self.high.1 - a.1) / dy,
            ];
            cuts.sort_by(f64::total_cmp);
            for t in cuts {
                // Also drops what a zero dx or dy makes of it.
                if t > 0.0 && t < 1.0 {
                    let cut = self.fold((a.0 + dx * t, a.1 + dy * t));
                    out.segments.push(Segment::Line(cut));
                }
            }
        }
        out.segments.push(Segment::Line(self.fold(b)));
    }

    fn cubic(&self, out: &mut CanvasPath, p: [Point; 4], depth: u32) {
        if p.iter().all(|&p| self.has(p)) {
            out.segments.push(Segment::Cubic(p[1], p[2], p[3]));
            return;
        }
        // All of it past one border folds onto that border: a line does.
        if self.past(&p) || depth == MAX_SPLITS {
            return self.line(out, p[0], p[3]);
        }
        let [head, tail] = halves(p);
        self.cubic(out, head, depth + 1);
        self.cubic(out, tail, depth + 1);
    }

    /// Whether a curve lies wholly past one border.
    fn past(&self, p: &[Point; 4]) -> bool {
        p.iter().all(|p| p.0 <= self.low.0)
            || p.iter().all(|p| p.0 >= self.high.0)
            || p.iter().all(|p| p.1 <= self.low.1)
            || p.iter().all(|p| p.1 >= self.high.1)
    }
}

/// A curve as lines within `tolerance` of it, where it is in one of `near`.
fn flatten(near: &[Area], out: &mut CanvasPath, p: [Point; 4], tolerance: f64, depth: u32) {
    let bend = |a: Point, b: Point, c: Point| {
        (a.0 - 2.0 * b.0 + c.0)
            .abs()
            .max((a.1 - 2.0 * b.1 + c.1).abs())
    };
    let flat = bend(p[0], p[1], p[2]).max(bend(p[1], p[2], p[3])) <= tolerance;
    if flat || near.iter().all(|area| area.past(&p)) || depth == MAX_SPLITS {
        out.segments.push(Segment::Line(p[3]));
        return;
    }
    let [head, tail] = halves(p);
    flatten(near, out, head, tolerance, depth + 1);
    flatten(near, out, tail, tolerance, depth + 1);
}

/// The bounds (left, top, right, bottom) around both.
pub(super) fn joined(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// A cubic cut in the middle.
fn halves(p: [Point; 4]) -> [[Point; 4]; 2] {
    let mid = |a: Point, b: Point| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let (ab, bc, cd) = (mid(p[0], p[1]), mid(p[1], p[2]), mid(p[2], p[3]));
    let (abc, bcd) = (mid(ab, bc), mid(bc, cd));
    let middle = mid(abc, bcd);
    [[p[0], ab, abc, middle], [middle, bcd, cd, p[3]]]
}

/// A quadratic curve as the cubic it equals.
fn raised(from: Point, c: Point, to: Point) -> [Point; 4] {
    let third = |p: Point| (p.0 + (c.0 - p.0) * 2.0 / 3.0, p.1 + (c.1 - p.1) * 2.0 / 3.0);
    [from, third(from), third(to), to]
}

/// How far out, in pixels, the stroker is given curves. It cuts a curve until
/// each piece is exact to a fraction of a pixel, on the canvas or not:
/// millions of pieces for one that is large enough.
const STROKER_REACH: f64 = 20_000.0;

/// `path` (canvas pixels) stroked, as an outline to fill — in canvas pixels.
/// `m` is the context's transform and `inverse` undoes it: the pen is a
/// circle in user space. `seen`: the parts of the plane it shows in.
pub(super) fn stroke_outline(
    path: &CanvasPath,
    line: &LineStyle,
    m: &Matrix,
    inverse: &Matrix,
    seen: &[Area],
) -> Option<CanvasPath> {
    let mut path = path.pruned();
    let mut user = CanvasPath::default();
    user.add(&path, inverse);
    let scale = PathStroker::compute_resolution_scale(&m.to_skia());
    let pen = line.width / 2.0 * f64::from(scale);
    if pen.max(user.extent() * f64::from(scale)) > STROKER_REACH {
        path = path.flattened(seen, pen);
        user = CanvasPath::default();
        user.add(&path, inverse);
    }
    let stroke = line.to_skia(|| user.length());
    let user = user.to_skia()?;
    let outline = match &stroke.dash {
        Some(dash) => user.dash(dash, scale)?.stroke(&stroke, scale)?,
        None => user.stroke(&stroke, scale)?,
    };
    let mut out = CanvasPath::default();
    out.add(&CanvasPath::from_skia(&outline), m);
    Some(out)
}

/// Edge crossings of a ray to the right of a point.
struct Winding {
    at: Point,
    winding: i64,
    crossings: u64,
    on_edge: bool,
}

/// Lines a curve is tested as.
const CURVE_STEPS: u32 = 32;

impl Winding {
    fn new(at: Point) -> Self {
        Self {
            at,
            winding: 0,
            crossings: 0,
            on_edge: false,
        }
    }

    fn edge(&mut self, a: Point, b: Point) {
        let (x, y) = self.at;
        let cross = (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
        if cross == 0.0
            && x >= a.0.min(b.0)
            && x <= a.0.max(b.0)
            && y >= a.1.min(b.1)
            && y <= a.1.max(b.1)
            && a != b
        {
            self.on_edge = true;
        }
        if a.1 <= y && b.1 > y && cross < 0.0 {
            self.winding += 1;
            self.crossings += 1;
        } else if b.1 <= y && a.1 > y && cross > 0.0 {
            self.winding -= 1;
            self.crossings += 1;
        }
    }

    fn curve(&mut self, from: Point, to: Point, at: impl Fn(f64) -> Point) -> Point {
        let mut last = from;
        for i in 1..CURVE_STEPS {
            let next = at(f64::from(i) / f64::from(CURVE_STEPS));
            self.edge(last, next);
            last = next;
        }
        self.edge(last, to);
        to
    }
}
