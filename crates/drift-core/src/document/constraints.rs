//! Constraints: validation, driven dimensions, label placement and extension lines.

use super::*;

impl Document {
    pub fn constraint(&self, id: ConstraintId) -> Option<&Constraint> {
        self.constraints.get(&id)
    }

    /// All constraints in id order.
    pub fn constraints(&self) -> impl Iterator<Item = (ConstraintId, &Constraint)> {
        self.constraints.iter().map(|(id, c)| (*id, c))
    }

    pub fn constraint_count(&self) -> usize {
        self.constraints.len()
    }

    /// Constraints that refer to `entity`.
    pub fn constraints_on(&self, entity: EntityId) -> impl Iterator<Item = ConstraintId> + '_ {
        self.constraints
            .iter()
            .filter(move |(_, c)| c.entities().any(|e| e == entity))
            .map(|(id, _)| *id)
    }

    /// What makes a constraint refer to a curve's own points where that means nothing: a
    /// curve's point held on the curve, symmetry about a line through the points, a line's
    /// end at its own midpoint.
    pub(super) fn self_referencing(&self, constraint: &Constraint) -> Option<&'static str> {
        let points_of = |id: &EntityId| self.entities.get(id).map(|e| e.kind.points());
        match constraint {
            Constraint::PointOnCurve { point, curve }
                if points_of(curve).is_some_and(|mut ps| ps.any(|p| p == *point)) =>
            {
                Some("point on its own curve")
            }
            Constraint::Symmetric { a, b, axis }
                if points_of(axis).is_some_and(|mut ps| ps.any(|p| p == *a || p == *b)) =>
            {
                Some("symmetric about a line through the points")
            }
            Constraint::Midpoint { point, line }
                if matches!(
                    self.entities.get(line).map(|e| e.kind),
                    Some(EntityKind::Line { a, b }) if *point == a || *point == b
                ) =>
            {
                Some("midpoint")
            }
            Constraint::Corner { point, a, b }
                if [a, b]
                    .iter()
                    .any(|c| points_of(c).is_some_and(|mut ps| ps.any(|p| p == *point))) =>
            {
                Some("corner on its own curve")
            }
            _ => None,
        }
    }

    /// Check that a constraint refers to existing entities of the right kinds.
    pub fn validate(&self, constraint: &Constraint) -> Result<(), DocumentError> {
        if constraint.is_degenerate() {
            return Err(DocumentError::Degenerate("constraint"));
        }
        if !constraint.value_is_valid() {
            return Err(DocumentError::InvalidValue);
        }
        let mut kinds = Vec::new();
        for (id, slot) in constraint.slots() {
            let kind = self.get(id).ok_or(DocumentError::Missing(id))?.kind;
            // (A block copy's geometry is only ever measured.)
            if !constraint.is_dimension() && self.is_block_ref(id) {
                return Err(DocumentError::CopyOnlyMeasured);
            }
            // (Nor by an angle about a point: the file has that as lines to its points, and an
            // older build refuses a file with a line on a copy's.)
            if matches!(constraint, Constraint::PointAngle { .. }) && self.is_block_ref(id) {
                return Err(DocumentError::Degenerate("angle on a block copy's point"));
            }
            let ok = match slot {
                Slot::Point => kind.is_point(),
                Slot::PointOrMidpoint => kind.is_point() || matches!(kind, EntityKind::Line { .. }),
                Slot::Line => matches!(kind, EntityKind::Line { .. }),
                Slot::Circular => {
                    matches!(kind, EntityKind::Circle { .. } | EntityKind::Arc { .. })
                }
                Slot::LineOrCircular => matches!(
                    kind,
                    EntityKind::Line { .. } | EntityKind::Circle { .. } | EntityKind::Arc { .. }
                ),
                Slot::Curve => !kind.is_point(),
            };
            if !ok {
                return Err(DocumentError::WrongKind {
                    id,
                    expected: slot.describe(),
                });
            }
            kinds.push(kind);
        }
        // Tangency is meaningless between a curve and itself (caught by `is_degenerate`).
        if let Some(why) = self.self_referencing(constraint) {
            return Err(DocumentError::Degenerate(why));
        }
        // Tangent to a circle or arc, or at a shared end to an elliptical arc or Bézier.
        if let Constraint::Tangent { b, .. } = constraint {
            let ok = match kinds[1] {
                EntityKind::Circle { .. } | EntityKind::Arc { .. } => true,
                EntityKind::EllipseArc { .. } | EntityKind::Bezier { .. } => {
                    kinds[0].shared_end(&kinds[1]).is_some()
                }
                _ => false,
            };
            if !ok {
                return Err(DocumentError::WrongKind {
                    id: *b,
                    expected: "a circle or arc, or an elliptical arc or curve ending where it does",
                });
            }
        }
        // Equal needs two lines or two circular curves.
        if let Constraint::Equal { b, .. } = constraint {
            let first_is_line = matches!(kinds[0], EntityKind::Line { .. });
            if first_is_line != matches!(kinds[1], EntityKind::Line { .. }) {
                return Err(DocumentError::WrongKind {
                    id: *b,
                    expected: if first_is_line {
                        "a line"
                    } else {
                        "a circle or arc"
                    },
                });
            }
        }
        Ok(())
    }

    pub fn add_constraint(
        &mut self,
        constraint: Constraint,
    ) -> Result<ConstraintId, DocumentError> {
        self.validate(&constraint)?;
        let constraint = self.inner_first(constraint);
        let id = ConstraintId(self.next_constraint_id);
        self.next_constraint_id += 1;
        self.touch_constraint(id);
        self.constraints.insert(id, constraint);
        self.keep_copy_dimension_driven(id);
        Ok(id)
    }

    /// `c`, with a gap between circles put inner first, as drawn now: so which one is outside
    /// is the relation's, not whatever the geometry is at the next solve (nor which was picked
    /// first, nor how a file spelled it). Adding and reading a drawing both go by it.
    pub(super) fn inner_first(&self, c: Constraint) -> Constraint {
        match c {
            Constraint::RadialGap { a, b, value }
                if self
                    .radius_here(a)
                    .zip(self.radius_here(b))
                    .is_some_and(|(ra, rb)| ra > rb) =>
            {
                Constraint::RadialGap { a: b, b: a, value }
            }
            c => c,
        }
    }

    /// A circle's or arc's radius as drawn now.
    fn radius_here(&self, curve: EntityId) -> Option<f64> {
        match self.get(curve)?.kind {
            EntityKind::Circle { radius, .. } => Some(radius),
            EntityKind::Arc { center, start, .. } => {
                Some(self.point(center).ok()?.distance(self.point(start).ok()?))
            }
            _ => None,
        }
    }

    /// Replace a constraint (e.g. to change a dimension's value).
    pub fn set_constraint(
        &mut self,
        id: ConstraintId,
        constraint: Constraint,
    ) -> Result<(), DocumentError> {
        if !self.constraints.contains_key(&id) {
            return Err(DocumentError::MissingConstraint(id));
        }
        self.validate(&constraint)?;
        self.touch_constraint(id);
        self.constraints.insert(id, constraint);
        self.keep_copy_dimension_driven(id);
        Ok(())
    }

    /// Insert a constraint with a known id (loading a file). One on a block copy's geometry
    /// is driven.
    pub fn insert_constraint(
        &mut self,
        id: ConstraintId,
        constraint: Constraint,
    ) -> Result<(), DocumentError> {
        self.validate(&constraint)?;
        let constraint = self.inner_first(constraint);
        self.next_constraint_id = self.next_constraint_id.max(id.0.saturating_add(1));
        self.touch_constraint(id);
        self.constraints.insert(id, constraint);
        self.keep_copy_dimension_driven(id);
        Ok(())
    }

    /// A dimension on a block copy's geometry is always driven: whoever adds it, the solver
    /// never sees it.
    fn keep_copy_dimension_driven(&mut self, id: ConstraintId) {
        if self.measures_block_copy(id) && !self.driven.contains(&id) {
            self.touch_key(Key::Driven(id));
            self.driven.insert(id);
            self.set_expression(id, None);
        }
    }

    pub fn remove_constraint(&mut self, id: ConstraintId) {
        if self.constraints.contains_key(&id) {
            self.touch_constraint(id);
            self.constraints.remove(&id);
        }
        if self.placements.contains_key(&id) {
            self.touch_key(Key::Placement(id));
            self.placements.remove(&id);
        }
        if self.extension_starts.contains_key(&id) {
            self.touch_key(Key::ExtensionStarts(id));
            self.extension_starts.remove(&id);
        }
        if self.label_spots.contains_key(&id) {
            self.touch_key(Key::LabelSpot(id));
            self.label_spots.remove(&id);
        }
        if self.driven.contains(&id) {
            self.touch_key(Key::Driven(id));
            self.driven.remove(&id);
        }
        self.set_expression(id, None);
        self.set_dim_note(id, None);
    }

    /// Whether a dimension is driven (a reference that reports but doesn't constrain).
    pub fn is_driven(&self, id: ConstraintId) -> bool {
        self.driven.contains(&id)
    }

    /// Make a dimension driven or driving. Only dimensions can be driven. A gap between circles
    /// made driving again is put inner first as drawn now: driven, it held neither inside the
    /// other, and they may have passed each other since (#523).
    pub fn set_driven(&mut self, id: ConstraintId, driven: bool) -> Result<(), DocumentError> {
        let constraint = self
            .constraints
            .get(&id)
            .copied()
            .ok_or(DocumentError::MissingConstraint(id))?;
        if driven && !constraint.is_dimension() {
            return Err(DocumentError::InvalidValue);
        }
        if !driven && self.measures_block_copy(id) {
            return Err(DocumentError::CopyOnlyMeasured);
        }
        if self.driven.contains(&id) != driven {
            self.touch_key(Key::Driven(id));
            if driven {
                self.driven.insert(id);
            } else {
                self.driven.remove(&id);
                let ordered = self.inner_first(constraint);
                if ordered != constraint {
                    self.touch_constraint(id);
                    self.constraints.insert(id, ordered);
                }
            }
        }
        Ok(())
    }

    /// Where a dimension's label sits, as an offset from its anchor (see [`Document`]) in
    /// paper mm: on a sheet it is that far from its anchor at any view scale, and in the
    /// model it is that times the scale it is drawn at (see [`Self::model_placement`]).
    pub fn placement(&self, id: ConstraintId) -> Option<DVec2> {
        self.placements.get(&id).copied()
    }

    /// [`Self::placement`] in world mm in the model: at the drawing scale.
    pub fn model_placement(&self, id: ConstraintId) -> Option<DVec2> {
        self.placement(id).map(|p| p * self.draft_style().scale)
    }

    pub fn set_placement(&mut self, id: ConstraintId, offset: DVec2) -> Result<(), DocumentError> {
        if !self.constraints.contains_key(&id) {
            return Err(DocumentError::MissingConstraint(id));
        }
        if !offset.is_finite() {
            return Err(DocumentError::InvalidValue);
        }
        if self.placements.get(&id) != Some(&offset) {
            self.touch_key(Key::Placement(id));
            self.placements.insert(id, offset);
        }
        Ok(())
    }

    /// Where a dimension's extension lines start, per end: a distance from the measured point
    /// along the extension line (toward the dimension line), or `None` for automatic.
    pub fn extension_starts(&self, id: ConstraintId) -> [Option<f64>; 2] {
        self.extension_starts.get(&id).copied().unwrap_or_default()
    }

    /// Set where one end's extension line starts (`end` 0 or 1), or `None` for automatic.
    pub fn set_extension_start(
        &mut self,
        id: ConstraintId,
        end: usize,
        start: Option<f64>,
    ) -> Result<(), DocumentError> {
        if !self.constraints.contains_key(&id) {
            return Err(DocumentError::MissingConstraint(id));
        }
        if end > 1 || start.is_some_and(|s| !s.is_finite()) {
            return Err(DocumentError::InvalidValue);
        }
        let mut starts = self.extension_starts(id);
        if starts[end] != start {
            starts[end] = start;
            self.touch_key(Key::ExtensionStarts(id));
            if starts == [None, None] {
                self.extension_starts.remove(&id);
            } else {
                self.extension_starts.insert(id, starts);
            }
        }
        Ok(())
    }

    /// Where a linear dimension's label was dragged off its line (#780), or `None` when it is
    /// on the line.
    pub fn label_spot(&self, id: ConstraintId) -> Option<LabelSpot> {
        self.label_spots.get(&id).copied()
    }

    /// Put a linear dimension's label off its line at `spot`, or back on it (`None`).
    pub fn set_label_spot(
        &mut self,
        id: ConstraintId,
        spot: Option<LabelSpot>,
    ) -> Result<(), DocumentError> {
        if !self.constraints.contains_key(&id) {
            return Err(DocumentError::MissingConstraint(id));
        }
        if spot.is_some_and(|s| !s.at.is_finite()) {
            return Err(DocumentError::InvalidValue);
        }
        if self.label_spot(id) != spot {
            self.touch_key(Key::LabelSpot(id));
            match spot {
                Some(s) => {
                    self.label_spots.insert(id, s);
                }
                None => {
                    self.label_spots.remove(&id);
                }
            }
        }
        Ok(())
    }

    // ----- Layers ----------------------------------------------------------------------------
}
