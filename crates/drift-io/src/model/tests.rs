//! Views of models whose drawings are known, and of heaps of boxes against rays cast one by one.

use std::f64::consts::TAU;

use super::*;

/// A closed prism: `outer` round a hole `inner` (as many points, facing), from z 0 to `t`.
fn holed(outer: &[DVec2], inner: &[DVec2], t: f64) -> Mesh {
    let n = outer.len() as u32;
    let mut mesh = Mesh::default();
    for z in [0.0, t] {
        for ring in [outer, inner] {
            mesh.vertices.extend(ring.iter().map(|p| p.extend(z)));
        }
    }
    let mut quad = |a: u32, b: u32, c: u32, d: u32| {
        mesh.triangles.extend([[a, b, c], [a, c, d]]);
    };
    for i in 0..n {
        let j = (i + 1) % n;
        let (o, h, up) = (0, n, 2 * n);
        quad(o + i, h + i, h + j, o + j);
        quad(up + o + i, up + o + j, up + h + j, up + h + i);
        quad(o + i, o + j, up + o + j, up + o + i);
        quad(h + j, h + i, up + h + i, up + h + j);
    }
    mesh
}

/// A 100 × 60 × 20 plate with a hole of radius 15 through its middle.
fn plate() -> Mesh {
    let n = 64;
    let turn = |i: usize| DVec2::from_angle(TAU * i as f64 / n as f64);
    let mut outer: Vec<DVec2> = (0..n)
        .map(|i| {
            let d = turn(i);
            d * (50.0 / d.x.abs().max(1e-9)).min(30.0 / d.y.abs().max(1e-9))
        })
        .collect();
    for corner in [(1, 1), (-1, 1), (-1, -1), (1, -1)] {
        let c = DVec2::new(50.0 * f64::from(corner.0), 30.0 * f64::from(corner.1));
        let near = (0..n)
            .min_by(|a, b| outer[*a].distance(c).total_cmp(&outer[*b].distance(c)))
            .unwrap();
        outer[near] = c;
    }
    let inner: Vec<DVec2> = (0..n).map(|i| turn(i) * 15.0).collect();
    holed(&outer, &inner, 20.0)
}

fn boxed(lo: DVec3, hi: DVec3) -> Mesh {
    let mut m = Mesh::default();
    for i in 0..8 {
        let pick = |bit: i32, a: f64, b: f64| if i & bit == 0 { a } else { b };
        m.vertices.push(DVec3::new(
            pick(1, lo.x, hi.x),
            pick(2, lo.y, hi.y),
            pick(4, lo.z, hi.z),
        ));
    }
    for [a, b, c, d] in [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ] {
        m.triangles.extend([[a, b, c], [a, c, d]]);
    }
    m
}

fn only(mesh: &Mesh, side: Side) -> Placed {
    let mut o = Options::new("m.stl");
    o.sides = BTreeSet::from([side]);
    let set = views(mesh, &o).unwrap();
    let mut v = set.views.into_iter().next().unwrap();
    // (Alone, a view is at its own cell: back to its middle.)
    let c = v.bounds.center();
    for (s, _) in &mut v.shapes {
        *s = shifted(s, -c);
    }
    v
}

fn of(v: &Placed, ink: Ink) -> Vec<Shape> {
    let of = |(s, i): &(Shape, Ink)| (*i == ink).then_some(*s);
    v.shapes.iter().filter_map(of).collect()
}

fn total(shapes: &[Shape]) -> f64 {
    shapes
        .iter()
        .map(|s| match s {
            Shape::Line { a, b } => a.distance(*b),
            _ => 0.0,
        })
        .sum()
}

#[test]
fn a_box_is_four_lines_from_each_side_and_nine_in_isometric() {
    let m = boxed(DVec3::ZERO, DVec3::new(30.0, 20.0, 10.0));
    for (side, w, h) in [
        (Side::Front, 30.0, 10.0),
        (Side::Back, 30.0, 10.0),
        (Side::Left, 20.0, 10.0),
        (Side::Right, 20.0, 10.0),
        (Side::Top, 30.0, 20.0),
        (Side::Bottom, 30.0, 20.0),
    ] {
        let v = only(&m, side);
        assert_eq!(v.shapes.len(), 4, "{side:?}: {:?}", v.shapes);
        assert!((total(&of(&v, Ink::Visible)) - 2.0 * (w + h)).abs() < 1e-9);
    }
    assert_eq!(only(&m, Side::Isometric).shapes.len(), 9);
}

#[test]
fn a_hole_is_one_circle_from_above_and_hidden_lines_from_the_front() {
    let m = plate();
    let top = only(&m, Side::Top);
    let circles: Vec<_> = top
        .shapes
        .iter()
        .filter(|(s, _)| matches!(s, Shape::Circle { .. }))
        .collect();
    // Its far rim is under the near one: drawn once.
    assert_eq!(
        (top.shapes.len(), circles.len()),
        (5, 1),
        "{:?}",
        top.shapes
    );
    let (Shape::Circle { center, radius }, Ink::Visible) = circles[0] else {
        panic!("{circles:?}");
    };
    assert!(center.length() < 1e-9 && (radius - 15.0).abs() < 1e-9);

    let front = only(&m, Side::Front);
    assert!((total(&of(&front, Ink::Visible)) - 240.0).abs() < 1e-6);
    let hidden = of(&front, Ink::Hidden);
    assert_eq!(hidden.len(), 2, "{hidden:?}");
    for s in hidden {
        let Shape::Line { a, b } = s else { panic!() };
        assert!((a.x.abs() - 15.0).abs() < 1e-6 && (a.x - b.x).abs() < 1e-9);
        assert!((a.distance(b) - 20.0).abs() < 1e-3);
    }
}

#[test]
fn an_isometric_hole_is_a_whole_ellipse_and_the_far_rim_seen_through_it() {
    let v = only(&plate(), Side::Isometric);
    let mut sweeps: Vec<f64> = v
        .shapes
        .iter()
        .filter_map(|(s, _)| match s {
            Shape::Ellipse {
                major,
                minor,
                sweep,
                ..
            } => {
                assert!((major.length() - 15.0).abs() < 1e-6);
                assert!((minor - 15.0 / 3f64.sqrt()).abs() < 1e-6);
                Some(*sweep)
            }
            _ => None,
        })
        .collect();
    sweeps.sort_by(f64::total_cmp);
    assert_eq!(sweeps.len(), 2, "{:?}", v.shapes);
    assert!(sweeps[1] == TAU && sweeps[0] < TAU * 0.5, "{sweeps:?}");
}

#[test]
fn a_section_cuts_two_hatched_pieces_with_the_hole_open_between() {
    let v = only(&plate(), Side::SectionFront);
    assert_eq!(v.cut.len(), 2);
    let cut = of(&v, Ink::Cut);
    assert_eq!(cut.len(), 8, "{cut:?}");
    assert!((total(&cut) - 2.0 * 2.0 * (35.0 + 20.0)).abs() < 1e-6);
    // The back of the hole's rims, between the pieces.
    assert!((total(&of(&v, Ink::Visible)) - 60.0).abs() < 1e-3);
    // Cut level, the hole is a hole in the hatch.
    let v = only(&plate(), Side::SectionPlan);
    assert_eq!(v.cut.len(), 1);
    assert_eq!(v.cut[0].len(), 2);
    assert!(
        matches!(v.cut[0][1][..], [Shape::Circle { radius, .. }] if (radius - 15.0).abs() < 1e-6)
    );
}

#[test]
fn views_line_up_and_change_sides_with_the_projection_angle() {
    let mut o = Options::new("m.stl");
    let at = |o: &Options, side: Side| {
        let set = views(&plate(), o).unwrap();
        let v = set.views.iter().find(|v| v.side == side).unwrap();
        v.bounds.center()
    };
    assert_eq!(at(&o, Side::Front), DVec2::ZERO);
    let (top, right) = (at(&o, Side::Top), at(&o, Side::Right));
    assert!(top.x == 0.0 && top.y > 0.0 && right.y == 0.0 && right.x > 0.0);
    o.angle = Angle::First;
    let (top, right) = (at(&o, Side::Top), at(&o, Side::Right));
    assert!(top.x == 0.0 && top.y < 0.0 && right.y == 0.0 && right.x < 0.0);
    // No two views overlap, whichever are asked for.
    o.sides = Side::ALL.into();
    for angle in [Angle::First, Angle::Third] {
        o.angle = angle;
        let set = views(&plate(), &o).unwrap();
        for (i, a) in set.views.iter().enumerate() {
            for b in &set.views[..i] {
                let apart = a.bounds.min.x > b.bounds.max.x
                    || b.bounds.min.x > a.bounds.max.x
                    || a.bounds.min.y > b.bounds.max.y
                    || b.bounds.min.y > a.bounds.max.y;
                assert!(apart, "{angle:?}: {:?} over {:?}", a.side, b.side);
            }
        }
    }
}

#[test]
fn a_straight_side_between_fine_fillets_stays_straight() {
    // 100 × 60, its corners rounded at 5 in steps of a third of a degree.
    let mut outer = Vec::new();
    for (k, c) in [(45, 25), (-45, 25), (-45, -25), (45, -25)]
        .iter()
        .enumerate()
    {
        let c = DVec2::new(f64::from(c.0), f64::from(c.1));
        for i in 0..=256 {
            let t = (k as f64 + f64::from(i) / 256.0) * TAU / 4.0;
            outer.push(c + DVec2::from_angle(t) * 5.0);
        }
    }
    let n = outer.len();
    let inner: Vec<DVec2> = (0..n)
        .map(|i| DVec2::from_angle(outer[i].to_angle()) * 10.0)
        .collect();
    let v = only(&holed(&outer, &inner, 8.0), Side::Top);
    let around: Vec<_> = v
        .shapes
        .iter()
        .filter(|(s, _)| s.bounds().max.length().max(s.bounds().min.length()) > 20.0)
        .collect();
    let arcs = around.iter().filter(|(s, _)| {
        matches!(s, Shape::Arc { radius, sweep, .. }
            if (radius - 5.0).abs() < 1e-3 && (sweep - TAU / 4.0).abs() < 1e-2)
    });
    assert_eq!((arcs.count(), around.len()), (4, 8), "{around:?}");
}

#[test]
fn stl_text_and_binary_and_obj_read_the_same() {
    let m = plate();
    let mut binary = vec![0; 80];
    binary.extend((m.triangles.len() as u32).to_le_bytes());
    let mut text = String::from("solid plate\n");
    for t in &m.triangles {
        binary.extend([0; 12]);
        text.push_str("facet normal 0 0 0\nouter loop\n");
        for i in t {
            let v = m.vertices[*i as usize];
            text.push_str(&format!("vertex {} {} {}\n", v.x, v.y, v.z));
            for x in v.to_array() {
                binary.extend((x as f32).to_le_bytes());
            }
        }
        binary.extend([0; 2]);
        text.push_str("endloop\nendfacet\n");
    }
    let mut obj = String::new();
    for v in &m.vertices {
        obj.push_str(&format!("v {} {} {}\n", v.x, v.y, v.z));
    }
    for [a, b, c] in &m.triangles {
        obj.push_str(&format!("f {}/1/1 {}//2 {}\n", a + 1, b + 1, c + 1));
    }
    for (name, bytes) in [
        ("a.stl", binary),
        ("a.STL", text.into_bytes()),
        ("a.obj", obj.into_bytes()),
    ] {
        let read = Mesh::read(name, &bytes).unwrap();
        assert_eq!(read.vertices.len(), m.vertices.len(), "{name}");
        assert_eq!(read.triangles.len(), m.triangles.len(), "{name}");
        assert_eq!(only(&read, Side::Top).shapes.len(), 5, "{name}");
    }
}

#[test]
fn a_hollow_obj_face_is_covered_no_further_than_it_goes() {
    // An L, its faces one polygon each, as modellers write them.
    let l = [(0, 0), (40, 0), (40, 10), (10, 10), (10, 30), (0, 30)];
    let mut obj = String::new();
    for z in [0, 5] {
        for (x, y) in l {
            obj.push_str(&format!("v {x} {y} {z}\n"));
        }
    }
    obj.push_str("f 6 5 4 3 2 1\nf 7 8 9 10 11 12\n");
    for i in 0..6 {
        let j = (i + 1) % 6;
        obj.push_str(&format!("f {} {} {} {}\n", i + 1, j + 1, j + 7, i + 7));
    }
    let m = Mesh::read("l.obj", obj.as_bytes()).unwrap();
    assert_eq!(m.triangles.len(), 4 + 4 + 12);
    let v = only(&m, Side::Top);
    assert_eq!(v.shapes.len(), 6, "{:?}", v.shapes);
    assert!((total(&of(&v, Ink::Visible)) - 140.0).abs() < 1e-9);
}

#[test]
fn files_that_are_not_models_are_refused() {
    for (name, bytes) in [
        ("a.stl", &b""[..]),
        ("a.stl", b"not a model"),
        ("a.stl", b"solid x\nfacet\nvertex 1 2\nendfacet\n"),
        ("a.stl", &[0xff; 90]),
        ("a.obj", b"v 0 0 0\nf 1 2 3\n"),
        ("a.obj", b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf -9 1 2\n"),
        ("a.obj", b"v nan 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n"),
        ("a.obj", b"v 0 0\n"),
        ("a.obj", b""),
    ] {
        assert!(Mesh::read(name, bytes).is_err(), "{name} {bytes:?}");
    }
}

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

#[test]
fn what_comes_in_is_curves_on_their_layers_hatched_with_a_view_each() {
    let mut o = Options::new("m.stl");
    o.sides.insert(Side::SectionFront);
    let set = views(&plate(), &o).unwrap();
    let mut doc = Document::new();
    doc.begin();
    let added = add_to_document(&mut doc, &set, DVec2::new(500.0, 0.0), 2.0);
    doc.commit("Import");
    assert!(added.report.notes.is_empty(), "{:?}", added.report.notes);
    assert_eq!(added.report.curves, set.curve_count());
    assert_eq!(added.views.len(), 5);
    let on = |name: &str| {
        let (id, layer) = doc.layers().find(|(_, l)| l.name == name).unwrap();
        let count = doc
            .iter()
            .filter(|(_, e)| e.layer == id && !e.kind.is_point())
            .count();
        (count, layer.line_type)
    };
    assert_eq!(on(CUT_LAYER), (8, LineType::Continuous));
    assert_eq!(on(HIDDEN_LAYER), (4, LineType::Hidden));
    assert_eq!(doc.fills().count(), 2);
    assert!(
        doc.fills()
            .all(|(_, f)| matches!(&f.kind, FillKind::Hatch(h) if h.pattern == "ANSI31"))
    );
    let front = doc.view(added.views[0]).unwrap();
    assert_eq!((front.title(), front.scale), ("Front", 2.0));
    assert_eq!(front.center, DVec2::new(500.0, 0.0));
}

fn part(bytes: &[u8]) -> Mesh {
    Mesh::read("part.stl", bytes).unwrap()
}

/// A turned shaft: each radius from its height up to the next one's, the last to the top.
fn shaft(steps: &[(f64, f64)], top: f64, n: u32) -> Mesh {
    let mut rings = vec![(0.0, steps[0].1)];
    for (i, (from, r)) in steps.iter().enumerate() {
        rings.push((*from, *r));
        rings.push((steps.get(i + 1).map_or(top, |s| s.0), *r));
    }
    rings.push((0.0, top));
    let mut m = Mesh::default();
    for (i, ring) in rings.iter().enumerate() {
        let (z, r) = match i {
            0 => (steps[0].0, 0.0),
            _ if i + 1 == rings.len() => (top, 0.0),
            _ => *ring,
        };
        for k in 0..n {
            let p = DVec2::from_angle(TAU * f64::from(k) / f64::from(n)) * r;
            m.vertices.push(p.extend(z));
        }
    }
    for i in 0..rings.len() as u32 - 1 {
        for k in 0..n {
            let j = (k + 1) % n;
            let (a, b, c, d) = (i * n + k, i * n + j, i * n + n + j, i * n + n + k);
            m.triangles.extend([[a, b, c], [a, c, d]]);
        }
    }
    m.welded()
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

/// The edge two bores cross in is on no circle, but end-on it is under the bore's rim.
#[test]
fn crossed_bores_are_one_circle_seen_end_on() {
    let m = part(include_bytes!("../testdata/crossed_bores.stl"));
    for (side, radius) in [(Side::Front, 4.0), (Side::Top, 5.0)] {
        let v = only(&m, side);
        // The block, the rim, and the other bore's two hidden sides on either side of it.
        assert!(v.shapes.len() <= 11, "{side:?}: {:?}", v.shapes);
        let rim = v.shapes.iter().filter(|(s, ink)| {
            *ink == Ink::Visible
                && matches!(s, Shape::Circle { radius: r, .. } if (r - radius).abs() < 1e-3)
        });
        assert_eq!(rim.count(), 1, "{side:?}");
    }
}

#[test]
fn a_cut_level_with_a_shoulder_draws_its_circle_once() {
    let m = shaft(&[(0.0, 10.0), (20.0, 6.0)], 40.0, 96);
    let v = only(&m, Side::SectionPlan);
    let radii: Vec<(f64, Ink)> = v
        .shapes
        .iter()
        .map(|(s, ink)| match s {
            Shape::Circle { radius, .. } => ((radius * 1e6).round() / 1e6, *ink),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(radii.len(), 2, "{radii:?}");
    assert!(radii.contains(&(6.0, Ink::Cut)) && radii.contains(&(10.0, Ink::Visible)));
    assert_eq!(v.cut.len(), 1);
}

#[test]
fn a_prism_is_round_or_sided_the_same_in_every_view() {
    for (n, round) in [(6, false), (8, false), (11, false), (12, true), (16, true)] {
        // (Through a file, for its rounding.)
        let m = shaft(&[(0.0, 10.0)], 20.0, n);
        let mut stl = vec![0; 80];
        stl.extend((m.triangles.len() as u32).to_le_bytes());
        for t in &m.triangles {
            stl.extend([0; 12]);
            for x in t.iter().flat_map(|i| m.vertices[*i as usize].to_array()) {
                stl.extend((x as f32).to_le_bytes());
            }
            stl.extend([0; 2]);
        }
        let m = part(&stl);
        let count = if round { 1 } else { n as usize };
        for side in [Side::Top, Side::SectionPlan] {
            assert_eq!(only(&m, side).shapes.len(), count, "{n} sides, {side:?}");
        }
        if round {
            assert_eq!(only(&m, Side::Front).shapes.len(), 4, "{n} sides");
        }
    }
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

#[test]
fn stl_and_obj_read_whatever_their_writers_habits() {
    let text = "solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 10 0 0\n\
                vertex 0 1e1 0\nendloop\nendfacet\nendsolid x\n";
    let count = |name: &str, bytes: &[u8]| Mesh::read(name, bytes).map(|m| m.triangles.len());
    for t in [
        text.to_owned(),
        text.to_uppercase(),
        text.replace("solid x", "Solid x"),
        format!("\u{feff}{text}"),
        text.replace('\n', "\r\n"),
    ] {
        assert_eq!(count("a.stl", t.as_bytes()), Ok(1), "{t:?}");
    }
    // Cut off partway through a facet.
    let two = text.replace("endsolid x\n", "facet normal 0 0 1\nouter loop\nvertex 5 5");
    assert!(
        count("a.stl", two.as_bytes())
            .unwrap_err()
            .contains("cut short")
    );
    // Binary: with more after its triangles, whatever its header says; and cut short.
    let mut binary = b"solid made by a program".to_vec();
    binary.resize(80, b' ');
    binary.extend(1u32.to_le_bytes());
    binary.extend([0; 12]);
    for x in [0.0f32, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0, 0.0] {
        binary.extend(x.to_le_bytes());
    }
    binary.extend([0; 2]);
    assert_eq!(count("a.stl", &binary), Ok(1));
    assert!(
        count("a.stl", &binary[..120])
            .unwrap_err()
            .contains("cut short")
    );
    binary.extend([0; 10]);
    assert_eq!(count("a.stl", &binary), Ok(1));
    let obj = "\u{feff}v 0 0 0\nv 10 0 0 # a corner\nv 0 10 0\nf 1 2 3 # the side\n";
    assert_eq!(count("a.obj", obj.as_bytes()), Ok(1));
}

#[test]
fn faces_of_many_sides_are_covered_exactly() {
    let area = |face: &[DVec2]| {
        let mut obj = String::new();
        let mut line = String::from("f");
        for (i, p) in face.iter().enumerate() {
            obj.push_str(&format!("v {} {} 0\n", p.x, p.y));
            line.push_str(&format!(" {}", i + 1));
        }
        let m = Mesh::read("a.obj", (obj + &line).as_bytes()).unwrap();
        let area = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| m.vertices[i as usize].truncate());
            (b - a).perp_dot(c - a) * 0.5
        };
        assert!(m.triangles.iter().all(|t| area(t) > -1e-9));
        m.triangles.iter().map(area).sum::<f64>()
    };
    for n in [4, 5, 7, 64, 255, 1000] {
        let ring =
            |r: f64| (0..n).map(move |i| DVec2::from_angle(TAU * f64::from(i) / f64::from(n)) * r);
        let whole = 50.0 * f64::from(n) * (TAU / f64::from(n)).sin();
        assert!(
            (area(&ring(10.0).collect::<Vec<_>>()) - whole).abs() < 1e-6,
            "{n}"
        );
    }
    // Points along straight sides, and a star.
    let mut square = Vec::new();
    for (a, b) in [
        ((0, 0), (9, 0)),
        ((9, 0), (9, 9)),
        ((9, 9), (0, 9)),
        ((0, 9), (0, 0)),
    ] {
        let at = |p: (i32, i32)| DVec2::new(p.0.into(), p.1.into());
        square.extend((0..9).map(|i| at(a).lerp(at(b), f64::from(i) / 9.0)));
    }
    assert!((area(&square) - 81.0).abs() < 1e-6);
    let star: Vec<DVec2> = (0..100)
        .map(|i| {
            DVec2::from_angle(TAU * f64::from(i) / 100.0) * if i % 2 == 0 { 10.0 } else { 6.0 }
        })
        .collect();
    let whole = 50.0 * 60.0 * (TAU / 100.0).sin();
    assert!((area(&star) - whole).abs() < 1e-6);
}

/// The target seen at `at` (from its middle) in the view from `side`.
fn pointed(mesh: &Mesh, o: &Options, side: Side, at: DVec2) -> Option<Target> {
    let set = views(mesh, o).unwrap();
    let v = set.views.iter().find(|v| v.side == side).unwrap();
    let faces = Faces::new(mesh);
    let seen = Seen::new(mesh, &faces, &set, set.size.max_element() / 200.0);
    seen.at(v.bounds.center() + at)
}

fn all_square() -> Options {
    let mut o = Options::new("m.stl");
    o.sides = Side::ALL.into_iter().filter(|s| !s.is_section()).collect();
    o
}

/// What the views draw, whichever way round: how many of each kind of curve, and how long the
/// lines are.
fn census(mesh: &Mesh, o: &Options) -> ([usize; 4], f64) {
    let set = views(mesh, o).unwrap();
    let mut n = [0; 4];
    let mut long = 0.0;
    for v in set.views.iter().filter(|v| v.side != Side::Isometric) {
        for (s, _) in &v.shapes {
            let kind = match s {
                Shape::Line { .. } => 0,
                Shape::Circle { .. } => 1,
                Shape::Arc { .. } => 2,
                _ => 3,
            };
            n[kind] += 1;
        }
        long += total(&v.shapes.iter().map(|s| s.0).collect::<Vec<_>>());
    }
    (n, long)
}

#[test]
fn quarter_turns_reach_every_way_round_and_keep_the_linework() {
    let mesh = part(include_bytes!("../testdata/bracket.stl"));
    let mut o = all_square();
    let (as_filed, length) = census(&mesh, &o);
    assert!(as_filed[1] > 0 && as_filed[3] == 0, "{as_filed:?}");
    let mut found = vec![Turn::NONE];
    let mut i = 0;
    while let Some(turn) = found.get(i).copied() {
        assert!(turn.is_square());
        o.turn = turn;
        let (n, long) = census(&mesh, &o);
        assert_eq!(n, as_filed, "{turn:?}");
        assert!((long - length).abs() < 1e-6 * length);
        for next in [
            turn.rolled(true),
            turn.rolled(false),
            turn.from_side(Side::Right),
        ] {
            if !found.contains(&next) {
                found.push(next);
            }
        }
        i += 1;
    }
    assert_eq!(found.len(), 24);
    assert_eq!(Turn::NONE.rolled(true).rolled(false), Turn::NONE);
    for side in Side::ALL {
        assert!(found.contains(&Turn::Y_UP.from_side(side)) || side == Side::Isometric);
    }
}

/// The new front is what that side's own view showed, the same way up.
#[test]
fn a_side_made_the_front_looks_as_its_view_did() {
    // Nothing alike about it from any side.
    let mut m = boxed(DVec3::ZERO, DVec3::new(30.0, 20.0, 10.0));
    let b = boxed(DVec3::new(2.0, 3.0, 10.0), DVec3::new(9.0, 8.0, 15.0));
    let first = m.vertices.len() as u32;
    m.vertices.extend(b.vertices);
    m.triangles
        .extend(b.triangles.iter().map(|t| t.map(|i| i + first)));
    let shown = |o: &Options, side: Side| {
        let set = views(&m, o).unwrap();
        let v = set.views.iter().find(|v| v.side == side).unwrap();
        let c = v.bounds.center();
        let mut s: Vec<String> = v
            .shapes
            .iter()
            .map(|(s, ink)| format!("{:?} {ink:?}", shifted(s, -c)))
            .map(|s| s.replace("-0.0,", "0.0,").replace("-0.0)", "0.0)"))
            .collect();
        s.sort();
        s
    };
    let o = all_square();
    for side in [Side::Top, Side::Right, Side::Left, Side::Bottom, Side::Back] {
        let mut turned = o.clone();
        turned.turn = o.turn.from_side(side);
        let (now, before) = (shown(&turned, Side::Front), shown(&o, side));
        assert_eq!(now, before, "{side:?}");
    }
    let mut turned = o.clone();
    turned.turn = o.turn.rolled(true);
    // The small box, up on the left, is up on the right and beside it.
    let set = views(&m, &turned).unwrap();
    assert_eq!(set.size, DVec3::new(15.0, 20.0, 30.0));
}

#[test]
fn a_face_is_pointed_at_where_it_is_seen() {
    let o = all_square();
    let m = boxed(DVec3::ZERO, DVec3::splat(20.0));
    for side in Side::ALL.into_iter().filter(|s| !s.is_section()) {
        let Some(t) = pointed(&m, &o, side, DVec2::new(1.0, 4.0)) else {
            panic!("{side:?}");
        };
        let is = if side == Side::Isometric {
            Side::Top
        } else {
            side
        };
        assert_eq!((t.view, t.side), (side, Some(is)));
    }
    for (x, is) in [(-5.0, Side::Front), (5.0, Side::Right)] {
        let t = pointed(&m, &o, Side::Isometric, DVec2::new(x, -5.0)).unwrap();
        assert_eq!(t.side, Some(is));
    }
    assert_eq!(pointed(&m, &o, Side::Front, DVec2::new(10.5, 0.0)), None);
    // Through the plate's hole there is nothing, and beside it the plate.
    assert_eq!(pointed(&plate(), &o, Side::Top, DVec2::ZERO), None);
    assert!(pointed(&plate(), &o, Side::Top, DVec2::new(16.0, 0.0)).is_some());
}

#[test]
fn a_round_face_is_the_side_it_is_seen_from() {
    for n in [24, 64, 256] {
        let m = shaft(&[(0.0, 10.0)], 30.0, n);
        let mut o = all_square();
        o.sides = BTreeSet::from([Side::Right, Side::Isometric, Side::Top]);
        let set = views(&m, &o).unwrap();
        let faces = Faces::new(&m);
        let seen = Seen::new(&m, &faces, &set, 0.1);
        let at = |side: Side, x: f64, y: f64| {
            let v = set.views.iter().find(|v| v.side == side).unwrap();
            seen.at(v.bounds.center() + DVec2::new(x, y)).unwrap()
        };
        // All of the wall is one thing to click, its far edges too.
        let wall = at(Side::Right, 0.3, 1.0);
        assert_eq!(wall.side, Some(Side::Right));
        assert_eq!(at(Side::Right, -9.8, 1.0), wall);
        let area: f64 = seen
            .shown(&wall)
            .iter()
            .map(|b| b.size().x * b.size().y)
            .sum();
        assert!((area - 600.0).abs() < 10.0, "{area}");
        assert_eq!(at(Side::Isometric, -5.0, 0.0).side, Some(Side::Front));
        assert_eq!(at(Side::Isometric, 5.0, 0.0).side, Some(Side::Right));
        assert_eq!(at(Side::Top, 1.0, 1.0).side, Some(Side::Top));
    }
}

/// `m` turned in its file by no simple angle about every axis.
fn askew(m: Mesh) -> Mesh {
    m.mapped(|v| {
        let (s, c) = 0.41f64.sin_cos();
        let v = DVec3::new(v.x * c - v.y * s, v.x * s + v.y * c, v.z);
        let (s, c) = 0.67f64.sin_cos();
        let v = DVec3::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c);
        let (s, c) = (-0.3f64).sin_cos();
        DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s) + DVec3::new(70.0, -9.0, 4.0)
    })
}

/// A part put in its file askew comes square with one click, on any face of it.
#[test]
fn a_slanted_face_comes_square_and_level() {
    let m = askew(boxed(DVec3::ZERO, DVec3::new(30.0, 20.0, 10.0)));
    let faces = Faces::new(&m);
    let mut o = all_square();
    let set = views(&m, &o).unwrap();
    let seen = Seen::new(&m, &faces, &set, 0.25);
    let mut fronts = BTreeSet::new();
    for v in &set.views {
        for (dx, dy) in [(0.0, 0.0), (9.0, 0.0), (-9.0, 0.0), (0.0, 9.0), (0.0, -9.0)] {
            let Some(t) = seen.at(v.bounds.center() + DVec2::new(dx, dy)) else {
                continue;
            };
            assert_eq!(t.side, None);
            o.turn = t.faced(&faces, &Turn::NONE);
            let set = views(&m, &o).unwrap();
            let mut size = set.size.to_array().map(|v| (v * 1e6).round() / 1e6);
            fronts.insert((size[1]) as u32);
            size.sort_by(f64::total_cmp);
            assert_eq!(size, [10.0, 20.0, 30.0]);
            for v in set.views.iter().filter(|v| v.side != Side::Isometric) {
                assert_eq!(v.shapes.len(), 4, "{:?}: {:?}", v.side, v.shapes);
            }
            // And is square to click from there on.
            let on = pointed(&m, &o, Side::Right, DVec2::ZERO).unwrap();
            assert_eq!(on.side, Some(Side::Right));
        }
    }
    assert_eq!(fronts, BTreeSet::from([10, 20, 30]), "every pair of faces");

    // Circles stay circles, though nothing about the turn is exact now.
    let m = askew(plate());
    let faces = Faces::new(&m);
    o.turn = Turn::NONE;
    let set = views(&m, &o).unwrap();
    let seen = Seen::new(&m, &faces, &set, 0.5);
    let most = seen
        .targets()
        .max_by(|a, b| {
            let area = |t: &Target| seen.shown(t).iter().map(|b| b.size().x).sum::<f64>();
            area(a).total_cmp(&area(b))
        })
        .unwrap();
    o.turn = most.faced(&faces, &Turn::NONE);
    let front = views(&m, &o).unwrap();
    let front = front.views.iter().find(|v| v.side == Side::Front).unwrap();
    let is_circle = |s: &&(Shape, Ink)| matches!(s.0, Shape::Circle { radius, .. } if (radius - 15.0).abs() < 1e-6);
    assert_eq!(front.shapes.len(), 5, "{:?}", front.shapes);
    assert_eq!(front.shapes.iter().filter(is_circle).count(), 1);
}

/// A sloping face of a part that is otherwise square stays the way up it was.
#[test]
fn a_slope_comes_round_the_way_up_it_was() {
    // A wedge: its slope looks to the front and up.
    let mut m = boxed(DVec3::ZERO, DVec3::new(30.0, 20.0, 20.0));
    for v in &mut m.vertices {
        if v.z > 0.0 && v.y == 0.0 {
            v.y = 12.0;
        }
    }
    let mut o = all_square();
    let t = pointed(&m, &o, Side::Front, DVec2::ZERO).unwrap();
    assert_eq!(t.side, None);
    o.turn = t.faced(&Faces::new(&m), &o.turn);
    let set = views(&m, &o).unwrap();
    let front = set.views.iter().find(|v| v.side == Side::Front).unwrap();
    let up = o.turn.apply(DVec3::Z);
    assert!(up.z > 0.8 && up.x.abs() < 1e-12, "{up}");
    // The slope at its true size, 30 by the hypotenuse of 12 and 20.
    let lines = of(front, Ink::Visible);
    let slope = 12f64.hypot(20.0);
    let tall = lines.iter().any(|s| {
        matches!(s, Shape::Line { a, b } if (a.x - b.x).abs() < 1e-9 && a.distance(*b) >= slope - 1e-6)
    });
    assert!(tall, "{lines:?}");
}

/// The same with a real part and the rounding of its file: turned square again by one click, it
/// draws what it drew before it was put askew.
#[test]
fn a_part_filed_askew_draws_the_same_once_its_front_is_clicked() {
    let square = part(include_bytes!("../testdata/bracket.stl"));
    let round = |v: DVec3| v.as_vec3().as_dvec3();
    let m = askew(square.clone()).mapped(round);
    let mut o = all_square();
    let (as_filed, length) = census(&square, &o);
    let faces = Faces::new(&m);
    let set = views(&m, &o).unwrap();
    let seen = Seen::new(&m, &faces, &set, 0.5);
    let mut slanted = 0;
    let in_view = |t: &&Target| t.view == Side::Isometric && t.side.is_none();
    for t in seen.targets().filter(in_view) {
        o.turn = t.faced(&faces, &Turn::NONE);
        let mut size = views(&m, &o).unwrap().size.to_array().map(f64::round);
        size.sort_by(f64::total_cmp);
        if size != [80.0, 103.0, 120.0] {
            // (The rib's slope, the one that isn't square to the rest.)
            slanted += 1;
            continue;
        }
        let (n, long) = census(&m, &o);
        assert_eq!(n, as_filed, "{t:?}");
        assert!((long - length).abs() < 1e-3 * length, "{long} {length}");
    }
    assert_eq!(slanted, 1);
}

/// Looked at from an isometric view, in a picture 200 pixels across.
fn shot(mesh: &Mesh, faces: &Faces) -> (Solid, Lens, Shot) {
    let solid = Solid::new(mesh, faces);
    let lens = Lens {
        camera: Side::Isometric.camera(),
        px: 100.0 / solid.radius(),
        middle: DVec2::splat(100.0),
        size: [200, 200],
    };
    let shot = Shot::new(mesh, faces, &solid, &lens);
    (solid, lens, shot)
}

#[test]
fn a_box_in_3d_shows_three_faces_and_nine_edges() {
    let m = boxed(DVec3::ZERO, DVec3::splat(20.0));
    let faces = Faces::new(&m);
    let (solid, lens, shot) = shot(&m, &faces);
    let side = |x: f64, y: f64| {
        let face = shot.at(DVec2::new(x, y))?;
        faces.target(face, &Turn::NONE, lens.camera.toward).side
    };
    assert_eq!(side(100.0, 60.0), Some(Side::Top));
    assert_eq!(side(60.0, 120.0), Some(Side::Front));
    assert_eq!(side(140.0, 120.0), Some(Side::Right));
    assert_eq!(side(3.0, 3.0), None);
    // The three hidden edges aren't drawn, and the others are whole.
    let lines = shot.lines(&m, &solid, &lens);
    let long: f64 = lines
        .iter()
        .flat_map(|l| l.windows(2))
        .map(|w| w[0].distance(w[1]))
        .sum();
    assert_eq!(lines.len(), 9);
    let edge = 100.0 / (10.0 * 3f64.sqrt()) * 20.0 * (2.0f64 / 3.0).sqrt();
    assert!((long - 9.0 * edge).abs() < 12.0, "{long} {}", 9.0 * edge);
    // It is lit from above.
    let light = |x: usize, y: usize| shot.light[y * 200 + x];
    assert!(light(100, 60) > light(60, 120) && light(60, 120) > light(140, 120));
}

#[test]
fn a_round_wall_in_3d_is_smooth_with_an_outline_and_lights_up_by_sides() {
    let m = shaft(&[(0.0, 10.0)], 30.0, 32);
    let faces = Faces::new(&m);
    let (solid, lens, shot) = shot(&m, &faces);
    // No step from one facet to the next.
    let row: Vec<f32> = (0..200)
        .map(|x| 110 * 200 + x)
        .filter(|k| shot.faces[*k] != 0)
        .map(|k| shot.light[k])
        .collect();
    assert!(row.len() > 80);
    // (But at its very edges, where it turns away within a pixel or two.)
    let row = &row[6..row.len() - 6];
    assert!(
        row.windows(2).all(|w| (w[0] - w[1]).abs() < 0.03),
        "{row:?}"
    );
    // Its two rims (the far one half hidden) and the outline's two sides.
    let lines = shot.lines(&m, &solid, &lens);
    let upright = |l: &&[DVec2]| (l[0].x - l[1].x).abs() < 0.2;
    let sides: f64 = lines
        .iter()
        .flat_map(|l| l.windows(2))
        .filter(upright)
        .map(|w| w[0].distance(w[1]))
        .sum();
    assert!(lines.len() < 8, "each rim is one line: {}", lines.len());
    let tall = 30.0 * lens.px * (2.0f64 / 3.0).sqrt();
    assert!((sides - 2.0 * tall).abs() < 0.15 * tall, "{sides} {tall}");
    let at = |x: f64| {
        faces.target(
            shot.at(DVec2::new(x, 110.0)).unwrap(),
            &Turn::NONE,
            lens.camera.toward,
        )
    };
    assert_eq!(at(80.0).side, Some(Side::Front));
    assert_eq!(at(120.0).side, Some(Side::Right));
    let lit = faces.lit(&at(80.0), &Turn::NONE);
    assert!(lit.len() > 6 && lit.len() < 32, "{}", lit.len());
}

/// Nor does some small thing askew on it tip a part that stands square.
#[test]
fn a_detail_does_not_tip_a_part_over() {
    let mut m = boxed(DVec3::ZERO, DVec3::new(30.0, 20.0, 20.0));
    for v in &mut m.vertices {
        if v.z > 0.0 {
            v.z -= v.x * 0.3 + v.y * 0.4;
        }
    }
    let n = DVec3::new(0.3, 0.4, 1.0).normalize();
    let across = DVec3::new(0.8, -0.5, -0.04).normalize();
    let across = (across - n * across.dot(n)).normalize();
    for size in [0.0, 0.05, 2.0] {
        let mut m = m.clone();
        if size > 0.0 {
            let first = m.vertices.len() as u32;
            let on = DVec3::new(15.0, 10.0, 11.5);
            let b = boxed(DVec3::ZERO, DVec3::splat(size));
            let place = |v: &DVec3| on + across * v.x + n.cross(across) * v.y + n * v.z;
            m.vertices.extend(b.vertices.iter().map(place));
            m.triangles
                .extend(b.triangles.iter().map(|t| t.map(|i| i + first)));
        }
        let faces = Faces::new(&m);
        let set = views(&m, &all_square()).unwrap();
        let seen = Seen::new(&m, &faces, &set, 0.25);
        let top = set.views.iter().find(|v| v.side == Side::Top).unwrap();
        let t = seen
            .at(top.bounds.center() + DVec2::new(-9.0, 0.0))
            .unwrap();
        assert_eq!(t.side, None);
        let up = t.faced(&faces, &Turn::NONE).apply(DVec3::Z);
        assert!(up.x.abs() < 1e-9 && up.z > 0.0, "{size}: {up}");
    }
}
