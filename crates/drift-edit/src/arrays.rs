//! Arrays in the editor (#874): keeping them made as the drawing changes
//! ([`Editor::follow_arrays`], run by every commit and drag step after the offsets), whose
//! copy an entity or a block copy is, picking an array by any of its copies, and the array
//! commands (making one, its layout, Detach).
//!
//! The geometry is `drift_geom::arrays`; the record is `drift_core::Array`. It follows the
//! protocol walls and offsets do (`docs/editor-split-design.md` §6).

use std::collections::{BTreeSet, HashSet};

use drift_core::{
    Array, ArrayBase, ArrayId, ArrayKind, ArrayKinds, ArrayLayout, ArrayMade, DVec2, Document,
    EntityId, InstanceId, Kind, Shape, Sizing, Steps, tolerance,
};

use crate::editor::{EditError, Editor};

/// Why something can't be done to an array's copies.
pub(crate) const FOLLOWS: &str =
    "An array's copies follow their source: edit the source, or Detach the array";

/// An array being moved or turned whole, as it was when that began.
#[derive(Clone, Debug)]
pub struct MovingArray {
    pub(crate) id: ArrayId,
    layout: ArrayLayout,
    /// How long its source is along its row, and along a grid's second direction.
    own: [f64; 2],
    /// The middle of its source, and where its source's points and block copies are.
    middle: DVec2,
    points: Vec<(EntityId, DVec2)>,
    blocks: Vec<(InstanceId, DVec2)>,
    base: ArrayBase,
    base_at: DVec2,
    /// What it was as other kinds, how long its source is along the row it was, and the box
    /// round the source.
    pub(crate) kinds: Option<ArrayKinds>,
    pub(crate) kinds_own: [f64; 2],
    pub(crate) source_box: [DVec2; 2],
}

/// How arrays are moved whole.
#[derive(Clone, Copy, Debug)]
pub enum ArrayMotion {
    Move(DVec2),
    Turn {
        pivot: DVec2,
        degrees: f64,
    },
    /// Scaled along each axis. A row's lengths that come from an expression stay, as driving
    /// dimensions do, unless `dimensions` scale too.
    Scale {
        anchor: DVec2,
        scale: DVec2,
        dimensions: bool,
    },
}

/// What a row is sized by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowBy {
    Spacing,
    Length,
    Fill,
}

/// What the pointer sets of an array on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasSet {
    /// The spacing (and the direction): the first copy's base point lands on the pointer.
    Spacing,
    /// The whole length (and the direction): the last copy's does.
    Length,
    /// The same of a grid's second direction, by the first row after the source's and the
    /// last.
    AcrossSpacing,
    AcrossLength,
    /// A ring's center.
    Center,
    /// The path to go along: the curve clicked, with those joined to it.
    Path,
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
    /// Along a path, not the way there is more of it.
    pub other_way: bool,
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

    /// Before `copies` are exploded, inside the open transaction: the arrays they are the
    /// source or copies of are detached, so the other copies stay, and it is said. One copy of
    /// the open array is detached by itself.
    pub(crate) fn let_go_of_arrays(&mut self, copies: &[InstanceId]) {
        if let Some((id, picked)) = self.picked_copies()
            && let Some(a) = self.doc.array(id)
        {
            let at: BTreeSet<u32> = (a.made.blocks.iter())
                .filter(|(_, i)| copies.contains(i))
                .map(|((k, _), _)| *k)
                .collect();
            let source = a.blocks.iter().any(|i| copies.contains(i));
            // (With none left, it is the array that goes, below.)
            let all = (a.made.curves.keys().map(|(k, _)| k))
                .chain(a.made.blocks.keys().map(|(k, _)| k))
                .all(|k| at.contains(k));
            if !at.is_empty() && !all && !source && at.is_subset(&picked) {
                self.let_go_of_copies(id, &at);
                self.open_array = None;
            }
        }
        let mut left = false;
        let mut arrays: Vec<ArrayId> = Vec::new();
        for (id, a) in self.doc.arrays() {
            let mut blocks = a.blocks.iter().chain(a.made.blocks.values());
            if blocks.clone().any(|i| copies.contains(i)) {
                arrays.push(id);
                left |= !a.made.curves.is_empty() || !blocks.all(|i| copies.contains(i));
            }
        }
        for id in &arrays {
            self.doc.remove_array(*id);
        }
        if !arrays.is_empty() {
            self.out.inform(if left {
                "The array was detached: its other copies are plain now"
            } else {
                "The array was detached"
            });
        }
    }

    /// Why shapes made of `ids` can't be used up (combined, made a block): an array follows
    /// one, or made one.
    pub(crate) fn array_in_the_way(
        &self,
        ids: impl IntoIterator<Item = EntityId>,
    ) -> Option<&'static str> {
        if !self.doc.has_arrays() {
            return None;
        }
        let owners = self.wall_owners();
        ids.into_iter().find_map(|c| {
            if owners.array(c).is_some() {
                Some("An array's copies follow their source: detach the array first")
            } else if self.array_from(c).is_some() {
                Some("An array follows a picked shape: detach the array first")
            } else {
                None
            }
        })
    }

    /// The curves picking an array selects: every copy's.
    pub fn array_pick_set(&self, id: ArrayId) -> BTreeSet<EntityId> {
        self.doc
            .array(id)
            .map(|a| a.made.curves.values().copied().collect())
            .unwrap_or_default()
    }

    /// The arrays picked by their copies: those all of whose curves and block copies are
    /// picked. (Of the open one, the copies are: [`picked_copies`](Self::picked_copies).)
    pub fn selected_arrays(&self) -> BTreeSet<ArrayId> {
        self.doc
            .arrays()
            .filter(|(id, a)| {
                // (What is hidden or locked can't be picked, and doesn't say.)
                let picked = |c: &EntityId| self.selection.contains(c);
                self.open_array() != Some(*id)
                    && (a.made.curves.values().any(picked) || !a.made.blocks.is_empty())
                    && (a.made.curves.values()).all(|c| picked(c) || !self.can_stay_picked(*c))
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

    /// Widen the picks to whole arrays: one with any copy picked has them all picked. (The
    /// open one, to whole copies.)
    pub fn expand_arrays(&mut self) {
        if !self.doc.has_arrays() {
            return;
        }
        let mut curves = std::mem::take(&mut self.selection);
        let mut blocks = std::mem::take(&mut self.selected_instances);
        self.widen_to_copies(&mut curves, &mut blocks);
        (self.selection, self.selected_instances) = (curves, blocks);
    }

    // ----- Keeping arrays made -----------------------------------------------------------

    /// Make again the arrays the open transaction touched: their records, their source, or
    /// their copies. Run after the offsets (a source may hold an offset's pieces). Nothing to
    /// do, and nothing paid, on a drawing without arrays. Whether any was looked at (so
    /// driven dimensions on them want measuring again).
    pub(crate) fn follow_arrays(&mut self) -> bool {
        self.array_refused = None;
        if !self.doc.has_arrays() || !self.doc.in_transaction() {
            return false;
        }
        let touched: HashSet<EntityId> = self
            .doc
            .entities_touched_in_transaction()
            .into_iter()
            .collect();
        // (One whose curves an edit used up, a corner rounded all the way, has what took their
        // place, before those with nothing left go.)
        let used_up: Vec<ArrayId> = (self.doc.arrays())
            .filter(|(_, a)| a.source.iter().any(|c| !self.doc.contains(*c)))
            .map(|(id, _)| id)
            .collect();
        for id in used_up {
            self.adopt_pieces(id, &touched);
        }
        self.doc.settle_arrays();
        self.settle_paths_of_arrays(&touched);
        let records: HashSet<ArrayId> = self
            .doc
            .arrays_touched_in_transaction()
            .into_iter()
            .collect();
        let trim: HashSet<EntityId> = (self.doc.sweeps_touched_in_transaction().into_iter())
            .flat_map(|s| self.sweep_curves(s))
            .collect();
        let (copies, fills) = self.doc.copies_and_fills_touched_in_transaction();
        let hit = |id: &EntityId| {
            touched.contains(id)
                || self
                    .doc
                    .get(*id)
                    .is_some_and(|e| e.kind.points().any(|p| touched.contains(&p)))
        };
        // (By the owners where they are known, or by looking through every copy.)
        let moved: Option<BTreeSet<ArrayId>> = self
            .owners_known()
            .map(|o| touched.iter().filter_map(|e| o.array(*e)).collect());
        let mut which = BTreeSet::new();
        // (Moved or changed by themselves, copies go back where their source puts them.)
        let mut own = BTreeSet::new();
        let going = &self.arrays_going;
        for (id, a) in self.doc.arrays().filter(|(id, _)| !going.contains(id)) {
            // (A block copy's size, for a clear gap, changes with its block.)
            let sized = !a.blocks.is_empty() && self.array_is_off(a);
            let source = sized
                || records.contains(&id)
                || a.source.iter().any(|c| trim.contains(c) || hit(c))
                || a.layout.path().iter().any(hit)
                || a.ties.points().any(|p| touched.contains(&p))
                || a.blocks.iter().any(|i| copies.contains(i))
                || (!fills.is_empty()
                    && (a.made.fills.keys().any(|(_, f)| fills.contains(f))
                        || fills.iter().any(|f| self.fills_source(*f, a))));
            let made = || {
                let entities = match &moved {
                    Some(moved) => moved.contains(&id),
                    None => a.made.entities().any(|e| touched.contains(&e)),
                };
                entities
                    || (!copies.is_empty() && a.made.blocks.values().any(|i| copies.contains(i)))
                    || (!fills.is_empty() && a.made.fills.values().any(|f| fills.contains(f)))
            };
            if source {
                which.insert(id);
            } else if made() {
                own.insert(id);
            }
        }
        if which.is_empty() && own.is_empty() {
            return false;
        }
        for &id in &which {
            self.adopt_pieces(id, &touched);
        }
        let loose = |id: &ArrayId| {
            (self.doc.array(*id)).is_some_and(|a| a.ties.points().any(|p| !self.doc.contains(p)))
        };
        if which.iter().any(loose) {
            (self.out.notice).get_or_insert_with(|| {
                "The point an array was tied to is gone: the array stays as it was".into()
            });
        }
        if drift_geom::arrays::regenerate_some(&mut self.doc, &own).rebuilt > 0 {
            self.out.notice.get_or_insert_with(|| FOLLOWS.into());
        }
        let report = drift_geom::arrays::regenerate_some(&mut self.doc, &which);
        for (id, why) in report.unmade.iter().zip(&report.notices) {
            if !self.arrays_unmade.contains(id) {
                self.array_refused = Some(why.clone());
            }
        }
        // (Made again, it is one to be refused for.)
        self.arrays_unmade
            .retain(|id| !which.contains(id) || report.unmade.contains(id));
        if self.out.notice.is_none()
            && let Some(n) = report.notices.first()
        {
            self.out.notice = Some(n.clone());
        }
        true
    }

    /// Whether an array of block copies spaced by a clear gap, or tied to a point, isn't where
    /// its source, as big as it is now, puts it: a block edited changes no copy of it.
    fn array_is_off(&self, a: &Array) -> bool {
        // (The base point a tie is from goes by the source's box.)
        if a.ties != Default::default() && drift_geom::arrays::tied_layout(&self.doc, a) != a.layout
        {
            return true;
        }
        if !a.layout.sized_by_source() {
            return false;
        }
        let Ok(steps) = self.array_steps(a) else {
            return true;
        };
        let (along, across) = (1, drift_core::arrays::place_at(0, 1));
        [along, across].iter().any(|k| {
            (a.blocks.iter()).any(|of| {
                let made = a.made.blocks.get(&(*k, *of));
                let at = |i| self.doc.instance(i).map(|i| i.at);
                match (made.and_then(|i| at(*i)), at(*of)) {
                    (Some(is), Some(from)) => is.distance(steps.point(*k, from)) > 1e-9,
                    // (Left out, or not there yet.)
                    _ => steps.has(*k),
                }
            })
        })
    }

    /// Whether fill `f` fills an area of the array's source.
    fn fills_source(&self, f: drift_core::FillId, a: &Array) -> bool {
        (self.doc.fill(f)).is_some_and(|f| {
            !f.boundary.is_empty() && f.boundary.iter().all(|c| a.source.contains(c))
        })
    }

    /// An edit that cut or rounded curves of an array's source gives it the curves that took
    /// their place: those made in the open transaction that join what is left of them (a
    /// fillet's arc, a split line's other half). A curve merely drawn from the source isn't
    /// one. An offset or a sweep in the source gives all its pieces.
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
        // (Likewise a sweep: a line put into its profile is copied too.)
        let sweeps: BTreeSet<_> = source.iter().filter_map(|c| owners.sweep(*c)).collect();
        for id in sweeps {
            let Some(s) = self.doc.sweep(id) else {
                continue;
            };
            // (Of a trim of which only some runs are arrayed, those.)
            let was: BTreeSet<EntityId> = (self.doc.sweep_before_transaction(id).into_iter())
                .flat_map(|s| s.source)
                .collect();
            let mut runs: BTreeSet<EntityId> = (source.iter())
                .filter_map(|c| self.trim_run(*c).map(|(_, run)| run))
                .collect();
            if was
                .iter()
                .all(|c| runs.contains(c) || !s.source.contains(c))
            {
                runs.extend(&s.source);
            }
            for c in self
                .runs_set(id, &runs)
                .intersection(&self.sweep_curves(id))
            {
                if !source.contains(c) {
                    source.push(*c);
                }
            }
        }
        let taken = self.taken_over(&a.source, source, touched);
        if taken != a.source {
            let a = Array {
                source: taken,
                ..a.clone()
            };
            let _ = self.doc.set_array(id, a);
        }
    }

    /// The arrays along a path an edit cut have what took its place; those whose path is gone
    /// are detached, their copies where they are.
    fn settle_paths_of_arrays(&mut self, touched: &HashSet<EntityId>) {
        let cut: Vec<(ArrayId, Array)> = (self.doc.arrays())
            .filter(|(_, a)| a.layout.path().iter().any(|c| touched.contains(c)))
            .map(|(id, a)| (id, a.clone()))
            .collect();
        for (id, mut a) in cut {
            let all = self.path_taken_over(&a, touched);
            let Some(layout) = self.settled_path(&a, &all) else {
                self.doc.remove_array(id);
                self.out.notice.get_or_insert_with(|| {
                    "The path of an array is gone: its copies are plain now".into()
                });
                continue;
            };
            if a.layout != layout {
                a.layout = layout;
                let _ = self.doc.set_array(id, a);
            }
        }
        self.settle_kept_paths(touched);
    }

    /// The curves of the path `a` goes along, with those that took the place of what the open
    /// transaction cut or rounded of it.
    pub(crate) fn path_taken_over(&self, a: &Array, touched: &HashSet<EntityId>) -> Vec<EntityId> {
        let path = a.layout.path();
        let mut all = self.taken_over(path, path.to_vec(), touched);
        all.retain(|c| path.contains(c) || !a.source.contains(c));
        all
    }

    /// The layout of `a`, which goes along a path, along `all` of it there is now, the way it
    /// went before the open transaction. None if there is none of it.
    pub(crate) fn settled_path(&self, a: &Array, all: &[EntityId]) -> Option<ArrayLayout> {
        let mut layout = a.layout.clone();
        let ArrayLayout::Path { path, reverse, .. } = &mut layout else {
            return None;
        };
        // As it was, for the way it went.
        let before = |c| self.doc.entity_before_transaction(c).map(|e| e.kind);
        let was = drift_geom::arrays::runs(path, before).into_iter().next();
        let base = self.array_base(a).unwrap_or(DVec2::ZERO);
        let mut run = drift_geom::arrays::path_run(&self.doc, all, base)?;
        // (By the points it went between: what is stored the other way round now, as a wall's
        // line may be, goes as it did.)
        let went = |(c, forward): &(EntityId, bool)| {
            let (_, had) = was.as_ref()?.curves.iter().find(|(o, _)| o == c)?;
            let way = |kind: Option<drift_core::EntityKind>, forward: bool| {
                let [a, b] = kind?.ends()?;
                Some(if forward { [a, b] } else { [b, a] })
            };
            let now = way(self.doc.get(*c).map(|e| e.kind), *forward);
            Some(match (way(before(*c), *had), now) {
                (Some([a, b]), Some([c, d])) if a == c || b == d => false,
                (Some([a, b]), Some([c, d])) if a == d || b == c => true,
                _ => had != forward,
            })
        };
        let turned = run.curves.iter().find_map(went);
        if turned == Some(true) {
            run.curves.reverse();
            run.curves.iter_mut().for_each(|(_, f)| *f = !*f);
        }
        let on: Vec<EntityId> = run.curves.iter().map(|(c, _)| *c).collect();
        // (One curve, or two both ways joined, is walked as it is stored.)
        let now = |c| self.doc.get(c).map(|e| e.kind);
        let read = drift_geom::arrays::runs(&on, now);
        if read.first().is_some_and(|r| r.curves[0] != run.curves[0]) {
            *reverse = !*reverse;
        }
        *path = on;
        Some(layout)
    }

    /// `all`, with the curves that took the place of those of `of` that the open transaction
    /// cut or rounded (see [`adopt_pieces`](Self::adopt_pieces)). A piece of some other curve
    /// isn't one, whatever points they share.
    fn taken_over(
        &self,
        of: &[EntityId],
        all: Vec<EntityId>,
        touched: &HashSet<EntityId>,
    ) -> Vec<EntityId> {
        let mut source = all;
        // Of the curves that were cut: every end they had or have (`known`), the ends they
        // gave up (`lost`: a split line's far end is its other half's now), and the centers of
        // the round ones, which their pieces keep.
        let mut known: HashSet<EntityId> = HashSet::new();
        let mut lost: HashSet<EntityId> = HashSet::new();
        let mut centers: HashSet<EntityId> = HashSet::new();
        let mut own: Vec<Shape> = Vec::new();
        for c in of.iter().filter(|c| touched.contains(c)) {
            let was = self.doc.entity_before_transaction(*c).map(|e| e.kind);
            let now = self.doc.get(*c).map(|e| e.kind);
            let (Some(was), true) = (was, was != now) else {
                continue;
            };
            let ends = was.ends().into_iter().flatten();
            let kept: Vec<EntityId> = now.and_then(|k| k.ends()).into_iter().flatten().collect();
            lost.extend(ends.filter(|p| !kept.contains(p)));
            known.extend(kept);
            centers.extend(center(&was));
            own.extend(self.doc.shape_before_transaction(*c));
        }
        if !(known.is_empty() && lost.is_empty() && centers.is_empty()) {
            let alive = source.iter().filter_map(|c| self.doc.get(*c));
            known.extend(alive.filter_map(|e| e.kind.ends()).flatten());
            // (One that joins the source at one new end only, as the arc of a corner rounded
            // with a line outside it does, isn't a piece of it.)
            let mut fresh: Vec<(EntityId, drift_core::EntityKind)> = self
                .doc
                .created_in_transaction()
                .into_iter()
                .filter(|c| !source.contains(c) && !self.is_made(*c))
                .filter_map(|c| Some((c, self.doc.get(c)?.kind)))
                .collect();
            // The other curves the edit was on, as they were. (Not only those cut: dividing
            // keeps a side two areas share for one of them, and makes it again for the other.)
            let others: Vec<Shape> = (touched.iter())
                .filter(|c| !source.contains(c))
                .filter_map(|c| self.doc.shape_before_transaction(*c))
                .filter(|s| !matches!(s, Shape::Point(_)))
                .collect();
            while let Some(at) = fresh.iter().position(|(_, k)| {
                let ends = k.ends();
                center(k).is_some_and(|c| centers.contains(&c))
                    || ends.is_some_and(|e| {
                        e.iter().any(|p| lost.contains(p)) || e.iter().all(|p| known.contains(p))
                    })
            }) {
                let (c, k) = fresh.swap_remove(at);
                if (self.doc.shape(c)).is_some_and(|s| is_piece_of_others(&s, &own, &others)) {
                    continue;
                }
                known.extend(k.ends().into_iter().flatten());
                source.push(c);
            }
        }
        source
    }

    /// The arrays that move whole when the curves `ids` and block copies `instances` do: all of
    /// their source is among them, and their copies are picked with it. Taken as a move or
    /// turn begins, for [`place_arrays`](Self::place_arrays).
    pub fn arrays_moving(
        &self,
        ids: &[EntityId],
        instances: &[(InstanceId, drift_core::Instance)],
    ) -> Vec<MovingArray> {
        self.arrays_moving_with(
            ids,
            instances,
            &self.selection,
            &self.selected_instances,
            false,
        )
    }

    /// [`arrays_moving`](Self::arrays_moving) when the copies `curves` and `blocks` go along,
    /// and with `by_group` (Align, Distribute, which move a group by one of its members) those
    /// in a closed group with what moves.
    pub(crate) fn arrays_moving_with(
        &self,
        ids: &[EntityId],
        instances: &[(InstanceId, drift_core::Instance)],
        curves: &BTreeSet<EntityId>,
        blocks: &BTreeSet<InstanceId>,
        by_group: bool,
    ) -> Vec<MovingArray> {
        if !self.doc.has_arrays() {
            return Vec::new();
        }
        let ids: HashSet<EntityId> = ids.iter().copied().collect();
        // (An offset's piece in the source goes when what the offset is of does.)
        let goes = |c: &EntityId| {
            ids.contains(c)
                || (self.offset_of(*c).and_then(|x| self.doc.offset(x)))
                    .is_some_and(|o| o.source.iter().all(|c| ids.contains(c)))
        };
        let mut groups: BTreeSet<_> = BTreeSet::new();
        if by_group {
            groups.extend(ids.iter().filter_map(|c| self.doc.group_of(*c)));
            // (What is in the group being edited goes by itself.)
            groups.retain(|g| self.open_group != Some(*g) && self.edit_group() != Some(*g));
        }
        let grouped = |c: &EntityId| self.doc.group_of(*c).is_some_and(|g| groups.contains(&g));
        self.doc
            .arrays()
            .filter(|(_, a)| {
                a.source.iter().all(goes)
                    && (a.blocks.iter()).all(|b| instances.iter().any(|(i, _)| i == b))
                    && (a
                        .made
                        .curves
                        .values()
                        .any(|c| curves.contains(c) || grouped(c))
                        || (a.made.blocks.values()).any(|i| blocks.contains(i)))
            })
            .filter_map(|(id, a)| {
                let points = self.doc.defining_points(a.source.iter().copied());
                let at = |i: &InstanceId| Some((*i, self.doc.instance(*i)?.at));
                let kinds = self.doc.array_kinds(id);
                Some(MovingArray {
                    id,
                    layout: a.layout.clone(),
                    own: self.own_along(a, &a.layout),
                    middle: drift_geom::arrays::middle(&self.doc, a)?,
                    points: points
                        .into_iter()
                        .filter_map(|p| Some((p, self.doc.point(p).ok()?)))
                        .collect(),
                    blocks: a.blocks.iter().filter_map(at).collect(),
                    base: a.base,
                    base_at: self.array_base(a)?,
                    kinds: kinds.cloned(),
                    kinds_own: (kinds.and_then(|k| k.0.get(&ArrayKind::Linear)))
                        .map_or([0.0; 2], |row| self.own_along(a, &row.layout)),
                    source_box: drift_geom::arrays::source_box(&self.doc, a)?,
                })
            })
            .collect()
    }

    /// [`drag`](Self::drag) as a move that takes the arrays `moving` whole does: their copies
    /// are made once a frame, when [`place_arrays`](Self::place_arrays) puts them.
    pub(crate) fn drag_with_arrays(
        &mut self,
        ids: &[EntityId],
        step: DVec2,
        dragged: &[drift_solver::Param],
        moving: &[MovingArray],
    ) -> bool {
        self.arrays_going = moving.iter().map(|m| m.id).collect();
        let went = self.drag(ids, step, dragged);
        self.arrays_going.clear();
        went
    }

    /// How long the source of `a` is along each direction of the row `layout`.
    fn own_along(&self, a: &Array, layout: &ArrayLayout) -> [f64; 2] {
        let ArrayLayout::Linear {
            direction, across, ..
        } = layout
        else {
            return [0.0; 2];
        };
        let second = across.as_ref().map_or(0.0, |x| x.angle.value);
        [0.0, second].map(|turn| {
            let along = drift_core::blocks::exact_rotor(direction.value + turn);
            drift_geom::arrays::source_extent(&self.doc, a, along)
        })
    }

    /// Whether the source of `was` is where `to` takes it.
    fn array_landed(&self, was: &MovingArray, to: impl Fn(DVec2) -> DVec2) -> bool {
        self.source_went(was, true, to)
            .is_some_and(|by| by.length() <= 1e-6 * was.middle.abs().max_element().max(1.0))
    }

    /// How far the source of `was` is from where `to` takes it, if it is all as far. With
    /// `offsets`, an offset's pieces too: they keep their distance when what they are of is
    /// scaled.
    fn source_went(
        &self,
        was: &MovingArray,
        offsets: bool,
        to: impl Fn(DVec2) -> DVec2,
    ) -> Option<DVec2> {
        let points = (was.points.iter())
            .filter(|(p, _)| offsets || self.offset_of(*p).is_none())
            .map(|(p, at)| (self.doc.point(*p).ok(), *at));
        let blocks = (was.blocks.iter()).map(|(i, at)| (self.doc.instance(*i).map(|i| i.at), *at));
        let mut by: Option<DVec2> = None;
        for (now, at) in points.chain(blocks) {
            let at = to(at);
            let off = now? - at;
            let near = 1e-6 * at.abs().max_element().max(1.0);
            if by.get_or_insert(off).distance(off) > near {
                return None;
            }
        }
        Some(by.unwrap_or(DVec2::ZERO))
    }

    /// Whether any of these arrays, taken along whole, is laid out otherwise than it was.
    pub(crate) fn laid_out_otherwise(&self, arrays: &[MovingArray]) -> bool {
        (arrays.iter()).any(|was| {
            self.doc
                .array(was.id)
                .is_some_and(|a| a.layout != was.layout)
        })
    }

    /// Take the arrays of a move or turn in progress (`moving`, as they were when it began)
    /// along by `motion`, the whole way so far: a row's direction, a ring's center and the
    /// base point. The copies then follow, those of block copies too, which a drag moves after
    /// its curves. Call inside the open transaction, after the curves and block copies are
    /// where they go.
    pub fn place_arrays(&mut self, moving: &[MovingArray], motion: ArrayMotion) {
        if !self.doc.has_arrays() {
            return;
        }
        // (A turn leaves offsets for its commit: one in a source is wanted where it goes.)
        if !moving.is_empty() {
            self.follow_offsets();
        }
        for was in moving {
            let Some(mut a) = self.doc.array(was.id).cloned() else {
                continue;
            };
            a.layout = was.layout.clone();
            a.base = was.base;
            let middle = drift_geom::arrays::middle(&self.doc, &a).unwrap_or(was.middle);
            // (Held back by relations, a move takes the center only as far as the source went,
            // and a turn that didn't take the source round leaves the array as it was.)
            let to_center: Option<Box<dyn Fn(DVec2) -> DVec2>> = match motion {
                ArrayMotion::Move(d) => {
                    let went = middle - was.middle;
                    let d = if went.distance(d) > 1e-6 { went } else { d };
                    Some(Box::new(move |p| p + d))
                }
                ArrayMotion::Turn { pivot, degrees } => {
                    let rotor = drift_core::blocks::exact_rotor(degrees);
                    let turn = move |p: DVec2| pivot + rotor.rotate(p - pivot);
                    self.array_landed(was, turn)
                        .then(|| Box::new(turn) as Box<dyn Fn(DVec2) -> DVec2>)
                }
                ArrayMotion::Scale { anchor, scale, .. } => {
                    let to = move |p: DVec2| anchor + (p - anchor) * scale;
                    // (Round shapes keep their size in a stretch along one axis, and the
                    // source is put back at the anchor as it is: its places still spread.)
                    (self.source_went(was, false, to))
                        .map(|by| Box::new(move |p| to(p) + by) as Box<dyn Fn(DVec2) -> DVec2>)
                }
            };
            let source = a.clone();
            let own = |along| drift_geom::arrays::source_extent(&self.doc, &source, along);
            if let Some(to) = &to_center {
                carry(&mut a.layout, motion, &to, was.own, &own);
                if let ArrayBase::Middle(from) = was.base {
                    let off = to(was.base_at) - middle;
                    if off.distance(from) > 1e-6 {
                        a.base = ArrayBase::Middle(off);
                    }
                }
            }
            let _ = self.doc.set_array(was.id, a);
            self.carry_array_kinds(was, motion, to_center.as_deref());
        }
        self.follow_arrays_live();
    }

    /// Make the arrays and sweeps again in a drag that has moved or sized their source another way than
    /// [`drag`](Self::drag) does, and tell the index.
    pub(crate) fn follow_arrays_live(&mut self) {
        if !self.doc.has_arrays() && !self.doc.has_sweeps() {
            return;
        }
        let before = self.doc.revision();
        self.follow_arrays();
        self.follow_sweeps();
        if self.doc.revision() != before {
            self.index
                .update_moved_with_curves(&self.doc, self.doc.entities_touched_in_transaction());
        }
    }

    /// After the paths have followed an edit: those of the copies are the source's as they are
    /// now (a shape's, with the arc of a corner just rounded), before the fills follow them.
    pub(crate) fn settle_array_paths(&mut self) {
        if !self.doc.has_arrays() || !self.doc.in_transaction() {
            return;
        }
        let (_, touched) = self.doc.walls_and_paths_touched_in_transaction();
        let which: BTreeSet<ArrayId> = self
            .doc
            .arrays()
            .filter(|(_, a)| {
                // (Or a path that was the source's, and is gone or no longer all of it.)
                a.made.paths.keys().any(|(_, p)| touched.contains(p))
                    || touched.iter().filter_map(|p| self.doc.path(*p)).any(|p| {
                        !p.curves.is_empty() && p.curves.iter().all(|c| a.source.contains(c))
                    })
            })
            .map(|(id, _)| id)
            .collect();
        if !which.is_empty() {
            drift_geom::arrays::regenerate_some(&mut self.doc, &which);
        }
    }

    /// After the fills have followed an edit: a source's fill that now takes in a curve from
    /// outside the source (or no longer does) is no longer (or is now) one its copies can
    /// have. In the same step, and said, not left for the next edit or for opening the file.
    pub(crate) fn settle_array_fills(&mut self) {
        if !self.doc.has_arrays() || !self.doc.in_transaction() {
            return;
        }
        let (_, touched) = self.doc.copies_and_fills_touched_in_transaction();
        if touched.is_empty() {
            return;
        }
        let which: BTreeSet<ArrayId> = self
            .doc
            .arrays()
            .filter(|(_, a)| {
                a.made.fills.keys().any(|(_, f)| touched.contains(f))
                    || a.made.fills.values().any(|f| touched.contains(f))
                    || touched.iter().any(|f| self.fills_source(*f, a))
            })
            .map(|(id, _)| id)
            .collect();
        let filled = |ed: &Self| -> usize {
            let arrays = which.iter().filter_map(|id| ed.doc.array(*id));
            // (Those whose own fill is still there: one deleted takes its copies' with it.)
            arrays
                .flat_map(|a| a.made.fills.keys())
                .filter(|(_, f)| ed.doc.fill(*f).is_some())
                .count()
        };
        let before = filled(self);
        drift_geom::arrays::regenerate_some(&mut self.doc, &which);
        if filled(self) < before && !self.out.has_message() {
            self.out.inform(
                "The copies lost a fill: the source's now ends at a curve that isn't in the array",
            );
        }
    }

    /// On opening a file: every array made again, so what an older build edited outside it is
    /// put back. How many curves, points and block copies had to be changed, made or removed.
    pub(crate) fn repair_arrays(&mut self) -> usize {
        if !self.doc.has_arrays() {
            return 0;
        }
        let r = drift_geom::arrays::regenerate(&mut self.doc);
        self.arrays_unmade = r.unmade.iter().copied().collect();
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
            ties: Default::default(),
            skip: BTreeSet::new(),
            made: ArrayMade::default(),
        }
    }

    /// Make an array that follows its source, as one undo step. Its copies are picked after,
    /// so its settings are at hand.
    pub fn make_array(&mut self, mut a: Array) -> Result<ArrayId, EditError> {
        a.layout = drift_geom::arrays::tied_layout(&self.doc, &a);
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
        self.open_array = None;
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
        let was = a.clone();
        f(&mut a);
        // (Set another way than its point has it, what was tied is let go. Not what changed for
        // another tie or base point: a second direction's angle, with the first's, so the first
        // is settled before it.)
        let (mut before, mut after, mut had) = (was.layout.clone(), a.layout.clone(), was.ties);
        for k in 0..3 {
            let mut tied = drift_geom::arrays::tied_layout(&self.doc, &a);
            let (tie, had) = {
                let (tie, had) = &had.each_mut()[k];
                (*tie, **had)
            };
            let to = &mut *a.ties.each_mut()[k].1;
            let now = after.tied_mut(tie);
            if *to == had && before.tied_mut(tie) != now && tied.tied_mut(tie) != now {
                *to = None;
            }
        }
        self.change_array(id, label, &was, a, &[])
    }

    /// Make array `id`, which is `was`, into `a`, with the dimensions `dims`, one undo step.
    /// False if that is what it is; an error, and nothing changed, if it can't be made so.
    pub(crate) fn change_array(
        &mut self,
        id: ArrayId,
        label: &str,
        was: &Array,
        mut a: Array,
        dims: &[drift_core::PropertyDim],
    ) -> Result<bool, EditError> {
        a.ties = drift_geom::arrays::live_ties(&self.doc, &a);
        a.layout = drift_geom::arrays::tied_layout(&self.doc, &a);
        if a == *was {
            return Ok(false);
        }
        check(&self.doc, &a)?;
        let picked = self.selected_arrays().contains(&id);
        self.doc.begin();
        self.keep_array_kind(id, was, &a.layout);
        let _ = self.doc.set_array(id, a);
        for d in dims {
            // (One of something it no longer has is refused.)
            if !self.doc.property_dims().any(|(_, x)| x.target == d.target) {
                let _ = self.doc.add_property_dim(*d);
            }
        }
        let ok = self.commit(label);
        if ok && picked {
            let doc = &self.doc;
            self.selected_instances
                .retain(|i| doc.instance(*i).is_some());
            self.pick_array(id);
            // (With no copies left to pick, its source shows its settings.)
            if let Some(a) = self.doc.array(id).filter(|a| a.made.is_empty()) {
                self.selection.extend(&a.source);
                self.selected_instances.extend(&a.blocks);
            }
        }
        Ok(ok)
    }

    /// Add an array's copies (as they are now) to the picks.
    pub(crate) fn pick_array(&mut self, id: ArrayId) {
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

    /// `a`'s row (with `across`, a grid's second direction) sized `by` something else: the same
    /// places. A value that means the same either way keeps its expression.
    pub fn array_sized_by(
        &self,
        a: &Array,
        across: bool,
        by: RowBy,
    ) -> Result<ArrayLayout, String> {
        let steps = self.array_steps(a)?;
        let mut layout = a.layout.clone();
        let (
            ArrayLayout::Linear {
                direction,
                sizing,
                clear,
                across: second,
            },
            drift_core::Step::Move(step),
        ) = (&mut layout, steps.step)
        else {
            return Ok(layout);
        };
        let resized = |degrees: f64, sizing: &Sizing, clear: bool, count: u32, step: DVec2| {
            if by == RowBy::Fill && count < 2 {
                return Err("a length to fill takes two or more: raise the count first".to_owned());
            }
            let along = drift_core::blocks::exact_rotor(degrees);
            let forwards = step.dot(along) > 0.0;
            let own = if clear {
                drift_geom::arrays::source_extent(&self.doc, a, along)
            } else {
                0.0
            };
            let gap = drift_core::Amount::from(step.length() - own);
            let gaps = f64::from(count.saturating_sub(1).max(1));
            let whole = drift_core::Amount::from(step.length() * gaps);
            let places = drift_core::Amount::from(f64::from(count));
            let (count, spacing, length) = match sizing {
                Sizing::Spacing { count, spacing } if forwards => {
                    (count.clone(), spacing.clone(), whole)
                }
                Sizing::Spacing { count, .. } => (count.clone(), gap, whole),
                Sizing::Length { count, length } => (count.clone(), gap, length.clone()),
                Sizing::Fill { length, .. } => (places, gap, length.clone()),
            };
            let sizing = match by {
                RowBy::Spacing => Sizing::Spacing { count, spacing },
                RowBy::Length => Sizing::Length { count, length },
                RowBy::Fill => Sizing::Fill {
                    most: spacing,
                    length,
                },
            };
            Ok((forwards, sizing, clear && by != RowBy::Length))
        };
        // (One that runs backwards by its spacing is turned round, for a length to be along.)
        let round = |a: &mut drift_core::Amount| {
            let turned = ((a.value + 180.0) * 1e9).round() / 1e9;
            *a = turned.rem_euclid(360.0).into();
        };
        match (across, second) {
            (true, Some(x)) => {
                let degrees = direction.value + x.angle.value;
                let (forwards, to, gap) =
                    resized(degrees, &x.sizing, x.clear, steps.rows, steps.across)?;
                (x.sizing, x.clear) = (to, gap);
                if !forwards {
                    round(&mut x.angle);
                }
            }
            (true, None) => {}
            (false, second) => {
                let (forwards, to, gap) =
                    resized(direction.value, sizing, *clear, steps.count, step)?;
                (*sizing, *clear) = (to, gap);
                if !forwards {
                    round(direction);
                    // (The second direction stays where it is.)
                    if let Some(x) = second {
                        round(&mut x.angle);
                    }
                }
            }
        }
        Ok(layout)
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
        let (count, rows) = self.array_steps(a).map_or((2, 2), |s| (s.count, s.rows));
        let (direction, sizing, clear, across) = match &mut layout {
            ArrayLayout::Circular { center, .. } => {
                *center = [to.x.into(), to.y.into()];
                return layout;
            }
            ArrayLayout::Path {
                path,
                reverse,
                sizing,
                ..
            } => {
                let far = typed.or_else(|| {
                    let base = self.array_base(a)?;
                    let on = drift_geom::arrays::PathWalk::new(&self.doc, path, *reverse, base)?;
                    Some(on.between(base, to))
                });
                if let (Some(v), Some(far)) = (sizing.spacing_mut(), far)
                    && far > drift_core::tolerance::NONE
                {
                    *v = far.into();
                }
                return layout;
            }
            ArrayLayout::Linear {
                direction,
                sizing,
                clear,
                across,
            } => (direction, sizing, clear, across),
        };
        let way = self.array_base(a).map_or(DVec2::ZERO, |base| to - base);
        let far = way.length() > drift_core::tolerance::NONE;
        if !far && typed.is_none() {
            return layout;
        }
        // The row that is set, as one by itself: a second direction's angle is from the first.
        let first = direction.value;
        let (turn, from, sizing, clear, count) = match (set, across) {
            (CanvasSet::AcrossSpacing | CanvasSet::AcrossLength, Some(x)) => {
                (&mut x.angle, first, &mut x.sizing, x.clear, rows)
            }
            (CanvasSet::AcrossSpacing | CanvasSet::AcrossLength, None) => return layout,
            _ => (direction, 0.0, sizing, *clear, count),
        };
        let gaps = f64::from(count.max(2) - 1);
        if far {
            turn_to(turn, way.to_angle().to_degrees() - from);
        }
        let along = drift_core::blocks::exact_rotor(from + turn.value);
        let own = if clear {
            drift_geom::arrays::source_extent(&self.doc, a, along)
        } else {
            0.0
        };
        let next = matches!(set, CanvasSet::Spacing | CanvasSet::AcrossSpacing);
        let reach = match typed {
            Some(v) if next => v + own,
            Some(v) => v,
            None => way.length(),
        };
        match (sizing, next) {
            (Sizing::Spacing { spacing, .. }, false) => *spacing = (reach / gaps - own).into(),
            (Sizing::Spacing { spacing, .. }, true) => *spacing = (reach - own).into(),
            // (The length stays: as many as it now takes.)
            (Sizing::Fill { most, .. }, true) => *most = (reach - own).into(),
            (Sizing::Length { length, .. }, true) => *length = (reach * gaps).into(),
            (Sizing::Length { length, .. } | Sizing::Fill { length, .. }, false) => {
                *length = reach.into();
            }
        }
        layout
    }

    /// What a point the pointer is on would tie as an array is set out: a ring's center, or the
    /// end of a row whose length is set. Not one something else makes (an array would chase
    /// its own copies).
    pub(crate) fn array_tie(&self, set: CanvasSet, at: Option<EntityId>) -> Option<EntityId> {
        let ties = matches!(
            set,
            CanvasSet::Length | CanvasSet::AcrossLength | CanvasSet::Center
        );
        at.filter(|p| ties && !self.is_made(*p))
    }

    /// `a` as the pointer at `to` leaves it (see [`array_layout_to`](Self::array_layout_to)):
    /// tied to `tie`, if there is one, and what else of it is tied where its point is.
    pub(crate) fn array_set_to(
        &self,
        a: &Array,
        set: CanvasSet,
        to: DVec2,
        typed: Option<f64>,
        tie: Option<EntityId>,
    ) -> Array {
        let mut out = a.clone();
        out.layout = self.array_layout_to(a, set, to, typed);
        if let Some(p) = tie {
            self.tie_array(&mut out, set, p);
        }
        let mut others = out.clone();
        if tie.is_none() {
            // (What the pointer sets is where it says.)
            match set {
                CanvasSet::Spacing | CanvasSet::Length => others.ties.end = None,
                CanvasSet::AcrossSpacing | CanvasSet::AcrossLength => others.ties.across = None,
                CanvasSet::Center => others.ties.center = None,
                CanvasSet::Path => {}
            }
        }
        out.layout = drift_geom::arrays::tied_layout(&self.doc, &others);
        out
    }

    /// Tie what `set` says of `a` to `point`. A row sized by its spacing is by its length then.
    pub(crate) fn tie_array(&self, a: &mut Array, set: CanvasSet, point: EntityId) {
        let across = set == CanvasSet::AcrossLength;
        if let ArrayLayout::Linear {
            sizing,
            clear,
            across: second,
            ..
        } = &mut a.layout
        {
            let (sizing, clear) = match second {
                Some(x) if across => (&mut x.sizing, &mut x.clear),
                _ => (sizing, clear),
            };
            if let Sizing::Spacing { count, .. } = sizing {
                // (The length is the point's to set.)
                (*sizing, *clear) = (
                    Sizing::Length {
                        count: count.clone(),
                        length: 1.0.into(),
                    },
                    false,
                );
            }
        }
        match set {
            CanvasSet::Center => a.ties.center = Some(point),
            CanvasSet::Length => a.ties.end = Some(point),
            CanvasSet::AcrossLength => a.ties.across = Some(point),
            CanvasSet::Spacing | CanvasSet::AcrossSpacing | CanvasSet::Path => {}
        }
        a.layout = drift_geom::arrays::tied_layout(&self.doc, a);
    }

    /// Let go of a point an array is tied to: it stays as it is, set by plain numbers.
    pub fn untie_array(&mut self, id: ArrayId, which: drift_core::ArrayTie) -> bool {
        self.edit_array(id, "Untie array", |a| {
            for (tie, to) in a.ties.each_mut() {
                if tie == which {
                    *to = None;
                }
            }
        })
        .unwrap_or(false)
    }

    /// The one array picked, by its copies or its source.
    pub(crate) fn lone_array(&self) -> Option<ArrayId> {
        let mut picked = self.selected_arrays();
        picked.extend(self.arrays_by_source());
        picked.first().copied().filter(|_| picked.len() == 1)
    }

    /// The handles of the one array picked, by its copies or its source: where its first and
    /// last copies' base points are, or its center; and what dragging each sets.
    pub fn array_handles(&self) -> Option<(ArrayId, Vec<(DVec2, CanvasSet)>)> {
        if !self.doc.has_arrays() || self.open_array().is_some() {
            return None;
        }
        let id = self.lone_array()?;
        let a = self.doc.array(id)?;
        let steps = self.array_steps(a).ok()?;
        let handles = match &a.layout {
            ArrayLayout::Circular { center: [x, y], .. } => {
                vec![(DVec2::new(x.value, y.value), CanvasSet::Center)]
            }
            // (What fits on it sets how far apart they are, but for a spacing.)
            ArrayLayout::Path { sizing, .. } => {
                let by = matches!(sizing, drift_core::PathSizing::Spacing { .. });
                let base = self.array_base(a)?;
                (steps.count > 1 && by)
                    .then(|| (steps.point(1, base), CanvasSet::Spacing))
                    .into_iter()
                    .collect()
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
                let row = |k| steps.point(drift_core::arrays::place_at(0, k), base);
                if steps.rows > 1 {
                    out.push((row(1), CanvasSet::AcrossSpacing));
                }
                if steps.rows > 2 {
                    out.push((row(steps.rows - 1), CanvasSet::AcrossLength));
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

    /// The layout of `a` along the curve `on` and those joined to it, sized as it is along a
    /// path already, else as many and as far apart as its places are: the way there is more
    /// path from the source on, or with `other_way` the other. An error if it can't go along
    /// that.
    pub fn array_along(
        &self,
        a: &Array,
        on: EntityId,
        other_way: bool,
    ) -> Result<ArrayLayout, EditError> {
        // (Not on into what is copied, joined to the path's end, nor what something else makes.)
        let made = self.doc.generated();
        let path = drift_geom::arrays::path_through(&self.doc, on, |c| {
            a.source.contains(&c) || made.contains(&c) || !self.doc.is_visible(c)
        });
        let Some(base) = self.array_base(a) else {
            return Err(EditError::Invalid(
                "texts and notes alone can't go along a path: pick geometry with them".into(),
            ));
        };
        let room = |reverse| {
            drift_geom::arrays::PathWalk::new(&self.doc, &path, reverse, base)
                .map_or(0.0, |w| w.room(base))
        };
        let reverse = (room(true) > room(false) * (1.0 + 1e-6)) != other_way;
        let (sizing, align) = match &a.layout {
            ArrayLayout::Path { sizing, align, .. } => (sizing.clone(), *align),
            _ => {
                let steps = self.array_steps(a).map_err(EditError::Invalid)?;
                let far = steps.point(1, base).distance(base);
                let sizing = drift_core::PathSizing::Spacing {
                    count: f64::from(steps.count).into(),
                    spacing: far.into(),
                };
                (sizing, true)
            }
        };
        let to = Array {
            layout: ArrayLayout::Path {
                path,
                reverse,
                sizing,
                align,
            },
            ..a.clone()
        };
        check(&self.doc, &to)?;
        Ok(to.layout)
    }

    /// Begin setting out on the canvas an array already made.
    pub fn array_to_canvas(&mut self, id: ArrayId, set: CanvasSet, dragged: bool) {
        self.array_on_canvas = self.doc.array(id).map(|a| OnCanvas {
            array: a.clone(),
            id: Some(id),
            riders: Default::default(),
            set,
            other_way: false,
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

/// Take a layout along by the `motion` its array is moved whole by, `to` where that takes a
/// point: a row's direction and lengths, a ring's center, the spacing along a path. `was` is how
/// long the source was along each of a row's directions, `own` how long it is now along any.
pub(crate) fn carry(
    layout: &mut ArrayLayout,
    motion: ArrayMotion,
    to: &dyn Fn(DVec2) -> DVec2,
    was: [f64; 2],
    own: &dyn Fn(DVec2) -> f64,
) {
    match (layout, motion) {
        (ArrayLayout::Linear { direction, .. }, ArrayMotion::Turn { degrees, .. })
            if degrees != 0.0 =>
        {
            *direction = (((direction.value + degrees) * 1e9).round() / 1e9).into();
        }
        (
            ArrayLayout::Linear {
                direction,
                sizing,
                clear,
                across,
            },
            ArrayMotion::Scale {
                scale, dimensions, ..
            },
        ) => {
            let mut second = across
                .as_ref()
                .map(|x| drift_core::Amount::from(direction.value + x.angle.value));
            if let (Some(x), Some(to)) = (across.as_mut(), second.as_mut()) {
                let gap = x.clear.then_some((was[1], own));
                scale_row(to, &mut x.sizing, scale, dimensions, gap);
            }
            let gap = clear.then_some((was[0], own));
            scale_row(direction, sizing, scale, dimensions, gap);
            if let (Some(x), Some(to)) = (across, second) {
                turn_to(&mut x.angle, to.value - direction.value);
            }
        }
        (ArrayLayout::Linear { .. }, _) => {}
        // (A path goes its own way; the spacing along it is scaled with the rest.)
        (
            ArrayLayout::Path { sizing, .. },
            ArrayMotion::Scale {
                scale, dimensions, ..
            },
        ) if scale.x.abs() == scale.y.abs() => {
            if let Some(v) = sizing.spacing_mut()
                && (dimensions || v.expr.is_none())
            {
                *v = (v.value * scale.x.abs()).into();
            }
        }
        (ArrayLayout::Path { .. }, _) => {}
        (ArrayLayout::Circular { center, .. }, _) => {
            let c = to(DVec2::new(center[0].value, center[1].value));
            // (A coordinate that stays keeps its expression.)
            for (v, to) in center.iter_mut().zip(c.to_array()) {
                if (to - v.value).abs() > 1e-9 {
                    *v = to.into();
                }
            }
        }
    }
}

/// Set an angle to `degrees`, as one from -180° to 180°, unless it is that already: the same way said otherwise (270° for
/// -90°), or by an expression, stays.
fn turn_to(angle: &mut drift_core::Amount, degrees: f64) {
    let degrees = 180.0 - (180.0 - degrees).rem_euclid(360.0);
    let degrees = (degrees * 1e9).round() / 1e9;
    let off = (degrees - angle.value).rem_euclid(360.0);
    if off.min(360.0 - off) > 1e-8 {
        *angle = degrees.into();
    }
}

/// A row's direction and lengths as `scale` along each axis takes them. Where its spacing is a
/// clear gap, `gap` is how long the source was along it, and how long it is now along any way:
/// it is the step that stretches, and the gap is what the source leaves of it.
fn scale_row(
    direction: &mut drift_core::Amount,
    sizing: &mut Sizing,
    scale: DVec2,
    dimensions: bool,
    gap: Option<(f64, &dyn Fn(DVec2) -> f64)>,
) {
    let along = drift_core::blocks::exact_rotor(direction.value) * scale;
    let factor = along.length();
    // (A length is from first to last, whatever a file says of gaps.)
    let gap = gap.filter(|_| !matches!(sizing, Sizing::Length { .. }));
    let lengths = match sizing {
        Sizing::Spacing { spacing, .. } => [Some(spacing), None],
        Sizing::Length { length, .. } => [Some(length), None],
        Sizing::Fill { most, length } => [Some(most), Some(length)],
    };
    for (k, v) in lengths.into_iter().flatten().enumerate() {
        if dimensions || v.expr.is_none() {
            *v = match (gap, along.try_normalize()) {
                (Some((was, now)), Some(way)) if k == 0 => {
                    let left = (v.value + was) * factor - now(way);
                    (left * 1e9).round() / 1e9
                }
                _ => v.value * factor,
            }
            .into();
        }
    }
    let degrees = (along.to_angle().to_degrees() * 1e9).round() / 1e9;
    if (degrees - direction.value).rem_euclid(360.0) > 1e-9 && scale.x != scale.y {
        *direction = degrees.into();
    }
}

/// The center of a round curve.
fn center(k: &drift_core::EntityKind) -> Option<EntityId> {
    use drift_core::EntityKind as K;
    match k {
        K::Circle { center, .. }
        | K::Arc { center, .. }
        | K::Ellipse { center, .. }
        | K::EllipseArc { center, .. } => Some(*center),
        _ => None,
    }
}

/// Whether `curve` is a piece of `others`, as they were before the edit: all of it runs along
/// them, and none of it along `own`. (Two shapes' sides that ran on into one are partly on
/// each: `own`'s. What is on neither is new: a rounded corner's arc, a chamfer's cut.)
fn is_piece_of_others(curve: &Shape, own: &[Shape], others: &[Shape]) -> bool {
    let b = curve.bounds();
    let extent = b.min.abs().max(b.max.abs()).max_element();
    let near = tolerance::NEAR * tolerance::scale(extent);
    let parts: Vec<&Shape> = own.iter().chain(others).collect();
    let stretches = crate::combine::stretches(curve, &parts, near);
    !stretches.is_empty()
        && stretches.iter().all(|[from, to]| {
            // (Two places, not evenly spaced: one that only crosses it isn't at both.)
            let at = [0.35, 0.6].map(|f| curve.point_at(from + (to - from) * f));
            let along = |s: &Shape| (at.iter()).all(|p| drift_geom::distance(s, *p) <= near);
            others.iter().any(along) && !own.iter().any(along)
        })
}

/// Whether an array can be made as it is set.
pub(crate) fn check(doc: &Document, a: &Array) -> Result<(), EditError> {
    if a.source.is_empty() && a.blocks.is_empty() {
        return Err(EditError::Invalid("select geometry to array first".into()));
    }
    let path = a.layout.path();
    if path.iter().any(|c| a.source.contains(c)) {
        let why = "the path can't be part of what is copied";
        return Err(EditError::Invalid(why.into()));
    }
    if !path.is_empty() {
        let made = doc.generated();
        if path.iter().any(|c| made.contains(c)) {
            let why = "the path can't be something an array, an offset or a wall made";
            return Err(EditError::Invalid(why.into()));
        }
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
        ArrayLayout::Path { .. } => "Path array",
    }
}
