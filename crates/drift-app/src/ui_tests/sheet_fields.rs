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

/// The example with a section mark across it, the mark's view made, and a sheet showing a
/// view of the whole drawing and then the section's, both with their titles: the sheet, the
/// section's view and its mark.
fn section_on_a_sheet() -> Option<(
    Harness<'static, DriftApp>,
    drift_core::SheetId,
    drift_core::ViewId,
    drift_core::AnnotationId,
)> {
    let mut h = harness()?;
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Open example").click();
    h.run();
    h.get_by_label("Section mark").click();
    h.run();
    click_world(&mut h, DVec2::new(-10.0, 40.0));
    click_world(&mut h, DVec2::new(130.0, 40.0));
    let mark = h.state().drawing.editor.selected_annotation?;
    h.get_by_label("Select").click();
    h.run();
    let view = h.state_mut().make_view_from_mark(mark)?;
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    h.get_all_by_label("New sheet").next().unwrap().click();
    h.run();
    h.state_mut().show_newest_sheet();
    whole_view(&mut h);
    h.run();
    let id = h.state().current_sheet().unwrap();
    h.state_mut().place_views(id, &[view], None);
    h.run();
    for i in 0..2 {
        let app = h.state_mut();
        let sheet = app.drawing.editor.doc.sheet(id).cloned().unwrap();
        let mut v = app.drawing.editor.doc.placed_views(&sheet)[i].clone();
        v.title = true;
        app.update_sheet(id, sheet, Some((i, v)), false);
    }
    h.run();
    Some((h, id, view, mark))
}

/// What a mark's flag reads: its view's number, and the sheet's.
fn flag(h: &Harness<'_, DriftApp>, mark: drift_core::AnnotationId) -> (String, String) {
    let doc = &h.state().drawing.editor.doc;
    crate::notes::mark_reference(doc, doc.annotation(mark).unwrap()).unwrap()
}

fn kept_numbers(h: &Harness<'_, DriftApp>) -> Vec<Option<String>> {
    let ports = sheet(h).viewports;
    ports.into_iter().map(|p| p.number).collect()
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

#[test]
fn typing_a_view_number_changes_its_section_flag() {
    let Some((mut h, _, view, mark)) = section_on_a_sheet() else {
        return;
    };
    // Placed second, it is 2, and each view has kept its number since it was placed.
    assert_eq!(flag(&h, mark).0, "2");
    let one_two = [Some("1".to_owned()), Some("2".to_owned())];
    assert_eq!(kept_numbers(&h), one_two);
    assert!(sheet(&h).viewports.iter().all(|p| p.id.is_some()));

    // A click on the ring beside its title types its number there: one undo step.
    let before = depth(&h);
    type_in(&mut h, SheetField::ViewNumber(1), "7");
    assert_eq!(flag(&h, mark).0, "2", "not until the typing ends");
    key(&mut h, Key::Enter);
    assert_eq!(flag(&h, mark).0, "7");
    assert_eq!(
        kept_numbers(&h),
        [Some("1".to_owned()), Some("7".to_owned())]
    );
    assert_eq!(depth(&h), before + 1);
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        Some("View number")
    );
    save_png("drift_ui_view_number.png", &mut h);

    // The other view's number is refused, with a message: nothing changes.
    type_in(&mut h, SheetField::ViewNumber(1), "1");
    key(&mut h, Key::Enter);
    let status = h.state().status.as_ref().map(|s| (s.text.clone(), s.error));
    assert_eq!(
        status,
        Some(("Another view on this sheet is number 1".to_owned(), true))
    );
    assert_eq!(flag(&h, mark).0, "7");
    assert_eq!(depth(&h), before + 1);

    // Undo puts the 2 back; redo the 7.
    h.state_mut().undo();
    h.run();
    assert_eq!(flag(&h, mark).0, "2");
    assert_eq!(kept_numbers(&h), one_two);
    h.state_mut().redo();
    h.run();
    assert_eq!(flag(&h, mark).0, "7");

    // Drawn under the other view, it is still 7 and still the one picked: one more step.
    {
        let app = h.state_mut();
        app.drawing.view.sheet_view = 1;
        app.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::View;
    }
    h.run();
    let ctx = h.ctx.clone();
    h.state_mut()
        .run_command(&ctx, crate::app::palette::Command::ArrangeViews(false));
    h.run();
    let order: Vec<_> = sheet(&h).viewports.iter().map(|p| p.view).collect();
    assert_eq!(order[0], view, "first: under the other");
    assert_eq!(sheet(&h).view_numbers(), ["7", "1"]);
    assert_eq!(flag(&h, mark).0, "7");
    assert_eq!(h.state().drawing.view.sheet_view, 0);
    assert_eq!(depth(&h), before + 2);
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        Some("View to back")
    );
    // Undone, the views are back in their order and the same view is picked, where it is
    // now; and redone.
    let picked = |h: &Harness<'_, DriftApp>| {
        let s = sheet(h);
        s.viewports[h.state().current_view(&s)].view
    };
    h.state_mut().undo();
    h.run();
    assert_eq!(sheet(&h).view_numbers(), ["1", "7"]);
    assert_eq!(h.state().drawing.view.sheet_view, 1);
    assert_eq!(picked(&h), view, "the section still, not the other view");
    h.state_mut().redo();
    h.run();
    assert_eq!(sheet(&h).view_numbers(), ["7", "1"]);
    assert_eq!(h.state().drawing.view.sheet_view, 0);
    assert_eq!(picked(&h), view);
    // Already there: nothing to undo is added.
    h.state_mut()
        .run_command(&ctx, crate::app::palette::Command::ArrangeViews(false));
    h.run();
    assert_eq!(depth(&h), before + 2);
    h.state_mut()
        .run_command(&ctx, crate::app::palette::Command::ArrangeViews(true));
    h.run();
    assert_eq!(sheet(&h).view_numbers(), ["1", "7"]);
    assert_eq!(h.state().drawing.view.sheet_view, 1);
    assert_eq!(depth(&h), before + 3);
}

/// The Inspector's Number, under On this sheet: taken when the typing ends, refused with a
/// message when another view on the sheet has it.
#[test]
fn a_view_number_is_typed_in_the_inspector() {
    let Some((mut h, _, _, mark)) = section_on_a_sheet() else {
        return;
    };
    {
        let app = h.state_mut();
        app.drawing.view.sheet_view = 1;
        app.drawing.view.sheet_pick = crate::app::sheet_editor::SheetPick::View;
        app.show_panel(Panel::Inspector);
    }
    h.run();
    h.run();
    let before = depth(&h);
    let type_number = |h: &mut Harness<'_, DriftApp>, text: &str| {
        let field = h.get_by_label("View number");
        field.scroll_to_me();
        h.run();
        h.get_by_label("View number").click();
        h.run();
        h.key_combination_modifiers(EguiModifiers::COMMAND, &[Key::A]);
        h.run();
        h.event(Event::Text(text.into()));
        h.run();
        h.key_press(Key::Enter);
        h.run();
        h.run();
    };
    type_number(&mut h, "12");
    assert_eq!(flag(&h, mark).0, "12");
    assert_eq!(depth(&h), before + 1);
    // The same step as when it is typed on the ring.
    assert_eq!(
        h.state().drawing.editor.history.undo_label(),
        Some("View number")
    );
    // Esc puts it back: nothing is taken.
    h.get_by_label("View number").click();
    h.run();
    h.key_combination_modifiers(EguiModifiers::COMMAND, &[Key::A]);
    h.run();
    h.event(Event::Text("9".into()));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert_eq!(flag(&h, mark).0, "12");
    assert_eq!(depth(&h), before + 1);
    assert_eq!(sheet(&h).view_numbers(), ["1", "12"]);
    // (The 1 on the way to 12 was never taken: the other view has it.)
    assert!(h.state().status.as_ref().is_none_or(|s| !s.error));
    type_number(&mut h, "1");
    assert_eq!(flag(&h, mark).0, "12");
    let status = h.state().status.as_ref().map(|s| s.text.clone());
    assert_eq!(
        status.as_deref(),
        Some("Another view on this sheet is number 1")
    );
    assert_eq!(depth(&h), before + 1);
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

#[test]
fn a_linked_revision_typed_on_the_sheet_changes_the_drawings() {
    let Some((mut h, id)) = app() else { return };
    let (issue, other) = {
        let ed = &mut h.state_mut().drawing.editor;
        ed.doc.begin();
        let other = ed.doc.add_sheet(drift_core::Sheet::new("Other"));
        let issue = ed.doc.add_issue(drift_core::Issue {
            rev: "A".into(),
            description: "First".into(),
            ..Default::default()
        });
        let mut s = ed.doc.sheet(id).unwrap().clone();
        s.revisions = vec![drift_core::Revision {
            rev: "0".into(),
            description: "Own".into(),
            ..Default::default()
        }];
        ed.doc.set_sheet(id, s);
        for s in [id, other] {
            ed.doc.put_issue_on(issue, s, true);
        }
        ed.commit("Revisions");
        (issue, other)
    };
    h.run();
    let rows = |h: &Harness<'_, DriftApp>, s| -> Vec<String> {
        let s = h.state().drawing.editor.doc.sheet(s).unwrap();
        let text = |r: &drift_core::Revision| format!("{} {}", r.rev, r.description);
        s.revisions.iter().map(text).collect()
    };
    let depth = h.state().drawing.editor.history.undo_depth();
    type_in(&mut h, SheetField::Revision(1, 1), "Issued");
    h.event(Event::Text(" now".into()));
    h.run();
    key(&mut h, Key::Enter);
    assert_eq!(rows(&h, id), ["0 Own", "A Issued now"]);
    assert_eq!(rows(&h, other), ["A Issued now"]);
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.issue(issue).unwrap().description, "Issued now");
    assert_eq!(h.state().drawing.editor.history.undo_depth(), depth + 1);
    // The sheet's own row is its own.
    type_in(&mut h, SheetField::Revision(0, 1), "Mine");
    key(&mut h, Key::Enter);
    assert_eq!(rows(&h, id), ["0 Mine", "A Issued now"]);
    assert_eq!(rows(&h, other), ["A Issued now"]);
    assert_eq!(h.state().drawing.editor.doc.issues().len(), 1);
}

#[test]
fn a_revision_changed_under_the_typing_is_left_alone() {
    let Some((mut h, id)) = app() else { return };
    let issue = |rev: &str| drift_core::Issue {
        rev: rev.into(),
        description: format!("Issue {rev}"),
        ..Default::default()
    };
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let [a, b] = ["A", "B"].map(|r| ed.doc.add_issue(issue(r)));
    for i in [a, b] {
        ed.doc.put_issue_on(i, id, true);
    }
    ed.commit("Revisions");
    ed.doc.begin();
    ed.doc.move_issue(a, 1);
    ed.commit("Reorder revisions");
    h.run();
    // Typing in B's row, which an undo makes A's again.
    let pos = at(&h, SheetField::Revision(0, 1));
    click(&mut h, pos);
    assert!(h.state().drawing.view.field_edit.is_some());
    h.state_mut().undo();
    h.run();
    h.event(Event::Text("X".into()));
    h.run();
    assert!(h.state().drawing.view.field_edit.is_none());
    let read = |h: &Harness<'_, DriftApp>, i| {
        let doc = &h.state().drawing.editor.doc;
        doc.issue(i).unwrap().description.clone()
    };
    assert_eq!(
        (read(&h, a), read(&h, b)),
        ("Issue A".into(), "Issue B".into())
    );
    // And one issued while it is open.
    let pos = at(&h, SheetField::Revision(0, 1));
    click(&mut h, pos);
    let ed = &mut h.state_mut().drawing.editor;
    let issued = drift_core::Issue {
        issued: true,
        ..issue("A")
    };
    ed.doc.begin();
    ed.doc.set_issue(a, issued);
    ed.commit("Mark issued");
    h.run();
    h.event(Event::Text("X".into()));
    h.run();
    assert_eq!(read(&h, a), "Issue A");
}
