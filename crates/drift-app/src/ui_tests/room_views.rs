//! A room's elevations drawn from its plan, by hand: asked for, drawn on, and followed.

use super::*;

fn fit(h: &mut Harness<'_, DriftApp>) {
    let bounds = h.state().fit_bounds();
    h.state_mut().drawing.view.fit_target = Some(bounds);
    h.run();
    h.run();
}

/// A closed room, 4 by 3 m inside, with a window whose sill isn't said, and named.
fn open(h: &mut Harness<'_, DriftApp>) {
    let script = "room kitchen 4 m x 3 m at 0,0 walls 150 fixed\n\
                  window win 1200 in kitchen.north centred\n";
    let mut s = crate::agent::Session::new();
    let out = s.call("run_script", &serde_json::json!({ "script": script }));
    assert!(!out.is_error, "{}", out.json);
    let app = h.state_mut();
    app.room_views = true;
    app.drawing.editor = drift_edit::editor::Editor::new(s.editor.doc.clone());
    let ed = &mut app.drawing.editor;
    let room = ed.add_room_at(DVec2::new(2000.0, 1500.0), false).unwrap();
    ed.selected_room = Some(room);
    fit(h);
}

#[test]
fn a_rooms_elevations_are_drawn_from_the_inspector_and_follow_the_plan() {
    let Some(mut h) = harness_sized(1600.0, 900.0) else {
        return;
    };
    open(&mut h);
    h.get_by_label("Draw elevations").click();
    h.run();
    // The heights are asked for first, with what is usual to start from.
    assert!(h.query_by_label("How high is it?").is_some());
    save_png("room_views_ask.png", &mut h);
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().drawing.editor.doc.views().count(), 4);
    let steps = h.state().drawing.editor.history.undo_depth();
    fit(&mut h);
    save_png("room_views_made.png", &mut h);
    // (Until what it said has faded.)
    h.run_steps(60);
    // A click on the window in its elevation picks the window.
    let ed = &h.state().drawing.editor;
    let window = ed.doc.openings().next().unwrap().0;
    let (_, m) = ed.doc.models().next().unwrap();
    let line = m
        .curves()
        .filter_map(|c| c.id)
        .find(|id| ed.drawn_from(*id) == Some(drift_edit::room_views::Thing::Opening(window)));
    let middle = ed.doc.shape(line.unwrap()).unwrap().bounds().center();
    click_world(&mut h, middle);
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.selected_openings(), [window].into());
    h.run_steps(60);
    save_png("room_views_window.png", &mut h);
    // Its sill typed there: the elevation is that already, in the one step.
    let at = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        doc.shape(line.unwrap()).unwrap().bounds()
    };
    let was = at(&h);
    h.state_mut()
        .drawing
        .editor
        .set_opening_sill(&[window], "1100")
        .unwrap();
    h.run();
    assert!(at(&h).max.y > was.max.y + 1.0 || at(&h).min.y > was.min.y + 1.0);
    assert_eq!(h.state().drawing.editor.history.undo_depth(), steps + 1);
    h.state_mut().drawing.editor.undo();
    h.run();
    assert_eq!(at(&h), was);
    assert!(
        h.state().drawing.editor.history.can_redo(),
        "nothing was done after the undo"
    );
}

#[test]
fn the_button_is_there_only_once_it_is_turned_on() {
    let Some(mut h) = harness() else { return };
    open(&mut h);
    assert!(h.query_by_label("Draw elevations").is_some());
    h.state_mut().room_views = false;
    h.run();
    assert!(h.query_by_label("Draw elevations").is_none());
}
