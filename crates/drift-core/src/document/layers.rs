//! Layers, and each entity's layer, order and appearance.

use super::*;

impl Document {
    /// The layers in draw order, bottom first.
    pub fn layers(&self) -> impl Iterator<Item = (LayerId, &Layer)> {
        let mut layers: Vec<(LayerId, &Layer)> =
            self.layers.iter().map(|(id, l)| (*id, l)).collect();
        layers.sort_by_key(|(id, l)| (l.order, *id));
        layers.into_iter()
    }

    /// Each layer's place in the draw order (0 at the bottom).
    pub fn layer_ranks(&self) -> std::collections::HashMap<LayerId, usize> {
        self.layers()
            .enumerate()
            .map(|(i, (id, _))| (id, i))
            .collect()
    }

    /// Move a layer to `index` in the draw order (0 at the bottom).
    pub fn reorder_layer(&mut self, id: LayerId, index: usize) {
        let mut order: Vec<LayerId> = self.layers().map(|(l, _)| l).collect();
        let Some(from) = order.iter().position(|l| *l == id) else {
            return;
        };
        order.remove(from);
        order.insert(index.min(order.len()), id);
        for (rank, l) in order.into_iter().enumerate() {
            if let Some(mut layer) = self.layers.get(&l).cloned() {
                layer.order = i32::try_from(rank).unwrap_or(i32::MAX);
                self.set_layer(l, layer);
            }
        }
    }

    pub fn layer(&self, id: LayerId) -> Option<&Layer> {
        self.layers.get(&id)
    }

    /// The layer an entity is on (the first layer if its layer is missing).
    #[expect(
        clippy::expect_used,
        reason = "the first layer always exists: Document::new adds it and remove_layer refuses it"
    )]
    pub fn layer_of(&self, entity: EntityId) -> &Layer {
        let id = self.get(entity).map_or(LayerId::DEFAULT, |e| e.layer);
        self.layers
            .get(&id)
            .or_else(|| self.layers.get(&LayerId::DEFAULT))
            .expect("the first layer exists")
    }

    /// Add a layer, on top of the others.
    pub fn add_layer(&mut self, mut layer: Layer) -> LayerId {
        layer.order = self.layers.values().map(|l| l.order + 1).max().unwrap_or(0);
        let id = LayerId(self.next_param());
        self.touch_key(Key::Layer(id));
        self.layers.insert(id, layer);
        id
    }

    /// Add or replace a layer with a given id (when loading, or editing its settings).
    pub fn set_layer(&mut self, id: LayerId, layer: Layer) {
        self.reserve_param(id.0);
        if self.layers.get(&id) != Some(&layer) {
            self.touch_key(Key::Layer(id));
            self.layers.insert(id, layer);
        }
    }

    /// Delete a layer, moving all that is on it (curves, walls, openings, copies, texts, fills
    /// and underlays) to the drawing's first layer, which can't be deleted itself.
    pub fn remove_layer(&mut self, id: LayerId) -> Result<(), DocumentError> {
        if id == LayerId::DEFAULT {
            return Err(DocumentError::BadName(
                "the drawing's first layer can't be deleted".into(),
            ));
        }
        if !self.layers.contains_key(&id) {
            return Err(DocumentError::MissingLayer(id));
        }
        let on: Vec<EntityId> = self
            .entities
            .iter()
            .filter(|(_, e)| e.layer == id)
            .map(|(eid, _)| *eid)
            .collect();
        for e in on {
            self.touch(e);
            if let Some(x) = self.entities.get_mut(&e) {
                x.layer = LayerId::DEFAULT;
            }
        }
        let placed: Vec<InstanceId> = self
            .instances
            .iter()
            .filter(|(_, i)| i.layer == id)
            .map(|(iid, _)| *iid)
            .collect();
        for i in placed {
            self.touch_key(Key::Instance(i));
            if let Some(x) = self.instances.get_mut(&i) {
                x.layer = LayerId::DEFAULT;
            }
            self.follow_copy(i);
        }
        let texts: Vec<TextId> = self
            .texts
            .iter()
            .filter(|(_, t)| t.layer == id)
            .map(|(tid, _)| *tid)
            .collect();
        for t in texts {
            self.touch_key(Key::Text(t));
            if let Some(x) = self.texts.get_mut(&t) {
                x.layer = LayerId::DEFAULT;
            }
        }
        let fills: Vec<FillId> = self
            .fills
            .iter()
            .filter(|(_, f)| f.layer == id)
            .map(|(fid, _)| *fid)
            .collect();
        for f in fills {
            self.touch_key(Key::Fill(f));
            if let Some(x) = self.fills.get_mut(&f) {
                x.layer = LayerId::DEFAULT;
            }
        }
        let walls: Vec<WallId> = self
            .walls
            .iter()
            .filter(|(_, w)| w.layer == id)
            .map(|(wid, _)| *wid)
            .collect();
        for w in walls {
            self.touch_key(Key::Wall(w));
            if let Some(x) = self.walls.get_mut(&w) {
                x.layer = LayerId::DEFAULT;
            }
        }
        let openings: Vec<OpeningId> = self
            .openings
            .iter()
            .filter(|(_, o)| o.layer == Some(id))
            .map(|(oid, _)| *oid)
            .collect();
        for o in openings {
            self.touch_key(Key::Opening(o));
            if let Some(x) = self.openings.get_mut(&o) {
                x.layer = Some(LayerId::DEFAULT);
            }
        }
        let underlays: Vec<UnderlayId> = self
            .underlays
            .iter()
            .filter(|(_, u)| u.layer == Some(id))
            .map(|(uid, _)| *uid)
            .collect();
        for u in underlays {
            self.touch_key(Key::Underlay(u));
            if let Some(x) = self.underlays.get_mut(&u) {
                x.layer = Some(LayerId::DEFAULT);
            }
        }
        let views: Vec<ViewId> = self
            .views
            .iter()
            .filter(|(_, v)| v.hidden_layers.contains(&id) || v.layer_looks.contains_key(&id))
            .map(|(vid, _)| *vid)
            .collect();
        for v in views {
            self.touch_key(Key::View(v));
            if let Some(x) = self.views.get_mut(&v) {
                x.hidden_layers.remove(&id);
                x.layer_looks.remove(&id);
            }
        }
        self.layer_leaves_templates(id);
        if self.current_layer == id {
            self.set_current_layer(LayerId::DEFAULT)?;
        }
        self.touch_key(Key::Layer(id));
        self.layers.remove(&id);
        Ok(())
    }

    pub fn current_layer(&self) -> LayerId {
        self.current_layer
    }

    pub fn set_current_layer(&mut self, id: LayerId) -> Result<(), DocumentError> {
        if !self.layers.contains_key(&id) {
            return Err(DocumentError::MissingLayer(id));
        }
        if self.current_layer != id {
            self.touch_key(Key::CurrentLayer);
            self.current_layer = id;
        }
        Ok(())
    }

    /// Make `id` the current layer without recording it: not an undo step, and not a change
    /// (the revision stays, so the drawing stays saved; Save writes whichever layer is
    /// current then). For the layer of what is picked, made current as it is picked
    /// (drift-releases#19). Undo and Redo of other steps leave it be; a step that changed the
    /// current layer itself puts back the layer it recorded.
    pub fn set_current_layer_unrecorded(&mut self, id: LayerId) -> Result<(), DocumentError> {
        if !self.layers.contains_key(&id) {
            return Err(DocumentError::MissingLayer(id));
        }
        self.current_layer = id;
        Ok(())
    }

    /// Move an entity to a layer.
    pub fn set_entity_layer(&mut self, id: EntityId, layer: LayerId) -> Result<(), DocumentError> {
        if !self.layers.contains_key(&layer) {
            return Err(DocumentError::MissingLayer(layer));
        }
        let e = self.entities.get(&id).ok_or(DocumentError::Missing(id))?;
        if e.layer != layer {
            self.touch(id);
            if let Some(x) = self.entities.get_mut(&id) {
                x.layer = layer;
            }
        }
        Ok(())
    }

    /// Set where an entity stacks on its layer (see [`Entity::order`]).
    pub fn set_order(&mut self, id: EntityId, order: Option<i32>) -> Result<(), DocumentError> {
        let e = self.entities.get(&id).ok_or(DocumentError::Missing(id))?;
        if e.order != order {
            self.touch(id);
            if let Some(x) = self.entities.get_mut(&id) {
                x.order = order;
            }
        }
        Ok(())
    }

    /// Set an entity's appearance overrides.
    pub fn set_appearance(
        &mut self,
        id: EntityId,
        appearance: Appearance,
    ) -> Result<(), DocumentError> {
        let e = self.entities.get(&id).ok_or(DocumentError::Missing(id))?;
        if e.appearance != appearance {
            self.touch(id);
            if let Some(x) = self.entities.get_mut(&id) {
                x.appearance = appearance;
            }
        }
        Ok(())
    }

    /// Give `to` the same line role, layer and appearance as `from` (for copies made by modify
    /// tools).
    pub fn copy_look(&mut self, from: EntityId, to: EntityId) {
        let Some(src) = self.entities.get(&from).copied() else {
            return;
        };
        if let Some(dst) = self.entities.get(&to).copied()
            && (dst.style, dst.layer, dst.appearance, dst.order)
                != (src.style, src.layer, src.appearance, src.order)
        {
            self.touch(to);
            if let Some(x) = self.entities.get_mut(&to) {
                x.style = src.style;
                x.layer = src.layer;
                x.appearance = src.appearance;
                x.order = src.order;
            }
        }
    }

    /// Entities on a locked layer, and the points they use (for the solver to keep fixed).
    pub fn locked_entities(&self) -> BTreeSet<EntityId> {
        let locked: BTreeSet<LayerId> = self
            .layers
            .iter()
            .filter(|(_, l)| l.locked)
            .map(|(id, _)| *id)
            .collect();
        if locked.is_empty() {
            return BTreeSet::new();
        }
        let mut out = BTreeSet::new();
        for (id, e) in &self.entities {
            if locked.contains(&e.layer) {
                out.insert(*id);
                out.extend(e.kind.points());
            }
        }
        out
    }

    /// [`locked_entities`](Self::locked_entities) among `ids`, looking at those alone, not
    /// the whole drawing: what a solve of one part needs. Exact where `ids` is closed under
    /// shared points (as a solve's scope is): a point is locked by the curve on a locked layer
    /// that uses it, and that curve is then among `ids` too. (Each of 2,000 small parts of a
    /// drag beside a locked layer walked the whole drawing for this, #373.)
    pub fn locked_entities_in(
        &self,
        ids: &std::collections::HashSet<EntityId>,
    ) -> BTreeSet<EntityId> {
        let locked: BTreeSet<LayerId> = self
            .layers
            .iter()
            .filter(|(_, l)| l.locked)
            .map(|(id, _)| *id)
            .collect();
        if locked.is_empty() {
            return BTreeSet::new();
        }
        let mut out = BTreeSet::new();
        for &id in ids {
            if let Some(e) = self.entities.get(&id)
                && locked.contains(&e.layer)
            {
                out.insert(id);
                out.extend(e.kind.points().filter(|p| ids.contains(p)));
            }
        }
        out
    }

    /// Geometry that relations read as a constant: a solve takes it where it is and never
    /// moves it, whatever relates to it. The guides of the drawing's links (they follow their
    /// sources, so a relation to one moves only the other side), the curves named by
    /// [`set_constants`](Self::set_constants), and the points they use now, in id order.
    ///
    /// [Held](Self::held_entities) as a locked layer's geometry is, whatever layer it is on.
    /// Unlike that, alone it is nothing to solve, and a relation between two constants is
    /// redundant at best.
    pub fn constants(&self) -> BTreeSet<EntityId> {
        self.constants_of(self.constants.iter().chain(self.links.lines()))
    }

    /// [`constants`](Self::constants) among `ids`, which is closed under shared points (as a
    /// solve's scope is), without going through the drawing's others.
    pub fn constants_in(&self, ids: &std::collections::HashSet<EntityId>) -> BTreeSet<EntityId> {
        if !self.has_constants() {
            return BTreeSet::new();
        }
        self.constants_of(ids.iter().filter(|id| self.is_constant_curve(**id)))
    }

    /// Whether the drawing has any [`constants`](Self::constants).
    pub(super) fn has_constants(&self) -> bool {
        !self.constants.is_empty() || self.links.lines().next().is_some()
    }

    fn is_constant_curve(&self, id: EntityId) -> bool {
        self.constants.contains(&id) || self.links.is_line(id)
    }

    fn constants_of<'a>(&self, curves: impl Iterator<Item = &'a EntityId>) -> BTreeSet<EntityId> {
        let mut out = BTreeSet::new();
        for id in curves {
            if let Some(e) = self.entities.get(id) {
                out.insert(*id);
                out.extend(e.kind.points());
            }
        }
        out
    }

    /// Whether `id` is one of the [`constants`](Self::constants).
    pub fn is_constant(&self, id: EntityId) -> bool {
        self.has_constants()
            && (self.is_constant_curve(id)
                || self
                    .constants
                    .iter()
                    .chain(self.links.lines())
                    .filter_map(|c| self.entities.get(c))
                    .any(|e| e.kind.points().any(|p| p == id)))
    }

    /// Make `curves`, and the points they use, [`constants`](Self::constants) beside the
    /// links' guides, in place of those named so before. For the length of one commit (a 3D
    /// model's views are changed to what its file says, and what is related to them is solved
    /// round that), and for tests of what a constant does: it is neither saved nor undone, so
    /// whoever names some lets go of them again.
    pub fn set_constants(&mut self, curves: impl IntoIterator<Item = EntityId>) {
        let constants: BTreeSet<EntityId> = curves.into_iter().collect();
        if *self.constants == constants {
            return;
        }
        *self.constants = constants;
        // (What the solver makes of the drawing changed, so caches of it must be made again.)
        self.revision += 1;
        self.structure = super::next_structure();
        self.make_up = self.structure;
    }

    /// What stays where it is, whatever is done with what it is related or joined to: the
    /// [locked](Self::locked_entities) geometry and the [`constants`](Self::constants). No
    /// solve moves it, and an edit that would change it is undone.
    pub fn held_entities(&self) -> BTreeSet<EntityId> {
        let mut held = self.locked_entities();
        held.extend(self.constants());
        held
    }

    /// [`held_entities`](Self::held_entities) among `ids`, which is closed under shared points
    /// (see [`locked_entities_in`](Self::locked_entities_in)).
    pub fn held_entities_in(
        &self,
        ids: &std::collections::HashSet<EntityId>,
    ) -> BTreeSet<EntityId> {
        let mut held = self.locked_entities_in(ids);
        held.extend(self.constants_in(ids));
        held
    }

    /// True if the entity's layer is visible.
    pub fn is_visible(&self, id: EntityId) -> bool {
        self.layer_of(id).visible
    }

    // ----- Parameters: units, variables, expressions, variants, measurements -----------------
}
