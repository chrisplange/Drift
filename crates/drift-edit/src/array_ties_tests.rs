//! Arrays tied to points of the drawing (#874): a ring's center, the end of a row, and of a
//! grid's second direction, going where the point goes.

use drift_core::{
    Across, ArrayId, ArrayLayout, ArrayTie, ArrayTies, DVec2, EntityId, EntityKind, Kind, Sizing,
};

use crate::arrays::CanvasSet;
use crate::arrays_tests::{
    array, hole, move_by, near, on_canvas, one_step, pointer, ring, ring_center, row, set_layout,
    square, starts, up_to_date, v,
};
use crate::editor::{Editor, Pointer};
use crate::tools::Input;

/// The pointer snapped to the point `p`.
fn at_point(ed: &Editor, p: EntityId) -> Pointer {
    let at = ed.doc.point(p).unwrap();
    let mut pointer = pointer(at);
    pointer.snap = Some(drift_geom::Snap {
        at,
        kind: drift_geom::SnapKind::Point,
        entity: Some(p),
    });
    pointer.relations = true;
    pointer
}

/// What `set` says dropped on the point `p`.
fn drop_on(ed: &mut Editor, id: ArrayId, set: CanvasSet, p: EntityId) {
    let mut tool = on_canvas(ed, id, set, true);
    let to = at_point(ed, p);
    tool.handle(Input::Drag(to), ed);
    tool.handle(Input::DragEnd(to, Default::default()), ed);
}

fn ties(ed: &Editor, id: ArrayId) -> ArrayTies {
    ed.doc.array(id).unwrap().ties
}

fn point(ed: &mut Editor, at: DVec2) -> EntityId {
    ed.doc.begin();
    let p = ed.doc.add_point(at);
    ed.commit("Point");
    p
}

fn move_point(ed: &mut Editor, p: EntityId, by: &[DVec2]) {
    ed.selection = [p].into();
    ed.selected_instances.clear();
    move_by(ed, by);
}

/// Where the last copy's base point is, along the first direction (or the second).
fn end(ed: &Editor, id: ArrayId, across: bool) -> DVec2 {
    let a = ed.doc.array(id).unwrap();
    let steps = ed.array_steps(a).unwrap();
    let last = if across {
        drift_core::arrays::place_at(0, steps.rows - 1)
    } else {
        steps.count - 1
    };
    steps.point(last, ed.array_base(a).unwrap())
}

#[test]
fn a_ring_goes_round_the_point_its_center_is_tied_to() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let (_, c) = hole(&mut ed, v(50.0, 20.0));
    let id = array(&mut ed, &ids, ring(4.0, 0.0, 0.0));
    one_step(&mut ed, |ed| drop_on(ed, id, CanvasSet::Center, c));
    assert_eq!(ties(&ed, id).center, Some(c));
    assert_eq!(ring_center(&ed, id), v(50.0, 20.0));
    // Dragged, by several frames; the array's settings stay as they were otherwise.
    one_step(&mut ed, |ed| {
        move_point(ed, c, &[v(3.0, 0.0), v(10.0, -5.0)])
    });
    assert_eq!(ring_center(&ed, id), v(60.0, 15.0));
    assert!(up_to_date(&ed));
    // Placed with Ctrl, it is only there.
    let (_, other) = hole(&mut ed, v(-40.0, 0.0));
    let mut tool = on_canvas(&mut ed, id, CanvasSet::Center, false);
    let mut to = at_point(&ed, other);
    to.command = true;
    tool.handle(Input::Click(to, Default::default()), &mut ed);
    assert_eq!(
        (ring_center(&ed, id), ties(&ed, id)),
        (v(-40.0, 0.0), ArrayTies::default())
    );
}

#[test]
fn a_rows_end_stays_on_the_point_it_is_tied_to() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let p = point(&mut ed, v(95.0, 5.0));
    let id = array(&mut ed, &ids, row(4.0, 20.0));
    // Set by its spacing, it is by its length from then on, with as many copies.
    one_step(&mut ed, |ed| drop_on(ed, id, CanvasSet::Length, p));
    assert_eq!(ties(&ed, id).end, Some(p));
    assert!(near(
        &starts(&ed, id),
        &[v(30.0, 0.0), v(60.0, 0.0), v(90.0, 0.0)]
    ));
    one_step(&mut ed, |ed| {
        move_point(ed, p, &[v(-20.0, 0.0), v(-90.0, 60.0)])
    });
    assert!(near(&[end(&ed, id, false)], &[v(5.0, 65.0)]));
    assert!(near(
        &starts(&ed, id),
        &[v(0.0, 20.0), v(0.0, 40.0), v(0.0, 60.0)]
    ));
    // The source moved: the end stays on the point.
    ed.selection = ids.iter().copied().collect();
    ed.selected_instances.clear();
    move_by(&mut ed, &[v(-30.0, 0.0)]);
    assert!(near(&[end(&ed, id, false)], &[v(5.0, 65.0)]));
    // More copies, and still there.
    one_step(&mut ed, |ed| {
        let mut layout = ed.doc.array(id).unwrap().layout.clone();
        if let ArrayLayout::Linear {
            sizing: Sizing::Length { count, .. },
            ..
        } = &mut layout
        {
            *count = 7.0.into();
        }
        set_layout(ed, id, layout);
    });
    assert_eq!((starts(&ed, id).len(), ties(&ed, id).end), (6, Some(p)));
    assert!(near(&[end(&ed, id, false)], &[v(5.0, 65.0)]));
    assert!(up_to_date(&ed));
}

/// Both directions tied, the second's angle being from the first's: each ends on its point
/// whichever moves.
#[test]
fn a_grid_reaches_both_its_points() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let (p, q) = (point(&mut ed, v(95.0, 5.0)), point(&mut ed, v(5.0, 45.0)));
    let by = |count: f64, length: f64| Sizing::Length {
        count: count.into(),
        length: length.into(),
    };
    let layout = ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: by(4.0, 60.0),
        clear: false,
        across: Some(Across {
            angle: 90.0.into(),
            sizing: by(3.0, 20.0),
            clear: false,
        }),
    };
    let id = array(&mut ed, &ids, layout);
    drop_on(&mut ed, id, CanvasSet::Length, p);
    drop_on(&mut ed, id, CanvasSet::AcrossLength, q);
    assert_eq!(
        (ties(&ed, id).end, ties(&ed, id).across),
        (Some(p), Some(q))
    );
    let on = |ed: &Editor| {
        let at = |p| ed.doc.point(p).unwrap();
        near(&[end(ed, id, false), end(ed, id, true)], &[at(p), at(q)])
    };
    assert!(on(&ed));
    one_step(&mut ed, |ed| move_point(ed, p, &[v(-10.0, 25.0)]));
    assert!(on(&ed));
    one_step(&mut ed, |ed| move_point(ed, q, &[v(-15.0, 12.0)]));
    assert!(on(&ed) && up_to_date(&ed));
    // In line with the first, its rows would lie on each other: refused, all as it was.
    let before = ed.doc.clone();
    let to =
        ed.array_base(ed.doc.array(id).unwrap()).unwrap() * -1.0 + ed.doc.point(p).unwrap() * 2.0;
    let by = to - ed.doc.point(q).unwrap();
    move_point(&mut ed, q, &[by]);
    assert!(ed.doc == before, "{:?}", ed.out.notice);
}

/// A value set another way unties what it sets, and no more; Untie leaves it all as it is.
#[test]
fn it_is_let_go() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let p = point(&mut ed, v(95.0, 5.0));
    let id = array(&mut ed, &ids, row(4.0, 20.0));
    drop_on(&mut ed, id, CanvasSet::Length, p);
    let was = starts(&ed, id);
    one_step(&mut ed, |ed| assert!(ed.untie_array(id, ArrayTie::End)));
    assert_eq!(
        (starts(&ed, id), ties(&ed, id)),
        (was, ArrayTies::default())
    );
    move_point(&mut ed, p, &[v(5.0, 5.0)]);
    assert!(near(&[end(&ed, id, false)], &[v(95.0, 5.0)]));
    ed.undo();
    ed.undo();
    assert_eq!(ties(&ed, id).end, Some(p));
    // Its length typed; sized by a spacing; turned into a ring.
    one_step(&mut ed, |ed| ed.set_array_row(id, false, "60").unwrap());
    assert_eq!(
        (ties(&ed, id).end, end(&ed, id, false)),
        (None, v(65.0, 5.0))
    );
    for other in [row(3.0, 20.0), ring(4.0, 0.0, 0.0)] {
        ed.undo();
        assert_eq!(ties(&ed, id).end, Some(p));
        one_step(&mut ed, |ed| set_layout(ed, id, other));
        assert_eq!(ties(&ed, id), ArrayTies::default());
    }
}

/// The point deleted, the array stays where it was, and says so.
#[test]
fn without_its_point_the_array_stays() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let p = point(&mut ed, v(95.0, 5.0));
    let id = array(&mut ed, &ids, row(4.0, 20.0));
    drop_on(&mut ed, id, CanvasSet::Length, p);
    let was = starts(&ed, id);
    one_step(&mut ed, |ed| {
        ed.selection = [p].into();
        ed.delete_selection();
    });
    assert!(!ed.doc.contains(p));
    assert_eq!(
        (starts(&ed, id), ties(&ed, id)),
        (was, ArrayTies::default())
    );
}

/// A point its own copies have, or another's, isn't one to tie to.
#[test]
fn it_is_not_tied_to_a_copy() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(4.0, 20.0));
    let (hole, _) = hole(&mut ed, v(0.0, 90.0));
    let round = array(&mut ed, &[hole], ring(4.0, 0.0, 0.0));
    for (id, of, set) in [
        (round, id, CanvasSet::Center),
        (id, id, CanvasSet::Length),
        (id, round, CanvasSet::Length),
    ] {
        let copy = *ed
            .doc
            .array(of)
            .unwrap()
            .made
            .points
            .values()
            .last()
            .unwrap();
        drop_on(&mut ed, id, set, copy);
        assert_eq!(ties(&ed, id), ArrayTies::default());
    }
}

/// A point set by a variable takes the array along as the slider moves, and saved and opened
/// it is tied still.
#[test]
fn it_follows_a_slider_and_is_saved() {
    let mut ed = Editor::default();
    let w = ed.add_variable("W", "90", Kind::Length).unwrap();
    let ids = square(&mut ed);
    let (circle, c) = hole(&mut ed, v(95.0, 5.0));
    let id = array(&mut ed, &ids, row(4.0, 20.0));
    drop_on(&mut ed, id, CanvasSet::Length, c);
    // The point held W from the source's corner, along x.
    let EntityKind::Line { a: corner, .. } = ed.doc.get(ids[0]).unwrap().kind else {
        panic!()
    };
    ed.doc.begin();
    let fix = drift_core::Constraint::Fix {
        point: corner,
        at: v(0.0, 0.0),
    };
    ed.doc.add_constraint(fix).unwrap();
    let wide = drift_core::Constraint::HorizontalDistance {
        a: corner,
        b: c,
        value: 95.0,
    };
    let d = ed.doc.add_constraint(wide).unwrap();
    assert!(ed.commit("Dimension"));
    ed.set_dimension_text(d, "W + 5").unwrap();
    assert!(near(&[end(&ed, id, false)], &[ed.doc.point(c).unwrap()]));
    one_step(&mut ed, |ed| {
        for to in [100.0, 130.0, 120.0] {
            assert!(ed.scrub_variable(w, to));
            assert!((ed.doc.point(c).unwrap().x - (to + 5.0)).abs() < 1e-6);
            assert!(near(&[end(ed, id, false)], &[ed.doc.point(c).unwrap()]));
        }
        ed.end_scrub();
    });
    let text = drift_io::save(&ed.doc, &Default::default());
    let (doc, _) = drift_io::load(&text).unwrap();
    assert!(doc == ed.doc);
    assert_eq!(doc.array(id).unwrap().ties.end, Some(c));
    assert!(matches!(
        doc.get(circle).unwrap().kind,
        EntityKind::Circle { .. }
    ));
}
