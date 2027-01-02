//! Sweeps (#1013): a baseboard and a casing drawn with the Sweep tool from the keyboard and the
//! bar, a path that is there picked, the Inspector's edits, saved and opened again, detached.

use drift_core::SweepId;

use super::*;

fn sweeps(h: &Harness<'_, DriftApp>) -> Vec<SweepId> {
    let doc = &h.state().drawing.editor.doc;
    doc.sweeps().map(|(id, _)| id).collect()
}

fn lines(h: &Harness<'_, DriftApp>, id: SweepId) -> usize {
    h.state().drawing.editor.sweep_curves(id).len()
}

/// A casing round a 800 × 2000 opening, clicked jamb, head, jamb.
fn casing(h: &mut Harness<'_, DriftApp>) -> SweepId {
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::W);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Sweep);
    for p in [(0.0, 0.0), (0.0, 2000.0), (800.0, 2000.0), (800.0, 0.0)] {
        click_world(h, DVec2::new(p.0, p.1));
    }
    h.key_press(Key::Enter);
    h.run();
    sweeps(h)[0]
}

#[test]
fn smoke_sweeps_casing_and_baseboard() {
    let Some(mut h) = harness() else { return };
    view(
        &mut h,
        DVec2::new(-900.0, -300.0),
        DVec2::new(3200.0, 2400.0),
    );
    let id = casing(&mut h);
    let per = lines(&h, id);
    assert_eq!((per - 4) % 3, 0, "three legs, two mitres, two caps");
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    assert!(h.query_by_label(&format!("Sweep {id}")).is_some());
    // Baseboard, from the bar's list, to the right of the opening and turned up a wall.
    // (The bar's: the Inspector has one too.)
    let shown = h.state().drawing.editor.doc.blocks().next().unwrap().1;
    let shown = shown.name.clone();
    h.get_all_by_value(&shown)
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .unwrap()
        .click();
    h.run();
    h.get_by_label_contains("Baseboard").click();
    h.run();
    for p in [(1100.0, 0.0), (2900.0, 0.0)] {
        click_world(&mut h, DVec2::new(p.0, p.1));
    }
    h.hover_at(screen(&h, DVec2::new(2900.0, 900.0)));
    h.run();
    save_png("drift_smoke_sweeps.png", &mut h);
    h.key_press(Key::Escape);
    h.run();
    let all = sweeps(&h);
    assert_eq!(all.len(), 2);
    let doc = &h.state().drawing.editor.doc;
    let board = doc.block(doc.sweep(all[1]).unwrap().profile).unwrap();
    assert!(board.name.starts_with("Baseboard"), "{}", board.name);
}

#[test]
fn smoke_sweeps_inspector_save_open_and_detach() {
    let Some(mut h) = harness() else { return };
    view(
        &mut h,
        DVec2::new(-900.0, -300.0),
        DVec2::new(3200.0, 2400.0),
    );
    let id = casing(&mut h);
    h.key_press(Key::S);
    h.run();
    h.state_mut().show_panel(Panel::Inspector);
    // A click on the outer jamb line picks that leg, and a double-click all of it.
    let at = {
        let ed = &h.state().drawing.editor;
        let mut left = f64::INFINITY;
        for c in ed.sweep_curves(id) {
            left = left.min(ed.doc.shape(c).unwrap().bounds().min.x);
        }
        DVec2::new(left, 900.0)
    };
    h.state_mut().drawing.editor.selection.clear();
    h.run();
    click_world(&mut h, at);
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.selected_sweeps(), [id].into());
    assert!(ed.selection.len() < ed.sweep_pick_set(id).len() / 2);
    save_png("drift_smoke_sweeps_leg.png", &mut h);
    let n = lines(&h, id);
    h.get_by_label("Miters").click();
    h.run();
    assert_eq!(lines(&h, id), n - 2);
    h.get_by_label("Cap at its end").click();
    h.run();
    assert_eq!(lines(&h, id), n - 3);
    h.get_by_label("Other side").click();
    h.run();
    let side = h.state().drawing.editor.doc.sweep(id).unwrap().side;
    assert_eq!(side, drift_core::Side::Right);
    save_png("drift_smoke_sweeps_inspector.png", &mut h);
    for _ in 0..3 {
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
        h.run();
    }
    assert_eq!(lines(&h, id), n);
    // Saved and opened again it is as it was, and still a sweep.
    let before = h.state().drawing.editor.doc.clone();
    let dir = scratch_dir("smoke-sweeps");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Trim.drift");
    h.state_mut().drawing.file.path = Some(path.clone());
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::S);
    h.run_steps(3);
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::N);
    h.run_steps(2);
    assert!(sweeps(&h).is_empty());
    h.state().files.open_path(&path);
    h.run_steps(3);
    let ed = &h.state().drawing.editor;
    assert!(ed.out.notice.is_none(), "nothing repaired");
    assert!(ed.doc.same_sketch(&before.sketch_copy()), "as it was");
    // Detached from the palette: plain lines.
    let id = sweeps(&h)[0];
    let set = h.state().drawing.editor.sweep_pick_set(id);
    h.state_mut().drawing.editor.selection = set;
    h.run_steps(2);
    palette(&mut h, "Detach sweep");
    assert!(sweeps(&h).is_empty());
    assert_eq!(h.state().drawing.editor.selection.len(), n);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn smoke_sweeps_picks_a_path_that_is_there() {
    let Some(mut h) = harness() else { return };
    view(
        &mut h,
        DVec2::new(-900.0, -300.0),
        DVec2::new(3200.0, 2400.0),
    );
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let p = [(0.0, 0.0), (0.0, 2000.0), (800.0, 2000.0), (800.0, 0.0)]
            .map(|p| ed.doc.add_point(DVec2::new(p.0, p.1)));
        for k in 0..3 {
            ed.doc.add_line(p[k], p[k + 1]).unwrap();
        }
        assert!(ed.commit("Opening"));
    }
    // The tool's key, twice more: arcs, then a path that is there.
    for _ in 0..3 {
        h.key_press_modifiers(EguiModifiers::SHIFT, Key::W);
        h.run();
    }
    assert!(h.state().drawing.editor.sweep_picks);
    click_world(&mut h, DVec2::new(0.0, 900.0));
    h.hover_at(screen(&h, DVec2::new(-300.0, 900.0)));
    h.run();
    save_png("drift_smoke_sweeps_pick.png", &mut h);
    click_world(&mut h, DVec2::new(-300.0, 900.0));
    let id = sweeps(&h)[0];
    let ed = &h.state().drawing.editor;
    let s = ed.doc.sweep(id).unwrap();
    assert_eq!((s.source.len(), s.own_path), (3, false));
    assert_eq!(ed.selected_sweeps(), [id].into());
    // Put down and taken up again, it draws.
    h.key_press(Key::S);
    h.run();
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::W);
    h.run();
    assert!(!h.state().drawing.editor.sweep_picks);
}

/// Square stock from the bar, its handles on it, resized in the Inspector; then a section of
/// one's own, drawn in place.
#[test]
fn smoke_sweeps_stock_handles_and_a_profile_drawn() {
    let Some(mut h) = harness() else { return };
    view(
        &mut h,
        DVec2::new(-900.0, -300.0),
        DVec2::new(3200.0, 2400.0),
    );
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::W);
    h.run();
    let shown = h
        .state()
        .drawing
        .editor
        .starter_name(drift_edit::trim_profiles::Starter::Casing);
    h.get_by_value(&shown).click();
    h.run();
    save_png("drift_smoke_sweeps_list.png", &mut h);
    h.get_by_label("Square stock").click();
    h.run();
    for p in [(0.0, 0.0), (0.0, 2000.0), (800.0, 2000.0), (800.0, 0.0)] {
        click_world(&mut h, DVec2::new(p.0, p.1));
    }
    h.key_press(Key::Enter);
    h.run();
    h.key_press(Key::S);
    h.run();
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    let id = sweeps(&h)[0];
    let left = |h: &Harness<'_, DriftApp>| {
        let ed = &h.state().drawing.editor;
        let shapes = ed
            .sweep_curves(id)
            .into_iter()
            .filter_map(|c| ed.doc.shape(c));
        shapes.fold(f64::INFINITY, |x, s| x.min(s.bounds().min.x))
    };
    let was = left(&h);
    assert!(h.query_by_label("Edit profile").is_some());
    save_png("drift_smoke_sweeps_handles.png", &mut h);
    // The left leg, by the handle at its middle.
    let leg = {
        let ed = &h.state().drawing.editor;
        let all = ed.trim_handles(1.0).into_iter();
        all.filter(|t| t.spot == drift_edit::trim_handles::TrimSpot::Leg)
            .min_by(|a, b| a.at.x.total_cmp(&b.at.x))
            .unwrap()
            .at
    };
    let (from, to) = (screen(&h, leg), screen(&h, leg - DVec2::new(300.0, -80.0)));
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    for k in 1..=4 {
        h.hover_at(from + (to - from) * (k as f32 / 4.0));
        h.run();
    }
    button(&h, to, false);
    h.run();
    assert!(
        (left(&h) - was + 300.0).abs() < 20.0,
        "{} from {was}",
        left(&h)
    );
    // A section of one's own.
    let camera = h.state().drawing.view.camera;
    let lines_were = lines(&h, id);
    let block = h.state_mut().drawing.editor.new_profile(&[id]).unwrap();
    assert_eq!(lines(&h, id), lines_were);
    h.run();
    h.get_by_label("Edit profile").click();
    h.run_steps(3);
    let edit = h.state().drawing.editor.block_edit.unwrap();
    assert_eq!(edit.block, block);
    assert!(
        h.state().drawing.view.camera.scale > 4.0 * camera.scale,
        "the view is on it"
    );
    save_png("drift_smoke_sweeps_profile.png", &mut h);
    h.key_press(Key::Escape);
    h.run_steps(3);
    let app = h.state();
    assert!(app.drawing.editor.block_edit.is_none());
    assert_eq!(app.drawing.editor.doc.instances().count(), 0);
    assert_eq!(app.drawing.view.camera.scale, camera.scale);
    assert_eq!(app.drawing.editor.selected_sweeps(), [id].into());
    // Undone, it is being edited again, in view.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run_steps(3);
    let app = h.state();
    assert!(app.drawing.editor.block_edit.is_some());
    assert!(app.drawing.view.camera.scale > 4.0 * camera.scale);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(h.state().drawing.view.camera.scale, camera.scale);
}
