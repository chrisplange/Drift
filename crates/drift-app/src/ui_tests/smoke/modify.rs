//! Modify tools: Fillet on several corners at once (#293).

use super::*;

fn radii(h: &Harness<'_, DriftApp>) -> Vec<f64> {
    let doc = &h.state().drawing.editor.doc;
    doc.iter()
        .filter_map(|(id, _)| match doc.shape(id) {
            Some(drift_core::Shape::Arc { radius, .. }) => Some((radius * 1e9).round() / 1e9),
            _ => None,
        })
        .collect()
}

/// #293: a picked rectangle, F, 3, Enter rounds all four corners in one undo step (a
/// right-click before it rounds none); then
/// Shift+click two corners, click a third, 2, Enter rounds those three.
#[test]
fn smoke_fillet_several_corners_in_one_undo() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(50.0, 40.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    h.state_mut().drawing.editor.selection = sides.iter().copied().collect();
    h.run();
    h.key_press(Key::F);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Fillet);
    // A right-click (the canvas menu) leaves the four corners picked and rounds none.
    let inside = screen(&h, DVec2::new(20.0, 15.0));
    right_click(&mut h, inside);
    assert!(radii(&h).is_empty(), "a right-click doesn't apply the set");
    assert!(
        h.state().tool.hint().starts_with("4 corners"),
        "{}",
        h.state().tool.hint()
    );
    type_text(&mut h, "3");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(radii(&h), [3.0; 4], "{}", status(&h));
    undo(&mut h);
    assert!(radii(&h).is_empty(), "one undo for all four");

    // Shift+click two corners, click a third: three sized together.
    h.state_mut().drawing.editor.selection.clear();
    h.run();
    for c in [DVec2::new(0.0, 0.0), DVec2::new(40.0, 0.0)] {
        let at = screen(&h, c);
        click_with(&mut h, at, EguiModifiers::SHIFT);
    }
    assert!(
        h.state().tool.hint().starts_with("2 corners"),
        "{}",
        h.state().tool.hint()
    );
    click_world(&mut h, DVec2::new(40.0, 30.0));
    assert!(
        h.state().tool.hint().contains("3 fillets"),
        "{}",
        h.state().tool.hint()
    );
    save_png("drift_ui_fillet_three_corners.png", &mut h);
    type_text(&mut h, "2");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(radii(&h), [2.0; 3], "{}", status(&h));
}

/// #327: lines picked with a text show the mixed Inspector, and it has the Array section
/// (it had none); Apply copies the text at each step with the lines, and one
/// undo takes it all back.
#[test]
fn smoke_array_takes_a_picked_text_along() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(80.0, 40.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    let text = {
        let ed = &mut h.state_mut().drawing.editor;
        let text = ed.add_text(drift_core::SketchText::new(
            "Label",
            DVec2::new(2.0, 15.0),
            2.0,
        ));
        ed.selection = sides.iter().copied().collect();
        ed.selected_texts = [text].into();
        text
    };
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    assert!(
        h.query_by_label("Array").is_some(),
        "the mixed Inspector has the Array section"
    );
    // Modify → Linear array opens it.
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::Array(false));
    h.run();
    h.run();
    h.get_by_label("Apply").click();
    h.run();
    let at = |h: &Harness<'_, DriftApp>| {
        let mut xs: Vec<f64> = h
            .state()
            .drawing
            .editor
            .doc
            .texts()
            .map(|(_, t)| (t.at.x * 1e6).round() / 1e6)
            .collect();
        xs.sort_by(f64::total_cmp);
        xs
    };
    assert_eq!(at(&h), [2.0, 22.0, 42.0], "20 apart, the default spacing");
    assert_eq!(lines(&h), 12);
    undo(&mut h);
    assert_eq!(at(&h), [2.0]);
    assert!(h.state().drawing.editor.doc.text(text).is_some());
}

/// #264 (lead 2): picked lines, Shift+D, then Esc during the move leaves the drawing as it
/// was: the unmoved copy is removed, not left stacked on the originals, and the originals
/// are picked again.
#[test]
fn smoke_shift_d_then_esc_leaves_entity_count_unchanged() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(50.0, 40.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    let picked: std::collections::BTreeSet<_> = sides.iter().copied().collect();
    h.state_mut().drawing.editor.selection = picked.clone();
    h.run();
    let count = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.doc.iter().count();
    let before = count(&h);
    h.hover_at(screen(&h, DVec2::new(20.0, 0.0)));
    h.run();
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::D);
    h.run();
    assert!(count(&h) > before, "duplicated, and being moved");
    assert!(h.state().tool.is_busy());
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(count(&h), before, "Esc removed the unmoved copy");
    assert!(!h.state().tool.is_busy());
    assert_eq!(h.state().drawing.editor.selection, picked);
    assert!(status(&h).contains("Copy removed"), "{}", status(&h));
}

/// #264 follow-up: Shift+D with the pointer off the canvas (on a panel, or gone from the
/// window) still leaves no copy stacked on the originals. The move starts from where the
/// pointer last was on the canvas, so Esc removes the copy; with no pointer ever on the
/// canvas, nothing is copied and the status says why.
#[test]
fn smoke_shift_d_with_the_pointer_off_the_canvas_leaves_no_stacked_copy() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(50.0, 40.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    let picked: std::collections::BTreeSet<_> = sides.iter().copied().collect();
    h.state_mut().drawing.editor.selection = picked.clone();
    h.run();
    let count = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.doc.iter().count();
    let before = count(&h);
    h.hover_at(screen(&h, DVec2::new(20.0, 0.0)));
    h.run();
    h.event(egui::Event::PointerGone);
    h.run();
    assert!(
        h.state().drawing.view.pointer.is_none(),
        "pointer off the canvas"
    );
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::D);
    h.run();
    // (The rectangle is the whole drawing, so the copy doubles the count.)
    assert_eq!(count(&h), 2 * before, "duplicated");
    assert!(
        h.state().tool.is_busy(),
        "the copy is being moved, from the last pointer"
    );
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(count(&h), before, "no copy left stacked on the originals");
    assert!(!h.state().tool.is_busy());
    assert_eq!(h.state().drawing.editor.selection, picked);
    // No pointer on the canvas at all yet: nothing is copied, and it says why.
    h.state_mut().drawing.view.last_pointer = None;
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::D);
    h.run();
    assert_eq!(count(&h), before, "nothing copied without a pointer");
    assert!(!h.state().tool.is_busy());
    assert!(status(&h).contains("point at the canvas"), "{}", status(&h));
    assert!(!status_is_error(&h), "a plain hint, as for Move");
}

/// The array preview's copies on the canvas now, if any.
fn array_preview(h: &Harness<'_, DriftApp>) -> Option<Vec<drift_core::SketchItem>> {
    h.state()
        .arrays
        .preview_items(h.ctx.cumulative_frame_nr())
        .map(|items| items.to_vec())
}

/// The left edge of the preview's copies (mm), to see where they went.
fn preview_left(items: &[drift_core::SketchItem]) -> f64 {
    let b: drift_core::Bounds = items.iter().map(|i| i.shape.bounds()).collect();
    (b.min.x * 1e6).round() / 1e6
}

/// #455: Modify → Linear array previews the copies on the canvas with nothing committed;
/// count and spacing (an expression, or a length with units) redraw it; Esc leaves the
/// drawing exactly as it was; Apply makes it as one undo step, and undo takes it back.
#[test]
fn smoke_array_previews_until_applied() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(120.0, 40.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.add_variable("W", "60", drift_core::Kind::Length)
            .unwrap();
        ed.selection = sides.iter().copied().collect();
    }
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    let before = positions(&h);
    let entities = ids(&h).len();
    let steps = h.state().drawing.editor.history.undo_depth();
    let unchanged = |h: &Harness<'_, DriftApp>| {
        assert_eq!(positions(h), before, "every point where it was");
        assert_eq!(ids(h).len(), entities, "nothing added");
        assert_eq!(h.state().drawing.editor.history.undo_depth(), steps);
    };
    assert!(
        array_preview(&h).is_none(),
        "no preview before the array is opened"
    );

    // Modify → Linear array: 3 (two copies of 4 sides) at the default 20 mm.
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::Array(false));
    h.run();
    h.run();
    let items = array_preview(&h).expect("the preview shows");
    assert_eq!(items.len(), 8);
    assert!(
        items
            .iter()
            .all(|i| i.emphasis == drift_core::Emphasis::Preview)
    );
    assert_eq!(preview_left(&items), 20.0);
    unchanged(&h);

    // A count of 5: four copies.
    h.state_mut().arrays.fields.linear_count = "5".into();
    h.run();
    assert_eq!(array_preview(&h).unwrap().len(), 16);
    unchanged(&h);

    // Typed into Every: W/3 is 20 mm, 3 m is 3000 mm (the preview follows each).
    for (text, left) in [("W/3", 20.0), ("3 m", 3000.0), ("W/2", 30.0)] {
        h.get_by_label("Every").click();
        h.run();
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
        type_text(&mut h, text);
        assert_eq!(h.state().arrays.fields.spacing, text);
        assert_eq!(preview_left(&array_preview(&h).unwrap()), left, "{text}");
        unchanged(&h);
    }
    // A spacing that doesn't work out keeps the last good preview.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(&mut h, "W/");
    assert_eq!(preview_left(&array_preview(&h).unwrap()), 30.0);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(&mut h, "W/2");

    // Esc (in the field) ends the preview; the drawing is exactly as it was.
    h.key_press(Key::Escape);
    h.run();
    assert!(array_preview(&h).is_none(), "Esc ends the preview");
    unchanged(&h);

    // Open it again; Esc on the canvas ends it too.
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::Array(false));
    h.run();
    h.run();
    assert!(array_preview(&h).is_some());
    h.key_press(Key::Escape);
    h.run();
    assert!(
        array_preview(&h).is_none(),
        "Esc on the canvas ends the preview"
    );
    unchanged(&h);
    assert!(
        !h.state().drawing.editor.selection.is_empty(),
        "that Esc kept the picks"
    );

    // Apply: five rectangles 30 mm apart, as one undo step.
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::Array(false));
    h.run();
    h.run();
    h.get_by_label("Apply").click();
    h.run();
    assert_eq!(lines(&h), 20, "{}", status(&h));
    assert!(array_preview(&h).is_none(), "applying ends the preview");
    assert_eq!(h.state().drawing.editor.history.undo_depth(), steps + 1);
    let xs: std::collections::BTreeSet<i64> = positions(&h)
        .iter()
        .map(|(_, p)| p.x.round() as i64)
        .collect();
    assert_eq!(
        xs.into_iter().collect::<Vec<_>>(),
        [0, 10, 30, 40, 60, 70, 90, 100, 120, 130]
    );
    undo(&mut h);
    unchanged(&h);
}

/// #455: the circular array previews round its centre, and the Linear / Circular switch
/// changes what's previewed.
#[test]
fn smoke_circular_array_previews_round_its_centre() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-40.0, -40.0), DVec2::new(40.0, 40.0));
    let (sides, _) = rectangle(
        &mut h,
        DVec2::new(10.0, -2.0),
        DVec2::new(20.0, 2.0),
        Fill::No,
    );
    h.state_mut().drawing.editor.selection = sides.iter().copied().collect();
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::Array(true));
    h.run();
    h.run();
    // Six round the origin: five copies; the one half way round sits at x -20..-10.
    let items = array_preview(&h).expect("the preview shows");
    assert_eq!(items.len(), 20);
    assert_eq!(preview_left(&items), -20.0);
    // Four over 90°: the copies turn 30° each, none past the y axis.
    h.state_mut().arrays.fields.circular_count = "4".into();
    h.get_by_label("Angle").click();
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(&mut h, "90°");
    let items = array_preview(&h).unwrap();
    assert_eq!(items.len(), 12);
    assert!(preview_left(&items) > -2.5, "{}", preview_left(&items));
    // The switch to Linear previews the row instead.
    h.get_by_label("Linear").click();
    h.run();
    assert_eq!(preview_left(&array_preview(&h).unwrap()), 30.0);
    assert_eq!(lines(&h), 4, "nothing made yet");
}

/// #874: an array applied stays one: its copies picked, the Inspector changes its count and
/// spacing (an expression too), each one undo step; Set on canvas takes the spacing from the
/// base point to the pointer; a drag of the last copy's handle, the length; Detach ends it.
#[test]
fn smoke_an_array_is_changed_after_it_is_made() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-20.0, -40.0), DVec2::new(160.0, 60.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.add_variable("N", "5", drift_core::Kind::Number).unwrap();
        ed.selection = sides.iter().copied().collect();
    }
    h.state_mut().show_panel(Panel::Inspector);
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::Array(false));
    h.run();
    h.run();
    h.get_by_label("Apply").click();
    h.run();
    h.run();
    assert_eq!(lines(&h), 12, "{}", status(&h));
    let retype = |h: &mut Harness<'_, DriftApp>, field: &str, text: &str| {
        let steps = h.state().drawing.editor.history.undo_depth();
        h.get_by_label(field).click();
        h.run();
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
        type_text(h, text);
        h.key_press(Key::Enter);
        h.run();
        h.run();
        assert_eq!(
            h.state().drawing.editor.history.undo_depth(),
            steps + 1,
            "{field} {text}: one step: {}",
            status(h)
        );
    };
    retype(&mut h, "Count", "N");
    assert_eq!(lines(&h), 20);
    // A spacing shown rounded stays exact when something else changes.
    retype(&mut h, "Every", "100/3");
    retype(&mut h, "Count", "5");
    let step = {
        let ed = &h.state().drawing.editor;
        ed.array_steps(ed.doc.arrays().next().unwrap().1)
            .unwrap()
            .step
    };
    assert_eq!(step, drift_core::Step::Move(DVec2::new(100.0 / 3.0, 0.0)));
    retype(&mut h, "Every", "30");
    let right = |h: &Harness<'_, DriftApp>| {
        let xs = positions(h).into_iter().map(|(_, p)| p.x);
        xs.fold(f64::MIN, f64::max)
    };
    // (The rectangle's corners are where the pointer drew them, to a hair.)
    let near = |x: f64, to: f64| assert!((x - to).abs() < 1e-3, "{x} not {to}");
    near(right(&h), 130.0);
    save_png("drift_ui_array_picked.png", &mut h);

    // On the canvas, 25 along from the base (the middle): nothing until the click.
    h.get_by_label("Set on canvas").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Array);
    h.hover_at(screen(&h, DVec2::new(30.0, 5.0)));
    h.run();
    save_png("drift_ui_array_on_canvas.png", &mut h);
    near(right(&h), 130.0);
    click_world(&mut h, DVec2::new(30.0, 5.0));
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    assert!((right(&h) - 110.0).abs() < 0.5, "{}", right(&h));

    // The last copy's handle dragged from 105 to 145: 35 apart.
    let handles = h.state().drawing.editor.array_handles().expect("handles").1;
    let last = handles[1].0;
    let (a, b) = (screen(&h, last), screen(&h, last + DVec2::new(40.0, 0.0)));
    drag_steps(&mut h, a, b, 6, None);
    h.run();
    assert!((right(&h) - 150.0).abs() < 0.7, "{}", right(&h));

    h.get_by_label("Detach").click();
    h.run();
    assert!(!h.state().drawing.editor.doc.has_arrays());
    assert_eq!(lines(&h), 20);
}

/// #874: a new array set out on the canvas is made by the click, spacing typed.
#[test]
fn smoke_a_new_array_is_set_out_on_the_canvas() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-20.0, -40.0), DVec2::new(160.0, 60.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    h.state_mut().drawing.editor.selection = sides.iter().copied().collect();
    h.state_mut().show_panel(Panel::Inspector);
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::Array(false));
    h.run();
    h.run();
    h.get_by_label("Set on canvas").click();
    h.run();
    h.hover_at(screen(&h, DVec2::new(5.0, 50.0)));
    h.run();
    assert_eq!(lines(&h), 4, "nothing made yet");
    type_text(&mut h, "15");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(lines(&h), 12, "{}", status(&h));
    let ys = positions(&h).into_iter().map(|(_, p)| p.y);
    let top = ys.fold(f64::MIN, f64::max);
    let made = h.state().drawing.editor.doc.arrays().next().unwrap().1;
    assert!((top - 40.0).abs() < 1e-3, "{top}: {:?}", made.layout);
    assert_eq!(h.state().drawing.editor.doc.arrays().count(), 1);
}

/// #874: a row changed to a ring goes round its own middle, and back is the row it was; one that runs backwards
/// keeps its way when it is sized by its length.
#[test]
fn smoke_an_arrays_kind_changes_in_place() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-100.0, -60.0), DVec2::new(160.0, 100.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    let id = {
        let ed = &mut h.state_mut().drawing.editor;
        let layout = drift_core::ArrayLayout::Linear {
            direction: 0.0.into(),
            sizing: drift_core::Sizing::Spacing {
                count: 3.0.into(),
                spacing: (-20.0).into(),
            },
            clear: false,
            across: None,
        };
        let draft = ed.array_draft(&sides, &[], layout, Default::default());
        ed.make_array(draft).unwrap()
    };
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    let steps = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        ed.array_steps(ed.doc.array(id).unwrap()).unwrap()
    };
    h.get_by_label("Length").click();
    h.run();
    h.run();
    let drift_core::Step::Move(d) = steps(&h).step else {
        panic!("a row")
    };
    assert!(d.distance(DVec2::new(-20.0, 0.0)) < 1e-6, "{d}");
    h.get_by_label("Circular").click();
    h.run();
    h.run();
    let ring = steps(&h);
    assert_eq!(ring.count, 3);
    let drift_core::Step::Turn { center, .. } = ring.step else {
        panic!("a ring")
    };
    assert!(center.distance(DVec2::new(-15.0, 5.0)) < 1e-3, "{center}");
    h.get_by_label("Linear").click();
    h.run();
    h.run();
    assert_eq!(steps(&h).step, drift_core::Step::Move(d), "the same row");
}

/// An array clicked to another kind and back is as it was, the ring's count and center its own;
/// one never a row starts as a level one, not along the ring's chord.
#[test]
fn smoke_an_arrays_kinds_each_keep_their_settings() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-100.0, -60.0), DVec2::new(160.0, 100.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    let make = |h: &mut Harness<'_, DriftApp>, layout| {
        let ed = &mut h.state_mut().drawing.editor;
        let draft = ed.array_draft(&sides, &[], layout, Default::default());
        ed.make_array(draft).unwrap()
    };
    let row = drift_core::ArrayLayout::Linear {
        direction: 0.0.into(),
        sizing: drift_core::Sizing::Spacing {
            count: 3.0.into(),
            spacing: 20.0.into(),
        },
        clear: false,
        across: None,
    };
    let id = make(&mut h, row.clone());
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    let layout = |h: &Harness<'_, DriftApp>, id| {
        let ed = &h.state().drawing.editor;
        ed.doc.array(id).unwrap().layout.clone()
    };
    let click = |h: &mut Harness<'_, DriftApp>, label: &str| {
        h.get_by_label(label).click();
        h.run();
        h.run();
    };
    let count = |h: &mut Harness<'_, DriftApp>, text: &str| {
        h.get_by_label("Count").click();
        h.run();
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
        type_text(h, text);
    };
    click(&mut h, "Circular");
    count(&mut h, "6");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let ring = layout(&h, id);
    assert_eq!(lines(&h), 24, "{}", status(&h));
    let depth = h.state().drawing.editor.history.undo_depth();
    click(&mut h, "Linear");
    assert_eq!(layout(&h, id), row, "{}", status(&h));
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    click(&mut h, "Circular");
    assert_eq!(layout(&h, id), ring);
    // A count typed just before the click is the ring's.
    count(&mut h, "8");
    click(&mut h, "Linear");
    assert_eq!(layout(&h, id), row);
    click(&mut h, "Circular");
    assert_eq!(lines(&h), 32);
    h.state_mut().drawing.editor.detach_arrays(&[id]);

    let round = drift_core::ArrayLayout::Circular {
        center: [40.0.into(), 5.0.into()],
        count: 4.0.into(),
        angle: 360.0.into(),
    };
    let id = make(&mut h, round);
    h.run();
    h.run();
    click(&mut h, "Linear");
    let ed = &h.state().drawing.editor;
    let steps = ed.array_steps(ed.doc.array(id).unwrap()).unwrap();
    let drift_core::Step::Move(d) = steps.step else {
        panic!("a row")
    };
    assert_eq!((steps.count, d.y), (4, 0.0));
    assert!((d.x - 35.0 * 2f64.sqrt()).abs() < 1e-2, "{d}");
    h.state_mut().drawing.editor.detach_arrays(&[id]);

    // Turned on the spot, its copies are on top of each other: the row has them apart.
    let round = drift_core::ArrayLayout::Circular {
        center: [5.0.into(), 5.0.into()],
        count: 4.0.into(),
        angle: 90.0.into(),
    };
    let id = make(&mut h, round);
    h.run();
    h.run();
    click(&mut h, "Linear");
    let ed = &h.state().drawing.editor;
    let steps = ed.array_steps(ed.doc.array(id).unwrap()).unwrap();
    assert!(
        matches!(steps.step, drift_core::Step::Move(d) if d.x > 14.0 && d.y == 0.0),
        "{steps:?} {}",
        status(&h)
    );
}

/// The Array section's fields for each kind are its own: a ring set out on the canvas, or a
/// path's sizing, leaves the row's.
#[test]
fn smoke_a_new_arrays_kinds_each_keep_their_fields() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-60.0, -60.0), DVec2::new(160.0, 80.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    h.state_mut().drawing.editor.selection = sides.iter().copied().collect();
    h.state_mut().show_panel(Panel::Inspector);
    let ctx = h.ctx.clone();
    let open = |h: &mut Harness<'_, DriftApp>, circular| {
        h.state_mut()
            .run_command(&ctx, crate::commands::Command::Array(circular));
        h.run();
        h.run();
    };
    let click = |h: &mut Harness<'_, DriftApp>, label: &str| {
        h.get_by_label(label).click();
        h.run();
        h.run();
    };
    open(&mut h, false);
    h.state_mut().arrays.fields.spacing = "35".into();
    h.state_mut().arrays.fields.linear_count = "4".into();
    h.run();
    let row = h.state().arrays.fields.clone();
    // The path takes the row's to start with, and from then on its own.
    click(&mut h, "Path");
    assert_eq!(h.state().arrays.fields.path_spacing, "35");
    click(&mut h, "Evenly");
    h.state_mut().arrays.fields.path_count = "9".into();
    click(&mut h, "Linear");
    let now = h.state().arrays.fields.clone();
    assert_eq!(
        (now.size_by, &now.linear_count),
        (row.size_by, &row.linear_count)
    );
    assert_eq!(preview_left(&array_preview(&h).unwrap()), 35.0);
    click(&mut h, "Path");
    let now = &h.state().arrays.fields;
    assert_eq!(now.path_count, "9");
    assert_ne!(now.path_size_by, now.size_by);

    // A ring, its center clicked on the canvas.
    click(&mut h, "Circular");
    click(&mut h, "Set on canvas");
    click_world(&mut h, DVec2::new(50.0, 5.0));
    h.run();
    assert_eq!(lines(&h), 24, "{}", status(&h));
    h.state_mut().drawing.editor.selection = sides.iter().copied().collect();
    open(&mut h, false);
    let now = &h.state().arrays.fields;
    assert_eq!(
        (&now.spacing, &now.direction),
        (&row.spacing, &row.direction)
    );
    assert_eq!(preview_left(&array_preview(&h).unwrap()), 35.0);
}

/// #874: with two arrays of one source, each one's fields take typing; and in feet and inches
/// a value shown rounded stays exact when another changes.
#[test]
fn smoke_two_arrays_of_one_source_are_typed_into_apart() {
    // (Tall enough to show both arrays' settings.)
    let Some(mut h) = harness_tabs_only(1280.0, 1600.0) else {
        return;
    };
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    let center = DVec2::new(1000.4, 1000.0);
    let ids = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.set_units(drift_core::Units::architectural());
        let row = drift_core::ArrayLayout::Linear {
            direction: 0.0.into(),
            sizing: drift_core::Sizing::Spacing {
                count: 3.0.into(),
                spacing: 20.0.into(),
            },
            clear: false,
            across: None,
        };
        let ring = drift_core::ArrayLayout::Circular {
            center: [center.x.into(), center.y.into()],
            count: 4.0.into(),
            angle: 360.0.into(),
        };
        let ids = [row, ring].map(|layout| {
            let draft = ed.array_draft(&sides, &[], layout, Default::default());
            ed.make_array(draft).unwrap()
        });
        ed.selection = sides.iter().copied().collect();
        ids
    };
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    let steps = |h: &Harness<'_, DriftApp>, k: usize| {
        let ed = &h.state().drawing.editor;
        ed.array_steps(ed.doc.array(ids[k]).unwrap()).unwrap()
    };
    for (k, count) in [(0, "7"), (1, "9")] {
        h.get_all_by_label("Count").nth(k).unwrap().click();
        h.run();
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
        type_text(&mut h, count);
        h.key_press(Key::Enter);
        h.run();
        h.run();
        assert_eq!(steps(&h, k).count.to_string(), count, "{}", status(&h));
    }
    let drift_core::Step::Turn { center: now, .. } = steps(&h, 1).step else {
        panic!("a ring")
    };
    assert_eq!(now, center);
}

/// #874: Apply while a new array is being set on the canvas makes it once, and puts the tool
/// down.
#[test]
fn smoke_apply_ends_setting_on_the_canvas() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-20.0, -40.0), DVec2::new(160.0, 60.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    h.state_mut().drawing.editor.selection = sides.iter().copied().collect();
    h.state_mut().show_panel(Panel::Inspector);
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::Array(false));
    h.run();
    h.run();
    h.get_by_label("Set on canvas").click();
    h.run();
    h.run();
    h.get_by_label("Apply").click();
    h.run();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    assert_eq!(lines(&h), 12);
    click_world(&mut h, DVec2::new(100.0, 40.0));
    h.run();
    assert_eq!(lines(&h), 12);
    assert_eq!(h.state().drawing.editor.doc.arrays().count(), 1);
}

/// #874: a double-click on a copy picks it by itself; the Inspector leaves it out, its mark
/// puts it back, and Detach copy makes it plain, the others still following.
#[test]
fn smoke_one_copy_of_an_array_is_left_out_and_detached() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-20.0, -40.0), DVec2::new(160.0, 60.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    let id = {
        let ed = &mut h.state_mut().drawing.editor;
        let layout = drift_core::ArrayLayout::Linear {
            direction: 0.0.into(),
            sizing: drift_core::Sizing::Spacing {
                count: 5.0.into(),
                spacing: 30.0.into(),
            },
            clear: false,
            across: None,
        };
        let draft = ed.array_draft(&sides, &[], layout, Default::default());
        ed.make_array(draft).unwrap()
    };
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    let on_third = screen(&h, DVec2::new(62.0, 0.0));
    double_click(&mut h, on_third);
    h.run();
    assert_eq!(h.state().drawing.editor.open_array(), Some(id));
    assert!(h.query_by_label("Copy 3 of A1").is_some() || id.0 != 1);
    save_png("drift_ui_array_copy.png", &mut h);
    h.get_by_label("Leave out").click();
    h.run();
    h.run();
    assert_eq!(lines(&h), 16, "{}", status(&h));
    // Esc, then the array picked: its empty place is marked, and can be filled.
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert_eq!(h.state().drawing.editor.open_array(), None);
    assert!(h.query_by_label("1 copy left out").is_some());
    save_png("drift_ui_array_left_out.png", &mut h);
    click_world(&mut h, DVec2::new(65.0, 5.0));
    h.run();
    assert_eq!(lines(&h), 20);
    double_click(&mut h, on_third);
    h.run();
    h.get_by_label("Detach copy").click();
    h.run();
    h.run();
    assert_eq!(lines(&h), 20);
    let ed = &h.state().drawing.editor;
    let made = &ed.doc.array(id).unwrap().made;
    assert_eq!(made.curves.len(), 12);
    assert_eq!(ed.selection.len(), 4);
    assert!(ed.selection.iter().all(|c| ed.array_of(*c).is_none()));
}

/// #874: a row given a second direction in the Inspector is a grid; its rows are counted,
/// sized and slanted there, one step each, and a cell is named by its place and row.
#[test]
fn smoke_a_row_is_made_a_grid() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-20.0, -20.0), DVec2::new(160.0, 110.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    let id = {
        let ed = &mut h.state_mut().drawing.editor;
        let layout = drift_core::ArrayLayout::Linear {
            direction: 0.0.into(),
            sizing: drift_core::Sizing::Spacing {
                count: 4.0.into(),
                spacing: 30.0.into(),
            },
            clear: false,
            across: None,
        };
        let draft = ed.array_draft(&sides, &[], layout, Default::default());
        ed.make_array(draft).unwrap()
    };
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    let steps = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        ed.array_steps(ed.doc.array(id).unwrap()).unwrap()
    };
    h.get_by_label("Second direction").click();
    h.run();
    h.run();
    assert_eq!(lines(&h), 48, "three rows of four: {}", status(&h));
    assert_eq!(steps(&h).across, DVec2::new(0.0, 30.0));
    let retype = |h: &mut Harness<'_, DriftApp>, field: &str, text: &str| {
        let depth = h.state().drawing.editor.history.undo_depth();
        h.get_by_label(field).click();
        h.run();
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
        type_text(h, text);
        h.key_press(Key::Enter);
        h.run();
        h.run();
        let now = h.state().drawing.editor.history.undo_depth();
        assert_eq!(now, depth + 1, "{field} {text}: {}", status(h));
    };
    retype(&mut h, "Rows", "2");
    assert_eq!(lines(&h), 32);
    retype(&mut h, "Angle", "60°");
    let lean = DVec2::from_angle(60f64.to_radians()) * 30.0;
    assert!(steps(&h).across.distance(lean) < 1e-9);
    save_png("drift_ui_array_grid.png", &mut h);
    let cell = screen(&h, DVec2::new(62.0, 0.0) + lean);
    double_click(&mut h, cell);
    h.run();
    h.run();
    assert!(h.query_by_label_contains("Copy 3, row 2 of").is_some());
    h.key_press(Key::Escape);
    h.run();
    h.run();
    h.get_by_label("Second direction").click();
    h.run();
    h.run();
    assert_eq!(lines(&h), 16, "one row again");
}

/// #874: a count typed and then a click on another way of sizing, the row's own or the second
/// direction's, does both.
#[test]
fn smoke_a_typed_count_is_kept_by_the_next_choice() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-20.0, -20.0), DVec2::new(160.0, 110.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    let by = |count: f64, spacing: f64| drift_core::Sizing::Spacing {
        count: count.into(),
        spacing: spacing.into(),
    };
    let id = {
        let ed = &mut h.state_mut().drawing.editor;
        let layout = drift_core::ArrayLayout::Linear {
            direction: 0.0.into(),
            sizing: by(4.0, 30.0),
            clear: false,
            across: Some(drift_core::Across {
                angle: 90.0.into(),
                sizing: by(3.0, 25.0),
                clear: false,
            }),
        };
        let draft = ed.array_draft(&sides, &[], layout, Default::default());
        ed.make_array(draft).unwrap()
    };
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    let steps = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        let s = ed.array_steps(ed.doc.array(id).unwrap()).unwrap();
        (s.count, s.rows, s.step, s.across)
    };
    let type_in = |h: &mut Harness<'_, DriftApp>, field: &str, text: &str| {
        h.get_by_label(field).click();
        h.run();
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
        type_text(h, text);
    };
    // (Press and release apart, as a mouse's are.)
    let choose = |h: &mut Harness<'_, DriftApp>, second: usize| {
        let at = h
            .get_all_by_label("Length")
            .nth(second)
            .unwrap()
            .rect()
            .center();
        h.hover_at(at);
        h.run();
        button(h, at, true);
        h.run();
        button(h, at, false);
        h.run();
        h.run();
    };
    let step = drift_core::Step::Move(DVec2::new(30.0, 0.0));
    let depth = h.state().drawing.editor.history.undo_depth();
    type_in(&mut h, "Count", "6");
    choose(&mut h, 1);
    assert_eq!(
        steps(&h),
        (6, 3, step.clone(), DVec2::new(0.0, 25.0)),
        "{}",
        status(&h)
    );
    type_in(&mut h, "Rows", "2");
    choose(&mut h, 0);
    // (Its rows are over a length now: two of them have all of it between.)
    assert_eq!(
        steps(&h),
        (6, 2, step.clone(), DVec2::new(0.0, 50.0)),
        "{}",
        status(&h)
    );
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 2);
}

/// #874: a new array's second direction starts as far apart as its copies; one of an array
/// already long starts with as many rows as there may be.
#[test]
fn smoke_a_second_direction_starts_as_the_row_is() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-20.0, -20.0), DVec2::new(160.0, 110.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    h.state_mut().drawing.editor.selection = [sides[0]].into();
    h.state_mut().show_panel(Panel::Inspector);
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::Array(false));
    h.run();
    h.run();
    h.state_mut().arrays.fields.spacing = "35".into();
    h.state_mut().arrays.fields.linear_count = "700".into();
    h.run();
    h.get_by_label("Second direction").click();
    h.run();
    h.run();
    assert_eq!(h.state().arrays.fields.across.spacing, "35");
    h.get_by_label("Second direction").click();
    h.run();
    h.run();
    h.get_by_label("Apply").click();
    h.run();
    h.run();
    let steps = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        ed.array_steps(ed.doc.arrays().next().expect("an array").1)
            .unwrap()
    };
    assert_eq!((steps(&h).count, steps(&h).rows), (700, 1));
    h.get_by_label("Second direction").click();
    h.run();
    h.run();
    assert_eq!(
        (steps(&h).count, steps(&h).rows),
        (700, 2),
        "{}",
        status(&h)
    );
}

/// #874: a row's spacing shown as a dimension from the Inspector: a double-click on it types
/// a new one, and a drag moves it; one step each.
#[test]
fn smoke_an_arrays_spacing_is_a_dimension() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-30.0, -40.0), DVec2::new(150.0, 70.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    let id = {
        let ed = &mut h.state_mut().drawing.editor;
        let by = |count: f64, spacing: f64| drift_core::Sizing::Spacing {
            count: count.into(),
            spacing: spacing.into(),
        };
        let layout = drift_core::ArrayLayout::Linear {
            direction: 0.0.into(),
            sizing: by(4.0, 30.0),
            clear: false,
            across: Some(drift_core::Across {
                angle: 90.0.into(),
                sizing: by(2.0, 25.0),
                clear: false,
            }),
        };
        let draft = ed.array_draft(&sides, &[], layout, Default::default());
        ed.make_array(draft).unwrap()
    };
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    h.get_by_label("Dimension the spacing").click();
    h.run();
    h.get_by_label("Dimension the rows' spacing").click();
    h.run();
    h.run();
    save_png("drift_ui_array_dimensions.png", &mut h);
    let label = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        let q = h.state().drawing.editor.array_dimension(id, false).unwrap();
        let d = doc.property_dim(q).unwrap();
        drift_edit::array_dims::row_dimension(doc, d).unwrap().label
    };
    let depth = h.state().drawing.editor.history.undo_depth();
    let at = screen(&h, label(&h));
    double_click(&mut h, at);
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(&mut h, "35");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let across = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        ed.array_steps(ed.doc.array(id).unwrap()).unwrap()
    };
    let step = drift_core::Step::Move(DVec2::new(35.0, 0.0));
    assert_eq!(across(&h).step, step, "{}", status(&h));
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    let was = label(&h);
    let (from, to) = (screen(&h, was), screen(&h, was + DVec2::new(4.0, -12.0)));
    drag_steps(&mut h, from, to, 6, None);
    h.run();
    let moved = label(&h) - was;
    assert!(moved.distance(DVec2::new(4.0, -12.0)) < 1.0, "{moved}");
    assert_eq!(across(&h).step, step);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 2);
}

/// The dimensions of a wall's thickness, an offset's distance and an array's spacing are
/// drawn on the canvas, not only there to double-click.
#[test]
fn smoke_the_dimensions_of_properties_are_painted() {
    for kind in ["wall", "offset", "array", "ring"] {
        let Some(mut h) = harness() else { return };
        h.state_mut().grid_snap = false;
        view(&mut h, DVec2::new(-30.0, -40.0), DVec2::new(150.0, 70.0));
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let a = ed.doc.add_point(DVec2::ZERO);
        let b = ed.doc.add_point(DVec2::new(100.0, 0.0));
        let line = ed.doc.add_line(a, b).unwrap();
        ed.commit("Setup");
        match kind {
            "wall" => {
                ed.doc.begin();
                let path = drift_core::Path {
                    curves: vec![line],
                    closed: false,
                };
                let centre = ed.doc.add_path(path).unwrap();
                let layer = ed.doc.get(line).unwrap().layer;
                let wall = drift_core::Wall::new(centre, 25.0, layer);
                let w = ed.doc.add_wall(wall).unwrap();
                ed.commit("Wall");
                assert!(ed.show_wall_thickness(w));
            }
            "offset" => {
                ed.doc.begin();
                let offset =
                    drift_core::Offset::new(vec![line], drift_core::offsets::Side::Left, 25.0);
                let x = ed.doc.add_offset(offset).unwrap();
                ed.commit("Offset");
                assert!(ed.show_offset_distance(x));
            }
            "ring" => {
                let layout = drift_core::ArrayLayout::Circular {
                    center: [0.0.into(), 0.0.into()],
                    count: 3.0.into(),
                    angle: 60.0.into(),
                };
                let draft = ed.array_draft(&[line], &[], layout, Default::default());
                let id = ed.make_array(draft).unwrap();
                assert!(ed.show_array_dimension(id, false, true));
                // (In sight: inside the source's far end.)
                let q = ed.array_dimension(id, false).unwrap();
                ed.doc.begin();
                ed.place_array_dimension(q, DVec2::new(40.0, 22.0));
                ed.commit("Move dimension");
            }
            _ => {
                let layout = drift_core::ArrayLayout::Linear {
                    direction: 90.0.into(),
                    sizing: drift_core::Sizing::Spacing {
                        count: 2.0.into(),
                        spacing: 25.0.into(),
                    },
                    clear: false,
                    across: None,
                };
                let draft = ed.array_draft(&[line], &[], layout, Default::default());
                let id = ed.make_array(draft).unwrap();
                assert!(ed.show_array_dimension(id, false, true));
            }
        }
        let ed = &mut h.state_mut().drawing.editor;
        ed.selection.clear();
        ed.out.notice = None;
        h.run();
        h.run();
        let doc = &h.state().drawing.editor.doc;
        let (_, d) = doc.property_dims().next().unwrap();
        let at = drift_edit::walls::thickness_dimension(doc, d)
            .and_then(|(c, at)| Some(drift_edit::labels::dimension_anchor(doc, &c)? + at))
            .or_else(|| drift_edit::offsets::distance_dimension(doc, d).map(|g| g.label))
            .or_else(|| drift_edit::array_dims::label_at(doc, d))
            .unwrap();
        let at = screen(&h, at);
        let mut shot = |on: bool| {
            h.state_mut().show_dimensions = on;
            h.run();
            h.run();
            h.render().expect("a picture")
        };
        let (with, without) = (shot(true), shot(false));
        let changed = (-20..=20)
            .flat_map(|x| (-12..=12).map(move |y| (x, y)))
            .filter(|(x, y)| {
                let (x, y) = ((at.x as i32 + x) as u32, (at.y as i32 + y) as u32);
                with.get_pixel(x, y) != without.get_pixel(x, y)
            })
            .count();
        assert!(changed > 30, "{kind}: {changed} pixels at {at:?}");
    }
}

/// #874: a row's last handle dropped on a point ties the row's end to it; the point dragged,
/// the row follows, until it is untied in the Inspector.
#[test]
fn smoke_an_arrays_end_is_tied_to_a_point() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-30.0, -40.0), DVec2::new(150.0, 70.0));
    let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
    let (id, p) = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let p = ed.doc.add_point(DVec2::new(110.0, 35.0));
        ed.commit("Point");
        let layout = drift_core::ArrayLayout::Linear {
            direction: 0.0.into(),
            sizing: drift_core::Sizing::Spacing {
                count: 4.0.into(),
                spacing: 25.0.into(),
            },
            clear: false,
            across: None,
        };
        let draft = ed.array_draft(&sides, &[], layout, Default::default());
        (ed.make_array(draft).unwrap(), p)
    };
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    let end = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        let a = ed.doc.array(id).unwrap();
        let steps = ed.array_steps(a).unwrap();
        steps.point(steps.count - 1, ed.array_base(a).unwrap())
    };
    let from = end(&h);
    let (a, b) = (screen(&h, from), screen(&h, DVec2::new(110.0, 35.0)));
    drag_steps(&mut h, a, b, 6, None);
    h.run();
    h.run();
    let ties = h.state().drawing.editor.doc.array(id).unwrap().ties;
    assert_eq!(ties.end, Some(p), "{}", status(&h));
    assert!(end(&h).distance(DVec2::new(110.0, 35.0)) < 1e-6);
    save_png("drift_ui_array_tied.png", &mut h);
    // The point dragged on the canvas.
    h.state_mut().drawing.editor.selection = [p].into();
    h.run();
    let to = screen(&h, DVec2::new(125.0, -20.0));
    drag_steps(&mut h, b, to, 6, None);
    h.run();
    let at = h.state().drawing.editor.doc.point(p).unwrap();
    assert!(at.distance(DVec2::new(125.0, -20.0)) < 2.0, "{at}");
    assert!(end(&h).distance(at) < 1e-6);
    // Untied, it stays.
    let set = h.state().drawing.editor.array_pick_set(id);
    h.state_mut().drawing.editor.selection = set;
    h.run();
    h.run();
    h.get_by_label("Untie end").click();
    h.run();
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.doc.array(id).unwrap().ties, Default::default());
    assert!(end(&h).distance(at) < 1e-6);
}

/// An array's dimension, or an ordinary one's label, given up in mid-drag goes back: by Esc,
/// or by an undo, which then undoes the step before as ever.
#[test]
fn smoke_a_dimension_dragged_is_given_up() {
    for (array, esc) in [(true, true), (true, false), (false, true), (false, false)] {
        let Some(mut h) = harness() else { return };
        h.state_mut().grid_snap = false;
        view(&mut h, DVec2::new(-30.0, -40.0), DVec2::new(150.0, 70.0));
        let (sides, _) = rectangle(&mut h, DVec2::ZERO, DVec2::new(10.0, 10.0), Fill::No);
        let ed = &mut h.state_mut().drawing.editor;
        let from = if array {
            let layout = drift_core::ArrayLayout::Linear {
                direction: 0.0.into(),
                sizing: drift_core::Sizing::Spacing {
                    count: 4.0.into(),
                    spacing: 30.0.into(),
                },
                clear: false,
                across: None,
            };
            let draft = ed.array_draft(&sides, &[], layout, Default::default());
            let id = ed.make_array(draft).unwrap();
            ed.show_array_dimension(id, false, true);
            let q = ed.array_dimension(id, false).unwrap();
            let d = ed.doc.property_dim(q).unwrap();
            drift_edit::array_dims::row_dimension(&ed.doc, d)
                .unwrap()
                .label
        } else {
            ed.doc.begin();
            let a = ed.doc.add_point(DVec2::new(20.0, 40.0));
            let b = ed.doc.add_point(DVec2::new(70.0, 40.0));
            ed.doc.add_line(a, b).unwrap();
            let long = drift_core::Constraint::Distance { a, b, value: 50.0 };
            let c = ed.doc.add_constraint(long).unwrap();
            ed.doc.set_placement(c, DVec2::new(0.0, 10.0)).unwrap();
            ed.commit("Dimension");
            DVec2::new(45.0, 50.0)
        };
        ed.selection.clear();
        h.run();
        h.run();
        let before = h.state().drawing.editor.doc.clone();
        let depth = h.state().drawing.editor.history.undo_depth();
        let (a, b) = (screen(&h, from), screen(&h, from + DVec2::new(4.0, -12.0)));
        h.hover_at(a);
        h.run_steps(2);
        button(&h, a, true);
        h.run_steps(2);
        for k in 1..=4 {
            h.hover_at(a + (b - a) * (k as f32 / 4.0));
            h.run_steps(2);
        }
        let d = &h.state().drawing;
        assert!(d.array_dim_drag.is_some() || d.label_drag.is_some());
        assert!(d.editor.doc != before, "it is on its way");
        if esc {
            h.key_press(Key::Escape);
        } else {
            h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
        }
        h.run_steps(2);
        h.hover_at(b + egui::vec2(20.0, 0.0));
        h.run_steps(2);
        button(&h, b + egui::vec2(20.0, 0.0), false);
        h.run_steps(8);
        if !esc {
            assert_eq!(h.state().drawing.editor.history.undo_depth(), depth - 1);
            h.state_mut().redo();
        }
        let ed = &h.state().drawing.editor;
        assert!(ed.doc == before, "array: {array}, esc: {esc}");
        assert_eq!(ed.history.undo_depth(), depth);
    }
}

/// #874: a ring's angle as a dimension, from the Inspector: typed into it sets the angle, and
/// round the full circle how many copies there are.
#[test]
fn smoke_a_rings_angle_is_a_dimension() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-60.0, -20.0), DVec2::new(60.0, 60.0));
    let from = DVec2::new(25.0, -4.0);
    let (sides, _) = rectangle(&mut h, from, from + DVec2::new(8.0, 8.0), Fill::No);
    let id = {
        let ed = &mut h.state_mut().drawing.editor;
        let layout = drift_core::ArrayLayout::Circular {
            center: [0.0.into(), 0.0.into()],
            count: 4.0.into(),
            angle: 90.0.into(),
        };
        let draft = ed.array_draft(&sides, &[], layout, Default::default());
        ed.make_array(draft).unwrap()
    };
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    h.get_by_label("Dimension the angle").click();
    h.run();
    h.run();
    save_png("drift_ui_ring_dimension.png", &mut h);
    let retype = |h: &mut Harness<'_, DriftApp>, text: &str| {
        let ed = &h.state().drawing.editor;
        let q = ed.array_dimension(id, false).unwrap();
        let d = ed.doc.property_dim(q).unwrap();
        let at = drift_edit::array_dims::label_at(&ed.doc, d).unwrap();
        let at = screen(h, at);
        double_click(h, at);
        h.run();
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
        type_text(h, text);
        h.key_press(Key::Enter);
        h.run();
        h.run();
    };
    let steps = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        let steps = ed.array_steps(ed.doc.array(id).unwrap()).unwrap();
        let drift_core::Step::Turn { degrees, .. } = steps.step else {
            panic!("a ring")
        };
        (steps.count, degrees)
    };
    retype(&mut h, "60");
    assert_eq!(steps(&h), (4, 20.0), "{}", status(&h));
    retype(&mut h, "360");
    assert_eq!(steps(&h), (4, 90.0), "{}", status(&h));
    // (Double-clicked past the array, its copies are no longer picked.)
    let set = h.state().drawing.editor.array_pick_set(id);
    h.state_mut().drawing.editor.selection = set;
    h.run();
    h.run();
    save_png("drift_ui_ring_full.png", &mut h);
    assert!(
        h.query_by_label("Dimension the angle between copies")
            .is_some()
    );
    retype(&mut h, "60");
    assert_eq!(steps(&h), (6, 60.0), "{}", status(&h));
    // Entered as it opened, 51.43° for a ring of 7, it changes nothing.
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.set_array_row(id, false, "360/7").unwrap();
    }
    h.run();
    h.run();
    let depth = h.state().drawing.editor.history.undo_depth();
    let ed = &h.state().drawing.editor;
    let d = ed.doc.property_dim(ed.array_dimension(id, false).unwrap());
    let at = drift_edit::array_dims::label_at(&ed.doc, d.unwrap()).unwrap();
    let at = screen(&h, at);
    double_click(&mut h, at);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(steps(&h).0, 7);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth);
    assert!(!status(&h).contains("Can't"), "{}", status(&h));
    // More than once round.
    let ed = &mut h.state_mut().drawing.editor;
    let over = drift_core::ArrayLayout::Circular {
        center: [0.0.into(), 0.0.into()],
        count: 4.0.into(),
        angle: 450.0.into(),
    };
    ed.edit_array(id, "Array", |a| a.layout = over).unwrap();
    h.run();
    h.run();
    save_png("drift_ui_ring_over.png", &mut h);
}

/// #874: the picks arrayed along a path clicked on the canvas, set in the Inspector after; the
/// path dragged, the copies follow.
#[test]
fn smoke_an_array_goes_along_a_path() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-30.0, -50.0), DVec2::new(170.0, 90.0));
    let (sides, _) = rectangle(
        &mut h,
        DVec2::new(-4.0, 4.0),
        DVec2::new(4.0, 10.0),
        Fill::No,
    );
    let handle = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let at = [(0.0, 0.0), (50.0, 0.0), (80.0, 60.0), (130.0, 60.0)];
        let p = at.map(|(x, y)| ed.doc.add_point(DVec2::new(x, y)));
        ed.doc.add_bezier(p[0], p[1], p[2], p[3]).unwrap();
        ed.commit("Path");
        ed.selection = sides.iter().copied().collect();
        p[2]
    };
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::commands::Command::PathArray);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Array);
    let on = DVec2::new(65.0, 30.0);
    h.hover_at(screen(&h, on));
    h.run();
    save_png("drift_ui_array_path_pick.png", &mut h);
    assert!(!h.state().drawing.editor.doc.has_arrays());
    click_world(&mut h, on);
    h.run();
    h.run();
    let steps = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        let (_, a) = ed.doc.arrays().next().expect("an array");
        ed.array_steps(a).unwrap()
    };
    assert_eq!(h.state().tool.kind(), ToolKind::Select, "{}", status(&h));
    assert_eq!(steps(&h).count, 3);
    h.get_by_label("Evenly").click();
    h.run();
    h.get_by_label("Count").click();
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    type_text(&mut h, "7");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let s = steps(&h);
    assert_eq!(s.count, 7, "{}", status(&h));
    let end = s.point(6, DVec2::ZERO);
    assert!(end.distance(DVec2::new(130.0, 60.0)) < 1e-6, "{end}");
    save_png("drift_ui_array_path.png", &mut h);
    // Its handle dragged: all of them move, the last still at the end.
    let was = s.point(3, DVec2::ZERO);
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.set_point(handle, DVec2::new(80.0, -40.0)).unwrap();
    ed.commit("Reshape");
    h.run();
    let s = steps(&h);
    assert!(s.point(3, DVec2::ZERO).distance(was) > 5.0);
    assert!(s.point(6, DVec2::ZERO).distance(DVec2::new(130.0, 60.0)) < 1e-6);
    h.get_by_label("Turn with the path").click();
    h.run();
    h.run();
    assert_eq!(steps(&h).placement(6).angle, 0.0, "{}", status(&h));
}

/// What is set in the panel while a path, or a row's spacing, is being picked goes into what is
/// made; Apply there says what is still to be done. (The review of #954.)
#[test]
fn smoke_a_path_array_takes_what_the_panel_says() {
    use drift_core::{ArrayLayout, PathSizing, Sizing};
    for what in [
        "Count",
        "Evenly",
        "Turn with the path",
        "Other way",
        "Apply",
        "row",
    ] {
        let Some(mut h) = harness() else { return };
        h.state_mut().grid_snap = false;
        view(&mut h, DVec2::new(-30.0, -50.0), DVec2::new(170.0, 90.0));
        let (from, to) = (DVec2::new(26.0, 4.0), DVec2::new(34.0, 10.0));
        let (sides, _) = rectangle(&mut h, from, to, Fill::No);
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let p = [0.0, 120.0].map(|x| ed.doc.add_point(DVec2::new(x, 0.0)));
        ed.doc.add_line(p[0], p[1]).unwrap();
        ed.commit("Path");
        ed.selection = sides.iter().copied().collect();
        h.run();
        let ctx = h.ctx.clone();
        let command = if what == "row" {
            crate::commands::Command::Array(false)
        } else {
            crate::commands::Command::PathArray
        };
        h.state_mut().run_command(&ctx, command);
        h.run();
        h.run();
        if what == "row" {
            h.get_by_label("Set on canvas").click();
            h.run();
        } else {
            // (Over the path, then off to the panel.)
            h.hover_at(screen(&h, DVec2::new(100.0, 0.0)));
            h.run();
        }
        match what {
            "Count" | "row" => {
                h.get_by_label("Count").click();
                h.run();
                h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
                type_text(&mut h, "4");
            }
            "Turn with the path" | "Other way" => {
                h.get_by_role_and_label(egui::accesskit::Role::CheckBox, what)
                    .click();
            }
            _ => h.get_by_label(what).click(),
        }
        h.run();
        h.run();
        assert_eq!(h.state().tool.kind(), ToolKind::Array, "{what}");
        if what == "Apply" {
            assert!(status(&h).contains("Click a line"), "{}", status(&h));
        }
        click_world(
            &mut h,
            DVec2::new(100.0, if what == "row" { 7.0 } else { 0.0 }),
        );
        h.run();
        h.run();
        let ed = &h.state().drawing.editor;
        let (_, a) = ed
            .doc
            .arrays()
            .next()
            .unwrap_or_else(|| panic!("{what}: none; {}", status(&h)));
        let (by, other, turned) = match &a.layout {
            ArrayLayout::Path {
                sizing,
                reverse,
                align,
                ..
            } => (sizing.clone(), *reverse, *align),
            ArrayLayout::Linear {
                sizing: Sizing::Spacing { count, .. },
                ..
            } if what == "row" => {
                assert_eq!(count.value, 4.0);
                continue;
            }
            l => panic!("{what}: {l:?}"),
        };
        let count = match by {
            PathSizing::Spacing { ref count, .. } | PathSizing::Even { ref count } => count.value,
            PathSizing::Fill { .. } => panic!("{what}"),
        };
        assert_eq!(count, if what == "Count" { 4.0 } else { 3.0 }, "{what}");
        assert_eq!(matches!(by, PathSizing::Even { .. }), what == "Evenly");
        assert_eq!(other, what == "Other way");
        assert_eq!(turned, what != "Turn with the path");
        // Sized another way, the places stay.
        let places = |h: &Harness<'_, DriftApp>| {
            let ed = &h.state().drawing.editor;
            let a = ed.doc.arrays().next().unwrap().1;
            let s = ed.array_steps(a).unwrap();
            (1..s.count)
                .map(|k| s.point(k, DVec2::ZERO))
                .collect::<Vec<_>>()
        };
        if what == "Evenly" {
            let was = places(&h);
            for by in ["Fill", "Spacing", "Evenly"] {
                // (There is a Fill in the bar above the canvas too.)
                h.get_all_by_label(by)
                    .max_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
                    .unwrap()
                    .click();
                h.run();
                h.run();
                let now = places(&h);
                assert_eq!(now.len(), was.len(), "{by}: {}", status(&h));
                assert!(now.iter().zip(&was).all(|(a, b)| a.distance(*b) < 1e-3));
            }
        }
    }
}

/// An array that went back along its path, for want of room ahead, leaves the next one to find
/// its own way. (The review of #960.)
#[test]
fn smoke_the_next_path_array_finds_its_own_way() {
    let Some(mut h) = harness() else { return };
    h.state_mut().grid_snap = false;
    view(&mut h, DVec2::new(-30.0, -50.0), DVec2::new(170.0, 90.0));
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let p = [0.0, 120.0].map(|x| ed.doc.add_point(DVec2::new(x, 0.0)));
    ed.doc.add_line(p[0], p[1]).unwrap();
    ed.commit("Path");
    for (n, x) in [(1, 112.0), (2, 0.0)] {
        let (from, to) = (DVec2::new(x, 4.0), DVec2::new(x + 8.0, 10.0));
        let (sides, _) = rectangle(&mut h, from, to, Fill::No);
        h.state_mut().drawing.editor.selection = sides.iter().copied().collect();
        h.run();
        if n == 1 {
            let ctx = h.ctx.clone();
            h.state_mut()
                .run_command(&ctx, crate::commands::Command::PathArray);
        } else {
            // (By Apply, with the section still on Path.)
            h.state_mut().apply_array(0.0);
        }
        h.run();
        click_world(&mut h, DVec2::new(60.0, 0.0));
        h.run();
        h.run();
        let ed = &h.state().drawing.editor;
        assert_eq!(ed.doc.arrays().count(), n, "{}", status(&h));
        let (_, a) = ed.doc.arrays().last().unwrap();
        assert_eq!(ed.array_steps(a).unwrap().count, 3);
    }
}
