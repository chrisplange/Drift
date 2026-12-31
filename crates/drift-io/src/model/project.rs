//! One view of a mesh: its edges, seen from a side, with what is behind the model found hidden.
//!
//! Which edges: those where two faces meet at more than [`CREASE`], open borders, and the
//! silhouette (where a rounded surface turns away). The facets' other edges are only how the
//! mesh was cut. Each edge is then cut against every triangle in front of it, exactly (not on
//! a grid of pixels), so the ends of its visible parts are where they are in the model.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use drift_core::{CurveOrigin, DVec2, DVec3, Shape};

use super::arcs::{Circle, runs, start_at_arc_end, start_at_corner};
use super::edges::{Sharp, circled, sharp};
use super::lines::{Ellipse, Ink, Linework, broken, joined, less};
use super::mesh::Mesh;
use super::parts::Solids;

/// Faces that meet at more than this are an edge (the cosine of 31°, so the sides of a
/// twelve-sided prism, at 30°, aren't whatever the file's rounding): under it they are facets
/// of one round surface.
pub(super) const CREASE: f64 = 0.857_167_3;

/// A face seen at less than this (the sine of about 1°) may be edge-on but for how its file
/// rounds its corners.
const EDGE_ON: f64 = 0.02;

/// Where a view is looked at from: `right` × `up` = `toward`, the way to the looker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub right: DVec3,
    pub up: DVec3,
    pub toward: DVec3,
}

impl Camera {
    pub fn flat(&self, p: DVec3) -> DVec2 {
        DVec2::new(p.dot(self.right), p.dot(self.up))
    }
}

/// What a view draws, in millimetres, the model's origin at the view's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    pub shapes: Vec<(Shape, Ink)>,
    /// What each of the shapes is of the model.
    pub origins: Vec<CurveOrigin>,
    /// The solid a section cuts, each piece its outer loop and then its holes.
    pub cut: Vec<Vec<Vec<Shape>>>,
    /// Which material each piece is mostly of, by its outline.
    pub cut_of: Vec<Option<u32>>,
    /// The section's outlines don't close: the mesh has gaps there, so it isn't hatched whole.
    pub open_cut: bool,
    /// Which parts' outlines those are.
    pub open_of: BTreeSet<u32>,
}

/// A straight edge to draw, and the circle it is a facet of.
struct Edge {
    a: u32,
    b: u32,
    /// The normals and the triangles beside it, for a silhouette (faces that go on round the
    /// same surface don't hide it).
    round: Option<([DVec3; 2], [u32; 2])>,
    circle: Option<usize>,
}

/// A stretch of a section's cut: how deep it is (along [`Camera::toward`]) from one side of the
/// view to another. A cut that isn't jogged is one, without an end. One [without a
/// depth](Self::nothing) draws nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
    pub depth: f64,
    /// How far behind the cut it sees: nothing further from the looker than that is drawn.
    /// Without an end unless an elevation mark's range sets one.
    pub reach: f64,
}

impl Stretch {
    pub fn whole(depth: f64) -> Self {
        Self {
            from: f64::NEG_INFINITY,
            to: f64::INFINITY,
            depth,
            reach: f64::INFINITY,
        }
    }

    /// One where there is nothing: past the end of a cut.
    pub fn nothing(from: f64, to: f64) -> Self {
        Self {
            from,
            to,
            depth: f64::NEG_INFINITY,
            reach: f64::INFINITY,
        }
    }

    /// The part (0 to 1) of an edge that is further than it sees, as a span to leave out. The
    /// edge's ends are at the depths `at` (along [`Camera::toward`]).
    fn too_far(&self, at: (f64, f64)) -> Option<(f64, f64)> {
        if !self.reach.is_finite() || !self.depth.is_finite() {
            return None;
        }
        let far = self.depth - self.reach;
        let (a, b) = (at.0 - far, at.1 - far);
        match (a < 0.0, b < 0.0) {
            (true, true) => Some((0.0, 1.0)),
            (true, false) => Some((0.0, a / (a - b))),
            (false, true) => Some((a / (a - b), 1.0)),
            (false, false) => None,
        }
    }

    /// The parts (0 to 1) of `p` to `q` that are across it, as spans to leave out: what is
    /// before it and what is after.
    fn beyond(&self, p: DVec2, q: DVec2) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        for (to, before) in [(self.from, true), (self.to, false)] {
            let (a, b) = (p.x - to, q.x - to);
            let outside = |v: f64| if before { v < 0.0 } else { v > 0.0 };
            match (outside(a), outside(b)) {
                (true, true) => out.push((0.0, 1.0)),
                (true, false) => out.push((0.0, a / (a - b))),
                (false, true) => out.push((a / (a - b), 1.0)),
                (false, false) => {}
            }
        }
        out
    }
}

/// Draw `mesh` from `camera`. `cut` takes away all that is nearer the looker than it (a depth
/// along [`Camera::toward`]) and draws what is cut through.
#[cfg(test)]
pub fn draw(mesh: &Mesh, camera: &Camera, cut: Option<f64>, hidden: bool) -> Drawn {
    let size = mesh.diagonal();
    let cut: Vec<Stretch> = cut.map(Stretch::whole).into_iter().collect();
    draw_solids(mesh, &Solids::default(), &[], size, camera, &cut, hidden)
}

/// [`draw`], each of the `solids` cut by itself. `size` is the whole model's: `mesh` may be
/// only some of its parts. `parts` is which part each triangle is of, if there is more than one.
///
/// A jogged cut is several `cut`s, left to right with no gap between. Each is drawn by itself
/// across its own stretch of the view, and what meets where two do is joined: where it jogs
/// there is no line but where what is cut ends there.
pub fn draw_solids(
    mesh: &Mesh,
    solids: &Solids,
    parts: &[u32],
    size: f64,
    camera: &Camera,
    cut: &[Stretch],
    hidden: bool,
) -> Drawn {
    let mut out = Drawn::default();
    let mut work = Linework::new(size);
    let whole = PartsOf {
        mesh,
        solids,
        parts,
    };
    let look = Look {
        camera,
        size,
        hidden,
    };
    let mut owned = Vec::new();
    if cut.is_empty() {
        look.stretch(&whole, None, &mut work, &mut owned);
    }
    let cuts = snapped(cut, mesh, camera, size);
    let sections = cuts
        .iter()
        .map(|s| look.stretch(&whole, Some(s), &mut work, &mut owned));
    let mut sections: Vec<Section> = sections.flatten().collect();
    out.open_of = sections.iter().flat_map(|s| s.open.clone()).collect();
    let loops = match &mut sections[..] {
        [] => Vec::new(),
        [one] => std::mem::take(&mut one.loops),
        many => {
            let loops: Vec<_> = many
                .iter_mut()
                .map(|s| std::mem::take(&mut s.loops))
                .collect();
            jogged(&loops, &cuts, size, &mut out.open_of)
        }
    };
    out.open_cut = !out.open_of.is_empty();
    for (a, b, circle) in loops.iter().flat_map(|l| &l.sides) {
        work.cut(*a, *b, circle.as_ref());
    }
    for l in &loops {
        for (a, b, circle) in &l.sides {
            let on = circle.as_ref().and_then(|c| work.round(c));
            // (A face's cut is walked with the solid on its right.)
            match (on, circle) {
                (Some(k), Some(c)) => {
                    let round = (*b - *a).perp_dot(c.center.truncate() - *a) > 0.0;
                    let solid = if round {
                        CurveOrigin::OUTSIDE
                    } else {
                        CurveOrigin::INSIDE
                    };
                    work.beside_round(k, Ink::Cut, solid);
                }
                _ => work.beside(*a, *b, Ink::Cut, CurveOrigin::RIGHT),
            }
            if !parts.is_empty() {
                work.part_of(*a, *b, on, &[l.solid]);
            }
        }
    }
    for own in loops.chunk_by(|a, b| a.solid == b.solid) {
        for (piece, material) in pieces(own, size) {
            out.cut.push(piece);
            out.cut_of.push(material);
        }
    }
    for Owned { a, b, on, parts } in owned {
        work.part_of(a, b, on, &parts);
    }
    for (shape, ink, of) in work.drawn() {
        out.shapes.push((shape, ink));
        out.origins.push(of);
    }
    if !cut.is_empty() {
        parted(&mut out, &loops, size);
    }
    out
}

/// The stretches with each jog that is at a corner of the model all but exactly put there
/// exactly: what ends there would else go on past it by a hair.
fn snapped(cut: &[Stretch], mesh: &Mesh, camera: &Camera, size: f64) -> Vec<Stretch> {
    let mut cuts = cut.to_vec();
    for k in 1..cuts.len() {
        let jog = cuts[k].from;
        let across = mesh.vertices.iter().map(|v| camera.flat(*v).x);
        let off = |x: &f64| (x - jog).abs();
        let nearest = across.min_by(|a, b| off(a).total_cmp(&off(b)));
        if let Some(x) = nearest.filter(|x| off(x) <= size * 2e-6) {
            cuts[k - 1].to = x;
            cuts[k].from = x;
        }
    }
    cuts
}

/// What is drawn: a mesh, how it is cut, and which part each triangle is of.
struct PartsOf<'a> {
    mesh: &'a Mesh,
    solids: &'a Solids,
    parts: &'a [u32],
}

/// Which parts an edge is of, once all that is drawn is.
struct Owned {
    a: DVec2,
    b: DVec2,
    /// The ellipse it is along.
    on: Option<usize>,
    parts: Vec<u32>,
}

/// How it is looked at.
struct Look<'a> {
    camera: &'a Camera,
    size: f64,
    hidden: bool,
}

impl Look<'_> {
    /// Draw what is seen behind a stretch of the cut, or all of it, across that stretch. What is cut
    /// through is the caller's to draw.
    fn stretch(
        &self,
        of: &PartsOf,
        cut: Option<&Stretch>,
        work: &mut Linework,
        owned: &mut Vec<Owned>,
    ) -> Option<Section> {
        let PartsOf {
            mesh,
            solids,
            parts,
        } = *of;
        let Look {
            camera,
            size,
            hidden,
        } = *self;
        let section = cut.map(|s| section(mesh, solids, camera, s.depth, size));
        let mesh = section.as_ref().map_or(mesh, |s| &s.kept);
        let outlines = section.iter().flat_map(|s| s.outlines.values());
        let capped: Vec<Outline> = outlines.map(|sides| Outline::new(sides)).collect();
        let normals = normals(mesh, size);
        let (edges, circles, sharp) = edges(mesh, &normals, camera, size, section.as_ref());
        let ellipses: Vec<Option<usize>> = circles
            .iter()
            .map(|c| Ellipse::of(c, |p| camera.flat(p)).map(|e| work.ellipse(e)))
            .collect();
        let mut front = Front::new(mesh, camera, size);
        let nearest = nearest(mesh, camera, &edges);
        let round = edges.iter().any(|e| e.round.is_some());
        let surfaces = round.then(|| Surfaces::new(mesh, &normals));
        let (mut near, mut own) = (Vec::new(), Vec::new());
        let shown = edges.iter().enumerate().zip(nearest);
        for (i, e) in shown.filter_map(|(e, n)| n.then_some(e)) {
            let (a, b) = (mesh.vertices[e.a as usize], mesh.vertices[e.b as usize]);
            let (p, q) = (camera.flat(a), camera.flat(b));
            let length = p.distance(q);
            if length <= size * 1e-6 {
                continue;
            }
            let depth = (a.dot(camera.toward), b.dot(camera.toward));
            let mut beyond = cut.map_or(Vec::new(), |s| s.beyond(p, q));
            beyond.extend(cut.and_then(|s| s.too_far(depth)));
            if beyond.contains(&(0.0, 1.0))
                || cut.is_some_and(|s| ends_at(mesh, camera, s, e.faces(i, &sharp), (p, q), size))
            {
                continue;
            }
            near.clear();
            // The surfaces it is an outline of: one it is within, or that ends in it edge-on.
            own.clear();
            if let Some(s) = &surfaces {
                let outline =
                    |t: &usize| e.round.is_some() || normals[*t].dot(camera.toward).abs() < EDGE_ON;
                own.extend(s.beside(e).filter(outline).map(|t| s.of[t]));
            }
            front.hides(p, q, depth, &mut near, |t| {
                let tri = mesh.triangles[t];
                if let Some((beside, _)) = e.round
                && (tri.contains(&e.a) || tri.contains(&e.b))
                // (The same way: the face a bore breaks out through at a slant may be
                // near level with its wall, but looks the other way, and hides it.)
                && beside.iter().any(|n| n.dot(normals[t]) > CREASE)
                {
                    Hides::Nothing
                } else if surfaces.as_ref().is_some_and(|s| own.contains(&s.of[t])) {
                    Hides::Within
                } else {
                    Hides::ToBorder
                }
            });
            if let Some(cut) = cut {
                // An edge that lies in the cut itself (the cut is on a face that looks away, and
                // this is a side of it) is under the cut solid only clear inside its outline: along
                // the outline it is the outline.
                let behind = depth.0.min(depth.1) < cut.depth - size * 1e-6;
                let clear = if behind { 0.0 } else { size * 1e-6 };
                for outline in &capped {
                    outline.hides(p, q, clear, &mut near);
                }
            }
            let scrap = (size * 3e-5 / length).min(0.4);
            // Bits seen or hidden for less than this are the mesh's own unevenness.
            let dark: Vec<_> = joined(std::mem::take(&mut near), size * 1e-6 / length)
                .into_iter()
                .filter(|(s, t)| t - s > scrap)
                .collect();
            let light = less(&[(0.0, 1.0)], &dark, scrap);
            let dark = less(&[(0.0, 1.0)], &light, 0.0);
            let (light, dark) = if beyond.is_empty() {
                (light, dark)
            } else {
                (less(&light, &beyond, 0.0), less(&dark, &beyond, 0.0))
            };
            let on = e.circle.and_then(|c| Some((ellipses[c]?, &circles[c])));
            let beside = match on {
                Some((_, circle)) => {
                    solid_side(e.faces(i, &sharp), &normals, a.midpoint(b) - circle.center)
                }
                None => beside(mesh, camera, e.faces(i, &sharp), (p, q), size),
            };
            let mut ink = |spans: &[(f64, f64)], ink: Ink| {
                for (s, t) in spans {
                    let (s, t) = (p.lerp(q, *s), p.lerp(q, *t));
                    match on {
                        Some((k, _)) => {
                            work.arc(k, s, t, ink);
                            work.beside_round(k, ink, beside);
                        }
                        None => {
                            work.segment(s, t, ink);
                            work.beside(s, t, ink, beside);
                        }
                    }
                }
            };
            ink(&light, Ink::Visible);
            if hidden {
                ink(&dark, Ink::Hidden);
            }
        }
        // (Every edge, those behind another or not drawn too: what is in front may be gone in the
        // next model, and the line is then drawn for one of these.)
        for (i, e) in edges.iter().enumerate().filter(|_| !parts.is_empty()) {
            let [a, b] = [e.a, e.b].map(|v| mesh.vertices[v as usize]);
            let [p, q] = [a, b].map(|v| camera.flat(v));
            let mut beyond = cut.map_or(Vec::new(), |s| s.beyond(p, q));
            let depth = (a.dot(camera.toward), b.dot(camera.toward));
            beyond.extend(cut.and_then(|s| s.too_far(depth)));
            let from = |f: &u32| section.as_ref().map_or(*f, |s| s.from[*f as usize]);
            let own = e.faces(i, &sharp).iter().map(|f| parts[from(f) as usize]);
            let own: Vec<u32> = own.collect();
            for (s, t) in less(&[(0.0, 1.0)], &beyond, 0.0) {
                owned.push(Owned {
                    a: p.lerp(q, s),
                    b: p.lerp(q, t),
                    on: e.circle.and_then(|c| ellipses[c]),
                    parts: own.clone(),
                });
            }
        }
        drop(capped);
        section
    }
}

/// Whether an edge from `p` to `q` runs up the very side of a stretch, and what it is an edge of
/// is all past that: it is the next stretch's to draw, if that sees it.
fn ends_at(
    mesh: &Mesh,
    camera: &Camera,
    cut: &Stretch,
    faces: &[u32],
    (p, q): (DVec2, DVec2),
    size: f64,
) -> bool {
    let on = |x: f64| (p.x - x).abs().max((q.x - x).abs()) <= size * 1e-9;
    let corners = || {
        let of = faces.iter().flat_map(|f| mesh.triangles[*f as usize]);
        of.map(|v| camera.flat(mesh.vertices[v as usize]).x)
    };
    let hair = size * 1e-6;
    (on(cut.from) && !corners().any(|x| x > cut.from + hair))
        || (on(cut.to) && !corners().any(|x| x < cut.to - hair))
}

/// The loops of a jogged cut: each stretch's as far as it goes, and joined where they meet.
///
/// Where the cut jogs, a solid may be cut on both sides, and is then one piece across; or on one
/// only, and its outline runs up the jog there.
fn jogged(
    sections: &[Vec<Loop>],
    cuts: &[Stretch],
    size: f64,
    open: &mut BTreeSet<u32>,
) -> Vec<Loop> {
    let solids: BTreeSet<u32> = sections.iter().flatten().map(|l| l.solid).collect();
    let mut out = Vec::new();
    for solid in solids {
        // Its sides, and which of the loops each is of (none for one up a jog).
        let mut sides: Vec<(DVec2, DVec2, Option<usize>)> = Vec::new();
        // How much of each loop is of each material, and how long it is.
        let mut of: Vec<(&BTreeMap<Option<u32>, f64>, f64)> = Vec::new();
        // Where they cross each jog: how high, and whether what is cut starts there (upward).
        let mut across: Vec<[Vec<(f64, bool)>; 2]> = vec![Default::default(); cuts.len()];
        for (k, (loops, cut)) in sections.iter().zip(cuts).enumerate() {
            for l in loops.iter().filter(|l| l.solid == solid) {
                let length = |(a, b, _): &(DVec2, DVec2, Option<Circle>)| a.distance(*b);
                of.push((&l.of, l.sides.iter().map(length).sum()));
                for (a, b, _) in &l.sides {
                    let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
                    let at = |x: f64| {
                        if x == a.x {
                            a.y
                        } else if x == b.x {
                            b.y
                        } else {
                            a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x)
                        }
                    };
                    // (The solid is on the right of each: over one that runs left.)
                    let starts = b.x < a.x;
                    if lo < cut.to && hi >= cut.to {
                        across[k][0].push((at(cut.to), starts));
                    }
                    if lo <= cut.from && hi > cut.from && k > 0 {
                        across[k - 1][1].push((at(cut.from), starts));
                    }
                    if hi < cut.from
                        || lo > cut.to
                        || (lo == hi && (lo == cut.from || lo == cut.to))
                    {
                        continue;
                    }
                    let end = |p: DVec2| {
                        let x = p.x.clamp(cut.from, cut.to);
                        DVec2::new(x, at(x))
                    };
                    let (a, b) = if lo == hi {
                        (*a, *b)
                    } else {
                        (end(*a), end(*b))
                    };
                    if a != b {
                        sides.push((a, b, Some(of.len() - 1)));
                    }
                }
            }
        }
        if sides.is_empty() {
            continue;
        }
        let hair = size * 1e-6;
        for (k, [left, right]) in across.iter().enumerate().take(cuts.len() - 1) {
            let x = cuts[k].to;
            // (One height for what is at one but for rounding.)
            let mut heights: Vec<f64> = left.iter().chain(right).map(|(y, _)| *y).collect();
            heights.sort_by(f64::total_cmp);
            heights.dedup_by(|b, a| *b - *a <= hair);
            let level = |y: f64| {
                let near = heights.partition_point(|h| *h <= y);
                heights[near.saturating_sub(1)]
            };
            for (a, b, _) in &mut sides {
                for p in [a, b].into_iter().filter(|p| p.x == x) {
                    p.y = level(p.y);
                }
            }
            let depth = |of: &[(f64, bool)], y: f64| -> i32 {
                let under = of.iter().filter(|(h, _)| level(*h) <= y);
                under.map(|(_, starts)| if *starts { 1 } else { -1 }).sum()
            };
            for w in heights.windows(2) {
                match (depth(left, w[0]) > 0, depth(right, w[0]) > 0) {
                    (true, false) => sides.push((DVec2::new(x, w[1]), DVec2::new(x, w[0]), None)),
                    (false, true) => sides.push((DVec2::new(x, w[0]), DVec2::new(x, w[1]), None)),
                    _ => {}
                }
            }
        }
        let (chains, closed) = chained(&sides);
        if !closed {
            open.insert(solid);
        }
        for (points, along) in chains {
            let mut made: BTreeMap<Option<u32>, f64> = BTreeMap::new();
            for (l, length) in along {
                let (of, round) = of[l];
                for (material, share) in of {
                    *made.entry(*material).or_default() += share * length / round;
                }
            }
            let sides = outlined(straightened(points, size), size);
            if !sides.is_empty() {
                out.push(Loop {
                    solid,
                    sides,
                    of: made,
                });
            }
        }
    }
    out
}

/// The ways on from each point, and the loop each is along.
type On = BTreeMap<(u64, u64), Vec<(DVec2, Option<usize>)>>;

/// Points one after another, and how much of the way is along each loop.
type Chain = (Vec<DVec3>, Vec<(usize, f64)>);

/// Sides that share their ends, one after another round, and whether each comes back to its start.
fn chained(sides: &[(DVec2, DVec2, Option<usize>)]) -> (Vec<Chain>, bool) {
    // (Adding nothing makes a negative zero the usual one.)
    let key = |p: DVec2| ((p.x + 0.0).to_bits(), (p.y + 0.0).to_bits());
    let mut next = On::new();
    for (a, b, of) in sides.iter().filter(|(a, b, _)| a != b) {
        next.entry(key(*a)).or_default().push((*b, *of));
    }
    let (mut out, mut closed) = (Vec::new(), true);
    for (first, ..) in sides {
        let (mut points, mut along) = (vec![first.extend(0.0)], Vec::new());
        let mut at = *first;
        while let Some((to, of)) = next.get_mut(&key(at)).and_then(Vec::pop) {
            points.push(to.extend(0.0));
            along.extend(of.map(|l| (l, at.distance(to))));
            at = to;
            if at == *first {
                break;
            }
        }
        if points.len() > 1 {
            closed &= at == *first;
            out.push((points, along));
        }
    }
    (out, closed)
}

impl Edge {
    /// The triangles that meet in it, the edge at `i`: the sharp ones come first.
    fn faces<'a>(&'a self, i: usize, sharp: &'a Sharp) -> &'a [u32] {
        match &self.round {
            Some((_, faces)) => faces,
            None => sharp.faces(i),
        }
    }
}

/// Which side of the line from `p` to `q` these triangles beside it are on, as
/// [`CurveOrigin::beside`] has it.
fn beside(mesh: &Mesh, camera: &Camera, faces: &[u32], (p, q): (DVec2, DVec2), size: f64) -> u8 {
    let along = (q - p).normalize_or_zero();
    let corners = faces.iter().flat_map(|f| mesh.triangles[*f as usize]);
    corners.fold(0, |beside, v| {
        let off = along.perp_dot(camera.flat(mesh.vertices[v as usize]) - p);
        // (A face seen edge-on is on neither.)
        if off > size * 1e-6 {
            beside | CurveOrigin::LEFT
        } else if off < -size * 1e-6 {
            beside | CurveOrigin::RIGHT
        } else {
            beside
        }
    })
}

/// Which side of a round edge is solid, as [`CurveOrigin::beside`] has it, by the way its faces
/// look: the wall of a hole looks at the middle, that of a boss away. `out` is the way from the
/// middle to the edge.
fn solid_side(faces: &[u32], normals: &[DVec3], out: DVec3) -> u8 {
    let out = out.normalize_or_zero();
    faces.iter().fold(0, |beside, f| {
        let looks = normals[*f as usize].dot(out);
        // (A face square to the middle's axis looks neither way.)
        if looks > 1e-2 {
            beside | CurveOrigin::INSIDE
        } else if looks < -1e-2 {
            beside | CurveOrigin::OUTSIDE
        } else {
            beside
        }
    })
}

/// Which triangles are on one surface: they run on into each other without an edge.
struct Surfaces {
    /// Each triangle's, by a number those on it share.
    of: Vec<u32>,
    /// Each mesh edge, its lower vertex first, with a triangle on it and whether that runs
    /// along it from the lower; in order.
    sides: Vec<((u32, u32), u32, bool)>,
}

impl Surfaces {
    fn new(mesh: &Mesh, normals: &[DVec3]) -> Self {
        let mut sides = Vec::with_capacity(mesh.triangles.len() * 3);
        for (i, t) in mesh.triangles.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                sides.push(((a.min(b), a.max(b)), i as u32, a < b));
            }
        }
        sides.sort_unstable();
        fn first(of: &mut [u32], mut i: u32) -> u32 {
            while of[i as usize] != i {
                of[i as usize] = of[of[i as usize] as usize];
                i = of[i as usize];
            }
            i
        }
        let mut of: Vec<u32> = (0..mesh.triangles.len() as u32).collect();
        for beside in sides.chunk_by(|a, b| a.0 == b.0) {
            if let [(_, f, fwd), (_, g, gwd)] = *beside {
                let (n, m) = (normals[f as usize], normals[g as usize]);
                if n.dot(if fwd == gwd { -m } else { m }) >= CREASE {
                    let (f, g) = (first(&mut of, f), first(&mut of, g));
                    of[f.max(g) as usize] = f.min(g);
                }
            }
        }
        for i in 0..of.len() as u32 {
            of[i as usize] = first(&mut of, i);
        }
        Self { of, sides }
    }

    /// The triangles beside an edge.
    fn beside(&self, e: &Edge) -> impl Iterator<Item = usize> {
        let key = (e.a.min(e.b), e.a.max(e.b));
        let i = self.sides.partition_point(|s| s.0 < key);
        let sides = self.sides[i..].iter().take_while(move |s| s.0 == key);
        sides.map(|s| s.1 as usize)
    }
}

/// Which edges have no other straight before them, end for end (as the rims of the fins of a
/// stack have). One that does draws nothing the other doesn't: whatever hides the nearer hides
/// it too, so where it shows the nearer shows, and where it is hidden there is a line already.
fn nearest(mesh: &Mesh, camera: &Camera, edges: &[Edge]) -> Vec<bool> {
    let mut first: HashMap<[u64; 4], (usize, (f64, f64))> = HashMap::new();
    let mut nearest = vec![true; edges.len()];
    for (i, e) in edges.iter().enumerate() {
        let (a, b) = (mesh.vertices[e.a as usize], mesh.vertices[e.b as usize]);
        let (p, q) = (camera.flat(a), camera.flat(b));
        let depth = (a.dot(camera.toward), b.dot(camera.toward));
        let turned = (q.x, q.y) < (p.x, p.y);
        let (p, q) = if turned { (q, p) } else { (p, q) };
        let depth = if turned { (depth.1, depth.0) } else { depth };
        // (Adding nothing makes a negative zero the usual one.)
        let key = [p.x, p.y, q.x, q.y].map(|v| (v + 0.0).to_bits());
        let Some((other, before)) = first.get_mut(&key) else {
            first.insert(key, (i, depth));
            continue;
        };
        if before.0 >= depth.0 && before.1 >= depth.1 {
            nearest[i] = false;
        } else if depth.0 >= before.0 && depth.1 >= before.1 {
            nearest[*other] = false;
            (*other, *before) = (i, depth);
        }
    }
    nearest
}

/// Each triangle's normal. One too thin to have a sure one takes that of the face over its
/// longest side.
pub(super) fn normals(mesh: &Mesh, size: f64) -> Vec<DVec3> {
    let corner = |i: u32| mesh.vertices[i as usize];
    let mut thin = Vec::new();
    let mut normals: Vec<DVec3> = mesh
        .triangles
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let [a, b, c] = t.map(corner);
            let n = (b - a).cross(c - a);
            let long = a.distance(b).max(b.distance(c)).max(c.distance(a));
            if n.length() < long * size * 2e-6 {
                thin.push(i);
            }
            n.normalize_or_zero()
        })
        .collect();
    if thin.is_empty() {
        return normals;
    }
    let thin_set: HashSet<usize> = thin.iter().copied().collect();
    let mut beside: HashMap<(u32, u32), usize> = HashMap::new();
    for (i, t) in mesh.triangles.iter().enumerate() {
        if !thin_set.contains(&i) {
            for k in 0..3 {
                beside.insert((t[k], t[(k + 1) % 3]), i);
            }
        }
    }
    for i in thin {
        let t = mesh.triangles[i];
        let long = (0..3).max_by(|a, b| {
            let length = |k: usize| corner(t[k]).distance(corner(t[(k + 1) % 3]));
            length(*a).total_cmp(&length(*b))
        });
        if let Some(k) = long
            && let Some(j) = beside.get(&(t[(k + 1) % 3], t[k]))
        {
            normals[i] = normals[*j];
        }
    }
    normals
}

/// The edges to draw, the circles some are facets of, and the sharp ones, which come first.
fn edges(
    mesh: &Mesh,
    normals: &[DVec3],
    camera: &Camera,
    size: f64,
    section: Option<&Section>,
) -> (Vec<Edge>, Vec<Circle>, Sharp) {
    let side = |n: DVec3| {
        let d = n.dot(camera.toward);
        if d > 1e-6 {
            1
        } else if d < -1e-6 {
            -1
        } else {
            0
        }
    };
    let mut round = Vec::new();
    let sharp = sharp(
        mesh,
        normals,
        // The cut's own outline is drawn as such.
        |a, b| section.is_some_and(|s| s.on_cut(a) && s.on_cut(b)),
        |a, b, faces, [n, m]| {
            if side(n) != side(m) {
                round.push(Edge {
                    a,
                    b,
                    round: Some(([n, m], faces)),
                    circle: None,
                });
            }
        },
    );
    let (circle_of, circles) = circled(&mesh.vertices, &sharp.edges, size);
    let mut edges: Vec<Edge> = sharp
        .edges
        .iter()
        .zip(circle_of)
        .map(|((a, b), circle)| Edge {
            a: *a,
            b: *b,
            round: None,
            circle,
        })
        .collect();
    edges.extend(round);
    (edges, circles, sharp)
}

/// How much of what is behind it a triangle hides.
#[derive(Clone, Copy, PartialEq)]
enum Hides {
    /// All of it, up to what is along its border: the line between two facets of a face
    /// mustn't show what the face hides. (Along an outline, the outline itself is drawn there.)
    ToBorder,
    /// Not what is along its border. A surface's own outline can be as near as that to a facet
    /// it isn't on: those between may be all but edge-on, as the middle one of a rounded edge
    /// is seen at 45°.
    Within,
    Nothing,
}

/// A triangle as it lies on the view.
struct Facet {
    /// Its corners, counter-clockwise.
    at: [DVec2; 3],
    /// The depth at the first, and how it changes across the view.
    depth: f64,
    slope: DVec2,
}

/// The triangles by where they are on the view, to find those before an edge.
///
/// In grids of several sizes, each triangle in the one its size suits, so it is in a few cells
/// whether it is a facet of a fillet or the whole face of a plate: in one fine grid, a stack of
/// plates fills every cell with every plate.
struct Front {
    facets: Vec<Option<Facet>>,
    /// The nearest depth of each.
    near: Vec<f64>,
    lo: DVec2,
    /// The coarsest first: what is large hides most.
    grids: Vec<Grid>,
    tol: f64,
    /// The last edge each was tried against.
    tried: Vec<u32>,
    edge: u32,
}

struct Grid {
    cell: f64,
    wide: usize,
    high: usize,
    /// The triangles in each cell, the nearest first.
    cells: Vec<Vec<u32>>,
}

/// A triangle is across this many cells of its grid, at most.
const ACROSS: f64 = 8.0;

impl Grid {
    fn column(&self, x: f64) -> usize {
        ((x / self.cell).max(0.0) as usize).min(self.wide - 1)
    }

    fn row(&self, y: f64) -> usize {
        ((y / self.cell).max(0.0) as usize).min(self.high - 1)
    }

    /// The bottom and top of a row, a little over.
    fn band(&self, y: usize, tol: f64) -> (f64, f64) {
        let bottom = y as f64 * self.cell;
        (bottom - tol, bottom + self.cell + tol)
    }
}

impl Front {
    fn new(mesh: &Mesh, camera: &Camera, size: f64) -> Self {
        let flat: Vec<DVec2> = mesh.vertices.iter().map(|v| camera.flat(*v)).collect();
        let (lo, hi) = mesh
            .triangles
            .iter()
            .flatten()
            .map(|i| flat[*i as usize])
            .fold(
                (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)),
                |(lo, hi), p| (lo.min(p), hi.max(p)),
            );
        let extent = (hi - lo).max(DVec2::ZERO);
        // The finest has about as many cells as triangles; each other's are twice as large.
        let finest = (mesh.triangles.len() as f64).sqrt().clamp(1.0, 1000.0);
        let mut grids = Vec::new();
        let mut across = finest;
        loop {
            let cell = (extent.max_element() / across).max(f64::MIN_POSITIVE);
            let count = |length: f64| ((length / cell) as usize).min(1000) + 1;
            let (wide, high) = (count(extent.x), count(extent.y));
            grids.push(Grid {
                cell,
                wide,
                high,
                cells: vec![Vec::new(); wide * high],
            });
            if across <= ACROSS {
                break;
            }
            across *= 0.5;
        }
        grids.reverse();
        let count = mesh.triangles.len();
        let tol = size * 1e-6;
        let mut facets = Vec::with_capacity(count);
        let mut near = vec![f64::MIN; count];
        for (i, t) in mesh.triangles.iter().enumerate() {
            let corners = t.map(|i| mesh.vertices[i as usize]);
            let [a, b, c] = corners;
            let n = (b - a).cross(c - a);
            let toward = n.dot(camera.toward);
            // One seen edge-on hides nothing its neighbours don't; nor does a sliver (as a cut
            // close by a vertex leaves), whose plane is only rounding.
            let mut at = t.map(|i| flat[i as usize]);
            let [p, q, r] = at;
            let long = p.distance(q).max(q.distance(r)).max(r.distance(p));
            if toward.abs() <= (n.length() * 1e-5).max(long * tol * 2.0) {
                facets.push(None);
                continue;
            }
            if toward < 0.0 {
                at.swap(1, 2);
            }
            near[i] = corners
                .iter()
                .map(|p| p.dot(camera.toward))
                .fold(f64::MIN, f64::max);
            let (low, high) = (
                at[0].min(at[1]).min(at[2]) - lo,
                at[0].max(at[1]).max(at[2]) - lo,
            );
            // The finest grid it isn't across too many cells of.
            let size = (high - low).max_element();
            let level = grids
                .iter()
                .rposition(|g| size <= g.cell * ACROSS)
                .unwrap_or(0);
            let grid = &mut grids[level];
            for y in grid.row(low.y)..=grid.row(high.y) {
                // Only the cells of the row it is in.
                let (from, to) = grid.band(y, tol);
                let (mut x0, mut x1) = (f64::MAX, f64::MIN);
                for k in 0..3 {
                    let (a, b) = (at[k] - lo, at[(k + 1) % 3] - lo);
                    if a.y.max(b.y) < from || a.y.min(b.y) > to {
                        continue;
                    }
                    let (s, t) = across_band(a, b, from, to);
                    x0 = x0.min(s);
                    x1 = x1.max(t);
                }
                if x0 > x1 {
                    continue;
                }
                for x in grid.column(x0 - tol)..=grid.column(x1 + tol) {
                    grid.cells[y * grid.wide + x].push(i as u32);
                }
            }
            facets.push(Some(Facet {
                at,
                depth: a.dot(camera.toward),
                slope: -camera.flat(n) / toward,
            }));
        }
        for cell in grids.iter_mut().flat_map(|g| &mut g.cells) {
            cell.sort_by(|a, b| near[*b as usize].total_cmp(&near[*a as usize]));
        }
        Self {
            facets,
            near,
            lo,
            grids,
            tol,
            tried: vec![0; count],
            edge: 0,
        }
    }

    /// The parts (0 to 1) of the edge from `p` to `q` that triangles are in front of, as far as
    /// `how` says each hides it. No more are looked for once all of it is.
    fn hides(
        &mut self,
        p: DVec2,
        q: DVec2,
        depth: (f64, f64),
        out: &mut Vec<(f64, f64)>,
        how: impl Fn(usize) -> Hides,
    ) {
        self.edge += 1;
        let far = depth.0.min(depth.1);
        let (a, b) = (p - self.lo, q - self.lo);
        // Joined as they come, to see when they cover it all.
        let slack = 1e-9;
        let whole =
            |out: &[(f64, f64)]| matches!(out, [(s, t)] if *s <= slack && *t >= 1.0 - slack);
        for grid in &self.grids {
            let rows = (a.y.min(b.y) - self.tol, a.y.max(b.y) + self.tol);
            for y in grid.row(rows.0)..=grid.row(rows.1) {
                // The cells of this row the edge goes through.
                let (bottom, top) = grid.band(y, self.tol);
                let (s, t) = across_band(a, b, bottom, top);
                for x in grid.column(s - self.tol)..=grid.column(t + self.tol) {
                    let before = out.len();
                    for &t in &grid.cells[y * grid.wide + x] {
                        let t = t as usize;
                        if self.near[t] <= far {
                            // This and the rest are behind all of it.
                            break;
                        }
                        if std::mem::replace(&mut self.tried[t], self.edge) == self.edge {
                            continue;
                        }
                        if let Some(facet) = &self.facets[t]
                            && let Some(span) = facet.hides(p, q, depth, self.tol, self.tol)
                            && let Some(span) = match how(t) {
                                Hides::ToBorder => Some(span),
                                Hides::Within => facet.hides(p, q, depth, self.tol, -self.tol),
                                Hides::Nothing => None,
                            }
                        {
                            out.push(span);
                            if out.len() >= before + 16 || whole(&[span]) {
                                *out = joined(std::mem::take(out), slack);
                                if whole(out) {
                                    return;
                                }
                            }
                        }
                    }
                    if out.len() > before {
                        *out = joined(std::mem::take(out), slack);
                        if whole(out) {
                            return;
                        }
                    }
                }
            }
        }
    }
}

/// The least and greatest x of the line from `a` to `b` between two heights.
fn across_band(a: DVec2, b: DVec2, bottom: f64, top: f64) -> (f64, f64) {
    let rise = b.y - a.y;
    if rise.abs() <= (top - bottom) * 1e-6 {
        return (a.x.min(b.x), a.x.max(b.x));
    }
    let x = |y: f64| a.x + (b.x - a.x) * ((y - a.y) / rise).clamp(0.0, 1.0);
    let (s, t) = (x(bottom), x(top));
    (s.min(t), s.max(t))
}

impl Facet {
    /// The part of an edge it is in front of, `border` out from its own (or in, if negative).
    fn hides(
        &self,
        p: DVec2,
        q: DVec2,
        depth: (f64, f64),
        tol: f64,
        border: f64,
    ) -> Option<(f64, f64)> {
        let (mut s, mut t) = (0.0f64, 1.0f64);
        // Keep where `from + (to - from)·x` is over zero.
        let mut keep = |from: f64, to: f64| {
            if from <= 0.0 && to <= 0.0 {
                return false;
            }
            if from < 0.0 {
                s = s.max(from / (from - to));
            } else if to < 0.0 {
                t = t.min(from / (from - to));
            }
            s < t
        };
        // How far in front of the edge it is, past what rounding makes of its slope.
        let at = |x: DVec2| self.depth + self.slope.dot(x - self.at[0]);
        let slack = tol * 4.0 * (1.0 + self.slope.length());
        if !keep(at(p) - depth.0 - slack, at(q) - depth.1 - slack) {
            return None;
        }
        for i in 0..3 {
            let (a, b) = (self.at[i], self.at[(i + 1) % 3]);
            let side = (b - a).normalize_or_zero();
            if !keep(side.perp_dot(p - a) + border, side.perp_dot(q - a) + border) {
                return None;
            }
        }
        Some((s, t))
    }
}

/// A piece of a section's outline on the view, and the circle (on the view) it is a facet of.
type CutLoop = Vec<(DVec2, DVec2, Option<Circle>)>;

/// A loop of a section's outline.
struct Loop {
    solid: u32,
    sides: CutLoop,
    /// How much of its length is of each material.
    of: BTreeMap<Option<u32>, f64>,
}

struct Section {
    /// What is behind the cut.
    kept: Mesh,
    /// Which of the mesh's triangles each of those is, or is a piece of.
    from: Vec<u32>,
    /// Which of its vertices are on the cut.
    on: Vec<bool>,
    /// The outline of each solid as straight pieces.
    outlines: BTreeMap<u32, Vec<(DVec2, DVec2)>>,
    /// One solid's after another's.
    loops: Vec<Loop>,
    /// The solids with an outline that doesn't close.
    open: BTreeSet<u32>,
}

impl Section {
    fn on_cut(&self, vertex: u32) -> bool {
        self.on.get(vertex as usize).copied().unwrap_or(false)
    }
}

/// The ways on from each vertex round each solid, and what each goes along is made of.
type Ways = BTreeMap<(u32, u32), Vec<(u32, Option<u32>)>>;

fn section(mesh: &Mesh, solids: &Solids, camera: &Camera, depth: f64, size: f64) -> Section {
    // A vertex on the cut counts as behind it, for all its faces alike, so outlines close.
    let over: Vec<f64> = mesh
        .vertices
        .iter()
        .map(|v| v.dot(camera.toward) - depth)
        .collect();
    let front = |i: u32| over[i as usize] > size * 1e-9;
    let mut kept = Mesh {
        vertices: mesh.vertices.clone(),
        triangles: Vec::new(),
    };
    let mut from_triangle: Vec<u32> = Vec::new();
    let mut on: Vec<bool> = over.iter().map(|d| d.abs() <= size * 1e-9).collect();
    let mut cuts: HashMap<(u32, u32), u32> = HashMap::new();
    let mut next = Ways::new();
    for (i, t) in mesh.triangles.iter().enumerate() {
        let ahead = t.iter().filter(|i| front(**i)).count();
        if ahead == 0 {
            kept.triangles.push(*t);
            from_triangle.push(i as u32);
        }
        if ahead == 0 || ahead == 3 {
            continue;
        }
        // Turned so that the first corner is the one alone on its side.
        let alone = (0..3).find(|k| front(t[*k]) == (ahead == 1)).unwrap_or(0);
        let [a, b, c] = [t[alone], t[(alone + 1) % 3], t[(alone + 2) % 3]];
        let mut cut = |i: u32, j: u32| {
            // Through a vertex: there, not at a new one in its place.
            if let Some(v) = [i, j].into_iter().find(|v| on[*v as usize]) {
                return v;
            }
            *cuts.entry((i.min(j), i.max(j))).or_insert_with(|| {
                let (i, j) = (i.min(j) as usize, i.max(j) as usize);
                let x = (over[i] / (over[i] - over[j])).clamp(0.0, 1.0);
                kept.vertices
                    .push(mesh.vertices[i].lerp(mesh.vertices[j], x));
                kept.vertices.len() as u32 - 1
            })
        };
        let (ab, ac) = (cut(a, b), cut(a, c));
        let mut keep = |t: [u32; 3]| {
            if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                kept.triangles.push(t);
                from_triangle.push(i as u32);
            }
        };
        let (from, to) = if ahead == 1 {
            keep([ab, b, c]);
            keep([ab, c, ac]);
            (ac, ab)
        } else {
            keep([a, ab, ac]);
            (ab, ac)
        };
        if from != to {
            let ways = next.entry((solids.of(i), from)).or_default();
            ways.push((to, solids.material(i)));
        }
    }
    on.resize(kept.vertices.len(), true);
    let flat = |i: u32| camera.flat(kept.vertices[i as usize]);
    let mut outlines: BTreeMap<u32, Vec<(DVec2, DVec2)>> = BTreeMap::new();
    for ((solid, a), to) in &next {
        let outline = outlines.entry(*solid).or_default();
        outline.extend(to.iter().map(|(b, _)| (flat(*a), flat(*b))));
    }
    let mut open = BTreeSet::new();
    let mut loops = Vec::new();
    while let Some(&(solid, first)) = next.keys().next() {
        let mut points = vec![first];
        let mut of: BTreeMap<Option<u32>, f64> = BTreeMap::new();
        let mut at = first;
        while let Some(ways) = next.get_mut(&(solid, at)) {
            let Some((to, material)) = ways.pop() else {
                break;
            };
            if ways.is_empty() {
                next.remove(&(solid, at));
            }
            *of.entry(material).or_default() += flat(at).distance(flat(to));
            points.push(to);
            at = to;
            if at == first {
                break;
            }
        }
        if at != first {
            open.insert(solid);
        }
        let points: Vec<DVec3> = points.iter().map(|i| flat(*i).extend(0.0)).collect();
        let sides = outlined(straightened(points, size), size);
        if !sides.is_empty() {
            loops.push(Loop { solid, sides, of });
        }
    }
    Section {
        kept,
        from: from_triangle,
        on,
        outlines,
        loops,
        open,
    }
}

/// A chain without the points partway along its straight sides (where the cut crosses from one
/// triangle of a face to the next).
fn straightened(mut points: Vec<DVec3>, size: f64) -> Vec<DVec3> {
    points.dedup_by(|a, b| a.distance(*b) <= size * 1e-6);
    let closed = points.len() > 3
        && points
            .first()
            .zip(points.last())
            .is_some_and(|(a, b)| a.distance(*b) <= size * 1e-6);
    if closed {
        points.pop();
        points.push(points[0]);
        start_at_corner(&mut points);
    }
    let mut out: Vec<DVec3> = Vec::with_capacity(points.len());
    for p in points {
        while let [.., a, b] = out[..] {
            let along = (p - a).normalize_or_zero();
            let on = (b - a).reject_from(along).length() <= size * 1e-6;
            if along != DVec3::ZERO && on && (b - a).dot(p - b) > 0.0 {
                out.pop();
            } else {
                break;
            }
        }
        out.push(p);
    }
    out
}

fn outlined(mut points: Vec<DVec3>, size: f64) -> CutLoop {
    if points.len() > 3 && points.first() == points.last() {
        start_at_arc_end(&mut points, size);
    }
    let mut circles: Vec<Option<Circle>> = vec![None; points.len()];
    for run in runs(&points, size) {
        circles[run.first..run.first + run.edges].fill(Some(run.circle));
    }
    points
        .windows(2)
        .zip(circles)
        .map(|(w, c)| (w[0].truncate(), w[1].truncate(), c))
        .collect()
}

/// What a section cuts, by its outline's sides in rows up the view.
struct Outline<'a> {
    sides: &'a [(DVec2, DVec2)],
    rows: Vec<Vec<u32>>,
    /// Its box.
    low: DVec2,
    high: DVec2,
    row: f64,
}

impl<'a> Outline<'a> {
    fn new(sides: &'a [(DVec2, DVec2)]) -> Self {
        let (low, high) = sides.iter().flat_map(|(a, b)| [*a, *b]).fold(
            (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)),
            |(lo, hi), p| (lo.min(p), hi.max(p)),
        );
        let count = sides.len().clamp(1, 1000);
        let mut outline = Self {
            sides,
            rows: vec![Vec::new(); count],
            low,
            high,
            row: ((high.y - low.y) / count as f64).max(f64::MIN_POSITIVE),
        };
        for (i, (a, b)) in sides.iter().enumerate() {
            for row in outline.at(a.y.min(b.y))..=outline.at(a.y.max(b.y)) {
                outline.rows[row].push(i as u32);
            }
        }
        outline
    }

    fn at(&self, y: f64) -> usize {
        (((y - self.low.y) / self.row).max(0.0) as usize).min(self.rows.len() - 1)
    }

    /// The parts of the edge from `p` to `q`, behind the cut, that the cut solid is before:
    /// those more than `clear` inside its outline.
    fn hides(&self, p: DVec2, q: DVec2, clear: f64, out: &mut Vec<(f64, f64)>) {
        if p.min(q).cmpgt(self.high).any() || p.max(q).cmplt(self.low).any() {
            return;
        }
        let d = q - p;
        let (left, right) = (p.x.min(q.x), p.x.max(q.x));
        let mut at = vec![0.0, 1.0];
        for side in self.rows[self.at(p.y.min(q.y))..=self.at(p.y.max(q.y))]
            .iter()
            .flatten()
        {
            let (a, b) = self.sides[*side as usize];
            if a.x.max(b.x) < left || a.x.min(b.x) > right {
                continue;
            }
            let e = b - a;
            let cross = d.perp_dot(e);
            if cross == 0.0 {
                continue;
            }
            let t = (a - p).perp_dot(e) / cross;
            let s = (a - p).perp_dot(d) / cross;
            if t > 0.0 && t < 1.0 && (-1e-9..=1.0 + 1e-9).contains(&s) {
                at.push(t);
            }
        }
        at.sort_by(f64::total_cmp);
        for w in at.windows(2) {
            let middle = p + d * ((w[0] + w[1]) * 0.5);
            let beside = || {
                let sides = self.rows[self.at(middle.y)].iter();
                sides.map(|i| self.sides[*i as usize])
            };
            let along = |(a, b): (DVec2, DVec2)| {
                let e = b - a;
                let t = ((middle - a).dot(e) / e.length_squared().max(f64::MIN_POSITIVE))
                    .clamp(0.0, 1.0);
                middle.distance(a + e * t) <= clear
            };
            if w[1] - w[0] > 1e-9
                && inside(middle, beside())
                && !(clear > 0.0 && beside().any(along))
            {
                out.push((w[0], w[1]));
            }
        }
    }
}

/// Whether `p` is within an outline: an odd number of its sides are to the right.
fn inside(p: DVec2, outline: impl Iterator<Item = (DVec2, DVec2)>) -> bool {
    outline
        .filter(|(a, b)| {
            (a.y > p.y) != (b.y > p.y) && a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) > p.x
        })
        .count()
        % 2
        == 1
}

/// A piece of what is cut: its outer loop and the holes in it.
type Piece = Vec<Vec<Shape>>;

/// One solid's loops as shapes, gathered into pieces, each with the material most of its
/// outline is of (a solid may have faces of several, as a painted wall does).
fn pieces(loops: &[Loop], size: f64) -> Vec<(Piece, Option<u32>)> {
    let of: Vec<_> = loops.iter().map(|l| &l.of).collect();
    let loops: Vec<&CutLoop> = loops.iter().map(|l| &l.sides).collect();
    let sides: Vec<Vec<(DVec2, DVec2)>> = loops
        .iter()
        .map(|l| l.iter().map(|(a, b, _)| (*a, *b)).collect())
        .collect();
    let closed = |l: &CutLoop| {
        l.len() > 1
            && l.first()
                .zip(l.last())
                .is_some_and(|(a, b)| a.0.distance(b.1) <= size * 1e-6)
    };
    // How many loops each is in: an even number is an outside.
    let boxes: Vec<(DVec2, DVec2)> = sides
        .iter()
        .map(|l| {
            let none = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
            l.iter()
                .fold(none, |(lo, hi), (a, _)| (lo.min(*a), hi.max(*a)))
        })
        .collect();
    let around = |i: usize| -> Vec<usize> {
        let Some((a, b)) = sides[i].first() else {
            return Vec::new();
        };
        let p = (*a + *b) * 0.5;
        (0..loops.len())
            .filter(|j| {
                let (lo, hi) = boxes[*j];
                *j != i
                    && p.cmpge(lo).all()
                    && p.cmple(hi).all()
                    && closed(loops[*j])
                    && inside(p, sides[*j].iter().copied())
            })
            .collect()
    };
    let around: Vec<Vec<usize>> = (0..loops.len()).map(around).collect();
    let whole = |i: usize| closed(loops[i]);
    (0..loops.len())
        .filter(|i| whole(*i) && around[*i].len().is_multiple_of(2))
        .map(|i| {
            let holes = (0..loops.len()).filter(|j| {
                whole(*j) && around[*j].contains(&i) && around[*j].len() == around[i].len() + 1
            });
            let own: Vec<usize> = std::iter::once(i).chain(holes).collect();
            let mut most: BTreeMap<Option<u32>, f64> = BTreeMap::new();
            for (material, length) in own.iter().flat_map(|k| of[*k]) {
                *most.entry(*material).or_default() += length;
            }
            // (The first of two that are as much.)
            let most = most.into_iter().rev().max_by(|a, b| a.1.total_cmp(&b.1));
            let shapes = own.iter().map(|k| in_order(loops[*k], size)).collect();
            (shapes, most.and_then(|(material, _)| material))
        })
        .collect()
}

/// A loop's shapes one after another round it, each arc whole.
fn in_order(l: &CutLoop, size: f64) -> Vec<Shape> {
    l.chunk_by(|a, b| a.2.is_some() && a.2 == b.2)
        .flat_map(|run| {
            let mut work = Linework::new(size);
            for (a, b, circle) in run {
                work.cut(*a, *b, circle.as_ref());
            }
            work.shapes().into_iter().map(|(s, _)| s)
        })
        .collect()
}

/// Break the cut's lines, and its pieces' sides, where the corner of another solid's outline is
/// on them. Lines on one line are drawn as one: without this, the floor under a wall would be
/// one line as long as the floor, which isn't a side of the wall.
fn parted(out: &mut Drawn, loops: &[Loop], size: f64) {
    if loops.chunk_by(|a, b| a.solid == b.solid).nth(1).is_none() {
        return;
    }
    // (Not the points partway round an arc.)
    let mut corners: Vec<DVec2> = Vec::new();
    for sides in loops.iter().map(|l| &l.sides) {
        let mut before = sides.last();
        for side in sides {
            if let Some((_, end, circle)) = before
                && (circle.is_none() || *circle != side.2)
            {
                corners.extend([*end, side.0]);
            }
            before = Some(side);
        }
    }
    corners.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    corners.dedup();
    let tol = size * 3e-6;
    let broken = |shape: Shape| {
        let b = shape.bounds();
        let from = corners.partition_point(|c| c.x < b.min.x - tol);
        let near = corners[from..].iter().take_while(|c| c.x <= b.max.x + tol);
        let near = near.filter(|c| c.y >= b.min.y - tol && c.y <= b.max.y + tol);
        broken(shape, near.copied(), tol)
    };
    let origins = std::mem::take(&mut out.origins);
    for ((shape, ink), of) in std::mem::take(&mut out.shapes).into_iter().zip(origins) {
        let parts = match ink {
            Ink::Cut => broken(shape),
            _ => vec![shape],
        };
        out.origins.extend(parts.iter().map(|_| of.clone()));
        out.shapes.extend(parts.into_iter().map(|s| (s, ink)));
    }
    for side in out.cut.iter_mut().flatten() {
        *side = side.iter().flat_map(|s| broken(*s)).collect();
    }
}
