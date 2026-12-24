//! What hides what, against rays cast one by one.

use super::*;

/// Whether a box is before `p` for a looker along `toward` (the ray from it, by slabs).
fn covered(p: DVec3, toward: DVec3, boxes: &[(DVec3, DVec3)]) -> bool {
    boxes.iter().any(|(lo, hi)| {
        let (mut s, mut t) = (1e-6, f64::MAX);
        for k in 0..3 {
            if toward[k].abs() < 1e-12 {
                if p[k] <= lo[k] || p[k] >= hi[k] {
                    return false;
                }
                continue;
            }
            let (a, b) = ((lo[k] - p[k]) / toward[k], (hi[k] - p[k]) / toward[k]);
            s = f64::max(s, a.min(b));
            t = f64::min(t, a.max(b));
        }
        t - s > 1e-6
    })
}

/// Every edge of random heaps of boxes, point by point: drawn solid where a ray from it to the
/// looker is clear, and not where one isn't.
#[test]
fn heaps_of_boxes_are_seen_as_rays_see_them() {
    let mut seed = 7u64;
    let mut random = move || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / f64::from(u32::MAX >> 1)
    };
    let mut checked = [0; 2];
    for _ in 0..40 {
        // One in each slot of a grid, so none meet.
        let mut boxes = Vec::new();
        for i in 0..8 {
            let slot = DVec3::new(f64::from(i % 2), f64::from(i / 2 % 2), f64::from(i / 4)) * 10.0;
            let mut corner = || DVec3::new(random(), random(), random()) * 4.0;
            boxes.push((slot + corner(), slot + DVec3::splat(5.0) + corner()));
        }
        let mut heap = Mesh::default();
        for (lo, hi) in &boxes {
            let b = boxed(*lo, *hi);
            let first = heap.vertices.len() as u32;
            heap.vertices.extend(b.vertices);
            heap.triangles
                .extend(b.triangles.iter().map(|t| t.map(|i| i + first)));
        }
        for side in [Side::Front, Side::Top, Side::Left, Side::Isometric] {
            let camera = side.camera();
            let drawn = project::draw(&heap, &camera, None, true);
            let on = |p: DVec2, ink: Ink| {
                drawn.shapes.iter().any(|(s, i)| {
                    let Shape::Line { a, b } = s else {
                        panic!("a box has no curves");
                    };
                    let along = ((p - *a).dot(*b - *a) / a.distance_squared(*b)).clamp(0.0, 1.0);
                    *i == ink && a.lerp(*b, along).distance(p) < 1e-3
                })
            };
            for (lo, hi) in &boxes {
                let b = boxed(*lo, *hi);
                for (i, j) in (0..8usize).flat_map(|i| [1, 2, 4].map(|bit| (i, i | bit))) {
                    if i == j {
                        continue;
                    }
                    for k in 0..7 {
                        let x = (f64::from(k) + 0.37) / 7.0;
                        let p = b.vertices[i].lerp(b.vertices[j], x);
                        let flat = camera.flat(p);
                        let middle = (*lo + *hi) * 0.5;
                        let hid = covered(p, camera.toward, &boxes);
                        // Straight behind an edge of its own box: that one is drawn.
                        let over = [DVec3::X, DVec3::Y, DVec3::Z].iter().any(|axis| {
                            camera.toward.dot(*axis).abs() > 0.99
                                && (p - middle).dot(camera.toward) < 0.0
                        });
                        if hid {
                            assert!(on(flat, Ink::Hidden) || on(flat, Ink::Visible));
                            if side == Side::Isometric {
                                assert!(
                                    !on(flat, Ink::Visible) || near_visible(p, &camera, &boxes)
                                );
                            }
                        } else if !over {
                            assert!(on(flat, Ink::Visible), "{side:?} {p}");
                        }
                        checked[usize::from(hid)] += 1;
                    }
                }
            }
        }
    }
    assert!(checked.iter().all(|n| *n > 1000), "{checked:?}");
}

/// Whether the place `p` is seen at is on another box's edge that shows (lines cross).
fn near_visible(p: DVec3, camera: &Camera, boxes: &[(DVec3, DVec3)]) -> bool {
    let flat = camera.flat(p);
    boxes.iter().any(|(lo, hi)| {
        let b = boxed(*lo, *hi);
        (0..8usize)
            .flat_map(|i| [1, 2, 4].map(|bit| (i, i | bit)))
            .filter(|(i, j)| i != j)
            .any(|(i, j)| {
                let (u, v) = (b.vertices[i], b.vertices[j]);
                let (s, t) = (camera.flat(u), camera.flat(v));
                let x = ((flat - s).dot(t - s) / s.distance_squared(t)).clamp(0.0, 1.0);
                s.lerp(t, x).distance(flat) < 2e-3 && {
                    let q = u.lerp(v, x);
                    !covered(q, camera.toward, boxes)
                }
            })
    })
}

/// A bore breaking out through the top of a block at 15 degrees: its buried wall is nearly level
/// with the top, which hides it all the same.
#[test]
fn a_slanted_bores_buried_wall_stays_behind_the_face_it_breaks_through() {
    let v = only(
        &part(include_bytes!("../testdata/slanted_bore.stl")),
        Side::Isometric,
    );
    let stray = of(&v, Ink::Visible).into_iter().find(|s| {
        let near = |p: DVec2| p.distance(DVec2::new(-31.01, 10.32)) < 1.0;
        matches!(s, Shape::Line { a, b } if a.distance(*b) > 5.0 && (near(*a) || near(*b)))
    });
    assert!(stray.is_none(), "{stray:?}");
}

/// Layers one behind another cost little more than one: each stops at the first that hides it,
/// and they aren't each in every cell of the grid (which took 31 s and then all the memory).
#[test]
fn a_stack_of_plates_is_one_plate_from_above() {
    let mut m = Mesh::default();
    for i in 0..3000 {
        let z = f64::from(i) * 0.4;
        let first = m.vertices.len() as u32;
        let plate = boxed(DVec3::new(0.0, 0.0, z), DVec3::new(100.0, 100.0, z + 0.2));
        m.vertices.extend(plate.vertices);
        m.triangles
            .extend(plate.triangles.iter().map(|t| t.map(|i| i + first)));
    }
    assert_eq!(only(&m, Side::Top).shapes.len(), 4);
}
