//! Checks added in review: closed meshes, random outlines, edges lying on the mesh.

use std::collections::HashMap;

use glam::{DVec2, DVec3};

use super::*;
use crate::{Axis, Look, Shape, Solid};

const AXES: [Axis; 3] = [Axis::X, Axis::Y, Axis::Z];

fn solid(shape: Shape) -> Solid {
    Solid {
        shape,
        look: Look::Solid,
        part: "test",
    }
}

/// Numbers that look random, the same every run.
pub(crate) struct Rng(pub u64);

impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    /// A whole number from `lo` to `hi` inclusive.
    pub(crate) fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    pub(crate) fn unit(&mut self) -> f64 {
        self.next() as f64 / (1u64 << 31) as f64
    }
}

/// An outline with whole-number corners: a top and a bottom that go up and down, never
/// crossing. Counter-clockwise, concave both ways, with points on straight runs.
pub(crate) fn skyline(rng: &mut Rng, n: i64) -> Vec<DVec2> {
    let mut pts = Vec::new();
    for x in 0..=n {
        pts.push(DVec2::new(x as f64, rng.int(0, 4) as f64));
    }
    for x in (0..=n).rev() {
        pts.push(DVec2::new(x as f64, rng.int(6, 10) as f64));
    }
    pts
}

/// A star-shaped outline round the origin with uneven arms.
fn star(rng: &mut Rng, n: usize) -> Vec<DVec2> {
    (0..n)
        .map(|i| {
            let t = std::f64::consts::TAU * (i as f64 + 0.6 * rng.unit()) / n as f64;
            let r = 1.0 + 9.0 * rng.unit();
            DVec2::new(3.0 + r * t.cos(), -2.0 + r * t.sin())
        })
        .collect()
}

type Key = [i64; 3];

fn key(p: [f32; 3]) -> Key {
    p.map(|c| (c as f64 * 4096.0).round() as i64)
}

/// Every triangle side is met by exactly one side of another triangle running the other way:
/// the mesh is closed, with no gaps where a point sits part-way along a neighbour's side.
pub(crate) fn assert_closed(m: &Mesh, what: &str) {
    let mut sides: HashMap<(Key, Key), i32> = HashMap::new();
    for t in m.indices.as_chunks::<3>().0 {
        for k in 0..3 {
            let a = key(m.positions[t[k] as usize]);
            let b = key(m.positions[t[(k + 1) % 3] as usize]);
            assert_ne!(a, b, "{what}: a triangle with two corners in one place");
            *sides.entry((a, b)).or_default() += 1;
        }
    }
    for (&(a, b), &count) in &sides {
        assert_eq!(count, 1, "{what}: side {a:?} to {b:?} used {count} times");
        assert_eq!(
            sides.get(&(b, a)).copied().unwrap_or(0),
            1,
            "{what}: side {a:?} to {b:?} has no neighbour"
        );
    }
}

fn extrude(axis: Axis, outline: Vec<DVec2>) -> Solid {
    solid(Shape::Extrude {
        axis,
        outline,
        from: -1.5,
        to: 4.0,
    })
}

#[test]
fn meshes_are_closed() {
    assert_closed(
        &mesh_of(&solid(Shape::Box {
            min: DVec3::new(3.0, -1.0, 2.0),
            max: DVec3::new(-2.0, 5.0, 0.5),
        })),
        "box",
    );
    // A square with points along its sides, and an L with one on its long side.
    let dotted: Vec<DVec2> = [
        (0.0, 0.0),
        (1.0, 0.0),
        (2.0, 0.0),
        (2.0, 1.0),
        (2.0, 2.0),
        (1.0, 2.0),
        (0.0, 2.0),
        (0.0, 1.0),
    ]
    .map(|(x, y)| DVec2::new(x, y))
    .to_vec();
    let ell: Vec<DVec2> = [
        (0.0, 0.0),
        (2.0, 0.0),
        (4.0, 0.0),
        (4.0, 1.0),
        (1.0, 1.0),
        (1.0, 3.0),
        (0.0, 3.0),
        (0.0, 1.0),
    ]
    .map(|(x, y)| DVec2::new(x, y))
    .to_vec();
    let mut rng = Rng(7);
    for axis in AXES {
        assert_closed(
            &mesh_of(&solid(Shape::Cylinder {
                axis,
                center: DVec2::new(1.0, -2.0),
                radius: 3.0,
                from: 5.0,
                to: 1.0,
            })),
            "cylinder",
        );
        assert_closed(&mesh_of(&extrude(axis, dotted.clone())), "dotted square");
        assert_closed(&mesh_of(&extrude(axis, ell.clone())), "dotted L");
        let mut turned = ell.clone();
        turned.reverse();
        assert_closed(&mesh_of(&extrude(axis, turned)), "clockwise L");
        for round in 0..40 {
            let s = skyline(&mut rng, 3 + round % 9);
            assert_closed(&mesh_of(&extrude(axis, s.clone())), &format!("{s:?}"));
        }
    }
}

fn in_polygon(pts: &[DVec2], p: DVec2) -> bool {
    let n = pts.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            inside = !inside;
        }
    }
    inside
}

#[test]
fn random_outlines_are_covered_exactly() {
    let mut rng = Rng(42);
    for round in 0..300 {
        let raw = if round % 2 == 0 {
            skyline(&mut rng, 2 + (round as i64 / 2) % 12)
        } else {
            star(&mut rng, 3 + round / 2 % 20)
        };
        let Some(pts) = clean_outline(&raw) else {
            continue;
        };
        let want = signed_area(&pts);
        let tris = triangulate(&pts);
        let mut sum = 0.0;
        for [a, b, c] in tris {
            let area = (pts[b] - pts[a]).perp_dot(pts[c] - pts[a]) / 2.0;
            assert!(area > 0.0, "round {round}: a triangle turned over: {pts:?}");
            let mid = (pts[a] + pts[b] + pts[c]) / 3.0;
            assert!(in_polygon(&pts, mid), "round {round}: outside: {pts:?}");
            sum += area;
        }
        assert!(
            (sum - want).abs() < 1e-9 * want.max(1.0),
            "round {round}: {sum} not {want}: {pts:?}"
        );
        // And as a solid along each axis, the volume is area times length.
        for axis in AXES {
            let m = mesh_of(&extrude(axis, raw.clone()));
            assert!(
                (m.volume() - want * 5.5).abs() < 1e-3 * want.max(1.0),
                "round {round} {axis:?}: volume {} not {}",
                m.volume(),
                want * 5.5
            );
        }
    }
}

#[test]
fn flat_faces_carry_their_own_normal_exactly() {
    let mut rng = Rng(3);
    let shapes = [
        Shape::Box {
            min: DVec3::new(-1.0, 2.0, 0.0),
            max: DVec3::new(4.0, 3.0, 9.0),
        },
        Shape::Extrude {
            axis: Axis::Y,
            outline: skyline(&mut rng, 6)
                .iter()
                .flat_map(|p| {
                    [
                        *p,
                        DVec2::new(p.x + if p.y > 5.0 { -0.5 } else { 0.5 }, p.y),
                    ]
                })
                .collect(),
            from: 0.0,
            to: 2.0,
        },
    ];
    for shape in shapes {
        let m = mesh_of(&solid(shape));
        for t in m.indices.as_chunks::<3>().0 {
            let p = t.map(|i| DVec3::from(m.positions[i as usize].map(|c| c as f64)));
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize();
            for &i in t {
                let stored = DVec3::from(m.normals[i as usize].map(|c| c as f64));
                assert!((stored - n).length() < 1e-5, "{stored} not {n}");
            }
        }
    }
}

#[test]
fn a_cylinder_side_shades_round_and_its_ends_flat() {
    for axis in AXES {
        let center = DVec2::new(2.0, -3.0);
        let m = mesh_of(&solid(Shape::Cylinder {
            axis,
            center,
            radius: 1.5,
            from: 0.0,
            to: 6.0,
        }));
        let along = axis_dir(axis);
        let mut round = 0;
        for (p, n) in m.positions.iter().zip(&m.normals) {
            let p = DVec3::from(p.map(|c| c as f64));
            let n = DVec3::from(n.map(|c| c as f64));
            if n.dot(along).abs() > 0.5 {
                assert!((n.dot(along).abs() - 1.0).abs() < 1e-6);
                // An end's normal points away from the middle of the cylinder.
                assert!(n.dot(along) * (p.dot(along) - 3.0) > 0.0);
            } else {
                round += 1;
                let from_axis = p - point_on(axis, center, p.dot(along));
                assert!((from_axis.normalize() - n).length() < 1e-5);
            }
        }
        assert_eq!(round, CYLINDER_SIDES * 6);
    }
}

#[test]
fn edges_run_between_corners_of_the_mesh() {
    let mut rng = Rng(11);
    let mut solids = vec![
        solid(Shape::Box {
            min: DVec3::new(3.0, -1.0, 2.0),
            max: DVec3::new(-2.0, 5.0, 0.5),
        }),
        solid(Shape::Box {
            min: DVec3::new(0.0, 0.0, 0.0),
            max: DVec3::new(1.0, 1.0, 1.0),
        }),
    ];
    for axis in AXES {
        solids.push(solid(Shape::Cylinder {
            axis,
            center: DVec2::new(1.0, -2.0),
            radius: -3.0,
            from: 5.0,
            to: 1.0,
        }));
        solids.push(extrude(axis, skyline(&mut rng, 7)));
        let mut turned = skyline(&mut rng, 5);
        turned.reverse();
        solids.push(extrude(axis, turned));
    }
    for s in &solids {
        let m = mesh_of(s);
        let corners: std::collections::HashSet<Key> = m.positions.iter().map(|&p| key(p)).collect();
        let edges = edges_of(s);
        assert!(!edges.is_empty());
        for [a, b] in edges {
            assert!(
                corners.contains(&key(a)) && corners.contains(&key(b)),
                "{s:?}: edge {a:?} to {b:?} is off the mesh"
            );
            assert_ne!(key(a), key(b));
        }
    }
}

#[test]
fn a_box_with_its_corners_swapped_is_the_same_box() {
    let a = solid(Shape::Box {
        min: DVec3::new(-2.0, -1.0, 0.5),
        max: DVec3::new(3.0, 5.0, 2.0),
    });
    let b = solid(Shape::Box {
        min: DVec3::new(3.0, -1.0, 2.0),
        max: DVec3::new(-2.0, 5.0, 0.5),
    });
    assert_eq!(mesh_of(&a), mesh_of(&b));
    assert_eq!(edges_of(&a).len(), 12);
    assert_eq!(edges_of(&b).len(), 12);
    assert!((mesh_of(&b).volume() - 5.0 * 6.0 * 1.5).abs() < 1e-4);
}

#[test]
fn huge_and_tiny_solids_do_not_break() {
    let big = solid(Shape::Extrude {
        axis: Axis::X,
        outline: vec![
            DVec2::new(0.0, 0.0),
            DVec2::new(1e6, 0.0),
            DVec2::new(1e6, 1e6),
            DVec2::new(5e5, 1e3),
            DVec2::new(0.0, 1e6),
        ],
        from: 0.0,
        to: 1e6,
    });
    assert!(mesh_of(&big).volume() > 0.0);
    let small = solid(Shape::Extrude {
        axis: Axis::X,
        outline: vec![
            DVec2::new(0.0, 0.0),
            DVec2::new(1e-3, 0.0),
            DVec2::new(1e-3, 1e-3),
            DVec2::new(5e-4, 1e-4),
            DVec2::new(0.0, 1e-3),
        ],
        from: 0.0,
        to: 1e-3,
    });
    assert_eq!(mesh_of(&small).indices.len(), (3 * 2 + 5 * 2) * 3);
    for f in [f64::MAX, f64::MIN_POSITIVE, 1e300, -1e300] {
        let s = solid(Shape::Extrude {
            axis: Axis::Z,
            outline: vec![
                DVec2::new(0.0, 0.0),
                DVec2::new(f, 0.0),
                DVec2::new(f, f),
                DVec2::new(0.0, f),
            ],
            from: 0.0,
            to: f,
        });
        let _ = mesh_of(&s);
        let _ = edges_of(&s);
        let _ = crate::project::outlines(&[s], &|p| p);
    }
}

#[test]
fn gentle_corners_of_an_extrusion_shade_as_a_curve_and_sharp_ones_do_not() {
    // A quarter round in 15 degree steps between two square corners, and a flat back.
    let mut outline = vec![DVec2::new(0.0, 0.0), DVec2::new(5.0, 0.0)];
    for step in 0..=6 {
        let t = (step as f64 * 15.0).to_radians();
        outline.push(DVec2::new(5.0 + 2.0 * t.cos(), 3.0 + 2.0 * t.sin()));
    }
    outline.push(DVec2::new(0.0, 5.0));
    let sharp: Vec<DVec2> = sharp_corners(&outline)
        .into_iter()
        .map(|i| outline[i])
        .collect();
    assert_eq!(sharp.len(), 4, "{sharp:?}");
    for axis in AXES {
        let m = mesh_of(&solid(Shape::Extrude {
            axis,
            outline: outline.clone(),
            from: 0.0,
            to: 4.0,
        }));
        let along = axis_dir(axis);
        for &p in &outline {
            // The side normals stored at this outline point (at the near end).
            let at = point_on(axis, p, 0.0);
            let mut seen: Vec<DVec3> = Vec::new();
            for (q, n) in m.positions.iter().zip(&m.normals) {
                let q = DVec3::from(q.map(|c| c as f64));
                let n = DVec3::from(n.map(|c| c as f64));
                if (q - at).length() < 1e-4
                    && n.dot(along).abs() < 0.5
                    && !seen.iter().any(|s| (*s - n).length() < 1e-4)
                {
                    seen.push(n);
                }
            }
            let is_sharp = sharp.iter().any(|s| s.distance(p) < 1e-9);
            assert_eq!(seen.len(), if is_sharp { 2 } else { 1 }, "{axis:?} at {p}");
        }
        // Along the round the normal points away from its centre.
        let p = outline[5];
        let want = point_on(axis, (p - DVec2::new(5.0, 3.0)).normalize(), 0.0);
        let at = point_on(axis, p, 4.0);
        let found = m.positions.iter().zip(&m.normals).any(|(q, n)| {
            let q = DVec3::from(q.map(|c| c as f64));
            let n = DVec3::from(n.map(|c| c as f64));
            (q - at).length() < 1e-4 && (n - want).length() < 1e-4
        });
        assert!(found, "{axis:?}");
    }
}
