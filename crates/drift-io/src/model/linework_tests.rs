//! The curves a view draws: edges, circles and outlines, each once.

use std::f64::consts::TAU;

use super::*;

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

/// How many lines, circles, arcs and ellipses are cut, then seen, then hidden.
type Curves = [[usize; 4]; 3];

/// A test file, and what each view of it draws.
type Expected<'a> = (&'a str, &'a [u8], [(Side, Curves); 10]);

fn curves(v: &Placed) -> Curves {
    let mut n = Curves::default();
    for (s, ink) in &v.shapes {
        let kind = match s {
            Shape::Line { .. } => 0,
            Shape::Circle { .. } => 1,
            Shape::Arc { .. } => 2,
            Shape::Ellipse { .. } => 3,
            Shape::Point(_) | Shape::Bezier { .. } => panic!("{s:?}"),
        };
        n[*ink as usize][kind] += 1;
    }
    n
}

/// What the test files draw in every view. A change to the linework shows here, in full.
#[test]
fn the_test_files_draw_the_same_curves_in_every_view() {
    use Side::*;
    let files: [Expected<'_>; 3] = [
        (
            "bracket",
            include_bytes!("../testdata/bracket.stl"),
            [
                (Front, [[0, 0, 0, 0], [9, 2, 0, 0], [10, 0, 0, 0]]),
                (Top, [[0, 0, 0, 0], [11, 8, 4, 0], [6, 0, 0, 0]]),
                (Right, [[0, 0, 0, 0], [12, 0, 0, 0], [12, 0, 0, 0]]),
                (Left, [[0, 0, 0, 0], [12, 0, 0, 0], [12, 0, 0, 0]]),
                (Bottom, [[0, 0, 0, 0], [4, 4, 4, 0], [11, 4, 0, 0]]),
                (Back, [[0, 0, 0, 0], [6, 2, 0, 0], [13, 0, 0, 0]]),
                (Isometric, [[0, 0, 0, 0], [21, 0, 0, 24], [0, 0, 0, 0]]),
                (SectionFront, [[8, 0, 0, 0], [5, 2, 0, 0], [0, 0, 0, 0]]),
                (SectionSide, [[17, 0, 0, 0], [2, 0, 0, 0], [0, 0, 0, 0]]),
                (SectionPlan, [[12, 0, 0, 0], [7, 8, 4, 0], [0, 0, 0, 0]]),
            ],
        ),
        (
            "crossed_bores",
            include_bytes!("../testdata/crossed_bores.stl"),
            [
                (Front, [[0, 0, 0, 0], [4, 1, 0, 0], [2, 0, 0, 0]]),
                (Top, [[0, 0, 0, 0], [4, 1, 0, 0], [4, 0, 0, 0]]),
                (Right, [[0, 0, 0, 0], [4, 0, 0, 0], [56, 0, 0, 0]]),
                (Left, [[0, 0, 0, 0], [4, 0, 0, 0], [56, 0, 0, 0]]),
                (Bottom, [[0, 0, 0, 0], [4, 1, 0, 0], [4, 0, 0, 0]]),
                (Back, [[0, 0, 0, 0], [4, 1, 0, 0], [2, 0, 0, 0]]),
                (Isometric, [[0, 0, 0, 0], [12, 0, 0, 2], [0, 0, 0, 0]]),
                (SectionFront, [[8, 0, 0, 0], [34, 0, 0, 0], [0, 0, 0, 0]]),
                (SectionSide, [[16, 0, 0, 0], [52, 0, 0, 0], [0, 0, 0, 0]]),
                (SectionPlan, [[14, 0, 2, 0], [2, 0, 2, 0], [0, 0, 0, 0]]),
            ],
        ),
        (
            "slanted_bore",
            include_bytes!("../testdata/slanted_bore.stl"),
            [
                (Front, [[0, 0, 0, 0], [4, 0, 0, 0], [2, 0, 0, 0]]),
                (Top, [[0, 0, 0, 0], [24, 0, 0, 0], [2, 0, 0, 0]]),
                (Right, [[0, 0, 0, 0], [4, 0, 0, 0], [26, 0, 0, 0]]),
                (Left, [[0, 0, 0, 0], [28, 0, 0, 0], [2, 0, 0, 0]]),
                (Bottom, [[0, 0, 0, 0], [4, 0, 0, 0], [22, 0, 0, 0]]),
                (Back, [[0, 0, 0, 0], [4, 0, 0, 0], [2, 0, 0, 0]]),
                (Isometric, [[0, 0, 0, 0], [30, 0, 0, 0], [0, 0, 0, 0]]),
                (SectionFront, [[20, 0, 0, 0], [1, 0, 0, 0], [0, 0, 0, 0]]),
                (SectionSide, [[20, 0, 0, 0], [1, 0, 0, 0], [0, 0, 0, 0]]),
                (SectionPlan, [[20, 0, 0, 0], [1, 0, 0, 0], [0, 0, 0, 0]]),
            ],
        ),
    ];
    for (name, bytes, expected) in files {
        let mesh = part(bytes);
        assert_eq!(expected.map(|(side, _)| side), Side::ALL);
        for (side, expected) in expected {
            assert_eq!(curves(&only(&mesh, side)), expected, "{name} {side:?}");
        }
    }
}
