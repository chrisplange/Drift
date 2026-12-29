//! Strokes as curves: each cut at its corners, and each piece fitted with a line, an arc, a
//! circle or pen curves, within the tolerance. Pieces that meet share a node.

use std::f64::consts::{PI, TAU};

use drift_core::{DVec2, Shape};

use crate::Options;
use crate::graph::Strokes;

/// A fitted curve, by the nodes it runs between.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Seg {
    /// `middle` is the mean of the stroke's points it stands for and `weight` how many they
    /// were, for putting it level or plumb where the stroke was (not where its ends were).
    Line {
        a: usize,
        b: usize,
        middle: DVec2,
        weight: f64,
    },
    /// An arc from `a` to `b` whose middle is `sagitta` off the chord's middle, to the left
    /// of the way from `a` to `b` (negative: to the right).
    Arc {
        a: usize,
        b: usize,
        sagitta: f64,
    },
    /// A pen curve from `a` to `b` with handles `c1` and `c2`.
    Bezier {
        a: usize,
        b: usize,
        c1: DVec2,
        c2: DVec2,
    },
    Circle {
        center: DVec2,
        radius: f64,
    },
}

/// What a picture was traced into: curves between shared nodes.
#[derive(Clone, Debug, Default)]
pub(crate) struct Drawing {
    pub nodes: Vec<DVec2>,
    pub segs: Vec<Seg>,
    /// The curves each stroke was fitted with, by the stroke's number.
    pub seg_ranges: Vec<std::ops::Range<usize>>,
    /// The parts that mirror themselves (see [`crate::symmetry`]).
    pub mirrors: Vec<crate::symmetry::Mirror>,
}

/// The centre and radius of the arc from `a` to `b` with `sagitta` (see [`Seg::Arc`]), or
/// `None` for one that is flat or has no chord.
pub(crate) fn arc_circle(a: DVec2, b: DVec2, sagitta: f64) -> Option<(DVec2, f64)> {
    let half = a.distance(b) / 2.0;
    if half < 1e-9 || sagitta.abs() < 1e-9 {
        return None;
    }
    let normal = (b - a).normalize().perp();
    let along = (sagitta * sagitta - half * half) / (2.0 * sagitta);
    let radius = (sagitta * sagitta + half * half) / (2.0 * sagitta.abs());
    Some(((a + b) / 2.0 + normal * along, radius))
}

impl Drawing {
    /// The curves, as shapes. (An arc is given counter-clockwise, as a shape has it.)
    pub fn shapes(&self) -> Vec<Shape> {
        let mut out = Vec::with_capacity(self.segs.len());
        for seg in &self.segs {
            match *seg {
                Seg::Line { a, b, .. } => {
                    let (a, b) = (self.nodes[a], self.nodes[b]);
                    if a.distance(b) > 1e-9 {
                        out.push(Shape::Line { a, b });
                    }
                }
                Seg::Arc { a, b, sagitta } => {
                    let (pa, pb) = (self.nodes[a], self.nodes[b]);
                    let Some((center, radius)) = arc_circle(pa, pb, sagitta) else {
                        if pa.distance(pb) > 1e-9 {
                            out.push(Shape::Line { a: pa, b: pb });
                        }
                        continue;
                    };
                    // A bulge to the left of a → b is passed clockwise.
                    let (from, to) = if sagitta > 0.0 { (pb, pa) } else { (pa, pb) };
                    let start = (from - center).to_angle();
                    let sweep = ((to - center).to_angle() - start).rem_euclid(TAU);
                    out.push(Shape::Arc {
                        center,
                        radius,
                        start,
                        sweep,
                    });
                }
                Seg::Bezier { a, b, c1, c2 } => out.push(Shape::Bezier {
                    p: [self.nodes[a], c1, c2, self.nodes[b]],
                }),
                Seg::Circle { center, radius } => out.push(Shape::Circle { center, radius }),
            }
        }
        out
    }
}

/// Points evened out a little (each a quarter of the way to its neighbours' middle, twice),
/// to take the steps of a line of pixels out; an open run's ends stay where they are.
fn smoothed(points: &[DVec2], closed: bool) -> Vec<DVec2> {
    let n = points.len();
    let mut now = points.to_vec();
    if n < 3 {
        return now;
    }
    for _ in 0..2 {
        let was = now.clone();
        for i in 0..n {
            if !closed && (i == 0 || i == n - 1) {
                continue;
            }
            let (before, after) = (was[(i + n - 1) % n], was[(i + 1) % n]);
            now[i] = (before + was[i] * 2.0 + after) / 4.0;
        }
    }
    now
}

/// Where a run of points turns a corner: the turn there is sharp over a few points, and
/// as sharp over half as many or hardly sharper over twice as many (round an arc, however
/// tight, the turn grows with the span).
fn corners(points: &[DVec2], closed: bool) -> Vec<usize> {
    const SPAN: usize = 6;
    let n = points.len();
    if n < 2 * SPAN + 1 {
        return Vec::new();
    }
    let turn = |i: usize, span: usize| -> Option<f64> {
        let (before, after) = if closed {
            ((i + n - span) % n, (i + span) % n)
        } else {
            (i.checked_sub(span)?, Some(i + span).filter(|k| *k < n)?)
        };
        let (u, v) = (points[i] - points[before], points[after] - points[i]);
        (u.length() > 1e-9 && v.length() > 1e-9).then(|| u.angle_to(v).abs())
    };
    let sharp: Vec<Option<f64>> = (0..n)
        .map(|i| {
            let (wide, near) = (turn(i, SPAN)?, turn(i, SPAN / 2)?);
            // (Or over twice as many it turns little more: round an arc it turns twice
            // as much. Thinning rounds a corner, so the near turn alone can miss one.)
            let gathered =
                near > 0.7 * wide || turn(i, 2 * SPAN).is_some_and(|far| far < 1.5 * wide);
            (wide > 40f64.to_radians() && gathered).then_some(wide)
        })
        .collect();
    // The sharpest of each cluster.
    let mut out = Vec::new();
    for i in 0..n {
        let Some(here) = sharp[i] else { continue };
        let beaten = (1..=SPAN).any(|d| {
            let before = if closed {
                Some((i + n - d) % n)
            } else {
                i.checked_sub(d)
            };
            let after = if closed {
                Some((i + d) % n)
            } else {
                Some(i + d).filter(|k| *k < n)
            };
            before.and_then(|k| sharp[k]).is_some_and(|t| t >= here)
                || after.and_then(|k| sharp[k]).is_some_and(|t| t > here)
        });
        if !beaten {
            out.push(i);
        }
    }
    out
}

/// The circle that best fits points (Kåsa's least squares), if they aren't in a line.
pub(crate) fn circle_through(points: &[DVec2]) -> Option<(DVec2, f64)> {
    let n = points.len() as f64;
    let mean = points.iter().sum::<DVec2>() / n;
    let (mut sxx, mut sxy, mut syy, mut sxz, mut syz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in points {
        let d = *p - mean;
        let z = d.length_squared();
        sxx += d.x * d.x;
        sxy += d.x * d.y;
        syy += d.y * d.y;
        sxz += d.x * z;
        syz += d.y * z;
    }
    let det = sxx * syy - sxy * sxy;
    if det.abs() < 1e-9 {
        return None;
    }
    let c = DVec2::new(syy * sxz - sxy * syz, sxx * syz - sxy * sxz) / (2.0 * det);
    let radius = (c.length_squared() + (sxx + syy) / n).sqrt();
    Some((mean + c, radius))
}

/// How far the points between a run's ends get from the line between them (infinitely far
/// from a line with no length that isn't all of the run).
fn line_off(points: &[DVec2]) -> f64 {
    let (a, b) = (points[0], points[points.len() - 1]);
    let chord = b - a;
    let length = chord.length();
    if length < 1e-9 {
        return if points.len() <= 2 {
            0.0
        } else {
            f64::INFINITY
        };
    }
    points
        .iter()
        .map(|p| (chord.perp_dot(*p - a) / length).abs())
        .fold(0.0, f64::max)
}

/// Whether the points between a run's ends lie within `tol` of the line between them.
fn line_fits(points: &[DVec2], tol: f64) -> bool {
    line_off(points) <= tol
}

/// The arc from a run's first point to its last that passes nearest its other points: its
/// sagitta (see [`Seg::Arc`]) and how far the points get from it.
fn arc_through(points: &[DVec2]) -> Option<(f64, f64)> {
    let n = points.len();
    if n < 5 {
        return None;
    }
    let (a, b) = (points[0], points[n - 1]);
    let half = a.distance(b) / 2.0;
    if half < 1e-9 {
        return None;
    }
    let (mid, normal) = ((a + b) / 2.0, (b - a).normalize().perp());
    // Each point says where along the chord's bisector the centre is; and which side of
    // the chord the arc is on.
    let mut along: Vec<f64> = Vec::with_capacity(n);
    let mut side = 0.0;
    for p in &points[1..n - 1] {
        let q = *p - mid;
        let off = q.dot(normal);
        side += off;
        if off.abs() > 0.5 {
            along.push((q.length_squared() - half * half) / (2.0 * off));
        }
    }
    if along.len() < 3 {
        return None;
    }
    along.sort_by(f64::total_cmp);
    let t = along[along.len() / 2];
    let (center, radius) = (mid + normal * t, (half * half + t * t).sqrt());
    let sagitta = t + side.signum() * radius;
    let off = points
        .iter()
        .map(|p| (p.distance(center) - radius).abs())
        .fold(0.0, f64::max);
    Some((sagitta, off))
}

/// [`arc_through`]'s sagitta, if every point lies within `tol` of the arc and it isn't as
/// flat as a line.
fn arc_fits(points: &[DVec2], tol: f64) -> Option<f64> {
    let (sagitta, off) = arc_through(points)?;
    (sagitta.abs() > tol && off <= tol).then_some(sagitta)
}

/// Where arcs meet lines, put where they touch. The line found first runs on into the bend
/// as far as the tolerance lets it (at a pixel's fineness a bend begins imperceptibly), so
/// the join is found from the middles of the two instead, which are surely line and surely
/// arc: the circle through the arc's middle, and where the line through the line's middle
/// touches it. The join's point is moved there, and the arc takes the circle's radius.
fn meet_at_tangents(
    points: &mut [DVec2],
    out: &mut [(usize, usize, Piece)],
    tol: f64,
    straighten: f64,
) {
    // The middle three fifths of a piece.
    let middle = |from: usize, to: usize| {
        let trim = (to - from) / 5;
        (from + trim, to - trim)
    };
    for k in 0..out.len() {
        let (from, to, Piece::Arc(was)) = out[k] else {
            continue;
        };
        let (m0, m1) = middle(from, to);
        if m1 - m0 < 5 {
            continue;
        }
        let Some((center, radius)) = circle_through(&points[m0..=m1]) else {
            continue;
        };
        // The line through the middle of a line piece: a point of it and its direction.
        type Pieces = [(usize, usize, Piece)];
        let line_of = |points: &[DVec2], out: &Pieces, piece: usize| -> Option<(DVec2, DVec2)> {
            let &(lf, lt, Piece::Line) = out.get(piece)? else {
                return None;
            };
            let (l0, l1) = middle(lf, lt);
            let d = points[l1] - points[l0];
            if d.length() < 1e-9 {
                return None;
            }
            // (Through the middle's mean; level or plumb if it is nearly so, as it will be
            // made: a short run's direction is a pixel's step out otherwise.)
            let mean = points[l0..=l1].iter().sum::<DVec2>() / (l1 - l0 + 1) as f64;
            let d = [DVec2::X, DVec2::Y]
                .into_iter()
                .find(|axis| between_lines(d, *axis) <= straighten)
                .unwrap_or(d.normalize());
            Some((mean, d))
        };
        // Between two lines it rounds their corner: the circle that touches both, whose
        // centre is on the line halfway between them, so only its radius is to find (from
        // a quarter turn of pixels a free circle's radius is a guess).
        let rounded = (|| {
            let ((p1, d1), (p2, d2)) = (
                line_of(points, out, k.wrapping_sub(1))?,
                line_of(points, out, k + 1)?,
            );
            let cross = d1.perp_dot(d2);
            if cross.abs() < 0.05 {
                return None;
            }
            let corner = p1 + d1 * ((p2 - p1).perp_dot(d2) / cross);
            // Away from the corner along each line, towards the line's own piece.
            let u1 = if (p1 - corner).dot(d1) < 0.0 { -d1 } else { d1 };
            let u2 = if (p2 - corner).dot(d2) < 0.0 { -d2 } else { d2 };
            let half_angle = u1.angle_to(u2).abs() / 2.0;
            let bisector = (u1 + u2).normalize_or_zero();
            if bisector == DVec2::ZERO || half_angle < 0.05 {
                return None;
            }
            let centre_at = |r: f64| corner + bisector * (r / half_angle.sin());
            let squares = |r: f64| -> f64 {
                let c = centre_at(r);
                points[m0..=m1]
                    .iter()
                    .map(|p| (p.distance(c) - r).powi(2))
                    .sum()
            };
            // (Golden-section search: one dip between a pixel and many times the arc's
            // chord.)
            let chord = points[from].distance(points[to]);
            let (mut lo, mut hi) = (1.0, 10.0 * chord.max(4.0));
            let ratio = (5f64.sqrt() - 1.0) / 2.0;
            for _ in 0..60 {
                let (a, b) = (hi - (hi - lo) * ratio, lo + (hi - lo) * ratio);
                if squares(a) < squares(b) {
                    hi = b;
                } else {
                    lo = a;
                }
            }
            let r = (lo + hi) / 2.0;
            let c = centre_at(r);
            let fits = points[m0..=m1]
                .iter()
                .all(|p| (p.distance(c) - r).abs() <= tol);
            let reach = r / half_angle.tan();
            fits.then_some((c, r, corner + u1 * reach, corner + u2 * reach))
        })();
        // Beside one line only: the circle that touches that line, wherever along it and of
        // whatever radius fits the arc's middle best (the free circle through so short a
        // run comes out small).
        let touching = (|| {
            if rounded.is_some() {
                return None;
            }
            let lines = [
                line_of(points, out, k.wrapping_sub(1)),
                line_of(points, out, k + 1),
            ];
            let (p, d) = match lines {
                [Some(line), None] | [None, Some(line)] => line,
                _ => return None,
            };
            let normal = d.perp() * (center - p).dot(d.perp()).signum();
            let chord = points[from].distance(points[to]).max(4.0);
            let squares = |along: f64, r: f64| -> f64 {
                let c = p + d * along + normal * r;
                points[m0..=m1]
                    .iter()
                    .map(|q| (q.distance(c) - r).powi(2))
                    .sum()
            };
            // The lowest of a dip between `lo` and `hi` (golden-section search).
            let lowest = |mut lo: f64, mut hi: f64, f: &dyn Fn(f64) -> f64| -> f64 {
                let ratio = (5f64.sqrt() - 1.0) / 2.0;
                for _ in 0..50 {
                    let (a, b) = (hi - (hi - lo) * ratio, lo + (hi - lo) * ratio);
                    if f(a) < f(b) {
                        hi = b;
                    } else {
                        lo = a;
                    }
                }
                (lo + hi) / 2.0
            };
            let about = (center - p).dot(d);
            let along_for =
                |r: f64| lowest(about - chord, about + chord, &|along| squares(along, r));
            let r = lowest(1.0, 10.0 * chord, &|r| squares(along_for(r), r));
            let c = p + d * along_for(r) + normal * r;
            points[m0..=m1]
                .iter()
                .all(|q| (q.distance(c) - r).abs() <= tol)
                .then_some((c, r))
        })();
        let (center, radius) = rounded
            .map(|(c, r, ..)| (c, r))
            .or(touching)
            .unwrap_or((center, radius));
        let mut touched = false;
        for (line, before) in [(k.wrapping_sub(1), true), (k + 1, false)] {
            let Some(&(lf, lt, Piece::Line)) = out.get(line) else {
                continue;
            };
            let Some((p, d)) = line_of(points, out, line) else {
                continue;
            };
            let foot = match rounded {
                Some((.., first, second)) => {
                    if before {
                        first
                    } else {
                        second
                    }
                }
                None => {
                    let foot = p + d * (center - p).dot(d);
                    if (foot.distance(center) - radius).abs() > tol {
                        continue;
                    }
                    foot
                }
            };
            // The point of the two pieces nearest where they touch becomes the join.
            let (lo, hi) = if before {
                (lf + 1, to - 1)
            } else {
                (from + 1, lt - 1)
            };
            if lo >= hi {
                continue;
            }
            let Some(at) = (lo..=hi).min_by(|i, j| {
                points[*i]
                    .distance(foot)
                    .total_cmp(&points[*j].distance(foot))
            }) else {
                continue;
            };
            points[at] = foot;
            if before {
                out[line].1 = at;
                out[k].0 = at;
            } else {
                out[k].1 = at;
                out[line].0 = at;
            }
            touched = true;
        }
        if touched {
            let (from, to, _) = out[k];
            let half = points[from].distance(points[to]) / 2.0;
            if radius >= half {
                let rise = (radius * radius - half * half).sqrt();
                // (On the side it was. Less or more than half a turn: whichever passes
                // nearer the middle of the stroke it stands for.)
                let normal = (points[to] - points[from]).normalize_or_zero().perp();
                let chord_middle = (points[from] + points[to]) / 2.0;
                let stroke_middle = points[(from + to) / 2];
                let sagitta = [radius - rise, radius + rise]
                    .map(|s| was.signum() * s)
                    .into_iter()
                    .min_by(|a, b| {
                        let off = |s: f64| (chord_middle + normal * s).distance(stroke_middle);
                        off(*a).total_cmp(&off(*b))
                    })
                    .unwrap_or(was);
                out[k].2 = Piece::Arc(sagitta);
            }
        }
    }
}

/// The furthest point from `from` that `fits` reaches (as far as it reaches the nearer
/// ones), given that it reaches `least`.
fn furthest(from: usize, least: usize, last: usize, fits: impl Fn(usize) -> bool) -> usize {
    let (mut good, mut step) = (least, (least - from).max(1));
    // Doubling out, then halving in.
    let mut bad = loop {
        let next = (good + step).min(last);
        if next == good {
            return good;
        }
        if fits(next) {
            good = next;
            step *= 2;
        } else {
            break next;
        }
    };
    while bad - good > 1 {
        let mid = (good + bad) / 2;
        if fits(mid) {
            good = mid;
        } else {
            bad = mid;
        }
    }
    good
}

/// A piece of a run, between two of its points.
#[derive(Clone, Copy, Debug)]
enum Piece {
    Line,
    Arc(f64),
    Bezier(DVec2, DVec2),
}

/// A run as lines and arcs end to end: from each start, whichever reaches further (an arc
/// only when it reaches well past the line, for a flat arc fits a line and the start of a
/// bend after it).
fn lines_and_arcs(points: &mut [DVec2], tol: f64, straighten: f64) -> Vec<(usize, usize, Piece)> {
    let last = points.len() - 1;
    let mut out: Vec<(usize, usize, Piece)> = Vec::new();
    let mut i = 0;
    while i < last {
        let line = furthest(i, i + 1, last, |j| line_fits(&points[i..=j], tol));
        let arc = (i + 4 <= last && arc_fits(&points[i..=i + 4], tol).is_some())
            .then(|| furthest(i, i + 4, last, |j| arc_fits(&points[i..=j], tol).is_some()))
            // (One that only fits further out.)
            .or_else(|| {
                (line + 4..=last)
                    .rev()
                    .step_by(4)
                    .find(|j| arc_fits(&points[i..=*j], tol).is_some())
            });
        let (j, piece) = match arc {
            Some(j) if (j - i) as f64 >= 1.5 * (line - i) as f64 => {
                let sagitta = arc_fits(&points[i..=j], tol).unwrap_or(0.0);
                (j, Piece::Arc(sagitta))
            }
            _ => (line, Piece::Line),
        };
        out.push((i, j, piece));
        i = j;
    }
    // A last piece of a pixel or two goes with the one before it.
    if out.len() > 1
        && let Some(&(from, to, _)) = out.last()
        && to - from < 3
    {
        out.pop();
        if let Some(before) = out.last_mut() {
            before.1 = to;
            if let Piece::Arc(_) = before.2 {
                let run = &points[before.0..=to];
                before.2 = arc_fits(run, 2.0 * tol).map_or(Piece::Line, Piece::Arc);
            }
        }
    }
    // (Again from where the joins now are: the arc's middle is surer once its ends are.)
    for _ in 0..3 {
        meet_at_tangents(points, &mut out, tol, straighten);
    }
    out
}

fn bezier_at(p: &[DVec2; 4], t: f64) -> DVec2 {
    drift_core::shape::bezier_point(p, t)
}

/// One pen curve through a run from its first point to its last, leaving along `t1` and
/// arriving against `t2`, with each point at `u` along it (Schneider's least squares).
fn bezier_through(points: &[DVec2], u: &[f64], t1: DVec2, t2: DVec2) -> [DVec2; 4] {
    let (first, last) = (points[0], points[points.len() - 1]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, &t) in points.iter().zip(u) {
        let s = 1.0 - t;
        let (b0, b1, b2, b3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
        let (a1, a2) = (t1 * b1, t2 * b2);
        let rest = *p - first * (b0 + b1) - last * (b2 + b3);
        c00 += a1.dot(a1);
        c01 += a1.dot(a2);
        c11 += a2.dot(a2);
        x0 += a1.dot(rest);
        x1 += a2.dot(rest);
    }
    let det = c00 * c11 - c01 * c01;
    let span = first.distance(last);
    let (mut left, mut right) = if det.abs() > 1e-12 {
        ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det)
    } else {
        (0.0, 0.0)
    };
    // (Handles that would be backwards or none: a third of the way, as for a plain bend.)
    if left < 1e-6 * span || right < 1e-6 * span {
        left = span / 3.0;
        right = span / 3.0;
    }
    [first, first + t1 * left, last + t2 * right, last]
}

/// One pen curve through a run from its first point to its last, its handles wherever they
/// fit best (least squares), with each point at `u` along it.
fn bezier_free(points: &[DVec2], u: &[f64]) -> Option<[DVec2; 4]> {
    let (first, last) = (points[0], points[points.len() - 1]);
    let (mut c11, mut c12, mut c22) = (0.0, 0.0, 0.0);
    let (mut x1, mut x2) = (DVec2::ZERO, DVec2::ZERO);
    for (p, &t) in points.iter().zip(u) {
        let s = 1.0 - t;
        let (b0, b1, b2, b3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
        let rest = *p - first * b0 - last * b3;
        c11 += b1 * b1;
        c12 += b1 * b2;
        c22 += b2 * b2;
        x1 += rest * b1;
        x2 += rest * b2;
    }
    let det = c11 * c22 - c12 * c12;
    (det.abs() > 1e-12).then(|| {
        [
            first,
            (x1 * c22 - x2 * c12) / det,
            (x2 * c11 - x1 * c12) / det,
            last,
        ]
    })
}

/// A run as pen curves end to end, each within `tol` of its points (Schneider's method: one
/// curve, tried again with each point moved along it to where it is nearest, then cut in
/// two where it is furthest off). `t1` and `t2` are the ways it leaves and arrives; `free`,
/// its handles go wherever they fit best instead (a curve with nothing beside it to leave
/// smoothly: a long handle a degree or two off is pixels off).
fn pen_curves(
    points: &[DVec2],
    from: usize,
    to: usize,
    [t1, t2]: [DVec2; 2],
    tol: f64,
    free: bool,
    out: &mut Vec<(usize, usize, Piece)>,
) {
    let run = &points[from..=to];
    let n = run.len();
    if n <= 2 {
        let d = run[n - 1] - run[0];
        out.push((
            from,
            to,
            Piece::Bezier(run[0] + d / 3.0, run[0] + d * (2.0 / 3.0)),
        ));
        return;
    }
    // Each point's place along the curve: by how far along the run it is.
    let mut u = vec![0.0; n];
    for i in 1..n {
        u[i] = u[i - 1] + run[i].distance(run[i - 1]);
    }
    let length = u[n - 1];
    if length < 1e-9 {
        return;
    }
    u.iter_mut().for_each(|v| *v /= length);
    let mut worst = (0.0, n / 2);
    let mut last = f64::INFINITY;
    for round in 0..24 {
        let curve = free
            .then(|| bezier_free(run, &u))
            .flatten()
            .unwrap_or_else(|| bezier_through(run, &u, t1, t2));
        worst = (0.0, n / 2);
        for i in 1..n - 1 {
            let off = bezier_at(&curve, u[i]).distance(run[i]);
            if off > worst.0 {
                worst = (off, i);
            }
        }
        if worst.0 <= tol {
            out.push((from, to, Piece::Bezier(curve[1], curve[2])));
            return;
        }
        // Hopelessly far, or no nearer for moving the points along it: cut it instead.
        if worst.0 > 40.0 * tol.max(1.0) || (round >= 3 && worst.0 > 0.98 * last) {
            break;
        }
        last = worst.0;
        // Newton's step for each point's nearest place on the curve.
        let d1: [DVec2; 3] = std::array::from_fn(|k| (curve[k + 1] - curve[k]) * 3.0);
        let d2: [DVec2; 2] = std::array::from_fn(|k| (d1[k + 1] - d1[k]) * 2.0);
        for i in 1..n - 1 {
            let t = u[i];
            let s = 1.0 - t;
            let off = bezier_at(&curve, t) - run[i];
            let first = d1[0] * (s * s) + d1[1] * (2.0 * s * t) + d1[2] * (t * t);
            let second = d2[0] * s + d2[1] * t;
            let slope = first.dot(first) + off.dot(second);
            if slope.abs() > 1e-12 {
                u[i] = (t - off.dot(first) / slope).clamp(0.0, 1.0);
            }
        }
    }
    let split = worst.1.clamp(1, n - 2);
    let (before, after) = (run[split.saturating_sub(2)], run[(split + 2).min(n - 1)]);
    let through = (after - before).normalize_or(t1);
    pen_curves(points, from, from + split, [t1, -through], tol, false, out);
    pen_curves(points, from + split, to, [through, t2], tol, false, out);
}

/// The way a run leaves its first point (`forward`), or arrives at its last, looking a few
/// points along it.
fn tangent(run: &[DVec2], forward: bool) -> DVec2 {
    let n = run.len();
    let reach = (n / 8).clamp(4, 12).min(n - 1);
    let (at, towards) = if forward {
        (run[0], run[reach])
    } else {
        (run[n - 1], run[n - 1 - reach])
    };
    (towards - at).normalize_or(DVec2::X)
}

/// A run without corners, fitted. Lines and arcs, where they meet smoothly as the stroke
/// does. Where they would meet at a kink the stroke doesn't have (a soft, freehand bend),
/// the long straight runs stay lines and what lies between them is pen curves, leaving
/// each line along it. A run with no long line in it is pen curves throughout, if they do
/// it in far fewer pieces than arcs would.
fn pieces(points: &mut [DVec2], tol: f64, straighten: f64) -> Vec<(usize, usize, Piece)> {
    // (Shorter than this a line isn't surely one: it may be a bend's chord.)
    const LONG: f64 = 24.0;
    let was = points.to_vec();
    let la = lines_and_arcs(points, tol, straighten);
    let last = was.len() - 1;
    // The way a piece runs at its start (`at_start`) or its end.
    let way = |points: &[DVec2], (from, to, piece): (usize, usize, Piece), at_start: bool| {
        let chord = points[to] - points[from];
        match piece {
            Piece::Arc(sagitta) => {
                let turn = 2.0 * (sagitta / (chord.length() / 2.0).max(1e-9)).atan();
                DVec2::from_angle(if at_start { turn } else { -turn }).rotate(chord)
            }
            _ => chord,
        }
    };
    let smooth = |k: usize| -> bool {
        let (out, into) = (way(points, la[k], false), way(points, la[k + 1], true));
        out.length() < 1e-9
            || into.length() < 1e-9
            || out.angle_to(into).abs() <= 12f64.to_radians()
    };
    // (A join that turns sharply is a corner that wasn't seen as one: it stays a corner.)
    let corner = |k: usize| -> bool {
        let (out, into) = (way(points, la[k], false), way(points, la[k + 1], true));
        out.length() > 1e-9 && into.length() > 1e-9 && out.angle_to(into).abs() > 35f64.to_radians()
    };
    let smooth = |k: usize| smooth(k) || corner(k);
    let kinked = (0..la.len().saturating_sub(1)).any(|k| !smooth(k));
    let long_line = |&(from, to, piece): &(usize, usize, Piece)| {
        matches!(piece, Piece::Line) && points[from].distance(points[to]) >= LONG
    };
    if !kinked {
        // All smooth: as it is, unless it is a string of arcs that one or two pen curves do.
        if la.len() > 2 && !la.iter().any(long_line) {
            let mut curves = Vec::new();
            let (t1, t2) = (tangent(&was, true), tangent(&was, false));
            pen_curves(&was, 0, last, [t1, t2], tol, true, &mut curves);
            if !curves.is_empty() && 3 * curves.len() <= la.len() {
                points.copy_from_slice(&was);
                return curves;
            }
        }
        return la;
    }
    // One pen curve (or two) for all of it is what a hand drew, straight at its ends or not.
    {
        let mut curves = Vec::new();
        let (t1, t2) = (tangent(&was, true), tangent(&was, false));
        pen_curves(&was, 0, last, [t1, t2], tol, true, &mut curves);
        if !curves.is_empty() && curves.len() <= 2 {
            points.copy_from_slice(&was);
            return curves;
        }
    }
    // Kept as they are: long lines, and arcs that meet both their neighbours smoothly.
    let kept: Vec<bool> = (0..la.len())
        .map(|k| {
            long_line(&la[k])
                || (matches!(la[k].2, Piece::Arc(_))
                    && (k == 0 || smooth(k - 1))
                    && (k + 1 == la.len() || smooth(k)))
        })
        .collect();
    if !kept.iter().any(|k| *k) {
        let mut curves = Vec::new();
        let (t1, t2) = (tangent(&was, true), tangent(&was, false));
        pen_curves(&was, 0, last, [t1, t2], tol, true, &mut curves);
        if curves.is_empty() {
            return la;
        }
        points.copy_from_slice(&was);
        return curves;
    }
    let mut out = Vec::new();
    let mut k = 0;
    while k < la.len() {
        if kept[k] {
            out.push(la[k]);
            k += 1;
            continue;
        }
        // A stretch between kept pieces: pen curves from where the one before ends to
        // where the one after begins, along each where it meets them.
        let first = k;
        while k < la.len() && !kept[k] {
            k += 1;
        }
        let (from, to) = (la[first].0, la[k - 1].1);
        let run = &points[from..=to];
        let t1 = match first.checked_sub(1) {
            Some(before) => way(points, la[before], false).normalize_or(tangent(run, true)),
            None => tangent(run, true),
        };
        let t2 = match la.get(k) {
            Some(after) => -way(points, *after, true).normalize_or(-tangent(run, false)),
            None => tangent(run, false),
        };
        let before = out.len();
        pen_curves(points, from, to, [t1, t2], tol, false, &mut out);
        if out.len() == before {
            out.extend_from_slice(&la[first..k]);
        }
    }
    out
}

/// Fit every stroke.
pub(crate) fn fit(strokes: &Strokes, options: &Options) -> Drawing {
    let tol = options.smoothness;
    let straighten = options.straighten.to_radians();
    let mut drawing = Drawing {
        nodes: strokes.nodes.clone(),
        ..Drawing::default()
    };
    let mut starts = Vec::with_capacity(strokes.strokes.len() + 1);
    for stroke in &strokes.strokes {
        starts.push(drawing.segs.len());
        let mut points = smoothed(&stroke.points, stroke.closed);
        if points.len() < 2 {
            continue;
        }
        let mut cuts = corners(&points, stroke.closed);
        let ends = match (stroke.closed, stroke.ends) {
            (false, Some(ends)) => ends,
            // Closed through a node: from the node round to it.
            (true, Some(ends)) => {
                points.push(points[0]);
                cuts.retain(|c| *c != 0);
                ends
            }
            // A ring: a circle if it is one; else from a corner of it (or anywhere) round.
            (_, None) => {
                // (Whatever corners it seems to have: a small ring thins to a polygon.)
                if let Some((center, radius)) = circle_through(&points)
                    && points
                        .iter()
                        .all(|p| (p.distance(center) - radius).abs() <= tol)
                {
                    drawing.segs.push(Seg::Circle { center, radius });
                    continue;
                }
                // (Without a corner: from the middle of its longest straight run, if it has
                // one, so that no bend is cut in two there; the two halves of the run are
                // made one line again afterwards.)
                let start = cuts.first().copied().unwrap_or_else(|| {
                    let mut round = points.clone();
                    round.push(points[0]);
                    lines_and_arcs(&mut round, tol, straighten)
                        .into_iter()
                        .filter(|(.., piece)| matches!(piece, Piece::Line))
                        .max_by_key(|(from, to, _)| to - from)
                        .map_or(0, |(from, to, _)| ((from + to) / 2) % points.len())
                });
                points.rotate_left(start);
                points.push(points[0]);
                cuts = cuts.iter().skip(1).map(|c| c - start).collect();
                let node = drawing.nodes.len();
                drawing.nodes.push(points[0]);
                [node, node]
            }
        };
        let last = points.len() - 1;
        cuts.retain(|c| *c > 0 && *c < last);
        // The runs between corners, each between two nodes.
        let mut from = (0, ends[0]);
        for cut in cuts.into_iter().chain([last]) {
            let to = if cut == last {
                (last, ends[1])
            } else {
                drawing.nodes.push(points[cut]);
                (cut, drawing.nodes.len() - 1)
            };
            let mut run = points[from.0..=to.0].to_vec();
            let fitted = pieces(&mut run, tol, straighten);
            let count = fitted.len();
            let mut a = from.1;
            for (k, (i, j, piece)) in fitted.into_iter().enumerate() {
                let b = if k + 1 == count {
                    to.1
                } else {
                    drawing.nodes.push(run[j]);
                    drawing.nodes.len() - 1
                };
                drawing.segs.push(match piece {
                    Piece::Line => Seg::Line {
                        a,
                        b,
                        middle: run[i..=j].iter().sum::<DVec2>() / (j - i + 1) as f64,
                        weight: (j - i + 1) as f64,
                    },
                    Piece::Arc(sagitta) => Seg::Arc { a, b, sagitta },
                    Piece::Bezier(c1, c2) => Seg::Bezier { a, b, c1, c2 },
                });
                a = b;
            }
            from = to;
        }
    }
    starts.push(drawing.segs.len());
    drawing.seg_ranges = starts.windows(2).map(|w| w[0]..w[1]).collect();
    drawing
}

/// The angle between two directions, whichever way each points (0 to a quarter turn).
pub(crate) fn between_lines(u: DVec2, v: DVec2) -> f64 {
    let angle = u.angle_to(v).abs();
    angle.min(PI - angle)
}
