//! Solving and committing: the solver scope of an edit, undo/redo, and the moves and
//! turns that go through the solver.

use super::*;
use crate::walls::TeedEnd;

/// What a line's length weighs in an edit's solve against its direction and the arcs' radii,
/// where they can't all be met (see [`Editor::kept_shapes`]): a line keeps its direction
/// first. (Weights, not a strict order: where a length must change, its direction and the
/// radii beside it give way by about this share of the change, micrometres in a change of
/// millimetres.)
const LENGTH_YIELD: f64 = 1e-3;

/// What the lengths of the lines a new relation names weigh against
/// the rest's lengths (see [`Editor::kept_shapes`]): the named take up the change.
const NAMED_YIELD: f64 = 1e-3;

/// The shapes an edit's solve keeps where the relations leave room (see
/// [`Editor::kept_shapes`]), as the solver takes them.
#[derive(Default)]
pub(crate) struct KeptShapes {
    pub lengths: HashMap<EntityId, f64>,
    pub length_ranks: HashMap<EntityId, f64>,
    /// The sides of angles about a point (see [`Editor::kept_spans`]).
    pub spans: Vec<([EntityId; 2], f64, f64)>,
    /// As before the audit's PR 6 (see [`drift_solver::SolveOptions::shapes_as_before`]).
    pub as_before: bool,
    pub directions: HashMap<EntityId, DVec2>,
    pub radii: HashMap<EntityId, f64>,
}

impl Editor {
    /// The entities a drag of `ids` can move (cached while the make-up is unchanged: see
    /// [`drag_scope_and_parts`](Self::drag_scope_and_parts)).
    pub(crate) fn drag_scope(
        &self,
        ids: &[EntityId],
    ) -> std::rc::Rc<std::collections::HashSet<EntityId>> {
        self.drag_scope_and_parts(ids).0
    }

    /// [`drag_scope`](Self::drag_scope), and the same split into the parts nothing joins to
    /// one another. Kept while the drawing's make-up apart from fills is the same
    /// ([`Document::make_up`](drift_core::Document::make_up)): what joins what is the entities'
    /// points and the relations (walls' lowered ones too), none of it a fill, so a drag that
    /// carries a hatch along (rewriting it every frame) keeps it.
    pub(crate) fn drag_scope_and_parts(
        &self,
        ids: &[EntityId],
    ) -> (std::rc::Rc<std::collections::HashSet<EntityId>>, DragParts) {
        let structure = self.doc.make_up();
        if let Some((key, s, scope, parts)) = &*self.drag_scope.borrow()
            && key == ids
            && *s == structure
            // Still the same geometry: a move that let go of shared points and was then
            // applied again from the original geometry has new points, in the same number.
            && self
                .doc
                .defining_points(ids.iter().copied())
                .iter()
                .all(|p| scope.contains(p))
        {
            return (scope.clone(), parts.clone());
        }
        let parts: Vec<std::rc::Rc<std::collections::HashSet<EntityId>>> =
            drift_solver::connected_parts_with(
                &self.doc,
                ids.iter().copied(),
                self.lowering().as_deref(),
            )
            .into_iter()
            .map(|part| part.into_iter().collect())
            .map(|part| match self.doc.has_links() {
                true => self.without_other_targets(part, ids),
                false => part,
            })
            .map(std::rc::Rc::new)
            .collect();
        let scope: std::rc::Rc<std::collections::HashSet<EntityId>> =
            std::rc::Rc::new(parts.iter().flat_map(|p| p.iter().copied()).collect());
        let parts = std::rc::Rc::new(parts);
        *self.drag_scope.borrow_mut() =
            Some((ids.to_vec(), structure, scope.clone(), parts.clone()));
        (scope, parts)
    }

    pub(crate) fn solve_in(
        &mut self,
        dragged: &[Param],
        scope: std::rc::Rc<std::collections::HashSet<EntityId>>,
    ) -> SolveReport {
        let options = SolveOptions {
            dragged: dragged.to_vec(),
            scope: Some(scope),
            lowering: self.lowering(),
            ..Default::default()
        };
        drift_solver::solve(&mut self.doc, &options)
    }

    /// Solve with `dragged` held where they are, and no shape kept: what a drag of a circle's
    /// radius or of an offset's side solves each step ([`drag_radius`](Self::drag_radius),
    /// [`drag_offset`](Self::drag_offset)). An edit's solve is
    /// [`solve_commit`](Self::solve_commit).
    pub(crate) fn solve(&mut self, dragged: &[Param]) -> SolveReport {
        let options = SolveOptions {
            dragged: dragged.to_vec(),
            lowering: self.lowering(),
            ..Default::default()
        };
        let held = self.held_shapes(&dragged.iter().map(|p| p.entity()).collect());
        let mut report = drift_solver::solve(&mut self.doc, &options);
        self.keep_held_shapes(&held, &mut report);
        report
    }

    /// An edit's solve: the relations met, and every shape kept where they leave room (see
    /// [`kept_shapes`](Self::kept_shapes)). From geometry where the relations already hold
    /// (the commit after a drag, or after a relation's own solve) it takes no step.
    ///
    /// What is drawn on a linked view's guides is left out while they are about to move (see
    /// [`solve_commit_linked`](Self::solve_commit_linked)).
    pub(crate) fn solve_commit(&mut self) -> SolveReport {
        self.links_waiting.clear();
        if self.doc.has_links() {
            return self.solve_commit_linked();
        }
        self.solve_commit_in(None, None, &HashSet::new())
    }

    /// [`solve_commit`](Self::solve_commit) of `scope` alone (closed: see
    /// [`SolveOptions::scope`]) and its `relations`, or of the whole drawing. The lines `turned`
    /// aren't kept as they are.
    pub(super) fn solve_commit_in(
        &mut self,
        scope: Option<std::rc::Rc<HashSet<EntityId>>>,
        relations: Option<std::rc::Rc<drift_solver::Relations>>,
        turned: &HashSet<EntityId>,
    ) -> SolveReport {
        let mut kept = self.kept_shapes(&HashSet::new());
        for id in turned {
            kept.directions.remove(id);
            kept.lengths.remove(id);
        }
        let options = SolveOptions {
            lowering: self.lowering(),
            lengths: kept.lengths,
            length_ranks: kept.length_ranks,
            spans: kept.spans,
            shapes_as_before: kept.as_before,
            directions: kept.directions,
            radii: kept.radii,
            scope,
            relations,
            ..Default::default()
        };
        drift_solver::solve(&mut self.doc, &options)
    }

    /// The shapes an edit's solve keeps where the relations leave room, as the geometry
    /// stands (the audit's PR 6, #350). The solver meets the relations first and only then,
    /// among their solutions, comes as near these as it can, so a relation that sets a size
    /// or turns a line changes it, and nothing changes that it leaves free:
    /// - every arc and circle keeps its radius, and every line its direction (the sketch
    ///   stays square);
    /// - a line keeps its length where keeping it moves nothing else: where it hangs from the
    ///   rest (an end no other curve and no relation uses, as in a drag). A line between two
    ///   ends the rest of the sketch holds keeps its direction and stretches along itself where
    ///   they part (a dimension typed on an outline's side moves the side across and stretches
    ///   the two beside it), rather than carry the rest of the sketch along to keep its length:
    ///   a relation moves what it relates, not the whole sketch;
    /// - geometry a new relation names (`turning`) takes up its change by moving and turning:
    ///   its lines keep their lengths but not their directions (a line made parallel to another
    ///   turns, and neither stretches), and its arcs take up the change in their radii (a
    ///   fillet made concentric with a round grows inside lines that stay square, #75);
    /// - a size a dimension sets is the dimension's, not a preference.
    ///
    /// Where they can't all be met, a length ranks below a direction or a radius
    /// ([`LENGTH_YIELD`]), and a length of what the relation names lower still
    /// ([`NAMED_YIELD`]). What a solve holds where it is (the active element, carried) ranks
    /// above all of these.
    pub(crate) fn kept_shapes(&self, turning: &HashSet<EntityId>) -> KeptShapes {
        let mut kept = KeptShapes::default();
        // Only what the relations reach (through shared points and relations) can move in an
        // edit's solve: the rest of a big drawing (imported linework, say) is left out, which
        // changes nothing but what the solve has to look through.
        let reached = self.related_reach();
        let curves: Vec<(EntityId, EntityKind)> = reached
            .iter()
            .filter_map(|id| self.doc.get(*id).map(|e| (*id, e.kind)))
            .filter(|(_, kind)| !kind.is_point())
            .collect();
        // How many curves use each point, and which points relations name: a line with an
        // end used by it alone, and by no relation, hangs.
        let mut uses: HashMap<EntityId, usize> = HashMap::new();
        for (_, kind) in &curves {
            for p in kind.points() {
                *uses.entry(p).or_default() += 1;
            }
        }
        let related: HashSet<EntityId> = self
            .doc
            .constraints()
            .flat_map(|(_, c)| c.entities().collect::<Vec<_>>())
            .collect();
        let hangs = |p: EntityId| uses.get(&p) == Some(&1) && !related.contains(&p);
        // Sizes a dimension sets are the dimension's, not preferences: the lines whose ends a
        // distance holds apart, and the arcs a radius or diameter sizes.
        let mut sized: HashSet<(EntityId, EntityId)> = HashSet::new();
        let mut sized_arcs: HashSet<EntityId> = HashSet::new();
        for (_, c) in self
            .doc
            .constraints()
            .filter(|(id, _)| !self.doc.is_driven(*id))
        {
            match *c {
                Constraint::Distance { a, b, .. } => {
                    sized.insert((a.min(b), a.max(b)));
                }
                Constraint::Radius { curve, .. }
                | Constraint::Diameter { curve, .. }
                | Constraint::FixRadius { curve, .. } => {
                    sized_arcs.insert(curve);
                }
                _ => {}
            }
        }
        for &(id, kind) in &curves {
            match kind {
                EntityKind::Line { a, b } => {
                    let (Ok(pa), Ok(pb)) = (self.doc.point(a), self.doc.point(b)) else {
                        continue;
                    };
                    let turns = turning.contains(&id);
                    if (turns || hangs(a) || hangs(b)) && !sized.contains(&(a.min(b), a.max(b))) {
                        kept.lengths.insert(id, pa.distance(pb));
                        let rank = if turns {
                            LENGTH_YIELD * NAMED_YIELD
                        } else {
                            LENGTH_YIELD
                        };
                        kept.length_ranks.insert(id, rank);
                    }
                    if !turns && let Some(u) = (pb - pa).try_normalize() {
                        kept.directions.insert(id, u);
                    }
                }
                // (Circles too, as the main-fix PR after PR 3 keeps them in drags.)
                EntityKind::Arc { .. } | EntityKind::Circle { .. }
                    if !turning.contains(&id) && !sized_arcs.contains(&id) =>
                {
                    if let Some(r) = drift_solver::radius_of(&self.doc, id) {
                        kept.radii.insert(id, r);
                    }
                }
                _ => {}
            }
        }
        kept.spans = self.kept_spans(&self.point_angles(None), LENGTH_YIELD);
        kept
    }

    /// The driving angles about a point (`scope`: those there alone): the corner and the two side
    /// points of each.
    pub(super) fn point_angles(&self, scope: Option<&HashSet<EntityId>>) -> Vec<[EntityId; 3]> {
        self.doc
            .constraints()
            .filter_map(|(id, c)| match *c {
                Constraint::PointAngle { at, a, b, .. }
                    if scope.is_none_or(|s| s.contains(&at)) && !self.doc.is_driven(id) =>
                {
                    Some([at, a, b])
                }
                _ => None,
            })
            .collect()
    }

    /// Whether a distance between points `p` and `q` drives.
    pub(super) fn sized_apart(&self, p: EntityId, q: EntityId) -> bool {
        self.doc.constraints_on(p).any(|c| {
            let sizes = match self.doc.constraint(c) {
                Some(Constraint::Distance { a, b, .. }) => (*a, *b) == (p, q) || (*b, *a) == (p, q),
                _ => false,
            };
            sizes && !self.doc.is_driven(c)
        })
    }

    /// The sides of `angles` as far as they reach now, each to be kept so at `rank`: a side point
    /// is swung about the corner, not slid in or out. A side that is a line is kept as the line
    /// it is, and one a distance sizes is the distance's.
    pub(super) fn kept_spans(
        &self,
        angles: &[[EntityId; 3]],
        rank: f64,
    ) -> Vec<([EntityId; 2], f64, f64)> {
        let mut out: Vec<([EntityId; 2], f64, f64)> = Vec::new();
        for &[at, a, b] in angles {
            for p in [a, b] {
                let same = |x: EntityId, y: EntityId| (x, y) == (at, p) || (x, y) == (p, at);
                let line = self.doc.users_of(p).any(|u| {
                    let kind = self.doc.get(u).map(|e| e.kind);
                    matches!(kind, Some(EntityKind::Line { a, b }) if same(a, b))
                });
                let sized = self.sized_apart(at, p);
                // (An arc's radius from its centre to an end is kept, or let go, as the arc's.)
                let radius = self.doc.users_of(p).any(|u| {
                    let kind = self.doc.get(u).map(|e| e.kind);
                    matches!(kind, Some(EntityKind::Arc { center, .. }) if center == at)
                });
                if line || sized || radius || out.iter().any(|([x, y], ..)| same(*x, *y)) {
                    continue;
                }
                if let (Ok(c), Ok(q)) = (self.doc.point(at), self.doc.point(p)) {
                    out.push(([at, p], c.distance(q), rank));
                }
            }
        }
        out
    }

    /// Turn a side of the angle about a point `id` to the angle's value, rigidly about the
    /// corner: the second, or the `first`. Whether it did. The equation is met on either side of
    /// the corner, and a solve goes to the nearer, which past a quarter turn is the wrong one: so
    /// this comes before the solve, which then puts right what is joined to it. What hangs from
    /// the side goes with it; with `carry`, all that is on it does, turned as it is, where that
    /// can be ([`on_the_side`](Self::on_the_side)).
    pub(super) fn turn_side(&mut self, id: ConstraintId, first: bool, carry: bool) -> bool {
        let Some(c @ Constraint::PointAngle { at, a, b, degrees }) =
            self.doc.constraint(id).copied()
        else {
            return false;
        };
        let (Some(now), Ok(corner)) = (drift_solver::measure(&self.doc, &c), self.doc.point(at))
        else {
            return false;
        };
        let mut by = (degrees - now).rem_euclid(360.0);
        if by > 180.0 {
            by -= 360.0;
        }
        let (side, by) = if first { (a, -by) } else { (b, by) };
        let Ok(from) = self.doc.point(side) else {
            return false;
        };
        let turn = DVec2::from_angle(by.to_radians());
        let round = |p: DVec2| corner + turn.rotate(p - corner);
        let to = round(from);
        let mut moves = Vec::new();
        // All that is on the side goes round with it, in one piece.
        if let Some(on) = carry.then(|| self.on_the_side(id, first)).flatten() {
            for p in on {
                if let Ok(at) = self.doc.point(p) {
                    moves.push((p, round(at)));
                }
            }
            for (p, to) in moves {
                let _ = self.doc.set_point(p, to);
            }
            return true;
        }
        let locked = self.doc.locked_entities();
        for p in self.joined([side]) {
            moves.push((p, to));
            for user in self.doc.users_of(p) {
                if let Some(EntityKind::Line { a, b }) = self.doc.get(user).map(|e| e.kind) {
                    let other = if a == p { b } else { a };
                    if other != at
                        && self.hangs(other)
                        && let Ok(o) = self.doc.point(other)
                    {
                        moves.push((other, o + (to - from)));
                    }
                }
            }
        }
        // (What is on a locked layer stays, as a solve has it.)
        if (moves.iter()).any(|(p, _)| locked.contains(p) || self.doc.is_constant(*p)) {
            return false;
        }
        for (p, to) in moves {
            let _ = self.doc.set_point(p, to);
        }
        true
    }

    /// The points that curves and driving relations tie to a side of the angle about a point `id`,
    /// its own among them, not going by the corner: `None` where they can't go round it in one
    /// piece. The other side is among them, or they are held where they are or to a direction.
    fn on_the_side(&self, id: ConstraintId, first: bool) -> Option<HashSet<EntityId>> {
        let Constraint::PointAngle { at, a, b, .. } = *self.doc.constraint(id)? else {
            return None;
        };
        let (side, other) = if first { (a, b) } else { (b, a) };
        let locked = self.doc.locked_entities();
        let (mut seen, mut todo) = (HashSet::from([side]), vec![side]);
        while let Some(e) = todo.pop() {
            if e == other || locked.contains(&e) || self.doc.is_constant(e) {
                return None;
            }
            let mut tied: Vec<EntityId> = self.doc.users_of(e).collect();
            tied.extend(self.doc.get(e)?.kind.points());
            for c in self.doc.constraints_on(e) {
                if c == id || self.doc.is_driven(c) {
                    continue;
                }
                let c = self.doc.constraint(c)?;
                // What only sizes it alike, or points it as something else points, doesn't put
                // that on it: the solve sees to it. Pointed as something that can't turn, it can't.
                if let Constraint::Parallel { a, b }
                | Constraint::Perpendicular { a, b }
                | Constraint::Angle { a, b, .. } = *c
                {
                    if self.points_one_way(if a == e { b } else { a }) {
                        return None;
                    }
                    continue;
                }
                if matches!(
                    c,
                    Constraint::Equal { .. } | Constraint::EqualDistance { .. }
                ) {
                    continue;
                }
                if matches!(
                    c,
                    Constraint::Horizontal { .. }
                        | Constraint::Vertical { .. }
                        | Constraint::HorizontalPoints { .. }
                        | Constraint::VerticalPoints { .. }
                        | Constraint::HorizontalDistance { .. }
                        | Constraint::VerticalDistance { .. }
                        | Constraint::Fix { .. }
                        | Constraint::FixX { .. }
                        | Constraint::FixY { .. }
                ) {
                    return None;
                }
                tied.extend(c.entities());
            }
            todo.extend(tied.into_iter().filter(|t| *t != at && seen.insert(*t)));
        }
        seen.retain(|e| self.doc.get(*e).is_some_and(|e| e.kind.is_point()));
        Some(seen)
    }

    /// Whether a line is held to its direction: level or plumb, or by where both its ends are.
    fn points_one_way(&self, line: EntityId) -> bool {
        let locked = self.doc.locked_entities();
        let held = |p: EntityId| {
            let fix = |c| {
                let fix = matches!(self.doc.constraint(c), Some(Constraint::Fix { .. }));
                fix && !self.doc.is_driven(c)
            };
            locked.contains(&p) || self.doc.is_constant(p) || self.doc.constraints_on(p).any(fix)
        };
        let level = self.doc.constraints_on(line).any(|c| {
            let c = self.doc.constraint(c);
            matches!(
                c,
                Some(Constraint::Horizontal { .. } | Constraint::Vertical { .. })
            )
        });
        level || (self.doc.get(line)).is_some_and(|e| e.kind.points().all(held))
    }

    /// Whether the first side of the angle `id` is the one to turn: the second can't, held where
    /// it is or to its direction.
    pub(super) fn turns_first(&self, id: ConstraintId) -> bool {
        let Some(Constraint::PointAngle { a, b, .. }) = self.doc.constraint(id).copied() else {
            return false;
        };
        // The one that can go round with all that is on it, where only one can.
        match [false, true].map(|first| self.on_the_side(id, first).is_some()) {
            [true, _] => return false,
            [false, true] => return true,
            [false, false] => {}
        }
        let locked = self.doc.locked_entities();
        let held = |p: EntityId| {
            let pinned = |c: ConstraintId| {
                let fix = self.doc.constraint(c).is_some_and(Constraint::is_point_fix);
                fix && !self.doc.is_driven(c)
            };
            let all = self.joined([p]);
            (all.iter()).any(|p| locked.contains(p) || self.doc.constraints_on(*p).any(pinned))
        };
        held(b) && !held(a)
    }

    /// [`kept_shapes`](Self::kept_shapes), but the lines in `turning` turn rather than
    /// stretch: they keep their lengths at a line's usual rank (not below it), and the
    /// lines [released](Self::released_by_turning) by them give up their directions, which
    /// are what a turned line would otherwise stretch to meet. Nothing ranks above a radius
    /// or another direction.
    pub(crate) fn kept_shapes_turned(
        &self,
        turning: &HashSet<EntityId>,
        keep: Option<EntityId>,
    ) -> KeptShapes {
        let mut kept = self.kept_shapes(turning);
        for id in turning {
            if kept.lengths.contains_key(id) {
                kept.length_ranks.insert(*id, LENGTH_YIELD);
            }
        }
        let released = self.released_by_turning(turning, keep);
        kept.directions.retain(|id, _| !released.contains(id));
        kept
    }

    /// The lines that give up their directions for the lines in `turning` to turn: those
    /// joined to a moving end of one (a point of it that `keep`, held in place, doesn't
    /// define), not themselves turning, and not hanging from it (a line whose other end
    /// nothing else uses or relates is carried along at its direction instead). Points
    /// made Coincident count as one ([`joined`](Self::joined)).
    pub(crate) fn released_by_turning(
        &self,
        turning: &HashSet<EntityId>,
        keep: Option<EntityId>,
    ) -> HashSet<EntityId> {
        let held: HashSet<EntityId> = keep
            .map(|k| self.joined(self.doc.defining_points([k])))
            .unwrap_or_default();
        let ends: Vec<(EntityId, EntityId)> = turning
            .iter()
            .filter_map(|id| match self.doc.get(*id)?.kind {
                EntityKind::Line { a, b } => Some([(*id, a), (*id, b)]),
                _ => None,
            })
            .flatten()
            .filter(|(_, p)| !held.contains(p))
            .collect();
        // A round met tangentially at a moving end (a fillet) is carried round with the
        // line, so its far end moves too, and the line beyond it turns rather than the
        // round growing to meet it. Not from the corner two turning lines share (it is
        // turned about, not moved), and not a round ending on a line the size names or
        // where `keep` holds (see `carried_rounds`).
        let mut moving = self.joined(ends.iter().map(|(_, p)| *p));
        let line_ends: Vec<(EntityId, EntityId)> = turning
            .iter()
            .filter_map(|id| match self.doc.get(*id)?.kind {
                EntityKind::Line { a, b } => Some([(*id, a), (*id, b)]),
                _ => None,
            })
            .flatten()
            .collect();
        let mut fixed = held.clone();
        fixed.extend(self.joined(line_ends.iter().map(|(_, p)| *p)));
        let beyond: Vec<EntityId> = ends
            .iter()
            .filter(|&&(line, p)| {
                let at = self.joined([p]);
                !line_ends
                    .iter()
                    .any(|&(other, q)| other != line && at.contains(&q))
            })
            .flat_map(|&(line, p)| {
                let fixed = &fixed;
                self.joined([p])
                    .into_iter()
                    .flat_map(move |q| self.carried_rounds(line, q, fixed))
            })
            .map(|(_, far)| far)
            .collect();
        moving.extend(self.joined(beyond));
        moving
            .iter()
            .flat_map(|p| self.doc.users_of(*p).collect::<Vec<_>>())
            .filter(|line| !turning.contains(line))
            .filter(|line| match self.doc.get(*line).map(|e| e.kind) {
                Some(EntityKind::Line { a, b }) => {
                    let other = if moving.contains(&a) { b } else { a };
                    !self.hangs(other)
                }
                _ => false,
            })
            .collect()
    }

    /// The arcs that end at `p` tangent to `line` there (a fillet's round, by a Tangent
    /// relation or as drawn), each with its far end: a turn of `line` carries such a round
    /// round.
    pub(crate) fn rounds_carried_by(
        &self,
        line: EntityId,
        p: EntityId,
    ) -> Vec<(EntityId, EntityId)> {
        let Some(EntityKind::Line { a, b }) = self.doc.get(line).map(|e| e.kind) else {
            return Vec::new();
        };
        let (Ok(pa), Ok(pb)) = (self.doc.point(a), self.doc.point(b)) else {
            return Vec::new();
        };
        let Some(along) = (pb - pa).try_normalize() else {
            return Vec::new();
        };
        let related = |arc: EntityId| {
            self.doc.constraints_on(arc).any(|c| {
                matches!(
                    self.doc.constraint(c),
                    Some(Constraint::Tangent { a, b })
                        if (*a == line && *b == arc) || (*a == arc && *b == line)
                )
            })
        };
        self.doc
            .users_of(p)
            .filter_map(|arc| match self.doc.get(arc)?.kind {
                EntityKind::Arc { center, start, end } if start == p || end == p => {
                    let far = if start == p { end } else { start };
                    let drawn = (|| {
                        let (c, q) = (self.doc.point(center).ok()?, self.doc.point(p).ok()?);
                        let r = (q - c).try_normalize()?;
                        Some(r.dot(along).abs() < 1e-4)
                    })()
                    .unwrap_or(false);
                    (related(arc) || drawn).then_some((arc, far))
                }
                _ => None,
            })
            .collect()
    }

    /// [`rounds_carried_by`](Self::rounds_carried_by) `line` at `p`, but not a round whose
    /// far end or centre is `fixed` (held where it is, or an end of a line the size names: a
    /// fillet at the angle's own corner ends on the other line, which carrying it would
    /// tilt).
    /// What both the turn ([`Editor::turn_to`]) and the lines it releases
    /// ([`released_by_turning`](Self::released_by_turning)) go by.
    pub(crate) fn carried_rounds(
        &self,
        line: EntityId,
        p: EntityId,
        fixed: &HashSet<EntityId>,
    ) -> Vec<(EntityId, EntityId)> {
        self.rounds_carried_by(line, p)
            .into_iter()
            .filter(|(arc, far)| {
                let centre_held = match self.doc.get(*arc).map(|e| e.kind) {
                    Some(EntityKind::Arc { center, .. }) => {
                        self.joined([center]).iter().any(|c| fixed.contains(c))
                    }
                    _ => true,
                };
                !fixed.contains(far) && !centre_held
            })
            .collect()
    }

    /// Whether only one curve uses point `p` and no relation names it: a line ending there
    /// hangs from its other end.
    pub(crate) fn hangs(&self, p: EntityId) -> bool {
        self.doc.users_of(p).count() == 1 && self.doc.constraints_on(p).next().is_none()
    }

    /// `points` and every point made Coincident with one of them, through chains of
    /// Coincident relations: points the solve keeps together, as if one.
    pub(crate) fn joined(&self, points: impl IntoIterator<Item = EntityId>) -> HashSet<EntityId> {
        let mut out: HashSet<EntityId> = HashSet::new();
        let mut todo: Vec<EntityId> = points.into_iter().collect();
        while let Some(p) = todo.pop() {
            if !out.insert(p) {
                continue;
            }
            for c in self.doc.constraints_on(p) {
                if let Some(Constraint::Coincident { a, b }) = self.doc.constraint(c) {
                    todo.extend([*a, *b]);
                }
            }
        }
        out
    }

    /// What the driving relations reach through shared points and relations: all an edit's
    /// solve can move. Kept while the sketch's make-up is the same (moves don't change it).
    pub(super) fn related_reach(&self) -> std::rc::Rc<HashSet<EntityId>> {
        let make_up = self.doc.make_up();
        if let Some((key, reach)) = &*self.related_reach.borrow()
            && *key == make_up
        {
            return reach.clone();
        }
        let seeds: Vec<EntityId> = self
            .doc
            .constraints()
            .filter(|(id, _)| !self.doc.is_driven(*id))
            .flat_map(|(_, c)| c.entities().collect::<Vec<_>>())
            .collect();
        // (A relation on a wall's face reaches the centreline it is lowered to, not what the
        // face is joined to: faces are made again, never solved.)
        let lowering = self.lowering();
        let seeds: Vec<EntityId> = seeds
            .into_iter()
            .chain(
                lowering
                    .iter()
                    .flat_map(|l| l.of.values().flatten().flat_map(|x| x.entities())),
            )
            .collect();
        let reach = std::rc::Rc::new(if seeds.is_empty() {
            HashSet::new()
        } else {
            drift_solver::connected_with(&self.doc, seeds, lowering.as_deref())
        });
        *self.related_reach.borrow_mut() = Some((make_up, reach.clone()));
        reach
    }

    /// Where every point is and every circle's radius, to put back
    /// ([`restore_geometry`](Self::restore_geometry)).
    pub(crate) fn points_and_circles(&self) -> Geometry {
        let mut out = Geometry::default();
        for (id, e) in self.doc.iter() {
            match e.kind {
                EntityKind::Point(p) => out.points.push((id, p)),
                EntityKind::Circle { radius, .. } => out.circles.push((id, radius)),
                _ => {}
            }
        }
        out
    }

    /// The shapes a relation's solve kept before the audit's PR 6: the directions of the
    /// lines and the radii of the arcs the relation doesn't name (`named`), no lengths. What
    /// a relation is solved with where keeping every shape ([`kept_shapes`](Self::kept_shapes))
    /// would leave it refused (see `Editor::check_new_constraints`).
    pub(crate) fn kept_shapes_as_before(&self, named: &HashSet<EntityId>) -> KeptShapes {
        let mut kept = KeptShapes {
            as_before: true,
            ..Default::default()
        };
        for (id, e) in self.doc.iter().filter(|(id, _)| !named.contains(id)) {
            match e.kind {
                EntityKind::Line { a, b } => {
                    if let (Ok(pa), Ok(pb)) = (self.doc.point(a), self.doc.point(b))
                        && let Some(u) = (pb - pa).try_normalize()
                    {
                        kept.directions.insert(id, u);
                    }
                }
                EntityKind::Arc { .. } => {
                    if let Some(r) = drift_solver::radius_of(&self.doc, id) {
                        kept.radii.insert(id, r);
                    }
                }
                _ => {}
            }
        }
        kept
    }

    /// Relations on walls' faces lowered onto their centrelines, for the solver (None when
    /// no relation names a wall's generated geometry). Worked out again whenever the
    /// document changes, so a thickness edit in the same transaction is seen.
    pub fn lowering(&self) -> Option<std::rc::Rc<drift_solver::Lowering>> {
        if !self.doc.has_walls() {
            return None;
        }
        let revision = self.doc.revision();
        if let Some((r, l)) = &*self.lowering_cache.borrow()
            && *r == revision
        {
            return l.clone();
        }
        let l = drift_geom::walls::lower(&self.doc);
        let l = (!l.is_empty()).then(|| std::rc::Rc::new(l));
        *self.lowering_cache.borrow_mut() = Some((revision, l.clone()));
        l
    }

    /// True if the edit collapsed geometry that wasn't collapsed before.
    pub(super) fn new_degeneracy(&self, before: &[EntityId]) -> bool {
        drift_solver::degenerate_entities(&self.doc)
            .iter()
            .any(|id| !before.contains(id))
    }

    /// True if `report` has conflicts that weren't there before this edit (a document that was
    /// already conflicting shouldn't make every later edit fail), or left geometry broken that
    /// wasn't in a failing part before it (an arc's end off its circle, a line's midpoint off
    /// it: rows no relation owns, #342), or wrote nothing (a value that isn't a number).
    ///
    /// Geometry in a part the drawing's analysis already finds failing isn't blamed on the
    /// edit, even if the edit breaks it further ([`SolveReport::exposed`]): a solve of such a
    /// part shares its misfit with it whatever the edit did.
    pub(crate) fn new_conflicts(&self, report: &SolveReport) -> bool {
        (!report.converged
            && (report.unwritten || self.new_conflict_named(report) || self.newly_failing(report)))
            || self.left_a_gap_unmet()
            || self.left_a_wall_no_room()
    }

    /// Whether the edit leaves a curved wall that was there before it no room for a size on it:
    /// its inner face at or through its centre where a driving radius, diameter or gap names
    /// its centreline or a face of it, or a radius typed for a face that would put the
    /// centreline there. The wall can't be made then: it was left drawn as before with the new
    /// size on it (the late review of #860). A wall that had no room before the edit is the
    /// drawing's, and so is a copy of one: neither blocks anything (the review of #1030).
    fn left_a_wall_no_room(&self) -> bool {
        if !self.doc.has_walls() {
            return false;
        }
        // The radii this edit typed (or took off a reference): the rest ask nothing new of a
        // wall whose record stays.
        let typed: HashSet<ConstraintId> = (self.doc.constraints_touched_in_transaction())
            .into_iter()
            .filter(|c| self.radius_asked(*c).is_some())
            .collect();
        self.doc.walls().any(|(id, wall)| {
            let Some(path) = self.doc.path(wall.centre) else {
                return false;
            };
            let arc = |c: EntityId| {
                let arc = matches!(
                    self.doc.get(c).map(|e| e.kind),
                    Some(EntityKind::Arc { .. })
                );
                arc.then(|| drift_solver::radius_of(&self.doc, c)).flatten()
            };
            // (Hardly ever: no arc is as tight as its wall is thick.)
            let tight = (path.curves.iter())
                .any(|c| arc(*c).is_some_and(|r| r <= wall.thickness * (1.0 + 1e-6)));
            let was = self.doc.wall_before_transaction(id);
            let Some(was) =
                was.filter(|w| tight || !typed.is_empty() || w.offsets() != wall.offsets())
            else {
                return false;
            };
            if !tight && !path.curves.iter().any(|c| arc(*c).is_some()) {
                return false;
            }
            let Ok((segs, ..)) = drift_geom::walls::regen::centreline(&self.doc, wall) else {
                return false;
            };
            let thicker = was.offsets() != wall.offsets();
            path.curves
                .iter()
                .zip(&segs)
                .enumerate()
                .any(|(k, (&arc, seg))| {
                    let drift_geom::walls::Seg::Arc { radius, ccw, .. } = *seg else {
                        return false;
                    };
                    // How much larger than the centreline's a face's radius is. (Turning left,
                    // counter-clockwise, the left face is towards the centre.)
                    let larger = |w: &drift_core::Wall, left: bool| {
                        let (l, r) = w.offsets();
                        let o = if left { l } else { r };
                        if ccw { -o } else { o }
                    };
                    // (Past what a solve leaves over: a size for no room at all can land a hair
                    // inside it.)
                    let room = |w: &drift_core::Wall, radius: f64| {
                        radius + larger(w, true).min(larger(w, false)) > 1e-6 * w.thickness.max(1.0)
                    };
                    let left_none = !room(wall, radius)
                        && self.arc_radius_before(arc).is_some_and(|r| room(&was, r))
                        && self.sized_on_wall(wall, k, arc);
                    // A radius for a face is lowered to its centreline's: to nothing where that
                    // is none, so the solve passes it over.
                    let asked_none = || {
                        (wall.made.curves.iter())
                            .filter(|(key, _)| usize::from(key.seg) == k)
                            .filter_map(|(key, face)| match key.part {
                                drift_core::Part::Left => Some((true, *face)),
                                drift_core::Part::Right => Some((false, *face)),
                                _ => None,
                            })
                            .any(|(left, face)| {
                                self.doc.constraints_on(face).any(|c| {
                                    let Some(r) = self.radius_asked(c) else {
                                        return false;
                                    };
                                    r - larger(wall, left) <= 0.0
                                        && (typed.contains(&c) || r - larger(&was, left) > 0.0)
                                })
                            })
                    };
                    left_none || ((thicker || !typed.is_empty()) && asked_none())
                })
        })
    }

    /// The radius a driving radius or diameter asks for; None for any other constraint.
    fn radius_asked(&self, id: ConstraintId) -> Option<f64> {
        if self.doc.is_driven(id) {
            return None;
        }
        match *self.doc.constraint(id)? {
            Constraint::Radius { value, .. } => Some(value),
            Constraint::Diameter { value, .. } => Some(value / 2.0),
            _ => None,
        }
    }

    /// An arc's radius as the open transaction began, if it was there.
    fn arc_radius_before(&self, arc: EntityId) -> Option<f64> {
        let at = |p| match self.doc.entity_before_transaction(p)?.kind {
            EntityKind::Point(at) => Some(at),
            _ => None,
        };
        match self.doc.entity_before_transaction(arc)?.kind {
            EntityKind::Arc { center, start, .. } => Some(at(center)?.distance(at(start)?)),
            _ => None,
        }
    }

    /// Whether a driving radius, diameter or gap names centreline arc `arc`, segment `seg` of
    /// `wall`, or a face made along it.
    fn sized_on_wall(&self, wall: &drift_core::Wall, seg: usize, arc: EntityId) -> bool {
        let faces = (wall.made.curves.iter())
            .filter(|(key, _)| usize::from(key.seg) == seg)
            .map(|(_, id)| *id);
        std::iter::once(arc).chain(faces).any(|e| {
            self.doc.constraints_on(e).any(|c| {
                !self.doc.is_driven(c)
                    && matches!(
                        self.doc.constraint(c),
                        Some(
                            Constraint::Radius { .. }
                                | Constraint::Diameter { .. }
                                | Constraint::RadialGap { .. }
                        )
                    )
            })
        })
    }

    /// Whether a gap between circles isn't what it says: a solve that needs a circle's radius
    /// at or through zero (an inner circle a gap or a sized outer one squeezes away) can't
    /// write it, and the solve still counts as landed with the old radius left in place
    /// (reviews of #521). (Not caught there for all: a tangency's form re-chosen on the next
    /// solve relies on that write being passed over.) Nor an inner one squeezed to nothing
    /// (an arc round the origin, whose degeneracy tolerance scales with its centre's
    /// coordinates, got through at 2.6e-8). Only a gap the edit left so: one the drawing's
    /// analysis already finds conflicting is the drawing's, and blocks nothing.
    fn left_a_gap_unmet(&self) -> bool {
        // (What waits for a linked view's guides hasn't been solved yet.)
        self.gap_unmet(|id| !self.links_waiting.contains(&id))
    }

    /// [`left_a_gap_unmet`](Self::left_a_gap_unmet), of the gaps between circles `asked` for.
    pub(super) fn gap_unmet(&self, asked: impl Fn(EntityId) -> bool) -> bool {
        let before = &self.analysis().conflicts;
        // (A curved wall's face is made again only after the solve: until then its radius is
        // its centreline's, with its offset.)
        let faces = drift_geom::walls::lower::centrelines_of(
            &self.doc,
            self.doc
                .constraints()
                .filter(|(_, c)| matches!(c, Constraint::RadialGap { .. }))
                .flat_map(|(_, c)| c.entities().collect::<Vec<_>>()),
        );
        let radius = |id: EntityId| match faces.get(&id) {
            Some(&(centre, offset)) => {
                drift_solver::radius_of(&self.doc, centre).map(|r| r + offset)
            }
            None => drift_solver::radius_of(&self.doc, id),
        };
        self.doc.constraints().any(|(id, c)| match *c {
            Constraint::RadialGap { a, b, value }
                if !self.doc.is_driven(id) && !before.contains(&id) && asked(a) =>
            {
                match (radius(a), radius(b)) {
                    (Some(ra), Some(rb)) => {
                        let extent = crate::labels::center_of(&self.doc, a)
                            .map_or(0.0, |c| c.abs().max_element())
                            + rb;
                        (rb - ra - value).abs() > 1e-6 * rb.max(1.0)
                            || ra <= drift_core::tolerance::same(extent)
                    }
                    _ => false,
                }
            }
            _ => false,
        })
    }

    /// Whether `report` names a conflict the drawing didn't have before this edit.
    fn new_conflict_named(&self, report: &SolveReport) -> bool {
        report
            .conflicts
            .iter()
            .any(|c| !self.analysis().conflicts.contains(c))
    }

    /// Whether `report` puts geometry with rows no relation owns (an arc, a midpoint line, an
    /// ellipse, a wall end) into a failed part that no failing part held before this edit
    /// ([`SolveReport::exposed`], against the drawing's analysis). No residual is compared:
    /// in a failed part the solver stops at its iteration cap, not at the compromise, so how
    /// far such a row is left off is where it stopped, anywhere from round-off to thousands
    /// of times its tolerance (#342).
    fn newly_failing(&self, report: &SolveReport) -> bool {
        let before = &self.analysis().exposed;
        report
            .exposed
            .iter()
            .any(|e| before.binary_search(e).is_err())
    }

    /// True if `report`'s solve didn't finish: it didn't converge, and not only on conflicts
    /// the document already had (which shouldn't stop every later drag, as for
    /// [`new_conflicts`](Self::new_conflicts)). A solve that fails naming nothing, or on rows
    /// no relation owns (an arc's end off its circle), counts too: it left geometry broken
    /// (#281); so does one that newly breaks such geometry in a part that already conflicted,
    /// or wrote nothing (#342).
    pub(crate) fn unfinished(&self, report: &SolveReport) -> bool {
        !report.converged
            && (report.unsourced_failure
                || report.unwritten
                || report.conflicts.is_empty()
                || self.new_conflict_named(report)
                || self.newly_failing(report))
    }

    /// Solve the constraints, then finish the open transaction and record it for undo. If the
    /// edit made the constraints unsatisfiable it is rolled back and `false` returned.
    /// [`commit`](Self::commit) an import: its fills come in as they were drawn, area fills
    /// staying area fills (a CAD hatch is a boundary hatch), as when a drawing is opened.
    pub fn commit_import(&mut self, label: &str) -> bool {
        self.importing = true;
        let done = self.commit(label);
        self.importing = false;
        done
    }

    pub fn commit(&mut self, label: &str) -> bool {
        // An edit begun while the last one's fills were still to follow it: they follow
        // first, in that edit's own step.
        if self.areas.pending.is_some() && self.doc.in_transaction() {
            self.settle_before_open_edit();
        }
        self.links_stayed = false;
        // (Free lines alone have nothing to solve: no relations, nothing pinned or round. Nor
        // has an edit of openings alone: it moves no geometry, so it mustn't solve whatever
        // an earlier edit left unmet and move walls and the openings in them.)
        let report = if drift_solver::anything_to_solve(&self.doc)
            && !self.doc.only_openings_touched_in_transaction()
        {
            self.solve_commit()
        } else {
            self.links_waiting.clear();
            SolveReport {
                converged: true,
                ..Default::default()
            }
        };
        if self.new_conflicts(&report) {
            self.doc.rollback();
            self.out.notice = Some(format!("{label} undone: it {}", EditError::Conflict));
            self.sync();
            return false;
        }
        self.refresh_driven();
        // (Before adopting: a copy made in a block edit joins it as curves.)
        self.explode_copies_in_block_edit();
        self.adopt_into_open_group();
        self.make_new_curves_construction();
        // What driven dimensions measure moved: the walls' faces were made again after the
        // solve (a gap read on them made driving held its size from before), and joined ends
        // may have come to share a point. (Never an end relations hold: see
        // `share_joined_points`.)
        if self.follow_walls() || self.doc.has_walls() {
            self.refresh_driven();
        }
        // (After the walls: a cut or rounded centreline's new pieces are the wall's now.)
        let cut = self.cut_ties();
        if !cut.is_empty() && !self.out.has_message() {
            self.out.inform(cut.notice());
        }
        // (After the ties to walls are cut: those are none of a linked view's.)
        if self.makes_a_tie() {
            self.doc.rollback();
            self.out.notice = Some(format!("{}.", links::TIES_PLAN));
            self.sync();
            return false;
        }
        // (After the walls: an offset's source may be a wall's face.)
        if self.follow_offsets() {
            self.refresh_driven();
        }
        // (After the offsets: an array's source may hold one.)
        if self.follow_arrays() {
            self.refresh_driven();
        }
        // (An array that can't be made of what its source has become, as a value typed for it
        // that it can't be made by, is refused: its copies would be left behind.)
        if let Some(why) = self.array_refused.take() {
            self.doc.rollback();
            let why = why.trim_end_matches(". It stays as it was");
            self.out.notice = Some(format!("{label} undone. {why}"));
            self.sync();
            return false;
        }
        // (After the offsets and arrays: a sweep's path may be theirs.)
        if self.follow_sweeps() {
            self.refresh_driven();
        }
        // (After all that makes geometry.)
        if self.drop_made_angles() > 0 && !self.out.has_message() {
            self.out.inform(crate::sandbox::ANGLES_GONE.to_owned());
        }
        self.follow_paths();
        self.settle_array_paths();
        // Whatever the edit, it doesn't change what is on a locked layer: a fillet resized, a
        // corner rounded or points welded take a locked line's end with them, which the solve
        // above has no way to know (it pins locked geometry where it finds it), and so does a
        // wall made again under a line drawn from its corner.
        if !self.importing
            && let Some(held) = self.doc.held_moved_in_transaction()
        {
            let what = if self.doc.is_constant(held) {
                "move a guide"
            } else {
                "change geometry on a locked layer"
            };
            self.doc.rollback();
            self.out.notice = Some(format!("{label} undone: it would {what}"));
            self.sync();
            return false;
        }
        // (After the check: the guides move now, to where their sources went.)
        let was_broken = self.broken_links().clone();
        let followed = self.follow_links();
        if followed.changed {
            self.follow_paths();
            self.settle_array_paths();
        }
        let took_locked =
            followed.changed && !self.importing && self.doc.locked_moved_in_transaction().is_some();
        if followed.refused || took_locked {
            self.doc.rollback();
            self.out.notice = Some(if took_locked {
                format!("{label} undone: it would change geometry on a locked layer")
            } else {
                format!("{label} undone: it {}", EditError::Conflict)
            });
            self.sync();
            return false;
        }
        // On a big drawing the edit is done before the areas its fills follow are found:
        // they are found on a thread, and the fills then follow in this edit's step.
        if self.defer_follow() {
            let tx = self.doc.commit(label);
            let nothing = self.links_stayed && tx.is_empty();
            self.out.far_off = self.far_off_of(tx.entities());
            self.history.push(tx);
            self.areas.pending = Some(regions::PendingFollow {
                depth: self.history.undo_depth(),
                recorded: self.history.recorded(),
            });
            self.sync();
            self.tell_links(&was_broken, followed.held);
            return !nothing;
        }
        self.follow_fills();
        self.settle_array_fills();
        self.carry_hatches();
        let tx = self.doc.commit(label);
        debug_assert!(
            self.doc
                .constraints()
                .all(|(_, c)| self.doc.validate(c).is_ok()),
            "{label}: a relation refers to geometry of the wrong kind: {:?}",
            drift_solver::invalid_constraints(&self.doc)
        );
        // (All that was moved is back where it was: nothing was done.)
        let nothing = self.links_stayed && tx.is_empty();
        self.out.far_off = self.far_off_of(tx.entities());
        self.history.push(tx);
        self.sync();
        self.tell_links(&was_broken, followed.held);
        self.check_caches();
        !nothing
    }

    /// Update driven dimensions to the geometry's current measurements (inside a transaction).
    /// A length of 0 can't be stored (older builds refuse a file that has one), so a dimension
    /// that comes to measure 0 keeps its last value: to say what one reads, ask
    /// [`dimension_value`](Self::dimension_value).
    pub(crate) fn refresh_driven(&mut self) {
        let driven: Vec<_> = self
            .doc
            .constraints()
            .filter(|(id, _)| self.doc.is_driven(*id))
            .map(|(id, c)| (id, *c))
            .collect();
        for (id, c) in driven {
            if let Some(value) = drift_solver::measure(&self.doc, &c)
                && c.value() != Some(value)
            {
                let measured = c.with_value(value);
                if measured.value_is_valid() {
                    let _ = self.doc.set_constraint(id, measured);
                }
            }
        }
    }

    /// The value to show for a dimension: its own for a driving one, the current measurement for
    /// a driven one (which may be mid-drag, before the commit refreshes it).
    pub fn dimension_value(&self, id: ConstraintId) -> Option<f64> {
        let c = self.doc.constraint(id)?;
        if self.doc.is_driven(id) {
            drift_solver::measure(&self.doc, c).or(c.value())
        } else {
            c.value()
        }
    }

    /// Where the points of `scope` are and the sizes of its circles and arcs, for
    /// [`restore_geometry`](Self::restore_geometry) and to keep rounds their size.
    pub(super) fn geometry_of(&self, scope: &std::collections::HashSet<EntityId>) -> Geometry {
        let mut out = Geometry::default();
        for &id in scope {
            match self.doc.get(id).map(|e| e.kind) {
                Some(EntityKind::Point(p)) => out.points.push((id, p)),
                Some(EntityKind::Circle { radius, .. }) => out.circles.push((id, radius)),
                Some(EntityKind::Arc { .. }) => {
                    if let Some(r) = drift_solver::radius_of(&self.doc, id) {
                        out.radii.insert(id, r);
                    }
                }
                _ => {}
            }
        }
        // (In id order, not the set's: sums over them come out the same every run.)
        out.points.sort_unstable_by_key(|&(id, _)| id);
        out.circles.sort_unstable_by_key(|&(id, _)| id);
        out
    }

    pub(super) fn restore_geometry(&mut self, geometry: &Geometry) {
        for &(id, p) in &geometry.points {
            if self.doc.point(id).ok() != Some(p) {
                let _ = self.doc.set_point(id, p);
            }
        }
        for &(id, r) in &geometry.circles {
            if drift_solver::radius_of(&self.doc, id) != Some(r) {
                let _ = self.doc.set_radius(id, r);
            }
        }
    }

    /// The points of `scope` on a locked layer (or used by a curve on one), and where they
    /// are: for [`put_back`](Self::put_back). `scope` is closed under shared points.
    pub(crate) fn held_points(
        &self,
        scope: &std::collections::HashSet<EntityId>,
    ) -> Vec<(EntityId, DVec2)> {
        self.doc
            .held_entities_in(scope)
            .into_iter()
            .filter_map(|id| Some((id, self.doc.point(id).ok()?)))
            .collect()
    }

    /// Put [locked points](Self::held_points) back where they were, after a move placed
    /// what it moves and before it solves. The solver pins locked geometry where it finds it,
    /// and a curve on an open layer can share a point with it: moved as drawn, the curve
    /// takes the locked end along (or, an arc ending there, has it put back on its circle).
    pub(crate) fn put_back(&mut self, locked: &[(EntityId, DVec2)]) {
        for &(id, p) in locked {
            if self.doc.point(id).ok() != Some(p) {
                let _ = self.doc.set_point(id, p);
            }
        }
    }

    /// Resize a circle inside an open transaction, keeping constraints satisfied (the radius
    /// follows the pointer; constraints move the rest). Returns false, leaving it as it was, if
    /// the size is impossible (e.g. fixed by a dimension).
    pub fn drag_radius(&mut self, circle: EntityId, radius: f64) -> bool {
        let Some(old) = drift_solver::radius_of(&self.doc, circle) else {
            return false;
        };
        // (The solver pins what is held at the size it finds.)
        if self.doc.is_constant(circle) || self.is_locked(circle) {
            return false;
        }
        // (Measured before the new radius is set: a drag stops short of crushing anything,
        // such as the inner circle a gap holds the dragged one to.)
        let degenerate_before = drift_solver::degenerate_entities(&self.doc);
        if self.doc.set_radius(circle, radius).is_err() {
            return false;
        }
        let dragged = [Param::Radius(circle)];
        let report = self.solve(&dragged);
        let ok = !self.new_conflicts(&report)
            && !self.new_degeneracy(&degenerate_before)
            && drift_solver::radius_of(&self.doc, circle)
                .is_some_and(|r| (r - radius).abs() <= 1e-6 * radius.max(1.0));
        if !ok {
            let _ = self.doc.set_radius(circle, old);
            self.solve(&dragged);
        }
        self.index.update(&self.doc);
        self.follow_arrays_live();
        ok
    }

    /// Set an offset's distance (its dimensions, `family`; see [`Editor::offset_family`])
    /// inside an open transaction, as a drag of one of its sides does: every side moves, and
    /// the curves they are measured from stay. False, with nothing changed, if the drawing
    /// can't take it.
    pub fn drag_offset(&mut self, family: &[ConstraintId], distance: f64) -> bool {
        if !(distance > 0.0 && distance.is_finite()) {
            return false;
        }
        let was: Vec<(ConstraintId, Constraint, Option<String>)> = family
            .iter()
            .filter_map(|d| {
                let c = *self.doc.constraint(*d)?;
                Some((*d, c, self.doc.expression(*d).map(str::to_owned)))
            })
            .collect();
        let from = was.iter().filter_map(|(_, c, _)| match c {
            Constraint::PointLineDistance { line, .. } => Some(*line),
            _ => None,
        });
        let held: Vec<Param> = self
            .doc
            .defining_points(from)
            .into_iter()
            .flat_map(Param::point)
            .collect();
        let degenerate_before = drift_solver::degenerate_entities(&self.doc);
        // (A value set here replaces an expression the distance was linked to.)
        let set = was.iter().all(|(d, c, _)| {
            self.doc.set_expression(*d, None);
            self.doc.set_constraint(*d, c.with_value(distance)).is_ok()
        });
        let ok = set && {
            let report = self.solve(&held);
            !self.new_conflicts(&report) && !self.new_degeneracy(&degenerate_before)
        };
        if !ok {
            for (d, c, e) in &was {
                let _ = self.doc.set_constraint(*d, *c);
                self.doc.set_expression(*d, e.clone());
            }
            self.solve(&held);
        }
        self.index.update(&self.doc);
        ok
    }

    /// Rotate geometry about `pivot` by `degrees` (counter-clockwise), inside an open
    /// transaction. `points` are the selection's defining points; they turn rigidly while
    /// constraints move the rest.
    ///
    /// Horizontal / vertical relations and dimensions entirely within the rotated set are
    /// lifted (they can't hold at an arbitrary angle) and returned, so a quarter-turn can put
    /// them back; fixed points are re-fixed where they land. Where only one of two T-joined
    /// walls turns, it stays where the turn puts it: the other, if it is the one that ends
    /// there, stretches to reach it, and if not they part (#985), unless relations want them
    /// elsewhere ([`solve_turned`](Self::solve_turned)). Returns false if the solve conflicts.
    pub fn rotate_geometry(
        &mut self,
        ids: &[EntityId],
        points: &BTreeSet<EntityId>,
        pivot: DVec2,
        degrees: f64,
    ) -> (bool, Vec<Lifted>) {
        let rotor = exact_rotor(degrees);
        let turn = |p: DVec2| pivot + rotor.rotate(p - pivot);
        let inside: BTreeSet<EntityId> =
            ids.iter().copied().chain(points.iter().copied()).collect();
        // Only what's connected to the turned geometry, and to the walls that end on it, is
        // solved (worked out before any relations are lifted, so it's the same every move).
        let teed = self.tees_parted_by(points);
        let mut seeds: Vec<EntityId> = inside.iter().copied().collect();
        let ends = teed.iter().map(|t| t.point);
        seeds.extend(ends.filter(|p| !inside.contains(p)));
        let scope = self.drag_scope(&seeds);
        let locked = self.held_points(&scope);
        let internal: Vec<(ConstraintId, Constraint)> = self
            .doc
            .constraints()
            .filter(|(_, c)| c.entities().all(|e| inside.contains(&e)))
            .map(|(id, c)| (id, *c))
            .collect();
        let mut removed = Vec::new();
        let is_locked = |p: EntityId| locked.iter().any(|&(id, _)| id == p);
        for (id, c) in internal {
            // (What is locked doesn't turn, so neither does what relates or fixes it alone.)
            if self
                .doc
                .defining_points(c.entities())
                .into_iter()
                .all(is_locked)
            {
                continue;
            }
            match c {
                Constraint::Horizontal { .. }
                | Constraint::Vertical { .. }
                | Constraint::HorizontalPoints { .. }
                | Constraint::VerticalPoints { .. }
                | Constraint::HorizontalDistance { .. }
                | Constraint::VerticalDistance { .. } => {
                    removed.extend(self.lift(id));
                }
                Constraint::Fix { point, at } => {
                    let _ = self.doc.set_constraint(
                        id,
                        Constraint::Fix {
                            point,
                            at: turn(at),
                        },
                    );
                }
                // A point held by its x or y alone keeps that, where it lands.
                Constraint::FixX { point, .. } | Constraint::FixY { point, .. } => {
                    if let Ok(at) = self.doc.point(point) {
                        let at = turn(at);
                        let pin = match c {
                            Constraint::FixX { .. } => Constraint::FixX { point, x: at.x },
                            _ => Constraint::FixY { point, y: at.y },
                        };
                        let _ = self.doc.set_constraint(id, pin);
                    }
                }
                _ => {}
            }
        }
        for p in points {
            if let Ok(at) = self.doc.point(*p) {
                let _ = self.doc.set_point(*p, turn(at));
            }
        }
        self.put_back(&locked);
        let dragged: Vec<Param> = points.iter().copied().flat_map(Param::point).collect();
        let held = |p: EntityId| is_locked(p) || !scope.contains(&p);
        let ok = self.solve_turned(points, &teed, held, &scope) || {
            let report = self.solve_in(&dragged, scope.clone());
            !self.new_conflicts(&report)
        };
        self.index.update_moved(&self.doc, scope.iter().copied());
        self.follow_sweeps_live();
        self.carry_hatches();
        (ok, removed)
    }

    /// Solve `scope` with `points` turned, the walls joined to them at the `teed` ends settled
    /// first (see [`follow_turned_hosts`](Self::follow_turned_hosts)). That goes by where the
    /// turn puts things, so it is only good if the solve leaves them there: no conflict, what was
    /// turned where the turn put it, a wall it turned away from where it was, and no other wall
    /// off the one it ends on. Relations may want something else (a wall kept square to the one
    /// it ends on, when only one of them turned, or an end that is fixed): then this is false,
    /// with all as it was, the joins too, for the relations and the joins to be solved together.
    fn solve_turned(
        &mut self,
        points: &BTreeSet<EntityId>,
        teed: &[TeedEnd],
        held: impl Fn(EntityId) -> bool,
        scope: &std::rc::Rc<HashSet<EntityId>>,
    ) -> bool {
        if teed.is_empty() {
            return false;
        }
        let start = self.geometry_of(scope);
        let walls: Vec<_> = teed
            .iter()
            .filter_map(|t| Some((t.wall, self.doc.wall(t.wall)?.clone())))
            .collect();
        let hosts = self.hosts_of_turned(teed, points);
        let brought = self.follow_turned_hosts(teed, points, held, scope);
        let stay: Vec<(EntityId, DVec2)> = (points.iter().copied().chain(hosts))
            .filter_map(|p| Some((p, self.doc.point(p).ok()?)))
            .collect();
        // (An end that can't be brought may come away from the wall that turned.)
        let left: HashSet<EntityId> = (teed.iter().map(|t| t.point))
            .filter(|p| !points.contains(p) && !brought.contains(p))
            .collect();
        let options = SolveOptions {
            dragged: points.iter().copied().flat_map(Param::point).collect(),
            carried: brought.into_iter().flat_map(Param::point).collect(),
            scope: Some(scope.clone()),
            lowering: self.lowering(),
            ..Default::default()
        };
        let report = drift_solver::solve(&mut self.doc, &options);
        let stayed = |&(p, was): &(EntityId, DVec2)| {
            let near =
                drift_core::tolerance::NEAR * drift_core::tolerance::scale(was.abs().max_element());
            self.doc.point(p).is_ok_and(|at| at.distance(was) <= near)
        };
        if !self.new_conflicts(&report)
            && stay.iter().all(stayed)
            && self.tees_still_meet(scope, options.lowering.as_deref(), &left)
        {
            return true;
        }
        self.restore_geometry(&start);
        for (id, wall) in walls {
            let _ = self.doc.set_wall(id, wall);
        }
        false
    }

    /// Put back relations removed by [`rotate_geometry`](Self::rotate_geometry) after a turn by
    /// a multiple of 90° (horizontal and vertical swap on a quarter turn), each as the one it
    /// was, a dimension with all it said (#950). Dimensions take the geometry's current values.
    /// One that goes by a variable keeps it unless something else bent what was turned (see
    /// [`keep_to_variables`](Self::keep_to_variables)). One with an end on a locked layer, which
    /// didn't turn, is put back only where what turned still meets it, a dimension at its own
    /// value: held to it, the rest would leave where the turn put it. (One that only measures
    /// holds nothing, and always is.) The outbox says what was lost.
    pub fn restore_after_rotation(&mut self, removed: &[Lifted], degrees: f64) {
        let turn = exact_rotor(degrees);
        let quarters = (degrees / 90.0).round() as i64;
        let swap = quarters.rem_euclid(2) == 1;
        let locked = self.doc.held_entities();
        let (mut left_off, mut gone) = (0, 0);
        let mut linked = Vec::new();
        for lifted in removed {
            let c = lifted.constraint;
            let c = if swap {
                match c {
                    Constraint::Horizontal { line } => Constraint::Vertical { line },
                    Constraint::Vertical { line } => Constraint::Horizontal { line },
                    Constraint::HorizontalPoints { a, b } => Constraint::VerticalPoints { a, b },
                    Constraint::VerticalPoints { a, b } => Constraint::HorizontalPoints { a, b },
                    Constraint::HorizontalDistance { a, b, value } => {
                        Constraint::VerticalDistance { a, b, value }
                    }
                    Constraint::VerticalDistance { a, b, value } => {
                        Constraint::HorizontalDistance { a, b, value }
                    }
                    other => other,
                }
            } else {
                c
            };
            let turned = |p: &EntityId| !locked.contains(p);
            if !lifted.driven
                && !self.doc.defining_points(c.entities()).iter().all(turned)
                && !self.drawn_as(&c)
            {
                left_off += 1;
                continue;
            }
            // (At its variable's size for now: see below.)
            let by_variable = lifted.expression.is_some() && !lifted.driven;
            let c = match drift_solver::measure(&self.doc, &c) {
                // (Nothing across isn't a size: one that only measures shows it all the same.)
                Some(v) if c.is_dimension() && !by_variable && !(lifted.driven && v <= 0.0) => {
                    c.with_value(v)
                }
                _ => c,
            };
            match self.put_lifted(lifted, c, turn) {
                true if by_variable => linked.push(lifted.id),
                true => {}
                false if c.is_dimension() => gone += 1,
                false => left_off += 1,
            }
        }
        let (unlinked, sizeless) = self.keep_to_variables(&linked);
        gone += sizeless;
        let mut said: Vec<String> = Vec::new();
        if left_off > 0 {
            said.push(format!(
                "{left_off} horizontal / vertical relation(s) to locked geometry or a guide no \
                 longer applied and were removed"
            ));
        }
        if unlinked > 0 {
            said.push(format!(
                "{unlinked} dimension(s) no longer go by their variable: something else holds \
                 what was turned, which changed their size"
            ));
        }
        if gone > 0 {
            said.push(format!(
                "{gone} dimension(s) came out with no size and were removed: something else holds \
                 what was turned"
            ));
        }
        if !said.is_empty() {
            self.out.inform(said.join(". "));
        }
    }

    /// Of the dimensions `linked`, put back at their variables' sizes after a turn, let go of the
    /// variables of those that something else holds at another size, however near: left on it,
    /// one would conflict at every later change to any variable. They take the size they came
    /// out at. Gives back how many, and how many had none to take and were removed.
    ///
    /// Each goes by what it measures itself. (Whether the solver finds it met says less: where
    /// the turn bent something, the level and plumb relations put back with it aren't yet, and
    /// it is read through them.)
    fn keep_to_variables(&mut self, linked: &[ConstraintId]) -> (usize, usize) {
        /// Off by at most this many of the solver's bars, a size may just be where a solve
        /// landed (a turn solves without the dimensions it took off, to finer bars): in some
        /// 6,000 random turns those were within 8, and what was bent over 100. Whether the
        /// drawing can have it exactly is then tried.
        const LANDED: f64 = 16.0;
        let ends: Vec<EntityId> = linked
            .iter()
            .filter_map(|id| self.doc.constraint(*id))
            .flat_map(|c| c.entities())
            .collect();
        if ends.is_empty() {
            return (0, 0);
        }
        // Only what the dimensions are joined to has a say, or is solved.
        let scope = self.drag_scope(&ends);
        let places = scope.iter().filter_map(|id| self.doc.point(*id).ok());
        let (min, max) = places.fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(p), hi.max(p))
        });
        // What storing coordinates this big leaves a size off by.
        let rounding =
            |far: DVec2| drift_solver::FLOOR_ULPS * f64::EPSILON * far.abs().max_element();
        let across = drift_solver::BAR * min.distance(max) / 4.0;
        let landed = LANDED * across.max(rounding(min.abs().max(max.abs())));
        let (mut near, mut bent) = (Vec::new(), Vec::new());
        for &id in linked {
            let Some(c) = self.doc.constraint(id) else {
                continue;
            };
            let off = drift_solver::measure(&self.doc, c)
                .zip(c.value())
                .map_or(f64::INFINITY, |(is, was)| (is - was).abs());
            let far = c.entities().filter_map(|p| self.doc.ref_point(p));
            if off <= rounding(far.fold(DVec2::ZERO, |far, p| far.max(p.abs()))) {
                // It is that size.
            } else if off <= landed {
                near.push(id);
            } else {
                bent.push(id);
            }
        }
        let (mut unlinked, mut sizeless) = (0, 0);
        loop {
            for id in std::mem::take(&mut bent) {
                self.doc.set_expression(id, None);
                let c = self.doc.constraint(id).copied();
                let now = c.and_then(|c| Some(c.with_value(drift_solver::measure(&self.doc, &c)?)));
                if now.is_some_and(|c| self.doc.set_constraint(id, c).is_ok()) {
                    unlinked += 1;
                } else {
                    self.doc.remove_constraint(id);
                    sizeless += 1;
                }
            }
            if near.is_empty() {
                break;
            }
            let start = self.geometry_of(&scope);
            // (Not as the commit solves: keeping shapes too, that has coarser bars than the
            // drawing's analysis, which would then show what it leaves as a conflict.)
            let report = self.solve_in(&[], scope.clone());
            let conflicts = self.new_conflicts(&report);
            // More than a last step is the commit's to take, which keeps shapes: a wall that
            // ends on what was turned hasn't followed it yet, and this would bend the two to
            // meet (Opus's review of #978).
            let settled = report.converged
                && start.points.iter().all(|&(id, was)| {
                    let now = self.doc.point(id);
                    now.is_ok_and(|now| now.distance(was) <= landed)
                });
            if conflicts || !settled {
                self.restore_geometry(&start);
            }
            if !conflicts {
                break;
            }
            // Only those in what conflicts, if it says which; then the others are tried again.
            bent = near
                .extract_if(.., |id| report.conflicts.contains(id))
                .collect();
            if bent.is_empty() {
                bent = std::mem::take(&mut near);
            }
        }
        (unlinked, sizeless)
    }

    /// Whether the drawing meets a horizontal or vertical relation or dimension as it stands.
    fn drawn_as(&self, c: &Constraint) -> bool {
        let ends = match *c {
            Constraint::Horizontal { line } | Constraint::Vertical { line } => {
                match self.doc.get(line).map(|e| e.kind) {
                    Some(EntityKind::Line { a, b }) => Some((a, b)),
                    _ => None,
                }
            }
            Constraint::HorizontalPoints { a, b }
            | Constraint::VerticalPoints { a, b }
            | Constraint::HorizontalDistance { a, b, .. }
            | Constraint::VerticalDistance { a, b, .. } => Some((a, b)),
            _ => None,
        };
        let at = |p| self.doc.ref_point(p);
        let Some((p, q)) = ends.and_then(|(a, b)| at(a).zip(at(b))) else {
            return false;
        };
        let d = (q - p).abs();
        let off = match *c {
            Constraint::Horizontal { .. } | Constraint::HorizontalPoints { .. } => d.y,
            Constraint::Vertical { .. } | Constraint::VerticalPoints { .. } => d.x,
            Constraint::HorizontalDistance { value, .. } => d.x - value,
            Constraint::VerticalDistance { value, .. } => d.y - value,
            _ => return false,
        };
        // (As near as the points can be told where they are.)
        let far = p.abs().max(q.abs()).max_element();
        drift_core::tolerance::one_place(far + off, far)
    }

    /// Whether the drawing is big enough that its areas are found off the edit path: as
    /// `areas.defer` says, or by its size (never on the web).
    pub(crate) fn areas_off_the_edit_path(&self) -> bool {
        /// Entities (points and curves) from which a drawing is big.
        const BIG: usize = 30_000;
        !cfg!(target_arch = "wasm32") && self.areas.defer.unwrap_or(self.doc.len() >= BIG)
    }

    /// Whether the open edit commits before its fills follow it (see
    /// [`settle_areas`](Self::settle_areas)): on a big drawing (or as `areas.defer` says),
    /// when it has fills that may follow, and the areas of its curves aren't known yet. Their
    /// finding is then started on a thread.
    fn defer_follow(&mut self) -> bool {
        if self.importing
            || !self.areas_off_the_edit_path()
            || self.doc.fills().all(|(_, f)| f.path.is_some())
        {
            return false;
        }
        let key = self.regions_key();
        if self.regions.as_ref().is_some_and(|(k, _)| *k == key) {
            return false;
        }
        let input = self.areas_input(&key);
        if self.areas.knows(&input) {
            return false;
        }
        let prior = self.regions.as_ref().map(|(_, r)| r.clone());
        self.areas.start(input, prior);
        true
    }

    /// Let the fills of an edit committed before its areas were found follow it now (waiting
    /// for the areas if need be), in that edit's undo step.
    ///
    /// Steps pushed on top of it since (an edit made of several commits) are set aside
    /// first and made again over its followed fills, each still a step of its own. Where
    /// steps were squashed or merged into it, its fills follow in the step that holds it.
    pub fn settle_areas(&mut self) {
        let Some(pending) = self.areas.pending.take() else {
            return;
        };
        if self.doc.in_transaction() {
            self.areas.pending = Some(pending);
            return;
        }
        let depth = self.history.undo_depth();
        let pushed = self.history.recorded().checked_sub(pending.recorded);
        let later = match depth.checked_sub(pending.depth) {
            Some(n) if n > 0 && pushed == Some(n as u64) => n,
            _ => 0,
        };
        let mut aside = Vec::new();
        for _ in 0..later {
            let Some(tx) = self.history.take_last() else {
                break;
            };
            let mut back = History::default();
            back.put_back(tx.clone());
            back.undo(&mut self.doc);
            aside.push(tx);
        }
        if let Some(tx) = self.history.take_last() {
            let label = tx.label.clone();
            self.doc.reopen(tx);
            self.follow_fills();
            self.settle_array_fills();
            self.carry_hatches();
            let tx = self.doc.commit(label);
            self.history.put_back(tx);
        }
        for tx in aside.into_iter().rev() {
            self.doc.begin();
            self.doc.replay(&tx);
            // (Its arrays' copies take the fills the followed ones have now.)
            let arrays = self
                .doc
                .arrays_touched_in_transaction()
                .into_iter()
                .collect();
            drift_geom::arrays::regenerate_some(&mut self.doc, &arrays);
            let tx = self.doc.commit(tx.label.clone());
            self.history.put_back(tx);
        }
        // (The shapes shown meanwhile were the fills' before the edit.)
        self.fill_shapes = None;
        self.sync();
        self.check_caches();
    }

    /// Once a frame: the fills of an edit committed before its areas were found follow it
    /// as soon as the areas are in. True while they still wait (draw again soon).
    pub fn poll_areas(&mut self) -> bool {
        if self.areas.pending.is_none() {
            return false;
        }
        if self.areas.worker_done() {
            self.settle_areas();
        }
        self.areas.pending.is_some()
    }

    /// [`settle_areas`](Self::settle_areas) under an edit already begun: the edit is set
    /// aside, the last one's fills follow it, and the edit is made again over them.
    fn settle_before_open_edit(&mut self) {
        // (A whole-sketch option being applied goes on being that.)
        let restored = self.doc.restored_in_transaction();
        let open = self.doc.commit("");
        let mut aside = History::default();
        aside.push(open.clone());
        aside.undo(&mut self.doc);
        self.settle_areas();
        self.doc.begin();
        self.doc.replay(&open);
        if restored {
            self.doc.replays_a_restore();
        }
    }

    pub fn undo(&mut self) -> bool {
        self.settle_areas();
        let done = self.history.undo(&mut self.doc);
        // (Past the start of a block edit or a group's making, nothing is open any more;
        // back past its end, the block edit is open again.)
        self.drop_lost_edit();
        self.resume_block_edit();
        // (Fills are back as they were: whether each was kept whole across curves is found
        // again when it is next looked at, and shapes' areas and holes now.)
        self.fill_crossed.clear();
        self.refresh_shape_fills();
        self.sync();
        // (Copies that are back are picked with the rest of their array.)
        self.expand_arrays();
        self.check_caches();
        done
    }

    pub fn redo(&mut self) -> bool {
        self.settle_areas();
        let done = self.history.redo(&mut self.doc);
        // (Past the start of a block edit or a group's making, nothing is open any more;
        // back past its end, the block edit is open again.)
        self.drop_lost_edit();
        self.resume_block_edit();
        // (Fills are back as they were: whether each was kept whole across curves is found
        // again when it is next looked at, and shapes' areas and holes now.)
        self.fill_crossed.clear();
        self.refresh_shape_fills();
        self.sync();
        // (Copies that are back are picked with the rest of their array.)
        self.expand_arrays();
        self.check_caches();
        done
    }

    /// Move a point to typed coordinates (one undo step), its relations pulling the rest
    /// along. False, with nothing changed, if they hold it somewhere else.
    pub fn move_point_to(&mut self, point: EntityId, to: DVec2) -> bool {
        let Ok(from) = self.doc.point(point) else {
            return false;
        };
        if from == to {
            return true;
        }
        self.doc.begin();
        let dragged: Vec<Param> = Param::point(point).into_iter().collect();
        if !self.drag_to(&[point], to - from, &dragged) {
            // Too far for one solve: go in steps.
            const STEPS: u32 = 16;
            for _ in 0..STEPS {
                self.drag_to(&[point], (to - from) / f64::from(STEPS), &dragged);
            }
        }
        // A drag follows the target closely rather than exactly: close what's left.
        for _ in 0..4 {
            let Ok(now) = self.doc.point(point) else {
                break;
            };
            if now.distance(to) < 1e-10 {
                break;
            }
            self.drag_to(&[point], to - now, &dragged);
        }
        let allowed = 1e-6 * (1.0 + (to - from).length());
        let reached = self
            .doc
            .point(point)
            .is_ok_and(|p| p.distance(to) <= allowed);
        if !reached {
            self.doc.rollback();
            self.sync();
            return false;
        }
        self.commit("Move point")
    }

    /// Turn a line about its start to an angle (degrees anticlockwise from +X), keeping its
    /// length. False if its relations hold its direction.
    pub fn set_line_angle(&mut self, line: EntityId, degrees: f64) -> bool {
        let Some(EntityKind::Line { a, b }) = self.doc.get(line).map(|e| e.kind) else {
            return false;
        };
        let (Ok(pa), Ok(pb)) = (self.doc.point(a), self.doc.point(b)) else {
            return false;
        };
        let to = pa + DVec2::from_angle(degrees.to_radians()) * pa.distance(pb);
        self.move_point_to(b, to)
    }

    /// Move the selection (curves, block copies, the picked text and annotations) by `delta`
    /// as one undo step. An opening picked without its wall slides along it, by as much of
    /// `delta` as runs along it. `None` with nothing picked; `Some(false)` if relations hold
    /// it in place, or an opening alone can't slide that way.
    pub fn nudge(&mut self, delta: DVec2) -> Option<bool> {
        let picked: Vec<EntityId> = self.selection.iter().copied().collect();
        let instances = self.picked_instances();
        let riders = self.riders();
        if picked.is_empty() && instances.is_empty() && riders.is_empty() {
            return None;
        }
        // (What walls, openings and offsets make follows what it is made from: a wall moves
        // by its centreline, and an opening picked without its wall slides along it.)
        let moved = self.movable_ids(&picked);
        let ids = moved.ids;
        let others = !ids.is_empty() || !instances.is_empty() || !riders.is_empty();
        if !others
            && (!self.guard_owned(&picked, crate::walls::Op::Move) || moved.slides.is_empty())
        {
            return Some(false);
        }
        let arrays = self.arrays_moving(&ids, &instances);
        self.doc.begin();
        self.move_instances(&instances, delta);
        if !ids.is_empty() {
            let dragged: Vec<Param> = self
                .doc
                .defining_points(ids.iter().copied())
                .iter()
                .copied()
                .flat_map(Param::point)
                .collect();
            if !self.drag_to(&ids, delta, &dragged) {
                self.doc.rollback();
                self.sync();
                return Some(false);
            }
        }
        let slid = self.slide_openings_by(&moved.slides, delta);
        if !others && !slid {
            self.doc.rollback();
            self.sync();
            return Some(false);
        }
        self.place_arrays(&arrays, crate::arrays::ArrayMotion::Move(delta));
        self.place_riders(&riders, &|p| p + delta);
        if let Some(seed) = &mut self.selected_region {
            *seed += delta;
        }
        Some(self.commit("Nudge"))
    }
}
