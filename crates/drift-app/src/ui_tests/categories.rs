//! The drawing's categories (#1020): the window that lists them, and a copy's Category row.

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::{Queryable, by};

use super::*;

fn names(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let doc = &h.state().drawing.editor.doc;
    doc.categories().map(|(_, c)| c.name.clone()).collect()
}

fn piece(family: &str) -> &'static drift_edit::library::Entry {
    let all = drift_edit::library::all().iter();
    all.filter(|e| e.family == family)
        .next()
        .expect("the piece")
}

/// A bed and a wall cabinet from the library, and the Categories window open.
fn listed() -> Option<Harness<'static, DriftApp>> {
    let mut h = harness()?;
    let ed = &mut h.state_mut().drawing.editor;
    ed.place_library(piece("Bed"), DVec2::ZERO, 0.0, false);
    ed.place_library(piece("Wall Cabinet"), DVec2::new(3000.0, 0.0), 0.0, false);
    ed.selected_instances.clear();
    h.state_mut().open_categories();
    h.run();
    Some(h)
}

/// The window's text fields, top to bottom then left to right.
fn fields(h: &Harness<'_, DriftApp>) -> Vec<egui::Rect> {
    let mut all: Vec<egui::Rect> = h
        .query_all(by().role(Role::TextInput))
        .map(|n| n.rect())
        .collect();
    all.sort_by(|a, b| {
        (a.top(), a.left())
            .partial_cmp(&(b.top(), b.left()))
            .unwrap()
    });
    all
}

/// Type `text` over what the field at `at` holds, and press Enter.
fn type_at(h: &mut Harness<'_, DriftApp>, at: egui::Rect, text: &str) {
    let field = h
        .query_all(by().role(Role::TextInput))
        .find(|n| n.rect() == at)
        .expect("the field");
    field.focus();
    h.run();
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::A);
    h.run();
    h.key_press(Key::Delete);
    h.run();
    if !text.is_empty() {
        h.event(egui::Event::Text(text.into()));
        h.run();
    }
    h.key_press(Key::Enter);
    h.run();
    h.run();
}

/// The window lists the drawing's categories with what is of each, and a category is added,
/// renamed, given a height and deleted there, each one undo step.
#[test]
fn the_categories_window_lists_and_edits_them() {
    let Some(mut h) = listed() else { return };
    assert_eq!(names(&h), ["Casework", "Furniture"]);
    assert!(h.query_all_by_label("Categories").count() > 0);
    assert_eq!(h.query_all_by_label("1 block, 1 copy").count(), 2);
    save_png("drift_ui_categories_window.png", &mut h);
    let steps = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.history.undo_depth();
    let start = steps(&h);

    // A row has a name, a bottom and a height; the last field is the new category's name.
    let all = fields(&h);
    assert_eq!(all.len(), 2 * 3 + 1, "{all:?}");
    type_at(&mut h, all[6], "Equipment");
    assert_eq!(names(&h), ["Casework", "Furniture", "Equipment"]);
    assert_eq!(steps(&h), start + 1);
    assert!(h.query_by_label("No blocks").is_some());

    // Renamed, and given a height: 1400 up from 700 off the floor.
    let all = fields(&h);
    type_at(&mut h, all[6], "Machines");
    assert_eq!(names(&h)[2], "Machines");
    let all = fields(&h);
    type_at(&mut h, all[8], "1400");
    let all = fields(&h);
    type_at(&mut h, all[7], "700");
    let doc = &h.state().drawing.editor.doc;
    let id = doc.category_called("Machines").unwrap();
    let high = doc.category(id).unwrap().height.unwrap();
    assert_eq!((high.bottom, high.top()), (700.0, 2100.0));
    assert_eq!(steps(&h), start + 4);

    // What can't be a height is said, and changes nothing.
    let all = fields(&h);
    type_at(&mut h, all[8], "-5");
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.category(id).unwrap().height, Some(high));
    assert_eq!(steps(&h), start + 4);

    // Those no block is of go together.
    h.get_by_label("Delete unused").click();
    h.run();
    assert_eq!(names(&h), ["Casework", "Furniture"]);
    assert_eq!(steps(&h), start + 5);
    for _ in 0..5 {
        h.state_mut().drawing.editor.undo();
    }
    assert_eq!(names(&h), ["Casework", "Furniture"]);
    assert_eq!(steps(&h), start);
}

/// A picked copy's Inspector says what its block is.
#[test]
fn a_picked_copy_says_its_category() {
    let Some(mut h) = harness() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    ed.place_library(piece("Bed"), DVec2::ZERO, 0.0, false);
    ed.selected_instances = ed.doc.instances().map(|(id, _)| id).collect();
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    save_png("drift_ui_category_row.png", &mut h);
    let block = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        let (_, b) = doc.blocks().next().expect("the bed's block");
        b.category
            .and_then(|c| doc.category(c))
            .map(|c| c.name.clone())
    };
    assert_eq!(block(&h).as_deref(), Some("Furniture"));
    // Its menu is beside the Category label: None takes the block's category away.
    let row = h.get_by_label("Category").rect();
    let menu = h
        .query_all(by().role(Role::ComboBox))
        .find(|n| (n.rect().center().y - row.center().y).abs() < 8.0)
        .expect("the Category menu");
    menu.click();
    h.run();
    h.get_by_label("None").click();
    h.run();
    h.run();
    assert_eq!(block(&h), None);
    h.state_mut().drawing.editor.undo();
    assert_eq!(block(&h).as_deref(), Some("Furniture"), "one undo step");
}
