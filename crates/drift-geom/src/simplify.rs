//! Simplify (#918): what to change so that faulty geometry, as files from other programs
//! bring it, is what it was meant to be. Curves with no length go, and curves drawn twice;
//! lines along each other and arcs of one circle become one; runs of short segments round a
//! circle become an arc or a circle; ends that miss each other by a hair meet.
//!
//! [`plan`] only works out the changes, from shapes: it changes nothing, has no clock and
//! knows no document. Whoever applies a [`Plan`] takes its changes in order.
//!
//! **How far things move.** Every pass but the two that make curves of segments keeps what
//! it replaces within the tolerance of what replaces it ([`Change::moved`] is how far, for
//! each change). Recognising an arc or a smooth curve keeps the *corners* of the segments
//! within the tolerance of the curve; the curve itself bulges off each chord, as the curve
//! the segments stood for did, by [`Change::sag`]. That is bounded by the turn a corner may
//! take ([`Options::max_turn`]), not by the tolerance. An end that was on such a segment is
//! put on the curve, so it moves by as much as the curve stands off there ([`Snap::moved`]).
//! And where the drawing is the same on both sides of a line ([`Mirror`]), a corner one side
//! has and the other lacks may be a few tolerances off the edge it is taken out of.
//!
//! **What is taken for an arc.** Segments of one length whose corners are on one circle,
//! turning one way by no more than [`MAX_TURN`] a corner, [`MIN_SEGMENTS`] of them or more
//! and [`MIN_SWEEP`] round or more. A coarse polygon stays a polygon.
//!
//! **What is taken for a smooth curve.** What is left of a run of segments once the arcs
//! are found: [`MIN_CURVE_SEGMENTS`] or more that turn by no more than [`MAX_TURN`] a
//! corner, none of them much longer than the ones beside it (that one is a straight line the
//! curve runs into). Such a run becomes one arc where its corners are on one, else as few
//! Béziers as pass within the tolerance of every corner, each carrying on in the direction
//! the last one ended in. A Bézier bulges off its segments as an arc does, by no more than a
//! curve through those corners would ([`Change::sag`]). Where that takes more than half as
//! many curves as there were segments, the run was no smooth curve and stays as it is.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::TAU;

use drift_core::{Bounds, DVec2, EntityId, Shape};

use crate::BoxIndex;

/// A curve as [`plan`] sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub id: EntityId,
    pub shape: Shape,
    /// The points its start and end are (a line's `a` and `b`, an arc's start and end, a
    /// Bézier's anchors): curves that share a point are joined there. None for a circle or
    /// a whole ellipse.
    pub ends: Option<[EntityId; 2]>,
    /// Curves become one only within a class: the caller's word for "these look and belong
    /// the same" (layer, look, group and so on).
    pub class: u32,
    /// Left exactly as it is, but seen: other curves' ends may be brought to its ends, and
    /// a chain of segments stops at it.
    pub held: bool,
}

/// One kind of fault, and the pass that mends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Pass {
    /// Curves with no length.
    Degenerate,
    /// A curve drawn again over itself.
    Duplicates,
    /// Lines along each other, or arcs of one circle, that share a stretch.
    Overlaps,
    /// Lines that carry straight on end to end, and arcs that carry on round one circle.
    Join,
    /// Runs of short segments round a circle.
    Arcs,
    /// Runs of short segments along a smooth curve.
    Curves,
    /// Curves that meet a hair off smoothly.
    Smooth,
    /// Ends that miss each other by a hair.
    Gaps,
}

impl Pass {
    pub const ALL: [Pass; 8] = [
        Pass::Degenerate,
        Pass::Duplicates,
        Pass::Overlaps,
        Pass::Join,
        Pass::Arcs,
        Pass::Curves,
        Pass::Smooth,
        Pass::Gaps,
    ];
}

/// The sharpest corner (radians) a run of segments may have and still be taken for an arc:
/// a circle drawn with 16 segments or more. Coarser, and it can't be told from a polygon
/// that was meant (an octagon's corners are on a circle too).
pub const MAX_TURN: f64 = 0.4;

/// The least (radians) a run of segments must go round to be taken for an arc: a sixteenth
/// of a turn. Less, and any smooth curve drawn in segments is near enough to some circle.
pub const MIN_SWEEP: f64 = TAU / 16.0;

/// The fewest segments taken for an arc.
pub const MIN_SEGMENTS: usize = 4;

/// Two curves that meet turning by no more than this (radians, 15°) were meant to meet
/// smoothly: an arc drawn a degree off the line it runs out of, a curve that leaves a line
/// at a slight angle. They are made to, where that moves nothing farther than the tolerance.
pub const SMOOTH_MOST: f64 = 0.2618;

/// Ends that meet nothing are looked round farther for ([`Options::stretch`]) only where
/// they are few: this many, or one to this many curves, at most.
const STRETCH_FEW: usize = 8;
const STRETCH_PART: usize = 100;

/// The fewest segments taken for a smooth curve.
pub const MIN_CURVE_SEGMENTS: usize = 4;

/// A segment this many times longer than the ones beside it is no part of a curve drawn in
/// segments: it is a straight line the curve runs into.
const LONG_SIDE: f64 = 4.0;

/// An arc drawn coarsely turns at each corner by up to this many times [`MAX_TURN`] (a
/// circle in eight segments), where its corners turn alike and its segments are alike in
/// length: the larger within [`ALIKE`] times the smaller.
const COARSE: f64 = 2.0;

/// How many tolerances off its edge a corner with no twin may be and still go (see
/// `lone_corners`).
const LONE_CORNER: f64 = 4.0;
const ALIKE: f64 = 1.5;

/// What [`plan`] is asked to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// How far apart is the same place (in the shapes' units).
    pub tolerance: f64,
    pub degenerate: bool,
    pub duplicates: bool,
    pub overlaps: bool,
    pub join: bool,
    pub arcs: bool,
    pub curves: bool,
    /// Joints that are nearly smooth are made smooth (see [`SMOOTH_MOST`]).
    pub smooth: bool,
    pub gaps: bool,
    /// Points nothing uses go too. (They are no curves: [`plan`] knows nothing of them, and
    /// whoever carries the plan out sees to it.) Off unless asked for: a point on its own
    /// can be meant.
    pub strays: bool,
    /// How many tolerances an end that still meets nothing, once everything else is
    /// done, may be moved to meet something: another such end, or a curve. 1 (as
    /// [`new`](Self::new) has it): no farther than any other end. More is for mending a
    /// drawing whose few last gaps are a little wider than the rest ([`Plan::stretched`]
    /// says how many ends that moved).
    pub stretch: f64,
    /// Keep what is the same on both sides of a line the same (see [`Mirror`]).
    pub symmetry: bool,
    /// See [`MAX_TURN`].
    pub max_turn: f64,
    /// See [`MIN_SWEEP`].
    pub min_sweep: f64,
}

impl Options {
    /// Every pass, within `tolerance`.
    pub fn new(tolerance: f64) -> Self {
        Self {
            tolerance,
            degenerate: true,
            duplicates: true,
            overlaps: true,
            join: true,
            arcs: true,
            curves: true,
            smooth: true,
            gaps: true,
            strays: false,
            stretch: 1.0,
            symmetry: true,
            max_turn: MAX_TURN,
            min_sweep: MIN_SWEEP,
        }
    }

    /// No pass: for turning on the ones wanted with [`with`](Self::with).
    pub fn none(tolerance: f64) -> Self {
        Self {
            degenerate: false,
            duplicates: false,
            overlaps: false,
            join: false,
            arcs: false,
            curves: false,
            smooth: false,
            gaps: false,
            ..Self::new(tolerance)
        }
    }

    pub fn with(mut self, pass: Pass, on: bool) -> Self {
        match pass {
            Pass::Degenerate => self.degenerate = on,
            Pass::Duplicates => self.duplicates = on,
            Pass::Overlaps => self.overlaps = on,
            Pass::Join => self.join = on,
            Pass::Arcs => self.arcs = on,
            Pass::Curves => self.curves = on,
            Pass::Smooth => self.smooth = on,
            Pass::Gaps => self.gaps = on,
        }
        self
    }
}

/// What a kept curve becomes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Becomes {
    pub shape: Shape,
    /// The points it starts and ends at (points of the curves as they were before this
    /// change); none for a circle.
    pub ends: Option<[EntityId; 2]>,
}

/// One change: curves that go, and the curve that stands for them.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub pass: Pass,
    pub removed: Vec<EntityId>,
    /// The curve the removed ones are part of from now on (none for a curve with no
    /// length).
    pub keep: Option<EntityId>,
    /// What `keep` becomes, where it changes.
    pub becomes: Option<Becomes>,
    /// The farthest a point of what was there lies from what replaces it (for
    /// [`Pass::Arcs`], the farthest a corner of the segments lies from the arc).
    pub moved: f64,
    /// For [`Pass::Arcs`]: the most the arc bulges off a segment it replaces.
    pub sag: f64,
}

/// Ends brought together: `points` become `into`.
#[derive(Clone, Debug, PartialEq)]
pub struct Weld {
    pub into: EntityId,
    pub at: DVec2,
    pub points: Vec<EntityId>,
    /// The farthest one of `points` is from `at`.
    pub moved: f64,
}

/// An end that stops just short of a curve, or runs just past it, put on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub point: EntityId,
    /// Where on `onto` it goes.
    pub at: DVec2,
    /// The curve it is put on; none for an end put on the line the drawing is the same on
    /// both sides of.
    pub onto: Option<EntityId>,
    pub moved: f64,
}

/// What [`plan`] found to do: the changes in the order to make them, then the welds, then
/// the ends put on curves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub changes: Vec<Change>,
    pub welds: Vec<Weld>,
    pub snaps: Vec<Snap>,
    /// The line the curves are the same on both sides of, if they are.
    pub mirror: Option<Mirror>,
    /// How many of the ends in `snaps` were moved farther than the tolerance because they
    /// met nothing otherwise ([`Options::stretch`]).
    pub stretched: usize,
}

/// A line across or up the drawing that it is the same on both sides of: `y = at`
/// (`level`), or `x = at`.
///
/// A drawing is taken to be so where nine in ten of its curves' ends have another end where
/// they are seen in the line. Then an end within the tolerance of the line is put on it (the
/// two halves of an outline, drawn a hair apart, meet), and a run of segments becomes the
/// curve its twin on the other side becomes, seen in the line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mirror {
    pub level: bool,
    pub at: f64,
}

impl Mirror {
    /// `p` as seen in the line.
    pub fn of(&self, p: DVec2) -> DVec2 {
        if self.level {
            DVec2::new(p.x, 2.0 * self.at - p.y)
        } else {
            DVec2::new(2.0 * self.at - p.x, p.y)
        }
    }

    /// The line `shapes` are the same on both sides of, where nine in ten of their ends
    /// have a twin within `tolerance` of where they are seen in it; none where they have
    /// no such line (or too few ends to say).
    pub fn of_shapes(shapes: &[Shape], tolerance: f64) -> Option<Mirror> {
        let places: Vec<DVec2> = shapes
            .iter()
            .filter(|s| finite(s))
            .filter_map(end_points)
            .flatten()
            .collect();
        Mirror::find(&places, tolerance)
    }

    /// The line `shapes` are *nearly* the same on both sides of: nine in ten of their ends
    /// have a twin within `loose` of where they are seen in it. For a shape that was meant
    /// to be the same on both sides and was drawn a little differently on each (a chair
    /// whose two halves were drawn apart). The line is put where the twins' middles are.
    pub fn nearly(shapes: &[Shape], loose: f64) -> Option<Mirror> {
        let places: Vec<DVec2> = shapes
            .iter()
            .filter(|s| finite(s))
            .filter_map(end_points)
            .flatten()
            .collect();
        let rough = Mirror::find(&places, loose)?;
        let mut grid = Grid::new(loose);
        for (i, p) in places.iter().enumerate() {
            grid.add(*p, i);
        }
        // Half way between each end and its twin, the nearest end to where it is seen.
        let mut middles: Vec<f64> = places
            .iter()
            .filter_map(|p| {
                let seen = rough.of(*p);
                let twin = grid
                    .near(seen)
                    .map(|j| places[j])
                    .filter(|q| q.distance(seen) <= loose)
                    .min_by(|a, b| a.distance(seen).total_cmp(&b.distance(seen)))?;
                Some(rough.at + (rough.off(*p) + rough.off(twin)) / 2.0)
            })
            .collect();
        if middles.is_empty() {
            return Some(rough);
        }
        middles.sort_by(f64::total_cmp);
        Some(Mirror {
            at: middles[middles.len() / 2],
            ..rough
        })
    }

    /// `p` put on the line.
    pub fn onto(&self, p: DVec2) -> DVec2 {
        (p + self.of(p)) / 2.0
    }

    /// How far `p` is off the line: above it (or right of it) positive.
    pub fn off(&self, p: DVec2) -> f64 {
        if self.level {
            p.y - self.at
        } else {
            p.x - self.at
        }
    }

    /// The line `places` are the same on both sides of, within `tol`, if there is one.
    fn find(places: &[DVec2], tol: f64) -> Option<Mirror> {
        /// Fewer ends than this say nothing.
        const FEWEST: usize = 12;
        /// More, and looking is not worth what it costs.
        const MOST: usize = 200_000;
        /// How many ends say where the line is, and with how many others each.
        const VOTERS: usize = 4096;
        const VOTES: usize = 64;
        if places.len() < FEWEST || places.len() > MOST || !more(tol, 0.0) {
            return None;
        }
        let mut best: Option<(usize, Mirror)> = None;
        let mut grid: Option<Grid> = None;
        for level in [true, false] {
            // (Along and across the line that is looked for.)
            let split = |p: DVec2| if level { (p.x, p.y) } else { (p.y, p.x) };
            // The places by how far along they are: twins are as far along as each other.
            let mut along: BTreeMap<i64, Vec<f64>> = BTreeMap::new();
            for p in places {
                let (a, c) = split(*p);
                along.entry((a / tol).floor() as i64).or_default().push(c);
            }
            // Every pair as far along as each other says where the line is: half way. (A
            // few thousand ends, each with a few others, say it as well as all of them.)
            let stride = places.len().div_ceil(VOTERS);
            let mut votes: HashMap<i64, (usize, f64)> = HashMap::new();
            let (mut seen, mut voters) = (0usize, 0usize);
            for (cell, here) in &along {
                let beside = along.get(&(cell + 1)).map_or(&[][..], Vec::as_slice);
                for (i, c) in here.iter().enumerate() {
                    seen += 1;
                    if !seen.is_multiple_of(stride) {
                        continue;
                    }
                    voters += 1;
                    for d in here[i + 1..].iter().chain(beside).take(VOTES) {
                        let mid = (c + d) / 2.0;
                        let vote = votes.entry((mid / tol).round() as i64).or_default();
                        vote.0 += 1;
                        vote.1 += mid;
                    }
                }
            }
            let Some((_, (n, sum))) = votes
                .iter()
                .max_by(|a, b| a.1.0.cmp(&b.1.0).then(b.0.cmp(a.0)))
            else {
                continue;
            };
            // (Where there is such a line, the ends that were asked said so: each pair of
            // twins once, so about half of them, less those on the line itself.)
            if *n * 4 < voters {
                continue;
            }
            let mirror = Mirror {
                level,
                at: sum / *n as f64,
            };
            let grid = grid.get_or_insert_with(|| {
                let mut grid = Grid::new(tol);
                for (i, p) in places.iter().enumerate() {
                    grid.add(*p, i);
                }
                grid
            });
            let twinned = places
                .iter()
                .filter(|p| {
                    let seen = mirror.of(**p);
                    grid.near(seen).any(|j| places[j].distance(seen) <= tol)
                })
                .count();
            if twinned * 10 >= places.len() * 9 && best.is_none_or(|(most, _)| twinned > most) {
                best = Some((twinned, mirror));
            }
        }
        best.map(|(_, mirror)| mirror)
    }
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.welds.is_empty() && self.snaps.is_empty()
    }

    /// How many curves a pass takes away (for [`Pass::Gaps`], how many ends it moves).
    pub fn removed(&self, pass: Pass) -> usize {
        if pass == Pass::Gaps {
            return self.welds.iter().map(|w| w.points.len()).sum::<usize>() + self.snaps.len();
        }
        self.changes
            .iter()
            .filter(|c| c.pass == pass)
            .map(|c| c.removed.len())
            .sum()
    }

    /// How many changes a pass makes: the arcs recognised, the lines put together, the
    /// places ends meet.
    pub fn made(&self, pass: Pass) -> usize {
        if pass == Pass::Gaps {
            return self.welds.len() + self.snaps.len();
        }
        self.changes.iter().filter(|c| c.pass == pass).count()
    }

    /// The farthest anything moves ([`Change::moved`], and the welds).
    pub fn moved(&self) -> f64 {
        let changes = self.changes.iter().map(|c| c.moved);
        let welds = self.welds.iter().map(|w| w.moved);
        let snaps = self.snaps.iter().map(|s| s.moved);
        changes.chain(welds).chain(snaps).fold(0.0, f64::max)
    }

    /// The most a recognised arc or curve bulges off the segments it replaces.
    pub fn sag(&self) -> f64 {
        self.changes.iter().map(|c| c.sag).fold(0.0, f64::max)
    }
}

// ---------------------------------------------------------------------------------------------

/// Where a curve starts and ends, if it has ends.
fn end_points(shape: &Shape) -> Option<[DVec2; 2]> {
    match *shape {
        Shape::Line { a, b } => Some([a, b]),
        Shape::Arc {
            center,
            radius,
            start,
            sweep,
        } => Some([
            center + DVec2::from_angle(start) * radius,
            center + DVec2::from_angle(start + sweep) * radius,
        ]),
        Shape::Bezier { p } => Some([p[0], p[3]]),
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } if sweep < TAU => {
            let n = major.perp().normalize_or_zero() * minor;
            let at = |t: f64| center + major * t.cos() + n * t.sin();
            Some([at(start), at(start + sweep)])
        }
        _ => None,
    }
}

fn finite(shape: &Shape) -> bool {
    let b = shape.bounds();
    b.min.is_finite() && b.max.is_finite()
}

/// Things at places, found again by place: cells `cell` wide, so whatever is within `cell`
/// of a place is in its cell or one beside it.
struct Grid {
    cell: f64,
    cells: HashMap<(i64, i64), Vec<usize>>,
}

impl Grid {
    fn new(tolerance: f64) -> Self {
        Self {
            cell: tolerance.max(drift_core::tolerance::TINY_MM),
            cells: HashMap::new(),
        }
    }

    fn key(&self, p: DVec2) -> (i64, i64) {
        (
            (p.x / self.cell).floor() as i64,
            (p.y / self.cell).floor() as i64,
        )
    }

    fn add(&mut self, p: DVec2, item: usize) {
        self.cells.entry(self.key(p)).or_default().push(item);
    }

    /// Everything in the cell of `p` and the eight round it, in the order added per cell.
    fn near(&self, p: DVec2) -> impl Iterator<Item = usize> + '_ {
        let (x, y) = self.key(p);
        (-1..=1)
            .flat_map(move |dx| (-1..=1).map(move |dy| (x.wrapping_add(dx), y.wrapping_add(dy))))
            .filter_map(|k| self.cells.get(&k))
            .flatten()
            .copied()
    }
}

/// A place curves end at: the ends within the tolerance of its first one.
struct Node {
    at: DVec2,
    anchor: EntityId,
}

struct Work {
    id: EntityId,
    shape: Shape,
    ends: Option<[EntityId; 2]>,
    nodes: Option<[usize; 2]>,
    class: u32,
    held: bool,
    alive: bool,
    /// How far it stands off the segments it was made from.
    slack: f64,
}

struct State<'a> {
    tol: f64,
    fixed: &'a HashSet<EntityId>,
    work: Vec<Work>,
    nodes: Vec<Node>,
    node_of: HashMap<EntityId, usize>,
    at: HashMap<EntityId, DVec2>,
    changes: Vec<Change>,
    mirror: Option<Mirror>,
    /// Ends put on the mirror line.
    onto_mirror: Vec<Snap>,
}

impl<'a> State<'a> {
    fn new(curves: &[Curve], fixed: &'a HashSet<EntityId>, tol: f64, symmetry: bool) -> Self {
        let mut work: Vec<Work> = curves
            .iter()
            .map(|c| {
                let ok = finite(&c.shape);
                Work {
                    id: c.id,
                    shape: c.shape,
                    ends: c.ends.filter(|_| ok),
                    nodes: None,
                    class: c.class,
                    // (A curve that isn't anywhere is none of ours.)
                    held: c.held || !ok,
                    alive: true,
                    slack: 0.0,
                }
            })
            .collect();
        // Each end point: where it is, and how much it should stay where it is (a held
        // curve's can't move; an arc's end moved changes the arc; a line's costs nothing).
        let mut at: HashMap<EntityId, DVec2> = HashMap::new();
        let mut rank: HashMap<EntityId, u8> = HashMap::new();
        for w in &work {
            let (Some(ends), Some(places)) = (w.ends, end_points(&w.shape)) else {
                continue;
            };
            let r = match (w.held, &w.shape) {
                (true, _) => 0,
                (false, Shape::Line { .. }) => 2,
                (false, _) => 1,
            };
            for (p, place) in ends.into_iter().zip(places) {
                at.entry(p).or_insert(place);
                let r = if fixed.contains(&p) { 0 } else { r };
                let e = rank.entry(p).or_insert(r);
                *e = (*e).min(r);
            }
        }
        // The same on both sides of a line: the ends a hair off that line are put on it.
        let mirror = if symmetry {
            let places: Vec<DVec2> = at.values().copied().filter(|p| p.is_finite()).collect();
            Mirror::find(&places, tol)
        } else {
            None
        };
        let mut onto_mirror = Vec::new();
        if let Some(mirror) = mirror {
            // (Only what may be moved: see `welds`.)
            let mut may: HashMap<EntityId, bool> = HashMap::new();
            for w in &work {
                let kind = matches!(w.shape, Shape::Line { .. } | Shape::Bezier { .. });
                for p in w.ends.into_iter().flatten() {
                    let ok = kind && !w.held && !fixed.contains(&p);
                    let e = may.entry(p).or_insert(true);
                    *e = *e && ok;
                }
            }
            let mut moved: Vec<(EntityId, DVec2, f64)> = at
                .iter()
                .filter(|(p, _)| may.get(*p).copied().unwrap_or(false))
                .map(|(p, place)| (*p, *place, mirror.off(*place).abs()))
                .filter(|(_, place, off)| {
                    *off <= tol && *off > drift_core::tolerance::same(place.abs().max_element())
                })
                .collect();
            moved.sort_unstable_by_key(|m| m.0);
            for (p, place, off) in moved {
                let to = mirror.onto(place);
                at.insert(p, to);
                onto_mirror.push(Snap {
                    point: p,
                    at: to,
                    onto: None,
                    moved: off,
                });
            }
            for w in &mut work {
                let Some([a, b]) = w.ends else { continue };
                let (Some(&pa), Some(&pb)) = (at.get(&a), at.get(&b)) else {
                    continue;
                };
                match &mut w.shape {
                    Shape::Line { a, b } if !w.held => (*a, *b) = (pa, pb),
                    Shape::Bezier { p } if !w.held => (p[0], p[3]) = (pa, pb),
                    _ => {}
                }
            }
        }
        let mut order: Vec<(u8, EntityId)> = rank.iter().map(|(p, r)| (*r, *p)).collect();
        order.sort_unstable();
        let mut grid = Grid::new(tol);
        let mut nodes: Vec<Node> = Vec::new();
        let mut node_of = HashMap::new();
        for (_, p) in order {
            let Some(&place) = at.get(&p) else { continue };
            let found = grid
                .near(place)
                .map(|n| (nodes[n].at.distance(place), n))
                .filter(|(d, _)| *d <= tol)
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let n = match found {
                Some((_, n)) => n,
                None => {
                    nodes.push(Node {
                        at: place,
                        anchor: p,
                    });
                    grid.add(place, nodes.len() - 1);
                    nodes.len() - 1
                }
            };
            node_of.insert(p, n);
        }
        for w in &mut work {
            w.nodes = w
                .ends
                .and_then(|[a, b]| Some([node_of.get(&a).copied()?, node_of.get(&b).copied()?]));
        }
        Self {
            tol,
            fixed,
            work,
            nodes,
            node_of,
            at,
            changes: Vec::new(),
            mirror,
            onto_mirror,
        }
    }

    fn place(&self, point: EntityId) -> DVec2 {
        self.at.get(&point).copied().unwrap_or(DVec2::NAN)
    }

    fn node(&self, point: EntityId) -> Option<usize> {
        self.node_of.get(&point).copied()
    }

    /// May be changed or taken away.
    fn free(&self, i: usize) -> bool {
        self.work[i].alive && !self.work[i].held
    }

    // ----- Curves with no length -------------------------------------------------------------

    fn degenerate(&mut self) {
        let tol = self.tol;
        for i in 0..self.work.len() {
            if !self.free(i) {
                continue;
            }
            let w = &self.work[i];
            let one_place = w.nodes.is_some_and(|[a, b]| a == b);
            let length = match w.shape {
                Shape::Line { a, b } if one_place => a.distance(b),
                Shape::Arc { radius, sweep, .. } if one_place => radius * sweep,
                Shape::Bezier { p } if one_place => {
                    p.iter().map(|q| q.distance(p[0])).fold(0.0, f64::max)
                }
                Shape::Circle { radius, .. } => radius,
                _ => continue,
            };
            if length <= tol {
                self.changes.push(Change {
                    pass: Pass::Degenerate,
                    removed: vec![w.id],
                    keep: None,
                    becomes: None,
                    moved: length,
                    sag: 0.0,
                });
                self.work[i].alive = false;
            }
        }
    }

    // ----- Curves drawn twice ----------------------------------------------------------------

    /// How far apart two curves of one kind are, if they are the same curve within the
    /// tolerance.
    fn same(&self, a: &Shape, b: &Shape) -> Option<f64> {
        let tol = self.tol;
        let within = |d: f64| (d <= tol).then_some(d);
        match (*a, *b) {
            (Shape::Line { a: p, b: q }, Shape::Line { a: r, b: s }) => {
                let along = p.distance(r).max(q.distance(s));
                let back = p.distance(s).max(q.distance(r));
                within(along.min(back))
            }
            (
                Shape::Circle { center, radius },
                Shape::Circle {
                    center: c2,
                    radius: r2,
                },
            ) => within(center.distance(c2) + (radius - r2).abs()),
            (
                Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                },
                Shape::Arc {
                    center: c2,
                    radius: r2,
                    start: s2,
                    sweep: w2,
                },
            ) => {
                let turn = angle_apart(start, s2).max((sweep - w2).abs()) * radius.max(r2);
                within(center.distance(c2) + (radius - r2).abs() + turn)
            }
            (Shape::Bezier { p }, Shape::Bezier { p: q }) => {
                let d = |i: usize, j: usize| p[i].distance(q[j]);
                let along = (0..4).map(|i| d(i, i)).fold(0.0, f64::max);
                let back = (0..4).map(|i| d(i, 3 - i)).fold(0.0, f64::max);
                within(along.min(back))
            }
            (
                Shape::Ellipse {
                    center,
                    major,
                    minor,
                    start,
                    sweep,
                },
                Shape::Ellipse {
                    center: c2,
                    major: m2,
                    minor: n2,
                    start: s2,
                    sweep: w2,
                },
            ) => {
                let size = major.length().max(minor.abs());
                let turn = if sweep >= TAU && w2 >= TAU {
                    0.0
                } else {
                    angle_apart(start, s2).max((sweep - w2).abs()) * size
                };
                within(center.distance(c2) + major.distance(m2) + (minor - n2).abs() + turn)
            }
            _ => None,
        }
    }

    fn duplicates(&mut self) {
        // Curves that could be the same share a place: an end, or a centre.
        let mut grid = Grid::new(self.tol);
        let spot = |w: &Work| match w.shape {
            Shape::Line { a, b } => Some(if (a.x, a.y) <= (b.x, b.y) { a } else { b }),
            Shape::Bezier { p } => Some(if (p[0].x, p[0].y) <= (p[3].x, p[3].y) {
                p[0]
            } else {
                p[3]
            }),
            Shape::Circle { center, .. }
            | Shape::Arc { center, .. }
            | Shape::Ellipse { center, .. } => Some(center),
            Shape::Point(_) => None,
        };
        // Held curves first (they stay), then the earliest made.
        let mut order: Vec<usize> = (0..self.work.len())
            .filter(|&i| self.work[i].alive)
            .collect();
        order.sort_by_key(|&i| (!self.work[i].held, self.work[i].id));
        for i in order {
            let Some(place) = spot(&self.work[i]) else {
                continue;
            };
            let found = if self.work[i].held {
                None
            } else {
                // (A line or Bézier drawn the other way starts at its far end: both ends
                // are looked round.)
                let far = match self.work[i].shape {
                    Shape::Line { a, b } => Some(if place == a { b } else { a }),
                    Shape::Bezier { p } => Some(if place == p[0] { p[3] } else { p[0] }),
                    _ => None,
                };
                grid.near(place)
                    .chain(far.into_iter().flat_map(|f| grid.near(f)))
                    .filter(|&j| self.work[j].class == self.work[i].class)
                    .filter_map(|j| {
                        self.same(&self.work[i].shape, &self.work[j].shape)
                            .map(|d| (d, self.work[j].id))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            };
            match found {
                Some((moved, keep)) => {
                    self.changes.push(Change {
                        pass: Pass::Duplicates,
                        removed: vec![self.work[i].id],
                        keep: Some(keep),
                        becomes: None,
                        moved,
                        sag: 0.0,
                    });
                    self.work[i].alive = false;
                }
                None => grid.add(place, i),
            }
        }
    }

    // ----- Lines along each other ------------------------------------------------------------

    fn lines(&mut self, overlaps: bool, join: bool) {
        let tol = self.tol;
        let half = tol / 2.0;
        let lines: Vec<usize> = (0..self.work.len())
            .filter(|&i| self.free(i) && matches!(self.work[i].shape, Shape::Line { .. }))
            .filter(|&i| self.work[i].nodes.is_some())
            .collect();
        if lines.len() < 2 {
            return;
        }
        let index = BoxIndex::new(lines.iter().map(|&i| self.work[i].shape.bounds()));
        let length = |w: &Work| match w.shape {
            Shape::Line { a, b } => a.distance(b),
            _ => 0.0,
        };
        // The longest first: its direction is the truest.
        let mut order = lines.clone();
        order.sort_by(|&i, &j| {
            length(&self.work[j])
                .total_cmp(&length(&self.work[i]))
                .then(self.work[i].id.cmp(&self.work[j].id))
        });
        // The base each line was taken into.
        let mut member_of = vec![usize::MAX; self.work.len()];
        for base in order {
            if !self.work[base].alive {
                continue;
            }
            let (Shape::Line { a, b }, Some(ends), Some(nodes)) = (
                self.work[base].shape,
                self.work[base].ends,
                self.work[base].nodes,
            ) else {
                continue;
            };
            let len = a.distance(b);
            if len <= tol {
                continue;
            }
            let u = (b - a) / len;
            // The stretch so far, along `u` from `a`, and the point and node at each end.
            let (mut lo, mut hi) = (0.0, len);
            let (mut lo_end, mut hi_end) = ((ends[0], nodes[0]), (ends[1], nodes[1]));
            let mut members: Vec<usize> = Vec::new();
            let mut any_overlap = false;
            // The stretches still to look round for lines: the base's own, then each part
            // the stretch grows by (so a line in thousands of pieces is gone along once,
            // not once a piece).
            let mut spans = vec![(lo, hi)];
            while let Some((from, to)) = spans.pop() {
                let mut reach = Bounds::EMPTY;
                reach.include(a + u * from - DVec2::splat(tol));
                reach.include(a + u * from + DVec2::splat(tol));
                reach.include(a + u * to - DVec2::splat(tol));
                reach.include(a + u * to + DVec2::splat(tol));
                for c in index.near(&reach).into_iter().map(|k| lines[k]) {
                    if c == base || !self.work[c].alive || member_of[c] == base {
                        continue;
                    }
                    let w = &self.work[c];
                    let (Shape::Line { a: r, b: s }, Some(c_ends), Some(c_nodes)) =
                        (w.shape, w.ends, w.nodes)
                    else {
                        continue;
                    };
                    if w.class != self.work[base].class
                        || u.perp_dot(r - a).abs() > half
                        || u.perp_dot(s - a).abs() > half
                    {
                        continue;
                    }
                    let (t0, t1) = ((r - a).dot(u), (s - a).dot(u));
                    // Its ends in order along `u`.
                    let (near, far) = if t0 <= t1 {
                        ((t0, c_ends[0], c_nodes[0]), (t1, c_ends[1], c_nodes[1]))
                    } else {
                        ((t1, c_ends[1], c_nodes[1]), (t0, c_ends[0], c_nodes[0]))
                    };
                    let shared = far.0.min(hi) - near.0.max(lo);
                    let overlap = shared > tol;
                    // Carries on from an end: starts where the stretch ends, or ends where
                    // it starts.
                    let carries = shared >= -tol
                        && ((near.2 == hi_end.1 && far.0 > hi)
                            || (far.2 == lo_end.1 && near.0 < lo));
                    if !((overlap && overlaps) || (!overlap && carries && join)) {
                        continue;
                    }
                    any_overlap |= overlap;
                    members.push(c);
                    member_of[c] = base;
                    if near.0 < lo {
                        spans.push((near.0, lo));
                        lo = near.0;
                        lo_end = (near.1, near.2);
                    }
                    if far.0 > hi {
                        spans.push((hi, far.0));
                        hi = far.0;
                        hi_end = (far.1, far.2);
                    }
                }
            }
            if members.is_empty() {
                continue;
            }
            let (p, q) = (self.place(lo_end.0), self.place(hi_end.0));
            if !more(p.distance(q), tol) || lo_end.0 == hi_end.0 {
                continue;
            }
            let off = |x: DVec2| distance_to_segment(x, p, q);
            let mut moved = off(a).max(off(b));
            for &m in &members {
                if let Shape::Line { a: r, b: s } = self.work[m].shape {
                    moved = moved.max(off(r)).max(off(s));
                }
            }
            if moved > tol {
                continue;
            }
            let shape = Shape::Line { a: p, b: q };
            let new_ends = [lo_end.0, hi_end.0];
            self.changes.push(Change {
                pass: if any_overlap {
                    Pass::Overlaps
                } else {
                    Pass::Join
                },
                removed: members.iter().map(|&m| self.work[m].id).collect(),
                keep: Some(self.work[base].id),
                becomes: (new_ends != ends).then_some(Becomes {
                    shape,
                    ends: Some(new_ends),
                }),
                moved,
                sag: 0.0,
            });
            for m in members {
                self.work[m].alive = false;
            }
            let w = &mut self.work[base];
            w.shape = shape;
            w.ends = Some(new_ends);
            w.nodes = Some([lo_end.1, hi_end.1]);
        }
    }

    // ----- Segments round a circle -----------------------------------------------------------

    fn arcs(&mut self, options: &Options) {
        for (chain, closed) in self.line_chains() {
            if chain.len() >= MIN_SEGMENTS {
                self.chain_arcs(&chain, closed, options);
            }
        }
    }

    fn curves(&mut self, options: &Options) {
        let mut runs: Vec<ChainRuns> = self
            .line_chains()
            .iter()
            .filter_map(|(chain, closed)| self.chain_curves(chain, *closed, options))
            .collect();
        if let Some(mirror) = self.mirror {
            self.twin_curves(&mut runs, mirror);
        }
        for run in runs {
            self.apply_curves(run);
        }
    }

    /// Make what a run of segments becomes the same as what its twin on the other side of
    /// `mirror` becomes: the curves found on the side the line is below (or left of) are
    /// given, seen in the line, to the corners that are theirs seen in the line, in place
    /// of whatever was found for those; then what is left on the other side likewise. A
    /// curve that goes across the line is made the same on both sides of it.
    fn twin_curves(&self, runs: &mut [ChainRuns], mirror: Mirror) {
        let tol = self.tol;
        // Every corner of every chain, by place.
        let mut grid = Grid::new(tol);
        let mut corners: Vec<(usize, usize, DVec2)> = Vec::new();
        for (c, run) in runs.iter().enumerate() {
            for (k, v) in run.v.iter().enumerate() {
                grid.add(*v, corners.len());
                corners.push((c, k, *v));
            }
        }
        let corner_at = |p: DVec2| -> Vec<(usize, usize)> {
            grid.near(p)
                .filter(|&i| corners[i].2.distance(p) <= tol)
                .map(|i| (corners[i].0, corners[i].1))
                .collect()
        };
        let seen = |piece: &Piece| -> Piece {
            match piece {
                Piece::Arc(run, left) => Piece::Arc(
                    Run {
                        center: mirror.of(run.center),
                        ..*run
                    },
                    !left,
                ),
                Piece::Bezier(fit) => Piece::Bezier(Fit {
                    p: fit.p.map(|q| mirror.of(q)),
                    ..*fit
                }),
            }
        };
        for side in [1.0, -1.0] {
            // The curves on this side, with where their twins would be.
            let mut wanted: Vec<(usize, usize, usize, Piece)> = Vec::new();
            for (c, run) in runs.iter().enumerate() {
                for (x, y, piece) in &run.found {
                    let off = |k: usize| mirror.off(run.v[k]) * side;
                    let (lo, hi) = (*x..=*y).fold((f64::MAX, f64::MIN), |(lo, hi), k| {
                        (lo.min(off(k)), hi.max(off(k)))
                    });
                    // (Across the line: its own twin, dealt with below.)
                    if lo < -tol || hi <= tol {
                        continue;
                    }
                    let (from, to) = (mirror.of(run.v[*x]), mirror.of(run.v[*y]));
                    for (c2, k0) in corner_at(from) {
                        for (c3, k1) in corner_at(to) {
                            let (a, b) = (k0.min(k1), k0.max(k1));
                            if c2 != c3 || b - a != y - x || (c2 == c && a == *x) {
                                continue;
                            }
                            // Corner for corner.
                            let twin = |i: usize| if k0 < k1 { k0 + i } else { k0 - i };
                            let same = (0..=y - x).all(|i| {
                                runs[c2].v[twin(i)].distance(mirror.of(run.v[x + i])) <= tol
                            });
                            if same {
                                let mut piece = seen(piece);
                                if k0 > k1 {
                                    piece.turn_round();
                                }
                                wanted.push((c2, a, b, piece));
                            }
                        }
                    }
                }
            }
            for (c, a, b, mut piece) in wanted {
                let run = &mut runs[c];
                // (On the corners that are there, a hair off where the twin's are seen.)
                piece.between(run.v[a], run.v[b]);
                // (Already given by the other side.)
                if run.twinned.iter().any(|(x, y)| *x < b && a < *y) {
                    continue;
                }
                run.found.retain(|(x, y, _)| !(*x < b && a < *y));
                run.found.push((a, b, piece));
                run.twinned.push((a, b));
            }
        }
        // A curve across the line, the same on both sides of it.
        for run in runs.iter_mut() {
            for (x, y, piece) in &mut run.found {
                let (from, to) = (run.v[*x], run.v[*y]);
                if mirror.of(from).distance(to) > tol {
                    continue;
                }
                if let Piece::Bezier(fit) = piece {
                    let h = (fit.p[1] + mirror.of(fit.p[2])) / 2.0;
                    fit.p[1] = h;
                    fit.p[2] = mirror.of(h);
                }
            }
        }
        for run in runs.iter_mut() {
            run.found.sort_by_key(|f| f.0);
        }
    }

    /// A corner between two lines that has no twin on the other side of `mirror`, where the
    /// line between their far ends is its own twin or has one: the edge was drawn bent on
    /// one side only, and becomes the one line it is on the other. The corner may be up to
    /// [`LONE_CORNER`] tolerances off that line.
    fn lone_corners(&mut self, mirror: Mirror) {
        let tol = self.tol;
        let mut ends_at = vec![0u32; self.nodes.len()];
        let mut lines_at: Vec<[Option<usize>; 2]> = vec![[None; 2]; self.nodes.len()];
        let mut grid = Grid::new(tol);
        for (i, w) in self.work.iter().enumerate() {
            let (true, Some(nodes)) = (w.alive, w.nodes) else {
                continue;
            };
            for n in nodes {
                if ends_at[n] == 0 {
                    grid.add(self.nodes[n].at, n);
                }
                ends_at[n] += 1;
                if chains(w)
                    && let Some(slot) = lines_at[n].iter_mut().find(|s| s.is_none())
                {
                    *slot = Some(i);
                }
            }
        }
        // The lines there are, by the nodes they end at.
        let mut between: HashSet<(usize, usize)> = HashSet::new();
        for w in self.work.iter().filter(|w| chains(w)) {
            if let Some([a, b]) = w.nodes {
                between.insert((a.min(b), a.max(b)));
            }
        }
        for n in 0..self.nodes.len() {
            let (2, [Some(i), Some(j)]) = (ends_at[n], lines_at[n]) else {
                continue;
            };
            if i == j
                || !self.work[i].alive
                || !self.work[j].alive
                || self.work[i].class != self.work[j].class
            {
                continue;
            }
            let at = self.nodes[n].at;
            let seen = mirror.of(at);
            if grid
                .near(seen)
                .any(|m| self.nodes[m].at.distance(seen) <= tol)
            {
                continue;
            }
            // Each line's far end: its point and node.
            let far = |k: usize| -> Option<(EntityId, usize)> {
                let (ends, nodes) = (self.work[k].ends?, self.work[k].nodes?);
                let e = usize::from(nodes[0] == n);
                (nodes[e] != n).then_some((ends[e], nodes[e]))
            };
            let (Some((p, pn)), Some((q, qn))) = (far(i), far(j)) else {
                continue;
            };
            let (a, b) = (self.place(p), self.place(q));
            let off = distance_to_segment(at, a, b);
            let node_at = |x: DVec2| {
                grid.near(x)
                    .filter(|&m| ends_at[m] > 0 && self.nodes[m].at.distance(x) <= tol)
                    .min_by(|&l, &r| {
                        let d = |m: usize| self.nodes[m].at.distance(x);
                        d(l).total_cmp(&d(r)).then(l.cmp(&r))
                    })
            };
            let twinned = mirror.of(a).distance(b) <= tol
                || node_at(mirror.of(a))
                    .zip(node_at(mirror.of(b)))
                    .is_some_and(|(x, y)| between.contains(&(x.min(y), x.max(y))));
            if pn == qn || !twinned || off > LONE_CORNER * tol {
                continue;
            }
            between.insert((pn.min(qn), pn.max(qn)));
            let shape = Shape::Line { a, b };
            self.changes.push(Change {
                pass: Pass::Join,
                removed: vec![self.work[j].id],
                keep: Some(self.work[i].id),
                becomes: Some(Becomes {
                    shape,
                    ends: Some([p, q]),
                }),
                moved: off,
                sag: 0.0,
            });
            self.work[j].alive = false;
            let w = &mut self.work[i];
            w.shape = shape;
            w.ends = Some([p, q]);
            w.nodes = Some([pn, qn]);
            // (Its neighbours' corners are as they were: only this one is gone.)
            ends_at[n] = 0;
            for m in [pn, qn] {
                for slot in lines_at[m].iter_mut().filter(|s| **s == Some(j)) {
                    *slot = Some(i);
                }
            }
        }
    }

    /// Whether any chain of lines long enough to be a curve has a corner gentle enough to
    /// be one's: if none has, there are no curves to find, and nothing to put off for them.
    fn has_gentle_corners(&self, options: &Options) -> bool {
        let most = options.max_turn * COARSE;
        self.line_chains().iter().any(|(chain, _)| {
            chain.len() >= MIN_CURVE_SEGMENTS.min(MIN_SEGMENTS)
                && self.sides(chain).is_some_and(|sides| {
                    sides.windows(2).any(|w| {
                        let t = turn(w[0][0].1, w[1][0].1, w[1][1].1).abs();
                        t > 0.0 && t <= most
                    })
                })
        })
    }

    /// The chains of lines that may be changed, each line with whether it runs backwards
    /// along its chain, and whether the chain comes round to where it began. A chain goes on
    /// through an end where just two lines end, alike.
    fn line_chains(&self) -> Vec<(Vec<(usize, bool)>, bool)> {
        let mut found = Vec::new();
        // How many curves end at each node, and the (first two) free lines among them.
        let mut ends_at = vec![0u32; self.nodes.len()];
        let mut lines_at: Vec<[Option<usize>; 2]> = vec![[None; 2]; self.nodes.len()];
        for (i, w) in self.work.iter().enumerate() {
            let (true, Some(nodes)) = (w.alive, w.nodes) else {
                continue;
            };
            let chains = chains(w);
            for n in nodes {
                ends_at[n] += 1;
                if chains && let Some(slot) = lines_at[n].iter_mut().find(|s| s.is_none()) {
                    *slot = Some(i);
                }
            }
        }
        // The line a chain goes on to from line `i` through node `n`: where just the two
        // end, alike.
        let next = |work: &[Work], i: usize, n: usize| -> Option<usize> {
            if ends_at[n] != 2 {
                return None;
            }
            let [Some(x), Some(y)] = lines_at[n] else {
                return None;
            };
            let other = if x == i { y } else { x };
            (other != i && work[other].class == work[i].class).then_some(other)
        };
        let mut seen = vec![false; self.work.len()];
        for first in 0..self.work.len() {
            if seen[first] || !chains(&self.work[first]) {
                continue;
            }
            // Back to where the chain starts (or round to `first` again: a loop).
            let (mut i, mut node) = (first, node_at(&self.work, first, 0));
            let mut closed = false;
            let mut steps = 0;
            while let Some(n) = node
                && let Some(prev) = next(&self.work, i, n)
            {
                if prev == first {
                    closed = true;
                    break;
                }
                steps += 1;
                if steps > self.work.len() {
                    break;
                }
                node = other_node(&self.work, prev, n);
                i = prev;
            }
            // Forward from there: each line, and whether it runs backwards along the chain.
            let start = if closed { first } else { i };
            let mut chain: Vec<(usize, bool)> = Vec::new();
            let mut enter = if closed {
                node_at(&self.work, first, 0)
            } else {
                node
            };
            let mut cur = Some(start);
            while let (Some(c), Some(n)) = (cur, enter) {
                if seen[c] {
                    break;
                }
                seen[c] = true;
                let flipped = node_at(&self.work, c, 0) != Some(n);
                chain.push((c, flipped));
                let Some(leave) = other_node(&self.work, c, n) else {
                    break;
                };
                cur = next(&self.work, c, leave);
                enter = Some(leave);
            }
            found.push((chain, closed));
        }
        found
    }

    /// Each line's start and end along `chain`: the point and where it is.
    fn sides(&self, chain: &[(usize, bool)]) -> Option<Vec<[(EntityId, DVec2); 2]>> {
        let along = |&(i, flipped): &(usize, bool)| -> Option<[(EntityId, DVec2); 2]> {
            let (Shape::Line { a, b }, Some([p, q])) = (self.work[i].shape, self.work[i].ends)
            else {
                return None;
            };
            Some(if flipped {
                [(q, b), (p, a)]
            } else {
                [(p, a), (q, b)]
            })
        };
        chain.iter().map(along).collect()
    }

    /// Turn the runs of `chain` that go round a circle into arcs (the whole of a closed
    /// one, into a circle).
    fn chain_arcs(&mut self, chain: &[(usize, bool)], closed: bool, options: &Options) {
        let (max_turn, min_sweep) = (options.max_turn, options.min_sweep);
        let tol = self.tol;
        let Some(sides) = self.sides(chain) else {
            return;
        };
        let mut chain: Vec<(usize, bool)> = chain.to_vec();
        let mut sides = sides;
        // Round to where it began: a loop, or a chain that something else ends on at one
        // corner (a circle with a line to it).
        let ring = closed
            || sides.first().zip(sides.last()).is_some_and(|(f, l)| {
                self.node(f[0].0).is_some() && self.node(f[0].0) == self.node(l[1].0)
            });
        if ring {
            let all: Vec<DVec2> = sides.iter().map(|s| s[0].1).collect();
            let n = all.len();
            // Every corner turns the same way, gently.
            let turn_at = |k: usize| turn(all[(k + n - 1) % n], all[k], all[(k + 1) % n]);
            let first = turn_at(0);
            let turns_ok = (0..n).all(|k| {
                let t = turn_at(k);
                t.abs() <= max_turn && t * first > 0.0
            });
            if turns_ok
                && let Some((center, radius)) = fit_circle(&all)
                && let moved = off_circle(&all, center, radius)
                && moved <= tol
                && radius > tol
            {
                let longest = (0..n)
                    .map(|k| all[k].distance(all[(k + 1) % n]))
                    .fold(0.0, f64::max);
                let keep = chain[0].0;
                self.changes.push(Change {
                    pass: Pass::Arcs,
                    removed: chain[1..].iter().map(|&(i, _)| self.work[i].id).collect(),
                    keep: Some(self.work[keep].id),
                    becomes: Some(Becomes {
                        shape: Shape::Circle { center, radius },
                        ends: None,
                    }),
                    moved,
                    sag: sagitta(radius, longest),
                });
                for &(i, _) in &chain[1..] {
                    self.work[i].alive = false;
                }
                let w = &mut self.work[keep];
                w.slack = sagitta(radius, longest);
                w.shape = Shape::Circle { center, radius };
                w.ends = None;
                w.nodes = None;
                return;
            }
            // Not one circle: gone round from the end of its longest side, which is the
            // likeliest to be straight (a slot's, a rounded rectangle's), so that no arc is
            // cut in two by where the walk happened to start.
            let longest = (0..n)
                .max_by(|&i, &j| {
                    let len = |k: usize| all[k].distance(all[(k + 1) % n]);
                    len(i).total_cmp(&len(j)).then(j.cmp(&i))
                })
                .unwrap_or(0);
            if closed {
                chain.rotate_left((longest + 1) % n);
                sides.rotate_left((longest + 1) % n);
            }
        }
        // The corners in order: a chain of n lines has n + 1.
        let mut v: Vec<DVec2> = sides.iter().map(|s| s[0].1).collect();
        if let Some(last) = sides.last() {
            v.push(last[1].1);
        }
        let n = sides.len();
        let len: Vec<f64> = v.windows(2).map(|w| w[0].distance(w[1])).collect();
        let point = |k: usize| {
            if k == n {
                sides[n - 1][1].0
            } else {
                sides[k][0].0
            }
        };
        // Runs made into arcs: the segments `x..y`, and the arc.
        let mut found: Vec<(usize, usize, bool, Run)> = Vec::new();
        // The first segment no arc has taken.
        let mut unused = 0;
        let mut s = 0;
        while s + MIN_SEGMENTS <= n {
            // As far as the corners keep turning one way, gently.
            let mut e = s + 1;
            let mut sign = 0.0;
            while e < n {
                let t = turn(v[e - 1], v[e], v[e + 1]);
                if t == 0.0 || t.abs() > max_turn || t * sign < 0.0 {
                    break;
                }
                sign = t;
                e += 1;
            }
            // Within that, each stretch of segments of one length, with a shorter one
            // before or after it (what was left over when the arc was cut up). All of it
            // is one arc or none of it is: a part that fits where the whole doesn't is no
            // sign of an arc, only of corners rounded off a curve.
            let mut a = s;
            while a < e {
                let mut b = a + 1;
                while b < e && (len[b] - len[a]).abs() <= 2.0 * tol {
                    b += 1;
                }
                let before = a > unused.max(s) && len[a - 1] < len[a];
                let after = b < e && len[b] < len[a];
                let tries = [
                    (before, after),
                    (before, false),
                    (false, after),
                    (false, false),
                ];
                let run = tries
                    .into_iter()
                    .filter(|&(l, r)| (!l || before) && (!r || after))
                    .map(|(l, r)| (a - usize::from(l), b + usize::from(r)))
                    .filter(|&(x, y)| y - x >= MIN_SEGMENTS)
                    .find_map(|(x, y)| Some((x, y, arc_fit(&v[x..=y], min_sweep, tol)?)));
                match run {
                    Some((x, y, run)) => {
                        found.push((x, y, sign > 0.0, run));
                        unused = y;
                        a = y;
                    }
                    None => a = b,
                }
            }
            s = e;
        }
        // With smooth curves looked for too, only a run that ends where the curve it is part
        // of does is taken here: at a corner, or at a side much longer than its own. (A few
        // segments of any smooth curve, alike in length by chance, are near enough to some
        // circle within a wide tolerance; the whole curve is then made a patchwork of.)
        if options.curves {
            let ends_there = |k: usize| {
                k == 0
                    || k == n
                    || turn(v[k - 1], v[k], v[k + 1]).abs() > max_turn
                    || len[k - 1].max(len[k]) > LONG_SIDE * len[k - 1].min(len[k])
            };
            found.retain(|(x, y, ..)| ends_there(*x) && ends_there(*y));
        }
        for (x, y, left, run) in found {
            // Counter-clockwise from `from` to `to`.
            let (from, to) = if left { (x, y) } else { (y, x) };
            let start = (v[from] - run.center).to_angle();
            let sweep = ((v[to] - run.center).to_angle() - start).rem_euclid(TAU);
            let shape = Shape::Arc {
                center: run.center,
                radius: run.radius,
                start,
                sweep,
            };
            let new_ends = [point(from), point(to)];
            let keep = chain[x].0;
            self.changes.push(Change {
                pass: Pass::Arcs,
                removed: chain[x + 1..y]
                    .iter()
                    .map(|&(i, _)| self.work[i].id)
                    .collect(),
                keep: Some(self.work[keep].id),
                becomes: Some(Becomes {
                    shape,
                    ends: Some(new_ends),
                }),
                moved: run.moved,
                sag: run.sag,
            });
            for &(i, _) in &chain[x + 1..y] {
                self.work[i].alive = false;
            }
            let nodes = [self.node(new_ends[0]), self.node(new_ends[1])];
            let w = &mut self.work[keep];
            w.slack = run.sag;
            w.shape = shape;
            w.ends = Some(new_ends);
            w.nodes = match nodes {
                [Some(a), Some(b)] => Some([a, b]),
                _ => None,
            };
        }
    }

    /// Turn the runs of `chain` that go along a smooth curve into an arc or into Béziers
    /// (see the module).
    fn chain_curves(
        &self,
        chain: &[(usize, bool)],
        closed: bool,
        options: &Options,
    ) -> Option<ChainRuns> {
        let max_turn = options.max_turn;
        let tol = self.tol;
        let mut sides = self.sides(chain)?;
        let mut chain: Vec<(usize, bool)> = chain.to_vec();
        let n = sides.len();
        if closed {
            // Gone round from its sharpest corner (or, smooth all round, from the end of
            // its longest side), so that no curve is cut in two by where the walk began.
            let at = |k: usize| sides[k % n][0].1;
            let score = |k: usize| {
                let t = turn(at(k + n - 1), at(k), at(k + 1)).abs();
                let len = at(k + n - 1).distance(at(k));
                (t > max_turn, if t > max_turn { t } else { len })
            };
            let first = (0..n)
                .max_by(|&i, &j| {
                    let (a, b) = (score(i), score(j));
                    a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(j.cmp(&i))
                })
                .unwrap_or(0);
            chain.rotate_left(first);
            sides.rotate_left(first);
        }
        // The corners in order: a chain of n lines has n + 1.
        let mut v: Vec<DVec2> = sides.iter().map(|s| s[0].1).collect();
        v.push(sides[n - 1][1].1);
        let point = |k: usize| {
            if k == n {
                sides[n - 1][1].0
            } else {
                sides[k][0].0
            }
        };
        let len: Vec<f64> = v.windows(2).map(|w| w[0].distance(w[1])).collect();
        // The turn at each corner (at the first and last, across the seam of a loop).
        let turn_at = |k: usize| -> Option<f64> {
            if k > 0 && k < n {
                Some(turn(v[k - 1], v[k], v[k + 1]))
            } else if closed {
                Some(turn(v[n - 1], v[0], v[1]))
            } else {
                None
            }
        };
        let side = |i: isize| -> Option<usize> {
            if (0..n as isize).contains(&i) {
                Some(i as usize)
            } else if closed {
                Some(i.rem_euclid(n as isize) as usize)
            } else {
                None
            }
        };
        // A run ends at a sharp corner, and between two sides one of which is much the
        // longer: that one is a straight line the curve runs into, no part of it. (But for
        // a short side at the very end of a run: what was left over when the curve was cut
        // up.)
        let sharp: Vec<bool> = (0..=n)
            .map(|k| turn_at(k).is_none_or(|t| t.abs() > max_turn))
            .collect();
        // A corner on the line the drawing is the same on both sides of ends a run too: each
        // half is then made of its own corners, which are the other's seen in the line, and
        // the halves come out the same.
        let on_mirror = |k: usize| self.mirror.is_some_and(|m| m.off(v[k]).abs() <= tol);
        let breaks: Vec<bool> = (0..=n)
            .map(|k| {
                if sharp[k] || k == 0 || k == n || on_mirror(k) {
                    return true;
                }
                let (before, after) = (len[k - 1], len[k]);
                let left_over = if before < after {
                    sharp[k - 1]
                } else {
                    sharp[k + 1]
                };
                // (One short side between long ones is a curve drawn unevenly, not a
                // curve's fine segments: the side beyond the short one is short too where
                // a straight line runs into a curve.)
                let long = before.max(after);
                let beyond = if before < after {
                    k.checked_sub(2).map(|j| len[j])
                } else {
                    len.get(k + 1).copied()
                };
                let fine = beyond.is_none_or(|l| long > LONG_SIDE * l);
                long > LONG_SIDE * before.min(after) && !left_over && fine
            })
            .collect();
        let mut found: Vec<(usize, usize, Piece)> = Vec::new();
        // An arc drawn coarsely (a half circle in six segments): corners that turn more
        // than a curve's may, but all alike, between segments of one length, on one circle.
        // (Not all the way round: that is a polygon.)
        let coarse = |k: usize| {
            turn_at(k)
                .filter(|t| t.abs() > max_turn && t.abs() <= COARSE * max_turn)
                .filter(|_| k > 0 && k < n)
        };
        let mut taken = vec![false; n];
        let mut k = 1;
        while k < n {
            let Some(first) = coarse(k) else {
                k += 1;
                continue;
            };
            let from = k;
            while k < n && coarse(k).is_some_and(|t| t * first > 0.0) {
                k += 1;
            }
            // The corners `from..k` turn so; the segments between them, and one more at
            // each end where it is no longer than they are (else it is a line the arc
            // runs into).
            if k - from < MIN_SEGMENTS - 1 {
                continue;
            }
            let alike = |values: &mut dyn Iterator<Item = f64>| {
                let (lo, hi) = values.fold((f64::MAX, 0.0_f64), |(lo, hi), x| {
                    (lo.min(x.abs()), hi.max(x.abs()))
                });
                (hi <= ALIKE * lo).then_some(hi)
            };
            let Some(longest) = alike(&mut len[from..k - 1].iter().copied()) else {
                continue;
            };
            if alike(&mut (from..k).filter_map(turn_at)).is_none() {
                continue;
            }
            let a = if len[from - 1] <= ALIKE * longest {
                from - 1
            } else {
                from
            };
            let b = if len[k - 1] <= ALIKE * longest {
                k
            } else {
                k - 1
            };
            if b - a < MIN_SEGMENTS || (closed && b - a == n) {
                continue;
            }
            if let Some(run) = arc_fit(&v[a..=b], 0.0, tol) {
                found.push((a, b, Piece::Arc(run, first > 0.0)));
                taken[a..b].fill(true);
            }
        }
        let breaks: Vec<bool> = (0..=n)
            .map(|k| breaks[k] || (k > 0 && k < n && taken[k - 1] != taken[k]))
            .collect();
        let mut a = 0;
        while a < n {
            let mut b = a + 1;
            while b < n && !breaks[b] {
                b += 1;
            }
            let run = (a, b);
            a = b;
            let (a, b) = run;
            if b - a < MIN_CURVE_SEGMENTS || taken[a] {
                continue;
            }
            let pts = &v[a..=b];
            // (Straight: left to be joined as the line it is.)
            let chord_off = pts
                .iter()
                .map(|p| distance_to_segment(*p, pts[0], pts[b - a]))
                .fold(0.0, f64::max);
            if chord_off <= tol {
                continue;
            }
            // How far a curve through these corners stands off each side: about what a
            // circle turning as the corners at its ends do would.
            let turns: Vec<f64> = (a..=b)
                .map(|k| {
                    let inner = k > a && k < b;
                    let own = turn_at(k).filter(|t| inner || t.abs() <= max_turn);
                    own.map_or(f64::NAN, f64::abs)
                })
                .collect();
            let allow: Vec<f64> = (0..b - a)
                .map(|i| {
                    let (t0, t1) = (turns[i], turns[i + 1]);
                    let t = match (t0.is_nan(), t1.is_nan()) {
                        (false, false) => (t0 + t1) / 2.0,
                        (true, false) => t1,
                        (false, true) => t0,
                        (true, true) => 0.0,
                    };
                    tol + 1.5 * len[a + i] * t / 8.0
                })
                .collect();
            if let Some(run) = arc_fit(pts, 0.0, tol)
                && len[a..b]
                    .iter()
                    .all(|l| sagitta(run.radius, *l) <= allow[0].max(tol) * 4.0)
                && (b - a >= MIN_SEGMENTS || b - a == n)
            {
                let left = turn(pts[0], pts[1], pts[2]) > 0.0;
                found.push((a, b, Piece::Arc(run, left)));
                continue;
            }
            // The direction the curve starts and ends in: that of the straight side it
            // carries on from, where it does; else what a circle through the first corners
            // has there.
            let lean = |from: usize, to: usize, next: usize, beside: Option<usize>| -> DVec2 {
                let chord = (v[to] - v[from]).normalize_or_zero();
                let bend = turn(v[from], v[to], v[next]);
                let round = DVec2::from_angle(-bend / 2.0).rotate(chord);
                // (Straight across the mirror line, where the curve goes on as its own twin
                // on the other side.)
                let across = beside.zip(self.mirror).and_then(|(j, m)| {
                    let other = if j + 1 == from || j == from {
                        j + 1 + j - from
                    } else {
                        j
                    };
                    let twin = on_mirror(from)
                        && !sharp[from]
                        && other <= n
                        && m.of(v[other]).distance(v[to]) <= tol;
                    let d = if m.level { DVec2::Y } else { DVec2::X };
                    twin.then_some(if d.dot(chord) < 0.0 { -d } else { d })
                });
                if let Some(d) = across {
                    return d;
                }
                let along = beside.map(|j| {
                    let d = (v[j + 1] - v[j]).normalize_or_zero();
                    if d.dot(chord) < 0.0 { -d } else { d }
                });
                match along {
                    Some(d) if d.perp_dot(round).abs() <= bend.abs().sin().abs() => d,
                    _ => round,
                }
            };
            let seam = closed && a == 0 && b == n && !sharp[0];
            let (t1, t2) = if seam {
                let d = (v[1] - v[n - 1]).normalize_or_zero();
                (d, -d)
            } else {
                (
                    lean(a, a + 1, a + 2, side(a as isize - 1)),
                    lean(b, b - 1, b - 2, side(b as isize)),
                )
            };
            let mut pieces: Vec<(usize, usize, Option<Fit>)> = Vec::new();
            fit_cubics(pts, &allow, 0, b - a, t1, t2, tol, &mut pieces);
            let curves = pieces.iter().filter(|p| p.2.is_some()).count();
            let lines: usize = pieces
                .iter()
                .filter(|p| p.2.is_none())
                .map(|p| p.1 - p.0)
                .sum();
            if curves == 0 || (curves + lines) * 2 > b - a {
                continue;
            }
            for (x, y, fit) in pieces {
                if let Some(fit) = fit {
                    found.push((a + x, a + y, Piece::Bezier(fit)));
                }
            }
        }
        let points = (0..=n).map(point).collect();
        Some(ChainRuns {
            chain,
            v,
            points,
            found,
            twinned: Vec::new(),
        })
    }

    /// Make the curves found for a chain.
    fn apply_curves(&mut self, runs: ChainRuns) {
        let ChainRuns {
            chain,
            v,
            points,
            found,
            ..
        } = runs;
        let point = |k: usize| points[k];
        for (x, y, piece) in found {
            let (shape, new_ends, moved, sag) = match piece {
                Piece::Arc(run, left) => {
                    // Counter-clockwise from `from` to `to`.
                    let (from, to) = if left { (x, y) } else { (y, x) };
                    let start = (v[from] - run.center).to_angle();
                    let sweep = ((v[to] - run.center).to_angle() - start).rem_euclid(TAU);
                    let shape = Shape::Arc {
                        center: run.center,
                        radius: run.radius,
                        start,
                        sweep,
                    };
                    (shape, [point(from), point(to)], run.moved, run.sag)
                }
                Piece::Bezier(fit) => (
                    Shape::Bezier { p: fit.p },
                    [point(x), point(y)],
                    fit.moved,
                    fit.sag,
                ),
            };
            let keep = chain[x].0;
            self.changes.push(Change {
                pass: Pass::Curves,
                removed: chain[x + 1..y]
                    .iter()
                    .map(|&(i, _)| self.work[i].id)
                    .collect(),
                keep: Some(self.work[keep].id),
                becomes: Some(Becomes {
                    shape,
                    ends: Some(new_ends),
                }),
                moved,
                sag,
            });
            for &(i, _) in &chain[x + 1..y] {
                self.work[i].alive = false;
            }
            let nodes = [self.node(new_ends[0]), self.node(new_ends[1])];
            let w = &mut self.work[keep];
            w.slack = sag;
            w.shape = shape;
            w.ends = Some(new_ends);
            w.nodes = match nodes {
                [Some(a), Some(b)] => Some([a, b]),
                _ => None,
            };
        }
    }

    // ----- Joints nearly smooth --------------------------------------------------------------

    /// Where two curves meet (and nothing else ends) turning by no more than
    /// [`SMOOTH_MOST`], make them meet smoothly, if that moves nothing farther than the
    /// tolerance:
    /// - an arc between two lines becomes the arc that touches both (a fillet), its ends
    ///   moved along the lines to where it does;
    /// - an arc that meets a line at one end only is made to leave along that line, round
    ///   a new centre, through the same two ends, unless it is smooth at its other end;
    /// - an arc that no arc does that for within the tolerance (between two lines at unequal
    ///   angles, or smooth at its other end) becomes a Bézier through the same two ends
    ///   that leaves along the line, or as the arc did, at each;
    /// - a Bézier's handle is turned to carry on from the line, arc or Bézier it meets.
    ///
    /// Lines are never turned. The ends moved along a line are given back as snaps.
    fn smooth(&mut self) -> Vec<Snap> {
        let tol = self.tol;
        // The ends at each node: the curve, and which of its ends.
        let mut at_node: Vec<Vec<(usize, usize)>> = vec![Vec::new(); self.nodes.len()];
        for (i, w) in self.work.iter().enumerate().filter(|(_, w)| w.alive) {
            for (e, n) in w.nodes.into_iter().flatten().enumerate() {
                at_node[n].push((i, e));
            }
        }
        // The other curve at the node end `e` of curve `i` is at, where just the two meet,
        // alike, and both may be changed; with the turn between them there.
        let partner = |work: &[Work], i: usize, e: usize| -> Option<(usize, usize, f64)> {
            let n = work[i].nodes?[e];
            let [x, y] = at_node[n][..] else { return None };
            let (j, f) = if x == (i, e) { y } else { x };
            let (a, b) = (&work[i], &work[j]);
            if j == i || !a.alive || !b.alive || a.held || b.held || a.class != b.class {
                return None;
            }
            let (da, db) = (leaving(&a.shape, e)?, leaving(&b.shape, f)?);
            let turn = da.dot(-db).clamp(-1.0, 1.0).acos();
            Some((j, f, turn))
        };
        let gentle = |turn: f64| turn > 1e-6 && turn <= SMOOTH_MOST;
        let mut snaps: Vec<Snap> = Vec::new();
        let mut done: HashSet<usize> = HashSet::new();
        // Arcs first: the Béziers then carry on from them as they have become.
        for i in 0..self.work.len() {
            let Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } = self.work[i].shape
            else {
                continue;
            };
            if !self.free(i) {
                continue;
            }
            let Some(ends) = self.work[i].ends else {
                continue;
            };
            let on = |a: f64| center + DVec2::from_angle(a) * radius;
            let (s, e) = (on(start), on(start + sweep));
            let middle = on(start + sweep / 2.0);
            // The line at each end, where the arc is to carry on from one: the way it
            // runs into the arc.
            let line_at = |end: usize| -> Option<DVec2> {
                let (j, f, turn) = partner(&self.work, i, end)?;
                (gentle(turn) && matches!(self.work[j].shape, Shape::Line { .. }))
                    .then(|| leaving(&self.work[j].shape, f))
                    .flatten()
            };
            let (into_s, into_e) = (line_at(0), line_at(1));
            // Whether the arc already carries on smoothly from what it meets at an end.
            let smooth_at = |end: usize| -> bool {
                partner(&self.work, i, end).is_some_and(|(_, _, turn)| turn <= 1e-6)
            };
            let made = match (into_s, into_e) {
                // Between two lines: the arc that touches both, as far from their corner
                // on each as the two ends were between them.
                (Some(a), Some(b)) => (|| {
                    let det = a.perp_dot(b);
                    if det.abs() <= drift_core::tolerance::PARALLEL_SINE {
                        return None;
                    }
                    // (s + a·u = e + b·w: the corner the lines would make.)
                    let u = (e - s).perp_dot(b) / det;
                    let w = (e - s).perp_dot(a) / det;
                    if !(u > 0.0 && w > 0.0) {
                        return None;
                    }
                    let corner = s + a * u;
                    let t = (u + w) / 2.0;
                    let half = ((-a).dot(-b)).clamp(-1.0, 1.0).acos() / 2.0;
                    let r = t * half.tan();
                    let c = corner + (-a - b).normalize_or_zero() * (r / half.sin());
                    Some((c, r, corner - a * t, corner - b * t))
                })(),
                // From one line: round the centre that is square to it at that end and as
                // far from the other end.
                (Some(a), None) | (None, Some(a)) => (|| {
                    // (Round another centre it would leave its other end another way:
                    // where it is smooth there, that would only move the fault across.)
                    if smooth_at(usize::from(into_s.is_some())) {
                        return None;
                    }
                    let (p, q) = if into_s.is_some() { (s, e) } else { (e, s) };
                    let n = a.perp();
                    let across = (q - p).dot(n);
                    if across.abs() <= 1e-12 * (q - p).length_squared().max(1.0) {
                        return None;
                    }
                    let side = (q - p).length_squared() / (2.0 * across);
                    // (Counter-clockwise from its start: the centre is on the left there.)
                    if (side > 0.0) != into_s.is_some() {
                        return None;
                    }
                    Some((p + n * side, side.abs(), s, e))
                })(),
                (None, None) => None,
            };
            // Where no arc does it within the tolerance (the lines are at unequal angles to
            // it, and the arc that touches both ends far along them): a Bézier through the
            // same two ends, leaving along each line, where that stays within the tolerance
            // of the arc. No end moves.
            let blend = || -> Option<(Shape, f64)> {
                if into_s.is_none() && into_e.is_none() {
                    return None;
                }
                // (An arc runs counter-clockwise from its start.)
                // (Each line's way is the way it runs into the arc: on along it from the
                // start, and back along it from the end.)
                let out_s = match into_s {
                    Some(a) => a,
                    None => DVec2::from_angle(start).perp(),
                };
                let out_e = match into_e {
                    Some(b) => b,
                    None => -DVec2::from_angle(start + sweep).perp(),
                };
                let handle = 4.0 / 3.0 * (sweep / 4.0).tan() * radius;
                let q = [s, s + out_s * handle, e + out_e * handle, e];
                let off = (1..32)
                    .map(|k| {
                        let at = drift_core::shape::bezier_point(&q, f64::from(k) / 32.0);
                        (at.distance(center) - radius).abs()
                    })
                    .fold(0.0, f64::max);
                (off <= tol && sweep < TAU / 2.0).then_some((Shape::Bezier { p: q }, off))
            };
            let arc = made.and_then(|(c, r, s2, e2)| {
                let from = (s2 - c).to_angle();
                let round = ((e2 - c).to_angle() - from).rem_euclid(TAU);
                let now_middle = c + DVec2::from_angle(from + round / 2.0) * r;
                let moved = now_middle
                    .distance(middle)
                    .max(s2.distance(s))
                    .max(e2.distance(e));
                (moved <= tol && more(r, tol) && (round - sweep).abs() < 0.5)
                    .then_some((c, r, s2, e2, from, round, moved))
            });
            let Some((c, r, s2, e2, from, round, moved)) = arc else {
                if let Some((shape, moved)) = blend() {
                    self.changes.push(Change {
                        pass: Pass::Smooth,
                        removed: Vec::new(),
                        keep: Some(self.work[i].id),
                        becomes: Some(Becomes {
                            shape,
                            ends: Some(ends),
                        }),
                        moved,
                        sag: 0.0,
                    });
                    self.work[i].shape = shape;
                    done.insert(i);
                }
                continue;
            };
            let shape = Shape::Arc {
                center: c,
                radius: r,
                start: from,
                sweep: round,
            };
            // The ends moved along their lines: the points, and the lines with them.
            for (end, (was, to)) in [(s, s2), (e, e2)].into_iter().enumerate() {
                if to.distance(was) <= drift_core::tolerance::same(was.abs().max_element()) {
                    continue;
                }
                let Some((j, f, _)) = partner(&self.work, i, end) else {
                    continue;
                };
                self.at.insert(ends[end], to);
                if let Shape::Line { a, b } = &mut self.work[j].shape {
                    *(if f == 0 { a } else { b }) = to;
                }
                snaps.push(Snap {
                    point: ends[end],
                    at: to,
                    onto: Some(self.work[j].id),
                    moved: to.distance(was),
                });
            }
            self.changes.push(Change {
                pass: Pass::Smooth,
                removed: Vec::new(),
                keep: Some(self.work[i].id),
                becomes: Some(Becomes {
                    shape,
                    ends: Some(ends),
                }),
                moved,
                sag: 0.0,
            });
            self.work[i].shape = shape;
            done.insert(i);
        }
        // Béziers: each end's handle turned to carry on from what it meets.
        for i in 0..self.work.len() {
            let Shape::Bezier { p } = self.work[i].shape else {
                continue;
            };
            if !self.free(i) {
                continue;
            }
            // (How far a curve moved from `p`: at most, about where its handles pull it.)
            let moved_by = |q: &[DVec2; 4]| {
                (1..32)
                    .map(|k| {
                        let t = f64::from(k) / 32.0;
                        let was = drift_core::shape::bezier_point(&p, t);
                        was.distance(drift_core::shape::bezier_point(q, t))
                    })
                    .fold(0.0, f64::max)
            };
            let mut q = p;
            for end in 0..2 {
                let Some((j, f, turn)) = partner(&self.work, i, end) else {
                    continue;
                };
                if !gentle(turn) {
                    continue;
                }
                let Some(theirs) = leaving(&self.work[j].shape, f) else {
                    continue;
                };
                // (Two Béziers meet half way; from a line or an arc, all the way.)
                let own = leaving(&self.work[i].shape, end).unwrap_or(-theirs);
                let other = matches!(self.work[j].shape, Shape::Bezier { .. });
                let out = if other {
                    (own - theirs).normalize_or_zero()
                } else {
                    -theirs
                };
                if out == DVec2::ZERO {
                    continue;
                }
                let (tip, handle) = if end == 0 { (0, 1) } else { (3, 2) };
                // The handle as long as it was, or shorter where that keeps the curve
                // nearer where it was: a handle turned at its full length swings the curve
                // farthest.
                let length = p[tip].distance(p[handle]);
                let best = [1.0, 0.75, 0.5, 0.35]
                    .into_iter()
                    .map(|part| {
                        let mut tried = q;
                        tried[handle] = q[tip] - out * (length * part);
                        (moved_by(&tried), tried)
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                // (One end that can't be made smooth within the tolerance doesn't keep
                // the other from being.)
                if let Some((moved, tried)) = best
                    && !more(moved, tol)
                {
                    q = tried;
                }
            }
            if q == p {
                continue;
            }
            let moved = moved_by(&q);
            if more(moved, tol) || moved.is_nan() {
                continue;
            }
            let shape = Shape::Bezier { p: q };
            self.changes.push(Change {
                pass: Pass::Smooth,
                removed: Vec::new(),
                keep: Some(self.work[i].id),
                becomes: Some(Becomes {
                    shape,
                    ends: self.work[i].ends,
                }),
                moved,
                sag: 0.0,
            });
            self.work[i].shape = shape;
        }
        snaps
    }

    // ----- Arcs of one circle ----------------------------------------------------------------

    fn round(&mut self, overlaps: bool, join: bool) {
        let tol = self.tol;
        let half = tol / 2.0;
        let span = |w: &Work| match w.shape {
            Shape::Circle { center, radius } => Some((center, radius, 0.0, TAU)),
            Shape::Arc {
                center,
                radius,
                start,
                sweep,
            } => Some((center, radius, start, sweep)),
            _ => None,
        };
        let mut order: Vec<usize> = (0..self.work.len())
            .filter(|&i| self.free(i) && span(&self.work[i]).is_some())
            .collect();
        if order.len() < 2 {
            return;
        }
        // Whole circles first, then the longest arcs.
        order.sort_by(|&i, &j| {
            let sweep = |k: usize| span(&self.work[k]).map_or(0.0, |s| s.3 * s.1);
            let whole = |k: usize| matches!(self.work[k].shape, Shape::Circle { .. });
            whole(j)
                .cmp(&whole(i))
                .then(sweep(j).total_cmp(&sweep(i)))
                .then(self.work[i].id.cmp(&self.work[j].id))
        });
        let mut grid = Grid::new(tol);
        for &i in &order {
            if let Some((c, ..)) = span(&self.work[i]) {
                grid.add(c, i);
            }
        }
        for base in order {
            if !self.work[base].alive {
                continue;
            }
            let Some((c1, r1, s1, w1)) = span(&self.work[base]) else {
                continue;
            };
            if !more(r1, tol) {
                continue;
            }
            let whole = w1 >= TAU;
            let base_ends = self.work[base].ends;
            let base_nodes = self.work[base].nodes;
            // The sweep so far, from `s1`, and the point and node at each end.
            let (mut lo, mut hi) = (0.0, w1);
            let mut lo_end = base_ends.zip(base_nodes).map(|(e, n)| (e[0], n[0]));
            let mut hi_end = base_ends.zip(base_nodes).map(|(e, n)| (e[1], n[1]));
            let mut members: Vec<usize> = Vec::new();
            let mut any_overlap = false;
            let mut moved: f64 = 0.0;
            let near: Vec<usize> = grid.near(c1).collect();
            loop {
                let mut grew = false;
                for &c in &near {
                    if c == base || !self.work[c].alive || members.contains(&c) {
                        continue;
                    }
                    let w = &self.work[c];
                    let Some((c2, r2, s2, w2)) = span(w) else {
                        continue;
                    };
                    let apart = c1.distance(c2) + (r1 - r2).abs();
                    if w.class != self.work[base].class || apart > half {
                        continue;
                    }
                    if whole || w2 >= TAU {
                        // On a whole circle: covered. (A whole circle met by an arc that
                        // is looked at first can't be: circles are looked at first.)
                        if whole && overlaps {
                            any_overlap = true;
                            moved = moved.max(apart);
                            members.push(c);
                        }
                        continue;
                    }
                    let (Some(c_ends), Some(c_nodes)) = (w.ends, w.nodes) else {
                        continue;
                    };
                    // Its sweep from `s1`, taken the turn that brings it nearest.
                    let f = (s2 - s1).rem_euclid(TAU);
                    let shared_at = |f: f64| (f + w2).min(hi) - f.max(lo);
                    let f = if shared_at(f - TAU) > shared_at(f) {
                        f - TAU
                    } else {
                        f
                    };
                    let shared = shared_at(f) * r1;
                    let overlap = shared > tol;
                    let carries = shared >= -tol
                        && ((hi_end.is_some_and(|h| h.1 == c_nodes[0]) && f + w2 > hi)
                            || (lo_end.is_some_and(|l| l.1 == c_nodes[1]) && f < lo));
                    if !((overlap && overlaps) || (!overlap && carries && join)) {
                        continue;
                    }
                    any_overlap |= overlap;
                    moved = moved.max(apart);
                    members.push(c);
                    if f < lo {
                        lo = f;
                        lo_end = Some((c_ends[0], c_nodes[0]));
                        grew = true;
                    }
                    if f + w2 > hi {
                        hi = f + w2;
                        hi_end = Some((c_ends[1], c_nodes[1]));
                        grew = true;
                    }
                }
                if !grew || whole {
                    break;
                }
            }
            if members.is_empty() {
                continue;
            }
            // All the way round (or back to where it began): a circle.
            let closes = lo_end.zip(hi_end).is_some_and(|(l, h)| l.1 == h.1);
            let becomes = if whole {
                None
            } else if hi - lo >= TAU - tol / r1 || (closes && hi - lo > TAU / 2.0) {
                Some(Becomes {
                    shape: Shape::Circle {
                        center: c1,
                        radius: r1,
                    },
                    ends: None,
                })
            } else {
                let (Some(l), Some(h)) = (lo_end, hi_end) else {
                    continue;
                };
                // An arc is drawn from its start point round its centre, and its end is
                // kept on that circle. So both points must be on one circle round this
                // centre already: else the end, and whatever else ends at it, would be
                // moved to make it so.
                let (from, to) = (self.place(l.0), self.place(h.0));
                let radius = from.distance(c1);
                let size = c1.abs().max_element().max(radius);
                let off = (to.distance(c1) - radius).abs();
                if !off.is_finite() || off > drift_core::tolerance::same(size) {
                    continue;
                }
                moved += (radius - r1).abs();
                Some(Becomes {
                    shape: Shape::Arc {
                        center: c1,
                        radius,
                        start: s1 + lo,
                        sweep: hi - lo,
                    },
                    ends: Some([l.0, h.0]),
                })
            };
            if moved > tol {
                continue;
            }
            self.changes.push(Change {
                pass: if any_overlap {
                    Pass::Overlaps
                } else {
                    Pass::Join
                },
                removed: members.iter().map(|&m| self.work[m].id).collect(),
                keep: Some(self.work[base].id),
                becomes,
                moved,
                sag: 0.0,
            });
            for m in members {
                self.work[m].alive = false;
            }
            if let Some(b) = becomes {
                let nodes = b
                    .ends
                    .and_then(|[p, q]| Some([self.node(p)?, self.node(q)?]));
                let w = &mut self.work[base];
                w.shape = b.shape;
                w.ends = b.ends;
                w.nodes = nodes;
            }
        }
    }

    // ----- Ends that miss each other ---------------------------------------------------------

    fn welds(&self) -> Vec<Weld> {
        // The points still in use at each node, and how much each should stay as it is: 0,
        // it must (fixed, or a held curve's); 1, a curve's end that would change the curve
        // if it moved (an arc's: its radius, and with that where its other end is); 2, a
        // line's end.
        let mut at_node: Vec<Vec<(u8, EntityId)>> = vec![Vec::new(); self.nodes.len()];
        for w in self.work.iter().filter(|w| w.alive) {
            let (Some(ends), Some(nodes)) = (w.ends, w.nodes) else {
                continue;
            };
            for (p, n) in ends.into_iter().zip(nodes) {
                let rank = match w.shape {
                    _ if w.held || self.fixed.contains(&p) => 0,
                    Shape::Line { .. } | Shape::Bezier { .. } => 2,
                    _ => 1,
                };
                match at_node[n].iter_mut().find(|(_, q)| *q == p) {
                    Some(found) => found.0 = found.0.min(rank),
                    None => at_node[n].push((rank, p)),
                }
            }
        }
        let mut welds = Vec::new();
        for (n, mut points) in at_node.into_iter().enumerate() {
            if points.len() < 2 {
                continue;
            }
            // Onto the point that should stay most; of several, the node's first, then the
            // earliest made. Only lines' ends are brought to it.
            let anchor = self.nodes[n].anchor;
            points.sort_unstable_by_key(|&(rank, p)| (rank, p != anchor, p));
            let into = points[0].1;
            let at = self.place(into);
            let mut moved: f64 = 0.0;
            let from: Vec<EntityId> = points
                .iter()
                .filter(|&&(rank, p)| rank == 2 && p != into)
                .filter(|&&(_, p)| {
                    let d = self.place(p).distance(at);
                    let near = d <= self.tol;
                    if near {
                        moved = moved.max(d);
                    }
                    near
                })
                .map(|&(_, p)| p)
                .collect();
            if !from.is_empty() {
                welds.push(Weld {
                    into,
                    at,
                    points: from,
                    moved,
                });
            }
        }
        welds
    }

    // ----- Ends just short of a curve --------------------------------------------------------

    /// The ends that meet nothing and are within the tolerance of another curve: each is
    /// put on it. And the ends, met or not, that were on a segment a curve was made of: they
    /// are as far off that curve as it stands off the segment, and are put on it. Only a
    /// line's end or a Bézier's is moved (see [`welds`](Self::welds)); where ends meet, all
    /// of them or none.
    ///
    /// Last, with `stretch` over 1: an end that still meets nothing is looked round up to
    /// that many tolerances for another such end (the two meet half way) or a curve (it is
    /// put on it). The second number is how many ends that moved.
    fn snaps(&self, welds: &[Weld], stretch: f64) -> (Vec<Snap>, usize) {
        let tol = self.tol;
        // The ends at each node: the point, whether it may be moved, and its curve.
        let mut at_node: Vec<Vec<(EntityId, bool, usize)>> = vec![Vec::new(); self.nodes.len()];
        for (i, w) in self.work.iter().enumerate().filter(|(_, w)| w.alive) {
            let (Some(ends), Some(nodes)) = (w.ends, w.nodes) else {
                continue;
            };
            let kind = matches!(w.shape, Shape::Line { .. } | Shape::Bezier { .. });
            for (p, n) in ends.into_iter().zip(nodes) {
                let may = kind && !w.held && !self.fixed.contains(&p);
                at_node[n].push((p, may, i));
            }
        }
        // Where ends that are brought together end up.
        let mut welded: HashMap<EntityId, DVec2> = HashMap::new();
        for w in welds {
            welded.extend(w.points.iter().chain([&w.into]).map(|p| (*p, w.at)));
        }
        let alive: Vec<usize> = (0..self.work.len())
            .filter(|&i| self.work[i].alive && finite(&self.work[i].shape))
            .collect();
        // The curves as they are once their ends are where they are brought to: an end is
        // put on the curve as it will be, not as it was.
        let mut shapes: Vec<Shape> = self.work.iter().map(|w| w.shape).collect();
        let put = |shapes: &mut Vec<Shape>, i: usize, end: usize, to: DVec2| match &mut shapes[i] {
            Shape::Line { a, b } => *(if end == 0 { a } else { b }) = to,
            Shape::Bezier { p } => p[if end == 0 { 0 } else { 3 }] = to,
            _ => {}
        };
        for (i, w) in self.work.iter().enumerate() {
            if !self.free(i) {
                continue;
            }
            for (end, p) in w.ends.into_iter().flatten().enumerate() {
                if let Some(to) = welded.get(&p) {
                    put(&mut shapes, i, end, *to);
                }
            }
        }
        let grow = |b: Bounds, by: f64| {
            let mut out = Bounds::EMPTY;
            out.include(b.min - DVec2::splat(by));
            out.include(b.max + DVec2::splat(by));
            out
        };
        let slack = self.work.iter().map(|w| w.slack).fold(0.0, f64::max);
        // (Moving an end moves its curve by no more than this: the boxes are that much
        // wider, to find it still.)
        let index = BoxIndex::new(
            alive
                .iter()
                .map(|&i| grow(shapes[i].bounds(), 2.0 * (tol + slack))),
        );
        // Where each node's ends are put, on what, and how far from where they were.
        let mut moved_to: BTreeMap<usize, (DVec2, Option<EntityId>, f64)> = BTreeMap::new();
        // Two ends that each stop just short of (or run just past) the other's curve make
        // a corner: both are put where the two curves cross, or, where they don't, half way
        // between the ends. (Each put on the other in turn, they would chase each other.)
        let mut settled: HashSet<usize> = HashSet::new();
        // The curves near each lone end, looked up once.
        let mut near_end: HashMap<usize, Vec<usize>> = HashMap::new();
        let lone_end = |n: usize| -> Option<(EntityId, usize)> {
            match at_node[n][..] {
                [(p, true, i)] => Some((p, i)),
                _ => None,
            }
        };
        let near_curve = |shapes: &[Shape], at: DVec2, j: usize| {
            let q = crate::primitives::nearest_point(&shapes[j], at);
            q.distance(at) <= tol + self.work[j].slack.min(tol)
        };
        for n in 0..at_node.len() {
            let Some((p, i)) = lone_end(n) else { continue };
            if settled.contains(&n) {
                continue;
            }
            let at = self.place(p);
            let reach = grow(
                {
                    let mut b = Bounds::EMPTY;
                    b.include(at);
                    b
                },
                tol + slack,
            );
            let near: Vec<usize> = index.near(&reach).into_iter().map(|k| alive[k]).collect();
            let other = near
                .iter()
                .copied()
                .filter(|&j| j != i && near_curve(&shapes, at, j))
                .find_map(|j| {
                    let m = self.work[j].nodes?.into_iter().find(|&m| {
                        m != n
                            && !settled.contains(&m)
                            && lone_end(m).is_some_and(|(q, j2)| {
                                j2 == j && near_curve(&shapes, self.place(q), i)
                            })
                    })?;
                    Some((j, m))
                });
            near_end.insert(n, near);
            let Some((j, m)) = other else { continue };
            let Some((q, _)) = lone_end(m) else { continue };
            let there = self.place(q);
            let cross = match (shapes[i], shapes[j]) {
                (Shape::Line { a, b }, Shape::Line { a: c, b: d }) => {
                    let (u, v) = (b - a, d - c);
                    let det = u.perp_dot(v);
                    (det.abs() > drift_core::tolerance::PARALLEL_SINE * u.length() * v.length())
                        .then(|| a + u * ((c - a).perp_dot(v) / det))
                }
                _ => None,
            };
            // (Neither is moved farther than the tolerance, and ends that are on the
            // other's curve already are where they should be.)
            let same = drift_core::tolerance::same(at.abs().max_element());
            let on = |x: DVec2, k: usize| {
                crate::primitives::nearest_point(&shapes[k], x).distance(x) <= same
            };
            if on(at, j) && on(there, i) {
                continue;
            }
            let reached = |x: &DVec2| x.distance(at) <= tol && x.distance(there) <= tol;
            let Some(to) = cross
                .filter(reached)
                .or(Some((at + there) / 2.0).filter(reached))
            else {
                continue;
            };
            for (node, point, curve, was, onto) in [(n, p, i, at, j), (m, q, j, there, i)] {
                let end = usize::from(self.work[curve].ends.is_some_and(|e| e[0] != point));
                put(&mut shapes, curve, end, to);
                moved_to.insert(node, (to, Some(self.work[onto].id), to.distance(was)));
                settled.insert(node);
            }
        }
        // An end put on a curve whose own end is then moved is a hair off it again: gone
        // through until nothing moves (a few times at most).
        for _ in 0..8 {
            let mut any = false;
            for (n, ends) in at_node.iter().enumerate().filter(|(_, e)| !e.is_empty()) {
                if ends.iter().any(|(_, may, _)| !may) || settled.contains(&n) {
                    continue;
                }
                let lone = ends.len() == 1;
                // (Ends that meet only follow a curve made of segments: with none made,
                // there is nothing for them to follow.)
                if !lone && slack <= 0.0 {
                    continue;
                }
                let (first, _, own) = ends[0];
                let origin = welded.get(&first).copied().unwrap_or(self.place(first));
                let again = moved_to.get(&n).copied();
                let at = again.map_or(origin, |m| m.0);
                let reach = grow(
                    {
                        let mut b = Bounds::EMPTY;
                        b.include(at);
                        b
                    },
                    tol + slack,
                );
                // (An end that hasn't moved has the curves near it that it had.)
                let near = match near_end.get(&n).filter(|_| again.is_none()) {
                    Some(near) => near.clone(),
                    None => index.near(&reach).into_iter().map(|k| alive[k]).collect(),
                };
                let best = near
                    .into_iter()
                    .filter(|j| !ends.iter().any(|(_, _, i)| i == j))
                    .filter_map(|j| {
                        let w = &self.work[j];
                        let q = crate::primitives::nearest_point(&shapes[j], at);
                        let d = q.distance(at);
                        // (Ends that meet are only moved onto a curve they were on; an end
                        // already put on a curve only follows that curve.)
                        let within = match again {
                            Some((_, onto, _)) if onto != Some(w.id) => return None,
                            Some(_) => tol,
                            None if lone => tol + w.slack.min(tol),
                            None => w.slack * 1.05,
                        };
                        (d <= within).then_some((d, w.id, q))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let Some((d, onto, q)) = best else { continue };
                // (A lone curve is not moved by more than half its length.)
                let short = self.work[own]
                    .ends
                    .map(|[a, b]| self.place(a).distance(self.place(b)));
                if d <= drift_core::tolerance::same(at.abs().max_element())
                    || (lone && short.is_some_and(|len| len < 2.0 * d))
                    || (again.is_some() && q.distance(origin) > 2.0 * tol)
                {
                    continue;
                }
                any = true;
                moved_to.insert(n, (q, Some(onto), q.distance(origin)));
                for &(p, _, i) in ends {
                    let end = usize::from(self.work[i].ends.is_some_and(|e| e[0] != p));
                    put(&mut shapes, i, end, q);
                }
            }
            if !any {
                break;
            }
        }
        let mut stretched = 0;
        // (As things are before any end is looked round farther for: gone back to, where
        // that turns out to be for too many.)
        let unstretched = more(stretch, 1.0).then(|| (shapes.clone(), moved_to.clone()));
        if more(stretch, 1.0) {
            let far = stretch * tol;
            // The ends that still meet nothing, by place: lone, to be moved, not moved yet.
            let open: Vec<usize> = (0..at_node.len())
                .filter(|n| lone_end(*n).is_some() && !moved_to.contains_key(n))
                .collect();
            let mut ends = Grid::new(far);
            for &n in &open {
                if let Some((p, _)) = lone_end(n) {
                    ends.add(self.place(p), n);
                }
            }
            for &n in &open {
                let Some((p, i)) = lone_end(n) else { continue };
                if moved_to.contains_key(&n) {
                    continue;
                }
                let at = self.place(p);
                let same = drift_core::tolerance::same(at.abs().max_element());
                let length = |k: usize| {
                    let ends = self.work[k].ends;
                    ends.map_or(0.0, |[a, b]| self.place(a).distance(self.place(b)))
                };
                let reach = grow(
                    {
                        let mut b = Bounds::EMPTY;
                        b.include(at);
                        b
                    },
                    far,
                );
                // The nearest curve, and the nearest other end that meets nothing.
                let curve = index
                    .near(&reach)
                    .into_iter()
                    .map(|k| alive[k])
                    .filter(|&j| j != i)
                    .map(|j| {
                        let q = crate::primitives::nearest_point(&shapes[j], at);
                        (q.distance(at), j, q)
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                // (On a curve already: it meets that.)
                if curve.is_some_and(|(d, ..)| d <= same) {
                    continue;
                }
                let end = ends
                    .near(at)
                    .filter(|&m| m != n && !moved_to.contains_key(&m))
                    .filter_map(|m| {
                        let (q, j) = lone_end(m)?;
                        (j != i).then(|| (self.place(q).distance(at), m, q, j))
                    })
                    .filter(|(d, ..)| *d <= far)
                    .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                // Two ends meet half way, where neither is nearer something else; else
                // the end goes onto the nearest curve. (Neither is moved by more than half
                // its curve's length.)
                let to_end = end.filter(|(d, _, _, j)| {
                    curve.is_none_or(|(dc, ..)| *d <= dc + tol)
                        && length(i) >= *d
                        && length(*j) >= *d
                });
                if let Some((_, m, q, j)) = to_end {
                    let there = self.place(q);
                    let to = (at + there) / 2.0;
                    for (node, point, own, was, onto) in [(n, p, i, at, j), (m, q, j, there, i)] {
                        let e = usize::from(self.work[own].ends.is_some_and(|e| e[0] != point));
                        put(&mut shapes, own, e, to);
                        moved_to.insert(node, (to, Some(self.work[onto].id), to.distance(was)));
                    }
                    stretched += 2;
                } else if let Some((d, j, q)) = curve.filter(|(d, ..)| *d <= far)
                    && length(i) >= 2.0 * d
                {
                    let e = usize::from(self.work[i].ends.is_some_and(|e| e[0] != p));
                    put(&mut shapes, i, e, q);
                    moved_to.insert(n, (q, Some(self.work[j].id), d));
                    stretched += 1;
                }
            }
        }
        // An arc's end is never moved off its circle; but one that still meets nothing is
        // run on (or back) round that circle to where it crosses a curve it stops short of:
        // the arc is as it was, a little longer or shorter.
        if more(stretch, 1.0) {
            let far = stretch * tol;
            for (n, ends) in at_node.iter().enumerate() {
                let [(p, false, i)] = ends[..] else {
                    continue;
                };
                let Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } = shapes[i]
                else {
                    continue;
                };
                if !self.free(i) || self.fixed.contains(&p) || moved_to.contains_key(&n) {
                    continue;
                }
                let at = self.place(p);
                let same = drift_core::tolerance::same(at.abs().max_element());
                let reach = grow(
                    {
                        let mut b = Bounds::EMPTY;
                        b.include(at);
                        b
                    },
                    far,
                );
                let near: Vec<usize> = index
                    .near(&reach)
                    .into_iter()
                    .map(|k| alive[k])
                    .filter(|&j| j != i)
                    .collect();
                let on = |j: &usize| {
                    crate::primitives::nearest_point(&shapes[*j], at).distance(at) <= same
                };
                if near.iter().any(on) {
                    continue;
                }
                let round = Shape::Circle { center, radius };
                let best = near
                    .iter()
                    .flat_map(|&j| {
                        let crossings = crate::intersect::intersect(&round, &shapes[j]);
                        crossings
                            .into_iter()
                            .map(move |x| (x.at.distance(at), j, x.at))
                    })
                    .filter(|(d, ..)| *d <= far && *d > same)
                    .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let Some((d, j, x)) = best else { continue };
                // How far round, the short way; and the arc must stay an arc.
                let first = self.work[i].ends.is_some_and(|e| e[0] == p);
                let was = if first { start } else { start + sweep };
                let turn = ((x - center).to_angle() - was + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
                let (start, sweep) = if first {
                    (start + turn, sweep - turn)
                } else {
                    (start, sweep + turn)
                };
                if !(sweep > 0.0 && sweep < TAU) || radius * sweep <= far {
                    continue;
                }
                shapes[i] = Shape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                };
                moved_to.insert(n, (x, Some(self.work[j].id), d));
                stretched += 1;
            }
        }
        // Looking farther is for the few last gaps of an outline. Where many ends meet
        // nothing, they are not gaps but what the drawing is made of (the strokes of a
        // texture, a pattern of dashes), and bringing them together would make closed
        // areas of it.
        if stretched > STRETCH_FEW.max(alive.len() / STRETCH_PART)
            && let Some((was_shapes, was_moved)) = unstretched
        {
            shapes = was_shapes;
            moved_to = was_moved;
            stretched = 0;
        }
        let _ = &shapes;
        let mut snaps = Vec::new();
        for (n, (at, onto, moved)) in moved_to {
            let mut points: Vec<EntityId> = at_node[n].iter().map(|e| e.0).collect();
            points.sort_unstable();
            points.dedup();
            snaps.extend(points.into_iter().map(|point| Snap {
                point,
                at,
                onto,
                moved,
            }));
        }
        (snaps, stretched)
    }
}

/// A chain of segments and the curves found for runs of it.
struct ChainRuns {
    chain: Vec<(usize, bool)>,
    /// The chain's corners in order, and the point at each.
    v: Vec<DVec2>,
    points: Vec<EntityId>,
    /// The segments `x..y` and the curve they become.
    found: Vec<(usize, usize, Piece)>,
    /// The runs whose curve is their twin's, seen in the mirror line.
    twinned: Vec<(usize, usize)>,
}

/// What a run of segments becomes.
enum Piece {
    /// An arc, and whether it turns left along the chain.
    Arc(Run, bool),
    Bezier(Fit),
}

impl Piece {
    /// The same curve gone along the other way.
    fn turn_round(&mut self) {
        match self {
            Piece::Arc(_, left) => *left = !*left,
            Piece::Bezier(fit) => fit.p.reverse(),
        }
    }

    /// Moved the hair it takes to start at `from` and end at `to`.
    fn between(&mut self, from: DVec2, to: DVec2) {
        match self {
            Piece::Arc(run, _) => {
                // (Its centre on the line every centre of a circle through the two is on.)
                let mid = (from + to) / 2.0;
                let across = (to - from).perp().normalize_or_zero();
                run.center = mid + across * (run.center - mid).dot(across);
                run.radius = from.distance(run.center);
            }
            Piece::Bezier(fit) => {
                fit.p[1] += from - fit.p[0];
                fit.p[2] += to - fit.p[3];
                fit.p[0] = from;
                fit.p[3] = to;
            }
        }
    }
}

/// A Bézier fitted to corners.
#[derive(Clone, Copy)]
struct Fit {
    p: [DVec2; 4],
    /// The farthest a corner is from it.
    moved: f64,
    /// The farthest it stands off a segment between corners.
    sag: f64,
}

/// The Béziers through the corners `d[first..=last]` that pass within `tol` of each, as few
/// as do, each starting along `t1` and ending against `t2` (unit directions, both pointing
/// into the curve), pushed on `out` with the corners they span (Schneider, "An algorithm for
/// automatically fitting digitized curves", Graphics Gems, 1990). A span no Bézier fits is
/// pushed as none: its segments stay. `allow` is how far a curve may stand off each segment.
#[allow(clippy::too_many_arguments)]
fn fit_cubics(
    d: &[DVec2],
    allow: &[f64],
    first: usize,
    last: usize,
    t1: DVec2,
    t2: DVec2,
    tol: f64,
    out: &mut Vec<(usize, usize, Option<Fit>)>,
) {
    if last - first < 2 {
        out.push((first, last, None));
        return;
    }
    let pts = &d[first..=last];
    let mut u = chord_parameters(pts);
    let mut split = pts.len() / 2;
    // (Each try moves every corner's place along the curve to where the curve is nearest.)
    for _ in 0..6 {
        let p = cubic_through(pts, &u, t1, t2);
        let (moved, worst) = farthest(pts, &p, &u);
        split = worst;
        if moved <= tol {
            if let Some(sag) = stands_off(pts, &allow[first..last], &p, &u) {
                out.push((first, last, Some(Fit { p, moved, sag })));
                return;
            }
            break;
        }
        // (Too far off for moving the corners' places to mend.)
        if moved > 16.0 * tol {
            break;
        }
        u = nearer_parameters(pts, &p, &u);
    }
    let split = split.clamp(1, pts.len() - 2);
    let mid = first + split;
    let back = (d[mid - 1] - d[mid + 1]).normalize_or_zero();
    fit_cubics(d, allow, first, mid, t1, back, tol, out);
    fit_cubics(d, allow, mid, last, -back, t2, tol, out);
}

/// Each corner's place along its run, 0 to 1, by the length gone.
fn chord_parameters(pts: &[DVec2]) -> Vec<f64> {
    let mut u = vec![0.0; pts.len()];
    for i in 1..pts.len() {
        u[i] = u[i - 1] + pts[i].distance(pts[i - 1]);
    }
    let total = u[pts.len() - 1];
    if total > 0.0 {
        u.iter_mut().for_each(|x| *x /= total);
    }
    u
}

/// The Bézier from the first of `pts` to the last, leaving along `t1` and arriving against
/// `t2`, that is nearest (least squares) the corners at the places `u`.
fn cubic_through(pts: &[DVec2], u: &[f64], t1: DVec2, t2: DVec2) -> [DVec2; 4] {
    let (first, last) = (pts[0], pts[pts.len() - 1]);
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, &t) in pts.iter().zip(u) {
        let s = 1.0 - t;
        let (b0, b1, b2, b3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
        let (a0, a1) = (t1 * b1, t2 * b2);
        c00 += a0.dot(a0);
        c01 += a0.dot(a1);
        c11 += a1.dot(a1);
        let rest = *p - (first * (b0 + b1) + last * (b2 + b3));
        x0 += a0.dot(rest);
        x1 += a1.dot(rest);
    }
    let det = c00 * c11 - c01 * c01;
    let chord = first.distance(last);
    let (mut l, mut r) = if det.abs() > 1e-12 * c00.max(c11).powi(2) {
        ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det)
    } else {
        (0.0, 0.0)
    };
    // (Handles of no length or pointing backwards: a third of the way, as for an arc.)
    let least = 1e-6 * chord;
    if !(l > least && r > least) || !l.is_finite() || !r.is_finite() {
        l = chord / 3.0;
        r = chord / 3.0;
    }
    [first, first + t1 * l, last + t2 * r, last]
}

/// The farthest a corner is from where the curve is at its place, and which corner.
fn farthest(pts: &[DVec2], p: &[DVec2; 4], u: &[f64]) -> (f64, usize) {
    let mut worst = (0.0, pts.len() / 2);
    for (i, (q, &t)) in pts.iter().zip(u).enumerate() {
        let d = drift_core::shape::bezier_point(p, t).distance(*q);
        if d > worst.0 {
            worst = (d, i);
        }
    }
    worst
}

/// Each corner's place moved towards where the curve is nearest it (one Newton step).
fn nearer_parameters(pts: &[DVec2], p: &[DVec2; 4], u: &[f64]) -> Vec<f64> {
    let d1 = [
        (p[1] - p[0]) * 3.0,
        (p[2] - p[1]) * 3.0,
        (p[3] - p[2]) * 3.0,
    ];
    let d2 = [(d1[1] - d1[0]) * 2.0, (d1[2] - d1[1]) * 2.0];
    let mut out: Vec<f64> = pts
        .iter()
        .zip(u)
        .map(|(q, &t)| {
            let s = 1.0 - t;
            let at = drift_core::shape::bezier_point(p, t);
            let v1 = d1[0] * (s * s) + d1[1] * (2.0 * s * t) + d1[2] * (t * t);
            let v2 = d2[0] * s + d2[1] * t;
            let (num, den) = ((at - *q).dot(v1), v1.dot(v1) + (at - *q).dot(v2));
            if den.abs() > 0.0 {
                (t - num / den).clamp(0.0, 1.0)
            } else {
                t
            }
        })
        .collect();
    // (In order still, from 0 to 1.)
    let n = out.len();
    out[0] = 0.0;
    out[n - 1] = 1.0;
    for i in 1..n {
        if out[i] < out[i - 1] {
            out[i] = out[i - 1];
        }
    }
    out
}

/// How far the curve stands off the segments between corners, at most; none where that is
/// farther off one than `allow` has for it (a curve that swings wide between corners it
/// passes through).
fn stands_off(pts: &[DVec2], allow: &[f64], p: &[DVec2; 4], u: &[f64]) -> Option<f64> {
    let mut sag: f64 = 0.0;
    for i in 0..pts.len() - 1 {
        for k in 1..4 {
            let t = u[i] + (u[i + 1] - u[i]) * f64::from(k) / 4.0;
            let off =
                distance_to_segment(drift_core::shape::bezier_point(p, t), pts[i], pts[i + 1]);
            if more(off, allow[i]) || off.is_nan() || allow[i].is_nan() {
                return None;
            }
            sag = sag.max(off);
        }
    }
    Some(sag)
}

fn node_at(work: &[Work], i: usize, end: usize) -> Option<usize> {
    work[i].nodes.map(|n| n[end])
}

/// The way a curve is going as it leaves its end `end` (0 its start, 1 its end), away
/// from itself: a line's own direction there, an arc's or a Bézier's tangent.
fn leaving(shape: &Shape, end: usize) -> Option<DVec2> {
    let d = match *shape {
        Shape::Line { a, b } => {
            if end == 0 {
                a - b
            } else {
                b - a
            }
        }
        Shape::Arc { start, sweep, .. } => {
            if end == 0 {
                -DVec2::from_angle(start).perp()
            } else {
                DVec2::from_angle(start + sweep).perp()
            }
        }
        Shape::Bezier { p } => {
            let (tip, by, far) = if end == 0 { (0, 1, 2) } else { (3, 2, 1) };
            if p[tip] == p[by] {
                p[tip] - p[far]
            } else {
                p[tip] - p[by]
            }
        }
        _ => return None,
    };
    let d = d.normalize_or_zero();
    (d != DVec2::ZERO).then_some(d)
}

/// The node at the other end of line `i` from node `n`.
fn other_node(work: &[Work], i: usize, n: usize) -> Option<usize> {
    work[i].nodes.map(|[a, b]| if a == n { b } else { a })
}

/// Whether a chain of segments can be made of this curve: a line that may be changed, with
/// some length.
fn chains(w: &Work) -> bool {
    w.alive
        && !w.held
        && matches!(w.shape, Shape::Line { .. })
        && w.nodes.is_some_and(|[a, b]| a != b)
}

/// Whether `a` is more than `b`: false where either isn't a number, so that a guard written
/// `!more(..)` stops what can't be measured.
fn more(a: f64, b: f64) -> bool {
    a > b
}

/// The smallest turn between two directions given as angles.
fn angle_apart(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

fn distance_to_segment(x: DVec2, p: DVec2, q: DVec2) -> f64 {
    let d = q - p;
    let len2 = d.length_squared();
    if len2 <= 0.0 {
        return x.distance(p);
    }
    let t = ((x - p).dot(d) / len2).clamp(0.0, 1.0);
    x.distance(p + d * t)
}

/// The turn (radians, left positive) at `b` going from `a` on to `c`; 0 where a side has
/// no length.
fn turn(a: DVec2, b: DVec2, c: DVec2) -> f64 {
    let (d1, d2) = (b - a, c - b);
    if d1.length_squared() <= 0.0 || d2.length_squared() <= 0.0 {
        return 0.0;
    }
    d1.perp_dot(d2).atan2(d1.dot(d2))
}

/// How far a chord `chord` long bulges off a circle of `radius`.
fn sagitta(radius: f64, chord: f64) -> f64 {
    let h = chord / 2.0;
    radius - (radius * radius - h * h).max(0.0).sqrt()
}

/// The farthest any of `points` is from the circle.
fn off_circle(points: &[DVec2], center: DVec2, radius: f64) -> f64 {
    points
        .iter()
        .map(|p| (p.distance(center) - radius).abs())
        .fold(0.0, f64::max)
}

/// The circle that best fits `points` (least squares on the squared radii, which is exact
/// for points on a circle and close for points near one). None where they are in a line.
fn fit_circle(points: &[DVec2]) -> Option<(DVec2, f64)> {
    let n = points.len() as f64;
    if points.len() < 3 {
        return None;
    }
    let mean = points.iter().copied().sum::<DVec2>() / n;
    let (mut suu, mut suv, mut svv) = (0.0, 0.0, 0.0);
    let (mut suuu, mut svvv, mut suvv, mut svuu) = (0.0, 0.0, 0.0, 0.0);
    for p in points {
        let (u, v) = (p.x - mean.x, p.y - mean.y);
        suu += u * u;
        suv += u * v;
        svv += v * v;
        suuu += u * u * u;
        svvv += v * v * v;
        suvv += u * v * v;
        svuu += v * u * u;
    }
    let det = suu * svv - suv * suv;
    // (In a line: no circle, or one too large to be meant.)
    if !more(det.abs(), 1e-12 * suu.max(svv).powi(2)) {
        return None;
    }
    let (bu, bv) = ((suuu + suvv) / 2.0, (svvv + svuu) / 2.0);
    let uc = (bu * svv - bv * suv) / det;
    let vc = (bv * suu - bu * suv) / det;
    let radius = (uc * uc + vc * vc + (suu + svv) / n).sqrt();
    let center = mean + DVec2::new(uc, vc);
    (center.is_finite() && radius.is_finite()).then_some((center, radius))
}

#[derive(Clone, Copy)]
struct Run {
    center: DVec2,
    radius: f64,
    moved: f64,
    sag: f64,
}

/// The arc the corners `v` make, all of them or none: every corner within `tol` of a circle
/// through the first and the last, `min_sweep` round or more, and bulging off the line
/// between its ends by more than `tol` (else it is a line). (The corners turn one way,
/// gently, and the segments between them are of one length: the caller saw to that.)
fn arc_fit(v: &[DVec2], min_sweep: f64, tol: f64) -> Option<Run> {
    let (center, _) = fit_circle(v)?;
    let (p, q) = (*v.first()?, *v.last()?);
    // The arc starts and ends at corners, which stay where they are: its centre is the
    // fitted one, put on the line every centre of a circle through those two is on.
    let mid = (p + q) / 2.0;
    let across = (q - p).perp().normalize_or_zero();
    if across == DVec2::ZERO {
        return None;
    }
    let c = mid + across * (center - mid).dot(across);
    let r = p.distance(c);
    let moved = off_circle(v, c, r);
    if !(moved <= tol && more(r, tol)) {
        return None;
    }
    let chords = v.windows(2).map(|w| w[0].distance(w[1]));
    let sweep: f64 = chords
        .clone()
        .map(|l| 2.0 * (l / (2.0 * r)).clamp(-1.0, 1.0).asin())
        .sum();
    // (Less than half way round, it stands off the line between its ends by this much.)
    let flat = sweep < TAU / 2.0 && r * (1.0 - (sweep / 2.0).cos()) <= tol;
    if sweep < min_sweep || flat {
        return None;
    }
    Some(Run {
        center: c,
        radius: r,
        moved,
        sag: sagitta(r, chords.fold(0.0, f64::max)),
    })
}

/// What to change in `curves` so they are what they were meant to be (see the module).
/// Nothing in the answer names a curve that isn't in `curves`, a held curve is never
/// changed or removed, and curves of different classes never become one. `fixed` are points
/// that stay where they are and what they are, whatever ends at them (a held curve's centre,
/// say): ends are brought to them, never they to an end.
pub fn plan(curves: &[Curve], fixed: &HashSet<EntityId>, options: &Options) -> Plan {
    let tol = options.tolerance;
    if !(tol >= 0.0 && tol.is_finite()) {
        return Plan::default();
    }
    let mut state = State::new(curves, fixed, tol, options.symmetry);
    if options.degenerate {
        state.degenerate();
    }
    if options.duplicates {
        state.duplicates();
    }
    // (Lines that carry straight on are put together after the curves are found: a curve
    // drawn in fine segments is straight from each to the next, within a wide tolerance.)
    let late = options.curves && options.join && state.has_gentle_corners(options);
    if options.overlaps || options.join {
        state.lines(options.overlaps, options.join && !late);
    }
    if options.arcs {
        state.arcs(options);
    }
    if options.curves {
        state.curves(options);
    }
    if late {
        if let Some(mirror) = state.mirror {
            state.lone_corners(mirror);
        }
        state.lines(options.overlaps, true);
        // (Putting lines together from the longest on can take a corner on one side and
        // leave its twin.)
        if let Some(mirror) = state.mirror {
            state.lone_corners(mirror);
        }
    }
    if options.overlaps || options.join {
        state.round(options.overlaps, options.join);
    }
    let welds = if options.gaps {
        state.welds()
    } else {
        Vec::new()
    };
    let mut snaps = std::mem::take(&mut state.onto_mirror);
    if options.smooth {
        snaps.extend(state.smooth());
    }
    let mut stretched = 0;
    if options.gaps {
        let (onto, far) = state.snaps(&welds, options.stretch);
        snaps.extend(onto);
        stretched = far;
    }
    Plan {
        stretched,
        mirror: state.mirror,
        changes: state.changes,
        welds,
        snaps,
    }
}

#[cfg(test)]
mod tests;
