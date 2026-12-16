//! Geometry on a locked layer stays where it is, whatever is related to it or drawn from it:
//! a relation it can't meet conflicts, and a move of a curve sharing a point with it stretches
//! the curve.

use std::collections::BTreeSet;

use drift_core::{Constraint, DVec2, Document, EntityId, Layer, LayerId};
use drift_solver::Param;

use crate::editor::Editor;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn line(doc: &mut Document, a: DVec2, b: DVec2) -> [EntityId; 3] {
    let (a, b) = (doc.add_point(a), doc.add_point(b));
    [doc.add_line(a, b).unwrap(), a, b]
}

fn lock(doc: &mut Document, curves: &[EntityId]) -> LayerId {
    let layer = doc.add_layer(Layer {
        locked: true,
        ..Layer::new("Locked")
    });
    for &id in curves {
        doc.set_entity_layer(id, layer).unwrap();
    }
    layer
}

/// A locked slanted line; from its far end, on an open layer, a line and an arc that ends
/// there.
struct Shared {
    ed: Editor,
    locked: [EntityId; 3],
    drawn: EntityId,
    far: EntityId,
    arc: EntityId,
    centre: EntityId,
}

fn shared() -> Shared {
    let mut doc = Document::new();
    let locked = line(&mut doc, v(0.1, 0.2), v(30.3, 40.7));
    let far = doc.add_point(v(70.0, 50.0));
    let drawn = doc.add_line(locked[2], far).unwrap();
    let centre = doc.add_point(v(30.3, 60.7));
    let start = doc.add_point(v(50.3, 60.7));
    let arc = doc.add_arc(centre, start, locked[2]).unwrap();
    doc.set_point(locked[2], v(30.3, 40.7)).unwrap();
    lock(&mut doc, &[locked[0]]);
    let mut ed = Editor::new(doc);
    ed.prefs.auto_relations = false;
    Shared {
        ed,
        locked,
        drawn,
        far,
        arc,
        centre,
    }
}

fn places(ed: &Editor, [_, a, b]: [EntityId; 3]) -> [DVec2; 2] {
    [a, b].map(|p| ed.doc.point(p).unwrap())
}

#[test]
fn a_drag_of_a_curve_sharing_a_locked_end_stretches_it() {
    let s = shared();
    for grabbed in [
        vec![s.drawn],
        vec![s.arc],
        vec![s.centre],
        vec![s.drawn, s.arc],
        vec![s.far, s.locked[2]],
    ] {
        let Shared { mut ed, locked, .. } = shared();
        let before = places(&ed, locked);
        let dragged: Vec<Param> = ed
            .doc
            .defining_points(grabbed.iter().copied())
            .into_iter()
            .flat_map(Param::point)
            .collect();
        ed.doc.begin();
        for k in 1..8 {
            let _ = ed.drag(
                &grabbed,
                v(f64::from(k) * 1.5, f64::from(k) * -0.9),
                &dragged,
            );
            assert_eq!(places(&ed, locked), before, "{grabbed:?} frame {k}");
        }
        ed.commit("Drag");
        assert_eq!(places(&ed, locked), before, "{grabbed:?} committed");
    }
    // (The line's own end goes all the way.)
    let Shared {
        mut ed, drawn, far, ..
    } = shared();
    let dragged: Vec<Param> = ed
        .doc
        .defining_points([drawn])
        .into_iter()
        .flat_map(Param::point)
        .collect();
    ed.doc.begin();
    assert!(ed.drag(&[drawn], v(5.0, 3.0), &dragged));
    assert!((ed.doc.point(far).unwrap() - v(75.0, 53.0)).length() < 1e-9);
}

#[test]
fn a_nudge_of_a_curve_sharing_a_locked_end_stretches_it() {
    let Shared {
        mut ed,
        locked,
        drawn,
        far,
        ..
    } = shared();
    let before = places(&ed, locked);
    ed.selection = [drawn].into();
    assert_eq!(ed.nudge(v(1.0, 0.0)), Some(true));
    assert_eq!(places(&ed, locked), before);
    assert!((ed.doc.point(far).unwrap() - v(71.0, 50.0)).length() < 1e-9);
}

#[test]
fn turning_or_scaling_a_curve_leaves_the_locked_end_it_shares() {
    for scale in [false, true] {
        for arc in [false, true] {
            let s = shared();
            let (mut ed, locked) = (s.ed, s.locked);
            let id = if arc { s.arc } else { s.drawn };
            let before = places(&ed, locked);
            let points: BTreeSet<EntityId> = ed.doc.defining_points([id]);
            ed.doc.begin();
            if scale {
                ed.scale_geometry(&[id], &points, v(80.0, 10.0), v(1.5, 1.5), false);
            } else {
                ed.rotate_geometry(&[id], &points, v(80.0, 10.0), 20.0);
            }
            assert_eq!(places(&ed, locked), before, "scale {scale} arc {arc}");
            ed.commit("Turn or scale");
            assert_eq!(places(&ed, locked), before, "scale {scale} arc {arc}");
        }
    }
}

/// The rest of the curve goes where the scale puts it, the locked end apart: the box's
/// anchor, which a locked end moves about in it, isn't put back by shifting the free end.
#[test]
fn scaling_a_curve_sharing_a_locked_end_puts_its_other_end_where_it_says() {
    let Shared {
        mut ed, drawn, far, ..
    } = shared();
    let points = ed.doc.defining_points([drawn]);
    ed.doc.begin();
    assert!(ed.scale_geometry(&[drawn], &points, v(40.0, 45.0), v(1.5, 1.5), false));
    let at = ed.doc.point(far).unwrap();
    assert!(at.distance(v(85.0, 52.5)) < 1e-9, "{at}");
}

/// What fixes the locked end isn't turned with the curve either: turned, it would say the
/// end is elsewhere and the turn would be refused.
#[test]
fn turning_a_curve_leaves_a_fix_on_the_locked_end_it_shares() {
    let at = v(30.3, 40.7);
    let end = shared().locked[2];
    for fix in [
        Constraint::Fix { point: end, at },
        Constraint::FixX {
            point: end,
            x: at.x,
        },
    ] {
        let Shared { mut ed, drawn, .. } = shared();
        ed.add_constraints("Fix", &[fix]).unwrap();
        let points = ed.doc.defining_points([drawn]);
        ed.doc.begin();
        let (ok, _) = ed.rotate_geometry(&[drawn], &points, v(80.0, 10.0), 20.0);
        assert!(ok, "{fix:?}");
        assert!(ed.doc.constraints().any(|(_, c)| *c == fix), "{fix:?}");
        assert_eq!(ed.doc.point(end).unwrap(), at);
    }
}

/// A relation that makes two coordinates one, where a locked layer holds them apart.
#[test]
fn a_relation_locked_geometry_cannot_meet_is_refused() {
    let Shared { mut ed, locked, .. } = shared();
    let before = places(&ed, locked);
    let other = ed.doc.add_point(v(9.0, 9.0));
    for relation in [
        Constraint::Vertical { line: locked[0] },
        Constraint::Horizontal { line: locked[0] },
        Constraint::VerticalPoints {
            a: locked[1],
            b: locked[2],
        },
    ] {
        assert!(
            ed.add_constraints("Relate", &[relation]).is_err(),
            "{relation:?}"
        );
        assert_eq!(places(&ed, locked), before, "{relation:?}");
    }
    // What it can meet moves the other side.
    ed.add_constraints(
        "Coincident",
        &[Constraint::Coincident {
            a: locked[2],
            b: other,
        }],
    )
    .unwrap();
    assert_eq!(ed.doc.point(other).unwrap(), before[1]);
    assert_eq!(places(&ed, locked), before);
}
