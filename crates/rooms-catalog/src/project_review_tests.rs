//! Checks added in review: every square-on view against the solid's own mesh, and inner edges
//! against a slower way of working out what is seen.

use glam::{DVec2, DVec3};

use super::*;
use crate::mesh::tests_review::{Rng, skyline};
use crate::mesh::{axis_dir, mesh_of, point_on};
use crate::{Axis, Look, Shape, Solid};

const AXES: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

fn solid(shape: Shape) -> Solid {
    Solid {
        shape,
        look: Look::Solid,
        part: "test",
    }
}

/// Every square-on view there is: each order of the axes, each way round, mirrored or not.
fn all_views() -> Vec<impl Fn(DVec3) -> DVec3> {
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let mut out = Vec::new();
    for order in orders {
        for signs in 0..8 {
            let sign = move |k: usize| if signs >> k & 1 == 1 { -1.0 } else { 1.0 };
            out.push(move |p: DVec3| {
                DVec3::new(
                    sign(0) * p[order[0]] + 31.0,
                    sign(1) * p[order[1]] - 4.5,
                    sign(2) * p[order[2]] + 120.0,
                )
            });
        }
    }
    out
}

fn bounds3(points: impl Iterator<Item = DVec3>) -> (DVec3, DVec3) {
    points.fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(lo, hi), p| {
        (lo.min(p), hi.max(p))
    })
}

fn area(ring: &[DVec2]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| ring[i].perp_dot(ring[(i + 1) % n]))
        .sum::<f64>()
        / 2.0
}

fn samples() -> Vec<Solid> {
    let mut rng = Rng(5);
    let mut out = vec![
        solid(Shape::Box {
            min: DVec3::new(3.0, -1.0, 2.0),
            max: DVec3::new(-2.0, 5.0, 0.5),
        }),
        solid(Shape::Box {
            min: DVec3::new(-18.0, 0.0, 0.0),
            max: DVec3::new(18.0, 24.0, 34.5),
        }),
    ];
    for axis in AXES {
        out.push(solid(Shape::Cylinder {
            axis,
            center: DVec2::new(1.0, -2.0),
            radius: 3.0,
            from: 5.0,
            to: 1.0,
        }));
        out.push(solid(Shape::Cylinder {
            axis,
            center: DVec2::new(-7.0, 40.0),
            radius: -0.75,
            from: -21.0,
            to: 21.0,
        }));
        for n in [2, 5, 9] {
            let mut s = skyline(&mut rng, n);
            out.push(solid(Shape::Extrude {
                axis,
                outline: s.clone(),
                from: 6.0,
                to: -2.0,
            }));
            s.reverse();
            out.push(solid(Shape::Extrude {
                axis,
                outline: s,
                from: 0.0,
                to: 3.0,
            }));
        }
    }
    out
}

#[test]
fn every_view_bounds_what_the_mesh_shows() {
    let views = all_views();
    assert_eq!(views.len(), 48);
    for s in samples() {
        let mesh = mesh_of(&s);
        for (vi, v) in views.iter().enumerate() {
            let out = outlines(std::slice::from_ref(&s), v);
            assert_eq!(out.len(), 1);
            let o = &out[0];
            let (lo, hi) = bounds3(
                mesh.positions
                    .iter()
                    .map(|p| v(DVec3::from(p.map(|c| c as f64)))),
            );
            let (rlo, rhi) = o
                .ring
                .iter()
                .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), p| {
                    (a.min(*p), b.max(*p))
                });
            let ok = |a: f64, b: f64| (a - b).abs() < 1e-4;
            assert!(
                ok(rlo.x, lo.x) && ok(rlo.y, lo.y) && ok(rhi.x, hi.x) && ok(rhi.y, hi.y),
                "view {vi} of {s:?}: ring {rlo}..{rhi}, mesh {lo}..{hi}"
            );
            assert!(
                ok(o.near, lo.z) && ok(o.far, hi.z),
                "view {vi} of {s:?}: depth {}..{}, mesh {}..{}",
                o.near,
                o.far,
                lo.z,
                hi.z
            );
            assert!(o.near < o.far);
            assert!(area(&o.ring) > 0.0, "view {vi}: ring runs clockwise");
            for [a, b] in &o.inner {
                for p in [a, b] {
                    assert!(
                        p.x >= rlo.x - 1e-9
                            && p.x <= rhi.x + 1e-9
                            && p.y >= rlo.y - 1e-9
                            && p.y <= rhi.y + 1e-9
                    );
                }
                // It runs the whole way across or up, square to the view's axes.
                let whole_up = a.x == b.x && ok((a.y - b.y).abs(), rhi.y - rlo.y);
                let whole_across = a.y == b.y && ok((a.x - b.x).abs(), rhi.x - rlo.x);
                assert!(whole_up || whole_across, "view {vi}: inner {a} {b}");
            }
            if !matches!(s.shape, Shape::Extrude { .. }) {
                assert!(o.inner.is_empty());
            }
        }
    }
}

/// The nearest depth of the outline (points as (across, depth)) just left and just right of `s`.
fn front_at(sd: &[DVec2], s: f64) -> [f64; 2] {
    [s - 1e-6, s + 1e-6].map(|x| {
        let n = sd.len();
        let mut best = f64::INFINITY;
        for i in 0..n {
            let (a, b) = (sd[i], sd[(i + 1) % n]);
            if (a.x < x) != (b.x < x) {
                best = best.min(a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x));
            }
        }
        best
    })
}

fn turn_deg(pts: &[DVec2], i: usize) -> f64 {
    let n = pts.len();
    let a = pts[i] - pts[(i + n - 1) % n];
    let b = pts[(i + 1) % n] - pts[i];
    a.perp_dot(b).atan2(a.dot(b)).to_degrees().abs()
}

/// Where lines belong on an extrusion seen from the side, worked out the slow way: at a
/// sharp corner that is on the front of what is seen, and wherever the front steps back.
fn expected_lines(sd: &[DVec2]) -> Vec<f64> {
    let lo = sd.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let hi = sd.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
    let mut at: Vec<f64> = Vec::new();
    for i in 0..sd.len() {
        let (s, d) = (sd[i].x, sd[i].y);
        if s - lo < 1e-6 || hi - s < 1e-6 {
            continue;
        }
        let [l, r] = front_at(sd, s);
        let seen = turn_deg(sd, i) > 30.0 && ((l - d).abs() < 1e-3 || (r - d).abs() < 1e-3);
        let step = (l - r).abs() > 1e-3;
        if (seen || step) && !at.iter().any(|t| (t - s).abs() < 1e-6) {
            at.push(s);
        }
    }
    at.sort_by(f64::total_cmp);
    at
}

#[test]
fn inner_edges_are_where_the_front_of_an_extrusion_turns_or_steps() {
    let mut rng = Rng(99);
    let views = all_views();
    let mut lines = 0;
    let mut hidden = 0;
    for round in 0..60 {
        let axis = AXES[round % 3];
        let raw = skyline(&mut rng, 3 + (round as i64) % 8);
        let pts = crate::mesh::clean_outline(&raw).unwrap();
        let s = solid(Shape::Extrude {
            axis,
            outline: raw.clone(),
            from: 1.0,
            to: 8.0,
        });
        for (vi, v) in views.iter().enumerate() {
            let run = v(axis_dir(axis)) - v(DVec3::ZERO);
            let o = &outlines(std::slice::from_ref(&s), v)[0];
            if run.z.abs() > 0.5 {
                assert!(o.inner.is_empty(), "end on, nothing inside");
                continue;
            }
            let k = if run.x.abs() > 0.5 { 0 } else { 1 };
            let j = 1 - k;
            let sd: Vec<DVec2> = pts
                .iter()
                .map(|&p| {
                    let q = v(point_on(axis, p, 1.0));
                    DVec2::new(q[j], q.z)
                })
                .collect();
            let want = expected_lines(&sd);
            let got: Vec<f64> = o.inner.iter().map(|e| e[0][j]).collect();
            assert_eq!(
                got.len(),
                want.len(),
                "view {vi} of {raw:?}: {got:?} not {want:?}"
            );
            for (g, w) in got.iter().zip(&want) {
                assert!(
                    (g - w).abs() < 1e-6,
                    "view {vi} of {raw:?}: {got:?} not {want:?}"
                );
            }
            for e in &o.inner {
                assert_eq!(e[0][j], e[1][j]);
            }
            lines += got.len();
            hidden += sd.len() - got.len();
        }
    }
    assert!(
        lines > 500 && hidden > 500,
        "{lines} lines, {hidden} corners without one"
    );
}

/// A seat with a rounded front edge and a back behind it, as a side profile in (y, z):
/// `y` out from the wall, `z` up. The front edge turns in 15 degree steps.
fn rounded_seat() -> Vec<DVec2> {
    let mut pts = vec![DVec2::new(0.0, 0.0), DVec2::new(18.0, 0.0)];
    // From straight up the front, round to flat along the top, radius 2 about (18, 16).
    for step in 0..=6 {
        let t = (step as f64 * 15.0).to_radians();
        pts.push(DVec2::new(18.0 + 2.0 * t.cos(), 16.0 + 2.0 * t.sin()));
    }
    pts.extend([
        DVec2::new(4.0, 18.0),
        DVec2::new(4.0, 36.0),
        DVec2::new(0.0, 36.0),
    ]);
    pts
}

#[test]
fn a_rounded_edge_in_front_of_something_further_back_still_shows_its_line() {
    let s = solid(Shape::Extrude {
        axis: Axis::X,
        outline: rounded_seat(),
        from: -30.0,
        to: 30.0,
    });
    // Facing the wall: across is x, up is z, y comes toward us.
    let front = |p: DVec3| DVec3::new(p.x, p.z, -p.y);
    let o = &outlines(std::slice::from_ref(&s), &front)[0];
    let ys: Vec<f64> = o.inner.iter().map(|e| e[0].y).collect();
    // The top of the seat (18), where the back rises behind it; the round below has no lines
    // but the one where it leaves the flat front (a 15 degree turn is not a corner).
    assert_eq!(ys, vec![18.0], "{:?}", o.inner);
    assert_eq!((o.inner[0][0].x, o.inner[0][1].x), (-30.0, 30.0));
    // From above: the front of the back (y = 4), where the seat starts below it.
    let above = |p: DVec3| DVec3::new(p.x, p.y, -p.z);
    let o = &outlines(std::slice::from_ref(&s), &above)[0];
    let ys: Vec<f64> = o.inner.iter().map(|e| e[0].y).collect();
    assert_eq!(ys, vec![4.0], "{:?}", o.inner);
}

#[test]
fn an_elevation_of_a_thing_on_each_wall_reads_the_right_way_round() {
    // A thing 10 wide with a knob at its right end (x = +4..5), 3 out from the wall, on a
    // wall facing south (the room is south of it), so its x runs east. The elevation looking
    // north has right = east: the knob is on the right, nearer than the wall.
    let knob = solid(Shape::Box {
        min: DVec3::new(4.0, 0.0, 30.0),
        max: DVec3::new(5.0, 3.0, 32.0),
    });
    // Frame to plan: origin at (50, 200) on the wall face, x east, y south (out of the wall).
    let plan = |p: DVec3| DVec3::new(50.0 + p.x, 200.0 - p.y, p.z);
    let look = DVec2::new(0.0, 1.0);
    let right = DVec2::new(look.y, -look.x);
    let origin = DVec2::new(40.0, 80.0);
    let view = |p: DVec3| {
        let q = plan(p);
        let d = DVec2::new(q.x, q.y) - origin;
        DVec3::new(d.dot(right), q.z, d.dot(look))
    };
    let o = &outlines(std::slice::from_ref(&knob), &view)[0];
    assert_eq!(
        o.ring,
        vec![
            DVec2::new(14.0, 30.0),
            DVec2::new(15.0, 30.0),
            DVec2::new(15.0, 32.0),
            DVec2::new(14.0, 32.0)
        ]
    );
    // The wall face is 120 from the viewer's line; the knob stands 3 nearer.
    assert_eq!((o.near, o.far), (117.0, 120.0));
}

#[test]
fn a_skew_view_gives_the_hull_of_what_is_seen() {
    let s = solid(Shape::Box {
        min: DVec3::new(0.0, 0.0, 0.0),
        max: DVec3::new(10.0, 4.0, 6.0),
    });
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let view = |p: DVec3| DVec3::new(cos * p.x - sin * p.y, p.z, sin * p.x + cos * p.y);
    let o = &outlines(std::slice::from_ref(&s), &view)[0];
    assert_eq!(o.ring.len(), 4, "{:?}", o.ring);
    assert!(area(&o.ring) > 0.0);
    let width = 10.0 * cos + 4.0 * sin;
    assert!((area(&o.ring) - width * 6.0).abs() < 1e-4);
    assert!((o.near - 0.0).abs() < 1e-5 && (o.far - (10.0 * sin + 4.0 * cos)).abs() < 1e-5);
    assert!(o.inner.is_empty());
}

#[test]
fn every_catalog_solid_is_closed_and_seen_whole_from_every_side() {
    let views = all_views();
    let mut count = 0;
    for e in crate::entries::entries() {
        let sizes = |name: &str| {
            e.sizes
                .iter()
                .find(|s| s.name == name)
                .map_or(0.0, |s| s.default)
        };
        for s in (e.solids)(&sizes) {
            let mesh = mesh_of(&s);
            assert!(
                mesh.volume() > 0.0,
                "{} {}: no volume in {:?}",
                e.key,
                s.part,
                s.shape
            );
            crate::mesh::tests_review::assert_closed(&mesh, &format!("{} {}", e.key, s.part));
            if let Shape::Extrude { outline, .. } = &s.shape {
                // The cap covers the outline exactly: nothing lost to a pinched or crossed one.
                let pts = crate::mesh::clean_outline(outline).unwrap();
                let covered: f64 = crate::mesh::triangulate(&pts)
                    .iter()
                    .map(|&[a, b, c]| {
                        let t = (pts[b] - pts[a]).perp_dot(pts[c] - pts[a]) / 2.0;
                        assert!(t > 0.0, "{} {}: a cap triangle turned over", e.key, s.part);
                        t
                    })
                    .sum();
                assert!(
                    (covered - area(&pts)).abs() < 1e-9 * covered.max(1.0),
                    "{} {}: cap {covered} of {}",
                    e.key,
                    s.part,
                    area(&pts)
                );
            }
            for v in &views {
                let out = outlines(std::slice::from_ref(&s), v);
                assert_eq!(out.len(), 1, "{} {}", e.key, s.part);
                let (lo, hi) = bounds3(
                    mesh.positions
                        .iter()
                        .map(|p| v(DVec3::from(p.map(|c| c as f64)))),
                );
                let (rlo, rhi) = out[0]
                    .ring
                    .iter()
                    .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), p| {
                        (a.min(*p), b.max(*p))
                    });
                // A cylinder end on is drawn with more sides than its mesh has, so its
                // bounds can be a hair wider.
                let tol = 0.01 * (hi - lo).max_element().max(1.0);
                assert!(
                    (rlo - lo.truncate()).abs().max_element() < tol
                        && (rhi - hi.truncate()).abs().max_element() < tol
                        && (out[0].near - lo.z).abs() < tol
                        && (out[0].far - hi.z).abs() < tol,
                    "{} {}: ring {rlo}..{rhi} depth {}..{}, mesh {lo}..{hi}",
                    e.key,
                    s.part,
                    out[0].near,
                    out[0].far
                );
                assert_eq!((out[0].part, out[0].look), (s.part, s.look));
            }
            count += 1;
        }
    }
    assert!(count > 0 || crate::entries::entries().is_empty());
}
