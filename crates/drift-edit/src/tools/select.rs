//! Select: pick, box-select, drag, and the Blender-style modal move (G).

use super::local_axes::{self, Lock};
use super::picking::{
    Pick, Purpose, Step, Target, candidates_at, cycle_step, hover_next, tab_pick, target_at,
};
use super::*;
use crate::array_copies::CopyPart;
use crate::arrays::ArrayMotion;
use crate::build::BuildHit;
use crate::editor::clicked::On;
use crate::picks::{BoxMode, toggle_each};
use crate::trim_handles::{TrimHandle, TrimMove, TrimSpot};
use drift_geom::SelectArea;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum SelectDrag {
    Box {
        start: DVec2,
        current: DVec2,
        /// Dragged left on the screen: what it touches is taken too.
        crossing: bool,
    },
    /// A freehand selection lasso (Alt+drag from nothing): the points so far, a little apart,
    /// and whether it is a crossing lasso: as in AutoCAD, set by which way the drag first
    /// went (left: crossing), until then a window; Space swaps it.
    Lasso {
        points: Vec<DVec2>,
        crossing: Option<bool>,
    },
    /// Dragging a picked picture (#755): it moves with the pointer.
    Picture {
        id: drift_core::UnderlayId,
        /// Pointer and the picture's origin where the drag began.
        start: DVec2,
        from: DVec2,
    },
    /// Dragging a sketch text by its body.
    Text {
        id: drift_core::TextId,
        /// Pointer and the text's start where the drag began.
        start: DVec2,
        from: DVec2,
    },
    /// Dragging a fillet's arc: it is re-sized in place, its lines keeping their directions.
    Fillet { arc: EntityId },
    /// Dragging a piece of an offset (#247): the offset's distance follows the pointer's
    /// distance from its source, and every piece moves.
    Offset { id: drift_core::OffsetId },
    /// Dragging a side of an offset made before #247 (plain curves with hidden distance
    /// dimensions, `family`): the distance follows the pointer's distance from the curve
    /// that side is measured from, and every side moves.
    OffsetSides {
        family: Vec<ConstraintId>,
        from: EntityId,
    },
    /// Dragging a circle's edge: the radius follows the pointer (drag its centre to move it).
    Radius { circle: EntityId, center: DVec2 },
    /// Dragging an opening along its wall: where the press was along its segment, and where
    /// its first jamb was then.
    Opening {
        id: drift_core::OpeningId,
        press: f64,
        from: f64,
    },
    /// Dragging a transform handle: the geometry scales (a corner) or stretches (a side).
    Scale {
        frame: crate::transform::TransformBox,
        points: BTreeSet<EntityId>,
        /// The handle's side along each axis.
        handle: (i8, i8),
        /// Pointer where the drag began.
        press: DVec2,
        /// The scale applied now: its anchor, factors, and whether dimensions scaled too.
        applied: Option<(DVec2, DVec2, bool)>,
    },
}

/// A move of the selection, by G or by dragging it with the mouse: one path for both, so X / Y
/// lock an axis, typed numbers give the exact offset and the base point lands on snaps the same
/// way. With G (a Blender-style modal move) the selection follows the pointer from a base point
/// until a click or Enter confirms it, or Esc / right-click cancels, and B picks a new base
/// point. A mouse drag ends when the button is let go.
pub(super) struct Grab {
    pub(super) ids: Vec<EntityId>,
    /// Defining points of the selection: these move rigidly with the offset.
    pub(super) points: BTreeSet<EntityId>,
    /// The point that lands on snap targets: a selected point, a line's midpoint, a
    /// circle's centre or a region's centroid by default; B picks another.
    pub(super) base: DVec2,
    /// Pointer where the move (or the base point) began.
    pub(super) start: DVec2,
    /// The pointer's offset before locks and typed values (see `move_offset`).
    pub(super) delta: DVec2,
    pub(super) picking_base: bool,
    pub(super) lock: Option<Lock>,
    /// Along the line rested on last during the move, and square to it: what X or Y pressed
    /// again goes by.
    line_axes: Option<[DVec2; 2]>,
    /// Those of the line B's new base point was clicked on, and the line rested on last by then:
    /// it counts as rested on, until another is.
    base_line: Option<([DVec2; 2], Option<crate::guides::LineSource>)>,
    /// The coordinate base's, which X and Y follow (none: global), as when the move began (what
    /// moves may be what they come from).
    base_axes: Option<[DVec2; 2]>,
    pub(super) typed: [Option<f64>; 2],
    /// The offset the geometry has been moved by so far in the open transaction.
    pub(super) applied: DVec2,
    /// Openings picked without their wall, sliding along it (as they were when the move
    /// began).
    pub(super) slides: Vec<crate::openings::Slide>,
    /// Copies of blocks moving too (as they were when the move began).
    pub(super) instances: Vec<(drift_core::InstanceId, drift_core::Instance)>,
    /// The arrays moving whole (as they were when the move began).
    pub(super) arrays: Vec<crate::arrays::MovingArray>,
    /// The picked sketch text and annotations moving too, as they were.
    pub(super) riders: crate::picks::Riders,
    /// A picked area or hatch moving: it lets go of curves that aren't moving with it
    /// (with automatic relations off; see [`Editor::detach_for_move`]).
    pub(super) detach: bool,
    /// Moving by dragging with the mouse: it ends when the button is let go. None for G.
    pub(super) by_mouse: Option<MouseMove>,
    /// A mouse drag that has left its base point: it takes a typed distance along the way
    /// it was last heading (`dir`), as well as along a locked axis (drift-releases#25).
    pub(super) left_base: bool,
    pub(super) dir: DVec2,
    /// The drawing's units, for the hint's distance (a mouse drag).
    pub(super) units: Option<drift_core::units::Units>,
    /// The move was started on a copy just made by Duplicate or Paste of these originals
    /// (none for Paste): cancelling removes the copy, which was never meant to stay stacked
    /// on them, and picks the originals again (#264).
    pub(super) from_copy: Option<crate::clipboard::Picked>,
    /// A handle of a picked sweep is dragged: that sweep, and all that is of it, which isn't
    /// snapped to while it goes along.
    pub(super) trim: Option<TrimDrag>,
}

/// A drag of trim, by a handle or a line of it.
pub(super) struct TrimDrag {
    sweep: drift_core::SweepId,
    /// All that is of it.
    of: BTreeSet<EntityId>,
    how: TrimMove,
    /// The way out it goes.
    along: DVec2,
    /// The run's curve as the drag found it.
    was: Option<Shape>,
    /// Where what is dragged is now.
    now: DVec2,
}

/// A move by dragging with the mouse.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct MouseMove {
    /// Set when a single point is being dragged; it can merge on drop.
    pub(super) point: Option<EntityId>,
}

impl Grab {
    /// A move of `ids` (their defining points `points`) from `base`, the pointer at `start`:
    /// a G move, with nothing else moving along.
    pub(super) fn new(
        ids: Vec<EntityId>,
        points: BTreeSet<EntityId>,
        base: DVec2,
        start: DVec2,
    ) -> Self {
        Self {
            ids,
            points,
            base,
            start,
            delta: DVec2::ZERO,
            picking_base: false,
            lock: None,
            line_axes: None,
            base_line: None,
            base_axes: None,
            typed: [None; 2],
            applied: DVec2::ZERO,
            slides: Vec::new(),
            instances: Vec::new(),
            arrays: Vec::new(),
            riders: Default::default(),
            detach: false,
            by_mouse: None,
            left_base: false,
            dir: DVec2::ZERO,
            units: None,
            from_copy: None,
            trim: None,
        }
    }

    /// A drag of the selection with the mouse, as [`new`](Self::new): what of `picks` moves
    /// ([`Editor::movable_ids`]).
    fn dragged_by_mouse(
        picks: &[EntityId],
        base: DVec2,
        start: DVec2,
        point: Option<EntityId>,
        ed: &Editor,
    ) -> Self {
        let moved = ed.movable_ids(picks);
        let ids = moved.ids;
        let points = ed.doc.defining_points(ids.iter().copied());
        let instances = ed.picked_instances();
        Self {
            slides: slides_of(ed, &moved.slides),
            arrays: ed.arrays_moving(&ids, &instances),
            instances,
            riders: ed.riders(),
            by_mouse: Some(MouseMove { point }),
            units: Some(ed.doc.units()),
            ..Self::new(ids, points, base, start)
        }
    }

    /// The offset for the latest pointer position, honouring the lock and typed values.
    pub(super) fn offset(&self) -> DVec2 {
        let d = self.delta;
        match self.lock {
            Some(lock) => {
                let u = lock.dir();
                // (Trim is kept to its way by itself: a distance goes the way it is dragged.)
                let back = self.trim.is_some() && d.dot(u) < 0.0;
                let typed = self.typed[0].map(|t| if back { -t } else { t });
                u * typed.unwrap_or(d.dot(u))
            }
            // A mouse drag: the typed distance along base → pointer (back through the base
            // when negative).
            None if self.by_mouse.is_some() => match self.typed[0] {
                Some(t) if self.left_base => self.dir * t,
                _ => d,
            },
            None if any_typed(self.typed) => {
                let [x, y] = self.first_axes();
                x * self.typed[0].unwrap_or(0.0) + y * self.typed[1].unwrap_or(0.0)
            }
            None => d,
        }
    }

    /// A distance typed for a mouse drag is in force (along the locked axis, or along the
    /// way the drag is heading).
    fn typed_distance(&self) -> Option<f64> {
        let t = self.typed[0]?;
        (self.by_mouse.is_some() && (self.lock.is_some() || self.left_base)).then_some(t)
    }

    /// The offset is typed (dX, dY, or a distance along the locked axis or the way a mouse
    /// drag heads), not the pointer's.
    fn typed_offset(&self) -> bool {
        match self.lock {
            Some(_) => self.typed[0].is_some(),
            None if self.by_mouse.is_some() => self.typed_distance().is_some(),
            None => any_typed(self.typed),
        }
    }

    /// The directions X and Y go in until a line's are asked for: the coordinate base's, or
    /// global.
    fn first_axes(&self) -> [DVec2; 2] {
        self.base_axes.unwrap_or(local_axes::GLOBAL)
    }

    /// Note the line the pointer rested on last, for X or Y pressed again. It steers nothing
    /// until then. (Alt only hides it.)
    fn note_line(&mut self, p: &Pointer) {
        if !p.alt {
            let last = p.lines.iter().flatten().last();
            self.line_axes = match self.base_line {
                Some((axes, before)) if last.is_none() || last == before.as_ref() => Some(axes),
                _ => last.and_then(local_axes::along_line),
            };
        }
    }

    /// What X and Y do, for the hint.
    fn lock_hint(&self) -> &'static str {
        let base = self.base_axes.is_some();
        let Some(l) = self.lock else {
            return if base {
                local_axes::BASE_KEYS
            } else {
                "X / Y: lock"
            };
        };
        let again = l.along_line(self.line_axes).is_some();
        match (l.axis, l.by_line, base, again) {
            (Axis::X, true, ..) => "X locked along the line",
            (Axis::Y, true, ..) => "Y locked square to the line",
            (Axis::X, _, true, true) => "X locked along the base · X again: along the line",
            (Axis::Y, _, true, true) => "Y locked square to the base · Y again: square to the line",
            (Axis::X, _, true, false) => "X locked along the base",
            (Axis::Y, _, true, false) => "Y locked square to the base",
            (Axis::X, _, false, true) => "X locked · X again: along the line",
            (Axis::Y, _, false, true) => "Y locked · Y again: square to the line",
            (Axis::X, _, false, false) => "X locked",
            (Axis::Y, _, false, false) => "Y locked",
        }
    }

    /// A mouse drag followed the pointer to `delta`: once it has left the base point, which
    /// way it is heading.
    fn heading(&mut self, p: &Pointer) {
        if self.delta.length() > p.tolerance * 0.5 {
            self.left_base = true;
            self.dir = self.delta.normalize();
        }
    }

    pub(super) fn dragged(&self) -> Vec<Param> {
        self.points.iter().copied().flat_map(Param::point).collect()
    }

    /// Move trim so that the place it is dragged by is `offset` from where it was; anything else,
    /// as [`apply`](Self::apply).
    fn apply_trim(&mut self, offset: DVec2, ed: &mut Editor) {
        // (A few steps do where runs turn as their corner goes: each is out by what is left
        // of the last, in the ratio of the trim's width to a run's length.)
        const STEPS: usize = 16;
        let Some(trim) = &self.trim else {
            return self.apply(offset, ed);
        };
        let (sweep, how, was) = (trim.sweep, trim.how.clone(), trim.was);
        let Some(&moves) = self.ids.first() else {
            return;
        };
        let by = offset.dot(trim.along);
        let to = self.base + offset;
        let went = match how {
            TrimMove::Along => {
                self.apply(offset, ed);
                false
            }
            TrimMove::Corner { line, curves } => {
                let mut left = f64::INFINITY;
                for _ in 0..STEPS {
                    let Some(now) = ed.trim_corner_now(sweep, line, &curves, moves) else {
                        break;
                    };
                    if let Some(trim) = &mut self.trim {
                        trim.now = now;
                    }
                    let off = to - now;
                    // (Held by its relations, it gets no nearer.)
                    if off.length() <= drift_core::tolerance::same(to.abs().max_element())
                        || off.length() > 0.9 * left
                    {
                        break;
                    }
                    left = off.length();
                    let next = self.applied + off;
                    self.apply(next, ed);
                    if self.applied != next {
                        break;
                    }
                }
                false
            }
            TrimMove::Bend => was.is_some_and(|was| ed.bend_arc(moves, &was, by)),
            TrimMove::Radius { was } => {
                let r = was + by;
                r > drift_core::tolerance::NEAR && ed.drag_radius(moves, r)
            }
            TrimMove::Reveal { was, out } => ed.drag_reveal(sweep, was + out * by),
        };
        if went {
            self.applied = offset;
            if let Some(trim) = &mut self.trim {
                trim.now = to;
            }
        }
    }

    /// Move the geometry to `offset` (live, in steps from the last offset so constraints
    /// follow smoothly).
    pub(super) fn apply(&mut self, offset: DVec2, ed: &mut Editor) {
        let step = offset - self.applied;
        if step == DVec2::ZERO {
            return;
        }
        if self.ids.is_empty()
            || ed.drag_with_arrays(&self.ids, step, &self.dragged(), &self.arrays)
        {
            ed.slide_openings(&self.slides, offset);
            ed.move_instances(&self.instances, offset);
            ed.place_arrays(&self.arrays, ArrayMotion::Move(offset));
            ed.place_riders(&self.riders, &|p| p + offset);
            self.applied = offset;
            ed.region_motion = Some(crate::editor::RegionMotion::Move(offset));
        }
    }
}

/// Where the openings `slides` are as a move sliding them begins.
fn slides_of(ed: &Editor, slides: &[drift_core::OpeningId]) -> Vec<crate::openings::Slide> {
    slides.iter().filter_map(|o| ed.slide_start(*o)).collect()
}

/// Where every point was, and every circle's radius, when the current move or turn began
/// (#498): whatever has left it since was pulled along by the drag, so it isn't a snap target
/// or the start of an alignment guide. (Comparing with the start, rather than with what the
/// drag picked, also covers the neighbours the solve pulls along.)
#[derive(Debug, Default)]
pub(super) struct Rest {
    points: std::collections::HashMap<EntityId, DVec2>,
    radii: std::collections::HashMap<EntityId, f64>,
    /// The points relations keep level or plumb with what moves: lining up with one would
    /// say nothing, and only hold the move where it began.
    tied: std::collections::HashSet<EntityId>,
    /// What trim along the moving curves is made of: it goes with them from the first, where it
    /// would catch the move on itself, and where that puts it again, for ever.
    trim: std::collections::HashSet<EntityId>,
}

/// How far a point may drift (in mm) and still count as where it was: well under anything
/// visible, but over the rounding a solve can leave on a point it doesn't move.
const REST_EPS: f64 = 1e-9;

impl Rest {
    pub(super) fn of(doc: &drift_core::Document, moving: &BTreeSet<EntityId>) -> Self {
        let mut rest = Self {
            tied: tied_to(doc, moving),
            trim: trim_on(doc, moving),
            ..Self::default()
        };
        for (id, e) in doc.iter() {
            match e.kind {
                EntityKind::Point(p) => {
                    rest.points.insert(id, p);
                }
                EntityKind::Circle { radius, .. } => {
                    rest.radii.insert(id, radius);
                }
                _ => {}
            }
        }
        rest
    }

    /// Whether the point `id` has left where it was (one made since counts as moved).
    fn point_moved(&self, doc: &drift_core::Document, id: EntityId) -> bool {
        match (self.points.get(&id), doc.point(id)) {
            (Some(was), Ok(now)) => was.distance(now) > REST_EPS,
            _ => true,
        }
    }

    /// Whether the entity `id` has moved or changed shape: it is a point that moved, or a
    /// curve with a point that moved (or a circle whose radius changed).
    pub(super) fn moved(&self, doc: &drift_core::Document, id: EntityId) -> bool {
        let Some(e) = doc.get(id) else {
            return false;
        };
        if self.trim.contains(&id) {
            return true;
        }
        if e.kind.is_point() {
            return self.point_moved(doc, id);
        }
        if let EntityKind::Circle { radius, .. } = e.kind
            && self
                .radii
                .get(&id)
                .is_none_or(|r| (r - radius).abs() > REST_EPS)
        {
            return true;
        }
        e.kind.points().any(|q| self.point_moved(doc, q))
    }

    /// Whether relations keep the entity `id`, or a point of it, level or plumb with what
    /// moves.
    fn ties(&self, doc: &drift_core::Document, id: EntityId) -> bool {
        self.tied.contains(&id)
            || (!self.tied.is_empty()
                && doc
                    .get(id)
                    .is_some_and(|e| e.kind.points().any(|q| self.tied.contains(&q))))
    }

    /// Whether `at` is where a point that is moving (one of `moving`, or one pulled along)
    /// started or is now, and no point that stays put is there too. (A copy made by Shift+D
    /// or Paste starts on top of its original: the original's points still start guides.)
    pub(super) fn moving_point_at(
        &self,
        doc: &drift_core::Document,
        moving: &BTreeSet<EntityId>,
        at: DVec2,
        tol: f64,
    ) -> bool {
        let mut moving_here = false;
        for (&id, &was) in &self.points {
            let near =
                was.distance(at) <= tol || doc.point(id).is_ok_and(|now| now.distance(at) <= tol);
            if !near {
                continue;
            }
            let goes = moving.contains(&id) || self.tied.contains(&id) || self.trim.contains(&id);
            if goes || self.point_moved(doc, id) {
                moving_here = true;
            } else {
                // A point that stays put sits here: a guide from it is a real one.
                return false;
            }
        }
        moving_here
    }
}

/// What the sweeps along curves with a point among `moving` made.
fn trim_on(
    doc: &drift_core::Document,
    moving: &BTreeSet<EntityId>,
) -> std::collections::HashSet<EntityId> {
    let goes = |c: &EntityId| {
        let mut on = doc.get(*c).into_iter().flat_map(|e| e.kind.points());
        on.any(|p| moving.contains(&p))
    };
    (doc.sweeps())
        .filter(|(_, s)| s.source.iter().any(goes))
        .flat_map(|(_, s)| s.made.entities().collect::<Vec<_>>())
        .collect()
}

/// The points relations keep level, or plumb, with one of `moving`, however many steps away.
fn tied_to(
    doc: &drift_core::Document,
    moving: &BTreeSet<EntityId>,
) -> std::collections::HashSet<EntityId> {
    let ends = |line: EntityId| match doc.get(line).map(|e| e.kind) {
        Some(EntityKind::Line { a, b }) => Some((a, b)),
        _ => None,
    };
    // Which point is next to which, level and plumb.
    let mut ties: [std::collections::HashMap<EntityId, Vec<EntityId>>; 2] = Default::default();
    for (_, c) in doc.constraints() {
        let (level, plumb, pair) = match *c {
            Constraint::Horizontal { line } => (true, false, ends(line)),
            Constraint::Vertical { line } => (false, true, ends(line)),
            Constraint::HorizontalPoints { a, b } => (true, false, Some((a, b))),
            Constraint::VerticalPoints { a, b } => (false, true, Some((a, b))),
            Constraint::Coincident { a, b } => (true, true, Some((a, b))),
            _ => continue,
        };
        let Some((a, b)) = pair else { continue };
        for (on, ties) in [level, plumb].into_iter().zip(&mut ties) {
            if on {
                ties.entry(a).or_default().push(b);
                ties.entry(b).or_default().push(a);
            }
        }
    }
    let mut tied = std::collections::HashSet::new();
    for ties in ties.iter().filter(|t| !t.is_empty()) {
        let mut seen: std::collections::HashSet<EntityId> = moving.iter().copied().collect();
        let mut todo: Vec<EntityId> = moving.iter().copied().collect();
        while let Some(p) = todo.pop() {
            for &q in ties.get(&p).into_iter().flatten() {
                if seen.insert(q) {
                    tied.insert(q);
                    todo.push(q);
                }
            }
        }
    }
    tied
}

/// The lines ending at the one point `grab` moves, if it moves just that.
fn lines_dragged_by_an_end(ed: &Editor, grab: &Grab) -> Vec<(EntityId, [DVec2; 2])> {
    let mut points = grab.points.iter();
    let (Some(&point), None) = (points.next(), points.next()) else {
        return Vec::new();
    };
    if grab.ids != [point] || !grab.instances.is_empty() {
        return Vec::new();
    }
    let Ok(was) = ed.doc.point(point) else {
        return Vec::new();
    };
    ed.doc
        .users_of(point)
        .filter_map(|id| match ed.doc.get(id)?.kind {
            EntityKind::Line { a, b } => {
                let other = if a == point { b } else { a };
                Some((other, [ed.doc.point(other).ok()?, was]))
            }
            _ => None,
        })
        .collect()
}

/// The walls a move takes along.
fn moving_walls(
    owners: &drift_core::walls::Owners,
    ids: &[EntityId],
) -> BTreeSet<drift_core::WallId> {
    ids.iter().filter_map(|id| owners.wall(*id)).collect()
}

/// The box of what a move takes along, as drawn (a wall's by its faces): none for a lone
/// point, or for text and notes alone.
fn frame_of(
    ed: &Editor,
    ids: &[EntityId],
    instances: &[(drift_core::InstanceId, drift_core::Instance)],
) -> Option<Bounds> {
    let owners = ed.wall_owners();
    let walls = moving_walls(&owners, ids);
    let mut b = Bounds::EMPTY;
    for id in ids {
        if !owners.wall(*id).is_some_and(|w| walls.contains(&w))
            && let Some(shape) = ed.doc.shape(*id)
        {
            b = b.union(shape.bounds());
        }
    }
    if !walls.is_empty() {
        let moves = ed.made_by_segments(&walls, ids);
        for id in owners.generated_set() {
            if moves(id)
                && let Some(shape) = ed.doc.shape(id)
            {
                b = b.union(shape.bounds());
            }
        }
    }
    for (id, _) in instances {
        b = b.union(ed.instance_bounds(*id));
    }
    (!b.is_empty() && b.size() != DVec2::ZERO).then_some(b)
}

/// What a transformation takes along, as drawn (a wall by its faces, text and notes not): its
/// box instead when that is a great many curves.
fn outline_of(
    ed: &Editor,
    ids: &[EntityId],
    instances: &[(drift_core::InstanceId, drift_core::Instance)],
) -> Vec<Shape> {
    const MOST: usize = 2000;
    let owners = ed.wall_owners();
    let walls = moving_walls(&owners, ids);
    let of_wall = |id: &EntityId| owners.wall(*id).is_some_and(|w| walls.contains(&w));
    let made = (!walls.is_empty()).then(|| owners.generated_set());
    let curves = ids.iter().copied().filter(|id| !of_wall(id));
    let moves = ed.made_by_segments(&walls, ids);
    let faces = made.into_iter().flatten().filter(|id| moves(*id));
    let copies = instances.iter();
    let copies = copies.flat_map(|(id, _)| ed.doc.instance_shown(*id).into_iter().map(|i| i.shape));
    let shapes: Vec<Shape> = curves
        .chain(faces)
        .filter_map(|id| ed.doc.shape(id))
        .chain(copies)
        .filter(|s| !matches!(s, Shape::Point(_)))
        .take(MOST + 1)
        .collect();
    if shapes.len() <= MOST {
        return shapes;
    }
    frame_of(ed, ids, instances).map_or_else(Vec::new, |f| {
        let (a, c) = (f.min, f.max);
        let (b, d) = (DVec2::new(c.x, a.y), DVec2::new(a.x, c.y));
        [(a, b), (b, c), (c, d), (d, a)]
            .map(|(a, b)| Shape::Line { a, b })
            .into()
    })
}

/// Geometry and block copies.
type Transformed<'a> = (
    &'a [EntityId],
    &'a [(drift_core::InstanceId, drift_core::Instance)],
);

/// A picked picture being moved (G), turned (R) or scaled (S) with the pointer (#755), as
/// the selection is: it follows the pointer until a click or Enter, and Esc puts it back.
pub(super) struct PictureMove {
    id: drift_core::UnderlayId,
    how: PictureHow,
    /// The picture as it was.
    was: drift_core::Underlay,
    /// The middle of what shows of it: what it turns and scales about.
    pivot: DVec2,
    /// Where the pointer was when it began (once it is over the canvas).
    start: Option<DVec2>,
    /// An angle (degrees) or a factor typed.
    typed: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PictureHow {
    Move,
    Turn,
    Scale,
}

impl PictureMove {
    /// The angle turned through (degrees) or the factor scaled by, with the pointer at `at`.
    fn amount(&self, at: DVec2) -> f64 {
        let start = self.start.unwrap_or(at);
        let (from, to) = (start - self.pivot, at - self.pivot);
        match self.how {
            PictureHow::Move => 0.0,
            PictureHow::Turn => self.typed.unwrap_or_else(|| {
                if from.length() < 1e-9 || to.length() < 1e-9 {
                    0.0
                } else {
                    from.angle_to(to).to_degrees()
                }
            }),
            PictureHow::Scale => self
                .typed
                .filter(|f| *f > 0.0)
                .unwrap_or_else(|| {
                    if from.length() < 1e-9 {
                        1.0
                    } else {
                        to.length() / from.length()
                    }
                })
                .max(1e-6),
        }
    }

    /// The picture with the pointer at `at`.
    fn at(&self, at: DVec2) -> drift_core::Underlay {
        let mut u = self.was.clone();
        match self.how {
            PictureHow::Move => u.at += at - self.start.unwrap_or(at),
            PictureHow::Turn => u.angle = (self.was.angle + self.amount(at)).rem_euclid(360.0),
            PictureHow::Scale => u.scale = self.was.scale * self.amount(at),
        }
        if self.how != PictureHow::Move {
            // (About the pivot: the point of it there stays there.)
            u.at += self.pivot - u.to_world(self.was.to_local(self.pivot));
        }
        u
    }

    fn label(&self) -> &'static str {
        match self.how {
            PictureHow::Move => "Move picture",
            PictureHow::Turn => "Rotate picture",
            PictureHow::Scale => "Scale picture",
        }
    }
}

#[derive(Default)]
pub struct SelectTool {
    /// A picked picture's move, turn or scale, under way.
    pub(super) picture: Option<PictureMove>,
    pub(super) drag: Option<SelectDrag>,
    pub(super) grab: Option<Grab>,
    pub(super) spin: Option<super::rotate::Spin>,
    /// The Scale command, under way.
    pub(super) sizing: Option<super::scale::Sizing>,
    /// Where everything was when the current move or turn began.
    pub(super) rest: Option<Rest>,
    /// The box of what moves, when the move began.
    frame: Option<Bounds>,
    /// The directions X and Y follow in the moves to come (the coordinate base's).
    base_axes: Option<[DVec2; 2]>,
    /// What moves, turns or scales, as drawn when that began.
    outline: Option<Vec<Shape>>,
    /// The centroid of what moves, turns or scales, found when a new base point is asked for.
    pub(super) centre: Option<DVec2>,
    /// The lines ending at a point moved alone: each one's other end, with where that and the
    /// point were.
    own: Vec<(EntityId, [DVec2; 2])>,
    /// Those of them whose other end is still there.
    own_now: Vec<[DVec2; 2]>,
    /// What is around it.
    around: crate::objects::Neighbours,
    /// Lasso ([`EditPrefs::select_lasso`](crate::editor::EditPrefs)), as of the last
    /// input: for the hint.
    lasso_mode: bool,
    /// A click picks whole chains ([`EditPrefs::pick_chains`](crate::editor::EditPrefs)), as
    /// of the last input: for the hint.
    picks_chains: bool,
}

impl SelectTool {
    /// G, R or S with a picture picked and nothing else: start moving, turning or scaling
    /// it. Returns whether that began.
    fn start_picture(&mut self, key: ToolKey, pointer: Option<&Pointer>, ed: &mut Editor) -> bool {
        let how = match key {
            ToolKey::G => PictureHow::Move,
            ToolKey::R => PictureHow::Turn,
            ToolKey::Scale => PictureHow::Scale,
            _ => return false,
        };
        let Some(id) = ed.selected_underlay.filter(|id| ed.is_placed_picture(*id)) else {
            return false;
        };
        let others = !ed.selection.is_empty()
            || !ed.selected_instances.is_empty()
            || !ed.selected_texts.is_empty()
            || !ed.selected_fills.is_empty();
        let Some(was) = ed.doc.underlay(id).filter(|_| !others).cloned() else {
            return false;
        };
        if was.locked {
            ed.out.notice = Some(crate::underlays::PINNED.into());
            return true;
        }
        let pivot = was.to_world(was.local_bounds().center());
        ed.doc.begin();
        self.picture = Some(PictureMove {
            id,
            how,
            was,
            pivot,
            start: pointer.map(|p| p.raw),
            typed: None,
        });
        true
    }

    /// Input to a picture's move, turn or scale: it follows the pointer, and a click or
    /// Enter keeps it.
    fn picture_input(&mut self, input: Input, ed: &mut Editor) {
        let Some(m) = &mut self.picture else {
            return;
        };
        let at = match input {
            Input::Hover(p) | Input::Drag(p) | Input::DoubleClick(p) => Some((p.raw, false)),
            Input::Click(p, _) | Input::DragStart(p, _) | Input::DragEnd(p, _) => {
                Some((p.raw, true))
            }
            Input::Finish => None,
        };
        if let Some((at, _)) = at {
            m.start.get_or_insert(at);
            ed.doc.set_underlay(m.id, m.at(at));
        }
        if at.is_none_or(|(_, done)| done) {
            let label = m.label();
            self.picture = None;
            ed.commit(label);
        }
    }

    fn cancel_picture(&mut self, ed: &mut Editor) -> bool {
        if self.picture.take().is_none() {
            return false;
        }
        ed.doc.rollback();
        ed.sync();
        true
    }

    /// What a move, a turn or a scale under way takes along.
    fn transformed(&self) -> Option<Transformed<'_>> {
        if let Some(g) = &self.grab {
            return Some((&g.ids, &g.instances));
        }
        if let Some(s) = &self.spin {
            return Some((&s.ids, &s.instances));
        }
        if let Some(s) = &self.sizing {
            return Some((&s.frame.ids, &[]));
        }
        match &self.drag {
            Some(SelectDrag::Scale { frame, .. }) => Some((&frame.ids, &[])),
            _ => None,
        }
    }

    /// Before input: a move or turn that has ended forgets where things were.
    fn forget_rest(&mut self) {
        if self.transformed().is_none() {
            self.outline = None;
        }
        if self.grab.is_none() && self.spin.is_none() {
            self.rest = None;
            self.frame = None;
            self.around = Default::default();
            self.own.clear();
            self.own_now.clear();
        }
    }

    /// After input: a move or turn just begun remembers where everything is (nothing has
    /// moved yet when one starts).
    fn note_rest(&mut self, ed: &Editor) {
        if self.outline.is_none()
            && let Some((ids, instances)) = self.transformed()
        {
            self.outline = Some(outline_of(ed, ids, instances));
            if let Some(grab) = &mut self.grab {
                grab.base_axes = self.base_axes;
            }
        }
        if (self.grab.is_some() || self.spin.is_some()) && self.rest.is_none() {
            let moving = match (&self.grab, &self.spin) {
                (Some(grab), _) => Some(&grab.points),
                (None, spin) => spin.as_ref().map(|s| &s.points),
            };
            self.rest = moving.map(|points| Rest::of(&ed.doc, points));
            let frame = |g: &Grab| frame_of(ed, &g.ids, &g.instances);
            self.frame = self.grab.as_ref().and_then(frame);
            self.own = self
                .grab
                .as_ref()
                .map_or_else(Vec::new, |grab| lines_dragged_by_an_end(ed, grab));
            // (One its relations keep level or plumb can't turn: there is nothing to keep, and
            // sticking to it would only hold the move where it began.)
            if let Some(rest) = &self.rest {
                self.own.retain(|(q, _)| !rest.tied.contains(q));
            }
        }
        // (An end its relations pull along has no direction to keep.)
        if let Some(rest) = self.rest.as_ref().filter(|_| !self.own.is_empty()) {
            self.own_now.clear();
            let still = self
                .own
                .iter()
                .filter(|(q, _)| !rest.point_moved(&ed.doc, *q));
            self.own_now.extend(still.map(|(_, line)| *line));
        }
    }

    /// Start a modal move of the selection from the pointer.
    pub(super) fn start_grab(&mut self, p: &Pointer, ed: &mut Editor) -> bool {
        if self.drag.is_some() || self.grab.is_some() {
            return false;
        }
        // A selected region moves its boundary, based on its centroid.
        // A picked region (its outline is selected with it) moves from its centroid.
        let region = ed.region().filter(|r| {
            let outline = ed.region_curves(r);
            ed.selection.iter().all(|id| outline.contains(id))
        });
        // Lines picked by their midpoints move whole, as a drag of the midpoint moves them.
        let midpoints: Vec<EntityId> = ed
            .selected_midpoints
            .iter()
            .copied()
            .filter(|l| ed.doc.get(*l).is_some())
            .collect();
        let picked_geometry = !ed.selection.is_empty() || !midpoints.is_empty();
        // A picked fill or hatch moves the curves around it (it follows them).
        let fill = if !picked_geometry && region.is_none() {
            ed.selected_fill_curves()
        } else {
            None
        };
        let instances = ed.picked_instances();
        let riders = ed.riders();
        let (ids, base) = match (&region, fill) {
            (Some(r), _) => (ed.region_curves(r), r.centroid),
            (None, Some((ids, centre))) => (ids, centre),
            // Only copies of blocks: their insertion point is the base, or of several the
            // nearest, their centroid among them.
            (None, None) if !picked_geometry && !instances.is_empty() => {
                let centre = ed.picked_centre(&[], instances.iter().map(|(id, _)| *id));
                let base = instances
                    .iter()
                    .map(|(_, i)| i.at)
                    .chain(centre)
                    .min_by(|a, b| a.distance(p.raw).total_cmp(&b.distance(p.raw)));
                (Vec::new(), base.unwrap_or(p.raw))
            }
            // Only text and annotations: the first text's anchor (or note's label) is the base.
            (None, None) if !picked_geometry && !riders.is_empty() => {
                (Vec::new(), riders.base().unwrap_or(p.raw))
            }
            // Only midpoints: the one nearest the pointer is the base.
            (None, None) if ed.selection.is_empty() && !midpoints.is_empty() => {
                let middle = |l: &EntityId| match ed.doc.shape(*l) {
                    Some(Shape::Line { a, b }) => Some((a + b) / 2.0),
                    _ => None,
                };
                let base = midpoints
                    .iter()
                    .filter_map(middle)
                    .min_by(|a, b| a.distance(p.raw).total_cmp(&b.distance(p.raw)))
                    .unwrap_or(p.raw);
                (midpoints, base)
            }
            (None, None) => {
                let mut ids: Vec<EntityId> = ed.selection.iter().copied().collect();
                ids.extend(midpoints.into_iter().filter(|l| !ed.selection.contains(l)));
                let base = ed.move_base(&ids, p.raw, false);
                (ids, base)
            }
        };
        if ids.is_empty() && instances.is_empty() && riders.is_empty() {
            ed.out.notice = Some("Select something to move first".into());
            return true;
        }
        if ed.refuse_locked(&ids) {
            return true;
        }
        // (An offset's pieces follow its source: alone they can't be moved; with more picked
        // they are left out and follow. So are what walls and openings make: a wall's parts
        // follow its centreline, and an opening picked without its wall slides along it.)
        if instances.is_empty()
            && riders.is_empty()
            && !ed.guard_owned(&ids, crate::walls::Op::Move)
        {
            return true;
        }
        let moved = ed.movable_ids(&ids);
        if moved.ids.is_empty()
            && moved.slides.is_empty()
            && instances.is_empty()
            && riders.is_empty()
        {
            ed.out.notice = Some("That follows its wall: pick the wall to move it".into());
            return true;
        }
        let slides = slides_of(ed, &moved.slides);
        let ids = moved.ids;
        let arrays = ed.arrays_moving(&ids, &instances);
        let area = region.is_some() || (!picked_geometry && !ed.selected_fills.is_empty());
        ed.doc.begin();
        if area {
            ed.detach_for_move(&ids);
        }
        let points = ed.doc.defining_points(ids.iter().copied());
        self.grab = Some(Grab {
            slides,
            instances,
            arrays,
            riders,
            detach: area,
            ..Grab::new(ids, points, base, p.raw)
        });
        true
    }

    /// A drag that starts on a transform handle scales, stretches or turns what the box is
    /// around. True when it did.
    fn start_handle_drag(&mut self, p: &Pointer, ed: &mut Editor) -> bool {
        use crate::transform::Handle;
        let Some(frame) = ed.transform_box() else {
            return false;
        };
        match frame.handle_at(
            p.raw,
            crate::transform::handle_reach(p.tolerance),
            p.tolerance,
        ) {
            Some(Handle::Scale { x, y }) => {
                let points = ed.doc.defining_points(frame.ids.iter().copied());
                ed.doc.begin();
                self.drag = Some(SelectDrag::Scale {
                    frame,
                    points,
                    handle: (x, y),
                    press: p.raw,
                    applied: None,
                });
                true
            }
            Some(Handle::Turn { .. }) => self.start_turn(p, &frame, ed),
            None => false,
        }
    }

    /// A drag that starts on a handle of a picked sweep moves that corner, end or leg of its
    /// path, the handle itself landing on what it snaps to. True when it did.
    fn start_trim_drag(&mut self, p: &Pointer, ed: &mut Editor) -> bool {
        let Some(h) = ed.trim_handle_at(p.raw, p.tolerance) else {
            return false;
        };
        let joins = h.on_path.then_some(h.moves);
        self.grab_trim(&h, vec![h.moves], joins, p, ed);
        ed.hovered = None;
        true
    }

    /// A drag of a line of a sweep with that run alone picked moves the run square to itself,
    /// the rest staying on it, and the line lands on what the pointer snaps to. Picked whole, a
    /// sweep along a path that is there takes the path along. True when it did.
    fn start_run_drag(&mut self, id: EntityId, p: &Pointer, ed: &mut Editor) -> bool {
        let Some((sweep, run)) = ed.trim_run(id) else {
            return false;
        };
        let (Some(s), Some(line)) = (ed.doc.sweep(sweep).cloned(), ed.doc.shape(id)) else {
            return false;
        };
        let one = ed.trim_run_set(id).is_some_and(|set| set == ed.selection);
        let whole = ed.selection == ed.sweep_pick_set(sweep);
        // (Trim of one run, its path drawn for it, goes anywhere.)
        if !(one || whole) || s.own_path && (whole || s.source.len() < 2) {
            return false;
        }
        let at = line.point_at(drift_geom::param_of(&line, p.raw));
        let arc = matches!(ed.doc.shape(run), Some(Shape::Arc { .. }));
        let free = ed.path_moves(&s);
        let mut handle = TrimHandle {
            sweep,
            spot: TrimSpot::Leg,
            at,
            along: None,
            how: TrimMove::Along,
            moves: run,
            on_path: false,
        };
        let ids = if free && whole && s.source.len() > 1 {
            s.source.clone()
        } else {
            if !arc || !free {
                let Some((_, across)) = ed.leg_way(run, Some(at)) else {
                    return false;
                };
                let Some(how) = ed.leg_move(&s, run, across, free) else {
                    return false;
                };
                (handle.along, handle.how) = (Some(across), how);
            }
            vec![run]
        };
        self.grab_trim(&handle, ids, None, p, ed);
        true
    }

    /// Drag `ids`, a point or curves of a sweep's path, by a place of the trim, as `h` has it.
    fn grab_trim(
        &mut self,
        h: &TrimHandle,
        ids: Vec<EntityId>,
        joins: Option<EntityId>,
        p: &Pointer,
        ed: &mut Editor,
    ) {
        let mut of = ed.sweep_pick_set(h.sweep);
        of.extend(ed.doc.sweep(h.sweep).into_iter().flat_map(|s| &s.source));
        of.extend(ed.doc.defining_points(of.iter().copied()));
        let points = ed.doc.defining_points(ids.iter().copied());
        self.grab = Some(Grab {
            arrays: ed.arrays_moving(&ids, &[]),
            by_mouse: Some(MouseMove { point: joins }),
            units: Some(ed.doc.units()),
            lock: h.along.map(Lock::to),
            trim: Some(TrimDrag {
                sweep: h.sweep,
                of,
                how: h.how.clone(),
                along: h.along.unwrap_or_default(),
                was: ed.doc.shape(h.moves),
                now: h.at,
            }),
            ..Grab::new(ids, points, h.at, p.raw)
        });
        ed.doc.begin();
    }

    /// A drag that starts inside a picked area moves it (its outline), from its centroid.
    /// True when it did.
    fn start_region_drag(&mut self, p: &Pointer, ed: &mut Editor) -> bool {
        let Some(region) = ed.region().filter(|r| r.contains(p.raw)) else {
            return false;
        };
        let ids = ed.region_curves(&region);
        if !ed.selection.iter().all(|id| ids.contains(id)) || ids.iter().any(|id| ed.is_locked(*id))
        {
            return false;
        }
        self.grab_area(ids, region.centroid, p, ed);
        true
    }

    /// Confirm the move for the pointer at `target` (the modal move: G or Move, confirmed by
    /// a click, Enter or a typed value; a mouse drag's release is
    /// [`finish_mouse_move`](Self::finish_mouse_move)). A move that follows the pointer and
    /// is stopped, live or at the confirming place, keeps its preview, as a mouse drag does on letting go. Otherwise the final
    /// offset is applied again in one step from the original geometry, so typed and snapped
    /// moves land exactly. Where
    /// every part of the move went whole all along, the open move is kept and its points set
    /// where that one step puts them ([`Editor::land_whole_move`]): the same drawing and undo
    /// step, without rolling back and moving it all again.
    pub(super) fn confirm_grab(&mut self, ed: &mut Editor) {
        let Some(mut grab) = self.grab.take() else {
            return;
        };
        let offset = grab.offset();
        ed.region_motion = None;
        // Following the pointer, the confirming place is one more frame (it is the last hover's,
        // unless the pointer moved on since). Stopped, then or before
        // (`Editor::drag_stopped_in_move`), the move is kept where the preview put it. (Nothing
        // is applied again, so an area that let go of its neighbours is kept as it is too. Not a
        // typed offset: that names a place, and is moved to from the start, below.)
        if !grab.ids.is_empty() && !grab.typed_offset() {
            grab.apply(offset, ed);
            ed.region_motion = None;
            // Held where it began by its relations (a solve that met them with nothing moved,
            // no frame refused): nothing to keep, and the app says what holds it (#513).
            if !ed.drag_stopped_in_move() && self.note_stuck(&grab, ed) {
                ed.out.notice = Some("That can't move (it's held by its relations)".into());
                ed.doc.rollback();
                ed.sync();
                return;
            }
            if ed.drag_stopped_in_move() {
                if grab.applied == DVec2::ZERO {
                    // Back where it began, or stopped from its first frame: nothing moved.
                    if offset != DVec2::ZERO {
                        ed.out.notice = Some("That can't move (it's held by its relations)".into());
                        self.note_stuck(&grab, ed);
                    }
                    ed.doc.rollback();
                    ed.sync();
                    return;
                }
                if let Some(seed) = &mut ed.selected_region {
                    *seed += grab.applied;
                }
                ed.commit("Move");
                return;
            }
        }
        // A picked region moves with its outline.
        if let Some(seed) = &mut ed.selected_region {
            *seed += offset;
        }
        // (A move that let go of its neighbours made new points: applied again, it makes
        // others, so it goes the long way, as it did.)
        if !grab.detach && !grab.ids.is_empty() {
            ed.move_instances(&grab.instances, offset);
            if ed.land_whole_move(&grab.ids, offset, &grab.dragged()) {
                ed.slide_openings(&grab.slides, offset);
                ed.place_arrays(&grab.arrays, ArrayMotion::Move(offset));
                ed.place_riders(&grab.riders, &|p| p + offset);
                ed.commit("Move");
                return;
            }
        }
        ed.doc.rollback();
        if offset == DVec2::ZERO {
            ed.sync();
            return;
        }
        ed.doc.begin();
        ed.move_instances(&grab.instances, offset);
        // Applied again from the original geometry: let go of the neighbours again too
        // (the outline's points are new ones then).
        let dragged = if grab.detach {
            ed.detach_for_move(&grab.ids);
            ed.doc
                .defining_points(grab.ids.iter().copied())
                .iter()
                .copied()
                .flat_map(Param::point)
                .collect()
        } else {
            grab.dragged()
        };
        if !grab.ids.is_empty() && !ed.drag_with_arrays(&grab.ids, offset, &dragged, &grab.arrays) {
            // Too far for one solve (constraints pull the rest along): go in steps.
            const STEPS: u32 = 16;
            for _ in 0..STEPS {
                let step = offset / f64::from(STEPS);
                ed.drag_with_arrays(&grab.ids, step, &dragged, &grab.arrays);
            }
        }
        ed.slide_openings(&grab.slides, offset);
        ed.place_arrays(&grab.arrays, ArrayMotion::Move(offset));
        // After the geometry, so notes land where they're taken whatever their leaders did.
        ed.place_riders(&grab.riders, &|p| p + offset);
        ed.commit("Move");
    }

    /// The mouse button let go of a drag of the selection: it stays where the drag took it.
    /// A lone point dropped on another point joins it with Auto merge (else it is only placed
    /// there); on a midpoint or a curve, it keeps to it with Auto relations.
    fn finish_mouse_move(&mut self, p: &Pointer, ed: &mut Editor) {
        let Some(grab) = self.grab.take() else { return };
        // (What a handle of was dragged stays picked, whatever its path joined.)
        let trim = grab.trim.as_ref().map(|_| ed.picked_runs());
        // Moved by a typed distance, the point doesn't land on what is under the pointer:
        // nothing to join it to (or keep it on).
        let point = grab
            .by_mouse
            .and_then(|m| m.point)
            .filter(|_| grab.typed_distance().is_none());
        ed.region_motion = None;
        // Dropped where it began, held there by its relations, and joining nothing: nothing to
        // keep, and the app says what holds it (#513). (A drop that joins another point, or
        // keeps to a midpoint or a curve, is an edit of its own.)
        let joins = point.is_some()
            && (p.merge_point().is_some_and(|into| Some(into) != point)
                || p.midpoint_of().is_some()
                || p.on_curve().is_some());
        if !joins && self.note_stuck(&grab, ed) {
            ed.doc.rollback();
            ed.sync();
            return;
        }
        if point.is_none() && grab.applied == DVec2::ZERO {
            // Not moved after all: nothing to keep (not even a join let go).
            ed.doc.rollback();
            ed.sync();
            return;
        }
        if let Some(seed) = &mut ed.selected_region {
            *seed += grab.applied;
        }
        // (On another layer it is only held there, with automatic relations: #428.)
        if let (Some(from), Some(into)) = (point, p.merge_point())
            && from != into
        {
            if let Some(into) = join_target(ed, Some(from), into) {
                if from != into && ed.doc.merge_points(from, into).is_ok() {
                    ed.selection = [into].into();
                }
            } else if p.relations
                && !ed.is_made(into)
                && ed.is_build(from) == ed.is_build(into)
                && ed.doc.constraints_on(from).all(|c| {
                    !matches!(
                        ed.doc.constraint(c),
                        Some(&Constraint::Coincident { a, b })
                            if (a, b) == (from, into) || (a, b) == (into, from)
                    )
                })
            {
                let _ = ed
                    .doc
                    .add_constraint(Constraint::Coincident { a: from, b: into });
            }
        }
        // Dropped on a midpoint: keep it there.
        if let (Some(from), Some(line)) = (point, p.midpoint_of())
            && ed
                .doc
                .constraints_on(from)
                .all(|c| ed.doc.constraint(c) != Some(&Constraint::Midpoint { point: from, line }))
        {
            ed.add_snap_relation(Constraint::Midpoint { point: from, line });
        }
        // Dropped on a curve: keep it on the curve (refused for its own curves).
        if let (Some(from), Some(curve)) = (point, p.on_curve())
            && ed.doc.constraints_on(from).all(|c| {
                ed.doc.constraint(c) != Some(&Constraint::PointOnCurve { point: from, curve })
            })
        {
            ed.add_snap_relation(Constraint::PointOnCurve { point: from, curve });
            if p.on_crossing() {
                ed.hold_on_crossing(from, curve, p.pos());
            }
        }
        ed.commit(if trim.is_some() {
            "Reshape trim"
        } else {
            "Move"
        });
        if let Some(runs) = trim {
            ed.selection
                .retain(|e| ed.doc.get(*e).is_some_and(|e| !e.kind.is_point()));
            ed.pick_runs(&runs);
        }
    }

    /// A move that ends with none of what it moves moved, though the pointer went somewhere,
    /// and nothing riding along with it (copies, openings, text, notes): left for the app to
    /// explain what holds it (#513), and true, so the move is let go of rather than kept as an
    /// undo step that changes nothing. (Before any rollback: where things were when the move
    /// began is [`Rest`]'s.)
    fn note_stuck(&self, grab: &Grab, ed: &mut Editor) -> bool {
        let direction = grab.offset();
        if grab.ids.is_empty()
            || grab.points.is_empty()
            || direction.length() <= 1e-9
            || !grab.instances.is_empty()
            || !grab.slides.is_empty()
            || !grab.riders.only_names()
        {
            return false;
        }
        // (A reveal or a radius changes with no point of the path moved.)
        if grab.applied != DVec2::ZERO
            && (grab.trim.as_ref())
                .is_some_and(|t| matches!(t.how, TrimMove::Reveal { .. } | TrimMove::Radius { .. }))
        {
            return false;
        }
        let Some(rest) = &self.rest else {
            return false;
        };
        if grab.points.iter().any(|p| rest.point_moved(&ed.doc, *p)) {
            return false;
        }
        ed.out.stuck = Some(crate::editor::Stuck {
            ids: grab.ids.clone(),
            points: grab.points.iter().copied().collect(),
            direction,
        });
        true
    }

    pub(super) fn cancel_grab(&mut self, ed: &mut Editor) -> bool {
        let Some(grab) = self.grab.take() else {
            return false;
        };
        ed.region_motion = None;
        ed.doc.rollback();
        ed.sync();
        // A copy just made by Duplicate or Paste and not placed: it would sit stacked on the
        // original, so cancelling removes it (one step back, kept on Redo) and picks the
        // originals again (#264).
        if let Some(originals) = grab.from_copy
            && matches!(ed.history.undo_label(), Some("Duplicate" | "Paste"))
            && ed.undo()
        {
            ed.pick(&originals);
            ed.out.inform("Copy removed · Redo brings it back");
        }
        true
    }

    /// The points moving with a drag or grab (never snap targets): the defining points of
    /// everything moving.
    fn moving(&self) -> Option<&BTreeSet<EntityId>> {
        if let Some(grab) = &self.grab {
            return (!grab.picking_base).then_some(&grab.points);
        }
        if let Some(spin) = &self.spin {
            return (!spin.picking()).then_some(&spin.points);
        }
        if let Some(sizing) = &self.sizing {
            return (!sizing.picking()).then_some(&sizing.points);
        }
        None
    }
}

impl Tool for SelectTool {
    fn is_busy(&self) -> bool {
        self.drag.is_some()
            || self.grab.is_some()
            || self.spin.is_some()
            || self.sizing.is_some()
            || self.picture.is_some()
    }

    fn joins_points(&self) -> bool {
        self.grab
            .as_ref()
            .is_some_and(|g| g.by_mouse.is_some_and(|m| m.point.is_some()))
    }

    fn joins_from(&self) -> Option<EntityId> {
        self.grab.as_ref()?.by_mouse.as_ref()?.point
    }

    fn kind(&self) -> ToolKind {
        ToolKind::Select
    }

    fn is_modal(&self) -> bool {
        // (A mouse drag ends with the button: it isn't modal, though X / Y lock it.)
        self.grab.as_ref().is_some_and(|g| g.by_mouse.is_none())
            || self.spin.is_some()
            || self.sizing.is_some()
            || self.picture.is_some()
    }

    fn key(&mut self, key: ToolKey, pointer: Option<&Pointer>, ed: &mut Editor) -> bool {
        self.forget_rest();
        let used = self.key_select(key, pointer, ed);
        self.note_rest(ed);
        used
    }

    fn axis_lock(&self) -> Option<(DVec2, Axis)> {
        let grab = self.grab.as_ref()?;
        Some((grab.base, grab.lock?.axis))
    }

    fn axis_dirs(&self) -> [DVec2; 2] {
        self.grab.as_ref().map_or(local_axes::GLOBAL, |g| {
            g.lock.map_or_else(|| g.first_axes(), |lock| lock.axes)
        })
    }

    fn set_base_axes(&mut self, base: Option<BaseAxes>) {
        self.base_axes = base.map(|b| b.dirs);
    }

    fn follows_base(&self) -> bool {
        self.grab.as_ref().is_none_or(|g| {
            let by_line = g.lock.is_some_and(|l| l.by_line);
            g.base_axes.is_some() && !by_line
        })
    }

    fn local_axes(&self) -> Option<DVec2> {
        let grab = self.grab.as_ref().filter(|g| !g.picking_base)?;
        // (The coordinate base's are drawn on it.)
        let by_line = grab.lock.is_some_and(|l| l.by_line);
        by_line.then_some(grab.base + grab.applied)
    }

    fn began_at(&self) -> &[Shape] {
        // (Not while a point is picked, when everything is back where it began.)
        let away = if let Some(g) = &self.grab {
            !g.picking_base && g.applied != DVec2::ZERO
        } else if let Some(s) = &self.spin {
            !s.picking() && s.applied.is_some_and(|a| a != 0.0)
        } else if let Some(s) = &self.sizing {
            !s.picking() && s.applied.is_some_and(|(f, _)| f != 1.0)
        } else if let Some(SelectDrag::Scale { applied, .. }) = &self.drag {
            applied.is_some()
        } else {
            false
        };
        let outline = self.outline.as_deref().filter(|_| away);
        outline.unwrap_or_default()
    }

    fn fields(&self) -> &'static [&'static str] {
        if let Some(m) = &self.picture {
            return match m.how {
                PictureHow::Move => &[],
                PictureHow::Turn => &["Angle"],
                PictureHow::Scale => &["Factor"],
            };
        }
        if let Some(fields) = self.sizing_fields() {
            return fields;
        }
        if let Some(spin) = &self.spin {
            return if spin.picking() { &[] } else { &["Angle"] };
        }
        match &self.grab {
            Some(grab) if !grab.picking_base => {
                if grab.lock.is_some() {
                    &["Distance"]
                } else if grab.by_mouse.is_some() {
                    // A mouse drag takes a typed distance once it has left its base point.
                    if grab.left_base { &["Distance"] } else { &[] }
                } else if grab.base_axes.is_some() {
                    &["Along", "Across"]
                } else {
                    &["dX", "dY"]
                }
            }
            _ => &[],
        }
    }

    fn set_typed(&mut self, values: [Option<f64>; 2]) {
        if let Some(m) = &mut self.picture {
            m.typed = values[0];
        }
        if let Some(grab) = &mut self.grab {
            grab.typed = values;
        }
        if let Some(spin) = &mut self.spin {
            spin.typed = values[0];
        }
        if let Some(sizing) = &mut self.sizing {
            sizing.typed = values[0];
        }
    }

    fn commit_typed(&mut self, p: &Pointer, ed: &mut Editor) {
        if self.picture.is_some() {
            self.picture_input(Input::Click(*p, Modifiers::default()), ed);
            return;
        }
        // (Alt held as Enter is pressed: a scale's dimensions go with it.)
        if let Some(sizing) = &mut self.sizing {
            sizing.dims = p.alt;
        }
        // The pointer may be off the canvas while typing: the last offset stands.
        if self.grab.is_some() {
            self.confirm_grab(ed);
        }
        if self.spin.is_some() {
            self.confirm_spin(ed);
        }
        if self.sizing.is_some() {
            self.confirm_sizing(ed);
        }
    }

    fn measurement(&self, p: &Pointer) -> Option<String> {
        if let Some(m) = &self.picture {
            return Some(match m.how {
                PictureHow::Move => {
                    let d = p.raw - m.start.unwrap_or(p.raw);
                    format!("Move {}", p.units.format_readout(d.length()))
                }
                PictureHow::Turn => format!("{:.1}°", m.amount(p.raw)),
                PictureHow::Scale => format!("{:.1}%", m.amount(p.raw) * 100.0),
            });
        }
        if let Some(text) = self.sizing_measurement(p) {
            return Some(text);
        }
        if let Some(SelectDrag::Scale {
            applied,
            frame,
            handle,
            ..
        }) = &self.drag
        {
            let (_, s, dims) = (*applied)?;
            if dims {
                // The sizes the dimensions come to, along the axes that change.
                let size = (frame.bounds.max - frame.bounds.min) * s;
                let w = format!("W {}", p.units.format_readout(size.x));
                let h = format!("H {}", p.units.format_readout(size.y));
                let both = (s.x - s.y).abs() < 1e-9 || (handle.0 != 0 && handle.1 != 0);
                let text = match (handle.0 != 0, handle.1 != 0) {
                    _ if both => format!("{w}  {h}"),
                    (true, _) => w,
                    _ => h,
                };
                return Some(format!("{text} (dimensions too)"));
            }
            let percent = |f: f64| format!("{:.0}%", f * 100.0);
            let size = if (s.x - s.y).abs() < 1e-9 {
                percent(s.x)
            } else {
                format!("{} × {}", percent(s.x), percent(s.y))
            };
            return Some(format!("Scale {size}"));
        }
        if let Some(spin) = &self.spin {
            return Some(if spin.picking_pivot {
                "Pivot".into()
            } else if spin.picking_reference {
                "Reference".into()
            } else {
                format!("Angle {}", p.units.format_angle(spin.current()))
            });
        }
        let grab = self.grab.as_ref()?;
        if grab.picking_base {
            return Some("Base point".into());
        }
        if grab.by_mouse.is_some() && grab.lock.is_none() {
            return None;
        }
        let d = grab.offset();
        let length = |l: f64| p.units.format_readout(l);
        // (Trim is kept to its way by itself: how far it has gone is all there is to say.)
        if let Some(trim) = &grab.trim {
            let gone = match trim.how {
                TrimMove::Corner { .. } => trim.now - grab.base,
                _ => grab.applied,
            };
            return Some(length(gone.length()));
        }
        let lock = grab
            .lock
            .map_or(String::new(), |l| format!("  [{:?} locked]", l.axis));
        Some(match (grab.lock, grab.base_axes) {
            (Some(l), _) if l.is_local() => {
                let name = ["Along", "Across"][l.slot()];
                format!("{name} {}{lock}", length(d.dot(l.dir())))
            }
            (None, Some([x, y])) => format!(
                "Along {}  Across {}  D {}",
                length(d.dot(x)),
                length(d.dot(y)),
                length(d.length())
            ),
            _ => format!(
                "dX {}  dY {}  D {}{lock}",
                length(d.x),
                length(d.y),
                length(d.length())
            ),
        })
    }

    fn hint(&self) -> String {
        if let Some(m) = &self.picture {
            return match m.how {
                PictureHow::Move => "Moving the picture · click or Enter: keep · Esc: cancel",
                PictureHow::Turn => {
                    "Turning the picture about its middle · type an angle · click or Enter: \
                     keep · Esc: cancel"
                }
                PictureHow::Scale => {
                    "Scaling the picture about its middle · type a factor · click or Enter: \
                     keep · Esc: cancel"
                }
            }
            .into();
        }
        if let Some(hint) = self.sizing_hint() {
            return hint;
        }
        if let Some(spin) = &self.spin {
            return if spin.picking_pivot {
                "Click the pivot (snaps to points and the centroid) · Esc: cancel".into()
            } else if spin.picking_reference {
                "Click the reference: a point to turn from, e.g. along an edge (snaps) · \
                 Esc: cancel"
                    .into()
            } else {
                "Rotate: click / Enter to place · type an angle · 15° steps stick · B: pivot · \
                 R: by reference · Esc: cancel"
                    .into()
            };
        }
        if let Some(grab) = &self.grab {
            if let Some(trim) = grab.trim.as_ref().filter(|_| grab.lock.is_some()) {
                let what = match trim.how {
                    TrimMove::Reveal { .. } => "Setting the trim's reveal",
                    TrimMove::Bend => "Bending the trim",
                    _ => "Moving the trim",
                };
                return format!("{what} · type a distance · Esc to cancel");
            }
            let lock = match grab.lock {
                Some(_) => format!("{}: type a distance", grab.lock_hint()),
                None => grab.lock_hint().into(),
            };
            return if let Some(m) = grab.by_mouse {
                // How far it has moved, or the distance typed (drift-releases#25).
                let moving = match (grab.lock, grab.left_base, grab.units) {
                    (None, true, Some(units)) => Some(match grab.typed[0] {
                        Some(t) => format!("Moving · {} typed", units.format_readout(t)),
                        None => format!(
                            "Moving · {} · type a distance",
                            units.format_readout(grab.offset().length())
                        ),
                    }),
                    _ => None,
                };
                // (Moved by a typed distance, a point isn't joined to anything.)
                let joins = m.point.is_some() && grab.typed_distance().is_none();
                match (joins, moving) {
                    (true, Some(moving)) => format!(
                        "{moving} · drop on another point to join them · {lock} · Esc to cancel"
                    ),
                    (true, None) => {
                        format!("Drop on another point to join them · {lock} · Esc to cancel")
                    }
                    (false, Some(moving)) => format!("{moving} · {lock} · Esc to cancel"),
                    (false, None) => format!("Moving selection · {lock} · Esc to cancel"),
                }
            } else if grab.picking_base {
                "Click the base point (snaps to points and the centroid) · Esc: cancel".into()
            } else {
                let lock = grab.lock_hint();
                format!(
                    "Move: click / Enter to place · type offset · {lock} · B: base · Esc: cancel"
                )
            };
        }
        match &self.drag {
            Some(SelectDrag::Box { .. }) => {
                "Drag right for window selection, left for crossing selection".into()
            }
            Some(SelectDrag::Lasso { crossing, .. }) => {
                let kind = if *crossing == Some(true) {
                    "Crossing lasso: takes what it touches"
                } else {
                    "Window lasso: takes what is wholly inside"
                };
                format!("{kind} · Space: swap · release to select · Esc to cancel")
            }
            Some(SelectDrag::Text { .. }) => "Moving text · Esc to cancel".into(),
            Some(SelectDrag::Picture { .. }) => "Moving the picture · Esc to cancel".into(),
            Some(SelectDrag::Opening { .. }) => {
                "Sliding the opening along its wall (it keeps clear of corners; snaps to \
                 centred) · Esc to cancel"
                    .into()
            }
            Some(SelectDrag::Radius { .. }) => {
                "Resizing the circle (drag its centre to move it) · Esc to cancel".into()
            }
            Some(SelectDrag::Offset { .. } | SelectDrag::OffsetSides { .. }) => {
                "Changing the offset in steps: every side follows · Alt: freely · Esc to \
                 cancel"
                    .into()
            }
            Some(SelectDrag::Fillet { .. }) => {
                "Resizing the fillet in steps (Alt: freely) · Esc to cancel".into()
            }
            Some(SelectDrag::Scale { .. }) => "Scaling: dimensions hold · Shift: keep the \
                 shape · Ctrl: about the middle · Alt: scale the dimensions too · Esc to cancel"
                .into(),
            None => {
                let what = if self.lasso_mode {
                    "Lasso: drag round what to select (right first: window, left: crossing) · \
                     Shift adds · Ctrl toggles · Alt: box"
                } else {
                    "Click to select · Shift adds (the last picked is active) · Ctrl toggles · \
                     drag to move or box-select (Alt: lasso) · G move · R rotate · S scale"
                };
                let tab = if self.picks_chains {
                    "one curve"
                } else {
                    "chain"
                };
                format!("{what} · Tab: {tab}")
            }
        }
    }

    fn handle(&mut self, input: Input, ed: &mut Editor) {
        self.lasso_mode = ed.prefs.select_lasso;
        self.picks_chains = ed.prefs.pick_chains;
        self.forget_rest();
        ed.settle_open_array();
        self.handle_select(input, ed);
        self.note_rest(ed);
    }

    fn grab_from_copy(&mut self, originals: crate::clipboard::Picked) {
        if let Some(grab) = self.grab.as_mut().filter(|g| g.by_mouse.is_none()) {
            grab.from_copy = Some(originals);
        }
    }

    fn cancel(&mut self, ed: &mut Editor) -> bool {
        ed.pick_cycle.reset();
        ed.settle_open_array();
        if self.cancel_picture(ed)
            || self.cancel_grab(ed)
            || self.cancel_spin(ed)
            || self.cancel_sizing(ed)
        {
            return true;
        }
        match self.drag.take() {
            Some(
                SelectDrag::Radius { .. }
                | SelectDrag::Offset { .. }
                | SelectDrag::OffsetSides { .. }
                | SelectDrag::Fillet { .. }
                | SelectDrag::Text { .. }
                | SelectDrag::Picture { .. }
                | SelectDrag::Scale { .. }
                | SelectDrag::Opening { .. },
            ) => {
                ed.region_motion = None;
                ed.doc.rollback();
                ed.sync();
                true
            }
            Some(SelectDrag::Box { .. } | SelectDrag::Lasso { .. }) => true,
            // Esc first leaves an open array, then an open group.
            None if ed.close_open_array() => true,
            None if ed.open_group.is_some() => {
                ed.close_open_group();
                ed.expand_groups();
                true
            }
            None if !ed.selection.is_empty()
                || !ed.selected_midpoints.is_empty()
                || ed.selected_region.is_some()
                || !ed.selected_fills.is_empty()
                || !ed.selected_instances.is_empty()
                || ed.picks_annotations() =>
            {
                clear_all_picks(ed);
                true
            }
            None => false,
        }
    }

    fn overlay(&self) -> Option<Overlay> {
        if let Some(o) = self.spin_overlay() {
            return Some(o);
        }
        if let Some(o) = self.sizing_overlay() {
            return Some(o);
        }
        if let Some(grab) = self.grab.as_ref().filter(|g| g.by_mouse.is_none()) {
            return Some(Overlay::Move {
                base: grab.base,
                to: (!grab.picking_base).then(|| grab.base + grab.offset()),
            });
        }
        match &self.drag {
            Some(SelectDrag::Box {
                start,
                current,
                crossing,
            }) => {
                let (start, current) = (*start, *current);
                let mut rect = Bounds::from_point(start);
                rect.include(current);
                Some(Overlay::SelectionBox {
                    rect,
                    crossing: *crossing,
                })
            }
            Some(SelectDrag::Lasso { points, crossing }) => Some(Overlay::SelectionLasso {
                points: points.clone(),
                crossing: *crossing == Some(true),
            }),
            _ => None,
        }
    }

    fn wants_snap(&self) -> bool {
        // Moving, and rotating: a new pivot snaps to geometry and the grid; while turning,
        // a snap onto geometry gives an exact angle.
        self.grab.is_some() || self.spin.is_some() || self.sizing.is_some()
    }

    fn own_centre(&self) -> Option<DVec2> {
        let picking = self.grab.as_ref().is_some_and(|g| g.picking_base)
            || self.spin.as_ref().is_some_and(|s| s.picking_pivot)
            || self.sizing.as_ref().is_some_and(|s| s.picking_base);
        self.centre.filter(|_| picking)
    }

    fn snap_excludes(&self, ed: &Editor, id: EntityId) -> bool {
        // Nothing that moves with the selection (picking a grab's base point: anything,
        // typically a point of the selection). The moving points are every moving entity's
        // defining points, so set lookups cover the moving curves too. Whatever the solve has
        // pulled along since the move began moves with it too (#498).
        self.moving().is_some_and(|points| {
            points.contains(&id)
                || ed
                    .doc
                    .get(id)
                    .is_some_and(|e| e.kind.points().any(|q| points.contains(&q)))
                || self.rest.as_ref().is_some_and(|r| r.moved(&ed.doc, id))
                || (self.grab.iter()).any(|g| g.trim.as_ref().is_some_and(|t| t.of.contains(&id)))
        })
    }

    fn guide_excludes(&self, ed: &Editor, at: DVec2, tol: f64) -> bool {
        // No alignment guide from where a moving point started, or from where it is (#498).
        match (self.moving(), &self.rest) {
            (Some(points), Some(rest)) => rest.moving_point_at(&ed.doc, points, at, tol),
            (Some(points), None) => points
                .iter()
                .any(|q| ed.doc.point(*q).is_ok_and(|p| p.distance(at) <= tol)),
            _ => false,
        }
    }

    fn look_around(&mut self, ed: &Editor, view: Bounds) {
        if self.grab.as_ref().is_none_or(|g| g.picking_base) {
            return;
        }
        let mut around = std::mem::take(&mut self.around);
        // The faces a moving wall makes move with it.
        let owners = ed.wall_owners();
        let ids = self.grab.as_ref().map_or(&[][..], |g| &g.ids);
        let walls = moving_walls(&owners, ids);
        around.look(
            ed,
            view,
            0,
            |id| {
                self.snap_excludes(ed, id)
                    || owners.wall(id).is_some_and(|w| walls.contains(&w))
                    || self.rest.as_ref().is_some_and(|r| r.ties(&ed.doc, id))
            },
            |copy| self.snap_excludes_copy(copy),
        );
        self.around = around;
    }

    fn neighbours(&self, p: &Pointer) -> Option<(&crate::objects::Neighbours, Option<Bounds>)> {
        let grab = self.grab.as_ref().filter(|g| !g.picking_base)?;
        // (A copy just pasted, or G just pressed, stays put until the pointer moves.)
        if p.raw.distance(grab.start) <= 0.25 * p.tolerance {
            return None;
        }
        let own = self.frame.map(|f| Bounds {
            min: f.min - grab.base,
            max: f.max - grab.base,
        });
        Some((&self.around, own))
    }

    fn guided_point(&self, raw: DVec2) -> DVec2 {
        match &self.grab {
            Some(grab) if !grab.picking_base => grab.base + (raw - grab.start),
            _ => raw,
        }
    }

    fn refine_pointer(&self, p: &mut Pointer) {
        if let Some(grab) = self.grab.as_ref().filter(|g| !g.picking_base) {
            if grab.typed_offset() {
                p.guide = None;
            } else if let Some(lock) = grab.lock.filter(Lock::is_local) {
                // Along a line's direction, the base point stops where that comes level or plumb
                // with a source, or meets a line extended.
                p.objects = [None; 2];
                let u = lock.dir();
                let along = (p.raw - grab.start).dot(u);
                let stop = p.exact_snap().is_none().then(|| {
                    let u = u * along.signum();
                    crate::guides::along_to_source(p, grab.base, u, along.abs())
                });
                p.guide = stop.flatten().map(|(at, from)| Guide {
                    at,
                    kind: GuideKind::Aligned,
                    from: [None, Some(from)],
                });
            } else if let (Some(Lock { axis, .. }), Some(guide)) = (grab.lock, p.guide) {
                // Along a locked axis only the guide across it counts, and the base point
                // lands where they cross.
                let u = axis.dir();
                // Where a line extended crosses the way it goes.
                if guide.kind == GuideKind::Direction {
                    let along = (p.raw - grab.start).dot(u);
                    let stop = crate::guides::along_to_source(
                        p,
                        grab.base,
                        u * along.signum(),
                        along.abs(),
                    );
                    p.guide = stop.map(|(at, from)| Guide {
                        at,
                        kind: GuideKind::Direction,
                        from: [Some(from), None],
                    });
                    return;
                }
                let slot = usize::from(axis == Axis::Y);
                p.objects[1 - slot] = None;
                let from = guide.across(axis);
                p.guide = (from.is_some() || p.objects[slot].is_some()).then(|| Guide {
                    at: grab.base + u * (guide.at - grab.base).dot(u),
                    from: [from, None],
                    ..guide
                });
            } else if grab.lock.is_none() && p.keep_direction && p.exact_snap().is_none() {
                // A line pulled by its end keeps its direction, until pulled clearly off it.
                let at = if p.snap.is_some() {
                    p.raw
                } else {
                    grab.base + (p.raw - grab.start)
                };
                crate::guides::keep_direction(p, at, &self.own_now);
            }
        } else if self.spin.as_ref().is_some_and(|s| !s.picking())
            || self.sizing.as_ref().is_some_and(|s| !s.picking())
        {
            // A turn or a scale follows exact snaps and its own steps only.
            p.guide = None;
        }
    }

    fn reached_guide(&self, ed: &Editor, guide: &Guide) -> bool {
        // (A glance at what moves: a large move is checked on its first points.)
        const LOOK_AT: usize = 256;
        let Some(grab) = self.grab.as_ref().filter(|g| !g.picking_base) else {
            return true;
        };
        let near = |a: DVec2, b: DVec2| {
            a.distance(b) <= 1e3 * drift_core::tolerance::same(b.abs().max_element())
        };
        let now = match &grab.trim {
            Some(t) if t.how != TrimMove::Along => t.now,
            _ => grab.base + grab.applied,
        };
        near(now, guide.at)
            && self.rest.as_ref().is_none_or(|rest| {
                grab.points.iter().take(LOOK_AT).all(|id| {
                    match (rest.points.get(id), ed.doc.point(*id)) {
                        (Some(was), Ok(now)) => near(now, *was + grab.applied),
                        _ => true,
                    }
                })
            })
    }

    fn snap_excludes_copy(&self, id: drift_core::InstanceId) -> bool {
        let moving = match (&self.grab, &self.spin) {
            (Some(grab), _) if !grab.picking_base => &grab.instances,
            (None, Some(spin)) if !spin.picking() => &spin.instances,
            _ => return false,
        };
        moving.iter().any(|(i, _)| *i == id)
    }
}

impl SelectTool {
    fn handle_select(&mut self, input: Input, ed: &mut Editor) {
        if self.picture.is_some() {
            self.picture_input(input, ed);
            return;
        }
        if self.sizing_input(input, ed) {
            return;
        }
        if self.spin_input(input, ed) {
            return;
        }
        if let Some(grab) = &self.grab {
            ed.hovered = grab.by_mouse.and_then(|m| m.point);
            ed.hovered_midpoint = None;
            if grab.by_mouse.is_some() {
                self.mouse_move_input(input, ed);
            } else {
                self.modal_move_input(input, ed);
            }
            return;
        }
        match input {
            Input::Hover(p) => self.hover(&p, ed),
            Input::Click(p, mods) => {
                click(ed, &p, mods);
                ed.note_piece(p.raw);
                // (What Tab took alone is for one click or drag.)
                ed.forget_tab();
            }
            Input::DoubleClick(p) => double_click_input(ed, &p),
            Input::Finish => {}
            Input::DragStart(p, mods) => {
                self.drag_start(&p, mods, ed);
                ed.forget_chain_hover();
            }
            Input::Drag(p) => self.drag_to(&p, ed),
            Input::DragEnd(p, mods) => self.drag_end(&p, mods, ed),
        }
    }

    /// Input to a drag of the selection with the mouse: it follows the pointer until the
    /// button is let go.
    fn mouse_move_input(&mut self, input: Input, ed: &mut Editor) {
        let Some(grab) = &mut self.grab else { return };
        match input {
            Input::Hover(p) | Input::Drag(p) => {
                grab.note_line(&p);
                grab.delta = crate::modify::move_offset(grab.start, grab.base, &p);
                grab.heading(&p);
                let offset = grab.offset();
                grab.apply_trim(offset, ed);
            }
            Input::DragEnd(p, _) => {
                // A typed distance lands where it says, whatever was typed since the
                // last frame.
                if grab.typed_distance().is_some() {
                    let offset = grab.offset();
                    grab.apply_trim(offset, ed);
                }
                self.finish_mouse_move(&p, ed)
            }
            _ => {}
        }
    }

    /// Input to a modal move (G): it follows the pointer until a click or Enter confirms it.
    fn modal_move_input(&mut self, input: Input, ed: &mut Editor) {
        let Some(grab) = &mut self.grab else { return };
        match input {
            Input::Hover(p) | Input::Drag(p) => {
                grab.note_line(&p);
                if !grab.picking_base {
                    grab.delta = crate::modify::move_offset(grab.start, grab.base, &p);
                    let offset = grab.offset();
                    grab.apply(offset, ed);
                }
            }
            // Blender confirms on press; a click that turned into a drag still counts.
            Input::Click(p, _) | Input::DragStart(p, _) => {
                if grab.picking_base {
                    grab.base = p.pos();
                    grab.start = p.raw;
                    grab.delta = DVec2::ZERO;
                    grab.picking_base = false;
                    let last = p.lines.iter().flatten().last();
                    grab.base_line = local_axes::at_base_point(&p, ed).map(|a| (a, last.copied()));
                    grab.note_line(&p);
                } else {
                    grab.delta = crate::modify::move_offset(grab.start, grab.base, &p);
                    self.confirm_grab(ed);
                }
            }
            Input::Finish if !grab.picking_base => self.confirm_grab(ed),
            _ => {}
        }
    }

    /// The pointer moved with no move under way: what is under it is highlighted.
    fn hover(&mut self, p: &Pointer, ed: &mut Editor) {
        ed.pick_cycle.pointer_at(p.raw);
        // What Tab took; or on the spot of the last click, what the next click there picks.
        let tabbed = match self.drag {
            None => tab_pick(ed, p),
            Some(_) => None,
        };
        if tabbed.is_none() && !ed.pointer_down {
            ed.chain_again = None;
        }
        let next = match self.drag {
            None if tabbed.is_some() => Some(tabbed),
            None => hover_next(ed, p),
            Some(_) => None,
        };
        if ed.pick_cycle.hover_passes_annotation() {
            ed.hovered_annotation = None;
        }
        let target = match (self.drag.is_some(), next) {
            (true, _) => None,
            (false, Some(next)) => next,
            (false, None) => target_at(ed, p, Purpose::Hover),
        };
        ed.hovered = match &self.drag {
            Some(SelectDrag::Radius { circle, .. }) => Some(*circle),
            Some(SelectDrag::Fillet { arc }) => Some(*arc),
            _ => target.and_then(Pick::entity),
        };
        ed.hovered_midpoint = target.and_then(Pick::midpoint);
        ed.hovered_text = target.and_then(Pick::text);
        ed.hovered_instance = target.and_then(Pick::copy);
        // Inside a fill (and not on a curve or a copy of a block): the fill.
        ed.hovered_fill = target.and_then(Pick::fill);
        ed.hovered_seg = match target {
            Some(Pick::Wall(hit, _)) => Some(hit),
            _ => None,
        };
        // An arc's centre stays in reach on the way in from the arc (#259), over
        // empty canvas or a fill (a filled circle is filled all the way in).
        if self.drag.is_none() {
            ed.update_reach(
                target.and_then(Pick::entity),
                matches!(target, None | Some(Pick::Fill(_))),
                p.raw,
                p.tolerance,
            );
        }
        // A chain highlighted by Tab lasts while the pointer stays on it.
        if let Some((_, set)) = &ed.chain_preview
            && !ed.hovered.is_some_and(|h| set.contains(&h))
        {
            ed.chain_preview = None;
        }
        // The whole chain a click here would pick (#924).
        ed.light_chain(self.drag.is_none());
    }

    /// A drag began: on a transform handle, on something to resize, slide or move, or on
    /// nothing (a selection box).
    fn drag_start(&mut self, p: &Pointer, mods: Modifiers, ed: &mut Editor) {
        if is_plain(mods) && self.start_trim_drag(p, ed) || self.start_handle_drag(p, ed) {
            return;
        }
        // What Tab took, as was lit.
        let tabbed = if is_plain(mods) {
            tab_pick(ed, p)
        } else {
            None
        };
        // From the spot of a click again: what that click picked (the drag moves it,
        // not what a single click would take there).
        ed.pick_cycle.forget_if_changed(ed.doc.revision());
        let cycled = ed
            .pick_cycle
            .cycled_at(p.raw)
            .and_then(|(k, spot)| candidates_at(ed, &p.at(spot)).get(k).copied())
            .filter(|t| t.midpoint().is_none());
        let target = tabbed
            .or(cycled)
            .or_else(|| target_at(ed, p, Purpose::DragStart));
        // Tab took the one curve: the drag has it alone, whatever of its chain is picked.
        if is_plain(mods)
            && let Some(id) = target.and_then(Pick::entity)
            && ed.tab_took(id)
            && !ed.selection.iter().eq([&id])
        {
            pick_curve_alone(ed, id);
        }
        match target {
            // A piece of an offset, with nothing else picked: change the offset's
            // distance (with more picked, a drag moves the lot, the offset following
            // its source).
            Some(Pick::Geometry(Target::Entity(id)))
                if let Some(x) = ed.offset_of(id)
                    && ed.selection.iter().all(|s| ed.offset_of(*s) == Some(x)) =>
            {
                ed.selection = ed.offset_pick_set(x);
                ed.doc.begin();
                self.drag = Some(SelectDrag::Offset { id: x });
            }
            // A side of an offset from before #247, on its own: change the offset. (One not
            // picked, where a drag takes the whole chain, moves it.)
            Some(Pick::Geometry(Target::Entity(id)))
                if (ed.selection.is_empty() || ed.selection.iter().eq([&id]))
                    && (ed.selection.contains(&id) || ed.chain_to_pick(id).is_none())
                    && let Some((family, from)) = ed.offset_side_of(id) =>
            {
                ed.doc.begin();
                self.drag = Some(SelectDrag::OffsetSides { family, from });
            }
            Some(Pick::Geometry(Target::Entity(id))) => self.start_entity_drag(id, p, mods, ed),
            Some(Pick::Text(id)) => self.start_text_drag(id, p, mods, ed),
            Some(Pick::Copy(c)) => self.start_copy_drag(c, p, mods, ed),
            _ if ed.prefs.pick_filter.areas() && self.start_region_drag(p, ed) => {}
            // (No midpoints for a drag start: one from a line's middle moves the line.)
            _ => self.start_fill_drag_or_box(target, p, mods, ed),
        }
    }

    /// A drag from a curve or a point: it is picked if it wasn't, then it slides (an
    /// opening), is resized (a lone circle or fillet) or moves with the rest of the
    /// selection.
    fn start_entity_drag(&mut self, id: EntityId, p: &Pointer, mods: Modifiers, ed: &mut Editor) {
        // (A wall's face is picked when its segment is.)
        let set = ed.click_set(id);
        if !ed.selection.contains(&id) && !ed.set_picked(&set) {
            let whole = ed.clicked_whole(id);
            if is_plain(mods) {
                clear_for_entity_drag(ed);
                ed.set_picked_seg(None);
            }
            ed.selection.extend(&set);
            ed.add_picked_seg(whole);
            note_pick(ed, id, whole, set);
            ed.set_active(active_pick(ed, id));
        }
        if self.start_own_drag(id, p, ed) || self.start_run_drag(id, p, ed) {
            return;
        }
        let is_point = ed.doc.get(id).is_some_and(|e| e.kind.is_point());
        let point = (is_point && ed.selection.len() == 1).then_some(id);
        let ids: Vec<EntityId> = ed.selection.iter().copied().collect();
        let base = ed.move_base(&ids, p.raw, point.is_none());
        let grab = Grab::dragged_by_mouse(&ids, base, p.raw, point, ed);
        ed.doc.begin();
        self.grab = Some(grab);
    }

    /// The drags of `id` that aren't a move of the selection: an opening along its wall, a
    /// lone circle's radius, a lone fillet's size. True when one began.
    fn start_own_drag(&mut self, id: EntityId, p: &Pointer, ed: &mut Editor) -> bool {
        // An opening slides along its wall (picked by a click or a box: its
        // points and the walls' parts round it don't move themselves).
        if let Some(o) = ed.opening_moved_alone()
            && let Some(op) = ed.doc.opening(o)
            && let Some(host) = ed.opening_host(op.wall, op.seg)
            && let Some((u0, _)) = ed.opening_span(o)
        {
            ed.doc.begin();
            self.drag = Some(SelectDrag::Opening {
                id: o,
                press: host.seg.param(p.raw),
                from: u0,
            });
            return true;
        }
        // A lone circle grabbed by its edge resizes.
        if ed.selection.len() == 1
            && let Some(EntityKind::Circle { center, .. }) = ed.doc.get(id).map(|e| e.kind)
            && let Ok(center) = ed.doc.point(center)
        {
            ed.doc.begin();
            self.drag = Some(SelectDrag::Radius { circle: id, center });
            return true;
        }
        // A lone fillet grabbed by its arc is re-sized where it is.
        if ed.selection.len() == 1 && ed.fillet_at(id).is_some() {
            ed.doc.begin();
            self.drag = Some(SelectDrag::Fillet { arc: id });
            return true;
        }
        false
    }

    /// Sketch text: drag it by its body (and the rest of what is picked with it).
    fn start_text_drag(
        &mut self,
        id: drift_core::TextId,
        p: &Pointer,
        mods: Modifiers,
        ed: &mut Editor,
    ) {
        if !ed.selected_texts.contains(&id) {
            if is_plain(mods) {
                clear_for_text_drag(ed);
            }
            ed.selected_texts.insert(id);
        }
        let from = ed.doc.text(id).map_or(p.raw, |t| t.at);
        let alone = ed.selection.is_empty()
            && ed.selected_instances.is_empty()
            && ed.selected_texts.len() == 1
            && ed.picked_notes().is_empty();
        if alone {
            ed.doc.begin();
            self.drag = Some(SelectDrag::Text {
                id,
                start: p.raw,
                from,
            });
        } else {
            let ids: Vec<EntityId> = ed.selection.iter().copied().collect();
            let grab = Grab::dragged_by_mouse(&ids, from, p.raw, None, ed);
            ed.doc.begin();
            self.grab = Some(grab);
        }
    }

    /// A copy of a block: drag it (and the rest of the selection) by its insertion point.
    fn start_copy_drag(
        &mut self,
        c: drift_core::InstanceId,
        p: &Pointer,
        mods: Modifiers,
        ed: &mut Editor,
    ) {
        if !ed.selected_instances.contains(&c) {
            if is_plain(mods) {
                clear_for_copy_drag(ed);
            }
            ed.selected_instances.insert(c);
        }
        let ids: Vec<EntityId> = ed.selection.iter().copied().collect();
        // (Or by the centroid of all that is picked, if that is nearer.)
        let base = ed.doc.instance(c).map_or(p.raw, |i| i.at);
        let base = ed
            .picked_centre(&ids, ed.selected_instances.iter().copied())
            .filter(|centre| centre.distance(p.raw) < base.distance(p.raw))
            .unwrap_or(base);
        let grab = Grab::dragged_by_mouse(&ids, base, p.raw, None, ed);
        ed.doc.begin();
        self.grab = Some(grab);
    }

    /// Dragging inside a picked fill moves its area; elsewhere, box-select (with Alt, lasso).
    fn start_fill_drag_or_box(
        &mut self,
        target: Option<Pick>,
        p: &Pointer,
        mods: Modifiers,
        ed: &mut Editor,
    ) {
        let picked_fill = target
            .and_then(Pick::fill)
            .is_some_and(|f| ed.selected_fills.contains(&f));
        match picked_fill.then(|| ed.selected_fill_curves()).flatten() {
            Some((ids, _)) if ed.refuse_locked(&ids) => {}
            // (A wall's faces round the fill follow its centreline, as with G.)
            Some((ids, centre)) => {
                let ids = ed.movable_ids(&ids).ids;
                if ids.is_empty() {
                    ed.out.notice = Some("That follows its wall: pick the wall to move it".into());
                } else {
                    self.grab_area(ids, centre, p, ed);
                }
            }
            // A picture dragged by its body, with nothing else under the pointer: it is
            // picked and moves, as a curve does. A pinned one stays, and a box starts over
            // it (a background to draw on is pinned, as in Revit).
            None if target.is_none()
                && is_plain(mods)
                && let Some(id) = ed.picture_at(p.raw)
                && !ed.picture_pinned(id)
                && let Some(from) = ed.doc.underlay(id).map(|u| u.at) =>
            {
                if ed.selected_underlay != Some(id) {
                    clear_all_picks(ed);
                    ed.selected_underlay = Some(id);
                }
                ed.doc.begin();
                self.drag = Some(SelectDrag::Picture {
                    id,
                    start: p.raw,
                    from,
                });
            }
            None if mods.alt != ed.prefs.select_lasso => {
                self.drag = Some(SelectDrag::Lasso {
                    points: vec![p.raw],
                    crossing: None,
                });
            }
            None => {
                self.drag = Some(SelectDrag::Box {
                    start: p.raw,
                    current: p.raw,
                    crossing: false,
                });
            }
        }
    }

    /// Start a mouse drag of an area by its outline `ids`, from `base`: it lets go of the
    /// curves that aren't moving with it.
    fn grab_area(&mut self, ids: Vec<EntityId>, base: DVec2, p: &Pointer, ed: &mut Editor) {
        ed.doc.begin();
        ed.detach_for_move(&ids);
        let points = ed.doc.defining_points(ids.iter().copied());
        self.grab = Some(Grab {
            detach: true,
            by_mouse: Some(MouseMove::default()),
            ..Grab::new(ids, points, base, p.raw)
        });
    }

    /// The pointer moved in a drag that isn't a move of the selection.
    fn drag_to(&mut self, p: &Pointer, ed: &mut Editor) {
        match &mut self.drag {
            Some(SelectDrag::Box {
                start,
                current,
                crossing,
            }) => (*current, *crossing) = (p.raw, p.right_of(*start) < 0.0),
            Some(SelectDrag::Lasso { points, crossing }) => lasso_to(points, crossing, p),
            Some(SelectDrag::Opening { id, press, from }) => {
                drag_opening(ed, p, *id, *press, *from);
            }
            Some(SelectDrag::Scale {
                frame,
                points,
                handle,
                press,
                applied,
            }) => drag_scale(ed, p, frame, points, *handle, *press, applied),
            Some(SelectDrag::Text { id, start, from }) => {
                if let Some(mut t) = ed.doc.text(*id).cloned() {
                    t.at = *from + (p.raw - *start);
                    ed.doc.set_text(*id, t);
                }
            }
            Some(SelectDrag::Picture { id, start, from }) => {
                if let Some(mut u) = ed.doc.underlay(*id).cloned() {
                    u.at = *from + (p.raw - *start);
                    ed.doc.set_underlay(*id, u);
                }
            }
            Some(SelectDrag::Fillet { arc }) => drag_fillet(ed, p, *arc),
            Some(SelectDrag::Offset { id }) => {
                if let Some(d) = ed.offset_distance_at(*id, p.pos()) {
                    let d = offset_drag_distance(ed, p, d);
                    ed.drag_offset_distance(*id, d);
                }
            }
            Some(SelectDrag::OffsetSides { family, from }) => {
                if let Some(Shape::Line { a, b }) = ed.doc.shape(*from) {
                    let u = (b - a).normalize_or_zero();
                    let d = (p.pos() - a).perp_dot(u).abs();
                    let d = offset_drag_distance(ed, p, d);
                    ed.drag_offset(family, d);
                }
            }
            Some(SelectDrag::Radius { circle, center }) => {
                let r = p.pos().distance(*center);
                let current = drift_solver::radius_of(&ed.doc, *circle);
                if r > 1e-9 && current.is_some_and(|c| c != r) {
                    ed.drag_radius(*circle, r);
                }
            }
            None => {}
        }
    }

    /// The button was let go of a drag that isn't a move of the selection.
    fn drag_end(&mut self, p: &Pointer, mods: Modifiers, ed: &mut Editor) {
        match self.drag.take() {
            Some(SelectDrag::Box { start, .. }) => box_pick(ed, start, p, mods),
            Some(SelectDrag::Lasso {
                mut points,
                crossing,
            }) => {
                lasso_to(&mut points, &mut Some(crossing.unwrap_or(false)), p);
                lasso_pick(ed, points, crossing == Some(true), mods);
            }
            Some(SelectDrag::Radius { .. }) => {
                ed.commit("Resize circle");
            }
            Some(SelectDrag::Offset { .. } | SelectDrag::OffsetSides { .. }) => {
                ed.commit("Change offset");
            }
            Some(SelectDrag::Scale {
                frame,
                points,
                applied,
                ..
            }) => end_scale(ed, &frame, &points, applied),
            Some(SelectDrag::Fillet { .. }) => {
                ed.commit("Fillet radius");
            }
            Some(SelectDrag::Opening { .. }) => {
                ed.commit("Move opening");
            }
            Some(SelectDrag::Text { .. }) => {
                ed.commit("Move text");
            }
            Some(SelectDrag::Picture { .. }) => {
                ed.commit("Move picture");
            }
            None => {}
        }
    }

    fn key_select(&mut self, key: ToolKey, pointer: Option<&Pointer>, ed: &mut Editor) -> bool {
        // Space swaps a lasso between window and crossing (AutoCAD cycles its lasso so).
        if let Some(SelectDrag::Lasso { crossing, .. }) = &mut self.drag {
            if key == ToolKey::Space {
                *crossing = Some(*crossing != Some(true));
            }
            return true;
        }
        // (Other keys are swallowed while a picture moves, turns or scales.)
        if self.picture.is_some() {
            return true;
        }
        if self.spin.is_some() {
            return self.spin_key(key, ed);
        }
        if self.sizing.is_some() {
            return self.sizing_key(key, ed);
        }
        if self.grab.is_none() && self.start_picture(key, pointer, ed) {
            return true;
        }
        if key == ToolKey::Scale {
            return self.grab.is_none() && self.start_sizing(pointer, ed);
        }
        if key == ToolKey::R && self.grab.is_none() {
            return match pointer {
                Some(p) => self.start_spin(p, ed),
                None => false,
            };
        }
        match (key, &mut self.grab) {
            (ToolKey::G, None) => match pointer {
                Some(p) => self.start_grab(p, ed),
                None => false,
            },
            (ToolKey::X | ToolKey::Y, Some(grab)) if !grab.picking_base => {
                let axis = if key == ToolKey::X { Axis::X } else { Axis::Y };
                if let Some(p) = pointer {
                    grab.note_line(p);
                }
                grab.lock = Lock::next(grab.lock, axis, grab.first_axes(), grab.line_axes);
                let to = grab.offset();
                grab.apply(to, ed);
                if grab.applied != to && grab.by_mouse.is_none() {
                    // Refused (stopped on another way): from the start along the new one, as far
                    // as it goes, so that what the stop left off the axis isn't kept with the
                    // lock.
                    grab.apply(DVec2::ZERO, ed);
                    const STEPS: u32 = 16;
                    for k in 1..=STEPS {
                        let at = to * (f64::from(k) / f64::from(STEPS));
                        grab.apply(at, ed);
                        if grab.applied != at {
                            break;
                        }
                    }
                }
                true
            }
            // (A mouse drag keeps the base it was grabbed by.)
            (ToolKey::B, Some(grab)) if grab.by_mouse.is_none() => {
                // Put the geometry back while the new base is picked.
                grab.apply(DVec2::ZERO, ed);
                grab.picking_base = true;
                self.centre = ed.picked_centre(&grab.ids, grab.instances.iter().map(|(id, _)| *id));
                true
            }
            // Swallow other modal keys during a grab.
            (_, Some(_)) => true,
            _ => false,
        }
    }
}

/// No Shift and no Ctrl: a plain click or drag, which picks afresh.
fn is_plain(mods: Modifiers) -> bool {
    !mods.shift && !mods.command
}

/// A click on `item` with `mods`: Ctrl adds it or takes it away, Shift adds it, and a plain
/// click leaves it the only one in `picked`. True for the plain click, which lets go of other
/// kinds of pick too (each caller its own).
fn click_one<T: Ord>(picked: &mut BTreeSet<T>, item: T, mods: Modifiers) -> bool {
    if mods.command {
        toggle_each(picked, [item]);
        false
    } else if mods.shift {
        picked.insert(item);
        false
    } else {
        *picked = [item].into();
        true
    }
}

// What each way of picking afresh lets go of. They differ, and each is kept as it was: the
// doc comments say what stays picked.

/// Esc with something picked: every kind of pick is let go.
pub(super) fn clear_all_picks(ed: &mut Editor) {
    ed.selected_room = None;
    ed.selected_texts.clear();
    ed.selected_annotation = None;
    ed.annotation_picks.clear();
    ed.selected_instances.clear();
    ed.selection.clear();
    ed.selected_midpoints.clear();
    ed.selected_region = None;
    ed.selected_fills.clear();
}

/// A plain click on a chain highlighted by Tab. Texts, midpoints and annotations stay picked.
fn clear_for_chain_click(ed: &mut Editor) {
    ed.set_picked_seg(None);
    ed.selection.clear();
    ed.selected_fills.clear();
    ed.selected_instances.clear();
    ed.selected_region = None;
}

/// A plain drag from a curve or point that wasn't picked. Fills, a picked area and midpoints
/// stay picked.
fn clear_for_entity_drag(ed: &mut Editor) {
    ed.selection.clear();
    ed.selected_instances.clear();
    ed.selected_texts.clear();
    ed.selected_annotation = None;
    ed.annotation_picks.clear();
}

/// A plain drag from a sketch text that wasn't picked. A picked area and midpoints stay
/// picked.
fn clear_for_text_drag(ed: &mut Editor) {
    ed.selection.clear();
    ed.selected_instances.clear();
    ed.selected_fills.clear();
    ed.selected_texts.clear();
    ed.selected_annotation = None;
    ed.annotation_picks.clear();
}

/// A plain drag from a copy of a block that wasn't picked. Texts, annotations, a picked area
/// and midpoints stay picked.
fn clear_for_copy_drag(ed: &mut Editor) {
    ed.selection.clear();
    ed.selected_instances.clear();
    ed.selected_fills.clear();
}

/// A plain selection box. Midpoints stay picked.
fn clear_for_box(ed: &mut Editor) {
    ed.set_picked_seg(None);
    ed.selection.clear();
    ed.selected_instances.clear();
    ed.selected_texts.clear();
    ed.selected_fills.clear();
    ed.selected_region = None;
    ed.selected_annotation = None;
    ed.annotation_picks.clear();
}

/// A plain click on a sketch text (midpoints and annotations were let go before it).
fn clear_for_text_click(ed: &mut Editor) {
    ed.selection.clear();
    ed.selected_instances.clear();
    ed.selected_fills.clear();
    ed.selected_region = None;
}

/// A plain click on a copy of a block (midpoints, annotations and texts were let go before
/// it).
fn clear_for_copy_click(ed: &mut Editor) {
    ed.selection.clear();
    ed.selected_fills.clear();
    ed.selected_region = None;
}

/// A plain click that picks a set of curves by a fill (a wall's poché, a grouped shape):
/// the fills and the area picked are let go (the other kinds were before it).
fn clear_fills_and_region(ed: &mut Editor) {
    ed.selected_fills.clear();
    ed.selected_region = None;
}

/// Pick the shape of `fill` alone among fills and curves: the fill and its `outline`.
fn pick_shape(ed: &mut Editor, fill: drift_core::FillId, outline: Vec<EntityId>) {
    ed.selected_fills = [fill].into();
    ed.selection = outline.iter().copied().collect();
    ed.note_click(On::Inside, outline);
    ed.selected_region = None;
}

/// What picking `curves` picked: with the closed groups and the rest they are part of.
fn picked_with(ed: &Editor, curves: impl IntoIterator<Item = EntityId>) -> BTreeSet<EntityId> {
    let mut set = ed.pick_sets(curves);
    set.retain(|id| ed.selection.contains(id));
    set
}

/// What a click on `id` picked (`whole`: the wall it is of, which goes by the segment
/// clicked), noted for a relation made once.
fn note_pick(ed: &mut Editor, id: EntityId, whole: Option<BuildHit>, set: BTreeSet<EntityId>) {
    let seg = match whole {
        Some(BuildHit::Wall { wall, seg, .. }) => ed.seg_curve(wall, seg),
        _ => None,
    };
    ed.note_click(On::Part(seg.unwrap_or(id)), set);
}

/// A click with no move under way.
fn click(ed: &mut Editor, p: &Pointer, mods: Modifiers) {
    // The mark of an array's empty place: its copy is put back.
    // (Something drawn there is picked first.)
    if is_plain(mods)
        && let Some((id, place)) = ed.marked_place_at(p.raw, p.tolerance)
        && !matches!(
            target_at(ed, p, Purpose::Click),
            Some(Pick::Geometry(_) | Pick::Copy(_) | Pick::Text(_))
        )
    {
        if let Err(e) = ed.put_copies_back(id, &[place].into()) {
            ed.out.notice = Some(e.to_string());
        }
        return;
    }
    // A plain click picks afresh: the active element is the one it picks, if any.
    let plain = is_plain(mods);
    if plain {
        ed.set_active(None);
        ed.forget_clicks();
    }
    if click_chain(ed, mods) {
        return;
    }
    // A picked opening's flip arrow: flip it.
    if let Some((o, flip)) = ed.opening_arrow_at(p.raw, p.tolerance) {
        ed.flip_openings(&[o], flip);
        return;
    }
    if plain {
        ed.set_picked_seg(None);
    }
    let target = click_target(ed, p, mods);
    click_pick(ed, p, mods, target);
    // A placed picture (#755) is picked by a plain click on it where nothing drawn is, and
    // let go by a plain click on anything else, or on nothing.
    if plain {
        let picture = (target.is_none() && ed.selected_region.is_none())
            .then(|| ed.picture_at(p.raw))
            .flatten();
        match picture {
            Some(id) => {
                clear_all_picks(ed);
                ed.selected_underlay = Some(id);
                return;
            }
            None if ed
                .selected_underlay
                .is_some_and(|id| ed.is_placed_picture(id)) =>
            {
                ed.selected_underlay = None;
            }
            None => {}
        }
    }
    if target.is_none() && ed.selected_region.is_none() {
        filtered_out_click(ed, p);
    }
}

/// A chain highlighted by Tab: the click picks it (Shift adds it, Ctrl takes it away). True
/// when the click was on it. (The highlight ends with any click.)
fn click_chain(ed: &mut Editor, mods: Modifiers) -> bool {
    let Some((_, set)) = ed.chain_preview.take() else {
        return false;
    };
    let Some(h) = ed.hovered.filter(|h| set.contains(h)) else {
        return false;
    };
    if mods.command {
        ed.selection.retain(|id| !set.contains(id));
    } else {
        if !mods.shift {
            clear_for_chain_click(ed);
        }
        ed.selection.extend(&set);
        ed.expand_groups();
        // (No curve is active. The one clicked is still the one it goes by, once: of a wall,
        // the segment.)
        let set = picked_with(ed, set);
        let hit = ed.build_at(h);
        note_pick(ed, h, hit, set);
    }
    true
}

/// Double-click a group's member to edit inside the group.
fn double_click_input(ed: &mut Editor, p: &Pointer) {
    let mut first = None;
    // The double-click's second click went on to the next thing under the
    // pointer: back to what the first picked, which the double-click acts on.
    ed.pick_cycle.forget_if_changed(ed.doc.revision());
    if let Some((k, spot)) = ed.pick_cycle.step_back() {
        let target = candidates_at(ed, &p.at(spot)).get(k).copied();
        ed.set_active(None);
        ed.forget_clicks();
        ed.set_picked_seg(None);
        click_pick(ed, p, Modifiers::default(), target);
        first = target;
        if let Some((step, Some(len))) = ed.pick_cycle.position() {
            ed.out.inform(crate::pick_cycle::cycle_status(step, len));
        }
    }
    double_click(ed, p, first);
    // (A group or block may have opened: what's under the pointer changes.)
    ed.pick_cycle.reset();
}

/// An opening dragged along its wall: `press` is where the press was along its segment,
/// `from` where its first jamb was then.
fn drag_opening(ed: &mut Editor, p: &Pointer, o: drift_core::OpeningId, press: f64, from: f64) {
    if let Some(host) = ed
        .doc
        .opening(o)
        .and_then(|op| ed.opening_host(op.wall, op.seg))
    {
        let mut u0 = from + host.seg.param(p.raw) - press;
        // Centred, when near it.
        for snap in ed.opening_snaps(o) {
            if (u0 - snap).abs() <= 2.0 * p.tolerance {
                u0 = snap;
            }
        }
        ed.slide_opening(o, u0);
    }
}

/// A transform handle dragged: the geometry scales to the pointer, from the original each
/// time (`applied` is the scale in force).
fn drag_scale(
    ed: &mut Editor,
    p: &Pointer,
    frame: &crate::transform::TransformBox,
    points: &BTreeSet<EntityId>,
    handle: (i8, i8),
    press: DVec2,
    applied: &mut Option<(DVec2, DVec2, bool)>,
) {
    // Shift keeps the shape, Ctrl scales about the middle, Alt scales the
    // dimensions too (each as far as the stretch runs along it).
    let dims = p.alt;
    let anchor = frame.anchor(handle.0, handle.1, p.command);
    let keep_shape = p.shift || frame.uniform;
    let mut scale = crate::transform::scale_for(handle, anchor, press, p.raw, keep_shape);
    if dims && p.round_scale {
        // Round sizes, in steps that suit the zoom (as fillets are sized).
        let step = super::corners::round_step(p.tolerance * 1.5, p.units.length.is_metric());
        let size = frame.bounds.max - frame.bounds.min;
        scale = crate::transform::round_scale(scale, handle, size, step, keep_shape);
    }
    let wanted = Some((anchor, scale, dims));
    if wanted != *applied {
        ed.doc.rollback();
        ed.doc.begin();
        let arrays = ed.arrays_moving(&frame.ids, &[]);
        if ed.scale_geometry(&frame.ids, points, anchor, scale, dims, &arrays) {
            *applied = wanted;
        } else {
            // Impossible: stay at the last scale that worked.
            ed.doc.rollback();
            ed.doc.begin();
            if let Some((a, s, d)) = *applied {
                ed.scale_geometry(&frame.ids, points, a, s, d, &arrays);
            }
        }
        ed.region_motion =
            applied.map(|(anchor, scale, _)| crate::editor::RegionMotion::Scale { anchor, scale });
        ed.sync();
    }
}

/// A fillet's arc dragged: it is re-sized in place.
fn drag_fillet(ed: &mut Editor, p: &Pointer, arc: EntityId) {
    if let Some(f) = ed.fillet_at(arc) {
        let (half, room) = f.half_angle_and_room();
        let free = Pointer {
            alt: p.alt,
            units: p.units,
            ..Pointer::new(p.raw, p.tolerance)
        };
        if let Some(r) = super::corners::fillet_radius_at(f.corner, half, room, &free)
            && (r - f.radius).abs() > 1e-9
        {
            ed.drag_fillet(arc, r);
        }
    }
}

/// The distance a drag of an offset gives for the pointer's `d`: in round steps for the zoom
/// and the drawing's units, as a fillet drag; with Alt, freely (as precise as lengths show).
fn offset_drag_distance(ed: &Editor, p: &Pointer, d: f64) -> f64 {
    if p.alt {
        ed.shown_length(d)
    } else {
        let metric = ed.doc.units().length.is_metric();
        let step = super::corners::round_step(p.tolerance * 1.5, metric);
        ((d / step).round() * step).max(step)
    }
}

/// The curves and points a selection box or lasso takes, by the Selection filter.
fn area_found(ed: &Editor, area: &SelectArea, crossing: bool) -> Vec<EntityId> {
    let rect = &area.bounds();
    let hidden = ed.hidden_handles();
    // (No centre that isn't drawn, #259.)
    let ends = ed.shown_ends();
    let filter = ed.prefs.pick_filter;
    // Points without edges: every point in the box (a box otherwise takes
    // curves, and only standalone points).
    if !filter.geometry() && !filter.blocks() {
        Vec::new()
    } else if filter.has(crate::editor::PickKind::Points)
        && !filter.has(crate::editor::PickKind::Edges)
    {
        ed.index
            .query(*rect)
            .filter(|id| {
                matches!(ed.index.shape(*id), Some(q @ Shape::Point(_))
                        if area.takes_shape(q, false))
                    && ed.pickable(*id, &hidden)
                    && !ed.end_unseen(&ends, *id)
            })
            .collect()
    } else {
        ed.index
            .select_in(area, crossing)
            .into_iter()
            .filter(|id| ed.pickable(*id, &hidden) && !ed.end_unseen(&ends, *id))
            .collect()
    }
}

/// A selection box from `start` let go at `p`: what's in it is picked, added (Shift) or
/// toggled (Ctrl).
fn box_pick(ed: &mut Editor, start: DVec2, p: &Pointer, mods: Modifiers) {
    let mut rect = Bounds::from_point(start);
    rect.include(p.raw);
    let crossing = p.right_of(start) < 0.0;
    area_pick(ed, &SelectArea::Rect(rect), None, crossing, mods);
}

/// The farthest apart, in picking tolerances, a lasso keeps its points (closer ones are let
/// go as the pointer moves), and the most it keeps.
const LASSO_STEP: f64 = 0.5;
const LASSO_MOST: usize = 2048;

/// A lasso's pointer moved to `p`: a point is kept once it is a little way from the last,
/// and the first sideways move sets window (right) or crossing (left).
fn lasso_to(points: &mut Vec<DVec2>, crossing: &mut Option<bool>, p: &Pointer) {
    let step = (p.tolerance * LASSO_STEP).max(f64::MIN_POSITIVE);
    if let (None, Some(first)) = (*crossing, points.first()) {
        let dx = p.right_of(*first);
        if dx.abs() >= p.tolerance {
            *crossing = Some(dx < 0.0);
        }
    }
    if points
        .last()
        .is_none_or(|last| last.distance(p.raw) >= step)
    {
        points.push(p.raw);
    }
    // A very long lasso: every other point goes (the outline stays within a few steps).
    if points.len() > LASSO_MOST {
        let last = points.last().copied();
        let mut k = 0;
        points.retain(|_| {
            k += 1;
            k % 2 == 1
        });
        if points.last().copied() != last {
            points.extend(last);
        }
    }
}

/// A selection lasso let go: what's in it is picked, added (Shift) or toggled (Ctrl), as
/// with a box. One that encloses nothing (a stroke back and forth) picks as the box round it
/// would, as a box that thin does.
fn lasso_pick(ed: &mut Editor, points: Vec<DVec2>, crossing: bool, mods: Modifiers) {
    let Some(lasso) = drift_geom::Lasso::new(&points) else {
        let mut rect = Bounds::EMPTY;
        for p in &points {
            rect.include(*p);
        }
        if !rect.is_empty() {
            area_pick(ed, &SelectArea::Rect(rect), None, crossing, mods);
        }
        return;
    };
    area_pick(ed, &SelectArea::Lasso(&lasso), Some(points), crossing, mods);
}

/// What a selection box or lasso takes is picked, added (Shift) or toggled (Ctrl).
fn area_pick(
    ed: &mut Editor,
    area: &SelectArea,
    lasso: Option<Vec<DVec2>>,
    crossing: bool,
    mods: Modifiers,
) {
    let rect = area.bounds();
    let filter = ed.prefs.pick_filter;
    let mut found = area_found(ed, area, crossing);
    let mode = BoxMode::of(mods);
    let toggle = mode == BoxMode::Toggle;
    // A box picks no active element (none was picked last).
    ed.set_active(None);
    ed.settle_clicks();
    if mode == BoxMode::Replace {
        clear_for_box(ed);
        ed.forget_clicks();
    }
    let was = ed.selection.clone();
    let mut any = !found.is_empty();
    // (Inside a group or block open for editing, only what's in it: no copies
    // or texts, its own fills.)
    let scoped = ed.edit_scope().is_some();
    if filter.blocks() && !scoped {
        let mut copies: BTreeSet<_> = ed.instances_in_area(area, crossing).into_iter().collect();
        any |= !copies.is_empty();
        if toggle {
            // (An array goes whole: its curves, and its block copies.)
            let mut curves = found.iter().copied().collect();
            ed.widen_to_copies(&mut curves, &mut copies);
            found = curves.into_iter().collect();
            toggle_each(&mut ed.selected_instances, copies);
        } else {
            ed.selected_instances.extend(copies);
        }
    }
    let mut fills = Vec::new();
    if filter.fills() {
        fills = ed.fills_in_area(area, crossing);
        fills.retain(|f| ed.fill_in_scope(*f));
        any |= !fills.is_empty();
    }
    if toggle {
        ed.toggle_in_box(found, fills);
    } else {
        ed.selection.extend(found);
        ed.expand_groups();
        ed.selected_fills.extend(fills);
    }
    ed.note_several(&was);
    if filter.texts() && !scoped {
        let texts = ed.texts_in_area(area, crossing);
        any |= !texts.is_empty();
        if toggle {
            toggle_each(&mut ed.selected_texts, texts);
        } else {
            ed.selected_texts.extend(texts);
        }
    }
    if !any && mode == BoxMode::Replace {
        ed.open_array = None;
    }
    if !any && !filter.is_all() {
        filtered_out_box(ed, area, crossing);
    }
    // Dimensions and annotations are laid out on screen: the app picks them.
    ed.out.box_pick = Some(crate::picks::BoxPick {
        rect,
        crossing,
        mode,
        lasso,
    });
}

/// A transform handle let go: the scale `applied` last is applied again in one step from
/// the original geometry.
pub(super) fn end_scale(
    ed: &mut Editor,
    frame: &crate::transform::TransformBox,
    points: &BTreeSet<EntityId>,
    applied: Option<(DVec2, DVec2, bool)>,
) {
    ed.region_motion = None;
    // Applied again in one step from the original geometry.
    ed.doc.rollback();
    if let Some((anchor, scale, dims)) = applied.filter(|(_, s, _)| *s != DVec2::ONE) {
        let was = ed.bounds_of(&frame.ids);
        ed.doc.begin();
        let arrays = ed.arrays_moving(&frame.ids, &[]);
        if ed.scale_geometry(&frame.ids, points, anchor, scale, dims, &arrays) {
            if let Some(seed) = &mut ed.selected_region {
                *seed = anchor + (*seed - anchor) * scale;
            }
            // Dimensions held it all at its size: say so, and how to scale
            // them with it, rather than seem to do nothing.
            // (Not where an array's places spread, what is at them the size it was.)
            let held = !dims && !ed.laid_out_otherwise(&arrays);
            if held && scale_held(ed, frame, was, scale) {
                ed.doc.rollback();
                ed.out.notice = Some(
                    "Its size is held by a dimension: hold Alt while you scale \
                     to change the dimension too, or edit its value"
                        .into(),
                );
            } else {
                ed.commit("Scale");
            }
        } else {
            ed.doc.rollback();
            ed.out.notice = Some("Can't scale that far".into());
        }
    }
    ed.sync();
}

/// Whether what `frame` is around is still the size it was, along every axis `scale`
/// changes.
fn scale_held(
    ed: &Editor,
    frame: &crate::transform::TransformBox,
    was: Option<Bounds>,
    scale: DVec2,
) -> bool {
    // (Of the same curves both times: the frame may be round an array's copies too.)
    let was = was.unwrap_or(frame.bounds);
    ed.bounds_of(&frame.ids).is_some_and(|after| {
        let (was, now) = (was.max - was.min, after.max - after.min);
        let same = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.max(1.0);
        (scale.x == 1.0 || same(was.x, now.x)) && (scale.y == 1.0 || same(was.y, now.y))
    })
}

/// The active element a click on `id` makes (#333): `id` itself, unless the click picks a
/// whole group, wall, opening or offset.
fn active_pick(ed: &Editor, id: EntityId) -> Option<EntityId> {
    // (Of a whole chain, the curve clicked.)
    if ed.chain_to_pick(id).is_some() {
        return Some(id);
    }
    let set = ed.click_set(id);
    match ed.clicked_whole(id) {
        // (A wall's segment, by its centreline.)
        Some(BuildHit::Wall { .. }) if set.len() == 1 => set.first().copied(),
        _ => (set.len() == 1 && set.contains(&id)).then_some(id),
    }
}

/// A click that picked nothing with the Selection filter narrowed: what it would have picked
/// without the filter, for the app to say (#496).
fn filtered_out_click(ed: &mut Editor, p: &Pointer) {
    use crate::editor::PickKind;
    let filter = ed.prefs.pick_filter;
    if filter.is_all() {
        return;
    }
    ed.prefs.pick_filter = crate::editor::PickFilter::ALL;
    let hit = target_at(ed, p, Purpose::Click);
    let area = hit.is_none() && !ed.regions_need_fill() && ed.visible_region_at(p.raw).is_some();
    ed.prefs.pick_filter = filter;
    let kind = match hit {
        Some(Pick::Geometry(Target::Midpoint(_))) if filter.has(PickKind::Points) => {
            Some(PickKind::Edges)
        }
        Some(Pick::Geometry(Target::Midpoint(_))) => Some(PickKind::Points),
        Some(Pick::Geometry(Target::Entity(id))) => {
            if ed.doc.get(id).is_some_and(|e| e.kind.is_point()) {
                Some(PickKind::Points)
            } else {
                Some(PickKind::Edges)
            }
        }
        Some(Pick::Text(_)) => Some(PickKind::Text),
        Some(Pick::Copy(_)) => Some(PickKind::Blocks),
        Some(Pick::Fill(_) | Pick::Wall(..)) => Some(PickKind::Fills),
        None if area => Some(PickKind::Areas),
        None => None,
    };
    ed.out.filtered_out = Some(crate::editor::FilteredOut {
        kinds: kind.filter(|k| !filter.has(*k)).into_iter().collect(),
        rect: Bounds::from_point(p.raw),
        boxed: false,
        crossing: false,
    });
}

/// A box that picked nothing with the Selection filter narrowed: the kinds it would have picked
/// without the filter, for the app to say (#496).
fn filtered_out_box(ed: &mut Editor, area: &SelectArea, crossing: bool) {
    use crate::editor::PickKind;
    let rect = area.bounds();
    let filter = ed.prefs.pick_filter;
    let hidden = ed.hidden_handles();
    let scoped = ed.edit_scope().is_some();
    let mut kinds = Vec::new();
    let mut add = |k: PickKind| {
        if !filter.has(k) && !kinds.contains(&k) {
            kinds.push(k);
        }
    };
    for id in ed.index.select_in(area, crossing) {
        if ed.is_locked(id) || hidden.contains(&id) || !ed.in_scope(id) {
            continue;
        }
        let point = ed.doc.get(id).is_some_and(|e| e.kind.is_point());
        add(if point {
            PickKind::Points
        } else {
            PickKind::Edges
        });
    }
    if !scoped && !ed.instances_in_area(area, crossing).is_empty() {
        add(PickKind::Blocks);
    }
    let fills = ed.fills_in_area(area, crossing);
    if fills.into_iter().any(|f| ed.fill_in_scope(f)) {
        add(PickKind::Fills);
    }
    if !scoped && !ed.texts_in_area(area, crossing).is_empty() {
        add(PickKind::Text);
    }
    kinds.sort_by_key(|k| PickKind::ALL.iter().position(|a| a == k));
    ed.out.filtered_out = Some(crate::editor::FilteredOut {
        kinds,
        rect,
        boxed: true,
        crossing,
    });
}

/// What a click takes: with Shift or Ctrl what a single click picks; a plain click on the
/// spot of the last one, the next of what is under the pointer there (see
/// [`crate::pick_cycle`]). What Tab took, before any of it.
fn click_target(ed: &mut Editor, p: &Pointer, mods: Modifiers) -> Option<Pick> {
    let tabbed = tab_pick(ed, p);
    if mods.shift || mods.command {
        ed.pick_cycle.reset();
        return tabbed.or_else(|| target_at(ed, p, Purpose::Click));
    }
    if let Some(handed) = ed.pick_cycle.take_handed() {
        return tabbed.or(handed);
    }
    let step = cycle_step(ed, p, 0);
    if tabbed.is_some() {
        return tabbed;
    }
    match step {
        Step::Tool(pick) => pick,
        // (No annotations ahead of the tool's.)
        Step::Lead => None,
    }
}

/// Pick `target` (or what's there for an empty area at `p`), as a click with `mods` does.
///
/// The order matters: each kind of pick is tried in turn, and a plain click lets go of a
/// kind only once the click has turned out not to be on one of the kinds before it.
fn click_pick(ed: &mut Editor, p: &Pointer, mods: Modifiers, target: Option<Pick>) {
    let plain = is_plain(mods);
    if let Some(line) = target.and_then(Pick::midpoint) {
        if click_one(&mut ed.selected_midpoints, line, mods) {
            ed.selection.clear();
        }
        if ed.selected_midpoints.contains(&line) {
            ed.note_click(On::Midpoint(line), [line]);
        }
        return;
    }
    if plain {
        ed.selected_midpoints.clear();
        // (A click on a dimension or annotation is the app's: this one is off
        // them.)
        ed.selected_annotation = None;
        ed.annotation_picks.clear();
    }
    let hit = target.and_then(Pick::entity);
    // The wall or opening it picks whole, and which part of it is there.
    let whole = hit.and_then(|id| ed.clicked_whole(id));
    let filter = ed.prefs.pick_filter;
    // Sketch text (anywhere in its box): Shift adds it, Ctrl adds or takes it away.
    if let Some(t) = target.and_then(Pick::text) {
        if click_one(&mut ed.selected_texts, t, mods) {
            clear_for_text_click(ed);
        }
        return;
    }
    if plain {
        ed.selected_texts.clear();
    }
    // An array's copy, by a curve, its fill (but for Alt, below) or its block copy: the
    // array, or in the open one the copy.
    let part = match target {
        Some(Pick::Geometry(Target::Entity(id))) => Some(CopyPart::Entity(id)),
        Some(Pick::Copy(i)) => Some(CopyPart::Block(i)),
        Some(Pick::Fill(f)) if !mods.alt => Some(CopyPart::Fill(f)),
        _ => None,
    };
    if let Some(part) = part
        && ed.click_copy(part, mods.shift, mods.command)
    {
        return;
    }
    if plain {
        ed.open_array = None;
    }
    // A copy of a block (on its curves, or inside it).
    // (Only outside a group or block open for editing: inside one, nothing
    // outside it is hit, and only Esc or Finish editing leaves it.)
    if let Some(c) = target.and_then(Pick::copy) {
        if click_one(&mut ed.selected_instances, c, mods) {
            clear_for_copy_click(ed);
        }
        return;
    }
    if plain {
        ed.selected_instances.clear();
    }
    // Clicking inside a fill (not on a curve) picks the fill: a shape's fill picks
    // the shape, its outline with it (so Duplicate, Copy, Move and Delete act on
    // all of it). Inside another closed area, the region.
    let fill = target.and_then(Pick::fill);
    // Inside a wall's poché: its segment there (the nearest, where walls merge).
    if let Some(Pick::Wall(hit, _)) = target
        && !ed.wall_curves(hit.wall()).is_empty()
    {
        click_wall(ed, hit, mods);
        if plain {
            clear_fills_and_region(ed);
        }
        ed.sync_group_fills();
        return;
    }
    // Alt-click inside a shape (not in a closed group): its fill alone, to align
    // its pattern without the transform handles.
    if mods.alt
        && plain
        && let Some(f) = fill
        && ed.fill_group(f).is_none()
        && ed.shape_outline(f).is_some()
    {
        ed.pick_fill_alone(f);
        return;
    }
    match fill {
        Some(f) => {
            if !click_grouped_shape(ed, f, mods) {
                click_fill(ed, f, mods);
            }
            return;
        }
        None if plain => ed.selected_fills.clear(),
        None => {}
    }
    ed.selected_region = match hit {
        // (A filled area was picked as its fill above: with areas picked only
        // where filled, an empty outline's inside picks nothing.)
        // (Not one outlined by hidden curves.)
        None if filter.areas() && !ed.regions_need_fill() => {
            ed.visible_region_at(p.raw).map(|_| p.raw)
        }
        _ => None,
    };
    match hit {
        Some(id) => click_entity(ed, id, whole, mods),
        None => click_area(ed, mods),
    }
    ed.sync_group_fills();
}

/// A click on a part of a wall (a face, an end, its poché, its centreline): the segment it
/// is of, or the whole wall where that can't be picked alone ([`Editor::clicked_set`]).
/// Shift adds it, Ctrl adds or takes it away.
fn click_wall(ed: &mut Editor, hit: BuildHit, mods: Modifiers) {
    let BuildHit::Wall { wall, seg, .. } = hit else {
        return;
    };
    let set = ed.clicked_set(hit);
    if mods.command && ed.set_picked(&set) {
        ed.selection.retain(|e| !set.contains(e));
        return;
    }
    // The segment clicked is the active one, unless it was added with a whole wall.
    let curve = ed.seg_curve(wall, seg);
    if is_plain(mods) {
        ed.selection = set.clone();
        ed.set_picked_seg(Some(hit));
        if let Some(c) = curve {
            ed.note_click(On::Part(c), set);
        }
        ed.set_active(curve);
    } else {
        // (Another segment of a wall that was active: that one is now.)
        let active_here = ed
            .active()
            .is_some_and(|a| ed.wall_curves(wall).contains(&a));
        let alone = set.len() == 1;
        ed.selection.extend(&set);
        ed.add_picked_seg(Some(hit));
        if let Some(c) = curve {
            ed.note_click(On::Part(c), set);
        }
        ed.set_active(curve.filter(|_| alone || active_here));
    }
}

/// A click inside the fill `f` of a shape in a group (not the open one): it picks the whole
/// group, as a click on its outline does. False when `f` isn't such a shape's.
fn click_grouped_shape(ed: &mut Editor, f: drift_core::FillId, mods: Modifiers) -> bool {
    if ed.fill_group(f).is_none() {
        return false;
    }
    let Some(&first) = ed.shape_outline(f).as_ref().and_then(|o| o.first()) else {
        return false;
    };
    let set = ed.pick_set(first);
    if mods.command && ed.selection.contains(&first) {
        ed.selection.retain(|e| !set.contains(e));
    } else {
        if mods.shift || mods.command {
            ed.selection.extend(&set);
        } else {
            ed.selection = set.clone();
            clear_fills_and_region(ed);
        }
        ed.note_click(On::Inside, set);
    }
    ed.sync_group_fills();
    true
}

/// A click inside the fill `f` (not a grouped shape's): the fill, and a shape's outline
/// with it.
fn click_fill(ed: &mut Editor, f: drift_core::FillId, mods: Modifiers) {
    // (With edges filtered out, the fill alone.)
    let outline = if ed.prefs.pick_filter.has(crate::editor::PickKind::Edges) {
        ed.shape_outline(f).unwrap_or_default()
    } else {
        Vec::new()
    };
    if mods.command {
        if ed.selected_fills.remove(&f) {
            for c in &outline {
                ed.selection.remove(c);
            }
        } else {
            ed.selected_fills.insert(f);
            ed.selection.extend(&outline);
            ed.note_click(On::Inside, outline);
        }
    } else if mods.shift {
        ed.selected_fills.insert(f);
        ed.selection.extend(&outline);
        ed.note_click(On::Inside, outline);
    } else {
        pick_shape(ed, f, outline);
    }
}

/// A click on the curve or point `id` (`whole`: the wall or opening it is of).
fn click_entity(ed: &mut Editor, id: EntityId, whole: Option<BuildHit>, mods: Modifiers) {
    if let Some(hit @ BuildHit::Wall { .. }) = whole {
        click_wall(ed, hit, mods);
        return;
    }
    // (An opening's part picks it all.)
    let chain = ed.chain_to_pick(id);
    let set = match whole.map(|w| ed.picked_by(w)) {
        Some(set) if !set.is_empty() => set,
        _ => match &chain {
            Some(chain) => (**chain).clone(),
            None => ed.trim_run_set(id).unwrap_or_else(|| ed.pick_set(id)),
        },
    };
    let picked = ed.selection.contains(&id) || ed.sweep_of(id).is_some() && ed.set_picked(&set);
    if mods.command && picked {
        ed.selection.retain(|e| !set.contains(e));
        ed.drop_lone_miters();
        if chain.is_some() {
            drop_fills_of(ed, &set);
        }
    } else {
        // (Shift-click of an element already picked makes it the active one; of a chain, the
        // curve clicked.)
        let alone = chain.is_some() || (set.len() == 1 && set.contains(&id));
        if is_plain(mods) {
            ed.selection = set.clone();
        } else {
            ed.selection.extend(&set);
        }
        note_pick(ed, id, whole, set);
        ed.set_active(alone.then_some(id));
    }
}

/// A click on nothing, inside a closed area (with no fill): its outline curves.
fn click_area(ed: &mut Editor, mods: Modifiers) {
    let curves: Vec<EntityId> = match ed.region() {
        Some(r) => ed
            .region_curves(&r)
            .into_iter()
            .filter(|id| !ed.is_locked(*id))
            .collect(),
        None => Vec::new(),
    };
    if is_plain(mods) {
        ed.selection.clear();
    }
    ed.selection.extend(&curves);
    ed.expand_groups();
    let set = picked_with(ed, curves);
    // (An area may be between lines that aren't joined: those are several things.)
    let one = set.first().is_some_and(|first| {
        ed.whole_chain(*first).is_some_and(|c| *c == set) || ed.pick_set(*first) == set
    });
    ed.note_click(if one { On::Inside } else { On::Several }, set);
}

/// A double-click on a wall: the whole wall, every segment; or, in a closed group, into the
/// group, with the segment there picked.
fn double_click_wall(ed: &mut Editor, hit: BuildHit) {
    let BuildHit::Wall { wall, seg, .. } = hit else {
        return;
    };
    let group = ed.seg_curve(wall, seg).and_then(|c| ed.doc.group_of(c));
    if group.is_some() && ed.open_group != group {
        ed.open_group = group;
        click_wall(ed, hit, Modifiers::default());
        return;
    }
    let curves: BTreeSet<EntityId> = ed.wall_curves(wall).into_iter().collect();
    // (A wall of one segment was picked whole by the first click.)
    if curves.len() > 1 {
        ed.set_picked_seg(None);
        ed.selection = curves.clone();
        ed.set_active(None);
        ed.note_click(On::Inside, curves);
    }
}

/// Let go of the shapes' fills whose whole outline is in `chain`, which was picked with them.
fn drop_fills_of(ed: &mut Editor, chain: &BTreeSet<EntityId>) {
    let mut fills = std::mem::take(&mut ed.selected_fills);
    fills.retain(|f| {
        !ed.shape_outline(*f)
            .is_some_and(|outline| outline.iter().all(|c| chain.contains(c)))
    });
    ed.selected_fills = fills;
}

/// Pick curve `id` alone out of its chain (#924), active: a plain click on it where a click
/// picks one curve.
fn pick_curve_alone(ed: &mut Editor, id: EntityId) {
    clear_all_picks(ed);
    ed.set_picked_seg(None);
    ed.selection = [id].into();
    ed.set_active(Some(id));
}

/// A double-click on curve `id`, whose first click picked its chain: the one curve. With
/// Shift, the rest of that chain is let go and what else is picked stays; with Ctrl the two
/// clicks were all. Nothing where a click picks no chain.
fn pick_one_of(ed: &mut Editor, id: EntityId, p: &Pointer) {
    let Some(chain) = ed.chain_to_pick(id).filter(|_| !p.command) else {
        return;
    };
    if p.shift {
        ed.selection.retain(|e| !chain.contains(e));
        ed.selection.insert(id);
        ed.selected_midpoints.remove(&id);
        drop_fills_of(ed, &chain);
        ed.note_click(On::Part(id), [id]);
        ed.set_active(Some(id));
    } else {
        pick_curve_alone(ed, id);
    }
    ed.sync_group_fills();
    // (Which of the things there the click picked says nothing of the one curve.)
    ed.out.info = None;
}

/// A double-click: into a group or block, or typing into text, or the one curve of a chain.
/// (`first`: what its first click picked, where the second went on to the next thing.)
fn double_click(ed: &mut Editor, p: &Pointer, first: Option<Pick>) {
    let target = target_at(ed, p, Purpose::DoubleClick);
    // A copy of an array: into the array, with that copy picked. (Once in, as anything is.)
    let part = match target {
        Some(Pick::Geometry(Target::Entity(id))) => Some(CopyPart::Entity(id)),
        Some(Pick::Copy(i)) => Some(CopyPart::Block(i)),
        Some(Pick::Fill(f)) => Some(CopyPart::Fill(f)),
        _ => None,
    };
    // (Or into a block copy, once in.)
    if let Some((id, place)) = part.and_then(|part| ed.array_place(part))
        && !(ed.opened_array() == Some(id) && matches!(part, Some(CopyPart::Block(_))))
    {
        ed.open_array_at(id, place);
        return;
    }
    let first_curve = first.and_then(|pick| pick.entity().or(pick.midpoint()));
    if let Some(id) = first_curve.filter(|id| ed.chain_to_pick(*id).is_some()) {
        pick_one_of(ed, id, p);
        return;
    }
    match target {
        // Sketch text: type into it where it stands.
        Some(Pick::Text(t)) => {
            ed.selected_texts = [t].into();
            ed.editing_text = Some(t);
            ed.text_caret_at = Some(p.raw);
        }
        Some(Pick::Copy(c)) => {
            ed.open_array = None;
            ed.edit_block(c);
        }
        // A line of a sweep: all of the trim.
        Some(Pick::Geometry(Target::Entity(id))) if let Some(s) = ed.sweep_of(id) => {
            let all = ed.sweep_pick_set(s);
            ed.selection = all.clone();
            ed.set_active(None);
            ed.note_click(On::Inside, all);
        }
        // A wall, by any part but its centreline's points: all its segments.
        Some(Pick::Geometry(Target::Entity(id)))
            if let Some(hit @ BuildHit::Wall { .. }) = ed.build_at(id)
                && ed.doc.get(id).is_some_and(|e| !e.kind.is_point()) =>
        {
            double_click_wall(ed, hit);
        }
        Some(Pick::Wall(hit, _)) => double_click_wall(ed, hit),
        Some(Pick::Geometry(Target::Entity(id))) => {
            if let Some(g) = ed.doc.group_of(id)
                && ed.open_group != Some(g)
            {
                ed.open_group = Some(g);
                ed.selection = [id].into();
                ed.note_click(On::Part(id), [id]);
            } else if match first {
                None => true,
                // (The fill of the shape the curve is a side of.)
                Some(Pick::Fill(f) | Pick::Wall(_, f)) => {
                    ed.shape_outline(f).is_some_and(|o| o.contains(&id))
                }
                // (Something else was picked, though this curve is nearer: that stays.)
                Some(pick) => pick.entity() == Some(id),
            } {
                pick_one_of(ed, id, p);
            }
        }
        // Inside a grouped shape's fill: into the group, with that shape picked. Inside
        // a shape of its own (or of the open group): its fill alone.
        Some(Pick::Fill(f)) => {
            if let Some(outline) = ed.shape_outline(f) {
                match ed.fill_group(f) {
                    Some(g) => {
                        ed.open_group = Some(g);
                        pick_shape(ed, f, outline);
                    }
                    None => ed.pick_fill_alone(f),
                }
            }
        }
        // (No midpoints for a double-click.)
        Some(Pick::Geometry(Target::Midpoint(_))) | None => {}
    }
}
