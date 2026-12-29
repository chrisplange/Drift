//! Distribute (#757): space the picked objects evenly, once. The two outermost stay and the
//! rest go between them, by their centers or with equal gaps; or the first stays and the rest
//! follow it a typed gap apart. What an object is, and how it moves, is as Align has it
//! ([`crate::align`]): a block copy, a group, a closed shape, a wall or a text goes whole, no
//! relation is left, and if one can't get to its place nothing moves.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use drift_core::tolerance::same;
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
    /// Either of them as it is seen in a view that is turned: down the screen, or across it.
    Seen {
        down: bool,
        turn: drift_core::QuarterTurn,
    },
}

impl Axis {
    /// The way in the model that this one on the screen is, where what is shown there is turned.
    #[must_use]
    pub fn seen(self, turn: drift_core::QuarterTurn) -> Self {
        match self {
            _ if turn == drift_core::QuarterTurn::None => self,
            Axis::Horizontal => Axis::Seen { down: false, turn },
            Axis::Vertical => Axis::Seen { down: true, turn },
            Axis::Seen { .. } => self,
        }
    }

    /// The other one, as it is read.
    fn across(self) -> Self {
        match self {
            Axis::Horizontal => Axis::Vertical,
            Axis::Vertical => Axis::Horizontal,
            Axis::Seen { down, turn } => Axis::Seen { down: !down, turn },
        }
    }

    /// The way from the first object to the last: they are taken as read, from the left and from
    /// the top.
    fn way(self) -> DVec2 {
        match self {
            Axis::Horizontal => DVec2::X,
            Axis::Vertical => DVec2::NEG_Y,
            Axis::Seen { down: false, turn } => turn.undo(DVec2::X),
            Axis::Seen { down: true, turn } => turn.undo(DVec2::NEG_Y),
        }
    }

    /// The coordinate it goes along.
    fn slot(self) -> usize {
        usize::from(self.way().x == 0.0)
    }

    /// Whether that coordinate grows (1) or falls (-1) from the first object to the last.
    fn sign(self) -> f64 {
        self.way()[self.slot()]
    }

    /// A move this far along it, towards the last object.
    fn along(self, shift: f64) -> DVec2 {
        let mut by = DVec2::ZERO;
        by[self.slot()] = self.sign() * shift;
        by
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

/// How many times the objects are moved and measured again before giving up. (A wall's box can
/// change as its corners are made again where it went.)
const TRIES: usize = 6;

/// How many times they are put back in place when moving one pulls at another.
const PULLS: usize = 16;

/// What picks are one object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Unit {
    Group(GroupId),
    Wall(WallId),
    /// A curve or a point of its own, or a closed shape by the first of its curves.
    Shape(EntityId),
}

/// Something that moves as one.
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

/// The objects picked, and what makes fewer of them than were picked.
struct Picked {
    objects: Vec<Object>,
    /// How many there are but for the relations tying them.
    untied: usize,
    /// The relations that tie some of them into one.
    ties: Vec<ConstraintId>,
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
    1e3 * same(extent)
}

/// How far from the origin `boxes` reach.
fn extent(boxes: &[Bounds]) -> f64 {
    let corners = boxes.iter().flat_map(|b| [b.min, b.max]);
    corners.fold(0.0, |m, p| p.abs().max_element().max(m))
}

/// `shifts` with those within `near` left out. None if that is all of them.
fn beyond(near: f64, mut shifts: Vec<f64>) -> Option<Vec<f64>> {
    for shift in &mut shifts {
        if shift.abs() <= near {
            *shift = 0.0;
        }
    }
    shifts.iter().any(|s| *s != 0.0).then_some(shifts)
}

/// How far each of `boxes` goes along the axis (towards the last), so that they are spaced.
fn shifts(boxes: &[Bounds], axis: Axis, spacing: Spacing) -> Vec<f64> {
    let spans: Vec<Span> = boxes.iter().map(|b| Span::of(b, axis)).collect();
    let slack = slack(extent(boxes));
    // (Whole steps, so what is level but for rounding is a tie, in an order that holds.)
    let step = |v: f64| (v / slack).round();
    // Ties go by where they start, then as read across the axis, then as they were made.
    let across = axis.across();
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
    out
}

/// What spacing some boxes comes to.
enum Spaced {
    /// They are spaced so already.
    Already,
    /// They would pass each other, and never come out even.
    Pass,
    /// How far each goes along the axis.
    By(Vec<f64>),
}

/// How far each of `boxes` goes along `axis` to be spaced as `spacing` has it, if they can be.
fn spaced(boxes: &[Bounds], axis: Axis, spacing: Spacing) -> Spaced {
    let near = slack(extent(boxes));
    let Some(by) = beyond(near, shifts(boxes, axis, spacing)) else {
        return Spaced::Already;
    };
    // Gaps that overlap them by more than their sizes (as inside a frame picked with its
    // contents) would turn their order round, and they would never come out even.
    let placed = shifted(boxes, &by, axis);
    if beyond(near, shifts(&placed, axis, spacing)).is_some() {
        return Spaced::Pass;
    }
    Spaced::By(by)
}

/// Why `what` can't be spaced (to `verb` them) when they would pass each other.
fn passing(spacing: Spacing, verb: &str, what: &str) -> String {
    match spacing {
        Spacing::Gap(_) => format!("Can't {verb}: with that gap {what} would pass each other"),
        _ => format!(
            "Can't {verb}: with equal gaps {what} would pass each other. Space their centers \
             instead"
        ),
    }
}

/// How far each of `boxes` moves so that they are spaced along `axis`, as [`Spacing`] has it
/// (for what isn't the model's geometry: the views and notes on a sheet), by the rules
/// [`Editor::distribute`] goes by. All zero if they are spaced so already; why not, if they
/// would pass each other.
pub fn spaced_boxes(boxes: &[Bounds], axis: Axis, spacing: Spacing) -> Result<Vec<DVec2>, String> {
    match spaced(boxes, axis, spacing) {
        Spaced::Already => Ok(vec![DVec2::ZERO; boxes.len()]),
        Spaced::Pass => Err(passing(spacing, "space them", "they")),
        Spaced::By(by) => Ok(by.iter().map(|s| axis.along(*s)).collect()),
    }
}

/// Where `boxes` are after `shifts` along the axis.
fn shifted(boxes: &[Bounds], shifts: &[f64], axis: Axis) -> Vec<Bounds> {
    let moved = boxes.iter().zip(shifts).map(|(b, s)| {
        let by = axis.along(*s);
        Bounds {
            min: b.min + by,
            max: b.max + by,
        }
    });
    moved.collect()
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
        let found = || {
            [Axis::Horizontal, Axis::Vertical].iter().any(|axis| {
                self.objects_picked(*axis)
                    // (Those that can't move, or that a relation ties together, are refused
                    // when asked, with the reason.)
                    .map_or(true, |picked| picked.untied >= FEWEST)
            })
        };
        // (At least as many picks as objects.)
        if self.selection.len() + self.selected_instances.len() + self.selected_texts.len() < FEWEST
        {
            return false;
        }
        // (Sorting all of a big pick into objects took most of the frame it was picked in.)
        if self.three_stand_apart() {
            debug_assert!(found(), "three curves that share nothing are three objects");
            return true;
        }
        found()
    }

    /// Whether three of the picked curves share no point, nor any curve that leads from one to
    /// another: three objects, whatever else is picked. Only looked for where that is all that
    /// joins curves (no walls, offsets, arrays or groups, nothing hidden), and not far: false
    /// says nothing.
    pub(crate) fn three_stand_apart(&self) -> bool {
        /// Curves looked at before giving up.
        const MOST: usize = 4096;
        let doc = &self.doc;
        let plain = !(doc.has_walls() || doc.has_offsets() || doc.has_arrays())
            && doc.groups().next().is_none()
            && doc.layers().all(|(_, l)| l.visible)
            && self.index.is_current(doc);
        if !plain {
            return false;
        }
        let mut seen: HashSet<EntityId> = HashSet::new();
        let mut apart = 0;
        for &id in self.selection.iter().take(MOST) {
            let curve = doc.get(id).is_some_and(|e| !e.kind.is_point());
            if !curve || self.index.shape(id).is_none() || !seen.insert(id) {
                continue;
            }
            let mut left = vec![id];
            while let Some(c) = left.pop() {
                let points = doc.get(c).into_iter().flat_map(|e| e.kind.points());
                let on = points.flat_map(|p| self.index.users_of(p));
                left.extend(on.filter(|c| seen.insert(*c)));
                if seen.len() > MOST {
                    return false;
                }
            }
            apart += 1;
            if apart == FEWEST {
                return true;
            }
        }
        false
    }

    /// Space the picked objects evenly along `axis`, once, as one undo step. Nothing is left
    /// relating them. Refused, with nothing changed, if any of them can't get to its place.
    pub fn distribute(&mut self, axis: Axis, spacing: Spacing) -> Result<Distributed, Refusal> {
        if let Spacing::Gap(gap) = spacing
            && !gap.is_finite()
        {
            return Err("Can't distribute: that gap isn't a length".into());
        }
        let Picked {
            mut objects,
            untied,
            ties,
        } = self.objects_picked(axis)?;
        if objects.len() < FEWEST {
            if untied >= FEWEST {
                return Err(self.held_by(ties, "the relations between them"));
            }
            return Err("Pick three or more objects (those joined together count as one)".into());
        }
        let boxes: Vec<Bounds> = objects.iter().map(|o| o.bounds).collect();
        let near = slack(extent(&boxes));
        let mut by = match spaced(&boxes, axis, spacing) {
            Spaced::Already => return Ok(Distributed::Already),
            Spaced::Pass => {
                return Err(passing(spacing, "distribute", "the objects")
                    .as_str()
                    .into());
            }
            Spaced::By(by) => by,
        };
        let moving = objects.iter().zip(&by).filter(|(_, s)| **s != 0.0);
        self.unlocked(moving.map(|(o, _)| o))?;

        let joins = self.wall_joins();
        let notice = self.out.notice.clone();
        let mut gone = vec![0.0; by.len()];
        self.doc.begin();
        // Moved, then measured as they are now: a wall's ends are made again where it goes.
        let mut refused = None;
        for left in (0..TRIES).rev() {
            if let Some(missed) = self.move_objects(&objects, &by, axis) {
                refused = Some(self.holding(&objects[missed], axis));
                break;
            }
            // (As the commit does: ends that meet where they went are joined.)
            self.follow_walls_within();
            if self.join_lost(&joins) {
                refused = Some("Can't distribute: held by the walls it joins".into());
                break;
            }
            for (gone, s) in gone.iter_mut().zip(&by) {
                *gone += s;
            }
            let now = self.objects_picked(axis).map(|p| p.objects);
            let Some(now) = now.ok().filter(|now| now.len() == objects.len()) else {
                refused = Some("Can't distribute: held by its relations".into());
                break;
            };
            let boxes: Vec<Bounds> = now.iter().map(|o| o.bounds).collect();
            let off = shifts(&boxes, axis, spacing);
            objects = now;
            if left == 0
                && let Some(off) = off.iter().position(|s| s.abs() > near)
            {
                refused = Some(self.holding(&objects[off], axis));
                break;
            }
            // (As near as can be: what is let pass above would show in a big drawing.)
            match beyond(same(extent(&boxes)), off) {
                Some(off) => by = off,
                None => break,
            }
        }
        if let Some(refused) = refused {
            self.doc.rollback();
            self.out.notice = notice;
            self.sync();
            return Err(refused);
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
            && let Some((k, _)) = boxes
                .iter()
                .enumerate()
                .find(|(k, b)| !objects[*k].ids.is_empty() && b.contains(&Bounds::from_point(seed)))
        {
            self.selected_region = Some(seed + axis.along(gone[k]));
        }
        Ok(Distributed::Moved)
    }

    /// Move the objects by `shifts` along the axis in the open transaction, as a nudge moves
    /// what is picked. The first that isn't in its place after, if any.
    fn move_objects(&mut self, objects: &[Object], shifts: &[f64], axis: Axis) -> Option<usize> {
        let arrays: Vec<_> = objects
            .iter()
            .map(|o| {
                let picked = (&self.selection, &self.selected_instances);
                self.arrays_moving_with(&o.ids, &o.instances, picked.0, picked.1, true)
            })
            .collect();
        let missed = self.pull_objects(objects, shifts, axis);
        for (arrays, shift) in arrays.iter().zip(shifts) {
            self.place_arrays(arrays, crate::arrays::ArrayMotion::Move(axis.along(*shift)));
        }
        missed
    }

    /// [`move_objects`](Self::move_objects), but for the arrays that go whole with them.
    fn pull_objects(&mut self, objects: &[Object], shifts: &[f64], axis: Axis) -> Option<usize> {
        let shifts = shifts.iter().map(|s| axis.along(*s));
        // Where every point of them is to be: the ones that stay too.
        let places: Vec<Vec<(EntityId, DVec2)>> = objects
            .iter()
            .zip(shifts.clone())
            .map(|(o, shift)| {
                let at = |p: &EntityId| Some((*p, self.doc.point(*p).ok()? + shift));
                o.points.iter().filter_map(at).collect()
            })
            .collect();
        for (object, shift) in objects.iter().zip(shifts) {
            if shift == DVec2::ZERO {
                continue;
            }
            self.move_instances(&object.instances, shift);
            for (id, text) in &object.texts {
                let mut moved = text.clone();
                moved.at += shift;
                self.doc.set_text(*id, moved);
            }
        }
        // Each goes by what is left to its place when its turn comes: a relation may have
        // taken it some of the way with another, or pulled it off again. (Given up once a
        // round doesn't at least halve what is left: something holds one of them.)
        let mut before = f64::INFINITY;
        for _ in 0..PULLS {
            let mut most: f64 = 0.0;
            for (object, places) in objects.iter().zip(&places) {
                let Some(left) = self.left_to(places, same) else {
                    continue;
                };
                most = most.max(left.length());
                let points = object.points.iter().copied();
                let dragged: Vec<Param> = points.flat_map(Param::point).collect();
                self.drag_to(&object.ids, left, &dragged);
            }
            if most == 0.0 {
                return None;
            }
            if most > before * 0.5 {
                break;
            }
            before = most;
        }
        places
            .iter()
            .position(|at| self.left_to(at, slack).is_some())
    }

    /// How far the point furthest from its place has to go. None if all are there, `within`
    /// what that is for how far out the place is.
    fn left_to(&self, places: &[(EntityId, DVec2)], within: fn(f64) -> f64) -> Option<DVec2> {
        let left = places.iter().filter_map(|(p, to)| {
            let left = *to - self.doc.point(*p).ok()?;
            (left.length() > within(to.abs().max_element())).then_some(left)
        });
        left.max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
    }

    /// The wall ends that meet another wall, as (wall, which end).
    fn wall_joins(&self) -> Vec<(WallId, usize)> {
        let mut out = Vec::new();
        for (id, wall) in self.doc.walls() {
            for (k, end) in wall.ends.iter().enumerate() {
                if end.tee.is_some() {
                    out.push((id, k));
                }
            }
        }
        out
    }

    /// Whether the move pulled one of `joins` off the wall it met.
    fn join_lost(&self, joins: &[(WallId, usize)]) -> bool {
        joins.iter().any(|(id, k)| {
            let end = self.doc.wall(*id).and_then(|w| w.ends.get(*k));
            end.is_none_or(|e| e.tee.is_none())
        })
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
                    // (Equal distances tie no two of them together, but can still hold one.)
                    && (self.ties(c, axis) || matches!(c, Constraint::EqualDistance { .. }))
            })
            .map(|(id, _)| id)
            .collect();
        if held_by.is_empty() && !object.walls.is_empty() {
            return "Can't distribute: held by the walls it joins".into();
        }
        self.held_by(held_by, "its relations")
    }

    /// Refused for `held_by`: by name if they are of one kind, else as `relations` calls them.
    fn held_by(&self, held_by: Vec<ConstraintId>, relations: &str) -> Refusal {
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
            _ => relations,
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
            | Constraint::PointAngle { .. }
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
        a != b && off <= same(a.abs().max(b.abs()).max_element())
    }

    /// The objects picked: block copies, texts, groups, walls, closed shapes and curves. Those
    /// that share a point, or that a relation keeps from sliding apart along the axis, are one.
    fn objects_picked(&self, axis: Axis) -> Result<Picked, Refusal> {
        let mut units: BTreeMap<Unit, Vec<EntityId>> = BTreeMap::new();
        let mut in_walls: BTreeSet<WallId> = BTreeSet::new();
        let mut offsets: BTreeSet<OffsetId> = BTreeSet::new();
        self.gather_units(&mut units, &mut in_walls, &mut offsets);

        let faces = self.wall_boxes();
        let mut objects: Vec<Object> = units
            .into_iter()
            .map(|(unit, members)| self.object_of(unit, &members, &faces))
            .collect();
        let own = self.picked_instances().into_iter();
        let own = own.filter(|(id, _)| self.array_of_copy(*id).is_none());
        let copies = own.map(|copy| Object {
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

        // What relations tie together.
        let untied = (0..objects.len()).filter(|i| joined.top(*i) == *i).count();
        let apart: Vec<usize> = (0..objects.len()).map(|i| joined.top(i)).collect();
        let mut ties = Vec::new();
        for (id, c) in self.doc.constraints() {
            let mut on = c.entities().filter_map(of);
            let Some(first) = on.next() else { continue };
            let rest: Vec<usize> = on.filter(|i| apart[*i] != apart[first]).collect();
            if !rest.is_empty() && !self.doc.is_driven(id) && self.ties(c, axis) {
                ties.push(id);
                rest.into_iter().for_each(|i| joined.join(first, i));
            }
        }

        let mut out: BTreeMap<usize, Object> = BTreeMap::new();
        for (i, o) in objects.into_iter().enumerate() {
            out.entry(joined.top(i)).or_default().take(o);
        }
        Ok(Picked {
            objects: out.into_values().collect(),
            untied,
            ties,
        })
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
            } else if self.array_of(id).is_some() {
                // (It follows its source: that is the object.)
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
