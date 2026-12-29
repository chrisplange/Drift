//! Curvature combs: quills along a curve's normal, as long as the curvature there, and the
//! smooth line through their tips. The geometry only; the app paints it.
//!
//! - **Length.** A quill is `curvature × scale` long, one scale for every picked curve so
//!   they can be read against each other across a join. The scale comes from the curves'
//!   lengths and how far they turn in all ([`comb_scale`]), not from the sharpest point: a
//!   tight spot grows a tall quill and leaves the rest readable. It is a length in the
//!   drawing, so the comb zooms with its curve.
//! - **Quills** stand evenly along the curve's length (not its parameter), about
//!   [`QUILL_PX`] apart on the screen, at a spacing that doubles or halves as the view
//!   zooms.
//! - **The line through the tips** is sampled as finely as the screen needs
//!   ([`FLAT_PX`]), wherever it bends, and passes through the curve exactly where the
//!   curvature changes sign.
//! - **Sides.** A quill stands on the outside of the bend, so the comb crosses to the other
//!   side of the curve where the curve starts to bend the other way. Those places are listed
//!   ([`Comb::inflections`]), for the app to mark: a crossing then reads as what it is.
//! - Only what is in the window is worked out, so zooming far in costs no more.

use drift_core::shape::{bezier_point, bezier_second, bezier_tangent, settled_handles};
use drift_core::{DVec2, Shape};

/// Whether `shape` is a kind that takes a comb: a pen curve, an arc, a circle or an ellipse.
pub fn combed(shape: &Shape) -> bool {
    matches!(
        shape,
        Shape::Bezier { .. } | Shape::Arc { .. } | Shape::Circle { .. } | Shape::Ellipse { .. }
    )
}

/// A curve at `t` in 0..1 along it: the point, and the first and second derivatives by `t`.
/// A point or a line (no comb) stays where it starts.
pub(crate) fn at(shape: &Shape, t: f64) -> [DVec2; 3] {
    // An ellipse's (or with equal axes a circle's) from its centre and two half axes.
    let round = |center: DVec2, a: DVec2, b: DVec2, start: f64, sweep: f64| {
        let (sin, cos) = (start + sweep * t).sin_cos();
        [
            center + a * cos + b * sin,
            (b * cos - a * sin) * sweep,
            (a * cos + b * sin) * -(sweep * sweep),
        ]
    };
    match *shape {
        Shape::Bezier { p } => [
            bezier_point(&p, t),
            bezier_tangent(&p, t),
            bezier_second(&p, t),
        ],
        Shape::Circle { center, radius } => round(
            center,
            DVec2::X * radius,
            DVec2::Y * radius,
            0.0,
            std::f64::consts::TAU,
        ),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => round(center, DVec2::X * radius, DVec2::Y * radius, start, sweep),
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => round(
            center,
            major,
            major.normalize_or_zero().perp() * minor,
            start,
            sweep,
        ),
        Shape::Line { a, .. } | Shape::Point(a) => [a, DVec2::ZERO, DVec2::ZERO],
    }
}

/// The third derivative by `t` of a curve at `t` (see [`at`]).
pub(crate) fn third(shape: &Shape, t: f64) -> DVec2 {
    match *shape {
        Shape::Bezier { p } => (p[3] - p[2] * 3.0 + p[1] * 3.0 - p[0]) * 6.0,
        // (Going round, each derivative is the one two before it, turned about.)
        Shape::Arc { sweep, .. } | Shape::Ellipse { sweep, .. } => {
            at(shape, t)[1] * -(sweep * sweep)
        }
        Shape::Circle { .. } => at(shape, t)[1] * -(std::f64::consts::TAU * std::f64::consts::TAU),
        Shape::Line { .. } | Shape::Point(_) => DVec2::ZERO,
    }
}

/// `shape`, a pen curve's handles of no length exactly on their anchors.
pub(crate) fn settled(shape: Shape) -> Shape {
    match shape {
        Shape::Bezier { p } => Shape::Bezier {
            p: settled_handles(&p),
        },
        other => other,
    }
}

/// The parameters, in order, where `shape` stops bending one way and bends the other: at most
/// two on a pen curve, none on the rest. Not at its very ends.
fn inflections(shape: &Shape) -> Vec<f64> {
    let Shape::Bezier { p } = shape else {
        return Vec::new();
    };
    // The curve's two derivatives crossed, the numerator of its curvature: a quadratic in t.
    let a = (p[1] - p[0]) * 3.0;
    let b = (p[2] - p[1] * 2.0 + p[0]) * 6.0;
    let c = (p[3] - p[2] * 3.0 + p[1] * 3.0 - p[0]) * 3.0;
    let (qa, qb, qc) = (b.perp_dot(c), 2.0 * a.perp_dot(c), a.perp_dot(b));
    let least = 1e-12 * qa.abs().max(qb.abs()).max(qc.abs());
    let roots = if qa.abs() <= least {
        [-qc / qb, f64::NAN]
    } else {
        let disc = qb * qb - 4.0 * qa * qc;
        // (Touching nothing without crossing it is no inflection.)
        if disc <= 0.0 {
            return Vec::new();
        }
        let q = -0.5 * (qb + disc.sqrt().copysign(qb));
        [q / qa, qc / q]
    };
    const END: f64 = 1e-6;
    let mut out: Vec<f64> = roots
        .into_iter()
        .filter(|t| (END..=1.0 - END).contains(t))
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

/// Signed curvature (1 / radius, positive turning left) from the two derivatives.
pub(crate) fn curvature(d1: DVec2, d2: DVec2) -> f64 {
    let len = d1.length();
    if len < 1e-12 {
        return 0.0;
    }
    d1.perp_dot(d2) / (len * len * len)
}

#[cfg(test)]
fn curvature_at(shape: &Shape, t: f64) -> f64 {
    let [_, d1, d2] = at(shape, t);
    curvature(d1, d2)
}

/// How the comb is looked at.
#[derive(Clone, Copy, Debug)]
pub struct CombView {
    /// The user's own factor on the automatic length (1 = as [`comb_scale`] has it).
    pub gain: f64,
    /// Hold every quill to [`TALLEST`] of the curves' mean length (times `gain`): a sharp
    /// spot, or a small fillet picked with long curves, stops there, flat-topped, and the
    /// rest of the comb is as it would be without it.
    pub normalize: bool,
    /// Screen pixels to one drawing unit.
    pub px: f64,
    /// The part of the drawing that shows (two opposite corners); `None` for all of it.
    pub window: Option<[DVec2; 2]>,
}

impl CombView {
    /// The whole drawing at `px` pixels a unit, at the automatic length as it comes.
    pub fn all(px: f64) -> Self {
        Self {
            gain: 1.0,
            normalize: false,
            px,
            window: None,
        }
    }
}

/// A comb: quills, and the strips between the curve and the line through the tips.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comb {
    /// Each quill, from the curve to its tip.
    pub quills: Vec<[DVec2; 2]>,
    /// Runs of (point on the curve, tip) in order along a curve: the tips make the smooth
    /// line, the pairs the band under it. A curve has one, or several where parts of it are
    /// off the window.
    pub strips: Vec<Vec<[DVec2; 2]>>,
    /// Where a curve starts to bend the other way and its comb crosses it: those with a comb
    /// to see on both sides, a few pixels tall or more.
    pub inflections: Vec<DVec2>,
}

impl Comb {
    pub fn is_empty(&self) -> bool {
        self.quills.is_empty() && self.strips.is_empty()
    }
}

/// Quills stand at least this far apart on the screen (and under twice it).
pub const QUILL_PX: f64 = 5.0;
/// The line through the tips strays from the true one by no more than this on the screen.
pub const FLAT_PX: f64 = 0.1;
/// An inflection is listed where the comb stands at least this tall on the screen both before
/// and after it (up to the next one): a straight run wavering by rounding has none.
const LEAST_LOBE_PX: f64 = 2.0;
/// Where a handle has no length the curve has no direction exactly at that end: it is looked
/// at this far along instead (by its parameter; nearer than the tip line is ever sampled).
const NUDGE: f64 = 1e-6;
/// The mean quill, as a share of the mean curve's length.
const MEAN_HEIGHT: f64 = 0.16;
/// Normalized, a quill is at most this share of the curves' mean length (before the
/// user's factor).
pub const TALLEST: f64 = 0.5;
/// Curves turning less than this in all (radians) are combed as if they turned this much:
/// a line that is straight but for rounding grows no comb.
const LEAST_TURN: f64 = 0.02;
/// Spans a curve is cut into, for its length and for leaving out what is off the window.
const SPANS: usize = 64;
/// How many times a span's part of the tip line may be halved.
const MAX_DEPTH: u32 = 12;
/// The most quills on one curve with no window to bound them.
const MOST_QUILLS: f64 = 4096.0;

/// One curve, measured: its cumulative length at `SPANS + 1` even parameters.
pub(crate) struct Measured {
    p: Shape,
    /// `along[i]` is the length from the start to `t = i / SPANS`.
    along: [f64; SPANS + 1],
    /// How far the curve's direction turns in all (radians, unsigned).
    turn: f64,
}

impl Measured {
    pub(crate) fn new(p: Shape) -> Self {
        let p = settled(p);
        let speed = |t: f64| at(&p, t)[1].length();
        let mut along = [0.0; SPANS + 1];
        let h = 1.0 / SPANS as f64;
        let mut turn = 0.0;
        let mut before: Option<DVec2> = None;
        for i in 0..SPANS {
            let t = i as f64 * h;
            // Simpson's rule on the speed.
            along[i + 1] =
                along[i] + h / 6.0 * (speed(t) + 4.0 * speed(t + h / 2.0) + speed(t + h));
            // Turning, by half spans (a place with no direction, as an end can be, is
            // passed over).
            let last = if i + 1 == SPANS { 1.0 } else { f64::NAN };
            for u in [t, t + h / 2.0, last] {
                let d = if u.is_nan() {
                    DVec2::ZERO
                } else {
                    at(&p, u)[1]
                };
                if d.length_squared() > 0.0 {
                    if let Some(b) = before {
                        turn += b.perp_dot(d).atan2(b.dot(d)).abs();
                    }
                    before = Some(d);
                }
            }
        }
        Self { p, along, turn }
    }

    pub(crate) fn length(&self) -> f64 {
        self.along[SPANS]
    }

    /// The parameter `s` along the curve's length, from span `i` on (`s` within or after it).
    fn param_at(&self, s: f64, i: usize) -> f64 {
        let (a, b) = (self.along[i], self.along[i + 1]);
        let f = if b > a { (s - a) / (b - a) } else { 0.0 };
        (i as f64 + f.clamp(0.0, 1.0)) / SPANS as f64
    }
}

/// The length of a quill where the curvature is 1 (so an area, in drawing units): the mean
/// quill over all of `curves` comes out [`MEAN_HEIGHT`] of the mean curve's length. `None`
/// for curves with no length.
pub fn comb_scale(curves: &[Shape]) -> Option<f64> {
    scale_of(&measure(curves), false).map(|s| s.per)
}

/// How long quills are.
#[derive(Clone, Copy)]
struct Scale {
    /// The length of a quill where the curvature is 1.
    per: f64,
    /// The longest a quill is drawn (without end, unless normalized).
    cap: f64,
}

impl Scale {
    fn height(&self, k: f64) -> f64 {
        (k * self.per).clamp(-self.cap, self.cap)
    }
}

/// The scale for `curves` (each with a length), before the user's factor.
fn scale_of(curves: &[Measured], normalize: bool) -> Option<Scale> {
    let length: f64 = curves.iter().map(Measured::length).sum();
    let turn: f64 = curves.iter().map(|c| c.turn).sum();
    if curves.is_empty() || !positive(length) {
        return None;
    }
    // Mean curvature is turn / length; the mean quill is to be MEAN_HEIGHT × mean length.
    // The mean length is weighted by length (the length of the curve a point taken along
    // them at random is on), so a small fillet picked with long curves barely moves it.
    let mean = curves.iter().map(|c| c.length() * c.length()).sum::<f64>() / length;
    Some(Scale {
        per: MEAN_HEIGHT * mean * length / turn.max(LEAST_TURN),
        cap: if normalize {
            TALLEST * mean
        } else {
            f64::INFINITY
        },
    })
}

/// The curves that can be combed, measured: those with a length (one with a coordinate
/// that is no number has none, and is left out so the rest keep their combs).
fn measure(curves: &[Shape]) -> Vec<Measured> {
    curves
        .iter()
        .map(|p| Measured::new(*p))
        .filter(|c| positive(c.length()) && c.turn.is_finite())
        .collect()
}

/// A size there is: over nothing, and not without end.
fn positive(x: f64) -> bool {
    x > 0.0 && x.is_finite()
}

/// A point of the comb: where on the curve, the tip of its quill, and the curvature.
#[derive(Clone, Copy)]
struct Sample {
    t: f64,
    base: DVec2,
    tip: DVec2,
    k: f64,
}

fn sample(p: &Shape, t: f64, scale: Scale) -> Sample {
    let [base, mut d1, mut d2] = at(p, t);
    if d1 == DVec2::ZERO && (t == 0.0 || t == 1.0) {
        [_, d1, d2] = at(p, if t == 0.0 { NUDGE } else { 1.0 - NUDGE });
    }
    let n = d1.normalize_or_zero().perp();
    let k = curvature(d1, d2);
    // Quills point away from the centre of curvature, as in CAD combs.
    let tip = base - n * scale.height(k);
    Sample {
        t,
        base,
        tip: if tip.is_finite() { tip } else { base },
        k,
    }
}

/// How far `q` is from the line through `a` and `b` (from `a`, where they are one point).
fn off_chord(q: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let len = ab.length();
    if len > 0.0 {
        ab.perp_dot(q - a).abs() / len
    } else {
        q.distance(a)
    }
}

struct Window {
    min: DVec2,
    max: DVec2,
}

impl Window {
    /// Whether the shape with corners `pts` (their convex hull: a quill is two, the band
    /// between two quills four or more), grown by `margin`, reaches into the window. A box
    /// around them is not enough: a slanted quill's box is mostly empty.
    fn reaches(&self, pts: &[DVec2], margin: f64) -> bool {
        let (min, max) = (self.min - margin, self.max + margin);
        let lo = pts.iter().copied().reduce(DVec2::min).unwrap_or_default();
        let hi = pts.iter().copied().reduce(DVec2::max).unwrap_or_default();
        if lo.x > max.x || hi.x < min.x || lo.y > max.y || hi.y < min.y {
            return false;
        }
        // Apart, if the line through two of the corners has the window wholly on one side
        // and none of the shape on that side.
        let corners = [min, max, DVec2::new(min.x, max.y), DVec2::new(max.x, min.y)];
        for (i, a) in pts.iter().enumerate() {
            for b in &pts[i + 1..] {
                let n = (*b - *a).perp();
                if n == DVec2::ZERO {
                    continue;
                }
                let side = |q: DVec2| n.dot(q - *a);
                let window_left = corners.iter().all(|c| side(*c) > 0.0);
                let window_right = corners.iter().all(|c| side(*c) < 0.0);
                if (window_left && pts.iter().all(|q| side(*q) <= 0.0))
                    || (window_right && pts.iter().all(|q| side(*q) >= 0.0))
                {
                    return false;
                }
            }
        }
        true
    }
}

/// How far past the corners `a`, `m` and `b` the comb between `a` and `b` may bulge: twice
/// what its middle stands off the chords.
fn bulge(a: &Sample, m: &Sample, b: &Sample) -> f64 {
    2.0 * off_chord(m.tip, a.tip, b.tip).max(off_chord(m.base, a.base, b.base))
}

/// What the tip line of one curve is worked out with.
struct TipLine<'a> {
    p: &'a Shape,
    scale: Scale,
    /// [`FLAT_PX`] in drawing units.
    tol: f64,
    window: Option<&'a Window>,
}

impl TipLine<'_> {
    /// The tip line from `a` to `b`, appended to `out` (after `a`, up to and with `b`).
    fn refine(&self, a: Sample, b: Sample, depth: u32, out: &mut Vec<[DVec2; 2]>) {
        let (p, tol) = (self.p, self.tol);
        let m = sample(p, (a.t + b.t) / 2.0, self.scale);
        let flat =
            off_chord(m.tip, a.tip, b.tip) <= tol && off_chord(m.base, a.base, b.base) <= tol;
        // Too short on the screen to show a bend, or nowhere near it.
        let small = a.tip.distance(b.tip) <= 2.0 * tol && a.base.distance(b.base) <= 2.0 * tol;
        // (the band between may still cover the window: flat colour, so coarse will do)
        let unseen = self.window.is_some_and(|w| {
            let margin = tol + bulge(&a, &m, &b);
            !w.reaches(&[a.tip, m.tip, b.tip], margin)
                && !w.reaches(&[a.base, m.base, b.base], margin)
        });
        // Always halved once: a bend that happens to pass through the chord's middle shows
        // in the quarters.
        if depth < MAX_DEPTH && !small && !unseen && (depth == 0 || !flat) {
            self.refine(a, m, depth + 1, out);
            self.refine(m, b, depth + 1, out);
            return;
        }
        // Where the curvature changes sign the comb crosses the curve: through it exactly.
        if a.k * b.k < 0.0 {
            let t = a.t + (b.t - a.t) * (a.k / (a.k - b.k));
            let [cross, ..] = at(p, t);
            out.push([cross, cross]);
        }
        out.push([b.base, b.tip]);
    }
}

/// The quills of one span of a curve, `step` apart along its length.
struct Quills<'a> {
    curve: &'a Measured,
    span: usize,
    step: f64,
    scale: Scale,
    window: Option<&'a Window>,
}

impl Quills<'_> {
    fn at(&self, j: f64) -> Sample {
        let c = self.curve;
        sample(&c.p, c.param_at(j * self.step, self.span), self.scale)
    }

    /// Quills `first..=last` (whole numbers of steps), those the window can see: a long run
    /// is halved, and a half out of sight dropped, until few are left.
    fn stand(&self, first: f64, last: f64, out: &mut Vec<[DVec2; 2]>) {
        if last < first {
            return;
        }
        let Some(window) = self.window else {
            let mut j = first;
            while j <= last {
                let q = self.at(j);
                if q.tip != q.base {
                    out.push([q.base, q.tip]);
                }
                j += 1.0;
            }
            return;
        };
        if last - first < 16.0 {
            let mut j = first;
            while j <= last {
                let q = self.at(j);
                if q.tip != q.base && window.reaches(&[q.base, q.tip], 0.0) {
                    out.push([q.base, q.tip]);
                }
                j += 1.0;
            }
            return;
        }
        let mid = ((first + last) / 2.0).floor();
        for (a, b) in [(first, mid), (mid + 1.0, last)] {
            let (qa, qm, qb) = (self.at(a), self.at(((a + b) / 2.0).floor()), self.at(b));
            let corners = [qa.base, qa.tip, qm.base, qm.tip, qb.base, qb.tip];
            if window.reaches(&corners, bulge(&qa, &qm, &qb)) {
                self.stand(a, b, out);
            }
        }
    }
}

/// How many even steps to cut a curve `n` gaps long into. From 8 up, a whole number from 8
/// to 16 doubled over and over, so that twice `n` gives exactly twice the steps and quills
/// stay where they are as the view zooms; within a sixteenth of `n`, so that curves picked
/// together have quills about as dense as each other's.
fn quill_steps(n: f64) -> f64 {
    let doubled = (n / 8.0).log2().floor().max(0.0).exp2();
    ((n / doubled).round() * doubled).max(2.0)
}

/// The comb of `curves` (pen curves, arcs, circles and ellipses; other kinds have none) as
/// `view` sees it. Empty where there is nothing to show: no curves, no length, or no curvature at all.
pub fn comb(curves: &[Shape], view: &CombView) -> Comb {
    let mut out = Comb::default();
    let measured = measure(curves);
    let Some(auto) = scale_of(&measured, view.normalize) else {
        return out;
    };
    let scale = Scale {
        per: auto.per * view.gain,
        cap: auto.cap * view.gain,
    };
    if !positive(view.px) || !positive(scale.per) {
        return out;
    }
    let tol = FLAT_PX / view.px;
    let window = view.window.map(|[a, b]| Window {
        min: a.min(b),
        max: a.max(b),
    });
    let seen = |q: DVec2| {
        window
            .as_ref()
            .is_none_or(|w| q.cmpge(w.min).all() && q.cmple(w.max).all())
    };
    // Quills about a power of two apart: zooming in halves the gap, and `quill_steps` then
    // stands new ones between those already there.
    let gap = (QUILL_PX / view.px).log2().ceil().exp2();
    for c in &measured {
        let length = c.length();
        let p = &c.p;
        let ends: Vec<Sample> = (0..=SPANS)
            .map(|i| sample(p, i as f64 / SPANS as f64, scale))
            .collect();
        if ends.iter().all(|s| s.tip.distance(s.base) * view.px < 0.05) {
            // As good as straight: no comb to see.
            continue;
        }
        let turns = inflections(p);
        // How tall the comb stands between two parameters, wherever the window is.
        let tallest = |from: f64, to: f64| {
            ends.iter()
                .filter(|s| from < s.t && s.t < to)
                .chain([&sample(p, (from + to) / 2.0, scale)])
                .map(|s| s.tip.distance(s.base) * view.px)
                .fold(0.0, f64::max)
        };
        for (i, &t) in turns.iter().enumerate() {
            let before = if i == 0 { 0.0 } else { turns[i - 1] };
            let after = turns.get(i + 1).copied().unwrap_or(1.0);
            let [q, ..] = at(p, t);
            if seen(q) && tallest(before, t).min(tallest(t, after)) >= LEAST_LOBE_PX {
                out.inflections.push(q);
            }
        }
        let mut count = quill_steps(length / gap);
        if window.is_none() {
            count = count.min(MOST_QUILLS);
        }
        let step = length / count;
        let mut strip: Vec<[DVec2; 2]> = Vec::new();
        let tip_line = TipLine {
            p,
            scale,
            tol,
            window: window.as_ref(),
        };
        for i in 0..SPANS {
            let (a, b) = (ends[i], ends[i + 1]);
            let seen = window.as_ref().is_none_or(|w| {
                let mid = sample(p, (a.t + b.t) / 2.0, scale);
                let margin = bulge(&a, &mid, &b) + tol;
                w.reaches(&[a.base, a.tip, mid.base, mid.tip, b.base, b.tip], margin)
            });
            if !seen {
                if strip.len() > 1 {
                    out.strips.push(std::mem::take(&mut strip));
                }
                strip.clear();
                continue;
            }
            if strip.is_empty() {
                strip.push([a.base, a.tip]);
            }
            tip_line.refine(a, b, 0, &mut strip);
            // The quills standing in this span (the last span has the curve's end too).
            let first = (c.along[i] / step).ceil();
            let last = if i + 1 == SPANS {
                count
            } else {
                ((c.along[i + 1] / step).ceil() - 1.0).min(count)
            };
            let span = Quills {
                curve: c,
                span: i,
                step,
                scale,
                window: window.as_ref(),
            };
            span.stand(first, last, &mut out.quills);
        }
        if strip.len() > 1 {
            out.strips.push(strip);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    fn b(p: [DVec2; 4]) -> Shape {
        Shape::Bezier { p }
    }

    /// A curve with a tight bend, a gentle one, and an inflection between.
    fn wave() -> [DVec2; 4] {
        [v(0.0, 0.0), v(10.0, 60.0), v(70.0, -50.0), v(100.0, 10.0)]
    }

    /// A quarter circle of radius `r` about the origin, as nearly as a cubic makes one.
    fn quarter(r: f64) -> [DVec2; 4] {
        let h = 0.551_915_024_494 * r;
        [v(r, 0.0), v(r, h), v(h, r), v(0.0, r)]
    }

    fn tips(c: &Comb) -> Vec<DVec2> {
        c.strips.iter().flatten().map(|[_, tip]| *tip).collect()
    }

    fn heights(c: &Comb) -> Vec<f64> {
        c.quills.iter().map(|[a, b]| a.distance(*b)).collect()
    }

    #[test]
    fn the_line_through_the_tips_is_smooth_on_the_screen_at_any_zoom() {
        for px in [0.5, 4.0, 40.0, 400.0] {
            let c = comb(&[b(wave())], &CombView::all(px));
            assert_eq!(c.strips.len(), 1, "one curve, one strip");
            let line = tips(&c);
            assert!(line.len() > 128, "{px}: {} points", line.len());
            // No corner to see: each point lies within half a pixel of the chord (a
            // segment strays FLAT_PX at most, so two neighbours four times that)
            // between its neighbours, and the line turns only a little at it.
            for w in line.windows(3) {
                let sag = off_chord(w[1], w[0], w[2]) * px;
                assert!(sag < 0.5, "{px}: a corner {sag} px deep");
            }
        }
    }

    #[test]
    fn the_comb_is_a_size_in_the_drawing_whatever_the_zoom() {
        let tallest = |px: f64, gain: f64| {
            let view = CombView {
                gain,
                ..CombView::all(px)
            };
            comb(&[b(wave())], &view).strips[0]
                .iter()
                .map(|[base, tip]| base.distance(*tip))
                .fold(0.0, f64::max)
        };
        let (far, near) = (tallest(1.0, 1.0), tallest(64.0, 1.0));
        assert!(far > 5.0, "a comb worth seeing: {far}");
        // (the peak is found a little better with more points; no more than that)
        assert!((far - near).abs() < 0.01 * far, "{far} against {near}");
        // Closer in, more quills: about as far apart on the screen.
        for px in [1.0, 8.0, 64.0] {
            let c = comb(&[b(wave())], &CombView::all(px));
            let gap = c.quills[0][0].distance(c.quills[1][0]) * px;
            assert!(
                (QUILL_PX * 0.6..QUILL_PX * 2.2).contains(&gap),
                "{px}: {gap} px apart"
            );
        }
        // The user's factor is a plain factor.
        let doubled = tallest(1.0, 2.0);
        assert!((doubled - 2.0 * far).abs() < 0.01 * far, "{doubled}");
    }

    #[test]
    fn zooming_in_leaves_the_quills_there_where_they_are() {
        // Curves of many lengths, so of many remainders over the gap.
        for size in 0..40 {
            let curve = b(wave().map(|q| q * (1.0 + 0.05 * f64::from(size))));
            for px in [1.0, 2.0, 4.0, 8.0] {
                let far = comb(&[curve], &CombView::all(px));
                let near = comb(&[curve], &CombView::all(px * 2.0));
                assert!(near.quills.len() > far.quills.len());
                for q in &far.quills {
                    assert!(
                        near.quills.iter().any(|r| r[0].distance(q[0]) < 1e-9),
                        "{size}, {px}: the quill at {} went",
                        q[0]
                    );
                }
            }
        }
        // And their number is close to what was asked for, whatever the length.
        for i in 0..4000 {
            let n = 8.0 + f64::from(i) * 0.37;
            assert!((quill_steps(n) / n - 1.0).abs() <= 1.0 / 16.0, "{n}");
        }
    }

    #[test]
    fn a_drawing_eight_times_the_size_has_the_same_comb_eight_times_the_size() {
        let big = wave().map(|q| q * 8.0);
        let (a, b) = (
            comb(&[b(wave())], &CombView::all(8.0)),
            comb(&[b(big)], &CombView::all(1.0)),
        );
        assert_eq!(a.quills.len(), b.quills.len());
        for (q, r) in a.quills.iter().zip(&b.quills) {
            assert!((q[1] * 8.0).distance(r[1]) < 1e-6, "{q:?} against {r:?}");
        }
    }

    #[test]
    fn quills_stand_evenly_along_the_curve_and_away_from_its_centre() {
        // Handles of very different lengths: the parameter runs unevenly.
        let lop = [v(0.0, 0.0), v(2.0, 30.0), v(40.0, 90.0), v(200.0, 0.0)];
        let c = comb(&[b(lop)], &CombView::all(4.0));
        let gaps: Vec<f64> = c
            .quills
            .windows(2)
            .map(|w| w[0][0].distance(w[1][0]))
            .collect();
        let (lo, hi) = gaps
            .iter()
            .fold((f64::MAX, 0.0f64), |(lo, hi), g| (lo.min(*g), hi.max(*g)));
        assert!(hi < lo * 1.15, "quills {lo} to {hi} apart");
        // Round a circle the quills are one length and point outwards.
        let c = comb(&[b(quarter(50.0))], &CombView::all(4.0));
        let h = heights(&c);
        let mean = h.iter().sum::<f64>() / h.len() as f64;
        // (the mean quill is MEAN_HEIGHT of the curve's length)
        let length = 50.0 * std::f64::consts::FRAC_PI_2;
        assert!(
            (mean - MEAN_HEIGHT * length).abs() < 0.01 * length,
            "{mean}"
        );
        for ([base, tip], h) in c.quills.iter().zip(&h) {
            assert!(
                (h - mean).abs() < 0.03 * mean,
                "a quill of {h} among {mean}"
            );
            assert!(tip.length() > base.length() + 0.9 * h, "outwards");
        }
    }

    #[test]
    fn one_sharp_spot_does_not_flatten_the_rest() {
        // Two quarter circles; then one of them with a handle pulled nearly onto its anchor.
        let round = quarter(50.0);
        let mut sharp = quarter(50.0).map(|q| q + v(200.0, 0.0));
        let calm = comb_scale(&[b(round), b(sharp)]).unwrap();
        sharp[1] = sharp[0] + v(0.0, 0.05);
        let spiked = comb_scale(&[b(round), b(sharp)]).unwrap();
        // The curvature there is thousands of times the circle's; the scale barely moves.
        assert!(curvature_at(&b(sharp), 0.0).abs() > 1000.0 / 50.0);
        assert!(
            spiked > 0.5 * calm && spiked < 1.5 * calm,
            "{calm} to {spiked}"
        );
    }

    #[test]
    fn normalized_the_tallest_quill_is_held_and_calm_curves_are_as_they_were() {
        let tallest = |p: [DVec2; 4], normalize: bool| {
            let view = CombView {
                normalize,
                ..CombView::all(4.0)
            };
            comb(&[b(p)], &view)
                .strips
                .iter()
                .flatten()
                .map(|[base, tip]| base.distance(*tip))
                .fold(0.0, f64::max)
        };
        // A quarter circle is under the limit either way.
        let round = quarter(50.0);
        assert_eq!(tallest(round, true), tallest(round, false));
        // With a handle pulled nearly onto its anchor, the quill there would be far longer
        // than the curve; normalized it is half the curve's length.
        let mut sharp = round;
        sharp[1] = sharp[0] + v(0.0, 0.05);
        let length = Measured::new(b(sharp)).length();
        assert!(tallest(sharp, false) > 20.0 * length);
        let held = tallest(sharp, true);
        assert!((held - TALLEST * length).abs() < 1e-6 * length, "{held}");
    }

    #[test]
    fn arcs_circles_and_ellipses_are_combed_too() {
        let view = CombView::all(4.0);
        let c = v(10.0, 20.0);
        // An arc's quills are one length, pointing out from its centre: whichever way it
        // is swept.
        for sweep in [2.0, -2.0] {
            let arc = Shape::Arc {
                center: c,
                radius: 30.0,
                start: 0.5,
                sweep,
            };
            let comb = comb(&[arc], &view);
            assert_eq!(comb.strips.len(), 1);
            let want = MEAN_HEIGHT * 60.0;
            for [base, tip] in &comb.quills {
                assert!((base.distance(c) - 30.0).abs() < 1e-9);
                assert!((tip.distance(c) - 30.0 - want).abs() < 1e-6, "{sweep}");
            }
        }
        // A circle's comb closes on itself.
        let circle = Shape::Circle {
            center: c,
            radius: 30.0,
        };
        let strip = &comb(&[circle], &view).strips[0];
        assert!(strip[0][1].distance(strip[strip.len() - 1][1]) < 1e-9);
        // An ellipse's is tallest at the ends of its long axis, by the cube of the axes'
        // ratio: there the curvature is a / b², at the short axis's ends b / a².
        let ellipse = Shape::Ellipse {
            center: c,
            major: v(40.0, 0.0),
            minor: 20.0,
            start: 0.0,
            sweep: std::f64::consts::TAU,
        };
        let h = heights(&comb(&[ellipse], &view));
        let (lo, hi) = h
            .iter()
            .fold((f64::MAX, 0.0f64), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
        assert!((hi / lo - 8.0).abs() < 0.05, "{lo} to {hi}");
        // An arc and a pen curve picked together share one scale.
        let arc = Shape::Arc {
            center: v(0.0, 0.0),
            radius: 50.0,
            start: 0.0,
            sweep: std::f64::consts::FRAC_PI_2,
        };
        let both = comb(&[arc, b(quarter(50.0))], &view);
        let h = heights(&both);
        let mean = h.iter().sum::<f64>() / h.len() as f64;
        assert!(h.iter().all(|x| (x - mean).abs() < 0.03 * mean));
        // Lines have none.
        let line = Shape::Line {
            a: v(0.0, 0.0),
            b: v(9.0, 9.0),
        };
        assert!(!combed(&line) && comb(&[line], &view).is_empty());
    }

    /// The tallest the comb of `curve` stands, normalized, as a share of its length.
    fn held(curve: [DVec2; 4], px: f64) -> f64 {
        let view = CombView {
            normalize: true,
            ..CombView::all(px)
        };
        let tallest = comb(&[b(curve)], &view)
            .strips
            .iter()
            .flatten()
            .map(|[base, tip]| base.distance(*tip))
            .fold(0.0, f64::max);
        tallest / Measured::new(b(curve)).length()
    }

    #[test]
    fn normalized_a_spot_sharper_than_any_measured_is_held_too() {
        // A handle on its anchor: the curvature has no end at the start, and none at all
        // exactly there.
        let on_anchor = [v(0.0, 0.0), v(0.0, 0.0), v(60.0, 80.0), v(100.0, 0.0)];
        // A bend inside the curve, sharpest between the places the peak is measured at.
        let bend = [v(0.0, 0.0), v(100.0, 100.0), v(-3.5, 109.5), v(100.0, 0.0)];
        for curve in [on_anchor, bend] {
            for px in [1.0, 10.0, 100.0] {
                let share = held(curve, px);
                assert!(share <= TALLEST * (1.0 + 1e-9), "{px}: {share}");
                assert!(share > 0.5 * TALLEST, "{px}: still a comb, {share}");
            }
        }
    }

    /// The centre of the circle through three points of `shape` about `t`.
    fn centre_near(shape: &Shape, t: f64) -> Option<DVec2> {
        let h = 1e-3;
        let t = t.clamp(h, 1.0 - h);
        let [a, b, c] = [t - h, t, t + h].map(|t| at(shape, t)[0]);
        let (u, w) = (b - a, c - a);
        let d = 2.0 * u.perp_dot(w);
        // (As good as straight: no side to check.)
        (d.abs() > 1e-7 * u.length() * w.length())
            .then(|| a + (u * w.length_squared() - w * u.length_squared()).perp() / d)
    }

    #[test]
    fn quills_stand_outside_the_bend_whichever_way_a_curve_runs() {
        let arc = |sweep| Shape::Arc {
            center: v(3.0, 4.0),
            radius: 30.0,
            start: 0.4,
            sweep,
        };
        let ellipse = |minor, sweep| Shape::Ellipse {
            center: v(3.0, 4.0),
            major: v(40.0, 10.0),
            minor,
            start: 0.4,
            sweep,
        };
        let [p0, p1, p2, p3] = wave();
        let curves = [
            b(wave()),
            b([p3, p2, p1, p0]),
            b(wave().map(|q| v(-q.x, q.y))),
            arc(2.0),
            arc(-2.0),
            ellipse(15.0, 3.0),
            ellipse(15.0, -3.0),
            ellipse(-15.0, 3.0),
        ];
        for shape in curves {
            let c = comb(&[shape], &CombView::all(4.0));
            let mut checked = 0;
            for [base, tip] in &c.quills {
                // (Where along: the nearest of many points.)
                let t = (0..=4000)
                    .map(|i| f64::from(i) / 4000.0)
                    .min_by(|x, y| {
                        let d = |t: f64| at(&shape, t)[0].distance_squared(*base);
                        d(*x).total_cmp(&d(*y))
                    })
                    .unwrap();
                let Some(centre) = centre_near(&shape, t) else {
                    continue;
                };
                checked += 1;
                assert!((*tip - *base).dot(centre - *base) < 0.0, "{shape:?} at {t}");
            }
            assert!(checked > 20, "{shape:?}: {checked} quills");
        }
    }

    #[test]
    fn a_handle_a_hair_off_its_anchor_combs_as_one_on_it() {
        let view = CombView {
            normalize: true,
            ..CombView::all(4.0)
        };
        let curve = |c1: DVec2| [v(0.0, 0.0), c1, v(60.0, 80.0), v(100.0, 0.0)];
        let on = comb(&[b(curve(v(0.0, 0.0)))], &view);
        // It has a quill at that end: on the outside, as tall as they go.
        let [base, tip] = on.strips[0][0];
        let end = tip - base;
        assert!(end.dot(v(-80.0, 60.0)) > 0.99 * 100.0 * end.length() && end.length() > 10.0);
        for off in [1e-11, 1e-10, 9e-8] {
            for k in 0..16 {
                let c1 = DVec2::from_angle(f64::from(k) * std::f64::consts::TAU / 16.0) * off;
                let c = comb(&[b(curve(c1))], &view);
                assert_eq!(c.quills.len(), on.quills.len(), "{off} {k}");
                for (q, r) in c.quills.iter().zip(&on.quills) {
                    assert!(q[1].distance(r[1]) < 1e-6, "{off} {k}: {q:?} against {r:?}");
                }
                // The same at the other end, and mirrored.
                let mut back = curve(c1).map(|q| v(-q.x, q.y));
                back.reverse();
                let c = comb(&[b(back)], &view);
                let q = c.quills[c.quills.len() - 1];
                assert!((q[1] - v(-tip.x, tip.y)).length() < 1e-6, "{off} {k}");
            }
        }
    }

    #[test]
    fn a_curve_that_bends_back_is_marked_where_it_does() {
        let view = CombView::all(4.0);
        let marks = |p: [DVec2; 4]| comb(&[b(p)], &view).inflections;
        // A pen segment's missing handle is a third of the way to the other: no curvature at
        // that end, and none crossed.
        let mut pen = [v(0.0, 0.0), v(20.0, 20.0), v(60.0, 60.0), v(100.0, 0.0)];
        assert!(marks(pen).is_empty());
        // The other handle raised, there is a bend back by the corner.
        pen[2].y = 80.0;
        let found = marks(pen);
        assert_eq!(found.len(), 1);
        let (before, after) = (0.112, 0.115);
        assert!(curvature_at(&b(pen), before) * curvature_at(&b(pen), after) < 0.0);
        let [from, to] = [before, after].map(|t| bezier_point(&pen, t));
        assert!(found[0].distance(from) < from.distance(to), "{found:?}");
        // The comb crosses the curve there.
        let strips = comb(&[b(pen)], &view).strips;
        let cross = strips[0].iter().skip(1).find(|[base, tip]| base == tip);
        assert!(cross.unwrap()[0].distance(found[0]) < 0.01);
        // Reversed, the same place; and the wave has one, a loop none.
        let [p0, p1, p2, p3] = pen;
        assert!(marks([p3, p2, p1, p0])[0].distance(found[0]) < 1e-9);
        assert_eq!(marks(wave()).len(), 1);
        assert!(marks([v(0.0, 0.0), v(100.0, 50.0), v(0.0, 50.0), v(100.0, 0.0)]).is_empty());
        // A straight run wavering by rounding has none, nor has one out of the window.
        assert!(
            marks([
                v(1e3, 7e2),
                v(2e3, 1.4e3 + 1e-10),
                v(3e3, 2.1e3 - 1e-10),
                v(4e3, 2.8e3)
            ])
            .is_empty()
        );
        let aside = CombView {
            window: Some([v(60.0, 0.0), v(100.0, 60.0)]),
            ..view
        };
        assert!(comb(&[b(pen)], &aside).inflections.is_empty());
    }

    #[test]
    fn far_in_between_the_curve_and_the_tips_few_quills_are_worked_out() {
        // A window 1000 px across on the middle of a slanted quill of a circle: the boxes
        // round millions of quills cover it, and a hundred or so cross it.
        let circle = Shape::Circle {
            center: v(0.0, 0.0),
            radius: 30.0,
        };
        let all = comb(&[circle], &CombView::all(4.0));
        let [base, tip] = all.quills[all.quills.len() / 8];
        let at = (base + tip) / 2.0;
        for px in [1e4, 1e6, 1e8] {
            let half = DVec2::splat(500.0 / px);
            let view = CombView {
                window: Some([at - half, at + half]),
                ..CombView::all(px)
            };
            let c = comb(&[circle], &view);
            assert!(
                (50..400).contains(&c.quills.len()),
                "{px}: {} quills",
                c.quills.len()
            );
            assert!(tips(&c).len() < 2000, "{px}: {} tips", tips(&c).len());
            // The band still covers the window.
            let window = Window {
                min: at - half,
                max: at + half,
            };
            assert!(c.strips.iter().any(|s| {
                s.windows(2)
                    .any(|w| window.reaches(&[w[0][0], w[0][1], w[1][0], w[1][1]], 0.0))
            }));
        }
    }

    #[test]
    fn far_in_the_tip_line_shows_wherever_the_window_is_on_it() {
        // Round an arc, where the tip line is a circle too: its top, bottom and sides are
        // where a box round a few points of it falls short of it.
        let arc = Shape::Arc {
            center: v(0.0, 0.0),
            radius: 30.0,
            start: 0.02,
            sweep: 6.0,
        };
        let reach = 30.0 + comb_scale(&[arc]).unwrap() / 30.0;
        for px in [5e4, 1e6] {
            for k in 0..400 {
                let at = DVec2::from_angle(0.03 + 5.98 * f64::from(k) / 400.0) * reach;
                let half = DVec2::splat(500.0 / px);
                let window = Window {
                    min: at - half,
                    max: at + half,
                };
                let view = CombView {
                    window: Some([window.min, window.max]),
                    ..CombView::all(px)
                };
                let c = comb(&[arc], &view);
                let shows = c.strips.iter().any(|s| {
                    s.windows(2).any(|w| {
                        // A piece of the line in the window, and on the true line.
                        window.reaches(&[w[0][1], w[1][1]], 0.0)
                            && ((w[0][1] + w[1][1]) / 2.0).length() > reach - 2.0 / px
                    })
                });
                assert!(shows, "{px}: no tip line at {at}");
            }
        }
    }

    #[test]
    fn a_curve_that_is_no_curve_leaves_the_others_their_combs() {
        let mut bad = wave();
        bad[2].x = f64::NAN;
        let view = CombView::all(4.0);
        assert_eq!(comb(&[b(wave()), b(bad)], &view), comb(&[b(wave())], &view));
        assert!(comb(&[b(bad)], &view).is_empty());
    }

    #[test]
    fn a_small_fillet_picked_with_a_long_curve_leaves_its_comb_readable() {
        let fillet = Shape::Arc {
            center: v(300.0, 0.0),
            radius: 2.0,
            start: 0.0,
            sweep: std::f64::consts::FRAC_PI_2,
        };
        let tallest_on_wave = |curves: &[Shape], normalize: bool| {
            let view = CombView {
                normalize,
                ..CombView::all(4.0)
            };
            comb(curves, &view).strips[0]
                .iter()
                .map(|[base, tip]| base.distance(*tip))
                .fold(0.0, f64::max)
        };
        let alone = tallest_on_wave(&[b(wave())], false);
        for normalize in [false, true] {
            let with = tallest_on_wave(&[b(wave()), fillet], normalize);
            assert!(with > 0.4 * alone, "{normalize}: {alone} to {with}");
        }
        // Normalized, the fillet's own comb is flat at the cap: half the mean length.
        let view = CombView {
            normalize: true,
            ..CombView::all(4.0)
        };
        let both = comb(&[b(wave()), fillet], &view);
        let cap = both.strips[1]
            .iter()
            .map(|[base, tip]| base.distance(*tip))
            .fold(0.0, f64::max);
        let length = Measured::new(b(wave())).length();
        assert!(
            cap < TALLEST * length && cap > 0.9 * TALLEST * length,
            "{cap}"
        );
    }

    #[test]
    fn the_comb_passes_through_the_curve_where_it_stops_turning_one_way() {
        let c = comb(&[b(wave())], &CombView::all(4.0));
        let crossings = c.strips[0].iter().filter(|[base, tip]| base == tip).count();
        assert_eq!(crossings, 1, "one inflection");
        // A straight curve has no comb; nor has nothing.
        let line = [v(0.0, 0.0), v(10.0, 0.0), v(20.0, 0.0), v(30.0, 0.0)];
        assert!(comb(&[b(line)], &CombView::all(4.0)).is_empty());
        assert!(comb(&[], &CombView::all(4.0)).is_empty());
        let dot = [v(1.0, 1.0); 4];
        assert!(comb(&[b(dot)], &CombView::all(4.0)).is_empty());
    }

    #[test]
    fn far_in_only_what_is_in_the_window_is_worked_out() {
        // A window 1000 px across on the curve's middle, at a zoom where the whole curve
        // would be a hundred million pixels long.
        let px = 1e6;
        let at = bezier_point(&wave(), 0.5);
        let half = DVec2::splat(500.0 / px);
        let view = CombView {
            window: Some([at - half, at + half]),
            ..CombView::all(px)
        };
        let c = comb(&[b(wave())], &view);
        assert!(!c.quills.is_empty() && !c.strips.is_empty());
        assert!(c.quills.len() < 2000, "{} quills", c.quills.len());
        assert!(tips(&c).len() < 2000, "{} tips", tips(&c).len());
        // And a window nowhere near has nothing in it.
        let away = CombView {
            window: Some([v(1e4, 1e4), v(1e4 + 1.0, 1e4 + 1.0)]),
            ..view
        };
        assert!(comb(&[b(wave())], &away).is_empty());
    }
}
