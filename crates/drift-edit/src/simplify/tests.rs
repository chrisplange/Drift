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
    let plan = ed.simplify(None, &Options::new(TOL)).unwrap();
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
    assert!(ed.simplify(None, &Options::new(TOL)).unwrap().is_empty());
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
    assert!(ed.simplify(None, &Options::new(TOL)).unwrap().is_empty());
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
    let plan = ed.simplify(Some(&only), &Options::new(TOL)).unwrap();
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
    assert!(ed.simplify(None, &Options::new(TOL)).unwrap().is_empty());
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
    let held = ed.simplify_curves(None).iter().filter(|c| c.held).count();
    // (The other piece shares the dimensioned point, so it is held too.)
    assert_eq!(held, 2 + 32);
    assert!(ed.simplify(None, &Options::new(TOL)).unwrap().is_empty());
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
    let plan = ed.simplify(None, &Options::new(TOL)).unwrap();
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
    let plan = ed.simplify(None, &Options::new(TOL)).unwrap();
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
    let t = Editor::simplify_tolerance(&small.simplify_curves(None));
    assert!((t - 2e-4).abs() < 1e-12);
    // A site plan: capped, so a real gap of a hundredth stays open.
    let big = drawn(|doc| {
        line(doc, v(0.0, 0.0), v(5e6, 100.0));
    });
    let t = Editor::simplify_tolerance(&big.simplify_curves(None));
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
    let plan = ed.simplify(None, &Options::new(TOL)).unwrap();
    let text = summary(&plan, |mm| format!("{mm:.3} mm"));
    assert_eq!(
        text,
        "Simplified: 1 curve drawn twice removed, 1 piece joined, 1 arc made from 64 \
         segments. Arcs stand up to 0.012 mm off the segments they replace."
    );
    assert_eq!(
        summary(&Plan::default(), |_| String::new()),
        "Nothing to simplify"
    );
}
