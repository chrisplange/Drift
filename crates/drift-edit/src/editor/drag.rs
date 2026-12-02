//! Dragging geometry: [`Editor::drag`], and the steps a drag frame takes when one solve won't
//! do.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use drift_core::{Constraint, ConstraintId, DVec2, Document, EntityId, EntityKind};
use drift_solver::ablation::{self, Switch};
use drift_solver::{Param, SolveOptions};

use super::{Editor, Geometry};

/// Badly mispredicted steps in a drag frame's solve (see `SolveReport::wandered`) from which
/// it is taken again in smaller steps ([`Editor::drag`]).
const WANDERED: usize = 1;

/// The most solves a drag frame runs for one part of what it drags ([`Editor::drag`]):
/// enough to go round a fold, or to push a squeezed arc along step after step, not so many
/// that a move of one part that can't be made at all costs a frame a second. (Per part: a
/// frame dragging several parts that each need many solves runs up to this many for each,
/// each over its own part only.)
const DRAG_SOLVES: u32 = 200;

/// The work a drag frame may spend, for one part of what it drags, on solves that don't
/// finish (see `Editor::unfinished`), counted as each one's scope times its iterations (the
/// way `drag_solved` counts scope): 4 such solves of a part of 16 curves and points, each at
/// the solver's iteration cap of 100 (enough to halve a small part's step a few times; more
/// buys few drags and costs refused frames of mid-sized parts several times what they were).
/// Such a step is taken again in halves, as a step that
/// turns the shape is, but those solves run to the cap, so without this a move that can't be
/// finished at any size would spend the frame's every solve ([`DRAG_SOLVES`]) at that cost
/// and be refused anyway (#281). Work, not solves: one of a part of thousands costs what
/// hundreds of a small one do. Once it is spent, a step whose solve doesn't finish is refused
/// as it is, not halved (that solve still runs: only it can tell), and the steps that do
/// finish go on; so past it a frame runs at most one more unfinished solve for each step
/// [`Editor::drag`] still tries: the whole move, then the first half at each of a stepped
/// step's 5 depths (0 to 4), again for each round of carried curves.
///
/// A solve that wanders (`SolveReport::wandered`) spends it the same way: a step such a solve
/// makes is taken again in halves only while some is left (`Editor::drag_towards`). Without
/// that, a chain of 48 bars folded round, whose every step wanders, ran each frame to its
/// [`DRAG_SOLVES`] and was refused.
const UNFINISHED_WORK: usize = 4 * 16 * 100;

/// Lines no longer than this (mm) as a drag begins have no way round that it keeps (see
/// [`Editor::drag`]'s steps): a flattened curve's error, below anything drawn.
const NO_WAY_ROUND: f64 = drift_core::tolerance::FLATTEN_MM;

/// A line a drag has squeezed to this share of its length as the drag began has no way round
/// left to keep either: a solve may shut it to nothing, and what is left of its direction is
/// round-off. A share of its own length, not a length: measured in millimetres
/// ([`NO_WAY_ROUND`], as it was), a line squeezed step by step dropped out at one size of the
/// drawing and was still held, and pushed along, at another (#362). A two-thousandth is what
/// that length was of a 10 mm line.
const SQUEEZED_SHUT: f64 = 5e-4;

/// A line a drag doesn't move that points the other way after a frame, against the last frame
/// that went, was turned end for end (#526) where the vector from one end to the other changed
/// by more than `TURNED_PACE` times the pointer's move, or at any pace right after a refused
/// frame (but a line [`NEARLY_SHUT`] still by pace): the frame is refused
/// (`Editor::turns_held_shape`), so the line keeps its way round until a frame lands it so. Otherwise it was squeezed through no length at the pointer's own
/// pace, the shape going inside out, and the frame goes. (Not where one of its lengths has no
/// way round left, nor where the frame puts the whole part back where the drag found it.)
const TURNED_PACE: f64 = 4.0;

/// A held line under this share of its length as the drag began, before or after the frame, or
/// under [`NEARLY_SHUT_MM`] if that is less, is nearly shut: right after a refused frame it is
/// still judged by [`TURNED_PACE`], not refused at any pace: against one frame's pointer move
/// where the stop is the turn rule's own, else against the pointer's move since the last frame
/// that went (the owner's decisions on #526: 1%, capped at 5 mm, either length). A line squeezed slowly to almost nothing, then stopped by another rule
/// at the point of no length, goes on through as on main.
const NEARLY_SHUT: f64 = 0.01;
const NEARLY_SHUT_MM: f64 = 5.0;

/// How far, as a share of its size, a part's points may be from one turn and shift of where the
/// last frame left them for the part to have moved whole (see `Editor::moved_rigidly`): far
/// above what a solve leaves kept lengths off by, far below a line turned end for end.
const RIGID: f64 = 1e-6;

/// Solves a drag call may spend on tries at keeping a length (see `Editor::keep_lengths`),
/// all its parts together: its own, apart from today's steps' and the fold try's. A try is one
/// strict solve from the frame's start, split and carried like any frame; the hanging lines
/// #284 found keep their length within 32 (16 is too few for one of them). Most tries fail, the
/// length being one the relations let go, so the bound is what failing tries cost a frame,
/// however many parts it moves: a drag of a thousand parts that each try and fail costs at
/// most 32 solves more, not 32 a part. (So where many parts try, those first in the drag
/// spend the budget, and the rest are as today's steps leave them.)
const LENGTH_TRY_SOLVES: u32 = 32;

/// How far, as a share of its length, a hanging line must be off the length it keeps for a
/// frame to be tried again to keep it (see `Editor::keep_lengths`): a stretch, not what a
/// solve's tolerance leaves. Far from the origin a solve stops with kept lengths off by about
/// a billionth of themselves; tried again from the frame's start, the fold steps can then
/// land on the other side of the fold, so the line jumped out for that frame and back the
/// next (a census of drags a kilometre out). #284's lines were off by four tenths.
const LENGTH_TRY_STRETCH: f64 = 1e-6;

/// How many times a step that fails or turns the shape is halved before it is refused (or,
/// where the smallest step turns, the curves it turns are taken to be pushed along).
const MAX_SPLITS: u32 = 6;

/// How much faster than the pointer a drag that can't land may change the radius of an arc or
/// circle it doesn't move (see [`Editor::breaks_held_shape`]). Where the dragged points can't
/// all reach their targets, the solve lets them fall short only at a heavy cost, and takes up the
/// rest wherever moving other geometry is cheapest: a centre sliding out along its radius grows
/// the round many times faster than the pointer moves (#278: 8 to 52.6 for a drag of 0.08), a
/// free point sliding along its line towards a pivot shortens the line as fast (15 to 3.1 for a
/// drag of 0.06). A drag keeps the radii it can't follow, and doesn't crush the lines it doesn't
/// move, and stops instead ("Stop, as now"). Change slower than this is left as it was; a drag
/// that lands is never judged.
const SHAPE_HOLD: f64 = 10.0;

/// How much faster than the pointer a drag that can't land may shorten a line it doesn't move
/// (see [`Editor::breaks_held_shape`]): a hundredfold, where a radius is held to
/// [`SHAPE_HOLD`]. A line's length changes with the drag far more often than a round's radius,
/// through levers that are the geometry's own (a crank of arm `d` swinging a line `D` long
/// from a fixed point shortens it `D / d` times as fast as the pointer moves), and a drag of
/// those goes both ways up to this advantage. The escape it stops is faster still (#278: the
/// pin's line, 200 times the pointer), and a hundredfold is what `small_drag_is_continuous`
/// allows a small drag to move anything. A drag that can't land changes no curve's size, held
/// or not, faster than this either, nor throws a point it doesn't drag farther, unless where
/// its dragged points went forces it (see [`Editor::flings_unforced`], #362).
const LINE_HOLD: f64 = 100.0;

/// A line a drag doesn't move, shortened to this share of its length as the drag began, has
/// none left: crushed, as an arc is at the same share of its radius (`drift_solver`'s
/// `COLLAPSED_RADIUS`, F1). A drag that can't land stops short of it (see
/// [`Editor::breaks_held_shape`]).
const COLLAPSED_LINE: f64 = 1e-6;

/// How near the places a frame's steps left its dragged points the check solve of
/// [`Editor::flings_unforced`] must put them, as a share of the frame's offset, to stop
/// settling onto them (`flung-check-settles`). How far it missed counts in proportion when the
/// frame's flings are judged ([`Editor::forced_by_check`]), not by this edge; only the ablation
/// that throws `flung-check-band` goes back to it as a witness's edge.
const FORCED_NEAR: f64 = 1e-3;

/// How far, as a share of the frame's own change, the check solve of
/// [`Editor::flings_unforced`] must change a size or move a point the frame flung, the same
/// way, for that fling to read as forced ([`Editor::forced_by_check`]). Short of it the check
/// avoided most of the change, and the frame is refused. Not the bar's share: a lever of 1:300
/// with a line hung from its far end stretched that line a hair past the bar in the frame and
/// a hair short of it in the check, both the same way, and is forced; a frame that threw a
/// point 3000 times the offset isn't forced by a check that moved it 50 times, which the
/// check's change held to half the bar let go.
const AVOIDED: f64 = 0.5;

/// [`DRAG_SOLVES`] and [`UNFINISHED_WORK`] as a drag reads them: themselves, but where the
/// heuristic ledger's ablation has thrown their switch (test builds with the `ablate` feature
/// only; see `drift_solver::ablation`).
#[inline(always)]
fn frame_solves() -> u32 {
    ablation::or(Switch::DragSolvesTimes10, DRAG_SOLVES, 10 * DRAG_SOLVES)
}

#[inline(always)]
fn unfinished_work() -> usize {
    if ablation::off(Switch::UnfinishedWorkTimes10) {
        10 * UNFINISHED_WORK
    } else if ablation::off(Switch::UnfinishedWorkNone) {
        0
    } else {
        UNFINISHED_WORK
    }
}

/// How many more solves [`Editor::flings_unforced`]'s check makes onto the dragged points'
/// places where its solve from the start stopped short of them.
const CHECK_SETTLES: usize = 3;

/// A drag part's size, as its farthest point from its middle where the drag found it: the same
/// however it's turned. A quarter of it is a drag's step ([`Editor::drag_from_start`]).
fn part_size(start: &Geometry) -> f64 {
    let middle =
        start.points.iter().map(|&(_, p)| p).sum::<DVec2>() / start.points.len().max(1) as f64;
    start
        .points
        .iter()
        .map(|&(_, p)| p.distance(middle))
        .fold(0.0, f64::max)
}

/// Whether a relation holds geometry where it is, so that the part it is in can't be moved
/// whole. Every other relation is between the part's own geometry (or a size: a fixed
/// radius), and moving it all along keeps it.
fn pins(c: &Constraint) -> bool {
    match c {
        Constraint::Fix { .. } | Constraint::FixX { .. } | Constraint::FixY { .. } => true,
        Constraint::Coincident { .. }
        | Constraint::Horizontal { .. }
        | Constraint::Vertical { .. }
        | Constraint::HorizontalPoints { .. }
        | Constraint::VerticalPoints { .. }
        | Constraint::Parallel { .. }
        | Constraint::Perpendicular { .. }
        | Constraint::Equal { .. }
        | Constraint::Tangent { .. }
        | Constraint::Concentric { .. }
        | Constraint::Coradial { .. }
        | Constraint::Collinear { .. }
        | Constraint::PointOnCurve { .. }
        | Constraint::Symmetric { .. }
        | Constraint::Smooth { .. }
        | Constraint::Midpoint { .. }
        | Constraint::MidpointOf { .. }
        | Constraint::EqualDistance { .. }
        | Constraint::Corner { .. }
        | Constraint::FixRadius { .. }
        | Constraint::Distance { .. }
        | Constraint::Radius { .. }
        | Constraint::Diameter { .. }
        | Constraint::HorizontalDistance { .. }
        | Constraint::VerticalDistance { .. }
        | Constraint::PointLineDistance { .. }
        | Constraint::RadialGap { .. }
        | Constraint::Angle { .. } => false,
    }
}

/// The point a relation holds on curves, and those curves: what a move of curves carries
/// along whole where the point is dragged and the step can't be made otherwise (see
/// `Editor::carry_holding`).
fn held_on(c: &Constraint) -> Option<(EntityId, [EntityId; 2])> {
    match *c {
        Constraint::PointOnCurve { point, curve } => Some((point, [curve, curve])),
        Constraint::Midpoint { point, line } => Some((point, [line, line])),
        Constraint::Corner { point, a, b } => Some((point, [a, b])),
        // Points held to points (merged, midway, mirrored, level, at a distance): no curve
        // to carry. A point held at a distance from a line is measured from it, not on it.
        Constraint::Coincident { .. }
        | Constraint::MidpointOf { .. }
        | Constraint::EqualDistance { .. }
        | Constraint::Symmetric { .. }
        | Constraint::HorizontalPoints { .. }
        | Constraint::VerticalPoints { .. }
        | Constraint::Distance { .. }
        | Constraint::HorizontalDistance { .. }
        | Constraint::VerticalDistance { .. }
        | Constraint::PointLineDistance { .. }
        | Constraint::Smooth { .. }
        | Constraint::Fix { .. }
        | Constraint::FixX { .. }
        | Constraint::FixY { .. } => None,
        // Between curves, or their sizes: no point held.
        Constraint::Horizontal { .. }
        | Constraint::Vertical { .. }
        | Constraint::Parallel { .. }
        | Constraint::Perpendicular { .. }
        | Constraint::Equal { .. }
        | Constraint::Tangent { .. }
        | Constraint::Concentric { .. }
        | Constraint::Coradial { .. }
        | Constraint::Collinear { .. }
        | Constraint::FixRadius { .. }
        | Constraint::Radius { .. }
        | Constraint::Diameter { .. }
        | Constraint::RadialGap { .. }
        | Constraint::Angle { .. } => None,
    }
}

/// The drag [`Editor::drag`] is in the middle of. Every frame solves from the geometry as
/// the drag found it, moved by the whole way so far, so where the drag is depends on that
/// alone, not on the way the pointer went there.
pub(super) struct DragSession {
    /// The transaction it's in.
    serial: u64,
    ids: Vec<EntityId>,
    dragged: Vec<Param>,
    /// The geometry as the drag found it, and the sizes and lengths it keeps.
    start: Geometry,
    /// How far the drag has gone (the last frame that could go).
    offset: DVec2,
    /// Where the last frame left the scope's points and circles: a call that doesn't find the
    /// points there (something else moved them) starts a new drag. In id order where a part
    /// solves, as [`Editor::turns_held_shape`] looks them up (where every part goes whole,
    /// nothing is judged and it isn't sorted).
    end: Geometry,
    /// The scope the last frame moved.
    scope: Rc<HashSet<EntityId>>,
    /// Which document, and its [`geometry`](drift_core::Document::geometry) as the last frame
    /// took `end`: unchanged since, with the same scope, nothing in the drawing has moved or
    /// changed, so the points are where `end` says without looking (see
    /// [`Editor::drag`]). None when the frame's own follow-ups (walls, offsets) changed
    /// geometry after `end` was taken: the next frame then looks.
    lineage: u64,
    geometry: Option<u64>,
    /// The drag began at the start of its transaction, the drawing as the transaction found
    /// it, and has been this one drag since, nothing else changing the drawing between its
    /// frames (see [`Editor::land_whole_move`]).
    fresh: bool,
    /// The document's revision as the last frame left it (its walls, offsets and hatches
    /// followed): anything else that changes the drawing before the next frame or the
    /// release (an edit of geometry the drag doesn't move, a fill, a dimension's label, a
    /// copy or a text the move carries) moves it, and the drag is fresh no longer.
    revision: u64,
    /// A frame's walls or offsets followed it (changed the drawing).
    followed: bool,
    /// The offset the last refused frame asked for, and whether it was a move to a typed place
    /// ([`Editor::drag_to`]): asked for again, it is refused at once. Every frame solves from
    /// the drag's start, so the same offset is refused the same way; a pointer held against a
    /// stop asks for it frame after frame.
    refused: Option<(DVec2, bool)>,
    /// Where the last refused frame's solve left the parts it solved, before it was refused
    /// (every frame solves from the drag's start, so this is the shape the drag has at that
    /// offset): what the frame after it moves from that shape is its own move, not motion the
    /// stop held back (see [`Editor::flings_unforced`]).
    refused_shape: Option<Rc<Geometry>>,
    /// Whether [`Editor::turns_held_shape`] refused a frame since the last frame that went:
    /// the stop is then this rule's own, and a nearly shut line is judged by one frame's move.
    turned: bool,
    /// Whether [`Editor::flings_unforced`] refused a frame since the last frame that went: the
    /// next frame is judged against that last shape too, by one frame's move.
    flung: bool,
    /// The drawing's [`make_up`](drift_core::Document::make_up) as the drag began.
    make_up: u64,
    /// Whether the last frame pushed curves along that couldn't give way any further.
    pushed: bool,
    /// The parts of the scope, each moved on its own (the relations don't change during a
    /// drag, nor what joins what).
    parts: Rc<Vec<DragPart>>,
    /// What the parts that go exactly where they are moved move, together.
    whole: Rc<WholeMove>,
    /// Relations on walls' faces as lowered when it started (they don't change either).
    lowering: Option<Rc<drift_solver::Lowering>>,
    /// The walls' joins when it started, kept until it ends but for the ends it moves
    /// itself, so geometry it moves only by solving doesn't flip a join from frame to frame.
    joins: Option<Rc<drift_geom::walls::Joins>>,
}

/// One part of a drag's scope ([`drift_solver::connected_parts_with`]): nothing in it is
/// joined to anything in another part, so each goes through [`Editor::drag`]'s steps on its
/// own, as if it alone were dragged. A part that can't go the whole way stops the drag, as
/// one connected drag that couldn't would; one that has to go in smaller steps (round a
/// fold, past an arc squeezed by the move) takes them alone, not the whole drawing with it
/// (#253).
#[derive(Clone)]
struct DragPart {
    scope: Rc<HashSet<EntityId>>,
    /// The dragged ids in it.
    ids: Vec<EntityId>,
    /// The dragged parameters in it.
    dragged: Vec<Param>,
    dragged_set: HashSet<Param>,
    /// Its geometry as the drag found it, and what the drag keeps of it.
    start: Geometry,
    /// Whether it needs solving at all (see [`DragFrame::needs_solve`]).
    needs_solve: bool,
    /// Nothing in it to solve and no line hanging from it to carry along: it goes exactly
    /// where it is moved, with the others like it, in one move.
    moves_whole: bool,
    /// Its smooth anchors (see [`DragFrame::smooth`]).
    smooth: Vec<(EntityId, EntityId, EntityId)>,
    /// Its relations as the solver reads them, its stored constraints, and the lines its
    /// lowered relations measure from: found once, not looked for among the whole
    /// drawing's at each of its solves (see [`DragFrame::relations`]).
    relations: Rc<drift_solver::Relations>,
    constraints: Vec<(ConstraintId, Constraint)>,
    lowered_lines: Vec<EntityId>,
    /// Where its tangencies touched as the drag began: every step lowers them so.
    touching: Rc<drift_solver::TouchingEnds>,
    /// For a move of curves in a part nothing pins, the curves not moved that relations hold
    /// its dragged points on (see [`DragFrame::holding`]).
    holding: Vec<EntityId>,
    /// A move of curves in a part nothing pins (see [`DragFrame::unpinned`]).
    unpinned: bool,
    /// Its dragged points that a drag can move, where the drag found them, and which of
    /// their coordinates it can move (x, y): a fixed coordinate never reaches a target, and
    /// says nothing of whether the drag landed (see [`Editor::breaks_held_shape`]).
    free_dragged: Vec<(EntityId, DVec2, [bool; 2])>,
    /// Its arcs and circles that the drag doesn't move (none of their points is dragged, or
    /// coincident with a dragged point, where the drag can move it), and their radii as the
    /// drag found them (see [`Editor::breaks_held_shape`]).
    held_radii: Vec<(EntityId, f64)>,
    /// Its lines that the drag doesn't move (neither end), and where each one's ends were as
    /// the drag found them (see [`Editor::breaks_held_shape`]).
    held_lines: Vec<(EntityId, DVec2, DVec2)>,
    /// Its arcs' and tangencies' way round as the drag found it (a part that solves; empty for
    /// the rest): what [`Editor::flings_unforced`] judges a frame that didn't land turned.
    orientation: Rc<drift_solver::Orientation>,
}

/// The parts of a drag that go exactly where they are moved ([`DragPart::moves_whole`]), as
/// one move: the points it moves, where the drag found them, and all they take with them.
#[derive(Default)]
struct WholeMove {
    points: Vec<(EntityId, DVec2)>,
    moved: std::collections::BTreeSet<EntityId>,
    /// The parts' entities (the index looks at these).
    scope: Vec<EntityId>,
    /// The parts' other points, where the drag found them (they stay there).
    kept: Vec<(EntityId, DVec2)>,
    /// The parts' circles and their radii (a move keeps them).
    circles: Vec<(EntityId, f64)>,
    /// The points of the parts' arcs and ellipses: `normalize_arcs_using` may set them a
    /// little off where they were moved to, so a frame reads them back.
    rounds: HashSet<EntityId>,
}

/// The curves a frame's steps pushed along (an arc squeezed as small as it goes, a line that
/// would turn round, the curves a dragged point is held on: see `Editor::drag_frame_steps`),
/// and their points that the drag doesn't drag. A curve one step pushes is pushed by every
/// step after it in the frame: it couldn't give way any further, and the move goes on the
/// same way. Left to give way again in the next step, it was squeezed there by as much as
/// that step was long, so where a frame left it depended on where its steps fell (a leg
/// pushed 39 of a 52 mm move and squeezed for the last 13, where one solve pushes it all the
/// way).
#[derive(Clone, Default)]
struct Pushed {
    curves: Vec<EntityId>,
    points: Vec<Param>,
}

impl Pushed {
    fn any(&self) -> bool {
        !self.points.is_empty()
    }
}

/// What a frame that didn't land flung (see `Editor::flung`): the curves whose size changed
/// that fast, whether one of them was crushed, the points thrown, and the curves turned round.
#[derive(Default)]
struct Flung {
    crushed: bool,
    sizes: Vec<EntityId>,
    points: Vec<EntityId>,
    turned: Vec<EntityId>,
    /// Of the arcs among `turned`, each one's sweep as the frame left it and its radius as
    /// the drag found it.
    swept: Vec<(EntityId, f64, f64)>,
}

impl Flung {
    fn is_empty(&self) -> bool {
        self.sizes.is_empty() && self.points.is_empty() && self.turned.is_empty()
    }

    /// Whether every size and point this flung, `other` flung too (each list sorted).
    fn sizes_and_points_within(&self, other: &Flung) -> bool {
        let all = |a: &[EntityId], b: &[EntityId]| a.iter().all(|x| b.binary_search(x).is_ok());
        all(&self.sizes, &other.sizes) && all(&self.points, &other.points)
    }

    /// Whether some curve this turned, `other` (the check solve, its geometry in `doc`)
    /// didn't: neither turned it nor, for an arc, left its sweep within `most` along its
    /// circle of where this left it. (An arc's sweep counted as turned past a quarter turn
    /// from the drag's start: a check that swept it as far, a hair short of that bar, avoided
    /// nothing. A lever with an arc hung on it, its swing forced, was stopped where the arc's
    /// sweep crossed the quarter turn: `a_lever_with_an_arc_hung_on_it_still_swings`.)
    fn turned_beyond(&self, other: &Flung, doc: &Document, most: f64) -> bool {
        let now = |id: EntityId| doc.point(id).ok();
        self.turned.iter().any(|&id| {
            other.turned.binary_search(&id).is_err()
                && self
                    .swept
                    .iter()
                    .find(|&&(arc, _, _)| arc == id)
                    .is_none_or(|&(_, sweep, radius)| {
                        arc_sweep(doc, id, &now)
                            .is_none_or(|(check, _)| radius * (check - sweep).abs() > most)
                    })
        })
    }
}

/// What a check solve of [`Editor::flings_unforced`] found: whether it went, met every
/// relation of the part, landed near the frame's places, and how far it missed them beyond
/// what a solve that lands leaves.
struct Check {
    went: bool,
    met: bool,
    near: bool,
    miss: f64,
}

/// `part`'s points and circles as `whole` (a drag's scope, all its parts) has them, as the
/// part's start has those `whole` doesn't.
fn part_shape(part: &DragPart, whole: &Geometry) -> Geometry {
    let at: HashMap<EntityId, DVec2> = whole.points.iter().copied().collect();
    Geometry {
        points: part
            .start
            .points
            .iter()
            .map(|&(id, p)| (id, at.get(&id).copied().unwrap_or(p)))
            .collect(),
        circles: part
            .start
            .circles
            .iter()
            .map(|&(id, r)| {
                (
                    id,
                    whole
                        .circles
                        .iter()
                        .find(|&&(c, _)| c == id)
                        .map_or(r, |&(_, now)| now),
                )
            })
            .collect(),
        ..Geometry::default()
    }
}

/// An arc's sweep (0 to a full turn, the way round from its start to its end) and its radius
/// (the longer of its ends' distances from its centre), with its points where `at` puts them.
fn arc_sweep(
    doc: &Document,
    arc: EntityId,
    at: &dyn Fn(EntityId) -> Option<DVec2>,
) -> Option<(f64, f64)> {
    let Some(EntityKind::Arc { center, start, end }) = doc.get(arc).map(|e| e.kind) else {
        return None;
    };
    let (c, a, b) = (at(center)?, at(start)?, at(end)?);
    let (sa, sb) = (a - c, b - c);
    let turn = sa.perp_dot(sb).atan2(sa.dot(sb));
    Some((
        if turn <= 0.0 {
            turn + std::f64::consts::TAU
        } else {
            turn
        },
        sa.length().max(sb.length()),
    ))
}

/// What one call of [`Editor::drag`] works with for one part: the same for each step it
/// takes.
struct DragFrame<'a> {
    ids: &'a [EntityId],
    dragged: &'a [Param],
    dragged_set: &'a HashSet<Param>,
    /// What the drag can move.
    scope: &'a Rc<HashSet<EntityId>>,
    /// Whole curves are moved (not points dragged).
    curves: bool,
    /// Relations, rounds or locked geometry in the scope: without them a move goes exactly
    /// where it is put, with no solve.
    needs_solve: bool,
    lowering: Option<Rc<drift_solver::Lowering>>,
    /// The smooth anchors in the scope: the anchor and its two handles.
    smooth: &'a [(EntityId, EntityId, EntityId)],
    /// The relations of the scope as the solver reads them (lowered), the stored constraints
    /// on it (for its orientation), and the lines its lowered relations measure from: those
    /// of the drawing that relate something in the scope, so that a drag of many small parts
    /// costs what the parts do, not the drawing's every relation per solve (#253).
    relations: &'a Rc<drift_solver::Relations>,
    constraints: &'a [(ConstraintId, Constraint)],
    lowered_lines: &'a [EntityId],
    /// Where the scope's tangencies touched as the drag began ([`DragPart::touching`]).
    touching: &'a Rc<drift_solver::TouchingEnds>,
    /// Curves not moved that relations hold dragged points on, where nothing pins the part:
    /// carried along whole when a step can't be made or doesn't land otherwise (see
    /// `Editor::carry_holding`). Empty for a point dragged, or a part something pins.
    holding: &'a [EntityId],
    /// The circles' radii as the drag began, for the solve to keep and for judging whether a
    /// step crushed one (as `Geometry::radii` is for arcs; `Geometry::circles` follows each
    /// step, to restore it).
    start_circles: &'a [(EntityId, f64)],
    /// A move of curves in a part nothing pins: it can always land, every kept radius and
    /// length met (moving the whole part along does it), so a step that can't be made, or
    /// doesn't land, is the solve failing. Such a step is tried once more with the solver's
    /// fold steps (see `Editor::drag_frame`).
    unpinned: bool,
    /// The steps being solved with the fold steps ([`drift_solver::SolveOptions::fold`]).
    fold: bool,
    /// Solves this frame may still run.
    solves_left: u32,
    /// The work it may still spend on solves that don't finish ([`UNFINISHED_WORK`]).
    unfinished_left: usize,
    /// The same two for the tries with the fold steps, all of a frame's together (they run
    /// in place of the two above while they last). A try begins only while a solve that
    /// runs to the solver's cap still fits in what is left of the work, so a part of more
    /// than [`UNFINISHED_WORK`] over that cap (64 curves and points) is never tried with
    /// them, and a frame that can't be made costs at most that much more than it did: a
    /// frame of a part runs at most [`DRAG_SOLVES`] solves of either kind, so at most twice
    /// that in all.
    fold_solves_left: u32,
    fold_unfinished_left: usize,
    /// The same two for the tries at keeping a length ([`LENGTH_TRY_SOLVES`], [`UNFINISHED_WORK`]),
    /// what the drag call's parts before this one left of them.
    length_solves_left: u32,
    length_unfinished_left: usize,
    /// The most its solves have wandered (see `SolveReport::wandered`).
    wandered: usize,
    /// The curves the frame's steps so far pushed along (see [`Pushed`]).
    pushed: Pushed,
    /// The length bar its last solve was held to (`SolveReport::bar`): what a dragged point
    /// is judged landed against (`drift_solver::landed_within`).
    bar: f64,
    /// The bar the frame's first solve was held to (zero before one): the coarsest any later
    /// solve of the frame is held to (`SolveOptions::bar_cap`), whatever a try has flung.
    first_bar: f64,
    /// The most the solves it kept have wandered: those whose result stands, not the ones a
    /// step took again in halves, with other curves carried, or put back after a try. What
    /// `Editor::drag_towards` halves a step for.
    kept_wandered: usize,
}

impl Editor {
    /// Move entities by `delta` inside an open transaction, keeping constraints satisfied.
    /// `dragged` are the parameters that should follow the pointer exactly. Returns false (and
    /// leaves the geometry where it was) if the move is impossible.
    ///
    /// A move that would turn an arc inside out or put a tangent curve on the other side of
    /// its line (a solve can meet every relation that way) is taken in smaller steps, which
    /// follow the shape round; if even small steps turn it, the move is refused. So is a step
    /// whose solve doesn't finish: it is taken in smaller steps, and refused if even those
    /// don't (never kept part way, with an arc off its circle).
    ///
    /// Moving whole curves carries the lines hanging from them along where it can, at their
    /// length, rather than stretching them; dragging a point reshapes what it ends.
    /// Where nothing pins the part moved (no fixed point, nothing locked, generated or out of
    /// the group being edited), a move of curves that can't be made, or that leaves what it
    /// drags off where it was put, carries along whole the curves its dragged points are held
    /// on (on a curve, at a line's middle, at a corner), and keeps that if it lands. One that
    /// still can't, in a part of up to 64 curves and points, is tried once more with the
    /// solver's fold steps ([`drift_solver::SolveOptions::fold`]), kept only if it lands with
    /// every kept radius and length met: a drag the kept sizes can't follow still stops.
    ///
    /// Successive calls in one transaction, on the same geometry, are one drag. Each solves
    /// from the geometry as the drag found it, moved by the whole way so far, keeping its
    /// sizes and lengths from then: where a drag is depends only on how far it
    /// has gone, not the way there, and out and back puts everything back.
    ///
    /// Geometry joined to nothing else that is dragged goes on its own: each part of what is
    /// dragged (with what it's joined to) moves as if it alone were dragged.
    pub fn drag(&mut self, ids: &[EntityId], delta: DVec2, dragged: &[Param]) -> bool {
        // (An offset's pieces aren't dragged: they follow their source.)
        let ids = &self.without_offset_pieces(ids);
        if ids.is_empty() {
            return true;
        }
        let curves = ids
            .iter()
            .all(|id| self.doc.get(*id).is_some_and(|e| !e.kind.is_point()));
        // Anchors carry their curve handles.
        let ids = &self.with_handles(ids);
        // Only what's connected to the dragged geometry is solved, part by part.
        let (scope, scope_parts) = self.drag_scope_and_parts(ids);
        let serial = self.doc.transaction_serial();
        let session = self.drag_session.take().filter(|s| {
            self.doc.in_transaction() && s.serial == serial && s.ids == *ids && s.dragged == dragged
        });
        // The same drag goes on when its points are where the last frame left them. Nothing
        // in the drawing changed since that frame took `end` (its geometry counter moves with
        // every change to any entity), with the same scope: they are, without looking.
        // Otherwise they are looked at, one by one.
        let unchanged = session.as_ref().is_some_and(|s| {
            !self.drag_always_look
                && s.lineage == self.doc.lineage()
                && s.geometry == Some(self.doc.geometry())
                && (Rc::ptr_eq(&s.scope, &scope) || *s.scope == *scope)
        });
        let (session, now) = if unchanged {
            let mut s = session.expect("a drag going on");
            let now = std::mem::take(&mut s.end);
            #[cfg(debug_assertions)]
            {
                let looked = self.geometry_of(&scope);
                assert!(
                    now.points.len() == looked.points.len()
                        && now
                            .points
                            .iter()
                            .all(|&(id, p)| self.doc.point(id).ok() == Some(p)),
                    "a drag's points, not looked at, aren't where its last frame left them"
                );
            }
            (Some(s), now)
        } else {
            let now = self.geometry_of(&scope);
            let session = session.filter(|s| {
                s.end.points.len() == now.points.len()
                    && s.end
                        .points
                        .iter()
                        .all(|&(id, p)| self.doc.point(id).ok() == Some(p))
            });
            (session, now)
        };
        // (Changed since the last frame by anything but this drag: not fresh any more. A
        // release then rolls back and moves again, as it always did, so what changed between
        // frames goes as it always went.)
        let carried = session.as_ref().map(|s| {
            (
                s.fresh && s.revision == self.doc.revision(),
                s.followed,
                s.make_up,
            )
        });
        // (A drag starting now starts with its transaction when nothing changed since it began.)
        let at_begin = self.doc.revision() == self.doc.revision_at_begin();
        let refused = session.as_ref().and_then(|s| s.refused);
        let refused_shape = session.as_ref().and_then(|s| s.refused_shape.clone());
        let turned_before = session.as_ref().is_some_and(|s| s.turned);
        let flung_before = session.as_ref().is_some_and(|s| s.flung);
        let (start, offset, parts, whole, lowering, joins) = match session {
            Some(s) => (s.start, s.offset, s.parts, s.whole, s.lowering, s.joins),
            None => {
                let lowering = self.lowering();
                let start = self.drag_start(&scope, &now, curves, dragged);
                let parts = self.drag_parts(
                    &scope,
                    &scope_parts,
                    ids,
                    dragged,
                    &start,
                    lowering.as_deref(),
                    curves,
                );
                let whole = self.whole_move(&parts);
                (
                    start,
                    DVec2::ZERO,
                    Rc::new(parts),
                    Rc::new(whole),
                    lowering,
                    self.drag_joins(ids),
                )
            }
        };
        let to = offset + delta;
        // (Refused already in this drag, at this very offset: refused again, with no solve.)
        let known = refused == Some((to, self.drag_to_a_place))
            && !self.drag_always_look
            && !ablation::off(Switch::RefusedAgain);
        let mut ok = !known;
        let mut turned_now = false;
        let mut flung_now = false;
        let mut pushed = false;
        self.drag_solves = 0;
        self.drag_unfinished = 0;
        self.drag_folds = 0;
        self.drag_folds_kept = 0;
        self.drag_length_tries = (0, 0, 0);
        self.drag_solved = 0;
        // What goes exactly where it is moved goes in one move, from where the drag found
        // it (as `Document::translate` would move it: arcs' ends kept on their circles).
        if !whole.points.is_empty() && !known {
            for &(id, p) in &whole.points {
                let at = p + to;
                if self.doc.point(id).ok() != Some(at) {
                    let _ = self.doc.set_point(id, at);
                }
            }
            if to != DVec2::ZERO {
                self.doc.normalize_arcs_using(&whole.moved);
            }
            self.index
                .update_moved(&self.doc, whole.scope.iter().copied());
        }
        for part in parts.iter().filter(|p| !p.moves_whole && !known) {
            self.restore_geometry(&part.start);
        }
        // (The tries at keeping a length share one budget across the parts.)
        let mut solved = Geometry::default();
        let mut length_left = (LENGTH_TRY_SOLVES, unfinished_work());
        for part in parts.iter().filter(|p| !p.moves_whole && !known) {
            let mut frame = DragFrame {
                start_circles: &part.start.circles,
                ids: &part.ids,
                dragged: &part.dragged,
                dragged_set: &part.dragged_set,
                scope: &part.scope,
                curves,
                needs_solve: part.needs_solve,
                lowering: lowering.clone(),
                smooth: &part.smooth,
                relations: &part.relations,
                constraints: &part.constraints,
                lowered_lines: &part.lowered_lines,
                touching: &part.touching,
                holding: &part.holding,
                unpinned: part.unpinned,
                fold: false,
                solves_left: frame_solves(),
                unfinished_left: unfinished_work(),
                fold_solves_left: frame_solves(),
                fold_unfinished_left: unfinished_work(),
                length_solves_left: length_left.0,
                length_unfinished_left: length_left.1,
                wandered: 0,
                pushed: Pushed::default(),
                bar: 0.0,
                first_bar: 0.0,
                kept_wandered: 0,
            };
            let went = self.drag_from_start(&mut frame, to, part);
            if went {
                let g = self.geometry_of(&part.scope);
                solved.points.extend(g.points);
                solved.circles.extend(g.circles);
            }
            ok = went && !self.breaks_held_shape(part, to, frame.bar);
            // (Right after a frame this rule refused, a frame that doesn't land is judged against
            // the last shape that went too, by one frame's move from the refused offset, beyond
            // what it moved from the refused frame's shape: see `flings_unforced`.)
            let stopped = refused
                .filter(|_| flung_before && !ablation::off(Switch::FlungStaysStopped))
                .map(|(at, _)| (to.distance(at), &now, refused_shape.as_deref()));
            let typed = self.drag_to_a_place && !ablation::off(Switch::TypedLandsFromStart);
            let flings = ok && self.flings_unforced(&mut frame, part, to, stopped, typed);
            flung_now |= flings;
            ok = ok && !flings;
            // (A typed move that ends on its check's shape is judged on that shape by the
            // held-shape stops too.)
            ok = ok && !(typed && self.breaks_held_shape(part, to, frame.bar));
            // (Right after a refused frame, at any pace but for a nearly shut line, judged by
            // one frame's move from the refused offset where this rule made the stop, else by
            // the pointer's move since the last frame that went: see `turns_held_shape`.)
            let stopped = refused.map(|(at, _)| {
                if turned_before {
                    to.distance(at)
                } else {
                    delta.length()
                }
            });
            let turns = ok && self.turns_held_shape(part, &now, delta.length(), stopped);
            turned_now |= turns;
            ok = ok && !turns;
            self.drag_solves += 2 * frame_solves() + length_left.0
                - frame.solves_left
                - frame.fold_solves_left
                - frame.length_solves_left;
            length_left = (frame.length_solves_left, frame.length_unfinished_left);
            pushed |= frame.pushed.any();
            if !ok {
                break;
            }
        }
        self.drag_length_tries.2 = LENGTH_TRY_SOLVES - length_left.0;
        let pushed = ok && pushed;
        if !ok && !known {
            // Where the last frame left it.
            self.restore_geometry(&now);
            self.index.update_moved(&self.doc, scope.iter().copied());
        }
        self.index.rebuild_if_many_moved(&self.doc);
        // Where this frame left the scope, from what it wrote: the parts that went whole at
        // their start plus the offset (their rounds read back), the others as they are.
        let end = if ok {
            self.drag_end(&parts, &whole, to)
        } else {
            now
        };
        let geometry = self.doc.geometry();
        let (fresh, followed, make_up) =
            carried.unwrap_or_else(|| (at_begin, false, self.doc.make_up()));
        // Walls follow their centrelines as they go (keeping their joins), and a hatch whose
        // shape moved as one goes with it.
        let mut follows_changed = false;
        if self.doc.has_walls() {
            let before = self.doc.revision();
            self.follow_walls_with(joins.as_deref());
            follows_changed |= self.doc.revision() != before;
            // (The faces they made again are out of the scope: the index is told of them too,
            // or it would look over the whole drawing for what changed. Only their points were
            // touched, so the index adds the faces on them.)
            if self.doc.revision() != before {
                self.index.update_moved_with_curves(
                    &self.doc,
                    self.doc.entities_touched_in_transaction(),
                );
            }
        }
        if self.doc.has_offsets() {
            let before = self.doc.revision();
            self.follow_offsets();
            follows_changed |= self.doc.revision() != before;
            if self.doc.revision() != before {
                self.index.update_moved_with_curves(
                    &self.doc,
                    self.doc.entities_touched_in_transaction(),
                );
            }
        }
        // (What the follow-ups wrote after `end` was taken isn't in it: if they changed any
        // entity, the next frame looks.)
        let unmoved_since = self.doc.geometry() == geometry;
        if !ok {
            self.stopped_in = Some(serial);
        }
        self.drag_session = Some(DragSession {
            serial,
            ids: ids.clone(),
            dragged: dragged.to_vec(),
            start,
            offset: if ok { to } else { offset },
            end,
            scope,
            lineage: self.doc.lineage(),
            geometry: unmoved_since.then_some(geometry),
            fresh,
            revision: 0,
            followed: followed || follows_changed,
            refused: if ok {
                None
            } else {
                Some((to, self.drag_to_a_place))
            },
            refused_shape: if ok {
                None
            } else if known {
                refused_shape
            } else {
                Some(Rc::new(solved))
            },
            turned: !ok && (turned_before || turned_now),
            flung: !ok && (flung_before || flung_now),
            make_up,
            pushed,
            parts,
            whole,
            lowering,
            joins: joins.clone(),
        });
        self.carry_hatches();
        let revision = self.doc.revision();
        if let Some(s) = &mut self.drag_session {
            s.revision = revision;
        }
        ok
    }

    /// Whether a frame of the move in hand (this transaction) was refused: a stop of any rule,
    /// the flung stops of #362 ([`flings_unforced`](Self::flings_unforced)) among them. A modal
    /// move confirmed then keeps where its preview put it, as a mouse drag does on letting go
    /// (the binding drag stop rule): solved again from the start by the whole offset, the
    /// frame would be judged against the start alone, and a fling the preview stopped could
    /// go, or a move the preview showed be dropped.
    pub fn drag_stopped_in_move(&self) -> bool {
        self.doc.in_transaction() && self.stopped_in == Some(self.doc.transaction_serial())
    }

    /// [`drag`](Self::drag) to a place that was typed or worked out (a point's coordinates or
    /// a line's angle in the inspector, a nudge, a dimension's value, a move the AI link
    /// asks for), not one a pointer went to: the move is tried in one solve first, and goes in
    /// steps only where that fails or wanders. There is no way there to follow, only the place:
    /// a line of fixed length turned to a typed angle by moving its end keeps its start
    /// where it is, where steps along the straight line between would drag the start along
    /// with the end. (As every drag went before #362.) Where it can't reach the place, the
    /// flung stops judge it by where its dragged points landed, from the drag's start, not by
    /// its length: it ends on the shape one solve from the start gives with them put there
    /// (see [`flings_unforced`](Self::flings_unforced)).
    pub fn drag_to(&mut self, ids: &[EntityId], delta: DVec2, dragged: &[Param]) -> bool {
        self.drag_to_a_place = true;
        let went = self.drag(ids, delta, dragged);
        self.drag_to_a_place = false;
        went
    }

    /// Land the move in progress at `offset` from where it began, keeping it open, as
    /// [`drag`](Self::drag) from the drawing as the transaction found it would, in one call
    /// of `offset`: what the modal move's confirm ([`crate::tools`]' `confirm_grab`) does
    /// when this returns true, instead of rolling the move back and dragging it again from
    /// the start. (A mouse drag's release already keeps its move as it is.)
    ///
    /// Only when that comes out the same, bit for bit: the drag of `ids` going on is the
    /// one that began with this transaction ([`DragSession::fresh`]) and nothing has changed
    /// since its last frame (as [`drag`](Self::drag) tells without looking); every part of it
    /// goes whole (nothing solved, refused or stepped, on any frame); no frame's walls or
    /// offsets followed it; and the drawing's make-up is as it began. Each point it moves is
    /// then set to where the drag found it plus `offset` (as that one call puts it: not the
    /// frames' offsets added up, which can differ in the last bit), its rounds normalized,
    /// the index told, and walls, offsets and hatches followed, as that call does. False,
    /// with nothing changed, otherwise.
    pub fn land_whole_move(&mut self, ids: &[EntityId], offset: DVec2, dragged: &[Param]) -> bool {
        if self.land_whole_off {
            return false;
        }
        if offset == DVec2::ZERO {
            return false;
        }
        let ids = &self.without_offset_pieces(ids);
        if ids.is_empty() {
            return false;
        }
        let ids = &self.with_handles(ids);
        let Some(s) = &self.drag_session else {
            return false;
        };
        let (scope, _) = self.drag_scope_and_parts(ids);
        let lands = self.doc.in_transaction()
            && s.serial == self.doc.transaction_serial()
            && s.ids == *ids
            && s.dragged == dragged
            && s.lineage == self.doc.lineage()
            && s.geometry == Some(self.doc.geometry())
            && (Rc::ptr_eq(&s.scope, &scope) || *s.scope == *scope)
            && s.fresh
            && s.revision == self.doc.revision()
            && !s.followed
            && s.make_up == self.doc.make_up()
            && !s.whole.points.is_empty()
            && s.parts.iter().all(|p| p.moves_whole);
        if !lands {
            return false;
        }
        let s = self.drag_session.take().expect("a drag going on");
        self.drag_solves = 0;
        self.drag_unfinished = 0;
        self.drag_folds = 0;
        self.drag_folds_kept = 0;
        self.drag_length_tries = (0, 0, 0);
        self.drag_solved = 0;
        for &(id, p) in &s.whole.points {
            let at = p + offset;
            if self.doc.point(id).ok() != Some(at) {
                let _ = self.doc.set_point(id, at);
            }
        }
        self.doc.normalize_arcs_using(&s.whole.moved);
        self.index
            .update_moved(&self.doc, s.whole.scope.iter().copied());
        self.index.rebuild_if_many_moved(&self.doc);
        if self.doc.has_walls() {
            let before = self.doc.revision();
            self.follow_walls_with(s.joins.as_deref());
            if self.doc.revision() != before {
                self.index.update_moved_with_curves(
                    &self.doc,
                    self.doc.entities_touched_in_transaction(),
                );
            }
        }
        if self.doc.has_offsets() {
            let before = self.doc.revision();
            self.follow_offsets();
            if self.doc.revision() != before {
                self.index.update_moved_with_curves(
                    &self.doc,
                    self.doc.entities_touched_in_transaction(),
                );
            }
        }
        self.carry_hatches();
        self.landed_whole += 1;
        true
    }

    /// Where a frame that went left the scope (see [`DragSession::end`]): the parts that go
    /// whole at their start moved by `to` (the points of their rounds, which normalizing may
    /// set a little off that, read back), their other points where they were, and the parts
    /// that solve as they are now.
    fn drag_end(&self, parts: &[DragPart], whole: &WholeMove, to: DVec2) -> Geometry {
        let mut end = Geometry::default();
        end.points.reserve(whole.points.len() + whole.kept.len());
        for &(id, p) in whole.points.iter().chain(&whole.kept) {
            let at = if whole.rounds.contains(&id) {
                self.doc.point(id).unwrap_or(p)
            } else if whole.moved.contains(&id) {
                p + to
            } else {
                p
            };
            end.points.push((id, at));
        }
        end.circles.extend_from_slice(&whole.circles);
        let mut runs = 0;
        for part in parts.iter().filter(|p| !p.moves_whole) {
            let g = self.geometry_of(&part.scope);
            end.points.extend(g.points);
            end.circles.extend(g.circles);
            runs += 1;
        }
        // (In id order, one list, not the runs side by side: the next frame looks points up in
        // it by id. Only where a part solves: a drag of parts that all go whole judges none.)
        if runs > 0 {
            end.points.sort_unstable_by_key(|&(id, _)| id);
            end.circles.sort_unstable_by_key(|&(id, _)| id);
        }
        end
    }

    /// The parts of a drag's scope as it starts (see [`DragPart`]): the dragged ids and
    /// parameters, the starting geometry and smooth anchors of each, and whether it has
    /// anything to solve.
    #[allow(clippy::too_many_arguments)]
    fn drag_parts(
        &self,
        scope: &HashSet<EntityId>,
        parts: &[Rc<HashSet<EntityId>>],
        ids: &[EntityId],
        dragged: &[Param],
        start: &Geometry,
        lowering: Option<&drift_solver::Lowering>,
        curves: bool,
    ) -> Vec<DragPart> {
        let part_of: HashMap<EntityId, usize> = parts
            .iter()
            .enumerate()
            .flat_map(|(k, p)| p.iter().map(move |&id| (id, k)))
            .collect();
        // (A round whose every point is dragged moves whole, keeping its shape: nothing to
        // solve for it. Moving whole curves drags all their points.)
        let all_dragged: HashSet<Param> = dragged.iter().copied().collect();
        let reasons = drift_solver::solve_reasons_with(&self.doc, scope, lowering, |id| {
            self.doc.get(id).is_some_and(|e| {
                e.kind
                    .points()
                    .all(|p| Param::point(p).iter().all(|q| all_dragged.contains(q)))
            })
        });
        let mut out: Vec<DragPart> = parts
            .iter()
            .map(|p| DragPart {
                scope: p.clone(),
                ids: Vec::new(),
                dragged: Vec::new(),
                dragged_set: HashSet::new(),
                start: Geometry::default(),
                needs_solve: false,
                moves_whole: false,
                smooth: Vec::new(),
                relations: Rc::new(Vec::new()),
                constraints: Vec::new(),
                lowered_lines: Vec::new(),
                touching: Rc::default(),
                holding: Vec::new(),
                unpinned: false,
                free_dragged: Vec::new(),
                held_radii: Vec::new(),
                held_lines: Vec::new(),
                orientation: Rc::default(),
            })
            .collect();
        for id in &reasons {
            if let Some(&k) = part_of.get(id) {
                out[k].needs_solve = true;
            }
        }
        let at = |id: &EntityId| part_of.get(id).copied();
        for id in ids {
            if let Some(k) = at(id) {
                out[k].ids.push(*id);
            }
        }
        for &q in dragged {
            let (Param::X(id)
            | Param::Y(id)
            | Param::Radius(id)
            | Param::MidX(id)
            | Param::MidY(id)) = q;
            if let Some(k) = at(&id) {
                out[k].dragged.push(q);
                out[k].dragged_set.insert(q);
            }
        }
        for &(id, p) in &start.points {
            if let Some(k) = at(&id) {
                out[k].start.points.push((id, p));
            }
        }
        for &(id, r) in &start.circles {
            if let Some(k) = at(&id) {
                out[k].start.circles.push((id, r));
            }
        }
        for (&id, &r) in &start.radii {
            if let Some(k) = at(&id) {
                out[k].start.radii.insert(id, r);
            }
        }
        for (&id, &l) in &start.lengths {
            if let Some(k) = at(&id) {
                out[k].start.lengths.insert(id, l);
            }
        }
        for &(id, length) in &start.lines {
            if let Some(k) = at(&id) {
                out[k].start.lines.push((id, length));
            }
        }
        // Each relation, constraint and lowered line to its part (in the drawing's order, as
        // the solver would find them).
        let mut relations: Vec<drift_solver::Relations> = vec![Vec::new(); out.len()];
        for (id, l) in drift_solver::relations(&self.doc, lowering) {
            if let Some(k) = l.entities().iter().find_map(at) {
                relations[k].push((id, l));
            }
        }
        for (part, r) in out.iter_mut().zip(relations) {
            // (The drawing is as the drag found it: where the relations hold.)
            part.touching = Rc::new(drift_solver::touching_ends(&self.doc, &r));
            part.relations = Rc::new(r);
        }
        for (id, c) in self.doc.constraints() {
            let mut touched: Vec<usize> = c.entities().filter_map(|e| at(&e)).collect();
            touched.sort_unstable();
            touched.dedup();
            for k in touched {
                out[k].constraints.push((id, *c));
            }
        }
        for line in lowering
            .iter()
            .flat_map(|l| l.of.values().flatten().chain(&l.extra))
            .flat_map(drift_solver::Lowered::entities)
        {
            if let Some(k) = at(&line) {
                out[k].lowered_lines.push(line);
            }
        }
        for anchor in self.smooth_anchors(scope) {
            if let Some(k) = at(&anchor.0) {
                out[k].smooth.push(anchor);
            }
        }
        for part in &mut out {
            part.moves_whole = !part.needs_solve
                && !self.stretches_hanging_line(&part.ids, &part.dragged_set, &part.start);
        }
        // (The locked geometry and what walls, openings and offsets made: each a walk over the
        // whole drawing, so found once for the drag, not once per part that solves.)
        let solving = out.iter().any(|p| p.needs_solve);
        let locked = if solving {
            self.doc.locked_entities()
        } else {
            Default::default()
        };
        let made: HashSet<EntityId> = if solving && (self.doc.has_walls() || self.doc.has_offsets())
        {
            self.doc.wall_owners().of.into_keys().collect()
        } else {
            HashSet::new()
        };
        for part in out.iter_mut().filter(|p| p.needs_solve) {
            self.find_held_shapes(part, &locked, &made);
            // (The drawing is as the drag found it.)
            part.orientation = Rc::new(drift_solver::Orientation::among_kept(
                &self.doc,
                Some(&part.scope),
                &part.constraints,
                &part.start.radii,
                &part.start.circles,
            ));
        }
        // (Only parts that solve can fail to land; the rest pay nothing for it.)
        if curves && solving {
            // What walls, openings and offsets made, the walls' centrelines, and the offsets'
            // sources: geometry with a record that remakes it, which a part isn't moved with.
            let owned: HashSet<EntityId> = if self.doc.has_walls() || self.doc.has_offsets() {
                made.iter()
                    .copied()
                    .chain(
                        self.doc
                            .offsets()
                            .flat_map(|(_, o)| o.source.iter().copied()),
                    )
                    .collect()
            } else {
                HashSet::new()
            };
            let edit_scope = self.edit_scope();
            for part in out.iter_mut().filter(|p| p.needs_solve) {
                let pinned = part.constraints.iter().any(|(_, c)| pins(c))
                    || part.scope.iter().any(|id| {
                        locked.contains(id)
                            || owned.contains(id)
                            || edit_scope.as_ref().is_some_and(|e| !e.contains(id))
                    });
                if pinned {
                    continue;
                }
                part.unpinned = true;
                let dragged =
                    |p: EntityId| Param::point(p).iter().all(|q| part.dragged_set.contains(q));
                let mut holding: Vec<EntityId> = part
                    .constraints
                    .iter()
                    .filter(|&&(id, _)| !self.doc.is_driven(id))
                    .filter_map(|(_, c)| held_on(c))
                    .filter(|&(point, _)| dragged(point))
                    .flat_map(|(_, on)| on)
                    .filter(|curve| !part.ids.contains(curve))
                    .collect();
                holding.sort_unstable();
                holding.dedup();
                part.holding = holding;
            }
        }
        out
    }

    /// `part`'s [`free_dragged`](DragPart::free_dragged),
    /// [`held_radii`](DragPart::held_radii) and [`held_lines`](DragPart::held_lines), from its
    /// relations as the drag begins (driven ones hold nothing). A coordinate is fixed by `Fix`,
    /// `FixX` or `FixY`, by being locked, or by coinciding with a point so fixed, through any
    /// chain of `Coincident`s; a curve is moved by the drag where one of its points is dragged,
    /// or coincides with a dragged point, and the drag can move it, or where its radius itself
    /// is dragged.
    ///
    /// Not held, so never judged: what walls and offsets make (they are made again from their
    /// sources after the drag moves), and a line no longer than [`NO_WAY_ROUND`], which has no
    /// way round to keep.
    ///
    /// `locked` is the drawing's locked geometry ([`Document::locked_entities`]) and `made`
    /// what walls, openings and offsets made (the keys of [`Document::wall_owners`], empty
    /// without walls or offsets): found once for the whole drag by [`Self::drag_parts`].
    ///
    /// [`Document::locked_entities`]: drift_core::Document::locked_entities
    /// [`Document::wall_owners`]: drift_core::Document::wall_owners
    fn find_held_shapes(
        &self,
        part: &mut DragPart,
        locked: &std::collections::BTreeSet<EntityId>,
        made: &HashSet<EntityId>,
    ) {
        let mut fixed: HashMap<EntityId, [bool; 2]> = HashMap::new();
        for id in part.scope.iter().filter(|id| locked.contains(id)) {
            if let Some(e) = self.doc.get(*id) {
                for p in e.kind.points() {
                    fixed.insert(p, [true, true]);
                }
            }
        }
        let mut coincident = Vec::new();
        for (_, c) in part
            .constraints
            .iter()
            .filter(|&&(id, _)| !self.doc.is_driven(id))
        {
            match *c {
                Constraint::Fix { point, .. } => {
                    fixed.insert(point, [true, true]);
                }
                Constraint::FixX { point, .. } => fixed.entry(point).or_default()[0] = true,
                Constraint::FixY { point, .. } => fixed.entry(point).or_default()[1] = true,
                Constraint::Coincident { a, b } => coincident.push((a, b)),
                _ => {}
            }
        }
        // (Coincident points share their coordinates: what fixes one fixes all it is joined to.)
        let mut changed = true;
        while changed {
            changed = false;
            for &(a, b) in &coincident {
                let fa = fixed.get(&a).copied().unwrap_or_default();
                let fb = fixed.get(&b).copied().unwrap_or_default();
                let joined = [fa[0] || fb[0], fa[1] || fb[1]];
                for p in [a, b] {
                    let f = fixed.entry(p).or_default();
                    if *f != joined {
                        *f = joined;
                        changed = true;
                    }
                }
            }
        }
        let mut moved: HashSet<EntityId> = HashSet::new();
        for &(id, p) in &part.start.points {
            if !part.dragged_set.contains(&Param::X(id)) {
                continue;
            }
            let f = fixed.get(&id).copied().unwrap_or_default();
            if !(f[0] && f[1]) {
                part.free_dragged.push((id, p, [!f[0], !f[1]]));
                moved.insert(id);
            }
        }
        let mut changed = true;
        while changed {
            changed = false;
            for &(a, b) in &coincident {
                if moved.contains(&a) != moved.contains(&b) {
                    moved.insert(a);
                    moved.insert(b);
                    changed = true;
                }
            }
        }
        let unheld = |id: EntityId, points: &[EntityId]| {
            made.contains(&id) || points.iter().any(|p| moved.contains(p))
        };
        let mut held: Vec<(EntityId, f64)> = Vec::new();
        let mut lines: Vec<(EntityId, DVec2, DVec2)> = Vec::new();
        for &id in part.scope.iter() {
            let (points, radius) = match self.doc.get(id).map(|e| e.kind) {
                Some(EntityKind::Arc { center, start, end }) => {
                    (vec![center, start, end], part.start.radii.get(&id).copied())
                }
                Some(EntityKind::Circle { center, .. }) => (
                    vec![center],
                    part.start
                        .circles
                        .binary_search_by_key(&id, |&(c, _)| c)
                        .ok()
                        .map(|i| part.start.circles[i].1),
                ),
                Some(EntityKind::Line { a, b }) => {
                    if !unheld(id, &[a, b])
                        && let (Ok(pa), Ok(pb)) = (self.doc.point(a), self.doc.point(b))
                        && pa.distance(pb) > NO_WAY_ROUND
                    {
                        lines.push((id, pa, pb));
                    }
                    continue;
                }
                _ => continue,
            };
            if let Some(r) = radius
                && !unheld(id, &points)
                && !part.dragged_set.contains(&Param::Radius(id))
            {
                held.push((id, r));
            }
        }
        held.sort_unstable_by_key(|&(id, _)| id);
        lines.sort_unstable_by_key(|&(id, ..)| id);
        part.held_radii = held;
        part.held_lines = lines;
    }

    /// [`find_held_shapes`](Self::find_held_shapes) for one part, finding the locked
    /// geometry and what walls and offsets made for it alone (as it did before they were
    /// found once per drag): for the tests, to show both give the same.
    #[cfg(test)]
    fn find_held_shapes_alone(&self, part: &mut DragPart) {
        let locked = self.doc.locked_entities();
        let made: HashSet<EntityId> = if self.doc.has_walls() || self.doc.has_offsets() {
            self.doc.wall_owners().of.into_keys().collect()
        } else {
            HashSet::new()
        };
        self.find_held_shapes(part, &locked, &made);
    }

    /// Whether every coordinate of `part`'s dragged points that the drag can move
    /// ([`DragPart::free_dragged`]) is at its target, the drag's start moved by `offset`, to
    /// within the length bar `bar` (read through `drift_solver::landed_within`).
    fn landed_where_free(&self, part: &DragPart, offset: DVec2, bar: f64) -> bool {
        part.free_dragged
            .iter()
            .all(|&(id, start, [free_x, free_y])| {
                let to = start + offset;
                self.doc.point(id).is_ok_and(|at| {
                    let off = at - to;
                    let off = DVec2::new(
                        if free_x { off.x } else { 0.0 },
                        if free_y { off.y } else { 0.0 },
                    );
                    off.length() <= drift_solver::landed_within(bar, to)
                })
            })
    }

    /// Whether `part`, moved by `offset` from where the drag found it, grew an arc or circle it
    /// doesn't move, or crushed a held line at #278's pace (both of the next two, landed or
    /// not), or didn't land and broke a shape the drag doesn't move: changed the radius of a
    /// held arc or circle by more than [`SHAPE_HOLD`] times the offset, shortened a held line
    /// by more than half [`LINE_HOLD`] times the offset while moving an end of it more than
    /// that times it, or left a held line at [`COLLAPSED_LINE`] of its length. A frame [`drag`](Self::drag) refuses, so the drag
    /// stops at the last shape that went. Judged on the frame's result against the drag's start
    /// and the frame's offset from it, not step by step: how the frame's own steps were split
    /// doesn't enter.
    ///
    /// Landed: every coordinate of a dragged point that the drag can move is at its target, to
    /// within the length bar the frame's last solve was held to (`bar`, read through
    /// `drift_solver::landed_within`): what a solve that lands leaves, far below any misfit
    /// that matters.
    fn breaks_held_shape(&self, part: &DragPart, offset: DVec2, bar: f64) -> bool {
        if ablation::off(Switch::HeldShapeStop)
            || (part.held_radii.is_empty() && part.held_lines.is_empty())
        {
            return false;
        }
        let landed = self.landed_where_free(part, offset, bar);
        // An arc or circle the drag doesn't move never grows, landed or not: the binding rule
        // (a drag whose radii can't follow stops at the last valid shape, and radii are never
        // grown; circles as arcs, the user's decision of 2026-11-11). Since PR 3 a solve that
        // can only land by growing one finishes (f3's move, #281, used to crawl to the cap and
        // be refused for not finishing), so it is stopped here. Grown means by more than a
        // solve meets a kept shape to: the bar, or `FOLD_MET` of it.
        let grew = part.held_radii.iter().any(|&(id, was)| {
            drift_solver::radius_of(&self.doc, id).is_some_and(|r| {
                r - was
                    > (drift_solver::fold_met() * was)
                        .max(drift_solver::landed_within(bar, DVec2::splat(was)))
            })
        });
        if grew && !ablation::off(Switch::NeverGrow) {
            return true;
        }
        // Nor is a line the drag doesn't move crushed to nothing at the pace of #278's escape,
        // landed or not: shortened to [`COLLAPSED_LINE`] of its length, faster than half
        // [`LINE_HOLD`] times the offset, an end flung more than that times it (the pin's free
        // end sliding onto its fixed one). A solve can land that way (the pin at some turns,
        // where the first step of the relations' stage happens to reach the root where the line
        // has collapsed, which lands; at most turns it crawls and doesn't), and which root a
        // step reaches is round-off's to decide (#396's ubuntu run: the pin turned 37° went
        // there; on Windows it stops). A landed frame that shortens a line at the geometry's own
        // pace goes as before, even to nothing, and so does one that only settles a start the
        // relations didn't hold.
        let most_line = LINE_HOLD * offset.length();
        let line_state = |&(id, a0, b0): &(EntityId, DVec2, DVec2)| {
            let Some(EntityKind::Line { a, b }) = self.doc.get(id).map(|e| e.kind) else {
                return None;
            };
            let (Ok(pa), Ok(pb)) = (self.doc.point(a), self.doc.point(b)) else {
                return None;
            };
            Some((
                a0.distance(b0),
                pa.distance(pb),
                pa.distance(a0).max(pb.distance(b0)),
            ))
        };
        // (Judged by how far its ends went, which is at least how much it shortened: a frame
        // let go never moves a point of a line it shortens fast more than the threshold. The
        // half only tells a line sliding along itself from one that swings by a lever's own
        // geometry, not a second limit: a line that shortens by less while an end swings
        // farther goes, as it always did.)
        let flung_short =
            |&(was, now, flung): &(f64, f64, f64)| was - now > most_line / 2.0 && flung > most_line;
        let crushed = |&(was, now, _): &(f64, f64, f64)| now <= COLLAPSED_LINE * was;
        if !ablation::off(Switch::CrushedLineStop)
            && part
                .held_lines
                .iter()
                .filter_map(line_state)
                .any(|l| flung_short(&l) && crushed(&l))
        {
            return true;
        }
        if landed {
            return false;
        }
        let most = SHAPE_HOLD * offset.length();
        let radius_broken = !ablation::off(Switch::UnlandedRadiusHold)
            && part.held_radii.iter().any(|&(id, was)| {
                let now = match self.doc.get(id).map(|e| e.kind) {
                    Some(EntityKind::Circle { radius, .. }) => Some(radius),
                    Some(EntityKind::Arc { .. }) => drift_solver::radius_of(&self.doc, id),
                    _ => None,
                };
                now.is_some_and(|r| (r - was).abs() > most)
            });
        radius_broken
            || (!ablation::off(Switch::CrushedLineStop)
                && part
                    .held_lines
                    .iter()
                    .filter_map(line_state)
                    .any(|l| flung_short(&l) || crushed(&l)))
    }

    /// Whether this frame, which moved `part` by `offset` from where the drag found it, didn't
    /// land and flung a shape of it ([`flung`](Self::flung)): changed a curve's size faster
    /// than [`LINE_HOLD`] times the offset, threw a point it doesn't drag farther than that, or
    /// turned an arc or tangency round, where the places its dragged points reached don't force
    /// that. Such a frame [`drag`](Self::drag) refuses: the drag stops at
    /// the last shape that went (the binding rule; #362's Expected, "a small drag moves
    /// geometry about as far as the pointer, or stops at the last valid shape"). Row 8 of
    /// `docs/solver-audit-references.md` 3.1.
    ///
    /// Where the dragged points can't reach their targets, each step of the solve measures its
    /// least change from where the geometry is, not from the drag's start, and the geometry
    /// the dragged points don't pin drifts along what the relations barely resist, pulled by
    /// the part of the move the dragged points can't make; when they give way, nothing pulls
    /// it back. #362's seeds, one small frame from the start: a shared corner drifted 88 up a
    /// line that grew 10 to 98 for a drag of 0.35 (any place along it met every relation), an
    /// arc with a dragged end went from a radius of 12 to 282 for 0.39, a line with a dragged
    /// end was crushed 15 to 0 for 0.075. None of those is held, so no other stop judged them.
    /// The same drift throws points with no size changed that fast (seed 144: a carried point
    /// went 6.4 for a drag of 0.05), and turns an arc past what each step's way-round test
    /// sees (seed 400: an arc's sweep jumped for a drag of 0.19).
    ///
    /// Forced: one more solve from the drag's start, its dragged points asked to be exactly
    /// where this frame left them (places they can reach, so nothing pulls at what they can't),
    /// meets the part's relations, and changes that size or throws that point too: at least
    /// [`AVOIDED`] (half) as far as the frame did, the same way (a point along the frame's own
    /// throw, a size the same sign). Where it doesn't, the frame's change came from the pull,
    /// and it is a fling. The check is held to the frame's own change, not to a bar: a frame
    /// that threw a point 3000 times the offset isn't forced by a check that moved it 50 times
    /// (the review of round 3: seed 279 moved two fifths of its offset, the frame threw a point
    /// 175 times it and the check 63 times, and the frame went;
    /// `continuity_362_forced_is_judged_against_the_frames_own_fling`). A check that missed
    /// the places counts, for each flung thing, the share of the dragged points' move it missed
    /// by as if it had made that share of the change itself
    /// ([`forced_by_check`](Self::forced_by_check)): one that misses by a hair is judged as
    /// one that lands, one that misses by half the move shows nothing, and there is no edge
    /// between (a frame whose check avoided every fling went when the check missed by more than
    /// a thousandth of the offset: seed 309,
    /// `continuity_362_a_check_a_hair_off_the_places_still_shows_a_fling`). A turn is a fling
    /// where that solve meets the relations and keeps the way round, landed on the places or
    /// not (a turned shape puts the dragged points where only it reaches, so a solve that keeps
    /// the way round may stop short of them; it has shown the turn avoidable). So is any of
    /// them where that solve doesn't go at all (it decides nothing, and the stop is the safe
    /// side). Each flung size, point and turn is judged on its own, and the frame goes only if
    /// all of them are forced. Otherwise (the check breaks a relation, or makes the same
    /// changes) the change is what the dragged points' own moves force, and the frame goes: a
    /// lever whose far end carries a line swings, stretching that line hundreds of times the
    /// pointer's move (row 1, `a_lever_carrying_a_line_still_goes_at_any_advantage`; at 1:300
    /// the frame stretched it a hair past the bar and the check a hair short, the same way:
    /// `a_lever_carrying_a_line_goes_frame_after_frame`), and an arc whose end slides on a rail
    /// grows at its own pace, the pointer on the rail or off it
    /// (`an_arc_its_end_on_a_rail_follows_a_pointer_off_the_rail`); a lever at any advantage
    /// throws its far end with the dragged point, and a forced swing out of a held line's
    /// through-point throws what hangs on the line (the check solve, its dragged points put
    /// there, throws them the same way: #362's seeds 146 and 279, which go). The dragged points
    /// themselves are never judged here: they follow as near the pointer as the relations allow
    /// (rows 1 and 2). The check solve runs only for a frame that didn't land and flung
    /// something; its geometry, budgets and fold counts are put back after; it goes the way
    /// the frame goes ([`solve_from_to`](Self::solve_from_to): in one solve, in
    /// halves where that fails, in steps from the start on a move longer than a step), and
    /// where it stops short of the places, more solves from where it stopped onto them
    /// (`flung-check-settles`). Turns are judged against the
    /// drag's start, as every other stop here, and only in a frame no longer than a step: a
    /// longer one goes in steps, each judged for turns as it is taken, and over them an arc's
    /// sweep may go far from where it began.
    ///
    /// A curve crushed to nothing that fast ([`COLLAPSED_LINE`] of its size) is a fling
    /// whether or not the places force it, with no check solve: as the crushed-line stop
    /// holds for a line the drag doesn't move, landed or not
    /// ([`breaks_held_shape`](Self::breaks_held_shape)), here for any curve of the part, a
    /// line with a dragged end too, in a frame that didn't land. #362's seed 69: an arc moved
    /// 0.075, and the line tangent to it at its dragged end was crushed 15 to 0; with the
    /// arc's points put where that frame left them, a solve from the start crushes it too.
    /// After a stop as before one (below): crushed that fast from the last shape that went, by
    /// one frame's move.
    ///
    /// Not judged for a frame that landed: one that lands at a size changed that fast, or with
    /// a point thrown, goes, as before (#362's seed 319). So the frame that brings a drag held
    /// by a stop home (the pointer back where it began, which lands on the start exactly) goes
    /// whatever it moves.
    ///
    /// Right after a frame this rule refused (`stopped`: one frame's move, from the offset the
    /// refused frame asked for; the last shape that went; and where the refused frame's solve
    /// left the part, the drag's shape at that offset), a frame that doesn't land is judged
    /// against the last shape that went too (`flung-stays-stopped`): a size it changes or a
    /// point it moves farther from that shape than [`LINE_HOLD`] times that move plus what it
    /// changed it from the refused frame's shape (its own move, which the drag makes there
    /// stopped or not), taking it farther from where the drag found it than that shape had it,
    /// is held-back motion coming through. It refuses the frame unless forced: the check solve
    /// from the drag's start, as forced is defined, goes, meets every relation, and moves it at
    /// least [`AVOIDED`] as far from that shape the same way. Held to half the bar rather than
    /// to the frame's own move, the check read such frames as forced, and a stop let the motion
    /// it held through in one frame (the review of round 3: seed 400 in frames of a tenth, on
    /// the way back, refused three frames and then moved a point 213 times a frame's move, where
    /// the check moved it a hundredth as far; `continuity_362_a_stop_lets_only_forced_motion_through`). What
    /// the start's check does force comes through in one frame however long the stop before it:
    /// the check from the last shape that went (tried, and dropped) let the same motion
    /// through, and held for good drags the start's check lets go (seed 146 in frames of a
    /// tenth of its offset: 1 frame of 150; `continuity_362_a_forced_swing_goes_after_a_stop`).
    /// A check that doesn't go decides nothing here, though the first check, where it doesn't
    /// go, refuses: this one is asked only of a frame that flung nothing from the drag's
    /// start, and refusing held for good the drags the start's check can't follow (seed 188 in
    /// frames of half its offset: 0 of 32, where 15 go;
    /// `continuity_362_a_stop_lifts_where_the_start_check_cannot_follow`). A crush counts after a
    /// stop as before it (`continuity_362_a_crush_is_refused_after_a_stop_too`: seed 69 in
    /// frames of a quarter crushed its line on frame 8, after 7 refused). Motion back towards
    /// where the drag found it isn't held back: the frame that brings the drag home lands and
    /// goes whatever it moves, so holding the way back would only defer the motion into that
    /// frame. A fling this rule stopped can't come through later just because the pointer has
    /// gone far enough that it is under a hundred times the whole offset (the review of round
    /// 1: seed 44, dragged on in frames of 0.35, refused 15 frames and then threw a carried
    /// point 554 in one frame). What the places force goes after a stop as before it (the
    /// review of round 2: seeds 146 and 279 in frames of a quarter of theirs refused their
    /// first frames as flings, then never went again while the pointer went on).
    ///
    /// A typed move ([`drag_to`](Self::drag_to): `typed`) has no pointer and no pace: it is
    /// judged by where its dragged points land, from the drag's start (the review of round 3,
    /// `continuity_362_typed_moves_are_judged_by_where_they_land`). One that doesn't land ends
    /// on the check's shape, the solve from the start to the places it reached, which flings
    /// only what those places force; it is refused where that solve doesn't go, or where the
    /// shape it ends on crushes a curve to nothing (`typed-lands-from-start`). A solve that
    /// doesn't go refuses only a move that flung something (past a hundred times its own
    /// length) or crushed a curve: one that did neither keeps the typed solve's shape, as before
    /// (`continuity_362_a_typed_move_that_flings_nothing_goes`). Held to a hundred times
    /// its own length, as a pointer's frame is, a typed move went or was refused by its size (seeds 146 and 279
    /// were refused at a quarter of their offsets and went at one; four nudges of a quarter
    /// were refused where one of the whole went).
    fn flings_unforced(
        &mut self,
        frame: &mut DragFrame<'_>,
        part: &DragPart,
        offset: DVec2,
        stopped: Option<(f64, &Geometry, Option<&Geometry>)>,
        typed: bool,
    ) -> bool {
        if self.landed_where_free(part, offset, frame.bar) {
            return false;
        }
        let frame_bar = frame.bar;
        // (Stopped by this rule: judged against the last shape that went too, see above. A
        // typed move is judged by where it lands, from the drag's start alone.)
        let stopped = stopped.filter(|_| !typed).map(|(pace, last, refused)| {
            // (The refused frame's shape only where it solved this part.)
            let refused = refused
                .filter(|r| {
                    let has: HashSet<EntityId> = r.points.iter().map(|&(id, _)| id).collect();
                    part.start.points.iter().all(|(id, _)| has.contains(id))
                })
                .map(|r| part_shape(part, r));
            (pace, part_shape(part, last), refused)
        });
        let flung_since = stopped
            .as_ref()
            .map(|(pace, last, refused)| {
                self.flung_beyond(
                    part,
                    last,
                    refused.as_ref(),
                    Some(&part.start),
                    LINE_HOLD * pace,
                    frame_bar,
                )
            })
            .filter(|f| !f.is_empty());
        let flung = self.flung(part, offset, frame.bar);
        let any = !flung.is_empty() || flung_since.is_some();
        if !any && !typed {
            return false;
        }
        // (A curve crushed to nothing that fast refuses, forced or not, after a stop as before
        // one: from the last shape that went, by one frame's move. A typed move is judged by
        // the shape it lands on, below.)
        let crushed_since = flung_since.as_ref().is_some_and(|f| f.crushed);
        if (flung.crushed && !typed)
            || crushed_since
            || (any && ablation::off(Switch::FlungForcedGoes))
        {
            return true;
        }
        let ended = self.geometry_of(frame.scope);
        // (The drag's fold counts are the frame's own: the check's fold tries aren't counted.)
        let folds = (self.drag_folds, self.drag_folds_kept);
        let kept = (
            frame.solves_left,
            frame.unfinished_left,
            frame.fold_solves_left,
            frame.fold_unfinished_left,
            frame.wandered,
            frame.kept_wandered,
            frame.bar,
            frame.first_bar,
            frame.fold,
        );
        let pushed = std::mem::take(&mut frame.pushed);
        // (The places the frame left its dragged points at.)
        let places: HashMap<EntityId, DVec2> = part
            .start
            .points
            .iter()
            .filter(|&&(id, _)| frame.dragged_set.contains(&Param::X(id)))
            .map(|&(id, p)| {
                (
                    id,
                    ended
                        .points
                        .iter()
                        .find(|&&(e, _)| e == id)
                        .map_or(p, |&(_, at)| at),
                )
            })
            .collect();
        // (How far the frame moved its dragged points from `from`: what its changes came with.)
        let reach = |from: &Geometry| {
            from.points
                .iter()
                .filter_map(|&(id, p)| places.get(&id).map(|&to| p.distance(to)))
                .fold(0.0, f64::max)
        };
        let band = !ablation::off(Switch::FlungCheckBand);
        let mut unforced = false;
        // (A typed move's shape: the check's, where that goes and meets every relation.)
        let mut landing = None;
        if !flung.is_empty() || typed {
            let check = self.check_from(frame, part, &places, offset);
            if !check.went {
                // (A check solve that doesn't go decides nothing, and the frame is refused as a
                // fling: the stop is the safe side of the binding rule. #362's seed 188: an arc
                // turned for a drag of 0.19, and the solve from the start to where the frame
                // left the dragged points doesn't go, in one solve or in halves. A typed move
                // is refused so too where it flung something, or crushed a curve; one that did
                // neither has nothing to refuse, and keeps its own solve's shape.)
                self.restore_geometry(&ended);
                unforced = !typed || any || self.crushed_from(part, offset);
            } else if typed {
                // (A typed move that doesn't land ends on the check's shape: where one solve
                // from the start puts its dragged points at the places it reached. Whatever the
                // typed solve flung on the way, the move has no pace to judge it by; that shape
                // throws only what those places force. Refused where it crushes a curve to
                // nothing, as row 8 refuses a crushed curve forced or not.)
                // (Where the check breaks a relation its changes are what the places force, and
                // the move ends on the typed solve's own shape, judged for crushes the same.)
                if check.met {
                    landing = Some(self.geometry_of(frame.scope));
                } else {
                    self.restore_geometry(&ended);
                }
                unforced = self.crushed_from(part, offset);
            } else {
                // (Forced is judged one flung thing at a time: a size or a point the frame
                // flung that the check solve, meeting every relation, didn't change at least
                // [`AVOIDED`] as far the same way is a fling, whatever else the places forced.
                // A turn is a fling where the check solve keeps that way round and meets every
                // relation, landed on the places or not: a turned arc or tangency puts the
                // dragged points where only the turned shape reaches (a line tangent to the arc
                // it turned past), so a solve that keeps the way round may stop short of them,
                // and has shown the turn avoidable. #362's seed 400: two lines tangent at an
                // arc's end, one hung from a fixed point, moved 0.19; the arc turned, and the
                // solve to where that left the lines stops short of them with the arc as it
                // was. But an arc whose sweep the check left within `SHAPE_HOLD` times the
                // offset (along its circle) of the frame's has shown nothing avoided
                // ([`Flung::turned_beyond`]).)
                let check_flung = self.flung(part, offset, frame.bar);
                let forced = if band {
                    self.forced_by_check(
                        &flung,
                        &part.start,
                        &ended,
                        check.miss,
                        reach(&part.start).max(offset.length()),
                    )
                } else {
                    !check.near || flung.sizes_and_points_within(&check_flung)
                };
                unforced = (check.met && !forced)
                    || (check.met
                        && !ablation::off(Switch::FlungTurnStop)
                        && flung.turned_beyond(
                            &check_flung,
                            &self.doc,
                            SHAPE_HOLD * offset.length(),
                        ));
            }
        }
        // (Since the last shape that went, right after a stop: what the frame flung from it,
        // forced where the same check, from the drag's start, makes those moves too. A check
        // that doesn't go decides nothing here, and the frame goes: it flung nothing from the
        // start, and refusing it would hold the drag for good wherever the start's check can't
        // follow: see above.)
        if let (false, Some(since), Some((pace, last, _))) = (unforced, &flung_since, &stopped) {
            let check = self.check_from(frame, part, &places, offset);
            // (One that doesn't go lets this frame through: see above.)
            unforced = check.went
                && check.met
                && !self.forced_by_check(since, last, &ended, check.miss, reach(last).max(*pace));
        }
        match landing.filter(|_| !unforced) {
            Some(shape) => self.restore_geometry(&shape),
            None => self.restore_geometry(&ended),
        }
        self.index
            .update_moved(&self.doc, frame.scope.iter().copied());
        (
            frame.solves_left,
            frame.unfinished_left,
            frame.fold_solves_left,
            frame.fold_unfinished_left,
            frame.wandered,
            frame.kept_wandered,
            frame.bar,
            frame.first_bar,
            frame.fold,
        ) = kept;
        frame.pushed = pushed;
        (self.drag_folds, self.drag_folds_kept) = folds;
        unforced
    }

    /// One check solve of [`flings_unforced`](Self::flings_unforced): from the drag's start,
    /// its dragged points asked to be exactly at `places` (where the frame left
    /// them), the way a frame goes ([`solve_from_to`](Self::solve_from_to)), with fresh
    /// budgets; where it stops short of the places, more solves from where it stopped onto
    /// them (`flung-check-settles`). Leaves the part where the check put it.
    fn check_from(
        &mut self,
        frame: &mut DragFrame<'_>,
        part: &DragPart,
        places: &HashMap<EntityId, DVec2>,
        offset: DVec2,
    ) -> Check {
        frame.solves_left = frame_solves();
        frame.unfinished_left = unfinished_work();
        frame.fold_solves_left = frame_solves();
        frame.fold_unfinished_left = unfinished_work();
        frame.wandered = 0;
        frame.kept_wandered = 0;
        frame.first_bar = 0.0;
        frame.fold = false;
        frame.pushed = Pushed::default();
        let mut here = part.start.clone();
        here.radii = part.start.radii.clone();
        here.lengths = part.start.lengths.clone();
        here.lines = part.start.lines.clone();
        here.asked = places.clone();
        self.restore_geometry(&here);
        let went = self.solve_from_to(frame, part, &here);
        let bar = frame.bar;
        // (Near: within a thousandth of the offset, or the bar if that is coarser. A solve
        // from the start to places a frame's steps reached lands near them, not always to the
        // bar: #362's seed 34 missed by 6e-7 for a drag of 0.39.)
        let near_now = |ed: &Self| {
            here.asked.iter().all(|(&id, &at)| {
                ed.doc.point(id).is_ok_and(|now| {
                    now.distance(at)
                        <= (FORCED_NEAR * offset.length()).max(drift_solver::landed_within(bar, at))
                })
            })
        };
        let mut near = near_now(self);
        // (Short of the places, more solves from where it stopped onto them (up to
        // [`CHECK_SETTLES`], each kept where it goes and ends nearer), as a frame's steps
        // settle by the pointer: a solve from the start can stop short with an arc's sweep held
        // back, and the shape it stopped at reads as the turn avoided. A lever with an arc hung
        // on it: the check stopped 0.18 short on the dragged point's circle, the arc's sweep at
        // 115° where the frame had swept it, forced, to 120°.)
        let miss = |ed: &Self| {
            here.asked
                .iter()
                .map(|(&id, &at)| ed.doc.point(id).map_or(f64::INFINITY, |p| p.distance(at)))
                .fold(0.0, f64::max)
        };
        if went && !ablation::off(Switch::FlungCheckSettles) {
            for _ in 0..CHECK_SETTLES {
                if near {
                    break;
                }
                let stopped = self.geometry_of(frame.scope);
                let short = miss(self);
                let mut there = stopped.clone();
                there.radii = part.start.radii.clone();
                there.lengths = part.start.lengths.clone();
                there.lines = part.start.lines.clone();
                there.asked = here.asked.clone();
                let pushed = frame.pushed.clone();
                if self.drag_frame_today(frame, DVec2::ZERO, &there) && miss(self) < short {
                    near = near_now(self);
                } else {
                    self.restore_geometry(&stopped);
                    frame.pushed = pushed;
                    break;
                }
            }
        }
        let met = went
            && drift_solver::meets_within(
                &self.doc,
                frame.scope,
                frame.relations,
                frame.lowering.as_deref(),
                Some(frame.touching),
            );
        // (How far it missed the places, beyond what a solve that lands leaves.)
        let bar = frame.bar;
        let miss = here
            .asked
            .iter()
            .map(|(&id, &at)| {
                self.doc.point(id).map_or(f64::INFINITY, |p| {
                    (p.distance(at) - drift_solver::landed_within(bar, at)).max(0.0)
                })
            })
            .fold(0.0, f64::max);
        Check {
            went,
            met,
            near,
            miss,
        }
    }

    /// Whether the check solve (the part as it is now) forced each size and point `flung`
    /// lists, which the frame (`ended`) changed from `from`: changed it at least [`AVOIDED`]
    /// as far as the frame did, the same way (a point along the frame's throw, a size the same
    /// sign), counting the share `miss / reach` of the frame's change as made too, where the
    /// check missed the frame's places by `miss` and the frame moved the dragged points by
    /// `reach`. So a check that misses by a hair is judged as one that lands (no edge at
    /// [`FORCED_NEAR`]), and one that misses by half the dragged points' move shows nothing
    /// avoided. A lever of 1:300 with a line hung from its far end: the frame
    /// stretched that line a hair past the bar, the check a hair short of it, the same way;
    /// forced (`held_shapes::a_lever_carrying_a_line_goes_frame_after_frame`). A frame that
    /// threw a point 3000 times the offset is not forced by a check that moved it 50 times,
    /// nor by one that threw it as far another way.
    fn forced_by_check(
        &self,
        flung: &Flung,
        from: &Geometry,
        ended: &Geometry,
        miss: f64,
        reach: f64,
    ) -> bool {
        let was: HashMap<EntityId, DVec2> = from.points.iter().copied().collect();
        let then: HashMap<EntityId, DVec2> = ended.points.iter().copied().collect();
        let missed = if reach > 0.0 {
            miss / reach
        } else if miss > 0.0 {
            f64::INFINITY
        } else {
            0.0
        };
        let forced = |frame: f64, check: f64| check + missed * frame >= AVOIDED * frame;
        let points = flung.points.iter().all(|&id| {
            let (Some(&p0), Some(&pf), Ok(pc)) = (was.get(&id), then.get(&id), self.doc.point(id))
            else {
                return false;
            };
            let thrown = pf - p0;
            let along = if thrown.length() > 0.0 {
                (pc - p0).dot(thrown) / thrown.length()
            } else {
                0.0
            };
            forced(thrown.length(), along)
        });
        let now = |id: EntityId| self.doc.point(id).ok();
        let sizes = flung.sizes.iter().all(|&id| {
            let (Some(s0), Some(sf), Some(sc)) = (
                self.size_in(id, &|p| was.get(&p).copied(), Some(&from.circles)),
                self.size_in(id, &|p| then.get(&p).copied(), Some(&ended.circles)),
                self.size_in(id, &now, None),
            ) else {
                return false;
            };
            let change = sf - s0;
            forced(change.abs(), (sc - s0) * change.signum())
        });
        points && sizes
    }

    /// A curve's size (a line's length, an arc's or circle's radius) with its points where `at`
    /// puts them, a circle's radius as `circles` has it (or as the drawing does, with none).
    fn size_in(
        &self,
        id: EntityId,
        at: &dyn Fn(EntityId) -> Option<DVec2>,
        circles: Option<&[(EntityId, f64)]>,
    ) -> Option<f64> {
        match self.doc.get(id).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => Some(at(a)?.distance(at(b)?)),
            Some(EntityKind::Arc { center, start, .. }) => Some(at(center)?.distance(at(start)?)),
            Some(EntityKind::Circle { radius, .. }) => match circles {
                Some(circles) => circles.iter().find(|&&(c, _)| c == id).map(|&(_, r)| r),
                None => Some(radius),
            },
            _ => None,
        }
    }

    /// Whether a typed move by `offset` has a curve of `part` crushed to nothing now, at
    /// [`COLLAPSED_LINE`] of its size as the drag found it, its size lost more than
    /// [`SHAPE_HOLD`] times the move's length. Not a hundredfold, as a pointer's frame is held
    /// to: a typed move has no pace, and seed 69's line, 15 long, crushed by a move of a tenth
    /// of a unit, is crushed as much by one of three tenths. Nor at any length: a curve a move
    /// of its own size takes to nothing is moved by it.
    fn crushed_from(&self, part: &DragPart, offset: DVec2) -> bool {
        let from = &part.start;
        let was: HashMap<EntityId, DVec2> = from.points.iter().copied().collect();
        let now = |id: EntityId| self.doc.point(id).ok();
        part.scope.iter().any(|&id| {
            match (
                self.size_in(id, &|p| was.get(&p).copied(), Some(&from.circles)),
                self.size_in(id, &now, None),
            ) {
                (Some(was), Some(now)) => {
                    was > 0.0
                        && now <= COLLAPSED_LINE * was
                        && was - now > SHAPE_HOLD * offset.length()
                }
                _ => false,
            }
        })
    }

    /// [`flings_unforced`](Self::flings_unforced)'s check solve, from the drag's start
    /// (`here`, `part`'s start with its dragged points asked to be where the frame left them),
    /// the way a frame that long goes ([`drag_from_start`](Self::drag_from_start), since #489):
    /// where the dragged points' places are no further from where they began than a step, in one
    /// solve; further, in steps along the straight line from their start to those places, each
    /// from where the last left the part, and in one solve where the steps don't go. Either way
    /// it depends only on the drag's start and the places, not on the frames before. A long
    /// drag sweeps an arc round step by step, far from how it began, and its check sweeps it
    /// the same way (`a_settle_that_grows_a_held_arc_is_undone_and_the_frame_goes`, and slow
    /// drags of curves in the smooth census): one solve from the start to places that far
    /// stops short of them with the arc as it began, which would read as the turn avoided.
    fn solve_from_to(
        &mut self,
        frame: &mut DragFrame<'_>,
        part: &DragPart,
        here: &Geometry,
    ) -> bool {
        let size = part_size(&part.start);
        let began: HashMap<EntityId, DVec2> = here.points.iter().copied().collect();
        let whole = here
            .asked
            .iter()
            .map(|(id, &to)| began.get(id).map_or(0.0, |&p| p.distance(to)))
            .fold(0.0, f64::max);
        let step = (size / 4.0).max(whole / 16.0);
        if step <= 0.0 || whole <= step {
            return self.check_towards(frame, here, here, &began, (0.0, 1.0), 0);
        }
        if self.check_in_strides(frame, here, here, &began, whole, step) {
            return true;
        }
        self.restore_geometry(here);
        frame.pushed = Pushed::default();
        self.drag_frame_today(frame, DVec2::ZERO, here)
    }

    /// [`solve_from_to`](Self::solve_from_to)'s steps: from `start` towards the
    /// places `here` asks of its dragged points (which `began` where `start` has them, `whole`
    /// at most apart), in steps of about `step`.
    fn check_in_strides(
        &mut self,
        frame: &mut DragFrame<'_>,
        start: &Geometry,
        here: &Geometry,
        began: &HashMap<EntityId, DVec2>,
        whole: f64,
        step: f64,
    ) -> bool {
        self.restore_geometry(start);
        frame.pushed = Pushed::default();
        let steps = (whole / step).ceil();
        for k in 1..=steps as u32 {
            let span = (f64::from(k - 1) / steps, f64::from(k) / steps);
            if !self.check_towards(frame, start, here, began, span, 0) {
                return false;
            }
        }
        true
    }

    /// One step of [`solve_from_to`](Self::solve_from_to)'s check, as
    /// [`drag_towards`](Self::drag_towards) takes a frame's step: from where the geometry is
    /// (the dragged points asked at `span.0` of the way from where they `began` to where `here`
    /// asks them) to `span.1` of it, in one solve, and in halves where that fails (up to 4
    /// deep). A frame no longer than a step that one solve can't make goes in halves, and its
    /// check, made in one solve only, didn't go and refused the frame as a fling: a lever with
    /// an arc hung on it was stopped at a third of its frames, its swing forced
    /// (`a_lever_with_an_arc_hung_on_it_still_swings`).
    fn check_towards(
        &mut self,
        frame: &mut DragFrame<'_>,
        start: &Geometry,
        here: &Geometry,
        began: &HashMap<EntityId, DVec2>,
        span: (f64, f64),
        depth: u32,
    ) -> bool {
        if frame.solves_left == 0 {
            return false;
        }
        let mut there = self.geometry_of(frame.scope);
        there.radii = start.radii.clone();
        there.lengths = start.lengths.clone();
        there.lines = start.lines.clone();
        there.asked = here
            .asked
            .iter()
            .map(|(&id, &to)| {
                let from = began.get(&id).copied().unwrap_or(to);
                (id, from + (to - from) * span.1)
            })
            .collect();
        let pushed = frame.pushed.clone();
        let before = std::mem::take(&mut frame.kept_wandered);
        let went = self.drag_frame_today(frame, DVec2::ZERO, &there);
        let wandered = frame.kept_wandered;
        let half = (span.0 + span.1) / 2.0;
        if !went {
            frame.kept_wandered = before;
            if depth >= 4 || ablation::off(Switch::HalveFailedSteps) {
                return false;
            }
            self.restore_geometry(&there);
            frame.pushed = pushed;
            return self.check_towards(frame, start, here, began, (span.0, half), depth + 1)
                && self.check_towards(frame, start, here, began, (half, span.1), depth + 1);
        }
        // (A step whose solve wandered is taken again in halves, kept where each wandered less,
        // as `drag_towards` does.)
        if wandered >= WANDERED
            && depth < 4
            && frame.unfinished_left > 0
            && !ablation::off(Switch::HalveWanderingSteps)
        {
            let ended = self.geometry_of(frame.scope);
            let pushed_whole = std::mem::replace(&mut frame.pushed, pushed);
            self.restore_geometry(&there);
            frame.kept_wandered = 0;
            let mut halves = None;
            if self.check_towards(frame, start, here, began, (span.0, half), depth + 1) {
                let first = std::mem::take(&mut frame.kept_wandered);
                if first < wandered
                    && self.check_towards(frame, start, here, began, (half, span.1), depth + 1)
                {
                    halves = Some(first.max(frame.kept_wandered));
                }
            }
            if let Some(most) = halves.filter(|&most| most < wandered) {
                frame.kept_wandered = most.max(before);
                return true;
            }
            self.restore_geometry(&ended);
            self.index
                .update_moved(&self.doc, frame.scope.iter().copied());
            frame.pushed = pushed_whole;
        }
        frame.kept_wandered = wandered.max(before);
        true
    }

    /// What `part`, moved by `offset` from where the drag found it, flung, as
    /// [`flings_unforced`](Self::flings_unforced) asks it: each judged against the drag's start
    /// and the frame's whole offset, so it doesn't depend on the sketch's size or on how the
    /// frame's steps fell.
    /// - Sizes (`flung-shape-stop`): a line whose length, or an arc or circle whose radius,
    ///   changed by more than [`LINE_HOLD`] times the offset (any curve of the part, held or
    ///   not, a line with a dragged end too, longer or shorter), and whether one was crushed
    ///   so, to [`COLLAPSED_LINE`] of its size.
    /// - Points (`flung-point-stop`): a point of the part the drag doesn't drag (what it
    ///   carries, and what it doesn't move) that went more than [`LINE_HOLD`] times the offset,
    ///   plus the length bar `bar` at its place (a drag of almost nothing still rounds). The
    ///   dragged points themselves aren't judged: they go towards the pointer.
    /// - Turns (`flung-turn-stop`): an arc turned inside out or collapsed, a circle crushed, a
    ///   tangency or a signed distance gone to its other side, against the part's way round as
    ///   the drag found it ([`DragPart::orientation`]), in a frame no longer than a step (a
    ///   quarter of the part's size), which goes as one solve.
    fn flung(&self, part: &DragPart, offset: DVec2, bar: f64) -> Flung {
        let mut out = self.flung_from(part, &part.start, LINE_HOLD * offset.length(), bar);
        let was: HashMap<EntityId, DVec2> = part.start.points.iter().copied().collect();
        self.flung_turns(part, offset, &was, &mut out);
        out.sizes.sort_unstable();
        out.points.sort_unstable();
        out.turned.sort_unstable();
        out
    }

    /// [`flung`](Self::flung)'s sizes and points, against `from` (the drag's start, or the
    /// last shape that went), each beyond `most`.
    fn flung_from(&self, part: &DragPart, from: &Geometry, most: f64, bar: f64) -> Flung {
        self.flung_beyond(part, from, None, None, most, bar)
    }

    /// [`flung_from`](Self::flung_from), each size and point beyond `most` plus what it
    /// changed from `refused` (a refused frame's shape) where that is given and has it, and,
    /// with `home` (the drag's start), only one it took farther from where `home` has it than
    /// `from` had it.
    fn flung_beyond(
        &self,
        part: &DragPart,
        from: &Geometry,
        refused: Option<&Geometry>,
        home: Option<&Geometry>,
        most: f64,
        bar: f64,
    ) -> Flung {
        let mut out = Flung::default();
        let was: HashMap<EntityId, DVec2> = from.points.iter().copied().collect();
        let then: HashMap<EntityId, DVec2> = refused
            .map(|r| r.points.iter().copied().collect())
            .unwrap_or_default();
        let now = |id: EntityId| self.doc.point(id).ok();
        // (What it changed since the refused frame: an item absent from it is allowed nothing.)
        let size_since = |id: EntityId, size: f64| {
            refused
                .and_then(|r| self.size_in(id, &|p| then.get(&p).copied(), Some(&r.circles)))
                .map_or(0.0, |then| (size - then).abs())
        };
        let point_since = |id: EntityId| {
            then.get(&id)
                .and_then(|&t| now(id).map(|n| n.distance(t)))
                .unwrap_or(0.0)
        };
        let began: HashMap<EntityId, DVec2> = home
            .map(|h| h.points.iter().copied().collect())
            .unwrap_or_default();
        // (Taken no farther from where the drag found it than `from` had it: on its way back.)
        let point_back = |id: EntityId, was: DVec2| {
            began
                .get(&id)
                .is_some_and(|&b| now(id).is_some_and(|n| n.distance(b) <= was.distance(b)))
        };
        let size_back = |id: EntityId, was: f64, now: f64| {
            home.and_then(|h| self.size_in(id, &|p| began.get(&p).copied(), Some(&h.circles)))
                .is_some_and(|b| (now - b).abs() <= (was - b).abs())
        };
        if !ablation::off(Switch::FlungShapeStop) {
            let size = |a: EntityId, b: EntityId| -> Option<(f64, f64)> {
                let (wa, wb) = (was.get(&a)?, was.get(&b)?);
                let (na, nb) = (self.doc.point(a).ok()?, self.doc.point(b).ok()?);
                Some((wa.distance(*wb), na.distance(nb)))
            };
            for &id in part.scope.iter() {
                let sizes = match self.doc.get(id).map(|e| e.kind) {
                    Some(EntityKind::Line { a, b }) => size(a, b),
                    Some(EntityKind::Arc { center, start, .. }) => size(center, start),
                    Some(EntityKind::Circle { radius, .. }) => from
                        .circles
                        .iter()
                        .find(|&&(c, _)| c == id)
                        .map(|&(_, was)| (was, radius)),
                    _ => None,
                };
                if let Some((was, now)) = sizes.filter(|&(was, now)| {
                    (now - was).abs() > most + size_since(id, now) && !size_back(id, was, now)
                }) {
                    out.crushed |= now <= COLLAPSED_LINE * was;
                    out.sizes.push(id);
                }
            }
        }
        if !ablation::off(Switch::FlungPointStop) {
            for &(id, _) in &part.start.points {
                let Some(&p) = was.get(&id) else {
                    continue;
                };
                if part.dragged_set.contains(&Param::X(id))
                    || part.dragged_set.contains(&Param::Y(id))
                {
                    continue;
                }
                let thrown = self.doc.point(id).is_ok_and(|now| {
                    now.distance(p) > most + point_since(id) + drift_solver::landed_within(bar, p)
                }) && !point_back(id, p);
                if thrown {
                    out.points.push(id);
                }
            }
        }
        out.sizes.sort_unstable();
        out.points.sort_unstable();
        out
    }

    /// [`flung`](Self::flung)'s turns.
    fn flung_turns(
        &self,
        part: &DragPart,
        offset: DVec2,
        was: &HashMap<EntityId, DVec2>,
        out: &mut Flung,
    ) {
        // (Turns only in a frame no longer than a step, which goes as one solve from the start:
        // what the way round tells is a turn in one solve, an arc's sweep jumping. A longer
        // frame goes in steps, each judged for turns as it is taken, and its arcs' sweeps may
        // go far from how they began, little by little: slow drags of curves in the smooth
        // census, an arc swept past a quarter turn over 7 mm of drag, no frame jumping.)
        if !ablation::off(Switch::FlungTurnStop) && offset.length() <= part_size(&part.start) / 4.0
        {
            // (An arc there for its sweep alone, which turned past a quarter turn no faster
            // than [`SHAPE_HOLD`] times the pointer (its radius times the sweep's change, the
            // way round its circle that went), is how far the drag turned it, not a jump: the
            // pace a frame that doesn't land may change a held radius at, an arc's sweep being
            // its shape as its radius is. Smooth census case 2244: an arc on a fixed centre with
            // a dragged start swept 92° over 6 mm on a radius of 8, 2.1 times the pointer;
            // #362's seeds 188 and 400 swept 113° and 154° at 82 and 167 times it.)
            let then = |id: EntityId| was.get(&id).copied();
            let now = |id: EntityId| self.doc.point(id).ok();
            for id in part.orientation.turned_curves(&self.doc) {
                let (Some((before, radius)), Some((after, left))) = (
                    arc_sweep(&self.doc, id, &then),
                    arc_sweep(&self.doc, id, &now),
                ) else {
                    out.turned.push(id);
                    continue;
                };
                let swept = (after - before).abs();
                if left <= COLLAPSED_LINE * radius
                    || swept <= std::f64::consts::FRAC_PI_2
                    || radius * swept > SHAPE_HOLD * offset.length()
                {
                    out.turned.push(id);
                    out.swept.push((id, after, radius));
                }
            }
        }
    }

    /// Whether this frame turned a shape of `part` the drag doesn't move round against the last
    /// frame that went (`last`, the geometry as the frame found it), the pointer having moved by
    /// `pace` since; right after a refused frame, `stopped` is the pointer's move a nearly shut
    /// line is judged by (#526). Such a frame [`drag`](Self::drag) refuses: the drag stops at the
    /// last shape that went (the binding rule, as where a radius can't follow).
    ///
    /// - A held line pointing the other way: turned where the vector between its ends changed by
    ///   more than [`TURNED_PACE`] times `pace`. (Slower, it was squeezed through no length at
    ///   the pointer's pace, the shape going inside out.) Not where either of its lengths has no
    ///   way round left ([`NO_WAY_ROUND`], or [`SQUEEZED_SHUT`] of its length as the drag
    ///   began): a pace, not a share of its length, tells a squeeze from a flip.
    /// - A held arc whose sweep changed by more than a quarter turn: turned where the pointer
    ///   moved less than its radius (a longer move may reshape it any way, and a free move of
    ///   curves must go, `free_moves_go`). An arc whose end slides past its start goes from a
    ///   sliver to a near-full circle, and is turned too.
    /// - Right after a refused frame (`stopped`), either at any pace: the 90° bar has no pace
    ///   then, whatever refused the frame (a turn, a radius that can't follow, a solve that
    ///   didn't finish). The frame is not one pointer's move from the last shape that went, so
    ///   its pace can't tell a line squeezed through no length from one turned round, and
    ///   either would jump the shape shown. But a line nearly shut before or after the frame
    ///   ([`NEARLY_SHUT`] of its length, at most [`NEARLY_SHUT_MM`]) is still judged by pace,
    ///   and which rule made the stop decides which (the owner's decision on #526). Where this
    ///   rule refused a frame since the last frame that went, by one frame's move, from the
    ///   offset the refused frame asked for: a turn this rule stopped can't come through later
    ///   just because the pointer has gone far enough. Where another rule made the stop (a
    ///   solve at the point of no length, say), by the pointer's move since the last frame that
    ///   went, the span the line's change is measured over: a line squeezed slowly through no
    ///   length goes on through, however finely the pointer's frames come. So a line pushed
    ///   through no length can be pulled back through. This is what makes the stop hold: past a fold every
    ///   frame is measured against the last shape that went, and refused, until one lands the
    ///   line (or the arc) its way round again, however far the pointer goes.
    /// - Never a frame that puts the whole part back where the drag found it
    ///   ([`at_its_start`](Self::at_its_start)), lines and arcs alike: the drag comes home when
    ///   the pointer does, if need be in one frame, rather than hold a shape the wrong way round.
    ///   Only the true starting shape: a line merely pointing its starting way again, the rest
    ///   of the part elsewhere, is judged as any other.
    ///
    /// Not where the whole part moved as one, turned and shifted from where the last frame left
    /// it ([`moved_rigidly`](Self::moved_rigidly)), stopped or not: nothing in it turned against
    /// the rest, as where a part pinned at a corner is swung by a point near the pin, its far
    /// side going many times the pointer's way.
    ///
    /// The relations on such a line (level, plumb, a length set by a dimension or an Equal) hold
    /// just as well with it mirrored through one of its ends, and each frame is solved from the
    /// drag's start: two frames a pointer's move apart can land either side of that fold, every
    /// relation met in both. Only the frames side by side show it. (Taking a step that turns
    /// such a line in halves was tried: it stopped 68 fewer of the corpus's frames, and doubled
    /// the solves of a 48-bar chain folded round.)
    ///
    /// Not judged for a move to a typed place ([`drag_to`](Self::drag_to): the inspector, a
    /// nudge, a dimension's value, a modal move's typed offset, the AI link), which names a
    /// place, not a way there. A modal move whose live frames this rule (or any) stopped keeps
    /// its preview on the confirm ([`drag_stopped_in_move`](Self::drag_stopped_in_move)), so a
    /// held line the live move stopped short of turning isn't landed turned round by moving
    /// again from the start; one that was never stopped moves again from the start as one
    /// pointer frame of the whole move, then, refused, in sixteenths.
    fn turns_held_shape(
        &self,
        part: &DragPart,
        last: &Geometry,
        pace: f64,
        stopped: Option<f64>,
    ) -> bool {
        if self.drag_to_a_place || ablation::off(Switch::TurnedFromLastFrame) {
            return false;
        }
        let was = |id: EntityId| {
            last.points
                .binary_search_by_key(&id, |&(p, _)| p)
                .ok()
                .map(|i| last.points[i].1)
        };
        let mut turned = false;
        for &(id, a0, b0) in &part.held_lines {
            let Some(EntityKind::Line { a, b }) = self.doc.get(id).map(|e| e.kind) else {
                continue;
            };
            let (Ok(pa), Ok(pb), Some(la), Some(lb)) =
                (self.doc.point(a), self.doc.point(b), was(a), was(b))
            else {
                continue;
            };
            let (before, now) = (lb - la, pb - pa);
            let began = a0.distance(b0);
            // (No way round left: see `SQUEEZED_SHUT`.)
            let shut = NO_WAY_ROUND.max(SQUEEZED_SHUT * began);
            let least = before.length().min(now.length());
            // (Nearly shut before or after the frame: judged by pace even after a stop, against
            // `stopped`, the pointer's move `drag` picks by which rule made the stop.)
            let nearly = least < (NEARLY_SHUT * began).min(NEARLY_SHUT_MM);
            let fast = |pace: f64| before.distance(now) > TURNED_PACE * pace;
            let round = match stopped {
                Some(step) if nearly => fast(step),
                Some(_) => true,
                None => fast(pace),
            };
            if before.dot(now) < 0.0 && least > shut && round {
                turned = true;
            }
        }
        // (An arc's counter-clockwise sweep from its start to its end, in (0, 2π].)
        let sweep = |c: DVec2, s: DVec2, e: DVec2| {
            let (s, e) = (s - c, e - c);
            let turn = s.perp_dot(e).atan2(s.dot(e));
            if turn <= 0.0 {
                turn + std::f64::consts::TAU
            } else {
                turn
            }
        };
        for &(id, _) in &part.held_radii {
            let Some(EntityKind::Arc { center, start, end }) = self.doc.get(id).map(|e| e.kind)
            else {
                continue;
            };
            let (Ok(c), Ok(s), Ok(e)) = (
                self.doc.point(center),
                self.doc.point(start),
                self.doc.point(end),
            ) else {
                continue;
            };
            let (Some(c0), Some(s0), Some(e0)) = (was(center), was(start), was(end)) else {
                continue;
            };
            if (stopped.is_some() || pace < c0.distance(s0))
                && (sweep(c, s, e) - sweep(c0, s0, e0)).abs() > std::f64::consts::FRAC_PI_2
            {
                turned = true;
            }
        }
        turned && !self.moved_rigidly(part, &was) && !self.at_its_start(part)
    }

    /// Whether this frame put every point of `part` back where the drag found it, within
    /// [`RIGID`] of the part's size: the drag came home (the frame at no offset solves from the
    /// start and lands there), and goes, whatever it turned round against the last frame.
    fn at_its_start(&self, part: &DragPart) -> bool {
        let points = &part.start.points;
        if points.is_empty() {
            return false;
        }
        let middle = points.iter().map(|&(_, p)| p).sum::<DVec2>() / points.len() as f64;
        let size = points
            .iter()
            .map(|&(_, p)| p.distance(middle))
            .fold(0.0, f64::max)
            .max(NO_WAY_ROUND);
        points.iter().all(|&(id, p)| {
            self.doc
                .point(id)
                .is_ok_and(|q| q.distance(p) <= RIGID * size)
        })
    }

    /// Whether this frame moved every point of `part` as one, turned (not mirrored) and shifted
    /// from where the last frame left it (`was`), within [`RIGID`] of the part's size. Not for a
    /// part whose points all lie along one line: mirrored through that line it is as it was,
    /// and mirrored across it, half turned.
    fn moved_rigidly(&self, part: &DragPart, was: &dyn Fn(EntityId) -> Option<DVec2>) -> bool {
        let pairs: Vec<(DVec2, DVec2)> = part
            .start
            .points
            .iter()
            .filter_map(|&(id, _)| Some((was(id)?, self.doc.point(id).ok()?)))
            .collect();
        if pairs.len() < 3 {
            return false;
        }
        let n = pairs.len() as f64;
        let c0 = pairs.iter().map(|p| p.0).sum::<DVec2>() / n;
        let c1 = pairs.iter().map(|p| p.1).sum::<DVec2>() / n;
        let (far, size) = pairs
            .iter()
            .map(|&(a, _)| (a - c0, (a - c0).length()))
            .fold((DVec2::ZERO, 0.0), |m, d| if d.1 > m.1 { d } else { m });
        if size.is_nan() || size <= 0.0 {
            return false;
        }
        let across = far / size;
        if pairs
            .iter()
            .all(|&(a, _)| (a - c0).perp_dot(across).abs() <= RIGID * size)
        {
            return false;
        }
        let (cross, dot) = pairs.iter().fold((0.0, 0.0), |(x, d), &(a, b)| {
            let (a, b) = (a - c0, b - c1);
            (x + a.perp_dot(b), d + a.dot(b))
        });
        let turn = DVec2::from_angle(cross.atan2(dot));
        pairs
            .iter()
            .all(|&(a, b)| (turn.rotate(a - c0) + c1).distance(b) <= RIGID * size)
    }

    /// The parts of `parts` that go exactly where they are moved, as one move.
    fn whole_move(&self, parts: &[DragPart]) -> WholeMove {
        let mut whole = WholeMove::default();
        for part in parts.iter().filter(|p| p.moves_whole) {
            let moved = self.doc.defining_points(part.ids.iter().copied());
            for &(id, p) in &part.start.points {
                if moved.contains(&id) {
                    whole.points.push((id, p));
                } else {
                    whole.kept.push((id, p));
                }
            }
            whole.circles.extend_from_slice(&part.start.circles);
            for &id in part.scope.iter() {
                if let Some(
                    e @ drift_core::Entity {
                        kind:
                            EntityKind::Arc { .. }
                            | EntityKind::Ellipse { .. }
                            | EntityKind::EllipseArc { .. },
                        ..
                    },
                ) = self.doc.get(id)
                {
                    whole.rounds.extend(e.kind.points());
                }
            }
            whole.moved.extend(moved);
            whole.scope.extend(part.scope.iter().copied());
        }
        whole
    }

    /// Whether moving `ids` (dragging `dragged` of their points) would stretch a line
    /// hanging from them that the drag keeps at its length (see [`Self::drag_start`]): a
    /// solve carries it along instead. (A line with a dragged end is reshaped by it, solve
    /// or not.)
    fn stretches_hanging_line(
        &self,
        ids: &[EntityId],
        dragged: &HashSet<Param>,
        before: &Geometry,
    ) -> bool {
        let moved = self.doc.defining_points(ids.iter().copied());
        let carried = |p: EntityId| {
            moved.contains(&p) && !Param::point(p).iter().all(|q| dragged.contains(q))
        };
        before.lengths.keys().any(|&line| {
            matches!(self.doc.get(line).map(|e| e.kind),
                Some(EntityKind::Line { a, b })
                    if moved.contains(&a) != moved.contains(&b) && (carried(a) || carried(b)))
        })
    }

    /// The walls' joins as a drag of `ids` finds them, the ends it moves itself left live.
    fn drag_joins(&self, ids: &[EntityId]) -> Option<Rc<drift_geom::walls::Joins>> {
        if !self.doc.has_walls() {
            return None;
        }
        let (inputs, _) = drift_geom::walls::regen::wall_inputs(&self.doc);
        let mut joins =
            drift_geom::walls::infer_joins(&inputs, drift_geom::walls::regen::snap(&self.doc));
        joins.live = self
            .doc
            .defining_points(ids.iter().copied())
            .into_iter()
            .collect();
        Some(Rc::new(joins))
    }

    /// The joins the drag in progress keeps (see `drift_geom::walls::Joins`).
    #[cfg(test)]
    pub(crate) fn drag_kept_joins(&self) -> Option<Rc<drift_geom::walls::Joins>> {
        self.drag_session.as_ref().and_then(|s| s.joins.clone())
    }

    /// Whether the drag in progress pushes curves along that couldn't give way any further
    /// (an arc squeezed as small as it goes, a line that would turn round): they move though
    /// nothing relates them to what is dragged.
    pub fn drag_pushed(&self) -> bool {
        self.drag_session.as_ref().is_some_and(|s| s.pushed)
    }

    /// Move the geometry, as the drag found it (`start`), by `offset`. A move longer than a
    /// step (a quarter of the part's size; at most 16 of them, so a small part dragged a long
    /// way needn't crawl) goes in steps along the line from the drag's start, each from where
    /// the last one ended: round the shape as the pointer would have taken it, not across a
    /// fold to whichever other solution one big solve happens to land on (#103).
    ///
    /// Always in steps, never in one solve first (#362). The steps depend on the offset and the
    /// shape alone, so where the drag is still depends only on how far it has gone, and it
    /// moves on smoothly as the pointer does: a frame a little further on takes the same steps
    /// and one a little longer. One solve first, with the steps only where it failed or
    /// wandered, made neighbouring frames take different ways to different shapes: a line
    /// hanging from a moved arc ran away at fifty times the pointer's pace over a few frames
    /// and snapped back on the next.
    ///
    /// Where the steps can't be made, the move is tried in one solve from the start, and kept
    /// if that lands without wandering (`SolveReport::wandered`): a step may end on a place
    /// the move itself only passes (a point dragged through its circle's centre, where the
    /// circle has no size), and the frames that go are then the ones that went before.
    ///
    /// A move of no more than a step goes in one solve (in halves where that fails), and free
    /// geometry, which a solve doesn't touch, in one move. A move to a typed place
    /// ([`drag_to`](Self::drag_to)) goes in one solve first, as every move did.
    fn drag_from_start(
        &mut self,
        frame: &mut DragFrame<'_>,
        offset: DVec2,
        part: &DragPart,
    ) -> bool {
        let start = &part.start;
        // (Its size as the farthest point from its middle: the same however it's turned.)
        let size = part_size(start);
        let whole = offset.length();
        let step = (size / 4.0).max(whole / 16.0);
        let solves =
            frame.needs_solve || self.stretches_hanging_line(frame.ids, frame.dragged_set, start);
        if self.drag_to_a_place || ablation::off(Switch::Strides) {
            // (To a typed place: in one solve first, see `drag_to`.)
            let ok = self.drag_frame(frame, offset, start);
            if ok && frame.wandered < WANDERED {
                return true;
            }
            if step <= 0.0 || (ok && whole <= step) {
                return ok;
            }
            self.restore_geometry(start);
            frame.pushed = Pushed::default();
            return self.drag_in_strides(frame, offset, start, step);
        }
        if !solves || step <= 0.0 || whole <= step {
            if self.drag_frame(frame, offset, start) {
                return true;
            }
            if !solves || step <= 0.0 {
                return false;
            }
            // (Couldn't go in one: in halves it may, going round what one solve can't. Through
            // `drag_towards` for the whole move first, which runs the solve that has just failed
            // once more: wasted, but the work it spends is part of what refuses a drag whose
            // solves don't finish. Skipped, 6 of the 2,000 seeded #278 drags that stop went.)
            self.restore_geometry(start);
            frame.pushed = Pushed::default();
            return self.drag_towards(frame, DVec2::ZERO, offset, start, 0);
        }
        if self.drag_in_strides(frame, offset, start, step) {
            if !ablation::off(Switch::SettleByThePointer) {
                self.settle_by_the_pointer(frame, offset, part);
            }
            return true;
        }
        self.restore_geometry(start);
        if ablation::off(Switch::OneSolveFallback) {
            return false;
        }
        frame.pushed = Pushed::default();
        frame.wandered = 0;
        // (With the work for solves that don't finish that one solve first had: spent by the
        // steps that failed, the one solve was refused where it first didn't finish, not taken
        // in halves, and a frame that went before was refused.)
        frame.unfinished_left = unfinished_work();
        self.drag_frame(frame, offset, start) && frame.wandered < WANDERED
    }

    /// After a move's steps: where they left a dragged point off the place it was asked to be
    /// (`start` moved by `offset`), one more solve with the dragged put there, from the shape
    /// the steps reached. Kept if it goes; otherwise the frame is as the steps left it (3 in
    /// 100 of these solves over the slow-drag census; refusing those frames instead stopped 17
    /// more drags of 3,535 and smoothed nothing).
    ///
    /// Each step is aimed from where the last one left the dragged points, which keeps a step
    /// small: so a point the relations hold back (a lever's end on its circle, a point on a
    /// fixed line) is carried on by each step's whole length, and runs ahead of the pointer
    /// (a 10 mm lever dragged 20 mm up ended at 73°, 10° past the nearest place to the pointer).
    /// Aimed at the pointer, as one solve from the drag's start is, it comes to rest as near
    /// the pointer as the relations allow (row 1 of `docs/solver-audit-references.md` 3.1),
    /// where a typed move ([`drag_to`](Self::drag_to)) puts it too.
    ///
    /// It never makes a frame the steps made be refused: a settled shape that
    /// [`breaks_held_shape`](Self::breaks_held_shape) is undone here, before the frame is
    /// judged, and the steps' shape judged in its place.
    fn settle_by_the_pointer(&mut self, frame: &mut DragFrame<'_>, offset: DVec2, part: &DragPart) {
        if frame.solves_left == 0 {
            return;
        }
        let start = &part.start;
        let mut here = self.geometry_of(frame.scope);
        here.radii = start.radii.clone();
        here.lengths = start.lengths.clone();
        here.lines = start.lines.clone();
        here.asked = start
            .points
            .iter()
            .filter(|&&(id, _)| frame.dragged_set.contains(&Param::X(id)))
            .map(|&(id, p)| (id, p + offset))
            .collect();
        // (Landed, as far as the drag can move its points: a coordinate that is fixed never
        // reaches its target, and a solve aimed at the pointer brings it no nearer. Four in
        // ten of the settles over the slow-drag census were for a fixed dragged point alone.)
        let landed = if part.needs_solve {
            self.landed_where_free(part, offset, frame.bar)
        } else {
            self.landed(frame, DVec2::ZERO, &here)
        };
        if landed {
            return;
        }
        let pushed = frame.pushed.clone();
        let (wandered, kept_wandered, bar) = (frame.wandered, frame.kept_wandered, frame.bar);
        here.asked.clear();
        let ended = here.clone();
        here.asked = start
            .points
            .iter()
            .filter(|&&(id, _)| frame.dragged_set.contains(&Param::X(id)))
            .map(|&(id, p)| (id, p + offset))
            .collect();
        // (And only where it leaves every relation of the part met, as a solve holds them:
        // a solve from points put this far off can report itself finished with a midpoint
        // off its line's middle, census case 7930. The steps' own result was met.)
        let settled = self.drag_frame_today(frame, DVec2::ZERO, &here)
            && (ablation::off(Switch::SettleMeetsRelations)
                || drift_solver::meets_within(
                    &self.doc,
                    frame.scope,
                    frame.relations,
                    frame.lowering.as_deref(),
                    Some(frame.touching),
                ));
        // (Nor where it moves anything the drag doesn't drag more than a hundred times as far
        // as it moved the dragged, `LINE_HOLD`: it is there to slide the dragged along what
        // holds them, and a solve that puts them on their targets by flinging something else
        // has done another thing. The pin of #278 at ten times its size: the dragged moved
        // 0.6 mm onto their targets and the pin's free point 139 mm along its line; a frame that
        // then counted as landed, where the steps alone are refused for the line's pace.)
        let settled = settled && {
            let (mut dragged, mut other) = (0.0f64, 0.0f64);
            for &(id, was) in &ended.points {
                let moved = self.doc.point(id).map_or(0.0, |now| now.distance(was));
                if frame.dragged_set.contains(&Param::X(id)) {
                    dragged = dragged.max(moved);
                } else {
                    other = other.max(moved);
                }
            }
            ablation::off(Switch::SettleFlingsNothing) || other <= LINE_HOLD * dragged
        };
        // (Nor where it breaks a shape the drag holds, which the frame would be refused for:
        // the steps' shape goes in its place. #377's case 5283: the steps left a held arc of
        // 12 at 11.81, the settle grew it to 12.17 to land, and the fifth frame of five was
        // refused; `a_settle_that_grows_a_held_arc_is_undone_and_the_frame_goes`.)
        let settled = settled
            && (ablation::off(Switch::SettleKeepsHeldShapes)
                || (!self.breaks_held_shape(part, offset, frame.bar)
                    && !self.flings_unforced(frame, part, offset, None, false)));
        if !settled {
            self.restore_geometry(&ended);
            self.index
                .update_moved(&self.doc, frame.scope.iter().copied());
            frame.pushed = pushed;
            frame.bar = bar;
        }
        frame.wandered = wandered;
        frame.kept_wandered = kept_wandered;
    }

    /// [`drag_from_start`](Self::drag_from_start)'s steps: from `start` to `offset` in steps
    /// of `step` along the line between, each from where the last one ended.
    fn drag_in_strides(
        &mut self,
        frame: &mut DragFrame<'_>,
        offset: DVec2,
        start: &Geometry,
        step: f64,
    ) -> bool {
        let whole = offset.length();
        let along = offset / whole;
        let mut at = DVec2::ZERO;
        let mut k = 1;
        loop {
            // (The last step ends at the offset itself, not at a rounding of it.)
            let last = step * f64::from(k) >= whole;
            let next = if last {
                offset
            } else {
                along * (step * f64::from(k))
            };
            if !self.drag_towards(frame, at, next, start, 0) {
                return false;
            }
            if last {
                return true;
            }
            at = next;
            k += 1;
        }
    }

    /// One step of [`drag_from_start`](Self::drag_from_start), from `at` to `to` (offsets
    /// from the start), in halves where a solve can't make it whole (up to 4 deep).
    ///
    /// A step whose solve wandered (`SolveReport::wandered`: it went round a fold between
    /// solutions) is taken again in halves too, which head for the nearer one: the steps after
    /// it would otherwise go on from across the fold, where a shorter step stays this side
    /// (#362). The halves stand only where each wandered less than the whole step did.
    /// Otherwise the step stands as it was: a solve often mispredicts one step at any length
    /// (a part swung round, its kept shapes pulling), and halving that again and again ran
    /// five times the solves to the same place, the last digits of it lost far from the
    /// origin. Judged on the solves the step keeps (`DragFrame::kept_wandered`), and only
    /// while the frame has work left for solves that go badly ([`UNFINISHED_WORK`]): on a part
    /// too big for that work, or late in a frame that has spent it, a step that wanders
    /// stands, as it did before.
    fn drag_towards(
        &mut self,
        frame: &mut DragFrame<'_>,
        at: DVec2,
        to: DVec2,
        start: &Geometry,
        depth: u32,
    ) -> bool {
        if frame.solves_left == 0 {
            return false;
        }
        let mut here = self.geometry_of(frame.scope);
        here.radii = start.radii.clone();
        here.lengths = start.lengths.clone();
        here.lines = start.lines.clone();
        let pushed = frame.pushed.clone();
        // (How far the solves this step keeps wandered: the frame's most is kept beside it.)
        let before = std::mem::take(&mut frame.kept_wandered);
        // (`drag_frame`, its try at keeping a length left until the step is known to stand,
        // and made once for the whole step (`depth` 0), not for each half it went in: a refused
        // frame on a small part spent 11 of its 35 solves on tries for halves.)
        let went = self.drag_frame_today(frame, to - at, &here);
        let wandered = frame.kept_wandered;
        let half = (at + to) / 2.0;
        if !went {
            frame.kept_wandered = before;
            let halved = depth < 4
                && !ablation::off(Switch::HalveFailedSteps)
                && self.drag_towards(frame, at, half, start, depth + 1)
                && self.drag_towards(frame, half, to, start, depth + 1);
            if halved && depth == 0 {
                self.keep_lengths(frame, to - at, &here, pushed);
            }
            return halved;
        }
        if wandered >= WANDERED
            && depth < 4
            && frame.unfinished_left > 0
            && !ablation::off(Switch::HalveWanderingSteps)
        {
            let ended = self.geometry_of(frame.scope);
            let pushed_whole = std::mem::replace(&mut frame.pushed, pushed.clone());
            self.restore_geometry(&here);
            // (Each half's own wandering: a half that wandered less than this step did is
            // itself taken in halves by the same rule.)
            frame.kept_wandered = 0;
            let mut halves = None;
            if self.drag_towards(frame, at, half, start, depth + 1) {
                let first = std::mem::take(&mut frame.kept_wandered);
                if first < wandered && self.drag_towards(frame, half, to, start, depth + 1) {
                    halves = Some(first.max(frame.kept_wandered));
                }
            }
            if let Some(most) = halves.filter(|&most| most < wandered) {
                frame.kept_wandered = most.max(before);
                if depth == 0 {
                    self.keep_lengths(frame, to - at, &here, pushed);
                }
                return true;
            }
            // (As the whole step left it.)
            self.restore_geometry(&ended);
            self.index
                .update_moved(&self.doc, frame.scope.iter().copied());
            frame.pushed = pushed_whole;
        }
        frame.kept_wandered = wandered.max(before);
        if depth == 0 {
            self.keep_lengths(frame, to - at, &here, pushed);
        }
        true
    }

    /// The geometry as a drag starting now finds it, with what the drag keeps: the arcs'
    /// radii and, for a move of curves, the lengths of the lines hanging from what moves.
    fn drag_start(
        &self,
        scope: &HashSet<EntityId>,
        now: &Geometry,
        curves: bool,
        dragged: &[Param],
    ) -> Geometry {
        let dragged_set: HashSet<Param> = dragged.iter().copied().collect();
        let dragged_point = |p: EntityId| Param::point(p).iter().any(|q| dragged_set.contains(q));
        let mut before = now.clone();
        if !curves {
            return before;
        }
        // (A line too short to see as the drag begins has no way round to keep, and isn't
        // among them: any move, however small, could turn it, and every step would be split
        // for nothing. Imports bring in such slivers.)
        let mut lines: Vec<(EntityId, f64)> = scope
            .iter()
            .filter_map(|&id| match self.doc.get(id).map(|e| e.kind) {
                Some(EntityKind::Line { a, b }) if !dragged_point(a) && !dragged_point(b) => {
                    let length = self.doc.point(a).ok()?.distance(self.doc.point(b).ok()?);
                    Some((id, length))
                }
                _ => None,
            })
            .collect();
        lines.sort_unstable_by_key(|&(id, _)| id);
        // A line hangs from the moved geometry when its other end is free: on no other curve,
        // in no relation. Only such a line is carried along at its length (as it would be in
        // a drawing program); one whose far end holds on to more geometry stretches instead,
        // so a move doesn't shove everything beyond it along (#143).
        let mut uses: std::collections::HashMap<EntityId, usize> = std::collections::HashMap::new();
        for &id in scope {
            if let Some(e) = self.doc.get(id)
                && !e.kind.is_point()
            {
                for p in e.kind.points() {
                    *uses.entry(p).or_default() += 1;
                }
            }
        }
        let related: HashSet<EntityId> = self
            .doc
            .constraints()
            .flat_map(|(_, c)| c.entities().collect::<Vec<_>>())
            .collect();
        let free = |p: EntityId| uses.get(&p) == Some(&1) && !related.contains(&p);
        for &(id, _) in &lines {
            if let Some(EntityKind::Line { a, b }) = self.doc.get(id).map(|e| e.kind)
                && (free(a) || free(b))
                && let (Ok(pa), Ok(pb)) = (self.doc.point(a), self.doc.point(b))
            {
                before.lengths.insert(id, pa.distance(pb));
            }
        }
        lines.retain(|&(_, length)| length > NO_WAY_ROUND);
        before.lines = lines;
        before
    }

    /// One call's worth of [`drag`](Self::drag), keeping what `before` says to. A move of
    /// curves in a part nothing pins that today's steps can't make, or that doesn't land, is
    /// tried once more from `before` with the solver's fold steps (a kept radius or length
    /// stalled at a fold, rows with a double root: #282): the same steps, carries and all,
    /// each solve finishing only where it meets everything. It is kept only if it goes and
    /// lands; otherwise the frame is exactly as today's steps left it.
    ///
    /// Then, where the frame went and landed but left a line hanging from what moves short of
    /// the length it keeps, one more strict try (see [`keep_lengths`](Self::keep_lengths)).
    fn drag_frame(&mut self, frame: &mut DragFrame<'_>, delta: DVec2, before: &Geometry) -> bool {
        let pushed = frame.pushed.clone();
        let ok = self.drag_frame_today(frame, delta, before);
        if ok {
            self.keep_lengths(frame, delta, before, pushed);
        }
        ok
    }

    /// [`drag_frame`](Self::drag_frame) without the try at keeping a length.
    fn drag_frame_today(
        &mut self,
        frame: &mut DragFrame<'_>,
        delta: DVec2,
        before: &Geometry,
    ) -> bool {
        let pushed = frame.pushed.clone();
        let ok = self.drag_frame_steps(frame, delta, before);
        if frame.fold
            || !frame.unpinned
            || self.drag_no_fold
            || ablation::off(Switch::FoldTry)
            || frame.fold_solves_left == 0
            || frame.scope.len() * drift_solver::max_iterations() > frame.fold_unfinished_left
            || (ok && self.landed(frame, delta, before))
        {
            return ok;
        }
        // What today's steps leave, to put back if the try fails. A kept try's geometry is
        // its own solves' alone, so what it pushed is its, from where the frame began. How far
        // the frame's solves wandered stays what today's steps made it either way: the try
        // never changes which way `drag_from_start` goes on (a whole move that wandered is
        // taken again in steps, and one that didn't is kept), so a frame that goes today
        // isn't sent down a stepped path today's steps never took.
        let ended = self.geometry_of(frame.scope);
        let pushed = std::mem::replace(&mut frame.pushed, pushed);
        let wandered = frame.wandered;
        let kept_wandered = frame.kept_wandered;
        self.restore_geometry(before);
        self.drag_folds += 1;
        std::mem::swap(&mut frame.solves_left, &mut frame.fold_solves_left);
        std::mem::swap(&mut frame.unfinished_left, &mut frame.fold_unfinished_left);
        frame.fold = true;
        let folded =
            self.drag_frame_steps(frame, delta, before) && self.landed(frame, delta, before);
        frame.fold = false;
        frame.wandered = wandered;
        frame.kept_wandered = kept_wandered;
        std::mem::swap(&mut frame.solves_left, &mut frame.fold_solves_left);
        std::mem::swap(&mut frame.unfinished_left, &mut frame.fold_unfinished_left);
        if folded && !self.drag_undo_folds {
            self.drag_folds_kept += 1;
            return true;
        }
        self.restore_geometry(&ended);
        self.index
            .update_moved(&self.doc, frame.scope.iter().copied());
        frame.pushed = pushed;
        ok
    }

    /// After a frame that went and landed (#284): a line hanging from what moves (one of
    /// `before.lengths`) may be left short of, or past, the length it keeps (by more than
    /// [`LENGTH_TRY_STRETCH`] of it), where the step's
    /// first solve put its free end at a fold and the kept length has no first-order way back
    /// (the minimum-change step closes next to nothing of it, and the solve stops). The frame
    /// is tried once more from `before` with the fold steps, the same steps and carries as
    /// any frame, each solve finishing only where it meets everything. It is kept only if it
    /// goes, lands, keeps every hanging line's length (to `FOLD_MET` of it) and meets every
    /// relation of the part as a solve holds it (`drift_solver::meets_within`, the solver's
    /// own bar in the part's frame). Otherwise the frame is exactly as today's
    /// steps left it. So a hanging line swings round to keep its length, where it can,
    /// instead of being stretched. It can't make a drag stop: it only ever replaces a frame
    /// that went with one that went. The try has its own budgets, and isn't made for a part
    /// too big for one more solve to run to its cap in [`UNFINISHED_WORK`].
    fn keep_lengths(
        &mut self,
        frame: &mut DragFrame<'_>,
        delta: DVec2,
        before: &Geometry,
        pushed_before: Pushed,
    ) {
        if self.drag_no_length_try
            || ablation::off(Switch::LengthTry)
            || frame.fold
            || frame.length_solves_left == 0
            || frame.scope.len() * drift_solver::max_iterations() > frame.length_unfinished_left
        {
            return;
        }
        let length = |ed: &Self, line: EntityId| match ed.doc.get(line).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => match (ed.doc.point(a), ed.doc.point(b)) {
                (Ok(a), Ok(b)) => Some(a.distance(b)),
                _ => None,
            },
            _ => None,
        };
        let kept_to = |ed: &Self, share: f64| {
            before.lengths.iter().all(|(&line, &was)| {
                length(ed, line).is_some_and(|now| (now - was).abs() <= share * was)
            })
        };
        if kept_to(self, LENGTH_TRY_STRETCH) || !self.landed(frame, delta, before) {
            return;
        }
        let ended = self.geometry_of(frame.scope);
        // (A kept try's geometry is its own solves' alone, so what it pushed is its, from
        // where the frame began; `pushed_before`.)
        let pushed = std::mem::replace(&mut frame.pushed, pushed_before);
        let wandered = frame.wandered;
        let kept_wandered = frame.kept_wandered;
        self.drag_length_tries.0 += 1;
        self.restore_geometry(before);
        std::mem::swap(&mut frame.solves_left, &mut frame.length_solves_left);
        std::mem::swap(
            &mut frame.unfinished_left,
            &mut frame.length_unfinished_left,
        );
        frame.fold = true;
        let went = self.drag_frame_steps(frame, delta, before) && self.landed(frame, delta, before);
        frame.fold = false;
        std::mem::swap(&mut frame.solves_left, &mut frame.length_solves_left);
        std::mem::swap(
            &mut frame.unfinished_left,
            &mut frame.length_unfinished_left,
        );
        frame.wandered = wandered;
        frame.kept_wandered = kept_wandered;
        if went
            && kept_to(self, drift_solver::fold_met())
            && drift_solver::meets_within(
                &self.doc,
                frame.scope,
                frame.relations,
                frame.lowering.as_deref(),
                Some(frame.touching),
            )
        {
            self.drag_length_tries.1 += 1;
            return;
        }
        self.restore_geometry(&ended);
        self.index
            .update_moved(&self.doc, frame.scope.iter().copied());
        frame.pushed = pushed;
    }

    /// [`drag_frame`](Self::drag_frame)'s steps, solved with the fold steps or not as
    /// `frame.fold` says.
    fn drag_frame_steps(
        &mut self,
        frame: &mut DragFrame<'_>,
        delta: DVec2,
        before: &Geometry,
    ) -> bool {
        // Free geometry (no relations, nothing pinned, no arcs keeping their shape) goes exactly
        // where it is moved, as in a drawing program: no solve to nudge it. Unless the move
        // stretches a line hanging from moved curves, which a solve carries along instead.
        if !frame.needs_solve && !self.stretches_hanging_line(frame.ids, frame.dragged_set, before)
        {
            self.doc
                .translate_within(frame.ids.iter().copied(), delta, frame.scope);
            self.index
                .update_moved(&self.doc, frame.scope.iter().copied());
            return true;
        }
        // (With what the frame's steps before this one pushed: see `Pushed`.)
        let none = Pushed::default();
        let pushed_so_far = if ablation::off(Switch::PushedStaysPushed) {
            &none
        } else {
            &frame.pushed
        };
        let mut ids = frame.ids.to_vec();
        ids.extend(
            pushed_so_far
                .curves
                .iter()
                .copied()
                .filter(|id| !frame.ids.contains(id)),
        );
        let mut carried_points = pushed_so_far.points.clone();
        let mut turned = Vec::new();
        let mut ok =
            self.drag_in_steps(frame, &ids, delta, &carried_points, before, 0, &mut turned);
        if !ok {
            self.restore_geometry(before);
        }
        // A move of curves that would turn an arc inside out (or flip a tangency) even in
        // small steps carries that curve along rather than stopping: an arc squeezed by a
        // moved end is pushed once it can't shrink any further. (Carried, not dragged: a
        // line hanging from the pushed arc still keeps its length, as one hanging from the
        // selection does.)
        while !ok && frame.curves && !turned.is_empty() && !ablation::off(Switch::CarryTurnedCurves)
        {
            let carried: Vec<EntityId> = std::mem::take(&mut turned)
                .into_iter()
                .filter(|id| !ids.contains(id))
                .collect();
            if carried.is_empty() {
                break;
            }
            for p in self.doc.defining_points(carried.iter().copied()) {
                for q in Param::point(p) {
                    if !frame.dragged_set.contains(&q) && !carried_points.contains(&q) {
                        carried_points.push(q);
                    }
                }
            }
            ids.extend(carried);
            ok = self.drag_in_steps(frame, &ids, delta, &carried_points, before, 0, &mut turned);
            if !ok {
                self.restore_geometry(before);
            }
        }
        // In a part nothing pins, a move of curves can always be made, and land: moving the
        // whole part along meets every relation. A step there that can't be made, or that
        // leaves the dragged off their targets, is the solve failing, as it does where a
        // dragged point is held on a curve at a fold (#282, #283).
        if !frame.holding.is_empty()
            && !self.drag_no_carry
            && !ablation::off(Switch::CarryHolding)
            && !(ok && self.landed(frame, delta, before))
        {
            ok = self.carry_holding(frame, &mut ids, &mut carried_points, delta, before, ok);
        }
        // Only the connected part can have moved.
        self.index
            .update_moved(&self.doc, frame.scope.iter().copied());
        if ok {
            frame.pushed = Pushed {
                curves: ids.split_off(frame.ids.len()),
                points: carried_points,
            };
        }
        ok
    }

    /// Whether the step from `before` left every dragged point where it put it, moved by
    /// `delta`, to within the length bar the frame's last solve was held to, read through
    /// `drift_solver::landed_within` (halves add up to the whole only to rounding, which its
    /// floor covers).
    fn landed(&self, frame: &DragFrame<'_>, delta: DVec2, before: &Geometry) -> bool {
        before.points.iter().all(|&(id, p)| {
            let to = before.asked.get(&id).copied().unwrap_or(p) + delta;
            !frame.dragged_set.contains(&Param::X(id))
                || self
                    .doc
                    .point(id)
                    .is_ok_and(|at| at.distance(to) <= drift_solver::landed_within(frame.bar, to))
        })
    }

    /// The step from `before` by `delta` once more, with the curves [`DragFrame::holding`]
    /// its dragged points on (those `ids` doesn't move already) carried along whole: their
    /// points start moved with it and give way only after everything else. The result is
    /// kept only if it lands; otherwise the step is as it was (`ok`: kept where it ended,
    /// else refused), with nothing carried. The frame's budgets are the step's own.
    fn carry_holding(
        &mut self,
        frame: &mut DragFrame<'_>,
        ids: &mut Vec<EntityId>,
        carried_points: &mut Vec<Param>,
        delta: DVec2,
        before: &Geometry,
        ok: bool,
    ) -> bool {
        let holding: Vec<EntityId> = frame
            .holding
            .iter()
            .copied()
            .filter(|id| !ids.contains(id))
            .collect();
        if holding.is_empty() {
            return ok;
        }
        let ended = ok.then(|| self.geometry_of(frame.scope));
        self.restore_geometry(before);
        let mut carried = carried_points.clone();
        for p in self.doc.defining_points(holding.iter().copied()) {
            for q in Param::point(p) {
                if !frame.dragged_set.contains(&q) && !carried.contains(&q) {
                    carried.push(q);
                }
            }
        }
        let with: Vec<EntityId> = ids.iter().copied().chain(holding).collect();
        let mut turned = Vec::new();
        let kept_wandered = frame.kept_wandered;
        if self.drag_in_steps(frame, &with, delta, &carried, before, 0, &mut turned)
            && self.landed(frame, delta, before)
        {
            *carried_points = carried;
            *ids = with;
            return true;
        }
        frame.kept_wandered = kept_wandered;
        self.restore_geometry(ended.as_ref().unwrap_or(before));
        ok
    }

    /// One step of [`drag`](Self::drag) from `before` (the scope's geometry now), split in
    /// halves (up to `MAX_SPLITS` deep) where its solve fails or it turns the shape. False,
    /// with the geometry part way, if it can't go (or the frame has run all the solves it
    /// may); then `turned` holds the curves even the smallest step turned, where that step's
    /// solve finished.
    #[allow(clippy::too_many_arguments)]
    fn drag_in_steps(
        &mut self,
        frame: &mut DragFrame<'_>,
        ids: &[EntityId],
        delta: DVec2,
        carried: &[Param],
        before: &Geometry,
        depth: u32,
        turned: &mut Vec<EntityId>,
    ) -> bool {
        if frame.solves_left == 0 {
            return false;
        }
        // (A step that fails keeps nothing: see `DragFrame::kept_wandered`.)
        let kept_wandered = frame.kept_wandered;
        // (Crushed is judged against the drag's starting radii, which `before` carries.)
        let orientation = drift_solver::Orientation::among_kept(
            &self.doc,
            Some(frame.scope),
            frame.constraints,
            &before.radii,
            frame.start_circles,
        );
        // Lines carried along at their length point the same way after the step: keeping a
        // length holds just as well with the line turned round (or let go through zero),
        // which a big step can land on as the nearer fit. A line with a dragged end is
        // reshaped by it, and may turn.
        let dragged_point = |p: EntityId| {
            Param::point(p)
                .iter()
                .any(|q| frame.dragged_set.contains(q))
        };
        let carried_lines: Vec<(EntityId, EntityId, EntityId, DVec2)> = before
            .lines
            .iter()
            .filter_map(|&(line, began)| match self.doc.get(line)?.kind {
                EntityKind::Line { a, b } if !dragged_point(a) && !dragged_point(b) => {
                    let was = self.doc.point(b).ok()? - self.doc.point(a).ok()?;
                    // (Squeezed shut, it has no way round left: see `SQUEEZED_SHUT`.)
                    (ablation::off(Switch::SqueezedShut) || was.length() > SQUEEZED_SHUT * began)
                        .then_some((line, a, b, was))
                }
                _ => None,
            })
            .collect();
        // Lines a lowered relation measures a signed offset from (walls' centrelines under
        // dimensioned faces) keep their way round too: turned, which side is the left face
        // would swap, and the relation would hold the other face.
        let lowered_lines: Vec<(EntityId, EntityId, EntityId, DVec2)> = frame
            .lowered_lines
            .iter()
            .filter_map(|&line| match self.doc.get(line)?.kind {
                EntityKind::Line { a, b } => Some((
                    line,
                    a,
                    b,
                    self.doc.point(b).ok()? - self.doc.point(a).ok()?,
                )),
                _ => None,
            })
            .collect();
        self.doc
            .translate_within(ids.iter().copied(), delta, frame.scope);
        // Translating keeps the arcs it touches circular by putting their ends back on their
        // circles, which can take a moved point off its target (the end of an arc that isn't
        // moved with it): put those back, and the solve reshapes the arc instead.
        for &(id, p) in &before.points {
            let dragged = frame.dragged_set.contains(&Param::X(id));
            if !dragged && !carried.contains(&Param::X(id)) {
                continue;
            }
            // (A dragged point from where it was asked to be: see `Geometry::asked`.)
            let from = if dragged {
                before.asked.get(&id).copied().unwrap_or(p)
            } else {
                p
            };
            if self.doc.point(id).is_ok_and(|now| now != from + delta) {
                let _ = self.doc.set_point(id, from + delta);
            }
        }
        if !ablation::off(Switch::SmoothAnchors) {
            self.keep_smooth_anchors(frame.smooth, ids, delta);
        }
        frame.solves_left -= 1;
        self.drag_solved += frame.scope.len();
        let report = drift_solver::solve(
            &mut self.doc,
            &SolveOptions {
                dragged: frame.dragged.to_vec(),
                carried: carried.to_vec(),
                scope: Some(frame.scope.clone()),
                // Rounds keep their size where the move leaves it open (moving a centre on
                // its own would otherwise shrink or swell its arc as a first guess): arcs and
                // circles alike, at their size as the drag began (a drag's kept radii are held;
                // the solve lets go of a circle whose rim is dragged).
                radii: if ablation::off(Switch::KeptRadii) {
                    HashMap::new()
                } else {
                    before
                        .radii
                        .iter()
                        .map(|(&id, &r)| (id, r))
                        .chain(frame.start_circles.iter().copied())
                        .collect()
                },
                // Lines carried along by a move of curves keep their length the same way.
                lengths: if ablation::off(Switch::KeptLengths) {
                    HashMap::new()
                } else {
                    before.lengths.clone()
                },
                lowering: frame.lowering.clone(),
                relations: Some(frame.relations.clone()),
                touching: Some(frame.touching.clone()),
                fold: frame.fold,
                bar_cap: (frame.first_bar > 0.0 && !ablation::off(Switch::BarCap))
                    .then_some(frame.first_bar),
                ..Default::default()
            },
        );
        frame.wandered = frame.wandered.max(report.wandered);
        frame.bar = report.bar;
        if frame.first_bar == 0.0 {
            frame.first_bar = report.bar;
        }
        #[cfg(test)]
        if let Some(bars) = &mut self.drag_bars {
            bars.push(report.bar);
        }
        let unfinished = self.unfinished(&report) && !ablation::off(Switch::UnfinishedIsRefused);
        // (A solve that wandered is work of the same kind: a step it makes is taken again in
        // halves, see `drag_towards`, while there is work left for it.)
        if unfinished || report.wandered >= WANDERED {
            frame.unfinished_left = frame
                .unfinished_left
                .saturating_sub(frame.scope.len() * report.iterations.max(1));
        }
        if unfinished {
            self.drag_unfinished += 1;
        }
        let (no_carried, no_lowered) = (
            ablation::off(Switch::CarriedLineFlip),
            ablation::off(Switch::LoweredLineFlip),
        );
        let mut flipped: Vec<EntityId> = carried_lines
            .iter()
            .filter(|_| !no_carried)
            .chain(lowered_lines.iter().filter(|_| !no_lowered))
            .filter(
                |&&(_, a, b, was)| match (self.doc.point(a), self.doc.point(b)) {
                    (Ok(a), Ok(b)) => (b - a).dot(was) <= 0.0,
                    _ => false,
                },
            )
            .map(|&(line, ..)| line)
            .collect();
        if !unfinished
            && flipped.is_empty()
            && (ablation::off(Switch::TurnedIsRefused) || !orientation.turned(&self.doc))
        {
            frame.kept_wandered = frame.kept_wandered.max(report.wandered);
            return true;
        }
        // (A step of no length has no halves: each is the same solve from the same place, to
        // fail the same way. The settle's solve is one, `settle_by_the_pointer`, its dragged
        // points put by `Geometry::asked`; halved, one that failed ran 7 times.)
        let depth = if delta == DVec2::ZERO || ablation::off(Switch::SplitSteps) {
            MAX_SPLITS
        } else {
            depth
        };
        if depth >= MAX_SPLITS && !unfinished {
            // Even the smallest step turns these. (A solve that didn't finish left the
            // geometry part way, which says nothing of what turns.)
            *turned = orientation.turned_curves(&self.doc);
            turned.append(&mut flipped);
        }
        self.restore_geometry(before);
        // (A solve that doesn't finish at one size may at a smaller one: the drag's relations
        // held where it began.)
        if depth >= MAX_SPLITS
            || (unfinished && frame.unfinished_left == 0)
            || !self.drag_in_steps(frame, ids, delta / 2.0, carried, before, depth + 1, turned)
        {
            return false;
        }
        let mut halfway = self.geometry_of(frame.scope);
        // What to keep is still what it was before the move.
        halfway.radii = before.radii.clone();
        halfway.lengths = before.lengths.clone();
        halfway.lines = before.lines.clone();
        let went = self.drag_in_steps(
            frame,
            ids,
            delta / 2.0,
            carried,
            &halfway,
            depth + 1,
            turned,
        );
        if !went {
            frame.kept_wandered = kept_wandered;
        }
        went
    }

    /// The smooth anchors among `scope` (each with its two handles), for
    /// [`keep_smooth_anchors`](Self::keep_smooth_anchors): found once a drag frame.
    fn smooth_anchors(&self, scope: &HashSet<EntityId>) -> Vec<(EntityId, EntityId, EntityId)> {
        self.doc
            .constraints()
            .filter_map(|(id, c)| match *c {
                Constraint::Smooth { point, a, b }
                    if scope.contains(&point) && !self.doc.is_driven(id) =>
                {
                    Some((point, a, b))
                }
                _ => None,
            })
            .collect()
    }

    /// After `ids` moved by `delta`: keep the `smooth` anchors smooth the way a drawing
    /// program does, before any solve. A handle dragged on its own swings the other one round
    /// to stay opposite, at its own length, with the anchor where it is; an anchor moved with
    /// one handle takes the other along. The relation then holds as it is, so a solve has
    /// nothing to nudge (it would otherwise move the anchor and both handles a little each,
    /// and the curves on either side with them).
    fn keep_smooth_anchors(
        &mut self,
        smooth: &[(EntityId, EntityId, EntityId)],
        ids: &[EntityId],
        delta: DVec2,
    ) {
        if smooth.is_empty() {
            return;
        }
        let moved = self.doc.defining_points(ids.iter().copied());
        for &(anchor, a, b) in smooth {
            let at = |id| moved.contains(&id);
            for (dragged, other) in [(a, b), (b, a)] {
                if !at(dragged) || at(other) {
                    continue;
                }
                let (Ok(p), Ok(h), Ok(o)) = (
                    self.doc.point(anchor),
                    self.doc.point(dragged),
                    self.doc.point(other),
                ) else {
                    continue;
                };
                let to = if at(anchor) {
                    o + delta
                } else {
                    match (p - h).try_normalize() {
                        Some(away) => p + away * o.distance(p),
                        None => continue,
                    }
                };
                let _ = self.doc.set_point(other, to);
            }
        }
    }
}

#[cfg(test)]
mod held_radii_tests {
    use drift_core::{Constraint, DVec2};
    use drift_solver::Param;

    use super::Editor;

    /// The locked geometry and what walls and offsets made, found once for a drag, hold
    /// what finding them for each part did: the same moved points, held radii and held lines
    /// for every part, on a drawing with a locked layer, a wall, an offset and parts that
    /// solve (pinned, related, round).
    #[test]
    fn held_shapes_found_once_a_drag_are_found_per_part() {
        let mut ed = Editor::default();
        ed.doc.begin();
        let v = DVec2::new;
        let mut dragged_ids = Vec::new();
        for k in 0..6 {
            let x = k as f64 * 40.0;
            let c = ed.doc.add_point(v(x, 0.0));
            let s = ed.doc.add_point(v(x + 10.0, 0.0));
            let e = ed.doc.add_point(v(x, 10.0));
            let arc = ed.doc.add_arc(c, s, e).unwrap();
            let p = ed.doc.add_point(v(x + 10.0, 20.0));
            let line = ed.doc.add_line(s, p).unwrap();
            let q = ed.doc.add_point(v(x + 20.0, 25.0));
            let held = ed.doc.add_line(p, q).unwrap();
            if k % 2 == 0 {
                ed.doc
                    .add_constraint(Constraint::Fix {
                        point: q,
                        at: v(x + 20.0, 25.0),
                    })
                    .unwrap();
            }
            ed.doc
                .add_constraint(Constraint::Horizontal { line: held })
                .unwrap();
            let _ = arc;
            dragged_ids.push(line);
        }
        // A locked layer with a line joined to the second part's dragged point (its line's
        // start): locked, that point is fixed.
        let locked_pt = ed.doc.add_point(v(40.0 + 10.0, -15.0));
        let locked_line = {
            let Some(drift_core::EntityKind::Line { a: s, .. }) =
                ed.doc.get(dragged_ids[1]).map(|e| e.kind)
            else {
                unreachable!()
            };
            ed.doc.add_line(s, locked_pt).unwrap()
        };
        assert!(ed.commit("Sketch"));
        let layer = ed.add_layer("Locked");
        ed.doc.begin();
        ed.doc.set_entity_layer(locked_line, layer).unwrap();
        assert!(ed.commit("Layer"));
        let mut l = ed.doc.layer(layer).unwrap().clone();
        l.locked = true;
        ed.update_layer(layer, l);
        // A wall, and an offset of the last part's line.
        ed.doc.begin();
        let (a, b) = (
            ed.doc.add_point(v(0.0, 100.0)),
            ed.doc.add_point(v(200.0, 100.0)),
        );
        let centre = ed.doc.add_line(a, b).unwrap();
        ed.doc.set_style(centre, drift_core::LineKind::Construction);
        let path = ed
            .doc
            .add_path(drift_core::Path {
                curves: vec![centre],
                closed: false,
            })
            .unwrap();
        ed.doc
            .add_wall(drift_core::Wall::new(
                path,
                10.0,
                drift_core::LayerId::DEFAULT,
            ))
            .unwrap();
        assert!(ed.commit("Wall"));
        let last = *dragged_ids.last().unwrap();
        let _ = ed.offset(last, 3.0, v(215.0, 10.0));
        assert!(ed.doc.has_walls() && ed.doc.has_offsets());
        assert!(!ed.doc.locked_entities().is_empty());
        let dragged: Vec<Param> = ed
            .doc
            .defining_points(dragged_ids.iter().copied())
            .into_iter()
            .flat_map(Param::point)
            .collect();
        ed.doc.begin();
        ed.drag(&dragged_ids, v(0.5, 0.25), &dragged);
        // (Found from the drawing as the drag found it.)
        ed.doc.rollback();
        let session = ed.drag_session.as_ref().unwrap();
        let mut solving = 0;
        for part in session.parts.iter().filter(|p| p.needs_solve) {
            solving += 1;
            let mut alone = part.clone();
            alone.free_dragged.clear();
            alone.held_radii.clear();
            alone.held_lines.clear();
            ed.find_held_shapes_alone(&mut alone);
            assert_eq!(alone.free_dragged, part.free_dragged);
            assert_eq!(alone.held_radii, part.held_radii);
            assert_eq!(alone.held_lines, part.held_lines);
        }
        assert!(solving >= 6, "{solving} parts solve");
        // (The lock reached a part: one of its dragged points is fixed by it.)
        let locked = ed.doc.locked_entities();
        assert!(
            session
                .parts
                .iter()
                .any(|p| p.scope.iter().any(|id| locked.contains(id))
                    && p.free_dragged.len() < p.dragged.len() / 2)
        );
        assert!(
            session.parts.iter().any(|p| !p.held_lines.is_empty()),
            "something held"
        );
    }

    /// What [`Editor::breaks_held_shape`] judges: an arc whose end is a separate point joined
    /// by `Coincident` to the dragged point is moved by the drag, not held; an arc tied to the
    /// drag only through relations is held; a dragged point's coordinate fixed by `FixX` is
    /// one the drag can't move.
    #[test]
    fn what_the_drag_moves_and_what_it_holds() {
        let mut ed = Editor::default();
        ed.doc.begin();
        let c = ed.doc.add_point(DVec2::new(0.0, 0.0));
        let s = ed.doc.add_point(DVec2::new(10.0, 0.0));
        let e = ed.doc.add_point(DVec2::new(0.0, 10.0));
        let moved = ed.doc.add_arc(c, s, e).unwrap();
        let c2 = ed.doc.add_point(DVec2::new(30.0, 0.0));
        let s2 = ed.doc.add_point(DVec2::new(35.0, 0.0));
        let e2 = ed.doc.add_point(DVec2::new(30.0, 5.0));
        let held = ed.doc.add_arc(c2, s2, e2).unwrap();
        let q = ed.doc.add_point(DVec2::new(0.0, 10.0));
        for r in [
            Constraint::Coincident { a: e, b: q },
            Constraint::Fix {
                point: s,
                at: DVec2::new(10.0, 0.0),
            },
            Constraint::Equal { a: moved, b: held },
            Constraint::FixX { point: q, x: 0.0 },
        ] {
            ed.doc.add_constraint(r).unwrap();
        }
        assert!(ed.commit("Sketch"));
        ed.doc.begin();
        ed.drag(&[q], DVec2::new(0.0, 0.5), &Param::point(q));
        let session = ed.drag_session.as_ref().unwrap();
        let part = session.parts.iter().find(|p| p.scope.contains(&q)).unwrap();
        let held_ids: Vec<_> = part.held_radii.iter().map(|&(id, _)| id).collect();
        assert_eq!(held_ids, vec![held]);
        assert_eq!(
            part.free_dragged
                .iter()
                .map(|&(id, _, free)| (id, free))
                .collect::<Vec<_>>(),
            vec![(q, [false, true])]
        );
    }

    /// Through a chain of two `Coincident`s: an arc whose end is joined to the dragged point by
    /// way of a third point is moved by the drag; a dragged point joined by way of a third
    /// point to a fixed one can't be moved at all (it has no free coordinate).
    #[test]
    fn coincident_chains_carry_what_moves_and_what_is_fixed() {
        let mut ed = Editor::default();
        ed.doc.begin();
        let c = ed.doc.add_point(DVec2::new(0.0, 0.0));
        let s = ed.doc.add_point(DVec2::new(10.0, 0.0));
        let e = ed.doc.add_point(DVec2::new(0.0, 10.0));
        let arc = ed.doc.add_arc(c, s, e).unwrap();
        let m = ed.doc.add_point(DVec2::new(0.0, 10.0));
        let q = ed.doc.add_point(DVec2::new(0.0, 10.0));
        let f = ed.doc.add_point(DVec2::new(20.0, 0.0));
        let g = ed.doc.add_point(DVec2::new(20.0, 0.0));
        let pinned = ed.doc.add_point(DVec2::new(20.0, 0.0));
        let line = ed.doc.add_line(q, pinned).unwrap();
        for r in [
            Constraint::Coincident { a: e, b: m },
            Constraint::Coincident { a: m, b: q },
            Constraint::Coincident { a: f, b: g },
            Constraint::Coincident { a: g, b: pinned },
            Constraint::Fix {
                point: f,
                at: DVec2::new(20.0, 0.0),
            },
            Constraint::Fix {
                point: s,
                at: DVec2::new(10.0, 0.0),
            },
        ] {
            ed.doc.add_constraint(r).unwrap();
        }
        assert!(ed.commit("Sketch"));
        ed.doc.begin();
        let dragged: Vec<Param> = [q, pinned].into_iter().flat_map(Param::point).collect();
        ed.drag(&[line], DVec2::new(0.0, 0.5), &dragged);
        let session = ed.drag_session.as_ref().unwrap();
        let part = session.parts.iter().find(|p| p.scope.contains(&q)).unwrap();
        assert!(part.held_radii.iter().all(|&(id, _)| id != arc));
        assert_eq!(
            part.free_dragged
                .iter()
                .map(|&(id, ..)| id)
                .collect::<Vec<_>>(),
            vec![q]
        );
    }

    /// A circle whose radius is itself dragged is moved by the drag, not held.
    #[test]
    fn a_dragged_radius_is_moved_not_held() {
        let mut ed = Editor::default();
        ed.doc.begin();
        let c = ed.doc.add_point(DVec2::ZERO);
        let circle = ed.doc.add_circle(c, 5.0).unwrap();
        let p = ed.doc.add_point(DVec2::new(5.0, 0.0));
        ed.doc
            .add_constraint(Constraint::PointOnCurve {
                point: p,
                curve: circle,
            })
            .unwrap();
        assert!(ed.commit("Sketch"));
        ed.doc.begin();
        let dragged = [Param::X(p), Param::Y(p), Param::Radius(circle)];
        ed.drag(&[p], DVec2::new(0.5, 0.0), &dragged);
        let session = ed.drag_session.as_ref().unwrap();
        let part = session
            .parts
            .iter()
            .find(|p| p.scope.contains(&circle))
            .unwrap();
        assert!(part.held_radii.is_empty());
    }
}
