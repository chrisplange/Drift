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

/// An L, counter-clockwise: area 6.
fn ell() -> Vec<DVec2> {
    [
        (0.0, 0.0),
        (4.0, 0.0),
        (4.0, 1.0),
        (1.0, 1.0),
        (1.0, 3.0),
        (0.0, 3.0),
    ]
    .map(|(x, y)| DVec2::new(x, y))
    .to_vec()
}

/// A comb with three teeth and a notch under it.
fn comb() -> Vec<DVec2> {
    [
        (0.0, 0.0),
        (4.0, 0.0),
        (4.0, 1.0),
        (6.0, 1.0),
        (6.0, 0.0),
        (10.0, 0.0),
        (10.0, 4.0),
        (8.0, 4.0),
        (8.0, 2.0),
        (6.0, 2.0),
        (6.0, 4.0),
        (4.0, 4.0),
        (4.0, 2.0),
        (2.0, 2.0),
        (2.0, 4.0),
        (0.0, 4.0),
    ]
    .map(|(x, y)| DVec2::new(x, y))
    .to_vec()
}
/// 10 x 4, less two 2 x 2 gaps between the teeth, less the 2 x 1 notch.
const COMB_AREA: f64 = 40.0 - 8.0 - 2.0;

fn pos(m: &Mesh, i: u32) -> DVec3 {
    let p = m.positions[i as usize];
    DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
}

fn nrm(m: &Mesh, i: u32) -> DVec3 {
    let p = m.normals[i as usize];
    DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64)
}

/// A point of the frame as (the two coordinates across `axis`, the one along it).
fn split(axis: Axis, p: DVec3) -> (DVec2, f64) {
    match axis {
        Axis::X => (DVec2::new(p.y, p.z), p.x),
        Axis::Y => (DVec2::new(p.x, p.z), p.y),
        Axis::Z => (DVec2::new(p.x, p.y), p.z),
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

/// Every triangle has area, a unit normal at each corner near its own (within half the
/// gentlest corner that is drawn as an edge), and `inside` is true
/// just behind it and false just in front of it.
fn check_outward(m: &Mesh, inside: &dyn Fn(DVec3) -> bool) {
    assert_eq!(m.positions.len(), m.normals.len());
    assert_eq!(m.indices.len() % 3, 0);
    assert!(!m.indices.is_empty());
    for t in m.indices.as_chunks::<3>().0 {
        let (a, b, c) = (pos(m, t[0]), pos(m, t[1]), pos(m, t[2]));
        let n = (b - a).cross(c - a);
        assert!(n.length() > 1e-6, "a triangle with no area: {a} {b} {c}");
        let n = n.normalize();
        for &i in t {
            let stored = nrm(m, i);
            assert!(
                (stored.length() - 1.0).abs() < 1e-5,
                "normal not unit: {stored}"
            );
            assert!(
                stored.dot(n) > 0.96,
                "normal {stored} is not the triangle's {n}"
            );
        }
        let mid = (a + b + c) / 3.0;
        assert!(
            inside(mid - n * 1e-3),
            "triangle at {mid} faces inward (normal {n})"
        );
        assert!(
            !inside(mid + n * 1e-3),
            "triangle at {mid} is inside the solid"
        );
    }
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

#[test]
fn box_mesh() {
    let (min, max) = (DVec3::new(-1.0, 2.0, 3.0), DVec3::new(4.0, 6.0, 10.0));
    for (a, b) in [
        (min, max),
        (max, min),
        (
            DVec3::new(min.x, max.y, min.z),
            DVec3::new(max.x, min.y, max.z),
        ),
    ] {
        let m = mesh_of(&solid(Shape::Box { min: a, max: b }));
        assert_eq!(m.indices.len(), 36);
        assert_eq!(m.positions.len(), 36);
        assert!(
            close(m.volume(), 5.0 * 4.0 * 7.0, 1e-6),
            "volume {}",
            m.volume()
        );
        check_outward(&m, &|p| p.cmpgt(min).all() && p.cmplt(max).all());
        // Flat-shaded: each corner's normal is along an axis.
        for n in &m.normals {
            assert_eq!(n.iter().filter(|c| c.abs() == 1.0).count(), 1);
            assert_eq!(n.iter().filter(|c| **c == 0.0).count(), 2);
        }
    }
}

#[test]
fn cylinder_mesh_along_each_axis() {
    let (center, r) = (DVec2::new(3.0, -2.0), 1.5);
    for axis in AXES {
        for (from, to) in [(1.0, 5.0), (5.0, 1.0)] {
            let m = mesh_of(&solid(Shape::Cylinder {
                axis,
                center,
                radius: r,
                from,
                to,
            }));
            // 24 sides: two triangles each, and 22 in each cap.
            assert_eq!(m.indices.len() / 3, 24 * 2 + 22 * 2);
            let gon = 12.0 * (std::f64::consts::TAU / 24.0).sin() * r * r * 4.0;
            let round = std::f64::consts::PI * r * r * 4.0;
            assert!(
                close(m.volume(), gon, 1e-5),
                "{axis:?}: {} not {gon}",
                m.volume()
            );
            assert!(m.volume() < round && m.volume() > round * 0.988);
            check_outward(&m, &|p| {
                let (uv, w) = split(axis, p);
                w > 1.0 && w < 5.0 && in_polygon(&circle(center, r, 24), uv)
            });
            // Its side shades round: normals there point straight away from the axis.
            let along = axis_dir(axis);
            let mut side = 0;
            for (p, n) in m.positions.iter().zip(&m.normals) {
                let n = DVec3::new(n[0] as f64, n[1] as f64, n[2] as f64);
                if n.dot(along).abs() < 0.5 {
                    side += 1;
                    let (uv, _) = split(axis, DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
                    let (nuv, nw) = split(axis, n);
                    assert!(nw.abs() < 1e-6);
                    assert!(nuv.distance((uv - center) / r) < 1e-5);
                }
            }
            assert_eq!(side, 24 * 6);
        }
    }
}

#[test]
fn concave_extrusions_along_each_axis() {
    for (outline, area) in [(ell(), 6.0), (comb(), COMB_AREA)] {
        let mut backwards = outline.clone();
        backwards.reverse();
        for axis in AXES {
            for pts in [&outline, &backwards] {
                for (from, to) in [(2.0, 7.0), (7.0, 2.0)] {
                    let s = solid(Shape::Extrude {
                        axis,
                        outline: pts.clone(),
                        from,
                        to,
                    });
                    let m = mesh_of(&s);
                    assert!(
                        close(m.volume(), area * 5.0, 1e-5),
                        "{axis:?}: {} not {}",
                        m.volume(),
                        area * 5.0
                    );
                    check_outward(&m, &|p| {
                        let (uv, w) = split(axis, p);
                        w > 2.0 && w < 7.0 && in_polygon(&outline, uv)
                    });
                }
            }
        }
    }
}

#[test]
fn extrusion_coordinates_are_x_y_z_without_the_axis() {
    // Outline 4 wide, 3 high; pushed 10 to 12.
    let bounds = |axis| {
        let m = mesh_of(&solid(Shape::Extrude {
            axis,
            outline: ell(),
            from: 10.0,
            to: 12.0,
        }));
        let lo = m.positions.iter().fold([f32::MAX; 3], |a, p| {
            [a[0].min(p[0]), a[1].min(p[1]), a[2].min(p[2])]
        });
        let hi = m.positions.iter().fold([f32::MIN; 3], |a, p| {
            [a[0].max(p[0]), a[1].max(p[1]), a[2].max(p[2])]
        });
        (lo, hi)
    };
    assert_eq!(bounds(Axis::X), ([10.0, 0.0, 0.0], [12.0, 4.0, 3.0]));
    assert_eq!(bounds(Axis::Y), ([0.0, 10.0, 0.0], [4.0, 12.0, 3.0]));
    assert_eq!(bounds(Axis::Z), ([0.0, 0.0, 10.0], [4.0, 3.0, 12.0]));
    assert_eq!(
        point_on(Axis::X, DVec2::new(1.0, 2.0), 3.0),
        DVec3::new(3.0, 1.0, 2.0)
    );
    assert_eq!(
        point_on(Axis::Y, DVec2::new(1.0, 2.0), 3.0),
        DVec3::new(1.0, 3.0, 2.0)
    );
    assert_eq!(
        point_on(Axis::Z, DVec2::new(1.0, 2.0), 3.0),
        DVec3::new(1.0, 2.0, 3.0)
    );
}

#[test]
fn triangulation_covers_concave_outlines() {
    // A spiral arm, a comb, an L, and a square with points along its sides.
    let spiral: Vec<DVec2> = [
        (0.0, 0.0),
        (7.0, 0.0),
        (7.0, 7.0),
        (2.0, 7.0),
        (2.0, 3.0),
        (4.0, 3.0),
        (4.0, 5.0),
        (5.0, 5.0),
        (5.0, 2.0),
        (1.0, 2.0),
        (1.0, 8.0),
        (8.0, 8.0),
        (8.0, -1.0),
        (0.0, -1.0),
    ]
    .map(|(x, y)| DVec2::new(x, y))
    .to_vec();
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
    for raw in [spiral, comb(), ell(), dotted] {
        let pts = clean_outline(&raw).unwrap();
        let tris = triangulate(&pts);
        let mut sum = 0.0;
        for [a, b, c] in tris {
            let area = (pts[b] - pts[a]).perp_dot(pts[c] - pts[a]) / 2.0;
            assert!(area > 0.0, "a triangle turned over or flat");
            let mid = (pts[a] + pts[b] + pts[c]) / 3.0;
            assert!(
                in_polygon(&pts, mid),
                "a triangle outside the outline at {mid}"
            );
            sum += area;
        }
        assert!(
            close(sum, signed_area(&pts), 1e-12),
            "{sum} not {}",
            signed_area(&pts)
        );
    }
}

#[test]
fn clean_outline_turns_and_trims() {
    let mut raw = ell();
    raw.reverse();
    raw.push(raw[0]); // closed by repeating the first point
    raw.insert(2, raw[2]);
    let pts = clean_outline(&raw).unwrap();
    assert_eq!(pts.len(), 6);
    assert!(close(signed_area(&pts), 6.0, 1e-12));
}

#[test]
fn nothing_for_solids_with_no_volume() {
    let line = vec![DVec2::ZERO, DVec2::X, DVec2::new(2.0, 0.0)];
    let bad = [
        Shape::Box {
            min: DVec3::ZERO,
            max: DVec3::new(1.0, 0.0, 1.0),
        },
        Shape::Box {
            min: DVec3::ZERO,
            max: DVec3::new(1.0, f64::NAN, 1.0),
        },
        Shape::Box {
            min: DVec3::ZERO,
            max: DVec3::new(1.0, f64::INFINITY, 1.0),
        },
        Shape::Cylinder {
            axis: Axis::Z,
            center: DVec2::ZERO,
            radius: 0.0,
            from: 0.0,
            to: 1.0,
        },
        Shape::Cylinder {
            axis: Axis::Z,
            center: DVec2::ZERO,
            radius: 1.0,
            from: 1.0,
            to: 1.0,
        },
        Shape::Cylinder {
            axis: Axis::Z,
            center: DVec2::ZERO,
            radius: f64::NAN,
            from: 0.0,
            to: 1.0,
        },
        Shape::Cylinder {
            axis: Axis::Z,
            center: DVec2::new(f64::NAN, 0.0),
            radius: 1.0,
            from: 0.0,
            to: 1.0,
        },
        Shape::Extrude {
            axis: Axis::X,
            outline: vec![],
            from: 0.0,
            to: 1.0,
        },
        Shape::Extrude {
            axis: Axis::X,
            outline: vec![DVec2::ZERO, DVec2::X],
            from: 0.0,
            to: 1.0,
        },
        Shape::Extrude {
            axis: Axis::X,
            outline: line,
            from: 0.0,
            to: 1.0,
        },
        Shape::Extrude {
            axis: Axis::X,
            outline: ell(),
            from: 1.0,
            to: 1.0,
        },
        Shape::Extrude {
            axis: Axis::X,
            outline: ell(),
            from: 0.0,
            to: f64::NAN,
        },
        Shape::Extrude {
            axis: Axis::X,
            outline: vec![DVec2::ZERO, DVec2::X, DVec2::new(f64::NAN, 1.0)],
            from: 0.0,
            to: 1.0,
        },
    ];
    for shape in bad {
        let s = solid(shape);
        assert!(mesh_of(&s).indices.is_empty(), "{:?}", s.shape);
        assert!(mesh_of(&s).positions.is_empty());
        assert!(edges_of(&s).is_empty(), "{:?}", s.shape);
    }
}

#[test]
fn outlines_that_cross_themselves_still_end() {
    let bow = [
        (0.0, 0.0),
        (2.0, 2.0),
        (2.0, 0.0),
        (0.0, 2.0),
        (1.0, 3.0),
        (1.0, -1.0),
    ]
    .map(|(x, y)| DVec2::new(x, y));
    let star: Vec<DVec2> = (0..7)
        .map(|i| {
            let t = std::f64::consts::TAU * (i * 3) as f64 / 7.0;
            DVec2::new(t.cos(), t.sin())
        })
        .collect();
    for outline in [bow.to_vec(), star] {
        let s = solid(Shape::Extrude {
            axis: Axis::Z,
            outline,
            from: 0.0,
            to: 1.0,
        });
        let m = mesh_of(&s);
        assert_eq!(m.positions.len(), m.normals.len());
        assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
        let _ = edges_of(&s);
    }
}

fn len(e: &[[f32; 3]; 2]) -> f32 {
    (0..3)
        .map(|k| (e[1][k] - e[0][k]).powi(2))
        .sum::<f32>()
        .sqrt()
}

#[test]
fn box_edges() {
    let e = edges_of(&solid(Shape::Box {
        min: DVec3::new(0.0, 0.0, 0.0),
        max: DVec3::new(2.0, 3.0, 5.0),
    }));
    assert_eq!(e.len(), 12);
    for want in [2.0, 3.0, 5.0] {
        assert_eq!(
            e.iter().filter(|e| (len(e) - want).abs() < 1e-6).count(),
            4,
            "four edges {want} long"
        );
    }
    // Each runs along one axis between corners of the box.
    for edge in &e {
        assert_eq!((0..3).filter(|&k| edge[0][k] != edge[1][k]).count(), 1);
        for p in edge {
            assert!(
                [0.0, 2.0].contains(&p[0])
                    && [0.0, 3.0].contains(&p[1])
                    && [0.0, 5.0].contains(&p[2])
            );
        }
    }
}

#[test]
fn cylinder_edges_are_its_two_rims() {
    for (k, axis) in AXES.into_iter().enumerate() {
        let e = edges_of(&solid(Shape::Cylinder {
            axis,
            center: DVec2::new(1.0, 2.0),
            radius: 3.0,
            from: -1.0,
            to: 4.0,
        }));
        assert_eq!(e.len(), 48);
        for w in [-1.0f32, 4.0] {
            assert_eq!(
                e.iter().filter(|e| e[0][k] == w && e[1][k] == w).count(),
                24
            );
        }
        let chord = 2.0 * 3.0 * (std::f32::consts::PI / 24.0).sin();
        assert!(e.iter().all(|e| (len(e) - chord).abs() < 1e-4));
    }
}

/// A profile whose top turns by 20° at one corner and 45° at the next. Returns it with the
/// across-coordinates of those two corners.
pub(crate) fn soft_and_sharp() -> (Vec<DVec2>, f64, f64) {
    let p3 = DVec2::new(6.0, 5.0);
    let p4 = p3 + 3.0 * DVec2::from_angle(160f64.to_radians());
    let run = p4.x / 25f64.to_radians().cos();
    let p5 = p4 + run * DVec2::from_angle(205f64.to_radians());
    (
        vec![
            DVec2::ZERO,
            DVec2::new(10.0, 0.0),
            DVec2::new(10.0, 5.0),
            p3,
            p4,
            p5,
        ],
        p3.x,
        p4.x,
    )
}

#[test]
fn extrusion_edges_are_its_ends_and_sharp_corners() {
    for (k, axis) in AXES.into_iter().enumerate() {
        let e = edges_of(&solid(Shape::Extrude {
            axis,
            outline: ell(),
            from: 1.0,
            to: 9.0,
        }));
        assert_eq!(e.len(), 6 + 6 + 6);
        assert_eq!(e.iter().filter(|e| e[0][k] != e[1][k]).count(), 6);
        assert!(
            e.iter()
                .filter(|e| e[0][k] != e[1][k])
                .all(|e| (len(e) - 8.0).abs() < 1e-6)
        );
        assert_eq!(
            e.iter()
                .filter(|e| e[0][k] == 1.0 && e[1][k] == 1.0)
                .count(),
            6
        );
        assert_eq!(
            e.iter()
                .filter(|e| e[0][k] == 9.0 && e[1][k] == 9.0)
                .count(),
            6
        );
    }
    // The 20° corner gets no edge along the extrusion; the other five do.
    let (outline, soft, sharp) = soft_and_sharp();
    assert_eq!(sharp_corners(&outline), vec![0, 1, 2, 4, 5]);
    let e = edges_of(&solid(Shape::Extrude {
        axis: Axis::Z,
        outline,
        from: 0.0,
        to: 2.0,
    }));
    let along: Vec<_> = e.iter().filter(|e| e[0][2] != e[1][2]).collect();
    assert_eq!(e.len(), 12 + 5);
    assert_eq!(along.len(), 5);
    assert!(along.iter().any(|e| (e[0][0] as f64 - sharp).abs() < 1e-5));
    assert!(!along.iter().any(|e| (e[0][0] as f64 - soft).abs() < 1e-5));
}

#[test]
fn append_joins_meshes() {
    let a = mesh_of(&solid(Shape::Box {
        min: DVec3::ZERO,
        max: DVec3::ONE,
    }));
    let b = mesh_of(&solid(Shape::Box {
        min: DVec3::splat(2.0),
        max: DVec3::splat(4.0),
    }));
    let mut both = a.clone();
    both.append(&b);
    assert_eq!(both.positions.len(), 72);
    assert_eq!(both.indices.iter().max(), Some(&71));
    assert!(close(both.volume(), 9.0, 1e-6));
}
