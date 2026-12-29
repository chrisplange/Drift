//! Adding, checking and removing relations and dimensions.

use super::*;

/// The entities a keeping try is solved over, and the points of the rest of the drawing
/// (see `Editor::try_scope`).
type TryScope = (
    std::rc::Rc<HashSet<EntityId>>,
    std::rc::Rc<Vec<(EntityId, DVec2)>>,
);

#[cfg(test)]
thread_local! {
    /// Take every keeping try twice, over the whole drawing and as it is taken, and compare
    /// (see `Editor::keep_in_place`): set by a test, or for a whole run with
    /// `DRIFT_CHECK_TRIES`.
    pub(crate) static CHECK_TRIES: std::cell::Cell<bool> =
        std::cell::Cell::new(std::env::var_os("DRIFT_CHECK_TRIES").is_some());
}

#[cfg(test)]
thread_local! {
    /// How many keeping tries were solved over their part alone (`Editor::try_scope`).
    pub(crate) static TRIES_OVER_A_PART: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn check_tries() -> bool {
    CHECK_TRIES.with(|c| c.get())
}

/// How far a typed radius may move any point of the sketch, as a multiple of the radius's
/// change, and still keep its round's centre where it is ([`Editor::went_past_the_change`]).
/// Kept, what is tangent to the round moves by the change itself, and a corner between two
/// tangent lines by the change over sin(half its angle): twice at 60°, four times at about
/// 29°. Four keeps the centre in every corner down to that (at two, round-off decided a 60°
/// corner's, and a 30° triangle's centre moved where keeping it was the smaller move: the
/// review of #687), and leaves no room for a line flung along itself, which goes hundreds of
/// times the change.
const PAST_THE_CHANGE: f64 = 4.0;

/// Which shapes a relation's solve keeps (see [`Editor::check_new_constraints`]).
#[derive(Clone, Copy)]
enum Shapes {
    /// Every line's length and direction and every arc's radius ([`Editor::kept_shapes`]).
    Kept,
    /// As before: the rest's directions and radii only, nothing of what the relations name
    /// ([`Editor::kept_shapes_as_before`]).
    AsBefore,
    /// As [`Kept`](Self::Kept), but the lines the relations name turn rather than stretch:
    /// they keep their lengths, and the lines joined to their moving ends give up their
    /// directions to let them (see [`Editor::kept_shapes_turned`]). Only for a typed size,
    /// tried after the first solve (see [`Editor::solve_typed_size`]).
    Turned,
    /// As [`Kept`](Self::Kept), but the lines tangent to a round a typed radius or diameter
    /// sizes turn: they give up their directions, so the round grows about its centre with
    /// them turning to stay tangent (see [`Editor::keep_centre_turning_tangents`]).
    TangentsTurn,
}

/// How many times its length a line may grow (or shrink) in a typed size's solve turning
/// its named lines ([`Shapes::Turned`]) before that solve counts as flung, or collapsed,
/// and the first solve stands.
const FLUNG: f64 = 3.0;

/// Within how many times its length a line still counts as having kept it, when a solve that
/// keeps nothing in place is weighed against one that flung a line (see
/// [`Editor::better_not_kept`]).
const KEPT_LENGTH: f64 = 1.01;

/// How many times an edit that grew a round nothing lets grow is solved again with the
/// rounds it grew pinned (see [`Editor::hold_held_rounds`]).
const HOLD_TRIES: usize = 3;

/// Why a dimension on a block copy can't drive.
const MEASURES_COPY: &str = "a dimension to a block copy only measures: edit the block to change its size, or move \
     the copy";

/// How nearly a line must lie along a typed distance's slide (the sine of the angle between
/// them) to stretch rather than be carried (see `Editor::slide_typed_distance`): drawn level
/// is level to round-off, not exactly (a rectangle drawn on the grid, saved and opened again,
/// had a side 4.7e-9 off), and what is left over the solve meets.
const ALONG_THE_SLIDE: f64 = 1e-4;

/// How far, relatively, a relation may be off and still count as met when a typed size's
/// slide is checked for what it broke (as `drift_solver::unmet` takes it; the drag
/// properties' slack).
const SLIDE_SLACK: f64 = 1e-8;

/// Why a value typed into an angle about a point is refused.
pub const ANGLE_RANGE: &str = "An angle by three points is from 0° to 360°";

impl Editor {
    /// Add constraints as one undoable step. Refused if they conflict with the existing ones
    /// or add nothing new.
    pub fn add_constraints(
        &mut self,
        label: &str,
        constraints: &[Constraint],
    ) -> Result<Vec<ConstraintId>, EditError> {
        self.add_constraints_keeping(label, constraints, None, false)
    }

    /// [`add_constraints`](Self::add_constraints) for relations and dimensions the user adds
    /// between what they picked: the [active](Self::active) element (the last picked) stays
    /// where it can, and the others conform to it (#333).
    pub fn add_picked_constraints(
        &mut self,
        label: &str,
        constraints: &[Constraint],
    ) -> Result<Vec<ConstraintId>, EditError> {
        self.add_constraints_keeping(label, constraints, self.active(), false)
    }

    /// `typed`: a size typed into the inspector, held to a typed size's rule that radii
    /// never grow (see [`hold_held_rounds`](Self::hold_held_rounds)).
    fn add_constraints_keeping(
        &mut self,
        label: &str,
        constraints: &[Constraint],
        keep: Option<EntityId>,
        typed: bool,
    ) -> Result<Vec<ConstraintId>, EditError> {
        // A dimension that holds an opening (#777) is no relation for the solver.
        for c in constraints {
            match self.opening_dim_new(c) {
                None => {}
                Some(Ok(())) if constraints.len() == 1 => {
                    return self.add_opening_dimension(*c, None).map(|id| vec![id]);
                }
                Some(Ok(())) => {
                    return Err(EditError::Invalid(
                        "Add a dimension on an opening on its own".into(),
                    ));
                }
                Some(Err(why)) => return Err(EditError::Invalid(why)),
            }
        }
        // A wall's faces hold relations that can be lowered onto its centreline; its
        // corners follow its joins.
        if let Some(why) = constraints.iter().find_map(|c| self.refused_on_walls(c)) {
            return Err(EditError::Invalid(why));
        }
        // Fix where it is (a fix that moves geometry, from a script say, is solved as below).
        if !constraints.is_empty() && constraints.iter().all(|c| self.fixes_in_place(c)) {
            return self.add_fixes(label, constraints);
        }
        let mut before = self.analysis().clone();
        let degenerate_before = drift_solver::degenerate_entities(&self.doc);
        // A gap between circles holds them concentric too, in the same step, where nothing
        // does yet: picked with centres that merely sit together, they would otherwise drift
        // apart with the gap still on them. (Its id isn't returned: it is the gap's.)
        let mut all: Vec<Constraint> = constraints.to_vec();
        for c in constraints {
            if let Constraint::RadialGap { a, b, .. } = *c
                && !self.centres_held_together(a, b, &all)
                && let Some(repeated) = self.repeats(Constraint::Concentric { a, b })
            {
                // (What of it the drawing holds already isn't the gap's to be refused for.)
                before.dependent_equations += repeated;
                all.push(Constraint::Concentric { a, b });
            }
        }
        self.doc.begin();
        let mut ids = Vec::new();
        for c in &all {
            match self.doc.add_constraint(*c) {
                Ok(id) => ids.push(id),
                Err(e) => {
                    self.doc.rollback();
                    self.sync();
                    return Err(EditError::Invalid(e.to_string()));
                }
            }
            self.settle_fillet(c);
            self.turn_in_line(c, keep);
        }
        self.check_new_constraints(label, &ids, &before, &degenerate_before, keep, typed)?;
        ids.truncate(constraints.len());
        Ok(ids)
    }

    /// Whether the centres of circles or arcs `a` and `b` are kept together already: the
    /// same point, or joined through Coincident, Concentric and Coradial relations (those on
    /// the sketch and those in `adding`).
    fn centres_held_together(&self, a: EntityId, b: EntityId, adding: &[Constraint]) -> bool {
        let centre = |id: EntityId| match self.doc.get(id).map(|e| e.kind) {
            Some(EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. }) => {
                Some(center)
            }
            _ => None,
        };
        let (Some(ca), Some(cb)) = (centre(a), centre(b)) else {
            return false;
        };
        let relations: Vec<Constraint> = self
            .doc
            .constraints()
            .map(|(_, c)| *c)
            .chain(adding.iter().copied())
            .collect();
        let mut seen: HashSet<EntityId> = HashSet::new();
        let mut todo = vec![ca];
        while let Some(p) = todo.pop() {
            if p == cb {
                return true;
            }
            if !seen.insert(p) {
                continue;
            }
            for c in &relations {
                match *c {
                    Constraint::Coincident { a: x, b: y } if x == p || y == p => {
                        todo.push(if x == p { y } else { x });
                    }
                    Constraint::Concentric { a: x, b: y } | Constraint::Coradial { a: x, b: y } => {
                        let (cx, cy) = (centre(x), centre(y));
                        if cx == Some(p) {
                            todo.extend(cy);
                        } else if cy == Some(p) {
                            todo.extend(cx);
                        }
                    }
                    _ => {}
                }
            }
        }
        false
    }

    /// How many of relation `c`'s equations the drawing holds already, with `c` met as drawn;
    /// None where it holds them all, so that `c` would add nothing (two centres each fixed at
    /// one spot are concentric already, #523). Centres held only level with each other can
    /// still come apart sideways: Concentric adds that. The drawing is left as it was.
    fn repeats(&mut self, c: Constraint) -> Option<usize> {
        let analyze = |ed: &Self| drift_solver::analyze_with(&ed.doc, ed.lowering().as_deref());
        // (As it is now: inside a script's batch it may have changed since the last sync.)
        let base = analyze(self);
        self.doc.begin();
        let repeated = match self.doc.add_constraint(c) {
            Ok(_) => {
                let with = analyze(self);
                let adds_nothing = with.converged && with.dof == base.dof;
                (!adds_nothing)
                    .then(|| (with.dependent_equations).saturating_sub(base.dependent_equations))
            }
            Err(_) => Some(0),
        };
        self.doc.rollback();
        repeated
    }

    /// Fix geometry where it is (one undoable step), pinning only what is still free (#203):
    /// each point fully if nothing holds it yet, else just its x or y if one is still free,
    /// and each radius not yet set. A pin the relations and dimensions already there imply is
    /// left out, so Fix never over-defines. Refused, saying so, if nothing is left to pin, or
    /// if a pin conflicts (naming what it conflicts with).
    pub(super) fn add_fixes(
        &mut self,
        label: &str,
        fixes: &[Constraint],
    ) -> Result<Vec<ConstraintId>, EditError> {
        let lowering = self.lowering();
        let analyze = |doc: &Document| drift_solver::analyze_with(doc, lowering.as_deref());
        // Measured against the drawing as it is now (inside a script's batch it may have
        // changed since the last sync).
        let base = analyze(&self.doc);
        let dependent = base.dependent_equations;
        // (A pin merged with one already there may show either as the redundant one.)
        let new_redundant =
            |r: &SolveReport| r.redundant.iter().any(|c| !base.redundant.contains(c));
        let new_conflicts = |r: &SolveReport| {
            !r.converged && r.conflicts.iter().any(|c| !base.conflicts.contains(c))
        };
        self.doc.begin();
        // Usually nothing holds what is fixed yet: all of it is kept, in one go.
        let ids: Vec<ConstraintId> = fixes
            .iter()
            .filter_map(|c| self.doc.add_constraint(*c).ok())
            .collect();
        let report = analyze(&self.doc);
        if ids.len() == fixes.len()
            && !new_conflicts(&report)
            && report.dependent_equations == dependent
            && !new_redundant(&report)
        {
            self.commit(label);
            return Ok(ids);
        }
        self.doc.rollback();
        // Else one pin at a time, keeping those that hold something new.
        self.doc.begin();
        let mut kept = Vec::new();
        let mut conflict = None;
        for c in fixes {
            let tries = match *c {
                Constraint::Fix { point, at } => vec![
                    *c,
                    Constraint::FixX { point, x: at.x },
                    Constraint::FixY { point, y: at.y },
                ],
                other => vec![other],
            };
            for (i, pin) in tries.into_iter().enumerate() {
                let Ok(id) = self.doc.add_constraint(pin) else {
                    continue;
                };
                let report = analyze(&self.doc);
                if new_conflicts(&report) {
                    conflict = conflict.or_else(|| {
                        report
                            .conflicts
                            .iter()
                            .find(|c| **c != id && !kept.contains(*c))
                            .copied()
                    });
                    self.doc.remove_constraint(id);
                } else if new_redundant(&report) || report.dependent_equations > dependent {
                    self.doc.remove_constraint(id);
                } else {
                    kept.push(id);
                    if i == 0 {
                        // The whole point: its x and y alone are not tried.
                        break;
                    }
                }
            }
        }
        if let Some(other) = conflict {
            self.doc.rollback();
            self.sync();
            let what = self
                .doc
                .constraint(other)
                .map_or("a relation".to_owned(), |c| {
                    let kind = if c.is_dimension() {
                        "dimension"
                    } else {
                        "relation"
                    };
                    format!("the {} {kind}", c.type_name())
                });
            return Err(EditError::Invalid(format!("it conflicts with {what}")));
        }
        if kept.is_empty() {
            self.doc.rollback();
            self.sync();
            return Err(EditError::FullyDefined(self.fixed_name()));
        }
        self.commit(label);
        Ok(kept)
    }

    /// Whether `c` pins a point or a radius where it already is.
    pub(super) fn fixes_in_place(&self, c: &Constraint) -> bool {
        let same = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0);
        let at = |point| self.doc.point(point).ok();
        match *c {
            Constraint::Fix { point, at: to } => {
                at(point).is_some_and(|p| same(p.x, to.x) && same(p.y, to.y))
            }
            Constraint::FixX { point, x } => at(point).is_some_and(|p| same(p.x, x)),
            Constraint::FixY { point, y } => at(point).is_some_and(|p| same(p.y, y)),
            Constraint::FixRadius { curve, radius } => {
                drift_solver::radius_of(&self.doc, curve).is_some_and(|r| same(r, radius))
            }
            _ => false,
        }
    }

    /// What is being fixed, for messages: "this line is", "these 3 are", ….
    pub fn fixed_name(&self) -> String {
        let curves: Vec<EntityKind> = self
            .selection
            .iter()
            .filter_map(|id| self.doc.get(*id).map(|e| e.kind))
            .collect();
        match curves.as_slice() {
            [one] => format!("this {} is", one.type_name().to_lowercase()),
            [] => "it is".to_owned(),
            many => format!("these {} are", many.len()),
        }
    }

    /// Solve after constraints `ids` were made active in the open transaction, and commit it,
    /// or roll it back if they conflict, collapse geometry or add nothing new. `keep`: the
    /// active element, which stays where it can (see [`kept_entity`](Self::kept_entity)).
    /// `typed`: a size typed into the inspector, which grows no round that nothing lets grow
    /// (see [`hold_held_rounds`](Self::hold_held_rounds)).
    pub(super) fn check_new_constraints(
        &mut self,
        label: &str,
        ids: &[ConstraintId],
        before: &SolveReport,
        degenerate_before: &[EntityId],
        keep: Option<EntityId>,
        typed: bool,
    ) -> Result<(), EditError> {
        let named: HashSet<EntityId> = ids
            .iter()
            .filter_map(|id| self.doc.constraint(*id))
            .flat_map(|c| c.entities())
            .collect();
        if self.makes_a_tie() {
            self.doc.rollback();
            self.sync();
            return Err(EditError::Invalid(links::TIES_PLAN.into()));
        }
        let keep = self.kept_entity(keep, &named, before);
        let drawn = self.points_and_circles();
        let turned: Vec<ConstraintId> = (ids.iter().copied())
            .filter(|id| self.turn_new_angle(*id))
            .collect();
        let mut start = self.points_and_circles();
        let solve_from = |ed: &mut Self, start: &Geometry| {
            let mut error = ed.solve_new_relations(
                ids,
                &named,
                keep,
                before,
                degenerate_before,
                start,
                Shapes::Kept,
            );
            // A curve shrunk to a sliver counts as collapsed here: a line's direction is kept
            // at any length, so a solve that must turn lines can meet the relations by
            // shrinking one to nearly nothing, short of the zero the analysis reads as
            // collapsed, and too small to see or pick. (Solved as before then, a sliver is
            // only ever left where that solve leaves one, so the bar can be generous: a
            // thousandth of the curve.)
            if error.is_none() && ed.left_a_sliver(start) {
                error = Some(EditError::Degenerate);
            }
            // The shapes are preferences: where keeping them leaves the relations refused
            // (they can lead the solve to a configuration the analysis reads as collapsed, or
            // as one where the relation adds nothing: a line kept at its length landing on
            // another's line) or a sliver, the relations are solved as before, from the
            // geometry as it was, and added if that adds them. So keeping shapes never
            // refuses a relation, nor adds one by leaving a sliver where it was solved as
            // before.
            if error.is_some() {
                ed.restore_geometry(start);
                error = ed.solve_new_relations(
                    ids,
                    &named,
                    keep,
                    before,
                    degenerate_before,
                    start,
                    Shapes::AsBefore,
                );
                // (An angle about a point can't be met by shutting one of its sides, though.)
                if error.is_none() && ed.shut_a_side(start) {
                    error = Some(EditError::Degenerate);
                }
            }
            error
        };
        let mut error = solve_from(self, &start);
        // (An angle about a point turned by its second side can turn by its first.)
        if error.is_some() && !turned.is_empty() {
            self.restore_geometry(&drawn);
            for id in turned {
                self.turn_side(id, true, true);
            }
            start = self.points_and_circles();
            error = solve_from(self, &start);
        }
        let solve = |ed: &mut Self| solve_from(ed, &start);
        // A size typed into the inspector grows no round, as when it is typed again later.
        if typed && error.is_none() {
            error = self.hold_held_rounds(&start, &start, &named, None, solve);
        }
        if let Some(error) = error {
            self.doc.rollback();
            self.sync();
            return Err(error);
        }
        if !self.commit(label) && self.doc.has_links() {
            return Err(self.why_undone());
        }
        Ok(())
    }

    /// Whether an edit from `start` all but shut a side of an angle about a point: with next to no
    /// length it can point any way. That is under a hundredth of what it was, and of what it is
    /// joined to now (all of it asked to be small is not shut). Not one a distance sizes: that
    /// long is what it was asked to be.
    pub(crate) fn shut_a_side(&self, start: &Geometry) -> bool {
        let angles = self.point_angles(None);
        if angles.is_empty() {
            return false;
        }
        let was: HashMap<EntityId, DVec2> = start.points.iter().copied().collect();
        angles.iter().any(|&[at, a, b]| {
            [a, b].into_iter().any(|p| {
                let (Some(c0), Some(p0)) = (was.get(&at), was.get(&p)) else {
                    return false;
                };
                let (Ok(c), Ok(now)) = (self.doc.point(at), self.doc.point(p)) else {
                    return false;
                };
                let long = c.distance(now);
                if long >= 1e-2 * c0.distance(*p0) || self.sized_apart(at, p) {
                    return false;
                }
                let joined = drift_solver::connected_with(&self.doc, [at], None);
                let reach = (joined.into_iter())
                    .filter_map(|e| self.doc.point(e).ok())
                    .map(|q| c.distance(q))
                    .fold(0.0, f64::max);
                long < 1e-2 * reach || long < 1e-5 * c0.distance(*p0)
            })
        })
    }

    /// Whether a line or an arc's or circle's radius is now under a thousandth of what it was
    /// in `start` (and not already nothing there): left a sliver. A side of an angle about a
    /// point too ([`shut_a_side`](Self::shut_a_side)).
    pub(crate) fn left_a_sliver(&self, start: &Geometry) -> bool {
        let was: HashMap<EntityId, DVec2> = start.points.iter().copied().collect();
        let radius_was: HashMap<EntityId, f64> = start.circles.iter().copied().collect();
        let shrunk = |before: f64, now: f64| before > 0.0 && now < 1e-3 * before;
        let between = |a: EntityId, b: EntityId| {
            let (Some(a0), Some(b0)) = (was.get(&a), was.get(&b)) else {
                return false;
            };
            let (Ok(a1), Ok(b1)) = (self.doc.point(a), self.doc.point(b)) else {
                return false;
            };
            shrunk(a0.distance(*b0), a1.distance(b1))
        };
        self.doc.iter().any(|(id, e)| match e.kind {
            EntityKind::Line { a, b } => between(a, b),
            EntityKind::Arc { center, start, .. } => between(center, start),
            EntityKind::Circle { radius, .. } => {
                radius_was.get(&id).is_some_and(|&r0| shrunk(r0, radius))
            }
            _ => false,
        }) || self.shut_a_side(start)
    }

    /// Solve new constraints `ids` (naming `named`) keeping `shapes`, and the active element
    /// `keep` where it can stay, and say why they are refused, if they are (see
    /// [`check_new_constraints`](Self::check_new_constraints)). `start`: the document as the
    /// edit found it.
    #[allow(clippy::too_many_arguments)]
    fn solve_new_relations(
        &mut self,
        ids: &[ConstraintId],
        named: &HashSet<EntityId>,
        keep: Option<EntityId>,
        before: &SolveReport,
        degenerate_before: &[EntityId],
        start: &Geometry,
        shapes: Shapes,
    ) -> Option<EditError> {
        // The active element stays exactly where it is when the relations can be met that
        // way; otherwise they are solved exactly as without it, from the geometry as it was.
        let mut kept = keep
            .is_some_and(|k| self.keep_in_place(ids, named, k, degenerate_before, start, shapes));
        // (A typed radius or diameter only, as `solve_typed_size_keeping` has it: any other
        // relation is solved once, as it always was. Solved again from where the first
        // landed, a Perpendicular or Parallel with the active element could land where it
        // was refused: a stalled solve, a line folded back onto its neighbour.)
        if !kept
            && matches!(shapes, Shapes::Kept)
            && !self.sized_rounds(ids).is_empty()
            && let Some(k) = keep
        {
            self.solve_new_constraints(ids, named.clone(), None, shapes);
            kept = self.keep_centre_turning_tangents(ids, named, k, degenerate_before, start);
        }
        // Where it was kept, this is the same solve again from where that one landed, and
        // expected to take no step at all: the relations are met, and every preference is
        // measured from where the geometry already is. Its analysis is what the checks below
        // read (the keeping solve's own, with the active element pinned as it landed, would
        // count too little left free). If it ever did take a step, its result is today's
        // solve from a met state, and stands.
        let report = self.solve_new_constraints(ids, named.clone(), None, shapes);
        self.relation_kept = Some((kept, report.iterations));
        if self.new_conflicts(&report) {
            Some(EditError::Conflict)
        } else if self.new_degeneracy(degenerate_before) {
            Some(EditError::Degenerate)
        } else if ids.iter().all(|id| report.redundant.contains(id))
            || report.dof == before.dof
            || (report.dependent_equations > before.dependent_equations
                && !self.only_relations(ids))
        {
            Some(EditError::Redundant)
        } else {
            None
        }
    }

    /// Solve constraints `ids` (active in the open transaction, naming `named`) with `keep`
    /// carried, keeping `shapes`: true if it stayed exactly where it is; else the geometry is
    /// put back as it is in `saved` (a copy taken earlier in the open transaction), and false
    /// (see [`check_new_constraints`](Self::check_new_constraints)).
    fn keep_in_place(
        &mut self,
        ids: &[ConstraintId],
        named: &HashSet<EntityId>,
        keep: EntityId,
        degenerate_before: &[EntityId],
        saved: &Geometry,
        shapes: Shapes,
    ) -> bool {
        #[cfg(test)]
        if check_tries() {
            // The try over the whole drawing, then (from the same geometry) the try as it
            // is taken: the same verdict and the same geometry, to the bit.
            let from = self.points_and_circles();
            let whole =
                self.keep_in_place_in(ids, named, keep, degenerate_before, saved, shapes, true);
            let whole_left = self.points_and_circles();
            self.restore_geometry(&from);
            let taken =
                self.keep_in_place_in(ids, named, keep, degenerate_before, saved, shapes, false);
            let left = self.points_and_circles();
            let bits = |g: &Geometry| {
                let points: Vec<_> = g
                    .points
                    .iter()
                    .map(|(id, p)| (*id, p.x.to_bits(), p.y.to_bits()))
                    .collect();
                let circles: Vec<_> = g.circles.iter().map(|(id, r)| (*id, r.to_bits())).collect();
                (points, circles)
            };
            assert_eq!(
                whole, taken,
                "the keeping try's verdict, whole drawing and its part"
            );
            assert!(
                bits(&whole_left) == bits(&left),
                "the keeping try's geometry, whole drawing and its part"
            );
            return taken
                && !self.better_not_kept(ids, named, keep, degenerate_before, saved, shapes);
        }
        self.keep_in_place_in(ids, named, keep, degenerate_before, saved, shapes, false)
            && !self.better_not_kept(ids, named, keep, degenerate_before, saved, shapes)
    }

    /// After constraints `ids` were met with an element kept in place: whether that flung a
    /// line they don't name (past [`FLUNG`] times its length, or under that share of it)
    /// where the solve without it (or, for a size, with another of those it names kept in its
    /// stead) leaves every such line its length. An active wall squared
    /// to one leg of an L left the other leg 18 m long from 4, and the plain solve turned
    /// both walls and stretched nothing (the late review of #860). True with the drawing as
    /// that solve left it; else it is left as it was kept. (Not by which moves less: keeping
    /// one always moves the other farther than the two sharing the change. And not where the
    /// plain solve stretches such a line too: an Equal side's opposite follows it, kept or
    /// not. A typed radius has its own rule: `went_past_the_change`.)
    fn better_not_kept(
        &mut self,
        ids: &[ConstraintId],
        named: &HashSet<EntityId>,
        keep: EntityId,
        degenerate_before: &[EntityId],
        saved: &Geometry,
        shapes: Shapes,
    ) -> bool {
        if !self.sized_rounds(ids).is_empty() {
            return false;
        }
        // (A face's centreline is what a relation on it names.)
        let centres = drift_geom::walls::lower::centrelines_of(&self.doc, named.iter().copied());
        let mut asked = named.clone();
        asked.extend(centres.values().map(|(centre, _)| *centre));
        if !self.resized_a_line(saved, &asked, FLUNG) {
            return false;
        }
        let kept = self.points_and_circles();
        self.restore_geometry(saved);
        let report = self.solve_new_constraints(ids, named.clone(), None, shapes);
        if !self.new_conflicts(&report)
            && !self.unfinished(&report)
            && !self.new_degeneracy(degenerate_before)
            && !self.left_a_sliver(saved)
            && !self.resized_a_line(saved, &asked, KEPT_LENGTH)
        {
            return true;
        }
        self.restore_geometry(saved);
        // (Not for relations: Equal to a longer active line, met by shortening that one
        // instead, would stretch nothing either.)
        let mut others: Vec<EntityId> = if self.only_relations(ids) {
            Vec::new()
        } else {
            (named.iter())
                .map(|e| centres.get(e).map_or(*e, |(centre, _)| *centre))
                .filter(|e| *e != keep)
                .collect()
        };
        others.sort_unstable();
        others.dedup();
        for other in others {
            if self.keep_in_place_in(ids, named, other, degenerate_before, saved, shapes, false)
                && !self.left_a_sliver(saved)
                && !self.resized_a_line(saved, &asked, KEPT_LENGTH)
            {
                return true;
            }
            self.restore_geometry(saved);
        }
        self.restore_geometry(&kept);
        false
    }

    /// Whether a line not in `asked` is now over `times` its length in `saved`, or under that
    /// share of it.
    fn resized_a_line(&self, saved: &Geometry, asked: &HashSet<EntityId>, times: f64) -> bool {
        let was: HashMap<EntityId, DVec2> = saved.points.iter().copied().collect();
        self.doc.iter().any(|(id, e)| match e.kind {
            EntityKind::Line { a, b } if !asked.contains(&id) => {
                let (Some(a0), Some(b0), Ok(a1), Ok(b1)) = (
                    was.get(&a),
                    was.get(&b),
                    self.doc.point(a),
                    self.doc.point(b),
                ) else {
                    return false;
                };
                let (l0, l1) = (a0.distance(*b0), a1.distance(b1));
                l0 > 0.0 && (l1 > times * l0 || l1 * times < l0)
            }
            _ => false,
        })
    }

    /// [`keep_in_place`](Self::keep_in_place); `whole`: solved over the whole drawing, as
    /// every try was before #351 (see [`try_scope`](Self::try_scope)).
    #[allow(clippy::too_many_arguments)]
    fn keep_in_place_in(
        &mut self,
        ids: &[ConstraintId],
        named: &HashSet<EntityId>,
        keep: EntityId,
        degenerate_before: &[EntityId],
        saved: &Geometry,
        shapes: Shapes,
        whole: bool,
    ) -> bool {
        let held = self.doc.defining_points([keep]);
        let at = |doc: &Document| -> Vec<Option<DVec2>> {
            held.iter().map(|p| doc.point(*p).ok()).collect()
        };
        let start = at(&self.doc);
        let report = self.solve_new_constraints_in(ids, named.clone(), Some(keep), shapes, whole);
        // Kept only where it landed exactly (`==`, no tolerance): the solver's landing goes
        // on only from groups already exactly on their targets, solves again with them
        // pinned (written back as they were), and puts the weighted values back where that
        // fails; so the active element's points are either exactly where they were or didn't
        // land at all. A tolerance would let a near miss through: the weighted result, which
        // can push the rest of the sketch aside to spare the active element. (A point of it
        // that is fully defined isn't among the targets, and doesn't move either.)
        // (Whether it stayed comes before what reads the whole drawing: a try that moved
        // it is over.)
        let landed = !self.new_conflicts(&report)
            && !self.unfinished(&report)
            && at(&self.doc) == start
            && !self.new_degeneracy(degenerate_before)
            && !self.went_past_the_change(ids, saved);
        if !landed {
            self.restore_geometry(saved);
        }
        landed
    }

    /// Whether a typed radius or diameter among `ids`, solved with its round's centre kept
    /// (#678), moved a point of the sketch more than [`PAST_THE_CHANGE`] times the radius's
    /// change from where it was in `saved`. Keeping the centre is the smaller move where the
    /// round grows or shrinks about it and what is tangent to it follows by the change; where
    /// the sketch can only follow by going much further (a plumb line tangent to a circle, held
    /// sideways at one end, slid 111 mm along itself for a change of 0.1: the review of #687),
    /// the centre moves instead, as SolidWorks, Onshape and Fusion move as little as they can.
    fn went_past_the_change(&self, ids: &[ConstraintId], saved: &Geometry) -> bool {
        if self.sized_rounds(ids).is_empty() {
            return false;
        }
        let was: HashMap<EntityId, DVec2> = saved.points.iter().copied().collect();
        let radius_was = |round: EntityId| match self.doc.get(round).map(|e| e.kind) {
            Some(EntityKind::Circle { .. }) => saved
                .circles
                .iter()
                .find(|(id, _)| *id == round)
                .map(|(_, r)| *r),
            Some(EntityKind::Arc { center, start, .. }) => {
                Some(was.get(&center)?.distance(*was.get(&start)?))
            }
            _ => None,
        };
        let change = ids
            .iter()
            .filter_map(|id| match self.doc.constraint(*id).copied()? {
                Constraint::Radius { curve, value } => Some((curve, value)),
                Constraint::Diameter { curve, value } => Some((curve, value / 2.0)),
                _ => None,
            })
            .filter_map(|(round, r)| Some((r - radius_was(round)?).abs()))
            .fold(None, |most: Option<f64>, c| {
                Some(most.map_or(c, |m| m.max(c)))
            });
        let Some(change) = change else {
            return false;
        };
        let (most, bar) = self.most_moved(saved);
        most > PAST_THE_CHANGE * change + bar
    }

    /// How far the point that moved most since `saved` moved, and the bar such moves are
    /// judged by (nothing moves less than round-off).
    fn most_moved(&self, saved: &Geometry) -> (f64, f64) {
        let (mut most, mut size) = (0.0_f64, 0.0_f64);
        for (id, p0) in &saved.points {
            size = size.max(p0.abs().max_element());
            if let Ok(p) = self.doc.point(*id) {
                most = most.max(p.distance(*p0));
            }
        }
        (most, 1e-9 * (1.0 + size))
    }

    /// After a typed radius or diameter among `ids` couldn't be landed with its round's
    /// centre `keep` kept and every line's direction with it (it went past the change:
    /// [`went_past_the_change`](Self::went_past_the_change)), and was solved without it (as
    /// in the document now): the centre kept again, with
    /// the lines tangent to the round turning to stay so ([`Shapes::TangentsTurn`]). Kept
    /// lines keep their directions, so a round between two (a slot's end, its other end not
    /// Equal) could grow about its centre only with the other end slid far along them, and
    /// without the centre the solve slid the round itself: 108 mm for a change of 0.1 to 10
    /// (#690). Taken where it lands with nothing past the change and moves the sketch no
    /// farther than the solve without it did; else that one stands, as it is (a line flung along
    /// itself where the centre moving by the change meets the size: the review of #687,
    /// which this leaves alone). The smaller move decides, not whether the solve without it
    /// went past the change: a large size hides a slide of the same length (R20 typed 60
    /// slid the round 119 mm, under four times the 40 it changed by: #763). True if taken.
    fn keep_centre_turning_tangents(
        &mut self,
        ids: &[ConstraintId],
        named: &HashSet<EntityId>,
        keep: EntityId,
        degenerate_before: &[EntityId],
        saved: &Geometry,
    ) -> bool {
        if self.tangent_to_sized_rounds(ids).is_empty() {
            return false;
        }
        let (most_without, bar) = self.most_moved(saved);
        let without = self.points_and_circles();
        self.restore_geometry(saved);
        let kept = self.keep_in_place(
            ids,
            named,
            keep,
            degenerate_before,
            saved,
            Shapes::TangentsTurn,
        ) && self.most_moved(saved).0 <= most_without + bar;
        if !kept {
            self.restore_geometry(&without);
        }
        kept
    }

    /// The rounds whose radius or diameter is among `ids`.
    fn sized_rounds(&self, ids: &[ConstraintId]) -> HashSet<EntityId> {
        ids.iter()
            .filter_map(|id| match self.doc.constraint(*id)? {
                Constraint::Radius { curve, .. } | Constraint::Diameter { curve, .. } => {
                    Some(*curve)
                }
                _ => None,
            })
            .collect()
    }

    /// The rounds Tangent to `curve`.
    fn tangent_rounds_of(&self, curve: EntityId) -> impl Iterator<Item = EntityId> + '_ {
        self.doc
            .constraints_on(curve)
            .filter_map(move |c| match *self.doc.constraint(c)? {
                Constraint::Tangent { a, b } if a == curve => Some(b),
                Constraint::Tangent { a, b } if b == curve => Some(a),
                _ => None,
            })
    }

    /// The lines Tangent to a round whose radius or diameter is among `ids`.
    fn tangent_to_sized_rounds(&self, ids: &[ConstraintId]) -> HashSet<EntityId> {
        let is_line = |id: EntityId| {
            matches!(
                self.doc.get(id).map(|e| e.kind),
                Some(EntityKind::Line { .. })
            )
        };
        self.sized_rounds(ids)
            .into_iter()
            .flat_map(|round| self.tangent_rounds_of(round))
            .filter(|&id| is_line(id))
            .collect()
    }

    /// The centres of the other rounds the lines tangent to a round sized among `ids` are
    /// tangent to (a slot's other end).
    fn centres_beyond_tangents(&self, ids: &[ConstraintId]) -> HashSet<EntityId> {
        let sized = self.sized_rounds(ids);
        self.tangent_to_sized_rounds(ids)
            .into_iter()
            .flat_map(|line| self.tangent_rounds_of(line).collect::<Vec<_>>())
            .filter(|round| !sized.contains(round))
            .filter_map(|round| self.centre_of(round))
            .collect()
    }

    /// What stays put when a size is typed for constraint `c` (#348, as for a relation
    /// since #333): a round's centre for its radius or diameter (#678: the round grows or
    /// shrinks about it, and what is tangent to it moves by the change alone, as in
    /// SolidWorks, Onshape and Fusion); else the [active](Self::active) element if `c` names
    /// it; else the line of a point-to-line distance (the reference: the point moves); else
    /// the first element `c` names (a distance's first point, so a line's start; an angle's
    /// first line). Whether it can stay is [`kept_entity`](Self::kept_entity)'s to say.
    pub(super) fn typed_keep(&self, c: &Constraint) -> Option<EntityId> {
        if let Constraint::Radius { curve, .. } | Constraint::Diameter { curve, .. } = *c
            && let Some(centre) = self.centre_of(curve)
        {
            return Some(centre);
        }
        if let Some(active) = self.active()
            && c.entities().any(|e| e == active)
        {
            return Some(active);
        }
        match *c {
            Constraint::PointLineDistance { line, .. } => Some(line),
            _ => c.entities().next(),
        }
    }

    /// For a size typed for `c` (not changed or added yet): what can stay put (see
    /// [`typed_keep`](Self::typed_keep)), judged by the analysis as it is now.
    fn typed_kept_entity(&self, c: &Constraint) -> Option<EntityId> {
        let named: HashSet<EntityId> = c.entities().collect();
        self.kept_entity(self.typed_keep(c), &named, self.analysis())
    }

    /// The solve after new constraints `ids`, naming `named`, were added (see
    /// [`check_new_constraints`](Self::check_new_constraints)). `keep`: the active element
    /// they keep, if any: it is carried (the rank a drag carries geometry at), so the solve
    /// lands it again exactly where it was if it can, and the others named take up the
    /// change. Its points are all carried, so a point it shares with another named entity (an
    /// L's corner) stays too, and that one turns about it. This solve is then only a try
    /// (see `check_new_constraints`: kept if it landed, else solved again with no `keep`),
    /// and doesn't analyse. With no `keep`, this is the solve as it always was.
    fn solve_new_constraints(
        &mut self,
        ids: &[ConstraintId],
        named: HashSet<EntityId>,
        keep: Option<EntityId>,
        shapes: Shapes,
    ) -> SolveReport {
        self.solve_new_constraints_in(ids, named, keep, shapes, false)
    }

    /// [`solve_new_constraints`](Self::solve_new_constraints); `whole`: a try with `keep`
    /// solved over the whole drawing too, not over its part alone
    /// ([`try_scope`](Self::try_scope)).
    fn solve_new_constraints_in(
        &mut self,
        ids: &[ConstraintId],
        named: HashSet<EntityId>,
        keep: Option<EntityId>,
        shapes: Shapes,
        whole: bool,
    ) -> SolveReport {
        // (Before `keep` leaves `named`: the try's part holds all the relations name.)
        let scope = keep
            .filter(|_| !whole)
            .and_then(|k| self.try_scope(k, &named));
        #[cfg(test)]
        if scope.is_some() {
            TRIES_OVER_A_PART.with(|n| n.set(n.get() + 1));
        }
        // The geometry the new constraints name takes up the change, by moving and turning:
        // it keeps its size where it can (#350). The rest of the sketch moves only where it
        // has to, and keeps its lines' lengths and directions and its arcs' radii where it
        // can: a relation reshapes what it relates instead of spreading the change thinly
        // over everything (see `kept_shapes`). (The active element is one of the rest here,
        // and carried: the solve lands it again where it was if it can, and the others named
        // take up the change.)
        let mut named = named;
        if let Some(k) = keep {
            named.remove(&k);
        }
        let lowering = self.lowering();
        // (A wall's face a relation of direction names turns its centreline, as a line it
        // names: that keeps its length and not its direction.)
        if let Some(l) = &lowering {
            let turned = ids
                .iter()
                .filter_map(|id| l.of.get(id))
                .flatten()
                .filter_map(|x| match x {
                    drift_solver::Lowered::Relation(
                        c @ (Constraint::Parallel { .. }
                        | Constraint::Perpendicular { .. }
                        | Constraint::Angle { .. }),
                    ) => Some(*c),
                    _ => None,
                });
            named.extend(turned.flat_map(|c| c.entities().collect::<Vec<_>>()));
            named.retain(|e| Some(*e) != keep);
        }
        let kept = match shapes {
            Shapes::Kept => self.kept_shapes(&named),
            Shapes::AsBefore => self.kept_shapes_as_before(&named),
            Shapes::Turned => self.kept_shapes_turned(&named, keep),
            Shapes::TangentsTurn => {
                let mut kept = self.kept_shapes(&named);
                let turning = self.tangent_to_sized_rounds(ids);
                kept.directions.retain(|id, _| !turning.contains(id));
                kept
            }
        };
        // (Relations on walls' faces take up the change on the centrelines they lower to.)
        if let Some(l) = &lowering {
            for id in ids {
                for e in
                    l.of.get(id)
                        .into_iter()
                        .flatten()
                        .flat_map(|x| x.entities())
                {
                    named.insert(e);
                }
            }
            // (A face's centreline kept in place takes up none of it.)
            if let Some(k) = keep {
                named.remove(&k);
            }
        }
        let focus = self.params_of(named);
        let mut carried: HashSet<EntityId> = keep.into_iter().collect();
        if matches!(shapes, Shapes::TangentsTurn) {
            // (The rounds the turning lines are tangent to beyond the sized one keep their
            // centres too: the lines turn between them.)
            carried.extend(self.centres_beyond_tangents(ids));
        }
        let carried = if carried.is_empty() {
            Vec::new()
        } else {
            self.params_of(carried)
        };
        let held = self.held_shapes(&HashSet::new());
        let report = drift_solver::solve(
            &mut self.doc,
            &SolveOptions {
                analyze: keep.is_none(),
                focus,
                carried,
                lengths: kept.lengths,
                length_ranks: kept.length_ranks,
                spans: kept.spans,
                shapes_as_before: kept.as_before,
                directions: kept.directions,
                radii: kept.radii,
                lowering,
                scope: scope.as_ref().map(|(scope, _)| scope.clone()),
                rest: scope.map(|(_, rest)| rest),
                ..Default::default()
            },
        );
        self.keep_held_shapes(&held);
        report
    }

    /// The part of the drawing a try that keeps `keep` in place is solved over (see
    /// [`solve_new_constraints`](Self::solve_new_constraints)), with the points of the rest
    /// of the drawing: all the driving relations reach
    /// ([`related_reach`](Self::related_reach), which every relation's solve finds anyway).
    /// The solver splits a drawing into the parts its relations join and solves each on its
    /// own, so the try's result is the same solved over that reach alone, with its steps
    /// bounded by the whole drawing's size ([`SolveOptions::rest`]). But building the whole
    /// drawing's system, measuring it and writing it back took a quarter of a second on a
    /// drawing of 67,000 curves, for a try that then failed and was solved again without
    /// `keep` (#351).
    ///
    /// None, and the try is solved over the whole drawing as it always was, where the rest
    /// may not be at rest (the drawing's analysis found something unmet: a part that fails
    /// elsewhere fails the try too, and one that moves changes the drawing's size as the
    /// try's steps are bounded by it), and in a drawing with walls or offsets (their
    /// geometry is generated: no system holds it, and relations on walls' faces are lowered).
    ///
    /// The rest is what no driving relation names, so all of it a solve could move is a
    /// loose arc or ellipse off its own shape. The analysis is the one the edit began with,
    /// and it gives a row four times the room a solve does: such a curve between the two, or
    /// one the same edit broke before this, is left to the solve that follows every try (over
    /// the whole drawing, with no `keep`), where the whole drawing's try would have moved it
    /// or failed on it first.
    fn try_scope(&self, keep: EntityId, named: &HashSet<EntityId>) -> Option<TryScope> {
        if !self.doc.generated_entities().is_empty() || !self.analysis().converged {
            return None;
        }
        let reach = self.related_reach();
        if !reach.contains(&keep) || !named.iter().all(|e| reach.contains(e)) {
            return None;
        }
        let mut rest: Vec<(EntityId, DVec2)> = self
            .doc
            .iter()
            .filter(|(id, _)| !reach.contains(id))
            .filter_map(|(id, e)| match e.kind {
                EntityKind::Point(p) => Some((id, p)),
                _ => None,
            })
            .collect();
        rest.sort_unstable_by_key(|&(id, _)| id);
        Some((reach, std::rc::Rc::new(rest)))
    }

    /// The active element `keep` as new constraints `ids` keep it: only when they name it and
    /// something else they name can still move. With nothing else free, keeping it can't
    /// land, so the try is skipped: the result is today's either way. On a wall's face, whose
    /// relations are lowered onto its centreline, that centreline is what is kept (and what
    /// can move is the others'), so the wall stays where it is (#347).
    fn kept_entity(
        &self,
        keep: Option<EntityId>,
        named: &HashSet<EntityId>,
        before: &SolveReport,
    ) -> Option<EntityId> {
        let keep = keep?;
        let faces = drift_geom::walls::lower::centrelines_of(&self.doc, named.iter().copied());
        let held = |e: EntityId| faces.get(&e).map_or(e, |&(centre, _)| centre);
        let keep = if named.contains(&keep) {
            held(keep)
        } else {
            // (A round's centre: a curved face's is made with it, its centreline's is held.)
            let round = named.iter().find(|e| self.centre_of(**e) == Some(keep))?;
            match faces.get(round) {
                Some(&(centreline, _)) => self.centre_of(centreline)?,
                None => keep,
            }
        };
        let free = |e: &EntityId| {
            !matches!(
                before.definitions.get(e),
                Some(drift_solver::Definition::Full)
            )
        };
        named
            .iter()
            .map(|e| held(*e))
            .any(|e| e != keep && free(&e))
            .then_some(keep)
    }

    /// The centre of an arc or a circle.
    fn centre_of(&self, round: EntityId) -> Option<EntityId> {
        match self.doc.get(round)?.kind {
            EntityKind::Arc { center, .. } | EntityKind::Circle { center, .. } => Some(center),
            _ => None,
        }
    }

    /// The solver parameters of entities: their defining points' coordinates and, for
    /// circles, the radius.
    pub(super) fn params_of(&self, ids: HashSet<EntityId>) -> Vec<Param> {
        let mut params: Vec<Param> = self
            .doc
            .defining_points(ids.iter().copied())
            .into_iter()
            .flat_map(Param::point)
            .collect();
        params.extend(ids.into_iter().filter_map(|id| {
            matches!(
                self.doc.get(id).map(|e| e.kind),
                Some(EntityKind::Circle { .. })
            )
            .then_some(Param::Radius(id))
        }));
        params
    }

    /// Whether constraints are all relations of shape (no dimension and no fix). A relation
    /// of several equations may have one already implied — collinear between two lines
    /// already held level, say — and still hold something new; that is fine, since relations
    /// can't disagree in value. A dimension or a fix that leaves another one implied
    /// over-defines the sketch instead.
    pub(super) fn only_relations(&self, ids: &[ConstraintId]) -> bool {
        ids.iter().all(|id| {
            self.doc
                .constraint(*id)
                .is_some_and(|c| !c.is_dimension() && !c.is_point_fix())
        })
    }

    /// A label offset in the model (world mm, as drawn at the drawing scale) as it is kept:
    /// in paper mm.
    pub(crate) fn paper_offset(&self, world: DVec2) -> DVec2 {
        let n = self.doc.draft_style().scale;
        if n.is_finite() && n > 0.0 {
            world / n
        } else {
            world
        }
    }

    /// Add a dimension with its label placed at `placement` (offset from its anchor in the
    /// model, world mm), as one undoable step.
    /// It goes through [`add_constraints`](Self::add_constraints), with no active element: a
    /// dimension is added at the geometry's current measurement, so adding it moves nothing.
    pub fn add_dimension(
        &mut self,
        constraint: Constraint,
        placement: Option<DVec2>,
    ) -> Result<ConstraintId, EditError> {
        if let Some(why) = self.no_point_angle(&constraint) {
            return Err(EditError::Invalid(why));
        }
        // On a block copy's geometry: it measures.
        if self.doc.on_block_copy(&constraint) {
            return self.add_driven_dimension(constraint, placement);
        }
        // On an opening's jamb, where it can hold the opening (#777): the solver has no part
        // in it.
        match self.opening_dim_new(&constraint) {
            Some(Ok(())) => return self.add_opening_dimension(constraint, placement),
            Some(Err(why)) => {
                let id = self.add_driven_dimension(constraint, placement)?;
                self.out
                    .inform(format!("{why} (it is a reference dimension)"));
                return Ok(id);
            }
            None => {}
        }
        // On a wall's corner (or a face, where it can't hold it): a reference dimension.
        if let Some(why) = self.refused_on_walls(&constraint) {
            let id = self.add_driven_dimension(constraint, placement)?;
            self.out
                .inform(format!("{why} (it is a reference dimension)"));
            return Ok(id);
        }
        let id = match self.add_constraints(constraint.type_name(), &[constraint]) {
            Ok(ids) => ids[0],
            Err(e @ (EditError::Redundant | EditError::Conflict)) => {
                // Over-defining: offer it as a reference dimension instead.
                self.out.pending_driven = Some((constraint, placement));
                return Err(e);
            }
            Err(e) => return Err(e),
        };
        if let Some(offset) = placement {
            // Fold the placement into the step that added the dimension.
            let tx_label = constraint.type_name();
            self.doc.begin();
            let _ = self.doc.set_placement(id, self.paper_offset(offset));
            let tx = self.doc.commit(tx_label);
            self.history.merge_into_last(tx);
            self.sync();
        }
        Ok(id)
    }

    /// Add a driven (reference) dimension at the geometry's current measurement, as one
    /// undoable step. It never conflicts: it reports rather than constrains.
    pub fn add_driven_dimension(
        &mut self,
        constraint: Constraint,
        placement: Option<DVec2>,
    ) -> Result<ConstraintId, EditError> {
        if let Some(why) = self.no_point_angle(&constraint) {
            return Err(EditError::Invalid(why));
        }
        let constraint = drift_solver::measure(&self.doc, &constraint)
            .map(|v| constraint.with_value(v))
            .unwrap_or(constraint);
        self.doc.begin();
        let added = self.doc.add_constraint(constraint).and_then(|id| {
            self.doc.set_driven(id, true)?;
            if let Some(offset) = placement {
                self.doc.set_placement(id, self.paper_offset(offset))?;
            }
            Ok(id)
        });
        match added {
            Ok(id) => {
                self.commit(&format!("{} (driven)", constraint.type_name()));
                Ok(id)
            }
            Err(e) => {
                self.doc.rollback();
                self.sync();
                Err(EditError::Invalid(e.to_string()))
            }
        }
    }

    /// Refuses a reference dimension that measures 0 now (or is off it only by rounding): a
    /// length of 0 can't drive, and the value it keeps is an older one (see
    /// `refresh_driven`), which would move the geometry.
    pub(super) fn can_drive_as_drawn(&self, id: ConstraintId) -> Result<(), EditError> {
        let reads_nothing = self.doc.constraint(id).is_some_and(|c| {
            let nothing = !c.with_value(0.0).value_is_valid();
            drift_solver::measure(&self.doc, c)
                .is_some_and(|v| !c.with_value(v).value_is_valid() || (nothing && v.abs() < 1e-9))
        });
        if reads_nothing {
            return Err(EditError::Invalid(
                "it reads 0, which can't drive, so it stays a reference".into(),
            ));
        }
        Ok(())
    }

    /// Make a dimension driven (a reference) or driving. Switching to driving keeps the current
    /// measurement and is refused if the dimension would over-define the sketch.
    pub fn set_driven(&mut self, id: ConstraintId, driven: bool) -> Result<(), EditError> {
        if !driven
            && let Some(why) = self
                .doc
                .constraint(id)
                .and_then(|c| self.refused_on_walls(c))
        {
            return Err(EditError::Invalid(why));
        }
        if !driven && self.doc.measures_block_copy(id) {
            return Err(EditError::Invalid(MEASURES_COPY.into()));
        }
        if self.doc.is_driven(id) == driven {
            return Ok(());
        }
        if !driven {
            self.can_drive_as_drawn(id)?;
        }
        // One that holds an opening: at what it reads now.
        if !driven
            && let Some(c) = self.doc.constraint(id).copied()
            && let Some(held) = self.opening_dim_new(&c)
        {
            return match held {
                Ok(()) => self.drive_opening_dimension(id),
                Err(why) => Err(EditError::Invalid(why)),
            };
        }
        let label = if driven {
            "Make driven"
        } else {
            "Make driving"
        };
        if driven {
            self.doc.begin();
            self.doc.set_expression(id, None);
            if let Err(e) = self.doc.set_driven(id, true) {
                self.doc.rollback();
                return Err(EditError::Invalid(e.to_string()));
            }
            self.commit(label);
            return Ok(());
        }
        let before = self.analysis().clone();
        let degenerate_before = drift_solver::degenerate_entities(&self.doc);
        self.doc.begin();
        if let Err(e) = self.doc.set_driven(id, false) {
            self.doc.rollback();
            return Err(EditError::Invalid(e.to_string()));
        }
        self.check_new_constraints(label, &[id], &before, &degenerate_before, None, false)
    }

    /// Move a dimension's label to `offset` from its anchor in the model (world mm; kept on
    /// paper, at the drawing scale), inside an open transaction while dragging.
    pub fn place_dimension(&mut self, id: ConstraintId, offset: DVec2) {
        let paper = self.paper_offset(offset);
        let _ = self.doc.set_placement(id, paper);
    }

    // ----- Regions ---------------------------------------------------------------------------

    /// Why a driven dimension on `c` takes no value: what keeps it from driving, or that it
    /// can be made to.
    fn why_not_set(&self, c: &Constraint) -> String {
        match self.refused_on_walls(c) {
            Some(why) => format!("{why} (it is a reference dimension)"),
            None => "a driven dimension follows the geometry; make it driving to set it".into(),
        }
    }

    /// Set a dimension from typed text: a constant sets the value; an expression that uses
    /// variables links the dimension to it.
    pub fn set_dimension_text(&mut self, id: ConstraintId, text: &str) -> Result<(), EditError> {
        let Some(c) = self.doc.constraint(id).copied() else {
            return Err(EditError::Invalid(format!("{id} no longer exists")));
        };
        if self.doc.measures_block_copy(id) {
            return Err(EditError::Invalid(MEASURES_COPY.into()));
        }
        if self.doc.is_driven(id) {
            return Err(EditError::Invalid(self.why_not_set(&c)));
        }
        if self.opening_dimension(id).is_some() {
            return self.type_opening_dimension(id, text);
        }
        let evaluated = self.evaluate_text(text, dimension_kind(&c))?;
        // An offset's distance: all its sides take the new value (or expression).
        let family = self.offset_family(id);
        if family.len() > 1 {
            if evaluated.references.is_empty() {
                return self.set_offset(&family, evaluated.value);
            }
            return self.parameter_edit("Change offset", |doc| {
                for d in &family {
                    doc.set_expression(*d, Some(evaluated.text.clone()));
                }
                Ok(())
            });
        }
        if evaluated.references.is_empty() {
            // (A formula's value goes round instead: it never stops what it names being set.)
            if matches!(c, Constraint::PointAngle { .. })
                && !(0.0..=360.0).contains(&evaluated.value)
            {
                return Err(EditError::Invalid(ANGLE_RANGE.into()));
            }
            self.doc.begin();
            self.doc.set_expression(id, None);
            let tx = self.doc.commit("Unlink");
            let unlinked = !tx.is_empty();
            let result = self.set_dimension(id, evaluated.value);
            if unlinked {
                match &result {
                    Ok(()) => self.history.merge_into_last(tx),
                    // Nothing else changed: keep the unlink as its own step.
                    Err(_) => self.history.push(tx),
                }
            }
            return result;
        }
        self.parameter_edit("Change dimension", |doc| {
            doc.set_expression(id, Some(evaluated.text));
            Ok(())
        })
    }

    /// What typing `text` into a dimension does: [`set_dimension_text`](Self::set_dimension_text),
    /// but that a name no variable has names what the dimension measures (#607): a new
    /// variable holding its value, which the dimension follows from here on. So a dimension
    /// becomes a named value by typing the name where its number is. (Only typing does:
    /// a script or an AI client naming a variable that isn't there is told so.)
    pub fn type_dimension_text(&mut self, id: ConstraintId, text: &str) -> Result<(), EditError> {
        let Some(c) = self.doc.constraint(id).copied() else {
            return Err(EditError::Invalid(format!("{id} no longer exists")));
        };
        let kind = dimension_kind(&c);
        if !self.doc.is_driven(id)
            && self.offset_family(id).len() <= 1
            && let Some(name) = self.new_variable_name(text, kind)
            && let Some(value) = c.value()
        {
            let expr = self.doc.units().literal(kind, value);
            let named = self.parameter_edit(&format!("Name {name}"), |doc| {
                doc.add_variable(drift_core::Variable {
                    name: name.clone(),
                    expr: expr.clone(),
                    kind,
                })
                .map_err(|e| EditError::Invalid(e.to_string()))?;
                doc.set_expression(id, Some(name.clone()));
                Ok(())
            });
            if named.is_ok() {
                self.out.inform(format!(
                    "{name} is now a variable ({expr}): this dimension follows it"
                ));
            }
            return named;
        }
        self.set_dimension_text(id, text)
    }

    /// `text` as the name of a new variable: a valid name that no variable has and that
    /// means nothing else typed as a value of `kind` (not a constant or a unit).
    fn new_variable_name(&self, text: &str, kind: Kind) -> Option<String> {
        let name = text.trim();
        let name = name.strip_prefix('=').unwrap_or(name).trim();
        (drift_core::expr::valid_name(name).is_ok()
            && self.doc.variable_named(name).is_none()
            && self.evaluate_text(name, kind).is_err())
        .then(|| name.to_owned())
    }

    /// The distance dimensions of the offset whose side `line` is (see [`Editor::offset`]),
    /// and the curve this side is measured from (and kept parallel to). An offset's sides
    /// are the chain through `line`; its distances are the dimensions from their points to
    /// curves outside the chain, two or more, all one value, with at most one shown.
    pub fn offset_side_of(&self, line: EntityId) -> Option<(Vec<ConstraintId>, EntityId)> {
        let Some(EntityKind::Line { a, b }) = self.doc.get(line).map(|e| e.kind) else {
            return None;
        };
        // (Most lines have no such distance at either end: the chain needn't be found.)
        let from_an_end = |(_, c): (ConstraintId, &Constraint)| matches!(c, Constraint::PointLineDistance { point, .. } if *point == a || *point == b);
        if !self.doc.constraints().any(from_an_end) {
            return None;
        }
        let (chain, _) = self.chain(line);
        let sides: BTreeSet<EntityId> = chain.iter().map(|(c, _)| *c).collect();
        let points = self.doc.defining_points(sides.iter().copied());
        let dims: BTreeSet<ConstraintId> = self
            .doc
            .constraints()
            .filter(|(_, c)| {
                matches!(c, Constraint::PointLineDistance { point, line, .. }
                    if points.contains(point) && !sides.contains(line))
            })
            .map(|(id, _)| id)
            .collect();
        let value = self.doc.constraint(*dims.first()?)?.value()?;
        let shown = dims
            .iter()
            .filter(|d| {
                let s = self.doc.shown(drift_core::AnnotationRef::Dimension(**d));
                s.canvas || s.sheets
            })
            .count();
        let same = dims.iter().all(|d| {
            self.doc
                .constraint(*d)
                .and_then(Constraint::value)
                .is_some_and(|v| (v - value).abs() <= 1e-9 * value.abs().max(1.0))
        });
        if dims.len() < 2 || shown > 1 || !same {
            return None;
        }
        // This side's own distance: from one of its ends, to the curve it runs along.
        let from = dims.iter().find_map(|d| match *self.doc.constraint(*d)? {
            Constraint::PointLineDistance {
                point, line: from, ..
            } if (point == a || point == b)
                && self
                    .existing_relation(&Constraint::Parallel { a: from, b: line })
                    .is_some() =>
            {
                Some(from)
            }
            _ => None,
        })?;
        Some((dims.into_iter().collect(), from))
    }

    /// The distance dimensions of the offset `dim` is one of (itself included), or none: they
    /// hold one distance, changed together (see [`Editor::offset_side_of`]).
    pub fn offset_family(&self, dim: ConstraintId) -> Vec<ConstraintId> {
        let Some(Constraint::PointLineDistance { point, .. }) = self.doc.constraint(dim).copied()
        else {
            return Vec::new();
        };
        self.doc
            .users_of(point)
            .filter(|u| {
                matches!(
                    self.doc.get(*u).map(|e| e.kind),
                    Some(EntityKind::Line { .. })
                )
            })
            .find_map(|side| {
                self.offset_side_of(side)
                    .map(|(dims, _)| dims)
                    .filter(|dims| dims.contains(&dim))
            })
            .unwrap_or_default()
    }

    /// Set an offset's distance (its dimensions, `family`): one undo step.
    pub fn set_offset(&mut self, family: &[ConstraintId], distance: f64) -> Result<(), EditError> {
        self.doc.begin();
        if self.drag_offset(family, distance) {
            self.commit("Change offset");
            Ok(())
        } else {
            self.doc.rollback();
            self.sync();
            Err(EditError::Conflict)
        }
    }

    /// The text to edit a dimension with: its expression if linked, else its value (for a
    /// driven one, what it measures).
    pub fn dimension_edit_text(&self, id: ConstraintId) -> Option<String> {
        if let Some(e) = self.doc.expression(id) {
            return Some(drift_core::units::tidy_expression(e));
        }
        let c = self.doc.constraint(id)?;
        let units = self.doc.units();
        let value = self.dimension_value(id)?;
        Some(match dimension_kind(c) {
            Kind::Length => units.format_length(value),
            kind => units.format(kind, value),
        })
    }

    /// Pin a live measurement (a dimension definition that is only measured).
    pub fn pin_measurement(&mut self, c: Constraint) -> Result<MeasurementId, EditError> {
        self.doc.begin();
        match self.doc.add_measurement(c) {
            Ok(id) => {
                self.commit("Pin measurement");
                Ok(id)
            }
            Err(e) => {
                self.doc.rollback();
                Err(EditError::Invalid(e.to_string()))
            }
        }
    }

    pub fn unpin_measurement(&mut self, id: MeasurementId) {
        self.doc.begin();
        self.doc.remove_measurement(id);
        self.commit("Unpin measurement");
    }

    /// Add a dimension a tool created from typed field `field`, linked to the typed
    /// expression if it used variables. Call inside a transaction.
    pub fn add_typed_dimension(&mut self, field: usize, c: Constraint) -> Option<ConstraintId> {
        // With automatic relations off a typed value only sizes what is being drawn (the
        // tools place the geometry at that size already): nothing is left to hold it.
        if !self.prefs.auto_relations {
            return None;
        }
        let id = self.doc.add_constraint(c).ok()?;
        if let Some(expr) = self.typed_exprs.get(field).cloned().flatten() {
            // Only if it still evaluates to this value (tools may take an absolute value).
            let matches = self
                .evaluate_text(&expr, dimension_kind(&c))
                .is_ok_and(|e| Some(e.value) == c.value());
            if matches {
                self.doc.set_expression(id, Some(expr));
            }
        }
        Some(id)
    }

    /// Change a dimension's value, moving geometry to match.
    pub fn set_dimension(&mut self, id: ConstraintId, value: f64) -> Result<(), EditError> {
        let Some(current) = self.doc.constraint(id).copied() else {
            return Err(EditError::Invalid(format!("{id} no longer exists")));
        };
        if self.doc.measures_block_copy(id) {
            return Err(EditError::Invalid(MEASURES_COPY.into()));
        }
        if self.doc.is_driven(id) {
            return Err(EditError::Invalid(self.why_not_set(&current)));
        }
        if current.value() == Some(value) {
            return Ok(());
        }
        if self.opening_dimension(id).is_some() {
            return self.set_opening_dimension(id, value, None);
        }
        let keep = self.typed_kept_entity(&current);
        let degenerate_before = drift_solver::degenerate_entities(&self.doc);
        let before = self.points_and_circles();
        self.doc.begin();
        if let Err(e) = self.doc.set_constraint(id, current.with_value(value)) {
            self.doc.rollback();
            self.sync();
            return Err(EditError::Invalid(e.to_string()));
        }
        self.settle_fillet(&current.with_value(value));
        let named: HashSet<EntityId> = current.entities().collect();
        // The measured end slid there first, with what it carries (see `slide_typed_distance`):
        // the solve then starts with the size met. Where that solve is refused, or leaves a
        // relation the other way round, a line turned end for end or two points a distance
        // holds apart the other way round along the slide (the slide carries only what
        // lines join: a partition dimensioned from a slid corner is left where it was, and
        // the corner can pass it), the slide is taken back and the size solved from where
        // it was, as before.
        let ways = self.ways_round(id);
        let slid = self.slide_typed_distance(id, &current.with_value(value), keep);
        let mut error =
            self.solve_typed_size_checked(id, &named, keep, &degenerate_before, &before);
        if let Some(way) = slid
            && (error.is_some() || self.turned_round_since(id, &ways, &before, way))
        {
            self.restore_geometry(&before);
            error = self.solve_typed_size_checked(id, &named, keep, &degenerate_before, &before);
        }
        if let Some(error) = error {
            self.doc.rollback();
            self.sync();
            return Err(error);
        }
        self.commit("Change dimension");
        Ok(())
    }

    /// Which way round each relation but `except` sits now (see [`ways::way_round`]).
    fn ways_round(&self, except: ConstraintId) -> Vec<(ConstraintId, super::ways::Way)> {
        self.doc
            .constraints()
            .filter(|(id, _)| *id != except)
            .filter_map(|(id, c)| Some((id, super::ways::way_round(&self.doc, c)?)))
            .collect()
    }

    /// Whether, against `ways` and the geometry `before`, a relation now sits the other way
    /// round, a line points the other way, or two points a distance but `typed` holds apart
    /// lie the other way round along `way` (a distance is met from either side, so a point
    /// a slid end passed is held at it from the far side: the slide's check, which
    /// [`way_round`](super::ways::way_round) doesn't read for every relation).
    fn turned_round_since(
        &self,
        typed: ConstraintId,
        ways: &[(ConstraintId, super::ways::Way)],
        before: &Geometry,
        way: DVec2,
    ) -> bool {
        let flipped = ways.iter().any(|(id, was)| {
            self.doc
                .constraint(*id)
                .and_then(|c| super::ways::way_round(&self.doc, c))
                .is_some_and(|now| was.flipped(now))
        });
        let was: HashMap<EntityId, DVec2> = before.points.iter().copied().collect();
        // (A distance may be to a line's middle.)
        let at = |id: EntityId, then: bool| -> Option<DVec2> {
            let point = |p: EntityId| {
                if then {
                    was.get(&p).copied()
                } else {
                    self.doc.point(p).ok()
                }
            };
            match self.doc.get(id)?.kind {
                EntityKind::Point(_) => point(id),
                EntityKind::Line { a, b } => Some((point(a)? + point(b)?) / 2.0),
                _ => None,
            }
        };
        let crossed = self.doc.constraints().any(|(id, c)| match *c {
            Constraint::Distance { a, b, .. } if id != typed => {
                match (at(a, true), at(b, true), at(a, false), at(b, false)) {
                    (Some(a0), Some(b0), Some(a1), Some(b1)) => {
                        let (s0, s1) = ((b0 - a0).dot(way), (b1 - a1).dot(way));
                        let size = a0.distance(b0).max(a1.distance(b1));
                        s0 * s1 < 0.0 && s0.abs().min(s1.abs()) > 1e-9 * size
                    }
                    _ => false,
                }
            }
            _ => false,
        });
        flipped
            || crossed
            || self.doc.iter().any(|(_, e)| match e.kind {
                EntityKind::Line { a, b } => match (
                    was.get(&a),
                    was.get(&b),
                    self.doc.point(a),
                    self.doc.point(b),
                ) {
                    (Some(a0), Some(b0), Ok(a1), Ok(b1)) => (*b0 - *a0).dot(b1 - a1) < 0.0,
                    _ => false,
                },
                _ => false,
            })
    }

    /// A distance typed between two points (a length, or one across or up), its end that
    /// isn't `keep` slid to where the value puts it, with what is joined to it square to the
    /// slide: a line square to it carries its far end, and one along it stretches (or goes
    /// too, hanging free from it). So a
    /// rectangle's width typed moves its far side across, square and the same height, and a
    /// room's typed width moves the wall it shares with the next room and leaves that room's
    /// far wall, as SolidWorks, Onshape and Fusion move as little as they can.
    ///
    /// The solve had to find that itself, from the end alone moved: the kept shapes are
    /// weighed at the lightest of their points (the measured end's), so the side beside it
    /// turned rather than went across, and its direction was then met again along the
    /// turned side's gradient, which grew the rectangle's height as much as its width (a 3"
    /// by 2.19" rectangle typed 6" wide came out 4.7" tall; 27' wide, 27' 8" tall). And each
    /// of its steps is held to the drawing's size, so a size typed many times that ran out
    /// of steps and was refused as a conflict. (That is the solver's to fix; until it is,
    /// this covers what is joined square.)
    ///
    /// Nothing is slid (none), and the size is solved as before, where:
    /// - a line joined to what moves is neither square to the slide nor along it (a sloped
    ///   roof, a strut: whether it carries its far end is not a slide's to say), or any other
    ///   curve is (an arched roof, a curved brace, a fillet);
    /// - the slide would reach the kept end (a triangle, which must turn or scale), or a
    ///   fixed or locked point, or one walls, openings or offsets generate;
    /// - a relation that held is unmet with the slide made, or half made (one met again from
    ///   its far side, as a foot held equidistant from a corner the slide carries past it,
    ///   is broken half way); or a relation already unmet touches what would move;
    /// - either end isn't a point.
    ///
    /// Returns the slide's direction, if it slid.
    fn slide_typed_distance(
        &mut self,
        id: ConstraintId,
        c: &Constraint,
        keep: Option<EntityId>,
    ) -> Option<DVec2> {
        let (a, b, value, axis) = match *c {
            Constraint::Distance { a, b, value } => (a, b, value, None),
            Constraint::HorizontalDistance { a, b, value } => (a, b, value, Some(DVec2::X)),
            Constraint::VerticalDistance { a, b, value } => (a, b, value, Some(DVec2::Y)),
            _ => return None,
        };
        let keep = keep?;
        let kept = self.joined(self.doc.defining_points([keep]));
        let (from, to) = if kept.contains(&a) {
            (a, b)
        } else if kept.contains(&b) {
            (b, a)
        } else {
            return None;
        };
        if kept.contains(&to) {
            return None;
        }
        let (Ok(pk), Ok(pm)) = (self.doc.point(from), self.doc.point(to)) else {
            return None;
        };
        let shift = match axis {
            Some(axis) => {
                let now = (pm - pk).dot(axis);
                if now == 0.0 {
                    return None;
                }
                axis * (value * now.signum() - now)
            }
            None => {
                let along = (pm - pk).try_normalize()?;
                along * (value - pk.distance(pm))
            }
        };
        let way = shift.try_normalize()?;
        // Every curve through each point, once.
        let mut through: HashMap<EntityId, Vec<(EntityId, EntityKind)>> = HashMap::new();
        for (id, e) in self.doc.iter() {
            if e.kind.is_point() {
                continue;
            }
            for p in e.kind.points() {
                through.entry(p).or_default().push((id, e.kind));
            }
        }
        // (Held: on a locked layer or read as a constant; and what walls, openings and
        // offsets generate, which is never solved, only made again from its source.)
        let mut held = self.doc.held_entities();
        held.extend(self.doc.generated_entities());
        let mut moving: HashSet<EntityId> = HashSet::new();
        let mut todo: Vec<EntityId> = vec![to];
        while let Some(p) = todo.pop() {
            for q in self.joined([p]) {
                if !moving.insert(q) {
                    continue;
                }
                if kept.contains(&q)
                    || held.contains(&q)
                    || self.is_locked(q)
                    || self.doc.constraints_on(q).any(|id| {
                        self.doc
                            .constraint(id)
                            .is_some_and(|c| c.is_point_fix() && c.entities().next() == Some(q))
                    })
                {
                    return None;
                }
                for &(curve, kind) in through.get(&q).into_iter().flatten() {
                    if held.contains(&curve) || self.is_locked(curve) {
                        return None;
                    }
                    match kind {
                        EntityKind::Line { a, b } => {
                            let other = if a == q { b } else { a };
                            let (Ok(pa), Ok(pb)) = (self.doc.point(a), self.doc.point(b)) else {
                                return None;
                            };
                            // (Along the slide it stretches, carrying nothing, unless it
                            // hangs free; square to it, it goes; any other way, no slide.)
                            let u = (pb - pa).try_normalize()?;
                            let lies_along = u.perp_dot(way).abs() <= ALONG_THE_SLIDE;
                            let square = u.dot(way).abs() <= ALONG_THE_SLIDE;
                            let hangs = through.get(&other).is_some_and(|c| c.len() == 1)
                                && self.doc.constraints_on(other).next().is_none();
                            if square || (lies_along && hangs) {
                                todo.push(other);
                            } else if !lies_along {
                                return None;
                            }
                        }
                        // (An arc, circle or other curve: whether it carries what it
                        // joins, or bends, is not a slide's to say.)
                        _ => return None,
                    }
                }
            }
        }
        // Slid only where that breaks nothing else that held: a point the sketch locates some
        // other way (a distance from a fixed point, a hole dimensioned from a slid corner)
        // isn't the slide's to move, and the solve takes it from where it was. Checked half
        // way too: a relation met from either side (a distance, equal distances, a point on
        // a circle) is met again with a corner carried past its other end, but not half way.
        // And none where a relation already unmet touches what would move: how far off it
        // goes isn't read, only whether it holds.
        let lowering = self.lowering();
        let unmet_before = drift_solver::unmet_with(&self.doc, SLIDE_SLACK, lowering.as_deref());
        let touches = |c: &Constraint| {
            c.entities().any(|e| {
                moving.contains(&e)
                    || self
                        .doc
                        .defining_points([e])
                        .iter()
                        .any(|p| moving.contains(p))
            })
        };
        if unmet_before
            .iter()
            .any(|c| *c != id && self.doc.constraint(*c).is_some_and(touches))
        {
            return None;
        }
        let moved: Vec<(EntityId, DVec2)> = moving
            .into_iter()
            .filter_map(|p| Some((p, self.doc.point(p).ok()?)))
            .collect();
        for part in [0.5, 1.0] {
            for &(p, at) in &moved {
                let _ = self.doc.set_point(p, at + shift * part);
            }
            let unmet = drift_solver::unmet_with(&self.doc, SLIDE_SLACK, lowering.as_deref());
            if unmet.iter().any(|c| *c != id && !unmet_before.contains(c)) {
                for &(p, at) in &moved {
                    let _ = self.doc.set_point(p, at);
                }
                return None;
            }
        }
        Some(way)
    }

    /// [`solve_typed_size`](Self::solve_typed_size), and why the edit is refused, if it is:
    /// a new conflict or a new degenerate curve; or, an angle whose turn was refused, a side
    /// flung, collapsed or flipped; or a round grown that nothing lets grow, where the sketch
    /// can't follow with it held either (see [`hold_held_rounds`](Self::hold_held_rounds)).
    /// Then the edit is refused and the sketch stays as it was, as a drag stops at the last
    /// valid shape (#522). `before`: the geometry before the transaction.
    fn solve_typed_size_checked(
        &mut self,
        id: ConstraintId,
        named: &HashSet<EntityId>,
        keep: Option<EntityId>,
        degenerate_before: &[EntityId],
        before: &Geometry,
    ) -> Option<EditError> {
        let start = self.points_and_circles();
        let solve = |ed: &mut Self| {
            let (report, flung) = ed.solve_typed_size(id, named, keep, degenerate_before);
            if ed.new_conflicts(&report) {
                Some(EditError::Conflict)
            } else if ed.new_degeneracy(degenerate_before) {
                Some(EditError::Degenerate)
            } else if flung {
                Some(EditError::Invalid(
                    "the sketch can't take that angle without flinging a side".into(),
                ))
            } else {
                None
            }
        };
        let verdict = solve(self);
        if matches!(verdict, Some(EditError::Conflict | EditError::Degenerate)) {
            return verdict;
        }
        self.hold_held_rounds(before, &start, named, verdict, solve)
    }

    /// Where an edit's solve (in the document now; `verdict`, what was found of it) grew
    /// rounds that nothing lets grow ([`grown_held_rounds`](Self::grown_held_rounds)): the
    /// edit solved again by `solve` from `start`, with their radii pinned where they were in
    /// `before` by pins that are there for that solve alone. Radii are never grown by an
    /// edit (#522), and a solve keeps a radius only as a preference: it grew one where the
    /// sketch could follow with it held (an angle typed beside a round whose far end is
    /// fixed grew R8 to 16 / 21 / 22 mm; a typed length grew it by 3e-4 where, pinned, it
    /// lands with nothing else moved).
    ///
    /// A solve with the pins that lands (`solve` finds nothing wrong) stands, and is judged
    /// the same way in turn: a round it grew is pinned too, up to [`HOLD_TRIES`] times. One
    /// the pins can't hold (they conflict, or add nothing) is a size that sets those radii
    /// through the relations (a slot's width its ends', a radius the circles made Equal to
    /// it, an arc's own chord past its diameter): the solve before stands, `verdict` with
    /// it. One that lands only by flinging, collapsing or flipping a side is refused, and so
    /// is one still growing a round after the last try.
    fn hold_held_rounds(
        &mut self,
        before: &Geometry,
        start: &Geometry,
        named: &HashSet<EntityId>,
        mut verdict: Option<EditError>,
        mut solve: impl FnMut(&mut Self) -> Option<EditError>,
    ) -> Option<EditError> {
        let was: HashMap<EntityId, DVec2> = before.points.iter().copied().collect();
        let radius_was: HashMap<EntityId, f64> = before.circles.iter().copied().collect();
        let mut pins: Vec<ConstraintId> = Vec::new();
        let mut pinned: HashSet<EntityId> = HashSet::new();
        let mut outcome = None;
        for tries in 0..=HOLD_TRIES {
            let grown: Vec<EntityId> = self
                .grown_held_rounds(before, named)
                .into_iter()
                .filter(|id| !pinned.contains(id))
                .collect();
            if grown.is_empty() {
                outcome = Some(verdict.take());
                break;
            }
            if tries == HOLD_TRIES {
                break;
            }
            let landed = self.points_and_circles();
            for curve in grown {
                pinned.insert(curve);
                let radius = match self.doc.get(curve).map(|e| e.kind) {
                    Some(EntityKind::Arc { center, start, .. }) => was
                        .get(&center)
                        .zip(was.get(&start))
                        .map(|(c, s)| c.distance(*s)),
                    Some(EntityKind::Circle { .. }) => radius_was.get(&curve).copied(),
                    _ => None,
                };
                if let Some(radius) = radius
                    && let Ok(pin) = self
                        .doc
                        .add_constraint(Constraint::FixRadius { curve, radius })
                {
                    pins.push(pin);
                }
            }
            self.restore_geometry(start);
            match solve(self) {
                None => verdict = None,
                Some(EditError::Conflict | EditError::Redundant) => {
                    self.restore_geometry(&landed);
                    outcome = Some(verdict.take());
                    break;
                }
                Some(_) => break,
            }
        }
        for pin in pins {
            self.doc.remove_constraint(pin);
        }
        outcome.unwrap_or_else(|| {
            Some(EditError::Invalid(
                "the sketch can't take that size without growing a round".into(),
            ))
        })
    }

    /// The solve after a typed size `id` (naming `named`) was set in the open transaction:
    /// one end, `keep`, stays where it is if it can (#348); else, or then, a solve that
    /// keeps shapes (from where the kept one landed, it takes no step). Where keeping
    /// shapes leaves a sliver, solved as before from the geometry as it was (see
    /// [`check_new_constraints`](Self::check_new_constraints)). Where the size turns a
    /// line (an angle's), solved again with that line turning instead of stretching, and
    /// that taken where it is clearly better (see
    /// [`solve_typed_size_turned`](Self::solve_typed_size_turned)). With it, whether the
    /// turn was tried and refused and the solve that stands flung, collapsed or flipped a
    /// side (see [`flung_a_line`](Self::flung_a_line)).
    fn solve_typed_size(
        &mut self,
        id: ConstraintId,
        named: &HashSet<EntityId>,
        keep: Option<EntityId>,
        degenerate_before: &[EntityId],
    ) -> (SolveReport, bool) {
        let start = self.points_and_circles();
        if let Some(Constraint::PointAngle { at, a, b, .. }) = self.doc.constraint(id).copied() {
            // A side is turned first, the one not kept, and what is joined to it then follows;
            // or, where that can't be, the other.
            let first = self.turns_first(id) || keep == Some(b);
            let turned_by = |ed: &mut Self, first: bool| {
                ed.restore_geometry(&start);
                ed.turn_side(id, first, true);
                let turned = ed.points_and_circles();
                ed.solve_typed_size_keeping(
                    id,
                    named,
                    // (The side not turned stays where it is, where it can.)
                    keep.or(Some(if first { b } else { a })),
                    degenerate_before,
                    &turned,
                    Shapes::Kept,
                )
            };
            // (Not where a side came out longer or shorter: a direction it is held to can be met
            // so, pointing the other way round.)
            let sides = |ed: &Self, g: Option<&Geometry>| {
                let place = |p: EntityId| match g {
                    Some(g) => g.points.iter().find(|(q, _)| *q == p).map(|(_, at)| *at),
                    None => ed.doc.point(p).ok(),
                };
                [a, b].map(|p| Some(place(p)?.distance(place(at)?)))
            };
            let mut lands = [false; 2];
            for (lands, first) in lands.iter_mut().zip([first, !first]) {
                let report = turned_by(self, first);
                *lands = !self.new_conflicts(&report)
                    && !self.new_degeneracy(degenerate_before)
                    && !self.left_a_sliver(&start);
                let kept = sides(self, Some(&start)).into_iter().zip(sides(self, None));
                let kept = kept.into_iter().all(|(was, now)| {
                    (was.zip(now)).is_some_and(|(was, now)| (was - now).abs() <= 0.01 * was)
                });
                if *lands && kept {
                    return (report, false);
                }
            }
            // Neither: the one that lands at all.
            let report = turned_by(self, if lands[0] { first } else { !first });
            let shut = self.shut_a_side(&start);
            return (report, shut);
        }
        let mut report =
            self.solve_typed_size_keeping(id, named, keep, degenerate_before, &start, Shapes::Kept);
        if self.left_a_sliver(&start) {
            self.restore_geometry(&start);
            report = self.solve_typed_size_keeping(
                id,
                named,
                keep,
                degenerate_before,
                &start,
                Shapes::AsBefore,
            );
        }
        if !self.new_conflicts(&report)
            && (self.stretched_a_turning_line(named, &start) || !self.keeps_its_sense(id, &start))
        {
            let (turned, kept_first) =
                self.solve_typed_size_turned(id, named, keep, degenerate_before, &start, report);
            let flung = kept_first && self.flung_a_line(&start, named, &HashSet::new());
            return (turned, flung);
        }
        (report, false)
    }

    /// Turn a side of a new angle about a point, added with another value than it has as drawn:
    /// whether it was.
    fn turn_new_angle(&mut self, id: ConstraintId) -> bool {
        let Some(c @ Constraint::PointAngle { degrees, .. }) = self.doc.constraint(id).copied()
        else {
            return false;
        };
        let off = drift_solver::measure(&self.doc, &c).map_or(0.0, |now| (now - degrees).abs());
        !self.doc.is_driven(id)
            && off.min(360.0 - off) > 1e-9
            && self.turn_side(id, self.turns_first(id), true)
    }

    /// The lines among `named` whose lengths a solve of a size naming them keeps: an
    /// angle's (a distance names points, a radius a round; a line a distance sizes is the
    /// distance's).
    fn turning_lines(&self, named: &HashSet<EntityId>) -> Vec<EntityId> {
        let kept = self.kept_shapes(named);
        named
            .iter()
            .copied()
            .filter(|e| kept.lengths.contains_key(e))
            .collect()
    }

    /// Whether a line among `named` that should turn at its length (see
    /// [`turning_lines`](Self::turning_lines)) has a different length than in `start`.
    fn stretched_a_turning_line(&self, named: &HashSet<EntityId>, start: &Geometry) -> bool {
        let was: HashMap<EntityId, DVec2> = start.points.iter().copied().collect();
        self.turning_lines(named).into_iter().any(|line| {
            let Some(EntityKind::Line { a, b }) = self.doc.get(line).map(|e| e.kind) else {
                return false;
            };
            let (Some(a0), Some(b0), Ok(a1), Ok(b1)) = (
                was.get(&a),
                was.get(&b),
                self.doc.point(a),
                self.doc.point(b),
            ) else {
                return false;
            };
            let (l0, l1) = (a0.distance(*b0), a1.distance(b1));
            (l1 - l0).abs() > 1e-6 * l0 + 1e-9
        })
    }

    /// Whether angle `id` is met the same way round as it was in `start`. An angle reads
    /// modulo 180° (between lines, not rays), so 54° is met with the lines' rays at 54° or
    /// at 234°: the sketch mirrored across one line, its corner showing 126°. A solve that
    /// turns a line the short way can land on that other one; the rays keep the half they
    /// had. (Anything but an angle, and an angle that started with its lines parallel,
    /// either way round alike: true.)
    fn keeps_its_sense(&self, id: ConstraintId, start: &Geometry) -> bool {
        let Some(Constraint::Angle { a, b, degrees }) = self.doc.constraint(id).copied() else {
            return true;
        };
        let was: HashMap<EntityId, DVec2> = start.points.iter().copied().collect();
        let ray = |line: EntityId, before: bool| -> Option<DVec2> {
            let EntityKind::Line { a, b } = self.doc.get(line)?.kind else {
                return None;
            };
            Some(if before {
                *was.get(&b)? - *was.get(&a)?
            } else {
                self.doc.point(b).ok()? - self.doc.point(a).ok()?
            })
        };
        let rays = |before: bool| -> Option<f64> {
            let (d1, d2) = (ray(a, before)?, ray(b, before)?);
            Some(
                d1.perp_dot(d2)
                    .atan2(d1.dot(d2))
                    .to_degrees()
                    .rem_euclid(360.0),
            )
        };
        let (Some(r0), Some(r1)) = (rays(true), rays(false)) else {
            return true;
        };
        let off_half = |r: f64| (r.rem_euclid(180.0)).min(180.0 - r.rem_euclid(180.0));
        if off_half(r0) < 1e-6 {
            return true;
        }
        let half = if r0 >= 180.0 { 180.0 } else { 0.0 };
        let d = (r1 - degrees.rem_euclid(180.0) - half).rem_euclid(360.0);
        d.min(360.0 - d) < 1e-4
    }

    /// A typed size that turns a line, solved again with that line turning rather than
    /// stretching ([`Shapes::Turned`]). Keeping every other line's direction can meet the
    /// turned line only far out along it: an angle typed on a triangle's corner, where the
    /// third side, kept square, crosses the turned side nearly parallel (90° to 145° flung
    /// a 52 mm side out to 460 mm). The named line keeping its length is what #350 meant
    /// ("a line made parallel turns, and neither stretches"), so this is tried only where
    /// the first solve stretched one or met the angle the other way round (where it did
    /// neither, the sketch stays square as before),
    /// and taken where it lands cleanly with the named lines at their lengths, `keep`
    /// where the first solve kept it, the dimension reading its value (not met mirrored),
    /// and nothing else flung, collapsed or flipped and no radius grown; else the first
    /// stands exactly as it landed, and true. (Not by which moves less: that left a jump
    /// where the two cross.) `first`: the first solve's report, its geometry in the
    /// document.
    fn solve_typed_size_turned(
        &mut self,
        id: ConstraintId,
        named: &HashSet<EntityId>,
        keep: Option<EntityId>,
        degenerate_before: &[EntityId],
        start: &Geometry,
        first: SolveReport,
    ) -> (SolveReport, bool) {
        let landed = self.points_and_circles();
        let held: Vec<EntityId> = keep
            .map(|k| self.doc.defining_points([k]).into_iter().collect())
            .unwrap_or_default();
        let at = |ed: &Self| -> Vec<Option<DVec2>> {
            held.iter().map(|p| ed.doc.point(*p).ok()).collect()
        };
        let first_at = at(self);
        // From the named line already turned to the angle, the way round it was: a solve
        // from where it was turns it the short way, which past 90° is the other way round.
        // The line that turns is the one not kept; if that one can't (a relation holds it
        // level, say), the other.
        for turn_a in [false, true] {
            self.restore_geometry(start);
            let kept_was = at(self);
            self.turn_to(id, keep, turn_a);
            let turned = self.points_and_circles();
            let report = self.solve_typed_size_keeping(
                id,
                named,
                keep,
                degenerate_before,
                &turned,
                Shapes::Turned,
            );
            // (The lines that gave up their directions turn and stretch freely: judged by
            // the rest.)
            // (With nothing kept, nothing to hold: held.)
            let held = at(self) == kept_was;
            let released = match keep.filter(|_| held) {
                Some(k) => {
                    let mut turning = named.clone();
                    turning.remove(&k);
                    self.released_by_turning(&turning, Some(k))
                }
                None => self.released_by_turning(named, None),
            };
            let better = !self.new_conflicts(&report)
                && !self.unfinished(&report)
                && !self.new_degeneracy(degenerate_before)
                && !self.left_a_sliver(start)
                && !self.stretched_a_turning_line(named, start)
                && (first_at != kept_was || held)
                && self.keeps_its_sense(id, start)
                && !self.reshaped(start, named, &released);
            if better {
                return (report, false);
            }
        }
        self.restore_geometry(&landed);
        (first, true)
    }

    /// Turn the line angle `id` turns (the one not `keep`; its second with nothing kept)
    /// to the angle's value, the way round the angle was (see
    /// [`keeps_its_sense`](Self::keeps_its_sense)): rigidly, about the point the two lines
    /// share, else the turning line's end `keep` holds, else its end a round at the angle's
    /// own corner meets, else its middle. Only a start for
    /// a solve: what is joined to it is put right by the solve. `turn_a`: turn the angle's
    /// first line instead (the one that turns can be held by a relation, or fixed). Points
    /// made Coincident count as one, and move together.
    fn turn_to(&mut self, id: ConstraintId, keep: Option<EntityId>, turn_a: bool) {
        let Some(Constraint::Angle { a, b, degrees }) = self.doc.constraint(id).copied() else {
            return;
        };
        let ends = |line: EntityId| match self.doc.get(line).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => Some((a, b)),
            _ => None,
        };
        let (Some((a0, a1)), Some((b0, b1))) = (ends(a), ends(b)) else {
            return;
        };
        let at = |p: EntityId| self.doc.point(p).ok();
        let (Some(pa0), Some(pa1), Some(pb0), Some(pb1)) = (at(a0), at(a1), at(b0), at(b1)) else {
            return;
        };
        let (d1, d2) = (pa1 - pa0, pb1 - pb0);
        if d1.length() == 0.0 || d2.length() == 0.0 {
            return;
        }
        let r0 = d1
            .perp_dot(d2)
            .atan2(d1.dot(d2))
            .to_degrees()
            .rem_euclid(360.0);
        let half = if r0 >= 180.0 { 180.0 } else { 0.0 };
        let mut delta = (degrees.rem_euclid(180.0) + half - r0).rem_euclid(360.0);
        if delta > 180.0 {
            delta -= 360.0;
        }
        // The second line turns, unless it is the one kept or `turn_a` asks for the first:
        // turning `a` turns the angle the other way.
        let (line, (p0, p1), turn) = if turn_a || keep == Some(b) {
            (a, (a0, a1), -delta)
        } else {
            (b, (b0, b1), delta)
        };
        let held: HashSet<EntityId> = keep
            .filter(|k| *k != line)
            .map(|k| self.joined(self.doc.defining_points([k])))
            .unwrap_or_default();
        let shared = [a0, a1]
            .into_iter()
            .find(|p| self.joined([*p]).iter().any(|q| *q == b0 || *q == b1));
        let shared_group = shared.map(|s| self.joined([s])).unwrap_or_default();
        // Where the two lines share no point because a round at the angle's own corner
        // joins them, the turning line's end that round meets: turned about it, the round
        // stays as it is (it isn't carried: its far end is on the other named line, see
        // `carried_rounds`) and the line still meets it there. (About the line's middle,
        // that end moved off the round, which grew to follow: #522.)
        let corner_round_end = || {
            let other: HashSet<EntityId> = if line == a {
                self.joined([b0, b1])
            } else {
                self.joined([a0, a1])
            };
            [p0, p1].into_iter().find(|p| {
                self.joined([*p]).into_iter().any(|m| {
                    self.doc.users_of(m).any(|arc| {
                        matches!(
                            self.doc.get(arc).map(|e| e.kind),
                            Some(EntityKind::Arc { start, end, .. })
                                if (start == m && other.contains(&end))
                                    || (end == m && other.contains(&start))
                        )
                    })
                })
            })
        };
        let pivot = shared
            .or_else(|| [p0, p1].into_iter().find(|p| held.contains(p)))
            .or_else(corner_round_end)
            .and_then(at)
            .unwrap_or_else(|| (at(p0).unwrap_or_default() + at(p1).unwrap_or_default()) / 2.0);
        let rot = DVec2::from_angle(turn.to_radians());
        // (Rounds ending where `keep` holds, or on either named line, stay: see
        // `carried_rounds`.)
        let mut fixed = held.clone();
        fixed.extend(self.joined([a0, a1, b0, b1]));
        let rigid = |q: DVec2| pivot + rot.rotate(q - pivot);
        let mut moves: Vec<(EntityId, DVec2)> = Vec::new();
        // First, where the rigid turn puts everything it moves: the line's moving ends, and
        // the centres and far ends of the rounds carried with it (a fillet met tangentially
        // there turns with the line; the line beyond it then turns to meet it, see
        // `released_by_turning`).
        let mut turned: HashMap<EntityId, DVec2> = HashMap::new();
        let mut rounds: Vec<Carried> = Vec::new();
        for p in [p0, p1] {
            if shared_group.contains(&p) || held.contains(&p) {
                continue;
            }
            let Some(q) = at(p) else { continue };
            let to = rigid(q);
            for m in self.joined([p]) {
                moves.push((m, to));
                turned.insert(m, to);
                for (arc, far) in self.carried_rounds(line, m, &fixed) {
                    let Some(EntityKind::Arc { center, .. }) = self.doc.get(arc).map(|e| e.kind)
                    else {
                        continue;
                    };
                    let (Some(c0), Some(f0)) = (at(center), at(far)) else {
                        continue;
                    };
                    let (centres, fars) = (self.joined([center]), self.joined([far]));
                    for c in &centres {
                        turned.insert(*c, rigid(c0));
                    }
                    for f in &fars {
                        turned.insert(*f, rigid(f0));
                    }
                    rounds.push(Carried {
                        arc,
                        centres,
                        fars,
                        c0,
                        f0,
                    });
                }
                // A line hanging from it is carried along as it is: the shapes the solve
                // keeps are read from where this leaves things.
                for user in self.doc.users_of(m).filter(|u| *u != line) {
                    if let Some(EntityKind::Line { a: u0, b: u1 }) =
                        self.doc.get(user).map(|e| e.kind)
                    {
                        let other = if u0 == m { u1 } else { u0 };
                        if self.hangs(other)
                            && let Some(o) = at(other)
                        {
                            moves.push((other, o + (to - q)));
                        }
                    }
                }
            }
        }
        // Then each carried round: the line beyond meets it tangent again where it did, from
        // its other end where this turn leaves that (turned with it, as a slot's other side
        // is, the rigid turn is already tangent and nothing slides); a line hanging from the
        // far end goes with the far end, as it is.
        for Carried {
            arc,
            centres,
            fars,
            c0,
            f0,
        } in rounds
        {
            let c1 = rigid(c0);
            let mut f1 = rigid(f0);
            let mut hanging: Vec<(EntityId, DVec2)> = Vec::new();
            for f in &fars {
                for user in self.doc.users_of(*f).filter(|u| *u != arc) {
                    let Some(EntityKind::Line { a: u0, b: u1 }) =
                        self.doc.get(user).map(|e| e.kind)
                    else {
                        continue;
                    };
                    let other = if u0 == *f { u1 } else { u0 };
                    let Some(o) = at(other) else { continue };
                    if self.hangs(other) {
                        hanging.push((other, rigid(o)));
                    } else {
                        let from = turned.get(&other).copied().unwrap_or(o);
                        if let Some(t) = tangent_from(from, c1, f1, (o - f0, f0 - c0)) {
                            f1 = t;
                        }
                    }
                }
            }
            let slid = f1 - rigid(f0);
            moves.extend(hanging.into_iter().map(|(p, q)| (p, q + slid)));
            moves.extend(centres.into_iter().map(|c| (c, c1)));
            moves.extend(fars.into_iter().map(|f| (f, f1)));
        }
        for (p, q) in moves {
            let _ = self.doc.set_point(p, q);
        }
    }

    /// Whether, against `start`, a line not `released` grew or shrank past [`FLUNG`] times
    /// its length, or turned end for end (not one in `named`), or a radius grew (radii are
    /// never grown).
    fn reshaped(
        &self,
        start: &Geometry,
        named: &HashSet<EntityId>,
        released: &HashSet<EntityId>,
    ) -> bool {
        self.flung_a_line(start, named, released) || self.grown_rounds(start).next().is_some()
    }

    /// [`reshaped`](Self::reshaped)'s lines: whether, against `start`, a line not
    /// `released` grew or shrank past [`FLUNG`] times its length, or turned end for end
    /// (not one in `named`).
    fn flung_a_line(
        &self,
        start: &Geometry,
        named: &HashSet<EntityId>,
        released: &HashSet<EntityId>,
    ) -> bool {
        let was: HashMap<EntityId, DVec2> = start.points.iter().copied().collect();
        self.doc.iter().any(|(id, e)| match e.kind {
            EntityKind::Line { a, b } if !released.contains(&id) => {
                let (Some(a0), Some(b0), Ok(a1), Ok(b1)) = (
                    was.get(&a),
                    was.get(&b),
                    self.doc.point(a),
                    self.doc.point(b),
                ) else {
                    return false;
                };
                let (before, now) = (*b0 - *a0, b1 - a1);
                let (l0, l1) = (before.length(), now.length());
                l0 > 0.0
                    && (l1 > FLUNG * l0
                        || l1 < l0 / FLUNG
                        || (!named.contains(&id) && before.dot(now) < 0.0))
            }
            _ => false,
        })
    }

    /// The arcs and circles whose radius, against `start`, grew (past rounding: one part
    /// in a million).
    fn grown_rounds<'a>(&'a self, start: &'a Geometry) -> impl Iterator<Item = EntityId> + 'a {
        let was: HashMap<EntityId, DVec2> = start.points.iter().copied().collect();
        let radius_was: HashMap<EntityId, f64> = start.circles.iter().copied().collect();
        let grew = |before: f64, now: f64| now > before * (1.0 + 1e-6) + 1e-9;
        self.doc.iter().filter_map(move |(id, e)| {
            let grown = match e.kind {
                EntityKind::Arc { center, start, .. } => {
                    match (
                        was.get(&center),
                        was.get(&start),
                        self.doc.point(center),
                        self.doc.point(start),
                    ) {
                        (Some(c0), Some(s0), Ok(c1), Ok(s1)) => {
                            grew(c0.distance(*s0), c1.distance(s1))
                        }
                        _ => false,
                    }
                }
                EntityKind::Circle { radius, .. } => {
                    radius_was.get(&id).is_some_and(|&r0| grew(r0, radius))
                }
                _ => false,
            };
            grown.then_some(id)
        })
    }

    /// The rounds an edit grew against `start` that nothing lets grow: not one the edit
    /// names, nor one a driving dimension or pin sizes (it can't grow), nor what walls,
    /// openings and offsets make (made again from their sources, they follow them).
    fn grown_held_rounds(&self, start: &Geometry, named: &HashSet<EntityId>) -> Vec<EntityId> {
        let owners = (self.doc.has_walls() || self.doc.has_offsets() || self.doc.has_arrays())
            .then(|| self.wall_owners());
        // (A size on a curved wall's face is its centreline's: that is what it names.)
        let faces = drift_geom::walls::lower::centrelines_of(&self.doc, named.iter().copied());
        let centrelines: HashSet<EntityId> = faces.values().map(|(centre, _)| *centre).collect();
        self.grown_rounds(start)
            .filter(|id| !named.contains(id) && !centrelines.contains(id))
            .filter(|id| owners.as_ref().is_none_or(|o| !o.generated(*id)))
            .filter(|id| {
                !self.doc.constraints_on(*id).any(|c| {
                    !self.doc.is_driven(c)
                        && matches!(
                            self.doc.constraint(c),
                            Some(Constraint::Radius { curve, .. }
                                | Constraint::Diameter { curve, .. }
                                | Constraint::FixRadius { curve, .. }) if curve == id
                        )
                })
            })
            .collect()
    }

    /// [`solve_typed_size`](Self::solve_typed_size) keeping `shapes`. `start`: the geometry
    /// as the edit found it. Turning ([`Shapes::Turned`]) with nothing kept in place, or
    /// where it can't stay, the named lines turn from where they were.
    fn solve_typed_size_keeping(
        &mut self,
        id: ConstraintId,
        named: &HashSet<EntityId>,
        keep: Option<EntityId>,
        degenerate_before: &[EntityId],
        start: &Geometry,
        shapes: Shapes,
    ) -> SolveReport {
        let kept = keep
            .is_some_and(|k| self.keep_in_place(&[id], named, k, degenerate_before, start, shapes));
        // A round's radius or diameter whose centre can't stay (#678, the review of #687):
        // the round it sizes takes up the change, as when the size is first typed in the
        // Inspector (`solve_new_relations`), not the whole sketch as a plain solve would
        // share it. So the temporary dimension and the Inspector move the same, and as
        // little: the centre goes only where the radius needs it.
        let sizes_a_round = matches!(
            self.doc.constraint(id),
            Some(Constraint::Radius { .. } | Constraint::Diameter { .. })
        );
        match shapes {
            Shapes::Turned if !kept => {
                self.solve_new_constraints(&[id], named.clone(), None, Shapes::Turned);
                self.solve_commit()
            }
            Shapes::Kept if !kept && sizes_a_round => {
                self.solve_new_constraints(&[id], named.clone(), None, Shapes::Kept);
                if let Some(k) = keep {
                    self.keep_centre_turning_tangents(&[id], named, k, degenerate_before, start);
                }
                self.solve_commit()
            }
            Shapes::Kept | Shapes::Turned | Shapes::TangentsTurn => self.solve_commit(),
            Shapes::AsBefore => self.solve(&[]),
        }
    }

    pub fn remove_constraint(&mut self, id: ConstraintId) {
        self.doc.begin();
        self.doc.remove_constraint(id);
        self.commit("Delete constraint");
    }

    /// The relation like `wanted` that is already on the sketch: the same kind, on the same
    /// geometry.
    pub(crate) fn existing_relation(&self, wanted: &Constraint) -> Option<ConstraintId> {
        let on = |c: &Constraint| {
            let mut ids: Vec<EntityId> = c.entities().collect();
            ids.sort_unstable();
            ids
        };
        let target = on(wanted);
        let first = *target.first()?;
        self.doc.constraints_on(first).find(|id| {
            self.doc.constraint(*id).is_some_and(|c| {
                std::mem::discriminant(c) == std::mem::discriminant(wanted) && on(c) == target
            })
        })
    }

    /// Whether `option` is Fix: pins of points and radii where they are.
    pub fn is_fix_option(option: &ConstraintOption) -> bool {
        !option.constraints.is_empty()
            && option
                .constraints
                .iter()
                .all(|c| c.is_point_fix() || matches!(c, Constraint::FixRadius { .. }))
    }

    /// The pins (a point's Fix, or its x or y alone; a radius's) on what `fix` pins.
    pub(super) fn pins_on(&self, fix: &Constraint) -> impl Iterator<Item = ConstraintId> + '_ {
        let target = fix.entities().next();
        target.into_iter().flat_map(move |e| {
            self.doc.constraints_on(e).filter(move |id| {
                self.doc.constraint(*id).is_some_and(|c| {
                    (c.is_point_fix() || matches!(c, Constraint::FixRadius { .. }))
                        && c.entities().next() == Some(e)
                })
            })
        })
    }

    /// The relations of `option` that are already on the sketch. For Fix, every pin on what
    /// it pins (Fix may have pinned only a point's x or y, or left a point others hold).
    pub fn existing_relations(&self, option: &ConstraintOption) -> Vec<ConstraintId> {
        if Self::is_fix_option(option) {
            let mut ids: Vec<ConstraintId> = option
                .constraints
                .iter()
                .flat_map(|c| self.pins_on(c))
                .collect();
            ids.sort_unstable();
            ids.dedup();
            return ids;
        }
        option
            .constraints
            .iter()
            .filter_map(|c| self.existing_relation(c))
            .collect()
    }

    /// The relations of `option` that aren't on the sketch yet. For Fix, the pins of what is
    /// neither pinned nor already held fully by other relations and dimensions (#203).
    pub fn missing_relations(&self, option: &ConstraintOption) -> Vec<Constraint> {
        if Self::is_fix_option(option) {
            return option
                .constraints
                .iter()
                .filter(|c| {
                    self.pins_on(c).next().is_none()
                        && c.entities().next().is_none_or(|e| {
                            self.analysis().definitions.get(&e)
                                != Some(&drift_solver::Definition::Full)
                        })
                })
                .copied()
                .collect();
        }
        option
            .constraints
            .iter()
            .filter(|c| self.existing_relation(c).is_none())
            .copied()
            .collect()
    }

    /// Whether everything `option` would add is already there (Fix: something picked is
    /// pinned, and nothing is left free).
    pub fn has_relations(&self, option: &ConstraintOption) -> bool {
        !option.constraints.is_empty()
            && self.missing_relations(option).is_empty()
            && (!Self::is_fix_option(option) || !self.existing_relations(option).is_empty())
    }

    /// Take relations off (one undo step).
    pub fn remove_relations(&mut self, ids: &[ConstraintId]) {
        if ids.is_empty() {
            return;
        }
        self.doc.begin();
        for id in ids {
            self.doc.remove_constraint(*id);
        }
        self.commit("Remove relation");
    }

    /// The relations and the dimensions on the selection: on its curves, their points, and
    /// picked midpoints (so also those holding it to geometry that isn't picked). A wall
    /// picked by a click is its segment clicked (see
    /// [`constraint_picks`](Self::constraint_picks)).
    pub fn selection_constraints(&self) -> (Vec<ConstraintId>, Vec<ConstraintId>) {
        let picks = self.constraint_picks();
        let mut on = self.doc.defining_points(picks.iter().copied());
        on.extend(picks.iter().copied());
        on.extend(self.selected_midpoints.iter().copied());
        if on.is_empty() {
            return (Vec::new(), Vec::new());
        }
        self.doc
            .constraints()
            .filter(|(_, c)| c.entities().any(|e| on.contains(&e)))
            .map(|(id, c)| (id, c.is_dimension()))
            .fold((Vec::new(), Vec::new()), |(mut r, mut d), (id, dim)| {
                if dim {
                    d.push(id);
                } else {
                    r.push(id);
                }
                (r, d)
            })
    }

    /// Remove constraints as one undo step; how many went.
    pub fn clear_constraints(&mut self, ids: &[ConstraintId], label: &str) -> usize {
        if ids.is_empty() {
            return 0;
        }
        self.doc.begin();
        for id in ids {
            self.doc.remove_constraint(*id);
        }
        if self.commit(label) { ids.len() } else { 0 }
    }

    /// Whether adding `constraints` would over-define the sketch. Nothing is changed.
    pub fn would_conflict(&mut self, constraints: &[Constraint]) -> bool {
        if constraints.is_empty() {
            return false;
        }
        self.doc.begin();
        let added = constraints
            .iter()
            .all(|c| self.doc.add_constraint(*c).is_ok());
        let bad = !added || {
            let lowering = self.lowering();
            let report = drift_solver::solve(
                &mut self.doc,
                &SolveOptions {
                    analyze: true,
                    lowering,
                    ..Default::default()
                },
            );
            self.new_conflicts(&report)
        };
        self.doc.rollback();
        self.sync();
        bad
    }

    /// Add a relation that an operation infers (a trimmed end kept on the curve that cut it,
    /// mirrored points kept symmetric, a fillet kept tangent...), inside its transaction. With
    /// automatic relations off nothing is added: the geometry is left as plain geometry.
    /// Relations the user asks for by name don't come through here.
    pub fn relate(&mut self, relation: Constraint) -> Option<ConstraintId> {
        if !self.prefs.auto_relations {
            return None;
        }
        self.doc.add_constraint(relation).ok()
    }

    /// The dimension that already sets what `wanted` would (a line's length is the distance
    /// between its ends, either way round; a circle's radius and diameter are one size).
    pub fn size_dimension(&self, wanted: &Constraint) -> Option<ConstraintId> {
        self.size_dimension_found(wanted).map(|(id, _)| id)
    }

    /// [`Self::size_dimension`] with the dimension as it is.
    fn size_dimension_found(&self, wanted: &Constraint) -> Option<(ConstraintId, Constraint)> {
        let same = |c: &Constraint| match (c, wanted) {
            (
                Constraint::Distance { a: a1, b: b1, .. },
                Constraint::Distance { a: a2, b: b2, .. },
            ) => (a1 == a2 && b1 == b2) || (a1 == b2 && b1 == a2),
            (
                Constraint::Radius { curve: c1, .. } | Constraint::Diameter { curve: c1, .. },
                Constraint::Radius { curve: c2, .. } | Constraint::Diameter { curve: c2, .. },
            ) => c1 == c2,
            _ => false,
        };
        self.doc
            .constraints()
            .find(|(_, c)| same(c))
            .map(|(id, c)| (id, *c))
    }

    /// Set a size typed into the inspector (`text` may use units and variables): changes the
    /// dimension that already sets it, or adds one.
    pub fn set_size(&mut self, wanted: Constraint, text: &str) -> Result<ConstraintId, EditError> {
        let evaluated = self.evaluate_text(text, dimension_kind(&wanted))?;
        if let Some((id, existing)) = self.size_dimension_found(&wanted) {
            // A radius typed where the diameter is dimensioned (or the reverse).
            let factor = match (&existing, &wanted) {
                (Constraint::Diameter { .. }, Constraint::Radius { .. }) => 2.0,
                (Constraint::Radius { .. }, Constraint::Diameter { .. }) => 0.5,
                _ => 1.0,
            };
            if factor == 1.0 {
                self.set_dimension_text(id, text)?;
            } else {
                let value = self.doc.units().format_length(evaluated.value * factor);
                self.set_dimension_text(id, &value)?;
            }
            return Ok(id);
        }
        let c = wanted.with_value(evaluated.value);
        // One end stays where it is, as when the size is changed later (#348).
        let keep = self.typed_keep(&c);
        let id = self.add_constraints_keeping(c.type_name(), &[c], keep, true)?[0];
        if !evaluated.references.is_empty() {
            // Keep the link to the variables it was typed with.
            self.set_dimension_text(id, text)?;
        }
        Ok(id)
    }

    /// Give the geometry the size `wanted` describes, once: as [`Editor::set_size`], but
    /// without leaving a dimension behind to hold it (one undo step). For sizes typed in
    /// the inspector while automatic relations are off.
    pub fn resize_once(&mut self, wanted: Constraint, text: &str) -> Result<(), EditError> {
        let evaluated = self.evaluate_text(text, dimension_kind(&wanted))?;
        let c = wanted.with_value(evaluated.value);
        let keep = self.typed_keep(&c);
        let degenerate_before = drift_solver::degenerate_entities(&self.doc);
        self.doc.begin();
        if let Err(error) = self.resize_in_transaction(c, keep, &degenerate_before) {
            self.doc.rollback();
            self.sync();
            return Err(error);
        }
        self.commit("Resize");
        Ok(())
    }

    /// Give the geometry the size `c` says in the open transaction, leaving no dimension.
    /// `keep`: what of it stays put if it can. On an error the caller rolls back.
    pub(crate) fn resize_in_transaction(
        &mut self,
        c: Constraint,
        keep: Option<EntityId>,
        degenerate_before: &[EntityId],
    ) -> Result<(), EditError> {
        let named: HashSet<EntityId> = c.entities().collect();
        let keep = self.kept_entity(keep, &named, self.analysis());
        let before = self.points_and_circles();
        let id = self
            .doc
            .add_constraint(c)
            .map_err(|e| EditError::Invalid(e.to_string()))?;
        self.settle_fillet(&c);
        if let Some(error) =
            self.solve_typed_size_checked(id, &named, keep, degenerate_before, &before)
        {
            return Err(error);
        }
        // The geometry is where the size put it; the size itself isn't kept.
        self.doc.remove_constraint(id);
        Ok(())
    }
}

impl Editor {
    /// Whether a constraint names a wall's generated face or corner.
    pub(crate) fn on_wall_faces(&self, c: &Constraint) -> bool {
        (self.doc.has_walls() || self.doc.has_offsets() || self.doc.has_arrays()) && {
            let owners = self.wall_owners();
            c.entities().any(|e| owners.generated(e))
        }
    }

    /// Why a relation (or driving dimension) on walls can't hold them: between a wall and
    /// sketch geometry (see [`crate::sandbox`]), on a corner or an end edge, or of a kind a
    /// face can't take (see `drift_geom::walls::lower`). None when it can, or names none.
    pub(crate) fn refused_on_walls(&self, c: &Constraint) -> Option<String> {
        if self.crosses_sandbox(c) {
            return Some(crate::sandbox::SANDBOX.to_owned());
        }
        // On an opening's jamb: it holds the opening where it can (see `opening_dims`).
        if let Some(held) = self.opening_dim_check(c) {
            return held.err();
        }
        if !self.on_wall_faces(c) {
            return None;
        }
        // An offset's curves follow their source: nothing is lowered, nothing holds them.
        if self.doc.has_offsets() {
            let owners = self.wall_owners();
            if c.entities().any(|e| owners.offset(e).is_some()) {
                return Some(
                    "An offset's curves follow its source: relate the source, or Detach the \
                     offset"
                        .to_owned(),
                );
            }
        }
        if c.entities().any(|e| self.array_of(e).is_some()) {
            return Some(crate::arrays::FOLLOWS.to_owned());
        }
        drift_geom::walls::lower::lower_constraint(&self.doc, c)?.err()
    }
}

/// A round [`Editor::turn_to`] carries with the line it turns: the arc, the points joined
/// at its centre and at its far end, and where those were.
struct Carried {
    arc: EntityId,
    centres: HashSet<EntityId>,
    fars: HashSet<EntityId>,
    c0: DVec2,
    f0: DVec2,
}

/// Where a line from `from` meets the circle round `centre` through `near` tangent, at the
/// touching point nearer `near`, if the line met it tangent before (`was`: the line's
/// direction there and the radius out to that end, as they were). None where it didn't
/// (a corner stays a corner) or `from` is inside the circle.
fn tangent_from(from: DVec2, centre: DVec2, near: DVec2, was: (DVec2, DVec2)) -> Option<DVec2> {
    let (along, radial) = (was.0.try_normalize()?, was.1.try_normalize()?);
    if along.dot(radial).abs() >= 1e-4 {
        return None;
    }
    let r = near.distance(centre);
    let d = from - centre;
    let l = d.length();
    if !(r > 0.0 && l > r) {
        return None;
    }
    let u = d / l;
    let half = (r / l).acos();
    [half, -half]
        .into_iter()
        .map(|t| centre + DVec2::from_angle(t).rotate(u) * r)
        .min_by(|p, q| p.distance(near).total_cmp(&q.distance(near)))
}
