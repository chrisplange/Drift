//! Walking a chain of curves by distance: where a point so far along it is, which way it goes
//! there, and how far along the point nearest another is (arrays along a path, #874).

use std::f64::consts::TAU;

use drift_core::shape::{bezier_point, bezier_tangent};
use drift_core::{DVec2, Document, EntityId, Shape};

/// How many pieces a curve without a formula for its length is measured in.
const CELLS: usize = 64;

/// A chain of curves, end to end, from its first point on.
#[derive(Clone, Debug)]
pub struct Walk {
    pieces: Vec<Piece>,
    closed: bool,
    length: f64,
}

#[derive(Clone, Debug)]
struct Piece {
    shape: Shape,
    /// Walked the way it is stored.
    forward: bool,
    /// How far along the walk it begins.
    from: f64,
    length: f64,
    /// How long it is up to each cell's end, for one without a formula.
    table: Vec<f64>,
}

/// The integral of `f` from `a` to `b` (Gauss and Legendre's, by five points).
fn integral(f: impl Fn(f64) -> f64, a: f64, b: f64) -> f64 {
    const AT: [(f64, f64); 5] = [
        (0.0, 0.568_888_888_888_888_9),
        (0.538_469_310_105_683_1, 0.478_628_670_499_366_47),
        (-0.538_469_310_105_683_1, 0.478_628_670_499_366_47),
        (0.906_179_845_938_664, 0.236_926_885_056_189_08),
        (-0.906_179_845_938_664, 0.236_926_885_056_189_08),
    ];
    let (mid, half) = ((a + b) * 0.5, (b - a) * 0.5);
    AT.iter().map(|(x, w)| w * f(mid + half * x)).sum::<f64>() * half
}

impl Piece {
    fn new(shape: Shape, forward: bool, from: f64) -> Self {
        let mut piece = Self {
            shape,
            forward,
            from,
            length: 0.0,
            table: Vec::new(),
        };
        if matches!(shape, Shape::Ellipse { .. } | Shape::Bezier { .. }) {
            let mut sum = 0.0;
            piece.table = (0..CELLS)
                .map(|k| {
                    let cell = |k: usize| k as f64 / CELLS as f64;
                    sum += integral(|f| piece.slope(f).length(), cell(k), cell(k + 1));
                    sum
                })
                .collect();
            piece.length = sum;
        } else {
            piece.length = shape.length();
        }
        piece
    }

    /// How far the shape's own parameter goes, from 0.
    fn range(&self) -> f64 {
        match self.shape {
            Shape::Circle { .. } => TAU,
            Shape::Arc { sweep, .. } | Shape::Ellipse { sweep, .. } => sweep,
            _ => 1.0,
        }
    }

    /// The point a fraction `f` of the shape's parameter along it, as stored.
    fn point(&self, f: f64) -> DVec2 {
        match self.shape {
            Shape::Bezier { p } => bezier_point(&p, f),
            s => s.point_at(f * self.range()),
        }
    }

    /// How the point there moves with `f`.
    fn slope(&self, f: f64) -> DVec2 {
        let range = self.range();
        match self.shape {
            Shape::Line { a, b } => b - a,
            Shape::Circle { radius, .. } => DVec2::from_angle(f * range).perp() * radius * range,
            Shape::Arc { radius, start, .. } => {
                DVec2::from_angle(start + f * range).perp() * radius * range
            }
            Shape::Ellipse {
                major,
                minor,
                start,
                ..
            } => {
                let (sin, cos) = (start + f * range).sin_cos();
                (major.normalize_or_zero().perp() * minor * cos - major * sin) * range
            }
            Shape::Bezier { p } => bezier_tangent(&p, f),
            Shape::Point(_) => DVec2::ZERO,
        }
    }

    /// Which way it goes at `f`, as stored. (Where a pen curve's handle has no length, as just
    /// beside there.)
    fn way(&self, f: f64) -> DVec2 {
        let slope = self.slope(f);
        if slope.length() > 1e-9 * self.length {
            return slope.normalize_or_zero();
        }
        let beside = if f < 0.5 { f + 1e-4 } else { f - 1e-4 };
        self.slope(beside).normalize_or_zero()
    }

    /// The fraction of the shape's parameter of its point nearest `to`.
    fn nearest(&self, to: DVec2) -> f64 {
        if self.table.is_empty() {
            let on = crate::nearest_point(&self.shape, to);
            return (crate::param_of(&self.shape, on) / self.range()).clamp(0.0, 1.0);
        }
        // Every place it comes near to, from a look at so many; then the nearest of those.
        const LOOKS: usize = 4 * CELLS;
        let at = |k: usize| k as f64 / LOOKS as f64;
        let off = |f: f64| self.point(f).distance(to);
        let looks: Vec<f64> = (0..=LOOKS).map(|k| off(at(k))).collect();
        let least = looks.iter().copied().fold(f64::INFINITY, f64::min);
        // (No nearer between two looks than half of what is between them.)
        let mut best = (f64::INFINITY, 0.0);
        for k in 0..=LOOKS {
            let (before, after) = (k.saturating_sub(1), (k + 1).min(LOOKS));
            let step = self.point(at(before)).distance(self.point(at(after)));
            if looks[k] > looks[before] || looks[k] > looks[after] || looks[k] > least + step {
                continue;
            }
            let (mut lo, mut hi) = (at(before), at(after));
            for _ in 0..60 {
                let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
                if off(a) <= off(b) {
                    hi = b;
                } else {
                    lo = a;
                }
            }
            // (The distance is flat about its least: where it is square on says more.)
            let mut f = (lo + hi) * 0.5;
            for _ in 0..8 {
                let slope = self.slope(f);
                let (near, h) = (self.point(f) - to, 1e-6);
                let bend = (self.slope((f + h).min(1.0)) - self.slope((f - h).max(0.0)))
                    / ((f + h).min(1.0) - (f - h).max(0.0));
                let step = near.dot(slope) / (slope.length_squared() + near.dot(bend));
                let next = (f - step).clamp(at(before), at(after));
                if !step.is_finite() || off(next) > off(f) {
                    break;
                }
                f = next;
            }
            for f in [f, at(before), at(k), at(after)] {
                if off(f) < best.0 - 1e-12 * self.length {
                    best = (off(f), f);
                }
            }
        }
        best.1
    }

    /// How long it is up to `f`, as stored.
    fn up_to(&self, f: f64) -> f64 {
        if self.table.is_empty() {
            return self.length * f;
        }
        let k = ((f * CELLS as f64) as usize).min(CELLS - 1);
        let before = if k == 0 { 0.0 } else { self.table[k - 1] };
        before + integral(|f| self.slope(f).length(), k as f64 / CELLS as f64, f)
    }

    /// The fraction `far` along it is at, as stored.
    fn fraction(&self, far: f64) -> f64 {
        if self.length <= 0.0 {
            return 0.0;
        }
        if self.table.is_empty() {
            return (far / self.length).clamp(0.0, 1.0);
        }
        let k = self.table.partition_point(|l| *l < far).min(CELLS - 1);
        let (mut lo, mut hi) = (k as f64 / CELLS as f64, (k + 1) as f64 / CELLS as f64);
        let mut f = (lo + hi) * 0.5;
        for _ in 0..40 {
            let off = self.up_to(f) - far;
            if off.abs() <= 1e-12 * self.length {
                break;
            }
            if off > 0.0 {
                hi = f;
            } else {
                lo = f;
            }
            let next = f - off / self.slope(f).length();
            f = if next > lo && next < hi {
                next
            } else {
                (lo + hi) * 0.5
            };
        }
        f
    }
}

impl Walk {
    /// The walk along `chain` (each curve, and whether it goes the way it is stored), or None
    /// if there is nothing of any length in it.
    pub fn new(doc: &Document, chain: &[(EntityId, bool)], closed: bool) -> Option<Self> {
        let mut length = 0.0;
        let mut pieces = Vec::with_capacity(chain.len());
        for (c, forward) in chain {
            let piece = Piece::new(doc.shape(*c)?, *forward, length);
            length += piece.length;
            pieces.push(piece);
        }
        let round = matches!(pieces.as_slice(), [one] if one.shape.is_closed());
        (length.is_finite() && length > drift_core::tolerance::NONE).then_some(Self {
            pieces,
            closed: closed || round,
            length,
        })
    }

    pub fn length(&self) -> f64 {
        self.length
    }

    /// Whether it comes back to where it began.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// The point `far` along it, and the way it goes on from there (at the end of an open one,
    /// the way it came). Round a closed one as often as `far` says.
    pub fn at(&self, far: f64) -> (DVec2, DVec2) {
        let mut far = if self.closed {
            far.rem_euclid(self.length)
        } else {
            far.clamp(0.0, self.length)
        };
        // (On a corner, by rounding just before it, it goes on as past it.)
        let near = 1e-9 * self.length;
        if self.closed && self.length - far <= near {
            far = 0.0;
        }
        let k = self
            .pieces
            .iter()
            .position(|p| p.length > 0.0 && far < p.from + p.length - near)
            .or_else(|| self.pieces.iter().rposition(|p| p.length > 0.0))
            .unwrap_or(0);
        let p = &self.pieces[k];
        let own = (far - p.from).clamp(0.0, p.length);
        if p.forward {
            let f = p.fraction(own);
            (p.point(f), p.way(f))
        } else {
            let f = p.fraction(p.length - own);
            (p.point(f), -p.way(f))
        }
    }

    /// How far along it the point nearest `to` is.
    pub fn nearest(&self, to: DVec2) -> f64 {
        let mut best = (f64::INFINITY, 0.0);
        for p in self.pieces.iter().filter(|p| p.length > 0.0) {
            let f = p.nearest(to);
            let off = p.point(f).distance(to);
            // (Of two as near, as at a corner, the first.)
            if off < best.0 - 1e-9 * self.length {
                let own = p.up_to(f);
                let own = if p.forward { own } else { p.length - own };
                best = (off, p.from + own);
            }
        }
        best.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// Walked in small steps, the points are as far apart as the steps, whatever the curve,
    /// and each is as far along as it was walked to.
    #[test]
    fn steps_are_as_long_along_every_curve() {
        let mut doc = Document::new();
        let mut p = |x, y| doc.add_point(v(x, y));
        let ends = [p(0.0, 0.0), p(40.0, 0.0), p(70.0, 30.0), p(40.0, 30.0)];
        let handles = [p(70.0, 60.0), p(70.0, 95.0), p(20.0, 80.0)];
        let (big, small) = (p(150.0, 0.0), p(100.0, 25.0));
        let center = p(100.0, 0.0);
        let line = doc.add_line(ends[1], ends[0]).unwrap();
        let arc = doc.add_arc(ends[3], ends[1], ends[2]).unwrap();
        let pen = doc
            .add_bezier(ends[2], handles[0], handles[1], handles[2])
            .unwrap();
        let ellipse = doc.add_ellipse(center, big, small).unwrap();
        // The line is stored the other way.
        let chain = [(line, false), (arc, true), (pen, true)];
        for (chain, closed) in [(&chain[..], false), (&[(ellipse, true)][..], true)] {
            let walk = Walk::new(&doc, chain, false).unwrap();
            assert_eq!(walk.is_closed(), closed);
            let n = 4000;
            let step = walk.length() / f64::from(n);
            let mut sum = 0.0;
            for k in 0..n {
                let far = step * f64::from(k);
                let ((a, way), (b, _)) = (walk.at(far), walk.at(far + step));
                sum += a.distance(b);
                assert!(a.distance(b) <= step * (1.0 + 1e-6), "{far}");
                assert!((way.length() - 1.0).abs() < 1e-9);
                assert!((b - a).normalize().dot(way) > 0.99, "{far}: {way}");
                assert!((walk.nearest(a) - far).abs() < 1e-5, "{far}");
            }
            assert!((sum - walk.length()).abs() < 1e-3 * walk.length());
        }
        let walk = Walk::new(&doc, &chain, false).unwrap();
        assert!(
            (walk.length()
                - doc.shape(pen).unwrap().length()
                - 40.0
                - 30.0 * std::f64::consts::FRAC_PI_2)
                .abs()
                < 0.02
        );
        assert_eq!(walk.at(0.0), (v(0.0, 0.0), v(1.0, 0.0)));
        // Past its ends it stops; round a closed one goes on.
        assert_eq!(walk.at(-5.0).0, v(0.0, 0.0));
        assert!(walk.at(1e6).0.distance(v(20.0, 80.0)) < 1e-6);
        let round = Walk::new(&doc, &[(ellipse, true)], false).unwrap();
        assert!(round.at(round.length() + 3.0).0.distance(round.at(3.0).0) < 1e-6);
    }
}
