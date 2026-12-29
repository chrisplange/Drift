//! What of a trim profile is seen from the front: the places across its face where a line is
//! drawn.
//!
//! A profile is a section: across it (x) is the trim's face width, and up (y) is how far it
//! stands off the wall. Seen from the front, only its outline from above counts. That outline
//! is drawn at its two ends, at each sharp edge, and wherever it steps, which is also where a
//! curve turns out of sight. A smooth join shows nothing, and neither does what an overhang
//! hides.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use drift_core::shape::{bezier_end_handle, bezier_piece, bezier_point, bezier_tangent};
use drift_core::{BlockItem, Bounds, DVec2, LineKind, Shape, tolerance};

use super::SMOOTH;
use crate::intersect::intersect;

/// Halvings to find where a stretch passes a place across the profile (to the last bit).
const HALVINGS: usize = 60;

/// A stretch of a curve that goes one way across the profile, by the curve's parameter:
/// `from` is its left end, `to` its right.
struct Stretch<'a> {
    shape: &'a Shape,
    from: f64,
    to: f64,
    left: f64,
    right: f64,
}

/// The direction of a curve at parameter `t`, as stored.
fn direction(shape: &Shape, t: f64) -> DVec2 {
    match *shape {
        Shape::Line { a, b } => b - a,
        Shape::Circle { .. } => DVec2::from_angle(t).perp(),
        Shape::Arc { start, .. } => DVec2::from_angle(start + t).perp(),
        Shape::Ellipse {
            major,
            minor,
            start,
            ..
        } => {
            let a = start + t;
            major.perp().normalize_or_zero() * minor * a.cos() - major * a.sin()
        }
        Shape::Bezier { p } if t <= 0.0 => p[bezier_end_handle(&p, false)] - p[0],
        Shape::Bezier { p } if t >= 1.0 => p[3] - p[bezier_end_handle(&p, true)],
        Shape::Bezier { p } => bezier_tangent(&p, t),
        Shape::Point(_) => DVec2::ZERO,
    }
}

/// Where a curve's parameter ends.
fn range(shape: &Shape) -> f64 {
    match *shape {
        Shape::Circle { .. } => TAU,
        Shape::Arc { sweep, .. } | Shape::Ellipse { sweep, .. } => sweep,
        _ => 1.0,
    }
}

/// The parameters where a curve turns back across the profile (its tangent is straight up).
fn turns(shape: &Shape) -> Vec<f64> {
    // Two angles half a turn apart, on the sweep.
    let round = |at: f64, start: f64| -> Vec<f64> {
        let first = (at - start).rem_euclid(PI);
        (0..3).map(|k| first + PI * f64::from(k)).collect()
    };
    let all = match *shape {
        Shape::Circle { .. } => round(0.0, 0.0),
        Shape::Arc { start, .. } => round(0.0, start),
        Shape::Ellipse {
            major,
            minor,
            start,
            ..
        } => {
            let across = major.perp().normalize_or_zero() * minor;
            round(across.x.atan2(major.x), start)
        }
        Shape::Bezier { p } => {
            // The derivative's x, `a t² + b t + c`.
            let [d0, d1, d2] = [p[1].x - p[0].x, p[2].x - p[1].x, p[3].x - p[2].x];
            let (a, b, c) = (d0 - 2.0 * d1 + d2, 2.0 * (d1 - d0), d0);
            let root = (b * b - 4.0 * a * c).max(0.0).sqrt();
            // (The form that loses no digits; a zero divisor gives no number, left out below.)
            let q = -0.5 * (b + root.copysign(b));
            vec![q / a, c / q]
        }
        Shape::Line { .. } | Shape::Point(_) => Vec::new(),
    };
    let end = range(shape);
    all.into_iter().filter(|t| *t > 0.0 && *t < end).collect()
}

impl Stretch<'_> {
    /// The parameter where the stretch is `x` across, which it reaches.
    fn at(&self, x: f64) -> f64 {
        // (Within what makes two ends one place: where a curve stands upright, a hair across is
        // a long way down.)
        if x <= self.left + tolerance::NEAR {
            return self.from;
        }
        if x >= self.right - tolerance::NEAR {
            return self.to;
        }
        if let Shape::Line { .. } = self.shape {
            return self.from + (self.to - self.from) * (x - self.left) / (self.right - self.left);
        }
        let (mut lo, mut hi) = (self.from, self.to);
        for _ in 0..HALVINGS {
            let mid = 0.5 * (lo + hi);
            if self.shape.point_at(mid).x < x {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    }

    /// How high the stretch is at `x`, and its slope there as an angle, going right (straight
    /// up is a quarter turn).
    fn height(&self, x: f64) -> (f64, f64) {
        let t = self.at(x);
        let d = direction(self.shape, t);
        let d = if self.to < self.from { -d } else { d };
        // (Going right: only rounding can lean the other way, where it is upright.)
        let slope = d.y.atan2(d.x.max(0.0));
        (self.shape.point_at(t).y, slope.clamp(-FRAC_PI_2, FRAC_PI_2))
    }
}

/// The places across a profile (its x, rising) where a line of the trim is seen from the
/// front: its outer edges, its sharp edges, and where a curve turns out of sight. Empty for a
/// profile with no width.
pub fn profile_lines(shapes: &[Shape]) -> Vec<f64> {
    let finite = |s: &Shape| {
        let b = s.bounds();
        b.min.is_finite() && b.max.is_finite()
    };
    // (A pen curve in stretches of its own, so that where it crosses itself is a crossing.)
    let shapes: Vec<Shape> = shapes
        .iter()
        .copied()
        .filter(finite)
        .flat_map(|s| match s {
            Shape::Bezier { p } => {
                let mut cuts = turns(&s);
                cuts.extend([0.0, 1.0]);
                cuts.sort_unstable_by(f64::total_cmp);
                cuts.windows(2)
                    .map(|w| Shape::Bezier {
                        p: bezier_piece(&p, w[0], w[1]),
                    })
                    .collect()
            }
            s => vec![s],
        })
        .collect();
    // Every curve in stretches that go one way across, and the places something can change:
    // their ends, and where curves cross.
    let mut stretches: Vec<Stretch> = Vec::new();
    let mut places: Vec<f64> = Vec::new();
    for shape in &shapes {
        if matches!(shape, Shape::Point(_)) {
            continue;
        }
        let mut cuts = turns(shape);
        cuts.push(0.0);
        cuts.push(range(shape));
        cuts.sort_unstable_by(f64::total_cmp);
        for w in cuts.windows(2) {
            let (x0, x1) = (shape.point_at(w[0]).x, shape.point_at(w[1]).x);
            let (from, to, left, right) = if x0 <= x1 {
                (w[0], w[1], x0, x1)
            } else {
                (w[1], w[0], x1, x0)
            };
            // (An upright stretch is seen only as the step it makes.)
            if right - left > tolerance::NEAR {
                places.extend([left, right]);
                stretches.push(Stretch {
                    shape,
                    from,
                    to,
                    left,
                    right,
                });
            }
        }
    }
    let boxes: Vec<Bounds> = shapes.iter().map(Shape::bounds).collect();
    let apart =
        |a: &Bounds, b: &Bounds| (a.min - b.max).max(b.min - a.max).max_element() > tolerance::NEAR;
    for (i, a) in shapes.iter().enumerate() {
        for (j, b) in shapes.iter().enumerate().skip(i + 1) {
            if apart(&boxes[i], &boxes[j]) {
                continue;
            }
            places.extend(intersect(a, b).into_iter().map(|h| h.at.x));
        }
    }
    places.sort_unstable_by(f64::total_cmp);
    places.dedup_by(|b, a| *b - *a <= tolerance::NEAR);
    // The topmost stretch between each place and the next, if there is anything there.
    let tops: Vec<Option<&Stretch>> = places
        .windows(2)
        .map(|w| {
            let mid = 0.5 * (w[0] + w[1]);
            stretches
                .iter()
                .filter(|s| s.left < mid && mid < s.right)
                .map(|s| (s, s.height(mid).0))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(s, _)| s)
        })
        .collect();
    let seen = |k: &usize| {
        let before = k.checked_sub(1).and_then(|b| tops[b]);
        let after = tops.get(*k).copied().flatten();
        match (before, after) {
            (Some(l), Some(r)) => {
                let ((h0, s0), (h1, s1)) = (l.height(places[*k]), r.height(places[*k]));
                (h0 - h1).abs() > tolerance::NEAR.max(tolerance::same(h0.abs().max(h1.abs())))
                    || (s0 - s1).abs() > SMOOTH
            }
            (None, None) => false,
            _ => true,
        }
    };
    (0..places.len()).filter(seen).map(|k| places[k]).collect()
}

/// [`profile_lines`] of a block drawn as a profile: its solid curves that show (as the
/// Blender profiles file has it).
pub fn block_lines(items: &[BlockItem]) -> Vec<f64> {
    let shapes: Vec<Shape> = items
        .iter()
        .filter(|i| i.style == LineKind::Solid && !i.hidden)
        .map(|i| i.shape)
        .collect();
    profile_lines(&shapes)
}

/// The point and direction of `shape` at the point of it nearest `p`.
pub(super) fn nearest(shape: &Shape, p: DVec2) -> (DVec2, DVec2) {
    // (`param_of` an ellipse is the angle of `p` about it, not the nearest point's.)
    if let Shape::Ellipse {
        center,
        major,
        minor,
        start,
        sweep,
    } = *shape
    {
        let (at, a) = crate::nearest_on_ellipse(center, major, minor, start, sweep, p);
        return (at, direction(shape, a - start));
    }
    let t = crate::param_of(shape, p);
    let at = match shape {
        Shape::Bezier { p } => bezier_point(p, t),
        s => s.point_at(t),
    };
    (at, direction(shape, t))
}

/// The direction of travel where a curve of a chain starts or (`last`) ends.
pub(super) fn heading(shape: &Shape, forward: bool, last: bool) -> DVec2 {
    let t = if last == forward { range(shape) } else { 0.0 };
    let d = direction(shape, t).normalize_or_zero();
    if forward { d } else { -d }
}
