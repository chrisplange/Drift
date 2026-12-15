//! How far the arrow keys nudge (#693): a set distance (1 mm metric, 1/16" imperial, or your
//! own), ten of it with Shift, or the grid step.

use drift_core::EntityId;

use super::*;
use crate::app::nudge::Nudge;

/// A 20 mm line from the origin, picked.
fn picked_line() -> Option<(Harness<'static, DriftApp>, EntityId)> {
    let mut h = harness()?;
    let line = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let a = ed.doc.add_point(DVec2::ZERO);
        let b = ed.doc.add_point(DVec2::new(20.0, 0.0));
        let line = ed.doc.add_line(a, b).unwrap();
        ed.commit("Line");
        ed.selection.insert(line);
        line
    };
    h.run();
    Some((h, line))
}

fn start(h: &Harness<'_, DriftApp>, line: EntityId) -> DVec2 {
    h.state()
        .drawing
        .editor
        .doc
        .shape(line)
        .expect("the line")
        .bounds()
        .min
}

#[test]
fn arrows_nudge_by_the_set_distance_and_shift_by_ten() {
    let Some((mut h, line)) = picked_line() else {
        return;
    };
    h.state_mut().nudge_text = "2.5 mm".into();
    let was = start(&h, line);
    h.key_press(Key::ArrowRight);
    h.run();
    assert!((start(&h, line) - was - DVec2::new(2.5, 0.0)).length() < 1e-9);
    h.key_press_modifiers(EguiModifiers::SHIFT, Key::ArrowUp);
    h.run();
    assert!((start(&h, line) - was - DVec2::new(2.5, 25.0)).length() < 1e-9);
}

#[test]
fn the_default_distance_the_grid_step_and_the_saved_form() {
    let Some((mut h, _)) = picked_line() else {
        return;
    };
    let app = h.state_mut();
    assert_eq!(app.nudge, Nudge::Distance);
    assert!(
        (app.nudge_step() - 1.0).abs() < 1e-9,
        "1 mm in a metric drawing"
    );
    assert!((app.nudge_length("1/16\"").unwrap() - 25.4 / 16.0).abs() < 1e-9);
    // Grid step: the old way.
    app.nudge = Nudge::Grid;
    let minor = app.grid().minor;
    assert!((app.nudge_step() - minor).abs() < 1e-12);
    // Saved and read back.
    app.set_nudge_pref("grid");
    assert_eq!(app.nudge_pref(), "grid");
    app.set_nudge_pref("1/8\"");
    assert_eq!(
        (app.nudge, app.nudge_pref()),
        (Nudge::Distance, "1/8\"".to_owned())
    );
}
