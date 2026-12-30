//! Walls, their property dimensions and their openings; who owns what among walls and
//! offsets.

use super::*;
use crate::{Amount, PropertyRef};

impl Document {
    pub fn walls(&self) -> impl Iterator<Item = (WallId, &Wall)> {
        self.walls.iter().map(|(id, w)| (*id, w))
    }

    pub fn wall(&self, id: WallId) -> Option<&Wall> {
        self.walls.get(&id)
    }

    pub fn has_walls(&self) -> bool {
        !self.walls.is_empty()
    }

    /// How high the drawing's walls are (mm), but for those with a height of their own. None:
    /// not said, as in a drawing from before there were heights.
    pub fn wall_height(&self) -> Option<&Amount> {
        self.wall_height.as_ref()
    }

    pub fn set_wall_height(&mut self, height: Option<Amount>) -> Result<(), DocumentError> {
        if !height.as_ref().is_none_or(Amount::is_height) {
            return Err(DocumentError::InvalidValue);
        }
        if self.wall_height != height {
            self.touch_key(Key::WallHeight);
            self.wall_height = height;
        }
        Ok(())
    }

    /// How high `wall` is (mm): its own height, else the drawing's walls'.
    pub fn height_of(&self, wall: &Wall) -> Option<f64> {
        wall.height.as_ref().or(self.wall_height()).map(|h| h.value)
    }

    pub(super) fn check_wall(&self, wall: &Wall) -> Result<(), DocumentError> {
        if !self.paths.contains_key(&wall.centre) {
            return Err(DocumentError::BadName(
                "a wall's centreline must be a path".into(),
            ));
        }
        if self.layer(wall.layer).is_none() {
            return Err(DocumentError::MissingLayer(wall.layer));
        }
        if !(wall.thickness > 0.0 && wall.thickness.is_finite())
            || !wall.height.as_ref().is_none_or(Amount::is_height)
        {
            return Err(DocumentError::InvalidValue);
        }
        Ok(())
    }

    pub(super) fn next_wall(&mut self) -> u32 {
        let id = self.next_wall_id;
        self.next_wall_id += 1;
        id
    }

    /// Add a wall along an existing path. Its faces are made by the walls' regeneration
    /// (`drift_geom::walls`), not here.
    pub fn add_wall(&mut self, wall: Wall) -> Result<WallId, DocumentError> {
        self.check_wall(&wall)?;
        let id = WallId(self.next_wall());
        self.touch_key(Key::Wall(id));
        self.walls.insert(id, wall);
        Ok(id)
    }

    /// Insert a wall with a known id (loading a file).
    pub fn insert_wall(&mut self, id: WallId, wall: Wall) -> Result<(), DocumentError> {
        self.check_wall(&wall)?;
        self.next_wall_id = self.next_wall_id.max(id.0 + 1);
        self.touch_key(Key::Wall(id));
        self.walls.insert(id, wall);
        Ok(())
    }

    /// Replace a wall's record (its settings, joins or what it made).
    pub fn set_wall(&mut self, id: WallId, wall: Wall) -> Result<(), DocumentError> {
        if !self.walls.contains_key(&id) || self.walls.get(&id) == Some(&wall) {
            return Ok(());
        }
        self.check_wall(&wall)?;
        self.touch_key(Key::Wall(id));
        self.walls.insert(id, wall);
        Ok(())
    }

    /// Remove a wall's record, and its property dimensions. What it made stays, as plain
    /// geometry (Explode), unless the caller deletes it.
    pub fn remove_wall(&mut self, id: WallId) {
        if self.walls.contains_key(&id) {
            self.touch_key(Key::Wall(id));
            self.walls.remove(&id);
        }
        let dims: Vec<PropertyDimId> = self
            .property_dims
            .iter()
            .filter(|(_, d)| d.target.wall() == Some(id))
            .map(|(d, _)| *d)
            .collect();
        for d in dims {
            self.remove_property_dim(d);
        }
    }

    /// Who owns which entity, path and fill among the walls' and the offsets' (built afresh:
    /// callers that ask often cache it by revision).
    pub fn wall_owners(&self) -> Owners {
        let mut out = Owners::default();
        for (&id, o) in self.offsets.iter() {
            for e in o.made.entities() {
                out.of.insert(e, Owner::Offset(id));
            }
        }
        for (&id, s) in self.sweeps.iter() {
            for e in s.made.entities() {
                out.of.insert(e, Owner::Sweep(id));
            }
        }
        for (&id, a) in self.arrays.iter() {
            for e in a.made.entities() {
                out.of.insert(e, Owner::Array(id));
            }
            out.blocks.extend(a.made.blocks.values().map(|i| (*i, id)));
            out.array_fills
                .extend(a.made.fills.values().map(|f| (*f, id)));
        }
        for (&id, w) in self.walls.iter() {
            for e in w.made.entities() {
                out.of.insert(e, Owner::Wall(id));
            }
            for p in w.made.outlines.values() {
                out.paths.insert(*p, id);
            }
            for f in w.made.fills.values() {
                out.fills.insert(*f, id);
            }
            out.centres.insert(w.centre, id);
            if let Some(path) = self.paths.get(&w.centre) {
                for c in &path.curves {
                    out.of.insert(*c, Owner::Centre(id));
                    if let Some(e) = self.entities.get(c) {
                        for p in e.kind.points() {
                            out.of.entry(p).or_insert(Owner::Centre(id));
                        }
                    }
                }
            }
        }
        for (&id, o) in self.openings.iter() {
            for e in o.made.entities() {
                out.of.insert(e, Owner::Opening(id, o.wall));
            }
            // Its jambs (the wall's edges across its cut) pick it too.
            if let Some(w) = self.walls.get(&o.wall) {
                for (k, e) in &w.made.curves {
                    if k.part == crate::Part::Jamb
                        && matches!(k.from, crate::Station::Jamb(x, _) if x == id)
                    {
                        out.of.insert(*e, Owner::Opening(id, o.wall));
                    }
                }
            }
        }
        out
    }

    /// The middle of an opening's cut, as its wall last made it.
    pub fn opening_middle(&self, id: OpeningId) -> Option<DVec2> {
        let made = &self.walls.get(&self.openings.get(&id)?.wall)?.made;
        let jamb = |n: u8| {
            let key = |k: &crate::FaceKey| {
                k.part == crate::Part::Jamb && k.from == crate::Station::Jamb(id, n)
            };
            let (_, e) = made.curves.iter().find(|(k, _)| key(k))?;
            match self.shape(*e)? {
                Shape::Line { a, b } => Some((a + b) / 2.0),
                _ => None,
            }
        };
        Some((jamb(0)? + jamb(1)?) / 2.0)
    }

    /// [`generated_entities`](Self::generated_entities), kept while the drawing's make-up is
    /// the same: a drag asks on every solve, and with thousands of an array's copies making
    /// the set took longer than the rest of the frame.
    pub fn generated(&self) -> std::sync::Arc<std::collections::HashSet<EntityId>> {
        let make_up = self.make_up();
        let Ok(mut kept) = self.generated.0.lock() else {
            return self.generated_entities().into();
        };
        match &*kept {
            Some((of, set)) if *of == make_up => set.clone(),
            _ => {
                let set = std::sync::Arc::new(self.generated_entities());
                *kept = Some((make_up, set.clone()));
                set
            }
        }
    }

    /// The entities walls (and the openings in them), offsets, arrays and sweeps generated:
    /// never solver unknowns.
    pub fn generated_entities(&self) -> std::collections::HashSet<EntityId> {
        self.walls
            .values()
            .flat_map(|w| w.made.entities())
            .chain(self.openings.values().flat_map(|o| o.made.entities()))
            .chain(self.offsets.values().flat_map(|o| o.made.entities()))
            .chain(self.arrays.values().flat_map(|a| a.made.entities()))
            .chain(self.sweeps.values().flat_map(|s| s.made.entities()))
            .collect()
    }

    // ----- Openings ------------------------------------------------------------------------

    pub fn openings(&self) -> impl Iterator<Item = (OpeningId, &Opening)> {
        self.openings.iter().map(|(id, o)| (*id, o))
    }

    pub fn opening(&self, id: OpeningId) -> Option<&Opening> {
        self.openings.get(&id)
    }

    pub fn has_openings(&self) -> bool {
        !self.openings.is_empty()
    }

    pub(super) fn check_opening(&self, o: &Opening) -> Result<(), DocumentError> {
        if !self.walls.contains_key(&o.wall) {
            return Err(DocumentError::Degenerate("opening without its wall"));
        }
        if !(o.width > 0.0 && o.width.is_finite() && o.leaf.is_finite() && o.height.is_finite()) {
            return Err(DocumentError::InvalidValue);
        }
        if !o.sill.as_ref().is_none_or(Amount::is_sill) {
            return Err(DocumentError::InvalidValue);
        }
        let jamb_ok = |v: Option<f64>| v.is_none_or(|v| v.is_finite() && v >= 0.0);
        if !jamb_ok(o.jamb_width) || !jamb_ok(o.jamb_depth) {
            return Err(DocumentError::InvalidValue);
        }
        if let crate::OpeningAt::From { offset, .. } = o.at
            && !offset.is_finite()
        {
            return Err(DocumentError::InvalidValue);
        }
        if let Some(l) = o.layer
            && self.layer(l).is_none()
        {
            return Err(DocumentError::MissingLayer(l));
        }
        Ok(())
    }

    /// Add an opening to a wall. Its cut and symbol are made by the walls' regeneration. It
    /// has the mark it says if no other opening has it (one cut and pasted), else the next of
    /// its kind.
    pub fn add_opening(&mut self, mut o: Opening) -> Result<OpeningId, DocumentError> {
        self.check_opening(&o)?;
        let free = |m: &str| !self.openings.values().any(|x| x.mark.as_deref() == Some(m));
        if !o.mark.as_deref().is_some_and(free) {
            o.mark = Some(self.next_mark(o.kind()));
        }
        self.add_opening_as_marked(o)
    }

    /// The marks openings have.
    pub fn opening_marks(&self) -> std::collections::BTreeSet<String> {
        self.openings
            .values()
            .filter_map(|o| o.mark.clone())
            .collect()
    }

    /// [`Self::add_opening`], with the mark it says or none: for several added together, whose
    /// marks [`Self::settle_marks`] then sees to.
    pub fn add_opening_as_marked(&mut self, o: Opening) -> Result<OpeningId, DocumentError> {
        self.check_opening(&o)?;
        let id = OpeningId(self.next_wall());
        self.touch_key(Key::Opening(id));
        self.openings.insert(id, o);
        Ok(id)
    }

    /// After openings were added together ([`Self::add_opening_as_marked`]): each of `added`
    /// keeps its mark unless one of those there `before` has it, two of them with one mark
    /// included, and only then do the rest get the next ones.
    pub fn settle_marks(
        &mut self,
        added: &[OpeningId],
        before: &std::collections::BTreeSet<String>,
    ) {
        let taken = |o: &Opening| o.mark.as_ref().is_none_or(|m| before.contains(m));
        for id in added {
            let Some(mut o) = self.openings.get(id).filter(|o| taken(o)).cloned() else {
                continue;
            };
            o.mark = Some(self.next_mark(o.kind()));
            let _ = self.set_opening(*id, o);
        }
    }

    /// The mark a new opening of `kind` gets: one on from the highest there is, `D01` first.
    pub fn next_mark(&self, kind: crate::openings::FamilyKind) -> String {
        let letter = kind.letter();
        let number = |m: &str| -> Option<u64> {
            let digits = m.strip_prefix(letter)?;
            let all = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
            // (Not one typed with a number no count comes to.)
            digits.parse().ok().filter(|n| all && *n < 1_000_000)
        };
        let marks = self.openings.values().filter_map(|o| o.mark.as_deref());
        let highest = marks.filter_map(number).max().unwrap_or(0);
        format!("{letter}{:02}", highest + 1)
    }

    /// How many openings have no mark.
    pub fn unmarked_openings(&self) -> usize {
        self.openings.values().filter(|o| o.mark.is_none()).count()
    }

    /// Give every opening without a mark the next of its kind, the oldest first: what a
    /// drawing from before there were marks needs once they are shown.
    pub fn mark_openings(&mut self) {
        let without: Vec<OpeningId> = self
            .openings
            .iter()
            .filter(|(_, o)| o.mark.is_none())
            .map(|(id, _)| *id)
            .collect();
        for id in without {
            let Some(mut o) = self.openings.get(&id).cloned() else {
                continue;
            };
            o.mark = Some(self.next_mark(o.kind()));
            let _ = self.set_opening(id, o);
        }
    }

    /// Insert an opening with a known id (loading a file).
    pub fn insert_opening(&mut self, id: OpeningId, o: Opening) -> Result<(), DocumentError> {
        self.check_opening(&o)?;
        self.next_wall_id = self.next_wall_id.max(id.0 + 1);
        self.touch_key(Key::Opening(id));
        self.openings.insert(id, o);
        Ok(())
    }

    /// Replace an opening's record (where it is, its size and swing, or what it made).
    pub fn set_opening(&mut self, id: OpeningId, o: Opening) -> Result<(), DocumentError> {
        if !self.openings.contains_key(&id) || self.openings.get(&id) == Some(&o) {
            return Ok(());
        }
        self.check_opening(&o)?;
        self.touch_key(Key::Opening(id));
        self.openings.insert(id, o);
        Ok(())
    }

    /// Remove an opening's record. What its symbol made stays, as plain geometry (callers
    /// delete it, or regenerating does).
    pub fn remove_opening(&mut self, id: OpeningId) {
        if self.openings.contains_key(&id) {
            self.touch_key(Key::Opening(id));
            self.openings.remove(&id);
        }
    }

    pub fn property_dims(&self) -> impl Iterator<Item = (PropertyDimId, &PropertyDim)> {
        self.property_dims.iter().map(|(id, d)| (*id, d))
    }

    pub fn property_dim(&self, id: PropertyDimId) -> Option<&PropertyDim> {
        self.property_dims.get(&id)
    }

    pub fn add_property_dim(&mut self, dim: PropertyDim) -> Result<PropertyDimId, DocumentError> {
        let id = PropertyDimId(self.next_wall());
        self.insert_property_dim(id, dim)?;
        Ok(id)
    }

    /// Insert a property dimension with a known id (loading a file).
    pub fn insert_property_dim(
        &mut self,
        id: PropertyDimId,
        dim: PropertyDim,
    ) -> Result<(), DocumentError> {
        let has = match dim.target {
            PropertyRef::WallThickness(w) => self.walls.contains_key(&w),
            PropertyRef::OffsetDistance(x) => self.offsets.contains_key(&x),
            PropertyRef::ArrayRow { array, .. } | PropertyRef::ArrayAngle(array) => {
                (self.arrays.get(&array)).is_some_and(|a| a.layout.has(dim.target))
            }
        };
        if !has {
            return Err(DocumentError::BadName(
                "a property dimension needs its wall, offset or array".into(),
            ));
        }
        if !(dim.along.is_finite() && dim.out.is_finite()) {
            return Err(DocumentError::InvalidValue);
        }
        self.next_wall_id = self.next_wall_id.max(id.0 + 1);
        self.touch_key(Key::PropertyDim(id));
        self.property_dims.insert(id, dim);
        Ok(())
    }

    pub fn set_property_dim(&mut self, id: PropertyDimId, dim: PropertyDim) {
        if self.property_dims.contains_key(&id) && self.property_dims.get(&id) != Some(&dim) {
            self.touch_key(Key::PropertyDim(id));
            self.property_dims.insert(id, dim);
        }
    }

    pub fn remove_property_dim(&mut self, id: PropertyDimId) {
        if self.property_dims.contains_key(&id) {
            self.touch_key(Key::PropertyDim(id));
            self.property_dims.remove(&id);
        }
    }
}
