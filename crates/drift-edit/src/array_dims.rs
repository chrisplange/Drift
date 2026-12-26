//! The dimension of an array's row (#874): what the row is sized by, its spacing or its
//! length, drawn beside it and set by typing into it, as an offset's distance is. The solver
//! never sees it.

use drift_core::{
    Amount, Array, ArrayId, ArrayLayout, DVec2, Document, Kind, PropertyDim, PropertyDimId,
    PropertyRef, Sizing, Step,
};

use crate::editor::{EditError, Editor};
use crate::offsets::Gap;

/// A row as its dimension measures it.
struct Row<'a> {
    /// What it is sized by, and whether that is its whole length.
    amount: &'a Amount,
    whole: bool,
    /// Its spacing is below 0: the row goes backwards. (A clear gap below 0 is an overlap.)
    backwards: bool,
    /// The way it goes, and from where to where the dimension is, through the base point.
    along: DVec2,
    from: DVec2,
    to: DVec2,
}

/// The source's extent along `way` from `base`: how far back and how far on.
fn reach(doc: &Document, a: &Array, base: DVec2, way: DVec2) -> (f64, f64) {
    let shapes = (a.source.iter().filter_map(|c| doc.shape(*c)))
        .chain((a.blocks.iter()).flat_map(|i| doc.instance_shown(*i).into_iter().map(|b| b.shape)));
    drift_geom::arrays::reach(shapes, base, way)
}

fn row<'a>(doc: &Document, a: &'a Array, second: bool) -> Option<Row<'a>> {
    let steps = drift_geom::arrays::steps(doc, a).ok()?;
    let base = drift_geom::arrays::base_point(doc, a)?;
    let ArrayLayout::Linear {
        sizing,
        clear,
        across,
        ..
    } = &a.layout
    else {
        return None;
    };
    let Step::Move(step) = steps.step else {
        return None;
    };
    let (sizing, clear, count, step) = match (second, across) {
        (false, _) => (sizing, *clear, steps.count, step),
        (true, Some(x)) => (&x.sizing, x.clear, steps.rows, steps.across),
        (true, None) => return None,
    };
    let along = step.try_normalize()?;
    let (amount, whole) = match sizing {
        Sizing::Spacing { spacing, .. } => (spacing, false),
        Sizing::Length { length, .. } | Sizing::Fill { length, .. } => (length, true),
    };
    let (from, to) = if whole {
        (base, base + step * f64::from(count.max(2) - 1))
    } else if clear {
        // From the source's far side to the next one's near side.
        let (back, on) = reach(doc, a, base, along);
        (base + along * on, base + step - along * back)
    } else {
        (base, base + step)
    };
    Some(Row {
        amount,
        whole,
        backwards: !whole && !clear && amount.value < 0.0,
        along,
        from,
        to,
    })
}

/// An array row's dimension as drawn: from the source's side `out` is on. None when the array
/// has no such row, can't be made, or is hidden.
pub fn row_dimension(doc: &Document, d: &PropertyDim) -> Option<Gap> {
    let PropertyRef::ArrayRow { array, across } = d.target else {
        return None;
    };
    let a = doc.array(array)?;
    let shown = a.source.iter().any(|c| doc.is_visible(*c))
        || (a.blocks.iter()).any(|i| {
            doc.instance(*i)
                .is_some_and(|i| doc.layer(i.layer).is_none_or(|l| l.visible))
        });
    if !shown {
        return None;
    }
    let r = row(doc, a, across)?;
    let left = r.along.perp();
    // (Its extension lines start at the source's side, not through it.)
    let (right, on) = reach(doc, a, r.from, left);
    let side = if d.out >= 0.0 { on } else { -right };
    let side = left
        * if d.out >= 0.0 {
            side.min(d.out)
        } else {
            side.max(d.out)
        };
    Some(Gap {
        from: r.from + side,
        to: r.to + side,
        value: if r.backwards {
            -r.amount.value
        } else {
            r.amount.value
        },
        label: r.from + (r.to - r.from) * d.along + left * d.out,
    })
}

impl Editor {
    /// The dimension of an array's row, if it is shown.
    pub fn array_dimension(&self, array: ArrayId, across: bool) -> Option<PropertyDimId> {
        let target = PropertyRef::ArrayRow { array, across };
        (self.doc.property_dims())
            .find(|(_, d)| d.target == target)
            .map(|(q, _)| q)
    }

    /// Show what an array's row is sized by as a dimension beside it, or take it away: one
    /// undo step. False if it is so already, or there is no such row.
    pub fn show_array_dimension(&mut self, array: ArrayId, across: bool, show: bool) -> bool {
        let now = self.array_dimension(array, across);
        if now.is_some() == show {
            return false;
        }
        if let Some(q) = now {
            self.doc.begin();
            self.doc.remove_property_dim(q);
            return self.commit("Hide array dimension");
        }
        let Some(a) = self.doc.array(array) else {
            return false;
        };
        let Some(r) = row(&self.doc, a, across) else {
            return false;
        };
        // On the side its other direction doesn't go: below a row, left of a grid's rows.
        let left = r.along.perp();
        let other = row(&self.doc, a, !across).map_or(left, |o| o.along);
        let side = if other.dot(left) > 0.0 { -1.0 } else { 1.0 };
        let (right, on) = reach(&self.doc, a, r.from, left);
        let edge = if side > 0.0 { on } else { right };
        // (As far off as its text's size asks, however big the source is.)
        let style = self.doc.draft_style();
        let out = side * (edge + 3.0 * style.text_height * style.scale);
        self.doc.begin();
        let _ = self.doc.add_property_dim(PropertyDim {
            target: PropertyRef::ArrayRow { array, across },
            seg: 0,
            along: 0.5,
            out,
        });
        self.commit("Show array dimension")
    }

    /// Put an array row's dimension's label at `at`, inside an open transaction: the line goes
    /// with it.
    pub fn place_array_dimension(&mut self, q: PropertyDimId, at: DVec2) {
        let Some(mut d) = self.doc.property_dim(q).copied() else {
            return;
        };
        let PropertyRef::ArrayRow { array, across } = d.target else {
            return;
        };
        let place = self.doc.array(array).and_then(|a| {
            let r = row(&self.doc, a, across)?;
            let long = r.from.distance(r.to);
            let way = at - r.from;
            let along = if long > 0.0 {
                way.dot((r.to - r.from) / long) / long
            } else {
                0.5
            };
            Some((along.clamp(-2.0, 3.0), way.dot(r.along.perp())))
        });
        if let Some((along, out)) = place {
            (d.along, d.out) = (along, out);
            self.doc.set_property_dim(q, d);
        }
    }

    /// What an array's row is sized by, as its dimension shows it and typing sets it: the
    /// expression, or the value.
    pub fn array_row_amount(&self, array: ArrayId, across: bool) -> Option<Amount> {
        let a = self.doc.array(array)?;
        let r = row(&self.doc, a, across)?;
        let mut amount = r.amount.clone();
        // (Backwards, it reads as long as it is.)
        if r.backwards && amount.expr.is_none() {
            amount.value = -amount.value;
        }
        Some(amount)
    }

    /// Whether an array's row is sized by its whole length, not a spacing.
    pub fn array_row_is_length(&self, array: ArrayId, across: bool) -> bool {
        (self.doc.array(array)).is_some_and(|a| row(&self.doc, a, across).is_some_and(|r| r.whole))
    }

    /// Set what an array's row is sized by from typed text, one undo step.
    pub fn set_array_row(
        &mut self,
        array: ArrayId,
        across: bool,
        text: &str,
    ) -> Result<(), EditError> {
        let mut to = self.array_amount(text, Kind::Length)?;
        // (A plain spacing backwards is shown as it is long, and stays backwards.)
        let backwards = (self.doc.array(array))
            .and_then(|a| row(&self.doc, a, across))
            .is_some_and(|r| r.backwards && r.amount.expr.is_none());
        if backwards {
            to.value = -to.value;
            to.expr = to.expr.map(|e| format!("-({e})"));
        }
        self.edit_array(array, "Array", |a| {
            let ArrayLayout::Linear {
                sizing, across: x, ..
            } = &mut a.layout
            else {
                return;
            };
            let sizing = match x {
                Some(x) if across => &mut x.sizing,
                None if across => return,
                _ => sizing,
            };
            match sizing {
                Sizing::Spacing { spacing, .. } => *spacing = to,
                Sizing::Length { length, .. } | Sizing::Fill { length, .. } => *length = to,
            }
        })
        .map(|_| ())
    }
}
