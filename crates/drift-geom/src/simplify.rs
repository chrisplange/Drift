//! Simplify (#918): what to change so that faulty geometry, as files from other programs
//! bring it, is what it was meant to be. Curves with no length go, and curves drawn twice;
//! lines along each other and arcs of one circle become one; runs of short segments round a
//! circle become an arc or a circle; ends that miss each other by a hair meet.
//!
//! [`plan`] only works out the changes, from shapes: it changes nothing, has no clock and
//! knows no document. Whoever applies a [`Plan`] takes its changes in order.
//!
//! **How far things move.** Every pass but one keeps what it replaces within the tolerance
//! of what replaces it ([`Change::moved`] is how far, for each change). Recognising an arc
//! keeps the *corners* of the segments within the tolerance of the arc; the arc itself
//! bulges off each chord, as the curve the segments stood for did, by [`Change::sag`]. That
//! is bounded by the turn a corner may take ([`Options::max_turn`]), not by the tolerance.
//!
//! **What is taken for an arc.** Segments of one length whose corners are on one circle,
//! turning one way by no more than [`MAX_TURN`] a corner, [`MIN_SEGMENTS`] of them or more
//! and [`MIN_SWEEP`] round or more. A coarse polygon stays a polygon, and a spline or an
//! ellipse drawn in segments stays segments.

use std::collections::{HashMap, HashSet};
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
    /// Ends that miss each other by a hair.
    Gaps,
}

impl Pass {
    pub const ALL: [Pass; 6] = [
        Pass::Degenerate,
        Pass::Duplicates,
        Pass::Overlaps,
        Pass::Join,
        Pass::Arcs,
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
    pub gaps: bool,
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
            gaps: true,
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

/// What [`plan`] found to do: the changes in the order to make them, then the welds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub changes: Vec<Change>,
    pub welds: Vec<Weld>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.welds.is_empty()
    }

    /// How many curves a pass takes away (for [`Pass::Gaps`], how many ends it moves).
    pub fn removed(&self, pass: Pass) -> usize {
        if pass == Pass::Gaps {
            return self.welds.iter().map(|w| w.points.len()).sum();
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
            return self.welds.len();
        }
        self.changes.iter().filter(|c| c.pass == pass).count()
    }

    /// The farthest anything moves ([`Change::moved`], and the welds).
    pub fn moved(&self) -> f64 {
        let changes = self.changes.iter().map(|c| c.moved);
        let welds = self.welds.iter().map(|w| w.moved);
        changes.chain(welds).fold(0.0, f64::max)
    }

    /// The most a recognised arc bulges off the segments it replaces.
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
}

struct State<'a> {
    tol: f64,
    fixed: &'a HashSet<EntityId>,
    work: Vec<Work>,
    nodes: Vec<Node>,
    node_of: HashMap<EntityId, usize>,
    at: HashMap<EntityId, DVec2>,
    changes: Vec<Change>,
}

impl<'a> State<'a> {
    fn new(curves: &[Curve], fixed: &'a HashSet<EntityId>, tol: f64) -> Self {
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
            if chain.len() >= MIN_SEGMENTS {
                self.chain_arcs(&chain, closed, options);
            }
        }
    }

    /// Turn the runs of `chain` that go round a circle into arcs (the whole of a closed
    /// one, into a circle).
    fn chain_arcs(&mut self, chain: &[(usize, bool)], closed: bool, options: &Options) {
        let (max_turn, min_sweep) = (options.max_turn, options.min_sweep);
        let tol = self.tol;
        // Each line's start and end along the chain: the point and where it is.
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
        let Some(sides) = chain.iter().map(along).collect::<Option<Vec<_>>>() else {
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
            w.shape = shape;
            w.ends = Some(new_ends);
            w.nodes = match nodes {
                [Some(a), Some(b)] => Some([a, b]),
                _ => None,
            };
        }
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
                    Shape::Line { .. } => 2,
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
}

fn node_at(work: &[Work], i: usize, end: usize) -> Option<usize> {
    work[i].nodes.map(|n| n[end])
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
    let mut state = State::new(curves, fixed, tol);
    if options.degenerate {
        state.degenerate();
    }
    if options.duplicates {
        state.duplicates();
    }
    if options.overlaps || options.join {
        state.lines(options.overlaps, options.join);
    }
    if options.arcs {
        state.arcs(options);
    }
    if options.overlaps || options.join {
        state.round(options.overlaps, options.join);
    }
    let welds = if options.gaps {
        state.welds()
    } else {
        Vec::new()
    };
    Plan {
        changes: state.changes,
        welds,
    }
}

#[cfg(test)]
mod tests;
