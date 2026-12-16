//! The Scale command from the rail: a typed factor, and the pointer against the 100% ring.

use drift_core::EntityId;

use super::*;

/// A 20 × 10 box of lines from the origin, picked: its corner points.
fn picked_box(h: &mut Harness<'_, DriftApp>) -> [EntityId; 4] {
    let v = DVec2::new;
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let c = [v(0.0, 0.0), v(20.0, 0.0), v(20.0, 10.0), v(0.0, 10.0)].map(|p| ed.doc.add_point(p));
    let l = [0, 1, 2, 3].map(|i| ed.doc.add_line(c[i], c[(i + 1) % 4]).unwrap());
    ed.commit("Box");
    ed.selection = l.into_iter().collect();
    c
}

fn size(h: &Harness<'_, DriftApp>, c: &[EntityId; 4]) -> DVec2 {
    let doc = &h.state().drawing.editor.doc;
    doc.point(c[2]).unwrap() - doc.point(c[0]).unwrap()
}

fn click_scale(h: &mut Harness<'_, DriftApp>) {
    h.get_all_by_label("Scale")
        .find(|n| n.rect().left() < 100.0)
        .expect("Scale on the rail")
        .click();
    h.run();
}

#[test]
fn scale_from_the_rail_by_a_typed_factor_or_the_pointer() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    h.state_mut().grid_snap = false;
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
        min: v(-40.0, -40.0),
        max: v(60.0, 50.0),
    });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
    let c = picked_box(&mut h);
    h.run();
    // From the rail, then 2 typed and Enter: twice the size about the middle (10, 5).
    click_scale(&mut h);
    assert!(h.state().tool.is_modal(), "Scale began");
    type_text(&mut h, "2");
    h.key_press(Key::Enter);
    h.run();
    assert!(!h.state().tool.is_modal());
    assert!(
        size(&h, &c).distance(v(40.0, 20.0)) < 1e-6,
        "{:?}",
        size(&h, &c)
    );
    h.state_mut().undo();
    h.run();
    assert!(size(&h, &c).distance(v(20.0, 10.0)) < 1e-6);
    // The pointer: back on the canvas from the rail, where it comes is 100% (nothing
    // jumps); half as far from the middle is 50%; a click places it.
    click_scale(&mut h);
    let first = v(10.0, 5.0) + v(20.0, 0.0);
    h.hover_at(screen(&h, first));
    h.run();
    assert!(
        size(&h, &c).distance(v(20.0, 10.0)) < 1e-6,
        "no jump: {:?}",
        size(&h, &c)
    );
    let half = v(10.0, 5.0) + v(10.0, 0.0);
    h.hover_at(screen(&h, half));
    h.run();
    save_png("drift_ui_scale.png", &mut h);
    button(&h, screen(&h, half), true);
    h.run();
    button(&h, screen(&h, half), false);
    h.run();
    assert!(!h.state().tool.is_modal());
    let s = size(&h, &c);
    assert!(s.distance(v(10.0, 5.0)) < 0.05, "about 50%: {s:?}");
}

#[test]
fn s_scales_picked_geometry_and_with_nothing_picked_is_select() {
    let Some(mut h) = harness() else { return };
    let v = DVec2::new;
    h.state_mut().grid_snap = false;
    h.state_mut().drawing.view.fit_target = Some(drift_core::Bounds {
        min: v(-40.0, -40.0),
        max: v(60.0, 50.0),
    });
    h.run();
    h.state_mut().drawing.view.fit_target = None;
    h.run();
    let c = picked_box(&mut h);
    h.hover_at(screen(&h, v(30.0, 30.0)));
    h.run();
    // S with the box picked: a scale, as R turns it.
    h.key_press(Key::S);
    h.run();
    assert!(h.state().tool.is_modal(), "S began a scale");
    assert!(!h.state().drawing.editor.prefs.select_lasso, "not Lasso");
    // S again mid-scale does nothing more.
    h.key_press(Key::S);
    h.run();
    assert!(h.state().tool.is_modal());
    type_text(&mut h, "0.5");
    h.key_press(Key::Enter);
    h.run();
    assert!(!h.state().tool.is_modal());
    assert!(
        size(&h, &c).distance(v(10.0, 5.0)) < 1e-6,
        "{:?}",
        size(&h, &c)
    );
    // Nothing picked: S is Select, and S again Lasso.
    h.state_mut().drawing.editor.selection.clear();
    h.run();
    h.key_press(Key::S);
    h.run();
    assert!(!h.state().tool.is_modal());
    assert!(
        h.state().drawing.editor.prefs.select_lasso,
        "S again: Lasso"
    );
    h.key_press(Key::S);
    h.run();
    assert!(!h.state().drawing.editor.prefs.select_lasso);
}
