//! The outline of rounded shapes. A convex one's is the hull of its corners on the view, so all
//! of that has to be drawn, whichever way a file's rounding of its numbers tips its facets.

use std::f64::consts::FRAC_PI_2;

use drift_core::{DVec2, DVec3, Shape};

use super::lines::Ink;
use super::mesh::Mesh;
use super::{Side, project};

/// A box 80 × 60 × 20 with its upright edges, and its bottom ones if `under`, rounded to `r` in
/// `n` facets, its corners in steps of `step` (as a file has them), or as they are if it is 0.
fn rounded(r: f64, n: usize, under: bool, step: f64) -> Mesh {
    let quarter = |k: usize| FRAC_PI_2 * k as f64 / n as f64;
    let ring = |z: f64, out: f64| {
        let corners = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
        corners
            .into_iter()
            .enumerate()
            .flat_map(move |(q, (x, y))| {
                (0..=n).map(move |k| {
                    let (sin, cos) = (FRAC_PI_2 * q as f64 + quarter(k)).sin_cos();
                    let (x, y) = (x * (40.0 - r) + out * cos, y * (30.0 - r) + out * sin);
                    DVec3::new(x + 0.1234567, y + 0.3333333, z + 0.7171717)
                })
            })
    };
    let mut vertices = Vec::new();
    if under {
        for k in 0..n {
            vertices.extend(ring(r - r * quarter(k).cos(), r * quarter(k).sin()));
        }
        vertices.extend(ring(r, r));
    } else {
        vertices.extend(ring(0.0, r));
    }
    vertices.extend(ring(20.0, r));
    if step > 0.0 {
        for v in &mut vertices {
            *v = (*v / step).round() * step;
        }
    }
    let round = 4 * (n as u32 + 1);
    let top = vertices.len() as u32 - round;
    let mut triangles = Vec::new();
    for low in (0..top).step_by(round as usize) {
        for i in 0..round {
            let (a, b) = (low + i, low + (i + 1) % round);
            triangles.extend([[a, b, b + round], [a, b + round, a + round]]);
        }
    }
    for i in 1..round - 1 {
        triangles.extend([[0, i + 1, i], [top, top + i, top + i + 1]]);
    }
    let mesh = Mesh {
        vertices,
        triangles,
    };
    mesh.welded()
}

/// The corners of the smallest convex outline round `points`, in order round it.
fn hull(mut points: Vec<DVec2>) -> Vec<DVec2> {
    // (Those one above another to within rounding are taken in order of height.)
    for p in &mut points {
        *p = (*p * 1e6).round() / 1e6;
    }
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |points: &[DVec2]| {
        let mut out: Vec<DVec2> = Vec::new();
        for p in points {
            while let [.., a, b] = out[..]
                && (b - a).perp_dot(*p - b) <= 1e-9
            {
                out.pop();
            }
            out.push(*p);
        }
        out.pop();
        out
    };
    let mut out = half(&points);
    points.reverse();
    out.extend(half(&points));
    out
}

#[test]
fn a_rounded_box_has_its_whole_outline_however_its_file_rounds() {
    for (n, r) in [2, 3, 4, 5, 9]
        .into_iter()
        .flat_map(|n| [(n, 0.5), (n, 2.0), (n, 5.0)])
    {
        for (under, step) in [0.0, 1e-5, 1e-4, 1e-3]
            .into_iter()
            .flat_map(|s| [(false, s), (true, s)])
        {
            let mesh = rounded(r, n, under, step);
            for side in [Side::Isometric, Side::Front, Side::Top, Side::Right] {
                let camera = side.camera();
                let drawn = project::draw(&mesh, &camera, None, true);
                // (An arc's bulge is this far outside the facets it was cut into, at most.)
                let near = 0.02 + r * (1.0 - (FRAC_PI_2 / n as f64 / 2.0).cos());
                let lines: Vec<Vec<DVec2>> = drawn
                    .shapes
                    .iter()
                    .filter(|(_, ink)| *ink == Ink::Visible)
                    .map(|(s, _): &(Shape, Ink)| s.flatten(1e-3))
                    .collect();
                let on = |p: DVec2| {
                    lines.iter().flat_map(|l| l.windows(2)).any(|l| {
                        let along = l[1] - l[0];
                        let t = (p - l[0]).dot(along) / along.length_squared().max(1e-30);
                        l[0].lerp(l[1], t.clamp(0.0, 1.0)).distance(p) < near
                    })
                };
                let hull = hull(mesh.vertices.iter().map(|v| camera.flat(*v)).collect());
                for (i, a) in hull.iter().enumerate() {
                    let b = hull[(i + 1) % hull.len()];
                    for k in 0..20 {
                        let p = a.lerp(b, (f64::from(k) + 0.5) / 20.0);
                        assert!(
                            on(p),
                            "no line at {p}: {side:?}, {n} facets of {r}, in steps of {step}"
                        );
                    }
                }
            }
        }
    }
}

/// The far one of two rounded boxes in line is hidden, though its outline runs along the border
/// of facets of the near one.
#[test]
fn a_rounded_box_hides_what_is_behind_it() {
    for n in [3, 5] {
        let near = rounded(5.0, n, false, 1e-4);
        let away = Side::Isometric.camera().toward * -200.0;
        let (mut both, first) = (near.clone(), near.vertices.len() as u32);
        both.vertices
            .extend(near.vertices.iter().map(|v| *v + away));
        both.triangles
            .extend(near.triangles.iter().map(|t| t.map(|i| i + first)));
        let seen = |m: &Mesh| {
            let drawn = project::draw(m, &Side::Isometric.camera(), None, true).shapes;
            let seen = drawn.iter().filter(|(_, i)| *i == Ink::Visible);
            let points = seen.map(|(s, _)| s.flatten(1e-3));
            points
                .map(|p| p.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>())
                .sum::<f64>()
        };
        assert!((seen(&both) - seen(&near)).abs() < 0.01, "{n} facets");
    }
}
