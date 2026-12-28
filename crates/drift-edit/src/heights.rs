//! How high walls are and how far over the floor their openings start: typed as a thickness
//! is, a length or an expression of variables, and worked out again when those change. Nothing
//! in the plan moves with them; schedules, tags and the link to Blender say them.

use drift_core::{Amount, Kind, Opening, OpeningId, Wall, WallId};

use crate::editor::{EditError, Editor};

impl Editor {
    /// A height from typed text, `can_be` one: the length, and the expression where it names
    /// variables. None for nothing typed.
    fn height_typed(
        &self,
        text: &str,
        can_be: fn(&Amount) -> bool,
        why_not: &str,
    ) -> Result<Option<Amount>, EditError> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        let e = self.evaluate_text(text, Kind::Length)?;
        let height = Amount {
            value: e.value,
            expr: (!e.references.is_empty()).then_some(e.text),
        };
        if can_be(&height) {
            Ok(Some(height))
        } else {
            Err(EditError::Invalid(why_not.into()))
        }
    }

    /// A wall's height from typed text; none for as high as the drawing's walls.
    pub fn wall_height_typed(&self, text: &str) -> Result<Option<Amount>, EditError> {
        self.height_typed(
            text,
            Amount::is_height,
            "A wall's height must be more than 0",
        )
    }

    /// An opening's sill from typed text; none for as its kind has it.
    pub fn sill_typed(&self, text: &str) -> Result<Option<Amount>, EditError> {
        self.height_typed(
            text,
            Amount::is_sill,
            "An opening's sill can't be below the floor",
        )
    }

    /// Set walls' own height from typed text; nothing typed leaves them as high as the
    /// drawing's walls.
    pub fn set_wall_height(&mut self, walls: &[WallId], text: &str) -> Result<(), EditError> {
        let height = self.wall_height_typed(text)?;
        self.edit_walls(walls, "Wall height", |w| w.height = height.clone());
        Ok(())
    }

    /// Set how high the drawing's walls are, but for those with a height of their own, from
    /// typed text; nothing typed leaves it unsaid.
    pub fn set_drawing_wall_height(&mut self, text: &str) -> Result<(), EditError> {
        let height = self.wall_height_typed(text)?;
        if height.as_ref() == self.doc.wall_height() {
            return Ok(());
        }
        self.doc.begin();
        if let Err(e) = self.doc.set_wall_height(height) {
            self.doc.rollback();
            self.sync();
            return Err(EditError::Invalid(e.to_string()));
        }
        self.commit("Walls' height");
        Ok(())
    }

    /// Set openings' sill from typed text; nothing typed leaves it as their kind has it.
    pub fn set_opening_sill(
        &mut self,
        openings: &[OpeningId],
        text: &str,
    ) -> Result<(), EditError> {
        let sill = self.sill_typed(text)?;
        self.edit_openings(openings, "Opening sill", |o| o.sill = sill.clone());
        Ok(())
    }

    /// Re-evaluate the expressions of heights and sills (inside a transaction).
    pub(crate) fn apply_heights(&mut self) -> Result<(), EditError> {
        let linked = |a: &Option<Amount>| a.as_ref().is_some_and(|a| a.expr.is_some());
        let walls: Vec<(WallId, Wall)> = (self.doc.walls())
            .filter(|(_, w)| linked(&w.height))
            .map(|(id, w)| (id, w.clone()))
            .collect();
        let openings: Vec<(OpeningId, Opening)> = (self.doc.openings())
            .filter(|(_, o)| linked(&o.sill))
            .map(|(id, o)| (id, o.clone()))
            .collect();
        let usual = self.doc.wall_height().cloned();
        if walls.is_empty() && openings.is_empty() && !linked(&usual) {
            return Ok(());
        }
        let eval = drift_core::params::evaluate(&self.doc);
        // What `a` is now, if that is another value it can have.
        let doc = self.doc.clone();
        let now = |a: Option<Amount>, can_be: fn(&Amount) -> bool, what: String| {
            let Some((a, e)) = a.and_then(|a| a.expr.clone().map(|e| (a, e))) else {
                return Ok(None);
            };
            let value = drift_core::params::evaluate_text(&doc, &eval, &e, Kind::Length)
                .map_err(|e| EditError::Invalid(format!("{what}: {}", e.0)))?
                .value;
            let next = Amount { value, ..a.clone() };
            Ok(Some(next).filter(|next| can_be(next) && *next != a))
        };
        let height = Amount::is_height;
        if let Some(h) = now(usual, height, "The drawing's wall height".into())? {
            let _ = self.doc.set_wall_height(Some(h));
        }
        for (id, mut w) in walls {
            if let Some(h) = now(w.height.take(), height, format!("Wall {id}'s height"))? {
                w.height = Some(h);
                let _ = self.doc.set_wall(id, w);
            }
        }
        for (id, mut o) in openings {
            if let Some(s) = now(
                o.sill.take(),
                Amount::is_sill,
                format!("Opening {id}'s sill"),
            )? {
                o.sill = Some(s);
                let _ = self.doc.set_opening(id, o);
            }
        }
        Ok(())
    }
}
