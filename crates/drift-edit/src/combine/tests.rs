use drift_core::{Constraint, FillKind, Layer, LayerId, LineWeight, Rgb};

use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A rectangle as the Rectangle tool draws one: four lines sharing corners, level and plumb,
/// recorded as a closed path.
fn rect(ed: &mut Editor, x: f64, y: f64, w: f64, h: f64) -> Vec<EntityId> {
    ed.doc.begin();
    let p = [v(x, y), v(x + w, y), v(x + w, y + h), v(x, y + h)].map(|p| ed.doc.add_point(p));
    let lines: Vec<EntityId> = (0..4)
        .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
        .collect();
    for (i, line) in lines.iter().copied().enumerate() {
        let c = if i % 2 == 0 {
            Constraint::Horizontal { line }
        } else {
            Constraint::Vertical { line }
        };
        ed.doc.add_constraint(c).unwrap();
    }
    ed.add_shape(&lines).unwrap();
    assert!(ed.commit("Rectangle"));
    lines
}

fn circle(ed: &mut Editor, x: f64, y: f64, r: f64) -> Vec<EntityId> {
    ed.doc.begin();
    let c = ed.doc.add_point(v(x, y));
    let c = ed.doc.add_circle(c, r).unwrap();
    ed.add_shape(&[c]).unwrap();
    assert!(ed.commit("Circle"));
    vec![c]
}

fn pick(ed: &mut Editor, shapes: &[&Vec<EntityId>]) {
    ed.selection = shapes.iter().flat_map(|s| s.iter().copied()).collect();
}

/// An editor whose new shapes aren't filled.
fn editor() -> Editor {
    let mut ed = Editor::default();
    ed.prefs.fill_new_shapes = false;
    ed
}

fn curves(ed: &Editor) -> Vec<(EntityId, Shape)> {
    ed.doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .map(|(id, _)| (id, ed.doc.shape(id).unwrap()))
        .collect()
}

/// How many lines, arcs and circles.
fn kinds(ed: &Editor) -> [usize; 3] {
    let mut n = [0; 3];
    for (_, s) in curves(ed) {
        n[match s {
            Shape::Line { .. } => 0,
            Shape::Arc { .. } => 1,
            Shape::Circle { .. } => 2,
            _ => panic!("{s:?}"),
        }] += 1;
    }
    n
}

/// The areas of the result, and that each of its shapes is a closed path of its own whose
/// curves meet at shared points, none of them a sliver.
fn check(ed: &Editor) -> f64 {
    let mut points: HashSet<EntityId> = HashSet::new();
    let mut area = 0.0;
    let mut in_paths = 0;
    for (id, path) in ed.doc.paths() {
        assert!(path.closed);
        in_paths += path.curves.len();
        let ends: Vec<EntityId> = path
            .curves
            .iter()
            .filter_map(|c| ed.doc.get(*c)?.kind.ends())
            .flatten()
            .collect();
        for p in &ends {
            assert_eq!(
                ends.iter().filter(|q| *q == p).count(),
                2,
                "{id} isn't closed"
            );
        }
        let own: HashSet<EntityId> = ends.into_iter().collect();
        assert!(points.is_disjoint(&own), "two shapes share a point");
        points.extend(own);
        for c in &path.curves {
            assert!(ed.doc.shape(*c).unwrap().length() > 1e-3, "a sliver");
        }
        let shapes: Vec<Shape> = path
            .curves
            .iter()
            .map(|c| ed.doc.shape(*c).unwrap())
            .collect();
        let regions = drift_geom::regions::regions(&shapes);
        assert_eq!(regions.len(), 1);
        area += regions[0].area;
    }
    assert_eq!(in_paths, curves(ed).len(), "a curve in no shape");
    area
}

/// Run `op`, check it is one undo step that undoes and redoes exactly, and give the report.
fn run(ed: &mut Editor, op: Op) -> Report {
    let before = ed.doc.clone();
    let steps = ed.history.undo_depth();
    let report = ed
        .combine_shapes(op)
        .unwrap_or_else(|e| panic!("{op:?}: {e}"));
    assert_eq!(ed.history.undo_depth(), steps + 1);
    let after = ed.doc.clone();
    let picked = ed.selection.clone();
    assert!(!picked.is_empty() && picked.iter().all(|c| ed.doc.contains(*c)));
    assert!(ed.undo());
    assert_eq!(ed.doc, before);
    assert!(ed.redo());
    assert_eq!(ed.doc, after);
    ed.selection = picked;
    report
}

/// `op` is refused, saying `why`, and changes nothing.
fn refuses(ed: &mut Editor, op: Op, why: &str) {
    let before = ed.doc.clone();
    let steps = ed.history.undo_depth();
    let e = ed.combine_shapes(op).unwrap_err();
    assert!(e.contains(why), "{op:?}: {e}");
    assert_eq!((&ed.doc, ed.history.undo_depth()), (&before, steps));
    assert!(!ed.doc.in_transaction());
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * a.abs().max(1.0)
}

const QUARTER: f64 = std::f64::consts::PI * 25.0;

#[test]
fn a_rectangle_and_a_circle() {
    for (op, area, n) in [
        (Op::Add, 800.0 + 3.0 * QUARTER, [4, 1, 0]),
        (Op::Subtract, 800.0 - QUARTER, [4, 1, 0]),
        (Op::Intersect, QUARTER, [2, 1, 0]),
        (Op::Divide, 800.0 + 3.0 * QUARTER, [8, 3, 0]),
    ] {
        let mut ed = editor();
        let r = rect(&mut ed, 0.0, 0.0, 40.0, 20.0);
        let layer = ed.add_layer("Upper");
        ed.doc.set_current_layer(layer).unwrap();
        let c = circle(&mut ed, 40.0, 20.0, 10.0);
        assert_eq!(ed.doc.layer_of(c[0]).name, "Upper");
        let base = ed.doc.get(r[0]).unwrap().layer;
        pick(&mut ed, &[&r, &c]);
        let report = run(&mut ed, op);
        assert!(near(check(&ed), area), "{op:?}");
        assert_eq!(kinds(&ed), n, "{op:?}");
        // On the bottom shape's layer, points and all.
        for (id, e) in ed.doc.iter() {
            assert_eq!(e.layer, base, "{op:?}: {id}");
        }
        for (_, s) in curves(&ed) {
            if let Shape::Arc { center, radius, .. } = s {
                assert!(center.distance(v(40.0, 20.0)) < 1e-9 && (radius - 10.0).abs() < 1e-9);
            }
        }
        // The sides it didn't cut are the lines they were, still level and plumb.
        let kept = r.iter().filter(|l| ed.doc.contains(**l)).count();
        let want = if op == Op::Intersect { 0 } else { 2 };
        assert_eq!(kept, want, "{op:?}");
        assert_eq!(ed.doc.constraints().count(), want);
        assert_eq!((report.relations, report.dimensions), (4 - want, 0));
        let said = ed.out.info.clone().unwrap();
        assert!(
            said.contains(&format!("dropped {} relations", 4 - want)),
            "{said}"
        );
    }
}

#[test]
fn two_overlapping_rectangles() {
    for (op, area, lines) in [
        (Op::Add, 700.0, 8),
        (Op::Subtract, 300.0, 6),
        (Op::Intersect, 100.0, 4),
        (Op::Divide, 700.0, 16),
    ] {
        let mut ed = editor();
        let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
        let b = rect(&mut ed, 10.0, 10.0, 20.0, 20.0);
        pick(&mut ed, &[&a, &b]);
        run(&mut ed, op);
        assert!(near(check(&ed), area), "{op:?}");
        assert_eq!(kinds(&ed), [lines, 0, 0], "{op:?}");
    }
}

#[test]
fn a_hole_and_then_more() {
    // A disc in a plate: a hole, and the two are one shape from then on.
    let mut ed = editor();
    let plate = rect(&mut ed, 0.0, 0.0, 40.0, 40.0);
    let disc = circle(&mut ed, 20.0, 20.0, 10.0);
    pick(&mut ed, &[&plate, &disc]);
    let report = run(&mut ed, Op::Subtract);
    assert_eq!((report.areas, report.relations), (1, 0));
    assert_eq!(kinds(&ed), [4, 0, 1]);
    check(&ed);
    let ring: Vec<EntityId> = ed.selection.iter().copied().collect();
    assert_eq!(ed.doc.groups().count(), 1);
    assert_eq!(ed.can_combine(), Ok(()), "alone, the hole is a shape again");
    let start = ed.doc.clone();
    // (Divided: the plate's two halves, and the bar's parts over it, in the hole and past it.)
    for (op, areas, holes) in [
        (Op::Add, 1, 2),
        (Op::Subtract, 2, 0),
        (Op::Intersect, 2, 0),
        (Op::Divide, 7, 0),
    ] {
        let mut ed = editor();
        ed.doc = start.clone();
        ed.sync();
        let bar = rect(&mut ed, 18.0, -10.0, 4.0, 60.0);
        pick(&mut ed, &[&ring, &bar]);
        let report = run(&mut ed, op);
        assert_eq!(report.shapes, 2, "{op:?}");
        assert_eq!(report.areas, areas, "{op:?}");
        assert_eq!(ed.doc.paths().count(), areas + holes, "{op:?}");
        assert_eq!(ed.doc.groups().count(), usize::from(holes > 0), "{op:?}");
        check(&ed);
    }
    // Filling the hole.
    pick(&mut ed, &[&ring]);
    run(&mut ed, Op::Add);
    assert_eq!(kinds(&ed), [4, 0, 0]);
    assert_eq!(ed.doc.groups().count(), 0);
}

#[test]
fn the_bottom_is_the_one_drawn_beneath() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 40.0, 40.0);
    let b = circle(&mut ed, 20.0, 20.0, 5.0);
    // The disc sent to the back: cutting the plate out of it leaves nothing.
    ed.selection = b.iter().copied().collect();
    assert!(ed.arrange(crate::stack::Arrange::ToBack));
    pick(&mut ed, &[&a, &b]);
    refuses(&mut ed, Op::Subtract, "Nothing would be left");
    ed.selection = a.iter().copied().collect();
    assert!(ed.arrange(crate::stack::Arrange::ToBack));
    pick(&mut ed, &[&a, &b]);
    run(&mut ed, Op::Subtract);
    assert_eq!(kinds(&ed), [4, 0, 1]);
}

#[test]
fn the_look_is_the_bottom_shapes() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let b = rect(&mut ed, 10.0, 10.0, 20.0, 20.0);
    let look = drift_core::Appearance {
        color: Some(Rgb([200, 30, 30])),
        weight: Some(LineWeight(50)),
        ..Default::default()
    };
    ed.doc.begin();
    for l in &a {
        ed.doc.set_appearance(*l, look).unwrap();
    }
    assert!(ed.commit("Colour"));
    pick(&mut ed, &[&a, &b]);
    run(&mut ed, Op::Add);
    for (id, e) in ed.doc.iter().filter(|(_, e)| !e.kind.is_point()) {
        assert_eq!(e.appearance, look, "{id}");
    }
}

/// Fill the shape `curves` in red (or blue).
fn fill(ed: &mut Editor, curves: &[EntityId], color: [u8; 3]) -> FillId {
    let path = ed.doc.path_of(curves[0]).unwrap();
    let mut boundary = curves.to_vec();
    boundary.sort_unstable();
    let b = ed.doc.shape(curves[0]).unwrap().bounds().center();
    let mut f = Fill::new(boundary, b, FillKind::Solid);
    f.path = Some(path);
    f.color = Some(Rgb(color));
    ed.doc.begin();
    let id = ed.doc.add_fill(f);
    assert!(ed.commit("Fill"));
    id
}

#[test]
fn the_fill_is_the_bottom_shapes() {
    for (op, areas) in [
        (Op::Add, 1),
        (Op::Subtract, 1),
        (Op::Intersect, 1),
        (Op::Divide, 3),
    ] {
        let mut ed = editor();
        let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
        let red = fill(&mut ed, &a, [255, 0, 0]);
        let b = rect(&mut ed, 10.0, 10.0, 20.0, 20.0);
        fill(&mut ed, &b, [0, 0, 255]);
        pick(&mut ed, &[&a, &b]);
        run(&mut ed, op);
        let area = check(&ed);
        assert_eq!(ed.doc.fills().count(), areas, "{op:?}");
        assert!(ed.doc.fill(red).is_some(), "the same fill, on the result");
        assert!(
            ed.doc
                .fills()
                .all(|(_, f)| f.color == Some(Rgb([255, 0, 0])))
        );
        let shapes = ed.fill_shapes();
        assert!(shapes.values().all(|s| !s.lost));
        let filled: f64 = shapes.values().map(|s| s.region.area).sum();
        assert!(near(filled, area), "{op:?}: {filled} of {area}");
        assert_eq!(ed.selected_fills.len(), areas);
    }
    // With none on the bottom shape, the one on the other goes.
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let lower = ed.doc.get(a[0]).unwrap().layer;
    let layer = ed.add_layer("Upper");
    ed.doc.set_current_layer(layer).unwrap();
    let b = rect(&mut ed, 10.0, 10.0, 20.0, 20.0);
    fill(&mut ed, &b, [0, 0, 255]);
    pick(&mut ed, &[&a, &b]);
    run(&mut ed, Op::Add);
    assert_eq!(ed.doc.fills().count(), 0);
    for (id, e) in ed.doc.iter() {
        assert_eq!(e.layer, lower, "{id} {e:?}");
    }
}

#[test]
fn a_filled_plate_with_a_hole_keeps_its_fill_round_it() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 40.0, 40.0);
    fill(&mut ed, &a, [255, 0, 0]);
    let b = circle(&mut ed, 20.0, 20.0, 10.0);
    pick(&mut ed, &[&a, &b]);
    run(&mut ed, Op::Subtract);
    let shapes = ed.fill_shapes();
    let area: f64 = shapes.values().map(|s| s.region.area).sum();
    assert!(near(area, 1600.0 - 4.0 * QUARTER));
}

#[test]
fn areas_the_sketch_makes() {
    // Lines crossing like a #: the square in the middle, and a circle on its corner.
    let mut ed = editor();
    ed.doc.begin();
    let line = |ed: &mut Editor, a: DVec2, b: DVec2| {
        let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
        ed.doc.add_line(a, b).unwrap()
    };
    let hash = [
        line(&mut ed, v(0.0, 10.0), v(30.0, 10.0)),
        line(&mut ed, v(0.0, 20.0), v(30.0, 20.0)),
        line(&mut ed, v(10.0, 0.0), v(10.0, 30.0)),
        line(&mut ed, v(20.0, 0.0), v(20.0, 30.0)),
    ];
    assert!(ed.commit("Lines"));
    let c = circle(&mut ed, 20.0, 20.0, 5.0);
    ed.selected_region = Some(v(13.0, 13.0));
    pick(&mut ed, &[&c]);
    let quarter = QUARTER / 4.0;
    // (The circle cuts the square: the area picked is what is left of it, and they share
    // an arc.)
    let report = run(&mut ed, Op::Add);
    assert_eq!(report.areas, 1);
    // The lines run on past the area, so they stay.
    assert!(hash.iter().all(|l| ed.doc.contains(*l)));
    let shapes: Vec<Shape> = ed
        .selection
        .iter()
        .map(|c| ed.doc.shape(*c).unwrap())
        .collect();
    let made = drift_geom::regions::regions(&shapes);
    assert_eq!(made.len(), 1);
    assert!(near(made[0].area, 100.0 + 3.0 * quarter));
}

#[test]
fn two_area_fills_side_by_side() {
    // A rectangle with a line across it, each half filled on its own.
    let mut ed = editor();
    rect(&mut ed, 0.0, 0.0, 20.0, 10.0);
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(10.0, 0.0)),
        ed.doc.add_point(v(10.0, 10.0)),
    );
    ed.doc.add_line(a, b).unwrap();
    assert!(ed.commit("Line"));
    let one = ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let two = ed.add_fill_at(v(15.0, 5.0)).unwrap();
    assert_ne!(one, two);
    ed.selection.clear();
    ed.selected_fills = [one, two].into();
    run(&mut ed, Op::Add);
    assert_eq!(ed.selection.len(), 4);
    let shapes = ed.fill_shapes();
    assert_eq!(shapes.len(), 1);
    assert!(near(shapes.values().next().unwrap().region.area, 200.0));
}

/// Lines from corner to corner, sharing no points and no path.
fn lines(ed: &mut Editor, ends: &[(DVec2, DVec2)]) -> Vec<EntityId> {
    ed.doc.begin();
    let made = ends
        .iter()
        .map(|&(a, b)| {
            let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
            ed.doc.add_line(a, b).unwrap()
        })
        .collect();
    assert!(ed.commit("Lines"));
    made
}

#[test]
fn rooms_that_share_a_side_picked_by_their_curves() {
    // A rectangle, and three lines on its right side that make a second room of it.
    let rooms = |ed: &mut Editor| {
        let mut all = rect(ed, 0.0, 0.0, 20.0, 20.0);
        all.extend(lines(
            ed,
            &[
                (v(20.0, 0.0), v(40.0, 0.0)),
                (v(40.0, 0.0), v(40.0, 20.0)),
                (v(40.0, 20.0), v(20.0, 20.0)),
            ],
        ));
        all
    };
    let mut ed = editor();
    let all = rooms(&mut ed);
    pick(&mut ed, &[&all]);
    assert_eq!(ed.can_combine(), Ok(()));
    let report = run(&mut ed, Op::Add);
    assert_eq!((report.shapes, report.areas), (2, 1));
    assert_eq!(kinds(&ed), [4, 0, 0], "the side between them went");
    assert!(near(check(&ed), 800.0));
    // With a circle across that side: three shapes.
    for (op, area) in [
        (Op::Add, 800.0),
        (Op::Subtract, 400.0 - QUARTER),
        (Op::Divide, 800.0),
    ] {
        let mut ed = editor();
        let all = rooms(&mut ed);
        let c = circle(&mut ed, 20.0, 10.0, 5.0 * std::f64::consts::SQRT_2);
        pick(&mut ed, &[&all, &c]);
        let report = run(&mut ed, op);
        assert_eq!(report.shapes, 3, "{op:?}");
        assert!(near(check(&ed), area), "{op:?}: {}", check(&ed));
    }
    // One side short of closing, or one that runs on past the room: still not a shape.
    let mut ed = editor();
    let all = rooms(&mut ed);
    pick(&mut ed, &[&all[..6].to_vec()]);
    assert_eq!(ed.can_combine(), Err(NoCombine::Few));
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let l = lines(&mut ed, &[(v(10.0, 0.0), v(10.0, 30.0))]);
    let far = circle(&mut ed, 100.0, 0.0, 5.0);
    pick(&mut ed, &[&a, &l, &far]);
    refuses(&mut ed, Op::Add, "runs on past it");
}

#[test]
fn the_halves_of_a_rectangle_picked_by_their_curves() {
    // A line right across, its ends on the sides: the sides are cut, and none is left over.
    for filled in [false, true] {
        let mut ed = editor();
        let r = rect(&mut ed, 0.0, 0.0, 20.0, 10.0);
        let l = lines(&mut ed, &[(v(8.0, 0.0), v(8.0, 10.0))]);
        let c = circle(&mut ed, 4.0, 5.0, 2.0);
        let mut picks = BTreeSet::new();
        if filled {
            // Picked with their fills too, each is still one shape.
            ed.doc.begin();
            ed.doc.delete(c.clone());
            assert!(ed.commit("Delete"));
            picks.insert(ed.add_fill_at(v(4.0, 5.0)).unwrap());
            picks.insert(ed.add_fill_at(v(15.0, 5.0)).unwrap());
            pick(&mut ed, &[&r, &l]);
        } else {
            pick(&mut ed, &[&r, &l, &c]);
        }
        ed.selected_fills = picks;
        let report = run(&mut ed, Op::Add);
        assert_eq!(report.shapes, if filled { 2 } else { 3 });
        assert_eq!(kinds(&ed), [4, 0, 0]);
        assert!(near(check(&ed), 200.0));
        assert_eq!(ed.doc.fills().count(), usize::from(filled));
    }
}

#[test]
fn areas_with_a_curved_side_between_them() {
    // A pen curve and an ellipse arc right across a rectangle: three areas, over a circle.
    let start = || {
        let mut ed = editor();
        let r = rect(&mut ed, 0.0, 0.0, 30.0, 10.0);
        ed.doc.begin();
        let p = [v(8.0, 0.0), v(14.0, 3.0), v(2.0, 7.0), v(8.0, 10.0)].map(|p| ed.doc.add_point(p));
        let pen = ed.doc.add_bezier(p[0], p[1], p[2], p[3]).unwrap();
        let p = [
            v(20.0, 5.0),
            v(23.0, 5.0),
            v(20.0, 10.0),
            v(20.0, 0.0),
            v(20.0, 10.0),
        ]
        .map(|p| ed.doc.add_point(p));
        let bow = ed
            .doc
            .add_ellipse_arc(p[0], p[1], p[2], p[3], p[4])
            .unwrap();
        assert!(ed.commit("Curves"));
        let c = circle(&mut ed, 15.0, 0.0, 9.0);
        pick(&mut ed, &[&r, &vec![pen, bow], &c]);
        ed
    };
    let half = std::f64::consts::PI * 81.0 / 2.0;
    let mut ed = start();
    let report = run(&mut ed, Op::Add);
    assert_eq!((report.shapes, report.areas), (4, 1));
    assert_eq!(
        curves(&ed).len(),
        6,
        "four sides, the lower one cut, and an arc"
    );
    assert!((check(&ed) - 300.0 - half).abs() < 0.01);
    let mut ed = start();
    let report = run(&mut ed, Op::Divide);
    assert_eq!((report.shapes, report.areas), (4, 7));
    assert!((check(&ed) - 300.0 - half).abs() < 0.01);
}

#[test]
fn a_construction_line_bounds_no_area() {
    let mut ed = editor();
    let r = rect(&mut ed, 0.0, 0.0, 20.0, 10.0);
    let l = lines(&mut ed, &[(v(0.0, 0.0), v(20.0, 10.0))]);
    pick(&mut ed, &[&r, &l]);
    assert_eq!(ed.can_combine(), Ok(()));
    ed.doc.begin();
    ed.doc.set_style(l[0], drift_core::LineKind::Construction);
    assert!(ed.commit("Construction"));
    pick(&mut ed, &[&r, &l]);
    assert_eq!(ed.can_combine(), Err(NoCombine::Few));
}

#[test]
fn a_fill_on_a_locked_layer_is_refused() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let b = rect(&mut ed, 10.0, 10.0, 20.0, 20.0);
    let f = fill(&mut ed, &b, [0, 0, 255]);
    ed.doc.begin();
    let layer = ed.doc.add_layer(Layer {
        locked: true,
        ..Layer::new("Fills")
    });
    let mut on = ed.doc.fill(f).unwrap().clone();
    on.layer = layer;
    ed.doc.set_fill(f, on);
    ed.history.push(ed.doc.commit("Lock"));
    ed.sync();
    pick(&mut ed, &[&a, &b]);
    refuses(&mut ed, Op::Add, "locked layer");
}

#[test]
fn a_shared_corner_and_a_dimension() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 10.0);
    let b = rect(&mut ed, 20.0, 0.0, 10.0, 10.0);
    ed.doc.begin();
    let ends = |ed: &Editor, l: EntityId| ed.doc.get(l).unwrap().kind.ends().unwrap();
    let ([p, q], [r, s]) = (ends(&ed, a[1]), ends(&ed, b[3]));
    ed.doc
        .add_constraint(Constraint::Distance {
            a: p,
            b: q,
            value: 10.0,
        })
        .unwrap();
    // (And the second's corners are the first's.)
    ed.doc.merge_points(s, p).unwrap();
    ed.doc.merge_points(r, q).unwrap();
    assert!(ed.commit("Join"));
    pick(&mut ed, &[&a, &b]);
    let report = run(&mut ed, Op::Add);
    assert_eq!(
        kinds(&ed),
        [4, 0, 0],
        "one rectangle, no joints left in its sides"
    );
    assert!(near(check(&ed), 300.0));
    assert_eq!(report.dimensions, 1);
    assert!(ed.out.info.is_some());
}

#[test]
fn a_line_drawn_from_a_kept_corner_stays_on_it() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let b = rect(&mut ed, 10.0, 10.0, 20.0, 20.0);
    let corner = ed.doc.get(a[0]).unwrap().kind.ends().unwrap()[0];
    ed.doc.begin();
    let p = ed.doc.add_point(v(-10.0, -10.0));
    let l = ed.doc.add_line(corner, p).unwrap();
    assert!(ed.commit("Line"));
    pick(&mut ed, &[&a, &b]);
    run(&mut ed, Op::Add);
    let ends = ed.doc.get(l).unwrap().kind.ends().unwrap();
    assert!(ends.contains(&corner));
    assert_eq!(ed.doc.users_of(corner).count(), 3);
}

#[test]
fn what_is_refused() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let far = rect(&mut ed, 100.0, 0.0, 20.0, 20.0);
    pick(&mut ed, &[&a]);
    assert_eq!(ed.can_combine(), Err(NoCombine::Few));
    pick(&mut ed, &[&a, &far]);
    assert_eq!(ed.can_combine(), Ok(()));
    refuses(&mut ed, Op::Add, "nothing to add");
    refuses(&mut ed, Op::Subtract, "nothing to subtract");
    refuses(&mut ed, Op::Intersect, "nothing would be left");
    refuses(&mut ed, Op::Divide, "nothing to divide");
    // A loose line picked with them.
    ed.doc.begin();
    let (p, q) = (
        ed.doc.add_point(v(0.0, 50.0)),
        ed.doc.add_point(v(9.0, 50.0)),
    );
    let l = ed.doc.add_line(p, q).unwrap();
    assert!(ed.commit("Line"));
    pick(&mut ed, &[&a, &far, &vec![l]]);
    refuses(&mut ed, Op::Add, "isn't part of a closed shape");
    // Three of its four sides are no shape.
    let b = rect(&mut ed, 10.0, 10.0, 20.0, 20.0);
    pick(&mut ed, &[&a, &b[..3].to_vec()]);
    assert_eq!(ed.can_combine(), Err(NoCombine::Few));
    // A locked layer.
    let layer = ed.doc.add_layer(Layer {
        locked: true,
        ..Layer::new("Locked")
    });
    ed.doc.begin();
    for c in &b {
        ed.doc.set_entity_layer(*c, layer).unwrap();
    }
    ed.history.push(ed.doc.commit("Lock"));
    ed.sync();
    pick(&mut ed, &[&a, &b]);
    refuses(&mut ed, Op::Add, "locked layer");
    assert_ne!(layer, LayerId::DEFAULT);
}

#[test]
fn walls_and_offsets_are_refused() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 2000.0, 2000.0);
    let b = rect(&mut ed, 1000.0, 1000.0, 2000.0, 2000.0);
    ed.selection = a.iter().copied().collect();
    let picked: Vec<EntityId> = a.clone();
    let walls = ed.walls_from_curves(&picked).unwrap();
    ed.selection = walls.iter().flat_map(|w| ed.wall_curves(*w)).collect();
    ed.selection.extend(b.iter().copied());
    refuses(&mut ed, Op::Add, "A wall can't be combined");
    // The curves an offset follows, and those it makes.
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let b = rect(&mut ed, 10.0, 10.0, 20.0, 20.0);
    let x = ed.offset(a[0], 2.0, v(10.0, -5.0)).unwrap();
    pick(&mut ed, &[&a, &b]);
    refuses(&mut ed, Op::Add, "An offset follows a picked shape");
    let made = ed.offset_curves(x);
    pick(&mut ed, &[&made, &b]);
    refuses(&mut ed, Op::Add, "An offset can't be combined");
}

#[test]
fn block_copies_are_refused() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let b = rect(&mut ed, 10.0, 10.0, 20.0, 20.0);
    pick(&mut ed, &[&b]);
    ed.make_block("Part").unwrap();
    assert_eq!(ed.selected_instances.len(), 1);
    ed.selection = a.iter().copied().collect();
    refuses(&mut ed, Op::Add, "A block copy can't be combined");
}

#[test]
fn a_group_beside_other_shapes_is_one_shape_only_if_its_outlines_keep_clear() {
    // Two overlapping rectangles in a group, and a third across them: three shapes.
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let b = rect(&mut ed, 10.0, 0.0, 20.0, 20.0);
    pick(&mut ed, &[&a, &b]);
    ed.make_group().unwrap();
    let c = rect(&mut ed, 5.0, 5.0, 20.0, 40.0);
    pick(&mut ed, &[&a, &b, &c]);
    let report = run(&mut ed, Op::Add);
    assert_eq!((report.shapes, report.areas), (3, 1));
    assert_eq!(ed.doc.groups().count(), 0);
}

#[test]
fn pen_curves_and_ellipses_keep_their_kind() {
    let mut ed = editor();
    let r = rect(&mut ed, 0.0, 0.0, 40.0, 20.0);
    ed.doc.begin();
    let p = [v(40.0, 10.0), v(48.0, 10.0), v(40.0, 15.0)].map(|p| ed.doc.add_point(p));
    let e = ed.doc.add_ellipse(p[0], p[1], p[2]).unwrap();
    ed.add_shape(&[e]).unwrap();
    // A drop of two pen curves across the lower side.
    let p = [
        v(10.0, 5.0),
        v(20.0, 0.0),
        v(18.0, -10.0),
        v(10.0, -10.0),
        v(2.0, -10.0),
        v(0.0, 0.0),
    ]
    .map(|p| ed.doc.add_point(p));
    let drop = [
        ed.doc.add_bezier(p[0], p[1], p[2], p[3]).unwrap(),
        ed.doc.add_bezier(p[3], p[4], p[5], p[0]).unwrap(),
    ];
    ed.add_shape(&drop).unwrap();
    assert!(ed.commit("Shapes"));
    pick(&mut ed, &[&r, &vec![e], &drop.to_vec()]);
    let start = ed.doc.clone();
    for (op, areas) in [(Op::Add, 1), (Op::Subtract, 1), (Op::Divide, 5)] {
        ed.doc = start.clone();
        ed.sync();
        pick(&mut ed, &[&r, &vec![e], &drop.to_vec()]);
        let report = run(&mut ed, op);
        assert_eq!(report.areas, areas);
        check(&ed);
        let count = |f: fn(&Shape) -> bool| curves(&ed).iter().filter(|(_, s)| f(s)).count();
        assert!(count(|s| matches!(s, Shape::Ellipse { .. })) >= 1);
        assert!(count(|s| matches!(s, Shape::Bezier { .. })) >= 2);
        assert_eq!(count(|s| matches!(s, Shape::Arc { .. })), 0);
    }
}

#[test]
fn dragging_a_part_of_a_divide_leaves_the_others() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let b = rect(&mut ed, 10.0, 10.0, 20.0, 20.0);
    pick(&mut ed, &[&a, &b]);
    run(&mut ed, Op::Divide);
    let paths: Vec<Vec<EntityId>> = ed.doc.paths().map(|(_, p)| p.curves.clone()).collect();
    let was: Vec<Shape> = paths[1..]
        .iter()
        .flatten()
        .map(|c| ed.doc.shape(*c).unwrap())
        .collect();
    ed.doc.begin();
    ed.doc.translate(paths[0].iter().copied(), v(-50.0, 0.0));
    assert!(ed.commit("Move"));
    let now: Vec<Shape> = paths[1..]
        .iter()
        .flatten()
        .map(|c| ed.doc.shape(*c).unwrap())
        .collect();
    assert_eq!(was, now);
}

#[test]
fn inside_an_open_group_or_a_block_being_edited() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let b = circle(&mut ed, 10.0, 10.0, 5.0);
    pick(&mut ed, &[&a, &b]);
    let g = ed.make_group().unwrap();
    ed.open_group = Some(g);
    pick(&mut ed, &[&a, &b]);
    run(&mut ed, Op::Subtract);
    assert_eq!(ed.doc.group(g).unwrap().members, ed.selection);
    // Every curve replaced: the block edit is still open, and holds the result.
    let mut ed = editor();
    let a = circle(&mut ed, 0.0, 0.0, 10.0);
    let b = circle(&mut ed, 10.0, 0.0, 10.0);
    pick(&mut ed, &[&a, &b]);
    let copy = ed.make_block("Part").unwrap();
    ed.edit_block(copy);
    let inside: Vec<EntityId> = ed.edit_scope().unwrap().iter().copied().collect();
    ed.selection = inside
        .into_iter()
        .filter(|c| !ed.doc.get(*c).unwrap().kind.is_point())
        .collect();
    ed.combine_shapes(Op::Intersect).unwrap();
    assert!(ed.edit_group().is_some());
    assert!(ed.selection.iter().all(|c| ed.in_scope(*c)));
    assert_eq!(ed.selection.len(), 2);
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(96))]

    /// Shapes on a coarse grid, so sides, corners and touches often fall together: whatever is
    /// made is closed, keeps the area the geometry says, and undoes; a refusal changes nothing.
    #[test]
    fn whatever_is_made_is_closed_and_undoes(
        shapes in proptest::collection::vec(
            (proptest::bool::ANY, -3i32..4, -3i32..4, 1i32..5, 1i32..5),
            2..5,
        ),
        op in proptest::sample::select(vec![Op::Add, Op::Subtract, Op::Intersect, Op::Divide]),
    ) {
        let mut ed = editor();
        let mut picks = Vec::new();
        for (round, x, y, w, h) in shapes {
            let [x, y, w, h] = [x, y, w, h].map(|n| f64::from(n) * 5.0);
            picks.push(if round {
                circle(&mut ed, x, y, w)
            } else {
                rect(&mut ed, x, y, w, h)
            });
        }
        pick(&mut ed, &picks.iter().collect::<Vec<_>>());
        let outlines: Vec<Vec<Shape>> = picks
            .iter()
            .map(|s| s.iter().map(|c| ed.doc.shape(*c).unwrap()).collect())
            .collect();
        let before = ed.doc.clone();
        match combine::combine(&outlines, op) {
            Ok(made) => {
                run(&mut ed, op);
                let mut area = 0.0;
                for a in &made.areas {
                    area += a.outer.area + a.holes.iter().map(|h| h.area).sum::<f64>();
                }
                let got = check(&ed);
                assert!(near(got, area), "{op:?}: {got}, not {area}");
            }
            Err(why) => {
                assert!(matches!(why, Refusal::Apart | Refusal::Empty), "{why:?}");
                assert!(ed.combine_shapes(op).is_err());
                assert_eq!(ed.doc, before);
            }
        }
    }
}
