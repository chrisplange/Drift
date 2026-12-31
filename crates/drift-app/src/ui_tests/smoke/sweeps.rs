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
    // A click on the outer jamb line picks it whole.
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
    assert_eq!(h.state().drawing.editor.selected_sweeps(), [id].into());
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
