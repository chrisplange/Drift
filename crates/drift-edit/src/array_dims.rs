//! The dimensions of arrays (#874): what a row is sized by, its spacing or its length, drawn
//! beside it, or the angle of a ring; set by typing into it, as an offset's distance is. The
//! solver never sees them.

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

/// Whether anything the array copies is on a layer that shows.
fn is_shown(doc: &Document, a: &Array) -> bool {
    a.source.iter().any(|c| doc.is_visible(*c))
        || (a.blocks.iter()).any(|i| {
            doc.instance(*i)
                .is_some_and(|i| doc.layer(i.layer).is_none_or(|l| l.visible))
        })
}

/// A ring's angle drawn as a dimension: about its center, from the source's base point on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sweep {
    pub center: DVec2,
    /// Degrees from the x axis where it begins, and how far it goes (below 0: clockwise).
    pub from: f64,
    pub sweep: f64,
    /// The degrees it says.
    pub value: f64,
    /// How far out its extension lines begin, if its arc is off the source.
    pub start: Option<f64>,
    pub label: DVec2,
}

/// A ring as its dimension measures it.
struct Ring<'a> {
    count: u32,
    angle: &'a Amount,
    /// Round the full circle: what is measured is from each copy to the next.
    full: bool,
    center: DVec2,
    from: f64,
    sweep: f64,
    /// How near to the center the source comes, and how far out it is.
    reach: [f64; 2],
}

fn ring<'a>(doc: &Document, a: &'a Array) -> Option<Ring<'a>> {
    let steps = drift_geom::arrays::steps(doc, a).ok()?;
    let ArrayLayout::Circular { angle, .. } = &a.layout else {
        return None;
    };
    let Step::Turn { center, degrees } = steps.step else {
        return None;
    };
    if steps.count < 2 {
        return None;
    }
    let base = drift_geom::arrays::base_point(doc, a)?;
    let out = base - center;
    let full = a.layout.is_full_circle();
    let way = out.try_normalize().unwrap_or(DVec2::X);
    let far = reach(doc, a, center, way).1;
    let near = (out.length() - reach(doc, a, base, way).0).max(0.0);
    Some(Ring {
        count: steps.count,
        angle,
        full,
        center,
        from: way.to_angle().to_degrees(),
        sweep: if full { degrees } else { angle.value },
        reach: [near, far],
    })
}

/// A ring's dimension as drawn. None when the array is no ring, can't be made, or is hidden.
pub fn ring_dimension(doc: &Document, d: &PropertyDim) -> Option<Sweep> {
    let PropertyRef::ArrayAngle(array) = d.target else {
        return None;
    };
    let r = ring(doc, doc.array(array).filter(|a| is_shown(doc, a))?)?;
    let at = (r.from + r.sweep * d.along).to_radians();
    let [near, far] = r.reach;
    Some(Sweep {
        center: r.center,
        from: r.from,
        sweep: r.sweep,
        value: r.sweep.abs(),
        start: if d.out > far {
            Some(far)
        } else {
            (d.out < near).then_some(near)
        },
        label: r.center + DVec2::from_angle(at) * d.out,
    })
}

/// Where the label of an array's dimension is.
pub fn label_at(doc: &Document, d: &PropertyDim) -> Option<DVec2> {
    row_dimension(doc, d)
        .map(|g| g.label)
        .or_else(|| ring_dimension(doc, d).map(|s| s.label))
}

/// An array row's dimension as drawn: from the source's side `out` is on. None when the array
/// has no such row, can't be made, or is hidden.
pub fn row_dimension(doc: &Document, d: &PropertyDim) -> Option<Gap> {
    let PropertyRef::ArrayRow { array, across } = d.target else {
        return None;
    };
    let a = doc.array(array).filter(|a| is_shown(doc, a))?;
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
    /// What the dimension of an array shows: of a ring its angle, else one of its directions.
    fn array_target(&self, array: ArrayId, across: bool) -> PropertyRef {
        match self.doc.array(array).map(|a| &a.layout) {
            Some(ArrayLayout::Circular { .. }) if !across => PropertyRef::ArrayAngle(array),
            _ => PropertyRef::ArrayRow { array, across },
        }
    }

    /// Whether an array has a dimension to show: of its row or its ring, or with `across` of
    /// its second direction.
    pub fn array_has_dimension(&self, array: ArrayId, across: bool) -> bool {
        (self.doc.array(array)).is_some_and(|a| {
            row(&self.doc, a, across).is_some() || (!across && ring(&self.doc, a).is_some())
        })
    }

    /// The dimension of an array's row or ring, if it is shown.
    pub fn array_dimension(&self, array: ArrayId, across: bool) -> Option<PropertyDimId> {
        let target = self.array_target(array, across);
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
        let style = self.doc.draft_style();
        // (As far off as its text's size asks, however big the source is.)
        let off = 3.0 * style.text_height * style.scale;
        if let Some(r) = ring(&self.doc, a).filter(|_| !across) {
            return self.add_array_dimension(array, across, r.reach[1] + off);
        }
        let Some(r) = row(&self.doc, a, across) else {
            return false;
        };
        // On the side its other direction doesn't go: below a row, left of a grid's rows.
        let left = r.along.perp();
        let other = row(&self.doc, a, !across).map_or(left, |o| o.along);
        let side = if other.dot(left) > 0.0 { -1.0 } else { 1.0 };
        let (right, on) = reach(&self.doc, a, r.from, left);
        let edge = if side > 0.0 { on } else { right };
        self.add_array_dimension(array, across, side * (edge + off))
    }

    fn add_array_dimension(&mut self, array: ArrayId, across: bool, out: f64) -> bool {
        let target = self.array_target(array, across);
        self.doc.begin();
        let _ = self.doc.add_property_dim(PropertyDim {
            target,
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
        if let PropertyRef::ArrayAngle(array) = d.target {
            if let Some(r) = (self.doc.array(array)).and_then(|a| ring(&self.doc, a)) {
                let way = at - r.center;
                // (Past either end, at the end it is nearer to.)
                let turned = way.to_angle().to_degrees() - r.from;
                let past = (turned * r.sweep.signum()).rem_euclid(360.0);
                let long = r.sweep.abs();
                d.along = if past <= long {
                    past / long
                } else {
                    f64::from(u8::from(past - long < 360.0 - past))
                };
                d.out = way.length();
                self.doc.set_property_dim(q, d);
            }
            return;
        }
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
        if let Some(r) = ring(&self.doc, a).filter(|_| !across) {
            let linked = !r.full && r.angle.expr.is_some();
            return Some(if linked {
                r.angle.clone()
            } else {
                r.sweep.abs().into()
            });
        }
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
        if !across && (self.doc.array(array)).is_some_and(|a| ring(&self.doc, a).is_some()) {
            return self.set_ring_angle(array, text);
        }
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

    /// Set a ring's angle from typed text: the whole of it; or round the full circle, from
    /// each copy to the next, which sets how many there are.
    fn set_ring_angle(&mut self, array: ArrayId, text: &str) -> Result<(), EditError> {
        let mut to = self.array_amount(text, Kind::Angle)?;
        let Some(r) = (self.doc.array(array)).and_then(|a| ring(&self.doc, a)) else {
            return Ok(());
        };
        if r.full {
            // (As it is written is near enough: 51.43° is a seventh of the circle.)
            let count = (360.0 / to.value.abs()).round();
            let units = self.doc.units();
            let written = units.format_angle(to.value.abs());
            let comes_round = (2.0..=f64::from(drift_core::MOST_PLACES)).contains(&count)
                && units.format_angle(360.0 / count) == written;
            if !comes_round {
                return Err(EditError::Invalid(format!(
                    "copies {written} apart don't come round evenly"
                )));
            }
            if to.expr.is_some() {
                return Err(EditError::Invalid(
                    "round the full circle, give the count the expression instead".into(),
                ));
            }
            // (As many as there are: a count from an expression stays one.)
            if count == f64::from(r.count) {
                return Ok(());
            }
            return self
                .edit_array(array, "Array", |a| {
                    if let ArrayLayout::Circular { count: n, .. } = &mut a.layout {
                        *n = count.into();
                    }
                })
                .map(|_| ());
        }
        // (Clockwise is shown as it is wide, and stays clockwise.)
        if r.angle.expr.is_none() && r.angle.value < 0.0 {
            to.value = -to.value;
            to.expr = to.expr.map(|e| format!("-({e})"));
        }
        self.edit_array(array, "Array", |a| {
            if let ArrayLayout::Circular { angle, .. } = &mut a.layout {
                *angle = to;
            }
        })
        .map(|_| ())
    }
}
