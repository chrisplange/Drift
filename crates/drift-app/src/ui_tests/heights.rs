//! Walls' heights and openings' sills as they are typed: in the Inspector, for one or several,
//! and for the whole drawing in Drawing settings.

use drift_core::{Kind, OpeningId, PaperTable, SheetAnnotation, TableSource, WallId};

use super::sheet_tables::{add_wall, on_page, on_sheet, place_door};
use super::*;

/// Two walls 4 m long, 3 m apart, a door and a window in the first; the Inspector showing.
fn plan() -> Option<(Harness<'static, DriftApp>, [WallId; 2], [OpeningId; 2])> {
    let mut h = harness()?;
    let ed = &mut h.state_mut().drawing.editor;
    ed.prefs.wall_thickness = 100.0;
    ed.add_variable("storey", "2700", Kind::Length).unwrap();
    let mut lines = Vec::new();
    ed.doc.begin();
    for y in [0.0, 3000.0] {
        let ends = [0.0, 4000.0].map(|x| ed.doc.add_point(DVec2::new(x, y)));
        lines.push(ed.doc.add_line(ends[0], ends[1]).unwrap());
    }
    ed.commit("Lines");
    let walls = ed.walls_from_curves(&lines).unwrap();
    ed.set_opening_family("door.single");
    let door = ed.place_opening(walls[0], 0, 500.0).unwrap();
    ed.set_opening_family("window.casement");
    let window = ed.place_opening(walls[0], 0, 2200.0).unwrap();
    ed.selection.clear();
    h.state_mut().show_panel(Panel::Inspector);
    h.run();
    Some((h, [walls[0], walls[1]], [door, window]))
}

fn pick_walls(h: &mut Harness<'_, DriftApp>, walls: &[WallId]) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection = walls.iter().flat_map(|w| ed.wall_curves(*w)).collect();
    h.run();
    h.run();
}

fn pick_openings(h: &mut Harness<'_, DriftApp>, openings: &[OpeningId]) {
    let ed = &mut h.state_mut().drawing.editor;
    ed.selection = (openings.iter())
        .flat_map(|o| ed.opening_pick_set(*o))
        .collect();
    h.run();
    h.run();
    assert_eq!(
        h.state().drawing.editor.selected_openings().len(),
        openings.len()
    );
}

/// Type `text` in the field of row `label` and end with `end`.
fn type_in(h: &mut Harness<'_, DriftApp>, label: &str, text: &str, end: Key) {
    let row = h.get_by_label(label).rect();
    let field = h
        .query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::TextInput))
        .find(|n| (n.rect().center().y - row.center().y).abs() < 8.0)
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
    h.key_press(end);
    h.run();
    h.run();
}

#[test]
fn a_picked_walls_height_is_typed_with_its_thickness() {
    let Some((mut h, walls, _)) = plan() else {
        return;
    };
    let own = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        walls.map(|w| {
            doc.wall(w)
                .unwrap()
                .height
                .clone()
                .map(|a| (a.value, a.expr))
        })
    };
    pick_walls(&mut h, &walls[..1]);
    let (thick, high) = (h.get_by_label("Thickness"), h.get_by_label("Height"));
    assert!(thick.rect().bottom() <= high.rect().top() + 8.0);
    type_in(&mut h, "Height", "storey - 200 mm", Key::Enter);
    let linked = Some((2500.0, Some("storey - 200 mm".to_owned())));
    assert_eq!(own(&h), [linked.clone(), None]);
    save_png("drift_ui_wall_height.png", &mut h);
    // Esc leaves it as it was, and what it can't be is said.
    type_in(&mut h, "Height", "9", Key::Escape);
    assert_eq!(own(&h), [linked.clone(), None]);
    pick_walls(&mut h, &walls[..1]);
    type_in(&mut h, "Height", "0", Key::Enter);
    assert_eq!(own(&h), [linked, None]);
    // Two that differ take one height together, in one step.
    pick_walls(&mut h, &walls);
    type_in(&mut h, "Height", "2400", Key::Enter);
    assert_eq!(own(&h), [Some((2400.0, None)), Some((2400.0, None))]);
    h.state_mut().undo();
    h.run();
    assert_eq!(own(&h)[1], None);
    // Cleared, a wall is as high as the drawing's again.
    pick_walls(&mut h, &walls[..1]);
    type_in(&mut h, "Height", "", Key::Enter);
    assert_eq!(own(&h), [None, None]);
}

#[test]
fn openings_sills_are_typed_and_say_the_head() {
    let Some((mut h, _, openings)) = plan() else {
        return;
    };
    let sills = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        openings.map(|o| doc.opening(o).unwrap().sill.clone().map(|a| a.value))
    };
    // A window's top isn't known until its sill is.
    pick_openings(&mut h, &openings[1..]);
    assert!(h.query_by_label("Head").is_none());
    type_in(&mut h, "Sill", "900", Key::Enter);
    assert_eq!(sills(&h), [None, Some(900.0)]);
    assert!(h.query_by_label("Head").is_some());
    save_png("drift_ui_opening_sill.png", &mut h);
    // Both, which differ, at once.
    pick_openings(&mut h, &openings);
    type_in(&mut h, "Sill", "storey / 3", Key::Enter);
    assert_eq!(sills(&h), [Some(900.0); 2]);
    type_in(&mut h, "Sill", "-1", Key::Enter);
    assert_eq!(sills(&h), [Some(900.0); 2]);
    h.state_mut().undo();
    h.run();
    assert_eq!(sills(&h), [None, Some(900.0)]);
}

#[test]
fn drawing_settings_has_how_high_walls_are() {
    let Some((mut h, walls, _)) = plan() else {
        return;
    };
    open_drawing_settings_on(&mut h, crate::app::start_ui::DrawingPage::Walls);
    h.run();
    h.run();
    type_in(&mut h, "Wall height", "2.7 m", Key::Enter);
    save_png("drift_ui_wall_settings.png", &mut h);
    let high = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        walls.map(|w| doc.height_of(doc.wall(w).unwrap()))
    };
    assert_eq!(high(&h), [Some(2700.0); 2]);
    h.state_mut().undo();
    h.run();
    assert_eq!(high(&h), [None; 2]);
}

#[test]
fn a_wall_height_being_typed_is_taken_when_its_page_goes_and_dropped_on_esc() {
    let Some((mut h, ..)) = plan() else {
        return;
    };
    let high = |h: &Harness<'_, DriftApp>| {
        let height = h.state().drawing.editor.doc.wall_height();
        height.map(|a| a.value)
    };
    // Typed, and the keyboard still in the field.
    let type_on = |h: &mut Harness<'_, DriftApp>, text: &str| {
        open_drawing_settings_on(h, crate::app::start_ui::DrawingPage::Walls);
        h.run();
        h.run();
        type_in(h, "Wall height", text, Key::F20);
    };
    type_on(&mut h, "2700");
    assert_eq!(high(&h), None);
    h.get_by_label("Units").click();
    h.run();
    h.run();
    assert_eq!(high(&h), Some(2700.0));
    // Esc closes the window with the height as it was, and none of it is left in the field.
    type_on(&mut h, "9");
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(!h.state().show_drawing_settings);
    assert_eq!(high(&h), Some(2700.0));
    assert_eq!(h.state().drawing.height_text, None);
}

#[test]
fn heights_that_differ_are_cleared_together_with_enter() {
    let Some((mut h, walls, openings)) = plan() else {
        return;
    };
    let ed = &mut h.state_mut().drawing.editor;
    ed.set_wall_height(&walls[..1], "2400").unwrap();
    ed.set_opening_sill(&openings[1..], "900").unwrap();
    let set = |h: &Harness<'_, DriftApp>| {
        let doc = &h.state().drawing.editor.doc;
        (
            walls.map(|w| doc.wall(w).unwrap().height.is_some()),
            openings.map(|o| doc.opening(o).unwrap().sill.is_some()),
        )
    };
    // Going through the field, or typing and thinking better of it, clears nothing.
    pick_walls(&mut h, &walls);
    type_in(&mut h, "Height", "", Key::Tab);
    type_in(&mut h, "Height", "2", Key::Backspace);
    h.key_press(Key::Tab);
    h.run();
    assert_eq!(set(&h), ([true, false], [false, true]));
    type_in(&mut h, "Height", "", Key::Enter);
    assert_eq!(set(&h), ([false; 2], [false, true]));
    pick_openings(&mut h, &openings);
    type_in(&mut h, "Sill", "", Key::Enter);
    assert_eq!(set(&h), ([false; 2], [false; 2]));
}

#[test]
fn a_schedule_has_sills_when_ticked_and_a_tag_reads_one() {
    let mut id = None;
    let Some((mut h, p)) = on_sheet(|p| {
        add_wall(p);
        let t = PaperTable::new(TableSource::Openings, DVec2::new(30.0, 280.0));
        let a = SheetAnnotation::Table(t);
        id = Some(p.ed.doc.add_sheet_annotation(p.sheet, a).unwrap());
    }) else {
        return;
    };
    let door = place_door(&mut h, 100.0);
    let ed = &mut h.state_mut().drawing.editor;
    ed.set_opening_sill(&[door], "33").unwrap();
    h.run();
    h.run();
    assert!(!on_page(&h).iter().any(|w| w.contains("33")));
    super::sheet_tags::note(&mut h, &p, "Up {sill}", door, DVec2::new(120.0, 230.0));
    h.run();
    assert!(
        on_page(&h).iter().any(|w| w == "Up 33"),
        "{:?}",
        on_page(&h)
    );
    // Tick the column in the picked schedule's Inspector.
    h.state_mut().pick_sheet_annotations([id.unwrap()].into());
    h.run();
    h.run();
    h.get_by_label("Sill").scroll_to_me();
    h.run();
    h.get_by_label("Sill").click();
    h.run();
    h.run();
    let said = on_page(&h);
    assert!(said.iter().any(|w| w == "Sill"), "{said:?}");
    assert!(said.iter().any(|w| w == "33"), "{said:?}");
    save_png("drift_ui_schedule_sill.png", &mut h);
}
