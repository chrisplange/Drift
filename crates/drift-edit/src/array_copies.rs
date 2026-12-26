//! One copy of an array by itself (#874). A click on a copy picks its array; a double-click
//! opens it, as it does a group, and then a click picks the one copy: to leave its place
//! empty, or to detach it into plain geometry. A click on anything else, or Esc, closes it.

use std::collections::{BTreeMap, BTreeSet};

use drift_core::{Array, ArrayId, ArrayMade, DVec2, EntityId, FillId, InstanceId};

use crate::editor::clicked::On;
use crate::editor::{EditError, Editor};

/// Something an array made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyPart {
    Entity(EntityId),
    Block(InstanceId),
    Fill(FillId),
}

/// The curves and block copies `made` has at `place`, or at every place.
fn at_place(
    made: &ArrayMade,
    place: Option<u32>,
) -> (
    impl Iterator<Item = EntityId> + '_,
    impl Iterator<Item = InstanceId> + '_,
) {
    let here = move |k: u32| place.is_none_or(|p| p == k);
    let curves = made.curves.iter().filter(move |((k, _), _)| here(*k));
    let blocks = made.blocks.iter().filter(move |((k, _), _)| here(*k));
    (curves.map(|(_, c)| *c), blocks.map(|(_, i)| *i))
}

impl Editor {
    /// The array open for its copies to be picked one by one: until something is picked and
    /// none of it is in the array, however it was picked.
    pub fn open_array(&self) -> Option<ArrayId> {
        let id = self.open_array?;
        let made = &self.doc.array(id)?.made;
        let picked =
            |c: &EntityId| self.selection.contains(c) || self.selected_midpoints.contains(c);
        let inside = made.entities().any(|c| picked(&c))
            || made
                .blocks
                .values()
                .any(|i| self.selected_instances.contains(i))
            || made.fills.values().any(|f| self.selected_fills.contains(f));
        let nothing = self.selection.is_empty()
            && self.selected_midpoints.is_empty()
            && self.selected_instances.is_empty()
            && self.selected_fills.is_empty()
            && self.selected_region.is_none()
            && !self.picks_annotations();
        (inside || nothing).then_some(id)
    }

    /// The open array while an input picks: as it was when the input began, whatever has been
    /// picked or let go since ([`settle_open_array`](Self::settle_open_array)).
    pub(crate) fn opened_array(&self) -> Option<ArrayId> {
        self.open_array.filter(|id| self.doc.array(*id).is_some())
    }

    /// Forget the open array once it is open no more, before the picks change again.
    pub(crate) fn settle_open_array(&mut self) {
        if self.open_array.is_some() && self.open_array().is_none() {
            self.open_array = None;
        }
    }

    /// Open array `id` with the copy at `place` picked.
    pub fn open_array_at(&mut self, id: ArrayId, place: u32) {
        self.open_array = Some(id);
        self.pick_copies(id, Some(place));
    }

    /// Close the open array, picking it whole. False when none is open.
    pub fn close_open_array(&mut self) -> bool {
        let Some(id) = self.open_array() else {
            self.open_array = None;
            return false;
        };
        self.open_array = None;
        self.pick_copies(id, None);
        true
    }

    /// Pick the copy of an array at `place`, or all of them, and nothing else.
    fn pick_copies(&mut self, id: ArrayId, place: Option<u32>) {
        let Some(a) = self.doc.array(id) else {
            return;
        };
        let (curves, blocks) = at_place(&a.made, place);
        let (curves, blocks) = (curves.collect(), blocks.collect());
        self.selection = curves;
        self.selected_instances = blocks;
        self.selected_fills.clear();
        self.selected_region = None;
        self.selected_midpoints.clear();
        self.selected_texts.clear();
        self.selected_annotation = None;
        self.annotation_picks.clear();
        self.set_active(None);
    }

    /// The array something is a copy in, and its place there.
    pub fn array_place(&self, part: CopyPart) -> Option<(ArrayId, u32)> {
        if !self.doc.has_arrays() {
            return None;
        }
        let owners = self.wall_owners();
        let id = match part {
            CopyPart::Entity(e) => owners.array(e),
            CopyPart::Block(i) => owners.blocks.get(&i).copied(),
            CopyPart::Fill(f) => owners.array_fills.get(&f).copied(),
        }?;
        let made = &self.doc.array(id)?.made;
        let place = match part {
            CopyPart::Entity(e) => (made.curves.iter().chain(&made.points))
                .find(|(_, c)| **c == e)
                .map(|((k, _), _)| *k),
            CopyPart::Block(i) => (made.blocks.iter())
                .find(|(_, c)| **c == i)
                .map(|((k, _), _)| *k),
            CopyPart::Fill(f) => (made.fills.iter())
                .find(|(_, c)| **c == f)
                .map(|((k, _), _)| *k),
        }?;
        Some((id, place))
    }

    /// Click on `part` of an array's copy: the array is picked, or in the open one the copy.
    /// `add` keeps the other picks, and an array open beside this one; `toggle` lets it go if
    /// it was picked.
    pub(crate) fn click_copy(&mut self, part: CopyPart, add: bool, toggle: bool) -> bool {
        let Some((id, place)) = self.array_place(part) else {
            return false;
        };
        if !add && !toggle && self.opened_array() != Some(id) {
            self.open_array = None;
        }
        let only = (self.opened_array() == Some(id)).then_some(place);
        let Some(a) = self.doc.array(id) else {
            return false;
        };
        let (curves, blocks) = at_place(&a.made, only);
        let (curves, blocks): (BTreeSet<_>, BTreeSet<_>) = (curves.collect(), blocks.collect());
        let fills: Vec<FillId> = (a.made.fills.iter())
            .filter(|((k, _), _)| only.is_none_or(|p| p == *k))
            .map(|(_, f)| *f)
            .collect();
        if !add && !toggle {
            self.pick_copies(id, only);
        } else if toggle
            && curves.is_subset(&self.selection)
            && blocks.is_subset(&self.selected_instances)
        {
            self.selection.retain(|c| !curves.contains(c));
            self.selected_instances.retain(|i| !blocks.contains(i));
            // (A box may have picked its fill too.)
            self.selected_fills.retain(|f| !fills.contains(f));
        } else {
            self.selection.extend(&curves);
            self.selected_instances.extend(blocks);
        }
        // (One curve picked alone, as any is, is the active one.)
        let picked = !curves.is_empty() && self.selection.is_superset(&curves);
        if picked {
            let on = match part {
                CopyPart::Entity(id) => On::Part(id),
                _ => On::Inside,
            };
            self.note_click(on, curves.iter().copied());
        }
        let alone = curves.len() == 1 && picked;
        self.set_active(curves.first().copied().filter(|_| alone));
        true
    }

    /// Widen picks of arrays' copies: to whole arrays, and in the open one to whole copies.
    pub(crate) fn widen_to_copies(
        &self,
        curves: &mut BTreeSet<EntityId>,
        blocks: &mut BTreeSet<InstanceId>,
    ) {
        if !self.doc.has_arrays() {
            return;
        }
        let owners = self.wall_owners();
        let picked: BTreeSet<ArrayId> = (curves.iter().filter_map(|id| owners.array(*id)))
            .chain(blocks.iter().filter_map(|i| owners.blocks.get(i).copied()))
            .collect();
        for id in picked {
            let Some(a) = self.doc.array(id) else {
                continue;
            };
            let made = &a.made;
            let places: Option<BTreeSet<u32>> = (self.opened_array() == Some(id)).then(|| {
                let of = |(k, _): &(u32, EntityId)| *k;
                (made.curves.iter().chain(&made.points))
                    .filter(|(_, c)| curves.contains(c))
                    .map(|(key, _)| of(key))
                    .chain(
                        (made.blocks.iter())
                            .filter(|(_, i)| blocks.contains(i))
                            .map(|((k, _), _)| *k),
                    )
                    .collect()
            });
            let here = |k: u32| places.as_ref().is_none_or(|p| p.contains(&k));
            curves.extend((made.curves.iter()).filter_map(|((k, _), c)| here(*k).then_some(*c)));
            blocks.extend((made.blocks.iter()).filter_map(|((k, _), i)| here(*k).then_some(*i)));
        }
    }

    /// [`widen_to_copies`](Self::widen_to_copies), for curves alone.
    pub(crate) fn whole_copies(
        &self,
        ids: impl IntoIterator<Item = EntityId>,
    ) -> BTreeSet<EntityId> {
        let mut curves: BTreeSet<EntityId> = ids.into_iter().collect();
        self.widen_to_copies(&mut curves, &mut BTreeSet::new());
        // (A copy's points are picked by its curves.)
        let owners = self.wall_owners();
        curves.retain(|c| {
            owners.array(*c).is_none() || self.doc.get(*c).is_some_and(|e| !e.kind.is_point())
        });
        curves
    }

    /// The copies picked whole in the open array, by their places.
    pub fn picked_copies(&self) -> Option<(ArrayId, BTreeSet<u32>)> {
        let id = self.open_array()?;
        let made = &self.doc.array(id)?.made;
        // (Each place: whether anything there is picked, and whether anything that can be
        // isn't. What is hidden or locked can't.)
        let mut places: BTreeMap<u32, (bool, bool)> = BTreeMap::new();
        for ((k, _), c) in &made.curves {
            let (any, missing) = places.entry(*k).or_default();
            let picked = self.selection.contains(c);
            *any |= picked;
            *missing |= !picked && self.can_stay_picked(*c);
        }
        for ((k, _), i) in &made.blocks {
            let (any, missing) = places.entry(*k).or_default();
            let picked = self.selected_instances.contains(i);
            *any |= picked;
            *missing |= !picked;
        }
        let picked: BTreeSet<u32> = (places.into_iter())
            .filter_map(|(k, (any, missing))| (any && !missing).then_some(k))
            .collect();
        (!picked.is_empty()).then_some((id, picked))
    }

    /// The places of array `a` left empty that it has now, and where their base points are.
    pub fn empty_places(&self, a: &Array) -> Vec<(u32, DVec2)> {
        let (Ok(steps), Some(base)) = (self.array_steps(a), self.array_base(a)) else {
            return Vec::new();
        };
        (a.skip.iter())
            .filter(|k| (1..steps.count).contains(*k))
            .map(|k| (*k, steps.point(*k, base)))
            .collect()
    }

    /// The empty places marked on the canvas, where a click puts the copy back: those of the
    /// open array, or of the one picked, by its copies or its source.
    pub fn marked_places(&self) -> Option<(ArrayId, Vec<(u32, DVec2)>)> {
        if !self.doc.has_arrays() {
            return None;
        }
        let id = self.open_array().or_else(|| self.lone_array())?;
        let places = self.empty_places(self.doc.array(id)?);
        (!places.is_empty()).then_some((id, places))
    }

    /// The marked empty place within `tolerance` of `at`.
    pub fn marked_place_at(&self, at: DVec2, tolerance: f64) -> Option<(ArrayId, u32)> {
        let (id, places) = self.marked_places()?;
        (places.into_iter())
            .map(|(k, p)| (k, p.distance(at)))
            .filter(|(_, d)| *d <= tolerance)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| (id, k))
    }

    /// Leave places of an array empty, one undo step.
    pub fn leave_out(&mut self, id: ArrayId, places: &BTreeSet<u32>) -> Result<bool, EditError> {
        let places = places.clone();
        self.edit_array(id, "Leave out of array", |a| a.skip.extend(places))
    }

    /// Fill places of an array left empty again, one undo step.
    pub fn put_copies_back(
        &mut self,
        id: ArrayId,
        places: &BTreeSet<u32>,
    ) -> Result<bool, EditError> {
        self.edit_array(id, "Put back in array", |a| {
            a.skip.retain(|k| !places.contains(k));
        })
    }

    /// Detach single copies of an array: they become plain geometry, which stays picked, and
    /// their places are left empty. One undo step. With no copy left it is the array that is
    /// detached.
    pub fn detach_copies(&mut self, id: ArrayId, places: &BTreeSet<u32>) -> bool {
        let Some(a) = self.doc.array(id) else {
            return false;
        };
        let made = &a.made;
        let every = |k: &u32| places.contains(k);
        if made.curves.keys().all(|(k, _)| every(k)) && made.blocks.keys().all(|(k, _)| every(k)) {
            self.open_array = None;
            return self.detach_arrays(&[id]);
        }
        let mut curves = BTreeSet::new();
        let mut blocks = BTreeSet::new();
        for k in places {
            let (c, b) = at_place(made, Some(*k));
            curves.extend(c);
            blocks.extend(b);
        }
        if curves.is_empty() && blocks.is_empty() {
            return false;
        }
        self.doc.begin();
        self.let_go_of_copies(id, places);
        let several = places.len() > 1;
        let ok = self.commit(if several {
            "Detach copies"
        } else {
            "Detach copy"
        });
        if ok {
            self.open_array = None;
            self.selection = curves;
            self.selected_instances = blocks;
            self.selected_fills.clear();
            self.selected_region = None;
        }
        ok
    }

    /// Inside the open transaction: the array's copies at `places` are its no more, and those
    /// places are left empty.
    pub(crate) fn let_go_of_copies(&mut self, id: ArrayId, places: &BTreeSet<u32>) {
        let Some(mut a) = self.doc.array(id).cloned() else {
            return;
        };
        let stays = |k: &u32| !places.contains(k);
        a.made.curves.retain(|(k, _), _| stays(k));
        a.made.points.retain(|(k, _), _| stays(k));
        a.made.blocks.retain(|(k, _), _| stays(k));
        a.made.fills.retain(|(k, _), _| stays(k));
        a.made.paths.retain(|(k, _), _| stays(k));
        a.skip.extend(places);
        let _ = self.doc.set_array(id, a);
    }

    /// Inside the open transaction: the picked copies of the open array are left out of it,
    /// and no longer picked, for Delete. Its places aren't left out when all of its source
    /// goes too: the array does.
    pub(crate) fn leave_out_picked(&mut self) {
        let Some((id, places)) = self.picked_copies() else {
            return;
        };
        let Some(mut a) = self.doc.array(id).cloned() else {
            return;
        };
        if (a.source.iter()).all(|c| self.selection.contains(c))
            && (a.blocks.iter()).all(|i| self.selected_instances.contains(i))
        {
            return;
        }
        for k in &places {
            let (curves, blocks) = at_place(&a.made, Some(*k));
            for c in curves {
                self.selection.remove(&c);
            }
            for i in blocks {
                self.selected_instances.remove(&i);
            }
        }
        let fills = (a.made.fills.iter()).filter(|((k, _), _)| places.contains(k));
        for (_, f) in fills {
            self.selected_fills.remove(f);
        }
        a.skip.extend(&places);
        let _ = self.doc.set_array(id, a);
        self.out.inform(if places.len() > 1 {
            "Left out of the array: pick the array to put them back"
        } else {
            "Left out of the array: pick the array to put it back"
        });
    }
}
