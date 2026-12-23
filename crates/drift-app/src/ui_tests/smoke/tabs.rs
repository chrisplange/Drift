//! Several drawings open as tabs (#766): each keeps its own picks, undo history and camera;
//! a switch calls off what was half done; a save that finishes late lands on its own
//! drawing; closing a tab or the window asks about each drawing with unsaved changes.

use super::*;

/// A point added to the drawing in front, as one undo step.
fn add_point(h: &mut Harness<'_, DriftApp>, at: DVec2) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    ed.doc.add_point(at);
    ed.commit("Point");
}

/// A second drawing in a tab of its own (File → New), in front.
fn new_tab(h: &mut Harness<'_, DriftApp>) {
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::N);
    h.run_steps(2);
}

/// How many curves (not points) a drawing holds.
fn lines(doc: &drift_core::Document) -> usize {
    doc.iter().filter(|(_, e)| !e.kind.is_point()).count()
}

fn names(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let app = h.state();
    (0..app.drawing_count())
        .map(|i| app.tab(i).unwrap().file.name.clone())
        .collect()
}

#[test]
fn smoke_tabs_each_drawing_keeps_its_picks_undo_and_camera() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(60.0, 40.0));
    rectangle(&mut h, DVec2::ZERO, DVec2::new(40.0, 30.0), Fill::No);
    h.state_mut().drawing.editor.select_all();
    let picked = h.state().drawing.editor.selection.clone();
    let camera = h.state().drawing.view.camera;
    let steps = h.state().drawing.editor.history.recorded();
    assert!(!picked.is_empty() && steps > 0);
    // New: a tab of its own, since this drawing has something in it.
    new_tab(&mut h);
    let app = h.state();
    assert_eq!(app.drawing_count(), 2);
    assert_eq!(app.front, 1);
    assert!(app.drawing.editor.doc.is_empty());
    assert!(app.drawing.editor.selection.is_empty());
    assert_eq!(app.drawing.editor.history.recorded(), 0);
    // Something drawn and undone here touches only this drawing.
    add_point(&mut h, DVec2::new(5.0, 5.0));
    undo(&mut h);
    assert!(h.state().drawing.editor.doc.is_empty());
    // Ctrl+Tab: back to the first, as it was left.
    h.key_press_modifiers(EguiModifiers::CTRL, Key::Tab);
    h.run_steps(2);
    let app = h.state();
    assert_eq!(app.front, 0);
    assert_eq!(app.drawing.editor.selection, picked);
    assert_eq!(app.drawing.view.camera, camera);
    assert_eq!(app.drawing.editor.history.recorded(), steps);
    assert_eq!(lines(&app.drawing.editor.doc), 4);
    // And round again, wrapping at the end.
    h.key_press_modifiers(EguiModifiers::CTRL, Key::Tab);
    h.run_steps(2);
    assert_eq!(h.state().front, 1);
    h.key_press_modifiers(EguiModifiers::CTRL | EguiModifiers::SHIFT, Key::Tab);
    h.run_steps(2);
    assert_eq!(h.state().front, 0);
}

/// A new drawing nothing has been done to gives its place to the next one: no tab is left
/// behind for it.
#[test]
fn smoke_tabs_an_untouched_drawing_gives_its_place() {
    let Some(mut h) = harness() else { return };
    new_tab(&mut h);
    assert_eq!(h.state().drawing_count(), 1);
    h.state_mut().perform(crate::Pending::Example);
    h.run();
    assert_eq!(h.state().drawing_count(), 1);
    assert_eq!(names(&h), ["Mounting plate.drift"]);
    // The strip shows only once there is more than one drawing.
    assert!(h.query_by_label("New drawing").is_none());
    new_tab(&mut h);
    assert_eq!(names(&h), ["Mounting plate.drift", crate::UNTITLED]);
    assert!(h.query_by_label("New drawing").is_some());
}

/// A switch calls off a line half drawn: the tool in hand is Select again, and nothing of
/// the gesture is left in either drawing.
#[test]
fn smoke_tabs_a_switch_cancels_the_tool() {
    let Some(mut h) = harness() else { return };
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(60.0, 40.0));
    add_point(&mut h, DVec2::new(50.0, 30.0));
    new_tab(&mut h);
    view(&mut h, DVec2::new(-10.0, -10.0), DVec2::new(60.0, 40.0));
    h.state_mut().set_tool(ToolKind::Line);
    click_world(&mut h, DVec2::new(0.0, 0.0));
    assert!(h.state().tool.is_busy());
    h.state_mut().step_drawing(true);
    h.run();
    let app = h.state();
    assert_eq!(app.front, 0);
    assert_eq!(app.tool.kind(), ToolKind::Select);
    assert!(!app.tool.is_busy());
    assert!(!app.drawing.editor.doc.in_transaction());
    let left = app.tab(1).unwrap();
    assert!(!left.editor.doc.in_transaction());
    assert_eq!(lines(&left.editor.doc), 0, "no line left half drawn");
}

/// The tool preferences are the app's: they go with the front from drawing to drawing.
#[test]
fn smoke_tabs_tool_preferences_follow_the_front() {
    let Some(mut h) = harness() else { return };
    add_point(&mut h, DVec2::ZERO);
    new_tab(&mut h);
    h.state_mut().drawing.editor.prefs.auto_relations = false;
    h.state_mut().show_drawing(0);
    assert!(!h.state().drawing.editor.prefs.auto_relations);
    h.state_mut().drawing.editor.prefs.auto_relations = true;
    h.state_mut().show_drawing(1);
    assert!(h.state().drawing.editor.prefs.auto_relations);
}

/// Save As, then another drawing comes to the front before the file is written: the name,
/// the path and the clean mark go to the drawing that was saved (found in #308).
#[test]
fn smoke_tabs_a_late_save_lands_on_its_own_drawing() {
    let Some(mut h) = harness() else { return };
    add_point(&mut h, DVec2::ZERO);
    assert!(h.state().is_dirty());
    // (Save As's dialog is the system's: the test hands over what it would send.)
    h.state_mut().save();
    new_tab(&mut h);
    add_point(&mut h, DVec2::new(1.0, 1.0));
    let path = std::env::temp_dir()
        .join("drift-late-save")
        .join("First.drift");
    h.state().files.deliver(drift_platform::FileEvent::Saved {
        name: "First.drift".into(),
        path: Some(path.clone()),
    });
    h.run_steps(2);
    let app = h.state();
    assert_eq!(app.front, 1);
    assert_eq!(app.drawing.file.name, crate::UNTITLED);
    assert!(app.drawing.file.path.is_none());
    assert!(app.is_dirty(), "the drawing in front is still unsaved");
    let saved = app.tab(0).unwrap();
    assert_eq!(saved.file.name, "First.drift");
    assert_eq!(saved.file.path.as_deref(), Some(path.as_path()));
    assert!(!saved.is_dirty());
}

/// Closing a tab asks only about unsaved changes; the last drawing closed leaves a new one.
#[test]
fn smoke_tabs_closing_a_tab_asks_only_when_unsaved() {
    let Some(mut h) = harness() else { return };
    add_point(&mut h, DVec2::ZERO);
    h.state_mut().drawing.file.name = "First.drift".into();
    new_tab(&mut h);
    add_point(&mut h, DVec2::ZERO);
    let saved = h.state().drawing.editor.doc.revision();
    h.state_mut().drawing.file.clean_revision = Some(saved);
    h.state_mut().drawing.file.name = "Second.drift".into();
    h.run();
    // Ctrl+W on the saved one: gone, nothing asked.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::W);
    h.run_steps(2);
    assert!(h.state().pending.is_none());
    assert_eq!(names(&h), ["First.drift"]);
    // On the unsaved one: asked, and Cancel keeps it.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::W);
    h.run_steps(2);
    assert!(matches!(h.state().pending, Some(crate::Pending::Close(_))));
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(h.state().pending.is_none());
    assert_eq!(names(&h), ["First.drift"]);
    assert!(!h.state().drawing.editor.doc.is_empty());
    // "Don't save": closed, and a new, empty drawing is left.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::W);
    h.run_steps(2);
    h.get_by_label("Don't save").click();
    h.run_steps(2);
    let app = h.state();
    assert_eq!(names(&h), [crate::UNTITLED]);
    assert!(app.drawing.editor.doc.is_empty() && !app.is_dirty());
    assert!(!app.quit_confirmed);
}

/// A tab closed from the strip while another drawing is in front: that one stays in front.
#[test]
fn smoke_tabs_the_strip_switches_and_closes() {
    let Some(mut h) = harness() else { return };
    for name in ["First.drift", "Second.drift", "Third.drift"] {
        add_point(&mut h, DVec2::ZERO);
        let saved = h.state().drawing.editor.doc.revision();
        h.state_mut().drawing.file.clean_revision = Some(saved);
        h.state_mut().drawing.file.name = name.into();
        new_tab(&mut h);
    }
    assert_eq!(h.state().drawing_count(), 4);
    // A click on a tab brings its drawing to the front.
    h.get_by_label("Second.drift").click();
    h.run_steps(2);
    assert_eq!(h.state().front, 1);
    assert_eq!(h.state().drawing.file.name, "Second.drift");
    add_point(&mut h, DVec2::new(3.0, 3.0));
    h.run();
    save_png("drift_ui_drawing_tabs.png", &mut h);
    let saved = h.state().drawing.editor.doc.revision();
    h.state_mut().drawing.file.clean_revision = Some(saved);
    // A middle click closes a tab that isn't in front; the front stays.
    h.get_by_label("First.drift")
        .click_button(egui::PointerButton::Middle);
    h.run_steps(2);
    assert_eq!(names(&h), ["Second.drift", "Third.drift", crate::UNTITLED]);
    assert_eq!(h.state().front, 0);
    assert_eq!(h.state().drawing.file.name, "Second.drift");
    // Closing the one in front brings the next to the front.
    let front = h.state().drawing.id;
    h.state_mut().request(crate::Pending::Close(front));
    h.run();
    assert_eq!(names(&h), ["Third.drift", crate::UNTITLED]);
    assert_eq!(h.state().drawing.file.name, "Third.drift");
}

/// Closing the window asks about each drawing with unsaved changes in turn, in front; a
/// Cancel part-way calls all of it off, and the next time each is asked about again.
#[test]
fn smoke_tabs_quitting_asks_about_each_unsaved_drawing() {
    let Some(mut h) = harness() else { return };
    for name in ["First.drift", "Second.drift"] {
        add_point(&mut h, DVec2::ZERO);
        h.state_mut().drawing.file.name = name.into();
        new_tab(&mut h);
    }
    // (The third has nothing unsaved, and is in front.)
    assert_eq!(h.state().front, 2);
    h.state_mut().request(crate::Pending::Quit);
    h.run_steps(2);
    assert_eq!(h.state().pending, Some(crate::Pending::Quit));
    assert_eq!(h.state().drawing.file.name, "First.drift");
    h.get_by_label("Don't save").click();
    h.run_steps(2);
    assert_eq!(h.state().pending, Some(crate::Pending::Quit));
    assert_eq!(h.state().drawing.file.name, "Second.drift");
    assert!(!h.state().quit_confirmed);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(h.state().pending.is_none() && !h.state().quit_confirmed);
    assert_eq!(h.state().drawing_count(), 3, "nothing was closed");
    // Again: the first is asked about again, not passed over.
    h.state_mut().request(crate::Pending::Quit);
    h.run_steps(2);
    assert_eq!(h.state().drawing.file.name, "First.drift");
    h.get_by_label("Don't save").click();
    h.run_steps(2);
    h.get_by_label("Don't save").click();
    h.run_steps(2);
    assert!(h.state().quit_confirmed);
}

/// Save in the question on closing the window: once that drawing's file is written, the
/// next unsaved drawing is asked about.
#[test]
fn smoke_tabs_saving_on_quit_goes_on_to_the_next_drawing() {
    let Some(mut h) = harness() else { return };
    for name in ["First.drift", "Second.drift"] {
        add_point(&mut h, DVec2::ZERO);
        h.state_mut().drawing.file.name = name.into();
        new_tab(&mut h);
    }
    h.state_mut().request(crate::Pending::Quit);
    h.run_steps(2);
    h.get_by_label("Save").click();
    h.run_steps(2);
    h.state().files.deliver(drift_platform::FileEvent::Saved {
        name: "First.drift".into(),
        path: None,
    });
    h.run_steps(2);
    let app = h.state();
    assert!(!app.tab(0).unwrap().is_dirty());
    assert_eq!(app.pending, Some(crate::Pending::Quit));
    assert_eq!(app.drawing.file.name, "Second.drift");
    assert!(!app.quit_confirmed);
    // The save dialog closed without a file: nothing closes.
    h.get_by_label("Save").click();
    h.run_steps(2);
    h.state()
        .files
        .deliver(drift_platform::FileEvent::Cancelled);
    h.run_steps(2);
    assert!(h.state().pending.is_none() && !h.state().quit_confirmed);
    assert!(h.state().after_save.is_none());
}

/// A file that is open already comes to the front instead of opening twice.
#[test]
fn smoke_tabs_a_file_already_open_comes_to_the_front() {
    let Some(mut h) = harness() else { return };
    let mut doc = drift_core::Document::new();
    doc.add_point(DVec2::ZERO);
    let text = drift_io::save(&doc, &Default::default());
    let file = temp_file("tabs-open-twice", "Plan.drift", text.as_bytes());
    h.state_mut().open_file(file.clone());
    h.run_steps(3);
    new_tab(&mut h);
    assert_eq!(h.state().front, 1);
    h.state_mut().open_file(file.clone());
    h.run_steps(3);
    assert_eq!(h.state().drawing_count(), 2);
    assert_eq!(h.state().front, 0);
    assert!(status(&h).contains("already open"), "{}", status(&h));
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}
