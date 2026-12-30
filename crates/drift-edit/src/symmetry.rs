//! Make symmetric: a drawing that is nearly the same on both sides of a line made exactly
//! so. One half is kept as it is; what is on the other side goes, what crosses the line is
//! cut on it, and the kept half is drawn again on the other side as it is seen in the line.
//!
//! This is for a shape that was meant to be symmetric and was drawn a little differently on
//! each side, as a block from another program often is: its two halves can't be told to be
//! twins curve by curve (one side's curve is in three pieces and the other's in five), so
//! none of them is trusted over the other; one is taken whole.
//!
//! Only curves nothing depends on are touched (see [`Editor::simplify_curves`]).

use std::collections::{BTreeSet, HashSet};
use std::f64::consts::{PI, TAU};

use drift_core::{DVec2, EntityId, EntityKind, Shape};
use drift_geom::simplify::{Mirror, Options};

use crate::editor::Editor;

/// A drawing is nearly the same on both sides of a line where nine in ten of its curves'
/// ends have a twin within this part (a thirtieth or so) of its size of where they are seen in the line.
pub const NEARLY: f64 = 0.03;

/// A line of symmetry found within this part of the drawing's size of the origin's level
/// or upright is taken to be that one.
const ABOUT_ORIGIN: f64 = 2e-3;

/// How many times farther than the tolerance an end of the kept half may be from the line
/// of symmetry and still be put on it (as [`crate::simplify::REPAIR_STRETCH`] has it for an
/// end that meets nothing).
const REACH: f64 = 3.0;

/// A curve that crosses the line of symmetry within this of square to it (radians, 15°)
/// is made to cross it square.
const SQUARE_MOST: f64 = 0.2618;

/// What [`Editor::make_symmetric`] did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MadeSymmetric {
    pub mirror: Mirror,
    /// The side kept: above the line (or right of it), else below (or left).
    pub positive: bool,
    /// How many curves of the other side went, how many were cut on the line, and how many
    /// were drawn on the other side.
    pub removed: usize,
    pub cut: usize,
    pub mirrored: usize,
    /// The farthest a curve that went was from where the kept half's twin of it now is.
    pub differed: f64,
}

/// `shape` as it is seen in `mirror`.
pub fn seen(shape: &Shape, mirror: Mirror) -> Shape {
    let of = |p: DVec2| mirror.of(p);
    // (Seen in a line, a turn goes the other way: an arc's end is its start.)
    let turned = |angle: f64| if mirror.level { -angle } else { PI - angle };
    match *shape {
        Shape::Point(p) => Shape::Point(of(p)),
        Shape::Line { a, b } => Shape::Line { a: of(a), b: of(b) },
        Shape::Circle { center, radius } => Shape::Circle {
            center: of(center),
            radius,
        },
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => Shape::Arc {
            center: of(center),
            radius,
            start: turned(start + sweep).rem_euclid(TAU),
            sweep,
        },
        Shape::Bezier { p } => Shape::Bezier { p: p.map(of) },
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => Shape::Ellipse {
            center: of(center),
            major: of(center + major) - of(center),
            minor,
            start: if sweep >= TAU {
                start
            } else {
                (-(start + sweep)).rem_euclid(TAU)
            },
            sweep,
        },
    }
}

/// A point of `shape` at `t`, 0 to 1 along it.
pub(crate) fn at(shape: &Shape, t: f64) -> DVec2 {
    match *shape {
        Shape::Line { a, b } => a.lerp(b, t),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => center + DVec2::from_angle(start + sweep * t) * radius,
        Shape::Circle { center, radius } => center + DVec2::from_angle(TAU * t) * radius,
        Shape::Bezier { p } => drift_core::shape::bezier_point(&p, t),
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => {
            let n = major.perp().normalize_or_zero() * minor;
            let a = start + sweep * t;
            center + major * a.cos() + n * a.sin()
        }
        Shape::Point(p) => p,
    }
}

/// The part of `shape` from `t0` to `t1` (0 to 1 along it): a line's, an arc's, a circle's
/// (an arc) or a Bézier's. None for the others.
pub(crate) fn part(shape: &Shape, t0: f64, t1: f64) -> Option<Shape> {
    match *shape {
        Shape::Line { a, b } => Some(Shape::Line {
            a: a.lerp(b, t0),
            b: a.lerp(b, t1),
        }),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => Some(Shape::Arc {
            center,
            radius,
            start: start + sweep * t0,
            sweep: sweep * (t1 - t0),
        }),
        Shape::Circle { center, radius } => Some(Shape::Arc {
            center,
            radius,
            start: TAU * t0,
            sweep: TAU * (t1 - t0),
        }),
        Shape::Bezier { p } => {
            // (De Casteljau, twice: off the end, then off the start.)
            let split = |p: [DVec2; 4], t: f64| {
                let (a, b, c) = (p[0].lerp(p[1], t), p[1].lerp(p[2], t), p[2].lerp(p[3], t));
                let (d, e) = (a.lerp(b, t), b.lerp(c, t));
                let f = d.lerp(e, t);
                ([p[0], a, d, f], [f, e, c, p[3]])
            };
            let (head, _) = split(p, t1);
            let (_, tail) = if t1 > 0.0 {
                split(head, t0 / t1)
            } else {
                (head, head)
            };
            Some(Shape::Bezier { p: tail })
        }
        _ => None,
    }
}

/// Where `shape` crosses the line of `mirror`: places along it (0 to 1), in order.
fn crossings(shape: &Shape, mirror: Mirror) -> Vec<f64> {
    const STEPS: usize = 96;
    let off = |t: f64| mirror.off(at(shape, t));
    let mut found = Vec::new();
    let mut before = off(0.0);
    for k in 1..=STEPS {
        let (t0, t1) = ((k - 1) as f64 / STEPS as f64, k as f64 / STEPS as f64);
        let after = off(t1);
        if before * after < 0.0 {
            // (Halved until the place is as fine as a number is.)
            let (mut lo, mut hi, mut low) = (t0, t1, before);
            for _ in 0..60 {
                let mid = (lo + hi) / 2.0;
                let m = off(mid);
                if m * low <= 0.0 {
                    hi = mid;
                } else {
                    lo = mid;
                    low = m;
                }
            }
            found.push((lo + hi) / 2.0);
        }
        before = after;
    }
    found
}

/// `shape` with its ends within `near` of the line of `mirror` put on it. An arc is left:
/// its ends are on its circle.
fn on_line(shape: Shape, mirror: Mirror, near: f64) -> Shape {
    let put = |p: DVec2| {
        if mirror.off(p).abs() <= near {
            mirror.onto(p)
        } else {
            p
        }
    };
    match shape {
        Shape::Line { a, b } => Shape::Line {
            a: put(a),
            b: put(b),
        },
        Shape::Bezier { p } => {
            // (A handle goes with its end, so the curve leaves as it did.)
            let (a, b) = (put(p[0]), put(p[3]));
            Shape::Bezier {
                p: [a, p[1] + (a - p[0]), p[2] + (b - p[3]), b],
            }
        }
        other => other,
    }
}

impl Editor {
    /// The curves [`make_symmetric`](Self::make_symmetric) would work on: those of `only`
    /// (all, if none is given) that nothing depends on.
    pub(crate) fn symmetry_subject(
        &self,
        only: Option<&BTreeSet<EntityId>>,
    ) -> Vec<(EntityId, Shape)> {
        let (curves, _) = self.simplify_curves(only);
        let free = curves.into_iter().filter(|c| !c.held);
        free.map(|c| (c.id, c.shape)).collect()
    }

    /// The line the curves of `only` (all, if none is given) are nearly the same on both
    /// sides of ([`NEARLY`]), if there is one.
    pub fn near_mirror(&self, only: Option<&BTreeSet<EntityId>>) -> Option<Mirror> {
        let shapes: Vec<Shape> = self
            .symmetry_subject(only)
            .into_iter()
            .map(|c| c.1)
            .collect();
        let mut size = drift_core::Bounds::EMPTY;
        for b in shapes.iter().map(Shape::bounds) {
            size.include(b.min);
            size.include(b.max);
        }
        if size.is_empty() {
            return None;
        }
        let size = (size.max - size.min).max_element();
        let mirror = Mirror::nearly(&shapes, size * NEARLY)?;
        // (A block is drawn about the point it is placed by: a line found a hair off that
        // point's level or upright is that one.)
        Some(Mirror {
            at: if mirror.at.abs() <= size * ABOUT_ORIGIN {
                0.0
            } else {
                mirror.at
            },
            ..mirror
        })
    }

    /// A curve like `like` (its layer, look, line kind and stacking) in the shape `shape`,
    /// on points of its own. None where the shape can't be drawn.
    pub(crate) fn add_like(&mut self, shape: &Shape, like: EntityId) -> Option<EntityId> {
        let doc = &mut self.doc;
        let made = match *shape {
            Shape::Line { a, b } => {
                let (a, b) = (doc.add_point(a), doc.add_point(b));
                doc.add_line(a, b).ok()?
            }
            Shape::Circle { center, radius } => {
                let c = doc.add_point(center);
                doc.add_circle(c, radius).ok()?
            }
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => {
                let on = |angle: f64| center + DVec2::from_angle(angle) * radius;
                let c = doc.add_point(center);
                let (s, e) = (doc.add_point(on(start)), doc.add_point(on(start + sweep)));
                doc.add_arc_exact(c, s, e).ok()?
            }
            Shape::Bezier { p } => {
                let [a, c1, c2, b] = p.map(|q| doc.add_point(q));
                doc.add_bezier(a, c1, c2, b).ok()?
            }
            Shape::Ellipse {
                center,
                major,
                minor,
                start,
                sweep,
            } => {
                let n = major.perp().normalize_or_zero() * minor;
                let on = |t: f64| center + major * t.cos() + n * t.sin();
                let c = doc.add_point(center);
                let (ma, mi) = (doc.add_point(center + major), doc.add_point(center + n));
                if sweep >= TAU {
                    doc.add_ellipse(c, ma, mi).ok()?
                } else {
                    let (s, e) = (doc.add_point(on(start)), doc.add_point(on(start + sweep)));
                    doc.add_ellipse_arc(c, ma, mi, s, e).ok()?
                }
            }
            Shape::Point(_) => return None,
        };
        if let Some(e) = doc.get(like).cloned() {
            let points: Vec<EntityId> = doc.get(made)?.kind.points().collect();
            for id in points.into_iter().chain([made]) {
                let _ = doc.set_entity_layer(id, e.layer);
            }
            doc.set_style(made, e.style);
            let _ = doc.set_appearance(made, e.appearance);
            let _ = doc.set_order(made, e.order);
        }
        Some(made)
    }

    /// Make the curves of `only` (all, if none is given) exactly the same on both sides of
    /// `mirror`, as one undo step (see the module). `positive` says which half is kept: the
    /// one above the line (or right of it), or the other; with none, the half drawn in fewer
    /// curves, unless it is the shorter by more than a twentieth (something is missing from
    /// it). Ends within `near` of the line are put on it, so the halves meet.
    pub fn make_symmetric(
        &mut self,
        only: Option<&BTreeSet<EntityId>>,
        mirror: Mirror,
        positive: Option<bool>,
        near: f64,
    ) -> Result<MadeSymmetric, String> {
        let subject = self.symmetry_subject(only);
        if subject.is_empty() {
            return Err("there are no curves to make symmetric".into());
        }
        // Each curve by the side it is on: 1, -1, or 0 where it crosses or lies along the
        // line. (The middle of a curve that is on one side says which.)
        let side_of = |shape: &Shape| -> i8 {
            let offs = (0..=8).map(|k| mirror.off(at(shape, f64::from(k) / 8.0)));
            let (lo, hi) = offs.fold((f64::MAX, f64::MIN), |(lo, hi), o| (lo.min(o), hi.max(o)));
            match (lo >= -near, hi <= near) {
                (true, false) => 1,
                (false, true) => -1,
                _ => 0,
            }
        };
        let sides: Vec<i8> = subject.iter().map(|(_, s)| side_of(s)).collect();
        let positive = positive.unwrap_or_else(|| {
            let half = |side: i8| {
                let of = subject.iter().zip(&sides).filter(|(_, s)| **s == side);
                let length = |shape: &Shape| -> f64 {
                    let steps = (0..16).map(|k| {
                        let (a, b) = (f64::from(k) / 16.0, f64::from(k + 1) / 16.0);
                        at(shape, a).distance(at(shape, b))
                    });
                    steps.sum()
                };
                of.fold((0usize, 0.0), |(n, len), ((_, s), _)| {
                    (n + 1, len + length(s))
                })
            };
            let (up, down) = (half(1), half(-1));
            match (up.1 < 0.95 * down.1, down.1 < 0.95 * up.1) {
                (true, _) => false,
                (_, true) => true,
                _ => up.0 <= down.0,
            }
        });
        let keep: i8 = if positive { 1 } else { -1 };
        // What stays as it is, what goes, and the parts of what crosses that are kept.
        let mut kept: Vec<(EntityId, Shape)> = Vec::new();
        let mut gone: Vec<(EntityId, Shape)> = Vec::new();
        let mut pieces: Vec<(EntityId, Shape)> = Vec::new();
        let mut centred: Vec<(EntityId, DVec2)> = Vec::new();
        let mut cut = 0;
        for ((id, shape), side) in subject.iter().zip(&sides) {
            if *side == keep {
                kept.push((*id, *shape));
                continue;
            }
            if *side == -keep {
                gone.push((*id, *shape));
                continue;
            }
            // A circle whose middle is on the line is the same on both sides already.
            if let Shape::Circle { center, .. } = shape
                && mirror.off(*center).abs() <= near
            {
                centred.push((*id, mirror.onto(*center)));
                continue;
            }
            let mut stops = crossings(shape, mirror);
            if stops.is_empty() {
                // (Along the line, within `near` of it all the way: its own twin.)
                continue;
            }
            let whole = matches!(shape, Shape::Circle { .. });
            if whole {
                // (Round from its first crossing and back to it.)
                let first = stops[0];
                stops.push(first + 1.0);
            } else {
                stops.insert(0, 0.0);
                stops.push(1.0);
            }
            let mut any = false;
            for pair in stops.windows(2) {
                let (t0, t1) = (pair[0], pair[1]);
                let middle = at(shape, ((t0 + t1) / 2.0).rem_euclid(1.0));
                if t1 - t0 <= 1e-9 || mirror.off(middle) * f64::from(keep) <= 0.0 {
                    continue;
                }
                let Some(piece) = part(shape, t0, t1) else {
                    break;
                };
                pieces.push((*id, piece));
                any = true;
            }
            // (A curve that can't be cut, an ellipse, is left whole.)
            if any {
                gone.push((*id, *shape));
                cut += 1;
            }
        }
        // An end of the kept half that stops a little short of the line is put on it, so
        // that it meets its twin there: a little farther than `near` is looked, as for any
        // end that would otherwise meet nothing. And what is left on the kept side of a
        // curve that only just crosses is no part of the shape: a stub that stays as near the
        // line as that.
        let near_side = near;
        let near = REACH * near;
        let pieces: Vec<(EntityId, Shape)> = pieces
            .into_iter()
            .filter(|(_, s)| {
                // (Nowhere farther from the line than an end is put on it from.)
                (0..=8).any(|k| mirror.off(at(s, f64::from(k) / 8.0)).abs() > near)
            })
            .map(|(id, s)| (id, on_line(s, mirror, near)))
            .collect();
        let _ = near_side;
        // A curve that crosses the line nearly square to it is made to cross it square, so
        // that it carries straight on into its twin: a line's end on the line is moved
        // along it, a Bézier's handle is turned. Only where nothing else ends there.
        let on_the_line = |p: DVec2| mirror.off(p).abs() <= near;
        let ends_on_line: Vec<DVec2> = kept
            .iter()
            .chain(&pieces)
            .flat_map(|(_, s)| match on_line(*s, mirror, near) {
                Shape::Line { a, b } => vec![a, b],
                Shape::Bezier { p } => vec![p[0], p[3]],
                Shape::Arc { .. } => vec![at(s, 0.0), at(s, 1.0)],
                _ => Vec::new(),
            })
            .filter(|p| on_the_line(*p))
            .collect();
        let alone = |p: DVec2| {
            ends_on_line
                .iter()
                .filter(|q| q.distance(p) <= near)
                .count()
                == 1
        };
        let square = |shape: Shape| -> Shape {
            // (Along the line: the way a curve square to it doesn't go.)
            let along = if mirror.level { DVec2::X } else { DVec2::Y };
            match shape {
                Shape::Line { a, b } => {
                    let fix = |tip: DVec2, far: DVec2| -> DVec2 {
                        // (Straight across from the far end.)
                        let foot = mirror.onto(far);
                        let slant = (tip - far).normalize_or_zero().dot(along).abs();
                        let ok = on_the_line(tip)
                            && !on_the_line(far)
                            && alone(tip)
                            && slant <= SQUARE_MOST.sin()
                            && foot.distance(tip) <= 2.0 * near;
                        if ok { foot } else { tip }
                    };
                    Shape::Line {
                        a: fix(a, b),
                        b: fix(b, a),
                    }
                }
                Shape::Bezier { mut p } => {
                    for (tip, handle) in [(0, 1), (3, 2)] {
                        let out = p[handle] - p[tip];
                        let length = out.length();
                        if length <= 0.0 || !on_the_line(p[tip]) || !alone(p[tip]) {
                            continue;
                        }
                        if (out / length).dot(along).abs() <= SQUARE_MOST.sin() {
                            let across = out - along * out.dot(along);
                            p[handle] = p[tip] + across.normalize_or_zero() * length;
                        }
                    }
                    Shape::Bezier { p }
                }
                other => other,
            }
        };
        let pieces: Vec<(EntityId, Shape)> =
            pieces.into_iter().map(|(id, s)| (id, square(s))).collect();
        // (A kept curve is changed in place, below.)
        let squared: Vec<(EntityId, Shape)> = kept
            .iter()
            .filter_map(|(id, s)| {
                let now = square(on_line(*s, mirror, near));
                (now != on_line(*s, mirror, near)).then_some((*id, now))
            })
            .collect();
        let twins: Vec<(EntityId, Shape)> = kept
            .iter()
            .chain(&pieces)
            .map(|(id, s)| (*id, seen(&on_line(*s, mirror, near), mirror)))
            .collect();
        // How far what goes was from its twin (for saying so).
        let index = drift_geom::BoxIndex::new(twins.iter().map(|(_, s)| s.bounds()));
        let mut differed: f64 = 0.0;
        for (_, shape) in gone
            .iter()
            .filter(|(id, _)| !pieces.iter().any(|p| p.0 == *id))
        {
            for k in 0..=4 {
                let p = at(shape, f64::from(k) / 4.0);
                // (Looked for nearby first, and farther only while nothing is as near as
                // was looked: every curve against every other is too many in a drawing of
                // thousands.)
                let mut reach = near.max(f64::MIN_POSITIVE) * 4.0;
                let nearest = loop {
                    let around = drift_core::Bounds {
                        min: p - DVec2::splat(reach),
                        max: p + DVec2::splat(reach),
                    };
                    let nearest = index
                        .near(&around)
                        .into_iter()
                        .map(|i| drift_geom::nearest_point(&twins[i].1, p).distance(p))
                        .fold(f64::INFINITY, f64::min);
                    if nearest <= reach || reach > 1e6 {
                        break nearest;
                    }
                    reach *= 4.0;
                };
                if nearest.is_finite() {
                    differed = differed.max(nearest);
                }
            }
        }
        let before = self.history.recorded();
        self.doc.begin();
        // The kept curves' own ends onto the line.
        let mut seen_points: HashSet<EntityId> = HashSet::new();
        for (id, _) in &kept {
            let Some(e) = self.doc.get(*id) else { continue };
            // (Not an arc's: they are on its circle.)
            if !matches!(e.kind, EntityKind::Line { .. } | EntityKind::Bezier { .. }) {
                continue;
            }
            for p in e.kind.ends().into_iter().flatten() {
                if !seen_points.insert(p) {
                    continue;
                }
                if let Ok(place) = self.doc.point(p)
                    && mirror.off(place).abs() <= near
                    && mirror.off(place) != 0.0
                {
                    let _ = self.doc.set_point(p, mirror.onto(place));
                }
            }
        }
        for (id, now) in &squared {
            let Some(kind) = self.doc.get(*id).map(|e| e.kind) else {
                continue;
            };
            match (kind, now) {
                (EntityKind::Line { a, b }, Shape::Line { a: pa, b: pb }) => {
                    let _ = self.doc.set_point(a, *pa);
                    let _ = self.doc.set_point(b, *pb);
                }
                (EntityKind::Bezier { c1, c2, .. }, Shape::Bezier { p }) => {
                    let _ = self.doc.set_point(c1, p[1]);
                    let _ = self.doc.set_point(c2, p[2]);
                }
                _ => {}
            }
        }
        for (id, to) in &centred {
            if let Some(EntityKind::Circle { center, .. }) = self.doc.get(*id).map(|e| e.kind) {
                let _ = self.doc.set_point(center, *to);
            }
        }
        // The twins are of the kept curves as they are now.
        let twins: Vec<(EntityId, Shape)> = kept
            .iter()
            .filter_map(|(id, _)| Some((*id, self.doc.shape(*id)?)))
            .chain(pieces.iter().copied())
            .map(|(id, s)| (id, seen(&s, mirror)))
            .collect();
        let mut made: Vec<EntityId> = Vec::new();
        for (like, shape) in pieces.iter().chain(&twins) {
            made.extend(self.add_like(shape, *like));
        }
        let mirrored = made.len().saturating_sub(pieces.len());
        // What went, and the points only it used.
        let doomed: Vec<EntityId> = gone.iter().map(|(id, _)| *id).collect();
        let points: BTreeSet<EntityId> = doomed
            .iter()
            .filter_map(|id| self.doc.get(*id))
            .flat_map(|e| e.kind.points().collect::<Vec<_>>())
            .collect();
        self.doc.delete(doomed.iter().copied());
        let unused: Vec<EntityId> = points
            .into_iter()
            .filter(|p| self.doc.contains(*p) && self.doc.users_of(*p).next().is_none())
            .collect();
        self.doc.delete(unused);
        if !self.commit_import("Make symmetric") {
            return Err(self
                .out
                .notice
                .take()
                .unwrap_or_else(|| "the drawing won't take it".into()));
        }
        // The halves' ends are in the same places: made the same points, and what was cut
        // in two on the line and drawn again beyond it (a line straight across, an arc
        // round a middle on the line) one curve again.
        // (Of what was asked for alone, where that was not everything.)
        let now: BTreeSet<EntityId> = kept
            .iter()
            .chain(
                &centred
                    .iter()
                    .map(|(id, _)| (*id, Shape::Point(DVec2::ZERO)))
                    .collect::<Vec<_>>(),
            )
            .map(|(id, _)| *id)
            .chain(made)
            .filter(|id| self.doc.contains(*id))
            .collect();
        let (curves, _) = self.simplify_curves(Some(&now));
        let tidy = Options::new(Editor::simplify_tolerance(&curves));
        let _ = match only {
            Some(_) => self.simplify_alone(&now, &tidy),
            None => self.simplify(None, &tidy),
        };
        let steps = (self.history.recorded() - before) as usize;
        self.history.squash_last(steps, "Make symmetric");
        Ok(MadeSymmetric {
            mirror,
            positive,
            removed: gone.len() - cut,
            cut,
            mirrored,
            differed,
        })
    }
}

#[cfg(test)]
mod tests {
    use drift_core::Document;

    use super::*;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    /// An outline about `y = 0` whose halves were drawn apart: the upper one's left edge
    /// in two lines, the lower one's in three, corners a millimetre or two from where their
    /// twins are, and the right edge one line that is not quite square to the middle.
    fn lopsided() -> Editor {
        let mut doc = Document::new();
        doc.begin();
        let upper = [
            v(100.0, 50.0),
            v(60.0, 52.0),
            v(0.0, 51.0),
            v(-6.0, 20.0),
            v(0.0, 0.3),
        ];
        let lower = [
            v(100.4, -50.2),
            v(61.0, -52.2),
            v(0.0, -51.2),
            v(-5.0, -21.0),
            v(-6.5, -14.0),
            v(0.0, 0.3),
        ];
        // Lines through `corners`, on the points given for its ends where they are.
        fn chain(
            doc: &mut Document,
            corners: &[DVec2],
            ends: Option<(EntityId, EntityId)>,
        ) -> (EntityId, EntityId) {
            let mut points: Vec<EntityId> = corners.iter().map(|p| doc.add_point(*p)).collect();
            let n = points.len();
            if let Some((first, last)) = ends {
                (points[0], points[n - 1]) = (first, last);
            }
            for pair in points.windows(2) {
                doc.add_line(pair[0], pair[1]).unwrap();
            }
            (points[0], points[n - 1])
        }
        let (top_right, middle) = chain(&mut doc, &upper, None);
        let bottom_right = doc.add_point(lower[0]);
        chain(&mut doc, &lower, Some((bottom_right, middle)));
        doc.add_line(top_right, bottom_right).unwrap();
        // A rail in each half.
        chain(&mut doc, &[v(20.0, 30.0), v(40.0, 30.0)], None);
        chain(&mut doc, &[v(20.0, -30.1), v(40.6, -30.0)], None);
        let mut ed = Editor::new(doc);
        assert!(ed.commit_import("Import"));
        ed
    }

    fn shapes(ed: &Editor) -> Vec<Shape> {
        let doc = &ed.doc;
        doc.iter()
            .filter(|(_, e)| !e.kind.is_point())
            .filter_map(|(id, _)| doc.shape(id))
            .collect()
    }

    #[test]
    fn a_lopsided_outline_is_made_the_same_on_both_sides() {
        let mut ed = lopsided();
        assert_eq!((shapes(&ed).len(), ed.regions().len()), (12, 1));
        let mirror = ed.near_mirror(None).expect("it is nearly symmetric");
        // (Found a hair off the origin's level: taken to be that.)
        assert_eq!(
            mirror,
            Mirror {
                level: true,
                at: 0.0
            }
        );
        let steps = ed.history.recorded();
        let done = ed.make_symmetric(None, mirror, None, 0.5).unwrap();
        assert_eq!(ed.history.recorded(), steps + 1);
        // The upper half was drawn in fewer curves: it is the one kept.
        assert!(done.positive);
        assert_eq!((done.removed, done.cut), (6, 1));
        assert!(
            done.differed > 1.0 && done.differed < 4.0,
            "{}",
            done.differed
        );
        // Every curve has its twin, exactly; and the outline is one closed area still.
        let now = shapes(&ed);
        let same = |a: &Shape, b: &Shape| {
            let ends = |s: &Shape| [at(s, 0.0), at(s, 1.0)];
            let (x, y) = (ends(a), ends(b));
            let near = |p: DVec2, q: DVec2| p.distance(q) < 1e-9;
            (near(x[0], y[0]) && near(x[1], y[1])) || (near(x[0], y[1]) && near(x[1], y[0]))
        };
        for shape in &now {
            let twin = seen(shape, mirror);
            assert!(
                now.iter().any(|other| same(other, &twin)),
                "{shape:?} has no twin"
            );
        }
        assert_eq!(ed.regions().len(), 1);
        // Five lines a half, and the right edge, which is one line straight across.
        assert_eq!(now.len(), 11, "{now:?}");
        let edge = Shape::Line {
            a: v(100.0, 50.0),
            b: v(100.0, -50.0),
        };
        assert!(now.iter().any(|s| same(s, &edge)), "{now:?}");
        // The left edge's halves meet on the line.
        assert!(
            now.iter()
                .any(|s| at(s, 0.0) == v(0.0, 0.0) || at(s, 1.0) == v(0.0, 0.0))
        );
        // One step: undone, the outline is as it was drawn.
        ed.undo();
        assert_eq!(shapes(&ed).len(), 12);
        // Told to keep the lower half, it keeps that one: six lines a half.
        let done = ed.make_symmetric(None, mirror, Some(false), 0.5).unwrap();
        assert!(!done.positive);
        assert_eq!(shapes(&ed).len(), 13);
    }

    #[test]
    fn what_is_not_nearly_symmetric_has_no_line() {
        let mut doc = Document::new();
        doc.begin();
        let corners = [
            v(0.0, 0.0),
            v(90.0, 10.0),
            v(120.0, 70.0),
            v(40.0, 95.0),
            v(-30.0, 40.0),
        ];
        let points: Vec<EntityId> = corners.iter().map(|p| doc.add_point(*p)).collect();
        for k in 0..5 {
            doc.add_line(points[k], points[(k + 1) % 5]).unwrap();
        }
        // (Enough ends to tell by.)
        let (a, b) = (doc.add_point(v(10.0, 20.0)), doc.add_point(v(70.0, 33.0)));
        doc.add_line(a, b).unwrap();
        let mut ed = Editor::new(doc);
        assert!(ed.commit_import("Import"));
        assert_eq!(ed.near_mirror(None), None);
    }

    #[test]
    fn a_shape_is_seen_in_a_line_as_itself_seen_twice() {
        let shapes = [
            Shape::Line {
                a: v(1.0, 2.0),
                b: v(5.0, -3.0),
            },
            Shape::Arc {
                center: v(3.0, 4.0),
                radius: 2.0,
                start: 0.4,
                sweep: 1.7,
            },
            Shape::Bezier {
                p: [v(0.0, 0.0), v(1.0, 3.0), v(4.0, 3.0), v(6.0, 1.0)],
            },
            Shape::Ellipse {
                center: v(2.0, 1.0),
                major: v(3.0, 1.0),
                minor: 1.5,
                start: 0.3,
                sweep: 2.0,
            },
        ];
        for level in [true, false] {
            let mirror = Mirror { level, at: 1.5 };
            for shape in &shapes {
                let once = seen(shape, mirror);
                // The same places, gone along the other way; and twice is the shape again.
                for k in 0..=4 {
                    let t = f64::from(k) / 4.0;
                    let (there, back) = (at(&once, 1.0 - t), mirror.of(at(shape, t)));
                    let whole = matches!(shape, Shape::Line { .. } | Shape::Bezier { .. });
                    let there = if whole { at(&once, t) } else { there };
                    assert!(there.distance(back) < 1e-9, "{shape:?} {level} {t}");
                    let twice = at(&seen(&once, mirror), t);
                    assert!(twice.distance(at(shape, t)) < 1e-9, "{shape:?} {level} {t}");
                }
            }
        }
    }
}
