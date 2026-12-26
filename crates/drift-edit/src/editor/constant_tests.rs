//! Constants ([`drift_core::Document::constants`]) in the editor: what relates to a guide
//! follows it, and no edit, drag or commit moves the guide.

use drift_core::{Constraint, DVec2, Document, EntityId};

use crate::editor::Editor;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn line(doc: &mut Document, a: DVec2, b: DVec2) -> [EntityId; 3] {
    let (a, b) = (doc.add_point(a), doc.add_point(b));
    [doc.add_line(a, b).unwrap(), a, b]
}

/// A slanted guide and a line of the user's beside it.
fn guide_and_line() -> (Editor, [EntityId; 3], [EntityId; 3]) {
    let mut doc = Document::new();
    let guide = line(&mut doc, v(0.1, 0.2), v(30.3, 90.7));
    let own = line(&mut doc, v(40.0, 10.0), v(60.0, 12.0));
    doc.set_constants([guide[0]]);
    let mut ed = Editor::new(doc);
    ed.prefs.auto_relations = false;
    (ed, guide, own)
}

fn places(ed: &Editor, [_, a, b]: [EntityId; 3]) -> [DVec2; 2] {
    [a, b].map(|p| ed.doc.point(p).unwrap())
}

/// Relations to a guide move the other side, in whichever order they name the two; one only
/// the guide could meet is refused.
#[test]
fn relations_to_a_guide_leave_it_where_it_is() {
    let (mut ed, guide, own) = guide_and_line();
    let before = places(&ed, guide);
    ed.add_constraints(
        "Coincident",
        &[Constraint::Coincident {
            a: own[1],
            b: guide[1],
        }],
    )
    .unwrap();
    ed.add_constraints(
        "Parallel",
        &[Constraint::Parallel {
            a: own[0],
            b: guide[0],
        }],
    )
    .unwrap();
    assert_eq!(places(&ed, guide), before);
    assert_eq!(ed.doc.point(own[1]).unwrap(), before[0]);
    for refused in [
        Constraint::Vertical { line: guide[0] },
        Constraint::Distance {
            a: guide[1],
            b: guide[2],
            value: 50.0,
        },
    ] {
        assert!(
            ed.add_constraints("Refused", &[refused]).is_err(),
            "{refused:?}"
        );
        assert_eq!(places(&ed, guide), before, "{refused:?}");
    }
    assert!(ed.undo() && ed.undo());
    assert_eq!(places(&ed, guide), before);
}

/// A drag of what is held to a guide, as far as a whole turn of the pointer round it, frame
/// by frame and committed: the guide stays to the bit, and the relations hold.
#[test]
fn a_drag_of_what_a_guide_holds_leaves_the_guide() {
    for held in [
        // A line on the guide, one square to it, one joined to its end.
        vec![Constraint::Collinear {
            a: EntityId(3),
            b: EntityId(6),
        }],
        vec![Constraint::Perpendicular {
            a: EntityId(3),
            b: EntityId(6),
        }],
        vec![
            Constraint::Coincident {
                a: EntityId(2),
                b: EntityId(4),
            },
            Constraint::Distance {
                a: EntityId(4),
                b: EntityId(5),
                value: 25.0,
            },
        ],
    ] {
        let (mut ed, guide, own) = guide_and_line();
        assert_eq!((guide[0], own[0]), (EntityId(3), EntityId(6)));
        let before = places(&ed, guide);
        ed.add_constraints("Hold", &held).unwrap();
        for grabbed in [vec![own[1]], vec![own[2]], vec![own[1], own[2]]] {
            ed.doc.begin();
            for k in 0..24 {
                let turn = f64::from(k) * std::f64::consts::TAU / 24.0;
                let _ = ed.drag(&grabbed, DVec2::from_angle(turn) * 45.0, &[]);
                assert_eq!(places(&ed, guide), before, "{held:?} frame {k}");
            }
            assert!(ed.commit("Drag"));
            assert_eq!(places(&ed, guide), before, "{held:?} committed");
            assert!(ed.analysis().conflicts.is_empty());
        }
    }
}

/// Curves drawn from a guide's end, with no relation: dragged by the far point, whole, or
/// with the guide's own end, they stretch, and the guide's end isn't taken along. (A drag
/// moves what it is given and then solves, which pins a constant where it finds it.)
#[test]
fn a_drag_of_curves_from_a_guides_end_leaves_the_guide() {
    let (mut ed, guide, own) = guide_and_line();
    let before = places(&ed, guide);
    ed.doc.begin();
    let drawn = ed.doc.add_line(guide[2], own[2]).unwrap();
    let centre = ed.doc.add_point(v(30.3, 110.7));
    let start = ed.doc.add_point(v(50.3, 110.7));
    let arc = ed.doc.add_arc(centre, start, guide[2]).unwrap();
    assert!(ed.commit("Curves"));
    assert_eq!(places(&ed, guide), before);
    for grabbed in [
        vec![own[2]],
        vec![drawn],
        vec![own[2], guide[2]],
        vec![arc],
        vec![centre],
        vec![start],
        vec![drawn, arc],
    ] {
        let dragged: Vec<_> = ed
            .doc
            .defining_points(grabbed.iter().copied())
            .into_iter()
            .flat_map(drift_solver::Param::point)
            .collect();
        ed.doc.begin();
        for k in 1..10 {
            let by = v(f64::from(k) * 1.7, f64::from(k) * -1.3);
            let _ = ed.drag(&grabbed, by, &dragged);
            assert_eq!(places(&ed, guide), before, "{grabbed:?} frame {k}");
        }
        ed.commit("Drag");
        assert_eq!(places(&ed, guide), before, "{grabbed:?} committed");
    }
}

/// A guide's end never becomes another point, which would put the guide there: dropped on one
/// (the merge a drop makes), welded at the centre between them, or joined by the checker. The
/// user's end can become the guide's.
#[test]
fn a_guides_end_never_becomes_another_point() {
    for own_first in [false, true] {
        let mut doc = Document::new();
        let (a, b) = ((v(0.0, 0.0), v(0.0, 20.0)), (v(30.0, 20.0), v(60.0, 25.0)));
        let (guide, own) = if own_first {
            let own = line(&mut doc, b.0, b.1);
            (line(&mut doc, a.0, a.1), own)
        } else {
            (line(&mut doc, a.0, a.1), line(&mut doc, b.0, b.1))
        };
        doc.set_constants([guide[0]]);
        let mut ed = Editor::new(doc);
        ed.prefs.auto_relations = false;
        let before = places(&ed, guide);
        let content = ed.doc.clone();
        assert!(ed.doc.merge_points(guide[2], own[1]).is_err());
        ed.selection = [guide[2], own[1]].into();
        ed.set_active(None);
        assert!(ed.weld_points(crate::weld::WeldAt::Centre).is_err());
        ed.set_active(Some(own[1]));
        assert!(ed.weld_points(crate::weld::WeldAt::Active).is_err());
        assert_eq!(ed.doc, content, "nothing changed");
        ed.selection = [guide[2], own[1]].into();
        ed.set_active(Some(guide[2]));
        assert_eq!(
            ed.weld_points(crate::weld::WeldAt::Active).unwrap(),
            guide[2]
        );
        assert_eq!(places(&ed, guide), before);
        assert!(!ed.doc.contains(own[1]));
    }
}

/// A constant circle keeps its size too: its rim can't be dragged.
#[test]
fn a_constant_circle_is_not_resized() {
    let mut doc = Document::new();
    let c = doc.add_point(v(5.0, 5.0));
    let circle = doc.add_circle(c, 10.0).unwrap();
    doc.set_constants([circle]);
    let mut ed = Editor::new(doc);
    ed.doc.begin();
    assert!(!ed.drag_radius(circle, 17.0));
    assert_eq!(drift_solver::radius_of(&ed.doc, circle), Some(10.0));
}

/// The checker joins a user's end to a guide's whichever is older, and whichever way a line of
/// no length between them was drawn.
#[test]
fn the_checker_joins_ends_at_a_guide() {
    use crate::checker::Issue;
    for swap in [false, true] {
        let (mut ed, guide, own) = guide_and_line();
        let before = places(&ed, guide);
        ed.doc.begin();
        ed.doc.set_point(own[1], before[0] + v(1e-4, 0.0)).unwrap();
        assert!(ed.commit("Near"));
        let (keep, join) = if swap {
            (own[1], guide[1])
        } else {
            (guide[1], own[1])
        };
        assert!(ed.fix_issue(&Issue::Gap {
            keep,
            join,
            distance: 1e-4,
        }));
        assert!(ed.doc.contains(guide[1]) && !ed.doc.contains(own[1]));
        assert_eq!(places(&ed, guide), before);

        let (mut ed, guide, own) = guide_and_line();
        ed.doc.begin();
        ed.doc.set_point(own[1], before[0] + v(1e-9, 0.0)).unwrap();
        let (a, b) = if swap {
            (own[1], guide[1])
        } else {
            (guide[1], own[1])
        };
        let tiny = ed.doc.add_line(a, b).unwrap();
        assert!(ed.commit("Tiny"));
        assert!(ed.fix_issue(&Issue::ZeroLength { curve: tiny }));
        assert!(!ed.doc.contains(tiny) && !ed.doc.contains(own[1]));
        assert_eq!(places(&ed, guide), before);
    }
}

/// A level line from a guide's end at (10, 40) to (50, 40), the guide running down from there.
fn level_from_a_guide() -> (Editor, EntityId, [EntityId; 2], [EntityId; 3]) {
    let mut doc = Document::new();
    let guide = line(&mut doc, v(10.0, 0.0), v(10.0, 40.0));
    let far = doc.add_point(v(50.0, 40.0));
    let drawn = doc.add_line(guide[2], far).unwrap();
    doc.set_constants([guide[0]]);
    let mut ed = Editor::new(doc);
    ed.prefs.auto_relations = false;
    (ed, drawn, [guide[2], far], guide)
}

/// Turned, scaled or nudged, a line that shares a guide's end stretches, its other end where
/// the move says; a quarter turn takes off a level relation it no longer meets.
#[test]
fn moves_of_a_line_at_a_guides_end_stretch_it() {
    type Move = fn(&mut Editor, EntityId);
    let moves: [(&str, Move, DVec2); 4] = [
        (
            "turn",
            |ed, id| {
                let points = ed.doc.defining_points([id]);
                ed.doc.begin();
                assert!(ed.rotate_geometry(&[id], &points, v(50.0, 0.0), 180.0).0);
                assert!(ed.commit("Rotate"));
            },
            v(50.0, -40.0),
        ),
        (
            "quarter turn",
            |ed, id| {
                ed.add_constraints("Level", &[Constraint::Horizontal { line: id }])
                    .unwrap();
                let points = ed.doc.defining_points([id]);
                ed.doc.begin();
                let (ok, removed) = ed.rotate_geometry(&[id], &points, v(30.0, 40.0), 90.0);
                assert!(ok);
                ed.restore_after_rotation(&removed, 90.0);
                assert!(ed.commit("Rotate"));
                assert_eq!(ed.doc.constraints().count(), 0);
            },
            v(30.0, 60.0),
        ),
        (
            "scale",
            |ed, id| {
                let points = ed.doc.defining_points([id]);
                ed.doc.begin();
                assert!(ed.scale_geometry(&[id], &points, v(30.0, 0.0), v(2.0, 2.0), false, &[]));
                assert!(ed.commit("Scale"));
            },
            v(70.0, 80.0),
        ),
        (
            "nudge",
            |ed, id| {
                ed.selection = [id].into();
                assert_eq!(ed.nudge(v(1.0, 2.0)), Some(true));
            },
            v(51.0, 42.0),
        ),
    ];
    for (what, go, to) in moves {
        let (mut ed, drawn, [_, far], guide) = level_from_a_guide();
        let before = places(&ed, guide);
        go(&mut ed, drawn);
        assert_eq!(places(&ed, guide), before, "{what}");
        assert!(ed.doc.point(far).unwrap().distance(to) < 1e-9, "{what}");
    }
}

/// Edits that place ends themselves before they solve are undone where they would move a
/// guide, and say so.
#[test]
fn an_edit_that_would_move_a_guide_is_undone() {
    for what in ["fillet", "used up", "chamfer", "resized fillet", "by hand"] {
        for constant in [true, false] {
            let (mut ed, _, [corner, _], guide) = level_from_a_guide();
            ed.doc.set_constants([]);
            let arc = (what == "resized fillet").then(|| ed.fillet(corner, 5.0).unwrap());
            ed.doc.set_constants(constant.then_some(guide[0]));
            let (before, shape) = (ed.doc.clone(), ed.doc.shape(guide[0]));
            match what {
                "fillet" => drop(ed.fillet(corner, 5.0)),
                "used up" => drop(ed.fillet(corner, 40.0)),
                "chamfer" => drop(ed.chamfer(corner, 5.0, 5.0)),
                "resized fillet" => {
                    let curve = arc.unwrap();
                    let _ = ed.set_size(Constraint::Radius { curve, value: 9.0 }, "9");
                }
                _ => {
                    ed.doc.begin();
                    ed.doc.set_point(corner, v(12.0, 41.0)).unwrap();
                    assert_eq!(ed.commit("Move"), !constant);
                    let notice = ed.out.notice.as_deref().unwrap_or_default();
                    assert_eq!(notice.contains("guide"), constant);
                }
            }
            assert_eq!(ed.doc.shape(guide[0]) == shape, constant, "{what}");
            assert_eq!(ed.doc == before, constant, "{what}");
        }
    }
}

/// A constant that something generates (here an offset's line; a linked view's guides, once
/// links make them) is kept where it is by the check at commit as any other.
#[test]
fn a_generated_constant_is_kept_where_it_is() {
    for constant in [true, false] {
        let mut doc = Document::new();
        let own = line(&mut doc, v(0.0, 0.0), v(50.0, 0.0));
        let mut ed = Editor::new(doc);
        ed.prefs.auto_relations = false;
        ed.offset(own[0], 5.0, v(25.0, 5.0)).unwrap();
        let made = ed
            .doc
            .iter()
            .filter(|(id, _)| ed.doc.generated_entities().contains(id))
            .find(|(_, e)| !e.kind.is_point())
            .map(|(id, _)| id)
            .unwrap();
        ed.doc.set_constants(constant.then_some(made));
        let before = ed.doc.shape(made);
        ed.doc.begin();
        for p in [own[1], own[2]] {
            let at = ed.doc.point(p).unwrap();
            ed.doc.set_point(p, at + v(0.0, 7.0)).unwrap();
        }
        assert_eq!(ed.commit("Move"), !constant);
        assert_eq!(ed.doc.shape(made) == before, constant);
    }
}

/// A selection scaled with a held circle in it: the circle keeps its size and place, on a
/// locked layer or a constant, and the rest is scaled.
#[test]
fn scaling_with_a_held_circle_scales_the_rest() {
    for locked in [true, false] {
        let mut doc = Document::new();
        let centre = doc.add_point(v(5.0, 5.0));
        let circle = doc.add_circle(centre, 10.0).unwrap();
        let own = line(&mut doc, v(40.0, 10.0), v(60.0, 12.0));
        if locked {
            let layer = doc.add_layer(drift_core::Layer {
                locked: true,
                ..drift_core::Layer::new("Locked")
            });
            doc.set_entity_layer(circle, layer).unwrap();
        } else {
            doc.set_constants([circle]);
        }
        let mut ed = Editor::new(doc);
        ed.prefs.auto_relations = false;
        let before = ed.doc.shape(circle);
        let ids = [circle, own[0]];
        let points = ed.doc.defining_points(ids);
        ed.doc.begin();
        assert!(ed.scale_geometry(&ids, &points, DVec2::ZERO, v(2.0, 2.0), false, &[]));
        assert!(ed.commit("Scale"), "{:?}", ed.out.notice);
        assert_eq!(ed.doc.shape(circle), before);
        assert_eq!(places(&ed, own), [v(80.0, 20.0), v(120.0, 24.0)]);
    }
}
