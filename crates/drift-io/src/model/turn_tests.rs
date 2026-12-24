//! Which way round a model is, and turning it by a face pointed at.

use super::*;

/// The target seen at `at` (from its middle) in the view from `side`.
fn pointed(mesh: &Mesh, o: &Options, side: Side, at: DVec2) -> Option<Target> {
    let set = views(mesh, o).unwrap();
    let v = set.views.iter().find(|v| v.side == side).unwrap();
    let faces = Faces::new(mesh);
    let seen = Seen::new(mesh, &faces, &set, set.size.max_element() / 200.0);
    seen.at(v.bounds.center() + at)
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
