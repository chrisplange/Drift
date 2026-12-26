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

use crate::editor::{Editor, points_share_layer};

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
    /// only what is part of it.
    pub fn simplify_curves(&self, only: Option<&BTreeSet<EntityId>>) -> Vec<Curve> {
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
            let next = classes.len() as u32;
            curves.push(Curve {
                id,
                shape,
                ends: e.kind.ends(),
                class: *classes.entry(class).or_insert(next),
                held,
            });
        }
        curves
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
        plan(&self.simplify_curves(only), options)
    }

    /// Simplify the curves of `only` (all, if none is given), as one undo step, and say
    /// what was done. Nothing to do is no step. On failure nothing changes and the reason
    /// comes back.
    pub fn simplify(
        &mut self,
        only: Option<&BTreeSet<EntityId>>,
        options: &Options,
    ) -> Result<Plan, String> {
        let plan = self.simplify_plan(only, options);
        if plan.is_empty() {
            return Ok(plan);
        }
        self.doc.begin();
        if let Err(why) = self.carry_out(&plan) {
            self.doc.rollback();
            self.sync();
            return Err(why);
        }
        if !self.commit("Simplify") {
            return Err(self
                .out
                .notice
                .take()
                .unwrap_or_else(|| "Simplify doesn't fit the drawing's relations".into()));
        }
        Ok(plan)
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

    /// Make the changes of `plan` (inside the caller's transaction).
    fn carry_out(&mut self, plan: &Plan) -> Result<(), String> {
        const WHY: &str = "Simplify couldn't change a curve";
        let mut doomed: Vec<EntityId> = Vec::new();
        // What stands for each curve that goes.
        let mut stands: HashMap<EntityId, EntityId> = HashMap::new();
        // Points a changed curve no longer uses.
        let mut left: Vec<EntityId> = Vec::new();
        for c in &plan.changes {
            if let (Some(keep), Some(b)) = (c.keep, &c.becomes) {
                let before = self.doc.get(keep).map(|e| e.kind).ok_or(WHY)?;
                let kind = self.kind_of(keep, b).ok_or(WHY)?;
                self.doc
                    .set_entity_kind(keep, kind)
                    .map_err(|e| format!("{WHY}: {e}"))?;
                left.extend(before.points().filter(|p| !kind.points().any(|q| q == *p)));
            }
            for &r in &c.removed {
                doomed.push(r);
                if let Some(keep) = c.keep {
                    stands.insert(r, keep);
                }
            }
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
                self.doc
                    .set_path(id, path)
                    .map_err(|e| format!("{WHY}: {e}"))?;
            }
        }
        for p in left {
            self.doc.remove_if_orphaned(p);
        }
        // Ends that missed each other: one point where they share a layer, else moved to
        // the same place (points on different layers stay two, #428).
        for w in &plan.welds {
            for &p in &w.points {
                if !self.doc.contains(p) || !self.doc.contains(w.into) {
                    continue;
                }
                if points_share_layer(&self.doc, p, w.into) {
                    // (Refused where it would shrink a curve to nothing: left as it is.)
                    let _ = self.doc.merge_points(p, w.into);
                } else {
                    let _ = self.doc.set_point(p, w.at);
                }
            }
        }
        Ok(())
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
