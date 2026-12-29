//! What an array was as another kind (#874): a row made a ring and a row again is the row it
//! was, with its numbers and their expressions, its ties and its dimensions; and so for rings
//! and arrays along a path. What is kept is the document's ([`drift_core::ArrayKinds`]), so it
//! is undone with the rest.

use std::collections::HashSet;

use drift_core::{
    Array, ArrayId, ArrayKind, ArrayKinds, ArrayLayout, ArrayWas, DVec2, EntityId, PropertyDim,
};

use crate::arrays::{ArrayMotion, MovingArray, carry, check};
use crate::editor::{EditError, Editor};

impl Editor {
    /// Array `id` as it last was a `kind`, for now: its expressions worked out, a ring's center
    /// gone along with a source moved since, and no path if any of it is gone or can't be gone
    /// along any more (one is to be picked). None if it hasn't been one, or can't be made so
    /// now.
    pub fn array_as(&self, id: ArrayId, kind: ArrayKind) -> Option<ArrayWas> {
        let a = self.doc.array(id)?;
        let mut was = self.doc.array_kinds(id)?.0.get(&kind)?.clone();
        self.bring_to(&mut was, drift_geom::arrays::source_box(&self.doc, a)?);
        let to = Array {
            layout: was.layout.clone(),
            ties: was.ties,
            ..a.clone()
        };
        let to = Array {
            layout: drift_geom::arrays::tied_layout(&self.doc, &to),
            ..to
        };
        let there = (to.layout.path().iter()).all(|c| self.doc.get(*c).is_some());
        if there && check(&self.doc, &to).is_ok() {
            return Some(was);
        }
        let ArrayLayout::Path { path, .. } = &mut was.layout else {
            return None;
        };
        path.clear();
        Some(was)
    }

    /// Make array `id` what it was as another kind ([`array_as`](Self::array_as)), one undo
    /// step. An error, and nothing changed, if it can't be made so.
    pub fn restore_array(&mut self, id: ArrayId, to: ArrayWas) -> Result<bool, EditError> {
        let Some(a) = self.doc.array(id).cloned() else {
            return Ok(false);
        };
        let changed = Array {
            layout: to.layout,
            ties: to.ties,
            ..a.clone()
        };
        self.change_array(id, "Array", &a, changed, &to.dims)
    }

    /// Array `id`, `was` until now, is about to be laid out as `to` in the open transaction: as
    /// another kind, what it was is kept.
    pub(crate) fn keep_array_kind(&mut self, id: ArrayId, was: &Array, to: &ArrayLayout) {
        let (from, now) = (was.layout.kind(), to.kind());
        if from == now {
            return;
        }
        let Some(source_box) = drift_geom::arrays::source_box(&self.doc, was) else {
            return;
        };
        let dims: Vec<PropertyDim> = (self.doc.property_dims())
            .filter(|(_, d)| d.target.array() == Some(id) && !to.has(d.target))
            .map(|(_, d)| *d)
            .collect();
        let mut kinds = self.doc.array_kinds(id).cloned().unwrap_or_default();
        kinds.0.remove(&now);
        let was = ArrayWas {
            layout: was.layout.clone(),
            ties: was.ties,
            dims,
            source_box,
        };
        kinds.0.insert(from, was);
        self.doc.set_array_kinds(id, kinds);
    }

    /// What array `was` was as other kinds, taken along by the `motion` it is moved whole by
    /// (see [`place_arrays`](Self::place_arrays)): `to` is where it takes a point, or None if
    /// it was held back.
    pub(crate) fn carry_array_kinds(
        &mut self,
        was: &MovingArray,
        motion: ArrayMotion,
        to: Option<&dyn Fn(DVec2) -> DVec2>,
    ) {
        // (A move is seen by where the source is: `bring_to`.)
        let still = match motion {
            ArrayMotion::Move(_) => return,
            ArrayMotion::Turn { degrees, .. } => degrees == 0.0,
            ArrayMotion::Scale { scale, .. } => scale == DVec2::ONE,
        };
        let (Some(kinds), Some(a)) = (&was.kinds, self.doc.array(was.id)) else {
            return;
        };
        let mut kinds: ArrayKinds = kinds.clone();
        if let Some(to) = to.filter(|_| !still)
            && let Some(now) = drift_geom::arrays::source_box(&self.doc, a)
        {
            let own = |along| drift_geom::arrays::source_extent(&self.doc, a, along);
            for k in kinds.0.values_mut() {
                self.bring_to(k, was.source_box);
                carry(&mut k.layout, motion, to, was.kinds_own, &own);
                k.source_box = now;
            }
        }
        self.doc.set_array_kinds(was.id, kinds);
    }

    /// The paths arrays went along as another kind, where the open transaction cut or rounded
    /// them, have what took its place, as those they go along now do. (With a part deleted they
    /// stay as they are: another is to be picked.)
    pub(crate) fn settle_kept_paths(&mut self, touched: &HashSet<EntityId>) {
        let cut: Vec<(ArrayId, ArrayLayout)> = (self.doc.arrays())
            .filter_map(|(id, a)| {
                let was = self.doc.array_kinds(id)?.0.get(&ArrayKind::Path)?;
                let path = was.layout.path();
                if !path.iter().any(|c| touched.contains(c)) {
                    return None;
                }
                let a = Array {
                    layout: was.layout.clone(),
                    ..a.clone()
                };
                let all = self.path_taken_over(&a, touched);
                if all.len() == path.len() {
                    return None;
                }
                Some((id, self.settled_path(&a, &all)?))
            })
            .collect();
        for (id, layout) in cut {
            let Some(mut kinds) = self.doc.array_kinds(id).cloned() else {
                continue;
            };
            if let Some(was) = kinds.0.get_mut(&ArrayKind::Path) {
                was.layout = layout;
            }
            self.doc.set_array_kinds(id, kinds);
        }
    }

    /// Bring what an array was up to date for its source in the box `now`: its expressions as
    /// they work out now (one that no longer does is the number it was), and a ring's center
    /// moved as the source was since.
    fn bring_to(&self, was: &mut ArrayWas, now: [DVec2; 2]) {
        let mut amounts = was.layout.amounts_mut();
        let mut reworked = vec![false; amounts.len()];
        if amounts.iter().any(|(v, _)| v.expr.is_some()) {
            let eval = drift_core::params::evaluate(&self.doc);
            for ((v, kind), new) in amounts.iter_mut().zip(&mut reworked) {
                let Some(e) = v.expr.as_deref() else {
                    continue;
                };
                match drift_core::params::evaluate_text(&self.doc, &eval, e, *kind) {
                    Ok(to) => {
                        *new = to.value != v.value;
                        v.value = to.value;
                    }
                    Err(_) => v.expr = None,
                }
            }
        }
        let by = moved(was.source_box, now);
        if let ArrayLayout::Circular { center, .. } = &mut was.layout {
            // (A coordinate that stays keeps its expression, and one whose expression has
            // changed is where that says. The center's are the first two numbers.)
            for ((v, by), new) in center.iter_mut().zip(by.to_array()).zip(reworked) {
                if by != 0.0 && !new {
                    *v = (v.value + by).into();
                }
            }
        }
        was.source_box = now;
    }
}

/// How far a source went whose box was `from` and is now `to`: the least any of its corners or
/// its middle did, so one stretched from a side, or turned in place, went nowhere.
fn moved(from: [DVec2; 2], to: [DVec2; 2]) -> DVec2 {
    let spots = |[min, max]: [DVec2; 2]| {
        let (left, right) = (DVec2::new(min.x, max.y), DVec2::new(max.x, min.y));
        [min, max, left, right, (min + max) * 0.5]
    };
    let near = 1e-9 * to[0].abs().max(to[1].abs()).max_element().max(1.0);
    let by = (spots(from).into_iter().zip(spots(to)))
        .map(|(from, to)| to - from)
        .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        .unwrap_or_default();
    DVec2::from_array(by.to_array().map(|v| if v.abs() <= near { 0.0 } else { v }))
}
