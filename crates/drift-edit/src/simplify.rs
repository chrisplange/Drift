//! Simplify (#918): faulty geometry made what it was meant to be, as one undo step. Curves
//! with no length and curves drawn twice go; lines along each other and arcs of one circle
//! become one; runs of segments round a circle become an arc or a circle; ends that miss
//! each other by a hair meet. What to change is worked out by
//! [`drift_geom::simplify::plan`]; this gives it the drawing's curves and carries it out.
//!
//! Curves become one only where nothing tells them apart: the same layer, look, line kind,
//! stacking, group and path. A curve something else depends on is left exactly as it is (a
//! relation or dimension on it or on a point of it, a note pointing at it, a wall, an array
//! or offset and what those made, a link's source, a curve shown only for some values), and
//! so is one on a locked or hidden layer. Those are still seen: an end is brought to one of
//! theirs, and a run of segments stops at one.

use std::collections::{BTreeSet, HashMap, HashSet};

use drift_core::{
    Appearance, DVec2, EntityId, EntityKind, GroupId, LayerId, Path, PathId, Shape, tolerance,
};
use drift_geom::simplify::{Becomes, Curve, Options, Plan, plan};

use crate::editor::Editor;

/// What a Simplify did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Simplified {
    /// The changes made (see [`Editor::simplify`]).
    pub plan: Plan,
    /// Every curve that changed, as it was: the ones that went, the ones that became
    /// something else, and the ones an end of which was moved. To show over the drawing as
    /// it is now, so that whatever differs can be seen.
    pub before: Vec<Shape>,
}

/// What tells curves apart for Simplify: curves that differ in any of it stay two.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Class {
    layer: LayerId,
    style: u8,
    look: Appearance,
    order: Option<i32>,
    group: Option<GroupId>,
    path: Option<PathId>,
}

impl Editor {
    /// The curves Simplify works on: those of `only` (all, if none is given) that it may
    /// change, and the rest held (see the module). In a block or group open for editing,
    /// only what is part of it. With them, the points that stay as they are whatever ends
    /// at them: every point a held curve is on (its centre too).
    pub fn simplify_curves(
        &self,
        only: Option<&BTreeSet<EntityId>>,
    ) -> (Vec<Curve>, HashSet<EntityId>) {
        let doc = &self.doc;
        // Everything something else depends on.
        let mut tied: HashSet<EntityId> = HashSet::new();
        tied.extend(doc.constraints().flat_map(|(_, c)| c.entities()));
        tied.extend(doc.measurements().flat_map(|(_, c)| c.entities()));
        tied.extend(doc.annotations().flat_map(|(_, a)| a.entities()));
        for (_, sheet) in doc.sheets() {
            tied.extend(sheet.annotations.values().flat_map(|a| a.entities()));
        }
        tied.extend(doc.arrays().flat_map(|(_, a)| a.source.iter().copied()));
        tied.extend(doc.offsets().flat_map(|(_, o)| o.source.iter().copied()));
        tied.extend(doc.links().flat_map(|(_, l)| l.source.entities()));
        tied.extend(doc.shown_whens().map(|(id, _)| id));
        let owners = self.wall_owners();
        let groups = doc.group_index();
        let paths: HashMap<EntityId, PathId> = doc
            .paths()
            .flat_map(|(id, p)| p.curves.iter().map(move |c| (*c, id)))
            .collect();
        let scope = self.edit_scope();
        let mut classes: HashMap<Class, u32> = HashMap::new();
        let mut curves = Vec::new();
        let mut fixed: HashSet<EntityId> = HashSet::new();
        for (id, e) in doc.iter() {
            if e.kind.is_point() || scope.as_ref().is_some_and(|s| !s.contains(&id)) {
                continue;
            }
            let Some(shape) = doc.shape(id) else { continue };
            let layer = doc.layer_of(id);
            let depended_on = |x: EntityId| tied.contains(&x) || owners.of.contains_key(&x);
            let held = only.is_some_and(|o| !o.contains(&id))
                || layer.locked
                || !doc.is_visible(id)
                || depended_on(id)
                || e.kind
                    .points()
                    .any(|p| depended_on(p) || doc.is_constant(p));
            let class = Class {
                layer: e.layer,
                style: e.style as u8,
                look: e.appearance,
                order: e.order,
                group: groups.get(&id).copied(),
                path: paths.get(&id).copied(),
            };
            // A held curve's points stay; so does any curve's centre, handle or axis end:
            // moved, it would change the curve (a line's end brought to it is no harm).
            let ends = e.kind.ends();
            let shapes_it = |p: &EntityId| held || !ends.is_some_and(|e| e.contains(p));
            fixed.extend(e.kind.points().filter(shapes_it));
            let next = classes.len() as u32;
            curves.push(Curve {
                id,
                shape,
                ends: e.kind.ends(),
                class: *classes.entry(class).or_insert(next),
                held,
            });
        }
        (curves, fixed)
    }

    /// How close is the same place for `curves`, where nothing says: as an import joins
    /// ends, a millionth of their size and at most [`tolerance::IMPORT_JOIN_CAD_MM`].
    /// (Something stray far off isn't part of their size.)
    pub fn simplify_tolerance(curves: &[Curve]) -> f64 {
        let extent = |skip_far: bool| {
            let mut extent = drift_core::Bounds::EMPTY;
            for b in curves.iter().map(|c| c.shape.bounds()) {
                if b.min.is_finite() && b.max.is_finite() && !(skip_far && b.is_far_off()) {
                    extent.include(b.min);
                    extent.include(b.max);
                }
            }
            extent
        };
        let mut size = extent(true);
        if size.is_empty() {
            size = extent(false);
        }
        if size.is_empty() {
            return tolerance::SAME;
        }
        ((size.max - size.min).max_element().max(1.0) * tolerance::IMPORT_JOIN)
            .min(tolerance::IMPORT_JOIN_CAD_MM)
    }

    /// What Simplify would change (see [`simplify`](Self::simplify)); nothing is changed.
    pub fn simplify_plan(&self, only: Option<&BTreeSet<EntityId>>, options: &Options) -> Plan {
        let (curves, fixed) = self.simplify_curves(only);
        plan(&curves, &fixed, options)
    }

    /// Simplify the curves of `only` (all, if none is given), as one undo step, and say
    /// what was done: the plan as it was carried out. Nothing to do is no step. A change the
    /// drawing won't take is left out and the rest is made; if the drawing's relations
    /// refuse the step, it is made again without bringing ends together. On failure nothing
    /// changes and the reason comes back.
    pub fn simplify(
        &mut self,
        only: Option<&BTreeSet<EntityId>>,
        options: &Options,
    ) -> Result<Simplified, String> {
        let mut plan = self.simplify_plan(only, options);
        loop {
            if plan.is_empty() {
                return Ok(Simplified::default());
            }
            // Every curve as it is now, by the points it is on: to say afterwards what
            // those that changed were.
            let mut was: HashMap<EntityId, Shape> = HashMap::new();
            let mut on: HashMap<EntityId, Vec<EntityId>> = HashMap::new();
            for (id, e) in self.doc.iter().filter(|(_, e)| !e.kind.is_point()) {
                if let Some(shape) = self.doc.shape(id) {
                    was.insert(id, shape);
                }
                for p in e.kind.points() {
                    on.entry(p).or_default().push(id);
                }
            }
            self.doc.begin();
            let done = self.carry_out(&plan);
            if done.is_empty() {
                self.doc.rollback();
                self.sync();
                return Ok(Simplified::default());
            }
            if self.commit("Simplify") {
                let reshaped = done.changes.iter().flat_map(|c| {
                    let keep = c.keep.filter(|_| c.becomes.is_some());
                    c.removed.iter().copied().chain(keep)
                });
                let welded = done.welds.iter().flat_map(|w| &w.points);
                let moved = welded.flat_map(|p| on.get(p).into_iter().flatten().copied());
                let changed: BTreeSet<EntityId> = reshaped.chain(moved).collect();
                let before = changed.iter().filter_map(|id| was.get(id).copied());
                return Ok(Simplified {
                    before: before.collect(),
                    plan: done,
                });
            }
            // (The commit rolled it back.)
            let why = self.out.notice.take();
            if plan.welds.is_empty() {
                return Err(why.unwrap_or_else(|| "Simplify doesn't fit the drawing".into()));
            }
            plan.welds.clear();
        }
    }

    /// What `keep` is once it has become `b`: on the points named, round its own centre
    /// (a new one, where it had none).
    fn kind_of(&mut self, keep: EntityId, b: &Becomes) -> Option<EntityKind> {
        let centre_of = |ed: &mut Self, at: DVec2| match ed.doc.get(keep).map(|e| e.kind) {
            Some(EntityKind::Arc { center, .. } | EntityKind::Circle { center, .. }) => center,
            other => {
                // (On the curve's layer, as a centre drawn with it would be.)
                let centre = ed.doc.add_point(at);
                if let Some(layer) = other.and_then(|_| ed.doc.get(keep)).map(|e| e.layer) {
                    let _ = ed.doc.set_entity_layer(centre, layer);
                }
                centre
            }
        };
        match (b.shape, b.ends) {
            (Shape::Line { .. }, Some([a, b])) => Some(EntityKind::Line { a, b }),
            (Shape::Arc { center, .. }, Some([start, end])) => Some(EntityKind::Arc {
                center: centre_of(self, center),
                start,
                end,
            }),
            (Shape::Circle { center, radius }, None) => Some(EntityKind::Circle {
                center: centre_of(self, center),
                radius,
            }),
            _ => None,
        }
    }

    /// Make the changes of `plan` (inside the caller's transaction), and give back the
    /// plan as far as it was made: a change the drawing refuses is left out, with every
    /// later change to the same curves.
    ///
    /// Whatever looks through the whole drawing is done once for all the changes, not once
    /// a change (#253): the curves that go are deleted together, the points left over
    /// together, and ends are brought together through one table of what uses each point.
    fn carry_out(&mut self, plan: &Plan) -> Plan {
        let mut done = Plan::default();
        let mut doomed: Vec<EntityId> = Vec::new();
        // What stands for each curve that goes.
        let mut stands: HashMap<EntityId, EntityId> = HashMap::new();
        // Points a changed curve no longer uses, and centres made for nothing.
        let mut left: Vec<EntityId> = Vec::new();
        // Curves of a change that wasn't made: what was planned for them next isn't either.
        let mut skipped: HashSet<EntityId> = HashSet::new();
        for c in &plan.changes {
            let curves = || c.keep.into_iter().chain(c.removed.iter().copied());
            let mut made = !curves().any(|id| skipped.contains(&id) || !self.doc.contains(id));
            if let (true, Some(keep), Some(b)) = (made, c.keep, &c.becomes) {
                let before = self.doc.get(keep).map(|e| e.kind);
                let kind = self.kind_of(keep, b);
                made = match (before, kind) {
                    (Some(before), Some(kind)) => {
                        let set = self.doc.set_entity_kind(keep, kind).is_ok();
                        let (old, new) = if set { (before, kind) } else { (kind, before) };
                        left.extend(old.points().filter(|p| !new.points().any(|q| q == *p)));
                        set
                    }
                    _ => false,
                };
            }
            if !made {
                skipped.extend(curves());
                continue;
            }
            for &r in &c.removed {
                doomed.push(r);
                if let Some(keep) = c.keep {
                    stands.insert(r, keep);
                }
            }
            done.changes.push(c.clone());
        }
        let gone: HashSet<EntityId> = doomed.iter().copied().collect();
        // (A curve that stood for another may itself have gone into a third.)
        let stand = |mut id: EntityId| {
            let mut steps = 0;
            while let Some(&next) = stands.get(&id) {
                id = next;
                steps += 1;
                if steps > stands.len() {
                    break;
                }
            }
            id
        };
        // A fill bounded by a curve that goes is bounded by what stands for it.
        let fills: Vec<_> = self
            .doc
            .fills()
            .filter(|(_, f)| f.boundary.iter().any(|c| gone.contains(c)))
            .map(|(id, f)| (id, f.clone()))
            .collect();
        for (id, mut fill) in fills {
            let mut boundary: Vec<EntityId> = fill
                .boundary
                .iter()
                .map(|c| stand(*c))
                .filter(|c| !gone.contains(c))
                .collect();
            boundary.sort();
            boundary.dedup();
            if !boundary.is_empty() {
                fill.boundary = boundary;
                self.doc.set_fill(id, fill);
            }
        }
        // A path keeps its order and stays closed: its curves became fewer, none was cut
        // out. (Deleting a side opens a path.)
        let paths: Vec<(PathId, Path)> = self
            .doc
            .paths()
            .filter(|(_, p)| p.curves.iter().any(|c| gone.contains(c)))
            .map(|(id, p)| {
                let curves = p.curves.iter().copied().filter(|c| !gone.contains(c));
                (
                    id,
                    Path {
                        curves: curves.collect(),
                        closed: p.closed,
                    },
                )
            })
            .collect();
        self.doc.delete(doomed);
        for (id, path) in paths {
            if self.doc.path(id).is_some() && !path.curves.is_empty() {
                let _ = self.doc.set_path(id, path);
            }
        }
        // What uses each point now.
        let mut users: HashMap<EntityId, Vec<EntityId>> = HashMap::new();
        for (id, e) in self.doc.iter() {
            for p in e.kind.points() {
                users.entry(p).or_default().push(id);
            }
        }
        done.welds = self.weld(&plan.welds, &mut users, &mut left);
        // Points nothing uses any more go, together.
        left.retain(|p| self.doc.contains(*p) && users.get(p).is_none_or(|u| u.is_empty()));
        self.doc.delete(left);
        done
    }

    /// Bring ends together (see [`carry_out`](Self::carry_out)): each point of a weld
    /// becomes the weld's own where they are on one layer and in one group, else it is
    /// moved to the same place and stays itself (#428; a group's curves end at its own
    /// points). `users` is what uses each point, kept up; points left unused are added to
    /// `left`. Gives back the welds as far as they were made.
    fn weld(
        &mut self,
        welds: &[drift_geom::simplify::Weld],
        users: &mut HashMap<EntityId, Vec<EntityId>>,
        left: &mut Vec<EntityId>,
    ) -> Vec<drift_geom::simplify::Weld> {
        let groups = self.doc.group_index();
        let layers = |ed: &Self, users: &HashMap<EntityId, Vec<EntityId>>, p: EntityId| {
            let used = users.get(&p).into_iter().flatten();
            std::iter::once(p)
                .chain(used.copied())
                .filter_map(|id| ed.doc.get(id).map(|e| e.layer))
                .collect::<BTreeSet<LayerId>>()
        };
        // Figures to make one: of shapes that each had an open end where two points became
        // one, as dragging an end onto another joins two paths.
        let mut joined: Vec<(drift_core::FigureId, drift_core::FigureId)> = Vec::new();
        let mut done = Vec::new();
        for w in welds {
            let mut made = w.clone();
            made.points.clear();
            for &p in &w.points {
                if !self.doc.contains(p) || !self.doc.contains(w.into) {
                    continue;
                }
                let one = groups.get(&p) == groups.get(&w.into)
                    && !layers(self, users, p).is_disjoint(&layers(self, users, w.into));
                if !one {
                    if self.doc.set_point(p, w.at).is_ok() {
                        made.points.push(p);
                    }
                    continue;
                }
                // Each curve on the point, as it will be on the other.
                let moved: Vec<(EntityId, EntityKind)> = users
                    .get(&p)
                    .into_iter()
                    .flatten()
                    .filter_map(|u| {
                        let mut kind = self.doc.get(*u)?.kind;
                        kind.replace_point(p, w.into);
                        Some((*u, kind))
                    })
                    .collect();
                // (Not where a curve would shrink to nothing: left as it is.)
                let collapses = moved.iter().any(|(_, k)| {
                    let mut points: Vec<EntityId> = k.points().collect();
                    points.sort();
                    points.windows(2).any(|w| w[0] == w[1])
                });
                if collapses {
                    continue;
                }
                let open_end = |ed: &Self, at: EntityId| -> Option<drift_core::FigureId> {
                    let mut ends = users
                        .get(&at)
                        .into_iter()
                        .flatten()
                        .filter_map(|u| ed.doc.get(*u))
                        .filter(|e| e.kind.ends().is_some_and(|ends| ends.contains(&at)));
                    let first = ends.next()?;
                    ends.next().is_none().then_some(first.figure).flatten()
                };
                let figures = open_end(self, p).zip(open_end(self, w.into));
                if moved
                    .iter()
                    .any(|(u, kind)| self.doc.set_entity_kind(*u, *kind).is_err())
                {
                    // (Some curve stays on the point: it stays too.)
                    *users = HashMap::new();
                    for (id, e) in self.doc.iter() {
                        for q in e.kind.points() {
                            users.entry(q).or_default().push(id);
                        }
                    }
                    continue;
                }
                joined.extend(figures);
                let now = users.remove(&p).unwrap_or_default();
                users.entry(w.into).or_default().extend(now);
                left.push(p);
                made.points.push(p);
            }
            if !made.points.is_empty() {
                done.push(made);
            }
        }
        if !joined.is_empty() {
            // Each figure's stand-in, through every join; then one walk of the drawing.
            let mut into: HashMap<drift_core::FigureId, drift_core::FigureId> = HashMap::new();
            let root = |into: &HashMap<_, _>, mut f: drift_core::FigureId| {
                while let Some(&next) = into.get(&f) {
                    f = next;
                }
                f
            };
            for (a, b) in joined {
                let (a, b) = (root(&into, a), root(&into, b));
                if a != b {
                    into.insert(a.max(b), a.min(b));
                }
            }
            let moves: Vec<(EntityId, drift_core::FigureId)> = self
                .doc
                .iter()
                .filter_map(|(id, e)| {
                    let f = e.figure?;
                    let to = root(&into, f);
                    (to != f).then_some((id, to))
                })
                .collect();
            for (id, to) in moves {
                self.doc.set_figure(id, Some(to));
            }
        }
        done
    }
}

/// What a plan did, in a line: each kind of fault with its count, then how far anything
/// moved (lengths written by `length`).
pub fn summary(plan: &Plan, length: impl Fn(f64) -> String) -> String {
    use drift_geom::simplify::Pass;
    let count = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    let arcs = plan.made(Pass::Arcs);
    let parts: Vec<String> = [
        count(
            plan.removed(Pass::Degenerate),
            "curve with no length removed",
            "curves with no length removed",
        ),
        count(
            plan.removed(Pass::Duplicates),
            "curve drawn twice removed",
            "curves drawn twice removed",
        ),
        count(
            plan.removed(Pass::Overlaps),
            "overlapping curve merged",
            "overlapping curves merged",
        ),
        count(plan.removed(Pass::Join), "piece joined", "pieces joined"),
        count(arcs, "arc", "arcs")
            .map(|a| format!("{a} made from {} segments", plan.removed(Pass::Arcs) + arcs)),
        count(plan.removed(Pass::Gaps), "end joined", "ends joined"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        return "Nothing to simplify".into();
    }
    let mut text = format!("Simplified: {}.", parts.join(", "));
    // (Less than rounding is nothing.)
    if plan.moved() > tolerance::SAME {
        text += &format!(" Nothing moved more than {}.", length(plan.moved()));
    }
    if plan.sag() > tolerance::SAME {
        text += &format!(
            " Arcs stand up to {} off the segments they replace.",
            length(plan.sag())
        );
    }
    text
}

#[cfg(test)]
mod tests;
