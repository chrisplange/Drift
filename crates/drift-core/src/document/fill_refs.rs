//! Centroids of fills that dimensions measure (#485).
//!
//! A fill's centroid is not an entity: it is where the middle of the area the fill covers
//! is, and the editor finds that area again after every edit. What a dimension measures
//! there is named by an [`EntityId`] all the same, as a block copy's geometry is (see
//! [`block_refs`](super::block_refs)). Those ids are kept here, apart from the drawing's
//! entities: [`Document::get`] and [`Document::point`] answer for them with a point, and
//! nothing that goes through the drawing's entities (drawing, picking, areas, exports,
//! counts, the solver) ever meets one.
//!
//! - An id stands for one fill's centroid. It is handed out when the Dimension tool first
//!   points there ([`Document::fill_centroid_ref`]), always the same one for the same fill,
//!   and never reused. One that nothing measures means nothing: it isn't saved and isn't part
//!   of what the drawing is equal to, so handing one out is no edit.
//! - Where it is comes from the editor, which finds the fill's area once an edit is done
//!   ([`Document::set_fill_centroid`]). That is a change undo and redo restore, since the
//!   drawing can't work it out again by itself.
//! - Only dimensions may be on one, and they are always driven: they never constrain.
//! - A dimension on the centroid of a fill that goes goes in the same step.

use super::*;

#[derive(Clone, Debug)]
struct Held {
    fill: FillId,
    /// Where the centroid was last found; `None` before it ever was.
    at: Option<DVec2>,
    /// What it is now: a point on the fill's layer; `None` while the fill isn't there.
    now: Option<Entity>,
}

/// The ids handed out for fills' centroids.
#[derive(Clone, Debug, Default)]
pub(super) struct FillRefs {
    by_id: BTreeMap<EntityId, Held>,
    /// The ids standing for each fill's centroid, the one handed out first (a file read can
    /// bring another).
    ids: BTreeMap<FillId, Vec<EntityId>>,
}

impl FillRefs {
    pub(super) fn get(&self, id: EntityId) -> Option<&Entity> {
        self.by_id.get(&id)?.now.as_ref()
    }

    pub(super) fn at(&self, id: EntityId) -> Option<DVec2> {
        self.by_id.get(&id)?.at
    }
}

impl Document {
    /// Whether `id` stands for a fill's centroid.
    pub fn is_fill_ref(&self, id: EntityId) -> bool {
        self.fill_refs.by_id.contains_key(&id)
    }

    /// Which fill's centroid `id` stands for.
    pub fn fill_ref_of(&self, id: EntityId) -> Option<FillId> {
        Some(self.fill_refs.by_id.get(&id)?.fill)
    }

    /// The id standing for fill `fill`'s centroid, if one was handed out.
    pub fn fill_centroid_id(&self, fill: FillId) -> Option<EntityId> {
        self.fill_refs.ids.get(&fill)?.first().copied()
    }

    /// Every id standing for fill `fill`'s centroid.
    fn fill_centroid_ids(&self, fill: FillId) -> Vec<EntityId> {
        self.fill_refs.ids.get(&fill).cloned().unwrap_or_default()
    }

    /// Whether a constraint is on a fill's centroid: a dimension that only measures.
    pub fn on_fill_centroid(&self, c: &Constraint) -> bool {
        !self.fill_refs.by_id.is_empty() && c.entities().any(|e| self.is_fill_ref(e))
    }

    /// Whether dimension `id` is on a fill's centroid.
    pub fn measures_fill_centroid(&self, id: ConstraintId) -> bool {
        self.constraints
            .get(&id)
            .is_some_and(|c| self.on_fill_centroid(c))
    }

    /// Whether `id` stands for something that is only ever measured: a block copy's
    /// geometry or a fill's centroid.
    pub fn is_reference(&self, id: EntityId) -> bool {
        self.is_block_ref(id) || self.is_fill_ref(id)
    }

    /// Whether a constraint is on something that is only ever measured (see
    /// [`is_reference`](Self::is_reference)).
    pub fn on_reference(&self, c: &Constraint) -> bool {
        self.on_block_copy(c) || self.on_fill_centroid(c)
    }

    /// Whether dimension `id` is on something that is only ever measured.
    pub fn measures_reference(&self, id: ConstraintId) -> bool {
        self.constraints
            .get(&id)
            .is_some_and(|c| self.on_reference(c))
    }

    /// The id standing for fill `fill`'s centroid, handed out now if nothing has asked for
    /// it before, where the editor finds it now (`at`). Not an edit. `None` if there is no
    /// such fill.
    ///
    /// One handed out before moves to `at`: undo and redo only put back where it was in the
    /// steps that moved it, so one that nothing measured may be left where it was found last.
    /// In an open step that is a change undo restores.
    pub fn fill_centroid_ref(&mut self, fill: FillId, at: DVec2) -> Option<EntityId> {
        self.fills.get(&fill)?;
        if let Some(id) = self.fill_centroid_id(fill) {
            if self.fill_refs.at(id) != Some(at) {
                if self.journal.is_some() {
                    self.record_touch(Key::FillPoint(id));
                }
                self.put_fill_centroid(id, Some(at));
            }
            return Some(id);
        }
        let id = EntityId(self.next_id);
        self.next_id += 1;
        self.hold_fill_ref(id, fill, Some(at));
        Some(id)
    }

    /// Have `id` stand for fill `fill`'s centroid, found last at `at` (loading a file).
    /// False if it is already something else.
    pub fn insert_fill_ref(&mut self, id: EntityId, fill: FillId, at: DVec2) -> bool {
        if self.entities.contains_key(&id) || self.is_reference(id) {
            return false;
        }
        self.next_id = self.next_id.max(id.0.saturating_add(1));
        self.hold_fill_ref(id, fill, Some(at));
        true
    }

    fn hold_fill_ref(&mut self, id: EntityId, fill: FillId, at: Option<DVec2>) {
        let refs = &mut *self.fill_refs;
        if let Some(was) = refs.by_id.insert(
            id,
            Held {
                fill,
                at,
                now: None,
            },
        ) && let Some(ids) = refs.ids.get_mut(&was.fill)
        {
            ids.retain(|i| *i != id);
        }
        refs.ids.entry(fill).or_default().push(id);
        self.place_fill_ref(id);
    }

    /// The fills whose centroids something may measure, with the ids standing for them.
    pub fn fill_refs(&self) -> Vec<(FillId, EntityId)> {
        self.fill_refs
            .ids
            .iter()
            .flat_map(|(f, ids)| ids.iter().map(|id| (*f, *id)))
            .collect()
    }

    /// Fill `fill`'s centroid is now at `at` (the editor found its area again): an edit, so
    /// that undo puts it back. Nothing happens if no id stands for it.
    pub fn set_fill_centroid(&mut self, fill: FillId, at: DVec2) {
        for id in self.fill_centroid_ids(fill) {
            if self.fill_refs.at(id) != Some(at) {
                self.record_touch(Key::FillPoint(id));
                self.put_fill_centroid(id, Some(at));
            }
        }
    }

    /// Where `id` is (undo, redo and restoring a whole sketch).
    pub(super) fn put_fill_centroid(&mut self, id: EntityId, at: Option<DVec2>) {
        if let Some(h) = self.fill_refs.by_id.get_mut(&id) {
            h.at = at;
            self.place_fill_ref(id);
        }
    }

    /// Work out again what `id` is now, from its fill and where it was last found.
    fn place_fill_ref(&mut self, id: EntityId) {
        let Some(h) = self.fill_refs.by_id.get(&id) else {
            return;
        };
        let now = match (h.at, self.fills.get(&h.fill)) {
            (Some(at), Some(f)) => Some(Entity {
                layer: f.layer,
                ..Entity::new(EntityKind::Point(at))
            }),
            _ => None,
        };
        if h.now != now
            && let Some(h) = self.fill_refs.by_id.get_mut(&id)
        {
            h.now = now;
        }
    }

    /// Fill `fill` changed or went: its centroid follows its layer, or is gone with it.
    pub(super) fn follow_fill(&mut self, fill: FillId) {
        if self.fill_refs.ids.is_empty() {
            return;
        }
        for id in self.fill_centroid_ids(fill) {
            self.place_fill_ref(id);
        }
    }

    /// The ids something measures, each with its fill and where its centroid is: what a
    /// file holds.
    pub fn fill_refs_in_use(&self) -> Vec<(EntityId, FillId, DVec2)> {
        if self.fill_refs.by_id.is_empty() {
            return Vec::new();
        }
        let sheets = self
            .sheets
            .values()
            .flat_map(|s| s.annotations.values())
            .flat_map(|a| a.entities());
        let used: BTreeSet<EntityId> = self
            .constraints
            .values()
            .chain(self.measurements.values())
            .flat_map(|c| c.entities())
            .chain(sheets)
            .filter(|e| self.is_fill_ref(*e))
            .collect();
        used.into_iter()
            .filter_map(|e| {
                let h = self.fill_refs.by_id.get(&e)?;
                Some((e, h.fill, h.at?))
            })
            .collect()
    }

    /// Take in what `other`'s ids stand for and where (its dimensions become this
    /// drawing's).
    pub(super) fn adopt_fill_refs(&mut self, other: &Document) {
        for (id, fill, at) in other.fill_refs_in_use() {
            if self.fill_ref_of(id) != Some(fill) {
                self.hold_fill_ref(id, fill, None);
            }
            if self.fill_refs.at(id) != Some(at) {
                self.record_touch(Key::FillPoint(id));
                self.put_fill_centroid(id, Some(at));
            }
        }
    }

    /// Remove every dimension on fill `fill`'s centroid, on sheets too: the fill is going.
    pub(super) fn remove_fill_dimensions(&mut self, fill: FillId) {
        let on = self.fill_centroid_ids(fill);
        if on.is_empty() {
            return;
        }
        let dims: Vec<ConstraintId> = self
            .constraints
            .iter()
            .filter(|(_, c)| c.entities().any(|e| on.contains(&e)))
            .map(|(id, _)| *id)
            .collect();
        let measured: Vec<MeasurementId> = self
            .measurements
            .iter()
            .filter(|(_, c)| c.entities().any(|e| on.contains(&e)))
            .map(|(id, _)| *id)
            .collect();
        let sheets: Vec<(SheetId, SheetAnnotationId)> = self
            .sheets
            .iter()
            .flat_map(|(s, sheet)| sheet.annotations.iter().map(move |(a, x)| (*s, *a, x)))
            .filter(|(.., x)| x.entities().iter().any(|e| on.contains(e)))
            .map(|(s, a, _)| (s, a))
            .collect();
        for id in dims {
            self.remove_constraint(id);
        }
        for id in measured {
            self.remove_measurement(id);
        }
        for (s, a) in sheets {
            self.remove_sheet_annotation(s, a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, FillKind, Sheet, SheetAnnotation, View, Viewport};

    /// A 40 by 20 plate filled, a point at (80, 10), and the id of the fill's centroid.
    fn plate() -> (Document, FillId, EntityId, EntityId) {
        let mut doc = Document::new();
        let p: Vec<EntityId> = [(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)]
            .into_iter()
            .map(|(x, y)| doc.add_point(DVec2::new(x, y)))
            .collect();
        let sides: Vec<EntityId> = (0..4)
            .map(|i| doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        let lone = doc.add_point(DVec2::new(80.0, 10.0));
        let fill = doc.add_fill(Fill::new(sides, DVec2::new(10.0, 10.0), FillKind::Solid));
        let centroid = doc.fill_centroid_ref(fill, DVec2::new(20.0, 10.0)).unwrap();
        (doc, fill, centroid, lone)
    }

    #[test]
    fn handing_one_out_is_no_edit_and_the_same_each_time() {
        let (mut doc, fill, centroid, _) = plate();
        let revision = doc.revision();
        let there = DVec2::new(20.0, 10.0);
        assert_eq!(doc.fill_centroid_ref(fill, there), Some(centroid));
        assert_eq!(doc.revision(), revision);
        assert_eq!(doc.point(centroid).unwrap(), there);
        assert!(!doc.contains(centroid) && doc.fill_refs_in_use().is_empty());
        // Asked for where the fill's area is now, it moves there (no edit either).
        let moved = DVec2::new(30.0, 10.0);
        assert_eq!(doc.fill_centroid_ref(fill, moved), Some(centroid));
        assert_eq!(doc.revision(), revision);
        assert_eq!(doc.point(centroid).unwrap(), moved);
        assert_eq!(doc.fill_centroid_ref(FillId(999), DVec2::ZERO), None);
    }

    #[test]
    fn a_sheets_dimension_on_one_is_kept_and_goes_with_the_fill() {
        let (mut doc, fill, centroid, lone) = plate();
        let view = doc.add_view(View::new(
            "Plan",
            Bounds {
                min: DVec2::new(-10.0, -10.0),
                max: DVec2::new(90.0, 30.0),
            },
            1.0,
        ));
        let mut sheet = Sheet::new("A-101");
        sheet
            .viewports
            .push(Viewport::new(view, DVec2::new(200.0, 150.0)));
        let sheet = doc.add_sheet(sheet);
        let port = doc.tie_viewport(sheet, 0).unwrap();
        let measure = Constraint::Distance {
            a: centroid,
            b: lone,
            value: 60.0,
        };
        let a = doc
            .add_sheet_annotation(sheet, SheetAnnotation::dimension(port, measure, None))
            .unwrap();
        assert_eq!(
            doc.fill_refs_in_use(),
            vec![(centroid, fill, DVec2::new(20.0, 10.0))]
        );
        doc.begin();
        doc.remove_fill(fill);
        let tx = doc.commit("Delete");
        assert!(!doc.sheet(sheet).unwrap().annotations.contains_key(&a));
        assert!(doc.get(centroid).is_none());
        let mut history = History::default();
        history.push(tx);
        history.undo(&mut doc);
        assert!(doc.sheet(sheet).unwrap().annotations.contains_key(&a));
        assert_eq!(doc.point(centroid).unwrap(), DVec2::new(20.0, 10.0));
    }

    #[test]
    fn where_it_is_is_undone() {
        let (mut doc, fill, centroid, lone) = plate();
        let dim = doc
            .add_constraint(Constraint::Distance {
                a: centroid,
                b: lone,
                value: 60.0,
            })
            .unwrap();
        assert!(doc.is_driven(dim), "always driven");
        assert!(doc.set_driven(dim, false).is_err());
        doc.begin();
        doc.set_fill_centroid(fill, DVec2::new(30.0, 10.0));
        let tx = doc.commit("Widen");
        assert_eq!(doc.point(centroid).unwrap(), DVec2::new(30.0, 10.0));
        let mut history = History::default();
        history.push(tx);
        history.undo(&mut doc);
        assert_eq!(doc.point(centroid).unwrap(), DVec2::new(20.0, 10.0));
        history.redo(&mut doc);
        assert_eq!(doc.point(centroid).unwrap(), DVec2::new(30.0, 10.0));
        // A relation can't be on it.
        let held = Constraint::Coincident {
            a: centroid,
            b: lone,
        };
        assert!(matches!(
            doc.add_constraint(held),
            Err(DocumentError::CopyOnlyMeasured)
        ));
    }

    #[test]
    fn deleting_its_layer_takes_it_to_the_default_layer() {
        let (mut doc, fill, centroid, _) = plate();
        let layer = doc.add_layer(crate::Layer::new("Floor"));
        let mut f = doc.fill(fill).unwrap().clone();
        f.layer = layer;
        doc.set_fill(fill, f);
        assert_eq!(doc.get(centroid).unwrap().layer, layer);
        doc.remove_layer(layer).unwrap();
        assert_eq!(doc.fill(fill).unwrap().layer, LayerId::DEFAULT);
        assert_eq!(doc.get(centroid).unwrap().layer, LayerId::DEFAULT);
    }
}
