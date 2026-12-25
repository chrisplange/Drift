use std::f64::consts::TAU;

use drift_core::ViewThing;
use drift_core::{
    Constraint, ConstraintId, DVec2, EntityId, EntityKind, Shape, arc_shape, tolerance,
};
use drift_geom::intersect;
use drift_solver::Param;

use super::{Said, at_corner, invalid};
use crate::editor::{EditError, Editor};

/// An existing chamfer: the corner its two lines would meet at, their far ends, the lines, the
/// cut's end points (on the first and second line), and how far it cuts along each.
#[derive(Clone, Copy, Debug)]
pub struct ChamferInfo {
    pub corner: DVec2,
    pub far: [DVec2; 2],
    pub lines: [EntityId; 2],
    pub ends: [EntityId; 2],
    pub legs: [f64; 2],
}

impl ChamferInfo {
    /// Half the angle between the lines, and the shorter line's length from the corner.
    pub fn half_angle_and_room(&self) -> (f64, f64) {
        let (a, b) = (self.far[0] - self.corner, self.far[1] - self.corner);
        let cos = (a.normalize().dot(b.normalize())).clamp(-1.0, 1.0);
        (cos.acos() / 2.0, a.length().min(b.length()))
    }
}

/// An existing fillet: the corner its two curves (lines or arcs) would meet at, how they run
/// from there, the curves, the arc's end points (on the first and second curve) and centre
/// point, and its radius.
#[derive(Clone, Copy, Debug)]
pub struct FilletInfo {
    pub corner: DVec2,
    pub arms: [Arm; 2],
    /// The two curves it joins.
    pub curves: [EntityId; 2],
    pub ends: [EntityId; 2],
    pub center: EntityId,
    pub radius: f64,
}

impl FilletInfo {
    /// Half the angle between the curves at the corner, and the shorter one's length from it.
    pub fn half_angle_and_room(&self) -> (f64, f64) {
        corner_angle(self.corner, self.arms)
    }
}

/// Why a point isn't a corner: `ending` curves end there, not two.
fn not_a_corner(ending: usize, what: &str) -> EditError {
    invalid(match ending {
        0 => format!("no curve ends here: pick a corner where two {what} meet"),
        1 => format!("only one curve ends here: pick a corner where two {what} meet"),
        n => format!("{n} curves meet here: pick a corner where only two {what} meet"),
    })
}

/// Half the angle between two arms where they leave `corner`, and the shorter one's length.
pub fn corner_angle(corner: DVec2, arms: [Arm; 2]) -> (f64, f64) {
    let (u1, u2) = (arms[0].dir(corner), arms[1].dir(corner));
    let cos = u1.dot(u2).clamp(-1.0, 1.0);
    (cos.acos() / 2.0, arms[0].length.min(arms[1].length))
}

/// One side of a corner: how the curve runs from the corner, and how far before it ends.
#[derive(Clone, Copy, Debug)]
pub struct Arm {
    pub run: Run,
    pub length: f64,
}

/// How a curve runs from a corner: a line in a direction, or around a circle one way.
#[derive(Clone, Copy, Debug)]
pub enum Run {
    Line {
        dir: DVec2,
    },
    Circle {
        center: DVec2,
        radius: f64,
        ccw: bool,
    },
}

impl Arm {
    /// The direction it leaves `corner` in.
    pub fn dir(&self, corner: DVec2) -> DVec2 {
        match self.run {
            Run::Line { dir } => dir,
            Run::Circle { center, ccw, .. } => {
                let out = (corner - center).normalize_or_zero();
                if ccw { out.perp() } else { -out.perp() }
            }
        }
    }

    /// How far along it from `corner` the point `p` (on it) is.
    fn along(&self, corner: DVec2, p: DVec2) -> f64 {
        match self.run {
            Run::Line { dir } => (p - corner).dot(dir),
            Run::Circle {
                center,
                radius,
                ccw,
            } => {
                let angle = |q: DVec2| (q.y - center.y).atan2(q.x - center.x);
                let turn = angle(p) - angle(corner);
                (if ccw { turn } else { -turn }).rem_euclid(TAU) * radius
            }
        }
    }

    /// The point `s` along it from `corner`.
    fn at(&self, corner: DVec2, s: f64) -> DVec2 {
        match self.run {
            Run::Line { dir } => corner + dir * s,
            Run::Circle {
                center,
                radius,
                ccw,
            } => {
                let turn = if ccw { s / radius } else { -s / radius };
                center + DVec2::from_angle(turn).rotate(corner - center)
            }
        }
    }

    /// The point on it nearest `c`.
    fn foot(&self, corner: DVec2, c: DVec2) -> DVec2 {
        match self.run {
            Run::Line { dir } => corner + dir * (c - corner).dot(dir),
            Run::Circle { center, radius, .. } => {
                center + (c - center).normalize_or_zero() * radius
            }
        }
    }

    /// Its whole line or circle, through `corner`.
    fn path(&self, corner: DVec2) -> Path {
        match self.run {
            Run::Line { dir } => Path::Line(corner, dir),
            Run::Circle { center, radius, .. } => Path::Circle(center, radius),
        }
    }
}

/// A whole line (a point and a direction) or circle.
#[derive(Clone, Copy, Debug)]
enum Path {
    Line(DVec2, DVec2),
    Circle(DVec2, f64),
}

/// Where two paths cross (touching counts once), by [`intersect`]'s rules.
fn crossings(a: Path, b: Path) -> Vec<DVec2> {
    let size = |p: Path| match p {
        Path::Line(p, _) => p.abs().max_element(),
        Path::Circle(c, r) => c.abs().max_element() + r.abs(),
    };
    let tol = intersect::tolerance(size(a).max(size(b)));
    match (a, b) {
        (Path::Line(p1, d1), Path::Line(p2, d2)) => intersect::line_line(p1, d1, p2, d2)
            .map(|x| x.at)
            .into_iter()
            .collect(),
        (Path::Line(p, d), Path::Circle(c, r)) | (Path::Circle(c, r), Path::Line(p, d)) => {
            intersect::line_circle(p, d, c, r, tol)
                .into_iter()
                .map(|h| h.0)
                .collect()
        }
        (Path::Circle(c1, r1), Path::Circle(c2, r2)) => {
            intersect::circle_circle(c1, r1, c2, r2, tol)
                .into_iter()
                .map(|h| h.0)
                .collect()
        }
    }
}

/// How far along its curves a fillet's tangent points may go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Each stops short of its curve's far end (by more than [`consume_slack`]): a fillet
    /// being re-sized, whose curves stay.
    Short,
    /// One may reach its curve's far end, and then lands on it exactly: a new fillet, which
    /// takes that curve whole (like Blender's bevel with Clamp Overlap).
    Whole,
}

/// Fillet geometry where two curves leave `corner` along `arms`: tangent points, centre, and
/// whether the arc runs counter-clockwise from the first tangent point. The centre is where
/// the curves cross once each is offset by `r` towards the other.
pub fn fillet_geometry(
    corner: DVec2,
    arms: [Arm; 2],
    r: f64,
    reach: Reach,
) -> Result<(DVec2, DVec2, DVec2, bool), EditError> {
    let (c, mut t, along) = fillet_feet(corner, arms, r)?;
    for ((arm, t), d) in arms.iter().zip(&mut t).zip(along) {
        let slack = consume_slack(arm.length);
        let fits = match reach {
            Reach::Short => d < arm.length - slack,
            Reach::Whole => d <= arm.length + slack,
        };
        if !fits {
            return Err(too_large(arms));
        }
        if arm.length - d <= slack {
            *t = arm.at(corner, arm.length);
        }
    }
    let [t1, t2] = t;
    // From the first tangent point the arc heads back along the first curve, towards the
    // corner (which way round its ends lie alone can't say for a half turn, where a fillet
    // takes a curving side whole).
    let ccw = (t1 - c).perp().dot(-arms[0].dir(t1)) > 0.0;
    Ok((t1, t2, c, ccw))
}

/// Whether a fillet of radius `r` at `corner` keeps its tangent points on `arms`, at most
/// reaching their far ends (exactly, with no slack). The largest such radius is the most a
/// curve shared by two corners gives each: their fillets then meet within the slack, and
/// the second takes what the first leaves. The arc must touch both curves truly, not only
/// within the tolerance that finds where two offsets touch: past the most, offsets that
/// just miss each other still count as touching, and the arc made there would be off.
pub(crate) fn fillet_reaches(corner: DVec2, arms: [Arm; 2], r: f64) -> bool {
    let size = (corner.abs().max_element() + r).max(1.0);
    fillet_feet(corner, arms, r).is_ok_and(|(c, t, along)| {
        (0..2).all(|i| {
            along[i] <= arms[i].length && (c.distance(t[i]) - r).abs() <= tolerance::NONE * size
        })
    })
}

fn too_large(arms: [Arm; 2]) -> EditError {
    let lines = arms.iter().all(|a| matches!(a.run, Run::Line { .. }));
    let curves = if lines { "lines" } else { "curves" };
    invalid(format!("the radius is too large for these {curves}"))
}

/// A fillet's centre, where its tangent points fall on the two curves' whole lines or
/// circles, and how far along each from `corner` they are (not yet held to the curves'
/// lengths).
fn fillet_feet(
    corner: DVec2,
    arms: [Arm; 2],
    r: f64,
) -> Result<(DVec2, [DVec2; 2], [f64; 2]), EditError> {
    let lines = arms.iter().all(|a| matches!(a.run, Run::Line { .. }));
    let curves = if lines { "lines" } else { "curves" };
    let u = [arms[0].dir(corner), arms[1].dir(corner)];
    let alpha = u[0].dot(u[1]).clamp(-1.0, 1.0).acos();
    if !(tolerance::ANGLE..=std::f64::consts::PI - tolerance::ANGLE).contains(&alpha) {
        return Err(invalid(format!(
            "the {curves} are in line: nothing to round"
        )));
    }
    if !(r > 0.0 && r.is_finite()) {
        return Err(invalid("the radius must be positive"));
    }
    let too_large = || too_large(arms);
    let offset = |i: usize| -> Option<Path> {
        let mut n = u[i].perp();
        if n.dot(u[1 - i]) < 0.0 {
            n = -n;
        }
        match arms[i].run {
            Run::Line { dir } => Some(Path::Line(corner + n * r, dir)),
            Run::Circle { center, radius, .. } => {
                let grown = if n.dot(corner - center) > 0.0 {
                    radius + r
                } else {
                    radius - r
                };
                (grown > tolerance::NONE).then_some(Path::Circle(center, grown))
            }
        }
    };
    let (Some(o1), Some(o2)) = (offset(0), offset(1)) else {
        return Err(too_large());
    };
    // Of the places that are both, the one nearest where a fillet between the curves'
    // directions would have its centre.
    let guess = corner + (u[0] + u[1]).normalize() * (r / (alpha / 2.0).sin());
    let c = crossings(o1, o2)
        .into_iter()
        .min_by(|a, b| a.distance(guess).total_cmp(&b.distance(guess)))
        .ok_or_else(too_large)?;
    let t = [arms[0].foot(corner, c), arms[1].foot(corner, c)];
    let along = [arms[0].along(corner, t[0]), arms[1].along(corner, t[1])];
    if along.iter().any(|d| d.is_nan() || *d <= tolerance::SAME) {
        return Err(too_large());
    }
    Ok((c, t, along))
}

/// How near a fillet's tangent point may come to a curve's far end and count as reaching
/// it (the curve is then taken whole).
pub(crate) fn consume_slack(length: f64) -> f64 {
    tolerance::NEAR * length.max(1.0)
}

impl Editor {
    /// The curves that end at point `p`. Anything else using it (an arc's or circle's centre
    /// there, a curve's handle) doesn't make it less of a corner.
    fn curves_ending_at(&self, p: EntityId) -> Vec<EntityId> {
        self.doc
            .users_of(p)
            .filter(|id| {
                self.doc
                    .get(*id)
                    .and_then(|e| e.kind.ends())
                    .is_some_and(|ends| ends.contains(&p))
            })
            .collect()
    }

    /// The curves that make the corner at point `p`: those ending there, less construction
    /// curves when two others are left. A construction line that ends at a corner (one a
    /// fillet kept for what was measured to it, or a centre line drawn to it) doesn't make
    /// it any less a corner of the two solid curves there.
    fn corner_curves(&self, p: EntityId) -> Vec<EntityId> {
        let ending = self.curves_ending_at(p);
        if ending.len() > 2 {
            let solid: Vec<EntityId> = ending
                .iter()
                .copied()
                .filter(|id| {
                    self.doc
                        .get(*id)
                        .is_some_and(|e| e.style != drift_core::LineKind::Construction)
                })
                .collect();
            if solid.len() == 2 {
                return solid;
            }
        }
        ending
    }

    /// The two lines meeting at a corner point (and their far ends), for fillets and
    /// chamfers.
    pub fn corner(&self, p: EntityId) -> Result<[(EntityId, EntityId); 2], EditError> {
        let ending = self.corner_curves(p);
        let [c1, c2] = ending[..] else {
            return Err(not_a_corner(ending.len(), "lines"));
        };
        let line = |id: EntityId| match self.doc.get(id).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => Ok((id, if a == p { b } else { a })),
            _ => Err(invalid(
                "a chamfer joins two lines, and one here isn't a line (Fillet rounds arcs too)",
            )),
        };
        Ok([line(c1)?, line(c2)?])
    }

    /// How a line or an arc runs from its end point `end`: towards its other end.
    pub fn arm(&self, curve: EntityId, end: EntityId) -> Option<Arm> {
        let pos = |id| self.doc.point(id).ok();
        match self.doc.get(curve)?.kind {
            EntityKind::Line { a, b } if a == end || b == end => {
                let (at, far) = (pos(end)?, pos(if a == end { b } else { a })?);
                let length = at.distance(far);
                (length > 0.0).then(|| Arm {
                    run: Run::Line {
                        dir: (far - at) / length,
                    },
                    length,
                })
            }
            EntityKind::Arc {
                center,
                start,
                end: last,
            } if start != last && (start == end || last == end) => {
                let (c, s, e) = (pos(center)?, pos(start)?, pos(last)?);
                let radius = s.distance(c);
                // Read as `arc_shape` reads it everywhere else: ends that meet make a whole
                // turn.
                let sweep = match arc_shape(c, s, e) {
                    Shape::Arc { sweep, .. } => sweep,
                    _ => 0.0,
                };
                (radius > 0.0 && sweep > 0.0).then_some(Arm {
                    // Stored counter-clockwise from its start.
                    run: Run::Circle {
                        center: c,
                        radius,
                        ccw: start == end,
                    },
                    length: radius * sweep,
                })
            }
            _ => None,
        }
    }

    /// The two curves (lines or arcs) meeting at a corner point, and how each runs from it,
    /// for fillets.
    pub fn fillet_corner(&self, p: EntityId) -> Result<[(EntityId, Arm); 2], EditError> {
        let ending = self.corner_curves(p);
        let [c1, c2] = ending[..] else {
            return Err(not_a_corner(ending.len(), "lines or arcs"));
        };
        let arm = |id: EntityId| match self.arm(id, p) {
            Some(arm) => Ok((id, arm)),
            None => Err(invalid(match self.doc.get(id).map(|e| e.kind) {
                Some(EntityKind::Line { .. } | EntityKind::Arc { .. }) => {
                    "one of the curves here has no length"
                }
                _ => "only lines and arcs can be filleted, and one here is another curve",
            })),
        };
        Ok([arm(c1)?, arm(c2)?])
    }

    /// The fillet arc at corner `p` with radius `r`, for previews.
    pub fn fillet_preview(&self, p: EntityId, r: f64) -> Option<Shape> {
        let [(_, a1), (_, a2)] = self.fillet_corner(p).ok()?;
        let (t1, t2, c, ccw) =
            fillet_geometry(self.doc.point(p).ok()?, [a1, a2], r, Reach::Whole).ok()?;
        Some(if ccw {
            arc_shape(c, t1, t2)
        } else {
            arc_shape(c, t2, t1)
        })
    }

    /// Round the corner at point `p` with an arc of radius `r`, tangent to both curves.
    pub fn fillet(&mut self, p: EntityId, r: f64) -> Result<EntityId, EditError> {
        Ok(self.fillet_corners(&[p], r)?[0])
    }

    /// Round each corner with an arc of radius `r` (one undo step: all of them, or none).
    /// What was measured to a corner or along its sides stays (see [`Editor::cut_corner`]).
    pub fn fillet_corners(
        &mut self,
        corners: &[EntityId],
        r: f64,
    ) -> Result<Vec<EntityId>, EditError> {
        self.refuse_owned(corners, crate::walls::Op::Round)?;
        let before = self.constraint_state();
        self.doc.begin();
        let mut made = Vec::new();
        let mut said = Said::default();
        let result = corners.iter().try_for_each(|&p| {
            let arc = self
                .fillet_in(p, r, &mut said)
                .map_err(|e| at_corner(corners, p, e))?;
            made.push(arc);
            Ok(())
        });
        self.finish_reshape(result, "Fillet", &before)?;
        said.tell(&mut self.out);
        Ok(made)
    }

    /// A wall's corner is rounded on its centreline (`on`, a point or curve of it): its faces
    /// round with radii its offsets either side, and the inner one needs some left.
    fn refuse_wall_radius(&self, on: EntityId, r: f64) -> Result<(), EditError> {
        let wall = self.build_at(on).and_then(|h| h.centre());
        if let Some(w) = wall.and_then(|w| self.doc.wall(w)) {
            let (left, right) = w.offsets();
            let face = left.abs().max(right.abs());
            if r <= face + tolerance::TINY_MM {
                return Err(invalid(format!(
                    "a wall's corner needs a radius over {}: its inner face would vanish",
                    self.doc.units().format_length(face)
                )));
            }
        }
        Ok(())
    }

    /// A fillet `arc` re-sized to `r` refused as a new one would be: on a wall, too small for
    /// its faces, or running into an opening.
    fn refuse_refillet(&self, arc: EntityId, f: &FilletInfo, r: f64) -> Result<(), EditError> {
        self.refuse_wall_radius(arc, r)?;
        let (t1, t2, ..) = fillet_geometry(f.corner, f.arms, r, Reach::Short)?;
        self.refuse_opening_cut(f.curves[0], t1, f.corner)?;
        self.refuse_opening_cut(f.curves[1], t2, f.corner)
    }

    /// [`Editor::fillet`] inside an open transaction.
    fn fillet_in(&mut self, p: EntityId, r: f64, said: &mut Said) -> Result<EntityId, EditError> {
        let [(l1, a1), (l2, a2)] = self.fillet_corner(p)?;
        let at = self.doc.point(p).unwrap_or_default();
        self.refuse_wall_radius(p, r)?;
        let (t1, t2, c, ccw) = fillet_geometry(at, [a1, a2], r, Reach::Whole)?;
        // Nor may the round run into an opening.
        self.refuse_opening_cut(l1, t1, at)?;
        self.refuse_opening_cut(l2, t2, at)?;
        let doc_err = |e: drift_core::DocumentError| invalid(e.to_string());
        // On a curve the fillet takes whole, the arc ends on its far end, joining whatever
        // is there.
        let mut kept = Vec::new();
        let mut taken = Vec::new();
        let mut ends = [p; 2];
        for (i, ((curve, arm), t)) in [(l1, a1), (l2, a2)].into_iter().zip([t1, t2]).enumerate() {
            let far = self.far_end(curve, p);
            match far {
                Some(far) if arm.length - arm.along(at, t) <= consume_slack(arm.length) => {
                    ends[i] = far;
                    taken.push((curve, far));
                }
                _ => {
                    ends[i] = self.doc.add_point(t);
                    kept.push((curve, ends[i]));
                }
            }
        }
        let pc = self.doc.add_point(c);
        let (s, e) = if ccw {
            (ends[0], ends[1])
        } else {
            (ends[1], ends[0])
        };
        let a = self.doc.add_arc(pc, s, e).map_err(doc_err)?;
        // The round takes the corner's look (construction stays construction).
        self.doc.copy_look(l1, a);
        self.doc
            .carry_thing(ViewThing::Curve(l1), &[ViewThing::Curve(a)]);
        // and joins the two lines' shapes (#439).
        self.doc.join_figures(&[l1, l2, a]);
        let mut checked = Vec::new();
        if taken.is_empty() {
            self.cut_corner(p, [(l1, ends[0]), (l2, ends[1])])?;
        } else {
            checked = self.take_whole(p, a, &kept, &taken, said)?;
        }
        for (curve, _) in kept {
            self.relate(Constraint::Tangent { a: curve, b: a });
        }
        // Where the arc runs on into the next curve, it stays tangent to it, so it never
        // kinks there whatever the dimensions do later. That may set the arc's size already
        // (a round end between two sides, its height measured): then the radius is driven,
        // a reference that follows the drawing, rather than set twice (which would leave
        // the arc to kink or bulge past the sides once a dimension changes).
        self.keep_independent(checked);
        let radius = self.relate(Constraint::Radius { curve: a, value: r });
        if let Some(radius) = radius.filter(|_| !taken.is_empty())
            && self.settle_dependent(vec![radius], true) > 0
        {
            said.driven += 1;
        }
        Ok(a)
    }

    /// After fillet `arc` at corner `p` takes the curves `taken` whole (each with its far
    /// end, where the arc now ends), inside an open transaction: the curve it keeps, if any,
    /// moves off `p` onto its new end as in [`Editor::cut_corner`]. A leader pointing at a
    /// taken curve moves onto the arc, which is that edge now. When anything is measured or
    /// related to the corner (or anything else uses it), or to a taken curve beyond which
    /// way it runs, or an annotation (a centre line, a sheet dimension, a leader to the
    /// corner) refers to either, the taken curves stay as construction: with the kept
    /// curve they hold the corner where it was, so what was measured to it still means
    /// what it did, and nothing drawn on them is lost. Otherwise they go. Either way the
    /// arc is made tangent to a curve it runs smoothly on into at a far end. That tangency
    /// may set again what is already placed (by the construction curves, or, where two
    /// fillets meet, by the other's), so it is returned, for the caller to keep only if a
    /// solve finds it independent before the arc's radius is set.
    fn take_whole(
        &mut self,
        p: EntityId,
        arc: EntityId,
        kept: &[(EntityId, EntityId)],
        taken: &[(EntityId, EntityId)],
        said: &mut Said,
    ) -> Result<Vec<ConstraintId>, EditError> {
        let skip: Vec<EntityId> = taken.iter().map(|&(curve, _)| curve).collect();
        for &(curve, end) in kept {
            self.keep_side(curve);
            self.replace_end(curve, p, end)?;
        }
        said.moved += self.move_tips_onto(&skip, arc);
        let noted = std::iter::once(p)
            .chain(skip.iter().copied())
            .find_map(|e| self.annotation_on(e));
        let needed = self.doc.is_named(p)
            || self.doc.users_of(p).any(|u| !skip.contains(&u))
            || taken
                .iter()
                .any(|&(curve, _)| self.holds_more_than_its_run(curve))
            || noted.is_some();
        if let Some(name) = noted
            && !said.kept_for.contains(&name)
        {
            said.kept_for.push(name);
        }
        // (Taken, a side is deleted or made construction: the check at commit only sees what
        // is still there.)
        if taken.iter().any(|&(curve, _)| self.is_locked(curve)) {
            return Err(invalid("a side it would use up is on a locked layer"));
        }
        if taken.iter().any(|&(curve, _)| self.doc.is_constant(curve)) {
            return Err(invalid("a side it would use up is a guide"));
        }
        if needed {
            for &(curve, _) in taken {
                self.doc
                    .set_style(curve, drift_core::LineKind::Construction);
            }
            // The corner stays a taken curve's end, and is held on the kept curve (two taken
            // curves hold it between them). Not an automatic relation, as in `cut_corner`.
            if let [(curve, _)] = kept {
                self.doc
                    .add_constraint(Constraint::PointOnCurve {
                        point: p,
                        curve: *curve,
                    })
                    .map_err(|e| invalid(e.to_string()))?;
            }
        } else {
            // One at a time, so what runs through two taken sides (parallel to one that is
            // square to the other) still carries on.
            let mut carried = Vec::new();
            for &curve in &skip {
                for c in self.orientation_through(curve) {
                    carried.extend(self.doc.add_constraint(c).ok());
                }
                self.doc.delete([curve]);
            }
            if self.doc.contains(p) && self.doc.users_of(p).next().is_none() {
                self.doc.delete([p]);
            }
            self.keep_independent(carried);
        }
        let mut joins: Vec<ConstraintId> = taken
            .iter()
            .filter_map(|&(_, far)| self.join_smoothly(arc, far, &skip))
            .collect();
        if needed {
            // The arc leaves a far end along the taken curve kept there as construction:
            // tangent to it, it keeps doing so, so a dimension that later moves that end
            // doesn't swing the arc out past the curve.
            joins.extend(
                taken
                    .iter()
                    .filter_map(|&(curve, far)| self.hug(arc, curve, far)),
            );
        }
        Ok(joins)
    }

    /// Hold `arc` tangent to `curve` (a taken curve kept as construction) at their shared
    /// end point `at`, where the arc leaves along it. The tangency added, if any.
    fn hug(&mut self, arc: EntityId, curve: EntityId, at: EntityId) -> Option<ConstraintId> {
        let (Ok(pos), Some(out), Some(along)) =
            (self.doc.point(at), self.arm(arc, at), self.arm(curve, at))
        else {
            return None;
        };
        (out.dir(pos).perp_dot(along.dir(pos)).abs() < tolerance::ANGLE)
            .then(|| self.relate(Constraint::Tangent { a: curve, b: arc }))
            .flatten()
    }

    /// What line `side`'s orientation relations (horizontal, vertical, parallel and
    /// perpendicular to other lines) hold between the other lines and the axes through it,
    /// for when it goes: two lines both parallel to it are parallel to each other, a line
    /// square to a horizontal side is vertical, and so on. Taken from the first relation
    /// (one to an axis if there is one) to each of the others; whatever the side was square
    /// or parallel to alone only held the side itself.
    fn orientation_through(&self, side: EntityId) -> Vec<Constraint> {
        #[derive(Clone, Copy)]
        enum Toward {
            /// An axis: horizontal (true) or vertical.
            Axis(bool),
            Line(EntityId),
        }
        // Each partner, and whether the side is square to it.
        let mut partners: Vec<(Toward, bool)> = self
            .doc
            .constraints_on(side)
            .filter_map(|id| match self.doc.constraint(id).copied()? {
                Constraint::Horizontal { line } if line == side => {
                    Some((Toward::Axis(true), false))
                }
                Constraint::Vertical { line } if line == side => Some((Toward::Axis(false), false)),
                Constraint::Parallel { a, b } if (a == side) != (b == side) => {
                    Some((Toward::Line(if a == side { b } else { a }), false))
                }
                Constraint::Perpendicular { a, b } if (a == side) != (b == side) => {
                    Some((Toward::Line(if a == side { b } else { a }), true))
                }
                _ => None,
            })
            .collect();
        partners.sort_by_key(|(t, _)| !matches!(t, Toward::Axis(_)));
        let Some(&(anchor, anchor_square)) = partners.first() else {
            return Vec::new();
        };
        partners[1..]
            .iter()
            .filter_map(|&(toward, square)| {
                let square = square != anchor_square;
                match (anchor, toward) {
                    (Toward::Axis(horizontal), Toward::Line(line)) => {
                        Some(if horizontal != square {
                            Constraint::Horizontal { line }
                        } else {
                            Constraint::Vertical { line }
                        })
                    }
                    (Toward::Line(a), Toward::Line(b)) if a != b => Some(if square {
                        Constraint::Perpendicular { a, b }
                    } else {
                        Constraint::Parallel { a, b }
                    }),
                    _ => None,
                }
            })
            .collect()
    }

    /// Of the relations `added` (met as drawn), keep those the rest don't already imply, as
    /// a solve judges it, and take off the others, so carrying a relation on never leaves
    /// the drawing over-defined.
    fn keep_independent(&mut self, added: Vec<ConstraintId>) {
        self.settle_dependent(added, false);
    }

    /// [`Editor::keep_independent`], but with `drive` a dimension the rest already imply is
    /// made driven (a reference) instead of taken off. How many were implied.
    fn settle_dependent(&mut self, added: Vec<ConstraintId>, drive: bool) -> usize {
        let added: Vec<(ConstraintId, Constraint)> = added
            .into_iter()
            .filter_map(|id| Some((id, *self.doc.constraint(id)?)))
            .collect();
        if added.is_empty() {
            return 0;
        }
        for (id, _) in &added {
            self.doc.remove_constraint(*id);
        }
        let lowering = self.lowering();
        let seeds: Vec<EntityId> = added.iter().flat_map(|(_, c)| c.entities()).collect();
        let scope = std::rc::Rc::new(drift_solver::connected_with(
            &self.doc,
            seeds,
            lowering.as_deref(),
        ));
        let solved = |doc: &drift_core::Document| {
            drift_solver::solve(
                &mut doc.clone(),
                &drift_solver::SolveOptions {
                    analyze: true,
                    scope: Some(scope.clone()),
                    lowering: lowering.clone(),
                    ..Default::default()
                },
            )
        };
        let base = solved(&self.doc).dependent_equations;
        let mut implied = 0;
        for (_, c) in added {
            let Ok(id) = self.doc.add_constraint(c) else {
                continue;
            };
            let report = solved(&self.doc);
            if report.dependent_equations > base
                || report.redundant.contains(&id)
                || report.conflicts.contains(&id)
            {
                implied += 1;
                if !(drive && c.is_dimension() && self.doc.set_driven(id, true).is_ok()) {
                    self.doc.remove_constraint(id);
                }
            }
        }
        implied
    }

    /// The name of an annotation (in the model, or on a sheet) that refers to `e`, if any.
    fn annotation_on(&self, e: EntityId) -> Option<&'static str> {
        self.doc
            .annotations()
            .find(|(_, a)| a.entities().contains(&e))
            .map(|(_, a)| a.type_name())
            .or_else(|| {
                self.doc.sheets().find_map(|(_, s)| {
                    s.annotations
                        .values()
                        .find(|a| a.entities().contains(&e))
                        .map(|a| a.type_name())
                })
            })
    }

    /// Whether anything is measured or related to line or arc `curve` beyond which way it
    /// runs (horizontal, vertical, parallel or perpendicular to another line) and its
    /// tangency to a curve it joins end to end.
    fn holds_more_than_its_run(&self, curve: EntityId) -> bool {
        let kind = |id: EntityId| self.doc.get(id).map(|e| e.kind);
        let joins = |other: EntityId| match (kind(curve), kind(other)) {
            (Some(a), Some(b)) => a.shared_end(&b).is_some(),
            _ => false,
        };
        self.doc
            .measurements()
            .any(|(_, m)| m.entities().any(|e| e == curve))
            || self
                .doc
                .constraints_on(curve)
                .any(|id| match self.doc.constraint(id).copied() {
                    Some(
                        Constraint::Horizontal { .. }
                        | Constraint::Vertical { .. }
                        | Constraint::Parallel { .. }
                        | Constraint::Perpendicular { .. },
                    )
                    | None => false,
                    Some(Constraint::Tangent { a, b }) => !joins(if a == curve { b } else { a }),
                    Some(_) => true,
                })
    }

    /// Hold `arc` tangent to the one other line or arc (not one of `skip`) that ends at its
    /// end point `at`, where the two run smoothly on from one to the other. The tangency
    /// added, if any.
    fn join_smoothly(
        &mut self,
        arc: EntityId,
        at: EntityId,
        skip: &[EntityId],
    ) -> Option<ConstraintId> {
        let others: Vec<EntityId> = self
            .curves_ending_at(at)
            .into_iter()
            .filter(|c| *c != arc && !skip.contains(c))
            .collect();
        let [next] = others[..] else {
            return None;
        };
        let (Ok(pos), Some(out), Some(on)) =
            (self.doc.point(at), self.arm(arc, at), self.arm(next, at))
        else {
            return None;
        };
        let (u, w) = (out.dir(pos), on.dir(pos));
        let related = self.doc.constraints_on(arc).any(|id| {
            matches!(self.doc.constraint(id), Some(Constraint::Tangent { a, b })
                if (*a == next && *b == arc) || (*a == arc && *b == next))
        });
        if u.perp_dot(w).abs() < tolerance::ANGLE && u.dot(w) < 0.0 && !related {
            self.relate(Constraint::Tangent { a: next, b: arc })
        } else {
            None
        }
    }

    /// The other end of line or arc `curve` from its end point `end`.
    fn far_end(&self, curve: EntityId, end: EntityId) -> Option<EntityId> {
        match self.doc.get(curve)?.kind {
            EntityKind::Line { a, b }
            | EntityKind::Arc {
                start: a, end: b, ..
            } => {
                if a == end {
                    Some(b)
                } else if b == end {
                    Some(a)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Move the two curves meeting at corner `p` off it, onto their new ends (a fillet's or
    /// a chamfer's), inside an open transaction. What measured a side from end to end
    /// measures it to the corner instead (a midpoint, an equal length); and the corner, when
    /// anything is measured to it or related to it, stays as a construction point held
    /// where the two curves cross (#238). Otherwise it goes.
    fn cut_corner(
        &mut self,
        p: EntityId,
        arms: [(EntityId, EntityId); 2],
    ) -> Result<(), EditError> {
        for (arm, _) in arms {
            self.keep_side(arm);
        }
        for (arm, end) in arms {
            self.replace_end(arm, p, end)?;
        }
        if self.doc.users_of(p).next().is_none() && !self.doc.is_named(p) {
            self.doc.delete([p]);
            return Ok(());
        }
        if self.doc.users_of(p).next().is_none() {
            self.doc.set_style(p, drift_core::LineKind::Construction);
        }
        // Not an automatic relation: what is kept on the corner means nothing without it.
        self.doc
            .add_constraint(Constraint::Corner {
                point: p,
                a: arms[0].0,
                b: arms[1].0,
            })
            .map_err(|e| invalid(e.to_string()))?;
        Ok(())
    }

    /// Before line `side` is cut short at one end: a midpoint relation on it, or its length
    /// kept equal to another line's, becomes the same between its present end points, so it
    /// holds the side as it was drawn (corner to corner) rather than what is left of it.
    fn keep_side(&mut self, side: EntityId) {
        let ends = |doc: &drift_core::Document, id: EntityId| match doc.get(id).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => Some((a, b)),
            _ => None,
        };
        let Some((a, b)) = ends(&self.doc, side) else {
            return;
        };
        let kept: Vec<(ConstraintId, Constraint)> = self
            .doc
            .constraints_on(side)
            .filter_map(|id| {
                let c = match *self.doc.constraint(id)? {
                    Constraint::Midpoint { point, line } if line == side => {
                        Constraint::MidpointOf { point, a, b }
                    }
                    Constraint::Equal { a: x, b: y } if x == side || y == side => {
                        let other = if x == side { y } else { x };
                        let (c, d) = ends(&self.doc, other)?;
                        if x == side {
                            Constraint::EqualDistance { a, b, c, d }
                        } else {
                            Constraint::EqualDistance {
                                a: c,
                                b: d,
                                c: a,
                                d: b,
                            }
                        }
                    }
                    _ => return None,
                };
                Some((id, c))
            })
            .collect();
        for (id, c) in kept {
            let _ = self.doc.set_constraint(id, c);
        }
    }

    /// The one line that meets curve `of` at its end point `tip` (nothing else may use the
    /// point): the line, where `tip` is, and where the line's other end is.
    fn line_at_end(&self, of: EntityId, tip: EntityId) -> Option<(EntityId, DVec2, DVec2)> {
        let mut others = self.doc.users_of(tip).filter(|u| *u != of);
        let line = others.next()?;
        if others.next().is_some() {
            return None;
        }
        let EntityKind::Line { a, b } = self.doc.get(line)?.kind else {
            return None;
        };
        let far = if a == tip { b } else { a };
        Some((line, self.doc.point(tip).ok()?, self.doc.point(far).ok()?))
    }

    /// The chamfer a line is, if it is one: a line whose ends each join one other line, the
    /// two of which would meet at a corner beyond it. `legs` are how far it cuts along each.
    pub fn chamfer_at(&self, cut: EntityId) -> Option<ChamferInfo> {
        let EntityKind::Line { a, b } = self.doc.get(cut)?.kind else {
            return None;
        };
        let ((line1, t1, far1), (line2, t2, far2)) =
            (self.line_at_end(cut, a)?, self.line_at_end(cut, b)?);
        let (l1, l2) = (far1.distance(t1), far2.distance(t2));
        if line1 == line2 || l1 <= 0.0 || l2 <= 0.0 {
            return None;
        }
        let (u1, u2) = ((far1 - t1) / l1, (far2 - t2) / l2);
        // Where the two lines meet, behind both ends of the cut.
        let x = intersect::line_line(t1, u1, t2, u2)?;
        let corner = x.at;
        let legs = [-x.t[0], -x.t[1]];
        if legs[0] <= tolerance::SAME || legs[1] <= tolerance::SAME {
            return None;
        }
        Some(ChamferInfo {
            corner,
            far: [far1, far2],
            lines: [line1, line2],
            ends: [a, b],
            legs,
        })
    }

    /// The cut a chamfer would be at distances `d1` / `d2` from its corner, for previews.
    pub fn rechamfer_preview(&self, cut: EntityId, d1: f64, d2: f64) -> Option<Shape> {
        let c = self.chamfer_at(cut)?;
        let fits = |d: f64, far: DVec2| d > 0.0 && d < far.distance(c.corner);
        (fits(d1, c.far[0]) && fits(d2, c.far[1])).then(|| Shape::Line {
            a: c.corner + (c.far[0] - c.corner).normalize() * d1,
            b: c.corner + (c.far[1] - c.corner).normalize() * d2,
        })
    }

    /// Give a chamfer new distances (one undo step): its ends slide along their lines, which
    /// keep their directions.
    pub fn rechamfer(&mut self, cut: EntityId, d1: f64, d2: f64) -> Result<(), EditError> {
        let Some(c) = self.chamfer_at(cut) else {
            return Err(invalid("that line isn't a chamfer between two lines"));
        };
        let Some(Shape::Line { a, b }) = self.rechamfer_preview(cut, d1, d2) else {
            return Err(invalid(
                "the distances must be positive and shorter than the lines",
            ));
        };
        self.doc.begin();
        let _ = self.doc.set_point(c.ends[0], a);
        let _ = self.doc.set_point(c.ends[1], b);
        let dragged: Vec<Param> = c.ends.iter().flat_map(|p| Param::point(*p)).collect();
        let report = self.solve(&dragged);
        let held = [(c.ends[0], a), (c.ends[1], b)].iter().all(|(id, at)| {
            self.doc
                .point(*id)
                .is_ok_and(|p| p.distance(*at) <= tolerance::NEAR * d1.max(d2).max(1.0))
        });
        let result = if self.new_conflicts(&report) || !held {
            Err(EditError::Conflict)
        } else {
            Ok(())
        };
        self.finish(result, "Chamfer size")
    }

    /// Put the sharp corner back where a fillet or a chamfer is: the two lines run on to
    /// where they meet, and the arc or cut goes (one undo step).
    pub fn remove_corner_cut(&mut self, cut: EntityId) -> Result<(), EditError> {
        let (corner, lines, ends, label) = if let Some(f) = self.fillet_at(cut) {
            (f.corner, f.curves, f.ends, "Remove fillet")
        } else if let Some(c) = self.chamfer_at(cut) {
            (c.corner, c.lines, c.ends, "Remove chamfer")
        } else {
            return Err(invalid(
                "that isn't a fillet or a chamfer between two lines",
            ));
        };
        // The corner the fillet or chamfer kept, held where the lines cross (#238).
        let kept = self.doc.constraints().find_map(|(id, c)| match *c {
            Constraint::Corner { point, a, b }
                if (a == lines[0] && b == lines[1]) || (a == lines[1] && b == lines[0]) =>
            {
                Some((id, point))
            }
            _ => None,
        });
        self.doc.begin();
        let result = (|| -> Result<(), EditError> {
            let p = match kept {
                Some((relation, point)) => {
                    self.doc.remove_constraint(relation);
                    let _ = self.doc.set_point(point, corner);
                    self.doc.set_style(point, drift_core::LineKind::Solid);
                    point
                }
                None => self.doc.add_point(corner),
            };
            self.replace_end(lines[0], ends[0], p)?;
            self.replace_end(lines[1], ends[1], p)?;
            for line in lines {
                self.whole_side(line);
            }
            // The arc's centre goes with it; its ends are now unused.
            let centre = match self.doc.get(cut).map(|e| e.kind) {
                Some(EntityKind::Arc { center, .. }) => Some(center),
                _ => None,
            };
            // The lines meet again: fills of the corner keep their area.
            self.release_from_fills(cut);
            self.doc.delete([cut]);
            for point in ends.into_iter().chain(centre) {
                self.doc.remove_if_orphaned(point);
            }
            Ok(())
        })();
        self.selection.remove(&cut);
        self.finish(result, label)
    }

    /// After line `side` runs to its corner again: what [`Editor::keep_side`] measured
    /// between its end points measures the line itself again.
    fn whole_side(&mut self, side: EntityId) {
        let ends = |doc: &drift_core::Document, id: EntityId| match doc.get(id).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => Some([a, b]),
            _ => None,
        };
        let Some(own) = ends(&self.doc, side) else {
            return;
        };
        let is =
            |pair: [EntityId; 2], line: [EntityId; 2]| pair == line || pair == [line[1], line[0]];
        // The lines a point pair is the ends of.
        let line_of = |doc: &drift_core::Document, pair: [EntityId; 2]| {
            doc.users_of(pair[0])
                .find(|l| ends(doc, *l).is_some_and(|e| is(pair, e)))
        };
        let back: Vec<(ConstraintId, Constraint)> = self
            .doc
            .constraints_on(own[0])
            .filter_map(|id| {
                let c = match *self.doc.constraint(id)? {
                    Constraint::MidpointOf { point, a, b } if is([a, b], own) => {
                        Constraint::Midpoint { point, line: side }
                    }
                    Constraint::EqualDistance { a, b, c, d } => {
                        let (x, y) = (line_of(&self.doc, [a, b])?, line_of(&self.doc, [c, d])?);
                        if x != side && y != side {
                            return None;
                        }
                        Constraint::Equal { a: x, b: y }
                    }
                    _ => return None,
                };
                Some((id, c))
            })
            .collect();
        for (id, c) in back {
            let _ = self.doc.set_constraint(id, c);
        }
    }

    /// The one line or arc that meets curve `of` at its end point `tip` (nothing else may use
    /// the point), and how it runs from there.
    fn curve_at_end(&self, of: EntityId, tip: EntityId) -> Option<(EntityId, Arm)> {
        let mut others = self.doc.users_of(tip).filter(|u| *u != of);
        let curve = others.next()?;
        if others.next().is_some() {
            return None;
        }
        Some((curve, self.arm(curve, tip)?))
    }

    /// The fillet an arc is, if it is one: an arc whose ends each join one line or arc,
    /// tangent to it. The corner is where those would meet, run on back past the arc.
    pub fn fillet_at(&self, arc: EntityId) -> Option<FilletInfo> {
        let EntityKind::Arc { center, start, end } = self.doc.get(arc)?.kind else {
            return None;
        };
        let c = self.doc.point(center).ok()?;
        let ((curve1, a1), (curve2, a2)) =
            (self.curve_at_end(arc, start)?, self.curve_at_end(arc, end)?);
        let (t1, t2) = (self.doc.point(start).ok()?, self.doc.point(end).ok()?);
        let radius = t1.distance(c);
        if curve1 == curve2 || radius <= 0.0 {
            return None;
        }
        // Tangent at both ends (to a tolerance that survives a solve).
        let tangent = |t: DVec2, a: &Arm| ((t - c) / radius).dot(a.dir(t)).abs() < tolerance::ANGLE;
        if !tangent(t1, &a1) || !tangent(t2, &a2) {
            return None;
        }
        // The arms from a corner behind both tangent points: the same curves, further back.
        let from = |corner: DVec2, t: DVec2, a: Arm| -> Option<Arm> {
            let run = a.run;
            let back = Arm {
                run,
                length: f64::INFINITY,
            }
            .along(corner, t);
            let whole = match a.run {
                Run::Line { .. } => f64::INFINITY,
                Run::Circle { radius, .. } => TAU * radius,
            };
            (back > tolerance::SAME && back + a.length < whole).then_some(Arm {
                run,
                length: back + a.length,
            })
        };
        let middle = (t1 + t2) * 0.5;
        let (corner, arms) = crossings(a1.path(t1), a2.path(t2))
            .into_iter()
            .filter_map(|k| Some((k, [from(k, t1, a1)?, from(k, t2, a2)?])))
            .min_by(|(k1, _), (k2, _)| k1.distance(middle).total_cmp(&k2.distance(middle)))?;
        Some(FilletInfo {
            corner,
            arms,
            curves: [curve1, curve2],
            ends: [start, end],
            center,
            radius,
        })
    }

    /// The arc a fillet would be at radius `r`, for previews.
    pub fn refillet_preview(&self, arc: EntityId, r: f64) -> Option<Shape> {
        let f = self.fillet_at(arc)?;
        let (t1, t2, c, _) = fillet_geometry(f.corner, f.arms, r, Reach::Short).ok()?;
        // The arc keeps its direction: its start stays on the first line.
        Some(arc_shape(c, t1, t2))
    }

    /// Resize a fillet in place, inside an open transaction: its ends slide along their
    /// lines and its centre along the bisector, so the lines keep their directions and
    /// nothing else has to move. A radius dimension on it takes the new value. False, with
    /// nothing changed, if it isn't a fillet, the radius doesn't fit, or relations hold it.
    pub fn drag_fillet(&mut self, arc: EntityId, r: f64) -> bool {
        let Some(f) = self.fillet_at(arc) else {
            return false;
        };
        let Ok((t1, t2, c, _)) = fillet_geometry(f.corner, f.arms, r, Reach::Short) else {
            return false;
        };
        if self.refuse_refillet(arc, &f, r).is_err() {
            return false;
        }
        let points = [(f.ends[0], t1), (f.ends[1], t2), (f.center, c)];
        let before: Vec<(EntityId, DVec2)> = points
            .iter()
            .filter_map(|(id, _)| Some((*id, self.doc.point(*id).ok()?)))
            .collect();
        // A driving radius or diameter dimension follows.
        let sized: Vec<(drift_core::ConstraintId, Constraint)> = self
            .doc
            .constraints_on(arc)
            .filter(|id| !self.doc.is_driven(*id))
            .filter_map(|id| Some((id, *self.doc.constraint(id)?)))
            .filter(|(_, k)| matches!(k, Constraint::Radius { .. } | Constraint::Diameter { .. }))
            .collect();
        for (id, at) in points {
            let _ = self.doc.set_point(id, at);
        }
        for (id, k) in &sized {
            let value = if matches!(k, Constraint::Diameter { .. }) {
                2.0 * r
            } else {
                r
            };
            let _ = self.doc.set_constraint(*id, k.with_value(value));
        }
        let dragged: Vec<Param> = points
            .iter()
            .flat_map(|(id, _)| Param::point(*id))
            .collect();
        let report = self.solve(&dragged);
        let held = points.iter().all(|(id, at)| {
            self.doc
                .point(*id)
                .is_ok_and(|p| p.distance(*at) <= tolerance::NEAR * r.max(1.0))
        });
        let ok = !self.new_conflicts(&report) && held;
        if !ok {
            for (id, at) in before {
                let _ = self.doc.set_point(id, at);
            }
            for (id, k) in sized {
                let _ = self.doc.set_constraint(id, k);
            }
            self.solve(&dragged);
        }
        self.index.update(&self.doc);
        self.follow_arrays_live();
        ok
    }

    /// Before a radius or diameter dimension on a fillet is solved for: put the fillet where
    /// that radius has it (ends along their lines, centre on the bisector), inside the open
    /// transaction. The solve then has nothing to move, where it would otherwise be free to
    /// swing the lines. Does nothing for other curves, or a radius the lines have no room for,
    /// or a fillet whose centre more than the fillet holds (#678): a relation on the centre, a
    /// round concentric or coradial with it, or another curve about the same centre (not one an
    /// offset or a wall makes from it). Moved
    /// into the corner, its centre would take that geometry along (a concentric arc and the
    /// lines tangent to it); left where it is, the typed size keeps it there and only the
    /// fillet's own lines move, by the change.
    pub(crate) fn settle_fillet(&mut self, sized: &Constraint) {
        let (arc, r) = match *sized {
            Constraint::Radius { curve, value } => (curve, value),
            Constraint::Diameter { curve, value } => (curve, value / 2.0),
            _ => return,
        };
        let Some(f) = self.fillet_at(arc) else {
            return;
        };
        // (What walls and offsets make follows its source and holds nothing: an offset's
        // round about the same centre is made again from this one.)
        let made = (self.doc.has_walls() || self.doc.has_offsets() || self.doc.has_arrays())
            .then(|| self.wall_owners());
        let follows = |e: EntityId| made.as_ref().is_some_and(|m| m.generated(e));
        let centre_held = self.doc.constraints_on(f.center).next().is_some()
            || self.doc.users_of(f.center).any(|e| e != arc && !follows(e))
            || self.doc.constraints_on(arc).any(|id| {
                matches!(
                    self.doc.constraint(id),
                    Some(Constraint::Concentric { .. } | Constraint::Coradial { .. })
                )
            });
        if centre_held {
            return;
        }
        if let Ok((t1, t2, c, _)) = fillet_geometry(f.corner, f.arms, r, Reach::Short) {
            for (id, at) in [(f.ends[0], t1), (f.ends[1], t2), (f.center, c)] {
                let _ = self.doc.set_point(id, at);
            }
        }
    }

    /// Give a fillet a new radius (one undo step). See [`Editor::drag_fillet`].
    pub fn refillet(&mut self, arc: EntityId, r: f64) -> Result<(), EditError> {
        let Some(f) = self.fillet_at(arc) else {
            return Err(invalid("that arc isn't a fillet between two curves"));
        };
        fillet_geometry(f.corner, f.arms, r, Reach::Short)?;
        self.refuse_refillet(arc, &f, r)?;
        self.doc.begin();
        let result = if self.drag_fillet(arc, r) {
            Ok(())
        } else {
            Err(EditError::Conflict)
        };
        self.finish(result, "Fillet radius")
    }

    /// Replace a line's or an arc's end point `from` with `to`.
    fn replace_end(
        &mut self,
        line: EntityId,
        from: EntityId,
        to: EntityId,
    ) -> Result<(), EditError> {
        let kind = match self.doc.get(line).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) if a == from => EntityKind::Line { a: to, b },
            Some(EntityKind::Line { a, .. }) => EntityKind::Line { a, b: to },
            Some(EntityKind::Arc { center, start, end }) if start == from => EntityKind::Arc {
                center,
                start: to,
                end,
            },
            Some(EntityKind::Arc { center, start, .. }) => EntityKind::Arc {
                center,
                start,
                end: to,
            },
            _ => return Err(invalid("not a line or an arc")),
        };
        self.doc
            .set_entity_kind(line, kind)
            .map_err(|e| invalid(e.to_string()))
    }

    /// The chamfer line at corner `p` (distances along each line), for previews.
    pub fn chamfer_preview(&self, p: EntityId, d1: f64, d2: f64) -> Option<Shape> {
        let [(_, o1), (_, o2)] = self.corner(p).ok()?;
        let at = self.doc.point(p).ok()?;
        let (q1, q2) = (self.doc.point(o1).ok()?, self.doc.point(o2).ok()?);
        (d1 > 0.0 && d2 > 0.0 && d1 < q1.distance(at) && d2 < q2.distance(at)).then(|| {
            Shape::Line {
                a: at + (q1 - at).normalize() * d1,
                b: at + (q2 - at).normalize() * d2,
            }
        })
    }

    /// Cut the corner at point `p` with a line, `d1` / `d2` along the two lines.
    pub fn chamfer(&mut self, p: EntityId, d1: f64, d2: f64) -> Result<EntityId, EditError> {
        Ok(self.chamfer_corners(&[p], d1, d2)?[0])
    }

    /// Cut each corner with a line, `d1` / `d2` along its two lines (one undo step: all of
    /// them, or none).
    pub fn chamfer_corners(
        &mut self,
        corners: &[EntityId],
        d1: f64,
        d2: f64,
    ) -> Result<Vec<EntityId>, EditError> {
        self.refuse_owned(corners, crate::walls::Op::Round)?;
        let before = self.constraint_state();
        self.doc.begin();
        let mut made = Vec::new();
        let result = corners.iter().try_for_each(|&p| {
            let cut = self
                .chamfer_in(p, d1, d2)
                .map_err(|e| at_corner(corners, p, e))?;
            made.push(cut);
            Ok(())
        });
        self.finish_reshape(result, "Chamfer", &before)?;
        Ok(made)
    }

    /// [`Editor::chamfer`] inside an open transaction.
    fn chamfer_in(&mut self, p: EntityId, d1: f64, d2: f64) -> Result<EntityId, EditError> {
        let [(l1, _), (l2, _)] = self.corner(p)?;
        let Some(Shape::Line { a, b }) = self.chamfer_preview(p, d1, d2) else {
            return Err(invalid(
                "the distances must be positive and shorter than the lines",
            ));
        };
        // A cut through a wall's opening is refused, as a fillet's is.
        let at = self.doc.point(p).unwrap_or_default();
        self.refuse_opening_cut(l1, a, at)?;
        self.refuse_opening_cut(l2, b, at)?;
        let (p1, p2) = (self.doc.add_point(a), self.doc.add_point(b));
        self.cut_corner(p, [(l1, p1), (l2, p2)])?;
        let cut = self
            .doc
            .add_line(p1, p2)
            .map_err(|e| invalid(e.to_string()))?;
        // The cut takes the corner's look (construction stays construction).
        self.doc.copy_look(l1, cut);
        self.doc
            .carry_thing(ViewThing::Curve(l1), &[ViewThing::Curve(cut)]);
        self.doc.join_figures(&[l1, l2, cut]);
        Ok(cut)
    }
}
