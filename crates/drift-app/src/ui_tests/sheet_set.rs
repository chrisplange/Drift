//! The drawing's own fields that every sheet has, and groups of sheets.

use std::sync::Arc;

use drift_core::{
    DVec2, RevisionTable, SheetId, TemplateDraw, TemplateItem, TextAlign, TextLook,
    TitleBlockTemplate,
};
use drift_draft::page::Prim;

use super::issue_set::{THREE, with_sheets};
use super::sheet_setup::{choose, focus_row};
use super::sheets_panel::{menu_item, right_click, sheet_row_at};
use super::*;

fn depth(h: &Harness<'_, DriftApp>) -> usize {
    h.state().drawing.editor.history.undo_depth()
}

/// The sheets as "group:number", in order.
fn set(h: &Harness<'_, DriftApp>) -> Vec<String> {
    let doc = &h.state().drawing.editor.doc;
    doc.sheets()
        .map(|(_, s)| format!("{}:{}", s.set_group, s.fields.number))
        .collect()
}

fn undo(h: &mut Harness<'_, DriftApp>) {
    h.state_mut().step_history(true);
    h.run();
    h.run();
}

/// The texts of the page shown.
fn page(h: &mut Harness<'_, DriftApp>) -> Vec<String> {
    h.run();
    let (_, _, d) = h.state().drawing.preview_cache.as_ref().expect("a page");
    let texts = d.items.iter().filter_map(|i| match &i.prim {
        Prim::Text { text, .. } => Some(text.clone()),
        _ => None,
    });
    texts.collect()
}

fn template(text: &str) -> TitleBlockTemplate {
    TitleBlockTemplate {
        name: "Studio".into(),
        border: None,
        size: DVec2::new(100.0, 20.0),
        stretch: false,
        items: vec![TemplateItem::new(TemplateDraw::Text {
            at: DVec2::new(5.0, 5.0),
            height: 4.0,
            align: TextAlign::Left,
            look: TextLook::default(),
            width: None,
            text: text.into(),
        })],
        revisions: RevisionTable::Boxed,
    }
}

/// The app at a height Sheet setup and Drawing settings show whole, with [`THREE`] sheets.
fn three() -> Option<(Harness<'static, DriftApp>, Vec<SheetId>)> {
    let (mut h, ids) = with_sheets(&THREE)?;
    h.set_size(egui::vec2(1280.0, 1100.0));
    h.run();
    Some((h, ids))
}

#[test]
fn a_custom_field_fills_its_token_in_the_title_block() {
    let Some((mut h, ids)) = three() else {
        return;
    };
    for id in &ids {
        let doc = &mut h.state_mut().drawing.editor.doc;
        let mut s = doc.sheet(*id).unwrap().clone();
        s.set_template(Some(Arc::new(template("Phase {Phase}"))));
        doc.set_sheet(*id, s);
    }
    h.state_mut().show_sheet(Some(ids[0]));
    h.run();
    assert_eq!(page(&mut h), ["Phase {Phase}"]);
    // Added in Drawing settings, with what every sheet reads.
    let steps = depth(&h);
    let ctx = h.ctx.clone();
    h.state_mut().open_drawing_settings(&ctx);
    h.run();
    h.run();
    h.get_by_label("Add field").scroll_to_me();
    h.run();
    h.run();
    focus_row(&mut h, "Add field");
    h.event(Event::Text("Title".into()));
    h.run();
    assert!(h.query_by_label("{Title} is a name Drift uses").is_some());
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(depth(&h), steps, "refused");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.event(Event::Text("Phase".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(depth(&h), steps + 1);
    // The keyboard is where the next name goes, not in the new field.
    h.event(Event::Text("Stage".into()));
    h.run();
    assert_eq!(h.state().drawing.new_field, "Stage");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run();
    focus_row(&mut h, "Phase");
    for c in ["T", "wo"] {
        h.event(Event::Text(c.into()));
        h.run();
    }
    save_png("drift_ui_sheet_fields.png", &mut h);
    assert_eq!(depth(&h), steps + 2, "typed in one go");
    assert_eq!(page(&mut h), ["Phase Two"]);
    h.key_press(Key::Escape);
    h.run();
    h.key_press(Key::Escape);
    h.run();
    // A sheet's own value, in its setup, is that sheet's alone.
    h.state_mut().open_sheet_setup(&ctx, ids[0]);
    h.run();
    h.run();
    h.get_by_label("Phase").scroll_to_me();
    h.run();
    h.run();
    focus_row(&mut h, "Phase");
    h.event(Event::Text("3".into()));
    h.run();
    save_png("drift_ui_sheet_own_field.png", &mut h);
    assert_eq!(page(&mut h), ["Phase 3"]);
    assert_eq!(depth(&h), steps + 3);
    h.state_mut().show_sheet(Some(ids[1]));
    h.run();
    assert_eq!(page(&mut h), ["Phase Two"]);
    h.state_mut().show_sheet(Some(ids[0]));
    undo(&mut h);
    assert_eq!(page(&mut h), ["Phase Two"]);
}

#[test]
fn removing_a_custom_field_is_one_undo_step() {
    let Some((mut h, ids)) = three() else {
        return;
    };
    let doc = &mut h.state_mut().drawing.editor.doc;
    let mut project = doc.project().clone();
    project.custom.push(drift_core::CustomField {
        name: "Phase".into(),
        value: "2".into(),
    });
    doc.set_project(project.clone());
    let mut s = doc.sheet(ids[1]).unwrap().clone();
    s.custom.insert("Phase".into(), "3".into());
    doc.set_sheet(ids[1], s);
    let steps = depth(&h);
    h.state_mut().remove_sheet_field("Phase");
    h.run();
    let doc = &h.state().drawing.editor.doc;
    assert!(doc.project().custom.is_empty());
    assert!(doc.sheet(ids[1]).unwrap().custom.is_empty());
    assert_eq!(depth(&h), steps + 1);
    undo(&mut h);
    let doc = &h.state().drawing.editor.doc;
    assert_eq!(doc.project(), &project);
    assert_eq!(doc.sheet(ids[1]).unwrap().custom["Phase"], "3");
}

/// Drag a row of the Sheets list to `y`.
fn drag_row(h: &mut Harness<'_, DriftApp>, sheet: SheetId, y: f32) {
    let from = sheet_row_at(h, sheet);
    h.hover_at(from);
    h.run();
    button(h, from, true);
    h.run();
    for k in 1..=6 {
        h.hover_at(egui::pos2(from.x, from.y + (y - from.y) * (k as f32 / 6.0)));
        h.run();
    }
    button(h, egui::pos2(from.x, y), false);
    h.run();
    h.run();
}

/// The sheet numbered `number`.
fn numbered(h: &Harness<'_, DriftApp>, number: &str) -> SheetId {
    let mut sheets = h.state().drawing.editor.doc.sheets();
    sheets.find(|(_, s)| s.fields.number == number).unwrap().0
}

#[test]
fn a_sheet_dropped_in_a_group_joins_it() {
    let sheets = [
        ("1", "One"),
        ("2", "Two"),
        ("3", "Three"),
        ("4", "Four"),
        ("5", "Five"),
    ];
    let Some((mut h, _)) = with_sheets(&sheets) else {
        return;
    };
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    for (group, of) in [("Plans", ["1", "2"]), ("Details", ["3", "4"])] {
        let ids = of.map(|n| numbered(&h, n));
        h.state_mut().group_sheets(&ids, group);
    }
    h.run();
    h.run();
    assert_eq!(
        set(&h),
        ["Plans:1", "Plans:2", "Details:3", "Details:4", ":5"]
    );
    save_png("drift_ui_sheet_groups.png", &mut h);
    let steps = depth(&h);
    let heading = |h: &Harness<'_, DriftApp>, name: &str| h.get_by_label(name).rect();
    // The last of a group, let go of under the next one's heading: the same place, and there.
    let y = heading(&h, "Details, 2 sheets").bottom() - 4.0;
    let two = numbered(&h, "2");
    drag_row(&mut h, two, y);
    assert_eq!(
        set(&h),
        ["Plans:1", "Details:2", "Details:3", "Details:4", ":5"]
    );
    assert_eq!(depth(&h), steps + 1);
    // And from the group after, above that heading.
    let y = heading(&h, "Details, 3 sheets").top() + 4.0;
    let two = numbered(&h, "2");
    drag_row(&mut h, two, y);
    assert_eq!(
        set(&h),
        ["Plans:1", "Plans:2", "Details:3", "Details:4", ":5"]
    );
    // One of none, right under a heading, joins that group.
    let y = heading(&h, "Details, 2 sheets").bottom() - 4.0;
    let five = numbered(&h, "5");
    drag_row(&mut h, five, y);
    assert_eq!(
        set(&h),
        ["Plans:1", "Plans:2", "Details:5", "Details:3", "Details:4"]
    );
    // Folded, a group's rows go, and what is dropped on it goes in it.
    let at = heading(&h, "Plans, 2 sheets").center();
    super::sheet_annotations::click(&mut h, at);
    h.run();
    assert!(h.query_by_label("Plans, 2 sheets").is_some());
    let y = heading(&h, "Plans, 2 sheets").bottom() - 4.0;
    let four = numbered(&h, "4");
    drag_row(&mut h, four, y);
    let now = set(&h);
    assert_eq!(now[..3], ["Plans:4", "Plans:1", "Plans:2"]);
    assert_eq!(now[3..], ["Details:5", "Details:3"]);
    // To the top of the group under a folded one, that group stays where it is.
    let y = sheet_row_at(&h, numbered(&h, "5")).y - 8.0;
    let three = numbered(&h, "3");
    drag_row(&mut h, three, y);
    let now = set(&h);
    assert_eq!(now[..3], ["Plans:4", "Plans:1", "Plans:2"]);
    assert_eq!(now[3..], ["Details:3", "Details:5"]);
    let steps = depth(&h);
    let first = sheet_row_at(&h, numbered(&h, "3"));
    let three = numbered(&h, "3");
    drag_row(&mut h, three, first.y + 3.0);
    assert_eq!((set(&h), depth(&h)), (now, steps), "let go where it was");
}

/// Move later goes into the next group before it goes on in it; and a new group from the menu,
/// or a sheet's setup, with what is open on a sheet following it to its new place.
#[test]
fn sheets_are_grouped_from_their_menu_and_setup() {
    let Some((mut h, ids)) = three() else {
        return;
    };
    h.state_mut().show_panel(Panel::Sheets);
    h.run();
    let at = sheet_row_at(&h, ids[2]);
    right_click(&mut h, at);
    let row = menu_item(&h, "Group", at).expect("Group");
    super::sheet_annotations::click(&mut h, row);
    h.run();
    h.get_by_label("New group…").click();
    h.run();
    h.run();
    h.event(Event::Text("Sections".into()));
    h.run();
    save_png("drift_ui_new_sheet_group.png", &mut h);
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(set(&h), [":A-101", ":A-102", "Sections:A-201"]);
    // Undone and done again, the sheet shown is the one that was, wherever it goes.
    let first = numbered(&h, "A-101");
    h.state_mut().show_sheet(Some(first));
    h.state_mut().group_sheets(&[first], "Sections");
    let steps_now = depth(&h);
    for undone in [true, false, true] {
        h.state_mut().step_history(undone);
        h.run();
        let shown = h.state().current_sheet().unwrap();
        assert_eq!(shown, numbered(&h, "A-101"), "undo: {undone}");
    }
    assert_eq!(depth(&h), steps_now - 1);
    let steps = depth(&h);
    h.state_mut().step_sheet(ids[1], 2);
    assert_eq!(set(&h), [":A-101", "Sections:A-102", "Sections:A-201"]);
    h.state_mut().step_sheet(ids[1], 2);
    assert_eq!(set(&h), [":A-101", "Sections:A-201", "Sections:A-102"]);
    assert_eq!(depth(&h), steps + 2);
    // From its setup: it goes after the others of the group, and is the sheet shown still.
    let ctx = h.ctx.clone();
    h.state_mut().open_sheet_setup(&ctx, ids[0]);
    h.run();
    h.run();
    choose(&mut h, "None", "Sections");
    assert_eq!(
        set(&h),
        ["Sections:A-201", "Sections:A-102", "Sections:A-101"]
    );
    let shown = h.state().current_sheet().unwrap();
    assert_eq!(shown, numbered(&h, "A-101"));
    // A new sheet is in the last one's group.
    h.state_mut().add_sheet();
    assert_eq!(set(&h)[3], "Sections:A-103".replace("A-103", "A-102"));
}
