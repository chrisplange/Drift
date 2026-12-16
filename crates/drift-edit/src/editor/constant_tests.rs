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
