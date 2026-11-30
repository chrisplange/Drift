//! Swapping which dimension drives (#244): a dimension that would over-define the sketch is
//! added driving, and a dimension in its way is made driven (a reference) in the same step.

use std::collections::{BTreeSet, HashMap};

use drift_core::{Constraint, ConstraintId, DVec2, EntityId};
use drift_solver::SolveReport;

use super::{EditError, Editor};

/// The most dimensions a swap tries, nearest first: each try is a full analysis.
const MOST_TRIED: usize = 24;

/// What a swap makes driving: a new dimension, or a driven one already on the sketch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Swap {
    Add(Constraint),
    Drive(ConstraintId),
}

impl Editor {
    /// The driving dimensions that, made driven, let `adding` drive with the sketch still
    /// defined as much as it is: nearest first (those on the same points or curve as it, then
    /// those sharing a point with it, then the rest of its cluster). Each is tried in a
    /// transaction rolled back after; nothing changes.
    pub fn conflicting_dimensions(&mut self, adding: Swap) -> Vec<ConstraintId> {
        let new = match adding {
            Swap::Add(c) => self.measured(c),
            Swap::Drive(id) => match self.doc.constraint(id) {
                Some(c) => *c,
                None => return Vec::new(),
            },
        };
        let mut candidates: Vec<(usize, ConstraintId)> = {
            let reach = self.cluster_of(&new);
            let near = self.doc.defining_points(new.entities());
            let own: BTreeSet<EntityId> = new.entities().collect();
            self.doc
                .constraints()
                .filter(|(id, c)| {
                    c.is_dimension()
                        && !self.doc.is_driven(*id)
                        && Swap::Drive(*id) != adding
                        && c.entities().any(|e| reach.contains(&e))
                })
                .map(|(id, c)| {
                    let points = self.doc.defining_points(c.entities());
                    let rank = if points == near || c.entities().any(|e| own.contains(&e)) {
                        0
                    } else if !points.is_disjoint(&near) {
                        1
                    } else {
                        2
                    };
                    (rank, id)
                })
                .collect()
        };
        candidates.retain(|(_, id)| {
            self.offset_family(*id).len() <= 1
                && self
                    .doc
                    .constraint(*id)
                    .is_some_and(|c| self.refused_on_walls(c).is_none())
        });
        candidates.sort_by_key(|(rank, _)| *rank);
        candidates.truncate(MOST_TRIED);
        let found: Vec<ConstraintId> = candidates
            .into_iter()
            .map(|(_, id)| id)
            .filter(|old| self.swap_holds(adding, new, *old))
            .collect();
        self.sync();
        found
    }

    /// Make `adding` driving and `old` driven, as one undoable step: a new dimension is added
    /// at what the geometry measures (with its label at `placement`), so nothing moves, and
    /// `old` loses any expression it had and shows what it measures. Refused (nothing
    /// changes) if the sketch would then be over-defined or less defined than it is. Returns
    /// the dimension now driving.
    pub fn swap_dimension(
        &mut self,
        adding: Swap,
        placement: Option<DVec2>,
        old: ConstraintId,
    ) -> Result<ConstraintId, EditError> {
        if self.doc.constraint(old).is_none() || self.doc.is_driven(old) {
            return Err(EditError::Invalid(format!(
                "{old} isn't a driving dimension"
            )));
        }
        let lowering = self.lowering();
        let degenerate_before = drift_solver::degenerate_entities(&self.doc);
        self.doc.begin();
        self.doc.set_expression(old, None);
        if let Err(e) = self.doc.set_driven(old, true) {
            self.doc.rollback();
            self.sync();
            return Err(EditError::Invalid(e.to_string()));
        }
        // Measured with `old` driven: the new dimension must take up what it left free.
        let mid = drift_solver::analyze_with(&self.doc, lowering.as_deref());
        let made = match adding {
            Swap::Add(c) => {
                let c = self.measured(c);
                self.doc.add_constraint(c).and_then(|id| {
                    if let Some(offset) = placement {
                        self.doc.set_placement(id, self.paper_offset(offset))?;
                    }
                    Ok(id)
                })
            }
            Swap::Drive(id) => self.doc.set_driven(id, false).map(|()| id),
        };
        let new = match made {
            Ok(id) => id,
            Err(e) => {
                self.doc.rollback();
                self.sync();
                return Err(EditError::Invalid(e.to_string()));
            }
        };
        self.check_new_constraints("Swap dimension", &[new], &mid, &degenerate_before, None)?;
        self.out.joins_swap = Some((new, self.history.recorded()));
        Ok(new)
    }

    /// Fold the edit just made into the swap that made `id` driving, when nothing came
    /// between them: a swap and the value then typed into it undo together.
    pub fn join_swap(&mut self, id: ConstraintId) {
        if let Some((swapped, at)) = self.out.joins_swap.take()
            && swapped == id
            && self.history.recorded() == at + 1
        {
            self.history.squash_last(2, "Swap dimension");
        }
    }

    /// A dimension `c` at what the geometry measures now (as it is if it can't be measured).
    fn measured(&self, c: Constraint) -> Constraint {
        drift_solver::measure(&self.doc, &c)
            .map(|v| c.with_value(v))
            .unwrap_or(c)
    }

    /// Whether making `old` driven lets `new` drive (see
    /// [`conflicting_dimensions`](Self::conflicting_dimensions)): tried in a transaction,
    /// rolled back.
    fn swap_holds(&mut self, adding: Swap, new: Constraint, old: ConstraintId) -> bool {
        let lowering = self.lowering();
        let analyze = |doc: &drift_core::Document| -> SolveReport {
            drift_solver::analyze_with(doc, lowering.as_deref())
        };
        self.doc.begin();
        self.doc.set_expression(old, None);
        if self.doc.set_driven(old, true).is_err() {
            self.doc.rollback();
            return false;
        }
        let mid = analyze(&self.doc);
        let made = match adding {
            Swap::Add(_) => self.doc.add_constraint(new),
            Swap::Drive(id) => self.doc.set_driven(id, false).map(|()| id),
        };
        let holds = made.is_ok_and(|id| {
            let after = analyze(&self.doc);
            after.conflicts.iter().all(|c| mid.conflicts.contains(c))
                && !after.redundant.contains(&id)
                && after.dof != mid.dof
                && after.dependent_equations <= mid.dependent_equations
        });
        self.doc.rollback();
        holds
    }

    /// Every entity joined to `c`'s through relations, dimensions and the curves the points
    /// define: the part of the sketch a dimension in `c`'s way can be in.
    fn cluster_of(&self, c: &Constraint) -> BTreeSet<EntityId> {
        let mut parent: HashMap<EntityId, EntityId> = HashMap::new();
        fn root(parent: &mut HashMap<EntityId, EntityId>, e: EntityId) -> EntityId {
            let mut r = e;
            while let Some(&p) = parent.get(&r) {
                if p == r {
                    break;
                }
                r = p;
            }
            parent.insert(e, r);
            r
        }
        fn join(parent: &mut HashMap<EntityId, EntityId>, a: EntityId, b: EntityId) {
            let (ra, rb) = (root(parent, a), root(parent, b));
            if ra != rb {
                parent.insert(ra, rb);
            }
        }
        for (id, _) in self.doc.iter() {
            for p in self.doc.defining_points([id]) {
                join(&mut parent, id, p);
            }
        }
        for c in self.doc.constraints().map(|(_, c)| *c).chain([*c]) {
            let mut es = c.entities();
            if let Some(first) = es.next() {
                for e in es {
                    join(&mut parent, first, e);
                }
            }
        }
        let Some(start) = c.entities().next() else {
            return BTreeSet::new();
        };
        let home = root(&mut parent, start);
        let all: Vec<EntityId> = parent.keys().copied().collect();
        all.into_iter()
            .filter(|e| root(&mut parent, *e) == home)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use drift_core::{Constraint as C, DVec2};

    use super::*;

    /// A fixed point and two more along a horizontal line, at x 0, 40 and 100: the middle one
    /// held 40 from the first, the last 100 from it. Fully defined. Returns the editor, the
    /// points and the two dimensions.
    fn chain() -> (Editor, [EntityId; 3], ConstraintId, ConstraintId) {
        let mut ed = Editor::default();
        ed.doc.begin();
        let p = [0.0, 40.0, 100.0].map(|x| ed.doc.add_point(DVec2::new(x, 0.0)));
        let a = ed.doc.add_line(p[0], p[1]).unwrap();
        let b = ed.doc.add_line(p[1], p[2]).unwrap();
        ed.commit("Lines");
        ed.add_constraints(
            "Relations",
            &[
                C::Fix {
                    point: p[0],
                    at: DVec2::ZERO,
                },
                C::Horizontal { line: a },
                C::Horizontal { line: b },
            ],
        )
        .unwrap();
        let near = ed
            .add_dimension(
                C::HorizontalDistance {
                    a: p[0],
                    b: p[1],
                    value: 40.0,
                },
                None,
            )
            .unwrap();
        let far = ed
            .add_dimension(
                C::HorizontalDistance {
                    a: p[0],
                    b: p[2],
                    value: 100.0,
                },
                None,
            )
            .unwrap();
        assert_eq!(ed.analysis().dof, Some(0));
        (ed, p, near, far)
    }

    #[test]
    fn a_conflicting_dimension_swaps_with_the_one_in_its_way() {
        let (mut ed, p, near, far) = chain();
        let overall = C::Distance {
            a: p[0],
            b: p[2],
            value: 100.0,
        };
        assert_eq!(
            ed.add_dimension(overall, None),
            Err(EditError::Redundant),
            "it over-defines"
        );
        let before = ed.doc.clone();
        let depth = ed.history.undo_depth();
        // Only the one on the same points is in its way (the near one, driven, would leave
        // the middle point free).
        assert_eq!(ed.conflicting_dimensions(Swap::Add(overall)), vec![far]);
        assert_eq!(ed.doc, before, "trying them changed nothing");
        // A length of the second line: both are in its way, to pick from.
        let span = C::Distance {
            a: p[1],
            b: p[2],
            value: 60.0,
        };
        assert_eq!(ed.conflicting_dimensions(Swap::Add(span)), vec![near, far]);
        assert_eq!(ed.doc, before);
        let new = ed.swap_dimension(Swap::Add(overall), None, far).unwrap();
        assert!(!ed.doc.is_driven(new));
        assert!(ed.doc.is_driven(far));
        assert!(!ed.doc.is_driven(near));
        assert_eq!(ed.analysis().dof, Some(0), "still fully defined");
        assert_eq!(ed.history.undo_depth(), depth + 1, "one step");
        assert_eq!(
            ed.doc.point(p[2]).unwrap(),
            DVec2::new(100.0, 0.0),
            "nothing moved"
        );
        // The new one drives now: a new value moves the end, the old one reports it.
        ed.set_dimension(new, 120.0).unwrap();
        ed.join_swap(new);
        assert_eq!(
            ed.history.undo_depth(),
            depth + 1,
            "the value joined the swap"
        );
        assert!((ed.dimension_value(far).unwrap() - 120.0).abs() < 1e-6);
        assert!(ed.undo());
        assert_eq!(ed.doc, before, "one undo puts it back");
    }

    #[test]
    fn a_driven_dimension_made_driving_swaps_with_one_in_its_way() {
        let (mut ed, p, near, far) = chain();
        let span = ed
            .add_driven_dimension(
                C::Distance {
                    a: p[1],
                    b: p[2],
                    value: 60.0,
                },
                None,
            )
            .unwrap();
        assert_eq!(ed.set_driven(span, false), Err(EditError::Redundant));
        let before = ed.doc.clone();
        let found = ed.conflicting_dimensions(Swap::Drive(span));
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.contains(&near) && found.contains(&far));
        assert_eq!(ed.swap_dimension(Swap::Drive(span), None, near), Ok(span));
        assert!(!ed.doc.is_driven(span));
        assert!(ed.doc.is_driven(near));
        assert_eq!(ed.analysis().dof, Some(0));
        assert!(ed.undo());
        assert_eq!(ed.doc, before);
    }

    #[test]
    fn a_swap_with_a_dimension_not_in_the_way_is_refused() {
        let (mut ed, p, ..) = chain();
        // A second chain, apart: its dimension isn't in the first one's way.
        ed.doc.begin();
        let q0 = ed.doc.add_point(DVec2::new(0.0, 50.0));
        let q1 = ed.doc.add_point(DVec2::new(30.0, 50.0));
        ed.doc.add_line(q0, q1).unwrap();
        ed.commit("Line");
        let apart = ed
            .add_dimension(
                C::Distance {
                    a: q0,
                    b: q1,
                    value: 30.0,
                },
                None,
            )
            .unwrap();
        let overall = C::Distance {
            a: p[0],
            b: p[2],
            value: 100.0,
        };
        assert!(
            !ed.conflicting_dimensions(Swap::Add(overall))
                .contains(&apart)
        );
        let before = ed.doc.clone();
        assert!(ed.swap_dimension(Swap::Add(overall), None, apart).is_err());
        assert_eq!(ed.doc, before);
    }
}
