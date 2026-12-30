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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use drift_core::{
    Appearance, DVec2, EntityId, EntityKind, GroupId, LayerId, Path, PathId, Shape, tolerance,
};
use drift_geom::simplify::{Becomes, Curve, Options, Plan, plan};

use crate::editor::Editor;

/// [`Editor::repair_tolerance`]: the part of a drawing's size, and the most (mm).
const REPAIR: f64 = 1e-3;
pub const REPAIR_MOST_MM: f64 = 1.0;
/// And the part of the length of the drawing's short curves it is at most.
const REPAIR_DETAIL: f64 = 0.25;

/// About how long a curve is (a Bézier's and an ellipse's, by eight chords).
pub(crate) fn shape_length(shape: &Shape) -> f64 {
    use std::f64::consts::TAU;
    let chords = |at: &dyn Fn(f64) -> DVec2| -> f64 {
        (0..8)
            .map(|k| at(f64::from(k) / 8.0).distance(at(f64::from(k + 1) / 8.0)))
            .sum()
    };
    match *shape {
        Shape::Point(_) => 0.0,
        Shape::Line { a, b } => a.distance(b),
        Shape::Circle { radius, .. } => TAU * radius,
        Shape::Arc { radius, sweep, .. } => radius * sweep,
        Shape::Bezier { p } => chords(&|t| drift_core::shape::bezier_point(&p, t)),
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => {
            let n = major.perp().normalize_or_zero() * minor;
            chords(&|t| {
                let a = start + sweep * t;
                center + major * a.cos() + n * a.sin()
            })
        }
    }
}

/// How many tolerances Repair moves an end that still meets nothing
/// ([`Options::stretch`]): the few last gaps of a drawing from another program are often
/// a little wider than the rest.
pub const REPAIR_STRETCH: f64 = 3.0;

/// The options Repair simplifies with, within `tolerance` (see
/// [`Editor::repair_tolerance`]): every pass, points nothing uses removed, and the ends
/// that still meet nothing looked round farther for.
pub fn repair_options(tolerance: f64) -> Options {
    Options {
        strays: true,
        stretch: REPAIR_STRETCH,
        ..Options::new(tolerance)
    }
}

/// What a Simplify did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Simplified {
    /// The changes made (see [`Editor::simplify`]).
    pub plan: Plan,
    /// Every curve that changed, as it was: the ones that went, the ones that became
    /// something else, and the ones an end of which was moved. To show over the drawing as
    /// it is now, so that whatever differs can be seen.
    pub before: Vec<Shape>,
    /// [`before`](Self::before) by the pass that changed each curve first, in the order the
    /// passes are made: to show a file being cleaned up a pass at a time.
    pub stages: Vec<(drift_geom::simplify::Pass, Vec<Shape>)>,
    /// How many points nothing used were removed ([`Options::strays`]).
    pub strays: usize,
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
        self.curves_to_simplify(only, false)
    }

    /// [`simplify_curves`](Self::simplify_curves); with `alone`, the curves outside `only`
    /// are not looked at at all (and no point of theirs is moved or made another), as what
    /// is outside an open group isn't: for what a file brought in, which is cleaned up as
    /// the file it was, not against whatever the drawing had where it landed.
    fn curves_to_simplify(
        &self,
        only: Option<&BTreeSet<EntityId>>,
        alone: bool,
    ) -> (Vec<Curve>, HashSet<EntityId>) {
        let doc = &self.doc;
        let tied = self.depended_on();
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
            if e.kind.is_point() {
                continue;
            }
            // (What isn't part of the block or group being edited is none of Simplify's:
            // not looked at, and no point of it is moved or made another.)
            if scope.as_ref().is_some_and(|s| !s.contains(&id))
                || (alone && only.is_some_and(|o| !o.contains(&id)))
            {
                fixed.extend(e.kind.points());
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

    /// Everything something else depends on: what a relation, dimension or note is on, an
    /// array's, offset's or sweep's source, a link's source, a curve shown only for some values.
    fn depended_on(&self) -> HashSet<EntityId> {
        let doc = &self.doc;
        let mut tied: HashSet<EntityId> = HashSet::new();
        tied.extend(doc.constraints().flat_map(|(_, c)| c.entities()));
        tied.extend(doc.measurements().flat_map(|(_, c)| c.entities()));
        tied.extend(doc.annotations().flat_map(|(_, a)| a.entities()));
        for (_, sheet) in doc.sheets() {
            tied.extend(sheet.annotations.values().flat_map(|a| a.entities()));
        }
        tied.extend(doc.arrays().flat_map(|(_, a)| a.source.iter().copied()));
        tied.extend(
            doc.arrays()
                .flat_map(|(_, a)| a.layout.path().iter().copied()),
        );
        tied.extend(doc.offsets().flat_map(|(_, o)| o.source.iter().copied()));
        tied.extend(doc.sweeps().flat_map(|(_, s)| s.source.iter().copied()));
        tied.extend(doc.links().flat_map(|(_, l)| l.source.entities()));
        tied.extend(doc.shown_whens().map(|(id, _)| id));
        tied
    }

    /// The points of `only` (all, if none is given) that nothing uses and nothing depends
    /// on, on layers that may be changed: left behind by a file, or by an edit.
    fn stray_points(&self, only: Option<&BTreeSet<EntityId>>) -> Vec<EntityId> {
        let doc = &self.doc;
        let tied = self.depended_on();
        let scope = self.edit_scope();
        let mut used: HashSet<EntityId> = HashSet::new();
        for (_, e) in doc.iter().filter(|(_, e)| !e.kind.is_point()) {
            used.extend(e.kind.points());
        }
        doc.iter()
            .filter(|(id, e)| e.kind.is_point() && !used.contains(id) && !tied.contains(id))
            .filter(|(id, _)| only.is_none_or(|o| o.contains(id)))
            .filter(|(id, _)| scope.as_ref().is_none_or(|s| s.contains(id)))
            .filter(|(id, _)| !doc.layer_of(*id).locked && doc.is_visible(*id))
            .filter(|(id, _)| !doc.is_constant(*id) && !self.wall_owners().of.contains_key(id))
            .map(|(id, _)| id)
            .collect()
    }

    /// The size of `curves`: the longer side of the box round them. (Something stray far
    /// off isn't part of their size.) None where they have none.
    fn simplify_size(curves: &[Curve]) -> Option<f64> {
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
        (!size.is_empty()).then(|| (size.max - size.min).max_element())
    }

    /// How close is the same place when `curves` are to be mended, not only tidied: a
    /// thousandth of their size, and at most [`REPAIR_MOST_MM`]. Wide enough to close the
    /// gaps a drawing made in another program is left with and to take the corners of its
    /// segmented curves for points on a curve; a hair's breadth on paper.
    ///
    /// And no more than a quarter of the length of the drawing's short curves (the one in
    /// ten that are shortest are shorter than that length): a tolerance as long as the
    /// drawing's own detail takes the detail for faults, and a sheet of several finely
    /// drawn views is large while its detail is small.
    pub fn repair_tolerance(curves: &[Curve]) -> f64 {
        let Some(size) = Self::simplify_size(curves) else {
            return tolerance::SAME;
        };
        let mut lengths: Vec<f64> = curves
            .iter()
            .map(|c| shape_length(&c.shape))
            .filter(|l| l.is_finite() && *l > size * tolerance::IMPORT_JOIN)
            .collect();
        lengths.sort_by(f64::total_cmp);
        let detail = lengths
            .get(lengths.len() / 10)
            .map_or(f64::INFINITY, |short| short * REPAIR_DETAIL);
        (size * REPAIR)
            .min(REPAIR_MOST_MM)
            .min(detail)
            .max(Self::simplify_tolerance(curves))
    }

    /// How close is the same place for `curves`, where nothing says: as an import joins
    /// ends, a millionth of their size and at most [`tolerance::IMPORT_JOIN_CAD_MM`].
    /// (Something stray far off isn't part of their size.)
    pub fn simplify_tolerance(curves: &[Curve]) -> f64 {
        let Some(size) = Self::simplify_size(curves) else {
            return tolerance::SAME;
        };
        (size.max(1.0) * tolerance::IMPORT_JOIN).min(tolerance::IMPORT_JOIN_CAD_MM)
    }

    /// What Simplify would change (see [`simplify`](Self::simplify)); nothing is changed.
    pub fn simplify_plan(&self, only: Option<&BTreeSet<EntityId>>, options: &Options) -> Plan {
        let (curves, fixed) = self.simplify_curves(only);
        plan(&curves, &fixed, options)
    }

    /// What [`simplify_alone`](Self::simplify_alone) would change; nothing is changed.
    pub fn simplify_alone_plan(&self, only: &BTreeSet<EntityId>, options: &Options) -> Plan {
        let (curves, fixed) = self.curves_to_simplify(Some(only), true);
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
        self.simplify_with(only, false, options)
    }

    /// [`simplify`](Self::simplify) the curves of `only` as if they were all there is: no
    /// other curve is looked at, so none of them goes for being drawn over one that was
    /// there already, and no end is brought to one. For what a file just brought in.
    pub fn simplify_alone(
        &mut self,
        only: &BTreeSet<EntityId>,
        options: &Options,
    ) -> Result<Simplified, String> {
        self.simplify_with(Some(only), true, options)
    }

    fn simplify_with(
        &mut self,
        only: Option<&BTreeSet<EntityId>>,
        alone: bool,
        options: &Options,
    ) -> Result<Simplified, String> {
        let (curves, fixed) = self.curves_to_simplify(only, alone);
        let mut plan = plan(&curves, &fixed, options);
        let strays = if options.strays {
            self.stray_points(only)
        } else {
            Vec::new()
        };
        loop {
            if plan.is_empty() && strays.is_empty() {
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
            let strays: Vec<EntityId> = strays
                .iter()
                .copied()
                .filter(|p| self.doc.contains(*p))
                .collect();
            self.doc.delete(strays.iter().copied());
            if done.is_empty() && strays.is_empty() {
                self.doc.rollback();
                self.sync();
                return Ok(Simplified::default());
            }
            // (What a file brought in is still being imported: its fills stay the kind they
            // came in as, and what it brought on locked layers is its own.)
            let committed = if alone {
                self.commit_import("Simplify")
            } else {
                self.commit("Simplify")
            };
            if committed {
                let reshaped = done.changes.iter().flat_map(|c| {
                    let keep = c.keep.filter(|_| c.becomes.is_some());
                    c.removed.iter().copied().chain(keep)
                });
                let snapped = done.snaps.iter().map(|s| &s.point);
                let welded = done.welds.iter().flat_map(|w| &w.points).chain(snapped);
                let moved = welded.flat_map(|p| on.get(p).into_iter().flatten().copied());
                let changed: BTreeSet<EntityId> = reshaped.chain(moved).collect();
                let before = changed.iter().filter_map(|id| was.get(id).copied());
                // Each changed curve under the pass that touched it first.
                let mut staged: HashSet<EntityId> = HashSet::new();
                let mut stages: Vec<(drift_geom::simplify::Pass, Vec<Shape>)> = Vec::new();
                let mut stage = |pass, ids: &mut dyn Iterator<Item = EntityId>| {
                    let shapes: Vec<Shape> = ids
                        .filter(|id| staged.insert(*id))
                        .filter_map(|id| was.get(&id).copied())
                        .collect();
                    if shapes.is_empty() {
                        return;
                    }
                    match stages.iter_mut().find(|(p, _)| *p == pass) {
                        Some((_, of)) => of.extend(shapes),
                        None => stages.push((pass, shapes)),
                    }
                };
                for c in &done.changes {
                    let keep = c.keep.filter(|_| c.becomes.is_some());
                    stage(c.pass, &mut c.removed.iter().copied().chain(keep));
                }
                let snapped = done.snaps.iter().map(|s| &s.point);
                let welded = done.welds.iter().flat_map(|w| &w.points).chain(snapped);
                let mut moved = welded.flat_map(|p| on.get(p).into_iter().flatten().copied());
                stage(drift_geom::simplify::Pass::Gaps, &mut moved);
                stages.sort_by_key(|(pass, _)| *pass);
                return Ok(Simplified {
                    before: before.collect(),
                    stages,
                    plan: done,
                    strays: strays.len(),
                });
            }
            // (The commit rolled it back.)
            let why = self.out.notice.take();
            if plan.welds.is_empty() && plan.snaps.is_empty() {
                return Err(why.unwrap_or_else(|| "Simplify doesn't fit the drawing".into()));
            }
            plan.welds.clear();
            plan.snaps.clear();
            plan.stretched = 0;
        }
    }

    /// What `keep` is once it has become `b`: on the points named, round its own centre
    /// (a new one, where it had none).
    fn kind_of(&mut self, keep: EntityId, b: &Becomes) -> Option<EntityKind> {
        let centre_of = |ed: &mut Self, at: DVec2| match ed.doc.get(keep).map(|e| e.kind) {
            Some(EntityKind::Arc { center, .. } | EntityKind::Circle { center, .. }) => {
                // (Where the curve goes round another middle now: its own point is moved
                // there, unless something else is round it too.)
                let there = ed
                    .doc
                    .point(center)
                    .is_ok_and(|p| p.distance(at) <= tolerance::same(at.abs().max_element()));
                let alone = ed.doc.users_of(center).nth(1).is_none();
                if there || (alone && ed.doc.set_point(center, at).is_ok()) {
                    center
                } else {
                    let layer = ed.doc.get(keep).map(|e| e.layer);
                    let centre = ed.doc.add_point(at);
                    if let Some(layer) = layer {
                        let _ = ed.doc.set_entity_layer(centre, layer);
                    }
                    centre
                }
            }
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
            (Shape::Bezier { p }, Some([a, b])) => {
                // (Its handles on the curve's layer, as drawn with it.)
                let layer = self.doc.get(keep).map(|e| e.layer);
                let mut handle = |at: DVec2| {
                    let h = self.doc.add_point(at);
                    if let Some(layer) = layer {
                        let _ = self.doc.set_entity_layer(h, layer);
                    }
                    h
                };
                let (c1, c2) = (handle(p[1]), handle(p[2]));
                Some(EntityKind::Bezier { a, c1, c2, b })
            }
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
        let mut done = Plan {
            mirror: plan.mirror,
            stretched: plan.stretched,
            ..Plan::default()
        };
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
                        // (Exactly on the points named: an arc's end is on its circle to rounding
                        // already, and isn't to be put on it again. Another curve ends there.)
                        let set = self.doc.set_entity_kind_exact(keep, kind).is_ok();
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
        // An end put on a curve: moved there, and its own point still.
        for snap in &plan.snaps {
            if snap.onto.is_none_or(|c| self.doc.contains(c))
                && self.doc.point(snap.point).is_ok_and(|at| at != snap.at)
                && self.doc.set_point(snap.point, snap.at).is_ok()
            {
                done.snaps.push(*snap);
            }
        }
        // Points nothing uses any more go, together.
        left.retain(|p| self.doc.contains(*p) && users.get(p).is_none_or(|u| u.is_empty()));
        self.doc.delete(left);
        done
    }

    /// Bring ends together (see [`carry_out`](Self::carry_out)): each point of a weld
    /// becomes the weld's own where curves on the two share a layer and a group (or are in
    /// none), else it is moved to the same place and stays itself (#428; a group's curves
    /// end at its own points). `users` is what uses each point, kept up; points left unused
    /// are added to `left`. Gives back the welds as far as they were made.
    fn weld(
        &mut self,
        welds: &[drift_geom::simplify::Weld],
        users: &mut HashMap<EntityId, Vec<EntityId>>,
        left: &mut Vec<EntityId>,
    ) -> Vec<drift_geom::simplify::Weld> {
        use drift_core::FigureId;
        let groups = self.doc.group_index();
        let on = |users: &HashMap<EntityId, Vec<EntityId>>, p: EntityId| -> Vec<EntityId> {
            users.get(&p).cloned().unwrap_or_default()
        };
        let layers = |ed: &Self, used: &[EntityId], p: EntityId| {
            std::iter::once(p)
                .chain(used.iter().copied())
                .filter_map(|id| ed.doc.get(id).map(|e| e.layer))
                .collect::<BTreeSet<LayerId>>()
        };
        let grouped = |used: &[EntityId]| -> BTreeSet<Option<GroupId>> {
            used.iter().map(|u| groups.get(u).copied()).collect()
        };
        // Figures that are to be one, each by the one that stands for it: joins are noted
        // here and made in the drawing together (one walk of it), but every later join
        // sees them as made.
        let mut into: HashMap<FigureId, FigureId> = HashMap::new();
        fn root(into: &HashMap<FigureId, FigureId>, mut f: FigureId) -> FigureId {
            while let Some(&next) = into.get(&f) {
                f = next;
            }
            f
        }
        fn settle(ed: &mut Editor, into: &mut HashMap<FigureId, FigureId>) {
            if into.is_empty() {
                return;
            }
            let moves: Vec<(EntityId, FigureId)> = ed
                .doc
                .iter()
                .filter_map(|(id, e)| {
                    let f = e.figure?;
                    let to = root(into, f);
                    (to != f).then_some((id, to))
                })
                .collect();
            for (id, to) in moves {
                ed.doc.set_figure(id, Some(to));
            }
            into.clear();
        }
        // The curves that are the only one of their figure (or of no figure) to end at a
        // point: there, a shape has an open end.
        let open_ends = |ed: &Self,
                         into: &HashMap<FigureId, FigureId>,
                         used: &[EntityId],
                         at: EntityId|
         -> Vec<EntityId> {
            let mut by_figure: BTreeMap<Option<FigureId>, Vec<EntityId>> = BTreeMap::new();
            for &u in used {
                let Some(e) = ed.doc.get(u) else { continue };
                let figure = e.figure.map(|f| root(into, f));
                for _ in e.kind.ends().into_iter().flatten().filter(|q| *q == at) {
                    by_figure.entry(figure).or_default().push(u);
                }
            }
            let lone = by_figure.into_values().filter(|curves| curves.len() == 1);
            lone.flatten().collect()
        };
        let mut done = Vec::new();
        for w in welds {
            let mut made = w.clone();
            made.points.clear();
            for &p in &w.points {
                if !self.doc.contains(p) || !self.doc.contains(w.into) {
                    continue;
                }
                let (mine, theirs) = (on(users, p), on(users, w.into));
                // One point only where every curve on this one is in a group (or in none)
                // that a curve on the other is in too, and the point is no group's itself:
                // a group's curves end at points of its own.
                let one = !groups.contains_key(&p)
                    && grouped(&mine).is_subset(&grouped(&theirs))
                    && !layers(self, &mine, p).is_disjoint(&layers(self, &theirs, w.into));
                if !one {
                    // (Already there, as a Simplify before this one left it: nothing done.)
                    let there = self.doc.point(p).is_ok_and(|at| at == w.at);
                    if !there && self.doc.set_point(p, w.at).is_ok() {
                        made.points.push(p);
                    }
                    continue;
                }
                let a = open_ends(self, &into, &mine, p);
                let b = open_ends(self, &into, &theirs, w.into);
                // Each curve on the point is put on the other. All of them or none: if one
                // can't be (it would shrink to nothing), those already moved go back.
                let was: Vec<(EntityId, EntityKind)> = mine
                    .iter()
                    .filter_map(|u| Some((*u, self.doc.get(*u)?.kind)))
                    .collect();
                let mut moved = 0;
                for (u, kind) in &was {
                    let mut kind = *kind;
                    kind.replace_point(p, w.into);
                    if self.doc.set_entity_kind(*u, kind).is_err() {
                        break;
                    }
                    moved += 1;
                }
                if moved < was.len() {
                    for (u, kind) in &was[..moved] {
                        let _ = self.doc.set_entity_kind(*u, *kind);
                    }
                    continue;
                }
                // Where each point was an open end of a shape, the shapes are one from now
                // on, as dragging an end onto another joins two paths (what
                // `Document::merge_points` does, a point at a time).
                if !a.is_empty() && !b.is_empty() {
                    let both: Vec<EntityId> = a.into_iter().chain(b).collect();
                    let figures: Vec<FigureId> = both
                        .iter()
                        .filter_map(|c| self.doc.get(*c).and_then(|e| e.figure))
                        .collect();
                    if figures.len() == both.len() {
                        for pair in figures.windows(2) {
                            let (x, y) = (root(&into, pair[0]), root(&into, pair[1]));
                            if x != y {
                                into.insert(x.max(y), x.min(y));
                            }
                        }
                    } else if !figures.is_empty() {
                        // A curve in no figure (a file from before figures) takes the
                        // other's, with the chain it is in as the points are now: the
                        // drawing does that itself, once the joins so far are in it.
                        settle(self, &mut into);
                        let back: Vec<(EntityId, EntityKind)> = was
                            .iter()
                            .filter_map(|(u, _)| Some((*u, self.doc.get(*u)?.kind)))
                            .collect();
                        for (u, kind) in &was {
                            let _ = self.doc.set_entity_kind(*u, *kind);
                        }
                        self.doc.join_figures(&both);
                        for (u, kind) in back {
                            let _ = self.doc.set_entity_kind(u, kind);
                        }
                    }
                }
                users.remove(&p);
                users.entry(w.into).or_default().extend(mine);
                left.push(p);
                made.points.push(p);
            }
            if !made.points.is_empty() {
                done.push(made);
            }
        }
        settle(self, &mut into);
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
    let curves = plan.made(Pass::Curves);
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
        count(curves, "smooth curve", "smooth curves").map(|a| {
            format!(
                "{a} made from {} segments",
                plan.removed(Pass::Curves) + curves
            )
        }),
        count(
            plan.made(Pass::Smooth),
            "joint made smooth",
            "joints made smooth",
        ),
        count(plan.removed(Pass::Gaps), "end joined", "ends joined"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        return "Nothing to simplify".into();
    }
    let mut text = format!("Simplified: {}.", parts.join(", "));
    match plan.stretched {
        0 => {}
        1 => text += " 1 of those ends met nothing within the tolerance and was moved farther.",
        n => {
            text += &format!(
                " {n} of those ends met nothing within the tolerance and were moved farther."
            );
        }
    }
    // (Less than rounding is nothing.)
    if plan.moved() > tolerance::SAME {
        text += &format!(" Nothing moved more than {}.", length(plan.moved()));
    }
    if plan.sag() > tolerance::SAME {
        text += &format!(
            " Curves stand up to {} off the segments they replace.",
            length(plan.sag())
        );
    }
    text
}

#[cfg(test)]
mod tests;
