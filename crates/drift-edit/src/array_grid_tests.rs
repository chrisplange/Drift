//! Arrays with a second direction (#874): rows of a row, each place keeping its number as
//! the counts change; set by value, on the canvas and by variables; turned and scaled whole.

use std::collections::BTreeSet;

use drift_core::arrays::place_at;
use drift_core::{Across, Array, ArrayBase, ArrayId, ArrayLayout, DVec2, EntityId, Kind, Sizing};

use crate::arrays::{CanvasSet, RowBy};
use crate::arrays_tests::{
    array, lines, on_canvas, one_step, pointer, row, square, turn_by, up_to_date, v,
};
use crate::editor::Editor;
use crate::tools::{Input, Modifiers, ToolKey, ToolKind};

fn by(count: f64, spacing: f64) -> Sizing {
    Sizing::Spacing {
        count: count.into(),
        spacing: spacing.into(),
    }
}

/// `count` across, 50 apart, by `rows`, 30 apart.
fn grid(count: f64, rows: f64) -> ArrayLayout {
    let mut layout = row(count, 50.0);
    *second(&mut layout) = Some(Across {
        angle: 90.0.into(),
        sizing: by(rows, 30.0),
        clear: false,
    });
    layout
}

fn second(layout: &mut ArrayLayout) -> &mut Option<Across> {
    match layout {
        ArrayLayout::Linear { across, .. } => across,
        ArrayLayout::Circular { .. } => panic!("a ring"),
    }
}

/// Where the copies' first lines start, by place (along, row).
fn cells(ed: &Editor, id: ArrayId) -> Vec<((u32, u32), DVec2)> {
    let a = ed.doc.array(id).expect("the array");
    (a.made.curves.iter())
        .filter(|((_, of), _)| *of == a.source[0])
        .map(|((k, _), c)| match ed.doc.shape(*c) {
            Some(drift_core::Shape::Line { a, .. }) => (drift_core::arrays::place_of(*k), a),
            s => panic!("{s:?}"),
        })
        .collect()
}

/// Every copy at `along * a.0 + row * a.1` from the source's first corner.
fn at(ed: &Editor, id: ArrayId, corner: DVec2, along: DVec2, across: DVec2) {
    for ((k, r), p) in cells(ed, id) {
        let want = corner + along * f64::from(k) + across * f64::from(r);
        assert!(p.distance(want) < 1e-6, "{k}, {r}: {p} not {want}");
    }
    assert!(up_to_date(ed));
}

fn set(ed: &mut Editor, id: ArrayId, f: impl FnOnce(&mut Array)) {
    assert!(ed.edit_array(id, "Array", f).unwrap());
}

fn rows(ed: &Editor, id: ArrayId) -> Across {
    second(&mut ed.doc.array(id).unwrap().layout.clone())
        .clone()
        .expect("a second direction")
}

#[test]
fn a_row_becomes_a_grid_and_its_cells_keep_their_numbers() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.add_fill_at(v(5.0, 5.0)).unwrap();
    let id = array(&mut ed, &ids, row(4.0, 50.0));
    let first: Vec<EntityId> = ed
        .doc
        .array(id)
        .unwrap()
        .made
        .curves
        .values()
        .copied()
        .collect();
    one_step(&mut ed, |ed| set(ed, id, |a| a.layout = grid(4.0, 3.0)));
    assert_eq!((lines(&ed), ed.doc.fills().count()), (48, 12));
    at(&ed, id, v(0.0, 0.0), v(50.0, 0.0), v(0.0, 30.0));
    // The first row is the row it was.
    assert!(first.iter().all(|c| ed.doc.contains(*c)));
    // A cell left out is that cell whatever the counts become.
    one_step(&mut ed, |ed| {
        assert!(ed.leave_out(id, &[place_at(1, 2)].into()).unwrap());
    });
    for (n, m, copies) in [(6.0, 3.0, 16), (2.0, 5.0, 8), (4.0, 2.0, 7), (4.0, 3.0, 10)] {
        one_step(&mut ed, |ed| set(ed, id, |a| a.layout = grid(n, m)));
        let now = cells(&ed, id);
        assert_eq!(now.len(), copies, "{n} by {m}");
        assert!(now.iter().all(|(c, _)| *c != (1, 2)));
        at(&ed, id, v(0.0, 0.0), v(50.0, 0.0), v(0.0, 30.0));
    }
    let a = ed.doc.array(id).unwrap().clone();
    assert_eq!(ed.empty_places(&a), [(place_at(1, 2), v(55.0, 65.0))]);
    // Back to a row: the first row, as it was.
    one_step(&mut ed, |ed| set(ed, id, |a| a.layout = row(4.0, 50.0)));
    assert_eq!(cells(&ed, id).len(), 3);
    assert!(up_to_date(&ed));
}

#[test]
fn a_grid_that_cant_be_is_refused() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, grid(4.0, 3.0));
    let before = ed.doc.clone();
    for (angle, count, rows, why) in [
        (180.0, 4.0, 3.0, "along the first"),
        (0.0, 4.0, 3.0, "along the first"),
        (90.0, 4.0, 0.0, "at least 1"),
        (90.0, 100.0, 21.0, "more than 2000"),
    ] {
        let e = ed.edit_array(id, "Array", |a| {
            a.layout = grid(count, rows);
            second(&mut a.layout).as_mut().unwrap().angle = angle.into();
        });
        assert!(e.unwrap_err().to_string().contains(why), "{angle} {rows}");
    }
    assert!(ed.doc == before);
}

/// Each direction has its own sizing; the gap across is by the source's height, a slanted
/// second direction leans every row.
#[test]
fn rows_are_sized_and_slanted_by_themselves() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, grid(3.0, 3.0));
    set(&mut ed, id, |a| {
        let x = second(&mut a.layout).as_mut().unwrap();
        (x.sizing, x.clear) = (by(3.0, 5.0), true);
    });
    at(&ed, id, v(0.0, 0.0), v(50.0, 0.0), v(0.0, 15.0));
    // Another way of sizing the rows is the same places, and leaves the row alone.
    for how in [RowBy::Length, RowBy::Fill, RowBy::Spacing] {
        let layout = ed
            .array_sized_by(ed.doc.array(id).unwrap(), true, how)
            .unwrap();
        set(&mut ed, id, |a| a.layout = layout);
        at(&ed, id, v(0.0, 0.0), v(50.0, 0.0), v(0.0, 15.0));
        assert_eq!(cells(&ed, id).len(), 8);
    }
    set(&mut ed, id, |a| {
        a.layout = grid(3.0, 3.0);
        second(&mut a.layout).as_mut().unwrap().angle = 60.0.into();
    });
    let lean = DVec2::from_angle(60f64.to_radians()) * 30.0;
    at(&ed, id, v(0.0, 0.0), v(50.0, 0.0), lean);
    // Backwards rows, sized by a length, are the same ones turned round; so is the row, with
    // the second direction where it was.
    set(&mut ed, id, |a| {
        a.layout = grid(3.0, 3.0);
        if let ArrayLayout::Linear { sizing, across, .. } = &mut a.layout {
            *sizing = by(3.0, -50.0);
            across.as_mut().unwrap().sizing = by(3.0, -30.0);
        }
    });
    for across in [true, false] {
        let a = ed.doc.array(id).unwrap();
        let layout = ed.array_sized_by(a, across, RowBy::Length).unwrap();
        set(&mut ed, id, |a| a.layout = layout);
        at(&ed, id, v(0.0, 0.0), v(-50.0, 0.0), v(0.0, -30.0));
    }
}

/// A grid's handles: the row's two and the second direction's two, each leaving the other
/// alone; a slanted way sticks, and Tab goes from the spacing to the length.
#[test]
fn the_second_direction_has_handles() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, grid(4.0, 3.0));
    let c = v(5.0, 5.0);
    let handles = ed.array_handles().unwrap().1;
    let want = [
        (c + v(50.0, 0.0), CanvasSet::Spacing),
        (c + v(150.0, 0.0), CanvasSet::Length),
        (c + v(0.0, 30.0), CanvasSet::AcrossSpacing),
        (c + v(0.0, 60.0), CanvasSet::AcrossLength),
    ];
    assert_eq!(handles, want);
    let drag = |ed: &mut Editor, set: CanvasSet, to: DVec2| {
        let mut tool = on_canvas(ed, id, set, true);
        tool.handle(Input::Drag(pointer(to)), ed);
        tool.handle(Input::DragEnd(pointer(to), Modifiers::default()), ed);
    };
    one_step(&mut ed, |ed| {
        drag(ed, CanvasSet::AcrossSpacing, c + v(0.4, 40.0))
    });
    at(&ed, id, v(0.0, 0.0), v(50.0, 0.0), v(0.0, 40.0));
    one_step(&mut ed, |ed| {
        drag(ed, CanvasSet::AcrossLength, c + v(0.3, 50.0))
    });
    at(&ed, id, v(0.0, 0.0), v(50.0, 0.0), v(0.0, 25.0));
    assert_eq!(rows(&ed, id).angle.value, 90.0);
    // To the side, the rows slant; the first row stays.
    one_step(&mut ed, |ed| {
        drag(ed, CanvasSet::AcrossSpacing, c + v(20.0, 30.0))
    });
    at(&ed, id, v(0.0, 0.0), v(50.0, 0.0), v(20.0, 30.0));
    // The row's handle turns the whole grid, as it is.
    one_step(&mut ed, |ed| drag(ed, CanvasSet::Spacing, c + v(0.0, 60.0)));
    at(&ed, id, v(0.0, 0.0), v(0.0, 60.0), v(-30.0, 20.0));
    // Typed, by the tool.
    let mut tool = on_canvas(&mut ed, id, CanvasSet::AcrossSpacing, false);
    let p = pointer(c + v(-90.0, 60.0));
    tool.handle(Input::Hover(p), &mut ed);
    assert!(tool.key(ToolKey::Next, Some(&p), &mut ed));
    assert_eq!(tool.fields(), ["Length"]);
    tool.set_typed([Some(100.0), None]);
    tool.commit_typed(&p, &mut ed);
    let step = ed.array_steps(ed.doc.array(id).unwrap()).unwrap().across;
    assert!((step.length() - 50.0).abs() < 1e-6);
}

/// Turned whole, both directions turn; scaled, each as far as it lies along the scale.
#[test]
fn a_grid_turns_and_scales_whole() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let id = array(&mut ed, &ids, grid(3.0, 3.0));
    ed.selection.extend(&ids);
    one_step(&mut ed, |ed| turn_by(ed, v(0.0, 0.0), 90.0));
    at(&ed, id, v(0.0, 0.0), v(0.0, 50.0), v(-30.0, 0.0));
    assert_eq!(rows(&ed, id).angle.value, 90.0);
    ed.undo();
    let points: BTreeSet<EntityId> = (ed.doc.defining_points(ids.iter().copied()))
        .into_iter()
        .collect();
    let scale = |ed: &mut Editor, by: DVec2| {
        ed.selection = ed.array_pick_set(id);
        ed.selection.extend(&ids);
        let arrays = ed.arrays_moving(&ids, &[]);
        ed.doc.begin();
        assert!(ed.scale_geometry(&ids, &points, v(0.0, 0.0), by, false, &arrays));
        assert!(ed.commit("Scale"));
    };
    one_step(&mut ed, |ed| scale(ed, v(2.0, 2.0)));
    at(&ed, id, v(0.0, 0.0), v(100.0, 0.0), v(0.0, 60.0));
    one_step(&mut ed, |ed| scale(ed, v(1.0, 0.5)));
    at(&ed, id, v(0.0, 0.0), v(100.0, 0.0), v(0.0, 30.0));
    // Slanted rows, stretched one way.
    set(&mut ed, id, |a| {
        a.layout = grid(3.0, 3.0);
        second(&mut a.layout).as_mut().unwrap().angle = 45.0.into();
    });
    let lean = v(30.0, 30.0) / 2f64.sqrt();
    one_step(&mut ed, |ed| scale(ed, v(3.0, 1.0)));
    at(&ed, id, v(0.0, 0.0), v(150.0, 0.0), lean * v(3.0, 1.0));
}

/// Variables drive either direction; saved and opened, the grid is as it was and follows.
#[test]
fn variables_drive_a_grid_and_files_keep_it() {
    let mut ed = Editor::default();
    let n = ed.add_variable("Rows", "3", Kind::Number).unwrap();
    ed.add_variable("Lean", "90", Kind::Angle).unwrap();
    let ids = square(&mut ed);
    let mut layout = grid(3.0, 3.0);
    let x = second(&mut layout).as_mut().unwrap();
    x.angle = ed.array_amount("Lean", Kind::Angle).unwrap();
    x.clear = true;
    if let Sizing::Spacing { count, .. } = &mut x.sizing {
        *count = ed.array_amount("Rows", Kind::Number).unwrap();
    }
    let id = array(&mut ed, &ids, layout);
    assert!(ed.leave_out(id, &[place_at(2, 1)].into()).unwrap());
    one_step(&mut ed, |ed| ed.set_variable(n, "5").unwrap());
    assert_eq!(cells(&ed, id).len(), 13);
    at(&ed, id, v(0.0, 0.0), v(50.0, 0.0), v(0.0, 40.0));
    let text = drift_io::save(&ed.doc, &Default::default());
    let (doc, _) = drift_io::load(&text).unwrap();
    assert!(doc.array(id) == ed.doc.array(id));
    let mut opened = Editor::new(doc);
    assert_eq!(drift_io::save(&opened.doc, &Default::default()), text);
    opened.set_variable(n, "2").unwrap();
    assert_eq!(cells(&opened, id).len(), 4);
    assert!(up_to_date(&opened));
}

/// Of walls and the like a grid is plain copies, every cell of it.
#[test]
fn plain_copies_fill_the_grid() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let draft = ed.array_draft(&ids, &[], grid(4.0, 3.0), ArrayBase::default());
    let steps = ed.array_steps(&draft).unwrap();
    assert_eq!(steps.total(), 12);
    let preview = ed.array_preview(&ids, &[], &Default::default(), &steps, &[1].into());
    assert_eq!(preview.len(), 40);
    one_step(&mut ed, |ed| {
        ed.array_plain(&ids, &[], &Default::default(), &steps)
            .unwrap();
    });
    assert_eq!(lines(&ed), 48);
    let far = ed.doc.iter().filter_map(|(id, _)| ed.doc.point(id).ok());
    let far = far.fold(DVec2::ZERO, DVec2::max);
    assert_eq!(far, v(160.0, 70.0));
}

/// Single cells of a grid are picked, left out and detached as a row's copies are, among
/// changes of its counts, exactly undone.
#[test]
fn cells_come_and_go_among_other_edits() {
    let mut seed = 23u64;
    let mut rnd = move |n: u32| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as u32 % n
    };
    for _ in 0..40 {
        let mut ed = Editor::default();
        let ids = square(&mut ed);
        ed.add_fill_at(v(5.0, 5.0)).unwrap();
        let id = array(&mut ed, &ids, grid(4.0, 3.0));
        let mut states = vec![ed.doc.clone()];
        for _ in 0..10 {
            if ed.doc.array(id).is_none() {
                break;
            }
            let cell: BTreeSet<u32> = [place_at(rnd(4), 1 + rnd(3))].into();
            let depth = ed.history.undo_depth();
            match rnd(6) {
                0 => drop(ed.leave_out(id, &cell).unwrap()),
                1 => drop(ed.put_copies_back(id, &cell).unwrap()),
                2 => drop(ed.detach_copies(id, &cell)),
                3 => {
                    let (n, m) = (f64::from(1 + rnd(5)), f64::from(1 + rnd(4)));
                    let mut to = grid(n, m);
                    if rnd(4) == 0 {
                        *second(&mut to) = None;
                    } else if rnd(3) == 0 {
                        second(&mut to).as_mut().unwrap().angle = 70.0.into();
                    }
                    ed.edit_array(id, "Array", |a| a.layout = to).unwrap();
                }
                4 => {
                    ed.selection = ids.iter().copied().collect();
                    ed.nudge(v(f64::from(rnd(5)), 2.0));
                }
                _ => {
                    let mut tool = ToolKind::Select.create();
                    let some = cells(&ed, id);
                    if let Some((_, p)) = some.get(rnd(12) as usize) {
                        let p = pointer(*p + v(3.0, 0.0));
                        tool.handle(Input::Click(p, Modifiers::default()), &mut ed);
                        tool.handle(Input::DoubleClick(p), &mut ed);
                        assert_eq!(ed.picked_copies().map(|(_, k)| k.len()), Some(1));
                        ed.delete_selection();
                    }
                }
            }
            if ed.history.undo_depth() > depth {
                assert_eq!(ed.history.undo_depth(), depth + 1);
                states.push(ed.doc.clone());
            }
            assert!(ed.doc == *states.last().unwrap(), "changed in no step");
            assert!(!ed.doc.has_arrays() || up_to_date(&ed));
        }
        while let Some(was) = states.pop() {
            assert!(ed.doc == was, "undone exactly");
            ed.undo();
        }
    }
}

/// Dragged by its handle, the second direction's angle reads as one would say it, whatever
/// the row's own direction.
#[test]
fn a_dragged_angle_is_said_plainly() {
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    let c = v(5.0, 5.0);
    for (direction, to) in [
        (170.0, 100.0),
        (-170.0, -100.0),
        (200.0, 60.0),
        (0.0, 180.0 - 35.0),
    ] {
        let mut layout = grid(3.0, 3.0);
        if let ArrayLayout::Linear { direction: d, .. } = &mut layout {
            *d = direction.into();
        }
        let id = array(&mut ed, &ids, layout);
        let way = DVec2::from_angle(f64::to_radians(direction + to));
        let mut tool = on_canvas(&mut ed, id, CanvasSet::AcrossSpacing, true);
        let p = pointer(c + way * 40.0);
        tool.handle(Input::Drag(p), &mut ed);
        tool.handle(Input::DragEnd(p, Modifiers::default()), &mut ed);
        let angle = rows(&ed, id).angle.value;
        assert!((angle - to).abs() < 1e-6, "{direction} {to}: {angle}");
        ed.undo();
        ed.undo();
    }
}

/// Spaced by a clear gap, a slanted row or grid stretched one way goes where the stretch takes
/// it: its steps, not its gaps, are what stretch. (The review of #927.)
#[test]
fn slanted_clear_gaps_stretch_true() {
    for fill in [false, true] {
        let mut ed = Editor::default();
        let ids = square(&mut ed);
        let gap = |sized: f64| {
            if fill {
                Sizing::Fill {
                    most: sized.into(),
                    length: 60.0.into(),
                }
            } else {
                Sizing::Spacing {
                    count: 3.0.into(),
                    spacing: sized.into(),
                }
            }
        };
        let layout = ArrayLayout::Linear {
            direction: 60.0.into(),
            sizing: gap(5.0),
            clear: true,
            across: Some(drift_core::Across {
                angle: 75.0.into(),
                sizing: gap(8.0),
                clear: true,
            }),
        };
        let id = array(&mut ed, &ids, layout);
        let steps = |ed: &Editor| {
            let s = ed.array_steps(ed.doc.array(id).unwrap()).unwrap();
            let drift_core::Step::Move(along) = s.step else {
                panic!()
            };
            (s.count, s.rows, along, s.across)
        };
        let was = steps(&ed);
        for by in [v(2.0, 1.0), v(1.0, 0.25), v(2.0, 2.0)] {
            let before = steps(&ed);
            one_step(&mut ed, |ed| {
                ed.selection = ed.array_pick_set(id);
                ed.selection.extend(&ids);
                let points = ed.doc.defining_points(ids.iter().copied());
                let points: BTreeSet<EntityId> = points.into_iter().collect();
                let arrays = ed.arrays_moving(&ids, &[]);
                ed.doc.begin();
                assert!(ed.scale_geometry(&ids, &points, v(0.0, 0.0), by, false, &arrays));
                assert!(ed.commit("Scale"));
            });
            let now = steps(&ed);
            assert_eq!((now.0, now.1), (was.0, was.1), "as many: {fill} {by}");
            let want = [before.2 * by, before.3 * by];
            assert!(
                crate::arrays_tests::near(&[now.2, now.3], &want),
                "{by}: {now:?} not {want:?}"
            );
            assert!(up_to_date(&ed));
        }
    }
}

/// Scaled alike both ways, a row by a clear gap spreads by the scale too when its source
/// doesn't: an offset in it keeps its distance.
#[test]
fn clear_gaps_spread_evenly_whatever_the_source_does() {
    let clear = |spacing: f64| ArrayLayout::Linear {
        direction: 30.0.into(),
        sizing: Sizing::Spacing {
            count: 3.0.into(),
            spacing: spacing.into(),
        },
        clear: true,
        across: None,
    };
    let step = |ed: &Editor, id: ArrayId| {
        let s = ed.array_steps(ed.doc.array(id).unwrap()).unwrap();
        let drift_core::Step::Move(d) = s.step else {
            panic!()
        };
        d
    };
    let mut ed = Editor::default();
    let ids = square(&mut ed);
    ed.doc.begin();
    let offset = drift_core::Offset::new(ids.clone(), drift_core::offsets::Side::Right, 2.0);
    let x = ed.doc.add_offset(offset).unwrap();
    assert!(ed.commit("Offset"));
    let mut source = ids.clone();
    source.extend(ed.doc.offset(x).unwrap().made.curves.values());
    let id = array(&mut ed, &source, clear(5.0));
    let was = step(&ed, id);
    ed.selection = ed.array_pick_set(id);
    ed.selection.extend(&source);
    let points = ed.doc.defining_points(ids.iter().copied());
    let points: BTreeSet<EntityId> = points.into_iter().collect();
    let arrays = ed.arrays_moving(&ids, &[]);
    assert_eq!(arrays.len(), 1);
    ed.doc.begin();
    assert!(ed.scale_geometry(&ids, &points, v(0.0, 0.0), v(2.0, 2.0), false, &arrays));
    assert!(ed.commit("Scale"));
    let now = step(&ed, id);
    assert!(now.distance(was * 2.0) < 1e-6, "{now} {was}");
}
