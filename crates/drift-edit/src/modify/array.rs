use std::collections::{BTreeMap, BTreeSet};

use drift_core::{
    Constraint, ConstraintId, DVec2, EntityId, EntityKind, Shape, Step, Steps, tolerance,
};

use super::invalid;
use crate::editor::{EditError, Editor};

/// What a pattern made: the new curves, the new block copies, and the copies of the picked
/// texts and notes.
pub type Arrayed = (
    Vec<EntityId>,
    Vec<drift_core::InstanceId>,
    (Vec<drift_core::TextId>, Vec<drift_core::AnnotationId>),
);

impl Editor {
    /// Copies of entities moved by `transform` (applied `count` times, 1..=count), with the
    /// relations among them copied (orientation-dependent ones only if `keep_orientation`),
    /// and of the block copies `instances`: at step k a new copy of the same block, its
    /// insertion point moved by `transform` and turned `turn(k)` degrees more (#311); and of
    /// the picked texts and notes `riders`, moved or turned as far at each step (#327).
    #[allow(clippy::type_complexity, clippy::too_many_arguments)]
    fn array(
        &mut self,
        ids: &[EntityId],
        instances: &[drift_core::InstanceId],
        riders: &crate::picks::Riders,
        copies: usize,
        transform: impl Fn(usize, DVec2) -> DVec2,
        turn: impl Fn(usize) -> f64,
        keep_orientation: bool,
        label: &str,
    ) -> Result<Arrayed, EditError> {
        if ids.is_empty() && instances.is_empty() && riders.is_empty() {
            return Err(invalid("select geometry to array first"));
        }
        if copies == 0 {
            return Err(invalid("the count must be at least 2"));
        }
        // (Walls' faces aren't copied: the walls are, and make them again; an offset whose
        // source is patterned too is patterned as an offset, otherwise its pieces are plain.)
        let picked: BTreeSet<EntityId> = ids.iter().copied().collect();
        let (_, generated) = self.copied_as_records(&picked);
        let ids: Vec<EntityId> = ids
            .iter()
            .copied()
            .filter(|id| !generated.contains(id))
            .collect();
        let ids = ids.as_slice();
        let points = self.doc.defining_points(ids.iter().copied());
        let mut members: BTreeSet<EntityId> = points.clone();
        members.extend(ids.iter().copied());
        let internal: Vec<(ConstraintId, Constraint)> = self
            .doc
            .constraints()
            .filter(|(_, c)| c.entities().all(|e| members.contains(&e)))
            .filter(|(_, c)| !c.is_point_fix())
            .filter(|(_, c)| keep_orientation || !c.is_orientation_dependent())
            .map(|(id, c)| (id, *c))
            .collect();
        let on_copies = crate::block_dims::dimensions_on(&self.doc, instances);
        let doc_err = |e: drift_core::DocumentError| invalid(e.to_string());
        self.doc.begin();
        let mut created = Vec::new();
        let mut placed = Vec::new();
        let (mut texts, mut notes) = (Vec::new(), Vec::new());
        let result = (|| -> Result<(), EditError> {
            for k in 1..=copies {
                let mut map: BTreeMap<EntityId, EntityId> = BTreeMap::new();
                for &p in &points {
                    let at = self.doc.point(p).map_err(doc_err)?;
                    map.insert(p, self.doc.add_point(transform(k, at)));
                }
                for &id in &members {
                    let Some(entity) = self.doc.get(id).copied() else {
                        continue;
                    };
                    let m = |p: EntityId| map[&p];
                    let new = match entity.kind {
                        EntityKind::Point(_) => continue,
                        EntityKind::Line { a, b } => self.doc.add_line(m(a), m(b)),
                        EntityKind::Circle { center, radius } => {
                            self.doc.add_circle(m(center), radius)
                        }
                        EntityKind::Arc { center, start, end } => {
                            self.doc.add_arc(m(center), m(start), m(end))
                        }
                        EntityKind::Ellipse {
                            center,
                            major,
                            minor,
                        } => self.doc.add_ellipse(m(center), m(major), m(minor)),
                        EntityKind::EllipseArc {
                            center,
                            major,
                            minor,
                            start,
                            end,
                        } => self.doc.add_ellipse_arc(
                            m(center),
                            m(major),
                            m(minor),
                            m(start),
                            m(end),
                        ),
                        EntityKind::Bezier { a, c1, c2, b } => {
                            self.doc.add_bezier(m(a), m(c1), m(c2), m(b))
                        }
                    }
                    .map_err(doc_err)?;
                    self.doc.copy_look(id, new);
                    map.insert(id, new);
                    created.push(new);
                }
                for &(cid, c) in &internal {
                    let copy = c.map_entities(|e| map.get(&e).copied().unwrap_or(e));
                    if let Ok(new) = self.doc.add_constraint(copy) {
                        if let Some(p) = self.doc.placement(cid) {
                            let _ = self.doc.set_placement(new, p);
                        }
                        for (end, s) in self.doc.extension_starts(cid).into_iter().enumerate() {
                            let _ = self.doc.set_extension_start(new, end, s);
                        }
                        let _ = self.doc.set_label_spot(new, self.doc.label_spot(cid));
                        if let Some(e) = self.doc.expression(cid) {
                            self.doc.set_expression(new, Some(e.to_owned()));
                        }
                        if self.doc.is_driven(cid) {
                            let _ = self.doc.set_driven(new, true);
                        }
                    }
                }
                self.copy_fills_onto(|e| map.get(&e).copied(), |p| transform(k, p));
                self.copy_walls_onto(&|e| map.get(&e).copied(), &|p| transform(k, p), false);
                self.copy_offsets_onto(&picked, &|e| map.get(&e).copied(), false);
                self.copy_groups_onto(|e| map.get(&e).copied());
                let mut steps: BTreeMap<drift_core::InstanceId, drift_core::InstanceId> =
                    BTreeMap::new();
                for &id in instances {
                    let Some(i) = self.doc.instance(id).copied() else {
                        continue;
                    };
                    let step = drift_core::Instance {
                        at: transform(k, i.at),
                        angle: (i.angle + turn(k)).rem_euclid(360.0),
                        ..i
                    };
                    let copy = self.doc.add_instance(step).map_err(doc_err)?;
                    // (A new copy lands on the current layer: this one keeps the original's.)
                    self.doc.set_instance(copy, step).map_err(doc_err)?;
                    placed.push(copy);
                    steps.insert(id, copy);
                }
                crate::block_dims::add_dimensions(
                    &mut self.doc,
                    &on_copies,
                    &|e| map.get(&e).copied(),
                    &|i| steps.get(&i).copied(),
                    &|c| (keep_orientation || !c.is_orientation_dependent()).then_some(c),
                    true,
                );
                // Texts and notes picked with it: a copy at this step, on this step's copies
                // of what a note points at (#327).
                let (t, n) =
                    self.copy_riders(riders, &|e| map.get(&e).copied(), &|p| transform(k, p));
                texts.extend(t);
                notes.extend(n);
            }
            Ok(())
        })();
        self.finish(result, label)?;
        Ok((created, placed, (texts, notes)))
    }

    /// `count` instances (the original plus copies) spaced by `step`.
    pub fn linear_array(
        &mut self,
        ids: &[EntityId],
        count: usize,
        step: DVec2,
    ) -> Result<Vec<EntityId>, EditError> {
        self.linear_array_with(ids, &[], &Default::default(), count, step)
            .map(|(created, _, _)| created)
    }

    /// [`Self::linear_array`] of entities and block copies: the new curves and the new
    /// copies, each a copy of the same block moved by `step` more than the last; and copies
    /// of the picked texts and notes `riders`, moved as far.
    pub fn linear_array_with(
        &mut self,
        ids: &[EntityId],
        instances: &[drift_core::InstanceId],
        riders: &crate::picks::Riders,
        count: usize,
        step: DVec2,
    ) -> Result<Arrayed, EditError> {
        self.array_by(
            ids,
            instances,
            riders,
            &ArrayRequest::Linear { count, step },
        )
    }

    /// `count` instances (the original plus copies) rotated about `center`, spread over
    /// `total_degrees` (360 = evenly round the full circle).
    pub fn circular_array(
        &mut self,
        ids: &[EntityId],
        count: usize,
        center: DVec2,
        total_degrees: f64,
    ) -> Result<Vec<EntityId>, EditError> {
        self.circular_array_with(ids, &[], &Default::default(), count, center, total_degrees)
            .map(|(created, _, _)| created)
    }

    /// [`Self::circular_array`] of entities and block copies: the new curves and the new
    /// copies, each a copy of the same block turned about `center` one step more than the
    /// last, its own angle turned as far; and copies of the picked texts and notes `riders`,
    /// turned as far.
    pub fn circular_array_with(
        &mut self,
        ids: &[EntityId],
        instances: &[drift_core::InstanceId],
        riders: &crate::picks::Riders,
        count: usize,
        center: DVec2,
        total_degrees: f64,
    ) -> Result<Arrayed, EditError> {
        let request = ArrayRequest::Circular {
            count,
            center,
            degrees: total_degrees,
        };
        self.array_by(ids, instances, riders, &request)
    }

    /// The array `request` of the picked curves `ids`, block copies `instances` and texts and
    /// notes `riders`, in one undo step.
    pub fn array_by(
        &mut self,
        ids: &[EntityId],
        instances: &[drift_core::InstanceId],
        riders: &crate::picks::Riders,
        request: &ArrayRequest,
    ) -> Result<Arrayed, EditError> {
        request.check()?;
        let r = *request;
        self.array(
            ids,
            instances,
            riders,
            r.copies(),
            |k, p| r.point(k, p),
            |k| r.turn(k),
            matches!(r, ArrayRequest::Linear { .. }),
            r.label(),
        )
    }

    /// Plain copies set out by `steps`, which follow nothing after, in one undo step.
    pub fn array_plain(
        &mut self,
        ids: &[EntityId],
        instances: &[drift_core::InstanceId],
        riders: &crate::picks::Riders,
        steps: &Steps,
    ) -> Result<Arrayed, EditError> {
        let s = steps.clone();
        let places: Vec<u32> = s.places().collect();
        let linear = matches!(s.step, Step::Move(_));
        self.array(
            ids,
            instances,
            riders,
            places.len(),
            |k, p| s.point(places[k - 1], p),
            |k| s.placement(places[k - 1]).angle,
            linear,
            match s.step {
                Step::Move(_) => "Linear array",
                Step::Turn { .. } => "Circular array",
                Step::Path(_) => "Path array",
            },
        )
    }

    /// The copies an array set out by `steps` would make, drawn as previews and changing nothing: the
    /// curves, the block copies' curves, the texts' outlines and a mark where each note's
    /// label lands, but for the places in `skip`. (Capped at
    /// [`ARRAY_PREVIEW_MAX`] items, so a huge array can't stall the canvas.)
    pub fn array_preview(
        &self,
        ids: &[EntityId],
        instances: &[drift_core::InstanceId],
        riders: &crate::picks::Riders,
        steps: &Steps,
        skip: &BTreeSet<u32>,
    ) -> Vec<drift_core::SketchItem> {
        let mut shapes: Vec<Shape> = ids
            .iter()
            .filter(|id| self.doc.get(**id).is_some_and(|e| !e.kind.is_point()))
            .filter_map(|id| self.doc.shape(*id))
            .collect();
        for &i in instances {
            shapes.extend(self.doc.instance_shown(i).into_iter().map(|b| b.shape));
        }
        for (id, _, _) in &riders.texts {
            if let Some(o) = self.text_outline(*id) {
                shapes.extend(o.contours.iter().flatten().copied());
            }
        }
        let labels: Vec<DVec2> = riders.notes.iter().filter_map(|(_, _, at)| *at).collect();
        let preview =
            |s: Shape| drift_core::SketchItem::new(s).with_emphasis(drift_core::Emphasis::Preview);
        let mut out = Vec::new();
        for k in steps.places().filter(|k| !skip.contains(k)) {
            let place = steps.placement(k);
            out.extend(shapes.iter().map(|s| preview(place.shape(s))));
            out.extend(
                labels
                    .iter()
                    .map(|p| preview(Shape::Point(place.apply(*p))).as_vertex()),
            );
            if out.len() >= ARRAY_PREVIEW_MAX {
                out.truncate(ARRAY_PREVIEW_MAX);
                break;
            }
        }
        out
    }
}

/// The most items an array preview draws.
pub const ARRAY_PREVIEW_MAX: usize = 100_000;

/// A linear or circular array: how many (the original counts as one) and where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArrayRequest {
    /// `count` in a row, each `step` on from the last.
    Linear { count: usize, step: DVec2 },
    /// `count` turned about `center`, spread over `degrees` (360 = evenly round the full
    /// circle, the last copy one step short of the original).
    Circular {
        count: usize,
        center: DVec2,
        degrees: f64,
    },
}

impl ArrayRequest {
    /// Whether it can be made: at least 2, and a spacing that isn't zero.
    pub fn check(&self) -> Result<(), EditError> {
        let count = match *self {
            ArrayRequest::Linear { count, step } => {
                if step == DVec2::ZERO {
                    return Err(invalid("the spacing can't be zero"));
                }
                count
            }
            ArrayRequest::Circular { count, .. } => count,
        };
        if count < 2 {
            return Err(invalid("the count must be at least 2"));
        }
        Ok(())
    }

    /// The places and the step between them, if it can be made.
    pub fn steps(&self) -> Option<Steps> {
        self.check().ok()?;
        let step = match *self {
            ArrayRequest::Linear { step, .. } => Step::Move(step),
            ArrayRequest::Circular { center, .. } => Step::Turn {
                center,
                degrees: self.step_degrees(),
            },
        };
        Some(Steps::row(u32::try_from(self.copies() + 1).ok()?, step))
    }

    /// The copies made, besides the original.
    pub fn copies(&self) -> usize {
        match *self {
            ArrayRequest::Linear { count, .. } | ArrayRequest::Circular { count, .. } => {
                count.saturating_sub(1)
            }
        }
    }

    /// The undo step's name.
    pub fn label(&self) -> &'static str {
        match self {
            ArrayRequest::Linear { .. } => "Linear array",
            ArrayRequest::Circular { .. } => "Circular array",
        }
    }

    /// The turn between neighbours, in degrees (0 for a linear array). A full turn spreads
    /// the copies evenly round it; any other angle runs from the original to the last copy.
    pub fn step_degrees(&self) -> f64 {
        match *self {
            ArrayRequest::Linear { .. } => 0.0,
            ArrayRequest::Circular { count, degrees, .. } => {
                let full = (degrees.abs() / 90.0 - 4.0).abs() <= tolerance::QUARTER_TURN;
                if full || count < 2 {
                    degrees / count.max(1) as f64
                } else {
                    degrees / (count - 1) as f64
                }
            }
        }
    }

    /// How far copy `k` (1 for the first copy) is turned, in degrees.
    pub fn turn(&self, k: usize) -> f64 {
        self.step_degrees() * k as f64
    }

    /// Where copy `k` takes the point `p`: along the row, or turned about the centre
    /// (quarter turns exact).
    pub fn point(&self, k: usize, p: DVec2) -> DVec2 {
        match *self {
            ArrayRequest::Linear { step, .. } => p + step * k as f64,
            ArrayRequest::Circular { center, .. } => {
                center + drift_core::blocks::exact_rotor(self.turn(k)).rotate(p - center)
            }
        }
    }
}
