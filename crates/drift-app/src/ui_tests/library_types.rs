//! The library's parametric families in the app (#610): a size's tile places a copy of the
//! family's block showing that type, the Blocks panel lists the block's types, and the
//! Inspector shows a copy's type and switches it.

use drift_core::blocks::AS_DRAWN;
use drift_edit::library::{self, Category};

use super::*;

/// The picked copy's type, by name (None: values of its own).
fn shown_type(h: &Harness<'_, DriftApp>) -> Option<String> {
    let t = h.state().drawing.editor.copy_types()?;
    let current = t.current?;
    t.types
        .iter()
        .find(|(id, _)| *id == current)
        .map(|(_, n)| n.clone())
}

#[test]
fn a_library_size_is_placed_listed_and_switched_as_a_type() {
    let Some(mut h) = harness() else { return };
    h.state_mut().show_panel(Panel::Blocks);
    h.state_mut().library_category = Some(Category::Furniture);
    h.run();
    // The queen's tile: the family's block is added, and the tool places queens.
    h.get_by_label("Bed – Queen").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Block);
    let ed = &h.state().drawing.editor;
    let block = ed.place_block.expect("a block to place");
    let bed = ed.doc.block(block).expect("the block").clone();
    assert_eq!(bed.name, "Bed – Two Pillows");
    assert_eq!(ed.doc.blocks().count(), 1);
    let queen = ed.place_set;
    assert_eq!(bed.sets[&queen].name, "Queen");
    click_world(&mut h, DVec2::ZERO);
    let copies: Vec<_> = h
        .state()
        .drawing
        .editor
        .doc
        .instances()
        .map(|(id, i)| (id, *i))
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].1.set, queen);
    // The block's row in the panel lists its types; one of them picked places that type.
    h.run();
    for name in ["Full", "Queen", "King", "California King"] {
        assert!(
            h.query_by_label(&format!("Bed – Two Pillows – {name}"))
                .is_some(),
            "{name} isn't listed"
        );
    }
    h.get_by_label("Bed – Two Pillows – King").click();
    h.run();
    let ed = &h.state().drawing.editor;
    assert_eq!(ed.place_block, Some(block));
    assert_eq!(bed.sets[&ed.place_set].name, "King");
    save_png("drift_ui_library_types_panel.png", &mut h);
    // The block's own row places it as drawn.
    h.get_by_label("Bed – Two Pillows").click();
    h.run();
    assert_eq!(h.state().drawing.editor.place_set, AS_DRAWN);
    h.key_press(Key::Escape);
    h.run();
    // The copy, picked: the Inspector's Type row shows Queen.
    h.state_mut().drawing.editor.selected_instances = [copies[0].0].into();
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    assert_eq!(shown_type(&h).as_deref(), Some("Queen"));
    let row = h.get_by_label("Type").rect();
    let combo = h
        .query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::ComboBox))
        .find(|n| (n.rect().center().y - row.center().y).abs() < 6.0)
        .expect("the Type row's menu")
        .rect()
        .center();
    for pressed in [true, false] {
        button(&h, combo, pressed);
        h.run();
    }
    h.run();
    h.get_by_label("King").click();
    h.run();
    assert_eq!(shown_type(&h).as_deref(), Some("King"));
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        Some("Change type")
    );
    let width = |h: &Harness<'_, DriftApp>| {
        let b = h.state().drawing.editor.instance_bounds(copies[0].0);
        (b.max.x - b.min.x) / library::INCH
    };
    assert!((width(&h) - 76.0).abs() < 1e-6, "{}", width(&h));
    // A width of its own: the copy is of no type (the row says Custom).
    let ed = &mut h.state_mut().drawing.editor;
    let var = ed
        .copy_values()
        .into_iter()
        .find(|v| v.name == "Width")
        .expect("Width");
    ed.set_copy_value(var.variable, "70 in").unwrap();
    h.run();
    h.run();
    assert_eq!(shown_type(&h), None);
    assert!((width(&h) - 70.0).abs() < 1e-6, "{}", width(&h));
    save_png("drift_ui_library_types.png", &mut h);
}
