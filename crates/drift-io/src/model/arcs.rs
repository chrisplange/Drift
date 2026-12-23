//! Finding the circles a mesh's edges were cut from: a modeller writes a hole's rim as short
//! straight edges, and a drawing needs the hole.

use drift_core::DVec3;

/// The widest angle one straight edge of a circle may span, 31°: a hexagon or an octagon is a
/// shape of its own; twelve sides and up are taken for a circle. The same as the angle faces
/// meet at in an edge ([`CREASE`](super::project::CREASE)), so a prism is one or the other in
/// every view.
pub(super) const WIDEST: f64 = 31.0 * std::f64::consts::PI / 180.0;
/// The fewest edges in a row taken for an arc.
const FEWEST: usize = 4;

/// A circle in space: any point of it is `center + u·cos t + v·sin t`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Circle {
    pub center: DVec3,
    pub u: DVec3,
    pub v: DVec3,
}

/// Edges `first..first + edges` of a chain, which lie on `circle`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Run {
    pub first: usize,
    pub edges: usize,
    pub circle: Circle,
}

fn through(a: DVec3, b: DVec3, c: DVec3) -> Option<Circle> {
    let (ab, ac) = (b - a, c - a);
    let n = ab.cross(ac);
    let nn = n.length_squared();
    if nn <= 1e-18 * ab.length_squared() * ac.length_squared() || nn == 0.0 {
        return None;
    }
    let to = (n.cross(ab) * ac.length_squared() + ac.cross(n) * ab.length_squared()) / (2.0 * nn);
    let center = a + to;
    let u = a - center;
    let v = (n / nn.sqrt()).cross(u);
    Some(Circle { center, u, v })
}

/// The circle all of `points` are on, one after another round it, in short steps.
fn fits(points: &[DVec3], size: f64) -> Option<Circle> {
    let last = points.len().checked_sub(1)?;
    let ends_meet = points[0] == points[last];
    // Three points far apart: the ends and the middle, or thirds of a whole circle.
    let (b, c) = if ends_meet {
        (last / 3, last * 2 / 3)
    } else {
        (last / 2, last)
    };
    let circle = through(points[0], points[b], points[c])?;
    let r = circle.u.length();
    let tol = (size * 1e-5).min(r * 2e-3).max(size * 2e-7);
    let normal = circle.u.cross(circle.v).normalize_or_zero();
    let mut turned = 0.0;
    for (i, p) in points.iter().enumerate() {
        let d = *p - circle.center;
        if d.dot(normal).abs() > tol || (d.length() - r).abs() > tol {
            return None;
        }
        if i > 0 {
            let before = points[i - 1] - circle.center;
            let step = before.cross(d).dot(normal).atan2(before.dot(d));
            if step <= 0.0 || step > WIDEST {
                return None;
            }
            turned += step;
        }
    }
    (turned <= std::f64::consts::TAU + 1e-6 && even(points)).then_some(circle)
}

/// Whether no edge is far longer than most: a modeller steps round a circle evenly (or finer),
/// while a straight side with the first few steps of the fillets at its ends is, to any
/// tolerance, on some huge circle too.
fn even(points: &[DVec3]) -> bool {
    let mut lengths: Vec<f64> = points.windows(2).map(|w| w[0].distance(w[1])).collect();
    lengths.sort_by(f64::total_cmp);
    let (Some(longest), Some(middle)) = (lengths.last(), lengths.get(lengths.len() / 2)) else {
        return false;
    };
    *longest <= middle * 3.0
}

/// Turn a closed chain (its first point repeated at its end) to start at its sharpest corner, so
/// no straight side is split by where it happened to start.
pub(super) fn start_at_corner(points: &mut Vec<DVec3>) {
    let n = points.len().saturating_sub(1);
    let bend = |i: usize| {
        let (a, b, c) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
        (b - a).angle_between(c - b)
    };
    let start = (0..n).max_by(|a, b| bend(*a).total_cmp(&bend(*b)));
    turn(points, start.unwrap_or(0));
}

/// Turn a closed chain to start where an arc of it ends, so none is split by where it happened
/// to start (a fillet runs smoothly into its sides: no corner shows where it ends). How many
/// edges it was turned by.
pub(super) fn start_at_arc_end(points: &mut Vec<DVec3>, size: f64) -> usize {
    let start = runs(points, size).first().map_or(0, |r| r.first + r.edges);
    turn(points, start);
    start
}

fn turn(points: &mut Vec<DVec3>, start: usize) {
    if points.len() > 3 {
        points.pop();
        let n = points.len();
        points.rotate_left(start % n);
        points.push(points[0]);
    }
}

/// The arcs and circles in a chain of points, `size` the model's size.
pub(super) fn runs(points: &[DVec3], size: f64) -> Vec<Run> {
    let mut found = Vec::new();
    let mut first = 0;
    while first + FEWEST < points.len() {
        // As far as it goes, in strides that double while they fit and halve once one doesn't
        // (fitting at every point of a finely cut circle takes the square of them).
        let mut best = None;
        let (mut end, mut stride, mut growing) = (first + FEWEST, 1, true);
        loop {
            let fit = points
                .get(first..=end)
                .and_then(|points| fits(points, size));
            let good = match fit {
                Some(circle) => {
                    best = Some((end, circle));
                    stride = if growing { stride * 2 } else { stride / 2 };
                    end
                }
                None => {
                    let Some((good, _)) = best else {
                        break;
                    };
                    growing = false;
                    stride /= 2;
                    good
                }
            };
            if stride == 0 {
                break;
            }
            end = good + stride;
        }
        match best {
            Some((end, circle)) => {
                found.push(Run {
                    first,
                    edges: end - first,
                    circle,
                });
                first = end;
            }
            None => first += 1,
        }
    }
    found
}
