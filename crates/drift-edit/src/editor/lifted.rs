//! Relations taken off for a turn and put back after it (#950): under the ids they had, with
//! all that is said of them, so that a dimension is still the same one. (How it looks, whether
//! it is shown and in which views are kept by its id, and stay with it.)

use drift_core::{DimNote, LabelSpot};

use super::*;

/// A level or plumb relation or dimension that a turn took off.
pub struct Lifted {
    pub(crate) id: ConstraintId,
    pub(crate) constraint: Constraint,
    /// It only measures.
    pub(crate) driven: bool,
    /// What it goes by, if by a variable.
    pub(crate) expression: Option<String>,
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

    /// Put back what was lifted as `c`, which takes its place where the geometry was turned by
    /// `turn`: its label turns with it. False if the drawing won't have it.
    pub(crate) fn put_lifted(&mut self, lifted: &Lifted, c: Constraint, turn: DVec2) -> bool {
        let id = lifted.id;
        if self.doc.insert_constraint(id, c).is_err() {
            return false;
        }
        if !c.is_dimension() {
            return true;
        }
        let _ = self.doc.set_driven(id, lifted.driven);
        self.doc.set_expression(id, lifted.expression.clone());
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
