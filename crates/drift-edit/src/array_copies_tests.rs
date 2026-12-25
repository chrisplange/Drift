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
        ed.doc.begin();
        assert!(ed.scale_geometry(&ids, &points, v(0.0, 0.0), by, false));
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
