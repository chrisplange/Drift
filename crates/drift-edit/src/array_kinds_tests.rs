//! An array made another kind and back is what it was (#874): its numbers and their
//! expressions, its ties and dimensions, through undo and what is done meanwhile.

use drift_core::{
    Across, Amount, Array, ArrayBase, ArrayId, ArrayKind, ArrayLayout, ArrayTies, DVec2, EntityId,
    Kind, PathSizing, PropertyRef, Sizing,
};

use crate::array_path_tests::centers;
use crate::arrays_tests::{
    array, hole, move_by, near, one_step, ring, ring_center, row, set_layout, square, starts,
    turn_by, up_to_date, v,
};
use crate::editor::Editor;

fn layout(ed: &Editor, id: ArrayId) -> ArrayLayout {
    ed.doc.array(id).unwrap().layout.clone()
}

/// Array `id` made the `kind` it was, as a click on it in the Inspector does.
fn back(ed: &mut Editor, id: ArrayId, kind: ArrayKind) {
    let was = ed.array_as(id, kind).expect("what it was");
    assert!(ed.restore_array(id, was).unwrap());
    assert!(up_to_date(ed));
}

fn row_by(direction: f64, sizing: Sizing, clear: bool) -> ArrayLayout {
    ArrayLayout::Linear {
        direction: direction.into(),
        sizing,
        clear,
        across: None,
    }
}

/// The source moved by itself, whatever is picked.
fn source_by(ed: &mut Editor, ids: &[EntityId], by: DVec2) {
    ed.doc.begin();
    assert!(ed.drag(ids, by, &[]));
    assert!(ed.commit("Move"));
}

/// The array picked whole: its source and its copies.
fn pick_whole(ed: &mut Editor, id: ArrayId) {
    let source = ed.doc.array(id).unwrap().source.clone();
    let picked = source.into_iter().chain(ed.array_pick_set(id)).collect();
    ed.selection = picked;
}

/// The array scaled whole about the origin.
fn scale_whole(ed: &mut Editor, ids: &[EntityId], id: ArrayId, by: DVec2) {
    let made: Vec<EntityId> = ed.doc.array(id).unwrap().made.entities().collect();
    let all: Vec<EntityId> = ids.iter().copied().chain(made).collect();
    let arrays = ed.arrays_moving(&all, &[]);
    assert_eq!(arrays.len(), 1, "whole");
    let points = ed.doc.defining_points(ids.iter().copied());
    ed.doc.begin();
    assert!(ed.scale_geometry(ids, &points, v(0.0, 0.0), by, false, &arrays));
    assert!(ed.commit("Scale"));
}

#[test]
fn a_row_made_a_ring_and_a_row_again_is_the_row_it_was() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_variable("N", "4", Kind::Number).unwrap();
    ed.add_variable("W", "25 mm", Kind::Length).unwrap();
    let n = ed.array_amount("N", Kind::Number).unwrap();
    let w = ed.array_amount("W", Kind::Length).unwrap();
    let spaced = |count: Amount, spacing: Amount| Sizing::Spacing { count, spacing };
    let rows = [
        row(3.0, 20.0),
        row(3.0, -20.0),
        row_by(30.0, spaced(n.clone(), w.clone()), true),
        row_by(
            0.0,
            Sizing::Length {
                count: 5.0.into(),
                length: 130.0.into(),
            },
            false,
        ),
        row_by(
            -45.0,
            Sizing::Fill {
                most: w.clone(),
                length: 200.0.into(),
            },
            true,
        ),
        ArrayLayout::Linear {
            direction: 10.0.into(),
            sizing: spaced(3.0.into(), w),
            clear: false,
            across: Some(Across {
                angle: 80.0.into(),
                sizing: spaced(n, 3.0.into()),
                clear: true,
            }),
        },
    ];
    for was in rows {
        let id = array(&mut ed, &ids, was.clone());
        let at = starts(&ed, id);
        one_step(&mut ed, |ed| set_layout(ed, id, ring(3.0, 5.0, -30.0)));
        // (The ring's own count, center and angle are no part of the row.)
        let other = ArrayLayout::Circular {
            center: [40.0.into(), 2.0.into()],
            count: 8.0.into(),
            angle: 180.0.into(),
        };
        set_layout(&mut ed, id, other.clone());
        one_step(&mut ed, |ed| back(ed, id, ArrayKind::Linear));
        assert_eq!(layout(&ed, id), was);
        assert_eq!(starts(&ed, id), at);
        one_step(&mut ed, |ed| back(ed, id, ArrayKind::Circular));
        assert_eq!(layout(&ed, id), other);
        assert!(ed.array_as(id, ArrayKind::Path).is_none(), "never one");
        ed.undo();
        assert_eq!(layout(&ed, id), was);
        ed.selection = ed.array_pick_set(id);
        assert!(ed.detach_arrays(&[id]));
    }
}

#[test]
fn ties_and_dimensions_come_back_with_the_kind() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let (_, end) = hole(&mut ed, v(105.0, 5.0));
    let (_, middle) = hole(&mut ed, v(0.0, 90.0));
    let id = array(&mut ed, &ids, row(3.0, 20.0));
    let length = Sizing::Length {
        count: 5.0.into(),
        length: 1.0.into(),
    };
    ed.edit_array(id, "Array", |a| {
        a.layout = row_by(0.0, length, false);
        a.ties.end = Some(end);
    })
    .unwrap();
    assert!(ed.show_array_dimension(id, false, true));
    let q = ed.array_dimension(id, false).unwrap();
    ed.doc.begin();
    ed.place_array_dimension(q, v(30.0, 33.0));
    ed.commit("Place");
    let dim = *ed.doc.property_dim(q).unwrap();
    let (was, at) = (layout(&ed, id), starts(&ed, id));

    ed.edit_array(id, "Array", |a| {
        a.layout = ring(4.0, 0.0, 0.0);
        a.ties.center = Some(middle);
    })
    .unwrap();
    assert_eq!(ring_center(&ed, id), v(0.0, 90.0));
    assert!(ed.show_array_dimension(id, false, true));
    let ring_dim = ed.array_dimension(id, false).unwrap();
    let ring_dim = *ed.doc.property_dim(ring_dim).unwrap();
    assert_eq!(ring_dim.target, PropertyRef::ArrayAngle(id));

    one_step(&mut ed, |ed| back(ed, id, ArrayKind::Linear));
    assert_eq!((layout(&ed, id), starts(&ed, id)), (was, at));
    let ties = ed.doc.array(id).unwrap().ties;
    let tied = |end, center| ArrayTies {
        end,
        center,
        ..Default::default()
    };
    assert_eq!(ties, tied(Some(end), None));
    let dims = |ed: &Editor| -> Vec<_> { ed.doc.property_dims().map(|(_, d)| *d).collect() };
    assert_eq!(dims(&ed), [dim]);
    one_step(&mut ed, |ed| back(ed, id, ArrayKind::Circular));
    assert_eq!(ed.doc.array(id).unwrap().ties, tied(None, Some(middle)));
    assert_eq!(dims(&ed), [ring_dim]);

    // Its end moved meanwhile: the row goes there. Merged into another: that one has it.
    assert!(ed.move_point_to(end, v(205.0, 5.0)));
    ed.doc.begin();
    let other = ed.doc.add_point(v(205.0, 5.0));
    ed.doc.merge_points(end, other).unwrap();
    ed.commit("Merge");
    one_step(&mut ed, |ed| back(ed, id, ArrayKind::Linear));
    assert_eq!(ed.doc.array(id).unwrap().ties, tied(Some(other), None));
    assert!(near(&starts(&ed, id)[3..], &[v(200.0, 0.0)]));

    // Deleted meanwhile, the ring's center stays where it was.
    ed.doc.begin();
    ed.doc.delete([middle]);
    ed.commit("Delete");
    one_step(&mut ed, |ed| back(ed, id, ArrayKind::Circular));
    assert_eq!(ed.doc.array(id).unwrap().ties, ArrayTies::default());
    assert_eq!(ring_center(&ed, id), v(0.0, 90.0));
}

/// What it was as another kind is what it was at that point of the drawing's history.
#[test]
fn undo_takes_back_what_it_was_too() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let (one, two) = (row(3.0, 20.0), row(6.0, 35.0));
    let id = array(&mut ed, &ids, one.clone());
    assert!(ed.doc.array_kinds(id).is_none());
    set_layout(&mut ed, id, ring(4.0, 50.0, 0.0));
    let first = ed.doc.array_kinds(id).cloned();
    back(&mut ed, id, ArrayKind::Linear);
    set_layout(&mut ed, id, two.clone());
    back(&mut ed, id, ArrayKind::Circular);
    let last = ed.doc.array_kinds(id).cloned();
    assert_ne!(first, last);
    for _ in 0..3 {
        assert!(ed.undo());
    }
    assert_eq!(layout(&ed, id), ring(4.0, 50.0, 0.0));
    assert_eq!(ed.doc.array_kinds(id).cloned(), first);
    assert_eq!(ed.array_as(id, ArrayKind::Linear).unwrap().layout, one);
    for _ in 0..3 {
        assert!(ed.redo());
    }
    assert_eq!(ed.doc.array_kinds(id).cloned(), last);
    back(&mut ed, id, ArrayKind::Linear);
    assert_eq!(layout(&ed, id), two);
    // Undone right back, it was never another kind; detached, nothing is kept of it.
    for _ in 0..5 {
        assert!(ed.undo());
    }
    assert_eq!(layout(&ed, id), one);
    assert!(ed.doc.array_kinds(id).is_none());
    assert!(ed.redo());
    assert!(ed.detach_arrays(&[id]));
    assert!(ed.doc.array_kinds(id).is_none());
    assert!(ed.undo());
    assert_eq!(ed.doc.array_kinds(id).cloned(), first);
}

/// A ring's center goes along with a source moved while it was a row, alone or whole, and
/// stays when the source is only stretched.
#[test]
fn a_rings_center_goes_along_while_it_is_a_row() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_variable("C", "50 mm", Kind::Length).unwrap();
    let c = ed.array_amount("C", Kind::Length).unwrap();
    let id = array(&mut ed, &ids, row(3.0, 20.0));
    let round = ArrayLayout::Circular {
        center: [c.clone(), 0.0.into()],
        count: 4.0.into(),
        angle: 90.0.into(),
    };
    set_layout(&mut ed, id, round.clone());
    let at = starts(&ed, id);
    back(&mut ed, id, ArrayKind::Linear);
    let as_ring = |ed: &Editor| ed.array_as(id, ArrayKind::Circular).unwrap().layout;
    let center = |l: &ArrayLayout| match l {
        ArrayLayout::Circular { center, .. } => center.clone(),
        l => panic!("{l:?}"),
    };
    // Up: the center's x stays the expression it is.
    source_by(&mut ed, &ids, v(0.0, 7.0));
    assert_eq!(center(&as_ring(&ed)), [c.clone(), 7.0.into()]);
    pick_whole(&mut ed, id);
    move_by(&mut ed, &[v(1.0, 1.0), v(0.0, -7.0)]);
    let [x, y] = center(&as_ring(&ed));
    assert_eq!(x, c);
    assert!(y.value.abs() < 1e-9, "{y:?}");
    // Stretched from the right side: nowhere.
    ed.doc.begin();
    assert!(ed.drag(&ids[1..2], v(5.0, 0.0), &[]));
    ed.commit("Stretch");
    assert_eq!(center(&as_ring(&ed)), [c, y]);
    ed.undo();
    pick_whole(&mut ed, id);
    move_by(&mut ed, &[v(100.0, 20.0)]);
    back(&mut ed, id, ArrayKind::Circular);
    let there: Vec<DVec2> = at.iter().map(|p| *p + v(100.0, 20.0)).collect();
    assert!(near(&starts(&ed, id), &there), "{:?}", starts(&ed, id));
}

/// Turned or scaled whole, an array is as it would be had it been the other kind then.
#[test]
fn what_it_was_turns_and_scales_with_it() {
    let grid = ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: Sizing::Spacing {
            count: 3.0.into(),
            spacing: 10.0.into(),
        },
        clear: true,
        across: Some(Across {
            angle: 90.0.into(),
            sizing: Sizing::Length {
                count: 2.0.into(),
                length: 40.0.into(),
            },
            clear: false,
        }),
    };
    let round = ring(4.0, 50.0, 0.0);
    type Edit = fn(&mut Editor, &[EntityId], ArrayId);
    let edits: [Edit; 4] = [
        |ed, _, id| {
            pick_whole(ed, id);
            turn_by(ed, v(-20.0, 0.0), 90.0);
        },
        |ed, ids, id| scale_whole(ed, ids, id, v(2.0, 2.0)),
        |ed, ids, id| scale_whole(ed, ids, id, v(3.0, 1.0)),
        // (Moved alone first, then whole: the two add up.)
        |ed, ids, id| {
            pick_whole(ed, id);
            move_by(ed, &[v(8.0, 0.0)]);
            pick_whole(ed, id);
            turn_by(ed, v(0.0, 0.0), 90.0);
            scale_whole(ed, ids, id, v(2.0, 2.0));
        },
    ];
    for (k, edit) in edits.into_iter().enumerate() {
        for (one, other) in [(&grid, &round), (&round, &grid)] {
            let made = |ed: &mut Editor| {
                let ids = square(ed);
                let id = array(ed, &ids, one.clone());
                (ids, id)
            };
            let mut plain = Editor::default();
            let (ids, id) = made(&mut plain);
            edit(&mut plain, &ids, id);
            let mut ed = Editor::default();
            let (ids, id) = made(&mut ed);
            set_layout(&mut ed, id, other.clone());
            edit(&mut ed, &ids, id);
            back(&mut ed, id, one.kind());
            let (now, want) = (starts(&ed, id), starts(&plain, id));
            assert!(near(&now, &want), "{k} {:?}: {now:?} {want:?}", one.kind());
        }
    }
}

/// A turn that ends where it began changes nothing, and is no step.
#[test]
fn a_turn_of_nothing_leaves_what_it_was() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(3.0, 20.0));
    set_layout(&mut ed, id, ring(4.0, 50.0, 0.0));
    let was = ed.doc.array_kinds(id).cloned();
    let depth = ed.history.undo_depth();
    pick_whole(&mut ed, id);
    turn_by(&mut ed, v(0.0, 0.0), 0.0);
    assert_eq!(ed.doc.array_kinds(id).cloned(), was);
    assert_eq!(ed.history.undo_depth(), depth);
}

#[test]
fn a_variable_changes_while_the_row_is_a_ring() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let n = ed.add_variable("N", "4", Kind::Number).unwrap();
    let id = array(&mut ed, &ids, row(3.0, 20.0));
    let count = ed.array_amount("N", Kind::Number).unwrap();
    let by_n = |count: Amount| {
        let spacing = 20.0.into();
        row_by(0.0, Sizing::Spacing { count, spacing }, false)
    };
    set_layout(&mut ed, id, by_n(count));
    set_layout(&mut ed, id, ring(3.0, 50.0, 0.0));
    let as_row = |ed: &Editor| ed.array_as(id, ArrayKind::Linear).unwrap().layout;
    ed.set_variable(n, "6").unwrap();
    ed.rename_variable(n, "Many").unwrap();
    let many = ed.array_amount("Many", Kind::Number).unwrap();
    assert_eq!(many.value, 6.0);
    assert_eq!(as_row(&ed), by_n(many));
    // Only the row it was used it, so it can go: the count is the last there was.
    ed.remove_variable(n).unwrap();
    let last = match as_row(&ed) {
        ArrayLayout::Linear {
            sizing: Sizing::Spacing { count, .. },
            ..
        } => count,
        l => panic!("{l:?}"),
    };
    assert_eq!(last.expr, None);
    back(&mut ed, id, ArrayKind::Linear);
}

#[test]
fn a_path_comes_back_while_it_is_there() {
    let mut ed = Editor::default();
    let (k, _) = hole(&mut ed, v(0.0, 0.0));
    ed.doc.begin();
    let ends = [v(0.0, 0.0), v(100.0, 0.0), v(100.0, 100.0)].map(|p| ed.doc.add_point(p));
    let lines: Vec<EntityId> = (ends.windows(2))
        .map(|w| ed.doc.add_line(w[0], w[1]).unwrap())
        .collect();
    ed.commit("Path");
    let along = ArrayLayout::Path {
        path: lines.clone(),
        reverse: false,
        sizing: PathSizing::Even { count: 5.0.into() },
        align: false,
    };
    let id = array(&mut ed, &[k], along.clone());
    set_layout(&mut ed, id, row(3.0, 20.0));
    one_step(&mut ed, |ed| back(ed, id, ArrayKind::Path));
    assert_eq!(layout(&ed, id), along);
    // A part of it deleted meanwhile: how it is sized is kept, and a path is to be picked.
    back(&mut ed, id, ArrayKind::Linear);
    ed.doc.begin();
    ed.doc.delete([lines[1]]);
    ed.commit("Delete");
    let ArrayLayout::Path {
        path,
        sizing,
        align,
        ..
    } = ed.array_as(id, ArrayKind::Path).unwrap().layout
    else {
        panic!("a path");
    };
    assert!(path.is_empty() && !align);
    assert_eq!(sizing, PathSizing::Even { count: 5.0.into() });
}

/// Cut or rounded while the array is a row, the path it went along is still all there, the way
/// it went; and undone, it is what it was.
#[test]
fn a_path_cut_while_it_is_a_row_comes_back_whole() {
    let mut ed = Editor::default();
    let (k, _) = hole(&mut ed, v(0.0, 0.0));
    ed.doc.begin();
    let ends = [v(0.0, 0.0), v(100.0, 0.0), v(100.0, 100.0)].map(|p| ed.doc.add_point(p));
    let lines: Vec<EntityId> = (ends.windows(2))
        .map(|w| ed.doc.add_line(w[0], w[1]).unwrap())
        .collect();
    ed.commit("Path");
    let along = ArrayLayout::Path {
        path: lines.clone(),
        reverse: false,
        sizing: PathSizing::Even { count: 5.0.into() },
        align: false,
    };
    let id = array(&mut ed, &[k], along.clone());
    let at = centers(&ed, id);
    set_layout(&mut ed, id, row(3.0, 20.0));
    let as_path = |ed: &Editor| ed.array_as(id, ArrayKind::Path).unwrap().layout;
    // Split, by the source: both halves.
    one_step(&mut ed, |ed| {
        ed.split_at(lines[0], v(40.0, 0.0)).unwrap();
    });
    assert_eq!(as_path(&ed).path().len(), 3);
    one_step(&mut ed, |ed| back(ed, id, ArrayKind::Path));
    assert!(near(&centers(&ed, id), &at), "{:?}", centers(&ed, id));
    ed.undo();
    ed.undo();
    assert_eq!(as_path(&ed), along);
    // Its corner rounded: the arc is of it, and it goes on to its end.
    one_step(&mut ed, |ed| {
        ed.fillet(ends[1], 20.0).unwrap();
    });
    assert_eq!(as_path(&ed).path().len(), 3);
    one_step(&mut ed, |ed| back(ed, id, ArrayKind::Path));
    let last = *centers(&ed, id).last().unwrap();
    assert!(last.distance(*at.last().unwrap()) < 1e-6, "{last}");
}

/// A place left out is left out whatever the kind, and the base point picked is kept.
#[test]
fn places_left_out_and_the_base_stay() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let mut draft: Array = ed.array_draft(&ids, &[], row(5.0, 20.0), ArrayBase::default());
    draft.skip.insert(2);
    let id = ed.make_array(draft).unwrap();
    let at = starts(&ed, id);
    set_layout(&mut ed, id, ring(5.0, 50.0, 0.0));
    let base = ArrayBase::Middle(v(-5.0, -5.0));
    ed.edit_array(id, "Array", |a| {
        a.skip.insert(3);
        a.base = base;
    })
    .unwrap();
    back(&mut ed, id, ArrayKind::Linear);
    let a = ed.doc.array(id).unwrap();
    assert_eq!(
        (a.skip.iter().copied().collect(), a.base),
        (vec![2, 3], base)
    );
    assert!(near(&starts(&ed, id), &[at[0], at[2]]));
}
