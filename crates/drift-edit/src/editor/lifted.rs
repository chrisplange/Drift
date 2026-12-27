//! Relations taken off for a turn and put back after it (#950): under the ids they had, with
//! all that is said of them, so that a dimension is still the same one. (How it looks, whether
//! it is shown and in which views are kept by its id, and stay with it.)

use drift_core::{DimNote, LabelSpot};

use super::*;

/// A level or plumb relation or dimension that a turn took off.
pub struct Lifted {
    id: ConstraintId,
    pub(crate) constraint: Constraint,
    /// It only measures.
    pub(crate) driven: bool,
    expression: Option<String>,
    note: Option<DimNote>,
    label: Option<DVec2>,
    starts: [Option<f64>; 2],
    spot: Option<LabelSpot>,
}

impl Editor {
    /// Take relation `id` off, to be [put back](Self::put_lifted).
    pub(crate) fn lift(&mut self, id: ConstraintId) -> Option<Lifted> {
        let lifted = Lifted {
            id,
            constraint: *self.doc.constraint(id)?,
            driven: self.doc.is_driven(id),
            expression: self.doc.expression(id).map(str::to_owned),
            note: self.doc.dim_note(id).cloned(),
            label: self.doc.placement(id),
            starts: self.doc.extension_starts(id),
            spot: self.doc.label_spot(id),
        };
        self.doc.remove_constraint(id);
        Some(lifted)
    }

    /// Whether a dimension that was lifted, now `c`, no longer goes by the variable it did: held
    /// by something else, the geometry didn't keep its size, and its variable says another.
    pub(crate) fn left_its_variable(lifted: &Lifted, c: &Constraint) -> bool {
        let (Some(was), Some(is)) = (lifted.constraint.value(), c.value()) else {
            return false;
        };
        // (A turn lands within the solver's bar of a size, not on it.)
        let same = drift_core::tolerance::NEAR * was.abs().max(1.0);
        lifted.expression.is_some() && (is.abs() - was.abs()).abs() > same
    }

    /// Put back what was lifted as `c`, which takes its place where the geometry was turned by
    /// `turn`: its label turns with it. It goes by its variable as long as that is its size
    /// ([`left_its_variable`](Self::left_its_variable)). False if the drawing won't have it.
    pub(crate) fn put_lifted(&mut self, lifted: &Lifted, c: Constraint, turn: DVec2) -> bool {
        let id = lifted.id;
        if self.doc.insert_constraint(id, c).is_err() {
            return false;
        }
        if !c.is_dimension() {
            return true;
        }
        let _ = self.doc.set_driven(id, lifted.driven);
        if !Self::left_its_variable(lifted, &c) {
            self.doc.set_expression(id, lifted.expression.clone());
        }
        self.doc.set_dim_note(id, lifted.note.clone());
        if let Some(label) = lifted.label {
            let _ = self.doc.set_placement(id, turn.rotate(label));
        }
        for (end, start) in lifted.starts.into_iter().enumerate() {
            let _ = self.doc.set_extension_start(id, end, start);
        }
        // (From its line, along it and across: that turns with it.)
        let _ = self.doc.set_label_spot(id, lifted.spot);
        true
    }
}
