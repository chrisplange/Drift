//! One view of a mesh: its edges, seen from a side, with what is behind the model found hidden.
//!
//! Which edges: those where two faces meet at more than [`CREASE`], open borders, and the
//! silhouette (where a rounded surface turns away). The facets' other edges are only how the
//! mesh was cut. Each edge is then cut against every triangle in front of it, exactly (not on
//! a grid of pixels), so the ends of its visible parts are where they are in the model.

use std::collections::{BTreeMap, HashMap, HashSet};

use drift_core::{DVec2, DVec3, Shape};

use super::arcs::{Circle, runs, start_at_arc_end, start_at_corner};
use super::lines::{Ellipse, Ink, Linework, joined, less};
use super::mesh::Mesh;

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
    /// The solid a section cuts, each piece its outer loop and then its holes.
    pub cut: Vec<Vec<Vec<Shape>>>,
    /// The section's outlines don't close: the mesh has gaps there, so it isn't hatched whole.
    pub open_cut: bool,
}

/// A straight edge to draw, and the circle it is a facet of.
struct Edge {
    a: u32,
    b: u32,
    /// The normals beside it, for a silhouette (faces that go on round the same surface don't
    /// hide it).
    round: Option<[DVec3; 2]>,
    circle: Option<usize>,
}

/// Draw `mesh` from `camera`. `cut` takes away all that is nearer the looker than it (a depth
/// along [`Camera::toward`]) and draws what is cut through.
pub fn draw(mesh: &Mesh, camera: &Camera, cut: Option<f64>, hidden: bool) -> Drawn {
    let size = mesh.diagonal();
    let mut out = Drawn::default();
    let mut work = Linework::new(size);
    let section = cut.map(|depth| section(mesh, camera, depth, size));
    let mesh = section.as_ref().map_or(mesh, |s| &s.kept);
    let capped = Outline::new(section.as_ref().map_or(&[][..], |s| &s.outline));
    let normals = normals(mesh, size);
    let (edges, circles) = edges(mesh, &normals, camera, size, section.as_ref());
    let ellipses: Vec<Option<usize>> = circles
        .iter()
        .map(|c| Ellipse::of(c, |p| camera.flat(p)).map(|e| work.ellipse(e)))
        .collect();
    let mut front = Front::new(mesh, camera, size);
    let nearest = nearest(mesh, camera, &edges);
    let round = edges.iter().any(|e| e.round.is_some());
    let surfaces = round.then(|| Surfaces::new(mesh, &normals));
    let (mut near, mut own) = (Vec::new(), Vec::new());
    for e in edges
        .iter()
        .zip(nearest)
        .filter_map(|(e, n)| n.then_some(e))
    {
        let (a, b) = (mesh.vertices[e.a as usize], mesh.vertices[e.b as usize]);
        let (p, q) = (camera.flat(a), camera.flat(b));
        let length = p.distance(q);
        if length <= size * 1e-6 {
            continue;
        }
        let depth = (a.dot(camera.toward), b.dot(camera.toward));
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
            if let Some(beside) = e.round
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
        if let Some(cut) = cut
            && depth.0.min(depth.1) < cut - size * 1e-6
        {
            capped.hides(p, q, &mut near);
        }
        let scrap = (size * 3e-5 / length).min(0.4);
        // Bits seen or hidden for less than this are the mesh's own unevenness.
        let dark: Vec<_> = joined(std::mem::take(&mut near), size * 1e-6 / length)
            .into_iter()
            .filter(|(s, t)| t - s > scrap)
            .collect();
        let light = less(&[(0.0, 1.0)], &dark, scrap);
        let dark = less(&[(0.0, 1.0)], &light, 0.0);
        let mut ink = |spans: &[(f64, f64)], ink: Ink| {
            for (s, t) in spans {
                let (s, t) = (p.lerp(q, *s), p.lerp(q, *t));
                match e.circle.and_then(|c| ellipses[c]) {
                    Some(k) => work.arc(k, s, t, ink),
                    None => work.segment(s, t, ink),
                }
            }
        };
        ink(&light, Ink::Visible);
        if hidden {
            ink(&dark, Ink::Hidden);
        }
    }
    if let Some(s) = &section {
        for l in &s.loops {
            for (a, b, circle) in l {
                work.cut(*a, *b, circle.as_ref());
            }
        }
        out.cut = pieces(&s.loops, size);
        out.open_cut = s.open;
    }
    out.shapes = work.shapes();
    out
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

/// The edges to draw, and the circles some are facets of.
fn edges(
    mesh: &Mesh,
    normals: &[DVec3],
    camera: &Camera,
    size: f64,
    section: Option<&Section>,
) -> (Vec<Edge>, Vec<Circle>) {
    // Each edge's faces, and whether the face runs along it from the lower vertex. (Ordered,
    // so the same model always makes the same drawing.)
    let mut faces: BTreeMap<(u32, u32), Vec<(usize, bool)>> = BTreeMap::new();
    for (i, t) in mesh.triangles.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            faces
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((i, a < b));
        }
    }
    let mut sharp = Vec::new();
    let mut round = Vec::new();
    for (&(a, b), faces) in &faces {
        match faces[..] {
            [(f, fwd), (g, gwd)] => {
                let n = normals[f];
                // (Faces wound opposite ways, as sloppy files have them.)
                let m = if fwd == gwd { -normals[g] } else { normals[g] };
                if n.dot(m) < CREASE {
                    sharp.push((a, b));
                } else {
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
                    if side(n) != side(m) {
                        round.push(Edge {
                            a,
                            b,
                            round: Some([n, m]),
                            circle: None,
                        });
                    }
                }
            }
            // The cut's own outline is drawn as such.
            [_] if section.is_some_and(|s| s.on_cut(a) && s.on_cut(b)) => {}
            _ => sharp.push((a, b)),
        }
    }
    let (mut edges, circles) = circled(mesh, &sharp, size);
    edges.extend(round);
    (edges, circles)
}

/// The sharp edges, with the circles that runs of them go round.
fn circled(mesh: &Mesh, sharp: &[(u32, u32)], size: f64) -> (Vec<Edge>, Vec<Circle>) {
    let mut at: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, (a, b)) in sharp.iter().enumerate() {
        at.entry(*a).or_default().push(i);
        at.entry(*b).or_default().push(i);
    }
    let mut circle_of: Vec<Option<usize>> = vec![None; sharp.len()];
    let mut circles = Vec::new();
    let mut used = vec![false; sharp.len()];
    // From where chains end first, then what is left: closed ones.
    let ends = (0..sharp.len()).flat_map(|i| [(i, sharp[i].0), (i, sharp[i].1)]);
    let ends = ends.filter(|(_, v)| at.get(v).is_some_and(|e| e.len() != 2));
    let rest = (0..sharp.len()).map(|i| (i, sharp[i].0));
    for (first, from) in ends.chain(rest) {
        if used[first] {
            continue;
        }
        let mut chain = Vec::new();
        let mut points = vec![from];
        let (mut e, mut v) = (first, from);
        loop {
            used[e] = true;
            chain.push(e);
            v = if sharp[e].0 == v {
                sharp[e].1
            } else {
                sharp[e].0
            };
            points.push(v);
            match at.get(&v).map(Vec::as_slice) {
                Some([a, b]) => e = if *a == e { *b } else { *a },
                _ => break,
            }
            if used[e] {
                break;
            }
        }
        let closed = points.len() > 3 && points.first() == points.last();
        let mut points: Vec<DVec3> = points.iter().map(|i| mesh.vertices[*i as usize]).collect();
        if closed {
            let start = start_at_arc_end(&mut points, size);
            let edges = chain.len();
            chain.rotate_left(start % edges);
        }
        for run in runs(&points, size) {
            circles.push(run.circle);
            for e in &chain[run.first..run.first + run.edges] {
                circle_of[*e] = Some(circles.len() - 1);
            }
        }
    }
    let edges = sharp
        .iter()
        .zip(circle_of)
        .map(|((a, b), circle)| Edge {
            a: *a,
            b: *b,
            round: None,
            circle,
        })
        .collect();
    (edges, circles)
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

struct Section {
    /// What is behind the cut.
    kept: Mesh,
    /// Which of its vertices are on the cut.
    on: Vec<bool>,
    /// The outline as straight pieces.
    outline: Vec<(DVec2, DVec2)>,
    loops: Vec<CutLoop>,
    open: bool,
}

impl Section {
    fn on_cut(&self, vertex: u32) -> bool {
        self.on.get(vertex as usize).copied().unwrap_or(false)
    }
}

fn section(mesh: &Mesh, camera: &Camera, depth: f64, size: f64) -> Section {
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
    let mut on: Vec<bool> = over.iter().map(|d| d.abs() <= size * 1e-9).collect();
    let mut cuts: HashMap<(u32, u32), u32> = HashMap::new();
    let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for t in &mesh.triangles {
        let ahead = t.iter().filter(|i| front(**i)).count();
        if ahead == 0 {
            kept.triangles.push(*t);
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
            next.entry(from).or_default().push(to);
        }
    }
    on.resize(kept.vertices.len(), true);
    let flat = |i: u32| camera.flat(kept.vertices[i as usize]);
    let outline = next
        .iter()
        .flat_map(|(a, to)| to.iter().map(|b| (flat(*a), flat(*b))))
        .collect();
    let mut open = false;
    let mut loops = Vec::new();
    while let Some(&first) = next.keys().next() {
        let mut points = vec![first];
        let mut at = first;
        while let Some(ways) = next.get_mut(&at) {
            let Some(to) = ways.pop() else {
                break;
            };
            if ways.is_empty() {
                next.remove(&at);
            }
            points.push(to);
            at = to;
            if at == first {
                break;
            }
        }
        if at != first {
            open = true;
        }
        let points: Vec<DVec3> = points.iter().map(|i| flat(*i).extend(0.0)).collect();
        let l = outlined(straightened(points, size), size);
        if !l.is_empty() {
            loops.push(l);
        }
    }
    Section {
        kept,
        on,
        outline,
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
    bottom: f64,
    row: f64,
}

impl<'a> Outline<'a> {
    fn new(sides: &'a [(DVec2, DVec2)]) -> Self {
        let heights = || sides.iter().flat_map(|(a, b)| [a.y, b.y]);
        let bottom = heights().fold(f64::MAX, f64::min);
        let top = heights().fold(f64::MIN, f64::max);
        let count = sides.len().clamp(1, 1000);
        let mut outline = Self {
            sides,
            rows: vec![Vec::new(); count],
            bottom,
            row: ((top - bottom) / count as f64).max(f64::MIN_POSITIVE),
        };
        for (i, (a, b)) in sides.iter().enumerate() {
            for row in outline.at(a.y.min(b.y))..=outline.at(a.y.max(b.y)) {
                outline.rows[row].push(i as u32);
            }
        }
        outline
    }

    fn at(&self, y: f64) -> usize {
        (((y - self.bottom) / self.row).max(0.0) as usize).min(self.rows.len() - 1)
    }

    /// The parts of the edge from `p` to `q`, behind the cut, that the cut solid is before.
    fn hides(&self, p: DVec2, q: DVec2, out: &mut Vec<(f64, f64)>) {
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
            let beside = self.rows[self.at(middle.y)].iter();
            if w[1] - w[0] > 1e-9 && inside(middle, beside.map(|i| self.sides[*i as usize])) {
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

/// The cut's loops as shapes, gathered into pieces: an outer loop and the holes in it.
fn pieces(loops: &[CutLoop], size: f64) -> Vec<Vec<Vec<Shape>>> {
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
                    && closed(&loops[*j])
                    && inside(p, sides[*j].iter().copied())
            })
            .collect()
    };
    let around: Vec<Vec<usize>> = (0..loops.len()).map(around).collect();
    let whole = |i: usize| closed(&loops[i]);
    (0..loops.len())
        .filter(|i| whole(*i) && around[*i].len().is_multiple_of(2))
        .map(|i| {
            let holes = (0..loops.len()).filter(|j| {
                whole(*j) && around[*j].contains(&i) && around[*j].len() == around[i].len() + 1
            });
            std::iter::once(i)
                .chain(holes)
                .map(|k| in_order(&loops[k], size))
                .collect()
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
