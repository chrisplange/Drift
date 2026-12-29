//! Arrays as objects (#874): made, resized, moved whole, following every kind of edit of
//! their source, guarded, detached; each edit one undo step.

use drift_core::{
    ArrayBase, ArrayId, ArrayLayout, DVec2, EntityId, EntityKind, Kind, Shape, Sizing,
};

use crate::arrays::CanvasSet;
use crate::editor::Editor;
use crate::tools::{Input, Tool, ToolKey, ToolKind};

pub(crate) fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

pub(crate) fn square(ed: &mut Editor) -> Vec<EntityId> {
    ed.doc.begin();
    let ps = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0), v(0.0, 10.0)].map(|p| ed.doc.add_point(p));
    let ids = (0..4)
        .map(|i| ed.doc.add_line(ps[i], ps[(i + 1) % 4]).unwrap())
        .collect();
    ed.commit("Square");
    ids
}

pub(crate) fn row(count: f64, spacing: f64) -> ArrayLayout {
    ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: Sizing::Spacing {
            count: count.into(),
            spacing: spacing.into(),
        },
        clear: false,
        across: None,
    }
}

fn row_of_one() -> ArrayLayout {
    row(1.0, 20.0)
}

pub(crate) fn ring(count: f64, x: f64, y: f64) -> ArrayLayout {
    ArrayLayout::Circular {
        center: [x.into(), y.into()],
        count: count.into(),
        angle: 360.0.into(),
    }
}

pub(crate) fn array(ed: &mut Editor, ids: &[EntityId], layout: ArrayLayout) -> ArrayId {
    let draft = ed.array_draft(ids, &[], layout, ArrayBase::default());
    ed.make_array(draft).expect("an array")
}

/// Where the copies of the source's first curve start, in order.
pub(crate) fn starts(ed: &Editor, id: ArrayId) -> Vec<DVec2> {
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

pub(crate) fn lines(ed: &Editor) -> usize {
    let line = |e: &drift_core::Entity| matches!(e.kind, EntityKind::Line { .. });
    ed.doc.iter().filter(|(_, e)| line(e)).count()
}

pub(crate) fn near(a: &[DVec2], b: &[DVec2]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.distance(*q) < 1e-6)
}

/// Undoing takes back exactly `edit`, and redoing gives it again.
pub(crate) fn one_step(ed: &mut Editor, edit: impl FnOnce(&mut Editor)) {
    let (before, depth) = (ed.doc.clone(), ed.history.undo_depth());
    edit(ed);
    assert_eq!(ed.history.undo_depth(), depth + 1, "one undo step");
    let after = ed.doc.clone();
    assert!(ed.undo());
    assert!(ed.doc == before, "undone");
    assert!(ed.redo());
    assert!(ed.doc == after, "redone");
}

pub(crate) fn set_layout(ed: &mut Editor, id: ArrayId, layout: ArrayLayout) {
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
        across: None,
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

/// An array's source door changed to another size: its copies are of that size too. One of
/// the copies isn't changed by itself, and nothing is left behind of trying.
#[test]
fn an_arrays_doors_change_size_with_their_source() {
    use crate::library::entry;
    let mut ed = Editor::default();
    let size = |name: &str| entry(name).unwrap();
    ed.place_library(size("Door – Single Swing – 36\""), DVec2::ZERO, 0.0, false);
    let door = ed.doc.instances().next().unwrap().0;
    let draft = ed.array_draft(&[], &[door], row(3.0, 2000.0), ArrayBase::default());
    let id = ed.make_array(draft).unwrap();
    let blocks = |ed: &Editor| -> std::collections::BTreeSet<_> {
        ed.doc.instances().map(|(_, i)| i.block).collect()
    };
    ed.selected_instances = [door].into();
    one_step(&mut ed, |ed| {
        ed.replace_with_library(size("Door – Single Swing – 28\""))
    });
    assert_eq!(ed.doc.instances().count(), 3);
    let narrow = ed.doc.block_named("Door – Single Swing – 28\"").unwrap();
    assert_eq!(blocks(&ed), [narrow].into());
    assert!(up_to_date(&ed));
    let copy = ed.doc.array(id).unwrap().made.blocks[&(1, door)];
    let before = ed.doc.clone();
    let steps = ed.history.undo_depth();
    ed.selected_instances = [copy].into();
    ed.replace_with_library(size("Door – Single Swing – 32\""));
    assert_eq!(ed.out.notice.as_deref(), Some(crate::arrays::FOLLOWS));
    assert_eq!(blocks(&ed), [narrow].into());
    assert!(ed.doc == before, "a block no copy shows was added");
    assert_eq!(ed.history.undo_depth(), steps);
    // Picked whole, they all change.
    ed.selected_instances = ed.doc.instances().map(|(id, _)| id).collect();
    one_step(&mut ed, |ed| {
        ed.replace_with_library(size("Door – Single Swing – 32\""))
    });
    let wider = ed.doc.block_named("Door – Single Swing – 32\"").unwrap();
    assert_eq!(blocks(&ed), [wider].into());
    assert!(up_to_date(&ed));
}

#[test]
fn moved_whole_it_takes_its_center_along_and_alone_the_source_doesnt() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, ring(4.0, 50.0, 0.0));
    let center = |ed: &Editor| match &ed.doc.array(id).unwrap().layout {
        ArrayLayout::Circular { center, .. } => v(center[0].value, center[1].value),
        _ => panic!(),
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
    one_step(&mut ed, |ed| move_by(ed, &[v(4.0, 3.0), v(24.0, 10.0)]));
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
            across: None,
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
pub(crate) fn pointer(at: DVec2) -> crate::editor::Pointer {
    crate::editor::Pointer::new(at, 0.5)
}

/// The Array tool on array `id`.
pub(crate) fn on_canvas(
    ed: &mut Editor,
    id: ArrayId,
    set: CanvasSet,
    dragged: bool,
) -> Box<dyn Tool> {
    ed.array_to_canvas(id, set, dragged);
    ToolKind::Array.create()
}

pub(crate) fn spacing(ed: &Editor, id: ArrayId) -> f64 {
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

/// The picks moved by G: the pointer to each of `offsets` in turn, the last one clicked.
pub(crate) fn move_by(ed: &mut Editor, offsets: &[DVec2]) {
    let from = v(300.0, 300.0);
    let mut tool = ToolKind::Select.create();
    assert!(tool.key(ToolKey::G, Some(&pointer(from)), ed));
    for d in offsets {
        tool.handle(Input::Hover(pointer(from + *d)), ed);
    }
    let last = pointer(from + *offsets.last().unwrap());
    tool.handle(Input::Click(last, Default::default()), ed);
}

/// The picks turned by R about `pivot`, by a typed angle.
pub(crate) fn turn_by(ed: &mut Editor, pivot: DVec2, degrees: f64) {
    let mut tool = ToolKind::Select.create();
    let at = pointer(v(300.0, 300.0));
    assert!(tool.key(ToolKey::R, Some(&at), ed));
    assert!(tool.key(ToolKey::B, Some(&at), ed));
    tool.handle(Input::Click(pointer(pivot), Default::default()), ed);
    tool.set_typed([Some(degrees), None]);
    tool.commit_typed(&at, ed);
}

pub(crate) fn hole(ed: &mut Editor, at: DVec2) -> (EntityId, EntityId) {
    ed.doc.begin();
    let c = ed.doc.add_point(at);
    let hole = ed.doc.add_circle(c, 2.0).unwrap();
    ed.commit("Hole");
    (hole, c)
}

pub(crate) fn ring_center(ed: &Editor, id: ArrayId) -> DVec2 {
    match &ed.doc.array(id).unwrap().layout {
        ArrayLayout::Circular { center, .. } => v(center[0].value, center[1].value),
        _ => panic!("no ring"),
    }
}

/// Making the arrays again would change nothing.
pub(crate) fn up_to_date(ed: &Editor) -> bool {
    let mut doc = ed.doc.clone();
    drift_geom::arrays::regenerate(&mut doc) == Default::default() && doc == ed.doc
}

/// Only a move or turn of the whole array takes its center: a source sized by a variable
/// doesn't, though making the array left its copies picked.
#[test]
fn a_variable_that_moves_the_source_leaves_the_center() {
    let mut ed = Editor::default();
    let (k, c) = hole(&mut ed, v(50.0, 0.0));
    let r = ed.add_variable("R", "50 mm", Kind::Length).unwrap();
    ed.doc.begin();
    let o = ed.doc.add_point(v(0.0, 0.0));
    let at = v(0.0, 0.0);
    ed.doc
        .add_constraint(drift_core::Constraint::Fix { point: o, at })
        .unwrap();
    let (a, b, value) = (o, c, 50.0);
    let d = ed
        .doc
        .add_constraint(drift_core::Constraint::HorizontalDistance { a, b, value })
        .unwrap();
    ed.doc.set_expression(d, Some("R".into()));
    ed.commit("Dimension");
    let id = array(&mut ed, &[k], ring(4.0, 0.0, 0.0));
    assert_eq!(ed.selected_arrays(), [id].into());
    ed.set_variable(r, "80 mm").unwrap();
    assert!(ed.doc.point(c).unwrap().distance(v(80.0, 0.0)) < 1e-6);
    assert_eq!(ring_center(&ed, id), v(0.0, 0.0));
    assert!(up_to_date(&ed));
}

#[test]
fn dragged_out_and_back_the_center_is_back_too() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, ring(4.0, 50.0, 0.0));
    ed.selection.extend(ids.iter().copied());
    let from = v(300.0, 300.0);
    let mut tool = ToolKind::Select.create();
    assert!(tool.key(ToolKey::G, Some(&pointer(from)), &mut ed));
    tool.handle(Input::Hover(pointer(from + v(20.0, 5.0))), &mut ed);
    assert!(ring_center(&ed, id).distance(v(70.0, 5.0)) < 1e-9);
    tool.handle(Input::Hover(pointer(from)), &mut ed);
    assert_eq!(ring_center(&ed, id), v(50.0, 0.0));
    tool.cancel(&mut ed);
    assert_eq!(ring_center(&ed, id), v(50.0, 0.0));
}

/// A circle's turn doesn't show in its points: the turn itself says where the array goes.
#[test]
fn a_ring_or_row_of_one_hole_turns_whole() {
    let mut ed = Editor::default();
    let (k, c) = hole(&mut ed, v(50.0, 0.0));
    let id = array(&mut ed, &[k], ring(6.0, 0.0, 0.0));
    ed.selection.insert(k);
    one_step(&mut ed, |ed| turn_by(ed, v(0.0, 0.0), 30.0));
    assert!(ring_center(&ed, id).distance(v(0.0, 0.0)) < 1e-9);
    let at = ed.doc.point(c).unwrap();
    assert!(at.distance(DVec2::from_angle(30f64.to_radians()) * 50.0) < 1e-6);
    assert!(up_to_date(&ed));

    let mut ed = Editor::default();
    let (k, c) = hole(&mut ed, v(0.0, 0.0));
    let id = array(&mut ed, &[k], row(3.0, 20.0));
    ed.selection.insert(k);
    one_step(&mut ed, |ed| turn_by(ed, v(0.0, 0.0), 90.0));
    let made = ed.doc.array(id).unwrap().made.points[&(2, c)];
    assert!(ed.doc.point(made).unwrap().distance(v(0.0, 40.0)) < 1e-9);
}

#[test]
fn a_trim_or_extend_to_a_copy_isnt_joined_to_it() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    array(&mut ed, &ids, row(2.0, 50.0));
    let mut line = |a: DVec2, b: DVec2| {
        ed.doc.begin();
        let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
        let l = ed.doc.add_line(a, b).unwrap();
        ed.commit("Line");
        l
    };
    // Through a copy's corner, through its side, and up to its corner.
    let through = line(v(50.0, 20.0), v(70.0, 0.0));
    let side = line(v(40.0, 5.0), v(80.0, 5.0));
    let short = line(v(80.0, 30.0), v(70.0, 20.0));
    ed.trim_at(through, v(65.0, 5.0)).unwrap();
    ed.trim_at(side, v(55.0, 5.0)).unwrap();
    ed.extend_at(short, v(70.0, 20.0)).unwrap();
    for (_, e) in ed.doc.iter().filter(|(id, _)| !ed.is_made(*id)) {
        assert!(e.kind.points().all(|p| !ed.is_made(p)), "{e:?}");
    }
    for (_, c) in ed.doc.constraints() {
        assert!(!c.entities().any(|e| ed.is_made(e)), "{c:?}");
    }
}

#[test]
fn combine_and_make_block_dont_use_up_an_array() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(3.0, 50.0));
    let copies = ed.array_pick_set(id);
    let (other, _) = hole(&mut ed, v(10.0, 5.0));
    let before = ed.doc.clone();
    for picked in [ids.iter().copied().collect(), copies] {
        ed.selection = picked;
        assert!(ed.make_block("B").is_err());
        ed.selection.insert(other);
        assert!(
            ed.combine_shapes(drift_geom::combine::Op::Add).is_err(),
            "combined"
        );
        assert!(ed.doc == before);
    }
}

/// The first copy's handle of a row filled at most so far apart sets how far, not the length.
#[test]
fn a_filled_rows_first_handle_sets_the_most() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let fill = Sizing::Fill {
        most: 30.0.into(),
        length: 120.0.into(),
    };
    let layout = ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: fill,
        clear: false,
        across: None,
    };
    let id = array(&mut ed, &ids, layout);
    let mut tool = on_canvas(&mut ed, id, CanvasSet::Spacing, true);
    tool.handle(
        Input::DragEnd(pointer(v(29.0, 5.0)), Default::default()),
        &mut ed,
    );
    // At most 24: the 120 stays, in five.
    assert_eq!(starts(&ed, id).len(), 5);
    assert!(starts(&ed, id)[4].distance(v(120.0, 0.0)) < 1e-9);
}

#[test]
fn copies_of_a_block_copy_follow_as_it_is_dragged() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.selection = ids.into_iter().collect();
    let desk = ed.make_block("Desk").unwrap();
    let draft = ed.array_draft(&[], &[desk], row(3.0, 50.0), ArrayBase::default());
    let id = ed.make_array(draft).unwrap();
    let copy = ed.doc.array(id).unwrap().made.blocks[&(1, desk)];
    ed.selection.clear();
    ed.selected_instances = [desk].into();
    let from = v(300.0, 300.0);
    let mut tool = ToolKind::Select.create();
    assert!(tool.key(ToolKey::G, Some(&pointer(from)), &mut ed));
    tool.handle(Input::Hover(pointer(from + v(0.0, 40.0))), &mut ed);
    let at = |i| ed.doc.instance(i).unwrap().at;
    assert!(at(desk).y > 40.0);
    assert_eq!(at(copy), at(desk) + v(50.0, 0.0));
}

/// The arc between the source and a line outside it leads nowhere on the copies.
#[test]
fn a_corner_rounded_with_a_line_outside_gives_no_arc() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids[..1], row(3.0, 50.0));
    let corner = ed.doc.get(ids[1]).unwrap().kind.points().next().unwrap();
    ed.fillet(corner, 2.0).unwrap();
    assert_eq!(ed.doc.array(id).unwrap().source, ids[..1]);
    assert!(up_to_date(&ed));
}

/// Each kind of cut gives the source its pieces, and what is made again is what was made,
/// hatches and seeds too.
#[test]
fn a_cut_source_keeps_its_pieces_and_stays_up_to_date() {
    for layout in [row(3.0, 50.0), ring(5.0, 60.0, 20.0)] {
        let mut ed = Editor::default();
        let mut ids = square(&mut ed);
        let f = ed.add_fill_at(v(5.0, 5.0)).unwrap();
        ids.push(hole(&mut ed, v(5.0, 5.0)).0);
        ed.doc.begin();
        let mut fill = ed.doc.fill(f).unwrap().clone();
        fill.kind = drift_core::FillKind::Hatch(drift_core::Hatch::new("ANSI31"));
        ed.doc.set_fill(f, fill);
        ed.commit("Hatch");
        let id = array(&mut ed, &ids, layout);
        ed.selection.clear();
        let first = |ed: &Editor, l: EntityId| {
            let kind = ed.doc.get(l).unwrap().kind;
            kind.points().next().unwrap()
        };
        let pieces = |ed: &Editor| ed.doc.array(id).unwrap().source.len();
        let p = first(&ed, ids[2]);
        ed.fillet(p, 2.0).unwrap();
        assert_eq!(pieces(&ed), 6, "fillet");
        let p = first(&ed, ids[1]);
        ed.chamfer(p, 1.0, 2.0).unwrap();
        assert_eq!(pieces(&ed), 7, "chamfer");
        ed.split_at(ids[3], v(0.0, 5.0)).unwrap();
        assert_eq!(pieces(&ed), 8, "split");
        ed.split_at(ids[4], v(7.0, 5.0)).unwrap();
        assert_eq!(pieces(&ed), 9, "split circle");
        ed.selection = ed.doc.array(id).unwrap().source.iter().copied().collect();
        turn_by(&mut ed, v(5.0, 5.0), 33.0);
        assert!(up_to_date(&ed), "turned");
        ed.selection = ed.doc.array(id).unwrap().source.iter().copied().collect();
        move_by(&mut ed, &[v(7.0, 3.0), v(14.0, 6.0)]);
        assert!(up_to_date(&ed), "moved");
    }
}

#[test]
fn exploding_the_source_or_a_copy_detaches_the_array() {
    for (pick_source, to_groups) in [(true, false), (false, true)] {
        let mut ed = Editor::default();
        let ids = square(&mut ed);
        ed.selection = ids.into_iter().collect();
        let desk = ed.make_block("Desk").unwrap();
        let draft = ed.array_draft(&[], &[desk], row(4.0, 50.0), ArrayBase::default());
        let id = ed.make_array(draft).unwrap();
        let copy = ed.doc.array(id).unwrap().made.blocks[&(1, desk)];
        ed.selection.clear();
        ed.selected_instances = [if pick_source { desk } else { copy }].into();
        one_step(&mut ed, |ed| {
            if to_groups {
                ed.explode_to_groups();
            } else {
                ed.explode_selected();
            }
        });
        assert!(!ed.doc.has_arrays());
        assert_eq!((ed.doc.instances().count(), lines(&ed)), (3, 4));
    }
}

/// A look or a fill given to a copy alone goes back to the source's, and Drift says why.
#[test]
fn a_look_given_to_a_copy_goes_back_with_a_notice() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let id = array(&mut ed, &ids, row(3.0, 50.0));
    let made = ed.doc.array(id).unwrap().made.clone();
    let before = ed.doc.clone();
    let layer = ed.add_layer("Other");
    ed.selection = made.curves.values().copied().collect();
    ed.out.notice = None;
    ed.move_selection_to_layer(layer);
    let was = |ed: &Editor, c| ed.doc.get(c).unwrap().layer;
    let curve = *made.curves.values().next().unwrap();
    assert_eq!(was(&ed, curve), before.get(curve).unwrap().layer);
    assert_eq!(ed.out.notice.as_deref(), Some(crate::arrays::FOLLOWS));
    ed.out.notice = None;
    let fill = *made.fills.values().next().unwrap();
    let mut f = ed.doc.fill(fill).unwrap().clone();
    f.opacity = 0.2;
    ed.doc.begin();
    ed.doc.set_fill(fill, f);
    ed.commit("Opacity");
    assert_eq!(ed.doc.fill(fill), before.fill(fill));
    assert_eq!(ed.out.notice.as_deref(), Some(crate::arrays::FOLLOWS));
}

/// An offset's pieces in the source go with what the offset is of.
#[test]
fn an_array_with_an_offset_in_it_goes_whole() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let x = ed.offset(ids[0], 2.0, v(5.0, -5.0)).unwrap();
    let all: Vec<EntityId> = ids.iter().copied().chain(ed.offset_curves(x)).collect();
    let id = array(&mut ed, &all, ring(4.0, 50.0, 0.0));
    let pick = |ed: &mut Editor| {
        ed.selection = all.iter().copied().chain(ed.array_pick_set(id)).collect();
    };
    pick(&mut ed);
    move_by(&mut ed, &[v(20.0, 5.0)]);
    assert!(ring_center(&ed, id).distance(v(70.0, 5.0)) < 1e-9);
    pick(&mut ed);
    assert_eq!(ed.nudge(v(10.0, 0.0)), Some(true));
    assert!(ring_center(&ed, id).distance(v(80.0, 5.0)) < 1e-9);
    pick(&mut ed);
    turn_by(&mut ed, v(0.0, 0.0), 90.0);
    assert!(ring_center(&ed, id).distance(v(-5.0, 80.0)) < 1e-9);
    assert!(up_to_date(&ed));
}

/// A fill that comes to end at a curve outside the source goes from the copies in that step,
/// and it is said.
#[test]
fn a_fill_the_copies_cant_have_goes_at_once() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_fill_at(v(5.0, 2.0)).unwrap();
    array(&mut ed, &ids, row(3.0, 50.0));
    ed.selection.clear();
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(-5.0, 5.0)),
        ed.doc.add_point(v(15.0, 5.0)),
    );
    ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    (ed.out.notice, ed.out.info) = (None, None);
    one_step(&mut ed, |ed| {
        ed.trim_at(ids[1], v(10.0, 8.0)).unwrap();
        assert!(up_to_date(ed));
        assert_eq!(ed.doc.fills().count(), 1);
        assert!(ed.out.has_message(), "said");
    });
    let text = drift_io::save(&ed.doc, &Default::default());
    let opened = Editor::new(drift_io::load(&text).unwrap().0);
    assert_eq!(opened.doc.fills().count(), 1);
    assert_eq!(opened.out.notice, None);
}

/// A rounding that uses up the source's lines leaves the array with the arc.
#[test]
fn a_corner_rounded_all_the_way_keeps_the_array() {
    for both in [true, false] {
        let mut ed = Editor::default();
        ed.doc.begin();
        let ps = [v(20.0, 0.0), v(0.0, 0.0), v(0.0, 20.0)].map(|p| ed.doc.add_point(p));
        let l = [
            ed.doc.add_line(ps[0], ps[1]).unwrap(),
            ed.doc.add_line(ps[1], ps[2]).unwrap(),
        ];
        ed.commit("L");
        let id = array(&mut ed, &l[..if both { 2 } else { 1 }], row(3.0, 50.0));
        one_step(&mut ed, |ed| {
            let arc = ed.fillet(ps[1], 20.0).unwrap();
            assert_eq!(ed.doc.array(id).unwrap().source, [arc]);
        });
        assert_eq!(ed.doc.array(id).unwrap().made.curves.len(), 2);
        assert!(up_to_date(&ed));
    }
}

/// The base point turns with the array, so its handles stay on the copies.
#[test]
fn the_base_point_turns_with_the_array() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let base = ArrayBase::Middle(v(5.0, 0.0));
    let draft = ed.array_draft(&ids, &[], row(3.0, 20.0), base);
    let id = ed.make_array(draft).unwrap();
    ed.selection.extend(ids.iter().copied());
    // The middle of the right side, at (10, 5), is now the middle of the top one.
    turn_by(&mut ed, v(0.0, 0.0), 90.0);
    let a = ed.doc.array(id).unwrap();
    assert!(ed.array_base(a).unwrap().distance(v(-5.0, 10.0)) < 1e-9);
}

/// A turn that relations keep the source out of leaves the center where it is.
#[test]
fn a_turn_held_back_leaves_the_center() {
    let mut ed = Editor::default();
    let (k, c) = hole(&mut ed, v(50.0, 0.0));
    ed.doc.begin();
    let line = [v(-100.0, 0.0), v(100.0, 0.0)].map(|p| ed.doc.add_point(p));
    let l = ed.doc.add_line(line[0], line[1]).unwrap();
    for (point, at) in line.into_iter().zip([v(-100.0, 0.0), v(100.0, 0.0)]) {
        let fix = drift_core::Constraint::Fix { point, at };
        ed.doc.add_constraint(fix).unwrap();
    }
    let on = drift_core::Constraint::PointOnCurve { point: c, curve: l };
    ed.doc.add_constraint(on).unwrap();
    ed.commit("Rail");
    let id = array(&mut ed, &[k], ring(4.0, 0.0, 0.0));
    ed.selection.insert(k);
    turn_by(&mut ed, v(20.0, 0.0), 30.0);
    let at = ed.doc.point(c).unwrap();
    assert!(
        at.x < 49.0 && at.y.abs() < 1e-6,
        "slid along the rail: {at}"
    );
    assert_eq!(ring_center(&ed, id), v(0.0, 0.0));
    assert!(up_to_date(&ed));
}

#[test]
fn copies_follow_a_radius_or_a_scale_as_it_is_dragged() {
    let mut ed = Editor::default();
    let (k, c) = hole(&mut ed, v(0.0, 0.0));
    let id = array(&mut ed, &[k], row(3.0, 50.0));
    let copy = ed.doc.array(id).unwrap().made.curves[&(1, k)];
    let radius = |ed: &Editor, c| match ed.doc.shape(c) {
        Some(Shape::Circle { radius, .. }) => radius,
        s => panic!("{s:?}"),
    };
    ed.doc.begin();
    assert!(ed.drag_radius(k, 5.0));
    assert_eq!(radius(&ed, copy), 5.0);
    assert!(ed.scale_geometry(
        &[k],
        &[c].into(),
        v(0.0, 0.0),
        DVec2::splat(2.0),
        false,
        &[]
    ));
    assert_eq!(radius(&ed, copy), 10.0);
}

/// A Ctrl box takes or lets go of an array whole, whichever of its copies it covers.
#[test]
fn a_ctrl_box_picks_an_array_whole() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(3.0, 50.0));
    ed.selection.clear();
    let mods = crate::tools::Modifiers {
        command: true,
        ..Default::default()
    };
    let drag = |ed: &mut Editor| {
        let mut tool = ToolKind::Select.create();
        tool.handle(Input::DragStart(pointer(v(45.0, -5.0)), mods), ed);
        tool.handle(Input::Drag(pointer(v(65.0, 15.0))), ed);
        tool.handle(Input::DragEnd(pointer(v(65.0, 15.0)), mods), ed);
    };
    drag(&mut ed);
    assert_eq!(ed.selected_arrays(), [id].into());
    drag(&mut ed);
    assert!(ed.selection.is_empty());
}

/// In a group with its copies, an array goes whole by Align and Distribute too.
#[test]
fn a_grouped_array_distributes_whole() {
    let mut ed = Editor::default();
    let (k, _) = hole(&mut ed, v(0.0, 0.0));
    let others = [-100.0, 300.0].map(|x| hole(&mut ed, v(x, 0.0)).0);
    let id = array(&mut ed, &[k], ring(4.0, 0.0, 10.0));
    ed.selection.insert(k);
    ed.make_group().unwrap();
    ed.selection.extend(others);
    let before = ring_center(&ed, id);
    let done = ed.distribute(
        crate::distribute::Axis::Horizontal,
        crate::distribute::Spacing::Centers,
    );
    assert!(done.is_ok());
    let shift = ring_center(&ed, id) - before;
    let source = match ed.doc.shape(k) {
        Some(Shape::Circle { center, .. }) => center,
        s => panic!("{s:?}"),
    };
    assert!(shift.x > 50.0, "{shift}");
    assert!((source - shift).distance(v(0.0, 0.0)) < 1e-6);
    assert!(up_to_date(&ed));
}

#[test]
fn walls_from_lines_or_curves_leave_an_array_alone() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let mut line = |y: f64| {
        let (a, b) = (ed.doc.add_point(v(0.0, y)), ed.doc.add_point(v(3000.0, y)));
        ed.doc.add_line(a, b).unwrap()
    };
    let pair = [line(0.0), line(100.0)];
    ed.commit("Lines");
    let layout = ArrayLayout::Linear {
        direction: 90.0.into(),
        sizing: Sizing::Spacing {
            count: 3.0.into(),
            spacing: 2000.0.into(),
        },
        clear: false,
        across: None,
    };
    let id = array(&mut ed, &pair, layout);
    let copies: Vec<EntityId> = ed.array_pick_set(id).into_iter().collect();
    let before = ed.doc.clone();
    for picked in [&pair[..], &copies] {
        assert!(ed.walls_from_lines(picked).unwrap_err().contains("array"));
        assert!(ed.walls_from_curves(picked).unwrap_err().contains("array"));
        assert!(ed.doc == before);
    }
}

/// Sized by something else, a row keeps its places, whichever way it runs.
#[test]
fn a_row_sized_another_way_is_the_same_row() {
    use crate::arrays::RowBy::{Fill, Length, Spacing};
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_variable("W", "20 mm", Kind::Length).unwrap();
    let amount = |ed: &Editor, t: &str| ed.array_amount(t, Kind::Length).unwrap();
    let spaced = |spacing: drift_core::Amount, clear: bool| ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: Sizing::Spacing {
            count: 4.0.into(),
            spacing,
        },
        clear,
        across: None,
    };
    let filled = |clear: bool| ArrayLayout::Linear {
        direction: 30.0.into(),
        sizing: Sizing::Fill {
            most: 30.0.into(),
            length: 100.0.into(),
        },
        clear,
        across: None,
    };
    let rows = [
        spaced(20.0.into(), false),
        spaced((-20.0).into(), false),
        spaced(5.0.into(), true),
        spaced((-4.0).into(), true),
        spaced(amount(&ed, "W"), false),
        spaced(amount(&ed, "-W - (10 mm)"), false),
        filled(false),
        filled(true),
    ];
    for row in rows {
        let id = array(&mut ed, &ids, row.clone());
        let before = starts(&ed, id);
        for by in [Length, Fill, Spacing, Fill, Length, Spacing] {
            let layout = ed
                .array_sized_by(ed.doc.array(id).unwrap(), false, by)
                .unwrap();
            ed.edit_array(id, "Array", |a| a.layout = layout).unwrap();
            assert!(near(&starts(&ed, id), &before), "{row:?} by {by:?}");
        }
        ed.selection = ed.array_pick_set(id);
        ed.delete_selection();
    }
    // An expression that still says the same thing stays.
    let row = spaced(amount(&ed, "W"), false);
    let id = array(&mut ed, &ids, row);
    let filled = ed
        .array_sized_by(ed.doc.array(id).unwrap(), false, Fill)
        .unwrap();
    assert_eq!(filled.amounts()[1].expr.as_deref(), Some("W"));
    // One place fills no length.
    set_layout(&mut ed, id, row_of_one());
    assert!(
        ed.array_sized_by(ed.doc.array(id).unwrap(), false, Fill)
            .is_err()
    );
}

#[test]
fn a_copys_fill_stays_and_bringing_it_forward_says_why_not() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let id = array(&mut ed, &ids, row(3.0, 50.0));
    let fill = *ed
        .doc
        .array(id)
        .unwrap()
        .made
        .fills
        .values()
        .next()
        .unwrap();
    let (before, steps) = (ed.doc.clone(), ed.history.undo_depth());
    ed.selection.clear();
    ed.selected_fills = [fill].into();
    ed.out.notice = None;
    ed.delete_selection();
    assert!(ed.doc == before && ed.history.undo_depth() == steps);
    assert_eq!(ed.out.notice.as_deref(), Some(crate::arrays::FOLLOWS));
    // With the array, it goes.
    ed.selection = ed.array_pick_set(id);
    ed.selected_fills = [fill].into();
    ed.delete_selection();
    assert_eq!((ed.doc.has_arrays(), ed.doc.fills().count()), (false, 1));
}

/// The tool sets what the pointer does; what else changed meanwhile stays.
#[test]
fn the_array_tool_keeps_a_count_changed_meanwhile() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(3.0, 20.0));
    let mut tool = on_canvas(&mut ed, id, CanvasSet::Spacing, false);
    tool.handle(Input::Hover(pointer(v(35.0, 5.0))), &mut ed);
    set_layout(&mut ed, id, row(6.0, 20.0));
    tool.handle(Input::Finish, &mut ed);
    assert_eq!(starts(&ed, id).len(), 5);
    assert_eq!(spacing(&ed, id), 30.0);
}

#[test]
fn a_copy_isnt_made_unique_and_a_lone_place_leaves_the_source_picked() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.selection = ids.iter().copied().collect();
    let desk = ed.make_block("Desk").unwrap();
    ed.selection.clear();
    let draft = ed.array_draft(&[], &[desk], row(3.0, 50.0), ArrayBase::default());
    let id = ed.make_array(draft).unwrap();
    let before = ed.doc.clone();
    assert_eq!(ed.make_unique(), None);
    assert!(ed.doc == before);
    set_layout(&mut ed, id, row(1.0, 50.0));
    assert_eq!(ed.selected_instances, [desk].into());
    assert_eq!(ed.arrays_by_source(), [id].into());
}

/// A point of a copy comes from the source, for what is linked to it.
#[test]
fn a_copys_point_is_rooted_in_the_source() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(3.0, 50.0));
    let made = &ed.doc.array(id).unwrap().made;
    let point = drift_core::LinkSource::Point(*made.points.values().next().unwrap());
    let roots = drift_geom::links::source_roots(&ed.doc, &point);
    assert!(ids.iter().all(|c| roots.contains(c)));
}

/// In an open group each thing goes by itself: the source moved or turned leaves the center.
#[test]
fn in_an_open_group_the_source_goes_alone() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, ring(4.0, 50.0, 0.0));
    ed.selection.extend(ids.iter().copied());
    let g = ed.make_group().unwrap();
    ed.open_group = Some(g);
    let mut alone = |edit: &dyn Fn(&mut Editor)| {
        ed.selection = ids.iter().copied().collect();
        edit(&mut ed);
        assert_eq!(ring_center(&ed, id), v(50.0, 0.0));
        assert!(up_to_date(&ed));
    };
    alone(&|ed| move_by(ed, &[v(20.0, 5.0)]));
    alone(&|ed| assert_eq!(ed.nudge(v(20.0, 5.0)), Some(true)));
    alone(&|ed| turn_by(ed, v(0.0, 0.0), 90.0));
}

/// Deleted with what they follow, copies and their fills go without a word.
#[test]
fn deleting_an_array_or_every_fill_says_nothing() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let fill = ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let (k, _) = hole(&mut ed, v(30.0, 5.0));
    ed.selection = [k].into();
    let copy = ed.make_block("Hole").unwrap();
    let draft = ed.array_draft(&ids, &[copy], row(3.0, 50.0), ArrayBase::default());
    let id = ed.make_array(draft).unwrap();
    let fills = |ed: &Editor| ed.doc.fills().map(|(f, _)| f).collect();
    // Every fill, the source's too.
    ed.selection.clear();
    ed.selected_instances.clear();
    ed.selected_fills = fills(&ed);
    ed.out.notice = None;
    ed.delete_selection();
    assert_eq!((ed.doc.fills().count(), ed.out.notice.clone()), (0, None));
    ed.undo();
    // The array by its copies, their fills picked with them.
    let made = ed.doc.array(id).unwrap().made.clone();
    ed.selection = made.curves.values().copied().collect();
    ed.selected_instances = made.blocks.values().copied().collect();
    ed.selected_fills = made.fills.values().copied().collect();
    ed.delete_selection();
    assert!(!ed.doc.has_arrays());
    assert_eq!(ed.out.notice, None);
    assert_eq!(ed.doc.fills().map(|(f, _)| f).collect::<Vec<_>>(), [fill]);
}

/// Copies are drawn where their source is: bringing it forward takes them, what is by itself
/// passes them, and they aren't brought forward alone.
#[test]
fn a_source_and_its_copies_are_stacked_as_one() {
    use crate::stack::Arrange;
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let fill = ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let id = array(&mut ed, &ids, row(4.0, 50.0));
    let made = ed.doc.array(id).unwrap().made.clone();
    ed.doc.begin();
    let ps = [v(-5.0, -5.0), v(200.0, -5.0), v(200.0, 20.0), v(-5.0, 20.0)];
    let ps = ps.map(|p| ed.doc.add_point(p));
    for i in 0..4 {
        ed.doc.add_line(ps[i], ps[(i + 1) % 4]).unwrap();
    }
    ed.commit("Round");
    let other = ed.add_fill_at(v(30.0, 15.0)).unwrap();
    ed.selection.clear();
    ed.out.notice = None;
    let order = |ed: &Editor, f| ed.doc.fill(f).unwrap().order;
    let mut stacked = |pick, how, source_on_top: bool| {
        ed.selected_fills = [pick].into();
        assert!(ed.arrange(how));
        for f in made.fills.values().chain([&fill]) {
            assert_eq!(order(&ed, *f) > order(&ed, other), source_on_top);
        }
        assert_eq!(ed.out.notice, None);
        assert!(up_to_date(&ed));
    };
    stacked(fill, Arrange::ToFront, true);
    stacked(other, Arrange::ToFront, false);
    stacked(other, Arrange::ToBack, true);
    ed.selected_fills = made.fills.values().copied().collect();
    assert!(!ed.arrange(Arrange::ToBack));
    assert_eq!(ed.out.notice.as_deref(), Some(crate::arrays::FOLLOWS));
}

#[test]
fn copies_follow_a_fillet_or_an_offset_as_it_is_dragged() {
    let mut ed = Editor::default();
    let mut ids = square(&mut ed);
    let corner = ed.doc.get(ids[2]).unwrap().kind.points().next().unwrap();
    ids.push(ed.fillet(corner, 2.0).unwrap());
    let x = ed.offset(ids[0], 2.0, v(5.0, -5.0)).unwrap();
    let all: Vec<EntityId> = ids.iter().copied().chain(ed.offset_curves(x)).collect();
    let id = array(&mut ed, &all, row(3.0, 50.0));
    let live = |ed: &Editor| {
        let mut doc = ed.doc.clone();
        let r = drift_geom::arrays::regenerate(&mut doc);
        (r.rebuilt, r.created) == (0, 0)
    };
    ed.doc.begin();
    assert!(ed.drag_fillet(ids[4], 4.0));
    assert!(live(&ed), "fillet");
    assert!(ed.drag_offset_distance(x, 6.0));
    assert!(live(&ed), "offset");
    assert!(ed.commit("Drag"));
    assert!(ed.doc.array(id).is_some());
}

/// A shape's copies are whole shapes at once: rounding its tip makes room for more, and the
/// new ones have the arc too.
#[test]
fn a_rounded_shapes_new_copies_are_whole_shapes() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let ps = [v(0.0, 0.0), v(20.0, 0.0), v(0.0, 10.0)].map(|p| ed.doc.add_point(p));
    let ids = [0, 1, 2].map(|i| ed.doc.add_line(ps[i], ps[(i + 1) % 3]).unwrap());
    let path = drift_core::Path {
        curves: ids.to_vec(),
        closed: true,
    };
    ed.doc.add_path(path).unwrap();
    ed.commit("Triangle");
    // (With no fill, whose following would put it right.)
    let fill = ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: Sizing::Fill {
            most: 1.0.into(),
            length: 200.0.into(),
        },
        clear: true,
        across: None,
    };
    let id = array(&mut ed, &ids, fill);
    let before = starts(&ed, id).len();
    one_step(&mut ed, |ed| {
        ed.fillet(ps[1], 2.0).unwrap();
    });
    let a = ed.doc.array(id).unwrap();
    assert!(starts(&ed, id).len() > before, "more fit");
    assert_eq!(a.made.paths.len(), starts(&ed, id).len());
    for p in a.made.paths.values() {
        assert_eq!(ed.doc.path(*p).unwrap().curves.len(), 4);
    }
    assert!(up_to_date(&ed));
}

/// On a big drawing the fills follow after the edit, in its step: the copies' with them.
#[test]
fn copies_fills_settle_when_the_fills_follow_later() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_fill_at(v(5.0, 2.0)).unwrap();
    array(&mut ed, &ids, row(3.0, 50.0));
    ed.selection.clear();
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(-5.0, 5.0)),
        ed.doc.add_point(v(15.0, 5.0)),
    );
    ed.doc.add_line(a, b).unwrap();
    // (And a cell between crossing lines, whose fill is of an area, no shape's: they wait only
    // for such.)
    for (a, b) in [
        (v(0.0, 105.0), v(30.0, 105.0)),
        (v(0.0, 115.0), v(30.0, 115.0)),
        (v(10.0, 100.0), v(10.0, 120.0)),
        (v(20.0, 100.0), v(20.0, 120.0)),
    ] {
        let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
        ed.doc.add_line(a, b).unwrap();
    }
    ed.commit("Lines");
    ed.add_fill_at(v(15.0, 110.0)).unwrap();
    ed.areas.defer = Some(true);
    let steps = ed.history.undo_depth();
    ed.trim_at(ids[1], v(10.0, 8.0)).unwrap();
    assert!(ed.areas.pending.is_some(), "deferred");
    ed.settle_areas();
    assert_eq!(ed.history.undo_depth(), steps + 1);
    assert_eq!(ed.doc.fills().count(), 2);
    assert!(up_to_date(&ed));
}

/// A hatched circle's copies are turned as their places are, whatever the layout was before:
/// a circle doesn't show its turn.
#[test]
fn a_hatched_holes_copies_turn_with_their_places() {
    let mut ed = Editor::default();
    let (k, _) = hole(&mut ed, v(50.0, 0.0));
    let fill = ed.add_fill_at(v(50.0, 0.0)).unwrap();
    ed.doc.begin();
    let mut f = ed.doc.fill(fill).unwrap().clone();
    let mut hatch = drift_core::Hatch::new("ANSI31");
    hatch.origin = v(50.0, 0.0);
    f.kind = drift_core::FillKind::Hatch(hatch);
    ed.doc.set_fill(fill, f);
    ed.commit("Hatch");
    let id = array(&mut ed, &[k], ring(4.0, 0.0, 0.0));
    let turned = |ed: &Editor, step: f64| {
        let a = ed.doc.array(id).unwrap();
        assert!(!a.made.fills.is_empty());
        for ((place, _), f) in &a.made.fills {
            let drift_core::FillKind::Hatch(h) = &ed.doc.fill(*f).unwrap().kind else {
                panic!("a hatch")
            };
            let off = (h.angle - step * f64::from(*place)).rem_euclid(360.0);
            assert!(off.min(360.0 - off) < 1e-6, "{place}: {}", h.angle);
        }
        assert!(up_to_date(ed));
    };
    turned(&ed, 90.0);
    one_step(&mut ed, |ed| set_layout(ed, id, ring(8.0, 0.0, 0.0)));
    turned(&ed, 45.0);
    one_step(&mut ed, |ed| set_layout(ed, id, row(4.0, 20.0)));
    turned(&ed, 0.0);
    // The hatch goes with the source, and the copies' with it, as it is moved.
    ed.selection = [k].into();
    let from = v(300.0, 300.0);
    let mut tool = ToolKind::Select.create();
    assert!(tool.key(ToolKey::G, Some(&pointer(from)), &mut ed));
    for d in [v(3.0, 2.0), v(7.0, 5.0)] {
        tool.handle(Input::Hover(pointer(from + d)), &mut ed);
        let a = ed.doc.array(id).unwrap();
        for ((place, _), f) in a.made.fills.iter().chain([(&(0, fill), &fill)]) {
            let drift_core::FillKind::Hatch(h) = &ed.doc.fill(*f).unwrap().kind else {
                panic!("a hatch")
            };
            let at = v(50.0 + 20.0 * f64::from(*place), 0.0) + d;
            assert!(
                h.origin.distance(at) < 1e-9,
                "{place}: {} not {at}",
                h.origin
            );
        }
    }
}

/// What was drawn between a source and its array is over both or under both, and goes from one
/// to the other: a fill, and a line.
#[test]
fn nothing_is_between_a_source_and_its_copies() {
    use crate::stack::{Arrange, FillRef};
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let fill = ed.add_fill_at(v(5.0, 5.0)).unwrap();
    ed.doc.begin();
    let ps = [v(55.0, 5.0), v(75.0, 5.0), v(75.0, 25.0), v(55.0, 25.0)];
    let ps = ps.map(|p| ed.doc.add_point(p));
    for i in 0..4 {
        ed.doc.add_line(ps[i], ps[(i + 1) % 4]).unwrap();
    }
    ed.commit("Box");
    let other = ed.add_fill_at(v(65.0, 20.0)).unwrap();
    let id = array(&mut ed, &ids, row(3.0, 50.0));
    let made = ed.doc.array(id).unwrap().made.clone();
    for (how, over) in [
        (Arrange::ToBack, false),
        (Arrange::ToFront, true),
        (Arrange::ToBack, false),
    ] {
        ed.selection.clear();
        ed.selected_fills = [other].into();
        assert!(ed.arrange(how), "{how:?}");
        let stack = ed.stack();
        let at = |f| {
            let f = Some(FillRef::Fill(f));
            stack.groups.iter().position(|g| g.fill == f).unwrap()
        };
        for f in made.fills.values().chain([&fill]) {
            assert_eq!(at(other) > at(*f), over, "{how:?}");
        }
        assert!(up_to_date(&ed));
    }

    let mut ed = Editor::default();
    let (k, _) = hole(&mut ed, v(0.0, 0.0));
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(-9.0, 0.0)),
        ed.doc.add_point(v(90.0, 0.0)),
    );
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let id = array(&mut ed, &[k], row(3.0, 30.0));
    let made = ed.doc.array(id).unwrap().made.clone();
    let over = |ed: &mut Editor, want: bool| {
        let stack = ed.stack();
        let drawn: Vec<EntityId> = stack.groups.iter().flat_map(|g| g.curves.clone()).collect();
        let at = |c: EntityId| drawn.iter().position(|x| *x == c).unwrap();
        for c in made.curves.values().chain([&k]) {
            assert_eq!(at(line) > at(*c), want);
        }
    };
    over(&mut ed, true);
    for (how, want) in [(Arrange::ToBack, false), (Arrange::ToFront, true)] {
        ed.selection = [line].into();
        assert!(ed.arrange(how), "{how:?}");
        over(&mut ed, want);
    }
}

#[test]
fn a_copys_end_isnt_welded() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(3.0, 10.5));
    let made = *ed
        .doc
        .array(id)
        .unwrap()
        .made
        .points
        .values()
        .next()
        .unwrap();
    let end = ed.doc.get(ids[1]).unwrap().kind.points().next().unwrap();
    let before = ed.doc.clone();
    ed.selection = [end, made].into();
    assert!(ed.weld_points(crate::weld::WeldAt::Centre).is_err());
    assert!(ed.doc == before);
}

/// On a big drawing fills follow an edit later: the array changed meanwhile keeps the copies'
/// fills made then, one for each, in each step.
#[test]
fn fills_that_follow_late_arent_made_twice() {
    let layouts = [row(4.0, 50.0), row(2.0, 50.0), row(3.0, 60.0)];
    for (layout, fills) in layouts.into_iter().zip([4, 2, 3]) {
        let mut ed = Editor::default();
        let ids = square(&mut ed);
        ed.doc.begin();
        let (a, b) = (v(5.0, -5.0), v(5.0, 15.0));
        let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
        let cross = ed.doc.add_line(a, b).unwrap();
        ed.commit("Cross");
        ed.add_fill_at(v(2.0, 5.0)).unwrap();
        let id = array(&mut ed, &ids, row(3.0, 50.0));
        let before = ed.doc.clone();
        ed.areas.defer = Some(true);
        ed.selection = [cross].into();
        ed.delete_selection();
        assert!(ed.areas.pending.is_some());
        set_layout(&mut ed, id, layout);
        ed.settle_areas();
        assert_eq!(ed.doc.fills().count(), fills);
        assert_eq!(ed.doc.array(id).unwrap().made.fills.len(), fills - 1);
        assert!(up_to_date(&ed));
        let after = ed.doc.clone();
        ed.undo();
        assert_eq!(ed.doc.fills().count(), 3);
        assert!(up_to_date(&ed));
        ed.undo();
        assert!(ed.doc == before);
        ed.redo();
        ed.redo();
        assert!(ed.doc == after);
    }
}

/// The same with steps of their own on top: a copy left out, one detached, the array deleted
/// or detached before the fills follow.
#[test]
fn late_fills_go_where_their_copies_did() {
    let after = |edit: &dyn Fn(&mut Editor, ArrayId), fills: usize, what: &str| {
        let mut ed = Editor::default();
        let ids = square(&mut ed);
        ed.doc.begin();
        let (a, b) = (v(5.0, -5.0), v(5.0, 15.0));
        let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
        let cross = ed.doc.add_line(a, b).unwrap();
        ed.commit("Cross");
        ed.add_fill_at(v(2.0, 5.0)).unwrap();
        let id = array(&mut ed, &ids, row(4.0, 50.0));
        ed.areas.defer = Some(true);
        ed.selection = [cross].into();
        ed.delete_selection();
        edit(&mut ed, id);
        ed.settle_areas();
        assert_eq!(ed.doc.fills().count(), fills, "{what}");
        let whole = |f: &drift_core::Fill| f.boundary.iter().all(|c| ed.doc.contains(*c));
        assert!(ed.doc.fills().all(|(_, f)| whole(f)), "{what}");
        assert!(!ed.doc.has_arrays() || up_to_date(&ed), "{what}");
    };
    after(
        &|ed, id| assert!(ed.leave_out(id, &[2].into()).unwrap()),
        3,
        "left out",
    );
    after(
        &|ed, id| assert!(ed.detach_copies(id, &[2].into())),
        4,
        "a copy detached",
    );
    after(&|ed, id| assert!(ed.detach_arrays(&[id])), 4, "detached");
    let delete = |ed: &mut Editor, id: ArrayId| {
        ed.selection = ed.array_pick_set(id);
        ed.delete_selection();
    };
    after(&delete, 1, "deleted");
}

/// An edit of the source that leaves its array nothing it can be made by is undone and said,
/// however it is made; one already so in the file doesn't stop other edits, and is said on
/// opening.
#[test]
fn a_source_its_array_cant_be_made_of_is_refused() {
    let mut ed = Editor::default();
    let w = ed.add_variable("W", "10", Kind::Length).unwrap();
    let ids = square(&mut ed);
    let ends = |ed: &Editor| {
        let EntityKind::Line { a, b } = ed.doc.get(ids[0]).unwrap().kind else {
            panic!()
        };
        (a, b)
    };
    let (a, b) = ends(&ed);
    ed.doc.begin();
    for line in [ids[1], ids[3]] {
        let c = drift_core::Constraint::Vertical { line };
        ed.doc.add_constraint(c).unwrap();
    }
    ed.doc
        .add_constraint(drift_core::Constraint::Fix {
            point: a,
            at: v(0.0, 0.0),
        })
        .unwrap();
    let wide = drift_core::Constraint::HorizontalDistance { a, b, value: 10.0 };
    let wide = ed.doc.add_constraint(wide).unwrap();
    ed.commit("Relations");
    ed.set_dimension_text(wide, "W").unwrap();
    let mut layout = row(3.0, -5.0);
    if let ArrayLayout::Linear { clear, .. } = &mut layout {
        *clear = true;
    }
    let id = array(&mut ed, &ids, layout.clone());
    let before = ed.doc.clone();
    // By its variable, and by a slider, which stays where it could go.
    let e = ed.set_variable(w, "4").unwrap_err().to_string();
    assert!(e.contains("on top of each other"), "{e}");
    assert!(ed.doc == before);
    assert!(ed.scrub_variable(w, 8.0));
    assert!(!ed.scrub_variable(w, 4.0));
    ed.end_scrub();
    assert!(near(&starts(&ed, id)[..1], &[v(3.0, 0.0)]));
    assert!(up_to_date(&ed));
    ed.undo();
    assert!(ed.doc == before);
    // By a drag of its side.
    let mut free = Editor::default();
    let ids = square(&mut free);
    let id = array(&mut free, &ids, layout);
    let before = free.doc.clone();
    free.selection = [ids[1]].into();
    move_by(&mut free, &[v(-3.0, 0.0), v(-6.0, 0.0)]);
    let notice = free.out.notice.take().unwrap_or_default();
    assert!(
        notice.contains("undone. The array can't be made"),
        "{notice}"
    );
    assert!(free.doc == before);
    // So in the file: it opens as it is, says so, and lets other things be drawn.
    let mut doc = free.doc.clone();
    let mut a = doc.array(id).unwrap().clone();
    if let ArrayLayout::Linear {
        sizing: Sizing::Spacing { spacing, .. },
        ..
    } = &mut a.layout
    {
        *spacing = (-50.0).into();
    }
    doc.set_array(id, a).unwrap();
    let mut opened = Editor::new(doc);
    let said = opened.out.info.clone().unwrap_or_default();
    assert!(said.contains("can't be made as it is set"), "{said}");
    opened.selection = [ids[1]].into();
    let depth = opened.history.undo_depth();
    opened.nudge(v(1.0, 0.0));
    assert_eq!(opened.history.undo_depth(), depth + 1);
    set_layout(&mut opened, id, row(3.0, 50.0));
    assert!(up_to_date(&opened));
}

/// Join corners leaves copies' corners out: with none else it says why, and is not offered.
#[test]
fn copies_corners_arent_joined() {
    let mut ed = Editor::default();
    ed.doc.begin();
    let at = [
        v(0.0, 0.0),
        v(5.0, 5.0),
        v(10.0, 0.0),
        v(0.0, -5.0),
        v(30.0, -5.0),
    ];
    let p = at.map(|p| ed.doc.add_point(p));
    let end = ed.doc.add_point(v(30.0, 0.0));
    let source = [
        ed.doc.add_line(p[0], p[1]).unwrap(),
        ed.doc.add_line(p[1], p[2]).unwrap(),
    ];
    ed.doc.add_line(p[0], p[3]).unwrap();
    ed.doc.add_line(p[3], p[4]).unwrap();
    ed.doc.add_line(p[4], end).unwrap();
    ed.commit("Zigzag");
    array(&mut ed, &source, row(3.0, 10.0));
    ed.selection.clear();
    let fill = ed.add_fill_at(v(5.0, -2.0)).unwrap();
    ed.selected_fills = [fill].into();
    assert_eq!(ed.joinable_fill(), None);
    let (before, depth) = (ed.doc.clone(), ed.history.undo_depth());
    assert!(
        ed.join_corners(fill)
            .unwrap_err()
            .contains("follow their source")
    );
    assert!(ed.doc == before && ed.history.undo_depth() == depth);
}

/// Copies of a block spaced by a clear gap follow the block's size, and an edit of something
/// else leaves them be.
#[test]
fn block_copies_keep_their_gap_as_the_block_changes() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.selection = ids.into_iter().collect();
    let desk = ed.make_block("Desk").unwrap();
    let mut layout = row(4.0, 5.0);
    if let ArrayLayout::Linear { clear, .. } = &mut layout {
        *clear = true;
    }
    let draft = ed.array_draft(&[], &[desk], layout, ArrayBase::default());
    let id = ed.make_array(draft).unwrap();
    let xs = |ed: &Editor| -> Vec<f64> {
        let from = ed.doc.instance(desk).unwrap().at.x;
        let made = &ed.doc.array(id).unwrap().made.blocks;
        (made.values())
            .map(|i| ed.doc.instance(*i).unwrap().at.x - from)
            .collect()
    };
    assert_eq!(xs(&ed), [15.0, 30.0, 45.0]);
    let block = ed.doc.instance(desk).unwrap().block;
    ed.doc.begin();
    let mut b = ed.doc.block(block).unwrap().clone();
    for item in &mut b.items {
        if let Shape::Line { a, b } = &mut item.shape {
            (a.x, b.x) = (a.x * 2.0, b.x * 2.0);
        }
    }
    ed.doc.set_block(block, b);
    ed.commit("Wider");
    assert_eq!(xs(&ed), [25.0, 50.0, 75.0]);
    assert!(up_to_date(&ed));
}
