//! Clipping imported artwork to the clip paths (and masks, and the page) it was drawn
//! through, so that what comes in is what the file shows.
//!
//! Strokes are trimmed exactly: lines at the clip's edges, Béziers split there (they stay
//! Béziers). Fills are cut to a clip that is convex (the usual rectangle among them) as
//! outlines. A fill that crosses a clip of any other shape comes in whole, and is counted, so
//! the import can say so; one all outside it is left out.
//!
//! An opaque fill hides what was painted before it; [`uncovered`] splits a stroke into what
//! still shows and what the fill covers.
// Reads files from anywhere: bad input is an error or is skipped, never a panic
// (tests/import_robustness.rs). Tests may unwrap.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

use std::cell::{Cell, OnceCell};

use drift_core::polygon::area;
use drift_core::tolerance;
use drift_core::{Bounds, DVec2};
use drift_geom::BoxIndex;

use crate::vector::{Seg, Subpath};

/// Which of the rings of a filled path, or of a clip, are holes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillRule {
    /// One in another is a hole, whichever way round it runs.
    #[default]
    EvenOdd,
    /// The winding rule: only one that runs the other way round from what it is in.
    Winding,
}

/// A clip with fewer edges than this has them all tested, without an index.
const INDEXED: usize = 64;

/// A clipping region: its outline as one or more rings of points (inside is where an odd
/// number of them surround a point, or, by the winding rule, where they go round it).
pub struct Clip {
    rings: Vec<Vec<DVec2>>,
    winding: bool,
    /// How many times over each edge is there, where rings drawn on themselves are kept once (else
    /// none: each is there once).
    times: Vec<i32>,
    /// For what is in any of several regions: those, and where they are. (`rings` has them all.)
    parts: Option<(Vec<Clip>, BoxIndex)>,
    /// Made when first asked for, if there are [`INDEXED`] edges or more.
    index: OnceCell<Edges>,
    /// How many of its edges have been looked at.
    looked: Cell<usize>,
    convex: bool,
    /// An upright rectangle, from corner to corner (what most clips are).
    rect: Option<(DVec2, DVec2)>,
}

impl std::fmt::Debug for Clip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Clip")
            .field("rings", &self.rings)
            .field("winding", &self.winding)
            .field("parts", &self.parts.as_ref().map(|(parts, _)| parts))
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
thread_local! {
    /// How many edges of clips have been looked at.
    static LOOKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A clip's edges, and where they are.
struct Edges {
    edges: Vec<(DVec2, DVec2)>,
    boxes: BoxIndex,
    /// The furthest right any reaches.
    right: f64,
}

/// How many paths clipping changed, and texts it left out, over a whole drawing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClipCount {
    pub trimmed: usize,
    pub hidden: usize,
    pub whole: usize,
    pub texts: usize,
}

impl ClipCount {
    pub fn add(&mut self, c: Clipped) {
        self.trimmed += usize::from(c.trimmed && !c.hidden);
        self.hidden += usize::from(c.hidden);
        self.whole += usize::from(c.whole);
    }

    /// The same for a path that may only be stroked. [`clip_paint`] works out a fill for every
    /// path, so one with none (`filled` false) isn't counted as a fill that came in whole.
    pub fn add_painted(&mut self, c: Clipped, filled: bool) {
        self.add(Clipped {
            whole: c.whole && filled,
            ..c
        });
    }
}

/// What clipping did to a painted path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clipped {
    /// It was cut at a clip's edge.
    pub trimmed: bool,
    /// Wholly outside a clip, so left out.
    pub hidden: bool,
    /// A fill crossing a clip too intricate to cut: it came in whole.
    pub whole: bool,
}

impl Clip {
    /// A rectangle, from corner to corner.
    pub fn rect(a: DVec2, b: DVec2) -> Clip {
        let (lo, hi) = (a.min(b), a.max(b));
        Clip {
            rings: vec![vec![lo, DVec2::new(hi.x, lo.y), hi, DVec2::new(lo.x, hi.y)]],
            winding: false,
            times: Vec::new(),
            parts: None,
            index: OnceCell::new(),
            looked: Cell::new(0),
            convex: true,
            rect: Some((lo, hi)),
        }
    }

    /// The region inside subpaths (each as a closed ring), a ring in another being a hole.
    /// `None` if they enclose nothing.
    pub fn from_subpaths(subpaths: &[Subpath]) -> Option<Clip> {
        Clip::from_rings(rings(subpaths))
    }

    /// The same by the winding rule, under which a ring is a hole only if it runs the other way
    /// round from what it is in, and rings that cross are one region.
    pub fn from_subpaths_winding(subpaths: &[Subpath]) -> Option<Clip> {
        let mut rings = rings(subpaths);
        // One convex ring with the others in it, none a hole, is all of it: fills can be cut to
        // that.
        let size = |k: &usize| rings.get(*k).map_or(0.0, |r| area(r).abs());
        if rings.len() > 1
            && let Some(k) = (0..rings.len()).max_by(|a, b| size(a).total_cmp(&size(b)))
            && holds_rings(&rings[k], &rings)
        {
            rings = vec![rings.swap_remove(k)];
        }
        let mut clip = Clip::from_rings(rings)?;
        clip.winding = true;
        Some(clip)
    }

    /// The region a clipping path makes, by its rule.
    pub(crate) fn by_rule(subpaths: &[Subpath], rule: FillRule) -> Option<Clip> {
        match rule {
            FillRule::EvenOdd => Clip::from_subpaths(subpaths),
            FillRule::Winding => Clip::from_subpaths_winding(subpaths),
        }
    }

    /// What is in any of several regions. `None` if there are none.
    pub(crate) fn any_of(mut parts: Vec<Clip>) -> Option<Clip> {
        if parts.len() < 2 {
            return parts.pop();
        }
        // One convex region with the others in it is all of it: fills can be cut to that.
        let size = |k: &usize| parts[*k].rings.first().map_or(0.0, |r| area(r).abs());
        let largest = (0..parts.len())
            .filter(|k| parts[*k].convex)
            .max_by(|a, b| size(a).total_cmp(&size(b)));
        let rings: Vec<&[Vec<DVec2>]> = parts.iter().map(|p| &p.rings[..]).collect();
        if let Some(k) = largest
            && holds(&rings[k][0], &rings)
        {
            return Some(parts.swap_remove(k));
        }
        let mut all = Clip::from_rings(parts.iter().flat_map(|p| p.rings.clone()).collect())?;
        // (Its edges can have the inside on both sides, as by the winding rule.)
        all.winding = true;
        let boxes = BoxIndex::new(parts.iter().map(|p| {
            let (min, max) = p.bounds();
            Bounds { min, max }
        }));
        all.parts = Some((parts, boxes));
        Some(all)
    }

    /// What a path fills, by its rule.
    pub(crate) fn filled(subpaths: &[Subpath], rule: FillRule) -> Option<Clip> {
        let mut clip = Clip::from_subpaths(subpaths)?;
        clip.winding = rule == FillRule::Winding;
        Some(clip)
    }

    fn from_rings(rings: Vec<Vec<DVec2>>) -> Option<Clip> {
        if rings.is_empty() {
            return None;
        }
        let convex = rings.len() == 1 && is_convex(&rings[0]);
        // Four corners square to the axes: a rectangle.
        let rect = (rings.len() == 1 && rings[0].len() == 4)
            .then(|| {
                let r = &rings[0];
                let upright = (0..4).all(|i| {
                    let d = r[(i + 1) % 4] - r[i];
                    d.x.abs() < tolerance::SAME || d.y.abs() < tolerance::SAME
                });
                upright.then(|| {
                    let lo = r.iter().fold(DVec2::splat(f64::MAX), |m, p| m.min(*p));
                    let hi = r.iter().fold(DVec2::splat(f64::MIN), |m, p| m.max(*p));
                    (lo, hi)
                })
            })
            .flatten();
        Some(Clip {
            rings,
            winding: false,
            times: Vec::new(),
            parts: None,
            index: OnceCell::new(),
            looked: Cell::new(0),
            convex,
            rect,
        })
    }

    /// Whether every point is inside, for a rectangle (curves stay within their handles).
    fn holds_all(&self, mut points: impl Iterator<Item = DVec2>) -> bool {
        self.rect.is_some_and(|(lo, hi)| {
            let eps = tolerance::same((hi - lo).max_element());
            points.all(|p| {
                p.x >= lo.x - eps && p.x <= hi.x + eps && p.y >= lo.y - eps && p.y <= hi.y + eps
            })
        })
    }

    /// Every edge that may meet `area`, with its number, given to `test`: all of them, for a small clip.
    fn near(&self, area: impl FnOnce(f64) -> Bounds, mut test: impl FnMut(usize, DVec2, DVec2)) {
        let mut test = |k, a, b| {
            self.looked.set(self.looked.get() + 1);
            test(k, a, b);
        };
        #[cfg(test)]
        let mut test = |k, a, b| {
            LOOKED.with(|n| n.set(n.get() + 1));
            test(k, a, b);
        };
        if self.rings.iter().map(Vec::len).sum::<usize>() < INDEXED {
            (self.edges().enumerate()).for_each(|(k, (a, b))| test(k, a, b));
            return;
        }
        let index = self.index.get_or_init(|| {
            let edges: Vec<(DVec2, DVec2)> = self.edges().collect();
            // (An edge is crossed a touch past its ends, too: see `crossings`.)
            let boxes = BoxIndex::new(edges.iter().map(|(a, b)| {
                let slack = DVec2::splat(a.distance(*b) * tolerance::SAME * 2.0);
                Bounds {
                    min: a.min(*b) - slack,
                    max: a.max(*b) + slack,
                }
            }));
            let right = self.bounds().1.x;
            Edges {
                edges,
                boxes,
                right,
            }
        });
        for k in index.boxes.near(&area(index.right)) {
            let (a, b) = index.edges[k];
            test(k, a, b);
        }
    }

    /// Whether a point is inside: over all the rings together, so one inside a hole is outside.
    pub fn contains(&self, p: DVec2) -> bool {
        if let Some((parts, boxes)) = &self.parts {
            let near = boxes.near(&Bounds::from_point(p));
            return near.into_iter().any(|k| parts[k].contains(p));
        }
        self.inside(self.turns(p))
    }

    /// How often the edges go round a point: anticlockwise, less clockwise, by the winding rule.
    fn turns(&self, p: DVec2) -> i32 {
        let mut turns = 0;
        self.near(
            |right| Bounds {
                min: p,
                max: DVec2::new(right.max(p.x), p.y),
            },
            |k, a, b| {
                if (a.y > p.y) != (b.y > p.y) && left_of(p, a, b) {
                    turns += self.turn(a, b) * self.times.get(k).copied().unwrap_or(1);
                }
            },
        );
        turns
    }

    /// See [`winding_rings`].
    fn told_apart(&self, budget: usize) -> Option<Vec<Option<(bool, DVec2)>>> {
        let spend = |n: usize| {
            self.looked.set(self.looked.get().saturating_add(n));
            (self.looked.get() <= budget).then_some(())
        };
        let edges: Vec<(usize, DVec2, DVec2)> = (self.rings.iter().enumerate())
            .flat_map(|(k, r)| (0..r.len()).map(move |i| (k, r[i], r[(i + 1) % r.len()])))
            .filter(|(_, a, b)| a.distance(*b) >= tolerance::SAME)
            .collect();
        let around = |a: DVec2, b: DVec2| Bounds {
            min: a.min(b) - BESIDE,
            max: a.max(b) + BESIDE,
        };
        let boxes = BoxIndex::new(edges.iter().map(|(_, a, b)| around(*a, *b)));
        let mut found: Vec<Ring> = Vec::with_capacity(self.rings.len());
        let mut rest = &edges[..];
        for (k, ring) in self.rings.iter().enumerate() {
            let (mine, others) = rest.split_at(rest.partition_point(|e| e.0 == k));
            rest = others;
            // One that nothing touches, itself neither, is the same all along.
            let mut corners = std::collections::HashSet::new();
            let mut alone = mine.iter().all(|(_, a, _)| corners.insert(bits(*a)));
            for (_, a, b) in mine {
                if alone {
                    let near = boxes.near(&around(*a, *b));
                    spend(near.len())?;
                    alone = near.iter().all(|n| edges[*n].0 == k)
                        && self.crossings(*a, &Seg::Line(*b)).is_empty();
                }
            }
            let turn = if area(ring) < 0.0 { -1.0 } else { 1.0 };
            let (mut outline, mut hole, mut nothing) = (false, false, false);
            let mut inner = Vec::new();
            for (_, a, b) in mine {
                let (a, b) = (*a, *b);
                let mut at = vec![0.0];
                at.extend(self.crossings(a, &Seg::Line(b)));
                at.push(1.0);
                let far = a.abs().max(b.abs()).max_element();
                let length = a.distance(b);
                let off = BESIDE.min(length / 100.0).max(tolerance::same(far));
                // Its own inside is on the left of a ring that runs anticlockwise.
                let aside = (b - a).perp().normalize_or_zero() * turn * off;
                for w in at.windows(2) {
                    if (w[1] - w[0]) * length < off * 2.0 {
                        continue;
                    }
                    let p = a + (b - a) * ((w[0] + w[1]) / 2.0);
                    match (self.turns(p + aside) != 0, self.turns(p - aside) != 0) {
                        (true, false) => outline = true,
                        (false, true) => hole = true,
                        (false, false) => nothing = true,
                        (true, true) => {}
                    }
                    inner.push(p + aside);
                }
                spend(0)?;
                if alone && !inner.is_empty() {
                    break;
                }
            }
            if outline && hole {
                return None;
            }
            found.push(Ring {
                filled: outline || !(hole || nothing),
                covered: !(outline || hole || nothing || inner.is_empty()),
                inner,
            });
        }
        let size: Vec<f64> = self.rings.iter().map(|r| area(r).abs()).collect();
        let outlines = BoxIndex::new(self.rings.iter().map(|r| {
            let mut b = Bounds::EMPTY;
            r.iter().for_each(|p| b.include(*p));
            b
        }));
        let mut out = Vec::with_capacity(found.len());
        for (k, ring) in found.iter().enumerate() {
            let probe = ring.inner.first().copied();
            let probe = probe.or(self.rings[k].first().copied()).unwrap_or_default();
            let mut drop = false;
            if ring.covered {
                // What it is directly in fills it already, unless that is a hole.
                let mut round = outlines.near(&Bounds::from_point(probe));
                round.retain(|&j| (size[j], k) > (size[k], j));
                round.sort_by(|a, b| size[*a].total_cmp(&size[*b]));
                for j in round {
                    spend(self.rings[j].len() * ring.inner.len())?;
                    let within = |p: &DVec2| drift_core::polygon::contains(&self.rings[j], *p);
                    if ring.inner.iter().all(within) {
                        drop = found[j].filled;
                        break;
                    }
                }
            }
            out.push((!drop).then_some((ring.filled, probe)));
        }
        Some(out)
    }

    /// What an edge to the right of a point adds to its count, and what a count means.
    fn turn(&self, a: DVec2, b: DVec2) -> i32 {
        if self.winding && b.y < a.y { -1 } else { 1 }
    }

    fn inside(&self, turns: i32) -> bool {
        if self.winding {
            turns != 0
        } else {
            turns % 2 != 0
        }
    }

    /// [`Clip::contains`] for points in order along a straight line. A line can cross an
    /// intricate clip thousands of times, so the edges are gone through once for all the
    /// pieces: each counts for a run of them.
    fn contains_along(&self, points: &[DVec2]) -> Vec<bool> {
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return Vec::new();
        };
        if points.len() < 3 || !points.iter().all(|p| p.is_finite()) {
            return points.iter().map(|p| self.contains(*p)).collect();
        }
        let mut change = vec![0; points.len() + 1];
        if let Some((parts, boxes)) = &self.parts {
            for k in boxes.near(&Bounds {
                min: first.min(*last),
                max: first.max(*last),
            }) {
                // Where the line goes in and out of this one.
                let mut turned = parts[k].turned_along(points, *first, *last);
                turned.sort_unstable_by_key(|(at, _)| *at);
                let (mut turns, mut within) = (0, false);
                for here in turned.chunk_by(|a, b| a.0 == b.0) {
                    turns += here.iter().map(|(_, by)| by).sum::<i32>();
                    if parts[k].inside(turns) != within {
                        within = !within;
                        change[here[0].0] += if within { 1 } else { -1 };
                    }
                }
            }
        } else {
            for (at, by) in self.turned_along(points, *first, *last) {
                change[at] += by;
            }
        }
        let mut turns = 0;
        change[..points.len()]
            .iter()
            .map(|c| {
                turns += c;
                self.inside(turns)
            })
            .collect()
    }

    /// Where, among points in order along a straight line, the count of how often the edges go
    /// round them changes, and by how much.
    fn turned_along(&self, points: &[DVec2], first: DVec2, last: DVec2) -> Vec<(usize, i32)> {
        let rising = first.y <= last.y;
        let mut change = Vec::new();
        self.near(
            |right| {
                let (lo, hi) = (first.min(last), first.max(last));
                Bounds {
                    min: lo,
                    max: DVec2::new(right.max(hi.x), hi.y),
                }
            },
            |_, a, b| {
                // The points level with the edge.
                let (low, high) = (a.y.min(b.y), a.y.max(b.y));
                let (from, to) = if rising {
                    (
                        points.partition_point(|p| p.y < low),
                        points.partition_point(|p| p.y < high),
                    )
                } else {
                    (
                        points.partition_point(|p| p.y >= high),
                        points.partition_point(|p| p.y >= low),
                    )
                };
                let level = points.get(from..to).unwrap_or_default();
                let (Some(start), Some(end)) = (level.first(), level.last()) else {
                    return;
                };
                // Of those, the ones left of it: all, none, or up to where the lines cross.
                let (at_start, at_end) = (left_of(*start, a, b), left_of(*end, a, b));
                let (from, to) = if at_start == at_end {
                    (from, if at_start { to } else { from })
                } else {
                    let k = from + level.partition_point(|p| left_of(*p, a, b) == at_start);
                    if at_start { (from, k) } else { (k, to) }
                };
                if from != to {
                    change.extend([(from, self.turn(a, b)), (to, -self.turn(a, b))]);
                }
            },
        );
        change
    }

    /// How far a point is from the region's outline.
    fn distance_to_edge(&self, p: DVec2) -> f64 {
        self.edges()
            .map(|(a, b)| {
                let d = b - a;
                let t = ((p - a).dot(d)
                    / d.length_squared().max(tolerance::NONE * tolerance::NONE))
                .clamp(0.0, 1.0);
                p.distance(a + d * t)
            })
            .fold(f64::INFINITY, f64::min)
    }

    /// Whether a point is inside, further than `margin` from the outline.
    pub fn covers(&self, p: DVec2, margin: f64) -> bool {
        self.contains(p) && self.distance_to_edge(p) > margin
    }

    /// Its bounding box, corner to corner.
    pub fn bounds(&self) -> (DVec2, DVec2) {
        self.rings.iter().flatten().fold(
            (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)),
            |(lo, hi), p| (lo.min(*p), hi.max(*p)),
        )
    }

    fn edges(&self) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
        self.rings
            .iter()
            .flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])))
    }

    /// Where along a segment it crosses the clip's edges (parameters strictly inside 0–1).
    fn crossings(&self, from: DVec2, seg: &Seg) -> Vec<f64> {
        let mut ts = Vec::new();
        let area = |_| match *seg {
            Seg::Line(to) => Bounds {
                min: from.min(to),
                max: from.max(to),
            },
            // (A curve stays within its handles.)
            Seg::Cubic(a, b, to) => Bounds {
                min: from.min(a).min(b).min(to),
                max: from.max(a).max(b).max(to),
            },
        };
        self.near(area, |_, e0, e1| {
            let d = e1 - e0;
            let len2 = d.length_squared();
            if len2 < tolerance::NONE * tolerance::NONE {
                return;
            }
            // Which side of the edge's line a point is on, and whether it's along the edge.
            let side = |p: DVec2| (p - e0).perp_dot(d);
            let on_edge = |p: DVec2| {
                (-tolerance::SAME..=1.0 + tolerance::SAME).contains(&((p - e0).dot(d) / len2))
            };
            let at = |t: f64| point(from, seg, t);
            let mut push = |t: f64| {
                if t > tolerance::SAME && t < 1.0 - tolerance::SAME && on_edge(at(t)) {
                    ts.push(t);
                }
            };
            match *seg {
                Seg::Line(to) => {
                    let (s0, s1) = (side(from), side(to));
                    if (s0 < 0.0) != (s1 < 0.0) && (s0 - s1).abs() > 0.0 {
                        push(s0 / (s0 - s1));
                    }
                }
                Seg::Cubic(..) => {
                    // Sign changes along the curve, found by sampling, then narrowed down.
                    const N: usize = 32;
                    let mut t0 = 0.0;
                    let mut s0 = side(at(0.0));
                    for k in 1..=N {
                        let t1 = k as f64 / N as f64;
                        let s1 = side(at(t1));
                        if (s0 < 0.0) != (s1 < 0.0) {
                            let (mut lo, mut hi) = (t0, t1);
                            for _ in 0..48 {
                                let mid = (lo + hi) / 2.0;
                                if (side(at(mid)) < 0.0) == (s0 < 0.0) {
                                    lo = mid;
                                } else {
                                    hi = mid;
                                }
                            }
                            push((lo + hi) / 2.0);
                        }
                        t0 = t1;
                        s0 = s1;
                    }
                }
            }
        });
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|a, b| (*a - *b).abs() < tolerance::SAME);
        ts
    }
}

/// Whether a point is left of an edge it is level with.
fn left_of(p: DVec2, a: DVec2, b: DVec2) -> bool {
    p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
}

/// Whether `outer`, which is among `rings`, is convex and has them all in it, running the same
/// way round.
fn holds_rings(outer: &[DVec2], rings: &[Vec<DVec2>]) -> bool {
    let turn = area(outer).signum();
    rings.iter().all(|r| area(r).signum() == turn) && is_convex(outer) && holds(outer, &[rings])
}

/// Whether a convex ring has all of these in it.
fn holds(outer: &[DVec2], rings: &[&[Vec<DVec2>]]) -> bool {
    /// The most work this is worth: past it the clip is taken as an intricate one.
    const MOST: usize = 1_000_000;
    let points = rings.iter().copied().flatten().map(Vec::len).sum::<usize>();
    let turn = area(outer).signum();
    points * outer.len() <= MOST
        && rings.iter().copied().flatten().flatten().all(|p| {
            (0..outer.len()).all(|i| {
                let (a, b) = (outer[i], outer[(i + 1) % outer.len()]);
                (b - a).perp_dot(*p - a) * turn >= -tolerance::SAME * a.distance(b)
            })
        })
}

/// Subpaths as closed rings of points, those that enclose nothing left out.
fn rings(subpaths: &[Subpath]) -> Vec<Vec<DVec2>> {
    subpaths
        .iter()
        .map(|s| {
            let mut ring = vec![s.start];
            let mut from = s.start;
            for seg in &s.segs {
                match *seg {
                    Seg::Line(p) => ring.push(p),
                    Seg::Cubic(c1, c2, p) => ring.extend(
                        drift_core::Shape::Bezier {
                            p: [from, c1, c2, p],
                        }
                        .flatten(drift_core::tolerance::FLATTEN_MM)
                        .into_iter()
                        .skip(1),
                    ),
                }
                from = seg.end();
            }
            if ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
            ring.dedup_by(|a, b| a.distance(*b) < tolerance::SAME);
            ring
        })
        .filter(|r| r.len() >= 3 && area(r).abs() > tolerance::NONE)
        .collect()
}

fn point(from: DVec2, seg: &Seg, t: f64) -> DVec2 {
    match *seg {
        Seg::Line(to) => from + (to - from) * t,
        Seg::Cubic(c1, c2, p) => drift_core::shape::bezier_point(&[from, c1, c2, p], t),
    }
}

/// The part of a segment from `t0` to `t1`.
fn piece(from: DVec2, seg: &Seg, t0: f64, t1: f64) -> (DVec2, Seg) {
    match *seg {
        Seg::Line(_) => (point(from, seg, t0), Seg::Line(point(from, seg, t1))),
        Seg::Cubic(c1, c2, p) => {
            let q = drift_core::shape::bezier_piece(&[from, c1, c2, p], t0, t1);
            (q[0], Seg::Cubic(q[1], q[2], q[3]))
        }
    }
}

/// Whether a ring turns one way all along, and once round (a star turns twice).
fn is_convex(ring: &[DVec2]) -> bool {
    let n = ring.len();
    let mut sign = 0.0;
    let mut round = 0.0;
    for i in 0..n {
        let (a, b, c) = (ring[i], ring[(i + 1) % n], ring[(i + 2) % n]);
        let turn = (b - a).perp_dot(c - b);
        if turn.abs() < tolerance::NONE {
            continue;
        }
        if sign == 0.0 {
            sign = turn.signum();
        } else if turn.signum() != sign {
            return false;
        }
        round += turn.atan2((b - a).dot(c - b)).abs();
    }
    round < std::f64::consts::TAU * 1.5
}

/// A stroked subpath's parts inside a clip: whole if it doesn't cross the clip's edges,
/// otherwise the runs between crossings that are inside.
fn stroke_inside(s: &Subpath, clip: &Clip) -> (Vec<Subpath>, bool) {
    let (inside, outside, cut) = split(s, clip, |points, straight| {
        if straight {
            clip.contains_along(points)
        } else {
            points.iter().map(|p| clip.contains(*p)).collect()
        }
    });
    (inside, cut || !outside.is_empty())
}

/// A stroked subpath's parts that still show once an opaque fill over `cover` is painted,
/// and those it covers. A piece within `margin` of the fill's outline (half the stroke's
/// width, say: it shows along the edge) still shows.
pub fn uncovered(s: &Subpath, cover: &Clip, margin: f64) -> (Vec<Subpath>, Vec<Subpath>) {
    let (covered, shown, _) = split(s, cover, |points, _| {
        points.iter().map(|p| cover.covers(*p, margin)).collect()
    });
    (shown, covered)
}

/// A subpath split where it crosses a region's edges into the runs where `keep` holds and
/// the runs where it doesn't, and whether it was split. Not split, it is wholly in one or the
/// other. `keep` is asked about each segment's pieces by their middles, in order, and told
/// whether the segment is a straight line.
fn split(
    s: &Subpath,
    clip: &Clip,
    keep: impl Fn(&[DVec2], bool) -> Vec<bool>,
) -> (Vec<Subpath>, Vec<Subpath>, bool) {
    // Runs of each kind (kept, then not), and the one each is building.
    let mut runs: [Vec<Subpath>; 2] = [Vec::new(), Vec::new()];
    let mut open: [Option<Subpath>; 2] = [None, None];
    let mut cut = false;
    let mut from = s.start;
    let mut segs: Vec<Seg> = s.segs.clone();
    // A closed subpath's closing edge, as a segment of its own.
    let end = segs.last().map_or(s.start, Seg::end);
    if s.closed && end.distance(s.start) > tolerance::SAME {
        segs.push(Seg::Line(s.start));
    }
    for seg in &segs {
        let mut ts = vec![0.0];
        let crossings = clip.crossings(from, seg);
        // (By the winding rule an edge can have the inside on both its sides.)
        cut |= !crossings.is_empty() && !clip.winding;
        ts.extend(crossings);
        ts.push(1.0);
        let spans: Vec<(f64, f64)> = ts
            .windows(2)
            .map(|w| (w[0], w[1]))
            .filter(|(t0, t1)| t1 - t0 >= tolerance::NONE)
            .collect();
        let middles: Vec<DVec2> = spans
            .iter()
            .map(|(t0, t1)| point(from, seg, (t0 + t1) / 2.0))
            .collect();
        let kept = keep(&middles, matches!(seg, Seg::Line(_)));
        let mut pieces: Vec<(f64, f64, bool)> = Vec::with_capacity(spans.len());
        for ((t0, t1), kept) in spans.into_iter().zip(kept) {
            match pieces.last_mut() {
                Some(last) if clip.winding && last.2 == kept => last.1 = t1,
                _ => pieces.push((t0, t1, kept)),
            }
        }
        for (t0, t1, kept) in pieces {
            let kind = usize::from(!kept);
            // The other kind's run ends here.
            if let Some(run) = open[1 - kind].take() {
                runs[1 - kind].push(run);
            }
            let (start, part) = piece(from, seg, t0, t1);
            match &mut open[kind] {
                Some(run) => run.segs.push(part),
                None => {
                    open[kind] = Some(Subpath {
                        start,
                        segs: vec![part],
                        closed: false,
                    })
                }
            }
        }
        from = seg.end();
    }
    for kind in 0..2 {
        if let Some(run) = open[kind].take() {
            runs[kind].push(run);
        }
    }
    let [kept, other] = runs;
    if other.is_empty() && !cut {
        return (vec![s.clone()], Vec::new(), false);
    }
    if kept.is_empty() && !cut {
        return (Vec::new(), vec![s.clone()], false);
    }
    // A closed subpath cut open: its last run carries on into its first.
    let rejoin = |mut runs: Vec<Subpath>| {
        if s.closed
            && runs.len() > 1
            && let (Some(last), Some(first)) = (runs.last(), runs.first())
            && last
                .segs
                .last()
                .map_or(last.start, Seg::end)
                .distance(first.start)
                < tolerance::SAME
        {
            #[allow(clippy::expect_used)] // There are more than one.
            let last = runs.pop().expect("runs");
            let first = runs.remove(0);
            let mut joined = last;
            joined.segs.extend(first.segs);
            runs.insert(0, joined);
        }
        runs
    };
    (rejoin(kept), rejoin(other), true)
}

/// Whether a fill has any area inside a clip. A sliver along an edge they share, narrower than
/// [`BESIDE`], is none.
fn shares_area(fill: &[Subpath], rule: FillRule, clip: &Clip) -> bool {
    let Some(region) = Clip::filled(fill, rule) else {
        // (It has no area at all.)
        return fill.iter().any(|s| !stroke_inside(s, clip).0.is_empty());
    };
    let ((lo, hi), (clip_lo, clip_hi)) = (region.bounds(), clip.bounds());
    if hi.x < clip_lo.x || hi.y < clip_lo.y || lo.x > clip_hi.x || lo.y > clip_hi.y {
        return false;
    }
    // Some of the clip lies along the fill's outline, on its inner side; or the fill holds a
    // ring of the clip, whose outline it then doesn't cross: any one edge of the ring tells.
    region
        .edges()
        .any(|(a, b)| meets_beside(a, b, &region, clip))
        || clip.rings.iter().any(|r| {
            let longest = (0..r.len())
                .map(|i| (r[i], r[(i + 1) % r.len()]))
                .max_by(|(a, b), (c, d)| a.distance(*b).total_cmp(&c.distance(*d)));
            longest.is_some_and(|(a, b)| meets_beside(a, b, clip, &region))
        })
}

/// The rings of a path filled by the winding rule, each with a point just inside it: whether it
/// is the outline of something filled or a hole. `None` for one that makes no difference, in the
/// midst of what others fill. `None` altogether where a ring is both, as where rings that run
/// against each other cross, or where it is more work than `budget` (edges looked at, taken off
/// it).
pub(crate) fn winding_rings(
    rings: Vec<Vec<DVec2>>,
    budget: &mut usize,
) -> Option<Vec<Option<(bool, DVec2)>>> {
    // One drawn many times over is looked at once, counting for as many: each would meet all the
    // others, along all of it.
    let mut seen = std::collections::HashMap::new();
    let mut once: Vec<Vec<DVec2>> = Vec::new();
    let mut times: Vec<i32> = Vec::new();
    // (Of those there are, which each is, if it is the first of them.)
    let first: Vec<Option<usize>> = (rings.into_iter())
        .map(|ring| {
            let key: Vec<_> = ring.iter().map(|p| bits(*p)).collect();
            let k = *seen.entry(key).or_insert(once.len());
            if let Some(n) = times.get_mut(k) {
                *n += 1;
                return None;
            }
            once.push(ring);
            times.push(1);
            Some(k)
        })
        .collect();
    let times = (once.iter().zip(&times))
        .flat_map(|(ring, n)| std::iter::repeat_n(*n, ring.len()))
        .collect();
    let mut region = Clip::from_rings(once)?;
    region.winding = true;
    region.times = times;
    let found = region.told_apart(*budget);
    *budget = budget.saturating_sub(region.looked.get());
    let found = found?;
    Some(
        (first.into_iter())
            .map(|k| found.get(k?).copied().flatten())
            .collect(),
    )
}

/// A point as it is stored, to tell whether another is the very same.
fn bits(p: DVec2) -> (u64, u64) {
    (p.x.to_bits(), p.y.to_bits())
}

/// What is known of a ring: whether it is filled, whether what is filled goes on past it all
/// round, and points just inside it, one for each stretch of it that is looked at.
struct Ring {
    filled: bool,
    covered: bool,
    inner: Vec<DVec2>,
}

/// How far beside an edge is looked at, to tell what is on each side of it (points or
/// millimetres, as the file has it): over the rounding of the coordinates files give, and
/// under anything seen.
const BESIDE: f64 = 1e-3;

/// Whether what lies just inside `own`, along its edge from `a` to `b`, is in `other`
/// anywhere.
fn meets_beside(a: DVec2, b: DVec2, own: &Clip, other: &Clip) -> bool {
    let mut at = vec![0.0];
    at.extend(other.crossings(a, &Seg::Line(b)));
    at.push(1.0);
    // (A piece cut off shorter than that is such a sliver's end.)
    let short = |w: &[f64]| at.len() > 2 && (w[1] - w[0]) * a.distance(b) < BESIDE;
    let middles: Vec<DVec2> = at
        .windows(2)
        .filter(|w| !short(w))
        .map(|w| a + (b - a) * ((w[0] + w[1]) / 2.0))
        .collect();
    let far = a.abs().max(b.abs()).max_element();
    let aside = (b - a).perp().normalize_or_zero() * BESIDE.max(tolerance::same(far));
    let beside = |d: DVec2| -> Vec<DVec2> { middles.iter().map(|p| *p + d).collect() };
    let (left, right) = (beside(aside), beside(-aside));
    let (own_left, own_right) = (own.contains_along(&left), own.contains_along(&right));
    let (in_left, in_right) = (other.contains_along(&left), other.contains_along(&right));
    // (Where it is too thin to have an inside to look at, the edge itself.)
    let on_edge = other.contains_along(&middles);
    (0..middles.len()).any(|k| match (own_left[k], own_right[k]) {
        (false, false) => on_edge[k],
        (l, r) => (l && in_left[k]) || (r && in_right[k]),
    })
}

/// A filled subpath cut to a convex clip, as an outline of points (Sutherland–Hodgman).
fn fill_inside(s: &Subpath, clip: &Clip) -> Option<Subpath> {
    let mut ring = Clip::from_subpaths(std::slice::from_ref(s))?
        .rings
        .remove(0);
    let edge_ring = &clip.rings[0];
    // Keep the clip's ring anticlockwise, so inside is to the left of each edge.
    let ccw = area(edge_ring) > 0.0;
    let n = edge_ring.len();
    for i in 0..n {
        let (a, b) = if ccw {
            (edge_ring[i], edge_ring[(i + 1) % n])
        } else {
            (edge_ring[(i + 1) % n], edge_ring[i])
        };
        let inside = |p: DVec2| (b - a).perp_dot(p - a) >= -tolerance::NONE;
        let cross = |p: DVec2, q: DVec2| {
            let (sp, sq) = ((b - a).perp_dot(p - a), (b - a).perp_dot(q - a));
            p + (q - p) * (sp / (sp - sq))
        };
        let input = std::mem::take(&mut ring);
        for k in 0..input.len() {
            let (p, q) = (input[k], input[(k + 1) % input.len()]);
            match (inside(p), inside(q)) {
                (true, true) => ring.push(q),
                (true, false) => ring.push(cross(p, q)),
                (false, true) => {
                    ring.push(cross(p, q));
                    ring.push(q);
                }
                (false, false) => {}
            }
        }
        if ring.len() < 3 {
            return None;
        }
    }
    ring.dedup_by(|a, b| a.distance(*b) < tolerance::SAME);
    (ring.len() >= 3 && area(&ring).abs() > tolerance::NONE).then(|| Subpath {
        start: ring[0],
        segs: ring[1..].iter().map(|p| Seg::Line(*p)).collect(),
        closed: true,
    })
}

/// Whether any of a line of text shows through clips: its letters, from `start` to `end` along
/// the baseline and `up` to the top of its capitals. It comes in whole if so.
pub fn shows_text(clips: &[std::rc::Rc<Clip>], start: DVec2, end: DVec2, up: DVec2) -> bool {
    // A little inside the letters, so text that only touches an edge doesn't show.
    let inset = (end - start).normalize_or_zero() * up.length().min(start.distance(end)) * 0.1;
    let (a, b) = (start + inset + up * 0.1, end - inset + up * 0.1);
    let letters = Subpath {
        start: a,
        segs: [b, b + up * 0.8, a + up * 0.8].map(Seg::Line).to_vec(),
        closed: true,
    };
    clips.iter().all(|clip| {
        // (All in a rectangle, as most text is.)
        let corners = std::iter::once(a).chain(letters.segs.iter().map(Seg::end));
        clip.holds_all(corners)
            || !stroke_inside(&letters, clip).0.is_empty()
            // A clip small enough to be among the letters.
            || Clip::from_subpaths(std::slice::from_ref(&letters)).is_some_and(|letters| {
                let mut firsts = clip.rings.iter().filter_map(|r| r.first());
                firsts.any(|p| letters.contains(*p))
            })
    })
}

/// A painted path's subpaths seen through clips: those to stroke, and those to fill.
pub fn clip_paint(
    subpaths: &[Subpath],
    clips: &[std::rc::Rc<Clip>],
) -> (Vec<Subpath>, Vec<Subpath>, Clipped) {
    clip_painted(subpaths, clips, true, Some(FillRule::EvenOdd))
}

/// The same for a path that may be only stroked or only filled (by the rule given): what it
/// isn't is empty, and isn't worked out.
pub fn clip_painted(
    subpaths: &[Subpath],
    clips: &[std::rc::Rc<Clip>],
    stroked: bool,
    filled: Option<FillRule>,
) -> (Vec<Subpath>, Vec<Subpath>, Clipped) {
    let painted = |it: bool| if it { subpaths.to_vec() } else { Vec::new() };
    let (mut stroke, mut fill) = (painted(stroked), painted(filled.is_some()));
    let mut outcome = Clipped::default();
    for clip in clips {
        // Wholly inside a rectangle (the page, most clips): nothing to do.
        let points = stroke.iter().chain(&fill).flat_map(|s| {
            std::iter::once(s.start).chain(s.segs.iter().flat_map(|g| match *g {
                Seg::Line(p) => vec![p],
                Seg::Cubic(a, b, p) => vec![a, b, p],
            }))
        });
        if clip.holds_all(points) {
            continue;
        }
        let mut next = Vec::new();
        for s in &stroke {
            let (parts, cut) = stroke_inside(s, clip);
            outcome.trimmed |= cut;
            next.extend(parts);
        }
        stroke = next;
        let Some(rule) = filled else {
            continue;
        };
        // A fill: as it is where no edge of it crosses the clip and it's inside, and gone where
        // it's outside. One that crosses is cut to the clip, or is whole if that isn't convex.
        let crosses = fill
            .iter()
            .any(|s| stroke_inside(s, clip).1 || s.segs.is_empty());
        // (One that comes in whole isn't trimmed.)
        outcome.trimmed |= crosses && clip.convex;
        if !clip.convex {
            if !shares_area(&fill, rule, clip) {
                fill.clear();
            } else if crosses {
                outcome.whole = true;
            }
        } else if crosses {
            fill = fill.iter().filter_map(|s| fill_inside(s, clip)).collect();
        } else {
            let inside = fill.iter().any(|s| {
                if clip.winding {
                    // (It can start on an edge.)
                    !stroke_inside(s, clip).0.is_empty()
                } else {
                    clip.contains(s.start)
                }
            });
            let holds = clip.rings.first().and_then(|r| r.first()).is_some_and(|c| {
                Clip::filled(&fill, rule).is_some_and(|region| region.contains(*c))
            });
            if !inside && holds {
                // The clip lies within the fill: what shows is the clip's shape.
                fill = fill.iter().filter_map(|s| fill_inside(s, clip)).collect();
                outcome.trimmed = true;
            } else if !inside {
                fill.clear();
            }
        }
    }
    outcome.hidden = stroke.is_empty() && fill.is_empty() && !subpaths.is_empty();
    (stroke, fill, outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    fn v(x: f64, y: f64) -> DVec2 {
        DVec2::new(x, y)
    }

    fn line(a: DVec2, b: DVec2) -> Subpath {
        Subpath {
            start: a,
            segs: vec![Seg::Line(b)],
            closed: false,
        }
    }

    fn square(lo: f64, hi: f64) -> Subpath {
        Subpath {
            start: v(lo, lo),
            segs: vec![
                Seg::Line(v(hi, lo)),
                Seg::Line(v(hi, hi)),
                Seg::Line(v(lo, hi)),
            ],
            closed: true,
        }
    }

    #[test]
    fn strokes_are_trimmed_and_hidden_ones_left_out() {
        let clip = Rc::new(Clip::rect(v(0.0, 0.0), v(10.0, 10.0)));
        // Across: trimmed to the edges.
        let (stroke, _, out) = clip_paint(
            &[line(v(-5.0, 5.0), v(15.0, 5.0))],
            std::slice::from_ref(&clip),
        );
        assert!(out.trimmed && !out.hidden);
        assert_eq!(stroke.len(), 1);
        assert!(stroke[0].start.distance(v(0.0, 5.0)) < 1e-9);
        assert!(stroke[0].segs[0].end().distance(v(10.0, 5.0)) < 1e-9);
        // Outside: hidden.
        let (stroke, fill, out) = clip_paint(
            &[line(v(20.0, 5.0), v(30.0, 5.0))],
            std::slice::from_ref(&clip),
        );
        assert!(stroke.is_empty() && fill.is_empty() && out.hidden);
        // Inside: untouched.
        let (stroke, _, out) = clip_paint(
            &[line(v(2.0, 5.0), v(8.0, 5.0))],
            std::slice::from_ref(&clip),
        );
        assert!(!out.trimmed && stroke[0] == line(v(2.0, 5.0), v(8.0, 5.0)));
        // A curve across the edge stays a curve, split where it leaves.
        let curve = Subpath {
            start: v(5.0, 5.0),
            segs: vec![Seg::Cubic(v(10.0, 5.0), v(15.0, 5.0), v(20.0, 5.0))],
            closed: false,
        };
        let (stroke, _, _) = clip_paint(&[curve], &[clip]);
        assert!(
            matches!(stroke[0].segs[0], Seg::Cubic(_, _, end) if end.distance(v(10.0, 5.0)) < 1e-6)
        );
    }

    #[test]
    fn by_winding_only_a_ring_run_the_other_way_is_a_hole() {
        let turned = |s: &Subpath| Subpath {
            start: v(s.start.y, s.start.x),
            segs: s
                .segs
                .iter()
                .map(|g| Seg::Line(v(g.end().y, g.end().x)))
                .collect(),
            closed: true,
        };
        let (outer, inner, core) = (square(0.0, 10.0), square(2.0, 8.0), square(4.0, 6.0));
        let holds = |rings: &[Subpath], p: f64| {
            Clip::from_subpaths_winding(rings)
                .unwrap()
                .contains(v(p, p + 0.1))
        };
        let same = [outer.clone(), inner.clone()];
        assert!(holds(&same, 5.0) && !Clip::from_subpaths(&same).unwrap().contains(v(5.0, 5.1)));
        // One ring is left, so it is a rectangle fills can be cut to.
        assert!(Clip::from_subpaths_winding(&same).unwrap().convex);
        let hole = [outer.clone(), turned(&inner)];
        assert!(!holds(&hole, 5.0) && holds(&hole, 1.0));
        // An island in the hole.
        let island = [outer, turned(&inner), core];
        assert!(holds(&island, 5.0) && !holds(&island, 3.0) && holds(&island, 1.0));
    }

    fn boxed(x0: f64, y0: f64, x1: f64, y1: f64) -> Subpath {
        Subpath {
            start: v(x0, y0),
            segs: vec![
                Seg::Line(v(x1, y0)),
                Seg::Line(v(x1, y1)),
                Seg::Line(v(x0, y1)),
            ],
            closed: true,
        }
    }

    /// What of a level line at `y` shows: the runs of x.
    fn runs(clip: &Rc<Clip>, y: f64) -> Vec<(f64, f64)> {
        let across = line(v(-100.0, y), v(100.0, y));
        clip_painted(&[across], std::slice::from_ref(clip), true, None)
            .0
            .iter()
            .map(|s| {
                assert_eq!(s.segs.len(), 1, "one piece: {s:?}");
                let near = |x: f64| (x * 1e6).round() / 1e6;
                (near(s.start.x), near(s.segs[0].end().x))
            })
            .collect()
    }

    /// Shapes of boxes on a grid, by either rule, so that edges and corners meet all the time.
    #[test]
    fn several_regions_show_what_is_in_any_of_them() {
        let mut seed = 7_u32;
        let mut next = |n: u32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from((seed >> 16) % n)
        };
        for _ in 0..2000 {
            let shapes: Vec<(Vec<Subpath>, FillRule)> = (0..1 + next(3) as usize)
                .map(|_| {
                    let mut boxes = Vec::new();
                    for _ in 0..1 + next(3) as usize {
                        let (x, y) = (next(5), next(5));
                        let (w, h) = (1.0 + next(4), 1.0 + next(4));
                        boxes.push(if next(2) == 0.0 {
                            boxed(x, y, x + w, y + h)
                        } else {
                            boxed(x + w, y, x, y + h)
                        });
                    }
                    let winding = next(2) == 0.0;
                    let rule = [FillRule::EvenOdd, FillRule::Winding][usize::from(winding)];
                    (boxes, rule)
                })
                .collect();
            let parts = shapes.iter().filter_map(|(s, r)| Clip::by_rule(s, *r));
            let clip = Rc::new(Clip::any_of(parts.collect()).unwrap());
            // Boxes round a point, by hand: a turn each way.
            let turns = |s: &Subpath, p: DVec2| {
                let (a, b) = (s.start, s.segs[1].end());
                let within = p.cmpge(a.min(b)).all() && p.cmple(a.max(b)).all();
                i32::from(within) * if a.x < b.x { 1 } else { -1 }
            };
            let shows = |p: DVec2| {
                shapes.iter().any(|(boxes, rule)| match rule {
                    FillRule::Winding => boxes.iter().map(|s| turns(s, p)).sum::<i32>() != 0,
                    FillRule::EvenOdd => boxes.iter().filter(|s| turns(s, p) != 0).count() % 2 == 1,
                })
            };
            for row in 0..9 {
                let y = f64::from(row) + 0.4;
                let across = line(v(-1.0, y), v(10.0, y));
                let (shown, ..) = clip_painted(&[across], std::slice::from_ref(&clip), true, None);
                for column in 0..9 {
                    let p = v(f64::from(column) + 0.5, y);
                    assert_eq!(clip.contains(p), shows(p), "{p} {shapes:?}");
                    let ends = |s: &Subpath| (s.start.x, s.segs.last().unwrap().end().x);
                    let drawn = shown.iter().map(ends).any(|(a, b)| a < p.x && p.x < b);
                    assert_eq!(drawn, shows(p), "{p} {shapes:?}");
                }
            }
        }
    }

    #[test]
    fn by_winding_rings_that_cross_are_one_region() {
        let winding = |rings: &[Subpath]| Rc::new(Clip::from_subpaths_winding(rings).unwrap());
        // The second starts in the first; then neither starts in the other.
        for (a, b, y, wanted) in [
            (
                boxed(0.0, 0.0, 10.0, 10.0),
                boxed(5.0, 5.0, 15.0, 15.0),
                7.0,
                (0.0, 15.0),
            ),
            (
                boxed(0.0, 4.0, 10.0, 6.0),
                boxed(4.0, 0.0, 6.0, 10.0),
                5.0,
                (0.0, 10.0),
            ),
        ] {
            for rings in [[a.clone(), b.clone()], [b.clone(), a.clone()]] {
                let clip = winding(&rings);
                assert_eq!(runs(&clip, y), [wanted]);
                // Wholly inside, over the edges between them: not cut, and not said to be.
                let within = boxed(wanted.0 + 1.0, y - 0.5, wanted.1 - 1.0, y + 0.5);
                let (stroke, fill, out) =
                    clip_paint(std::slice::from_ref(&within), std::slice::from_ref(&clip));
                assert_eq!(
                    (&stroke[..], &fill[..]),
                    (&[within.clone()][..], &[within][..])
                );
                assert_eq!(out, Clipped::default());
            }
        }
        // One of them run the other way round is a hole where they share, as by even-odd.
        let mut back = boxed(5.0, 5.0, 15.0, 15.0);
        back.start = v(5.0, 5.0);
        back.segs = [(5.0, 15.0), (15.0, 15.0), (15.0, 5.0)]
            .map(|(x, y)| Seg::Line(v(x, y)))
            .to_vec();
        let clip = winding(&[boxed(0.0, 0.0, 10.0, 10.0), back]);
        assert_eq!(runs(&clip, 7.0), [(0.0, 5.0), (10.0, 15.0)]);
        // Two apart, and a third over both of them.
        let clip = winding(&[
            boxed(0.0, 0.0, 4.0, 10.0),
            boxed(8.0, 0.0, 12.0, 10.0),
            boxed(2.0, 6.0, 10.0, 8.0),
        ]);
        assert_eq!(runs(&clip, 3.0), [(0.0, 4.0), (8.0, 12.0)]);
        assert_eq!(runs(&clip, 7.0), [(0.0, 12.0)]);
    }

    #[test]
    fn a_ring_drawn_many_times_over_is_looked_at_once_and_counts_for_as_many() {
        let ring = |x0: f64, y0: f64, x1: f64, y1: f64, back: bool| {
            let mut r = vec![v(x0, y0), v(x1, y0), v(x1, y1), v(x0, y1)];
            if back {
                r.reverse();
            }
            r
        };
        let told = |rings: Vec<Vec<DVec2>>| {
            let mut budget = 40_000_000;
            let found = winding_rings(rings, &mut budget).expect("told apart");
            let kinds: Vec<Option<bool>> = found.iter().map(|k| k.map(|(f, _)| f)).collect();
            (kinds, 40_000_000 - budget)
        };
        let (kinds, looked) = told(vec![ring(0.0, 0.0, 50.0, 50.0, false); 1500]);
        assert_eq!(kinds[0], Some(true));
        assert!(kinds[1..].iter().all(Option::is_none));
        assert!(looked < 1000, "{looked} edges looked at");
        // Twice round, and once back inside: still filled there. As often back: a hole.
        let out = ring(0.0, 0.0, 50.0, 50.0, false);
        let back = ring(10.0, 10.0, 20.0, 20.0, true);
        let twice = told(vec![out.clone(), out.clone(), back.clone()]).0;
        assert_eq!(twice, [Some(true), None, None]);
        let both = told(vec![out.clone(), out, back.clone(), back]).0;
        assert_eq!(both, [Some(true), None, Some(false), None]);
    }

    /// A star of `corners`, which lines across it cross many times.
    fn star(corners: usize, c: DVec2, turn: f64) -> Subpath {
        let at = |k: usize| {
            let r = if k.is_multiple_of(2) { 45.0 } else { 40.0 };
            let a = turn * std::f64::consts::TAU * k as f64 / corners as f64;
            c + DVec2::from_angle(a) * r
        };
        Subpath {
            start: at(0),
            segs: (1..corners).map(|k| Seg::Line(at(k))).collect(),
            closed: true,
        }
    }

    #[test]
    fn an_intricate_clip_cuts_the_same_with_its_index_as_without() {
        // Without: every edge is tested for every point and segment.
        let plain = |clip: &Clip, p: DVec2| {
            let turns: i32 = clip
                .edges()
                .filter(|(a, b)| (a.y > p.y) != (b.y > p.y) && left_of(p, *a, *b))
                .map(|(a, b)| clip.turn(a, b))
                .sum();
            clip.inside(turns)
        };
        let rings = [
            star(400, v(0.0, 0.0), 1.0),
            star(300, v(30.0, 10.0), 1.0),
            star(80, v(0.0, 0.0), -0.5),
        ];
        for clip in [
            Clip::from_subpaths(&rings).unwrap(),
            Clip::from_subpaths_winding(&rings).unwrap(),
        ] {
            let mut crossed = 0;
            for k in 0..200 {
                let t = f64::from(k);
                let (a, b) = match k % 4 {
                    0 => (v(-60.0, 42.0 - t * 0.4), v(90.0, 42.0 - t * 0.4)),
                    1 => (v(t * 0.4 - 40.0, 70.0), v(t * 0.4 - 40.0, -60.0)),
                    2 => (v(90.0, t * 0.5 - 50.0), v(-60.0, 50.0 - t * 0.3)),
                    _ => (v(-60.0, -50.0), v(80.0, t * 0.5)),
                };
                for seg in [
                    Seg::Line(b),
                    Seg::Cubic(a.lerp(b, 0.3) + v(0.0, 9.0), a.lerp(b, 0.6), b),
                ] {
                    let ts = clip.crossings(a, &seg);
                    crossed += ts.len();
                    // Each crossing is there, and none is missed: the inside changes at each.
                    let mut at = vec![0.0];
                    at.extend(&ts);
                    at.push(1.0);
                    let middles: Vec<DVec2> = at
                        .windows(2)
                        .map(|w| point(a, &seg, (w[0] + w[1]) / 2.0))
                        .collect();
                    let wanted: Vec<bool> = middles.iter().map(|p| plain(&clip, *p)).collect();
                    let single: Vec<bool> = middles.iter().map(|p| clip.contains(*p)).collect();
                    assert_eq!(single, wanted);
                    if matches!(seg, Seg::Line(_)) {
                        assert_eq!(clip.contains_along(&middles), wanted);
                        let edges: usize = clip
                            .edges()
                            .filter(|(p, q)| {
                                let (d, e) = (b - a, *q - *p);
                                (d.perp_dot(*p - a) < 0.0) != (d.perp_dot(*q - a) < 0.0)
                                    && (e.perp_dot(a - *p) < 0.0) != (e.perp_dot(b - *p) < 0.0)
                            })
                            .count();
                        assert!(ts.len().abs_diff(edges) <= 2, "{} {edges}", ts.len());
                    }
                }
            }
            assert!(crossed > 2000, "{crossed}");
        }
    }

    #[test]
    fn a_fill_comes_in_only_if_it_has_area_in_the_clip() {
        let l = Subpath {
            start: v(0.0, 0.0),
            segs: [
                (100.0, 0.0),
                (100.0, 40.0),
                (40.0, 40.0),
                (40.0, 100.0),
                (0.0, 100.0),
            ]
            .map(|(x, y)| Seg::Line(v(x, y)))
            .to_vec(),
            closed: true,
        };
        for clip in [
            Clip::from_subpaths(std::slice::from_ref(&l)).unwrap(),
            Clip::from_subpaths_winding(std::slice::from_ref(&l)).unwrap(),
        ] {
            let clip = Rc::new(clip);
            let comes_in = |fill: &[Subpath]| {
                let (_, parts, out) = clip_painted(
                    fill,
                    std::slice::from_ref(&clip),
                    false,
                    Some(FillRule::EvenOdd),
                );
                assert_eq!(out.hidden, parts.is_empty(), "{fill:?}");
                // All of it or none.
                assert!(parts.is_empty() || parts == fill, "{fill:?}");
                !parts.is_empty()
            };
            // The clip's own shape, which runs along its edges all the way.
            assert!(comes_in(std::slice::from_ref(&l)));
            // Hairlines: across it, inside it, and in the notch.
            assert!(comes_in(&[boxed(60.0, -5.0, 60.0002, 45.0)]));
            assert!(comes_in(&[boxed(10.0, 10.0, 10.0002, 90.0)]));
            assert!(!comes_in(&[boxed(60.0, 50.0, 60.0002, 90.0)]));
            // Along an edge, a rounding of the file's numbers over it.
            assert!(!comes_in(&[boxed(39.9999, 39.9999, 90.0, 90.0)]));
            // A frame round it, which it shows through; and one that is over it.
            let frame = |x: f64| [boxed(-50.0, -50.0, 150.0, 150.0), boxed(x, x, 120.0, 120.0)];
            assert!(!comes_in(&frame(-10.0)) && comes_in(&frame(20.0)));
            // One shape of two apart, one of them on the clip.
            let far = boxed(300.0, 0.0, 310.0, 10.0);
            assert!(comes_in(&[far.clone(), boxed(30.0, 30.0, 50.0, 50.0)]));
            assert!(!comes_in(&[far, boxed(60.0, 60.0, 70.0, 70.0)]));
        }
        // Round a round clip with a bite out of it, far from the origin.
        let c = v(4.0e6, 9.0e6);
        let bitten = Clip::from_subpaths(&[star(400, c, 0.8)]).unwrap();
        let clip = [Rc::new(bitten)];
        let around = |r: f64, at: DVec2| boxed(at.x - r, at.y - r, at.x + r, at.y + r);
        assert!(!clip_paint(&[around(60.0, c)], &clip).1.is_empty());
        assert!(
            !clip_paint(&[around(5.0, c + v(42.0, 5.0))], &clip)
                .1
                .is_empty()
        );
        assert!(
            clip_paint(&[around(5.0, c + v(36.0, -28.0))], &clip)
                .1
                .is_empty()
        );
        assert!(
            clip_paint(&[around(5.0, c + v(52.0, 52.0))], &clip)
                .1
                .is_empty()
        );
    }

    #[test]
    fn text_shows_if_any_of_its_letters_do() {
        let clip = [Rc::new(Clip::rect(v(0.0, 0.0), v(100.0, 50.0)))];
        let shows = |x0: f64, x1: f64, y: f64| shows_text(&clip, v(x0, y), v(x1, y), v(0.0, 7.0));
        assert!(shows(20.0, 60.0, 20.0));
        // Over the left edge, the right, both; over the bottom, and the top.
        assert!(shows(-20.0, 5.0, 20.0) && shows(95.0, 140.0, 20.0));
        assert!(shows(-20.0, 140.0, 20.0));
        assert!(shows(20.0, 60.0, -3.0) && shows(20.0, 60.0, 46.0));
        // Beside it, under it, and touching it.
        assert!(!shows(-40.0, -10.0, 20.0) && !shows(20.0, 60.0, -9.0));
        assert!(!shows(100.0, 140.0, 20.0) && !shows(20.0, 60.0, -7.0));
        // Turned a quarter: up the page from under it.
        assert!(shows_text(
            &clip,
            v(20.0, -30.0),
            v(20.0, 5.0),
            v(-7.0, 0.0)
        ));
        // Through a hole, and round a clip smaller than a letter.
        let hole = [Rc::new(
            Clip::from_subpaths(&[square(0.0, 100.0), square(20.0, 80.0)]).unwrap(),
        )];
        assert!(!shows_text(
            &hole,
            v(30.0, 40.0),
            v(70.0, 40.0),
            v(0.0, 7.0)
        ));
        assert!(shows_text(&hole, v(30.0, 40.0), v(85.0, 40.0), v(0.0, 7.0)));
        let dot = [Rc::new(Clip::from_subpaths(&[square(50.0, 51.0)]).unwrap())];
        assert!(shows_text(&dot, v(30.0, 47.0), v(70.0, 47.0), v(0.0, 7.0)));
        // Text no wider than nothing doesn't break it.
        assert!(!shows_text(
            &clip,
            v(200.0, 0.0),
            v(200.0, 0.0),
            v(0.0, 0.0)
        ));
    }

    #[test]
    fn cutting_lines_to_an_intricate_clip_looks_at_few_of_its_edges() {
        // Lines across a star's top, each crossing many of its spikes.
        let clip = Rc::new(Clip::from_subpaths(&[star(4000, v(0.0, 0.0), 1.0)]).unwrap());
        let (mut looked, mut pieces) = (0, 0);
        for k in 0..20 {
            let y = 40.5 + 0.2 * f64::from(k);
            let across = line(v(-50.0, y), v(50.0, y));
            LOOKED.with(|n| n.set(0));
            let parts = clip_painted(&[across], std::slice::from_ref(&clip), true, None).0;
            looked += LOOKED.with(std::cell::Cell::get);
            pieces += parts.len();
        }
        // Not every edge for every piece (millions), nor for every line (160,000).
        assert!(pieces > 2000, "{pieces}");
        assert!(looked < 60_000, "{looked} edges for {pieces} pieces");
        // Small fills: over its spikes, in it, and beside it within its bounds.
        LOOKED.with(|n| n.set(0));
        for k in 0..20 {
            let t = f64::from(k) * 0.1;
            for (x, y, comes_in) in [(42.0, t, true), (t, t, true), (38.0, 38.0 + t, false)] {
                let fill = [boxed(x, y, x + 1.0, y + 1.0)];
                let parts = clip_painted(
                    &fill,
                    std::slice::from_ref(&clip),
                    false,
                    Some(FillRule::EvenOdd),
                )
                .1;
                assert_eq!(!parts.is_empty(), comes_in, "{x}, {y}");
            }
        }
        let looked = LOOKED.with(std::cell::Cell::get);
        assert!(looked < 60_000, "{looked} edges for 60 fills");
    }

    #[test]
    fn fills_are_cut_to_convex_clips() {
        let clip = Rc::new(Clip::rect(v(0.0, 0.0), v(10.0, 10.0)));
        // A square half over the edge: cut to the half inside.
        let (_, fill, out) = clip_paint(&[square(5.0, 15.0)], std::slice::from_ref(&clip));
        assert!(out.trimmed);
        assert_eq!(fill.len(), 1);
        let pts: Vec<DVec2> = std::iter::once(fill[0].start)
            .chain(fill[0].segs.iter().map(Seg::end))
            .collect();
        assert!((area(&pts).abs() - 25.0).abs() < 1e-9, "{pts:?}");
        // A fill bigger than the clip all round: the clip's shape.
        let (_, fill, _) = clip_paint(&[square(-5.0, 15.0)], std::slice::from_ref(&clip));
        let pts: Vec<DVec2> = std::iter::once(fill[0].start)
            .chain(fill[0].segs.iter().map(Seg::end))
            .collect();
        assert!((area(&pts).abs() - 100.0).abs() < 1e-9);
        // An L-shaped clip can't cut a fill across it: it comes in whole, and says so.
        let l_shape = Subpath {
            start: v(0.0, 0.0),
            segs: vec![
                Seg::Line(v(10.0, 0.0)),
                Seg::Line(v(10.0, 4.0)),
                Seg::Line(v(4.0, 4.0)),
                Seg::Line(v(4.0, 10.0)),
                Seg::Line(v(0.0, 10.0)),
            ],
            closed: true,
        };
        let l = Rc::new(Clip::from_subpaths(&[l_shape]).unwrap());
        let (stroke, fill, out) = clip_paint(&[square(2.0, 8.0)], &[l]);
        assert!(out.whole && fill.len() == 1);
        // Its outline, though, is trimmed to the L: one run, from where it leaves the L's
        // inner corner round to where it comes back.
        assert!(out.trimmed);
        assert_eq!(stroke.len(), 1);
        assert!(
            stroke[0].start.distance(v(4.0, 8.0)) < 1e-9,
            "{:?}",
            stroke[0].start
        );
    }
}
