use proptest::prelude::*;

use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn polygon(p: &[DVec2]) -> Vec<Shape> {
    (0..p.len())
        .map(|i| Shape::Line {
            a: p[i],
            b: p[(i + 1) % p.len()],
        })
        .collect()
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<Shape> {
    polygon(&[v(x, y), v(x + w, y), v(x + w, y + h), v(x, y + h)])
}

fn circle(x: f64, y: f64, radius: f64) -> Vec<Shape> {
    vec![Shape::Circle {
        center: v(x, y),
        radius,
    }]
}

fn ellipse(center: DVec2, major: DVec2, minor: f64) -> Vec<Shape> {
    vec![Shape::Ellipse {
        center,
        major,
        minor,
        start: 0.0,
        sweep: TAU,
    }]
}

/// A round blob of four Béziers, drawn to `r` along x and y and pulled about by `k`.
fn blob(at: DVec2, r: f64, k: [f64; 4]) -> Vec<Shape> {
    let p = [v(r, 0.0), v(0.0, r), v(-r, 0.0), v(0.0, -r)];
    (0..4)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % 4]);
            Shape::Bezier {
                p: [
                    at + a,
                    at + a + a.perp() * k[i],
                    at + b - b.perp() * k[(i + 1) % 4],
                    at + b,
                ],
            }
        })
        .collect()
}

/// Every piece runs between its points, end to end round each ring, no ring meets itself,
/// none is a sliver, and the areas say what their curves enclose. `shapes` are what it was
/// made of: how near an end comes to its point is told by their size, which may be well over
/// the result's.
fn check(c: &Combined, shapes: &[Vec<Shape>]) {
    let size = c
        .points
        .iter()
        .fold(1.0f64, |m, p| m.max(p.abs().max_element()));
    // (What [`combine`] holds its own result to.)
    let near = Input::new(shapes).unwrap().snap * SNAPS[2];
    for a in &c.areas {
        for (ring, sign) in
            std::iter::once((&a.outer, 1.0)).chain(a.holes.iter().map(|h| (h, -1.0)))
        {
            let n = ring.pieces.len();
            assert!(n > 0);
            let mut seen = std::collections::HashSet::new();
            for (i, p) in ring.pieces.iter().enumerate() {
                assert_eq!(p.to, ring.pieces[(i + 1) % n].from, "{ring:?}");
                assert!(seen.insert(p.from), "a ring meets itself: {ring:?}");
                let end = end_of(&p.shape);
                let (s, e) = (p.shape.point_at(0.0), p.shape.point_at(end));
                let (s, e) = if p.reversed { (e, s) } else { (s, e) };
                if p.shape.is_closed() {
                    // (A whole circle: its point is anywhere on it.)
                    assert!(p.from == p.to && n == 1);
                    assert!(distance(&p.shape, c.points[p.from]) <= near);
                } else {
                    assert!(p.from != p.to || p.whole, "{p:?}");
                    assert!(s.distance(c.points[p.from]) <= near, "{p:?}");
                    assert!(e.distance(c.points[p.to]) <= near, "{p:?}");
                }
                assert!(p.shape.length() > 0.0);
            }
            assert!(ring.area > 0.0);
            // Its area, from chords.
            let mut poly = Vec::new();
            for p in &ring.pieces {
                let mut pts = p.shape.flatten(1e-5 * size.min(100.0));
                if p.reversed {
                    pts.reverse();
                }
                pts.pop();
                poly.extend(pts);
            }
            let signed = drift_core::polygon::area(&poly) * sign;
            assert!(
                (signed - ring.area).abs() <= 1e-3 * size * size.min(100.0),
                "{signed} {}",
                ring.area
            );
        }
        let holes: f64 = a.holes.iter().map(|h| h.area).sum();
        assert!((a.outer.area - holes - a.area).abs() <= 1e-9 * size * size);
        // (Not of a strip finer than the polygons this tells by.)
        let round: f64 = a.outer.pieces.iter().map(|p| p.shape.length()).sum();
        if a.area > 1e-2 * round {
            assert!(within(a, a.inside), "{:?} isn't inside", a.inside);
        }
    }
}

fn within(a: &Area, p: DVec2) -> bool {
    let inside = |r: &Ring| {
        let mut poly = Vec::new();
        for q in &r.pieces {
            let mut pts = q.shape.flatten(1e-4);
            if q.reversed {
                pts.reverse();
            }
            pts.pop();
            poly.extend(pts);
        }
        drift_core::polygon::winding(&poly, p) != 0
    };
    inside(&a.outer) && !a.holes.iter().any(inside)
}

fn total(c: &Result<Combined, Refusal>) -> f64 {
    c.as_ref()
        .map_or(0.0, |c| c.areas.iter().map(|a| a.area).sum())
}

fn done(shapes: &[Vec<Shape>], op: Op) -> Combined {
    let c = combine(shapes, op).unwrap_or_else(|e| panic!("{op:?}: {e:?}"));
    check(&c, shapes);
    c
}

/// How many lines, arcs, circles, ellipses and Béziers, in all.
fn kinds(c: &Combined) -> [usize; 5] {
    let mut n = [0; 5];
    for p in c
        .areas
        .iter()
        .flat_map(|a| std::iter::once(&a.outer).chain(&a.holes))
        .flat_map(|r| &r.pieces)
    {
        n[match p.shape {
            Shape::Line { .. } => 0,
            Shape::Arc { .. } => 1,
            Shape::Circle { .. } => 2,
            Shape::Ellipse { .. } => 3,
            Shape::Bezier { .. } => 4,
            Shape::Point(_) => panic!("a point"),
        }] += 1;
    }
    n
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

#[test]
fn a_rectangle_and_a_circle_on_its_corner() {
    let shapes = [rect(0.0, 0.0, 40.0, 20.0), circle(40.0, 20.0, 10.0)];
    let quarter = PI * 100.0 / 4.0;
    let add = done(&shapes, Op::Add);
    assert_eq!(add.areas.len(), 1);
    assert_eq!(kinds(&add), [4, 1, 0, 0, 0]);
    assert!(close(add.areas[0].area, 800.0 + 3.0 * quarter));
    // The two sides the circle doesn't reach are the rectangle's own.
    let whole = add.areas[0].outer.pieces.iter().filter(|p| p.whole).count();
    assert_eq!(whole, 2);
    let cut = done(&shapes, Op::Subtract);
    assert_eq!(kinds(&cut), [4, 1, 0, 0, 0]);
    assert!(close(cut.areas[0].area, 800.0 - quarter));
    let both = done(&shapes, Op::Intersect);
    assert_eq!(kinds(&both), [2, 1, 0, 0, 0]);
    assert!(close(both.areas[0].area, quarter));
    let parts = done(&shapes, Op::Divide);
    assert_eq!(parts.areas.len(), 3);
    assert!(close(
        parts.areas.iter().map(|a| a.area).sum(),
        800.0 + 3.0 * quarter
    ));
    // The arcs are of the circle itself.
    for p in &add.areas[0].outer.pieces {
        if let Shape::Arc { center, radius, .. } = p.shape {
            assert_eq!((center, radius), (v(40.0, 20.0), 10.0));
            assert_eq!((p.source, p.whole), (Some((1, 0)), false));
        }
    }
}

#[test]
fn a_circle_across_a_side_makes_two_pieces_or_one() {
    // A bar right across: subtracting parts the rectangle in two.
    let shapes = [rect(0.0, 0.0, 40.0, 20.0), rect(15.0, -5.0, 10.0, 30.0)];
    let cut = done(&shapes, Op::Subtract);
    assert_eq!(cut.areas.len(), 2);
    assert_eq!(kinds(&cut), [8, 0, 0, 0, 0]);
    assert_eq!(done(&shapes, Op::Add).areas[0].outer.pieces.len(), 12);
    assert_eq!(done(&shapes, Op::Divide).areas.len(), 5);
}

#[test]
fn one_inside_another() {
    let shapes = [rect(0.0, 0.0, 40.0, 20.0), circle(20.0, 10.0, 5.0)];
    let add = done(&shapes, Op::Add);
    assert_eq!(kinds(&add), [4, 0, 0, 0, 0]);
    let cut = done(&shapes, Op::Subtract);
    assert_eq!((cut.areas.len(), cut.areas[0].holes.len()), (1, 1));
    assert_eq!(kinds(&cut), [4, 0, 1, 0, 0]);
    assert!(close(cut.areas[0].area, 800.0 - PI * 25.0));
    assert_eq!(kinds(&done(&shapes, Op::Intersect)), [0, 0, 1, 0, 0]);
    let parts = done(&shapes, Op::Divide);
    assert_eq!(parts.areas.len(), 2);
    // The other way round there is nothing left.
    let [r, c] = shapes;
    assert_eq!(combine(&[c, r], Op::Subtract), Err(Refusal::Empty));
}

#[test]
fn shapes_with_holes() {
    let mut ring = rect(0.0, 0.0, 40.0, 40.0);
    ring.extend(circle(20.0, 20.0, 10.0));
    let bar = rect(18.0, -10.0, 4.0, 60.0);
    let shapes = [ring.clone(), bar];
    let area = 1600.0 - PI * 100.0;
    let both = done(&shapes, Op::Intersect);
    assert_eq!(both.areas.len(), 2, "the bar above and below the hole");
    let cut = done(&shapes, Op::Subtract);
    assert_eq!(cut.areas.len(), 2);
    assert!(cut.areas.iter().all(|a| a.holes.is_empty()));
    assert!(close(total(&Ok(cut)) + total(&Ok(both)), area));
    let add = done(&shapes, Op::Add);
    assert_eq!((add.areas.len(), add.areas[0].holes.len()), (1, 2));
    // A disc that just fills the hole: no hole, and no line where it was.
    let filled = done(&[ring.clone(), circle(20.0, 20.0, 10.0)], Op::Add);
    assert_eq!(kinds(&filled), [4, 0, 0, 0, 0]);
    assert_eq!(
        combine(&[ring.clone(), circle(20.0, 20.0, 5.0)], Op::Intersect),
        Err(Refusal::Apart),
        "a disc in the hole touches nothing"
    );
    let inside = done(
        &[ring, circle(20.0, 20.0, 5.0), rect(-5.0, 0.0, 10.0, 5.0)],
        Op::Add,
    );
    assert_eq!(inside.areas.len(), 2, "an island in the hole");
}

#[test]
fn shared_edges_run_on_as_one() {
    // Side by side, the same height: one rectangle.
    let shapes = [rect(0.0, 0.0, 10.0, 10.0), rect(10.0, 0.0, 10.0, 10.0)];
    let add = done(&shapes, Op::Add);
    assert_eq!(kinds(&add), [4, 0, 0, 0, 0]);
    assert_eq!(combine(&shapes, Op::Subtract), Err(Refusal::Apart));
    assert_eq!(combine(&shapes, Op::Intersect), Err(Refusal::Apart));
    assert_eq!(combine(&shapes, Op::Divide), Err(Refusal::Apart));
    // Partly along each other, and overlapping along two sides.
    let step = done(
        &[rect(0.0, 0.0, 10.0, 10.0), rect(10.0, 4.0, 5.0, 20.0)],
        Op::Add,
    );
    assert_eq!(kinds(&step), [8, 0, 0, 0, 0]);
    let inset = [rect(0.0, 0.0, 10.0, 10.0), rect(0.0, 0.0, 4.0, 6.0)];
    assert_eq!(kinds(&done(&inset, Op::Subtract)), [6, 0, 0, 0, 0]);
    assert_eq!(kinds(&done(&inset, Op::Intersect)), [4, 0, 0, 0, 0]);
    assert_eq!(kinds(&done(&inset, Op::Add)), [4, 0, 0, 0, 0]);
    // Halves of one disc: a circle again.
    let half = |start: f64| {
        let arc = Shape::Arc {
            center: v(3.0, 4.0),
            radius: 5.0,
            start,
            sweep: PI,
        };
        vec![
            arc,
            Shape::Line {
                a: arc.point_at(PI),
                b: arc.point_at(0.0),
            },
        ]
    };
    let disc = done(&[half(0.0), half(PI)], Op::Add);
    assert_eq!(kinds(&disc), [0, 0, 1, 0, 0]);
}

#[test]
fn a_corner_drawn_on_a_straight_side_stays() {
    // The bottom's lower side is two lines: they stay two.
    let p = [
        v(0.0, 0.0),
        v(5.0, 0.0),
        v(10.0, 0.0),
        v(10.0, 10.0),
        v(0.0, 10.0),
    ];
    let add = done(&[polygon(&p), rect(8.0, 5.0, 10.0, 2.0)], Op::Add);
    assert_eq!(kinds(&add), [9, 0, 0, 0, 0]);
}

#[test]
fn touching_shapes() {
    // At a corner: nothing to add.
    let corner = [rect(0.0, 0.0, 10.0, 10.0), rect(10.0, 10.0, 5.0, 5.0)];
    for op in [Op::Add, Op::Subtract, Op::Intersect, Op::Divide] {
        assert_eq!(combine(&corner, op), Err(Refusal::Apart), "{op:?}");
    }
    // A circle outside, touching a side.
    let side = [rect(0.0, 0.0, 10.0, 10.0), circle(15.0, 5.0, 5.0)];
    assert_eq!(combine(&side, Op::Add), Err(Refusal::Apart));
    // The circle inscribed in a square: its corners are left, four areas.
    let inscribed = [rect(0.0, 0.0, 10.0, 10.0), circle(5.0, 5.0, 5.0)];
    let corners = done(&inscribed, Op::Subtract);
    assert_eq!(corners.areas.len(), 4);
    assert_eq!(kinds(&corners), [8, 4, 0, 0, 0]);
    assert!(close(total(&Ok(corners)), 100.0 - 25.0 * PI));
    assert_eq!(kinds(&done(&inscribed, Op::Intersect)), [0, 0, 1, 0, 0]);
    assert_eq!(kinds(&done(&inscribed, Op::Add)), [4, 0, 0, 0, 0]);
    // A circle touching one side from inside: one hole that touches the outline.
    let one = done(
        &[rect(0.0, 0.0, 20.0, 10.0), circle(5.0, 4.0, 4.0)],
        Op::Subtract,
    );
    assert_eq!((one.areas.len(), one.areas[0].holes.len()), (1, 1));
    assert_eq!(kinds(&one), [4, 0, 1, 0, 0]);
    // Circles touching inside each other.
    let moon = done(
        &[circle(0.0, 0.0, 10.0), circle(4.0, 0.0, 6.0)],
        Op::Subtract,
    );
    assert_eq!(kinds(&moon), [0, 0, 2, 0, 0]);
}

#[test]
fn identical_shapes() {
    let blob = blob(v(3.0, 2.0), 10.0, [0.5, 0.6, 0.4, 0.7]);
    for shape in [
        rect(0.0, 0.0, 10.0, 5.0),
        circle(1.0, 2.0, 3.0),
        ellipse(v(1.0, 2.0), v(6.0, 2.0), 3.0),
        blob,
    ] {
        let two = [shape.clone(), shape.clone()];
        for op in [Op::Add, Op::Intersect, Op::Divide] {
            let c = done(&two, op);
            assert_eq!(c.areas.len(), 1);
            let ring = &c.areas[0].outer;
            assert_eq!(ring.pieces.len(), shape.len());
            assert!(ring.pieces.iter().all(|p| p.whole && p.operand == 0));
        }
        assert_eq!(combine(&two, Op::Subtract), Err(Refusal::Empty));
    }
}

#[test]
fn apart_and_open() {
    let far = [rect(0.0, 0.0, 10.0, 10.0), rect(30.0, 0.0, 10.0, 10.0)];
    for op in [Op::Add, Op::Subtract, Op::Intersect, Op::Divide] {
        assert_eq!(combine(&far, op), Err(Refusal::Apart), "{op:?}");
    }
    let mut open = rect(5.0, 5.0, 10.0, 10.0);
    open.pop();
    assert_eq!(
        combine(&[rect(0.0, 0.0, 10.0, 10.0), open], Op::Add),
        Err(Refusal::Open(1))
    );
    let bad = circle(f64::NAN, 0.0, 1.0);
    assert_eq!(
        combine(&[bad, circle(0.0, 0.0, 1.0)], Op::Add),
        Err(Refusal::Unclear)
    );
}

#[test]
fn ellipses_and_pen_curves_stay_what_they_are() {
    let shapes = [
        rect(0.0, 0.0, 40.0, 20.0),
        ellipse(v(40.0, 10.0), v(8.0, 0.0), 5.0),
    ];
    let half = PI * 40.0 / 2.0;
    let add = done(&shapes, Op::Add);
    assert_eq!(kinds(&add), [5, 0, 0, 1, 0]);
    assert!((add.areas[0].area - 800.0 - half).abs() < 1e-6);
    let b = blob(v(40.0, 10.0), 6.0, [0.55; 4]);
    let shapes = [rect(0.0, 0.0, 40.0, 20.0), b.clone()];
    let cut = done(&shapes, Op::Subtract);
    // Cut where its own joints are, on the side: two whole Béziers.
    assert_eq!(kinds(&cut), [5, 0, 0, 0, 2]);
    assert!(cut.areas[0].outer.pieces.iter().filter(|p| p.whole).count() >= 5);
    let shapes = [b, blob(v(43.0, 12.0), 6.0, [0.4, 0.7, 0.5, 0.6])];
    let [a, b, c, d] = [Op::Add, Op::Subtract, Op::Intersect, Op::Divide].map(|op| {
        let c = done(&shapes, op);
        assert_eq!(kinds(&c)[..4], [0; 4]);
        total(&Ok(c))
    });
    assert!((a - d).abs() < 1e-5 && b + c < a);
}

#[test]
fn an_ellipse_inscribed_in_a_rectangle() {
    let shapes = [
        rect(0.0, 0.0, 40.0, 20.0),
        ellipse(v(20.0, 10.0), v(20.0, 0.0), 10.0),
    ];
    let cut = done(&shapes, Op::Subtract);
    assert_eq!(cut.areas.len(), 4);
    assert!((total(&Ok(cut)) - (800.0 - PI * 200.0)).abs() < 1e-5);
}

#[test]
fn a_pen_curve_that_crosses_itself() {
    // A single curve with a loop, closed by a line: its loop and what is under it.
    let p = [v(0.0, 0.0), v(30.0, 30.0), v(-20.0, 30.0), v(10.0, 0.0)];
    assert!(self_crossing(&p).is_some());
    let shape = vec![Shape::Bezier { p }, Shape::Line { a: p[3], b: p[0] }];
    let c = done(&[shape, rect(-50.0, -50.0, 100.0, 100.0)], Op::Intersect);
    assert_eq!(c.areas.len(), 2);
}

#[test]
fn far_out_tiny_and_huge() {
    for (at, size) in [
        (v(0.0, 0.0), 1.0),
        (v(1.0e6, -3.0e6), 1.0),
        (v(0.0, 0.0), 1.0e-4),
        (v(0.0, 0.0), 1.0e7),
        (v(5.0e7, 2.0e7), 1.0e5),
    ] {
        let r = rect(at.x, at.y, 40.0 * size, 20.0 * size);
        let c = circle(at.x + 40.0 * size, at.y + 20.0 * size, 10.0 * size);
        let shapes = [r, c];
        let quarter = PI * 25.0;
        for (op, want, n) in [
            (Op::Add, 800.0 + 3.0 * quarter, [4, 1, 0, 0, 0]),
            (Op::Subtract, 800.0 - quarter, [4, 1, 0, 0, 0]),
            (Op::Intersect, quarter, [2, 1, 0, 0, 0]),
        ] {
            let c = combine(&shapes, op).unwrap_or_else(|e| panic!("{op:?} at {at}: {e:?}"));
            let ring = &c.areas[0].outer;
            assert_eq!(kinds(&c), n, "{op:?} at {at}, size {size}");
            assert!(
                (ring.area / (size * size) - want).abs() < 1e-3,
                "{op:?} at {at}, size {size}: {}",
                ring.area / (size * size)
            );
        }
    }
}

/// A pie, and a half ellipse whose end touches the pie's arc where both run the same way: the
/// touch is found as well a few kilometres out.
#[test]
fn a_touch_at_an_end_far_out() {
    for off in [0.0, 1.0e5, 1.0e6, 3.0e6, 1.0e7] {
        let (c, e) = (v(off - 5.0, off), v(off + 5.0, off));
        let arc = Shape::Arc {
            center: c,
            radius: 10.0,
            start: 0.0,
            sweep: PI * 210.0 / 180.0,
        };
        let pie = vec![
            arc,
            Shape::Line {
                a: arc.point_at(PI * 210.0 / 180.0),
                b: c,
            },
            Shape::Line {
                a: c,
                b: arc.point_at(0.0),
            },
        ];
        let bow = Shape::Ellipse {
            center: e,
            major: v(20.0, 0.0),
            minor: 10.0,
            start: 0.0,
            sweep: PI,
        };
        let half = vec![
            bow,
            Shape::Line {
                a: bow.point_at(PI),
                b: bow.point_at(0.0),
            },
        ];
        let shapes = [pie, half];
        let (cut, both) = (done(&shapes, Op::Subtract), done(&shapes, Op::Intersect));
        let (cut, both) = (total(&Ok(cut)), total(&Ok(both)));
        let area = 50.0 * PI * 210.0 / 180.0;
        assert!(
            (cut + both - area).abs() < 1e-3,
            "{off} out: {cut} and {both}, of {area}"
        );
    }
}

#[test]
fn a_corner_a_hair_past_a_circle() {
    let at = 20.000_000_03;
    let square = polygon(&[
        v(at + 5.0, -10.0),
        v(at, -5.0),
        v(at - 5.0, -10.0),
        v(at, -15.0),
    ]);
    let both = done(&[square, circle(15.0, -10.0, 10.0)], Op::Intersect);
    assert!((both.areas[0].area - 50.0).abs() < 1e-5);
}

#[test]
fn which_outlines_keep_clear() {
    let r = rect(0.0, 0.0, 40.0, 20.0);
    assert!(clear_of_each_other(&[
        r.clone(),
        circle(10.0, 10.0, 5.0),
        circle(30.0, 10.0, 5.0)
    ]));
    assert!(clear_of_each_other(&[r.clone(), circle(60.0, 10.0, 5.0)]));
    assert!(clear_of_each_other(&[r.clone(), circle(10.0, 10.0, 10.0)]));
    assert!(!clear_of_each_other(&[r.clone(), circle(40.0, 10.0, 5.0)]));
    assert!(!clear_of_each_other(&[r.clone(), rect(0.0, 0.0, 5.0, 5.0)]));
}

/// Outlines of many sides (a traced pen drawing): every crossing found, none twice.
#[test]
fn many_sides() {
    let wave = |at: DVec2, n: usize| {
        let p: Vec<DVec2> = (0..n)
            .map(|k| {
                let turn = TAU * k as f64 / n as f64;
                at + DVec2::from_angle(turn) * (100.0 + 10.0 * (20.0 * turn).sin())
            })
            .collect();
        polygon(&p)
    };
    let shapes = [wave(v(0.0, 0.0), 600), wave(v(40.0, 7.0), 500)];
    let [add, cut, both] = [Op::Add, Op::Subtract, Op::Intersect].map(|op| done(&shapes, op));
    let back = done(&[shapes[1].clone(), shapes[0].clone()], Op::Subtract);
    let [add, cut, both, back] = [add, cut, both, back].map(|c| total(&Ok(c)));
    assert!((add - cut - both - back).abs() < 1e-6 * add);
}

/// The area an ellipse round the origin (`a` along x, `b` along y) shares with a circle centred
/// on its x axis, in strips along x.
fn shared_area(a: f64, b: f64, x: f64, r: f64) -> f64 {
    const STRIPS: usize = 40_000;
    let h = b.min(r);
    (0..STRIPS)
        .map(|k| {
            let y = h * (2.0 * (k as f64 + 0.5) / STRIPS as f64 - 1.0);
            let (e, c) = (a * (1.0 - y * y / (b * b)).sqrt(), (r * r - y * y).sqrt());
            (e.min(x + c) - (-e).max(x - c)).max(0.0) * 2.0 * h / STRIPS as f64
        })
        .sum()
}

/// A circle inside an ellipse's tip, touching it, about as curved as the tip is: they stay so
/// close there that the search for crossings says nothing, or says a touch many times over.
#[test]
fn a_circle_in_the_tip_of_an_ellipse() {
    for (a, b) in [(20.0, 10.0), (30.0, 12.0), (8.0, 7.0), (200.0, 60.0)] {
        for ratio in [0.8, 0.95, 0.99, 1.0, 1.01, 1.05, 1.2, 1.5] {
            let r = b * b / a * ratio;
            let common = shared_area(a, b, a - r, r);
            let (whole, disc) = (PI * a * b, PI * r * r);
            for (tip, turn) in [(1.0, 0.0), (-1.0, 0.0), (1.0, 0.4), (-1.0, 2.0)] {
                let x = DVec2::from_angle(turn);
                let c = x * (tip * (a - r));
                let e = ellipse(v(0.0, 0.0), x * a, b);
                let shapes = [e.clone(), circle(c.x, c.y, r)];
                let swapped = [shapes[1].clone(), e];
                for (shapes, op, want) in [
                    (&shapes, Op::Add, whole + disc - common),
                    (&shapes, Op::Subtract, whole - common),
                    (&shapes, Op::Intersect, common),
                    (&shapes, Op::Divide, whole + disc - common),
                    (&swapped, Op::Subtract, disc - common),
                ] {
                    let at = format!("{op:?} {a} x {b}, {ratio} at {tip}, turned {turn}");
                    let c = combine(shapes, op);
                    if let Ok(c) = &c {
                        check(c, shapes);
                    } else {
                        assert_eq!(c, Err(Refusal::Empty), "{at}");
                    }
                    let got = total(&c);
                    assert!((got - want).abs() < 1e-5 * whole, "{at}: {got}, not {want}");
                }
            }
        }
    }
}

/// The length of the shortest piece.
fn shortest(c: &Combined) -> f64 {
    c.areas
        .iter()
        .flat_map(|a| std::iter::once(&a.outer).chain(&a.holes))
        .flat_map(|r| &r.pieces)
        .map(|p| p.shape.length())
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn a_touch_is_one_place() {
    for (at, size) in [
        (v(0.0, 0.0), 1.0),
        (v(0.0, 0.0), 1e-3),
        (v(3.0e5, -2.0e5), 1.0),
    ] {
        for turn in [0.0, 0.3, 1.0, 2.5] {
            let x = DVec2::from_angle(turn) * size;
            let c = at - x * 10.0;
            let shapes = [
                ellipse(at, x * 20.0, 10.0 * size),
                circle(c.x, c.y, 10.0 * size),
            ];
            for op in [Op::Add, Op::Subtract, Op::Intersect, Op::Divide] {
                let short = shortest(&done(&shapes, op));
                assert!(
                    short > 0.1 * size,
                    "{op:?} at {at}, size {size}, turned {turn}: {short}"
                );
            }
        }
    }
}

/// Where the circle and a Bézier's joint touch, the touch is the joint.
#[test]
fn a_touch_beside_a_joint_is_the_joint() {
    let turn = DVec2::from_angle(0.7);
    let round = |s: &Shape| match *s {
        Shape::Bezier { p } => Shape::Bezier {
            p: p.map(|q| turn.rotate(q)),
        },
        other => other,
    };
    for k in [0.45, 0.55, 0.6] {
        let pen: Vec<Shape> = blob(v(0.0, 0.0), 15.0, [k; 4]).iter().map(round).collect();
        let c = turn * 10.0;
        let shapes = [pen, circle(c.x, c.y, 5.0)];
        for op in [Op::Add, Op::Subtract, Op::Intersect, Op::Divide] {
            let short = shortest(&done(&shapes, op));
            assert!(short > 0.1, "{op:?} {k}: {short}");
        }
    }
}

/// Two crossings close together, but with something between them, stay two.
#[test]
fn crossings_close_together_stay_two() {
    for (at, size) in [
        (v(0.0, 0.0), 1.0),
        (v(0.0, 0.0), 1e-3),
        (v(2.0e4, 7.0e4), 1.0),
    ] {
        // A box over the very tip of an ellipse, this deep.
        for deep in [1e-2, 1e-3, 3e-4] {
            let shapes = [
                ellipse(at, v(20.0, 0.0) * size, 10.0 * size),
                rect(
                    at.x + (20.0 - deep) * size,
                    at.y - 5.0 * size,
                    5.0 * size,
                    10.0 * size,
                ),
            ];
            let c = done(&shapes, Op::Subtract);
            assert_eq!(kinds(&c), [1, 0, 0, 1, 0], "{deep} at {at}, size {size}");
            let across = 2.0 * 10.0 * (1.0 - (1.0 - deep / 20.0f64).powi(2)).sqrt() * size;
            let cut = shortest(&c);
            assert!((cut - across).abs() < 1e-2 * across, "{cut}, not {across}");
        }
    }
}

/// The box right of `x` across an ellipse round the origin, and the area it cuts off there.
fn grazing(major: DVec2, minor: f64, deep: f64) -> ([Vec<Shape>; 2], f64) {
    let a = major.length();
    let side = major.perp() / a * minor;
    let half = major.x.hypot(side.x);
    let tip = (major.y * major.x + side.y * side.x) / half;
    let x = half - deep;
    let share = x / half;
    let shapes = [
        ellipse(v(0.0, 0.0), major, minor),
        rect(x, tip - 0.4 * a, 0.2 * a, 1.1 * a),
    ];
    let area = a * minor * (share.acos() - share * (1.0 - share * share).sqrt());
    (shapes, area)
}

/// Two crossings so close that the search for crossings finds one of them, or none.
#[test]
fn a_box_grazing_an_ellipse() {
    // As reported: a corner of the box's side among the ellipse's far reaches.
    let x = DVec2::from_angle(PI / 6.0);
    let shapes = [
        ellipse(v(0.0, 0.0), x * 1000.0, 400.0),
        rect(888.719_441_731_559, -500.0, 200.0, 1200.0),
        circle(0.0, 0.0, 50.0),
    ];
    let strip = total(&Ok(done(&shapes[..2], Op::Intersect)));
    assert!((strip - 0.9).abs() < 1e-3, "{strip}");
    let add = done(&shapes, Op::Add);
    assert_eq!(add.areas.len(), 1);
    let want = PI * 400_000.0 + 240_000.0 - strip;
    assert!((total(&Ok(add)) - want).abs() < 1e-3);
    for (a, b, deep) in [
        (450.0, 170.0, 0.1),
        (450.0, 170.0, 0.01),
        (100.0, 60.0, 0.01),
        (20.0, 10.0, 0.001),
    ] {
        for k in 0..50 {
            let major = DVec2::from_angle(0.1 + 0.027 * f64::from(k)) * a;
            let (shapes, want) = grazing(major, b, deep);
            let at = format!("{a} x {b}, {deep} deep, {k}");
            let both = total(&combine(&shapes, Op::Intersect));
            assert!(
                (both - want).abs() < 1e-3 * want,
                "{at}: {both}, not {want}"
            );
            let cut = done(&shapes, Op::Subtract);
            assert_eq!(kinds(&cut), [1, 0, 0, 1, 0], "{at}");
        }
    }
}

/// A short side across the bow of a long ellipse: both its ends lie along one of the chords
/// the ellipse is searched in, and so do both crossings.
#[test]
fn a_short_side_across_an_ellipse() {
    for turn in [0.0, 0.3, 0.77, 1.4] {
        let x = DVec2::from_angle(turn);
        let e = ellipse(v(0.0, 0.0), x * 1000.0, 1000.0);
        for middle in [0.0, 0.013, 0.027, 0.041] {
            // A box standing on the rim, its near side a little in at the middle only.
            let n = DVec2::from_angle(middle);
            let (p, along) = (n * (1000.0 - 5e-3), n.perp() * 6.0);
            let shapes = [
                e.clone(),
                polygon(&[
                    p - along,
                    p + n * 10.0 - along,
                    p + n * 10.0 + along,
                    p + along,
                ]),
            ];
            let share: f64 = 1.0 - 5e-6;
            let want = 1e6 * (share.acos() - share * (1.0 - share * share).sqrt());
            let both = total(&combine(&shapes, Op::Intersect));
            assert!(
                (both - want).abs() < 1e-3 * want,
                "{turn}, {middle}: {both}, not {want}"
            );
        }
    }
}

/// A pie of a thin ellipse whose sharp tip is over a box's corner: it crosses one side of the
/// box a hair from the corner and again a little on.
#[test]
fn a_tip_across_a_corner() {
    let center = v(-197.098_802_211_553_53, 68.220_002_936_809_98);
    let bow = Shape::Ellipse {
        center,
        major: v(25.789_827_037_835_803, 57.940_508_236_269_81),
        minor: 394.117_760_518_383_1,
        start: 1.150_557_998_735_912_7,
        sweep: 1.779_332_372_850_626,
    };
    let (from, to) = (bow.point_at(0.0), bow.point_at(end_of(&bow)));
    let pie = vec![
        bow,
        Shape::Line { a: to, b: center },
        Shape::Line { a: center, b: from },
    ];
    let side = polygon(&[
        v(-441.917_501_255_457_4, 122.939_937_416_712_98),
        v(-266.723_789_275_418_3, 16.957_076_330_876_93),
        v(-60.790_726_602_177_1, 357.372_284_030_575_3),
        v(-235.984_438_582_216_2, 463.355_145_116_411_34),
    ]);
    let shapes = [pie.clone(), side];
    let [add, cut, both, parts] =
        [Op::Add, Op::Subtract, Op::Intersect, Op::Divide].map(|op| total(&Ok(done(&shapes, op))));
    let whole = total(&combine(&[pie.clone(), pie], Op::Add));
    assert!((cut + both - whole).abs() < 1e-5);
    assert!((add - parts).abs() < 1e-5);
}

/// A side that crosses a pen curve twice right by its joint, the side's end farther on being
/// nearest to that joint.
#[test]
fn a_side_crossing_by_a_joint() {
    let c = v(247.514_370_368_946_63, -18.037_709_776_890_95);
    let mut ring = circle(c.x, c.y, 164.480_509_547_395_77);
    ring.extend(blob(c, 98.688_305_728_437_47, [0.55; 4]));
    let side = polygon(&[
        v(144.518_426_814_050_06, 331.927_106_718_367_8),
        v(153.598_656_027_873_8, -406.588_679_818_823_4),
        v(-311.397_095_751_390_7, -412.305_914_421_766_26),
        v(-320.477_324_965_214_4, 326.209_872_115_424_9),
    ]);
    let shapes = [ring.clone(), side];
    let [add, cut, both, parts] =
        [Op::Add, Op::Subtract, Op::Intersect, Op::Divide].map(|op| total(&Ok(done(&shapes, op))));
    let whole = total(&combine(&[ring.clone(), ring], Op::Add));
    assert!((cut + both - whole).abs() < 1e-6);
    assert!((add - parts).abs() < 1e-6);
}

/// Curves near each other that don't meet are told apart by their chords: nested outlines
/// ask for no closer look.
#[test]
fn nested_curves_are_told_apart_at_once() {
    let nested = |k: usize| {
        let r = 10.0 * k as f64;
        [
            ellipse(v(0.0, 0.0), v(r, 0.2 * r), 0.6 * r),
            blob(v(0.0, 0.0), r, [0.5523; 4]),
        ]
    };
    for (a, b) in (1..100).map(|k| (nested(k), nested(k + 1))) {
        for (a, b) in a.iter().zip(&b) {
            for (x, y) in a.iter().flat_map(|x| b.iter().map(move |y| (x, y))) {
                let near = Chords::new(x).near(&Chords::new(y), 1e-6, false);
                assert!(!near.contains(&true), "{x:?} and {y:?}");
            }
        }
    }
}

/// The chords a curve is taken in say how far off and how much turned it runs.
#[test]
fn chords_bound_their_curve() {
    let mut curves = vec![
        ellipse(v(3.0, 4.0), v(20.0, 5.0), 0.3)[0],
        ellipse(v(3.0, 4.0), v(2.0, 5.0), 30.0)[0],
        circle(1.0, 2.0, 30.0)[0],
        Shape::Ellipse {
            center: v(0.0, 0.0),
            major: v(9.0, 1.0),
            minor: 2.0,
            start: 1.0,
            sweep: 0.4,
        },
        Shape::Bezier {
            p: [v(0.0, 0.0), v(30.0, 30.0), v(-20.0, 30.0), v(10.0, 0.0)],
        },
    ];
    curves.extend(blob(v(1.0, 2.0), 10.0, [0.3, 0.7, 1.5, 0.1]));
    for c in curves {
        let chords = Chords::new(&c);
        let step = end_of(&c) / chords.fine.len() as f64;
        for (list, step) in [
            (&chords.fine, step),
            (&chords.coarse, step * Chords::EACH as f64),
        ] {
            for (k, chord) in list.iter().enumerate() {
                for f in [0.01, 0.2, 0.5, 0.8, 0.99] {
                    let t = step * (k as f64 + f);
                    let p = c.point_at(t.min(end_of(&c)));
                    assert!(
                        chord.off(p) <= chord.sag * (1.0 + 1e-6) + 1e-12,
                        "{c:?} {k}"
                    );
                    let way = c.point_at(t + 1e-6 * step) - c.point_at(t - 1e-6 * step);
                    let turn = way.angle_to(chord.way).abs();
                    assert!(
                        turn <= chord.turn * (1.0 + 1e-6) + 1e-4,
                        "{c:?} {k}: {turn}"
                    );
                }
            }
        }
    }
}

/// A half disc and a circle all but on its arc: along the stretch where they are taken as one,
/// the piece stays the curve it goes on as.
#[test]
fn a_piece_that_leaves_a_shared_stretch_is_the_curve_it_goes_on_as() {
    let arc = Shape::Arc {
        center: v(-518.557_482_104_924_6, 153.616_853_740_078_97),
        radius: 150.0,
        start: 0.3,
        sweep: PI,
    };
    let half = vec![
        arc,
        Shape::Line {
            a: arc.point_at(PI),
            b: arc.point_at(0.0),
        },
    ];
    let disc = circle(
        -519.962_324_977_480_3,
        153.082_644_370_104_22,
        151.499_997_228_588_43,
    );
    let shapes = [half, disc];
    for op in [Op::Add, Op::Subtract, Op::Intersect, Op::Divide] {
        match combine(&shapes, op) {
            Ok(c) => check(&c, &shapes),
            Err(e) => assert_eq!(e, Refusal::Empty, "{op:?}"),
        }
    }
}

/// An ellipse that all but touches a circle about it from inside, far from the origin beside
/// the touch: no nearer to it than the search leaves one, and that is near enough.
#[test]
fn an_all_but_touch_is_no_gap() {
    let shapes = [
        ellipse(
            v(-165.277_258_831_803_04, -141.790_621_597_964_45),
            v(-32.660_097_468_440_43, -244.301_279_164_009_7),
            208.943_767_840_589_71,
        ),
        circle(
            -400.013_475_295_706_14,
            -358.162_990_331_193_2,
            553.046_320_759_474_6,
        ),
    ];
    let disc = PI * 553.046_320_759_474_6f64.powi(2);
    for op in [Op::Add, Op::Divide] {
        let got = total(&combine(&shapes, op));
        assert!((got - disc).abs() < 1e-3, "{op:?}: {got}, not {disc}");
    }
}

/// Sides a file's six decimals put a hair apart are one: no strip as thin as that is left.
#[test]
fn sides_rounded_apart_are_one() {
    let notch = |d: f64| {
        let shapes = [
            rect(0.0, 0.0, 100.0, 100.0),
            rect(50.0, 50.0, 100.0, 50.0 - d),
        ];
        [Op::Add, Op::Subtract, Op::Intersect, Op::Divide].map(|op| done(&shapes, op))
    };
    for d in [0.0, 1e-8, 1e-7, 1e-6, -1e-6, 1.4e-6] {
        let [add, cut, both, parts] = notch(d);
        assert_eq!(kinds(&cut), [6, 0, 0, 0, 0], "{d}");
        assert_eq!(kinds(&both), [4, 0, 0, 0, 0], "{d}");
        assert_eq!(parts.areas.len(), 3, "{d}");
        assert!(shortest(&add) > 1.0, "{d}");
        assert!((total(&Ok(cut)) - 7500.0).abs() < 1e-3);
    }
    // One wider than that was drawn.
    for d in [1e-5, 1e-3] {
        let [_, cut, ..] = notch(d);
        assert_eq!(kinds(&cut), [8, 0, 0, 0, 0], "{d}");
        assert!((shortest(&cut) - d).abs() < 1e-8, "{d}");
    }
    // So was one as thin in a drawing as small.
    let small = [rect(0.0, 0.0, 0.1, 0.1), rect(0.05, 0.05, 0.1, 0.05 - 1e-6)];
    let cut = done(&small, Op::Subtract);
    assert_eq!(kinds(&cut), [8, 0, 0, 0, 0]);
    assert!((shortest(&cut) - 1e-6).abs() < 1e-9);
}

/// Small shapes a hair apart along a row: the hairs don't add up to ends that don't meet.
#[test]
fn a_row_of_small_shapes_rounded_apart_still_closes() {
    let shapes = [
        rect(10.000_001, 0.0, 5.0, 5.0),
        rect(-9.117e-7, 4.108e-7, 10.0, 5.0),
        ellipse(v(0.0, 0.0), v(2.0, 0.0), 2.0),
    ];
    let add = done(&shapes, Op::Add);
    assert!((total(&Ok(add)) - 75.0 - 3.0 * PI).abs() < 1e-4);
    for op in [Op::Subtract, Op::Intersect, Op::Divide] {
        if let Ok(c) = combine(&shapes, op) {
            check(&c, &shapes);
        }
    }
}

/// A corner a hair off an arc is joined to it, though the circle reaches farther than the
/// result does: the arc's end is off by more than 1e-7 of the result's size, and by no more
/// than the rounding it is taken for. (Found by `three_at_once_as_in_turn`.)
#[test]
fn a_corner_a_hair_off_an_arc_of_a_wider_circle_is_joined() {
    let shapes = [
        rect(-10.000_000_252_651_244, 9.999_999_032_442_586, 5.0, 5.0),
        circle(-10.000_000_700_297_928, 7.138_506_922_485_158e-7, 10.0),
    ];
    let add = done(&shapes, Op::Add);
    assert_eq!(kinds(&add), [4, 1, 0, 0, 0]);
    let arc = add.areas[0]
        .outer
        .pieces
        .iter()
        .find(|p| matches!(p.shape, Shape::Arc { .. }))
        .unwrap();
    let off = arc.shape.point_at(0.0).distance(add.points[arc.from]);
    assert!(off > 1.6e-6 && off <= ROUNDED, "{off}");
}

/// Turned, every corner is rounded its own way; arcs stay the circle they were.
#[test]
fn turned_sides_rounded_apart_are_one() {
    let written = |p: DVec2| (p * 1e6).round() / 1e6;
    for turn in 1..40 {
        let x = DVec2::from_angle(f64::from(turn) * 0.16);
        let turned = |p: &[(f64, f64)]| -> Vec<Shape> {
            let p: Vec<DVec2> = p.iter().map(|p| written(x.rotate(v(p.0, p.1)))).collect();
            polygon(&p)
        };
        let a = turned(&[(0.0, 0.0), (90.0, 0.0), (90.0, 60.0), (0.0, 60.0)]);
        let b = turned(&[(30.0, 20.0), (120.0, 20.0), (120.0, 60.0), (30.0, 60.0)]);
        let cut = done(&[a.clone(), b.clone()], Op::Subtract);
        assert_eq!(kinds(&cut), [6, 0, 0, 0, 0], "turned {turn}");
        assert_eq!(
            kinds(&done(&[a.clone(), b], Op::Intersect)),
            [4, 0, 0, 0, 0]
        );
        let c = written(x.rotate(v(45.0, 60.0)));
        let bite = done(&[a, circle(c.x, c.y, 20.0)], Op::Subtract);
        assert_eq!(kinds(&bite), [5, 1, 0, 0, 0], "turned {turn}");
        for p in &bite.areas[0].outer.pieces {
            if let Shape::Arc { center, radius, .. } = p.shape {
                assert_eq!((center, radius), (c, 20.0));
            }
        }
    }
}

/// Dividing goes over the edges once, however many parts there are: each edge is handed to
/// the part on either side of it and to no other.
#[test]
fn dividing_a_grid() {
    let shapes: Vec<Vec<Shape>> = (0..144)
        .map(|k| {
            rect(
                f64::from(k % 12) * 10.0,
                f64::from(k / 12) * 10.0,
                13.0,
                13.0,
            )
        })
        .collect();
    let input = Input::new(&shapes).unwrap();
    let plan = input.plan(input.snap).unwrap();
    let parts = plan.parts();
    // Each square's own part, where two overlap, and where four do.
    assert_eq!(parts.len(), 144 + 2 * 12 * 11 + 11 * 11);
    let handed: usize = parts.iter().map(Vec::len).sum();
    assert!(handed <= 2 * plan.edges.len());
    let divided = done(&shapes, Op::Divide);
    assert_eq!(divided.areas.len(), parts.len());
    assert!(close(total(&Ok(divided)), 123.0 * 123.0));
}

/// A shape: on a coarse grid, so sides and corners often fall together, or anywhere.
fn any_shape() -> impl Strategy<Value = Vec<Shape>> {
    let on_grid = (-4i32..5, -4i32..5, 1i32..6, 1i32..6);
    let free = (-20.0..20.0f64, -20.0..20.0f64, 2.0..20.0f64, 2.0..20.0f64);
    prop_oneof![
        on_grid.clone().prop_map(|(x, y, w, h)| {
            let [x, y, w, h] = [x, y, w, h].map(|n| f64::from(n) * 5.0);
            rect(x, y, w, h)
        }),
        on_grid.clone().prop_map(|(x, y, r, _)| {
            let [x, y, r] = [x, y, r].map(|n| f64::from(n) * 5.0);
            circle(x, y, r)
        }),
        // A square stood on its corner.
        on_grid.prop_map(|(x, y, r, _)| {
            let [x, y, r] = [x, y, r].map(|n| f64::from(n) * 5.0);
            polygon(&[v(x + r, y), v(x, y + r), v(x - r, y), v(x, y - r)])
        }),
        free.clone().prop_map(|(x, y, w, h)| rect(x, y, w, h)),
        free.clone().prop_map(|(x, y, r, _)| circle(x, y, r)),
        (free.clone(), 0.0..3.0f64).prop_map(|((x, y, a, b), turn)| ellipse(
            v(x, y),
            DVec2::from_angle(turn) * a,
            b
        )),
        (free, prop::array::uniform4(0.2..0.8f64))
            .prop_map(|((x, y, r, _), k)| { blob(v(x, y), r, k) }),
    ]
}

/// [`any_shape`], or one off its place by about the tolerance.
fn nudged_shape() -> impl Strategy<Value = Vec<Shape>> {
    let by = prop_oneof![
        3 => Just(0.0),
        1 => Just(1e-11),
        1 => Just(1e-9),
        1 => Just(3e-8),
        1 => Just(1e-6),
        1 => Just(1e-4),
    ];
    (any_shape(), by, 0.0..TAU).prop_map(|(shape, by, way)| {
        let d = DVec2::from_angle(way) * by;
        shape.iter().map(|s| moved(s, d)).collect()
    })
}

fn moved(s: &Shape, d: DVec2) -> Shape {
    match *s {
        Shape::Line { a, b } => Shape::Line { a: a + d, b: b + d },
        Shape::Circle { center, radius } => Shape::Circle {
            center: center + d,
            radius,
        },
        Shape::Ellipse {
            center,
            major,
            minor,
            start,
            sweep,
        } => Shape::Ellipse {
            center: center + d,
            major,
            minor,
            start,
            sweep,
        },
        Shape::Bezier { p } => Shape::Bezier {
            p: p.map(|q| q + d),
        },
        other => other,
    }
}

/// What two shapes make: areas add up, everything closes, and points are inside what they
/// should be.
fn adds_up(a: &[Shape], b: &[Shape], points: &[DVec2]) {
    let shapes = [a.to_vec(), b.to_vec()];
    let swapped = [b.to_vec(), a.to_vec()];
    let run = |s: &[Vec<Shape>], op| {
        let c = combine(s, op);
        assert!(
            !matches!(c, Err(Refusal::Open(_) | Refusal::Unclear)),
            "{op:?}: {c:?}"
        );
        if let Ok(c) = &c {
            check(c, s);
        }
        c
    };
    let alone = |s: &[Shape]| total(&combine(&[s.to_vec(), s.to_vec()], Op::Add));
    let (area_a, area_b) = (alone(a), alone(b));
    let [add, cut, both, parts] =
        [Op::Add, Op::Subtract, Op::Intersect, Op::Divide].map(|op| run(&shapes, op));
    let back = run(&swapped, Op::Subtract);
    let near = |x: f64, y: f64| (x - y).abs() <= 1e-5 * (area_a + area_b);
    let common = total(&both);
    if let Ok(add) = &add {
        let add = total(&Ok(add.clone()));
        assert!(
            near(add, area_a + area_b - common),
            "{add} {area_a} {area_b} {common}"
        );
        if parts.is_ok() {
            assert!(near(total(&parts), add));
        }
    } else {
        assert!(near(common, 0.0));
    }
    if cut != Err(Refusal::Apart) {
        assert!(
            near(total(&cut), area_a - common),
            "{} {area_a} {common}",
            total(&cut)
        );
        assert!(near(total(&back), area_b - common));
    }
    // Points, against the shapes as polygons.
    let poly = |s: &[Shape]| {
        let mut out: Vec<DVec2> = Vec::new();
        for c in s {
            let mut pts = c.flatten(1e-4);
            pts.pop();
            out.extend(pts);
        }
        out
    };
    let (pa, pb) = (poly(a), poly(b));
    for &p in points {
        if a.iter().chain(b).any(|c| distance(c, p) < 1e-3) {
            continue;
        }
        let (ia, ib) = (
            drift_core::polygon::winding(&pa, p) != 0,
            drift_core::polygon::winding(&pb, p) != 0,
        );
        let holds = |c: &Result<Combined, Refusal>| {
            c.as_ref()
                .is_ok_and(|c| c.areas.iter().any(|a| within(a, p)))
        };
        if add.is_ok() {
            assert_eq!(holds(&add), ia || ib, "add at {p}");
        }
        if cut != Err(Refusal::Apart) {
            assert_eq!(holds(&cut), ia && !ib, "subtract at {p}");
        }
        assert_eq!(holds(&both), ia && ib, "intersect at {p}");
    }
}

/// A circle touched in one place by two others, at points a hair over the snap apart across it
/// and at one place along it: it came whole, as one side of an outline of nine, between two
/// points. (From `three_at_once_as_in_turn`, on CI.)
#[test]
fn a_circle_touched_at_two_points_in_one_place() {
    let (x, y) = (-9.675353795049955e-12, -4.999999999997472);
    let (r, t) = (4.999999999990325, 5.000000000002528);
    let a = polygon(&[v(x, y), v(r, y), v(r, t), v(x, t)]);
    let b = polygon(&[
        v(20.0000000280494, 1.0641018195215167e-8),
        v(10.000000028049397, 10.000000010641019),
        v(2.8049398064291855e-8, 1.0641018195215167e-8),
        v(10.000000028049397, -9.999999989358981),
    ]);
    let shapes = [a, b, circle(-15.0, 0.0, 15.0)];
    let disc = PI * 225.0;
    let near = |x: f64, y: f64| (x - y).abs() <= 1e-5;
    // The rectangle and the square on its corner share a triangle of 25.
    let add = done(&shapes, Op::Add);
    assert_eq!(add.areas.len(), 2, "the disc only touches the rest");
    assert_eq!(kinds(&add), [7, 0, 1, 0, 0]);
    assert!(near(total(&Ok(add)), 50.0 + 200.0 - 25.0 + disc));
    let parts = done(&shapes, Op::Divide);
    assert_eq!(kinds(&parts)[1..], [0, 1, 0, 0]);
    assert!(near(total(&Ok(parts)), 50.0 + 200.0 - 25.0 + disc));
    let cut = done(&shapes, Op::Subtract);
    assert!(near(total(&Ok(cut)), 25.0));
    assert_eq!(combine(&shapes, Op::Intersect), Err(Refusal::Empty));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn areas_add_up(
        a in nudged_shape(),
        b in nudged_shape(),
        points in prop::collection::vec((-40.0..40.0f64, -40.0..40.0f64), 12),
    ) {
        let points: Vec<DVec2> = points.into_iter().map(|(x, y)| v(x, y)).collect();
        adds_up(&a, &b, &points);
    }

    /// Three shapes: each is worked with the others at once as one after another.
    #[test]
    fn three_at_once_as_in_turn(a in nudged_shape(), b in nudged_shape(), c in nudged_shape()) {
        let all = [a.clone(), b.clone(), c.clone()];
        let whole = |s: &[Shape]| total(&combine(&[s.to_vec(), s.to_vec()], Op::Add));
        let sum = |s: &[Vec<Shape>], op| {
            let c = combine(s, op);
            assert!(!matches!(c, Err(Refusal::Open(_) | Refusal::Unclear)), "{c:?}");
            if let Ok(c) = &c {
                check(c, s);
            }
            total(&c)
        };
        let (ab, ac, bc) = (
            sum(&[a.clone(), b.clone()], Op::Intersect),
            sum(&[a.clone(), c.clone()], Op::Intersect),
            sum(&[b.clone(), c.clone()], Op::Intersect),
        );
        let abc = sum(&all, Op::Intersect);
        let area = whole(&a) + whole(&b) + whole(&c);
        let near = |x: f64, y: f64| (x - y).abs() <= 1e-5 * area;
        if combine(&all, Op::Add) != Err(Refusal::Apart) {
            prop_assert!(near(sum(&all, Op::Add), area - ab - ac - bc + abc));
        }
        if combine(&all, Op::Subtract) != Err(Refusal::Apart) {
            prop_assert!(near(sum(&all, Op::Subtract), whole(&a) - ab - ac + abc));
        }
        if combine(&all, Op::Divide) != Err(Refusal::Apart) {
            prop_assert!(near(sum(&all, Op::Divide), area - ab - ac - bc + abc));
        }
    }
}
