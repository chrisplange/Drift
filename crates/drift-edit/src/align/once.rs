//! A relation made once (#925): the picks are moved, turned or sized until it holds, and
//! nothing is stored. The one picked last stays. What moves gets all the way there, to the
//! solver's own bar, or nothing changes and the reason is given.
//!
//! A move or a turn is worked out first and then made as [`Editor::align`] makes its own; a
//! size is solved for as a typed one is.

use std::cell::OnceCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;

use drift_core::blocks::exact_rotor;
use drift_core::{Constraint, ConstraintId, DVec2, Document, DocumentError, EntityId, EntityKind};
use drift_solver::{BAR, FLOOR_ULPS, Lowered, Param, radius_of};

use super::{Aligned, Joined, Plan, Refusal, Thing, landed, sides_kept};
use crate::build::BuildHit;
use crate::editor::{EditError, Editor, is_quarter_turn};

/// What one pick goes by and what moves with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OncePick {
    pub go_by: GoBy,
    /// Its curves, or its point. (Of a wall or a closed group, all of it moves anyway.)
    pub moves: BTreeSet<EntityId>,
    /// `moves` go together and keep their shape. Else only what it goes by moves, and what
    /// that joins stretches.
    pub whole: bool,
}

/// The part of a pick a relation reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoBy {
    Entity(EntityId),
    /// The middle of a line, picked itself.
    Midpoint(EntityId),
    /// A whole shape with no edge clicked.
    Unknown,
}

/// More picks than this aren't gone through: each is moved and checked on its own.
pub(crate) const MOST: usize = 200;

/// Sizes solved for at once, times what is in the drawing: each solve goes through all of it
/// (10,000 lines, 60 ms), and this many take a second or two.
const MOST_SOLVED: usize = 1_000_000;

/// Said of picks a relation doesn't take.
pub const UNFIT: &str = "doesn't fit this selection";
const NOTHING_STAYS: &str = "Shift-click the one that should stay, then try again";
const NO_EDGE: &str = "Shift-click the edge to go by, then the one that stays";
const ONE_THING: &str = "they are part of one thing";
const STAY_MOVES: &str = "the one picked last would have to move";
const NOT_ALL: &str = "they can't all get there: try one at a time";
const NO_NEAREST: &str = "no nearest place: move it off the centre first";
const FACES: &str = "walls line up by their faces: use Align (Shift+A)";
const OPENING: &str = "a door or window slides along its wall: pick the wall";
const WALLS: &str =
    "walls take only Horizontal, Vertical, Parallel, Perpendicular and Collinear once";

/// The relations that can be made once, as their buttons call them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// Horizontal, or Vertical.
    Level(bool),
    Parallel,
    Perpendicular,
    Collinear,
    Coincident,
    Midpoint,
    OnCurve,
    Tangent,
    Concentric,
    Equal,
    Coradial,
    Symmetric,
}

impl How {
    fn of(label: &str) -> Option<Self> {
        Some(match label {
            "Horizontal" => How::Level(true),
            "Vertical" => How::Level(false),
            "Parallel" => How::Parallel,
            "Perpendicular" => How::Perpendicular,
            "Collinear" => How::Collinear,
            "Coincident" => How::Coincident,
            "Midpoint" => How::Midpoint,
            "On curve" => How::OnCurve,
            "Tangent" => How::Tangent,
            "Concentric" => How::Concentric,
            "Equal" => How::Equal,
            "Coradial" => How::Coradial,
            "Symmetric" => How::Symmetric,
            _ => return None,
        })
    }

    /// Whether it could read a `kind` where nothing says which edge of a shape it goes by,
    /// the other pick being a `partner`.
    fn reads(self, kind: Kind, partner: Option<Kind>) -> bool {
        match self {
            How::Level(_) | How::Parallel | How::Perpendicular | How::Collinear | How::Midpoint => {
                kind == Kind::Line
            }
            How::Concentric | How::Coradial => kind == Kind::Round,
            How::Tangent if partner == Some(Kind::Line) => kind == Kind::Round,
            How::Tangent | How::OnCurve => matches!(kind, Kind::Line | Kind::Round),
            How::Equal => partner.map_or(matches!(kind, Kind::Line | Kind::Round), |p| p == kind),
            How::Coincident | How::Symmetric => false,
        }
    }

    /// Why it can't be made with `stays` staying and `moves` moving, if it can't.
    fn misfit(self, stays: Kind, moves: &[Kind]) -> Option<&'static str> {
        use Kind::{Line, Open, Point, Round};
        let all = |k: Kind| moves.iter().all(|m| *m == k);
        let one = moves.len() == 1;
        let fits = match self {
            How::Level(_) | How::Coincident => stays == Point && all(Point),
            How::Parallel | How::Collinear => stays == Line && all(Line),
            How::Perpendicular => one && stays == Line && all(Line),
            How::Midpoint => one && (stays == Point && all(Line) || stays == Line && all(Point)),
            How::OnCurve => {
                let curves = moves.iter().filter(|k| matches!(k, Line | Round)).count();
                let points = moves.iter().filter(|k| **k == Point).count();
                if stays == Point && curves == 1 && points > 0 && points + 1 == moves.len() {
                    return Some("pick the curve last, to bring several points to it");
                }
                one && stays == Point && curves == 1 || matches!(stays, Line | Round) && all(Point)
            }
            How::Tangent => {
                let lines = moves.iter().filter(|k| **k == Line).count();
                let rounds = moves.iter().filter(|k| **k == Round).count();
                if !one && lines + rounds == moves.len() {
                    if stays == Line && rounds == 1 {
                        return Some("pick the circle last");
                    }
                    if stays == Round && lines == 1 {
                        return Some("pick the line last");
                    }
                }
                match stays {
                    Line => all(Round) || one && all(Open),
                    Round => all(Line) || one && (all(Round) || all(Open)),
                    Open => one && (all(Line) || all(Round)),
                    _ => false,
                }
            }
            How::Concentric | How::Coradial => stays == Round && all(Round),
            How::Equal => matches!(stays, Line | Round) && all(stays),
            // (Told apart before: its axis is neither.)
            How::Symmetric => stays == Point && one && all(Point),
        };
        (!fits || moves.is_empty()).then_some(UNFIT)
    }

    /// The relation between what stays and what moves (`axis`: Symmetric's line).
    fn relation(self, stays: Option<&Stay>, moves: &Job, axis: Option<EntityId>) -> Constraint {
        let to = moves.by;
        let line_first = |a: EntityId, b: EntityId, b_is_line: bool| {
            if b_is_line { (b, a) } else { (a, b) }
        };
        let Some(stays) = stays else {
            return match self {
                How::Level(true) => Constraint::Horizontal { line: to },
                _ => Constraint::Vertical { line: to },
            };
        };
        let by = stays.by;
        match self {
            How::Level(true) => Constraint::HorizontalPoints { a: by, b: to },
            How::Level(false) => Constraint::VerticalPoints { a: by, b: to },
            How::Parallel => Constraint::Parallel { a: by, b: to },
            How::Perpendicular => Constraint::Perpendicular { a: by, b: to },
            How::Collinear => Constraint::Collinear { a: by, b: to },
            How::Coincident => Constraint::Coincident { a: by, b: to },
            How::Concentric => Constraint::Concentric { a: by, b: to },
            How::Coradial => Constraint::Coradial { a: by, b: to },
            How::Equal => Constraint::Equal { a: by, b: to },
            How::Midpoint => {
                let (line, point) = line_first(by, to, moves.kind == Kind::Line);
                Constraint::Midpoint { point, line }
            }
            How::OnCurve => {
                let (curve, point) = line_first(by, to, moves.kind != Kind::Point);
                Constraint::PointOnCurve { point, curve }
            }
            // (The line first; and an elliptical arc or a pen curve second.)
            How::Tangent => {
                let first = moves.kind == Kind::Line || stays.kind == Kind::Open;
                let (a, b) = line_first(by, to, first);
                Constraint::Tangent { a, b }
            }
            How::Symmetric => Constraint::Symmetric {
                a: by,
                b: to,
                axis: axis.unwrap_or(by),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Point,
    Line,
    /// A circle or an arc.
    Round,
    /// An elliptical arc or a pen curve: only tangent, at an end it shares.
    Open,
    Other,
}

/// What stays: the curve or point gone by, and all that mustn't move.
struct Stay {
    by: EntityId,
    kind: Kind,
    ids: Vec<EntityId>,
}

/// What moves, and the curve or point of it gone by.
struct Job {
    by: EntityId,
    kind: Kind,
    thing: Thing,
    points: BTreeSet<EntityId>,
    /// It keeps its shape: more than `by` moves.
    whole: bool,
    /// Curves or a point that can go with others in one solve: not a wall, nor a group an
    /// array turns with.
    plain: bool,
}

/// One of the jobs, or of several that are joined, to be made level or upright together.
struct Link {
    /// Which of the jobs.
    job: usize,
    /// Which of the links before it is joined to it, and the point where, of this one and
    /// of that. (None: the first.)
    on: Option<(usize, EntityId, EntityId)>,
}

/// Jobs that are joined, or one.
type Run = Vec<Link>;

/// Runs that relations or curves tie to one another, or one: nothing done to one group moves
/// another.
struct Group {
    runs: Vec<Run>,
    /// How many of them, the first ones, can be brought all at once.
    at_once: usize,
    /// All that moving them can move.
    parts: Vec<Rc<HashSet<EntityId>>>,
}

/// The groups that stopped, and why.
type Stopped = Vec<(usize, Stop)>;

/// The picks, sorted out for one relation.
struct Picks {
    stays: Vec<Stay>,
    jobs: Vec<Job>,
}

impl Picks {
    /// What the others go by.
    fn reference(&self) -> Option<&Stay> {
        self.stays.first()
    }

    /// Symmetric's line.
    fn axis(&self) -> Option<EntityId> {
        self.stays.get(1).map(|s| s.by)
    }
}

/// Where something goes: every place `x` of it to `to + turned(x - from)`.
#[derive(Clone, Copy, Debug)]
struct Path {
    from: DVec2,
    to: DVec2,
    /// A unit rotor: `X` for no turn.
    turn: DVec2,
}

impl Path {
    fn shift(by: DVec2) -> Self {
        Self {
            from: DVec2::ZERO,
            to: by,
            turn: DVec2::X,
        }
    }

    fn about(pivot: DVec2, turn: DVec2) -> Self {
        Self {
            from: pivot,
            to: pivot,
            turn,
        }
    }

    fn turns(&self) -> bool {
        self.turn != DVec2::X
    }

    /// Whether it turns by more than Rotate rounds off.
    fn clearly_turns(&self) -> bool {
        self.turns() && exact_rotor(self.degrees()) != DVec2::X
    }

    fn degrees(&self) -> f64 {
        self.turn.y.atan2(self.turn.x).to_degrees()
    }

    fn lands(&self, x: DVec2) -> DVec2 {
        if self.turns() {
            self.to + self.turn.rotate(x - self.from)
        } else {
            // (To the bit where it was, where it doesn't move.)
            x + (self.to - self.from)
        }
    }
}

/// Where a curve that moves and the one that stays meet.
#[derive(Clone, Copy, Debug)]
struct Contact {
    at: DVec2,
    /// The end of each that is there, if one is.
    mine: Option<EntityId>,
    its: Option<EntityId>,
    /// They share the point: they stay joined there.
    shared: bool,
}

/// Where points and radii are to be, and how near is there.
#[derive(Default)]
struct Places {
    points: Vec<(EntityId, DVec2)>,
    radii: Vec<(EntityId, f64)>,
    bar: f64,
}

/// Why it stopped: told as it is, or by what holds it, which is looked up once the drawing is
/// back as it was.
#[derive(Clone)]
enum Stop {
    Refused(Refusal),
    Held {
        ids: Vec<EntityId>,
        points: BTreeSet<EntityId>,
        /// What to say of it, where that isn't which relation it is.
        why: Option<&'static str>,
    },
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Self {
        Stop::Refused(refusal)
    }
}

impl From<&str> for Stop {
    fn from(why: &str) -> Self {
        Stop::Refused(why.into())
    }
}

/// What storing these points leaves of rounding, which no bar goes under.
fn floor_of(points: &[DVec2]) -> f64 {
    let largest = points.iter().map(|p| p.abs().max_element());
    FLOOR_ULPS * f64::EPSILON * largest.fold(0.0, f64::max)
}

/// The solver's own length bar for geometry through `points` with these rounds: see
/// [`drift_solver::BAR`].
fn bar_of(points: &[DVec2], rounds: &[(DVec2, f64)]) -> f64 {
    let middle = points.iter().sum::<DVec2>() / points.len().max(1) as f64;
    let reach = points.iter().map(|p| p.distance(middle));
    let rounds = rounds.iter().map(|(c, r)| c.distance(middle) + r);
    let size = 2.0 * reach.chain(rounds).fold(0.0, f64::max);
    (BAR * size / 4.0).max(floor_of(points))
}

/// Whether `d` is nothing next to the points it is measured between, as the solver tells a
/// tangency that touches at an end from one that passes near it (#362).
fn near(d: f64, points: &[DVec2]) -> bool {
    let size = points
        .iter()
        .flat_map(|p| points.iter().map(move |q| p.distance(*q)))
        .fold(0.0, f64::max);
    d.abs() <= (1e-9 * size).max(floor_of(points))
}

/// A sentence of Align's, to go after the relation's name and a colon.
fn mid_sentence(why: &str) -> String {
    let mut rest = why.chars();
    let first = rest.next().map(|c| c.to_ascii_lowercase());
    first.into_iter().chain(rest).collect()
}

/// Whether it reads level or plumb, so that a turn takes it off.
fn is_level(c: &Constraint) -> bool {
    matches!(
        c,
        Constraint::Horizontal { .. }
            | Constraint::Vertical { .. }
            | Constraint::HorizontalPoints { .. }
            | Constraint::VerticalPoints { .. }
            | Constraint::HorizontalDistance { .. }
            | Constraint::VerticalDistance { .. }
    )
}

/// The turn from direction `e` to `v`.
fn turn_to(e: DVec2, v: DVec2) -> DVec2 {
    DVec2::new(e.dot(v), e.perp_dot(v)).normalize_or(DVec2::X)
}

/// The turn from direction `e` to `v` or back along it, whichever is nearer.
fn turn_near(e: DVec2, v: DVec2) -> DVec2 {
    turn_to(e, if e.dot(v) < 0.0 { -v } else { v })
}

impl Editor {
    /// Make the relation called `label` once: `others` go to `stays`, the one picked last,
    /// all in one undo step, and no relation is left. Refused, with nothing changed, unless
    /// each gets there exactly, `stays` hasn't moved, and what moved kept its shape.
    ///
    /// - Horizontal and Vertical on lines turn each of them, `stays` too: they relate a line
    ///   to nothing else.
    /// - Symmetric takes two points and a line, `others` in the order they were clicked: the
    ///   line stays, and the point clicked later. Pass no `stays` where the order isn't known.
    /// - Equal and Coradial size what they go by; the rest of its shape stretches.
    pub fn relate_once_with(
        &mut self,
        label: &str,
        stays: Option<&OncePick>,
        others: &[OncePick],
    ) -> Result<Aligned, Refusal> {
        let how = How::of(label).ok_or(UNFIT)?;
        if others.len() > MOST {
            let why = format!("more than {MOST} picked: take fewer at a time");
            return Err(why.as_str().into());
        }
        let picks = self.once_picks(how, stays, others)?;
        let joined = self.coincidences();
        let fits = self.may_relate(how, &picks, &joined);
        fits.map_err(|stop| self.refusal(stop))?;
        let groups = self.groups(how, &picks, &joined);
        // Those tied to one another go at once: each gets there from where it was, and none
        // pulls the next out of shape. Where they can't, one by one: one may turn the next
        // with it, as a side turns its rectangle. One alone that turns goes the same way first,
        // which takes what is tied to it along.
        let turns = |g: &Group| {
            let path = self.path(how, &picks, &picks.jobs[g.runs[0][0].job], &joined);
            path.is_ok_and(|path| path.is_some_and(|path| path.clearly_turns()))
        };
        let mut at_once: Vec<bool> = groups
            .iter()
            .map(|g| g.at_once > 1 || g.at_once == 1 && turns(g))
            .collect();
        loop {
            let stopped = match self.relate_in(label, how, &picks, &joined, &groups, &at_once) {
                Ok(done) => return Ok(done),
                Err(stopped) => stopped,
            };
            let mut again = false;
            for (k, _) in &stopped {
                again |= std::mem::take(&mut at_once[*k]);
            }
            if !again {
                let first = stopped.into_iter().next().map(|(_, stop)| stop);
                return Err(self.refusal(first.unwrap_or(NOT_ALL.into())));
            }
        }
    }

    fn refusal(&self, stop: Stop) -> Refusal {
        match stop {
            Stop::Refused(refusal) => refusal,
            Stop::Held { ids, points, why } => {
                let held_by = self.held_back_by(&ids, &points);
                let named = || format!("held by {}", self.holder(&held_by));
                Refusal {
                    why: why.map_or_else(named, str::to_owned),
                    held_by,
                }
            }
        }
    }

    /// Make it in a transaction of its own: where it stops, all is as it was, and nothing is
    /// said.
    fn relate_in(
        &mut self,
        label: &str,
        how: How,
        picks: &Picks,
        joined: &Joined,
        groups: &[Group],
        at_once: &[bool],
    ) -> Result<Aligned, Stopped> {
        let said = (self.out.info.clone(), self.out.notice.clone());
        self.doc.begin();
        let stopped = match self.relate_all(how, picks, joined, groups, at_once) {
            Ok(Aligned::Already) => {
                self.doc.rollback();
                return Ok(Aligned::Already);
            }
            Ok(Aligned::Moved) => {
                let label = format!("{label} once");
                if self.commit(&label) {
                    return Ok(Aligned::Moved);
                }
                let why = self.out.notice.take().unwrap_or_default();
                let why = why.strip_prefix(&format!("{label} undone: "));
                let why = Stop::from(why.unwrap_or("held by its relations"));
                stopped_at(groups, &[], &why)
            }
            Err(stopped) => {
                self.doc.rollback();
                self.sync();
                stopped
            }
        };
        (self.out.info, self.out.notice) = said;
        Err(stopped)
    }

    // ----- Reading the picks --------------------------------------------------------------

    /// The picks as `how` reads them, or why it can't be made with them.
    fn once_picks(
        &self,
        how: How,
        stays: Option<&OncePick>,
        others: &[OncePick],
    ) -> Result<Picks, Refusal> {
        let kind = |p: &OncePick| match p.go_by {
            GoBy::Entity(id) | GoBy::Midpoint(id) => Some(self.pick_kind(id)),
            GoBy::Unknown => None,
        };
        let middles = |p: &OncePick| matches!(p.go_by, GoBy::Midpoint(_));
        if how != How::Midpoint && stays.into_iter().chain(others).any(middles) {
            return Err(UNFIT.into());
        }
        // Lines made level or plumb: each on its own, the last too.
        let all: Vec<&OncePick> = others.iter().chain(stays).collect();
        if let How::Level(level) = how
            && !all.iter().any(|p| kind(p) == Some(Kind::Point))
        {
            let along = if level { DVec2::X } else { DVec2::Y };
            let jobs: Result<Vec<Job>, Refusal> = all
                .iter()
                .map(|p| self.job(how, p, None, Some((DVec2::ZERO, along))))
                .collect();
            let mut jobs = jobs?;
            if jobs.is_empty() || jobs.iter().any(|j| j.kind != Kind::Line) {
                return Err(UNFIT.into());
            }
            jobs.sort_by_key(|j| j.by);
            return Ok(Picks {
                stays: Vec::new(),
                jobs,
            });
        }
        if how == How::Symmetric {
            return self.symmetric_picks(stays, others);
        }
        let stays = stays.ok_or(NOTHING_STAYS)?;
        let stay = self.stay(how, stays, others.iter().find_map(kind))?;
        let line = match how {
            How::Parallel | How::Collinear => self.along(stay.by).ok(),
            How::Perpendicular => self.along(stay.by).ok().map(|(a, u)| (a, u.perp())),
            _ => None,
        };
        let jobs: Result<Vec<Job>, Refusal> = others
            .iter()
            .map(|p| self.job(how, p, Some(stay.kind), line))
            .collect();
        let mut jobs = jobs?;
        let kinds: Vec<Kind> = jobs.iter().map(|j| j.kind).collect();
        if let Some(why) = how.misfit(stay.kind, &kinds) {
            return Err(why.into());
        }
        jobs.sort_by_key(|j| j.by);
        Ok(Picks {
            stays: vec![stay],
            jobs,
        })
    }

    /// Whether `curves` are lines alone, joined with no way round: each of them can be made
    /// level, or upright. (One shape with a way round can only turn whole.)
    /// `joined`: from [`coincidences`](Self::coincidences), which goes through every relation:
    /// found once for all that are asked about, and only if some are lines alone.
    pub(crate) fn lines_in_a_run(
        &self,
        curves: &BTreeSet<EntityId>,
        joined: &OnceCell<Joined>,
    ) -> bool {
        let ends = |id: &EntityId| match self.doc.get(*id)?.kind {
            EntityKind::Line { a, b } => Some([a, b]),
            _ => None,
        };
        let Some(ends) = curves.iter().map(ends).collect::<Option<Vec<_>>>() else {
            return false;
        };
        let joined = joined.get_or_init(|| self.coincidences());
        let corners: BTreeSet<EntityId> = ends.iter().flatten().map(|p| joined.top(*p)).collect();
        corners.len() > curves.len()
    }

    /// Two points and a line: the line stays, and the point clicked later.
    fn symmetric_picks(
        &self,
        stays: Option<&OncePick>,
        others: &[OncePick],
    ) -> Result<Picks, Refusal> {
        let last = stays.ok_or("Shift-click the point that should stay")?;
        let (mut points, mut axis) = (Vec::new(), None);
        for p in others.iter().chain([last]) {
            match p.go_by {
                GoBy::Entity(id) if self.pick_kind(id) == Kind::Point => points.push(p),
                GoBy::Entity(id) if self.pick_kind(id) == Kind::Line && axis.is_none() => {
                    axis = Some(p);
                }
                // (A line of it may be meant.)
                GoBy::Unknown => return Err(NO_EDGE.into()),
                _ => return Err(UNFIT.into()),
            }
        }
        let (Some(axis), [first, later]) = (axis, points.as_slice()) else {
            return Err(UNFIT.into());
        };
        Ok(Picks {
            stays: vec![
                self.stay(How::Symmetric, later, None)?,
                self.stay(How::Symmetric, axis, None)?,
            ],
            jobs: vec![self.job(How::Symmetric, first, None, None)?],
        })
    }

    fn pick_kind(&self, id: EntityId) -> Kind {
        match self.doc.get(id).map(|e| e.kind) {
            Some(EntityKind::Point(_)) => Kind::Point,
            Some(EntityKind::Line { .. }) => Kind::Line,
            Some(EntityKind::Circle { .. } | EntityKind::Arc { .. }) => Kind::Round,
            Some(EntityKind::EllipseArc { .. } | EntityKind::Bezier { .. }) => Kind::Open,
            _ => Kind::Other,
        }
    }

    /// The curve or point `pick` goes by. `line`: a place and a direction, for the edge of a
    /// shape nearest to lying along it where none was clicked.
    fn gone_by(
        &self,
        how: How,
        pick: &OncePick,
        partner: Option<Kind>,
        line: Option<(DVec2, DVec2)>,
    ) -> Result<EntityId, Refusal> {
        let id = match pick.go_by {
            GoBy::Entity(id) | GoBy::Midpoint(id) => id,
            GoBy::Unknown => {
                let fits = |id: &EntityId| how.reads(self.pick_kind(*id), partner);
                let mut found: Vec<EntityId> = pick.moves.iter().copied().filter(fits).collect();
                if let Some((at, u)) = line {
                    let off = |id: &EntityId| {
                        let Ok((a, e)) = self.along(*id) else {
                            return (f64::INFINITY, 0.0);
                        };
                        let turn = (e.perp_dot(u).abs() * 1e6).round();
                        (turn, u.perp_dot(self.middle(*id).unwrap_or(a) - at).abs())
                    };
                    found.sort_by(|x, y| {
                        let (x, y) = (off(x), off(y));
                        x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1))
                    });
                    found.truncate(1);
                }
                let [id] = found[..] else {
                    return Err(NO_EDGE.into());
                };
                id
            }
        };
        if !self.doc.contains(id) {
            return Err(UNFIT.into());
        }
        // (A wall goes by its centreline.)
        match self.build_at(id) {
            Some(BuildHit::Opening { .. }) => Err(OPENING.into()),
            Some(BuildHit::Wall { wall, seg, .. }) => {
                let takes = matches!(
                    how,
                    How::Level(_) | How::Parallel | How::Perpendicular | How::Collinear
                );
                self.seg_curve(wall, seg)
                    .filter(|c| {
                        takes
                            && self.pick_kind(id) != Kind::Point
                            && self.pick_kind(*c) == Kind::Line
                    })
                    .ok_or_else(|| WALLS.into())
            }
            None => Ok(id),
        }
    }

    fn stay(&self, how: How, pick: &OncePick, partner: Option<Kind>) -> Result<Stay, Refusal> {
        let by = self.gone_by(how, pick, partner, None)?;
        let ids = match self.build_at(by) {
            Some(_) if how == How::Collinear => return Err(FACES.into()),
            Some(hit) => self.wall_curves(hit.wall()),
            None if pick.whole => pick.moves.iter().copied().chain([by]).collect(),
            None => vec![by],
        };
        Ok(Stay {
            by,
            kind: self.pick_kind(by),
            ids,
        })
    }

    fn job(
        &self,
        how: How,
        pick: &OncePick,
        partner: Option<Kind>,
        line: Option<(DVec2, DVec2)>,
    ) -> Result<Job, Refusal> {
        let by = self.gone_by(how, pick, partner, line)?;
        let kind = self.pick_kind(by);
        if self.doc.is_constant(by) {
            return Err("a guide stays where it is".into());
        }
        // (A point on a curve goes by its curves' layers, looked at when it moves.)
        let on_curve = kind == Kind::Point
            && self.index.users_of(by).next().is_some()
            && self.array_of(by).is_none()
            && self.offset_of(by).is_none();
        let owned = if on_curve { None } else { self.owned_once(by)? };
        let thing = match owned {
            Some(thing) => thing,
            None => {
                let mut ids = vec![by];
                if pick.whole {
                    ids.extend(pick.moves.iter().copied().filter(|id| *id != by));
                }
                for id in &ids[1..] {
                    if self.build_at(*id).is_some() {
                        return Err(WALLS.into());
                    }
                    self.owned_once(*id)?;
                }
                let body = (ids.len() > 1).then(|| self.box_round(&ids).center());
                Thing {
                    name: String::new(),
                    ids,
                    instances: Vec::new(),
                    wall: None,
                    body,
                    turns: Ok(()),
                }
            }
        };
        let none = (BTreeSet::new(), BTreeSet::new());
        let arrays = self.arrays_moving_with(&thing.ids, &[], &none.0, &none.1, true);
        Ok(Job {
            by,
            kind,
            plain: thing.wall.is_none() && arrays.is_empty(),
            points: self.doc.defining_points(thing.ids.iter().copied()),
            whole: thing.ids.len() > 1,
            thing,
        })
    }

    /// [`owned_thing`](Self::owned_thing), what holds it said as the end of a sentence: the
    /// relation's name comes before it.
    fn owned_once(&self, id: EntityId) -> Result<Option<Thing>, Refusal> {
        if self.array_of(id).is_some() {
            return Err("an array's copies follow their source: pick the source".into());
        }
        if self.offset_of(id).is_some() {
            return Err("an offset's curves follow their source: pick the source".into());
        }
        self.owned_thing(id, false).map_err(|refusal| Refusal {
            why: mid_sentence(&refusal.why),
            ..refusal
        })
    }

    // ----- Making it ----------------------------------------------------------------------

    /// Whether the picks are ones it can be made with.
    fn may_relate(&self, how: How, picks: &Picks, joined: &Joined) -> Result<(), Stop> {
        for job in &picks.jobs {
            let wanted = how.relation(picks.reference(), job, picks.axis());
            self.doc.validate(&wanted).map_err(|e| misfit(&e))?;
            self.apart(picks, job)?;
        }
        self.not_too_many(how, picks, joined)
    }

    /// Bring every job to what stays, in the open transaction, each group one by one or
    /// `at_once`. Where some stop, which of the groups, each with its reason.
    fn relate_all(
        &mut self,
        how: How,
        picks: &Picks,
        joined: &Joined,
        groups: &[Group],
        at_once: &[bool],
    ) -> Result<Aligned, Stopped> {
        let jobs = &picks.jobs;
        let stays = self.stays_at(picks);
        let shapes: Vec<Places> = jobs
            .iter()
            .map(|j| self.places(j.thing.ids.iter().copied()))
            .collect();
        let degenerate = drift_solver::degenerate_entities(&self.doc);
        let start = self.points_and_circles();
        let mut placed: Vec<Vec<Places>> = Vec::new();
        let mut stopped = Stopped::new();
        for (k, group) in groups.iter().enumerate() {
            let first = if at_once[k] { group.at_once } else { 0 };
            let runs = group.runs.split_at(first);
            match self.bring_group(how, picks, runs, joined, &stays, &degenerate) {
                Ok(there) => placed.push(there),
                // (The others are gone through all the same: it stands in the way of none.)
                Err(stop) => {
                    stopped.push((k, stop));
                    self.put_places(&stays);
                }
            }
        }
        if !stopped.is_empty() {
            return Err(stopped);
        }
        if placed.iter().all(Vec::is_empty) {
            return Ok(Aligned::Already);
        }
        let settled = self.settle(&stays, &jobs[0]);
        settled.map_err(|(ids, stop)| stopped_at(groups, &ids, &stop))?;
        // One after may have pulled an earlier one off again.
        for (k, (group, there)) in groups.iter().zip(&placed).enumerate() {
            let links = || group.runs.iter().flatten();
            let kept = |link: &&Link| {
                let job = &jobs[link.job];
                self.is_met(&how.relation(picks.reference(), job, picks.axis()))
                    && self.keeps_shape(how, job, &shapes[link.job])
            };
            let off = if there.iter().all(|p| self.at_places(p)) {
                links().find(|link| !kept(link))
            } else {
                links().next()
            };
            if let Some(link) = off {
                let many = jobs.len() > 1;
                let why = if many {
                    NOT_ALL.into()
                } else {
                    jobs[link.job].held()
                };
                stopped.push((k, why));
            }
        }
        if !stopped.is_empty() {
            return Err(stopped);
        }
        let mut collapsed = drift_solver::degenerate_entities(&self.doc);
        collapsed.retain(|id| !degenerate.contains(id));
        // (A size may be asked to be next to nothing.)
        let sized = matches!(how, How::Equal | How::Coradial);
        if !collapsed.is_empty() || !sized && self.left_a_sliver(&start) {
            let why = "it would leave a curve with no length".into();
            return Err(stopped_at(groups, &collapsed, &why));
        }
        Ok(Aligned::Moved)
    }

    /// Bring one group's jobs: the `first` runs at once, then the `rest` one by one. What it
    /// returns must still be so at the end.
    fn bring_group(
        &mut self,
        how: How,
        picks: &Picks,
        (first, rest): (&[Run], &[Run]),
        joined: &Joined,
        stays: &Places,
        degenerate: &[EntityId],
    ) -> Result<Vec<Places>, Stop> {
        let mut placed = Vec::new();
        let together = (!first.is_empty()).then_some((first, true));
        let one_by_one = rest.chunks(1).map(|run| (run, run[0].len() > 1));
        for (step, together) in together.into_iter().chain(one_by_one) {
            // (One before may have pulled it there.)
            if step.iter().all(|run| self.run_met(how, picks, run)) {
                continue;
            }
            let job = &picks.jobs[step[0][0].job];
            if together {
                placed.extend(self.bring_together(how, picks, step, joined)?);
            } else {
                placed.push(self.bring(how, picks, job, joined, stays, degenerate)?);
            }
            self.still(stays).ok_or_else(|| job.stuck(STAY_MOVES))?;
        }
        Ok(placed)
    }

    /// Where all that stays is.
    fn stays_at(&self, picks: &Picks) -> Places {
        self.places(picks.stays.iter().flat_map(|s| s.ids.iter().copied()))
    }

    /// Refused where what moves is, or is part of, what stays, or the other way round.
    fn apart(&self, picks: &Picks, job: &Job) -> Result<(), Stop> {
        let one = picks.stays.iter().any(|stay| {
            let points = self.doc.defining_points(stay.ids.iter().copied());
            stay.ids.iter().any(|id| job.thing.ids.contains(id))
                || job.kind == Kind::Point && points.contains(&job.by)
                || stay.kind == Kind::Point && job.points.contains(&stay.by)
        });
        if one { Err(ONE_THING.into()) } else { Ok(()) }
    }

    /// Move, turn or size one, and check that it got there.
    fn bring(
        &mut self,
        how: How,
        picks: &Picks,
        job: &Job,
        joined: &Joined,
        stays: &Places,
        degenerate: &[EntityId],
    ) -> Result<Places, Stop> {
        let sized = match (how, picks.reference()) {
            (How::Equal | How::Coradial, Some(stay)) => stay,
            _ => {
                let path = self.path(how, picks, job, joined)?;
                let wanted = how.relation(picks.reference(), job, picks.axis());
                return path
                    .map_or_else(|| Ok(Places::default()), |p| self.travel(job, &p, &wanted));
            }
        };
        // (A fillet sized goes along its corner, off the centre it was put on: then it is put
        // there again.)
        const TRIES: usize = 4;
        for _ in 0..TRIES {
            let equal = Constraint::Equal {
                a: sized.by,
                b: job.by,
            };
            if let Some(path) = self.path(how, picks, job, joined)? {
                self.travel(job, &path, &equal)?;
            }
            if !self.is_met(&equal) {
                self.size((sized, stays), job, joined, degenerate)?;
            }
            if self.is_met(&how.relation(Some(sized), job, None)) {
                break;
            }
        }
        // (Its ends and what it joins are where the size put them.)
        Ok(Places::default())
    }

    /// Where `job` goes for `how`: none if it is there (Coradial's centre).
    fn path(
        &self,
        how: How,
        picks: &Picks,
        job: &Job,
        joined: &Joined,
    ) -> Result<Option<Path>, Stop> {
        let Some(stay) = picks.reference() else {
            let along = if how == How::Level(true) {
                DVec2::X
            } else {
                DVec2::Y
            };
            let (_, e) = self.along(job.by)?;
            return Ok(Some(Path::about(self.pivot(job)?, turn_near(e, along))));
        };
        let at = |id: EntityId| self.doc.point(id).map_err(|e| misfit(&e));
        Ok(Some(match how {
            How::Level(level) => {
                let (p, q) = (at(job.by)?, at(stay.by)?);
                Path::shift(if level {
                    DVec2::new(0.0, q.y - p.y)
                } else {
                    DVec2::new(q.x - p.x, 0.0)
                })
            }
            How::Coincident => Path::shift(at(stay.by)? - at(job.by)?),
            How::Symmetric => {
                let axis = picks.axis().ok_or(UNFIT)?;
                let (a, u) = self.along(axis)?;
                let n = u.perp();
                let (p, q) = (at(job.by)?, at(stay.by)?);
                Path::shift(q - n * (2.0 * n.dot(q - a)) - p)
            }
            How::Midpoint => {
                let place = |id: EntityId, kind: Kind| match kind {
                    Kind::Point => at(id),
                    _ => self.middle(id).ok_or(UNFIT.into()),
                };
                Path::shift(place(stay.by, stay.kind)? - place(job.by, job.kind)?)
            }
            How::OnCurve if job.kind == Kind::Point => {
                Path::shift(self.to_curve(at(job.by)?, stay.by)?)
            }
            How::OnCurve => Path::shift(-self.to_curve(at(stay.by)?, job.by)?),
            How::Concentric | How::Coradial => {
                let ((c, _), (to, _)) = (self.round(job.by)?, self.round(stay.by)?);
                if to.distance(c) <= self.once_bar(&[job.by, stay.by]) {
                    return Ok(None);
                }
                Path::shift(to - c)
            }
            How::Parallel | How::Perpendicular | How::Collinear => {
                self.line_path(how, stay, job, joined)?
            }
            How::Tangent => self.tangent_path(stay, job, joined)?,
            How::Equal => return Ok(None),
        }))
    }

    /// A line's (or its shape's) turn to lie parallel to, square to or along the one that
    /// stays.
    fn line_path(&self, how: How, stay: &Stay, job: &Job, joined: &Joined) -> Result<Path, Stop> {
        let ((r0, u), (a, e)) = (self.along(stay.by)?, self.along(job.by)?);
        let contact = self.contact(stay, job, joined)?.filter(|c| {
            // (Lines that only cross at a tee turn parallel where they are.)
            how != How::Parallel || c.shared || c.mine.is_some() && c.its.is_some()
        });
        if how == How::Perpendicular {
            let n = u.perp();
            // (Exactly parallel, either way round is as near.)
            let turn = if e.dot(n).abs() < 1e-12 {
                turn_to(e, e.perp())
            } else {
                turn_near(e, n)
            };
            let pivot = contact.map_or_else(|| self.pivot(job), |c| Ok(c.at))?;
            return Ok(Path::about(pivot, turn));
        }
        let short = turn_near(e, u);
        if let Some(c) = contact {
            // Where both end there, the one that moves carries on past the other: it never
            // folds back over it.
            let on = c.mine.zip(c.its).and_then(|(mine, its)| {
                let mine = self.doc.end_direction(job.by, mine)?;
                Some(turn_to(mine, -self.doc.end_direction(stay.by, its)?))
            });
            return Ok(Path::about(c.at, on.unwrap_or(short)));
        }
        if how == How::Parallel {
            return Ok(Path::about(self.pivot(job)?, short));
        }
        let m = self.middle(job.by).unwrap_or(a);
        let on = |p: DVec2| r0 + u * (p - r0).dot(u);
        // About a fixed point that is on the line already; else its middle goes to the line.
        let fixed = self
            .fixed_point(job)
            .filter(|p| near(p.distance(on(*p)), &[r0, a, m, *p]));
        let from = fixed.unwrap_or(m);
        let kept = job
            .thing
            .body
            .is_none_or(|b| sides_kept(u, r0, m, b, short));
        Ok(Path {
            from,
            to: fixed.unwrap_or(on(m)),
            turn: if kept { short } else { -short },
        })
    }

    fn tangent_path(&self, stay: &Stay, job: &Job, joined: &Joined) -> Result<Path, Stop> {
        if let Some(c) = self.contact(stay, job, joined)? {
            // It turns there until the two run the same way.
            let way = |id: EntityId, end: Option<EntityId>| match (end, self.pick_kind(id)) {
                (Some(end), _) => self.doc.end_direction(id, end),
                (None, Kind::Line) => self.along(id).ok().map(|(_, u)| u),
                (None, _) => {
                    let (centre, _) = self.round(id).ok()?;
                    (c.at - centre).perp().try_normalize()
                }
            };
            let (mine, its) = way(job.by, c.mine)
                .zip(way(stay.by, c.its))
                .ok_or(NO_NEAREST)?;
            if c.mine.is_some() && c.its.is_some() {
                return Ok(Path::about(c.at, turn_to(mine, -its)));
            }
            let mut turn = turn_near(mine, its);
            // (Not onto a round as big: that is one on top of the other.)
            if let (Ok((c1, r1)), Ok((c2, r2))) = (self.round(job.by), self.round(stay.by))
                && (r1 - r2).abs() <= 1e-6
                && (c.at + turn.rotate(c1 - c.at)).distance(c2) < r1
            {
                turn = -turn;
            }
            return Ok(Path::about(c.at, turn));
        }
        // Else it slides, to the side it is on.
        let across = |line: EntityId, centre: DVec2| -> Result<(DVec2, f64), Stop> {
            let (a, u) = self.along(line)?;
            Ok((u.perp(), u.perp_dot(centre - a)))
        };
        let beside = |d: f64, r: f64| if d < 0.0 { -r } else { r };
        Ok(Path::shift(match (stay.kind, job.kind) {
            (Kind::Line, Kind::Round) => {
                let (c, r) = self.round(job.by)?;
                let (n, d) = across(stay.by, c)?;
                n * (beside(d, r) - d)
            }
            (Kind::Round, Kind::Line) => {
                let (c, r) = self.round(stay.by)?;
                let (n, d) = across(job.by, c)?;
                n * (d - beside(d, r))
            }
            (Kind::Round, Kind::Round) => {
                let ((c1, r1), (c2, r2)) = (self.round(job.by)?, self.round(stay.by)?);
                let d = c1.distance(c2);
                if near(d, &[c1, c2, c1 + DVec2::X * r1, c2 + DVec2::X * r2]) {
                    return Err(NO_NEAREST.into());
                }
                // Outside or inside, whichever is nearer, as the solver has it; two as big
                // only outside, not one on the other.
                let (out, inside) = (r1 + r2, (r1 - r2).abs());
                let outside = inside <= 1e-6 || (d - out).abs() <= (d - inside).abs();
                (c1 - c2) / d * (if outside { out } else { inside } - d)
            }
            _ => return Err(UNFIT.into()),
        }))
    }

    /// Where `job` meets what stays, if it does in one place. A whole shape only where the
    /// two share a point; else also where an end of one lies on the other.
    fn contact(&self, stay: &Stay, job: &Job, joined: &Joined) -> Result<Option<Contact>, Stop> {
        let ends = |id: EntityId| -> Vec<(EntityId, DVec2)> {
            let ends = self.doc.get(id).and_then(|e| e.kind.ends());
            let at = |p: EntityId| Some((p, self.doc.point(p).ok()?));
            ends.into_iter().flatten().filter_map(at).collect()
        };
        let (mine, its) = (ends(job.by), ends(stay.by));
        let straight = |id: EntityId| self.pick_kind(id) == Kind::Line;
        let mut found: Vec<Contact> = Vec::new();
        let offer = |found: &mut Vec<Contact>, c: Contact, points: &[DVec2]| {
            if !found.iter().any(|f| near(f.at.distance(c.at), points)) {
                found.push(c);
            }
        };
        // The points they share.
        let theirs: HashMap<EntityId, EntityId> = self
            .doc
            .defining_points(stay.ids.iter().copied())
            .into_iter()
            .map(|q| (joined.top(q), q))
            .collect();
        for p in &job.points {
            let Some(q) = theirs.get(&joined.top(*p)) else {
                continue;
            };
            let Ok(at) = self.doc.point(*q) else {
                continue;
            };
            let end = |ends: &[(EntityId, DVec2)]| {
                let here = ends.iter().find(|(e, _)| joined.same(*e, *q));
                here.map(|(e, _)| *e)
            };
            let c = Contact {
                at,
                mine: end(&mine),
                its: end(&its),
                shared: true,
            };
            // (Only lines turn about a place that isn't on the two.)
            if straight(job.by) && straight(stay.by) || c.mine.is_some() && c.its.is_some() {
                offer(&mut found, c, &[at]);
            }
        }
        if found.is_empty() && !job.whole {
            let all: Vec<DVec2> = mine.iter().chain(&its).map(|(_, p)| *p).collect();
            for &(p, at) in &mine {
                let touches = its.iter().find(|(_, q)| near(at.distance(*q), &all));
                if touches.is_some() || self.lies_on(at, stay.by) {
                    let c = Contact {
                        at,
                        mine: Some(p),
                        its: touches.map(|(q, _)| *q),
                        shared: false,
                    };
                    offer(&mut found, c, &all);
                }
            }
            for &(q, at) in &its {
                if self.lies_on(at, job.by) {
                    let c = Contact {
                        at,
                        mine: None,
                        its: Some(q),
                        shared: false,
                    };
                    offer(&mut found, c, &all);
                }
            }
        }
        match found[..] {
            [] => Ok(None),
            [one] => Ok(Some(one)),
            _ => Err("it meets the other in two places".into()),
        }
    }

    /// Whether `p` lies on a line, or on a round's whole circle.
    fn lies_on(&self, p: DVec2, curve: EntityId) -> bool {
        match self.pick_kind(curve) {
            Kind::Line => self.along(curve).is_ok_and(|(a, u)| {
                let b = a + u * self.length(curve);
                let t = (p - a).dot(u);
                near(u.perp_dot(p - a), &[a, b, p]) && t >= 0.0 && t <= a.distance(b)
            }),
            Kind::Round => self
                .round(curve)
                .is_ok_and(|(c, r)| near(p.distance(c) - r, &[p, c])),
            _ => false,
        }
    }

    /// What a turn that meets nothing is about: the one point that is fixed, or the middle.
    fn pivot(&self, job: &Job) -> Result<DVec2, Stop> {
        self.fixed_point(job)
            .or(job.thing.body)
            .or_else(|| self.middle(job.by))
            .ok_or(UNFIT.into())
    }

    /// Where the one point of `job` held by a full Fix is.
    fn fixed_point(&self, job: &Job) -> Option<DVec2> {
        let fixed = self.fixed_points(job);
        match fixed.len() {
            1 => fixed.first().and_then(|p| self.doc.point(*p).ok()),
            _ => None,
        }
    }

    fn fixed_points(&self, job: &Job) -> BTreeSet<EntityId> {
        let fixed = self.doc.constraints().filter_map(|(_, c)| match c {
            Constraint::Fix { point, .. } if job.points.contains(point) => Some(*point),
            _ => None,
        });
        fixed.collect()
    }

    // ----- Runs ---------------------------------------------------------------------------

    /// The jobs in the order they are gone through, each on its own. But those made level or
    /// upright that are joined go together, from one that is pinned or there already, or else
    /// the first: turned one at a time, each would pull the next off or stretch it. (Not walls,
    /// nor groups with an array: they come last.)
    fn runs(&self, how: How, picks: &Picks, joined: &Joined) -> Vec<Run> {
        let jobs = &picks.jobs;
        let first = |job: usize| Link { job, on: None };
        let plain = |j: &Job| j.plain;
        let mut left: Vec<usize> = (0..jobs.len()).collect();
        left.sort_by_key(|k| !plain(&jobs[*k]));
        if !matches!(how, How::Level(_)) || picks.reference().is_some() {
            return left.into_iter().map(|k| vec![first(k)]).collect();
        }
        left.sort_by_cached_key(|k| {
            let there = self.is_met(&how.relation(None, &jobs[*k], None));
            let fixed = self.fixed_points(&jobs[*k]).len();
            (!plain(&jobs[*k]), Reverse(fixed), !there)
        });
        let ends = |job: &Job| {
            let ends = self.doc.get(job.by).and_then(|e| e.kind.ends());
            ends.into_iter().flatten()
        };
        // What each may be joined at (the ends of its line last, which are what counts).
        let corners: Vec<HashMap<EntityId, EntityId>> = jobs
            .iter()
            .map(|j| {
                let points = j.points.iter().copied().chain(ends(j));
                let points = points.filter(|_| plain(j));
                points.map(|p| (joined.top(p), p)).collect()
            })
            .collect();
        let shared = |k: usize, other: usize| {
            let both = corners[k]
                .iter()
                .filter_map(|(top, mine)| Some((*mine, *corners[other].get(top)?)));
            let is_end = |j: usize, p: EntityId| ends(&jobs[j]).any(|e| e == p);
            both.min_by_key(|&(mine, its)| (!(is_end(k, mine) && is_end(other, its)), mine))
        };
        let mut out = Vec::new();
        while !left.is_empty() {
            let mut run = vec![first(left.remove(0))];
            let mut at = 0;
            while at < run.len() {
                let other = run[at].job;
                left.retain(|&job| {
                    let on = shared(job, other).map(|(mine, its)| (at, mine, its));
                    run.extend(on.map(|_| Link { job, on }));
                    on.is_none()
                });
                at += 1;
            }
            out.push(run);
        }
        out
    }

    /// The [`runs`](Self::runs), those that what moves with them ties to one another together.
    fn groups(&self, how: How, picks: &Picks, joined: &Joined) -> Vec<Group> {
        let jobs = &picks.jobs;
        let ids = |run: &Run| -> Vec<EntityId> {
            let things = run.iter().map(|link| &jobs[link.job].thing);
            things.flat_map(|t| t.ids.iter().copied()).collect()
        };
        let runs = self.runs(how, picks, joined);
        let all: Vec<EntityId> = runs.iter().flat_map(&ids).collect();
        let (_, parts) = self.drag_scope_and_parts(&all);
        let part_of: HashMap<EntityId, usize> = parts
            .iter()
            .enumerate()
            .flat_map(|(k, part)| part.iter().map(move |id| (*id, k)))
            .collect();
        let mut found: Vec<(BTreeSet<usize>, Vec<usize>)> = Vec::new();
        for (k, run) in runs.iter().enumerate() {
            let reaches = ids(run).into_iter();
            let mut reaches: BTreeSet<usize> =
                reaches.filter_map(|id| part_of.get(&id).copied()).collect();
            let mut of = vec![k];
            // (A whole pick may be of parts apart, and tie two found before.)
            found.retain_mut(|(parts, others)| {
                let apart = parts.is_disjoint(&reaches);
                if !apart {
                    reaches.append(parts);
                    of.append(others);
                }
                apart
            });
            of.sort_unstable();
            found.push((reaches, of));
        }
        found.sort_by_key(|(_, of)| of[0]);
        // (Not what is sized; and points have no shape to lose.)
        let sized = matches!(how, How::Equal | How::Coradial);
        let at_once = |run: &&Run| {
            let job = &jobs[run[0].job];
            job.plain && !sized && job.kind != Kind::Point
        };
        let mut runs: Vec<Option<Run>> = runs.into_iter().map(Some).collect();
        let mut group = |(reaches, of): (BTreeSet<usize>, Vec<usize>)| {
            let runs: Vec<Run> = of.iter().filter_map(|k| runs[*k].take()).collect();
            Group {
                at_once: runs.iter().filter(at_once).count(),
                runs,
                parts: reaches.iter().map(|k| parts[*k].clone()).collect(),
            }
        };
        found.into_iter().map(&mut group).collect()
    }

    fn run_met(&self, how: How, picks: &Picks, run: &Run) -> bool {
        run.iter().all(|link| {
            self.is_met(&how.relation(picks.reference(), &picks.jobs[link.job], picks.axis()))
        })
    }

    /// Which way along the axis the line of each of a run's jobs is to point, and whether it
    /// is to turn at all. Each goes the nearer way, but on from the one it is joined to where
    /// they carried on from each other: it folds back only where they did, and both leant
    /// clearly along the axis. (The one that is there already, or else leans the most, goes
    /// the nearer way whatever the rest do.)
    fn ways(&self, how: How, jobs: &[Job], run: &Run) -> Result<Vec<(DVec2, bool)>, Stop> {
        /// The sine of how far from square to the axis a line's way is clear (15°).
        const CLEAR: f64 = 0.26;
        let axis = if how == How::Level(true) {
            DVec2::X
        } else {
            DVec2::Y
        };
        let leans: Result<Vec<f64>, Refusal> = run
            .iter()
            .map(|link| Ok(self.along(jobs[link.job].by)?.1.dot(axis)))
            .collect();
        let leans = leans?;
        let near = |k: usize| if leans[k] < 0.0 { -1.0 } else { 1.0 };
        let mut ways: Vec<f64> = Vec::new();
        for (k, link) in run.iter().enumerate() {
            let Some((other, mine, its)) = link.on else {
                ways.push(near(k));
                continue;
            };
            let (job, before) = (&jobs[link.job], &jobs[run[other].job]);
            let out = |job: &Job, p: EntityId| {
                let (_, e) = self.along(job.by).ok()?;
                let out = self.doc.end_direction(job.by, p)?;
                Some((out, out.dot(e).signum()))
            };
            let on = out(job, mine)
                .zip(out(before, its))
                .filter(|((m, _), (i, _))| {
                    let clear = leans[k].abs() > CLEAR && leans[other].abs() > CLEAR;
                    !(clear && m.dot(*i) > CLEAR && m.dot(axis) * i.dot(axis) > 0.0)
                });
            ways.push(match on {
                Some(((_, mine), (_, its))) => -ways[other] * mine * its,
                None => ways[other] * near(other) * near(k),
            });
        }
        let met = |k: usize| self.is_met(&how.relation(None, &jobs[run[k].job], None));
        let mut lead = 0;
        if !met(0) {
            for k in 1..run.len() {
                if leans[k].abs() > leans[lead].abs() {
                    lead = k;
                }
            }
        }
        let flip = ways[lead] * near(lead);
        let way = |k: usize| {
            let way = ways[k] * flip;
            (axis * way, way != near(k) || !met(k))
        };
        Ok((0..run.len()).map(way).collect())
    }

    /// Bring several at once: where each goes is worked out from how things were, and all are
    /// held there in one solve, after others on the way there. Those there already stay. In a
    /// run of joined lines (or shapes, by a line of each) to be made level or upright, each is
    /// as long as it is, and what comes after a line goes along with its end.
    fn bring_together(
        &mut self,
        how: How,
        picks: &Picks,
        runs: &[Run],
        joined: &Joined,
    ) -> Result<Vec<Places>, Stop> {
        let jobs = &picks.jobs;
        let links = || runs.iter().flatten();
        let ids: Vec<EntityId> = links()
            .flat_map(|link| jobs[link.job].thing.ids.iter().copied())
            .collect();
        let scope = self.drag_scope(&ids);
        let locked = self.doc.held_entities_in(&scope);
        let mut paths: Vec<Path> = Vec::new();
        let mut placed: Vec<Places> = Vec::new();
        let mut at: HashMap<EntityId, DVec2> = HashMap::new();
        for run in runs {
            let of_run = self.run_paths(how, picks, run, joined)?;
            let ids = run
                .iter()
                .flat_map(|link| jobs[link.job].thing.ids.iter().copied());
            let bar = self.places(ids).bar;
            for (link, path) in run.iter().zip(&of_run) {
                let job = &jobs[link.job];
                if path.turns() {
                    self.may_turn(job, path)?;
                }
                let mut there = self.places(job.thing.ids.iter().copied());
                for (p, place) in &mut there.points {
                    let to = path.lands(*place);
                    if to != *place && locked.contains(p) {
                        return Err("it is joined to something on a locked layer".into());
                    }
                    // (Round a loop of them, they don't all meet again.)
                    *place = *at.entry(joined.top(*p)).or_insert(to);
                    if place.distance(to) > bar {
                        return Err(NOT_ALL.into());
                    }
                }
                placed.push(there);
            }
            paths.extend(of_run);
        }
        // What the level and plumb relations of each that turns are, off while it does.
        let last = |ed: &Self| ed.doc.constraints().map(|(id, _)| id).max();
        let before = last(self);
        let mut turned = Vec::new();
        // (A turn Rotate would round off takes none off.)
        let turning = links().zip(&paths).filter(|(_, path)| path.clearly_turns());
        for (link, path) in turning {
            let job = &jobs[link.job];
            let dims = self.level_dimensions(&job.thing.ids, &job.points);
            let level = self.level_relations(job);
            for (id, _) in &level {
                self.doc.remove_constraint(*id);
            }
            let level: Vec<Constraint> = level.into_iter().map(|(_, c)| c).collect();
            turned.push((level, dims, path.degrees()));
        }
        let all = Places {
            points: placed.iter().flat_map(|p| p.points.clone()).collect(),
            radii: placed.iter().flat_map(|p| p.radii.clone()).collect(),
            bar: 0.0,
        };
        // What the relations tie to them starts from where the turns alone take it: from where
        // it is, it could end many times its size, or next to nothing.
        self.put_places(&self.carried(picks, runs, &paths, &scope, joined));
        self.close_in(&all, &scope);
        // (The solve lands to a bar of all that is tied, coarser than a pick's own: one more
        // from there closes the last hair.)
        if !placed.iter().all(|there| self.at_places(there)) {
            self.close_in(&all, &scope);
        }
        self.carry_hatches();
        for (link, there) in links().zip(&placed) {
            if !self.at_places(there) {
                return Err(jobs[link.job].held());
            }
        }
        for (level, dims, degrees) in turned {
            let last = before.max(last(self));
            self.put_back_turned(&level, dims, last, degrees);
        }
        Ok(placed)
    }

    /// Where the points that relations tie to `runs`, but aren't picked, go with the turns in
    /// their `paths` (not the slides): those of one shape with a pick as it does, others tied
    /// to its direction about their own middle. Not a part that something in it holds level or in
    /// place: that would have to come all the way back.
    fn carried(
        &self,
        picks: &Picks,
        runs: &[Run],
        paths: &[Path],
        scope: &HashSet<EntityId>,
        joined: &Joined,
    ) -> Places {
        use Constraint as C;
        if !paths.iter().any(Path::turns) {
            return Places::default();
        }
        // The points of each thing a relation ties, and whether by direction or by length alone.
        let mut ties: Vec<(Vec<BTreeSet<EntityId>>, bool, bool)> = Vec::new();
        // The points each level or plumb one is about.
        let mut level: Vec<BTreeSet<EntityId>> = Vec::new();
        // Those that stay.
        let mut held = self.doc.held_entities_in(scope);
        let stays = picks.stays.iter().flat_map(|s| s.ids.iter().copied());
        held.extend(self.doc.defining_points(stays));
        // One shape: what is joined, and what is held to touch it or to lie along it.
        let mut shapes = joined.clone();
        for id in scope {
            shapes.join_all(&self.doc.defining_points([*id]));
        }
        for (id, c) in self.doc.constraints() {
            let inside = c.entities().all(|e| scope.contains(&e));
            if self.doc.is_driven(id) || !inside {
                continue;
            }
            let points = self.doc.defining_points(c.entities());
            if is_level(c) {
                level.push(points);
                continue;
            }
            if c.is_point_fix() {
                held.extend(points);
                continue;
            }
            if matches!(
                c,
                C::Tangent { .. }
                    | C::Collinear { .. }
                    | C::Concentric { .. }
                    | C::Coradial { .. }
                    | C::PointOnCurve { .. }
                    | C::Midpoint { .. }
                    | C::PointAngle { .. }
            ) {
                shapes.join_all(&points);
            }
            let way = matches!(
                c,
                C::Parallel { .. } | C::Perpendicular { .. } | C::Angle { .. }
            );
            let each = c.entities().map(|e| self.doc.defining_points([e]));
            ties.push((each.collect(), way, matches!(c, C::Equal { .. })));
        }
        // From the picks on, each with the turn of the one it is reached from.
        let links: Vec<&Link> = runs.iter().flatten().collect();
        let picked = |k: usize| &picks.jobs[links[k].job].points;
        let mut left: VecDeque<(EntityId, usize)> = (0..links.len())
            .flat_map(|k| picked(k).iter().map(move |p| (*p, k)))
            .collect();
        let moved: BTreeSet<EntityId> = left.iter().map(|(p, _)| *p).collect();
        // (Between two shapes, only a direction counts: they can turn on their own, also where
        // they are held level with each other.)
        level.retain(|points| shapes.are_one(points));
        // The parts that can't turn: with something level in them, or two points that stay.
        // (About a single one, they can; and so can what hangs from them by one point.)
        if held.len() > 1 {
            level.push(held.clone());
        }
        let all = |each: &[BTreeSet<EntityId>]| -> BTreeSet<EntityId> {
            each.iter().flatten().copied().collect()
        };
        // Lines as long as each other are one part only where something else makes them so: a
        // line hanging from a side it is as long as can still turn on its own.
        let mut bound: BTreeSet<BTreeSet<EntityId>> = BTreeSet::new();
        if ties.iter().any(|(.., long)| *long) {
            bound.extend(scope.iter().map(|id| self.doc.defining_points([*id])));
            bound.extend(level.iter().cloned());
            for (each, _, long) in &ties {
                if *long {
                    bound.extend(each.iter().cloned());
                } else {
                    bound.extend(Some(all(each)).filter(|all| shapes.are_one(all)));
                }
            }
        }
        let bound = Parts::of(&bound.iter().collect::<Vec<_>>());
        let ties = ties.into_iter().flat_map(|(each, way, long)| {
            let all = all(&each);
            let one = shapes.are_one(&all);
            // (Then a turn doesn't go from one to the other by it, either: but each line that is
            // to keep a length goes whole.)
            if long && !(one && bound.part(&each[0]) == bound.part(&each[1])) {
                return each.into_iter().map(|one| vec![one]).collect();
            }
            match (one, way) {
                (true, _) => vec![vec![all]],
                (_, true) => vec![each],
                _ => Vec::new(),
            }
        });
        let mut ties: Vec<Vec<BTreeSet<EntityId>>> = ties.collect();
        let tied = ties.iter().flatten();
        let parts = Parts::of(&tied.chain(&level).collect::<Vec<_>>());
        let still: HashSet<Option<EntityId>> = level.iter().map(|l| parts.part(l)).collect();
        let goes = |points: &BTreeSet<EntityId>| {
            points.is_subset(&moved) || !still.contains(&parts.part(points))
        };
        ties.retain(|each| each.iter().all(goes));
        let mut on: HashMap<EntityId, Vec<&Vec<BTreeSet<EntityId>>>> = HashMap::new();
        for each in &ties {
            for p in each.iter().flatten() {
                on.entry(*p).or_default().push(each);
            }
        }
        held.extend(&moved);
        let mut reached: Vec<(EntityId, usize)> = Vec::new();
        while let Some((p, k)) = left.pop_front() {
            for q in on.remove(&p).into_iter().flatten().flatten().flatten() {
                if held.insert(*q) {
                    reached.push((*q, k));
                    left.push_back((*q, k));
                }
            }
        }
        let is_of = |shape: EntityId, k: usize| {
            let first = picked(k).first();
            first.is_some_and(|p| shapes.top(*p) == shape)
        };
        let turn = |k: usize| match links[k].on {
            None => Path::about(paths[k].from, paths[k].turn),
            Some(_) => paths[k],
        };
        let at = |p: EntityId| self.doc.point(p).unwrap_or_default();
        let mut there = Places::default();
        let mut apart: BTreeMap<EntityId, (usize, Vec<EntityId>)> = BTreeMap::new();
        for (p, k) in reached {
            let shape = shapes.top(p);
            let mut its = std::iter::once(k).chain(0..links.len());
            match its.find(|k| is_of(shape, *k)) {
                Some(k) => there.points.push((p, turn(k).lands(at(p)))),
                None => apart.entry(shape).or_insert((k, Vec::new())).1.push(p),
            }
        }
        for (k, points) in apart.into_values() {
            let middle = points.iter().map(|p| at(*p)).sum::<DVec2>() / points.len() as f64;
            let path = Path::about(middle, paths[k].turn);
            let lands = |p: EntityId| (p, path.lands(at(p)));
            there.points.extend(points.into_iter().map(lands));
        }
        there
    }

    /// Where each of a run goes, as things are now.
    fn run_paths(
        &self,
        how: How,
        picks: &Picks,
        run: &Run,
        joined: &Joined,
    ) -> Result<Vec<Path>, Stop> {
        let jobs = &picks.jobs;
        let still = Path::shift(DVec2::ZERO);
        if self.run_met(how, picks, run) {
            return Ok(vec![still; run.len()]);
        }
        if !matches!(how, How::Level(_)) {
            let paths = run.iter().map(|link| {
                Ok(self
                    .path(how, picks, &jobs[link.job], joined)?
                    .unwrap_or(still))
            });
            return paths.collect();
        }
        let mut paths: Vec<Path> = Vec::new();
        for (link, (way, turns)) in run.iter().zip(self.ways(how, jobs, run)?) {
            let job = &jobs[link.job];
            let turn = if turns {
                turn_to(self.along(job.by)?.1, way)
            } else {
                DVec2::X
            };
            paths.push(match link.on {
                None => Path::about(self.pivot(job)?, turn),
                Some((other, mine, _)) => {
                    let from = self.doc.point(mine).map_err(|e| misfit(&e))?;
                    let to = paths[other].lands(from);
                    Path { from, to, turn }
                }
            });
        }
        Ok(paths)
    }

    // ----- Moving -------------------------------------------------------------------------

    /// Move `job` along `path`, all the way or not at all, so that `wanted` holds.
    fn travel(&mut self, job: &Job, path: &Path, wanted: &Constraint) -> Result<Places, Stop> {
        let ids = &job.thing.ids;
        let scope = self.drag_scope(ids);
        let locked = self.doc.held_entities_in(&scope);
        if let Some(p) = job.points.iter().find(|p| locked.contains(p)) {
            return Err(if self.doc.is_constant(*p) {
                "a guide stays where it is".into()
            } else {
                "it is joined to something on a locked layer".into()
            });
        }
        let may_turn = if path.turns() {
            self.may_turn(job, path)
        } else {
            Ok(())
        };
        let was = self.places(ids.iter().copied());
        let along = |turn: DVec2| {
            let path = Path { turn, ..*path };
            let there = was.points.iter().map(|(p, at)| (*p, path.lands(*at)));
            Places {
                points: there.collect(),
                radii: was.radii.clone(),
                bar: 0.0,
            }
        };
        if let ([p], Kind::Point) = (&ids[..], job.kind) {
            let there = along(path.turn);
            self.move_point_along(*p, there.points[0].1);
            return self.land(job, there, &scope);
        }
        let plan = |from: DVec2, to: DVec2, degrees: f64| Plan {
            name: String::new(),
            ids: ids.clone(),
            points: job.points.clone(),
            instances: Vec::new(),
            wall: job.thing.wall,
            from,
            to,
            degrees,
        };
        let mut there = along(DVec2::X);
        there.bar = was.bar;
        if path.to != path.from {
            self.make_move(&plan(path.from, path.to, 0.0));
            there = match self.land(job, there, &scope) {
                Ok(there) => there,
                Err(stop) => return Err(may_turn.err().unwrap_or(stop)),
            };
        }
        if !path.turns() {
            return Ok(there);
        }
        // (One that is as good as there needs no turn: two directions worked out from
        // coordinates are hardly ever the same to the bit.)
        let turned = along(path.turn);
        let mut met = self.is_met(wanted) && self.as_good_as(&turned, was.bar);
        let mut may_turn = may_turn;
        let degrees = path.degrees();
        let rounded = exact_rotor(degrees);
        if !met && rounded != DVec2::X {
            std::mem::replace(&mut may_turn, Ok(()))?;
            if !self.make_move(&plan(path.to, path.to, degrees)) {
                return Err(job.held());
            }
            there = self.land(job, along(rounded), &scope)?;
            if !is_quarter_turn(degrees) {
                return Ok(there);
            }
            met = self.is_met(wanted) && self.as_good_as(&turned, was.bar);
        }
        // What Rotate rounds off a turn is left.
        let there = met.then_some(there);
        self.turn_a_hair(job, turned, there, &scope, wanted, may_turn)
    }

    /// Put `job` at its places where all that is left is a turn so small that Rotate would
    /// round it off. With its relations in place, if they leave room for it; else it stays
    /// where it is, if `wanted` holds `there`; else, if it `may_turn`, as any other turn:
    /// without the level and plumb ones.
    fn turn_a_hair(
        &mut self,
        job: &Job,
        mut to: Places,
        there: Option<Places>,
        scope: &Rc<HashSet<EntityId>>,
        wanted: &Constraint,
        may_turn: Result<(), Stop>,
    ) -> Result<Places, Stop> {
        to.bar = self.places(job.thing.ids.iter().copied()).bar;
        let was = self.places(scope.iter().copied());
        // (Not for the last few ulps.)
        if there.is_none() || !self.as_good_as(&to, 0.0) {
            self.close_in(&to, scope);
            if self.as_good_as(&to, to.bar) && self.is_met(wanted) {
                return Ok(to);
            }
            self.put_places(&was);
            self.index.update_moved(&self.doc, scope.iter().copied());
        }
        if let Some(there) = there {
            return Ok(there);
        }
        may_turn?;
        let dims = self.level_dimensions(&job.thing.ids, &job.points);
        let level = self.level_relations(job);
        let removed: Vec<Constraint> = level.iter().map(|(_, c)| *c).collect();
        for (id, _) in level {
            self.doc.remove_constraint(id);
        }
        self.close_in(&to, scope);
        self.stay_square(&removed, dims, 0.0);
        if self.at_places(&to) {
            Ok(to)
        } else {
            Err(job.held())
        }
    }

    /// Whether every point is within half of `bar` of its place, or a few ulps: the two ends of
    /// a line may be off it to either side, and it still points the right way to the bar.
    fn as_good_as(&self, places: &Places, bar: f64) -> bool {
        places.points.iter().all(|(p, to)| {
            let off = self
                .doc
                .point(*p)
                .map_or(f64::INFINITY, |at| at.distance(*to));
            off <= (bar / 2.0).max(floor_of(&[*to]) / 2.0)
        })
    }

    /// The level and plumb relations and dimensions within `job`, which a turn takes off.
    fn level_relations(&self, job: &Job) -> Vec<(ConstraintId, Constraint)> {
        let within = |e: EntityId| job.thing.ids.contains(&e) || job.points.contains(&e);
        self.doc
            .constraints()
            .filter(|(_, c)| is_level(c) && c.entities().all(within))
            .map(|(id, c)| (id, *c))
            .collect()
    }

    /// Whether `job` may turn as `path` has it: not a wall others join, nor against a Fix
    /// (the turn would take it along), nor one side of a shape that something holds level
    /// (the turn would take that off, unless it is half way round: then it holds as before).
    fn may_turn(&self, job: &Job, path: &Path) -> Result<(), Stop> {
        let turns = job.thing.turns.map_err(mid_sentence);
        turns.map_err(|why| Refusal::from(why.as_str()))?;
        let held = |held_by: Vec<ConstraintId>| {
            Stop::Refused(Refusal {
                why: format!("held by {}", self.holder(&held_by)),
                held_by,
            })
        };
        let pivot = (path.from == path.to).then_some(path.to);
        let fixes: Vec<ConstraintId> = self
            .doc
            .constraints()
            .filter(|(_, c)| {
                c.is_point_fix()
                    && c.entities()
                        .any(|p| job.points.contains(&p) && self.doc.point(p).ok() != pivot)
            })
            .map(|(id, _)| id)
            .collect();
        if !fixes.is_empty() {
            return Err(held(fixes));
        }
        let half = path.turn.x < 0.0 && is_quarter_turn(path.degrees());
        if job.whole || half || !self.joins_others(job) {
            return Ok(());
        }
        let level: Vec<ConstraintId> = (self.level_relations(job).into_iter())
            .map(|(id, _)| id)
            .filter(|id| !self.doc.is_driven(*id))
            .collect();
        if level.is_empty() {
            Ok(())
        } else {
            Err(held(level))
        }
    }

    /// Whether another curve is joined to an end of `job`'s.
    fn joins_others(&self, job: &Job) -> bool {
        let shares = |p: &EntityId| {
            let mut others = self.index.users_of(*p);
            others.any(|c| !job.thing.ids.contains(&c) && !self.is_made(c))
        };
        job.points.iter().any(shares)
            || self.doc.constraints().any(|(_, c)| {
                matches!(c, Constraint::Coincident { .. })
                    && c.entities().any(|p| job.points.contains(&p))
            })
    }

    /// Move a point as [`move_point_to`](Editor::move_point_to) does, in the open
    /// transaction: in one solve, so a line of fixed length turns to it rather than being
    /// dragged along, and in steps only where that fails.
    fn move_point_along(&mut self, point: EntityId, to: DVec2) {
        let Ok(from) = self.doc.point(point) else {
            return;
        };
        let dragged = Param::point(point);
        if !self.drag_to(&[point], to - from, &dragged) {
            const STEPS: u32 = 16;
            for _ in 0..STEPS {
                self.drag_to(&[point], (to - from) / f64::from(STEPS), &dragged);
            }
        }
    }

    /// Close the last hair a drag or a turn left, and check that all of `job` is there and
    /// its circles are as big as they were.
    fn land(
        &mut self,
        job: &Job,
        mut there: Places,
        scope: &Rc<HashSet<EntityId>>,
    ) -> Result<Places, Stop> {
        there.bar = self.places(job.thing.ids.iter().copied()).bar;
        let close =
            |(p, to): &(EntityId, DVec2)| self.doc.point(*p).is_ok_and(|at| landed(at, *to));
        if !there.points.iter().all(close) {
            return Err(job.held());
        }
        if !self.at_places(&there) {
            self.close_in(&there, scope);
        }
        if self.at_places(&there) {
            Ok(there)
        } else {
            Err(job.held())
        }
    }

    /// Put points and circles that are a hair off at their `places`, and solve what is joined
    /// to them, `scope`, with them held there.
    fn close_in(&mut self, places: &Places, scope: &Rc<HashSet<EntityId>>) {
        self.put_places(places);
        if drift_solver::anything_to_solve(&self.doc) {
            let points = places.points.iter().flat_map(|(p, _)| Param::point(*p));
            let radii = places.radii.iter().map(|(c, _)| Param::Radius(*c));
            let dragged: Vec<Param> = points.chain(radii).collect();
            self.solve_in(&dragged, scope.clone());
        }
        self.index.update_moved(&self.doc, scope.iter().copied());
    }

    // ----- Sizing -------------------------------------------------------------------------

    /// Refused where more sizes are to be solved for than are done in a moment.
    fn not_too_many(&self, how: How, picks: &Picks, joined: &Joined) -> Result<(), Stop> {
        let (true, Some(stay)) = (matches!(how, How::Equal | How::Coradial), picks.reference())
        else {
            return Ok(());
        };
        let most = (MOST_SOLVED / self.doc.len().max(1)).max(1);
        if picks.jobs.len() <= most {
            return Ok(());
        }
        let stays = &self.stays_at(picks);
        let solved = |job: &&Job| {
            let scope = self.drag_scope(&[job.by]);
            let c = self.size_of(stay, job, joined, &self.doc.held_entities_in(&scope));
            c.is_ok_and(|(c, _)| self.sized_alone(job.by, &c, &scope, stays).is_none())
                && !self.is_met(&how.relation(Some(stay), job, None))
        };
        if picks.jobs.iter().filter(solved).count() <= most {
            return Ok(());
        }
        let why = format!("more than {most} picked with relations on them: take fewer at a time");
        Err(why.as_str().into())
    }

    /// The size `job` is to have, and what of it stays: a line's one end, a round's centre.
    fn size_of(
        &self,
        stay: &Stay,
        job: &Job,
        joined: &Joined,
        locked: &BTreeSet<EntityId>,
    ) -> Result<(Constraint, EntityId), Stop> {
        Ok(match self.doc.get(job.by).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => {
                // The end they meet at stays, or the fixed one, or the one others are joined
                // to where the other end hangs, or its start.
                let met = self.contact(stay, job, joined).ok().flatten();
                let held = |p: EntityId| {
                    locked.contains(&p)
                        || self
                            .doc
                            .constraints()
                            .any(|(_, c)| matches!(c, Constraint::Fix { point, .. } if *point == p))
                };
                // (An angle about a point lets the far end of a side go along it.)
                let along = |p: EntityId, id: ConstraintId| {
                    let c = self.doc.constraint(id);
                    matches!(c, Some(Constraint::PointAngle { at, .. }) if *at != p)
                };
                let hangs = |p: EntityId| {
                    self.index.users_of(p).count() == 1
                        && self.doc.constraints_on(p).all(|id| along(p, id))
                };
                let keep = met
                    .and_then(|m| m.mine)
                    .or_else(|| [a, b].into_iter().find(|p| held(*p)))
                    .unwrap_or(if hangs(a) && !hangs(b) { b } else { a });
                let c = Constraint::Distance {
                    a: keep,
                    b: if keep == a { b } else { a },
                    value: self.length(stay.by),
                };
                (c, keep)
            }
            Some(EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. }) => {
                let c = Constraint::Radius {
                    curve: job.by,
                    value: self.round(stay.by)?.1,
                };
                (c, center)
            }
            _ => return Err(UNFIT.into()),
        })
    }

    /// Give what `job` goes by the size of what stays: a line about one end, a round about
    /// its centre (a fillet between its sides).
    fn size(
        &mut self,
        (stay, stays): (&Stay, &Places),
        job: &Job,
        joined: &Joined,
        degenerate: &[EntityId],
    ) -> Result<(), Stop> {
        let scope = self.drag_scope(&[job.by]);
        let locked = self.doc.held_entities_in(&scope);
        if locked.contains(&job.by) {
            return Err("it is joined to something on a locked layer".into());
        }
        let (c, keep) = self.size_of(stay, job, joined, &locked)?;
        if locked.is_empty()
            && let Some(there) = self.sized_alone(job.by, &c, &scope, stays)
        {
            self.put_places(&there);
            self.index.update_moved(&self.doc, scope.iter().copied());
            return Ok(());
        }
        let sized = self
            .size_dimension(&c)
            .filter(|id| !self.doc.is_driven(*id));
        let was = self.places(scope.iter().copied());
        let mut done = self.resize_in_transaction(c, Some(keep), degenerate);
        // (A size solved for where nothing holds what stays may take it along, as the next
        // side of a rectangle no relation keeps square: then again with that pinned, and the
        // line at its length to begin with, or it tilts on the way there.)
        if done.is_ok() && !self.at_places(stays) {
            self.put_places(&was);
            if let Some((p, to)) = self.lengthened(job.by, &c) {
                let _ = self.doc.set_point(p, to);
            }
            let pins = self.pin(stays, &scope);
            done = self.resize_in_transaction(c, Some(keep), degenerate);
            for pin in pins {
                self.doc.remove_constraint(pin);
            }
        }
        match done {
            Ok(()) => {
                let there = self.sized_places(&c);
                self.close_in(&there, &scope);
                Ok(())
            }
            Err(EditError::Degenerate) => Err("it would leave a curve with no length".into()),
            Err(EditError::Invalid(why)) => Err(why.as_str().into()),
            Err(_) if sized.is_some() => Err(Stop::Refused(Refusal {
                why: "its size is held by a dimension".into(),
                held_by: sized.into_iter().collect(),
            })),
            Err(_) => Err(Stop::Held {
                ids: vec![job.by],
                points: self.doc.defining_points([job.by]),
                why: None,
            }),
        }
    }

    /// Where the end of `line` that the size `c` moves goes, straight along it. None where
    /// other than lines end there: they can't just stretch.
    fn lengthened(&self, line: EntityId, c: &Constraint) -> Option<(EntityId, DVec2)> {
        let Constraint::Distance { a, b, value } = *c else {
            return None;
        };
        let is_line = |id: EntityId| self.pick_kind(id) == Kind::Line;
        if !self.index.users_of(b).all(|id| id == line || is_line(id)) {
            return None;
        }
        let (pa, pb) = (self.doc.point(a).ok()?, self.doc.point(b).ok()?);
        Some((b, pa + (pb - pa).try_normalize()? * value))
    }

    /// Where the size `c` of `curve` puts things when no relation is in play and only lines
    /// join it, so that it needs no solve: none otherwise.
    ///
    /// A round about its centre. A line along itself, and the next side slid along with its
    /// end and the one after it stretched to meet that, so the shape keeps its angles and its
    /// other sizes. But where that would throw the next corner further than the end goes, turn
    /// a side round or move what stays, the end goes alone and the next side turns with it.
    fn sized_alone(
        &self,
        curve: EntityId,
        c: &Constraint,
        scope: &HashSet<EntityId>,
        stays: &Places,
    ) -> Option<Places> {
        let driving = |id: ConstraintId| !self.doc.is_driven(id);
        let related = |c: &Constraint| c.entities().any(|e| scope.contains(&e));
        if (self.doc.constraints()).any(|(id, c)| driving(id) && related(c)) {
            return None;
        }
        let mut there = Places::default();
        if let Constraint::Radius { value, .. } = *c {
            let Some(EntityKind::Circle { .. }) = self.doc.get(curve).map(|e| e.kind) else {
                return None;
            };
            there.radii.push((curve, value));
            return Some(there);
        }
        let stay = |p: EntityId| stays.points.iter().any(|(q, _)| *q == p);
        let (b, to) = self.lengthened(curve, c).filter(|(b, _)| !stay(*b))?;
        there.points.push((b, to));
        let next = self.next_corner(curve, b, to).filter(|(q, _)| !stay(*q));
        there.points.extend(next);
        Some(there)
    }

    /// Where the far end of the side after `line` goes with its end `b`, put at `to`: see
    /// [`sized_alone`](Self::sized_alone). None where it had better stay.
    fn next_corner(&self, line: EntityId, b: EntityId, to: DVec2) -> Option<(EntityId, DVec2)> {
        /// How many times as far as the end the corner may go: as far where the sides on
        /// either side of it are parallel, further the nearer it is to lying straight.
        const FURTHER: f64 = 1.5;
        // The other end of the one line that goes on from `line` at `p`; none where nothing
        // does, and not to be told where something else does.
        let next = |line: EntityId, p: EntityId| -> Option<Option<(EntityId, EntityId)>> {
            let mut on = self.index.users_of(p).filter(|c| *c != line);
            let Some(other) = on.next() else {
                return Some(None);
            };
            match (self.doc.get(other)?.kind, on.next()) {
                (EntityKind::Line { a, b }, None) => {
                    Some(Some((other, if a == p { b } else { a })))
                }
                _ => None,
            }
        };
        let at = |p: EntityId| self.doc.point(p).ok();
        let pb = at(b)?;
        let (side, q) = next(line, b)??;
        let pq = at(q)?;
        let along = pq - pb;
        let Some((after, r)) = next(side, q)? else {
            return Some((q, to + along));
        };
        let on = at(r)? - pq;
        if after == line {
            return None;
        }
        let keeps_on = |far: DVec2| (far - to).dot(along) > 0.0 && (pq + on - far).dot(on) > 0.0;
        let across = along.perp_dot(on);
        if across.abs() > 1e-9 * along.length() * on.length() {
            let far = to + along * ((pq - to).perp_dot(on) / across);
            if keeps_on(far) && far.distance(pq) <= FURTHER * to.distance(pb) {
                return Some((q, far));
            }
        }
        // (Left alone it stays, unless the end goes past it: then it goes as far.)
        let far = to + along;
        ((pq - to).dot(along) <= 0.0 && keeps_on(far)).then_some((q, far))
    }

    /// Fix what stays, of `scope`, for one solve.
    fn pin(&mut self, stays: &Places, scope: &HashSet<EntityId>) -> Vec<ConstraintId> {
        let points = stays
            .points
            .iter()
            .map(|&(point, at)| (point, Constraint::Fix { point, at }));
        let radii = stays
            .radii
            .iter()
            .map(|&(curve, radius)| (curve, Constraint::FixRadius { curve, radius }));
        points
            .chain(radii)
            .filter(|(id, _)| scope.contains(id))
            .filter_map(|(_, c)| self.doc.add_constraint(c).ok())
            .collect()
    }

    /// Put points and circles where `places` has them.
    fn put_places(&mut self, places: &Places) {
        for &(p, at) in &places.points {
            let _ = self.doc.set_point(p, at);
        }
        for &(c, r) in &places.radii {
            let _ = self.doc.set_radius(c, r);
        }
    }

    /// What the size `c` says goes where, from what of it stays: a solve leaves it a hair off,
    /// within the bar of all it solved.
    fn sized_places(&self, c: &Constraint) -> Places {
        let mut there = Places::default();
        let mut out = |centre: EntityId, end: EntityId, r: f64| {
            if let (Ok(c), Ok(p)) = (self.doc.point(centre), self.doc.point(end))
                && let Some(u) = (p - c).try_normalize()
            {
                there.points.push((end, c + u * r));
            }
        };
        match *c {
            Constraint::Distance { a, b, value } => out(a, b, value),
            Constraint::Radius { curve, value } => match self.doc.get(curve).map(|e| e.kind) {
                Some(EntityKind::Arc { center, start, end }) => {
                    out(center, start, value);
                    out(center, end, value);
                }
                _ => there.radii.push((curve, value)),
            },
            _ => {}
        }
        there
    }

    // ----- Checking -----------------------------------------------------------------------

    /// Whether `c` holds as the geometry is, to the solver's own bar, whether or not it is
    /// stored. (Those the solver meets by merging two values into one leave it no row to
    /// check, so it calls them met however far off they are, and an Equal of two circles it
    /// holds to how far they are from the origin: those are measured here.)
    pub(super) fn is_met(&self, c: &Constraint) -> bool {
        // (A round by its centre.)
        let place = |id: EntityId| self.round(id).map(|(c, _)| c).or(self.doc.point(id)).ok();
        let between = |a: EntityId, b: EntityId| Some((place(b)? - place(a)?).abs());
        let along = |line: EntityId| match self.doc.get(line)?.kind {
            EntityKind::Line { a, b } => between(a, b),
            _ => None,
        };
        let sizes = |a: EntityId, b: EntityId| Some(self.round(a).ok()?.1 - self.round(b).ok()?.1);
        let ids: Vec<EntityId> = c.entities().collect();
        let within = |d: Option<f64>| d.is_some_and(|d| d.abs() <= self.once_bar(&ids));
        match *c {
            Constraint::Coincident { a, b } | Constraint::Concentric { a, b } => {
                within(between(a, b).map(DVec2::length))
            }
            Constraint::HorizontalPoints { a, b } => within(between(a, b).map(|d| d.y)),
            Constraint::VerticalPoints { a, b } => within(between(a, b).map(|d| d.x)),
            Constraint::Horizontal { line } => within(along(line).map(|d| d.y)),
            Constraint::Vertical { line } => within(along(line).map(|d| d.x)),
            Constraint::Equal { a, b } if self.pick_kind(a) == Kind::Round => within(sizes(a, b)),
            Constraint::Coradial { a, b } => {
                within(between(a, b).map(DVec2::length)) && within(sizes(a, b))
            }
            _ => self.copied(c).is_some_and(|(doc, c)| {
                let relations = vec![(None, Lowered::Relation(c))];
                let all: HashSet<EntityId> = doc.iter().map(|(id, _)| id).collect();
                drift_solver::meets_within(&doc, &all, &relations, None, None)
            }),
        }
    }

    /// `c` and the geometry it relates on their own in a new drawing, where the solver reads
    /// them all: here it passes over what an offset or an array makes, and calls that met.
    fn copied(&self, c: &Constraint) -> Option<(Document, Constraint)> {
        let mut doc = Document::new();
        let mut to: HashMap<EntityId, EntityId> = HashMap::new();
        for p in self.doc.defining_points(c.entities()) {
            to.insert(p, doc.add_point(self.doc.point(p).ok()?));
        }
        for id in c.entities() {
            let of = |p: EntityId| to.get(&p).copied();
            let made = match self.doc.get(id)?.kind {
                EntityKind::Point(_) => continue,
                EntityKind::Line { a, b } => doc.add_line(of(a)?, of(b)?),
                EntityKind::Circle { center, radius } => doc.add_circle(of(center)?, radius),
                EntityKind::Arc { center, start, end } => {
                    doc.add_arc_exact(of(center)?, of(start)?, of(end)?)
                }
                EntityKind::EllipseArc {
                    center: c,
                    major,
                    minor,
                    start,
                    end,
                } => doc.add_ellipse_arc(of(c)?, of(major)?, of(minor)?, of(start)?, of(end)?),
                EntityKind::Bezier { a, c1, c2, b } => {
                    doc.add_bezier(of(a)?, of(c1)?, of(c2)?, of(b)?)
                }
                _ => return None,
            };
            to.insert(id, made.ok()?);
        }
        Some((doc, c.map_entities(|e| to[&e])))
    }

    /// The solver's bar for a relation between `ids`: by their size, and for a point alone by
    /// that of the curves it is on.
    fn once_bar(&self, ids: &[EntityId]) -> f64 {
        let mut all: BTreeSet<EntityId> = ids.iter().copied().collect();
        for id in ids {
            if self.pick_kind(*id) == Kind::Point {
                all.extend(self.index.users_of(*id));
            }
        }
        self.places(all).bar
    }

    /// Where the points of `ids` are and how big their circles are, as they are now.
    fn places(&self, ids: impl IntoIterator<Item = EntityId>) -> Places {
        let ids: BTreeSet<EntityId> = ids.into_iter().collect();
        let points: Vec<(EntityId, DVec2)> = self
            .doc
            .defining_points(ids.iter().copied())
            .into_iter()
            .filter_map(|p| Some((p, self.doc.point(p).ok()?)))
            .collect();
        let mut rounds = Vec::new();
        let mut radii = Vec::new();
        for id in ids {
            if let Some(EntityKind::Circle { center, radius }) = self.doc.get(id).map(|e| e.kind) {
                radii.push((id, radius));
                rounds.push((self.doc.point(center).unwrap_or_default(), radius));
            }
        }
        let at: Vec<DVec2> = points.iter().map(|(_, p)| *p).collect();
        Places {
            bar: bar_of(&at, &rounds),
            points,
            radii,
        }
    }

    /// Whether everything is at its place, to the solver's bar.
    fn at_places(&self, places: &Places) -> bool {
        places.points.iter().all(|(p, to)| {
            let bar = drift_solver::landed_within(places.bar, *to);
            self.doc.point(*p).is_ok_and(|at| at.distance(*to) <= bar)
        }) && places
            .radii
            .iter()
            .all(|(c, r)| radius_of(&self.doc, *c).is_some_and(|now| (now - r).abs() <= places.bar))
    }

    /// None if what stays has moved. A solve that passes over it may leave it a hair off,
    /// within its bar: it is put back to the bit.
    fn still(&mut self, stays: &Places) -> Option<()> {
        self.at_places(stays).then(|| self.put_places(stays))
    }

    /// Solve and follow as the commit will, until that changes nothing at all: the commit then
    /// takes no step after the last checks. Where it can't, some of what stopped it, and why.
    fn settle(&mut self, stays: &Places, first: &Job) -> Result<(), (Vec<EntityId>, Stop)> {
        // (A solve lands within its bar, not to the bit, so one after it may take a hair more.)
        const TRIES: usize = 8;
        for _ in 0..TRIES {
            let was: Vec<EntityKind> = self.doc.iter().map(|(_, e)| e.kind).collect();
            if drift_solver::anything_to_solve(&self.doc) {
                let report = self.solve_commit();
                if self.new_conflicts(&report) {
                    let held = report.conflicts.iter();
                    let held = held.filter_map(|id| self.doc.constraint(*id));
                    let ids = held.flat_map(|c| c.entities().collect::<Vec<_>>());
                    let ids = ids.chain(report.exposed.iter().copied()).collect();
                    return Err((ids, "held by its relations".into()));
                }
            }
            self.follow_walls_within();
            self.follow_offsets();
            self.follow_arrays();
            if self.doc.iter().map(|(_, e)| e.kind).eq(was) {
                return Ok(());
            }
            if self.still(stays).is_none() {
                let ids = stays.points.iter().map(|(p, _)| *p).collect();
                return Err((ids, first.stuck(STAY_MOVES)));
            }
        }
        Err((Vec::new(), first.held()))
    }

    /// Whether `job`'s circles are as big as they `were`, and a curve or a whole shape has the
    /// shape it had, wherever it is now.
    fn keeps_shape(&self, how: How, job: &Job, was: &Places) -> bool {
        if matches!(how, How::Equal | How::Coradial) {
            return true;
        }
        let now = self.places(job.thing.ids.iter().copied());
        let radii = was.radii.iter().zip(&now.radii);
        if radii.clone().any(|(a, b)| (a.1 - b.1).abs() > was.bar) {
            return false;
        }
        let (Some((_, a0)), Some((_, a1))) = (was.points.first(), now.points.first()) else {
            return true;
        };
        if was.points.len() != now.points.len() {
            return false;
        }
        // Seen from its first point, along the one furthest from it.
        let far = (0..was.points.len())
            .max_by(|i, j| {
                let d = |i: &usize| was.points[*i].1.distance_squared(*a0);
                d(i).total_cmp(&d(j))
            })
            .unwrap_or(0);
        let u0 = (was.points[far].1 - *a0).normalize_or(DVec2::X);
        let u1 = (now.points[far].1 - *a1).normalize_or(DVec2::X);
        // (An end off by the bar turns the rest by as much again.)
        let bar = 4.0 * was.bar.max(now.bar);
        let seen = |u: DVec2, d: DVec2| DVec2::new(u.dot(d), u.perp_dot(d));
        was.points
            .iter()
            .zip(&now.points)
            .all(|((_, p), (_, q))| seen(u0, *p - *a0).distance(seen(u1, *q - *a1)) <= bar)
    }

    /// The relations that could hold `ids`, whose points are `points`, where they are: pins,
    /// and those reaching out of them; failing those, the ones on curves that end there.
    fn held_back_by(&self, ids: &[EntityId], points: &BTreeSet<EntityId>) -> Vec<ConstraintId> {
        let inside = |e: &EntityId| points.contains(e) || ids.contains(e);
        let driving = || {
            let all = self.doc.constraints();
            all.filter(|(id, _)| !self.doc.is_driven(*id))
        };
        let out: Vec<ConstraintId> = driving()
            .filter(|(_, c)| {
                let on: Vec<EntityId> = c.entities().collect();
                on.iter().any(inside) && (c.is_point_fix() || !on.iter().all(inside))
            })
            .map(|(id, _)| id)
            .collect();
        if !out.is_empty() {
            return out;
        }
        let users: HashSet<EntityId> = points
            .iter()
            .flat_map(|p| self.index.users_of(*p))
            .collect();
        driving()
            .filter(|(_, c)| c.entities().any(|e| users.contains(&e) || inside(&e)))
            .map(|(id, _)| id)
            .collect()
    }

    // ----- Reading the geometry -----------------------------------------------------------

    /// Which points Coincident relations make one.
    fn coincidences(&self) -> Joined {
        let mut joined = Joined::default();
        for (_, c) in self.doc.constraints() {
            if let Constraint::Coincident { a, b } = *c {
                joined.join(a, b);
            }
        }
        joined
    }

    /// A line's start and direction.
    fn along(&self, line: EntityId) -> Result<(DVec2, DVec2), Refusal> {
        let ends = match self.doc.get(line).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => self.doc.point(a).ok().zip(self.doc.point(b).ok()),
            _ => None,
        };
        let (a, b) = ends.ok_or(UNFIT)?;
        let u = (b - a).try_normalize().ok_or("a line has no length")?;
        Ok((a, u))
    }

    fn length(&self, line: EntityId) -> f64 {
        match self.doc.get(line).map(|e| e.kind) {
            Some(EntityKind::Line { a, b }) => {
                let at = |p| self.doc.point(p).unwrap_or_default();
                at(a).distance(at(b))
            }
            _ => 0.0,
        }
    }

    /// A line's middle; an arc's or a circle's centre.
    fn middle(&self, id: EntityId) -> Option<DVec2> {
        match self.doc.get(id)?.kind {
            EntityKind::Line { .. } => self.doc.ref_point(id),
            _ => self.round(id).ok().map(|(c, _)| c),
        }
    }

    /// A circle's or an arc's centre and radius.
    fn round(&self, id: EntityId) -> Result<(DVec2, f64), Refusal> {
        let centre = match self.doc.get(id).map(|e| e.kind) {
            Some(EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. }) => {
                self.doc.point(center).ok()
            }
            _ => None,
        };
        let found = centre.zip(radius_of(&self.doc, id)).ok_or(UNFIT)?;
        Ok(found)
    }

    /// How far and which way from `p` to the nearest place on a line or a round, extended, as
    /// On curve reads them.
    fn to_curve(&self, p: DVec2, curve: EntityId) -> Result<DVec2, Refusal> {
        if self.pick_kind(curve) == Kind::Line {
            let (a, u) = self.along(curve)?;
            return Ok(u.perp() * -u.perp_dot(p - a));
        }
        let (c, r) = self.round(curve)?;
        let d = p.distance(c);
        if near(d, &[p, c, c + DVec2::X * r]) {
            return Err(NO_NEAREST.into());
        }
        Ok((p - c) / d * (r - d))
    }
}

/// Points tied to each other, in parts: two that share a single point can each turn about it,
/// and so are two parts, unless something else ties them as well.
struct Parts {
    /// The point each is reached from, and in how many steps from the first.
    up: HashMap<EntityId, (EntityId, usize)>,
    /// Under one top, the points of a part, but for the one it is reached by.
    joined: Joined,
}

impl Parts {
    fn of(ties: &[&BTreeSet<EntityId>]) -> Self {
        let mut on: HashMap<EntityId, Vec<&BTreeSet<EntityId>>> = HashMap::new();
        for tie in ties {
            for p in *tie {
                on.entry(*p).or_default().push(tie);
            }
        }
        let mut up: HashMap<EntityId, (EntityId, usize)> = HashMap::new();
        // (Each tie is walked once: the first of its points reaches all the others.)
        let mut walked: HashSet<*const BTreeSet<EntityId>> = HashSet::new();
        for first in ties.iter().copied().flatten() {
            if up.contains_key(first) {
                continue;
            }
            up.insert(*first, (*first, 0));
            let mut left = VecDeque::from([*first]);
            while let Some(p) = left.pop_front() {
                let steps = up[&p].1 + 1;
                let mut its = on.remove(&p).unwrap_or_default();
                its.retain(|tie| walked.insert(std::ptr::from_ref(*tie)));
                for q in its.into_iter().flatten() {
                    up.entry(*q).or_insert_with(|| {
                        left.push_back(*q);
                        (p, steps)
                    });
                }
            }
        }
        // A tie closes a ring with the ways its points are reached by: all of that is one part.
        // (What was climbed is one part up to where the two ways met: the next climb skips it.)
        let mut joined = Joined::default();
        let mut skip: HashMap<EntityId, EntityId> = up.iter().map(|(p, (q, _))| (*p, *q)).collect();
        let mut climbed: Vec<EntityId> = Vec::new();
        for tie in ties {
            for (a, b) in tie.iter().zip(tie.iter().cycle().skip(1)) {
                let (mut a, mut b) = (*a, *b);
                while a != b {
                    if up[&a].1 < up[&b].1 {
                        std::mem::swap(&mut a, &mut b);
                    }
                    joined.join(a, *climbed.first().unwrap_or(&a));
                    climbed.push(a);
                    a = skip[&a];
                }
                skip.extend(climbed.drain(..).map(|p| (p, a)));
            }
        }
        Self { up, joined }
    }

    /// The part a tie's points are of: the farthest of them is never the one it is reached by.
    fn part(&self, tie: &BTreeSet<EntityId>) -> Option<EntityId> {
        let farthest = tie.iter().max_by_key(|p| self.up.get(p).map(|(_, n)| *n))?;
        Some(self.joined.top(*farthest))
    }
}

impl Job {
    /// Stopped by what holds it.
    fn held(&self) -> Stop {
        Stop::Held {
            ids: self.thing.ids.clone(),
            points: self.points.clone(),
            why: None,
        }
    }

    /// Stopped, for this reason, by what ties it to the rest.
    fn stuck(&self, why: &'static str) -> Stop {
        Stop::Held {
            ids: self.thing.ids.clone(),
            points: self.points.clone(),
            why: Some(why),
        }
    }
}

/// The groups stopped by what is wrong with `ids`: those that can move one of them, or, with
/// none of them known to, all.
fn stopped_at(groups: &[Group], ids: &[EntityId], why: &Stop) -> Stopped {
    let moves = |g: &Group| ids.iter().any(|id| g.parts.iter().any(|p| p.contains(id)));
    let some = groups.iter().any(moves);
    let all = groups.iter().enumerate();
    all.filter(|(_, g)| !some || moves(g))
        .map(|(k, _)| (k, why.clone()))
        .collect()
}

/// Why two picks can't be related, in plain words.
fn misfit(error: &DocumentError) -> Refusal {
    match error {
        DocumentError::Degenerate("point on its own curve") => "that point is one of its own",
        DocumentError::Degenerate("midpoint") => "that point is one of its ends",
        DocumentError::Degenerate("symmetric about a line through the points") => {
            "the line runs from one of the points"
        }
        DocumentError::Degenerate(_) => ONE_THING,
        DocumentError::CopyOnlyMeasured => "a block copy's geometry can only be measured",
        _ => UNFIT,
    }
    .into()
}
