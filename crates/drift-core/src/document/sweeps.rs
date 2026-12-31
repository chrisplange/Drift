//! Sweeps (#1013): the records, kept beside the offsets they follow the protocol of.

use super::*;
use crate::blocks::AS_DRAWN;

impl Document {
    pub fn sweeps(&self) -> impl Iterator<Item = (SweepId, &Sweep)> {
        self.sweeps.iter().map(|(id, s)| (*id, s))
    }

    pub fn sweep(&self, id: SweepId) -> Option<&Sweep> {
        self.sweeps.get(&id)
    }

    pub fn has_sweeps(&self) -> bool {
        !self.sweeps.is_empty()
    }

    /// Whether anything of the drawing is made from something else (by a wall, an offset, an
    /// array or a sweep), so that who owns what is worth asking.
    pub fn has_made(&self) -> bool {
        self.has_walls() || self.has_offsets() || self.has_arrays() || self.has_sweeps()
    }

    /// The sets of values of `block` that sweeps are drawn with ([`AS_DRAWN`] among them).
    pub fn sets_swept(&self, block: BlockId) -> BTreeSet<u32> {
        let of = self.sweeps.values().filter(|s| s.profile == block);
        of.map(|s| s.set).collect()
    }

    fn check_sweep(&self, s: &Sweep) -> Result<(), DocumentError> {
        if s.source.is_empty() {
            return Err(DocumentError::BadName(
                "a sweep needs a path to follow".into(),
            ));
        }
        // (Not that it is ticked as a profile: that can be unticked with sweeps of it there.)
        let Some(block) = self.blocks.get(&s.profile) else {
            return Err(DocumentError::BadName(format!(
                "block {} does not exist",
                s.profile
            )));
        };
        if s.set != AS_DRAWN && !block.sets.contains_key(&s.set) {
            return Err(DocumentError::BadName(format!(
                "block {} has no type {}",
                s.profile, s.set
            )));
        }
        if !(s.reveal.value.is_finite() && s.lines.values().all(|x| x.is_finite())) {
            return Err(DocumentError::InvalidValue);
        }
        Ok(())
    }

    /// Add a sweep along existing curves. What it draws is made by the sweeps' regeneration
    /// (`drift_geom::sweeps`), not here.
    pub fn add_sweep(&mut self, s: Sweep) -> Result<SweepId, DocumentError> {
        self.check_sweep(&s)?;
        let id = SweepId(self.next_wall());
        self.touch_key(Key::Sweep(id));
        self.sweeps.insert(id, s);
        Ok(id)
    }

    /// Insert a sweep with a known id (loading a file).
    pub fn insert_sweep(&mut self, id: SweepId, s: Sweep) -> Result<(), DocumentError> {
        self.check_sweep(&s)?;
        self.next_wall_id = self.next_wall_id.max(id.0 + 1);
        self.touch_key(Key::Sweep(id));
        self.sweeps.insert(id, s);
        Ok(())
    }

    /// Replace a sweep's record (its settings, path or what it made).
    pub fn set_sweep(&mut self, id: SweepId, s: Sweep) -> Result<(), DocumentError> {
        if !self.sweeps.contains_key(&id) || self.sweeps.get(&id) == Some(&s) {
            return Ok(());
        }
        self.check_sweep(&s)?;
        self.touch_key(Key::Sweep(id));
        self.sweeps.insert(id, s);
        Ok(())
    }

    /// Remove a sweep's record. What it made stays, as plain geometry (Detach), unless the
    /// caller deletes it.
    pub fn remove_sweep(&mut self, id: SweepId) {
        if self.sweeps.contains_key(&id) {
            self.touch_key(Key::Sweep(id));
            self.sweeps.remove(&id);
        }
    }

    /// The sweeps the open transaction added, changed or removed (sorted).
    pub fn sweeps_touched_in_transaction(&self) -> Vec<SweepId> {
        let Some(journal) = &self.journal else {
            return Vec::new();
        };
        let mut out: Vec<SweepId> = journal
            .keys()
            .filter_map(|k| match k {
                Key::Sweep(id) => Some(*id),
                _ => None,
            })
            .collect();
        out.sort_unstable();
        out
    }

    /// The blocks the open transaction added, changed or removed.
    pub fn blocks_touched_in_transaction(&self) -> BTreeSet<BlockId> {
        let keys = self.journal.iter().flat_map(|j| j.keys());
        keys.filter_map(|k| match k {
            Key::Block(id) => Some(*id),
            _ => None,
        })
        .collect()
    }

    /// Sweep `id` as it was when the open transaction began.
    pub fn sweep_before_transaction(&self, id: SweepId) -> Option<Sweep> {
        match self.journal.as_ref().and_then(|j| j.get(&Key::Sweep(id))) {
            Some(Some(Record::Sweep(s))) => Some((**s).clone()),
            Some(_) => None,
            None => self.sweeps.get(&id).cloned(),
        }
    }

    /// What sweep `id` made put back as it was when the open transaction began: what a sweep that
    /// can't be made any more shows, wherever its path goes. Its arcs, round the centres of its
    /// path's, are given centres of their own where those have moved. (One begun in this
    /// transaction has nothing to go back to, and keeps what it has.)
    pub fn put_back_sweep(&mut self, id: SweepId) {
        let Some(before) = (self.sweep_before_transaction(id)).filter(|s| !s.made.is_empty())
        else {
            return;
        };
        let Some(mut s) = self.sweeps.get(&id).cloned() else {
            return;
        };
        let now: Vec<EntityId> = s.made.entities().collect();
        let center = |e: &Entity| match e.kind {
            EntityKind::Arc { center, .. } | EntityKind::Circle { center, .. } => Some(center),
            _ => None,
        };
        let had: BTreeSet<EntityId> = (now.iter())
            .filter_map(|e| center(self.entities.get(e)?))
            .collect();
        let mut centers: Vec<(DVec2, EntityId)> = (had.iter())
            .filter_map(|c| Some((self.point(*c).ok()?, *c)))
            .collect();
        // (Its points first, which its curves are on.)
        let points = before.made.points.values();
        for &e in points.chain(before.made.curves.values()) {
            let Some(was) = self.entity_before_transaction(e) else {
                continue;
            };
            let mut kind = was.kind;
            if let Some(c) = center(&was)
                && let Some(Entity {
                    kind: EntityKind::Point(at),
                    ..
                }) = self.entity_before_transaction(c)
                && self.point(c).ok() != Some(at)
            {
                let own = centers.iter().find(|(p, _)| *p == at).map(|(_, own)| *own);
                let own = own.unwrap_or_else(|| {
                    let own = self.add_point(at);
                    let _ = self.set_entity_layer(own, was.layer);
                    centers.push((at, own));
                    own
                });
                kind.replace_point(c, own);
            }
            // (Looking and on the layer it is now, if it is there.)
            let to = Entity {
                kind,
                ..self.entities.get(&e).copied().unwrap_or(was)
            };
            if self.entities.get(&e) != Some(&to) {
                self.touch(e);
                self.entities.insert(e, to);
            }
        }
        // The record before what is left over goes, so that the sweep isn't taken as deleted.
        s.lines = before.lines;
        s.made = before.made;
        let kept: BTreeSet<EntityId> = s.made.entities().collect();
        let _ = self.set_sweep(id, s);
        let gone: Vec<EntityId> = (now.into_iter())
            .filter(|e| !kept.contains(e) && self.entities.contains_key(e))
            .collect();
        if !gone.is_empty() {
            self.delete(gone);
        }
        self.drop_loose_centers(had);
    }

    /// Those of `centers`, which a sweep's arcs were round, that nothing uses or names go.
    pub fn drop_loose_centers(&mut self, centers: impl IntoIterator<Item = EntityId>) {
        let loose: Vec<EntityId> = (centers.into_iter())
            .filter(|c| self.entities.contains_key(c))
            .filter(|c| self.users_of(*c).next().is_none() && !self.is_named(*c))
            .collect();
        if !loose.is_empty() {
            self.delete(loose);
        }
    }

    /// The sweeps of `block` drawn with `from` are drawn with `to`, a set it has.
    pub fn replace_swept_set(&mut self, block: BlockId, from: u32, to: u32) {
        let has = |b: &Block| to == AS_DRAWN || b.sets.contains_key(&to);
        if !self.blocks.get(&block).is_some_and(has) {
            return;
        }
        let of = self.sweeps.iter();
        let of: Vec<SweepId> = of
            .filter(|(_, s)| s.profile == block && s.set == from)
            .map(|(id, _)| *id)
            .collect();
        for id in of {
            self.touch_key(Key::Sweep(id));
            if let Some(s) = self.sweeps.get_mut(&id) {
                s.set = to;
            }
        }
    }

    /// Block `id` is going: the sweeps of it are detached, their curves plain.
    pub(super) fn detach_sweeps_of(&mut self, id: BlockId) {
        let of = self.sweeps.iter().filter(|(_, s)| s.profile == id);
        let of: Vec<SweepId> = of.map(|(s, _)| *s).collect();
        for s in of {
            // (Hidden in a view, or looking its own way there, its curves still are.)
            let curves = self.sweeps.get(&s).into_iter();
            let curves: Vec<_> = curves
                .flat_map(|s| s.made.curves.values())
                .map(|c| crate::ViewThing::Curve(*c))
                .collect();
            self.carry_thing(crate::ViewThing::Sweep(s), &curves);
            self.remove_sweep(s);
        }
    }

    /// Block `id` was changed: a sweep of a type it no longer has shows it as drawn. (The next
    /// type made can have that one's number.)
    pub(super) fn settle_swept_sets(&mut self, id: BlockId) {
        let Some(block) = self.blocks.get(&id) else {
            return;
        };
        let lost: Vec<SweepId> = self
            .sweeps
            .iter()
            .filter(|(_, s)| s.profile == id && s.set != AS_DRAWN)
            .filter(|(_, s)| !block.sets.contains_key(&s.set))
            .map(|(s, _)| *s)
            .collect();
        for s in lost {
            self.touch_key(Key::Sweep(s));
            if let Some(s) = self.sweeps.get_mut(&s) {
                s.set = AS_DRAWN;
            }
        }
    }

    /// Sweeps whose path is all gone, or whose curves are all gone (the sweep was deleted), go
    /// with whatever they still hold, and with a path drawn for them (and come back with it on
    /// undo).
    pub(super) fn prune_sweeps(&mut self) {
        if self.sweeps.is_empty() {
            return;
        }
        let has = |c: &EntityId| self.entities.contains_key(c);
        let gone: Vec<SweepId> = self
            .sweeps
            .iter()
            .filter(|(_, s)| {
                let curves = s.made.curves.is_empty() || s.made.curves.values().any(has);
                !s.source.iter().any(has) || !curves
            })
            .map(|(id, _)| *id)
            .collect();
        let mut doomed: BTreeSet<EntityId> = BTreeSet::new();
        for id in gone {
            if let Some(s) = self.sweeps.get(&id) {
                doomed.extend(s.made.entities());
                if s.own_path {
                    doomed.extend(&s.source);
                }
            }
            self.remove_sweep(id);
        }
        // (A path something else has come to follow stays.)
        let followed = (self.sweeps.values().flat_map(|s| &s.source))
            .chain(self.offsets.values().flat_map(|o| &o.source))
            .chain(self.arrays.values().flat_map(|a| &a.source))
            .chain(self.arrays.values().flat_map(|a| a.layout.path()))
            .chain(self.paths.values().flat_map(|p| &p.curves));
        for c in followed {
            doomed.remove(c);
        }
        doomed.retain(|e| self.entities.contains_key(e));
        if !doomed.is_empty() {
            self.delete(doomed);
        }
    }
}
