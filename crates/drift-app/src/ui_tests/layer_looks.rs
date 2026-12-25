//! How a view has a layer look, set in its Inspector.

use drift_core::{LayerId, LayerLook, LineWeight};
use egui::accesskit::Role;

use super::sheet_annotations::{V, click, depth, on_paper, on_sheet};
use super::*;
use crate::sheet_notes::tests::Plan;

fn looks(h: &Harness<'_, DriftApp>, p: &Plan) -> Vec<(LayerId, LayerLook)> {
    let view = placed(h, p.sheet).remove(0);
    view.layer_looks.into_iter().collect()
}

/// The menu on the row labelled `row`, opened, and `item` chosen from it.
pub(super) fn choose(h: &mut Harness<'_, DriftApp>, row: &str, item: &str) {
    let label = h.query_all_by_label(row).last().expect("the row").rect();
    let menu = h
        .query_all(egui_kittest::kittest::by().role(Role::ComboBox))
        .map(|n| n.rect())
        .find(|r| (r.center().y - label.center().y).abs() < 8.0 && r.left() > label.left())
        .unwrap_or_else(|| panic!("the menu of {row}"));
    click(h, menu.center());
    let at = h
        .query_all_by_label(item)
        .map(|n| n.rect().center())
        .filter(|at| !menu.contains(*at))
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap_or_else(|| panic!("{item}"));
    click(h, at);
    h.run();
}

#[test]
fn a_views_layer_gets_a_weight_of_its_own() {
    let Some((mut h, p)) = on_sheet() else {
        return;
    };
    let at = on_paper(&h, V(200.0, 175.0));
    click(&mut h, at);
    h.run();
    let layer = {
        let doc = &h.state().drawing.editor.doc;
        let used = doc.iter().map(|(_, e)| e.layer).next().unwrap();
        (used, doc.layer(used).unwrap().name.clone())
    };
    let width = |h: &Harness<'_, DriftApp>| {
        let page = &h
            .state()
            .drawing
            .preview_cache
            .as_ref()
            .expect("the page")
            .2;
        let on = page.items.iter().find(|i| i.layer == layer.1);
        on.expect("the line").pen.width
    };
    let (was, steps) = (width(&h), depth(&h));
    choose(&mut h, "Layer looks", &layer.1);
    // Opened, it sets nothing yet, and makes no step.
    assert!(looks(&h, &p).is_empty());
    assert_eq!(depth(&h), steps);
    choose(&mut h, "Weight", &LineWeight(35).label());
    let set = looks(&h, &p);
    assert_eq!(set.len(), 1);
    assert_eq!((set[0].0, set[0].1.weight), (layer.0, Some(LineWeight(35))));
    assert_eq!(depth(&h), steps + 1, "one undo step");
    h.run();
    assert_eq!(width(&h), 0.35);
    assert_ne!(was, 0.35);
    assert_eq!(
        h.state()
            .drawing
            .editor
            .doc
            .layer(layer.0)
            .unwrap()
            .weight
            .mm(),
        was
    );
    // (The layer's, above the view's own under On this sheet.)
    let ticks = h.query_all_by_role_and_label(Role::CheckBox, "Halftone");
    let ticks = ticks.map(|n| n.rect().center());
    let at = ticks.min_by(|a, b| a.y.total_cmp(&b.y)).expect("Halftone");
    click(&mut h, at);
    h.run();
    h.run();
    assert!(looks(&h, &p)[0].1.halftone);
    save_png("drift_ui_layer_looks.png", &mut h);
    // Reset, it is as the layer is again.
    h.get_by_label("Reset").click();
    h.run();
    h.run();
    assert!(looks(&h, &p).is_empty());
    assert_eq!(width(&h), was);
    // Fills and text have switches beside the others.
    h.get_by_role_and_label(Role::CheckBox, "Fills").click();
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Text").click();
    h.run();
    let view = placed(&h, p.sheet).remove(0);
    assert_eq!((view.fills, view.texts), (false, false));
}
