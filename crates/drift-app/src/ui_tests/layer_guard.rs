//! Drawing onto a locked or hidden layer (#692): the tool doesn't start, the status bar
//! names the layer and why, and a click on the message opens the layer.

use drift_core::LayerId;

use super::*;

/// The app with the current layer "Furniture", locked and/or hidden as asked.
fn on_closed_layer(locked: bool, visible: bool) -> Option<(Harness<'static, DriftApp>, LayerId)> {
    let mut h = harness()?;
    h.state_mut().grid_snap = false;
    let id = {
        let ed = &mut h.state_mut().drawing.editor;
        let id = ed.add_layer("Furniture");
        ed.set_current_layer(id);
        let mut layer = ed.doc.layer(id).cloned().unwrap();
        layer.locked = locked;
        layer.visible = visible;
        ed.update_layer(id, layer);
        id
    };
    h.run();
    Some((h, id))
}

fn points(h: &Harness<'_, DriftApp>) -> usize {
    count(h, |k| matches!(k, EntityKind::Point { .. }))
}

fn status(h: &Harness<'_, DriftApp>) -> String {
    h.state()
        .status
        .as_ref()
        .map_or_else(String::new, |s| s.text.clone())
}

/// Two clicks of the Line tool on a locked layer draw nothing, and say why.
#[test]
fn a_locked_layer_is_not_drawn_on() {
    let Some((mut h, _)) = on_closed_layer(true, true) else {
        return;
    };
    h.get_by_label("Line").click();
    h.run();
    click_world(&mut h, DVec2::new(0.0, 0.0));
    click_world(&mut h, DVec2::new(30.0, 0.0));
    assert_eq!(lines(&h), 0);
    assert!(!h.state().tool.is_busy(), "the tool didn't start");
    let s = status(&h);
    assert!(s.contains("“Furniture” is locked"), "{s}");
}

/// A hidden layer and the Point tool: nothing is added.
#[test]
fn a_hidden_layer_is_not_drawn_on() {
    let Some((mut h, _)) = on_closed_layer(false, false) else {
        return;
    };
    h.state_mut().set_tool(drift_edit::tools::ToolKind::Point);
    h.run();
    let before = points(&h);
    click_world(&mut h, DVec2::new(10.0, 10.0));
    assert_eq!(points(&h), before);
    let s = status(&h);
    assert!(s.contains("“Furniture” is hidden"), "{s}");
}

/// A click on the message unlocks and shows the layer (one undo step); the next click draws
/// on it.
#[test]
fn the_message_opens_the_layer() {
    let Some((mut h, id)) = on_closed_layer(true, false) else {
        return;
    };
    h.state_mut().set_tool(drift_edit::tools::ToolKind::Point);
    h.run();
    click_world(&mut h, DVec2::new(10.0, 10.0));
    h.run();
    h.get_by_label("Open the layer (locked or hidden layer message)")
        .click();
    h.run();
    let layer = h.state().drawing.editor.doc.layer(id).cloned().unwrap();
    assert!(!layer.locked && layer.visible, "{layer:?}");
    let before = points(&h);
    click_world(&mut h, DVec2::new(10.0, 10.0));
    assert_eq!(points(&h), before + 1);
    let s = status(&h);
    assert!(!s.contains("nothing is drawn"), "{s}");
}
