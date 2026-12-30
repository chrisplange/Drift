//! Outlines of solids seen along an axis of the world, for line drawings.

use glam::{DVec2, DVec3};

use crate::mesh::{
    circle, clean_outline, cylinder_ok, mesh_of, point_on, sharp_corners, signed_area,
};
use crate::{Axis, Look, Shape, Solid};

/// How many sides a cylinder seen end on is drawn with.
pub const CIRCLE_SIDES: usize = 48;

/// Lengths under this (inches) are nothing.
const EPS: f64 = 1e-6;

/// A solid's outline seen from a side, as a closed polygon (counter-clockwise) in
/// (across, up), with how far it is: `near` and `far` are its least and greatest depth.
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    pub ring: Vec<DVec2>,
    pub near: f64,
    pub far: f64,
    pub look: Look,
    pub part: &'static str,
    /// Edges inside the outline worth drawing: on an extrusion seen from the side, a line
    /// along it at each corner of its outline turning more than 30 degrees that is on the
    /// front of what is seen, and wherever the front steps back to something further away.
    pub inner: Vec<[DVec2; 2]>,
}

/// The outlines of `solids`, one each in their order (a solid with no volume has none).
///
/// `to_view` maps a point of the thing's frame to (across, up, depth) of the view. It is a
/// rigid motion taking each frame axis to a view axis or its opposite (views look square on).
/// For a view that isn't square on, each solid's outline is the hull of what is seen.
pub fn outlines(solids: &[Solid], to_view: &dyn Fn(DVec3) -> DVec3) -> Vec<Outline> {
    let origin = to_view(DVec3::ZERO);
    // Which view axis (0 across, 1 up, 2 depth) each frame axis goes to, if the view is square.
    let goes_to = |axis: DVec3| -> Option<usize> {
        let d = to_view(axis) - origin;
        (0..3).find(|&k| (d[k].abs() - 1.0).abs() < 1e-6 && (d.length() - 1.0).abs() < 1e-6)
    };
    let map = match (goes_to(DVec3::X), goes_to(DVec3::Y), goes_to(DVec3::Z)) {
        (Some(x), Some(y), Some(z)) if x != y && y != z && x != z => Some([x, y, z]),
        _ => None,
    };
    solids
        .iter()
        .filter_map(|solid| {
            let (ring, near, far, inner) = match map {
                Some(map) => square_on(solid, to_view, map)?,
                None => hull_of(solid, to_view)?,
            };
            (ring.len() >= 3 && near.is_finite() && far.is_finite()).then_some(Outline {
                ring,
                near,
                far,
                look: solid.look,
                part: solid.part,
                inner,
            })
        })
        .collect()
}

type Seen = (Vec<DVec2>, f64, f64, Vec<[DVec2; 2]>);

fn index(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    }
}

/// The rectangle round points of the view, and their nearest and farthest depths.
fn rect_of(points: impl Iterator<Item = DVec3>) -> Option<Seen> {
    let mut lo = DVec3::INFINITY;
    let mut hi = DVec3::NEG_INFINITY;
    for p in points {
        if !p.is_finite() {
            return None;
        }
        lo = lo.min(p);
        hi = hi.max(p);
    }
    if hi.x - lo.x <= EPS || hi.y - lo.y <= EPS {
        return None;
    }
    let ring = vec![
        DVec2::new(lo.x, lo.y),
        DVec2::new(hi.x, lo.y),
        DVec2::new(hi.x, hi.y),
        DVec2::new(lo.x, hi.y),
    ];
    Some((ring, lo.z, hi.z, Vec::new()))
}

/// A ring of the view from points of it, counter-clockwise, with their depths' range.
fn ring_of(points: Vec<DVec3>) -> Option<Seen> {
    if points.iter().any(|p| !p.is_finite()) {
        return None;
    }
    let mut ring: Vec<DVec2> = points.iter().map(|p| p.truncate()).collect();
    if signed_area(&ring) < 0.0 {
        ring.reverse();
    }
    let near = points.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let far = points.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
    Some((ring, near, far, Vec::new()))
}

fn square_on(solid: &Solid, to_view: &dyn Fn(DVec3) -> DVec3, map: [usize; 3]) -> Option<Seen> {
    match &solid.shape {
        Shape::Box { min, max } => {
            if (*max - *min).abs().min_element() <= EPS {
                return None;
            }
            rect_of([*min, *max].into_iter().map(to_view))
        }
        Shape::Cylinder {
            axis,
            center,
            radius,
            from,
            to,
        } => {
            if !cylinder_ok(*center, *radius, *from, *to) {
                return None;
            }
            let r = radius.abs();
            if map[index(*axis)] == 2 {
                let pts = circle(*center, r, CIRCLE_SIDES);
                let mut seen = ring_of(
                    pts.iter()
                        .map(|&p| to_view(point_on(*axis, p, *from)))
                        .collect(),
                )?;
                let end = to_view(point_on(*axis, *center, *to)).z;
                seen.1 = seen.1.min(end);
                seen.2 = seen.2.max(end);
                Some(seen)
            } else {
                let (lo, hi) = (*center - DVec2::splat(r), *center + DVec2::splat(r));
                rect_of(
                    [point_on(*axis, lo, *from), point_on(*axis, hi, *to)]
                        .into_iter()
                        .map(to_view),
                )
            }
        }
        Shape::Extrude {
            axis,
            outline,
            from,
            to,
        } => {
            if !from.is_finite() || !to.is_finite() || (to - from).abs() <= EPS {
                return None;
            }
            let pts = clean_outline(outline)?;
            let k = map[index(*axis)];
            if k == 2 {
                let mut seen = ring_of(
                    pts.iter()
                        .map(|&p| to_view(point_on(*axis, p, *from)))
                        .collect(),
                )?;
                let end = to_view(point_on(*axis, pts[0], *to)).z;
                seen.1 = seen.1.min(end);
                seen.2 = seen.2.max(end);
                return Some(seen);
            }
            // From the side: `k` is the view axis the extrusion runs along, `j` the other.
            let j = 1 - k;
            let a: Vec<DVec3> = pts
                .iter()
                .map(|&p| to_view(point_on(*axis, p, *from)))
                .collect();
            let end = to_view(point_on(*axis, pts[0], *to));
            let mut seen = rect_of(a.iter().copied().chain([end]))?;
            let (lo, hi) = (a[0][k].min(end[k]), a[0][k].max(end[k]));
            let (s_min, s_max) = (seen.0[0][j], seen.0[2][j]);
            // Each outline point as (where it is across the extrusion, how far away).
            let sd: Vec<DVec2> = a.iter().map(|p| DVec2::new(p[j], p.z)).collect();
            let mut at: Vec<f64> = Vec::new();
            let sharp = sharp_corners(&pts);
            for (i, p) in sd.iter().enumerate() {
                let (s, d) = (p.x, p.y);
                if s - s_min <= EPS || s_max - s <= EPS || at.iter().any(|t| (t - s).abs() <= EPS) {
                    continue; // on the rectangle itself, or drawn already
                }
                let (left, right) = front(&sd, s);
                // A corner on the front of what is seen from either side, or a place where
                // the front steps back (a rounded edge with something further away behind it).
                let corner = sharp.contains(&i) && d <= left.max(right) + EPS;
                let step = (left - right).abs() > EPS;
                if corner || step {
                    at.push(s);
                }
            }
            at.sort_by(f64::total_cmp);
            seen.3 = at
                .into_iter()
                .map(|s| {
                    let mut p = [DVec2::ZERO; 2];
                    p[0][j] = s;
                    p[1][j] = s;
                    p[0][k] = lo;
                    p[1][k] = hi;
                    p
                })
                .collect();
            Some(seen)
        }
    }
}

/// The nearest depth of the outline (points as (across, depth)) just to the left of `s` and
/// just to the right of it. Infinite where the outline doesn't reach.
fn front(sd: &[DVec2], s: f64) -> (f64, f64) {
    let n = sd.len();
    let (mut left, mut right) = (f64::INFINITY, f64::INFINITY);
    for i in 0..n {
        let (a, b) = (sd[i], sd[(i + 1) % n]);
        let (lo, hi) = (a.x.min(b.x), a.x.max(b.x));
        if hi - lo <= EPS || s < lo - EPS || s > hi + EPS {
            continue; // running straight away from us, or not here
        }
        let depth = a.y + (b.y - a.y) * ((s - a.x) / (b.x - a.x)).clamp(0.0, 1.0);
        if s > lo + EPS {
            left = left.min(depth);
        }
        if s < hi - EPS {
            right = right.min(depth);
        }
    }
    (left, right)
}

/// The hull of a solid's corners as seen, for a view that isn't square on.
fn hull_of(solid: &Solid, to_view: &dyn Fn(DVec3) -> DVec3) -> Option<Seen> {
    let mesh = mesh_of(solid);
    let mut pts: Vec<DVec3> = mesh
        .positions
        .iter()
        .map(|p| to_view(DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)))
        .collect();
    if pts.len() < 3 || pts.iter().any(|p| !p.is_finite()) {
        return None;
    }
    let near = pts.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let far = pts.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut hull: Vec<DVec2> = Vec::new();
    for pass in 0..2 {
        let start = hull.len();
        let n = pts.len();
        for i in 0..n {
            let p = if pass == 0 { pts[i] } else { pts[n - 1 - i] }.truncate();
            while hull.len() >= start + 2 {
                let (a, b) = (hull[hull.len() - 2], hull[hull.len() - 1]);
                if (b - a).perp_dot(p - b) > EPS * EPS {
                    break;
                }
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    (hull.len() >= 3 && signed_area(&hull) > EPS).then_some((hull, near, far, Vec::new()))
}

#[cfg(test)]
#[path = "project_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "project_review_tests.rs"]
mod tests_review;
