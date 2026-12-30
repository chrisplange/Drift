//! Combining closed shapes: what adding, subtracting, intersecting and dividing them makes, as
//! exact curves. Lines stay lines and arcs stay arcs (of the same circle); ellipses and
//! Béziers stay their kind, cut where they are crossed, never flattened.
//!
//! Every shape's curves are cut where they cross any other and their ends snapped to one set
//! of vertices ([`crate::regions::RegionTolerance`]'s snap, the tolerance areas are found
//! with); stretches curves share become one edge that knows every curve along it. Which
//! shapes each side of an edge is inside is then counted exactly, along a ray against the
//! curves themselves, so the edges between what the operation keeps and what it doesn't are
//! the result's outline. Those are followed round into loops, and pieces of one curve, or of
//! one line or circle where two shapes ran on into each other, are put back together.
//!
//! A shape is given as the curves of its outline, holes included, in any order: a point is
//! inside when a ray from it crosses them an odd number of times.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

use drift_core::{Bounds, DVec2, Shape, tolerance};

use crate::intersect::intersect;
use crate::regions::{RegionTolerance, lines_along};
use crate::{param_of, same_shape};

/// What to make of the shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    /// Everything in any of them.
    Add,
    /// The first without the others.
    Subtract,
    /// What is in all of them.
    Intersect,
    /// Each part their outlines cut one another into, as an area of its own.
    Divide,
}

/// Why nothing was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The curves of this shape don't close.
    Open(usize),
    /// The shapes don't overlap (or, to add them, share an edge): nothing would change.
    Apart,
    /// Nothing would be left.
    Empty,
    /// The outlines run too close together to tell which side is which.
    Unclear,
}

/// A curve of a result, in the order round its ring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub shape: Shape,
    /// The points it runs between round the ring ([`Combined::points`]); the same one for a
    /// closed curve.
    pub from: usize,
    pub to: usize,
    /// Round the ring it runs against its shape's own direction.
    pub reversed: bool,
    /// The curve it is, or is a piece of: the shape and the place in its list. None where
    /// curves of several shapes ran on into one.
    pub source: Option<(usize, usize)>,
    /// It is the whole of its source.
    pub whole: bool,
    /// The first of the shapes it runs along.
    pub operand: usize,
}

/// A closed loop of curves that meets itself nowhere.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub pieces: Vec<Piece>,
    /// The area it encloses.
    pub area: f64,
}

/// One area of a result: counter-clockwise round it, clockwise round its holes.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub outer: Ring,
    pub holes: Vec<Ring>,
    /// Its area, without its holes.
    pub area: f64,
    /// A point inside it.
    pub inside: DVec2,
}

/// What [`combine`] made.
#[derive(Clone, Debug, PartialEq)]
pub struct Combined {
    pub points: Vec<DVec2>,
    pub areas: Vec<Area>,
}

impl Combined {
    /// Whether every piece ends within `near` of where it says, and a closed one where it starts.
    fn meets(&self, near: f64) -> bool {
        self.areas
            .iter()
            .flat_map(|a| std::iter::once(&a.outer).chain(&a.holes))
            .flat_map(|r| &r.pieces)
            .all(|p| {
                let [from, to] = [p.from, p.to].map(|v| self.points[v]);
                if p.shape.is_closed() {
                    // (Between two points hardly over the snap apart, across the curve and not
                    // along it, all but nothing of it is missing: they are one, told wider.)
                    return p.from == p.to && distance(&p.shape, from) <= near;
                }
                let [a, b] = [0.0, end_of(&p.shape)].map(|t| p.shape.point_at(t));
                let (a, b) = if p.reversed { (b, a) } else { (a, b) };
                a.distance(from) <= near && b.distance(to) <= near
            })
    }
}

/// How much wider than the regions' snap outlines are taken as one, tried in turn, when they
/// don't come out closed: ends a solve left as close as it comes. The last is no more than a
/// trim allows at a curve's own end.
const SNAPS: [f64; 3] = [1.0, 10.0, 100.0];

/// How far from an end, in snaps, a numeric crossing (of an ellipse or a Bézier) is still at
/// that end: as far off as the search leaves one.
const NUMERIC_END: f64 = 10.0;

/// Two curves of one shape joined end to end cross nowhere this close to their joint,
/// relative to the coordinates' size: a crossing found there is the joint.
const AT_JOINT: f64 = 1e-7;

/// Sides of different shapes this close (mm) were meant to lie together: a file's coordinates,
/// written to six decimals, put one drawn on another up to a diagonal step of the last off it.
const ROUNDED: f64 = 2e-6;

/// And no more than this share of the smallest shape's size, so that nothing drawn small is
/// taken for rounding.
const ROUNDED_SHARE: f64 = tolerance::NEAR;

/// Where along an edge its sides are told, in turn, until one is [`CLEAR`] of the others.
const PLACES: [f64; 7] = [0.5, 0.3, 0.7, 0.15, 0.85, 0.4, 0.6];

/// How far from the nearest other edge, in snaps, the sides at a place can't be mistaken.
const CLEAR: f64 = 100.0;

/// Parameters this close (along a curve, or round one) are one.
const SAME_PARAM: f64 = 1e-9;

/// Combine closed shapes, the bottom one first.
pub fn combine(shapes: &[Vec<Shape>], op: Op) -> Result<Combined, Refusal> {
    let input = Input::new(shapes)?;
    // As near as outlines that a solve left are taken to meet.
    let near = input.snap * SNAPS[2];
    let mut why = None;
    if let Some(snap) = input.rounded_apart(shapes) {
        match input.combine(op, snap) {
            Ok(c) if c.meets(near) => return Ok(c),
            Err(e @ (Refusal::Apart | Refusal::Empty)) => return Err(e),
            // (As drawn, then.)
            _ => {}
        }
    }
    for wider in SNAPS {
        match input.combine(op, input.snap * wider) {
            Err(e @ (Refusal::Open(_) | Refusal::Unclear)) => {
                why.get_or_insert(e);
            }
            // (Never a gap: with the next, or not at all.)
            Ok(c) if !c.meets(near) => {
                why.get_or_insert(Refusal::Unclear);
            }
            done => return done,
        }
    }
    Err(why.unwrap_or(Refusal::Unclear))
}

/// Whether closed shapes keep clear of each other's outlines, touching at points at most: each
/// two are apart, or one lies inside the other (an outline and its holes).
pub fn clear_of_each_other(shapes: &[Vec<Shape>]) -> bool {
    let Ok(input) = Input::new(shapes) else {
        return false;
    };
    let Ok(plan) = input.plan(input.snap) else {
        return false;
    };
    // (For each two, whether the first's edges run outside, and inside, the second.)
    let n = shapes.len();
    let mut runs = vec![[false; 2]; n * n];
    for e in &plan.edges {
        let mut on = (0..n).filter(|&k| e.on[k]);
        let Some(own) = on.next() else {
            return false;
        };
        if on.next().is_some() {
            return false;
        }
        for other in (0..n).filter(|&k| k != own) {
            runs[own * n + other][usize::from(e.left[other])] = true;
        }
    }
    runs.iter().all(|r| *r != [true, true])
}

/// The shapes as one list of curves.
struct Input {
    curves: Vec<Shape>,
    /// Which shape each is of, and its place there.
    of: Vec<(usize, usize)>,
    shapes: usize,
    snap: f64,
    /// The size of the coordinates.
    scale: f64,
}

/// The highest parameter of a curve (see [`Shape::point_at`]).
fn end_of(shape: &Shape) -> f64 {
    match *shape {
        Shape::Arc { sweep, .. } | Shape::Ellipse { sweep, .. } => sweep.min(TAU),
        Shape::Circle { .. } => TAU,
        Shape::Line { .. } | Shape::Bezier { .. } | Shape::Point(_) => 1.0,
    }
}

/// The part of a curve from `t0` to `t1`; round a closed one, `t1` may pass its start.
fn part(shape: &Shape, t0: f64, t1: f64) -> Shape {
    match *shape {
        Shape::Line { .. } => Shape::Line {
            a: shape.point_at(t0),
            b: shape.point_at(t1),
        },
        Shape::Circle { center, radius } => Shape::Arc {
            center,
            radius,
            start: t0,
            sweep: t1 - t0,
        },
        Shape::Arc {
            center,
            radius,
            start,
            ..
        } => Shape::Arc {
            center,
            radius,
            start: start + t0,
            sweep: t1 - t0,
        },
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            ..
        } => Shape::Ellipse {
            center,
            major,
            minor,
            start: start + t0,
            sweep: t1 - t0,
        },
        Shape::Bezier { p } => Shape::Bezier {
            p: drift_core::shape::bezier_piece(&p, t0, t1),
        },
        Shape::Point(p) => Shape::Point(p),
    }
}

fn is_free(shape: &Shape) -> bool {
    matches!(shape, Shape::Ellipse { .. } | Shape::Bezier { .. })
}

/// Where a cubic Bézier crosses itself, as its two parameters there.
fn self_crossing(p: &[DVec2; 4]) -> Option<[f64; 2]> {
    let a = p[3] - p[2] * 3.0 + p[1] * 3.0 - p[0];
    let b = (p[2] - p[1] * 2.0 + p[0]) * 3.0;
    let c = (p[1] - p[0]) * 3.0;
    // B(t) = B(s), divided by t - s, with u = t + s and v = ts: a(u² - v) + bu + c = 0.
    let ab = a.perp_dot(b);
    if ab.abs() <= tolerance::PARALLEL_SINE * a.length() * b.length() {
        return None;
    }
    let u = -a.perp_dot(c) / ab;
    let v = u * u + (b.dot(a) * u + c.dot(a)) / a.length_squared();
    let d = u * u - 4.0 * v;
    if d <= 0.0 || !d.is_finite() {
        return None;
    }
    let r = d.sqrt();
    let t = [(u - r) / 2.0, (u + r) / 2.0];
    (t[0] >= 0.0 && t[1] <= 1.0 && t[1] - t[0] > SAME_PARAM).then_some(t)
}

/// [`param_of`], for an ellipse or a Bézier brought to where the curve is square to the way
/// to `p` (the search behind it leaves the parameter good to half the digits).
pub fn param_at(shape: &Shape, p: DVec2) -> f64 {
    let mut t = param_of(shape, p);
    if !is_free(shape) {
        return t;
    }
    let end = end_of(shape);
    for _ in 0..4 {
        let h = 1e-6 * end;
        let d = (shape.point_at(t + h) - shape.point_at(t - h)) / (2.0 * h);
        let step = (p - shape.point_at(t)).dot(d) / d.length_squared();
        if !step.is_finite() || step.abs() > 1e-3 * end {
            break;
        }
        t = (t + step).clamp(0.0, end);
    }
    t
}

/// How far `p` is off a curve, by the side it is on (positive to the left). None past an open
/// curve's end, where there is no side.
fn off(shape: &Shape, p: DVec2) -> Option<f64> {
    let (end, t) = (end_of(shape), param_beside(shape, p));
    let at = shape.point_at(t);
    let far = p.distance(at);
    if !shape.is_closed() && (t <= SAME_PARAM * end || t >= end * (1.0 - SAME_PARAM)) {
        return (far <= tolerance::NONE).then_some(0.0);
    }
    let h = 1e-6 * end;
    let left = (shape.point_at(t + h) - shape.point_at(t - h)).perp();
    Some(if left.dot(p - at) < 0.0 { -far } else { far })
}

/// The parameter of the point of a curve nearest to `p`, which may be well off it (an
/// ellipse's [`param_of`] is of a point on it).
fn param_beside(shape: &Shape, p: DVec2) -> f64 {
    let Shape::Ellipse {
        center,
        major,
        minor,
        start,
        sweep,
    } = *shape
    else {
        return param_of(shape, p);
    };
    // (A whole one is searched from the side away from `p`: the search doesn't look past
    // where it starts.)
    let from = if shape.is_closed() {
        drift_core::shape::ellipse_angle(center, major, minor, p) - PI
    } else {
        start
    };
    let t = crate::nearest_on_ellipse(center, major, minor, from, sweep.min(TAU), p).1 - start;
    if shape.is_closed() {
        t.rem_euclid(TAU)
    } else {
        t.clamp(0.0, end_of(shape))
    }
}

/// How far `p` is from a curve.
fn distance(shape: &Shape, p: DVec2) -> f64 {
    match shape {
        Shape::Ellipse { .. } => shape.point_at(param_beside(shape, p)).distance(p),
        _ => crate::distance(shape, p),
    }
}

/// A stretch of a curve as its chord.
#[derive(Clone, Copy, Debug)]
struct Chord {
    from: DVec2,
    way: DVec2,
    long: f64,
    /// The curve stays this near the chord.
    sag: f64,
    /// And runs within this angle of its direction.
    turn: f64,
}

impl Chord {
    fn new(from: DVec2, to: DVec2, sag: f64, turn: f64) -> Self {
        let d = to - from;
        Self {
            from,
            way: d.normalize_or_zero(),
            long: d.length(),
            sag,
            turn,
        }
    }

    /// How far `p` is off it.
    fn off(&self, p: DVec2) -> f64 {
        let on = (p - self.from).dot(self.way).clamp(0.0, self.long);
        p.distance(self.from + self.way * on)
    }

    /// Whether the two stretches surely keep farther apart than `snap`: one is all to a side
    /// of the other, or past an end of it.
    fn clear_of(&self, other: &Self, snap: f64) -> bool {
        let reach = self.sag + other.sag + snap;
        let beside = |s: &Self, o: &Self| {
            let (p, q) = (o.from - s.from, o.from + o.way * o.long - s.from);
            let (on, off) = (
                [p.dot(s.way), q.dot(s.way)],
                [s.way.perp_dot(p), s.way.perp_dot(q)],
            );
            off[0].min(off[1]) > reach
                || off[0].max(off[1]) < -reach
                || on[0].min(on[1]) > s.long + reach
                || on[0].max(on[1]) < -reach
        };
        beside(self, other) || beside(other, self)
    }

    /// Whether the two stretches may anywhere run the same way (or opposite). Two that don't
    /// cross once at most: between two crossings each would turn past the line through them.
    fn may_run_alike(&self, other: &Self) -> bool {
        let (sine, cosine) = (self.way.perp_dot(other.way), self.way.dot(other.way));
        sine.abs().atan2(cosine.abs()) <= self.turn + other.turn + tolerance::ANGLE
    }
}

/// A curve as the chords [`intersect`] takes it in (it finds one crossing of two chords at
/// most), and as [`Chords::EACH`] of them after another made one.
struct Chords {
    fine: Vec<Chord>,
    coarse: Vec<Chord>,
}

impl Chords {
    const EACH: usize = 8;

    fn new(shape: &Shape) -> Self {
        let end = end_of(shape);
        let round = |n: f64, least: f64| (end / TAU * n).ceil().max(least) as usize;
        let n = match shape {
            Shape::Line { .. } | Shape::Point(_) => 1,
            Shape::Circle { .. } | Shape::Arc { .. } => round(96.0, 6.0),
            Shape::Ellipse { .. } => round(128.0, 8.0),
            Shape::Bezier { .. } => 48,
        };
        let step = end / n as f64;
        let p: Vec<DVec2> = (0..=n).map(|k| shape.point_at(step * k as f64)).collect();
        // Round a circle of radius 1, which an ellipse is one of drawn out to its axes.
        let bow = 1.0 - (step / 2.0).cos();
        let fine: Vec<Chord> = (0..n)
            .map(|k| {
                let (from, to) = (p[k], p[k + 1]);
                let turned = |d: DVec2| {
                    let chord = to - from;
                    chord.perp_dot(d).abs().atan2(chord.dot(d))
                };
                let (sag, turn) = match *shape {
                    Shape::Line { .. } | Shape::Point(_) => (0.0, 0.0),
                    Shape::Circle { radius, .. } | Shape::Arc { radius, .. } => {
                        (radius * bow, step / 2.0)
                    }
                    Shape::Ellipse {
                        major,
                        minor,
                        start,
                        ..
                    } => {
                        let side = major.perp().normalize_or_zero() * minor;
                        // (It turns one way only: most at an end.)
                        let turn = [k, k + 1]
                            .map(|k| (start + step * k as f64).sin_cos())
                            .map(|(sin, cos)| turned(side * cos - major * sin));
                        (major.length().max(minor) * bow, turn[0].max(turn[1]))
                    }
                    Shape::Bezier { p } => {
                        let t0 = step * k as f64;
                        // The second derivative at both its ends, and the first between them
                        // (within the triangle of these three).
                        let d = [p[1] - p[0], p[2] - p[1], p[3] - p[2]].map(|d| d * 3.0);
                        let dd = [(d[1] - d[0]) * 2.0, (d[2] - d[1]) * 2.0];
                        let bend = [t0, t0 + step].map(|t| dd[0].lerp(dd[1], t));
                        let first = d[0].lerp(d[1], t0).lerp(d[1].lerp(d[2], t0), t0);
                        let second = first + bend[0] * (step / 2.0);
                        let turn = [first, second, second + bend[1] * (step / 2.0)].map(turned);
                        (
                            bend[0].length().max(bend[1].length()) * step * step / 8.0,
                            turn[0].max(turn[1]).max(turn[2]),
                        )
                    }
                };
                Chord::new(from, to, sag, turn)
            })
            .collect();
        let coarse = fine
            .chunks(Self::EACH)
            .enumerate()
            .map(|(i, of)| {
                let first = i * Self::EACH;
                let chord = Chord::new(p[first], p[first + of.len()], 0.0, PI);
                let most = |far: f64, x: f64| far.max(x);
                let off = of.iter().map(|c| chord.off(c.from)).fold(0.0, most);
                Chord {
                    sag: off + of.iter().map(|c| c.sag).fold(0.0, most),
                    ..chord
                }
            })
            .collect();
        Self { fine, coarse }
    }

    /// Which of its chords may meet `other` within `snap`; `alike`, only where the two may
    /// run the same way (and so meet twice, or touch).
    fn near(&self, other: &Self, snap: f64, alike: bool) -> Vec<bool> {
        let mut out = vec![false; self.fine.len()];
        for (i, a) in self.coarse.iter().enumerate() {
            for (j, b) in other.coarse.iter().enumerate() {
                if a.clear_of(b, snap) {
                    continue;
                }
                let of = other.fine.iter().skip(j * Self::EACH).take(Self::EACH);
                for (k, a) in self.fine.iter().enumerate().skip(i * Self::EACH) {
                    if k == (i + 1) * Self::EACH {
                        break;
                    }
                    out[k] = out[k]
                        || of
                            .clone()
                            .any(|b| (!alike || a.may_run_alike(b)) && !a.clear_of(b, snap));
                }
            }
        }
        out
    }
}

/// Where curve `a` meets `b`, one of them an ellipse or a Bézier, as a parameter along each,
/// told by the side of `b` it is on, along those of its [`Chords`] that are `near`: for what
/// [`intersect`] doesn't say of two that meet twice in one place, or that it found so close
/// for so long (an ellipse's tip and a circle that curves the same there) that it took them
/// to run along each other. Stretches closer than `snap` come as several places
/// ([`one_touch`] makes one of them).
fn meetings(a: &Shape, b: &Shape, near: &[bool], snap: f64) -> Vec<[f64; 2]> {
    if !near.contains(&true) {
        return Vec::new();
    }
    // (All along each other: they share an edge, and cut each other nowhere.)
    let all_along = |a: &Shape, b: &Shape| {
        [0.5, 0.25, 0.75, 0.1, 0.9]
            .iter()
            .all(|f| distance(b, a.point_at(end_of(a) * f)) <= 2.0 * snap)
    };
    if all_along(a, b) || all_along(b, a) {
        return Vec::new();
    }
    let gap = |t: f64| off(b, a.point_at(t));
    let end = end_of(a);
    let step = end / near.len() as f64;
    // Beside the ends of `b`, which may both lie along one chord of `a`.
    let mut beside: Vec<f64> = if b.is_closed() {
        Vec::new()
    } else {
        [0.0, end_of(b)]
            .map(|u| param_beside(a, b.point_at(u)))
            .to_vec()
    };
    beside.sort_by(f64::total_cmp);
    // Where each of the chords is looked at.
    let looked = |k: usize| {
        let (from, to) = (step * k as f64, step * (k + 1) as f64);
        let mut at = vec![from, to];
        // (Not right by another: which of the two is nearer would be told by rounding.)
        let apart = SAME_PARAM.max(1e-6 * step);
        for t in &beside {
            if *t > from && *t < to && at.iter().all(|u| (t - u).abs() > apart) {
                at.push(*t);
            }
        }
        if let [_, _, t, u] = at[..] {
            at.push((t + u) / 2.0);
        }
        at.sort_by(f64::total_cmp);
        at
    };
    // Where the side changes between two places, if it does by crossing (and not by another
    // part of `b` being the nearer).
    let crossing = |mut lo: f64, mut hi: f64, from: f64| {
        for _ in 0..60 {
            let t = (lo + hi) / 2.0;
            // (Past an end of `b`, where the crossing isn't yet.)
            if gap(t).is_none_or(|g| g * from > 0.0) {
                lo = t;
            } else {
                hi = t;
            }
        }
        let t = (lo + hi) / 2.0;
        (gap(t)?.abs() <= snap).then_some(t)
    };
    let mut out: Vec<f64> = Vec::new();
    // Along `at`, one after another, with the gap at each; `outside` are the places before
    // the first and after the last.
    let mut run = |at: &[(f64, Option<f64>)], outside: [f64; 2]| {
        for (i, &(t, g)) in at.iter().enumerate() {
            let Some(g) = g else { continue };
            if g.abs() <= snap {
                out.push(t);
                continue;
            }
            let (before, after) = (i.checked_sub(1).map(|i| at[i]), at.get(i + 1).copied());
            if let Some((u, Some(next))) = after
                && next.abs() > snap
                && g * next < 0.0
            {
                out.extend(crossing(t, u, g));
                continue;
            }
            // The nearest of its neighbours, and near enough to come to `b` between them:
            // how near it comes there.
            let nearer = |x: Option<(f64, Option<f64>)>| {
                x.and_then(|x| x.1)
                    .is_some_and(|x| x * g < 0.0 || x.abs() < g.abs())
            };
            let (mut lo, mut hi) = (
                before.map_or(outside[0], |x| x.0),
                after.map_or(outside[1], |x| x.0),
            );
            let p = a.point_at(t);
            let reach = a.point_at(lo).distance(p).max(a.point_at(hi).distance(p));
            if nearer(before) || nearer(after) || g.abs() > 1.5 * reach {
                continue;
            }
            let ends = (lo, hi);
            let golden = (5f64.sqrt() - 1.0) / 2.0;
            // (To the other side of `b` counts as nearer still.)
            let height = |t: f64| gap(t).map_or(f64::INFINITY, |x| x * g.signum());
            for _ in 0..50 {
                let (x, y) = (hi - golden * (hi - lo), lo + golden * (hi - lo));
                let (of_x, of_y) = (height(x), height(y));
                // (Past an end of `b` there is no height: back towards `t`.)
                if of_x < of_y || (of_x == f64::INFINITY && x > t) {
                    hi = y;
                } else {
                    lo = x;
                }
            }
            let low = (lo + hi) / 2.0;
            let h = height(low);
            if h.abs() <= snap {
                out.push(low);
            } else if h < 0.0 {
                out.extend(crossing(ends.0, low, g));
                out.extend(crossing(ends.1, low, g));
            }
        }
    };
    let mut k = 0;
    while k < near.len() {
        let first = k;
        let mut at: Vec<(f64, Option<f64>)> = Vec::new();
        while k < near.len() && near[k] {
            at.extend(
                looked(k)
                    .into_iter()
                    .skip(usize::from(k > first))
                    .map(|t| (t, gap(t))),
            );
            k += 1;
        }
        if let [from, .., to] = at[..] {
            let (mut lo, mut hi) = (from.0 - step, to.0 + step);
            if !a.is_closed() {
                (lo, hi) = (lo.max(0.0), hi.min(end));
            }
            run(&at, [lo, hi]);
        }
        k += 1;
    }
    out.into_iter()
        .map(|t| {
            let t = if a.is_closed() { t.rem_euclid(TAU) } else { t };
            [t, param_beside(b, a.point_at(t))]
        })
        .collect()
}

/// Meetings of two curves with those between which the curves stay within `near` made one:
/// a touch that the search found from either side, or a strip too thin to be told from one.
/// It is put halfway; or at the curves' own ends, if any of them is one.
fn one_touch(
    a: &Shape,
    b: &Shape,
    mut hits: Vec<(DVec2, [f64; 2])>,
    near: f64,
) -> Vec<(DVec2, [f64; 2])> {
    if hits.len() < 2 {
        return hits;
    }
    hits.sort_by(|x, y| x.1[0].total_cmp(&y.1[0]));
    let n = hits.len();
    // How far on along `a` the next one is.
    let on = |i: usize| {
        let far = hits[(i + 1) % n].1[0] - hits[i].1[0];
        if i + 1 == n { far + TAU } else { far }
    };
    let runs_on = |i: usize| {
        (i + 1 < n || a.is_closed())
            && [0.5, 0.25, 0.75, 0.125, 0.875]
                .iter()
                .all(|f| distance(b, a.point_at(hits[i].1[0] + on(i) * f)) <= near)
    };
    let runs: Vec<bool> = (0..n).map(runs_on).collect();
    if !runs.contains(&true) {
        return hits;
    }
    let at_end = |s: &Shape, t: f64| !s.is_closed() && (t == 0.0 || t == end_of(s));
    // From after a gap (round a closed curve that has none, from anywhere).
    let start = runs.iter().position(|r| !r).map_or(0, |i| i + 1);
    let mut out = Vec::new();
    let mut k = 0;
    while k < n {
        let first = (start + k) % n;
        let mut long = 0.0;
        let mut of = vec![first];
        while k + of.len() < n && runs[(start + k + of.len() - 1) % n] {
            long += on((start + k + of.len() - 1) % n);
            of.push((start + k + of.len()) % n);
        }
        k += of.len();
        let ends = of
            .iter()
            .map(|&i| hits[i])
            .filter(|(_, t)| at_end(a, t[0]) || at_end(b, t[1]));
        let before = out.len();
        out.extend(ends);
        if out.len() > before {
            continue;
        }
        if of.len() == 1 {
            out.push(hits[first]);
            continue;
        }
        let mut t = hits[first].1[0] + long / 2.0;
        if a.is_closed() {
            t = t.rem_euclid(TAU);
        }
        let p = a.point_at(t);
        out.push((p, [t, param_beside(b, p)]));
    }
    out
}

/// A stretch of an input curve along an edge.
#[derive(Clone, Copy, Debug)]
struct Along {
    curve: usize,
    t0: f64,
    t1: f64,
    /// It runs against the edge.
    flip: bool,
}

/// A stretch between two vertices that no curve crosses.
struct Edge {
    from: usize,
    to: usize,
    /// From `from` to `to`.
    shape: Shape,
    /// The curves along it, those of the first shape first.
    along: Vec<Along>,
    /// The shapes it bounds.
    on: Vec<bool>,
    /// The shapes its left side, and its right, are inside.
    left: Vec<bool>,
    right: Vec<bool>,
    /// A circle it lies in, for passing it over quickly.
    middle: DVec2,
    reach: f64,
    /// Where along it (as a share) it is clear of the others.
    clear: f64,
}

impl Edge {
    fn at(&self, f: f64) -> DVec2 {
        self.shape.point_at(end_of(&self.shape) * f)
    }

    /// The direction it runs in a share `f` of the way along.
    fn heading(&self, f: f64) -> DVec2 {
        (self.at(f + 1e-4) - self.at(f - 1e-4)).normalize_or_zero()
    }
}

/// The shapes' curves as edges between vertices.
struct Plan {
    points: Vec<DVec2>,
    edges: Vec<Edge>,
    snap: f64,
}

/// An edge run one way (true: against its direction).
type Half = (usize, bool);

impl Input {
    fn new(shapes: &[Vec<Shape>]) -> Result<Self, Refusal> {
        let mut curves = Vec::new();
        let mut of = Vec::new();
        for (k, shape) in shapes.iter().enumerate() {
            for (i, c) in shape.iter().enumerate() {
                let b = c.bounds();
                if !b.min.is_finite() || !b.max.is_finite() {
                    return Err(Refusal::Unclear);
                }
                if matches!(c, Shape::Point(_)) {
                    return Err(Refusal::Open(k));
                }
                curves.push(*c);
                of.push((k, i));
            }
            if shape.is_empty() {
                return Err(Refusal::Open(k));
            }
        }
        let scale = curves
            .iter()
            .map(|c| {
                let b = c.bounds();
                b.min.abs().max(b.max.abs()).max_element()
            })
            .fold(0.0, f64::max);
        Ok(Self {
            snap: RegionTolerance::for_curves(&curves).snap,
            scale: tolerance::scale(scale),
            curves,
            of,
            shapes: shapes.len(),
        })
    }

    /// The snap that takes sides of two shapes as one that a file's rounding put apart, if
    /// there are any: left as they are, they make a strip as thin as that rounding.
    fn rounded_apart(&self, shapes: &[Vec<Shape>]) -> Option<f64> {
        let size = shapes
            .iter()
            .map(|s| {
                let b = s.iter().fold(Bounds::EMPTY, |b, c| b.union(c.bounds()));
                (b.max - b.min).max_element()
            })
            .fold(f64::INFINITY, f64::min);
        let wide = ROUNDED.min(ROUNDED_SHARE * size);
        if wide <= self.snap {
            return None;
        }
        // How far off a curve a point is, if within `wide`.
        let near = |shape: &Shape, p: DVec2| {
            let b = shape.bounds();
            let (from, to) = (b.min - DVec2::splat(wide), b.max + DVec2::splat(wide));
            if p.cmplt(from).any() || p.cmpgt(to).any() {
                return None;
            }
            Some(distance(shape, p)).filter(|far| *far <= wide)
        };
        // (An end of one that all but lies on the other.)
        let end_off = |a: &Shape, b: &Shape| {
            !a.is_closed()
                && [0.0, end_of(a)]
                    .iter()
                    .any(|t| near(b, a.point_at(*t)).is_some_and(|far| far > self.snap))
        };
        let apart = |a: &Shape, b: &Shape| match (a, b) {
            (Shape::Line { .. }, Shape::Line { .. }) => {
                lines_along(a, b, wide) && !lines_along(a, b, self.snap)
            }
            (
                Shape::Circle { center, radius } | Shape::Arc { center, radius, .. },
                Shape::Circle {
                    center: c,
                    radius: r,
                }
                | Shape::Arc {
                    center: c,
                    radius: r,
                    ..
                },
            ) => {
                let off = center.distance(*c).max((radius - r).abs());
                off <= wide && off > self.snap
            }
            _ if is_free(a) && is_free(b) => {
                let off = |a: &Shape, b: &Shape| {
                    let mut most = 0.0f64;
                    for f in [0.5, 0.25, 0.75] {
                        match near(b, a.point_at(end_of(a) * f)) {
                            Some(far) => most = most.max(far),
                            None => return false,
                        }
                    }
                    most > self.snap
                };
                off(a, b) || off(b, a)
            }
            _ => false,
        };
        let close = |a: &Shape, b: &Shape| apart(a, b) || end_off(a, b) || end_off(b, a);
        let boxes = crate::BoxIndex::new(self.curves.iter().map(Shape::bounds));
        let found = self.curves.iter().enumerate().any(|(i, a)| {
            let b = a.bounds();
            let near = Bounds {
                min: b.min - DVec2::splat(wide),
                max: b.max + DVec2::splat(wide),
            };
            boxes
                .near(&near)
                .into_iter()
                .any(|j| j > i && self.of[i].0 != self.of[j].0 && close(a, &self.curves[j]))
        });
        found.then_some(wide)
    }

    fn combine(&self, op: Op, snap: f64) -> Result<Combined, Refusal> {
        let plan = self.plan(snap)?;
        let sides = || plan.edges.iter().flat_map(|e| [&e.left, &e.right]);
        let count = |m: &[bool]| m.iter().filter(|x| **x).count();
        let overlap = sides().any(|m| count(m) > 1);
        let meets = match op {
            Op::Add => overlap || plan.edges.iter().any(|e| count(&e.on) > 1),
            Op::Subtract => sides().any(|m| m[0] && count(m) > 1),
            Op::Intersect | Op::Divide => overlap,
        };
        if !meets {
            return Err(Refusal::Apart);
        }
        // What is kept: the sides inside these shapes, together or (divided) each on its own.
        let mut areas = Vec::new();
        let mut points = plan.points.clone();
        let mut keep = |kept: &dyn Fn(&[bool]) -> bool| {
            self.areas(&plan, &plan.outline(kept), &mut points, &mut areas)
        };
        match op {
            Op::Add => keep(&|m| count(m) > 0)?,
            Op::Subtract => keep(&|m| m[0] && count(m) == 1)?,
            Op::Intersect => keep(&|m| m.iter().all(|x| *x))?,
            Op::Divide => {
                for part in plan.parts() {
                    self.areas(&plan, &part, &mut points, &mut areas)?;
                }
            }
        }
        if areas.is_empty() {
            return Err(Refusal::Empty);
        }
        Ok(Combined { points, areas })
    }

    /// Cut the curves where they meet, and find what lies on each side of each edge.
    fn plan(&self, snap: f64) -> Result<Plan, Refusal> {
        let mut plan = self.split(snap);
        // Every shape's edges close: each vertex has an even number of its ends.
        let mut ends = vec![0usize; plan.points.len() * self.shapes];
        for e in &plan.edges {
            for k in (0..self.shapes).filter(|&k| e.on[k]) {
                ends[e.from * self.shapes + k] += 1;
                ends[e.to * self.shapes + k] += 1;
            }
        }
        if let Some(i) = ends.iter().position(|n| n % 2 == 1) {
            return Err(Refusal::Open(i % self.shapes));
        }
        let sides: Vec<(f64, Vec<bool>)> = (0..plan.edges.len())
            .map(|i| plan.left_of(i, self.shapes))
            .collect();
        for (e, (clear, left)) in plan.edges.iter_mut().zip(sides) {
            e.clear = clear;
            e.right = left.iter().zip(&e.on).map(|(l, on)| l ^ on).collect();
            e.left = left;
        }
        Ok(plan)
    }

    /// Where each curve is cut: its parameter and the point, and how good the point is (a
    /// curve's own end, by its shape, before a crossing worked out).
    fn cuts(&self, snap: f64) -> Vec<Vec<(f64, DVec2, usize)>> {
        let n = self.curves.len();
        let mut cuts: Vec<Vec<(f64, DVec2, usize)>> = vec![Vec::new(); n];
        let ends = |c: usize| -> Option<[(f64, DVec2); 2]> {
            let s = &self.curves[c];
            let end = end_of(s);
            (!s.is_closed()).then(|| [(0.0, s.point_at(0.0)), (end, s.point_at(end))])
        };
        for (c, cuts) in cuts.iter_mut().enumerate() {
            for (t, p) in ends(c).into_iter().flatten() {
                cuts.push((t, p, self.of[c].0));
            }
            if let Shape::Bezier { p } = &self.curves[c]
                && let Some(ts) = self_crossing(p)
            {
                let at = self.curves[c].point_at(ts[0]);
                cuts.extend(ts.map(|t| (t, at, usize::MAX)));
            }
        }
        let bounds: Vec<Bounds> = self
            .curves
            .iter()
            .map(|c| {
                let b = c.bounds();
                Bounds {
                    min: b.min - DVec2::splat(snap),
                    max: b.max + DVec2::splat(snap),
                }
            })
            .collect();
        let joint = AT_JOINT * self.scale;
        let chords: Vec<OnceCell<Chords>> = (0..n).map(|_| OnceCell::new()).collect();
        for i in 0..n {
            for j in i + 1..n {
                let (a, b) = (&self.curves[i], &self.curves[j]);
                if !bounds[i].intersects(&bounds[j]) || same_shape(a, b) || lines_along(a, b, snap)
                {
                    continue;
                }
                let free = is_free(a) || is_free(b);
                let mut hits: Vec<(DVec2, [f64; 2])> =
                    intersect(a, b).into_iter().map(|h| (h.at, h.t)).collect();
                if free {
                    // (Two of one outline, end to end, meet where they join.)
                    let joined = self.of[i].0 == self.of[j].0
                        && ends(i).into_iter().flatten().any(|(_, p)| {
                            ends(j)
                                .into_iter()
                                .flatten()
                                .any(|(_, q)| p.distance(q) <= snap)
                        });
                    if hits.is_empty() || !joined {
                        // (The sides of a line or a circle are told at once.)
                        let swap = !is_free(a);
                        let (x, y) = if swap { (j, i) } else { (i, j) };
                        let [of_x, of_y] =
                            [x, y].map(|c| chords[c].get_or_init(|| Chords::new(&self.curves[c])));
                        let near = of_x.near(of_y, snap, !hits.is_empty());
                        let (x, y) = (&self.curves[x], &self.curves[y]);
                        hits.extend(
                            meetings(x, y, &near, snap)
                                .into_iter()
                                .map(|[t, u]| (x.point_at(t), if swap { [u, t] } else { [t, u] })),
                        );
                    }
                    // (An end on the other curve is one of them: a touch beside it is it.)
                    if !hits.is_empty() && self.of[i].0 != self.of[j].0 {
                        for (k, (c, d)) in [(i, j), (j, i)].into_iter().enumerate() {
                            let other = &self.curves[d];
                            for (e, p) in ends(c).into_iter().flatten() {
                                if bounds[d].contains(&Bounds::from_point(p))
                                    && distance(other, p) <= snap
                                {
                                    let u = param_beside(other, p);
                                    hits.push((p, if k == 0 { [e, u] } else { [u, e] }));
                                }
                            }
                        }
                    }
                    // (Closer than this, the stretches between them would be one edge.)
                    hits = one_touch(a, b, hits, 2.0 * snap);
                }
                for (found, mut t) in hits {
                    let mut at = found;
                    if free {
                        let near = |c: usize, reach: f64| {
                            ends(c)
                                .into_iter()
                                .flatten()
                                .find(|(_, p)| p.distance(found) <= reach)
                        };
                        if self.of[i].0 == self.of[j].0
                            && let (Some((_, p)), Some((_, q))) = (near(i, joint), near(j, joint))
                            && p.distance(q) <= snap
                        {
                            continue;
                        }
                        let at_end = [i, j].map(|c| near(c, NUMERIC_END * snap));
                        if let Some((_, p)) = at_end[1].or(at_end[0]) {
                            at = p;
                            // (The other curve is cut where that end is, not where the
                            // search stopped: the bit between would be a loop at one point.)
                            for (k, c) in [i, j].into_iter().enumerate() {
                                t[k] = at_end[k]
                                    .map_or_else(|| param_at(&self.curves[c], p), |(e, _)| e);
                            }
                        }
                    }
                    cuts[i].push((t[0], at, usize::MAX));
                    cuts[j].push((t[1], at, usize::MAX));
                }
            }
        }
        for (c, cuts) in cuts.iter_mut().enumerate() {
            if cuts.is_empty() {
                cuts.push((0.0, self.curves[c].point_at(0.0), usize::MAX));
            }
        }
        cuts
    }

    fn split(&self, snap: f64) -> Plan {
        let cuts = self.cuts(snap);
        let flat: Vec<(DVec2, usize)> = cuts.iter().flatten().map(|(_, p, r)| (*p, *r)).collect();
        let (points, vertex) = snap_points(&flat, snap);
        let mut next = 0;
        let mut edges: Vec<Edge> = Vec::new();
        let mut between: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for (c, cuts) in cuts.iter().enumerate() {
            let shape = &self.curves[c];
            let end = end_of(shape);
            let mut stops: Vec<(f64, usize)> = cuts
                .iter()
                .zip(&vertex[next..])
                .map(|((t, ..), v)| (*t, *v))
                .collect();
            next += cuts.len();
            // It also passes through every vertex within the snap of it: curves lying along
            // each other so share their vertices, and the stretch between them.
            let b = shape.bounds();
            for (v, p) in points.iter().enumerate() {
                if p.x < b.min.x - snap
                    || p.y < b.min.y - snap
                    || p.x > b.max.x + snap
                    || p.y > b.max.y + snap
                    || stops.iter().any(|(_, s)| *s == v)
                    || distance(shape, *p) > snap
                {
                    continue;
                }
                stops.push((param_at(shape, *p), v));
            }
            stops.sort_by(|x, y| x.0.total_cmp(&y.0));
            // (A stretch that comes back to its vertex is a loop, or nothing.)
            let nothing = |t0: f64, t1: f64, v: usize| {
                [0.25, 0.5, 0.75]
                    .iter()
                    .all(|f| shape.point_at(t0 + (t1 - t0) * f).distance(points[v]) <= 4.0 * snap)
            };
            let mut kept: Vec<(f64, usize)> = Vec::with_capacity(stops.len());
            for (t, v) in stops {
                match kept.last_mut() {
                    Some(last) if last.1 == v && nothing(last.0, t, v) => {
                        // (The curve's own end over a cut beside it.)
                        if t == end {
                            last.0 = t;
                        }
                    }
                    _ => kept.push((t, v)),
                }
            }
            if shape.is_closed() {
                if let [first, .., last] = kept[..]
                    && first.1 == last.1
                    && nothing(last.0, first.0 + TAU, last.1)
                {
                    kept.pop();
                }
                let (t, v) = kept[0];
                kept.push((t + TAU, v));
            }
            for w in kept.windows(2) {
                let ([(t0, from), (t1, to)], piece) = ([w[0], w[1]], part(shape, w[0].0, w[1].0));
                let mut along = Along {
                    curve: c,
                    t0,
                    t1,
                    flip: false,
                };
                let same = between.entry((from.min(to), from.max(to))).or_default();
                let mid = |s: &Shape, f: f64| s.point_at(end_of(s) * f);
                // (Each along the other: a stretch hardly longer than the snap is near
                // anything its ends are.)
                let runs_along = |a: &Shape, b: &Shape| {
                    [0.25, 0.5, 0.75]
                        .iter()
                        .all(|f| distance(b, mid(a, *f)) <= 2.0 * snap)
                };
                let lies_on = same.iter().copied().find(|&e| {
                    let e = &edges[e].shape;
                    runs_along(&piece, e) && runs_along(e, &piece)
                });
                if let Some(e) = lies_on {
                    let e = &mut edges[e];
                    along.flip = if from == to {
                        let p = mid(&piece, 0.125);
                        p.distance(e.at(0.125)) > p.distance(e.at(0.875))
                    } else {
                        from != e.from
                    };
                    e.along.push(along);
                    e.on[self.of[c].0] ^= true;
                    continue;
                }
                same.push(edges.len());
                let mut on = vec![false; self.shapes];
                on[self.of[c].0] = true;
                let b = piece.bounds();
                edges.push(Edge {
                    from,
                    to,
                    shape: piece,
                    along: vec![along],
                    on,
                    left: Vec::new(),
                    right: Vec::new(),
                    middle: b.center(),
                    reach: (b.max - b.min).length() / 2.0 + 4.0 * snap,
                    clear: PLACES[0],
                });
            }
        }
        Plan {
            points,
            edges,
            snap,
        }
    }

    /// The areas `halves` bound, onto `out` (`points` takes the points curves are parted at).
    fn areas(
        &self,
        plan: &Plan,
        halves: &[Half],
        points: &mut Vec<DVec2>,
        out: &mut Vec<Area>,
    ) -> Result<(), Refusal> {
        // (Its halves and the area each loop encloses: negative round a hole.)
        let mut outers: Vec<(Vec<Half>, f64)> = Vec::new();
        let mut holes: Vec<(Vec<Half>, f64)> = Vec::new();
        for lp in plan.loops(halves).ok_or(Refusal::Unclear)? {
            let (area, length) = plan.measure(&lp);
            if is_sliver(area.abs(), length, plan.snap) {
                continue;
            }
            if area > 0.0 {
                outers.push((lp, area));
            } else {
                holes.push((lp, -area));
            }
        }
        let mut of: Vec<Vec<usize>> = vec![Vec::new(); outers.len()];
        for (h, (lp, _)) in holes.iter().enumerate() {
            let e = &plan.edges[lp[0].0];
            let (at, way) = (e.at(e.clear), e.heading(e.clear).perp());
            let host = (0..outers.len())
                .filter(|&i| {
                    let own = outers[i].0.iter().map(|x| x.0);
                    plan.crossings(at, way, None, own).0.len() % 2 == 1
                })
                .min_by(|&i, &j| outers[i].1.total_cmp(&outers[j].1));
            of[host.ok_or(Refusal::Unclear)?].push(h);
        }
        for ((outer, area), inner) in outers.iter().zip(of) {
            let all: Vec<usize> = std::iter::once(outer)
                .chain(inner.iter().map(|&h| &holes[h].0))
                .flatten()
                .map(|x| x.0)
                .collect();
            let left = area - inner.iter().map(|&h| holes[h].1).sum::<f64>();
            let mut ring = |lp: &Vec<Half>, area: f64| Ring {
                pieces: self.pieces(plan, lp, points),
                area,
            };
            out.push(Area {
                outer: ring(outer, *area),
                holes: inner
                    .iter()
                    .map(|&h| ring(&holes[h].0, holes[h].1))
                    .collect(),
                area: left,
                inside: plan.inner_point(outer, &all),
            });
        }
        Ok(())
    }

    /// A loop's edges as the curves they are pieces of, put back together.
    fn pieces(&self, plan: &Plan, lp: &[Half], points: &mut Vec<DVec2>) -> Vec<Piece> {
        let mut runs: Vec<Run> = Vec::with_capacity(lp.len());
        for &half in lp {
            let run = Run::of(plan, half);
            match runs.last().and_then(|last| self.join(plan, last, &run)) {
                Some(joined) => {
                    runs.pop();
                    runs.push(joined);
                }
                None => runs.push(run),
            }
        }
        while let [first, .., last] = &runs[..]
            && let Some(joined) = self.join(plan, last, first)
        {
            runs[0] = joined;
            runs.pop();
        }
        let mut out = Vec::with_capacity(runs.len());
        for run in runs {
            let piece = self.piece(plan, &run);
            if piece.from != piece.to || piece.whole || piece.shape.is_closed() {
                out.push(piece);
                continue;
            }
            // A piece that comes back to where it starts (a pen curve's own loop) can't be
            // one curve with two ends: it is two.
            let end = end_of(&piece.shape);
            let half = [(0.0, end / 2.0), (end / 2.0, end)].map(|(a, b)| part(&piece.shape, a, b));
            points.push(half[1].point_at(0.0));
            let middle = points.len() - 1;
            let (first, second) = if piece.reversed {
                (half[1], half[0])
            } else {
                (half[0], half[1])
            };
            out.push(Piece {
                shape: first,
                to: middle,
                ..piece
            });
            out.push(Piece {
                shape: second,
                from: middle,
                ..piece
            });
        }
        out
    }

    /// Two runs, one after the other, as one: pieces of one curve, or of one line or circle
    /// where no shape had a corner between them.
    fn join(&self, plan: &Plan, a: &Run, b: &Run) -> Option<Run> {
        let mut along = Vec::new();
        for x in &a.along {
            for y in b
                .along
                .iter()
                .filter(|y| (y.curve, y.flip) == (x.curve, x.flip))
            {
                let turn = if x.flip { x.t0 - y.t1 } else { x.t1 - y.t0 };
                let round =
                    self.curves[x.curve].is_closed() && (turn.abs() - TAU).abs() <= SAME_PARAM;
                if turn.abs() <= SAME_PARAM * end_of(&self.curves[x.curve]) || round {
                    along.push(if x.flip {
                        Along {
                            t0: y.t0 + turn,
                            ..*x
                        }
                    } else {
                        Along {
                            t1: y.t1 + turn,
                            ..*x
                        }
                    });
                }
            }
        }
        let carrier = match (a.carrier, b.carrier) {
            (Carrier::Line, Carrier::Line) => {
                let [p, q, r] = [a.from, a.to, b.to].map(|v| plan.points[v]);
                let d = r - p;
                let straight =
                    (q - p).perp_dot(d).abs() <= plan.snap * d.length() && (q - p).dot(r - q) > 0.0;
                (straight || !along.is_empty()).then_some(Carrier::Line)
            }
            (
                Carrier::Round {
                    center,
                    radius,
                    start,
                    sweep,
                },
                Carrier::Round {
                    center: c,
                    radius: r,
                    start: s,
                    sweep: w,
                },
            ) => {
                let same = center.distance(c) <= plan.snap
                    && (radius - r).abs() <= plan.snap
                    && sweep * w > 0.0
                    && (sweep + w).abs() <= TAU + SAME_PARAM;
                // (Of the curve along both; an edge that two run along is as the first of
                // them, which needn't be this one. Else of the longer.)
                along.first().map_or_else(
                    || {
                        let (center, radius, start) = if sweep.abs() >= w.abs() {
                            (center, radius, start)
                        } else {
                            (c, r, s - sweep)
                        };
                        same.then_some(Carrier::Round {
                            center,
                            radius,
                            start,
                            sweep: sweep + w,
                        })
                    },
                    |x| Carrier::round(&part(&self.curves[x.curve], x.t0, x.t1), x.flip),
                )
            }
            (Carrier::Free, Carrier::Free) => (!along.is_empty()).then_some(Carrier::Free),
            _ => None,
        }?;
        // (Two sides of one shape that run on into each other stay two: that corner was
        // drawn.)
        let shape_of = |c: &usize| self.of[*c].0;
        if along.is_empty()
            && a.last
                .iter()
                .any(|x| b.first.iter().any(|y| shape_of(x) == shape_of(y)))
        {
            return None;
        }
        Some(Run {
            from: a.from,
            to: b.to,
            along,
            first: a.first.clone(),
            last: b.last.clone(),
            carrier,
        })
    }

    fn piece(&self, plan: &Plan, run: &Run) -> Piece {
        let operand = run
            .first
            .iter()
            .chain(&run.last)
            .map(|c| self.of[*c].0)
            .min()
            .unwrap_or(0);
        let mut piece = Piece {
            shape: Shape::Line {
                a: plan.points[run.from],
                b: plan.points[run.to],
            },
            from: run.from,
            to: run.to,
            reversed: false,
            source: None,
            whole: false,
            operand,
        };
        if let Some(x) = run.along.first() {
            let shape = &self.curves[x.curve];
            piece.whole = if shape.is_closed() {
                x.t1 - x.t0 >= TAU - SAME_PARAM
            } else {
                x.t0 == 0.0 && x.t1 == end_of(shape)
            };
            piece.shape = if piece.whole {
                *shape
            } else {
                part(shape, x.t0, x.t1)
            };
            piece.reversed = x.flip;
            piece.source = Some(self.of[x.curve]);
        } else if let Carrier::Round {
            center,
            radius,
            start,
            sweep,
        } = run.carrier
        {
            piece.reversed = sweep < 0.0;
            piece.shape = if run.from == run.to {
                Shape::Circle { center, radius }
            } else {
                Shape::Arc {
                    center,
                    radius,
                    start: if sweep < 0.0 { start + sweep } else { start },
                    sweep: sweep.abs(),
                }
            };
        }
        piece
    }
}

/// What a run lies on, run the way the ring does.
#[derive(Clone, Copy, Debug)]
enum Carrier {
    Line,
    Round {
        center: DVec2,
        radius: f64,
        start: f64,
        sweep: f64,
    },
    /// An ellipse or a Bézier: known by the curves along it alone.
    Free,
}

impl Carrier {
    /// Of an arc, run against its direction if `back`.
    fn round(shape: &Shape, back: bool) -> Option<Self> {
        let Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } = *shape
        else {
            return None;
        };
        Some(Self::Round {
            center,
            radius,
            start: if back { start + sweep } else { start },
            sweep: if back { -sweep } else { sweep },
        })
    }
}

/// Edges one after another round a ring that are one curve.
struct Run {
    from: usize,
    to: usize,
    /// The curves along all of it (`flip`: run against their own direction).
    along: Vec<Along>,
    /// The curves along its first edge and its last.
    first: Vec<usize>,
    last: Vec<usize>,
    carrier: Carrier,
}

impl Run {
    fn of(plan: &Plan, (i, back): Half) -> Self {
        let e = &plan.edges[i];
        let curves: Vec<usize> = e.along.iter().map(|x| x.curve).collect();
        let (from, to) = plan.ends((i, back));
        Self {
            from,
            to,
            along: e
                .along
                .iter()
                .map(|x| Along {
                    flip: x.flip ^ back,
                    ..*x
                })
                .collect(),
            first: curves.clone(),
            last: curves,
            carrier: match e.shape {
                Shape::Line { .. } => Carrier::Line,
                _ => Carrier::round(&e.shape, back).unwrap_or(Carrier::Free),
            },
        }
    }
}

impl Plan {
    /// The vertices an edge run one way goes from and to.
    fn ends(&self, (i, back): Half) -> (usize, usize) {
        let e = &self.edges[i];
        if back { (e.to, e.from) } else { (e.from, e.to) }
    }

    /// The edges with what is kept on one side only, run with it on their left.
    fn outline(&self, kept: &dyn Fn(&[bool]) -> bool) -> Vec<Half> {
        self.edges
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match (kept(&e.left), kept(&e.right)) {
                (true, false) => Some((i, false)),
                (false, true) => Some((i, true)),
                _ => None,
            })
            .collect()
    }

    /// The outline of what is inside each set of shapes that anything is inside, all in one
    /// pass over the edges: each bounds the part on either side of it.
    fn parts(&self) -> Vec<Vec<Half>> {
        let mut of: HashMap<&[bool], usize> = HashMap::new();
        let mut out: Vec<Vec<Half>> = Vec::new();
        for (i, e) in self.edges.iter().enumerate() {
            if e.left == e.right {
                continue;
            }
            for (side, back) in [(&e.left, false), (&e.right, true)] {
                if side.contains(&true) {
                    let part = *of.entry(side).or_insert_with(|| {
                        out.push(Vec::new());
                        out.len() - 1
                    });
                    out[part].push((i, back));
                }
            }
        }
        out
    }

    /// Which shapes the left of edge `i` is inside, and where along it that was told: where
    /// no other edge is too near to say which side of it that is (two that touch, or nearly
    /// curve the same).
    fn left_of(&self, i: usize, shapes: usize) -> (f64, Vec<bool>) {
        let e = &self.edges[i];
        let mut best = (f64::NEG_INFINITY, PLACES[0], Vec::new());
        for f in PLACES {
            let all = 0..self.edges.len();
            let (crossed, clear) = self.crossings(e.at(f), e.heading(f).perp(), Some(i), all);
            if clear > best.0 {
                best = (clear, f, crossed);
            }
            if clear >= CLEAR * self.snap {
                break;
            }
        }
        let mut inside = vec![false; shapes];
        for (_, e) in best.2 {
            for (x, on) in inside.iter_mut().zip(&self.edges[e].on) {
                *x ^= on;
            }
        }
        (best.1, inside)
    }

    /// Where a ray from `at` in direction `way` crosses the edges `among`: how far along,
    /// and which edge. `own` is the edge `at` is on: the ray's start there isn't a crossing.
    /// Also how far the nearest of them is from `at`, behind it too.
    ///
    /// Each edge is taken in stretches that rise or fall across the ray; one crosses it when
    /// its ends are on different sides, a side being told by the vertex itself at an edge's
    /// end, the same for every edge there. So a ray through a corner crosses it once or not
    /// at all, and the count is never off by one.
    fn crossings(
        &self,
        at: DVec2,
        way: DVec2,
        own: Option<usize>,
        among: impl Iterator<Item = usize>,
    ) -> (Vec<(f64, usize)>, f64) {
        let up = way.perp();
        let mut nearest = f64::INFINITY;
        let mut out = Vec::new();
        let mut of_own: Vec<f64> = Vec::new();
        for i in among {
            let e = &self.edges[i];
            let m = e.middle - at;
            if m.dot(up).abs() > e.reach || m.dot(way) < -e.reach {
                continue;
            }
            let height = |p: DVec2| (p - at).dot(up);
            let end = end_of(&e.shape);
            let mut from = (0.0, height(self.points[e.from]));
            let turns = turns(&e.shape, up);
            let stops = turns
                .into_iter()
                .map(|t| (t, height(e.shape.point_at(t))))
                .chain([(end, height(self.points[e.to]))]);
            for to in stops {
                let (above, below) = (from.1 >= 0.0, to.1 >= 0.0);
                if above != below {
                    let far = if let Shape::Line { .. } = e.shape {
                        let f = from.1 / (from.1 - to.1);
                        let (a, b) = (self.points[e.from], self.points[e.to]);
                        (a - at).dot(way) * (1.0 - f) + (b - at).dot(way) * f
                    } else {
                        let (mut lo, mut hi) = (from.0, to.0);
                        for _ in 0..60 {
                            let t = (lo + hi) / 2.0;
                            if (height(e.shape.point_at(t)) >= 0.0) == above {
                                lo = t;
                            } else {
                                hi = t;
                            }
                        }
                        (e.shape.point_at((lo + hi) / 2.0) - at).dot(way)
                    };
                    if own == Some(i) {
                        of_own.push(far);
                    } else {
                        nearest = nearest.min(far.abs());
                        if far > 0.0 {
                            out.push((far, i));
                        }
                    }
                }
                from = to;
            }
        }
        if let Some(i) = own {
            of_own.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
            nearest = of_own.get(1).map_or(nearest, |f| nearest.min(f.abs()));
            out.extend(
                of_own
                    .into_iter()
                    .skip(1)
                    .filter(|f| *f > 0.0)
                    .map(|f| (f, i)),
            );
        }
        (out, nearest)
    }

    /// Follow `halves` (each with what is kept on its left) round into loops that meet
    /// themselves nowhere. None if they don't close.
    fn loops(&self, halves: &[Half]) -> Option<Vec<Vec<Half>>> {
        // At each vertex, the halves that leave it (true) and that end there.
        // (Only those they run between: dividing asks this of every part.)
        let mut at: HashMap<usize, Vec<(usize, bool)>> = HashMap::new();
        for (k, &h) in halves.iter().enumerate() {
            let (from, to) = self.ends(h);
            at.entry(from).or_default().push((k, true));
            at.entry(to).or_default().push((k, false));
        }
        for (v, list) in &mut at {
            if list.len() > 2 {
                self.round(*v, halves, list);
            }
        }
        let mut used = vec![false; halves.len()];
        let mut out = Vec::new();
        for start in 0..halves.len() {
            if used[start] {
                continue;
            }
            let mut walk: Vec<usize> = Vec::new();
            let mut k = start;
            loop {
                if std::mem::replace(&mut used[k], true) {
                    return None;
                }
                walk.push(k);
                // The next edge clockwise from the one arrived by: what is kept lies
                // between them.
                let list = &at[&self.ends(halves[k]).1];
                let i = list.iter().position(|x| *x == (k, false))?;
                let (next, leaves) = list[(i + list.len() - 1) % list.len()];
                if !leaves {
                    return None;
                }
                k = next;
                if k == start {
                    break;
                }
            }
            // Parted where it comes back to a vertex.
            let mut open: Vec<Half> = Vec::new();
            for k in walk {
                open.push(halves[k]);
                let to = self.ends(halves[k]).1;
                if let Some(i) = open.iter().position(|h| self.ends(*h).0 == to) {
                    out.push(open.split_off(i));
                }
            }
            if !open.is_empty() {
                return None;
            }
        }
        Some(out)
    }

    /// Put the edges at vertex `v` in counter-clockwise order: the order they cross a circle
    /// round it in, one small enough that each of them reaches it. (Edges meet nowhere but at
    /// vertices, so that is their order at the vertex too, even where they touch.)
    fn round(&self, v: usize, halves: &[Half], list: &mut [(usize, bool)]) {
        let at = self.points[v];
        // An edge from its end here: the point a share of the way along it.
        let along = |&(k, leaves): &(usize, bool), f: f64| {
            let (i, back) = halves[k];
            self.edges[i].at(if leaves == back { 1.0 - f } else { f })
        };
        const STEPS: usize = 64;
        let share = |s: usize| s as f64 / STEPS as f64;
        let reach = |x: &(usize, bool)| {
            (1..=STEPS)
                .map(|s| along(x, share(s)).distance(at))
                .fold(0.0, f64::max)
        };
        let angle = |x: &(usize, bool), radius: f64| {
            let past = |f: f64| along(x, f).distance(at) >= radius;
            let s = (1..=STEPS).find(|s| past(share(*s))).unwrap_or(STEPS);
            let (mut lo, mut hi) = (share(s - 1), share(s));
            for _ in 0..50 {
                let f = (lo + hi) / 2.0;
                if past(f) {
                    hi = f;
                } else {
                    lo = f;
                }
            }
            let d = along(x, hi) - at;
            d.y.atan2(d.x)
        };
        let reaches: HashMap<(usize, bool), f64> = list.iter().map(|x| (*x, reach(x))).collect();
        let least = reaches.values().copied().fold(f64::INFINITY, f64::min) / 2.0;
        let mut angles: Vec<(f64, (usize, bool))> =
            list.iter().map(|x| (angle(x, least), *x)).collect();
        angles.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Two that all but touch there (a tangent, beside an edge much shorter than either)
        // are told apart as far out as both of them go.
        for _ in 0..angles.len() {
            for i in 1..angles.len() {
                let (a, b) = (angles[i - 1], angles[i]);
                if b.0 - a.0 > tolerance::ANGLE {
                    continue;
                }
                let radius = reaches[&a.1].min(reaches[&b.1]) / 2.0;
                let turn = (angle(&b.1, radius) - angle(&a.1, radius) + PI).rem_euclid(TAU) - PI;
                if turn < 0.0 {
                    (angles[i - 1].1, angles[i].1) = (b.1, a.1);
                }
            }
        }
        for (x, (_, y)) in list.iter_mut().zip(angles) {
            *x = y;
        }
    }

    /// The area a loop encloses (negative clockwise), and about how long it is.
    fn measure(&self, lp: &[Half]) -> (f64, f64) {
        let Some(&first) = lp.first() else {
            return (0.0, 0.0);
        };
        // (From a point of its own, so nothing is lost far from the origin.)
        let o = self.points[self.ends(first).0];
        lp.iter().fold((0.0, 0.0), |(area, length), &h| {
            let (from, to) = self.ends(h);
            let chord = (self.points[from] - o).perp_dot(self.points[to] - o) / 2.0;
            let e = &self.edges[h.0];
            let bulge = bulge(&e.shape);
            let long = match e.shape {
                Shape::Ellipse { .. } | Shape::Bezier { .. } => (0..16)
                    .map(|k| {
                        let f = f64::from(k) / 16.0;
                        e.at(f).distance(e.at(f + 1.0 / 16.0))
                    })
                    .sum(),
                _ => e.shape.length(),
            };
            (
                area + chord + if h.1 { -bulge } else { bulge },
                length + long,
            )
        })
    }

    /// A point inside the area bounded by the edges `all`, whose outer loop is `outer`:
    /// halfway across it from a few places along its longest edges, whichever of those is
    /// farthest from any edge.
    fn inner_point(&self, outer: &[Half], all: &[usize]) -> DVec2 {
        const EDGES: usize = 8;
        let mut long = outer.to_vec();
        long.sort_by(|a, b| self.edges[b.0].reach.total_cmp(&self.edges[a.0].reach));
        let mut best = (f64::NEG_INFINITY, DVec2::ZERO);
        for &(i, back) in long.iter().take(EDGES) {
            let e = &self.edges[i];
            for f in [0.5, 0.2, 0.8] {
                let at = e.at(f);
                let left = e.heading(f).perp();
                let way = if back { -left } else { left };
                let across = self
                    .crossings(at, way, Some(i), all.iter().copied())
                    .0
                    .into_iter()
                    .map(|(far, _)| far)
                    .fold(f64::INFINITY, f64::min);
                if !across.is_finite() {
                    continue;
                }
                let p = at + way * across / 2.0;
                let clear = all
                    .iter()
                    .map(|&i| distance(&self.edges[i].shape, p))
                    .fold(f64::INFINITY, f64::min);
                if clear > best.0 {
                    best = (clear, p);
                }
            }
        }
        best.1
    }
}

/// Where along a curve its height in direction `up` turns, in order.
fn turns(shape: &Shape, up: DVec2) -> Vec<f64> {
    let end = end_of(shape);
    let mut out: Vec<f64> = match *shape {
        Shape::Line { .. } | Shape::Point(_) => return Vec::new(),
        Shape::Circle { .. } => {
            let a = up.y.atan2(up.x);
            vec![a.rem_euclid(TAU), (a + PI).rem_euclid(TAU)]
        }
        Shape::Arc { start, .. } => {
            let a = up.y.atan2(up.x) - start;
            vec![a.rem_euclid(TAU), (a + PI).rem_euclid(TAU)]
        }
        Shape::Ellipse {
            major,
            minor,
            start,
            ..
        } => {
            let side = major.perp().normalize_or_zero() * minor;
            let a = side.dot(up).atan2(major.dot(up)) - start;
            vec![a.rem_euclid(TAU), (a + PI).rem_euclid(TAU)]
        }
        Shape::Bezier { p } => {
            let d = [p[1] - p[0], p[2] - p[1], p[3] - p[2]].map(|v| v.dot(up));
            // d0(1-t)² + 2d1 t(1-t) + d2 t² = 0.
            let (a, b, c) = (d[0] - 2.0 * d[1] + d[2], d[1] - d[0], d[0]);
            let disc = b * b - a * c;
            if disc <= 0.0 {
                return Vec::new();
            }
            // (Without subtracting near equals.)
            let q = -(b + b.signum() * disc.sqrt());
            vec![q / a, c / q]
        }
    };
    out.retain(|t| *t > 0.0 && *t < end);
    out.sort_by(f64::total_cmp);
    out
}

/// Whether a loop encloses nothing but rounding: a strip no wider than the snap, or a long one
/// narrower than anything drawn (sides meant to lie together that a file rounded apart).
fn is_sliver(area: f64, length: f64, snap: f64) -> bool {
    /// As a share of the square of its length round: a square's is 1/16.
    const THIN: f64 = 1e-4;
    area <= snap * length || (area <= tolerance::TINY_MM * length && area <= THIN * length * length)
}

/// The area between a curve and its chord, positive to the chord's right (what it adds to a
/// counter-clockwise loop over its chord).
fn bulge(shape: &Shape) -> f64 {
    // x - sin x, without subtracting near equals.
    let past_sine = |x: f64| {
        if x.abs() < 0.05 {
            let x2 = x * x;
            x * x2 / 6.0 * (1.0 - x2 / 20.0 * (1.0 - x2 / 42.0))
        } else {
            x - x.sin()
        }
    };
    match *shape {
        Shape::Line { .. } | Shape::Point(_) => 0.0,
        Shape::Circle { radius, .. } => PI * radius * radius,
        Shape::Arc { radius, sweep, .. } => radius * radius * past_sine(sweep) / 2.0,
        Shape::Ellipse {
            major,
            minor,
            sweep,
            ..
        } => major.length() * minor * past_sine(sweep) / 2.0,
        Shape::Bezier { p } => {
            let [a, b, c] = [p[1] - p[0], p[2] - p[0], p[3] - p[0]];
            (3.0 * a.perp_dot(b) + 3.0 * a.perp_dot(c) + 6.0 * b.perp_dot(c)) / 20.0
        }
    }
}

/// Points within `snap` of each other (one after another) as one, where the best of them is
/// (the lowest number, then by position). Returns the points left, and each one's.
fn snap_points(points: &[(DVec2, usize)], snap: f64) -> (Vec<DVec2>, Vec<usize>) {
    let mut order: Vec<usize> = (0..points.len()).collect();
    let place = |i: usize| points[i].0;
    order.sort_by(|&a, &b| {
        let (p, q) = (place(a), place(b));
        p.x.total_cmp(&q.x).then(p.y.total_cmp(&q.y))
    });
    let mut sets = drift_core::polygon::UnionFind::new(points.len());
    for (k, &i) in order.iter().enumerate() {
        for &j in order[..k].iter().rev() {
            if place(i).x - place(j).x > snap {
                break;
            }
            if place(i).distance(place(j)) <= snap {
                sets.join(i, j);
            }
        }
    }
    let mut best: HashMap<usize, usize> = HashMap::new();
    for &i in &order {
        let b = best.entry(sets.find(i)).or_insert(i);
        if points[i].1 < points[*b].1 {
            *b = i;
        }
    }
    let mut id: HashMap<usize, usize> = HashMap::new();
    let mut out = Vec::new();
    let vertex = (0..points.len())
        .map(|i| {
            let root = sets.find(i);
            *id.entry(root).or_insert_with(|| {
                out.push(place(best[&root]));
                out.len() - 1
            })
        })
        .collect();
    (out, vertex)
}

#[cfg(test)]
mod tests;
