//! The library's parametric families in the app (#610): a size's tile places a copy of the
//! family's block showing that type, the Blocks panel lists the block's types, and the
//! Inspector shows a copy's type and switches it.

use drift_core::blocks::AS_DRAWN;
use drift_edit::library::{self, Category};

use super::*;

/// The picked copy's type by name, and whether the copy changes it with values of its own.
fn shown_type(h: &Harness<'_, DriftApp>) -> Option<(String, bool)> {
    let t = h.state().drawing.editor.copy_type()?;
    t.id.is_some().then_some((t.name, t.own))
}

#[test]
fn a_library_size_is_placed_listed_and_switched_as_a_type() {
    let Some(mut h) = harness() else { return };
    // (An imperial drawing: the panel shows the families' US sizes.)
    h.state_mut()
        .drawing
        .editor
        .doc
        .set_units(drift_core::Units::architectural());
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
    // Space steps to the block's next type, round through no type to the first again.
    let placing = |h: &Harness<'_, DriftApp>| -> Option<String> {
        let ed = &h.state().drawing.editor;
        let b = ed.doc.block(ed.place_block?)?;
        b.sets.get(&ed.place_set).map(|s| s.name.clone())
    };
    h.key_press(Key::Space);
    h.run();
    assert_eq!(placing(&h).as_deref(), Some("California King"));
    // (Past the metric sizes, which come after the drawing's own.)
    for _ in 0..4 {
        h.key_press(Key::Space);
        h.run();
        assert!(placing(&h).is_some_and(|n| n.ends_with(" cm")));
    }
    h.key_press(Key::Space);
    h.run();
    assert_eq!(h.state().drawing.editor.place_set, AS_DRAWN);
    h.key_press(Key::Space);
    h.run();
    assert_eq!(placing(&h).as_deref(), Some("Full"));
    assert_eq!(h.state().tool.kind(), ToolKind::Block);
    // The block's own row places the type it was last placed as.
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("Bed – Two Pillows").click();
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Block);
    assert_eq!(placing(&h).as_deref(), Some("Full"));
    h.key_press(Key::Escape);
    h.run();
    // The copy, picked: the Inspector's Type field shows Queen, and opens the picker.
    h.state_mut().drawing.editor.selected_instances = [copies[0].0].into();
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    assert_eq!(shown_type(&h), Some(("Queen".into(), false)));
    // The chip beside the copy on the canvas says the same.
    assert!(
        h.query_by_label("Type of the picked copy: Bed – Two Pillows · Queen")
            .is_some()
    );
    h.get_by_label("Queen").click();
    h.run();
    h.run();
    assert!(h.state().type_picker_open());
    for name in ["Full", "Queen", "King", "California King"] {
        assert!(
            h.query_by_label(&format!("Type: {name}")).is_some(),
            "{name} isn't a row"
        );
    }
    assert!(h.query_by_label("Type: No type").is_some());
    // The queen's row is lit: nothing would change. The next row down is the king: the
    // copy shows as one on the canvas, and Enter makes it one.
    assert!(h.state().type_picker_preview().is_empty());
    h.key_press(Key::ArrowDown);
    h.run();
    h.run();
    assert!(!h.state().type_picker_preview().is_empty());
    assert_eq!(shown_type(&h), Some(("Queen".into(), false)));
    save_png("drift_ui_type_picker.png", &mut h);
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(!h.state().type_picker_open());
    assert!(h.state().type_picker_preview().is_empty());
    assert_eq!(shown_type(&h), Some(("King".into(), false)));
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        Some("Change type")
    );
    let width = |h: &Harness<'_, DriftApp>| {
        let b = h.state().drawing.editor.instance_bounds(copies[0].0);
        (b.max.x - b.min.x) / library::INCH
    };
    assert!((width(&h) - 76.0).abs() < 1e-6, "{}", width(&h));
    // Esc leaves the copy as it is; the search narrows the rows by name or value.
    h.get_by_label("King").click();
    h.run();
    h.run();
    type_text(&mut h, "calif");
    h.run();
    h.run();
    assert!(h.query_by_label("Type: California King").is_some());
    assert!(h.query_by_label("Type: Queen").is_none());
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(!h.state().type_picker_open());
    assert_eq!(shown_type(&h), Some(("King".into(), false)));
    // A width of its own: the copy is still a king, changed; its row reverts it.
    let ed = &mut h.state_mut().drawing.editor;
    let var = ed
        .copy_values()
        .into_iter()
        .find(|v| v.name == "Width")
        .expect("Width");
    ed.set_copy_value(var.variable, "70 in").unwrap();
    h.run();
    h.run();
    assert_eq!(shown_type(&h), Some(("King".into(), true)));
    assert!((width(&h) - 70.0).abs() < 1e-6, "{}", width(&h));
    save_png("drift_ui_library_types.png", &mut h);
    h.get_by_label("Revert Width").click();
    h.run();
    h.run();
    assert_eq!(shown_type(&h), Some(("King".into(), false)));
    // Its own values saved as a new type, which the copy is then of.
    h.state_mut()
        .drawing
        .editor
        .set_copy_value(var.variable, "70 in")
        .unwrap();
    h.run();
    h.get_by_label("King · changed").click();
    h.run();
    h.run();
    save_png("drift_ui_type_picker_changed.png", &mut h);
    assert!(h.query_by_label("Update King").is_some());
    h.get_by_label("Save as type…").click();
    h.run();
    h.run();
    type_text(&mut h, "Narrow King");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(!h.state().type_picker_open());
    assert_eq!(shown_type(&h), Some(("Narrow King".into(), false)));
    let types = |h: &Harness<'_, DriftApp>| -> Vec<String> {
        h.state()
            .drawing
            .editor
            .doc
            .block(block)
            .unwrap()
            .types()
            .into_iter()
            .map(|(_, t)| t.name.clone())
            .collect()
    };
    assert_eq!(types(&h).len(), 9);
    // Renamed from its row's menu.
    h.get_by_label("Narrow King").click();
    h.run();
    h.run();
    h.get_by_label("Type options: Narrow King").click();
    h.run();
    h.run();
    h.get_by_label("Rename…").click();
    h.run();
    h.run();
    type_text(&mut h, "Slim");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!(types(&h).contains(&"Slim".to_owned()), "{:?}", types(&h));
    assert!(
        h.state().type_picker_open(),
        "renaming keeps the picker open"
    );
    // Deleted: it is in use, so the picker asks what its copy becomes.
    h.get_by_label("Type options: Slim").click();
    h.run();
    h.run();
    h.get_by_label("Delete…").click();
    h.run();
    h.run();
    assert_eq!(types(&h).len(), 9, "a type in use isn't deleted unasked");
    save_png("drift_ui_type_picker_delete.png", &mut h);
    h.get_by_label("Delete type").click();
    h.run();
    h.run();
    assert_eq!(types(&h).len(), 8);
    assert!(!types(&h).contains(&"Slim".to_owned()));
    // Its copy became what the picker offered: the block's first other type.
    assert_eq!(shown_type(&h), Some(("Full".into(), false)));
    assert!((width(&h) - 54.0).abs() < 1e-6, "{}", width(&h));
}
