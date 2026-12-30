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
                ed.scale_geometry(&[id], &points, v(80.0, 10.0), v(1.5, 1.5), false, &[]);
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
    assert!(ed.scale_geometry(&[drawn], &points, v(40.0, 45.0), v(1.5, 1.5), false, &[]));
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

/// A line from a locked end at (10, 40) to (50, 40), and a locked line from there down.
fn level_from_a_locked_end() -> (Editor, EntityId, [EntityId; 2], [EntityId; 3]) {
    let mut doc = Document::new();
    let locked = line(&mut doc, v(10.0, 0.0), v(10.0, 40.0));
    let far = doc.add_point(v(50.0, 40.0));
    let drawn = doc.add_line(locked[2], far).unwrap();
    lock(&mut doc, &[locked[0]]);
    let mut ed = Editor::new(doc);
    ed.prefs.auto_relations = false;
    (ed, drawn, [locked[2], far], locked)
}

/// A quarter turn of a curve with a locked end lands where it was previewed: the relations the
/// turn no longer meets are taken off and said so, not put back to pull the free end away, and
/// a dimension doesn't quietly take another value (PR #726's review).
#[test]
fn a_quarter_turn_with_a_locked_end_lands_where_it_was_turned_to() {
    let (_, drawn, [a, b], _) = level_from_a_locked_end();
    for c in [
        Constraint::Horizontal { line: drawn },
        Constraint::HorizontalPoints { a, b },
        Constraint::HorizontalDistance { a, b, value: 40.0 },
    ] {
        let (mut ed, drawn, [a, b], locked) = level_from_a_locked_end();
        let before = places(&ed, locked);
        ed.add_constraints("Relate", &[c]).unwrap();
        let points = ed.doc.defining_points([drawn]);
        ed.doc.begin();
        let (ok, removed) = ed.rotate_geometry(&[drawn], &points, v(30.0, 40.0), 90.0);
        assert!(ok);
        ed.restore_after_rotation(&removed, 90.0);
        assert!(ed.commit("Rotate"), "{c:?}: {:?}", ed.out.notice);
        assert!(
            ed.doc.point(b).unwrap().distance(v(30.0, 60.0)) < 1e-9,
            "{c:?}"
        );
        assert_eq!(ed.doc.point(a).unwrap(), v(10.0, 40.0));
        assert_eq!(places(&ed, locked), before);
        assert_eq!(ed.doc.constraints().count(), 0, "{c:?}");
        assert!(
            ed.out.info.as_deref().is_some_and(|i| i.contains("locked")),
            "{c:?}"
        );
    }
}

/// A relation between locked points isn't turned with the curves that share them.
#[test]
fn a_quarter_turn_leaves_relations_between_locked_points() {
    let (mut ed, drawn, [a, _], locked) = level_from_a_locked_end();
    ed.doc.begin();
    let far = ed.doc.add_point(v(50.0, 0.0));
    let low = ed.doc.add_line(locked[1], far).unwrap();
    let upright = ed
        .doc
        .add_constraint(Constraint::VerticalPoints { a: locked[1], b: a })
        .unwrap();
    assert!(ed.commit("Draw"));
    let ids = [drawn, low];
    let points = ed.doc.defining_points(ids);
    ed.doc.begin();
    let (ok, removed) = ed.rotate_geometry(&ids, &points, v(30.0, 20.0), 90.0);
    assert!(ok && removed.is_empty());
    ed.restore_after_rotation(&removed, 90.0);
    assert!(ed.commit("Rotate"), "{:?}", ed.out.notice);
    assert_eq!(
        ed.doc.constraint(upright),
        Some(&Constraint::VerticalPoints { a: locked[1], b: a })
    );
}

/// Edits that place ends themselves before they solve (a weld, a corner rounded or chamfered,
/// a circle resized) are undone where that would change what is locked, and say so; the same
/// edits go with the layer open.
#[test]
fn an_edit_that_would_change_locked_geometry_is_undone() {
    type Edit = fn(&mut Editor, [EntityId; 5]);
    let edits: [(&str, Edit); 5] = [
        ("weld", |ed, [_, _, a, loose, _]| {
            ed.selection = [a, loose].into();
            ed.set_active(Some(loose));
            let _ = ed.weld_points(crate::weld::WeldAt::Active);
        }),
        ("weld at centre", |ed, [_, _, a, loose, _]| {
            ed.selection = [a, loose].into();
            ed.set_active(None);
            let _ = ed.weld_points(crate::weld::WeldAt::Centre);
        }),
        ("fillet", |ed, [_, _, a, ..]| {
            let _ = ed.fillet(a, 5.0);
        }),
        ("chamfer", |ed, [_, _, a, ..]| {
            let _ = ed.chamfer(a, 5.0, 5.0);
        }),
        ("resize", |ed, [.., circle]| {
            ed.doc.begin();
            ed.doc.set_radius(circle, 9.0).unwrap();
            ed.commit("Resize");
        }),
    ];
    for (what, edit) in edits {
        for is_locked in [true, false] {
            let mut doc = Document::new();
            let l = line(&mut doc, v(10.0, 0.0), v(10.0, 40.0));
            let far = doc.add_point(v(50.0, 40.0));
            let m = doc.add_line(l[2], far).unwrap();
            let loose = doc.add_point(v(15.0, 60.0));
            let centre = doc.add_point(v(80.0, 0.0));
            let circle = doc.add_circle(centre, 4.0).unwrap();
            if is_locked {
                lock(&mut doc, &[l[0], circle]);
            }
            let mut ed = Editor::new(doc);
            ed.prefs.auto_relations = false;
            let before = ed.doc.clone();
            edit(&mut ed, [l[0], m, l[2], loose, circle]);
            assert_eq!(ed.doc == before, is_locked, "{what}, locked {is_locked}");
        }
    }
}

/// A fillet between a locked leg and an open one isn't resized: the locked leg would be cut
/// back or let out to meet it.
#[test]
fn a_fillet_on_a_locked_leg_is_not_resized() {
    for is_locked in [true, false] {
        let mut doc = Document::new();
        let l = line(&mut doc, v(0.0, 0.0), v(50.0, 0.0));
        let far = doc.add_point(v(50.0, 50.0));
        doc.add_line(l[2], far).unwrap();
        let mut ed = Editor::new(doc);
        ed.prefs.auto_relations = false;
        let arc = ed.fillet(l[2], 5.0).unwrap();
        ed.doc.begin();
        if is_locked {
            lock(&mut ed.doc, &[l[0]]);
        }
        ed.commit("Lock");
        let leg = ed.doc.shape(l[0]);
        let _ = ed.set_size(
            Constraint::Radius {
                curve: arc,
                value: 9.0,
            },
            "9",
        );
        assert_eq!(ed.doc.shape(l[0]) == leg, is_locked);
        let r = drift_solver::radius_of(&ed.doc, arc).unwrap();
        assert!((r - if is_locked { 5.0 } else { 9.0 }).abs() < 1e-9, "{r}");
    }
}

/// The checker doesn't close a gap by moving a locked end.
#[test]
fn a_fix_of_the_checkers_does_not_move_a_locked_end() {
    for is_locked in [true, false] {
        let mut doc = Document::new();
        let l = line(&mut doc, v(0.0, 0.0), v(50.0, 0.0));
        let m = line(&mut doc, v(50.01, 0.0), v(50.0, 50.0));
        if is_locked {
            lock(&mut doc, &[l[0]]);
        }
        let mut ed = Editor::new(doc);
        ed.prefs.auto_relations = false;
        let fixed = ed.fix_issue(&crate::checker::Issue::Gap {
            keep: m[1],
            join: l[2],
            distance: 0.01,
        });
        assert_eq!(fixed, !is_locked);
        let end = if is_locked { 50.0 } else { 50.01 };
        assert_eq!(ed.doc.shape(l[0]).map(|s| s.bounds().max.x), Some(end));
    }
}

/// Calibrating an import scales what it brought on locked layers with the rest, as importing
/// put it there, and an option's saved sketch comes back whole: neither is an edit of locked
/// geometry (PR #726's second review).
#[test]
fn an_import_calibrated_and_an_option_applied_change_locked_geometry() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.doc.begin();
    let locked = line(&mut ed.doc, v(0.0, 0.0), v(10.0, 0.0));
    let open = line(&mut ed.doc, v(0.0, 5.0), v(10.0, 5.0));
    lock(&mut ed.doc, &[locked[0]]);
    assert!(ed.commit_import("Import"));
    let option = ed.save_option("Small", true);
    ed.last_import = Some(crate::underlays::Imported {
        entities: vec![locked[0], open[0]],
        ..Default::default()
    });
    let k = ed
        .calibrate_import(v(0.0, 0.0), v(10.0, 0.0), 1000.0)
        .unwrap();
    assert_eq!(k, 100.0);
    assert_eq!(places(&ed, locked)[1], v(1000.0, 0.0));
    assert_eq!(places(&ed, open)[1], v(1000.0, 500.0));
    ed.apply_variant(option).unwrap();
    assert_eq!(places(&ed, locked)[1], v(10.0, 0.0));
}

/// The same option applied before the last edit's fills have followed it: it goes on being a saved
/// state put back while they do, and ends as it does with nothing to wait for (PR #862's review).
#[test]
fn an_option_that_moves_locked_geometry_applies_while_fills_wait() {
    let applied = |wait: bool| {
        let mut ed = Editor::default();
        ed.prefs.auto_relations = false;
        ed.doc.begin();
        let corners = [v(0.0, 0.0), v(100.0, 0.0), v(100.0, 100.0), v(0.0, 100.0)];
        let ps = corners.map(|p| ed.doc.add_point(p));
        let sides = [0, 1, 2, 3].map(|i| ed.doc.add_line(ps[i], ps[(i + 1) % 4]).unwrap());
        let solid = drift_core::FillKind::Solid;
        let fill = drift_core::Fill::new(sides.to_vec(), v(50.0, 50.0), solid);
        ed.doc.add_fill(fill);
        let fixed = line(&mut ed.doc, v(300.0, 0.0), v(400.0, 0.0));
        lock(&mut ed.doc, &[fixed[0]]);
        assert!(ed.commit_import("Square"));
        let option = ed.save_option("As drawn", true);
        let layer = ed.doc.get(fixed[0]).unwrap().layer;
        let set_locked = |ed: &mut Editor, locked: bool| {
            ed.doc.begin();
            let mut l = ed.doc.layer(layer).unwrap().clone();
            l.locked = locked;
            ed.doc.set_layer(layer, l);
            assert!(ed.commit("Lock"));
        };
        set_locked(&mut ed, false);
        ed.doc.begin();
        ed.doc.set_point(fixed[2], v(450.0, 30.0)).unwrap();
        assert!(ed.commit("Move"));
        set_locked(&mut ed, true);
        ed.areas.defer = Some(wait);
        ed.doc.begin();
        ed.doc.set_point(ps[2], v(140.0, 140.0)).unwrap();
        assert!(ed.commit("Move"));
        assert_eq!(ed.areas.pending.is_some(), wait);
        let applied = ed.apply_variant(option);
        assert_eq!(applied, Ok(()), "{:?}", ed.out.notice);
        ed.settle_areas();
        assert_eq!(places(&ed, fixed)[1], v(400.0, 0.0));
        assert_eq!(ed.doc.point(ps[2]), Ok(v(100.0, 100.0)));
        // One step, whole: back to where both edits had left things, and forward again.
        let after = ed.doc.clone();
        assert!(ed.undo());
        assert_eq!(places(&ed, fixed)[1], v(450.0, 30.0));
        assert_eq!(ed.doc.point(ps[2]), Ok(v(140.0, 140.0)));
        assert!(ed.redo());
        assert!(ed.doc == after);
        let fills: Vec<_> = after
            .fills()
            .map(|(id, f)| (id, f.boundary.clone()))
            .collect();
        let curves: Vec<_> = after.iter().map(|(id, e)| (id, *e)).collect();
        (curves, fills)
    };
    let (waited, not) = (applied(true), applied(false));
    assert_eq!(waited, not);
}

/// A fillet that would use up a whole locked side is refused, as one that shortens it is.
#[test]
fn a_fillet_does_not_use_up_a_locked_side() {
    for is_locked in [true, false] {
        let mut doc = Document::new();
        let l = line(&mut doc, v(0.0, 0.0), v(10.0, 0.0));
        let far = doc.add_point(v(10.0, 60.0));
        doc.add_line(l[2], far).unwrap();
        if is_locked {
            lock(&mut doc, &[l[0]]);
        }
        let mut ed = Editor::new(doc);
        ed.prefs.auto_relations = false;
        assert_eq!(ed.fillet(l[2], 10.0).is_err(), is_locked);
        assert_eq!(ed.doc.contains(l[0]), is_locked);
    }
}

/// A line drawn from a wall's corner by an older build has a point of its own once opened
/// (#313): the wall made again thicker leaves it where it is, locked or not.
#[test]
fn a_wall_does_not_take_a_line_with_its_corner() {
    for is_locked in [true, false] {
        let mut doc = Document::new();
        let [centre, ..] = line(&mut doc, v(0.0, 0.0), v(100.0, 0.0));
        let path = doc
            .add_path(drift_core::Path {
                curves: vec![centre],
                closed: false,
            })
            .unwrap();
        let wall = doc
            .add_wall(drift_core::Wall::new(path, 10.0, LayerId::DEFAULT))
            .unwrap();
        drift_geom::walls::regenerate(&mut doc);
        let corner = doc
            .iter()
            .find(|(id, e)| {
                matches!(e.kind, drift_core::EntityKind::Point(p) if p == v(100.0, 5.0))
                    && doc.generated_entities().contains(id)
            })
            .map(|(id, _)| id)
            .unwrap();
        let far = doc.add_point(v(150.0, 60.0));
        let drawn = doc.add_line(corner, far).unwrap();
        if is_locked {
            lock(&mut doc, &[drawn]);
        }
        let mut ed = Editor::new(doc);
        ed.prefs.auto_relations = false;
        let before = ed.doc.shape(drawn);
        let _ = ed.set_wall_thickness(&[wall], "20 mm");
        assert_eq!(ed.doc.shape(drawn), before);
        let t = ed.doc.wall(wall).unwrap().thickness;
        assert_eq!(t, 20.0);
        // (The edit after finds the walls as they are.)
        ed.doc.begin();
        ed.doc.add_point(v(-50.0, -50.0));
        assert!(ed.commit("Point"));
        assert_eq!(ed.doc.shape(drawn), before);
    }
}

/// Moving geometry and locking its layer in one step is the user's to do; and far from the
/// origin a small change is still one.
#[test]
fn what_counts_as_locked_and_as_changed() {
    let mut ed = Editor::default();
    ed.prefs.auto_relations = false;
    ed.doc.begin();
    let l = line(&mut ed.doc, v(0.0, 0.0), v(10.0, 0.0));
    let layer = ed.doc.add_layer(Layer::new("L"));
    ed.doc.set_entity_layer(l[0], layer).unwrap();
    assert!(ed.commit("Line"));
    ed.doc.begin();
    ed.doc.set_point(l[2], v(20.0, 0.0)).unwrap();
    let mut locked = ed.doc.layer(layer).unwrap().clone();
    locked.locked = true;
    ed.doc.set_layer(layer, locked);
    assert!(ed.commit("Move and lock"));
    let mut doc = Document::new();
    let far = line(&mut doc, v(1e8, 0.0), v(1e8, 10.0));
    lock(&mut doc, &[far[0]]);
    let mut ed = Editor::new(doc);
    ed.doc.begin();
    ed.doc.set_point(far[2], v(1e8 + 0.05, 10.0)).unwrap();
    assert!(!ed.commit("Move"));
}
