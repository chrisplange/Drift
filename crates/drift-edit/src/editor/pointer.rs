//! Where the pointer is and what it means: snaps, guides, and the anchor a click makes.

use super::*;

/// Why the pointer was moved off its raw position other than by a snap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideKind {
    /// Aligned horizontally and/or vertically with the points guides start from.
    Aligned,
    /// Along an angle step from the previous point: no relation says it.
    Direction,
    /// Made exactly horizontal from the previous point; the new line gets a Horizontal relation.
    Horizontal,
    /// Made exactly vertical from the previous point; the new line gets a Vertical relation.
    Vertical,
    /// Square to this line (a guide from its end, or for one the pointer rested on, from
    /// anywhere), or onto it (a perpendicular snap); onto a
    /// circle or arc, along its radius. The new line gets a Perpendicular relation (through
    /// the centre for a circle or arc).
    Perpendicular(EntityId),
    /// Tangent to this circle or arc (a guide from its end, or a tangent snap); the new line
    /// gets a Tangent relation.
    Tangent(EntityId),
    /// Parallel to this line, which the pointer rested on; the new line gets a Parallel
    /// relation.
    Parallel(EntityId),
}

/// The way a guide steers a segment, whether or not it leaves a relation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steer {
    Horizontal,
    Vertical,
    Perpendicular,
    Tangent,
    Parallel,
}

/// An inference: the adjusted position and the points the dotted guide lines run from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    pub at: DVec2,
    pub kind: GuideKind,
    /// Up to two reference points (for drawing guide lines). Aligned: the point it is plumb
    /// with, then the one it is level with.
    pub from: [Option<DVec2>; 2],
}

impl Guide {
    /// The point an alignment guide across `axis` starts from: the one that says how far
    /// along the axis the pointer is.
    pub fn across(&self, axis: crate::tools::Axis) -> Option<DVec2> {
        match (self.kind, axis) {
            (GuideKind::Aligned, crate::tools::Axis::X) => self.from[0],
            (GuideKind::Aligned, crate::tools::Axis::Y) => self.from[1],
            _ => None,
        }
    }
}

/// Where the pointer is, in world coordinates, with its snap target (if any).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    /// Unsnapped position.
    pub raw: DVec2,
    pub snap: Option<Snap>,
    /// Picking tolerance in world units.
    pub tolerance: f64,
    /// How far what it is over is turned on the screen (a view worked in on its sheet).
    pub turn: drift_core::QuarterTurn,
    /// Inference adjustment, used unless the pointer snapped to an existing point.
    pub guide: Option<Guide>,
    /// The points guides start from, the one used last and what is being drawn at the end.
    pub sources: [Option<DVec2>; crate::guides::MOST + 2],
    /// How what is moved or placed lines up with the objects near it, where the guide says so:
    /// across x, then y.
    pub objects: [Option<crate::objects::Alignment>; 2],
    /// Whether they count.
    pub line_up: bool,
    /// Whether a line's end being dragged may stick to the direction the line had.
    pub keep_direction: bool,
    /// It does: the line's other end, and where the dragged one was.
    pub along: Option<[DVec2; 2]>,
    /// The last frame's, which hold like its guide.
    pub held_objects: [Option<crate::objects::Alignment>; 2],
    /// The lines guides extend, and the one each is (if it can take a relation).
    pub lines: [Option<crate::guides::LineSource>; crate::guides::MOST_LINES],
    /// The guide goes to where it crosses the curve snapped to (not along it).
    pub crosses_curve: bool,
    /// The last frame's snap, if it was on an intersection, which holds too.
    pub held_meeting: Option<Snap>,
    /// The last frame's guide, which holds a little past its reach.
    pub held: Option<Guide>,
    /// Whether snapping onto a midpoint or a curve should add a Midpoint / On curve relation
    /// (automatic relations).
    pub relations: bool,
    /// Whether a snapped point is joined (Auto merge, flipped by Ctrl), rather than only
    /// placed on.
    pub merge: bool,
    /// How to show lengths in readouts.
    pub units: Units,
    /// Alt is held (places freely, without snapping; the pen breaks a handle with it).
    pub alt: bool,
    /// Shift is held.
    pub shift: bool,
    /// Ctrl (Cmd on macOS) is held.
    pub command: bool,
    /// Scaling with dimensions (Alt) steps through round sizes.
    pub round_scale: bool,
    /// Lines being drawn turn in steps of this many degrees, if angle snapping is on.
    pub angle_step: Option<f64>,
    /// Guides square to a line, or on along a curve, from the end a line is drawn on from
    /// (smart guides' directions).
    pub directions: bool,
    /// A snap target an axis lock moved the point off: the point goes in line with it on the
    /// axis instead. Kept so the canvas can mark both it and where the click lands.
    pub overridden: Option<Snap>,
}

impl Pointer {
    /// How far right on the screen it is of `from` (world units).
    pub fn right_of(&self, from: DVec2) -> f64 {
        self.turn.apply(self.raw - from).x
    }

    pub fn new(raw: DVec2, tolerance: f64) -> Self {
        Self {
            raw,
            snap: None,
            tolerance,
            turn: drift_core::QuarterTurn::None,
            guide: None,
            sources: [None; crate::guides::MOST + 2],
            held: None,
            crosses_curve: false,
            held_meeting: None,
            lines: [None; crate::guides::MOST_LINES],
            objects: [None; 2],
            line_up: true,
            keep_direction: true,
            along: None,
            held_objects: [None; 2],
            relations: true,
            merge: true,
            units: Units::default(),
            alt: false,
            shift: false,
            command: false,
            round_scale: true,
            angle_step: None,
            directions: false,
            overridden: None,
        }
    }

    /// The line whose midpoint the pointer snapped to, if it should get a Midpoint relation.
    pub fn midpoint_of(&self) -> Option<EntityId> {
        self.snap
            .filter(|s| s.kind == drift_geom::SnapKind::Midpoint && self.relations)
            .and_then(|s| s.entity)
    }

    /// The curve the pointer snapped onto (anywhere along it, or at a quadrant), if a new point
    /// there should get an On curve relation.
    pub fn on_curve(&self) -> Option<EntityId> {
        use drift_geom::SnapKind::{Intersection, OnCurve, Perpendicular, Quadrant, Tangent};
        self.exact_snap()
            .filter(|s| {
                matches!(
                    s.kind,
                    OnCurve | Quadrant | Perpendicular | Tangent | Intersection
                ) && self.relations
            })
            .and_then(|s| s.entity)
    }

    /// A snap to a specific spot on the geometry (a point, midpoint, quadrant or a point on a
    /// curve), which wins over inference guides. Grid snaps combine with guides instead.
    pub fn exact_snap(&self) -> Option<Snap> {
        self.snap.filter(|s| s.kind != drift_geom::SnapKind::Grid)
    }

    /// The effective position: an exact snap, else an inference guide (itself on the grid when
    /// grid snapping), else a grid snap, else the raw position. What the snap marker shows is
    /// where geometry goes.
    pub fn pos(&self) -> DVec2 {
        match (self.exact_snap(), self.guide, self.snap) {
            (Some(s), ..) => s.at,
            (None, Some(g), _) => g.at,
            (None, None, Some(grid)) => grid.at,
            (None, None, None) => self.raw,
        }
    }

    /// The automatic relation implied by a perpendicular or tangent snap, else by the guide.
    /// With another exact snap deciding the position, a tool sets a guide only when the
    /// segment comes out level, plumb, square or tangent on the snapped point (#204): exactly,
    /// unless it closes a loop of its own.
    pub fn auto_relation(&self) -> Option<GuideKind> {
        if let Some(snap) = self.exact_snap() {
            match (snap.kind, snap.entity) {
                (drift_geom::SnapKind::Perpendicular, Some(curve)) => {
                    return Some(GuideKind::Perpendicular(curve));
                }
                (drift_geom::SnapKind::Tangent, Some(curve)) => {
                    return Some(GuideKind::Tangent(curve));
                }
                _ => {}
            }
        }
        self.guide
            .filter(|g| self.exact_snap().is_none_or(|s| s.at == g.at))
            .map(|g| g.kind)
            .filter(|k| !matches!(k, GuideKind::Aligned | GuideKind::Direction))
    }

    /// The existing point entity under the pointer, if it snapped to one.
    pub fn snapped_point(&self) -> Option<EntityId> {
        self.snap
            .filter(|s| s.kind.is_point())
            .and_then(|s| s.entity)
    }

    /// The existing point under the pointer, if it should be joined (Auto merge): otherwise
    /// a point is only placed on it.
    pub fn merge_point(&self) -> Option<EntityId> {
        self.snapped_point().filter(|_| self.merge)
    }

    /// Two things meet where the pointer goes, curves or guides: the canvas marks it.
    pub fn at_intersection(&self) -> bool {
        if self.on_crossing() || self.crosses_curve {
            return true;
        }
        // (A guide's second start can also be what an axis lock or the grid said: only a point
        // or line marked is a guide of its own.)
        let marked = |q: DVec2| {
            self.sources.contains(&Some(q))
                || self.lines.iter().flatten().any(|l| l.a == q || l.b == q)
        };
        self.exact_snap().is_none()
            && self.guide.is_some_and(|g| match g.from {
                [Some(a), Some(b)] => {
                    marked(b) && (g.kind != GuideKind::Aligned || marked(a)) && a != b
                }
                _ => false,
            })
    }

    /// Go on from `last`, the last frame's pointer: what it was on holds a little further.
    pub fn hold(&mut self, last: Option<Pointer>) {
        self.held = last.and_then(|l| l.guide);
        self.held_objects = last.map_or([None; 2], |l| l.objects);
        self.held_meeting = last
            .filter(|l| l.on_crossing() || l.crosses_curve)
            .and_then(|l| l.snap);
    }

    /// The way the guide the pointer is on steers the segment being drawn.
    pub fn steered(&self) -> Option<Steer> {
        let guide = self.guide?;
        match guide.kind {
            GuideKind::Horizontal => return Some(Steer::Horizontal),
            GuideKind::Vertical => return Some(Steer::Vertical),
            GuideKind::Perpendicular(_) => return Some(Steer::Perpendicular),
            GuideKind::Tangent(_) => return Some(Steer::Tangent),
            GuideKind::Parallel(_) => return Some(Steer::Parallel),
            GuideKind::Aligned => return None,
            GuideKind::Direction => {}
        }
        // By a line that takes no relation (a block's, an underlay's, a wall's face).
        let from = guide.from[0]?;
        let u = (guide.at - from).try_normalize()?;
        let marked = self.lines.iter().flatten().filter(|l| l.entity.is_none());
        marked.into_iter().find_map(|l| {
            let w = (l.b - l.a).try_normalize()?;
            let beside = w.perp_dot(from - l.a).abs() > self.tolerance * 1e-3;
            if u.dot(w).abs() <= 1e-9 {
                Some(Steer::Perpendicular)
            } else if beside && u.perp_dot(w).abs() <= 1e-9 {
                Some(Steer::Parallel)
            } else {
                None
            }
        })
    }

    /// What to call a guide along a line's own direction, if the pointer is on one: past the
    /// line's end it is its extension, and before it along the line.
    pub fn line_guide_name(&self) -> Option<&'static str> {
        let guide = self.guide.filter(|g| g.kind == GuideKind::Direction)?;
        if let Some([from, was]) = self.along {
            let past = guide.at.distance(from) >= was.distance(from);
            return Some(if past { "Extension" } else { "Along line" });
        }
        let end = guide.from[0]?;
        let marked = self
            .lines
            .iter()
            .flatten()
            .any(|l| l.a == end || l.b == end);
        (marked && self.exact_snap().is_none()).then_some("Extension")
    }

    /// The pointer snapped to where two curves cross.
    pub fn on_crossing(&self) -> bool {
        self.snap
            .is_some_and(|s| s.kind == drift_geom::SnapKind::Intersection)
    }

    pub fn anchor(&self) -> Anchor {
        Anchor {
            pos: self.pos(),
            existing: self.merge_point(),
            midpoint_of: self.midpoint_of(),
            on_curve: self.on_curve(),
            crosses: self.on_crossing(),
            hold: self.relations,
        }
    }
}

/// A position a tool has captured: either an existing point to reuse or a new location.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub pos: DVec2,
    pub existing: Option<EntityId>,
    /// A new point here should be kept at this line's midpoint.
    pub midpoint_of: Option<EntityId>,
    /// A new point here should be kept on this curve.
    pub on_curve: Option<EntityId>,
    /// And on the curve crossing that one here.
    pub crosses: bool,
    /// An existing point on another layer (snapped to, never shared) is held to the new
    /// point by a Coincident relation (automatic relations, #428).
    pub hold: bool,
}

impl Anchor {
    /// A new point at an exact position.
    pub fn at(pos: DVec2) -> Self {
        Self {
            pos,
            existing: None,
            midpoint_of: None,
            on_curve: None,
            crosses: false,
            hold: false,
        }
    }

    /// The same anchor, holding a point on another layer it lands on with a Coincident
    /// relation when `hold` (pass the automatic relations preference).
    pub fn held(self, hold: bool) -> Self {
        Self { hold, ..self }
    }

    /// Whether geometry that was there holds what is drawn from here.
    pub(crate) fn on_geometry(&self) -> bool {
        self.existing.is_some() || self.midpoint_of.is_some() || self.on_curve.is_some()
    }

    /// An existing point, at `pos`.
    pub fn existing(pos: DVec2, point: EntityId) -> Self {
        Self {
            existing: Some(point),
            ..Self::at(pos)
        }
    }

    /// A point of the shape's own at this anchor, whatever it was snapped to: a closed
    /// shape or a pen path drawn onto another shape's point or curve is placed there, not
    /// joined to it (join shapes with relations, or by trimming). Call inside a transaction.
    pub fn own(&self, doc: &mut Document) -> EntityId {
        doc.add_point(self.pos)
    }
}

impl Editor {
    /// The point entity for `anchor`, creating it if needed (with its Midpoint or On curve
    /// relation, if it was snapped to a midpoint or curve and walls' generated geometry can
    /// take it): lines and arcs drawn from a
    /// point continue from it. A point on another layer than the one drawn on isn't shared
    /// (see [`own_or_held`](Self::own_or_held), #428). Call inside a transaction.
    pub fn resolve_anchor(&mut self, anchor: &Anchor) -> EntityId {
        match anchor.existing {
            Some(id) if self.doc.contains(id) => {
                let layer = self.doc.current_layer();
                self.own_or_held(id, anchor.pos, layer, anchor.hold)
            }
            _ => {
                let point = self.doc.add_point(anchor.pos);
                if let Some(line) = anchor.midpoint_of {
                    self.add_snap_relation(Constraint::Midpoint { point, line });
                } else if let Some(curve) = anchor.on_curve {
                    self.add_snap_relation(Constraint::PointOnCurve { point, curve });
                    if anchor.crosses {
                        self.hold_on_crossing(point, curve, anchor.pos);
                    }
                }
                point
            }
        }
    }

    /// Keep `point`, at `at` where a curve crosses `curve`, on that curve too. Call inside a
    /// transaction.
    pub(crate) fn hold_on_crossing(&mut self, point: EntityId, curve: EntityId, at: DVec2) {
        let same = drift_geom::intersect::tolerance(at.abs().max_element());
        let other = self.index.near(at, same).find_map(|(id, shape, _)| {
            let holds = id != curve
                && !matches!(shape, Shape::Point(_))
                && self.snappable(id)
                && !self
                    .doc
                    .get(id)
                    .is_some_and(|e| e.kind.points().any(|q| q == point));
            holds.then_some(id)
        });
        if let Some(curve) = other {
            self.add_snap_relation(Constraint::PointOnCurve { point, curve });
        }
    }

    /// `point` itself if it is on `layer`; else the point of `layer` already held to it or
    /// placed on it (see [`layer_twin`](Self::layer_twin)), tied to it now if `hold` and it
    /// wasn't; else a new point at `pos` (where it was snapped to), held to `point` by a
    /// Coincident relation when `hold` (automatic relations): geometry on one layer is
    /// snapped to, never joined to, geometry on another (#428). A point a wall, opening or
    /// offset makes, or a wall's centreline uses, is never shared or held (see
    /// [`is_made`](Self::is_made) and [`crate::sandbox`]): the point of
    /// `layer` already placed on it, else a new point there, related to nothing. Call inside
    /// a transaction.
    pub fn own_or_held(
        &mut self,
        point: EntityId,
        pos: DVec2,
        layer: drift_core::LayerId,
        hold: bool,
    ) -> EntityId {
        if self.is_made(point) || self.is_build(point) {
            let ours = |q| self.is_point_on_layer(q, layer) && !self.is_build(q);
            if let Some(twin) = self.layer_twin(point, ours) {
                return twin;
            }
            let at = self.doc.point(point).unwrap_or(pos);
            return self.doc.add_point(at);
        }
        if self.is_point_on_layer(point, layer) {
            return point;
        }
        let ours = |q| self.is_point_on_layer(q, layer) && !self.is_build(q);
        let own = match self.layer_twin(point, ours) {
            Some(twin) => twin,
            None => {
                let at = self.doc.point(point).unwrap_or(pos);
                self.doc.add_point(at)
            }
        };
        if hold && !coincident(&self.doc, own, point) {
            let _ = self
                .doc
                .add_constraint(Constraint::Coincident { a: own, b: point });
        }
        own
    }
}

/// Whether a Coincident relation holds `a` and `b` together already.
fn coincident(doc: &Document, a: EntityId, b: EntityId) -> bool {
    doc.constraints_on(a).any(|c| {
        matches!(
            doc.constraint(c),
            Some(&Constraint::Coincident { a: p, b: q }) if (p, q) == (a, b) || (p, q) == (b, a)
        )
    })
}
