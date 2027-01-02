//! Trim in the running app (#1013): one run of it picked, dragged, put on a layer, copied to
//! another drawing, lined up and deleted with the pointer and the keys; a profile drawn with
//! other drawings open and saved on the way; and trim a view on a sheet leaves out.

use drift_core::{Bounds, Shape, SweepId, View, Viewport};
use drift_edit::trim_handles::TrimSpot;

use super::sheet_annotations::{on_paper, secondary_click};
use super::*;

fn v(x: f64, y: f64) -> DVec2 {
    DVec2::new(x, y)
}

/// The app looking at an elevation, with a casing drawn round an opening 800 × 2000.
fn cased() -> Option<(Harness<'static, DriftApp>, SweepId)> {
    let mut h = harness()?;
    h.state_mut().grid_snap = false;
    look(&mut h, v(-900.0, -300.0), v(3200.0, 2400.0));
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::W);
    h.run();
    for p in [(0.0, 0.0), (0.0, 2000.0), (800.0, 2000.0), (800.0, 0.0)] {
        click_world(&mut h, v(p.0, p.1));
    }
    h.key_press(Key::Enter);
    h.run();
    h.key_press(Key::S);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    let id = sweeps(&h)[0];
    Some((h, id))
}

fn look(h: &mut Harness<'_, DriftApp>, min: DVec2, max: DVec2) {
    h.state_mut().drawing.view.fit_target = Some(Bounds { min, max });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
}

fn sweeps(h: &Harness<'_, DriftApp>) -> Vec<SweepId> {
    let doc = &h.state().drawing.editor.doc;
    doc.sweeps().map(|(id, _)| id).collect()
}

fn bounds(h: &Harness<'_, DriftApp>, id: SweepId) -> Bounds {
    let ed = &h.state().drawing.editor;
    let shapes = ed
        .sweep_curves(id)
        .into_iter()
        .filter_map(|c| ed.doc.shape(c));
    shapes.fold(Bounds::EMPTY, |b, s| b.union(s.bounds()))
}

fn picked(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.selection.len()
}

/// Made as it would be made now.
fn sound(h: &Harness<'_, DriftApp>) {
    let mut doc = h.state().drawing.editor.doc.clone();
    let r = drift_geom::sweeps::regenerate(&mut doc);
    assert_eq!((r.rebuilt, r.created, r.deleted), (0, 0, 0));
}

#[test]
fn a_run_is_picked_dragged_called_off_lined_up_and_deleted() {
    let Some((mut h, id)) = cased() else { return };
    let was = bounds(&h, id);
    // Beside a relation's symbol, which is clicked itself.
    click_world(&mut h, v(was.min.x, 500.0));
    let run = picked(&h);
    assert!(run > 0 && run < h.state().drawing.editor.sweep_pick_set(id).len() / 2);
    // By the handle at its middle, and Escape before letting go.
    let handle = |h: &Harness<'_, DriftApp>, spot: TrimSpot| {
        let ed = &h.state().drawing.editor;
        let of = ed.trim_handles(10.0).into_iter().filter(|t| t.spot == spot);
        of.min_by(|a, b| a.at.x.total_cmp(&b.at.x)).unwrap().at
    };
    let doc = h.state().drawing.editor.doc.clone();
    let (from, to) = (handle(&h, TrimSpot::Leg), v(-400.0, 1100.0));
    let (a, b) = (screen(&h, from), screen(&h, to));
    h.hover_at(a);
    h.run();
    save_png("drift_ui_trim_handle_lit.png", &mut h);
    button(&h, a, true);
    h.run();
    for k in 1..=4 {
        h.hover_at(a + (b - a) * (k as f32 / 4.0));
        h.run();
    }
    assert!(bounds(&h, id).min.x < was.min.x - 200.0);
    let p = h.state().drawing.view.pointer.unwrap();
    let said = h.state().tool.measurement(&p).unwrap();
    assert!(!said.contains("locked"), "{said}");
    assert!(!h.state().tool.hint().contains("locked"));
    save_png("drift_ui_trim_dragged.png", &mut h);
    h.key_press(Key::Escape);
    h.run();
    button(&h, b, false);
    h.run();
    assert!(h.state().drawing.editor.doc == doc, "as it was");
    assert_eq!(picked(&h), run);
    // Again, let go; then undone from the keys in the middle of another.
    drag_world(&mut h, from, to);
    let moved = bounds(&h, id);
    assert!(moved.min.x < was.min.x - 200.0 && (moved.max.x - was.max.x).abs() < 1e-6);
    sound(&h);
    let from = screen(&h, handle(&h, TrimSpot::Leg));
    h.hover_at(from);
    h.run();
    button(&h, from, true);
    h.run();
    h.hover_at(from + egui::vec2(-60.0, 0.0));
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    button(&h, from + egui::vec2(-60.0, 0.0), false);
    h.run();
    sound(&h);
    while h.state().drawing.editor.doc != doc {
        assert!(h.state().drawing.editor.history.recorded() > 0);
        h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
        h.run();
        if h.state().drawing.editor.doc.sweeps().next().is_none() {
            panic!("undone past the drag");
        }
    }
    // Align: a line that stays, then the run.
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let p = [v(-500.0, 0.0), v(-500.0, 1500.0)].map(|p| ed.doc.add_point(p));
        ed.doc.add_line(p[0], p[1]).unwrap();
        assert!(ed.commit("Line"));
    }
    h.key_press(Key::Escape);
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::A);
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Align);
    click_world(&mut h, v(-500.0, 500.0));
    let at = screen(&h, v(was.min.x, 500.0));
    h.hover_at(at);
    h.run();
    save_png("drift_ui_trim_align.png", &mut h);
    click_world(&mut h, v(was.min.x, 500.0));
    assert!((bounds(&h, id).min.x + 500.0).abs() < 1e-6);
    sound(&h);
    // The head, deleted: two jambs are left.
    h.key_press(Key::S);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    click_world(&mut h, v(600.0, was.max.y));
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(sweeps(&h).len(), 2);
    sound(&h);
    save_png("drift_ui_trim_head_gone.png", &mut h);
}

#[test]
fn the_pointer_over_trim_shows_what_a_drag_would_do() {
    let Some((mut h, id)) = cased() else { return };
    let x = bounds(&h, id).min.x;
    click_world(&mut h, v(x, 500.0));
    let all = h.state().drawing.editor.trim_handles(10.0);
    for t in all {
        let at = screen(&h, t.at);
        h.hover_at(at);
        h.run();
        let icon = h.output().platform_output.cursor_icon;
        let want = match (t.spot, t.along) {
            (TrimSpot::Leg, _) => egui::CursorIcon::ResizeHorizontal,
            (TrimSpot::End, Some(_)) => egui::CursorIcon::ResizeVertical,
            _ => egui::CursorIcon::Move,
        };
        assert_eq!(icon, want, "{t:?}");
    }
}

#[test]
fn a_run_goes_to_a_layer_from_the_inspector_and_to_another_drawing_by_copy_and_paste() {
    let Some((mut h, id)) = cased() else { return };
    let start = h.state().drawing.editor.doc.current_layer();
    let layer = h.state_mut().drawing.editor.add_layer("Millwork");
    h.state_mut().drawing.editor.set_current_layer(start);
    h.state_mut().show_panel(Panel::Inspector);
    let x = bounds(&h, id).min.x;
    click_world(&mut h, v(x, 500.0));
    let run = h.state().drawing.editor.selection.clone();
    h.run();
    // The Inspector's Layer row: the lowest list of that value.
    h.get_all_by_value("Layer 1")
        .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .unwrap()
        .click();
    h.run();
    h.get_all_by_label("Millwork").last().unwrap().click();
    h.run();
    let ed = &h.state().drawing.editor;
    for c in ed.sweep_pick_set(id) {
        assert_eq!(ed.doc.get(c).unwrap().layer == layer, run.contains(&c));
    }
    assert_eq!(ed.selection, run);
    save_png("drift_ui_trim_layer.png", &mut h);
    h.event(Event::Copy);
    h.run();
    let copied = h.state().clipboard.clone().expect("copied");
    let copied = drift_io::save(&copied, &Default::default());
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::N);
    h.run_steps(3);
    assert_eq!(h.state().drawing_count(), 2);
    look(&mut h, v(-900.0, -300.0), v(3200.0, 2400.0));
    h.hover_at(screen(&h, v(500.0, 1000.0)));
    h.run();
    h.event(Event::Paste(copied));
    // (A few frames to ease into place; then it is still.)
    h.run_steps(8);
    h.run();
    save_png("drift_ui_trim_pasted.png", &mut h);
    let all = sweeps(&h);
    assert!(!all.is_empty(), "trim there too");
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.selection, ed.sweep_pick_set(all[0]), "picked as trim");
    let doc = &ed.doc;
    assert_eq!(doc.sweep(all[0]).unwrap().source.len(), 1);
    assert!(doc.layers().any(|(_, l)| l.name == "Millwork"));
    sound(&h);
}

#[test]
fn a_profile_is_drawn_with_the_tools_while_tabs_change_and_the_drawing_is_saved() {
    let Some((mut h, id)) = cased() else { return };
    h.state_mut().show_panel(Panel::Inspector);
    let was = bounds(&h, id);
    click_world(&mut h, v(was.min.x, 500.0));
    let run = h.state().drawing.editor.selection.clone();
    let camera = h.state().drawing.view.camera;
    let shown = {
        let doc = &h.state().drawing.editor.doc;
        doc.block(doc.sweep(id).unwrap().profile)
            .unwrap()
            .name
            .clone()
    };
    h.run();
    h.get_by_value(&shown).click();
    h.run();
    h.get_by_label("Draw your own…").click();
    h.run_steps(3);
    let place = h
        .state()
        .drawing
        .editor
        .profile_place()
        .expect("a section open");
    // All of it goes, and another is drawn, with the keys and the pointer.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    h.key_press(Key::Delete);
    h.run();
    assert!(h.state().drawing.editor.block_edit.is_some(), "still open");
    h.key_press(Key::L);
    h.run();
    let at = place.min;
    for p in [
        v(0.0, 0.0),
        v(0.0, 12.0),
        v(50.0, 18.0),
        v(50.0, 0.0),
        v(0.0, 0.0),
    ] {
        click_world(&mut h, at + p);
    }
    h.key_press(Key::Escape);
    h.run();
    save_png("drift_ui_trim_own_profile.png", &mut h);
    // Another drawing and back: still being drawn, and still in view.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::N);
    h.run_steps(3);
    assert!(h.state().drawing.editor.block_edit.is_none());
    h.key_press_modifiers(EguiModifiers::CTRL, Key::Tab);
    h.run_steps(3);
    assert_eq!(h.state().front, 0);
    assert!(h.state().drawing.editor.block_edit.is_some());
    assert!(h.state().drawing.view.camera.scale > 4.0 * camera.scale);
    // Saved now, the file has the new section, and no copy of it beside the drawing.
    let dir = scratch_dir("trim-own-profile");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Trim.drift");
    h.state_mut().drawing.file.path = Some(path.clone());
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::S);
    h.run_steps(3);
    let text = std::fs::read_to_string(&path).expect("saved");
    let (saved, _) = drift_io::load(&text).expect("opens");
    assert_eq!(saved.instances().count(), 0);
    let section = |doc: &drift_core::Document| {
        let b = doc.block(doc.sweep(id).unwrap().profile).unwrap();
        b.items
            .iter()
            .filter(|i| matches!(i.shape, Shape::Line { .. }))
            .count()
    };
    assert_eq!(section(&saved), 4);
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
    assert_eq!(files.len(), 1, "nothing for Blender beside it: {files:?}");
    while h.state().tool.kind() != ToolKind::Select {
        h.key_press(Key::S);
        h.run();
    }
    for _ in 0..4 {
        if h.state().drawing.editor.block_edit.is_some() {
            h.key_press(Key::Escape);
            h.run_steps(2);
        }
    }
    let app = h.state();
    assert!(app.drawing.editor.block_edit.is_none());
    assert_eq!(app.drawing.editor.doc.instances().count(), 0);
    assert_eq!(app.drawing.view.camera.scale, camera.scale);
    assert_eq!(section(&app.drawing.editor.doc), 4);
    assert_eq!(app.drawing.editor.selection.is_empty(), run.is_empty());
    let wide = bounds(&h, id);
    assert!((wide.min.x + 50.0).abs() < 1e-3, "{wide:?}");
    sound(&h);
    save_png("drift_ui_trim_own_done.png", &mut h);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn trim_hidden_in_a_view_on_a_sheet_goes_from_the_page_and_stays_gone() {
    let Some((mut h, id)) = cased() else { return };
    let sheet = {
        let doc = &mut h.state_mut().drawing.editor.doc;
        let crop = Bounds {
            min: v(-500.0, -200.0),
            max: v(1500.0, 2400.0),
        };
        let view = doc.add_view(View::new("Elevation", crop, 20.0));
        let mut s = drift_core::Sheet::new("A-201");
        s.title_block = drift_core::TitleBlock::None;
        s.viewports.push(Viewport::new(view, v(200.0, 150.0)));
        doc.add_sheet(s)
    };
    h.state_mut().show_sheet(Some(sheet));
    h.run_steps(3);
    let lines = |h: &Harness<'_, DriftApp>| {
        let cache = h.state().drawing.preview_cache.as_ref();
        let page = &cache.expect("the page").2;
        let line =
            |i: &&drift_draft::page::Item| matches!(i.prim, drift_draft::page::Prim::Line(..));
        page.items.iter().filter(line).count()
    };
    let all = lines(&h);
    save_png("drift_ui_trim_sheet.png", &mut h);
    let at = {
        let doc = &h.state().drawing.editor.doc;
        let view = doc.placed_views(doc.sheet(sheet).unwrap()).remove(0);
        on_paper(&h, view.to_paper(v(bounds(&h, id).min.x, 500.0)))
    };
    secondary_click(&mut h, at);
    h.get_by_label("Hide in this view").click();
    h.run_steps(3);
    let made = h.state().drawing.editor.sweep_curves(id).len();
    assert!(all - lines(&h) >= made, "{all} then {}", lines(&h));
    let hidden = lines(&h);
    save_png("drift_ui_trim_sheet_hidden.png", &mut h);
    // A run deleted in the model: what is left stays hidden on the page.
    h.state_mut().show_sheet(None);
    h.run_steps(2);
    let top = bounds(&h, id).max.y;
    click_world(&mut h, v(600.0, top));
    assert!(picked(&h) > 0);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(sweeps(&h).len(), 2);
    h.state_mut().show_sheet(Some(sheet));
    h.run_steps(3);
    assert_eq!(lines(&h), hidden);
}
