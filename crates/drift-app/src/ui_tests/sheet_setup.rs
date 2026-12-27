//! Sheet setup (#662): the dialog that holds what is set once for a sheet, the Inspector's
//! one-line summary of it, the places that open it, and its undo steps.

use super::*;
use drift_core::{PaperSize, Sheet, SheetColours, SheetId};

/// Two empty sheets, the first on the canvas with its paper picked, in a window `w` by `h`.
fn on_a_sheet(w: f32, h: f32) -> Option<(Harness<'static, DriftApp>, [SheetId; 2])> {
    let mut h = harness_sized(w, h)?;
    h.get_by_label("File").click();
    h.run();
    h.get_by_label("Open example").click();
    h.run();
    let a = h.state_mut().add_sheet();
    let b = h.state_mut().add_sheet();
    h.state_mut().show_sheet(Some(a));
    whole_view(&mut h);
    h.state_mut().show_panel(Panel::Inspector);
    h.state_mut().status = None;
    h.run();
    h.run();
    Some((h, [a, b]))
}

fn sheet(h: &Harness<'_, DriftApp>, id: SheetId) -> Sheet {
    h.state().drawing.editor.doc.sheet(id).unwrap().clone()
}

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

fn open(h: &mut Harness<'_, DriftApp>, id: SheetId) {
    let ctx = h.ctx.clone();
    h.state_mut().open_sheet_setup(&ctx, id);
}

/// Choose `item` in the menu showing `now`.
pub(super) fn choose(h: &mut Harness<'_, DriftApp>, now: &str, item: &str) {
    h.get_by_value(now).click();
    h.run();
    h.get_by_label(item).click();
    h.run();
    h.run();
}

/// Click in the text field on the row named `label`, at its end.
pub(super) fn focus_row(h: &mut Harness<'_, DriftApp>, label: &str) {
    let row = h.get_by_label(label).rect();
    let at = h
        .query_all_by_role(egui::accesskit::Role::TextInput)
        .map(|n| n.rect())
        .find(|r| r.y_range().contains(row.center().y) && r.left() >= row.right())
        .expect("a field on the row");
    let at = at.right_center() - egui::vec2(12.0, 0.0);
    h.hover_at(at);
    h.run();
    button(h, at, true);
    h.run();
    button(h, at, false);
    h.run();
}

fn right_click(h: &mut Harness<'_, DriftApp>, at: Pos2) {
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
}

#[test]
fn the_inspector_sums_the_sheet_up_and_opens_its_setup() {
    let Some((mut h, [a, _])) = on_a_sheet(1280.0, 800.0) else {
        return;
    };
    assert!(h.query_by_label("A3 landscape · Color").is_some());
    for gone in ["Number", "Size", "Checked", "Logo", "Add revision", "Load…"] {
        assert!(h.query_by_label(gone).is_none(), "{gone} in the Inspector");
    }
    save_png("drift_ui_sheet_summary.png", &mut h);
    h.get_by_label("Sheet setup…").click();
    h.run();
    h.run();
    assert!(h.state().show_sheet_setup);
    // The menus, each choice an undo step, and the summary follows.
    let before = depth(&h);
    choose(&mut h, "A3 (297 × 420 mm)", "ANSI B (11 × 17 in)");
    choose(&mut h, "Landscape", "Portrait");
    choose(&mut h, "Color", "Grayscale");
    let s = sheet(&h, a);
    assert_eq!(s.paper, PaperSize::AnsiB);
    assert!(s.portrait);
    assert_eq!(s.colours, SheetColours::Greyscale);
    assert_eq!(depth(&h), before + 3, "a step for each");
    assert!(h.query_by_label("ANSI B portrait · Grayscale").is_some());
}

#[test]
fn each_visit_to_a_field_is_one_undo_step() {
    let Some((mut h, [a, b])) = on_a_sheet(1280.0, 800.0) else {
        return;
    };
    open(&mut h, a);
    h.run();
    h.run();
    let (before, was) = (depth(&h), sheet(&h, a));
    focus_row(&mut h, "Name");
    for c in [" ", "p", "l", "a", "n"] {
        type_text(&mut h, c);
    }
    assert_eq!(sheet(&h, a).name, format!("{} plan", was.name));
    assert_eq!(depth(&h), before + 1, "one step, not one a letter");
    focus_row(&mut h, "Drawn by");
    type_text(&mut h, "C");
    type_text(&mut h, "P");
    assert_eq!(sheet(&h, a).fields.author, "CP");
    assert_eq!(depth(&h), before + 2, "another field, another step");
    // A revision: added in one step, by whoever drew the sheet.
    h.get_by_label("Add revision").scroll_to_me();
    h.run();
    h.get_by_label("Add revision").click();
    h.run();
    let s = sheet(&h, a);
    assert_eq!((s.revisions.len(), depth(&h)), (1, before + 3));
    assert_eq!((&*s.revisions[0].rev, &*s.revisions[0].by), ("A", "CP"));
    // Esc closes it and keeps what was typed; undo then steps back through it.
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().show_sheet_setup);
    assert_eq!(sheet(&h, a), s);
    for _ in 0..3 {
        h.state_mut().undo();
    }
    assert_eq!(sheet(&h, a), was);
    assert_eq!(sheet(&h, b).name, "Sheet 2", "the other sheet is untouched");
}

#[test]
fn esc_closes_an_open_menu_before_the_dialog() {
    let Some((mut h, [a, _])) = on_a_sheet(1280.0, 800.0) else {
        return;
    };
    open(&mut h, a);
    h.run();
    h.run();
    let before = depth(&h);
    h.get_by_value("Landscape").click();
    h.run();
    assert!(h.query_by_label("Portrait").is_some());
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert!(h.query_by_label("Portrait").is_none(), "the menu closed");
    assert!(h.state().show_sheet_setup, "the dialog stays");
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().show_sheet_setup);
    assert_eq!(depth(&h), before, "nothing changed");
}

#[test]
fn undo_and_redo_work_with_the_dialog_open() {
    let Some((mut h, [a, _])) = on_a_sheet(1280.0, 800.0) else {
        return;
    };
    open(&mut h, a);
    h.run();
    h.run();
    let before = depth(&h);
    choose(&mut h, "Landscape", "Portrait");
    assert!(sheet(&h, a).portrait);
    let undo = |h: &mut Harness<'_, DriftApp>, shift: EguiModifiers| {
        h.key_press_modifiers(EguiModifiers::COMMAND | shift, Key::Z);
        h.run();
        h.run();
    };
    undo(&mut h, EguiModifiers::NONE);
    assert!(!sheet(&h, a).portrait);
    assert_eq!(depth(&h), before);
    undo(&mut h, EguiModifiers::SHIFT);
    assert!(sheet(&h, a).portrait, "redone");
    assert!(h.state().show_sheet_setup, "the dialog stays");
    // The canvas's other keys still wait.
    let sheets = h.state().drawing.editor.doc.sheets().count();
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(h.state().drawing.editor.doc.sheets().count(), sheets);
    // In a text field they are the field's: the change before it stays.
    focus_row(&mut h, "Drawn by");
    type_text(&mut h, "C");
    undo(&mut h, EguiModifiers::NONE);
    assert!(sheet(&h, a).portrait);
    // With another window open too, they wait.
    let field = h.ctx.memory(|m| m.focused()).expect("the field");
    h.ctx.memory_mut(|m| m.surrender_focus(field));
    crate::ui_tests::open_drawing_settings_on(&mut h, crate::app::start_ui::DrawingPage::Sheets);
    h.run();
    h.run();
    let now = depth(&h);
    undo(&mut h, EguiModifiers::NONE);
    assert_eq!(depth(&h), now);
}

#[test]
fn esc_puts_text_typed_on_the_sheet_back_before_closing_the_dialog() {
    use drift_draft::sheet::{SheetField, field_spots};
    let Some((mut h, [a, _])) = on_a_sheet(1920.0, 1080.0) else {
        return;
    };
    open(&mut h, a);
    h.run();
    h.run();
    let was = sheet(&h, a);
    let at = {
        let app = h.state();
        let doc = &app.drawing.editor.doc;
        let views = doc.placed_views(&was);
        let spot = field_spots(&was, doc.project(), &views, app.imperial(), None)
            .into_iter()
            .find(|s| s.field == SheetField::Number)
            .expect("the number");
        let p = &app.drawing.view.preview;
        let d = ((spot.area.min + spot.area.max) * 0.5 - p.center) * f64::from(p.zoom);
        app.drawing.view.canvas_rect.center() + egui::vec2(d.x as f32, -d.y as f32)
    };
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    h.run();
    button(&h, at, false);
    for _ in 0..4 {
        h.run();
    }
    assert!(h.state().drawing.view.field_edit.is_some());
    type_text(&mut h, "nobody");
    assert_eq!(sheet(&h, a).fields.number, "nobody");
    h.key_press(Key::Escape);
    h.run();
    h.run();
    assert_eq!(sheet(&h, a).fields.number, was.fields.number);
    assert!(h.state().drawing.view.field_edit.is_none());
    assert!(h.state().show_sheet_setup, "the dialog stays");
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().show_sheet_setup);
}

#[test]
fn a_long_template_name_keeps_the_dialog_s_width() {
    let Some((mut h, [a, _])) = on_a_sheet(1920.0, 1080.0) else {
        return;
    };
    open(&mut h, a);
    h.run();
    h.run();
    let width = |h: &Harness<'_, DriftApp>| {
        h.ctx
            .memory(|m| m.area_rect(egui::Id::new("Sheet setup")))
            .expect("the dialog")
            .width()
    };
    let before = width(&h);
    let mut s = sheet(&h, a);
    let ed = &mut h.state_mut().drawing.editor;
    let mut t = drift_draft::sheet::builtin_template(&s, ed.doc.project()).expect("a template");
    t.name = "Title block of a very long name ".repeat(4);
    s.set_template(Some(std::sync::Arc::new(t)));
    ed.doc.begin();
    ed.doc.set_sheet(a, s);
    ed.commit("Template");
    for _ in 0..4 {
        h.run();
    }
    save_png("drift_ui_sheet_setup_long_template.png", &mut h);
    assert_eq!(width(&h), before);
}

#[test]
fn asking_for_an_open_dialog_brings_it_to_the_front() {
    let Some((mut h, [a, _])) = on_a_sheet(1920.0, 1080.0) else {
        return;
    };
    open(&mut h, a);
    h.run();
    h.run();
    let front = |h: &Harness<'_, DriftApp>, id: &str| {
        let top = h
            .ctx
            .memory(|m| m.areas().top_layer_id(egui::Order::Middle));
        top.is_some_and(|l| l.id == egui::Id::new(id))
    };
    h.get_by_label("Project settings…").click();
    h.run();
    h.run();
    assert!(front(&h, "Drawing settings"));
    // The Inspector's button, with the dialog open behind.
    h.get_by_label("Sheet setup…").click();
    h.run();
    h.run();
    assert!(front(&h, "Sheet setup"));
    h.get_by_label("Project settings…").click();
    h.run();
    h.run();
    assert!(front(&h, "Drawing settings"));
}

#[test]
fn sheet_setup_opens_from_a_tab_the_paper_and_the_palette() {
    let Some((mut h, [a, b])) = on_a_sheet(1280.0, 800.0) else {
        return;
    };
    // Another sheet's tab: that sheet shows, with its setup.
    let tab = h
        .query_all_by_label("A-102  Sheet 2")
        .map(|n| n.rect())
        .min_by(|p, q| p.top().total_cmp(&q.top()))
        .expect("its tab");
    right_click(&mut h, tab.center());
    let item = |h: &Harness<'_, DriftApp>, near: Pos2| {
        h.query_all_by_label("Sheet setup…")
            .map(|n| n.rect().center())
            .min_by(|p, q| p.distance(near).total_cmp(&q.distance(near)))
            .expect("in the menu")
    };
    let at = item(&h, tab.center());
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    button(&h, at, false);
    h.run();
    h.run();
    assert!(h.state().show_sheet_setup);
    assert_eq!(h.state().current_sheet(), Some(b));
    h.key_press(Key::Escape);
    h.run();
    // Bare paper.
    h.state_mut().show_sheet(Some(b));
    h.run();
    let middle = h.state().drawing.view.canvas_rect.center();
    right_click(&mut h, middle);
    let at = item(&h, middle);
    assert!(at.distance(middle) < 200.0, "a menu at the pointer");
    h.hover_at(at);
    h.run();
    button(&h, at, true);
    button(&h, at, false);
    h.run();
    h.run();
    assert!(h.state().show_sheet_setup);
    // Showing another sheet shows its setup; the model closes it.
    h.state_mut().show_sheet(Some(a));
    h.run();
    assert!(h.state().show_sheet_setup);
    h.state_mut().show_sheet(None);
    h.run();
    assert!(!h.state().show_sheet_setup);
    // The command: only on a sheet.
    use crate::commands::When;
    assert!(!When::Sheet.holds(h.state_mut()));
    h.state_mut().show_sheet(Some(a));
    assert!(When::Sheet.holds(h.state_mut()));
    h.key_press_modifiers(EguiModifiers::COMMAND, Key::K);
    h.run();
    type_text(&mut h, "sheet setup");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().show_sheet_setup);
}

/// The dialog and the summary at the window sizes the interface is reviewed at, in both looks.
#[test]
fn sheet_setup_fits_the_window() {
    for (w, tall) in [(1920.0, 1080.0), (2560.0, 1440.0)] {
        let Some((mut h, [a, _])) = on_a_sheet(w, tall) else {
            return;
        };
        for dark in [true, false] {
            h.ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            open(&mut h, a);
            h.run();
            if dark {
                for _ in 0..2 {
                    h.get_by_label("Add revision").click();
                    h.run();
                }
            }
            h.run();
            h.run();
            let add = h.get_by_label("Add revision").rect();
            let dialog = h
                .ctx
                .memory(|m| m.area_rect(egui::Id::new("Sheet setup")))
                .expect("the dialog");
            assert!(
                dialog.contains_rect(add) && dialog.top() >= 0.0 && dialog.bottom() <= tall,
                "all of it shows: {add:?} in {dialog:?}"
            );
            let look = if dark { "dark" } else { "light" };
            save_png(&format!("drift_ui_sheet_setup_{w}_{look}.png"), &mut h);
        }
        // Project settings opens Drawing settings in front of it; Esc closes the front one.
        h.get_by_label("Project settings…").click();
        h.run();
        h.run();
        save_png(&format!("drift_ui_sheet_setup_{w}_project.png"), &mut h);
        h.key_press(Key::Escape);
        h.run();
        assert!(!h.state().show_drawing_settings && h.state().show_sheet_setup);
        h.get_by_label("Project settings…").click();
        h.run();
        h.run();
        // (Its title, showing to the left of the other: the window has the same name.)
        let title = h
            .query_all_by_label("Sheet setup")
            .map(|n| n.rect())
            .min_by(|a, b| a.height().total_cmp(&b.height()))
            .expect("its title")
            .left_center();
        h.hover_at(title);
        h.run();
        button(&h, title, true);
        h.run();
        button(&h, title, false);
        h.run();
        h.key_press(Key::Escape);
        h.run();
        assert!(h.state().show_drawing_settings && !h.state().show_sheet_setup);
    }
}

// ----- The drawing's revisions (#805) -----------------------------------------------------

/// A revision of the drawing's, on the sheets `on`.
fn give_issue(h: &mut Harness<'_, DriftApp>, on: &[SheetId]) -> drift_core::IssueId {
    let ed = &mut h.state_mut().drawing.editor;
    ed.doc.begin();
    let id = ed.doc.add_issue(drift_core::Issue {
        rev: "A".into(),
        date: "2026-12-23".into(),
        description: "First issue".into(),
        by: "CL".into(),
        ..Default::default()
    });
    for s in on {
        ed.doc.put_issue_on(id, *s, true);
    }
    ed.commit("Revision");
    h.run();
    id
}

/// Click at the end of the text field reading `text`.
fn focus_text(h: &mut Harness<'_, DriftApp>, text: &str) {
    let r = h
        .query_all_by_role(egui::accesskit::Role::TextInput)
        .find(|n| n.value().as_deref() == Some(text))
        .unwrap_or_else(|| panic!("a field reading {text}"))
        .rect();
    let at = r.right_center() - egui::vec2(6.0, 0.0);
    // (Stepped: a tip fading in over a locked field asks for more frames than a run has.)
    let steps = |h: &mut Harness<'_, DriftApp>| (0..4).for_each(|_| h.step());
    h.hover_at(at);
    steps(h);
    button(h, at, true);
    steps(h);
    button(h, at, false);
    steps(h);
}

fn descriptions(h: &Harness<'_, DriftApp>, id: SheetId) -> Vec<String> {
    let rows = sheet(h, id).revisions;
    rows.into_iter().map(|r| r.description).collect()
}

fn drawing_settings(h: &mut Harness<'_, DriftApp>) {
    crate::ui_tests::open_drawing_settings_on(h, crate::app::start_ui::DrawingPage::Sheets);
    h.run();
    h.run();
}

#[test]
fn adding_a_drawing_revision_to_two_sheets_is_one_undo_step() {
    let Some((mut h, [a, b])) = on_a_sheet(1920.0, 1080.0) else {
        return;
    };
    drawing_settings(&mut h);
    // (Below what shows of the list, where the font is taller.)
    h.get_by_label("Add revision").scroll_to_me();
    h.run();
    h.run();
    h.get_by_label("Add revision").click();
    h.run();
    h.run();
    let issues = h.state().drawing.editor.doc.issues().to_vec();
    let [(id, issue)] = &issues[..] else {
        panic!("{issues:?}");
    };
    assert_eq!(
        (issue.rev.as_str(), issue.description.as_str()),
        ("A", "First issue")
    );
    // It opens as it is added: its sheets are in a menu.
    let before = depth(&h);
    h.get_by_label("0 of 2").scroll_to_me();
    h.run();
    h.run();
    h.get_by_label("0 of 2").click();
    h.run();
    h.get_by_label("On every sheet").click();
    h.run();
    h.run();
    for s in [a, b] {
        assert_eq!(sheet(&h, s).revisions[0].issue, Some(*id));
    }
    assert_eq!(depth(&h), before + 1);
    h.get_by_label("2 of 2");
    h.state_mut().undo();
    h.run();
    for s in [a, b] {
        assert!(sheet(&h, s).revisions.is_empty());
    }
}

#[test]
fn typing_in_a_linked_row_changes_every_sheet_that_has_it() {
    let Some((mut h, [a, b])) = on_a_sheet(1920.0, 1080.0) else {
        return;
    };
    let id = give_issue(&mut h, &[a, b]);
    open(&mut h, a);
    h.run();
    h.run();
    let before = depth(&h);
    focus_text(&mut h, "First issue");
    for c in [" ", "t", "w", "o"] {
        type_text(&mut h, c);
    }
    for s in [a, b] {
        assert_eq!(descriptions(&h, s), ["First issue two"]);
    }
    assert_eq!(depth(&h), before + 1, "one step, not one a letter");
    // × takes it off this sheet only.
    h.get_by_label("×").click();
    h.run();
    h.run();
    assert!(descriptions(&h, a).is_empty());
    assert_eq!(descriptions(&h, b), ["First issue two"]);
    assert!(h.state().drawing.editor.doc.issue(id).is_some());
    assert_eq!(depth(&h), before + 2);
    // And it can be put back from the drawing's list.
    h.get_by_label("Add from drawing").click();
    h.run();
    h.get_by_label("A · First issue two").click();
    h.run();
    h.run();
    assert_eq!(sheet(&h, a).revisions[0].issue, Some(id));
}

#[test]
fn an_issued_revision_cant_be_typed_in() {
    use drift_draft::sheet::{SheetField, field_spots};
    let Some((mut h, [a, _])) = on_a_sheet(1920.0, 1080.0) else {
        return;
    };
    let id = give_issue(&mut h, &[a]);
    h.state_mut().drawing.open_issue = Some(id);
    drawing_settings(&mut h);
    // (It may be below what shows of the settings.)
    h.get_by_label("Issued").scroll_to_me();
    h.run();
    h.run();
    h.get_by_label("Issued").click();
    h.run();
    h.run();
    let issued = |h: &Harness<'_, DriftApp>| {
        let issue = h.state().drawing.editor.doc.issue(id).cloned();
        issue.expect("the revision").issued
    };
    assert!(issued(&h));
    let before = depth(&h);
    focus_text(&mut h, "First issue");
    type_text(&mut h, "X");
    assert_eq!(descriptions(&h, a), ["First issue"]);
    h.state_mut().show_drawing_settings = false;
    open(&mut h, a);
    h.run();
    h.run();
    focus_text(&mut h, "First issue");
    type_text(&mut h, "X");
    assert_eq!(descriptions(&h, a), ["First issue"]);
    h.state_mut().show_sheet_setup = false;
    h.run();
    h.run();
    // On the sheet: neither a click nor Tab opens it.
    let spots = |h: &Harness<'_, DriftApp>| {
        let app = h.state();
        let (doc, s) = (&app.drawing.editor.doc, sheet(h, a));
        field_spots(
            &s,
            doc.project(),
            &doc.placed_views(&s),
            app.imperial(),
            None,
        )
    };
    let all = spots(&h);
    let locked = |f: SheetField| matches!(f, SheetField::Rev | SheetField::Revision(..));
    let click_field = |h: &mut Harness<'_, DriftApp>, f: SheetField| {
        let spot = *spots(h).iter().find(|s| s.field == f).unwrap();
        let v = &h.state().drawing.view;
        let d = (spot.area.center() - v.preview.center) * f64::from(v.preview.zoom);
        let at = v.canvas_rect.center() + egui::vec2(d.x as f32, -d.y as f32);
        h.hover_at(at);
        h.run();
        button(h, at, true);
        h.run();
        button(h, at, false);
        for _ in 0..4 {
            h.run();
        }
    };
    let typing =
        |h: &Harness<'_, DriftApp>| h.state().drawing.view.field_edit.as_ref().map(|e| e.field);
    let cell = all.iter().find(|s| locked(s.field)).expect("a cell").field;
    click_field(&mut h, cell);
    assert_eq!(typing(&h), None);
    let k = all.iter().position(|s| locked(s.field)).unwrap();
    let ahead = (0..k)
        .rev()
        .map(|i| all[i].field)
        .chain(all.iter().rev().map(|s| s.field));
    let ahead = ahead.into_iter().find(|f| !locked(*f)).unwrap();
    click_field(&mut h, ahead);
    assert_eq!(typing(&h), Some(ahead));
    h.key_press(Key::Tab);
    h.run();
    h.run();
    let next = typing(&h).expect("the next one");
    assert!(!locked(next) && next != ahead, "{next:?}");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(depth(&h), before);
    // Unticked, it can be typed again.
    drawing_settings(&mut h);
    // (It may be below what shows of the settings.)
    h.get_by_label("Issued").scroll_to_me();
    h.run();
    h.run();
    h.get_by_label("Issued").click();
    h.run();
    h.run();
    assert!(!issued(&h));
    focus_text(&mut h, "First issue");
    type_text(&mut h, "X");
    assert_eq!(descriptions(&h, a), ["First issueX"]);
}

#[test]
fn drawing_settings_shows_the_revisions_at_the_review_sizes() {
    for (w, tall) in [(1920.0, 1080.0), (2560.0, 1440.0)] {
        let Some((mut h, [a, b])) = on_a_sheet(w, tall) else {
            return;
        };
        let id = give_issue(&mut h, &[a, b]);
        give_issue(&mut h, &[a]);
        h.state_mut().drawing.open_issue = Some(id);
        for (dark, look) in [(true, "dark"), (false, "light")] {
            h.ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            drawing_settings(&mut h);
            h.get_by_label("Add revision").scroll_to_me();
            for _ in 0..4 {
                h.run();
            }
            let add = h.get_by_label("Add revision").rect();
            let dialog = h
                .ctx
                .memory(|m| m.area_rect(egui::Id::new("Drawing settings")))
                .expect("the dialog");
            assert!(dialog.contains_rect(add), "{add:?} in {dialog:?}");
            for x in h.get_all_by_label("×") {
                assert!(dialog.contains(x.rect().right_center()), "{:?}", x.rect());
            }
            save_png(&format!("drift_ui_revisions_{w}_{look}.png"), &mut h);
        }
    }
}
