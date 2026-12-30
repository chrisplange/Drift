//! A solid's triangles and sharp edges, for the 3D view.
//!
//! Faces don't share vertices, so each keeps its own normals. Flat faces are flat-shaded. The
//! round side of a cylinder carries radial normals so its 24 sides shade as one surface, and
//! so do the sides of an extrusion either side of a corner too gentle to be drawn as an edge.

use glam::{DVec2, DVec3};

use crate::{Axis, Shape, Solid};

/// How many sides a cylinder has in the 3D view.
pub const CYLINDER_SIDES: usize = 24;

/// The turn (degrees) at a corner of an extrusion's outline beyond which the corner is drawn
/// as an edge.
pub const SHARP_DEG: f64 = 30.0;

/// Points closer than this (inches) are one point.
const EPS: f64 = 1e-9;

/// Triangles: three indices each, counter-clockwise seen from outside.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

impl Mesh {
    /// Add another mesh's triangles to this one.
    pub fn append(&mut self, other: &Mesh) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// The volume enclosed (cubic inches): positive when the triangles face outward.
    pub fn volume(&self) -> f64 {
        let at = |i: u32| {
            let p = self.positions.get(i as usize).copied().unwrap_or([0.0; 3]);
            DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
        };
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| at(t[0]).dot(at(t[1]).cross(at(t[2]))) / 6.0)
            .sum()
    }
}

/// The point at `uv` across `axis` and `w` along it: a shape's two coordinates are in the
/// order x, y, z without the axis.
pub fn point_on(axis: Axis, uv: DVec2, w: f64) -> DVec3 {
    match axis {
        Axis::X => DVec3::new(w, uv.x, uv.y),
        Axis::Y => DVec3::new(uv.x, w, uv.y),
        Axis::Z => DVec3::new(uv.x, uv.y, w),
    }
}

/// The unit vector along `axis`.
pub fn axis_dir(axis: Axis) -> DVec3 {
    match axis {
        Axis::X => DVec3::X,
        Axis::Y => DVec3::Y,
        Axis::Z => DVec3::Z,
    }
}

/// An outline made fit to use: its points in order with repeats dropped, counter-clockwise.
/// None if it has a point that isn't a number, fewer than three points, or no area.
pub fn clean_outline(outline: &[DVec2]) -> Option<Vec<DVec2>> {
    if outline.iter().any(|p| !p.is_finite()) {
        return None;
    }
    let mut pts: Vec<DVec2> = Vec::with_capacity(outline.len());
    for &p in outline {
        if pts.last().is_none_or(|q| q.distance(p) > EPS) {
            pts.push(p);
        }
    }
    while pts.len() > 1 && pts[0].distance(pts[pts.len() - 1]) <= EPS {
        pts.pop();
    }
    if pts.len() < 3 {
        return None;
    }
    let area = signed_area(&pts);
    if area.abs() <= EPS {
        return None;
    }
    if area < 0.0 {
        pts.reverse();
    }
    Some(pts)
}

/// A polygon's area, positive when it runs counter-clockwise.
pub fn signed_area(pts: &[DVec2]) -> f64 {
    let n = pts.len();
    (0..n)
        .map(|i| pts[i].perp_dot(pts[(i + 1) % n]))
        .sum::<f64>()
        / 2.0
}

/// The corners of a cleaned outline where it turns by more than [`SHARP_DEG`], by index.
pub fn sharp_corners(pts: &[DVec2]) -> Vec<usize> {
    let n = pts.len();
    let limit = SHARP_DEG.to_radians();
    (0..n)
        .filter(|&i| {
            let a = pts[i] - pts[(i + n - 1) % n];
            let b = pts[(i + 1) % n] - pts[i];
            a.perp_dot(b).atan2(a.dot(b)).abs() > limit
        })
        .collect()
}

/// A counter-clockwise polygon (may be concave) as triangles of its points' indices, by ear
/// clipping. A point in a straight line with its neighbours is a corner of the triangles
/// beside it like any other, so the triangles' sides along the outline are the outline's own.
pub fn triangulate(pts: &[DVec2]) -> Vec<[usize; 3]> {
    let mut left: Vec<usize> = (0..pts.len()).collect();
    let mut out = Vec::with_capacity(pts.len().saturating_sub(2));
    let cross = |a: usize, b: usize, c: usize| (pts[b] - pts[a]).perp_dot(pts[c] - pts[b]);
    let flat = |a: usize, b: usize, c: usize| {
        let scale = (pts[b] - pts[a]).length() * (pts[c] - pts[b]).length();
        cross(a, b, c).abs() <= 1e-12 * scale.max(1.0)
    };
    while left.len() > 3 {
        let n = left.len();
        let mut ear = None;
        let mut straight = None;
        let mut widest = (0usize, f64::NEG_INFINITY);
        for i in 0..n {
            let (a, b, c) = (left[(i + n - 1) % n], left[i], left[(i + 1) % n]);
            if flat(a, b, c) {
                // Straight through (or doubling back): nothing to cut off here.
                if straight.is_none() && (pts[b] - pts[a]).dot(pts[c] - pts[b]) > 0.0 {
                    straight = Some(i);
                }
                continue;
            }
            let turn = cross(a, b, c);
            if turn > widest.1 {
                widest = (i, turn);
            }
            if turn < 0.0 {
                continue;
            }
            let blocked = left.iter().any(|&p| {
                p != a
                    && p != b
                    && p != c
                    && [a, b, c].iter().all(|&q| pts[q].distance(pts[p]) > EPS)
                    && inside(pts[a], pts[b], pts[c], pts[p])
            });
            if !blocked {
                ear = Some(i);
                break;
            }
        }
        // A proper outline always has an ear. One that touches or crosses itself may not:
        // drop a point on a straight run if there is one, or cut the most convex corner anyway.
        let (i, solid) = match (ear, straight) {
            (Some(i), _) => (i, true),
            (None, Some(i)) => (i, false),
            (None, None) => (widest.0, true),
        };
        if solid {
            out.push([left[(i + n - 1) % n], left[i], left[(i + 1) % n]]);
        }
        left.remove(i);
    }
    if left.len() == 3 && !flat(left[0], left[1], left[2]) {
        out.push([left[0], left[1], left[2]]);
    }
    out
}

/// Whether `p` is in or on the counter-clockwise triangle `a b c`.
fn inside(a: DVec2, b: DVec2, c: DVec2, p: DVec2) -> bool {
    let tol = -1e-12;
    (b - a).perp_dot(p - a) >= tol
        && (c - b).perp_dot(p - b) >= tol
        && (a - c).perp_dot(p - c) >= tol
}

fn f32s(v: DVec3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

/// Add a triangle facing `face` (turned round if it doesn't), each corner with its own normal.
fn tri(mesh: &mut Mesh, mut p: [DVec3; 3], mut n: [DVec3; 3], face: DVec3) {
    if (p[1] - p[0]).cross(p[2] - p[0]).dot(face) < 0.0 {
        p.swap(1, 2);
        n.swap(1, 2);
    }
    let base = mesh.positions.len() as u32;
    for k in 0..3 {
        mesh.positions.push(f32s(p[k]));
        mesh.normals.push(f32s(n[k]));
    }
    mesh.indices.extend([base, base + 1, base + 2]);
}

/// Add a flat four-sided face with normal `n`.
fn quad(mesh: &mut Mesh, p: [DVec3; 4], n: DVec3) {
    tri(mesh, [p[0], p[1], p[2]], [n; 3], n);
    tri(mesh, [p[0], p[2], p[3]], [n; 3], n);
}

/// A cylinder's rim as points round its axis, in the shape's two coordinates.
pub fn circle(center: DVec2, radius: f64, sides: usize) -> Vec<DVec2> {
    (0..sides)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / sides as f64;
            center + radius * DVec2::new(t.cos(), t.sin())
        })
        .collect()
}

/// A prism on a cleaned outline: caps and sides. `round` gives the sides normals pointing
/// away from that centre. Otherwise each side is flat, but where the outline turns by no more
/// than [`SHARP_DEG`] the two sides share a normal there, so a curve drawn as short runs
/// shades as a curve (and has no edge drawn on it: see [`edges_of`]).
fn prism(mesh: &mut Mesh, axis: Axis, pts: &[DVec2], from: f64, to: f64, round: Option<DVec2>) {
    let (lo, hi) = (from.min(to), from.max(to));
    let along = axis_dir(axis);
    for [a, b, c] in triangulate(pts) {
        for (w, n) in [(lo, -along), (hi, along)] {
            let p = [a, b, c].map(|i| point_on(axis, pts[i], w));
            tri(mesh, p, [n; 3], n);
        }
    }
    let n = pts.len();
    // The way out of the side from point `i` to the next.
    let out_of = |i: usize| {
        let d = pts[(i + 1) % n] - pts[i];
        DVec2::new(d.y, -d.x).try_normalize()
    };
    let sharp = match round {
        Some(_) => Vec::new(),
        None => sharp_corners(pts),
    };
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let Some(out) = out_of(i) else {
            continue;
        };
        let face = point_on(axis, out, 0.0);
        // The normal at outline point `at`, which this side shares with the side `other`.
        let normal = |at: usize, other: usize| {
            let n2 = match round {
                Some(c) => (pts[at] - c).normalize_or(out),
                None if sharp.contains(&at) => out,
                None => out_of(other).map_or(out, |o| (out + o).normalize_or(out)),
            };
            point_on(axis, n2, 0.0)
        };
        let (na, nb) = (normal(i, (i + n - 1) % n), normal((i + 1) % n, (i + 1) % n));
        let (a0, b0) = (point_on(axis, a, lo), point_on(axis, b, lo));
        let (a1, b1) = (point_on(axis, a, hi), point_on(axis, b, hi));
        tri(mesh, [a0, b0, b1], [na, nb, nb], face);
        tri(mesh, [a0, b1, a1], [na, nb, na], face);
    }
}

/// A solid's triangles. Nothing for a solid with no volume or a size that isn't a number.
pub fn mesh_of(solid: &Solid) -> Mesh {
    let mut mesh = Mesh::default();
    match &solid.shape {
        Shape::Box { min, max } => {
            if !min.is_finite() || !max.is_finite() {
                return mesh;
            }
            let (lo, hi) = (min.min(*max), min.max(*max));
            if (hi - lo).min_element() <= EPS {
                return mesh;
            }
            let c = |x: bool, y: bool, z: bool| {
                DVec3::new(
                    if x { hi.x } else { lo.x },
                    if y { hi.y } else { lo.y },
                    if z { hi.z } else { lo.z },
                )
            };
            for s in [false, true] {
                let sign = if s { 1.0 } else { -1.0 };
                quad(
                    &mut mesh,
                    [
                        c(s, false, false),
                        c(s, true, false),
                        c(s, true, true),
                        c(s, false, true),
                    ],
                    DVec3::X * sign,
                );
                quad(
                    &mut mesh,
                    [
                        c(false, s, false),
                        c(true, s, false),
                        c(true, s, true),
                        c(false, s, true),
                    ],
                    DVec3::Y * sign,
                );
                quad(
                    &mut mesh,
                    [
                        c(false, false, s),
                        c(true, false, s),
                        c(true, true, s),
                        c(false, true, s),
                    ],
                    DVec3::Z * sign,
                );
            }
        }
        Shape::Cylinder {
            axis,
            center,
            radius,
            from,
            to,
        } => {
            if !cylinder_ok(*center, *radius, *from, *to) {
                return mesh;
            }
            let pts = circle(*center, radius.abs(), CYLINDER_SIDES);
            prism(&mut mesh, *axis, &pts, *from, *to, Some(*center));
        }
        Shape::Extrude {
            axis,
            outline,
            from,
            to,
        } => {
            if !from.is_finite() || !to.is_finite() || (to - from).abs() <= EPS {
                return mesh;
            }
            if let Some(pts) = clean_outline(outline) {
                prism(&mut mesh, *axis, &pts, *from, *to, None);
            }
        }
    }
    mesh
}

/// Whether a cylinder's sizes are numbers and it has some volume.
pub fn cylinder_ok(center: DVec2, radius: f64, from: f64, to: f64) -> bool {
    center.is_finite()
        && radius.is_finite()
        && from.is_finite()
        && to.is_finite()
        && radius.abs() > EPS
        && (to - from).abs() > EPS
}

/// The sharp edges to draw over a solid in 3D: a box's twelve, a cylinder's two rims, an
/// extrusion's two ends and the corners of its outline that turn by more than [`SHARP_DEG`].
pub fn edges_of(solid: &Solid) -> Vec<[[f32; 3]; 2]> {
    let mut edges = Vec::new();
    let (axis, pts, from, to, corners) = match &solid.shape {
        Shape::Box { min, max } => {
            if !min.is_finite() || !max.is_finite() || (*max - *min).abs().min_element() <= EPS {
                return edges;
            }
            let (lo, hi) = (min.min(*max), min.max(*max));
            let pts = vec![
                DVec2::new(lo.x, lo.y),
                DVec2::new(hi.x, lo.y),
                DVec2::new(hi.x, hi.y),
                DVec2::new(lo.x, hi.y),
            ];
            (Axis::Z, pts, lo.z, hi.z, vec![0, 1, 2, 3])
        }
        Shape::Cylinder {
            axis,
            center,
            radius,
            from,
            to,
        } => {
            if !cylinder_ok(*center, *radius, *from, *to) {
                return edges;
            }
            (
                *axis,
                circle(*center, radius.abs(), CYLINDER_SIDES),
                *from,
                *to,
                Vec::new(),
            )
        }
        Shape::Extrude {
            axis,
            outline,
            from,
            to,
        } => {
            if !from.is_finite() || !to.is_finite() || (to - from).abs() <= EPS {
                return edges;
            }
            let Some(pts) = clean_outline(outline) else {
                return edges;
            };
            let corners = sharp_corners(&pts);
            (*axis, pts, *from, *to, corners)
        }
    };
    let n = pts.len();
    for w in [from, to] {
        for i in 0..n {
            edges.push([
                f32s(point_on(axis, pts[i], w)),
                f32s(point_on(axis, pts[(i + 1) % n], w)),
            ]);
        }
    }
    for i in corners {
        edges.push([
            f32s(point_on(axis, pts[i], from)),
            f32s(point_on(axis, pts[i], to)),
        ]);
    }
    edges
}

#[cfg(test)]
#[path = "mesh_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "mesh_review_tests.rs"]
pub(crate) mod tests_review;
