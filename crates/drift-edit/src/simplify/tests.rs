use std::f64::consts::{PI, TAU};

use drift_core::{Constraint, Document, Layer, LineKind};
use drift_geom::simplify::Pass;

use super::*;

const TOL: f64 = 1e-3;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// A point at `at`: the one already there, as an import's ends are one point.
fn point(doc: &mut Document, at: DVec2) -> EntityId {
    let found = doc
        .iter()
        .find(|(_, e)| matches!(e.kind, EntityKind::Point(p) if p == at))
        .map(|(id, _)| id);
    found.unwrap_or_else(|| doc.add_point(at))
}

fn line(doc: &mut Document, a: DVec2, b: DVec2) -> EntityId {
    let (a, b) = (point(doc, a), point(doc, b));
    doc.add_line(a, b).unwrap()
}

/// A circle of `radius` round `center` drawn as `n` lines.
fn segmented_circle(doc: &mut Document, center: DVec2, radius: f64, n: usize) -> Vec<EntityId> {
    let at = |k: usize| center + DVec2::from_angle(TAU * (k % n) as f64 / n as f64) * radius;
    (0..n).map(|k| line(doc, at(k), at(k + 1))).collect()
}

fn drawn(build: impl FnOnce(&mut Document)) -> Editor {
    let mut ed = Editor::default();
    ed.doc.begin();
    build(&mut ed.doc);
    assert!(ed.commit_import("Import"));
    ed
}

fn curves(ed: &Editor) -> Vec<(EntityId, Shape)> {
    ed.doc
        .iter()
        .filter(|(_, e)| !e.kind.is_point())
        .filter_map(|(id, _)| Some((id, ed.doc.shape(id)?)))
        .collect()
}

fn points(ed: &Editor) -> usize {
    ed.doc.iter().filter(|(_, e)| e.kind.is_point()).count()
}

/// Everything that makes the drawing what it is, to compare before and after.
fn state(ed: &Editor) -> String {
    format!(
        "{:?}\n{:?}\n{:?}\n{:?}",
        ed.doc.iter().collect::<Vec<_>>(),
        ed.doc.fills().collect::<Vec<_>>(),
        ed.doc.paths().collect::<Vec<_>>(),
        ed.doc.groups().collect::<Vec<_>>()
    )
}

#[test]
fn a_faulty_plate_is_simplified_in_one_undo_step() {
    let mut ed = drawn(|doc| {
        // Its outline, the bottom side in three pieces and the left side drawn twice; a
        // hole in 48 segments; a slot end as a half circle in 16.
        line(doc, v(0.0, 0.0), v(30.0, 0.0));
        line(doc, v(30.0, 0.0), v(70.0, 0.0));
        line(doc, v(70.0, 0.0), v(100.0, 0.0));
        line(doc, v(100.0, 0.0), v(100.0, 60.0));
        line(doc, v(100.0, 60.0), v(0.0, 60.0));
        line(doc, v(0.0, 60.0), v(0.0, 0.0));
        let (a, b) = (doc.add_point(v(0.0, 0.0)), doc.add_point(v(0.0, 60.0)));
        doc.add_line(a, b).unwrap();
        segmented_circle(doc, v(30.0, 30.0), 8.0, 48);
        let at = |k: usize| v(70.0, 30.0) + DVec2::from_angle(PI * k as f64 / 16.0) * 6.0;
        for k in 0..16 {
            line(doc, at(k), at(k + 1));
        }
        line(doc, at(16), at(0));
    });
    let before = state(&ed);
    assert_eq!(curves(&ed).len(), 7 + 48 + 17);
    let plan = ed.simplify(None, &Options::new(TOL)).unwrap().plan;
    assert_eq!(plan.removed(Pass::Duplicates), 1);
    assert_eq!(plan.removed(Pass::Join), 2);
    assert_eq!(
        (plan.made(Pass::Arcs), plan.removed(Pass::Arcs)),
        (2, 47 + 15)
    );
    assert!(plan.moved() <= TOL);
    let left = curves(&ed);
    assert_eq!(left.len(), 4 + 1 + 2, "{left:?}");
    let circle = left
        .iter()
        .find_map(|(_, s)| match *s {
            Shape::Circle { center, radius } => Some((center, radius)),
            _ => None,
        })
        .unwrap();
    assert!(circle.0.distance(v(30.0, 30.0)) < 1e-9 && (circle.1 - 8.0).abs() < 1e-9);
    let arc = left
        .iter()
        .find_map(|(_, s)| match *s {
            Shape::Arc {
                center,
                radius,
                sweep,
                ..
            } => Some((center, radius, sweep)),
            _ => None,
        })
        .unwrap();
    assert!(arc.0.distance(v(70.0, 30.0)) < 1e-9);
    assert!((arc.1 - 6.0).abs() < 1e-9 && (arc.2 - PI).abs() < 1e-9);
    // The bottom side is one line between the corners.
    assert!(left.iter().any(|(_, s)| matches!(*s,
        Shape::Line { a, b } if (a == v(0.0, 0.0) && b == v(100.0, 0.0))
            || (b == v(0.0, 0.0) && a == v(100.0, 0.0)))));
    // No point is left over: four corners, the circle's centre, the arc's centre and ends.
    assert_eq!(points(&ed), 4 + 1 + 3);
    // Again: nothing more to do, and no undo step for it.
    assert!(
        ed.simplify(None, &Options::new(TOL))
            .unwrap()
            .plan
            .is_empty()
    );
    // One undo brings back the drawing as it was, exactly.
    assert!(ed.undo());
    assert_eq!(state(&ed), before);
    assert!(ed.redo());
    assert_eq!(curves(&ed).len(), 7);
}

#[test]
fn a_clean_drawing_makes_no_undo_step() {
    let mut ed = drawn(|doc| {
        line(doc, v(0.0, 0.0), v(10.0, 0.0));
        line(doc, v(10.0, 0.0), v(10.0, 10.0));
        let c = doc.add_point(v(5.0, 5.0));
        doc.add_circle(c, 2.0).unwrap();
    });
    let before = state(&ed);
    assert!(
        ed.simplify(None, &Options::new(TOL))
            .unwrap()
            .plan
            .is_empty()
    );
    assert_eq!(state(&ed), before);
    // (The step to undo is still the import.)
    assert!(ed.undo());
    assert!(curves(&ed).is_empty());
}

#[test]
fn only_the_picked_curves_change() {
    let mut picked = Vec::new();
    let mut ed = drawn(|doc| {
        picked = segmented_circle(doc, v(0.0, 0.0), 10.0, 32);
        segmented_circle(doc, v(50.0, 0.0), 10.0, 32);
    });
    let only: BTreeSet<EntityId> = picked.into_iter().collect();
    let plan = ed.simplify(Some(&only), &Options::new(TOL)).unwrap().plan;
    assert_eq!(plan.made(Pass::Arcs), 1);
    assert_eq!(curves(&ed).len(), 1 + 32);
}

#[test]
fn curves_that_look_or_belong_different_stay_two() {
    let mut ed = drawn(|doc| {
        let other = doc.add_layer(Layer::new("Other"));
        // Along each other on two layers.
        line(doc, v(0.0, 0.0), v(10.0, 0.0));
        let l = line(doc, v(5.0, 0.0), v(20.0, 0.0));
        doc.set_entity_layer(l, other).unwrap();
        // End to end, one a construction line.
        line(doc, v(0.0, 10.0), v(10.0, 10.0));
        let c = line(doc, v(10.0, 10.0), v(20.0, 10.0));
        doc.set_style(c, LineKind::Construction);
    });
    assert!(
        ed.simplify(None, &Options::new(TOL))
            .unwrap()
            .plan
            .is_empty()
    );
}

#[test]
fn what_something_depends_on_is_left_as_it_is() {
    let mut dimensioned = EntityId(0);
    let mut locked = Vec::new();
    let mut ed = drawn(|doc| {
        // A line in two pieces, one of them with a length on it.
        dimensioned = line(doc, v(0.0, 0.0), v(10.0, 0.0));
        line(doc, v(10.0, 0.0), v(25.0, 0.0));
        // A segmented circle on a locked layer.
        let layer = doc.add_layer(Layer::new("Locked"));
        locked = segmented_circle(doc, v(0.0, 50.0), 10.0, 32);
        for &l in &locked {
            doc.set_entity_layer(l, layer).unwrap();
        }
        let mut l = doc.layer(layer).unwrap().clone();
        l.locked = true;
        doc.set_layer(layer, l);
    });
    ed.doc.begin();
    let Some(EntityKind::Line { a, b }) = ed.doc.get(dimensioned).map(|e| e.kind) else {
        panic!("not a line")
    };
    ed.doc
        .add_constraint(Constraint::Distance { a, b, value: 10.0 })
        .unwrap();
    assert!(ed.commit("Dimension"));
    let before = state(&ed);
    let held = ed.simplify_curves(None).0.iter().filter(|c| c.held).count();
    // (The other piece shares the dimensioned point, so it is held too.)
    assert_eq!(held, 2 + 32);
    assert!(
        ed.simplify(None, &Options::new(TOL))
            .unwrap()
            .plan
            .is_empty()
    );
    assert_eq!(state(&ed), before);
}

#[test]
fn a_fill_stays_in_the_shape_its_outline_becomes() {
    let mut ed = drawn(|doc| {
        segmented_circle(doc, v(0.0, 0.0), 20.0, 64);
        // A square whose bottom side is in two pieces.
        line(doc, v(100.0, 0.0), v(120.0, 0.0));
        line(doc, v(120.0, 0.0), v(140.0, 0.0));
        line(doc, v(140.0, 0.0), v(140.0, 40.0));
        line(doc, v(140.0, 40.0), v(100.0, 40.0));
        line(doc, v(100.0, 40.0), v(100.0, 0.0));
    });
    let disc = ed.add_fill_at(v(0.0, 0.0)).unwrap();
    let square = ed.add_fill_at(v(120.0, 20.0)).unwrap();
    let area = |ed: &mut Editor, id| {
        let shapes = ed.fill_shapes();
        let s = &shapes[&id];
        assert!(!s.lost, "the fill lost its area");
        s.region.area
    };
    let polygon = area(&mut ed, disc);
    assert!((area(&mut ed, square) - 1600.0).abs() < 1e-6);
    let before = state(&ed);
    ed.simplify(None, &Options::new(TOL)).unwrap();
    assert_eq!(curves(&ed).len(), 1 + 4);
    // The disc is a whole disc now: a little more than the 64 segments enclosed.
    let whole = area(&mut ed, disc);
    assert!(
        whole > polygon && (whole - PI * 400.0).abs() < 0.5,
        "{whole}"
    );
    assert_eq!(ed.doc.fill(disc).unwrap().boundary.len(), 1);
    assert!((area(&mut ed, square) - 1600.0).abs() < 1e-6);
    assert_eq!(ed.doc.fill(square).unwrap().boundary.len(), 4);
    assert!(ed.undo());
    assert_eq!(state(&ed), before);
    assert!((area(&mut ed, disc) - polygon).abs() < 1e-6);
}

#[test]
fn a_closed_path_stays_closed_with_fewer_curves() {
    let mut sides = Vec::new();
    let mut ed = drawn(|doc| {
        sides = vec![
            line(doc, v(0.0, 0.0), v(5.0, 0.0)),
            line(doc, v(5.0, 0.0), v(10.0, 0.0)),
            line(doc, v(10.0, 0.0), v(10.0, 10.0)),
            line(doc, v(10.0, 10.0), v(0.0, 10.0)),
            line(doc, v(0.0, 10.0), v(0.0, 0.0)),
        ];
        doc.add_path(Path {
            curves: sides.clone(),
            closed: true,
        })
        .unwrap();
        // A line outside the path that carries on from one of its sides stays its own.
        line(doc, v(10.0, 10.0), v(10.0, 30.0));
    });
    let plan = ed.simplify(None, &Options::new(TOL)).unwrap().plan;
    assert_eq!(plan.removed(Pass::Join), 1);
    let (_, path) = ed.doc.paths().next().unwrap();
    assert!(path.closed);
    assert_eq!(path.curves.len(), 4);
    assert_eq!(curves(&ed).len(), 5);
}

#[test]
fn ends_a_hair_apart_become_one_point() {
    let mut ed = drawn(|doc| {
        let (a, b) = (doc.add_point(v(0.0, 0.0)), doc.add_point(v(10.0, 0.0)));
        doc.add_line(a, b).unwrap();
        let (c, d) = (
            doc.add_point(v(10.0003, 0.0002)),
            doc.add_point(v(10.0, 10.0)),
        );
        doc.add_line(c, d).unwrap();
        // On another layer: brought to the same place, but still its own point (#428).
        let other = doc.add_layer(Layer::new("Other"));
        let (e, f) = (
            doc.add_point(v(0.0004, 0.0)),
            doc.add_point(v(-10.0, -10.0)),
        );
        let l = doc.add_line(e, f).unwrap();
        for id in [l, e, f] {
            doc.set_entity_layer(id, other).unwrap();
        }
    });
    assert_eq!(points(&ed), 6);
    let plan = ed.simplify(None, &Options::new(TOL)).unwrap().plan;
    assert_eq!(plan.welds.len(), 2);
    assert!(plan.moved() <= TOL);
    assert_eq!(points(&ed), 5);
    let ends: Vec<(DVec2, DVec2)> = curves(&ed)
        .into_iter()
        .map(|(_, s)| match s {
            Shape::Line { a, b } => (a, b),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(ends[0].1, ends[1].0);
    assert_eq!(ends[2].0, ends[0].0);
}

#[test]
fn the_tolerance_follows_the_size_of_what_is_simplified() {
    let small = drawn(|doc| {
        line(doc, v(0.0, 0.0), v(200.0, 100.0));
    });
    let t = Editor::simplify_tolerance(&small.simplify_curves(None).0);
    assert!((t - 2e-4).abs() < 1e-12);
    // A site plan: capped, so a real gap of a hundredth stays open.
    let big = drawn(|doc| {
        line(doc, v(0.0, 0.0), v(5e6, 100.0));
    });
    let t = Editor::simplify_tolerance(&big.simplify_curves(None).0);
    assert_eq!(t, tolerance::IMPORT_JOIN_CAD_MM);
    assert_eq!(Editor::simplify_tolerance(&[]), tolerance::SAME);
}

#[test]
fn the_summary_counts_each_fault_and_says_how_far_things_moved() {
    let mut ed = drawn(|doc| {
        line(doc, v(0.0, 0.0), v(30.0, 0.0));
        line(doc, v(30.0, 0.0), v(70.0, 0.0));
        let (a, b) = (doc.add_point(v(0.0, 0.0)), doc.add_point(v(30.0, 0.0)));
        doc.add_line(a, b).unwrap();
        segmented_circle(doc, v(30.0, 30.0), 10.0, 64);
    });
    let plan = ed.simplify(None, &Options::new(TOL)).unwrap().plan;
    let text = summary(&plan, |mm| format!("{mm:.3} mm"));
    assert_eq!(
        text,
        "Simplified: 1 curve drawn twice removed, 1 piece joined, 1 arc made from 64 \
         segments. Curves stand up to 0.012 mm off the segments they replace."
    );
    assert_eq!(
        summary(&Plan::default(), |_| String::new()),
        "Nothing to simplify"
    );
}

/// Perf baseline: a big faulty drawing is simplified in time that grows with its size, not
/// with its square (planning, carrying out and committing each look through the drawing a
/// fixed number of times). Before the changes were carried out together, 32,000 curves took
/// 36 s.
#[test]
#[ignore = "perf baseline"]
fn simplify_big_drawing_baseline() {
    for n in [8_000usize, 16_000] {
        let mut ed = drawn(|doc| {
            // n rows: a line in two pieces, another a hair off its end, and one apart.
            for r in 0..n {
                let y = r as f64 * 3.0;
                let (a, b, c) = (
                    doc.add_point(v(0.0, y)),
                    doc.add_point(v(10.0, y)),
                    doc.add_point(v(20.0, y)),
                );
                doc.add_line(a, b).unwrap();
                doc.add_line(b, c).unwrap();
                let (d, e) = (
                    doc.add_point(v(20.0003, y)),
                    doc.add_point(v(25.0, y + 1.0)),
                );
                doc.add_line(d, e).unwrap();
                let (f, g) = (doc.add_point(v(40.0, y)), doc.add_point(v(45.0, y + 1.0)));
                doc.add_line(f, g).unwrap();
            }
        });
        let t = std::time::Instant::now();
        let done = ed.simplify(None, &Options::new(TOL)).unwrap();
        let took = t.elapsed();
        println!("simplify {} curves: {took:?}", n * 4);
        assert_eq!(done.plan.made(Pass::Join), n);
        assert_eq!(done.plan.welds.len(), n);
        assert_eq!(done.before.len(), n * 3);
        assert_eq!(curves(&ed).len(), n * 3);
        assert!(took.as_secs_f64() < 5.0, "{took:?} for {} curves", n * 4);
    }
}

#[test]
fn what_changed_is_given_back_as_it_was() {
    let mut untouched = EntityId(0);
    let mut ed = drawn(|doc| {
        line(doc, v(0.0, 0.0), v(10.0, 0.0));
        line(doc, v(10.0, 0.0), v(20.0, 0.0));
        // A line whose end is a hair off, and one that nothing is wrong with.
        let (a, b) = (doc.add_point(v(20.0004, 0.0)), doc.add_point(v(30.0, 10.0)));
        doc.add_line(a, b).unwrap();
        untouched = line(doc, v(0.0, 50.0), v(10.0, 50.0));
    });
    let all = curves(&ed);
    let done = ed.simplify(None, &Options::new(TOL)).unwrap();
    // The two pieces and the line that was moved, as they were; not the one left alone.
    let expected: Vec<Shape> = all
        .iter()
        .filter(|(id, _)| *id != untouched)
        .map(|(_, s)| *s)
        .collect();
    assert_eq!(done.before, expected);
    // By pass: the two pieces under joining, the moved line under ends that miss.
    let by_pass: Vec<(Pass, usize)> = done.stages.iter().map(|(p, s)| (*p, s.len())).collect();
    assert_eq!(by_pass, [(Pass::Join, 2), (Pass::Gaps, 1)]);
    assert_eq!(curves(&ed).len(), 3);
}

#[test]
fn a_circle_that_is_not_to_change_stays_where_it_is() {
    // A line's end a hair from a point that is another line's end and a circle's centre;
    // only the lines are picked. Whichever point was made first, the circle stays.
    for centre_first in [true, false] {
        let mut picked = BTreeSet::new();
        let mut circle = EntityId(0);
        let mut ed = drawn(|doc| {
            let near = |doc: &mut Document| doc.add_point(v(0.0004, 0.0003));
            let (other, centre) = if centre_first {
                let c = doc.add_point(v(0.0, 0.0));
                (near(doc), c)
            } else {
                let o = near(doc);
                (o, doc.add_point(v(0.0, 0.0)))
            };
            circle = doc.add_circle(centre, 5.0).unwrap();
            let far = doc.add_point(v(20.0, 0.0));
            picked.insert(doc.add_line(centre, far).unwrap());
            let far = doc.add_point(v(-20.0, 7.0));
            picked.insert(doc.add_line(other, far).unwrap());
        });
        let done = ed.simplify(Some(&picked), &Options::new(TOL)).unwrap();
        assert_eq!(done.plan.welds.len(), 1, "centre first: {centre_first}");
        assert_eq!(
            ed.doc.shape(circle),
            Some(Shape::Circle {
                center: v(0.0, 0.0),
                radius: 5.0
            })
        );
        // The picked line came to the centre.
        assert_eq!(points(&ed), 3);
    }
}

#[test]
fn locked_geometry_nearby_does_not_stop_the_rest() {
    let mut ed = drawn(|doc| {
        segmented_circle(doc, v(100.0, 0.0), 10.0, 32);
        // A circle on a locked layer whose centre a free line ends at, and another free
        // line ending a hair from it.
        let layer = doc.add_layer(Layer::new("Locked"));
        let centre = doc.add_point(v(0.0, 0.0));
        let circle = doc.add_circle(centre, 5.0).unwrap();
        doc.set_entity_layer(circle, layer).unwrap();
        let far = doc.add_point(v(20.0, 0.0));
        doc.add_line(centre, far).unwrap();
        let (a, b) = (doc.add_point(v(0.0005, 0.0)), doc.add_point(v(-20.0, 7.0)));
        doc.add_line(a, b).unwrap();
        let mut l = doc.layer(layer).unwrap().clone();
        l.locked = true;
        doc.set_layer(layer, l);
    });
    let done = ed.simplify(None, &Options::new(TOL)).unwrap();
    assert_eq!(done.plan.made(Pass::Arcs), 1);
    assert_eq!(curves(&ed).len(), 1 + 3);
}

#[test]
fn a_grouped_lines_end_meets_another_but_stays_its_own_point() {
    let mut grouped = EntityId(0);
    let mut ed = drawn(|doc| {
        let (a, b) = (doc.add_point(v(0.0, 0.0)), doc.add_point(v(10.0, 0.0)));
        grouped = doc.add_line(a, b).unwrap();
        let (c, d) = (doc.add_point(v(10.0004, 0.0)), doc.add_point(v(20.0, 5.0)));
        doc.add_line(c, d).unwrap();
    });
    ed.doc.begin();
    ed.doc
        .add_group(drift_core::Group {
            name: "Group".into(),
            members: [grouped].into(),
        })
        .unwrap();
    assert!(ed.commit("Group"));
    assert!(ed.doc.group_of(grouped).is_some(), "the line is grouped");
    let done = ed.simplify(None, &Options::new(TOL)).unwrap();
    assert_eq!(done.plan.welds.len(), 1);
    // The ends are at one place, and still two points: the group's line ends at its own.
    assert_eq!(points(&ed), 4);
    let ends: Vec<Shape> = curves(&ed).into_iter().map(|(_, s)| s).collect();
    let (
        Shape::Line { b: first_end, .. },
        Shape::Line {
            a: second_start, ..
        },
    ) = (ends[0], ends[1])
    else {
        panic!("{ends:?}")
    };
    assert_eq!(first_end, second_start);
    // Again: they meet already, so there is nothing to do and no step for it.
    let depth = ed.history.undo_depth();
    assert!(
        ed.simplify(None, &Options::new(TOL))
            .unwrap()
            .plan
            .is_empty()
    );
    assert_eq!(ed.history.undo_depth(), depth);
}

#[test]
fn shapes_whose_open_ends_are_brought_together_become_one_figure() {
    let mut lines = Vec::new();
    let mut ed = Editor::default();
    // Two shapes drawn apart, each a figure of its own, an end of each a hair from the
    // other's; and a third that ends at a closed corner, which stays its own.
    for (a, b) in [(v(0.0, 0.0), v(10.0, 0.0)), (v(10.0003, 0.0), v(20.0, 5.0))] {
        ed.doc.begin();
        let (p, q) = (ed.doc.add_point(a), ed.doc.add_point(b));
        lines.push(ed.doc.add_line(p, q).unwrap());
        assert!(ed.commit("Line"));
    }
    let figure = |ed: &Editor, id: EntityId| ed.doc.figure_of(id);
    assert!(figure(&ed, lines[0]).is_some());
    assert_ne!(figure(&ed, lines[0]), figure(&ed, lines[1]));
    let done = ed.simplify(None, &Options::new(TOL)).unwrap();
    assert_eq!(done.plan.welds.len(), 1);
    assert_eq!(points(&ed), 3);
    assert_eq!(figure(&ed, lines[0]), figure(&ed, lines[1]));
    assert!(ed.undo());
    assert_ne!(figure(&ed, lines[0]), figure(&ed, lines[1]));
}

#[test]
fn an_arc_made_up_to_a_held_lines_end_leaves_that_end_untouched() {
    let mut held = EntityId(0);
    let mut ed = drawn(|doc| {
        // A third of a circle in 24 segments, and a line on from its last corner.
        let at = |k: usize| v(3.0, 7.0) + DVec2::from_angle(0.3 + 2.0 * k as f64 / 24.0) * 17.0;
        for k in 0..24 {
            line(doc, at(k), at(k + 1));
        }
        held = line(doc, at(24), at(24) + v(-9.0, 4.0));
    });
    let Some(EntityKind::Line { a, b }) = ed.doc.get(held).map(|e| e.kind) else {
        panic!("not a line")
    };
    ed.doc.begin();
    ed.doc
        .add_constraint(Constraint::Distance {
            a,
            b,
            value: ed.doc.point(a).unwrap().distance(ed.doc.point(b).unwrap()),
        })
        .unwrap();
    assert!(ed.commit("Dimension"));
    // (The last segment shares the dimensioned point, so it is held too: the arc is made
    // of the 23 before it, and ends at that segment's start.)
    let all: Vec<(EntityId, DVec2)> = ed
        .doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            EntityKind::Point(at) => Some((id, at)),
            _ => None,
        })
        .collect();
    let done = ed.simplify(None, &Options::new(TOL)).unwrap();
    assert_eq!(done.plan.made(Pass::Arcs), 1);
    assert_eq!(curves(&ed).len(), 3);
    // Every point still there is where it was, to the bit.
    let mut kept = 0;
    for (id, was) in all {
        if let Ok(now) = ed.doc.point(id) {
            assert_eq!(
                (now.x.to_bits(), now.y.to_bits()),
                (was.x.to_bits(), was.y.to_bits())
            );
            kept += 1;
        }
    }
    assert_eq!(kept, 4);
}

#[test]
fn a_third_shape_ending_where_two_were_joined_stays_its_own() {
    // Three lines drawn apart, an end of each within a hair of one place. The first two
    // become one shape; where they now meet is a corner of it, not an open end, so the
    // third stays a shape of its own (as it would, dragged there a line at a time).
    let mut lines = Vec::new();
    let mut ed = Editor::default();
    for (a, b) in [
        (v(0.0, 0.0), v(10.0, 0.0)),
        (v(10.0003, 0.0), v(20.0, 5.0)),
        (v(10.0, 0.0003), v(10.0, 20.0)),
    ] {
        ed.doc.begin();
        let (p, q) = (ed.doc.add_point(a), ed.doc.add_point(b));
        lines.push(ed.doc.add_line(p, q).unwrap());
        assert!(ed.commit("Line"));
    }
    let done = ed.simplify(None, &Options::new(TOL)).unwrap();
    assert_eq!(done.plan.removed(Pass::Gaps), 2);
    assert_eq!(points(&ed), 4);
    let figure = |id: EntityId| ed.doc.figure_of(id);
    assert_eq!(figure(lines[0]), figure(lines[1]));
    assert_ne!(figure(lines[0]), figure(lines[2]));
}

#[test]
fn in_an_open_group_nothing_outside_it_is_moved_or_rewired() {
    let (mut inside, mut outside) = (Vec::new(), EntityId(0));
    let mut ed = drawn(|doc| {
        // Two of the group's lines whose ends miss by a hair; a line outside the group
        // ends at the first one's end too.
        let (a, p) = (doc.add_point(v(-10.0, 0.0)), doc.add_point(v(0.0, 0.0)));
        inside.push(doc.add_line(a, p).unwrap());
        let far = doc.add_point(v(0.0, 30.0));
        outside = doc.add_line(p, far).unwrap();
        let (q, c) = (doc.add_point(v(0.0004, 0.0)), doc.add_point(v(10.0, 5.0)));
        inside.push(doc.add_line(q, c).unwrap());
        // And outside it, a circle in segments, which stays as it is.
        segmented_circle(doc, v(100.0, 0.0), 10.0, 32);
    });
    ed.doc.begin();
    let group = ed
        .doc
        .add_group(drift_core::Group {
            name: "Group".into(),
            members: inside.iter().copied().collect(),
        })
        .unwrap();
    assert!(ed.commit("Group"));
    ed.open_group = Some(group);
    let was = (ed.doc.get(outside).unwrap().kind, ed.doc.shape(outside));
    let done = ed.simplify(None, &Options::new(TOL)).unwrap();
    // The group's second line came to the shared point; the line outside is on the same
    // points, in the same place, and the circle is still 32 lines.
    assert_eq!(done.plan.welds.len(), 1);
    assert_eq!(done.plan.made(Pass::Arcs), 0);
    assert_eq!(
        (ed.doc.get(outside).unwrap().kind, ed.doc.shape(outside)),
        was
    );
    assert_eq!(curves(&ed).len(), 3 + 32);
    assert_eq!(
        ed.doc.shape(inside[1]),
        Some(Shape::Line {
            a: v(0.0, 0.0),
            b: v(10.0, 5.0)
        })
    );
}

#[test]
fn an_end_that_cannot_all_be_brought_over_stays_whole() {
    // Two lines end at one point, a hair from another line's end. One of the two is so
    // short that its other end is at that very place: brought over, it would have no
    // length. So neither is: the point stays, with both lines on it, and nothing is said
    // to have changed there.
    let (mut long, mut short) = (EntityId(0), EntityId(0));
    let mut ed = drawn(|doc| {
        let (into, far) = (doc.add_point(v(0.0, 0.0)), doc.add_point(v(-20.0, 0.0)));
        doc.add_line(into, far).unwrap();
        let q = doc.add_point(v(0.0, 0.0));
        let p = doc.add_point(v(0.0004, 0.0));
        short = doc.add_line(q, p).unwrap();
        let far = doc.add_point(v(20.0, 9.0));
        long = doc.add_line(p, far).unwrap();
    });
    let was = state(&ed);
    let kinds = (
        ed.doc.get(long).unwrap().kind,
        ed.doc.get(short).unwrap().kind,
    );
    // (With only ends brought together: otherwise the short line goes, as one with no
    // length or as a piece of the long one.)
    let options = Options::none(TOL).with(Pass::Gaps, true);
    let done = ed.simplify(None, &options).unwrap();
    // (The short line's other end, at the same place as the first line's, became it.)
    assert_eq!(done.plan.removed(Pass::Gaps), 1);
    assert_eq!(ed.doc.get(long).unwrap().kind, kinds.0);
    assert_eq!(
        ed.doc.shape(long),
        Some(Shape::Line {
            a: v(0.0004, 0.0),
            b: v(20.0, 9.0)
        })
    );
    assert!(ed.doc.get(short).is_some());
    assert_eq!(done.before.len(), 1, "only the short line changed");
    assert!(ed.undo());
    assert_eq!(state(&ed), was);
}

/// What a file brought in is simplified as the file it was: a curve of it drawn over one the
/// drawing had already stays (seen against the whole drawing, it would go as drawn twice),
/// and its own faults are still mended.
#[test]
fn imported_curves_are_simplified_among_themselves_alone() {
    let mut imported = BTreeSet::new();
    let mut ed = drawn(|doc| {
        // The drawing's own line; then, as from a file: the same line again, and a line in
        // two pieces.
        let (a, b) = (doc.add_point(v(0.0, 0.0)), doc.add_point(v(10.0, 0.0)));
        doc.add_line(a, b).unwrap();
        let (c, d) = (doc.add_point(v(0.0, 0.0)), doc.add_point(v(10.0, 0.0)));
        imported.insert(doc.add_line(c, d).unwrap());
        let (e, f, g) = (
            doc.add_point(v(0.0, 20.0)),
            doc.add_point(v(5.0, 20.0)),
            doc.add_point(v(10.0, 20.0)),
        );
        imported.insert(doc.add_line(e, f).unwrap());
        imported.insert(doc.add_line(f, g).unwrap());
    });
    // Against the drawing, the line drawn again would go too.
    let against = ed.simplify_plan(Some(&imported), &Options::new(TOL));
    assert_eq!(against.removed(Pass::Duplicates), 1);
    let done = ed.simplify_alone(&imported, &Options::new(TOL)).unwrap();
    assert_eq!(done.plan.removed(Pass::Duplicates), 0);
    assert_eq!(done.plan.removed(Pass::Join), 1);
    assert!(done.plan.welds.is_empty());
    assert_eq!(curves(&ed).len(), 3);
    assert_eq!(points(&ed), 6);
}

/// A hatch a file brought in on an outline in segments is still the hatch it came in as once
/// the outline is a circle: an area fill, as an import leaves its fills, on the one curve.
#[test]
fn an_imported_fill_stays_an_area_fill_when_its_outline_is_simplified() {
    let mut imported = BTreeSet::new();
    let mut ed = Editor::default();
    ed.doc.begin();
    let segments = segmented_circle(&mut ed.doc, v(0.0, 0.0), 20.0, 48);
    imported.extend(segments.iter().copied());
    let fill = ed.doc.add_fill(drift_core::Fill::new(
        segments,
        v(0.0, 0.0),
        drift_core::FillKind::Solid,
    ));
    assert!(ed.commit_import("Import"));
    assert!(ed.doc.fill(fill).unwrap().path.is_none());
    let done = ed.simplify_alone(&imported, &Options::new(TOL)).unwrap();
    assert_eq!(done.plan.made(Pass::Arcs), 1);
    let now = ed.doc.fill(fill).expect("the fill is still there");
    assert!(now.path.is_none(), "still an area fill");
    assert_eq!(now.boundary.len(), 1);
    assert_eq!(ed.doc.paths().count(), 0);
    let shapes = ed.fill_shapes();
    assert!(!shapes[&fill].lost);
    assert!((shapes[&fill].region.area - PI * 400.0).abs() < 0.5);
}

#[test]
fn segments_along_a_curve_become_beziers_and_what_ended_on_them_still_does() {
    use std::f64::consts::PI;
    let edge = |k: usize| {
        let t = k as f64 / 60.0;
        v(300.0 * t, 60.0 * (PI * t).sin().powi(2))
    };
    let mut ed = drawn(|doc| {
        // A closed shape whose top is a curve in 60 segments, and a rib up to that curve,
        // ending on one of its segments.
        let corners: Vec<EntityId> = (0..=60).map(|k| point(doc, edge(k))).collect();
        for pair in corners.windows(2) {
            doc.add_line(pair[0], pair[1]).unwrap();
        }
        let (a, b) = (point(doc, v(0.0, -50.0)), point(doc, v(300.0, -50.0)));
        doc.add_line(corners[0], a).unwrap();
        doc.add_line(a, b).unwrap();
        doc.add_line(b, corners[60]).unwrap();
        let on = (edge(22) + edge(23)) / 2.0;
        line(doc, v(on.x, -50.0), on);
        // A point on its own.
        point(doc, v(500.0, 500.0));
    });
    let regions = ed.regions().len();
    assert_eq!(regions, 2);
    let options = Options {
        strays: true,
        ..Options::new(0.3)
    };
    let done = ed.simplify(None, &options).unwrap();
    assert_eq!(done.strays, 1);
    assert_eq!(
        done.plan.removed(Pass::Curves) + done.plan.made(Pass::Curves),
        60
    );
    let shapes = curves(&ed);
    let beziers = shapes
        .iter()
        .filter(|(_, s)| matches!(s, Shape::Bezier { .. }))
        .count();
    assert_eq!(beziers, done.plan.made(Pass::Curves));
    assert_eq!(shapes.len(), 4 + beziers);
    // Every point left is used: the handles the curves were given, and no stray.
    let unused = ed
        .doc
        .iter()
        .filter(|(id, e)| e.kind.is_point() && ed.doc.users_of(*id).next().is_none());
    assert_eq!(unused.count(), 0);
    // The rib's end was put on the curve: the shape is still two areas.
    assert_eq!(done.plan.snaps.len(), 1);
    assert_eq!(ed.regions().len(), 2);
    // One step, and undo gives the drawing as it was.
    let after = state(&ed);
    ed.undo();
    assert_eq!(curves(&ed).len(), 64);
    ed.redo();
    assert_eq!(state(&ed), after);
}

/// Repair's tolerance mends what the chosen one leaves: a circle whose corners were written
/// to three decimals, a line in pieces, and (asked) a point on its own.
#[test]
fn the_repair_tolerance_mends_what_the_chosen_one_leaves() {
    let mut ed = drawn(|doc| {
        let round = |x: f64| (x * 1e3).round() / 1e3;
        let corners: Vec<EntityId> = (0..32)
            .map(|k| {
                let p = DVec2::from_angle(TAU * k as f64 / 32.0) * 10.0;
                point(doc, v(round(p.x), round(p.y)))
            })
            .collect();
        for k in 0..32 {
            doc.add_line(corners[k], corners[(k + 1) % 32]).unwrap();
        }
        let ends: Vec<EntityId> = [-30.0, -10.0, 5.0, 30.0]
            .iter()
            .map(|x| point(doc, v(*x, -20.0)))
            .collect();
        for k in 0..3 {
            doc.add_line(ends[k], ends[k + 1]).unwrap();
        }
        point(doc, v(80.0, 80.0));
    });
    let (subject, _) = ed.simplify_curves(None);
    let chosen = Editor::simplify_tolerance(&subject);
    let repair = Editor::repair_tolerance(&subject);
    // (A thousandth of the 60 mm the curves span: the point on its own is no part of it.)
    assert!(
        (repair - 0.06).abs() < 1e-12 && chosen < 1e-4,
        "{repair} {chosen}"
    );
    let taken = |plan: &Plan| -> usize { plan.changes.iter().map(|c| c.removed.len()).sum() };
    assert_eq!(taken(&ed.simplify_plan(None, &Options::new(chosen))), 2);
    let options = Options {
        strays: true,
        ..Options::new(repair)
    };
    assert_eq!(taken(&ed.simplify_plan(None, &options)), 33);
    // What a file brought in, among itself alone: the same.
    let all: BTreeSet<EntityId> = subject.iter().map(|c| c.id).collect();
    assert_eq!(taken(&ed.simplify_alone_plan(&all, &options)), 33);
    let done = ed.simplify(None, &options).unwrap();
    assert_eq!((curves(&ed).len(), done.strays), (2, 1));
    assert!(matches!(curves(&ed)[0].1, Shape::Circle { .. }));
}

/// The repair tolerance is no longer than a quarter of the drawing's short curves: a sheet
/// of finely drawn views is large, and its detail small.
#[test]
fn the_repair_tolerance_is_no_wider_than_the_drawings_detail_allows() {
    // 600 wide, every curve 20 long or more: a thousandth of its size.
    let coarse = drawn(|doc| {
        for k in 0..30 {
            let x = f64::from(k) * 20.0;
            line(doc, v(x, 0.0), v(x + 20.0, 0.0));
        }
    });
    let (curves, _) = coarse.simplify_curves(None);
    assert!((Editor::repair_tolerance(&curves) - 0.6).abs() < 1e-12);
    // As wide, with ribs drawn in pieces 0.3 long: a quarter of those.
    let fine = drawn(|doc| {
        line(doc, v(0.0, 0.0), v(600.0, 0.0));
        for k in 0..200 {
            let y = 10.0 + f64::from(k) * 0.3;
            line(doc, v(100.0, y), v(100.0, y + 0.3));
        }
    });
    let (curves, _) = fine.simplify_curves(None);
    assert!((Editor::repair_tolerance(&curves) - 0.075).abs() < 1e-9);
    // Never less than the tolerance Simplify chooses on its own account.
    assert!(Editor::repair_tolerance(&curves) >= Editor::simplify_tolerance(&curves));
}

/// An arc that meets the line into it a little off and is smooth at its other end becomes a
/// Bézier through the same ends in the drawing: the same curve entity's place, no centre
/// point left over, and both joints smooth (#1002).
#[test]
fn an_arc_a_little_off_its_line_becomes_a_bezier_in_the_drawing() {
    let on = |a: f64| DVec2::from_angle(a) * 40.0;
    let (s, e) = (on(0.0), on(TAU / 4.0));
    // Into its start two degrees off; out of its end, straight on.
    let into = DVec2::from_angle((90.0_f64 - 2.0).to_radians());
    let mut ed = drawn(|doc| {
        let (a, b) = (doc.add_point(s - into * 60.0), doc.add_point(s));
        doc.add_line(a, b).unwrap();
        let (c, end) = (doc.add_point(v(0.0, 0.0)), doc.add_point(e));
        doc.add_arc_exact(c, b, end).unwrap();
        let far = doc.add_point(e + v(-60.0, 0.0));
        doc.add_line(end, far).unwrap();
    });
    let done = ed.simplify(None, &Options::new(0.5)).unwrap();
    assert_eq!(done.plan.made(Pass::Smooth), 1, "{:?}", done.plan);
    let doc = &ed.doc;
    let kinds: Vec<&EntityKind> = doc.iter().map(|(_, e)| &e.kind).collect();
    let count = |f: fn(&EntityKind) -> bool| kinds.iter().filter(|k| f(k)).count();
    assert_eq!(count(|k| matches!(k, EntityKind::Arc { .. })), 0);
    assert_eq!(count(|k| matches!(k, EntityKind::Bezier { .. })), 1);
    assert_eq!(count(|k| matches!(k, EntityKind::Line { .. })), 2);
    // Its two ends and two handles, the lines' far ends, and nothing else: the centre went.
    assert_eq!(count(EntityKind::is_point), 6);
    let (_, curve) = doc
        .iter()
        .find(|(_, e)| matches!(e.kind, EntityKind::Bezier { .. }))
        .unwrap();
    let EntityKind::Bezier { a, c1, c2, b } = curve.kind else {
        unreachable!()
    };
    let p = [a, c1, c2, b].map(|id| doc.point(id).unwrap());
    assert!(p[0].distance(s) < 1e-9 && p[3].distance(e) < 1e-9);
    assert!((p[1] - p[0]).normalize().dot(into) > 1.0 - 1e-9);
    assert!((p[3] - p[2]).normalize().dot(v(-1.0, 0.0)) > 1.0 - 1e-9);
}
