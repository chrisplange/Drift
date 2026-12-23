//! The Wall tool as a user drives it (docs/walls-design.md §5.2, §9.3): W, W again and A / L
//! mid-run, Space flipping (and Space typed into a value, and Space repeating the tool from
//! Select), drawing and joining walls, bending a segment by dragging, Backspace and undo.

use super::*;

/// A drawing with walls 10 thick, centred, shown from (-20, -40) to (140, 100).
fn walls_harness() -> Option<Harness<'static, DriftApp>> {
    let mut h = harness()?;
    h.state_mut().grid_snap = false;
    h.state_mut().drawing.editor.prefs.wall_thickness = 10.0;
    h.state_mut().drawing.editor.prefs.wall_justify = drift_core::Justify::Centre;
    h.state_mut().drawing.editor.prefs.wall_arc = false;
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
        min: DVec2::new(-20.0, -40.0),
        max: DVec2::new(140.0, 100.0),
    });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
    Some(h)
}

fn walls(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.doc.walls().count()
}

fn poche(h: &mut Harness<'_, DriftApp>) -> f64 {
    let shapes = h.state_mut().drawing.editor.fill_shapes();
    shapes.values().map(|s| s.region.area).sum()
}

#[test]
fn w_draws_walls_that_join_and_undo_per_segment() {
    let Some(mut h) = walls_harness() else { return };
    h.key_press(Key::W);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Wall);
    for p in [
        DVec2::new(0.0, 0.0),
        DVec2::new(100.0, 0.0),
        DVec2::new(100.0, 60.0),
    ] {
        click_world(&mut h, p);
    }
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(walls(&h), 1);
    assert!((poche(&mut h) - 1600.0).abs() < 0.5, "{}", poche(&mut h));
    // A T: from the first wall's upper face, up.
    click_world(&mut h, DVec2::new(50.0, 5.0));
    click_world(&mut h, DVec2::new(50.0, 80.0));
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(walls(&h), 2);
    assert_eq!(h.state().drawing.editor.doc.fills().count(), 1, "one poché");
    assert!(
        (poche(&mut h) - (1600.0 + 750.0)).abs() < 0.5,
        "{}",
        poche(&mut h)
    );
    save_png("drift_walls_t.png", &mut h);
    // Each segment was a step: undo takes the T's back, then the L's second segment.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(walls(&h), 1);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert!((poche(&mut h) - 1000.0).abs() < 0.5);
}

#[test]
fn w_again_arcs_a_and_l_switch_and_backspace_takes_back() {
    let Some(mut h) = walls_harness() else { return };
    h.key_press(Key::W);
    h.run();
    // W again: arcs, without leaving the tool.
    h.key_press(Key::W);
    h.run();
    assert!(h.state().drawing.editor.prefs.wall_arc);
    assert_eq!(h.state().tool.kind(), ToolKind::Wall);
    h.key_press(Key::W);
    h.run();
    assert!(!h.state().drawing.editor.prefs.wall_arc);
    click_world(&mut h, DVec2::new(0.0, 0.0));
    click_world(&mut h, DVec2::new(100.0, 0.0));
    // A mid-run: an arc next (not the Arc tool).
    h.key_press(Key::A);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Wall);
    assert!(h.state().drawing.editor.prefs.wall_arc);
    // Its end, then a point it curves through.
    click_world(&mut h, DVec2::new(100.0, 60.0));
    click_world(&mut h, DVec2::new(130.0, 30.0));
    let w = h.state().drawing.editor.doc.walls().next().unwrap().0;
    assert_eq!(h.state().drawing.editor.wall_curves(w).len(), 2);
    // L: straight again.
    h.key_press(Key::L);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Wall);
    assert!(!h.state().drawing.editor.prefs.wall_arc);
    click_world(&mut h, DVec2::new(0.0, 60.0));
    assert_eq!(h.state().drawing.editor.wall_curves(w).len(), 3);
    // Backspace: the last segment goes, the run goes on.
    h.key_press(Key::Backspace);
    h.run();
    assert_eq!(h.state().drawing.editor.wall_curves(w).len(), 2);
    assert!(h.state().tool.is_busy());
    h.key_press(Key::Escape);
    h.run();
    save_png("drift_walls_arc.png", &mut h);
}

#[test]
fn space_flips_types_and_repeats() {
    let Some(mut h) = walls_harness() else { return };
    h.key_press(Key::W);
    h.run();
    h.state_mut().drawing.editor.prefs.wall_justify = drift_core::Justify::Left;
    click_world(&mut h, DVec2::new(0.0, 0.0));
    click_world(&mut h, DVec2::new(100.0, 0.0));
    // Space flips the run to its other face.
    h.key_press(Key::Space);
    h.run();
    let w = h.state().drawing.editor.doc.walls().next().unwrap().0;
    assert_eq!(
        h.state().drawing.editor.doc.wall(w).unwrap().justify,
        drift_core::Justify::Right
    );
    assert_eq!(h.state().tool.kind(), ToolKind::Wall, "Space didn't repeat");
    // Space while typing a length goes into it: 6 1/2" is one value.
    h.state_mut()
        .drawing
        .editor
        .doc
        .set_units(drift_core::Units {
            length: drift_core::LengthFormat::Architectural,
            ..drift_core::Units::default()
        });
    // (Typed a character at a time, Space as a key and its text, as a keyboard sends them.)
    type_text(&mut h, "6");
    h.event(Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: EguiModifiers::NONE,
    });
    type_text(&mut h, " ");
    type_text(&mut h, "1/2\"");
    let typing = h
        .state()
        .drawing
        .typing
        .as_ref()
        .map(|t| t.values[0].clone());
    assert_eq!(typing.as_deref(), Some("6 1/2\""));
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    // Space with nothing in hand: the Wall tool again.
    h.key_press(Key::Space);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Wall);
    // Shift+Alt+W is still thin lines.
    let thin = h.state().thin_lines;
    h.key_press_modifiers(EguiModifiers::SHIFT | EguiModifiers::ALT, Key::W);
    h.run();
    assert_ne!(h.state().thin_lines, thin);
}

#[test]
fn a_drag_bends_the_next_segment() {
    let Some(mut h) = walls_harness() else { return };
    h.key_press(Key::W);
    h.run();
    click_world(&mut h, DVec2::new(0.0, 0.0));
    // Press at the next corner and pull: the segment arrives curving along the pull.
    let (a, b) = (
        screen(&h, DVec2::new(100.0, 0.0)),
        screen(&h, DVec2::new(100.0, -30.0)),
    );
    drag_steps(&mut h, a, b, 6, None);
    h.key_press(Key::Enter);
    h.run();
    let arcs = count(&h, |k| matches!(k, EntityKind::Arc { .. }));
    assert_eq!(arcs, 3, "a bent centreline and its two faces");
    save_png("drift_walls_bent.png", &mut h);
}

#[test]
fn picking_a_wall_shows_its_inspector() {
    let Some(mut h) = walls_harness() else { return };
    h.key_press(Key::W);
    h.run();
    click_world(&mut h, DVec2::new(0.0, 0.0));
    click_world(&mut h, DVec2::new(100.0, 0.0));
    h.key_press(Key::Enter);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    // A click inside its poché.
    click_world(&mut h, DVec2::new(50.0, 2.0));
    assert_eq!(h.state().drawing.editor.selected_walls().len(), 1);
    h.state_mut().show_panel(crate::dock::Panel::Inspector);
    h.run();
    assert!(
        h.query_by_label("Show thickness").is_some(),
        "the wall's Inspector"
    );
    h.get_by_label("Show thickness").click();
    h.run();
    assert_eq!(h.state().drawing.editor.doc.property_dims().count(), 1);
    save_png("drift_walls_inspector.png", &mut h);
}

/// Two walls in line drawn into `ed`, end to end at height `y`: 40 and 60 long (times `k`),
/// 10 thick, with an opening 10 wide from 10 along the first and from 20 along the second.
fn two_walls_in_line(ed: &mut drift_edit::editor::Editor, y: f64, k: f64) {
    use drift_edit::tools::{Input, Modifiers};
    ed.prefs.auto_relations = false;
    ed.prefs.wall_thickness = 10.0 * k;
    ed.prefs.wall_justify = drift_core::Justify::Centre;
    ed.prefs.wall_arc = false;
    ed.prefs.opening.width = 10.0 * k;
    ed.prefs.opening.leaf = 10.0 * k;
    for (from, to, opening) in [(0.0, 40.0, 10.0), (40.0, 100.0, 20.0)] {
        let mut tool = ToolKind::Wall.create();
        for x in [from, to] {
            let p = drift_edit::editor::Pointer::new(DVec2::new(x * k, y), k);
            tool.handle(Input::Hover(p), ed);
            tool.handle(Input::Click(p, Modifiers::default()), ed);
        }
        tool.handle(Input::Finish, ed);
        let wall = ed.doc.walls().map(|(id, _)| id).max().expect("a wall");
        ed.place_opening(wall, 0, opening * k).expect("an opening");
    }
    assert_eq!(ed.doc.walls().count(), 2);
}

/// A click with Shift held.
fn shift_click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
    h.hover_at(at);
    h.run();
    h.event(Event::ModifiersChanged(EguiModifiers::SHIFT));
    button(h, at, true);
    h.run();
    button(h, at, false);
    h.run();
    h.event(Event::ModifiersChanged(EguiModifiers::NONE));
    h.run();
}

#[test]
fn along_wall_with_two_walls_picked_makes_three_rows_in_one_undo_step() {
    // The rows two walls in line make: every jamb, the walls, the overall.
    let rows = [10.0, 10.0, 20.0, 20.0, 10.0, 30.0, 40.0, 60.0, 100.0];
    let depth = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.history.undo_depth();

    // In the model: the walls picked first, then the tool, its rows ticked in the bar.
    let Some(mut h) = walls_harness() else { return };
    two_walls_in_line(&mut h.state_mut().drawing.editor, 0.0, 1.0);
    h.run();
    click_world(&mut h, DVec2::new(5.0, 2.0));
    let at = screen(&h, DVec2::new(50.0, 2.0));
    shift_click(&mut h, at);
    assert_eq!(h.state().drawing.editor.selected_walls().len(), 2);
    h.key_press(Key::D);
    h.run();
    assert!(h.query_by_label("Wall faces").is_none(), "Along wall's own");
    h.get_by_label("Along wall").click();
    h.run();
    let prefs = &h.state().drawing.editor.prefs;
    assert!(prefs.dim_wall_rows.openings && !prefs.dim_wall_rows.faces);
    h.get_by_label("Wall faces").click();
    h.run();
    if !h.state().drawing.editor.prefs.dim_overall {
        h.get_by_label("Overall").click();
        h.run();
    }
    let prefs = &h.state().drawing.editor.prefs;
    assert!(prefs.dim_wall_rows.faces && prefs.dim_overall);
    let before = depth(&h);
    let beside = screen(&h, DVec2::new(50.0, -25.0));
    h.hover_at(beside);
    h.run();
    assert!(h.state().tool.is_busy(), "the walls picked are taken");
    save_png("drift_walls_rows_preview.png", &mut h);
    click_world(&mut h, DVec2::new(50.0, -25.0));
    let driven = |h: &Harness<'_, DriftApp>| -> Vec<f64> {
        let doc = &h.state().drawing.editor.doc;
        let driven = doc.constraints().filter(|(id, _)| doc.is_driven(*id));
        driven.map(|(_, c)| c.value().unwrap().round()).collect()
    };
    assert_eq!(driven(&h), rows);
    assert_eq!(depth(&h), before + 1, "one undo step");
    assert_eq!(h.state().tool.kind(), ToolKind::Dimension);
    assert!(!h.state().tool.is_busy());
    // Three lines, a step apart, stepping away from the walls.
    let lines: Vec<f64> = {
        let doc = &h.state().drawing.editor.doc;
        let line = |id| doc.placement(id).unwrap().y;
        doc.constraints().map(|(id, _)| line(id)).collect()
    };
    assert!(lines[..6].iter().all(|y| (y - lines[0]).abs() < 1e-9));
    assert!((lines[6] - lines[7]).abs() < 1e-9);
    assert!(lines[8] < lines[6] && lines[6] < lines[0], "{lines:?}");
    assert!((lines[0] - lines[6] - (lines[6] - lines[8])).abs() < 1e-9);
    save_png("drift_walls_rows.png", &mut h);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert!(driven(&h).is_empty());
    assert_eq!(depth(&h), before);
    // And one step back again: all nine.
    h.key_press_modifiers(EguiModifiers::COMMAND | EguiModifiers::SHIFT, Key::Z);
    h.run();
    assert_eq!(driven(&h), rows);
    assert_eq!(depth(&h), before + 1);

    // On a sheet: Shift+click takes the second wall, and the rows are the sheet's own,
    // through the one view.
    let Some(mut h) = harness() else { return };
    let mut p = crate::sheet_notes::tests::plan();
    two_walls_in_line(&mut p.ed, -200.0, 10.0);
    let mut editor = drift_edit::editor::Editor::new(p.ed.doc.clone());
    editor.prefs.dim_mode = drift_edit::editor::DimMode::Wall;
    editor.prefs.dim_overall = false;
    h.state_mut().drawing.editor = editor;
    h.state_mut().show_sheet(Some(p.sheet));
    h.run();
    h.run();
    h.state_mut().set_tool(ToolKind::Dimension);
    h.run();
    assert!(h.state().drawing.view.sheet_preview);
    // The rows are ticked in the bar here too.
    h.get_by_label("Wall faces").click();
    h.run();
    h.get_by_label("Overall").click();
    h.run();
    let prefs = &h.state().drawing.editor.prefs;
    assert!(prefs.dim_wall_rows.openings && prefs.dim_wall_rows.faces && prefs.dim_overall);
    // (The view is 1:10 with the model's (500, 0) at (200, 150) on the paper.)
    let on_paper = |h: &Harness<'_, DriftApp>, x: f64, y: f64| {
        let view = &h.state().drawing.view;
        let d = (DVec2::new(x, y) - view.preview.center) * f64::from(view.preview.zoom);
        view.canvas_rect.center() + egui::vec2(d.x as f32, -d.y as f32)
    };
    let constraints = h.state().drawing.editor.doc.constraint_count();
    let before = depth(&h);
    let click = |h: &mut Harness<'_, DriftApp>, at: Pos2| {
        h.hover_at(at);
        h.run();
        for pressed in [true, false] {
            button(h, at, pressed);
            h.run();
        }
    };
    let first = on_paper(&h, 155.0, 130.0);
    click(&mut h, first);
    assert!(h.state().tool.is_busy());
    let second = on_paper(&h, 200.0, 130.0);
    shift_click(&mut h, second);
    assert_eq!(depth(&h), before, "nothing placed yet");
    let beside = on_paper(&h, 200.0, 118.0);
    // Shift+click takes walls and lets them go only: off every wall it places nothing.
    shift_click(&mut h, beside);
    assert_eq!(depth(&h), before, "Shift+click never places");
    assert!(h.state().tool.is_busy(), "and the walls stay taken");
    let doc = &h.state().drawing.editor.doc;
    assert!(doc.sheet(p.sheet).unwrap().annotations.is_empty());
    click(&mut h, beside);
    let made: Vec<f64> = {
        let doc = &h.state().drawing.editor.doc;
        let sheet = doc.sheet(p.sheet).unwrap();
        let measure = |a: &drift_core::SheetAnnotation| match a {
            drift_core::SheetAnnotation::Dimension { measure, port, .. } => {
                assert_eq!(*port, p.port, "through the one view");
                drift_solver::measure(doc, measure).map(f64::round)
            }
            _ => None,
        };
        sheet.annotations.values().filter_map(measure).collect()
    };
    assert_eq!(made, rows.map(|v| v * 10.0));
    assert_eq!(depth(&h), before + 1, "one undo step");
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.constraint_count(), constraints, "the model got nothing");
    save_png("drift_walls_rows_sheet.png", &mut h);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert!(doc.sheet(p.sheet).unwrap().annotations.is_empty());
    assert_eq!(depth(&h), before);
    h.key_press_modifiers(EguiModifiers::COMMAND | EguiModifiers::SHIFT, Key::Z);
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.sheet(p.sheet).unwrap().annotations.len(), rows.len());
}
