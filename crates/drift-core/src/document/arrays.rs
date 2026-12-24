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
        self.arrays.insert(id, a);
        Ok(())
    }

    /// Remove an array's record. What it made stays, as plain geometry (Detach), unless the
    /// caller deletes it.
    pub fn remove_array(&mut self, id: ArrayId) {
        if self.arrays.contains_key(&id) {
            self.touch_key(Key::Array(id));
            self.arrays.remove(&id);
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

    /// Whether the open transaction touched any block copy or fill.
    pub fn any_copy_or_fill_touched_in_transaction(&self) -> bool {
        self.journal.as_ref().is_some_and(|j| {
            j.keys()
                .any(|k| matches!(k, Key::Instance(_) | Key::Fill(_)))
        })
    }

    /// Whether the open transaction touched block copy `id`.
    pub fn instance_touched(&self, id: InstanceId) -> bool {
        self.journal
            .as_ref()
            .is_some_and(|j| j.contains_key(&Key::Instance(id)))
    }

    /// How a block copy was moved in the open transaction: turned by an angle (radians) about
    /// a pivot, then shifted. None if it wasn't, or was scaled, mirrored or made in it.
    pub fn instance_motion_in_transaction(&self, id: InstanceId) -> Option<(DVec2, f64, DVec2)> {
        let was = match self.journal.as_ref()?.get(&Key::Instance(id)) {
            Some(Some(Record::Instance(i))) => *i,
            _ => return None,
        };
        let now = *self.instances.get(&id)?;
        let moved = (was.at, was.angle) != (now.at, now.angle);
        (moved && (was.scale, was.mirror) == (now.scale, now.mirror)).then_some((
            was.at,
            (now.angle - was.angle).to_radians(),
            now.at - was.at,
        ))
    }

    /// Take out the arrays with nothing left to copy, or whose copies were deleted: see
    /// [`prune_arrays`](Self::prune_arrays), which runs when curves are deleted. For edits
    /// that took block copies out.
    pub fn settle_arrays(&mut self) {
        self.prune_arrays();
    }

    /// Arrays whose source is all gone, or whose copies are all gone (the array was
    /// deleted), go with whatever they still hold (and come back with it on undo).
    pub(super) fn prune_arrays(&mut self) {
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
                !source || !copies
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
