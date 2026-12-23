//! Geometry of block copies that dimensions measure (#485).
//!
//! A copy's curves are not entities: they are its block's, drawn through the copy's
//! placement. What a dimension measures on one is named by an [`EntityId`] all the same, so
//! that every dimension, its label and its file record stay what they were. Those ids are
//! kept here, apart from the drawing's entities: [`Document::get`], [`Document::point`] and
//! [`Document::shape`] answer for them, and nothing that goes through the drawing's entities
//! (drawing, picking, areas, exports, counts, the solver) ever meets one.
//!
//! - An id stands for a [`BlockRef`]: a curve of a copy, one of its points, or a point of
//!   the copy's box or its insertion point (the points snapping offers on it). It is handed
//!   out when the Dimension tool first points there ([`Document::block_ref`]), always the
//!   same one for the same spot, and never reused. One that nothing measures means nothing:
//!   it isn't saved and isn't part of what the drawing is equal to, so handing one out is
//!   no edit.
//! - Where it is now is worked out from the copy and its block whenever either changes
//!   (undo and redo included).
//! - Only dimensions may be on one, and they are always driven: they never constrain.
//! - A dimension whose copy, or whose curve of the block, goes or becomes a curve of a kind
//!   it can't measure goes in the same step.

use super::*;
use crate::Bounds;

/// A part of a block's curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlockSpot {
    /// The curve itself (a block's lone point: the point).
    Curve,
    /// Where the curve starts and ends, as the block is drawn (so a mirrored copy of an arc
    /// keeps which end is which).
    Start,
    End,
    Centre,
    /// The ends of an ellipse's semi-axes.
    Major,
    Minor,
    /// A Bézier's handles.
    Handle1,
    Handle2,
    /// The corners of the copy's box (its extent, square to the drawing, as snapping offers
    /// it): lower left, lower right, upper right, upper left. With the rest below, a point
    /// of the copy rather than of one of its curves: see [`BlockRef::BOX`].
    Corner1,
    Corner2,
    Corner3,
    Corner4,
    /// The middles of the box's sides: bottom, right, top, left.
    Side1,
    Side2,
    Side3,
    Side4,
    /// The middle of the box.
    BoxCentre,
    /// The copy's insertion point. (Last, so that it ends a copy's range of spots.)
    Insert,
}

impl BlockSpot {
    pub const ALL: [BlockSpot; 18] = [
        BlockSpot::Curve,
        BlockSpot::Start,
        BlockSpot::End,
        BlockSpot::Centre,
        BlockSpot::Major,
        BlockSpot::Minor,
        BlockSpot::Handle1,
        BlockSpot::Handle2,
        BlockSpot::Corner1,
        BlockSpot::Corner2,
        BlockSpot::Corner3,
        BlockSpot::Corner4,
        BlockSpot::Side1,
        BlockSpot::Side2,
        BlockSpot::Side3,
        BlockSpot::Side4,
        BlockSpot::BoxCentre,
        BlockSpot::Insert,
    ];

    /// Whether it is a point of the copy (its box or its insertion point), not of a curve.
    pub fn of_copy(self) -> bool {
        self >= BlockSpot::Corner1
    }

    /// As files write it.
    pub fn name(self) -> &'static str {
        match self {
            BlockSpot::Curve => "curve",
            BlockSpot::Start => "start",
            BlockSpot::End => "end",
            BlockSpot::Centre => "centre",
            BlockSpot::Major => "major",
            BlockSpot::Minor => "minor",
            BlockSpot::Handle1 => "handle1",
            BlockSpot::Handle2 => "handle2",
            BlockSpot::Corner1 => "corner1",
            BlockSpot::Corner2 => "corner2",
            BlockSpot::Corner3 => "corner3",
            BlockSpot::Corner4 => "corner4",
            BlockSpot::Side1 => "side1",
            BlockSpot::Side2 => "side2",
            BlockSpot::Side3 => "side3",
            BlockSpot::Side4 => "side4",
            BlockSpot::BoxCentre => "box_centre",
            BlockSpot::Insert => "insert",
        }
    }

    pub fn named(name: &str) -> Option<BlockSpot> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// A curve of a block copy, or a point of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlockRef {
    pub copy: InstanceId,
    /// Which of the block's curves, by its lasting id ([`Block::curve_id`]); [`Self::BOX`]
    /// for a point of the copy itself.
    pub curve: u32,
    pub spot: BlockSpot,
}

impl BlockRef {
    /// `curve` for a point of the copy itself: its box's or its insertion point.
    pub const BOX: u32 = u32::MAX;

    /// A point of copy `copy` itself (`spot` one of its box's, or its insertion point).
    pub fn of_copy(copy: InstanceId, spot: BlockSpot) -> BlockRef {
        BlockRef {
            copy,
            curve: Self::BOX,
            spot,
        }
    }
}

#[derive(Clone, Debug)]
struct Held {
    of: BlockRef,
    /// What it is now, in the world; `None` while the copy or the curve isn't there.
    now: Option<Entity>,
}

/// The ids handed out for block copies' geometry.
#[derive(Clone, Debug, Default)]
pub(super) struct BlockRefs {
    by_id: BTreeMap<EntityId, Held>,
    /// The ids standing for each spot, the one handed out first (restoring an option read
    /// from a file can bring another).
    ids: BTreeMap<BlockRef, Vec<EntityId>>,
}

impl BlockRefs {
    pub(super) fn get(&self, id: EntityId) -> Option<&Entity> {
        self.by_id.get(&id)?.now.as_ref()
    }

    fn insert(&mut self, id: EntityId, of: BlockRef) {
        if let Some(was) = self.by_id.insert(id, Held { of, now: None })
            && let Some(ids) = self.ids.get_mut(&was.of)
        {
            ids.retain(|i| *i != id);
        }
        self.ids.entry(of).or_default().push(id);
    }

    fn id(&self, of: BlockRef) -> Option<EntityId> {
        self.ids.get(&of)?.first().copied()
    }

    fn copies(&self) -> BTreeSet<InstanceId> {
        self.ids.keys().map(|r| r.copy).collect()
    }
}

/// The points of a block's curve, in the block's coordinates.
fn points_of(shape: &Shape) -> Vec<(BlockSpot, DVec2)> {
    use BlockSpot::*;
    match *shape {
        Shape::Point(_) => Vec::new(),
        Shape::Line { a, b } => vec![(Start, a), (End, b)],
        Shape::Circle { center, .. } => vec![(Centre, center)],
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => vec![
            (Centre, center),
            (Start, center + DVec2::from_angle(start) * radius),
            (End, center + DVec2::from_angle(start + sweep) * radius),
        ],
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => {
            let ([c, m, n], ends) =
                crate::shape::ellipse_handles(center, major, minor, start, sweep);
            let mut out = vec![(Centre, c), (Major, m), (Minor, n)];
            if let Some([s, e]) = ends {
                out.extend([(Start, s), (End, e)]);
            }
            out
        }
        Shape::Bezier { p } => vec![(Start, p[0]), (Handle1, p[1]), (Handle2, p[2]), (End, p[3])],
    }
}

/// A block's curve as an entity, on the points `at` names. (Arcs run counter-clockwise, so a
/// mirrored copy's runs from its block's end to its start.)
fn kind_of(
    shape: &Shape,
    i: &Instance,
    at: impl Fn(BlockSpot) -> Option<EntityId>,
) -> Option<EntityKind> {
    use BlockSpot::*;
    let (start, end) = if i.mirror { (End, Start) } else { (Start, End) };
    Some(match *shape {
        Shape::Point(p) => EntityKind::Point(i.apply(p)),
        Shape::Line { .. } => EntityKind::Line {
            a: at(Start)?,
            b: at(End)?,
        },
        Shape::Circle { radius, .. } => EntityKind::Circle {
            center: at(Centre)?,
            radius: radius * i.scale,
        },
        Shape::Arc { .. } => EntityKind::Arc {
            center: at(Centre)?,
            start: at(start)?,
            end: at(end)?,
        },
        Shape::Ellipse {
            center,
            major,
            minor,
            start: from,
            sweep,
        } => {
            let (_, ends) = crate::shape::ellipse_handles(center, major, minor, from, sweep);
            let (center, major, minor) = (at(Centre)?, at(Major)?, at(Minor)?);
            match ends {
                Some(_) => EntityKind::EllipseArc {
                    center,
                    major,
                    minor,
                    start: at(start)?,
                    end: at(end)?,
                },
                None => EntityKind::Ellipse {
                    center,
                    major,
                    minor,
                },
            }
        }
        Shape::Bezier { .. } => EntityKind::Bezier {
            a: at(Start)?,
            c1: at(Handle1)?,
            c2: at(Handle2)?,
            b: at(End)?,
        },
    })
}

impl Document {
    /// Whether `id` stands for geometry of a block copy.
    pub fn is_block_ref(&self, id: EntityId) -> bool {
        self.block_refs.by_id.contains_key(&id)
    }

    /// What geometry of a block copy `id` stands for.
    pub fn block_ref_of(&self, id: EntityId) -> Option<BlockRef> {
        Some(self.block_refs.by_id.get(&id)?.of)
    }

    /// Whether a constraint is on a block copy's geometry: a dimension that only measures.
    pub fn on_block_copy(&self, c: &Constraint) -> bool {
        !self.block_refs.by_id.is_empty() && c.entities().any(|e| self.is_block_ref(e))
    }

    /// Whether dimension `id` is on a block copy's geometry.
    pub fn measures_block_copy(&self, id: ConstraintId) -> bool {
        self.constraints
            .get(&id)
            .is_some_and(|c| self.on_block_copy(c))
    }

    /// The curve of copy `copy`'s block with lasting id `curve`, as the copy shows it, in
    /// the block's coordinates.
    pub fn block_curve(&self, copy: InstanceId, curve: u32) -> Option<&BlockItem> {
        let i = self.instances.get(&copy)?;
        let b = self.blocks.get(&i.block)?;
        // (One the copy's values hide isn't there to measure: what is on it is lost until
        // it shows again.)
        b.drawn(i.set)
            .0
            .get(b.curve_index(curve)?)
            .filter(|item| !item.hidden)
    }

    /// Where a point of copy `copy` itself is, in the world: a corner, side middle or the
    /// middle of its box (the extent of its curves as placed, square to the drawing), or its
    /// insertion point. `None` for a spot of a curve, or a box with nothing in it.
    pub fn copy_point(&self, copy: InstanceId, spot: BlockSpot) -> Option<DVec2> {
        let i = self.instances.get(&copy)?;
        if spot == BlockSpot::Insert {
            return Some(i.at);
        }
        let mut b = Bounds::EMPTY;
        for item in self.instance_shown(copy) {
            let s = item.shape.bounds();
            b.include(s.min);
            b.include(s.max);
        }
        if b.is_empty() {
            return None;
        }
        let (lo, hi, c) = (b.min, b.max, b.center());
        Some(match spot {
            BlockSpot::Corner1 => lo,
            BlockSpot::Corner2 => DVec2::new(hi.x, lo.y),
            BlockSpot::Corner3 => hi,
            BlockSpot::Corner4 => DVec2::new(lo.x, hi.y),
            BlockSpot::Side1 => DVec2::new(c.x, lo.y),
            BlockSpot::Side2 => DVec2::new(hi.x, c.y),
            BlockSpot::Side3 => DVec2::new(c.x, hi.y),
            BlockSpot::Side4 => DVec2::new(lo.x, c.y),
            BlockSpot::BoxCentre => c,
            _ => return None,
        })
    }

    /// The id standing for a block copy's geometry, handed out now if nothing has asked for
    /// it before. Not an edit. `None` if the copy has no such geometry.
    pub fn block_ref(&mut self, of: BlockRef) -> Option<EntityId> {
        if of.spot.of_copy() || of.curve == BlockRef::BOX {
            if of.curve != BlockRef::BOX || self.copy_point(of.copy, of.spot).is_none() {
                return None;
            }
            if self.block_refs.id(of).is_none() {
                let id = EntityId(self.next_id);
                self.next_id += 1;
                self.block_refs.insert(id, of);
                self.place_block_refs(of.copy);
            }
            return self.block_refs.id(of);
        }
        let shape = self.block_curve(of.copy, of.curve)?.shape;
        let points = points_of(&shape);
        if of.spot != BlockSpot::Curve && !points.iter().any(|(s, _)| *s == of.spot) {
            return None;
        }
        // (A curve with all its points: they are what it is measured by.)
        let mut made = false;
        for spot in [BlockSpot::Curve]
            .into_iter()
            .chain(points.into_iter().map(|(s, _)| s))
        {
            let r = BlockRef { spot, ..of };
            if self.block_refs.id(r).is_none() {
                let id = EntityId(self.next_id);
                self.next_id += 1;
                self.block_refs.insert(id, r);
                made = true;
            }
        }
        if made {
            self.place_block_refs(of.copy);
        }
        self.block_refs.id(of)
    }

    /// Have `id` stand for `of` (loading a file). False if it is already something else.
    pub fn insert_block_ref(&mut self, id: EntityId, of: BlockRef) -> bool {
        if self.entities.contains_key(&id) || self.is_block_ref(id) {
            return false;
        }
        self.next_id = self.next_id.max(id.0.saturating_add(1));
        self.block_refs.insert(id, of);
        self.place_block_refs(of.copy);
        true
    }

    /// The ids something measures, each with what it stands for, and the points of the
    /// curves among them: what a file holds.
    pub fn block_refs_in_use(&self) -> Vec<(EntityId, BlockRef)> {
        if self.block_refs.by_id.is_empty() {
            return Vec::new();
        }
        let sheets = self
            .sheets
            .values()
            .flat_map(|s| s.annotations.values())
            .flat_map(|a| a.entities());
        let mut used: BTreeSet<EntityId> = self
            .constraints
            .values()
            .chain(self.measurements.values())
            .flat_map(|c| c.entities())
            .chain(sheets)
            .filter(|e| self.is_block_ref(*e))
            .collect();
        let points: Vec<EntityId> = used
            .iter()
            .filter_map(|e| self.block_refs.get(*e))
            .flat_map(|e| e.kind.points())
            .collect();
        used.extend(points);
        used.into_iter()
            .filter_map(|e| Some((e, self.block_ref_of(e)?)))
            .collect()
    }

    /// Take in what `other`'s ids stand for (its dimensions become this drawing's).
    pub(super) fn adopt_block_refs(&mut self, other: &Document) {
        for (id, of) in other.block_refs_in_use() {
            if self.block_ref_of(id) != Some(of) {
                self.block_refs.insert(id, of);
            }
            self.place_block_refs(of.copy);
        }
    }

    /// Work out again where a copy's geometry is. Returns whether something that was there
    /// is gone, or is a curve of another kind.
    pub(super) fn place_block_refs(&mut self, copy: InstanceId) -> bool {
        if self.block_refs.by_id.is_empty() {
            return false;
        }
        let first = BlockRef {
            copy,
            curve: 0,
            spot: BlockSpot::Curve,
        };
        let last = BlockRef::of_copy(copy, BlockSpot::Insert);
        let held: Vec<(BlockRef, Vec<EntityId>)> = self
            .block_refs
            .ids
            .range(first..=last)
            .map(|(r, ids)| (*r, ids.clone()))
            .collect();
        let mut lost = false;
        for (of, ids) in held {
            let now = self.place_block_ref(of);
            for id in ids {
                let was = self.block_refs.by_id.get(&id).and_then(|h| h.now);
                if was == now {
                    continue;
                }
                let same = |a: &Entity, b: &Entity| {
                    std::mem::discriminant(&a.kind) == std::mem::discriminant(&b.kind)
                };
                lost |= was.is_some_and(|was| !now.is_some_and(|now| same(&was, &now)));
                if let Some(h) = self.block_refs.by_id.get_mut(&id) {
                    h.now = now;
                }
            }
        }
        lost
    }

    fn place_block_ref(&self, of: BlockRef) -> Option<Entity> {
        let i = self.instances.get(&of.copy)?;
        if of.curve == BlockRef::BOX {
            let at = of
                .spot
                .of_copy()
                .then(|| self.copy_point(of.copy, of.spot))??;
            return Some(Entity {
                layer: i.layer,
                ..Entity::new(EntityKind::Point(at))
            });
        }
        let item = self.block_curve(of.copy, of.curve)?;
        let kind = match of.spot {
            BlockSpot::Curve => kind_of(&item.shape, i, |spot| {
                self.block_refs.id(BlockRef { spot, ..of })
            })?,
            BlockSpot::Corner1
            | BlockSpot::Corner2
            | BlockSpot::Corner3
            | BlockSpot::Corner4
            | BlockSpot::Side1
            | BlockSpot::Side2
            | BlockSpot::Side3
            | BlockSpot::Side4
            | BlockSpot::BoxCentre
            | BlockSpot::Insert => return None,
            spot => EntityKind::Point(
                points_of(&item.shape)
                    .into_iter()
                    .find(|(s, _)| *s == spot)
                    .map(|(_, p)| i.apply(p))?,
            ),
        };
        Some(Entity {
            style: item.style,
            layer: i.layer,
            appearance: item.appearance,
            ..Entity::new(kind)
        })
    }

    /// [`place_block_refs`](Self::place_block_refs) for every copy of `block`.
    pub(super) fn place_block_refs_of(&mut self, block: BlockId) -> bool {
        if self.block_refs.by_id.is_empty() {
            return false;
        }
        let mut lost = false;
        for copy in self.block_refs.copies() {
            if self.instances.get(&copy).is_some_and(|i| i.block == block) {
                lost |= self.place_block_refs(copy);
            }
        }
        lost
    }

    /// A copy changed (or went): what is measured on it follows, and a dimension left with
    /// nothing to measure goes.
    pub(super) fn follow_copy(&mut self, copy: InstanceId) {
        if self.place_block_refs(copy) {
            self.drop_lost_copy_dimensions();
        }
    }

    /// [`follow_copy`](Self::follow_copy) for every copy of a block that changed.
    pub(super) fn follow_block(&mut self, block: BlockId) {
        if self.place_block_refs_of(block) {
            self.drop_lost_copy_dimensions();
        }
    }

    /// Dimensions on block copies whose geometry is gone, or is of a kind they can't
    /// measure, go.
    fn drop_lost_copy_dimensions(&mut self) {
        let lost = |c: &Constraint| self.on_block_copy(c) && self.validate(c).is_err();
        let dims: Vec<ConstraintId> = self
            .constraints
            .iter()
            .filter(|(_, c)| lost(c))
            .map(|(id, _)| *id)
            .collect();
        let measured: Vec<MeasurementId> = self
            .measurements
            .iter()
            .filter(|(_, c)| lost(c))
            .map(|(id, _)| *id)
            .collect();
        for id in dims {
            self.remove_constraint(id);
        }
        for id in measured {
            self.remove_measurement(id);
        }
        self.settle_sheets();
    }

    /// Remove every dimension on copy `copy`'s curves, on sheets too: it is to show another
    /// block, whose curves are not those measured. (Those only on its box and insertion
    /// point stay: the other block has them too.)
    pub fn remove_copy_dimensions(&mut self, copy: InstanceId) {
        if self.block_refs.by_id.is_empty() {
            return;
        }
        let on = |e: EntityId| {
            self.block_ref_of(e)
                .is_some_and(|r| r.copy == copy && !r.spot.of_copy())
        };
        let dims: Vec<ConstraintId> = self
            .constraints
            .iter()
            .filter(|(_, c)| c.entities().any(on))
            .map(|(id, _)| *id)
            .collect();
        let measured: Vec<MeasurementId> = self
            .measurements
            .iter()
            .filter(|(_, c)| c.entities().any(on))
            .map(|(id, _)| *id)
            .collect();
        let sheets: Vec<(SheetId, SheetAnnotationId)> = self
            .sheets
            .iter()
            .flat_map(|(s, sheet)| sheet.annotations.iter().map(move |(a, x)| (*s, *a, x)))
            .filter(|(.., x)| x.entities().into_iter().any(on))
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

    /// Copy `copy` is about to become geometry, its `k`th curve the entity `made[k]`: what
    /// is measured on the copy is measured on those instead (still as references).
    pub fn measure_exploded(&mut self, copy: InstanceId, made: &[Option<EntityId>]) {
        if self.block_refs.by_id.is_empty() {
            return;
        }
        let Some(b) = self
            .instances
            .get(&copy)
            .and_then(|i| self.blocks.get(&i.block))
        else {
            return;
        };
        let mut to: BTreeMap<EntityId, EntityId> = BTreeMap::new();
        for (of, ids) in &self.block_refs.ids {
            if of.copy != copy || of.spot != BlockSpot::Curve {
                continue;
            }
            let (Some(new), Some(now)) = (
                b.curve_index(of.curve)
                    .and_then(|k| made.get(k).copied().flatten()),
                ids.first().and_then(|id| self.block_refs.get(*id)),
            ) else {
                continue;
            };
            let Some(entity) = self.entities.get(&new) else {
                continue;
            };
            let mut pair = |of: BlockRef, new: EntityId| {
                for id in self.block_refs.ids.get(&of).into_iter().flatten() {
                    to.insert(*id, new);
                }
            };
            pair(*of, new);
            // (The same kind of curve, so the same points in the same order.)
            for (old, new) in now.kind.points().zip(entity.kind.points()) {
                if let Some(of) = self.block_ref_of(old) {
                    pair(of, new);
                }
            }
        }
        // A point of the copy itself goes onto a point of what is made that is where it is,
        // if one is (a box's corner on the corner of a drawn outline, the insertion point
        // on a drawn point); one with none has nothing left to measure, and goes with the
        // copy.
        let made_points: Vec<(EntityId, DVec2)> = made
            .iter()
            .flatten()
            .filter_map(|e| self.entities.get(e))
            .flat_map(|e| e.kind.points())
            .chain(made.iter().flatten().copied())
            .filter_map(|p| Some((p, self.point(p).ok()?)))
            .collect();
        for (of, ids) in &self.block_refs.ids {
            if of.copy != copy || of.curve != BlockRef::BOX {
                continue;
            }
            let Some(at) = ids
                .first()
                .and_then(|id| self.block_refs.get(*id))
                .and_then(|e| match e.kind {
                    EntityKind::Point(p) => Some(p),
                    _ => None,
                })
            else {
                continue;
            };
            let near = crate::tolerance::same(at.abs().max_element());
            let Some((new, _)) = made_points
                .iter()
                .filter(|(_, p)| p.distance(at) <= near)
                .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
            else {
                continue;
            };
            for id in ids {
                to.insert(*id, *new);
            }
        }
        let map = |e: EntityId| to.get(&e).copied().unwrap_or(e);
        let on = |c: &Constraint| c.entities().any(|e| to.contains_key(&e));
        let dims: Vec<(ConstraintId, Constraint)> = self
            .constraints
            .iter()
            .filter(|(_, c)| on(c))
            .map(|(id, c)| (*id, c.map_entities(map)))
            .collect();
        let measured: Vec<(MeasurementId, Constraint)> = self
            .measurements
            .iter()
            .filter(|(_, c)| on(c))
            .map(|(id, c)| (*id, c.map_entities(map)))
            .collect();
        for (id, c) in dims {
            // (One between two ends that are now one point has nothing to measure.)
            if self.set_constraint(id, c).is_err() {
                self.remove_constraint(id);
            }
        }
        for (id, c) in measured {
            self.remove_measurement(id);
            let _ = self.insert_measurement(id, c);
        }
        for (from, into) in to {
            self.retie_sheets(from, into);
        }
    }
}
