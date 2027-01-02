//! What is picked: deleting, duplicating, chains, groups, construction, bounds and locks.

use super::*;
use crate::build::BuildObject;
use crate::picks_at::{reach, within_twice};
use drift_core::LayerId;

/// The curves drawn on top of earlier ones ([`Editor::overlapping`]), kept from one revision
/// to the next.
#[derive(Default)]
pub(crate) struct Overlaps {
    revision: u64,
    lineage: u64,
    /// Each curve on top, with the earlier curves it is over.
    over: BTreeMap<EntityId, BTreeSet<EntityId>>,
    /// Each curve under, with the later curves over it.
    under: HashMap<EntityId, BTreeSet<EntityId>>,
    /// The entities walls owned (left out of the search) as of `revision`: one that joins or
    /// leaves them (Make walls, Explode, their undo) is looked at again though it is
    /// otherwise unchanged.
    walled: HashSet<EntityId>,
    /// Every curve of a big drawing where it was at `revision`: moved from there all by one
    /// offset, they overlap as they did (#253). Empty when not known.
    curves: Vec<(EntityId, Shape)>,
    /// How far from the origin they reached when all of them were last looked at.
    reach: f64,
    found: std::rc::Rc<Vec<EntityId>>,
}

/// Entities from which the overlaps keep where each curve was (a small drawing is looked
/// through again in no time).
const MANY_CURVES: usize = 2048;

impl Overlaps {
    /// Let go of where the curves were: the next big change looks through them all.
    pub(super) fn rest(&mut self) {
        self.curves = Vec::new();
    }

    fn add(&mut self, upper: EntityId, lower: EntityId) {
        self.over.entry(upper).or_default().insert(lower);
        self.under.entry(lower).or_default().insert(upper);
    }
}

/// Block copies placed exactly on another copy of the same block, as last found.
pub(crate) struct CopyOverlaps {
    revision: u64,
    lineage: u64,
    found: std::rc::Rc<Vec<drift_core::InstanceId>>,
}

/// The layer of what is picked (see [`Editor::picked_layer`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PickedLayer {
    /// The active element's layer, or the one layer everything picked is on.
    pub layer: Option<LayerId>,
    /// How many layers the pick is on.
    pub layers: usize,
}

impl Editor {
    pub fn delete_selection(&mut self) {
        self.delete_selection_with(&[]);
    }

    /// Delete the selection and the picked text, annotations and dimensions, with
    /// `constraints` (the app's picked dimension or relation), as one undo step.
    pub fn delete_selection_with(&mut self, constraints: &[ConstraintId]) {
        let notes = self.picked_notes();
        let mut dims = self.picked_dimensions();
        dims.extend(constraints);
        if self.selection.is_empty()
            && self.selected_fills.is_empty()
            && notes.is_empty()
            && dims.is_empty()
            && self.selected_instances.is_empty()
            && self.selected_texts.is_empty()
        {
            if let Some(room) = self.picked_room().filter(|_| dims.is_empty()) {
                self.doc.begin();
                self.doc.remove_room(room);
                self.commit("Delete");
                self.selected_room = None;
            }
            return;
        }
        // (Before the picks are taken.)
        let arrays = self.selected_arrays();
        self.settle_open_array();
        self.doc.begin();
        self.leave_out_picked();
        for id in std::mem::take(&mut self.selected_texts) {
            self.doc.remove_text(id);
        }
        for id in std::mem::take(&mut self.selected_instances) {
            self.doc.remove_instance(id);
        }
        // (A grid line picked by its bubble goes whole; one on a locked layer stays.)
        let grid = |n: &drift_core::AnnotationId| self.grid_line(*n);
        let locked =
            |n: &drift_core::AnnotationId| grid(n).is_some_and(|line| self.is_locked(line));
        let (held, notes): (Vec<_>, Vec<_>) = notes.into_iter().partition(locked);
        let grids: Vec<EntityId> = notes.iter().filter_map(grid).collect();
        if !held.is_empty() {
            self.out.notice = Some("On a locked layer: unlock it to delete the grid line".into());
        }
        for id in notes {
            self.doc.remove_annotation(id);
        }
        for id in dims {
            self.doc.remove_constraint(id);
        }
        self.selected_annotation = None;
        self.annotation_picks.clear();
        // (An array's copy keeps the source's fill, unless the array goes, or that fill does.)
        let kept: BTreeSet<drift_core::FillId> = (self.doc.arrays())
            .filter(|(id, _)| !arrays.contains(id))
            .flat_map(|(_, a)| &a.made.fills)
            .filter(|((_, of), _)| !self.selected_fills.contains(of))
            .map(|(_, made)| *made)
            .collect();
        for id in std::mem::take(&mut self.selected_fills) {
            if kept.contains(&id) {
                self.out.notice = Some(crate::arrays::FOLLOWS.into());
            } else {
                self.doc.remove_fill(id);
            }
        }
        // Picked openings go (their walls close up), not their walls.
        let mut kept_out: BTreeSet<EntityId> = BTreeSet::new();
        for o in self.selected_openings() {
            kept_out.extend(self.build_picks(BuildObject::Opening(o)));
            if let Some(op) = self.doc.opening(o).cloned() {
                self.doc.remove_opening(o);
                self.doc.delete(op.made.entities().collect::<Vec<_>>());
            }
        }
        self.keep_profile_open();
        let (trim, cut) = self.cut_picked_trim();
        let curves: Vec<EntityId> = self
            .selection
            .iter()
            .copied()
            .filter(|id| !trim.contains(id))
            .chain(cut)
            .chain(grids.into_iter().filter(|l| !self.selection.contains(l)))
            .filter(|id| !kept_out.contains(id) && self.doc.contains(*id))
            .collect();
        self.delete_curves(curves);
        self.commit("Delete");
    }

    /// Copy the selection in place (Blender's Shift+D): the curves with their points, the
    /// relations and dimensions among them, fills and hatches of copied areas, and picked
    /// block copies, text and annotations. The copies become the selection. Openings picked
    /// without their wall are copied in it, alongside
    /// ([`duplicate_openings_in`](Self::duplicate_openings_in)). Returns how many things were
    /// copied.
    pub fn duplicate_selection(&mut self) -> usize {
        let picked = self.picked();
        if picked.curves.is_empty()
            && picked.instances.is_empty()
            && picked.texts.is_empty()
            && picked.annotations.is_empty()
        {
            return 0;
        }
        // Openings picked without their wall don't copy with the rest (their wall makes
        // them): each is copied in its wall, alongside.
        let lone = self.movable_ids(&picked.curves).slides;
        let source = self.doc.clone();
        self.doc.begin();
        let made = crate::clipboard::copy_into(&source, &mut self.doc, &picked, DVec2::ZERO, true);
        let openings = self.duplicate_openings_in(&lone);
        if made.is_empty() && openings.is_empty() {
            self.doc.rollback();
            self.sync();
            return 0;
        }
        if picked.instances.is_empty()
            && picked.texts.is_empty()
            && picked.fills.is_empty()
            && crate::grids::only_grids(
                &source,
                &picked.curves.iter().copied().collect(),
                picked
                    .annotations
                    .iter()
                    .filter_map(|n| source.annotation(*n)),
            )
        {
            self.name_grids_on(&made.annotations);
        }
        self.commit("Duplicate");
        self.selection = picked
            .curves
            .iter()
            .filter_map(|id| made.entities.get(id).copied())
            .collect();
        self.pick_trim_of_paths();
        for o in &openings {
            let picks = self.build_picks(BuildObject::Opening(*o));
            self.selection.extend(picks);
        }
        let n = picked
            .curves
            .iter()
            .filter(|id| made.entities.contains_key(id))
            .count()
            + openings.len()
            + made.instances.len()
            + made.texts.len()
            + made.annotations.len();
        self.pick_made_copies(made.instances);
        self.selected_fills = made.fills;
        self.selected_texts = made.texts.into_iter().collect();
        self.selected_region = None;
        self.selected_annotation = None;
        self.annotation_picks = made
            .annotations
            .into_iter()
            .map(drift_core::AnnotationRef::Annotation)
            .collect();
        n
    }

    /// Curves drawn on top of other curves (the later-made one of each pair): the same line
    /// twice, or walls of abutting shapes that run along each other. They are easy to make
    /// by accident and confuse trimming and selection. Found once per change.
    ///
    /// After an edit only the curves it changed are looked at again (with what they are over
    /// and what is over them): a big drawing isn't searched through after every edit (#253).
    pub fn overlapping(&self) -> std::rc::Rc<Vec<EntityId>> {
        let revision = self.doc.revision();
        let mut cache = self.overlap_cache.borrow_mut();
        if let Some(c) = &*cache
            && c.revision == revision
            && c.lineage == self.doc.lineage()
        {
            return c.found.clone();
        }
        // (The changes since, if few and the index has them.)
        let changes = cache
            .as_ref()
            .filter(|_| self.index.is_current(&self.doc))
            .and_then(|c| self.doc.changes_since(c.lineage, c.revision))
            .filter(|ch| !ch.layers && ch.entities.len() <= self.doc.len() / 16);
        match (cache.as_mut(), changes) {
            (Some(c), Some(changes)) => {
                // Curves on a changed point changed with it.
                let mut changed: BTreeSet<EntityId> = changes.entities.iter().copied().collect();
                for &id in &changes.entities {
                    changed.extend(self.index.users_of(id));
                }
                // Walls taking curves in or letting them go change no entity.
                let walled = self.walled();
                changed.extend(c.walled.symmetric_difference(&walled).copied());
                c.walled = walled;
                for &id in &changed {
                    for lower in c.over.remove(&id).into_iter().flatten() {
                        if let Some(u) = c.under.get_mut(&lower) {
                            u.remove(&id);
                        }
                    }
                    for upper in c.under.remove(&id).into_iter().flatten() {
                        if let Some(o) = c.over.get_mut(&upper) {
                            o.remove(&id);
                        }
                    }
                }
                for &id in &changed {
                    for (upper, lower) in self.overlaps_of(id) {
                        c.add(upper, lower);
                    }
                }
                for id in &changed {
                    let now = self.index.shape(*id);
                    let is_curve = |e: &drift_core::Entity| !e.kind.is_point();
                    match (c.curves.binary_search_by_key(id, |(c, _)| *c), now) {
                        (Ok(at), Some(now)) => c.curves[at].1 = *now,
                        // (One made, deleted, hidden or shown.)
                        (Ok(_), None) => c.curves.clear(),
                        (Err(_), Some(_)) if self.doc.get(*id).is_some_and(is_curve) => {
                            c.curves.clear();
                        }
                        (Err(_), _) => {}
                    }
                }
                c.revision = revision;
                c.found = std::rc::Rc::new(
                    c.over
                        .iter()
                        .filter(|(_, lower)| !lower.is_empty())
                        .map(|(&id, _)| id)
                        .collect(),
                );
                c.found.clone()
            }
            (Some(c), None) if self.moved_as_one(c) => {
                for (id, was) in &mut c.curves {
                    if let Some(now) = self.index.shape(*id) {
                        *was = *now;
                    }
                }
                c.revision = revision;
                c.found.clone()
            }
            _ => {
                let mut c = Overlaps {
                    revision,
                    lineage: self.doc.lineage(),
                    walled: self.walled(),
                    ..Default::default()
                };
                let big = self.doc.len() >= MANY_CURVES;
                for (id, e) in self.doc.iter() {
                    if e.kind.is_point() {
                        continue;
                    }
                    for lower in self.under(id) {
                        c.add(id, lower);
                    }
                    if big && let Some(shape) = self.index.shape(id) {
                        c.curves.push((id, *shape));
                    }
                }
                c.reach = reach(c.curves.iter().map(|(_, s)| s));
                c.found = std::rc::Rc::new(c.over.keys().copied().collect());
                let found = c.found.clone();
                *cache = Some(c);
                found
            }
        }
    }

    /// Whether every curve of the drawing, the same ones, is where `c` had it but for one
    /// offset, with the same of them walls', and about as far from the origin as when they were
    /// looked through (curves lie on each other by a tolerance that grows with that).
    fn moved_as_one(&self, c: &Overlaps) -> bool {
        let Some((first, was)) = c.curves.first() else {
            return false;
        };
        let Some(now) = self.index.shape(*first) else {
            return false;
        };
        if c.lineage != self.doc.lineage() || !self.index.is_current(&self.doc) {
            return false;
        }
        let by = crate::fills::anchor(now) - crate::fills::anchor(was);
        let curves = (self.doc.iter())
            .filter(|(_, e)| !e.kind.is_point())
            .filter_map(|(id, _)| Some((id, self.index.shape(id)?)));
        let mut was = c.curves.iter();
        let same = curves.into_iter().all(|(id, now)| {
            was.next()
                .is_some_and(|(w, s)| *w == id && crate::fills::moved_by(s, now, by))
        });
        // (Against where they were looked through, not the last move: many short ones add up.)
        let far = reach(c.curves.iter().filter_map(|(id, _)| self.index.shape(*id)));
        same && was.next().is_none() && within_twice(far, c.reach) && c.walled == self.walled()
    }

    /// Block copies placed on another copy of the same block with the same turn, scale and
    /// mirroring (the later-made one of each pair): a stray Shift+D or paste leaves them
    /// stacked and invisible (#264). Found once per change over all the copies: a drawing
    /// has few, so no incremental re-check is kept, unlike for curves.
    pub fn overlapping_instances(&self) -> std::rc::Rc<Vec<drift_core::InstanceId>> {
        let (revision, lineage) = (self.doc.revision(), self.doc.lineage());
        let mut cache = self.copy_overlap_cache.borrow_mut();
        if let Some(c) = &*cache
            && c.revision == revision
            && c.lineage == lineage
        {
            return c.found.clone();
        }
        let found = std::rc::Rc::new(self.stacked_instances());
        *cache = Some(CopyOverlaps {
            revision,
            lineage,
            found: found.clone(),
        });
        found
    }

    /// The later-made copy of each pair of copies placed alike: O(n log n + Σ k²) over the n
    /// copies, k per block.
    fn stacked_instances(&self) -> Vec<drift_core::InstanceId> {
        let mut by_block: BTreeMap<
            drift_core::BlockId,
            Vec<(drift_core::InstanceId, &drift_core::Instance)>,
        > = BTreeMap::new();
        for (id, i) in self.doc.instances() {
            by_block.entry(i.block).or_default().push((id, i));
        }
        let alike = |a: &drift_core::Instance, b: &drift_core::Instance| {
            let turn = (a.angle - b.angle).rem_euclid(360.0);
            a.mirror == b.mirror
                && (turn <= 1e-9 || 360.0 - turn <= 1e-9)
                && (a.scale - b.scale).abs() <= 1e-9
                && a.at.distance(b.at) <= drift_core::tolerance::same(a.at.abs().max_element())
        };
        let mut found = Vec::new();
        for copies in by_block.values() {
            // (Ids rise as copies are made: the later one of each pair is listed.)
            for (k, (id, i)) in copies.iter().enumerate() {
                if copies[..k].iter().any(|(_, earlier)| alike(earlier, i)) {
                    found.push(*id);
                }
            }
        }
        found.sort_unstable();
        found
    }

    /// The overlapping curves as last found (not looked for again): what the status bar
    /// shows in the middle of a drag.
    pub fn overlapping_as_last_found(&self) -> std::rc::Rc<Vec<EntityId>> {
        self.overlap_cache
            .borrow()
            .as_ref()
            .map(|c| c.found.clone())
            .unwrap_or_default()
    }

    /// Every entity a wall or a sweep owns ([`Self::wall_geometry`]).
    fn walled(&self) -> HashSet<EntityId> {
        if !self.doc.has_walls() && !self.doc.has_sweeps() {
            return HashSet::new();
        }
        let owners = self.wall_owners();
        owners
            .of
            .iter()
            .filter(|(_, o)| o.wall().is_some() || matches!(o, drift_core::Owner::Sweep(_)))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Whether an entity is a wall's own geometry (its centreline, faces, ends, corners and
    /// jambs, or an opening's symbol): walls draw their pieces along each other and along
    /// the lines they were made from, so these never count as overlapping. Nor a sweep's: its
    /// first line can lie on its path.
    fn wall_geometry(&self) -> impl Fn(EntityId) -> bool + Clone + 'static {
        let any = self.doc.has_walls() || self.doc.has_sweeps();
        let owners = any.then(|| self.wall_owners());
        move |id| (owners.as_ref()).is_some_and(|o| o.wall(id).is_some() || o.sweep(id).is_some())
    }

    /// The earlier curves `id` is drawn over, as the index has the shapes.
    fn under(&self, id: EntityId) -> impl Iterator<Item = EntityId> + '_ {
        let walls = self.wall_geometry();
        let shape = self
            .index
            .shape(id)
            .filter(|s| {
                matches!(
                    s,
                    Shape::Line { .. } | Shape::Arc { .. } | Shape::Circle { .. }
                )
            })
            .filter(|_| !walls(id));
        shape.into_iter().flat_map(move |shape| {
            let walls = walls.clone();
            self.index.query(shape.bounds()).filter(move |&other| {
                other < id
                    && !walls(other)
                    && self
                        .index
                        .shape(other)
                        .is_some_and(|s| drift_geom::intersect::overlapping(shape, s))
            })
        })
    }

    /// The pairs (the curve on top, the earlier one it is over) `id` is in, as the index
    /// has the shapes.
    fn overlaps_of(&self, id: EntityId) -> impl Iterator<Item = (EntityId, EntityId)> + '_ {
        let over = |s: &Shape| {
            matches!(
                s,
                Shape::Line { .. } | Shape::Arc { .. } | Shape::Circle { .. }
            )
        };
        let walls = self.wall_geometry();
        let shape = self.index.shape(id).filter(|_| !walls(id));
        shape
            .into_iter()
            .flat_map(move |shape| self.index.query(shape.bounds()))
            .filter(move |&other| other != id && !walls(other))
            .filter_map(move |other| {
                let (upper, lower) = if other < id { (id, other) } else { (other, id) };
                let (a, b) = (self.index.shape(upper)?, self.index.shape(lower)?);
                (over(a) && drift_geom::intersect::overlapping(a, b)).then_some((upper, lower))
            })
    }

    /// The curves joined end to end with `start` (lines, arcs, elliptical arcs and pen curves
    /// meeting at shared end points; circles and ellipses stand alone), as Revit's Tab
    /// selects a chain of walls. The chain stays on the start's layer (#267), and there is
    /// none on a hidden layer. It stays in the start's figure (#439): a shape drawn
    /// separately isn't chained in where snapping made it share corners. Curves in no figure
    /// (from files saved before figures) chain with each other, as Tab always did.
    pub fn chain_of(&self, start: EntityId) -> BTreeSet<EntityId> {
        self.walk_chain(start, |p| self.doc.users_of(p).collect())
    }

    /// [`chain_of`](Self::chain_of), with the curves on a point as `users_of` finds them.
    pub(super) fn walk_chain(
        &self,
        start: EntityId,
        users_of: impl Fn(EntityId) -> Vec<EntityId>,
    ) -> BTreeSet<EntityId> {
        let mut chain = BTreeSet::new();
        let Some(layer) = self
            .doc
            .get(start)
            .filter(|e| !e.kind.is_point())
            .map(|e| e.layer)
        else {
            return chain;
        };
        if self.doc.layer(layer).is_some_and(|l| !l.visible) {
            return chain;
        }
        // A curve's end points, if it is on the chain's layer.
        let ends = |id: EntityId| -> Vec<EntityId> {
            self.doc
                .get(id)
                .filter(|e| e.layer == layer)
                .and_then(|e| e.kind.ends())
                .map_or_else(Vec::new, Vec::from)
        };
        let figure = self.doc.figure_of(start);
        let mut queue = vec![start];
        chain.insert(start);
        while let Some(c) = queue.pop() {
            for p in ends(c) {
                for u in users_of(p) {
                    if chain.contains(&u)
                        || self.is_locked(u)
                        || !ends(u).contains(&p)
                        || self.doc.figure_of(u) != figure
                    {
                        continue;
                    }
                    chain.insert(u);
                    queue.push(u);
                }
            }
        }
        chain
    }

    /// Tab over a curve: highlight its chain, to be picked by a click (Revit's Tab); Tab
    /// again goes back to the one curve. Returns the chain's size, 0 for the one curve, or
    /// `None` if the pointer isn't on a curve. (Where a click picks the whole chain, the
    /// other way round: down to the one curve, then back.)
    pub fn preview_chain(&mut self) -> Option<usize> {
        if let Some(n) = self.tab_whole_chain() {
            return Some(n);
        }
        let h = self
            .hovered
            .filter(|h| self.doc.get(*h).is_some_and(|e| !e.kind.is_point()))?;
        if self
            .chain_preview
            .as_ref()
            .is_some_and(|(_, set)| set.contains(&h))
        {
            self.chain_preview = None;
            return Some(0);
        }
        let mut chain = self.chain_of(h);
        if let Some(g) = self.open_group.and_then(|g| self.doc.group(g)) {
            chain.retain(|id| g.members.contains(id));
        }
        if chain.len() < 2 {
            self.chain_preview = None;
            return Some(0);
        }
        let n = chain.len();
        self.chain_preview = Some((h, chain));
        Some(n)
    }

    /// Tab with nothing under the pointer: widen the selection to whole chains. Returns how
    /// many curves are selected.
    pub fn select_chain(&mut self) -> usize {
        let seeds: Vec<EntityId> = match self.hovered {
            Some(h) if self.doc.get(h).is_some_and(|e| !e.kind.is_point()) => vec![h],
            _ => self.selection.iter().copied().collect(),
        };
        let mut chain = BTreeSet::new();
        for s in seeds {
            chain.extend(self.chain_of(s));
        }
        if chain.is_empty() {
            return 0;
        }
        self.seg_pick.clear();
        self.forget_clicks();
        // Within an open group, stay inside it.
        if let Some(g) = self.open_group.and_then(|g| self.doc.group(g)) {
            chain.retain(|id| g.members.contains(id));
        }
        self.selected_fills.clear();
        self.selected_region = None;
        self.selection = chain;
        self.expand_groups();
        self.selection.len()
    }

    /// Drawing construction geometry: the curves this transaction added become construction.
    pub(super) fn make_new_curves_construction(&mut self) {
        if !(self.prefs.draw_construction && self.drawing_curves) {
            return;
        }
        let generated = self.doc.generated_entities();
        for id in self.doc.created_in_transaction() {
            if !generated.contains(&id)
                && self
                    .doc
                    .get(id)
                    .is_some_and(|e| !e.kind.is_point() && e.style == LineKind::Solid)
            {
                self.doc.set_style(id, LineKind::Construction);
            }
        }
    }

    /// While a group is open for editing, what's drawn joins it: curves and standalone points
    /// created in the open transaction (a curve's own points ride along with it).
    pub(super) fn adopt_into_open_group(&mut self) {
        self.drop_lost_edit();
        let Some(g) = self.open_group else { return };
        let created = self.doc.created_in_transaction();
        // (Walls' faces belong to their walls, which belong through their centrelines.)
        let generated = self.doc.generated_entities();
        let new: Vec<EntityId> = created
            .into_iter()
            .filter(|id| !generated.contains(id))
            .filter(|id| {
                self.doc
                    .get(*id)
                    .is_some_and(|e| !e.kind.is_point() || self.doc.users_of(*id).next().is_none())
            })
            .collect();
        if !new.is_empty() {
            let _ = self.doc.add_group_members(g, new);
        }
    }

    /// What picking `id` selects: its whole group, unless that group is open (whatever the
    /// selection filter says: a group is picked whole, #261).
    pub fn pick_set(&self, id: EntityId) -> BTreeSet<EntityId> {
        // (A click on a wall's centreline may pick the wall whole: `clicked_whole`.)
        // An opening's symbol or jamb picks the opening; a wall's face, corner or end, the
        // wall: its centreline.
        if let Some(hit) = self.build_at(id).filter(|h| h.generated()) {
            let set = self.picked_by(hit);
            if !set.is_empty() {
                return set;
            }
        }
        // A piece of an offset picks the offset: every piece.
        if let Some(x) = self.offset_of(id) {
            let set = self.offset_pick_set(x);
            if !set.is_empty() {
                return set;
            }
        }
        // A line of a sweep picks the sweep.
        if let Some(s) = self.sweep_of(id) {
            return self.sweep_pick_set(s);
        }
        // A copy's curve picks its array: every copy (in the open one, that copy).
        if self.array_of(id).is_some() {
            return self.whole_copies([id]);
        }
        let set: BTreeSet<EntityId> = match self.doc.group_of(id) {
            Some(g) if self.open_group != Some(g) => self
                .doc
                .group(g)
                .map_or_else(|| [id].into(), |g| g.members.clone()),
            _ => [id].into(),
        };
        // With a filter on, a group gives only what the filter lets through.
        set.into_iter()
            .filter(|e| *e == id || self.prefs.pick_filter.allows(&self.doc, *e))
            .collect()
    }

    /// Widen the selection to whole groups (except the open one).
    pub fn expand_groups(&mut self) {
        // (Walls' faces picked by a box are their walls; an offset's pieces, the offset.)
        if self.doc.has_made() {
            let faces: Vec<EntityId> = self
                .selection
                .iter()
                .copied()
                .filter(|id| self.is_made(*id))
                .collect();
            for f in &faces {
                self.selection.remove(f);
            }
            let walls = self.walls_for_picks(faces);
            self.selection.extend(walls);
        }
        let mut extra = self.pick_sets(self.selection.iter().copied());
        // (A group's members on a locked or hidden layer stay out.)
        extra.retain(|id| self.can_stay_picked(*id));
        self.selection.extend(extra);
        self.expand_arrays();
        self.sync_group_fills();
    }

    /// What picking each of `ids` selects, together: [`pick_set`](Self::pick_set) of each,
    /// with each group, wall, opening and offset gathered once however many of its parts
    /// are among them (#317: a pick of a big group went members × members).
    pub(crate) fn pick_sets(&self, ids: impl IntoIterator<Item = EntityId>) -> BTreeSet<EntityId> {
        let ids: Vec<EntityId> = ids.into_iter().collect();
        // (A map of every grouped member pays only when looking each id up in every group
        // would cost more: many ids and many groups. A click in a drawing of many groups
        // looks in each.)
        let (groups, members) = self
            .doc
            .groups()
            .fold((0, 0), |(n, m), (_, g)| (n + 1, m + g.members.len()));
        let index = (ids.len() * groups > members.max(64)).then(|| self.doc.group_index());
        let group_of = |id: EntityId| match &index {
            Some(index) => index.get(&id).copied(),
            None => self.doc.group_of(id),
        };
        // (Whether each one gave anything: if not, its part falls through to the next
        // check, as in `pick_set`.)
        let mut built = HashMap::new();
        let mut offsets = HashMap::new();
        let mut sweeps = HashSet::new();
        let mut copies = Vec::new();
        let mut groups = HashSet::new();
        let mut out = BTreeSet::new();
        let gather = |set: BTreeSet<EntityId>, out: &mut BTreeSet<EntityId>| {
            let any = !set.is_empty();
            out.extend(set);
            any
        };
        for id in ids {
            if let Some(hit) = self.build_at(id).filter(|h| h.generated())
                && *built
                    .entry(hit.object())
                    .or_insert_with(|| gather(self.picked_by(hit), &mut out))
            {
                continue;
            }
            if let Some(x) = self.offset_of(id)
                && *offsets
                    .entry(x)
                    .or_insert_with(|| gather(self.offset_pick_set(x), &mut out))
            {
                continue;
            }
            if let Some(s) = self.sweep_of(id) {
                if sweeps.insert(s) {
                    out.extend(self.sweep_pick_set(s));
                }
                continue;
            }
            if self.array_of(id).is_some() {
                copies.push(id);
                continue;
            }
            out.insert(id);
            // With a filter on, a group gives only what the filter lets through.
            if let Some(g) = group_of(id)
                && self.open_group != Some(g)
                && groups.insert(g)
                && let Some(group) = self.doc.group(g)
            {
                out.extend(
                    group
                        .members
                        .iter()
                        .copied()
                        .filter(|e| self.prefs.pick_filter.allows(&self.doc, *e)),
                );
            }
        }
        if !copies.is_empty() {
            out.extend(self.whole_copies(copies));
        }
        out
    }

    /// The group (not the open one) a shape's fill goes with: the one its whole outline is
    /// in.
    pub fn fill_group(&self, fill: drift_core::FillId) -> Option<drift_core::GroupId> {
        let outline = self.shape_outline(fill)?;
        let g = self.doc.group_of(*outline.first()?)?;
        (self.open_group != Some(g) && outline.iter().all(|c| self.doc.group_of(*c) == Some(g)))
            .then_some(g)
    }

    /// A group picked whole picks its shapes' fills too (so a move, Duplicate, Copy or
    /// Delete takes them with it), and one no longer picked lets them go.
    pub fn sync_group_fills(&mut self) {
        let grouped: Vec<(drift_core::FillId, bool)> = self
            .doc
            .fills()
            .filter_map(|(f, _)| {
                self.fill_group(f)?;
                let outline = self.shape_outline(f)?;
                Some((f, outline.iter().all(|c| self.selection.contains(c))))
            })
            .collect();
        for (f, picked) in grouped {
            if picked && self.prefs.pick_filter.fills() {
                self.selected_fills.insert(f);
            } else {
                self.selected_fills.remove(&f);
            }
        }
    }

    /// Pick a shape's fill alone (its outline let go): its hatch's handles show without the
    /// transform box's.
    pub fn pick_fill_alone(&mut self, fill: drift_core::FillId) {
        self.prefs.fill_alone_picks = self.prefs.fill_alone_picks.saturating_add(1);
        self.selected_fills = [fill].into();
        self.selection.clear();
        self.selected_midpoints.clear();
        self.selected_region = None;
        self.selected_instances.clear();
        self.selected_texts.clear();
    }

    /// The fill of the shape picked whole (its outline, with or without its fill), when its
    /// fill can be picked on its own from here: a double-click inside, Alt-click or the
    /// menu's Edit fill. None inside a closed group (a double-click goes into the group
    /// first) and for anything else picked.
    pub fn picked_shape_fill(&self) -> Option<drift_core::FillId> {
        let first = *self.selection.first()?;
        if self.selected_fills.len() > 1
            || !self.selected_instances.is_empty()
            || !self.selected_texts.is_empty()
        {
            return None;
        }
        let fill = match self.selected_fills.first() {
            Some(f) => *f,
            None => {
                let path = self.doc.path_of(first)?;
                self.doc
                    .fills()
                    .find(|(_, f)| f.path == Some(path))
                    .map(|(id, _)| id)?
            }
        };
        let outline = self.shape_outline(fill)?;
        (outline.len() == self.selection.len()
            && outline.iter().all(|c| self.selection.contains(c))
            && self.fill_group(fill).is_none())
        .then_some(fill)
    }

    /// The group the selection is exactly, if any.
    pub fn selected_group(&self) -> Option<drift_core::GroupId> {
        let first = *self.selection.first()?;
        let g = self.doc.group_of(first)?;
        (self.doc.group(g)?.members == self.selection).then_some(g)
    }

    /// The points that define the curves among `ids` (a point among them is left out unless
    /// one of those curves uses it).
    pub(crate) fn points_of_curves<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a EntityId>,
    ) -> BTreeSet<EntityId> {
        self.doc.defining_points(
            ids.into_iter()
                .copied()
                .filter(|id| self.doc.get(*id).is_some_and(|e| !e.kind.is_point())),
        )
    }

    /// Group the selection (Ctrl/⌘+G). Curves' own points aren't members: the curves carry
    /// them.
    pub fn make_group(&mut self) -> Option<drift_core::GroupId> {
        // (A group would take its members out of the block being edited, and a block keeps
        // no groups.)
        if self.block_edit.is_some() {
            self.out.notice = Some("Finish editing the block to group what's in it".into());
            return None;
        }
        let referenced = self.points_of_curves(&self.selection);
        let members: BTreeSet<EntityId> = self
            .selection
            .iter()
            .copied()
            .filter(|id| !referenced.contains(id))
            .collect();
        if members.len() < 2 {
            self.out.notice = Some("Select two or more things to group".into());
            return None;
        }
        let n = self.doc.groups().count() + 1;
        self.doc.begin();
        let id = self
            .doc
            .add_group(drift_core::Group {
                name: format!("Group {n}"),
                members,
            })
            .ok();
        self.commit("Group");
        self.open_group = None;
        self.expand_groups();
        id
    }

    /// Dissolve the groups the selection belongs to (Ctrl/⌘+Shift+G).
    pub fn ungroup(&mut self) {
        // (The block being edited is held in a group of its own.)
        if self.block_edit.is_some() {
            return;
        }
        let groups: BTreeSet<drift_core::GroupId> = self
            .selection
            .iter()
            .filter_map(|id| self.doc.group_of(*id))
            .collect();
        if groups.is_empty() {
            return;
        }
        self.doc.begin();
        for g in groups {
            self.doc.remove_group(g);
        }
        self.commit("Ungroup");
        self.open_group = None;
    }

    /// Toggle construction style on the selection: if any selected curve is not construction,
    /// all become construction; otherwise all become solid.
    pub fn toggle_construction(&mut self) {
        let curves: Vec<_> = self
            .selection
            .iter()
            .copied()
            .filter(|id| self.doc.get(*id).is_some_and(|e| !e.kind.is_point()))
            .collect();
        if curves.is_empty() || !self.guard_owned(&curves, crate::walls::Op::Construction) {
            return;
        }
        let make_construction = curves.iter().any(|id| {
            self.doc
                .get(*id)
                .is_some_and(|e| e.style != LineKind::Construction)
        });
        let style = if make_construction {
            LineKind::Construction
        } else {
            LineKind::Solid
        };
        self.doc.begin();
        for id in curves {
            self.doc.set_style(id, style);
        }
        self.commit("Toggle construction");
    }

    /// The layer of what is picked (drift-releases#19): the [active](Self::active)
    /// element's (the last picked); else, if everything picked (curves and points, block
    /// copies, texts, fills) is on one layer, that one. An end or centre point counts as on
    /// its curve's layer. Also says on how many layers the pick is.
    pub fn picked_layer(&self) -> PickedLayer {
        // A point a shown curve uses is on that curve's layer, as far as the user can tell.
        let layer_of = |id: EntityId| -> Option<LayerId> {
            let e = self.doc.get(id)?;
            if e.kind.is_point()
                && let Some(curve) = self.index.users_of(id).next()
            {
                return self.doc.get(curve).map(|c| c.layer);
            }
            Some(e.layer)
        };
        let mut layers: BTreeSet<LayerId> = self
            .selection
            .iter()
            .filter_map(|id| layer_of(*id))
            .collect();
        layers.extend(
            self.selected_instances
                .iter()
                .filter_map(|id| self.doc.instance(*id).map(|i| i.layer)),
        );
        layers.extend(
            self.selected_texts
                .iter()
                .filter_map(|id| self.doc.text(*id).map(|t| t.layer)),
        );
        layers.extend(
            self.selected_fills
                .iter()
                .filter_map(|id| self.doc.fill(*id).map(|f| f.layer)),
        );
        let layer = match self.active().and_then(layer_of) {
            Some(l) => Some(l),
            None if layers.len() == 1 => layers.first().copied(),
            None => None,
        };
        PickedLayer {
            layer,
            layers: layers.len(),
        }
    }

    /// The active element: the one picked last by a click, while it is still picked (#333).
    /// A relation added between picked elements keeps it where it can, and the others
    /// conform to it. A click that picks a whole chain (#924) makes the curve clicked the
    /// active one. None after a box pick, a chain picked by Tab or an area's outline, or a
    /// pick that takes a whole group, wall or offset (but a plain click on a wall's poché or
    /// centreline makes the segment there active).
    pub fn active(&self) -> Option<EntityId> {
        self.active.filter(|id| self.selection.contains(id))
    }

    /// Make `id` the active element (see [`active`](Self::active)); None clears it.
    pub fn set_active(&mut self, id: Option<EntityId>) {
        self.active = id;
        // (Not again where the click that made it so is known, with what it picked.)
        if let Some(id) = id
            && !self.clicked_last(id)
        {
            self.note_click(clicked::On::Part(id), [id]);
        }
    }

    /// Select everything the filter lets through: every curve and standalone point, and (with
    /// their kinds on) the copies of blocks, sketch text and fills. Nothing hidden or locked.
    /// While a group or block is open for editing, only what's in it: its curves, points,
    /// walls and fills (no copies or texts).
    pub fn select_all(&mut self) {
        let scoped = self.edit_scope().is_some();
        let filter = self.prefs.pick_filter;
        // (Walls picked this way stay whole: no segment was clicked.)
        self.seg_pick.clear();
        self.forget_clicks();
        let shown = |doc: &drift_core::Document, layer: drift_core::LayerId| {
            doc.layer(layer).is_some_and(|l| l.visible && !l.locked)
        };
        self.selection = self
            .doc
            .iter()
            .filter(|(id, e)| {
                (!e.kind.is_point() || self.index.role(*id) == Some(PointRole::Standalone))
                    && filter.allows(&self.doc, *id)
                    && shown(&self.doc, e.layer)
                    && self.in_scope(*id)
            })
            .map(|(id, _)| id)
            .collect();
        self.selected_midpoints.clear();
        self.selected_region = None;
        if scoped {
            self.selected_instances.clear();
            self.selected_texts.clear();
        }
        if filter.blocks() && !scoped {
            self.selected_instances = self
                .doc
                .instances()
                .filter(|(_, i)| shown(&self.doc, i.layer))
                .map(|(id, _)| id)
                .collect();
        }
        if filter.texts() && !scoped {
            self.selected_texts = self
                .doc
                .texts()
                .filter(|(_, t)| shown(&self.doc, t.layer))
                .map(|(id, _)| id)
                .collect();
        }
        // Walls: by their centrelines (their faces aren't picked on their own).
        if self.doc.has_walls() {
            let builds = self.builds();
            self.selection
                .retain(|id| builds.at(*id).is_none_or(|h| !h.generated()));
            let curves: Vec<EntityId> = self
                .doc
                .walls()
                .filter(|(_, w)| shown(&self.doc, w.layer))
                .flat_map(|(id, _)| self.wall_curves(id))
                .filter(|id| self.in_scope(*id))
                .collect();
            self.selection.extend(curves);
        }
        if filter.fills() {
            let owners = self.wall_owners();
            self.selected_fills = self
                .doc
                .fills()
                .filter(|(id, _)| !owners.fills.contains_key(id))
                .filter(|(_, f)| shown(&self.doc, f.layer))
                .map(|(id, _)| id)
                .filter(|id| self.fill_in_scope(*id))
                .collect();
        }
    }

    pub fn bounds(&self) -> Bounds {
        let mut b: Bounds = self
            .doc
            .iter()
            .filter_map(|(id, _)| self.index.shape(id))
            .map(Shape::bounds)
            .collect();
        for (id, _) in self.doc.instances() {
            let i = self.instance_bounds(id);
            if !i.is_empty() {
                b.include(i.min);
                b.include(i.max);
            }
        }
        b
    }

    /// Points whose markers show when end points are only shown in use: those of hovered or
    /// picked curves, and hovered, picked or snapped-to points.
    pub fn touched_points(&self) -> BTreeSet<EntityId> {
        self.touched_points_in()
    }

    /// [`touched_points`](Self::touched_points) in the set the caller wants (see
    /// [`hidden_handles_in`](Self::hidden_handles_in)).
    pub(crate) fn touched_points_in<S: Default + Extend<EntityId>>(&self) -> S {
        let mut out = S::default();
        let active = self
            .selection
            .iter()
            .chain(self.hovered.iter())
            .chain(self.highlight.iter())
            .chain(self.snapped_point.iter());
        // (A centre being reached for, #259.)
        out.extend(self.reach_centre());
        out.extend(self.points_among(active.copied()));
        out
    }

    /// Render items for the document, with selection and hover emphasis.
    /// Render items with constraint-status colouring (see [`items_styled`](Self::items_styled)).
    pub fn items(&self) -> Vec<SketchItem> {
        self.items_styled(true, true)
    }

    /// True if the entity is on a locked layer (it can't be selected or modified).
    pub fn is_locked(&self, id: EntityId) -> bool {
        self.doc.layer_of(id).locked
    }

    /// The locked layer of something picked, if any: curves, block copies, text or fills
    /// picked before their layer was locked (curves drop out of the selection then, the
    /// rest stays picked).
    pub fn picked_locked_layer(&self) -> Option<&drift_core::Layer> {
        let locked = |layer| self.doc.layer(layer).filter(|l| l.locked);
        let grids: Vec<EntityId> = self
            .picked_notes()
            .into_iter()
            .filter_map(|n| self.grid_line(n))
            .collect();
        self.selection
            .iter()
            .chain(&grids)
            .map(|id| self.doc.layer_of(*id))
            .find(|l| l.locked)
            .or_else(|| {
                self.selected_instances
                    .iter()
                    .find_map(|id| locked(self.doc.instance(*id)?.layer))
            })
            .or_else(|| {
                self.selected_texts
                    .iter()
                    .find_map(|id| locked(self.doc.text(*id)?.layer))
            })
            .or_else(|| {
                self.selected_fills
                    .iter()
                    .find_map(|id| locked(self.doc.fill(*id)?.layer))
            })
    }

    /// Refuse to move curves of which some are on a locked layer (a picked area or hatch
    /// whose outline is locked): says so, and true if it refused.
    pub fn refuse_locked(&mut self, ids: &[EntityId]) -> bool {
        let locked = ids.iter().any(|id| self.is_locked(*id));
        if locked {
            self.out.notice =
                Some("Its outline is on a locked layer: unlock the layer to move it".into());
        }
        locked
    }

    /// Moving a picked area or hatch with automatic relations off: its outline lets go of
    /// curves that aren't moving with it (each point it shares with them is split, the
    /// outline taking its own copy), so they stay put instead of stretching. With automatic
    /// relations on, the joins hold. Inside the caller's transaction.
    pub fn detach_for_move(&mut self, ids: &[EntityId]) {
        if self.prefs.auto_relations {
            return;
        }
        let moving: BTreeSet<EntityId> = ids.iter().copied().collect();
        let mut split = false;
        for p in self.doc.defining_points(ids.iter().copied()) {
            let users: Vec<EntityId> = self.doc.users_of(p).collect();
            if users.iter().all(|u| moving.contains(u)) {
                continue;
            }
            let Ok(at) = self.doc.point(p) else {
                continue;
            };
            let copy = self.doc.add_point(at);
            for c in users.into_iter().filter(|u| moving.contains(u)) {
                if let Some(mut kind) = self.doc.get(c).map(|e| e.kind) {
                    kind.replace_point(p, copy);
                    let _ = self.doc.set_entity_kind(c, kind);
                }
            }
            split = true;
        }
        if split {
            self.index.update(&self.doc);
            // The points that let go are new: the scope of a drag from before is stale.
            *self.drag_scope.borrow_mut() = None;
        }
    }
}
