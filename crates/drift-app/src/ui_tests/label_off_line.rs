//! A dimension's value dragged off its line, as in Revit (#780): the label moves alone and
//! stays where it is dropped, with a leader back to the line; near the line it goes back on;
//! dragging the dimension line moves the line, and the moved label with it.

use drift_core::{ConstraintId, DVec2};

use super::*;

/// A horizontal line 60 mm long, its length dimension placed above it, nothing picked.
fn dimensioned_line(h: &mut Harness<'_, DriftApp>) -> ConstraintId {
    h.state_mut().grid_snap = false;
    let id = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let a = ed.doc.add_point(DVec2::new(-30.0, 0.0));
        let b = ed.doc.add_point(DVec2::new(30.0, 0.0));
        let _ = ed.doc.add_line(a, b).unwrap();
        let id = ed
            .doc
            .add_constraint(drift_core::Constraint::Distance { a, b, value: 60.0 })
            .unwrap();
        ed.commit("Setup");
        id
    };
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
        min: DVec2::new(-60.0, -40.0),
        max: DVec2::new(60.0, 40.0),
    });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
    id
}

/// Press at `from`, move through a point on the way, release at `to`.
fn drag(h: &mut Harness<'_, DriftApp>, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    h.hover_at(from + (to - from) * 0.3);
    h.run();
    h.hover_at(to);
    h.run();
    button(h, to, false);
    h.run();
}

fn line_y(dim: &crate::annotations::DimLayout) -> f32 {
    match &dim.shape {
        crate::annotations::DimShape::Linear { d, .. } => d[0].y,
        _ => panic!("not linear"),
    }
}

#[test]
fn a_label_dragged_off_its_line_stays_with_a_leader_and_comes_back_on_near_it() {
    let Some(mut h) = harness() else { return };
    let id = dimensioned_line(&mut h);
    let dim = first_dimension(&h);
    let y = line_y(&dim);

    // Pulled well clear (down past the line it measures): it stays where it was dropped, the
    // dimension line where it was.
    let from = dim.text_rect.center();
    let to = from + egui::vec2(70.0, 90.0);
    drag(&mut h, from, to);
    let doc = &h.state().drawing.editor.doc;
    let spot = doc.label_spot(id).expect("off its line");
    assert!(spot.leader, "with a leader");
    let moved = first_dimension(&h);
    assert!((line_y(&moved) - y).abs() < 0.5, "the line didn't move");
    assert!(
        moved.text_rect.center().distance(to) < 3.0,
        "{:?}",
        moved.text_rect
    );
    assert_eq!(moved.off_line, Some(true));
    save_png("drift_ui_label_off_line.png", &mut h);

    // One undo step.
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::Z);
    h.run();
    assert!(h.state().drawing.editor.doc.label_spot(id).is_none());
    h.key_press_modifiers(EguiModifiers::COMMAND | EguiModifiers::SHIFT, Key::Z);
    h.run();
    assert!(h.state().drawing.editor.doc.label_spot(id).is_some());

    // Dragging the dimension line moves the line, and the label goes with it.
    let line = first_dimension(&h);
    let on = egui::pos2(
        match &line.shape {
            crate::annotations::DimShape::Linear { d, .. } => d[0].x + 8.0,
            _ => panic!("not linear"),
        },
        line_y(&line),
    );
    let label_before = line.text_rect.center();
    drag(&mut h, on, on + egui::vec2(0.0, -30.0));
    let after = first_dimension(&h);
    assert!(
        (line_y(&after) - (y - 30.0)).abs() < 2.0,
        "line at {}",
        line_y(&after)
    );
    assert!(
        (after.text_rect.center().y - (label_before.y - 30.0)).abs() < 2.0,
        "the label followed the line"
    );
    assert!(h.state().drawing.editor.doc.label_spot(id).is_some());

    // Dragged back close to its line, it goes on it.
    let dim = first_dimension(&h);
    let near = egui::pos2(dim.text_rect.center().x - 40.0, line_y(&dim) + 3.0);
    drag(&mut h, dim.text_rect.center(), near);
    assert!(h.state().drawing.editor.doc.label_spot(id).is_none());
    assert_eq!(first_dimension(&h).off_line, None);
}
