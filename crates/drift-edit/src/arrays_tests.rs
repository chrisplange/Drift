//! Arrays as objects (#874): made, resized, moved whole, following every kind of edit of
//! their source, guarded, detached; each edit one undo step.

use drift_core::{
    ArrayBase, ArrayId, ArrayLayout, DVec2, EntityId, EntityKind, Kind, Shape, Sizing,
};

use crate::arrays::CanvasSet;
use crate::editor::Editor;
use crate::tools::{Input, Tool, ToolKey, ToolKind};

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

fn square(ed: &mut Editor) -> Vec<EntityId> {
    ed.doc.begin();
    let ps = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0), v(0.0, 10.0)].map(|p| ed.doc.add_point(p));
    let ids = (0..4)
        .map(|i| ed.doc.add_line(ps[i], ps[(i + 1) % 4]).unwrap())
        .collect();
    ed.commit("Square");
    ids
}

fn row(count: f64, spacing: f64) -> ArrayLayout {
    ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: Sizing::Spacing {
            count: count.into(),
            spacing: spacing.into(),
        },
        clear: false,
    }
}

fn ring(count: f64, x: f64, y: f64) -> ArrayLayout {
    ArrayLayout::Circular {
        center: [x.into(), y.into()],
        count: count.into(),
        angle: 360.0.into(),
    }
}

fn array(ed: &mut Editor, ids: &[EntityId], layout: ArrayLayout) -> ArrayId {
    let draft = ed.array_draft(ids, &[], layout, ArrayBase::default());
    ed.make_array(draft).expect("an array")
}

/// Where the copies of the source's first curve start, in order.
fn starts(ed: &Editor, id: ArrayId) -> Vec<DVec2> {
    let a = ed.doc.array(id).expect("the array");
    a.made
        .curves
        .iter()
        .filter(|((_, of), _)| *of == a.source[0])
        .map(|(_, c)| match ed.doc.shape(*c) {
            Some(Shape::Line { a, .. }) => a,
            s => panic!("{s:?}"),
        })
        .collect()
}

fn lines(ed: &Editor) -> usize {
    let line = |e: &drift_core::Entity| matches!(e.kind, EntityKind::Line { .. });
    ed.doc.iter().filter(|(_, e)| line(e)).count()
}

fn near(a: &[DVec2], b: &[DVec2]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.distance(*q) < 1e-6)
}

/// Undoing takes back exactly `edit`, and redoing gives it again.
fn one_step(ed: &mut Editor, edit: impl FnOnce(&mut Editor)) {
    let (before, depth) = (ed.doc.clone(), ed.history.undo_depth());
    edit(ed);
    assert_eq!(ed.history.undo_depth(), depth + 1, "one undo step");
    let after = ed.doc.clone();
    assert!(ed.undo());
    assert!(ed.doc == before, "undone");
    assert!(ed.redo());
    assert!(ed.doc == after, "redone");
}

fn set_layout(ed: &mut Editor, id: ArrayId, layout: ArrayLayout) {
    assert!(ed.edit_array(id, "Array", |a| a.layout = layout).unwrap());
}

#[test]
fn count_spacing_and_angle_change_after() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let mut made = None;
    one_step(&mut ed, |ed| made = Some(array(ed, &ids, row(3.0, 20.0))));
    let id = made.unwrap();
    assert!(near(&starts(&ed, id), &[v(20.0, 0.0), v(40.0, 0.0)]));
    one_step(&mut ed, |ed| set_layout(ed, id, row(5.0, 30.0)));
    assert_eq!(starts(&ed, id).len(), 4);
    assert_eq!(starts(&ed, id)[3], v(120.0, 0.0));
    one_step(&mut ed, |ed| set_layout(ed, id, row(2.0, 30.0)));
    assert_eq!(lines(&ed), 8);
    // Into a ring, quarter turns exact.
    one_step(&mut ed, |ed| set_layout(ed, id, ring(4.0, 0.0, 0.0)));
    assert_eq!(starts(&ed, id).len(), 3);
    let half = ArrayLayout::Circular {
        center: [(-10.0).into(), 0.0.into()],
        count: 3.0.into(),
        angle: 180.0.into(),
    };
    one_step(&mut ed, |ed| set_layout(ed, id, half));
    assert!(near(&starts(&ed, id), &[v(-10.0, 10.0), v(-20.0, 0.0)]));
    // What can't be made is refused, and changes nothing.
    let before = ed.doc.clone();
    assert!(
        ed.edit_array(id, "Array", |a| a.layout = row(0.0, 5.0))
            .is_err()
    );
    assert!(ed.doc == before);
}

#[test]
fn copies_follow_a_drag_a_fillet_and_a_look() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(3.0, 50.0));
    let EntityKind::Line { a, .. } = ed.doc.get(ids[0]).unwrap().kind else {
        panic!()
    };
    one_step(&mut ed, |ed| assert!(ed.move_point_to(a, v(-3.0, -4.0))));
    assert!(near(&starts(&ed, id), &[v(47.0, -4.0), v(97.0, -4.0)]));
    // A rounded corner is rounded in every copy.
    one_step(&mut ed, |ed| {
        let corner = ed.doc.get(ids[2]).unwrap().kind.points().next().unwrap();
        ed.fillet(corner, 2.0).unwrap();
    });
    let a = ed.doc.array(id).unwrap();
    assert_eq!(a.source.len(), 5);
    assert_eq!(a.made.curves.len(), 10);
    let arcs = ed
        .doc
        .iter()
        .filter(|(_, e)| matches!(e.kind, EntityKind::Arc { .. }));
    assert_eq!(arcs.count(), 3);
    // A line drawn from the source's corner isn't part of it.
    let EntityKind::Line { a: p, .. } = ed.doc.get(ids[0]).unwrap().kind else {
        panic!()
    };
    ed.doc.begin();
    let q = ed.doc.add_point(v(-30.0, -30.0));
    ed.doc.add_line(p, q).unwrap();
    ed.commit("Line");
    assert_eq!(ed.doc.array(id).unwrap().source.len(), 5);
}

#[test]
fn fills_are_copied_and_follow() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let fill = ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let mut id = None;
    one_step(&mut ed, |ed| id = Some(array(ed, &ids, row(4.0, 20.0))));
    let id = id.unwrap();
    assert_eq!(ed.doc.fills().count(), 4);
    one_step(&mut ed, |ed| {
        let mut f = ed.doc.fill(fill).unwrap().clone();
        f.opacity = 0.25;
        ed.doc.begin();
        ed.doc.set_fill(fill, f);
        ed.commit("Opacity");
    });
    assert!(ed.doc.fills().all(|(_, f)| f.opacity == 0.25));
    one_step(&mut ed, |ed| set_layout(ed, id, row(2.0, 20.0)));
    assert_eq!(ed.doc.fills().count(), 2);
}

#[test]
fn a_variable_drives_the_count() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let w = ed.add_variable("Width", "1000 mm", Kind::Length).unwrap();
    let layout = ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: Sizing::Spacing {
            count: ed
                .array_amount("ceil(Width / (400 mm)) + 1", Kind::Number)
                .unwrap(),
            spacing: 400.0.into(),
        },
        clear: false,
    };
    let id = array(&mut ed, &ids, layout);
    assert_eq!(starts(&ed, id).len(), 3);
    one_step(&mut ed, |ed| ed.set_variable(w, "2000 mm").unwrap());
    assert_eq!(starts(&ed, id).len(), 5);
    ed.rename_variable(w, "Span").unwrap();
    ed.set_variable(w, "400 mm").unwrap();
    assert_eq!(starts(&ed, id).len(), 1);
    // A value the array can't take is refused with the variable's edit.
    assert!(ed.set_variable(w, "-4000 mm").is_err());
    assert_eq!(starts(&ed, id).len(), 1);
}

#[test]
fn block_copies_are_arrayed_and_go_back_when_moved_alone() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.selection = ids.into_iter().collect();
    let desk = ed.make_block("Desk").unwrap();
    let draft = ed.array_draft(&[], &[desk], ring(4.0, 50.0, 0.0), ArrayBase::default());
    let mut id = None;
    one_step(&mut ed, |ed| id = Some(ed.make_array(draft).unwrap()));
    let id = id.unwrap();
    assert_eq!(ed.doc.instances().count(), 4);
    let made = ed.doc.array(id).unwrap().made.clone();
    let first = made.blocks[&(1, desk)];
    let was = *ed.doc.instance(first).unwrap();
    let turned = ed.doc.instance(desk).unwrap().angle + 90.0;
    assert_eq!(was.angle, turned);
    ed.doc.begin();
    let mut moved = was;
    moved.at += v(5.0, 5.0);
    ed.doc.set_instance(first, moved).unwrap();
    ed.commit("Move");
    assert_eq!(ed.doc.instance(first), Some(&was));
    assert_eq!(ed.out.notice.as_deref(), Some(crate::arrays::FOLLOWS));
    // The source deleted, its copies go too, and come back with it.
    one_step(&mut ed, |ed| {
        ed.selected_instances = [desk].into();
        ed.delete_selection();
    });
    assert_eq!(ed.doc.instances().count(), 0);
    assert!(!ed.doc.has_arrays());
}

#[test]
fn moved_whole_it_takes_its_center_along_and_alone_the_source_doesnt() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, ring(4.0, 50.0, 0.0));
    let center = |ed: &Editor| match &ed.doc.array(id).unwrap().layout {
        ArrayLayout::Circular { center, .. } => v(center[0].value, center[1].value),
        ArrayLayout::Linear { .. } => panic!(),
    };
    // Only the source.
    ed.selection = ids.iter().copied().collect();
    one_step(&mut ed, |ed| {
        ed.doc.begin();
        assert!(ed.drag(&ids, v(-10.0, 0.0), &[]));
        ed.commit("Move");
    });
    assert_eq!(center(&ed), v(50.0, 0.0));
    // The lot, in several steps of a drag.
    let before = starts(&ed, id);
    ed.selection = ids.iter().copied().chain(ed.array_pick_set(id)).collect();
    let all: Vec<EntityId> = ed.selection.iter().copied().collect();
    one_step(&mut ed, |ed| {
        ed.doc.begin();
        assert!(ed.drag(&all, v(4.0, 3.0), &[]));
        assert!(ed.drag(&all, v(20.0, 7.0), &[]));
        ed.commit("Move");
    });
    let c = center(&ed);
    assert!(c.distance(v(74.0, 10.0)) < 1e-9, "{c}");
    let after: Vec<DVec2> = before.iter().map(|p| *p + v(24.0, 10.0)).collect();
    assert!(near(&starts(&ed, id), &after));
}

#[test]
fn a_pick_is_the_whole_array_and_its_copies_are_guarded() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(3.0, 20.0));
    let copy = *ed
        .doc
        .array(id)
        .unwrap()
        .made
        .curves
        .values()
        .next()
        .unwrap();
    assert_eq!(ed.pick_set(copy).len(), 8);
    assert_eq!(ed.array_of(copy), Some(id));
    assert_eq!(ed.array_from(ids[0]), Some(id));
    assert!(!ed.guard_owned(&[copy], crate::walls::Op::Cut));
    assert!(!ed.guard_owned(&[copy], crate::walls::Op::Move));
    assert!(
        ed.refused_on_walls(&drift_core::Constraint::Horizontal { line: copy })
            .is_some()
    );
    // Deleting the copies takes the array, not the source.
    one_step(&mut ed, |ed| {
        ed.selection = ed.pick_set(copy);
        ed.delete_selection();
    });
    assert!(!ed.doc.has_arrays());
    assert_eq!(lines(&ed), 4);
}

#[test]
fn detached_the_copies_are_plain() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let id = array(&mut ed, &ids, row(3.0, 20.0));
    one_step(&mut ed, |ed| assert!(ed.detach_arrays(&[id])));
    assert!(!ed.doc.has_arrays());
    assert_eq!((ed.selection.len(), ed.doc.fills().count()), (8, 3));
    let copies: Vec<Shape> = (ed.selection.iter())
        .filter_map(|c| ed.doc.shape(*c))
        .collect();
    let EntityKind::Line { a, .. } = ed.doc.get(ids[0]).unwrap().kind else {
        panic!()
    };
    ed.move_point_to(a, v(-3.0, -4.0));
    let now: Vec<Shape> = (ed.selection.iter())
        .filter_map(|c| ed.doc.shape(*c))
        .collect();
    assert_eq!(copies, now);
}

#[test]
fn saved_and_opened_it_still_follows() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    ed.add_variable("N", "4", Kind::Number).unwrap();
    let id = array(&mut ed, &ids, row(3.0, 20.0));
    let n = ed.array_amount("N", Kind::Number).unwrap();
    ed.edit_array(id, "Array", |a| {
        a.layout = ArrayLayout::Linear {
            direction: 30.0.into(),
            sizing: Sizing::Length {
                count: n,
                length: 100.0.into(),
            },
            clear: false,
        };
        a.skip.insert(2);
    })
    .unwrap();
    let text = drift_io::save(&ed.doc, &Default::default());
    let (doc, _) = drift_io::load(&text).unwrap();
    assert_eq!(doc.array(id), ed.doc.array(id));
    let mut opened = Editor::new(doc);
    assert_eq!(opened.out.notice, None);
    assert_eq!(starts(&opened, id), starts(&ed, id));
    let n = opened.doc.variable_named("N").unwrap();
    opened.set_variable(n, "6").unwrap();
    assert_eq!(starts(&opened, id).len(), 4);
}

/// A pointer at `at`, on no snap.
fn pointer(at: DVec2) -> crate::editor::Pointer {
    crate::editor::Pointer::new(at, 0.5)
}

/// The Array tool on array `id`.
fn on_canvas(ed: &mut Editor, id: ArrayId, set: CanvasSet, dragged: bool) -> Box<dyn Tool> {
    ed.array_to_canvas(id, set, dragged);
    ToolKind::Array.create()
}

fn spacing(ed: &Editor, id: ArrayId) -> f64 {
    match &ed.doc.array(id).unwrap().layout {
        ArrayLayout::Linear {
            sizing: Sizing::Spacing { spacing, .. },
            ..
        } => spacing.value,
        l => panic!("{l:?}"),
    }
}

#[test]
fn the_base_point_sets_the_spacing_on_the_canvas() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(4.0, 20.0));
    let before = ed.doc.clone();
    let mut tool = on_canvas(&mut ed, id, CanvasSet::Spacing, false);
    // B: the lower left corner is the base (it was the middle, 5, 5).
    tool.handle(Input::Hover(pointer(v(30.0, 5.0))), &mut ed);
    assert!(tool.key(ToolKey::B, Some(&pointer(v(0.0, 0.0))), &mut ed));
    tool.handle(
        Input::Click(pointer(v(0.0, 0.0)), Default::default()),
        &mut ed,
    );
    // The pointer a little off level sticks to it; nothing is in the drawing yet.
    tool.handle(Input::Hover(pointer(v(25.0, 0.4))), &mut ed);
    assert_eq!(tool.editor_preview(&ed).len(), 12);
    assert_eq!(tool.preview_hides(&ed).len(), 24, "curves and points");
    assert!(ed.doc == before);
    one_step(&mut ed, |ed| {
        let at = pointer(v(25.0, 0.4));
        tool.handle(Input::Click(at, Default::default()), ed);
    });
    assert_eq!(spacing(&ed, id), 25.0);
    assert!(matches!(
        ed.doc.array(id).unwrap().base,
        ArrayBase::Point(_)
    ));
    assert_eq!(starts(&ed, id)[2], v(75.0, 0.0));
    // Tab: the last copy lands on the pointer.
    let mut tool = on_canvas(&mut ed, id, CanvasSet::Spacing, false);
    assert!(tool.key(ToolKey::Next, None, &mut ed));
    let at = pointer(v(0.0, 120.0));
    tool.handle(Input::Click(at, Default::default()), &mut ed);
    assert_eq!(spacing(&ed, id), 40.0);
    assert!(near(&starts(&ed, id)[2..], &[v(0.0, 120.0)]));
}

#[test]
fn a_typed_spacing_goes_the_pointers_way_and_esc_leaves_it() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(3.0, 20.0));
    let before = ed.doc.clone();
    let mut tool = on_canvas(&mut ed, id, CanvasSet::Spacing, false);
    tool.handle(Input::Hover(pointer(v(90.0, 5.0))), &mut ed);
    assert!(tool.cancel(&mut ed));
    assert!(ed.doc == before && ed.array_on_canvas.is_none());
    let mut tool = on_canvas(&mut ed, id, CanvasSet::Spacing, false);
    tool.handle(Input::Hover(pointer(v(5.0, 90.0))), &mut ed);
    assert_eq!(tool.fields(), ["Spacing"]);
    tool.set_typed([Some(35.0), None]);
    tool.commit_typed(&pointer(v(5.0, 90.0)), &mut ed);
    assert!(near(&starts(&ed, id), &[v(0.0, 35.0), v(0.0, 70.0)]));
}

#[test]
fn handles_are_where_the_first_and_last_copies_are() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(4.0, 20.0));
    ed.selection = ed.array_pick_set(id);
    let (_, handles) = ed.array_handles().unwrap();
    assert_eq!(
        handles,
        [
            (v(25.0, 5.0), CanvasSet::Spacing),
            (v(65.0, 5.0), CanvasSet::Length)
        ]
    );
    assert_eq!(
        ed.array_handle_at(v(65.2, 5.0), 0.5),
        Some((id, CanvasSet::Length))
    );
    // Dragged, letting go sets it.
    let mut tool = on_canvas(&mut ed, id, CanvasSet::Length, true);
    tool.handle(
        Input::DragStart(pointer(v(65.0, 5.0)), Default::default()),
        &mut ed,
    );
    tool.handle(Input::Drag(pointer(v(80.0, 5.0))), &mut ed);
    tool.handle(
        Input::DragEnd(pointer(v(95.0, 5.0)), Default::default()),
        &mut ed,
    );
    assert_eq!(spacing(&ed, id), 30.0);
    // The source picked shows them too.
    ed.selection = ids.into_iter().collect();
    assert!(ed.array_handles().is_some());
}

#[test]
fn an_array_can_hold_an_offset_and_follow_it() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let x = ed.offset(ids[0], 2.0, v(5.0, -5.0)).unwrap();
    let all: Vec<EntityId> = ids.iter().copied().chain(ed.offset_curves(x)).collect();
    let id = array(&mut ed, &all, row(3.0, 50.0));
    assert_eq!(ed.doc.array(id).unwrap().made.curves.len(), 16);
    let corner = ed.doc.get(ids[1]).unwrap().kind.points().next().unwrap();
    ed.move_point_to(corner, v(20.0, -5.0));
    let mut doc = ed.doc.clone();
    let again = drift_geom::arrays::regenerate(&mut doc);
    assert_eq!(again, Default::default(), "up to date");
}
