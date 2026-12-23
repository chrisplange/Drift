//! Yes/no values of a block (#820): "Shown in copies" for picked curves, and the box a
//! picked copy's Inspector has for each.

use drift_core::{EntityId, Kind};
use egui::accesskit::Role;

use super::*;

/// A cabinet door with a knob, drawn: the door's lines and the knob.
fn door(h: &mut Harness<'_, DriftApp>) -> (Vec<EntityId>, EntityId) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let p = [(0.0, 0.0), (600.0, 0.0), (600.0, 400.0), (0.0, 400.0)]
        .map(|(x, y)| ed.doc.add_point(DVec2::new(x, y)));
    let lines = (0..4)
        .map(|i| ed.doc.add_line(p[i], p[(i + 1) % 4]).unwrap())
        .collect();
    let c = ed.doc.add_point(DVec2::new(500.0, 200.0));
    let knob = ed.doc.add_circle(c, 30.0).unwrap();
    ed.commit("Door");
    (lines, knob)
}

fn knobs(h: &Harness<'_, DriftApp>, copy: drift_core::InstanceId) -> usize {
    h.state()
        .drawing
        .editor
        .doc
        .instance_shown(copy)
        .iter()
        .filter(|i| matches!(i.shape, drift_core::Shape::Circle { .. }))
        .count()
}

#[test]
fn a_knob_is_shown_by_a_value_and_unticked_on_one_copy() {
    let Some(mut h) = harness() else { return };
    let (lines, knob) = door(&mut h);
    // With no yes/no value in the drawing, plain curves say nothing about blocks.
    h.state_mut().drawing.editor.selection = [knob].into();
    h.run();
    h.run();
    assert!(h.query_by_label("New value").is_none());
    // One made (as the Parameters tab makes it): the picked knob can be shown by it.
    h.state_mut()
        .drawing
        .editor
        .add_variable("Knob", "yes", Kind::YesNo)
        .unwrap();
    h.run();
    h.run();
    assert!(h.query_by_label("New value").is_some());
    // (The combo box on the Shown row.)
    let row = h.get_by_label("Shown").rect().center().y;
    h.get_all_by_role(Role::ComboBox)
        .find(|c| (c.rect().center().y - row).abs() < 12.0)
        .expect("the Shown menu")
        .click();
    h.run();
    h.run();
    h.get_by_label("When Knob").click();
    h.run();
    h.run();
    let ed = &h.state().drawing.editor;
    let value = ed.doc.variable_named("Knob").unwrap();
    assert_eq!(
        ed.doc.get(knob).unwrap().shown,
        Some(drift_core::ShownWhen {
            variable: value,
            is: true
        })
    );
    assert_eq!(ed.history.undo_label(), Some("Shown when"));
    save_png("drift_ui_shown_in_copies.png", &mut h);

    // The block, and a second copy: its Inspector has a box for Knob, ticked.
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection = lines.iter().copied().chain([knob]).collect();
    let first = ed.make_block("Door").unwrap();
    let block = ed.doc.instance(first).unwrap().block;
    ed.place_instance(block, DVec2::new(1500.0, 0.0), 0.0, false);
    let second = *ed.selected_instances.iter().next().unwrap();
    h.run();
    h.run();
    assert_eq!((knobs(&h, first), knobs(&h, second)), (1, 1));
    h.get_by_role_and_label(Role::CheckBox, "Knob").click();
    h.run();
    h.run();
    assert_eq!((knobs(&h, first), knobs(&h, second)), (1, 0));
    save_png("drift_ui_yes_no_value.png", &mut h);
    // Its own choice: Reset takes it back to the block's.
    h.get_by_role_and_label(Role::Button, "Reset").click();
    h.run();
    h.run();
    assert_eq!(knobs(&h, second), 1);
    // Both picked, one ticked and one not: a click ticks both.
    h.get_by_role_and_label(Role::CheckBox, "Knob").click();
    h.run();
    h.run();
    assert_eq!(knobs(&h, second), 0);
    h.state_mut().drawing.editor.selected_instances = [first, second].into();
    h.run();
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Knob").click();
    h.run();
    h.run();
    assert_eq!((knobs(&h, first), knobs(&h, second)), (1, 1));
}
