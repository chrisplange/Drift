use std::collections::{BTreeSet, HashMap};
use std::f64::consts::TAU;

use drift_core::{Constraint, ConstraintId, DVec2, EntityId, EntityKind, Shape};
use drift_geom::intersect;

use super::array::Arrayed;
use super::invalid;
use crate::editor::{EditError, Editor};

/// What a mirror made: the copies of the curves, of the block copies, and of the picked
/// texts and notes.
pub type Mirrored = Arrayed;

/// The line a mirror reflects about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MirrorAxis {
    /// An existing line: the copies are kept symmetric about it.
    Line(EntityId),
    /// A temporary axis through two points, drawn nowhere.
    Points(DVec2, DVec2),
}

/// `p` reflected about the line through `a` and `b` (which differ).
pub fn reflect_about(a: DVec2, b: DVec2, p: DVec2) -> DVec2 {
    let u = (b - a).normalize();
    let foot = a + u * (p - a).dot(u);
    foot * 2.0 - p
}

/// `shape` reflected about the line through `a` and `b` (which differ), for previews. A
/// reflection reverses turning, so arcs keep counter-clockwise by running the other way.
pub fn reflect_shape(a: DVec2, b: DVec2, shape: Shape) -> Shape {
    let r = |p: DVec2| reflect_about(a, b, p);
    let theta = (b - a).to_angle();
    match shape {
        Shape::Point(p) => Shape::Point(r(p)),
        Shape::Line { a: p, b: q } => Shape::Line { a: r(p), b: r(q) },
        Shape::Circle { center, radius } => Shape::Circle {
            center: r(center),
            radius,
        },
        // Angle φ goes to 2θ − φ: the arc from s over w runs from 2θ − s − w over w.
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => Shape::Arc {
            center: r(center),
            radius,
            start: (2.0 * theta - start - sweep).rem_euclid(TAU),
            sweep,
        },
        // The major axis reflects as a vector and the minor side swaps, so t goes to −t.
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => Shape::Ellipse {
            center: r(center),
            major: r(center + major) - r(center),
            minor,
            start: (-start - sweep).rem_euclid(TAU),
            sweep,
        },
        Shape::Bezier { p } => Shape::Bezier { p: p.map(r) },
    }
}

/// The image of relation `c` reflected about the line through `pa` along unit `u`, on the
/// images of its entities (`image`), or `None` where a reflection doesn't keep it. Lengths,
/// radii and distances keep (a horizontal or vertical distance and a distance from a line
/// take their side from where the copy is). Level and plumb relations and dimensions, and a
/// point's x or y lock, keep only about a level or plumb axis. An angle, measured
/// counter-clockwise from its first line, runs the other way: its lines swap. A fixed point
/// stays fixed, at its image.
fn reflected_relation(
    c: Constraint,
    image: &impl Fn(EntityId) -> Option<EntityId>,
    pa: DVec2,
    u: DVec2,
    reflect: &impl Fn(DVec2) -> DVec2,
) -> Option<Constraint> {
    const LEVEL: f64 = 1e-9;
    let (level, plumb) = (u.y.abs() <= LEVEL, u.x.abs() <= LEVEL);
    if c.entities().any(|e| image(e).is_none()) {
        return None;
    }
    let copy = c.map_entities(|e| image(e).unwrap_or(e));
    Some(match copy {
        Constraint::Horizontal { .. }
        | Constraint::Vertical { .. }
        | Constraint::HorizontalPoints { .. }
        | Constraint::VerticalPoints { .. }
        | Constraint::HorizontalDistance { .. }
        | Constraint::VerticalDistance { .. } => {
            if !(level || plumb) {
                return None;
            }
            copy
        }
        Constraint::Angle { a, b, degrees } => Constraint::Angle {
            a: b,
            b: a,
            degrees,
        },
        Constraint::PointAngle { at, a, b, degrees } => Constraint::PointAngle {
            at,
            a: b,
            b: a,
            degrees,
        },
        Constraint::Fix { point, at } => Constraint::Fix {
            point,
            at: reflect(at),
        },
        Constraint::FixX { point, x } if plumb => Constraint::FixX {
            point,
            x: 2.0 * pa.x - x,
        },
        Constraint::FixX { .. } if level => copy,
        Constraint::FixY { point, y } if level => Constraint::FixY {
            point,
            y: 2.0 * pa.y - y,
        },
        Constraint::FixY { .. } if plumb => copy,
        Constraint::FixX { .. } | Constraint::FixY { .. } => return None,
        _ => copy,
    })
}

/// About a slanted axis (`u`, a unit vector neither level nor plumb), what a reflection keeps
/// of the level and plumb lines among `internal`, on their images: the level ones parallel to
/// each other, the plumb ones too, and the first of each perpendicular. A rectangle's copy
/// stays square, though free to turn. Pairs the originals already relate are left alone.
fn squared_relations(
    internal: &[(ConstraintId, Constraint)],
    image: &impl Fn(EntityId) -> Option<EntityId>,
    u: DVec2,
) -> Vec<Constraint> {
    const LEVEL: f64 = 1e-9;
    if u.y.abs() <= LEVEL || u.x.abs() <= LEVEL {
        return Vec::new();
    }
    let lines = |pick: fn(&Constraint) -> Option<EntityId>| -> Vec<EntityId> {
        let mut out: Vec<EntityId> = internal.iter().filter_map(|(_, c)| pick(c)).collect();
        out.dedup();
        out
    };
    let level = lines(|c| match *c {
        Constraint::Horizontal { line } => Some(line),
        _ => None,
    });
    let plumb = lines(|c| match *c {
        Constraint::Vertical { line } => Some(line),
        _ => None,
    });
    let related = |a: EntityId, b: EntityId| {
        internal.iter().any(|(_, c)| {
            matches!(c,
                Constraint::Parallel { a: x, b: y }
                | Constraint::Perpendicular { a: x, b: y }
                | Constraint::Collinear { a: x, b: y }
                    if (*x == a && *y == b) || (*x == b && *y == a))
        })
    };
    let mut pairs: Vec<(EntityId, EntityId, bool)> = Vec::new();
    for group in [&level, &plumb] {
        if let Some((&first, rest)) = group.split_first() {
            pairs.extend(rest.iter().map(|&other| (first, other, true)));
        }
    }
    if let (Some(&a), Some(&b)) = (level.first(), plumb.first()) {
        pairs.push((a, b, false));
    }
    pairs
        .into_iter()
        .filter(|&(a, b, _)| !related(a, b))
        .filter_map(|(a, b, parallel)| {
            let (a, b) = (image(a)?, image(b)?);
            Some(if parallel {
                Constraint::Parallel { a, b }
            } else {
                Constraint::Perpendicular { a, b }
            })
        })
        .collect()
}

impl Editor {
    /// Mirror entities about a line: copies kept symmetric to the originals (points on the
    /// line are shared).
    pub fn mirror(&mut self, ids: &[EntityId], axis: EntityId) -> Result<Vec<EntityId>, EditError> {
        self.mirror_with(ids, &[], axis, &crate::picks::Riders::default())
            .map(|(copies, _, _)| copies)
    }

    /// Mirror entities, block copies, and the text and annotations picked with them, about a
    /// line: the copies of the entities, of the block copies, and of the text and annotations.
    /// A block copy's image is a new copy on the far side, mirrored (#260).
    pub fn mirror_with(
        &mut self,
        ids: &[EntityId],
        instances: &[drift_core::InstanceId],
        axis: EntityId,
        riders: &crate::picks::Riders,
    ) -> Result<Mirrored, EditError> {
        self.mirror_about(ids, instances, MirrorAxis::Line(axis), riders)
    }

    /// Mirror as [`Self::mirror_with`] does, about a line or about a temporary axis through
    /// two points. A temporary axis leaves nothing behind: the copies are plain reflections
    /// (with no line to be symmetric about), joined to the originals where they touch it.
    pub fn mirror_about(
        &mut self,
        ids: &[EntityId],
        instances: &[drift_core::InstanceId],
        axis: MirrorAxis,
        riders: &crate::picks::Riders,
    ) -> Result<Mirrored, EditError> {
        let (pa, pb, axis) = match axis {
            MirrorAxis::Line(line) => {
                let Some(EntityKind::Line { a: ax, b: bx }) = self.doc.get(line).map(|e| e.kind)
                else {
                    return Err(invalid("mirror about a line"));
                };
                (
                    self.doc.point(ax).unwrap_or_default(),
                    self.doc.point(bx).unwrap_or_default(),
                    Some(line),
                )
            }
            MirrorAxis::Points(a, b) => (a, b, None),
        };
        if (pb - pa).length() <= intersect::tolerance(pa.abs().max_element()) {
            return Err(invalid("the mirror axis needs two different points"));
        }
        let u = (pb - pa).normalize();
        let reflect = |p: DVec2| {
            let foot = pa + u * (p - pa).dot(u);
            foot * 2.0 - p
        };
        let on_axis =
            |p: DVec2| (p - pa).perp_dot(u).abs() <= intersect::tolerance(p.abs().max_element());
        // (Walls' faces aren't mirrored: the walls are, and make them again. An offset whose
        // source is mirrored too is mirrored as an offset; otherwise its pieces are plain.)
        let picked: BTreeSet<EntityId> = ids.iter().copied().collect();
        let (_, generated) = self.copied_as_records(&picked);
        let ids: Vec<EntityId> = ids
            .iter()
            .copied()
            .filter(|id| Some(*id) != axis && !generated.contains(id))
            .collect();
        if ids.is_empty() && instances.is_empty() && riders.is_empty() {
            return Err(invalid("select geometry to mirror, then the line"));
        }
        // About a temporary axis nothing holds the copies to the originals: they take the
        // relations and dimensions among the originals that a reflection keeps instead.
        let internal = match axis {
            Some(_) => Vec::new(),
            None => self.mirror_relations(&ids),
        };
        let on_copies = crate::block_dims::dimensions_on(&self.doc, instances);
        // (A wall isn't held to a sketch line, nor the sketch to a wall: see `sandbox`.)
        let owners = self.wall_owners();
        let mut apart = false;
        let doc_err = |e: drift_core::DocumentError| invalid(e.to_string());
        self.doc.begin();
        let mut created = Vec::new();
        let mut copies = Vec::new();
        let mut copied = Default::default();
        let result = (|| -> Result<(), EditError> {
            let mut map: HashMap<EntityId, EntityId> = HashMap::new();
            for p in self.doc.defining_points(ids.iter().copied()) {
                let at = self.doc.point(p).map_err(doc_err)?;
                if on_axis(at) {
                    map.insert(p, p);
                } else {
                    let q = self.doc.add_point(reflect(at));
                    map.insert(p, q);
                    if let Some(axis) = axis {
                        if owners.build(p) == owners.build(axis) {
                            self.relate(Constraint::Symmetric { a: p, b: q, axis });
                        } else {
                            apart = true;
                        }
                    }
                    if self.doc.users_of(p).next().is_none() {
                        created.push(q);
                    }
                }
            }
            let m = |p: EntityId| map[&p];
            // Each curve's mirror image (a line on the axis is its own).
            let mut images: HashMap<EntityId, EntityId> =
                axis.map(|a| (a, a)).into_iter().collect();
            for &id in &ids {
                let Some(entity) = self.doc.get(id).copied() else {
                    continue;
                };
                let new = match entity.kind {
                    EntityKind::Point(_) => continue,
                    EntityKind::Line { a, b } => {
                        if m(a) == a && m(b) == b {
                            images.insert(id, id);
                            continue; // lies on the axis
                        }
                        self.doc.add_line(m(a), m(b)).map_err(doc_err)?
                    }
                    EntityKind::Circle { center, radius } => {
                        let c = self.doc.add_circle(m(center), radius).map_err(doc_err)?;
                        // (About a temporary axis its own radius dimension, if any, holds it.)
                        if axis.is_some() {
                            self.relate(Constraint::Equal { a: id, b: c });
                        }
                        c
                    }
                    // A reflection reverses direction: swap the ends to stay counter-clockwise.
                    EntityKind::Arc { center, start, end } => self
                        .doc
                        .add_arc(m(center), m(end), m(start))
                        .map_err(doc_err)?,
                    EntityKind::Ellipse {
                        center,
                        major,
                        minor,
                    } => self
                        .doc
                        .add_ellipse(m(center), m(major), m(minor))
                        .map_err(doc_err)?,
                    EntityKind::EllipseArc {
                        center,
                        major,
                        minor,
                        start,
                        end,
                    } => self
                        .doc
                        .add_ellipse_arc(m(center), m(major), m(minor), m(end), m(start))
                        .map_err(doc_err)?,
                    EntityKind::Bezier { a, c1, c2, b } => self
                        .doc
                        .add_bezier(m(a), m(c1), m(c2), m(b))
                        .map_err(doc_err)?,
                };
                self.doc.copy_look(id, new);
                images.insert(id, new);
                created.push(new);
            }
            let image = |e: EntityId| images.get(&e).or_else(|| map.get(&e)).copied();
            for (cid, c) in &internal {
                let Some(copy) = reflected_relation(*c, &image, pa, u, &reflect) else {
                    continue;
                };
                // (One wholly on the axis is its own image.)
                if copy == *c {
                    continue;
                }
                if let Ok(new) = self.doc.add_constraint(copy) {
                    if let Some(e) = self.doc.expression(*cid) {
                        self.doc.set_expression(new, Some(e.to_owned()));
                    }
                    if self.doc.is_driven(*cid) {
                        let _ = self.doc.set_driven(new, true);
                    }
                }
            }
            for c in squared_relations(&internal, &image, u) {
                let _ = self.doc.add_constraint(c);
            }
            self.copy_fills_onto(|e| images.get(&e).copied(), reflect);
            // (A wall's segment on the axis is its own image: it stays that wall's.)
            let walls = |e: EntityId| images.get(&e).copied().filter(|i| *i != e);
            self.copy_walls_onto(&walls, &reflect, true);
            // (The axis is its own image, but wasn't picked: what is along it isn't copied.)
            let of = |e: EntityId| images.get(&e).copied().filter(|_| picked.contains(&e));
            self.copy_offsets_onto(&picked, &of, true);
            self.copy_groups_onto(|e| images.get(&e).or_else(|| map.get(&e)).copied());
            // Block copies: a new copy on the far side. `mirror` flips the block's x before
            // the turn, so the image's turn is 2θ + 180° − angle for an axis at θ, and a
            // mirrored copy's image comes back unmirrored (#260).
            let theta = u.y.atan2(u.x).to_degrees();
            let mut sides: HashMap<drift_core::InstanceId, drift_core::InstanceId> = HashMap::new();
            for &id in instances {
                let Some(i) = self.doc.instance(id).copied() else {
                    continue;
                };
                let image = drift_core::Instance {
                    at: reflect(i.at),
                    angle: (2.0 * theta + 180.0 - i.angle).rem_euclid(360.0),
                    mirror: !i.mirror,
                    ..i
                };
                let copy = self.doc.add_instance(image).map_err(doc_err)?;
                // (A new copy lands on the current layer: this one keeps the original's.)
                self.doc.set_instance(copy, image).map_err(doc_err)?;
                copies.push(copy);
                sides.insert(id, copy);
            }
            crate::block_dims::add_dimensions(
                &mut self.doc,
                &on_copies,
                &image,
                &|i| sides.get(&i).copied(),
                &|c| reflected_relation(c, &Some, pa, u, &reflect),
                false,
            );
            copied = self.copy_riders(
                riders,
                &|e| images.get(&e).or_else(|| map.get(&e)).copied(),
                &reflect,
            );
            Ok(())
        })();
        self.finish(result, "Mirror")?;
        if apart && self.prefs.auto_relations {
            self.out.inform(format!(
                "Mirrored, but not held symmetric: {}",
                crate::sandbox::SANDBOX
            ));
        }
        Ok((created, copies, copied))
    }

    /// The relations and dimensions wholly among `ids` and their defining points, for a mirror
    /// about a temporary axis to copy (see [`reflected_relation`]).
    fn mirror_relations(&self, ids: &[EntityId]) -> Vec<(ConstraintId, Constraint)> {
        let mut members: BTreeSet<EntityId> = self.doc.defining_points(ids.iter().copied());
        members.extend(ids.iter().copied());
        self.doc
            .constraints()
            .filter(|(_, c)| c.entities().all(|e| members.contains(&e)))
            .map(|(id, c)| (id, *c))
            .collect()
    }

    /// New groups of copies made inside the open transaction, for groups copied whole (`copy`
    /// gives each member's copy): see [`crate::clipboard::copy_groups`].
    pub(crate) fn copy_groups_onto(&mut self, copy: impl Fn(EntityId) -> Option<EntityId>) {
        let groups: Vec<drift_core::Group> = self.doc.groups().map(|(_, g)| g.clone()).collect();
        crate::clipboard::copy_groups(groups, &mut self.doc, copy, true);
    }
}
