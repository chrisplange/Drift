//! Geometry on a locked layer is pinned where it is: no relation moves it by a bit, met or
//! not, and one it can't meet is a conflict.

use std::collections::HashSet;

use drift_core::{Constraint, DVec2, Document, EntityId, Layer};
use proptest::prelude::*;

use crate::{Param, SolveOptions, SolveReport, solve};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn line(doc: &mut Document, a: DVec2, b: DVec2) -> [EntityId; 3] {
    let (a, b) = (doc.add_point(a), doc.add_point(b));
    [doc.add_line(a, b).unwrap(), a, b]
}

fn lock(doc: &mut Document, curves: &[EntityId]) {
    let layer = doc.add_layer(Layer {
        locked: true,
        ..Layer::new("Locked")
    });
    for &id in curves {
        doc.set_entity_layer(id, layer).unwrap();
    }
}

fn solved(doc: &mut Document) -> SolveReport {
    solve(
        doc,
        &SolveOptions {
            analyze: true,
            ..Default::default()
        },
    )
}

/// Where every locked point is, to the bit.
fn places(doc: &Document) -> Vec<(EntityId, [u64; 2])> {
    doc.locked_entities()
        .into_iter()
        .filter_map(|id| Some((id, doc.point(id).ok()?)))
        .map(|(id, p)| (id, [p.x.to_bits(), p.y.to_bits()]))
        .collect()
}

/// A relation that makes two coordinates one, between locked geometry that isn't at one
/// place, moved the second to the first and reported nothing. It conflicts, by its own id.
#[test]
fn a_merging_relation_locked_geometry_cannot_meet_is_a_conflict() {
    let mut doc = Document::new();
    let [g, a, b] = line(&mut doc, v(0.1, 0.2), v(30.3, 40.7));
    let [h, c, _] = line(&mut doc, v(50.7, -3.1), v(50.7, 90.9));
    lock(&mut doc, &[g, h]);
    for relation in [
        Constraint::Horizontal { line: g },
        Constraint::Vertical { line: g },
        Constraint::HorizontalPoints { a, b: c },
        Constraint::VerticalPoints { a: b, b: c },
        Constraint::Coincident { a, b: c },
    ] {
        let mut doc = doc.clone();
        let before = places(&doc);
        let cid = doc.add_constraint(relation).unwrap();
        let report = solved(&mut doc);
        assert_eq!(places(&doc), before, "{relation:?} moved locked geometry");
        assert_eq!(report.conflicts, vec![cid], "{relation:?}");
    }
}

/// A Fix that says a locked point is elsewhere conflicts; it doesn't move the point.
#[test]
fn a_lock_outranks_a_fix() {
    let mut doc = Document::new();
    let [g, a, _] = line(&mut doc, v(0.1, 0.2), v(30.3, 40.7));
    lock(&mut doc, &[g]);
    let before = places(&doc);
    let cid = doc
        .add_constraint(Constraint::Fix {
            point: a,
            at: v(5.0, 6.0),
        })
        .unwrap();
    let report = solved(&mut doc);
    assert_eq!(places(&doc), before);
    assert_eq!(report.conflicts, vec![cid]);
}

/// Locking a layer says nothing about the relations its geometry already meets: the same
/// ones are redundant as before the lock, and none conflicts, to a rounding error apart too
/// (which isn't evened out).
#[test]
fn locking_geometry_that_meets_its_relations_reports_nothing_new() {
    let mut doc = Document::new();
    let p = [
        v(100.0, 200.0),
        v(140.0, 200.0),
        v(140.0, 230.0),
        v(100.0, 230.0),
    ]
    .map(|at| doc.add_point(at));
    let l = [0, 1, 2, 3].map(|i| doc.add_line(p[i], p[(i + 1) % 4]).unwrap());
    for c in [
        Constraint::Horizontal { line: l[0] },
        Constraint::Vertical { line: l[1] },
        Constraint::Horizontal { line: l[2] },
        Constraint::Vertical { line: l[3] },
        Constraint::Fix {
            point: p[0],
            at: v(100.0, 200.0),
        },
        Constraint::FixY {
            point: p[1],
            y: 200.0,
        },
        Constraint::Distance {
            a: p[0],
            b: p[1],
            value: 40.0,
        },
    ] {
        doc.add_constraint(c).unwrap();
    }
    let open = crate::analyze(&doc);
    assert!(open.conflicts.is_empty());
    lock(&mut doc, &l);
    for (point, at) in [
        (p[0], v(100.0, 200.0)),
        (p[1], v(140.0, 200.0f64.next_up())),
    ] {
        doc.set_point(point, at).unwrap();
        let before = places(&doc);
        let report = solved(&mut doc);
        assert_eq!(places(&doc), before);
        assert!(
            report.converged && report.conflicts.is_empty(),
            "{report:?}"
        );
        // (A locked sketch's dimension over pinned points adds nothing either: as it was.)
        assert!(!report.redundant.iter().any(|c| c.0 <= 5), "{report:?}");
    }
}

/// Far from the origin, and on a short line, what isn't met is still a conflict.
#[test]
fn a_short_locked_line_far_out_off_its_relation_conflicts() {
    let mut doc = Document::new();
    let [g, ..] = line(&mut doc, v(1e6, 0.0), v(1e6 + 0.0005, 0.01));
    lock(&mut doc, &[g]);
    let cid = doc
        .add_constraint(Constraint::Vertical { line: g })
        .unwrap();
    assert_eq!(solved(&mut doc).conflicts, vec![cid]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn no_solve_moves_locked_geometry(
        points in prop::collection::vec((-60.0..60.0f64, -60.0..60.0f64), 2..12),
        relations in prop::collection::vec(prop::array::uniform4(0usize..1000), 1..14),
        drag in 0usize..1000,
        to in (-80.0..80.0f64, -80.0..80.0f64),
    ) {
        let mut doc = Document::new();
        let (mut p, mut l) = (Vec::new(), Vec::new());
        let ends = [
            (v(-20.3, -10.1), v(44.4, 63.2)),
            (v(15.7, -50.2), v(15.7, 80.6)),
        ];
        let drawn = points.windows(2).step_by(2);
        for (a, b) in ends
            .into_iter()
            .chain(drawn.map(|w| (v(w[0].0, w[0].1), v(w[1].0, w[1].1))))
            .filter(|(a, b)| a != b)
        {
            let [g, a, b] = line(&mut doc, a, b);
            l.push(g);
            p.extend([a, b]);
        }
        lock(&mut doc, &l[..2]);
        for &[kind, i, j, n] in &relations {
            let (a, b) = (p[i % p.len()], p[j % p.len()]);
            let (s, t) = (l[i % l.len()], l[j % l.len()]);
            let at = doc.point(a).unwrap();
            let _ = doc.add_constraint(match kind % 10 {
                0 => Constraint::Coincident { a, b },
                1 => Constraint::Horizontal { line: s },
                2 => Constraint::Vertical { line: s },
                3 => Constraint::HorizontalPoints { a, b },
                4 => Constraint::VerticalPoints { a, b },
                5 => Constraint::Collinear { a: s, b: t },
                6 => Constraint::Parallel { a: s, b: t },
                7 => Constraint::PointOnCurve { point: a, curve: t },
                8 => Constraint::FixX { point: a, x: at.x + n as f64 % 3.0 },
                _ => Constraint::Distance { a, b, value: 1.0 + n as f64 % 40.0 },
            });
        }
        let before = places(&doc);
        let mut whole = doc.clone();
        solved(&mut whole);
        prop_assert_eq!(places(&whole), before.clone());
        let locked: HashSet<EntityId> = doc.locked_entities().into_iter().collect();
        let free: Vec<EntityId> = p.iter().copied().filter(|id| !locked.contains(id)).collect();
        let grabbed = free[drag % free.len()];
        let part = crate::connected(&doc, [grabbed]);
        for scope in [None, Some(std::rc::Rc::new(part))] {
            let mut dragged = doc.clone();
            dragged.set_point(grabbed, v(to.0, to.1)).unwrap();
            solve(&mut dragged, &SolveOptions {
                dragged: vec![Param::X(grabbed), Param::Y(grabbed)],
                scope,
                ..Default::default()
            });
            prop_assert_eq!(places(&dragged), before.clone());
        }
    }
}
