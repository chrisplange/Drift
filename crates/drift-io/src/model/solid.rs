//! The model itself, shaded, from wherever it is looked at: for turning it about and pointing
//! at its faces. (The views are lines, drawn exactly by [`super::project`]; this is a picture,
//! made afresh many times a second.)

use std::collections::HashMap;
use std::ops::Range;

use drift_core::{DVec2, DVec3};

use super::cut::Pane;
use super::faces::Faces;
use super::mesh::Mesh;
use super::project::{CREASE, Camera, normals};

/// More triangles than this at a corner (the middle of a fan) aren't smoothed over.
const MANY_ROUND: usize = 64;
/// More lines than this are more than can be told apart.
const MANY_LINES: usize = 30_000;

/// What about a mesh stays the same however it is turned.
#[derive(Clone, Debug, Default)]
pub struct Solid {
    /// Each triangle's normals at its corners: a round surface's run on from one facet to the
    /// next.
    normals: Vec<[DVec3; 3]>,
    edges: Vec<Edge>,
    middle: DVec3,
    radius: f64,
}

#[derive(Clone, Debug)]
struct Edge {
    a: u32,
    b: u32,
    /// The normals beside it, where it shows only as an outline.
    round: Option<[DVec3; 2]>,
}

impl Solid {
    pub fn new(mesh: &Mesh, faces: &Faces) -> Self {
        let flat = normals(mesh, mesh.diagonal());
        // The triangles at each vertex, one vertex after another.
        let mut first = vec![0usize; mesh.vertices.len() + 1];
        for i in mesh.triangles.iter().flatten() {
            first[*i as usize + 1] += 1;
        }
        for i in 1..first.len() {
            first[i] += first[i - 1];
        }
        let mut next = first.clone();
        let mut at = vec![0u32; mesh.triangles.len() * 3];
        for (t, corners) in mesh.triangles.iter().enumerate() {
            for i in corners {
                at[next[*i as usize]] = t as u32;
                next[*i as usize] += 1;
            }
        }
        let smooth = |t: usize, corner: u32| {
            let own = flat[t];
            let around = &at[first[corner as usize]..first[corner as usize + 1]];
            if !faces.is_round(t) || around.len() > MANY_ROUND {
                return own;
            }
            let mut sum = DVec3::ZERO;
            for o in around.iter().map(|o| *o as usize) {
                if flat[o].dot(own) < CREASE {
                    continue;
                }
                // (Where it runs out into a flat face it is level with that.)
                if !faces.is_round(o) {
                    return flat[o];
                }
                sum += flat[o];
            }
            sum.normalize_or(own)
        };
        let normals = mesh
            .triangles
            .iter()
            .enumerate()
            .map(|(t, corners)| corners.map(|c| smooth(t, c)))
            .collect();

        let mut sides: Vec<(u32, u32, u32, bool)> = Vec::with_capacity(mesh.triangles.len() * 3);
        for (i, t) in mesh.triangles.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                sides.push((a.min(b), a.max(b), i as u32, a < b));
            }
        }
        sides.sort_unstable();
        let mut edges = Vec::new();
        for same in sides.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
            let (a, b, ..) = same[0];
            let mut round = None;
            if let [(.., f, fwd), (.., g, gwd)] = *same {
                if faces.same(f as usize, g as usize) {
                    continue;
                }
                let n = flat[f as usize];
                let m = flat[g as usize];
                let m = if fwd == gwd { -m } else { m };
                round = (n.dot(m) >= CREASE).then_some([n, m]);
            }
            edges.push(Edge { a, b, round });
        }
        let (lo, hi) = mesh.bounds();
        Self {
            normals,
            edges,
            middle: (lo + hi) * 0.5,
            radius: lo.distance(hi) * 0.5,
        }
    }

    /// The same, looked at as the `whole` it is some parts of is: about its middle, and as
    /// large, so what is left of a model stays where it is.
    #[must_use]
    pub fn within(self, whole: &Solid) -> Self {
        Self {
            middle: whole.middle,
            radius: whole.radius,
            ..self
        }
    }

    /// The radius of a ball that holds it however it is turned, in the file's units.
    pub fn radius(&self) -> f64 {
        self.radius
    }

    /// Where a point is in a picture, and how near: from its top left corner, in pixels.
    pub fn place(&self, lens: &Lens, p: DVec3) -> DVec3 {
        let p = p - self.middle;
        self.placed(lens, p)
            .extend(p.dot(lens.camera.toward) * lens.px)
    }

    /// Where a point that far from the model's middle is in a picture.
    pub fn placed(&self, lens: &Lens, from_middle: DVec3) -> DVec2 {
        let flat = lens.camera.flat(from_middle) * lens.px;
        lens.middle + DVec2::new(flat.x, -flat.y)
    }
}

/// How a picture is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    /// In the file's axes.
    pub camera: Camera,
    /// Pixels to a unit of the file.
    pub px: f64,
    /// Where the model's middle is, in pixels from the top left corner.
    pub middle: DVec2,
    /// Pixels across and down.
    pub size: [usize; 2],
}

/// How wide the rim of a pane is drawn, in pixels.
const RIM: f64 = 1.5;
/// A pane this near the solid's face, in pixels of depth, on either side of it from one pixel
/// to the next, goes into it there.
const NEAR: f32 = 8.0;

/// How a pane through the model shows at a pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Veil {
    /// It isn't there.
    #[default]
    None,
    /// It is, behind the solid.
    Behind,
    /// It is, in front of whatever else is.
    Clear,
    /// Its rim, likewise.
    Rim,
    /// Where it goes into the solid.
    Cut,
}

/// A picture of the model, by rows from the top.
#[derive(Clone, Debug, Default)]
pub struct Shot {
    pub size: [usize; 2],
    /// The face at each pixel, from 1, or 0 for none.
    pub faces: Vec<u32>,
    /// How light it is there, 0 to 1.
    pub light: Vec<f32>,
    depth: Vec<f32>,
}

impl Shot {
    pub fn new(mesh: &Mesh, faces: &Faces, solid: &Solid, lens: &Lens) -> Self {
        let [w, h] = lens.size;
        let mut shot = Shot {
            size: lens.size,
            faces: vec![0; w * h],
            light: vec![0.0; w * h],
            depth: vec![f32::NEG_INFINITY; w * h],
        };
        let points: Vec<DVec3> = mesh
            .vertices
            .iter()
            .map(|v| solid.place(lens, *v))
            .collect();
        let camera = &lens.camera;
        // From over the looker's left shoulder, and some from the sky.
        let lamp = DVec3::new(-0.35, 0.6, 0.72).normalize();
        let lit = |n: DVec3| {
            let n = DVec3::new(n.dot(camera.right), n.dot(camera.up), n.dot(camera.toward));
            // (An open one's inside, or a face wound the wrong way.)
            let n = if n.z < 0.0 { -n } else { n };
            0.34 + 0.5 * n.dot(lamp).max(0.0) + 0.16 * (n.y * 0.5 + 0.5)
        };
        for ((t, corners), at) in mesh.triangles.iter().zip(&solid.normals).zip(0..) {
            let [a, b, c] = t.map(|i| points[i as usize]);
            let (ab, ac) = ((b - a).truncate(), (c - a).truncate());
            let twice = ab.perp_dot(ac);
            if twice.abs() < 1e-9 {
                continue;
            }
            let columns = covered(a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x), w);
            let rows = covered(a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y), h);
            if columns.is_empty() || rows.is_empty() {
                continue;
            }
            let [la, lb, lc] = corners.map(lit);
            let face = faces.of(at) + 1;
            // How far along `ab` and `ac` a pixel is, which goes up evenly along a row.
            let step = DVec2::new(ac.y, -ab.y) / twice;
            for y in rows {
                let p = DVec2::new(columns.start as f64 + 0.5, y as f64 + 0.5) - a.truncate();
                let mut uv = DVec2::new(p.perp_dot(ac), ab.perp_dot(p)) / twice;
                for k in y * w + columns.start..y * w + columns.end {
                    if uv.x >= -1e-9 && uv.y >= -1e-9 && uv.x + uv.y <= 1.0 + 1e-9 {
                        let z = (a.z + uv.x * (b.z - a.z) + uv.y * (c.z - a.z)) as f32;
                        if z > shot.depth[k] {
                            shot.depth[k] = z;
                            shot.faces[k] = face;
                            shot.light[k] = (la + uv.x * (lb - la) + uv.y * (lc - la)) as f32;
                        }
                    }
                    uv += step;
                }
            }
        }
        shot
    }

    /// The face at a pixel.
    pub fn at(&self, p: DVec2) -> Option<u32> {
        let [w, h] = self.size;
        if !(p.x >= 0.0 && p.y >= 0.0 && p.x < w as f64 && p.y < h as f64) {
            return None;
        }
        self.faces[p.y as usize * w + p.x as usize].checked_sub(1)
    }

    /// Where a pane through the model shows in the picture, pixel by pixel: in front of all that
    /// is there, not behind any of the solid.
    pub fn veiled(&self, solid: &Solid, lens: &Lens, pane: &Pane) -> Vec<Veil> {
        let [w, h] = self.size;
        let mut out = vec![Veil::None; w * h];
        let flat = |v: DVec3| {
            let v = lens.camera.flat(v) * lens.px;
            DVec2::new(v.x, -v.y)
        };
        let deep = |v: DVec3| v.dot(lens.camera.toward) * lens.px;
        let middle = solid.placed(lens, pane.middle);
        let [u, v] = pane.half.map(flat);
        let twice = u.perp_dot(v);
        // (Seen edge-on it is under a pixel wide.)
        if twice.abs() < 1.0 || !twice.is_finite() {
            return out;
        }
        let reach = u.abs() + v.abs();
        let columns = covered(middle.x - reach.x, middle.x + reach.x, w);
        let rows = covered(middle.y - reach.y, middle.y + reach.y, h);
        // How much of each side a rim's width is.
        let rim = DVec2::new(RIM / u.length().max(RIM), RIM / v.length().max(RIM));
        let (z, zu, zv) = (deep(pane.middle), deep(pane.half[0]), deep(pane.half[1]));
        // How far in front of the solid it is at each pixel it covers.
        let mut before = vec![f32::NAN; w * h];
        for y in rows.clone() {
            for x in columns.clone() {
                let d = DVec2::new(x as f64 + 0.5, y as f64 + 0.5) - middle;
                let (a, b) = (d.perp_dot(v) / twice, u.perp_dot(d) / twice);
                if a.abs() > 1.0 || b.abs() > 1.0 {
                    continue;
                }
                let k = y * w + x;
                before[k] = (z + a * zu + b * zv) as f32 - self.depth[k];
                out[k] = if before[k] < 0.0 {
                    Veil::Behind
                } else if a.abs() > 1.0 - rim.x || b.abs() > 1.0 - rim.y {
                    Veil::Rim
                } else {
                    Veil::Clear
                };
            }
        }
        // Where it goes into the solid: just in front of it, beside where it is just behind.
        // (Not where a nearer part of the solid only hides it.)
        for y in rows {
            for x in columns.clone() {
                let k = y * w + x;
                if !(0.0..=NEAR).contains(&before[k]) {
                    continue;
                }
                let beside = [
                    (x > 0).then(|| k - 1),
                    (x + 1 < w).then(|| k + 1),
                    (y > 0).then(|| k - w),
                    (y + 1 < h).then(|| k + w),
                ];
                let near = |n: usize| (-NEAR..0.0).contains(&before[n]);
                if beside.into_iter().flatten().any(near) {
                    out[k] = Veil::Cut;
                }
            }
        }
        out
    }

    /// The edges and outlines that show, in pixels, run together where one goes on from another.
    pub fn lines(&self, mesh: &Mesh, solid: &Solid, lens: &Lens) -> Vec<Vec<DVec2>> {
        strung(&self.pieces(mesh, solid, lens))
    }

    fn pieces(&self, mesh: &Mesh, solid: &Solid, lens: &Lens) -> Vec<[DVec2; 2]> {
        let mut out = Vec::new();
        let toward = lens.camera.toward;
        for e in &solid.edges {
            if let Some([n, m]) = e.round
                && (n.dot(toward) > 0.0) == (m.dot(toward) > 0.0)
            {
                continue;
            }
            let [a, b] = [e.a, e.b].map(|i| solid.place(lens, mesh.vertices[i as usize]));
            let steps = (a.truncate().distance(b.truncate()) / 1.5).ceil();
            if !(1.0..1e5).contains(&steps) {
                continue;
            }
            let at = |k: f64| a.lerp(b, k / steps);
            let mut from = None;
            for k in 0..=steps as u32 {
                let k = f64::from(k);
                let seen = k < steps && self.shows(at(k + 0.5));
                match (seen, from) {
                    (true, None) => from = Some(k),
                    (false, Some(start)) => {
                        // (A bit of a long edge is one passing behind an outline.)
                        if k - start > 2.0 || steps < 5.0 {
                            out.push([at(start).truncate(), at(k).truncate()]);
                        }
                        from = None;
                    }
                    _ => {}
                }
            }
            if out.len() > MANY_LINES {
                break;
            }
        }
        out
    }

    /// Whether a point on an edge is in front of what is round it. (One right behind it is its
    /// own faces, which may be steep: some of what is beside it has to be behind.) `p` is as
    /// [`Solid::place`] has it.
    pub fn shows(&self, p: DVec3) -> bool {
        let [w, h] = self.size;
        if !(p.x >= 0.0 && p.y >= 0.0 && p.x < w as f64 && p.y < h as f64) {
            return false;
        }
        let (x, y) = (p.x as usize, p.y as usize);
        let near = p.z as f32 + 1.5;
        let mut behind = 0;
        for y in y.saturating_sub(1)..(y + 2).min(h) {
            for x in x.saturating_sub(1)..(x + 2).min(w) {
                behind += u32::from(self.depth[y * w + x] <= near);
            }
        }
        behind >= 3
    }
}

/// Pieces that meet end to end, two by two and without a corner, as one line each: drawn apart,
/// the ends of a circle's many would show as beads.
fn strung(pieces: &[[DVec2; 2]]) -> Vec<Vec<DVec2>> {
    let key = |p: DVec2| (p * 64.0).round().to_array().map(|v| v as i64);
    let mut at: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    for (i, piece) in pieces.iter().enumerate() {
        for p in piece {
            at.entry(key(*p)).or_default().push(i);
        }
    }
    let mut used = vec![false; pieces.len()];
    // On from the end of a line, as far as it goes.
    let follow = |line: &mut Vec<DVec2>, used: &mut Vec<bool>| {
        while let [.., before, end] = line[..] {
            let Some([a, b]) = at.get(&key(end)).map(Vec::as_slice) else {
                break;
            };
            let Some(next) = [*a, *b].into_iter().find(|i| !used[*i]) else {
                break;
            };
            let [p, q] = pieces[next];
            let to = if key(p) == key(end) { q } else { p };
            let (was, on) = (
                (end - before).normalize_or_zero(),
                (to - end).normalize_or_zero(),
            );
            if was.dot(on) < 0.7 {
                break;
            }
            used[next] = true;
            line.push(to);
        }
    };
    let mut out = Vec::new();
    for i in 0..pieces.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut line = pieces[i].to_vec();
        follow(&mut line, &mut used);
        line.reverse();
        follow(&mut line, &mut used);
        out.push(line);
    }
    out
}

/// The pixels whose middles are from `lo` to `hi`, of `n`.
fn covered(lo: f64, hi: f64, n: usize) -> Range<usize> {
    let from = (lo - 0.5).ceil().max(0.0) as usize;
    let to = ((hi - 0.5).floor() + 1.0).clamp(0.0, n as f64) as usize;
    from..to
}
