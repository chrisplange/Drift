//! Typing a sheet's fields where they are on it.

use super::*;
use drift_draft::sheet::{SheetField, field_spots};

fn app() -> Option<(Harness<'static, DriftApp>, drift_core::SheetId)> {
    let mut h = harness()?;
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Open example").click();
    h.run();
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.get_all_by_label("New sheet").next().unwrap().click();
    h.run();
    h.state_mut().show_newest_sheet();
    whole_view(&mut h);
    h.run();
    let id = h.state().current_sheet().unwrap();
    Some((h, id))
}

fn sheet(h: &Harness<'_, DriftApp>) -> drift_core::Sheet {
    let app = h.state();
    let id = app.current_sheet().unwrap();
    app.drawing.editor.doc.sheet(id).cloned().unwrap()
}

/// The middle of a field, on screen.
fn at(h: &Harness<'_, DriftApp>, field: SheetField) -> Pos2 {
    let (app, sheet) = (h.state(), sheet(h));
    let doc = &app.drawing.editor.doc;
    let views = doc.placed_views(&sheet);
    let spot = field_spots(&sheet, doc.project(), &views, app.imperial(), None)
        .into_iter()
        .find(|s| s.field == field)
        .unwrap_or_else(|| panic!("no {field:?}"));
    let p = &app.drawing.view.preview;
    let d = ((spot.area.min + spot.area.max) * 0.5 - p.center) * f64::from(p.zoom);
    app.drawing.view.canvas_rect.center() + egui::vec2(d.x as f32, -d.y as f32)
}

fn click(h: &mut Harness<'_, DriftApp>, pos: Pos2) {
    h.hover_at(pos);
    h.run();
    button(h, pos, true);
    h.run();
    button(h, pos, false);
    for _ in 0..4 {
        h.run();
    }
}

fn type_in(h: &mut Harness<'_, DriftApp>, field: SheetField, text: &str) {
    let pos = at(h, field);
    click(h, pos);
    assert_eq!(
        h.state().drawing.view.field_edit.as_ref().map(|e| e.field),
        Some(field)
    );
    h.event(Event::Text(text.into()));
    h.run();
}

fn key(h: &mut Harness<'_, DriftApp>, k: Key) {
    h.key_press(k);
    h.run();
    h.run();
}

#[test]
fn a_click_on_a_field_types_it_there() {
    let Some((mut h, _)) = app() else { return };
    type_in(&mut h, SheetField::Author, "CP");
    save_png("drift_ui_sheet_field.png", &mut h);
    assert_eq!(sheet(&h).fields.author, "CP", "as it is typed");
    // Tab goes on to the next: Checked.
    key(&mut h, Key::Tab);
    h.event(Event::Text("AB".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert!(h.state().drawing.view.field_edit.is_none());
    assert_eq!(sheet(&h).fields.checked, "AB");
    // One undo step a field.
    h.state_mut().drawing.editor.undo();
    assert_eq!(sheet(&h).fields.checked, "");
    assert_eq!(sheet(&h).fields.author, "CP");
    // Esc puts back what was there.
    type_in(&mut h, SheetField::Author, "nobody");
    key(&mut h, Key::Escape);
    assert_eq!(sheet(&h).fields.author, "CP");
    assert!(h.state().drawing.view.sheet_preview, "still on the sheet");
    // A click elsewhere ends it, kept.
    type_in(&mut h, SheetField::Number, "A-201");
    let paper = h.state().drawing.view.canvas_rect.left_top() + egui::vec2(5.0, 5.0);
    click(&mut h, paper);
    assert!(h.state().drawing.view.field_edit.is_none());
    assert_eq!(sheet(&h).fields.number, "A-201");
}

#[test]
fn what_is_clicked_is_what_changes() {
    let Some((mut h, _)) = app() else { return };
    // (With no project name, and a title of the sheet's own.)
    {
        let id = h.state().current_sheet().unwrap();
        let mut s = sheet(&h);
        s.fields.title = "Own".into();
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        ed.doc.set_project(Default::default());
        ed.doc.set_sheet(id, s);
        ed.commit("Setup");
    }
    h.run();
    // The sheet's own title, emptied, gives way to its name.
    type_in(&mut h, SheetField::Title, "Mine");
    assert_eq!(sheet(&h).fields.title, "Mine");
    key(&mut h, Key::Enter);
    let pos = at(&h, SheetField::Title);
    click(&mut h, pos);
    key(&mut h, Key::Backspace);
    key(&mut h, Key::Enter);
    assert_eq!(sheet(&h).fields.title, "");
    // No title: the sheet's name shows, and is what is typed.
    type_in(&mut h, SheetField::Title, "Plan");
    key(&mut h, Key::Enter);
    assert_eq!(sheet(&h).name, "Plan");
    // The project's: every sheet's.
    {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let mut p = ed.doc.project().clone();
        p.name = "House".into();
        ed.doc.set_project(p);
        ed.commit("Project");
    }
    h.run();
    type_in(&mut h, SheetField::Title, "Barn");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().drawing.editor.doc.project().name, "Barn");
    assert_eq!(sheet(&h).fields.title, "");
    // The sheet's name, under it.
    type_in(&mut h, SheetField::SheetName, "Roof");
    key(&mut h, Key::Enter);
    assert_eq!(sheet(&h).name, "Roof");
    // A first revision.
    type_in(&mut h, SheetField::Rev, "A");
    key(&mut h, Key::Enter);
    assert_eq!(sheet(&h).revision(), Some("A"));
    type_in(&mut h, SheetField::Revision(0, 1), "For permit");
    key(&mut h, Key::Enter);
    assert_eq!(sheet(&h).revisions[0].description, "For permit");
    // The scale, typed and entered; one that isn't a scale changes nothing.
    let scale =
        |h: &Harness<'_, DriftApp>| h.state().drawing.editor.doc.placed_views(&sheet(h))[0].scale;
    type_in(&mut h, SheetField::Scale, "1:7");
    key(&mut h, Key::Enter);
    assert_eq!(scale(&h), 7.0);
    type_in(&mut h, SheetField::Scale, "big");
    key(&mut h, Key::Enter);
    assert_eq!(scale(&h), 7.0);
    // Status: picked from the list.
    let status = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let mut p = ed.doc.project().clone();
        p.fields = drift_core::FieldSet::Architectural;
        ed.doc.set_project(p);
        ed.commit("Project");
        h.run();
        at(&h, SheetField::Status)
    };
    click(&mut h, status);
    let pick = h.get_by_label("For review").rect().center();
    click(&mut h, pick);
    assert_eq!(sheet(&h).fields.status, "For review");
    assert!(h.state().drawing.view.field_edit.is_none());
}

#[test]
fn a_view_s_title_is_typed_on_the_sheet() {
    let Some((mut h, id)) = app() else { return };
    {
        let app = h.state_mut();
        let sheet = app.drawing.editor.doc.sheet(id).cloned().unwrap();
        let mut v = app.drawing.editor.doc.placed_views(&sheet)[0].clone();
        v.title = true;
        app.update_sheet(id, sheet, Some((0, v)), false);
    }
    h.run();
    type_in(&mut h, SheetField::ViewName(0), "Section");
    key(&mut h, Key::Enter);
    let views = h.state().drawing.editor.doc.placed_views(&sheet(&h));
    assert_eq!(views[0].name, "Section");
    type_in(&mut h, SheetField::ViewScale(0), "1:9");
    key(&mut h, Key::Enter);
    let views = h.state().drawing.editor.doc.placed_views(&sheet(&h));
    assert_eq!(views[0].scale, 9.0);
}

#[test]
fn the_pointer_stays_through_alt_c_and_still_leaves_otherwise() {
    let ctx = egui::Context::default();
    let frame = |alt: bool, time: f64, focused: bool, events: Vec<Event>| {
        let mods = if alt {
            EguiModifiers::ALT
        } else {
            EguiModifiers::NONE
        };
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            time: Some(time),
            focused,
            events: [vec![Event::ModifiersChanged(mods)], events].concat(),
            ..Default::default()
        };
        crate::keep_pointer_through_alt(&ctx, &mut raw);
        ctx.run_ui(raw, |_| {}).textures_delta.clear();
        ctx.input(|i| i.pointer.hover_pos())
    };
    let at = Pos2::new(300.0, 300.0);
    frame(false, 1.0, true, vec![Event::PointerMoved(at)]);
    assert_eq!(frame(true, 1.1, true, vec![]), Some(at));
    // With Alt down, and just after it is let go.
    assert_eq!(frame(true, 1.2, true, vec![Event::PointerGone]), Some(at));
    assert_eq!(frame(false, 1.3, true, vec![Event::PointerGone]), Some(at));
    // Alt+Tab, and a leave with no Alt about it.
    assert_eq!(frame(true, 1.4, false, vec![Event::PointerGone]), None);
    frame(false, 3.0, true, vec![Event::PointerMoved(at)]);
    assert_eq!(frame(false, 4.0, true, vec![Event::PointerGone]), None);
}

/// Changing Geometry to Construction on the bar takes the pointer off the canvas: the line
/// being drawn still shows.
#[test]
fn a_line_being_drawn_shows_while_the_pointer_is_on_the_bar() {
    let Some(mut h) = harness() else { return };
    h.key_press(Key::L);
    h.run();
    click_world(&mut h, DVec2::new(-30.0, -10.0));
    let to = screen(&h, DVec2::new(10.0, 12.0));
    h.hover_at(to);
    h.run();
    h.run();
    let a = screen(&h, DVec2::new(-30.0, -10.0));
    // Pixels along the line that differ from the canvas beside it.
    let drawn = |h: &mut Harness<'_, DriftApp>| {
        let image = h.render().expect("render");
        let scale = h.ctx.pixels_per_point();
        (4..36)
            .filter(|k| {
                let p = a + (to - a) * (*k as f32 / 40.0);
                let px = |dy: f32| {
                    image
                        .get_pixel((p.x * scale) as u32, ((p.y + dy) * scale) as u32)
                        .0
                };
                (-2..=2).any(|d| px(d as f32) != px(9.0))
            })
            .count()
    };
    assert!(drawn(&mut h) > 10);
    let chip = h.get_by_label("Construction").rect().center();
    click(&mut h, chip);
    assert!(h.state().drawing.editor.prefs.draw_construction);
    assert!(h.state().drawing.view.pointer.is_none());
    assert!(drawn(&mut h) > 10, "still shown");
}
