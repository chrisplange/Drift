//! How high walls are and how far over the floor their openings start: typed as a thickness
//! is, a length or an expression of variables, and worked out again when those change. Nothing
//! in the plan moves with them; schedules, tags and the link to Blender say them.

use drift_core::{Amount, Kind, OpeningId, WallId};

use crate::editor::{EditError, Editor};

/// What a height is of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum HeightAt {
    /// The walls without a height of their own.
    Drawing,
    Wall(WallId),
    Sill(OpeningId),
}

impl HeightAt {
    fn can_be(self, value: f64) -> bool {
        let a = Amount::from(value);
        match self {
            HeightAt::Drawing | HeightAt::Wall(_) => a.is_height(),
            HeightAt::Sill(_) => a.is_sill(),
        }
    }
}

impl std::fmt::Display for HeightAt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HeightAt::Drawing => write!(f, "The drawing's wall height"),
            HeightAt::Wall(id) => write!(f, "Wall {id}'s height"),
            HeightAt::Sill(id) => write!(f, "Opening {id}'s sill"),
        }
    }
}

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

    /// The heights and sills set by an expression, as they are, and the length each gives now.
    fn formula_heights(&self) -> Vec<(HeightAt, Amount, Result<f64, EditError>)> {
        let walls = (self.doc.walls()).map(|(id, w)| (HeightAt::Wall(id), w.height.as_ref()));
        let sills = (self.doc.openings()).map(|(id, o)| (HeightAt::Sill(id), o.sill.as_ref()));
        let linked: Vec<_> = std::iter::once((HeightAt::Drawing, self.doc.wall_height()))
            .chain(walls)
            .chain(sills)
            .filter_map(|(at, a)| Some((at, a.filter(|a| a.expr.is_some())?.clone())))
            .collect();
        if linked.is_empty() {
            return Vec::new();
        }
        let eval = drift_core::params::evaluate(&self.doc);
        let gives = |a: &Amount| {
            let e = a.expr.as_deref().unwrap_or_default();
            drift_core::params::evaluate_text(&self.doc, &eval, e, Kind::Length)
                .map(|e| e.value)
                .map_err(|e| EditError::Invalid(e.0))
        };
        (linked.into_iter())
            .map(|(at, a)| {
                let now = gives(&a);
                (at, a, now)
            })
            .collect()
    }

    /// Give `at` the height or sill `a`, which it can have.
    fn put_height(&mut self, at: HeightAt, a: Amount) {
        match at {
            HeightAt::Drawing => {
                let _ = self.doc.set_wall_height(Some(a));
            }
            HeightAt::Wall(id) => {
                if let Some(mut w) = self.doc.wall(id).cloned() {
                    w.height = Some(a);
                    let _ = self.doc.set_wall(id, w);
                }
            }
            HeightAt::Sill(id) => {
                if let Some(mut o) = self.doc.opening(id).cloned() {
                    o.sill = Some(a);
                    let _ = self.doc.set_opening(id, o);
                }
            }
        }
    }

    /// Re-evaluate the expressions of heights and sills (inside a transaction). One that gives
    /// a length it can't be stays as it was ([`Self::heights_held`]).
    pub(crate) fn apply_heights(&mut self) -> Result<(), EditError> {
        for (at, was, gives) in self.formula_heights() {
            let value = gives.map_err(|e| EditError::Invalid(format!("{at}: {e}")))?;
            if at.can_be(value) && value != was.value {
                self.put_height(at, Amount { value, ..was });
            }
        }
        Ok(())
    }

    /// The heights and sills whose expression gives a length they can't be, and that length:
    /// nothing in the plan shows that they stayed as they were.
    pub(crate) fn heights_held(&self) -> Vec<(HeightAt, f64)> {
        (self.formula_heights().into_iter())
            .filter_map(|(at, _, gives)| Some((at, gives.ok().filter(|v| !at.can_be(*v))?)))
            .collect()
    }

    /// Say which of [`Self::heights_held`] an edit left behind, but for those it was so with
    /// `before`.
    pub(crate) fn say_heights_held(&mut self, before: &[(HeightAt, f64)]) {
        const NAMED: usize = 3;
        let held = self.heights_held();
        let new: Vec<_> = held.iter().filter(|h| !before.contains(h)).collect();
        if new.is_empty() {
            return;
        }
        let units = self.doc.units();
        let mut which: Vec<String> = (new.iter().take(NAMED))
            .map(|(at, v)| format!("{at} ({})", units.format_readout(*v)))
            .collect();
        if new.len() > NAMED {
            which.push(format!("{} more", new.len() - NAMED));
        }
        let said = format!(
            "Left as it was, where a formula gives a size that can't be: {}",
            which.join(", ")
        );
        let said = match self.out.info.take() {
            Some(info) => format!("{info} · {said}"),
            None => said,
        };
        self.out.inform(said);
    }

    /// Unlink the heights and sills whose expression gives no length any more, keeping what they
    /// are (inside a transaction): a build from before there were any renames or deletes a
    /// variable without them, and every change of a variable would be refused for it since. What
    /// to say of it, if there were any.
    pub(crate) fn unlink_lost_heights(&mut self) -> Option<String> {
        let mut lost = Vec::new();
        for (at, was, gives) in self.formula_heights() {
            if gives.is_err() {
                lost.push(format!("{at} `{}`", was.expr.unwrap_or_default()));
                self.put_height(at, was.value.into());
            }
        }
        (!lost.is_empty()).then(|| {
            format!(
                "Kept the sizes and unlinked formulas that this drawing's variables don't give \
                 any more: {}",
                lost.join(", ")
            )
        })
    }
}
