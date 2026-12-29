//! The library in the Blocks panel, and its parametric families in the app (#610): a size
//! picked on a block's tile places a copy of the block showing that type, Space steps through the block's types while placing,
//! and the Inspector shows a copy's type and switches it.

use drift_core::blocks::AS_DRAWN;
use drift_edit::library::{self, Category};
use egui::accesskit::Role;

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
    // The queen, from the bed's tile: the family's block is added, and the tool places queens.
    place_type(&mut h, "Bed – Two Pillows", "Queen");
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
    // Still placing queens. Space steps to the block's next type, round through no type to
    // the first again.
    h.run();
    assert_eq!(h.state().drawing.editor.place_block, Some(block));
    let placing = |h: &Harness<'_, DriftApp>| -> Option<String> {
        let ed = &h.state().drawing.editor;
        let b = ed.doc.block(ed.place_block?)?;
        b.sets.get(&ed.place_set).map(|s| s.name.clone())
    };
    assert_eq!(placing(&h).as_deref(), Some("Queen"));
    for name in ["King", "California King"] {
        h.key_press(Key::Space);
        h.run();
        assert_eq!(placing(&h).as_deref(), Some(name));
    }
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

/// A right-click while placing a block ends the placement, as Esc does: nothing is placed,
/// and the Select tool is in hand.
#[test]
fn a_right_click_ends_placing_a_block() {
    let Some(mut h) = harness() else { return };
    let queen = library::all()
        .iter()
        .find(|e| e.name == "Bed – Queen")
        .expect("a queen bed");
    let (block, set) = h.state_mut().drawing.editor.library_type(queen);
    h.state_mut().start_placing_type(block, set);
    h.run();
    click_world(&mut h, DVec2::ZERO);
    assert_eq!(h.state().tool.kind(), ToolKind::Block);
    assert_eq!(h.state().drawing.editor.doc.instances().count(), 1);
    let at = screen(&h, DVec2::new(40.0, 30.0));
    h.hover_at(at);
    h.run();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: EguiModifiers::NONE,
        });
        h.run();
    }
    h.run();
    assert_eq!(h.state().tool.kind(), ToolKind::Select);
    assert_eq!(h.state().drawing.editor.doc.instances().count(), 1);
    // (And no menu opened for it.)
    assert!(!egui::Popup::is_any_open(&h.ctx));
}

/// A copy's length value steps by an inch as its field is dragged sideways (here the desk's
/// Overhang, which tucks its task chair under the top), and the whole drag is one undo step.
#[test]
fn dragging_a_value_steps_it_by_an_inch() {
    let Some(mut h) = harness() else { return };
    h.state_mut()
        .drawing
        .editor
        .doc
        .set_units(drift_core::Units::architectural());
    let desk = library::all()
        .iter()
        .find(|e| e.block.name == "Desk – Task Chair")
        .expect("the desk");
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.place_library(desk, DVec2::ZERO, 0.0, false);
        let copy = ed.doc.instances().next().map(|(id, _)| id).unwrap();
        ed.selected_instances = [copy].into();
    }
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    let overhang = |h: &Harness<'_, DriftApp>| {
        h.state()
            .drawing
            .editor
            .copy_values()
            .into_iter()
            .find(|v| v.name == "Overhang")
            .and_then(|v| v.value)
            .expect("Overhang")
    };
    assert!(overhang(&h).abs() < 1e-9);
    let depth = h.state().drawing.editor.history.undo_depth();
    // (The field, right of its label.)
    let label = h.get_by_label("Overhang").rect();
    let at = egui::pos2(
        label.left() + crate::theme::LABEL_WIDTH + 30.0,
        label.center().y,
    );
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    h.run();
    // A few steps' worth, a few points at a time (past the drag's dead zone).
    for k in 1..=8 {
        h.event(Event::PointerMoved(at + egui::vec2(3.0 * k as f32, 0.0)));
        h.run();
    }
    button(&h, at + egui::vec2(24.0, 0.0), false);
    h.run();
    // Whole inches, more than none.
    let inches = overhang(&h) / 25.4;
    assert!(
        inches >= 1.0 && (inches - inches.round()).abs() < 1e-6,
        "{inches}"
    );
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    h.state_mut().drawing.editor.undo();
    h.run();
    assert!(overhang(&h).abs() < 1e-9, "{}", overhang(&h));
}

/// A dining table's end chairs are boxes in the Inspector: either, or both.
#[test]
fn a_tables_end_chairs_are_ticked_in_the_inspector() {
    let Some(mut h) = harness() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.set_units(drift_core::Units::architectural());
    let six = library::entry("Dining Table – 6 Seats 72\" × 30\"").expect("the table");
    ed.place_library(six, DVec2::ZERO, 0.0, false);
    let copy = ed.doc.instances().next().map(|(id, _)| id).unwrap();
    ed.selected_instances = [copy].into();
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.run();
    let on = |h: &Harness<'_, DriftApp>| {
        let e = h.state().drawing.editor.end_chairs().expect("a table");
        e.ends.map(|x| x.on)
    };
    assert_eq!(on(&h), [false, false]);
    h.get_by_label("Left").click();
    h.run();
    h.run();
    assert_eq!(on(&h), [true, false]);
    h.get_by_label("Right").click();
    h.run();
    h.run();
    assert_eq!(on(&h), [true, true]);
    let app = h.state_mut();
    app.drawing.view.fit_target = Some(app.fit_bounds());
    h.run();
    h.run();
    save_png("drift_ui_end_chairs.png", &mut h);
    h.get_by_label("Left").click();
    h.run();
    h.run();
    assert_eq!(on(&h), [false, true]);
    assert_eq!(shown_type(&h), Some(("72\" × 30\"".into(), false)));
    // Nothing else has the row.
    let queen = library::entry("Bed – Queen").expect("queen");
    let ed = &mut h.state_mut().drawing.editor;
    ed.place_library(queen, DVec2::new(5000.0, 0.0), 0.0, false);
    let bed = ed.doc.instances().map(|(id, _)| id).max().unwrap();
    ed.selected_instances = [bed].into();
    h.run();
    h.run();
    assert!(h.query_by_label("End chairs").is_none());
}

/// A cabinet's tile places it, in a metric drawing too, and it has its sizes and doors as
/// values, kept within their limits.
#[test]
fn a_cabinet_is_placed_from_its_tile_and_takes_values() {
    for units in [
        drift_core::Units::architectural(),
        drift_core::Units::metric(),
    ] {
        let Some(mut h) = harness() else { return };
        h.state_mut().drawing.editor.doc.set_units(units);
        h.state_mut().show_panel(Panel::Blocks);
        h.state_mut().library_category = Some(Category::Kitchen);
        h.run();
        h.get_by_label("Base Cabinet – Single Door");
        h.get_by_label("Wall Cabinet – Double Door");
        h.get_by_label("Base Cabinet – Double Door").click();
        h.run();
        assert_eq!(h.state().tool.kind(), ToolKind::Block);
        click_world(&mut h, DVec2::ZERO);
        h.key_press(Key::Escape);
        h.run();
        let copy = h.state().drawing.editor.doc.instances().next().unwrap().0;
        h.state_mut().drawing.editor.selected_instances = [copy].into();
        h.state_mut().show_panel(Panel::Inspector);
        h.run();
        let ed = &mut h.state_mut().drawing.editor;
        let names: Vec<_> = ed.copy_values().into_iter().map(|v| v.name).collect();
        assert_eq!(names, ["Width", "Depth", "Swing", "Open", "Knob", "Height"]);
        let set = |ed: &mut drift_edit::editor::Editor, name: &str, text: &str| {
            let v = ed.copy_values().into_iter().find(|v| v.name == name);
            ed.set_copy_value(v.expect(name).variable, text)
        };
        set(ed, "Width", "30 in").unwrap();
        set(ed, "Swing", "60").unwrap();
        assert!(set(ed, "Width", "80 in").is_err());
        assert!(set(ed, "Swing", "180").is_err());
        let i = *ed.doc.instance(copy).unwrap();
        let body = library::cabinets::body(ed.doc.block(i.block).unwrap(), i.set);
        assert!((body.size() - DVec2::new(30.0, 25.5) * library::INCH).length() < 1e-6);
        let bounds = h.state().fit_bounds();
        h.state_mut().drawing.view.fit_target = Some(bounds);
        h.run();
        h.run();
        if units.length.is_metric() {
            save_png("drift_cabinet_values.png", &mut h);
        }
        // Its boxes: shut, without a swing; then without knobs.
        let shows = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.doc.instance_shown(copy);
        assert_eq!(shows(&h).len(), 30);
        h.get_by_role_and_label(Role::CheckBox, "Open").click();
        h.run();
        h.run();
        assert_eq!(shows(&h).len(), 28);
        h.get_by_role_and_label(Role::CheckBox, "Knob").click();
        h.run();
        h.run();
        assert_eq!(shows(&h).len(), 16);
        if units.length.is_metric() {
            save_png("drift_cabinet_shut.png", &mut h);
        }
        let shut = h.state().drawing.editor.instance_bounds(copy).size();
        assert!(shut.y < 25.6 * library::INCH, "{shut:?}");
    }
}

/// A sink base's box gives it one bowl or two; a tall cabinet is placed from its tile.
#[test]
fn a_sink_base_has_one_bowl_or_two() {
    let Some(mut h) = harness() else { return };
    h.state_mut().show_panel(Panel::Blocks);
    h.state_mut().library_category = Some(Category::Kitchen);
    h.run();
    h.get_by_label("Tall Cabinet – Single Door");
    h.get_by_label("Tall Cabinet – Double Door");
    h.get_by_label("Sink Base – Double Door");
    h.get_by_label("Sink Base – Single Door").click();
    h.run();
    click_world(&mut h, DVec2::ZERO);
    h.key_press(Key::Escape);
    h.run();
    let copy = h.state().drawing.editor.doc.instances().next().unwrap().0;
    h.state_mut().drawing.editor.selected_instances = [copy].into();
    h.state_mut().show_panel(Panel::Inspector);
    let bounds = h.state().fit_bounds();
    h.state_mut().drawing.view.fit_target = Some(bounds);
    h.run();
    h.run();
    let circles = |h: &Harness<'_, DriftApp>| {
        let shown = h.state().drawing.editor.doc.instance_shown(copy);
        let circle =
            |i: &&drift_core::BlockItem| matches!(i.shape, drift_core::Shape::Circle { .. });
        shown.iter().filter(circle).count()
    };
    // (The faucet, and a drain in each bowl.)
    assert_eq!(circles(&h), 2);
    h.get_by_role_and_label(Role::CheckBox, "TwoBowls").click();
    h.run();
    h.run();
    assert_eq!(circles(&h), 3);
    save_png("drift_sink_base.png", &mut h);
}

/// An appliance is placed from its tile: a dishwasher shut, with a box to drop its door; a
/// refrigerator with its doors open.
#[test]
fn an_appliances_door_opens_by_its_box() {
    for (tile, open, shown) in [
        ("Dishwasher – Built-In", "drift_dishwasher.png", [16, 19]),
        ("Range – 4 Burners", "drift_range.png", [17, 20]),
        (
            "Refrigerator – French Door",
            "drift_refrigerator.png",
            [30, 28],
        ),
    ] {
        let Some(mut h) = harness() else { return };
        h.state_mut().show_panel(Panel::Blocks);
        h.state_mut().library_category = Some(Category::Kitchen);
        h.run();
        h.get_by_label(tile).scroll_to_me();
        h.run();
        h.run();
        h.get_by_label(tile).click();
        h.run();
        click_world(&mut h, DVec2::ZERO);
        h.key_press(Key::Escape);
        h.run();
        let copy = h.state().drawing.editor.doc.instances().next().unwrap().0;
        h.state_mut().drawing.editor.selected_instances = [copy].into();
        h.state_mut().show_panel(Panel::Inspector);
        h.run();
        let shows = |h: &Harness<'_, DriftApp>| h.state().drawing.editor.doc.instance_shown(copy);
        assert_eq!(shows(&h).len(), shown[0], "{tile}");
        h.get_by_role_and_label(Role::CheckBox, "Open").click();
        h.run();
        h.run();
        assert_eq!(shows(&h).len(), shown[1], "{tile}");
        let bounds = h.state().fit_bounds();
        h.state_mut().drawing.view.fit_target = Some(bounds);
        h.run();
        h.run();
        save_png(open, &mut h);
    }
}

/// The search and the library's picker stay put over the blocks, scrolled or not, and with
/// something picked.
#[test]
fn the_blocks_search_and_categories_stay_put() {
    let Some(mut h) = harness() else { return };
    h.state_mut().show_panel(Panel::Blocks);
    h.state_mut().library_category = None;
    h.run();
    let pinned = |h: &Harness<'_, DriftApp>| {
        [
            h.get_by_label("Blocks options").rect(),
            h.get_by_value("All categories").rect(),
        ]
    };
    let first = "Door – Single Swing";
    let (at, top) = (pinned(&h), h.get_by_label(first).rect().top());
    assert!(at[1].bottom() < top, "the picker is over the blocks");
    let last = &library::all().last().unwrap().name;
    h.get_by_label(last).scroll_to_me();
    for _ in 0..4 {
        h.run();
    }
    assert!(h.get_by_label(first).rect().top() < top - 200.0, "scrolled");
    assert_eq!(pinned(&h), at);
    // Something picked offers New block, under them.
    let ed = &mut h.state_mut().drawing.editor;
    let (a, b) = (
        ed.doc.add_point(DVec2::ZERO),
        ed.doc.add_point(DVec2::new(100.0, 0.0)),
    );
    let line = ed.doc.add_line(a, b).unwrap();
    ed.selection = [line].into();
    h.run();
    h.run();
    h.get_by_label("Make");
    assert_eq!(pinned(&h), at);
    // Another category is read from its first block.
    h.state_mut().library_category = Some(Category::Doors);
    h.run();
    h.run();
    let make = h.get_by_label("Make").rect();
    assert!(make.top() > at[1].bottom(), "{make:?}");
}

/// Doors have a tile each, their sizes on its menu. The size picked is placed, and the tile
/// then places it again at a click, in any size of thumbnail.
#[test]
fn a_doors_size_is_picked_on_its_tile() {
    use crate::app::blocks_ui::BlockTiles;
    for (tiles, _) in BlockTiles::ALL {
        let Some(mut h) = harness() else { return };
        h.state_mut().block_tiles = tiles;
        h.state_mut().show_panel(Panel::Blocks);
        h.run();
        assert!(h.query_by_label("Door – Single Swing – 32\"").is_none());
        let placing = |h: &Harness<'_, DriftApp>| {
            let ed = &h.state().drawing.editor;
            let block = ed.doc.block(ed.place_block?)?;
            Some(block.name.clone())
        };
        place_type(&mut h, "Door – Single Swing", "32\"");
        assert_eq!(h.state().tool.kind(), ToolKind::Block);
        let door = Some("Door – Single Swing – 32\"".to_owned());
        assert_eq!(placing(&h), door);
        h.key_press(Key::Escape);
        h.run();
        h.state_mut().drawing.editor.place_block = None;
        h.get_by_label("Type of Door – Single Swing: 32\"");
        h.get_by_label("Door – Single Swing").click();
        h.run();
        assert_eq!(placing(&h), door, "{tiles:?}");
        assert_eq!(h.state().panel_overflow(Panel::Blocks), 0.0, "{tiles:?}");
        // One size found is one click away, by its whole name.
        h.state_mut().block_search = "door single 30".into();
        h.run();
        h.get_by_label("Door – Single Swing – 30\"").click();
        h.run();
        assert_eq!(placing(&h).as_deref(), Some("Door – Single Swing – 30\""));
    }
}

/// A picked door's Inspector has the library's other sizes of it.
#[test]
fn a_doors_size_is_changed_in_the_inspector() {
    let Some(mut h) = harness() else { return };
    let ed = &mut h.state_mut().drawing.editor;
    let door = library::entry("Door – Single Swing – 36\"").unwrap();
    ed.place_library(door, DVec2::new(10.0, 20.0), 90.0, true);
    let (id, before) = ed.doc.instances().map(|(id, i)| (id, *i)).next().unwrap();
    ed.selected_instances = [id].into();
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    h.get_by_label("Size");
    h.get_by_value("36\"").click();
    h.run();
    h.get_by_label("32\"").click();
    h.run();
    let ed = &h.state().drawing.editor;
    let after = *ed.doc.instance(id).unwrap();
    let name = &ed.doc.block(after.block).unwrap().name;
    assert_eq!(name, "Door – Single Swing – 32\"");
    let kept = drift_core::Instance {
        block: before.block,
        ..after
    };
    assert_eq!(kept, before);
    h.get_by_value("32\"");
    // A bed's sizes are its types, on the Type row.
    let ed = &mut h.state_mut().drawing.editor;
    let bed = library::entry("Bed – Queen").unwrap();
    ed.place_library(bed, DVec2::new(3000.0, 0.0), 0.0, false);
    let bed = ed.doc.instances().map(|(id, _)| id).last().unwrap();
    ed.selected_instances = [bed].into();
    h.run();
    h.run();
    h.get_by_label("Type");
    assert!(h.query_by_label("Size").is_none());
}

/// The thumbnails' size is picked in the Blocks panel's menu and kept across restarts: small
/// to start with, and where what is kept says nothing Drift knows.
#[test]
fn the_size_of_thumbnails_is_kept() {
    use crate::app::blocks_ui::BlockTiles;
    let Some(mut h) = harness() else { return };
    assert_eq!(h.state().block_tiles, BlockTiles::Small);
    h.state_mut().show_panel(Panel::Blocks);
    h.run();
    h.get_by_label("Blocks options").click();
    h.run();
    h.get_by_label("Large").click();
    h.run();
    assert_eq!(h.state().block_tiles, BlockTiles::Large);
    let mut storage = MemoryStorage::default();
    eframe::App::save(h.state_mut(), &mut storage);
    let Some(mut fresh) = harness() else { return };
    fresh.state_mut().load_motion_pref(&storage);
    assert_eq!(fresh.state().block_tiles, BlockTiles::Large);
    let Some(mut fresh) = harness() else { return };
    storage.set_string(crate::KEY_BLOCK_TILES, "huge".into());
    fresh.state_mut().load_motion_pref(&storage);
    assert_eq!(fresh.state().block_tiles, BlockTiles::Small);
}
