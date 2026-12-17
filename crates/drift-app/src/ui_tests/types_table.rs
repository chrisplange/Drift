//! The types table (#607 slice 2, #610): a block's types typed over, reordered, pasted from a
//! spreadsheet, and every copy of a type picked or made of another.

use drift_edit::library;

use super::*;

/// The names of a block's types, in their order.
fn type_names(h: &Harness<'_, DriftApp>, block: drift_core::BlockId) -> Vec<String> {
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
}

/// The type a copy is of, by name.
fn type_of(h: &Harness<'_, DriftApp>, copy: drift_core::InstanceId) -> Option<String> {
    let ed = &h.state().drawing.editor;
    let i = ed.doc.instance(copy)?;
    let b = ed.doc.block(i.block)?;
    b.type_of(i.set).map(|t| b.sets[&t].name.clone())
}

/// Type over the cell called `label`, and press Enter.
fn type_over(h: &mut Harness<'_, DriftApp>, label: &str, text: &str) {
    h.get_by_label(label).click();
    h.run();
    h.run();
    type_text(h, text);
    h.key_press(Key::Enter);
    h.run();
    h.run();
}

#[test]
fn a_blocks_types_are_edited_pasted_and_replaced_in_the_table() {
    let Some(mut h) = harness() else { return };
    let queen = library::all()
        .iter()
        .find(|e| e.name == "Bed – Queen")
        .expect("a queen bed");
    let ed = &mut h.state_mut().drawing.editor;
    let block = ed.place_library(queen, DVec2::ZERO, 0.0, false);
    ed.place_library(queen, DVec2::new(4000.0, 0.0), 0.0, false);
    let copies: Vec<_> = ed.doc.instances().map(|(id, _)| id).collect();
    let width = |h: &Harness<'_, DriftApp>| {
        let b = h.state().drawing.editor.instance_bounds(copies[0]);
        b.max.x - b.min.x
    };
    // The picker's way in: Edit types… closes it and opens the table.
    h.state_mut().open_type_picker(egui::pos2(300.0, 200.0));
    h.run();
    h.run();
    h.get_by_label("Edit types…").click();
    h.run();
    h.run();
    assert!(!h.state().type_picker_open());
    assert!(h.state().types_table_open());
    let before = type_names(&h, block);
    assert!(h.query_by_label("Name of type King").is_some());

    // A value typed over: the type changes and its copies follow. While the cell has the
    // keyboard, the canvas outlines the copies it applies to.
    h.get_by_label("Width of type Queen").click();
    h.run();
    h.run();
    assert!(!h.state().types_table_outline().is_empty());
    save_png("drift_ui_types_table.png", &mut h);
    type_text(&mut h, "1600 mm");
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert!((width(&h) - 1600.0).abs() < 1e-6, "{}", width(&h));
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        Some("Edit type")
    );
    // A value the block can't take is refused, and said.
    type_over(&mut h, "Width of type Queen", "nonsense +");
    assert!((width(&h) - 1600.0).abs() < 1e-6);
    // A name typed over renames the type; Esc in a cell leaves it.
    type_over(&mut h, "Name of type Queen", "Queen EU");
    assert_eq!(type_of(&h, copies[0]).as_deref(), Some("Queen EU"));
    h.get_by_label("Name of type King").click();
    h.run();
    h.run();
    type_text(&mut h, "Nope");
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(
        h.state().types_table_open(),
        "Esc in a cell leaves the cell"
    );
    assert!(type_names(&h, block).contains(&"King".to_owned()));
    // Reordered.
    let at = |h: &Harness<'_, DriftApp>, name: &str| {
        type_names(h, block).iter().position(|n| n == name).unwrap()
    };
    let king = at(&h, "King");
    h.get_by_label("Move King up").click();
    h.run();
    h.run();
    assert_eq!(at(&h, "King"), king - 1);
    // Dragged by its grip: King goes to the top of the list.
    let from = h.get_by_label("Drag King to reorder").rect().center();
    let top = h
        .get_by_label(&format!("Drag {} to reorder", type_names(&h, block)[0]))
        .rect();
    let to = egui::pos2(from.x, top.top() + 2.0);
    h.event(Event::PointerMoved(from));
    h.run();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    h.run();
    h.event(Event::PointerMoved(egui::pos2(
        from.x,
        (from.y + to.y) / 2.0,
    )));
    h.run();
    h.event(Event::PointerMoved(to));
    h.run();
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.run();
    h.run();
    assert_eq!(at(&h, "King"), 0);
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        Some("Reorder types")
    );
    // Rows pasted from a spreadsheet: one updates a type, one is new; one undo step.
    h.event(Event::Paste(
        "Type\tWidth\r\nQueen EU\t1650 mm\r\nGuest\t1000 mm\r\n".into(),
    ));
    h.run();
    h.run();
    assert_eq!(type_names(&h, block).len(), before.len() + 1);
    assert!((width(&h) - 1650.0).abs() < 1e-6, "{}", width(&h));
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        Some("Paste types")
    );
    assert!(h.query_by_label("Added 1 type, updated 1 type").is_some());
    // Every copy of a type made of another, from its row's menu.
    h.get_by_label("Type options: Queen EU").click();
    h.run();
    h.run();
    h.get_by_label("Replace with…").click();
    h.run();
    h.run();
    save_png("drift_ui_types_table_replace.png", &mut h);
    assert_eq!(type_of(&h, copies[0]).as_deref(), Some("Queen EU"));
    h.get_by_label("Replace").click();
    h.run();
    h.run();
    let first = type_names(&h, block)[0].clone();
    for c in &copies {
        assert_eq!(type_of(&h, *c).as_deref(), Some(first.as_str()));
    }
    // And picked.
    h.state_mut().drawing.editor.selected_instances.clear();
    h.get_by_label(&format!("Type options: {first}")).click();
    h.run();
    h.run();
    h.get_by_label("Select its 2 copies").click();
    h.run();
    h.run();
    assert_eq!(h.state().drawing.editor.selected_instances.len(), 2);
    // A type no copy is of is deleted unasked; a new one is added.
    h.get_by_label("Type options: Guest").click();
    h.run();
    h.run();
    h.get_by_label("Delete…").click();
    h.run();
    h.run();
    assert!(!type_names(&h, block).contains(&"Guest".to_owned()));
    h.get_by_label("Add type").click();
    h.run();
    h.run();
    assert!(type_names(&h, block).contains(&"Type 1".to_owned()));
    // Esc closes the window, and leaves what is picked.
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(!h.state().types_table_open());
    assert_eq!(h.state().drawing.editor.selected_instances.len(), 2);
}

/// The type picker and the types table on big displays, to look at: `cargo test -p drift-app
/// --lib review_types_on_big_displays -- --ignored` writes
/// `target/tmp/drift_ui_types_<width>_{picker,table}.png`.
#[test]
#[ignore]
fn review_types_on_big_displays() {
    if !crate::test_gpu::available() {
        return;
    }
    for size in [[3440.0, 1440.0], [3840.0, 2160.0]] {
        let mut h = Harness::builder()
            .with_size(size)
            .wgpu_setup(crate::test_gpu::setup())
            .build_eframe(|cc| DriftApp::new(cc));
        h.run();
        let queen = library::all()
            .iter()
            .find(|e| e.name == "Bed – Queen")
            .expect("a queen bed");
        let ed = &mut h.state_mut().drawing.editor;
        let block = ed.place_library(queen, DVec2::ZERO, 0.0, false);
        ed.place_library(queen, DVec2::new(4000.0, 0.0), 0.0, false);
        h.state_mut().show_panel(Panel::Inspector);
        h.run();
        h.run();
        // The picker, from the chip beside the copy.
        h.get_by_label("Type of the picked copy: Bed – Two Pillows · Queen")
            .click();
        h.run();
        h.run();
        h.key_press(Key::ArrowDown);
        h.run();
        h.run();
        assert!(h.state().type_picker_open());
        // The row an arrow key lights is scrolled into the list, whole.
        let king = h.get_by_label("Type: King").rect();
        let below = h.get_by_label("Save as type…").rect();
        assert!(king.bottom() <= below.top(), "{king:?} {below:?}");
        save_png(&format!("drift_ui_types_{}_picker.png", size[0]), &mut h);
        h.key_press(Key::Escape);
        h.run();
        h.state_mut().open_types_table(block, None);
        h.run();
        h.run();
        h.get_by_label("Width of type Queen").click();
        h.run();
        h.run();
        save_png(&format!("drift_ui_types_{}_table.png", size[0]), &mut h);
    }
}

/// #607 slice 3: Min, Max and Step typed into the table's limit rows; a value outside them
/// is refused; Check types lists the types outside them and what can't be drawn.
#[test]
fn limits_are_typed_in_the_table_and_check_types_lists_problems() {
    let Some(mut h) = harness() else { return };
    let queen = library::all()
        .iter()
        .find(|e| e.name == "Bed – Queen")
        .expect("a queen bed");
    let ed = &mut h.state_mut().drawing.editor;
    let block = ed.place_library(queen, DVec2::ZERO, 0.0, false);
    let width = ed
        .doc
        .block(block)
        .and_then(|b| b.sketch.as_ref()?.variable_named("Width"))
        .expect("a width");
    h.state_mut().open_types_table(block, None);
    h.run();
    h.run();
    // A most below the king's width, and a least of nothing.
    type_over(&mut h, "Max of Width", "1700 mm");
    type_over(&mut h, "Min of Width", "0");
    let limits = h.state().drawing.editor.value_limits(block)[&width];
    assert_eq!(limits.max, Some(1700.0));
    assert_eq!(limits.min, Some(0.0));
    assert!(
        h.query_by_label_contains("outside the limits now")
            .is_some(),
        "the types outside are said"
    );
    // A value typed over the most is refused, naming it.
    type_over(&mut h, "Width of type Queen", "2000 mm");
    assert!(h.query_by_label_contains("above its most").is_some());
    h.get_by_label("Check types").click();
    h.run();
    h.run();
    save_png("drift_ui_check_types.png", &mut h);
    assert!(h.query_by_label_contains("Check types: Drew").is_some());
    assert!(
        h.query_by_label_contains("King  Width 1930.4 mm is above its most")
            .is_some(),
        "the king is listed"
    );
    assert!(h.query_by_label_contains("Width at its least").is_some());
    // Emptied, a limit is none.
    h.get_by_label("Max of Width").click();
    h.run();
    h.run();
    h.key_press(Key::Backspace);
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(
        h.state().drawing.editor.value_limits(block)[&width].max,
        None
    );
}
