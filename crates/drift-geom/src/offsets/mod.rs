//! Offsetting a chain of curves: the chain through a curve, the offset pieces of every
//! curve kind with their corners rejoined (lines and arcs meet where they cross, fitted
//! curves are bridged across a corner that opens), and which side of the chain a point is
//! on. `Editor::offset` turns the pieces into entities; the record and its regeneration
//! (#247) build on the same pieces.

use std::collections::BTreeSet;
use std::f64::consts::TAU;

use drift_core::{DVec2, Document, EntityId, EntityKind, Shape, Side, tolerance};

use crate::intersect::{self, intersect_unbounded};
use crate::offset::{OffsetError, offset_curve};

#[cfg(test)]
mod detached_tests;
pub mod regen;
#[cfg(test)]
#[allow(
    clippy::unreachable,
    reason = "a test fails loudly on a shape it didn't expect"
)]
mod tests;
pub use regen::{Report, rechain, regenerate, regenerate_some};

/// A step along a curve's parameter, to tell which way it runs at a point.
const PARAM_STEP: f64 = 1e-6;

/// How closely fitted curves follow a true offset, relative to the curve's size.
pub(crate) const OFFSET_FIT: f64 = 1e-4;

/// One curve of an offset, in travel order along the chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OffsetPiece {
    pub shape: Shape,
    /// Which curve of the chain it is the offset of.
    pub source: usize,
    /// Whether travel runs the way the shape is stored (arcs are stored counter-clockwise
    /// whichever way the chain passes through them).
    pub forward: bool,
    /// A straight bridge across a corner that opened up, rather than an offset of `source`.
    pub bridge: bool,
}

fn curve_shape(doc: &Document, id: EntityId) -> Option<Shape> {
    doc.get(id)
        .filter(|e| !e.kind.is_point())
        .and_then(|_| doc.shape(id))
}

fn tol_for(shape: &Shape) -> f64 {
    let b = shape.bounds();
    intersect::tolerance(b.min.abs().max(b.max.abs()).max_element())
}

/// How many joints of a chain are looked up by going through the drawing, each once. (Listing
/// it costs about five of them; a long chain would go through it for every curve it has.)
const FEW_JOINTS: usize = 8;

/// Each point and each curve that ends on it, in order.
fn curves_on_points(doc: &Document) -> Vec<(EntityId, EntityId)> {
    let mut on: Vec<(EntityId, EntityId)> = doc
        .iter()
        .filter_map(|(id, e)| Some((id, e.kind.ends()?)))
        .flat_map(|(id, ends)| ends.map(|p| (p, id)))
        .collect();
    on.sort_unstable();
    on.dedup();
    on
}

/// The connected chain of curves through `id` (lines, arcs, elliptical arcs and pen
/// curves joined end to end, stopping where more than two meet), in order, with each
/// curve's direction (true = as stored), and whether it closes.
pub fn chain_through(doc: &Document, id: EntityId) -> (Vec<(EntityId, bool)>, bool) {
    let ends = |c: EntityId| doc.get(c).and_then(|e| e.kind.ends()).map(|[a, b]| (a, b));
    let Some((a0, b0)) = ends(id) else {
        return (
            vec![(id, true)],
            matches!(
                doc.get(id).map(|e| e.kind),
                Some(EntityKind::Circle { .. } | EntityKind::Ellipse { .. })
            ),
        );
    };
    // The other curve at `point` (with its ends) when exactly two meet there.
    // (Walking back and then forward passes most joints twice.)
    let (mut met, mut on) = (Vec::<(EntityId, Vec<EntityId>)>::new(), None);
    let mut next_from = |point: EntityId, from: EntityId| {
        let known = met.iter().find(|(p, _)| *p == point);
        let users: Vec<EntityId> = if let Some((_, users)) = known {
            users.clone()
        } else if met.len() < FEW_JOINTS {
            let curves = doc.users_of(point);
            // (Not one whose centre or handle it is: that joins nothing.)
            let on_it = |u: &EntityId| ends(*u).is_some_and(|(a, b)| a == point || b == point);
            let users: Vec<EntityId> = curves.filter(on_it).collect();
            met.push((point, users.clone()));
            users
        } else {
            let on = on.get_or_insert_with(|| curves_on_points(doc));
            let first = on.partition_point(|(p, _)| *p < point);
            let its = on[first..].iter().take_while(|(p, _)| *p == point);
            its.map(|(_, c)| *c).collect()
        };
        if users.len() != 2 {
            return None;
        }
        let next = users.into_iter().find(|u| *u != from)?;
        Some((next, ends(next)?))
    };
    // Walk backwards from the start to find the chain's first curve.
    let mut first = (id, true);
    let mut first_ends = (a0, b0);
    let mut point = a0;
    let mut seen = BTreeSet::from([id]);
    while let Some((prev, (pa, pb))) = next_from(point, first.0) {
        if seen.contains(&prev) {
            break; // closed loop
        }
        seen.insert(prev);
        // `prev` ends at `point` when traversed forward.
        let forward = pb == point;
        first = (prev, forward);
        first_ends = (pa, pb);
        point = if forward { pa } else { pb };
    }
    // Walk forward from the first curve.
    let mut out = vec![first];
    let mut seen = BTreeSet::from([first.0]);
    let (fa, fb) = first_ends;
    let mut point = if first.1 { fb } else { fa };
    let mut last = first.0;
    let mut closed = false;
    while let Some((next, (na, nb))) = next_from(point, last) {
        if next == first.0 {
            closed = true;
            break;
        }
        if !seen.insert(next) {
            break;
        }
        let forward = na == point;
        out.push((next, forward));
        last = next;
        point = if forward { nb } else { na };
    }
    (out, closed)
}

/// Offset shapes for a chain at signed distance `d` (positive = left of the direction of
/// travel), in travel order, with corners rejoined. Circles and whole ellipses:
/// positive = outward. Ellipses and pen curves, whose offsets aren't curves of their own
/// kind, come out as runs of Béziers fitted to the true offset.
pub fn pieces(
    doc: &Document,
    chain: &[(EntityId, bool)],
    closed: bool,
    d: f64,
) -> Result<Vec<OffsetPiece>, OffsetError> {
    pieces_cut(doc, chain, closed, d, &BTreeSet::new())
}

/// [`pieces`], with the corners after the curves `cut` (places in the chain) cut straight
/// across wherever they open, though the pieces would meet.
pub(crate) fn pieces_cut(
    doc: &Document,
    chain: &[(EntityId, bool)],
    closed: bool,
    d: f64,
    cut: &BTreeSet<usize>,
) -> Result<Vec<OffsetPiece>, OffsetError> {
    let mut pieces: Vec<OffsetPiece> = Vec::new();
    for (source, &(id, forward)) in chain.iter().enumerate() {
        let shape = curve_shape(doc, id).ok_or(OffsetError::NotACurve)?;
        let exact = |shape| OffsetPiece {
            shape,
            source,
            forward,
            bridge: false,
        };
        // How closely fitted curves follow the true offset.
        let tol = OFFSET_FIT
            * shape
                .bounds()
                .size()
                .max_element()
                .max(d.abs())
                .max(tolerance::TINY_MM);
        let mut curves = |at: &dyn Fn(f64) -> DVec2,
                          span: f64,
                          d: f64,
                          start_with: usize|
         -> Result<(), OffsetError> {
            for p in offset_curve(at, span, d, tol, start_with)? {
                pieces.push(OffsetPiece {
                    shape: Shape::Bezier { p },
                    source,
                    // Fitted in travel order.
                    forward: true,
                    bridge: false,
                });
            }
            Ok(())
        };
        match shape {
            Shape::Line { a, b } => {
                let (p, q) = if forward { (a, b) } else { (b, a) };
                // Ends in one place give no direction to offset it from (NaN, or whatever
                // rounding left), as for a pen curve with no length.
                if tolerance::one_place(p.x, q.x) && tolerance::one_place(p.y, q.y) {
                    return Err(OffsetError::Degenerate);
                }
                let n = (q - p).perp().normalize() * d;
                pieces.push(exact(Shape::Line { a: p + n, b: q + n }));
            }
            Shape::Circle { center, radius } => {
                let r = radius + d;
                if r <= 0.0 {
                    return Err(OffsetError::LargerThanRadius);
                }
                pieces.push(exact(Shape::Circle { center, radius: r }));
            }
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                // Left of counter-clockwise travel is the centre.
                let r = if forward { radius - d } else { radius + d };
                if r <= 0.0 {
                    return Err(OffsetError::LargerThanRadius);
                }
                pieces.push(exact(Shape::Arc {
                    center,
                    radius: r,
                    start,
                    sweep,
                }));
            }
            Shape::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } => {
                let point = |a: f64| drift_core::shape::ellipse_point(center, major, minor, a);
                if sweep >= TAU {
                    // Counter-clockwise, outward being to the right.
                    curves(&|u| point(start + u), TAU, -d, 4)?;
                } else {
                    let quarters = (sweep / (TAU / 4.0)).ceil().max(1.0) as usize;
                    if forward {
                        curves(&|u| point(start + u), sweep, d, quarters)?;
                    } else {
                        curves(&|u| point(start + sweep - u), sweep, d, quarters)?;
                    }
                }
            }
            Shape::Bezier { p } => {
                if forward {
                    curves(&|u| drift_core::shape::bezier_point(&p, u), 1.0, d, 1)?;
                } else {
                    curves(&|u| drift_core::shape::bezier_point(&p, 1.0 - u), 1.0, d, 1)?;
                }
            }
            Shape::Point(_) => return Err(OffsetError::NotACurve),
        }
    }
    // Each line and arc as offset, before its ends move to meet its neighbours'.
    let mut untrimmed: Vec<Option<Shape>> = vec![None; chain.len()];
    for p in &pieces {
        if matches!(p.shape, Shape::Line { .. } | Shape::Arc { .. }) {
            untrimmed[p.source] = Some(p.shape);
        }
    }
    // Rejoin the offsets of neighbouring curves at their corners (pieces fitted to one
    // curve already run on from each other).
    let mut k = 0;
    while k < pieces.len() {
        let n = pieces.len();
        let j = if k + 1 < n {
            k + 1
        } else if closed && n > 1 {
            0
        } else {
            break;
        };
        if pieces[k].source == pieces[j].source {
            k += 1;
            continue;
        }
        let end_i = piece_end(&pieces[k].shape, pieces[k].forward, true);
        let start_j = piece_end(&pieces[j].shape, pieces[j].forward, false);
        let tol = tol_for(&pieces[k].shape).max(tolerance::SAME);
        if end_i.distance(start_j) <= tol * 10.0 {
            k += 1;
            continue;
        }
        let (orig, orig_forward) = chain[pieces[k].source];
        let corner = doc
            .shape(orig)
            .map(|s| match s {
                // (As drawn, not in travel order.)
                Shape::Line { a, .. } if !orig_forward => a,
                s => piece_end(&s, orig_forward, true),
            })
            .unwrap_or(end_i);
        let curved = |s: &Shape| matches!(s, Shape::Bezier { .. });
        // Whether the corner opens on this side, so that neither piece reaches the other. A
        // fitted curve can't grow to meet its neighbour, and where they cross is then some
        // other place along it.
        let opens = d * turn(
            tangent(&pieces[k].shape, pieces[k].forward, true, true),
            tangent(&pieces[j].shape, pieces[j].forward, false, true),
        ) < 0.0;
        let apart = opens
            && (cut.contains(&pieces[k].source)
                || curved(&pieces[k].shape)
                || curved(&pieces[j].shape));
        let hit = (!apart)
            .then(|| intersect_unbounded(&pieces[k].shape, &pieces[j].shape))
            .into_iter()
            .flatten()
            .min_by(|a, b| a.at.distance(corner).total_cmp(&b.at.distance(corner)));
        match hit {
            Some(h) => {
                let (fk, fj) = (pieces[k].forward, pieces[j].forward);
                // Whether both had to grow to meet: a corner that opened.
                let opened = (h.at - end_i).dot(tangent(&pieces[k].shape, fk, true, true)) > 0.0
                    && (start_j - h.at).dot(tangent(&pieces[j].shape, fj, false, true)) > 0.0;
                let (mut into, mut out) = (pieces[k].shape, pieces[j].shape);
                set_piece_end(&mut into, fk, true, h.at);
                set_piece_end(&mut out, fj, false, h.at);
                // There, the offset turns as the chain does (lines grown to a mitre) or less
                // (arcs bending the way it turns). An arc bending against the turn grown to
                // meet turns more, then folds back into the corner as a spur: the corner is
                // cut straight across instead, as for fitted curves.
                // (A cut too short to see keeps the plain join: its spur is as small.)
                let spur = opened
                    && end_i.distance(start_j) > d.abs() * SPUR_KEEP
                    && !curved(&into)
                    && !curved(&out)
                    // (Lines grown to a mitre turn exactly as the chain does.)
                    && !(matches!(into, Shape::Line { .. }) && matches!(out, Shape::Line { .. }))
                    && match (doc.shape(orig), doc.shape(chain[pieces[j].source].0)) {
                        (Some(a), Some(b)) => {
                            let chain_turn = turn(
                                tangent(&a, orig_forward, true, false),
                                tangent(&b, chain[pieces[j].source].1, false, false),
                            );
                            let offset_turn = turn(
                                tangent(&into, fk, true, true),
                                tangent(&out, fj, false, true),
                            );
                            offset_turn * chain_turn < 0.0
                                || offset_turn.abs() > chain_turn.abs() + TURN_SLACK
                        }
                        _ => false,
                    };
                if spur {
                    pieces.insert(k + 1, bridge(end_i, start_j, pieces[k].source));
                    k += 1;
                } else {
                    pieces[k].shape = into;
                    pieces[j].shape = out;
                }
            }
            // Fitted curves can't be extended to meet: bridge the opened corner.
            None if apart || curved(&pieces[k].shape) || curved(&pieces[j].shape) => {
                pieces.insert(k + 1, bridge(end_i, start_j, pieces[k].source));
                k += 1;
            }
            // Lines and arcs that no longer cross have passed each other (#597): there is
            // no offset at this distance.
            None => return Err(OffsetError::TooLarge),
        }
        k += 1;
    }
    // Lines whose direction flipped have been offset past their length.
    for piece in pieces.iter().filter(|p| !p.bridge) {
        let (id, forward) = chain[piece.source];
        if let (Some(Shape::Line { a, b }), Shape::Line { a: oa, b: ob }) =
            (doc.shape(id), piece.shape)
        {
            let dir = if forward { b - a } else { a - b };
            if (ob - oa).dot(dir) <= 0.0 {
                return Err(OffsetError::TooLarge);
            }
        }
    }
    // Arcs whose ends passed each other as they moved: what is left wraps the other way
    // round its circle. And what a line or arc grew by to meet its neighbour may come no
    // nearer the chain round that corner than the distance (a true offset never does).
    // (Only arcs, and lines next to curves, need the chain's shapes: none for a polyline.)
    let any_curve = pieces
        .iter()
        .any(|p| !matches!(p.shape, Shape::Line { .. }));
    let sources: Vec<Option<(Shape, f64)>> = chain
        .iter()
        .map(|(id, _)| {
            if !any_curve {
                return None;
            }
            curve_shape(doc, *id).map(|c| {
                // How much nearer than the distance a point may sit: next to a fitted
                // offset, its fit (where a grown neighbour meets it a little early).
                let fit = match c {
                    Shape::Bezier { .. } | Shape::Ellipse { .. } => {
                        2.0 * OFFSET_FIT * c.bounds().size().max_element().max(d.abs())
                    }
                    _ => 0.0,
                };
                let slack = (d.abs() * GROWN_SLACK).max(fit) + tol_for(&c).max(tolerance::SAME);
                (c, slack)
            })
        })
        .collect();
    for piece in pieces.iter().filter(|p| !p.bridge) {
        let Some(before) = untrimmed[piece.source] else {
            continue;
        };
        if let (
            Shape::Arc { start, sweep, .. },
            Shape::Arc {
                start: s0,
                sweep: w0,
                ..
            },
        ) = (piece.shape, before)
        {
            let kept = w0 - wrap(start - s0) + wrap(start + sweep - (s0 + w0));
            if kept <= 0.0 || (kept - sweep).abs() > 1e-6 * TAU {
                return Err(OffsetError::TooLarge);
            }
        }
        let n = chain.len() as isize;
        let round: Vec<&(Shape, f64)> = (-1..=1)
            .filter_map(|step| {
                let at = piece.source as isize + step;
                let at = if closed { at.rem_euclid(n) } else { at };
                (0..n)
                    .contains(&at)
                    .then(|| sources[at as usize].as_ref())?
            })
            .collect();
        // (A line grown to a mitre with lines either side stays outside them all.)
        let lines = |s: &Shape| matches!(s, Shape::Line { .. });
        if lines(&piece.shape) && round.iter().all(|(c, _)| lines(c)) {
            continue;
        }
        let grown = grown_points(&before, &piece.shape);
        if grown.is_empty() {
            continue;
        }
        let near = |p: DVec2| {
            round
                .iter()
                .any(|(c, slack)| crate::distance(c, p) < d.abs() - slack)
        };
        if grown.into_iter().any(near) {
            return Err(OffsetError::TooLarge);
        }
    }
    // Pieces that cross each other where the chain doesn't: sides of a narrow stretch
    // offset past each other, or an arc that grew round to cross its neighbour.
    let made: Vec<(Shape, bool)> = pieces.iter().map(|p| (p.shape, p.forward)).collect();
    if crosses_itself(&made, closed) {
        // (Lines in travel order, as the pieces are.)
        let source: Option<Vec<(Shape, bool)>> = chain
            .iter()
            .map(|&(id, forward)| {
                curve_shape(doc, id).map(|s| match s {
                    Shape::Line { a, b } if !forward => (Shape::Line { a: b, b: a }, forward),
                    _ => (s, forward),
                })
            })
            .collect();
        if !source.is_some_and(|s| crosses_itself(&s, closed)) {
            return Err(OffsetError::TooLarge);
        }
    }
    Ok(pieces)
}

/// Whether curves joined end to end in travel order (each with whether it runs as stored;
/// the last back to the first when `closed`) cross or touch anywhere but where neighbours
/// join.
pub(crate) fn crosses_itself(curves: &[(Shape, bool)], closed: bool) -> bool {
    let n = curves.len();
    let line = |i: usize| matches!(curves[i].0, Shape::Line { .. });
    // (Two lines, or three closed, are all neighbours, and neighbouring lines never cross:
    // see below. Three open have two ends that aren't.)
    if n < 2 || ((n == 2 || (closed && n == 3)) && (0..n).all(line)) {
        return false;
    }
    // Each curve's box with its index, swept left to right: only curves whose boxes overlap
    // are compared.
    let mut boxes: Vec<(DVec2, DVec2, usize)> = curves
        .iter()
        .enumerate()
        .map(|(i, (s, _))| {
            let b = s.bounds();
            (b.min, b.max, i)
        })
        .collect();
    // (As `tol_for` would give for each, at their largest.)
    let reach = boxes
        .iter()
        .map(|(lo, hi, _)| lo.abs().max(hi.abs()).max_element())
        .fold(0.0, f64::max);
    let tol = intersect::tolerance(reach).max(tolerance::SAME) * 10.0;
    for (lo, hi, _) in &mut boxes {
        *lo -= DVec2::splat(tol);
        *hi += DVec2::splat(tol);
    }
    boxes.sort_unstable_by(|a, b| a.0.x.total_cmp(&b.0.x));
    let join = |i: usize| piece_end(&curves[i].0, curves[i].1, true);
    let mut active: Vec<(DVec2, DVec2, usize)> = Vec::new();
    for &(b0, b1, b) in &boxes {
        active.retain(|(_, a1, _)| a1.x >= b0.x);
        for &(a0, a1, a) in &active {
            if a1.y < b0.y || b1.y < a0.y {
                continue;
            }
            let (i, j) = (a.min(b), a.max(b));
            let next = j == i + 1;
            let closing = closed && i == 0 && j == n - 1;
            // (Two lines meeting end to end cross nowhere else unless one folds back along
            // the other, which the lines' own direction check refuses.)
            if (next || closing) && line(i) && line(j) {
                continue;
            }
            // Where the two join, if they are neighbours.
            let joins = [next.then(|| join(i)), closing.then(|| join(j))];
            let crossing = intersect::intersect(&curves[i].0, &curves[j].0)
                .into_iter()
                .any(|h| joins.iter().flatten().all(|p| h.at.distance(*p) > tol));
            if crossing {
                return true;
            }
        }
        active.push((b0, b1, b));
    }
    false
}

/// The signed offset distance for a chain so the result lies on the side of `side`.
fn side_sign(doc: &Document, chain: &[(EntityId, bool)], side: DVec2) -> f64 {
    // The chain curve nearest the side point decides.
    let nearest = chain
        .iter()
        .filter_map(|(id, f)| curve_shape(doc, *id).map(|s| (s, *f)))
        .min_by(|(a, _), (b, _)| crate::distance(a, side).total_cmp(&crate::distance(b, side)));
    match nearest {
        Some((Shape::Line { a, b }, forward)) => {
            let (p, q) = if forward { (a, b) } else { (b, a) };
            if (q - p).perp_dot(side - p) >= 0.0 {
                1.0
            } else {
                -1.0
            }
        }
        Some((Shape::Circle { center, radius }, _)) => {
            if side.distance(center) >= radius {
                1.0
            } else {
                -1.0
            }
        }
        Some((Shape::Arc { center, radius, .. }, forward)) => {
            let inside = side.distance(center) < radius;
            // Left of counter-clockwise travel is inside.
            if inside == forward { 1.0 } else { -1.0 }
        }
        Some((shape @ (Shape::Ellipse { .. } | Shape::Bezier { .. }), forward)) => {
            // Which side of the curve's direction at its nearest point.
            let t = crate::param_of(&shape, side);
            let p = shape.point_at(t);
            let along = shape.point_at(t + PARAM_STEP) - shape.point_at(t - PARAM_STEP);
            let left = along.perp_dot(side - p) >= 0.0;
            match shape {
                // A whole ellipse: outward is positive (and to the right, anticlockwise).
                Shape::Ellipse { sweep, .. } if sweep >= TAU => {
                    if left {
                        -1.0
                    } else {
                        1.0
                    }
                }
                _ if left == forward => 1.0,
                _ => -1.0,
            }
        }
        _ => 1.0,
    }
}

/// Which side of the chain `at` lies on (see [`Side`]): the chain curve nearest it decides.
pub fn side_of(doc: &Document, chain: &[(EntityId, bool)], at: DVec2) -> Side {
    if side_sign(doc, chain, at) > 0.0 {
        Side::Left
    } else {
        Side::Right
    }
}

/// How far a corner's turn at an opened join may exceed the chain's (radians).
const TURN_SLACK: f64 = 1e-6;

/// How much nearer than the distance a piece's grown part may come to the chain, as a
/// share of the distance.
const GROWN_SLACK: f64 = 1e-6;

/// Points sampled along each part a piece grew by from `before` (its untrimmed self).
const GROWN_SAMPLES: usize = 8;

/// An angle difference brought into (−π, π].
fn wrap(a: f64) -> f64 {
    let w = (a + std::f64::consts::PI).rem_euclid(TAU) - std::f64::consts::PI;
    if w <= -std::f64::consts::PI {
        w + TAU
    } else {
        w
    }
}

/// A straight piece across an opened corner, from `a` to `b`.
fn bridge(a: DVec2, b: DVec2, source: usize) -> OffsetPiece {
    OffsetPiece {
        shape: Shape::Line { a, b },
        source,
        forward: true,
        bridge: true,
    }
}

/// Points along what `after` (a line in travel order, or an arc) grew by beyond `before`,
/// its untrimmed self, at either end, as far as it is still on `after` (its other end may
/// have been trimmed past where this one was); none where it was only trimmed.
fn grown_points(before: &Shape, after: &Shape) -> Vec<DVec2> {
    let mut out = Vec::new();
    // Samples of `at` over `from..to` (parameters of `after`), when that isn't empty.
    let mut sample = |at: &dyn Fn(f64) -> DVec2, from: f64, to: f64| {
        if to > from {
            out.extend(
                (1..=GROWN_SAMPLES)
                    .map(|i| at(from + (to - from) * i as f64 / GROWN_SAMPLES as f64)),
            );
        }
    };
    match (*before, *after) {
        (Shape::Line { a: a0, b: b0 }, Shape::Line { a, b }) => {
            // Along the piece: 0 at `a`, its length at `b`.
            let dir = (b - a).normalize_or_zero();
            let len = (b - a).dot(dir);
            let at = |u: f64| a + dir * u;
            let (u0, u1) = ((a0 - a).dot(dir), (b0 - a).dot(dir));
            // Grown at its start: from `a` to where it began (or its end).
            sample(&at, 0.0, u0.min(len));
            // Grown at its end: from where it ended (or its start) to `b`.
            sample(&at, u1.max(0.0), len);
        }
        (
            Shape::Arc {
                start: s0,
                sweep: w0,
                ..
            },
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            },
        ) => {
            // Along the arc from its start, in radians.
            let at = |u: f64| center + DVec2::from_angle(start + u) * radius;
            let (grow_start, grow_end) = (wrap(start - s0), wrap(start + sweep - (s0 + w0)));
            if grow_start < 0.0 {
                sample(&at, 0.0, (-grow_start).min(sweep));
            }
            if grow_end > 0.0 {
                sample(&at, (sweep - grow_end).max(0.0), sweep);
            }
        }
        _ => {}
    }
    out
}

/// The smallest straight cut across a spur corner, as a share of the distance: a shorter one
/// keeps the plain join, whose spur is as small.
const SPUR_KEEP: f64 = 1e-3;

/// The signed angle from direction `a` to `b` (positive = turning left).
fn turn(a: DVec2, b: DVec2) -> f64 {
    a.perp_dot(b).atan2(a.dot(b))
}

/// The direction of travel at a curve's end (`last` = where travel ends). `lines_in_travel`:
/// lines are stored in travel order (pieces) rather than as drawn (the chain's curves).
fn tangent(shape: &Shape, forward: bool, last: bool, lines_in_travel: bool) -> DVec2 {
    let along = match *shape {
        Shape::Line { a, b } => {
            if lines_in_travel || forward {
                b - a
            } else {
                a - b
            }
        }
        Shape::Arc { start, sweep, .. } => {
            // Stored counter-clockwise: travel's end is the stored end when forward.
            let at = if last == forward {
                start + sweep
            } else {
                start
            };
            let ccw = DVec2::from_angle(at).perp();
            if forward { ccw } else { -ccw }
        }
        Shape::Bezier { p } => {
            if last {
                p[3] - p[2]
            } else {
                p[1] - p[0]
            }
        }
        _ => DVec2::ZERO,
    };
    along.normalize_or_zero()
}

/// A piece's end point in travel order (`last` = where travel ends).
pub fn piece_end(shape: &Shape, forward: bool, last: bool) -> DVec2 {
    let (s, e) = match *shape {
        Shape::Line { a, b } => (a, b),
        Shape::Arc { .. } | Shape::Ellipse { .. } => {
            (shape.point_at(0.0), shape.point_at(sweep_of(shape)))
        }
        Shape::Bezier { p } => (p[0], p[3]),
        Shape::Circle { center, radius } => {
            let p = center + DVec2::new(radius, 0.0);
            (p, p)
        }
        Shape::Point(p) => (p, p),
    };
    // Lines are already built in travel order; arcs are stored counter-clockwise.
    let travel = match shape {
        Shape::Line { .. } => (s, e),
        _ if forward => (s, e),
        _ => (e, s),
    };
    if last { travel.1 } else { travel.0 }
}

fn sweep_of(shape: &Shape) -> f64 {
    match *shape {
        Shape::Arc { sweep, .. } | Shape::Ellipse { sweep, .. } => sweep,
        _ => 0.0,
    }
}

/// Move a piece's end (in travel order) to `to` (arcs: by changing the angle).
pub(crate) fn set_piece_end(shape: &mut Shape, forward: bool, last: bool, to: DVec2) {
    match shape {
        Shape::Line { a, b } => {
            if last {
                *b = to;
            } else {
                *a = to;
            }
        }
        Shape::Arc {
            center,
            start,
            sweep,
            ..
        } => {
            let angle = (to - *center).y.atan2((to - *center).x);
            // Which stored end moves: travel end = stored end when forward.
            let moves_end = last == forward;
            if moves_end {
                *sweep = (angle - *start).rem_euclid(TAU);
            } else {
                let end = *start + *sweep;
                *start = angle;
                *sweep = (end - angle).rem_euclid(TAU);
            }
        }
        // Fitted curves run in travel order: keep the part before (or after) the point.
        Shape::Bezier { p } => {
            let t = crate::nearest_on_bezier(p, to).1;
            if last && t > PARAM_STEP {
                *p = drift_core::shape::bezier_piece(p, 0.0, t);
                p[3] = to;
            } else if !last && t < 1.0 - PARAM_STEP {
                *p = drift_core::shape::bezier_piece(p, t, 1.0);
                p[0] = to;
            }
        }
        _ => {}
    }
}
