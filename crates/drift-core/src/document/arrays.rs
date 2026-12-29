//! Arrays (#874): the records, kept beside the offsets they follow the protocol of.

use super::*;

impl Document {
    pub fn arrays(&self) -> impl Iterator<Item = (ArrayId, &Array)> {
        self.arrays.iter().map(|(id, a)| (*id, a))
    }

    pub fn array(&self, id: ArrayId) -> Option<&Array> {
        self.arrays.get(&id)
    }

    pub fn has_arrays(&self) -> bool {
        !self.arrays.is_empty()
    }

    fn check_array(&self, a: &Array) -> Result<(), DocumentError> {
        if a.source.is_empty() && a.blocks.is_empty() {
            return Err(DocumentError::BadName(
                "an array needs something to copy".into(),
            ));
        }
        if a.layout.amounts().iter().any(|v| !v.value.is_finite()) {
            return Err(DocumentError::InvalidValue);
        }
        Ok(())
    }

    /// Add an array of existing curves and block copies. Its copies are made by the arrays'
    /// regeneration (`drift_geom::arrays`), not here.
    pub fn add_array(&mut self, a: Array) -> Result<ArrayId, DocumentError> {
        self.check_array(&a)?;
        let id = ArrayId(self.next_wall());
        self.touch_key(Key::Array(id));
        self.arrays.insert(id, a);
        Ok(id)
    }

    /// Insert an array with a known id (loading a file).
    pub fn insert_array(&mut self, id: ArrayId, a: Array) -> Result<(), DocumentError> {
        self.check_array(&a)?;
        self.next_wall_id = self.next_wall_id.max(id.0 + 1);
        self.touch_key(Key::Array(id));
        self.arrays.insert(id, a);
        Ok(())
    }

    /// Replace an array's record (its layout, source, or what it made).
    pub fn set_array(&mut self, id: ArrayId, a: Array) -> Result<(), DocumentError> {
        if !self.arrays.contains_key(&id) || self.arrays.get(&id) == Some(&a) {
            return Ok(());
        }
        self.check_array(&a)?;
        self.touch_key(Key::Array(id));
        let layout = a.layout.clone();
        self.arrays.insert(id, a);
        // (The dimension of a direction it has no more goes.)
        self.drop_array_dims(id, |of| !layout.has(of));
        Ok(())
    }

    /// What array `id` last was as each other kind it has been.
    pub fn array_kinds(&self, id: ArrayId) -> Option<&ArrayKinds> {
        self.array_kinds.get(&id)
    }

    /// Keep what array `id` was as other kinds.
    pub fn set_array_kinds(&mut self, id: ArrayId, kinds: ArrayKinds) {
        if self.arrays.contains_key(&id) && self.array_kinds.get(&id) != Some(&kinds) {
            self.touch_key(Key::ArrayKinds(id));
            self.array_kinds.insert(id, kinds);
        }
    }

    /// Remove the dimensions of array `id` that `which` says, by what they show.
    fn drop_array_dims(&mut self, id: ArrayId, which: impl Fn(crate::PropertyRef) -> bool) {
        let gone: Vec<crate::PropertyDimId> = (self.property_dims.iter())
            .filter(|(_, d)| d.target.array() == Some(id) && which(d.target))
            .map(|(q, _)| *q)
            .collect();
        for q in gone {
            self.remove_property_dim(q);
        }
    }

    /// Arrays tied to point `from`, or with it for their base point, have `into`, which it was
    /// merged into. (Not tied to a point something else makes: an array could chase itself.)
    pub(super) fn retie_arrays(&mut self, from: EntityId, into: EntityId) {
        let tied = |k: &ArrayKinds| {
            let mut points = k.0.values().flat_map(|was| was.ties.points());
            points.any(|p| p == from)
        };
        let kinds: Vec<(ArrayId, ArrayKinds)> = (self.array_kinds.iter())
            .filter(|(_, k)| tied(k))
            .map(|(id, k)| (*id, k.clone()))
            .collect();
        let changed: Vec<(ArrayId, Array)> = (self.arrays.iter())
            .filter(|(_, a)| {
                a.base == crate::ArrayBase::Point(from) || a.ties.points().any(|p| p == from)
            })
            .map(|(id, a)| (*id, a.clone()))
            .collect();
        if changed.is_empty() && kinds.is_empty() {
            return;
        }
        let made = self.generated().contains(&into);
        for (id, mut a) in changed {
            if a.base == crate::ArrayBase::Point(from) {
                a.base = crate::ArrayBase::Point(into);
            }
            for (_, to) in a.ties.each_mut() {
                if *to == Some(from) && !made {
                    *to = Some(into);
                }
            }
            self.touch_key(Key::Array(id));
            self.arrays.insert(id, a);
        }
        for (id, mut k) in kinds.into_iter().filter(|_| !made) {
            let ties = k.0.values_mut().flat_map(|was| was.ties.each_mut());
            for (_, to) in ties.filter(|(_, to)| **to == Some(from)) {
                *to = Some(into);
            }
            self.set_array_kinds(id, k);
        }
    }

    /// Remove an array's record. What it made stays, as plain geometry (Detach), unless the
    /// caller deletes it.
    pub fn remove_array(&mut self, id: ArrayId) {
        if self.arrays.contains_key(&id) {
            self.touch_key(Key::Array(id));
            self.arrays.remove(&id);
            if self.array_kinds.contains_key(&id) {
                self.touch_key(Key::ArrayKinds(id));
                self.array_kinds.remove(&id);
            }
            self.drop_array_dims(id, |_| true);
        }
    }

    /// The arrays the open transaction added, changed or removed (sorted).
    pub fn arrays_touched_in_transaction(&self) -> Vec<ArrayId> {
        let Some(journal) = &self.journal else {
            return Vec::new();
        };
        let mut out: Vec<ArrayId> = journal
            .keys()
            .filter_map(|k| match k {
                Key::Array(id) => Some(*id),
                _ => None,
            })
            .collect();
        out.sort_unstable();
        out
    }

    /// Array `id` as it was when the open transaction began.
    pub fn array_before_transaction(&self, id: ArrayId) -> Option<Array> {
        match self.journal.as_ref().and_then(|j| j.get(&Key::Array(id))) {
            Some(Some(Record::Array(a))) => Some((**a).clone()),
            Some(_) => None,
            None => self.arrays.get(&id).cloned(),
        }
    }

    /// The block copies and fills the open transaction touched.
    pub fn copies_and_fills_touched_in_transaction(
        &self,
    ) -> (BTreeSet<InstanceId>, BTreeSet<FillId>) {
        let (mut copies, mut fills) = (BTreeSet::new(), BTreeSet::new());
        for k in self.journal.iter().flat_map(|j| j.keys()) {
            match k {
                Key::Instance(i) => {
                    copies.insert(*i);
                }
                Key::Fill(f) => {
                    fills.insert(*f);
                }
                _ => {}
            }
        }
        (copies, fills)
    }

    /// Take out the arrays with nothing left to copy, with their copies, and those whose
    /// copies were all deleted. Once an edit is done: in the middle of one, what took a
    /// curve's place may still be on its way.
    pub fn settle_arrays(&mut self) {
        self.prune_arrays_if(true);
    }

    /// The arrays whose copies were all deleted go as curves are deleted.
    pub(super) fn prune_arrays(&mut self) {
        self.prune_arrays_if(false);
    }

    /// Arrays whose source is all gone, or whose copies are all gone (the array was
    /// deleted), go with whatever they still hold (and come back with it on undo).
    fn prune_arrays_if(&mut self, done: bool) {
        if self.arrays.is_empty() {
            return;
        }
        let gone: Vec<ArrayId> = self
            .arrays
            .iter()
            .filter(|(_, a)| {
                let source = a.source.iter().any(|c| self.entities.contains_key(c))
                    || a.blocks.iter().any(|i| self.instances.contains_key(i));
                let copies = a.made.is_empty()
                    || a.made
                        .curves
                        .values()
                        .any(|c| self.entities.contains_key(c))
                    || a.made
                        .blocks
                        .values()
                        .any(|i| self.instances.contains_key(i));
                (done && !source) || !copies
            })
            .map(|(id, _)| *id)
            .collect();
        let mut entities: Vec<EntityId> = Vec::new();
        let mut copies: Vec<InstanceId> = Vec::new();
        for id in gone {
            if let Some(a) = self.arrays.get(&id) {
                entities.extend(a.made.entities());
                copies.extend(a.made.blocks.values());
            }
            self.remove_array(id);
        }
        for i in copies {
            self.remove_instance(i);
        }
        entities.retain(|e| self.entities.contains_key(e));
        if !entities.is_empty() {
            self.delete(entities);
        }
    }
}
