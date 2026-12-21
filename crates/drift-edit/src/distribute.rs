//! Distribute (#757): space the picked objects evenly, once. The two outermost stay and the
//! rest go between them, by their centers or with equal gaps; or the first stays and the rest
//! follow it a typed gap apart. What an object is, and how it moves, is as Align has it
//! ([`crate::align`]): a block copy, a group, a closed shape, a wall or a text goes whole, no
//! relation is left, and if one can't get to its place nothing moves.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use drift_core::{
    Bounds, Constraint, ConstraintId, DVec2, EntityId, EntityKind, GroupId, Instance, InstanceId,
    Layer, LayerId, OffsetId, SketchText, TextId, WallId,
};
use drift_solver::Param;

use crate::align::Refusal;
use crate::build::BuildHit;
use crate::editor::Editor;

/// Which way the objects are spaced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    /// Left to right.
    #[default]
    Horizontal,
    /// Top to bottom.
    Vertical,
}

impl Axis {
    /// The coordinate it goes along.
    fn slot(self) -> usize {
        match self {
            Axis::Horizontal => 0,
            Axis::Vertical => 1,
        }
    }

    /// Whether the coordinate grows (1) or falls (-1) from the first object to the last: they
    /// are taken as read, from the left and from the top.
    fn sign(self) -> f64 {
        match self {
            Axis::Horizontal => 1.0,
            Axis::Vertical => -1.0,
        }
    }
}

/// What is made even.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spacing {
    /// The distances between centers, the outermost two staying.
    Centers,
    /// The gaps between one object's box and the next's, the outermost two staying. Objects
    /// with no room between them overlap by the same amount.
    Gaps,
    /// This gap (mm; negative overlaps them) from each to the next, the first staying.
    Gap(f64),
}

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distributed {
    Moved,
    /// They were spaced so already: nothing changed.
    Already,
}

/// The fewest objects that can be distributed.
const FEWEST: usize = 3;

/// What picks are one object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Unit {
    Group(GroupId),
    Wall(WallId),
    /// A curve or a point of its own, or a closed shape by the first of its curves.
    Shape(EntityId),
}

/// Something that moves as one.
#[derive(Debug)]
struct Object {
    /// The geometry that moves itself, and the points it is defined by.
    ids: Vec<EntityId>,
    points: BTreeSet<EntityId>,
    instances: Vec<(InstanceId, Instance)>,
    texts: Vec<(TextId, SketchText)>,
    walls: BTreeSet<WallId>,
    bounds: Bounds,
}

impl Default for Object {
    fn default() -> Self {
        Self {
            ids: Vec::new(),
            points: BTreeSet::new(),
            instances: Vec::new(),
            texts: Vec::new(),
            walls: BTreeSet::new(),
            bounds: Bounds::EMPTY,
        }
    }
}

impl Object {
    fn take(&mut self, other: Object) {
        self.ids.extend(other.ids);
        self.points.extend(other.points);
        self.instances.extend(other.instances);
        self.texts.extend(other.texts);
        self.walls.extend(other.walls);
        self.bounds = self.bounds.union(other.bounds);
    }
}

/// An object's extent along the axis, from the first towards the last.
#[derive(Clone, Copy, Debug)]
struct Span {
    lo: f64,
    hi: f64,
}

impl Span {
    fn of(b: &Bounds, axis: Axis) -> Self {
        let (p, q) = (
            axis.sign() * b.min[axis.slot()],
            axis.sign() * b.max[axis.slot()],
        );
        Self {
            lo: p.min(q),
            hi: p.max(q),
        }
    }

    fn middle(self) -> f64 {
        (self.lo + self.hi) * 0.5
    }
}

/// How close two places are to count as one, where a move puts them (as Align's).
fn slack(extent: f64) -> f64 {
    1e3 * drift_core::tolerance::same(extent)
}

/// How far each of `boxes` goes along the axis (towards the last), so that they are spaced.
fn shifts(boxes: &[Bounds], axis: Axis, spacing: Spacing) -> Vec<f64> {
    let spans: Vec<Span> = boxes.iter().map(|b| Span::of(b, axis)).collect();
    let slack = slack(
        boxes
            .iter()
            .flat_map(|b| [b.min, b.max])
            .fold(0.0, |m, p| p.abs().max_element().max(m)),
    );
    // (Whole steps, so what is level but for rounding is a tie, in an order that holds.)
    let step = |v: f64| (v / slack).round();
    // Ties go by where they start, then as read across the axis, then as they were made.
    let across = match axis {
        Axis::Horizontal => Axis::Vertical,
        Axis::Vertical => Axis::Horizontal,
    };
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    let key = |i: usize| {
        (
            step(spans[i].middle()),
            step(spans[i].lo),
            step(Span::of(&boxes[i], across).middle()),
        )
    };
    order.sort_by(|&a, &b| {
        let (a, b) = (key(a), key(b));
        a.0.total_cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.total_cmp(&b.2))
    });
    // By gaps, the outermost are those whose edges are, whatever their centers: the run
    // keeps its two ends.
    if spacing != Spacing::Centers {
        let first = (0..order.len())
            .min_by(|&a, &b| step(spans[order[a]].lo).total_cmp(&step(spans[order[b]].lo)));
        if let Some(first) = first {
            order[..=first].rotate_right(1);
        }
    }
    if spacing == Spacing::Gaps {
        let last = (1..order.len())
            .max_by(|&a, &b| step(spans[order[a]].hi).total_cmp(&step(spans[order[b]].hi)));
        if let Some(last) = last {
            order[last..].rotate_left(1);
        }
    }
    let mut out = vec![0.0; boxes.len()];
    let [first, between @ .., last] = &order[..] else {
        return out;
    };
    let (start, end) = (spans[*first], spans[*last]);
    let steps = (order.len() - 1) as f64;
    match spacing {
        Spacing::Centers => {
            let pitch = (end.middle() - start.middle()) / steps;
            for (k, &i) in between.iter().enumerate() {
                out[i] = start.middle() + pitch * (k + 1) as f64 - spans[i].middle();
            }
        }
        Spacing::Gaps | Spacing::Gap(_) => {
            let gap = match spacing {
                Spacing::Gap(gap) => gap,
                _ => {
                    let filled: f64 = between.iter().map(|&i| spans[i].hi - spans[i].lo).sum();
                    (end.lo - start.hi - filled) / steps
                }
            };
            let mut at = start.hi + gap;
            for &i in between {
                out[i] = at - spans[i].lo;
                at += spans[i].hi - spans[i].lo + gap;
            }
            if let Spacing::Gap(_) = spacing {
                out[*last] = at - end.lo;
            }
        }
    }
    for shift in &mut out {
        if shift.abs() <= slack {
            *shift = 0.0;
        }
    }
    out
}

/// Sets that are joined up, however many steps apart.
struct Joined(Vec<usize>);

impl Joined {
    fn top(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }

    /// (The earlier one leads.)
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.top(a), self.top(b));
        self.0[a.max(b)] = a.min(b);
    }
}

/// The drawing's curves by the points they end at, to find closed shapes: made once for all the
/// picks (looking up what ends at one point takes a pass over the drawing).
struct Rings {
    ends: HashMap<EntityId, [EntityId; 2]>,
    at: HashMap<EntityId, Vec<EntityId>>,
    /// Curves found to be part of no ring.
    open: BTreeSet<EntityId>,
}

impl Rings {
    fn of(ed: &Editor) -> Self {
        let curves = ed.doc.iter();
        let ends: HashMap<EntityId, [EntityId; 2]> = curves
            .filter_map(|(id, e)| Some((id, e.kind.ends()?)))
            .collect();
        let mut at: HashMap<EntityId, Vec<EntityId>> = HashMap::new();
        for (id, [a, b]) in &ends {
            at.entry(*a).or_default().push(*id);
            at.entry(*b).or_default().push(*id);
        }
        Self {
            ends,
            at,
            open: BTreeSet::new(),
        }
    }

    /// The curves of the closed shape `id` is a side of: joined end to end, two at each corner.
    fn through(&mut self, id: EntityId) -> Option<Vec<EntityId>> {
        let [start, mut end] = *self.ends.get(&id)?;
        let mut ring = vec![id];
        let mut now = id;
        while end != start && !self.open.contains(&now) {
            let next = match self.at.get(&end).map(Vec::as_slice) {
                Some(&[a, b]) if a != b => {
                    if a == now {
                        b
                    } else {
                        a
                    }
                }
                _ => break,
            };
            let Some([a, b]) = self.ends.get(&next).copied() else {
                break;
            };
            end = if a == end { b } else { a };
            now = next;
            ring.push(now);
        }
        // (Back where it started, with nothing else joined on there.)
        if end == start && ring.len() > 1 && self.at.get(&start).is_some_and(|c| c.len() == 2) {
            return Some(ring);
        }
        self.open.extend(ring);
        None
    }
}

impl Editor {
    /// Whether three or more objects are picked that can be told apart, one way or the other.
    pub fn can_distribute(&self) -> bool {
        // (At least as many picks as objects.)
        self.selection.len() + self.selected_instances.len() + self.selected_texts.len() >= FEWEST
            && [Axis::Horizontal, Axis::Vertical].iter().any(|axis| {
                self.objects_picked(*axis)
                    // (One that can't move is refused when asked, with its reason.)
                    .map_or(true, |objects| objects.len() >= FEWEST)
            })
    }

    /// Space the picked objects evenly along `axis`, once, as one undo step. Nothing is left
    /// relating them. Refused, with nothing changed, if any of them can't get to its place.
    pub fn distribute(&mut self, axis: Axis, spacing: Spacing) -> Result<Distributed, Refusal> {
        if let Spacing::Gap(gap) = spacing
            && !gap.is_finite()
        {
            return Err("Can't distribute: that gap isn't a length".into());
        }
        let objects = self.objects_picked(axis)?;
        if objects.len() < FEWEST {
            return Err("Pick three or more objects (those joined together count as one)".into());
        }
        let boxes: Vec<Bounds> = objects.iter().map(|o| o.bounds).collect();
        let shifts: Vec<DVec2> = shifts(&boxes, axis, spacing)
            .into_iter()
            .map(|s| match axis {
                Axis::Horizontal => DVec2::new(axis.sign() * s, 0.0),
                Axis::Vertical => DVec2::new(0.0, axis.sign() * s),
            })
            .collect();
        if shifts.iter().all(|s| *s == DVec2::ZERO) {
            return Ok(Distributed::Already);
        }
        let moving = || {
            let pairs = objects.iter().zip(&shifts);
            pairs.filter(|(_, s)| **s != DVec2::ZERO)
        };
        self.unlocked(moving().map(|(o, _)| o))?;
        // Where every point of them is to be: the ones that stay too.
        let places: Vec<Vec<(EntityId, DVec2)>> = objects
            .iter()
            .zip(&shifts)
            .map(|(o, shift)| {
                let at = |p: &EntityId| Some((*p, self.doc.point(*p).ok()? + *shift));
                o.points.iter().filter_map(at).collect()
            })
            .collect();
        self.doc.begin();
        for (object, shift) in moving() {
            self.move_object(object, *shift);
        }
        // (Looked at after all have moved: one could pull another off its place.)
        let landed = |(p, to): &(EntityId, DVec2)| {
            self.doc
                .point(*p)
                .is_ok_and(|now| now.distance(*to) <= slack(to.abs().max_element()))
        };
        let missed = places.iter().position(|at| !at.iter().all(landed));
        if let Some(missed) = missed {
            self.doc.rollback();
            self.sync();
            return Err(self.holding(&objects[missed], axis));
        }
        if !self.commit("Distribute") {
            let why = self.out.notice.take();
            return Err(Refusal {
                why: why.unwrap_or_else(|| "Can't distribute: held by its relations".into()),
                held_by: Vec::new(),
            });
        }
        // A picked area goes with the shape round it.
        if let Some(seed) = self.selected_region
            && let Some((_, shift)) = objects
                .iter()
                .zip(&shifts)
                .find(|(o, _)| !o.ids.is_empty() && o.bounds.contains(&Bounds::from_point(seed)))
        {
            self.selected_region = Some(seed + *shift);
        }
        Ok(Distributed::Moved)
    }

    /// Move one object in the open transaction, as a nudge moves what is picked.
    fn move_object(&mut self, object: &Object, shift: DVec2) {
        self.move_instances(&object.instances, shift);
        for (id, text) in &object.texts {
            let mut moved = text.clone();
            moved.at += shift;
            self.doc.set_text(*id, moved);
        }
        if !object.ids.is_empty() {
            let dragged: Vec<Param> = object
                .points
                .iter()
                .copied()
                .flat_map(Param::point)
                .collect();
            self.drag_to(&object.ids, shift, &dragged);
        }
    }

    /// Refused if any of `objects` is on a locked layer, or shares a point with a curve that is.
    fn unlocked<'a>(&self, objects: impl Iterator<Item = &'a Object>) -> Result<(), Refusal> {
        let check = |layer: &Layer| {
            if layer.locked {
                return Err(Refusal::from(
                    format!("The layer {} is locked", layer.name).as_str(),
                ));
            }
            Ok(())
        };
        let of = |id: LayerId| self.doc.layer(id).map_or(Ok(()), check);
        let mut points = BTreeSet::new();
        for o in objects {
            for id in &o.ids {
                check(self.doc.layer_of(*id))?;
            }
            for (_, copy) in &o.instances {
                of(copy.layer)?;
            }
            for (_, text) in &o.texts {
                of(text.layer)?;
            }
            points.extend(o.points.iter().copied());
        }
        if points.is_empty() || !self.doc.layers().any(|(_, l)| l.locked) {
            return Ok(());
        }
        for (id, e) in self.doc.iter() {
            if e.kind.points().any(|p| points.contains(&p)) {
                check(self.doc.layer_of(id))?;
            }
        }
        Ok(())
    }

    /// Why `object` doesn't get to its place: the relations that reach out of it and say
    /// something along the axis.
    fn holding(&self, object: &Object, axis: Axis) -> Refusal {
        let inside = |e: EntityId| object.points.contains(&e) || object.ids.contains(&e);
        let held_by: Vec<ConstraintId> = self
            .doc
            .constraints()
            .filter(|(id, c)| {
                !self.doc.is_driven(*id)
                    && c.entities().any(inside)
                    && (c.is_point_fix() || !c.entities().all(inside))
                    && self.ties(c, axis)
            })
            .map(|(id, _)| id)
            .collect();
        let names: BTreeSet<&str> = held_by
            .iter()
            .filter_map(|id| self.doc.constraint(*id))
            .map(|c| {
                if c.is_point_fix() {
                    "Fix"
                } else {
                    c.type_name()
                }
            })
            .collect();
        let by = match names.first() {
            Some(name) if names.len() == 1 => *name,
            Some(_) if names.contains("Fix") => "Fix",
            None if !object.walls.is_empty() => "the walls it joins",
            _ => "its relations",
        };
        Refusal {
            why: format!("Can't distribute: held by {by}"),
            held_by,
        }
    }

    /// Whether a relation stops one of what it relates from sliding along the axis alone.
    fn ties(&self, c: &Constraint, axis: Axis) -> bool {
        let along = |line: EntityId| self.runs_along(line, axis);
        match *c {
            // Level with each other, or so far above: free to go sideways. And the other way.
            Constraint::HorizontalPoints { .. }
            | Constraint::VerticalDistance { .. }
            | Constraint::FixY { .. } => axis == Axis::Vertical,
            Constraint::VerticalPoints { .. }
            | Constraint::HorizontalDistance { .. }
            | Constraint::FixX { .. } => axis == Axis::Horizontal,
            // Direction and size, wherever they are.
            Constraint::Horizontal { .. }
            | Constraint::Vertical { .. }
            | Constraint::Parallel { .. }
            | Constraint::Perpendicular { .. }
            | Constraint::Angle { .. }
            | Constraint::Equal { .. }
            | Constraint::EqualDistance { .. }
            | Constraint::RadialGap { .. }
            | Constraint::Radius { .. }
            | Constraint::Diameter { .. }
            | Constraint::FixRadius { .. } => false,
            // Along a line that runs that way, they slide.
            Constraint::Collinear { a, .. } => !along(a),
            Constraint::PointOnCurve { curve, .. } => !along(curve),
            Constraint::PointLineDistance { line, .. } => !along(line),
            Constraint::Tangent { a, b } => !along(a) && !along(b),
            Constraint::Coincident { .. }
            | Constraint::Concentric { .. }
            | Constraint::Coradial { .. }
            | Constraint::Symmetric { .. }
            | Constraint::Smooth { .. }
            | Constraint::Midpoint { .. }
            | Constraint::MidpointOf { .. }
            | Constraint::Corner { .. }
            | Constraint::Fix { .. }
            | Constraint::Distance { .. } => true,
        }
    }

    /// Whether `id` is a straight line that runs along the axis.
    fn runs_along(&self, id: EntityId, axis: Axis) -> bool {
        let Some(EntityKind::Line { a, b }) = self.doc.get(id).map(|e| e.kind) else {
            return false;
        };
        let (Ok(a), Ok(b)) = (self.doc.point(a), self.doc.point(b)) else {
            return false;
        };
        let off = (b - a)[1 - axis.slot()].abs();
        a != b && off <= drift_core::tolerance::same(a.abs().max(b.abs()).max_element())
    }

    /// The objects picked: block copies, texts, groups, walls, closed shapes and curves. Those
    /// that share a point, or that a relation keeps from sliding apart along the axis, are one.
    fn objects_picked(&self, axis: Axis) -> Result<Vec<Object>, Refusal> {
        let mut units: BTreeMap<Unit, Vec<EntityId>> = BTreeMap::new();
        let mut in_walls: BTreeSet<WallId> = BTreeSet::new();
        let mut offsets: BTreeSet<OffsetId> = BTreeSet::new();
        self.gather_units(&mut units, &mut in_walls, &mut offsets);

        let faces = self.wall_boxes();
        let mut objects: Vec<Object> = units
            .into_iter()
            .map(|(unit, members)| self.object_of(unit, &members, &faces))
            .collect();
        let copies = self.picked_instances().into_iter().map(|copy| Object {
            bounds: self.instance_bounds(copy.0),
            instances: vec![copy],
            ..Object::default()
        });
        let texts = self.selected_texts.iter().filter_map(|id| {
            Some(Object {
                bounds: self.text_outline(*id)?.bounds,
                texts: vec![(*id, self.doc.text(*id)?.clone())],
                ..Object::default()
            })
        });
        objects.extend(copies.chain(texts));
        objects.retain(|o| !o.bounds.is_empty());

        // Whose each thing is.
        let mut joined = Joined((0..objects.len()).collect());
        let mut owner: HashMap<EntityId, usize> = HashMap::new();
        let mut wall_owner: HashMap<WallId, usize> = HashMap::new();
        for (i, o) in objects.iter().enumerate() {
            for id in o.ids.iter().chain(&o.points) {
                let of = *owner.entry(*id).or_insert(i);
                joined.join(of, i);
            }
            for w in &o.walls {
                let of = *wall_owner.entry(*w).or_insert(i);
                joined.join(of, i);
            }
        }
        let of = |id: EntityId| {
            let wall = || wall_owner.get(&self.wall_of(id)?);
            owner.get(&id).or_else(wall).copied()
        };

        // What only follows something else has to have it along.
        if in_walls.iter().any(|w| !wall_owner.contains_key(w)) {
            return Err("A door or window slides along its wall: pick the wall".into());
        }
        for x in offsets {
            let Some(offset) = self.doc.offset(x) else {
                continue;
            };
            let Some(source) = offset.source.iter().find_map(|id| of(*id)) else {
                return Err("An offset's curves follow its source: pick the source".into());
            };
            let shapes = self.offset_curves(x).into_iter();
            let bounds = shapes.filter_map(|id| self.doc.shape(id));
            objects[source].bounds =
                bounds.fold(objects[source].bounds, |b, s| b.union(s.bounds()));
        }

        // What is tied together.
        for (id, c) in self.doc.constraints() {
            let mut on = c.entities().filter_map(of);
            let Some(first) = on.next() else { continue };
            let rest: Vec<usize> = on.filter(|i| *i != first).collect();
            if !rest.is_empty() && !self.doc.is_driven(id) && self.ties(c, axis) {
                rest.into_iter().for_each(|i| joined.join(first, i));
            }
        }
        // (A wall that ends on another slides along it where that runs along the axis.)
        for (w, i) in &wall_owner {
            let ends = self.doc.wall(*w).into_iter().flat_map(|w| &w.ends);
            for (host, seg) in ends.filter_map(|e| e.tee) {
                let Some(on) = wall_owner.get(&host) else {
                    continue;
                };
                let slides = self
                    .seg_curve(host, seg)
                    .is_some_and(|c| self.runs_along(c, axis));
                if !slides {
                    joined.join(*i, *on);
                }
            }
        }

        let mut out: BTreeMap<usize, Object> = BTreeMap::new();
        for (i, o) in objects.into_iter().enumerate() {
            out.entry(joined.top(i)).or_default().take(o);
        }
        Ok(out.into_values().collect())
    }

    /// Sort the picked geometry into objects by what a click on each stands for: its group, its
    /// wall, the closed shape it is a side of, or itself. Openings (by their walls) and offsets
    /// go apart: they follow something else.
    fn gather_units(
        &self,
        units: &mut BTreeMap<Unit, Vec<EntityId>>,
        in_walls: &mut BTreeSet<WallId>,
        offsets: &mut BTreeSet<OffsetId>,
    ) {
        let groups = self.doc.group_index();
        let open = |g: &GroupId| self.open_group == Some(*g) || self.edit_group() == Some(*g);
        // (Made only if a point is picked: it takes a pass over the drawing.)
        let mut used = None;
        let mut rings = None;
        // The curves whose shape is found.
        let mut seen: BTreeSet<EntityId> = BTreeSet::new();
        for id in self.selection.iter().copied() {
            let Some(entity) = self.doc.get(id) else {
                continue;
            };
            let hit = self.build_at(id);
            let wall = hit.map(BuildHit::wall);
            let curve = wall
                .and_then(|w| self.wall_curves(w).first().copied())
                .unwrap_or(id);
            if let Some(g) = groups.get(&curve).filter(|g| !open(g)) {
                if units.contains_key(&Unit::Group(*g)) {
                    continue;
                }
                let members = self.doc.group(*g).map(|g| &g.members);
                let members: Vec<EntityId> = members.into_iter().flatten().copied().collect();
                for m in &members {
                    if let Some(BuildHit::Opening { wall, .. }) = self.build_at(*m) {
                        in_walls.insert(wall);
                    }
                    offsets.extend(self.offset_of(*m));
                }
                units.insert(Unit::Group(*g), members);
            } else if let Some(BuildHit::Opening { wall, .. }) = hit {
                in_walls.insert(wall);
            } else if let Some(x) = self.offset_of(id) {
                offsets.insert(x);
            } else if entity.kind.is_point() {
                // A curve's own point is one of its grips, not an object.
                let used = used.get_or_insert_with(|| self.doc.referenced_points());
                if !used.contains(&id) && wall.is_none() {
                    units.insert(Unit::Shape(id), vec![id]);
                }
            } else if let Some(w) = wall {
                units
                    .entry(Unit::Wall(w))
                    .or_insert_with(|| self.wall_curves(w));
            } else if seen.insert(id) {
                // One side of a closed shape stands for the shape, as in Align.
                match rings.get_or_insert_with(|| Rings::of(self)).through(id) {
                    Some(ring) => {
                        seen.extend(&ring);
                        let first = ring.iter().min().copied().unwrap_or(id);
                        units.insert(Unit::Shape(first), ring);
                    }
                    None => {
                        units.insert(Unit::Shape(id), vec![id]);
                    }
                }
            }
        }
    }

    /// One object of the drawing's own geometry. Its box is of what shows: a wall's faces, not
    /// its centerline, and nothing on a hidden layer.
    fn object_of(
        &self,
        unit: Unit,
        members: &[EntityId],
        faces: &HashMap<WallId, Bounds>,
    ) -> Object {
        let ids = self.movable_ids(members).ids;
        let walls: BTreeSet<WallId> = match unit {
            Unit::Wall(w) => [w].into(),
            Unit::Group(_) => ids.iter().filter_map(|id| self.wall_of(*id)).collect(),
            Unit::Shape(_) => BTreeSet::new(),
        };
        let shown = members.iter().filter(|id| {
            self.doc.is_visible(**id) && self.wall_of(**id).is_none_or(|w| !walls.contains(&w))
        });
        let mut bounds = shown
            .filter_map(|id| self.doc.shape(*id))
            .fold(Bounds::EMPTY, |b, s| b.union(s.bounds()));
        for w in &walls {
            bounds = bounds.union(faces.get(w).copied().unwrap_or(Bounds::EMPTY));
        }
        if bounds.is_empty() {
            let shapes = members.iter().filter_map(|id| self.doc.shape(*id));
            bounds = shapes.fold(Bounds::EMPTY, |b, s| b.union(s.bounds()));
        }
        Object {
            points: self.doc.defining_points(ids.iter().copied()),
            ids,
            walls,
            bounds,
            ..Object::default()
        }
    }

    /// The box of each wall's faces and ends (a door's swing is no part of it).
    fn wall_boxes(&self) -> HashMap<WallId, Bounds> {
        let mut out: HashMap<WallId, Bounds> = HashMap::new();
        if !self.doc.has_walls() || self.selection.is_empty() {
            return out;
        }
        for id in self.wall_owners().generated_set() {
            if let Some(BuildHit::Wall { wall, .. }) = self.build_at(id)
                && let Some(shape) = self.doc.shape(id)
            {
                let b = out.entry(wall).or_insert(Bounds::EMPTY);
                *b = b.union(shape.bounds());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;
