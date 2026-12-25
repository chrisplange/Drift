//! One copy of an array by itself (#874): picked in the open array, left out, put back and
//! detached; and arrays under a slider, a handle and a scale.

use std::collections::BTreeSet;

use drift_core::{ArrayBase, ArrayLayout, DVec2, Kind, Sizing};

use crate::arrays::CanvasSet;
use crate::arrays_tests::{
    array, hole, lines, near, on_canvas, one_step, pointer, ring, ring_center, row, spacing,
    square, starts, up_to_date, v,
};
use crate::editor::Editor;
use crate::tools::{Input, Modifiers, Tool, ToolKind};

fn click(ed: &mut Editor, tool: &mut Box<dyn Tool>, at: DVec2, mods: Modifiers) {
    tool.handle(Input::Click(pointer(at), mods), ed);
}

/// A double-click as the app sends it: its first click, its second, then the double.
fn double_click(ed: &mut Editor, tool: &mut Box<dyn Tool>, at: DVec2) {
    click(ed, tool, at, Modifiers::default());
    click(ed, tool, at, Modifiers::default());
    tool.handle(Input::DoubleClick(pointer(at)), ed);
}

fn places(of: &[u32]) -> BTreeSet<u32> {
    of.iter().copied().collect()
}

fn picked(ed: &Editor) -> Vec<u32> {
    ed.picked_copies()
        .map(|(_, k)| k.into_iter().collect())
        .unwrap_or_default()
}

/// A click picks the array; a double-click opens it with that copy picked, and clicks then
/// pick copies one by one; Esc picks the array again, a click elsewhere closes it.
#[test]
fn a_double_click_opens_an_array() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let id = array(&mut ed, &ids, row(5.0, 50.0));
    let mut tool = ToolKind::Select.create();
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    let ctrl = Modifiers {
        command: true,
        ..Default::default()
    };
    // By an edge, or inside the fill.
    for at in [v(53.0, 0.0), v(55.0, 5.0)] {
        ed.selection.clear();
        ed.selected_fills.clear();
        click(&mut ed, &mut tool, at, Modifiers::default());
        assert_eq!(ed.selected_arrays(), [id].into(), "{at}");
        assert!(ed.selected_fills.is_empty());
        double_click(&mut ed, &mut tool, at);
        assert_eq!((ed.open_array(), picked(&ed)), (Some(id), vec![1]), "{at}");
        assert!(tool.cancel(&mut ed));
        assert_eq!(ed.open_array(), None);
        assert_eq!(ed.selected_arrays(), [id].into());
    }
    double_click(&mut ed, &mut tool, v(53.0, 0.0));
    click(&mut ed, &mut tool, v(153.0, 0.0), Modifiers::default());
    assert_eq!(picked(&ed), [3]);
    click(&mut ed, &mut tool, v(205.0, 5.0), shift);
    assert_eq!(picked(&ed), [3, 4]);
    click(&mut ed, &mut tool, v(155.0, 5.0), ctrl);
    assert_eq!(picked(&ed), [4]);
    click(&mut ed, &mut tool, v(103.0, 0.0), ctrl);
    assert_eq!(picked(&ed), [2, 4]);
    // On the source, or on nothing: closed.
    click(&mut ed, &mut tool, v(3.0, 0.0), Modifiers::default());
    assert_eq!(ed.open_array(), None);
    double_click(&mut ed, &mut tool, v(53.0, 0.0));
    click(&mut ed, &mut tool, v(30.0, 90.0), Modifiers::default());
    assert_eq!(ed.open_array(), None);
    assert!(ed.selection.is_empty());
}

/// A box in the open array picks whole copies; in a closed one, the array.
#[test]
fn a_box_picks_copies_in_the_open_array() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(5.0, 50.0));
    let mut tool = ToolKind::Select.create();
    let boxed = |ed: &mut Editor, tool: &mut Box<dyn Tool>, mods: Modifiers| {
        let (a, b) = (v(162.0, -5.0), v(95.0, 5.0));
        tool.handle(Input::DragStart(pointer(a), mods), ed);
        tool.handle(Input::Drag(pointer(b)), ed);
        tool.handle(Input::DragEnd(pointer(b), mods), ed);
    };
    boxed(&mut ed, &mut tool, Modifiers::default());
    assert_eq!(ed.selected_arrays(), [id].into());
    ed.open_array_at(id, 1);
    boxed(&mut ed, &mut tool, Modifiers::default());
    assert_eq!((ed.open_array(), picked(&ed)), (Some(id), vec![2, 3]));
    let ctrl = Modifiers {
        command: true,
        ..Default::default()
    };
    ed.open_array_at(id, 3);
    boxed(&mut ed, &mut tool, ctrl);
    assert_eq!(picked(&ed), [2]);
}

/// Delete leaves the picked copies out; they stay out as the array changes, and come back.
#[test]
fn deleted_copies_are_left_out_and_come_back() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let id = array(&mut ed, &ids, row(5.0, 50.0));
    ed.open_array_at(id, 2);
    one_step(&mut ed, |ed| ed.delete_selection());
    let at = |ks: &[f64]| ks.iter().map(|k| v(50.0 * k, 0.0)).collect::<Vec<_>>();
    assert!(near(&starts(&ed, id), &at(&[1.0, 3.0, 4.0])));
    assert_eq!(ed.doc.fills().count(), 4);
    assert!(ed.selection.is_empty());
    assert_eq!(ed.open_array(), Some(id));
    assert!(up_to_date(&ed));
    // Fewer, then more: the place stays empty.
    for n in [2.0, 5.0] {
        assert!(
            ed.edit_array(id, "Array", |a| a.layout = row(n, 50.0))
                .unwrap()
        );
    }
    assert!(near(&starts(&ed, id), &at(&[1.0, 3.0, 4.0])));
    let a = ed.doc.array(id).unwrap().clone();
    assert_eq!(ed.empty_places(&a), [(2, v(105.0, 5.0))]);
    one_step(&mut ed, |ed| {
        assert!(ed.put_copies_back(id, &places(&[2])).unwrap());
    });
    assert!(near(&starts(&ed, id), &at(&[1.0, 2.0, 3.0, 4.0])));
    assert_eq!(ed.doc.fills().count(), 5);
    // All of them left out: the array is still there, by its source.
    ed.open_array_at(id, 1);
    ed.selection = ed.array_pick_set(id);
    one_step(&mut ed, |ed| ed.delete_selection());
    assert!(ed.doc.array(id).unwrap().made.is_empty());
    assert_eq!(lines(&ed), 4);
    ed.selection = ids.iter().copied().collect();
    assert_eq!(ed.arrays_by_source(), [id].into());
    assert!(ed.put_copies_back(id, &places(&[1, 2, 3, 4])).unwrap());
    // Closed, Delete takes the array.
    ed.close_open_array();
    ed.selection = ed.array_pick_set(id);
    one_step(&mut ed, |ed| ed.delete_selection());
    assert!(!ed.doc.has_arrays());
    assert_eq!(lines(&ed), 4);
}

/// A copy deleted with the whole source takes the array; with other things, only itself.
#[test]
fn a_copy_deleted_with_other_things() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let (k, _) = hole(&mut ed, v(0.0, 90.0));
    let id = array(&mut ed, &ids, row(4.0, 50.0));
    ed.open_array_at(id, 1);
    ed.selection.insert(k);
    one_step(&mut ed, |ed| ed.delete_selection());
    assert!(!ed.doc.contains(k));
    assert_eq!(starts(&ed, id).len(), 2);
    ed.open_array_at(id, 2);
    ed.selection.extend(&ids);
    one_step(&mut ed, |ed| ed.delete_selection());
    assert!(!ed.doc.has_arrays());
    assert_eq!(lines(&ed), 0);
}

/// One copy detached is plain, with its fill, and its place is empty; the others follow on.
#[test]
fn a_copy_is_detached_by_itself() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let id = array(&mut ed, &ids, row(4.0, 50.0));
    let before = lines(&ed);
    ed.open_array_at(id, 2);
    let free: Vec<_> = ed.selection.iter().copied().collect();
    one_step(&mut ed, |ed| {
        assert!(ed.detach_copies(id, &places(&[2])));
        assert_eq!(ed.selection, free.iter().copied().collect());
    });
    assert_eq!((lines(&ed), ed.doc.fills().count()), (before, 4));
    assert_eq!(free.len(), 4);
    assert!(free.iter().all(|c| ed.array_of(*c).is_none()));
    assert!(up_to_date(&ed));
    // The source moves: the detached one stays, and can be edited.
    let depth = ed.history.undo_depth();
    ed.selection = ids.iter().copied().collect();
    ed.nudge(v(0.0, 7.0));
    assert_eq!(ed.history.undo_depth(), depth + 1);
    assert!(starts(&ed, id).iter().all(|p| p.y == 7.0));
    let at = |ed: &Editor| ed.doc.shape(free[0]).unwrap().bounds().min;
    assert_eq!(at(&ed).y, 0.0);
    ed.selection = free.iter().copied().collect();
    ed.nudge(v(0.0, 3.0));
    assert_eq!(at(&ed).y, 3.0);
    assert!(up_to_date(&ed));
    // The place can be filled again beside it.
    assert!(ed.put_copies_back(id, &places(&[2])).unwrap());
    assert_eq!(lines(&ed), before + 4);
    // The last ones: the array itself.
    one_step(&mut ed, |ed| {
        assert!(ed.detach_copies(id, &places(&[1, 2, 3])));
    });
    assert!(!ed.doc.has_arrays());
    assert_eq!(lines(&ed), before + 4);
}

/// Exploding one block copy of the open array detaches it alone.
#[test]
fn a_block_copy_is_exploded_alone() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.selection = ids.into_iter().collect();
    ed.make_block("Box").expect("a block");
    let source = ed.doc.instances().next().unwrap().0;
    let draft = ed.array_draft(&[], &[source], row(4.0, 50.0), ArrayBase::default());
    let id = ed.make_array(draft).unwrap();
    // A double-click opens the array, and once in, the block.
    let mut tool = ToolKind::Select.create();
    double_click(&mut ed, &mut tool, v(103.0, 0.0));
    assert_eq!((ed.open_array(), picked(&ed)), (Some(id), vec![2]));
    one_step(&mut ed, |ed| {
        ed.explode_selected();
    });
    assert_eq!(ed.doc.array(id).unwrap().made.blocks.len(), 2);
    assert_eq!(lines(&ed), 4);
    assert!(up_to_date(&ed));
    double_click(&mut ed, &mut tool, v(53.0, 0.0));
    double_click(&mut ed, &mut tool, v(53.0, 0.0));
    assert!(ed.block_edit.is_some());
}

/// The array undone while it is open is open no more.
#[test]
fn undo_past_the_array_closes_it() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(4.0, 50.0));
    ed.open_array_at(id, 1);
    assert!(ed.undo());
    assert_eq!(ed.open_array(), None);
    assert_eq!(ed.picked_copies(), None);
    assert!(ed.redo());
    assert!(up_to_date(&ed));
}

/// The copies come and go as a slider that drives the count moves, not when it is let go.
#[test]
fn copies_follow_a_slider() {
    let mut ed = Editor::default();
    let n = ed.add_variable("N", "3", Kind::Number).unwrap();
    let ids = square(&mut ed);
    let mut layout = row(3.0, 50.0);
    if let ArrayLayout::Linear {
        sizing: Sizing::Spacing { count, .. },
        ..
    } = &mut layout
    {
        *count = ed.array_amount("N", Kind::Number).unwrap();
    }
    let id = array(&mut ed, &ids, layout);
    let depth = ed.history.undo_depth();
    for to in [6, 2, 5] {
        assert!(ed.scrub_variable(n, f64::from(to)));
        assert_eq!(starts(&ed, id).len(), to as usize - 1);
    }
    ed.end_scrub();
    assert_eq!(ed.history.undo_depth(), depth + 1);
    assert!(ed.undo());
    assert_eq!(starts(&ed, id).len(), 2);
}

/// A handle dragged along a row keeps the direction typed for it.
#[test]
fn a_handle_keeps_the_rows_direction() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    for degrees in [30.0, 210.0, 270.0] {
        let mut layout = row(4.0, 40.0);
        if let ArrayLayout::Linear { direction, .. } = &mut layout {
            *direction = degrees.into();
        }
        let id = array(&mut ed, &ids, layout);
        let along = DVec2::from_angle(f64::to_radians(degrees));
        let mut tool = on_canvas(&mut ed, id, CanvasSet::Spacing, true);
        let to = v(5.0, 5.0) + along * 55.0 + along.perp() * 0.4;
        tool.handle(Input::Drag(pointer(to)), &mut ed);
        tool.handle(Input::DragEnd(pointer(to), Modifiers::default()), &mut ed);
        let ArrayLayout::Linear { direction, .. } = &ed.doc.array(id).unwrap().layout else {
            panic!()
        };
        assert_eq!(direction.value, degrees);
        assert!((spacing(&ed, id) - 55.0).abs() < 1e-6);
        ed.undo();
        ed.undo();
    }
    // One that runs backwards, by a spacing below 0: the way its copies go.
    let mut layout = row(4.0, -40.0);
    if let ArrayLayout::Linear { direction, .. } = &mut layout {
        *direction = 30.0.into();
    }
    let id = array(&mut ed, &ids, layout);
    let along = DVec2::from_angle(f64::to_radians(210.0));
    let mut tool = on_canvas(&mut ed, id, CanvasSet::Spacing, true);
    let to = v(5.0, 5.0) + along * 55.0 + along.perp() * 0.4;
    tool.handle(Input::DragEnd(pointer(to), Modifiers::default()), &mut ed);
    let ArrayLayout::Linear { direction, .. } = &ed.doc.array(id).unwrap().layout else {
        panic!()
    };
    assert!((direction.value.rem_euclid(360.0) - 210.0).abs() < 1e-6);
}

/// Scaled whole, an array scales its spacing, and a ring where its center is; its source
/// alone, neither.
#[test]
fn an_array_scales_whole() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let points: BTreeSet<_> = ed
        .doc
        .defining_points(ids.iter().copied())
        .into_iter()
        .collect();
    let scale = |ed: &mut Editor, by: DVec2| {
        let arrays = ed.arrays_moving(&ids, &[]);
        ed.doc.begin();
        assert!(ed.scale_geometry(&ids, &points, v(0.0, 0.0), by, false, &arrays));
        assert!(ed.commit("Scale"));
    };
    let id = array(&mut ed, &ids, row(3.0, 40.0));
    ed.selection.extend(&ids);
    one_step(&mut ed, |ed| scale(ed, v(2.0, 2.0)));
    assert!(near(&starts(&ed, id), &[v(80.0, 0.0), v(160.0, 0.0)]));
    one_step(&mut ed, |ed| scale(ed, v(0.5, 1.0)));
    assert_eq!(spacing(&ed, id), 40.0);
    // (Across the row, it stays.)
    one_step(&mut ed, |ed| scale(ed, v(1.0, 0.5)));
    assert_eq!(spacing(&ed, id), 40.0);
    ed.selection = ids.iter().copied().collect();
    one_step(&mut ed, |ed| scale(ed, v(2.0, 2.0)));
    assert_eq!(spacing(&ed, id), 40.0);
    assert!(ed.undo());
    ed.selection = ed.array_pick_set(id);
    ed.selection.extend(&ids);
    assert!(
        ed.edit_array(id, "Array", |a| a.layout = ring(4.0, 30.0, 10.0))
            .unwrap()
    );
    ed.selection.extend(&ids);
    one_step(&mut ed, |ed| scale(ed, v(2.0, 2.0)));
    assert_eq!(ring_center(&ed, id), v(60.0, 20.0));
    assert!(up_to_date(&ed));
}

/// A click on an empty place's mark puts its copy back; the array stays picked.
#[test]
fn a_click_on_an_empty_places_mark_puts_it_back() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(4.0, 50.0));
    assert!(ed.leave_out(id, &places(&[2, 3])).unwrap());
    let mut tool = ToolKind::Select.create();
    let mark = v(105.0, 5.0);
    // (With the array not picked there is no mark, and nothing to click.)
    ed.selection.clear();
    let depth = ed.history.undo_depth();
    click(&mut ed, &mut tool, mark, Modifiers::default());
    assert_eq!(ed.history.undo_depth(), depth);
    click(&mut ed, &mut tool, v(53.0, 0.0), Modifiers::default());
    one_step(&mut ed, |ed| {
        click(ed, &mut tool, mark, Modifiers::default());
    });
    assert_eq!(starts(&ed, id).len(), 2);
    assert_eq!(ed.marked_places(), Some((id, vec![(3, v(155.0, 5.0))])));
    // In the open array too.
    ed.open_array_at(id, 1);
    click(&mut ed, &mut tool, v(155.0, 5.0), Modifiers::default());
    assert_eq!((starts(&ed, id).len(), ed.open_array()), (3, Some(id)));
}

/// Copies left out, put back and detached among other edits: every one is one step that
/// undoes exactly, the array is up to date after each, and opening the file changes nothing.
#[test]
fn copies_come_and_go_among_other_edits() {
    let mut seed = 11u64;
    let mut rnd = move |n: u32| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as u32 % n
    };
    for round in 0..60 {
        let mut ed = Editor::default();
        let ids = square(&mut ed);
        if round % 2 == 0 {
            ed.add_fill_at(v(5.0, 5.0)).unwrap();
        }
        let id = array(&mut ed, &ids, row(5.0, 50.0));
        let mut states = vec![ed.doc.clone()];
        for _ in 0..12 {
            if ed.doc.array(id).is_none() {
                break;
            }
            let some = places(&[1 + rnd(6), 1 + rnd(6)]);
            let depth = ed.history.undo_depth();
            match rnd(7) {
                0 => {
                    ed.leave_out(id, &some).unwrap();
                }
                1 => {
                    ed.put_copies_back(id, &some).unwrap();
                }
                2 => {
                    ed.detach_copies(id, &some);
                }
                3 => {
                    let n = f64::from(1 + rnd(7));
                    let layout = if rnd(2) == 0 {
                        row(n, 40.0)
                    } else {
                        ring(n, 5.0, 100.0)
                    };
                    ed.edit_array(id, "Array", |a| a.layout = layout).unwrap();
                }
                4 => {
                    ed.selection = ids.iter().copied().collect();
                    ed.nudge(v(f64::from(rnd(9)) - 4.0, 3.0));
                }
                5 => {
                    ed.open_array_at(id, 1 + rnd(4));
                    if ed.picked_copies().is_some() {
                        ed.delete_selection();
                    }
                }
                _ => {
                    if ed.undo() {
                        states.pop();
                        ed.redo();
                        states.push(ed.doc.clone());
                    }
                }
            }
            if ed.history.undo_depth() > depth {
                assert_eq!(ed.history.undo_depth(), depth + 1);
                states.push(ed.doc.clone());
            }
            assert!(ed.doc == *states.last().unwrap(), "changed in no step");
            assert!(!ed.doc.has_arrays() || up_to_date(&ed));
            let text = drift_io::save(&ed.doc, &Default::default());
            let opened = Editor::new(drift_io::load(&text).unwrap().0);
            assert!(!opened.doc.has_arrays() || up_to_date(&opened));
            assert_eq!(drift_io::save(&opened.doc, &Default::default()), text);
        }
        while let Some(was) = states.pop() {
            assert!(ed.doc == was, "undone exactly");
            ed.undo();
        }
    }
}

fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Default::default()
    }
}

/// The array is open no more once something else is picked, by any means, and Esc and Delete
/// are for that.
#[test]
fn picks_elsewhere_close_the_array() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(5.0, 50.0));
    let (k, _) = hole(&mut ed, v(0.0, 90.0));
    let text = ed.add_text(drift_core::SketchText::new("Here", v(100.0, 90.0), 8.0));
    let mut tool = ToolKind::Select.create();
    let boxed = |ed: &mut Editor, tool: &mut Box<dyn Tool>, a: DVec2, b: DVec2| {
        tool.handle(Input::DragStart(pointer(a), Modifiers::default()), ed);
        tool.handle(Input::Drag(pointer(b)), ed);
        tool.handle(Input::DragEnd(pointer(b), Modifiers::default()), ed);
    };
    // A text.
    ed.open_array_at(id, 2);
    click(&mut ed, &mut tool, v(103.0, 93.0), Modifiers::default());
    assert_eq!(ed.selected_texts, [text].into());
    assert_eq!(ed.open_array(), None);
    assert!(tool.cancel(&mut ed));
    assert!(ed.selection.is_empty() && ed.selected_texts.is_empty());
    assert_eq!(ed.open_array(), None);
    // A line's midpoint, a box round something else, a box round nothing.
    ed.open_array_at(id, 2);
    click(&mut ed, &mut tool, v(5.0, 0.0), Modifiers::default());
    assert!(!ed.selected_midpoints.is_empty());
    assert_eq!(ed.open_array(), None);
    ed.open_array_at(id, 2);
    boxed(&mut ed, &mut tool, v(-20.0, 70.0), v(20.0, 110.0));
    assert!(ed.selection.contains(&k));
    assert_eq!(ed.open_array(), None);
    ed.open_array_at(id, 2);
    boxed(&mut ed, &mut tool, v(-20.0, 170.0), v(20.0, 210.0));
    assert_eq!(ed.open_array(), None);
    // With a copy among them it stays open, by the copy.
    ed.open_array_at(id, 2);
    boxed(&mut ed, &mut tool, v(20.0, 200.0), v(80.0, -20.0));
    assert_eq!(picked(&ed), [1]);
    ed.open_array_at(id, 2);
    click(&mut ed, &mut tool, v(103.0, 93.0), shift());
    assert_eq!((picked(&ed), ed.selected_texts.len()), (vec![2], 1));
    // Another array made meanwhile is the one picked.
    ed.open_array_at(id, 2);
    let other = array(&mut ed, &[k], row(3.0, 50.0));
    assert_eq!(ed.array_handles().map(|(x, _)| x), Some(other));
}

/// Shift-click on another array picks it beside the open one's copy; Delete does what each
/// pick says.
#[test]
fn another_array_is_picked_beside_an_open_ones_copy() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let (k, _) = hole(&mut ed, v(0.0, 90.0));
    let other = array(&mut ed, &[k], row(4.0, 50.0));
    let id = array(&mut ed, &ids, row(5.0, 50.0));
    ed.open_array_at(id, 3);
    let mut tool = ToolKind::Select.create();
    let on = ed.doc.array(other).unwrap().made.curves[&(1, k)];
    let Some(drift_core::Shape::Circle { center, radius }) = ed.doc.shape(on) else {
        panic!()
    };
    let at = center + v(0.0, radius);
    click(&mut ed, &mut tool, at, shift());
    assert_eq!(picked(&ed), [3]);
    assert_eq!(ed.selected_arrays(), [other].into());
    one_step(&mut ed, |ed| ed.delete_selection());
    assert!(ed.doc.array(other).is_none());
    assert_eq!(starts(&ed, id).len(), 3);
}

/// In the open array a double-click on another copy, inside its fill too, picks that copy;
/// a Ctrl-click lets a boxed copy go with its fill.
#[test]
fn a_double_click_in_the_open_array_picks_the_copy() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let id = array(&mut ed, &ids, row(5.0, 50.0));
    let mut tool = ToolKind::Select.create();
    double_click(&mut ed, &mut tool, v(55.0, 5.0));
    double_click(&mut ed, &mut tool, v(105.0, 5.0));
    assert_eq!((ed.open_array(), picked(&ed)), (Some(id), vec![2]));
    let (a, b) = (v(162.0, -5.0), v(45.0, 15.0));
    tool.handle(Input::DragStart(pointer(a), Modifiers::default()), &mut ed);
    tool.handle(Input::Drag(pointer(b)), &mut ed);
    tool.handle(Input::DragEnd(pointer(b), Modifiers::default()), &mut ed);
    assert_eq!(picked(&ed), [1, 2, 3]);
    let ctrl = Modifiers {
        command: true,
        ..Default::default()
    };
    click(&mut ed, &mut tool, v(103.0, 0.0), ctrl);
    assert_eq!(picked(&ed), [1, 3]);
    ed.delete_selection();
    assert_eq!(ed.out.notice, None);
    assert_eq!(starts(&ed, id).len(), 2);
}

/// What is drawn in an empty place is picked by a click there, not the place filled.
#[test]
fn a_mark_gives_way_to_what_is_drawn_there() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(4.0, 50.0));
    ed.leave_out(id, &places(&[2])).unwrap();
    ed.doc.begin();
    let (a, b) = (v(80.0, 5.0), v(140.0, 5.0));
    let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    ed.selection = ed.array_pick_set(id);
    let mut tool = ToolKind::Select.create();
    click(&mut ed, &mut tool, v(105.0, 5.0), Modifiers::default());
    assert_eq!(ed.selection, [line].into());
    assert_eq!(starts(&ed, id).len(), 2);
}

/// A slider swept down and back leaves everything as it was: the copies, what is on them, and
/// what is picked.
#[test]
fn a_slider_swept_down_and_up_loses_nothing() {
    let mut ed = Editor::default();
    let n = ed.add_variable("N", "5", Kind::Number).unwrap();
    let ids = square(&mut ed);
    let mut layout = row(5.0, 50.0);
    if let ArrayLayout::Linear {
        sizing: Sizing::Spacing { count, .. },
        ..
    } = &mut layout
    {
        *count = ed.array_amount("N", Kind::Number).unwrap();
    }
    let id = array(&mut ed, &ids, layout);
    // A line from the last copy's corner, and everything grouped.
    let corner = *(ed.doc.array(id).unwrap().made.points.iter())
        .find(|((k, _), _)| *k == 4)
        .unwrap()
        .1;
    ed.doc.begin();
    let far = ed.doc.add_point(v(400.0, 90.0));
    ed.doc.add_line(corner, far).unwrap();
    ed.commit("Line");
    ed.selection.extend(&ids);
    ed.make_group();
    ed.selection = ed.array_pick_set(id);
    let (before, picks) = (ed.doc.clone(), ed.selection.clone());
    for to in [4.0, 1.0, 0.0, 2.0, 7.0, 5.0] {
        // (None at all can't be made: refused, and the last value stays.)
        assert_eq!(ed.scrub_variable(n, to), to > 0.0);
    }
    ed.end_scrub();
    assert!(ed.doc == before);
    assert_eq!(ed.selection, picks);
    // Let go at another count, the array is still picked whole.
    ed.scrub_variable(n, 7.0);
    ed.end_scrub();
    assert_eq!(ed.selected_arrays(), [id].into());
    assert_eq!(starts(&ed, id).len(), 6);
    assert!(up_to_date(&ed));
}

/// Exploding a block that isn't in the open array leaves the array as it is; exploding every
/// copy, the array goes.
#[test]
fn explode_detaches_only_what_it_explodes() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, row(4.0, 50.0));
    let (k, _) = hole(&mut ed, v(0.0, 90.0));
    ed.selection = [k].into();
    let block = ed.make_block("Hole").unwrap();
    ed.open_array_at(id, 2);
    ed.selected_instances = [block].into();
    ed.explode_selected();
    assert!(ed.doc.array(id).unwrap().skip.is_empty());
    let source = ed
        .doc
        .array(id)
        .map(|a| a.source.iter().copied().collect::<BTreeSet<_>>())
        .unwrap();
    assert_eq!(source.len(), 4);
    let (k, _) = hole(&mut ed, v(0.0, 190.0));
    ed.selection = [k].into();
    let block = ed.make_block("Other").unwrap();
    let draft = ed.array_draft(&[], &[block], row(4.0, 50.0), ArrayBase::default());
    let of_blocks = ed.make_array(draft).unwrap();
    ed.open_array_at(of_blocks, 1);
    ed.selected_instances = (ed.doc.array(of_blocks).unwrap().made.blocks.values())
        .copied()
        .collect();
    ed.explode_selected();
    assert!(ed.doc.array(of_blocks).is_none());
    assert_eq!(ed.doc.instances().count(), 1);
}

/// Scaled whole with an offset in the source, the spacing scales; a row of upright lines stretched from its side keeps its source on that side.
#[test]
fn arrays_scale_by_their_handles() {
    let scale = |ed: &mut Editor, handle: (i8, i8), by: DVec2| {
        let frame = ed.transform_box().expect("a box");
        let points = ed.doc.defining_points(frame.ids.iter().copied());
        let anchor = frame.anchor(handle.0, handle.1, false);
        let arrays = ed.arrays_moving(&frame.ids, &[]);
        ed.doc.begin();
        assert!(ed.scale_geometry(&frame.ids, &points, anchor, by, false, &arrays));
        assert!(ed.commit("Scale"));
    };
    // An upright line, the row's left side taken out by half.
    let mut ed = Editor::default();
    ed.doc.begin();
    let (a, b) = (
        ed.doc.add_point(v(0.0, 0.0)),
        ed.doc.add_point(v(0.0, 40.0)),
    );
    let line = ed.doc.add_line(a, b).unwrap();
    ed.commit("Line");
    let id = array(&mut ed, &[line], row(3.0, 50.0));
    ed.selection.insert(line);
    scale(&mut ed, (-1, 0), v(1.5, 1.0));
    assert!((ed.doc.point(a).unwrap().x + 50.0).abs() < 1e-6);
    assert!((spacing(&ed, id) - 75.0).abs() < 1e-6);
    // With an offset, which keeps its distance.
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let x = ed.offset(ids[0], 2.0, v(5.0, 5.0)).unwrap();
    let mut source = ids.clone();
    source.extend(ed.offset_curves(x));
    let id = array(&mut ed, &source, row(3.0, 40.0));
    ed.selection.extend(&source);
    scale(&mut ed, (1, 1), v(2.0, 2.0));
    assert!((spacing(&ed, id) - 80.0).abs() < 1e-6);
    assert!(up_to_date(&ed));
}

/// Stretched by a side handle with the Select tool, a row spreads as it showed: of lines with
/// no size along it, and of holes, which stay round.
#[test]
fn a_row_stretched_by_its_side_spreads() {
    let stretch = |ed: &mut Editor, side: i8, by: f64| {
        let mut tool = ToolKind::Select.create();
        // (Where the tool has the handle: a picking tolerance out from the box.)
        let from = (ed.transform_box().expect("a box")).handle_at_side(side, 0, 0.5);
        let mut to = from;
        tool.handle(Input::DragStart(pointer(from), Modifiers::default()), ed);
        for _ in 0..5 {
            to.x += by / 5.0;
            tool.handle(Input::Drag(pointer(to)), ed);
        }
        let shown = ed.doc.arrays().next().unwrap().0;
        let shown = spacing(ed, shown);
        tool.handle(Input::DragEnd(pointer(to), Modifiers::default()), ed);
        shown
    };
    for side in [1, -1] {
        for holes in [false, true] {
            let mut ed = Editor::default();
            let source = if holes {
                vec![hole(&mut ed, v(0.0, 0.0)).0, hole(&mut ed, v(0.0, 40.0)).0]
            } else {
                ed.doc.begin();
                let (a, b) = (v(0.0, 0.0), v(0.0, 40.0));
                let (a, b) = (ed.doc.add_point(a), ed.doc.add_point(b));
                let line = ed.doc.add_line(a, b).unwrap();
                ed.commit("Line");
                vec![line]
            };
            let id = array(&mut ed, &source, row(3.0, 50.0));
            ed.selection.extend(&source);
            ed.sync();
            let depth = ed.history.undo_depth();
            let shown = stretch(&mut ed, side, 50.0 * f64::from(side));
            assert!(shown > 60.0, "{side} {holes}: {shown}");
            assert_eq!(ed.out.notice, None);
            assert_eq!(ed.history.undo_depth(), depth + 1);
            assert!((spacing(&ed, id) - shown).abs() < 1e-9);
            assert!(up_to_date(&ed));
        }
    }
}

/// With a side of the source on a hidden layer, a copy is still picked by what shows, and
/// left out or detached whole.
#[test]
fn a_copy_partly_hidden_is_picked_by_what_shows() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let layer = ed.add_layer("Hidden");
    ed.doc.begin();
    ed.doc.set_entity_layer(ids[2], layer).unwrap();
    ed.commit("Layer");
    let id = array(&mut ed, &ids, row(5.0, 50.0));
    let mut l = ed.doc.layer(layer).unwrap().clone();
    l.visible = false;
    ed.update_layer(layer, l);
    ed.selection = ed.array_pick_set(id);
    ed.sync();
    assert_eq!(ed.selection.len(), 12);
    assert_eq!(ed.selected_arrays(), [id].into());
    ed.open_array_at(id, 2);
    ed.sync();
    assert_eq!(picked(&ed), [2]);
    one_step(&mut ed, |ed| ed.delete_selection());
    assert_eq!(starts(&ed, id).len(), 3);
    assert_eq!(lines(&ed), 16);
    ed.open_array_at(id, 3);
    ed.sync();
    one_step(&mut ed, |ed| assert!(ed.detach_copies(id, &places(&[3]))));
    assert_eq!((starts(&ed, id).len(), lines(&ed)), (2, 16));
    assert!(up_to_date(&ed));
}

/// A slider that takes a picked copy away and brings it back picks that copy again, not its
/// whole array, whatever else is picked.
#[test]
fn a_slider_picks_no_more_than_was_picked() {
    let mut ed = Editor::default();
    let n = ed.add_variable("N", "5", Kind::Number).unwrap();
    let ids = square(&mut ed);
    let (k, _) = hole(&mut ed, v(0.0, 90.0));
    let mut layout = row(5.0, 50.0);
    if let ArrayLayout::Linear {
        sizing: Sizing::Spacing { count, .. },
        ..
    } = &mut layout
    {
        *count = ed.array_amount("N", Kind::Number).unwrap();
    }
    let id = array(&mut ed, &ids, layout);
    ed.open_array_at(id, 4);
    ed.selection.insert(k);
    let picks = ed.selection.clone();
    for to in [4.0, 3.0, 5.0] {
        assert!(ed.scrub_variable(n, to));
        ed.sync();
    }
    ed.end_scrub();
    assert_eq!(ed.selection, picks);
    assert_eq!((ed.open_array(), picked(&ed)), (Some(id), vec![4]));
}
