//! Quick alignment (docs/quick-align-design.md): put an edge of one thing flush with, or
//! parallel to, an edge of another, once. The move is worked out, then made the way a drag and a
//! turn are; nothing is left tying the two together. The reference never moves, and a target
//! that can't get all the way there doesn't move at all.

use std::collections::{BTreeSet, HashMap, VecDeque};

use drift_core::{
    AnnotationRef, Bounds, Constraint, ConstraintId, DVec2, DimNote, EntityId, EntityKind,
    Instance, InstanceId, LabelSpot, Layer, Shape, Shown, StyleOverride, ViewId, WallId,
};
use drift_solver::Param;

use crate::arrays::ArrayMotion;
use crate::build::BuildHit;
use crate::editor::{Editor, is_quarter_turn};

pub mod once;

/// What an edge belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The drawing: a line, or what a wall, an opening or an offset makes.
    Entity(EntityId),
    /// A block copy.
    Copy(InstanceId),
    /// An underlay: it can only be a reference.
    Underlay,
}

/// A straight edge under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub a: DVec2,
    pub b: DVec2,
    pub of: Source,
}

impl Edge {
    fn middle(&self) -> DVec2 {
        (self.a + self.b) * 0.5
    }

    fn direction(&self) -> DVec2 {
        (self.b - self.a).normalize_or_zero()
    }
}

/// How to line the target up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    /// Only parallel: it turns where it is. Else flush, on the reference's line.
    pub parallel: bool,
    /// Only the side clicked moves, stretching its shape. Else the whole shape.
    pub side: bool,
    /// To the other side of the line than it would go to.
    pub flip: bool,
}

/// Why a target can't be aligned, and the relations that hold it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub why: String,
    pub held_by: Vec<ConstraintId>,
}

impl From<&str> for Refusal {
    fn from(why: &str) -> Self {
        Self {
            why: why.to_owned(),
            held_by: Vec::new(),
        }
    }
}

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aligned {
    Moved,
    /// It was in line already: nothing changed.
    Already,
}

/// What would move, and where to: every place `x` of it goes to
/// `to + turned(x - from, degrees)`.
#[derive(Clone, Debug)]
pub struct Plan {
    /// What to call the thing: "Table", "Wall", "Line".
    pub name: String,
    ids: Vec<EntityId>,
    points: BTreeSet<EntityId>,
    instances: Vec<(InstanceId, Instance)>,
    wall: Option<WallId>,
    from: DVec2,
    to: DVec2,
    pub degrees: f64,
}

impl Plan {
    fn lands(&self, x: DVec2) -> DVec2 {
        let rotor = drift_core::blocks::exact_rotor(self.degrees);
        self.to + rotor.rotate(x - self.from)
    }

    /// Whether it is there already.
    pub fn is_still(&self) -> bool {
        self.degrees == 0.0 && self.to == self.from
    }

    /// What moves, drawn where it would go (what it pulls along isn't).
    pub fn ghost(&self, ed: &Editor) -> Vec<Shape> {
        let shapes = drawn(ed, &self.ids, &self.instances, self.wall);
        let placed = Instance {
            angle: self.degrees,
            ..Instance::new(drift_core::BlockId(0), self.lands(DVec2::ZERO))
        };
        shapes.into_iter().map(|s| placed.apply_shape(&s)).collect()
    }
}

/// The curves drawn for `ids` and `instances`, and by `wall` in place of its centreline.
fn drawn(
    ed: &Editor,
    ids: &[EntityId],
    instances: &[(InstanceId, Instance)],
    wall: Option<WallId>,
) -> Vec<Shape> {
    let mut shapes: Vec<Shape> = match wall {
        Some(w) => {
            let owners = ed.wall_owners();
            let made = owners.generated_set().into_iter();
            made.filter(|id| owners.wall(*id) == Some(w))
                .filter_map(|id| ed.doc.shape(id))
                .collect()
        }
        None => ids.iter().filter_map(|id| ed.doc.shape(*id)).collect(),
    };
    for (id, _) in instances {
        shapes.extend(ed.doc.instance_shown(*id).into_iter().map(|i| i.shape));
    }
    shapes.retain(|s| !matches!(s, Shape::Point(_)));
    shapes
}

/// The thing an edge is part of.
struct Thing {
    name: String,
    ids: Vec<EntityId>,
    instances: Vec<(InstanceId, Instance)>,
    wall: Option<WallId>,
    /// The middle of its body, if it has one: a lone line hasn't.
    body: Option<DVec2>,
    /// It may turn, or why not.
    turns: Result<(), &'static str>,
}

fn unlocked(layer: &Layer) -> Result<(), Refusal> {
    if layer.locked {
        return Err(Refusal {
            why: format!("The layer {} is locked", layer.name),
            held_by: Vec::new(),
        });
    }
    Ok(())
}

/// How close two places are to count as one, where a move and a turn put them.
fn landed(a: DVec2, b: DVec2) -> bool {
    a.distance(b) <= 1e3 * drift_core::tolerance::same(b.abs().max_element())
}

/// Whether a body about `body` is still on its side of the line through `on` along `u` once
/// its edge, whose middle is `m`, is turned by `rotor` and put on the line.
fn sides_kept(u: DVec2, on: DVec2, m: DVec2, body: DVec2, rotor: DVec2) -> bool {
    let side = |v: DVec2| {
        let s = u.perp_dot(v);
        let none = 1e-6 * (1.0 + (body - m).length());
        if s.abs() <= none { 0.0 } else { s.signum() }
    };
    let (now, then) = (side(body - on), side(rotor.rotate(body - m)));
    now == 0.0 || then == 0.0 || now == then
}

impl Editor {
    /// The straight edges within `tolerance` of `p`, the nearest first: the drawing's before a
    /// block copy's, and a copy's before an underlay's, where they lie on each other.
    pub fn edges_at(&self, p: DVec2, tolerance: f64) -> Vec<Edge> {
        let scope = self.snap_scope();
        let hidden = self.hidden_centrelines();
        let mut found: Vec<(f64, u8, Edge)> = Vec::new();
        let mut offer = |shape: &Shape, rank: u8, of: Source| {
            if let Shape::Line { a, b } = *shape
                && a != b
            {
                let d = drift_geom::distance(shape, p);
                if d <= tolerance {
                    found.push((d, rank, Edge { a, b, of }));
                }
            }
        };
        for (id, shape, _) in self.index.near(p, tolerance) {
            if !hidden.contains(&id)
                && scope.as_ref().is_none_or(|s| s.contains(&id))
                && !matches!(shape, Shape::Point(_))
                && self.snappable(id)
            {
                offer(shape, 0, Source::Entity(id));
            }
        }
        let here = Bounds::from_center_half_size(p, DVec2::splat(tolerance));
        if scope.is_none() {
            for (id, copy) in self.doc.instances() {
                if self.instance_visible(copy)
                    && self.instance_snappable(copy)
                    && self.instance_bounds(id).intersects(&here)
                {
                    for item in self.doc.instance_shown(id) {
                        offer(&item.shape, 1, Source::Copy(id));
                    }
                }
            }
        }
        for shape in self.underlay_shapes_near(here) {
            offer(&shape, 2, Source::Underlay);
        }
        // (The same but for rounding is a tie.)
        let step = tolerance * 1e-6;
        found.sort_by(|x, y| {
            let off = |f: &(f64, u8, Edge)| (f.0 / step).round();
            off(x).total_cmp(&off(y)).then(x.1.cmp(&y.1))
        });
        found.into_iter().map(|(_, _, e)| e).collect()
    }

    /// `edge` where it is now, after edits and undo: none if it is gone.
    pub fn edge_now(&self, edge: &Edge) -> Option<Edge> {
        match edge.of {
            Source::Entity(id) => match self.index.shape(id)? {
                Shape::Line { a, b } if a != b => Some(Edge {
                    a: *a,
                    b: *b,
                    of: edge.of,
                }),
                _ => None,
            },
            Source::Copy(id) => self
                .doc
                .instance_shown(id)
                .iter()
                .any(|i| matches!(i.shape, Shape::Line { a, b } if landed(a, edge.a) && landed(b, edge.b)))
                .then_some(*edge),
            Source::Underlay => Some(*edge),
        }
    }

    /// Whether `edge` is part of what would move with `target`, or of the same thing: it can't
    /// be lined up with itself.
    pub fn same_thing(&self, edge: &Edge, target: &Edge) -> bool {
        match (edge.of, target.of) {
            (Source::Copy(a), Source::Copy(b)) => a == b,
            (Source::Entity(a), Source::Entity(_)) => {
                self.thing_of(target, false).is_ok_and(|t| t.holds(self, a))
            }
            _ => false,
        }
    }

    /// The whole thing an edge is part of (`side`: only that side of a shape), as drawn; the
    /// edge alone where it is part of nothing that could move.
    pub fn whole_of(&self, edge: &Edge, side: bool) -> Vec<Shape> {
        self.thing_of(edge, side).map_or_else(
            |_| {
                vec![Shape::Line {
                    a: edge.a,
                    b: edge.b,
                }]
            },
            |t| drawn(self, &t.ids, &t.instances, t.wall),
        )
    }

    /// What moves when the edge is clicked (`side`: only that side of a shape).
    fn thing_of(&self, edge: &Edge, side: bool) -> Result<Thing, Refusal> {
        let id = match edge.of {
            Source::Entity(id) => id,
            Source::Underlay => return Err("An underlay stays where it is".into()),
            Source::Copy(id) => {
                let copy = *self
                    .doc
                    .instance(id)
                    .ok_or_else(|| Refusal::from("That copy is gone"))?;
                self.doc.layer(copy.layer).map_or(Ok(()), unlocked)?;
                let name = self.doc.block(copy.block).map(|b| b.name.clone());
                return Ok(Thing {
                    name: name.unwrap_or_else(|| "Block".into()),
                    ids: Vec::new(),
                    instances: vec![(id, copy)],
                    wall: None,
                    body: Some(self.instance_bounds(id).center()),
                    turns: Ok(()),
                });
            }
        };
        if let Some(thing) = self.owned_thing(id, side)? {
            return Ok(thing);
        }
        let (chain, closed) = self.chain(id);
        if closed && chain.len() > 1 {
            let ids: Vec<EntityId> = chain.into_iter().map(|(id, _)| id).collect();
            return Ok(Thing {
                name: if side { "Side" } else { "Shape" }.into(),
                body: Some(self.box_round(&ids).center()),
                turns: if side {
                    Err("Not parallel: use Whole")
                } else {
                    Ok(())
                },
                ids: if side { vec![id] } else { ids },
                instances: Vec::new(),
                wall: None,
            });
        }
        Ok(Thing {
            name: "Line".into(),
            ids: vec![id],
            instances: Vec::new(),
            wall: None,
            body: None,
            turns: Ok(()),
        })
    }

    /// The bounds of `ids` as they are.
    fn box_round(&self, ids: &[EntityId]) -> Bounds {
        let shapes = ids.iter().filter_map(|id| self.doc.shape(*id));
        shapes.fold(Bounds::EMPTY, |b, s| b.union(s.bounds()))
    }

    /// The thing `id` is part of where that isn't its shape's to say: its group or its wall
    /// (`side`: only that segment of it). None for a plain curve. Refused where it can't move.
    fn owned_thing(&self, id: EntityId, side: bool) -> Result<Option<Thing>, Refusal> {
        if self.array_of(id).is_some() {
            return Err(crate::arrays::FOLLOWS.into());
        }
        if self.offset_of(id).is_some() {
            return Err("An offset's curves follow its source: align the source".into());
        }
        let hit = self.build_at(id);
        if let Some(BuildHit::Opening { .. }) = hit {
            return Err("A door or window slides along its wall: align the wall".into());
        }
        let wall = hit.map(BuildHit::wall);
        // A wall goes by its centreline.
        let curve = match hit {
            Some(BuildHit::Wall { wall, seg, .. }) => self
                .seg_curve(wall, seg)
                .ok_or_else(|| Refusal::from("That wall has no centreline"))?,
            _ => id,
        };
        unlocked(self.doc.layer_of(curve))?;
        let group = self
            .doc
            .group_of(curve)
            .filter(|g| self.open_group != Some(*g) && self.edit_group() != Some(*g));
        if let Some(g) = group.and_then(|g| self.doc.group(g)) {
            let members: Vec<EntityId> = g.members.iter().copied().collect();
            for id in &members {
                unlocked(self.doc.layer_of(*id))?;
            }
            let ids = self.movable_ids(&members).ids;
            let walls: BTreeSet<WallId> = ids
                .iter()
                .filter_map(|id| self.build_at(*id).map(BuildHit::wall))
                .collect();
            return Ok(Some(Thing {
                name: g.name.clone(),
                body: Some(self.box_round(&members).center()),
                turns: self.walls_turn(&walls, &ids),
                ids,
                instances: Vec::new(),
                wall: None,
            }));
        }
        if let Some(wall) = wall {
            let ids = if side {
                vec![curve]
            } else {
                self.wall_curves(wall)
            };
            return Ok(Some(Thing {
                name: "Wall".into(),
                body: Some(self.box_round(&ids).center()),
                turns: if side {
                    Err("Not parallel: use Whole")
                } else {
                    self.walls_turn(&[wall].into(), &ids)
                },
                ids,
                instances: Vec::new(),
                wall: (!side).then_some(wall),
            }));
        }
        Ok(None)
    }

    /// Whether `walls`, going with `ids`, can turn: not while another wall joins them, or an
    /// end stops against something that stays.
    fn walls_turn(&self, walls: &BTreeSet<WallId>, ids: &[EntityId]) -> Result<(), &'static str> {
        const JOINED: &str = "Other walls join it: turn it with Rotate";
        for w in walls {
            let Some(wall) = self.doc.wall(*w) else {
                continue;
            };
            let free = wall
                .ends
                .iter()
                .all(|e| e.tee.is_none_or(|(on, _)| walls.contains(&on)));
            if !free {
                return Err(JOINED);
            }
        }
        let onto = self.doc.walls().any(|(id, w)| {
            !walls.contains(&id)
                && w.ends
                    .iter()
                    .any(|e| e.tee.is_some_and(|(on, _)| walls.contains(&on)))
        });
        let shared = !walls.is_empty()
            && self
                .doc
                .defining_points(ids.iter().copied())
                .iter()
                .any(|p| {
                    self.doc.users_of(*p).any(|c| {
                        !ids.contains(&c)
                            && self.build_at(c).is_some_and(|h| !walls.contains(&h.wall()))
                    })
                });
        if onto || shared { Err(JOINED) } else { Ok(()) }
    }

    /// What lining `target` up with `reference` would move, and where.
    pub fn plan_align(&self, reference: &Edge, target: &Edge, ask: Ask) -> Result<Plan, Refusal> {
        let thing = self.thing_of(target, ask.side)?;
        if let Source::Entity(id) = reference.of
            && thing.holds(self, id)
        {
            return Err("That is part of what stays".into());
        }
        let (u, e, m) = (reference.direction(), target.direction(), target.middle());
        // The turn that puts it along the line, the short way; the other is half round from it.
        let short = {
            let along = if e.dot(u) < 0.0 { -u } else { u };
            let off = e.perp_dot(along).abs() * target.a.distance(target.b);
            if off <= drift_core::tolerance::same(m.abs().max_element()) {
                0.0
            } else {
                e.perp_dot(along).atan2(e.dot(along)).to_degrees()
            }
        };
        let far = if short > 0.0 {
            short - 180.0
        } else {
            short + 180.0
        };
        let foot = reference.a + u * (m - reference.a).dot(u);
        // Its body keeps to its side of the line.
        let mut degrees = short;
        if !ask.parallel
            && let Some(body) = thing.body
        {
            let rotor = drift_core::blocks::exact_rotor(short);
            if !sides_kept(u, reference.a, m, body, rotor) {
                degrees = far;
            }
        }
        if ask.flip {
            degrees = if degrees == short { far } else { short };
        }
        if degrees != 0.0 {
            thing.turns.map_err(Refusal::from)?;
        }
        let from = if ask.parallel {
            thing.body.unwrap_or(m)
        } else {
            m
        };
        let to = if ask.parallel || landed(foot, m) && degrees == 0.0 {
            from
        } else {
            foot
        };
        Ok(Plan {
            points: self.doc.defining_points(thing.ids.iter().copied()),
            name: thing.name,
            ids: thing.ids,
            instances: thing.instances,
            wall: thing.wall,
            from,
            to,
            degrees,
        })
    }

    /// Line `target` up with `reference`, once, as one undo step. Nothing is left relating the
    /// two. Refused, with nothing changed, where the target's relations won't let it get there
    /// or only by moving the reference.
    pub fn align(&mut self, reference: &Edge, target: &Edge, ask: Ask) -> Result<Aligned, Refusal> {
        self.align_all(reference, &[*target], ask)
    }

    /// [`align`](Self::align) each of `targets`, all in one undo step: if one is refused, none
    /// moves.
    pub fn align_all(
        &mut self,
        reference: &Edge,
        targets: &[Edge],
        ask: Ask,
    ) -> Result<Aligned, Refusal> {
        let stays = self.anchors(reference);
        let mut done = Aligned::Already;
        self.doc.begin();
        for target in targets {
            // (One before may have pulled it along.)
            let now = match target.of {
                Source::Entity(id) => match self.doc.shape(id) {
                    Some(Shape::Line { a, b }) => Edge { a, b, ..*target },
                    _ => *target,
                },
                _ => *target,
            };
            match self.align_one(reference, &now, ask, &stays) {
                Ok(Aligned::Moved) => done = Aligned::Moved,
                Ok(Aligned::Already) => {}
                Err(refused) => {
                    self.doc.rollback();
                    self.sync();
                    return Err(refused);
                }
            }
        }
        if done == Aligned::Already {
            self.doc.rollback();
        } else if !self.commit("Align") {
            self.out.notice = None;
            return Err(self.held(Vec::new()));
        }
        Ok(done)
    }

    /// Line one up in the open transaction: `stays` must be where they are after it.
    fn align_one(
        &mut self,
        reference: &Edge,
        target: &Edge,
        ask: Ask,
        stays: &[(EntityId, DVec2)],
    ) -> Result<Aligned, Refusal> {
        let plan = self.plan_align(reference, target, ask)?;
        if plan.is_still() {
            return Ok(Aligned::Already);
        }
        // A turn takes a fixed point's Fix along with it, which a drag doesn't: here it holds.
        if plan.degrees != 0.0 {
            let held = self.fixes_on(&plan.points);
            if !held.is_empty() {
                return Err(self.held(held));
            }
        }
        let was: Vec<(EntityId, DVec2)> = plan
            .points
            .iter()
            .filter_map(|p| Some((*p, self.doc.point(*p).ok()?)))
            .collect();
        let held = self.relations_out_of(&plan);
        let turned = self.make_move(&plan);
        let there = |(p, at): &(EntityId, DVec2)| {
            self.doc
                .point(*p)
                .is_ok_and(|now| landed(now, plan.lands(*at)))
        };
        if !turned || !was.iter().all(there) {
            return Err(self.held(held));
        }
        if stays
            .iter()
            .any(|(p, at)| self.doc.point(*p).ok() != Some(*at))
        {
            return Err(Refusal {
                why: "Can't align: the reference would move".into(),
                held_by: held,
            });
        }
        Ok(Aligned::Moved)
    }

    /// What is picked, to line up: the line picked last, which stays, and an edge of each other
    /// thing picked. Of a thing with several edges picked, the one nearest to lying along the
    /// line already. None where the last pick is no plain line, or nothing else is picked.
    pub fn picked_to_align(&self) -> Option<(Edge, Vec<Edge>)> {
        // (More than anyone lines up at once: a pick of thousands isn't gone through.)
        const MOST: usize = 500;
        let last = self.active()?;
        if self.selection.len() > MOST || self.build_at(last).is_some() {
            return None;
        }
        let edge = |id: EntityId| match self.doc.shape(id)? {
            Shape::Line { a, b } if a != b => Some(Edge {
                a,
                b,
                of: Source::Entity(id),
            }),
            _ => None,
        };
        let reference = edge(last)?;
        let u = reference.direction();
        // How far from lying along the line: its turn first, then how far off it is.
        let off = |e: &Edge| {
            (
                (e.direction().perp_dot(u).abs() * 1e6).round(),
                u.perp_dot(e.middle() - reference.a).abs(),
            )
        };
        let mut things: Vec<(Thing, Edge)> = Vec::new();
        for id in self.selection.iter().copied().filter(|id| *id != last) {
            let Some(e) = edge(id) else { continue };
            if let Some((_, best)) = things.iter_mut().find(|(t, _)| t.holds(self, id)) {
                let (a, b) = (off(&e), off(best));
                if a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).is_lt() {
                    *best = e;
                }
            } else if let Ok(thing) = self.thing_of(&e, false)
                && !thing.holds(self, last)
            {
                things.push((thing, e));
            }
        }
        let targets: Vec<Edge> = things.into_iter().map(|(_, e)| e).collect();
        (!targets.is_empty()).then_some((reference, targets))
    }

    /// Make `plan`'s move in the open transaction: along as a drag, then round as Rotate
    /// turns. False if the turn's solve failed.
    fn make_move(&mut self, plan: &Plan) -> bool {
        let shift = plan.to - plan.from;
        let dragged: Vec<Param> = plan.points.iter().copied().flat_map(Param::point).collect();
        let going = |ed: &Self, instances: &[(InstanceId, Instance)]| {
            let (curves, blocks) = (BTreeSet::new(), BTreeSet::new());
            ed.arrays_moving_with(&plan.ids, instances, &curves, &blocks, true)
        };
        let arrays = going(self, &plan.instances);
        if shift != DVec2::ZERO {
            self.drag(&plan.ids, shift, &dragged);
        }
        let shifted: Vec<(InstanceId, Instance)> = plan
            .instances
            .iter()
            .map(|(id, i)| {
                (
                    *id,
                    Instance {
                        at: i.at + shift,
                        ..*i
                    },
                )
            })
            .collect();
        self.move_instances(&plan.instances, shift);
        self.place_arrays(&arrays, ArrayMotion::Move(shift));
        // (As they are now, for the turn.)
        let arrays = going(self, &shifted);
        let (pivot, degrees) = (plan.to, plan.degrees);
        self.rotate_instances(&shifted, pivot, degrees);
        if degrees == 0.0 || plan.ids.is_empty() {
            self.follow_arrays_live();
            return true;
        }
        let mut dims = self.level_dimensions(&plan.ids, &plan.points);
        let last = self.doc.constraints().map(|(id, _)| id).max();
        let (ok, removed) = self.rotate_geometry(&plan.ids, &plan.points, plan.to, plan.degrees);
        self.place_arrays(&arrays, ArrayMotion::Turn { pivot, degrees });
        if ok && is_quarter_turn(plan.degrees) {
            self.restore_after_rotation(&removed, plan.degrees);
            self.say_again(&mut dims, last, plan.degrees);
        } else if ok {
            self.stay_square(&removed, dims, plan.degrees);
        }
        ok
    }

    /// Something turned by `degrees`, no quarter turn, had the relations `removed` taken off,
    /// and `dims` said what its level and plumb dimensions did: see
    /// [`hold_square`](Self::hold_square). Says what came of them.
    fn stay_square(&mut self, removed: &[Constraint], mut dims: LevelDims, degrees: f64) {
        if removed.is_empty() {
            return;
        }
        let measuring = |dims: &LevelDims| dims.values().flatten().filter(|d| d.driven).count();
        let measured = measuring(&dims);
        let lost = self.hold_square(removed, &mut dims, degrees);
        // (A dimension that only measures held nothing: nothing to say of it.)
        if removed.len() == measured - measuring(&dims) {
            return;
        }
        self.out.inform(match lost {
            0 => "Turned: its level and plumb relations now hold it square".to_owned(),
            1 => "Turned: one level or plumb relation no longer applied".to_owned(),
            n => format!("Turned: {n} level or plumb relations no longer applied"),
        });
    }

    /// The points that must not move with `edge` as the reference, and where they are.
    fn anchors(&self, edge: &Edge) -> Vec<(EntityId, DVec2)> {
        let Source::Entity(id) = edge.of else {
            return Vec::new();
        };
        let curves = match self.build_at(id) {
            Some(hit) => self.wall_curves(hit.wall()),
            None => vec![id],
        };
        let points = self.doc.defining_points(curves).into_iter();
        points
            .filter_map(|p| Some((p, self.doc.point(p).ok()?)))
            .collect()
    }

    fn fixes_on(&self, points: &BTreeSet<EntityId>) -> Vec<ConstraintId> {
        let on = points.iter().flat_map(|p| self.doc.constraints_on(*p));
        on.filter(|id| {
            self.doc
                .constraint(*id)
                .is_some_and(Constraint::is_point_fix)
        })
        .collect()
    }

    /// The relations that could hold what `plan` moves: pins, and those reaching out of it.
    fn relations_out_of(&self, plan: &Plan) -> Vec<ConstraintId> {
        let inside = |e: EntityId| plan.points.contains(&e) || plan.ids.contains(&e);
        let on = plan.points.iter().chain(&plan.ids);
        let ids: BTreeSet<ConstraintId> = on.flat_map(|e| self.doc.constraints_on(*e)).collect();
        ids.into_iter()
            .filter(|id| {
                self.doc
                    .constraint(*id)
                    .is_some_and(|c| c.is_point_fix() || !c.entities().all(inside))
            })
            .collect()
    }

    fn held(&self, held_by: Vec<ConstraintId>) -> Refusal {
        Refusal {
            why: format!("Can't align: held by {}", self.holder(&held_by)),
            held_by,
        }
    }

    /// What to call the relations that hold something.
    fn holder(&self, held_by: &[ConstraintId]) -> &'static str {
        let names: BTreeSet<&'static str> = held_by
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
        match names.iter().next() {
            Some(name) if names.len() == 1 => name,
            Some(_) if names.contains("Fix") => "Fix",
            _ => "its relations",
        }
    }

    /// What the level and plumb dimensions within a turn say besides their size, which the turn
    /// takes off with them. In id order where several measure the same.
    fn level_dimensions(&self, ids: &[EntityId], points: &BTreeSet<EntityId>) -> LevelDims {
        let mut dims = LevelDims::new();
        for (id, c) in self.doc.constraints() {
            if let Some(key) = dimension_key(c)
                && c.entities()
                    .all(|e| points.contains(&e) || ids.contains(&e))
            {
                dims.entry(key).or_default().push_back(self.says(id));
            }
        }
        dims
    }

    /// What dimension `id` says besides its size.
    fn says(&self, id: ConstraintId) -> Says {
        let mark = AnnotationRef::Dimension(id);
        Says {
            driven: self.doc.is_driven(id),
            expression: self.doc.expression(id).map(str::to_owned),
            note: self.doc.dim_note(id).cloned(),
            label: self.doc.placement(id),
            starts: self.doc.extension_starts(id),
            spot: self.doc.label_spot(id),
            shown: self.doc.shown(mark),
            style: self.doc.style_override(mark),
            views: self.doc.only_in(mark).cloned().unwrap_or_default(),
        }
    }

    /// Have dimension `id` say what one it takes the place of said, its label turned by `turn`.
    fn say(&mut self, id: ConstraintId, says: Says, turn: DVec2) {
        let mark = AnnotationRef::Dimension(id);
        let _ = self.doc.set_driven(id, says.driven);
        self.doc.set_expression(id, says.expression);
        self.doc.set_dim_note(id, says.note);
        if let Some(label) = says.label {
            let _ = self.doc.set_placement(id, turn.rotate(label));
        }
        for (end, start) in says.starts.into_iter().enumerate() {
            let _ = self.doc.set_extension_start(id, end, start);
        }
        // (From its line, along it and across: that turns with it.)
        let _ = self.doc.set_label_spot(id, says.spot);
        self.doc.set_shown(mark, says.shown);
        self.doc.set_style_override(mark, says.style);
        self.doc.set_only_in(mark, says.views);
    }

    /// After a quarter turn (or two, or three) put its level and plumb dimensions back
    /// bare, those after `last`, have them say what they did (#925).
    fn say_again(&mut self, dims: &mut LevelDims, last: Option<ConstraintId>, degrees: f64) {
        let turn = drift_core::blocks::exact_rotor(degrees);
        let swapped = turn.x == 0.0;
        let put_back: Vec<(ConstraintId, DimKey)> = self
            .doc
            .constraints()
            .filter(|(id, _)| Some(*id) > last)
            .filter_map(|(id, c)| {
                let (level, a, b) = dimension_key(c)?;
                Some((id, (level != swapped, a, b)))
            })
            .collect();
        for (id, was) in put_back {
            if let Some(says) = dims.get_mut(&was).and_then(VecDeque::pop_front) {
                self.say(id, says, turn);
            }
        }
    }

    /// A shape turned by `degrees` had the relations `removed` taken off: hold its sides
    /// square and parallel to each other instead, and its level and plumb sizes as lengths. A
    /// dimension that only measured goes on doing so. Says how many have nothing to take their
    /// place.
    fn hold_square(&mut self, removed: &[Constraint], dims: &mut LevelDims, degrees: f64) -> usize {
        let mut lost = 0;
        // Its sides, and whether each was level.
        let sides: Vec<(EntityId, bool)> = removed
            .iter()
            .filter_map(|c| match *c {
                Constraint::Horizontal { line } => Some((line, true)),
                Constraint::Vertical { line } => Some((line, false)),
                _ => None,
            })
            .collect();
        // (Those already held to each other need nothing more.)
        let mut joined = self.lines_held_in_direction(&sides);
        if let Some(&(first, level)) = sides.first() {
            for &(line, l) in &sides[1..] {
                if joined.same(first, line) {
                    continue;
                }
                let c = if l == level {
                    Constraint::Parallel { a: first, b: line }
                } else {
                    Constraint::Perpendicular { a: first, b: line }
                };
                if self.doc.add_constraint(c).is_ok() {
                    joined.join(first, line);
                } else {
                    lost += 1;
                }
            }
            // A lone level line just turns.
            if sides.len() == 1 {
                lost += 1;
            }
        }
        let (forth, back) = (
            drift_core::blocks::exact_rotor(degrees),
            drift_core::blocks::exact_rotor(-degrees),
        );
        for c in removed {
            let (a, b, value, across) = match *c {
                Constraint::HorizontalDistance { a, b, value } => (a, b, value, false),
                Constraint::VerticalDistance { a, b, value } => (a, b, value, true),
                Constraint::HorizontalPoints { .. } | Constraint::VerticalPoints { .. } => {
                    lost += 1;
                    continue;
                }
                _ => continue,
            };
            let said = dimension_key(c).and_then(|k| dims.get_mut(&k)?.pop_front());
            let Some(says) = said else {
                continue;
            };
            if says.driven {
                let now = drift_solver::measure(&self.doc, c).filter(|v| *v > 0.0);
                let c = now.map_or(*c, |v| c.with_value(v));
                if let Ok(id) = self.doc.add_constraint(c) {
                    self.say(id, says, forth);
                }
                continue;
            }
            let (Ok(pa), Ok(pb)) = (self.doc.point(a), self.doc.point(b)) else {
                continue;
            };
            let was = back.rotate(pb - pa);
            let off = if across { was.x } else { was.y };
            let same = 1e3 * drift_core::tolerance::same(pa.abs().max(pb.abs()).max_element());
            let instead = if off.abs() <= same {
                Some(Constraint::Distance {
                    a,
                    b,
                    value: value.abs(),
                })
            } else {
                // Not straight across: from the side one end is on, square to it.
                let ends = |line: EntityId| match self.doc.get(line).map(|e| e.kind) {
                    Some(EntityKind::Line { a, b }) => [a, b],
                    _ => [line, line],
                };
                sides
                    .iter()
                    .filter(|(_, level)| *level == across)
                    .find_map(|&(line, _)| {
                        let on = ends(line);
                        let point = if on.contains(&a) {
                            b
                        } else if on.contains(&b) {
                            a
                        } else {
                            return None;
                        };
                        Some(Constraint::PointLineDistance {
                            point,
                            line,
                            value: value.abs(),
                        })
                    })
            };
            match instead.and_then(|c| self.doc.add_constraint(c).ok()) {
                // (Its label turns with it.)
                Some(id) => self.say(id, says, forth),
                None => lost += 1,
            }
        }
        lost
    }

    /// Which of `sides` relations already hold in a direction to each other.
    fn lines_held_in_direction(&self, sides: &[(EntityId, bool)]) -> Joined {
        let mut joined = Joined::default();
        for &(line, _) in sides {
            for c in self.doc.constraints_on(line) {
                if let Some(
                    Constraint::Parallel { a, b }
                    | Constraint::Perpendicular { a, b }
                    | Constraint::Collinear { a, b }
                    | Constraint::Angle { a, b, .. },
                ) = self.doc.constraint(c)
                {
                    joined.join(*a, *b);
                }
            }
        }
        joined
    }
}

impl Thing {
    /// Whether `id` is part of it: one of its curves, or what its walls make.
    fn holds(&self, ed: &Editor, id: EntityId) -> bool {
        self.ids.contains(&id)
            || ed.build_at(id).is_some_and(|hit| {
                let curves = ed.wall_curves(hit.wall());
                !curves.is_empty() && curves.iter().all(|c| self.ids.contains(c))
            })
    }
}

/// What a level or plumb dimension says besides its size, which goes with it where a turn
/// makes it another.
struct Says {
    /// It only measures.
    driven: bool,
    expression: Option<String>,
    note: Option<DimNote>,
    label: Option<DVec2>,
    starts: [Option<f64>; 2],
    spot: Option<LabelSpot>,
    shown: Shown,
    style: StyleOverride,
    views: BTreeSet<ViewId>,
}

/// What a level (true) or plumb dimension measures.
type DimKey = (bool, EntityId, EntityId);

/// Those of a shape about to turn, by what they measure: one that drives and one that only
/// measures may both be on the same two points.
type LevelDims = HashMap<DimKey, VecDeque<Says>>;

/// A level or plumb dimension by what it measures.
fn dimension_key(c: &Constraint) -> Option<DimKey> {
    match *c {
        Constraint::HorizontalDistance { a, b, .. } => Some((true, a, b)),
        Constraint::VerticalDistance { a, b, .. } => Some((false, a, b)),
        _ => None,
    }
}

/// Lines joined up, however many steps apart.
#[derive(Default)]
struct Joined(HashMap<EntityId, EntityId>);

impl Joined {
    fn top(&self, mut id: EntityId) -> EntityId {
        while let Some(&up) = self.0.get(&id) {
            id = up;
        }
        id
    }

    fn same(&self, a: EntityId, b: EntityId) -> bool {
        self.top(a) == self.top(b)
    }

    fn join(&mut self, a: EntityId, b: EntityId) {
        let (a, b) = (self.top(a), self.top(b));
        if a != b {
            self.0.insert(a, b);
        }
    }
}

#[cfg(test)]
mod tests;
