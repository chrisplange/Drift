//! Blocks in the editor: picking and placing copies, making a block from the selection,
//! exploding copies, editing a block in place, and adding blocks from the library.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use drift_core::{
    Block, BlockId, BlockItem, Bounds, DVec2, EntityId, Fill, FillId, GroupId, Instance,
    InstanceId, PaperSymbol, Shape, SheetAnnotation, TagHost,
};

use crate::editor::Editor;

/// The areas a block's fills fill: those among its curves drawn over its fills, and those
/// among the curves drawn [under](BlockItem::under) them, where the fills that are
/// [under](Fill::under) too find theirs.
#[derive(Clone, Debug, Default)]
pub struct ItemAreas {
    pub over: Vec<drift_geom::regions::Region>,
    pub under: Vec<drift_geom::regions::Region>,
}

impl ItemAreas {
    /// The areas among `items` (those under them only if some are drawn under).
    pub fn of(items: &[BlockItem]) -> Self {
        let regions = |under| drift_geom::regions::regions(&BlockItem::outlines(items, under));
        ItemAreas {
            over: regions(false),
            under: if items.iter().any(|i| i.under) {
                regions(true)
            } else {
                Vec::new()
            },
        }
    }

    /// The areas a fill under them (or one over them) finds its own among.
    pub fn for_fill(&self, under: bool) -> &[drift_geom::regions::Region] {
        if under { &self.under } else { &self.over }
    }

    /// The area `fill` fills.
    pub fn at(&self, fill: &Fill) -> Option<&drift_geom::regions::Region> {
        drift_geom::regions::region_at(self.for_fill(fill.under), fill.seed)
    }
}

/// A block being edited in place: a copy turned into ordinary geometry (in a group that's
/// open, so whatever is drawn joins it) until editing finishes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockEdit {
    pub block: BlockId,
    pub instance: InstanceId,
    pub group: GroupId,
    /// The block is drawn upright where the copy is (not turned, mirrored or scaled as the
    /// copy is), so that what is drawn level is level in the block: relations and dimensions
    /// among its curves are then kept in the block when editing finishes (#607). So for a
    /// parametric block, and for any block edited through a copy that is itself upright.
    pub upright: bool,
}

/// What F2 renames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RenameTarget {
    Block(BlockId),
    Group(GroupId),
}

/// What the Base point tool's click picks the base point of.
#[derive(Clone, Debug, PartialEq)]
pub enum BasePointPick {
    /// The block of this copy: its base point moves there, and every copy stays put.
    Block(InstanceId),
    /// A block made of the selection, with this name.
    Make(String),
}

/// A block-coordinate shape or fill moved by `by` (the block's own coordinates shifted).
fn shifted(by: DVec2) -> Instance {
    Instance::new(BlockId(0), by)
}

/// Move all a block holds by `by` in its own coordinates (its base point goes the other way).
pub(crate) fn shift_block(block: &mut Block, by: DVec2) {
    let shift = shifted(by);
    for item in &mut block.items {
        item.shape = shift.apply_shape(&item.shape);
    }
    for fill in &mut block.fills {
        let layer = fill.layer;
        *fill = shift.apply_fill(fill);
        fill.layer = layer;
    }
    for text in &mut block.texts {
        text.at += by;
    }
    crate::parametric::shift_parametric(block, by);
}

/// What finishing a block edit writes: the block as it now stands, the fills it took in,
/// and the temporary geometry to go. Worked out once from the editor and applied to the
/// drawing (Finish) or to a copy of it (saving mid-edit), so the two are the same.
struct Writeback {
    id: BlockId,
    block: Block,
    filled: Vec<FillId>,
    delete: Vec<EntityId>,
    group: GroupId,
    /// Variables that were the block's alone (it brought them, or they were made while it
    /// was edited): they go with its geometry, unless something else still uses them.
    variables: Vec<drift_core::VariableId>,
    /// Sets of values the block can no longer be drawn with.
    failed: usize,
}

impl Writeback {
    fn apply(self, doc: &mut drift_core::Document) {
        // A copy showing a set the block no longer has shows the block as drawn, and says
        // so: its number may be another set's later.
        let lost: Vec<(InstanceId, Instance)> = doc
            .instances()
            .filter(|(_, i)| {
                i.block == self.id
                    && i.set != drift_core::blocks::AS_DRAWN
                    && !self.block.sets.contains_key(&i.set)
            })
            .map(|(id, i)| (id, *i))
            .collect();
        for (id, mut i) in lost {
            i.set = drift_core::blocks::AS_DRAWN;
            let _ = doc.set_instance(id, i);
        }
        doc.set_block(self.id, self.block);
        for f in self.filled {
            doc.remove_fill(f);
        }
        // (Offsets, walls and openings go with what they're made of.)
        doc.delete(self.delete);
        doc.remove_group(self.group);
        drop_unused_variables(doc, &self.variables);
    }
}

/// Remove those of `variables` that nothing in the drawing uses (one that another of them
/// uses goes once that one has gone).
fn drop_unused_variables(doc: &mut drift_core::Document, variables: &[drift_core::VariableId]) {
    for _ in 0..variables.len() {
        for v in variables {
            // (An option's value for it is a use too: removing the variable would drop it.)
            let in_an_option = doc.variants().any(|(_, o)| o.values.contains_key(v));
            if doc.variable(*v).is_some() && !in_an_option && doc.users_of_variable(*v).is_empty() {
                let _ = doc.remove_variable(*v);
            }
        }
    }
}

/// The order, on each layer, that the curves under the fills of the copies being made into
/// geometry take (their fills the next): one for all made together, so one copy's curves
/// don't come up over another's fill.
type Levels = BTreeMap<drift_core::LayerId, i32>;

/// Whether two blocks are drawn with the same curves, one for one, wherever each is: a door
/// in two widths.
fn same_curves(a: &Block, b: &Block) -> bool {
    let kind = std::mem::discriminant::<Shape>;
    a.items.len() == b.items.len()
        && (a.items.iter().zip(&b.items).enumerate())
            .all(|(k, (x, y))| kind(&x.shape) == kind(&y.shape) && a.curve_id(k) == b.curve_id(k))
}

impl Editor {
    /// A copy's extent in the world (worked out for every copy at once, and kept while the
    /// document's structure is unchanged: hover and snapping ask for them all each move).
    pub fn instance_bounds(&self, id: InstanceId) -> Bounds {
        let structure = self.doc.structure();
        if let Some((s, all)) = &*self.instance_bounds_cache.borrow()
            && *s == structure
        {
            return all.get(&id).copied().unwrap_or(Bounds::EMPTY);
        }
        let all: std::collections::HashMap<InstanceId, Bounds> = self
            .doc
            .instances()
            .map(|(i, _)| {
                let mut b = Bounds::EMPTY;
                for item in self.doc.instance_shown(i) {
                    let s = item.shape.bounds();
                    b.include(s.min);
                    b.include(s.max);
                }
                // (Its text is part of what it shows: a copy of text alone is picked by it.)
                for (_, shapes) in self.instance_text_outlines(i) {
                    for s in shapes {
                        let s = s.bounds();
                        b.include(s.min);
                        b.include(s.max);
                    }
                }
                // (A copy whose values hide all of it keeps the box of what it hides, so
                // it can still be picked and its values changed.)
                if b.is_empty() {
                    for item in self.doc.instance_items(i) {
                        let s = item.shape.bounds();
                        b.include(s.min);
                        b.include(s.max);
                    }
                }
                (i, b)
            })
            .collect();
        let b = all.get(&id).copied().unwrap_or(Bounds::EMPTY);
        *self.instance_bounds_cache.borrow_mut() = Some((structure, std::rc::Rc::new(all)));
        b
    }

    /// The nearest snap point of a copy of a block within `tol` of `p`: its box's corners,
    /// edge middles and centre, its insertion point, and its curves' ends, middles and
    /// centres. Copies `exclude` names are passed over, and so is any copy whose box is
    /// further than `tol` from `p` (but for its insertion point, which can be off the box). Only the snap kinds turned on count: one turned off gives
    /// way to the next best that is on.
    pub fn block_snap(
        &self,
        p: DVec2,
        tol: f64,
        exclude: impl Fn(InstanceId) -> bool,
    ) -> Option<drift_geom::Snap> {
        use drift_geom::{Snap, SnapKind};
        let editing = self.block_edit.map(|e| e.instance);
        let kinds = self.prefs.snap_kinds;
        let mut best: Option<(Snap, f64)> = None;
        let mut offer = |at: DVec2, kind: SnapKind| {
            let d = at.distance(p);
            if d <= tol
                && kinds.has(kind)
                && best
                    .as_ref()
                    .is_none_or(|(b, bd)| (kind.priority(), d) < (b.kind.priority(), *bd))
            {
                best = Some((
                    Snap {
                        at,
                        kind,
                        entity: None,
                    },
                    d,
                ));
            }
        };
        for (id, copy) in self.doc.instances() {
            if Some(id) == editing
                || exclude(id)
                || !self.instance_visible(copy)
                || !self.instance_snappable(copy)
            {
                continue;
            }
            let b = self.instance_bounds(id);
            if b.is_empty()
                || p.x < b.min.x - tol
                || p.x > b.max.x + tol
                || p.y < b.min.y - tol
                || p.y > b.max.y + tol
            {
                // (The insertion point can be off the box.)
                offer(copy.at, SnapKind::Point);
                continue;
            }
            // The box: corners, the middles of its sides, its centre.
            let (lo, hi, c) = (b.min, b.max, b.center());
            for corner in [lo, DVec2::new(hi.x, lo.y), hi, DVec2::new(lo.x, hi.y)] {
                offer(corner, SnapKind::Endpoint);
            }
            for mid in [
                DVec2::new(c.x, lo.y),
                DVec2::new(hi.x, c.y),
                DVec2::new(c.x, hi.y),
                DVec2::new(lo.x, c.y),
            ] {
                offer(mid, SnapKind::Midpoint);
            }
            offer(c, SnapKind::Center);
            offer(copy.at, SnapKind::Point);
            // Its own geometry.
            for item in self.doc.instance_shown(id) {
                match item.shape {
                    Shape::Line { a, b } => {
                        offer(a, SnapKind::Endpoint);
                        offer(b, SnapKind::Endpoint);
                        offer((a + b) * 0.5, SnapKind::Midpoint);
                    }
                    Shape::Arc {
                        center,
                        radius,
                        start,
                        sweep,
                    } => {
                        offer(center, SnapKind::Center);
                        offer(
                            center + DVec2::from_angle(start) * radius,
                            SnapKind::Endpoint,
                        );
                        offer(
                            center + DVec2::from_angle(start + sweep) * radius,
                            SnapKind::Endpoint,
                        );
                    }
                    Shape::Circle { center, .. } => offer(center, SnapKind::Center),
                    Shape::Bezier { p: q } => {
                        offer(q[0], SnapKind::Endpoint);
                        offer(q[3], SnapKind::Endpoint);
                    }
                    Shape::Point(q) => offer(q, SnapKind::Point),
                    _ => {}
                }
            }
        }
        best.map(|(s, _)| s)
    }

    pub(crate) fn instance_snappable(&self, i: &Instance) -> bool {
        self.doc.layer(i.layer).is_none_or(|l| l.snappable)
    }

    pub(crate) fn instance_visible(&self, i: &Instance) -> bool {
        self.doc.layer(i.layer).is_none_or(|l| l.visible)
    }

    /// The copy under `p`: one of its curves within `tol`, or else the smallest copy whose
    /// outline contains `p`. Locked layers and the copy being edited are skipped.
    pub fn instance_at(&self, p: DVec2, tol: f64) -> Option<InstanceId> {
        let editing = self.block_edit.map(|e| e.instance);
        let candidates: Vec<(InstanceId, Instance)> = self
            .doc
            .instances()
            .filter(|(id, i)| {
                Some(*id) != editing
                    && self.instance_visible(i)
                    && self.doc.layer(i.layer).is_none_or(|l| !l.locked)
            })
            .map(|(id, i)| (id, *i))
            .collect();
        // (A copy's curves are looked at only when `p` is near its box.)
        let near_box = |id: InstanceId| {
            let b = self.instance_bounds(id);
            !b.is_empty()
                && p.x >= b.min.x - tol
                && p.x <= b.max.x + tol
                && p.y >= b.min.y - tol
                && p.y <= b.max.y + tol
        };
        let on_edge = candidates.iter().rev().find(|(id, _)| {
            near_box(*id)
                && self
                    .doc
                    .instance_shown(*id)
                    .iter()
                    .any(|item| drift_geom::distance(&item.shape, p) <= tol)
        });
        if let Some((id, _)) = on_edge {
            return Some(*id);
        }
        candidates
            .iter()
            .map(|(id, _)| (*id, self.instance_bounds(*id)))
            .filter(|(_, b)| p.x >= b.min.x && p.x <= b.max.x && p.y >= b.min.y && p.y <= b.max.y)
            .min_by(|a, b| {
                let area = |b: &Bounds| (b.max - b.min).x * (b.max - b.min).y;
                area(&a.1).total_cmp(&area(&b.1))
            })
            .map(|(id, _)| id)
    }

    /// Copies inside a selection box (all of a copy inside it, or any part for a crossing box).
    /// Copies on hidden or locked layers are left out.
    pub fn instances_in(&self, rect: &Bounds, crossing: bool) -> Vec<InstanceId> {
        self.instances_in_area(&drift_geom::SelectArea::Rect(*rect), crossing)
    }

    /// Copies in a selection box or lasso, by their boxes as [`Self::instances_in`].
    pub fn instances_in_area(
        &self,
        area: &drift_geom::SelectArea,
        crossing: bool,
    ) -> Vec<InstanceId> {
        self.doc
            .instances()
            .filter(|(_, i)| {
                self.doc
                    .layer(i.layer)
                    .is_none_or(|l| l.visible && !l.locked)
            })
            .map(|(id, _)| id)
            .filter(|id| area.takes_bounds(&self.instance_bounds(*id), crossing))
            .collect()
    }

    /// Make a block from the selection and put a copy where the geometry was (the selection
    /// becomes that copy). The base point is the centre of the selection.
    #[cfg(any(test, feature = "test-support"))]
    pub fn make_block(&mut self, name: &str) -> Result<InstanceId, String> {
        self.make_block_at(name, None)
    }

    /// Whether [`make_block_at`](Self::make_block_at) would work: something is picked and the
    /// name is free.
    pub fn check_make_block(&self, name: &str) -> Result<(), String> {
        self.block_source(name).map(|_| ())
    }

    /// The curves a block made now would hold, their extent, and its name.
    fn block_source(&self, name: &str) -> Result<(Vec<EntityId>, Bounds, String), String> {
        // (Its copy would be the edited block's curves again: a block holds no copies.)
        if self.block_edit.is_some() {
            return Err("Finish editing the block first".into());
        }
        let referenced = self.points_of_curves(&self.selection);
        // Walls go in exploded: their faces (and poché), not their centrelines.
        let walls = self.selected_walls();
        let centrelines: std::collections::BTreeSet<EntityId> =
            walls.iter().flat_map(|w| self.wall_curves(*w)).collect();
        let mut ids: Vec<EntityId> = self
            .selection
            .iter()
            .copied()
            .filter(|id| !referenced.contains(id) && !centrelines.contains(id))
            .collect();
        for w in &walls {
            if let Some(wall) = self.doc.wall(*w) {
                ids.extend(wall.made.curves.values().copied());
            }
        }
        let mut bounds = Bounds::EMPTY;
        for id in &ids {
            if let Some(s) = self.doc.shape(*id) {
                let b = s.bounds();
                bounds.include(b.min);
                bounds.include(b.max);
            }
        }
        if ids.is_empty() || bounds.is_empty() {
            return Err("Select the geometry to make into a block".into());
        }
        if let Some(why) = self.array_in_the_way(ids.iter().copied()) {
            return Err(why.into());
        }
        let name = name.trim();
        let name = if name.is_empty() {
            format!("Block {}", self.doc.blocks().count() + 1)
        } else {
            name.to_owned()
        };
        if self.doc.block_named(&name).is_some() {
            return Err(format!("There is already a block called {name}"));
        }
        Ok((ids, bounds, name))
    }

    /// Make a block from the selection, with its base point at `base` (a world point), or
    /// the centre of the selection.
    pub fn make_block_at(&mut self, name: &str, base: Option<DVec2>) -> Result<InstanceId, String> {
        self.make_block_labelled(name, base, "Make block")
    }

    fn make_block_labelled(
        &mut self,
        name: &str,
        base: Option<DVec2>,
        label: &str,
    ) -> Result<InstanceId, String> {
        let (ids, bounds, name) = self.block_source(name)?;
        let centrelines: Vec<EntityId> = self
            .selected_walls()
            .into_iter()
            .flat_map(|w| self.wall_curves(w))
            .collect();
        let base = base.unwrap_or_else(|| bounds.center());
        let place = shifted(base);
        let layer = self.doc.get(ids[0]).map(|e| e.layer).unwrap_or_default();
        let same_layer = ids
            .iter()
            .all(|id| self.doc.get(*id).is_some_and(|e| e.layer == layer));
        let curves: BTreeSet<EntityId> = ids.iter().copied().collect();
        let (mut fills, filled) = self.capture_fills(&curves, &place);
        let under = self.curves_under(&ids, &filled);
        self.mark_fills_under(&mut fills, &filled, &under);
        let items: Vec<BlockItem> = ids
            .iter()
            .filter_map(|id| {
                let e = self.doc.get(*id)?;
                let shape = self.doc.shape(*id)?;
                Some(BlockItem {
                    hidden: false,
                    shape: place.invert_shape(&shape),
                    style: e.style,
                    appearance: e.appearance,
                    under: under.contains(id),
                })
            })
            .collect();
        // The relations and dimensions among the curves go into the block with them, and the
        // variables those use (#607): the block can then be drawn with other values.
        let (items, sketch, variables) = match self.sketch_of(&curves, base, None, &mut fills) {
            Some((sketch, used, moved)) => {
                // (Curve for curve with the picked ones.)
                let under = under.iter().filter_map(|id| moved.get(id).copied());
                let mut drawn = crate::parametric::sketch_items_over(&sketch, &under.collect());
                crate::parametric::hide(&sketch, &mut drawn, &mut fills);
                (drawn, Some(sketch.into()), used.into_iter().collect())
            }
            None => (items, None, Vec::new()),
        };
        self.doc.begin();
        let block = self.doc.add_block(Block {
            name,
            items,
            fills,
            profile: false,
            sketch,
            ..Default::default()
        });
        for f in filled {
            self.doc.remove_fill(f);
        }
        self.doc.delete(ids);
        // (The walls go with their centrelines.)
        self.doc.delete(centrelines);
        // (A variable only the block's dimensions used is the block's now.)
        drop_unused_variables(&mut self.doc, &variables);
        let id = self
            .doc
            .add_instance(Instance::new(block, base))
            .map_err(|e| e.to_string())?;
        if same_layer && let Some(mut i) = self.doc.instance(id).copied() {
            i.layer = layer;
            let _ = self.doc.set_instance(id, i);
        }
        self.commit(label);
        self.selection.clear();
        self.selected_instances = [id].into();
        Ok(id)
    }

    /// `name`, or `name 2`, `name 3`… if a block already has it. The drawing has finitely
    /// many blocks, so one of the names is free and the loop ends.
    pub(crate) fn free_block_name(&self, name: &str) -> String {
        let name = name.trim();
        let mut n = 1;
        loop {
            let candidate = if n == 1 {
                name.to_owned()
            } else {
                format!("{name} {n}")
            };
            if self.doc.block_named(&candidate).is_none() {
                return candidate;
            }
            n += 1;
        }
    }

    /// Make a block from a group (one undo step): named after the group, with its base point
    /// at the group's centre, and its fills. A copy takes the group's place, picked.
    pub fn block_from_group(&mut self, group: GroupId) -> Result<InstanceId, String> {
        if self.block_edit.is_some() {
            return Err("Finish editing the block first".into());
        }
        let g = self.doc.group(group).cloned().ok_or("That group is gone")?;
        let name = self.free_block_name(&g.name);
        let (selection, open) = (self.selection.clone(), self.open_group);
        self.selection = g.members;
        self.open_group = None;
        let made = self.make_block_labelled(&name, None, "Make block from group");
        if made.is_err() {
            (self.selection, self.open_group) = (selection, open);
        }
        made
    }

    /// The group the picks are, if they are all of one group (the picked group, or the
    /// one being edited).
    pub fn convertible_group(&self) -> Option<GroupId> {
        self.selected_group().or_else(|| {
            let g = self.open_group?;
            (self.selection.is_empty() && self.block_edit.is_none()).then_some(g)
        })
    }

    /// Turn the picked block copies back into geometry, each copy a group named after its
    /// block (one undo step). The groups' members are picked afterwards.
    pub fn explode_to_groups(&mut self) -> Vec<GroupId> {
        let copies: Vec<InstanceId> = self.selected_instances.iter().copied().collect();
        if copies.is_empty() {
            return Vec::new();
        }
        self.doc.begin();
        self.let_go_of_arrays(&copies);
        let mut groups = Vec::new();
        let mut picked = BTreeSet::new();
        let mut levels = Levels::new();
        for id in copies {
            let Some(name) = self
                .doc
                .instance(id)
                .and_then(|i| self.doc.block(i.block))
                .map(|b| b.name.clone())
            else {
                continue;
            };
            let created = self.explode_copy(id, &mut levels);
            let referenced = self.points_of_curves(&created);
            let members: BTreeSet<EntityId> = created
                .into_iter()
                .filter(|e| !referenced.contains(e))
                .collect();
            if let Ok(g) = self.doc.add_group(drift_core::Group {
                name,
                members: members.clone(),
            }) {
                groups.push(g);
            }
            picked.extend(members);
        }
        self.commit("Explode to group");
        self.selected_instances.clear();
        self.open_group = None;
        self.selection = picked;
        groups
    }

    /// Move the base point of `instance`'s block to `world` (a point on the drawing, where
    /// that copy is): the block's curves and fills shift in its own coordinates, and every
    /// copy's insertion point moves so that nothing moves on the drawing. One undo step.
    pub fn set_base_point(&mut self, instance: InstanceId, world: DVec2) -> Result<(), String> {
        let copy = self
            .doc
            .instance(instance)
            .copied()
            .ok_or("That copy is gone")?;
        let mut block = self
            .doc
            .block(copy.block)
            .cloned()
            .ok_or("That block is gone")?;
        if let Some(why) = self.linked_refusal(copy.block) {
            return Err(why);
        }
        // While the block is edited upright through a copy that is turned, mirrored or scaled,
        // what is on the drawing isn't where that copy puts it: a point picked there is not
        // a point of the copy.
        if self
            .block_edit
            .is_some_and(|e| e.block == copy.block && e.upright && !Self::is_upright(&copy))
        {
            return Err(
                "Finish editing to move the base point: this copy is turned, mirrored or scaled"
                    .into(),
            );
        }
        // The new base point in the block's coordinates.
        let q = copy.invert(world);
        if q.length() <= drift_core::tolerance::same(world.abs().max_element()) {
            return Ok(());
        }
        shift_block(&mut block, -q);
        let copies: Vec<(InstanceId, Instance)> = self
            .doc
            .instances()
            .filter(|(_, i)| i.block == copy.block)
            .map(|(id, i)| (id, *i))
            .collect();
        self.doc.begin();
        self.doc.set_block(copy.block, block);
        for (id, i) in copies {
            let at = i.apply(q);
            let _ = self.doc.set_instance(id, Instance { at, ..i });
        }
        // (Leaders to spots on them are kept by the block's coordinates.)
        let of = |h: Option<TagHost>| {
            matches!(h, Some(TagHost::Copy(i))
                if self.doc.instance(i).is_some_and(|i| i.block == copy.block))
        };
        let mut sheets: Vec<_> = self
            .doc
            .sheets()
            .filter(|(_, s)| {
                s.annotations
                    .values()
                    .any(|a| a.hosts().any(|h| of(Some(h))))
            })
            .map(|(id, s)| (id, s.clone()))
            .collect();
        for (_, s) in &mut sheets {
            for a in s.annotations.values_mut() {
                if let SheetAnnotation::Note { leaders, .. } = a {
                    for l in leaders.iter_mut().filter(|l| of(l.host)) {
                        l.spot = l.spot.map(|p| p - q);
                    }
                }
            }
        }
        for (id, s) in sheets {
            self.doc.set_sheet(id, s);
        }
        // Its symbols on sheets stay where they are on the paper too.
        let symbols: Vec<_> = self
            .doc
            .sheets()
            .flat_map(|(sheet, s)| s.annotations.iter().map(move |(id, a)| (sheet, *id, a)))
            .filter_map(|(sheet, id, a)| match *a {
                SheetAnnotation::Symbol {
                    what: what @ PaperSymbol::Block { block, scale },
                    at,
                    angle,
                } if block == copy.block => {
                    let at = at + drift_core::blocks::exact_rotor(angle).rotate(q * scale);
                    Some((sheet, id, SheetAnnotation::Symbol { what, at, angle }))
                }
                _ => None,
            })
            .collect();
        for (sheet, id, a) in symbols {
            let _ = self.doc.set_sheet_annotation(sheet, id, a);
        }
        self.commit("Set base point");
        Ok(())
    }

    /// The middle of `instance`'s block, on the drawing (where Set base point's Enter puts
    /// it).
    pub fn block_centre(&self, instance: InstanceId) -> Option<DVec2> {
        let copy = self.doc.instance(instance)?;
        // (A block being edited is on the drawing as drawn, whatever values the copy shows.)
        let set = match self.block_edit {
            Some(e) if e.block == copy.block && e.upright => drift_core::blocks::AS_DRAWN,
            _ => copy.set,
        };
        let b = self.doc.block(copy.block)?.bounds_of(set);
        (!b.is_empty()).then(|| copy.apply(b.center()))
    }

    /// Where the base point shows as a cross: on the copy being edited in place, or the copy
    /// whose base point is being picked.
    pub fn base_point_cross(&self, picking: bool) -> Option<DVec2> {
        let copy = match (&self.base_point_pick, self.block_edit) {
            (Some(BasePointPick::Block(id)), _) if picking => *id,
            (_, Some(edit)) => edit.instance,
            _ => return None,
        };
        self.doc.instance(copy).map(|i| i.at)
    }

    /// Place a copy of a block (one undo step), picking it.
    pub fn place_instance(&mut self, block: BlockId, at: DVec2, angle: f64, mirror: bool) {
        self.place_copy(block, drift_core::blocks::AS_DRAWN, at, angle, mirror);
    }

    /// Place a copy of a block showing one of its types (`set`; the block as drawn when it
    /// has no such set).
    pub fn place_copy(&mut self, block: BlockId, set: u32, at: DVec2, angle: f64, mirror: bool) {
        let mut i = Instance::new(block, at);
        i.angle = angle;
        i.mirror = mirror;
        if self
            .doc
            .block(block)
            .is_some_and(|b| b.sets.contains_key(&set))
        {
            i.set = set;
        }
        self.doc.begin();
        match self.doc.add_instance(i) {
            Ok(id) => {
                self.commit("Place block");
                self.selection.clear();
                self.pick_made_copies([id]);
            }
            Err(e) => {
                self.doc.rollback();
                self.out.notice = Some(e.to_string());
            }
        }
    }

    /// Turn a copy into entities (inside the caller's transaction): what dimensions measured
    /// on it they measure on those.
    fn explode_copy(&mut self, id: InstanceId, levels: &mut Levels) -> Vec<EntityId> {
        let (made_from, fills) = self.add_copy_geometry(id, levels);
        self.doc.measure_exploded(id, &made_from);
        let curves = made_from.iter().flatten().filter(|e| {
            let e = self.doc.get(**e);
            e.is_some_and(|e| !e.kind.is_point())
        });
        let curves = curves.map(|e| drift_core::ViewThing::Curve(*e));
        let fills = fills.into_iter().map(drift_core::ViewThing::Fill);
        let mut pieces: Vec<_> = curves.chain(fills).collect();
        // Its text becomes text of the drawing, where the copy showed it.
        for text in self.doc.instance_texts(id) {
            let made = self.doc.add_text(text.clone());
            // (Added, a text goes on the current layer: this one is on the copy's.)
            self.doc.set_text(made, text);
            pieces.push(drift_core::ViewThing::Text(made));
        }
        self.doc
            .carry_thing(drift_core::ViewThing::Copy(id), &pieces);
        self.doc.remove_instance(id);
        made_from.into_iter().flatten().collect()
    }

    /// Turn a copy's curves into entities (inside the caller's transaction), curve for curve
    /// (none for one that collapses). Ends that meet share a point, so outlines stay
    /// connected.
    fn add_copy_geometry(
        &mut self,
        id: InstanceId,
        levels: &mut Levels,
    ) -> (Vec<Option<EntityId>>, Vec<FillId>) {
        let Some(layer) = self.doc.instance(id).map(|i| i.layer) else {
            return Default::default();
        };
        let mut points: Vec<(DVec2, EntityId)> = Vec::new();
        let mut point = |doc: &mut drift_core::Document, p: DVec2| -> EntityId {
            let tol = drift_core::tolerance::same(p.abs().max_element());
            if let Some((_, id)) = points.iter().find(|(q, _)| q.distance(p) <= tol) {
                return *id;
            }
            let id = doc.add_point(p);
            points.push((p, id));
            id
        };
        let items = self.doc.instance_items(id);
        let mut made_from = vec![None; items.len()];
        // (What the copy's values hide isn't drawn, so it makes nothing.)
        for (k, item) in items.iter().enumerate().filter(|(_, i)| !i.hidden) {
            let made = match item.shape {
                Shape::Point(p) => Some(point(&mut self.doc, p)),
                Shape::Line { a, b } => {
                    let (pa, pb) = (point(&mut self.doc, a), point(&mut self.doc, b));
                    self.doc.add_line(pa, pb).ok()
                }
                Shape::Circle { center, radius } => {
                    let c = point(&mut self.doc, center);
                    self.doc.add_circle(c, radius).ok()
                }
                Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => {
                    let c = point(&mut self.doc, center);
                    let s = point(&mut self.doc, center + DVec2::from_angle(start) * radius);
                    let e = point(
                        &mut self.doc,
                        center + DVec2::from_angle(start + sweep) * radius,
                    );
                    self.doc.add_arc(c, s, e).ok()
                }
                Shape::Ellipse {
                    center,
                    major,
                    minor,
                    start,
                    sweep,
                } => {
                    let (axes, ends) =
                        drift_core::shape::ellipse_handles(center, major, minor, start, sweep);
                    let [c, m, n] = axes.map(|q| point(&mut self.doc, q));
                    match ends {
                        Some([s, e]) => {
                            let (s, e) = (point(&mut self.doc, s), point(&mut self.doc, e));
                            self.doc.add_ellipse_arc(c, m, n, s, e).ok()
                        }
                        None => self.doc.add_ellipse(c, m, n).ok(),
                    }
                }
                Shape::Bezier { p } => {
                    let [a, c1, c2, b] = p.map(|q| point(&mut self.doc, q));
                    self.doc.add_bezier(a, c1, c2, b).ok()
                }
            };
            if let Some(e) = made {
                let _ = self.doc.set_entity_layer(e, layer);
                self.doc.set_style(e, item.style);
                let _ = self.doc.set_appearance(e, item.appearance);
                made_from[k] = Some(e);
            }
        }
        let fills = self.add_copy_fills(id, &items, &made_from, levels);
        (made_from, fills)
    }

    /// Fill what a copy's fills fill, now that its curves are entities (`made_from[k]` is
    /// the entity the copy's `k`th curve became).
    fn add_copy_fills(
        &mut self,
        id: InstanceId,
        items: &[BlockItem],
        made_from: &[Option<EntityId>],
        levels: &mut Levels,
    ) -> Vec<FillId> {
        let Some(copy) = self.doc.instance(id).copied() else {
            return Vec::new();
        };
        // (Plain geometry: nothing shows or hides it.)
        let fills: Vec<Fill> = self
            .doc
            .drawn_block(&copy)
            .map(|(_, fills)| fills.to_vec())
            .unwrap_or_default()
            .into_iter()
            .map(|f| Fill { shown: None, ..f })
            .collect();
        self.add_fills_of(&copy, &fills, items, made_from, levels)
    }

    /// Fill what a block's `fills` fill, placed as `copy`, now that its curves (`items`, in
    /// the world) are entities (`made_from[k]` is the entity the `k`th became). The fills made.
    fn add_fills_of(
        &mut self,
        copy: &Instance,
        fills: &[Fill],
        items: &[BlockItem],
        made_from: &[Option<EntityId>],
        levels: &mut Levels,
    ) -> Vec<FillId> {
        let mut made = Vec::new();
        if fills.is_empty() {
            return made;
        }
        let areas = ItemAreas::of(items);
        // Curves drawn under the block's fills stack the same way on the layer: over the
        // fills already there, with the block's fills over them.
        let beneath: Vec<EntityId> = items
            .iter()
            .zip(made_from)
            .filter(|(item, _)| item.under)
            .filter_map(|(_, curve)| *curve)
            .collect();
        let under_at = (!beneath.is_empty()).then(|| {
            *levels.entry(copy.layer).or_insert_with(|| {
                self.doc
                    .fills()
                    .filter(|(_, f)| f.layer == copy.layer)
                    .map(|(_, f)| f.order)
                    .fold(0, i32::max)
            })
        });
        if let Some(at) = under_at {
            for id in beneath {
                let _ = self.doc.set_order(id, Some(at));
            }
        }
        for f in fills.iter().filter(|f| !f.hidden) {
            let mut fill = copy.apply_fill(f);
            let Some(region) = areas.at(&fill) else {
                continue;
            };
            let mut boundary: Vec<EntityId> = region
                .outer
                .curves()
                .into_iter()
                .filter_map(|i| made_from.get(i).copied().flatten())
                .collect();
            boundary.sort_unstable();
            boundary.dedup();
            if boundary.is_empty() {
                continue;
            }
            fill.boundary = boundary;
            // A shape's fill (the block keeps its old path id as a mark) fills the shape the
            // curves make again, as a path of their own.
            fill.path = None;
            if f.path.is_some() {
                let mut curves: Vec<EntityId> = Vec::new();
                for e in region
                    .outer
                    .curves()
                    .into_iter()
                    .filter_map(|i| made_from.get(i).copied().flatten())
                {
                    if !curves.contains(&e) {
                        curves.push(e);
                    }
                }
                fill.path = self
                    .doc
                    .add_path(drift_core::Path {
                        curves,
                        closed: true,
                    })
                    .ok();
            }
            let fid = self.doc.add_fill(fill.clone());
            made.push(fid);
            // On the copy's layer, over what is there.
            if let Some(mut added) = self.doc.fill(fid).cloned() {
                added.layer = copy.layer;
                // (One under the curves under the fills goes beneath them, at their order.)
                if let Some(at) = under_at {
                    added.order = if f.under { at } else { at.saturating_add(1) };
                }
                self.doc.set_fill(fid, added);
            }
        }
        made
    }

    /// The fills of areas that `curves` enclose (each whose outline is all among them), in
    /// block coordinates for a copy placed as `place`, bottom first; and those fills.
    fn capture_fills(
        &mut self,
        curves: &BTreeSet<EntityId>,
        place: &Instance,
    ) -> (Vec<Fill>, Vec<FillId>) {
        let shapes = self.fill_shapes();
        let mut fills = Vec::new();
        let mut ids = Vec::new();
        for id in self.fills_in_order() {
            let (Some(fill), Some(shape)) = (self.doc.fill(id), shapes.get(&id)) else {
                continue;
            };
            if shape.lost
                || fill.boundary.is_empty()
                || !fill.boundary.iter().all(|e| curves.contains(e))
            {
                continue;
            }
            let mut f = fill.clone();
            f.seed = crate::editor::interior_point(&shape.region, fill.seed);
            fills.push(place.invert_fill(&f));
            ids.push(id);
        }
        (fills, ids)
    }

    /// Those of `curves` that stack beneath one of `fills` on their layer that they don't
    /// outline: what a block made of them draws [`under`](BlockItem::under) its fills. (A
    /// fill they outline beneath it is then [under](Fill::under) too.)
    fn curves_under(&self, curves: &[EntityId], fills: &[FillId]) -> BTreeSet<EntityId> {
        let fills: Vec<&Fill> = fills.iter().filter_map(|f| self.doc.fill(*f)).collect();
        if fills.is_empty() {
            return BTreeSet::new();
        }
        curves
            .iter()
            .copied()
            .filter(|id| {
                self.doc.get(*id).is_some_and(|e| {
                    e.order.is_some_and(|o| {
                        fills
                            .iter()
                            .any(|f| f.layer == e.layer && f.order > o && !f.boundary.contains(id))
                    })
                })
            })
            .collect()
    }

    /// Mark [under](Fill::under) those of a block's `fills` (made of the drawing's `filled`,
    /// one for one) whose outline is all among the curves `under` the others.
    fn mark_fills_under(&self, fills: &mut [Fill], filled: &[FillId], under: &BTreeSet<EntityId>) {
        for (fill, id) in fills.iter_mut().zip(filled) {
            fill.under = !under.is_empty()
                && self.doc.fill(*id).is_some_and(|f| {
                    !f.boundary.is_empty() && f.boundary.iter().all(|c| under.contains(c))
                });
        }
    }

    /// Replace the picked copies with ordinary geometry (picked afterwards).
    pub fn explode_selected(&mut self) {
        let copies: Vec<InstanceId> = self.selected_instances.iter().copied().collect();
        if copies.is_empty() {
            // (Picked walls explode into plain geometry.)
            let walls: Vec<drift_core::WallId> = self.selected_walls().into_iter().collect();
            self.explode_walls(&walls);
            return;
        }
        self.doc.begin();
        self.let_go_of_arrays(&copies);
        let mut created = Vec::new();
        let mut levels = Levels::new();
        for id in copies {
            created.extend(self.explode_copy(id, &mut levels));
        }
        self.commit("Explode");
        self.selected_instances.clear();
        self.selection = created.into_iter().collect();
    }

    /// Inside a block edit, the copies the open transaction made become the block's own
    /// curves (a block holds no copies, so none can hold itself), in the same step; and a
    /// text made there is said to stay in the drawing (#318).
    pub(crate) fn explode_copies_in_block_edit(&mut self) {
        self.exploded.clear();
        if self.block_edit.is_none() || self.edit_group().is_none() {
            return;
        }
        let copies = self.doc.instances_created_in_transaction();
        let mut levels = Levels::new();
        for id in &copies {
            let curves = self.explode_copy(*id, &mut levels);
            self.exploded.insert(*id, curves);
        }
        if !copies.is_empty() {
            self.out
                .inform("Block copies become plain curves inside a block");
        } else if !self.doc.texts_created_in_transaction().is_empty() {
            self.out.inform(
                "Texts aren't part of a block: this one stays in the drawing when editing \
                 finishes",
            );
        }
    }

    /// Pick copies just made (`made`): those that a block edit turned into its curves (see
    /// [`explode_copies_in_block_edit`](Self::explode_copies_in_block_edit)) as their
    /// curves.
    pub(crate) fn pick_made_copies(&mut self, made: impl IntoIterator<Item = InstanceId>) {
        self.selected_instances.clear();
        for id in made {
            if self.doc.instance(id).is_some() {
                self.selected_instances.insert(id);
            } else if let Some(curves) = self.exploded.get(&id) {
                self.selection.extend(curves.iter().copied());
            }
        }
    }

    /// Start editing a copy's block in place: the copy becomes geometry in an open group;
    /// what's drawn joins it. [`finish_block_edit`](Self::finish_block_edit) writes it back.
    pub fn edit_block(&mut self, instance: InstanceId) {
        self.open_array = None;
        if self.block_edit.is_some() {
            self.finish_block_edit();
        }
        let Some(block) = self.doc.instance(instance).map(|i| i.block) else {
            return;
        };
        let Some(copy) = self.doc.instance(instance).copied() else {
            return;
        };
        if let Some(why) = self.linked_refusal(block) {
            self.out.notice = Some(why);
            return;
        }
        let (name, sketch) = self
            .doc
            .block(block)
            .map_or_else(Default::default, |b| (b.name.clone(), b.sketch.clone()));
        let upright = sketch.is_some() || Self::is_upright(&copy);
        self.doc.begin();
        let mut vars = crate::parametric::EditVariables {
            existed: self.doc.variables().map(|(id, _)| id).collect(),
            ..Default::default()
        };
        let created = match &sketch {
            // A parametric block: its sketch, upright where the copy is, as it was drawn
            // (whatever values the copy shows).
            Some(sketch) => {
                let frame = Self::upright_frame(&copy);
                let (members, references, brought) =
                    self.add_sketch_geometry(sketch, frame.at, frame.layer);
                vars = brought;
                vars.curves = self.curve_ids_of(block, members.iter().copied().map(Some));
                if let Some(b) = self.doc.block(block) {
                    // (All of it, whatever its values hide; a fill's condition names the
                    // drawing's variable while the block is edited.)
                    let fills: Vec<Fill> = b
                        .fills
                        .iter()
                        .map(|f| Fill {
                            shown: vars.here(f.shown),
                            hidden: false,
                            ..f.clone()
                        })
                        .collect();
                    let items: Vec<BlockItem> = b
                        .items
                        .iter()
                        .map(|item| BlockItem {
                            shape: frame.apply_shape(&item.shape),
                            hidden: false,
                            ..*item
                        })
                        .collect();
                    let made_from: Vec<Option<EntityId>> =
                        members.iter().copied().map(Some).collect();
                    self.add_fills_of(&frame, &fills, &items, &made_from, &mut Levels::new());
                }
                // (The drawing's own value of a variable, where it has one.)
                let _ = self.apply_parameters();
                // (The sketch's reference points are edited with it.)
                members.into_iter().chain(references).collect()
            }
            None => {
                let (made_from, _) = self.add_copy_geometry(instance, &mut Levels::new());
                vars.curves = self.curve_ids_of(block, made_from.iter().copied());
                made_from.into_iter().flatten().collect::<Vec<EntityId>>()
            }
        };
        // Named as the block: the canvas tag says "Editing" (#354).
        let group = self.doc.add_group(drift_core::Group {
            name,
            members: created.iter().copied().collect(),
        });
        // (Refused, with its notice, when the block's relations can't hold beside the
        // drawing's: nothing was put on the drawing, so there is nothing to edit.)
        self.opening_block = true;
        let opened = self.commit("Edit block");
        self.opening_block = false;
        if !opened {
            return;
        }
        match group {
            Ok(group) => {
                let edit = BlockEdit {
                    block,
                    instance,
                    group,
                    upright,
                };
                self.block_edit = Some(edit);
                self.block_edits.insert(group, edit);
                self.block_edit_vars.insert(group, vars);
                self.open_group = Some(group);
                self.selected_instances.clear();
                self.selection.clear();
            }
            Err(e) => self.out.notice = Some(e.to_string()),
        }
    }

    /// The lasting ids of a block's curves, by what they became (curve for curve).
    fn curve_ids_of(
        &self,
        block: BlockId,
        made_from: impl Iterator<Item = Option<EntityId>>,
    ) -> BTreeMap<EntityId, u32> {
        let Some(b) = self.doc.block(block) else {
            return BTreeMap::new();
        };
        made_from
            .enumerate()
            .filter_map(|(k, e)| Some((e?, b.curve_id(k))))
            .collect()
    }

    /// What a block being edited in place is drawn with now: the edit's
    /// [scope](Self::group_scope) less the points of its curves (lone points stay) and its
    /// walls' centrelines. Offsets, walls and openings go in as what they made, plain (as
    /// Detach and Explode walls leave them, #318).
    fn edit_curves(&self, edit: &BlockEdit) -> Option<BTreeSet<EntityId>> {
        let scope = self.group_scope(edit.group)?;
        let referenced = self.points_of_curves(&scope);
        let centrelines: HashSet<EntityId> = self
            .doc
            .walls()
            .filter_map(|(_, w)| self.doc.path(w.centre))
            .flat_map(|p| p.curves.iter().copied())
            .collect();
        Some(
            scope
                .into_iter()
                .filter(|id| !referenced.contains(id) && !centrelines.contains(id))
                // (Nor what stands for a section that was deleted to draw another.)
                .filter(|id| !self.profile_copies.stand_ins.contains(id))
                .collect(),
        )
    }

    /// Whether a copy places its block as drawn but for where: not turned, mirrored or
    /// scaled.
    fn is_upright(copy: &Instance) -> bool {
        copy.angle == 0.0 && copy.scale == 1.0 && !copy.mirror
    }

    /// `copy`, upright: where it is, as its block was drawn.
    fn upright_frame(copy: &Instance) -> Instance {
        Instance {
            angle: 0.0,
            scale: 1.0,
            mirror: false,
            set: drift_core::blocks::AS_DRAWN,
            ..*copy
        }
    }

    /// How the block being edited sits on the drawing: as its copy places it, or upright
    /// where the copy is (see [`BlockEdit::upright`]).
    fn edit_frame(&self, edit: &BlockEdit) -> Option<Instance> {
        let copy = self.doc.instance(edit.instance)?;
        Some(if edit.upright {
            Self::upright_frame(copy)
        } else {
            *copy
        })
    }

    /// The curves of a block being edited in place, as they are now, in block coordinates,
    /// each with the entity it is, those `under` the block's fills marked so.
    fn edited_curves(
        &self,
        edit: &BlockEdit,
        under: &BTreeSet<EntityId>,
    ) -> Option<Vec<(EntityId, BlockItem)>> {
        let copy = self.edit_frame(edit)?;
        Some(
            self.edit_curves(edit)?
                .iter()
                .filter(|id| !crate::parametric::is_reference(&self.doc, **id))
                .filter_map(|id| {
                    let e = self.doc.get(*id)?;
                    let shape = self.doc.shape(*id)?;
                    let item = BlockItem {
                        hidden: false,
                        shape: copy.invert_shape(&shape),
                        style: e.style,
                        appearance: e.appearance,
                        under: under.contains(id),
                    };
                    Some((*id, item))
                })
                .collect(),
        )
    }

    /// What finishing a block edit writes, worked out from the drawing as it is now (see
    /// [`Writeback`]). None when the edit's group, copy or block is gone.
    fn writeback(&mut self, edit: &BlockEdit) -> Option<Writeback> {
        let (Some(group), Some(copy), Some(mut block), Some(curves)) = (
            self.doc.group(edit.group).cloned(),
            self.edit_frame(edit),
            self.doc.block(edit.block).cloned(),
            self.edit_curves(edit),
        ) else {
            return None;
        };
        let before = block.clone();
        let (fills, filled) = self.capture_fills(&curves, &copy);
        block.fills = fills;
        let all: Vec<EntityId> = curves.iter().copied().collect();
        let under = self.curves_under(&all, &filled);
        self.mark_fills_under(&mut block.fills, &filled, &under);
        let items = self.edited_curves(edit, &under)?;
        let mut edited: Vec<EntityId> = items.iter().map(|(id, _)| *id).collect();
        block.items = items.into_iter().map(|(_, item)| item).collect();
        // What says how the shape behaves stays in the block: its curves with the relations
        // and dimensions among them, and the variables those use (#607).
        let vars = self.block_edit_vars.get(&edit.group);
        let sketch = edit
            .upright
            .then(|| self.sketch_of(&curves, copy.at, vars, &mut block.fills))
            .flatten();
        if sketch.is_none() {
            for fill in &mut block.fills {
                fill.shown = None;
            }
        }
        let mut variables: Vec<drift_core::VariableId>;
        let mut failed = 0;
        match sketch {
            Some((sketch, used, moved)) => {
                // (Curve for curve with the sketch, as each set of values is drawn.)
                let under = under.iter().filter_map(|id| moved.get(id).copied());
                block.items = crate::parametric::sketch_items_over(&sketch, &under.collect());
                crate::parametric::hide(&sketch, &mut block.items, &mut block.fills);
                // (A sketch numbers its points before its curves.)
                edited.sort_by_key(|id| {
                    let point = self.doc.get(*id).is_some_and(|e| e.kind.is_point());
                    (!point, *id)
                });
                block.sets = crate::parametric::rebake_sets(
                    &block.sets,
                    &sketch,
                    &block.items,
                    &block.fills,
                );
                failed = block.sets.values().filter(|s| s.failed.is_some()).count();
                // (Limits of a variable the block no longer has go with it.)
                block.limits.retain(|v, _| sketch.variable(*v).is_some());
                let existed =
                    |v: &drift_core::VariableId| vars.is_some_and(|x| x.existed.contains(v));
                variables = used
                    .into_iter()
                    .chain(vars.into_iter().flat_map(|x| x.of.keys().copied()))
                    .filter(|v| !existed(v))
                    .collect();
                variables.sort_unstable();
                variables.dedup();
                block.sketch = Some(sketch.into());
            }
            None => {
                // Plain curves: every copy shows them.
                variables = vars
                    .into_iter()
                    .flat_map(|x| x.of.keys().copied())
                    .filter(|v| !vars.is_some_and(|x| x.existed.contains(v)))
                    .collect();
                block.sketch = None;
                block.sets.clear();
                block.limits.clear();
            }
        }
        // Each curve the block had keeps its lasting id; the rest are new.
        let ids: Vec<Option<u32>> = if edited.len() == block.items.len() {
            let had = vars.map(|v| &v.curves);
            edited
                .iter()
                .map(|e| had.and_then(|h| h.get(e)).copied())
                .collect()
        } else {
            vec![None; block.items.len()]
        };
        block.set_curve_ids(&before, &ids);
        if self.profile_copies.picked_before(edit.instance).is_some() {
            if block.items.is_empty() {
                // (Nothing was drawn in its place: it is as it was.)
                block = before;
            } else if let Some(name) = self.stock_renamed(&before, &block) {
                block.name = name;
            }
        }
        Some(Writeback {
            id: edit.block,
            block,
            filled,
            delete: group.members.into_iter().chain(curves).collect(),
            group: edit.group,
            variables,
            failed,
        })
    }

    /// Write the edited geometry back into the block (every copy updates) and remove the
    /// temporary geometry.
    pub fn finish_block_edit(&mut self) {
        let Some(edit) = self.block_edit.take() else {
            return;
        };
        self.open_group = None;
        let Some(writeback) = self.writeback(&edit) else {
            return;
        };
        // What a block can't hold goes with the geometry: say how much.
        let drafting = |doc: &drift_core::Document| {
            doc.constraint_count()
                + doc.measurements().count()
                + doc.property_dims().count()
                + doc.annotations().count()
        };
        let before = drafting(&self.doc);
        let kept = writeback
            .block
            .sketch
            .as_ref()
            .map_or(0, |s| s.constraint_count());
        let failed = writeback.failed;
        self.doc.begin();
        writeback.apply(&mut self.doc);
        // (A copy put there to edit a profile through has done its work.)
        let picked = self.profile_copies.picked_before(edit.instance).cloned();
        if picked.is_some() {
            self.doc.remove_instance(edit.instance);
        }
        let left_out = before
            .saturating_sub(drafting(&self.doc))
            .saturating_sub(kept);
        self.commit("Finish editing block");
        if failed > 0 {
            self.out.inform(format!(
                "Block finished. It can't be drawn with the values of {failed} of its sets \
                 any more: copies showing them keep the shape they had"
            ));
        } else if left_out > 0 && !edit.upright {
            self.out.inform(format!(
                "Block finished. A block keeps relations and dimensions when it is edited \
                 through a copy that isn't turned, mirrored or scaled: {left_out} left out"
            ));
        } else if left_out > 0 {
            self.out.inform(format!(
                "Block finished. Notes, and relations to things outside it, don't go into a \
                 block: {left_out} left out"
            ));
        }
        self.selection.clear();
        match picked {
            Some(picked) => {
                self.selected_instances.clear();
                self.selection = picked;
                self.selection.retain(|id| self.doc.contains(*id));
            }
            None => self.selected_instances = [edit.instance].into(),
        }
        self.drop_lost_edit();
    }

    /// The drawing as a file should hold it: while a block is edited in place, as if editing
    /// had finished (the block as it now stands, its copy shown, no temporary group, #322),
    /// with the edit going on here untouched. Each lost fill keeps the last shape it shows.
    /// Otherwise the drawing itself.
    pub fn doc_as_saved(&mut self) -> std::borrow::Cow<'_, drift_core::Document> {
        let writeback = match self.block_edit {
            Some(edit) if self.edit_group().is_some() => self.writeback(&edit),
            _ => None,
        };
        // Each lost fill keeps its last shape in the file (#464).
        let last = self.last_shapes_to_save();
        if writeback.is_none() && last.is_empty() {
            return std::borrow::Cow::Borrowed(&self.doc);
        }
        let mut doc = self.doc.clone();
        for (id, last) in last {
            if let Some(f) = doc.fill(id) {
                let f = drift_core::Fill { last, ..f.clone() };
                doc.set_fill(id, f);
            }
        }
        if let Some(writeback) = writeback {
            let profile = writeback.id;
            writeback.apply(&mut doc);
            if let Some(edit) = self.block_edit
                && (self.profile_copies.picked_before(edit.instance)).is_some()
            {
                doc.remove_instance(edit.instance);
            }
            // (Finishing is a commit, which the block's sweeps follow.)
            let of = doc.sweeps().filter(|(_, s)| s.profile == profile);
            let of = of.map(|(id, _)| id).collect();
            drift_geom::sweeps::regenerate_some(&mut doc, &of);
        }
        std::borrow::Cow::Owned(doc)
    }

    /// While a block is edited in place, an editor over the drawing as if editing had
    /// finished ([`doc_as_saved`](Self::doc_as_saved)), for what prints or exports it: no
    /// history, nothing open or picked, this one's preferences. None outside a block edit.
    pub fn finished_view(&mut self) -> Option<Editor> {
        if self.block_edit.is_none() || self.edit_group().is_none() {
            return None;
        }
        let doc = self.doc_as_saved().into_owned();
        Some(Editor::bare(doc, self.prefs.clone()))
    }

    /// Leave the open group, finishing a block edit if that's what it is.
    pub fn close_open_group(&mut self) {
        if self.block_edit.is_some() {
            self.finish_block_edit();
        } else {
            self.open_group = None;
        }
        // (Its areas aren't kept.)
        self.drop_lost_edit();
    }

    /// Give the picked copies a block of their own: a copy of their block (under a free
    /// name, with all it holds), which they are now copies of. One undo step. Editing it
    /// leaves the other copies as they are.
    pub fn make_unique(&mut self) -> Option<BlockId> {
        let copies = self.picked_instances();
        if copies
            .iter()
            .any(|(id, _)| self.array_of_copy(*id).is_some())
        {
            self.out.notice = Some(crate::arrays::FOLLOWS.into());
            return None;
        }
        let (_, first) = copies.first()?;
        let old = first.block;
        if copies.iter().any(|(_, i)| i.block != old) {
            self.out.inform("Pick copies of one block to make unique");
            return None;
        }
        let mut block = self.doc.block(old)?.clone();
        block.name = self.free_block_name(&block.name);
        // (A block of their own, to change here: it follows no file.)
        block.link = None;
        block.clear_layers();
        self.doc.begin();
        let new = self.doc.add_block(block);
        for (id, i) in copies {
            let _ = self.doc.set_instance(id, Instance { block: new, ..i });
        }
        self.commit("Make unique");
        Some(new)
    }

    /// Change the picked copies' block.
    pub fn replace_block(&mut self, block: BlockId) {
        self.doc.begin();
        self.put_block(block, false);
        self.commit("Replace block");
    }

    /// Change the picked copies' block to a library entry's, added if the drawing doesn't
    /// have it: another size of the same door, say. One undo step. Dimensions on the copies
    /// stay, and measure the new size, where it is drawn with the same curves.
    pub fn replace_with_library(&mut self, entry: &crate::library::Entry) {
        if self.selected_instances.is_empty() {
            return;
        }
        // (An array's copies alone would be put back, the size left in the drawing unused.)
        let mut picked = self.selected_instances.iter();
        if picked.all(|id| self.array_of_copy(*id).is_some()) {
            self.out.notice = Some(crate::arrays::FOLLOWS.into());
            return;
        }
        self.doc.begin();
        let block = self.doc.block_named(&entry.block.name).unwrap_or_else(|| {
            let block = crate::library::par::localized(&entry.block, self.doc.units());
            let id = self.doc.add_block(block);
            crate::library::kinds::classify(&mut self.doc, id);
            id
        });
        self.put_block(block, true);
        self.commit("Change size");
    }

    /// Make the picked copies copies of `block`, where they are (inside an open transaction).
    /// `size`: it is another size of what they are.
    fn put_block(&mut self, block: BlockId, size: bool) {
        let copies: Vec<InstanceId> = self.selected_instances.iter().copied().collect();
        for id in copies {
            if let Some(mut i) = self.doc.instance(id).copied() {
                if i.block != block {
                    // (Dimensions on it measure the curves of the block it was, which
                    // another size may have too.)
                    let blocks = self.doc.block(i.block).zip(self.doc.block(block));
                    if !(size && blocks.is_some_and(|(a, b)| same_curves(a, b))) {
                        self.doc.remove_copy_dimensions(id);
                    }
                    // (A set of values is of the block it was made for.)
                    i.set = drift_core::blocks::AS_DRAWN;
                }
                i.block = block;
                let _ = self.doc.set_instance(id, i);
            }
        }
    }

    /// Pick every copy of a block (not while a group or block is open for editing: copies
    /// are outside it).
    pub fn select_copies(&mut self, block: BlockId) {
        if self.edit_scope().is_some() {
            self.out.notice = Some("Finish editing to pick the copies".into());
            return;
        }
        self.selection.clear();
        self.selected_instances = self
            .doc
            .instances()
            .filter(|(_, i)| i.block == block)
            .map(|(id, _)| id)
            .collect();
    }

    /// Copies of each block.
    pub fn copy_counts(&self) -> BTreeMap<BlockId, usize> {
        let mut counts = BTreeMap::new();
        for (_, i) in self.doc.instances() {
            *counts.entry(i.block).or_default() += 1;
        }
        counts
    }

    /// Set copies to `originals` moved by `offset` (inside an open transaction).
    pub fn move_instances(&mut self, originals: &[(InstanceId, Instance)], offset: DVec2) {
        for (id, i) in originals {
            let _ = self.doc.set_instance(
                *id,
                Instance {
                    at: i.at + offset,
                    ..*i
                },
            );
        }
    }

    /// Set copies to `originals` turned about `pivot` by `degrees`.
    pub fn rotate_instances(
        &mut self,
        originals: &[(InstanceId, Instance)],
        pivot: DVec2,
        degrees: f64,
    ) {
        let rotor = drift_core::blocks::exact_rotor(degrees);
        for (id, i) in originals {
            let _ = self.doc.set_instance(
                *id,
                Instance {
                    at: pivot + rotor.rotate(i.at - pivot),
                    angle: (i.angle + degrees).rem_euclid(360.0),
                    ..*i
                },
            );
        }
    }

    /// The picked copies as they are now.
    pub fn picked_instances(&self) -> Vec<(InstanceId, Instance)> {
        self.selected_instances
            .iter()
            .filter_map(|id| self.doc.instance(*id).map(|i| (*id, *i)))
            .collect()
    }

    /// Add the library's blocks the document doesn't have yet (by name), in one step.
    /// Returns how many.
    pub fn add_library_blocks<'a>(
        &mut self,
        entries: impl IntoIterator<Item = &'a crate::library::Entry>,
    ) -> usize {
        // (A parametric family's types share one block: it is added once, with its values
        // written in the drawing's units.)
        let units = self.doc.units();
        let mut missing: Vec<Block> = Vec::new();
        for e in entries {
            if self.doc.block_named(&e.block.name).is_none()
                && !missing.iter().any(|b| b.name == e.block.name)
            {
                missing.push(crate::library::par::localized(&e.block, units));
            }
        }
        if missing.is_empty() {
            return 0;
        }
        let n = missing.len();
        self.doc.begin();
        for b in missing {
            let id = self.doc.add_block(b);
            crate::library::kinds::classify(&mut self.doc, id);
        }
        self.commit(if n == 1 { "Add block" } else { "Add blocks" });
        n
    }

    /// A library entry's block in the document: the one of that name, or added now.
    pub fn library_block(&mut self, entry: &crate::library::Entry) -> BlockId {
        if let Some(id) = self.doc.block_named(&entry.block.name) {
            return id;
        }
        // (As `add_library_blocks` adds it: in the drawing's units, one step.)
        let block = crate::library::par::localized(&entry.block, self.doc.units());
        self.doc.begin();
        let id = self.doc.add_block(block);
        crate::library::kinds::classify(&mut self.doc, id);
        self.commit("Add block");
        id
    }

    /// A library entry's block in the document (added now if it isn't there) and the set
    /// of it that is the entry's type: the block's type of that name, or the block as drawn
    /// when it has none (a block of the drawing's own that has the family's name).
    pub fn library_type(&mut self, entry: &crate::library::Entry) -> (BlockId, u32) {
        let id = self.library_block(entry);
        let name = entry.block.sets.get(&entry.set).map(|s| s.name.as_str());
        let set = self
            .doc
            .block(id)
            .zip(name)
            .and_then(|(b, name)| b.type_named(name))
            .unwrap_or(drift_core::blocks::AS_DRAWN);
        (id, set)
    }

    /// Place a copy of a library entry: its block, showing its type.
    pub fn place_library(
        &mut self,
        entry: &crate::library::Entry,
        at: DVec2,
        angle: f64,
        mirror: bool,
    ) -> BlockId {
        let (block, set) = self.library_type(entry);
        self.place_copy(block, set, at, angle, mirror);
        block
    }

    /// Mark a block as a Blender profile, or not (one undo step).
    pub fn set_block_profile(&mut self, id: BlockId, profile: bool) {
        let Some(mut block) = self.doc.block(id).cloned() else {
            return;
        };
        if block.profile == profile {
            return;
        }
        block.profile = profile;
        self.doc.begin();
        self.doc.set_block(id, block);
        self.commit(if profile {
            "Mark as Blender profile"
        } else {
            "Unmark Blender profile"
        });
    }

    /// What F2 renames: the picked group, or the block whose copies are all that's picked.
    pub fn rename_target(&self) -> Option<RenameTarget> {
        if let Some(g) = self.selected_group() {
            return Some(RenameTarget::Group(g));
        }
        if !self.selection.is_empty() || !self.selected_texts.is_empty() {
            return None;
        }
        let mut blocks = self
            .selected_instances
            .iter()
            .filter_map(|i| self.doc.instance(*i).map(|x| x.block));
        let first = blocks.next()?;
        blocks
            .all(|b| b == first)
            .then_some(RenameTarget::Block(first))
    }

    /// The current name of a block or group.
    pub fn name_of(&self, target: RenameTarget) -> Option<String> {
        match target {
            RenameTarget::Block(b) => self.doc.block(b).map(|x| x.name.clone()),
            RenameTarget::Group(g) => self.doc.group(g).map(|x| x.name.clone()),
        }
    }

    /// Rename a block or group, as one undo step. A block's name must be new among blocks;
    /// neither may be blank. Says why when it refuses.
    pub fn rename(&mut self, target: RenameTarget, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A name can't be blank".into());
        }
        if self.name_of(target).ok_or("That's gone")? == name {
            return Ok(());
        }
        match target {
            RenameTarget::Block(id) => {
                if self.doc.block_named(name).is_some_and(|b| b != id) {
                    return Err(format!("Another block is already named {name}"));
                }
                let mut b = self.doc.block(id).cloned().ok_or("That block is gone")?;
                b.name = name.to_owned();
                self.doc.begin();
                self.doc.set_block(id, b);
                self.commit("Rename block");
            }
            RenameTarget::Group(id) => {
                self.doc.begin();
                self.doc.rename_group(id, name);
                self.commit("Rename group");
            }
        }
        Ok(())
    }

    /// The blocks with no copies in the drawing, in the model or on a sheet as symbols, that no
    /// sweep is of (not one being edited): what
    /// [`purge_unused_blocks`](Self::purge_unused_blocks) would delete.
    pub fn unused_blocks(&self) -> Vec<BlockId> {
        let counts = self.copy_counts();
        self.doc
            .blocks()
            .map(|(id, _)| id)
            .filter(|id| counts.get(id).copied().unwrap_or(0) == 0)
            .filter(|id| self.doc.block_symbols(*id) == 0)
            .filter(|id| self.doc.sets_swept(*id).is_empty())
            .filter(|id| self.block_edit.is_none_or(|e| e.block != *id))
            .collect()
    }

    /// Delete a block and every copy of it, as one undo step (#615). Not while the block
    /// is open for editing.
    pub fn delete_block(&mut self, block: BlockId) -> Result<(), String> {
        if self.block_edit.is_some_and(|e| e.block == block) {
            return Err("Finish editing the block first".into());
        }
        if self.doc.block(block).is_none() {
            return Ok(());
        }
        let copies: BTreeSet<InstanceId> = self
            .doc
            .instances()
            .filter(|(_, i)| i.block == block)
            .map(|(id, _)| id)
            .collect();
        self.doc.begin();
        self.doc.remove_block(block);
        self.commit("Delete block");
        self.selected_instances.retain(|i| !copies.contains(i));
        if self.place_block == Some(block) {
            self.place_block = None;
        }
        Ok(())
    }

    /// Delete the blocks that have no copies (but not one being edited). Returns how many.
    pub fn purge_unused_blocks(&mut self) -> usize {
        let unused = self.unused_blocks();
        if unused.is_empty() {
            return 0;
        }
        self.doc.begin();
        for id in &unused {
            self.doc.remove_block(*id);
        }
        self.commit("Purge unused blocks");
        if self.place_block.is_some_and(|b| unused.contains(&b)) {
            self.place_block = None;
        }
        unused.len()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::collections::BTreeSet;

    use super::*;
    use drift_core::Document;

    fn square() -> (Editor, BTreeSet<EntityId>) {
        let mut doc = Document::new();
        let p = [(0.0, 0.0), (400.0, 0.0), (400.0, 400.0), (0.0, 400.0)]
            .map(|(x, y)| doc.add_point(DVec2::new(x, y)));
        let lines: BTreeSet<EntityId> = (0..4)
            .map(|i| doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        (Editor::new(doc), lines)
    }

    /// #264: copies placed exactly on another copy of the same block (same turn, scale and
    /// mirroring) count as overlapping, the later-made one of each pair; moving one apart
    /// clears it.
    #[test]
    fn stacked_copies_are_overlapping() {
        let (mut ed, lines) = square();
        ed.selection = lines;
        let first = ed.make_block("Table").unwrap();
        let block = ed.doc.instance(first).unwrap().block;
        assert!(ed.overlapping_instances().is_empty());
        let at = DVec2::new(1000.0, 0.0);
        ed.place_instance(block, at, 0.0, false);
        let a = *ed.selected_instances.iter().next().unwrap();
        ed.place_instance(block, at, 0.0, false);
        let b = *ed.selected_instances.iter().next().unwrap();
        // Alike in place only: not stacked.
        ed.place_instance(block, at, 90.0, false);
        ed.place_instance(block, at, 0.0, true);
        ed.place_instance(block, DVec2::new(2000.0, 0.0), 0.0, false);
        assert_eq!(*ed.overlapping_instances(), vec![b]);
        // Found once per change.
        assert!(std::rc::Rc::ptr_eq(
            &ed.overlapping_instances(),
            &ed.overlapping_instances()
        ));
        // Moved apart: no longer stacked.
        let moved = *ed.doc.instance(b).unwrap();
        ed.doc.begin();
        ed.move_instances(&[(b, moved)], DVec2::new(50.0, 0.0));
        ed.commit("Move");
        assert!(ed.overlapping_instances().is_empty());
        ed.undo();
        assert_eq!(*ed.overlapping_instances(), vec![b]);
        let _ = a;
    }

    #[test]
    fn blocks_and_groups_are_renamed_by_what_is_picked() {
        let (mut ed, lines) = square();
        ed.selection = lines;
        let copy = ed.make_block("Table").unwrap();
        let block = ed.doc.instance(copy).unwrap().block;
        ed.place_instance(block, DVec2::new(1000.0, 0.0), 0.0, false);
        // Nothing picked: nothing to rename.
        ed.selection.clear();
        ed.selected_instances.clear();
        assert_eq!(ed.rename_target(), None);
        // Copies of one block: that block.
        ed.selected_instances = ed.doc.instances().map(|(id, _)| id).collect();
        assert_eq!(ed.rename_target(), Some(RenameTarget::Block(block)));
        let target = RenameTarget::Block(block);
        ed.rename(target, "  Desk ").unwrap();
        assert_eq!(ed.name_of(target).as_deref(), Some("Desk"));
        // One undo step brings the old name back.
        ed.undo();
        assert_eq!(ed.name_of(target).as_deref(), Some("Table"));
        ed.redo();
        assert_eq!(ed.name_of(target).as_deref(), Some("Desk"));
        // Blank and taken names are refused, saying why.
        assert!(ed.rename(target, "   ").is_err());
        ed.selection = square_lines(&mut ed);
        ed.selected_instances.clear();
        ed.make_block("Chair").unwrap();
        let err = ed.rename(target, "Chair").unwrap_err();
        assert!(err.contains("Chair"), "{err}");
        assert_eq!(ed.name_of(target).as_deref(), Some("Desk"));
        // A picked group: the group.
        ed.selection = square_lines(&mut ed);
        let g = ed.make_group().unwrap();
        assert_eq!(ed.rename_target(), Some(RenameTarget::Group(g)));
        ed.rename(RenameTarget::Group(g), "Room A").unwrap();
        assert_eq!(ed.doc.group(g).unwrap().name, "Room A");
    }

    /// Another 400 square, drawn as one undo step: its lines.
    fn square_lines(ed: &mut Editor) -> BTreeSet<EntityId> {
        ed.doc.begin();
        let p = [(0.0, 0.0), (400.0, 0.0), (400.0, 400.0), (0.0, 400.0)]
            .map(|(x, y)| ed.doc.add_point(DVec2::new(x + 5000.0, y)));
        let lines = (0..4)
            .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        ed.commit("Square");
        lines
    }

    /// A table: a rectangle held level and square, 600 by 400, its width a dimension named
    /// `Width`. Its lines.
    fn table(ed: &mut Editor) -> BTreeSet<EntityId> {
        use drift_core::Constraint;
        ed.doc.begin();
        let p = [(0.0, 0.0), (600.0, 0.0), (600.0, 400.0), (0.0, 400.0)]
            .map(|(x, y)| ed.doc.add_point(DVec2::new(x + 1000.0, y + 1000.0)));
        let lines: Vec<EntityId> = (0..4)
            .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
            .collect();
        ed.commit("Table");
        ed.add_constraints(
            "Level",
            &[
                Constraint::Horizontal { line: lines[0] },
                Constraint::Vertical { line: lines[1] },
                Constraint::Horizontal { line: lines[2] },
                Constraint::Vertical { line: lines[3] },
            ],
        )
        .unwrap();
        let width = ed
            .add_dimension(
                Constraint::Distance {
                    a: p[0],
                    b: p[1],
                    value: 600.0,
                },
                None,
            )
            .unwrap();
        ed.add_dimension(
            Constraint::Distance {
                a: p[1],
                b: p[2],
                value: 400.0,
            },
            None,
        )
        .unwrap();
        // Typing a name no variable has names the dimension's value.
        ed.type_dimension_text(width, "Width").unwrap();
        lines.into_iter().collect()
    }

    fn size(ed: &Editor, copy: InstanceId) -> DVec2 {
        let b = ed.instance_bounds(copy);
        b.max - b.min
    }

    fn near(a: DVec2, x: f64, y: f64) -> bool {
        (a - DVec2::new(x, y)).length() < 1e-6
    }

    /// #607: a block keeps the relations, dimensions and named values it was drawn with; a
    /// copy takes values of its own, and editing the block draws every copy again.
    #[test]
    fn a_block_keeps_its_relations_and_its_copies_take_values() {
        let mut ed = Editor::new(Document::new());
        let lines = table(&mut ed);
        let named = ed
            .doc
            .variable_named("Width")
            .expect("the dimension's name");
        assert_eq!(ed.doc.variable(named).unwrap().expr, "600 mm");
        ed.selection = lines;
        let first = ed.make_block("Table").unwrap();
        let block = ed.doc.instance(first).unwrap().block;
        assert!(ed.doc.block(block).unwrap().is_parametric());
        assert_eq!(ed.doc.block(block).unwrap().items.len(), 4);
        assert!(ed.doc.variable_named("Width").is_none(), "the block's now");
        assert_eq!(ed.doc.constraint_count(), 0);
        ed.place_instance(block, DVec2::new(5000.0, 0.0), 0.0, false);
        let second = *ed.selected_instances.iter().next().unwrap();
        ed.place_instance(block, DVec2::new(9000.0, 0.0), 90.0, false);
        let third = *ed.selected_instances.iter().next().unwrap();

        // One copy's own width: the others keep the block's.
        ed.selected_instances = [second].into();
        let values = ed.copy_values();
        assert_eq!(values.len(), 1);
        assert_eq!((values[0].name.as_str(), values[0].own), ("Width", false));
        let width = values[0].variable;
        ed.set_copy_value(width, "900").unwrap();
        assert!(near(size(&ed, second), 900.0, 400.0));
        assert!(near(size(&ed, first), 600.0, 400.0));
        assert!(near(size(&ed, third), 400.0, 600.0), "turned a quarter");
        let shown = ed.copy_values();
        assert_eq!((shown[0].expr.as_str(), shown[0].own), ("900 mm", true));
        assert_eq!(shown[0].value, Some(900.0));
        // A second copy with the same value shows the same set.
        ed.selected_instances = [third].into();
        ed.set_copy_value(width, "900 mm").unwrap();
        assert!(near(size(&ed, third), 400.0, 900.0));
        assert_eq!(
            ed.doc.instance(third).unwrap().set,
            ed.doc.instance(second).unwrap().set
        );
        assert_eq!(ed.doc.block(block).unwrap().sets.len(), 1);
        // A value the block can't be drawn with is refused, and nothing changes.
        assert!(ed.set_copy_value(width, "0").is_err());
        assert!(near(size(&ed, third), 400.0, 900.0));
        // One step each way.
        ed.undo();
        assert!(near(size(&ed, third), 400.0, 600.0));
        ed.redo();
        assert!(near(size(&ed, third), 400.0, 900.0));

        // Editing the block (through the turned copy: upright where it is) has its relations
        // and its variable back; finishing draws every copy again, each with its values.
        ed.edit_block(third);
        let w = ed.doc.variable_named("Width").expect("back while editing");
        assert_eq!(ed.doc.constraint_count(), 6);
        ed.set_variable(w, "700").unwrap();
        ed.finish_block_edit();
        assert!(ed.doc.variable_named("Width").is_none());
        assert_eq!(ed.doc.constraint_count(), 0);
        assert!(near(size(&ed, first), 700.0, 400.0));
        assert!(near(size(&ed, second), 900.0, 400.0));
        assert!(near(size(&ed, third), 400.0, 900.0));
        // The variable is the one the copies' values name.
        ed.selected_instances = [second, third].into();
        let shown = ed.copy_values();
        assert_eq!(shown[0].variable, width);
        assert!(shown[0].own && !shown[0].mixed);
        // Back to the block as drawn: the set no copy shows goes.
        ed.reset_copy_values();
        assert!(near(size(&ed, second), 700.0, 400.0));
        assert!(ed.doc.block(block).unwrap().sets.is_empty());
    }

    /// #607: editing the block's own values leaves a copy's own values as they are.
    #[test]
    fn a_copy_keeps_its_own_value_when_the_blocks_changes() {
        let mut ed = Editor::new(Document::new());
        ed.selection = table(&mut ed);
        let first = ed.make_block("Table").unwrap();
        let block = ed.doc.instance(first).unwrap().block;
        ed.place_instance(block, DVec2::new(5000.0, 0.0), 0.0, false);
        let second = *ed.selected_instances.iter().next().unwrap();
        let width = ed.copy_values()[0].variable;
        ed.set_copy_value(width, "900").unwrap();
        // The block's own width changes: the copy with a width of its own keeps that.
        ed.edit_block(first);
        let w = ed.doc.variable_named("Width").unwrap();
        ed.set_variable(w, "300").unwrap();
        ed.finish_block_edit();
        assert!(near(size(&ed, first), 300.0, 400.0));
        assert!(near(size(&ed, second), 900.0, 400.0));
        assert!(!ed.copy_values_failed());
    }

    /// A table block with two copies, the second 900 wide: the editor, the copies, the
    /// block's variable.
    fn two_tables() -> (Editor, InstanceId, InstanceId, drift_core::VariableId) {
        let mut ed = Editor::new(Document::new());
        ed.selection = table(&mut ed);
        let first = ed.make_block("Table").unwrap();
        let block = ed.doc.instance(first).unwrap().block;
        ed.place_instance(block, DVec2::new(5000.0, 0.0), 0.0, false);
        let second = *ed.selected_instances.iter().next().unwrap();
        let width = ed.copy_values()[0].variable;
        ed.set_copy_value(width, "900").unwrap();
        (ed, first, second, width)
    }

    /// #607: Make unique gives the picked copy a block of its own, with its sketch and the
    /// values the copy shows; the other copies and their block are as they were.
    #[test]
    fn make_unique_gives_a_copy_a_block_of_its_own() {
        let (mut ed, first, second, width) = two_tables();
        let old = ed.doc.instance(first).unwrap().block;
        ed.selected_instances = [second].into();
        let new = ed.make_unique().expect("a block of its own");
        assert_ne!(new, old);
        assert_eq!(ed.doc.instance(second).unwrap().block, new);
        assert_eq!(ed.doc.instance(first).unwrap().block, old);
        assert_ne!(
            ed.doc.block(new).unwrap().name,
            ed.doc.block(old).unwrap().name
        );
        assert!(ed.doc.block(new).unwrap().is_parametric());
        assert!(near(size(&ed, second), 900.0, 400.0), "as it showed");
        // Its values are its own block's from here on.
        ed.set_copy_value(width, "1200").unwrap();
        assert!(near(size(&ed, second), 1200.0, 400.0));
        assert!(near(size(&ed, first), 600.0, 400.0));
        ed.undo();
        ed.undo();
        assert_eq!(ed.doc.instance(second).unwrap().block, old);
        assert!(near(size(&ed, second), 900.0, 400.0));
    }

    /// #607: a copy pasted into another drawing brings its block, its sketch and the values
    /// it shows; pasted again, it finds the set it brought.
    #[test]
    fn a_pasted_copy_keeps_its_values_in_another_drawing() {
        let (mut ed, _, second, width) = two_tables();
        ed.selection.clear();
        ed.selected_instances = [second].into();
        let text = ed.copy_selection().expect("something picked");
        let mut other = Editor::new(Document::new());
        other.paste(&text, None).unwrap();
        other.paste(&text, None).unwrap();
        let copies: Vec<(InstanceId, Instance)> =
            other.doc.instances().map(|(id, i)| (id, *i)).collect();
        assert_eq!(copies.len(), 2);
        assert_eq!(other.doc.blocks().count(), 1);
        let (_, block) = other.doc.blocks().next().unwrap();
        assert!(block.is_parametric());
        assert_eq!(
            block.sets.len(),
            1,
            "the second paste found the first's set"
        );
        for (id, i) in &copies {
            assert_ne!(i.set, drift_core::blocks::AS_DRAWN);
            assert!(near(size(&other, *id), 900.0, 400.0));
        }
        // And it still takes values there.
        other.selected_instances = [copies[0].0].into();
        other.set_copy_value(width, "750").unwrap();
        assert!(near(size(&other, copies[0].0), 750.0, 400.0));
        assert!(near(size(&other, copies[1].0), 900.0, 400.0));
    }

    /// #607: only typing a name into a dimension makes a variable; a name that is taken
    /// links the dimension to that variable, and a formula is a formula as before.
    #[test]
    fn typing_a_new_name_into_a_dimension_names_its_value() {
        let mut ed = Editor::new(Document::new());
        table(&mut ed);
        let width = ed.doc.variable_named("Width").expect("named by typing");
        assert_eq!(ed.doc.variable(width).unwrap().expr, "600 mm");
        let dims: Vec<_> = ed
            .doc
            .constraints()
            .filter(|(_, c)| matches!(c, drift_core::Constraint::Distance { .. }))
            .map(|(id, _)| id)
            .collect();
        let depth = *dims
            .iter()
            .find(|id| ed.doc.expression(**id).is_none())
            .expect("the dimension with no name");
        // A name that is taken: the dimension follows that variable; no second one is made.
        let before = ed.doc.variables().count();
        ed.type_dimension_text(depth, "Width").unwrap();
        assert_eq!(ed.doc.variables().count(), before);
        assert_eq!(ed.doc.expression(depth), Some("Width"));
        // A formula with a name nothing has is refused, as it always was.
        assert!(ed.type_dimension_text(depth, "Depth * 2").is_err());
        assert!(ed.doc.variable_named("Depth").is_none());
        // Undo of the naming is one step: the variable and the link go together.
        let mut ed = Editor::new(Document::new());
        table(&mut ed);
        ed.undo();
        assert!(ed.doc.variable_named("Width").is_none());
        assert!(ed.doc.expressions().next().is_none());
    }

    /// Two tables (the second 900 wide by its own value) and two types of their block, Wide
    /// (900) and Narrow (450): the editor, the copies, the variable, the types.
    #[allow(clippy::type_complexity)]
    fn typed_tables() -> (
        Editor,
        (InstanceId, InstanceId),
        drift_core::VariableId,
        BlockId,
        (u32, u32),
    ) {
        let (mut ed, first, second, width) = two_tables();
        let block = ed.doc.instance(first).unwrap().block;
        let wide = ed
            .add_type(block, "Wide", &[(width, "900".to_owned())].into())
            .unwrap();
        let narrow = ed
            .add_type(block, "Narrow", &[(width, "450".to_owned())].into())
            .unwrap();
        (ed, (first, second), width, block, (wide, narrow))
    }

    fn set_of(ed: &Editor, copy: InstanceId) -> u32 {
        ed.doc.instance(copy).unwrap().set
    }

    /// #607: a copy is of a type, and stays of it with values of its own on top. Values
    /// that happen to be another type's don't make it one of that type.
    #[test]
    fn a_copy_of_a_type_keeps_it_under_its_own_values() {
        let (mut ed, (first, second), width, block, (wide, narrow)) = typed_tables();
        // The second copy's own 900 is not the type Wide: nothing snapped.
        ed.selected_instances = [second].into();
        let t = ed.copy_type().unwrap();
        assert_eq!((t.id, t.own), (None, true));
        assert_ne!(set_of(&ed, second), wide);

        ed.selected_instances = [first].into();
        ed.set_copy_type(Some(wide)).unwrap();
        assert_eq!(set_of(&ed, first), wide);
        assert!(near(size(&ed, first), 900.0, 400.0));
        let t = ed.copy_type().unwrap();
        assert_eq!((t.id, t.name.as_str(), t.own), (Some(wide), "Wide", false));
        assert!(!ed.copy_values()[0].own, "the type's value, not the copy's");

        // Narrow's width typed on it: still Wide, with a change.
        ed.set_copy_value(width, "450").unwrap();
        assert!(near(size(&ed, first), 450.0, 400.0));
        let t = ed.copy_type().unwrap();
        assert_eq!((t.id, t.own), (Some(wide), true));
        assert_ne!(set_of(&ed, first), narrow);
        assert!(ed.copy_values()[0].own);
        assert_eq!(ed.type_usage(block, wide), (1, 1));
        assert_eq!(ed.type_usage(block, narrow), (0, 0));

        // The type's own value typed again takes the change away; so does Reset values.
        ed.set_copy_value(width, "900 mm").unwrap();
        assert_eq!(set_of(&ed, first), wide);
        ed.set_copy_value(width, "700").unwrap();
        ed.reset_copy_values();
        assert_eq!(set_of(&ed, first), wide);
        assert!(near(size(&ed, first), 900.0, 400.0));
        // No type: the block as drawn.
        ed.set_copy_type(None).unwrap();
        assert!(near(size(&ed, first), 600.0, 400.0));
        ed.undo();
        assert_eq!(set_of(&ed, first), wide);
    }

    /// #607: changing a type changes its copies, and those with values of their own keep
    /// them; changing the block as drawn changes no type.
    #[test]
    fn a_type_changes_its_copies_and_not_with_the_block() {
        let (mut ed, (first, second), width, block, (wide, narrow)) = typed_tables();
        ed.place_instance(block, DVec2::new(9000.0, 0.0), 0.0, false);
        let third = *ed.selected_instances.iter().next().unwrap();
        ed.selected_instances = [first, third].into();
        ed.set_copy_type(Some(wide)).unwrap();
        ed.selected_instances = [third].into();
        ed.set_copy_value(width, "750").unwrap();

        let failed = ed
            .set_type_values(block, wide, &[(width, "1000".to_owned())].into())
            .unwrap();
        assert_eq!(failed, 0);
        assert!(near(size(&ed, first), 1000.0, 400.0));
        assert!(near(size(&ed, third), 750.0, 400.0), "its own value stays");
        assert!(near(size(&ed, second), 900.0, 400.0), "not of that type");
        ed.undo();
        assert!(near(size(&ed, first), 900.0, 400.0));
        ed.redo();
        // A value the block can't be drawn with is refused; nothing changes.
        let before = ed.doc.block(block).unwrap().clone();
        assert!(
            ed.set_type_values(block, wide, &[(width, "0".to_owned())].into())
                .is_err()
        );
        assert_eq!(ed.doc.block(block).unwrap(), &before);

        // The block as drawn becomes 300 wide: no type follows, a copy of no type does.
        ed.selected_instances = [second].into();
        ed.set_copy_type(None).unwrap();
        ed.edit_block(second);
        let w = ed.doc.variable_named("Width").unwrap();
        ed.set_variable(w, "300").unwrap();
        ed.finish_block_edit();
        assert!(near(size(&ed, second), 300.0, 400.0));
        assert!(near(size(&ed, first), 1000.0, 400.0));
        assert!(near(size(&ed, third), 750.0, 400.0));
        let b = ed.doc.block(block).unwrap();
        assert_eq!(b.sets[&narrow].values[&width], "450 mm");
        assert!(b.sets.values().all(|s| s.failed.is_none()));
        assert_eq!(b.type_of(set_of(&ed, third)), Some(wide));
    }

    /// #607: types are named once, listed in an order that can change, saved from a copy,
    /// and deleted with another taking their place.
    #[test]
    fn types_are_named_ordered_saved_and_deleted() {
        let (mut ed, (first, second), width, block, (wide, narrow)) = typed_tables();
        let names = |ed: &Editor| -> Vec<String> {
            ed.doc
                .block(block)
                .unwrap()
                .types()
                .into_iter()
                .map(|(_, t)| t.name.clone())
                .collect()
        };
        assert_eq!(names(&ed), ["Wide", "Narrow"]);
        assert!(ed.add_type(block, "Wide", &BTreeMap::new()).is_err());
        assert!(ed.add_type(block, "  ", &BTreeMap::new()).is_err());
        assert!(ed.rename_type(block, narrow, "Wide").is_err());
        ed.rename_type(block, narrow, "Slim").unwrap();
        ed.move_type(block, narrow, 0).unwrap();
        assert_eq!(names(&ed), ["Slim", "Wide"]);

        // The second copy's own 900: saved as a type it is then of.
        ed.selected_instances = [second].into();
        let custom = ed.save_copy_as_type("Custom").unwrap();
        assert_eq!(names(&ed), ["Slim", "Wide", "Custom"]);
        assert_eq!(set_of(&ed, second), custom);
        assert!(near(size(&ed, second), 900.0, 400.0));
        assert!(
            ed.doc
                .block(block)
                .unwrap()
                .sets
                .values()
                .all(|s| s.is_type()),
            "the copy's own values went with it"
        );

        // Wide is deleted with Slim in its place: its copies are Slim; one with its own
        // width keeps its shape, as a change to Slim.
        ed.place_instance(block, DVec2::new(9000.0, 0.0), 0.0, false);
        let third = *ed.selected_instances.iter().next().unwrap();
        ed.selected_instances = [first, third].into();
        ed.set_copy_type(Some(wide)).unwrap();
        ed.selected_instances = [third].into();
        ed.set_copy_value(width, "750").unwrap();
        assert!(ed.delete_type(block, wide, Some(wide)).is_err());
        ed.delete_type(block, wide, Some(narrow)).unwrap();
        assert_eq!(names(&ed), ["Slim", "Custom"]);
        assert_eq!(set_of(&ed, first), narrow);
        assert!(near(size(&ed, first), 450.0, 400.0));
        assert!(near(size(&ed, third), 750.0, 400.0));
        let b = ed.doc.block(block).unwrap();
        assert_eq!(b.type_of(set_of(&ed, third)), Some(narrow));
        ed.undo();
        assert_eq!(names(&ed), ["Slim", "Wide", "Custom"]);
        assert_eq!(set_of(&ed, first), wide);
        // With nothing in its place: the block as drawn. What legends said of it goes too: the
        // next type made can have its number.
        let key = |of| drift_core::LegendKey::Block {
            block,
            of: Some(of),
        };
        ed.doc.set_legend_words(&[key(wide)], "Wide desk");
        ed.doc.set_legend_words(&[key(narrow)], "Slim desk");
        ed.delete_type(block, wide, None).unwrap();
        let said = |ed: &Editor| ed.doc.all_legend_words().to_vec();
        assert_eq!(said(&ed), [(key(narrow), "Slim desk".to_owned())]);
        ed.undo();
        assert_eq!(said(&ed).len(), 2);
        ed.redo();
        assert_eq!(set_of(&ed, first), drift_core::blocks::AS_DRAWN);
        assert!(near(size(&ed, first), 600.0, 400.0));
        assert!(near(size(&ed, third), 750.0, 400.0));
    }

    /// #607: a pasted copy brings its block with its types, and its own values as changes
    /// to the type it is of; pasted again, it finds them there.
    #[test]
    fn a_pasted_copy_brings_its_type() {
        let (mut ed, (first, _), width, _, (wide, _)) = typed_tables();
        ed.selected_instances = [first].into();
        ed.set_copy_type(Some(wide)).unwrap();
        ed.set_copy_value(width, "750").unwrap();
        ed.selection.clear();
        let text = ed.copy_selection().expect("something picked");
        let mut other = Editor::new(Document::new());
        other.paste(&text, None).unwrap();
        other.paste(&text, None).unwrap();
        let (_, block) = other.doc.blocks().next().unwrap();
        let types: Vec<&str> = block.types().iter().map(|(_, t)| t.name.as_str()).collect();
        assert_eq!(types, ["Wide", "Narrow"], "the block's types, once");
        let shown: BTreeSet<u32> = other.doc.instances().map(|(_, i)| i.set).collect();
        assert_eq!(shown.len(), 1, "and the copy's own values, once");
        for (id, i) in other.doc.instances() {
            assert_eq!(block.type_of(i.set), block.type_named("Wide"));
            assert!(block.has_own_values(i.set));
            assert!(near(size(&other, id), 750.0, 400.0));
        }
    }

    /// The dimension of the drawing that follows the variable called `name`.
    fn dimension_of(ed: &Editor, name: &str) -> drift_core::ConstraintId {
        ed.doc
            .expressions()
            .find(|(_, e)| *e == name)
            .map(|(id, _)| id)
            .expect("a dimension following it")
    }

    /// #607 (review): a copy's value for a variable the block no longer has is dropped; it
    /// never becomes a value for a variable made in the same edit.
    #[test]
    fn a_copys_value_never_moves_to_a_new_variable() {
        let (mut ed, first, second, width) = two_tables();
        ed.edit_block(first);
        // The width's dimension gets another name: Width is unused and goes, Span is new.
        let dim = dimension_of(&ed, "Width");
        ed.type_dimension_text(dim, "Span").unwrap();
        ed.finish_block_edit();
        let block = ed.doc.instance(first).unwrap().block;
        let sketch = ed.doc.block(block).unwrap().sketch.clone().unwrap();
        assert!(sketch.variable_named("Width").is_none());
        let span = sketch.variable_named("Span").expect("the new variable");
        assert_ne!(span, width, "a new variable, a new id");
        // The copy that had a width of its own shows the block as drawn.
        assert!(near(size(&ed, second), 600.0, 400.0));
        ed.selected_instances = [second].into();
        let values = ed.copy_values();
        assert_eq!(values.len(), 1);
        assert_eq!((values[0].name.as_str(), values[0].own), ("Span", false));
    }

    /// #607 (review): a block that stops being parametric leaves no copy naming a set; a
    /// set made later is that copy's only when it is given it.
    #[test]
    fn a_copy_of_a_block_made_plain_shows_it_as_drawn() {
        let (mut ed, first, second, _) = two_tables();
        ed.edit_block(first);
        let all: Vec<_> = ed.doc.constraints().map(|(id, _)| id).collect();
        ed.remove_relations(&all);
        ed.finish_block_edit();
        let block = ed.doc.instance(first).unwrap().block;
        assert!(!ed.doc.block(block).unwrap().is_parametric());
        assert_eq!(
            ed.doc.instance(second).unwrap().set,
            drift_core::blocks::AS_DRAWN
        );
        assert!(near(size(&ed, second), 600.0, 400.0));
        // One step back: the block, its sets and the copy's are all as they were.
        ed.undo();
        assert!(near(size(&ed, second), 900.0, 400.0));
    }

    /// #607 (review): the drawing's own variable of the same name is not the block's. The
    /// block's comes in under a free name, and an edit with nothing done changes nothing.
    #[test]
    fn a_drawing_variable_of_the_same_name_leaves_the_block_alone() {
        let (mut ed, first, second, _) = two_tables();
        let mine = ed
            .add_variable("Width", "100", drift_core::Kind::Length)
            .unwrap();
        let block = ed.doc.instance(first).unwrap().block;
        let before = ed.doc.block(block).unwrap().clone();
        ed.edit_block(first);
        assert!(
            ed.out
                .info
                .as_deref()
                .is_some_and(|n| n.contains("Width_2"))
        );
        assert!(ed.doc.variable_named("Width_2").is_some());
        ed.finish_block_edit();
        assert_eq!(ed.doc.block(block).unwrap(), &before, "nothing was done");
        assert_eq!(ed.doc.variable(mine).unwrap().expr, "100 mm");
        assert!(ed.doc.variable_named("Width_2").is_none());
        assert!(near(size(&ed, first), 600.0, 400.0));
        assert!(near(size(&ed, second), 900.0, 400.0));
        // Changed under its name for now, it is the block's Width that changes.
        ed.edit_block(first);
        let w = ed.doc.variable_named("Width_2").unwrap();
        ed.set_variable(w, "300").unwrap();
        ed.finish_block_edit();
        let sketch = ed.doc.block(block).unwrap().sketch.clone().unwrap();
        let width = sketch.variable_named("Width").expect("its own name again");
        assert_eq!(sketch.variable(width).unwrap().expr, "300 mm");
        assert!(sketch.expressions().any(|(_, e)| e == "Width"));
        assert!(near(size(&ed, first), 300.0, 400.0));
        assert_eq!(ed.doc.variable(mine).unwrap().expr, "100 mm");
    }

    /// #607 (review): while a block is edited upright through a turned copy, what is on the
    /// drawing isn't where that copy puts it, so its base point can't be picked there.
    #[test]
    fn the_base_point_waits_for_finish_through_a_turned_copy() {
        let (mut ed, first, _, _) = two_tables();
        let block = ed.doc.instance(first).unwrap().block;
        ed.place_instance(block, DVec2::new(9000.0, 0.0), 90.0, false);
        let turned = *ed.selected_instances.iter().next().unwrap();
        let before = *ed.doc.instance(first).unwrap();
        ed.edit_block(turned);
        assert!(ed.set_base_point(turned, DVec2::new(9600.0, 0.0)).is_err());
        assert_eq!(*ed.doc.instance(first).unwrap(), before);
        ed.finish_block_edit();
        // Through an upright copy it moves, and nothing moves on the drawing.
        let was = ed.instance_bounds(turned);
        ed.edit_block(first);
        let corner = before.at + DVec2::new(600.0, 0.0);
        ed.set_base_point(first, corner).unwrap();
        ed.finish_block_edit();
        assert_eq!(ed.doc.instance(first).unwrap().at, corner);
        let now = ed.instance_bounds(turned);
        assert!((now.min - was.min).length() < 1e-6 && (now.max - was.max).length() < 1e-6);
        assert!(near(size(&ed, first), 600.0, 400.0));
    }

    /// A plain block (nothing relates its curves) is as it always was, and a block edited
    /// through a turned copy keeps no relations (they would not be level in the block).
    #[test]
    fn a_block_without_relations_stays_plain() {
        let (mut ed, lines) = square();
        ed.selection = lines;
        let copy = ed.make_block("Tile").unwrap();
        let block = ed.doc.instance(copy).unwrap().block;
        assert!(!ed.doc.block(block).unwrap().is_parametric());
        assert!(ed.picked_parametric_block().is_none());
        assert!(ed.copy_values().is_empty());
        ed.place_instance(block, DVec2::new(3000.0, 0.0), 30.0, false);
        let turned = *ed.selected_instances.iter().next().unwrap();
        ed.edit_block(turned);
        let line = ed
            .doc
            .iter()
            .find(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id)
            .unwrap();
        let _ = ed.add_constraints("Level", &[drift_core::Constraint::Horizontal { line }]);
        ed.finish_block_edit();
        assert!(!ed.doc.block(block).unwrap().is_parametric());
        assert_eq!(ed.doc.block(block).unwrap().items.len(), 4);
    }

    #[test]
    fn make_place_explode_and_edit_blocks() {
        let (mut ed, lines) = square();
        ed.selection = lines;
        let copy = ed.make_block("Table").unwrap();
        // The geometry became one copy, based at its centre.
        assert_eq!(ed.doc.iter().count(), 0);
        let i = *ed.doc.instance(copy).unwrap();
        assert_eq!(i.at, DVec2::new(200.0, 200.0));
        assert_eq!(ed.instance_at(DVec2::new(400.0, 100.0), 1.0), Some(copy));
        assert_eq!(
            ed.instance_at(DVec2::new(250.0, 250.0), 1.0),
            Some(copy),
            "inside"
        );
        assert!(ed.make_block("Table").is_err(), "names are unique");
        // A second copy, turned and mirrored.
        let b = i.block;
        ed.place_instance(b, DVec2::new(1000.0, 0.0), 90.0, true);
        assert_eq!(ed.copy_counts()[&b], 2);
        // Editing the block in place changes every copy.
        ed.edit_block(copy);
        assert!(ed.open_group.is_some());
        assert_eq!(ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count(), 4);
        let a = ed.doc.add_point(DVec2::new(0.0, 0.0));
        let c = ed.doc.add_point(DVec2::new(400.0, 400.0));
        ed.doc.begin();
        let diag = ed.doc.add_line(a, c).unwrap();
        ed.commit("Line");
        assert!(
            ed.doc
                .group(ed.open_group.unwrap())
                .unwrap()
                .members
                .contains(&diag)
        );
        ed.finish_block_edit();
        assert_eq!(ed.doc.iter().count(), 0, "temporary geometry removed");
        assert_eq!(ed.doc.block(b).unwrap().items.len(), 5);
        let second = ed.doc.instances().map(|(id, _)| id).max().unwrap();
        assert_eq!(ed.doc.instance_items(second).len(), 5);
        // Explode the second copy: connected geometry, the copy gone.
        ed.selected_instances = [second].into();
        ed.explode_selected();
        assert_eq!(ed.doc.instances().count(), 1);
        assert_eq!(ed.doc.iter().filter(|(_, e)| !e.kind.is_point()).count(), 5);
        assert_eq!(
            ed.doc.iter().filter(|(_, e)| e.kind.is_point()).count(),
            4,
            "shared corners"
        );
        ed.undo();
        assert_eq!(ed.doc.instances().count(), 2);
    }

    #[test]
    fn blocks_keep_their_fills() {
        use drift_core::FillKind;
        let (mut ed, lines) = square();
        if let FillKind::Hatch(h) = &mut ed.prefs.fill_style.kind {
            h.angle = 30.0;
        }
        ed.add_fill_at(DVec2::new(100.0, 100.0)).unwrap();
        ed.selected_fills.clear();
        ed.selection = lines;
        let copy = ed.make_block("Rug").unwrap();
        // The hatch went into the block, about its base point.
        assert_eq!(ed.doc.fills().count(), 0);
        let b = ed.doc.instance(copy).unwrap().block;
        let kept = ed.doc.block(b).unwrap().fills.clone();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].seed, DVec2::new(-100.0, -100.0));
        // Each copy hatches its own square, the pattern turned with it.
        ed.place_instance(b, DVec2::new(1000.0, 0.0), 90.0, false);
        let fills = ed.copy_fills();
        assert_eq!(fills.len(), 2);
        assert!(
            fills
                .iter()
                .all(|c| (c.region.area - 160_000.0).abs() < 1e-6)
        );
        let turned = fills.iter().find(|c| c.instance != copy).unwrap();
        let FillKind::Hatch(h) = &turned.fill.kind else {
            panic!("a hatch");
        };
        assert!((h.angle - 120.0).abs() < 1e-9, "{}", h.angle);
        // The eyedropper picks up a copy's hatch as it shows.
        ed.prefs.fill_style.kind = FillKind::Solid;
        ed.pick_up_fill_style(DVec2::new(1000.0, 10.0)).unwrap();
        assert!(
            matches!(&ed.prefs.fill_style.kind, FillKind::Hatch(h) if (h.angle - 120.0).abs() < 1e-9)
        );
        // Exploding a copy hatches the area of its new curves.
        let turned = turned.instance;
        ed.selected_instances = [copy].into();
        ed.explode_selected();
        let (exploded, f) = ed.doc.fills().next().unwrap();
        assert_eq!(f.boundary.len(), 4);
        assert!(!ed.fill_shapes()[&exploded].lost);
        // Editing in place: the copy's hatch is an ordinary one until editing finishes.
        ed.edit_block(turned);
        assert_eq!(ed.doc.fills().count(), 2);
        assert!(ed.copy_fills().is_empty(), "the copy being edited");
        ed.finish_block_edit();
        assert_eq!(ed.doc.fills().count(), 1);
        assert_eq!(ed.doc.block(b).unwrap().fills.len(), 1);
        assert_eq!(ed.copy_fills().len(), 1);
    }

    /// Every copy's curves on the drawing, by copy.
    fn drawn(ed: &Editor) -> Vec<Vec<Shape>> {
        ed.doc
            .instances()
            .map(|(id, _)| ed.doc.instance_items(id).iter().map(|i| i.shape).collect())
            .collect()
    }

    fn same(a: &[Vec<Shape>], b: &[Vec<Shape>]) -> bool {
        let close = |p: DVec2, q: DVec2| p.distance(q) < 1e-9;
        a.len() == b.len()
            && a.iter().zip(b).all(|(a, b)| {
                a.len() == b.len()
                    && a.iter().zip(b).all(|(s, t)| match (s, t) {
                        (Shape::Line { a, b }, Shape::Line { a: c, b: d }) => {
                            close(*a, *c) && close(*b, *d)
                        }
                        _ => s == t,
                    })
            })
    }

    #[test]
    fn setting_the_base_point_keeps_every_copy_in_place() {
        use drift_core::FillKind;
        let (mut ed, lines) = square();
        ed.add_fill_at(DVec2::new(100.0, 100.0)).unwrap();
        ed.selected_fills.clear();
        ed.selection = lines;
        // Made with its base point at a corner, not the middle.
        let first = ed.make_block_at("Plate", Some(DVec2::ZERO)).unwrap();
        let b = ed.doc.instance(first).unwrap().block;
        assert_eq!(ed.doc.instance(first).unwrap().at, DVec2::ZERO);
        assert_eq!(ed.doc.block(b).unwrap().bounds().min, DVec2::ZERO);
        // A second copy turned, mirrored and scaled.
        ed.place_instance(b, DVec2::new(1000.0, 0.0), 90.0, true);
        let second = ed.doc.instances().map(|(id, _)| id).max().unwrap();
        let mut i = *ed.doc.instance(second).unwrap();
        i.scale = 0.5;
        ed.doc.begin();
        ed.doc.set_instance(second, i).unwrap();
        ed.commit("Scale");
        let before = drawn(&ed);
        let fills_before: Vec<DVec2> = ed
            .copy_fills()
            .iter()
            .map(|c| c.region.outer.polygon(drift_core::tolerance::FLATTEN_MM)[0])
            .collect();
        // And one on a sheet's paper, at a twentieth, turned.
        let sheet = ed.doc.add_sheet(drift_core::Sheet::new("A-101"));
        let what = PaperSymbol::Block {
            block: b,
            scale: 0.05,
        };
        let symbol = SheetAnnotation::Symbol {
            what,
            at: DVec2::new(100.0, 100.0),
            angle: 90.0,
        };
        let symbol = ed.doc.add_sheet_annotation(sheet, symbol).unwrap();
        let steps = ed.history.undo_label().map(str::to_owned);
        // The far corner of the second copy becomes the base point.
        let corner = ed
            .doc
            .instance(second)
            .unwrap()
            .apply(DVec2::new(400.0, 400.0));
        ed.set_base_point(second, corner).unwrap();
        assert_eq!(ed.history.undo_label(), Some("Set base point"));
        // The block's own coordinates moved; the copies' insertion points followed.
        let block = ed.doc.block(b).unwrap();
        assert_eq!(block.bounds().max, DVec2::ZERO);
        // (400 × 400 at a twentieth, a quarter turn on.)
        let Some(SheetAnnotation::Symbol { at, .. }) = ed.doc.sheet_annotation(sheet, symbol)
        else {
            panic!("the symbol");
        };
        assert!(at.distance(DVec2::new(80.0, 120.0)) < 1e-9, "{at}");
        assert_eq!(block.fills[0].seed, DVec2::new(-300.0, -300.0));
        assert!(ed.doc.instance(second).unwrap().at.distance(corner) < 1e-9);
        assert!(
            ed.doc
                .instance(first)
                .unwrap()
                .at
                .distance(DVec2::new(400.0, 400.0))
                < 1e-9
        );
        // Nothing moved on the drawing, fills included.
        assert!(
            same(&before, &drawn(&ed)),
            "{before:?}
{:?}",
            drawn(&ed)
        );
        let fills_after: Vec<DVec2> = ed
            .copy_fills()
            .iter()
            .map(|c| c.region.outer.polygon(drift_core::tolerance::FLATTEN_MM)[0])
            .collect();
        assert_eq!(fills_before.len(), fills_after.len());
        assert!(
            fills_before
                .iter()
                .zip(&fills_after)
                .all(|(a, b)| a.distance(*b) < 1e-6)
        );
        assert!(matches!(ed.copy_fills()[0].fill.kind, FillKind::Hatch(_)));
        // One undo step brings the old base point back.
        ed.undo();
        assert_eq!(ed.history.undo_label().map(str::to_owned), steps);
        assert_eq!(ed.doc.block(b).unwrap().bounds().min, DVec2::ZERO);
        assert_eq!(ed.doc.instance(first).unwrap().at, DVec2::ZERO);
        // The same base point again changes nothing (and adds no step).
        ed.redo();
        ed.set_base_point(first, DVec2::new(400.0, 400.0)).unwrap();
        assert_eq!(ed.history.undo_label(), Some("Set base point"));
        ed.undo();
        assert_eq!(ed.history.undo_label().map(str::to_owned), steps);
    }

    #[test]
    fn the_base_point_moves_while_a_block_is_edited() {
        let (mut ed, lines) = square();
        ed.selection = lines;
        let copy = ed.make_block("Table").unwrap();
        let b = ed.doc.instance(copy).unwrap().block;
        ed.place_instance(b, DVec2::new(1000.0, 0.0), 90.0, false);
        let before = drawn(&ed);
        ed.edit_block(copy);
        assert_eq!(ed.base_point_cross(false), Some(DVec2::new(200.0, 200.0)));
        ed.set_base_point(copy, DVec2::ZERO).unwrap();
        assert_eq!(ed.base_point_cross(false), Some(DVec2::ZERO));
        ed.finish_block_edit();
        assert_eq!(ed.doc.block(b).unwrap().bounds().min, DVec2::ZERO);
        assert!(same(&before, &drawn(&ed)));
        assert_eq!(ed.base_point_cross(false), None);
    }

    #[test]
    fn library_blocks_are_added_once_and_purged() {
        let lib = crate::library::all();
        let doors: Vec<_> = lib
            .iter()
            .filter(|e| e.category == crate::library::Category::Doors)
            .collect();
        let (mut ed, _) = square();
        assert_eq!(ed.add_library_blocks(doors.iter().copied()), doors.len());
        assert_eq!(ed.add_library_blocks(doors.iter().copied()), 0, "only once");
        let door = ed.library_block(doors[0]);
        assert_eq!(ed.doc.blocks().count(), doors.len(), "already there");
        ed.place_instance(door, DVec2::ZERO, 0.0, false);
        assert_eq!(ed.purge_unused_blocks(), doors.len() - 1);
        assert_eq!(ed.doc.blocks().count(), 1);
        assert_eq!(ed.purge_unused_blocks(), 0, "the placed one stays");
        ed.undo();
        assert_eq!(ed.doc.blocks().count(), doors.len());
    }

    /// Another size of a door takes its place where it is, and the size is added once.
    #[test]
    fn a_copy_takes_another_library_size_in_one_step() {
        use crate::library::{entry, sizes_of};
        let (mut ed, _) = square();
        let name = "Door – Single Swing – 36\"";
        let wide = ed.library_block(entry(name).unwrap());
        ed.place_instance(wide, DVec2::new(100.0, 50.0), 90.0, true);
        let (id, before) = ed.doc.instances().map(|(id, i)| (id, *i)).next().unwrap();
        ed.selected_instances = [id].into();
        let sizes = sizes_of(name);
        let narrow = *sizes.iter().find(|e| e.type_name == "32\"").unwrap();
        let steps = ed.history.undo_depth();
        ed.replace_with_library(narrow);
        assert_eq!(ed.history.undo_depth(), steps + 1);
        assert_eq!(ed.history.undo_label(), Some("Change size"));
        let block = ed.doc.block_named(&narrow.block.name).expect("added");
        let after = *ed.doc.instance(id).unwrap();
        assert_eq!(after, Instance { block, ..before });
        // Back and forth adds neither again.
        ed.replace_with_library(entry(name).unwrap());
        ed.replace_with_library(narrow);
        assert_eq!(ed.doc.blocks().count(), 2);
        for _ in 0..3 {
            ed.undo();
        }
        assert_eq!(*ed.doc.instance(id).unwrap(), before);
        assert!(ed.doc.block_named(&narrow.block.name).is_none());
    }

    /// #615: a block goes with all its copies in one undo step, and picks of them are
    /// dropped; one open for editing is refused.
    #[test]
    fn a_block_is_deleted_with_its_copies() {
        let lib = crate::library::all();
        let (mut ed, _) = square();
        let door = ed.library_block(&lib[0]);
        ed.place_instance(door, DVec2::ZERO, 0.0, false);
        ed.place_instance(door, DVec2::new(5000.0, 0.0), 0.0, false);
        let a = ed.doc.instances().next().unwrap().0;
        ed.selected_instances.insert(a);
        let blocks = ed.doc.blocks().count();
        assert_eq!(ed.unused_blocks(), Vec::<BlockId>::new());
        ed.delete_block(door).unwrap();
        assert!(ed.doc.block(door).is_none());
        assert_eq!(ed.doc.instances().count(), 0);
        assert!(ed.selected_instances.is_empty());
        assert_eq!(ed.doc.blocks().count(), blocks - 1);
        ed.undo();
        assert!(ed.doc.block(door).is_some());
        assert_eq!(ed.doc.instances().count(), 2, "undo brings the copies back");
        ed.edit_block(a);
        assert!(ed.delete_block(door).is_err(), "not while it is edited");
        assert!(ed.doc.block(door).is_some());
    }

    /// The issue's case (#354): a library chair placed twice, well apart, one opened for
    /// editing: its group is named as the block (the canvas tag adds "Editing"), and nothing
    /// counts as overlapping.
    #[test]
    fn block_edit_is_named_as_the_block_and_overlaps_nothing() {
        let mut ed = Editor::new(Document::new());
        let chair = ed.library_block(crate::library::entry("Chair – Desk").expect("chair"));
        ed.place_instance(chair, DVec2::ZERO, 0.0, false);
        ed.place_instance(chair, DVec2::new(900.0, 0.0), 0.0, false);
        let copy = ed.doc.instances().map(|(id, _)| id).min().unwrap();
        ed.edit_block(copy);
        let group = ed.open_group.expect("open");
        assert_eq!(ed.doc.group(group).unwrap().name, "Chair – Desk");
        assert!(ed.overlapping().is_empty(), "{:?}", ed.overlapping());
        assert!(ed.overlapping_instances().is_empty());
    }

    /// #607 slice 3: a value typed for a copy or a type that breaks the block's limits is
    /// refused, naming the limit; a drag's value is the caller's to keep within them.
    #[test]
    fn values_outside_a_blocks_limits_are_refused() {
        use crate::parametric::Limit;
        let (mut ed, first, second, width) = two_tables();
        let block = ed.doc.instance(first).unwrap().block;
        // (The second copy is 900 wide already: narrowing below it leaves it as it is.)
        ed.set_value_limit(block, width, Limit::Min, "500").unwrap();
        ed.set_value_limit(block, width, Limit::Max, "800").unwrap();
        ed.set_value_limit(block, width, Limit::Step, "100")
            .unwrap();
        assert!(near(size(&ed, second), 900.0, 400.0));
        ed.selected_instances = [first].into();
        let below = ed.set_copy_value(width, "400").unwrap_err().to_string();
        assert!(below.contains("below its least"), "{below}");
        let above = ed.set_copy_value(width, "1000").unwrap_err().to_string();
        assert!(above.contains("above its most"), "{above}");
        let between = ed.set_copy_value(width, "650").unwrap_err().to_string();
        assert!(between.contains("between steps"), "{between}");
        assert!(near(size(&ed, first), 600.0, 400.0), "nothing changed");
        ed.set_copy_value(width, "700").unwrap();
        assert!(near(size(&ed, first), 700.0, 400.0));
        // A copy out of range already can change its other values; its width may go back
        // in range but not further out.
        ed.selected_instances = [second].into();
        assert!(ed.set_copy_value(width, "1000").is_err());
        ed.set_copy_value(width, "800").unwrap();
        // Types keep to them too, typed or pasted.
        let ty = ed
            .add_type(block, "Long", &[(width, "800".into())].into())
            .unwrap();
        assert!(
            ed.add_type(block, "Huge", &[(width, "3000".into())].into())
                .is_err()
        );
        assert!(
            ed.set_type_values(block, ty, &[(width, "850".into())].into())
                .is_err()
        );
        let pasted = ed
            .paste_types(block, "Type\tWidth\nWide\t2000\n")
            .unwrap_err();
        assert!(pasted.to_string().starts_with("Wide: "), "{pasted}");
        // A least above the most, or a step of nothing, is refused; empty text clears.
        assert!(ed.set_value_limit(block, width, Limit::Min, "900").is_err());
        assert!(ed.set_value_limit(block, width, Limit::Step, "0").is_err());
        assert!(
            ed.set_value_limit(block, width, Limit::Max, "Width")
                .is_err()
        );
        ed.set_value_limit(block, width, Limit::Max, "").unwrap();
        ed.set_value_limit(block, width, Limit::Step, "").unwrap();
        ed.selected_instances = [first].into();
        ed.set_copy_value(width, "1000").unwrap();
        // Undo takes a limit back like any change.
        ed.undo();
        ed.undo();
        assert_eq!(ed.value_limits(block)[&width].step, Some(100.0));
    }

    /// #607 slice 3: Check types draws every type, the copies' own values and each limited
    /// value at its least and most, and lists what breaks a limit or can't be drawn.
    #[test]
    fn check_types_lists_what_breaks_a_limit_or_cant_be_drawn() {
        use crate::parametric::Limit;
        let (mut ed, first, _, width) = two_tables();
        let block = ed.doc.instance(first).unwrap().block;
        ed.add_type(block, "Small", &[(width, "300".into())].into())
            .unwrap();
        let clean = ed.check_types(block).unwrap();
        assert!(clean.problems.is_empty(), "{:?}", clean.problems);
        // Limits that leave Small and the 900 copy out, and a least of nothing, which the
        // table can't be drawn with.
        ed.set_value_limit(block, width, Limit::Max, "800").unwrap();
        let outside = ed.set_value_limit(block, width, Limit::Min, "0").unwrap();
        assert_eq!(outside, 0);
        let outside = ed.set_value_limit(block, width, Limit::Min, "400").unwrap();
        assert_eq!(outside, 1, "Small");
        ed.set_value_limit(block, width, Limit::Min, "0").unwrap();
        let check = ed.check_types(block).unwrap();
        let said = |what: &str| {
            check
                .problems
                .iter()
                .find(|p| p.what.starts_with(what))
                .map(|p| p.why.clone())
        };
        assert!(
            said("A copy of the block as drawn")
                .unwrap()
                .contains("above its most")
        );
        let least = said("Width at its least").expect("the least tried");
        assert!(least.contains("can't be drawn"), "{least}");
        assert!(said("Width at its most").is_none());
        assert!(said("Small").is_none());
        assert!(check.drawn >= 4);
        // Nothing was changed by checking.
        assert!(ed.history.undo_label() == Some("Set limits"));
    }
}
