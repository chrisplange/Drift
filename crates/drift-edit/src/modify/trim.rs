use std::collections::BTreeSet;
use std::f64::consts::TAU;

use drift_core::{Constraint, ConstraintId, DVec2, EntityId, EntityKind, Shape, tolerance};
use drift_geom::intersect::{self, intersect, intersect_extended};

use super::{ConstraintState, UNMET, invalid};
use crate::editor::{EditError, Editor};

/// Why a whole circle or ellipse crossed in `crossings` places (fewer than two) can't be
/// trimmed, and what to do instead.
fn closed_trim_refusal(shape: &Shape, crossings: usize) -> String {
    let what = match shape {
        Shape::Circle { .. } => "a circle",
        _ => "an ellipse",
    };
    let found = match crossings {
        0 => "nothing crosses it here".to_string(),
        1 => "it's crossed in 1 here".to_string(),
        n => format!("it's crossed in {n} here"),
    };
    format!(
        "{what} must be crossed in two places to trim a piece; {found}. \
         Use Delete to remove it all"
    )
}

/// A crossing this close to a cutting curve's own end (relative to the coordinates' size, at
/// least the crossing tolerance) is at that end: as close as a solved end comes.
const AT_OWN_END: f64 = 1e-7;

/// Where a curve is cut by another one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// Position along the curve (see [`intersect::Param`]).
    pub t: f64,
    pub at: DVec2,
    /// The cutting curve.
    pub other: EntityId,
    /// An existing end point of the cutting curve at the cut, to join instead of adding a
    /// point.
    pub point: Option<EntityId>,
}

/// What [`Editor::trim_by`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrimBy {
    /// How many pieces went.
    pub trimmed: usize,
    /// The new curves trims cut off the far side of trimmed ones (parts of the same shapes).
    pub made: Vec<EntityId>,
    /// Why pieces weren't trimmed, each reason once.
    pub skipped: Vec<String>,
}

/// The inside of a closed shape to trim by, as closed polygons: a point is inside when one
/// of them goes round it. Kept as plain points so that it can be remembered from before a
/// shape was trimmed open, and passed on (a script, the assistant).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Area {
    pub loops: Vec<Vec<DVec2>>,
}

impl Area {
    /// The outlines of `regions` (their holes are inside the outline too).
    pub fn of(regions: &[drift_geom::regions::Region]) -> Self {
        Self {
            loops: regions
                .iter()
                .map(|r| r.outer.polygon(drift_core::tolerance::FLATTEN_MM))
                .collect(),
        }
    }

    pub fn contains(&self, p: DVec2) -> bool {
        self.loops
            .iter()
            .any(|lp| drift_core::polygon::contains(lp, p))
    }
}

/// A circle or a whole ellipse: a curve with no ends.
fn is_closed(shape: &Shape) -> bool {
    match *shape {
        Shape::Circle { .. } => true,
        Shape::Ellipse { sweep, .. } => sweep >= TAU,
        _ => false,
    }
}

/// The curves a trim or an extend cuts against when only some should (AutoCAD's picked
/// cutting edges): shapes by their path, so a shape still counts as a whole after a trim has
/// cut a new piece off one of its sides, and loose curves with the pieces trims made of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CuttingSet {
    pub paths: BTreeSet<drift_core::PathId>,
    pub curves: BTreeSet<EntityId>,
}

impl CuttingSet {
    /// The cutting set of the picked `ids`: None if none of them is a curve.
    pub fn of(doc: &drift_core::Document, ids: impl IntoIterator<Item = EntityId>) -> Option<Self> {
        let mut set = Self::default();
        for id in ids {
            if !doc.get(id).is_some_and(|e| !e.kind.is_point()) {
                continue;
            }
            match doc.path_of(id) {
                Some(p) => set.paths.insert(p),
                None => set.curves.insert(id),
            };
        }
        (!set.paths.is_empty() || !set.curves.is_empty()).then_some(set)
    }

    /// Whether curve `id` cuts.
    pub fn contains(&self, doc: &drift_core::Document, id: EntityId) -> bool {
        self.curves.contains(&id) || doc.path_of(id).is_some_and(|p| self.paths.contains(&p))
    }

    /// The curves that cut, as the document is now.
    pub fn members(&self, doc: &drift_core::Document) -> Vec<EntityId> {
        let mut out: BTreeSet<EntityId> = self
            .curves
            .iter()
            .copied()
            .filter(|c| doc.contains(*c))
            .collect();
        for p in &self.paths {
            out.extend(
                doc.path(*p)
                    .into_iter()
                    .flat_map(|p| p.curves.iter().copied()),
            );
        }
        out.into_iter().collect()
    }
}

/// The part of `shape` between parameters `t0` < `t1` (circles: counter-clockwise from `t0`
/// to `t1`, which may wrap), for previews.
pub fn piece(shape: &Shape, t0: f64, t1: f64) -> Shape {
    match *shape {
        Shape::Line { .. } => Shape::Line {
            a: shape.point_at(t0),
            b: shape.point_at(t1),
        },
        Shape::Circle { center, radius } => Shape::Arc {
            center,
            radius,
            start: t0,
            sweep: (t1 - t0).rem_euclid(TAU).max(tolerance::NONE),
        },
        Shape::Arc {
            center,
            radius,
            start,
            ..
        } => Shape::Arc {
            center,
            radius,
            start: start + t0,
            sweep: t1 - t0,
        },
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => Shape::Ellipse {
            center,
            major,
            minor,
            start: start + t0,
            sweep: if sweep >= TAU {
                (t1 - t0).rem_euclid(TAU).max(tolerance::NONE)
            } else {
                t1 - t0
            },
        },
        Shape::Bezier { p } => Shape::Bezier {
            p: drift_core::shape::bezier_piece(&p, t0, t1),
        },
        Shape::Point(p) => Shape::Point(p),
    }
}

impl Editor {
    /// Points a move can be based on: the selection's defining points and line midpoints.
    pub fn base_candidates(&self, ids: &[EntityId]) -> Vec<DVec2> {
        let mut out: Vec<DVec2> = self
            .doc
            .defining_points(ids.iter().copied())
            .into_iter()
            .filter_map(|p| self.doc.point(p).ok())
            .collect();
        out.extend(ids.iter().filter_map(|id| match self.doc.shape(*id) {
            Some(Shape::Line { a, b }) => Some((a + b) * 0.5),
            _ => None,
        }));
        out
    }

    /// The centroid of several picked things together: of the area, where the curves are one
    /// closed outline, else the middle of their box (what Rotate and Scale turn and scale
    /// about). None for one thing alone, which has a middle or centre of its own.
    pub fn picked_centre(
        &self,
        ids: &[EntityId],
        copies: impl IntoIterator<Item = drift_core::InstanceId>,
    ) -> Option<DVec2> {
        /// The most curves an outline is looked for among.
        const OUTLINE: usize = 256;
        let curves: Vec<Shape> = ids.iter().filter_map(|id| self.curve_shape(*id)).collect();
        let mut things = curves.len();
        let mut bounds = drift_core::Bounds::EMPTY;
        for copy in copies {
            things += 1;
            bounds = bounds.union(self.instance_bounds(copy));
        }
        if things < 2 {
            return None;
        }
        if things == curves.len() && things <= OUTLINE {
            let areas = drift_geom::regions::regions_reusing(&curves, &[]);
            if let [area] = &areas[..]
                && area.outer.curves().len() == things
            {
                return Some(area.centroid);
            }
        }
        for shape in &curves {
            bounds = bounds.union(shape.bounds());
        }
        (!bounds.is_empty()).then(|| bounds.center())
    }

    /// The base point for moving `ids`: a single point is its own base, a line its
    /// midpoint, a circle or arc its centre; otherwise the candidate nearest `near`, the
    /// centroid of all that is picked among them. With `nearest` (mouse drags), always the
    /// candidate nearest where the geometry was grabbed.
    pub fn move_base(&self, ids: &[EntityId], near: DVec2, nearest: bool) -> DVec2 {
        if !nearest && let [id] = ids {
            match self.doc.shape(*id) {
                Some(Shape::Point(p)) => return p,
                Some(Shape::Line { a, b }) => return (a + b) * 0.5,
                Some(
                    Shape::Circle { center, .. }
                    | Shape::Arc { center, .. }
                    | Shape::Ellipse { center, .. },
                ) => return center,
                Some(Shape::Bezier { p }) => return drift_core::shape::bezier_point(&p, 0.5),
                None => {}
            }
        }
        self.base_candidates(ids)
            .into_iter()
            .chain(self.picked_centre(ids, self.selected_instances.iter().copied()))
            .min_by(|a, b| a.distance(near).total_cmp(&b.distance(near)))
            .unwrap_or(near)
    }

    /// The solid curves that bound a region (outline and holes), of the group or block open
    /// for editing if one is.
    pub fn region_curves(&self, region: &drift_geom::regions::Region) -> Vec<EntityId> {
        let edges: Vec<Shape> = std::iter::once(&region.outer)
            .chain(&region.holes)
            .flat_map(|lp| lp.edges.iter().map(|e| e.shape()))
            .collect();
        let bounding = self.fill_edges();
        self.doc
            .iter()
            .filter(|(id, e)| {
                !e.kind.is_point()
                    && (e.style == drift_core::LineKind::Solid || bounding.contains(id))
                    && self.in_scope(*id)
            })
            .filter_map(|(id, _)| Some((id, self.doc.shape(id)?)))
            .filter(|(_, shape)| {
                // The parameter at the curve's end (see `point_at`).
                let end = match *shape {
                    Shape::Line { .. } | Shape::Bezier { .. } => 1.0,
                    Shape::Arc { sweep, .. } | Shape::Ellipse { sweep, .. } => sweep,
                    _ => TAU,
                };
                let tol = self.tol_for(shape) * 1e3;
                // Curves may be split where others cross them: probe a few points.
                [0.2, 0.5, 0.8].iter().any(|f| {
                    let probe = shape.point_at(end * f);
                    edges.iter().any(|e| drift_geom::distance(e, probe) <= tol)
                })
            })
            .map(|(id, _)| id)
            .collect()
    }

    /// Whether a curve is one that cutting or extending `id` passes over: what walls make
    /// (faces, ends, openings), when `id` is a wall's centreline. That ends on the other
    /// wall's centreline instead, where the walls make a tee.
    fn made_by_walls_skipped(&self, id: EntityId) -> impl Fn(EntityId) -> bool + '_ {
        let centre = self.build_at(id).is_some_and(|h| h.centre().is_some());
        move |other| centre && self.build_at(other).is_some_and(|h| h.generated())
    }

    fn curve_shape(&self, id: EntityId) -> Option<Shape> {
        self.doc
            .get(id)
            .filter(|e| !e.kind.is_point())
            .and_then(|_| self.doc.shape(id))
    }

    pub(crate) fn tol_for(&self, shape: &Shape) -> f64 {
        let b = shape.bounds();
        intersect::tolerance(b.min.abs().max(b.max.abs()).max_element())
    }

    /// Where other curves cut curve `id`, in order along it (its own ends excluded).
    pub fn cuts(&self, id: EntityId) -> Vec<Cut> {
        self.cuts_against(id, None)
    }

    /// [`cuts`](Self::cuts), by the curves of `against` only when given (and only by those
    /// of a group or block open for editing).
    pub fn cuts_against(&self, id: EntityId, against: Option<&CuttingSet>) -> Vec<Cut> {
        let Some(shape) = self.curve_shape(id) else {
            return Vec::new();
        };
        let tol = self.tol_for(&shape);
        let own_ends: Vec<DVec2> = self
            .doc
            .get(id)
            .and_then(|e| e.kind.ends())
            .into_iter()
            .flatten()
            .filter_map(|p| self.doc.point(p).ok())
            .collect();
        let mut bounds = shape.bounds();
        bounds.include(bounds.min - DVec2::splat(tol));
        bounds.include(bounds.max + DVec2::splat(tol));
        let mut cuts: Vec<Cut> = Vec::new();
        let scope = self.edit_scope();
        let made = self.made_by_walls_skipped(id);
        for other in self.index.query(bounds) {
            if other == id
                || against.is_some_and(|s| !s.contains(&self.doc, other))
                || scope.as_ref().is_some_and(|s| !s.contains(&other))
                || made(other)
            {
                continue;
            }
            let Some(other_shape) = self.curve_shape(other) else {
                continue;
            };
            for hit in intersect(&shape, &other_shape) {
                let near = tol.max(AT_OWN_END * (1.0 + hit.at.length()));
                if own_ends.iter().any(|e| e.distance(hit.at) <= near) {
                    continue;
                }
                // Numeric hits (ellipses, curves) are a little looser than exact ones.
                let near = tol.max(AT_OWN_END * (1.0 + hit.at.length()));
                let point =
                    self.doc
                        .get(other)
                        .filter(|_| !self.only_follows(other))
                        .and_then(|e| {
                            e.kind.ends().into_iter().flatten().find(|p| {
                                self.doc.point(*p).is_ok_and(|q| q.distance(hit.at) <= near)
                            })
                        });
                if cuts.iter().any(|c| c.at.distance(hit.at) <= near) {
                    continue;
                }
                cuts.push(Cut {
                    t: hit.t[0],
                    at: hit.at,
                    other,
                    point,
                });
            }
        }
        cuts.sort_by(|a, b| a.t.total_cmp(&b.t));
        cuts
    }

    /// The point entity for a cut: an existing end of the cutting curve, or a new point kept
    /// on the cutting curve. Call inside a transaction.
    fn cut_point(&mut self, cut: &Cut) -> EntityId {
        if let Some(p) = cut.point {
            return p;
        }
        let p = self.doc.add_point(cut.at);
        if !self.only_follows(cut.other) {
            self.relate(Constraint::PointOnCurve {
                point: p,
                curve: cut.other,
            });
        }
        p
    }

    /// Where a whole circle or ellipse is crossed when it is crossed in fewer than the two
    /// places a trim needs (none or one), cut by the curves of `against` only when given:
    /// for the Trim tool to show why it can't trim it. None when it can, or isn't closed.
    pub fn too_few_crossings(
        &self,
        id: EntityId,
        against: Option<&CuttingSet>,
    ) -> Option<Vec<DVec2>> {
        let closed = match self.curve_shape(id)? {
            Shape::Circle { .. } => true,
            Shape::Ellipse { sweep, .. } => sweep >= TAU,
            _ => false,
        };
        let cuts = self.cuts_against(id, against);
        (closed && cuts.len() < 2).then(|| cuts.iter().map(|c| c.at).collect())
    }

    /// The piece of curve `id` that trimming at `click` would remove: (start, end)
    /// parameters, or `None` to remove the whole curve, cut by the curves of `against` only
    /// when given. Errors explain why it can't be trimmed there.
    pub fn trim_span_against(
        &self,
        id: EntityId,
        click: DVec2,
        against: Option<&CuttingSet>,
    ) -> Result<(Option<Cut>, Option<Cut>), EditError> {
        let shape = self
            .curve_shape(id)
            .ok_or_else(|| invalid("pick a curve"))?;
        let cuts = self.cuts_against(id, against);
        let tc = drift_geom::param_of(&shape, click);
        let closed = match shape {
            Shape::Circle { .. } => true,
            Shape::Ellipse { sweep, .. } => sweep >= TAU,
            _ => false,
        };
        if closed {
            if cuts.len() < 2 {
                return Err(invalid(closed_trim_refusal(&shape, cuts.len())));
            }
            let lo = cuts
                .iter()
                .rev()
                .find(|c| c.t < tc)
                .or(cuts.last())
                .copied();
            let hi = cuts.iter().find(|c| c.t > tc).or(cuts.first()).copied();
            return Ok((lo, hi));
        }
        let lo = cuts.iter().rev().find(|c| c.t < tc).copied();
        let hi = cuts.iter().find(|c| c.t > tc).copied();
        Ok((lo, hi))
    }

    /// The shape trimming at `click` would remove, for previews, cut by the curves of
    /// `against` only when given.
    pub fn trim_preview_against(
        &self,
        id: EntityId,
        click: DVec2,
        against: Option<&CuttingSet>,
    ) -> Option<Shape> {
        let shape = self.curve_shape(id)?;
        let (lo, hi) = self.trim_span_against(id, click, against).ok()?;
        let end = match shape {
            Shape::Line { .. } | Shape::Bezier { .. } => 1.0,
            Shape::Arc { sweep, .. } => sweep,
            Shape::Ellipse { sweep, .. } if sweep < TAU => sweep,
            _ => 0.0,
        };
        Some(match (lo, hi) {
            (None, None) => shape,
            (lo, hi) => piece(&shape, lo.map_or(0.0, |c| c.t), hi.map_or(end, |c| c.t)),
        })
    }

    /// Remove the piece of curve `id` around `click` between the nearest cutting curves (the
    /// whole curve if nothing cuts it).
    #[cfg(test)]
    pub fn trim_at(&mut self, id: EntityId, click: DVec2) -> Result<(), EditError> {
        self.trim_at_against(id, click, None)
    }

    /// Remove the piece of curve `id` around `click` between the nearest cutting curves (the
    /// whole curve if nothing cuts it), cut by the curves of `against` only when given. When
    /// the trimmed curve is one of them, the piece the trim cuts off its far side is too.
    pub fn trim_at_against(
        &mut self,
        id: EntityId,
        click: DVec2,
        against: Option<&mut CuttingSet>,
    ) -> Result<(), EditError> {
        self.refuse_outside(&[id])?;
        self.refuse_owned(&[id], crate::walls::Op::Cut)?;
        let (lo, hi) = self.trim_span_against(id, click, against.as_deref())?;
        // A cut through a wall's opening is refused (one on the piece that goes goes with it).
        for cut in [lo, hi].into_iter().flatten() {
            self.refuse_opening_cut(id, cut.at, cut.at)?;
        }
        let cutting = against
            .as_deref()
            .is_some_and(|s| s.contains(&self.doc, id));
        let kind = self
            .doc
            .get(id)
            .map(|e| e.kind)
            .ok_or_else(|| invalid("pick a curve"))?;
        let doc_err = |e: drift_core::DocumentError| invalid(e.to_string());
        let before = self.constraint_state();
        self.doc.begin();
        let result = (|| -> Result<(), EditError> {
            match (kind, lo, hi) {
                (_, None, None) => self.doc.delete([id]),
                (EntityKind::Line { a, b }, lo, hi) => match (lo, hi) {
                    (None, Some(h)) => {
                        let p = self.cut_point(&h);
                        self.doc
                            .set_entity_kind(id, EntityKind::Line { a: p, b })
                            .map_err(doc_err)?;
                        self.doc.remove_if_orphaned(a);
                    }
                    (Some(l), None) => {
                        let p = self.cut_point(&l);
                        self.doc
                            .set_entity_kind(id, EntityKind::Line { a, b: p })
                            .map_err(doc_err)?;
                        self.doc.remove_if_orphaned(b);
                    }
                    (Some(l), Some(h)) => {
                        let pl = self.cut_point(&l);
                        let ph = self.cut_point(&h);
                        self.doc
                            .set_entity_kind(id, EntityKind::Line { a, b: pl })
                            .map_err(doc_err)?;
                        let rest = self.doc.add_line(ph, b).map_err(doc_err)?;
                        self.doc.copy_look(id, rest);
                        self.doc.copy_figure(id, rest);
                        self.share_grid(id, rest);
                        self.relate(Constraint::Collinear { a: id, b: rest });
                    }
                    #[expect(
                        clippy::unreachable,
                        reason = "no cut on either side is the outer match's first arm"
                    )]
                    (None, None) => unreachable!(),
                },
                (EntityKind::Arc { center, start, end }, lo, hi) => match (lo, hi) {
                    (None, Some(h)) => {
                        let p = self.cut_point(&h);
                        self.doc
                            .set_entity_kind(
                                id,
                                EntityKind::Arc {
                                    center,
                                    start: p,
                                    end,
                                },
                            )
                            .map_err(doc_err)?;
                        self.doc.remove_if_orphaned(start);
                    }
                    (Some(l), None) => {
                        let p = self.cut_point(&l);
                        self.doc
                            .set_entity_kind(
                                id,
                                EntityKind::Arc {
                                    center,
                                    start,
                                    end: p,
                                },
                            )
                            .map_err(doc_err)?;
                        self.doc.remove_if_orphaned(end);
                    }
                    (Some(l), Some(h)) => {
                        let pl = self.cut_point(&l);
                        let ph = self.cut_point(&h);
                        self.doc
                            .set_entity_kind(
                                id,
                                EntityKind::Arc {
                                    center,
                                    start,
                                    end: pl,
                                },
                            )
                            .map_err(doc_err)?;
                        let rest = self.doc.add_arc(center, ph, end).map_err(doc_err)?;
                        self.doc.copy_look(id, rest);
                        self.doc.copy_figure(id, rest);
                        self.relate(Constraint::Equal { a: id, b: rest });
                    }
                    #[expect(
                        clippy::unreachable,
                        reason = "no cut on either side is the outer match's first arm"
                    )]
                    (None, None) => unreachable!(),
                },
                (EntityKind::Circle { center, .. }, Some(l), Some(h)) => {
                    let pl = self.cut_point(&l);
                    let ph = self.cut_point(&h);
                    // What remains runs counter-clockwise from the cut after the click round
                    // to the cut before it.
                    self.doc
                        .set_entity_kind(
                            id,
                            EntityKind::Arc {
                                center,
                                start: ph,
                                end: pl,
                            },
                        )
                        .map_err(doc_err)?;
                }
                (
                    EntityKind::Ellipse {
                        center,
                        major,
                        minor,
                    },
                    Some(l),
                    Some(h),
                ) => {
                    let pl = self.cut_point(&l);
                    let ph = self.cut_point(&h);
                    // As for a circle: what remains runs counter-clockwise from the cut
                    // after the click round to the cut before it.
                    self.doc
                        .set_entity_kind(
                            id,
                            EntityKind::EllipseArc {
                                center,
                                major,
                                minor,
                                start: ph,
                                end: pl,
                            },
                        )
                        .map_err(doc_err)?;
                }
                (
                    EntityKind::EllipseArc {
                        center,
                        major,
                        minor,
                        start,
                        end,
                    },
                    lo,
                    hi,
                ) => {
                    let arc = |start, end| EntityKind::EllipseArc {
                        center,
                        major,
                        minor,
                        start,
                        end,
                    };
                    match (lo, hi) {
                        (None, Some(h)) => {
                            let p = self.cut_point(&h);
                            self.doc.set_entity_kind(id, arc(p, end)).map_err(doc_err)?;
                            self.doc.remove_if_orphaned(start);
                        }
                        (Some(l), None) => {
                            let p = self.cut_point(&l);
                            self.doc
                                .set_entity_kind(id, arc(start, p))
                                .map_err(doc_err)?;
                            self.doc.remove_if_orphaned(end);
                        }
                        (Some(l), Some(h)) => {
                            let pl = self.cut_point(&l);
                            let ph = self.cut_point(&h);
                            self.doc
                                .set_entity_kind(id, arc(start, pl))
                                .map_err(doc_err)?;
                            // The other piece shares the centre and axes: one ellipse still.
                            let rest = self
                                .doc
                                .add_ellipse_arc(center, major, minor, ph, end)
                                .map_err(doc_err)?;
                            self.doc.copy_look(id, rest);
                            self.doc.copy_figure(id, rest);
                        }
                        #[expect(
                            clippy::unreachable,
                            reason = "no cut on either side is the outer match's first arm"
                        )]
                        (None, None) => unreachable!(),
                    }
                }
                (EntityKind::Bezier { a, c1, c2, b }, lo, hi) => {
                    let Some(Shape::Bezier { p: whole }) = self.doc.shape(id) else {
                        return Err(invalid("nothing to trim here"));
                    };
                    let part = |t0: f64, t1: f64| drift_core::shape::bezier_piece(&whole, t0, t1);
                    match (lo, hi) {
                        (None, Some(h)) => {
                            // Keep the far part: its handles shrink along their own lines,
                            // so a smooth join at the far end stays smooth.
                            let q = part(h.t, 1.0);
                            let p = self.cut_point(&h);
                            self.forget_smooth(a, c1);
                            self.doc.set_point(c1, q[1]).map_err(doc_err)?;
                            self.doc.set_point(c2, q[2]).map_err(doc_err)?;
                            self.doc
                                .set_entity_kind(id, EntityKind::Bezier { a: p, c1, c2, b })
                                .map_err(doc_err)?;
                            self.doc.remove_if_orphaned(a);
                        }
                        (Some(l), None) => {
                            let q = part(0.0, l.t);
                            let p = self.cut_point(&l);
                            self.forget_smooth(b, c2);
                            self.doc.set_point(c1, q[1]).map_err(doc_err)?;
                            self.doc.set_point(c2, q[2]).map_err(doc_err)?;
                            self.doc
                                .set_entity_kind(id, EntityKind::Bezier { a, c1, c2, b: p })
                                .map_err(doc_err)?;
                            self.doc.remove_if_orphaned(b);
                        }
                        (Some(l), Some(h)) => {
                            // Two pieces: each keeps the handle at its original end and
                            // gets a new one at its cut.
                            let (first, second) = (part(0.0, l.t), part(h.t, 1.0));
                            let pl = self.cut_point(&l);
                            let ph = self.cut_point(&h);
                            self.doc.set_point(c1, first[1]).map_err(doc_err)?;
                            let c2_first = self.doc.add_point(first[2]);
                            self.doc
                                .set_entity_kind(
                                    id,
                                    EntityKind::Bezier {
                                        a,
                                        c1,
                                        c2: c2_first,
                                        b: pl,
                                    },
                                )
                                .map_err(doc_err)?;
                            let c1_second = self.doc.add_point(second[1]);
                            self.doc.set_point(c2, second[2]).map_err(doc_err)?;
                            let rest =
                                self.doc.add_bezier(ph, c1_second, c2, b).map_err(doc_err)?;
                            self.doc.copy_look(id, rest);
                            self.doc.copy_figure(id, rest);
                        }
                        #[expect(
                            clippy::unreachable,
                            reason = "no cut on either side is the outer match's first arm"
                        )]
                        (None, None) => unreachable!(),
                    }
                }
                _ => return Err(invalid("nothing to trim here")),
            }
            Ok(())
        })();
        // Trimming one shape against another joins what is left of both into one figure
        // where the trim joins them: the trimmed end taking a cutting curve's end point
        // (#439). A cut held on the middle of a curve joins nothing yet, and nor does a
        // cut by a curve of another kind (a construction line).
        if result.is_ok() {
            let style = self.doc.get(id).map(|e| e.style);
            let mut joined: Vec<EntityId> = vec![id];
            joined.extend(
                lo.iter()
                    .chain(hi.iter())
                    .filter(|c| c.point.is_some())
                    .filter(|c| self.doc.get(c.other).map(|e| e.style) == style)
                    .map(|c| c.other),
            );
            if joined.len() > 1 {
                self.doc.join_figures(&joined);
            }
        }
        // (The far piece is a new curve: it cuts as the one it came from did.)
        if cutting
            && result.is_ok()
            && let Some(set) = against
        {
            for c in self.doc.created_in_transaction() {
                if self.doc.get(c).is_some_and(|e| !e.kind.is_point()) {
                    set.curves.insert(c);
                }
            }
        }
        self.finish_reshape(result, "Trim", &before)
    }

    /// The curves among `ids`, with the rest of the shapes they are in: a path's curves, or,
    /// for a curve in no path, the closed loop of such curves it is in through shared end
    /// points (four lines drawn as a rectangle).
    pub fn shape_curves(&self, ids: &[EntityId]) -> Vec<EntityId> {
        let mut out: BTreeSet<EntityId> = BTreeSet::new();
        for &c in ids {
            if !self.doc.get(c).is_some_and(|e| !e.kind.is_point()) {
                continue;
            }
            match self.doc.path_of(c).and_then(|p| self.doc.path(p)) {
                Some(p) => out.extend(p.curves.iter().copied()),
                None => {
                    let loose = |k: EntityId| self.doc.path_of(k).is_none().then_some(0);
                    match self.chain_from(c, &loose) {
                        (chain, true) => out.extend(chain),
                        _ => {
                            out.insert(c);
                        }
                    }
                }
            }
        }
        out.into_iter().collect()
    }

    /// The inside of the closed shape the curves `curves` make, if they make one: what
    /// [`trim_by`](Self::trim_by) tells inside from outside by.
    pub fn closed_area(&self, curves: &[EntityId]) -> Option<Area> {
        let shapes: Vec<Shape> = curves.iter().filter_map(|c| self.curve_shape(*c)).collect();
        let regions = drift_geom::regions::regions(&shapes);
        (!regions.is_empty()).then(|| Area::of(&regions))
    }

    /// Remove the pieces of the curves `what` (and the rest of their shapes) that lie inside
    /// `area` (the closed shape the curves `by` made, see
    /// [`closed_area`](Self::closed_area)), or outside, cut only by the curves `by`: a trim
    /// at each piece, as one undo step. A piece between two cuts lies wholly on one side, so
    /// its midpoint says which; a piece along the outline stays. The area is given rather
    /// than found from `by`, so that a shape trimmed open a moment ago (the first half of a
    /// union) still has its inside.
    pub fn trim_by(
        &mut self,
        what: &[EntityId],
        by: &[EntityId],
        area: &Area,
        inside: bool,
    ) -> Result<TrimBy, EditError> {
        let outline: Vec<Shape> = by.iter().filter_map(|c| self.curve_shape(*c)).collect();
        let mut against = CuttingSet::of(&self.doc, by.iter().copied())
            .ok_or_else(|| invalid("there is nothing to trim by"))?;
        // What is trimmed: the curves and the rest of the shapes they are in.
        let mut todo: BTreeSet<EntityId> = self.shape_curves(what).into_iter().collect();
        todo.retain(|c| !against.contains(&self.doc, *c));
        if todo.is_empty() {
            return Err(invalid("nothing to trim: those are the shape's own curves"));
        }
        let before = self.history.recorded();
        let mut out = TrimBy::default();
        // Pieces a trim refused, so they aren't tried again.
        let mut refused: Vec<(EntityId, DVec2)> = Vec::new();
        for _ in 0..10_000 {
            let next = todo
                .iter()
                .copied()
                .filter(|c| self.doc.contains(*c))
                .find_map(|c| {
                    self.unwanted_piece(c, &against, &outline, area, inside, &refused)
                        .map(|at| (c, at))
                });
            let Some((c, at)) = next else {
                break;
            };
            let curves_before: BTreeSet<EntityId> = self.curve_ids();
            let whole = self.cuts_against(c, Some(&against)).len() < 2
                && matches!(self.curve_shape(c), Some(s) if is_closed(&s));
            let result = if whole {
                // A circle or whole ellipse no curve of the shape crosses: all of it goes.
                self.doc.begin();
                self.delete_curves([c]);
                if self.commit("Trim") {
                    Ok(())
                } else {
                    Err(EditError::Conflict)
                }
            } else {
                self.trim_at_against(c, at, Some(&mut against))
            };
            match result {
                Ok(()) => {
                    out.trimmed += 1;
                    // The pieces trims cut off the far side are new curves of the same shapes.
                    let made: Vec<EntityId> = self
                        .curve_ids()
                        .difference(&curves_before)
                        .copied()
                        .collect();
                    todo.extend(&made);
                    out.made.extend(made);
                }
                Err(e) => {
                    refused.push((c, at));
                    let why = e.to_string();
                    if !out.skipped.contains(&why) {
                        out.skipped.push(why);
                    }
                }
            }
        }
        let n = (self.history.recorded() - before) as usize;
        if n > 1 {
            self.history.squash_last(n, "Trim");
        }
        out.made.retain(|c| self.doc.contains(*c));
        Ok(out)
    }

    /// The curves in the document.
    pub(crate) fn curve_ids(&self) -> BTreeSet<EntityId> {
        self.doc
            .iter()
            .filter(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id)
            .collect()
    }

    /// A point on a piece of curve `c` between its cuts by `against` that lies on the side
    /// to go (inside `area` if `inside`), not along `outline` and not `refused` already.
    fn unwanted_piece(
        &self,
        c: EntityId,
        against: &CuttingSet,
        outline: &[Shape],
        area: &Area,
        inside: bool,
        refused: &[(EntityId, DVec2)],
    ) -> Option<DVec2> {
        let shape = self.curve_shape(c)?;
        let tol = self.tol_for(&shape) * 1e3;
        let cuts: Vec<f64> = self
            .cuts_against(c, Some(against))
            .iter()
            .map(|k| k.t)
            .collect();
        // The middle of each piece, as a parameter.
        let middles: Vec<f64> = if is_closed(&shape) {
            if cuts.len() < 2 {
                vec![std::f64::consts::PI]
            } else {
                (0..cuts.len())
                    .map(|i| {
                        let (t0, mut t1) = (cuts[i], cuts[(i + 1) % cuts.len()]);
                        if t1 <= t0 {
                            t1 += TAU;
                        }
                        (t0 + t1) / 2.0
                    })
                    .collect()
            }
        } else {
            let end = match shape {
                Shape::Arc { sweep, .. } | Shape::Ellipse { sweep, .. } => sweep,
                _ => 1.0,
            };
            let mut stops = vec![0.0];
            stops.extend(cuts);
            stops.push(end);
            stops.windows(2).map(|w| (w[0] + w[1]) / 2.0).collect()
        };
        middles.into_iter().map(|t| shape.point_at(t)).find(|&m| {
            let along = outline.iter().any(|o| drift_geom::distance(o, m) <= tol);
            !along
                && area.contains(m) == inside
                && !refused
                    .iter()
                    .any(|(r, at)| *r == c && at.distance(m) <= tol)
        })
    }

    /// Drop the smooth-join relation holding `handle` in line through `end`: the curve no
    /// longer ends there once that end is trimmed away.
    fn forget_smooth(&mut self, end: EntityId, handle: EntityId) {
        let gone: Vec<ConstraintId> = self
            .doc
            .constraints()
            .filter(|(_, c)| {
                matches!(c, Constraint::Smooth { point, a, b }
                    if *point == end && (*a == handle || *b == handle))
            })
            .map(|(id, _)| id)
            .collect();
        for id in gone {
            self.doc.remove_constraint(id);
        }
    }

    /// Roll back on error, or solve and commit (reporting conflicts).
    /// The constraints there are, and those the geometry doesn't meet already: what
    /// [`Editor::finish_reshape`] compares with.
    pub(super) fn constraint_state(&self) -> ConstraintState {
        ConstraintState {
            all: self.doc.constraints().map(|(id, _)| id).collect(),
            unmet: drift_solver::unmet_with(&self.doc, UNMET, self.lowering().as_deref()),
            tips: self.curve_tips(),
        }
    }

    /// Commit a change to curves' extent (a trim, an extension, a split, a fillet or a
    /// chamfer). Relations it no longer meets as drawn, such as a trimmed line's equal
    /// length to another or a midpoint, come off, rather than the solve pulling the rest of
    /// the drawing round to meet them; the notice says which. A dimension or a fix it no
    /// longer meets refuses the change instead.
    pub(super) fn finish_reshape(
        &mut self,
        result: Result<(), EditError>,
        label: &str,
        before: &ConstraintState,
    ) -> Result<(), EditError> {
        let mut freed: Vec<&'static str> = Vec::new();
        let result = result.and_then(|()| {
            let broken: Vec<(ConstraintId, Constraint)> =
                drift_solver::unmet_with(&self.doc, UNMET, self.lowering().as_deref())
                    .into_iter()
                    .filter(|id| before.all.contains(id) && !before.unmet.contains(id))
                    .filter(|id| !self.doc.is_driven(*id))
                    .filter_map(|id| Some((id, *self.doc.constraint(id)?)))
                    .collect();
            if let Some((_, c)) = broken
                .iter()
                .find(|(_, c)| c.is_dimension() || c.is_point_fix())
            {
                return Err(invalid(format!(
                    "a {} holds it as it is",
                    c.type_name().to_lowercase()
                )));
            }
            for (id, c) in broken {
                self.doc.remove_constraint(id);
                freed.push(c.type_name());
            }
            // A leader tip on a reshaped curve stays where it was in the drawing.
            self.keep_curve_tips(&before.tips);
            Ok(())
        });
        self.finish(result, label)?;
        if !freed.is_empty() {
            freed.sort_unstable();
            let mut names: Vec<String> = Vec::new();
            for name in &freed {
                let n = freed.iter().filter(|f| *f == name).count();
                let named = if n > 1 {
                    format!("{name} ×{n}")
                } else {
                    (*name).to_string()
                };
                if !names.contains(&named) {
                    names.push(named);
                }
            }
            self.out.inform(format!(
                "{label} took off {} that no longer held: {}",
                if freed.len() == 1 {
                    "a relation"
                } else {
                    "relations"
                },
                names.join(", ")
            ));
        }
        Ok(())
    }

    pub(super) fn finish(
        &mut self,
        result: Result<(), EditError>,
        label: &str,
    ) -> Result<(), EditError> {
        match result {
            Err(e) => {
                self.doc.rollback();
                self.sync();
                Err(e)
            }
            Ok(()) => {
                if self.commit(label) {
                    Ok(())
                } else {
                    Err(EditError::Conflict)
                }
            }
        }
    }

    /// Where extending the end of curve `id` nearest `click` would reach: (end point, the
    /// hit, the curve it meets, an existing end point there), reaching only the curves of
    /// `against` when given.
    pub fn extend_target_against(
        &self,
        id: EntityId,
        click: DVec2,
        against: Option<&CuttingSet>,
    ) -> Result<(EntityId, DVec2, EntityId, Option<EntityId>), EditError> {
        let shape = self
            .curve_shape(id)
            .ok_or_else(|| invalid("pick a line or arc"))?;
        let kind = self
            .doc
            .get(id)
            .map(|e| e.kind)
            .ok_or_else(|| invalid("pick a line or arc"))?;
        let (first, last) = match kind {
            EntityKind::Line { a, b } => (a, b),
            EntityKind::Arc { start, end, .. } => (start, end),
            _ => return Err(invalid("only lines and arcs can be extended")),
        };
        let (p0, p1) = (
            self.doc.point(first).unwrap_or_default(),
            self.doc.point(last).unwrap_or_default(),
        );
        let at_end = click.distance(p1) < click.distance(p0);
        let end_point = if at_end { last } else { first };
        let tol = self.tol_for(&shape);
        // The extended arc is its full circle, whose hits are angles from +x.
        let (start, sweep) = match shape {
            Shape::Arc { start, sweep, .. } => (start, sweep),
            _ => (0.0, 1.0),
        };
        let mut best: Option<(f64, DVec2, EntityId)> = None;
        // (Every curve, not the index's near ones: an extension can reach any distance. Only
        // those of a group or block open for editing.)
        let scope = self.edit_scope();
        let made = self.made_by_walls_skipped(id);
        for (other, _) in self.doc.iter() {
            if other == id
                || against.is_some_and(|s| !s.contains(&self.doc, other))
                || scope.as_ref().is_some_and(|s| !s.contains(&other))
                || made(other)
            {
                continue;
            }
            let Some(other_shape) = self.curve_shape(other) else {
                continue;
            };
            for hit in intersect_extended(&shape, &other_shape) {
                // How far beyond the chosen end the hit is (in parameter units).
                let t = match shape {
                    Shape::Line { .. } => hit.t[0],
                    _ => (hit.t[0] - start).rem_euclid(TAU),
                };
                let beyond = match (shape, at_end) {
                    (Shape::Line { .. }, true) => t - 1.0,
                    (Shape::Line { .. }, false) => -t,
                    (_, true) => t - sweep,
                    (_, false) => {
                        if t > sweep {
                            TAU - t
                        } else {
                            -1.0
                        }
                    }
                };
                let gap = hit.at.distance(if at_end { p1 } else { p0 });
                if beyond > 0.0 && gap > tol && best.is_none_or(|(b, ..)| beyond < b) {
                    best = Some((beyond, hit.at, other));
                }
            }
        }
        let (_, at, other) = best.ok_or_else(|| invalid("nothing to extend to"))?;
        let existing = self
            .doc
            .get(other)
            .filter(|_| !self.only_follows(other))
            .and_then(|e| {
                let ends: Vec<EntityId> = match e.kind {
                    EntityKind::Line { a, b } => vec![a, b],
                    EntityKind::Arc { start, end, .. } => vec![start, end],
                    _ => Vec::new(),
                };
                ends.into_iter()
                    .find(|p| self.doc.point(*p).is_ok_and(|q| q.distance(at) <= tol))
            });
        Ok((end_point, at, other, existing))
    }

    /// Extend the end of curve `id` nearest `click` to the next curve it would meet.
    #[cfg(test)]
    pub fn extend_at(&mut self, id: EntityId, click: DVec2) -> Result<(), EditError> {
        self.extend_at_against(id, click, None)
    }

    /// Extend the end of curve `id` nearest `click` to the next curve it would meet, reaching
    /// only the curves of `against` when given.
    pub fn extend_at_against(
        &mut self,
        id: EntityId,
        click: DVec2,
        against: Option<&CuttingSet>,
    ) -> Result<(), EditError> {
        self.refuse_outside(&[id])?;
        self.refuse_owned(&[id], crate::walls::Op::Cut)?;
        let (end, at, other, existing) = self.extend_target_against(id, click, against)?;
        if self.doc.users_of(end).count() > 1 {
            return Err(invalid("that end is connected to other geometry"));
        }
        let before = self.constraint_state();
        self.doc.begin();
        let result = (|| -> Result<(), EditError> {
            let doc_err = |e: drift_core::DocumentError| invalid(e.to_string());
            self.doc.set_point(end, at).map_err(doc_err)?;
            self.doc.normalize_arcs_using(&BTreeSet::from([end]));
            // (A wall reaching the sketch, or the sketch a wall, only stops there: #313.)
            let apart = self.is_build(id) != self.is_build(other) || self.only_follows(other);
            match existing {
                _ if apart => {}
                Some(q) => self.doc.merge_points(end, q).map_err(doc_err)?,
                None => {
                    self.relate(Constraint::PointOnCurve {
                        point: end,
                        curve: other,
                    });
                }
            }
            Ok(())
        })();
        self.finish_reshape(result, "Extend", &before)
    }

    /// Cut a curve in two at the point nearest `at`, keeping the pieces on the original
    /// path: lines stay collinear, arcs keep their circle, elliptical arcs their ellipse,
    /// and pen curves join smoothly. A circle or whole ellipse, which has no ends, is cut
    /// into two halves: at the point and opposite it. Returns the point at the cut.
    pub fn split_at(&mut self, id: EntityId, at: DVec2) -> Result<EntityId, EditError> {
        self.refuse_outside(&[id])?;
        self.refuse_owned(&[id], crate::walls::Op::Cut)?;
        let shape = self
            .curve_shape(id)
            .ok_or_else(|| invalid("pick a curve"))?;
        let kind = self
            .doc
            .get(id)
            .map(|e| e.kind)
            .ok_or_else(|| invalid("pick a curve"))?;
        let t = drift_geom::param_of(&shape, at);
        let p = shape.point_at(t);
        let tol = self.tol_for(&shape);
        let near_end = kind.ends().into_iter().flatten().any(|e| {
            self.doc
                .point(e)
                .is_ok_and(|q| q.distance(p) <= tol.max(tolerance::TINY_MM))
        });
        if near_end {
            return Err(invalid("that's an end already"));
        }
        self.refuse_opening_cut(id, p, p)?;
        let doc_err = |e: drift_core::DocumentError| invalid(e.to_string());
        let before = self.constraint_state();
        self.doc.begin();
        let m = self.doc.add_point(p);
        let result = (|| -> Result<(), EditError> {
            match kind {
                EntityKind::Line { a, b } => {
                    self.doc
                        .set_entity_kind(id, EntityKind::Line { a, b: m })
                        .map_err(doc_err)?;
                    let rest = self.doc.add_line(m, b).map_err(doc_err)?;
                    self.doc.copy_look(id, rest);
                    self.doc.copy_figure(id, rest);
                    self.share_grid(id, rest);
                    self.relate(Constraint::Collinear { a: id, b: rest });
                }
                EntityKind::Arc { center, start, end } => {
                    self.doc
                        .set_entity_kind(
                            id,
                            EntityKind::Arc {
                                center,
                                start,
                                end: m,
                            },
                        )
                        .map_err(doc_err)?;
                    let rest = self.doc.add_arc(center, m, end).map_err(doc_err)?;
                    self.doc.copy_look(id, rest);
                    self.doc.copy_figure(id, rest);
                    self.relate(Constraint::Equal { a: id, b: rest });
                }
                EntityKind::Circle { center, .. } => {
                    // Two half circles on the one centre.
                    let far = self.doc.add_point(shape.point_at(t + TAU / 2.0));
                    self.doc
                        .set_entity_kind(
                            id,
                            EntityKind::Arc {
                                center,
                                start: m,
                                end: far,
                            },
                        )
                        .map_err(doc_err)?;
                    let rest = self.doc.add_arc(center, far, m).map_err(doc_err)?;
                    self.doc.copy_look(id, rest);
                    self.doc.copy_figure(id, rest);
                    self.relate(Constraint::Equal { a: id, b: rest });
                }
                EntityKind::Ellipse {
                    center,
                    major,
                    minor,
                } => {
                    // Two halves sharing the centre and axes: one ellipse still.
                    let far = self.doc.add_point(shape.point_at(t + TAU / 2.0));
                    self.doc
                        .set_entity_kind(
                            id,
                            EntityKind::EllipseArc {
                                center,
                                major,
                                minor,
                                start: m,
                                end: far,
                            },
                        )
                        .map_err(doc_err)?;
                    let rest = self
                        .doc
                        .add_ellipse_arc(center, major, minor, far, m)
                        .map_err(doc_err)?;
                    self.doc.copy_look(id, rest);
                    self.doc.copy_figure(id, rest);
                }
                EntityKind::EllipseArc {
                    center,
                    major,
                    minor,
                    start,
                    end,
                } => {
                    self.doc
                        .set_entity_kind(
                            id,
                            EntityKind::EllipseArc {
                                center,
                                major,
                                minor,
                                start,
                                end: m,
                            },
                        )
                        .map_err(doc_err)?;
                    let rest = self
                        .doc
                        .add_ellipse_arc(center, major, minor, m, end)
                        .map_err(doc_err)?;
                    self.doc.copy_look(id, rest);
                    self.doc.copy_figure(id, rest);
                }
                EntityKind::Bezier { a, c1, c2, b } => {
                    let Some(Shape::Bezier { p: whole }) = self.doc.shape(id) else {
                        return Err(invalid("nothing to split here"));
                    };
                    // Each piece keeps the handle at its original end (shortened along its
                    // own line, so a smooth join there stays smooth) and gets a new one at
                    // the cut; the two new handles are kept in line, so the path stays
                    // smooth through the cut.
                    let first = drift_core::shape::bezier_piece(&whole, 0.0, t);
                    let second = drift_core::shape::bezier_piece(&whole, t, 1.0);
                    self.doc.set_point(c1, first[1]).map_err(doc_err)?;
                    let before = self.doc.add_point(first[2]);
                    self.doc
                        .set_entity_kind(
                            id,
                            EntityKind::Bezier {
                                a,
                                c1,
                                c2: before,
                                b: m,
                            },
                        )
                        .map_err(doc_err)?;
                    let after = self.doc.add_point(second[1]);
                    self.doc.set_point(c2, second[2]).map_err(doc_err)?;
                    let rest = self.doc.add_bezier(m, after, c2, b).map_err(doc_err)?;
                    self.doc.copy_look(id, rest);
                    self.doc.copy_figure(id, rest);
                    self.relate(Constraint::Smooth {
                        point: m,
                        a: before,
                        b: after,
                    });
                }
                // (curve_shape gave a curve: the check above.)
                EntityKind::Point(_) => return Err(invalid("pick a curve")),
            }
            Ok(())
        })();
        self.finish_reshape(result, "Split", &before)?;
        Ok(m)
    }
}
