//! Arrays in the editor (#874): keeping them made as the drawing changes
//! ([`Editor::follow_arrays`], run by every commit and drag step after the offsets), whose
//! copy an entity or a block copy is, picking an array by any of its copies, and the array
//! commands (making one, its layout, Detach).
//!
//! The geometry is `drift_geom::arrays`; the record is `drift_core::Array`. It follows the
//! protocol walls and offsets do (`docs/editor-split-design.md` §6).

use std::collections::{BTreeSet, HashSet};

use drift_core::{
    Array, ArrayBase, ArrayId, ArrayLayout, ArrayMade, DVec2, Document, EntityId, InstanceId, Kind,
    Sizing, Steps,
};

use crate::editor::{EditError, Editor};

/// Why something can't be done to an array's copies.
pub(crate) const FOLLOWS: &str =
    "An array's copies follow their source: edit the source, or Detach the array";

/// What the pointer sets of an array on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasSet {
    /// The spacing (and the direction): the first copy's base point lands on the pointer.
    Spacing,
    /// The whole length (and the direction): the last copy's does.
    Length,
    /// A ring's center.
    Center,
}

/// An array being set out on the canvas (the Array tool, [`crate::tools`]).
#[derive(Clone, Debug)]
pub struct OnCanvas {
    pub array: Array,
    /// The array it is, or none for one not made yet.
    pub id: Option<ArrayId>,
    /// Texts and notes copied with a plain array.
    pub riders: crate::picks::Riders,
    pub set: CanvasSet,
    /// A handle is being dragged: letting go sets it.
    pub dragged: bool,
    /// Set, for the panel that began it to make (one already made is changed by the tool).
    pub done: bool,
}

impl Editor {
    /// The array an entity is a copy's curve (or point) of.
    pub fn array_of(&self, id: EntityId) -> Option<ArrayId> {
        if !self.doc.has_arrays() {
            return None;
        }
        self.wall_owners().array(id)
    }

    /// The array a block copy was made by.
    pub fn array_of_copy(&self, id: InstanceId) -> Option<ArrayId> {
        if !self.doc.has_arrays() {
            return None;
        }
        self.wall_owners().blocks.get(&id).copied()
    }

    /// The array `id` is in the source of.
    pub fn array_from(&self, id: EntityId) -> Option<ArrayId> {
        self.doc
            .arrays()
            .find(|(_, a)| a.source.contains(&id))
            .map(|(id, _)| id)
    }

    /// The curves picking an array selects: every copy's.
    pub fn array_pick_set(&self, id: ArrayId) -> BTreeSet<EntityId> {
        self.doc
            .array(id)
            .map(|a| a.made.curves.values().copied().collect())
            .unwrap_or_default()
    }

    /// The arrays picked by their copies: those all of whose curves and block copies are
    /// picked.
    pub fn selected_arrays(&self) -> BTreeSet<ArrayId> {
        self.doc
            .arrays()
            .filter(|(_, a)| {
                !a.made.is_empty()
                    && a.made.curves.values().all(|c| self.selection.contains(c))
                    && (a.made.blocks.values()).all(|i| self.selected_instances.contains(i))
            })
            .map(|(id, _)| id)
            .collect()
    }

    /// The arrays whose whole source is picked.
    pub fn arrays_by_source(&self) -> BTreeSet<ArrayId> {
        self.doc
            .arrays()
            .filter(|(_, a)| {
                a.source.iter().all(|c| self.selection.contains(c))
                    && a.blocks.iter().all(|i| self.selected_instances.contains(i))
            })
            .map(|(id, _)| id)
            .collect()
    }

    /// Widen the picks to whole arrays: one with any copy picked has them all picked.
    pub fn expand_arrays(&mut self) {
        if !self.doc.has_arrays() {
            return;
        }
        let owners = self.wall_owners();
        let picked: BTreeSet<ArrayId> = self
            .selection
            .iter()
            .filter_map(|id| owners.array(*id))
            .chain(
                self.selected_instances
                    .iter()
                    .filter_map(|i| owners.blocks.get(i).copied()),
            )
            .collect();
        for a in picked.iter().filter_map(|id| self.doc.array(*id)) {
            self.selection.extend(a.made.curves.values());
            self.selected_instances.extend(a.made.blocks.values());
        }
    }

    /// Let go of every copy of an array.
    pub(crate) fn unpick_array(&mut self, id: ArrayId) {
        if let Some(a) = self.doc.array(id) {
            let made = &a.made;
            for c in made.curves.values() {
                self.selection.remove(c);
            }
            for i in made.blocks.values() {
                self.selected_instances.remove(i);
            }
        }
    }

    // ----- Keeping arrays made -----------------------------------------------------------

    /// Make again the arrays the open transaction touched: their records, their source, or
    /// their copies. Run after the offsets (a source may hold an offset's pieces). Nothing to
    /// do, and nothing paid, on a drawing without arrays. Whether any was looked at (so
    /// driven dimensions on them want measuring again).
    pub(crate) fn follow_arrays(&mut self) -> bool {
        if !self.doc.has_arrays() || !self.doc.in_transaction() {
            return false;
        }
        self.doc.settle_arrays();
        let touched: HashSet<EntityId> = self
            .doc
            .entities_touched_in_transaction()
            .into_iter()
            .collect();
        let records: HashSet<ArrayId> = self
            .doc
            .arrays_touched_in_transaction()
            .into_iter()
            .collect();
        let others = self.doc.any_copy_or_fill_touched_in_transaction();
        let hit = |id: &EntityId| {
            touched.contains(id)
                || self
                    .doc
                    .get(*id)
                    .is_some_and(|e| e.kind.points().any(|p| touched.contains(&p)))
        };
        let mut which = BTreeSet::new();
        for (id, a) in self.doc.arrays() {
            // (A block copy's size, for a clear gap, changes with its block.)
            let sized =
                !a.blocks.is_empty() && matches!(a.layout, ArrayLayout::Linear { clear: true, .. });
            if others
                || sized
                || records.contains(&id)
                || a.source.iter().any(hit)
                || a.made.entities().any(|e| touched.contains(&e))
            {
                which.insert(id);
            }
        }
        if which.is_empty() {
            return false;
        }
        // (Moved or changed by themselves, copies go back where their source puts them.)
        let own: BTreeSet<ArrayId> = which
            .iter()
            .copied()
            .filter(|id| {
                !records.contains(id)
                    && self.doc.array(*id).is_some_and(|a| {
                        !a.source.iter().any(hit)
                            && !(a.blocks.iter()).any(|i| self.doc.instance_touched(*i))
                    })
            })
            .collect();
        for &id in &which {
            self.adopt_pieces(id, &touched);
            self.carry_array(id);
        }
        if drift_geom::arrays::regenerate_some(&mut self.doc, &own).rebuilt > 0 {
            self.out.notice.get_or_insert_with(|| FOLLOWS.into());
        }
        let report = drift_geom::arrays::regenerate_some(&mut self.doc, &which);
        if self.out.notice.is_none()
            && let Some(n) = report.notices.first()
        {
            self.out.notice = Some(n.clone());
        }
        true
    }

    /// An edit that cut or rounded curves of an array's source gives it the curves that took
    /// their place: those made in the open transaction that join what is left of them (a
    /// fillet's arc, a split line's other half). A curve merely drawn from the source isn't
    /// one. An offset in the source gives all its pieces.
    fn adopt_pieces(&mut self, id: ArrayId, touched: &HashSet<EntityId>) {
        let Some(a) = self.doc.array(id) else {
            return;
        };
        let owners = self.wall_owners();
        let mut source = a.source.clone();
        let mut offsets: BTreeSet<_> = source.iter().filter_map(|c| owners.offset(*c)).collect();
        offsets.extend(
            self.doc
                .offsets_touched_in_transaction()
                .into_iter()
                .filter(|x| {
                    self.doc
                        .offset_before_transaction(*x)
                        .is_some_and(|o| o.made.curves.values().any(|c| source.contains(c)))
                }),
        );
        for x in offsets {
            for c in self.offset_curves(x) {
                if !source.contains(&c) {
                    source.push(c);
                }
            }
        }
        // The ends of the curves that were cut: as they were, and as they are now.
        let mut ends: HashSet<EntityId> = HashSet::new();
        for c in a.source.iter().filter(|c| touched.contains(c)) {
            let was = self.doc.entity_before_transaction(*c);
            let now = self.doc.get(*c).copied();
            let (Some(was), true) = (was, was.map(|e| e.kind) != now.map(|e| e.kind)) else {
                continue;
            };
            ends.extend(was.kind.points());
            ends.extend(now.iter().flat_map(|e| e.kind.points()));
        }
        if !ends.is_empty() {
            let mut fresh: Vec<EntityId> = self
                .doc
                .created_in_transaction()
                .into_iter()
                .filter(|c| !source.contains(c) && !self.is_made(*c))
                .filter(|c| self.doc.get(*c).is_some_and(|e| !e.kind.is_point()))
                .collect();
            while let Some(at) = fresh.iter().position(|c| {
                self.doc
                    .get(*c)
                    .is_some_and(|e| e.kind.points().any(|p| ends.contains(&p)))
            }) {
                let c = fresh.swap_remove(at);
                ends.extend(self.doc.get(c).iter().flat_map(|e| e.kind.points()));
                source.push(c);
            }
        }
        if source != a.source {
            let a = Array {
                source,
                ..a.clone()
            };
            let _ = self.doc.set_array(id, a);
        }
    }

    /// An array moved or turned whole (its copies picked with its source) takes its row's
    /// direction, or its center, along. Worked out from the record as the transaction found
    /// it, so it can run after every step of a drag.
    fn carry_array(&mut self, id: ArrayId) {
        let Some(was) = self.doc.array_before_transaction(id) else {
            return;
        };
        let picked = was.made.curves.values().any(|c| self.selection.contains(c))
            || (was.made.blocks.values()).any(|i| self.selected_instances.contains(i));
        let motion = if !picked {
            None
        } else if was.source.is_empty() {
            was.blocks
                .first()
                .and_then(|i| self.doc.instance_motion_in_transaction(*i))
        } else {
            self.outline_motion(&was.source)
        };
        let Some((pivot, turn, shift)) = motion else {
            return;
        };
        let Some(mut a) = self.doc.array(id).cloned() else {
            return;
        };
        let degrees = turn.to_degrees();
        let set = |a: &mut drift_core::Amount, was: &drift_core::Amount, to: f64| {
            // (A value the move left alone keeps its expression.)
            *a = if (to - was.value).abs() <= 1e-9 * was.value.abs().max(1.0) {
                was.clone()
            } else {
                to.into()
            };
        };
        match (&mut a.layout, &was.layout) {
            (
                ArrayLayout::Linear { direction, .. },
                ArrayLayout::Linear {
                    direction: from, ..
                },
            ) => {
                let to = ((from.value + degrees) * 1e9).round() / 1e9;
                set(
                    direction,
                    from,
                    if degrees == 0.0 { from.value } else { to },
                );
            }
            (ArrayLayout::Circular { center, .. }, ArrayLayout::Circular { center: from, .. }) => {
                let c = DVec2::new(from[0].value, from[1].value);
                let to = pivot + drift_core::blocks::exact_rotor(degrees).rotate(c - pivot) + shift;
                set(&mut center[0], &from[0], to.x);
                set(&mut center[1], &from[1], to.y);
            }
            _ => return,
        }
        let _ = self.doc.set_array(id, a);
    }

    /// On opening a file: every array made again, so what an older build edited outside it is
    /// put back. How many curves, points and block copies had to be changed, made or removed.
    pub(crate) fn repair_arrays(&mut self) -> usize {
        if !self.doc.has_arrays() {
            return 0;
        }
        let r = drift_geom::arrays::regenerate(&mut self.doc);
        r.rebuilt + r.created + r.deleted
    }

    /// Re-evaluate the expressions arrays are set by (inside a transaction, before a solve).
    /// One that leaves an array nothing to be made of is refused.
    pub(crate) fn apply_array_amounts(&mut self) -> Result<(), EditError> {
        if !self.doc.has_arrays() {
            return Ok(());
        }
        let arrays: Vec<(ArrayId, Array)> = self
            .doc
            .arrays()
            .filter(|(_, a)| a.layout.amounts().iter().any(|v| v.expr.is_some()))
            .map(|(id, a)| (id, a.clone()))
            .collect();
        if arrays.is_empty() {
            return Ok(());
        }
        let eval = drift_core::params::evaluate(&self.doc);
        for (id, mut a) in arrays {
            let mut changed = false;
            for (v, kind) in a.layout.amounts_mut() {
                let Some(e) = v.expr.as_deref() else {
                    continue;
                };
                let to = drift_core::params::evaluate_text(&self.doc, &eval, e, kind)
                    .map_err(|e| EditError::Invalid(format!("Array {id}: {}", e.0)))?
                    .value;
                changed |= to != v.value;
                v.value = to;
            }
            if changed {
                drift_geom::arrays::steps(&self.doc, &a)
                    .map_err(|e| EditError::Invalid(format!("Array {id}: {e}")))?;
                let _ = self.doc.set_array(id, a);
            }
        }
        Ok(())
    }

    // ----- Commands ----------------------------------------------------------------------

    /// Why these picks can't make an array that follows them (they are copied as plain
    /// geometry instead), if they can't.
    pub fn no_live_array(
        &self,
        ids: &[EntityId],
        copies: &[InstanceId],
        riders: &crate::picks::Riders,
    ) -> Option<&'static str> {
        let owners = self.wall_owners();
        if self.block_edit.is_some() {
            Some("inside a block")
        } else if !riders.is_empty() {
            Some("with text or notes in them")
        } else if ids.iter().any(|c| self.build_at(*c).is_some()) {
            Some("of walls")
        } else if ids.iter().any(|c| owners.array(*c).is_some())
            || copies.iter().any(|i| owners.blocks.contains_key(i))
        {
            Some("of another array's copies")
        } else {
            None
        }
    }

    /// An array of the curves `ids` and block copies `copies`, unmade: to preview, or to
    /// make with [`make_array`](Self::make_array).
    pub fn array_draft(
        &self,
        ids: &[EntityId],
        copies: &[InstanceId],
        layout: ArrayLayout,
        base: ArrayBase,
    ) -> Array {
        Array {
            source: ids
                .iter()
                .copied()
                .filter(|c| self.doc.get(*c).is_some_and(|e| !e.kind.is_point()))
                .collect(),
            blocks: copies.to_vec(),
            layout,
            base,
            skip: BTreeSet::new(),
            made: ArrayMade::default(),
        }
    }

    /// Make an array that follows its source, as one undo step. Its copies are picked after,
    /// so its settings are at hand.
    pub fn make_array(&mut self, a: Array) -> Result<ArrayId, EditError> {
        check(&self.doc, &a)?;
        let label = label(&a.layout);
        self.doc.begin();
        let id = match self.doc.add_array(a) {
            Ok(id) => id,
            Err(e) => {
                self.doc.rollback();
                self.sync();
                return Err(EditError::Invalid(e.to_string()));
            }
        };
        if !self.commit(label) {
            return Err(EditError::Invalid(
                self.out.notice.take().unwrap_or_default(),
            ));
        }
        self.selection = self.array_pick_set(id);
        self.selected_instances = self
            .doc
            .array(id)
            .map(|a| a.made.blocks.values().copied().collect())
            .unwrap_or_default();
        self.selected_fills.clear();
        self.selected_region = None;
        Ok(id)
    }

    /// Change an array (its layout, its base, the places left empty), one undo step. False if
    /// nothing changed; an error, and nothing changed, if it can't be made so.
    pub fn edit_array(
        &mut self,
        id: ArrayId,
        label: &str,
        f: impl FnOnce(&mut Array),
    ) -> Result<bool, EditError> {
        let Some(mut a) = self.doc.array(id).cloned() else {
            return Ok(false);
        };
        f(&mut a);
        if self.doc.array(id) == Some(&a) {
            return Ok(false);
        }
        check(&self.doc, &a)?;
        let picked = self.selected_arrays().contains(&id);
        self.doc.begin();
        let _ = self.doc.set_array(id, a);
        let ok = self.commit(label);
        if ok && picked {
            self.pick_array(id);
        }
        Ok(ok)
    }

    /// Add an array's copies (as they are now) to the picks.
    fn pick_array(&mut self, id: ArrayId) {
        if let Some(a) = self.doc.array(id) {
            self.selection.extend(a.made.curves.values());
            self.selected_instances.extend(a.made.blocks.values());
        }
    }

    /// A number an array is set by, from typed text: a plain value, or an expression of
    /// variables, which is kept and worked out again when they change.
    pub fn array_amount(&self, text: &str, kind: Kind) -> Result<drift_core::Amount, EditError> {
        let e = self.evaluate_text(text, kind)?;
        Ok(drift_core::Amount {
            value: e.value,
            expr: (!e.references.is_empty()).then_some(e.text),
        })
    }

    /// An array's layout worked out: how many places, and the step between them.
    pub fn array_steps(&self, a: &Array) -> Result<Steps, String> {
        drift_geom::arrays::steps(&self.doc, a)
    }

    // ----- On the canvas -----------------------------------------------------------------

    /// Where an array's base point is.
    pub fn array_base(&self, a: &Array) -> Option<DVec2> {
        drift_geom::arrays::base_point(&self.doc, a)
    }

    /// The base of `a` that is at `at`.
    pub fn array_base_at(&self, a: &Array, at: DVec2) -> ArrayBase {
        drift_geom::arrays::base_at(&self.doc, a, at)
    }

    /// `a`'s layout with the pointer at `to`: what `set` says goes there. `typed` is the
    /// spacing (the gap, for clear gaps) or the length instead of the pointer's, which then
    /// gives only the direction. A count worked out from a length stays worked out.
    pub fn array_layout_to(
        &self,
        a: &Array,
        set: CanvasSet,
        to: DVec2,
        typed: Option<f64>,
    ) -> ArrayLayout {
        let mut layout = a.layout.clone();
        let count = self.array_steps(a).map_or(2, |s| s.count);
        let gaps = f64::from(count.max(2) - 1);
        match &mut layout {
            ArrayLayout::Circular { center, .. } => *center = [to.x.into(), to.y.into()],
            ArrayLayout::Linear {
                direction,
                sizing,
                clear,
            } => {
                let way = self.array_base(a).map_or(DVec2::ZERO, |base| to - base);
                let far = way.length() > drift_core::tolerance::NONE;
                if !far && typed.is_none() {
                    return layout;
                }
                if far {
                    let degrees = (way.to_angle().to_degrees() * 1e9).round() / 1e9;
                    if direction.value != degrees {
                        *direction = degrees.into();
                    }
                }
                let along = drift_core::blocks::exact_rotor(direction.value);
                let own = if *clear {
                    drift_geom::arrays::source_extent(&self.doc, a, along)
                } else {
                    0.0
                };
                let reach = match (typed, set) {
                    (Some(v), CanvasSet::Spacing) if !matches!(sizing, Sizing::Fill { .. }) => {
                        v + own
                    }
                    (Some(v), _) => v,
                    (None, _) => way.length(),
                };
                match (sizing, set) {
                    (Sizing::Spacing { spacing, .. }, CanvasSet::Length) => {
                        *spacing = (reach / gaps - own).into();
                    }
                    (Sizing::Spacing { spacing, .. }, _) => *spacing = (reach - own).into(),
                    (Sizing::Length { length, .. }, CanvasSet::Spacing) => {
                        *length = (reach * gaps).into();
                    }
                    (Sizing::Length { length, .. } | Sizing::Fill { length, .. }, _) => {
                        *length = reach.into();
                    }
                }
            }
        }
        layout
    }

    /// The handles of the one array picked, by its copies or its source: where its first and
    /// last copies' base points are, or its center; and what dragging each sets.
    pub fn array_handles(&self) -> Option<(ArrayId, Vec<(DVec2, CanvasSet)>)> {
        if !self.doc.has_arrays() {
            return None;
        }
        let mut picked = self.selected_arrays();
        picked.extend(self.arrays_by_source());
        let (Some(id), true) = (picked.first().copied(), picked.len() == 1) else {
            return None;
        };
        let a = self.doc.array(id)?;
        let steps = self.array_steps(a).ok()?;
        let handles = match &a.layout {
            ArrayLayout::Circular { center: [x, y], .. } => {
                vec![(DVec2::new(x.value, y.value), CanvasSet::Center)]
            }
            ArrayLayout::Linear { .. } => {
                let base = self.array_base(a)?;
                let mut out = Vec::new();
                if steps.count > 1 {
                    out.push((steps.point(1, base), CanvasSet::Spacing));
                }
                if steps.count > 2 {
                    out.push((steps.point(steps.count - 1, base), CanvasSet::Length));
                }
                out
            }
        };
        Some((id, handles))
    }

    /// The array handle within `tolerance` of `at`.
    pub fn array_handle_at(&self, at: DVec2, tolerance: f64) -> Option<(ArrayId, CanvasSet)> {
        let (id, handles) = self.array_handles()?;
        handles
            .into_iter()
            .map(|(p, set)| (p.distance(at), set))
            .filter(|(d, _)| *d <= tolerance)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, set)| (id, set))
    }

    /// Begin setting out on the canvas an array already made.
    pub fn array_to_canvas(&mut self, id: ArrayId, set: CanvasSet, dragged: bool) {
        self.array_on_canvas = self.doc.array(id).map(|a| OnCanvas {
            array: a.clone(),
            id: Some(id),
            riders: Default::default(),
            set,
            dragged,
            done: false,
        });
    }

    /// Detach arrays: their copies become plain curves, fills and block copies, one undo
    /// step. The copies stay picked.
    pub fn detach_arrays(&mut self, arrays: &[ArrayId]) -> bool {
        let made: Vec<ArrayMade> = arrays
            .iter()
            .filter_map(|id| self.doc.array(*id).map(|a| a.made.clone()))
            .collect();
        if made.is_empty() {
            return false;
        }
        self.doc.begin();
        for id in arrays {
            self.doc.remove_array(*id);
        }
        let ok = self.commit("Detach array");
        if ok {
            self.selection = made
                .iter()
                .flat_map(|m| m.curves.values())
                .copied()
                .collect();
            self.selected_instances = made
                .iter()
                .flat_map(|m| m.blocks.values())
                .copied()
                .collect();
            self.selected_fills.clear();
            self.selected_region = None;
        }
        ok
    }
}

/// Whether an array can be made as it is set.
fn check(doc: &Document, a: &Array) -> Result<(), EditError> {
    if a.source.is_empty() && a.blocks.is_empty() {
        return Err(EditError::Invalid("select geometry to array first".into()));
    }
    drift_geom::arrays::steps(doc, a)
        .map(|_| ())
        .map_err(EditError::Invalid)
}

/// The undo step's name.
fn label(l: &ArrayLayout) -> &'static str {
    match l {
        ArrayLayout::Linear { .. } => "Linear array",
        ArrayLayout::Circular { .. } => "Circular array",
    }
}
