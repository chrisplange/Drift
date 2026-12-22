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

/// A filled square picked by its fill alone, one side of it an edge of a room picked by its
/// curves: the square is a shape too.
#[test]
fn a_fill_that_shares_a_side_with_a_picked_shape_is_not_passed_over() {
    let far = std::f64::consts::PI * 25.0 / 2.0;
    // The room as one closed chain, and as two with a line across it.
    for across in [false, true] {
        for (op, area) in [(Op::Add, 800.0 + far), (Op::Divide, 800.0 + far)] {
            let mut ed = editor();
            let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
            let red = fill(&mut ed, &a, [255, 0, 0]);
            let mut b = lines(
                &mut ed,
                &[
                    (v(20.0, 0.0), v(40.0, 0.0)),
                    (v(40.0, 0.0), v(40.0, 20.0)),
                    (v(40.0, 20.0), v(20.0, 20.0)),
                ],
            );
            b.push(a[1]);
            if across {
                b.extend(lines(&mut ed, &[(v(30.0, 0.0), v(30.0, 20.0))]));
            }
            let c = circle(&mut ed, 40.0, 10.0, 5.0);
            pick(&mut ed, &[&b, &c]);
            ed.selected_fills = [red].into();
            assert_eq!(ed.can_combine(), Ok(()));
            // (It is the bottom one, and the others only touch it.)
            refuses(&mut ed, Op::Subtract, "Nothing overlaps the bottom shape");
            let report = run(&mut ed, op);
            assert_eq!(report.shapes, 3 + usize::from(across), "{op:?}");
            assert!(near(check(&ed), area), "{op:?}: {}", check(&ed));
            assert!(ed.doc.fill(red).is_some());
        }
    }
}

/// The fill of a shape that isn't the bottom one goes with it, also where a side of the shape
/// is kept for the filled area beside it.
#[test]
fn a_fill_goes_with_its_shape_though_a_side_is_kept_for_a_neighbour() {
    for neighbour in [false, true] {
        for op in [Op::Add, Op::Divide] {
            let mut ed = editor();
            let c = circle(&mut ed, 0.0, 10.0, 5.0);
            let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
            let blue = fill(&mut ed, &a, [0, 0, 255]);
            lines(
                &mut ed,
                &[
                    (v(20.0, 0.0), v(40.0, 0.0)),
                    (v(40.0, 0.0), v(40.0, 20.0)),
                    (v(40.0, 20.0), v(20.0, 20.0)),
                ],
            );
            let beside = neighbour.then(|| ed.add_fill_at(v(30.0, 10.0)).unwrap());
            pick(&mut ed, &[&c]);
            assert!(ed.arrange(crate::stack::Arrange::ToBack));
            ed.selected_fills = [blue].into();
            run(&mut ed, op);
            let left: Vec<FillId> = ed.doc.fills().map(|(id, _)| id).collect();
            assert_eq!(left, Vec::from_iter(beside), "{op:?}, {neighbour}");
            if let Some(f) = beside {
                assert!(ed.doc.get(a[1]).is_some());
                assert!(near(ed.fill_shapes()[&f].region.area, 400.0));
            }
        }
    }
}

/// A filled rectangle all picked, fill and curves, with a line across it: its halves, not
/// itself once more.
#[test]
fn the_fill_of_a_divided_shape_is_no_shape_more() {
    let mut ed = editor();
    let r = rect(&mut ed, 0.0, 0.0, 20.0, 10.0);
    let f = fill(&mut ed, &r, [255, 0, 0]);
    let l = lines(&mut ed, &[(v(8.0, 0.0), v(8.0, 10.0))]);
    pick(&mut ed, &[&r, &l]);
    ed.selected_fills = [f].into();
    assert_eq!(run(&mut ed, Op::Add).shapes, 2);
    assert!(near(check(&ed), 200.0));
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

/// What is picked: closed outlines whose curves meet at points of their own, none of them a
/// wall's or an offset's. Their area.
fn result(ed: &Editor) -> f64 {
    let ends = |c: &EntityId| ed.doc.get(*c).unwrap().kind.ends();
    let all: Vec<EntityId> = ed.selection.iter().filter_map(ends).flatten().collect();
    for p in &all {
        assert_eq!(all.iter().filter(|q| *q == p).count(), 2, "{p} is open");
        assert!(ed.doc.users_of(*p).all(|u| ed.selection.contains(&u)));
        assert!(!ed.is_build(*p) && !ed.is_made(*p));
    }
    assert!(
        ed.selection
            .iter()
            .all(|c| !ed.is_build(*c) && !ed.is_made(*c))
    );
    let rings: Vec<_> = (ed.doc.paths())
        .filter(|(_, p)| p.curves.iter().all(|c| ed.selection.contains(c)))
        .map(|(_, p)| {
            let shapes: Vec<Shape> = (p.curves.iter())
                .map(|c| ed.doc.shape(*c).unwrap())
                .collect();
            let mut inside = drift_geom::regions::regions(&shapes);
            assert_eq!(inside.len(), 1);
            inside.remove(0)
        })
        .collect();
    // (One inside another is a hole in it.)
    let hole = |i: usize| {
        let p = crate::editor::interior_point(&rings[i], rings[i].centroid);
        (0..rings.len()).any(|j| j != i && rings[j].area > rings[i].area && rings[j].contains(p))
    };
    (0..rings.len())
        .map(|i| rings[i].area * if hole(i) { -1.0 } else { 1.0 })
        .sum()
}

/// Everything walls and offsets make or follow, as it is.
fn followed(ed: &Editor) -> Vec<(EntityId, Entity)> {
    let sources: BTreeSet<EntityId> = (ed.doc.offsets())
        .flat_map(|(_, o)| ed.doc.defining_points(o.source.iter().copied()))
        .chain(ed.doc.offsets().flat_map(|(_, o)| o.source.clone()))
        .collect();
    ed.doc
        .iter()
        .filter(|(id, _)| ed.is_build(*id) || ed.is_made(*id) || sources.contains(id))
        .map(|(id, e)| (id, *e))
        .collect()
}

/// The fills that are no wall's own.
fn own_fills(ed: &Editor) -> Vec<FillId> {
    let poches = ed.wall_owners();
    let ids = ed.doc.fills().map(|(id, _)| id);
    ids.filter(|f| !poches.fills.contains_key(f)).collect()
}

/// Make `curves` construction, which bounds no area: an area is picked right across them.
fn construction(ed: &mut Editor, curves: &[EntityId]) {
    ed.doc.begin();
    for c in curves {
        ed.doc.set_style(*c, LineKind::Construction);
    }
    assert!(ed.commit("Construction"));
}

const OPS: [Op; 4] = [Op::Add, Op::Subtract, Op::Intersect, Op::Divide];

/// Combine by `op` what `picks` picks in `ed`, an area bounded by a wall or an offset of
/// `area` and a shape of `other` with `both` in common: the result is its own, and what
/// follows is as it is without the combine, now and once `change` has changed it.
fn combines_beside(
    ed: &mut Editor,
    op: Op,
    [area, other, both]: [f64; 3],
    filled: bool,
    change: impl Fn(&mut Editor),
) {
    let start = ed.doc.clone();
    let mut without = editor();
    without.doc = start.clone();
    without.sync();
    let was = followed(ed);
    run(ed, op);
    let want = match op {
        Op::Add | Op::Divide => area + other - both,
        Op::Subtract => area - both,
        Op::Intersect => both,
    };
    let got = result(ed);
    assert!(near(got, want), "{op:?}: {got}, not {want}");
    assert_eq!(followed(ed), was, "{op:?}");
    // The picked fill is the result's now.
    let fills = own_fills(ed);
    assert_eq!(fills.is_empty(), !filled, "{op:?}");
    let shapes = ed.fill_shapes();
    let covered: f64 = fills.iter().map(|f| shapes[f].region.area).sum();
    assert!(!filled || near(covered, want), "{op:?}: {covered} filled");

    let made: Vec<Shape> = (ed.selection.iter())
        .map(|c| ed.doc.shape(*c).unwrap())
        .collect();
    let picked = ed.selection.clone();
    change(ed);
    change(&mut without);
    let now: Vec<Shape> = picked.iter().map(|c| ed.doc.shape(*c).unwrap()).collect();
    assert_eq!(made, now, "{op:?}: the result followed");
    ed.selection = picked;
    assert!(near(result(ed), want), "{op:?}");
    let shapes_of = |ed: &Editor| -> Vec<Shape> {
        let all = followed(ed).into_iter();
        all.filter_map(|(id, _)| ed.doc.shape(id)).collect()
    };
    assert_eq!(shapes_of(ed), shapes_of(&without), "{op:?}: left as it was");
    let poche = |ed: &mut Editor| -> Vec<f64> {
        let (owners, shapes) = (ed.wall_owners(), ed.fill_shapes());
        let areas = owners.fills.keys().map(|f| shapes[f].region.area);
        areas.collect()
    };
    assert_eq!(poche(ed), poche(&mut without), "{op:?}: the wall is whole");
    assert!(ed.undo() && ed.undo());
    assert_eq!(ed.doc, start, "{op:?}: one step each");
}

/// #313: a room picked by its fill or a click inside it is an area like any other, but its
/// walls' faces are neither used up nor shared.
#[test]
fn a_room_picked_by_its_fill_or_a_click_leaves_its_walls_alone() {
    for (op, door, click) in OPS.iter().flat_map(|op| {
        [
            (*op, false, false),
            (*op, true, false),
            (*op, false, true),
            (*op, true, true),
        ]
    }) {
        let mut ed = editor();
        ed.prefs.wall_thickness = 100.0;
        let r = rect(&mut ed, 0.0, 0.0, 4000.0, 3000.0);
        let walls = ed.walls_from_curves(&r).unwrap();
        if door {
            assert!(ed.place_opening(walls[0], 0, 2600.0).is_some());
        }
        let area = ed.visible_region_at(v(500.0, 500.0)).unwrap().area;
        assert!(door || near(area, 3900.0 * 2900.0));
        let picks = if click {
            BTreeSet::new()
        } else {
            [ed.add_fill_at(v(500.0, 500.0)).unwrap()].into()
        };
        let b = rect(&mut ed, 1000.0, 1000.0, 1000.0, 5000.0);
        if click {
            construction(&mut ed, &b);
            ed.selected_region = Some(v(500.0, 500.0));
        }
        pick(&mut ed, &[&b]);
        ed.selected_fills = picks;
        let sizes = [area, 5.0e6, 1000.0 * 1950.0];
        combines_beside(&mut ed, op, sizes, !click, |ed| {
            ed.set_wall_thickness(&walls, "300").unwrap();
        });
    }
}

#[test]
fn the_inside_of_an_offset_picked_by_its_fill_or_a_click_leaves_the_offset_alone() {
    for (op, click) in OPS.iter().flat_map(|op| [(*op, false), (*op, true)]) {
        let mut ed = editor();
        let a = rect(&mut ed, 0.0, 0.0, 100.0, 100.0);
        let x = ed.offset(a[0], 10.0, v(50.0, 50.0)).unwrap();
        let picks = if click {
            BTreeSet::new()
        } else {
            [ed.add_fill_at(v(20.0, 20.0)).unwrap()].into()
        };
        let b = rect(&mut ed, 50.0, 50.0, 100.0, 20.0);
        if click {
            construction(&mut ed, &b);
            ed.selected_region = Some(v(20.0, 20.0));
        }
        pick(&mut ed, &[&b]);
        ed.selected_fills = picks;
        combines_beside(&mut ed, op, [6400.0, 2000.0, 800.0], !click, |ed| {
            ed.set_offset_distance(&[x], "5").unwrap();
        });
    }
}

/// Put `curves` on a new layer, locked.
fn on_locked_layer(ed: &mut Editor, curves: &[EntityId]) -> LayerId {
    ed.doc.begin();
    let layer = ed.doc.add_layer(Layer {
        locked: true,
        ..Layer::new("Locked")
    });
    for c in curves {
        ed.doc.set_entity_layer(*c, layer).unwrap();
    }
    ed.history.push(ed.doc.commit("Lock"));
    ed.sync();
    layer
}

/// Lock layer `id`.
fn lock(ed: &mut Editor, id: LayerId) {
    let layer = Layer {
        locked: true,
        ..ed.doc.layer(id).unwrap().clone()
    };
    ed.update_layer(id, layer);
}

/// A room or the inside of an offset, its walls or offset on a locked layer: they don't
/// change, so it can be combined, and the result goes on the layer of its fill, or with none
/// on the current one; never on the locked one.
#[test]
fn walls_and_offsets_on_a_locked_layer_bound_areas_all_the_same() {
    for (op, offset, click) in OPS.iter().flat_map(|op| {
        [
            (*op, false, false),
            (*op, false, true),
            (*op, true, false),
            (*op, true, true),
        ]
    }) {
        let mut ed = editor();
        ed.prefs.wall_thickness = 100.0;
        let walls = ed.add_layer("Walls");
        let rooms = ed.add_layer("Rooms");
        ed.doc.set_current_layer(walls).unwrap();
        let r = rect(&mut ed, 0.0, 0.0, 4000.0, 3000.0);
        if offset {
            ed.offset(r[0], 50.0, v(2000.0, 1500.0)).unwrap();
        } else {
            ed.walls_from_curves(&r).unwrap();
        }
        ed.doc.set_current_layer(rooms).unwrap();
        let picks: BTreeSet<FillId> = if click {
            BTreeSet::new()
        } else {
            [ed.add_fill_at(v(500.0, 500.0)).unwrap()].into()
        };
        ed.doc.set_current_layer(LayerId::DEFAULT).unwrap();
        let b = rect(&mut ed, 1000.0, 1000.0, 1000.0, 5000.0);
        if click {
            construction(&mut ed, &b);
            ed.selected_region = Some(v(500.0, 500.0));
        }
        lock(&mut ed, walls);
        ed.reorder_layer(walls, 0);
        ed.reorder_layer(rooms, 1);
        pick(&mut ed, &[&b]);
        ed.selected_fills = picks;
        assert_eq!(ed.can_combine(), Ok(()));
        let was = followed(&ed);
        run(&mut ed, op);
        assert_eq!(followed(&ed), was);
        let want = match op {
            Op::Add | Op::Divide => 3900.0 * 2900.0 + 5.0e6 - 1000.0 * 1950.0,
            Op::Subtract => 3900.0 * 2900.0 - 1000.0 * 1950.0,
            Op::Intersect => 1000.0 * 1950.0,
        };
        let got = result(&ed);
        assert!(near(got, want), "{op:?} {offset} {click}: {got}");
        let layer = if click { LayerId::DEFAULT } else { rooms };
        for c in &ed.selection {
            let e = ed.doc.get(*c).unwrap();
            assert_eq!(e.layer, layer, "{op:?} {offset} {click}");
            for p in e.kind.points() {
                assert_eq!(ed.doc.get(p).unwrap().layer, layer);
            }
        }
    }
}

/// With nowhere to put the result but a locked or hidden layer, it is refused.
#[test]
fn a_result_with_no_open_layer_to_go_on_is_refused() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 100.0;
    let walls = ed.add_layer("Walls");
    ed.doc.set_current_layer(walls).unwrap();
    let r = rect(&mut ed, 0.0, 0.0, 4000.0, 3000.0);
    ed.walls_from_curves(&r).unwrap();
    ed.doc.set_current_layer(LayerId::DEFAULT).unwrap();
    let b = rect(&mut ed, 1000.0, 1000.0, 1000.0, 5000.0);
    construction(&mut ed, &b);
    lock(&mut ed, walls);
    ed.reorder_layer(walls, 0);
    pick(&mut ed, &[&b]);
    ed.selected_region = Some(v(500.0, 500.0));
    ed.doc.set_current_layer(walls).unwrap();
    refuses(&mut ed, Op::Add, "The result would go on a locked layer");
    let hidden = ed.add_layer("Hidden");
    ed.set_layers_visible(&[(hidden, false)], "Hide");
    ed.doc.set_current_layer(hidden).unwrap();
    pick(&mut ed, &[&b]);
    ed.selected_region = Some(v(500.0, 500.0));
    refuses(&mut ed, Op::Add, "The result would go on a locked layer");
    ed.doc.set_current_layer(LayerId::DEFAULT).unwrap();
    run(&mut ed, Op::Add);
}

/// A locked line, or a guide, that only partly bounds a picked area stays; one that is an
/// edge of it from end to end would go, so it is refused.
#[test]
fn a_locked_line_or_guide_is_refused_only_if_it_would_go() {
    for (guide, long) in [(false, true), (false, false), (true, true), (true, false)] {
        let mut ed = editor();
        let on = if long { 20.0 } else { 0.0 };
        let sides = lines(
            &mut ed,
            &[
                (v(0.0, 0.0), v(20.0, 0.0)),
                (v(20.0, 0.0), v(20.0, 20.0)),
                (v(20.0, 20.0), v(0.0, 20.0)),
                (v(0.0, 20.0 + on), v(0.0, -on)),
            ],
        );
        let f = ed.add_fill_at(v(5.0, 5.0)).unwrap();
        let c = circle(&mut ed, 20.0, 10.0, 5.0);
        if guide {
            ed.doc.set_constants([sides[3]]);
        } else {
            on_locked_layer(&mut ed, &sides[3..]);
        }
        pick(&mut ed, &[&c]);
        ed.selected_fills = [f].into();
        if long {
            assert_eq!(ed.can_combine(), Ok(()));
            let was = *ed.doc.get(sides[3]).unwrap();
            run(&mut ed, Op::Add);
            assert_eq!(ed.doc.get(sides[3]), Some(&was));
            let want = 400.0 + std::f64::consts::PI * 25.0 / 2.0;
            assert!(near(result(&ed), want), "{}", result(&ed));
            assert!(ed.selection.iter().all(|c| !ed.is_locked(*c)));
        } else if guide {
            refuses(&mut ed, Op::Add, "A guide can't be combined");
        } else {
            refuses(&mut ed, Op::Add, "locked layer");
        }
    }
}

/// What an offset follows would be used up: refused however the shape is picked.
#[test]
fn what_an_offset_follows_is_refused_by_its_fill_too() {
    // The shape's own fill, a fill of the band between it and its offset, and a click there.
    for how in 0..3 {
        let mut ed = editor();
        let a = rect(&mut ed, 0.0, 0.0, 100.0, 100.0);
        let own = (how == 0).then(|| fill(&mut ed, &a, [255, 0, 0]));
        ed.offset(a[0], 10.0, v(50.0, 50.0)).unwrap();
        let band = (how == 1).then(|| ed.add_fill_at(v(5.0, 50.0)).unwrap());
        let c = rect(&mut ed, -20.0, 40.0, 60.0, 20.0);
        construction(&mut ed, &c);
        pick(&mut ed, &[&c]);
        ed.selected_fills = own.into_iter().chain(band).collect();
        ed.selected_region = (how == 2).then_some(v(5.0, 50.0));
        for op in OPS {
            refuses(&mut ed, op, "An offset follows a picked shape");
        }
    }
}

/// A filled shape made into walls: its fill still runs along their centreline.
#[test]
fn a_fill_along_a_walls_centreline_leaves_the_centreline_alone() {
    for op in OPS {
        let mut ed = editor();
        ed.prefs.wall_thickness = 100.0;
        // (Construction on the centreline's layer would bound this fill too.)
        let upper = ed.add_layer("Upper");
        ed.doc.set_current_layer(upper).unwrap();
        let b = rect(&mut ed, 1000.0, -500.0, 1000.0, 530.0);
        construction(&mut ed, &b);
        ed.doc.set_current_layer(LayerId::DEFAULT).unwrap();
        let r = rect(&mut ed, 0.0, 0.0, 4000.0, 3000.0);
        let f = fill(&mut ed, &r, [255, 0, 0]);
        let walls = ed.walls_from_curves(&r).unwrap();
        let area = ed.fill_shapes()[&f].region.area;
        // (The half of the wall inside it.)
        assert!(near(area, 4000.0 * 3000.0 - 3900.0 * 2900.0));
        pick(&mut ed, &[&b]);
        ed.selected_fills = [f].into();
        let picks = (ed.selection.clone(), ed.selected_fills.clone());
        combines_beside(&mut ed, op, [area, 5.3e5, 3.0e4], true, |ed| {
            ed.set_wall_thickness(&walls, "300").unwrap();
        });
        (ed.selection, ed.selected_fills) = picks;
        ed.combine_shapes(op).unwrap();
        for c in &ed.selection {
            assert_eq!(ed.doc.get(*c).unwrap().style, LineKind::Solid);
        }
    }
}

#[test]
fn a_walls_own_fill_is_refused_not_passed_over() {
    let mut ed = editor();
    let r = rect(&mut ed, 0.0, 0.0, 4000.0, 3000.0);
    let walls = ed.walls_from_curves(&r).unwrap();
    let a = rect(&mut ed, 1000.0, 1000.0, 500.0, 500.0);
    let b = rect(&mut ed, 1200.0, 1200.0, 500.0, 500.0);
    let poche = ed.wall_fill(walls[0]).expect("walls are filled");
    pick(&mut ed, &[&a, &b]);
    ed.selected_fills = [poche].into();
    refuses(&mut ed, Op::Add, "A wall can't be combined");
}

/// An area bounded by a wall, picked by two fills or by a fill and a click, is one shape, and
/// both fills go.
#[test]
fn an_area_picked_twice_is_one_shape() {
    let mut ed = editor();
    ed.prefs.wall_thickness = 100.0;
    let r = rect(&mut ed, 0.0, 0.0, 4000.0, 3000.0);
    ed.walls_from_curves(&r).unwrap();
    let one = ed.add_fill_at(v(500.0, 500.0)).unwrap();
    let again = ed.doc.fill(one).unwrap().clone();
    ed.doc.begin();
    let two = ed.doc.add_fill(again);
    ed.history.push(ed.doc.commit("Fill"));
    ed.sync();
    ed.selection.clear();
    ed.selected_fills = [one, two].into();
    ed.selected_region = Some(v(500.0, 500.0));
    assert_eq!(ed.can_combine(), Err(NoCombine::Few));
    ed.selected_region = None;
    let c = circle(&mut ed, 0.0, 1500.0, 500.0);
    pick(&mut ed, &[&c]);
    ed.selected_fills = [one, two].into();
    let report = run(&mut ed, Op::Add);
    assert_eq!(report.shapes, 2);
    assert_eq!(own_fills(&ed).len(), 1);
}

/// The quick bar asks as the picks change: the work grows with the picks, not their square.
#[test]
fn asking_looks_at_each_shapes_curves_a_few_times() {
    let mut ed = editor();
    ed.prefs.fill_new_shapes = true;
    let all: Vec<_> = (0..60)
        .map(|i| rect(&mut ed, f64::from(i) * 10.0, 0.0, 8.0, 8.0))
        .collect();
    for by_curves in [false, true] {
        pick(
            &mut ed,
            &if by_curves {
                all.iter().collect()
            } else {
                vec![]
            },
        );
        ed.selected_fills = ed.doc.fills().map(|(id, _)| id).collect();
        assert_eq!(ed.selected_fills.len(), 60);
        WHOLE_ASKED.set(0);
        assert_eq!(ed.can_combine(), Ok(()));
        assert!(WHOLE_ASKED.get() <= 3 * 60, "{}", WHOLE_ASKED.get());
        let shapes = ed.shapes_to_combine().unwrap();
        assert_eq!(shapes.len(), 60);
        WHOLE_ASKED.set(0);
        let (shapes, _) = ed.bottom_first(shapes);
        let edit = Replacing::new(&mut ed, shapes).unwrap();
        assert_eq!(edit.fills.len(), 60);
        assert!(WHOLE_ASKED.get() <= 5 * 60, "{}", WHOLE_ASKED.get());
    }
}

#[test]
fn nothing_left_says_how_to_cut_the_other_way() {
    let start = |layered: bool| {
        let mut ed = editor();
        let small = circle(&mut ed, 20.0, 20.0, 5.0);
        let upper = ed.add_layer("Upper");
        if layered {
            ed.doc.set_current_layer(upper).unwrap();
        }
        let big = rect(&mut ed, 0.0, 0.0, 40.0, 40.0);
        pick(&mut ed, &[&small, &big]);
        (ed, small, big, upper)
    };
    let (mut ed, small, big, _) = start(false);
    refuses(
        &mut ed,
        Op::Subtract,
        "send the shape to keep to the back first",
    );
    ed.selection = big.iter().copied().collect();
    assert!(ed.arrange(crate::stack::Arrange::ToBack));
    pick(&mut ed, &[&small, &big]);
    run(&mut ed, Op::Subtract);
    // On a layer above, sending it to the back changes nothing: its layer has to move.
    let (mut ed, small, big, upper) = start(true);
    let said = ed.combine_shapes(Op::Subtract).unwrap_err();
    assert!(!said.contains("to the back"), "{said}");
    refuses(
        &mut ed,
        Op::Subtract,
        "drag the layer of the shape to keep below it",
    );
    ed.reorder_layer(upper, 0);
    pick(&mut ed, &[&small, &big]);
    run(&mut ed, Op::Subtract);
    // Some beside it and some above: either may be the way.
    let (mut ed, small, big, _) = start(true);
    ed.doc.set_current_layer(LayerId::DEFAULT).unwrap();
    let beside = rect(&mut ed, 1.0, 1.0, 38.0, 38.0);
    pick(&mut ed, &[&small, &big, &beside]);
    refuses(
        &mut ed,
        Op::Subtract,
        "to the back first; if it is on a higher layer",
    );
}

/// Four lines round a rectangle, no points shared.
fn four_lines(ed: &mut Editor, x: f64, y: f64, w: f64, h: f64) -> Vec<EntityId> {
    let p = [v(x, y), v(x + w, y), v(x + w, y + h), v(x, y + h)];
    let sides: Vec<_> = (0..4).map(|i| (p[i], p[(i + 1) % 4])).collect();
    lines(ed, &sides)
}

/// Just after an edit on a very large drawing its areas are still being found.
#[test]
fn picked_fills_wait_for_the_areas_of_the_last_edit() {
    let mut ed = editor();
    ed.areas.defer = Some(true);
    let a = four_lines(&mut ed, 0.0, 0.0, 20.0, 20.0);
    four_lines(&mut ed, 60.0, 10.0, 20.0, 20.0);
    let one = ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let two = ed.add_fill_at(v(75.0, 25.0)).unwrap();
    ed.settle_areas();
    ed.fill_shapes();
    ed.doc.begin();
    ed.doc.translate(a.iter().copied(), v(50.0, 0.0));
    assert!(ed.commit("Move"));
    assert!(ed.areas.pending.is_some());
    ed.selection.clear();
    ed.selected_fills = [one, two].into();
    // Asking doesn't wait for them.
    let found = ed.regions_found;
    assert_eq!(ed.can_combine(), Ok(()));
    assert!(ed.areas.pending.is_some());
    assert_eq!(ed.regions_found, found);
    let revision = ed.doc.revision();
    let report = ed.combine_shapes(Op::Add).unwrap();
    assert_ne!(ed.doc.revision(), revision);
    assert_eq!((report.shapes, report.areas), (2, 1));
    assert!(near(result(&ed), 700.0));
}

#[test]
fn a_picked_fill_with_no_area_is_refused_not_passed_over() {
    let mut ed = editor();
    let a = rect(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let b = rect(&mut ed, 10.0, 10.0, 20.0, 20.0);
    ed.doc.begin();
    let gone = ed
        .doc
        .add_fill(Fill::new(Vec::new(), v(-50.0, -50.0), FillKind::Solid));
    assert!(ed.commit_import("Fill"));
    pick(&mut ed, &[&a, &b]);
    ed.selected_fills = [gone].into();
    refuses(&mut ed, Op::Add, "A picked fill or area isn't closed");
}

/// The corners of `sides` held together, and each side's length.
fn hold(ed: &mut Editor, sides: &[EntityId], corners: bool, level: bool) -> Vec<ConstraintId> {
    ed.doc.begin();
    let ends = |ed: &Editor, l: EntityId| ed.doc.get(l).unwrap().kind.ends().unwrap();
    let mut lengths = Vec::new();
    for (i, &l) in sides.iter().enumerate() {
        let [a, b] = ends(ed, l);
        let value = ed.doc.shape(l).unwrap().length();
        let c = Constraint::Distance { a, b, value };
        lengths.push(ed.doc.add_constraint(c).unwrap());
        if corners {
            let next = ends(ed, sides[(i + 1) % 4])[0];
            let c = Constraint::Coincident { a: b, b: next };
            ed.doc.add_constraint(c).unwrap();
        }
        if level {
            let c = if i % 2 == 0 {
                Constraint::Horizontal { line: l }
            } else {
                Constraint::Vertical { line: l }
            };
            ed.doc.add_constraint(c).unwrap();
        }
    }
    assert!(ed.commit("Hold"));
    lengths
}

fn no_stray_points(ed: &Editor) {
    let used = ed.doc.referenced_points();
    for (id, e) in ed.doc.iter() {
        assert!(!e.kind.is_point() || used.contains(&id), "{id} is stray");
    }
}

fn over_defined(ed: &Editor) -> bool {
    let r = drift_solver::analyze(&ed.doc);
    !r.converged || !r.redundant.is_empty() || r.dependent_equations > 0
}

#[test]
fn corners_held_by_relations_leave_no_points_behind() {
    for op in OPS {
        let mut ed = editor();
        let a = four_lines(&mut ed, 0.0, 0.0, 20.0, 20.0);
        let lengths = hold(&mut ed, &a, true, false);
        assert!(!over_defined(&ed));
        let c = circle(&mut ed, 10.0, 20.0, 5.0);
        pick(&mut ed, &[&a, &c]);
        let report = run(&mut ed, op);
        no_stray_points(&ed);
        assert!(!over_defined(&ed), "{op:?}");
        if op == Op::Intersect {
            continue;
        }
        assert_eq!((report.dimensions, report.relations), (0, 0), "{op:?}");
        for l in &lengths {
            assert!(!ed.doc.is_driven(*l), "{op:?}");
            let c = ed.doc.constraint(*l).unwrap();
            assert!(near(drift_solver::measure(&ed.doc, c).unwrap(), 20.0));
        }
        check(&ed);
        // They still drive: the bottom's, made longer, moves its corners.
        if op == Op::Subtract {
            ed.set_dimension_text(lengths[0], "24").unwrap();
            assert!(near(ed.doc.shape(a[0]).unwrap().length(), 24.0));
        }
    }
}

/// Ends that only lie in one place become one point too: what each was held by goes to it,
/// but not twice.
#[test]
fn corners_that_only_meet_keep_their_dimensions_without_over_defining() {
    let mut ed = editor();
    let a = four_lines(&mut ed, 0.0, 0.0, 20.0, 20.0);
    let lengths = hold(&mut ed, &a, false, true);
    assert!(!over_defined(&ed));
    let c = circle(&mut ed, 10.0, 10.0, 5.0);
    pick(&mut ed, &[&a, &c]);
    let report = run(&mut ed, Op::Subtract);
    no_stray_points(&ed);
    assert!(!over_defined(&ed));
    assert_eq!((report.dimensions, report.references), (0, 2));
    assert!(
        ed.out
            .info
            .as_ref()
            .unwrap()
            .contains("kept 2 dimensions as reference only")
    );
    assert!(lengths.iter().all(|l| ed.doc.constraint(*l).is_some()));
    assert_eq!(lengths.iter().filter(|l| ed.doc.is_driven(**l)).count(), 2);
}

/// A line of its own held to a corner stays held to it.
#[test]
fn a_line_held_to_a_replaced_corner_is_held_to_the_results() {
    let mut ed = editor();
    let a = four_lines(&mut ed, 0.0, 0.0, 20.0, 20.0);
    hold(&mut ed, &a, true, false);
    let l = lines(&mut ed, &[(v(0.0, 20.0), v(-10.0, 30.0))]);
    let ends = |ed: &Editor, l: EntityId| ed.doc.get(l).unwrap().kind.ends().unwrap();
    // (To the end of the top, which is cut.)
    let (own, corner) = (ends(&ed, l[0])[0], ends(&ed, a[2])[1]);
    let figure = ed.doc.figure_of(l[0]);
    ed.doc.begin();
    let held = Constraint::Coincident { a: own, b: corner };
    let held = ed.doc.add_constraint(held).unwrap();
    assert!(ed.commit("Hold"));
    let c = circle(&mut ed, 10.0, 20.0, 5.0);
    pick(&mut ed, &[&a, &c]);
    run(&mut ed, Op::Subtract);
    no_stray_points(&ed);
    let Some(&Constraint::Coincident { a: p, b: q }) = ed.doc.constraint(held) else {
        panic!("it let go");
    };
    assert_eq!(p, own);
    assert!(ed.doc.users_of(q).all(|u| ed.selection.contains(&u)));
    assert_eq!(ends(&ed, l[0])[0], own);
    assert_eq!(ed.doc.figure_of(l[0]), figure);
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
